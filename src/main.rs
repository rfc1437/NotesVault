// A fast, local-first Markdown notes app: a vault is a plain folder of .md files.
// A GUI program on Windows: no console window next to the app window. Debug builds keep the
// console so panics and prints stay visible while developing.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod agent;
mod base_glue;
mod bases;
mod canvas;
mod complete;
mod extras;
mod files;
// the frame times shown over the notes (PERFPLAN.md, step 0)
mod frametime;
mod git;
mod icons;
mod loads;
mod md;
mod media;
mod menu;
mod mermaid;
mod panes;
mod props;
mod scripts;
mod scroll;
mod search;
mod seen;
mod sight;
mod svg;
mod sys;
mod trash;
mod vaults;
mod watch;
#[cfg(any(target_os = "macos", target_os = "windows"))]
mod webscrape;

use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, FontId, Id, Key, KeyboardShortcut, Modifiers, Pos2,
    Rect, RichText, Sense, Stroke, TextFormat, Vec2, text::LayoutJob,
};
use md::live::Edit;
use md::{Click, Pal, Rx, bold, pal};
#[cfg(test)]
use notes_core::clock::TEST_NOW;
use notes_core::clock::date_time;
#[cfg(test)]
use notes_core::fs::{copy_in, move_new};
// (the tests that use it are Unix ones)
use notes_core::canvas::canvas_doc;
#[cfg(test)]
use notes_core::canvas::file_reads;
use notes_core::command::{Command, key_hint};
#[cfg(all(test, unix))]
use notes_core::fs::temp_beside;
use notes_core::graph::Graph;
#[cfg(test)]
use notes_core::note::Note;
#[cfg(test)]
use notes_core::paths::rel_text;
#[cfg(test)]
use notes_core::paths::{bookmarks_from, bookmarks_text};
use notes_core::paths::{path_text, rel_str, text_path, thousands};
use notes_core::vault::LinkTo;
use notes_core::workspace::{Mode, Tab, TabS};
use notes_core::{demo, export, i18n, mathtext, settings};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

// ---------- notes ----------

// ---------- app state ----------

#[derive(Clone, Copy, PartialEq)]
enum LeftView {
    Files,
    Search,
    Bookmarks,
}
#[derive(Clone, Copy, PartialEq)]
enum RightView {
    Backlinks,
    Outgoing,
    Outline,
    Tags,
    /// the agent of the vault (`agent::agent_view`)
    Agent,
    /// where the repository of the vault stands, and its changed files (`git::git_view`)
    Git,
    /// the commits that changed the file shown (`git::history_view`)
    History,
}
#[derive(Clone, Copy, PartialEq)]
enum PKind {
    Switcher,
    Commands,
    Templates,
    CanvasNote,
    Merge,
    MoveTo,
    SaveWorkspace,
    Workspaces,
}

#[derive(Clone)]
enum Act {
    /// a command of the core (`notes_core::command`); many variants below are the window's
    /// names for one of them (`App::apply` maps them), the others are the window's own
    Cmd(Command),
    Open(PathBuf, bool),
    OpenLink(String),
    NewNote(PathBuf),
    NewCanvas,
    NewFolder(PathBuf),
    NewTab,
    Rename(PathBuf, String),
    AskDelete(PathBuf),
    ToggleTask(PathBuf, usize),
    Search(String),
    Graph,
    Daily,
    Palette(PKind),
    InsertTemplate(PathBuf),
    CanvasAddNote(PathBuf),
    ToggleReading,
    ToggleLiveSource,
    SetMode(Mode),
    ToggleLeft,
    ToggleRight,
    CloseTab(usize),
    Settings,
    ToggleTheme,
    OpenVault,
    ScrollTo(usize),
    RenameCurrent,
    DeleteCurrent,
    Back,
    Forward,
    StartEdit(PathBuf, usize, usize),
    StopEdit(usize),
    CollapseAll,
    // UI helpers
    ToggleFolder(PathBuf),
    SelectTab(usize),
    /// put the tab at .0 into slot .1 of the strip (before the tab now at that index)
    MoveTab(usize, usize),
    StartRename(PathBuf),
    RenameBuf(String),
    AppendLine,
    ToggleBookmark(PathBuf),
    NewBase(PathBuf),
    InsertBase,
    AddProperty,
    SwitchVault(PathBuf),
    ManageVaults(bool),
    ForgetVault(PathBuf),
    /// show the preferences of this listed vault (none: of the open one)
    VaultPrefs(Option<PathBuf>),
    CreateVault,
    Fold(usize),
    FoldAll(bool),
    /// the text file shown: formatted (as a table), or as it is in the file
    ToggleFormatted,
    /// the frame times over the notes (`frametime`): shown, or not
    ToggleFrameTimes,
    Find(bool),
    Slides,
    RandomNote,
    UniqueNote,
    MergeInto(PathBuf),
    Extract,
    SaveWorkspace(String),
    LoadWorkspace(String),
    Move(PathBuf, PathBuf),
    CopyUri,
    Recovery,
    Split(bool),
    PopOut,
    /// fold one more level (true) or one less
    FoldStep(bool),
    /// run a menu bar command by id
    Menu(&'static str),
    DocBacklinks,
    RightView(RightView),
    /// the git panel is shown, with its message field (`false`) or the field of the
    /// remote's address (`true`) to type into
    GitAsk(bool),
    /// the user is asked whether the merge that is going on is to be given up
    GitAbortAsk,
    /// the user is asked to sign in at the remote of the repository
    GitSignInAsk,
    /// the user is asked for the repository to clone, and where to
    GitCloneAsk,
    /// show a file in the file list (open its folders, scroll to it)
    Reveal(PathBuf),
    ToggleStacked,
    OpenWeb(String),
    /// hand a file of the vault to the program the system uses for it
    OpenDefault(PathBuf),
    /// show all of the file shown, whatever the limits of the settings say
    LoadWhole,
    /// show the agent in the right sidebar, or close it where it is shown
    ToggleAgent,
    /// open the settings on the page of the agent
    AgentSettings,
}

/// How large the settings are, where the window has the room.
const SETTINGS_SIZE: Vec2 = Vec2::new(900.0, 620.0);
/// What the settings leave free at their right edge, for a scroll bar to lie in.
pub(crate) const SETTINGS_GUTTER: f32 = 16.0;

/// The page of the settings that is the agent's (`App::agent_settings_ui`).
const AGENT_PAGE: usize = 7;

/// The page of the settings that is git's (`App::git_settings_ui`).
const GIT_PAGE: usize = 8;

/// The command palette: the core's commands (`notes_core::command::catalogue`) and the
/// window's own, in the order they were always listed.
fn commands() -> Vec<(&'static str, String, Act)> {
    let mut core: Vec<Option<notes_core::command::Entry>> = notes_core::command::catalogue()
        .into_iter()
        .map(Some)
        .collect();
    let mut c = |name: &str| {
        let e = core
            .iter_mut()
            .find(|e| e.as_ref().is_some_and(|e| e.name == name))
            .and_then(Option::take)
            .expect("a command of the core");
        (e.name, e.keys, Act::Cmd(e.command))
    };
    let mut v = vec![
        c("Create new note"),
        c("Create new canvas"),
        (
            "Open quick switcher",
            key_hint("O"),
            Act::Palette(PKind::Switcher),
        ),
        c("Toggle reading view"),
        c("Toggle Live Preview/Source mode"),
        c("Open graph view"),
        c("Open today's daily note"),
        (
            "Insert template",
            String::new(),
            Act::Palette(PKind::Templates),
        ),
        (
            "Search in all files",
            key_hint("⇧F"),
            Act::Search(String::new()),
        ),
        ("Toggle left sidebar", String::new(), Act::ToggleLeft),
        ("Toggle right sidebar", String::new(), Act::ToggleRight),
        c("New tab"),
        c("Close current tab"),
        c("Navigate back"),
        c("Navigate forward"),
        ("Rename file", String::new(), Act::RenameCurrent),
        ("Delete current file", String::new(), Act::DeleteCurrent),
        c("Bookmark/unbookmark current file"),
        ("Add file property", String::new(), Act::AddProperty),
        c("Bases: Create new base"),
        c("Bases: Insert new base"),
        ("Search current file", key_hint("F"), Act::Find(false)),
        (
            "Search and replace in current file",
            if cfg!(target_os = "macos") {
                "⌥⌘F".into()
            } else {
                "Ctrl+H".into()
            },
            Act::Find(true),
        ),
        (
            "Fold all headings and lists",
            String::new(),
            Act::FoldAll(true),
        ),
        (
            "Unfold all headings and lists",
            String::new(),
            Act::FoldAll(false),
        ),
        ("Toggle formatted view", String::new(), Act::ToggleFormatted),
        ("Load the whole file", String::new(), Act::LoadWhole),
        ("Slides: Start presentation", String::new(), Act::Slides),
        c("Open random note"),
        c("Create new unique note"),
        c("Open trash"),
        c("Empty trash"),
        (
            "Note composer: Merge current file with another file…",
            String::new(),
            Act::Palette(PKind::Merge),
        ),
        (
            "Note composer: Extract current selection",
            String::new(),
            Act::Extract,
        ),
        (
            "Workspaces: Save layout…",
            String::new(),
            Act::Palette(PKind::SaveWorkspace),
        ),
        (
            "Workspaces: Load layout…",
            String::new(),
            Act::Palette(PKind::Workspaces),
        ),
        ("Copy NotesVault URL", String::new(), Act::CopyUri),
        ("Split right", String::new(), Act::Split(false)),
        ("Split down", String::new(), Act::Split(true)),
        ("Toggle stacked tabs", String::new(), Act::ToggleStacked),
        ("Open current tab in new window", String::new(), Act::PopOut),
        (
            "Open web viewer",
            String::new(),
            Act::OpenWeb(String::new()),
        ),
        (
            "Open in default app",
            String::new(),
            Act::Menu("open_default"),
        ),
        (
            "File recovery: Open saved snapshots",
            String::new(),
            Act::Recovery,
        ),
        ("Open another vault", String::new(), Act::OpenVault),
        ("Manage vaults", String::new(), Act::ManageVaults(true)),
        ("Vault preferences…", String::new(), Act::VaultPrefs(None)),
        ("Open settings", key_hint(","), Act::Settings),
        ("Agent: Toggle agent", String::new(), Act::ToggleAgent),
        (
            "Agent: Open session in tab",
            String::new(),
            Act::Cmd(Command::Show {
                tab: Tab::Agent,
                new_tab: true,
            }),
        ),
        ("Agent: Settings", String::new(), Act::AgentSettings),
        c("Agent: Toggle web access"),
        (
            "Git: Show changes",
            String::new(),
            Act::RightView(RightView::Git),
        ),
        ("Git: Commit…", String::new(), Act::GitAsk(false)),
        ("Git: Set remote…", String::new(), Act::GitAsk(true)),
        ("Git: Abort merge", String::new(), Act::GitAbortAsk),
        ("Git: Sign in…", String::new(), Act::GitSignInAsk),
        ("Git: Clone repository…", String::new(), Act::GitCloneAsk),
        (
            "Git: Show file history",
            String::new(),
            Act::RightView(RightView::History),
        ),
        ("Toggle light/dark mode", String::new(), Act::ToggleTheme),
        ("Toggle frame times", String::new(), Act::ToggleFrameTimes),
        (
            "Open online documentation",
            String::new(),
            Act::Menu("docs"),
        ),
    ];
    // (a command the core has that is not placed above comes last)
    v.extend(
        core.into_iter()
            .flatten()
            .map(|e| (e.name, e.keys, Act::Cmd(e.command))),
    );
    v
}

/// A snapshot as read for the snapshot page: its file with the time and length it had, and its text.
type SnapRead = ((PathBuf, SystemTime, u64), Result<String, String>);
/// `App::snap_shown`.
type SnapShown = (String, Instant, Vec<(i64, PathBuf)>, Option<SnapRead>);
/// `App::ranked`.
type Ranked = (
    PKind,
    String,
    notes_core::vault::Made,
    String,
    Vec<(String, PathBuf)>,
);

struct App {
    /// the app without its window: settings, the open vault, its tabs and history, the known
    /// vaults (`notes_core::app::Core`). The commands of the core change it (`App::command`).
    core: notes_core::app::Core,
    /// a close was held back because not all could be saved: the question is asked (`quit_ui`)
    quit_ask: bool,
    /// the user said to quit all the same: the next close is not held back
    quit_anyway: bool,
    /// the message shown (`error`) because the settings could not be written
    /// (`Effect::SettingsError`), as it was told: over when they are written. Known by
    /// this, not by a text of the language of the interface, which may be another by then.
    settings_told: Option<String>,
    /// the context of the window's frames, from the first one on: what is done between two
    /// frames (eframe's save) asks it for the frame that looks again (`Effect::WakeAfter`)
    ctx: Option<egui::Context>,
    /// The title being typed, per title field (window and place in it): two notes side by
    /// side, or one note shown twice, each keep their own text until the field is left.
    titles: HashMap<(egui::ViewportId, Id), String>,
    /// What the reading view of a note keeps in each scroll area it is drawn in (window and
    /// place in it): the rooms of its blocks and the view (`md::rows`), for those drawn last.
    reading: HashMap<(egui::ViewportId, Id), md::rows::Kept>,
    /// What Live Preview keeps so (`md::rows::Live`).
    live: HashMap<(egui::ViewportId, Id), md::rows::Kept>,
    /// `notesvault://` links taken from the system that are still to be followed.
    pub(crate) links: Vec<String>,
    /// Links that name a vault several known vaults are called: each waits for a choice.
    pub(crate) link_choices: Vec<(String, Vec<PathBuf>)>,
    left: bool,
    /// whether the window was last seen at most half as wide as its screen (`view::narrow_window`)
    narrow: Option<bool>,
    /// the left sidebar is shown over the notes, beside the ribbon at this place (`peek_ui`)
    pub(crate) peek: Option<Rect>,
    /// since when the pointer rests on the ribbon, by the clock of the frames (`peek_ui`)
    peek_since: Option<f64>,
    right: bool,
    left_w: f32,
    left_view: LeftView,
    right_view: RightView,
    /// which diff tabs were open when git was last told (`release_diffs`)
    diff_tabs: u64,
    /// what the git panel holds beside what git tells: the message typed, the forms that are open
    git_ui: git::GitUi,
    /// the preferences of one vault are shown (`vault_prefs_ui`), and how often they were
    vault_prefs: Option<vaults::VaultPrefsForm>,
    vault_prefs_opened: u64,
    search: String,
    /// what the search panel found for `search` (`search::Search`)
    searched: search::Search,
    focus_search: bool,
    palette: Option<(PKind, String, usize)>,
    /// what the palette's pickers of files ranked last (`palette_ui`), after what it was
    /// ranked from: the kind, the query, the vault's names and the folder of templates
    ranked: Option<Ranked>,
    canvas_pos: Vec2,
    confirm_delete: Option<PathBuf>,
    /// the trash view (`trash`): the item selected, what was shown of the trash last, and
    /// what removes from it for good, while the user is asked (`Command::DeleteTrashed`,
    /// `Command::EmptyTrash`)
    trash: trash::TrashView,
    renaming: Option<(PathBuf, String)>,
    settings: bool,
    settings_page: usize,
    dark: bool,
    font_size: f32,
    /// How fast a trackpad scrolls, and what is known of its scroll between two frames
    /// (`scroll::Trackpad`): used on Linux alone.
    scroll_speed: f32,
    trackpad: scroll::Trackpad,
    readable: bool,
    scroll_to: Option<usize>,
    /// The note whose title field takes the keyboard next (where the keys go).
    focus_title: Option<PathBuf>,
    live_edit: Option<(PathBuf, usize, usize)>,
    /// the pane or window the block is edited in (`view_key`): the same note shown in
    /// another one stays rendered there
    live_view: (usize, egui::ViewportId),
    /// What tells the editors of a note from those of every other one: a number the note
    /// keeps when it is renamed or moved, and that no other note ever gets, neither one
    /// made at its path later nor the note of that path in another vault. The undo history
    /// and the selection of its editors are kept under it (`editor_id`).
    // ponytail: egui keeps the state of an editor that is gone (a few texts for undo); drop
    // it from the context's data when a note goes if that adds up
    doc_ids: HashMap<PathBuf, u64>,
    doc_n: u64,
    /// the panes of the main window are being drawn: `pane_key` says which one
    in_panes: bool,
    edit_buf: String,
    edit_focus: bool,
    canvases: HashMap<PathBuf, canvas::View>,
    /// the graph as it is laid out, for the notes and links it was made from
    graph: Option<Graph>,
    graph_pan: Vec2,
    graph_zoom: f32,
    shot: Option<(PathBuf, usize)>,
    /// a git scene of a screenshot run that is still being set up: its `--view`, and the
    /// step it is at (`App::shot_git`)
    shot_git: Option<(String, u8, Option<std::path::PathBuf>)>,
    shot_done: Arc<Mutex<bool>>,
    ac: complete::Ac,
    edit_click: Option<complete::At>,
    menu_q: menu::Queue,
    edit_op: Option<complete::EditOp>,
    help: bool,
    /// the frame times, where they are shown over the notes (`frametime`); not kept
    frame_times: Option<frametime::Meter>,
    manage: bool,
    /// "create vault" form: name and parent folder
    new_vault: Option<(String, Option<PathBuf>)>,
    /// open the vault dropdown once (test pictures only)
    show_switcher: bool,
    props: props::PropUi,
    /// open .base files with their view state
    bases: HashMap<PathBuf, (bases::Base, bases::ui::BaseUi)>,
    /// the scripts open in tabs, as their editors show them (`notes_core::script::Open`): the
    /// vault saves what is typed into them like every edit
    scripts: notes_core::script::Open,
    /// what the window holds of the agent beside its session: the field, the settings page
    agent_ui: agent::AgentUi,
    /// view state of bases embedded in notes
    embed_states: base_glue::EmbedStates,
    /// what was computed for each base open in a tab (`bases::work::Kept`), by its file
    base_kept: HashMap<PathBuf, bases::work::Kept>,
    /// folded lines per note
    // ponytail: folds are kept by line number; edits above a fold can shift it.
    folds: HashMap<PathBuf, Vec<usize>>,
    find: Option<extras::FindBar>,
    /// presentation: note and slide number
    slides: Option<(PathBuf, usize)>,
    recovery_sel: Option<(String, Option<PathBuf>)>,
    /// where the snapshots of an earlier version's folder go, as chosen for that folder (see `SnapEntry`)
    recovery_dest: Option<(String, PathBuf)>,
    /// custom hotkeys: command name, keys
    hotkeys: Vec<(String, Modifiers, Key)>,
    recording: Option<String>,
    hotkey_filter: String,
    theme: usize,
    accent: Option<Color32>,
    /// all panes; the focused one's tabs are in `tabs` (see panes.rs)
    panes: Vec<panes::Pane>,
    focus: usize,
    split_down: bool,
    stacked: bool,
    popouts: Vec<panes::PopOut>,
    popout_n: u64,
    /// pane being drawn (POPOUT_PANE in a separate window)
    pane_key: usize,
    /// the tab being drawn is the one the keyboard works on: the active tab of the focused
    /// pane (or of a window of its own). A base shown elsewhere leaves the keys alone.
    keys_here: bool,
    /// the address being typed in each web tab (by `TabS::id`), with the address of the tab
    /// it was typed over: a tab that went on to another page shows that page's address
    web_bufs: HashMap<u64, (String, String)>,
    /// the web pages drawn this frame: tab, address, place
    web_want: Vec<(u64, String, Rect)>,
    /// The web tabs whose native view is to be seen after this frame (`sync_webviews`).
    web_shown: HashSet<u64>,
    /// open http links in the web viewer instead of the browser
    web_links: bool,
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    /// the native view of each web tab (by `TabS::id`) with the address it shows
    webviews: HashMap<u64, (wry::WebView, String, u16)>,
    /// the unseen view of the agent's web tools, built where a request wants it
    /// (`sync_webviews`); none until `main` installs it (not in the tests)
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    scrape: Option<webscrape::Scrape>,
    /// Edit ▸ Substitutions
    smart_quotes: bool,
    smart_dashes: bool,
    text_replace: bool,
    on_top: bool,
    ribbon: bool,
    devtools: bool,
    release_notes: bool,
    debug_info: bool,
    speech: Option<std::process::Child>,
    /// "Backlinks in document": linked mentions below the note
    doc_backlinks: bool,
    /// file to scroll to in the file list
    reveal: Option<PathBuf>,
    /// the recent files File ▸ Open Recent shows (`Workspace::recent` as last told)
    recent_shown: Vec<PathBuf>,
    /// something failed that the user must know about: the message, and the file whose save failed
    error: Option<(String, Option<PathBuf>)>,
    /// the snapshot page as last drawn: the note, when its snapshots were listed, the list
    /// (time and file), and the snapshot that is shown with the time and length of its file
    snap_shown: std::cell::RefCell<Option<SnapShown>>,
    /// the notes that have snapshots, as last listed (see `snapshot_files`)
    snap_list: std::cell::RefCell<Option<(Instant, Vec<extras::SnapEntry>)>>,
    /// how many snapshots the vault had kept when they were last listed (`Vault::snaps_made`)
    snaps_seen: std::cell::Cell<u64>,
    /// what the frame that is being drawn shows of a snapshot in the file recovery, and
    /// which frame that is (`recovery_ui`): what the next one may restore
    recovery_drawn: Option<(u64, extras::SeenSnap)>,
    /// what the last frame before this one that showed a snapshot showed of it, and which
    /// frame that was: only that is restored (`recovery_ui`)
    recovery_seen: Option<(u64, extras::SeenSnap)>,
    /// the mouse button that is down went down while the file recovery showed this: a click
    /// that began on anything else restores nothing (`recovery_ui`)
    recovery_armed: Option<extras::SeenSnap>,
}

impl App {
    fn new() -> Self {
        App {
            core: {
                let mut core = notes_core::app::Core::default();
                core.wake = sys::wake;
                notes_script::install(&mut core);
                notes_agent::install(&mut core);
                notes_git::install(&mut core);
                core
            },
            quit_ask: false,
            quit_anyway: false,
            settings_told: None,
            ctx: None,
            titles: HashMap::new(),
            reading: HashMap::new(),
            live: HashMap::new(),
            links: vec![],
            link_choices: vec![],
            left: true,
            narrow: None,
            peek: None,
            peek_since: None,
            right: false,
            left_w: 290.0,
            left_view: LeftView::Files,
            right_view: RightView::Backlinks,
            diff_tabs: 0,
            git_ui: git::GitUi::default(),
            vault_prefs: None,
            vault_prefs_opened: 0,
            search: String::new(),
            searched: search::Search::default(),
            focus_search: false,
            palette: None,
            ranked: None,
            canvas_pos: Vec2::ZERO,
            confirm_delete: None,
            trash: trash::TrashView::default(),
            renaming: None,
            settings: false,
            settings_page: 0,
            dark: true,
            font_size: 16.0,
            scroll_speed: settings::SCROLL_SPEED,
            trackpad: Default::default(),
            readable: true,
            scroll_to: None,
            focus_title: None,
            live_edit: None,
            live_view: (0, egui::ViewportId::ROOT),
            doc_ids: HashMap::new(),
            doc_n: 0,
            in_panes: false,
            edit_buf: String::new(),
            edit_focus: false,
            canvases: HashMap::new(),
            graph: None,
            graph_pan: Vec2::ZERO,
            graph_zoom: 1.0,
            shot: None,
            shot_git: None,
            shot_done: Arc::new(Mutex::new(false)),
            ac: complete::Ac::default(),
            edit_click: None,
            menu_q: menu::Queue::default(),
            edit_op: None,
            help: false,
            frame_times: None,
            manage: false,
            new_vault: None,
            show_switcher: false,
            props: props::PropUi::default(),
            bases: HashMap::new(),
            scripts: Default::default(),
            agent_ui: Default::default(),
            embed_states: Default::default(),
            base_kept: HashMap::new(),
            folds: HashMap::new(),
            find: None,
            slides: None,
            recovery_sel: None,
            recovery_dest: None,
            hotkeys: vec![],
            recording: None,
            hotkey_filter: String::new(),
            theme: 0,
            accent: None,
            panes: vec![panes::Pane::default()],
            focus: 0,
            split_down: false,
            stacked: false,
            popouts: vec![],
            popout_n: 0,
            pane_key: 0,
            keys_here: true,
            web_bufs: HashMap::new(),
            web_want: vec![],
            web_shown: HashSet::new(),
            web_links: false,
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            webviews: HashMap::new(),
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            scrape: None,
            smart_quotes: false,
            smart_dashes: false,
            text_replace: false,
            on_top: false,
            ribbon: true,
            devtools: false,
            release_notes: false,
            debug_info: false,
            speech: None,
            doc_backlinks: false,
            reveal: None,
            recent_shown: vec![],
            error: None,
            snap_shown: Default::default(),
            snap_list: Default::default(),
            snaps_seen: Default::default(),
            recovery_drawn: None,
            recovery_seen: None,
            recovery_armed: None,
        }
    }

