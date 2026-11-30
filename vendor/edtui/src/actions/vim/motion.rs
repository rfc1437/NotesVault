//! Vim's motions: where the cursor goes, and what an operator takes up to there.
use super::screen;
use super::{clamped, count_of, first_non_blank, len, line, Walk};
use crate::actions::Execute;
use crate::helper::find_matching_bracket;
use crate::state::selection::set_selection_with_lines;
use crate::{EditorMode, EditorState, Index2};

/// A motion of vim. `bool` fields of the word motions: a WORD (blank-delimited).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Motion {
    /// `h`, `l`: within the line
    Left,
    Right,
    /// `k`, `j`: by text line (linewise for an operator)
    Up,
    Down,
    /// `gk`, `gj`: by screen row over wrapped lines
    ScreenUp,
    ScreenDown,
    /// `0`, `^`, `_` (a count: that many lines down, linewise), `$`, `|` (to column count)
    LineStart,
    FirstNonBlank,
    FirstNonBlankDown,
    LineEnd,
    Column,
    /// `g0`, `g$`: the start and the end of the screen row
    ScreenLineStart,
    ScreenLineEnd,
    /// `w` `W`, `e` `E`, `b` `B`, `ge` `gE`
    WordForward(bool),
    WordEnd(bool),
    WordBackward(bool),
    WordEndBackward(bool),
    /// `gg`, `G`: the first and the last line, or line count
    FirstLine,
    LastLine,
    /// `f` `F` `t` `T`: the next char `ch` on the line (forward or back, onto it or before it)
    Find { ch: Option<char>, forward: bool, till: bool },
    /// `;` and `,`: the last find again (`reverse`: the other way)
    RepeatFind { reverse: bool },
    /// `%`: the bracket matching the next one on the line; with a count that percentage of
    /// the lines
    MatchingPair,
    /// `}` and `{`
    ParagraphForward,
    ParagraphBackward,
    /// `H`, `M`, `L`: the top, middle and bottom line in sight
    ScreenTop,
    ScreenMiddle,
    ScreenBottom,
}

/// What an operator takes of the text a motion moves over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Exclusive,
    Inclusive,
    Linewise,
}

impl Motion {
    pub(crate) fn is_screen_vertical(self) -> bool {
        matches!(self, Motion::ScreenUp | Motion::ScreenDown)
    }

    /// Where the motion goes from the cursor (`count` as typed, `op`: for an operator) and
    /// how an operator takes the text; none where it cannot move.
    pub(crate) fn target(self, state: &EditorState, count: Option<usize>, op: bool) -> Option<(Index2, Kind)> {
        use Kind::{Exclusive, Inclusive, Linewise};
        let lines = &state.lines;
        if lines.is_empty() {
            return None;
        }
        let n = count_of(count);
        let cur = clamped(state);
        let last = lines.len() - 1;
        let at = |row: usize, col: usize| Index2::new(row, col);
        let moved = |p: Index2| (p != cur).then_some(p);
        Some(match self {
            Motion::Left => (moved(at(cur.row, cur.col.saturating_sub(n)))?, Exclusive),
            Motion::Right => {
                // (an operator takes the last char too: up to the line's end)
                let max = if op { len(lines, cur.row) } else { len(lines, cur.row).saturating_sub(1) };
                (moved(at(cur.row, (cur.col + n).min(max)))?, Exclusive)
            }
            Motion::Up => ((cur.row > 0).then(|| at(cur.row.saturating_sub(n), state.cursor.col))?, Linewise),
            Motion::Down => ((cur.row < last).then(|| at((cur.row + n).min(last), state.cursor.col))?, Linewise),
            Motion::ScreenUp | Motion::ScreenDown => {
                let x = state.want_x.unwrap_or_else(|| screen::sub_and_x(state, cur).1);
                (screen::vertical(state, cur, x, n, self == Motion::ScreenDown)?, Exclusive)
            }
            Motion::LineStart => (at(cur.row, 0), Exclusive),
            Motion::FirstNonBlank => (at(cur.row, first_non_blank(lines, cur.row)), Exclusive),
            Motion::FirstNonBlankDown => {
                let row = (cur.row + n - 1).min(last);
                (at(row, first_non_blank(lines, row)), Linewise)
            }
            Motion::LineEnd => {
                let row = (cur.row + n - 1).min(last);
                (at(row, screen::last_col(state, row)), Inclusive)
            }
            Motion::Column => (at(cur.row, (n - 1).min(screen::last_col(state, cur.row))), Exclusive),
            Motion::ScreenLineStart => (screen::row_edge(state, cur, false), Exclusive),
            Motion::ScreenLineEnd => (screen::row_edge(state, cur, true), Inclusive),
            Motion::WordForward(big) => {
                let mut w = Walk::new(lines, cur);
                w.fwd_word(n, big, op);
                let mut p = w.pos;
                if !op {
                    // (not onto a line's end)
                    p.col = p.col.min(len(lines, p.row).saturating_sub(1));
                }
                (moved(p)?, Exclusive)
            }
            Motion::WordEnd(big) => {
                let mut w = Walk::new(lines, cur);
                w.end_word(n, big, false);
                (moved(w.pos)?, Inclusive)
            }
            Motion::WordBackward(big) => {
                let mut w = Walk::new(lines, cur);
                w.bck_word(n, big);
                (moved(w.pos)?, Exclusive)
            }
            Motion::WordEndBackward(big) => {
                let mut w = Walk::new(lines, cur);
                w.bckend_word(n, big);
                let mut p = w.pos;
                p.col = p.col.min(len(lines, p.row).saturating_sub(1));
                (moved(p)?, Inclusive)
            }
            Motion::FirstLine | Motion::LastLine => {
                let default = if self == Motion::FirstLine { 0 } else { last };
                let row = count.map_or(default, |c| c.saturating_sub(1)).min(last);
                (at(row, first_non_blank(lines, row)), Linewise)
            }
            Motion::Find { ch, forward, till } => find(state, cur, ch?, forward, till, n, false)?,
            Motion::RepeatFind { reverse } => {
                let (ch, forward, till) = state.last_find?;
                find(state, cur, ch, forward != reverse, till, n, true)?
            }
            Motion::MatchingPair => {
                if let Some(c) = count {
                    let row = ((c.min(100) * lines.len()).div_ceil(100)).saturating_sub(1).min(last);
                    (at(row, first_non_blank(lines, row)), Linewise)
                } else {
                    let l = line(lines, cur.row);
                    let col = (cur.col..l.len()).find(|&c| "()[]{}".contains(l[c]))?;
                    (find_matching_bracket(lines, at(cur.row, col))?, Inclusive)
                }
            }
            Motion::ParagraphForward => {
                let mut row = cur.row;
                for _ in 0..n {
                    let from = row;
                    while row < last && len(lines, row) == 0 {
                        row += 1;
                    }
                    while row < last && len(lines, row) != 0 {
                        row += 1;
                    }
                    if row == from {
                        break;
                    }
                }
                if row == last && len(lines, row) != 0 {
                    // (no empty line after: to the end, the last char taken too)
                    let col = if op { len(lines, row) } else { screen::last_col(state, row) };
                    (moved(at(row, col))?, Exclusive)
                } else {
                    (moved(at(row, 0))?, Exclusive)
                }
            }
            Motion::ParagraphBackward => {
                let mut row = cur.row;
                for _ in 0..n {
                    let from = row;
                    while row > 0 && len(lines, row) == 0 {
                        row -= 1;
                    }
                    while row > 0 && len(lines, row) != 0 {
                        row -= 1;
                    }
                    if row == from {
                        break;
                    }
                }
                (moved(at(row, 0))?, Exclusive)
            }
            Motion::ScreenTop | Motion::ScreenMiddle | Motion::ScreenBottom => {
                let which = match self {
                    Motion::ScreenTop => 0,
                    Motion::ScreenMiddle => 1,
                    _ => 2,
                };
                let row = screen::screen_line(state, which, n);
                (at(row, first_non_blank(lines, row)), Linewise)
            }
        })
    }

