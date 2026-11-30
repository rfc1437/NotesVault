//! Vim's operators over motions, text objects and lines, and the other changes of normal
//! mode that take a count: `p` `P`, `r`, `~`, `J` `gJ`.
use super::motion::Kind;
use super::visual::selection_region;
use super::{class, clamped, count_of, insert_rows, may_grow, first_non_blank, first_non_blank_or_end, insert_text, is_blank, len, line, Motion, Region, TextObject, Walk};
use crate::actions::{Execute, SwitchMode};
use crate::clipboard::ClipboardTrait;
use crate::{EditorMode, EditorState, Index2, Lines};
use jagged::index::RowIndex;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operator {
    /// `d`
    Delete,
    /// `c`
    Change,
    /// `y`
    Yank,
    /// `>`, `<`: by the host's line shift (`EditorState::set_line_shift`)
    Indent,
    Outdent,
    /// `g~`, `gu`, `gU`
    ToggleCase,
    Lower,
    Upper,
}

/// What an operator takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Motion(Motion),
    Object(TextObject),
    /// the operator doubled (`dd`, `cc`, `yy`, `>>`, `g~~`…): count lines from the cursor's
    Line,
}

/// An operator and what it takes, with the count (`3dw`, `d3w`: three words).
#[derive(Clone, Copy, Debug)]
pub struct Operate {
    pub op: Operator,
    pub target: Target,
    pub count: Option<usize>,
}

impl Operate {
    #[must_use]
    pub fn new(op: Operator, target: Target) -> Self {
        Self { op, target, count: None }
    }

    /// The region the operator acts on, as vim takes it.
    pub(crate) fn region(&self, state: &EditorState) -> Option<Region> {
        let lines = &state.lines;
        if lines.is_empty() {
            return None;
        }
        let cur = clamped(state);
        let n = count_of(self.count);
        match self.target {
            Target::Line => Some(Region::Lines { first: cur.row, last: (cur.row + n - 1).min(lines.len() - 1) }),
            Target::Object(o) => o.region(state, self.count),
            Target::Motion(Motion::WordForward(big)) if self.op == Operator::Change && class(line(lines, cur.row).get(cur.col).copied(), big) != 0 => {
                // `cw` is `ce`: the blanks after the word stay
                let mut w = Walk::new(lines, cur);
                w.end_word(n, big, true);
                region_of(lines, cur, w.pos, Kind::Inclusive)
            }
            Target::Motion(m) => {
                let (to, kind) = m.target(state, self.count, true)?;
                region_of(lines, cur, to, kind)
            }
        }
    }
}

impl Execute for Operate {
    fn set_count(&mut self, count: usize) {
        self.count = Some(count);
    }

    fn is_repeatable(&self) -> bool {
        self.op != Operator::Yank
    }

    fn char_arg(&mut self) -> Option<&mut Option<char>> {
        match &mut self.target {
            Target::Motion(m) => m.char_arg(),
            _ => None,
        }
    }

    fn execute(&mut self, state: &mut EditorState) {
        if let Target::Motion(m) = self.target {
            m.remember(state);
        }
        match self.region(state) {
            Some(r) if !r.is_empty() || self.op == Operator::Change => apply(state, self.op, r, 1),
            // (`s` on an empty line: insert mode all the same)
            None if self.op == Operator::Change && self.target == Target::Motion(Motion::Right) => {
                state.capture();
                state.enter_insert();
            }
            _ => {}
        }
    }
}

fn before(a: Index2, b: Index2) -> bool {
    (a.row, a.col) < (b.row, b.col)
}

/// The region a motion from `cur` to `to` makes, by vim's rules: an exclusive motion that
/// ends in column 0 of a later line ends at the end of the line before (and takes whole
/// lines where it began at or before the first non-blank).
pub(crate) fn region_of(lines: &Lines, cur: Index2, to: Index2, kind: Kind) -> Option<Region> {
    let (a, b) = if before(to, cur) { (to, cur) } else { (cur, to) };
    match kind {
        Kind::Linewise => Some(Region::Lines { first: a.row, last: b.row }),
        Kind::Inclusive => Some(Region::Chars { start: a, end: Index2::new(b.row, (b.col + 1).min(len(lines, b.row))) }),
        Kind::Exclusive if a == b => None,
        Kind::Exclusive if b.col == 0 && b.row > a.row => {
            if a.col <= first_non_blank_or_end(lines, a.row) {
                Some(Region::Lines { first: a.row, last: b.row - 1 })
            } else {
                Some(Region::Chars { start: a, end: Index2::new(b.row - 1, len(lines, b.row - 1)) })
            }
        }
        Kind::Exclusive => Some(Region::Chars { start: a, end: b }),
    }
}

fn one(mut it: impl Iterator<Item = char>, c: char) -> char {
    match (it.next(), it.next()) {
        (Some(a), None) => a,
        _ => c,
    }
}

pub(crate) fn toggle_case(c: char) -> char {
    if c.is_lowercase() {
        one(c.to_uppercase(), c)
    } else if c.is_uppercase() {
        one(c.to_lowercase(), c)
    } else {
        c
    }
}

