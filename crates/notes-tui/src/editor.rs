//! The editor of a note in the terminal: edtui's vim-style editor on the note's text. The
//! text is the core's: every change goes to it at once (`App::push`, `Command::SetText`),
//! and a text the core changed otherwise (a reload from disk, a command, a conflict answered)
//! is taken over (`App::pull`). The editor keeps only what the core has no place for: the
//! cursor, the vim mode, the undo history, the viewport. One per tab, while the tab shows
//! that note. A note whose every line ends in `\r\n` is edited without the `\r`s, which come
//! back on each line when the text goes to the core (`Ed::crlf`): one that is not edited is
//! the same text, byte for byte, and is not written.
use edtui::actions::SwitchMode;
use edtui::clipboard::ClipboardTrait;
use edtui::{EditorEventHandler, EditorMode, EditorState, Index2, Lines};
use notes_core::vault::Made;
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

/// The vim mode, as the key table knows it (`crate::keys::Ctx::Editor`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Vim {
    Normal,
    Insert,
    Visual,
    /// typing a search (`/` in normal mode)
    Search,
}

impl Vim {
    pub fn of(m: EditorMode) -> Vim {
        match m {
            EditorMode::Normal => Vim::Normal,
            EditorMode::Insert => Vim::Insert,
            EditorMode::Visual => Vim::Visual,
            EditorMode::Search => Vim::Search,
        }
    }

    /// As the status bar shows it.
    pub fn name(self) -> &'static str {
        match self {
            Vim::Normal => "NORMAL",
            Vim::Insert => "INSERT",
            Vim::Visual => "VISUAL",
            Vim::Search => "SEARCH",
        }
    }
}

/// The editor of one tab.
pub struct Ed {
    /// the note it edits
    pub rel: PathBuf,
    /// edtui's state; in a cell, as drawing it (`crate::draw`) moves its viewport
    pub state: RefCell<EditorState>,
    /// edtui's keys, with what is typed of a key sequence (`dd`, `f`…)
    pub keys: EditorEventHandler,
    /// the editor is shown (else the tab shows the reading view)
    pub on: bool,
    /// the state of the vault when the text was last the same in both (`App::pull` looks
    /// again only when that changed)
    pub made: Made,
    /// the completion closed (Escape) for what was typed; shown again once that changes
    pub dismissed: Option<String>,
    /// the entry selected in the completion
    pub pick: usize,
    /// the note's lines end in `\r\n`: the buffer holds them without the `\r`
    pub crlf: bool,
}

impl Ed {
    pub fn new(rel: PathBuf, text: &str, made: Made, clip: &Clip) -> Ed {
        let crlf = crlf(text);
        let mut st = EditorState::new(rows(text, crlf));
        st.set_clipboard(clip.clone());
        Ed { rel, state: RefCell::new(st), keys: EditorEventHandler::vim_mode(), on: false, made, dismissed: None, pick: 0, crlf }
    }

    /// The buffer holds `text` (`same`, its line ends as this editor holds them).
    pub fn holds(&self, text: &str) -> bool {
        same_rows(&self.state.borrow().lines, text, self.crlf)
    }

    /// The text of the buffer, its line ends as the note has them.
    pub fn text(&self) -> String {
        text_rows(&self.state.borrow().lines, self.crlf)
    }

    pub fn vim(&self) -> Vim {
        Vim::of(self.state.borrow().mode)
    }

    /// The cursor, as a char of the text (where the buffer leaves out the `\r`s, one for each
    /// line above it).
    pub fn ci(&self) -> usize {
        let st = self.state.borrow();
        ci_of(&st.lines, st.cursor) + if self.crlf { st.cursor.row.min(st.lines.len().saturating_sub(1)) } else { 0 }
    }

    /// Take `text` over (the core's, changed elsewhere): the cursor stays on its line and
    /// column where they still are, the mode and the viewport stay. The undo history starts
    /// anew, as in the window: its steps lead back from a text that is no more, and would put
    /// it over the change.
    pub fn reload(&mut self, text: &str, clip: &Clip) {
        let st = self.state.get_mut();
        let (cur, mode, view) = (st.cursor, st.mode, st.viewport_offset());
        self.crlf = crlf(text);
        let mut new = EditorState::new(rows(text, self.crlf));
        new.set_clipboard(clip.clone());
        new.mode = if mode == EditorMode::Visual { EditorMode::Normal } else { mode };
        new.cursor = clamp(&new.lines, cur);
        new.set_viewport_offset(view.0, view.1);
        *st = new;
    }

    /// Put `text` in the buffer with the cursor at char `ci`: an edit the app made itself
    /// (`edit::on_enter`, a completion…). The undo history stays: in insert mode the step
    /// taken when it began covers it.
    pub fn set(&mut self, text: &str, ci: usize) {
        let st = self.state.get_mut();
        // (the row and column of the char in the text as it is, the column inside the buffer's row)
        let at = pos_of(&lines_of(text), ci);
        st.lines = rows(text, self.crlf);
        st.cursor = clamp(&st.lines, at);
    }

    /// Back to normal mode, with nothing half typed of a key sequence (a `d` that waits for
    /// its motion would act on the next key after coming back).
    pub fn settle(&mut self) {
        let st = self.state.get_mut();
        if st.mode != EditorMode::Normal {
            st.execute(SwitchMode(EditorMode::Normal));
        }
        self.keys = EditorEventHandler::vim_mode();
    }
}

