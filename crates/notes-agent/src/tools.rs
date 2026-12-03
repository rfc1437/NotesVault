//! The tools of the agent: what the model can ask of the vault. Each is answered on the
//! thread the core lives on (`crate::Agent::pump`), on the public interface of the core, as
//! a command of the user's is.
//!
//! Three only read: `glob`, `search`, `read` (`run`). Two change the vault, and are asked
//! for first (`crate::allow`): `edit` replaces a text in a file (`plan_edit` says what would
//! be done, `crate::Agent` does it once it may), and `run_python` runs code in the sandbox
//! the scripts of a vault run in. What a tool gives back is text, cut to a bound with a
//! line that says so: one call cannot fill the context.
use notes_core::app::Core;
use notes_core::paths::{inside, rel_str};
use notes_core::vault::Docs;
use serde_json::{Map, Value, json};
use std::path::{Component, Path, PathBuf};

/// A tool as the model is told of it.
pub struct Tool {
    pub name: &'static str,
    pub description: &'static str,
    /// the JSON Schema of its arguments
    pub parameters: fn() -> Value,
}

/// The tools there are.
pub const TOOLS: [Tool; 5] = [
    Tool {
        name: "glob",
        description: "List the notes and files of the vault whose path matches a pattern. `*` is any run of characters in a name, `?` one character, `**` any run of folders: `**/*.md` is every note, `Projects/**` everything under Projects. Paths are relative to the vault.",
        parameters: || {
            json!({
                "type": "object",
                "properties": {"pattern": {"type": "string", "description": "The pattern, for example **/*.md"}},
                "required": ["pattern"],
            })
        },
    },
    Tool {
        name: "search",
        description: "Find the lines of notes that contain a text (upper and lower case are the same). Gives path:line: text for each. A note whose name contains the text is listed too.",
        parameters: || {
            json!({
                "type": "object",
                "properties": {
                    "query": {"type": "string", "description": "The text to look for"},
                    "path": {"type": "string", "description": "Stay in this folder, or in the paths that match this pattern"},
                    "limit": {"type": "integer", "description": "How many lines at most (50 where not given)"},
                },
                "required": ["query"],
            })
        },
    },
    Tool {
        name: "read",
        description: "Read a note or a text file of the vault, with line numbers. Long files are given in parts: ask for the next with `offset`. A workbook (xlsx, xls, ods) is given as Markdown, a table per sheet, and a document (docx) or a presentation (pptx) as Markdown too: they can be read and not edited. A skill is read the same way, under the path `skill:<name>`.",
        parameters: || {
            json!({
                "type": "object",
                "properties": {
                    "path": {"type": "string", "description": "The path in the vault, for example Projects/Plan.md"},
                    "offset": {"type": "integer", "description": "The first line to give, from 1"},
                    "limit": {"type": "integer", "description": "How many lines at most (400 where not given)"},
                },
                "required": ["path"],
            })
        },
    },
    Tool {
        name: "edit",
        description: "Replace a text in a note or text file of the vault. `old` must be in the file exactly as given (blanks and line breaks included, without the line numbers `read` shows) and only once, unless `all` is true. To make a new file, give its path, an empty `old`, and its text as `new`. The user may be asked before the change is made.",
        parameters: || {
            json!({
                "type": "object",
                "properties": {
                    "path": {"type": "string", "description": "The path in the vault"},
                    "old": {"type": "string", "description": "The text to replace; empty to make a new file"},
                    "new": {"type": "string", "description": "The text that takes its place"},
                    "all": {"type": "boolean", "description": "Replace every place `old` is at, not only one"},
                },
                "required": ["path", "old", "new"],
            })
        },
    },
    Tool {
        name: "run_python",
        description: "Run Python code in a sandbox with the module `vault`, and get back what it printed. For everything the other tools cannot do, and for work over many files: properties, tags, backlinks, tasks, bases, canvases, renaming and moving. No packages, no network. Read the skill `skill:vault-python` before the first use. Before it runs, the app works out what the code would change, and asks the user where that is not allowed yet.",
        parameters: || {
            json!({
                "type": "object",
                "properties": {"code": {"type": "string", "description": "The code to run. It starts with `import vault`, and prints what you want to know."}},
                "required": ["code"],
            })
        },
    },
];

