//! Editing the source of a note, for a text view of UIKit: what Enter, Tab and typing do
//! to lists, quotes and quotation marks, completion, and the Format and Insert commands
//! (`notes_core::edit`). The text view hands in the text it holds and where its cursor or
//! selection is, in UTF-16 units; it gets back the text and the selection to show
//! (`Edited`), and tells the core what the note holds now (`Command::SetText`). The text
//! may be a whole note or the lines of one block.
use crate::offsets::{char_of, unit_of};
use notes_core::edit::{self, EditOp as CoreOp, LineOp as CoreLine};

/// A text after an edit, and what is selected in it (`start` to `end`, in UTF-16 units;
/// the same: the cursor).
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct Edited {
    pub text: String,
    pub start: u32,
    pub end: u32,
}

fn edited(text: String, (a, b): (usize, usize)) -> Edited {
    Edited {
        start: unit_of(&text, a),
        end: unit_of(&text, b),
        text,
    }
}

/// A key the text view asks about before it acts on it (`NotesApp::key`).
#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Enter,
    Tab,
    /// Shift+Tab
    BackTab,
}

/// The line formatting of `EditOp::Line` (`notes_core::edit::LineOp`).
#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineOp {
    /// a heading of this level (1 to 6); 0: no heading
    Heading {
        level: u8,
    },
    Bullet,
    Number,
    Task,
    Quote,
}

/// A Format or Insert action on the selection (`notes_core::edit::EditOp`).
#[derive(uniffi::Enum, Clone, Debug, PartialEq, Eq)]
pub enum EditOp {
    Bold,
    Italic,
    Strike,
    Highlight,
    Code,
    Math,
    /// `%%..%%`: shown only while editing
    Comment,
    /// `[selection]()`
    Link,
    /// `[[selection]]`
    WikiLink,
    /// line formatting for every selected line; the same again takes it off
    Line {
        op: LineOp,
    },
    /// replace the selection; a `\u{0}` in the text marks where the cursor goes
    Insert {
        text: String,
    },
    /// strip inline markers from the selection
    Clear,
    /// a reference to a new footnote in place of the selection, and a line for its text
    /// at the end of the note (`notes_core::edit::footnote`)
    Footnote,
}

impl EditOp {
    /// The core's action as Swift says it; none for a pair of markers that has no name here.
    fn of(op: &CoreOp) -> Option<EditOp> {
        Some(match op {
            CoreOp::Wrap("**", "**") => EditOp::Bold,
            CoreOp::Wrap("*", "*") => EditOp::Italic,
            CoreOp::Wrap("~~", "~~") => EditOp::Strike,
            CoreOp::Wrap("==", "==") => EditOp::Highlight,
            CoreOp::Wrap("`", "`") => EditOp::Code,
            CoreOp::Wrap("$", "$") => EditOp::Math,
            CoreOp::Wrap("%%", "%%") => EditOp::Comment,
            CoreOp::Wrap("[", "]()") => EditOp::Link,
            CoreOp::Wrap("[[", "]]") => EditOp::WikiLink,
            CoreOp::Wrap(..) => return None,
            CoreOp::Line(op) => EditOp::Line {
                op: match op {
                    CoreLine::Heading(level) => LineOp::Heading {
                        level: *level as u8,
                    },
                    CoreLine::Bullet => LineOp::Bullet,
                    CoreLine::Number => LineOp::Number,
                    CoreLine::Task => LineOp::Task,
                    CoreLine::Quote => LineOp::Quote,
                },
            },
            CoreOp::Insert(text) => EditOp::Insert { text: text.clone() },
            CoreOp::Clear => EditOp::Clear,
        })
    }

    /// The core's action for it; none for the footnote, which is more than one (`format`).
    fn core(self) -> Option<CoreOp> {
        Some(match self {
            EditOp::Bold => CoreOp::Wrap("**", "**"),
            EditOp::Italic => CoreOp::Wrap("*", "*"),
            EditOp::Strike => CoreOp::Wrap("~~", "~~"),
            EditOp::Highlight => CoreOp::Wrap("==", "=="),
            EditOp::Code => CoreOp::Wrap("`", "`"),
            EditOp::Math => CoreOp::Wrap("$", "$"),
            EditOp::Comment => CoreOp::Wrap("%%", "%%"),
            EditOp::Link => CoreOp::Wrap("[", "]()"),
            EditOp::WikiLink => CoreOp::Wrap("[[", "]]"),
            EditOp::Line { op } => CoreOp::Line(match op {
                LineOp::Heading { level } => CoreLine::Heading(usize::from(level.min(6))),
                LineOp::Bullet => CoreLine::Bullet,
                LineOp::Number => CoreLine::Number,
                LineOp::Task => CoreLine::Task,
                LineOp::Quote => CoreLine::Quote,
            }),
            EditOp::Insert { text } => CoreOp::Insert(text),
            EditOp::Clear => CoreOp::Clear,
            EditOp::Footnote => return None,
        })
    }
}

/// The menu of the window a command of the editor is in (`notes_core::edit::Menu`).
#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditMenu {
    Edit,
    Insert,
    Format,
}

/// What a command of the editor does (`notes_core::edit::Act`).
#[derive(uniffi::Enum, Clone, Debug, PartialEq, Eq)]
pub enum EditAct {
    /// `NotesApp::format` with what is selected
    Op {
        op: EditOp,
    },
    /// `NotesApp::key` at the cursor; where that does nothing, Tab is the text view's own
    Key {
        key: Key,
    },
    /// the text view's own undo and redo
    Undo,
    Redo,
    /// the find bar (`find`), and with its line to replace (`find_replace`)
    Find,
    Replace,
}

