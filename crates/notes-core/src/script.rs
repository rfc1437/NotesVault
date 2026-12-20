//! Python scripts of the vault (`.py` files): what a frontend holds of the ones open in tabs
//! (`Open`), how their text is typed (`on_enter`, `indent`), and who runs them (`Host`).
//!
//! The core knows a script as a file and as the commands on it (`Command::RunScript`…). It
//! does not run one: that is done by what a frontend installs as `Core::scripts`
//! (`notes-script`, which works on the public interface of the core alone, and starts the
//! sandboxed interpreter as a program of its own). A script is never run by the system's
//! Python and never handed to the system to open.
use crate::app::Core;
use crate::i18n::tr;
use crate::md::{Eol, unify};
use crate::paths::{inside, rel_str};
use crate::vault::{Docs, Effect};
use crate::workspace::Tab;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Instant;

/// The folder new scripts are made in (`Command::NewScript`); a script runs from any folder.
pub const FOLDER: &str = "Scripts";

/// What a new script holds: a first use of the `vault` module, and output that shows links.
pub const NEW_SCRIPT: &str = "\"\"\"What this script does.\"\"\"\nimport vault\n\nprint(\"# Notes\")\nprint()\nfor path in vault.notes():\n    print(f\"- {vault.link(path)}\")\n";

/// Whether the file at `rel` is a script: shown in an editor of its own and run by the app.
pub fn is_script(rel: &Path) -> bool {
    rel.extension()
        .is_some_and(|x| x.eq_ignore_ascii_case("py"))
}

/// What runs the scripts of the vault for the core, installed by the frontend
/// (`Core::scripts`). The core tells it what the commands ask (`Command::RunScript`,
/// `StopScript`, `AllowScript`) and lets it work once a frame (`Core::tick`); what a script
/// asks of the vault, it does through the public interface of the core it is handed. While
/// it is asked, the core holds none (`Core::scripts` is empty): what moves then is its own
/// to follow, from the effects it is given back.
pub trait Host: std::any::Any {
    /// Run `source`, the script at `rel` of the vault in the folder `vault`, in place of
    /// the last run of it; `active` is the file the user was on when they ran it
    /// (`Core::script_subject`), `wake` wakes the frontend from another thread.
    fn start(
        &mut self,
        rel: PathBuf,
        source: String,
        vault: &Path,
        active: Option<PathBuf>,
        wake: fn(),
    );
    /// Stop the run of the script at `rel`; none: every run.
    fn stop(&mut self, rel: Option<&Path>);
    /// The user's word for the run of `rel` that waits for it: it goes on, or is stopped.
    fn allow(
        &mut self,
        core: &mut Core,
        rel: &Path,
        allow: bool,
        docs: &mut dyn Docs,
        out: &mut Vec<Effect>,
    );
    /// The user's answer to what the run of `rel` asks them (`Command::AnswerScript`).
    fn answer(
        &mut self,
        core: &mut Core,
        rel: &Path,
        answer: String,
        docs: &mut dyn Docs,
        out: &mut Vec<Effect>,
    );
    /// Once a frame: take in what the scripts printed, and answer what they asked.
    fn pump(&mut self, core: &mut Core, now: Instant, docs: &mut dyn Docs, out: &mut Vec<Effect>);
    /// The runs follow their scripts where those moved.
    fn moved(&mut self, remap: &dyn Fn(&Path) -> Option<PathBuf>);
    /// Another vault is opened: nothing is kept of any run.
    fn clear(&mut self);
    /// A run is there: asked for, starting, running or waiting for the user. Its Python reads
    /// the files itself whenever it likes, so a rename writes its links at once meanwhile.
    fn running(&self) -> bool;
}

impl Core {
    /// Ask what runs the scripts (`Core::scripts`), which is handed the core meanwhile.
    pub(crate) fn with_scripts(&mut self, f: impl FnOnce(&mut dyn Host, &mut Core)) {
        if let Some(mut host) = self.scripts.take() {
            f(host.as_mut(), self);
            self.scripts = Some(host);
        }
    }

