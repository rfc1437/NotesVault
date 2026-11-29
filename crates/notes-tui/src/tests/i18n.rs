//! Every text the terminal shows goes through `tr`, and the languages the app ships have it:
//! the literals given to `tr` in the code, and the texts of the tables it looks up (the keys,
//! the palette, the pickers, the prompts, the settings, the placeholders).
use super::*;
use crate::keys;
use crate::pick::{self, Ask, Field, PKind, PrefText, Prompt};
use notes_core::i18n::german;
use notes_core::workspace::Tab;

/// The code of the crate (the tests left out).
pub(super) const SOURCES: &[(&str, &str)] = &[
    ("app.rs", include_str!("../app.rs")),
    ("base.rs", include_str!("../base.rs")),
    ("draw.rs", include_str!("../draw.rs")),
    ("editor.rs", include_str!("../editor.rs")),
    ("keys.rs", include_str!("../keys.rs")),
    ("lib.rs", include_str!("../lib.rs")),
    ("pick.rs", include_str!("../pick.rs")),
    ("read.rs", include_str!("../read.rs")),
    ("term.rs", include_str!("../term.rs")),
    ("theme.rs", include_str!("../theme.rs")),
    ("views.rs", include_str!("../views.rs")),
];

/// The string literals at `s` (one, or those of an `if … else …` given to `tr`), as Rust
/// reads them (only the escapes the code uses).
fn literals(s: &str) -> Vec<String> {
    let mut out = vec![];
    let (mut depth, mut it) = (1, s.char_indices().peekable());
    while let Some((_, c)) = it.next() {
        match c {
            '(' | '{' => depth += 1,
            ')' | '}' if depth == 1 => break,
            ')' | '}' => depth -= 1,
            '"' => {
                let mut lit = String::new();
                while let Some((_, c)) = it.next() {
                    match c {
                        '"' => break,
                        '\\' => match it.next().map(|x| x.1) {
                            Some('n') => lit.push('\n'),
                            Some(e) => lit.push(e),
                            None => {}
                        },
                        c => lit.push(c),
                    }
                }
                out.push(lit);
            }
            _ => {}
        }
    }
    out
}

/// What the code gives `tr` as it is written: `tr("…")`, `tr(if … { "…" } else { "…" })`.
fn given_to_tr() -> Vec<String> {
    let mut out = vec![];
    for (_, src) in SOURCES {
        let src = src.split("\n#[cfg(test)]").next().unwrap();
        for (i, _) in src.match_indices("tr(") {
            // (not `attr(`, `ptr(`…)
            if src[..i].ends_with(|c: char| c.is_alphanumeric() || c == '_') {
                continue;
            }
            let rest = &src[i + 3..];
            if rest.starts_with('"') || rest.starts_with("if ") {
                out.extend(literals(rest));
            }
        }
    }
    out
}

/// The texts of the tables the terminal shows through `tr`.
fn table_texts() -> Vec<String> {
    let (_d, app) = app("i18n", &[("Welcome.md", "hello")], 100, 20);
    let mut out: Vec<&str> = vec![];
    for (ctx, rows) in keys::help() {
        out.push(ctx.title());
        out.extend(ctx.note());
        out.extend(rows.iter().map(|(_, h)| *h));
    }
    out.extend(pick::commands().into_iter().map(|(n, _)| n));
    let kinds = [PKind::Commands, PKind::Switcher, PKind::Templates, PKind::Merge, PKind::MoveTo("x".into()), PKind::Vaults, PKind::SaveLayout, PKind::Layouts, PKind::Settings, PKind::Language, PKind::ManageVaults, PKind::PropType("x".into(), "k".into()), PKind::RestoreTo(vec![])];
    for k in &kinds {
        out.extend([k.title(), k.hint()]);
    }
    for p in [PrefText::TemplateFolder, PrefText::AttachmentFolder, PrefText::UniqueFolder, PrefText::SnapshotMinutes, PrefText::SnapshotDays] {
        out.extend([p.name(), p.hint()]);
    }
    out.extend(pick::settings(&app).into_iter().map(|(n, ..)| n));
    for ask in [Ask::Rename("Welcome.md".into()), Ask::Folder, Ask::Prop("x".into(), "k".into()), Ask::NewProp("x".into()), Ask::VaultName, Ask::VaultParent("v".into())] {
        out.push(Prompt { ask, field: Field::default(), error: None }.title(&app));
    }
    for t in [Tab::Canvas("a.canvas".into()), Tab::Base("a.base".into()), Tab::Graph, Tab::Web("u".into()), Tab::File("a.png".into()), Tab::File("a.pdf".into()), Tab::File("a.mp3".into()), Tab::File("a.zip".into()), Tab::Note("a.md".into()), Tab::Empty] {
        out.push(crate::draw::kind_of(&t));
    }
    // what `draw::question` titles its questions, what `read` names what it cannot show
    out.extend(["Remove property", "Remove", "File recovery", "Restore"]);
    out.extend(["diagram", "box", "boxes", "arrow", "arrows", "base", "image", "audio", "canvas", "file", "note"]);
    // what the core's property editor answers for a value it does not take (`props::typed`)
    out.extend(["This property cannot be edited here.", "Type a date as YYYY-MM-DD."]);
    out.into_iter().map(String::from).collect()
}

/// Texts that are the same in German, or that stay English on purpose: the names of vim's
/// modes (as vim shows them), a placeholder that is no text, a file type.
const SAME: &[&str] = &["NORMAL", "INSERT", "VISUAL", "SEARCH", "READ", "PDF", "Audio", "Base", "Tab", "Name", "{}"];

#[test]
fn every_text_shown_has_its_german_one() {
    let mut texts = given_to_tr();
    assert!(texts.len() > 100, "the code was read: {}", texts.len());
    assert!(texts.iter().any(|t| t == "No vault is open.") && texts.iter().any(|t| t == "on" || t == "off"), "{texts:?}");
    texts.extend(table_texts());
    texts.sort();
    texts.dedup();
    let missing: Vec<&String> = texts.iter().filter(|t| !t.trim().is_empty() && !SAME.contains(&t.as_str()) && german(t).is_none()).collect();
    assert!(missing.is_empty(), "{} texts have no German one in notes_core::i18n (DE, sorted by the English text):\n{}", missing.len(), missing.iter().map(|t| format!("    ({t:?}, \"\"),")).collect::<Vec<_>>().join("\n"));
}
