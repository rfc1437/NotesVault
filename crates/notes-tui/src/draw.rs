//! The screen, drawn anew from the state of the app each time (ratatui is immediate-mode
//! like the window): the tab strip, the header with back/forward and where the note is, the
//! file tree, the search or the bookmarks on the left, the note in the middle, backlinks,
//! outgoing links, tags and outline on the right, the status bar, and over it all a picker,
//! a prompt, a question, the help or the question about a conflict. The same parts as in the
//! window, in the same places; on a narrow terminal the sidebars give way to the note.
use crate::app::{App, Focus, LeftView, Look, Overlay, Question, RIGHT_VIEWS, RightView, SideRow};
use crate::keys;
use crate::pick::{self, Field};
use crate::read::cols;
use crate::views::Now;
use edtui::{EditorTheme, EditorView, Highlight, Index2};
use notes_core::i18n::tr;
use notes_core::md::Mark;
use notes_core::md::{is_image, is_media};
use notes_core::paths::{rel_str, thousands, vault_name};
use notes_core::workspace::{Tab, tab_title};
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::{
    Block, Borders, Clear, Paragraph, Scrollbar, ScrollbarOrientation, ScrollbarState,
};
use unicode_width::UnicodeWidthStr;

/// Below this the terminal is too small to show anything sensible.
pub const MIN_W: u16 = 30;
pub const MIN_H: u16 = 6;
/// From this width on both sidebars fit beside the note; below `NARROW` only the panel
/// with the focus is shown.
pub const WIDE: u16 = 100;
pub const NARROW: u16 = 60;
/// The rows the notice over a note that could not be read takes.
pub const NOTICE: usize = 2;

/// Where each part of the screen is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Areas {
    pub tabs: Rect,
    pub header: Rect,
    pub left: Option<Rect>,
    /// where the note is; on a narrow terminal while a sidebar has the focus it is not shown
    /// (`main_hidden`) and this is where it would be
    pub main: Rect,
    pub main_hidden: bool,
    pub right: Option<Rect>,
    pub status: Rect,
}

/// The parts of the screen `area` for the state of `app`; none where it is too small.
pub fn layout(area: Rect, app: &App) -> Option<Areas> {
    if area.width < MIN_W || area.height < MIN_H {
        return None;
    }
    let [tabs, header, body, status] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Min(1),
        Constraint::Length(1),
    ])
    .areas(area);
    let (mut left, mut right) = (app.left, app.right);
    if body.width < NARROW {
        // one panel: the one with the focus
        let only = |r: Rect| Some(r);
        return Some(match app.focus {
            Focus::Tree if left => Areas {
                tabs,
                header,
                left: only(body),
                main: body,
                main_hidden: true,
                right: None,
                status,
            },
            Focus::Right if right => Areas {
                tabs,
                header,
                left: None,
                main: body,
                main_hidden: true,
                right: only(body),
                status,
            },
            _ => Areas {
                tabs,
                header,
                left: None,
                main: body,
                main_hidden: false,
                right: None,
                status,
            },
        });
    }
    if body.width < WIDE && left && right {
        // one sidebar beside the note: the one with the focus, else the left one
        if app.focus == Focus::Right {
            left = false;
        } else {
            right = false;
        }
    }
    let side = (body.width / 4).clamp(22, 40);
    let [l, main, r] = Layout::horizontal([
        Constraint::Length(if left { side } else { 0 }),
        Constraint::Min(1),
        Constraint::Length(if right { side } else { 0 }),
    ])
    .areas(body);
    Some(Areas {
        tabs,
        header,
        left: left.then_some(l),
        main,
        main_hidden: false,
        right: right.then_some(r),
        status,
    })
}

/// Where the text of the note goes in its area: a column of margin on either side.
pub fn content(main: Rect) -> Rect {
    if main.width > 4 {
        Rect {
            x: main.x + 1,
            width: main.width - 2,
            ..main
        }
    } else {
        main
    }
}

/// Where the text of a note or canvas goes: `content`, and no wider than a readable line
/// where the settings ask for that (the window's "Readable line length"), in the middle.
pub fn column(app: &App, main: Rect) -> Rect {
    let r = content(main);
    let note = matches!(
        app.core.ws.tab(),
        Tab::Note(_) | Tab::Canvas(_) | Tab::Output(_) | Tab::Agent | Tab::Trash
    ) && app.recovery.is_none();
    let w = crate::views::READABLE as u16;
    if note && app.core.stored.readable && r.width > w {
        Rect {
            x: r.x + (r.width - w) / 2,
            width: w,
            ..r
        }
    } else {
        r
    }
}

/// Where the list of a sidebar goes: below its title, beside its border (on the right of the
/// left one, on the left of the right one).
pub fn list_area(panel: Rect, left: bool) -> Rect {
    let x = if left { panel.x + 1 } else { panel.x + 2 };
    Rect {
        x,
        y: panel.y + 1,
        width: panel.width.saturating_sub(3),
        height: panel.height.saturating_sub(1),
    }
}

pub fn draw(f: &mut Frame, app: &App) {
    let area = f.area();
    let Some(a) = layout(area, app) else {
        // (a quit held back is said, as far as there is room)
        let mut msg = format!("{} ({MIN_W}×{MIN_H})", tr("Terminal too small"));
        if app.quit_ask.is_some() {
            msg = format!("{msg}. {}", tr("Not quit: not all could be saved"));
        }
        f.render_widget(
            Paragraph::new(msg).wrap(ratatui::widgets::Wrap { trim: true }),
            area,
        );
        return;
    };
    tab_strip(f, app, a.tabs);
    header(f, app, a.header);
    if let Some(l) = a.left {
        left(f, app, l);
    }
    if !a.main_hidden {
        main(f, app, a.main);
    }
    if let Some(r) = a.right {
        right(f, app, r);
    }
    status(f, app, a.status);
    match &app.overlay {
        Some(Overlay::Help { scroll }) => help(f, app, area, *scroll),
        Some(Overlay::Picker(p)) => picker(f, app, area, p),
        Some(Overlay::Prompt(p)) => prompt(f, app, area, p),
        Some(Overlay::Confirm(rel)) => confirm(f, app, area, rel),
        Some(Overlay::Ask(q)) => question(f, app, area, q),
        None => {}
    }
    if let Some(rel) = app.core.vault.conflicts().first() {
        conflict(f, app, area, rel);
    }
    if app.quit_ask.is_some() {
        quit_ask(f, app, area);
    }
}

/// What the tab at `i` says: its title, marked while an edit of it waits to be saved.
fn tab_text(app: &App, i: usize) -> String {
    let t = &app.core.ws.tabs[i].tab;
    let unsaved = t
        .file()
        .is_some_and(|p| app.core.vault.dirty().contains_key(p));
    // (the output of a script that still runs says so, whatever tab is shown)
    let runs = matches!(t, Tab::Output(rel) if notes_script::run_of(&app.core, rel).is_some_and(|r| r.active()));
    format!(
        " {}{} ",
        tab_title(t),
        if unsaved {
            " ●"
        } else if runs {
            " …"
        } else {
            ""
        }
    )
}

/// Where each tab stands in the whole strip (start and end column), a column between two
/// for the line that parts them. Many tabs are wider than any terminal, and than a `u16`.
fn tab_cols(app: &App) -> Vec<(usize, usize)> {
    let mut x = 0;
    (0..app.core.ws.tabs.len())
        .map(|i| {
            let start = x + usize::from(i > 0);
            x = start + tab_text(app, i).width();
            (start, x)
        })
        .collect()
}

/// How far the tab strip is scrolled for the active tab to be in sight.
fn tab_shift(at: &[(usize, usize)], active: usize, width: u16) -> usize {
    at.get(active)
        .map_or(0, |(_, end)| end.saturating_sub(width as usize))
}

/// The tab at column `x` of the tab strip `area`.
pub fn tab_at(app: &App, area: Rect, x: u16) -> Option<usize> {
    let at = tab_cols(app);
    let x = (x - area.x) as usize + tab_shift(&at, app.core.ws.active, area.width);
    let i = at.partition_point(|(_, end)| *end <= x);
    at.get(i).filter(|(start, _)| *start <= x).map(|_| i)
}

/// The part of `text` in its columns `from..to`: half of a wide character is a blank.
fn tab_cut(text: &str, from: usize, to: usize) -> String {
    let (mut out, mut x) = (String::new(), 0);
    for glyph in Span::raw(text).styled_graphemes(Style::default()) {
        let w = glyph.symbol.width();
        if x >= from && x + w <= to {
            out.push_str(glyph.symbol);
        } else if x < to && x + w > from {
            out.extend(std::iter::repeat_n(' ', (x + w).min(to) - x.max(from)));
        }
        x += w;
    }
    out
}

/// Only the tabs in sight are drawn, cut to the strip.
fn tab_strip(f: &mut Frame, app: &App, r: Rect) {
    let th = app.theme;
    let active = app.core.ws.active;
    let at = tab_cols(app);
    let from = tab_shift(&at, active, r.width);
    let to = from + r.width as usize;
    let mut spans = vec![];
    let first = at.partition_point(|(_, end)| *end <= from);
    for (i, &(start, end)) in at.iter().enumerate().skip(first) {
        if start > to {
            break;
        }
        if i > 0 && start > from {
            spans.push(Span::styled("│", th.dim()));
        }
        let st = if i == active {
            th.bar().patch(th.bold())
        } else {
            Style::new()
        };
        spans.push(Span::styled(
            tab_cut(
                &tab_text(app, i),
                from.saturating_sub(start),
                to.min(end).saturating_sub(start),
            ),
            st,
        ));
    }
    f.render_widget(Paragraph::new(Line::from(spans)), r);
}

/// Back and forward (dim where there is nothing to go to), and where the file shown is: its
/// folders, then its name.
fn header(f: &mut Frame, app: &App, r: Rect) {
    let th = app.theme;
    let ws = &app.core.ws;
    let on = |yes: bool| if yes { Style::new() } else { th.dim() };
    let mut spans = vec![
        Span::raw(" "),
        Span::styled("‹", on(ws.hist_pos > 0)),
        Span::raw(" "),
        Span::styled("›", on(ws.hist_pos + 1 < ws.hist.len())),
        Span::raw("  "),
    ];
    let tab = ws.tab();
    match tab.file() {
        Some(cur) => {
            for c in cur.parent().into_iter().flat_map(|p| p.components()) {
                spans.push(Span::styled(
                    c.as_os_str().to_string_lossy().into_owned(),
                    th.dim(),
                ));
                spans.push(Span::styled(" / ", th.dim()));
            }
            spans.push(Span::styled(
                cur.file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned(),
                th.bold(),
            ));
            if app.core.bookmarked(cur) {
                spans.push(Span::styled(" ★", th.accent()));
            }
        }
        None => spans.push(Span::styled(tab_title(&tab), th.bold())),
    }
    f.render_widget(Paragraph::new(Line::from(spans)), r);
}

/// The title of a panel: shown as selected while it has the focus.
fn panel_title(app: &App, title: &str, focused: bool) -> Span<'static> {
    Span::styled(
        format!(" {title} "),
        if focused {
            app.theme.bar().patch(app.theme.bold())
        } else {
            app.theme.bold()
        },
    )
}

/// One row of a list, its style over the whole width.
pub(crate) fn row(f: &mut Frame, area: Rect, k: usize, line: Line<'static>) {
    let r = Rect {
        y: area.y + k as u16,
        height: 1,
        ..area
    };
    f.render_widget(line, r);
}

