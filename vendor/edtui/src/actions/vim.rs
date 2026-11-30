//! Vim's grammar (NotesVault addition to the vendored edtui).
//!
//! Upstream edtui binds a fixed set of key sequences to actions of their own (`dw`, `ciw`,
//! `dd`…). Here an operator (`d`, `c`, `y`, `>`, `<`, `g~`, `gu`, `gU`) takes any motion
//! ([`Motion`]) or text object ([`TextObject`]) with counts before and after it (`3dw`,
//! `d3w`), as vim does; the motions follow vim's rules for what an operator takes (exclusive,
//! inclusive, linewise, and the special cases of `cw` and of an exclusive motion that ends
//! in column 0). The screen-row motions (`gj`, `gk`, `g0`, `g$`, `H`, `M`, `L`) and the
//! scrolling (`Ctrl-d`, `zz`…) work on the rows the view wraps lines into
//! (`view::line_wrapper`).
//!
//! The actions keep the upstream conventions: a change takes one undo step
//! (`EditorState::capture`), a linewise yank is held with a leading `\n` in the clipboard.
mod motion;
mod object;
mod operator;
mod screen;
mod visual;

pub use motion::{Motion, Move};
pub use object::TextObject;
pub use operator::{Join, Operate, Operator, Put, Replace, Target, ToggleCaseChars};
pub use screen::{Scroll, ScrollView};
pub use visual::{OperateSelection, Reselect, SelectObject, SwapEnds, VisualSwitch};

use super::Execute;
use crate::{EditorState, Index2, Lines};
use jagged::index::RowIndex;
use std::fmt;
use std::rc::Rc;

/// (NotesVault) The largest count a command takes: one typed (`3` in `3j`, both counts of
/// `2d3w` multiplied) or given to an action directly is taken as this where it is larger, as
/// vim does at its own limit. It keeps the cursor arithmetic far from overflowing and bounds
/// how often anything is repeated; no text has as many lines.
pub const MAX_COUNT: usize = 999_999;

/// (NotesVault) How much a counted edit may add to the text at once, in chars and line
/// breaks (`p`/`P` with a count: the clipboard's chars times the count; new lines by count):
/// one that would add more is not done at all, the text, the cursor and the undo history
/// stay as they are. A put without a count is not limited: the clipboard is in memory
/// already.
pub const MAX_GROWTH: usize = 1 << 20;

/// (NotesVault) How often `>`/`<` shift lines at once (the count of visual mode's `>`): more
/// is not done at all.
pub const MAX_SHIFT: usize = 100;

/// A count as an action takes it: one where none was given (or zero), at most `MAX_COUNT`.
pub(crate) fn count_of(count: Option<usize>) -> usize {
    count.unwrap_or(1).clamp(1, MAX_COUNT)
}

/// How often an action of upstream's repeats for its count (zero stays zero).
pub(crate) fn bounded(count: usize) -> usize {
    count.min(MAX_COUNT)
}

/// `count` times `units` chars may be added to the text at once (`MAX_GROWTH`); once always.
pub(crate) fn may_grow(units: usize, count: usize) -> bool {
    count <= 1 || units.checked_mul(count).is_some_and(|n| n <= MAX_GROWTH)
}

/// The lines `rows` put in before line `at` (after the last line where `at` is past it), in
/// one move of the lines after them.
pub(crate) fn insert_rows(lines: &mut Lines, at: usize, rows: impl IntoIterator<Item = Vec<char>>) {
    let mut tail = if at < lines.len() { lines.split_off(Index2::new(at, 0)) } else { Lines::default() };
    for r in rows {
        lines.push(r);
    }
    lines.append(&mut tail);
}