    /// Write an export where the user asked for it (`Vault::write_out`).
    fn export(&mut self, out: &Path, bytes: &[u8]) {
        self.apply_effects(notes_core::vault::Vault::write_out(out, bytes), None);
    }
    fn bookmarked(&self, rel: &Path) -> bool {
        self.core.bookmarked(rel)
    }
    /// Save a pasted picture as an attachment (`Vault::save_pasted`).
    fn save_pasted(&mut self, img: &egui::ColorImage) -> Option<PathBuf> {
        let (rel, fx) = self.core.vault.save_pasted(|| sys::png_bytes(img));
        self.apply_effects(fx, None);
        rel
    }
    /// Insert ▸ Attachment, once the file is picked: a copy of it in the vault, and its embed
    /// at the cursor (or at the end of the note, `ui`).
    fn insert_attachment(&mut self, picked: &Path) {
        let (embed, fx) = self.with_docs(|v, d| v.attach(picked, d));
        self.apply_effects(fx, None);
        if let Some(embed) = embed {
            self.edit_op = Some(complete::EditOp::Insert(format!("{embed}\u{0}")));
        }
    }
    /// Run a menu bar item (see menu.rs for the ids).
    fn menu_command(&mut self, id: &str, ctx: &egui::Context, acts: &mut Vec<Act>) {
        use complete::{EditOp, LineOp};
        let key = |k: Key, m: Modifiers| egui::Event::Key {
            key: k,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: m,
        };
        let push = |e: egui::Event| ctx.input_mut(|i| i.events.push(e));
        let (d, t) = date_time();
        let op = |o: EditOp| Some(o);
        self.edit_op = match id {
            "bold" => op(EditOp::Wrap("**", "**")),
            "italic" => op(EditOp::Wrap("*", "*")),
            "strike" => op(EditOp::Wrap("~~", "~~")),
            "highlight" => op(EditOp::Wrap("==", "==")),
            "code" => op(EditOp::Wrap("`", "`")),
            "h0" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                op(EditOp::Line(LineOp::Heading(id[1..].parse().unwrap_or(0))))
            }
            "bullet" => op(EditOp::Line(LineOp::Bullet)),
            "number" => op(EditOp::Line(LineOp::Number)),
            "task" | "ins_task" => op(EditOp::Line(LineOp::Task)),
            "quote" => op(EditOp::Line(LineOp::Quote)),
            "clear" => op(EditOp::Clear),
            "ins_wikilink" => op(EditOp::Insert("[[\u{0}]]".into())),
            "ins_link" => op(EditOp::Wrap("[", "]()")),
            "ctx_link" => op(EditOp::Wrap("[[", "]]")),
            "ins_table" => op(EditOp::Insert(
                "| Column 1 | Column 2 |\n| --- | --- |\n| \u{0} |  |".into(),
            )),
            "ins_callout" => op(EditOp::Insert("> [!note] \u{0}\n> ".into())),
            "ins_code" => op(EditOp::Insert("```\n\u{0}\n```".into())),
            "ins_hr" => op(EditOp::Insert("---\n\u{0}".into())),
            "ins_math" => op(EditOp::Insert("$$\n\u{0}\n$$".into())),
            "math" => op(EditOp::Wrap("$", "$")),
            "comment" => op(EditOp::Wrap("%%", "%%")),
            "ins_date" => op(EditOp::Insert(d)),
            "ins_time" => op(EditOp::Insert(t)),
            _ => self.edit_op.take(),
        };
        match id {
            "settings" => acts.push(Act::Settings),
            "new_tab" => acts.push(Act::NewTab),
            "new_note" => acts.push(Act::NewNote(PathBuf::new())),
            "new_canvas" => acts.push(Act::NewCanvas),
            "new_folder" => acts.push(Act::NewFolder(PathBuf::new())),
            "new_base" => acts.push(Act::NewBase(PathBuf::from("\u{1}here"))),
            "ins_base" => acts.push(Act::InsertBase),
            "daily" => acts.push(Act::Daily),
            "switcher" => acts.push(Act::Palette(PKind::Switcher)),
            "open_vault" => acts.push(Act::OpenVault),
            "manage_vaults" => acts.push(Act::ManageVaults(true)),
            "bookmark" => acts.push(Act::ToggleBookmark(PathBuf::new())),
            "rename" => acts.push(Act::RenameCurrent),
            "delete" => acts.push(Act::DeleteCurrent),
            "close_tab" => acts.push(Act::CloseTab(usize::MAX)),
            "quit" => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            "undo" => push(key(Key::Z, Modifiers::COMMAND)),
            "redo" => push(key(Key::Z, Modifiers::COMMAND | Modifiers::SHIFT)),
            "select_all" => push(key(Key::A, Modifiers::COMMAND)),
            "cut" => push(egui::Event::Cut),
            "copy" => push(egui::Event::Copy),
            "paste" => {
                // the menu takes ⌘V before the window sees it, so read the clipboard here
                #[cfg(target_os = "macos")]
                if let Ok(mut cb) = arboard::Clipboard::new() {
                    if let Ok(t) = cb
                        .get_text()
                        .map(|t| t.replace("\r\n", "\n"))
                        .and_then(|t| {
                            if t.is_empty() {
                                Err(arboard::Error::ContentNotAvailable)
                            } else {
                                Ok(t)
                            }
                        })
                    {
                        push(egui::Event::Paste(t));
                    } else if let Ok(img) = cb.get_image() {
                        let ci = egui::ColorImage::from_rgba_unmultiplied(
                            [img.width, img.height],
                            &img.bytes,
                        );
                        push(egui::Event::PasteImage(Arc::new(ci)));
                    }
                }
                #[cfg(not(target_os = "macos"))]
                ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaste);
            }
            "search" => acts.push(Act::Search(String::new())),
            "palette" => acts.push(Act::Palette(PKind::Commands)),
            "ins_attachment" => {
                if let Some(f) = rfd::FileDialog::new()
                    .set_title("Insert attachment")
                    .pick_file()
                {
                    self.insert_attachment(&f);
                }
            }
            "ins_template" => acts.push(Act::Palette(PKind::Templates)),
            "reading" => acts.push(Act::ToggleReading),
            "live_source" => acts.push(Act::ToggleLiveSource),
            "left" => acts.push(Act::ToggleLeft),
            "right" => acts.push(Act::ToggleRight),
            "graph" => acts.push(Act::Graph),
            "back" => acts.push(Act::Back),
            "forward" => acts.push(Act::Forward),
            "zoom_in" => egui::gui_zoom::zoom_in(ctx),
            "zoom_out" => egui::gui_zoom::zoom_out(ctx),
            "zoom_reset" => ctx.set_zoom_factor(1.0),
            "theme" => acts.push(Act::ToggleTheme),
            "next_tab" | "prev_tab" => {
                let n = self.core.ws.tabs.len().max(1);
                let i = if id == "next_tab" {
                    (self.core.ws.active + 1) % n
                } else {
                    (self.core.ws.active + n - 1) % n
                };
                acts.push(Act::SelectTab(i));
            }
            "find" => acts.push(Act::Find(false)),
            "replace" => acts.push(Act::Find(true)),
            "unique_note" => acts.push(Act::UniqueNote),
            "random_note" => acts.push(Act::RandomNote),
            "copy_uri" => acts.push(Act::CopyUri),
            "merge" => acts.push(Act::Palette(PKind::Merge)),
            "extract" => acts.push(Act::Extract),
            "recovery" => acts.push(Act::Recovery),
            "slides" => acts.push(Act::Slides),
            "fold_all" => acts.push(Act::FoldAll(true)),
            "unfold_all" => acts.push(Act::FoldAll(false)),
            "save_ws" => acts.push(Act::Palette(PKind::SaveWorkspace)),
            "load_ws" => acts.push(Act::Palette(PKind::Workspaces)),
            "help" => self.help = true,
            "new_note_right" => {
                acts.push(Act::Split(false));
                acts.push(Act::NewNote(PathBuf::new()));
            }
            "new_window" => self.new_window(),
            "open_file" => {
                // (a file of the vault, picked by the path the vault is shown as or by its folder's own)
                let start = self.core.vault.root.clone().unwrap_or_default();
                let folder = self
                    .core
                    .vault
                    .folder()
                    .map(Path::to_path_buf)
                    .unwrap_or_default();
                if let Some(f) = rfd::FileDialog::new()
                    .set_title("Open file")
                    .set_directory(&folder)
                    .pick_file()
                {
                    // (by the shown path only while that still leads to the vault's folder)
                    match f.strip_prefix(&folder).ok().or_else(|| {
                        f.strip_prefix(&start)
                            .ok()
                            .filter(|_| self.core.is_open(&start))
                    }) {
                        Some(rel) if !start.as_os_str().is_empty() => {
                            self.rescan();
                            acts.push(Act::Open(rel.to_path_buf(), true));
                        }
                        _ => {
                            if let Some(rel) = self.import_file(&f) {
                                self.rescan();
                                acts.push(Act::Open(rel, true));
                            }
                        }
                    }
                }
            }
            "clear_recent" => self.run_cmd(Command::ClearRecent),
            r if r.starts_with("recent:") => {
                // the path as it is on disk, in the vault that holds it most closely: an inner
                // vault before the one around it
                let path = text_path(&r["recent:".len()..]).unwrap_or_default();
                if let Some((folder, rel)) = self.core.recent_place(&path) {
                    // (the menu asked the disk nothing: a file removed since is found now)
                    if !folder.join(&rel).is_file() {
                        self.error = Some((crate::i18n::tr("File not found").to_string(), None));
                    } else if self.core.is_open(&folder) || self.switch_vault(folder) {
                        acts.push(Act::Open(rel, false));
                    }
                }
            }
            "close_window" => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            s if s.starts_with("share:") => {
                if let (Some(v), Some(c)) = (
                    self.core.vault.folder().map(Path::to_path_buf),
                    self.current(),
                ) {
                    self.flush();
                    let i: usize = s[6..].parse().unwrap_or(usize::MAX);
                    if let Some(t) = sys::share_services().get(i) {
                        sys::share(t, &v.join(c));
                    }
                }
            }
            "export_pdf" => {
                if let (Tab::Note(rel), Some(v)) =
                    (self.tab(), self.core.vault.folder().map(Path::to_path_buf))
                {
                    self.flush();
                    let name = rel
                        .file_stem()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned();
                    let text = self
                        .core
                        .vault
                        .note(&rel)
                        .map(|n| n.text.clone())
                        .unwrap_or_default();
                    let dir = v.join(&rel).parent().map(Path::to_path_buf).unwrap_or(v);
                    if let Some(out) = rfd::FileDialog::new()
                        .set_title("Export To PDF")
                        .set_directory(dir)
                        .set_file_name(format!("{name}.pdf"))
                        .add_filter("PDF", &["pdf"])
                        .save_file()
                    {
                        self.export(&out, &export::pdf(&name, &text));
                        self.rescan();
                    }
                }
            }
            "paste_plain" => self.menu_command("paste", ctx, acts),
            "delete_sel" => push(key(Key::Delete, Modifiers::NONE)),
            "show_subst" => {
                self.settings = true;
                self.settings_page = 0;
            }
            "smart_quotes" => self.smart_quotes = !self.smart_quotes,
            "smart_dashes" => self.smart_dashes = !self.smart_dashes,
            "text_replace" => self.text_replace = !self.text_replace,
            "speak" => {
                if let Some(mut c) = self.speech.take() {
                    let _ = c.kill();
                }
                let text = match (self.selected_range(ctx), self.tab()) {
                    (Some((a, b)), Tab::Note(rel)) => {
                        self.core.vault.note(&rel).map(|n| n.text[a..b].to_string())
                    }
                    (None, Tab::Note(rel)) => self.core.vault.note(&rel).map(|n| {
                        let body = props::parse(&n.text).map_or(0, |(_, s)| s);
                        n.text.split('\n').skip(body).collect::<Vec<_>>().join("\n")
                    }),
                    _ => None,
                };
                if let Some(t) = text.filter(|t| !t.trim().is_empty()) {
                    self.speech = sys::speak(&t);
                }
            }
            "stop_speak" => {
                if let Some(mut c) = self.speech.take() {
                    let _ = c.kill();
                }
            }
            "ins_footnote" => {
                if let Tab::Note(rel) = self.tab() {
                    let text = self
                        .core
                        .vault
                        .note(&rel)
                        .map(|n| n.text.clone())
                        .unwrap_or_default();
                    let n = (1..)
                        .find(|i| !text.contains(&format!("[^{i}]")))
                        .unwrap_or(1);
                    let sep = if text.ends_with('\n') { "\n" } else { "\n\n" };
                    self.set_text(&rel, format!("{text}{sep}[^{n}]: "));
                    self.edit_op = Some(EditOp::Insert(format!("[^{n}]\u{0}")));
                }
            }
            "fold_more" => acts.push(Act::FoldStep(true)),
            "fold_less" => acts.push(Act::FoldStep(false)),
            "ribbon" => self.ribbon = !self.ribbon,
            "split_right" => acts.push(Act::Split(false)),
            "split_down" => acts.push(Act::Split(true)),
            "reload" => self.run_cmd(Command::Reload),
            "devtools" => self.devtools = !self.devtools,
            "pop_out" => acts.push(Act::PopOut),
            "on_top" => {
                self.on_top = !self.on_top;
                ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(if self.on_top {
                    egui::WindowLevel::AlwaysOnTop
                } else {
                    egui::WindowLevel::Normal
                }));
            }
            "release_notes" => self.release_notes = true,
            "homepage" => ctx.open_url(egui::OpenUrl::new_tab(HOMEPAGE)),
            "community" => ctx.open_url(egui::OpenUrl::new_tab(format!("{HOMEPAGE}/issues"))),
            // as a web link of a note: in the web viewer if the setting says so
            "docs" if self.web_links => acts.push(Act::OpenWeb(notes_core::sys::DOCS_URL.into())),
            "docs" => ctx.open_url(egui::OpenUrl::new_tab(notes_core::sys::DOCS_URL)),
            "debug_info" => self.debug_info = true,
            "open_default" | "reveal_os" => {
                if let (Some(v), Some(c)) = (
                    self.core.vault.folder().map(Path::to_path_buf),
                    self.current(),
                ) {
                    self.flush();
                    if id == "reveal_os" {
                        sys::reveal(&v.join(c));
                    } else {
                        acts.push(Act::OpenDefault(c));
                    }
                }
            }
            "sandbox" => {
                self.switch_vault(demo::vault());
            }
            "welcome" => acts.push(Act::OpenLink("Welcome".into())),
            _ => {}
        }
    }

    /// What a `--screenshot` run shows: the sample vault in `d`, the fixture of this run
    /// (`demo::fixture`), and the `--view` that was asked for. Nothing here opens or names
    /// another folder with sample files, the sandbox least of all.
    fn shot_scene(&mut self, d: PathBuf, view: &str, ctx: &egui::Context) {
        self.open_vault(d.clone());
        self.core.ws.collapsed = ["Archive", "Books", "Notes", "Travel", "Templates"]
            .iter()
            .map(PathBuf::from)
            .collect();
        self.core.ws.tabs.clear();
        self.open(PathBuf::from("Projects/Website relaunch.md"), true);
        match view {
            "canvas" => self.open(PathBuf::from("Board.canvas"), false),
            "graph" => self.show_tab(Tab::Graph, false, true),
            "reading" => self.core.ws.tabs[0].mode = Mode::Reading,
            "source" => self.core.ws.tabs[0].mode = Mode::Source,
            "right" => self.right = true,
            "ideen" => self.open(PathBuf::from("Ideas.md"), false),
            "study" => self.open(PathBuf::from("Study notes.md"), false),
            "study-read" => {
                self.open(PathBuf::from("Study notes.md"), false);
                self.core.ws.tabs[0].mode = Mode::Reading;
            }
            "split" => {
                self.split(false);
                self.open(PathBuf::from("Study notes.md"), false);
                self.left = false;
            }
            "stacked" => {
                self.open(PathBuf::from("Ideas.md"), true);
                self.open(PathBuf::from("Goals.md"), true);
                self.stacked = true;
                self.left = false;
            }
            "find" => {
                self.find = Some(extras::FindBar {
                    q: "launch".into(),
                    replace: true,
                    ..Default::default()
                });
            }
            "german" => {
                i18n::set_lang(1);
                self.palette = Some((PKind::Commands, String::new(), 0));
            }
            "tasks" => self.open(PathBuf::from("Projects/Move 2027.md"), false),
            "docback" => self.doc_backlinks = true,
            "hotkeys" => {
                self.settings = true;
                self.settings_page = 5;
            }
            "base" | "base-kanban" | "base-cards" => {
                self.open(PathBuf::from("Library.base"), false);
                if let Some((_, st)) = self.bases.get_mut(&PathBuf::from("Library.base")) {
                    st.view = match view {
                        "base-kanban" => 1,
                        "base-cards" => 2,
                        _ => 0,
                    };
                }
            }
            "base-map" | "base-list" => {
                self.open(PathBuf::from("Places.base"), false);
                if let Some((_, st)) = self.bases.get_mut(&PathBuf::from("Places.base")) {
                    st.view = if view == "base-list" { 1 } else { 0 };
                }
            }
            "base-embed" => {
                self.open(PathBuf::from("Projects/Reading list.md"), false);
                self.core.ws.tabs[0].mode = Mode::Reading;
            }
            "props" => self.open(PathBuf::from("Travel/Weekend at the lake.md"), false),
            // a new script in its editor; and run, with what it printed (the frames of the
            // run take its output in)
            "script" | "script-output" => {
                self.core.ws.collapsed.remove(Path::new("Scripts"));
                self.run_cmd(Command::NewScript(None));
                if view == "script-output" {
                    self.run_cmd(Command::RunScript(None));
                }
            }
            // a script that still runs while a note is shown: named above the status bar
            "script-running" => {
                let _ = fs::create_dir_all(d.join("Scripts"));
                let _ = fs::write(
                    d.join("Scripts/Slow report.py"),
                    "import time\nprint(\"# Working\")\ntime.sleep(9)\n",
                );
                self.rescan();
                self.run_cmd(Command::RunScript(Some("Scripts/Slow report.py".into())));
                self.open(PathBuf::from("Projects/Website relaunch.md"), false);
            }
            "settings" => self.settings = true,
            "agent-web" => self.shot_agent_web(),
            "palette" => self.palette = Some((PKind::Commands, String::new(), 6)),
            "vaults" => {
                self.core.vaults =
                    vec![d.clone(), d.parent().unwrap_or(&d).join("Project archive")];
                self.manage = true;
            }
            // (the preferences of a vault that is not open, with a remote nobody is asked for)
            "vault-prefs" => {
                let other = d.parent().unwrap_or(&d).join("Project archive");
                self.core.vaults = vec![d.clone(), other.clone()];
                self.manage = true;
                self.shot_vault_prefs(other, "github.com");
            }
            "switcher" => {
                self.core.vaults =
                    vec![d.clone(), d.parent().unwrap_or(&d).join("Project archive")];
                self.show_switcher = true;
            }
            "complete" => {
                self.open(PathBuf::from("Welcome.md"), false);
                self.apply(Act::StartEdit(PathBuf::from("Welcome.md"), 2, 1), ctx);
                self.edit_buf = "This folder is now your vault, see [[We".into();
            }
            "bookmarks" => {
                let vk = self.core.vault.key();
                self.core.ws.bookmarks = vec![
                    (vk.clone(), "Projects/Website relaunch.md".into()),
                    (vk, "Ideas.md".into()),
                ];
                self.left_view = LeftView::Bookmarks;
            }
            "edithead" => {
                self.open(PathBuf::from("Welcome.md"), false);
                self.apply(Act::StartEdit(PathBuf::from("Welcome.md"), 0, 1), ctx);
            }
            // the scenes of the pictures in docs/ (they set what a click would, nothing else)
            "search" => {
                self.left_view = LeftView::Search;
                self.search = "launch".into();
            }
            "quick" => self.palette = Some((PKind::Switcher, "re".into(), 0)),
            "merge" => self.palette = Some((PKind::Merge, String::new(), 0)),
            "templates" => self.palette = Some((PKind::Templates, String::new(), 0)),
            "outline" | "tags" | "outgoing" => {
                self.open(PathBuf::from("Study notes.md"), false);
                self.right = true;
                self.right_view = match view {
                    "outline" => RightView::Outline,
                    "tags" => RightView::Tags,
                    _ => RightView::Outgoing,
                };
            }
            "slides" => {
                self.open(PathBuf::from("Ideas.md"), false);
                self.slides = Some((PathBuf::from("Ideas.md"), 0));
            }
            "help" => self.help = true,
            "light" => {
                self.dark = false;
                apply_theme(ctx, false);
            }
            "appearance" | "files-links" => {
                self.settings = true;
                self.settings_page = if view == "appearance" { 1 } else { 2 };
            }
            "newtab" => self.run_cmd(Command::NewTab),
            // git: the vault is made a repository over the next frames (`App::shot_git`)
            // (and, for what waits on the remote, given a remote of the run's own that is ahead)
            "git" | "git-diff" | "git-diff-split" | "git-history" | "git-incoming"
            | "git-incoming-diff" | "git-notice" => {
                self.shot_git = Some((view.to_string(), 0, None))
            }
            // (the sign-ins a remote would have asked for: no remote is spoken to for a picture)
            "settings-git" => {
                self.core.stored.git_signins = [
                    ("github.com".to_string(), false),
                    ("git.example.org".to_string(), true),
                ]
                .into();
                (self.settings, self.settings_page) = (true, GIT_PAGE);
            }
            _ => {}
        }
    }

    /// Open tabs as text (`Workspace::session`).
    #[cfg(test)]
    fn session(&self) -> String {
        self.core.ws.session()
    }

    /// Reopen the tabs saved by `session` (`Core::restore_session`).
    #[cfg(test)]
    fn restore_session(&mut self, s: &str) {
        self.core_call(|c, d| ((), c.restore_session(s, d)), None);
    }

    fn tab(&self) -> Tab {
        self.core.ws.tab()
    }
    fn mode(&self) -> Mode {
        self.core.ws.mode()
    }
    fn current(&self) -> Option<PathBuf> {
        self.core.ws.current()
    }

    /// Open the vault at `dir` (`Core::open_vault`). False when the open vault still holds
    /// changes that could be saved nowhere: it stays open. Also when `dir` cannot be read.
    fn open_vault(&mut self, dir: PathBuf) -> bool {
        self.core_call(|c, d| c.open_vault(dir, d), None)
    }

    /// Read the vault again once a folder that could not be listed is due for it
    /// (`Core::retry_blind`, part of `Core::tick`).
    #[cfg(test)]
    // (the tests that use it are Unix ones)
    #[cfg_attr(not(unix), allow(dead_code))]
    fn retry_blind(&mut self, ctx: &egui::Context) {
        self.core_call(|c, d| ((), c.retry_blind(d)), Some(ctx));
    }

    /// Read the vault again (`Core::rescan`).
    fn rescan(&mut self) {
        self.core_call(|c, d| ((), c.rescan(d)), None);
    }

    /// Open a file in the current tab (or a new one).
    fn open(&mut self, rel: PathBuf, new_tab: bool) {
        self.run_cmd(Command::Open { rel, new_tab });
    }

    /// Show `tab` (`Core::show_tab`).
    fn show_tab(&mut self, tab: Tab, new_tab: bool, record: bool) {
        self.core_call(|c, d| ((), c.show_tab(tab, new_tab, record, d)), None);
    }

    /// What the check-mark menu items show: (id, checked, enabled).
    fn menu_states(&self) -> Vec<(&'static str, bool, bool)> {
        let note = matches!(self.tab(), Tab::Note(_));
        let mode = self.mode();
        vec![
            ("reading", note && mode == Mode::Reading, note),
            ("live_source", note && mode == Mode::Source, note),
            ("left", self.left, true),
            ("right", self.right, true),
            ("ribbon", self.ribbon, true),
            ("smart_quotes", self.smart_quotes, true),
            ("smart_dashes", self.smart_dashes, true),
            ("text_replace", self.text_replace, true),
            ("on_top", self.on_top, true),
        ]
    }

    /// File ▸ Open Recent shows the files of `recent`.
    fn update_recent_menu(&self) {
        menu::set_recent(self.recent_items());
    }
    /// The entries of that menu: what `menu_command` is given for one (the path as it is on
    /// disk, `path_text`), and the name it is shown with. Nothing is asked of the disk: a file
    /// of the open vault is shown where the vault lists it, one of another vault as the start
    /// found it. One removed since stays; picking it says so (`menu_command`).
    fn recent_items(&self) -> Vec<(String, String)> {
        let vault = &self.core.vault;
        self.core
            .ws
            .recent
            .iter()
            .filter(|p| match self.core.recent_place(p) {
                Some((v, rel)) if vault.root.as_ref() == Some(&v) => vault.holds(&rel),
                _ => true,
            })
            .map(|p| {
                (
                    format!("recent:{}", path_text(p)),
                    p.file_stem()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned(),
                )
            })
            .collect()
    }

    /// The pane or window that is drawn now, or, between frames, the one commands go to.
    fn view_key(&self, ctx: &egui::Context) -> (usize, egui::ViewportId) {
        (
            if self.in_panes || self.pane_key == panes::POPOUT_PANE {
                self.pane_key
            } else {
                self.focus
            },
            ctx.viewport_id(),
        )
    }

    /// Where egui keeps the undo history and the selection of an editor (`kind`: "src" or
    /// "live") of the note `rel` in this pane or window. Of this very note: the id goes
    /// along when the note is renamed, and a note that stands at its path later, or in
    /// another vault, has another one. And of this view of it: the same note in a second
    /// pane has its own selection there.
    // ponytail: panes are told apart by their place; after one is closed, the next takes over
    // its selection (never its undo history: see `complete::editor`)
    pub(crate) fn editor_id(&mut self, ctx: &egui::Context, kind: &str, rel: &Path) -> Id {
        let doc = match self.doc_ids.get(rel) {
            Some(d) => *d,
            None => {
                self.doc_n += 1;
                self.doc_ids.insert(rel.to_path_buf(), self.doc_n);
                self.doc_n
            }
        };
        Id::unique((kind, doc, self.view_key(ctx)))
    }

    /// The selected text of the open editor, as a byte range of the note.
    pub(crate) fn selected_range(&self, ctx: &egui::Context) -> Option<(usize, usize)> {
        let rel = self.current()?;
        // (a note without a number had no editor yet)
        let doc = *self.doc_ids.get(&rel)?;
        let id = |kind: &str| Id::unique((kind, doc, self.view_key(ctx)));
        let text = &self.core.vault.note(&rel)?.text;
        let byte = md::live::byte_at;
        let range = |id: Id| {
            egui::TextEdit::load_state(ctx, id)
                .and_then(|s| s.cursor.char_range())
                .map(|r| {
                    (
                        r.primary.index.0.min(r.secondary.index.0),
                        r.primary.index.0.max(r.secondary.index.0),
                    )
                })
        };
        let sel = match (&self.live_edit, self.mode()) {
            // the block that is edited is this view's: the editor another pane or window had
            // open earlier holds a selection of another block
            (Some((r, s, c)), Mode::Live) if *r == rel && self.live_view == self.view_key(ctx) => {
                range(id("live")).map(|(a, b)| Edit::new(*s, *c).bytes(text, &self.edit_buf, a, b))
            }
            (_, Mode::Source) => range(id("src")).map(|(a, b)| (byte(text, a), byte(text, b))),
            _ => None,
        };
        sel.filter(|(a, b)| b > a && *b <= text.len())
    }

    /// The text a file with a pending edit is saved as: a note's text, or an open canvas or
    /// base written out.
    #[cfg(test)]
    pub(crate) fn pending_text(&mut self, rel: &Path) -> Option<String> {
        self.with_docs(|v, d| v.pending_text(rel, &*d))
    }

    /// Write the pending edits to disk (`Core::flush`): notes, canvases and bases alike.
    fn flush(&mut self) {
        self.core_call(|c, d| ((), c.flush(d)), None);
    }

    /// What was typed, saved (`Core::save_typed`): the links a rename rewrote are left to
    /// the frames that write them. Where only an edit of the window's own is to be on disk
    /// now (another pane, a canvas let go).
    fn save_typed(&mut self) {
        self.core_call(|c, d| ((), c.save_typed(d)), None);
    }

    /// Make a file and show it (`Vault::create`).
    #[cfg(test)]
    fn create(&mut self, rel: PathBuf, body: &str) {
        self.run(|v, d| v.create(&rel, body, d));
    }

    /// An edit of a note, typed here (`Command::SetText`).
    fn set_text(&mut self, rel: &Path, text: String) {
        self.run_cmd(Command::SetText {
            rel: rel.to_path_buf(),
            text,
        });
    }

    /// Insert text after the block being edited, or at the end of the note.
    fn insert_text(&mut self, rel: &Path, ins: &str) {
        let at = self.insert_at(rel);
        self.run_cmd(Command::InsertText {
            rel: rel.to_path_buf(),
            at,
            text: ins.to_string(),
        });
    }

    /// Where text goes into the note at `rel`: after the block being edited, else at the end.
    fn insert_at(&self, rel: &Path) -> Option<usize> {
        match &self.live_edit {
            Some((r, s, c)) if r == rel => Some(s + c),
            _ => None,
        }
    }

    /// Rename a file or folder (`Command::Rename`).
    #[cfg(test)]
    fn rename(&mut self, rel: PathBuf, new_name: String) {
        self.run_cmd(Command::Rename {
            rel,
            name: new_name,
        });
    }

    /// Move a file into the vault's own `.trash` folder (recoverable).
    fn trash(&mut self, rel: PathBuf) {
        self.run_cmd(Command::Trash(rel));
    }

    /// The move to the trash itself (`Vault::to_trash`), as the tests ask for it.
    #[cfg(test)]
    fn trash_at(&mut self, rel: &Path) -> Option<PathBuf> {
        let (at, fx) = self.with_docs(|v, d| v.to_trash(rel, d));
        self.apply_effects(fx, None);
        at
    }

    /// Copy a file into the attachment folder (`Vault::import_file`).
    fn import_file(&mut self, src: &Path) -> Option<PathBuf> {
        let (at, fx) = self.core.vault.import_file(src);
        self.apply_effects(fx, None);
        at
    }

    fn apply(&mut self, act: Act, ctx: &egui::Context) {
        match act {
            Act::Cmd(c) => self.command(c, ctx),
            Act::Open(p, new_tab) => self.command(Command::Open { rel: p, new_tab }, ctx),
            Act::OpenLink(t) => self.command(Command::OpenLink(t), ctx),
            Act::NewNote(folder) => self.command(Command::NewNote(folder), ctx),
            Act::NewCanvas => self.command(Command::NewCanvas, ctx),
            Act::NewFolder(parent) => self.command(Command::NewFolder(parent), ctx),
            Act::NewTab => self.command(Command::NewTab, ctx),
            Act::Rename(p, n) => self.command(Command::Rename { rel: p, name: n }, ctx),
            Act::StartRename(rel) => {
                let name = if self.core.vault.folders.contains(&rel) {
                    rel.file_name()
                } else {
                    rel.file_stem()
                }
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
                self.renaming = Some((rel, name));
                self.left = true;
                self.left_view = LeftView::Files;
            }
            Act::RenameBuf(b) => {
                if let Some((_, buf)) = &mut self.renaming {
                    *buf = b;
                }
            }
            Act::ToggleFolder(f) => {
                if !self.core.ws.collapsed.remove(&f) {
                    self.core.ws.collapsed.insert(f);
                }
            }
            Act::SelectTab(i) => self.command(Command::SelectTab(i), ctx),
            Act::MoveTab(from, to) => self.command(Command::MoveTab { from, to }, ctx),
            Act::AppendLine => {
                if let Tab::Note(rel) = self.tab() {
                    let added = Edit::append(
                        &self
                            .core
                            .vault
                            .note(&rel)
                            .map(|n| n.text.clone())
                            .unwrap_or_default(),
                    );
                    self.set_text(&rel, added.text);
                    self.apply(Act::StartEdit(rel, added.edit.start, added.edit.count), ctx);
                }
            }
            Act::AskDelete(p) => self.confirm_delete = Some(p),
            Act::ToggleBookmark(p) => self.command(
                Command::ToggleBookmark(Some(p).filter(|p| !p.as_os_str().is_empty())),
                ctx,
            ),
            Act::ToggleTask(rel, line) => self.command(Command::ToggleTask { rel, line }, ctx),
            Act::Search(q) => {
                self.left = true;
                self.left_view = LeftView::Search;
                if !q.is_empty() {
                    self.search = q;
                }
                self.focus_search = true;
            }
            Act::Graph => self.command(
                Command::Show {
                    tab: Tab::Graph,
                    new_tab: true,
                },
                ctx,
            ),
            Act::Daily => self.command(Command::Daily, ctx),
            Act::Palette(k) => {
                if k == PKind::Templates && !matches!(self.tab(), Tab::Note(_)) {
                    return;
                }
                self.palette = Some((k, String::new(), 0));
            }
            Act::InsertTemplate(t) => self.command(
                Command::InsertTemplate {
                    template: t,
                    at: None,
                },
                ctx,
            ),
            Act::CanvasAddNote(note) => {
                if let Tab::Canvas(c) = self.tab() {
                    if self.core.vault.unreadable().contains(&c) {
                        return; // not shown, and never written
                    }
                    if let Some(view) = self.canvases.get_mut(&c) {
                        view.apply(canvas::Op::Add {
                            card: canvas::Card::File {
                                file: rel_str(&note),
                                subpath: String::new(),
                            },
                            center: self.canvas_pos.into(),
                        });
                    }
                }
            }
            Act::ToggleReading => self.command(Command::ToggleReading, ctx),
            Act::ToggleLiveSource => self.command(Command::ToggleLiveSource, ctx),
            Act::SetMode(m) => self.command(Command::SetMode(m), ctx),
            Act::ToggleLeft => self.left = !self.left,
            Act::ToggleRight => self.right = !self.right,
            Act::CloseTab(i) => {
                self.command(Command::CloseTab(Some(i).filter(|i| *i != usize::MAX)), ctx)
            }
            Act::Settings => self.settings = true,
            Act::AgentSettings => (self.settings, self.settings_page) = (true, AGENT_PAGE),
            Act::ToggleAgent => self.toggle_agent(),
            Act::ToggleTheme => {
                self.dark = !self.dark;
                apply_theme(ctx, self.dark);
            }
            Act::OpenVault => {
                if let Some(d) = rfd::FileDialog::new()
                    .set_title("Choose a folder for the vault")
                    .pick_folder()
                {
                    self.switch_vault(d);
                }
            }
            Act::SwitchVault(d) => self.command(Command::SwitchVault(d), ctx),
            Act::ManageVaults(on) => {
                self.manage = on;
                self.new_vault = None;
            }
            Act::ForgetVault(d) => self.command(Command::ForgetVault(d), ctx),
            Act::VaultPrefs(vault) => self.ask_vault_prefs(vault),
            Act::CreateVault => self.create_vault(),
            Act::NewBase(folder) => self.command(
                Command::NewBase(Some(folder).filter(|f| f.as_os_str() != "\u{1}here")),
                ctx,
            ),
            Act::InsertBase => self.command(Command::InsertBase { at: None }, ctx),
            Act::AddProperty => {
                if let Tab::Note(rel) = self.tab() {
                    self.props.new_key = Some(props::NewKey::new(rel, None));
                    self.live_if_source();
                }
            }
            Act::Fold(line) => {
                if let Some(rel) = self.current() {
                    let f = self.folds.entry(rel).or_default();
                    match f.iter().position(|l| *l == line) {
                        Some(i) => {
                            f.remove(i);
                        }
                        None => f.push(line),
                    }
                }
            }
            Act::ToggleFrameTimes => {
                self.frame_times = match self.frame_times {
                    Some(_) => None,
                    None => Some(frametime::Meter::default()),
                };
            }
            Act::ToggleFormatted => {
                // (of a text file that is no note: `files`)
                if let (Tab::File(rel), Some(v)) = (self.tab(), self.core.vault.folder())
                    && notes_core::content::text_lang(&rel).is_some()
                {
                    files::toggle_raw(&v.join(rel));
                }
            }
            Act::FoldAll(on) => {
                if let Some(rel) = self.current() {
                    let text = self
                        .core
                        .vault
                        .note(&rel)
                        .map(|n| n.text.clone())
                        .unwrap_or_default();
                    let lines: Vec<&str> = text.split('\n').collect();
                    let all: Vec<usize> = if on { md::foldable(&lines) } else { vec![] };
                    self.folds.insert(rel, all);
                }
            }
            Act::Find(replace) => {
                if matches!(self.tab(), Tab::Note(_)) {
                    let fb = self.find.get_or_insert_with(Default::default);
                    fb.focus = true;
                    fb.replace |= replace;
                }
            }
            Act::Slides => {
                if let Tab::Note(rel) = self.tab() {
                    self.flush();
                    self.slides = Some((rel, 0));
                }
            }
            Act::RandomNote => self.command(Command::RandomNote, ctx),
            Act::UniqueNote => self.command(Command::UniqueNote, ctx),
            Act::MergeInto(t) => self.command(Command::MergeInto(t), ctx),
            Act::Extract => self.extract_selection(ctx),
            Act::SaveWorkspace(n) => self.save_workspace(&n),
            Act::LoadWorkspace(n) => self.load_workspace(&n),
            Act::Move(from, to) => self.command(
                Command::Move {
                    from,
                    to_folder: to,
                },
                ctx,
            ),
            Act::CopyUri => {
                if let Some(c) = self.current() {
                    ctx.copy_text(self.uri_for(&c));
                }
            }
            Act::Split(down) => self.split(down),
            Act::Menu(id) => {
                let mut more = vec![];
                self.menu_command(id, ctx, &mut more);
                for a in more {
                    self.apply(a, ctx);
                }
            }
            Act::LoadWhole => {
                if let (Tab::File(rel), Some(v)) = (self.tab(), self.core.vault.folder()) {
                    files::load_whole(&v.join(rel));
                }
            }
            Act::OpenDefault(rel) => {
                if let Some(v) = self.core.vault.folder().map(Path::to_path_buf) {
                    self.flush();
                    if notes_core::script::is_script(&rel) {
                        // (the system would run it with its own Python, outside the app's sandbox)
                        self.error = Some((crate::i18n::tr("A script is not handed to another program: the app runs it itself.").to_string(), None));
                    } else if notes_core::paths::inside(&rel) {
                        sys::open_external(&v.join(rel));
                    }
                }
            }
            Act::DocBacklinks => self.doc_backlinks = !self.doc_backlinks,
            Act::RightView(v) => {
                self.right = true;
                self.right_view = v;
            }
            Act::GitAsk(remote) => {
                (self.right, self.right_view) = (true, RightView::Git);
                self.git_ui.ask(remote);
            }
            // (never given up without the question. Where no merge is known of, that is
            // said, and git is asked nothing: one that another program began since the
            // repository was read is not given up unseen)
            Act::GitAbortAsk
                if self
                    .core
                    .git
                    .as_ref()
                    .and_then(|git| git.state().repo())
                    .is_some_and(|repo| repo.merging) =>
            {
                self.git_ui.abort = true
            }
            Act::GitAbortAsk => {
                self.error = Some((
                    crate::i18n::tr("No merge is in progress.").to_string(),
                    None,
                ))
            }
            Act::GitSignInAsk => self.ask_sign_in(),
            Act::GitCloneAsk => self.git_ui.ask_clone(),
            Act::Reveal(rel) => {
                for a in rel.ancestors().skip(1) {
                    self.core.ws.collapsed.remove(a);
                }
                self.left = true;
                self.left_view = LeftView::Files;
                self.reveal = Some(rel);
            }
            Act::FoldStep(more) => {
                if let Some(rel) = self.current() {
                    let text = self
                        .core
                        .vault
                        .note(&rel)
                        .map(|n| n.text.clone())
                        .unwrap_or_default();
                    let lines: Vec<&str> = text.split('\n').collect();
                    md::fold_step(&lines, self.folds.entry(rel).or_default(), more);
                }
            }
            Act::PopOut => self.pop_out(),
            Act::ToggleStacked => self.stacked = !self.stacked,
            Act::OpenWeb(u) => self.command(
                Command::Show {
                    tab: Tab::Web(self.web_address(&u)),
                    new_tab: true,
                },
                ctx,
            ),
            Act::Recovery => {
                self.settings = true;
                self.settings_page = 6;
                self.recovery_sel = None;
                self.recovery_dest = None;
            }
            Act::ScrollTo(i) => {
                self.scroll_to = Some(i);
                self.live_if_source();
            }
            Act::RenameCurrent => self.focus_title = self.current(),
            Act::DeleteCurrent => self.confirm_delete = self.current(),
            Act::Back => self.command(Command::Back, ctx),
            Act::Forward => self.command(Command::Forward, ctx),
            Act::StartEdit(rel, s, c) => {
                if let Some(n) = self.core.vault.note(&rel) {
                    let lines: Vec<&str> = n.text.split('\n').collect();
                    self.edit_buf = Edit::new(s, c).text(&lines);
                    // the undo history of the block edited before must not be replayed into this one
                    let id = self.editor_id(ctx, "live", &rel);
                    if let Some(mut st) = egui::TextEdit::load_state(ctx, id) {
                        st.clear_undoer();
                        st.store(ctx, id);
                    }
                    self.live_view = self.view_key(ctx);
                    self.live_edit = Some((rel, s, c));
                    self.edit_focus = true;
                }
            }
            Act::StopEdit(s) => {
                if self.live_edit.as_ref().is_some_and(|(_, es, _)| *es == s) {
                    self.live_edit = None;
                }
            }
            Act::CollapseAll => {
                if self.core.ws.collapsed.is_empty() {
                    self.core.ws.collapsed = self.core.vault.folders.iter().cloned().collect();
                } else {
                    self.core.ws.collapsed.clear();
                }
            }
        }
    }

    /// Run a command of the core, with what the window does around it: the window's own part
    /// of it (the title field that takes the keys, the name being typed, the vault manager)
    /// and what the core cannot know (the cursor, the panes).
    fn command(&mut self, c: Command, _ctx: &egui::Context) {
        match c {
            Command::NewNote(_) => {
                self.run_cmd(c);
                self.focus_title = self.current();
            }
            Command::NewFolder(parent) => {
                if let Some(rel) = self.core_call(|core, d| core.new_folder(&parent, d), None) {
                    let name = rel
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned();
                    self.renaming = Some((rel, name));
                }
            }
            Command::Rename { .. } => {
                self.renaming = None;
                self.run_cmd(c)
            }
            Command::InsertTemplate { template, .. } => {
                if let Some(rel) = self.current() {
                    let at = self.insert_at(&rel);
                    self.run_cmd(Command::InsertTemplate { template, at });
                }
            }
            Command::InsertBase { .. } => {
                if let Tab::Note(rel) = self.tab() {
                    let at = self.insert_at(&rel);
                    self.run_cmd(Command::InsertBase { at });
                }
            }
            Command::ToggleReading | Command::ToggleLiveSource | Command::SetMode(_) => {
                self.run_cmd(c);
                self.live_edit = None;
            }
            // the last tab of a pane closes the pane
            Command::CloseTab(i) => self.close_tab(i.unwrap_or(usize::MAX)),
            Command::SwitchVault(d) => {
                if d.is_dir() {
                    self.switch_vault(d);
                }
            }
            Command::CreateVault { parent, name } => {
                if let Some(dir) = notes_core::vaults::make(&parent, &name) {
                    self.switch_vault(dir);
                }
            }
            Command::LoadLayout(n) => self.load_workspace(&n),
            // (asked first: `trash::TrashView::confirm`; the count told is of the trash as it is)
            Command::DeleteTrashed(_) | Command::EmptyTrash => {
                self.run_cmd(Command::ListTrash);
                self.trash.confirm = Some(c);
            }
            _ => self.run_cmd(c),
        }
    }

    /// The note shown as source is shown in Live Preview (to show a line or a property of it).
    fn live_if_source(&mut self) {
        if self
            .core
            .ws
            .tabs
            .get(self.core.ws.active)
            .is_some_and(|t| t.mode == Mode::Source)
        {
            self.run_cmd(Command::SetMode(Mode::Live));
        }
    }
}

