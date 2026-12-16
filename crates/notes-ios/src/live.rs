//! Live Preview for Swift, without its drawing (`notes_core::md::live`): a note is shown
//! block by block, and one run of its lines is open as Markdown in a text view. Here is
//! which lines that is, what the text view opens with, what the note becomes when its text
//! changed, how the lines follow a reload, how the editor moves to and grows over the
//! blocks beside it; and what is found in a note. Plain functions of the texts they are
//! handed (the note as `NotesApp::note` gives it, or as the app has it after what was
//! typed): they ask nothing of the core's thread. Lines are counted from 0, places in a
//! text in UTF-16 units.
//!
//! Where the cursor lands for a tap on a drawn block is told by the note itself:
//! `Block::places` says where in the note's text each span of the block is written.
use crate::offsets::{char_of, unit_of, units_at};
use notes_core::md::live::{self, Edit, Follow, To};
use notes_core::md::{self, blocks, fold_end};
use notes_core::props;

/// The lines of a note that are open in the editor: `count` lines from line `start`.
#[derive(uniffi::Record, Clone, Copy, Debug, PartialEq, Eq)]
pub struct LiveEdit {
    pub start: u32,
    pub count: u32,
}

impl From<LiveEdit> for Edit {
    fn from(e: LiveEdit) -> Self {
        Edit::new(e.start as usize, e.count as usize)
    }
}

impl From<Edit> for LiveEdit {
    fn from(e: Edit) -> Self {
        LiveEdit {
            start: e.start as u32,
            count: e.count as u32,
        }
    }
}

/// Lines of a note to open in the editor: which they are, where they are in the text of
/// the note (from `start` to before `end`, without the line break after them), and their
/// Markdown, which the editor opens with.
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct LiveBlock {
    pub edit: LiveEdit,
    pub start: u32,
    pub end: u32,
    pub text: String,
}

fn lines_of(text: &str) -> Vec<&str> {
    text.split('\n').collect()
}

/// The lines `edit` of the note `text`, as far as the note has them.
fn opened(text: &str, lines: &[&str], edit: Edit) -> LiveBlock {
    let starts = live::line_starts(lines);
    let (s, e) = (edit.start.min(lines.len()), edit.end().min(lines.len()));
    let from = starts[s].min(text.len());
    let to = if e > s { starts[e] - 1 } else { from };
    let units = units_at(text, [from, to]);
    LiveBlock {
        edit: Edit::new(s, e - s).into(),
        start: units[0],
        end: units[1],
        text: edit.text(lines),
    }
}

/// The block the line `line` of the note `text` belongs to (the last line, where the note
/// has fewer): what a tap on it opens. A blank line between blocks is a block of its own.
#[uniffi::export]
pub fn live_block(text: String, line: u32) -> LiveBlock {
    let lines = lines_of(&text);
    let (s, e) = live::block_of(&blocks(&lines), (line as usize).min(lines.len() - 1));
    opened(&text, &lines, Edit::new(s, e - s))
}

/// Where the lines `edit` begin in the note `text`, in UTF-16 units: what a place in the
/// editor's text is counted from, to be one in the note (`Command::Extract`).
#[uniffi::export]
pub fn live_at(text: String, edit: LiveEdit) -> u32 {
    opened(&text, &lines_of(&text), edit.into()).start
}

/// A note after its editor changed.
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct LiveTyped {
    /// the whole text of the note, to tell the core (`Command::SetText`)
    pub text: String,
    /// the lines the editor holds now
    pub edit: LiveEdit,
    /// the editor's lines were taken out of the note: these open in its place
    pub next: Option<LiveBlock>,
}

/// The editor on the lines `edit` of the note `text` holds `buf` now: the note with it in
/// place of these lines. `gone`: its lines were deleted or cut as a whole, so they leave
/// the note (unless they are all it has) and the line that follows opens.
#[uniffi::export]
pub fn live_typed(text: String, edit: LiveEdit, buf: String, gone: bool) -> LiveTyped {
    let typed = Edit::from(edit).typed(&lines_of(&text), &buf, gone);
    let next = typed
        .next
        .map(|next| opened(&typed.text, &lines_of(&typed.text), next));
    LiveTyped {
        edit: typed.edit.into(),
        next,
        text: typed.text,
    }
}

