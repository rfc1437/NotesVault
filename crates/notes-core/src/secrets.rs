//! Where secrets are kept: in the system's own password store — Keychain on macOS,
//! Credential Manager on Windows, the Secret Service on Linux (GNOME Keyring, KWallet).
//! Never in a vault, and never in a session. Each is kept under an account of its own: the
//! agent's API key (`AGENT_KEY`), and what signs in at a git remote
//! (`git:<host>`).
//!
//! On Linux there may be no such store (the terminal app over SSH, a bare window manager).
//! Only there, and only then, a secret is kept with the settings (T18): `load` and `save`
//! say so, and whoever holds the settings writes it there, into a file its owner alone can
//! read. Where a store answers, it is used, and a secret the settings still hold is moved
//! into it.
//!
//! This module decides where a secret goes. It does not read or write `settings.json`: the
//! one the settings hold is handed in, and what is to stand there is handed back.
//!
//! Asking the store may take as long as the user takes to answer the system (a keychain
//! that asks first, a keyring that is locked): it is asked on a thread of its own, never on
//! the one the app draws on. `store` only says which store that is.

/// A password store: secrets, each kept under an account, or not.
pub trait Store {
    /// The secret it keeps under `account`; none: it keeps none there.
    fn get(&self, account: &str) -> Result<Option<String>, Unavailable>;
    /// It keeps `secret` under `account` from now on; an empty one: none.
    fn set(&self, account: &str, secret: &str) -> Result<(), Unavailable>;
}

/// The store could not be asked: why, as the system says it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unavailable(pub String);

/// Where a secret is kept.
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
    /// the secret, if there is one
    pub key: Option<String>,
    /// where it is kept, and where the next one will be
    pub place: Place,
    /// the settings held a secret that is in the store now: it is to be taken out of them
    pub moved: bool,
}

/// The name all secrets of the app are kept under in the system's store, and the account
/// of the agent's API key there. (As they were when the agent alone kept a secret: a key
/// that was kept then is found.)
pub const SERVICE: &str = "Notes Vault";
pub const AGENT_KEY: &str = "agent-api-key";

/// Something nobody is to read: what signs in somewhere, on its way from where it was
/// typed to the store. It is not printed (a command that carries it is, where commands are
/// looked at), and its letters are written over when it is let go.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Secret(String);

impl Secret {
    pub fn new(secret: impl Into<String>) -> Secret {
        Secret(secret.into())
    }