// ---------- theme & fonts ----------

fn apply_theme(ctx: &egui::Context, dark: bool) {
    let p = pal(dark);
    let mut v = if dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    v.panel_fill = p.side;
    v.window_fill = p.side;
    v.extreme_bg_color = p.bg;
    v.faint_bg_color = p.code_bg;
    v.hyperlink_color = p.accent;
    v.selection.bg_fill = p.accent.gamma_multiply(0.4);
    v.selection.stroke = Stroke::new(1.0, p.accent);
    v.override_text_color = Some(p.text);
    v.window_stroke = Stroke::new(1.0, p.border);
    v.window_corner_radius = CornerRadius::same(10);
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, p.border);
    v.widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
    v.widgets.inactive.bg_fill = p.border;
    v.widgets.inactive.bg_stroke = Stroke::NONE;
    v.widgets.hovered.weak_bg_fill = p.hover;
    v.widgets.hovered.bg_stroke = Stroke::NONE;
    v.widgets.active.weak_bg_fill = p.hover;
    for w in [
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
    ] {
        w.corner_radius = CornerRadius::same(5);
    }
    ctx.set_visuals(v);
}

fn install_fonts(ctx: &egui::Context) {
    let read = |c: &[&str]| c.iter().find_map(|p| fs::read(p).ok());
    let mut defs = egui::FontDefinitions::default();
    // system UI font first (variable on macOS/Windows 11, so bold works); egui's fonts stay as fallback for symbols
    if let Some(b) = read(&[
        "/System/Library/Fonts/SFNS.ttf",
        "C:\\Windows\\Fonts\\SegUIVar.ttf",
        "C:\\Windows\\Fonts\\segoeui.ttf",
        "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
        "/usr/share/fonts/noto/NotoSans-Regular.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "/usr/share/fonts/TTF/DejaVuSans.ttf",
    ]) {
        defs.font_data
            .insert("sys".into(), Arc::new(egui::FontData::from_owned(b)));
        defs.families
            .entry(egui::FontFamily::Proportional)
            .or_default()
            .insert(0, "sys".into());
    }
    if let Some(b) = read(&[
        "/System/Library/Fonts/SFNSMono.ttf",
        "C:\\Windows\\Fonts\\consola.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
        "/usr/share/fonts/TTF/DejaVuSansMono.ttf",
    ]) {
        defs.font_data
            .insert("sysmono".into(), Arc::new(egui::FontData::from_owned(b)));
        defs.families
            .entry(egui::FontFamily::Monospace)
            .or_default()
            .insert(0, "sysmono".into());
    }
    ctx.set_fonts(defs);
    ctx.global_style_mut(|s| {
        use egui::TextStyle::*;
        s.text_styles.insert(Body, FontId::proportional(14.0));
        s.text_styles.insert(Button, FontId::proportional(14.0));
        s.text_styles.insert(Small, FontId::proportional(12.0));
        s.text_styles.insert(Heading, FontId::proportional(20.0));
        s.text_styles.insert(Monospace, FontId::monospace(13.0));
        s.spacing.button_padding = Vec2::new(8.0, 4.0);
    });
}

