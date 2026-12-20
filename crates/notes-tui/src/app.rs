//! The terminal app: the core and what the terminal shows beside it (which panel has the
//! focus, what is scrolled where, which folders are closed, what is selected, the overlay and
//! the message, the editors of the tabs). Keys become `Act`s (`crate::keys`), `apply` carries
//! them out, a command goes to the core (`run`), and what came of it is taken in at one place
//! (`take_in`). Nothing here draws: `crate::draw` shows the state as it is, every time.
//!
//! A tab shows the reading view of its note or, once the user edits it (`i`, `e`, Ctrl-e),
//! the editor (`crate::editor`). The mode of the tab the window keeps in the session
//! (`Mode`) stays the window's: Reading is the reading view here too, and editing a tab in
//! Reading makes it the default mode again (`Command::ToggleReading`, as the window's
//! Ctrl-e); Live and Source both are a tab that can be edited, shown in the reading view
//! until the user edits it. In a terminal the reading view is where one moves around (links,
//! scrolling, the one-letter keys): a note opens there, also one the window left in Live.
use crate::draw::{self, Areas};
use crate::editor::{Clip, Ed, Vim};
use crate::keys::{self, Act, Align, Ctx, Pre};
use crate::pick::{self, Ask, Field, PKind, Picker, Prompt};
use crate::read::{self, Page, Target};
use crate::theme::Theme;
use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseEvent, MouseEventKind};
use edtui::actions::{Motion, Move, SwitchMode};
use edtui::{EditorMode, Index2};
use notes_core::app::{Core, Loss};
use notes_core::clock::Seen;
use notes_core::command::Command;
use notes_core::edit::{self, Offer};
use notes_core::i18n::tr;
use notes_core::paths::{moved, rel_str};
use notes_core::vault::{Effect, LinkTo, Made};
use notes_core::workspace::{Mode, Tab};
use ratatui::layout::{Position, Rect};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

/// The panel keys go to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Focus {
    Tree,
    Main,
    Right,
}

/// What the left sidebar shows (as in the window).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LeftView {
    Files,
    Search,
    Bookmarks,
}

/// What the right sidebar shows, in the window's order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RightView {
    Backlinks,
    Outgoing,
    Tags,
    Outline,
    /// where the repository of the vault stands, and its changed files (`crate::git`)
    Git,
    /// the commits that changed the file shown (`App::history_rows`)
    History,
}

pub const RIGHT_VIEWS: [RightView; 6] = [
    RightView::Backlinks,
    RightView::Outgoing,
    RightView::Tags,
    RightView::Outline,
    RightView::Git,
    RightView::History,
];

/// What is shown over everything else.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Overlay {
    /// the keys (`keys::help`), scrolled this far
    Help {
        scroll: usize,
    },
    Picker(Picker),
    Prompt(Prompt),
    /// the question whether to move this file or folder to the vault's trash
    Confirm(PathBuf),
    /// another question to answer yes or no
    Ask(Question),
}

/// A question asked before something is done that cannot be taken back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Question {
    /// remove the property `key` of the note
    RemoveProp(PathBuf, String),
    /// put the snapshot `snap` (made at `ts`) in place of the note `rel`: the text `shown`,
    /// what the user saw of it when asked, and only that
    Restore {
        rel: PathBuf,
        snap: PathBuf,
        ts: i64,
        shown: Rc<String>,
    },
    /// give up the merge that is going on: the one that went on when this was asked
    /// (`expect`: where the repository stood then) — and no other
    AbortMerge {
        expect: Option<notes_core::git::Standing>,
    },
    /// remove from the trash for good: the item of this name (`Command::DeleteTrashed`), or
    /// all of them (none: `Command::EmptyTrash`)
    Purge(Option<String>),
    /// git could not do something (`Effect::GitProblem`: what was being done, why not):
    /// ask the agent about it (yes), or close this (no)
    GitProblem { title: String, detail: String },
    /// a merge stopped at conflicts (`Effect::GitConflicts`): let the agent help (yes),
    /// settle them by hand (no), or give the merge up (`a`, which asks once more).
    /// `merge`: which merge it is asked about (`Conflicts::merge`) — and of no other
    GitConflicts { merge: String },
    /// commits wait to be pulled (`Effect::GitIncoming`): pull them (yes; only where a pull
    /// can begin, `Repo::to_pull`), show the Git panel (`s`), or later (no). What it says is
    /// how the repository stands when it is drawn; it goes by itself once nothing waits.
    GitIncoming,
}

/// Where an entry of a sidebar list leads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Go {
    Open(PathBuf),
    /// the note at this line (a search result)
    At(PathBuf, usize),
    /// this line of the note shown (a heading)
    Line(usize),
    /// a link of the note shown, followed (made where it means no note)
    Link(String),
    /// a folder a link of the note shown names, shown in the file list
    Folder(PathBuf),
    /// a tag, searched for
    Tag(String),
    /// a commit of the history of this file, by its name (`crate::git`); or
    /// (`notes_core::git::INCOMING`) what a pull would bring to it
    Commit(PathBuf, String),
    /// the changes of this file that are not committed
    Uncommitted(PathBuf),
    /// the next page of the history that is shown
    MoreHistory,
}

/// How a row of a sidebar list is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    /// a heading over the entries
    Head,
    /// a line that says something (nothing found, a tip)
    Note,
    /// a note or link to open
    Item,
    /// an entry in plain text
    Plain,
    /// the line an entry was found in, under it
    Sub,
    /// a line found by the search: what was searched for marked in it
    Hit,
    /// a link to a note not made yet, or to a folder
    Missing,
    /// a file to open that git knows something of — a change, or what a pull would bring —,
    /// in the colour of that (`Theme::git_mark`)
    Changed(notes_core::git::Mark),
}

/// A row of a sidebar list: what it says, what stands at its right end, how it looks, and
/// where it leads (none: it cannot be selected).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SideRow {
    pub text: String,
    pub extra: String,
    pub look: Look,
    pub go: Option<Go>,
}

fn side(text: impl Into<String>, look: Look, go: Option<Go>) -> SideRow {
    SideRow {
        text: text.into(),
        extra: String::new(),
        look,
        go,
    }
}

/// A message in the status bar: an error stays until it is dismissed (Esc) or, for a save
/// that failed, until the file is written (`file`) or the settings are (`settings`); a note
/// goes by itself (`until`).
#[derive(Clone, Debug, PartialEq)]
pub struct Msg {
    pub text: String,
    pub error: bool,
    pub file: Option<PathBuf>,
    pub until: Option<Instant>,
    /// the settings could not be written (`Effect::SettingsError`): over when they are
    /// (`Effect::SettingsWritten`). Known by this, not by the text, which is in the
    /// language of the interface as it was when the save failed.
    pub settings: bool,
}

/// How long an app that is ended from outside (`App::hangup`) waits for a lock another
/// program holds on the settings. A save holds that lock for a moment
/// (`notes_core::settings::LOCK_MOMENT`), so this is long for one that is going on; and it
/// is well within the time the program is given to end in where that is the least: the
/// system ends a Windows program five seconds after its console was closed (`term`), and
/// the edits are saved, the terminal is given back and what could not be saved is said in
/// what is left of them.
pub const END_LOCK_WAIT: std::time::Duration = std::time::Duration::from_secs(2);

/// How long a note in the status bar stays.
const NOTE_FOR: Duration = Duration::from_secs(4);

/// What the effects of a try to save say went wrong, in their order: each names its file
/// and the system's reason, or says that the settings could not be written.
fn told(fx: &[Effect]) -> Vec<String> {
    fx.iter()
        .filter_map(|e| {
            if let Effect::Error { msg, .. } | Effect::SettingsError(msg) = e {
                Some(msg.clone())
            } else {
                None
            }
        })
        .collect()
}

/// What a tab shows of its content beside the core: kept by the tab (`TabS::id`) for what it
/// shows now (another file in the same tab starts at the top).
#[derive(Clone, Debug, PartialEq)]
pub struct View {
    pub tab: Tab,
    pub scroll: usize,
    /// the link moved to (`n`/`N`), by its number on the page
    pub link: Option<usize>,
}

/// A row of the file tree: a folder (open or closed) or a note or file, how deep it is, and
/// what it is shown as.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub depth: usize,
    pub path: PathBuf,
    pub name: String,
    /// a folder: open or not; none for a note or file
    pub open: Option<bool>,
    /// the badge of a file that is no note (`CANVAS`, `BASE`, `PDF`…)
    pub badge: String,
}

/// For what the reading view of a note (or the outline of a canvas) was made (`page`): the
/// file, the width, the state of the vault and of the canvases read (`docs_seen`), the
/// colours, the folds, the language. Not the link moved to: that is marked over the page
/// where it is drawn (`read::Link::shown`).
type PageKey = (
    PathBuf,
    usize,
    (Made, u64, u64),
    Theme,
    Vec<usize>,
    usize,
    u8,
);

/// For what the view of a base's tab was made: the base, its view, the vault, its text.
type TableKey = (PathBuf, usize, Made, String);
/// A backlink as the sidebar lists it (`App::backlinks`).
type Backlink = (String, PathBuf, String);
/// The backlinks of a note, and the state of the vault they were made from.
type BackCache = (Made, PathBuf, Rc<Vec<Backlink>>);

pub struct App {
    pub core: Core,
    pub theme: Theme,
    /// the size of the terminal (columns, rows)
    pub size: (u16, u16),
    pub focus: Focus,
    /// the left and the right sidebar are shown (where the width allows: `draw::layout`)
    pub left: bool,
    pub right: bool,
    pub left_view: LeftView,
    pub right_view: RightView,
    /// which diff tabs were open when git was last told (`tick`)
    pub diff_tabs: u64,
    /// the message typed for a commit, kept until a commit took it (asked for again with
    /// it where the commit was not made)
    pub git_message: String,
    /// the last outcome of git's that was taken in (`Host::outcome`), by its number
    pub git_seen: u64,
    /// the message the agent suggested and that is `git_message` (where the user changed
    /// nothing of it), and the last suggestion that was taken in, by its number
    pub git_suggested: Option<String>,
    pub git_suggestion: u64,
    /// a remote asked who is there while a prompt or a picker was open: the user is asked
    /// to sign in at this host once that is closed (nothing typed there is taken away)
    pub git_sign_in_due: Option<String>,
    /// git could not do something while the user was at something else (another question,
    /// the palette): they are told once that is over — (what was being done, why not)
    pub git_problem_due: Option<(String, String)>,
    /// a merge stopped at conflicts, and the repository was not read with it yet
    pub git_conflicts_due: bool,
    /// the merge that stopped so (`Conflicts::merge`): asked about once nothing else is
    /// asked — while it is that merge that is going on, and not once it is over
    pub git_conflicts_for: Option<String>,
    /// commits were announced to wait on the remote (`Effect::GitIncoming`): asked about
    /// once nothing else is open, while they wait still
    pub git_incoming_due: bool,
    /// the search of the left sidebar, whether it is typed into, the result selected
    pub search: Field,
    pub search_typing: bool,
    pub search_sel: usize,
    /// the bookmark selected
    pub mark_sel: usize,
    /// the row selected in the tree, by its path; the first row where none is
    pub tree_sel: Option<PathBuf>,
    /// the first row of the tree in sight
    pub tree_top: usize,
    /// the entry selected in the right sidebar
    pub right_sel: usize,
    pub views: HashMap<u64, View>,
    pub overlay: Option<Overlay>,
    pub msg: Option<Msg>,
    /// quitting was held back because not all could be saved: what quitting now would lose,
    /// as the last try left it (`Core::at_stake`). The question is asked over all else
    /// (`Ctx::QuitAsk`, `draw`) until it is answered (y quits all the same, q tries again,
    /// Esc stays), any other input is made, or nothing is left unsaved (`tick`).
    pub quit_ask: Option<Loss>,
    /// why the quit was held back, as the last try found it: shown with the question
    pub quit_why: Vec<String>,
    /// the backlinks of the note shown with the line each links from (`backlinks`), for the
    /// state of the vault they were made from: the sidebar is drawn on every frame
    back_cache: RefCell<Option<BackCache>>,
    /// the app ended without all of it saved, and not by the user's word (`hangup`): what
    /// was left, for whoever started the program (`crate::term::run`)
    pub left_unsaved: Option<String>,
    /// the app is done (the core was shut down)
    pub quit: bool,
    /// something changed that is shown: draw again
    pub dirty: bool,
    /// how far what a prompt says under its line is scrolled, and the text it is (another
    /// text is shown from its start)
    prompt_scrolled: (String, usize),
    /// the whole screen is to be drawn anew (`Act::Redraw`)
    pub repaint: bool,
    /// when the core wants to look again (`Effect::WakeAfter`)
    pub wake_at: Option<Instant>,
    /// what the last look for the browsers of the web found, as the settings show it: of
    /// the same look as the host the core was given (`web::look_again`)
    #[cfg(target_os = "linux")]
    pub web_rows: Option<notes_web::ladybird::Rows>,
    /// the editor of each tab that was edited, by the tab (`TabS::id`), while it shows that note
    pub editors: HashMap<u64, Ed>,
    /// counts the buffers compared with their note's text (`pull`): the tests see that an
    /// edit of one note compares no other's
    #[cfg(test)]
    pub compared: u64,
    /// the register of the editors (and what goes to the system clipboard)
    pub clip: Clip,
    /// a prefix was pressed (`Ctrl-w`, `g`, `z`): the next key is looked up after it
    pub prefix: Option<Pre>,
    /// the panel that had the focus before the one that has it (`Ctrl-w p`)
    pub last_focus: Option<Focus>,
    /// how far the help can be scrolled, as it was drawn last (none: not drawn yet)
    pub help_max: Cell<Option<usize>>,
    /// the user asked to stop the program for the shell (Ctrl-z): `crate::term` does it
    pub suspend: bool,
    /// what the tab of each base shows of it, by the tab (`TabS::id`)
    pub bases: HashMap<u64, crate::views::BaseView>,
    /// the lines folded in each note (as the window keeps them: for this run)
    pub folds: HashMap<PathBuf, Vec<usize>>,
    /// the text files shown as they are written, not formatted or as a table (for this run)
    pub raw_files: HashSet<PathBuf>,
    /// the files shown whole, whatever the limits of the settings say (for this run)
    pub full_files: HashSet<PathBuf>,
    /// the find in the note shown (`Ctrl-f`)
    pub find: Option<crate::views::Find>,
    /// the file recovery, shown in place of the note while it is open
    pub recovery: Option<crate::views::Rec>,
    /// the item of the trash its tab shows (`Tab::Trash`), by its name there: chosen in the
    /// trash picker (`PKind::Trash`), read only
    pub trash_shown: Option<String>,
    /// a canvas or base was read again (`Effect::DocReloaded`): counted, for the pages made of it
    pub docs_seen: u64,
    /// the canvases held (`crate::docs`): what the core changes of them is saved from here
    pub docs: crate::docs::OpenDocs,
    /// (with what the page read of the clock: a base embedded in it that asks for today)
    page: RefCell<Option<(PageKey, Seen, Rc<Page>)>>,
    pub(crate) table: RefCell<Option<(TableKey, Rc<crate::base::Made>)>>,
    /// the snapshot shown, as read when its file was as it is now (`snapshot_text`)
    pub(crate) recovery_text: RefCell<Option<crate::views::SnapText>>,
    /// the rows the file recovery shows of it, and what they were made of (`recovery_rows`)
    pub(crate) recovery_shown: RefCell<Option<crate::views::Shown>>,
}

impl App {
    pub fn new(mut core: Core, theme: Theme) -> App {
        notes_script::install(&mut core);
        notes_agent::install(&mut core);
        notes_git::install(&mut core);
        // (on Windows and macOS only the window has a browser to give the agent)
        if !cfg!(target_os = "linux") {
            core.web_why = notes_core::web::NO_WINDOW;
        }
        App {
            core,
            theme,
            size: (80, 24),
            focus: Focus::Main,
            left: true,
            right: false,
            left_view: LeftView::Files,
            right_view: RightView::Backlinks,
            diff_tabs: 0,
            git_message: String::new(),
            git_seen: 0,
            git_suggested: None,
            git_suggestion: 0,
            git_sign_in_due: None,
            git_problem_due: None,
            git_conflicts_due: false,
            git_conflicts_for: None,
            git_incoming_due: false,
            search: Field::default(),
            search_typing: false,
            search_sel: 0,
            mark_sel: 0,
            tree_sel: None,
            tree_top: 0,
            right_sel: 0,
            views: HashMap::new(),
            overlay: None,
            msg: None,
            quit_ask: None,
            quit_why: vec![],
            back_cache: RefCell::new(None),
            left_unsaved: None,
            quit: false,
            dirty: true,
            prompt_scrolled: (String::new(), 0),
            repaint: false,
            wake_at: None,
            #[cfg(target_os = "linux")]
            web_rows: None,
            editors: HashMap::new(),
            #[cfg(test)]
            compared: 0,
            clip: Clip::default(),
            prefix: None,
            last_focus: None,
            help_max: Cell::new(None),
            suspend: false,
            bases: HashMap::new(),
            folds: HashMap::new(),
            raw_files: HashSet::new(),
            full_files: HashSet::new(),
            find: None,
            recovery: None,
            trash_shown: None,
            docs_seen: 0,
            docs: Default::default(),
            page: RefCell::new(None),
            table: RefCell::new(None),
            recovery_text: RefCell::new(None),
            recovery_shown: RefCell::new(None),
        }
    }

    // ---------- what the core holds, as shown ----------

    pub fn area(&self) -> Rect {
        Rect::new(0, 0, self.size.0, self.size.1)
    }

    pub fn areas(&self) -> Option<Areas> {
        draw::layout(self.area(), self)
    }

