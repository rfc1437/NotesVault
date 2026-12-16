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
        Limits {
            memory: 512 << 20,
            seconds: 600,
        }
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum ToWorker {
    /// Run `source`, the script at `path` (in the vault, with `/`), with the vault folder
    /// `vault` to read from.
    Start {
        path: String,
        source: String,
        vault: String,
        limits: Limits,
    },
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
    Call {
        name: String,
        args: Vec<Value>,
        kwargs: Map<String, Value>,
    },
    /// The script is over: with this error (its traceback, as Python prints it), or none.
    Done { error: Option<String> },
}

/// The functions of the `vault` module, each with how it is called and what it does: what the
/// runner offers to a script (`import vault`), what the app answers (`crate::api`), and what
/// the documentation lists (docs/features/scripts.md, checked against this by a test).
pub const API: &[(&str, &str, &str)] = &[
    ("notes", "notes()", "The paths of all notes."),
    (
        "files",
        "files()",
        "The paths of all other files (attachments, canvases, bases, scripts).",
    ),
    (
        "glob",
        "glob(pattern)",
        "The paths of the notes and files that match the pattern (`*`, `?`, `**`).",
    ),
    (
        "read",
        "read(path)",
        "The text of a note or text file, as the app holds it. A workbook (xlsx, xls, ods), a document (docx) or a presentation (pptx) as Markdown.",
    ),
    (
        "search",
        "search(query)",
        "The lines that contain the query: a list of {path, line, text}.",
    ),
    (
        "resolve",
        "resolve(link)",
        "The path a wiki link target leads to, or None.",
    ),
    (
        "link",
        "link(path)",
        "A wiki link to the file, as the app would write it.",
    ),
    (
        "backlinks",
        "backlinks(path)",
        "The paths of the notes that link to the file.",
    ),
    (
        "links",
        "links(path)",
        "The links of a note: a list of {target, path}.",
    ),
    (
        "tags",
        "tags()",
        "Every tag of the vault with how many notes carry it.",
    ),
    (
        "properties",
        "properties(path)",
        "The properties of a note.",
    ),
    (
        "active",
        "active()",
        "The path of the file that was shown when the script was run, or None.",
    ),
    (
        "ask",
        "ask(prompt, default=\"\")",
        "Ask the user for a text, and wait for it.",
    ),
    (
        "pick",
        "pick(prompt, options)",
        "Let the user pick one of the options (a list of str), and wait for it.",
    ),
    ("folders", "folders()", "The paths of all folders."),
    (
        "exists",
        "exists(path)",
        "Whether a note, file or folder is at the path.",
    ),
    (
        "info",
        "info(path)",
        "What the app knows of a file: {path, name, folder, ext, size, created, modified, tags, links, embeds}.",
    ),
    (
        "headings",
        "headings(path)",
        "The headings of a note: a list of {level, text, line}.",
    ),
    ("templates", "templates()", "The paths of the templates."),
    (
        "bookmarks",
        "bookmarks()",
        "The paths of the bookmarked files.",
    ),
    (
        "base",
        "base(path, view=None)",
        "The rows of a view of a base: {view, columns, labels, rows, groups, total, errors}.",
    ),
    (
        "query",
        "query(text, view=None)",
        "As base(), for a base given as text (YAML) that is no file.",
    ),
    (
        "base_csv",
        "base_csv(path, view=None)",
        "The rows of a view of a base as CSV text.",
    ),
    (
        "base_markdown",
        "base_markdown(path, view=None)",
        "The rows of a view of a base as a Markdown table.",
    ),
    (
        "base_views",
        "base_views(path)",
        "The views of a base, each as its file writes it: {type, name, order, sort, ...}.",
    ),
    (
        "canvas",
        "canvas(path)",
        "A canvas: {nodes, edges}, as its file holds them.",
    ),
    (
        "create",
        "create(path, text=\"\")",
        "Make a new file; fails where one is there already.",
    ),
    (
        "write",
        "write(path, text)",
        "Replace the text of a note, or make the file.",
    ),
    (
        "append",
        "append(path, text)",
        "Add text at the end of a note.",
    ),
    (
        "insert",
        "insert(path, line, text)",
        "Insert text into a note before the line (from 0).",
    ),
    (
        "set_property",
        "set_property(path, key, value)",
        "Set a property of a note; None removes it.",
    ),
    (
        "open",
        "open(path, line=None)",
        "Show the file in a tab, a note at the line where one is given.",
    ),
    (
        "create_folder",
        "create_folder(path)",
        "Make a folder, with the folders above it; one that is there stays.",
    ),
    (
        "daily",
        "daily()",
        "The path of today's daily note, made where there is none.",
    ),
    (
        "unique_note",
        "unique_note()",
        "Make a note named by the current time, and return its path.",
    ),
    (
        "insert_template",
        "insert_template(path, template, line=None)",
        "Insert a template into a note, before the line or at its end.",
    ),
    (
        "toggle_task",
        "toggle_task(path, line)",
        "Check or uncheck the task in the line; True where it is checked now.",
    ),
    (
        "bookmark",
        "bookmark(path, on=True)",
        "Bookmark a file, or take its bookmark away.",
    ),
    (
        "export_pdf",
        "export_pdf(paths, out)",
        "Write a note, or several, as one PDF file in the vault; fails where the file is there.",
    ),
    (
        "create_base",
        "create_base(path)",
        "Make a new base with one table; fails where a file is there.",
    ),
    (
        "add_view",
        "add_view(path, name, type=\"table\", options=None)",
        "Add a view to a base.",
    ),
    (
        "set_view",
        "set_view(path, view, options)",
        "Set options of a view of a base; None removes one.",
    ),
    (
        "remove_view",
        "remove_view(path, view)",
        "Remove a view of a base.",
    ),
    (
        "set_base_filter",
        "set_base_filter(path, filter)",
        "Set the filter of a base for all its views; None removes it.",
    ),
    (
        "set_formula",
        "set_formula(path, name, formula)",
        "Set a formula of a base; None removes it.",
    ),
    (
        "create_canvas",
        "create_canvas(path)",
        "Make a new empty canvas; fails where a file is there.",
    ),
    (
        "canvas_add",
        "canvas_add(path, text=None, file=None, url=None, label=None, x=None, y=None, width=None, height=None, color=None)",
        "Add a card to a canvas, and return its id.",
    ),
    (
        "canvas_connect",
        "canvas_connect(path, from_card, to_card, label=None, color=None)",
        "Draw an arrow between two cards of a canvas, and return its id.",
    ),
    (
        "rename",
        "rename(path, name)",
        "Rename a file or folder, rewriting the links to it. Asks the user.",
    ),
    (
        "move",
        "move(path, folder)",
        "Move a file or folder into another folder. Asks the user.",
    ),
    (
        "trash",
        "trash(path)",
        "Move a file or folder to the vault's trash. Asks the user.",
    ),
    (
        "merge",
        "merge(path, into)",
        "Append a note to another one, point the links at that, and trash the note. Asks the user.",
    ),
];

