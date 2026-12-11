//! Notes Vault for iPhone and iPad, as far as it is Rust: what the Swift app calls, and the
//! only crate it calls (UniFFI writes the Swift side, `apple/Generated`). No other crate
//! knows of Swift.
//!
//! The core runs on a thread of its own (`thread`), which the app reaches through one
//! object (`app::NotesApp`): commands in (`command::Command`), what came of them told to a
//! listener (`command::Effect`), and what is shown asked for as flat data (`data`). Places
//! in a text cross in UTF-16 units (`offsets`), as the text views of UIKit count them
//! (`edit`).
//!
//! The canvases and bases that are open are held here, on the core's thread (`docs`): the
//! app asks for what is shown of them and says what was done (`canvas`, `base`). So with
//! the graph (`graph`). What is a plain function of a text is one here too, and asks
//! nothing of the core's thread: the layout of a Mermaid chart (`mermaid`), and what Live
//! Preview does with the lines of a note (`live`).
mod app;
mod base;
mod canvas;
mod command;
mod data;
mod docs;
mod edit;
mod graph;
mod live;
mod mermaid;
mod offsets;
#[cfg(test)]
mod tests;
mod thread;

pub use app::NotesApp;
pub use base::{BaseCell, BaseColumn, BaseCover, BaseDraft, BaseEditing, BaseFilterKind, BaseFilterOp, BaseFilterRow, BaseFormula, BaseGroup, BaseKey, BaseLayout, BaseLook, BaseMap, BaseOp, BaseOptions, BasePin, BaseProp, BaseRow, BaseSelection, BaseSetup, BaseSort, BaseTab, BaseValueKind, BaseView, LatLon, base_filter_ops};
pub use canvas::{CanvasView, CanvasArrow, CanvasCard, CanvasOp, Card, Frame, Linking, Point, Rgb, Side};
pub use command::{Command, Effect, Mode, Pref, PropertyKind};
pub use graph::{Graph, GraphEdge, GraphNode};
pub use live::{LiveBlock, LiveEdge, LiveEdit, LiveFollow, LiveGrown, LiveTo, LiveTyped, TextRange, find, find_replace, find_step, live_below, live_block, live_edge, live_follow, live_grow, live_step, live_typed};
pub use mermaid::{MermaidBox, MermaidChart, MermaidEdge, MermaidLayout, MermaidLine, MermaidNode, MermaidShape, Size, mermaid_chart, mermaid_layout};
pub use data::{Backlink, Block, BlockKind, Candidate, Embedded, Fold, FrontRow, Heading, MarkKind, ListMarker, Note, PaletteRow, Pool, Property, SearchHit, SearchLine, Prefs, Snapshot, SourceMark, Span, TabKind, TabRow, Tabs, TreeRow, VaultRow};
pub use edit::{EditOp, Edited, Key, LineOp, Offer};
pub use thread::Listener;

use notes_core::i18n::tr;
use std::sync::OnceLock;

uniffi::setup_scaffolding!();

/// Git is set up for the program (`notes_git::init`): the app calls this first thing, before
/// it calls anything else of this crate. What could not be set, if something could not; the
/// app works all the same. A second call sets nothing and answers as the first did.
#[uniffi::export]
pub fn start() -> Option<String> {
    static DONE: OnceLock<Option<String>> = OnceLock::new();
    // SAFETY: nothing uses libgit2 yet. This crate alone reaches it for the app, it does so
    // here before anywhere else (the app's first call), and once: the lock holds a second
    // caller back until the first is through.
    DONE.get_or_init(|| unsafe { notes_git::init() }.err()).clone()
}

/// The word the app greets with, in the language of the core.
#[uniffi::export]
pub fn welcome() -> String {
    tr("Welcome").to_owned()
}
