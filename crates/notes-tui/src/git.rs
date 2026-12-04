//! Git in the terminal: the panel of the right sidebar (`RightView::Git`) that says where
//! the repository of the vault stands and lists its changed files, as the window's does.
//! What it shows is the plain data the core holds of the repository
//! (`notes_core::git::State`); nothing here asks git anything.
//!
//! The list may be a long one (every file of a vault that was never committed): it is not
//! made as rows first, as the other lists of the sidebars are. The lines in sight are made
//! from the row each is (`Changes::row`), when they are drawn.
use crate::app::{App, Go, RightView};
use crate::draw;
use notes_core::git::{Commit, FileChange, Kind, Row, State, Tone};
use notes_core::i18n::tr;
use notes_core::paths::rel_str;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};
use unicode_width::UnicodeWidthStr;

/// Whether the right sidebar's view `view` is one of git's, whose lists are not made as
/// rows first: the lines in sight are made when they are drawn (`draw`), and the selection
/// is counted and followed from what the list holds (`App::git_entries`, `git_go`, `git_pick`).
pub fn lists(view: RightView) -> bool {
    matches!(view, RightView::Git | RightView::History)
}

/// The history panel: the commits that changed the file shown, the newest first — each its
/// first line, and under it when it was made, by whom, and its short name — with the file's
/// changes that are not committed above them, and what reads on below. What is read of the
/// history is asked for where the panel is in sight (`App::tick`).
struct History<'a> {
    /// the lines above the list: the file's name, and what there is to say in place of a
    /// list or about it
    head: Vec<(Tone, String)>,
    /// the file shown; none: there is no list
    rel: Option<std::path::PathBuf>,
    /// the kind of the file's change that is not committed, where it has one
    uncommitted: Option<Kind>,
    commits: &'a [Commit],
    foot: Foot,
}

/// The line after the commits of a history.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Foot {
    None,
    /// a page is being read
    Reading,
    /// "Show more": an entry that reads the next page
    More,
}

/// What a line of the list of a history is.
enum Part<'a> {
    Uncommitted(Kind),
    /// a commit: its first line, or (`true`) the one under it
    Commit(&'a Commit, bool),
    Foot(Foot),
}

impl History<'_> {
    fn first(&self) -> usize {
        usize::from(self.uncommitted.is_some())
    }

    /// How many entries the list has that the selection moves over: the changes that are
    /// not committed, the commits, and "Show more".
    fn entries(&self) -> usize {
        self.first() + self.commits.len() + usize::from(self.foot == Foot::More)
    }

    /// How many lines the list has: a commit takes two.
    fn lines(&self) -> usize {
        self.first() + 2 * self.commits.len() + usize::from(self.foot != Foot::None)
    }

    /// The line the entry `nth` begins in.
    fn line_of(&self, nth: usize) -> usize {
        if nth < self.first() { nth } else { self.first() + 2 * (nth - self.first()) }
    }

    /// What the line `k` of the list is, and which entry it belongs to (none: to no entry).
    fn part(&self, k: usize) -> Option<(Part<'_>, Option<usize>)> {
        let first = self.first();
        match (self.uncommitted, k.checked_sub(first)) {
            (Some(kind), None) => Some((Part::Uncommitted(kind), Some(0))),
            (_, Some(k)) if k / 2 < self.commits.len() => Some((Part::Commit(&self.commits[k / 2], k % 2 == 1), Some(first + k / 2))),
            (_, Some(k)) if k == 2 * self.commits.len() && self.foot != Foot::None => Some((Part::Foot(self.foot), (self.foot == Foot::More).then_some(first + self.commits.len()))),
            _ => None,
        }
    }

    /// Where the entry `nth` leads.
    fn go(&self, nth: usize) -> Option<Go> {
        let rel = self.rel.clone()?;
        match self.part(self.line_of(nth))?.0 {
            Part::Uncommitted(_) => Some(Go::Uncommitted(rel)),
            Part::Commit(commit, _) => Some(Go::Commit(rel, commit.id.clone())),
            Part::Foot(Foot::More) => Some(Go::MoreHistory),
            Part::Foot(_) => None,
        }
    }

    /// The first line in sight in a list of `h` lines with the entry `sel` selected (a
    /// commit with the line under it).
    fn top(&self, sel: usize, h: usize) -> usize {
        let all = self.head.len() + self.lines();
        let at = if self.entries() == 0 { 0 } else { self.head.len() + self.line_of(sel) };
        (at + 3).saturating_sub(h).min(all.saturating_sub(h))
    }
}

/// What Enter or a click on a changed file of the panel does. (G7 shows the file's diff
/// here; until then the file is opened, and one that is gone has nothing to open.)
fn open_change(change: &FileChange) -> Option<Go> {
    (change.kind != Kind::Deleted).then(|| Go::Open(change.rel.clone()))
}

impl App {
    /// What Enter or a click on a commit of a file's history does. (G7 shows what the commit
    /// changed in the file here; until then there is nothing to open.)
    pub(crate) fn open_commit(&mut self, _rel: &std::path::Path, _id: &str) {}

    /// What Enter or a click on the changes of a file that are not committed does. (G7
    /// shows them here, against the last commit.)
    pub(crate) fn open_uncommitted(&mut self, _rel: &std::path::Path) {}

