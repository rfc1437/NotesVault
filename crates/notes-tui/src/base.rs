//! A base in the terminal: a view of it as the core computes it as text
//! (`notes_core::bases::table::table`: filtered, sorted, grouped, limited, with formulas and
//! summaries), drawn as a table of text. In a base's tab the columns are as wide as their
//! cells up to a cap and scroll sideways (`first`); embedded in a note they are made
//! narrower until all of them fit. Read-only: what is edited in a base is edited in the window.
use crate::theme::Theme;
use notes_core::bases::table::{Look, Table};
use notes_core::i18n::tr;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use std::path::PathBuf;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

/// The widest a column is shown in a base's tab.
pub const CAP: usize = 30;

/// A view drawn: its lines, the line of each of its rows with the file it is (in the order
/// of the rows), and of its columns the first and the last shown (exclusive) and how many
/// there are.
pub struct Drawn {
    pub lines: Vec<Line<'static>>,
    /// the lines above the rows (the views, the headings and the rule under them): they stay
    /// in sight while the rows scroll
    pub head: usize,
    pub rows: Vec<(usize, PathBuf)>,
    pub cols: (usize, usize, usize),
}

/// `s` cut to `w` columns, an ellipsis where it was cut.
pub fn cut(s: &str, w: usize) -> String {
    if s.width() <= w {
        return s.to_string();
    }
    let mut out = String::new();
    let mut at = 0;
    for c in s.chars() {
        let n = c.width().unwrap_or(0);
        if at + n + 1 > w {
            break;
        }
        out.push(c);
        at += n;
    }
    if w > 0 {
        out.push('…');
    }
    out
}

fn pad(s: String, w: usize) -> String {
    let n = s.width();
    s + &" ".repeat(w.saturating_sub(n))
}

/// What a cell shows: a control character is a blank (it would move the cursor).
fn shown(s: &str) -> String {
    s.chars().map(|c| if c.is_control() { ' ' } else { c }).collect()
}

/// A cell's text and style as the terminal shows it.
fn cell(c: &notes_core::bases::table::Cell, th: Theme) -> (String, Style) {
    match &c.look {
        Look::Check(b) => ((if *b { "[x]" } else { "[ ]" }).to_string(), th.accent()),
        Look::Name => (shown(&c.text), th.bold()),
        Look::Link => (shown(&c.text), th.link(c.open.is_some())),
        Look::Url => (shown(&c.text), th.url()),
        Look::List(_) | Look::Text => (shown(&c.text), Style::new()),
    }
}