/// A command of the editor (`edit_commands`).
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct EditCommand {
    /// its name in the language of the interface
    pub name: String,
    pub menu: EditMenu,
    pub act: EditAct,
    /// the key it is on with the command key, as a `UIKeyCommand` takes it (a lower-case
    /// letter); the tabulator stands for itself, without the command key. Empty: no key.
    pub key: String,
    /// with the option key
    pub alt: bool,
    pub shift: bool,
}

/// The commands of the editor of a note, as the menus Edit, Insert and Format of the window
/// have them and in their order (`notes_core::edit::commands`): what the bar above the
/// keyboard shows, and the keys of a keyboard that is attached.
#[uniffi::export]
pub fn edit_commands() -> Vec<EditCommand> {
    edit::commands()
        .into_iter()
        .filter_map(|e| {
            let act = match e.act {
                edit::Act::Op(op) => EditAct::Op {
                    op: EditOp::of(&op)?,
                },
                edit::Act::Footnote => EditAct::Op {
                    op: EditOp::Footnote,
                },
                edit::Act::Indent(more) => EditAct::Key {
                    key: if more { Key::Tab } else { Key::BackTab },
                },
                edit::Act::Undo => EditAct::Undo,
                edit::Act::Redo => EditAct::Redo,
                edit::Act::Find => EditAct::Find,
                edit::Act::Replace => EditAct::Replace,
            };
            let menu = match e.menu {
                edit::Menu::Edit => EditMenu::Edit,
                edit::Menu::Insert => EditMenu::Insert,
                edit::Menu::Format => EditMenu::Format,
            };
            let key = if e.key == "Tab" {
                "\t".to_string()
            } else {
                e.key.to_lowercase()
            };
            Some(EditCommand {
                name: notes_core::i18n::tr(e.name).to_string(),
                menu,
                act,
                key,
                alt: e.alt,
                shift: e.shift,
            })
        })
        .collect()
}

/// What an editor offers at its cursor (`notes_core::edit::Offer`): the names a link typed
/// after `[[` can complete to, the slash commands for what was typed after a `/`, or the
/// tags of the vault for one typed after a `#`.
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    /// where what was typed starts (after the `[[`, the `/` or the `#`), in UTF-16 units
    pub start: u32,
    /// what was typed: an editor that closed the offer for it offers nothing more until
    /// it changes
    pub query: String,
    /// the names shown, in their order (`NotesApp::take` takes one by its place)
    pub items: Vec<String>,
}

/// After a character was typed (the cursor behind it): curly quotes, em dashes and
/// replacements like (c) → ©, each where `fixes` says so (quotes, dashes, replacements).
/// None where the text stays as it is.
pub(crate) fn typed(mut text: String, cursor: u32, fixes: (bool, bool, bool)) -> Option<Edited> {
    let ci = char_of(&text, cursor);
    let at = edit::smart_fix(&mut text, ci, fixes)?;
    Some(edited(text, (at, at)))
}

/// What `key` does at the cursor, where that is more than the text view does by itself:
/// Enter continues a list, a task or a quote (or ends it on an empty item), Tab and
/// Shift+Tab move a list item in and out. None: the key is the text view's.
pub(crate) fn key(mut text: String, cursor: u32, key: Key) -> Option<Edited> {
    let ci = char_of(&text, cursor);
    let at = match key {
        Key::Enter => edit::on_enter(&mut text, ci),
        Key::Tab | Key::BackTab if edit::list_line(&text, ci) => {
            edit::indent_line(&mut text, ci, key == Key::Tab)
        }
        Key::Tab | Key::BackTab => return None,
    };
    Some(edited(text, (at, at)))
}

/// What can be completed at the cursor: a link or a slash command (`edit::offer`, with
/// the link names of the vault), else a tag (`edit::offer_tag`, with its tags).
/// `tags` is asked only where a tag is typed.
pub(crate) fn offer(
    text: &str,
    cursor: u32,
    names: &[String],
    tags: impl FnOnce() -> Vec<String>,
) -> Option<(edit::Offer, Offer)> {
    let ci = char_of(text, cursor);
    let held = edit::offer(text, ci, names).or_else(|| edit::offer_tag(text, ci, tags))?;
    let shown = Offer {
        start: unit_of(text, held.start),
        query: held.query.clone(),
        items: held.items.iter().map(|(name, _)| name.clone()).collect(),
    };
    Some((held, shown))
}

/// Take entry `index` of what is offered at the cursor (`edit::take`). None where nothing
/// is offered there, or not that many.
pub(crate) fn take(
    mut text: String,
    cursor: u32,
    index: u32,
    names: &[String],
    tags: impl FnOnce() -> Vec<String>,
) -> Option<Edited> {
    let (held, _) = offer(&text, cursor, names, tags)?;
    let index = index as usize;
    if index >= held.items.len() {
        return None;
    }
    let ci = char_of(&text, cursor);
    let selection = edit::take(&mut text, ci, &held, index);
    Some(edited(text, selection))
}

/// Apply `op` to what is selected (`edit::apply`, `edit::footnote`).
pub(crate) fn format(mut text: String, start: u32, end: u32, op: EditOp) -> Edited {
    let (a, b) = (char_of(&text, start), char_of(&text, end));
    let (a, b) = (a.min(b), a.max(b));
    let selection = match op.core() {
        Some(op) => edit::apply(&mut text, a, b, &op),
        None => edit::footnote(&mut text, a, b),
    };
    edited(text, selection)
}
