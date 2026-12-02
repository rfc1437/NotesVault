//! Skills: instructions the model reads when it needs them. Of each, only its name and what
//! it is for stand in what the model is told at the start (`index`); the text itself it
//! reads with the `read` tool, under a path no file of a vault has (`PREFIX`).
//!
//! These are the ones that ship with the app, compiled in. (The skills of a vault, in its
//! `Skills` folder, come with the panel: AIPLAN.md, phase 3. One of the same name will stand
//! in for one of these.)
use notes_script::proto::{API, CHANGES, TAKES};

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

/// The text of the skill that `path` names (`skill:name`); none where it names no skill.
pub fn read(path: &str) -> Option<Result<String, String>> {
    let name = path.trim().strip_prefix(PREFIX)?.trim();
    Some(BUILTIN.iter().find(|s| s.name == name).map(Skill::text).ok_or_else(|| format!("There is no skill “{name}”. The skills are: {}.", BUILTIN.iter().map(|s| s.name).collect::<Vec<_>>().join(", "))))
}

/// What the model is told of the skills at the start: each by name, with what it is for.
pub fn index() -> String {
    let mut text = format!("Skills hold instructions for particular work. Read one with the `read` tool, under the path `{PREFIX}<name>`, when what you are asked to do is what it is for:\n");
    for s in &BUILTIN {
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
            t.push_str(&format!("| `vault.{}` | {} |\n", call.replace('|', "\\|"), does.replace('|', "\\|")));
        }
        t
    };
    let api = [
        table("Reading (never asked for)", &|n| !CHANGES.contains(&n) && !TAKES.contains(&n)),
        table("Changing the vault (the user is asked once)", &|n| CHANGES.contains(&n)),
        table("Renaming, moving, trashing, merging (the user is asked, separately)", &|n| TAKES.contains(&n)),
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
            assert!(text.contains(&format!("| `vault.{}` | ", call.replace('|', "\\|"))), "vault.{name} is not in the skill");
            assert!(text.contains(&does.replace('|', "\\|")), "what vault.{name} does is not in the skill");
        }
        // (each under the heading that says what it is asked for)
        let (changes, takes) = (text.find("### Changing").unwrap(), text.find("### Renaming").unwrap());
        assert!(text.find("`vault.read(path)`").unwrap() < changes);
        assert!((changes..takes).contains(&text.find("`vault.write(path, text)`").unwrap()));
        assert!(text.find("`vault.trash(path)`").unwrap() > takes);
    }

    /// A skill is read by its name under the prefix, and each is told of at the start.
    #[test]
    fn skills_are_read_by_name() {
        for s in &BUILTIN {
            let text = read(&format!("{PREFIX}{}", s.name)).unwrap().unwrap();
            assert!(text.starts_with("# ") && text.len() > 500, "{}", s.name);
            assert!(index().contains(&format!("`{PREFIX}{}`: {}", s.name, s.description)));
        }
        assert!(read("skill:nope").unwrap().unwrap_err().contains("vault-python, vault-markdown, bases, canvas"));
        assert!(read("Projects/Plan.md").is_none() && read("skills/x.md").is_none());
        // (what the skills say of mermaid is what the app draws: flowcharts alone)
        assert!(read("skill:vault-markdown").unwrap().unwrap().contains("only if it is a flowchart"));
    }
}
