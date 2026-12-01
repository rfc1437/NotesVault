//! What the app and the program that runs a script (`notes-vault-script`) tell each other:
//! one JSON value on a line, each way. The app starts the run (`ToWorker::Start`); the runner
//! tells what the script prints (`FromWorker::Out`), asks for each call of the `vault` module
//! (`FromWorker::Call`) and waits for the answer (`ToWorker::Return`, `ToWorker::Raise`), and
//! says when the script is over (`FromWorker::Done`). One call at a time: a script does
//! nothing else while it waits.
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// The bounds of a run, kept by the runner.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq)]
pub struct Limits {
    /// the memory the script may hold, in bytes
    pub memory: usize,
    /// how long it may compute, in seconds (the time the app takes to answer is not counted)
    pub seconds: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Limits { memory: 512 << 20, seconds: 600 }
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum ToWorker {
    /// Run `source`, the script at `path` (in the vault, with `/`), with the vault folder
    /// `vault` to read from.
    Start { path: String, source: String, vault: String, limits: Limits },
    /// The call returns this.
    Return(Value),
    /// The call raises an exception of the Python type `kind` (`ValueError`, `OSError`…).
    Raise { kind: String, msg: String },
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum FromWorker {
    /// The script printed this.
    Out(String),
    /// The script called `vault.<name>(*args, **kwargs)`.
    Call { name: String, args: Vec<Value>, kwargs: Map<String, Value> },
    /// The script is over: with this error (its traceback, as Python prints it), or none.
    Done { error: Option<String> },
}

/// The functions of the `vault` module, each with how it is called and what it does: what the
/// runner offers to a script (`import vault`), what the app answers (`crate::api`), and what
/// the documentation lists (docs/features/scripts.md, checked against this by a test).
pub const API: &[(&str, &str, &str)] = &[
    ("notes", "notes()", "The paths of all notes."),
    ("files", "files()", "The paths of all other files (attachments, canvases, bases, scripts)."),
    ("glob", "glob(pattern)", "The paths of the notes and files that match the pattern (`*`, `?`, `**`)."),
    ("read", "read(path)", "The text of a note or text file, as the app holds it."),
    ("search", "search(query)", "The lines that contain the query: a list of {path, line, text}."),
    ("resolve", "resolve(link)", "The path a wiki link target leads to, or None."),
    ("link", "link(path)", "A wiki link to the file, as the app would write it."),
    ("backlinks", "backlinks(path)", "The paths of the notes that link to the file."),
    ("links", "links(path)", "The links of a note: a list of {target, path}."),
    ("tags", "tags()", "Every tag of the vault with how many notes carry it."),
    ("properties", "properties(path)", "The properties of a note."),
    ("create", "create(path, text=\"\")", "Make a new file; fails where one is there already."),
    ("write", "write(path, text)", "Replace the text of a note, or make the file."),
    ("append", "append(path, text)", "Add text at the end of a note."),
    ("insert", "insert(path, line, text)", "Insert text into a note before the line (from 0)."),
    ("set_property", "set_property(path, key, value)", "Set a property of a note; None removes it."),
    ("open", "open(path)", "Show the file in a tab."),
    ("rename", "rename(path, name)", "Rename a file or folder, rewriting the links to it. Asks the user."),
    ("move", "move(path, folder)", "Move a file or folder into another folder. Asks the user."),
    ("trash", "trash(path)", "Move a file or folder to the vault's trash. Asks the user."),
];

#[cfg(test)]
mod tests {
    use super::*;

    /// The documentation of the `vault` module lists every function a script can call.
    #[test]
    fn every_function_is_documented() {
        let page = std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/features/scripts.md")).unwrap();
        for (name, call, _) in API {
            assert!(call.starts_with(&format!("{name}(")), "{call}");
            assert!(page.contains(&format!("`vault.{call}`")), "docs/features/scripts.md does not list vault.{call}");
        }
    }

    /// Each message is one line, and read back as it was written.
    #[test]
    fn messages_are_single_lines() {
        let to = [ToWorker::Start { path: "Scripts/a.py".into(), source: "print('a\\nb')\n\"\"\"x\"\"\"".into(), vault: "C:\\v".into(), limits: Limits::default() }, ToWorker::Return(serde_json::json!({"a": [1, null, "x\ny"]})), ToWorker::Raise { kind: "ValueError".into(), msg: "no\nway".into() }];
        for m in to {
            let line = serde_json::to_string(&m).unwrap();
            assert!(!line.contains('\n'), "{line}");
            assert_eq!(serde_json::from_str::<ToWorker>(&line).unwrap(), m);
        }
        let from = [FromWorker::Out("a\nb\n".into()), FromWorker::Call { name: "read".into(), args: vec!["A.md".into()], kwargs: Map::new() }, FromWorker::Done { error: None }, FromWorker::Done { error: Some("Traceback\n  x".into()) }];
        for m in from {
            let line = serde_json::to_string(&m).unwrap();
            assert!(!line.contains('\n'), "{line}");
            assert_eq!(serde_json::from_str::<FromWorker>(&line).unwrap(), m);
        }
    }
}
