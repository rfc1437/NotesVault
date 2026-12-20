//! What the keys do: one table (`KEYS`) of where a key is pressed, the key, and the `Act` it
//! stands for. Key handling looks keys up in it (`lookup`) and the help overlay lists it
//! (`help`), so the two cannot differ; a keymap of the user's own can replace it later.
//!
//! Moving is the same everywhere it is not typed (`MOVING`): one group of keys (`Ctx::Move`,
//! vim's: `j k`, `h l`, `gg G`, `Ctrl-d Ctrl-u`, `Ctrl-f Ctrl-b`, the arrows and PgUp PgDn
//! Home End beside them) that each such place takes after its own keys, so a list added later
//! moves as the others do; a place says only what `h` and `l` mean there. `g`, `z` (in the
//! note) and `Ctrl-w` are prefixes, as in vim: the next key is looked up in `Ctx::G`,
//! `Ctx::Z`, `Ctx::Window` (`gg`, `gt`, `za`, `zz`, `Ctrl-w l`…), any other key is nothing.
//!
//! In the editor the table comes first, and holds only keys vim leaves free (or that leave
//! the editor): every other key is the editor's (edtui's vim keys), so no key of the app
//! fires while typing, and in normal mode vim's meaning wins (`q`, `x`, `n`, `:`… are vim's
//! there). Esc in normal mode, or Ctrl-e, leaves the editor; Tab and the vim window keys
//! (`Ctrl-w` and then `h`, `l`, `w`…) go to the other panels, `gt` `gT` to the other tabs.
//!
//! A line that is typed into (a picker's, a prompt's, the search's, the find's: `TYPING`)
//! takes the keys the table has not for its place, as the editor does
//! (`crate::pick::Field`): no letter is a command there. Its list moves with `Ctrl-j Ctrl-k`
//! (as fzf), `Ctrl-n Ctrl-p` and the arrows, and pages with `Ctrl-f Ctrl-b`; `Ctrl-u` stays
//! the shell's (the line up to the cursor goes), and `Ctrl-h` is Backspace (terminals that
//! send `^H` for it). In raw mode a terminal sends Enter as `\r` and Ctrl-j as `\n`, which
//! crossterm reports as Enter and as Ctrl-j, so the two are told apart.
use crate::app::{Focus, LeftView};
use crate::editor::Vim;
use crate::pick::PKind;
use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use notes_core::command::Command;

/// What the user asked for in the terminal: a move of what is shown (focus, scrolling, the
/// selection, an overlay), or a command of the core (`Cmd`).
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    /// save, then leave; while a quit is held back, try that again (`Ctx::QuitAsk`)
    Quit,
    /// a quit was held back (`Ctx::QuitAsk`): save once more, and leave also without what
    /// could not be saved
    QuitAnyway,
    Help,
    /// close the overlay or the message; from a side panel, back to the note
    Escape,
    FocusNext,
    FocusPrev,
    ToggleLeft,
    ToggleRight,
    /// show the right side panel on its outline (hide it when it shows that already)
    ToggleOutline,
    /// the file whose changes a diff tab shows is opened
    OpenChanged,
    /// the item of the trash shown in its tab (`App::trash_shown`) is shown, or restored
    /// (`DeleteHere` deletes it for good, after the question)
    ShowTrashed(String),
    TrashRestore,
    /// the message of a commit of all changes is asked for
    GitCommit,
    /// the address of the repository's remote is asked for
    GitRemote,
    /// the file selected in the git panel, which is in conflict, is marked as settled
    GitResolve,
    /// whether the merge that is going on is to be given up is asked
    GitAbort,
    /// who signs in at the remote of the repository is asked
    GitSignIn,
    /// the address of a repository to clone is asked for, then its name and where it goes
    GitClone,
    /// the right sidebar shows this view, and has the keys
    ShowRight(crate::app::RightView),
    Up,
    Down,
    HalfUp,
    HalfDown,
    PageUp,
    PageDown,
    Top,
    Bottom,
    /// what left and right are where it is pressed: in the tree close the folder, or go to the
    /// one above / open the folder, or the file; in the right panel the view before / the next
    /// one; in a base the columns; in the file recovery back / into
    Left,
    Right,
    /// scroll by a line without moving what is selected (the help, the snapshot)
    ScrollLine {
        down: bool,
    },
    /// the link selected in the note to the middle, the top, the bottom of what is shown
    Align(Align),
    /// open what is selected (follow the link, open the file, jump to the heading)
    Enter,
    /// open what is selected in a new tab
    EnterNewTab,
    NextLink,
    PrevLink,
    NextTab,
    PrevTab,
    /// draw the whole screen anew (after another program wrote over it)
    Redraw,
    /// edit the note shown: in insert mode, or in normal mode
    Edit {
        insert: bool,
    },
    /// the reading view, or the editor (`Command::ToggleReading` for the tab, as in the window)
    ToggleReading,
    /// leave the editor for the reading view; the tab stays as it is (cursor, undo, mode)
    LeaveEditor,
    /// vim's Escape: back to normal mode (for Ctrl-c, as in vim)
    VimEscape,
    /// a new line, the list, task or quote it is in continued (`edit::on_enter`)
    NewLine,
    /// the run shown asks before it renames, moves or trashes: let it (`Command::AllowScript`);
    /// or it asks the user something (`vault.ask`, `vault.pick`): answer it
    AllowScript,
    /// in a list item: indent it (or outdent it); elsewhere a tab
    Indent(bool),
    /// the completion of the editor: take the entry selected, close it
    Pick,
    Dismiss,
    /// a prefix: the next key is looked up in its place (`Ctx::Window`, `Ctx::G`, `Ctx::Z`)
    Prefix(Pre),
    /// the panel to the left (or right) of the one with the focus, where one is shown
    FocusSide {
        left: bool,
    },
    /// the panel that had the focus before (vim's `Ctrl-w p`)
    FocusLast,
    /// save the edits now (they are saved shortly after typing all the same)
    Save,
    /// stop the program for the shell (Ctrl-z): the terminal is given back until `fg`
    Suspend,
    /// the conflict asked about: take the version on disk (`reload`), or write this one over it
    Answer {
        reload: bool,
    },
    /// a command of the core
    Cmd(Command),
    /// something asked of the agent that opens a prompt or a picker, or changes its settings
    Agent(crate::agent::AgentAct),
    /// what is done with the agent's search engines
    Web(crate::web::WebAct),
    /// open a picker: the command palette, the quick switcher, the templates…
    Palette(PKind),
    /// show the left sidebar on this view (hide it when it shows that already; the search
    /// is shown and typed into)
    ShowLeft(LeftView),
    /// the file selected in the tree or the bookmarks: bookmark it, or take the mark away
    Bookmark,
    /// ask for a new name of the file or folder selected in the tree (or the bookmarks)
    Rename,
    /// ask for a new name of the file shown
    RenameCurrent,
    /// ask before moving the file or folder selected to the vault's trash
    Delete,
    DeleteCurrent,
    /// pick the folder the file or folder selected (else the file shown) is moved into
    MoveTo,
    /// a new note, a new folder in the folder selected in the tree, named at once
    NewNote,
    NewFolder,
    /// the selection of the editor (visual mode) into a new note (`Command::Extract`)
    Extract,
    /// the link that opens the file shown from anywhere, to the clipboard (OSC 52)
    CopyUri,
    /// where the documentation is read online: its address, in the status bar (as a web link
    /// of a note: a browser here may be on another machine than the user)
    Docs,
    /// ask for the folder of a vault to open
    AskFolder,
    /// bring back a saved layout (`Core::load_layout`)
    LoadLayout(String),
    /// a question asked (delete…): yes or no
    Confirm(bool),
    /// in a base: the next view (or the one before)
    View(bool),
    /// find in the note shown: the line to type it into, the next match, the one before
    Find,
    FindNext,
    FindPrev,
    /// fold or unfold the heading, list item or callout of the line looked at; fold all or
    /// unfold all (none: unfold all where something is folded, else fold all)
    Fold,
    FoldAll(Option<bool>),
    /// the text file shown: formatted (as a table), or as it is in the file
    ToggleFormatted,
    /// show all of the file shown, whatever the limits of the settings say
    LoadWhole,
    /// in the note: delete the property selected, else the file shown (asked first)
    DeleteHere,
    /// ask for the name of a property to add to the note shown; pick another type for the
    /// property selected
    AddProperty,
    PropType,
    /// the file recovery: open it (the notes that have snapshots); restore the snapshot
    /// shown (asked first); copy it (OSC 52); show it against the note as it is now
    Recovery,
    Restore,
    /// restore the snapshot shown to this file (one kept by an earlier version, asked first)
    RestoreTo(std::path::PathBuf),
    CopyText,
    Diff,
    /// ask for the name of a new vault, then where it goes
    NewVault,
    /// ask for the text of a setting (`pick::PrefText`)
    AskPref(crate::pick::PrefText),
    /// the preferences of the open vault (`pick::PKind::VaultPrefs`)
    VaultPrefs,
    /// ask for a folder of this listed vault; ask who signs in for it alone at its remote
    AskVaultFolder(std::path::PathBuf, notes_core::settings::VaultFolder),
    VaultSignIn(std::path::PathBuf),
    /// the folders of the tree: all closed, or all open where some are closed
    CollapseAll,
    /// the file shown, selected in the tree (its folders opened)
    Reveal,
    /// the mouse: a click at (column, row), the wheel at (column, row)
    Click(u16, u16),
    Wheel {
        x: u16,
        y: u16,
        down: bool,
    },
}

