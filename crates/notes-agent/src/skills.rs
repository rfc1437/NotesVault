//! Skills: instructions the model reads when it needs them. Of each, only its name and what
//! it is for stand in what the model is told at the start (`index`); the text itself it
//! reads with the `read` tool, under a path no file of a vault has (`PREFIX`).
//!
//! Some ship with the app, compiled in (`BUILTIN`). The others are the vault's own: a folder
//! in its `Skills` folder with a note `SKILL.md`, whose properties `name` and `description`
//! say what it is. They travel with the vault like its notes and scripts, and are trusted as
//! the vault is. A skill of the vault stands in for one of the app's that has its name.
use notes_core::app::Core;
use notes_script::proto::{API, CHANGES, TAKES};
use std::path::{Path, PathBuf};

/// The folder of a vault its skills are in.
pub const FOLDER: &str = "Skills";

/// What a path starts with that names a skill and no file: `skill:vault-python`.
pub const PREFIX: &str = "skill:";

/// A skill that ships with the app.
pub struct Skill {
    pub name: &'static str,
    /// what it is for, in a line: what the model decides by whether to read it
    pub description: &'static str,
    text: fn() -> String,
}

impl Skill {
    /// Its instructions, as Markdown.
    pub fn text(&self) -> String {
        (self.text)()
    }
}

/// The skills that ship with the app.
pub const BUILTIN: [Skill; 4] = [
    Skill {
        name: "vault-python",
        description: "The `vault` module and what Python can do in `run_python`. Read it before you call `run_python` for the first time.",
        text: vault_python,
    },
    Skill {
        name: "vault-markdown",
        description: "What this app shows of Markdown: wiki links, embeds, properties, tags, tasks, callouts, math, and which diagrams are drawn. Read it before you write or restructure a note.",
        text: || include_str!("../skills/vault-markdown.md").to_string(),
    },
    Skill {
        name: "bases",
        description: "Bases (`.base` files): tables, boards and lists over the notes' properties, their file format, filters, and the functions that read and change them.",
        text: || include_str!("../skills/bases.md").to_string(),
    },
    Skill {
        name: "canvas",
        description: "Canvases (`.canvas` files): boards of cards and arrows, their file format, and the functions that read and change them.",
        text: || include_str!("../skills/canvas.md").to_string(),
    },
];

/// A skill as it is listed: one of the app's, or one of the vault.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    pub name: String,
    pub description: String,
    /// the note it is, where it is the vault's (`Skills/<name>/SKILL.md`)
    pub note: Option<PathBuf>,
}

/// What the properties at the top of a skill's note say of it, and where its text begins.
fn front(text: &str) -> (Option<String>, Option<String>, &str) {
    let Some(rest) = text.strip_prefix("---\n") else {
        return (None, None, text);
    };
    let Some(end) = rest.find("\n---") else {
        return (None, None, text);
    };
    let value = |key: &str| {
        rest[..end]
            .lines()
            .find_map(|l| l.strip_prefix(key)?.strip_prefix(':'))
            .map(|v| v.trim().trim_matches(['"', '\'']).to_string())
            .filter(|v| !v.is_empty())
    };
    let body = rest[end + 4..]
        .trim_start_matches(['-'])
        .trim_start_matches('\n');
    (value("name"), value("description"), body)
}

/// The skills of the vault `core` has open.
fn of_vault(core: &Core) -> Vec<Listed> {
    let mut found: Vec<Listed> = core
        .vault
        .notes()
        .iter()
        .filter_map(|n| {
            let parts: Vec<_> = n.rel.components().collect();
            let [top, dir, file] = parts.as_slice() else {
                return None;
            };
            let is = |c: &std::path::Component, name: &str| {
                c.as_os_str().to_string_lossy().eq_ignore_ascii_case(name)
            };
            if !is(top, FOLDER) || !is(file, "SKILL.md") {
                return None;
            }
            let (name, description, _) = front(&n.text);
            let name = name.unwrap_or_else(|| dir.as_os_str().to_string_lossy().into_owned());
            Some(Listed {
                name,
                description: description.unwrap_or_default(),
                note: Some(n.rel.clone()),
            })
        })
        .collect();
    found.sort_by(|a, b| a.name.cmp(&b.name));
    found.dedup_by(|a, b| a.name == b.name);
    found
}

