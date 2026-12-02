//! What the agent may change without asking (AIPLAN.md, T14). Changes come in kinds, each
//! asked for and allowed on its own — never per file, and never per piece of code. An
//! `edit` is one kind for notes and other files, and one for scripts. What Python does
//! (`run_python`) is told apart by what it changes: notes, other files, scripts, where files
//! are, and whether they are there at all — so that allowing Python to write notes does not
//! allow it to trash them, or to write code.
//!
//! A kind is allowed for a session (until the next one starts), or always for a vault: that
//! is kept in the app's data folder, not in the vault, until the user takes it back.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// A kind of change the agent asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Change {
    /// the `edit` tool on a note or another file: a text replaced, or the file made
    Edit,
    /// the `edit` tool on a script (`.py`): code that is run later, with what a script may do
    EditScript,
    /// Python that makes or changes notes: their text, properties, tasks
    PythonNotes,
    /// Python that makes or changes other files: bases, canvases, folders, a PDF
    PythonFiles,
    /// Python that makes or changes scripts
    PythonScripts,
    /// Python that renames or moves files
    PythonMove,
    /// Python that trashes files, or merges notes
    PythonDelete,
}

impl Change {
    /// All of them, in the order the settings list them.
    pub const ALL: [Change; 7] = [Change::Edit, Change::EditScript, Change::PythonNotes, Change::PythonFiles, Change::PythonScripts, Change::PythonMove, Change::PythonDelete];

    /// The kinds of what Python does, as the sandbox names them (`notes_script::Ask`).
    pub(crate) const PYTHON: [(notes_script::Ask, Change); 5] = [
        (notes_script::Ask::Notes, Change::PythonNotes),
        (notes_script::Ask::Files, Change::PythonFiles),
        (notes_script::Ask::Scripts, Change::PythonScripts),
        (notes_script::Ask::Move, Change::PythonMove),
        (notes_script::Ask::Delete, Change::PythonDelete),
    ];

    pub(crate) fn of(kind: notes_script::Ask) -> Change {
        Self::PYTHON.iter().find(|(k, _)| *k == kind).map_or(Change::PythonDelete, |(_, c)| *c)
    }

    /// What it is, as the user is asked for it and as the settings name it.
    pub fn label(&self) -> &'static str {
        notes_core::i18n::tr(match self {
            Change::Edit => "edit notes and files",
            Change::EditScript => "edit scripts",
            Change::PythonNotes => "create or change notes",
            Change::PythonFiles => "create or change other files (bases, canvases, folders)",
            Change::PythonScripts => "create or change scripts",
            Change::PythonMove => "rename or move files",
            Change::PythonDelete => "trash or merge files",
        })
    }
}

/// What the user answers when the agent asks before a change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    /// not this: the model is told, and goes on without it
    Reject,
    /// this once
    Allow,
    /// this and every later change of its kind, until this session ends
    AllowSession,
    /// this and every later change of its kind in this vault, until taken back in the settings
    AllowAlways,
}

/// The file in the app's data folder that keeps what is always allowed, by vault.
const FILE: &str = "agent-allowed.json";

/// What is allowed now.
#[derive(Default)]
pub struct Allowed {
    /// the vault `always` was read for
    vault: Option<PathBuf>,
    session: Vec<Change>,
    always: Vec<Change>,
}

impl Allowed {
    /// Changes of this kind are made without asking.
    pub fn has(&self, kind: Change) -> bool {
        self.session.contains(&kind) || self.always.contains(&kind)
    }

    /// The kinds that are always allowed in the open vault: what the settings list.
    pub fn always(&self) -> &[Change] {
        &self.always
    }

    /// The open vault is `vault`: what is always allowed in it is read, where it is another
    /// one than before (and nothing allowed for the session in the last one holds in it).
    pub(crate) fn follow(&mut self, vault: Option<&Path>) {
        if self.vault.as_deref() != vault {
            *self = Allowed { vault: vault.map(Path::to_path_buf), session: vec![], always: vault.map(|v| stored().remove(&key(v)).unwrap_or_default()).unwrap_or_default() };
        }
    }

    /// A new session: nothing is allowed for the session any more.
    pub(crate) fn new_session(&mut self) {
        self.session.clear();
    }

    pub(crate) fn allow_session(&mut self, kind: Change) {
        if !self.session.contains(&kind) {
            self.session.push(kind);
        }
    }

    /// `kind` is always allowed in the open vault from now on (`on`), or no longer. Why it
    /// could not be kept, where it could not: it holds for this run of the app all the same.
    pub(crate) fn set_always(&mut self, kind: Change, on: bool) -> std::io::Result<()> {
        self.always.retain(|k| *k != kind);
        if on {
            self.always.push(kind);
            self.always.sort();
        }
        let Some(vault) = &self.vault else { return Ok(()) };
        let mut all = stored();
        if self.always.is_empty() {
            all.remove(&key(vault));
        } else {
            all.insert(key(vault), self.always.clone());
        }
        let dir = notes_core::settings::data_dir().ok_or_else(|| std::io::Error::other("the app has no data folder"))?;
        std::fs::create_dir_all(&dir)?;
        let text = serde_json::to_string_pretty(&all).map_err(std::io::Error::other)? + "\n";
        notes_core::fs::write_replacing(&dir.join(FILE), text.as_bytes())
    }
}

/// How a vault is named in the file.
fn key(vault: &Path) -> String {
    vault.to_string_lossy().into_owned()
}

/// What the file holds; nothing where it is not there or cannot be read (then nothing is
/// allowed, and the user is asked).
fn stored() -> BTreeMap<String, Vec<Change>> {
    notes_core::settings::data_dir().and_then(|d| std::fs::read_to_string(d.join(FILE)).ok()).and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use notes_core::test_hooks::DATA_DIR;

    /// What is allowed for a session ends with it; what is always allowed is kept by vault,
    /// outside the vault, and can be taken back.
    #[test]
    fn what_is_allowed_is_kept_by_kind_session_and_vault() {
        let dir = notes_core::test_hooks::temp_dir().join(format!("nv-agent-allow-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        DATA_DIR.set(Some(dir.clone()));
        let (a, b) = (dir.join("A"), dir.join("B"));

        let mut allowed = Allowed::default();
        allowed.follow(Some(&a));
        assert!(Change::ALL.iter().all(|k| !allowed.has(*k)));
        allowed.allow_session(Change::Edit);
        allowed.set_always(Change::PythonNotes, true).unwrap();
        assert!(allowed.has(Change::Edit) && allowed.has(Change::PythonNotes) && !allowed.has(Change::PythonDelete));
        allowed.new_session();
        assert!(!allowed.has(Change::Edit) && allowed.has(Change::PythonNotes));

        // another vault: nothing of it; and the first one again, as another run of the app finds it
        allowed.allow_session(Change::PythonDelete);
        allowed.follow(Some(&b));
        assert!(Change::ALL.iter().all(|k| !allowed.has(*k)));
        let mut later = Allowed::default();
        later.follow(Some(&a));
        assert_eq!(later.always(), [Change::PythonNotes]);
        assert!(!later.has(Change::PythonDelete));
        assert_eq!(std::fs::read_to_string(dir.join(FILE)).unwrap().matches("python_notes").count(), 1);

        // taken back
        later.set_always(Change::PythonNotes, false).unwrap();
        let mut last = Allowed::default();
        last.follow(Some(&a));
        assert!(last.always().is_empty() && !std::fs::read_to_string(dir.join(FILE)).unwrap().contains("python"));
        DATA_DIR.set(None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