    /// What the active tab shows, and how it is scrolled.
    pub fn view(&self) -> View {
        let ws = &self.core.ws;
        let tab = ws.tab();
        ws.tabs
            .get(ws.active)
            .and_then(|t| self.views.get(&t.id))
            .filter(|v| v.tab == tab)
            .cloned()
            .unwrap_or(View {
                tab,
                scroll: 0,
                link: None,
            })
    }

    pub(crate) fn view_mut(&mut self) -> &mut View {
        let v = self.view();
        let id = self
            .core
            .ws
            .tabs
            .get(self.core.ws.active)
            .map_or(0, |t| t.id);
        let slot = self.views.entry(id).or_insert_with(|| v.clone());
        if slot.tab != v.tab {
            *slot = v;
        }
        slot
    }

    /// The width the note is shown at, and how many of its rows are in sight (below the
    /// notice of a note that could not be read).
    pub fn main_size(&self) -> (usize, usize) {
        let notice = if self.unreadable() { draw::NOTICE } else { 0 }
            + if self.find_of().is_some() { 1 } else { 0 };
        self.areas().map_or((1, 1), |a| {
            (
                draw::column(self, a.main).width as usize,
                (a.main.height as usize).saturating_sub(notice).max(1),
            )
        })
    }

    /// The note of the active tab could not be read: it is shown read-only, as far as it was
    /// read, and never edited (the core writes it never).
    pub fn unreadable(&self) -> bool {
        matches!(self.core.ws.tab(), Tab::Note(rel) | Tab::Script(rel) if self.core.vault.unreadable().contains(&rel))
    }

    fn active_id(&self) -> Option<u64> {
        self.core.ws.tabs.get(self.core.ws.active).map(|t| t.id)
    }

    /// The editor the active tab shows: one was made for its note and is on, the tab is no
    /// reading view in the session, and its note can be read.
    pub fn editor(&self) -> Option<&Ed> {
        let t = self.core.ws.tabs.get(self.core.ws.active)?;
        let ed = self.editors.get(&t.id)?;
        (ed.on
            && edited(&t.tab) == Some(&ed.rel)
            && t.mode != Mode::Reading
            && !self.core.vault.unreadable().contains(&ed.rel))
        .then_some(ed)
    }

    /// The text an editor of the file at `rel` edits, as it is held now, and which text that
    /// is: a note's (the core's), or an open script's (`crate::docs`).
    fn source(&self, rel: &Path) -> Option<(&str, u64)> {
        match self.core.vault.note(rel) {
            Some(n) => Some((n.text.as_str(), n.rev)),
            None => self.docs.scripts.text(rel).zip(self.docs.scripts.rev(rel)),
        }
    }

    /// The editor shown edits a script.
    fn editing_script(&self) -> bool {
        self.editor()
            .is_some_and(|e| notes_core::script::is_script(&e.rel))
    }

    fn editor_mut(&mut self) -> Option<&mut Ed> {
        self.editor()?;
        let id = self.active_id()?;
        self.editors.get_mut(&id)
    }

    /// What the editor offers at its cursor in insert mode (links after `[[`, commands after
    /// `/`, `edit::offer`), unless it was closed for what is typed there.
    pub fn offer(&self) -> Option<Offer> {
        let ed = self
            .editor()
            .filter(|e| self.focus == Focus::Main && e.vim() == Vim::Insert)?;
        let text = &self.core.vault.note(&ed.rel)?.text;
        let o = edit::offer(text, ed.ci(), &self.core.vault.link_names())?;
        (ed.dismissed.as_deref() != Some(o.query.as_str())).then_some(o)
    }

    /// Where a key goes now: the conflict asked about, the key after a prefix, an overlay
    /// (the help, a picker…), the editor where it has the focus (its completion, else its vim
    /// mode), else the panel.
    pub fn ctx(&self) -> Ctx {
        if !self.core.vault.conflicts().is_empty() {
            Ctx::Conflict
        } else if let Some(p) = self.prefix {
            match p {
                Pre::Window => Ctx::Window,
                Pre::G => Ctx::G,
                Pre::Z => Ctx::Z,
            }
        } else if let Some(o) = &self.overlay {
            match o {
                Overlay::Help { .. } => Ctx::Help,
                Overlay::Picker(_) => Ctx::Picker,
                Overlay::Prompt(_) => Ctx::Prompt,
                Overlay::Confirm(_) | Overlay::Ask(_) => Ctx::Confirm,
            }
        } else if self.focus == Focus::Tree
            && self.left_view == LeftView::Search
            && self.search_typing
        {
            Ctx::Query
        } else if self.focus == Focus::Main && self.recovery.is_some() {
            Ctx::Recovery
        } else if self.focus == Focus::Main && self.find_of().is_some() {
            Ctx::Find
        } else if let Some(ed) = self.editor().filter(|_| self.focus == Focus::Main) {
            if self.offer().is_some() {
                Ctx::Complete
            } else {
                Ctx::Editor(ed.vim())
            }
        } else if self.focus == Focus::Main && matches!(self.core.ws.tab(), Tab::Base(_)) {
            Ctx::Base
        } else {
            Ctx::of(self.focus, self.left_view)
        }
    }

    /// What `read` gives of the file `rel` of the vault: within the limits of the settings,
    /// or all of it where that was asked for (`full_files`). Where it is only too large for
    /// the limit, the error says how all of it is shown.
    fn read_file<T>(
        &self,
        rel: &Path,
        read: impl FnOnce(&Path) -> Result<T, String>,
    ) -> Result<T, String> {
        let tr = notes_core::i18n::tr;
        let Some(v) = self.core.vault.folder() else {
            return Err(tr("The file could not be read.").to_string());
        };
        let at = v.join(rel);
        if self.full_files.contains(rel) {
            return notes_core::content::whole(|| read(&at));
        }
        read(&at).map_err(|e| {
            if notes_core::content::too_large(&at) {
                format!("{e} {}", tr(crate::read::LOAD_HINT))
            } else {
                e
            }
        })
    }

    /// The reading view of the note the active tab shows, as wide as it is shown; made again
    /// only when the note or the width changed, or a base embedded in it read a clock that
    /// shows another day or second now (`Seen::due`). A move from link to link, a scroll, a
    /// find make none: a table or base in it is laid out once for all of them.
    pub fn page(&self) -> Option<Rc<Page>> {
        let tab = self.core.ws.tab();
        let rel = match tab.clone() {
            Tab::Note(rel) | Tab::Canvas(rel) | Tab::Script(rel) | Tab::Output(rel) => rel,
            // a text file that is no note: its lines, or its table
            Tab::File(rel)
                if notes_core::content::text_lang(&rel).is_some()
                    || notes_core::content::is_converted(&rel) =>
            {
                rel
            }
            // (no file: its page is made anew whenever what the session shows changed)
            Tab::Agent => PathBuf::from(format!("\u{1}agent/{}", crate::agent::page_key(self))),
            // (the item shown, as the trash was read last: another one of the name is read anew)
            Tab::Trash => {
                let item = self.trash_item();
                PathBuf::from(format!(
                    "\u{1}trash/{:?}",
                    item.map(|t| (&t.name, t.size, t.files.len()))
                ))
            }
            // (nor has this one: made anew when what was read for it is another thing
            // (`DiffOf::stamp`: not when git read something else), when there is no
            // repository to say something of any more, or when it is laid out another way)
            Tab::Diff { rel, rev } => {
                let repo = self
                    .core
                    .git
                    .as_ref()
                    .is_some_and(|git| git.state().repo().is_some());
                let stamp = if repo {
                    self.core
                        .git_diff(&rel, rev.as_deref())
                        .map_or(0, |held| held.stamp)
                } else {
                    self.core.git.as_ref().map_or(0, |git| git.rev())
                };
                PathBuf::from(format!(
                    "\u{1}diff/{repo}/{stamp}/{}/{}/{}",
                    self.core.stored.diff_split,
                    rev.unwrap_or_default(),
                    rel_str(&rel)
                ))
            }
            _ => return None,
        };
        let width = self.main_size().0;
        let folds = self.folds.get(&rel).cloned().unwrap_or_default();
        // (a script and what it printed are two pages of one file)
        let kind = match tab {
            Tab::Script(_) => 1,
            Tab::Output(_) => 2,
            Tab::Agent => 3,
            Tab::File(_) if self.raw_files.contains(&rel) => 5,
            Tab::File(_) => 4,
            _ => 0,
        };
        // (a file shown whole is another page than the one that is cut)
        let kind = kind + 10 * self.full_files.contains(&rel) as u8;
        let key = (
            rel.clone(),
            width,
            self.shown_from(),
            self.theme,
            folds,
            notes_core::i18n::lang(),
            kind,
        );
        if let Some((k, seen, p)) = &*self.page.borrow()
            && *k == key
            && !seen.due()
        {
            return Some(p.clone());
        }
        // (a canvas or base embedded is the document its own tab would show: `doc_text`)
        let docs = |r: &Path| self.doc_text(r);
        let (p, seen) = notes_core::clock::seen(|| match self.core.ws.tab() {
            Tab::Canvas(_) => read::canvas_page(
                &self.core.vault,
                &rel,
                &self.doc_text(&rel).unwrap_or_default(),
                width,
                self.theme,
                &docs,
            ),
            Tab::Script(_) => read::script_page(
                &self.core.vault,
                &rel,
                self.docs.scripts.text(&rel).unwrap_or_default(),
                notes_script::run_of(&self.core, &rel).is_some_and(|r| r.active()),
                width,
                self.theme,
                &docs,
            ),
            Tab::Output(_) => read::output_page(
                &self.core.vault,
                &rel,
                notes_script::run_of(&self.core, &rel),
                width,
                self.theme,
                &docs,
            ),
            Tab::Trash => self.trash_page(width, &docs),
            Tab::Agent => read::agent_page(
                &self.core.vault,
                &crate::agent::page_text(self),
                crate::agent::page_head(self),
                width,
                self.theme,
                &docs,
            ),
            Tab::Diff { rel, rev } => {
                let state = self
                    .core
                    .git
                    .as_ref()
                    .map_or(&notes_core::git::State::Unknown, |git| git.state());
                crate::git::diff_page(
                    &rel,
                    rev.as_deref(),
                    state,
                    self.core.git_diff(&rel, rev.as_deref()),
                    self.core.stored.diff_split,
                    width,
                    self.theme,
                )
            }
            // (read when its page is made: again after a change of the file, `take_in`)
            Tab::File(_) if notes_core::content::is_document(&rel) => {
                let text = self.read_file(&rel, |at| {
                    notes_core::content::read_document(at).map(|d| d.without_pictures())
                });
                read::document_page(&self.core.vault, &rel, &text, width, self.theme, &docs)
            }
            Tab::File(_) if notes_core::content::is_converted(&rel) => {
                let book = self.read_file(&rel, notes_core::content::read_book);
                read::book_page(&self.core.vault, &rel, &book, width, self.theme, &docs)
            }
            Tab::File(_) => {
                let doc = match notes_core::content::text_lang(&rel) {
                    Some(lang) => {
                        self.read_file(&rel, |at| notes_core::content::read_text(at, lang))
                    }
                    None => Err(notes_core::i18n::tr("The file could not be read.").to_string()),
                };
                read::file_page(
                    &self.core.vault,
                    &rel,
                    &doc,
                    self.raw_files.contains(&rel),
                    width,
                    self.theme,
                    &docs,
                )
            }
            _ => read::page_with(&self.core.vault, &rel, width, self.theme, &key.4, &docs),
        });
        let p = Rc::new(p);
        *self.page.borrow_mut() = Some((key, seen, p.clone()));
        Some(p)
    }

    /// The item of the trash its tab shows, while it is in the trash as last read.
    pub fn trash_item(&self) -> Option<&notes_core::vault::Trashed> {
        let name = self.trash_shown.as_ref()?;
        self.core.trash.iter().find(|t| t.name == *name)
    }

    /// The page of the trash tab: the item shown, read only, under where a restore puts it
    /// and the keys. A note as the reading view shows it; a folder as its files; another
    /// file as its size and when it was changed.
    fn trash_page(&self, width: usize, docs: read::DocText) -> Page {
        let Some(item) = self.trash_item() else {
            let none =
                Err(tr("No item of the trash is shown: choose one with Open trash.").to_string());
            return read::document_page(
                &self.core.vault,
                Path::new(&tr("Trash")),
                &none,
                width,
                self.theme,
                docs,
            );
        };
        let rel = Path::new(notes_core::vault::TRASH).join(&item.name);
        let head = format!(
            "*{} · {}*\n\n",
            tr("Restores to “{}”").replace("{}", &rel_str(&item.back_to())),
            tr("u restore · d delete for good")
        );
        let body = if item.dir {
            Ok(item
                .files
                .iter()
                .map(|f| format!("- {}\n", rel_str(f)))
                .collect::<String>())
        } else if notes_core::content::extension(&item.name) == "md" {
            self.read_file(&rel, |at| {
                notes_core::content::read_document(at).map(|d| d.markdown)
            })
        } else {
            let facts = self
                .core
                .vault
                .folder()
                .and_then(|v| notes_core::content::facts(&v.join(&rel)));
            Ok(match facts {
                Some(f) => format!(
                    "{}: {}\n\n{}: {}",
                    tr("Size"),
                    notes_core::content::size_text(f.size),
                    tr("Modified"),
                    f.modified.unwrap_or_default()
                ),
                None => tr("The file could not be read.").to_string(),
            })
        };
        let text = body.map(|b| head.clone() + &b);
        // (a Markdown link is read from where the item was: `Enter` follows it as a wiki link
        // there, or not at all)
        let from = item.back_to();
        read::document_page(&self.core.vault, &from, &text, width, self.theme, docs)
    }

    /// The text of the canvas or base at `rel` as it is shown, in a tab of its own and
    /// embedded in a note alike: what the vault knows of its file, or, while a change the
    /// core made to a canvas (its cards followed a file) is not on disk yet, the document
    /// held with that change. None where it cannot be read.
    pub fn doc_text(&self, rel: &Path) -> Option<String> {
        use notes_core::vault::Docs;
        let pending = self.docs.unsaved(rel) || self.core.vault.dirty().contains_key(rel);
        pending
            .then(|| self.docs.text(rel))
            .flatten()
            .or_else(|| self.core.vault.doc_text(rel))
    }

    /// The rows of the file tree that are in sight (inside open folders), in the order the
    /// window shows them (`Vault::tree`).
    pub fn tree_rows(&self) -> Vec<Row> {
        let tree = self.core.vault.tree();
        let mut out = vec![];
        // depth first: a folder's own folders, then its notes and files
        fn walk(
            tree: &HashMap<PathBuf, notes_core::note::Folder>,
            collapsed: &std::collections::BTreeSet<PathBuf>,
            folder: &Path,
            depth: usize,
            out: &mut Vec<Row>,
        ) {
            let Some(held) = tree.get(folder) else { return };
            for f in &held.folders {
                let open = !collapsed.contains(f);
                out.push(Row {
                    depth,
                    path: f.clone(),
                    name: f
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned(),
                    open: Some(open),
                    badge: String::new(),
                });
                if open {
                    walk(tree, collapsed, f, depth + 1, out);
                }
            }
            for (name, rel, badge) in &held.items {
                out.push(Row {
                    depth,
                    path: rel.clone(),
                    name: name.clone(),
                    open: None,
                    badge: badge.clone(),
                });
            }
        }
        walk(&tree, &self.core.ws.collapsed, Path::new(""), 0, &mut out);
        out
    }

    /// Where the selected row of the tree stands.
    pub fn tree_index(&self, rows: &[Row]) -> usize {
        self.tree_sel
            .as_ref()
            .and_then(|p| rows.iter().position(|r| r.path == *p))
            .unwrap_or(0)
    }

    /// The entries of the right sidebar for the note shown: the notes linking to it, or its
    /// headings (level, text, line). Empty for anything else.
    pub fn backlinks(&self) -> Rc<Vec<(String, PathBuf, String)>> {
        let Tab::Note(rel) = self.core.ws.tab() else {
            return Rc::default();
        };
        let v = &self.core.vault;
        let mut cache = self.back_cache.borrow_mut();
        if let Some((_, _, found)) = cache
            .as_ref()
            .filter(|(made, of, _)| *made == v.made_from() && *of == rel)
        {
            return found.clone();
        }
        let found: Vec<_> = v
            .backlinks(&rel)
            .into_iter()
            .map(|n| {
                (
                    n.name.clone(),
                    n.rel.clone(),
                    v.link_lines(n, &rel)
                        .first()
                        .map(|l| l.trim().to_string())
                        .unwrap_or_default(),
                )
            })
            .collect();
        let found = Rc::new(found);
        *cache = Some((v.made_from(), rel, found.clone()));
        found
    }

    pub fn outline(&self) -> Vec<(usize, String, usize)> {
        let Tab::Note(rel) = self.core.ws.tab() else {
            return vec![];
        };
        self.core
            .vault
            .note(&rel)
            .map(|n| n.headings.clone())
            .unwrap_or_default()
    }