/// The titles of the views of a sidebar, the one shown selected: all by their names where
/// they fit, else the others by their signs, and the name of the one shown cut where even
/// that is too wide (every view keeps its sign in sight).
fn views_line(app: &App, views: &[(&str, &str, bool)], focused: bool, width: u16) -> Line<'static> {
    let th = app.theme;
    let full = views
        .iter()
        .map(|(n, _, _)| tr(n).width() + 3)
        .sum::<usize>()
        <= width as usize;
    // (beside the signs of the others, and the sign and the blanks of its own)
    let room = (width as usize).saturating_sub(views.len().saturating_sub(1) * 2 + 4);
    let mut spans = vec![];
    for (i, (name, sign, on)) in views.iter().enumerate() {
        if full && i > 0 {
            spans.push(Span::styled("·", th.dim()));
        }
        spans.push(match (full, *on) {
            (true, true) => panel_title(app, tr(name), focused),
            (true, false) => Span::styled(format!(" {} ", tr(name)), th.dim()),
            (false, true) => panel_title(app, &format!("{sign} {}", cut(tr(name), room)), focused),
            (false, false) => Span::styled(format!(" {sign}"), th.dim()),
        });
    }
    Line::from(spans)
}

/// The left sidebar: its views (Files, Search, Bookmarks), the one shown below.
fn left(f: &mut Frame, app: &App, r: Rect) {
    let th = app.theme;
    f.render_widget(
        Block::new().borders(Borders::RIGHT).border_style(th.dim()),
        r,
    );
    let focused = app.focus == Focus::Tree;
    let w = r.width.saturating_sub(1);
    let v = app.left_view;
    let views = [
        ("Files", "▤", v == LeftView::Files),
        ("Search", "/", v == LeftView::Search),
        ("Bookmarks", "★", v == LeftView::Bookmarks),
    ];
    f.render_widget(
        views_line(app, &views, focused, w),
        Rect {
            height: 1,
            width: w,
            ..r
        },
    );
    let list = list_area(r, true);
    match v {
        LeftView::Files => tree(f, app, list, focused),
        LeftView::Bookmarks => side_list(f, app, list, app.mark_rows(), app.mark_sel, focused),
        LeftView::Search => {
            // the line typed into, then the results
            let typing = focused && app.search_typing && app.overlay.is_none();
            let line = Rect {
                height: 1.min(list.height),
                ..list
            };
            let lead = Span::styled("/ ", th.accent());
            if app.search.text.is_empty() && !typing {
                f.render_widget(
                    Line::from(vec![lead, Span::styled(tr("Search…"), th.dim())]),
                    line,
                );
            } else {
                field(f, app, line, lead, &app.search, typing);
            }
            let rows = app.search_rows();
            let sel = app.search_sel_in(&rows);
            side_list(
                f,
                app,
                inset(list, 1),
                rows,
                sel,
                focused && !app.search_typing,
            );
        }
    }
}

/// A line typed into, after `lead`: cut at its start where it is longer than its place, the
/// whole text marked where it is selected, the terminal's cursor in it where it has the keys.
fn field(f: &mut Frame, app: &App, r: Rect, lead: Span<'static>, fd: &Field, keys: bool) {
    let room = (r.width as usize).saturating_sub(lead.content.width() + 1);
    let before: String = fd.text.chars().take(fd.at).collect();
    // (the start gives way for the cursor)
    let skip = before.width().saturating_sub(room);
    let mut shown = String::new();
    let mut gone = 0;
    for c in fd.text.chars() {
        let cw = unicode_width::UnicodeWidthChar::width(c).unwrap_or(0);
        if gone < skip {
            gone += cw;
            continue;
        }
        shown.push(c);
    }
    let cursor_x = r.x + lead.content.width() as u16 + before.width().saturating_sub(gone) as u16;
    let st = if fd.all {
        app.theme.mark()
    } else {
        Style::new()
    };
    f.render_widget(
        Line::from(vec![lead, Span::styled(cut(&shown, room), st)]),
        r,
    );
    if keys {
        f.set_cursor_position((cursor_x.min(r.right().saturating_sub(1)), r.y));
    }
}

/// A list of a sidebar (`SideRow`s): the entry `sel` selected (of those that lead
/// somewhere) and kept in sight; what stands at the right end of a row where there is room.
fn side_list(f: &mut Frame, app: &App, list: Rect, rows: Vec<SideRow>, sel: usize, focused: bool) {
    let th = app.theme;
    let (lines, top) = side_lines(app, rows, sel, list);
    for (k, (line, entry)) in lines
        .into_iter()
        .enumerate()
        .skip(top)
        .take(list.height as usize)
    {
        let line = if entry == Some(sel) {
            line.style(if focused {
                th.selected()
            } else {
                th.selected_idle()
            })
        } else {
            line
        };
        row(f, list, k - top, line);
    }
}

/// The lines of a sidebar list as `side_list` shows them in `list`, each with the entry it
/// is (of those that lead somewhere), and the first one in sight.
fn side_lines(
    app: &App,
    rows: Vec<SideRow>,
    sel: usize,
    list: Rect,
) -> (Vec<(Line<'static>, Option<usize>)>, usize) {
    let th = app.theme;
    let h = list.height as usize;
    let w = list.width as usize;
    let q = app.search.text.to_lowercase();
    let mut k = 0;
    let mut at = 0;
    let mut lines: Vec<(Line<'static>, Option<usize>)> = vec![];
    for r in rows {
        let entry = r.go.is_some().then(|| {
            k += 1;
            k - 1
        });
        if entry == Some(sel) {
            at = lines.len();
        }
        if r.look == Look::Note && r.text.width() > w {
            // what a note says is wrapped, not cut
            for l in wrap_words(&r.text, w) {
                lines.push((Line::styled(l, th.dim()), None));
            }
            continue;
        }
        let extra = if r.extra.is_empty() || r.text.width() + r.extra.width() + 2 > w {
            String::new()
        } else {
            r.extra
        };
        // (without colours a changed file is marked with a letter after its name, as in the tree)
        let letter = if let Look::Changed(mark) = r.look {
            th.git_mark_letter(mark)
        } else {
            None
        };
        let room = w.saturating_sub(
            if extra.is_empty() {
                0
            } else {
                extra.width() + 2
            } + if letter.is_some() { 2 } else { 0 },
        );
        let text = if r.look == Look::Hit {
            cut(&near(&r.text, &q, room), room)
        } else {
            cut(&r.text, room)
        };
        let mut spans = match r.look {
            Look::Head => vec![Span::styled(text, th.bold())],
            Look::Note | Look::Sub => vec![Span::styled(text, th.dim())],
            Look::Item => vec![Span::styled(text, th.accent())],
            Look::Changed(mark) => vec![Span::styled(text, th.git_mark(mark))],
            Look::Plain => vec![Span::raw(text)],
            Look::Missing => vec![Span::styled(
                text,
                th.dim().add_modifier(ratatui::style::Modifier::ITALIC),
            )],
            Look::Hit => marked(&text, &q, th.dim(), th.mark()),
        };
        if let Some(letter) = letter {
            spans.push(Span::styled(format!(" {letter}"), th.dim()));
        }
        if !extra.is_empty() {
            let pad = w.saturating_sub(
                spans.iter().map(|s| s.content.width()).sum::<usize>() + extra.width(),
            );
            spans.push(Span::raw(" ".repeat(pad)));
            spans.push(Span::styled(extra, th.dim()));
        }
        lines.push((Line::from(spans), entry));
    }
    let top = (at + 2)
        .saturating_sub(h)
        .min(lines.len().saturating_sub(h));
    (lines, top)
}

/// The entry of a sidebar list shown in `list` at the row `y` of the screen (a click).
pub fn side_pick(rows: Vec<SideRow>, list: Rect, sel: usize, y: u16) -> Option<usize> {
    if !(list.y..list.bottom()).contains(&y) {
        return None;
    }
    // (the layout does not hang on the colours: any app's theme makes the same lines)
    let (lines, top) = side_lines_plain(rows, sel, list);
    lines.get(top + (y - list.y) as usize).copied().flatten()
}

/// `side_lines` without the styles: which entry each line is, and the first in sight.
fn side_lines_plain(rows: Vec<SideRow>, sel: usize, list: Rect) -> (Vec<Option<usize>>, usize) {
    let (h, w) = (list.height as usize, list.width as usize);
    let (mut k, mut at, mut out) = (0, 0, vec![]);
    for r in rows {
        let entry = r.go.is_some().then(|| {
            k += 1;
            k - 1
        });
        if entry == Some(sel) {
            at = out.len();
        }
        if r.look == Look::Note && r.text.width() > w {
            out.extend(wrap_words(&r.text, w).into_iter().map(|_| None));
            continue;
        }
        out.push(entry);
    }
    let top = (at + 2).saturating_sub(h).min(out.len().saturating_sub(h));
    (out, top)
}

/// A line found by the search, begun later where what was found would stand past `w`
/// columns: a few words before it stay, an ellipsis for what is left out.
fn near(text: &str, q: &str, w: usize) -> String {
    let low = text.to_lowercase();
    let Some(i) = low
        .find(q)
        .filter(|&i| low.len() == text.len() && text.is_char_boundary(i) && !q.is_empty())
    else {
        return text.to_string();
    };
    if text[..i].width() + q.width() < w {
        return text.to_string();
    }
    // the indent, then from a third of the width before what was found
    let lead = text.len() - text.trim_start().len();
    let keep = (w.saturating_sub(q.width() + lead + 1)) / 3;
    let mut from = i;
    while from > lead && text[from..i].width() < keep {
        from -= 1;
        while !text.is_char_boundary(from) {
            from -= 1;
        }
    }
    format!("{}…{}", &text[..lead], &text[from..])
}

/// `text` in lines of `w` columns at most, broken at blanks (a word longer than that cut).
pub(crate) fn wrap_words(text: &str, w: usize) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    let mut cur = String::new();
    for word in text.split(' ') {
        if !cur.is_empty() && cur.width() + 1 + word.width() > w {
            out.push(std::mem::take(&mut cur));
        }
        if !cur.is_empty() {
            cur.push(' ');
        }
        cur.push_str(word);
    }
    out.push(cur);
    out.into_iter().map(|l| cut(&l, w)).collect()
}

/// `text` with every place `q` (lower case) is in it marked.
fn marked(text: &str, q: &str, base: Style, mark: Style) -> Vec<Span<'static>> {
    let low = text.to_lowercase();
    // (where lower case changes the length of a character, nothing is marked)
    if q.is_empty() || low.len() != text.len() {
        return vec![Span::styled(text.to_string(), base)];
    }
    let mut out = vec![];
    let mut from = 0;
    while let Some(i) = low[from..].find(q).map(|i| i + from) {
        if !text.is_char_boundary(i) || !text.is_char_boundary(i + q.len()) {
            break;
        }
        out.push(Span::styled(text[from..i].to_string(), base));
        out.push(Span::styled(text[i..i + q.len()].to_string(), mark));
        from = i + q.len();
    }
    out.push(Span::styled(text[from..].to_string(), base));
    out
}