/// The `n` lines from line `at` on taken out (fewer where there are no more), in one move of
/// the lines after them. (NotesVault: `Lines::remove` moves them once per line.)
pub(crate) fn remove_rows(lines: &mut Lines, at: usize, n: usize) -> Vec<Vec<char>> {
    if n == 0 || at >= lines.len() {
        return Vec::new();
    }
    let mut out = lines.split_off(Index2::new(at, 0));
    if n < out.len() {
        let mut rest = out.split_off(Index2::new(n, 0));
        lines.append(&mut rest);
    }
    out.into_vecs()
}

/// How `>>`/`<<` shift a line (see [`EditorState::set_line_shift`]).
pub type LineShift = Rc<dyn Fn(&str, bool) -> String>;

/// An edit of the host application, run as an action (see [`EditorState::host_edit`]).
#[derive(Clone)]
pub struct HostEdit(pub Rc<dyn Fn(&mut EditorState)>);

impl fmt::Debug for HostEdit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("HostEdit")
    }
}

impl Execute for HostEdit {
    fn execute(&mut self, state: &mut EditorState) {
        // (inside an insert session the step taken as it began covers it)
        state.capture();
        (self.0)(state);
    }
}

/// The chars of line `row` (none past the last line).
pub(crate) fn line(lines: &Lines, row: usize) -> &[char] {
    lines.get(RowIndex::new(row)).map_or(&[], Vec::as_slice)
}

pub(crate) fn len(lines: &Lines, row: usize) -> usize {
    line(lines, row).len()
}

pub(crate) fn is_blank(c: char) -> bool {
    c == ' ' || c == '\t'
}

/// The column of the first non-blank of line `row`, its length where it is all blank.
pub(crate) fn first_non_blank_or_end(lines: &Lines, row: usize) -> usize {
    let l = line(lines, row);
    l.iter().position(|&c| !is_blank(c)).unwrap_or(l.len())
}

/// Where `^` goes: the first non-blank, else the last char.
pub(crate) fn first_non_blank(lines: &Lines, row: usize) -> usize {
    first_non_blank_or_end(lines, row).min(len(lines, row).saturating_sub(1))
}

/// The cursor as normal mode has it: on a line, on a char of it (column 0 on an empty line).
pub(crate) fn clamped(state: &EditorState) -> Index2 {
    let row = state.cursor.row.min(state.lines.len().saturating_sub(1));
    let col = state.cursor.col.min(len(&state.lines, row).saturating_sub(1));
    Index2::new(row, col)
}

/// The class of a char for word motions, as vim's `cls()`: 0 a blank (or the end of a line),
/// 1 punctuation (any non-blank for a WORD), 2 a word char.
pub(crate) fn class(c: Option<char>, big: bool) -> u8 {
    match c {
        None => 0,
        Some(c) if is_blank(c) => 0,
        Some(_) if big => 1,
        Some(c) if c.is_alphanumeric() || c == '_' => 2,
        Some(_) => 1,
    }
}

/// A stretch of the text an operator acts on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Region {
    /// From `start` up to `end`, not included; an `end` at column 0 of a later line takes
    /// the line break before it, a column past a line's end its line break.
    Chars { start: Index2, end: Index2 },
    /// The whole lines `first..=last`.
    Lines { first: usize, last: usize },
}

impl Region {
    /// The text, as the clipboard holds it (whole lines after a `\n`).
    pub(crate) fn text(&self, lines: &Lines) -> String {
        match *self {
            Region::Lines { first, last } => {
                let mut out = String::new();
                for row in first..=last.min(lines.len().saturating_sub(1)) {
                    out.push('\n');
                    out.extend(line(lines, row));
                }
                out
            }
            Region::Chars { start, end } => {
                let mut out = String::new();
                for row in start.row..=end.row {
                    let l = line(lines, row);
                    let a = if row == start.row { start.col.min(l.len()) } else { 0 };
                    let b = if row == end.row { end.col.min(l.len()) } else { l.len() };
                    if row > start.row {
                        out.push('\n');
                    }
                    out.extend(&l[a..b.max(a)]);
                }
                out
            }
        }
    }