    /// The rows of the right sidebar, as the window lists them: the backlinks of the note
    /// shown and the notes that name it without a link, its outgoing links (resolved or
    /// not), every tag of the vault with how many notes carry it, its headings.
    pub fn right_rows(&self) -> Vec<SideRow> {
        let v = &self.core.vault;
        let cur = match self.core.ws.tab() {
            Tab::Note(rel) => v.note(&rel).map(|n| (n.rel.clone(), n.name.clone())),
            _ => None,
        };
        let mut out = vec![];
        match (self.right_view, cur) {
            // (their lists are not made as rows: `crate::git`)
            (RightView::Git | RightView::History, _) => {}
            (RightView::Tags, _) => {
                let tags = v.tags();
                if tags.is_empty() {
                    out.push(side(
                        tr("No tags yet. Write #tag in a note."),
                        Look::Note,
                        None,
                    ));
                }
                for (t, n) in tags.iter() {
                    out.push(SideRow {
                        extra: n.to_string(),
                        ..side(t.clone(), Look::Item, Some(Go::Tag(t.clone())))
                    });
                }
            }
            (_, None) => out.push(side(tr("No note is shown."), Look::Note, None)),
            (RightView::Backlinks, Some((rel, name))) => {
                let back = self.backlinks();
                out.push(side(
                    format!("{}  {}", tr("Linked mentions"), back.len()),
                    Look::Head,
                    None,
                ));
                if back.is_empty() {
                    out.push(side(tr("No backlinks found."), Look::Note, None));
                }
                for (name, rel, ctx) in back.iter().cloned() {
                    out.push(side(name, Look::Item, Some(Go::Open(rel))));
                    if !ctx.is_empty() {
                        out.push(side(format!("  {ctx}"), Look::Sub, None));
                    }
                }
                let unl = v.unlinked_mentions(&rel, &name);
                out.push(side("", Look::Note, None));
                out.push(side(
                    format!("{}  {}", tr("Unlinked mentions"), unl.len()),
                    Look::Head,
                    None,
                ));
                for n in unl.iter().map(|i| &v.notes()[*i]) {
                    out.push(side(
                        n.name.clone(),
                        Look::Plain,
                        Some(Go::Open(n.rel.clone())),
                    ));
                }
            }
            (RightView::Outgoing, Some((rel, _))) => {
                out.push(side(tr("Outgoing links"), Look::Head, None));
                let links = v.outgoing(&rel);
                if links.is_empty() {
                    out.push(side(tr("No links in this note."), Look::Note, None));
                }
                for (l, to) in links {
                    // (the file it means, as its note reads it; one that means none is made,
                    // but for a folder: that is shown in the file list)
                    out.push(match to {
                        LinkTo::File(rel) => side(l, Look::Item, Some(Go::Open(rel))),
                        LinkTo::Folder(rel) => side(
                            format!("{l}  ({})", tr("is a folder")),
                            Look::Missing,
                            Some(Go::Folder(rel)),
                        ),
                        LinkTo::Missing => side(
                            format!("{l}  ({})", tr("not created yet")),
                            Look::Missing,
                            Some(Go::Link(l)),
                        ),
                    });
                }
            }
            (RightView::Outline, Some(_)) => {
                let heads = self.outline();
                if heads.is_empty() {
                    out.push(side(tr("No headings in this note."), Look::Note, None));
                }
                for (lvl, text, line) in heads {
                    out.push(side(
                        format!("{}{text}", "  ".repeat(lvl.saturating_sub(1))),
                        Look::Plain,
                        Some(Go::Line(line)),
                    ));
                }
            }
        }
        out
    }

    /// The rows of the search in the left sidebar: each note found (its name, opened at its
    /// top) with its first three matching lines (each opened at its line), as in the window.
    pub fn search_rows(&self) -> Vec<SideRow> {
        let q = self.search.text.to_lowercase();
        if q.is_empty() {
            return vec![side(
                tr("Tip: #tag finds notes with that tag."),
                Look::Note,
                None,
            )];
        }
        let v = &self.core.vault;
        let found = v.search_lines(&q);
        let mut out = vec![side(
            format!("{}  {}", tr("Results"), found.len()),
            Look::Head,
            None,
        )];
        if found.is_empty() {
            out.push(side(tr("No matches."), Look::Note, None));
        }
        for (i, hits) in found.iter() {
            let n = &v.notes()[*i];
            let folder = n.rel.parent().map(rel_str).unwrap_or_default();
            out.push(SideRow {
                extra: folder,
                ..side(n.name.clone(), Look::Item, Some(Go::Open(n.rel.clone())))
            });
            for (line, h) in hits.iter().take(3) {
                out.push(side(
                    format!("  {h}"),
                    Look::Hit,
                    Some(Go::At(n.rel.clone(), *line)),
                ));
            }
            if hits.len() > 3 {
                out.push(side(
                    format!("  +{} {}", hits.len() - 3, tr("more lines")),
                    Look::Note,
                    None,
                ));
            }
        }
        out
    }

    /// The files of the open vault that are bookmarked, in the order they were.
    pub fn bookmarks(&self) -> Vec<PathBuf> {
        self.core.marks()
    }

    pub fn mark_rows(&self) -> Vec<SideRow> {
        let marks = self.bookmarks();
        if marks.is_empty() {
            return vec![side(
                tr("No bookmarks yet. b bookmarks the file shown."),
                Look::Note,
                None,
            )];
        }
        let look = |rel: &Path| self.core.git_mark(rel).map_or(Look::Item, Look::Changed);
        marks
            .into_iter()
            .map(|rel| SideRow {
                extra: rel.parent().map(rel_str).unwrap_or_default(),
                ..side(
                    rel.file_stem()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned(),
                    look(&rel),
                    Some(Go::Open(rel.clone())),
                )
            })
            .collect()
    }

    fn right_len(&self) -> usize {
        if crate::git::lists(self.right_view) {
            return self.git_entries();
        }
        self.right_rows().iter().filter(|r| r.go.is_some()).count()
    }

    /// The right sidebar is on the screen: switched on, and given room by the layout (a
    /// narrow terminal shows one panel, a medium one a single sidebar: `draw::layout`).
    pub fn right_shown(&self) -> bool {
        self.right && self.areas().is_some_and(|a| a.right.is_some())
    }

    /// The selection of the right sidebar on an entry it has (its list got shorter). Only
    /// while it is on the screen: its rows are worked out from the whole vault (the unlinked
    /// mentions), which a sidebar not in sight is not to cost on every edit. However it
    /// comes into sight again (switched on, the focus, the size of the terminal, a saved
    /// layout), what uses the selection puts it on the list it then has: drawing it
    /// (`right_sel_in`) and moving in it (`right_act`).
    fn clamp_right(&mut self) {
        if self.right_shown() {
            self.right_sel = self.right_sel.min(self.right_len().saturating_sub(1));
        }
    }

    /// The entry selected in the right sidebar's list `rows`: the selection kept, on the
    /// last entry where the list is shorter than it was when the sidebar was last in sight.
    pub fn right_sel_in(&self, rows: &[SideRow]) -> usize {
        self.right_sel.min(
            rows.iter()
                .filter(|r| r.go.is_some())
                .count()
                .saturating_sub(1),
        )
    }

    /// The search of the left sidebar is on the screen: the sidebar shows it, is switched on,
    /// and is given room by the layout (a narrow terminal shows one panel, a medium one a
    /// single sidebar: `draw::layout`).
    /// The note's place is on the screen and shows the active tab: the terminal is not too
    /// small, no sidebar covers it (a narrow terminal), the file recovery is not over it.
    /// What is made for it (a base's view, a page and what it read of the clock) is made
    /// only then: what is not in sight is not to cost a key or wake the loop.
    pub fn main_shown(&self) -> bool {
        self.recovery.is_none() && self.areas().is_some_and(|a| !a.main_hidden)
    }

    pub fn search_shown(&self) -> bool {
        self.left
            && self.left_view == LeftView::Search
            && self.areas().is_some_and(|a| a.left.is_some())
    }

    /// The selection of the search on a result it has (its list got shorter). Only while it
    /// is on the screen: its results are searched for in the whole vault, which a search not
    /// in sight is not to cost on every edit. However it comes into sight again, what uses
    /// the selection puts it on the list it then has: drawing it (`search_sel_in`), moving
    /// in it and opening from it (`search_act`, `selected`, a click).
    fn clamp_search(&mut self) {
        if self.search_shown() {
            let rows = self.search_rows();
            self.search_sel = self.search_sel_in(&rows);
        }
    }

    /// The result selected in the search's list `rows`: the selection kept, on the last
    /// result where the list is shorter than it was when the search was last in sight.
    pub fn search_sel_in(&self, rows: &[SideRow]) -> usize {
        self.search_sel.min(
            rows.iter()
                .filter(|r| r.go.is_some())
                .count()
                .saturating_sub(1),
        )
    }

    /// Where the entry `sel` of the list `rows` leads (counting only entries that lead somewhere).
    fn go_of(rows: Vec<SideRow>, sel: usize) -> Option<Go> {
        rows.into_iter().filter_map(|r| r.go).nth(sel)
    }

    /// The file or folder selected in the left sidebar while it has the focus: the row of the
    /// tree, the bookmark, the note of the search result.
    pub fn selected(&self) -> Option<PathBuf> {
        if self.focus != Focus::Tree || !self.left {
            return None;
        }
        match self.left_view {
            LeftView::Files => {
                let rows = self.tree_rows();
                rows.get(self.tree_index(&rows)).map(|r| r.path.clone())
            }
            LeftView::Bookmarks => self.bookmarks().get(self.mark_sel).cloned(),
            LeftView::Search => {
                let rows = self.search_rows();
                let sel = self.search_sel_in(&rows);
                match App::go_of(rows, sel) {
                    Some(Go::Open(rel) | Go::At(rel, _)) => Some(rel),
                    _ => None,
                }
            }
        }
    }

    /// The panels that can have the focus, in order.
    fn panels(&self) -> Vec<Focus> {
        [
            (self.left, Focus::Tree),
            (true, Focus::Main),
            (self.right, Focus::Right),
        ]
        .into_iter()
        .filter(|(on, _)| *on)
        .map(|(_, f)| f)
        .collect()
    }

    /// When the loop is to wake without input: the core asked, a note goes, or what is
    /// shown read the clock and is to be made again then (`clock_seen`, `Seen::due_in`: at
    /// once where the day or second went by since it was made).
    pub fn deadline(&self) -> Option<Instant> {
        let clock = self
            .clock_seen()
            .and_then(|s| s.due_in())
            .map(|d| Instant::now() + d);
        [self.wake_at, self.msg.as_ref().and_then(|m| m.until), clock]
            .into_iter()
            .flatten()
            .min()
    }

    /// What the content shown read of the clock when it was made last: a base in its tab,
    /// a note or canvas with a base embedded, whose formulas or filters ask for today or
    /// now. None where it read none (most content: the loop is not woken for it) and
    /// where it is not shown (the editor, the file recovery, a sidebar over it, a terminal
    /// too small: `main_shown`); what comes into sight is made as it is then.
    fn clock_seen(&self) -> Option<Seen> {
        if !self.main_shown() {
            return None;
        }
        let seen = match self.core.ws.tab() {
            Tab::Base(rel) => self
                .table
                .borrow()
                .as_ref()
                .filter(|(k, _)| k.0 == rel)
                .map(|(_, m)| m.seen.clone()),
            Tab::Note(rel) | Tab::Canvas(rel) if self.editor().is_none() => self
                .page
                .borrow()
                .as_ref()
                .filter(|(k, ..)| k.0 == rel)
                .map(|(_, seen, _)| seen.clone()),
            _ => None,
        };
        seen.filter(|s| s.reads != notes_core::clock::Reads::None)
    }

    // ---------- input ----------

    /// A key, as the table says (`keys::lookup`) for where it is pressed (`ctx`); in the
    /// editor a key the table does not hold is the editor's. A prefix holds for one key.
    /// While a quit is held back its question takes its keys first, wherever it was asked
    /// (`quit_key`).
    pub fn key(&mut self, k: KeyEvent) {
        if k.kind == KeyEventKind::Release || self.quit_key(&k) {
            return;
        }
        let ctx = self.ctx();
        if self.prefix.take().is_some() {
            self.dirty = true;
        }
        let was = self.focus;
        let shown = self.sides_shown();
        let act = keys::lookup(ctx, &k);
        if act == Some(Act::Quit) && k.kind == KeyEventKind::Repeat {
            return; // (a key held down is not asked twice to save all)
        }
        match act {
            Some(a) => self.apply(a),
            None if ctx == Ctx::Editor(Vim::Normal) && self.tab_after_g(&k) => {}
            None if matches!(ctx, Ctx::Editor(_) | Ctx::Complete) => self.edit_key(k),
            None if matches!(ctx, Ctx::Picker | Ctx::Prompt | Ctx::Query | Ctx::Find) => {
                self.field_key(|f| f.key(&k))
            }
            None => {}
        }
        if self.focus != was {
            self.last_focus = Some(was);
        }
        self.revealed(shown);
        self.prompt_gone();
    }

    /// A key while a quit is held back (`quit_ask`): one of the question's (`Ctx::QuitAsk`)
    /// is its answer, and nothing else; a key held down answers nothing (where a terminal
    /// tells that it is held; from one that does not, a held q tries again and again, and
    /// never gives anything up; no try waits for a lock on the settings, so a burst of them
    /// is over as fast as it came). Any other key ends the question and is taken as usual.
    /// Whether the key was the question's. `y` tries all once more (`Core::end`, which waits
    /// for a lock on the settings no longer than two saves that meet need) and quits
    /// whatever came of it.
    fn quit_key(&mut self, k: &KeyEvent) -> bool {
        if self.quit_ask.is_none() {
            return false;
        }
        let Some(a) = keys::lookup(Ctx::QuitAsk, k) else {
            self.end_quit_ask();
            return false;
        };
        self.dirty = true;
        if k.kind == KeyEventKind::Repeat {
            return true;
        }
        self.prefix = None;
        match a {
            Act::Quit => self.quit_app(),
            Act::QuitAnyway => {
                let (_, fx) = self
                    .core
                    .end(notes_core::settings::LOCK_MOMENT, &mut self.docs);
                self.take_in(fx);
                self.end_quit_ask();
                self.quit = true;
            }
            _ => self.end_quit_ask(),
        }
        true
    }

    /// The question about a quit held back is over: answered, passed by, or what held the
    /// quit is gone. The messages of the failures stay (each goes when its save goes through).
    fn end_quit_ask(&mut self) {
        if self.quit_ask.take().is_some() {
            self.quit_why.clear();
            self.dirty = true;
        }
    }

    /// The quit is held back for `why`: asked about with what quitting now would lose
    /// (`loss`, as the try just made left it).
    fn hold_quit(&mut self, loss: Loss, why: Vec<String>) {
        (self.quit_ask, self.quit_why, self.dirty) = (Some(loss), why, true);
    }

    /// Whether the right sidebar and the search of the left one are on the screen.
    fn sides_shown(&self) -> (bool, bool, bool) {
        (self.right_shown(), self.search_shown(), self.main_shown())
    }

    /// The right sidebar, the search or the note's place came into sight by what was just
    /// done (`shown`: what was before, `sides_shown`): its selection, left alone while it was
    /// out of sight, is put on its list (`clamp_right`, `clamp_search`, `settle_base`).
    fn revealed(&mut self, (right, search, main): (bool, bool, bool)) {
        if !right {
            self.clamp_right();
        }
        if !search {
            self.clamp_search();
        }
        if !main {
            self.settle_base();
        }
    }

    /// `gt`, `gT` in the editor's normal mode: the `g` went to the editor (it begins `gg`,
    /// `gj`…), which waits for the key after it; where that is a key of `Ctx::G` for a tab,
    /// the editor forgets the `g` and the tab changes. Whether it was taken.
    fn tab_after_g(&mut self, k: &KeyEvent) -> bool {
        let g = self
            .editor()
            .is_some_and(|e| e.keys.key_handler.pending() == [edtui::events::KeyInput::new('g')]);
        let Some(a) =
            keys::lookup(Ctx::G, k).filter(|a| g && matches!(a, Act::NextTab | Act::PrevTab))
        else {
            return false;
        };
        if let Some(ed) = self.editor_mut() {
            ed.keys.key_handler.reset();
        }
        self.apply(a);
        true
    }

    /// A change of the line typed into (a picker's, a prompt's, the search's): a picker
    /// selects its first entry again, a prompt forgets why its last answer was not taken.
    fn field_key(&mut self, f: impl FnOnce(&mut Field) -> bool) {
        self.dirty = true;
        self.clear_note();
        let finding = self.focus == Focus::Main && self.find_of().is_some();
        match &mut self.overlay {
            Some(Overlay::Picker(p)) => {
                if f(&mut p.field) {
                    p.sel = 0;
                }
            }
            Some(Overlay::Prompt(p)) => {
                if f(&mut p.field) {
                    p.error = None;
                }
            }
            Some(_) => {}
            None if finding => {
                if self.find.as_mut().is_some_and(|fd| f(&mut fd.field)) {
                    self.find_typed();
                }
            }
            None => {
                if f(&mut self.search) {
                    self.search_sel = 0;
                }
            }
        }
    }

    /// Text the terminal pastes (bracketed paste): into the editor that has the focus; it is
    /// not sent back to the system clipboard. In insert mode it goes in at the cursor as
    /// typed, the cursor after it; in normal mode it is put as `p` puts it, in visual mode
    /// over the selection.
    pub fn paste(&mut self, text: String) {
        self.end_quit_ask();
        if matches!(
            self.ctx(),
            Ctx::Picker | Ctx::Prompt | Ctx::Query | Ctx::Find
        ) {
            // one line: its line breaks are blanks
            let line: String = text
                .trim_end_matches(['\r', '\n'])
                .chars()
                .map(|c| if c == '\n' || c == '\r' { ' ' } else { c })
                .collect();
            return self.field_key(|f| {
                f.insert(&line);
                true
            });
        }
        if !matches!(
            self.ctx(),
            Ctx::Editor(Vim::Normal | Vim::Insert | Vim::Visual) | Ctx::Complete
        ) {
            return;
        }
        self.pull();
        // (the buffer holds line breaks as `\n` alone, `crate::editor`; a terminal sends them
        // as it likes, often as `\r`)
        let text = if text.contains('\r') {
            text.replace("\r\n", "\n").replace('\r', "\n")
        } else {
            text
        };
        let clip = self.clip.clone();
        let Some(ed) = self.editor_mut() else { return };
        clip.quiet(true);
        ed.keys.on_paste_event(text, ed.state.get_mut());
        clip.quiet(false);
        self.push();
        self.dirty = true;
    }

