//! Notes Vault for iPhone and iPad, as far as it is Rust: what the Swift app calls, and the
//! only crate it calls (UniFFI writes the Swift side, `apple/Generated`). No other crate
//! knows of Swift.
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_greeting_is_the_cores() {
        assert_eq!(welcome(), "Welcome");
        notes_core::i18n::set_lang(1);
        assert_eq!(welcome(), "Willkommen");
        notes_core::i18n::set_lang(0);
    }

    #[test]
    fn git_starts_and_says_the_same_again() {
        assert_eq!(start(), None);
        assert_eq!(start(), None);
    }
}
