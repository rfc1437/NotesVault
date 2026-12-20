//! The Python scripts of a vault, run: the runs and what is shown of them (`run`), what a
//! script can ask of the app (`api`: the `vault` module it imports), and what the app and
//! the program that runs it tell each other (`proto`); and how the text of a script is
//! coloured in an editor (`highlight`).
//!
//! A script runs in a sandboxed interpreter (Monty) in a program of its own
//! (`notes-vault-script`, `crates/notes-script-runner`), which sees the vault folder
//! read-only and nothing else of the machine. What it changes, it changes by asking here,
//! and it is done on the public interface of the core (`notes_core::app::Core`), as a
//! command of the user's is. A frontend installs this in its core (`install`), which hands
//! the commands on scripts to it (`notes_core::script::Host`), and reads the runs to show
//! them (`run_of`, `scripts`).
use notes_core::app::Core;
use notes_core::i18n::tr;
use notes_core::vault::{Docs, Effect};
use std::any::Any;
use std::path::{Path, PathBuf};
use std::time::Instant;

pub mod api;
pub mod highlight;
pub mod proto;
pub mod run;

pub use api::{kind_of, write_file};
pub use run::{Ask, Gate, Question, Run, Runs, State, Verdict};

/// The scripts that were run in the open vault, and how they are run: what a core holds as
/// its `notes_core::script::Host`.
#[derive(Default)]
pub struct Scripts {
    /// one run for each script that was run: the last one of it
    pub runs: Runs,
    /// the program that runs scripts, where it is not the one next to the app's own
    /// (`run::worker_path`): a test's
    pub worker: Option<PathBuf>,
    /// what a run of a script may take
    pub limits: proto::Limits,
}

impl notes_core::script::Host for Scripts {
    fn start(
        &mut self,
        rel: PathBuf,
        source: String,
        vault: &Path,
        active: Option<PathBuf>,
        wake: fn(),
    ) {
        let mut run = match self.worker.clone().or_else(run::worker_path) {
            Some(worker) => Run::start(&worker, rel, source, vault, self.limits, wake),
            None => Run::failed(
                rel,
                tr("The script runner ({}) was not found next to the app.")
                    .replace("{}", run::WORKER),
            ),
        };
        run.active = active;
        self.runs.put(run);
    }

    fn stop(&mut self, rel: Option<&Path>) {
        match rel {
            Some(rel) => {
                if let Some(r) = self.runs.get_mut(rel) {
                    r.stop();
                }
            }
            None => self.runs.iter_mut().for_each(Run::stop),
        }
    }

    fn allow(
        &mut self,
        core: &mut Core,
        rel: &Path,
        allow: bool,
        docs: &mut dyn Docs,
        out: &mut Vec<Effect>,
    ) {
        self.allow_into(core, rel, allow, docs, out);
    }

    fn answer(
        &mut self,
        core: &mut Core,
        rel: &Path,
        answer: String,
        docs: &mut dyn Docs,
        out: &mut Vec<Effect>,
    ) {
        // (it reads the files on disk itself once it goes on: the links a rename rewrote
        // meanwhile are written first)
        out.extend(core.relinks_first(docs));
        if self.runs.get_mut(rel).is_some_and(|r| r.reply(answer)) {
            self.pump_into(core, Instant::now(), docs, out);
        }
    }

    fn pump(&mut self, core: &mut Core, now: Instant, docs: &mut dyn Docs, out: &mut Vec<Effect>) {
        self.pump_into(core, now, docs, out);
    }

    fn moved(&mut self, remap: &dyn Fn(&Path) -> Option<PathBuf>) {
        self.runs.moved(remap);
    }

    fn clear(&mut self) {
        self.runs.clear();
    }

    fn running(&self) -> bool {
        self.runs.iter().any(|r| r.active())
    }
}

/// The scripts of `core` are run from now on: by a `Scripts` of its own.
pub fn install(core: &mut Core) {
    core.scripts = Some(Box::new(Scripts::default()));
}