/// How many paths `glob` gives at most.
pub const MAX_PATHS: usize = 500;
/// How many lines `search` gives where none is asked, and at most.
pub const SEARCH_LINES: usize = 50;
pub const MAX_SEARCH_LINES: usize = 500;
/// How many lines `read` gives where none is asked.
pub const READ_LINES: usize = 400;

/// How many lines `read` gives at most: as the settings say (`Limits::agent_lines`).
pub fn max_read_lines() -> usize {
    notes_core::content::within(notes_core::content::limits().agent_lines, 0)
}

/// How many bytes any tool gives at most: as the settings say (`Limits::agent_kb`).
pub fn max_bytes() -> usize {
    notes_core::content::within(notes_core::content::limits().agent_kb, 10)
}

/// What the model asked for, and could not have: told to it, not to the user.
pub type Refused = String;

/// Do what the tool `name`, one that only reads, is asked with `args`, and give its answer:
/// text for the model. An error is one for the model too (a file that is not there, an
/// argument that is missing): it goes on with that.
pub fn run(core: &Core, docs: &dyn Docs, name: &str, args: &Map<String, Value>) -> Result<String, Refused> {
    let text = match name {
        "glob" => glob(core, text_arg(args, "pattern")?),
        "search" => search(core, text_arg(args, "query")?, opt_text(args, "path")?, opt_count(args, "limit")?)?,
        "read" => read(core, docs, text_arg(args, "path")?, opt_count(args, "offset")?, opt_count(args, "limit")?)?,
        _ => return Err(format!("There is no tool “{name}”. The tools are: {}.", TOOLS.iter().map(|t| t.name).collect::<Vec<_>>().join(", "))),
    };
    Ok(bounded(text))
}

/// One line that says what a call does, for where it is shown folded: `read Projects/Plan.md`.
pub fn summary(name: &str, args: &Map<String, Value>) -> String {
    let main = match name {
        "glob" => "pattern",
        "search" => "query",
        // (its first line says what it is about, as far as one line can)
        "run_python" => return format!("{name} {}", args.get("code").and_then(Value::as_str).and_then(|c| c.lines().find(|l| !l.trim().is_empty() && l.trim() != "import vault")).unwrap_or_default().trim()).trim_end().to_string(),
        _ => "path",
    };
    match args.get(main).and_then(Value::as_str) {
        Some(what) => format!("{name} {what}"),
        None => name.to_string(),
    }
}

fn text_arg<'a>(args: &'a Map<String, Value>, key: &str) -> Result<&'a str, Refused> {
    opt_text(args, key)?.ok_or_else(|| format!("The argument “{key}” is missing."))
}

fn opt_text<'a>(args: &'a Map<String, Value>, key: &str) -> Result<Option<&'a str>, Refused> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s)),
        Some(_) => Err(format!("The argument “{key}” must be a text.")),
    }
}

/// A count: a whole number that is not negative (also written as a text, as some models do).
fn opt_count(args: &Map<String, Value>, key: &str) -> Result<Option<usize>, Refused> {
    let n = match args.get(key) {
        None | Some(Value::Null) => return Ok(None),
        Some(Value::Number(n)) => n.as_u64(),
        Some(Value::String(s)) => s.trim().parse().ok(),
        Some(_) => None,
    };
    n.and_then(|n| usize::try_from(n).ok()).map(Some).ok_or_else(|| format!("The argument “{key}” must be a whole number, 0 or more."))
}

/// The path in the vault that `text` names: with `/` or `\` between its folders, inside the
/// vault, and in no folder whose name starts with a dot (`.obsidian`, `.trash`), as for scripts.
fn rel_arg(text: &str) -> Result<PathBuf, Refused> {
    let rel: PathBuf = text.trim().replace('\\', "/").split('/').filter(|p| !p.is_empty() && *p != ".").collect();
    let hidden = rel.components().any(|c| matches!(c, Component::Normal(n) if n.to_string_lossy().starts_with('.')));
    if !inside(&rel) || hidden {
        return Err(format!("“{text}” is no path of the vault: paths are relative to the vault, and folders that start with a dot are not read."));
    }
    Ok(rel)
}

/// `text`, cut to what a tool may give, at the end of a line where there is one.
pub fn bounded(mut text: String) -> String {
    let max = max_bytes();
    if text.len() <= max {
        return text;
    }
    let mut at = max;
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    let at = text[..at].rfind('\n').map_or(at, |i| i + 1);
    text.truncate(at);
    text.push_str("[Cut here: the answer was longer than a tool may give. Ask for less at once.]\n");
    text
}