// ---------- small widgets ----------

/// Text that is clicked (an entry of a sidebar list): the pointer shows that over it.
fn link_label(ui: &mut egui::Ui, text: impl Into<egui::WidgetText>) -> egui::Response {
    ui.add(egui::Label::new(text).sense(Sense::click()))
        .on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn icon_btn(ui: &mut egui::Ui, icon: &str, tip: &str, on: bool, p: &Pal) -> bool {
    icon_resp(ui, icon, tip, on, p).clicked()
}

/// A drawn line icon that reacts to hover; all icon buttons use this, never a font glyph.
fn icon_resp(ui: &mut egui::Ui, icon: &str, tip: &str, on: bool, p: &Pal) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(Vec2::splat(28.0), Sense::click());
    if resp.hovered() || on {
        ui.painter().rect_filled(r, 5.0, p.hover);
    }
    let c = if on || resp.hovered() {
        p.text
    } else {
        p.muted
    };
    icons::draw(ui.painter(), r, icon, c);
    resp.on_hover_text(tip)
}

/// Icon button that opens a menu.
fn icon_menu(ui: &mut egui::Ui, icon: &str, tip: &str, p: &Pal, add: impl FnOnce(&mut egui::Ui)) {
    let resp = icon_resp(ui, icon, tip, false, p);
    egui::Popup::menu(&resp).show(add);
}