fn tree(f: &mut Frame, app: &App, list: Rect, focused: bool) {
    let th = app.theme;
    if app.core.vault.root.is_none() {
        f.render_widget(
            Paragraph::new(tr("No vault is open.")).style(th.dim()),
            list,
        );
        return;
    }
    let rows = app.tree_rows();
    let sel = app.tree_index(&rows);
    let h = list.height as usize;
    let top = app.tree_top.min(rows.len().saturating_sub(h));
    let cur = app.core.ws.current();
    for (k, rw) in rows.iter().enumerate().skip(top).take(h) {
        let mut spans = vec![Span::raw("  ".repeat(rw.depth))];
        // what git tells of the row (`Mark`; none where the vault is in no repository: every
        // name as it always was): a file's own change, or what a pull would bring to it; a
        // folder by what is below it, open or not
        let git = if rw.open.is_some() {
            app.core.git_mark_within(&rw.path)
        } else {
            app.core.git_mark(&rw.path)
        };
        // (without colours the letter after the name is all that tells the change: a name
        // too long for the row is cut so that the letter stays on it)
        let letter = git.and_then(|mark| th.git_mark_letter(mark));
        let taken = rw.depth * 2
            + 2
            + if rw.badge.is_empty() {
                0
            } else {
                rw.badge.width() + 1
            }
            + 2;
        let name = if letter.is_some() {
            cut(&rw.name, (list.width as usize).saturating_sub(taken))
        } else {
            rw.name.clone()
        };
        match rw.open {
            Some(open) => spans.push(Span::styled(
                format!("{} {}", if open { "▾" } else { "▸" }, name),
                git.map_or(th.bold(), |mark| th.git_mark(mark).patch(th.bold())),
            )),
            None => {
                // (the file shown stays bold, in the colour of its change where it has one)
                let st = match (cur.as_ref() == Some(&rw.path), git) {
                    (true, Some(mark)) => th.git_mark(mark).patch(th.bold()),
                    (true, None) => th.accent().patch(th.bold()),
                    (false, Some(mark)) => th.git_mark(mark),
                    (false, None) => Style::new(),
                };
                spans.push(Span::styled(format!("  {name}"), st));
                if !rw.badge.is_empty() {
                    spans.push(Span::raw(" "));
                    spans.push(Span::styled(rw.badge.clone(), th.badge()));
                }
            }
        }
        if let Some(letter) = letter {
            spans.push(Span::styled(format!(" {letter}"), th.dim()));
        }
        let line = Line::from(spans);
        let line = if k == sel {
            line.style(if focused {
                th.selected()
            } else {
                th.selected_idle()
            })
        } else {
            line
        };
        row(f, list, k - top, line);
    }
}

/// What a tab shows that the terminal cannot: its kind, said with the name of the file.
pub fn kind_of(tab: &Tab) -> &'static str {
    match tab {
        Tab::Canvas(_) => "Canvas",
        Tab::Base(_) => "Base",
        Tab::Graph => "Graph view",
        Tab::Trash => "Trash",
        Tab::Web(_) => "Web page",
        Tab::File(p) => {
            let n = rel_str(p);
            if is_image(&n) {
                "Image"
            } else if n.to_lowercase().ends_with(".pdf") {
                "PDF"
            } else if is_media(&n) {
                "Audio"
            } else {
                // (not "File": that is the window's menu, „Ablage“ in German)
                "Attachment"
            }
        }
        Tab::Note(_) => "Note",
        Tab::Script(_) => "Script",
        Tab::Output(_) => "Output of a script",
        Tab::Diff { .. } => "Changes of a file",
        Tab::Agent => "Agent",
        Tab::Empty => "New tab",
    }
}

fn main(f: &mut Frame, app: &App, r: Rect) {
    let th = app.theme;
    let tab = app.core.ws.tab();
    if app.recovery.is_some() {
        return recovery(f, app, r);
    }
    match &tab {
        Tab::Note(_) | Tab::Script(_) if app.editor().is_some() => editor(f, app, r),
        Tab::Base(_) => base_tab(f, app, r),
        // what is read as a page: a note, and all that is shown as one (a text file among them)
        t if matches!(
            t,
            Tab::Note(_)
                | Tab::Canvas(_)
                | Tab::Script(_)
                | Tab::Output(_)
                | Tab::Agent
                | Tab::Trash
                | Tab::Diff { .. }
        ) || matches!(t, Tab::File(p) if notes_core::content::text_lang(p).is_some() || notes_core::content::is_converted(p)) =>
        {
            let mut r = r;
            if let Tab::Note(rel) | Tab::Script(rel) = &tab
                && app.unreadable()
            {
                let text = tr("“{}” could not be read. It is shown as far as it was read, and stays untouched: it cannot be edited.").replace("{}", &rel_str(rel));
                f.render_widget(
                    Paragraph::new(Line::styled(text, th.error()))
                        .wrap(ratatui::widgets::Wrap { trim: true }),
                    Rect {
                        height: (NOTICE as u16 - 1).min(r.height),
                        ..column(app, r)
                    },
                );
                r = inset(r, NOTICE as u16);
            }
            let find = app.find_of();
            // (what is found, once for the count and the marks)
            let hits = if find.is_some() {
                app.find_hits()
            } else {
                vec![]
            };
            if let Some(fd) = find {
                // the find, on the last row of the note's place
                let line = Rect {
                    y: r.bottom().saturating_sub(1),
                    height: 1.min(r.height),
                    ..column(app, r)
                };
                let count = if fd.field.text.is_empty() {
                    String::new()
                } else if hits.is_empty() {
                    format!("  {}", tr("No matches."))
                } else {
                    format!("  {} / {}", fd.cur(hits.len()) + 1, hits.len())
                };
                let room = Rect {
                    width: line.width.saturating_sub(count.width() as u16),
                    ..line
                };
                field(
                    f,
                    app,
                    room,
                    Span::styled(format!("{} ", tr("Find:")), th.accent()),
                    &fd.field,
                    app.focus == Focus::Main && app.overlay.is_none(),
                );
                f.render_widget(
                    Line::styled(count, th.dim()),
                    Rect {
                        x: room.right(),
                        width: line.width - room.width,
                        ..line
                    },
                );
                r = Rect {
                    height: r.height.saturating_sub(1),
                    ..r
                };
            }
            let Some(page) = app.page() else { return };
            let h = r.height as usize;
            let scroll = app.view().scroll.min(page.lines.len().saturating_sub(h));
            let at = find.map_or(usize::MAX, |fd| fd.cur(hits.len()));
            let rows = scroll..(scroll + h).min(page.lines.len());
            let marks = crate::read::marks(&hits, at, rows.clone());
            // the link moved to (`n`/`N`) is marked here, in the rows in sight: the page is
            // the same whichever it is; what is found is marked over it
            let link = app.view().link.and_then(|i| page.links.get(i));
            // (of a comparison, the rows in sight are made now: its page holds none of them)
            let made = page
                .diff
                .as_ref()
                .map(|index| crate::git::diff_lines(app, &page.lines, index, rows.clone()));
            let lines: Vec<Line> = made
                .as_deref()
                .unwrap_or(&page.lines[rows.clone()])
                .iter()
                .zip(rows)
                .zip(&marks)
                .map(|((l, row), mine)| {
                    let own: Vec<(usize, usize, bool)> = link.map_or(vec![], |k| {
                        k.shown_in(row).iter().map(|p| (p.1, p.2, true)).collect()
                    });
                    match (own.is_empty(), mine.is_empty()) {
                        (true, true) => l.clone(),
                        (true, false) => mark_ranges(l, mine, th.mark(), th.selected()),
                        (false, true) => mark_ranges(l, &own, th.selected(), th.selected()),
                        (false, false) => mark_ranges(
                            &mark_ranges(l, &own, th.selected(), th.selected()),
                            mine,
                            th.mark(),
                            th.selected(),
                        ),
                    }
                })
                .collect();
            f.render_widget(Paragraph::new(lines), column(app, r));
            if page.lines.len() > h {
                let mut st = ScrollbarState::new(page.lines.len().saturating_sub(h))
                    .viewport_content_length(h)
                    .position(scroll);
                let bar = Scrollbar::new(ScrollbarOrientation::VerticalRight)
                    .symbols(ratatui::symbols::scrollbar::VERTICAL)
                    .begin_symbol(None)
                    .end_symbol(None)
                    .track_symbol(Some(" "))
                    .style(th.dim());
                f.render_stateful_widget(bar, r, &mut st);
            }
        }
        Tab::Empty => {
            let text = if app.core.vault.root.is_none() {
                let mut l = vec![
                    Line::styled(tr("No vault is open."), th.bold()),
                    Line::raw(""),
                    Line::raw(tr("Start the terminal app with a vault folder:")),
                    Line::styled("  notes-vault-tui <folder>", th.accent()),
                    Line::styled("  notes-vault --tui <folder>", th.accent()),
                ];
                if !app.core.vaults.is_empty() {
                    l.push(Line::raw(""));
                    l.push(Line::raw(tr("Known vaults:")));
                    l.extend(
                        app.core
                            .vaults
                            .iter()
                            .map(|v| Line::styled(format!("  {}", v.display()), th.dim())),
                    );
                }
                l
            } else {
                vec![
                    Line::styled(tr("New tab"), th.bold()),
                    Line::raw(""),
                    Line::raw(tr(
                        "Open a note from the file tree: Tab to go there, Enter to open.",
                    )),
                    Line::styled(tr("? shows the keys."), th.dim()),
                ]
            };
            f.render_widget(
                Paragraph::new(text).wrap(ratatui::widgets::Wrap { trim: false }),
                inset(content(r), 1),
            );
        }
        other => {
            let name = match other {
                Tab::Web(u) => u.clone(),
                Tab::Graph => tab_title(other),
                t => t.file().map(|p| rel_str(p)).unwrap_or_default(),
            };
            // (of a file: how large it is and when it was last changed)
            let facts = match (other, app.core.vault.folder()) {
                (Tab::File(rel), Some(v)) => notes_core::content::facts(&v.join(rel)),
                _ => None,
            };
            let mut text = vec![
                Line::styled(
                    format!("▢ {}", tr(kind_of(other))),
                    th.placeholder().patch(th.bold()),
                ),
                Line::raw(name),
            ];
            if let Some(f) = &facts {
                let size = notes_core::content::size_text(f.size);
                text.push(Line::styled(
                    f.modified
                        .as_ref()
                        .map_or(size.clone(), |m| format!("{size} · {m}")),
                    th.dim(),
                ));
            }
            text.extend([
                Line::raw(""),
                Line::raw(tr("The terminal cannot show this yet.")),
                Line::styled(
                    tr("Open it in the window: notes-vault without --tui."),
                    th.dim(),
                ),
            ]);
            let h = 9 + facts.is_some() as u16;
            let w = r.width.saturating_sub(4).min(64);
            let b = Rect {
                x: r.x + (r.width - w) / 2,
                y: r.y + r.height.saturating_sub(h) / 3,
                width: w,
                height: h.min(r.height),
            };
            f.render_widget(
                Paragraph::new(text)
                    .block(Block::bordered().border_style(th.dim()))
                    .wrap(ratatui::widgets::Wrap { trim: false }),
                b,
            );
        }
    }
}