fn glob(core: &Core, pattern: &str) -> String {
    let mut found: Vec<String> = core.vault.notes().iter().map(|n| &n.rel).chain(&core.vault.files).map(|p| rel_str(p)).filter(|p| notes_script::glob_match(pattern, p)).collect();
    found.sort();
    if found.is_empty() {
        return format!("Nothing matches “{pattern}”.\n");
    }
    let more = found.len().saturating_sub(MAX_PATHS);
    found.truncate(MAX_PATHS);
    let mut text = found.join("\n") + "\n";
    if more > 0 {
        text.push_str(&format!("[{more} more: use a narrower pattern.]\n"));
    }
    text
}

fn search(core: &Core, query: &str, within: Option<&str>, limit: Option<usize>) -> Result<String, Refused> {
    if query.trim().is_empty() {
        return Err("The query is empty.".into());
    }
    let limit = limit.unwrap_or(SEARCH_LINES).clamp(1, MAX_SEARCH_LINES);
    // (a folder, or a pattern as `glob` takes it)
    let within = within.map(|w| w.trim().replace('\\', "/").trim_matches('/').to_lowercase()).filter(|w| !w.is_empty());
    let stays = |path: &str| match &within {
        None => true,
        Some(w) if w.contains(['*', '?']) => notes_script::glob_match(w, path),
        Some(w) => {
            let path = path.to_lowercase();
            path == *w || path.strip_prefix(w.as_str()).is_some_and(|rest| rest.starts_with('/'))
        }
    };
    let found = core.vault.search_lines(&query.to_lowercase());
    let notes = core.vault.notes();
    let (mut lines, mut more) = (vec![], 0usize);
    for (i, hits) in found.iter() {
        let Some(path) = notes.get(*i).map(|n| rel_str(&n.rel)).filter(|p| stays(p)) else { continue };
        // (found by its name alone: the note itself is the hit)
        let hits: Vec<String> = if hits.is_empty() { vec![path.clone()] } else { hits.iter().map(|(line, text)| format!("{path}:{}: {text}", line + 1)).collect() };
        for hit in hits {
            if lines.len() < limit {
                lines.push(hit);
            } else {
                more += 1;
            }
        }
    }
    if lines.is_empty() {
        return Ok(format!("Nothing contains “{query}”.\n"));
    }
    let mut text = lines.join("\n") + "\n";
    if more > 0 {
        text.push_str(&format!("[{more} more lines: raise `limit`, or stay in a folder with `path`.]\n"));
    }
    Ok(text)
}

/// How much of what `read` may give is left for what it says after the lines.
pub(crate) const READ_NOTES: usize = 200;

fn read(core: &Core, docs: &dyn Docs, path: &str, offset: Option<usize>, limit: Option<usize>) -> Result<String, Refused> {
    let first = offset.unwrap_or(1).max(1);
    let count = limit.unwrap_or(READ_LINES).clamp(1, max_read_lines());
    // (a skill, which is no file, or a file of the vault)
    let (name, source) = match crate::skills::read(core, path) {
        Some(skill) => (path.trim().to_string(), Source::Held(skill?)),
        None => {
            let rel = rel_arg(path)?;
            (rel_str(&rel), file_source(core, docs, &rel)?)
        }
    };
    let no_text = || format!("“{name}” is no text file.");
    match source {
        // (all of it is here anyway: how many lines it has is told)
        Source::Held(text) => numbered(&name, &mut text.as_bytes(), first, count, Some(text.lines().count())),
        Source::Disk(at) => {
            let file = notes_core::fs::open_read(&at).map_err(|_| no_text())?;
            numbered(&name, &mut std::io::BufReader::new(file), first, count, None)
        }
    }
    .unwrap_or_else(|_| Err(no_text()))
}

/// Where the text `read` gives is.
enum Source {
    /// held by the app: a note or an open editor with what is typed and not saved yet, a
    /// skill, Markdown made from a file that is no text
    Held(String),
    /// in this file, of which only what is asked for is taken in
    Disk(PathBuf),
}

