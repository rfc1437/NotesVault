//! What the user types into the agent's input field, before it is sent: the files it
//! mentions and what the user is looking at are put under it for the model (`compose`), and
//! a line that starts with `/` is a command, not a message (`slash`). Both are the same for
//! every frontend: a frontend has the field, and asks here what its text means.
use crate::skills;
use crate::tools::max_bytes;
use notes_core::app::Core;
use notes_core::paths::rel_str;
use std::path::{Path, PathBuf};

/// The files `text` mentions: each `@[[link]]` in it that leads to a note or file of the
/// vault, once, in the order they stand.
pub fn mentions(core: &Core, text: &str) -> Vec<PathBuf> {
    let mut found = vec![];
    let mut rest = text;
    while let Some(at) = rest.find("@[[") {
        rest = &rest[at + 3..];
        let Some(end) = rest.find("]]") else { break };
        let target = rest[..end]
            .split(['|', '#'])
            .next()
            .unwrap_or_default()
            .trim();
        if let Some(rel) = core.vault.resolve(target)
            && !found.contains(&rel)
        {
            found.push(rel);
        }
        rest = &rest[end + 2..];
    }
    found
}

/// `text` as a block of its own in a message: fenced, by a fence the text does not hold.
fn fenced(text: &str) -> String {
    let fence = if text.contains("````") {
        "~~~~~~"
    } else {
        "````"
    };
    format!("{fence}\n{}\n{fence}\n", text.trim_end())
}

/// How much of the line the cursor is in is told to the model.
const LINE: usize = 160;

/// The message the model is sent for what the user typed: `text`; under it what the user
/// is looking at (the note `note`, the line `line` of it their cursor is in, from 0, and
/// what is selected in it, where the frontend says so); and under that each file the text
/// mentions, as it is in the vault now.
pub fn compose(
    core: &Core,
    text: &str,
    note: Option<&Path>,
    line: Option<usize>,
    selection: &str,
) -> String {
    let mut message = text.trim().to_string();
    if let Some(note) = note {
        message.push_str(&format!(
            "\n\n[The user has the note `{}` open.]\n",
            rel_str(note)
        ));
        // where they are in it: what "here" means, and where text for "this place" goes
        if let Some((line, held)) =
            line.and_then(|l| Some((l, core.vault.note(note)?.text.lines().nth(l)?.to_string())))
        {
            let shown: String = held.chars().take(LINE).collect();
            message.push_str(&format!(
                "[Their cursor is in line {} of it: `{}`]\n",
                line + 1,
                shown.replace('`', "'")
            ));
        }
        if !selection.trim().is_empty() {
            message.push_str(&format!(
                "[They selected this in it:]\n{}",
                fenced(&crate::tools::bounded(selection.to_string()))
            ));
        }
    }
    for rel in mentions(core, text) {
        let held = core.vault.note(&rel).map(|n| n.text.clone()).or_else(|| {
            core.vault.folder().and_then(|v| {
                if notes_core::content::is_converted(&rel) {
                    notes_core::content::read_markdown(&v.join(&rel))
                } else {
                    notes_core::fs::read_text(&v.join(&rel)).ok()
                }
            })
        });
        match held {
            Some(held) => {
                let mut held = held;
                if held.len() > max_bytes() {
                    let mut cut = max_bytes();
                    while !held.is_char_boundary(cut) {
                        cut -= 1;
                    }
                    held.truncate(cut);
                    held.push_str("\n[Cut here: read the rest with the `read` tool.]");
                }
                message.push_str(&format!(
                    "\n[The user attached `{}`:]\n{}",
                    rel_str(&rel),
                    fenced(&held)
                ));
            }
            None => message.push_str(&format!(
                "\n[The user mentioned `{}`, which is no text file.]\n",
                rel_str(&rel)
            )),
        }
    }
    message
}

