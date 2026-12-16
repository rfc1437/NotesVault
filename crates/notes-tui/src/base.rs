//! A base in the terminal: a view of it as the core computes it as text
//! (`notes_core::bases::table::table`: filtered, sorted, grouped, limited, with formulas and
//! summaries), drawn as a table of text. In a base's tab the columns are as wide as their
//! cells up to a cap and scroll sideways (`first`); embedded in a note they are made
//! narrower until all of them fit. Read-only: what is edited in a base is edited in the window.
use crate::read::cols;
use crate::theme::Theme;
use notes_core::bases::expr::Index;
use notes_core::bases::table::{Look, Table};
use notes_core::clock::Seen;
use notes_core::i18n::tr;
use ratatui::buffer::CellWidth;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use std::path::PathBuf;

/// The widest a column is shown in a base's tab.
pub const CAP: usize = 30;

/// A view made: the table as the core computes it, what of its layout holds while its rows
/// move (`Layout`), and what it read of the clock (a view of `today()` is another one
/// tomorrow). Made the same way for a base's tab and for one embedded in a note.
pub struct Made {
    pub table: Table,
    pub layout: Layout,
    pub seen: Seen,
}

/// The view of the base `yaml` asked for (in its tab the view by its place, embedded the
/// one named, else the first), for the note `this` it is embedded in, if any.
pub fn make(
    yaml: &str,
    view: Result<usize, Option<&str>>,
    ix: &Index,
    this: Option<usize>,
    embedded: bool,
) -> Made {
    #[cfg(test)]
    MAKES.with(|n| n.set(n.get() + 1));
    let b = notes_core::bases::Base::parse(yaml);
    let vi = view.unwrap_or_else(|name| {
        name.and_then(|v| b.views.iter().position(|x| x.name == v))
            .unwrap_or(0)
    });
    let (table, seen) =
        notes_core::clock::seen(|| notes_core::bases::table::table(&b, vi, ix, this, embedded));
    let layout = Layout::of(&table);
    Made {
        table,
        layout,
        seen,
    }
}

/// A line under the headings: the label of a group, a row (its group, its place there, its
/// place among all rows), the summaries of a group, the line that says there are no rows.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Body {
    Label(usize),
    Row(usize, usize, usize),
    Sums(usize),
    Empty,
}

/// What of a view's layout its rows and their texts decide, whatever the width and the row
/// selected: the width each column needs, the lines under the headings, the line of each
/// row. Made once for a table: moving in it reads no cell that is not in sight.
pub struct Layout {
    natural: Vec<usize>,
    body: Vec<Body>,
    rows: Vec<usize>,
}

impl Layout {
    fn of(t: &Table) -> Layout {
        let ncols = t.heads.len();
        if ncols == 0 {
            return Layout {
                natural: vec![],
                body: vec![],
                rows: vec![],
            };
        }
        // the width each column needs: its heading, its cells, its summaries
        let mut natural: Vec<usize> = t.heads.iter().map(|h| cols(&shown(h)).max(1)).collect();
        let (mut body, mut rows) = (vec![], vec![]);
        for (pi, p) in t.parts.iter().enumerate() {
            if p.label.is_some() {
                body.push(Body::Label(pi));
            }
            for (ri, r) in p.rows.iter().enumerate() {
                for (w, c) in natural.iter_mut().zip(&r.cells) {
                    *w = (*w).max(cols(&text(c)));
                }
                body.push(Body::Row(pi, ri, rows.len()));
                rows.push(body.len() - 1);
            }
            for (w, s) in natural.iter_mut().zip(&p.summaries) {
                *w = (*w).max(s.as_ref().map_or(0, |s| cols(s)));
            }
            if p.summaries.iter().any(Option::is_some) {
                body.push(Body::Sums(pi));
            }
        }
        if t.total == 0 {
            body.push(Body::Empty);
        }
        Layout {
            natural,
            body,
            rows,
        }
    }