/// Pass over the next line of `from`, holding nothing of it. False at the end of `from`.
fn skip_line(from: &mut dyn std::io::BufRead) -> std::io::Result<bool> {
    let mut any = false;
    loop {
        let buf = from.fill_buf()?;
        if buf.is_empty() {
            return Ok(any);
        }
        any = true;
        let end = buf.iter().position(|b| *b == b'\n');
        let used = end.map_or(buf.len(), |i| i + 1);
        from.consume(used);
        if end.is_some() {
            return Ok(true);
        }
    }
}

/// The next line of `from` into `line`, without its end: of a line longer than `keep` bytes
/// only that many are taken, and `from` is read no further — the rest of the line is not
/// passed over, however long it is, so `from` stands inside the line then. Whether it was
/// cut so; none at the end of `from`.
fn take_line(from: &mut dyn std::io::BufRead, keep: usize, line: &mut Vec<u8>) -> std::io::Result<Option<bool>> {
    line.clear();
    let mut any = false;
    loop {
        let buf = from.fill_buf()?;
        if buf.is_empty() {
            return Ok(any.then_some(false));
        }
        any = true;
        let room = keep - line.len();
        if room == 0 {
            // (full: the line is whole where it ends right here, else it is cut)
            let end = if buf.starts_with(b"\r\n") { 2 } else { usize::from(buf[0] == b'\n') };
            from.consume(end);
            return Ok(Some(end == 0));
        }
        let end = buf.iter().take(room).position(|b| *b == b'\n');
        let part = &buf[..end.unwrap_or(buf.len().min(room))];
        line.extend_from_slice(part);
        let used = part.len() + usize::from(end.is_some());
        from.consume(used);
        if end.is_some() {
            return Ok(Some(false));
        }
    }
}

/// The lines of `from` from line `first` on, `count` at most and no more than a tool may
/// give (`max_bytes`), each with its number: what `read` answers for the text “`name`”.
/// Nothing of `from` is held but the lines given, and it is read no further than the line
/// after them, nor into a line further than what is given of it: a long file costs what is
/// asked of it, and so does a long line. A line that does not fit after the lines before
/// it begins the next part; one longer than a tool may give at all is given cut, and said
/// to be (what comes after it is not known then, unless `total` says). `total`: how many lines there are, where that is known without
/// reading on. An error of the system's where `from` cannot be read, or is no text.
pub(crate) fn numbered(name: &str, from: &mut dyn std::io::BufRead, first: usize, count: usize, total: Option<usize>) -> std::io::Result<Result<String, Refused>> {
    let room = max_bytes().saturating_sub(READ_NOTES);
    let (mut out, mut line, mut at) = (String::new(), vec![], 0usize);
    // (the lines before: passed over, none of them held)
    while at + 1 < first && skip_line(from)? {
        at += 1;
    }
    if from.fill_buf()?.is_empty() {
        return Ok(if at == 0 { Ok(format!("“{name}” is empty.\n")) } else { Err(format!("“{name}” has {at} lines: there is no line {first}.")) });
    }
    let (mut more, mut within) = (false, false);
    for given in 0..count {
        // (what is left of the room, less a line number)
        let left = room.saturating_sub(out.len() + 8);
        if from.fill_buf()?.is_empty() {
            break;
        }
        more = given > 0 && left == 0;
        if more {
            break;
        }
        let cut = take_line(from, left.max(1), &mut line)?.unwrap_or_default();
        let text = match std::str::from_utf8(&line) {
            Ok(text) => text,
            // (cut inside a character: up to it)
            Err(e) if cut && e.error_len().is_none() => std::str::from_utf8(&line[..e.valid_up_to()]).unwrap_or_default(),
            Err(_) => return Err(std::io::ErrorKind::InvalidData.into()),
        };
        more = cut && given > 0;
        if more {
            break; // (the first line of the next part)
        }
        at += 1;
        out.push_str(&format!("{at:>5}\t{}\n", text.strip_suffix('\r').unwrap_or(text)));
        if cut {
            // (`from` stands inside the line: whether lines follow is not looked for)
            within = true;
            let after = if total.is_some() { String::new() } else { format!(" Whether lines follow it was not looked for: read on with offset {}.", at + 1) };
            out.push_str(&format!("[Line {at} is longer than a tool may give: this is its start.{after}]\n"));
            break;
        }
    }
    match total {
        Some(total) if at < total => out.push_str(&format!("[Lines {first} to {at} of {total}: read on with offset {}.]\n", at + 1)),
        None if within => {}
        None if more || !from.fill_buf()?.is_empty() => out.push_str(&format!("[Lines {first} to {at}, and there are more: read on with offset {}.]\n", at + 1)),
        _ => {}
    }
    Ok(Ok(out))
}

