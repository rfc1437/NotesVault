//! The canvases the terminal holds (`notes_core::vault::Docs`), as the window holds its open
//! ones. It shows a canvas as an outline and edits none, but the core does: the file cards of
//! a canvas and the links in its text cards follow a file that is renamed, moved or merged
//! into another note (`Vault::recard`). Such a change is made in the document held here and saved from it like
//! any edit: tried again when the write fails, asked about when another program changed the
//! file meanwhile, and kept as a draft when the app is left before it is on disk. A frontend that holds nothing (`()`) would
//! lose it.
//!
//! Bases are not held: the terminal shows them from their file and nothing changes them here.
//!
//! The scripts open in tabs are held as well (`notes_core::script::Open`): their text as the
//! editor shows it, which the vault saves like every edit.
use notes_core::canvas::{Doc, canvas_doc};
use notes_core::paths::rekey;
use notes_core::vault::Docs;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// A canvas as held: the document, and whether it has changes not handed over yet.
struct Held {
    doc: Doc,
    dirty: bool,
}

/// The canvases held: those a tab shows, and those held without one until their cards are on
/// disk (`Docs::hold`).
#[derive(Default)]
pub struct OpenDocs {
    canvases: HashMap<PathBuf, Held>,
    /// the scripts open in tabs, as their editors show them
    pub scripts: notes_core::script::Open,
    /// counted with every change made to a document here: for the pages made of it (`App::page`)
    pub changes: u64,
}

impl Docs for OpenDocs {
    fn open(&self, rel: &Path) -> bool {
        self.canvases.contains_key(rel) || self.scripts.is_open(rel)
    }
    fn text(&self, rel: &Path) -> Option<String> {
        if let Some(text) = self.scripts.text(rel) {
            return Some(text.to_string());
        }
        // (as the window writes a canvas out: the two save the same file)
        serde_json::to_string_pretty(&self.canvases.get(rel)?.doc).ok()
    }
    fn unsaved(&self, rel: &Path) -> bool {
        self.canvases.get(rel).is_some_and(|c| c.dirty)
    }
    fn paths(&self) -> Vec<PathBuf> {
        self.canvases
            .keys()
            .chain(self.scripts.paths())
            .cloned()
            .collect()
    }
    fn hand_over(&mut self) -> Vec<PathBuf> {
        self.canvases
            .iter_mut()
            .filter_map(|(rel, c)| std::mem::take(&mut c.dirty).then(|| rel.clone()))
            .collect()
    }
    fn reload(&mut self, rel: &Path, text: &str) {
        if let Some(c) = self.canvases.get_mut(rel) {
            if let Some(doc) = canvas_doc(text) {
                c.doc = doc;
            }
            c.dirty = false;
            self.changes += 1;
        }
        if self.scripts.is_open(rel) {
            self.scripts.reload(rel, text);
            self.changes += 1;
        }
    }
    fn forget(&mut self, rel: &Path) {
        self.canvases.retain(|k, _| !k.starts_with(rel));
        self.scripts.forget(rel);
    }
    fn release(&mut self, rel: &Path) {
        self.canvases.remove(rel);
        self.scripts.release(rel);
    }
    fn clear(&mut self) {
        self.canvases.clear();
        self.scripts.clear();
    }
    fn moved(&mut self, remap: &dyn Fn(&Path) -> Option<PathBuf>) {
        rekey(&mut self.canvases, remap);
        self.scripts.moved(remap);
    }
    fn recard(&mut self, follow: &dyn Fn(&Path, &mut Doc) -> bool) -> Vec<PathBuf> {
        let mut cards = vec![];
        for (rel, c) in self.canvases.iter_mut() {
            if follow(rel, &mut c.doc) {
                c.dirty = true;
                self.changes += 1;
                cards.push(rel.clone());
            }
        }
        cards
    }
    fn hold(&mut self, rel: &Path, doc: Doc) {
        self.canvases
            .insert(rel.to_path_buf(), Held { doc, dirty: true });
        self.changes += 1;
    }
    fn show_canvas(&mut self, rel: &Path, doc: Doc) {
        self.canvases
            .insert(rel.to_path_buf(), Held { doc, dirty: false });
        self.changes += 1;
    }
    fn show_script(&mut self, rel: &Path, text: &str) {
        self.scripts.show(rel, text);
        self.changes += 1;
    }
}