    /// How many rows the view has, and how many lines under its headings (with the labels
    /// of its groups and their summaries).
    pub fn rows(&self) -> usize {
        self.rows.len()
    }
    pub fn lines(&self) -> usize {
        self.body.len()
    }

    /// The line (under the headings) of the row `i`, and the file it is.
    pub fn line(&self, i: usize) -> Option<usize> {
        self.rows.get(i).copied()
    }
    pub fn file<'a>(&self, t: &'a Table, i: usize) -> Option<&'a PathBuf> {
        match self.body.get(*self.rows.get(i)?)? {
            Body::Row(p, r, _) => Some(&t.parts[*p].rows[*r].rel),
            _ => None,
        }
    }

    /// The first line in sight of `body` lines that start at `top`, moved as little as
    /// needed: the row `sel` is in sight, with it the label of its group right above it and
    /// the summaries right below it where there is room for them, and no line is left empty
    /// under a view that got shorter.
    pub fn top_for(&self, top: usize, sel: usize, body: usize) -> usize {
        let top = top.min(self.body.len().saturating_sub(body));
        let Some(&line) = self.rows.get(sel).filter(|_| body > 0) else {
            return top;
        };
        let lo = if line > 0 && matches!(self.body[line - 1], Body::Label(_)) {
            line - 1
        } else {
            line
        };
        let hi = if matches!(self.body.get(line + 1), Some(Body::Sums(_))) {
            line + 1
        } else {
            line
        };
        let (lo, hi) = if hi - lo < body {
            (lo, hi)
        } else if line - lo < body {
            (lo, line)
        } else {
            (line, line)
        };
        if lo < top {
            lo
        } else if hi >= top + body {
            hi + 1 - body
        } else {
            top
        }
    }
}

/// A view at a width: the lines above its rows (the views, what the terminal does not show
/// of its layout, its errors, the headings and the rule under them: they stay in sight
/// while the rows scroll), the columns shown and their widths, and of the columns the first
/// and the last shown (exclusive) and how many there are.
pub struct Frame {
    pub head: Vec<Line<'static>>,
    pub cols: (usize, usize, usize),
    shown: Vec<usize>,
    widths: Vec<usize>,
    width: usize,
}

/// A view embedded, drawn whole: its lines, and the line of each of its rows with the file
/// it is (in the order of the rows).
pub struct Drawn {
    pub lines: Vec<Line<'static>>,
    pub rows: Vec<(usize, PathBuf)>,
}

/// `s` cut to `w` columns, an ellipsis where it was cut.
pub fn cut(s: &str, w: usize) -> String {
    if w == 0 {
        return String::new();
    }
    let mut used = 0;
    // (what is drawn of `s`, glyph by glyph: control characters are not, so their bytes
    // cannot be counted to cut `s` itself)
    let mut kept = String::new();
    for glyph in Span::raw(s).styled_graphemes(Style::default()) {
        used += glyph.symbol.cell_width() as usize;
        if used > w {
            return format!("{kept}…");
        }
        if used < w {
            kept.push_str(glyph.symbol);
        }
    }
    s.to_owned()
}

fn pad(s: String, w: usize) -> String {
    let n = cols(&s);
    s + &" ".repeat(w.saturating_sub(n))
}

/// What a cell shows: a control character is a blank (it would move the cursor).
fn shown(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

// How many views were computed (in a base's tab and embedded): the tests count what a view
// out of sight costs.
#[cfg(test)]
thread_local!(pub static MAKES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) });

// How many cells were made into the text shown: the tests count what a move reads.
#[cfg(test)]
thread_local!(pub static CELLS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) });

/// A cell's text as the terminal shows it.
fn text(c: &notes_core::bases::table::Cell) -> String {
    #[cfg(test)]
    CELLS.with(|n| n.set(n.get() + 1));
    match &c.look {
        Look::Check(b) => (if *b { "[x]" } else { "[ ]" }).to_string(),
        _ => shown(&c.text),
    }
}