/// The scripts of `core`, where `install` gave it some.
pub fn scripts(core: &Core) -> Option<&Scripts> {
    let host: &dyn Any = core.scripts.as_deref()?;
    host.downcast_ref()
}

/// As `scripts`, to change them: a test's runner and limits, a run it puts there.
pub fn scripts_mut(core: &mut Core) -> Option<&mut Scripts> {
    let host: &mut dyn Any = core.scripts.as_deref_mut()?;
    host.downcast_mut()
}

/// The scripts that run now, each with whether it waits for the user (their word before it
/// takes a file away, or their answer): what a frontend shows wherever the user is, so that
/// a run is seen and can be stopped from any tab.
pub fn running(core: &Core) -> Vec<(PathBuf, bool)> {
    scripts(core)
        .map(|s| {
            s.runs
                .iter()
                .filter(|r| r.active())
                .map(|r| (r.rel.clone(), r.state != State::Running))
                .collect()
        })
        .unwrap_or_default()
}

/// What is said of a script that runs (`running`), in the language of the interface.
pub fn running_text(rel: &Path, waits: bool) -> String {
    let name = rel.file_name().unwrap_or_default().to_string_lossy();
    tr(if waits {
        "Script waits for you: {}"
    } else {
        "Script running: {}"
    })
    .replace("{}", &name)
}

/// The last run of the script at `rel`, if it was run.
pub fn run_of<'a>(core: &'a Core, rel: &Path) -> Option<&'a Run> {
    scripts(core)?.runs.get(rel)
}

/// How much of the output `raw` of a running script is shown as Markdown: up to a place where
/// what stands before it is not changed by what is printed next. That is the end of the last
/// empty line outside a code block (a paragraph, a table, a list or a quote ends there), and
/// inside a code or `$$` block the end of its last whole line (a block that is not closed
/// yet is shown as one that runs to the end, and only grows). With `flush` (nothing came for
/// a while) the end of the last whole line in any case: a line that reports progress is not
/// held back for the empty one that may never follow. A line that is not ended is never shown.
pub fn committed(raw: &str, flush: bool) -> usize {
    let (mut at, mut safe) = (0, 0);
    // the block the lines are in: a fenced one (`Fence`), or one between `$$` lines
    let (mut fence, mut math) = (notes_core::md::Fence::default(), false);
    for line in raw.split_inclusive('\n') {
        if !line.ends_with('\n') {
            break;
        }
        at += line.len();
        let t = line.trim();
        if math {
            // (`$$` at the end of a line closes it)
            math = !t.ends_with("$$");
            safe = at;
        } else if fence.take(line) {
            safe = at;
        } else if t.starts_with("$$") && !(t.len() > 2 && t.ends_with("$$")) {
            math = true;
            safe = at;
        } else if t.is_empty() {
            safe = at;
        }
    }
    if flush { at } else { safe }
}