/// A key that waits for the next one, as vim's do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pre {
    /// `Ctrl-w`: a panel, the tab closed
    Window,
    /// `g`: the first entry, the next or previous tab
    G,
    /// `z` in the note: folds, and where the link selected is shown
    Z,
}

/// Where in the rows shown `zz`, `zt`, `zb` put the link selected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Top,
    Middle,
    Bottom,
}

/// Where a key is pressed: the panel that has the focus, the editor in its vim mode, its
/// completion, the key after a prefix, an overlay, or anywhere. `Move` is no place of its own:
/// the keys every place in `MOVING` moves with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ctx {
    Global,
    Move,
    Tree,
    Main,
    Right,
    Editor(Vim),
    Complete,
    /// after `Ctrl-w`, after `g`, after `z`
    Window,
    G,
    Z,
    Help,
    Conflict,
    /// a quit held back, as something could not be saved: over all else, a conflict too
    QuitAsk,
    /// the left sidebar on its search results, on the line typed into, on the bookmarks
    Search,
    Query,
    Bookmarks,
    /// over everything: a picker, a prompt for a text, a question
    Picker,
    Prompt,
    Confirm,
    /// the note shows a base (its tab), the file recovery, the line a find is typed into
    Base,
    Recovery,
    Find,
}

impl Ctx {
    pub fn of(f: Focus, left: LeftView) -> Ctx {
        match (f, left) {
            (Focus::Tree, LeftView::Files) => Ctx::Tree,
            (Focus::Tree, LeftView::Search) => Ctx::Search,
            (Focus::Tree, LeftView::Bookmarks) => Ctx::Bookmarks,
            (Focus::Main, _) => Ctx::Main,
            (Focus::Right, _) => Ctx::Right,
        }
    }

