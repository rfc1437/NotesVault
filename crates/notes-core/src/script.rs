//! Python scripts of the vault (`.py` files): what a frontend holds of the ones open in tabs
//! (`Open`), how one is run and what is shown of its run (`run`), what it can ask of the app
//! (`api`: the `vault` module it imports), and what the app and the program that runs it tell
//! each other (`proto`).
//!
//! A script is never run by the system's Python and never handed to the system to open: it
//! runs in a sandboxed interpreter (Monty) in a program of its own (`notes-vault-script`),
//! which sees the vault folder read-only and nothing else of the machine. What it changes, it
//! changes by asking the app, which does it as it does a command of the user's.
use crate::md::{Eol, unify};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub mod api;
pub mod proto;
pub mod run;

pub use run::{Run, Runs, State};

/// The folder new scripts are made in (`Command::NewScript`); a script runs from any folder.
pub const FOLDER: &str = "Scripts";

/// What a new script holds: a first use of the `vault` module, and output that shows links.
pub const NEW_SCRIPT: &str = "\"\"\"What this script does.\"\"\"\nimport vault\n\nprint(\"# Notes\")\nprint()\nfor path in vault.notes():\n    print(f\"- {vault.link(path)}\")\n";

/// Whether the file at `rel` is a script: shown in an editor of its own and run by the app.
pub fn is_script(rel: &Path) -> bool {
    rel.extension().is_some_and(|x| x.eq_ignore_ascii_case("py"))
}