/// Whether the path `path` (with `/` between its folders) matches the pattern `pattern`: `*`
/// is any run of characters in a name, `?` one of them, `**` any run of folders (`**/*.md`:
/// every note, at the top as well), everything else itself. Upper and lower case are the
/// same, as the file systems the vault is shared over take them.
pub fn glob_match(pattern: &str, path: &str) -> bool {
    // Each star takes as little as it can, and only the last one is ever given more: the
    // time is the pattern times the path at most, whatever the pattern (a model writes them).
    fn wild<P, S>(
        p: &[P],
        s: &[S],
        star: impl Fn(&P) -> bool,
        same: impl Fn(&P, &S) -> bool,
    ) -> bool {
        let (mut pi, mut si, mut back) = (0, 0, None);
        while si < s.len() {
            if pi < p.len() && star(&p[pi]) {
                back = Some((pi, si));
                pi += 1;
            } else if pi < p.len() && same(&p[pi], &s[si]) {
                pi += 1;
                si += 1;
            } else if let Some((star_at, took)) = back {
                back = Some((star_at, took + 1));
                pi = star_at + 1;
                si = took + 1;
            } else {
                return false;
            }
        }
        p[pi..].iter().all(star)
    }
    let name = |p: &Vec<char>, s: &Vec<char>| wild(p, s, |c| *c == '*', |c, x| *c == '?' || c == x);
    let split = |t: &str| {
        t.to_lowercase()
            .split('/')
            .filter(|p| !p.is_empty())
            .map(|p| p.chars().collect())
            .collect::<Vec<Vec<char>>>()
    };
    wild(
        &split(pattern),
        &split(path),
        |part| part.as_slice() == ['*', '*'],
        name,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What is shown of the output of a running script ends where nothing printed later
    /// changes it: after an empty line, inside a code block after each line, and never in
    /// the middle of a line.
    #[test]
    fn output_is_shown_block_by_block() {
        // a paragraph is shown once the empty line after it is there
        assert_eq!(committed("one\ntwo", false), 0);
        assert_eq!(committed("one\ntwo\n", false), 0);
        assert_eq!(committed("one\ntwo\n\nthr", false), "one\ntwo\n\n".len());
        // a table that is being printed is not shown as the paragraph it is so far
        let table = "| a | b |\n| - | - |\n| 1 | 2 |\n";
        assert_eq!(committed(table, false), 0);
        assert_eq!(committed(&format!("{table}\n"), false), table.len() + 1);
        // a code block grows line by line, also over the empty lines in it, and what follows
        // it waits for its own empty line again
        let code = "```\nfirst\n\nsecond\n";
        assert_eq!(committed(code, false), code.len());
        assert_eq!(committed(&format!("{code}third"), false), code.len());
        let closed = format!("{code}```\n");
        assert_eq!(committed(&format!("{closed}after\n"), false), closed.len());
        // (a fence of another kind, or one with text after it, does not close it)
        assert_eq!(
            committed("```py\na\n~~~\nb\n``` not the end\nc\n", false),
            "```py\na\n~~~\nb\n``` not the end\nc\n".len()
        );
        // math between `$$` lines is one block as well; `$$x$$` on one line is none
        assert_eq!(committed("$$\na\n\nb\n", false), "$$\na\n\nb\n".len());
        assert_eq!(committed("$$x$$\nafter\n", false), 0);
        // nothing came for a while: every whole line is shown, the open one never
        assert_eq!(
            committed("Working on 3 of 9\nand", true),
            "Working on 3 of 9\n".len()
        );
        assert_eq!(committed("no line end", true), 0);
        assert_eq!(committed("", true), 0);
    }

    #[test]
    fn glob_patterns_match_paths() {
        for (pattern, path, want) in [
            ("**/*.md", "Note.md", true),
            ("**/*.md", "a/b/Note.md", true),
            ("**/*.md", "a/pic.png", false),
            ("*.md", "Note.md", true),
            ("*.md", "a/Note.md", false),
            ("Daily/*", "Daily/2026-01-01.md", true),
            ("Daily/*", "Daily/sub/x.md", false),
            ("Daily/**", "Daily/sub/x.md", true),
            ("daily/2026-??-01.MD", "Daily/2026-12-01.md", true),
            ("**/Plan*", "Work/Plans/Plan 2027.md", true),
            ("**", "anything/at/all", true),
            ("", "x", false),
            ("a*b*c", "aXbXbXc", true),
            ("**/a/**/b", "x/a/y/a/z/b", true),
            ("**/a/**/b", "x/a/y/b/z", false),
        ] {
            assert_eq!(glob_match(pattern, path), want, "{pattern} on {path}");
        }
        // many stars that match nothing in the end: answered at once, not after every way
        // of dividing the name among them was tried
        assert!(!glob_match(
            &format!("{}b", "*a".repeat(40)),
            &"a".repeat(400)
        ));
    }
}