    /// The heading of its part of the help.
    pub fn title(self) -> &'static str {
        match self {
            Ctx::Global => "Everywhere",
            Ctx::Move => "Movement (everywhere)",
            Ctx::Tree => "File tree",
            Ctx::Main => "Note",
            Ctx::Right => "Right sidebar",
            Ctx::Editor(Vim::Normal) => "Editor, normal mode",
            Ctx::Editor(Vim::Insert) => "Editor, insert mode",
            Ctx::Editor(Vim::Visual) => "Editor, visual mode",
            Ctx::Editor(Vim::Search) => "Editor, search",
            Ctx::Complete => "Completion ([[ or /)",
            Ctx::Window => "After Ctrl-w",
            Ctx::G => "After g",
            Ctx::Z => "After z (note)",
            Ctx::Help => "Help",
            Ctx::Conflict => "File changed on disk",
            Ctx::QuitAsk => "Quit held back (something could not be saved)",
            Ctx::Search => "Search results",
            Ctx::Query => "Search line",
            Ctx::Bookmarks => "Bookmarks",
            Ctx::Picker => "Picker (command palette, quick switcher…)",
            Ctx::Prompt => "Prompt (a name, a folder)",
            Ctx::Confirm => "Question (delete)",
            Ctx::Base => "Base",
            Ctx::Recovery => "File recovery",
            Ctx::Find => "Find in note (/)",
        }
    }

    /// What the help says under the heading, before the keys.
    pub fn note(self) -> Option<&'static str> {
        match self {
            Ctx::Editor(Vim::Normal) => Some(
                "All other keys are vim's. Motions: h j k l, gj gk (screen rows: lines wrap at words), w W b B e E ge gE, 0 ^ $ g0 g$ |, gg G, f F t T ; ,, % { }, H M L. Operators d c y > < g~ gu gU with a motion or a text object (iw aw iW aW ip ap i( a( i[ i{ i< i\" i' i`, ib iB). Counts before both (3dw, d3w, 5j, 10G, 3p). Also dd cc yy >> << (> and < indent as Tab does a list item), x X s S C D Y r ~ J gJ p P, . (the last change again, with its insert), u Ctrl-r, i a A I o O, v V gv, / n N, Ctrl-d Ctrl-u Ctrl-f Ctrl-b zz zt zb. gt gT: the next, the previous tab.",
            ),
            Ctx::Editor(Vim::Insert) => Some(
                "All other keys type, Backspace and the arrows as usual. Yanks go to the system clipboard (OSC 52); the terminal pastes. One insert is one undo step and one change for ., with what Enter, Tab and the completion did in it.",
            ),
            Ctx::Editor(Vim::Visual) => Some(
                "All other keys are vim's: the motions, a text object to select (iw ap i( …), o to the other end, v V, then d x c s y > < ~ u U J r p (X D C S Y: whole lines).",
            ),
            Ctx::Move => Some(
                "In every list and view that is not typed into: the file tree, the search results, the bookmarks, the right sidebar, the note, a base, the file recovery, this help. h and l are left and right as each place has them (below). Where a line is typed into, no letter moves: Ctrl-j Ctrl-k (or Ctrl-n Ctrl-p, ↓ ↑) and Ctrl-f Ctrl-b do.",
            ),
            Ctx::Right => Some(
                "Its views: Backlinks (and unlinked mentions), Outgoing links, Tags, Outline, Git (the changed files), History (the commits of the file shown).",
            ),
            Ctx::Picker | Ctx::Query | Ctx::Find => Some(
                "All other keys type (no letter is a command here): Backspace or Ctrl-h, Delete, Ctrl-d, ← →, Home, End, Ctrl-a, Ctrl-e, Ctrl-u, Ctrl-w as in a shell.",
            ),
            Ctx::Prompt => Some(
                "All other keys type: Backspace or Ctrl-h, Delete, Ctrl-d, ← →, Home, End, Ctrl-a, Ctrl-e, Ctrl-u, Ctrl-w, Ctrl-k as in a shell.",
            ),
            Ctx::Base => Some("Read-only. The rows move as everywhere, h and l are the columns."),
            Ctx::Recovery => Some(
                "j k gg G choose a file or a snapshot; Ctrl-d Ctrl-u Ctrl-f Ctrl-b scroll the snapshot shown, Ctrl-e Ctrl-y by a line.",
            ),
            Ctx::Window | Ctx::G | Ctx::Z => Some("Any other key: nothing."),
            Ctx::QuitAsk => Some(
                "Over everything else, the file changed on disk and the editor too, while it is asked. Any other key, a click or a paste: stays, and does what it does there. A key held down quits nothing: only y gives up what could not be saved.",
            ),
            _ => None,
        }
    }
}

/// One line of the table: in `ctx`, the key `code` with `mods` is `act`; `help` says what it
/// does (keys with the same help are listed together).
pub struct Bind {
    pub ctx: Ctx,
    pub code: KeyCode,
    pub mods: KeyModifiers,
    pub act: Act,
    pub help: &'static str,
}

const NONE: KeyModifiers = KeyModifiers::NONE;
const CTRL: KeyModifiers = KeyModifiers::CONTROL;
const ALT: KeyModifiers = KeyModifiers::ALT;

const fn b(ctx: Ctx, code: KeyCode, mods: KeyModifiers, act: Act, help: &'static str) -> Bind {
    Bind {
        ctx,
        code,
        mods,
        act,
        help,
    }
}
const fn ch(ctx: Ctx, c: char, act: Act, help: &'static str) -> Bind {
    b(ctx, KeyCode::Char(c), NONE, act, help)
}

use Ctx::{
    Base as BA, Bookmarks as BM, Complete as P, Confirm as Y, Conflict as C, Find as FI,
    Global as GL, Help as H, Main as M, Move as MV, Picker as K, Prompt as A, Query as Q,
    QuitAsk as QA, Recovery as RC, Right as R, Search as S, Tree as T, Window as W,
};
use KeyCode::{
    BackTab, Delete, Down, End, Enter, Esc, F, Home, Left, PageDown, PageUp, Right, Tab, Up,
};
const EN: Ctx = Ctx::Editor(Vim::Normal);
const EI: Ctx = Ctx::Editor(Vim::Insert);
const EV: Ctx = Ctx::Editor(Vim::Visual);
const ES: Ctx = Ctx::Editor(Vim::Search);
const fn ctrl(ctx: Ctx, c: char, act: Act, help: &'static str) -> Bind {
    b(ctx, KeyCode::Char(c), CTRL, act, help)
}