/// Where the edited lines are after the note was read again.
#[derive(uniffi::Enum, Clone, Debug, PartialEq, Eq)]
pub enum LiveFollow {
    /// The text of the editor stands at these lines now.
    Moved { edit: LiveEdit },
    /// It stands nowhere any more: the editor shows this, what the note has in its place.
    Shows { text: String },
    /// The note ends before the lines: nothing is edited.
    Gone,
}

/// The note was `old` and is `text` now (`Effect::NoteReloaded`, a command that changed
/// it), the editor on the lines `edit` holds `buf`: where the change is all above them,
/// the lines are as far from the end as they were; else they follow their text to where
/// it moved, or the editor shows what stands in their place.
#[uniffi::export]
pub fn live_follow(edit: LiveEdit, buf: String, old: String, text: String) -> LiveFollow {
    let edit = Edit::from(edit);
    match edit
        .shifted(&old, &text)
        .map_or_else(|| edit.follow(&buf, &text), Follow::Moved)
    {
        Follow::Moved(edit) => LiveFollow::Moved { edit: edit.into() },
        Follow::Shows(text) => LiveFollow::Shows { text },
        Follow::Gone => LiveFollow::Gone,
    }
}

/// Where the cursor leaves the editor to.
#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum LiveTo {
    /// the first line of the note that is shown
    First,
    /// the last one
    Last,
    /// the line above the editor
    Above,
    /// the line below it
    Below,
}

/// What of a note Live Preview shows as blocks: the line its text begins at (after the
/// properties), and which lines a fold hides (`folds`: the lines that fold what is below
/// them, `Note::folds`).
fn shown_of<'a>(
    text: &str,
    lines: &'a [&'a str],
    folds: &'a [u32],
) -> (usize, impl Fn(usize) -> bool + 'a) {
    let body = props::parse(text).map_or(0, |(_, body)| body);
    (body, move |line: usize| {
        folds
            .iter()
            .map(|f| *f as usize)
            .any(|f| line > f && line < fold_end(lines, f))
    })
}

/// The block the cursor opens when it leaves the editor on the lines `edit` of the note
/// `text` (an arrow key at its edge, `live_edge`); none where there is no line to go to.
#[uniffi::export]
pub fn live_step(text: String, edit: LiveEdit, to: LiveTo, folds: Vec<u32>) -> Option<LiveBlock> {
    let lines = lines_of(&text);
    let (body, hidden) = shown_of(&text, &lines, &folds);
    let to = match to {
        LiveTo::First => To::First,
        LiveTo::Last => To::Last,
        LiveTo::Above => To::Above,
        LiveTo::Below => To::Below,
    };
    let next = Edit::from(edit).step(to, &blocks(&lines), lines.len(), body, hidden)?;
    Some(opened(&text, &lines, next))
}

/// An editor grown over more lines.
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct LiveGrown {
    pub edit: LiveEdit,
    /// what the editor holds now
    pub text: String,
    /// the units that were put before what it held: cursor and selection move by them
    pub shift: u32,
}

/// The editor on the lines `edit` of the note `text` (what was typed in it is in `text`
/// already) grows over the block above it (`up`), the one below (`down`), or over the whole
/// text of the note (`all`): a selection that runs on into the neighbouring blocks stays
/// one piece of Markdown. None where that is no more than it has.
#[uniffi::export]
pub fn live_grow(
    text: String,
    edit: LiveEdit,
    up: bool,
    down: bool,
    all: bool,
    folds: Vec<u32>,
) -> Option<LiveGrown> {
    let lines = lines_of(&text);
    let (body, hidden) = shown_of(&text, &lines, &folds);
    let shown: Vec<(usize, usize)> = blocks(&lines)
        .into_iter()
        .filter(|(s, _)| *s >= body && !hidden(*s))
        .collect();
    let edit = Edit::from(edit);
    let (above, below) = edit.reach(&shown, up, down);
    let to = if all {
        (body.min(above), lines.len())
    } else {
        (above, below)
    };
    let grown = edit.grown(&lines, to)?;
    Some(LiveGrown {
        edit: grown.edit.into(),
        shift: unit_of(&grown.text, grown.shift),
        text: grown.text,
    })
}