/// The text as edtui holds it: a row per line, split at `\n` alone (a `\r` stays in its row,
/// so the text comes back byte for byte); an empty text is one empty row.
pub fn lines_of(text: &str) -> Lines {
    Lines::new(text.split('\n').map(|l| l.chars().collect()).collect::<Vec<Vec<char>>>())
}

/// The text of the buffer.
pub fn text_of(lines: &Lines) -> String {
    lines.to_string()
}

/// Every line of `text` ends in `\r\n` (and there is a line break).
pub fn crlf(text: &str) -> bool {
    text.contains('\n') && text.match_indices('\n').all(|(i, _)| text[..i].ends_with('\r'))
}

/// The buffer of `text`: `lines_of`, and where `crlf`, without the `\r` before each `\n`.
pub fn rows(text: &str, crlf: bool) -> Lines {
    if !crlf {
        return lines_of(text);
    }
    let parts: Vec<&str> = text.split('\n').collect();
    let n = parts.len();
    Lines::new(parts.into_iter().enumerate().map(|(i, l)| if i + 1 < n { l.strip_suffix('\r').unwrap_or(l) } else { l }.chars().collect()).collect::<Vec<Vec<char>>>())
}

/// The text of a buffer made by `rows`.
pub fn text_rows(lines: &Lines, crlf: bool) -> String {
    if !crlf {
        return text_of(lines);
    }
    lines.iter_row().map(|r| r.iter().collect::<String>()).collect::<Vec<_>>().join("\r\n")
}

/// The buffer made by `rows` holds `text`: every line but the last one with its `\r`.
pub fn same_rows(lines: &Lines, text: &str, crlf: bool) -> bool {
    if !crlf {
        return same(lines, text);
    }
    let parts: Vec<&str> = text.split('\n').collect();
    let n = parts.len();
    let mut rows = lines.iter_row();
    for (i, l) in parts.into_iter().enumerate() {
        let l = if i + 1 < n {
            match l.strip_suffix('\r') {
                Some(l) => l,
                None => return false,
            }
        } else {
            l
        };
        match rows.next() {
            Some(r) if r.iter().copied().eq(l.chars()) => {}
            _ => return false,
        }
    }
    rows.next().is_none()
}

/// The buffer holds `text`. Compared row by row without making a text of the buffer: what a
/// key changed is told by this, edtui tells no changes.
pub fn same(lines: &Lines, text: &str) -> bool {
    let mut rows = lines.iter_row();
    for l in text.split('\n') {
        match rows.next() {
            Some(r) if r.iter().copied().eq(l.chars()) => {}
            _ => return false,
        }
    }
    rows.next().is_none()
}

/// The char of the text at `at` (a column past the end of its row counts as its end).
pub fn ci_of(lines: &Lines, at: Index2) -> usize {
    let mut ci = 0;
    for (i, r) in lines.iter_row().enumerate() {
        if i == at.row {
            return ci + at.col.min(r.len());
        }
        ci += r.len() + 1;
    }
    ci.saturating_sub(1)
}

/// Where char `ci` of the text is in the buffer.
pub fn pos_of(lines: &Lines, ci: usize) -> Index2 {
    let mut left = ci;
    let n = lines.len();
    for (i, r) in lines.iter_row().enumerate() {
        if left <= r.len() || i + 1 == n {
            return Index2::new(i, left.min(r.len()));
        }
        left -= r.len() + 1;
    }
    Index2::new(0, 0)
}

/// `at` moved into the buffer: the last row where it is below it, the end of its row where
/// it is past that.
pub fn clamp(lines: &Lines, at: Index2) -> Index2 {
    let row = at.row.min(lines.len().saturating_sub(1));
    Index2::new(row, at.col.min(lines.len_col(row).unwrap_or(0)))
}

/// The register yanks go to and pastes come from, one for all editors (as vim's). A yank is
/// also sent to the terminal as OSC 52, which puts it on the system clipboard of the machine
/// the terminal runs on, also over SSH (where the terminal allows it); the terminal's own
/// paste comes in as a paste (`App::paste`). Reading the system clipboard over OSC 52 is not
/// asked: few terminals answer, and it would be asked on every `p`.
#[derive(Clone, Default)]
pub struct Clip(Rc<RefCell<ClipIn>>);

#[derive(Default)]
struct ClipIn {
    text: String,
    /// what is to be written to the terminal (`take_out`)
    out: Vec<String>,
    /// a paste puts its text here without sending it back to the terminal
    quiet: bool,
}

impl Clip {
    /// The OSC 52 sequences that are to be written to the terminal.
    pub fn take_out(&self) -> Vec<String> {
        std::mem::take(&mut self.0.borrow_mut().out)
    }

    pub fn quiet(&self, on: bool) {
        self.0.borrow_mut().quiet = on;
    }
}

impl ClipboardTrait for Clip {
    fn set_text(&mut self, text: String) {
        let mut c = self.0.borrow_mut();
        if !c.quiet {
            // (a whole line is held as edtui pastes it, its line break first; it goes out as
            // vim yanks it, the line break last)
            let out = match text.strip_prefix('\n') {
                Some(line) => format!("{line}\n"),
                None => text.clone(),
            };
            let seq = format!("\x1b]52;c;{}\x07", base64(out.as_bytes()));
            c.out.push(seq);
        }
        c.text = text;
    }

    fn get_text(&mut self) -> String {
        self.0.borrow().text.clone()
    }
}

/// `b` in base64 (as OSC 52 wants it).
pub fn base64(b: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(b.len().div_ceil(3) * 4);
    for c in b.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for k in 0..4 {
            s.push(if k <= c.len() { A[(n >> (18 - 6 * k) & 63) as usize] as char } else { '=' });
        }
    }
    s
}
