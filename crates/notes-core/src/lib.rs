//! What Notes Vault does with a vault, without any user interface: the notes and their
//! links, the safe file operations and saves, snapshots, watching the vault, bases, export,
//! the translations. The frontends (the window, the terminal) draw it and turn input into
//! calls of it.
pub mod agent;
pub mod app;
pub mod bases;
pub mod bookmarks;
pub mod canvas;
pub mod clock;
pub mod command;
pub mod content;
pub mod demo;
pub mod edit;
pub mod export;
pub mod fs;
pub mod git;
pub mod graph;
pub mod i18n;
pub mod index;
pub mod mathtext;
pub mod md;
pub mod mermaid;
pub mod note;
pub mod paths;
pub mod props;
pub mod proxy;
pub mod script;
pub mod secrets;
pub mod settings;
pub mod snapshots;
pub mod sys;
#[cfg(any(test, feature = "test-hooks"))]
#[doc(hidden)]
pub mod test_hooks;
pub mod vault;
pub mod vaults;
pub mod watch;
pub mod web;
pub mod workspace;
