//! What the keys do: one table (`KEYS`) of where a key is pressed, the key, and the `Act` it
//! stands for. Key handling looks keys up in it (`lookup`) and the help overlay lists it
//! (`help`), so the two cannot differ; a keymap of the user's own can replace it later.
//!
//! In the editor the table comes first, and holds only keys vim leaves free (or that leave
//! the editor): every other key is the editor's (edtui's vim keys), so no key of the app
//! fires while typing, and in normal mode vim's meaning wins (`q`, `x`, `n`, `:`… are vim's
//! there). Esc in normal mode, or Ctrl-e, leaves the editor; Tab and the vim window keys
//! (`Ctrl-w` and then `h`, `l`, `w`) go to the other panels.
//!
//! A line that is typed into (a picker's, a prompt's, the search's) takes the keys the table
//! has not for its place, as the editor does (`crate::pick::Field`): no letter is a command
//! there.
use crate::app::{Focus, LeftView};
use crate::editor::Vim;
use crate::pick::PKind;
use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use notes_core::command::Command;

/// What the user asked for in the terminal: a move of what is shown (focus, scrolling, the
/// selection, an overlay), or a command of the core (`Cmd`).
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    /// save, then leave
    Quit,
    Help,
    /// close the overlay or the message; from a side panel, back to the note
    Escape,
    FocusNext,
    FocusPrev,
    ToggleLeft,
    ToggleRight,
    /// show the right side panel on its outline (hide it when it shows that already)
    ToggleOutline,
    Up,
    Down,
    HalfUp,
    HalfDown,
    PageUp,
    PageDown,
    Top,
    Bottom,
    /// in the tree: close the folder, or go to the one above; in the right panel: the view before
    Left,
    /// in the tree: open the folder, or the file; in the right panel: the next view
    Right,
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
    Edit { insert: bool },
    /// the reading view, or the editor (`Command::ToggleReading` for the tab, as in the window)
    ToggleReading,
    /// leave the editor for the reading view; the tab stays as it is (cursor, undo, mode)
    LeaveEditor,
    /// vim's Escape: back to normal mode (for Ctrl-c, as in vim)
    VimEscape,
    /// a new line, the list, task or quote it is in continued (`edit::on_enter`)
    NewLine,
    /// in a list item: indent it (or outdent it); elsewhere a tab
    Indent(bool),
    /// the completion of the editor: take the entry selected, close it
    Pick,
    Dismiss,
    /// vim's window keys: the next key says where to go (`Ctx::Window`)
    WindowKey,
    FocusTree,
    FocusRight,
    /// save the edits now (they are saved shortly after typing all the same)
    Save,
    /// stop the program for the shell (Ctrl-z): the terminal is given back until `fg`
    Suspend,
    /// the conflict asked about: take the version on disk (`reload`), or write this one over it
    Answer { reload: bool },
    /// a command of the core
    Cmd(Command),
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