    /// The mouse: a click focuses (and in the tree and the tab strip opens) what is under it,
    /// the wheel scrolls it. The app needs none of it.
    pub fn mouse(&mut self, m: MouseEvent) {
        // (a prefix waits for a key, not for the mouse)
        self.prefix = None;
        let was = self.focus;
        let shown = self.sides_shown();
        match m.kind {
            MouseEventKind::Down(crossterm::event::MouseButton::Left) => {
                self.apply(Act::Click(m.column, m.row))
            }
            MouseEventKind::ScrollDown => self.apply(Act::Wheel {
                x: m.column,
                y: m.row,
                down: true,
            }),
            MouseEventKind::ScrollUp => self.apply(Act::Wheel {
                x: m.column,
                y: m.row,
                down: false,
            }),
            _ => {}
        }
        if self.focus != was {
            self.last_focus = Some(was);
        }
        self.revealed(shown);
        self.prompt_gone();
    }

    /// The terminal has another size (or is the app's again after a stop, `Term::suspend`).
    pub fn resize(&mut self, w: u16, h: u16) {
        let shown = self.sides_shown();
        self.size = (w, h);
        self.revealed(shown);
        self.dirty = true;
    }

    /// Carry out `a`. A note in the status bar goes with it (an error stays).
    pub fn apply(&mut self, a: Act) {
        self.dirty = true;
        // (on the agent's tab the keys of a script's output are the agent's)
        let a = self.on_agent_tab(&a).unwrap_or(a);
        if a != Act::Quit {
            self.end_quit_ask(); // (typed text and the keys of a field do not come by `apply`)
        }
        if a != Act::Escape {
            self.clear_note();
        }
        if !self.core.vault.conflicts().is_empty() {
            // the dialog asks (`Ctx::Conflict`): nothing else until it has its answer
            match a {
                Act::Answer { reload } => self.answer(reload),
                Act::Quit => self.quit_app(),
                _ => {}
            }
            return;
        }
        if let Act::Prefix(p) = a {
            // (the next key is looked up after it: `ctx`)
            self.prefix = Some(p);
            return;
        }
        // (the rows of the help in sight: the screen less its border and a row above and below)
        let page = self.size.1.saturating_sub(4) as usize;
        let max = self.help_max.get().unwrap_or(usize::MAX);
        match &mut self.overlay {
            Some(Overlay::Help { scroll }) => {
                let by = |s: &mut usize, n: usize, down: bool| {
                    *s = if down {
                        s.saturating_add(n).min(max)
                    } else {
                        (*s).min(max).saturating_sub(n)
                    }
                };
                match a {
                    Act::Escape | Act::Help => self.overlay = None,
                    Act::Down | Act::Up | Act::ScrollLine { .. } => by(
                        scroll,
                        1,
                        matches!(a, Act::Down | Act::ScrollLine { down: true }),
                    ),
                    Act::HalfDown | Act::HalfUp => {
                        by(scroll, (page / 2).max(1), a == Act::HalfDown)
                    }
                    Act::PageDown | Act::PageUp => by(scroll, page.max(1), a == Act::PageDown),
                    Act::Top => *scroll = 0,
                    Act::Bottom => *scroll = max.min(usize::MAX / 2),
                    _ => {}
                }
                return;
            }
            Some(Overlay::Picker(_)) => return self.picker_act(a),
            Some(Overlay::Prompt(_)) => return self.prompt_act(a),
            Some(Overlay::Confirm(rel)) => {
                let rel = rel.clone();
                if matches!(a, Act::Confirm(_) | Act::Escape) {
                    self.overlay = None;
                }
                if a == Act::Confirm(true) {
                    self.run(Command::Trash(rel));
                }
                return;
            }
            Some(Overlay::Ask(q)) => {
                let q = q.clone();
                // (a problem of git's with no agent to ask about it: there is no yes to it)
                if a == Act::Confirm(true)
                    && matches!(q, Question::GitProblem { .. })
                    && !self.core.agent.as_ref().is_some_and(|agent| agent.ready())
                {
                    return;
                }
                // (what waits on the remote: pulled only where a pull can begin; `s` shows
                // the Git panel in its place)
                if q == Question::GitIncoming {
                    match a {
                        Act::Confirm(true) if !self.git_can_pull() => return,
                        Act::ShowRight(_) => {
                            self.overlay = None;
                            return self.apply(Act::ShowRight(RightView::Git));
                        }
                        _ => {}
                    }
                }
                // (conflicts: the agent's help only where there is an agent, and a file it
                // can settle; the merge is given up by a question of its own)
                if matches!(q, Question::GitConflicts { .. }) {
                    match a {
                        Act::Confirm(true) if !self.git_agent_can_help() => return,
                        Act::GitAbort => {
                            return self.overlay = Some(Overlay::Ask(Question::AbortMerge {
                                expect: self.git_standing(),
                            }));
                        }
                        _ => {}
                    }
                }
                if matches!(a, Act::Confirm(_) | Act::Escape) {
                    self.overlay = None;
                }
                if a == Act::Confirm(true) {
                    match q {
                        Question::RemoveProp(rel, key) => self.run(Command::SetProperty {
                            rel,
                            key,
                            value: None,
                        }),
                        Question::Restore {
                            rel,
                            snap,
                            ts,
                            shown,
                        } => self.restore(rel, snap, ts, &shown),
                        Question::AbortMerge { expect } => {
                            self.run(Command::GitAbortMerge { expect })
                        }
                        Question::GitProblem { title, detail } => self.run(Command::GitChat {
                            about: Some((title, detail)),
                        }),
                        Question::GitConflicts { .. } => self.run(Command::GitConflictChat),
                        Question::GitIncoming => self.run(Command::GitPull),
                        Question::Purge(Some(name)) => self.run(Command::DeleteTrashed(name)),
                        Question::Purge(None) => self.run(Command::EmptyTrash),
                    }
                }
                return;
            }
            None => {}
        }
        match self.ctx() {
            Ctx::Find
                if matches!(
                    a,
                    Act::FindNext | Act::FindPrev | Act::Escape | Act::PageDown | Act::PageUp
                ) =>
            {
                return self.find_act(a);
            }
            Ctx::Recovery
                if matches!(
                    a,
                    Act::Down
                        | Act::Up
                        | Act::Top
                        | Act::Bottom
                        | Act::HalfDown
                        | Act::HalfUp
                        | Act::PageDown
                        | Act::PageUp
                        | Act::ScrollLine { .. }
                        | Act::Left
                        | Act::Right
                        | Act::Escape
                        | Act::Restore
                        | Act::RestoreTo(_)
                        | Act::CopyText
                        | Act::Diff
                ) =>
            {
                return self.recovery_act(a);
            }
            _ => {}
        }
        if self.ctx() == Ctx::Query && matches!(a, Act::Escape | Act::FocusNext | Act::FocusPrev) {
            // the typing ends; Esc stays at the results
            self.search_typing = false;
            if a == Act::Escape {
                return;
            }
        }
        match a {
            Act::Quit => self.quit_app(),
            Act::Help => self.overlay = Some(Overlay::Help { scroll: 0 }),
            Act::Escape => {
                if self.msg.take().is_none() && self.core.vault.watch_error().is_some() {
                    self.core.vault.dismiss_watch_error();
                } else {
                    self.focus = Focus::Main;
                }
            }
            Act::FocusNext | Act::FocusPrev => {
                let p = self.panels();
                let i = p.iter().position(|f| *f == self.focus).unwrap_or(0);
                let n = if a == Act::FocusNext { (i + 1) % p.len() } else { (i + p.len() - 1) % p.len() };
                self.focus = p[n];
            }
            Act::ToggleLeft => {
                self.left = !self.left;
                self.focus = if self.left {
                    Focus::Tree
                } else if self.focus == Focus::Tree {
                    Focus::Main
                } else {
                    self.focus
                };
            }
            Act::ToggleRight | Act::ToggleOutline => {
                let want = if a == Act::ToggleOutline { RightView::Outline } else { RightView::Backlinks };
                if self.right && (a == Act::ToggleRight || self.right_view == want) {
                    self.right = false;
                    if self.focus == Focus::Right {
                        self.focus = Focus::Main;
                    }
                } else {
                    self.right = true;
                    if a == Act::ToggleOutline || self.right_view != want {
                        self.right_sel = 0;
                    }
                    if a == Act::ToggleOutline {
                        self.right_view = want;
                    }
                    // (not kept on its list while it was hidden: `clamp_right`)
                    self.clamp_right();
                    self.focus = Focus::Right;
                }
            }
            Act::NextTab | Act::PrevTab => {
                let n = self.core.ws.tabs.len().max(1);
                let i = self.core.ws.active;
                self.run(Command::SelectTab(if a == Act::NextTab { (i + 1) % n } else { (i + n - 1) % n }));
            }
            Act::Redraw => self.repaint = true,
            Act::Cmd(c) => self.command(c),
            Act::Palette(k) => self.open_picker(k),
            Act::ShowLeft(v) => self.show_left(v),
            Act::ShowRight(view) => {
                (self.right, self.right_view, self.right_sel) = (true, view, 0);
                // (where the layout gives the sidebar room: `right_shown`)
                self.focus = Focus::Right;
            }
            Act::Bookmark => match self.selected() {
                Some(p) if self.core.vault.folders.contains(&p) => self.note(tr("Only a file can be bookmarked.").to_string()),
                Some(p) => {
                    self.run(Command::ToggleBookmark(Some(p)));
                    self.mark_sel = self.mark_sel.min(self.bookmarks().len().saturating_sub(1));
                }
                None => self.run(Command::ToggleBookmark(None)),
            },
            Act::Rename => {
                if let Some(p) = self.selected() {
                    self.ask_rename(p);
                }
            }
            Act::RenameCurrent => match self.core.ws.current() {
                Some(p) => self.ask_rename(p),
                None => self.note(tr("No file is shown.").to_string()),
            },
            Act::Delete | Act::DeleteCurrent => match if a == Act::Delete { self.selected() } else { self.core.ws.current() } {
                Some(p) => self.overlay = Some(Overlay::Confirm(p)),
                None => self.note(tr("No file is shown.").to_string()),
            },
            Act::MoveTo => match self.selected().or_else(|| self.core.ws.current()) {
                Some(p) => self.open_picker(PKind::MoveTo(p)),
                None => self.note(tr("No file is shown.").to_string()),
            },
            Act::NewNote | Act::NewFolder => {
                // in the folder selected, or the one of the file selected; else the vault's own
                let folder = self.selected().map(|p| if self.core.vault.folders.contains(&p) { p } else { p.parent().map(Path::to_path_buf).unwrap_or_default() }).unwrap_or_default();
                self.command(if a == Act::NewNote { Command::NewNote(folder) } else { Command::NewFolder(folder) });
            }
            Act::Extract => self.extract(),
            Act::CopyUri => match self.core.ws.current() {
                Some(rel) => {
                    let uri = self.core.uri_for(&rel);
                    self.clip.copy(uri.clone());
                    self.note(format!("{} {uri}", tr("Copied:")));
                }
                None => self.note(tr("No file is shown.").to_string()),
            },
            Act::Docs => self.note(format!("{} {}", tr("Web link:"), notes_core::sys::DOCS_URL)),
            Act::AskFolder => self.overlay = Some(Overlay::Prompt(Prompt { ask: Ask::Folder, field: Field::default(), error: None })),
            Act::LoadLayout(name) => {
                let (panels, fx) = self.core.load_layout(&name, &mut self.docs);
                self.take_in(fx);
                if let Some((l, r)) = panels {
                    (self.left, self.right) = (l, r);
                    if !self.panels().contains(&self.focus) {
                        self.focus = Focus::Main;
                    }
                }
            }
            // (asked only while a question is shown: above)
            Act::Confirm(_) => {}
            Act::Click(x, y) => self.click(x, y),
            Act::Wheel { x, y, down } => self.wheel(x, y, down),
            Act::Edit { insert } => self.enter_editor(insert),
            Act::AllowScript => match self.core.ws.tab() {
                Tab::Output(rel) => match notes_script::run_of(&self.core, &rel).map(|r| r.state.clone()) {
                    Some(notes_script::State::Asking(_)) => self.run(Command::AllowScript { rel, allow: true }),
                    // what the script asks the user: a text in a prompt, a choice in a picker
                    Some(notes_script::State::Input(q)) if q.options.is_empty() => self.overlay = Some(Overlay::Prompt(Prompt { ask: Ask::Script(rel), field: Field::selected(&q.default), error: None })),
                    Some(notes_script::State::Input(_)) => self.open_picker(PKind::ScriptPick(rel)),
                    _ => self.note(tr("No script asks for anything here.").to_string()),
                },
                _ => self.note(tr("No script asks for anything here.").to_string()),
            },
            Act::ToggleReading => {
                if self.editor().is_some() {
                    self.leave_editor();
                    self.run(Command::ToggleReading);
                } else {
                    self.enter_editor(false);
                }
            }
            Act::Save => self.save_now(),
            Act::Suspend => {
                if cfg!(unix) {
                    self.suspend = true;
                } else {
                    self.note(tr("A program cannot be suspended on this system.").to_string());
                }
            }
            // (taken above)
            Act::Prefix(_) => {}
            Act::FocusSide { left } => {
                // the panel beside it, where one is shown; none past the last (as vim's windows)
                let p = self.panels();
                let i = p.iter().position(|f| *f == self.focus).unwrap_or(0);
                if let Some(f) = if left { i.checked_sub(1).map(|j| p[j]) } else { p.get(i + 1).copied() } {
                    self.focus = f;
                }
            }
            Act::FocusLast => {
                if let Some(f) = self.last_focus.filter(|f| self.panels().contains(f)) {
                    self.focus = f;
                }
            }
            // (asked only while a conflict waits: above)
            Act::Answer { .. } => {}
            Act::Find => self.open_find(),
            Act::FindNext | Act::FindPrev => self.find_act(a),
            Act::Fold => self.fold_here(),
            Act::FoldAll(on) => self.fold_all(on),
            // (where no message is kept, one the agent suggests is put into the prompt here)
            Act::GitCommit => self.overlay = Some(Overlay::Prompt(Prompt { ask: Ask::GitCommit, field: Field::new(&self.git_message), error: None })),
            Act::GitRemote => self.overlay = Some(Overlay::Prompt(Prompt { ask: Ask::GitRemote, field: Field::default(), error: None })),
            Act::GitClone => self.overlay = Some(Overlay::Prompt(Prompt { ask: Ask::CloneUrl, field: Field::default(), error: None })),
            // (the file selected in the git panel; the palette's entry is for the file shown)
            Act::GitResolve => match self.git_selected() {
                Some(rel) => self.run(Command::GitResolve { rel: Some(rel), anyway: false }),
                None => self.note(tr("No file is shown.").to_string()),
            },
            // (never given up without the question: it is the one thing that takes something
            // away. Where no merge is known of, that is said, and git is asked nothing: one
            // that another program began since the repository was read is not given up unseen)
            Act::GitAbort if self.core.git.as_ref().and_then(|git| git.state().repo()).is_some_and(|repo| repo.merging) => self.overlay = Some(Overlay::Ask(Question::AbortMerge { expect: self.git_standing() })),
            Act::GitAbort => self.note(tr("No merge is in progress.").to_string()),
            Act::GitSignIn => match self.core.git_remote_host() {
                Some(host) => self.overlay = Some(Overlay::Prompt(Prompt { ask: Ask::GitUser(host), field: Field::default(), error: None })),
                None => self.note(tr("This vault has no remote to sign in at (only https:// remotes are signed in at).").to_string()),
            },
            Act::ShowTrashed(name) => {
                self.trash_shown = Some(name);
                self.run(Command::Show { tab: Tab::Trash, new_tab: true });
                self.focus = Focus::Main;
            }
            Act::TrashRestore => match self.trash_item().filter(|_| self.core.ws.tab() == Tab::Trash) {
                Some(t) => self.command(Command::RestoreTrashed(t.name.clone())),
                None => self.note(tr("No item of the trash is shown.").to_string()),
            },
            Act::OpenChanged => match self.core.ws.tab() {
                // (not a file that is not in the vault, of what a pull would bring)
                Tab::Diff { rel, rev } if !notes_core::git::diff_file_opens(rev.as_deref(), self.core.vault.holds(&rel)) => self.note(tr("This file is not in the vault.").to_string()),
                Tab::Diff { rel, .. } => self.run(Command::Open { rel, new_tab: false }),
                _ => self.note(tr("No changes of a file are shown.").to_string()),
            },
            Act::ToggleFormatted => match self.core.ws.tab() {
                // (the changes of a file: side by side, or in one column)
                Tab::Diff { .. } => {
                    self.run(Command::SetPref(notes_core::settings::Pref::DiffSplit(!self.core.stored.diff_split)));
                    self.view_mut().scroll = 0;
                }
                Tab::File(rel) if notes_core::content::text_lang(&rel).is_some() => {
                    if !self.raw_files.remove(&rel) {
                        self.raw_files.insert(rel);
                    }
                    self.view_mut().scroll = 0;
                }
                _ => self.note(tr("No text file is shown.").to_string()),
            },
            Act::LoadWhole => match self.core.ws.tab() {
                Tab::File(rel) if notes_core::content::text_lang(&rel).is_some() || notes_core::content::is_converted(&rel) => {
                    self.full_files.insert(rel);
                }
                _ => self.note(tr("No file that could be cut is shown.").to_string()),
            },
            // (in the trash: the item shown, for good)
            Act::DeleteHere if self.core.ws.tab() == Tab::Trash => match self.trash_item() {
                Some(t) => self.command(Command::DeleteTrashed(t.name.clone())),
                None => self.note(tr("No item of the trash is shown.").to_string()),
            },
            Act::DeleteHere => match (self.selected_prop(), self.core.ws.current()) {
                (Some((rel, key)), _) => self.overlay = Some(Overlay::Ask(Question::RemoveProp(rel, key))),
                (None, Some(p)) => self.overlay = Some(Overlay::Confirm(p)),
                (None, None) => self.note(tr("No file is shown.").to_string()),
            },
            Act::AddProperty => match self.core.ws.tab() {
                Tab::Note(rel) if !self.unreadable() => self.overlay = Some(Overlay::Prompt(Prompt { ask: Ask::NewProp(rel), field: Field::default(), error: None })),
                _ => self.note(tr("Open a note first.").to_string()),
            },
            Act::PropType => match self.selected_prop() {
                Some((rel, key)) => self.open_picker(PKind::PropType(rel, key)),
                None => self.note(tr("Move to a property first (n, N).").to_string()),
            },
            Act::Recovery => self.open_recovery(),
            Act::Restore | Act::RestoreTo(_) | Act::CopyText | Act::Diff => self.recovery_act(a),
            Act::NewVault => self.overlay = Some(Overlay::Prompt(Prompt { ask: Ask::VaultName, field: Field::default(), error: None })),
            Act::AskPref(p) => self.overlay = Some(Overlay::Prompt(Prompt { ask: Ask::Pref(p), field: Field::selected(&p.value(self)), error: None })),
            Act::VaultPrefs => match self.core.vault.root.clone() {
                Some(open) => self.overlay = Some(Overlay::Picker(Picker { kind: PKind::VaultPrefs(open), field: Field::default(), sel: 0 })),
                None => self.note(tr("Open a vault first.").to_string()),
            },
            Act::AskVaultFolder(vault, which) => {
                let now = self.core.vault_folder(&vault, which);
                self.overlay = Some(Overlay::Prompt(Prompt { ask: Ask::VaultFolder(vault, which), field: Field::selected(&now), error: None }));
            }
            Act::VaultSignIn(vault) => match self.core.vault_remote_host(&vault) {
                Some(host) => self.overlay = Some(Overlay::Prompt(Prompt { ask: Ask::VaultUser { vault, host }, field: Field::default(), error: None })),
                None => self.note(tr("This vault has no remote to sign in at (only https:// remotes are signed in at).").to_string()),
            },
            Act::Agent(act) => self.agent_act(act),
            Act::Web(act) => self.web_act(act),
            Act::CollapseAll => self.collapse_all(),
            Act::Reveal => self.reveal(),
            a => match self.focus {
                Focus::Tree if self.left_view == LeftView::Search => self.search_act(a),
                Focus::Tree if self.left_view == LeftView::Bookmarks => self.marks_act(a),
                Focus::Tree => self.tree_act(a),
                Focus::Main if self.editor().is_some() => self.editor_act(a),
                Focus::Main if matches!(self.core.ws.tab(), Tab::Base(_)) => self.base_act(a),
                Focus::Main => self.main_act(a),
                Focus::Right => self.right_act(a),
            },
        }
    }