/// The places that move with the keys of `Ctx::Move` (after their own); `keys` holds each to it.
pub const MOVING: &[Ctx] = &[
    Ctx::Tree,
    Ctx::Search,
    Ctx::Bookmarks,
    Ctx::Main,
    Ctx::Base,
    Ctx::Recovery,
    Ctx::Right,
    Ctx::Help,
];
/// The places where a line (or the editor) is typed into: no plain letter is a key of the app
/// there (the tests hold the table to it; a place added that is typed into goes here).
#[cfg(test)]
pub const TYPING: &[Ctx] = &[
    Ctx::Query,
    Ctx::Find,
    Ctx::Picker,
    Ctx::Prompt,
    Ctx::Complete,
    EI,
    ES,
];

/// Every key binding. Looked up in the order written: the focused panel (or the help
/// overlay) first, then the movement (`MOVING`), then `Global`. Where a place has a key in
/// two ways, vim's comes first (the help lists them in this order).
pub static KEYS: &[Bind] = &[
    ch(GL, 'q', Act::Quit, "Quit (saves first)"),
    ctrl(GL, 'c', Act::Quit, "Quit (saves first)"),
    ch(GL, '?', Act::Help, "Show the keys"),
    b(GL, F(1), NONE, Act::Help, "Show the keys"),
    ctrl(GL, 's', Act::Save, "Save now"),
    ctrl(GL, 'z', Act::Suspend, "Suspend (fg comes back)"),
    b(GL, Tab, NONE, Act::FocusNext, "Next panel"),
    b(GL, BackTab, NONE, Act::FocusPrev, "Previous panel"),
    ctrl(
        GL,
        'w',
        Act::Prefix(Pre::Window),
        "Window keys: then h, l, w, W, p, c",
    ),
    b(
        GL,
        Esc,
        NONE,
        Act::Escape,
        "Close the message, back to the note",
    ),
    ch(GL, ':', Act::Palette(PKind::Commands), "Command palette"),
    ctrl(GL, 'p', Act::Palette(PKind::Commands), "Command palette"),
    ctrl(
        GL,
        'o',
        Act::Palette(PKind::Switcher),
        "Quick switcher: open or create a note",
    ),
    ch(
        GL,
        'F',
        Act::ShowLeft(LeftView::Files),
        "Files in the left sidebar",
    ),
    // (S first: the palette names it, and in the note / finds in the note)
    ch(
        GL,
        'S',
        Act::ShowLeft(LeftView::Search),
        "Search in all files",
    ),
    ch(
        GL,
        '/',
        Act::ShowLeft(LeftView::Search),
        "Search in all files",
    ),
    ch(
        GL,
        'M',
        Act::ShowLeft(LeftView::Bookmarks),
        "Bookmarks in the left sidebar",
    ),
    ch(GL, 'B', Act::ToggleRight, "Toggle right sidebar"),
    ch(GL, 'O', Act::ToggleOutline, "Outline in the right sidebar"),
    ch(GL, ']', Act::NextTab, "Next tab"),
    b(GL, PageDown, CTRL, Act::NextTab, "Next tab"),
    ch(GL, '[', Act::PrevTab, "Previous tab"),
    b(GL, PageUp, CTRL, Act::PrevTab, "Previous tab"),
    ch(
        GL,
        'x',
        Act::Cmd(Command::CloseTab(None)),
        "Close current tab",
    ),
    // (vim's H and L, the top and bottom of the screen, mean little where nothing has a
    // cursor; Ctrl-o is the quick switcher, as in the window, and Ctrl-i is Tab)
    ch(GL, 'H', Act::Cmd(Command::Back), "Navigate back"),
    b(GL, Left, ALT, Act::Cmd(Command::Back), "Navigate back"),
    ch(GL, 'L', Act::Cmd(Command::Forward), "Navigate forward"),
    b(
        GL,
        Right,
        ALT,
        Act::Cmd(Command::Forward),
        "Navigate forward",
    ),
    ch(GL, 'R', Act::Cmd(Command::Reload), "Read the vault again"),
    ctrl(GL, 'l', Act::Redraw, "Redraw the screen"),
    ctrl(
        GL,
        'n',
        Act::Cmd(Command::NewNote(std::path::PathBuf::new())),
        "Create new note",
    ),
    ctrl(GL, 't', Act::Cmd(Command::NewTab), "New tab"),
    ch(
        GL,
        'b',
        Act::Cmd(Command::ToggleBookmark(None)),
        "Bookmark/unbookmark current file",
    ),
    b(GL, F(2), NONE, Act::RenameCurrent, "Rename file"),
    ch(GL, 'm', Act::MoveTo, "Move file to…"),
    // moving, in every place of `MOVING` (what h and l are there, each says below)
    ch(MV, 'j', Act::Down, "Down a line, an entry"),
    b(MV, Down, NONE, Act::Down, "Down a line, an entry"),
    ch(MV, 'k', Act::Up, "Up a line, an entry"),
    b(MV, Up, NONE, Act::Up, "Up a line, an entry"),
    ch(MV, 'h', Act::Left, "Left (each place below)"),
    b(MV, Left, NONE, Act::Left, "Left (each place below)"),
    ch(MV, 'l', Act::Right, "Right (each place below)"),
    b(MV, Right, NONE, Act::Right, "Right (each place below)"),
    ch(
        MV,
        'g',
        Act::Prefix(Pre::G),
        "Then g: first; t, T: next, previous tab",
    ),
    b(MV, Home, NONE, Act::Top, "First"),
    ch(MV, 'G', Act::Bottom, "Last"),
    b(MV, End, NONE, Act::Bottom, "Last"),
    ctrl(MV, 'd', Act::HalfDown, "Half a page down"),
    ctrl(MV, 'u', Act::HalfUp, "Half a page up"),
    ctrl(MV, 'f', Act::PageDown, "Page down"),
    b(MV, PageDown, NONE, Act::PageDown, "Page down"),
    ctrl(MV, 'b', Act::PageUp, "Page up"),
    b(MV, PageUp, NONE, Act::PageUp, "Page up"),
    // after g
    ch(Ctx::G, 'g', Act::Top, "First"),
    ch(Ctx::G, 't', Act::NextTab, "Next tab"),
    ch(Ctx::G, 'T', Act::PrevTab, "Previous tab"),
    // the file tree
    ch(T, 'h', Act::Left, "Close folder, go to its folder"),
    b(T, Left, NONE, Act::Left, "Close folder, go to its folder"),
    ch(
        T,
        'l',
        Act::Right,
        "Open folder; a file: open it, to the note",
    ),
    b(
        T,
        Right,
        NONE,
        Act::Right,
        "Open folder; a file: open it, to the note",
    ),
    b(T, Enter, NONE, Act::Enter, "Open file, open/close folder"),
    ch(T, 't', Act::EnterNewTab, "Open in new tab"),
    ch(T, 'a', Act::NewNote, "New note in the selected folder"),
    ch(T, 'A', Act::NewFolder, "New folder in the selected folder"),
    ch(T, 'r', Act::Rename, "Rename the selected file or folder"),
    ch(T, 'd', Act::Delete, "Delete the selected file or folder"),
    b(
        T,
        Delete,
        NONE,
        Act::Delete,
        "Delete the selected file or folder",
    ),
    ch(T, 'm', Act::MoveTo, "Move the selected file or folder to…"),
    ch(
        T,
        'b',
        Act::Bookmark,
        "Bookmark/unbookmark the selected file",
    ),
    ch(T, 'Z', Act::CollapseAll, "Collapse/expand all"),
    ch(T, 'f', Act::Reveal, "Reveal file in navigation"),
    // the search in the left sidebar: the results (h: nothing, as for a file at the top of the tree)
    ch(S, 'l', Act::Enter, "Open the note at the line found"),
    b(
        S,
        Right,
        NONE,
        Act::Enter,
        "Open the note at the line found",
    ),
    b(
        S,
        Enter,
        NONE,
        Act::Enter,
        "Open the note at the line found",
    ),
    ch(S, 't', Act::EnterNewTab, "Open it in a new tab"),
    ch(S, 'i', Act::ShowLeft(LeftView::Search), "Edit the search"),
    // the line the search is typed into
    b(Q, Enter, NONE, Act::Enter, "To the results"),
    ctrl(Q, 'j', Act::Down, "To the results"),
    ctrl(Q, 'n', Act::Down, "To the results"),
    b(Q, Down, NONE, Act::Down, "To the results"),
    b(Q, Esc, NONE, Act::Escape, "Stop typing (to the results)"),
    ctrl(Q, 'c', Act::Escape, "Stop typing (to the results)"),
    b(Q, Tab, NONE, Act::FocusNext, "Next panel"),
    b(Q, BackTab, NONE, Act::FocusPrev, "Previous panel"),
    // the bookmarks in the left sidebar
    ch(BM, 'l', Act::Enter, "Open the file"),
    b(BM, Right, NONE, Act::Enter, "Open the file"),
    b(BM, Enter, NONE, Act::Enter, "Open the file"),
    ch(BM, 't', Act::EnterNewTab, "Open the file in a new tab"),
    ch(BM, 'b', Act::Bookmark, "Remove the bookmark"),
    ch(BM, 'r', Act::Rename, "Rename the file"),
    ch(BM, 'm', Act::MoveTo, "Move the file to…"),
    // the note
    ch(
        M,
        'h',
        Act::FocusSide { left: true },
        "To the left sidebar (as Ctrl-w h)",
    ),
    b(
        M,
        Left,
        NONE,
        Act::FocusSide { left: true },
        "To the left sidebar (as Ctrl-w h)",
    ),
    ch(
        M,
        'l',
        Act::FocusSide { left: false },
        "To the right sidebar (as Ctrl-w l)",
    ),
    b(
        M,
        Right,
        NONE,
        Act::FocusSide { left: false },
        "To the right sidebar (as Ctrl-w l)",
    ),
    ch(M, ' ', Act::PageDown, "Page down"),
    ch(M, 'n', Act::NextLink, "Next link or task"),
    ch(M, 'N', Act::PrevLink, "Previous link or task"),
    b(
        M,
        Enter,
        NONE,
        Act::Enter,
        "Follow link, check task, edit property",
    ),
    ch(M, 'i', Act::Edit { insert: true }, "Edit, in insert mode"),
    ch(M, 'e', Act::Edit { insert: false }, "Edit, in normal mode"),
    ctrl(M, 'e', Act::ToggleReading, "Edit / reading view"),
    ch(M, '/', Act::Find, "Search current file"),
    ch(
        M,
        'r',
        Act::Cmd(Command::RunScript(None)),
        "Scripts: Run current script",
    ),
    ch(
        M,
        's',
        Act::Cmd(Command::StopScript(None)),
        "Scripts: Stop running script",
    ),
    ch(
        M,
        'y',
        Act::AllowScript,
        "Allow or answer what the script asks",
    ),
    ch(
        M,
        'z',
        Act::Prefix(Pre::Z),
        "Folds and scrolling: then a, M, R, z, t, b",
    ),
    ch(
        M,
        'Z',
        Act::FoldAll(None),
        "Fold all / unfold all headings and lists",
    ),
    ch(
        M,
        'v',
        Act::ToggleFormatted,
        "Text file: formatted/raw; changes: side by side",
    ),
    ch(M, 'o', Act::OpenChanged, "Changes of a file: open the file"),
    ch(
        M,
        'u',
        Act::TrashRestore,
        "Trash: restore the item shown (d deletes it for good)",
    ),
    ch(M, 'P', Act::AddProperty, "Add file property"),
    ch(
        M,
        'T',
        Act::PropType,
        "Change the type of the property selected",
    ),
    ch(
        M,
        'd',
        Act::DeleteHere,
        "Delete property selected, else the file",
    ),
    b(
        M,
        Delete,
        NONE,
        Act::DeleteHere,
        "Delete property selected, else the file",
    ),
    // after z in the note
    ch(
        Ctx::Z,
        'a',
        Act::Fold,
        "Fold/unfold heading, list item, callout",
    ),
    ch(
        Ctx::Z,
        'M',
        Act::FoldAll(Some(true)),
        "Fold all headings and lists",
    ),
    ch(
        Ctx::Z,
        'R',
        Act::FoldAll(Some(false)),
        "Unfold all headings and lists",
    ),
    ch(
        Ctx::Z,
        'z',
        Act::Align(Align::Middle),
        "The link selected to the middle",
    ),
    ch(
        Ctx::Z,
        't',
        Act::Align(Align::Top),
        "The link selected to the top",
    ),
    ch(
        Ctx::Z,
        'b',
        Act::Align(Align::Bottom),
        "The link selected to the bottom",
    ),
    // a base in its tab
    ch(BA, 'h', Act::Left, "Columns to the left"),
    b(BA, Left, NONE, Act::Left, "Columns to the left"),
    ch(BA, 'l', Act::Right, "Columns to the right"),
    b(BA, Right, NONE, Act::Right, "Columns to the right"),
    ch(BA, '>', Act::View(true), "Next view"),
    ch(BA, '<', Act::View(false), "Previous view"),
    b(BA, Enter, NONE, Act::Enter, "Open the row's note"),
    ch(
        BA,
        't',
        Act::EnterNewTab,
        "Open the row's note in a new tab",
    ),
    // the line a find in the note is typed into
    b(FI, Enter, NONE, Act::FindNext, "Next match"),
    ctrl(FI, 'j', Act::FindNext, "Next match"),
    ctrl(FI, 'n', Act::FindNext, "Next match"),
    b(FI, Down, NONE, Act::FindNext, "Next match"),
    ctrl(FI, 'k', Act::FindPrev, "Previous match"),
    ctrl(FI, 'p', Act::FindPrev, "Previous match"),
    b(FI, Up, NONE, Act::FindPrev, "Previous match"),
    ctrl(FI, 'f', Act::PageDown, "Page down"),
    b(FI, PageDown, NONE, Act::PageDown, "Page down"),
    ctrl(FI, 'b', Act::PageUp, "Page up"),
    b(FI, PageUp, NONE, Act::PageUp, "Page up"),
    b(FI, Tab, NONE, Act::FocusNext, "Next panel"),
    b(FI, BackTab, NONE, Act::FocusPrev, "Previous panel"),
    b(FI, Esc, NONE, Act::Escape, "Close the find"),
    ctrl(FI, 'c', Act::Escape, "Close the find"),
    // the file recovery, in place of the note
    ch(RC, 'l', Act::Right, "The snapshots of the file"),
    b(RC, Right, NONE, Act::Right, "The snapshots of the file"),
    b(RC, Enter, NONE, Act::Right, "The snapshots of the file"),
    ch(RC, 'h', Act::Left, "Back to the files"),
    b(RC, Left, NONE, Act::Left, "Back to the files"),
    ctrl(
        RC,
        'e',
        Act::ScrollLine { down: true },
        "Scroll the snapshot a line",
    ),
    ctrl(
        RC,
        'y',
        Act::ScrollLine { down: false },
        "Scroll the snapshot a line",
    ),
    ch(RC, 'r', Act::Restore, "Restore the snapshot (asks first)"),
    ch(RC, 'y', Act::CopyText, "Copy to clipboard"),
    ch(RC, 'D', Act::Diff, "Snapshot, or what changed since"),
    b(RC, Esc, NONE, Act::Escape, "Close the file recovery"),
    // the right sidebar
    ch(R, 'h', Act::Left, "View before"),
    b(R, Left, NONE, Act::Left, "View before"),
    ch(R, 'l', Act::Right, "Next view"),
    b(R, Right, NONE, Act::Right, "Next view"),
    b(
        R,
        Enter,
        NONE,
        Act::Enter,
        "Open the entry (a tag: search for it)",
    ),
    ch(R, 't', Act::EnterNewTab, "Open the note in a new tab"),
    ch(
        R,
        'c',
        Act::GitCommit,
        "Git: commit all changes (asks for the message)",
    ),
    ch(
        R,
        's',
        Act::Cmd(Command::GitSuggest),
        "Git: suggest a commit message (asks the agent)",
    ),
    ch(
        R,
        'r',
        Act::GitResolve,
        "Git: mark the file selected as resolved",
    ),
    ch(R, 'A', Act::GitAbort, "Git: abort the merge (asks first)"),
    ch(
        R,
        'a',
        Act::Cmd(Command::GitConflictChat),
        "Git: let the agent help with the conflicts",
    ),
    ch(
        R,
        'f',
        Act::Cmd(Command::GitFetch),
        "Git: fetch what the remote has",
    ),
    ch(
        R,
        'p',
        Act::Cmd(Command::GitPull),
        "Git: pull (fetch, and merge the upstream)",
    ),
    ch(
        R,
        'P',
        Act::Cmd(Command::GitPush),
        "Git: push the branch to the remote",
    ),
    ch(
        R,
        'X',
        Act::Cmd(Command::GitCancel),
        "Git: cancel what is being fetched or pushed",
    ),
    // the editor: only what vim leaves free; the other keys are the editor's
    b(EN, Esc, NONE, Act::LeaveEditor, "Back to the reading view"),
    ctrl(
        EN,
        'e',
        Act::ToggleReading,
        "Reading view for the tab, as in the window",
    ),
    ctrl(EN, 's', Act::Save, "Save now"),
    b(EN, Tab, NONE, Act::FocusNext, "Next panel"),
    b(EN, BackTab, NONE, Act::FocusPrev, "Previous panel"),
    ctrl(
        EN,
        'w',
        Act::Prefix(Pre::Window),
        "Window keys: then h, l, w, W, p, c",
    ),
    b(EN, PageDown, CTRL, Act::NextTab, "Next tab"),
    b(EN, PageUp, CTRL, Act::PrevTab, "Previous tab"),
    b(EN, F(1), NONE, Act::Help, "Show the keys"),
    ctrl(EN, 'c', Act::Quit, "Quit (saves first)"),
    ctrl(EN, 'z', Act::Suspend, "Suspend (fg comes back)"),
    ctrl(EN, 'l', Act::Redraw, "Redraw the screen"),
    ch(EN, ':', Act::Palette(PKind::Commands), "Command palette"),
    b(
        EI,
        Enter,
        NONE,
        Act::NewLine,
        "New line, the list or quote continued",
    ),
    b(
        EI,
        Tab,
        NONE,
        Act::Indent(true),
        "Indent the list item (else a tab)",
    ),
    b(
        EI,
        BackTab,
        NONE,
        Act::Indent(false),
        "Outdent the list item",
    ),
    ctrl(EI, 'c', Act::VimEscape, "Normal mode (as Esc)"),
    ctrl(
        EI,
        'e',
        Act::ToggleReading,
        "Reading view for the tab, as in the window",
    ),
    ctrl(EI, 's', Act::Save, "Save now"),
    b(EI, PageDown, CTRL, Act::NextTab, "Next tab"),
    b(EI, PageUp, CTRL, Act::PrevTab, "Previous tab"),
    b(EI, F(1), NONE, Act::Help, "Show the keys"),
    ctrl(EV, 'c', Act::VimEscape, "Normal mode (as Esc)"),
    ctrl(
        EV,
        'e',
        Act::ToggleReading,
        "Reading view for the tab, as in the window",
    ),
    ctrl(EV, 's', Act::Save, "Save now"),
    b(EV, F(1), NONE, Act::Help, "Show the keys"),
    ch(
        EV,
        ':',
        Act::Palette(PKind::Commands),
        "Command palette (for Extract)",
    ),
    ctrl(ES, 'c', Act::VimEscape, "Stop the search (as Esc)"),
    b(ES, F(1), NONE, Act::Help, "Show the keys"),
    // the completion, over the editor in insert mode
    ctrl(P, 'j', Act::Down, "Next entry"),
    ctrl(P, 'n', Act::Down, "Next entry"),
    b(P, Down, NONE, Act::Down, "Next entry"),
    ctrl(P, 'k', Act::Up, "Previous entry"),
    ctrl(P, 'p', Act::Up, "Previous entry"),
    b(P, Up, NONE, Act::Up, "Previous entry"),
    b(P, Enter, NONE, Act::Pick, "Take it"),
    b(P, Tab, NONE, Act::Pick, "Take it"),
    b(P, Esc, NONE, Act::Dismiss, "Close it"),
    // after Ctrl-w (anywhere but a line typed into)
    ch(
        W,
        'h',
        Act::FocusSide { left: true },
        "The panel to the left",
    ),
    b(
        W,
        Left,
        NONE,
        Act::FocusSide { left: true },
        "The panel to the left",
    ),
    ch(
        W,
        'l',
        Act::FocusSide { left: false },
        "The panel to the right",
    ),
    b(
        W,
        Right,
        NONE,
        Act::FocusSide { left: false },
        "The panel to the right",
    ),
    ch(W, 'w', Act::FocusNext, "Next panel"),
    ctrl(W, 'w', Act::FocusNext, "Next panel"),
    ch(W, 'W', Act::FocusPrev, "Previous panel"),
    ch(
        W,
        'p',
        Act::FocusLast,
        "The panel that had the focus before",
    ),
    ch(
        W,
        'c',
        Act::Cmd(Command::CloseTab(None)),
        "Close current tab",
    ),
    // a file changed on disk and here: the dialog takes no other keys
    ch(
        C,
        'r',
        Act::Answer { reload: true },
        "Reload: take the version on disk",
    ),
    ch(
        C,
        'o',
        Act::Answer { reload: false },
        "Overwrite: keep the version here",
    ),
    ctrl(C, 'c', Act::Quit, "Quit (the edit goes into a draft)"),
    // a quit held back: what could not be saved is given up only by y
    ch(
        QA,
        'y',
        Act::QuitAnyway,
        "Quit anyway: what could not be saved is lost",
    ),
    ch(
        QA,
        'q',
        Act::Quit,
        "Try again: save all, and quit if that works",
    ),
    ctrl(
        QA,
        'c',
        Act::Quit,
        "Try again: save all, and quit if that works",
    ),
    b(QA, Esc, NONE, Act::Escape, "Stay"),
    // a picker: the command palette, the quick switcher, the templates, the folders…
    ctrl(K, 'j', Act::Down, "Next entry"),
    ctrl(K, 'n', Act::Down, "Next entry"),
    b(K, Down, NONE, Act::Down, "Next entry"),
    ctrl(K, 'k', Act::Up, "Previous entry"),
    ctrl(K, 'p', Act::Up, "Previous entry"),
    b(K, Up, NONE, Act::Up, "Previous entry"),
    ctrl(K, 'f', Act::PageDown, "Page down"),
    b(K, PageDown, NONE, Act::PageDown, "Page down"),
    ctrl(K, 'b', Act::PageUp, "Page up"),
    b(K, PageUp, NONE, Act::PageUp, "Page up"),
    b(K, Enter, NONE, Act::Enter, "Take it"),
    b(
        K,
        Enter,
        ALT,
        Act::EnterNewTab,
        "Take it; a file opens in a new tab",
    ),
    ctrl(
        K,
        't',
        Act::EnterNewTab,
        "Take it; a file opens in a new tab",
    ),
    b(K, Esc, NONE, Act::Escape, "Close"),
    ctrl(K, 'c', Act::Escape, "Close"),
    // a prompt for a name or a folder
    b(A, Enter, NONE, Act::Enter, "Done"),
    // (what it says under the line, where that is longer than its box)
    b(A, PageDown, NONE, Act::PageDown, "Page down"),
    b(A, PageUp, NONE, Act::PageUp, "Page up"),
    b(A, Esc, NONE, Act::Escape, "Cancel"),
    ctrl(A, 'c', Act::Escape, "Cancel"),
    // a question: delete?
    ch(Y, 'y', Act::Confirm(true), "Yes (Delete)"),
    b(Y, Enter, NONE, Act::Confirm(true), "Yes (Delete)"),
    ch(Y, 'n', Act::Confirm(false), "No (Cancel)"),
    ch(Y, 'a', Act::GitAbort, "Abort the merge (asks first)"),
    ch(
        Y,
        's',
        Act::ShowRight(crate::app::RightView::Git),
        "Show changes (what waits on the remote)",
    ),
    b(Y, Esc, NONE, Act::Confirm(false), "No (Cancel)"),
    ctrl(Y, 'c', Act::Confirm(false), "No (Cancel)"),
    // the help overlay (it moves as everywhere)
    b(H, Esc, NONE, Act::Escape, "Close"),
    ch(H, 'q', Act::Escape, "Close"),
    ch(H, '?', Act::Escape, "Close"),
    ctrl(H, 'e', Act::ScrollLine { down: true }, "Scroll a line"),
    ctrl(H, 'y', Act::ScrollLine { down: false }, "Scroll a line"),
];