/// The editor of the note, its text wrapped at the width of the note; the cursor shown while
/// it has the focus; the completion under the cursor.
fn editor(f: &mut Frame, app: &App, r: Rect) {
    let th = app.theme;
    let Some(ed) = app.editor() else { return };
    let focused =
        app.focus == Focus::Main && app.overlay.is_none() && app.core.vault.conflicts().is_empty();
    let mut theme = EditorTheme::default()
        .base(Style::new())
        .cursor_style(th.selected())
        .selection_style(th.mark())
        .line_numbers_style(th.dim())
        .hide_status_line();
    if !focused {
        theme = theme.hide_cursor();
    }
    let offer = app.offer();
    let mut st = ed.state.borrow_mut();
    // the Markdown marked (`md::source_marks`) in what can be in sight after drawing: where it
    // was, or around the cursor where the view moves to it
    let h = r.height as usize;
    let (top, row) = (st.viewport_offset().1, st.cursor.row);
    let rows = top.min(row.saturating_sub(h))..(top + h).max(row + h);
    let marks = app
        .core
        .vault
        .note(&ed.rel)
        .map(|n| notes_core::md::source_marks(&n.text, rows))
        .unwrap_or_default();
    let style = |m: Mark| match m {
        Mark::Heading(l) => th.heading(l),
        Mark::Link => th.link(true),
        Mark::Code => th.code(),
        Mark::Tag => th.tag(),
    };
    let mut marked: Vec<Highlight> = marks
        .into_iter()
        .map(|(l, a, b, m)| {
            Highlight::new(
                Index2::new(l, a),
                Index2::new(l, b.saturating_sub(1)),
                style(m),
            )
        })
        .collect();
    // a script: its Python, by what each part is (`notes_script::highlight`)
    if let Some(text) = app.docs.scripts.text(&ed.rel) {
        let rows = top.min(row.saturating_sub(h))..(top + h).max(row + h);
        marked.extend(
            notes_script::highlight::marks(text, rows)
                .into_iter()
                .filter(|m| m.2 > m.1)
                .map(|(l, a, b, k)| {
                    Highlight::new(Index2::new(l, a), Index2::new(l, b - 1), th.syntax(k))
                }),
        );
    }
    st.set_highlights(marked);
    f.render_widget(
        EditorView::new(&mut st)
            .theme(theme)
            .wrap(true)
            .tab_width(4),
        column(app, r),
    );
    let (Some(o), Some(at)) = (offer, st.cursor_screen_position()) else {
        return;
    };
    let sel = ed.pick.min(o.items.len() - 1);
    let shown: Vec<String> = o
        .items
        .iter()
        .map(|(n, _)| {
            n.split_once('#')
                .map_or(n.clone(), |(a, b)| format!("{a} › {b}"))
        })
        .collect();
    let b = offer_box(
        r,
        at,
        shown.iter().map(|s| cols(s)).max().unwrap_or(0),
        shown.len(),
        cols(&o.query),
    );
    // the entries in sight (the one moved to among them), each cut to the list: none is
    // handed on longer than it is shown
    let (rows, room) = (
        (b.height as usize).saturating_sub(2),
        (b.width as usize).saturating_sub(4),
    );
    let top = (sel + 1).saturating_sub(rows);
    let lines: Vec<Line> = shown
        .iter()
        .enumerate()
        .skip(top)
        .take(rows)
        .map(|(i, s)| {
            Line::styled(
                format!(" {} ", crate::base::cut(s, room)),
                if i == sel {
                    th.selected()
                } else {
                    Style::new()
                },
            )
        })
        .collect();
    f.render_widget(Clear, b);
    f.render_widget(
        Paragraph::new(lines).block(Block::bordered().border_style(th.dim())),
        b,
    );
}

/// Where the list of a completion goes in the note's place `r`: `items` entries, the widest
/// of them `widest` columns, for what was typed (`query` columns of it) up to the cursor
/// `at`. Under what is typed (its first entry under it) where it has room there, else over
/// it; where neither side has room for all of it, on the side with more rows and as high as
/// that side, so what is typed stays in sight (the entries scroll). Never outside `r`.
///
/// Counted in `usize`, and narrowed to the screen's `u16` only once it is no more than `r`: a
/// heading offered, or what is typed, may be wider than a `u16` holds.
fn offer_box(
    r: Rect,
    at: ratatui::layout::Position,
    widest: usize,
    items: usize,
    query: usize,
) -> Rect {
    let (rw, rh) = (r.width as usize, r.height as usize);
    let w = widest.saturating_add(4).max(12).min(rw);
    let h = items.saturating_add(2).min(rh);
    // the cursor, counted from the corner of the place and inside it
    let cx = (at.x.saturating_sub(r.x) as usize).min(rw.saturating_sub(1));
    let cy = (at.y.saturating_sub(r.y) as usize).min(rh.saturating_sub(1));
    let (above, below) = (cy, rh.saturating_sub(cy + 1));
    let (y, h) = if below >= h {
        (cy + 1, h)
    } else if above >= h {
        (cy - h, h)
    } else if below >= above && below >= 3 {
        (cy + 1, below)
    } else if above >= 3 {
        (0, above)
    } else {
        // (no side holds an entry in its frame: over what is typed, as far up as it goes)
        (cy.saturating_sub(h), h)
    };
    let x = cx.saturating_sub(query.saturating_add(2)).min(rw - w);
    // (each no more than the place is wide or high: they are a `u16` again)
    Rect {
        x: r.x + x as u16,
        y: r.y + y as u16,
        width: w as u16,
        height: h as u16,
    }
}

pub fn inset(r: Rect, by: u16) -> Rect {
    Rect {
        y: r.y + by.min(r.height),
        height: r.height.saturating_sub(by),
        ..r
    }
}

fn right(f: &mut Frame, app: &App, r: Rect) {
    let th = app.theme;
    f.render_widget(
        Block::new().borders(Borders::LEFT).border_style(th.dim()),
        r,
    );
    let focused = app.focus == Focus::Right;
    let w = r.width.saturating_sub(1);
    let views: Vec<(&str, &str, bool)> = RIGHT_VIEWS
        .iter()
        .map(|v| {
            let (name, sign) = match v {
                RightView::Backlinks => ("Backlinks", "←"),
                RightView::Outgoing => ("Outgoing", "→"),
                RightView::Tags => ("Tags", "#"),
                RightView::Outline => ("Outline", "≡"),
                RightView::Git => ("Git", "±"),
                RightView::History => ("History", "↺"),
            };
            (name, sign, *v == app.right_view)
        })
        .collect();
    f.render_widget(
        views_line(app, &views, focused, w),
        Rect {
            x: r.x + 1,
            height: 1,
            width: w,
            ..r
        },
    );
    // (git's lists are drawn line by line, not made as rows: `crate::git`)
    if crate::git::lists(app.right_view) {
        return crate::git::draw(f, app, list_area(r, false), focused);
    }
    let rows = app.right_rows();
    let sel = app.right_sel_in(&rows);
    side_list(f, app, list_area(r, false), rows, sel, focused);
}

/// The mode, the message (or a hint), and for a note its backlinks, words and characters,
/// what the status line says of the remote (`App::sync_item`), and the vault's name.
fn status(f: &mut Frame, app: &App, r: Rect) {
    let th = app.theme;
    let mut right = String::new();
    if let Tab::Note(rel) = app.core.ws.tab()
        && let Some(n) = app.core.vault.note(&rel)
    {
        let (words, chars) = notes_core::md::counts(&n.text);
        let back = app.core.vault.backlinks(&rel).len();
        right = format!(
            "{back} {}  {} {}  {} {}  ",
            tr("backlinks"),
            thousands(words),
            tr("words"),
            thousands(chars),
            tr("characters")
        );
    }
    // the vim mode of the editor shown (READ: the reading view), and whether its edits are saved
    let ed = app.editor();
    let mode = Span::styled(
        format!(" {} ", tr(ed.map_or("READ", |e| e.vim().name()))),
        th.bar().patch(th.bold()),
    );
    let saved = ed.map(|e| {
        let v = &app.core.vault;
        if v.conflicts().contains(&e.rel) {
            Span::styled(format!(" {} ", tr("● held")), th.error())
        } else if v.dirty().contains_key(&e.rel) {
            Span::styled(format!(" {} ", tr("● unsaved")), th.bold())
        } else {
            Span::styled(format!(" {} ", tr("saved")), th.dim())
        }
    });
    // the scripts that run, wherever the user is (not the one whose output is shown, which
    // says so itself): the first of them by name, and how many more
    let busy: Vec<(std::path::PathBuf, bool)> = notes_script::running(&app.core)
        .into_iter()
        .filter(|(rel, _)| app.core.ws.tab() != Tab::Output(rel.clone()))
        .collect();
    let scripts = busy.first().map(|(rel, waits)| {
        let more = if busy.len() > 1 {
            format!(" +{}", busy.len() - 1)
        } else {
            String::new()
        };
        Span::styled(
            format!(" ▶ {}{more} ", notes_script::running_text(rel, *waits)),
            th.bold(),
        )
    });
    let mode_w = mode.content.width()
        + saved.as_ref().map_or(0, |s| s.content.width())
        + scripts.as_ref().map_or(0, |s| s.content.width());
    // (where they leave too little room for the message, the counts give way: for an error
    // as much as it needs, as far as the row goes)
    // (and what is said of the remote with them)
    let mut sync = app.sync_item().map(|item| [item, Span::raw(" ")]);
    let sync_w = sync.as_ref().map_or(0, |item| item[0].content.width() + 1);
    let needs = app
        .msg
        .as_ref()
        .filter(|m| m.error)
        .map_or(0, |m| m.text.width() + 3)
        .max(24);
    if (r.width as usize).saturating_sub(right.width() + sync_w + mode_w) < needs {
        right.clear();
        sync = None;
    }
    let name = app
        .core
        .vault
        .root
        .as_ref()
        .map_or(String::new(), |v| format!("{} ", vault_name(v)));
    // (nor does it cut the vault's name: it gives way first)
    if mode_w + 1 + right.width() + sync_w + name.width() > r.width as usize {
        sync = None;
    }
    let free = (r.width as usize).saturating_sub(
        right.width() + sync.as_ref().map_or(0, |_| sync_w) + name.width() + mode_w + 1,
    );
    let (text, st) = match (&app.msg, app.core.vault.watch_error()) {
        (Some(m), _) => (m.text.clone(), if m.error { th.error() } else { th.bold() }),
        (None, Some(w)) => (w.to_string(), th.error()),
        (None, None) if app.prefix.is_some() => {
            let hint = match app.prefix {
                Some(keys::Pre::Window) => {
                    tr("Ctrl-w: h left, l right, w next, W previous, p last panel, c close tab")
                }
                Some(keys::Pre::G) => tr("g: g first, t next tab, T previous tab"),
                _ => tr(
                    "z: a fold, M fold all, R unfold all, z t b: the link to the middle, top, bottom",
                ),
            };
            (hint.to_string(), th.bold())
        }
        // the links a rename rewrote that are still being written
        (None, None) if app.core.vault.relinks_waiting() > 0 => (
            tr("Updating links… ({} left)")
                .replace("{}", &app.core.vault.relinks_waiting().to_string()),
            th.bold(),
        ),
        (None, None) if ed.is_some() => (tr("F1 keys, Esc reading view").to_string(), th.dim()),
        (None, None) => (tr("? keys").to_string(), th.dim()),
    };
    // A clone has no panel that need be in sight, nor a vault that need be open: how far
    // it is stands here, with the command that gives it up — after an error, which stays.
    let cloning = app
        .core
        .git_doing()
        .filter(|doing| *doing == notes_core::git::Doing::Clone)
        .and_then(|doing| {
            Some(format!(
                "{} · {}",
                app.core.git_progress()?.told(doing),
                tr("Git: Cancel")
            ))
        });
    let (text, st) = match cloning {
        Some(told) if app.msg.as_ref().is_none_or(|m| !m.error) => (told, th.bold()),
        _ => (text, st),
    };
    let text = cut(&format!(" {text} "), free);
    let pad = free.saturating_sub(text.width());
    let mut spans = vec![mode];
    spans.extend(saved);
    spans.extend(scripts);
    spans.extend([
        Span::raw(" "),
        Span::styled(text, st),
        Span::raw(" ".repeat(pad)),
        Span::styled(right, th.dim()),
    ]);
    spans.extend(sync.into_iter().flatten());
    spans.push(Span::styled(name, th.dim()));
    let line = Line::from(spans);
    f.render_widget(line, r);
}