/// Where the text of the note or text file at `rel` is, as the app holds it: also what is
/// typed and not saved yet.
fn file_source(core: &Core, docs: &dyn Docs, rel: &Path) -> Result<Source, Refused> {
    if let Some(n) = core.vault.note(rel) {
        return Ok(Source::Held(n.text.clone()));
    }
    if !core.vault.files.iter().any(|f| f == rel) {
        return Err(format!("There is no “{}” in the vault. Use glob to find it.", rel_str(rel)));
    }
    // (a file that is no text and can be read as one: Markdown made from it)
    if notes_core::content::is_converted(rel) {
        return core.vault.folder().and_then(|v| notes_core::content::read_markdown(&v.join(rel))).map(Source::Held).ok_or_else(|| format!("“{}” could not be read: it is damaged, protected or too large.", rel_str(rel)));
    }
    match (docs.text(rel), core.vault.folder()) {
        (Some(text), _) => Ok(Source::Held(text)),
        (None, Some(v)) => Ok(Source::Disk(v.join(rel))),
        (None, None) => Err(format!("“{}” is no text file.", rel_str(rel))),
    }
}

/// The whole text of the note or text file at `rel` as the app holds it (`file_source`):
/// what an edit is worked out from.
fn file_text(core: &Core, docs: &dyn Docs, rel: &Path) -> Result<String, Refused> {
    match file_source(core, docs, rel)? {
        Source::Held(text) => Ok(text),
        Source::Disk(at) => notes_core::fs::read_text(&at).map_err(|_| format!("“{}” is no text file.", rel_str(rel))),
    }
}

/// A change `edit` was asked for, worked out and not made yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edit {
    pub rel: PathBuf,
    /// what the file holds once it is made
    pub text: String,
    /// what the file held, as the app held it, when this was worked out and the user was
    /// shown it: the edit is made of this text and of no other (`notes_script::write_file`).
    /// None: the file was not there, and is made — never over one that came since.
    pub source: Option<String>,
    /// how many places are replaced
    pub places: usize,
    /// what is replaced by what, as given
    pub old: String,
    pub new: String,
}

impl Edit {
    /// The file is not there yet: it is made.
    pub fn creates(&self) -> bool {
        self.source.is_none()
    }

    /// The kind of change it is: an edit of a script is asked for on its own.
    pub fn kind(&self) -> crate::Change {
        if notes_core::script::is_script(&self.rel) { crate::Change::EditScript } else { crate::Change::Edit }
    }

    /// One line that says what it does, for the user who is asked.
    pub fn what(&self) -> String {
        let path = rel_str(&self.rel);
        notes_core::i18n::tr(if self.creates() { "Create “{}”" } else { "Edit “{}”" }).replace("{}", &path)
    }

    /// The change, as the user is shown it: the lines that go, and the lines that come.
    pub fn change(&self) -> String {
        let marked = |mark: char, text: &str| text.lines().map(|l| format!("{mark} {l}\n")).collect::<String>();
        let mut shown = marked('-', &self.old) + &marked('+', &self.new);
        if self.places > 1 {
            shown.push_str(&format!("({} places)\n", self.places));
        }
        shown
    }

    /// What the model is told once it is made.
    pub fn done(&self) -> String {
        let path = rel_str(&self.rel);
        match (self.creates(), self.places) {
            (true, _) => format!("Created “{path}”.\n"),
            (false, 1) => format!("Edited “{path}”.\n"),
            (false, n) => format!("Edited “{path}” in {n} places.\n"),
        }
    }
}