/// Where a key is pressed: the panel that has the focus, the editor in its vim mode, its
/// completion, the key after `Ctrl-w`, an overlay, or anywhere.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ctx {
    Global,
    Tree,
    Main,
    Right,
    Editor(Vim),
    Complete,
    Window,
    Help,
    Conflict,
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
            Ctx::Tree => "File tree",
            Ctx::Main => "Note",
            Ctx::Right => "Right sidebar",
            Ctx::Editor(Vim::Normal) => "Editor, normal mode",
            Ctx::Editor(Vim::Insert) => "Editor, insert mode",
            Ctx::Editor(Vim::Visual) => "Editor, visual mode",
            Ctx::Editor(Vim::Search) => "Editor, search",
            Ctx::Complete => "Completion ([[ or /)",
            Ctx::Window => "After Ctrl-w (editor)",
            Ctx::Help => "Help",
            Ctx::Conflict => "File changed on disk",
            Ctx::Search => "Search results",
            Ctx::Query => "Search line",
            Ctx::Bookmarks => "Bookmarks",
            Ctx::Picker => "Picker (command palette, quick switcher…)",
            Ctx::Prompt => "Prompt (a name, a folder)",
            Ctx::Confirm => "Question (delete)",
            Ctx::Base => "Base",
            Ctx::Recovery => "File recovery",
            Ctx::Find => "Find in note (Ctrl-f)",
        }
    }

    /// What the help says under the heading, before the keys.
    pub fn note(self) -> Option<&'static str> {
        match self {
            Ctx::Editor(Vim::Normal) => Some("All other keys are vim's: h j k l w b e 0 $ gg G { } %, i a A I o O, x dd dw D J, yy p P, u Ctrl-r, v V, / n N, f t, ."),
            Ctx::Editor(Vim::Insert) => Some("All other keys type, Backspace and the arrows as usual. Yanks go to the system clipboard (OSC 52); the terminal pastes."),
            Ctx::Right => Some("Its views: Backlinks (and unlinked mentions), Outgoing links, Tags, Outline."),
            Ctx::Picker | Ctx::Prompt | Ctx::Query | Ctx::Find => Some("All other keys type: Backspace, Delete, ← →, Home, End, Ctrl-a, Ctrl-e, Ctrl-u, Ctrl-w, Ctrl-k as in a shell."),
            Ctx::Base => Some("Read-only. j k g G PgUp PgDn Ctrl-d Ctrl-u move as in the note."),
            Ctx::Recovery => Some("j k g G move, PgUp PgDn Ctrl-d Ctrl-u scroll the snapshot."),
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
    Bind { ctx, code, mods, act, help }
}
const fn ch(ctx: Ctx, c: char, act: Act, help: &'static str) -> Bind {
    b(ctx, KeyCode::Char(c), NONE, act, help)
}

use Ctx::{Base as BA, Bookmarks as BM, Complete as P, Confirm as Y, Conflict as C, Find as FI, Global as G, Help as H, Main as M, Picker as K, Prompt as A, Query as Q, Recovery as RC, Right as R, Search as S, Tree as T, Window as W};
use KeyCode::{BackTab, Delete, Down, End, Enter, Esc, F, Home, Left, PageDown, PageUp, Right, Tab, Up};
const EN: Ctx = Ctx::Editor(Vim::Normal);
const EI: Ctx = Ctx::Editor(Vim::Insert);
const EV: Ctx = Ctx::Editor(Vim::Visual);
const ES: Ctx = Ctx::Editor(Vim::Search);