/// A tap below the text of the note `text`: its last line opens where that is blank.
/// None: a line is to be added first (`Command::InsertText` at the end).
#[uniffi::export]
pub fn live_below(text: String) -> Option<LiveBlock> {
    let lines = lines_of(&text);
    Edit::below(&lines).map(|last| opened(&text, &lines, last))
}

/// A tap below the text of the note `text` whose last line is not blank (`live_below` has
/// none): the note with an empty line after it, to tell the core, and that line as the
/// lines the editor holds (`live_block` of it opens).
#[uniffi::export]
pub fn live_append(text: String) -> LiveTyped {
    let added = Edit::append(&text);
    LiveTyped {
        text: added.text,
        edit: added.edit.into(),
        next: None,
    }
}

/// Where the cursor of the editor goes for a tap on a block as it is drawn. The block has
/// the `places` of its spans (`Block::places`), each of which shows `lens` units of text;
/// the tap was `into` units into what span `span` shows; the editor opens on the lines
/// from `start` to `end` of the note (`LiveBlock`). A span that shows something else than
/// is written has no place: the cursor goes behind the last span before it that has one,
/// else before the first after it, else to the end of the lines.
#[uniffi::export]
pub fn live_tap(
    places: Vec<Option<u32>>,
    lens: Vec<u32>,
    span: u32,
    into: u32,
    start: u32,
    end: u32,
) -> u32 {
    let span = span as usize;
    let len = |i: usize| lens.get(i).copied().unwrap_or(0);
    let own = places
        .get(span)
        .copied()
        .flatten()
        .map(|at| at + into.min(len(span)));
    let before = || {
        places
            .iter()
            .enumerate()
            .take(span)
            .rev()
            .find_map(|(i, at)| at.map(|at| at + len(i)))
    };
    let after = || places.iter().skip(span + 1).find_map(|at| *at);
    own.or_else(before)
        .or_else(after)
        .unwrap_or(end)
        .clamp(start, end.max(start))
        - start
}

/// Where the cursor is in the text of the editor.
#[derive(uniffi::Record, Clone, Copy, Debug, PartialEq, Eq)]
pub struct LiveEdge {
    /// in its first line
    pub top: bool,
    /// in its last line
    pub bottom: bool,
    /// before its first character
    pub start: bool,
    /// after its last one
    pub end: bool,
}

/// Where the cursor, at `cursor` of the editor's text `buf`, is in it: at an edge an arrow
/// key leaves the editor (`live_step`).
#[uniffi::export]
pub fn live_edge(buf: String, cursor: u32) -> LiveEdge {
    let at = live::edge(&buf, char_of(&buf, cursor));
    LiveEdge {
        top: at.top,
        bottom: at.bottom,
        start: at.start,
        end: at.end,
    }
}

/// A range of a text: from `start` to before `end`.
#[derive(uniffi::Record, Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextRange {
    pub start: u32,
    pub end: u32,
}

/// Where `query` stands in `text`, whatever its case, in the order of the text.
#[uniffi::export]
pub fn find(text: String, query: String) -> Vec<TextRange> {
    let found = md::find_ranges(&text, &query);
    let units = units_at(&text, found.iter().flat_map(|(a, b)| [*a, *b]));
    units
        .as_chunks::<2>()
        .0
        .iter()
        .map(|[start, end]| TextRange {
            start: *start,
            end: *end,
        })
        .collect()
}

/// The hit the find is at after a step from hit `current` of `count`: forwards (1) or back
/// (-1), around the ends; a step of 0 stays, at the last hit where there are fewer now.
#[uniffi::export]
pub fn find_step(current: u32, count: u32, step: i32) -> u32 {
    if count == 0 {
        return 0;
    }
    md::find_step(current as usize, count as usize, step as isize) as u32
}

/// `text` with `replacement` in place of the hit `only` of `find(text, query)`, or of
/// every hit (none).
#[uniffi::export]
pub fn find_replace(text: String, query: String, replacement: String, only: Option<u32>) -> String {
    let found = md::find_ranges(&text, &query);
    let ranges = match only {
        Some(i) => found.get(i as usize..i as usize + 1).unwrap_or(&[]),
        None => &found[..],
    };
    md::find_replace(&text, ranges, &replacement)
}