    /// The history panel as it is laid out in `w` columns (`History`).
    fn history(&self, w: usize) -> History<'_> {
        let state = self.git_state();
        let mut shown = History { head: vec![], rel: None, uncommitted: None, commits: &[], foot: Foot::None };
        let mut say = |tone, text: &str| shown.head.extend(draw::wrap_words(text, w).into_iter().map(|line| (tone, line)));
        let Some(repo) = state.repo() else {
            state.summary().iter().for_each(|(tone, text)| say(*tone, text));
            return shown;
        };
        let Some(rel) = self.core.ws.current() else {
            say(Tone::Muted, tr("No file is shown."));
            return shown;
        };
        say(Tone::Title, &rel.file_name().unwrap_or_default().to_string_lossy());
        let log = self.core.git_log().filter(|log| log.rel == rel);
        match log {
            None => say(Tone::Muted, tr("Reading the history…")),
            Some(log) => {
                if let Some(notes_core::git::Problem::Other(why)) = &log.problem {
                    say(Tone::Warn, why);
                }
                match (log.commits.is_empty(), log.reading) {
                    (true, true) => say(Tone::Muted, tr("Reading the history…")),
                    (true, false) if log.problem.is_none() => say(Tone::Muted, tr("This file is not committed yet.")),
                    _ => {}
                }
            }
        }
        shown.uncommitted = repo.changes.kind(&rel);
        if let Some(log) = log.filter(|log| !log.commits.is_empty()) {
            shown.commits = &log.commits;
            shown.foot = if log.reading { Foot::Reading } else if log.more { Foot::More } else { Foot::None };
        }
        shown.rel = Some(rel);
        shown
    }

    fn git_state(&self) -> &State {
        self.core.git.as_ref().map_or(&State::Unknown, |git| git.state())
    }

    /// How many entries the list of git's view that is shown has: what its selection moves
    /// over (the changed files; the commits of the history and what stands with them).
    pub fn git_entries(&self) -> usize {
        match self.right_view {
            RightView::History => self.history(usize::MAX).entries(),
            _ => self.git_state().repo().map_or(0, |repo| repo.changes.files().len()),
        }
    }

    /// Where the entry `nth` of that list leads.
    pub fn git_go(&self, nth: usize) -> Option<Go> {
        match self.right_view {
            RightView::History => self.history(usize::MAX).go(nth),
            _ => open_change(self.git_state().repo()?.changes.nth(nth)?),
        }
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

    /// The entry of the list of git's view that is shown in `list`, at the row `y` of the
    /// screen (a click).
    pub fn git_pick(&self, list: Rect, y: u16) -> Option<usize> {
        if !(list.y..list.bottom()).contains(&y) {
            return None;
        }
        let sel = self.right_sel.min(self.git_entries().saturating_sub(1));
        if self.right_view == RightView::History {
            let shown = self.history(list.width as usize);
            let k = (shown.top(sel, list.height as usize) + (y - list.y) as usize).checked_sub(shown.head.len())?;
            return shown.part(k)?.1;
        }
        let (head, _, top) = self.git_lines(sel, list.width as usize, list.height as usize);
        let k = (top + (y - list.y) as usize).checked_sub(head.len())?;
        match self.git_state().repo()?.changes.row(k)? {
            Row::File { nth, .. } => Some(nth),
            Row::Group { .. } => None,
        }
    }
}

/// How a line that says something of the repository is shown.
fn said(app: &App, tone: Tone) -> ratatui::style::Style {
    let th = app.theme;
    match tone {
        Tone::Title => th.bold(),
        Tone::Muted => th.dim(),
        Tone::Warn => th.git(Kind::Conflicted).patch(th.bold()),
    }
}

/// The history panel in `list` (`History`): of its list, the lines in sight alone.
fn draw_history(f: &mut Frame, app: &App, list: Rect, focused: bool) {
    let th = app.theme;
    let (h, w) = (list.height as usize, list.width as usize);
    let shown = app.history(w);
    let sel = app.right_sel.min(shown.entries().saturating_sub(1));
    let (top, all) = (shown.top(sel, h), shown.head.len() + shown.lines());
    for k in top..all.min(top + h) {
        let (line, entry) = match shown.head.get(k) {
            Some((tone, text)) => (Line::styled(text.clone(), said(app, *tone)), None),
            None => match shown.part(k - shown.head.len()) {
                Some((Part::Uncommitted(kind), entry)) => (Line::styled(draw::cut(&format!("{} {}", kind.letter(), tr("Uncommitted changes")), w), th.git(kind)), entry),
                Some((Part::Commit(commit, false), entry)) => (Line::raw(draw::cut(&commit.summary, w)), entry),
                // (the line under it is not marked with it: it is told by its place)
                Some((Part::Commit(commit, true), _)) => (Line::styled(draw::cut(&format!("  {}  {}  {}", commit.date(), commit.author, commit.short), w), th.dim()), None),
                Some((Part::Foot(Foot::More), entry)) => (Line::styled(tr("Show more").to_string(), th.accent()), entry),
                Some((Part::Foot(_), _)) => (Line::styled(draw::cut(tr("Reading the history…"), w), th.dim()), None),
                None => (Line::default(), None),
            },
        };
        let line = if entry == Some(sel) && shown.entries() > 0 { line.style(if focused { th.selected() } else { th.selected_idle() }) } else { line };
        draw::row(f, list, k - top, line);
    }
}

/// The view of git's that is shown, in `list`. The git panel: the branch and how it
/// stands, then the changed files by their groups, each with the letter of its change and
/// its name in the colour of the change (`Theme::git`), and the folder it is in at the
/// right, dim.
pub fn draw(f: &mut Frame, app: &App, list: Rect, focused: bool) {
    if app.right_view == RightView::History {
        return draw_history(f, app, list, focused);
    }
    let th = app.theme;
    let (h, w) = (list.height as usize, list.width as usize);
    let sel = app.right_sel.min(app.git_entries().saturating_sub(1));
    let (head, all, top) = app.git_lines(sel, w, h);
    let changes = app.git_state().repo().map(|repo| &repo.changes);
    for k in top..all.min(top + h) {
        let line = match head.get(k) {
            Some((tone, text)) => Line::styled(text.clone(), said(app, *tone)),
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