    /// The first line and the last that the region touches (for a linewise operator).
    pub(crate) fn rows(&self) -> (usize, usize) {
        match *self {
            Region::Lines { first, last } => (first, last),
            Region::Chars { start, end } if end.col == 0 && end.row > start.row => {
                (start.row, end.row - 1)
            }
            Region::Chars { start, end } => (start.row, end.row),
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        matches!(*self, Region::Chars { start, end } if start == end)
    }

    /// Takes the region out of `lines`; whole lines leave an empty line where they were all.
    pub(crate) fn remove(&self, lines: &mut Lines) {
        match *self {
            Region::Lines { first, last } => {
                remove_rows(lines, first, (last + 1).saturating_sub(first));
                if lines.is_empty() {
                    lines.push(Vec::new());
                }
            }
            Region::Chars { start, end } => {
                let tail: Vec<char> = {
                    let l = line(lines, end.row);
                    l[end.col.min(l.len())..].to_vec()
                };
                remove_rows(lines, start.row + 1, end.row.saturating_sub(start.row));
                if let Some(row) = lines.get_mut(RowIndex::new(start.row)) {
                    row.truncate(start.col.min(row.len()));
                    row.extend(tail);
                }
            }
        }
    }

    /// The chars of the region changed by `f` (case changes, `r` in visual mode).
    pub(crate) fn map_chars(&self, lines: &mut Lines, f: impl Fn(char) -> char) {
        let (first, last, a, b) = match *self {
            Region::Lines { first, last } => (first, last, 0, usize::MAX),
            Region::Chars { start, end } => (start.row, end.row, start.col, end.col),
        };
        for row in first..=last.min(lines.len().saturating_sub(1)) {
            if let Some(l) = lines.get_mut(RowIndex::new(row)) {
                let from = if row == first { a } else { 0 };
                let to = if row == last { b.min(l.len()) } else { l.len() };
                for c in l.iter_mut().take(to).skip(from) {
                    *c = f(*c);
                }
            }
        }
    }
}

/// Inserts `text` at `at`, its line breaks splitting the line; returns the position after it.
pub(crate) fn insert_text(lines: &mut Lines, at: Index2, text: &str) -> Index2 {
    if lines.is_empty() {
        lines.push(Vec::new());
    }
    let row = at.row.min(lines.len() - 1);
    let Some(l) = lines.get_mut(RowIndex::new(row)) else {
        return at;
    };
    let col = at.col.min(l.len());
    let tail: Vec<char> = l.drain(col..).collect();
    let mut parts = text.split('\n');
    l.extend(parts.next().unwrap_or_default().chars());
    // (the lines after the first go in at once, `insert_rows`: one move of the lines after
    // them, however many line breaks the text has)
    let mut rows: Vec<Vec<char>> = parts.map(|part| part.chars().collect()).collect();
    let Some(last) = rows.last_mut() else {
        let end = Index2::new(row, l.len());
        l.extend(tail);
        return end;
    };
    let col = last.len();
    last.extend(tail);
    let end = Index2::new(row + rows.len(), col);
    insert_rows(lines, row + 1, rows);
    end
}

/// A position moving through the text as vim's cursor does in its word motions: a line's
/// end (the column after its last char) is a position of its own, and a blank.
pub(crate) struct Walk<'a> {
    pub(crate) lines: &'a Lines,
    pub(crate) pos: Index2,
}

impl<'a> Walk<'a> {
    pub(crate) fn new(lines: &'a Lines, pos: Index2) -> Self {
        Self { lines, pos }
    }

    fn ch(&self) -> Option<char> {
        line(self.lines, self.pos.row).get(self.pos.col).copied()
    }

    pub(crate) fn cls(&self, big: bool) -> u8 {
        class(self.ch(), big)
    }

    fn line_empty(&self) -> bool {
        self.pos.col == 0 && len(self.lines, self.pos.row) == 0
    }

