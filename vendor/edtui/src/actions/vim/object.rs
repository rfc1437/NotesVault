//! Vim's text objects: `iw` `aw` `iW` `aW`, `i(` `a(` (and `[`, `{`, `<`; `b` and `B`),
//! `i"` `a"` (and `'`, `` ` ``), `ip` `ap`.
use super::{class, clamped, is_blank, len, line, Region};
use crate::{EditorState, Index2, Lines};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextObject {
    /// a word (or a WORD: `big`); `around` takes the blanks after it (or before)
    Word { big: bool, around: bool },
    /// what is between the brackets around the cursor (nested ones skipped; over lines);
    /// `around` takes the brackets too
    Pair { open: char, close: char, around: bool },
    /// what is between the quotes around the cursor on its line
    Quote { quote: char, around: bool },
    /// the lines of the paragraph (or the blank lines) the cursor is in; `around` takes the
    /// blank lines after it
    Paragraph { around: bool },
}

impl TextObject {
    pub(crate) fn region(self, state: &EditorState, count: Option<usize>) -> Option<Region> {
        if state.lines.is_empty() {
            return None;
        }
        let n = count.unwrap_or(1).max(1);
        let cur = clamped(state);
        match self {
            TextObject::Word { big, around } => word(&state.lines, cur, big, around, n),
            TextObject::Pair { open, close, around } => pair(&state.lines, cur, open, close, around, n),
            TextObject::Quote { quote, around } => quoted(&state.lines, cur, quote, around),
            TextObject::Paragraph { around } => Some(paragraph(&state.lines, cur.row, around, n)),
        }
    }
}

fn word(lines: &Lines, cur: Index2, big: bool, around: bool, n: usize) -> Option<Region> {
    let l = line(lines, cur.row);
    if l.is_empty() {
        return None;
    }
    let cls = |i: usize| class(l.get(i).copied(), big);
    let run_end = |mut i: usize| {
        let k = cls(i);
        while i < l.len() && cls(i) == k {
            i += 1;
        }
        i
    };
    let skip_blanks = |mut i: usize| {
        while i < l.len() && is_blank(l[i]) {
            i += 1;
        }
        i
    };
    let mut start = cur.col;
    while start > 0 && cls(start - 1) == cls(cur.col) {
        start -= 1;
    }
    let mut end = run_end(cur.col);
    if !around {
        // (each word and each run of blanks counts one)
        for _ in 1..n {
            if end >= l.len() {
                break;
            }
            end = run_end(end);
        }
    } else if cls(cur.col) == 0 {
        // on blanks: they and the word after
        for k in 0..n {
            if k > 0 {
                end = skip_blanks(end);
            }
            if end < l.len() {
                end = run_end(end);
            }
        }
    } else {
        let mut trailing = false;
        for k in 0..n {
            if k > 0 && end < l.len() {
                end = run_end(end);
            }
            let before = end;
            end = skip_blanks(end);
            trailing = end > before;
        }
        if !trailing {
            // (no blanks after the word: those before it)
            while start > 0 && is_blank(l[start - 1]) {
                start -= 1;
            }
        }
    }
    Some(Region::Chars { start: Index2::new(cur.row, start), end: Index2::new(cur.row, end) })
}

/// The position after `p` in the text (over line ends), none at its end.
fn next(lines: &Lines, p: Index2) -> Option<Index2> {
    if p.col + 1 < len(lines, p.row) {
        return Some(Index2::new(p.row, p.col + 1));
    }
    (p.row + 1..lines.len()).find(|&r| len(lines, r) > 0).map(|r| Index2::new(r, 0))
}

fn prev(lines: &Lines, p: Index2) -> Option<Index2> {
    if p.col > 0 {
        return Some(Index2::new(p.row, p.col - 1));
    }
    (0..p.row).rev().find(|&r| len(lines, r) > 0).map(|r| Index2::new(r, len(lines, r) - 1))
}

fn at(lines: &Lines, p: Index2) -> Option<char> {
    line(lines, p.row).get(p.col).copied()
}

