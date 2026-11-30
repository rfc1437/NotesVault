//! The screen rows lines wrap into, as the view draws them (`view::line_wrapper`), for the
//! motions over screen rows and for scrolling. Before the editor was drawn (no width known)
//! and without wrapping each line is one row.
use super::{first_non_blank, len, line};
use crate::actions::Execute;
use crate::state::selection::set_selection_with_lines;
use crate::view::line_wrapper::LineWrapper;
use crate::{EditorMode, EditorState, Index2};

/// The width lines wrap at (practically none where they do not wrap).
pub(crate) fn width(state: &EditorState) -> usize {
    let w = state.view.screen_area.width as usize;
    if state.view.wrap && w > 0 {
        w
    } else {
        usize::MAX / 4
    }
}

/// The height of the view, at least a row.
pub(crate) fn height(state: &EditorState) -> usize {
    (state.view.screen_area.height as usize).max(1)
}

/// The number of screen rows of line `row`.
pub(crate) fn rows(state: &EditorState, row: usize) -> usize {
    LineWrapper::row_count(line(&state.lines, row), width(state), state.view.tab_width)
}

/// The screen row within its line, and the screen column, of `pos`.
pub(crate) fn sub_and_x(state: &EditorState, pos: Index2) -> (usize, usize) {
    LineWrapper::position(line(&state.lines, pos.row), pos.col, width(state), state.view.tab_width)
}

/// The char of line `row` at screen row `sub` and column `x` of it.
pub(crate) fn col_at(state: &EditorState, row: usize, sub: usize, x: usize) -> usize {
    let past_end = state.mode == EditorMode::Insert;
    let l = line(&state.lines, row);
    LineWrapper::col_at(l, sub, x, width(state), state.view.tab_width, past_end)
}

/// `n` screen rows down (or up) from `from`, at the screen column `x`; none where it cannot
/// move at all.
pub(crate) fn vertical(state: &EditorState, from: Index2, x: usize, n: usize, down: bool) -> Option<Index2> {
    let (mut row, (mut sub, _)) = (from.row, sub_and_x(state, from));
    let start = (row, sub);
    for _ in 0..n {
        if down {
            if sub + 1 < rows(state, row) {
                sub += 1;
            } else if row + 1 < state.lines.len() {
                (row, sub) = (row + 1, 0);
            } else {
                break;
            }
        } else if sub > 0 {
            sub -= 1;
        } else if row > 0 {
            row -= 1;
            sub = rows(state, row) - 1;
        } else {
            break;
        }
    }
    ((row, sub) != start).then(|| Index2::new(row, col_at(state, row, sub, x)))
}

/// The first char (or the last) of the screen row `pos` is on.
pub(crate) fn row_edge(state: &EditorState, pos: Index2, end: bool) -> Index2 {
    let (sub, _) = sub_and_x(state, pos);
    let col = if end { col_at(state, pos.row, sub, usize::MAX) } else { col_at(state, pos.row, sub, 0) };
    Index2::new(pos.row, col)
}

/// The top of the view: its first line and the rows of it scrolled out.
fn top(state: &EditorState) -> (usize, usize) {
    let row = state.view.viewport.y.min(state.lines.len().saturating_sub(1));
    (row, state.view.top_skip.min(rows(state, row) - 1))
}

/// `n` screen rows on from (`row`, `sub`), down or up; stops at the first row or the last.
fn walk(state: &EditorState, (mut row, mut sub): (usize, usize), mut n: usize, down: bool) -> (usize, usize) {
    let last = state.lines.len().saturating_sub(1);
    while n > 0 {
        if down {
            let left = rows(state, row) - 1 - sub;
            if n <= left {
                sub += n;
                n = 0;
            } else if row == last {
                sub += left;
                n = 0;
            } else {
                n -= left + 1;
                (row, sub) = (row + 1, 0);
            }
        } else if n <= sub {
            sub -= n;
            n = 0;
        } else if row == 0 {
            sub = 0;
            n = 0;
        } else {
            n -= sub + 1;
            row -= 1;
            sub = rows(state, row) - 1;
        }
    }
    (row, sub)
}

/// The lines in sight: (line, its first screen row in the view, it is shown whole).
pub(crate) fn visible(state: &EditorState) -> Vec<(usize, usize, bool)> {
    let (top, skip) = top(state);
    let h = height(state);
    let mut out = vec![];
    let mut at = 0;
    for row in top..state.lines.len().max(1) {
        if at >= h {
            break;
        }
        let n = rows(state, row) - if row == top { skip } else { 0 };
        out.push((row, at, at + n <= h && (row != top || skip == 0)));
        at += n;
    }
    out
}

fn set_top(state: &mut EditorState, (row, sub): (usize, usize)) {
    state.view.viewport.y = row;
    state.view.top_skip = sub;
}