/// The next `Held::rev`.
fn next_rev() -> u64 {
    static REV: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    REV.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

/// A script as held while a tab shows it: its text with `\n` alone (its file's line ends are
/// kept by the vault, `Vault::pending_text`), and which text that is (as `Note::rev`).
struct Held {
    text: String,
    rev: u64,
}

/// The scripts open in tabs, as a frontend holds them beside its canvases and bases
/// (`crate::vault::Docs`): the vault keeps their text as on disk and saves what is typed like
/// every edit (held back by a conflict, tried again, kept as a draft).
#[derive(Default)]
pub struct Open {
    held: HashMap<PathBuf, Held>,
}

impl Open {
    pub fn is_open(&self, rel: &Path) -> bool {
        self.held.contains_key(rel)
    }
    /// The text of the open script at `rel` as it is shown.
    pub fn text(&self, rel: &Path) -> Option<&str> {
        self.held.get(rel).map(|h| h.text.as_str())
    }
    /// Which text it holds: another number with every text it takes.
    pub fn rev(&self, rel: &Path) -> Option<u64> {
        self.held.get(rel).map(|h| h.rev)
    }
    pub fn paths(&self) -> impl Iterator<Item = &PathBuf> {
        self.held.keys()
    }
    /// A tab shows the script at `rel` from now on: `text` as read (`Docs::show_script`).
    pub fn show(&mut self, rel: &Path, text: &str) {
        self.held.insert(rel.to_path_buf(), Held { text: unify(text, Eol::Lf).into_owned(), rev: next_rev() });
    }
    /// The script holds `text` now, typed here. False where it held that already, or is not
    /// open: nothing to save (`Vault::edit_doc` is the caller's where it is true).
    pub fn edit(&mut self, rel: &Path, text: String) -> bool {
        match self.held.get_mut(rel) {
            Some(h) if h.text != text => {
                *h = Held { text, rev: next_rev() };
                true
            }
            _ => false,
        }
    }
    /// It takes what its file holds now (`Docs::reload`).
    pub fn reload(&mut self, rel: &Path, text: &str) {
        if self.is_open(rel) {
            self.show(rel, text);
        }
    }
    pub fn forget(&mut self, rel: &Path) {
        self.held.retain(|k, _| !k.starts_with(rel));
    }
    pub fn release(&mut self, rel: &Path) {
        self.held.remove(rel);
    }
    pub fn clear(&mut self) {
        self.held.clear();
    }
    pub fn moved(&mut self, remap: &dyn Fn(&Path) -> Option<PathBuf>) {
        crate::paths::rekey(&mut self.held, remap);
    }
}

/// A new line at the cursor `ci` (counted in characters) of the script `text`, indented as
/// the line it follows, and four blanks deeper after one that ends in `:`: where the cursor
/// is then. For an editor that makes its new lines itself (the terminal's).
pub fn on_enter(text: &mut String, ci: usize) -> usize {
    let at = text.char_indices().nth(ci).map_or(text.len(), |(b, _)| b);
    let start = text[..at].rfind('\n').map_or(0, |i| i + 1);
    let line = &text[start..at];
    let mut ins: String = std::iter::once('\n').chain(line.chars().take_while(|c| *c == ' ' || *c == '\t')).collect();
    if line.trim_end().ends_with(':') {
        ins.push_str("    ");
    }
    text.insert_str(at, &ins);
    ci + ins.chars().count()
}

/// Blanks at the cursor `ci` (in characters) of the script `text`, up to the next step of
/// four from the start of its line: what a tab key types into a script, which must not mix
/// tabs and blanks. Where the cursor is then.
pub fn indent(text: &mut String, ci: usize) -> usize {
    let at = text.char_indices().nth(ci).map_or(text.len(), |(b, _)| b);
    let col = text[..at].chars().rev().take_while(|c| *c != '\n').count();
    let n = 4 - col % 4;
    text.insert_str(at, &" ".repeat(n));
    ci + n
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
    // the mark that opened the block the lines are in (``` or ~~~, or $$)
    let mut block: Option<&str> = None;
    for line in raw.split_inclusive('\n') {
        if !line.ends_with('\n') {
            break;
        }
        at += line.len();
        let t = line.trim();
        match block {
            Some(mark) => {
                // (a fence closes with its own mark alone on the line; `$$` at the end of one)
                if (mark == "$$" && t.ends_with("$$")) || (mark != "$$" && t.starts_with(mark) && t.trim_start_matches(mark.chars().next().unwrap_or('`')).is_empty()) {
                    block = None;
                }
                safe = at;
            }
            None => {
                let opened = ["```", "~~~"].into_iter().find(|m| t.starts_with(m)).or_else(|| (t.starts_with("$$") && !(t.len() > 2 && t.ends_with("$$"))).then_some("$$"));
                if opened.is_some() {
                    block = opened;
                    safe = at;
                } else if t.is_empty() {
                    safe = at;
                }
            }
        }
    }
    if flush { at } else { safe }
}

/// Whether the path `path` (with `/` between its folders) matches the pattern `pattern`: `*`
/// is any run of characters in a name, `?` one of them, `**` any run of folders (`**/*.md`:
/// every note, at the top as well), everything else itself. Upper and lower case are the
/// same, as the file systems the vault is shared over take them.
pub fn glob_match(pattern: &str, path: &str) -> bool {
    fn name(p: &[char], s: &[char]) -> bool {
        match p.split_first() {
            None => s.is_empty(),
            Some(('*', rest)) => (0..=s.len()).any(|i| name(rest, &s[i..])),
            Some(('?', rest)) => !s.is_empty() && name(rest, &s[1..]),
            Some((c, rest)) => s.first().is_some_and(|x| x == c) && name(rest, &s[1..]),
        }
    }
    fn parts(p: &[Vec<char>], s: &[Vec<char>]) -> bool {
        match p.split_first() {
            None => s.is_empty(),
            Some((first, rest)) if first.iter().collect::<String>() == "**" => (0..=s.len()).any(|i| parts(rest, &s[i..])),
            Some((first, rest)) => s.first().is_some_and(|x| name(first, x)) && parts(rest, &s[1..]),
        }
    }
    let split = |t: &str| t.to_lowercase().split('/').filter(|p| !p.is_empty()).map(|p| p.chars().collect()).collect::<Vec<Vec<char>>>();
    parts(&split(pattern), &split(path))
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
        assert_eq!(committed("```py\na\n~~~\nb\n``` not the end\nc\n", false), "```py\na\n~~~\nb\n``` not the end\nc\n".len());
        // math between `$$` lines is one block as well; `$$x$$` on one line is none
        assert_eq!(committed("$$\na\n\nb\n", false), "$$\na\n\nb\n".len());
        assert_eq!(committed("$$x$$\nafter\n", false), 0);
        // nothing came for a while: every whole line is shown, the open one never
        assert_eq!(committed("Working on 3 of 9\nand", true), "Working on 3 of 9\n".len());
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
        ] {
            assert_eq!(glob_match(pattern, path), want, "{pattern} on {path}");
        }
    }

    /// An open script holds what is typed with `\n` alone, tells an edit from none, and
    /// follows its file where that is moved.
    #[test]
    fn open_scripts_hold_what_is_typed() {
        let mut open = Open::default();
        let (a, b) = (Path::new("Scripts/a.py"), Path::new("Scripts/b.py"));
        assert!(!open.edit(a, "x".into()), "not open: nothing takes the edit");
        open.show(a, "print(1)\r\nprint(2)\r\n");
        assert_eq!(open.text(a), Some("print(1)\nprint(2)\n"));
        let rev = open.rev(a);
        assert!(!open.edit(a, "print(1)\nprint(2)\n".into()) && open.rev(a) == rev);
        assert!(open.edit(a, "print(3)\n".into()) && open.rev(a) != rev);
        open.moved(&|p| (p == a).then(|| b.to_path_buf()));
        assert_eq!((open.text(a), open.text(b)), (None, Some("print(3)\n")));
        open.reload(b, "print(4)\n");
        assert_eq!(open.text(b), Some("print(4)\n"));
        open.forget(Path::new("Scripts"));
        assert!(!open.is_open(b));
    }
}