/// `s` cut to `w` columns, with an ellipsis where it was cut.
pub(crate) fn cut(s: &str, w: usize) -> String {
    if s.width() <= w {
        return s.to_string();
    }
    let mut out = String::new();
    for c in s.chars() {
        if out.width() + unicode_width::UnicodeWidthChar::width(c).unwrap_or(0) + 1 > w {
            break;
        }
        out.push(c);
    }
    if w > 0 {
        out.push('…');
    }
    out
}

/// The keys, from the table the keys are looked up in.
fn help(f: &mut Frame, app: &App, area: Rect, scroll: usize) {
    let th = app.theme;
    let w = area.width.saturating_sub(4).min(76);
    let h = area.height.saturating_sub(2);
    let r = Rect {
        x: area.x + (area.width - w) / 2,
        y: area.y + 1,
        width: w,
        height: h,
    };
    let groups = keys::help();
    let kw = groups
        .iter()
        .flat_map(|(_, rows)| rows)
        .map(|(k, _)| k.width())
        .max()
        .unwrap_or(0)
        .min(30);
    let mut lines = vec![];
    for (ctx, rows) in groups {
        if !lines.is_empty() {
            lines.push(Line::raw(""));
        }
        lines.push(Line::styled(tr(ctx.title()), th.heading(2)));
        if let Some(n) = ctx.note() {
            lines.push(Line::styled(format!("  {}", tr(n)), th.dim()));
        }
        // two short rows side by side where both fit in half the width (it is a long list)
        let half = (w.saturating_sub(4) / 2) as usize;
        let gkw = rows
            .iter()
            .map(|(k, _)| k.width())
            .max()
            .unwrap_or(0)
            .min(kw);
        let fits =
            |(k, what): &(String, &str)| 2 + gkw.max(k.width()) + 2 + tr(what).width() + 2 <= half;
        let mut i = 0;
        while i < rows.len() {
            let (k, what) = &rows[i];
            if fits(&rows[i]) && rows.get(i + 1).is_some_and(fits) {
                let (k2, what2) = &rows[i + 1];
                let left = format!("  {}  {}", pad(k, gkw), tr(what));
                lines.push(Line::from(vec![
                    Span::styled(format!("  {}", pad(k, gkw)), th.accent()),
                    Span::raw("  "),
                    Span::raw(pad(
                        tr(what),
                        half.saturating_sub(left.width() - tr(what).width()),
                    )),
                    Span::styled(pad(k2, gkw), th.accent()),
                    Span::raw("  "),
                    Span::raw(tr(what2)),
                ]));
                i += 2;
                continue;
            }
            lines.push(Line::from(vec![
                Span::styled(format!("  {}", pad(k, gkw)), th.accent()),
                Span::raw("  "),
                Span::raw(tr(what)),
            ]));
            i += 1;
        }
    }
    let max = lines.len().saturating_sub(h.saturating_sub(2) as usize);
    // (the keys scroll it no further: `App::apply`)
    app.help_max.set(Some(max));
    f.render_widget(Clear, r);
    let title = format!(" {} ", tr("Keys — Esc, q or ? closes"));
    // (the notes of the editor are long: they wrap, and may scroll a little less far)
    f.render_widget(
        Paragraph::new(lines)
            .block(Block::bordered().title(title))
            .wrap(ratatui::widgets::Wrap { trim: false })
            .scroll((scroll.min(max) as u16, 0)),
        r,
    );
}

/// The question about a file changed on disk while it was edited here, as in the window: one
/// file after the other, in the order of `Vault::conflicts`. No other key is taken meanwhile.
fn conflict(f: &mut Frame, app: &App, area: Rect, rel: &std::path::Path) {
    let th = app.theme;
    let w = area.width.saturating_sub(4).min(64);
    let text = vec![
        Line::raw(
            tr("“{}” was changed by another program while it was being edited here.")
                .replace("{}", &rel_str(rel)),
        ),
        Line::raw(""),
        Line::styled(
            tr(
                "Reload takes the version on disk and drops the changes made here. Overwrite keeps the version shown here and drops the outside changes.",
            ),
            th.dim(),
        ),
        Line::raw(""),
        Line::from(vec![
            Span::styled("r", th.accent().patch(th.bold())),
            Span::raw(format!(" {}    ", tr("Reload"))),
            Span::styled("o", th.accent().patch(th.bold())),
            Span::raw(format!(" {}", tr("Overwrite"))),
        ]),
    ];
    let inner = w.saturating_sub(4).max(1) as usize;
    let rows: usize = text.iter().map(|l| l.width().div_ceil(inner).max(1)).sum();
    // (a row to spare: words wrap a little later than characters would)
    let h = (rows as u16 + 3).min(area.height);
    let b = Rect {
        x: area.x + (area.width - w) / 2,
        y: area.y + area.height.saturating_sub(h) / 3,
        width: w,
        height: h,
    };
    let title = format!(" {} ", tr("File changed on disk"));
    f.render_widget(Clear, b);
    let block = Block::bordered()
        .title(Span::styled(title, th.bold()))
        .border_style(th.error())
        .padding(ratatui::widgets::Padding::horizontal(1));
    f.render_widget(
        Paragraph::new(text)
            .block(block)
            .wrap(ratatui::widgets::Wrap { trim: false }),
        b,
    );
}

/// The question when a quit was held back (`App::quit_ask`): why, what quitting now loses
/// (the files by their names, the settings and the tabs), and its keys
/// (`Ctx::QuitAsk`). Over all else, a conflict too: its keys come first.
///
/// What is lost and the keys are on the screen whatever else is (`quit_rows`), down to the
/// smallest terminal anything is drawn on (`MIN_W`, `MIN_H`): on a small one the question
/// has the whole screen, without a frame around it.
fn quit_ask(f: &mut Frame, app: &App, area: Rect) {
    let th = app.theme;
    let boxed = area.width >= QUIT_BOX.0 && area.height >= QUIT_BOX.1;
    let (w, h) = if boxed {
        (
            area.width.saturating_sub(4).min(68),
            area.height.saturating_sub(2),
        )
    } else {
        (area.width, area.height)
    };
    let inner = if boxed { w.saturating_sub(4) } else { w }.max(1) as usize;
    let (title, border) = (tr("Not quit: not all could be saved"), th.error());
    let why = app.quit_why.clone();
    let loss = app.quit_ask.clone().unwrap_or_default();
    let keys = [
        ("y", tr("Quit anyway")),
        ("q", tr("Try again")),
        ("Esc", tr("Stay")),
    ];
    let rows = quit_rows(
        &QuitText {
            title: (!boxed).then_some(title),
            why: &why,
            loss: [quit_loss(&loss, false), quit_loss(&loss, true)],
            keys: &keys,
        },
        inner,
        h as usize,
    );
    let text: Vec<Line> = rows
        .into_iter()
        .map(|r| match r {
            QuitRow::Title(t) => Line::styled(t, border.patch(th.bold())),
            QuitRow::Plain(t) => Line::raw(t),
            QuitRow::Loss(t) => Line::styled(t, th.dim()),
            QuitRow::Keys(row, gap) => {
                let mut spans = vec![];
                for (i, (key, what)) in row.into_iter().enumerate() {
                    if i > 0 {
                        spans.push(Span::raw(" ".repeat(gap)));
                    }
                    spans.extend([
                        Span::styled(key, th.accent().patch(th.bold())),
                        Span::raw(format!(" {what}")),
                    ]);
                }
                Line::from(spans)
            }
        })
        .collect();
    if !boxed {
        f.render_widget(Clear, area);
        f.render_widget(Paragraph::new(text), area);
        return;
    }
    let h = text.len() as u16 + 2;
    let b = Rect {
        x: area.x + (area.width - w) / 2,
        y: area.y + area.height.saturating_sub(h) / 3,
        width: w,
        height: h,
    };
    f.render_widget(Clear, b);
    let block = Block::bordered()
        .title(Span::styled(format!(" {title} "), th.bold()))
        .border_style(border)
        .padding(ratatui::widgets::Padding::horizontal(1));
    f.render_widget(Paragraph::new(text).block(block), b);
}

/// From this size on (columns, rows) the question about a quit held back stands in a box
/// over the screen; on a smaller terminal it has the whole screen.
const QUIT_BOX: (u16, u16) = (56, 14);

/// What quitting now loses, in the words of the question: the files whose changes could be
/// kept nowhere by their names (one alone; more with how many they are first, so that a row
/// cut short still says it), the settings with the open tabs, and what was said to the agent
/// and could not be kept. `short`: said in fewer
/// words, for a screen that has not the rows for the others; what is not a file comes first
/// there, so that it is not what a cut takes away.
fn quit_loss(loss: &notes_core::app::Loss, short: bool) -> String {
    let names = loss
        .edits
        .iter()
        .map(|rel| tr("“{}”").replacen("{}", &rel_str(rel), 1))
        .collect::<Vec<_>>()
        .join(", ");
    let files = if loss.edits.len() > 1 {
        tr("{} files ({})")
            .replacen("{}", &loss.edits.len().to_string(), 1)
            .replacen("{}", &names, 1)
    } else {
        names
    };
    let said = if short {
        tr("Lost on quitting: what was last said to the agent.")
    } else {
        tr("Quitting now loses what was said to the agent since its session was last kept.")
    };
    if loss.sessions && loss.edits.is_empty() && !loss.settings {
        return said.to_string();
    }
    let text = match (loss.edits.is_empty(), loss.settings, short) {
        (true, _, false) => tr(
            "Quitting now loses the changes to the settings and the open tabs; the notes are saved.",
        ),
        (true, _, true) => tr("Lost on quitting: the settings and the open tabs."),
        (false, false, false) => tr("Quitting now loses the changes to {}."),
        (false, false, true) => tr("Lost on quitting: {}."),
        (false, true, false) => {
            tr("Quitting now loses the changes to {}, and those to the settings and the open tabs.")
        }
        (false, true, true) => tr("Lost on quitting: the settings, the open tabs, and {}."),
    };
    let text = text.replacen("{}", &files, 1);
    // (in fewer words it comes first, as what is no file does: a cut takes the files' names)
    match (loss.sessions, short) {
        (false, _) => text,
        (true, false) => format!("{text} {said}"),
        (true, true) => format!("{said} {text}"),
    }
}

#[cfg(test)]
mod quit_loss_tests {
    use notes_core::app::Loss;