/// One row of the file tree.
struct TreeRow<'a> {
    depth: usize,
    label: &'a str,
    /// what a file that is no note is (`CANVAS`, `PDF`…); empty: nothing is shown
    badge: &'a str,
    /// a folder: open or not; none for a file
    folder: Option<bool>,
    selected: bool,
    /// the colour of its name where git has a change for it (`Pal::git`: the file's own, or
    /// for a folder that of a changed one, with changes below it); none: as every other name
    git: Option<Color32>,
}

fn tree_row(ui: &mut egui::Ui, row: &TreeRow, p: &Pal) -> egui::Response {
    let TreeRow {
        depth,
        label,
        badge,
        folder,
        selected,
        git,
    } = *row;
    let w = ui.available_width();
    let (r, resp) = ui.allocate_exact_size(Vec2::new(w, 27.0), Sense::click_and_drag());
    let painter = ui.painter();
    if resp.dnd_hover_payload::<PathBuf>().is_some() && folder.is_some() {
        painter.rect(
            r,
            6.0,
            p.accent.gamma_multiply(0.15),
            Stroke::new(1.0, p.accent),
            egui::StrokeKind::Inside,
        );
    } else if selected {
        painter.rect_filled(r, 6.0, p.hover);
    } else if resp.hovered() {
        painter.rect_filled(r, 6.0, p.hover.gamma_multiply(0.6));
    }
    for d in 1..=depth {
        let x = r.left() + 18.0 * d as f32 - 4.0;
        painter.vline(x, r.y_range(), Stroke::new(1.0, p.border));
    }
    let x0 = r.left() + 18.0 * depth as f32 + 12.0;
    if let Some(open) = folder {
        icons::draw(
            painter,
            Rect::from_center_size(Pos2::new(x0 + 4.0, r.center().y), Vec2::splat(16.0)),
            if open { "chev-down" } else { "chev-right" },
            p.faint,
        );
    }
    let tx = x0 + 18.0;
    // (the row that is selected is told by what is behind its name: that stays as it is)
    let color = git.unwrap_or(if selected {
        p.text
    } else {
        p.text.gamma_multiply(0.88)
    });
    let galley = painter.layout_no_wrap(label.to_string(), FontId::proportional(14.5), color);
    let gw = galley.size().x;
    painter.with_clip_rect(r).galley(
        Pos2::new(tx, r.center().y - galley.size().y / 2.0),
        galley,
        color,
    );
    if !badge.is_empty() {
        let br = Rect::from_min_size(
            Pos2::new(tx + gw + 6.0, r.center().y - 8.0),
            Vec2::new(badge.len() as f32 * 6.5 + 8.0, 16.0),
        );
        painter.rect_filled(br, 3.0, p.border);
        painter.text(
            br.center(),
            Align2::CENTER_CENTER,
            badge,
            FontId::proportional(10.0),
            p.muted,
        );
    }
    resp
}

// ---------- app UI parts ----------

impl App {
    fn file_tree(
        &self,
        ui: &mut egui::Ui,
        folder: &Path,
        depth: usize,
        acts: &mut Vec<Act>,
        p: &Pal,
    ) {
        let cur = self.current();
        let tree = self.core.vault.tree();
        let Some(held) = tree.get(folder) else { return };
        // (none where the vault is in no repository: every name as it always was)
        for f in &held.folders {
            let name = f
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            if let Some((rel, buf)) = &self.renaming
                && rel == f
            {
                rename_field(ui, depth, rel, buf, acts);
                continue;
            }
            let open = !self.core.ws.collapsed.contains(f);
            // a folder with changes below it, open or not: as a changed file (or one that
            // clashes, or is incoming, by what is below it: `Repo::mark_within`)
            let git = self.core.git_mark_within(f).map(|mark| p.mark(mark));
            let r = tree_row(
                ui,
                &TreeRow {
                    depth,
                    label: &name,
                    badge: "",
                    folder: Some(open),
                    selected: false,
                    git,
                },
                p,
            );
            if self.reveal.as_ref() == Some(f) {
                r.scroll_to_me(Some(Align::Center));
            }
            if r.clicked() {
                acts.push(Act::ToggleFolder(f.clone()));
            }
            // drag files and folders onto a folder to move them
            r.dnd_set_drag_payload(f.clone());
            if let Some(src) = r.dnd_release_payload::<PathBuf>() {
                acts.push(Act::Move((*src).clone(), f.clone()));
            }
            r.context_menu(|ui| {
                if ui.button(crate::i18n::tr("New note")).clicked() {
                    acts.push(Act::NewNote(f.clone()));
                    ui.close();
                }
                if ui.button(crate::i18n::tr("New folder")).clicked() {
                    acts.push(Act::NewFolder(f.clone()));
                    ui.close();
                }
                if ui.button(crate::i18n::tr("New base")).clicked() {
                    acts.push(Act::NewBase(f.clone()));
                    ui.close();
                }
                if ui.button(crate::i18n::tr("Rename…")).clicked() {
                    acts.push(Act::StartRename(f.clone()));
                    ui.close();
                }
            });
            if open {
                self.file_tree(ui, f, depth + 1, acts, p);
            }
        }
        // The rows all have one height: those above and below what is in sight are passed
        // over in one step each. (Not where a row of this folder is being renamed, or is
        // to be scrolled to: then all of them are laid out.)
        const ROW: f32 = 27.0;
        let here = |p: &Option<PathBuf>| p.as_ref().is_some_and(|p| p.parent() == Some(folder));
        let (first, last) =
            if here(&self.reveal) || here(&self.renaming.as_ref().map(|(r, _)| r.clone())) {
                (0, held.items.len())
            } else {
                let (top, sight) = (ui.cursor().top(), ui.clip_rect());
                let row = |y: f32| (((y - top) / ROW).max(0.0) as usize).min(held.items.len());
                (row(sight.top()), row(sight.bottom() + ROW))
            };
        if first > 0 {
            ui.allocate_space(Vec2::new(ui.available_width(), first as f32 * ROW));
        }
        let below = (held.items.len() - last.max(first)) as f32 * ROW;
        for (name, rel, badge) in &held.items[first..last.max(first)] {
            if let Some((r, buf)) = &self.renaming
                && r == rel
            {
                rename_field(ui, depth, r, buf, acts);
                continue;
            }
            let sel = cur.as_ref() == Some(rel);
            let git = self.core.git_mark(rel).map(|mark| p.mark(mark));
            let r = tree_row(
                ui,
                &TreeRow {
                    depth,
                    label: name,
                    badge,
                    folder: None,
                    selected: sel,
                    git,
                },
                p,
            );
            if self.reveal.as_ref() == Some(rel) {
                r.scroll_to_me(Some(Align::Center));
            }
            r.dnd_set_drag_payload(rel.clone());
            if let Some(src) = r.dnd_release_payload::<PathBuf>() {
                acts.push(Act::Move((*src).clone(), folder.to_path_buf()));
            }
            if r.clicked() {
                let new_tab = ui.input(|i| i.modifiers.command);
                acts.push(Act::Open(rel.clone(), new_tab));
            }
            r.context_menu(|ui| {
                if ui.button(crate::i18n::tr("Open in new tab")).clicked() {
                    acts.push(Act::Open(rel.clone(), true));
                    ui.close();
                }
                // (a script is run by the app alone, never by the system's Python)
                if !notes_core::script::is_script(rel)
                    && ui.button(crate::i18n::tr("Open in default app")).clicked()
                {
                    acts.push(Act::OpenDefault(rel.clone()));
                    ui.close();
                }
                if ui.button(crate::i18n::tr("Rename…")).clicked() {
                    acts.push(Act::StartRename(rel.clone()));
                    ui.close();
                }
                if ui.button(crate::i18n::tr("Copy NotesVault URL")).clicked() {
                    ui.ctx().copy_text(self.uri_for(rel));
                    ui.close();
                }
                if ui.button(crate::i18n::tr("Delete")).clicked() {
                    acts.push(Act::AskDelete(rel.clone()));
                    ui.close();
                }
            });
        }
        if below > 0.0 {
            ui.allocate_space(Vec2::new(ui.available_width(), below));
        }
    }