/// A key as the table holds it: a letter carries its case, not Shift (terminals differ in
/// whether they report Shift with `G` or `?`), and Shift-Tab is `BackTab` alone.
fn norm(code: KeyCode, mods: KeyModifiers) -> (KeyCode, KeyModifiers) {
    match code {
        KeyCode::Char(_) | KeyCode::BackTab => (code, mods - KeyModifiers::SHIFT),
        _ => (code, mods),
    }
}

/// What the key `k` stands for in `ctx`: its binding there, then (for a place that moves,
/// `MOVING`) the movement's, then (for a panel) the global one; for the completion the one of
/// the editor in insert mode. The editor, an overlay, a line typed into and the key after a
/// prefix take no global keys: a key not bound there is the editor's, the line's, or nothing.
/// A key let go (where the terminal tells that, Windows) is nothing.
pub fn lookup(ctx: Ctx, k: &KeyEvent) -> Option<Act> {
    if k.kind == KeyEventKind::Release {
        return None;
    }
    let key = norm(k.code, k.modifiers);
    let find = |c: Ctx| {
        KEYS.iter()
            .find(|b| b.ctx == c && norm(b.code, b.mods) == key)
            .map(|b| b.act.clone())
    };
    let own = find(ctx).or_else(|| {
        if MOVING.contains(&ctx) {
            find(Ctx::Move)
        } else {
            None
        }
    });
    match ctx {
        Ctx::Complete => own.or_else(|| find(Ctx::Editor(Vim::Insert))),
        Ctx::Global
        | Ctx::Tree
        | Ctx::Main
        | Ctx::Right
        | Ctx::Search
        | Ctx::Bookmarks
        | Ctx::Base
        | Ctx::Recovery => own.or_else(|| find(Ctx::Global)),
        Ctx::Move
        | Ctx::Help
        | Ctx::Conflict
        | Ctx::QuitAsk
        | Ctx::Window
        | Ctx::G
        | Ctx::Z
        | Ctx::Editor(_)
        | Ctx::Picker
        | Ctx::Prompt
        | Ctx::Confirm
        | Ctx::Query
        | Ctx::Find => own,
    }
}