    /// What was said to the agent and could not be kept is named as a loss of its own, and
    /// beside the others where there are others.
    #[test]
    fn an_unkept_session_is_said_to_be_lost() {
        let alone = Loss {
            sessions: true,
            ..Loss::default()
        };
        assert_eq!(
            super::quit_loss(&alone, false),
            "Quitting now loses what was said to the agent since its session was last kept."
        );
        assert_eq!(
            super::quit_loss(&alone, true),
            "Lost on quitting: what was last said to the agent."
        );
        let all = Loss {
            edits: vec!["A.md".into()],
            settings: true,
            sessions: true,
        };
        assert_eq!(
            super::quit_loss(&all, false),
            "Quitting now loses the changes to “A.md”, and those to the settings and the open tabs. Quitting now loses what was said to the agent since its session was last kept."
        );
        assert!(super::quit_loss(&all, true).starts_with(
            "Lost on quitting: what was last said to the agent. Lost on quitting: the settings"
        ));
        // (as while the save of the settings waits for another program: both are said)
        let waiting = Loss {
            settings: true,
            sessions: true,
            ..Loss::default()
        };
        assert_eq!(
            super::quit_loss(&waiting, false),
            "Quitting now loses the changes to the settings and the open tabs; the notes are saved. Quitting now loses what was said to the agent since its session was last kept."
        );
        let none = Loss {
            edits: vec!["A.md".into()],
            ..Loss::default()
        };
        assert_eq!(
            super::quit_loss(&none, false),
            "Quitting now loses the changes to “A.md”."
        );
    }
}

/// What the question about a quit held back says (`quit_ask`).
struct QuitText<'a> {
    /// its title, where it is a row of the text (no frame carries it)
    title: Option<&'a str>,
    /// why the quit was held back: what failed, in the system's words
    why: &'a [String],
    /// what quitting now loses, in full and in fewer words (`quit_loss`)
    loss: [String; 2],
    /// the keys that answer, and what each does
    keys: &'a [(&'a str, &'a str)],
}

/// A row of the question, as it is drawn.
#[derive(Debug, PartialEq)]
enum QuitRow {
    Title(String),
    Plain(String),
    Loss(String),
    /// keys and what they do, side by side, with so many blanks between two
    Keys(Vec<(String, String)>, usize),
}

/// The rows of the question on `h` rows of `w` columns, each no wider than that. First what
/// must be read to answer: every key (side by side where they fit, else below each other),
/// and what is lost (in full, else in fewer words, else as much of that as there are rows,
/// cut with an ellipsis). What is left goes to the title, then to why the quit was held
/// back (what the system said can be long: as much of it as fits, cut with an ellipsis; it
/// stands in the status bar as well), and last to an empty row between the parts.
fn quit_rows(t: &QuitText, w: usize, h: usize) -> Vec<QuitRow> {
    let keys = quit_keys(t.keys, w);
    let mut free = h.saturating_sub(keys.len());
    let wrapped = |text: &str| -> Vec<String> { wrap_words(text, w) };
    // (cut to `n` rows: the last one says that more follows)
    let cut_rows = |mut rows: Vec<String>, n: usize| -> Vec<String> {
        if rows.len() > n {
            rows.truncate(n);
            if let Some(last) = rows.last_mut() {
                *last = cut(&format!("{last}…"), w);
            }
        }
        rows
    };
    let full = wrapped(&t.loss[0]);
    let loss = if full.len() <= free {
        full
    } else {
        cut_rows(wrapped(&t.loss[1]), free)
    };
    free -= loss.len();
    let title: Vec<String> = t
        .title
        .filter(|_| free > 0)
        .map(|title| cut(title, w))
        .into_iter()
        .collect();
    free -= title.len();
    let why = cut_rows(t.why.iter().flat_map(|text| wrapped(text)).collect(), free);
    free -= why.len();
    // (an empty row above the keys first, then one above what is lost)
    let above_keys = free > 0;
    let above_loss = free > 1 && !(title.is_empty() && why.is_empty());
    let mut rows: Vec<QuitRow> = title
        .into_iter()
        .map(QuitRow::Title)
        .chain(why.into_iter().map(QuitRow::Plain))
        .collect();
    if above_loss {
        rows.push(QuitRow::Plain(String::new()));
    }
    rows.extend(loss.into_iter().map(QuitRow::Loss));
    if above_keys {
        rows.push(QuitRow::Plain(String::new()));
    }
    rows.extend(keys);
    rows
}

/// The keys of the question in rows of `w` columns: all in one where they fit (well apart,
/// else closer), else as many in each as fit. A key is never left out, and what it does is
/// cut only where a row cannot hold it alone.
fn quit_keys(keys: &[(&str, &str)], w: usize) -> Vec<QuitRow> {
    let width = |(key, what): &(&str, &str)| key.width() + 1 + what.width();
    let all: usize = keys.iter().map(width).sum();
    let own = |(key, what): &(&str, &str)| {
        (
            key.to_string(),
            cut(what, w.saturating_sub(key.width() + 1)),
        )
    };
    for gap in [4, 2] {
        if all + gap * keys.len().saturating_sub(1) <= w {
            return vec![QuitRow::Keys(keys.iter().map(own).collect(), gap)];
        }
    }
    let (mut rows, mut row, mut used) = (vec![], vec![], 0);
    for k in keys {
        if !row.is_empty() && used + 2 + width(k) > w {
            rows.push(QuitRow::Keys(std::mem::take(&mut row), 2));
            used = 0;
        }
        used += width(k) + if row.is_empty() { 0 } else { 2 };
        row.push(own(k));
    }
    rows.push(QuitRow::Keys(row, 2));
    rows
}

/// A box over the screen: `w` wide at most, `h` high, centred, near the top (as the window's
/// palette stands), with a title and keys in its border.
fn dialog(
    f: &mut Frame,
    app: &App,
    area: Rect,
    (w, h): (u16, u16),
    title: &str,
    keys: &str,
    border: Style,
) -> Rect {
    let th = app.theme;
    let w = area.width.saturating_sub(4).min(w).max(1);
    let h = h.min(area.height.saturating_sub(2)).max(3);
    let b = Rect {
        x: area.x + (area.width - w) / 2,
        y: area.y + 2.min(area.height.saturating_sub(h)),
        width: w,
        height: h,
    };
    f.render_widget(Clear, b);
    let mut block = Block::bordered()
        .border_style(border)
        .title(Span::styled(format!(" {} ", tr(title)), th.bold()));
    if !keys.is_empty() {
        block = block.title_bottom(Line::styled(format!(" {keys} "), th.dim()).right_aligned());
    }
    let inner = block.inner(b);
    f.render_widget(block, b);
    Rect {
        x: inner.x + 1,
        width: inner.width.saturating_sub(2),
        ..inner
    }
}

/// A picker: the line typed into, a rule, the entries that match (the one selected kept in
/// sight), each with what stands beside it (its key, its folder, a setting's value) at the
/// right end. Where that is cut for the selected one, it stands under the list: whole, where
/// half of the picker's rows hold it, else as much as they do, ending in `…`.
fn picker(f: &mut Frame, app: &App, area: Rect, p: &pick::Picker) {
    let th = app.theme;
    let items = pick::items(app, p);
    let rows = app.picker_rows();
    // (as wide as the list is in the box `dialog` makes)
    let w = area.width.saturating_sub(4).min(76).saturating_sub(4) as usize;
    let most = (rows / 2).max(1);
    let whole: Vec<String> = items
        .get(p.sel.min(items.len().saturating_sub(1)))
        .filter(|it| it.hint.width() > w / 2)
        .map(|it| {
            let mut all = wrap_rows(&it.hint, w);
            if all.len() > most {
                all.truncate(most);
                // (the last row in sight says that more is left out)
                if let Some(last) = all.last_mut() {
                    *last = cut(&format!("{last} …"), w);
                }
            }
            all
        })
        .unwrap_or_default();
    let below = if whole.is_empty() {
        0
    } else {
        whole.len() as u16 + 1
    };
    let h = items.len().clamp(1, rows) as u16 + 4 + below;
    let keys = format!(
        "Enter {} · Ctrl-t {} · Esc {}",
        tr("take"),
        tr("new tab"),
        tr("close")
    );
    let inner = dialog(f, app, area, (76, h), p.kind.title(), &keys, th.dim());
    let line = Rect { height: 1, ..inner };
    if p.field.text.is_empty() {
        f.render_widget(
            Line::from(vec![
                Span::styled("› ", th.accent()),
                Span::styled(tr(p.kind.hint()), th.dim()),
            ]),
            line,
        );
        f.set_cursor_position((line.x + 2, line.y));
    } else {
        field(
            f,
            app,
            line,
            Span::styled("› ", th.accent()),
            &p.field,
            true,
        );
    }
    f.render_widget(
        Line::styled("─".repeat(inner.width as usize), th.dim()),
        Rect {
            y: inner.y + 1,
            ..line
        },
    );
    let list = inset(inner, 2);
    let list = Rect {
        height: list.height.saturating_sub(below),
        ..list
    };
    if items.is_empty() {
        f.render_widget(
            Line::styled(tr("No matches."), th.dim()),
            Rect { height: 1, ..list },
        );
        return;
    }
    if below > 0 && list.height > 0 {
        let under = Rect {
            y: list.y + list.height,
            height: below,
            ..list
        };
        row(
            f,
            under,
            0,
            Line::styled("─".repeat(under.width as usize), th.dim()),
        );
        for (k, text) in whole.into_iter().enumerate() {
            row(f, under, k + 1, Line::styled(text, th.dim()));
        }
    }
    let sel = p.sel.min(items.len() - 1);
    let n = list.height as usize;
    let top = (sel + 1).saturating_sub(n);
    let w = list.width as usize;
    for (k, it) in items.into_iter().enumerate().skip(top).take(n) {
        let hint = cut(&it.hint, w / 2);
        let name = cut(&it.name, w.saturating_sub(hint.width() + 2));
        let pad = w.saturating_sub(name.width() + hint.width());
        let line = Line::from(vec![
            Span::raw(name),
            Span::raw(" ".repeat(pad)),
            Span::styled(hint, th.dim()),
        ]);
        row(
            f,
            list,
            k - top,
            if k == sel {
                line.style(th.selected())
            } else {
                line
            },
        );
    }
}

/// A prompt for one text: the line typed into, and under it why the last answer was not
/// taken, or what to type.
fn prompt(f: &mut Frame, app: &App, area: Rect, p: &pick::Prompt) {
    let th = app.theme;
    let keys = format!("Enter {} · Esc {}", tr("done"), tr("cancel"));
    let inner = dialog(f, app, area, PROMPT_SIZE, p.title(app), &keys, th.dim());
    let line = Rect { height: 1, ..inner };
    // (a password is typed unseen: a dot for each letter)
    let dots = p.ask.masked().then(|| pick::Field {
        text: "•".repeat(p.field.text.chars().count()),
        ..p.field.clone()
    });
    field(
        f,
        app,
        line,
        Span::styled("› ", th.accent()),
        dots.as_ref().unwrap_or(&p.field),
        true,
    );
    // what it says under the line, as much as there is room for, scrolled (PgUp PgDn)
    let (text, rows, room) = prompt_said(app, p);
    let style = if p.error.is_some() {
        th.error()
    } else {
        th.dim()
    };
    let at = app.prompt_scroll(&text, rows.len(), room);
    let under = inset(inner, 1);
    for (k, text) in rows.iter().skip(at).take(room).enumerate() {
        row(f, under, k, Line::styled(text.clone(), style));
    }
    // (where there is more than the room: the scroll bar the pages have)
    if rows.len() > room {
        // (as many places as the text can be scrolled to: one more than rows out of sight)
        let mut st = ScrollbarState::new(rows.len() - room + 1)
            .viewport_content_length(room)
            .position(at);
        let bar = Scrollbar::new(ScrollbarOrientation::VerticalRight)
            .symbols(ratatui::symbols::scrollbar::VERTICAL)
            .begin_symbol(None)
            .end_symbol(None)
            .track_symbol(Some(" "))
            .style(th.dim());
        f.render_stateful_widget(
            bar,
            Rect {
                height: room as u16,
                ..under
            },
            &mut st,
        );
    }
}