    fn graph(&mut self, ui: &mut egui::Ui, acts: &mut Vec<Act>, p: &Pal) {
        let (rect, resp) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
        let cur = self.current().and_then(|c| self.core.vault.note_at(&c));
        // made anew when the notes or their links changed; the dots stay where they stood
        let was = self.graph.take();
        let g = self.graph.insert(Graph::of(&self.core.vault, was));
        if g.step() {
            ui.ctx().request_repaint();
        }
        if resp.dragged() {
            self.graph_pan += resp.drag_delta();
        }
        if resp.hovered() {
            let z = ui.input(|i| i.zoom_delta() * (1.0 + i.smooth_scroll_delta.y * 0.002));
            self.graph_zoom = (self.graph_zoom * z).clamp(0.2, 5.0);
        }
        let center = rect.center().to_vec2() + self.graph_pan;
        let zoom = self.graph_zoom;
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0.0, p.bg);
        // where each dot is on the screen, worked out once; only what is in sight is drawn
        let at: Vec<Pos2> = g
            .pos
            .iter()
            .map(|v| (center + Vec2::from(*v) * zoom).to_pos2())
            .collect();
        let sight = rect.expand(60.0);
        let hover = resp.hover_pos().and_then(|m| {
            at.iter()
                .position(|pt| (*pt - m).length() < 8.0 * zoom.max(0.7))
        });
        // the dots linked with the one under the pointer: marked in one pass over the links
        let mut near = vec![hover.is_none(); at.len()];
        if let Some(h) = hover {
            near[h] = true;
            for &(a, b) in &g.edges {
                if a as usize == h {
                    near[b as usize] = true;
                } else if b as usize == h {
                    near[a as usize] = true;
                }
            }
        }
        for &(a, b) in &g.edges {
            let (from, to) = (at[a as usize], at[b as usize]);
            if !Rect::from_two_pos(from, to).intersects(rect) {
                continue;
            }
            let hl = hover.is_some_and(|h| h == a as usize || h == b as usize);
            let c = if hl {
                p.accent
            } else {
                p.muted
                    .gamma_multiply(if hover.is_some() { 0.15 } else { 0.4 })
            };
            painter.line_segment([from, to], Stroke::new(1.0, c));
        }
        for (i, note) in self.core.vault.notes().iter().enumerate() {
            let pt = at[i];
            if !sight.contains(pt) {
                continue;
            }
            let r = g.radius(i) * zoom.sqrt();
            let fade = if near[i] { 1.0 } else { 0.25 };
            let c = if hover == Some(i) || cur == Some(i) {
                p.accent
            } else {
                p.muted
            };
            painter.circle_filled(pt, r, c.gamma_multiply(fade));
            if zoom > 0.6 || hover == Some(i) {
                painter.text(
                    pt + Vec2::new(0.0, r + 3.0),
                    Align2::CENTER_TOP,
                    &note.name,
                    FontId::proportional(12.0),
                    p.text.gamma_multiply(fade * 0.85),
                );
            }
        }
        if let Some(h) = hover {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            if resp.clicked() {
                acts.push(Act::Open(self.core.vault.notes()[h].rel.clone(), false));
            }
        }
    }

    /// The lines Live Preview's editor holds in this pane or window, on the note `rel`.
    fn live_editing(&self, ctx: &egui::Context, rel: &Path) -> Option<Edit> {
        // the block is edited in the pane or window that opened it only
        let here = self.live_view == self.view_key(ctx);
        (self.live_edit.as_ref())
            .filter(|(r, _, _)| r == rel && here)
            .map(|(_, s, c)| Edit::new(*s, *c))
    }

    /// The rows of Live Preview of the note `rel` (`lines`, the body from line `body` on,
    /// folded where `folded` says): its blocks and its editor (`md::rows::Live`).
    fn live_rows(
        &self,
        ctx: &egui::Context,
        rel: &Path,
        lines: &[&str],
        (body, folded): (usize, &[usize]),
    ) -> md::rows::Live {
        let hidden = |s: usize| folded.iter().any(|&f| s > f && s < md::fold_end(lines, f));
        let editing = self.live_editing(ctx, rel);
        md::rows::Live::new(
            lines,
            body,
            hidden,
            (editing, editing.is_some() && self.edit_focus),
        )
    }

    /// Live Preview of the note `rel`, every block drawn in turn from the cursor of `ui` (tests
    /// that draw it into a column of their own; the note view draws it in its scroll area,
    /// `live_blocks`).
    #[cfg(test)]
    pub(crate) fn live_preview(
        &mut self,
        ui: &mut egui::Ui,
        rel: &Path,
        rx: &Rx,
        acts: &mut Vec<Act>,
        clicks: &mut Vec<Click>,
    ) {
        let text = (self.core.vault.note(rel).map(|n| n.text.clone())).unwrap_or_default();
        let lines: Vec<&str> = text.split('\n').collect();
        let folded = self.folds.get(rel).cloned().unwrap_or_default();
        let same = md::same_lines(&lines);
        let body = props::parse(&text).map_or(0, |(_, s)| s);
        let live = self.live_rows(ui.ctx(), rel, &lines, (body, &folded));
        let rx = &Rx {
            lines: &lines,
            same: &same,
            folded: &folded,
            ..*rx
        };
        self.live_blocks(ui, rel, rx, (&text, &live), (acts, clicks), None);
    }

    /// Note body in Live Preview: rendered blocks; the clicked block turns into raw Markdown.
    /// `text` is the note's (`rx` holds its lines), `live` its rows; in the note's scroll area
    /// (`view`: what it keeps, the plan of the frame, the column's width and style) only those
    /// in sight are drawn, and the editor (`md::rows`); else all, in turn.
    pub(crate) fn live_blocks(
        &mut self,
        ui: &mut egui::Ui,
        rel: &Path,
        rx: &Rx,
        (text, live): (&str, &md::rows::Live),
        (acts, clicks): (&mut Vec<Act>, &mut Vec<Click>),
        mut view: Option<(&mut md::rows::Rest, &mut sight::Plan, (f32, &egui::Style))>,
    ) {
        let lines = rx.lines;
        let folded = rx.folded;
        let hidden = |s: usize| folded.iter().any(|&f| s > f && s < md::fold_end(lines, f));
        let editing = live.editing;
        let mut buf = std::mem::take(&mut self.edit_buf);
        let mut changed = false;
        let size = rx.size;
        let p = rx.p;
        // (what waits for the editor is its own: another note or pane drawn first leaves it)
        let focus = editing.is_some() && std::mem::take(&mut self.edit_focus);
        let click = ui.input(|i| i.pointer.primary_clicked());
        let names = self.core.vault.link_names();
        let edit_click = self.edit_click.take_if(|_| editing.is_some());
        let mut ac = std::mem::take(&mut self.ac);
        let mut op = self.edit_op.take();
        let live_id = self.editor_id(ui.ctx(), "live", rel);
        // rendered text is not selectable here: dragging over a block opens it and selects in the editor
        ui.style_mut().interaction.selectable_labels = false;
        // (a drag is one over a block only if the button went down on that block: the drag of
        // a sidebar's edge moves the text under the place it began at, and is not one)
        let press_id = live_id.with("press");
        let in_view =
            |o: Pos2| ui.ctx().layer_id_at(o) == Some(ui.layer_id()) && ui.clip_rect().contains(o);
        let pressed_at = ui
            .input(|i| {
                i.pointer
                    .primary_pressed()
                    .then(|| i.pointer.press_origin())
                    .flatten()
            })
            .filter(|o| in_view(*o));
        if ui.input(|i| i.pointer.primary_pressed()) {
            ui.data_mut(|d| d.insert_temp(press_id, false));
        }
        let drag_from = ui
            .input(|i| {
                if i.pointer.primary_down() && i.pointer.is_decidedly_dragging() {
                    i.pointer.press_origin()
                } else {
                    None
                }
            })
            .filter(|o| {
                !focus
                    && ui.ctx().dragged_id() != Some(live_id)
                    && in_view(*o)
                    && ui.data(|d| d.get_temp(press_id)) == Some(true)
            });
        // the selection runs on into the neighbouring blocks: the editor grows over them,
        // so the selected text is always one continuous piece of Markdown
        use egui::text::{CCursor, CCursorRange};
        let chars = |n: usize| CCursorRange::two(CCursor::new(0), CCursor::new(n));
        let cursor = egui::TextEdit::load_state(ui.ctx(), live_id)
            .and_then(|s| s.cursor.char_range())
            .map(|r| r.primary.index.0);
        let drag_y = ui
            .input(|i| i.pointer.latest_pos())
            .filter(|_| ui.ctx().dragged_id() == Some(live_id))
            .map(|p| p.y);
        let (mut grow_up, mut grow_down, mut grow_all) = (false, false, false);
        if let Some(c) = cursor.filter(|_| ui.memory(|m| m.has_focus(live_id))) {
            let at = md::live::edge(&buf, c);
            ui.input(|i| {
                // the modifiers of the event itself: a menu command sends the key without holding them
                let hit = |k: Key, shift: bool, cmd: bool| i.events.iter().any(|e| matches!(e, egui::Event::Key { key, pressed: true, modifiers, .. } if *key == k && modifiers.shift == shift && modifiers.command == cmd));
                grow_up = (at.top && hit(Key::ArrowUp, true, false)) || (at.start && hit(Key::ArrowLeft, true, false));
                grow_down = (at.bottom && hit(Key::ArrowDown, true, false)) || (at.end && hit(Key::ArrowRight, true, false));
                grow_all = hit(Key::A, false, true);
            });
        }
        // (what a drag out of the editor reaches over)
        let mut grow = editing.map(|e| (e.start, e.end()));
        // Page Up / Down left the editor: the block at that position opens
        let page_to = ac.page_to.take();
        let mut page_blk = None;
        let mut editor = |ui: &mut egui::Ui,
                          buf: &mut String,
                          acts: &mut Vec<Act>,
                          s: usize,
                          ac: &mut complete::Ac| {
            let (r, ch) = complete::editor(
                ui, live_id, buf, 1, size, p, &names, ac, focus, edit_click, &mut op,
            );
            // opened by a drag: the editor takes the drag over, so it goes on selecting
            if focus && ui.input(|i| i.pointer.primary_down()) {
                ui.ctx().set_dragged_id(live_id);
            }
            if r.lost_focus() {
                acts.push(Act::StopEdit(s));
            }
            ch
        };
        // the properties above the text are drawn by properties_ui
        let (body_start, blocks) = (live.body, &live.blocks);
        // cursor keys leave the editor at its edges: the neighbouring line opens for editing
        // (as in Obsidian, where the whole note is one text the cursor walks through)
        if let (Some(ed), Some(c), false) = (
            editing,
            cursor.filter(|_| ui.memory(|m| m.has_focus(live_id))),
            ac.active,
        ) {
            use md::live::To;
            let (inf, edge) = (f32::INFINITY, md::live::edge(&buf, c));
            let nav = ui.input(|i| {
                let key = |k: Key, cmd: bool| i.events.iter().any(|e| matches!(e, egui::Event::Key { key, pressed: true, modifiers, .. } if *key == k && modifiers.command == cmd && !modifiers.shift && !modifiers.alt));
                if key(Key::ArrowUp, true) || key(Key::Home, true) {
                    Some((To::First, Pos2::new(-inf, -inf)))
                } else if key(Key::ArrowDown, true) || key(Key::End, true) {
                    Some((To::Last, Pos2::new(inf, inf)))
                } else if key(Key::ArrowUp, false) && ac.top_row {
                    Some((To::Above, Pos2::new(ac.cursor_x, inf)))
                } else if key(Key::ArrowDown, false) && ac.bottom_row {
                    Some((To::Below, Pos2::new(ac.cursor_x, -inf)))
                } else if key(Key::ArrowLeft, false) && edge.start {
                    Some((To::Above, Pos2::new(inf, inf)))
                } else if key(Key::ArrowRight, false) && edge.end {
                    Some((To::Below, Pos2::new(-inf, -inf)))
                } else {
                    None
                }
            });
            if let Some((to, at)) = nav
                && let Some(next) = ed.step(to, blocks, lines.len(), body_start, hidden)
            {
                acts.push(Act::StartEdit(rel.to_path_buf(), next.start, next.count));
                self.edit_click = Some(complete::At::Pos(at));
            }
        }
        let shown: Vec<(usize, usize)> = (blocks.iter().copied())
            .filter(|(s, _)| *s >= body_start && !hidden(*s))
            .collect();
        let starts = md::live::line_starts(lines);
        // What the blocks show of the vault: the notes they embed or preview as the vault
        // holds them, the bases they embed. Both read the vault, which is changed only
        // after the last block is drawn (`set_text`).
        let vault = &self.core.vault;
        let embed = App::embed_base_fn(
            vault,
            &self.embed_states,
            self.keys_here,
            rel,
            rx.vault,
            rx.p,
        );
        let rx = &Rx {
            texts: vault,
            base: Some(&embed),
            ..*rx
        };
        // (each row drawn: where its block drew, by the row)
        let mut drew: Vec<(usize, Rect)> = vec![];
        let whole = view.is_none();
        let mut row = |ui: &mut egui::Ui, k: usize| -> f32 {
            let top = ui.cursor().top();
            if live.edit == Some(k) {
                if let Some(ed) = editing {
                    changed |= editor(ui, &mut buf, acts, ed.start, &mut ac);
                }
                return ui.cursor().top() - top;
            }
            let (s, e) = live.spans[k];
            if live.gaps[k] {
                ui.add_space(size * md::LIVE_GAP);
            }
            let before = clicks.len();
            let right = ui.input(|i| i.pointer.secondary_clicked());
            // what is drawn where is noted while a block may open: the cursor goes to the
            // Markdown of the text that was clicked, not to what the editor has at that place
            md::record_hits(click || right || drag_from.is_some());
            // (where every block is drawn in turn, each is checked against its room in a debug
            // build; in the note's view, `md::rows` checks each row)
            let at =
                (whole && cfg!(debug_assertions)).then(|| (ui.cursor().top(), md::block_room(ui)));
            let r = ui.scope(|ui| md::render(ui, &lines[s..e], s, rx, clicks));
            // (a click answers where the block drew, also where it drew wider than the column)
            let answers = r.inner.union(r.response.rect).expand2(Vec2::new(0.0, 3.0));
            let r = r.response;
            if let Some(at) = at {
                md::measure::drawn_live(ui, at, (s, e), rx);
            }
            let hits = md::record_hits(false);
            let block = &text[md::live::span(&starts, (s, e))];
            let at = |o: Pos2| {
                md::hit_at(&hits, o, block).map_or(complete::At::Pos(o), complete::At::Char)
            };
            // an embedded base is interactive: its source opens on double-click only
            let is_base = lines[s].trim_start().starts_with("```base")
                || (lines[s].contains("![[") && lines[s].to_lowercase().contains(".base"));
            let hit = if is_base {
                ui.input(|i| {
                    i.pointer
                        .button_double_clicked(egui::PointerButton::Primary)
                })
            } else {
                click
            };
            if right && !is_base && ui.rect_contains_pointer(answers) {
                acts.push(Act::StartEdit(rel.to_path_buf(), s, e - s));
                self.edit_click = ui.input(|i| i.pointer.interact_pos()).map(at);
                complete::open_menu_next();
            }
            if hit && clicks.len() == before && ui.rect_contains_pointer(answers) {
                acts.push(Act::StartEdit(rel.to_path_buf(), s, e - s));
                self.edit_click = ui.input(|i| i.pointer.interact_pos()).map(at);
            }
            if pressed_at.is_some_and(|o| answers.contains(o)) {
                ui.data_mut(|d| d.insert_temp(press_id, true));
            }
            if let Some(o) = drag_from.filter(|o| !is_base && answers.contains(*o)) {
                acts.push(Act::StartEdit(rel.to_path_buf(), s, e - s));
                self.edit_click = Some(at(o));
            }
            drew.push((k, r.rect));
            ui.cursor().top() - top
        };
        match view.as_mut() {
            Some((rest, plan, column)) => {
                let note = md::rows::Note::Live(live);
                rest.rows(ui, plan, note, rx, *column, &mut row);
            }
            None => {
                for k in 0..live.spans.len() {
                    row(ui, k);
                }
            }
        }
        drop(embed);
        // Page Up / Down and a drag out of the editor go by where each block is, drawn or
        // not: one not drawn by its room (`sight::Plan::room`), less the gap above it and the
        // spacing below it
        if let (Some(g), Some(ed), true) =
            (&mut grow, editing, page_to.is_some() || drag_y.is_some())
        {
            use egui::emath::GuiRounding as _;
            let (gap, spacing) = (
                (size * md::LIVE_GAP).round_ui(),
                ui.spacing().item_spacing.y,
            );
            for (k, &(s, e)) in live.spans.iter().enumerate() {
                let drawn = (drew.binary_search_by_key(&k, |d| d.0).ok()).map(|i| drew[i].1);
                let room = || {
                    let r = view.as_ref()?.1.room(k);
                    let top = r.top() + if live.gaps[k] { gap } else { 0.0 };
                    Some(Rect::from_x_y_ranges(
                        r.x_range(),
                        top..=r.bottom() - spacing,
                    ))
                };
                let Some(r) = drawn.or_else(room).filter(|_| live.edit != Some(k)) else {
                    continue;
                };
                if let Some(pg) = page_to
                    && ((e <= ed.start && page_blk.is_none() && pg.y <= r.bottom())
                        || (s >= ed.end() && pg.y >= r.top()))
                {
                    page_blk = Some((s, e));
                }
                if e <= ed.start {
                    if drag_y.is_some_and(|y| y < r.bottom()) {
                        g.0 = g.0.min(s);
                    }
                } else if s >= ed.end() && drag_y.is_some_and(|y| y > r.top()) {
                    g.1 = g.1.max(e);
                }
            }
        }
        // click below the text: continue writing at the end of the note
        // (shorter when the backlinks follow the note)
        let rest_h = if self.doc_backlinks {
            60.0
        } else {
            ui.available_height().max(160.0)
        };
        let rest = ui.allocate_response(Vec2::new(ui.available_width(), rest_h), Sense::click());
        if rest.clicked() {
            match Edit::below(lines) {
                Some(last) => acts.push(Act::StartEdit(rel.to_path_buf(), last.start, last.count)),
                None => acts.push(Act::AppendLine),
            }
        }
        if let (Some((s, e)), Some(pg)) = (page_blk, page_to) {
            acts.push(Act::StartEdit(rel.to_path_buf(), s, e - s));
            self.edit_click = Some(complete::At::Pos(pg));
        }
        if changed && let Some(ed) = editing {
            // delete line / cut line took the whole editor: its lines go, the next line opens
            let typed = ed.typed(lines, &buf, ac.gone);
            self.set_text(rel, typed.text);
            self.live_edit = Some((rel.to_path_buf(), typed.edit.start, typed.edit.count));
            if let Some(next) = typed.next {
                acts.push(Act::StartEdit(rel.to_path_buf(), next.start, next.count));
                self.edit_click = Some(complete::At::Pos(Pos2::new(
                    f32::NEG_INFINITY,
                    f32::NEG_INFINITY,
                )));
            }
        }
        if let (Some((ds, de)), Some(ed), false) = (grow, editing, changed) {
            let (ks, ke) = ed.reach(&shown, grow_up, grow_down);
            let (mut ns, mut ne) = (ds.min(ks), de.max(ke));
            if grow_all {
                (ns, ne) = (body_start.min(ns), lines.len());
            }
            if let Some(md::live::Grown { edit, text, shift }) = ed.grown(lines, (ns, ne)) {
                buf = text;
                self.live_edit = Some((rel.to_path_buf(), edit.start, edit.count));
                let mut st = egui::TextEdit::load_state(ui.ctx(), live_id).unwrap_or_default();
                let range = if grow_all {
                    Some(chars(buf.chars().count()))
                } else {
                    st.cursor.char_range().map(|r| CCursorRange {
                        primary: CCursor::new(r.primary.index.0 + shift),
                        secondary: CCursor::new(r.secondary.index.0 + shift),
                        ..r
                    })
                };
                st.cursor.set_char_range(range);
                // the undo history belongs to the old, shorter text
                st.clear_undoer();
                st.store(ui.ctx(), live_id);
                ui.ctx().request_repaint();
            }
        }
        self.edit_buf = buf;
        self.ac = ac;
        self.edit_op = op;
    }

    fn settings_ui(&mut self, ctx: &egui::Context, p: &Pal, acts: &mut Vec<Act>) {
        const PAGES: [&str; 9] = [
            "Editor",
            "Appearance",
            "Files & links",
            "Templates",
            "Vault",
            "Hotkeys",
            "File recovery",
            "AI agent",
            "Git",
        ];
        let m = egui::Modal::new(Id::unique("settings")).show(ctx, |ui| {
            // (as large as its fullest page needs, the agent's, and no larger than the window)
            let room = ctx.content_rect().size();
            ui.set_width(SETTINGS_SIZE.x.min(room.x - 60.0).max(480.0));
            ui.set_height(SETTINGS_SIZE.y.min(room.y - 80.0).max(320.0));
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(170.0);
                    ui.label(RichText::new(crate::i18n::tr("Options")).size(12.0).color(p.faint));
                    for (i, n) in PAGES.iter().enumerate() {
                        if ui.add_sized([160.0, 28.0], egui::Button::selectable(self.settings_page == i, crate::i18n::tr(n))).clicked() {
                            self.settings_page = i;
                        }
                    }
                });
                ui.separator();
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(bold(RichText::new(crate::i18n::tr(PAGES[self.settings_page])).size(18.0)));
                        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                            if icon_btn(ui, "close", crate::i18n::tr("Close"), false, p) {
                                self.settings = false;
                            }
                        });
                    });
                    ui.add_space(10.0);
                    let row = |ui: &mut egui::Ui, title: &str, desc: &str, add: &mut dyn FnMut(&mut egui::Ui)| {
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.set_width(330.0);
                                ui.label(RichText::new(title).size(14.5));
                                if !desc.is_empty() {
                                    ui.label(RichText::new(desc).size(12.5).color(p.muted));
                                }
                            });
                            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                                ui.add_space(SETTINGS_GUTTER);
                                add(ui)
                            });
                        });
                        ui.add_space(6.0);
                        ui.separator();
                        ui.add_space(6.0);
                    };
                    match self.settings_page {
                        0 => {
                            let mut lang = i18n::lang();
                            row(ui, crate::i18n::tr("Language"), crate::i18n::tr("Language of the app. The menu bar changes after a restart."), &mut |ui| {
                                egui::ComboBox::from_id_salt("lang").selected_text(i18n::LANGUAGES[lang]).show_ui(ui, |ui| {
                                    for (i, l) in i18n::LANGUAGES.iter().enumerate() {
                                        ui.selectable_value(&mut lang, i, *l);
                                    }
                                });
                            });
                            if lang != i18n::lang() {
                                i18n::set_lang(lang);
                                // (what was read on a thread says what it says in the old language)
                                crate::files::forget_unless(&|_| false);
                            }
                            row(ui, crate::i18n::tr("Default view for new tabs"), "New tabs open in editing or reading view.", &mut |ui| {
                                egui::ComboBox::from_id_salt("dv").selected_text(if self.core.ws.default_reading { "Reading view" } else { "Editing view" }).show_ui(ui, |ui| {
                                    ui.selectable_value(&mut self.core.ws.default_reading, false, "Editing view");
                                    ui.selectable_value(&mut self.core.ws.default_reading, true, "Reading view");
                                });
                            });
                            row(ui, crate::i18n::tr("Smart quotes and dashes"), crate::i18n::tr("Typing \" or ' gives curly quotes; -- gives an em dash."), &mut |ui| {
                                ui.checkbox(&mut self.smart_dashes, crate::i18n::tr("Dashes"));
                                ui.checkbox(&mut self.smart_quotes, crate::i18n::tr("Quotes"));
                            });
                            row(ui, crate::i18n::tr("Text Replacement"), crate::i18n::tr("(c) → ©, (r) → ®, (tm) → ™, -> → →, <- → ←, ... → …"), &mut |ui| {
                                ui.checkbox(&mut self.text_replace, "");
                            });
                            row(ui, crate::i18n::tr("Default editing mode"), "Live Preview shows formatted text; Source mode shows plain Markdown.", &mut |ui| {
                                egui::ComboBox::from_id_salt("dm").selected_text(if self.core.ws.default_mode == Mode::Source { "Source mode" } else { "Live Preview" }).show_ui(ui, |ui| {
                                    ui.selectable_value(&mut self.core.ws.default_mode, Mode::Live, "Live Preview");
                                    ui.selectable_value(&mut self.core.ws.default_mode, Mode::Source, "Source mode");
                                });
                            });
                            row(ui, crate::i18n::tr("Readable line length"), "Limit the line length for easier reading.", &mut |ui| {
                                ui.checkbox(&mut self.readable, "");
                            });
                        }
                        1 => {
                            let dark = self.dark;
                            row(ui, crate::i18n::tr("Base color scheme"), "Choose a dark or light look.", &mut |ui| {
                                if ui.selectable_label(!dark, crate::i18n::tr("Light")).clicked() && dark {
                                    acts.push(Act::ToggleTheme);
                                }
                                if ui.selectable_label(dark, crate::i18n::tr("Dark")).clicked() && !dark {
                                    acts.push(Act::ToggleTheme);
                                }
                            });
                            row(ui, crate::i18n::tr("Font size"), "Font size of the note text.", &mut |ui| {
                                ui.add(egui::Slider::new(&mut self.font_size, 12.0..=26.0).step_by(1.0));
                            });
                            // (macOS and Windows scroll a trackpad themselves, at the speed set in the system)
                            if cfg!(target_os = "linux") {
                                row(ui, crate::i18n::tr("Trackpad scroll speed"), "How fast two fingers on a trackpad scroll (Wayland).", &mut |ui| {
                                    ui.add(egui::Slider::new(&mut self.scroll_speed, settings::SCROLL_SPEED_MIN..=settings::SCROLL_SPEED_MAX).step_by(0.1));
                                });
                            }
                            let mut theme = self.theme;
                            let mut accent = self.accent;
                            row(ui, crate::i18n::tr("Theme"), "Color theme of the whole app.", &mut |ui| {
                                egui::ComboBox::from_id_salt("theme").selected_text(md::THEMES[theme]).show_ui(ui, |ui| {
                                    for (i, t) in md::THEMES.iter().enumerate() {
                                        ui.selectable_value(&mut theme, i, *t);
                                    }
                                });
                            });
                            row(ui, crate::i18n::tr("Accent color"), "Color of links, selections and highlights.", &mut |ui| {
                                if accent.is_some() && ui.button(crate::i18n::tr("Reset")).clicked() {
                                    accent = None;
                                }
                                let mut c = accent.unwrap_or(p.accent);
                                if ui.color_edit_button_srgba(&mut c).changed() {
                                    accent = Some(c);
                                }
                            });
                            if theme != self.theme || accent != self.accent {
                                self.theme = theme;
                                self.accent = accent;
                                md::set_theme(theme, accent);
                                apply_theme(ctx, self.dark);
                            }
                        }
                        2 => {
                            row(ui, crate::i18n::tr("Folders for attachments and unique notes"), "Where files dropped or pasted into a note are copied, and where “Create new unique note” puts its notes, is set for each vault.", &mut |ui| {
                                if ui.button(crate::i18n::tr("Vault preferences…")).clicked() {
                                    acts.push(Act::VaultPrefs(None));
                                }
                            });
                            row(ui, crate::i18n::tr("Automatically update internal links"), "Renaming a file updates [[links]] to it in all notes.", &mut |ui| {
                                ui.label(RichText::new(crate::i18n::tr("always on")).color(p.muted));
                            });
                            row(ui, crate::i18n::tr("Open web links in the app"), "Links to web pages open in a web viewer tab instead of your browser.", &mut |ui| {
                                ui.checkbox(&mut self.web_links, "");
                            });
                            // how much of a file that is no note is shown, and read by the agent
                            let mut limits = self.core.stored.limits;
                            for l in notes_core::content::Limit::ALL {
                                let mut n = limits.get(l);
                                row(ui, crate::i18n::tr(l.name()), crate::i18n::tr(notes_core::content::LIMIT_HINT), &mut |ui| {
                                    ui.add(egui::DragValue::new(&mut n));
                                });
                                limits.set(l, n);
                            }
                            if limits != self.core.stored.limits {
                                self.core.stored.limits = limits;
                                notes_core::content::set_limits(limits);
                                files::forget_all();
                            }
                        }
                        3 => {
                            row(ui, crate::i18n::tr("Template folder location"), "Notes in this folder are offered by “Insert template”. Placeholders: {{title}}, {{date}}, {{time}}. The folder is set for each vault.", &mut |ui| {
                                if ui.button(crate::i18n::tr("Vault preferences…")).clicked() {
                                    acts.push(Act::VaultPrefs(None));
                                }
                            });
                        }
                        5 => self.hotkeys_ui(ui, p),
                        6 => self.recovery_ui(ui, p),
                        AGENT_PAGE => self.agent_settings_ui(ui, p),
                        GIT_PAGE => self.git_settings_ui(ui, p, acts),
                        _ => {
                            let v = self.core.vault.root.as_ref().map(|v| v.display().to_string()).unwrap_or_default();
                            row(ui, crate::i18n::tr("Current vault"), &v, &mut |ui| {
                                if ui.button(crate::i18n::tr("Open another vault…")).clicked() {
                                    acts.push(Act::OpenVault);
                                }
                            });
                        }
                    }
                });
            });
        });
        if m.should_close() {
            self.settings = false;
        }
    }
}