    // ---------- the editor ----------

    /// Edit the note of the active tab: its editor (made the first time, as it was left
    /// after), in insert or normal mode. Where the reading view was scrolled away from the
    /// cursor, the cursor goes to the top of what it shows.
    fn enter_editor(&mut self, insert: bool) {
        let Some(rel) = edited(&self.core.ws.tab()).cloned() else {
            return self.note(tr("Only a note or a script can be edited.").to_string());
        };
        if self.core.vault.unreadable().contains(&rel) {
            return self.note(
                tr("“{}” could not be read. It is not shown and stays untouched.")
                    .replace("{}", &notes_core::paths::rel_str(&rel)),
            );
        }
        let Some((text, rev)) = self.source(&rel).map(|(t, r)| (t.to_string(), r)) else {
            return;
        };
        if self.core.ws.mode() == Mode::Reading {
            self.run(Command::ToggleReading);
        }
        let Some(id) = self.active_id() else { return };
        self.pull();
        let clip = self.clip.clone();
        if self.editors.get(&id).is_none_or(|e| e.rel != rel) {
            self.editors.insert(id, Ed::new(rel, &text, rev, &clip));
        }
        let row = self.editors[&id].state.borrow().cursor.row;
        let (_, h) = self.main_size();
        let top = self.page().map(|p| {
            let scroll = self.view().scroll;
            let r = p.row_of(row);
            (r < scroll || r >= scroll + h).then(|| p.line_at(scroll))
        });
        let ed = self.editors.get_mut(&id).unwrap();
        if let Some(Some(line)) = top {
            let st = ed.state.get_mut();
            st.cursor = crate::editor::clamp(&st.lines, Index2::new(line, 0));
        }
        ed.on = true;
        if insert {
            ed.state.get_mut().execute(SwitchMode(EditorMode::Insert));
        }
        self.focus = Focus::Main;
    }

    /// Back to the reading view, at the cursor's line; the editor keeps the rest.
    fn leave_editor(&mut self) {
        let Some(ed) = self.editor_mut() else { return };
        ed.settle();
        ed.on = false;
        let row = ed.state.get_mut().cursor.row;
        self.show_line(row);
    }