/// The functions of `API` that change the vault without taking a file away from where it
/// is. What kind of change a call of one makes — to a note, a script, another file — is
/// told by `crate::kind_of`: what code of the agent's must be allowed before it makes it.
/// Those that take files away (`rename`, `move`, `trash`, `merge`) are kinds of their own.
pub const CHANGES: &[&str] = &[
    "create",
    "write",
    "append",
    "insert",
    "set_property",
    "create_folder",
    "daily",
    "unique_note",
    "insert_template",
    "toggle_task",
    "bookmark",
    "export_pdf",
    "create_base",
    "add_view",
    "set_view",
    "remove_view",
    "set_base_filter",
    "set_formula",
    "create_canvas",
    "canvas_add",
    "canvas_connect",
];

/// The functions of `API` that take a file away from where it is.
pub const TAKES: &[&str] = &["rename", "move", "trash", "merge"];

/// The functions of `API` that change nothing of the vault: every other one is in `CHANGES`
/// or `TAKES`. Named, not left over, so that a function added to `API` is put in one of the
/// three by whoever adds it (a test checks).
pub const READS: &[&str] = &[
    "notes",
    "files",
    "glob",
    "read",
    "search",
    "resolve",
    "link",
    "backlinks",
    "links",
    "tags",
    "properties",
    "active",
    "ask",
    "pick",
    "folders",
    "exists",
    "info",
    "headings",
    "templates",
    "bookmarks",
    "base",
    "query",
    "base_csv",
    "base_markdown",
    "base_views",
    "canvas",
    "open",
];

#[cfg(test)]
mod tests {
    use super::*;

    /// Every function of the module is known to read, to change, or to take away: what the
    /// agent's code is asked for depends on it.
    #[test]
    fn every_function_reads_changes_or_takes() {
        for (name, _, _) in API {
            let kinds = [READS, CHANGES, TAKES]
                .iter()
                .filter(|k| k.contains(name))
                .count();
            assert_eq!(
                kinds, 1,
                "vault.{name} must be in exactly one of READS, CHANGES and TAKES"
            );
        }
        for name in READS.iter().chain(CHANGES).chain(TAKES) {
            assert!(
                API.iter().any(|(n, _, _)| n == name),
                "{name} is no function of the module"
            );
        }
    }

    /// The documentation of the `vault` module lists every function a script can call.
    #[test]
    fn every_function_is_documented() {
        let page = std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/features/scripts.md"),
        )
        .unwrap();
        for (name, call, _) in API {
            assert!(call.starts_with(&format!("{name}(")), "{call}");
            assert!(
                page.contains(&format!("`vault.{call}`")),
                "docs/features/scripts.md does not list vault.{call}"
            );
        }
    }

    /// Each message is one line, and read back as it was written.
    #[test]
    fn messages_are_single_lines() {
        let to = [
            ToWorker::Start {
                path: "Scripts/a.py".into(),
                source: "print('a\\nb')\n\"\"\"x\"\"\"".into(),
                vault: "C:\\v".into(),
                limits: Limits::default(),
            },
            ToWorker::Return(serde_json::json!({"a": [1, null, "x\ny"]})),
            ToWorker::Raise {
                kind: "ValueError".into(),
                msg: "no\nway".into(),
            },
        ];
        for m in to {
            let line = serde_json::to_string(&m).unwrap();
            assert!(!line.contains('\n'), "{line}");
            assert_eq!(serde_json::from_str::<ToWorker>(&line).unwrap(), m);
        }
        let from = [
            FromWorker::Out("a\nb\n".into()),
            FromWorker::Call {
                name: "read".into(),
                args: vec!["A.md".into()],
                kwargs: Map::new(),
            },
            FromWorker::Done { error: None },
            FromWorker::Done {
                error: Some("Traceback\n  x".into()),
            },
        ];
        for m in from {
            let line = serde_json::to_string(&m).unwrap();
            assert!(!line.contains('\n'), "{line}");
            assert_eq!(serde_json::from_str::<FromWorker>(&line).unwrap(), m);
        }
    }
}
