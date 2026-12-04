//! Git in the terminal: the panel of the right sidebar (`RightView::Git`) that says where
//! the repository of the vault stands and lists its changed files, as the window's does.
//! What it shows is the plain data the core holds of the repository
//! (`notes_core::git::State`); nothing here asks git anything.
//!
//! The list may be a long one (every file of a vault that was never committed): it is not
//! made as rows first, as the other lists of the sidebars are. The lines in sight are made
//! from the row each is (`Changes::row`), when they are drawn.
use crate::app::{App, Go};
use crate::draw;
use notes_core::git::{FileChange, Kind, Row, State, Tone};
use notes_core::i18n::tr;
use notes_core::paths::rel_str;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};
use unicode_width::UnicodeWidthStr;

/// What Enter or a click on a changed file of the panel does. (G7 shows the file's diff
/// here; until then the file is opened, and one that is gone has nothing to open.)
fn open_change(change: &FileChange) -> Option<Go> {
    (change.kind != Kind::Deleted).then(|| Go::Open(change.rel.clone()))
}

impl App {
    fn git_state(&self) -> &State {
        self.core.git.as_ref().map_or(&State::Unknown, |git| git.state())
    }

    /// How many changed files the panel lists: what its selection moves over.
    pub fn git_files(&self) -> usize {
        self.git_state().repo().map_or(0, |repo| repo.changes.files().len())
    }

    /// Where the changed file listed as number `nth` leads.
    pub fn git_go(&self, nth: usize) -> Option<Go> {
        open_change(self.git_state().repo()?.changes.nth(nth)?)
    }

    /// The lines of the panel before its list (`State::summary`, wrapped at `w` columns,
    /// and an empty one where a list follows), how many lines it has in all, and the first
    /// in sight in a list of `h` lines with the file `sel` selected.
    fn git_lines(&self, sel: usize, w: usize, h: usize) -> (Vec<(Tone, String)>, usize, usize) {
        let state = self.git_state();
        let mut head: Vec<(Tone, String)> = state.summary().into_iter().flat_map(|(tone, text)| draw::wrap_words(&text, w).into_iter().map(move |line| (tone, line))).collect();
        let (rows, at) = match state.repo().filter(|repo| !repo.changes.is_empty()) {
            Some(repo) => {
                head.push((Tone::Muted, String::new()));
                (repo.changes.rows(), head.len() + repo.changes.row_of(sel))
            }
            None => (0, 0),
        };
        let all = head.len() + rows;
        (head, all, (at + 2).saturating_sub(h).min(all.saturating_sub(h)))
    }

    /// The changed file of the panel, shown in `list`, at the row `y` of the screen (a click).
    pub fn git_pick(&self, list: Rect, y: u16) -> Option<usize> {
        if !(list.y..list.bottom()).contains(&y) {
            return None;
        }
        let sel = self.right_sel.min(self.git_files().saturating_sub(1));
        let (head, _, top) = self.git_lines(sel, list.width as usize, list.height as usize);
        let k = (top + (y - list.y) as usize).checked_sub(head.len())?;
        match self.git_state().repo()?.changes.row(k)? {
            Row::File { nth, .. } => Some(nth),
            Row::Group { .. } => None,
        }
    }
}

/// The git panel in `list`: the branch and how it stands, then the changed files by their
/// groups, each with the letter of its change and its name in the colour of the change
/// (`Theme::git`), and the folder it is in at the right, dim.
pub fn draw(f: &mut Frame, app: &App, list: Rect, focused: bool) {
    let th = app.theme;
    let (h, w) = (list.height as usize, list.width as usize);
    let sel = app.right_sel.min(app.git_files().saturating_sub(1));
    let (head, all, top) = app.git_lines(sel, w, h);
    let changes = app.git_state().repo().map(|repo| &repo.changes);
    for k in top..all.min(top + h) {
        let line = match head.get(k) {
            Some((tone, text)) => Line::styled(
                text.clone(),
                match tone {
                    Tone::Title => th.bold(),
                    Tone::Muted => th.dim(),
                    Tone::Warn => th.git(Kind::Conflicted).patch(th.bold()),
                },
            ),
            None => match changes.and_then(|c| c.row(k - head.len())) {
                Some(Row::Group { title, count }) => Line::from(vec![Span::styled(tr(title).to_string(), th.bold()), Span::styled(format!("  {count}"), th.dim())]),
                Some(Row::File { change, nth }) => {
                    let line = file_line(app, change, w);
                    if nth == sel { line.style(if focused { th.selected() } else { th.selected_idle() }) } else { line }
                }
                None => Line::default(),
            },
        };
        draw::row(f, list, k - top, line);
    }
}

/// `s` in `w` columns, cut at its start with an ellipsis where it is longer; nothing where
/// not even one letter of it fits.
fn cut_start(s: &str, w: usize) -> String {
    if s.width() <= w {
        return s.to_string();
    }
    let (mut end, mut wide) = (vec![], 1);
    for c in s.chars().rev() {
        wide += unicode_width::UnicodeWidthChar::width(c).unwrap_or(0);
        if wide > w {
            break;
        }
        end.push(c);
    }
    if end.is_empty() { String::new() } else { std::iter::once('…').chain(end.into_iter().rev()).collect() }
}

/// A changed file in `w` columns: its letter and name, and its folder at the right, cut at
/// its start where there is no room for all of it.
fn file_line(app: &App, change: &FileChange, w: usize) -> Line<'static> {
    let th = app.theme;
    let style = th.git(change.kind);
    let name = change.rel.file_name().unwrap_or_default().to_string_lossy();
    let folder = change.rel.parent().map(rel_str).unwrap_or_default();
    // (two files of one name are told apart by their folders: where the row is too narrow
    // for all of it, the name leaves the folder a third of the row, and the folder is cut
    // at its start, the end being what differs)
    let folder = cut_start(&folder, w.saturating_sub(4 + name.width()).max(w / 3));
    let name = draw::cut(&name, w.saturating_sub(2 + if folder.is_empty() { 0 } else { folder.width() + 2 }));
    let mut spans = vec![Span::styled(format!("{} ", change.kind.letter()), style), Span::styled(name, style)];
    if !folder.is_empty() {
        let pad = w.saturating_sub(spans.iter().map(|s| s.content.width()).sum::<usize>() + folder.width());
        spans.push(Span::raw(" ".repeat(pad)));
        spans.push(Span::styled(folder, th.dim()));
    }
    Line::from(spans)
}