/// The name of a key as the help shows it.
pub fn key_name(code: KeyCode, mods: KeyModifiers) -> String {
    let base = match code {
        KeyCode::Char(' ') => "Space".to_string(),
        KeyCode::Char(c) => c.to_string(),
        KeyCode::Tab => "Tab".into(),
        KeyCode::BackTab => "Shift-Tab".into(),
        KeyCode::Enter => "Enter".into(),
        KeyCode::Esc => "Esc".into(),
        KeyCode::Up => "↑".into(),
        KeyCode::Down => "↓".into(),
        KeyCode::Left => "←".into(),
        KeyCode::Right => "→".into(),
        KeyCode::Home => "Home".into(),
        KeyCode::End => "End".into(),
        KeyCode::PageUp => "PgUp".into(),
        KeyCode::PageDown => "PgDn".into(),
        KeyCode::F(n) => format!("F{n}"),
        other => format!("{other:?}"),
    };
    let mut s = String::new();
    if mods.contains(KeyModifiers::CONTROL) {
        s.push_str("Ctrl-");
    }
    if mods.contains(KeyModifiers::ALT) {
        s.push_str("Alt-");
    }
    s + &base
}

/// The key `act` is on, as the help names it: the first one the table has for it everywhere,
/// else in the note, else after a prefix there (`zM`, for the command palette); empty where it
/// is on none.
pub fn key_of(act: &Act) -> String {
    let places = [
        (Ctx::Global, ""),
        (Ctx::Main, ""),
        (Ctx::Move, ""),
        (Ctx::Z, "z"),
        (Ctx::G, "g"),
        (Ctx::Window, "Ctrl-w "),
    ];
    places
        .into_iter()
        .find_map(|(c, lead)| {
            KEYS.iter()
                .find(|b| b.ctx == c && b.act == *act)
                .map(|b| format!("{lead}{}", key_name(b.code, b.mods)))
        })
        .unwrap_or_default()
}

