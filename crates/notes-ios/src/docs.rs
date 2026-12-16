//! The canvases and bases the app has open (`notes_core::vault::Docs`), held on the core's
//! thread as the window holds its own: a canvas as its board (`canvas::Board`: the document,
//! what is selected, edited and being connected), a base with what is shown of it
//! (`bases::shown::Shown`: the view, the search, the selected cells, the open cell, the
//! history of the property changes). Swift holds none of it: it asks for what is shown
//! (`crate::canvas`, `crate::base`) and says what was done.
//!
//! The vault keeps them in step through these calls: it reads one when a tab shows it, has
//! it take what its file holds after that changed, writes it out when it is saved, and lets
//! go of it once no tab shows it.
use notes_core::bases::Base;
use notes_core::bases::shown::Shown;
use notes_core::canvas::{Board, Doc, canvas_doc};
use notes_core::paths::rekey;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// How many changes of a canvas are kept to be taken back.
const STEPS: usize = 100;

/// An open canvas: its board (which it stands in for), and what its document was before
/// each of the last changes, to take them back (the window has no undo of a canvas; a
/// finger slips more easily than a pointer).
#[derive(Default)]
pub(crate) struct Canvas {
    board: Board,
    past: Vec<Doc>,
    undone: Vec<Doc>,
    /// the card whose text the last change set: what is typed on is one step with it
    typing: Option<usize>,
}

impl From<Board> for Canvas {
    fn from(board: Board) -> Self {
        Canvas {
            board,
            ..Default::default()
        }
    }
}

impl std::ops::Deref for Canvas {
    type Target = Board;
    fn deref(&self) -> &Board {
        &self.board
    }
}

impl std::ops::DerefMut for Canvas {
    fn deref_mut(&mut self) -> &mut Board {
        &mut self.board
    }
}

impl Canvas {
    /// The document was `before` and is another now: that is a step to take back, unless
    /// it goes on typing into the card `typing`. What was taken back is gone with it.
    pub fn changed(&mut self, before: Doc, typing: Option<usize>) {
        if typing.is_none() || typing != self.typing {
            self.past.push(before);
            if self.past.len() > STEPS {
                self.past.remove(0);
            }
        }
        self.typing = typing;
        self.undone.clear();
    }

    /// Whether there is a change to take back, and one to make again.
    pub fn steps(&self) -> (bool, bool) {
        (!self.past.is_empty(), !self.undone.is_empty())
    }

    /// Take the last change back, or make the one taken back last again (`redo`). Whether
    /// there was one. Nothing is edited after it, and a card that is gone is not selected.
    pub fn undo(&mut self, redo: bool) -> bool {
        let (from, to) = if redo {
            (&mut self.undone, &mut self.past)
        } else {
            (&mut self.past, &mut self.undone)
        };
        let Some(doc) = from.pop() else { return false };
        to.push(std::mem::replace(&mut self.board.doc, doc));
        self.typing = None;
        self.board.editing = None;
        self.board.linking = None;
        if !self
            .board
            .doc
            .nodes
            .iter()
            .any(|n| Some(&n.id) == self.board.sel.as_ref())
        {
            self.board.sel = None;
        }
        self.board.dirty = true;
        true
    }

    /// What is typed from now on is a step of its own (the edit ended, or another change
    /// came between).
    pub fn typed_out(&mut self) {
        self.typing = None;
    }

    /// The document is another one, not by a change made here (its file was read again, a
    /// note it has a card of was renamed): the steps were of the one before, and would
    /// bring it back.
    fn forget(&mut self) {
        self.past.clear();
        self.undone.clear();
        self.typing = None;
    }
}

/// The open canvases and bases.
#[derive(Default)]
pub(crate) struct Docs {
    pub canvases: HashMap<PathBuf, Canvas>,
    pub bases: HashMap<PathBuf, (Base, Shown)>,
}