/// A line shifted once (`more`: indented), by the host's shift or a tab; an empty line stays.
fn shift(state: &EditorState, l: &[char], more: bool) -> Vec<char> {
    if l.is_empty() {
        return Vec::new();
    }
    let s: String = l.iter().collect();
    let out = match &state.line_shift {
        Some(f) => f(&s, more),
        None if more => format!("\t{s}"),
        None => match s.strip_prefix('\t') {
            Some(rest) => rest.to_string(),
            None => s.chars().skip(s.chars().take(4).take_while(|&c| c == ' ').count()).collect(),
        },
    };
    out.chars().collect()
}

/// `op` on `region` (`times`: how often `>`/`<` shift, at most `MAX_SHIFT`: more is not
/// done); one undo step.
pub(crate) fn apply(state: &mut EditorState, op: Operator, region: Region, times: usize) {
    if matches!(op, Operator::Indent | Operator::Outdent) && times > super::MAX_SHIFT {
        return;
    }
    let cur = clamped(state);
    let lines_len = |state: &EditorState| state.lines.len();
    match op {
        Operator::Yank => {
            state.clip.set_text(region.text(&state.lines));
            state.cursor = match region {
                Region::Chars { start, .. } => start,
                Region::Lines { first, .. } if first < cur.row => Index2::new(first, cur.col),
                Region::Lines { .. } => cur,
            };
        }
        Operator::Delete => {
            state.capture();
            state.clip.set_text(region.text(&state.lines));
            region.remove(&mut state.lines);
            state.cursor = match region {
                Region::Chars { start, .. } => Index2::new(start.row, start.col.min(len(&state.lines, start.row).saturating_sub(1))),
                Region::Lines { first, .. } => {
                    let row = first.min(lines_len(state) - 1);
                    Index2::new(row, first_non_blank(&state.lines, row))
                }
            };
        }
        Operator::Change => {
            state.capture();
            state.clip.set_text(region.text(&state.lines));
            match region {
                Region::Chars { start, .. } => {
                    region.remove(&mut state.lines);
                    state.cursor = start;
                }
                Region::Lines { first, last } => {
                    // one line in their place, with the indent of the first (as vim with
                    // 'autoindent')
                    let indent: Vec<char> = line(&state.lines, first).iter().copied().take_while(|&c| is_blank(c)).collect();
                    for _ in first..last.min(lines_len(state) - 1) {
                        state.lines.remove(RowIndex::new(first + 1));
                    }
                    let col = indent.len();
                    if let Some(l) = state.lines.get_mut(RowIndex::new(first)) {
                        *l = indent;
                    }
                    state.cursor = Index2::new(first, col);
                }
            }
            state.enter_insert();
        }
        Operator::Indent | Operator::Outdent => {
            state.capture();
            let (first, last) = region.rows();
            for _ in 0..times.max(1) {
                for row in first..=last.min(lines_len(state) - 1) {
                    let new = shift(state, line(&state.lines, row), op == Operator::Indent);
                    if let Some(l) = state.lines.get_mut(RowIndex::new(row)) {
                        *l = new;
                    }
                }
            }
            state.cursor = Index2::new(first, first_non_blank(&state.lines, first));
        }
        Operator::ToggleCase | Operator::Lower | Operator::Upper => {
            state.capture();
            region.map_chars(&mut state.lines, |c| match op {
                Operator::ToggleCase => toggle_case(c),
                Operator::Lower => one(c.to_lowercase(), c),
                _ => one(c.to_uppercase(), c),
            });
            state.cursor = match region {
                Region::Chars { start, .. } => start,
                Region::Lines { first, last } if (first..=last).contains(&cur.row) => cur,
                Region::Lines { first, .. } => Index2::new(first, 0),
            };
        }
    }
}

/// `p` and `P` with a count: the clipboard after the cursor (before it), whole lines below
/// the cursor's line (above it).
#[derive(Clone, Copy, Debug)]
pub struct Put {
    pub before: bool,
    pub count: Option<usize>,
}

impl Execute for Put {
    fn set_count(&mut self, count: usize) {
        self.count = Some(count);
    }

    fn is_repeatable(&self) -> bool {
        true
    }

    fn execute(&mut self, state: &mut EditorState) {
        let mut text = state.clip.get_text();
        if text.is_empty() {
            return;
        }
        if state.view.single_line {
            text = text.trim_start_matches('\n').replace('\n', " ").replace('\r', "");
        }
        // (a count that would make the text enormous: nothing is done, no undo step taken)
        let n = self.count.unwrap_or(1).max(1);
        if !may_grow(text.chars().count(), n) {
            return;
        }
        state.capture();
        if state.lines.is_empty() {
            state.lines.push(Vec::new());
        }
        let cur = clamped(state);
        // (whole lines by a line break first, unless the clipboard says these are characters)
        let lines = if state.clip.charwise() { None } else { text.strip_prefix('\n') };
        if let Some(body) = lines {
            let rows: Vec<Vec<char>> = body.split('\n').map(|l| l.chars().collect()).collect();
            let at = if self.before { cur.row } else { cur.row + 1 };
            insert_rows(&mut state.lines, at, (0..n).flat_map(|_| rows.iter().cloned()));
            state.cursor = Index2::new(at, first_non_blank(&state.lines, at));
        } else {
            let s = text.repeat(n);
            let at = if self.before || len(&state.lines, cur.row) == 0 { cur } else { Index2::new(cur.row, cur.col + 1) };
            let end = insert_text(&mut state.lines, at, &s);
            state.cursor = if s.contains('\n') { at } else { Index2::new(end.row, end.col.saturating_sub(1)) };
        }
    }
}