    /// A key for the editor that has the focus: edtui's (vim's), then the text it made goes
    /// to the core, and a character typed may be replaced as the settings say (smart quotes,
    /// dashes, replacements: `edit::smart_fix`).
    fn edit_key(&mut self, k: KeyEvent) {
        self.clear_note();
        self.dirty = true;
        self.pull();
        let s = &self.core.stored;
        let subst = (s.smart_quotes, s.smart_dashes, s.text_replace);
        let Some(ed) = self.editor_mut() else { return };
        // (edtui takes these keys only: it panics on another, an F key, Shift-Tab…)
        use KeyCode::{
            Backspace, Char, Delete, Down, End, Enter, Esc, Home, Left, PageDown, PageUp, Right,
            Tab, Up,
        };
        if !matches!(
            k.code,
            Char(_)
                | Enter
                | Esc
                | Backspace
                | Delete
                | Tab
                | Left
                | Right
                | Up
                | Down
                | Home
                | End
                | PageUp
                | PageDown
        ) {
            return;
        }
        let typed = ed.vim() == Vim::Insert
            && matches!(k.code, KeyCode::Char(_))
            && !k
                .modifiers
                .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT);
        ed.keys.on_key_event(k, ed.state.get_mut());
        self.push();
        if typed && (subst.0 || subst.1 || subst.2) {
            self.change(move |text, ci| edit::smart_fix(text, ci, subst));
        }
    }

    /// Change the text of the editor shown as `f` says (from the text and the cursor, the new
    /// cursor; none: nothing changed), and give it to the core. Done through edtui
    /// (`Ed::edit`): `u` and `.` take it with the insert session it is in.
    fn change(&mut self, f: impl Fn(&mut String, usize) -> Option<usize> + 'static) {
        self.pull();
        let Some(ed) = self.editor_mut() else { return };
        ed.edit(f);
        self.push();
    }

    /// What the keys of the editor's own places do (`Ctx::Editor`, `Ctx::Complete`).
    fn editor_act(&mut self, a: Act) {
        match a {
            Act::LeaveEditor => self.leave_editor(),
            Act::VimEscape => self.edit_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)),
            // (a script: the next line indented as Python reads it; a tab key is four blanks)
            Act::NewLine if self.editing_script() => {
                self.change(|text, ci| Some(notes_core::script::on_enter(text, ci)))
            }
            Act::Indent(true) if self.editing_script() => {
                self.change(|text, ci| Some(notes_core::script::indent(text, ci)))
            }
            Act::Indent(false) if self.editing_script() => {}
            Act::NewLine => self.change(|text, ci| Some(edit::on_enter(text, ci))),
            Act::Indent(more) => {
                let list = self
                    .editor()
                    .zip(self.core.ws.current())
                    .and_then(|(e, rel)| {
                        self.core
                            .vault
                            .note(&rel)
                            .map(|n| edit::list_line(&n.text, e.ci()))
                    });
                match list {
                    Some(true) => {
                        self.change(move |text, ci| Some(edit::indent_line(text, ci, more)))
                    }
                    _ if more => self.edit_key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE)),
                    _ => {}
                }
            }
            Act::Up | Act::Down | Act::Pick | Act::Dismiss => {
                let Some(o) = self.offer() else { return };
                let Some(ed) = self.editor_mut() else { return };
                let n = o.items.len();
                ed.pick = ed.pick.min(n - 1);
                match a {
                    Act::Down => ed.pick = (ed.pick + 1) % n,
                    Act::Up => ed.pick = (ed.pick + n - 1) % n,
                    Act::Dismiss => ed.dismissed = Some(o.query),
                    _ => {
                        let i = std::mem::take(&mut ed.pick);
                        // (where the query starts is taken from the cursor each time: `.`
                        // takes the entry again after the same query typed elsewhere)
                        let back = ed.ci().saturating_sub(o.start);
                        self.change(move |text, ci| {
                            let o = Offer {
                                start: ci.saturating_sub(back),
                                ..o.clone()
                            };
                            Some(edit::take(text, ci, &o, i).1)
                        });
                    }
                }
            }
            _ => {}
        }
    }

    /// The buffer of the editor shown goes to the core where it is not the note's text any
    /// more (`Command::SetText`): the core holds every edit at once, and saves it shortly.
    fn push(&mut self) {
        let Some(id) = self.active_id() else { return };
        let Some(ed) = self.editors.get_mut(&id) else {
            return;
        };
        let Some(n) = self.core.vault.note(&ed.rel) else {
            // a script: held here, and pending in the vault like any edit
            let rel = ed.rel.clone();
            if self.docs.scripts.text(&rel).is_some_and(|t| !ed.holds(t))
                && self.docs.scripts.edit(&rel, ed.text())
            {
                self.docs.changes += 1;
                self.core.vault.edit_doc(&rel);
                ed.rev = self.docs.scripts.rev(&rel).unwrap_or_default();
                self.dirty = true;
            }
            return;
        };
        if ed.holds(&n.text) {
            return;
        }
        let c = Command::SetText {
            rel: ed.rel.clone(),
            text: ed.text(),
        };
        let fx = self.core.run(c, &mut self.docs);
        // (the note holds the buffer's text now; an editor of the same note in another tab
        // sees another text than its own, and takes it: `pull`, from `take_in`)
        if let Some(n) = self.core.vault.note(&ed.rel) {
            ed.rev = n.rev;
        }
        self.take_in(fx);
    }

    /// Each editor takes its note's text where the core changed it otherwise (reloaded from
    /// disk, changed by a command, a conflict answered, typed in another tab of the same
    /// note): the two are compared only when the note holds another text than when they were
    /// last the same (`Note::rev`). An edit of one note compares no other note's buffer:
    /// this runs with every key.
    fn pull(&mut self) {
        for ed in self.editors.values_mut() {
            let held = match self.core.vault.note(&ed.rel) {
                Some(n) => Some((n.text.as_str(), n.rev)),
                None => self
                    .docs
                    .scripts
                    .text(&ed.rel)
                    .zip(self.docs.scripts.rev(&ed.rel)),
            };
            let Some((text, rev)) = held else { continue };
            if ed.rev == rev {
                continue;
            }
            #[cfg(test)]
            {
                self.compared += 1;
            }
            if !ed.holds(text) {
                ed.reload(text, &self.clip);
            }
            ed.rev = rev;
        }
    }

    /// The answer for the first conflict (`Vault::answer_conflict`, as the window's dialog).
    fn answer(&mut self, reload: bool) {
        let Some(rel) = self.core.vault.conflicts().first().cloned() else {
            return;
        };
        let mut fx = self
            .core
            .vault
            .answer_conflict(&rel, reload, &mut self.docs);
        // a canvas held only for that edit (its cards followed a file) is let go with it;
        // the other edits wait for their own save
        fx.extend(self.core.vault.release_held(&mut self.docs));
        let fx = self.core.settle(fx, &mut self.docs);
        self.take_in(fx);
    }

    /// Save now, all of it (`Core::save`): the pending edits (a conflict's waits for its
    /// answer), and the tabs and the settings as they are, as a quit would save them: what
    /// was opened or set since the last save is in the settings once this says so. Where
    /// they hold nothing new, nothing is written and no lock asked for (a start with
    /// nothing done has nothing to save here either); a failure to write them is told, at
    /// each such save while it lasts.
    ///
    /// “All saved.” is said only where that is so: no edit is left pending, none waits for
    /// the answer to a conflict (its question is the one shown then), and the settings are
    /// written.
    fn save_now(&mut self) {
        let fx = self.core.save(&mut self.docs);
        self.take_in(fx);
        let vault = &self.core.vault;
        if self.msg.is_some()
            || vault.saves_waiting()
            || vault.relinks_waiting() > 0
            || !vault.conflicts().is_empty()
            || self.core.settings_error().is_some()
        {
            return;
        }
        self.note(tr("All saved.").to_string());
    }

    /// The program is about to be stopped for the shell (Ctrl-z, SIGTSTP), and may never be
    /// continued: the edits, the tabs and the settings are saved as on quitting. An edit a
    /// save cannot write (the write fails, or a conflict about its file waits for an answer)
    /// stays pending here as it is, with its conflict, and a copy of it is kept where it
    /// outlasts the program (`Vault::keep_copies`: a draft next to the file, else a
    /// snapshot; it stays there). False where one could be kept nowhere: the user is told, and the program
    /// must not be stopped.
    pub fn before_stop(&mut self) -> bool {
        self.push();
        // (a lock another program holds on the settings is waited for here: once stopped,
        // the program cannot look again)
        let fx = self.core.save_at_once(&mut self.docs);
        self.take_in(fx);
        let (all, fx) = self.core.vault.keep_copies(&self.docs);
        if !all {
            self.take_in(fx);
            let why = self.msg.take().map(|m| m.text).unwrap_or_default();
            self.msg = Some(Msg {
                text: format!(
                    "{} {why}",
                    tr("Not stopped: an edit could be kept nowhere.")
                ),
                error: true,
                file: None,
                until: None,
                settings: false,
            });
        }
        self.dirty = true;
        all
    }

    /// The program was continued (`fg`). The edits that were pending are still held here and
    /// wait for their save or their answer as before; the copies made of them stay where
    /// they are (nothing is removed: what stands under such a name by now may be another
    /// program's file, or the user's), and stand for the same text at the next stop. What
    /// other programs did to the vault meanwhile is read: a file changed under an edit is
    /// a conflict, the others are shown as they are now.
    pub fn after_stop(&mut self) {
        let fx = self.core.rescan(&mut self.docs);
        self.take_in(fx);
        self.pull();
        self.dirty = true;
    }

    /// The terminal is gone (a hangup, a signal to end, the input ended): what can be saved
    /// is saved, and the app ends; there is no one left to ask. The edits and the settings
    /// are each tried for themselves (`Core::end`): the tabs and the settings are written
    /// also where an edit could be kept nowhere. What could not be saved is said for whoever
    /// started the program (`left_unsaved`; both where both failed): the app does not end as
    /// one that saved all. An app the user left by their own word is not ended again here.
    ///
    /// A lock another program holds on the settings is waited for, as there is no later
    /// try, but for `END_LOCK_WAIT` at most: who ends the program may not wait for long.
    pub fn hangup(&mut self) {
        if !self.quit {
            let (ended, fx) = self.core.end(END_LOCK_WAIT, &mut self.docs);
            let mut left = vec![];
            if !ended.kept {
                // (each says its file and the system's reason)
                left.push(format!("the program ended with changes that could be saved nowhere, and they are lost: {}", ended.lost.join(" ")));
            }
            match &ended.settings {
                Some(e) if ended.kept => left.push(format!("the program ended without saving the settings and the open tabs ({e}); the notes are saved")),
                Some(e) => left.push(format!("the settings and the open tabs could not be saved either ({e})")),
                None => {}
            }
            if let Some(e) = &ended.sessions {
                left.push(format!(
                    "what was last said to the agent could not be kept ({e})"
                ));
            }
            self.left_unsaved = (!left.is_empty()).then(|| left.join("; "));
            self.take_in(fx);
        }
        self.quit = true;
    }

    /// A move in the tree.
    fn tree_act(&mut self, a: Act) {
        let rows = self.tree_rows();
        if rows.is_empty() {
            return;
        }
        let i = self.tree_index(&rows);
        let h = self
            .areas()
            .and_then(|a| a.left)
            .map_or(10, |r| draw::list_area(r, true).height as usize)
            .max(1);
        let to = |n: usize| n.min(rows.len() - 1);
        let row = &rows[i];
        let sel = match a {
            Act::Down => to(i + 1),
            Act::Up => i.saturating_sub(1),
            Act::PageDown => to(i + h),
            Act::PageUp => i.saturating_sub(h),
            Act::HalfDown => to(i + (h / 2).max(1)),
            Act::HalfUp => i.saturating_sub((h / 2).max(1)),
            Act::Top => 0,
            Act::Bottom => rows.len() - 1,
            Act::Left => {
                if row.open == Some(true) {
                    self.core.ws.collapsed.insert(row.path.clone());
                    i
                } else {
                    let up = row.path.parent().filter(|p| !p.as_os_str().is_empty());
                    up.and_then(|p| rows.iter().position(|r| r.path == p))
                        .unwrap_or(i)
                }
            }
            Act::Right => match row.open {
                Some(false) => {
                    self.core.ws.collapsed.remove(&row.path);
                    i
                }
                Some(true) => to(i + 1),
                // (on into the note, as Enter: h there comes back)
                None => return self.tree_act(Act::Enter),
            },
            Act::Enter | Act::EnterNewTab => match row.open {
                Some(open) => {
                    if open {
                        self.core.ws.collapsed.insert(row.path.clone());
                    } else {
                        self.core.ws.collapsed.remove(&row.path);
                    }
                    i
                }
                None => {
                    self.run(Command::Open {
                        rel: row.path.clone(),
                        new_tab: a == Act::EnterNewTab,
                    });
                    if self.msg.as_ref().is_none_or(|m| !m.error) {
                        self.focus = Focus::Main;
                    }
                    i
                }
            },
            _ => i,
        };
        let rows = self.tree_rows();
        let sel = sel.min(rows.len().saturating_sub(1));
        self.tree_sel = rows.get(sel).map(|r| r.path.clone());
        self.tree_top = keep_in_sight(self.tree_top, sel, h);
    }

    /// A move in the note.
    pub(crate) fn main_act(&mut self, a: Act) {
        let (_, h) = self.main_size();
        let Some(page) = self.page() else { return };
        let max = page.lines.len().saturating_sub(h);
        let mut v = self.view();
        match a {
            Act::Down => v.scroll += 1,
            Act::Up => v.scroll = v.scroll.saturating_sub(1),
            Act::HalfDown => v.scroll += h / 2,
            Act::HalfUp => v.scroll = v.scroll.saturating_sub(h / 2),
            Act::PageDown => v.scroll += h.saturating_sub(1).max(1),
            Act::PageUp => v.scroll = v.scroll.saturating_sub(h.saturating_sub(1).max(1)),
            Act::Top => v.scroll = 0,
            Act::Bottom => v.scroll = max,
            Act::Align(at) => {
                // (the reading view has no cursor: the link selected stands for it)
                let Some(row) = v.link.and_then(|i| page.links.get(i)).map(|l| l.row) else {
                    return self.note(tr("Move to a link or a task first (n, N).").to_string());
                };
                v.scroll = match at {
                    Align::Top => row,
                    Align::Middle => row.saturating_sub(h / 2),
                    Align::Bottom => row.saturating_sub(h.saturating_sub(1)),
                };
            }
            Act::NextLink | Act::PrevLink => {
                let n = page.links.len();
                if n == 0 {
                    return self.note(tr("No links or tasks in this note.").to_string());
                }
                let next = match (v.link, a == Act::NextLink) {
                    (Some(i), true) => (i + 1) % n,
                    (Some(i), false) => (i + n - 1) % n,
                    // the first one in sight, or the last one above it
                    (None, true) => page
                        .links
                        .iter()
                        .position(|l| l.row >= v.scroll)
                        .unwrap_or(0),
                    (None, false) => page
                        .links
                        .iter()
                        .rposition(|l| l.row < v.scroll + h)
                        .unwrap_or(n - 1),
                };
                v.link = Some(next);
                let row = page.links[next].row;
                if row < v.scroll || row >= v.scroll + h {
                    v.scroll = row.saturating_sub(h / 3);
                }
            }
            Act::Enter => {
                let Some(l) = v.link.and_then(|i| page.links.get(i)) else {
                    return self.note(tr("Move to a link or a task first (n, N).").to_string());
                };
                match l.target.clone() {
                    // (from the trash only to a file that is there: nothing is made from it)
                    Target::Wiki(t)
                        if self.core.ws.tab() == Tab::Trash
                            && self.core.vault.trash_link(&t).is_none() =>
                    {
                        return self.note(
                            tr("A link in the trash opens only a file that is in the vault.")
                                .to_string(),
                        );
                    }
                    Target::Wiki(t) => return self.run(Command::OpenLink(t)),
                    // (a Markdown link to no file of the vault: from the trash, no address)
                    Target::Url(u)
                        if self.core.ws.tab() == Tab::Trash
                            && !["http://", "https://"]
                                .iter()
                                .any(|w| u.trim_start().to_lowercase().starts_with(w)) =>
                    {
                        return self.note(
                            tr("A link in the trash opens only a file that is in the vault.")
                                .to_string(),
                        );
                    }
                    // (a browser here may be on another machine than the user)
                    Target::Url(u) => return self.note(format!("{} {u}", tr("Web link:"))),
                    Target::Task(line) => {
                        if let Some(rel) = self.core.ws.current().filter(|_| !self.unreadable()) {
                            self.run(Command::ToggleTask { rel, line });
                        }
                        return;
                    }
                    Target::Open(rel) => {
                        return self.run(Command::Open {
                            rel,
                            new_tab: false,
                        });
                    }
                    Target::Section { rel, frag } => {
                        // that very file, shown at the heading or block where it is a note
                        // that has it (as `Command::OpenLink` shows one of the note shown)
                        let line = self
                            .core
                            .vault
                            .note(&rel)
                            .and_then(|n| {
                                notes_core::md::section(
                                    &n.text.split('\n').collect::<Vec<_>>(),
                                    &frag,
                                )
                            })
                            .map(|(s, _)| s);
                        return self.run(match line {
                            Some(line) => Command::OpenAt {
                                rel,
                                line,
                                new_tab: false,
                            },
                            None => Command::Open {
                                rel,
                                new_tab: false,
                            },
                        });
                    }
                    Target::Prop(key) => {
                        if let Some(rel) = self.core.ws.current() {
                            self.edit_prop(rel, key);
                        }
                        return;
                    }
                }
            }
            _ => return,
        }
        v.scroll = v.scroll.min(max);
        *self.view_mut() = v;
    }

    /// A move in the right sidebar.
    fn right_act(&mut self, a: Act) {
        let n = self.right_len();
        // (on its list, also where that changed while the sidebar was out of sight)
        self.right_sel = self.right_sel.min(n.saturating_sub(1));
        let mut sel = self.right_sel;
        let h = self
            .areas()
            .and_then(|a| a.right)
            .map_or(10, |r| draw::list_area(r, false).height as usize)
            .max(1);
        if list_move(&mut sel, n, &a, h) {
            self.right_sel = sel;
            return;
        }
        match a {
            Act::Left | Act::Right => {
                let i = RIGHT_VIEWS
                    .iter()
                    .position(|v| *v == self.right_view)
                    .unwrap_or(0);
                let n = RIGHT_VIEWS.len();
                self.right_view = RIGHT_VIEWS[if a == Act::Right {
                    (i + 1) % n
                } else {
                    (i + n - 1) % n
                }];
                self.right_sel = 0;
            }
            Act::Enter | Act::EnterNewTab => {
                // (a vault in no repository: one is made of its folder)
                if self.right_view == RightView::Git
                    && self
                        .core
                        .git
                        .as_ref()
                        .is_some_and(|git| *git.state() == notes_core::git::State::NoRepo)
                {
                    return self.run(Command::GitInit);
                }
                let go = if crate::git::lists(self.right_view) {
                    self.git_go(self.right_sel)
                } else {
                    App::go_of(self.right_rows(), self.right_sel)
                };
                if let Some(go) = go {
                    self.side_go(go, a == Act::EnterNewTab);
                }
            }
            _ => {}
        }
    }

    /// A move in the search of the left sidebar: from the line typed into to the results, in
    /// the results; a result opened where it was found.
    fn search_act(&mut self, a: Act) {
        if self.search_typing {
            if matches!(a, Act::Enter | Act::Down) {
                self.search_typing = false;
                self.search_sel = 0;
            }
            return;
        }
        let rows = self.search_rows();
        // (on its list, also where that changed while the search was out of sight)
        self.search_sel = self.search_sel_in(&rows);
        let h = self
            .areas()
            .and_then(|a| a.left)
            .map_or(10, |r| r.height.saturating_sub(2) as usize)
            .max(1);
        let mut sel = self.search_sel;
        if list_move(
            &mut sel,
            rows.iter().filter(|r| r.go.is_some()).count(),
            &a,
            h,
        ) {
            self.search_sel = sel;
        } else if let (Act::Enter | Act::EnterNewTab, Some(go)) =
            (&a, App::go_of(rows, self.search_sel))
        {
            self.side_go(go, a == Act::EnterNewTab);
            if self.msg.as_ref().is_none_or(|m| !m.error) {
                self.focus = Focus::Main;
            }
        }
    }

    /// A move in the bookmarks of the left sidebar.
    fn marks_act(&mut self, a: Act) {
        let rows = self.mark_rows();
        let mut sel = self.mark_sel;
        let h = self
            .areas()
            .and_then(|a| a.left)
            .map_or(10, |r| draw::list_area(r, true).height as usize)
            .max(1);
        if list_move(
            &mut sel,
            rows.iter().filter(|r| r.go.is_some()).count(),
            &a,
            h,
        ) {
            self.mark_sel = sel;
        } else if let (Act::Enter | Act::EnterNewTab, Some(go)) =
            (&a, App::go_of(rows, self.mark_sel))
        {
            self.side_go(go, a == Act::EnterNewTab);
            if self.msg.as_ref().is_none_or(|m| !m.error) {
                self.focus = Focus::Main;
            }
        }
    }

    /// Follow an entry of a sidebar list.
    fn side_go(&mut self, go: Go, new_tab: bool) {
        match go {
            Go::Open(rel) => self.run(Command::Open { rel, new_tab }),
            Go::At(rel, line) => self.run(Command::OpenAt { rel, line, new_tab }),
            Go::Line(line) => self.show_line(line),
            Go::Link(t) => self.run(Command::OpenLink(t)),
            Go::Folder(rel) => self.reveal_at(rel),
            Go::Commit(rel, id) => self.open_commit(rel, id, new_tab),
            Go::Uncommitted(rel) => self.open_uncommitted(rel, new_tab),
            Go::MoreHistory => self.run(Command::GitLogMore),
            Go::Tag(t) => {
                // as the window's: the search, for the tag
                self.search = Field::new(&t);
                (
                    self.left,
                    self.left_view,
                    self.focus,
                    self.search_typing,
                    self.search_sel,
                ) = (true, LeftView::Search, Focus::Tree, false, 0);
            }
        }
    }

    /// Show the left sidebar on `v`, or hide it where it shows that and has the focus; the
    /// search is shown and typed into.
    fn show_left(&mut self, v: LeftView) {
        if v == LeftView::Search {
            (self.left, self.left_view, self.focus, self.search_typing) =
                (true, v, Focus::Tree, true);
            self.search.all = false;
        } else if self.left && self.left_view == v {
            self.left = false;
            if self.focus == Focus::Tree {
                self.focus = Focus::Main;
            }
        } else {
            (self.left, self.left_view, self.focus) = (true, v, Focus::Tree);
        }
    }

    // ---------- pickers, prompts, questions ----------

    fn open_picker(&mut self, kind: PKind) {
        if !pick::can_open(self, &kind) {
            return self.note(
                tr(if kind == PKind::Templates {
                    "Open a note first."
                } else {
                    "No file is shown."
                })
                .to_string(),
            );
        }
        self.agent_picker_opened(&kind);
        if kind == PKind::Settings {
            crate::web::look_again(self);
        }
        self.overlay = Some(Overlay::Picker(Picker {
            kind,
            field: Field::default(),
            sel: 0,
        }));
    }

    /// The rows of the picker's list that are in sight at once.
    pub fn picker_rows(&self) -> usize {
        (self.size.1 as usize).saturating_sub(8).max(1)
    }

    /// Keys of a picker: move, take (in a new tab), close.
    fn picker_act(&mut self, a: Act) {
        let Some(Overlay::Picker(p)) = &self.overlay else {
            return;
        };
        let items = pick::items(self, p);
        let h = self.picker_rows();
        let Some(Overlay::Picker(p)) = &mut self.overlay else {
            return;
        };
        // (the entry taken is the one drawn selected: within the entries there are now, as
        // the drawing keeps it — fewer of them after a change of a list that stays open)
        p.sel = p.sel.min(items.len().saturating_sub(1));
        if list_move(&mut p.sel, items.len(), &a, h) {
            return;
        }
        match a {
            Act::Enter | Act::EnterNewTab => {
                let Some(it) = items.into_iter().nth(p.sel) else {
                    return;
                };
                let again = p.clone();
                self.overlay = None;
                // a setting changed, a vault taken off the list: the list stays, as the window's page does
                let reopen = match (&again.kind, &it.act) {
                    (
                        PKind::Settings | PKind::ManageVaults,
                        Act::Cmd(
                            Command::SetPref(_) | Command::ForgetVault(_) | Command::AgentWeb(_),
                        ),
                    ) => Some(again),
                    // (an engine taken off the list, the app's own list again: the list stays)
                    (PKind::WebEngines, Act::Web(crate::web::WebAct::Engines(..))) => Some(again),
                    // (the engine chosen: back to the settings, at its entry)
                    (PKind::WebEngine, _) => Some(Picker {
                        kind: PKind::Settings,
                        field: Field::default(),
                        sel: pick::settings(self)
                            .iter()
                            .position(|(n, ..)| *n == crate::web::ENGINE)
                            .unwrap_or(0),
                    }),
                    (PKind::VaultPrefs(_), Act::Cmd(Command::VaultSignOut { .. })) => Some(again),
                    // (a setting of the agent that is turned over, a session deleted)
                    (
                        PKind::Settings,
                        Act::Agent(
                            crate::agent::AgentAct::Kind
                            | crate::agent::AgentAct::Effort
                            | crate::agent::AgentAct::Vision
                            | crate::agent::AgentAct::Test
                            | crate::agent::AgentAct::Revoke(_),
                        ),
                    ) => Some(again),
                    (PKind::AgentSessions, Act::Cmd(Command::AgentDelete(_))) => {
                        Some(Picker { sel: 0, ..again })
                    }
                    (PKind::Language, _) => Some(Picker {
                        kind: PKind::Settings,
                        field: Field::default(),
                        sel: pick::settings(self)
                            .iter()
                            .position(|(n, ..)| *n == "Language")
                            .unwrap_or(0),
                    }),
                    _ => None,
                };
                self.apply(if a == Act::EnterNewTab {
                    pick::in_new_tab(it.act)
                } else {
                    it.act
                });
                if let Some(mut p) = reopen.filter(|_| self.overlay.is_none()) {
                    p.sel = p.sel.min(pick::items(self, &p).len().saturating_sub(1));
                    self.overlay = Some(Overlay::Picker(p));
                }
            }
            Act::Escape => self.overlay = None,
            _ => {}
        }
    }

    /// Ask for a new name of `rel`: its name offered, selected (typing replaces it).
    fn ask_rename(&mut self, rel: PathBuf) {
        let name = if self.core.vault.folders.contains(&rel) {
            rel.file_name()
        } else {
            rel.file_stem()
        }
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
        self.overlay = Some(Overlay::Prompt(Prompt {
            ask: Ask::Rename(rel),
            field: Field::selected(&name),
            error: None,
        }));
    }

    /// Where what a prompt says under its line (`text`, in `rows` with `room` in sight)
    /// starts: as it was scrolled, where it is that text still; else at its start.
    pub(crate) fn prompt_scroll(&self, text: &str, rows: usize, room: usize) -> usize {
        let (was, at) = &self.prompt_scrolled;
        if was == text {
            (*at).min(rows.saturating_sub(room))
        } else {
            0
        }
    }

    /// Where what a prompt said was scrolled is the open prompt's: with none open (it was
    /// answered, given up or replaced) the next starts at its top, the same one again too.
    fn prompt_gone(&mut self) {
        if !matches!(self.overlay, Some(Overlay::Prompt(_))) && self.prompt_scrolled.1 != 0 {
            self.prompt_scrolled = (String::new(), 0);
        }
    }

    /// Keys of a prompt: the answer given (one the core does not take keeps the prompt open,
    /// saying why), what it says under its line scrolled, or none.
    fn prompt_act(&mut self, a: Act) {
        let Some(Overlay::Prompt(p)) = &self.overlay else {
            return;
        };
        let p = p.clone();
        match a {
            Act::PageDown | Act::PageUp => {
                let (text, rows, room) = draw::prompt_said(self, &p);
                let at = self.prompt_scroll(&text, rows.len(), room);
                let at = if a == Act::PageDown {
                    (at + room).min(rows.len().saturating_sub(room))
                } else {
                    at.saturating_sub(room)
                };
                self.prompt_scrolled = (text, at);
                self.dirty = true;
            }
            Act::Escape => {
                self.overlay = None;
                // (a clone that waits for this sign-in is given up with it: a sign-in
                // at that host later clones nothing)
                if matches!(p.ask, Ask::GitUser(_) | Ask::GitSecret { .. })
                    && self.core.git_doing().is_none()
                {
                    let fx = self.core.run(Command::GitCancel, &mut self.docs);
                    self.take_in(fx);
                }
            }
            Act::Enter => {
                let text = p.field.text.clone();
                // what the answer runs (the effects, or why it is not taken), and what comes after
                let mut then: Option<Overlay> = None;
                let done: Result<Vec<Effect>, String> = match &p.ask {
                    Ask::Rename(rel) => Ok(self.core.run(Command::Rename { rel: rel.clone(), name: text }, &mut self.docs)),
                    Ask::Folder if text.trim().is_empty() => Err(tr("Type the folder of a vault.").to_string()),
                    Ask::Folder => match self.core.switch_vault(notes_core::paths::typed_dir(&text), &mut self.docs) {
                        (false, fx) if !fx.iter().any(|e| matches!(e, Effect::Error { .. })) => {
                            self.take_in(fx);
                            Err(tr("Type the folder of a vault.").to_string())
                        }
                        (_, fx) => Ok(fx),
                    },
                    Ask::Prop(rel, key) => {
                        let prop = self.core.vault.note(rel).and_then(|n| notes_core::props::parse(&n.text)).and_then(|(ps, _)| ps.into_iter().find(|x| x.key == *key));
                        match prop.map(|prop| notes_core::props::typed(&prop, &text)) {
                            Some(Ok(val)) => Ok(self.core.run(Command::SetProperty { rel: rel.clone(), key: key.clone(), value: Some(val) }, &mut self.docs)),
                            Some(Err(why)) => Err(tr(why).to_string()),
                            None => Err(tr("This property cannot be edited here.").to_string()),
                        }
                    }
                    Ask::NewProp(rel) => {
                        let key = text.trim().to_string();
                        let fx = self.core.run(Command::AddProperty { rel: rel.clone(), key: key.clone() }, &mut self.docs);
                        // the value next, as the window's row asks for it (a list's items one by one there)
                        then = Some(Overlay::Prompt(Prompt { ask: Ask::Prop(rel.clone(), key), field: Field::default(), error: None }));
                        Ok(fx)
                    }
                    // (one thing at a time: what is typed stays in the prompt until it can be taken)
                    Ask::GitCommit | Ask::GitEmail(_) | Ask::GitRemote if self.core.git_doing().is_some() => Err(tr("Something else is being done with the repository. Try again when it is finished.").to_string()),
                    Ask::GitCommit => {
                        self.git_message = text.clone();
                        Ok(self.core.run(Command::GitCommit { message: text }, &mut self.docs))
                    }
                    Ask::GitName | Ask::GitEmail(_) if text.trim().is_empty() => Err(tr("A name and an e-mail address are both needed, without <, > or line breaks.").to_string()),
                    Ask::GitName => {
                        let known = self.core.git_outcome().and_then(|(_, outcome)| if let notes_core::git::Outcome::NeedsIdentity { email, .. } = outcome { Some(email.clone()) } else { None }).unwrap_or_default();
                        then = Some(Overlay::Prompt(Prompt { ask: Ask::GitEmail(text.trim().to_string()), field: Field::new(&known), error: None }));
                        Ok(vec![])
                    }
                    Ask::GitEmail(name) => Ok(self.core.run(Command::GitIdentity { name: name.clone(), email: text }, &mut self.docs)),
                    Ask::GitRemote => Ok(self.core.run(Command::GitSetRemote { url: text }, &mut self.docs)),
                    // a clone: the address, then the name (as the address ends, where the
                    // user types no other), then where the folder goes
                    Ask::CloneUrl if text.trim().is_empty() => Err(tr("Type the address of the repository.").to_string()),
                    Ask::CloneUrl => {
                        then = Some(Overlay::Prompt(Prompt { ask: Ask::CloneName(text.trim().to_string()), field: Field::new(&notes_core::git::clone_name(&text)), error: None }));
                        Ok(vec![])
                    }
                    Ask::CloneName(_) if text.trim().is_empty() => Err(tr("Type the name of the folder the clone goes into.").to_string()),
                    Ask::CloneName(url) => {
                        then = Some(Overlay::Prompt(Prompt { ask: Ask::CloneParent { url: url.clone(), name: text.trim().to_string() }, field: Field::new(&vault_home()), error: None }));
                        Ok(vec![])
                    }
                    Ask::CloneParent { .. } if text.trim().is_empty() => Err(tr("Type the folder the vault goes into.").to_string()),
                    Ask::CloneParent { .. } if self.core.git_doing().is_some() => Err(tr("Something else is being done with the repository. Try again when it is finished.").to_string()),
                    Ask::CloneParent { url, name } => Ok(self.core.run(Command::GitClone { url: url.clone(), parent: notes_core::paths::typed_dir(&text), name: name.clone() }, &mut self.docs)),
                    Ask::GitUser(host) => {
                        then = Some(Overlay::Prompt(Prompt { ask: Ask::GitSecret { host: host.clone(), user: text.trim().to_string() }, field: Field::default(), error: None }));
                        Ok(vec![])
                    }
                    Ask::GitSecret { .. } if text.is_empty() => Err(tr("A password or token is needed to sign in.").to_string()),
                    Ask::GitSecret { .. } if self.core.git_doing().is_some() => Err(tr("Something else is being done with the repository. Try again when it is finished.").to_string()),
                    Ask::GitSecret { host, user } => Ok(self.core.run(Command::GitSignIn { host: Some(host.clone()), user: user.clone(), secret: notes_core::secrets::Secret::new(text) }, &mut self.docs)),
                    Ask::VaultFolder(vault, which) => {
                        then = Some(Overlay::Picker(Picker { kind: PKind::VaultPrefs(vault.clone()), field: Field::default(), sel: notes_core::settings::VaultFolder::ALL.iter().position(|w| w == which).unwrap_or(0) }));
                        Ok(self.core.run(Command::SetVaultFolder { vault: vault.clone(), which: *which, folder: text }, &mut self.docs))
                    }
                    Ask::VaultUser { vault, host } => {
                        then = Some(Overlay::Prompt(Prompt { ask: Ask::VaultSecret { vault: vault.clone(), host: host.clone(), user: text.trim().to_string() }, field: Field::default(), error: None }));
                        Ok(vec![])
                    }
                    Ask::VaultSecret { .. } if text.is_empty() => Err(tr("A password or token is needed to sign in.").to_string()),
                    Ask::VaultSecret { .. } if self.core.git_doing().is_some() => Err(tr("Something else is being done with the repository. Try again when it is finished.").to_string()),
                    Ask::VaultSecret { vault, user, .. } => {
                        then = Some(Overlay::Picker(Picker { kind: PKind::VaultPrefs(vault.clone()), field: Field::default(), sel: 0 }));
                        Ok(self.core.run(Command::VaultSignIn { vault: vault.clone(), user: user.clone(), secret: notes_core::secrets::Secret::new(text) }, &mut self.docs))
                    }
                    Ask::VaultName if text.trim().is_empty() => Err(tr("Type the name of the vault.").to_string()),
                    Ask::VaultName => {
                        then = Some(Overlay::Prompt(Prompt { ask: Ask::VaultParent(text.trim().to_string()), field: Field::new(&vault_home()), error: None }));
                        Ok(vec![])
                    }
                    Ask::VaultParent(_) if text.trim().is_empty() => Err(tr("Type the folder the vault goes into.").to_string()),
                    Ask::VaultParent(name) => Ok(self.core.run(Command::CreateVault { parent: notes_core::paths::typed_dir(&text), name: name.clone() }, &mut self.docs)),
                    Ask::Script(rel) => Ok(self.core.run(Command::AnswerScript { rel: rel.clone(), answer: text }, &mut self.docs)),
                    Ask::Agent => self.agent_submit(&text),
                    Ask::AgentAnswer => Ok(self.core.run(Command::AgentAnswer(text), &mut self.docs)),
                    Ask::AgentPref(field) => {
                        let done = self.agent_set(*field, &text);
                        if done.is_ok() {
                            let sel = pick::settings(self).iter().position(|(n, ..)| *n == field.name()).unwrap_or(0);
                            then = Some(Overlay::Picker(Picker { kind: PKind::Settings, field: Field::default(), sel }));
                        }
                        done
                    }
                    Ask::EngineName(at) => match self.engine_named(*at, &text) {
                        Ok(next) => {
                            then = Some(next);
                            Ok(vec![])
                        }
                        Err(why) => Err(why),
                    },
                    Ask::EngineUrl { at, name } => match self.engine_typed(*at, &name.clone(), &text) {
                        Ok((fx, next)) => {
                            then = Some(next);
                            Ok(fx)
                        }
                        Err(why) => Err(why),
                    },
                    Ask::Pref(pt) => match pt.pref(&text) {
                        Ok(pref) => {
                            let sel = pick::settings(self).iter().position(|(n, ..)| *n == pt.name()).unwrap_or(0);
                            then = Some(Overlay::Picker(Picker { kind: PKind::Settings, field: Field::default(), sel }));
                            let c = Command::SetPref(pref);
                            let browser = crate::web::changes_browser(&c);
                            let fx = self.core.run(c, &mut self.docs);
                            // (where Ladybird or Obscura is: looked for again, as `run` does)
                            if browser {
                                crate::web::look_again(self);
                            }
                            Ok(fx)
                        }
                        Err(why) => Err(why),
                    },
                };
                let err = match done {
                    Ok(fx) => {
                        let err = fx.iter().find_map(|e| {
                            if let Effect::Error { msg, .. } = e {
                                Some(msg.clone())
                            } else {
                                None
                            }
                        });
                        self.take_in(fx);
                        err
                    }
                    Err(why) => Some(why),
                };
                match err {
                    None => {
                        self.overlay = then;
                        if let Some(Overlay::Prompt(Prompt {
                            ask: Ask::Prop(_, key),
                            ..
                        })) = &self.overlay
                        {
                            let key = key.clone();
                            self.select_prop(&key);
                        }
                    }
                    Some(why) => {
                        // said in the prompt, not in the status bar too
                        self.msg = None;
                        if let Some(Overlay::Prompt(p)) = &mut self.overlay {
                            p.error = Some(why);
                        }
                    }
                }
            }
            _ => {}
        }
    }

    /// Run a command with what the terminal does around it, as the window does: a new note
    /// or folder is named at once (the window's title field, its folder's name field), a
    /// template or a base goes in after the line of the editor's cursor.
    pub fn command(&mut self, c: Command) {
        match c {
            Command::NewNote(_) => {
                let fx = self.core.run(c, &mut self.docs);
                let made = fx.iter().find_map(|e| {
                    if let Effect::Created(rel) = e {
                        Some(rel.clone())
                    } else {
                        None
                    }
                });
                self.take_in(fx);
                if let Some(rel) = made {
                    self.focus = Focus::Main;
                    self.ask_rename(rel);
                }
            }
            Command::NewFolder(parent) => {
                let (made, fx) = self.core.new_folder(&parent, &mut self.docs);
                self.take_in(fx);
                if let Some(rel) = made {
                    for up in rel.ancestors().skip(1) {
                        self.core.ws.collapsed.remove(up);
                    }
                    self.tree_sel = Some(rel.clone());
                    self.ask_rename(rel);
                }
            }
            Command::InsertTemplate { template, .. } => {
                let at = self.insert_at();
                self.run(Command::InsertTemplate { template, at });
            }
            Command::InsertBase { .. } => {
                let at = self.insert_at();
                self.run(Command::InsertBase { at });
            }
            // the trash is a picker here (the window shows it in a tab)
            Command::Show {
                tab: Tab::Trash, ..
            } => {
                self.run(Command::ListTrash);
                self.open_picker(PKind::Trash);
            }
            // (asked first, with the trash as it is now)
            Command::DeleteTrashed(name) => {
                self.run(Command::ListTrash);
                self.overlay = Some(Overlay::Ask(Question::Purge(Some(name))));
            }
            Command::EmptyTrash => {
                self.run(Command::ListTrash);
                self.overlay = Some(Overlay::Ask(Question::Purge(None)));
            }
            Command::RestoreTrashed(_) => {
                self.run(c);
                if let Some(said) = self.core.trash_said.clone() {
                    self.note(said);
                }
            }
            c => self.run(c),
        }
    }

    /// Where something inserted into the note shown goes: after the line of the editor's
    /// cursor; at the end of the note in the reading view.
    fn insert_at(&self) -> Option<usize> {
        self.editor().map(|e| e.state.borrow().cursor.row + 1)
    }

    /// The selection of the editor (visual mode) into a new note, linked in its place.
    fn extract(&mut self) {
        let sel = self.editor().and_then(|e| {
            e.state
                .borrow()
                .selection
                .clone()
                .map(|s| (s, e.rel.clone()))
        });
        let Some((sel, rel)) = sel else {
            return self.note(tr("Select text in the editor first (v, V).").to_string());
        };
        let Some(text) = self.core.vault.note(&rel).map(|n| n.text.clone()) else {
            return;
        };
        let lines = crate::editor::lines_of(&text);
        let (s, e) = (sel.start(), sel.end());
        let (a, b) = if sel.line_mode {
            (
                crate::editor::ci_of(&lines, Index2::new(s.row, 0)),
                crate::editor::ci_of(&lines, Index2::new(e.row, usize::MAX)),
            )
        } else {
            // (the end is the last char selected)
            (
                crate::editor::ci_of(&lines, s),
                crate::editor::ci_of(&lines, e) + 1,
            )
        };
        let byte = |ci: usize| text.char_indices().nth(ci).map_or(text.len(), |(b, _)| b);
        let range = (byte(a), byte(b));
        if let Some(ed) = self.editor_mut() {
            ed.settle();
        }
        self.run(Command::Extract { rel, range });
    }

    /// Scroll the note shown to its line `line`: the row of the block it is in at the top.
    fn show_line(&mut self, line: usize) {
        let Some(page) = self.page() else { return };
        let max = page.lines.len().saturating_sub(self.main_size().1);
        // (the link moved to stays: this is the same note)
        self.view_mut().scroll = page.row_of(line).min(max);
    }

    /// A click: on a tab it is selected; in the tree a row is opened, in the search, the
    /// bookmarks and the right sidebar an entry is (as Enter); elsewhere the panel is focused.
    fn click(&mut self, x: u16, y: u16) {
        let Some(a) = self.areas() else { return };
        let at = Position::new(x, y);
        if a.tabs.contains(at) {
            if let Some(i) = draw::tab_at(self, a.tabs, x) {
                self.run(Command::SelectTab(i));
            }
        } else if let Some(left) = a.left.filter(|r| r.contains(at)) {
            self.focus = Focus::Tree;
            let list = draw::list_area(left, true);
            if !list.contains(at) {
                return;
            }
            match self.left_view {
                LeftView::Files => {
                    let rows = self.tree_rows();
                    if let Some(r) = rows.get(self.tree_top + (y - list.y) as usize) {
                        self.tree_sel = Some(r.path.clone());
                        self.tree_act(Act::Enter);
                    }
                }
                LeftView::Search => {
                    let results = draw::inset(list, 1);
                    if !results.contains(at) {
                        return self.show_left(LeftView::Search);
                    }
                    let rows = self.search_rows();
                    let sel = self.search_sel_in(&rows);
                    if let Some(i) = draw::side_pick(rows, results, sel, y) {
                        (self.search_sel, self.search_typing) = (i, false);
                        self.search_act(Act::Enter);
                    }
                }
                LeftView::Bookmarks => {
                    if let Some(i) = draw::side_pick(self.mark_rows(), list, self.mark_sel, y) {
                        self.mark_sel = i;
                        self.marks_act(Act::Enter);
                    }
                }
            }
        } else if let Some(right) = a.right.filter(|r| r.contains(at)) {
            self.focus = Focus::Right;
            let list = draw::list_area(right, false);
            let picked = if crate::git::lists(self.right_view) {
                self.git_pick(list, y)
            } else {
                draw::side_pick(self.right_rows(), list, self.right_sel, y)
            };
            if let Some(i) = picked {
                self.right_sel = i;
                self.right_act(Act::Enter);
            }
        } else if a.main.contains(at) {
            self.focus = Focus::Main;
        }
    }

    /// The wheel: what is under it scrolls (a list moves its selection, as the keys do).
    fn wheel(&mut self, x: u16, y: u16, down: bool) {
        let Some(a) = self.areas() else { return };
        let at = Position::new(x, y);
        let step = if down { Act::Down } else { Act::Up };
        let focus = self.focus;
        if let Some(left) = a
            .left
            .filter(|r| r.contains(at) && self.left_view == LeftView::Files)
        {
            let h = draw::list_area(left, true).height as usize;
            let max = self.tree_rows().len().saturating_sub(h);
            self.tree_top = if down {
                (self.tree_top + 3).min(max)
            } else {
                self.tree_top.saturating_sub(3)
            };
        } else if a.left.is_some_and(|r| r.contains(at)) {
            let typing = std::mem::take(&mut self.search_typing);
            self.focus = Focus::Tree;
            for _ in 0..3 {
                if self.left_view == LeftView::Search {
                    self.search_act(step.clone())
                } else {
                    self.marks_act(step.clone())
                }
            }
            (self.focus, self.search_typing) = (focus, typing);
        } else if a.right.is_some_and(|r| r.contains(at)) {
            for _ in 0..3 {
                self.right_act(step.clone());
            }
        } else if a.main.contains(at) && self.recovery.is_some() {
            self.recovery_act(if down { Act::PageDown } else { Act::PageUp });
        } else if a.main.contains(at)
            && let Some(ed) = self.editor_mut()
        {
            // the cursor moves three screen rows (over lines wrapped), and the view with it
            let st = ed.state.get_mut();
            st.execute(Move::times(
                if down {
                    Motion::ScreenDown
                } else {
                    Motion::ScreenUp
                },
                3,
            ));
        } else if a.main.contains(at) && matches!(self.core.ws.tab(), Tab::Base(_)) {
            for _ in 0..3 {
                self.base_act(step.clone());
            }
        } else if a.main.contains(at) {
            self.focus = Focus::Main;
            for _ in 0..3 {
                self.main_act(step.clone());
            }
            self.focus = focus;
        }
    }

    /// A note in the status bar, gone again after a while, or with the next key that does
    /// something.
    pub(crate) fn note(&mut self, text: String) {
        self.msg = Some(Msg {
            text,
            error: false,
            file: None,
            until: Some(Instant::now() + NOTE_FOR),
            settings: false,
        });
    }

    fn clear_note(&mut self) {
        if self.msg.as_ref().is_some_and(|m| !m.error) {
            self.msg = None;
        }
    }

    /// Save all and leave (`Core::shutdown`). Where an edit could be kept nowhere, or the
    /// settings and the tabs could not be written, the app stays with every edit and every
    /// conflict as it was, and asks over all else (`quit_ask`, `Ctx::QuitAsk`): y quits all
    /// the same, q tries again (this), Esc stays. Quitting is never given up for by the key
    /// to quit alone, however often it comes.
    fn quit_app(&mut self) {
        let (loss, fx) = self.core.shutdown(&mut self.docs);
        let mut why = told(&fx);
        self.take_in(fx);
        if loss.is_empty() {
            self.end_quit_ask();
            self.quit = true;
            return;
        }
        if why.is_empty() {
            why.extend(self.settings_why());
        }
        self.hold_quit(loss, why);
    }

    /// Why the settings are not written, as the question about a quit held back says it.
    fn settings_why(&self) -> Option<String> {
        self.core
            .settings_error()
            .map(|e| format!("{} ({e})", tr("The settings could not be saved.")))
    }

    // ---------- the core ----------

    /// Run a command of the core, and take in what came of it.
    pub fn run(&mut self, c: Command) {
        let browser = crate::web::changes_browser(&c);
        let fx = self.core.run(c, &mut self.docs);
        self.take_in(fx);
        // (what the settings show of the browsers is looked for again with the host)
        if browser {
            crate::web::look_again(self);
        }
    }

    /// Once a turn of the loop: what changed on disk, the saves that are due (`Core::tick`),
    /// what no tab shows any more let go, a note that is over taken away.
    pub fn tick(&mut self, now: Instant) {
        if self.wake_at.is_some_and(|t| t <= now) {
            self.wake_at = None;
        }
        let was = self.shown_from();
        let git = self.core.git.as_ref().map(|git| git.rev());
        let agent = crate::agent::seen(self);
        // what is shown was made on another day (or second) than it is now: it is made
        // again, without a key and without a change of the vault
        if self.clock_seen().is_some_and(|s| s.due()) {
            self.dirty = true;
        }
        let fx = self.core.tick(now, &mut self.docs);
        self.take_in(fx);
        // what became of the last thing that changed the repository, taken in once
        if let Some((n, outcome)) = self
            .core
            .git_outcome()
            .filter(|(n, _)| *n != self.git_seen)
            .cloned()
        {
            self.git_took(n, outcome);
        }
        // Taken where nothing of the user's would be replaced: no message is kept, or the
        // last suggestion as it came — and not while the prompt is open.
        let typing = matches!(
            &self.overlay,
            Some(Overlay::Prompt(Prompt {
                ask: Ask::GitCommit,
                ..
            }))
        );
        let unchanged = Some(&self.git_message) == self.git_suggested.as_ref();
        let told = self.core.git_suggestion().cloned().unwrap_or_default();
        if let Some((n, text)) = told.text.filter(|(n, _)| *n != self.git_suggestion) {
            self.git_suggestion = n;
            if !typing && (self.git_message.is_empty() || unchanged) {
                (self.git_message, self.git_suggested) = (text.clone(), Some(text));
                self.dirty = true;
            }
        }
        if self.overlay.is_none()
            && let Some(host) = self.git_sign_in_due.take()
        {
            self.overlay = Some(Overlay::Prompt(Prompt {
                ask: Ask::GitUser(host),
                field: Field::default(),
                error: None,
            }));
            self.dirty = true;
        }
        if self.overlay.is_none()
            && let Some((title, detail)) = self.git_problem_due.take()
        {
            self.overlay = Some(Overlay::Ask(Question::GitProblem { title, detail }));
            self.dirty = true;
        }
        // (a merge that stopped at conflicts — and is going on still: one that was
        // concluded or given up meanwhile asks nothing)
        // (asked once the repository is read with that merge in it — which is a moment
        // after the merge stopped —, and not at all once git did something else since)
        // (it is asked about the merge it stopped in, known by the commit that is merged
        // in: not about another one that goes on later, and not once it is over — by a
        // commit, by giving it up, here or with another program)
        let going = self.core.git_conflicts().map(|conflicts| conflicts.merge);
        if self.git_conflicts_due {
            let stopped = matches!(
                self.core.git_outcome(),
                Some((_, notes_core::git::Outcome::Conflicts { .. }))
            );
            if !stopped || going.is_some() {
                (self.git_conflicts_due, self.git_conflicts_for) =
                    (false, going.clone().filter(|_| stopped));
            }
        }
        if self.git_conflicts_for.is_some() && self.git_conflicts_for != going {
            self.git_conflicts_for = None;
        }
        // (and so is the question whether to give a merge up: about the repository as it
        // stood when it was asked — the merge, and the branch and commit it is made into)
        let other = match &self.overlay {
            Some(Overlay::Ask(Question::GitConflicts { merge })) => Some(merge) != going.as_ref(),
            Some(Overlay::Ask(Question::AbortMerge {
                expect: Some(expect),
            })) => going.is_none() || Some(expect) != self.git_standing().as_ref(),
            _ => false,
        };
        if other {
            self.overlay = None;
            self.dirty = true;
        }
        if self.overlay.is_none()
            && let Some(merge) = self.git_conflicts_for.take()
        {
            self.overlay = Some(Overlay::Ask(Question::GitConflicts { merge }));
            self.dirty = true;
        }
        // what waits on the remote: asked about once nothing else is open (never over
        // another question, a picker or a prompt) — and not at all, or no longer, once
        // nothing waits (pulled, here or elsewhere)
        let waits = self
            .core
            .git
            .as_ref()
            .and_then(|git| git.state().repo())
            .and_then(|repo| repo.upstream.as_ref())
            .is_some_and(|upstream| upstream.behind > 0);
        if !waits {
            self.git_incoming_due = false;
            if self.overlay == Some(Overlay::Ask(Question::GitIncoming)) {
                self.overlay = None;
                self.dirty = true;
            }
        }
        if self.overlay.is_none() && std::mem::take(&mut self.git_incoming_due) {
            self.overlay = Some(Overlay::Ask(Question::GitIncoming));
            self.dirty = true;
        }
        // a diff tab is in sight: what it shows is read for it, and again once the file or
        // the repository changed; and what was read for a tab that is closed is let go
        if let Tab::Diff { rel, rev } = self.core.ws.tab()
            && self.main_shown()
            && self.core.git_diff_due(&rel, rev.as_deref())
        {
            self.run(Command::GitDiff { rel, rev });
        }
        // (told whenever the diff tabs that are open are others than before)
        let mark = notes_core::git::diff_tabs_mark(self.core.ws.tabs.iter().map(|t| &t.tab));
        if std::mem::replace(&mut self.diff_tabs, mark) != mark {
            self.run(Command::GitDiffKeep(
                self.core
                    .ws
                    .tabs
                    .iter()
                    .map(|t| t.tab.clone())
                    .filter(|tab| matches!(tab, Tab::Diff { .. }))
                    .collect(),
            ));
        }
        // the history panel is in sight: the history of the file shown is read for it, and
        // again once the repository has a new commit
        if self.right_view == RightView::History
            && self.right_shown()
            && let Some(rel) = self
                .core
                .git_file()
                .filter(|rel| self.core.git_log_due(rel))
        {
            self.run(Command::GitLog(rel));
        }
        self.core.release(&mut self.docs);
        // a quit held back for what is over now (saved meanwhile, answered, a copy made):
        // nothing is left to ask about (from what the core holds, the disk is not read)
        if self.quit_ask.is_some() && self.core.at_stake(&self.docs).is_empty() {
            self.end_quit_ask();
        }
        // What another program changed is shown without a key, also where no effect names it:
        // a canvas or base no tab holds (embedded in the note shown, a row of a base), a
        // file's size and times in a base. A tick that found nothing draws nothing.
        if self.shown_from() != was {
            self.dirty = true;
        }
        // and what was read of the repository meanwhile (its worker woke the loop): the
        // names of the changed files are drawn in their colours
        if self.core.git.as_ref().map(|git| git.rev()) != git {
            self.dirty = true;
        }
        // and what the agent came to meanwhile (its threads woke the loop): a question, a
        // tool's result, the model's answer as it comes, what its settings asked for
        if crate::agent::seen(self) != agent {
            self.dirty = true;
        }
        if self
            .msg
            .as_ref()
            .is_some_and(|m| m.until.is_some_and(|t| t <= now))
        {
            self.msg = None;
            self.dirty = true;
        }
        self.prompt_gone();
    }

    /// What the content shown is made from: the state of the vault, and of the canvases held
    /// and read again (as the pages are kept by, `PageKey`).
    fn shown_from(&self) -> (Made, u64, u64) {
        // (and of the runs of the scripts: what each shows of its output, how it stands)
        (
            self.core.vault.made_from(),
            self.docs_seen,
            self.docs.changes
                + notes_script::scripts(&self.core)
                    .map_or(0, |s| s.runs.iter().map(|r| r.rev).sum::<u64>()),
        )
    }

    /// Where the repository stands, as it is known: what a question about it is bound to.
    pub fn git_standing(&self) -> Option<notes_core::git::Standing> {
        self.core
            .git
            .as_ref()
            .and_then(|git| git.state().repo())
            .map(|repo| repo.standing())
    }

    /// Whether a pull can begin from here (`Repo::to_pull`: nothing changed here, no merge
    /// going on): what the question about what waits on the remote offers it by.
    pub fn git_can_pull(&self) -> bool {
        self.core
            .git
            .as_ref()
            .and_then(|git| git.state().repo())
            .is_some_and(|repo| repo.to_pull())
    }

    /// Whether the agent can be asked to help with the conflicts of the merge that is
    /// going on: one is set up, and a file among them is one its tools take.
    pub fn git_agent_can_help(&self) -> bool {
        self.core.agent.as_ref().is_some_and(|agent| agent.ready())
            && self
                .core
                .git_conflicts()
                .is_some_and(|conflicts| !conflicts.files.is_empty())
    }

    /// Take in what came of a call of the core, in the order it happened: what is shown beside
    /// the core follows it. Every effect is named, so a new one is not passed over.
    pub fn take_in(&mut self, fx: Vec<Effect>) {
        for e in fx {
            if !matches!(e, Effect::WakeAfter(_)) {
                self.dirty = true;
            }
            match e {
                Effect::Error { msg, file } => {
                    self.msg = Some(Msg {
                        text: msg,
                        error: true,
                        file,
                        until: None,
                        settings: false,
                    })
                }
                // (asked once nothing else is: `tick`. The last one there was, where more
                // than one came meanwhile.)
                Effect::GitProblem { title, detail } => {
                    self.git_problem_due = Some((title, detail))
                }
                Effect::GitConflicts => self.git_conflicts_due = true,
                // (asked once nothing else is: `tick`; what it says is how the repository
                // stands then)
                Effect::GitIncoming { .. } => self.git_incoming_due = true,
                Effect::SettingsError(msg) => {
                    self.msg = Some(Msg {
                        text: msg,
                        error: true,
                        file: None,
                        until: None,
                        settings: true,
                    })
                }
                Effect::Written(rel) => {
                    if self
                        .msg
                        .as_ref()
                        .is_some_and(|m| m.file.as_deref() == Some(rel.as_path()))
                    {
                        self.msg = None; // the save that failed went through now
                    }
                }
                Effect::SettingsWritten => {
                    // (its own message only, whatever language that was told in)
                    if self.msg.as_ref().is_some_and(|m| m.settings) {
                        self.msg = None; // the settings are written now
                    }
                }
                Effect::NoteSaved(_) => {}
                // the dialog asks (`draw::conflict`), in the order of `Vault::conflicts`
                Effect::Conflict(_) => {}
                // the page is made anew from the note as it is now (`page`: the vault's state),
                // the editor takes the text (`pull`, below)
                Effect::NoteReloaded(_) => {}
                // a text file shown, or embedded in the note shown, is read again
                Effect::FileChanged(_) => *self.page.borrow_mut() = None,
                Effect::Reread => *self.page.borrow_mut() = None,
                // the canvas held took the text (`crate::docs`); a base is read again from what
                // the vault knows of its file
                Effect::DocReloaded(_) => self.docs_seen += 1,
                Effect::Gone(_) | Effect::Released(_) => {}
                // the core read the vault again
                Effect::Rescan => {}
                Effect::WakeAfter(after) => {
                    let at = Instant::now() + after;
                    self.wake_at = Some(self.wake_at.map_or(at, |t| t.min(at)));
                }
                Effect::Rescanned => {
                    // what is kept of tabs and rows that are gone goes too
                    let ids: HashSet<u64> = self.core.ws.tabs.iter().map(|t| t.id).collect();
                    self.views.retain(|id, _| ids.contains(id));
                    self.bases.retain(|id, _| ids.contains(id));
                    let v = &self.core.vault;
                    self.folds.retain(|rel, _| v.note(rel).is_some());
                    if self.tree_sel.as_ref().is_some_and(|p| {
                        v.note(p).is_none() && !v.files.contains(p) && !v.folders.contains(p)
                    }) {
                        self.tree_sel = None;
                    }
                }
                Effect::Moved { from, to } => {
                    let remap = |p: &Path| moved(p, &from, &to);
                    if let Some(n) = self.tree_sel.as_deref().and_then(remap) {
                        self.tree_sel = Some(n);
                    }
                    for v in self.views.values_mut() {
                        if let Tab::Note(p)
                        | Tab::Canvas(p)
                        | Tab::Base(p)
                        | Tab::File(p)
                        | Tab::Script(p)
                        | Tab::Output(p)
                        | Tab::Diff { rel: p, rev: None } = &mut v.tab
                            && let Some(n) = remap(p)
                        {
                            *p = n;
                        }
                    }
                    // the editor of a note goes with it, and what is kept of it here
                    for ed in self.editors.values_mut() {
                        if let Some(n) = remap(&ed.rel) {
                            ed.rel = n;
                        }
                    }
                    self.folds = self
                        .folds
                        .drain()
                        .map(|(p, f)| (remap(&p).unwrap_or(p), f))
                        .collect();
                    for b in self.bases.values_mut() {
                        if let Some(n) = remap(&b.rel) {
                            b.rel = n;
                        }
                    }
                    if let Some(f) = &mut self.find
                        && let Some(n) = remap(&f.rel)
                    {
                        f.rel = n;
                    }
                }
                // (an editor of what is gone goes below)
                Effect::Trashed(_) => {}
                // the editor shows the text as it is now (`pull`, below); another file is shown,
                // or a snapshot restored: the file recovery gives way to it
                Effect::StopEditing => self.recovery = None,
                // the core shows them
                Effect::Created(_) | Effect::Open { .. } => {}
                Effect::Opened { .. } => {
                    // another vault: a relative path means another file here
                    self.views.clear();
                    // (and who was to be asked to sign in was asked for the last one's remote)
                    self.git_sign_in_due = None;
                    // (nor is a problem of its repository told, or asked about, here)
                    (
                        self.git_problem_due,
                        self.git_conflicts_due,
                        self.git_conflicts_for,
                        self.git_incoming_due,
                    ) = (None, false, None, false);
                    // (what waits on its remote is asked about anew, once the new one is checked;
                    // what of the trash was to go for good was the last vault's)
                    if matches!(
                        &self.overlay,
                        Some(Overlay::Ask(
                            Question::GitProblem { .. }
                                | Question::GitConflicts { .. }
                                | Question::GitIncoming
                                | Question::Purge(_)
                        ))
                    ) {
                        self.overlay = None;
                    }
                    // (the message that was typed or suggested was for its repository)
                    (self.git_message, self.git_suggested) = (String::new(), None);
                    if matches!(
                        &self.overlay,
                        Some(Overlay::Prompt(Prompt {
                            ask: Ask::GitCommit
                                | Ask::GitName
                                | Ask::GitEmail(_)
                                | Ask::GitRemote
                                | Ask::GitUser(_)
                                | Ask::GitSecret { .. },
                            ..
                        }))
                    ) {
                        self.overlay = None;
                    }
                    self.editors.clear();
                    (
                        self.tree_sel,
                        self.tree_top,
                        self.right_sel,
                        self.search_sel,
                        self.mark_sel,
                    ) = (None, 0, 0, 0, 0);
                    *self.page.borrow_mut() = None;
                    self.bases.clear();
                    self.folds.clear();
                    (self.find, self.recovery) = (None, None);
                }
                Effect::ShowLine { rel, line } => {
                    // what is folded over the line opens
                    if let (Some(f), Some(n)) =
                        (self.folds.get_mut(&rel), self.core.vault.note(&rel))
                    {
                        let lines: Vec<&str> = n.text.split('\n').collect();
                        notes_core::md::unfold_over(&lines, f, line);
                    }
                    if self.core.ws.tab() == Tab::Note(rel) {
                        self.show_line(line);
                        if let Some(ed) = self.editor_mut() {
                            let st = ed.state.get_mut();
                            st.cursor = crate::editor::clamp(&st.lines, Index2::new(line, 0));
                        }
                    }
                }
            }
        }
        // an editor goes with its tab, with the note it edits, and where that cannot be read;
        // the others take what the core changed of their text
        let v = &self.core.vault;
        let tabs: HashMap<u64, &Tab> = self.core.ws.tabs.iter().map(|t| (t.id, &t.tab)).collect();
        let scripts = &self.docs.scripts;
        self.editors.retain(|id, ed| {
            tabs.get(id).is_some_and(|t| edited(t) == Some(&ed.rel))
                && (v.note(&ed.rel).is_some() || scripts.is_open(&ed.rel))
                && !v.unreadable().contains(&ed.rel)
        });
        self.pull();
        // a selection past the end of a list that got shorter (of the lists on the screen)
        self.clamp_right();
        self.settle_base();
        self.mark_sel = self.mark_sel.min(self.bookmarks().len().saturating_sub(1));
        self.clamp_search();
    }
}