    /// Run the script at `rel` (none: the one the active tab shows, or shows the output of),
    /// and show its output in a tab of its own. All that is typed is saved first: the script
    /// reads the vault's files as they are. A run of the script that still goes on is ended.
    pub(crate) fn run_script_into(
        &mut self,
        rel: Option<PathBuf>,
        docs: &mut dyn Docs,
        out: &mut Vec<Effect>,
    ) {
        let Some(rel) = rel.or_else(|| self.script_shown()) else {
            return out.push(Effect::Error {
                msg: tr("Open a script first: a Python file (.py) of the vault.").to_string(),
                file: None,
            });
        };
        let Some(folder) = self.vault.folder().map(Path::to_path_buf) else {
            return;
        };
        if !inside(&rel) || !is_script(&rel) {
            return out.push(Effect::Error {
                msg: tr("“{}” is no script of the vault. It was not run.")
                    .replace("{}", &rel_str(&rel)),
                file: None,
            });
        }
        self.flush_into(docs, out);
        // (what its tab shows, also where that could not be saved just now)
        let Some(source) = docs
            .text(&rel)
            .or_else(|| crate::fs::read_text(&folder.join(&rel)).ok())
        else {
            return out.push(Effect::Error {
                msg: tr("“{}” could not be read. It was not run.").replace("{}", &rel_str(&rel)),
                file: None,
            });
        };
        let (wake, active) = (self.wake, self.script_subject());
        let Some(host) = &mut self.scripts else {
            return;
        };
        host.start(rel.clone(), source, &folder, active, wake);
        self.show_into(Tab::Output(rel), true, false, docs, out);
    }

    /// The script the active tab shows, or shows the output of.
    fn script_shown(&self) -> Option<PathBuf> {
        match self.ws.tab() {
            Tab::Script(p) | Tab::Output(p) => Some(p),
            _ => None,
        }
    }

    /// The file a script that is run now is run "on" (`vault.active()`): the one the active
    /// tab shows, where that is no script (it was run from the palette); else the file that
    /// was shown last before the script or its output (the user went from it to the script).
    fn script_subject(&self) -> Option<PathBuf> {
        let subject = |t: &Tab| {
            t.file()
                .filter(|f| {
                    !is_script(f) && (self.vault.note(f).is_some() || self.vault.files.contains(f))
                })
                .cloned()
        };
        subject(&self.ws.tab()).or_else(|| {
            self.ws
                .hist
                .iter()
                .take(self.ws.hist_pos + 1)
                .rev()
                .find_map(subject)
        })
    }

    /// Stop the run of the script at `rel` (none: of the one the active tab shows; where
    /// that is no script, every run).
    pub(crate) fn stop_script(&mut self, rel: Option<PathBuf>) {
        let rel = rel.or_else(|| self.script_shown());
        if let Some(host) = &mut self.scripts {
            host.stop(rel.as_deref());
        }
    }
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
        self.held.insert(
            rel.to_path_buf(),
            Held {
                text: unify(text, Eol::Lf).into_owned(),
                rev: next_rev(),
            },
        );
    }
    /// The script holds `text` now, typed here. False where it held that already, or is not
    /// open: nothing to save (`Vault::edit_doc` is the caller's where it is true).
    pub fn edit(&mut self, rel: &Path, text: String) -> bool {
        match self.held.get_mut(rel) {
            Some(h) if h.text != text => {
                *h = Held {
                    text,
                    rev: next_rev(),
                };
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
    let mut ins: String = std::iter::once('\n')
        .chain(line.chars().take_while(|c| *c == ' ' || *c == '\t'))
        .collect();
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

#[cfg(test)]
mod tests {
    use super::*;

    /// An open script holds what is typed with `\n` alone, tells an edit from none, and
    /// follows its file where that is moved.
    #[test]
    fn open_scripts_hold_what_is_typed() {
        let mut open = Open::default();
        let (a, b) = (Path::new("Scripts/a.py"), Path::new("Scripts/b.py"));
        assert!(
            !open.edit(a, "x".into()),
            "not open: nothing takes the edit"
        );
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
