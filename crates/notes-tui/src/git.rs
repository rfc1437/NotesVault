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
use notes_core::git::{
    Commit, DiffLine, DiffOf, DiffPair, DiffRow, FileChange, IncomingFile, Kind, Mark, Repo, Row,
    Side, State, Tone,
};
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
        if nth < self.first() {
            nth
        } else {
            self.first() + 2 * (nth - self.first())
        }
    }

    /// What the line `k` of the list is, and which entry it belongs to (none: to no entry).
    fn part(&self, k: usize) -> Option<(Part<'_>, Option<usize>)> {
        let first = self.first();
        match (self.uncommitted, k.checked_sub(first)) {
            (Some(kind), None) => Some((Part::Uncommitted(kind), Some(0))),
            (_, Some(k)) if k / 2 < self.commits.len() => Some((
                Part::Commit(&self.commits[k / 2], k % 2 == 1),
                Some(first + k / 2),
            )),
            (_, Some(k)) if k == 2 * self.commits.len() && self.foot != Foot::None => Some((
                Part::Foot(self.foot),
                (self.foot == Foot::More).then_some(first + self.commits.len()),
            )),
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
        let at = if self.entries() == 0 {
            0
        } else {
            self.head.len() + self.line_of(sel)
        };
        (at + 3).saturating_sub(h).min(all.saturating_sub(h))
    }
}

/// What Enter or a click on a changed file of the panel does: its changes that are not
/// committed are shown, also those of a file that is gone.
fn open_change(change: &FileChange) -> Option<Go> {
    Some(Go::Uncommitted(change.rel.clone()))
}

/// What a pull would bring, as the panel lists it below the changes here: a group of the
/// files that are changed here too, then one of the others — a group without files has no
/// title. Its entries follow those of the changes here (`App::git_entries`).
struct Coming<'a> {
    groups: Vec<(&'static str, Vec<&'a IncomingFile>)>,
}

/// What a line of `Coming` is: the title of a group with how many files it has, or a file
/// with the number of its entry among those of `Coming`.
enum ComingRow<'a> {
    Group(&'static str, usize),
    File(&'a IncomingFile, usize),
}

impl<'a> Coming<'a> {
    fn of(repo: &'a Repo) -> Self {
        let (clashing, coming): (Vec<&IncomingFile>, Vec<&IncomingFile>) =
            repo.incoming.files().iter().partition(|file| file.clash);
        Coming {
            groups: [
                ("Changed here and on the remote", clashing),
                ("Incoming", coming),
            ]
            .into_iter()
            .filter(|(_, files)| !files.is_empty())
            .collect(),
        }
    }

    /// how many files: the entries it adds to the list
    fn len(&self) -> usize {
        self.groups.iter().map(|(_, files)| files.len()).sum()
    }

    /// how many lines: a title for every group, a line for every file
    fn lines(&self) -> usize {
        self.groups.iter().map(|(_, files)| files.len() + 1).sum()
    }

    fn nth(&self, mut nth: usize) -> Option<&'a IncomingFile> {
        for (_, files) in &self.groups {
            match files.get(nth) {
                Some(file) => return Some(file),
                None => nth -= files.len(),
            }
        }
        None
    }

    /// the line the entry `nth` is on
    fn line_of(&self, nth: usize) -> usize {
        let (mut line, mut left) = (0, nth);
        for (_, files) in &self.groups {
            if left < files.len() {
                return line + 1 + left;
            }
            (line, left) = (line + files.len() + 1, left - files.len());
        }
        line
    }

    fn row(&self, mut k: usize) -> Option<ComingRow<'a>> {
        let mut nth = 0;
        for (title, files) in &self.groups {
            match k {
                0 => return Some(ComingRow::Group(title, files.len())),
                _ if k <= files.len() => return Some(ComingRow::File(files[k - 1], nth + k - 1)),
                _ => (k, nth) = (k - files.len() - 1, nth + files.len()),
            }
        }
        None
    }
}

impl App {
    /// What Enter or a click on a commit of a file's history does: what the commit changed
    /// in the file is shown in a tab.
    pub(crate) fn open_commit(&mut self, rel: std::path::PathBuf, id: String, new_tab: bool) {
        self.run(notes_core::command::Command::Show {
            tab: notes_core::workspace::Tab::Diff { rel, rev: Some(id) },
            new_tab,
        });
    }