/// The open bracket before `p` that is not closed before it (`p` itself where it is one).
fn enclosing_open(lines: &Lines, p: Index2, open: char, close: char, here: bool) -> Option<Index2> {
    if here && at(lines, p) == Some(open) {
        return Some(p);
    }
    // (a close bracket at `p` is the one of the pair looked for: not counted)
    let mut depth = 0;
    let mut q = prev(lines, p);
    while let Some(c) = q {
        match at(lines, c) {
            Some(ch) if ch == close => depth += 1,
            Some(ch) if ch == open && depth == 0 => return Some(c),
            Some(ch) if ch == open => depth -= 1,
            _ => {}
        }
        q = prev(lines, c);
    }
    None
}

fn matching_close(lines: &Lines, o: Index2, open: char, close: char) -> Option<Index2> {
    let mut depth = 0;
    let mut q = next(lines, o);
    while let Some(c) = q {
        match at(lines, c) {
            Some(ch) if ch == open => depth += 1,
            Some(ch) if ch == close && depth == 0 => return Some(c),
            Some(ch) if ch == close => depth -= 1,
            _ => {}
        }
        q = next(lines, c);
    }
    None
}

fn pair(lines: &Lines, cur: Index2, open: char, close: char, around: bool, n: usize) -> Option<Region> {
    let mut o = enclosing_open(lines, cur, open, close, true)?;
    for _ in 1..n {
        o = enclosing_open(lines, o, open, close, false)?;
    }
    let c = matching_close(lines, o, open, close)?;
    if around {
        return Some(Region::Chars { start: o, end: Index2::new(c.row, c.col + 1) });
    }
    // `{` ending its line and `}` alone on its: the lines between, whole
    let close_alone = line(lines, c.row)[..c.col].iter().all(|&ch| is_blank(ch));
    if o.col + 1 == len(lines, o.row) && close_alone && c.row > o.row + 1 {
        return Some(Region::Lines { first: o.row + 1, last: c.row - 1 });
    }
    let start = if o.col + 1 == len(lines, o.row) && c.row > o.row { Index2::new(o.row + 1, 0) } else { Index2::new(o.row, o.col + 1) };
    let end = if close_alone && c.row > start.row { Index2::new(c.row, 0) } else { c };
    Some(Region::Chars { start, end: if end < start { start } else { end } })
}

fn quoted(lines: &Lines, cur: Index2, q: char, around: bool) -> Option<Region> {
    let l = line(lines, cur.row);
    let quotes: Vec<usize> = (0..l.len()).filter(|&i| l[i] == q && (i == 0 || l[i - 1] != '\\')).collect();
    let (open, close) = if let Some(k) = quotes.iter().position(|&i| i == cur.col) {
        // on a quote: the pair it opens or closes, as counted from the line's start
        if k % 2 == 0 { (quotes[k], *quotes.get(k + 1)?) } else { (quotes[k - 1], quotes[k]) }
    } else {
        match (quotes.iter().rev().find(|&&i| i < cur.col), quotes.iter().find(|&&i| i > cur.col)) {
            (Some(&a), Some(&b)) => (a, b),
            (None, Some(_)) => {
                let mut after = quotes.iter().filter(|&&i| i > cur.col);
                (*after.next()?, *after.next()?)
            }
            _ => return None,
        }
    };
    if !around {
        return Some(Region::Chars { start: Index2::new(cur.row, open + 1), end: Index2::new(cur.row, close) });
    }
    let (mut start, mut end) = (open, close + 1);
    let after = end;
    while end < l.len() && is_blank(l[end]) {
        end += 1;
    }
    if end == after {
        while start > 0 && is_blank(l[start - 1]) {
            start -= 1;
        }
    }
    Some(Region::Chars { start: Index2::new(cur.row, start), end: Index2::new(cur.row, end) })
}

fn paragraph(lines: &Lines, row: usize, around: bool, n: usize) -> Region {
    let blank = |r: usize| line(lines, r).iter().all(|&c| is_blank(c));
    let last_row = lines.len() - 1;
    let run_end = |mut r: usize| {
        let k = blank(r);
        while r < last_row && blank(r + 1) == k {
            r += 1;
        }
        r
    };
    let mut first = row;
    while first > 0 && blank(first - 1) == blank(row) {
        first -= 1;
    }
    let mut last = run_end(row);
    let runs = if around { 2 * n } else { n };
    for _ in 1..runs {
        if last == last_row {
            break;
        }
        last = run_end(last + 1);
    }
    if around && !blank(row) && blank(last) == blank(row) {
        // (no blank lines after the paragraph: those before it)
        while first > 0 && blank(first - 1) {
            first -= 1;
        }
    }
    Region::Lines { first, last }
}