/// The file whose text an editor edits in a tab that shows `tab`: a note, or a script.
/// Where the folder of a new vault is offered to go: the user's documents, or their home.
fn vault_home() -> String {
    let home = notes_core::paths::home_dir()
        .map(|h| h.join("Documents"))
        .filter(|d| d.is_dir())
        .or_else(notes_core::paths::home_dir);
    home.map(|h| h.display().to_string()).unwrap_or_default()
}

fn edited(tab: &Tab) -> Option<&PathBuf> {
    match tab {
        Tab::Note(p) | Tab::Script(p) => Some(p),
        _ => None,
    }
}

/// A move of the selection `sel` in a list of `n` entries, `h` of them in sight (a page; half
/// of it for `Ctrl-d`, `Ctrl-u`); false where `a` is no move.
pub(crate) fn list_move(sel: &mut usize, n: usize, a: &Act, h: usize) -> bool {
    let last = n.saturating_sub(1);
    let half = (h / 2).max(1);
    *sel = match a {
        Act::Down => (*sel + 1).min(last),
        Act::Up => sel.saturating_sub(1),
        Act::PageDown => (*sel + h.max(1)).min(last),
        Act::PageUp => sel.saturating_sub(h.max(1)),
        Act::HalfDown => (*sel + half).min(last),
        Act::HalfUp => sel.saturating_sub(half),
        Act::Top => 0,
        Act::Bottom => last,
        _ => return false,
    };
    true
}

/// The first row in sight of a list `h` rows high that starts at `top`, moved as little as
/// needed for row `sel` to be in sight.
pub fn keep_in_sight(top: usize, sel: usize, h: usize) -> usize {
    if sel < top {
        sel
    } else if sel >= top + h {
        sel + 1 - h
    } else {
        top
    }
}
