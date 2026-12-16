//! The editor of a note in the terminal: edtui's vim-style editor on the note's text. The
//! text is the core's: every change goes to it at once (`App::push`, `Command::SetText`),
//! and a text the core changed otherwise (a reload from disk, a command, a conflict answered)
//! is taken over (`App::pull`). The editor keeps only what the core has no place for: the
//! cursor, the vim mode, the undo history, the viewport. One per tab, while the tab shows
//! that note. edtui is the patched copy in `vendor/edtui` (lines wrap at words; vim's
//! operators, motions, text objects and counts); the app's own edits in insert mode go
//! through it (`EditorState::host_edit`), so `u` and `.` take them with the insert session
//! they are in, and `>>`/`<<` shift a line as Tab does a list item (`edit::indent_line`). The core holds a note's text with `\n` alone and writes it with the line ends
//! of its file (`notes_core::note::Note::eol`): the buffer holds no `\r` at a line's end, and
//! a note that is only looked at here is the same text and is not written.
use edtui::actions::SwitchMode;
use edtui::clipboard::ClipboardTrait;
use edtui::{EditorEventHandler, EditorMode, EditorState, Index2, Lines};
use notes_core::edit;
use notes_core::md::{Eol, unify};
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
    /// which text of the note the buffer was last the same as (`Note::rev`): `App::pull`
    /// compares the two again only when the note holds another one, not with every edit of
    /// any note
    pub rev: u64,
    /// the completion closed (Escape) for what was typed; shown again once that changes
    pub dismissed: Option<String>,
    /// the entry selected in the completion
    pub pick: usize,
}

/// edtui's state for `text`: the clipboard shared, `>>`/`<<` as Tab on a list item.
fn state_of(text: &str, clip: &Clip) -> EditorState {
    let mut st = EditorState::new(rows(text));
    st.set_clipboard(clip.clone());
    st.set_line_shift(|line, more| {
        let mut l = line.to_string();
        edit::indent_line(&mut l, 0, more);
        l
    });
    st
}

impl Ed {
    pub fn new(rel: PathBuf, text: &str, rev: u64, clip: &Clip) -> Ed {
        Ed {
            rel,
            state: RefCell::new(state_of(text, clip)),
            keys: EditorEventHandler::vim_mode(),
            on: false,
            rev,
            dismissed: None,
            pick: 0,
        }
    }

    /// The buffer holds `text`, whatever its line ends (`same`).
    pub fn holds(&self, text: &str) -> bool {
        same(&self.state.borrow().lines, &unify(text, Eol::Lf))
    }

    /// The text of the buffer, with `\n` alone: the core writes it in the note's style.
    pub fn text(&self) -> String {
        text_of(&self.state.borrow().lines)
    }

    pub fn vim(&self) -> Vim {
        Vim::of(self.state.borrow().mode)
    }

    /// The cursor, as a char of the text (the core's has no `\r` at a line's end either).
    pub fn ci(&self) -> usize {
        let st = self.state.borrow();
        ci_of(&st.lines, st.cursor)
    }

    /// Take `text` over (the core's, changed elsewhere): the cursor stays on its line and
    /// column where they still are, the mode and the viewport stay. The undo history starts
    /// anew, as in the window: its steps lead back from a text that is no more, and would put
    /// it over the change. What was half typed of a command (an operator that waits for its
    /// motion, a count, the `g` of `gg`, an `f` that waits for its char) was typed at the
    /// text that is gone, and is dropped: the next key is a command of its own on this one
    /// (`d`, then the note is replaced, then `w` moves and deletes nothing).
    pub fn reload(&mut self, text: &str, clip: &Clip) {
        let st = self.state.get_mut();
        let (cur, mode, view) = (st.cursor, st.mode, st.viewport_offset());
        let mut new = state_of(text, clip);
        new.cursor = clamp(&new.lines, cur);
        new.set_viewport_offset(view.0, view.1);
        match mode {
            // (an insert session of its own: one undo step back to the text taken over)
            EditorMode::Insert => new.execute(SwitchMode(EditorMode::Insert)),
            EditorMode::Visual => {}
            m => new.mode = m,
        }
        *st = new;
        self.keys.key_handler.reset();
    }