/// Spans cut to `width` columns (the last one with an ellipsis where it was cut).
fn cut_line(spans: Vec<Span<'static>>, width: usize) -> Line<'static> {
    let mut out = vec![];
    let mut left = width;
    for s in spans {
        let w = s.content.width();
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

/// The view `t`, `width` columns wide: its views (the one shown marked), what the terminal
/// does not show of its layout, its errors, then the table (the row `sel` selected). `fit`:
/// all columns, made narrower until they fit (embedded in a note); else the columns from
/// `first` on, each at most `CAP` wide, as many as fit.
pub fn draw(t: &Table, th: Theme, width: usize, first: usize, fit: bool, sel: Option<usize>) -> Drawn {
    let width = width.max(4);
    let mut lines: Vec<Line<'static>> = vec![];
    // the views: their names, the one shown marked
    let mut views = vec![];
    for (i, v) in t.views.iter().enumerate() {
        if i > 0 {
            views.push(Span::styled(" · ", th.dim()));
        }
        views.push(if i == t.view { Span::styled(format!(" {} ", shown(v)), th.bar().patch(th.bold())) } else { Span::styled(shown(v), th.dim()) });
    }
    lines.push(cut_line(views, width));
    let note = match t.kind.as_str() {
        "map" => Some((tr("▢ Map view: the map is not shown in the terminal. Its rows:"), th.placeholder())),
        "cards" => Some((tr("Cards view, shown as a table."), th.dim())),
        "list" => Some((tr("List view, shown as a table."), th.dim())),
        "kanban" => Some((tr("Kanban view, shown as a table by its groups."), th.dim())),
        _ => None,
    };
    if let Some((n, st)) = note {
        lines.push(Line::styled(cut(n, width), st));
    }
    for e in t.errors.iter().take(3) {
        lines.push(Line::styled(cut(&format!("⚠ {}", shown(e)), width), th.error()));
    }
    let ncols = t.heads.len();
    if ncols == 0 {
        let head = lines.len();
        return Drawn { lines, head, rows: vec![], cols: (0, 0, 0) };
    }
    // the width each column needs: its heading, its cells, its summaries
    let texts = |c: usize| {
        let cells = t.parts.iter().flat_map(|p| p.rows.iter().map(move |r| cell(&r.cells[c], th).0.width()));
        let sums = t.parts.iter().filter_map(move |p| p.summaries.get(c).cloned().flatten()).map(|s| s.width());
        cells.chain(sums).chain([shown(&t.heads[c]).width()]).max().unwrap_or(0).max(1)
    };
    let sep = 3; // " │ "
    let (shown_cols, widths): (Vec<usize>, Vec<usize>) = if fit {
        let mut w: Vec<usize> = (0..ncols).map(|c| texts(c).min(CAP)).collect();
        let avail = width.saturating_sub(sep * (ncols - 1)).max(ncols * 3);
        while w.iter().sum::<usize>() > avail {
            let (i, m) = w.iter().enumerate().max_by_key(|(_, w)| **w).map(|(i, w)| (i, *w)).unwrap();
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
        for c in first..ncols {
            let w = texts(c).min(CAP);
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
    let row_line = |cells: Vec<(String, Style)>| -> Line<'static> {
        let mut spans = vec![];
        for (k, ((text, st), w)) in cells.into_iter().zip(&widths).enumerate() {
            if k > 0 {
                spans.push(Span::styled(" │ ", th.dim()));
            }
            spans.push(Span::styled(pad(cut(&text, *w), *w), st));
        }
        Line::from(spans)
    };
    lines.push(row_line(shown_cols.iter().map(|&c| (shown(&t.heads[c]), th.dim().add_modifier(Modifier::BOLD))).collect()));
    lines.push(Line::styled(widths.iter().map(|w| "─".repeat(*w)).collect::<Vec<_>>().join("─┼─"), th.dim()));
    let head = lines.len();
    let mut rows = vec![];
    for p in &t.parts {
        if let Some(label) = &p.label {
            let sums: Vec<String> = p.summaries.iter().flatten().cloned().collect();
            let mut spans = vec![Span::styled(format!("▾ {}", shown(label)), th.bold()), Span::styled(format!("  {}", p.rows.len()), th.dim())];
            if !sums.is_empty() {
                spans.push(Span::styled(format!("  {}", sums.join("  ")), th.dim()));
            }
            lines.push(cut_line(spans, width));
        }
        for r in &p.rows {
            let line = row_line(shown_cols.iter().map(|&c| cell(&r.cells[c], th)).collect());
            let selected = sel == Some(rows.len());
            rows.push((lines.len(), r.rel.clone()));
            lines.push(if selected { line.patch_style(th.selected()) } else { line });
        }
        if p.summaries.iter().any(Option::is_some) {
            lines.push(row_line(shown_cols.iter().map(|&c| (p.summaries.get(c).cloned().flatten().unwrap_or_default(), th.dim())).collect()));
        }
    }
    if t.total == 0 {
        lines.push(Line::styled(tr("No results"), th.dim()));
    }
    let last = shown_cols.last().map_or(0, |c| c + 1);
    Drawn { lines, head, rows, cols: (shown_cols.first().copied().unwrap_or(0), last, ncols) }
}
