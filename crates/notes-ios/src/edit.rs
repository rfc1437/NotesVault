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
    Edited { start: unit_of(&text, a), end: unit_of(&text, b), text }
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
    Heading { level: u8 },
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
    Line { op: LineOp },
    /// replace the selection; a `\u{0}` in the text marks where the cursor goes
    Insert { text: String },
    /// strip inline markers from the selection
    Clear,
}

impl From<EditOp> for CoreOp {
    fn from(op: EditOp) -> Self {
        match op {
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
        }
    }
}

/// What an editor offers at its cursor (`notes_core::edit::Offer`): the names a link typed
/// after `[[` can complete to, or the slash commands for what was typed after a `/`.
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    /// where what was typed starts (after the `[[` or the `/`), in UTF-16 units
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
        Key::Tab | Key::BackTab if edit::list_line(&text, ci) => edit::indent_line(&mut text, ci, key == Key::Tab),
        Key::Tab | Key::BackTab => return None,
    };
    Some(edited(text, (at, at)))
}

/// What can be completed at the cursor (`edit::offer`), with the link names of the vault.
pub(crate) fn offer(text: &str, cursor: u32, names: &[String]) -> Option<(edit::Offer, Offer)> {
    let held = edit::offer(text, char_of(text, cursor), names)?;
    let shown = Offer { start: unit_of(text, held.start), query: held.query.clone(), items: held.items.iter().map(|(name, _)| name.clone()).collect() };
    Some((held, shown))
}

/// Take entry `index` of what is offered at the cursor (`edit::take`). None where nothing
/// is offered there, or not that many.
pub(crate) fn take(mut text: String, cursor: u32, index: u32, names: &[String]) -> Option<Edited> {
    let (held, _) = offer(&text, cursor, names)?;
    let index = index as usize;
    if index >= held.items.len() {
        return None;
    }
    let ci = char_of(&text, cursor);
    let selection = edit::take(&mut text, ci, &held, index);
    Some(edited(text, selection))
}

/// Apply `op` to what is selected (`edit::apply`).
pub(crate) fn format(mut text: String, start: u32, end: u32, op: EditOp) -> Edited {
    let (a, b) = (char_of(&text, start), char_of(&text, end));
    let selection = edit::apply(&mut text, a.min(b), a.max(b), &op.into());
    edited(text, selection)
}