    /// What Enter or a click on the changes of a file that are not committed does: they
    /// are shown in a tab, against the last commit.
    pub(crate) fn open_uncommitted(&mut self, rel: std::path::PathBuf, new_tab: bool) {
        self.run(notes_core::command::Command::Show {
            tab: notes_core::workspace::Tab::Diff { rel, rev: None },
            new_tab,
        });
    }

    /// The history panel as it is laid out in `w` columns (`History`).
    fn history(&self, w: usize) -> History<'_> {
        let state = self.git_state();
        let mut shown = History {
            head: vec![],
            rel: None,
            uncommitted: None,
            commits: &[],
            foot: Foot::None,
        };
        let mut say = |tone, text: &str| {
            shown.head.extend(
                draw::wrap_words(text, w)
                    .into_iter()
                    .map(|line| (tone, line)),
            )
        };
        let Some(repo) = state.repo() else {
            state
                .summary(self.core.git_sync(), std::time::SystemTime::now())
                .iter()
                .for_each(|(tone, text)| say(*tone, text));
            return shown;
        };
        let Some(rel) = self.core.git_file() else {
            say(Tone::Muted, tr("No file is shown."));
            return shown;
        };
        say(
            Tone::Title,
            &rel.file_name().unwrap_or_default().to_string_lossy(),
        );
        let log = self.core.git_log().filter(|log| log.rel == rel);
        match log {
            None => say(Tone::Muted, tr("Reading the history…")),
            Some(log) => {
                if let Some(notes_core::git::Problem::Other(why)) = &log.problem {
                    say(Tone::Warn, why);
                }
                match (log.commits.is_empty(), log.reading) {
                    (true, true) => say(Tone::Muted, tr("Reading the history…")),
                    (true, false) if log.problem.is_none() => {
                        say(Tone::Muted, tr("This file is not committed yet."))
                    }
                    _ => {}
                }
            }
        }
        shown.uncommitted = repo.changes.kind(&rel);
        if let Some(log) = log.filter(|log| !log.commits.is_empty()) {
            shown.commits = &log.commits;
            shown.foot = if log.reading {
                Foot::Reading
            } else if log.more {
                Foot::More
            } else {
                Foot::None
            };
        }
        shown.rel = Some(rel);
        shown
    }

    /// What became of the thing number `n` that changed the repository: said in the status
    /// bar, the message of a commit that was made let go, and who makes the commits asked
    /// for where git does not know.
    pub(crate) fn git_took(&mut self, n: u64, outcome: notes_core::git::Outcome) {
        use crate::app::Overlay;
        use crate::pick::{Ask, Field, Prompt};
        use notes_core::git::Outcome;
        self.git_seen = n;
        match outcome {
            Outcome::Committed { short, note, .. } => {
                self.git_message.clear();
                self.git_suggested = None;
                let done = tr("Committed {}.").replace("{}", &short);
                self.note(note.map_or(done.clone(), |note| format!("{done} {note}")));
            }
            Outcome::NeedsIdentity { name, .. } => {
                self.overlay = Some(Overlay::Prompt(Prompt {
                    ask: Ask::GitName,
                    field: Field::new(&name),
                    error: None,
                }))
            }
            Outcome::Initialised => self.note(tr("The vault is a git repository now.").to_string()),
            Outcome::RemoteSet => self.note(tr("The remote is set.").to_string()),
            // the remote asks who is there: said, and asked of the user — the name, then
            // the password. A prompt that is left leaves what was said.
            Outcome::Failed(doing, problem @ notes_core::git::Problem::NeedsAuth { .. }) => {
                let notes_core::git::Problem::NeedsAuth { host, .. } = &problem else {
                    return;
                };
                self.msg = Some(crate::app::Msg {
                    text: format!(
                        "{} {}",
                        tr(notes_core::git::failure_title(doing)),
                        problem.text()
                    ),
                    error: true,
                    file: None,
                    until: None,
                    settings: false,
                });
                // (asked once nothing else is open: `App::tick`)
                self.git_sign_in_due = Some(host.clone());
            }
            // (a failure is told as an error, by the core)
            other => {
                if let Some(told) = other.told() {
                    self.note(told);
                }
            }
        }
        self.dirty = true;
    }

    fn git_state(&self) -> &State {
        self.core
            .git
            .as_ref()
            .map_or(&State::Unknown, |git| git.state())
    }

    /// How many entries the list of git's view that is shown has: what its selection moves
    /// over (the changed files; the commits of the history and what stands with them).
    pub fn git_entries(&self) -> usize {
        match self.right_view {
            RightView::History => self.history(usize::MAX).entries(),
            _ => self.git_state().repo().map_or(0, |repo| {
                repo.changes.files().len() + Coming::of(repo).len()
            }),
        }
    }

    /// The changed file that is selected in the git panel, where that is shown — none where
    /// what is selected is a file a pull would change (`Coming`), which is no change here.
    pub(crate) fn git_selected(&self) -> Option<std::path::PathBuf> {
        let changes = &self
            .git_state()
            .repo()
            .filter(|_| self.right_view == RightView::Git)?
            .changes;
        Some(
            changes
                .nth(self.right_sel.min(self.git_entries().saturating_sub(1)))?
                .rel
                .clone(),
        )
    }

    /// Where the entry `nth` of that list leads.
    pub fn git_go(&self, nth: usize) -> Option<Go> {
        if self.right_view == RightView::History {
            return self.history(usize::MAX).go(nth);
        }
        let repo = self.git_state().repo()?;
        match nth.checked_sub(repo.changes.files().len()) {
            None => open_change(repo.changes.nth(nth)?),
            // what a pull would bring to a file is shown in a tab (also of one the remote
            // added, or one deleted here)
            Some(nth) => Some(Go::Commit(
                Coming::of(repo).nth(nth)?.rel.clone(),
                repo.incoming_rev()?,
            )),
        }
    }

    /// What the status line says of the remote, before the vault's name: how many commits
    /// wait to be pulled (cyan; red where a file they change is changed here as well, and
    /// then `↕` without colours), else `⟳` while it is checked, else `!` where the last check
    /// failed (why, the Git panel says). None where there is nothing to say.
    pub(crate) fn sync_item(&self) -> Option<Span<'static>> {
        let th = self.theme;
        let repo = self.git_state().repo()?;
        let sync = self.core.git_sync();
        match repo.upstream.as_ref().map_or(0, |upstream| upstream.behind) {
            0 if sync.checking => Some(Span::styled("⟳", th.dim())),
            0 => sync.failed.is_some().then(|| Span::styled("!", th.dim())),
            behind => {
                let mark = if repo.incoming.clashes() > 0 {
                    Mark::Clash
                } else {
                    Mark::Incoming
                };
                let sign = if th.color {
                    '↓'
                } else {
                    th.git_mark_letter(mark).unwrap_or('↓')
                };
                Some(Span::styled(format!("{sign}{behind}"), th.git_mark(mark)))
            }
        }
    }

    /// The lines of the panel before its list (`State::summary`, wrapped at `w` columns,
    /// and an empty one where a list follows), how many lines it has in all, and the first
    /// in sight in a list of `h` lines with the file `sel` selected.
    fn git_lines(&self, sel: usize, w: usize, h: usize) -> (Vec<(Tone, String)>, usize, usize) {
        let state = self.git_state();
        // what the panel says of the repository, and what can be done with it from here
        let mut said = state.summary(self.core.git_sync(), std::time::SystemTime::now());
        match (state, self.core.git_doing()) {
            (_, Some(notes_core::git::Doing::Commit)) => {
                said.push((Tone::Muted, tr("Committing…").to_string()))
            }
            // what is asked of the remote: how far it is, and the key that gives it up
            (_, Some(doing)) if doing.remote() => match self.core.git_progress() {
                Some(at) => said.push((
                    Tone::Muted,
                    format!("{} · {}", at.told(doing), tr("X: cancel")),
                )),
                None => said.push((Tone::Muted, tr("Merging…").to_string())),
            },
            (State::NoRepo, _) => said.push((
                Tone::Muted,
                tr("Enter: make this folder a git repository").to_string(),
            )),
            (State::Repo(repo), _) => {
                if repo.remote.is_none() {
                    said.push((
                        Tone::Muted,
                        format!("{} ({})", tr("No remote is set."), tr("Git: Set remote…")),
                    ));
                }
                if repo.remote.is_some() {
                    let (ahead, behind) = repo
                        .upstream
                        .as_ref()
                        .map_or((0, 0), |upstream| (upstream.ahead, upstream.behind));
                    said.push((
                        Tone::Muted,
                        tr("f: fetch · p: pull ↓{} · P: push ↑{}")
                            .replacen("{}", &behind.to_string(), 1)
                            .replacen("{}", &ahead.to_string(), 1),
                    ));
                    // the remote has commits the branch has not: it did not take the push
                    if let Some(told) = self
                        .core
                        .git_outcome()
                        .filter(|(_, outcome)| *outcome == notes_core::git::Outcome::PushRejected)
                        .and_then(|(_, outcome)| outcome.told())
                    {
                        said.push((Tone::Warn, told));
                    }
                    said.extend(
                        repo.remote_hints()
                            .into_iter()
                            .map(|hint| (Tone::Muted, tr(hint).to_string())),
                    );
                }
                if repo.merging {
                    said.push((
                        Tone::Muted,
                        tr("r: mark resolved · A: abort merge · c: conclude").to_string(),
                    ));
                    if self.git_agent_can_help() {
                        said.push((
                            Tone::Muted,
                            tr("a: ask the agent to help with the conflicts").to_string(),
                        ));
                    }
                } else if !repo.changes.is_empty() {
                    said.push((Tone::Muted, tr("c: commit").to_string()));
                    // (quiet: the message the agent suggests, which `c` offers to change
                    // and to commit with — never committed by itself)
                    let told = self.core.git_suggestion().cloned().unwrap_or_default();
                    if told.asking {
                        said.push((Tone::Muted, tr("Suggesting a commit message…").to_string()));
                    } else if !self.git_message.is_empty()
                        && Some(&self.git_message) == self.git_suggested.as_ref()
                    {
                        said.push((
                            Tone::Muted,
                            format!("{} {}", tr("Suggested:"), self.git_message),
                        ));
                    } else if told.no_agent && self.git_message.is_empty() {
                        said.push((
                            Tone::Muted,
                            tr("Commit messages are suggested once the agent is set up.")
                                .to_string(),
                        ));
                    }
                }
            }
            _ => {}
        }
        let mut head: Vec<(Tone, String)> = said
            .into_iter()
            .flat_map(|(tone, text)| {
                draw::wrap_words(&text, w)
                    .into_iter()
                    .map(move |line| (tone, line))
            })
            .collect();
        // (the changes here, then what a pull would bring)
        let (rows, at) = match state
            .repo()
            .map(|repo| (repo, Coming::of(repo)))
            .filter(|(repo, coming)| !repo.changes.is_empty() || coming.len() > 0)
        {
            Some((repo, coming)) => {
                head.push((Tone::Muted, String::new()));
                let local = repo.changes.files().len();
                let at = match sel.checked_sub(local) {
                    None => repo.changes.row_of(sel),
                    Some(nth) => repo.changes.rows() + coming.line_of(nth),
                };
                (repo.changes.rows() + coming.lines(), head.len() + at)
            }
            None => (0, 0),
        };
        let all = head.len() + rows;
        (
            head,
            all,
            (at + 2).saturating_sub(h).min(all.saturating_sub(h)),
        )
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
            let k = (shown.top(sel, list.height as usize) + (y - list.y) as usize)
                .checked_sub(shown.head.len())?;
            return shown.part(k)?.1;
        }
        let (head, _, top) = self.git_lines(sel, list.width as usize, list.height as usize);
        let k = (top + (y - list.y) as usize).checked_sub(head.len())?;
        let repo = self.git_state().repo()?;
        match repo.changes.row(k) {
            Some(Row::File { nth, .. }) => Some(nth),
            Some(Row::Group { .. }) => None,
            None => match Coming::of(repo).row(k - repo.changes.rows())? {
                ComingRow::File(_, nth) => Some(repo.changes.files().len() + nth),
                ComingRow::Group(..) => None,
            },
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
                Some((Part::Uncommitted(kind), entry)) => (
                    Line::styled(
                        draw::cut(
                            &format!("{} {}", kind.letter(), tr("Uncommitted changes")),
                            w,
                        ),
                        th.git(kind),
                    ),
                    entry,
                ),
                Some((Part::Commit(commit, false), entry)) => {
                    (Line::raw(draw::cut(&commit.summary, w)), entry)
                }
                // (the line under it is not marked with it: it is told by its place)
                Some((Part::Commit(commit, true), _)) => (
                    Line::styled(
                        draw::cut(
                            &format!("  {}  {}  {}", commit.date(), commit.author, commit.short),
                            w,
                        ),
                        th.dim(),
                    ),
                    None,
                ),
                Some((Part::Foot(Foot::More), entry)) => (
                    Line::styled(tr("Show more").to_string(), th.accent()),
                    entry,
                ),
                Some((Part::Foot(_), _)) => (
                    Line::styled(draw::cut(tr("Reading the history…"), w), th.dim()),
                    None,
                ),
                None => (Line::default(), None),
            },
        };
        let line = if entry == Some(sel) && shown.entries() > 0 {
            line.style(if focused {
                th.selected()
            } else {
                th.selected_idle()
            })
        } else {
            line
        };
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
    let repo = app.git_state().repo();
    let coming = repo.map(Coming::of);
    let local = repo.map_or(0, |repo| repo.changes.files().len());
    // (a title too long for the row is cut, so that its count stays on it)
    let group = |title: &str, count: usize| {
        let count = format!("  {count}");
        Line::from(vec![
            Span::styled(
                draw::cut(tr(title), w.saturating_sub(count.width())),
                th.bold(),
            ),
            Span::styled(count, th.dim()),
        ])
    };
    let chosen = |line: Line<'static>, nth: usize| {
        if nth == sel {
            line.style(if focused {
                th.selected()
            } else {
                th.selected_idle()
            })
        } else {
            line
        }
    };
    for k in top..all.min(top + h) {
        let line = match head.get(k) {
            Some((tone, text)) => Line::styled(text.clone(), said(app, *tone)),
            None => {
                let k = k - head.len();
                match repo.map(|repo| (repo.changes.row(k), repo.changes.rows())) {
                    Some((Some(Row::Group { title, count }), _)) => group(title, count),
                    Some((Some(Row::File { change, nth }), _)) => chosen(
                        file_line(
                            app,
                            &format!("{} ", change.kind.letter()),
                            th.git(change.kind),
                            &change.rel,
                            None,
                            w,
                        ),
                        nth,
                    ),
                    // (below the changes here: what a pull would bring)
                    Some((None, rows)) => match coming
                        .as_ref()
                        .zip(k.checked_sub(rows))
                        .and_then(|(coming, k)| coming.row(k))
                    {
                        Some(ComingRow::Group(title, count)) => group(title, count),
                        Some(ComingRow::File(file, nth)) => {
                            let (sign, mark) = if file.clash {
                                ("↕ ", Mark::Clash)
                            } else {
                                ("↓ ", Mark::Incoming)
                            };
                            chosen(
                                file_line(
                                    app,
                                    sign,
                                    th.git_mark(mark),
                                    &file.rel,
                                    Some(file.kind.letter()),
                                    w,
                                ),
                                local + nth,
                            )
                        }
                        None => Line::default(),
                    },
                    None => Line::default(),
                }
            }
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
    if end.is_empty() {
        String::new()
    } else {
        std::iter::once('…').chain(end.into_iter().rev()).collect()
    }
}

/// A file of the panel in `w` columns: its sign (the letter of its change; for what a pull
/// would bring `↓`, or `↕` where it is changed here as well) and name in `style`, and its
/// folder at the right, cut at its start where there is no room for all of it — and after
/// that, dim, the letter `after` (what the remote did to a file a pull would change).
fn file_line(
    app: &App,
    sign: &str,
    style: ratatui::style::Style,
    rel: &std::path::Path,
    after: Option<char>,
    w: usize,
) -> Line<'static> {
    let th = app.theme;
    let w = w.saturating_sub(if after.is_some() { 2 } else { 0 });
    let name = rel.file_name().unwrap_or_default().to_string_lossy();
    let folder = rel.parent().map(rel_str).unwrap_or_default();
    // (two files of one name are told apart by their folders: where the row is too narrow
    // for all of it, the name leaves the folder a third of the row, and the folder is cut
    // at its start, the end being what differs)
    let folder = cut_start(&folder, w.saturating_sub(4 + name.width()).max(w / 3));
    let name = draw::cut(
        &name,
        w.saturating_sub(
            2 + if folder.is_empty() {
                0
            } else {
                folder.width() + 2
            },
        ),
    );
    let mut spans = vec![
        Span::styled(sign.to_string(), style),
        Span::styled(name, style),
    ];
    if !folder.is_empty() || after.is_some() {
        let pad = w.saturating_sub(
            spans.iter().map(|s| s.content.width()).sum::<usize>() + folder.width(),
        );
        spans.push(Span::raw(" ".repeat(pad)));
        spans.push(Span::styled(folder, th.dim()));
    }
    if let Some(letter) = after {
        spans.push(Span::styled(format!(" {letter}"), th.dim()));
    }
    Line::from(spans)
}