/// What `edit` would do, asked with `args`: nothing is changed here. Refused where the text
/// to replace is not in the file, or is there more than once and not all of it is meant.
pub fn plan_edit(core: &Core, docs: &dyn Docs, args: &Map<String, Value>) -> Result<Edit, Refused> {
    let path = text_arg(args, "path")?;
    let rel = rel_arg(path)?;
    // (what `read` gives of such a file is made from it, and is not what it holds)
    if notes_core::content::is_converted(&rel) {
        return Err(format!("“{path}” is no text file: `read` gives it as Markdown, and it cannot be edited or made here. Write what you change to a note or a csv file instead."));
    }
    // (line ends are the file's own business: a text is compared and held with `\n`)
    let unix = |t: &str| t.replace("\r\n", "\n");
    let (old, new) = (unix(opt_text(args, "old")?.unwrap_or_default()), unix(text_arg(args, "new")?));
    let all = match args.get("all") {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(_) => return Err("The argument “all” must be true or false.".into()),
    };
    let there = core.vault.note(&rel).is_some() || core.vault.files.iter().any(|f| f == &rel);
    if !there {
        if core.vault.folders.iter().any(|f| f == &rel) {
            return Err(format!("“{path}” is a folder."));
        }
        if !old.is_empty() {
            return Err(format!("There is no “{path}” in the vault. Use glob to find it; to make it, give an empty `old`."));
        }
        return Ok(Edit { rel, text: new.clone(), source: None, places: 0, old, new });
    }
    if old.is_empty() {
        return Err(format!("“{path}” is there already, and `old` is empty: give the text to replace."));
    }
    if old == new {
        return Err("`old` and `new` are the same: nothing would change.".into());
    }
    let source = file_text(core, docs, &rel)?;
    let text = unix(&source);
    let places = text.matches(old.as_str()).count();
    match places {
        0 => Err(format!("`old` is not in “{path}” as given. It must match exactly, blanks and line breaks included, and without the line numbers `read` shows. Read the file again.")),
        n if n > 1 && !all => Err(format!("`old` is in “{path}” {n} times. Give more of the text around the place you mean, or set `all` to replace every one.")),
        _ => Ok(Edit { text: text.replace(old.as_str(), &new), rel, source: Some(source), places, old, new }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_stay_inside_the_vault() {
        assert_eq!(rel_arg(" Projects\\Plan.md ").unwrap(), PathBuf::from("Projects").join("Plan.md"));
        assert_eq!(rel_arg("./a//b.md").unwrap(), PathBuf::from("a").join("b.md"));
        for bad in ["", "../x.md", "a/../../x.md", ".obsidian/app.json", "a/.trash/x.md", "/"] {
            assert!(rel_arg(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn arguments_are_read_as_what_they_are() {
        let args = json!({"query": "apple", "limit": "20", "offset": 3, "path": null, "bad": -1, "worse": [1]});
        let args = args.as_object().unwrap();
        assert_eq!(text_arg(args, "query").unwrap(), "apple");
        assert_eq!(opt_text(args, "path").unwrap(), None);
        assert!(text_arg(args, "path").is_err() && opt_text(args, "limit").is_ok() && opt_text(args, "offset").is_err());
        assert_eq!((opt_count(args, "limit").unwrap(), opt_count(args, "offset").unwrap(), opt_count(args, "none").unwrap()), (Some(20), Some(3), None));
        assert!(opt_count(args, "bad").is_err() && opt_count(args, "worse").is_err());
        assert_eq!(summary("read", json!({"path": "a.md"}).as_object().unwrap()), "read a.md");
        assert_eq!(summary("glob", &Map::new()), "glob");
        assert_eq!(summary("run_python", json!({"code": "import vault\n\nprint(vault.tags())\n"}).as_object().unwrap()), "run_python print(vault.tags())");
        assert_eq!(summary("run_python", &Map::new()), "run_python");
    }

    #[test]
    fn a_long_answer_is_cut_at_a_line() {
        let short = "one\ntwo\n".to_string();
        assert_eq!(bounded(short.clone()), short);
        let long = "ä line of text\n".repeat(max_bytes() / 8);
        let cut = bounded(long.clone());
        assert!(cut.len() <= max_bytes() + 100 && cut.ends_with("Ask for less at once.]\n"));
        // the settings say how much: less, or all of it
        use notes_core::content::{Limits, set_limits};
        set_limits(Limits { agent_kb: 1, ..Limits::DEFAULT });
        assert!(bounded(long.clone()).len() <= 1024 + 100);
        set_limits(Limits { agent_kb: 0, ..Limits::DEFAULT });
        assert_eq!(bounded(long.clone()), long);
        set_limits(Limits::DEFAULT);
        assert!(cut.lines().rev().skip(1).all(|l| l == "ä line of text"));
    }
}