impl Docs {
    /// Notes are gone (in the trash, or no longer there when the vault was read again): no
    /// base holds anything of them any more (`Shown::gone`).
    pub fn gone(&mut self, gone: &dyn Fn(&Path) -> bool) {
        self.bases
            .values_mut()
            .for_each(|(_, shown)| shown.gone(gone));
    }
}

impl notes_core::vault::Docs for Docs {
    fn open(&self, rel: &Path) -> bool {
        self.canvases.contains_key(rel) || self.bases.contains_key(rel)
    }
    /// As the window writes them out: the three frontends save the same file.
    fn text(&self, rel: &Path) -> Option<String> {
        if let Some(board) = self.canvases.get(rel) {
            return serde_json::to_string_pretty(&board.doc).ok();
        }
        self.bases.get(rel).map(|(base, _)| base.to_text())
    }
    fn unsaved(&self, rel: &Path) -> bool {
        self.canvases.get(rel).is_some_and(|c| c.dirty)
    }
    /// Also a cell of a base that holds typed text.
    fn busy(&self, rel: &Path) -> bool {
        self.unsaved(rel)
            || self
                .bases
                .get(rel)
                .is_some_and(|(_, shown)| shown.edit.is_some() || shown.draft.is_some())
    }
    fn paths(&self) -> Vec<PathBuf> {
        self.canvases
            .keys()
            .chain(self.bases.keys())
            .cloned()
            .collect()
    }
    fn hand_over(&mut self) -> Vec<PathBuf> {
        self.canvases
            .iter_mut()
            .filter_map(|(rel, board)| std::mem::take(&mut board.dirty).then(|| rel.clone()))
            .collect()
    }
    fn reload(&mut self, rel: &Path, text: &str) {
        if let Some(board) = self.canvases.get_mut(rel) {
            if let Some(doc) = canvas_doc(text) {
                board.doc = doc;
            }
            board.dirty = false;
            board.forget();
            // (the editor of a card held the text of the file before: it is closed, and
            // what it types after this is not taken, `canvas::apply`)
            board.editing = None;
            board.linking = None;
            if !board
                .doc
                .nodes
                .iter()
                .any(|n| Some(&n.id) == board.sel.as_ref())
            {
                board.sel = None;
            }
        }
        if let Some((base, _)) = self.bases.get_mut(rel) {
            let new = Base::parse(text);
            if new.error.is_none() {
                *base = new;
            }
        }
    }
    fn forget(&mut self, rel: &Path) {
        self.canvases.retain(|k, _| !k.starts_with(rel));
        self.bases.retain(|k, _| !k.starts_with(rel));
    }
    fn release(&mut self, rel: &Path) {
        self.canvases.remove(rel);
        self.bases.remove(rel);
    }
    fn clear(&mut self) {
        self.canvases.clear();
        self.bases.clear();
    }
    fn moved(&mut self, remap: &dyn Fn(&Path) -> Option<PathBuf>) {
        rekey(&mut self.canvases, remap);
        rekey(&mut self.bases, remap);
        // what the open bases hold of the notes (undo, an open cell, the selection) goes along
        self.bases
            .values_mut()
            .for_each(|(_, shown)| shown.moved(remap));
    }
    fn recard(&mut self, follow: &dyn Fn(&Path, &mut Doc) -> bool) -> Vec<PathBuf> {
        let mut cards = vec![];
        for (rel, board) in self.canvases.iter_mut() {
            if follow(rel, &mut board.doc) {
                board.dirty = true;
                board.forget();
                cards.push(rel.clone());
            }
        }
        cards
    }
    fn hold(&mut self, rel: &Path, doc: Doc) {
        self.canvases.insert(
            rel.to_path_buf(),
            Board {
                dirty: true,
                ..Board::new(doc)
            }
            .into(),
        );
    }
    fn show_canvas(&mut self, rel: &Path, doc: Doc) {
        self.canvases
            .insert(rel.to_path_buf(), Board::new(doc).into());
    }
    fn show_base(&mut self, rel: &Path, base: Base) {
        self.bases
            .insert(rel.to_path_buf(), (base, Shown::default()));
    }
}