/// The box of a prompt: as wide and as high as it is whatever it says (the line typed into,
/// and two rows under it).
const PROMPT_SIZE: (u16, u16) = (64, 5);

/// What a prompt says under its line — why the answer was not taken, else what to type —,
/// in the rows of its box on the screen as it is (a column kept for the scroll bar), and
/// how many of them are in sight at once.
pub(crate) fn prompt_said(app: &App, p: &pick::Prompt) -> (String, Vec<String>, usize) {
    let text = p.error.clone().unwrap_or_else(|| p.hint(app));
    let (w, h) = app.size;
    // (as `dialog` makes the box, and the row of the line typed into)
    let width = w.saturating_sub(4).min(PROMPT_SIZE.0).saturating_sub(4);
    let height = PROMPT_SIZE.1.min(h.saturating_sub(2)).max(3);
    let room = height.saturating_sub(3).max(1) as usize;
    let rows = wrap_rows(&text, width.saturating_sub(1).max(1) as usize);
    (text, rows, room)
}

/// The question before a file or folder goes to the trash, in the window's words.
fn confirm(f: &mut Frame, app: &App, area: Rect, rel: &std::path::Path) {
    let th = app.theme;
    let text = vec![
        Line::raw(tr("Move “{}” to the vault's trash?").replace("{}", &rel_str(rel))),
        Line::raw(""),
        Line::from(vec![
            Span::styled("y", th.accent().patch(th.bold())),
            Span::raw(format!(" {}    ", tr("Delete"))),
            Span::styled("n", th.accent().patch(th.bold())),
            Span::raw(format!(" {}", tr("Cancel"))),
        ]),
    ];
    // (as high as its words wrap to, a row to spare)
    let inner_w = area
        .width
        .saturating_sub(4)
        .min(64)
        .saturating_sub(4)
        .max(1) as usize;
    let rows: usize = text
        .iter()
        .map(|l| l.width().div_ceil(inner_w).max(1))
        .sum();
    let inner = dialog(
        f,
        app,
        area,
        (64, rows as u16 + 2 + (rows > 3) as u16),
        "Delete file",
        "",
        th.error(),
    );
    f.render_widget(
        Paragraph::new(text).wrap(ratatui::widgets::Wrap { trim: false }),
        inner,
    );
}

/// `line` with the byte ranges `marks` of its text (in their order) marked, the one that is
/// `true` as the match moved to. A character as it is seen (`read::glyphs`: an emoji of
/// several joined, a letter with its accents) is marked whole where a part of it is found:
/// cut into two styles it would be drawn as two signs, wider than the row was made for.
fn mark_ranges(
    line: &Line<'static>,
    marks: &[(usize, usize, bool)],
    mark: Style,
    current: Style,
) -> Line<'static> {
    let mut out = vec![];
    let mut at = 0;
    let mut remaining = marks;
    for sp in &line.spans {
        let text = sp.content.as_ref();
        let end = at + text.len();
        while remaining.first().is_some_and(|m| m.1 <= at) {
            remaining = &remaining[1..];
        }
        let marks = &remaining[..remaining.partition_point(|m| m.0 < end)];
        // (plain letters are each their own: nothing to look up)
        let glyphs = if text.is_ascii() || marks.is_empty() {
            vec![]
        } else {
            crate::read::glyphs(text)
        };
        // the byte `x` of the span, or where the character it is inside of starts or ends
        let whole = |x: usize, up: bool| match glyphs.get(glyphs.partition_point(|g| g.b <= x)) {
            Some(g) if g.a < x => {
                if up {
                    g.b
                } else {
                    g.a
                }
            }
            _ => x,
        };
        // what is marked of this span; two matches in one character are one mark
        let mut mine: Vec<(usize, usize, bool)> = vec![];
        for &(a, b, cur) in marks {
            let (a, b) = (a.max(at).min(end) - at, b.max(at).min(end) - at);
            if a >= b || !text.is_char_boundary(a) || !text.is_char_boundary(b) {
                continue;
            }
            let (a, b) = (whole(a, false), whole(b, true));
            match mine.last_mut() {
                Some(m) if a < m.1 => *m = (m.0, m.1.max(b), m.2 || cur),
                _ => mine.push((a, b, cur)),
            }
        }
        let mut from = 0;
        for (a, b, cur) in mine {
            out.push(Span::styled(text[from..a].to_string(), sp.style));
            out.push(Span::styled(
                text[a..b].to_string(),
                sp.style.patch(if cur { current } else { mark }),
            ));
            from = b;
        }
        out.push(Span::styled(text[from..].to_string(), sp.style));
        at = end;
    }
    Line::from(out).style(line.style)
}

/// A base in its tab: the view as a table, its headings in sight while the rows scroll, and
/// which of its columns are shown.
fn base_tab(f: &mut Frame, app: &App, r: Rect) {
    let th = app.theme;
    let c = content(r);
    let Some(s) = app.base_shown_in(c.width as usize, c.height as usize) else {
        return;
    };
    let mut lines: Vec<Line> = s.frame.head[..s.head].to_vec();
    lines.extend(s.frame.lines(
        &s.made,
        th,
        s.view.top,
        s.view.top + s.body,
        Some(s.view.sel),
    ));
    f.render_widget(Paragraph::new(lines), c);
    // the last row: the rows, and the columns shown where not all are
    let (first, last, n) = s.frame.cols;
    let rows = s.made.layout.rows();
    let mut info = format!(
        "{rows} {}",
        tr(if rows == 1 { "result" } else { "results" })
    );
    if n > 0 && (first > 0 || last < n) {
        info.push_str(&format!(
            "  ·  {} {}–{} / {n}  (h l)",
            tr("columns"),
            first + 1,
            last
        ));
    }
    if s.made.layout.lines() > s.body {
        info.push_str(&format!("  ·  {} {}", tr("row"), s.view.sel + 1));
    }
    if s.footer {
        f.render_widget(
            Line::styled(cut(&info, c.width as usize), th.dim()),
            Rect {
                y: c.bottom() - 1,
                height: 1,
                ..c
            },
        );
    }
}

/// The file recovery: the notes with snapshots (or the snapshots of the one opened) on the
/// left, the snapshot selected on the right (or what changed against the note).
fn recovery(f: &mut Frame, app: &App, r: Rect) {
    use notes_core::snapshots::snap_labels;
    let th = app.theme;
    let Some(rec) = &app.recovery else { return };
    let c = content(r);
    let title = Line::from(vec![
        Span::styled(tr("File recovery"), th.heading(2)),
        Span::styled(
            format!(
                "   {}",
                tr("Esc closes · Enter opens · h back · r restore · y copy · D changes")
            ),
            th.dim(),
        ),
    ]);
    f.render_widget(title, Rect { height: 1, ..c });
    let body = inset(c, 2);
    if rec.files.is_empty() {
        f.render_widget(
            Paragraph::new(tr("No snapshots yet. They are taken while you edit notes."))
                .style(th.dim())
                .wrap(ratatui::widgets::Wrap { trim: true }),
            body,
        );
        return;
    }
    let (list, view) = recovery_panes(r);
    let lw = list.width;
    let h = list.height as usize;
    // the list: the files, or the snapshots of the one opened under its name
    let (names, sel, head): (Vec<String>, usize, Option<String>) = match &rec.snaps {
        // (a line of its own for each, also for two of one minute or one second: `snap_labels`)
        Some(snaps) => (
            snap_labels(&snaps.iter().map(|(ts, _)| *ts).collect::<Vec<_>>()),
            rec.snap,
            rec.entry().map(|e| e.label.clone()),
        ),
        None => (
            rec.files.iter().map(|e| e.label.clone()).collect(),
            rec.file,
            None,
        ),
    };
    let mut top = 0;
    let mut y = list;
    if let Some(hd) = head {
        f.render_widget(
            Line::styled(cut(&format!("‹ {hd}"), lw as usize), th.bold()),
            Rect { height: 1, ..list },
        );
        y = inset(list, 1);
    }
    let rows = y.height as usize;
    if sel >= rows {
        top = sel + 1 - rows;
    }
    for (k, n) in names.iter().enumerate().skip(top).take(rows.min(h)) {
        let line = Line::raw(cut(n, lw as usize));
        row(
            f,
            y,
            k - top,
            if k == sel {
                line.style(if app.focus == Focus::Main {
                    th.selected()
                } else {
                    th.selected_idle()
                })
            } else {
                line
            },
        );
    }
    if names.is_empty() {
        f.render_widget(
            Line::styled(tr("No snapshots."), th.dim()),
            Rect { height: 1, ..y },
        );
    }
    // the snapshot, or what to do
    let Some(rows) = app.recovery_rows(view.width as usize) else {
        let hint = if rec.snaps.is_none() {
            tr("Enter shows the snapshots of the file.")
        } else {
            tr("Choose a snapshot on the left.")
        };
        f.render_widget(
            Paragraph::new(hint)
                .style(th.dim())
                .wrap(ratatui::widgets::Wrap { trim: true }),
            view,
        );
        return;
    };
    // (the rows are as wide as the view already: what is scrolled by is what is seen, and
    // no row of a long snapshot is counted in a number too small for it)
    let top = rec
        .scroll
        .min(rows.len().saturating_sub(view.height as usize));
    let end = rows.len().min(top + view.height as usize);
    f.render_widget(Paragraph::new(rows[top..end].to_vec()), view);
}

/// Where the file recovery shows its list and the snapshot, in the note's place `main`.
pub(crate) fn recovery_panes(main: Rect) -> (Rect, Rect) {
    let body = inset(content(main), 2);
    let lw = (body.width / 3).clamp(16.min(body.width), 40);
    let [list, _, view] = Layout::horizontal([
        Constraint::Length(lw),
        Constraint::Length(1),
        Constraint::Min(1),
    ])
    .areas(body);
    (list, view)
}