/// The help: for each place, in the order of the table, what the keys do and which keys do it.
pub fn help() -> Vec<(Ctx, Vec<(String, &'static str)>)> {
    let mut out: Vec<(Ctx, Vec<(String, &'static str)>)> = vec![];
    for k in KEYS {
        let name = key_name(k.code, k.mods);
        let rows = match out.iter_mut().find(|(c, _)| *c == k.ctx) {
            Some((_, rows)) => rows,
            None => {
                out.push((k.ctx, vec![]));
                &mut out.last_mut().unwrap().1
            }
        };
        match rows.iter_mut().find(|(_, h)| *h == k.help) {
            Some((keys, _)) => {
                keys.push_str(" / ");
                keys.push_str(&name);
            }
            None => rows.push((name, k.help)),
        }
    }
    out
}

/// The help as Markdown, in English (`--keys`): a heading for each place, what is said there,
/// a table of the keys.
pub fn markdown() -> String {
    let code = |k: &str| {
        k.split(" / ")
            .map(|k| format!("`{k}`"))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let mut out = String::new();
    for (ctx, rows) in help() {
        out.push_str(&format!("\n### {}\n\n", ctx.title()));
        if let Some(n) = ctx.note() {
            out.push_str(&format!("{n}\n\n"));
        }
        out.push_str("| Keys | What they do |\n| --- | --- |\n");
        for (keys, what) in rows {
            out.push_str(&format!(
                "| {} | {} |\n",
                code(&keys),
                what.replace('|', "\\|")
            ));
        }
    }
    out
}