/// The screen row (from the top of the text) of the top of the view whose last row shows the
/// last row of the text: the view does not scroll on past it.
fn end_top(state: &EditorState) -> (usize, usize) {
    let last = state.lines.len().saturating_sub(1);
    let (row, sub) = walk(state, (last, rows(state, last) - 1), height(state) - 1, false);
    if sub > 0 {
        (row + 1, 0)
    } else {
        (row, 0)
    }
}

fn before(a: (usize, usize), b: (usize, usize)) -> bool {
    a.0 < b.0 || (a.0 == b.0 && a.1 < b.1)
}

/// Scrolling the view, and the cursor with it where it would leave it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scroll {
    /// `Ctrl-d`, `Ctrl-u`: half a view, the cursor as many rows
    HalfDown,
    HalfUp,
    /// `Ctrl-f`, `Ctrl-b` (PageDown, PageUp): a view less two rows
    PageDown,
    PageUp,
    /// `zt`, `zz`, `zb`: the cursor's row at the top, the middle, the bottom
    CursorTop,
    CursorMiddle,
    CursorBottom,
}

#[derive(Clone, Copy, Debug)]
pub struct ScrollView(pub Scroll);

impl Execute for ScrollView {
    fn execute(&mut self, state: &mut EditorState) {
        if state.lines.is_empty() {
            return;
        }
        let h = height(state);
        let cur = Index2::new(state.cursor.row.min(state.lines.len() - 1), state.cursor.col);
        let (sub, x) = sub_and_x(state, cur);
        let view = top(state);
        match self.0 {
            Scroll::HalfDown | Scroll::HalfUp => {
                let down = self.0 == Scroll::HalfDown;
                let n = (h / 2).max(1);
                let mut to = walk(state, view, n, down);
                if down && before(end_top(state), to) {
                    to = end_top(state).max(view);
                }
                set_top(state, to);
                if let Some(c) = vertical(state, cur, x, n, down) {
                    state.cursor = c;
                }
            }
            Scroll::PageDown => {
                let last = state.lines.len() - 1;
                let mut to = walk(state, view, h.saturating_sub(2).max(1), true);
                if to.0 == last {
                    to.1 = 0;
                }
                set_top(state, to);
                if before((cur.row, sub), to) {
                    let col = if to.1 == 0 { first_non_blank(&state.lines, to.0) } else { col_at(state, to.0, to.1, 0) };
                    state.cursor = Index2::new(to.0, col);
                }
            }
            Scroll::PageUp => {
                if view == (0, 0) {
                    return;
                }
                let to = walk(state, view, h.saturating_sub(2).max(1), false);
                // (a line cut at the top: shown from its start)
                let to = (to.0, 0);
                set_top(state, to);
                let bottom = walk(state, to, h - 1, true);
                if before(bottom, (cur.row, sub)) {
                    state.cursor = Index2::new(bottom.0, col_at(state, bottom.0, bottom.1, 0));
                }
            }
            Scroll::CursorTop | Scroll::CursorMiddle | Scroll::CursorBottom => {
                let above = match self.0 {
                    Scroll::CursorTop => 0,
                    Scroll::CursorMiddle => (h - 1) / 2,
                    _ => h - 1,
                };
                let (row, skip) = walk(state, (cur.row, sub), above, false);
                // (a line shown whole at the top, unless the cursor's own is cut)
                let to = if skip > 0 && row < cur.row { (row + 1, 0) } else if row == cur.row { (row, skip.min((sub + 1).saturating_sub(h))) } else { (row, skip) };
                set_top(state, to);
            }
        }
        if state.mode == EditorMode::Visual {
            set_selection_with_lines(&mut state.selection, state.cursor, &state.lines);
        }
    }
}

/// The line `H`, `M` or `L` goes to (`which`: 0, 1, 2), with a count `n` from the top or the
/// bottom.
pub(crate) fn screen_line(state: &EditorState, which: u8, n: usize) -> usize {
    let n = n.max(1);
    let shown = visible(state);
    let Some(&(first, _, _)) = shown.first() else { return 0 };
    let whole: Vec<usize> = shown.iter().filter(|v| v.2).map(|v| v.0).collect();
    match which {
        0 => shown.get(n - 1).or(shown.last()).map_or(first, |v| v.0),
        1 => {
            let total: usize = shown.iter().map(|&(r, at, _)| (at + rows(state, r)).min(height(state))).max().unwrap_or(1);
            let mid = (total.saturating_sub(1)) / 2;
            shown.iter().rev().find(|v| v.1 <= mid).map_or(first, |v| v.0)
        }
        _ => {
            let pool = if whole.is_empty() { shown.iter().map(|v| v.0).collect() } else { whole };
            pool[pool.len().saturating_sub(n)]
        }
    }
}

/// The last char of line `row` (for `$`).
pub(crate) fn last_col(state: &EditorState, row: usize) -> usize {
    len(&state.lines, row).saturating_sub(1)
}