/// The changes of a file are shown side by side from this many columns on, where the
/// settings ask for that: two columns of text that can be read, each with its line numbers.
/// Narrower, they are shown in one column whatever is set.
pub const SPLIT_FROM: usize = 100;

/// How many columns a character of a line takes as the terminal shows it: a tab as four
/// blanks, a control character as one.
fn columns(c: char) -> usize {
    if c == '\t' {
        4
    } else {
        unicode_width::UnicodeWidthChar::width(if c.is_control() { ' ' } else { c }).unwrap_or(0)
    }
}

/// Where `text` is cut into rows of `room` columns at most: the bytes of each row, handed to
/// `put` (one row at least, an empty one for an empty text). Done once for a line, when the
/// page of its comparison is laid out; a row is made from its bytes when it is in sight.
fn cuts(text: &str, room: usize, mut put: impl FnMut(Cut)) {
    let (mut from, mut used) = (0, 0);
    for (at, c) in text.char_indices() {
        let wide = columns(c);
        if used + wide > room.max(1) && used > 0 {
            put((from as u32, at as u32));
            (from, used) = (at, 0);
        }
        used += wide;
    }
    put((from as u32, text.len() as u32));
}

/// The bytes of a line that one row shows (`cuts`). (A line is no longer than a file that
/// is compared at all: `DIFF_MAX`.)
type Cut = (u32, u32);