/// Every key binding. Looked up in the order written: the focused panel (or the help
/// overlay) first, then `Global`.
pub static KEYS: &[Bind] = &[
    ch(G, 'q', Act::Quit, "Quit (saves first)"),
    b(G, KeyCode::Char('c'), CTRL, Act::Quit, "Quit (saves first)"),
    ch(G, '?', Act::Help, "Show the keys"),
    b(G, F(1), NONE, Act::Help, "Show the keys"),
    b(G, KeyCode::Char('s'), CTRL, Act::Save, "Save now"),
    b(G, KeyCode::Char('z'), CTRL, Act::Suspend, "Suspend (fg comes back)"),
    b(G, Tab, NONE, Act::FocusNext, "Next panel"),
    b(G, BackTab, NONE, Act::FocusPrev, "Previous panel"),
    b(G, Esc, NONE, Act::Escape, "Close the message, back to the note"),
    ch(G, ':', Act::Palette(PKind::Commands), "Command palette"),
    b(G, KeyCode::Char('p'), CTRL, Act::Palette(PKind::Commands), "Command palette"),
    b(G, KeyCode::Char('o'), CTRL, Act::Palette(PKind::Switcher), "Quick switcher: open or create a note"),
    b(G, KeyCode::Char('b'), CTRL, Act::ToggleLeft, "Toggle left sidebar"),
    ch(G, 'F', Act::ShowLeft(LeftView::Files), "Files in the left sidebar"),
    ch(G, '/', Act::ShowLeft(LeftView::Search), "Search in all files"),
    ch(G, 'M', Act::ShowLeft(LeftView::Bookmarks), "Bookmarks in the left sidebar"),
    ch(G, 'B', Act::ToggleRight, "Toggle right sidebar"),
    ch(G, 'O', Act::ToggleOutline, "Outline in the right sidebar"),
    ch(G, ']', Act::NextTab, "Next tab"),
    b(G, PageDown, CTRL, Act::NextTab, "Next tab"),
    ch(G, '[', Act::PrevTab, "Previous tab"),
    b(G, PageUp, CTRL, Act::PrevTab, "Previous tab"),
    b(G, KeyCode::Char('w'), CTRL, Act::Cmd(Command::CloseTab(None)), "Close current tab"),
    ch(G, 'x', Act::Cmd(Command::CloseTab(None)), "Close current tab"),
    ch(G, 'H', Act::Cmd(Command::Back), "Navigate back"),
    b(G, Left, ALT, Act::Cmd(Command::Back), "Navigate back"),
    ch(G, 'L', Act::Cmd(Command::Forward), "Navigate forward"),
    b(G, Right, ALT, Act::Cmd(Command::Forward), "Navigate forward"),
    ch(G, 'R', Act::Cmd(Command::Reload), "Read the vault again"),
    b(G, KeyCode::Char('l'), CTRL, Act::Redraw, "Redraw the screen"),
    b(G, KeyCode::Char('n'), CTRL, Act::Cmd(Command::NewNote(std::path::PathBuf::new())), "Create new note"),
    b(G, KeyCode::Char('t'), CTRL, Act::Cmd(Command::NewTab), "New tab"),
    ch(G, 'b', Act::Cmd(Command::ToggleBookmark(None)), "Bookmark/unbookmark current file"),
    b(G, F(2), NONE, Act::RenameCurrent, "Rename file"),
    ch(G, 'm', Act::MoveTo, "Move file to…"),
    // the file tree
    ch(T, 'j', Act::Down, "Down"),
    b(T, Down, NONE, Act::Down, "Down"),
    ch(T, 'k', Act::Up, "Up"),
    b(T, Up, NONE, Act::Up, "Up"),
    ch(T, 'g', Act::Top, "First"),
    b(T, Home, NONE, Act::Top, "First"),
    ch(T, 'G', Act::Bottom, "Last"),
    b(T, End, NONE, Act::Bottom, "Last"),
    b(T, PageDown, NONE, Act::PageDown, "Page down"),
    b(T, PageUp, NONE, Act::PageUp, "Page up"),
    ch(T, 'h', Act::Left, "Close folder, go to its folder"),
    b(T, Left, NONE, Act::Left, "Close folder, go to its folder"),
    ch(T, 'l', Act::Right, "Open folder or file"),
    b(T, Right, NONE, Act::Right, "Open folder or file"),
    b(T, Enter, NONE, Act::Enter, "Open file, open/close folder"),
    ch(T, 't', Act::EnterNewTab, "Open in new tab"),
    ch(T, 'a', Act::NewNote, "New note in the selected folder"),
    ch(T, 'A', Act::NewFolder, "New folder in the selected folder"),
    ch(T, 'r', Act::Rename, "Rename the selected file or folder"),
    ch(T, 'd', Act::Delete, "Delete the selected file or folder"),
    b(T, Delete, NONE, Act::Delete, "Delete the selected file or folder"),
    ch(T, 'm', Act::MoveTo, "Move the selected file or folder to…"),
    ch(T, 'b', Act::Bookmark, "Bookmark/unbookmark the selected file"),
    ch(T, 'Z', Act::CollapseAll, "Collapse/expand all"),
    ch(T, 'f', Act::Reveal, "Reveal file in navigation"),
    // the search in the left sidebar: the results
    ch(S, 'j', Act::Down, "Down"),
    b(S, Down, NONE, Act::Down, "Down"),
    ch(S, 'k', Act::Up, "Up"),
    b(S, Up, NONE, Act::Up, "Up"),
    ch(S, 'g', Act::Top, "First"),
    ch(S, 'G', Act::Bottom, "Last"),
    b(S, PageDown, NONE, Act::PageDown, "Page down"),
    b(S, PageUp, NONE, Act::PageUp, "Page up"),
    b(S, Enter, NONE, Act::Enter, "Open the note at the line found"),
    ch(S, 't', Act::EnterNewTab, "Open it in a new tab"),
    ch(S, 'i', Act::ShowLeft(LeftView::Search), "Edit the search"),
    // the line the search is typed into
    b(Q, Enter, NONE, Act::Enter, "To the results"),
    b(Q, Down, NONE, Act::Down, "To the results"),
    b(Q, KeyCode::Char('n'), CTRL, Act::Down, "To the results"),
    b(Q, Esc, NONE, Act::Escape, "Stop typing (to the results)"),
    b(Q, Tab, NONE, Act::FocusNext, "Next panel"),
    b(Q, BackTab, NONE, Act::FocusPrev, "Previous panel"),
    b(Q, KeyCode::Char('c'), CTRL, Act::Escape, "Stop typing (to the results)"),
    // the bookmarks in the left sidebar
    ch(BM, 'j', Act::Down, "Down"),
    b(BM, Down, NONE, Act::Down, "Down"),
    ch(BM, 'k', Act::Up, "Up"),
    b(BM, Up, NONE, Act::Up, "Up"),
    ch(BM, 'g', Act::Top, "First"),
    ch(BM, 'G', Act::Bottom, "Last"),
    b(BM, Enter, NONE, Act::Enter, "Open the file"),
    ch(BM, 't', Act::EnterNewTab, "Open the file in a new tab"),
    ch(BM, 'b', Act::Bookmark, "Remove the bookmark"),
    ch(BM, 'r', Act::Rename, "Rename the file"),
    ch(BM, 'm', Act::MoveTo, "Move the file to…"),
    // the note
    ch(M, 'j', Act::Down, "Scroll down"),
    b(M, Down, NONE, Act::Down, "Scroll down"),
    ch(M, 'k', Act::Up, "Scroll up"),
    b(M, Up, NONE, Act::Up, "Scroll up"),
    b(M, KeyCode::Char('d'), CTRL, Act::HalfDown, "Half a page down"),
    b(M, KeyCode::Char('u'), CTRL, Act::HalfUp, "Half a page up"),
    b(M, PageDown, NONE, Act::PageDown, "Page down"),
    ch(M, ' ', Act::PageDown, "Page down"),
    b(M, PageUp, NONE, Act::PageUp, "Page up"),
    ch(M, 'g', Act::Top, "Top"),
    b(M, Home, NONE, Act::Top, "Top"),
    ch(M, 'G', Act::Bottom, "Bottom"),
    b(M, End, NONE, Act::Bottom, "Bottom"),
    ch(M, 'n', Act::NextLink, "Next link or task"),
    ch(M, 'N', Act::PrevLink, "Previous link or task"),
    b(M, Enter, NONE, Act::Enter, "Follow link, check task, edit property"),
    ch(M, 'i', Act::Edit { insert: true }, "Edit, in insert mode"),
    ch(M, 'e', Act::Edit { insert: false }, "Edit, in normal mode"),
    b(M, KeyCode::Char('e'), CTRL, Act::ToggleReading, "Edit / reading view"),
    b(M, KeyCode::Char('f'), CTRL, Act::Find, "Search current file"),
    ch(M, 'z', Act::Fold, "Fold/unfold heading, list item, callout"),
    ch(M, 'Z', Act::FoldAll(None), "Fold all / unfold all headings and lists"),
    ch(M, 'P', Act::AddProperty, "Add file property"),
    ch(M, 'T', Act::PropType, "Change the type of the property selected"),
    ch(M, 'd', Act::DeleteHere, "Delete property selected, else the file"),
    b(M, Delete, NONE, Act::DeleteHere, "Delete property selected, else the file"),
    // a base in its tab
    ch(BA, 'h', Act::Left, "Columns to the left"),
    b(BA, Left, NONE, Act::Left, "Columns to the left"),
    ch(BA, 'l', Act::Right, "Columns to the right"),
    b(BA, Right, NONE, Act::Right, "Columns to the right"),
    ch(BA, '>', Act::View(true), "Next view"),
    ch(BA, '<', Act::View(false), "Previous view"),
    b(BA, Enter, NONE, Act::Enter, "Open the row's note"),
    ch(BA, 't', Act::EnterNewTab, "Open the row's note in a new tab"),
    // the line a find in the note is typed into
    b(FI, Enter, NONE, Act::FindNext, "Next match"),
    b(FI, Down, NONE, Act::FindNext, "Next match"),
    b(FI, KeyCode::Char('n'), CTRL, Act::FindNext, "Next match"),
    b(FI, Up, NONE, Act::FindPrev, "Previous match"),
    b(FI, KeyCode::Char('p'), CTRL, Act::FindPrev, "Previous match"),
    b(FI, Tab, NONE, Act::FocusNext, "Next panel"),
    b(FI, BackTab, NONE, Act::FocusPrev, "Previous panel"),
    b(FI, Esc, NONE, Act::Escape, "Close the find"),
    b(FI, KeyCode::Char('c'), CTRL, Act::Escape, "Close the find"),
    b(FI, KeyCode::Char('f'), CTRL, Act::Escape, "Close the find"),
    // the file recovery, in place of the note
    ch(RC, 'l', Act::Right, "The snapshots of the file"),
    b(RC, Right, NONE, Act::Right, "The snapshots of the file"),
    b(RC, Enter, NONE, Act::Right, "The snapshots of the file"),
    ch(RC, 'h', Act::Left, "Back to the files"),
    b(RC, Left, NONE, Act::Left, "Back to the files"),
    ch(RC, 'r', Act::Restore, "Restore the snapshot (asks first)"),
    ch(RC, 'y', Act::CopyText, "Copy to clipboard"),
    ch(RC, 'D', Act::Diff, "Snapshot, or what changed since"),
    b(RC, Esc, NONE, Act::Escape, "Close the file recovery"),
    // the right sidebar
    ch(R, 'j', Act::Down, "Down"),
    b(R, Down, NONE, Act::Down, "Down"),
    ch(R, 'k', Act::Up, "Up"),
    b(R, Up, NONE, Act::Up, "Up"),
    ch(R, 'g', Act::Top, "First"),
    ch(R, 'G', Act::Bottom, "Last"),
    ch(R, 'h', Act::Left, "View before"),
    b(R, Left, NONE, Act::Left, "View before"),
    ch(R, 'l', Act::Right, "Next view"),
    b(R, Right, NONE, Act::Right, "Next view"),
    b(R, Enter, NONE, Act::Enter, "Open the entry (a tag: search for it)"),
    ch(R, 't', Act::EnterNewTab, "Open the note in a new tab"),
    // the editor: only what vim leaves free; the other keys are the editor's
    b(EN, Esc, NONE, Act::LeaveEditor, "Back to the reading view"),
    b(EN, KeyCode::Char('e'), CTRL, Act::ToggleReading, "Reading view for the tab, as in the window"),
    b(EN, KeyCode::Char('s'), CTRL, Act::Save, "Save now"),
    b(EN, Tab, NONE, Act::FocusNext, "Next panel"),
    b(EN, BackTab, NONE, Act::FocusPrev, "Previous panel"),
    b(EN, KeyCode::Char('w'), CTRL, Act::WindowKey, "Window keys: then h, l, w, W, c"),
    b(EN, PageDown, CTRL, Act::NextTab, "Next tab"),
    b(EN, PageUp, CTRL, Act::PrevTab, "Previous tab"),
    b(EN, F(1), NONE, Act::Help, "Show the keys"),
    b(EN, KeyCode::Char('c'), CTRL, Act::Quit, "Quit (saves first)"),
    b(EN, KeyCode::Char('z'), CTRL, Act::Suspend, "Suspend (fg comes back)"),
    b(EN, KeyCode::Char('l'), CTRL, Act::Redraw, "Redraw the screen"),
    ch(EN, ':', Act::Palette(PKind::Commands), "Command palette"),
    b(EI, Enter, NONE, Act::NewLine, "New line, the list or quote continued"),
    b(EI, Tab, NONE, Act::Indent(true), "Indent the list item (else a tab)"),
    b(EI, BackTab, NONE, Act::Indent(false), "Outdent the list item"),
    b(EI, KeyCode::Char('c'), CTRL, Act::VimEscape, "Normal mode (as Esc)"),
    b(EI, KeyCode::Char('e'), CTRL, Act::ToggleReading, "Reading view for the tab, as in the window"),
    b(EI, KeyCode::Char('s'), CTRL, Act::Save, "Save now"),
    b(EI, PageDown, CTRL, Act::NextTab, "Next tab"),
    b(EI, PageUp, CTRL, Act::PrevTab, "Previous tab"),
    b(EI, F(1), NONE, Act::Help, "Show the keys"),
    b(EV, KeyCode::Char('c'), CTRL, Act::VimEscape, "Normal mode (as Esc)"),
    b(EV, KeyCode::Char('e'), CTRL, Act::ToggleReading, "Reading view for the tab, as in the window"),
    b(EV, KeyCode::Char('s'), CTRL, Act::Save, "Save now"),
    b(EV, F(1), NONE, Act::Help, "Show the keys"),
    ch(EV, ':', Act::Palette(PKind::Commands), "Command palette (for Extract)"),
    b(ES, KeyCode::Char('c'), CTRL, Act::VimEscape, "Stop the search (as Esc)"),
    b(ES, F(1), NONE, Act::Help, "Show the keys"),
    // the completion, over the editor in insert mode
    b(P, Down, NONE, Act::Down, "Next entry"),
    b(P, KeyCode::Char('n'), CTRL, Act::Down, "Next entry"),
    b(P, Up, NONE, Act::Up, "Previous entry"),
    b(P, KeyCode::Char('p'), CTRL, Act::Up, "Previous entry"),
    b(P, Enter, NONE, Act::Pick, "Take it"),
    b(P, Tab, NONE, Act::Pick, "Take it"),
    b(P, Esc, NONE, Act::Dismiss, "Close it"),
    // after Ctrl-w in the editor (any other key: nothing)
    ch(W, 'h', Act::FocusTree, "File tree"),
    b(W, Left, NONE, Act::FocusTree, "File tree"),
    ch(W, 'l', Act::FocusRight, "Right sidebar"),
    b(W, Right, NONE, Act::FocusRight, "Right sidebar"),
    ch(W, 'w', Act::FocusNext, "Next panel"),
    b(W, KeyCode::Char('w'), CTRL, Act::FocusNext, "Next panel"),
    ch(W, 'W', Act::FocusPrev, "Previous panel"),
    ch(W, 'c', Act::Cmd(Command::CloseTab(None)), "Close current tab"),
    // a file changed on disk and here: the dialog takes no other keys
    ch(C, 'r', Act::Answer { reload: true }, "Reload: take the version on disk"),
    ch(C, 'o', Act::Answer { reload: false }, "Overwrite: keep the version here"),
    b(C, KeyCode::Char('c'), CTRL, Act::Quit, "Quit (the edit goes into a draft)"),
    // a picker: the command palette, the quick switcher, the templates, the folders…
    b(K, Down, NONE, Act::Down, "Next entry"),
    b(K, KeyCode::Char('n'), CTRL, Act::Down, "Next entry"),
    b(K, Up, NONE, Act::Up, "Previous entry"),
    b(K, KeyCode::Char('p'), CTRL, Act::Up, "Previous entry"),
    b(K, PageDown, NONE, Act::PageDown, "Page down"),
    b(K, PageUp, NONE, Act::PageUp, "Page up"),
    b(K, Enter, NONE, Act::Enter, "Take it"),
    b(K, Enter, ALT, Act::EnterNewTab, "Take it; a file opens in a new tab"),
    b(K, KeyCode::Char('t'), CTRL, Act::EnterNewTab, "Take it; a file opens in a new tab"),
    b(K, Esc, NONE, Act::Escape, "Close"),
    b(K, KeyCode::Char('c'), CTRL, Act::Escape, "Close"),
    // a prompt for a name or a folder
    b(A, Enter, NONE, Act::Enter, "Done"),
    b(A, Esc, NONE, Act::Escape, "Cancel"),
    b(A, KeyCode::Char('c'), CTRL, Act::Escape, "Cancel"),
    // a question: delete?
    ch(Y, 'y', Act::Confirm(true), "Yes (Delete)"),
    b(Y, Enter, NONE, Act::Confirm(true), "Yes (Delete)"),
    ch(Y, 'n', Act::Confirm(false), "No (Cancel)"),
    b(Y, Esc, NONE, Act::Confirm(false), "No (Cancel)"),
    b(Y, KeyCode::Char('c'), CTRL, Act::Confirm(false), "No (Cancel)"),
    // the help overlay
    b(H, Esc, NONE, Act::Escape, "Close"),
    ch(H, 'q', Act::Escape, "Close"),
    ch(H, '?', Act::Escape, "Close"),
    ch(H, 'j', Act::Down, "Scroll"),
    b(H, Down, NONE, Act::Down, "Scroll"),
    ch(H, 'k', Act::Up, "Scroll"),
    b(H, Up, NONE, Act::Up, "Scroll"),
    b(H, PageDown, NONE, Act::PageDown, "Scroll"),
    b(H, PageUp, NONE, Act::PageUp, "Scroll"),
];

