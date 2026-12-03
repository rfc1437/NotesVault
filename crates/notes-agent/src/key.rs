//! Where the API key is kept: in the system's own password store (AIPLAN.md, T13) —
//! Keychain on macOS, Credential Manager on Windows, the Secret Service on Linux (GNOME
//! Keyring, KWallet). Never in the vault, and never in a session.
//!
//! On Linux there may be no such store (the terminal app over SSH, a bare window manager).
//! Only there, and only then, the key is kept with the settings (T18): `load` and `save`
//! say so, and whoever holds the settings writes it there, into a file its owner alone can
//! read. Where a store answers, it is used, and a key the settings still hold is moved into it.
//!
//! This module decides where the key goes. It does not read or write `settings.json`: the
//! key the settings hold is handed in, and what is to stand there is handed back.

/// A password store: one key, kept or not.
pub trait Store {
    /// The key it keeps; none: it keeps none.
    fn get(&self) -> Result<Option<String>, Unavailable>;
    /// It keeps `key` from now on; an empty one: none.
    fn set(&self, key: &str) -> Result<(), Unavailable>;
}

/// The store could not be asked: why, as the system says it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unavailable(pub String);

/// Where a key is kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// in the system's password store
    System,
    /// in `settings.json`, readable by anyone who can read the user's files
    Settings,
}

/// What `load` found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Loaded {
    /// the key, if there is one
    pub key: Option<String>,
    /// where it is kept, and where the next one will be
    pub place: Place,
    /// the settings held a key that is in the store now: it is to be taken out of them
    pub moved: bool,
}

/// The name the key is kept under.
const SERVICE: &str = "Notes Vault";
const ACCOUNT: &str = "agent-api-key";

/// The password store of this system.
pub struct System;

impl System {
    fn entry() -> Result<keyring::Entry, Unavailable> {
        keyring::Entry::new(SERVICE, ACCOUNT).map_err(|e| Unavailable(e.to_string()))
    }
}

impl Store for System {
    fn get(&self) -> Result<Option<String>, Unavailable> {
        match Self::entry()?.get_password() {
            Ok(key) => Ok(Some(key).filter(|k| !k.is_empty())),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(Unavailable(e.to_string())),
        }
    }

    fn set(&self, key: &str) -> Result<(), Unavailable> {
        let entry = Self::entry()?;
        let done = if key.is_empty() { entry.delete_credential() } else { entry.set_password(key) };
        match done {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(Unavailable(e.to_string())),
        }
    }
}

/// The store the app keeps its key in: the password store of this system.
#[cfg(not(any(test, feature = "test-hooks")))]
pub fn store() -> Box<dyn Store + Send> {
    Box::new(System)
}

/// The store the app keeps its key in, in a test: one in memory, the test's own (each
/// thread of tests has one, and it goes with the thread that reads the key for it). No
/// test asks the password store of the system, which holds the user's real key and may
/// ask them for their word: neither read nor written, whatever a test does with the agent.
#[cfg(any(test, feature = "test-hooks"))]
pub fn store() -> Box<dyn Store + Send> {
    Box::new(Memory(MEMORY.with(std::sync::Arc::clone)))
}

#[cfg(any(test, feature = "test-hooks"))]
thread_local! {
    static MEMORY: std::sync::Arc<std::sync::Mutex<Option<String>>> = std::sync::Arc::default();
}

/// A store in memory, for tests (`store`).
#[cfg(any(test, feature = "test-hooks"))]
struct Memory(std::sync::Arc<std::sync::Mutex<Option<String>>>);

#[cfg(any(test, feature = "test-hooks"))]
impl Store for Memory {
    fn get(&self) -> Result<Option<String>, Unavailable> {
        Ok(self.0.lock().unwrap_or_else(|e| e.into_inner()).clone())
    }
    fn set(&self, key: &str) -> Result<(), Unavailable> {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = Some(key.to_string()).filter(|k| !k.is_empty());
        Ok(())
    }
}

/// Whether a key may be kept with the settings where no store answers: on Linux alone.
pub const FALLBACK: bool = cfg!(target_os = "linux");