#[cfg(test)]
thread_local! {
    /// How many characters of lines were gone through to draw rows (`shown`): what a test counts.
    pub static SHOWN: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// The row of `text` that `cut` is, as the terminal shows it.
fn shown(text: &str, cut: Cut) -> String {
    let row = text.get(cut.0 as usize..cut.1 as usize).unwrap_or_default();
    #[cfg(test)]
    SHOWN.set(SHOWN.get() + row.chars().count());
    row.chars()
        .flat_map(|c| {
            std::iter::repeat_n(
                if c == '\t' || c.is_control() { ' ' } else { c },
                if c == '\t' { 4 } else { 1 },
            )
        })
        .collect()
}

/// A row of the page of a comparison: the row of the comparison it shows (`FileDiff::unified`
/// or `split`), whether it is the first row of that (which has the numbers and the sign),
/// and the bytes of the line it shows — side by side, of the line that was and of the line
/// that is (none: that side's line is shown above already, or there is none).
struct At {
    row: u32,
    first: bool,
    was: Option<Cut>,
    is: Option<Cut>,
}

/// Where the lines of a comparison stand on the page of its tab: for every row of the page
/// after its head, the row of the comparison it shows (`FileDiff::unified` or `split`) and
/// which of that row's wrapped rows. Made once for a comparison, a width and a layout; the
/// rows in sight are made from it when they are drawn (`diff_lines`).
pub struct DiffIndex {
    rel: std::path::PathBuf,
    rev: Option<String>,
    split: bool,
    /// how many rows the page has before the comparison
    head: usize,
    rows: Vec<At>,
    /// how many columns a line number takes, with the blank after it, and the text of a line
    number: usize,
    room: usize,
    width: usize,
}

/// The changes of the file at `rel` (`rev`: in that commit) as a page of the reading view:
/// what the tab is, then the hunks — each line with its numbers, its sign and its text in
/// the colour of its side (`Theme::git`), in one column or, `split` and `width` allowing
/// (`SPLIT_FROM`), what was beside what is. `state`: how the repository stands; `held`:
/// what was read for the tab.
pub fn diff_page(
    rel: &std::path::Path,
    rev: Option<&str>,
    state: &State,
    held: Option<&DiffOf>,
    split: bool,
    width: usize,
    th: crate::theme::Theme,
) -> crate::read::Page {
    let mut page = crate::read::Page::default();
    let mut say = |text: &str, style| {
        page.lines.extend(
            draw::wrap_words(text, width.max(1))
                .into_iter()
                .map(|line| Line::styled(line, style)),
        )
    };
    say(
        &notes_core::workspace::tab_title(&notes_core::workspace::Tab::Diff {
            rel: rel.to_path_buf(),
            rev: rev.map(str::to_string),
        }),
        th.title(),
    );
    // no repository that was read: that is what there is to say
    if state.repo().is_none() {
        // (of no repository that was read: nothing of a check is said)
        state
            .summary(
                &notes_core::git::Sync::default(),
                std::time::SystemTime::now(),
            )
            .iter()
            .for_each(|(tone, text)| {
                say(
                    text,
                    if *tone == Tone::Warn {
                        th.git(Kind::Conflicted)
                    } else {
                        th.dim()
                    },
                )
            });
        return page;
    }
    say(tr(notes_core::git::diff_about(rev)), th.dim());
    say(
        tr("v: side by side / one column · o: open the file"),
        th.dim(),
    );
    say("", th.dim());
    // why it could not be read; what is being read; and what was read, each for itself
    let problem = held.and_then(|held| held.problem.as_ref());
    if let Some(notes_core::git::Problem::Other(why)) = problem {
        say(why, th.git(Kind::Conflicted));
    }
    let Some(diff) = held.and_then(|held| held.diff.as_ref()) else {
        if problem.is_none() {
            say(tr("Reading the changes…"), th.dim());
        }
        return page;
    };
    if let Some(why) = diff.note() {
        say(tr(why), th.dim());
        return page;
    }
    let split = split && width >= SPLIT_FROM;
    // (room for the largest line number there is, and a blank)
    let number = (diff.numbers().max(1).ilog10() as usize + 1).max(4) + 1;
    let room = if split {
        ((width.saturating_sub(3)) / 2).saturating_sub(number)
    } else {
        width.saturating_sub(2 * number + 2)
    }
    .max(1);
    let mut rows: Vec<At> = vec![];
    // (the rows of the two sides of a line, kept from one line to the next)
    let (mut left, mut right): (Vec<Cut>, Vec<Cut>) = (vec![], vec![]);
    let cut = |at: Option<usize>, into: &mut Vec<Cut>| {
        into.clear();
        if let Some(at) = at {
            cuts(&diff.line(at).text, room, |cut| into.push(cut));
        }
    };
    let both = |k: usize, left: &[Cut], right: &[Cut], rows: &mut Vec<At>| {
        rows.extend((0..left.len().max(right.len()).max(1)).map(|n| At {
            row: k as u32,
            first: n == 0,
            was: left.get(n).copied(),
            is: right.get(n).copied(),
        }))
    };
    for k in 0..if split {
        diff.split().len()
    } else {
        diff.unified().len()
    } {
        let (was, is) = match (split, diff.split().get(k), diff.unified().get(k)) {
            (true, Some(DiffPair::Lines(was, is)), _) => (*was, *is),
            // (in one column a line has one text, whichever side it is of)
            (false, _, Some(DiffRow::Line(at))) => (Some(*at), None),
            _ => (None, None),
        };
        cut(was, &mut left);
        cut(is, &mut right);
        both(k, &left, &right, &mut rows);
    }
    let head = page.lines.len();
    // (the rows of the comparison hold nothing here: they are made when they are in sight)
    page.lines.resize(head + rows.len(), Line::default());
    page.diff = Some(DiffIndex {
        rel: rel.to_path_buf(),
        rev: rev.map(str::to_string),
        split,
        head,
        rows,
        number,
        room,
        width,
    });
    page
}

/// The colour of a line's side; none for one that did not change.
fn side_style(th: crate::theme::Theme, side: Side) -> ratatui::style::Style {
    match side {
        Side::Added => th.git(Kind::Added),
        Side::Removed => th.git(Kind::Deleted),
        Side::Context => ratatui::style::Style::new(),
    }
}

/// The rows `rows` of the page a comparison is laid out on by `index`, as they are drawn:
/// those of its head as the page has them (`page`), those of the comparison made here.
pub fn diff_lines(
    app: &App,
    page: &[Line<'static>],
    index: &DiffIndex,
    rows: std::ops::Range<usize>,
) -> Vec<Line<'static>> {
    let th = app.theme;
    let diff = app
        .core
        .git_diff(&index.rel, index.rev.as_deref())
        .and_then(|held| held.diff.as_ref());
    let number = |n: Option<u32>| {
        n.map_or(" ".repeat(index.number), |n| {
            format!("{n:>w$} ", w = index.number - 1)
        })
    };
    let remark = || Span::styled(tr("No newline at end of file").to_string(), th.dim());
    rows.map(|k| {
        let Some(at) = k.checked_sub(index.head).and_then(|k| index.rows.get(k)) else {
            return page.get(k).cloned().unwrap_or_default();
        };
        // (none: it was read anew since the page was made, which is made again for it)
        let Some(diff) = diff else {
            return Line::default();
        };
        if index.split {
            let half =
                |line: Option<&DiffLine>, cut: Option<Cut>, removed: bool| -> Vec<Span<'static>> {
                    let (Some(line), Some(cut)) = (line, cut) else {
                        return vec![Span::raw(" ".repeat(index.number + index.room))];
                    };
                    // (a line that did not change is on both sides, and in no colour)
                    let style = side_style(
                        th,
                        if line.side == Side::Context {
                            Side::Context
                        } else if removed {
                            Side::Removed
                        } else {
                            Side::Added
                        },
                    );
                    let text = shown(&line.text, cut);
                    let n = if at.first {
                        if removed { line.old } else { line.new }
                    } else {
                        None
                    };
                    let pad = index.room.saturating_sub(text.width());
                    vec![
                        Span::styled(number(n), th.dim()),
                        Span::styled(text, style),
                        Span::raw(" ".repeat(pad)),
                    ]
                };
            let mark = |on: bool| -> Vec<Span<'static>> {
                let text = if on { remark() } else { Span::raw("") };
                let pad = index.room.saturating_sub(text.content.width());
                vec![
                    Span::raw(" ".repeat(index.number)),
                    text,
                    Span::raw(" ".repeat(pad)),
                ]
            };
            let (mut left, right) = match diff.split().get(at.row as usize) {
                Some(DiffPair::Hunk(at)) => {
                    return Line::styled(draw::cut(diff.header(*at), index.width), th.dim());
                }
                Some(DiffPair::Lines(was, is)) => (
                    half(was.map(|line| diff.line(line)), at.was, true),
                    half(is.map(|line| diff.line(line)), at.is, false),
                ),
                Some(DiffPair::NoNewline { was, is }) => (mark(*was), mark(*is)),
                None => return Line::default(),
            };
            left.push(Span::styled(" │ ", th.dim()));
            left.extend(right);
            return Line::from(left);
        }
        match diff.unified().get(at.row as usize) {
            Some(DiffRow::Hunk(at)) => {
                Line::styled(draw::cut(diff.header(*at), index.width), th.dim())
            }
            Some(DiffRow::NoNewline) => {
                Line::from(vec![Span::raw(" ".repeat(2 * index.number + 2)), remark()])
            }
            Some(DiffRow::Line(of)) => {
                let line = diff.line(*of);
                let sign = match line.side {
                    Side::Added => "+ ",
                    Side::Removed => "- ",
                    Side::Context => "  ",
                };
                // (the numbers and the sign stand with the first row of a line)
                let gutter = if at.first {
                    format!("{}{}", number(line.old), number(line.new))
                } else {
                    " ".repeat(2 * index.number)
                };
                let style = side_style(th, line.side);
                Line::from(vec![
                    Span::styled(gutter, th.dim()),
                    Span::styled(if at.first { sign } else { "  " }, style),
                    Span::styled(
                        at.was
                            .map_or_else(String::new, |cut| shown(&line.text, cut)),
                        style,
                    ),
                ])
            }
            None => Line::default(),
        }
    })
    .collect()
}