/// A cell's text and style as the terminal shows it.
fn cell(c: &notes_core::bases::table::Cell, th: Theme) -> (String, Style) {
    let st = match &c.look {
        Look::Check(_) => th.accent(),
        Look::Name => th.bold(),
        Look::Link => th.link(c.open.is_some()),
        Look::Url => th.url(),
        Look::List(_) | Look::Text => Style::new(),
    };
    (text(c), st)
}

/// Spans cut to `width` columns (the last one with an ellipsis where it was cut).
fn cut_line(spans: Vec<Span<'static>>, width: usize) -> Line<'static> {
    let mut out = vec![];
    let mut left = width;
    for s in spans {
        let w = cols(&s.content);
        if w <= left {
            left -= w;
            out.push(s);
        } else {
            out.push(Span::styled(cut(&s.content, left), s.style));
            break;
        }
    }
    Line::from(out)
}

/// The view `m`, `width` columns wide: its views (the one shown marked), what the terminal
/// does not show of its layout, its errors, then the headings. `fit`: all columns, made
/// narrower until they fit (embedded in a note); else the columns from `first` on, each at
/// most `CAP` wide, as many as fit. No cell is read for it (`Layout`).
pub fn frame(m: &Made, th: Theme, width: usize, first: usize, fit: bool) -> Frame {
    let t = &m.table;
    let width = width.max(4);
    let mut lines: Vec<Line<'static>> = vec![];
    // the views: their names, the one shown marked
    let mut views = vec![];
    for (i, v) in t.views.iter().enumerate() {
        if i > 0 {
            views.push(Span::styled(" · ", th.dim()));
        }
        views.push(if i == t.view {
            Span::styled(format!(" {} ", shown(v)), th.bar().patch(th.bold()))
        } else {
            Span::styled(shown(v), th.dim())
        });
    }
    lines.push(cut_line(views, width));
    let note = match t.kind.as_str() {
        "map" => Some((
            tr("▢ Map view: the map is not shown in the terminal. Its rows:"),
            th.placeholder(),
        )),
        "cards" => Some((tr("Cards view, shown as a table."), th.dim())),
        "list" => Some((tr("List view, shown as a table."), th.dim())),
        "kanban" => Some((tr("Kanban view, shown as a table by its groups."), th.dim())),
        _ => None,
    };
    if let Some((n, st)) = note {
        lines.push(Line::styled(cut(n, width), st));
    }
    for e in t.errors.iter().take(3) {
        lines.push(Line::styled(
            cut(&format!("⚠ {}", shown(e)), width),
            th.error(),
        ));
    }
    let ncols = t.heads.len();
    if ncols == 0 {
        return Frame {
            head: lines,
            cols: (0, 0, 0),
            shown: vec![],
            widths: vec![],
            width,
        };
    }
    let natural = &m.layout.natural;
    let sep = 3; // " │ "
    let (shown_cols, widths): (Vec<usize>, Vec<usize>) = if fit {
        let mut w: Vec<usize> = natural.iter().map(|w| (*w).min(CAP)).collect();
        let avail = width.saturating_sub(sep * (ncols - 1)).max(ncols * 3);
        while w.iter().sum::<usize>() > avail {
            let (i, m) = w
                .iter()
                .enumerate()
                .max_by_key(|(_, w)| **w)
                .map(|(i, w)| (i, *w))
                .unwrap();
            if m <= 3 {
                break;
            }
            w[i] = m - 1;
        }
        ((0..ncols).collect(), w)
    } else {
        let first = first.min(ncols - 1);
        let mut cols = vec![];
        let mut ws = vec![];
        let mut used = 0;
        for (c, w) in natural.iter().enumerate().skip(first) {
            let w = (*w).min(CAP);
            let need = if cols.is_empty() { w } else { used + sep + w };
            if !cols.is_empty() && need > width {
                break;
            }
            // (a first column wider than the view is cut to it)
            let w = w.min(width);
            used = if cols.is_empty() { w } else { used + sep + w };
            cols.push(c);
            ws.push(w);
        }
        (cols, ws)
    };
    let last = shown_cols.last().map_or(0, |c| c + 1);
    let mut f = Frame {
        head: lines,
        cols: (shown_cols.first().copied().unwrap_or(0), last, ncols),
        shown: shown_cols,
        widths,
        width,
    };
    let heads = f.row_line(
        f.shown
            .iter()
            .map(|&c| (shown(&t.heads[c]), th.dim().add_modifier(Modifier::BOLD)))
            .collect(),
        th,
    );
    f.head.push(heads);
    f.head.push(Line::styled(
        f.widths
            .iter()
            .map(|w| "─".repeat(*w))
            .collect::<Vec<_>>()
            .join("─┼─"),
        th.dim(),
    ));
    f
}

impl Frame {
    fn row_line(&self, cells: Vec<(String, Style)>, th: Theme) -> Line<'static> {
        let mut spans = vec![];
        for (k, ((text, st), w)) in cells.into_iter().zip(&self.widths).enumerate() {
            if k > 0 {
                spans.push(Span::styled(" │ ", th.dim()));
            }
            spans.push(Span::styled(pad(cut(&text, *w), *w), st));
        }
        Line::from(spans)
    }

    /// The lines `from..to` under the headings (as far as there are any), the row `sel`
    /// selected: only the cells of these lines are read.
    pub fn lines(
        &self,
        m: &Made,
        th: Theme,
        from: usize,
        to: usize,
        sel: Option<usize>,
    ) -> Vec<Line<'static>> {
        let t = &m.table;
        let body = &m.layout.body;
        let to = to.min(body.len());
        let mut out = vec![];
        for b in body.get(from..to).unwrap_or_default() {
            out.push(match *b {
                Body::Label(p) => {
                    let p = &t.parts[p];
                    let sums: Vec<String> = p.summaries.iter().flatten().cloned().collect();
                    let mut spans = vec![
                        Span::styled(
                            format!("▾ {}", shown(p.label.as_deref().unwrap_or_default())),
                            th.bold(),
                        ),
                        Span::styled(format!("  {}", p.rows.len()), th.dim()),
                    ];
                    if !sums.is_empty() {
                        spans.push(Span::styled(format!("  {}", sums.join("  ")), th.dim()));
                    }
                    cut_line(spans, self.width)
                }
                Body::Row(p, r, i) => {
                    let r = &t.parts[p].rows[r];
                    let line = self.row_line(
                        self.shown.iter().map(|&c| cell(&r.cells[c], th)).collect(),
                        th,
                    );
                    if sel == Some(i) {
                        line.patch_style(th.selected())
                    } else {
                        line
                    }
                }
                Body::Sums(p) => self.row_line(
                    self.shown
                        .iter()
                        .map(|&c| {
                            (
                                t.parts[p]
                                    .summaries
                                    .get(c)
                                    .cloned()
                                    .flatten()
                                    .unwrap_or_default(),
                                th.dim(),
                            )
                        })
                        .collect(),
                    th,
                ),
                Body::Empty => Line::styled(tr("No results"), th.dim()),
            });
        }
        out
    }
}

/// The view `m` embedded in a note, `width` columns wide: all of it, its columns made
/// narrower until they fit. No row is selected in it: the one moved to is marked where the
/// note is drawn (`read::Link::shown`), so a move makes no line of it again.
pub fn embedded(m: &Made, th: Theme, width: usize) -> Drawn {
    let f = frame(m, th, width, 0, true);
    let head = f.head.len();
    let rows = (0..m.layout.rows())
        .filter_map(|i| {
            Some((
                head + m.layout.line(i)?,
                m.layout.file(&m.table, i)?.clone(),
            ))
        })
        .collect();
    let mut lines = f.head.clone();
    lines.extend(f.lines(m, th, 0, m.layout.lines(), None));
    Drawn { lines, rows }
}

#[cfg(test)]
mod cut_tests {
    /// A control character is not drawn, and so not counted where the text is cut.
    #[test]
    fn a_text_with_a_tab_is_cut_at_a_character() {
        assert_eq!(super::cut("a\t日本語日本語", 6), "a日本…");
        assert_eq!(super::cut("abc", 3), "abc");
    }
}
