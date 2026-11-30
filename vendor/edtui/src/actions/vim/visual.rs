//! Visual mode: operators on the selection, text objects that select, `o`, `v`/`V` in visual
//! mode, `gv`.
use super::operator::apply;
use super::{len, Motion, Operate, Operator, Region, Target, TextObject};
use crate::actions::{Execute, SwitchMode};
use crate::state::selection::{set_selection_with_lines, Selection};
use crate::{EditorMode, EditorState, Index2};

/// The selection as a region; `lines`: its whole lines (`V`, and `D`, `Y`… in visual mode).
/// A selection ending on an empty line (or past a line's end) takes its line break.
pub(crate) fn selection_region(state: &EditorState, lines: bool) -> Option<Region> {
    let sel = state.selection.as_ref()?;
    let (s, e) = (sel.start(), sel.end());
    let last = state.lines.len().checked_sub(1)?;
    let (s, e) = (Index2::new(s.row.min(last), s.col), Index2::new(e.row.min(last), e.col));
    if sel.line_mode || lines {
        return Some(Region::Lines { first: s.row, last: e.row });
    }
    let l = len(&state.lines, e.row);
    let end = if e.col < l {
        Index2::new(e.row, e.col + 1)
    } else if e.row < last {
        Index2::new(e.row + 1, 0)
    } else {
        Index2::new(e.row, l)
    };
    Some(Region::Chars { start: Index2::new(s.row, s.col.min(len(&state.lines, s.row))), end })
}

/// An operator on the selection (`d`, `c`, `y`, `>`, `<`, `~`, `u`, `U`; `lines`: on its whole
/// lines). Repeated with `.` it takes as much from the cursor: as many lines, or as many
/// chars of one line.
#[derive(Clone, Copy, Debug)]
pub struct OperateSelection {
    pub op: Operator,
    pub lines: bool,
    pub count: Option<usize>,
    replay: Option<(Target, usize)>,
}

impl OperateSelection {
    #[must_use]
    pub fn new(op: Operator) -> Self {
        Self { op, lines: false, count: None, replay: None }
    }

    #[must_use]
    pub fn lines(op: Operator) -> Self {
        Self { op, lines: true, count: None, replay: None }
    }
}

impl Execute for OperateSelection {
    fn set_count(&mut self, count: usize) {
        self.count = Some(count);
    }

    fn is_repeatable(&self) -> bool {
        self.op != Operator::Yank
    }

    fn execute(&mut self, state: &mut EditorState) {
        if state.mode != EditorMode::Visual {
            if let Some((target, n)) = self.replay {
                Operate { op: self.op, target, count: Some(n) }.execute(state);
            }
            return;
        }
        // (shifted too often: not done, the selection stays, as `apply` would leave the text)
        if matches!(self.op, Operator::Indent | Operator::Outdent) && self.count.unwrap_or(1) > super::MAX_SHIFT {
            return;
        }
        let Some(region) = selection_region(state, self.lines) else { return };
        self.replay = match region {
            Region::Lines { first, last } => Some((Target::Line, last - first + 1)),
            Region::Chars { start, end } if start.row == end.row && end.col > start.col => Some((Target::Motion(Motion::Right), end.col - start.col)),
            Region::Chars { .. } => None,
        };
        state.last_visual = state.selection.clone().map(|s| (s, state.cursor));
        state.selection = None;
        state.mode = EditorMode::Normal;
        apply(state, self.op, region, self.count.unwrap_or(1));
        if state.mode != EditorMode::Insert {
            state.clamp_column();
        }
    }
}

/// A text object in visual mode: it becomes the selection.
#[derive(Clone, Copy, Debug)]
pub struct SelectObject(pub TextObject, pub Option<usize>);

impl Execute for SelectObject {
    fn set_count(&mut self, count: usize) {
        self.1 = Some(count);
    }

    fn execute(&mut self, state: &mut EditorState) {
        if state.mode != EditorMode::Visual {
            return;
        }
        match self.0.region(state, self.1) {
            Some(Region::Chars { start, end }) if end != start => {
                let last = if end.col > 0 { Index2::new(end.row, end.col - 1) } else { Index2::new(end.row - 1, len(&state.lines, end.row - 1)) };
                state.selection = Some(Selection::new(start, last));
                state.cursor = last;
            }
            Some(Region::Lines { first, last }) => {
                state.selection = Some(Selection::new(Index2::new(first, 0), Index2::new(first, 0)).line_mode());
                state.cursor = Index2::new(last, 0);
                set_selection_with_lines(&mut state.selection, state.cursor, &state.lines);
            }
            _ => {}
        }
    }
}

/// `o` in visual mode: the cursor to the other end of the selection.
#[derive(Clone, Copy, Debug)]
pub struct SwapEnds;

impl Execute for SwapEnds {
    fn execute(&mut self, state: &mut EditorState) {
        let cursor = state.cursor;
        let Some(sel) = &mut state.selection else { return };
        if sel.line_mode {
            let anchor = sel.anchor.unwrap_or(sel.start);
            sel.anchor = Some(cursor);
            state.cursor = anchor;
            set_selection_with_lines(&mut state.selection, state.cursor, &state.lines);
        } else {
            std::mem::swap(&mut sel.start, &mut sel.end);
            state.cursor = sel.end;
        }
    }
}

/// `v` and `V` in visual mode: to characterwise or linewise selection, or out of visual
/// mode where it is that already.
#[derive(Clone, Copy, Debug)]
pub struct VisualSwitch {
    pub line: bool,
}

impl Execute for VisualSwitch {
    fn execute(&mut self, state: &mut EditorState) {
        let Some(sel) = state.selection.clone().filter(|_| state.mode == EditorMode::Visual) else { return };
        if sel.line_mode == self.line {
            SwitchMode(EditorMode::Normal).execute(state);
        } else if self.line {
            state.selection = Some(Selection::new(sel.start, sel.start).line_mode());
            set_selection_with_lines(&mut state.selection, state.cursor, &state.lines);
        } else {
            state.selection = Some(Selection::new(sel.anchor.unwrap_or(sel.start), state.cursor));
        }
    }
}

/// `gv`: the last selection again.
#[derive(Clone, Copy, Debug)]
pub struct Reselect;

impl Execute for Reselect {
    fn execute(&mut self, state: &mut EditorState) {
        let Some((mut sel, cursor)) = state.last_visual.clone() else { return };
        let Some(last) = state.lines.len().checked_sub(1) else { return };
        for p in [&mut sel.start, &mut sel.end] {
            p.row = p.row.min(last);
        }
        state.mode = EditorMode::Visual;
        state.selection = Some(sel);
        state.cursor = Index2::new(cursor.row.min(last), cursor.col);
        state.clamp_column();
    }
}