/// The key, from `store` or, where that cannot be asked and this system allows it
/// (`fallback`: `FALLBACK`), from the settings, which hold `in_settings`. A key the settings
/// hold while the store answers is moved into the store.
pub fn load(store: &dyn Store, in_settings: Option<&str>, fallback: bool) -> Result<Loaded, Unavailable> {
    let in_settings = in_settings.filter(|k| !k.is_empty());
    match store.get() {
        Ok(kept) => {
            // (the one in the settings is the one typed last, where there are two)
            let moved = match in_settings {
                Some(k) => store.set(k).is_ok(),
                None => false,
            };
            let key = in_settings.map(str::to_string).or(kept);
            Ok(Loaded { key, place: if in_settings.is_some() && !moved { Place::Settings } else { Place::System }, moved })
        }
        Err(_) if fallback => Ok(Loaded { key: in_settings.map(str::to_string), place: Place::Settings, moved: false }),
        Err(e) => Err(e),
    }
}

/// Keep `key` (an empty one: none): in `store`, or where that cannot be asked and this
/// system allows it, with the settings — the caller's to write there then, and to take out
/// of them where it is `Place::System`.
pub fn save(store: &dyn Store, key: &str, fallback: bool) -> Result<Place, Unavailable> {
    match store.set(key) {
        Ok(()) => Ok(Place::System),
        Err(_) if fallback => Ok(Place::Settings),
        Err(e) => Err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    /// A store in memory, or one that cannot be asked.
    struct Fake(Option<RefCell<Option<String>>>);

    impl Fake {
        fn with(key: Option<&str>) -> Fake {
            Fake(Some(RefCell::new(key.map(str::to_string))))
        }
        fn kept(&self) -> Option<String> {
            self.0.as_ref().and_then(|k| k.borrow().clone())
        }
    }

    impl Store for Fake {
        fn get(&self) -> Result<Option<String>, Unavailable> {
            self.0.as_ref().map(|k| k.borrow().clone()).ok_or_else(|| Unavailable("no store".into()))
        }
        fn set(&self, key: &str) -> Result<(), Unavailable> {
            let kept = self.0.as_ref().ok_or_else(|| Unavailable("no store".into()))?;
            *kept.borrow_mut() = Some(key.to_string()).filter(|k| !k.is_empty());
            Ok(())
        }
    }

    /// The store of a test is one in memory, of its thread: what is kept there is read back
    /// there, also from the thread that reads the key at the start, and by no other test.
    #[test]
    fn a_test_keeps_its_key_in_memory() {
        let store = super::store();
        assert_eq!(store.get(), Ok(None));
        store.set("sk-test").unwrap();
        assert_eq!(std::thread::spawn(move || store.get()).join().unwrap(), Ok(Some("sk-test".into())));
        assert_eq!(super::store().get(), Ok(Some("sk-test".into())));
        assert_eq!(std::thread::spawn(|| super::store().get()).join().unwrap(), Ok(None));
    }

    /// The key is the store's where one answers; a key the settings still hold is moved
    /// into it, and the settings are told to let it go.
    #[test]
    fn the_key_is_kept_by_the_store_where_one_answers() {
        let store = Fake::with(Some("sk-store"));
        assert_eq!(load(&store, None, true).unwrap(), Loaded { key: Some("sk-store".into()), place: Place::System, moved: false });
        assert_eq!(load(&Fake::with(None), None, true).unwrap(), Loaded { key: None, place: Place::System, moved: false });
        let store = Fake::with(None);
        assert_eq!(load(&store, Some("sk-file"), true).unwrap(), Loaded { key: Some("sk-file".into()), place: Place::System, moved: true });
        assert_eq!(store.kept().as_deref(), Some("sk-file"));
        assert_eq!(save(&store, "sk-new", false).unwrap(), Place::System);
        assert_eq!(store.kept().as_deref(), Some("sk-new"));
        // (no key: nothing is kept)
        assert_eq!(save(&store, "", false).unwrap(), Place::System);
        assert_eq!(store.kept(), None);
    }

    /// Without a store, the key is kept with the settings where this system allows that
    /// (Linux), and nowhere else: there it is an error the user is told.
    #[test]
    fn without_a_store_the_key_goes_to_the_settings_on_linux_alone() {
        let none = Fake(None);
        assert_eq!(load(&none, Some("sk-file"), true).unwrap(), Loaded { key: Some("sk-file".into()), place: Place::Settings, moved: false });
        assert_eq!(load(&none, None, true).unwrap(), Loaded { key: None, place: Place::Settings, moved: false });
        assert_eq!(save(&none, "sk-new", true).unwrap(), Place::Settings);
        assert!(load(&none, Some("sk-file"), false).is_err());
        assert!(save(&none, "sk-new", false).is_err());
    }
}