/// A key as the table holds it: a letter carries its case, not Shift (terminals differ in
/// whether they report Shift with `G` or `?`), and Shift-Tab is `BackTab` alone.
fn norm(code: KeyCode, mods: KeyModifiers) -> (KeyCode, KeyModifiers) {
    match code {
        KeyCode::Char(_) | KeyCode::BackTab => (code, mods - KeyModifiers::SHIFT),
        _ => (code, mods),
    }
}

/// What the key `k` stands for in `ctx`: its binding there, else (for a panel) the global
/// one, (for the completion) the one of the editor in insert mode. The editor, an overlay
/// and the key after `Ctrl-w` take no global keys: a key not bound there is the editor's,
/// or nothing. A key let go (where the terminal tells that, Windows) is nothing.
pub fn lookup(ctx: Ctx, k: &KeyEvent) -> Option<Act> {
    if k.kind == KeyEventKind::Release {
        return None;
    }
    let key = norm(k.code, k.modifiers);
    let find = |c: Ctx| KEYS.iter().find(|b| b.ctx == c && norm(b.code, b.mods) == key).map(|b| b.act.clone());
    match ctx {
        Ctx::Help | Ctx::Conflict | Ctx::Window | Ctx::Editor(_) | Ctx::Picker | Ctx::Prompt | Ctx::Confirm | Ctx::Query | Ctx::Find => find(ctx),
        Ctx::Complete => find(ctx).or_else(|| find(Ctx::Editor(Vim::Insert))),
        Ctx::Global | Ctx::Tree | Ctx::Main | Ctx::Right | Ctx::Search | Ctx::Bookmarks => find(ctx).or_else(|| find(Ctx::Global)),
        // a base and the file recovery move as the note does (no other key of the note's)
        Ctx::Base | Ctx::Recovery => find(ctx).or_else(|| find(Ctx::Main).filter(|a| matches!(a, Act::Down | Act::Up | Act::HalfDown | Act::HalfUp | Act::PageDown | Act::PageUp | Act::Top | Act::Bottom))).or_else(|| find(Ctx::Global)),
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
/// else in the note (for the command palette); empty where it is on none.
pub fn key_of(act: &Act) -> String {
    [Ctx::Global, Ctx::Main].into_iter().find_map(|c| KEYS.iter().find(|b| b.ctx == c && b.act == *act)).map_or(String::new(), |b| key_name(b.code, b.mods))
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

/// The help as Markdown, in English (`--keys`, and the key reference of TUIGAP.md, which a
/// test holds to it): a heading for each place, what is said there, a table of the keys.
pub fn markdown() -> String {
    let code = |k: &str| k.split(" / ").map(|k| format!("`{k}`")).collect::<Vec<_>>().join(", ");
    let mut out = String::new();
    for (ctx, rows) in help() {
        out.push_str(&format!("\n### {}\n\n", ctx.title()));
        if let Some(n) = ctx.note() {
            out.push_str(&format!("{n}\n\n"));
        }
        out.push_str("| Keys | What they do |\n| --- | --- |\n");
        for (keys, what) in rows {
            out.push_str(&format!("| {} | {} |\n", code(&keys), what.replace('|', "\\|")));
        }
    }
    out
}