fn rename_field(ui: &mut egui::Ui, depth: usize, rel: &Path, buf: &str, acts: &mut Vec<Act>) {
    let mut b = buf.to_string();
    let r = ui
        .horizontal(|ui| {
            ui.add_space(18.0 * depth as f32 + 28.0);
            ui.add(egui::TextEdit::singleline(&mut b).desired_width(f32::INFINITY))
        })
        .inner;
    if r.lost_focus() {
        acts.push(Act::Rename(rel.to_path_buf(), b));
    } else {
        r.request_focus();
        acts.push(Act::RenameBuf(b));
    }
}

mod view;

/// Where the project lives (Help ▸ Homepage, Community; the documentation: `sys::DOCS_URL`).
const HOMEPAGE: &str = notes_core::sys::HOMEPAGE;

const RELEASE_NOTES: &str = "Version 0.2\n\n\
• Notes Vault in the terminal: notes-vault-tui, or notes-vault --tui, on the same vault, settings and tabs.\n\
• Notes keep the line endings of their file.\n\n\
Version 0.1\n\n\
• Notes with Live Preview, Source mode and Reading view; properties, callouts, tables, footnotes, math and diagrams.\n\
• Bases with table, cards, list, kanban and map views, filters, formulas and summaries.\n\
• Canvas, graph view, daily notes, templates, bookmarks and search.\n\
• Split panes, stacked tabs, extra windows, PDF viewer, audio player and web viewer.\n\
• File recovery, note composer, slides, saved layouts, custom hotkeys, themes, German interface.\n\
• notesvault:// links and a menu bar like the original app.";

/// Program name (settings folder) and the title people see.
const APP_ID: &str = settings::APP_ID;
const APP_TITLE: &str = "Notes Vault";

