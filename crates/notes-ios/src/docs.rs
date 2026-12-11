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

/// The open canvases and bases.
#[derive(Default)]
pub(crate) struct Docs {
    pub canvases: HashMap<PathBuf, Board>,
    pub bases: HashMap<PathBuf, (Base, Shown)>,
}

impl Docs {
    /// Notes are gone (in the trash, or no longer there when the vault was read again): no
    /// base holds anything of them any more (`Shown::gone`).
    pub fn gone(&mut self, gone: &dyn Fn(&Path) -> bool) {
        self.bases.values_mut().for_each(|(_, shown)| shown.gone(gone));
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
        self.unsaved(rel) || self.bases.get(rel).is_some_and(|(_, shown)| shown.edit.is_some() || shown.draft.is_some())
    }
    fn paths(&self) -> Vec<PathBuf> {
        self.canvases.keys().chain(self.bases.keys()).cloned().collect()
    }
    fn hand_over(&mut self) -> Vec<PathBuf> {
        self.canvases.iter_mut().filter_map(|(rel, board)| std::mem::take(&mut board.dirty).then(|| rel.clone())).collect()
    }
    fn reload(&mut self, rel: &Path, text: &str) {
        if let Some(board) = self.canvases.get_mut(rel) {
            if let Some(doc) = canvas_doc(text) {
                board.doc = doc;
            }
            board.dirty = false;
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
        self.bases.values_mut().for_each(|(_, shown)| shown.moved(remap));
    }
    fn recard(&mut self, follow: &dyn Fn(&Path, &mut Doc) -> bool) -> Vec<PathBuf> {
        let mut cards = vec![];
        for (rel, board) in self.canvases.iter_mut() {
            if follow(rel, &mut board.doc) {
                board.dirty = true;
                cards.push(rel.clone());
            }
        }
        cards
    }
    fn hold(&mut self, rel: &Path, doc: Doc) {
        self.canvases.insert(rel.to_path_buf(), Board { dirty: true, ..Board::new(doc) });
    }
    fn show_canvas(&mut self, rel: &Path, doc: Doc) {
        self.canvases.insert(rel.to_path_buf(), Board::new(doc));
    }
    fn show_base(&mut self, rel: &Path, base: Base) {
        self.bases.insert(rel.to_path_buf(), (base, Shown::default()));
    }
}