    /// One position on: 0 within the line, 2 onto its end, 1 onto the next line, -1 at the
    /// end of the text (as vim's `inc_cursor`).
    fn inc(&mut self) -> i8 {
        let l = len(self.lines, self.pos.row);
        if self.pos.col < l {
            self.pos.col += 1;
            return if self.pos.col < l { 0 } else { 2 };
        }
        if self.pos.row + 1 < self.lines.len() {
            self.pos = Index2::new(self.pos.row + 1, 0);
            return 1;
        }
        -1
    }

    /// One position back: 0 within the line, 1 onto the end of the line before, -1 at the
    /// start of the text (as vim's `dec_cursor`).
    fn dec(&mut self) -> i8 {
        if self.pos.col > 0 {
            self.pos.col = self.pos.col.min(len(self.lines, self.pos.row)) - 1;
            return 0;
        }
        if self.pos.row > 0 {
            self.pos.row -= 1;
            self.pos.col = len(self.lines, self.pos.row);
            return 1;
        }
        -1
    }

    /// vim's `fwd_word` (`w`, `W`): with `eol` (an operator) the last word stops at the end
    /// of its line.
    pub(crate) fn fwd_word(&mut self, count: usize, big: bool, eol: bool) {
        for k in (0..count).rev() {
            let sclass = self.cls(big);
            let last_line = self.pos.row + 1 == self.lines.len();
            let i = self.inc();
            if i == -1 || (i >= 1 && last_line) || (i >= 1 && eol && k == 0) {
                return;
            }
            if sclass != 0 {
                while self.cls(big) == sclass {
                    let i = self.inc();
                    if i == -1 || (i >= 1 && eol && k == 0) {
                        return;
                    }
                }
            }
            while self.cls(big) == 0 {
                if self.line_empty() {
                    break;
                }
                let i = self.inc();
                if i == -1 || (i >= 1 && eol && k == 0) {
                    return;
                }
            }
        }
    }

    fn skip_class(&mut self, cclass: u8, big: bool, forward: bool) -> bool {
        while self.cls(big) == cclass {
            if (if forward { self.inc() } else { self.dec() }) == -1 {
                return true;
            }
        }
        false
    }

    /// vim's `end_word` (`e`, `E`); `stop`: stay at the end of the word the cursor is at the
    /// end of (`cw`).
    pub(crate) fn end_word(&mut self, count: usize, big: bool, mut stop: bool) {
        for _ in 0..count {
            let sclass = self.cls(big);
            if self.inc() == -1 {
                return;
            }
            if self.cls(big) == sclass && sclass != 0 {
                if self.skip_class(sclass, big, true) {
                    return;
                }
            } else if !stop || sclass == 0 {
                while self.cls(big) == 0 {
                    if self.inc() == -1 {
                        return;
                    }
                }
                let c = self.cls(big);
                if self.skip_class(c, big, true) {
                    return;
                }
            }
            self.dec();
            stop = false;
        }
    }

    /// vim's `bck_word` (`b`, `B`).
    pub(crate) fn bck_word(&mut self, count: usize, big: bool) {
        'count: for _ in 0..count {
            if self.dec() == -1 {
                return;
            }
            // (vim's `stop` is false for `b`: the word before is always gone to)
            while self.cls(big) == 0 {
                if self.line_empty() {
                    continue 'count;
                }
                if self.dec() == -1 {
                    return;
                }
            }
            let c = self.cls(big);
            if self.skip_class(c, big, false) {
                return;
            }
            self.inc();
        }
    }

    /// vim's `bckend_word` (`ge`, `gE`).
    pub(crate) fn bckend_word(&mut self, count: usize, big: bool) {
        for _ in 0..count {
            let sclass = self.cls(big);
            if self.dec() == -1 {
                return;
            }
            if sclass != 0 {
                while self.cls(big) == sclass {
                    if self.dec() == -1 {
                        return;
                    }
                }
            }
            while self.cls(big) == 0 {
                if self.line_empty() {
                    break;
                }
                if self.dec() == -1 {
                    return;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