fn main() -> eframe::Result {
    // SAFETY: the first thing this program does: it has no other thread yet (`notes_git::init`).
    if let Err(why) = unsafe { notes_git::init() } {
        eprintln!("notes-vault: git could not be set up as meant ({why})");
    }
    // `--tui [VAULT_DIR]`: the app in the terminal (over SSH, say), before anything of the
    // window is made; no display is needed for it. The rest of the line is the terminal app's
    // (`notes_tui::main`, the entry of `notes-vault-tui` as well).
    let os: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    if os.iter().any(|a| a == "--tui") {
        #[cfg(target_os = "windows")]
        notes_tui::attach_console();
        let rest: Vec<std::ffi::OsString> = os.into_iter().filter(|a| a != "--tui").collect();
        match notes_tui::main(&rest, "notes-vault --tui") {
            0 => return Ok(()),
            code => std::process::exit(code.into()),
        }
    }
    let args: Vec<String> = std::env::args().collect();
    if args
        .iter()
        .any(|a| a == "--help" || a == "-h" || a == "--version" || a == "-V")
    {
        #[cfg(target_os = "windows")]
        notes_tui::attach_console();
        if args.iter().any(|a| a == "--version" || a == "-V") {
            println!("notes-vault {}", env!("CARGO_PKG_VERSION"));
        } else {
            println!(
                "{APP_TITLE}: Markdown notes in a folder (the vault).\n\nUsage: notes-vault [notesvault://…]\n       notes-vault --tui [VAULT_DIR]   the app in the terminal (as notes-vault-tui; --tui --help for more)\n       notes-vault --screenshot FILE.png [--view canvas|graph|reading|source|agent-web|…]   the sample vault as a picture\n\n  -h, --help     print this help and exit\n  -V, --version  print the version and exit"
            );
        }
        return Ok(());
    }
    let shot = args
        .iter()
        .position(|a| a == "--screenshot")
        .and_then(|i| args.get(i + 1))
        .map(PathBuf::from);
    // optional for checks: --view canvas|graph|reading|source
    let view = args
        .iter()
        .position(|a| a == "--view")
        .and_then(|i| args.get(i + 1))
        .cloned()
        .unwrap_or_default();
    for a in args.iter().filter(|a| a.starts_with("notesvault:")) {
        sys::URLS.lock().unwrap().push(a.clone());
    }
    if shot.is_none() {
        sys::install_url_handler();
    }

    let size = if shot.is_some() {
        [1500.0, 943.0]
    } else {
        [1280.0, 820.0]
    };
    // (as narrow as half of a small screen and less: 640 points on a laptop panel of 1280,
    // where the left sidebar closes; `view::narrow_window`)
    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size(size)
        .with_min_inner_size([480.0, 420.0])
        .with_title(APP_TITLE)
        .with_drag_and_drop(true);
    // Inside the macOS app bundle the Dock shows the bundle's icon, which the system styles like
    // every other app (Liquid Glass). An empty icon keeps eframe from replacing it with a picture.
    // Elsewhere (cargo run, Windows, Linux) the window gets our icon instead of eframe's logo.
    // Windows icons fill their square, so the taskbar gets the picture without the Dock margin
    // (packaging/make_icon.py), the same one build.rs embeds in the executable.
    const WINDOW_ICON: &[u8] = if cfg!(target_os = "windows") {
        include_bytes!("../packaging/AppIcon-windows.png")
    } else {
        include_bytes!("../packaging/AppIcon-512.png")
    };
    let in_bundle = cfg!(target_os = "macos")
        && std::env::current_exe()
            .is_ok_and(|p| p.to_string_lossy().contains(".app/Contents/MacOS/"));
    if in_bundle {
        viewport = viewport.with_icon(Arc::new(egui::IconData::default()));
    } else if let Ok(icon) = eframe::icon_data::from_png_bytes(WINDOW_ICON) {
        viewport = viewport.with_icon(Arc::new(icon));
    }
    #[cfg(target_os = "macos")]
    {
        // content under the title bar; the window buttons stay
        viewport = viewport
            .with_fullsize_content_view(true)
            .with_titlebar_shown(false)
            .with_title_shown(false);
    }
    let mut options = eframe::NativeOptions::default();
    let quiet = shot.is_some();
    #[cfg(target_os = "macos")]
    {
        // our own menu bar replaces winit's default one
        options.event_loop_builder = Some(Box::new(move |b| {
            use winit::platform::macos::EventLoopBuilderExtMacOS;
            b.with_default_menu(false);
            if quiet {
                b.with_activate_ignoring_other_apps(false);
            }
        }));
    }
    let _ = quiet;
    #[cfg(target_os = "windows")]
    {
        // wgpu picks Vulkan first, whose swapchain flickers under the Windows compositor on some
        // drivers (Intel graphics among them) whenever the window repaints continuously, such as
        // while the mouse moves. DirectX 12 is the native path. WGPU_BACKEND still overrides.
        use eframe::{egui_wgpu::WgpuSetup, wgpu::Backends};
        if let WgpuSetup::CreateNew(setup) = &mut options.wgpu_options.wgpu_setup {
            setup.instance_descriptor.backends =
                Backends::from_env().unwrap_or(Backends::DX12 | Backends::GL);
        }
    }
    if shot.is_some() {
        // (of the size asked for, whatever arranges the windows of this desktop)
        viewport = viewport
            .with_active(false)
            .with_resizable(false)
            .with_min_inner_size(size)
            .with_max_inner_size(size);
        #[cfg(target_os = "windows")]
        {
            viewport = viewport.with_window_level(egui::WindowLevel::AlwaysOnBottom);
        }
        options.persist_window = false;
    }
    options.viewport = viewport;

    // settings used to live under the old name "Notizen"; copied over once
    // (not in a screenshot run, which writes nothing of the user's)
    if shot.is_none() {
        notes_core::app::Core::adopt_old_name();
    }
    // the sample vault of this run alone, gone again when the run is over
    let fixture = match shot.as_ref().map(|_| demo::fixture()).transpose() {
        Ok(fixture) => fixture,
        Err(e) => {
            eprintln!("--screenshot: no folder for the sample vault ({e})");
            std::process::exit(1);
        }
    };
    // (and a data folder of its own beside it, so that nothing reads or writes the user's:
    // the agent's sessions, what is always allowed; named before anything asks for it)
    // (made anew, as the sample vault is: a folder that stands there already is not this
    // run's, and is neither used nor removed)
    let shot_data = fixture
        .as_ref()
        .map(|d| PathBuf::from(format!("{}-data", d.display())));
    if let Some(data) = &shot_data {
        let new = fs::DirBuilder::new();
        // (only your user may read it, where the system has such modes)
        #[cfg(unix)]
        let new = {
            let mut new = new;
            std::os::unix::fs::DirBuilderExt::mode(&mut new, 0o700);
            new
        };
        if let Err(e) = new.create(data) {
            eprintln!(
                "--screenshot: no data folder of its own at {} ({e})",
                data.display()
            );
            if let Some(d) = &fixture {
                let _ = fs::remove_dir_all(d);
            }
            std::process::exit(1);
        }
        settings::name_data_dir(data.clone());
    }
    let made = fixture.clone();
    let ran = eframe::run_native(
        APP_ID,
        options,
        Box::new(move |cc| {
            svg::install(&cc.egui_ctx);
            // the shared settings (`notes_core::settings`); eframe's storage keeps the window's own state
            // (with the language they name: the menu bar is built once, so it must be known first)
            // (a warning about damaged settings is shown in the window: a bundled app has no stderr)
            let (store, stored, warning) = if shot.is_none() {
                notes_core::app::Core::load_store()
            } else {
                (None, settings::Settings::default(), None)
            };
            // (of the menu's checks, these are settings)
            let flag = |k: &str| {
                shot.is_none()
                    && match k {
                        "reading" => stored.reading,
                        "smart_quotes" => stored.smart_quotes,
                        "smart_dashes" => stored.smart_dashes,
                        "text_replace" => stored.text_replace,
                        _ => false,
                    }
            };
            // sidebars and ribbon start shown; the first frame's sync corrects everything
            let checks = |id: &str| matches!(id, "left" | "ribbon") || flag(id);
            #[cfg(target_os = "macos")]
            let menu_q = menu::install(cc.egui_ctx.clone(), &checks);
            // elsewhere the menu is drawn inside the window (`menu::egui_menu`)
            #[cfg(not(target_os = "macos"))]
            let menu_q = {
                let _ = &checks;
                menu::Queue::default()
            };
            install_fonts(&cc.egui_ctx);
            (cc.egui_ctx).options_mut(|o| o.max_passes = sight::PASSES.try_into().unwrap());
            sys::set_wake(cc.egui_ctx.clone());
            if shot.is_none() {
                // again, in case the app framework replaced the handler while starting up
                sys::install_url_handler();
            }
            let mut app = App::new();
            app.menu_q = menu_q;
            app.shot = shot.clone().map(|p| (p, 0));
            app.core.vault.config.snapshots = shot.is_none();
            if shot.is_none() {
                app.core.store = store;
                app.restore_settings(stored);
                // (the agent takes its endpoint from them, and reads its key off this thread)
                notes_agent::setup(&mut app.core);
                // (the browser of the agent's web tools, where the settings say it is)
                notes_web::install(&mut app.core);
                #[cfg(any(target_os = "macos", target_os = "windows"))]
                {
                    let wake = app.core.wake;
                    app.scrape = Some(webscrape::Scrape::install(&mut app.core, wake));
                }
                if let Some(w) = warning {
                    eprintln!("{w}");
                    app.error = Some((w, None));
                }
            } else {
                app.shot_scene(
                    fixture.clone().expect("made before the window"),
                    &view,
                    &cc.egui_ctx,
                );
            }
            apply_theme(&cc.egui_ctx, app.dark);
            Ok(Box::new(app))
        }),
    );
    if let Some(d) = made {
        let _ = fs::remove_dir_all(d);
        if let Some(data) = shot_data {
            let _ = fs::remove_dir_all(data);
        }
        let _ = fs::remove_dir_all(git::shot_side());
    }
    ran
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Moved here from the tests of `bases` (now in the core): a base that does not parse is
    /// not read as a file the app can write back.
    #[test]
    fn a_malformed_base_is_not_read_as_a_file() {
        for text in [
            "views: soon\n",
            "views:\n  type: cards\n  filters: onlyMine\n",
        ] {
            assert!(!file_reads(std::path::Path::new("T.base"), text));
        }
    }
    #[test]
    fn session_roundtrip() {
        let dir = notes_core::test_hooks::TestDir::new("notizen-session-test");
        let _ = fs::create_dir_all(dir.join("sub"));
        for f in ["a.md", "sub/b.md"] {
            fs::write(dir.join(f), "x").unwrap();
        }
        let mut app = App::new();
        app.open_vault(dir.clone());
        app.open(PathBuf::from("sub/b.md"), true);
        app.core.ws.tabs[app.core.ws.active].mode = Mode::Reading;
        app.show_tab(Tab::Graph, true, true);
        app.core.ws.active = 1;
        let s = app.session();
        let mut fresh = App::new();
        fresh.open_vault(dir.to_path_buf());
        fresh.restore_session(&(s + "\nlive\tgone.md"));
        assert_eq!(fresh.core.ws.tabs.len(), 3);
        assert!(
            fresh.tab() == Tab::Note(PathBuf::from("sub/b.md")) && fresh.mode() == Mode::Reading
        );
        // tabs before the active one are gone: it is still the active one
        fresh.restore_session("2\nlive\tgone.md\nlive\ta.md\nreading\tsub/b.md\nlive\t\u{1}graph");
        assert_eq!(fresh.core.ws.tabs.len(), 3);
        assert!(
            fresh.tab() == Tab::Note(PathBuf::from("sub/b.md")) && fresh.mode() == Mode::Reading
        );
        // the active one itself is gone: the nearest one before it
        fresh.restore_session("1\nlive\ta.md\nlive\tgone.md\nreading\tsub/b.md");
        assert!(fresh.tab() == Tab::Note(PathBuf::from("a.md")));
        // an index past the end, as an older session may hold: the last tab
        fresh.restore_session("9\nlive\ta.md\nreading\tsub/b.md");
        assert!(fresh.tab() == Tab::Note(PathBuf::from("sub/b.md")));
    }

    /// Live Preview: dragging over a rendered block selects in its editor, Backspace deletes that.
    #[test]
    fn drag_selects_and_deletes() {
        let first = drag_delete("hello world\n\nsecond", egui::pos2(75.0, 12.0));
        assert!(
            first.len() < "hello world\n\nsecond".len() - 1 && first.ends_with("\n\nsecond"),
            "{first:?}"
        );
        // from the middle of one paragraph into the middle of a later one
        let text = "hello world\n\n- one\n- two\n\nlast paragraph here";
        let ys: Vec<String> = (2..12)
            .map(|k| drag_delete(text, egui::pos2(75.0, k as f32 * 12.0)))
            .collect();
        assert!(
            ys.iter().any(|t| !t.contains('\n')
                && t.starts_with("hel")
                && t.ends_with("here")
                && t.len() < 30),
            "{ys:?}"
        );
    }
    /// Shift+Up grows the editor over the block above, Select All takes the whole note.
    #[test]
    fn keys_select_across_blocks() {
        let dir = notes_core::test_hooks::TestDir::new("notizen-keysel-test");
        fs::write(dir.join("a.md"), "first\n\nsecond").unwrap();
        let mut app = App::new();
        app.open_vault(dir.clone());
        let rel = PathBuf::from("a.md");
        app.open(rel.clone(), false);
        let ctx = egui::Context::default();
        app.apply(Act::StartEdit(rel.clone(), 2, 1), &ctx);
        let key = |key, modifiers| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        };
        for frame in 0..10 {
            let mut input = egui::RawInput {
                focused: true,
                ..Default::default()
            };
            match frame {
                3 => {
                    input.events.push(key(Key::ArrowUp, Modifiers::SHIFT));
                }
                5 => assert_eq!(app.live_edit, Some((rel.clone(), 0, 3))),
                6 => {
                    input.events.push(key(Key::A, Modifiers::COMMAND));
                }
                8 => input.events.push(key(Key::Backspace, Modifiers::NONE)),
                _ => {}
            }
            crate::extras::review_tests::live_frame(&mut app, &ctx, &dir, &rel, input);
        }
        assert_eq!(app.core.vault.note(&rel).unwrap().text, "");
    }
    /// Cursor keys walk out of the editor into the lines above and below it.
    #[test]
    fn arrows_move_between_blocks() {
        let dir = notes_core::test_hooks::TestDir::new("notizen-arrows-test");
        fs::write(dir.join("a.md"), "first\n\nsecond\nline\n\nthird").unwrap();
        let mut app = App::new();
        app.open_vault(dir.clone());
        let rel = PathBuf::from("a.md");
        app.open(rel.clone(), false);
        let ctx = egui::Context::default();
        app.apply(Act::StartEdit(rel.clone(), 2, 2), &ctx);
        let key = |key, modifiers| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        };
        let at = |app: &App| app.live_edit.as_ref().map(|(_, s, c)| (*s, *c));
        for frame in 0..52 {
            let mut input = egui::RawInput {
                focused: true,
                ..Default::default()
            };
            match frame {
                // the cursor starts at the end of "second\nline": down leaves into the blank line, then "third"
                3 => input.events.push(key(Key::ArrowDown, Modifiers::NONE)),
                6 => assert_eq!(at(&app), Some((4, 1))),
                7 => input.events.push(key(Key::ArrowDown, Modifiers::NONE)),
                10 => assert_eq!(at(&app), Some((5, 1))),
                // the last line: nowhere to go
                11 => input.events.push(key(Key::ArrowDown, Modifiers::NONE)),
                14 => assert_eq!(at(&app), Some((5, 1))),
                // back up, line by line: the blank line, "line", "second", the blank line
                15 | 18 | 21 | 24 => input.events.push(key(Key::ArrowUp, Modifiers::NONE)),
                17 => assert_eq!(at(&app), Some((4, 1))),
                20 => assert_eq!(at(&app), Some((3, 1))),
                23 => assert_eq!(at(&app), Some((2, 1))),
                27 => assert_eq!(at(&app), Some((1, 1))),
                // left at the start of a line goes to the end of the one before; typing lands there
                28 => input.events.push(key(Key::ArrowLeft, Modifiers::NONE)),
                31 => assert_eq!(at(&app), Some((0, 1))),
                32 => input.events.push(egui::Event::Text("!".into())),
                // end of the note
                34 => input.events.push(key(Key::ArrowDown, Modifiers::COMMAND)),
                37 => assert_eq!(at(&app), Some((5, 1))),
                38 => input.events.push(egui::Event::Text("?".into())),
                // Page Up from the last line: the page is taller than the note, so the first line
                40 => input.events.push(key(Key::PageUp, Modifiers::NONE)),
                44 => assert_eq!(at(&app), Some((0, 1))),
                // delete that line: it is gone from the note and the next one is open
                45 => input
                    .events
                    .push(key(Key::K, Modifiers::COMMAND | Modifiers::SHIFT)),
                48 => assert_eq!(at(&app), Some((0, 1))),
                49 => input.events.push(egui::Event::Text("+".into())),
                _ => {}
            }
            crate::extras::review_tests::live_frame(&mut app, &ctx, &dir, &rel, input);
        }
        assert_eq!(
            app.core.vault.note(&rel).unwrap().text,
            "+\nsecond\nline\n\nthird?"
        );
    }
    #[cfg(test)]
    fn drag_delete(start: &str, to: egui::Pos2) -> String {
        let dir = notes_core::test_hooks::TestDir::new(&format!(
            "notizen-drag-test-{}-{}",
            start.len(),
            to.y
        ));
        fs::write(dir.join("a.md"), start).unwrap();
        let mut app = App::new();
        app.open_vault(dir.clone());
        let rel = PathBuf::from("a.md");
        app.open(rel.clone(), false);
        let ctx = egui::Context::default();
        let from = egui::pos2(30.0, 12.0);
        for frame in 0..12 {
            let mut input = egui::RawInput {
                focused: true,
                ..Default::default()
            };
            let ev = &mut input.events;
            match frame {
                2 => {
                    ev.push(egui::Event::PointerMoved(from));
                    ev.push(egui::Event::PointerButton {
                        pos: from,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: Modifiers::NONE,
                    });
                }
                3..=7 => ev.push(egui::Event::PointerMoved(to)),
                8 => ev.push(egui::Event::PointerButton {
                    pos: to,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: Modifiers::NONE,
                }),
                10 => ev.push(egui::Event::Key {
                    key: Key::Backspace,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                }),
                _ => {}
            }
            crate::extras::review_tests::live_frame(&mut app, &ctx, &dir, &rel, input);
        }
        app.core.vault.note(&rel).unwrap().text.clone()
    }

    #[test]
    fn helpers() {
        assert_eq!(thousands(2568), "2,568");
        assert_eq!(thousands(454), "454");
        assert_eq!(thousands(1234567), "1,234,567");
    }
}