/// What the file recovery shows of a snapshot, in rows of `w` columns at most (a long line
/// goes on in the next rows): its `text`, or why it cannot be read; with `now`, what stands
/// where it would be restored to, the lines of the two against each other. Both are shown
/// with their lines ending alike (a snapshot holds the bytes of its file, `\r\n` and all;
/// a note is held with `\n`): only what is shown, the snapshot is restored and copied as
/// it is.
pub(crate) fn recovery_rows(
    app: &App,
    text: &Result<String, String>,
    now: Option<&Now>,
    w: usize,
) -> Vec<Line<'static>> {
    use notes_core::md::{Eol, unify};
    use notes_core::snapshots::{Diff, fmt_ts, line_diff};
    let th = app.theme;
    let Some(rec) = &app.recovery else {
        return vec![];
    };
    let mut rows: Vec<Line<'static>> = vec![];
    let seen =
        |c: char| !c.is_whitespace() && unicode_width::UnicodeWidthChar::width(c).unwrap_or(0) > 0;
    let mut put = |mark: &str, text: &str, style: Style| {
        let shown: String = text
            .replace('\t', "    ")
            .chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect();
        let blank = " ".repeat(mark.width());
        for (i, row) in wrap_rows(&shown, w.saturating_sub(mark.width()))
            .into_iter()
            .enumerate()
        {
            let row = format!("{}{row}", if i == 0 { mark } else { &blank });
            rows.push(Line::styled(row, style));
        }
    };
    let plain = Style::default();
    if let Some(e) = rec.entry().filter(|e| e.legacy) {
        let to = rec
            .dest()
            .map_or_else(|| tr("Choose a file…").to_string(), |d| rel_str(&d));
        put(
            "",
            tr(
                "An earlier version kept these snapshots under a name that more than one file can have. Choose the file to restore.",
            ),
            th.dim(),
        );
        put(
            "",
            &format!(
                "{} {to}  ({} {})",
                tr("Restore to"),
                e.dests.len(),
                tr("files")
            ),
            plain,
        );
        put("", "", plain);
    }
    let t = match text {
        Ok(t) => unify(t, Eol::Lf),
        Err(e) => {
            // (what there is to see of it: that it cannot be read. It is restored nowhere.)
            let ts = rec.snapshot().map_or(0, |s| s.0);
            put(
                "",
                &format!(
                    "{} ({e})",
                    tr("“{}” could not be read, so nothing was changed.")
                        .replace("{}", &fmt_ts(ts))
                ),
                th.error(),
            );
            return rows;
        }
    };
    // A snapshot with nothing in it to see (an empty one, one of blanks and line breaks):
    // said in a row of its own, before its lines.
    let nothing = (!t.chars().any(seen)).then(|| {
        tr(if t.is_empty() {
            "The snapshot is empty."
        } else {
            "The snapshot has no text that can be seen."
        })
    });
    let dest = rec.dest().map(|d| rel_str(&d)).unwrap_or_default();
    let now_of = now;
    match now {
        Some(Now::Note(now) | Now::Text(now)) => {
            // (a note as it is held; a base, a canvas, any other file as it is)
            let legend = if matches!(now_of, Some(Now::Note(_))) {
                "− only in the snapshot   + only in the note now"
            } else {
                "− only in the snapshot   + only in the file now"
            };
            let now = unify(now, Eol::Lf);
            put("", tr(legend), th.dim());
            if let Some(said) = nothing {
                put("", said, th.dim());
            }
            for (d, l) in line_diff(&t, &now) {
                match d {
                    Diff::Same => put("  ", l, plain),
                    Diff::Gone => put("− ", l, th.strike()),
                    Diff::Added => put("+ ", l, th.accent()),
                }
            }
            return rows;
        }
        // nothing stands there: all of the snapshot is what restoring it brings
        Some(Now::Missing) => {
            put(
                "",
                &tr("“{}” is not there now: restoring the snapshot brings it back.")
                    .replace("{}", &dest),
                th.dim(),
            );
            if let Some(said) = nothing {
                put("", said, th.dim());
            }
            t.split('\n').for_each(|l| put("− ", l, th.strike()));
            return rows;
        }
        // nothing to compare with is known: the snapshot as it is, and why
        Some(Now::Unreadable) => put(
            "",
            &tr("“{}” cannot be read now, so the snapshot is not compared with it.")
                .replace("{}", &dest),
            th.error(),
        ),
        Some(Now::Unchosen) => put(
            "",
            tr("Choose the file to restore to (r): then what changed is shown."),
            th.dim(),
        ),
        None => {}
    }
    if let Some(said) = nothing {
        put("", said, th.dim());
    }
    t.split('\n').for_each(|l| put("", l, plain));
    rows
}

/// `text` in rows of `w` columns at most, nothing of it left out: broken after a blank
/// where the row has one, else inside the word; never inside a character as it is seen
/// (a grapheme cluster: an emoji of several joined, a letter with its accents).
fn wrap_rows(text: &str, w: usize) -> Vec<String> {
    let w = w.max(1);
    let mut rows = vec![];
    // (`blank`: where `cur` goes on after its last blank)
    let (mut cur, mut width, mut blank) = (String::new(), 0, None::<usize>);
    for g in Span::raw(text).styled_graphemes(Style::default()) {
        let c = g.symbol;
        let cw = c.width();
        while width + cw > w && !cur.is_empty() {
            let rest = blank
                .take()
                .filter(|i| *i < cur.len())
                .map(|i| cur.split_off(i))
                .unwrap_or_default();
            rows.push(std::mem::replace(&mut cur, rest));
            width = cur.width();
        }
        cur.push_str(c);
        width += cw;
        if c == " " {
            blank = Some(cur.len());
        }
    }
    rows.push(cur);
    rows
}

/// The paragraphs of `text` that fit into `room` rows of `width` cells, the last of them
/// cut with a mark where the text is longer: what is left of the room is told back.
fn text_of(text: &str, width: usize, room: &mut usize) -> Vec<String> {
    let mut fit = vec![];
    for part in text.split('\n') {
        let rows = part.width().div_ceil(width).max(1);
        if rows <= *room {
            *room -= rows;
            fit.push(part.to_string());
            continue;
        }
        // (as much of it as the rows left hold, less the mark)
        let cells = (*room * width).saturating_sub(2);
        let mut cut: String = part
            .chars()
            .scan(0, |used, c| {
                *used += unicode_width::UnicodeWidthChar::width(c).unwrap_or(0);
                (*used <= cells).then_some(c)
            })
            .collect();
        cut.push('…');
        *room = 0;
        fit.push(cut);
        break;
    }
    fit
}

/// How many characters of what git said a question shows at most.
const GIT_PROBLEM_SHOWN: usize = 600;

/// A question to answer yes or no (`Question`), in the window's words.
fn question(f: &mut Frame, app: &App, area: Rect, q: &Question) {
    let th = app.theme;
    // (a third answer, where there is one: its key and what it does — before the way out,
    // or after it)
    let third = matches!(q, Question::GitConflicts { .. }).then_some(("a", "Abort merge"));
    let between = matches!(q, Question::GitIncoming).then_some(("s", "Show changes"));
    let mut border = th.error();
    let headline;
    let (title, text, yes, no) = match q {
        // what waits on the remote, as the repository stands: where a pull cannot begin,
        // what to do first is said, and there is no yes
        Question::GitIncoming => {
            let repo = app.core.git.as_ref().and_then(|git| git.state().repo());
            let (commits, files, clashes, upstream) = repo.and_then(|repo| Some((repo.upstream.as_ref()?, repo))).map_or((0, 0, 0, String::new()), |(upstream, repo)| (upstream.behind, repo.incoming.files().len(), repo.incoming.clashes(), upstream.name.clone()));
            let (head, more) = notes_core::git::incoming_said(commits, files, clashes, &upstream);
            let can = app.git_can_pull();
            let hint = if can { String::new() } else { format!("\n\n{}", tr("Commit your changes before you pull.")) };
            border = th.accent();
            headline = head;
            (headline.as_str(), format!("{more}{hint}"), if can { "Pull" } else { "" }, "Later")
        }
        Question::GitConflicts { .. } => {
            let can = app.git_agent_can_help();
            let said = app.core.git_conflicts().map(|conflicts| conflicts.said(app.core.git_help())).unwrap_or_default();
            ("Merge conflicts", said, if can { "Let the agent help" } else { "" }, "Settle them myself")
        }
        Question::RemoveProp(rel, key) => ("Remove property", tr("Remove the property “{}” of “{}”?").replacen("{}", key, 1).replacen("{}", &rel_str(rel), 1), "Remove", "Cancel"),
        Question::Restore { rel, ts, .. } => ("File recovery", tr("Put the snapshot of {} in place of “{}”? What the note holds now is replaced.").replacen("{}", &notes_core::snapshots::fmt_ts(*ts), 1).replacen("{}", &rel_str(rel), 1), "Restore", "Cancel"),
        Question::Purge(Some(name)) => ("Delete for good", tr("“{}” is deleted for good. This cannot be undone.").replace("{}", name), "Delete", "Cancel"),
        Question::Purge(None) => {
            let n = app.core.trash.len();
            let text = match n {
                0 => tr("The trash is empty.").to_string(),
                1 => tr("1 item in the trash is deleted for good. This cannot be undone.").to_string(),
                n => tr("{} items in the trash are deleted for good. This cannot be undone.").replace("{}", &n.to_string()),
            };
            ("Empty trash", text, if n == 0 { "" } else { "Delete" }, "Cancel")
        }
        Question::AbortMerge { .. } => ("Abort the merge?", tr("The files the merge changed go back to the last commit. What you edited in them since, to settle conflicts, is lost.").to_string(), "Abort merge", "Cancel"),
        // (what git said may be long: its start is shown, all of it goes to the agent)
        Question::GitProblem { title, detail } => {
            let shown = match detail.char_indices().nth(GIT_PROBLEM_SHOWN) {
                Some((at, _)) => format!("{}…", &detail[..at]),
                None => detail.clone(),
            };
            let ready = app.core.agent.as_ref().is_some_and(|agent| agent.ready());
            let hint = if ready { String::new() } else { format!("\n\n{}", tr("The agent is not set up: its endpoint is set in the settings (AI agent).")) };
            (title.as_str(), format!("{shown}{hint}"), if ready { "Start chat" } else { "" }, "Close")
        }
    };
    // (a text of several paragraphs: a line each. What is asked for is the answers: they
    // have a row of their own at the foot of the window, and what is said above them is
    // cut to the rows that are left — by how much of it there is, and by where it is drawn)
    let width = area
        .width
        .saturating_sub(4)
        .min(64)
        .saturating_sub(4)
        .max(1) as usize;
    let mut room = usize::from(area.height.saturating_sub(8)).max(1);
    let text: Vec<Line> = text_of(&text, width, &mut room)
        .into_iter()
        .map(Line::raw)
        .collect();
    // (a question with no yes to it: only the way out is named)
    let mut keys = if yes.is_empty() {
        vec![]
    } else {
        vec![
            Span::styled("y", th.accent().patch(th.bold())),
            Span::raw(format!(" {}    ", tr(yes))),
        ]
    };
    if let Some((key, does)) = between {
        keys.extend([
            Span::styled(key, th.accent().patch(th.bold())),
            Span::raw(format!(" {}    ", tr(does))),
        ]);
    }
    keys.extend([
        Span::styled("n", th.accent().patch(th.bold())),
        Span::raw(format!(" {}", tr(no))),
    ]);
    if let Some((key, does)) = third {
        keys.extend([
            Span::raw("    "),
            Span::styled(key, th.accent().patch(th.bold())),
            Span::raw(format!(" {}", tr(does))),
        ]);
    }
    // (rows for what is said — words may wrap sooner than their width says: counted
    // generously, and clipped where it is still too much — a blank row, the answers)
    let rows: usize = text
        .iter()
        .map(|l| (l.width() + width / 3).div_ceil(width).max(1))
        .sum();
    let inner = dialog(
        f,
        app,
        area,
        (64, rows as u16 + 2 + 2 + (rows > 3) as u16),
        title,
        "",
        border,
    );
    let above = Rect {
        height: inner.height.saturating_sub(2),
        ..inner
    };
    let answers = Rect {
        y: inner.y + inner.height.saturating_sub(1),
        height: inner.height.min(1),
        ..inner
    };
    f.render_widget(
        Paragraph::new(text).wrap(ratatui::widgets::Wrap { trim: false }),
        above,
    );
    f.render_widget(Paragraph::new(Line::from(keys)), answers);
}

fn pad(s: &str, w: usize) -> String {
    format!("{s}{}", " ".repeat(w.saturating_sub(s.width())))
}

#[cfg(test)]
mod near_tests {
    /// Lower case of the same length is not the same bytes: what was found there may stand
    /// inside a character of the line (`İ` grows by a byte, `Ω` shrinks by one).
    #[test]
    fn a_line_whose_lower_case_shifts_bytes_is_shown_whole() {
        assert_eq!(super::near("İ ö Ω", "ö", 3), "İ ö Ω");
        assert_eq!(super::near("one two three four", "four", 10), "… four");
    }
}