    /// The char a find waits for.
    pub(crate) fn char_arg(&mut self) -> Option<&mut Option<char>> {
        match self {
            Motion::Find { ch, .. } => Some(ch),
            _ => None,
        }
    }

    /// Kept for `;` and `,` as soon as the char is known (also where it is not found).
    pub(crate) fn remember(self, state: &mut EditorState) {
        if let Motion::Find { ch: Some(c), forward, till } = self {
            state.last_find = Some((c, forward, till));
        }
    }
}

/// The `n`th `ch` on the cursor's line, forward or back; `till`: the char before it (after
/// it, going back). Repeated (`;`) a till skips the char right next to the cursor.
fn find(state: &EditorState, cur: Index2, ch: char, forward: bool, till: bool, n: usize, repeat: bool) -> Option<(Index2, Kind)> {
    let n = n.max(1);
    let l = line(&state.lines, cur.row);
    let skip = usize::from(till && repeat);
    if forward {
        let from = cur.col + 1 + skip;
        let col = (from..l.len()).filter(|&c| l[c] == ch).nth(n - 1)?;
        Some((Index2::new(cur.row, if till { col - 1 } else { col }), Kind::Inclusive))
    } else {
        let to = cur.col.saturating_sub(skip);
        let col = (0..to).rev().filter(|&c| l[c] == ch).nth(n - 1)?;
        Some((Index2::new(cur.row, if till { col + 1 } else { col }), Kind::Exclusive))
    }
}

/// A motion as a command of its own: the cursor goes there (and the selection with it in
/// visual mode).
#[derive(Clone, Copy, Debug)]
pub struct Move {
    pub motion: Motion,
    pub count: Option<usize>,
}

impl Move {
    #[must_use]
    pub fn new(motion: Motion) -> Self {
        Self { motion, count: None }
    }

    #[must_use]
    pub fn times(motion: Motion, count: usize) -> Self {
        Self { motion, count: Some(count) }
    }
}

impl Execute for Move {
    fn set_count(&mut self, count: usize) {
        self.count = Some(count);
    }

    fn char_arg(&mut self) -> Option<&mut Option<char>> {
        self.motion.char_arg()
    }

    fn execute(&mut self, state: &mut EditorState) {
        self.motion.remember(state);
        let x = self.motion.is_screen_vertical().then(|| {
            let cur = clamped(state);
            state.want_x.unwrap_or_else(|| screen::sub_and_x(state, cur).1)
        });
        if let Some((to, _)) = self.motion.target(state, self.count, false) {
            state.cursor = to;
        }
        if x.is_some() {
            state.want_x = x;
        }
        if state.mode == EditorMode::Visual {
            set_selection_with_lines(&mut state.selection, state.cursor, &state.lines);
        }
    }
}