/// What a line the user typed is, where it starts with `/`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Slash {
    /// no command: a message to send as it is
    Message,
    /// start a new session (`/new`, `/clear`)
    New,
    /// save the session as a note (`/save`)
    Save,
    /// summarise the older turns now (`/compact`)
    Compact,
    /// ask again for the last answer (`/retry`)
    Retry,
    /// ask this model from now on (`/model name`); empty: say which one is asked
    Model(String),
    /// say this in the session, and send nothing (`/skills`, `/help`, a command that is none)
    Say(String),
    /// send this message: the instructions of a skill (`/name`), and what was typed after it
    Send(String),
}

/// The commands there are besides the skills, each with what it does.
pub const COMMANDS: [(&str, &str); 8] = [
    ("new", "Start a new session"),
    ("clear", "Start a new session"),
    ("save", "Save the session as a note"),
    ("compact", "Summarise the older turns, to make room"),
    ("retry", "Ask again for the last answer"),
    ("model", "Ask another model in this session: /model name"),
    ("skills", "List the skills"),
    ("help", "List these commands"),
];

/// What `input` is, as the user typed it into the field.
pub fn slash(core: &Core, input: &str) -> Slash {
    let tr = notes_core::i18n::tr;
    let Some(line) = input.trim().strip_prefix('/') else {
        return Slash::Message;
    };
    let (name, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
    let rest = rest.trim();
    match name {
        "new" | "clear" => Slash::New,
        "save" => Slash::Save,
        "compact" => Slash::Compact,
        "retry" => Slash::Retry,
        "model" => Slash::Model(rest.to_string()),
        "skills" => {
            let list: Vec<String> = skills::all(core).iter().map(|s| format!("- `/{}`: {}{}", s.name, s.description, if s.note.is_some() { format!(" ({})", tr("of this vault")) } else { String::new() })).collect();
            Slash::Say(list.join("\n"))
        }
        "help" => Slash::Say(COMMANDS.iter().map(|(name, does)| format!("- `/{name}`: {}", tr(does))).collect::<Vec<_>>().join("\n")),
        // (a skill is a command too: its instructions are the message)
        skill => match skills::text(core, skill) {
            Some(text) => Slash::Send(if rest.is_empty() { text } else { format!("{}\n\n{rest}", text.trim_end()) }),
            None => Slash::Say(tr("There is no command “/{}”. Type /help for the commands, /skills for the skills.").replace("{}", name)),
        },
    }
}

/// The notes and scripts that complete a mention of which `typed` is typed (what stands
/// after the `@`), at most `most`: for each what is put into the field (`@[[link]] `, by the
/// link the vault would write to it) and what the list shows. Notes by their name, scripts
/// by their path.
pub fn mention_names(core: &Core, typed: &str, most: usize) -> Vec<(String, String)> {
    let q = typed.trim_start_matches("[[").to_lowercase();
    let v = &core.vault;
    let notes = v
        .notes()
        .iter()
        .filter(|n| n.name.to_lowercase().contains(&q))
        .map(|n| (format!("@[[{}]] ", v.note_link(&n.rel)), n.name.clone()));
    let scripts = v
        .files
        .iter()
        .filter(|f| notes_core::script::is_script(f) && rel_str(f).to_lowercase().contains(&q))
        .map(|f| (format!("@[[{}]] ", v.link_to(f)), rel_str(f)));
    notes.chain(scripts).take(most).collect()
}

/// The names that complete `typed` (what stands after the `/`): commands first, then skills.
pub fn slash_names(core: &Core, typed: &str) -> Vec<(String, String)> {
    let typed = typed.to_lowercase();
    let commands = COMMANDS
        .iter()
        .map(|(name, does)| (name.to_string(), notes_core::i18n::tr(does).to_string()));
    let skills = skills::all(core)
        .into_iter()
        .map(|s| (s.name, s.description));
    commands
        .chain(skills)
        .filter(|(name, _)| name.starts_with(&typed))
        .collect()
}