    /// The secret itself: for the store, and for who it signs in at.
    pub fn expose(&self) -> &str {
        &self.0
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl From<&str> for Secret {
    fn from(secret: &str) -> Secret {
        Secret::new(secret)
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret(…)")
    }
}

impl Drop for Secret {
    fn drop(&mut self) {
        let mut letters = std::mem::take(&mut self.0).into_bytes();
        letters.fill(0);
        // (looked at once more, so that the writing over is not left out as needless)
        std::hint::black_box(&letters);
    }
}

/// The password store of this system.
#[cfg(feature = "system-secrets")]
pub struct System;

#[cfg(feature = "system-secrets")]
impl System {
    #[cfg(not(target_os = "ios"))]
    fn entry(account: &str) -> Result<keyring::Entry, Unavailable> {
        keyring::Entry::new(SERVICE, account).map_err(|e| Unavailable(e.to_string()))
    }

    /// On iOS `keyring::Entry::new` has no store to ask: it sets one up for macOS, Windows
    /// and the Secret Service alone, and answers `NoDefaultStore` anywhere else. The entry
    /// is built by the store `keyring` names for iOS (the Keychain's protected data, the
    /// app's own items, not synchronised), and is keyring's entry from there on.
    #[cfg(target_os = "ios")]
    fn entry(account: &str) -> Result<keyring::Entry, Unavailable> {
        use keyring_core::api::CredentialStoreApi;
        let unavailable = |e: keyring::Error| Unavailable(e.to_string());
        let store = apple_native_keyring_store::protected::Store::new().map_err(unavailable)?;
        Ok(keyring::Entry {
            inner: store.build(SERVICE, account, None).map_err(unavailable)?,
        })
    }
}

#[cfg(feature = "system-secrets")]
impl Store for System {
    fn get(&self, account: &str) -> Result<Option<String>, Unavailable> {
        match Self::entry(account)?.get_password() {
            Ok(secret) => Ok(Some(secret).filter(|secret| !secret.is_empty())),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(Unavailable(e.to_string())),
        }
    }

    fn set(&self, account: &str, secret: &str) -> Result<(), Unavailable> {
        let entry = Self::entry(account)?;
        let done = if secret.is_empty() {
            entry.delete_credential()
        } else {
            entry.set_password(secret)
        };
        match done {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(Unavailable(e.to_string())),
        }
    }
}

/// The store the app keeps its secrets in: the password store of this system.
#[cfg(all(feature = "system-secrets", not(any(test, feature = "test-hooks"))))]
pub fn store() -> Box<dyn Store + Send> {
    Box::new(System)
}

/// A program that was built without the system's store (the one that runs scripts, which
/// has no secret to keep): there is none to ask.
#[cfg(not(any(feature = "system-secrets", test, feature = "test-hooks")))]
pub fn store() -> Box<dyn Store + Send> {
    struct None;
    impl Store for None {
        fn get(&self, _: &str) -> Result<Option<String>, Unavailable> {
            Err(Unavailable("this program has no password store".into()))
        }
        fn set(&self, _: &str, _: &str) -> Result<(), Unavailable> {
            Err(Unavailable("this program has no password store".into()))
        }
    }
    Box::new(None)
}

/// The store the app keeps its secrets in, in a test: one in memory, the test's own (each
/// thread of tests has one, and it goes with the threads that ask it for that test). No
/// test asks the password store of the system, which holds the user's real secrets and may
/// ask them for their word: neither read nor written, whatever a test does.
#[cfg(any(test, feature = "test-hooks"))]
pub fn store() -> Box<dyn Store + Send> {
    Box::new(Memory(MEMORY.with(std::sync::Arc::clone)))
}

#[cfg(any(test, feature = "test-hooks"))]
type Kept = std::sync::Arc<std::sync::Mutex<Option<std::collections::BTreeMap<String, String>>>>;

#[cfg(any(test, feature = "test-hooks"))]
thread_local! {
    /// (none: the test has it that no store answers, `test_hooks::no_secret_store`)
    static MEMORY: Kept = std::sync::Arc::new(std::sync::Mutex::new(Some(Default::default())));
}

/// A store in memory, for tests (`store`).
#[cfg(any(test, feature = "test-hooks"))]
struct Memory(Kept);

#[cfg(any(test, feature = "test-hooks"))]
impl Store for Memory {
    fn get(&self, account: &str) -> Result<Option<String>, Unavailable> {
        let kept = self.0.lock().unwrap_or_else(|e| e.into_inner());
        kept.as_ref()
            .map(|kept| kept.get(account).cloned())
            .ok_or_else(|| Unavailable("no store".into()))
    }
    fn set(&self, account: &str, secret: &str) -> Result<(), Unavailable> {
        let mut kept = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let kept = kept
            .as_mut()
            .ok_or_else(|| Unavailable("no store".into()))?;
        match secret.is_empty() {
            true => drop(kept.remove(account)),
            false => drop(kept.insert(account.to_string(), secret.to_string())),
        }
        Ok(())
    }
}

/// The store of this thread's test answers (`true`) or cannot be asked from now on, as on
/// a Linux without a Secret Service; what it kept is gone either way.
#[cfg(any(test, feature = "test-hooks"))]
pub fn test_store_answers(answers: bool) {
    MEMORY.with(|kept| {
        *kept.lock().unwrap_or_else(|e| e.into_inner()) = answers.then(Default::default)
    });
}

/// Whether a secret may be kept with the settings where no store answers: on Linux alone.
/// (In a test of a frontend: where the test has it that no store answers, on every system.)
pub const FALLBACK: bool = cfg!(any(target_os = "linux", feature = "test-hooks"));

/// The secret of `account`, from `store` or, where that cannot be asked and this system
/// allows it (`fallback`: `FALLBACK`), from the settings, which hold `in_settings`. A secret
/// the settings hold while the store answers is moved into the store.
pub fn load(
    store: &dyn Store,
    account: &str,
    in_settings: Option<&str>,
    fallback: bool,
) -> Result<Loaded, Unavailable> {
    let in_settings = in_settings.filter(|k| !k.is_empty());
    match store.get(account) {
        Ok(kept) => {
            // (the one in the settings is the one typed last, where there are two)
            let moved = match in_settings {
                Some(k) => store.set(account, k).is_ok(),
                None => false,
            };
            let key = in_settings.map(str::to_string).or(kept);
            Ok(Loaded {
                key,
                place: if in_settings.is_some() && !moved {
                    Place::Settings
                } else {
                    Place::System
                },
                moved,
            })
        }
        Err(_) if fallback => Ok(Loaded {
            key: in_settings.map(str::to_string),
            place: Place::Settings,
            moved: false,
        }),
        Err(e) => Err(e),
    }
}

/// Keep `secret` under `account` (an empty one: none): in `store`, or where that cannot be
/// asked and this system allows it, with the settings — the caller's to write there then,
/// and to take out of them where it is `Place::System`.
pub fn save(
    store: &dyn Store,
    account: &str,
    secret: &str,
    fallback: bool,
) -> Result<Place, Unavailable> {
    match store.set(account, secret) {
        Ok(()) => Ok(Place::System),
        Err(_) if fallback => Ok(Place::Settings),
        Err(e) => Err(e),
    }
}

/// Keep nothing under `account` any more, in `store` itself: where that cannot be asked,
/// it is not done, on every system — the store may keep the secret still, and would give
/// it out again once it answers. (What the settings hold in the store's place is the
/// caller's to take out of them.)
pub fn forget(store: &dyn Store, account: &str) -> Result<(), Unavailable> {
    store.set(account, "")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::collections::BTreeMap;

    /// A store in memory, or one that cannot be asked.
    struct Fake(Option<RefCell<BTreeMap<String, String>>>);

    impl Fake {
        fn with(key: Option<&str>) -> Fake {
            Fake(Some(RefCell::new(
                key.map(|key| (AGENT_KEY.to_string(), key.to_string()))
                    .into_iter()
                    .collect(),
            )))
        }
        fn kept(&self) -> Option<String> {
            self.0
                .as_ref()
                .and_then(|k| k.borrow().get(AGENT_KEY).cloned())
        }
    }

    impl Store for Fake {
        fn get(&self, account: &str) -> Result<Option<String>, Unavailable> {
            self.0
                .as_ref()
                .map(|k| k.borrow().get(account).cloned())
                .ok_or_else(|| Unavailable("no store".into()))
        }
        fn set(&self, account: &str, secret: &str) -> Result<(), Unavailable> {
            let kept = self
                .0
                .as_ref()
                .ok_or_else(|| Unavailable("no store".into()))?;
            match secret.is_empty() {
                true => drop(kept.borrow_mut().remove(account)),
                false => drop(
                    kept.borrow_mut()
                        .insert(account.to_string(), secret.to_string()),
                ),
            }
            Ok(())
        }
    }

    /// The store of a test is one in memory, of its thread: what is kept there is read back
    /// there, each under its account, also from a thread that was given the store, and by
    /// no other test. Where the test has it that no store answers, none does.
    #[test]
    fn a_test_keeps_its_secrets_in_memory() {
        let store = super::store();
        assert_eq!(store.get(AGENT_KEY), Ok(None));
        store.set(AGENT_KEY, "sk-test").unwrap();
        store.set("git:example.org", "ann\ntoken").unwrap();
        assert_eq!(
            std::thread::spawn(move || (
                store.get(AGENT_KEY),
                store.get("git:example.org"),
                store.get("git:other")
            ))
            .join()
            .unwrap(),
            (
                Ok(Some("sk-test".into())),
                Ok(Some("ann\ntoken".into())),
                Ok(None)
            )
        );
        assert_eq!(super::store().get(AGENT_KEY), Ok(Some("sk-test".into())));
        assert_eq!(
            std::thread::spawn(|| super::store().get(AGENT_KEY))
                .join()
                .unwrap(),
            Ok(None)
        );
        super::store().set("git:example.org", "").unwrap();
        assert_eq!(super::store().get("git:example.org"), Ok(None));
        test_store_answers(false);
        assert!(
            super::store().get(AGENT_KEY).is_err() && super::store().set(AGENT_KEY, "sk").is_err()
        );
        test_store_answers(true);
        assert_eq!(super::store().get(AGENT_KEY), Ok(None));
    }

    /// The agent's key is kept where it was before there were other secrets: under the same
    /// name and account of the system's store, so that a key that was kept is found.
    #[test]
    fn the_agents_key_is_where_it_was() {
        assert_eq!((SERVICE, AGENT_KEY), ("Notes Vault", "agent-api-key"));
    }

    /// The key is the store's where one answers; a key the settings still hold is moved
    /// into it, and the settings are told to let it go.
    #[test]
    fn the_key_is_kept_by_the_store_where_one_answers() {
        let store = Fake::with(Some("sk-store"));
        assert_eq!(
            load(&store, AGENT_KEY, None, true).unwrap(),
            Loaded {
                key: Some("sk-store".into()),
                place: Place::System,
                moved: false
            }
        );
        assert_eq!(
            load(&store, "git:example.org", None, true).unwrap(),
            Loaded {
                key: None,
                place: Place::System,
                moved: false
            },
            "each under its own account"
        );
        assert_eq!(
            load(&Fake::with(None), AGENT_KEY, None, true).unwrap(),
            Loaded {
                key: None,
                place: Place::System,
                moved: false
            }
        );
        let store = Fake::with(None);
        assert_eq!(
            load(&store, AGENT_KEY, Some("sk-file"), true).unwrap(),
            Loaded {
                key: Some("sk-file".into()),
                place: Place::System,
                moved: true
            }
        );
        assert_eq!(store.kept().as_deref(), Some("sk-file"));
        assert_eq!(
            save(&store, AGENT_KEY, "sk-new", false).unwrap(),
            Place::System
        );
        assert_eq!(store.kept().as_deref(), Some("sk-new"));
        // (no key: nothing is kept)
        assert_eq!(save(&store, AGENT_KEY, "", false).unwrap(), Place::System);
        assert_eq!(store.kept(), None);
    }

    /// Without a store, the key is kept with the settings where this system allows that
    /// (Linux), and nowhere else: there it is an error the user is told.
    #[test]
    fn without_a_store_the_key_goes_to_the_settings_on_linux_alone() {
        let none = Fake(None);
        assert_eq!(
            load(&none, AGENT_KEY, Some("sk-file"), true).unwrap(),
            Loaded {
                key: Some("sk-file".into()),
                place: Place::Settings,
                moved: false
            }
        );
        assert_eq!(
            load(&none, AGENT_KEY, None, true).unwrap(),
            Loaded {
                key: None,
                place: Place::Settings,
                moved: false
            }
        );
        assert_eq!(
            save(&none, AGENT_KEY, "sk-new", true).unwrap(),
            Place::Settings
        );
        assert!(load(&none, AGENT_KEY, Some("sk-file"), false).is_err());
        assert!(save(&none, AGENT_KEY, "sk-new", false).is_err());
        // (taken out of a store only by the store: not told as done where it cannot be asked)
        assert!(forget(&none, AGENT_KEY).is_err());
        let store = Fake::with(Some("sk-store"));
        assert!(forget(&store, AGENT_KEY).is_ok() && store.kept().is_none());
    }

    /// A secret is not printed, whatever prints what holds it.
    #[test]
    fn a_secret_is_not_printed() {
        let secret = Secret::new("s3ntinel");
        assert_eq!(
            (
                format!("{secret:?}"),
                format!("{:?}", Some(secret.clone())),
                secret.expose()
            ),
            (
                "Secret(…)".to_string(),
                "Some(Secret(…))".to_string(),
                "s3ntinel"
            )
        );
    }
}