/// `r`: the char under the cursor (count chars) replaced by the one typed next; in visual
/// mode every char selected.
#[derive(Clone, Copy, Debug)]
pub struct Replace {
    pub ch: Option<char>,
    pub count: Option<usize>,
}

impl Replace {
    #[must_use]
    pub fn new() -> Self {
        Self { ch: None, count: None }
    }
}

impl Default for Replace {
    fn default() -> Self {
        Self::new()
    }
}

impl Execute for Replace {
    fn set_count(&mut self, count: usize) {
        self.count = Some(count);
    }

    fn is_repeatable(&self) -> bool {
        true
    }

    fn char_arg(&mut self) -> Option<&mut Option<char>> {
        Some(&mut self.ch)
    }

    fn execute(&mut self, state: &mut EditorState) {
        let Some(ch) = self.ch else { return };
        if state.mode == EditorMode::Visual {
            if let Some(region) = selection_region(state, false) {
                state.capture();
                region.map_chars(&mut state.lines, |_| ch);
                SwitchMode(EditorMode::Normal).execute(state);
                state.cursor = match region {
                    Region::Chars { start, .. } => start,
                    Region::Lines { first, .. } => Index2::new(first, 0),
                };
                state.clamp_column();
            }
            return;
        }
        let cur = clamped(state);
        let n = count_of(self.count);
        if cur.col + n > len(&state.lines, cur.row) {
            return;
        }
        state.capture();
        if let Some(l) = state.lines.get_mut(RowIndex::new(cur.row)) {
            for c in &mut l[cur.col..cur.col + n] {
                *c = ch;
            }
        }
        state.cursor = Index2::new(cur.row, cur.col + n - 1);
    }
}

/// `~`: the case of count chars toggled, the cursor after them.
#[derive(Clone, Copy, Debug)]
pub struct ToggleCaseChars(pub usize);

impl Execute for ToggleCaseChars {
    fn set_count(&mut self, count: usize) {
        self.0 = count;
    }

    fn is_repeatable(&self) -> bool {
        true
    }

    fn execute(&mut self, state: &mut EditorState) {
        let cur = clamped(state);
        let l = len(&state.lines, cur.row);
        if l == 0 {
            return;
        }
        let end = (cur.col + count_of(Some(self.0))).min(l);
        state.capture();
        if let Some(row) = state.lines.get_mut(RowIndex::new(cur.row)) {
            for c in &mut row[cur.col..end] {
                *c = toggle_case(*c);
            }
        }
        state.cursor = Index2::new(cur.row, end.min(l - 1));
    }
}

/// `J` (`spaces`) and `gJ`: count lines joined (at least two), in visual mode the lines
/// selected. `J` takes the leading blanks of a joined line away and puts one space between
/// (none after a blank, before a `)` or for an empty line), as vim does.
#[derive(Clone, Copy, Debug)]
pub struct Join {
    pub spaces: bool,
    pub count: Option<usize>,
}

impl Join {
    #[must_use]
    pub fn new(spaces: bool) -> Self {
        Self { spaces, count: None }
    }
}

impl Execute for Join {
    fn set_count(&mut self, count: usize) {
        self.count = Some(count);
    }

    fn is_repeatable(&self) -> bool {
        true
    }

    fn execute(&mut self, state: &mut EditorState) {
        if state.lines.is_empty() {
            return;
        }
        let visual = state.mode == EditorMode::Visual;
        let (row, joins) = match (visual, selection_region(state, true)) {
            (true, Some(Region::Lines { first, last })) => (first, (last - first).max(1)),
            _ => (clamped(state).row, count_of(self.count).max(2) - 1),
        };
        if visual {
            SwitchMode(EditorMode::Normal).execute(state);
        }
        let joins = joins.min(state.lines.len() - 1 - row);
        if joins == 0 {
            return;
        }
        state.capture();
        let mut col = 0;
        for _ in 0..joins {
            let next = state.lines.remove(RowIndex::new(row + 1));
            let Some(l) = state.lines.get_mut(RowIndex::new(row)) else { return };
            let mut next = next.as_slice();
            col = l.len();
            if self.spaces {
                next = &next[next.iter().take_while(|&&c| is_blank(c)).count()..];
                let gap = !next.is_empty() && !l.is_empty() && !l.last().is_some_and(|&c| is_blank(c)) && next[0] != ')';
                if gap {
                    l.push(' ');
                }
            }
            l.extend_from_slice(next);
        }
        state.cursor = Index2::new(row, col.min(len(&state.lines, row).saturating_sub(1)));
    }
}