    /// An edit the app makes itself (`edit::on_enter`, a completion…): `f` changes the text
    /// at the cursor (a char of it) and gives the new cursor, or none where it changed
    /// nothing. It is done as an edit of edtui's host: in insert mode part of the session's
    /// undo step, and replayed with it by `.` (`f` runs again where the cursor is then).
    pub fn edit(&mut self, f: impl Fn(&mut String, usize) -> Option<usize> + 'static) {
        self.state.get_mut().host_edit(move |st| {
            let mut text = text_of(&st.lines);
            if let Some(ci) = f(&mut text, ci_of(&st.lines, st.cursor)) {
                put(st, &text, ci);
            }
        });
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

/// `text` in the buffer with the cursor at char `ci` (the row and column of the char in the
/// text as it is, the column inside the buffer's row).
fn put(st: &mut EditorState, text: &str, ci: usize) {
    let at = pos_of(&lines_of(text), ci);
    st.lines = rows(text);
    st.cursor = clamp(&st.lines, at);
}

/// The text as edtui holds it: a row per line, split at `\n` alone (a `\r` stays in its row,
/// so the text comes back byte for byte); an empty text is one empty row.
pub fn lines_of(text: &str) -> Lines {
    Lines::new(
        text.split('\n')
            .map(|l| l.chars().collect())
            .collect::<Vec<Vec<char>>>(),
    )
}

/// The text of the buffer.
pub fn text_of(lines: &Lines) -> String {
    lines.to_string()
}

/// The buffer of a note's `text`: `lines_of` it with `\n` alone, whatever line ends it has.
pub fn rows(text: &str) -> Lines {
    lines_of(&unify(text, Eol::Lf))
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
///
/// What it holds has a kind, as a register of vim's has: a yank of the editor and a paste
/// of the terminal say "whole lines" by a line break first (edtui's way); a text copied as
/// it is (`copy`) is characters, whatever it begins with.
#[derive(Clone, Default)]
pub struct Clip(Rc<RefCell<ClipIn>>);

#[derive(Default)]
struct ClipIn {
    text: String,
    /// `text` was copied as it is (`Clip::copy`): characters, also where a line break is
    /// its first (`ClipboardTrait::charwise`); over with the next yank or paste
    literal: bool,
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

    /// A text copied as it is (a link, a snapshot): to the terminal byte for byte, also
    /// where it begins with a line break, which in a yank (`set_text`) says "whole lines"
    /// and is sent last. The register holds it too, as what it is: characters. `p` and `P`
    /// put it at the cursor, a line break at its beginning with it, and so do `.` and a
    /// count, until something else is yanked or pasted.
    pub fn copy(&self, text: String) {
        let mut c = self.0.borrow_mut();
        c.out.push(osc52(&text));
        (c.text, c.literal) = (text, true);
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
            c.out.push(osc52(&out));
        }
        (c.text, c.literal) = (text, false);
    }

    /// What `p` puts into a note: the text held with `\n` alone. The buffer holds no `\r` at
    /// a line's end (the note is written with the line ends of its file), and a snapshot
    /// copied from a file with `\r\n` would bring one into every line it ends. What went
    /// to the terminal has every byte of it.
    fn get_text(&mut self) -> String {
        unify(&self.0.borrow().text, Eol::Lf).into_owned()
    }

    fn charwise(&mut self) -> bool {
        self.0.borrow().literal
    }
}

/// The OSC 52 sequence that puts `text` on the system clipboard.
fn osc52(text: &str) -> String {
    format!("\x1b]52;c;{}\x07", base64(text.as_bytes()))
}

/// `b` in base64 (as OSC 52 wants it).
pub fn base64(b: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(b.len().div_ceil(3) * 4);
    for c in b.chunks(3) {
        let n = (c[0] as u32) << 16
            | (*c.get(1).unwrap_or(&0) as u32) << 8
            | *c.get(2).unwrap_or(&0) as u32;
        for k in 0..4 {
            s.push(if k <= c.len() {
                A[(n >> (18 - 6 * k) & 63) as usize] as char
            } else {
                '='
            });
        }
    }
    s
}
