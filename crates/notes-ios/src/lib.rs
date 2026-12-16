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
//!
//! The files that are no notes are told by their kind, read as text the core formats, and
//! handed out as pixels where the system has no reader for a picture (`content`).
//!
//! Git is installed on the core's thread as the window and the terminal install it
//! (`notes_git::install`), and tells of itself through the same listener (`git`).
mod app;
mod base;
mod canvas;
mod command;
mod content;
mod data;
mod docs;
mod edit;
mod git;
mod graph;
mod live;
mod mermaid;
mod offsets;
#[cfg(test)]
mod tests;
mod thread;

pub use app::NotesApp;
pub use base::{
    BaseCell, BaseColumn, BaseCover, BaseDraft, BaseEditing, BaseFilterKind, BaseFilterOp,
    BaseFilterRow, BaseFormula, BaseGroup, BaseKey, BaseLayout, BaseLook, BaseMap, BaseOp,
    BaseOptions, BasePin, BaseProp, BaseRow, BaseSelection, BaseSetup, BaseSort, BaseTab,
    BaseValueKind, BaseView, LatLon, base_filter_ops,
};
pub use canvas::{
    CanvasArrow, CanvasCard, CanvasOp, CanvasView, Card, Frame, Linking, Point, Rgb, Side,
    canvas_colors, canvas_min_size,
};
pub use command::{Command, Effect, Mode, Pref, PropertyKind, PropertyType, property_kinds};
pub use content::{
    FileKind, Picture, TextDoc, TextFile, TextMark, TextTable, TextToken, TextViews, file_kind,
};
pub use data::{
    Ask, Backlink, Block, BlockKind, Candidate, CanvasAct, Embedded, Fold, FrontRow, Heading,
    LinkTo, ListMarker, MarkKind, Note, NoteEmbed, Outgoing, PaletteAct, PaletteRow, Pool, Prefs,
    Property, SearchHit, SearchLine, Snapshot, SourceMark, Span, TabKind, TabRow, Tabs, TagCount,
    TreeRow, VaultRow,
};
pub use edit::{EditAct, EditCommand, EditMenu, EditOp, Edited, Key, LineOp, Offer, edit_commands};
pub use git::{
    GitChange, GitCommit, GitConflicts, GitDiff, GitDiffLine, GitDiffPair, GitDiffRow, GitDoing,
    GitGroup, GitKind, GitLine, GitLog, GitMark, GitOutcome, GitProgress, GitSide, GitSignIn,
    GitStanding, GitStatus, GitTone, GitUpstream, GitView, Password, git_mark, keychain_check,
};
pub use graph::{Graph, GraphEdge, GraphNode};
pub use live::{
    LiveBlock, LiveEdge, LiveEdit, LiveFollow, LiveGrown, LiveTo, LiveTyped, TextRange, find,
    find_replace, find_step, live_append, live_at, live_below, live_block, live_edge, live_follow,
    live_grow, live_step, live_tap, live_typed,
};
pub use mermaid::{
    MermaidBox, MermaidChart, MermaidEdge, MermaidLayout, MermaidLine, MermaidNode, MermaidShape,
    Size, mermaid_chart, mermaid_layout,
};
pub use thread::Listener;

use std::sync::OnceLock;

uniffi::setup_scaffolding!();

/// Git is set up for the program (`notes_git::init`: how long a remote may take; no SSH is
/// registered on iOS). What could not be set, if something could not; the app works all
/// the same. Done once: a second call sets nothing and answers as the first did.
///
/// libgit2 takes these settings only while nothing else uses it. Nothing of this crate
/// uses it before there is a `NotesApp` (the git workers are begun on the core's thread,
/// which the app starts), and `NotesApp::new` calls this before it starts that thread: so
/// it holds whatever the Swift side calls first. The app may call it before that, to show
/// what it answers.
#[uniffi::export]
pub fn start() -> Option<String> {
    static DONE: OnceLock<Option<String>> = OnceLock::new();
    DONE.get_or_init(|| {
        // (not in a test, where threads use libgit2 from the start and its settings are
        // the test hooks' to make: `notes_git::test_hooks::own_settings`, which whatever
        // installs git calls first)
        #[cfg(test)]
        return None;
        // SAFETY: nothing uses libgit2 yet. This crate alone reaches it for the app, it
        // does so here before anywhere else (see above), and once: the lock holds a
        // second caller back until the first is through.
        #[cfg(not(test))]
        unsafe { notes_git::init() }.err()
    })
    .clone()
}

/// `text`, a text of the interface written in English, in the language of the interface
/// (`notes_core::i18n::tr`): every word the app shows that is not a name of the user's goes
/// through here, so all frontends speak with one set of words. A text the core has no
/// other word for stays as it is.
#[uniffi::export]
pub fn tr(text: String) -> String {
    notes_core::i18n::tr(&text).to_owned()
}