/// The skills there are for the vault `core` has open: its own, and those of the app that
/// none of its own stands in for.
pub fn all(core: &Core) -> Vec<Listed> {
    let mut skills = of_vault(core);
    for s in &BUILTIN {
        if !skills.iter().any(|v| v.name == s.name) {
            skills.push(Listed {
                name: s.name.to_string(),
                description: s.description.to_string(),
                note: None,
            });
        }
    }
    skills
}

/// The instructions of the skill `name`, without the properties of its note.
pub fn text(core: &Core, name: &str) -> Option<String> {
    let skill = all(core).into_iter().find(|s| s.name == name)?;
    match &skill.note {
        Some(rel) => core
            .vault
            .note(Path::new(rel))
            .map(|n| front(&n.text).2.to_string()),
        None => BUILTIN.iter().find(|s| s.name == name).map(Skill::text),
    }
}

/// The text of the skill that `path` names (`skill:name`); none where it names no skill.
pub fn read(core: &Core, path: &str) -> Option<Result<String, String>> {
    let name = path.trim().strip_prefix(PREFIX)?.trim();
    Some(text(core, name).ok_or_else(|| {
        format!(
            "There is no skill “{name}”. The skills are: {}.",
            all(core)
                .iter()
                .map(|s| s.name.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        )
    }))
}

/// What the model is told of the skills at the start: each by name, with what it is for.
pub fn index(core: &Core) -> String {
    let mut text = format!(
        "Skills hold instructions for particular work. Read one with the `read` tool, under the path `{PREFIX}<name>`, when what you are asked to do is what it is for:\n"
    );
    for s in all(core) {
        text.push_str(&format!("- `{PREFIX}{}`: {}\n", s.name, s.description));
    }
    text
}

/// The skill on `run_python`, with the functions of the `vault` module as the app has them
/// (`notes_script::proto::API`): what is added there is told here without anyone writing it twice.
fn vault_python() -> String {
    let table = |title: &str, pick: &dyn Fn(&str) -> bool| {
        let mut t = format!("### {title}\n\n| Function | What it does |\n| --- | --- |\n");
        for (_, call, does) in API.iter().filter(|(name, _, _)| pick(name)) {
            t.push_str(&format!(
                "| `vault.{}` | {} |\n",
                call.replace('|', "\\|"),
                does.replace('|', "\\|")
            ));
        }
        t
    };
    let api = [
        table("Reading (never asked for)", &|n| {
            !CHANGES.contains(&n) && !TAKES.contains(&n)
        }),
        table("Changing the vault (the user is asked once)", &|n| {
            CHANGES.contains(&n)
        }),
        table(
            "Renaming, moving, trashing, merging (the user is asked, separately)",
            &|n| TAKES.contains(&n),
        ),
    ]
    .join("\n");
    include_str!("../skills/vault-python.md").replace("{API}", api.trim_end())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The skill on Python tells of every function a script can call, as it is called: one
    /// that is added to the module is in the skill without anyone thinking of it.
    #[test]
    fn the_python_skill_lists_the_whole_vault_module() {
        let text = vault_python();
        assert!(!text.contains("{API}"));
        for (name, call, does) in API {
            assert!(
                text.contains(&format!("| `vault.{}` | ", call.replace('|', "\\|"))),
                "vault.{name} is not in the skill"
            );
            assert!(
                text.contains(&does.replace('|', "\\|")),
                "what vault.{name} does is not in the skill"
            );
        }
        // (each under the heading that says what it is asked for)
        let (changes, takes) = (
            text.find("### Changing").unwrap(),
            text.find("### Renaming").unwrap(),
        );
        assert!(text.find("`vault.read(path)`").unwrap() < changes);
        assert!((changes..takes).contains(&text.find("`vault.write(path, text)`").unwrap()));
        assert!(text.find("`vault.trash(path)`").unwrap() > takes);
    }
}
