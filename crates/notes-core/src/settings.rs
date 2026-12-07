//! The settings both frontends share: the vaults, the open tabs of each, bookmarks, folders,
//! theme and the other preferences. They live in `settings.json` in the data folder of the
//! app, the folder the window's own state (`app.ron`, egui's memory, the window geometry)
//! and the recovery snapshots are in. JSON because the core reads and writes it already, a
//! person can read and mend it, and nested values (sessions, layouts) need no escaping of
//! their own. Read whole by each frontend at its start; a save puts what that frontend
//! changed into the file as it is then (`Store::save`), so two that run at once keep each
//! other's changes.
use crate::paths::{bookmarks_from, path_text, rel_text, text_path};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

/// The name of the app's data folder (`storage_dir`), the one eframe was given.
pub const APP_ID: &str = "NotesVault";
/// The name the app had before: its settings are taken over once (`adopt_old_name`).
pub const OLD_APP_ID: &str = "Notizen";
const FILE: &str = "settings.json";
/// The format of `settings.json` this version reads and writes (its `version`). A file of a
/// later one is not this version's to write: what a known key means there is not known
/// (`newer`). A later version that only adds keys needs no new number: those are kept.
const VERSION: u64 = 1;
/// What a damaged `settings.json` is kept as before the next save replaces it.
const DAMAGED: &str = "settings.json.damaged";
/// The file of eframe's own storage, which held these settings before.
const LEGACY: &str = "app.ron";
/// How many damaged files are kept at most (`kept_names`); with all of them taken by other
/// bytes, a damaged file is not replaced.
const KEPT: usize = 10;
/// How many recently opened files are kept (`Settings::recent`).
pub const RECENT_MAX: usize = 10;
/// The file the programs that save settings lock meanwhile (`lock`).
const LOCK: &str = "settings.json.lock";
/// How long a save waits for another program's save to end: here, where the caller cannot
/// look again (`Store::save`), or by looking again and again (`Store::save_within`, as
/// `crate::app::Core` does for a frontend that takes input meanwhile).
pub const LOCK_WAIT: std::time::Duration = std::time::Duration::from_secs(10);
/// How long a save that is to keep its caller no longer still waits for the lock: about what
/// another program's save takes, so that two saves that meet are both made at once. A lock
/// held for longer is looked at again later, not waited for.
pub const LOCK_MOMENT: std::time::Duration = std::time::Duration::from_millis(100);
/// Why a save gave up that found the lock held by another program for all of `LOCK_WAIT`.
pub const BUSY: &str = "another program is writing the settings";

/// The folder eframe keeps the state of the app `app_id` in, worked out exactly as
/// `eframe::storage_dir` does (eframe 0.37), without eframe: the settings, snapshots and
/// window state an earlier version left are found where it left them. On Windows that is
/// under the roaming application data folder as the shell names it (`roaming_appdata`), not
/// as `%APPDATA%` does: the variable can be changed for one program, or be missing, and the
/// folder can be redirected without it.
pub fn storage_dir(app_id: &str) -> Option<PathBuf> {
    let var = |name: &str| std::env::var_os(name).map(PathBuf::from);
    if cfg!(target_arch = "wasm32") {
        None
    } else if cfg!(target_os = "macos") {
        std::env::home_dir().map(|p| p.join("Library").join("Application Support").join(app_id.replace(|c: char| c.is_ascii_whitespace(), "-")))
    } else if cfg!(target_os = "windows") {
        roaming_appdata().map(|p| p.join(app_id).join("data"))
    } else if cfg!(any(target_os = "linux", target_os = "dragonfly", target_os = "freebsd", target_os = "netbsd", target_os = "openbsd")) {
        var("XDG_DATA_HOME").filter(|p| p.is_absolute()).or_else(|| std::env::home_dir().map(|p| p.join(".local").join("share"))).map(|p| p.join(app_id.to_lowercase().replace(|c: char| c.is_ascii_whitespace(), "")))
    } else {
        None
    }
}

/// The roaming application data folder of the user (Windows), asked of the shell as eframe
/// asks: `SHGetKnownFolderPath(FOLDERID_RoamingAppData)`, the folder not checked or made
/// (`KF_FLAG_DONT_VERIFY`). None where the shell names none; eframe has no other source
/// either, so there is none here.
#[cfg(all(windows, not(target_vendor = "uwp")))]
fn roaming_appdata() -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt as _;
    use windows_sys::Win32::Foundation::S_OK;
    use windows_sys::Win32::System::Com::CoTaskMemFree;
    use windows_sys::Win32::UI::Shell::{FOLDERID_RoamingAppData, KF_FLAG_DONT_VERIFY, SHGetKnownFolderPath};
    let mut raw: *mut u16 = std::ptr::null_mut();
    // SAFETY: the shell allocates the path and writes its address to `raw`; no token (the
    // user of the process).
    let result = unsafe { SHGetKnownFolderPath(&FOLDERID_RoamingAppData, KF_FLAG_DONT_VERIFY as u32, std::ptr::null_mut(), &raw mut raw) };
    let path = (result == S_OK && !raw.is_null()).then(|| {
        // SAFETY: on success `raw` is a string of 16-bit units that ends with a zero
        let wide = unsafe {
            let len = (0..).take_while(|&i| *raw.add(i) != 0).count();
            std::slice::from_raw_parts(raw, len)
        };
        PathBuf::from(std::ffi::OsString::from_wide(wide))
    });
    // SAFETY: allocated by the shell for us to free (also where the call failed; null frees nothing)
    unsafe { CoTaskMemFree(raw.cast()) };
    path
}

#[cfg(any(not(windows), target_vendor = "uwp"))]
fn roaming_appdata() -> Option<PathBuf> {
    None
}

/// The data folder of the app (`storage_dir(APP_ID)`). In tests, the folder the test named
/// (`test_hooks::DATA_DIR`) or one of the test run's own: never the developer's.
pub fn data_dir() -> Option<PathBuf> {
    #[cfg(any(test, feature = "test-hooks"))]
    {
        let named = crate::test_hooks::DATA_DIR.with_borrow(|d| d.clone());
        Some(named.unwrap_or_else(|| std::env::temp_dir().join(format!("notesvault-test-data-{}", std::process::id()))))
    }
    #[cfg(not(any(test, feature = "test-hooks")))]
    storage_dir(APP_ID)
}

/// Settings used to live under the old name "Notizen": copy its `app.ron` into the data
/// folder `new` once, while there is none there yet.
pub fn adopt_old_name(old: &Path, new: &Path) {
    let (from, to) = (old.join(LEGACY), new.join(LEGACY));
    if from.is_file() && !to.exists() && std::fs::create_dir_all(new).is_ok() {
        let _ = crate::fs::copy_in(&from, &to);
    }
}

/// What is set for one vault alone (`Settings::vault_prefs`). A folder that is not set is
/// the one the settings name for every vault (`Settings::template_folder` and the like:
/// what was set before each vault had its own).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct VaultPrefs {
    pub template_folder: Option<String>,
    pub attachment_folder: Option<String>,
    pub unique_folder: Option<String>,
    /// the host of the git remote the vault has a sign-in of its own kept for (as
    /// `Settings::git_signins` names hosts), and whether the remote refused it when it was
    /// last offered. Never what signs in. That sign-in is offered to this host alone, and
    /// before the one that is kept for the host (`git_signins`).
    pub signin: Option<(String, bool)>,
    /// what a later version keeps here
    unknown: Map<String, Value>,
}

impl VaultPrefs {
    fn to_value(&self) -> Value {
        let mut m = self.unknown.clone();
        for (key, folder) in [("template_folder", &self.template_folder), ("attachment_folder", &self.attachment_folder), ("unique_folder", &self.unique_folder)] {
            if let Some(folder) = folder {
                m.insert(key.into(), folder.as_str().into());
            }
        }
        if let Some((host, refused)) = &self.signin {
            m.insert("signin".into(), host.as_str().into());
            m.insert("signin_refused".into(), (*refused).into());
        }
        Value::Object(m)
    }

    /// None: it is no object, or one of its values is of another kind than it is written as.
    fn from_value(v: &Value) -> Option<VaultPrefs> {
        let mut prefs = VaultPrefs::default();
        let mut refused = false;
        for (k, v) in v.as_object()? {
            match k.as_str() {
                "template_folder" => prefs.template_folder = Some(v.as_str()?.to_string()),
                "attachment_folder" => prefs.attachment_folder = Some(v.as_str()?.to_string()),
                "unique_folder" => prefs.unique_folder = Some(v.as_str()?.to_string()),
                "signin" => prefs.signin = Some((v.as_str()?.to_string(), false)),
                "signin_refused" => refused = v.as_bool()?,
                _ => drop(prefs.unknown.insert(k.clone(), v.clone())),
            }
        }
        if let Some(signin) = &mut prefs.signin {
            signin.1 = refused;
        }
        Some(prefs)
    }
}

/// A folder of a vault that is set for that vault alone (`VaultPrefs`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VaultFolder {
    Template,
    Attachment,
    Unique,
}

impl VaultFolder {
    pub const ALL: [VaultFolder; 3] = [VaultFolder::Template, VaultFolder::Attachment, VaultFolder::Unique];

    /// Its name, in English (a key of `crate::i18n::tr`).
    pub fn name(self) -> &'static str {
        match self {
            VaultFolder::Template => "Template folder location",
            VaultFolder::Attachment => "Default location for new attachments",
            VaultFolder::Unique => "Folder for unique notes",
        }
    }

    /// What it is for, in English (a key of `crate::i18n::tr`).
    pub fn hint(self) -> &'static str {
        match self {
            VaultFolder::Template => "Notes in this folder are offered by “Insert template”. Placeholders: {{title}}, {{date}}, {{time}}.",
            VaultFolder::Attachment => "Files dropped or pasted into a note are copied here. Empty = vault root folder.",
            VaultFolder::Unique => "“Create new unique note” puts notes named by date and time here. Empty = vault root folder.",
        }
    }
}

/// The shared settings, as plain values. What a frontend does not know (written by a later
/// version) is kept and written back as it was.
#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    /// the vaults the app knows, and the one open last
    pub vaults: Vec<PathBuf>,
    pub vault: Option<PathBuf>,
    /// the open tabs of each vault (`Workspace::session` text); kept for vaults out of the list too
    pub sessions: BTreeMap<PathBuf, String>,
    /// recently opened files (absolute paths), the newest first
    pub recent: Vec<PathBuf>,
    /// (vault, file of the vault)
    pub bookmarks: Vec<(PathBuf, PathBuf)>,
    /// saved layouts by name
    pub workspaces: BTreeMap<String, String>,
    pub dark: bool,
    /// a theme of the list `md::THEMES`, and its accent colour (sRGB with alpha, not premultiplied)
    pub theme: usize,
    pub accent: Option<[u8; 4]>,
    pub font_size: f32,
    pub readable: bool,
    /// the changes of a file (`workspace::Tab::Diff`) are shown side by side: what was
    /// beside what is. Else in one column.
    pub diff_split: bool,
    /// the agent is asked for a commit message when the Git panel shows changes and its
    /// message field is empty: the changed notes are sent to the agent's endpoint for it,
    /// without the user sending anything. Off unless they turn it on.
    pub git_suggest: bool,
    /// new tabs open in Source mode (else Live Preview), and in Reading view
    pub source_mode: bool,
    pub reading: bool,
    pub ribbon: bool,
    pub template_folder: String,
    pub attachment_folder: String,
    pub unique_folder: String,
    pub snapshot_minutes: u32,
    pub snapshot_days: u32,
    pub smart_quotes: bool,
    pub smart_dashes: bool,
    pub text_replace: bool,
    pub web_links: bool,
    pub doc_backlinks: bool,
    /// an entry of `i18n::LANGUAGES`
    pub language: usize,
    /// the custom hotkeys, a line each: command, tab, modifiers, tab, key
    pub hotkeys: String,
    /// the endpoint the agent talks to, as the crate that holds the agent keeps it
    /// (`notes_agent::Endpoint`); null: there is none
    pub agent: Value,
    /// the agent's API key, on a system without a password store alone (Linux without a
    /// Secret Service): everywhere else it is empty, and the key is in that store
    pub agent_key: crate::secrets::Secret,
    /// the git remotes there is a sign-in kept for, by their hosts (with the port, where
    /// their address names one), each with whether the remote refused it when it was last
    /// offered. Never what signs in: that is the password store's, which cannot be asked
    /// what it keeps — this list is what the app knows it put there.
    pub git_signins: BTreeMap<String, bool>,
    /// what signs in at git remotes, on a system without a password store alone (as
    /// `agent_key`): by the account it would be kept under there
    pub git_secrets: BTreeMap<String, crate::secrets::Secret>,
    /// what is set for one vault alone, by the path its tabs are kept under (`sessions`);
    /// kept for vaults out of the list too
    pub vault_prefs: BTreeMap<PathBuf, VaultPrefs>,
    /// how much of a file that is no note is shown, and read by the agent and the scripts
    pub limits: crate::content::Limits,
    unknown: Map<String, Value>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            vaults: vec![],
            vault: None,
            sessions: BTreeMap::new(),
            recent: vec![],
            bookmarks: vec![],
            workspaces: BTreeMap::new(),
            dark: true,
            theme: 0,
            accent: None,
            font_size: 16.0,
            readable: true,
            diff_split: false,
            git_suggest: false,
            source_mode: false,
            reading: false,
            ribbon: true,
            template_folder: "Templates".into(),
            attachment_folder: String::new(),
            unique_folder: String::new(),
            snapshot_minutes: 5,
            snapshot_days: 7,
            smart_quotes: false,
            smart_dashes: false,
            text_replace: false,
            web_links: false,
            doc_backlinks: false,
            language: 0,
            hotkeys: String::new(),
            agent: Value::Null,
            agent_key: Default::default(),
            git_signins: BTreeMap::new(),
            git_secrets: BTreeMap::new(),
            vault_prefs: BTreeMap::new(),
            limits: crate::content::Limits::DEFAULT,
            unknown: Map::new(),
        }
    }
}

/// One preference changed by the user (`crate::command::Command::SetPref`), of those both
/// frontends offer: where it lives in the core (the workspace, the vault's config, the
/// settings, the language) it is put, and the settings are saved at once.
#[derive(Clone, Debug, PartialEq)]
pub enum Pref {
    /// new tabs open in Reading view
    Reading(bool),
    /// new tabs are edited in Source mode (else Live Preview)
    SourceMode(bool),
    /// the note is shown in a column of a readable width
    Readable(bool),
    /// the changes of a file are shown side by side (else in one column)
    DiffSplit(bool),
    GitSuggest(bool),
    SmartQuotes(bool),
    SmartDashes(bool),
    TextReplace(bool),
    /// an entry of `i18n::LANGUAGES`
    Language(usize),
    TemplateFolder(String),
    AttachmentFolder(String),
    UniqueFolder(String),
    /// minutes between two snapshots of a note (1 to 120, as the window allows)
    SnapshotMinutes(u32),
    /// days a snapshot is kept (1 to 365)
    SnapshotDays(u32),
    /// how much of a file is shown or read (0: all of it)
    Limit(crate::content::Limit, u32),
}

/// Where the settings a `Store` loaded came from.
#[derive(Debug, PartialEq)]
pub enum Origin {
    /// `settings.json`, whole
    File,
    /// eframe's `app.ron` of an earlier version; `settings.json` is written from it at once
    Legacy,
    /// neither is there: the defaults
    Fresh,
    /// `settings.json` was damaged: it is kept as `kept`, and what of it could be read is
    /// used (`keys` names what could not; empty when none of it could, and then the values
    /// come from `app.ron` where there is one, else the defaults)
    Damaged { kept: Option<PathBuf>, keys: Vec<String> },
    /// `settings.json` could not be read at all: the defaults. What is in it is not replaced
    /// unseen: a save writes only once the file can be read (and then into what it holds),
    /// and says so until then (`Store::save`)
    Unreadable(String),
    /// `settings.json` is of a later format than this version's (its `version`): what of it
    /// can be read is used, nothing of it counts as damaged, and it is never written by this
    /// version (`Store::save` says so where there is something to save)
    Newer(u64),
}

impl Origin {
    /// What a person should be told about the settings at the start, if anything.
    pub fn warning(&self) -> Option<String> {
        match self {
            Origin::Damaged { kept, keys } => {
                let what = if keys.is_empty() { "could not be read; the settings of before or the defaults are used".to_string() } else { format!("has values that could not be read ({}); the defaults stand in for them", keys.join(", ")) };
                let kept = kept.as_ref().map_or("it could not be kept aside".to_string(), |k| format!("it is kept as {}", k.display()));
                Some(format!("Notes Vault: {FILE} {what}; {kept}."))
            }
            Origin::Unreadable(e) => Some(format!("Notes Vault: {FILE} could not be read ({e}); the defaults are used, and it is not written while it cannot be read.")),
            Origin::Newer(v) => Some(format!("Notes Vault: {FILE} was written by a newer version of Notes Vault (format {v}, this one reads {VERSION}); it is used as far as it can be read, and changes to the settings are not saved.")),
            _ => None,
        }
    }
}

/// `settings.json` in one folder: loads it, and saves there what one frontend changed.
///
/// Several programs (the window, the terminal frontend, two of either) keep their settings
/// in the one file, each for as long as it runs. A save therefore never writes over what
/// another saved meanwhile: under a lock all of them take (`LOCK`), the file is read again,
/// what this store's frontend changed since its own last load or save is put into it
/// (`merge`), and the result takes the file's place whole (`fs::write_replacing`).
pub struct Store {
    dir: PathBuf,
    /// the settings as this store last read or wrote them (`Settings::to_json`): what a
    /// save is compared with to find what its frontend changed. `None` before the first of
    /// either: such a store's save replaces the file whole.
    view: Option<String>,
    /// the file held `view` when this store last looked: a save of the same writes nothing
    synced: bool,
    /// the file was not this store's to write when it last looked (it could not be read, or
    /// is of a later format): nothing was written, and `view` is what this store's frontend
    /// started from. A save of the same has nothing to say; any other looks again.
    held: bool,
}

/// (Without what it read of the file: that may hold a secret, on a system without a
/// password store, and is printed with nothing.)
impl std::fmt::Debug for Store {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Store").field("dir", &self.dir).field("read", &self.view.is_some()).field("synced", &self.synced).field("held", &self.held).finish()
    }
}

impl Store {
    pub fn at(dir: impl Into<PathBuf>) -> Store {
        Store { dir: dir.into(), view: None, synced: false, held: false }
    }

    /// The store in the app's data folder (`data_dir`).
    pub fn app() -> Option<Store> {
        data_dir().map(Store::at)
    }

    /// The settings of this folder: `settings.json`, or where it is not there yet, the
    /// settings eframe's `app.ron` holds (written to `settings.json` at once), or the
    /// defaults. Unknown and missing keys are no error. A damaged file is never silently
    /// replaced: it is kept aside first (`Origin::Damaged`), and where that fails, no save
    /// of this store replaces it until it could be (`save`). A file that cannot be read
    /// (`Origin::Unreadable`) or is of a later format (`Origin::Newer`) is left as it is.
    pub fn load(&mut self) -> (Settings, Origin) {
        let path = self.dir.join(FILE);
        let bytes = match read_bytes(&path) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let Some(map) = read_legacy(&self.dir.join(LEGACY)) else {
                    self.view = Some(Settings::default().to_json());
                    return (Settings::default(), Origin::Fresh);
                };
                let s = Settings::from_legacy(&map);
                self.view = Some(s.to_json());
                let _ = self.save(&s);
                return (s, Origin::Legacy);
            }
            Err(e) => {
                // what a later save changes of the defaults goes into the file as it is
                // then, once it can be read: never over what it holds unseen
                (self.view, self.held) = (Some(Settings::default().to_json()), true);
                return (Settings::default(), Origin::Unreadable(e.to_string()));
            }
        };
        let map = object(&bytes);
        if let Some((v, map)) = map.as_ref().and_then(|m| Some((newer(m)?, m))) {
            let (s, _) = Settings::from_json(map);
            (self.view, self.held) = (Some(s.to_json()), true);
            return (s, Origin::Newer(v));
        }
        let (s, keys) = match &map {
            Some(map) => Settings::from_json(map),
            None => (read_legacy(&self.dir.join(LEGACY)).map(|m| Settings::from_legacy(&m)).unwrap_or_default(), vec![]),
        };
        self.view = Some(s.to_json());
        if map.is_some() && keys.is_empty() {
            self.synced = true;
            return (s, Origin::File);
        }
        // (without the lock nothing is kept now: the save that would replace the file tries again)
        let kept = lock(&self.dir).and_then(|_lock| self.keep_aside(&bytes)).ok();
        (s, Origin::Damaged { kept, keys })
    }

    /// Save `s`: what it changes of the settings this store last loaded or saved is put
    /// into `settings.json` as it stands now, which keeps what other programs saved
    /// meanwhile (their vaults, tabs, layouts, bookmarks, preferences, and keys this
    /// version does not know). Where both changed the same value, this one stands. The
    /// whole of it happens under the lock of the folder and the file is replaced whole, so
    /// that no save is lost between two programs and a reader sees one whole file.
    ///
    /// `false` where nothing was written: the same settings as last time, or a file that
    /// holds the result already. An error, and nothing written (the next save tries again,
    /// and writes once it can): the file cannot be read now (as at the load,
    /// `Origin::Unreadable`, or since), it is of a later format (`Origin::Newer`; also where
    /// another program wrote such a file meanwhile), the lock cannot be had (another program
    /// holds it for too long, or the system refuses it: no file is replaced without it), or
    /// the file is damaged (as it was at the load, or since) and its bytes could not be kept
    /// aside: they stay where they are. So what was changed here and is not in the file is
    /// never told as saved.
    pub fn save(&mut self, s: &Settings) -> std::io::Result<bool> {
        self.save_within(s, LOCK_WAIT)?.ok_or_else(|| std::io::Error::new(std::io::ErrorKind::TimedOut, BUSY))
    }

    /// `save`, waiting for the lock for `wait` at most (not at all: it is tried once):
    /// `None`, and nothing read or written, where another program held it for all of that.
    /// For a caller that takes input meanwhile and looks again shortly
    /// (`crate::app::Core`): the save itself is the same one, under the same lock, and is
    /// never made without it.
    pub fn save_within(&mut self, s: &Settings, wait: std::time::Duration) -> std::io::Result<Option<bool>> {
        let text = s.to_json();
        if (self.synced || self.held) && self.view.as_ref() == Some(&text) {
            return Ok(Some(false));
        }
        std::fs::create_dir_all(&self.dir)?;
        let path = self.dir.join(FILE);
        let Some(_lock) = lock_within(&self.dir, wait)? else { return Ok(None) };
        let disk = match read_bytes(&path) {
            Ok(bytes) => Some(bytes),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => {
                self.held = true;
                return Err(std::io::Error::new(e.kind(), format!("{FILE} could not be read ({e}); it is left as it is")));
            }
        };
        let mut result = text.clone();
        if let Some(bytes) = &disk {
            let map = object(bytes);
            if let Some(v) = map.as_ref().and_then(newer) {
                self.held = true;
                return Err(std::io::Error::other(format!("{FILE} was written by a newer version of Notes Vault (format {v}, this one writes {VERSION}); it is left as it is")));
            }
            let theirs = map.map(|map| Settings::from_json(&map));
            if theirs.as_ref().is_none_or(|(_, bad)| !bad.is_empty()) {
                self.keep_aside(bytes)?;
            }
            // (a file of which nothing can be read has nothing to keep but its bytes)
            if let (Some(base), Some((theirs, _))) = (&self.view, theirs) {
                result = merged(base, &text, &theirs.to_json());
            }
        }
        let wrote = disk.as_deref() != Some(result.as_bytes());
        // a secret in it (the agent's key, a git sign-in, on a system without a password
        // store): the file is its owner's alone to read, from before the secret is in it
        if object(result.as_bytes()).is_some_and(|map| map.get("agent_key").and_then(Value::as_str).is_some_and(|key| !key.is_empty()) || map.get("git_secrets").and_then(Value::as_object).is_some_and(|kept| !kept.is_empty())) {
            owner_alone(&path)?;
        }
        if wrote {
            crate::fs::write_replacing(&path, result.as_bytes())?;
        }
        self.view = Some(text);
        (self.synced, self.held) = (true, false);
        Ok(Some(wrote))
    }

    /// Keep the bytes of a damaged `settings.json` beside it, under a name of `kept_names`
    /// that is free or holds these bytes already: nothing kept before is replaced. Only a
    /// regular file of that very name counts as holding them: a link there may lead to
    /// `settings.json` itself, whose bytes go with the save.
    fn keep_aside(&self, bytes: &[u8]) -> std::io::Result<PathBuf> {
        let mut last = None;
        for aside in kept_names(&self.dir) {
            let found = match read_own(&aside) {
                // (one that is there with the same in it: its owner's alone from now on, as
                // one that is made here is — it was kept before secrets were kept so)
                Ok(there) if there == bytes => owner_alone(&aside).map(|()| true),
                Ok(_) => Ok(false),
                // (for its owner alone, from before the first byte is in it: what is kept
                // aside may hold a secret, as the file it is of may)
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => crate::fs::write_new_private(&aside, bytes).map(|_| true),
                Err(e) => Err(e),
            };
            match found {
                Ok(true) => return Ok(aside),
                Ok(false) => {}
                Err(e) => last = Some(e),
            }
        }
        let why = last.map_or("every name for it is taken".to_string(), |e| e.to_string());
        Err(std::io::Error::other(format!("{FILE} is damaged and could not be kept aside ({why}); it is not replaced")))
    }
}

/// The names a damaged file is kept under: `settings.json.damaged`, then numbered ones.
fn kept_names(dir: &Path) -> impl Iterator<Item = PathBuf> {
    (0..KEPT).map(move |i| dir.join(if i == 0 { DAMAGED.to_string() } else { format!("{DAMAGED}.{i}") }))
}

/// The lock of the settings in `dir`, held until it is dropped: a file of its own beside
/// `settings.json` (which is replaced at each save, and so cannot carry a lock), locked as
/// the system locks files for programs that ask (`File::try_lock`: `flock`, `LockFileEx`).
/// It is never removed. Waited for for `wait` at most (not at all: tried once): `None`
/// where another program held it for all of that. An error where the lock file cannot be
/// opened or locked: either way, what needs the lock is not done. On a file system that has
/// no such locks at all (`lockless`) the file is handed back unlocked, and the save goes on.
fn lock_within(dir: &Path, wait: std::time::Duration) -> std::io::Result<Option<std::fs::File>> {
    Ok(lock_or_none(dir, wait)?.map(|(file, _)| file))
}

/// `lock_within`, and whether the lock is really held: not on a file system that has none
/// to give, where the file comes back unlocked.
fn lock_or_none(dir: &Path, wait: std::time::Duration) -> std::io::Result<Option<(std::fs::File, bool)>> {
    let file = open_lock(&dir.join(LOCK)).map_err(|e| std::io::Error::new(e.kind(), format!("the lock file of the settings could not be opened ({e})")))?;
    let start = std::time::Instant::now();
    loop {
        #[cfg(any(test, feature = "test-hooks"))]
        if crate::test_hooks::NO_LOCKS.get() {
            return Ok(Some((file, false)));
        }
        match file.try_lock() {
            Ok(()) => return Ok(Some((file, true))),
            Err(std::fs::TryLockError::WouldBlock) if start.elapsed() < wait => std::thread::sleep(std::time::Duration::from_millis(2)),
            Err(std::fs::TryLockError::WouldBlock) => return Ok(None),
            // ponytail: saved without the lock there, as before there was one. The file is
            // still replaced whole; only two programs that save in the same moment may lose
            // one's change. A lock of another kind (a lock file with an owner) if that matters.
            Err(std::fs::TryLockError::Error(e)) if lockless(&e) => return Ok(Some((file, false))),
            Err(std::fs::TryLockError::Error(e)) => return Err(std::io::Error::new(e.kind(), format!("the settings could not be locked ({e})"))),
        }
    }
}

/// The file system has no locks to give (some network and FUSE mounts): `ENOTSUP`, `ENOSYS`
/// and their like, `ENOLCK`, and what Windows says for a volume without `LockFileEx`.
fn lockless(e: &std::io::Error) -> bool {
    let no_locks: &[i32] = if cfg!(windows) {
        &[1, 50] // ERROR_INVALID_FUNCTION, ERROR_NOT_SUPPORTED
    } else if cfg!(target_os = "linux") {
        &[37] // ENOLCK
    } else {
        &[77] // ENOLCK (macOS, the BSDs)
    };
    e.kind() == std::io::ErrorKind::Unsupported || e.raw_os_error().is_some_and(|n| no_locks.contains(&n))
}

/// `lock_within`, waiting as a save does that cannot look again (`Store::save`): an error
/// where another program held the lock for all of `LOCK_WAIT`. Also taken by what else is
/// kept in the data folder and changed by reading it first (the sessions of the agent):
/// the running apps change such a file one after the other. As for the settings, a file
/// system without locks gives the file unlocked.
pub fn lock(dir: &Path) -> std::io::Result<std::fs::File> {
    lock_within(dir, LOCK_WAIT)?.ok_or_else(|| std::io::Error::new(std::io::ErrorKind::TimedOut, BUSY))
}

/// `lock`, for what must not be written at all unless no other running app writes it
/// meanwhile (what the agent is always allowed: a change read and written back by two at
/// once would bring back what one of them took away). An error on a file system that has
/// no locks to give: there nothing is written.
pub fn lock_held(dir: &Path) -> std::io::Result<std::fs::File> {
    match lock_or_none(dir, LOCK_WAIT)? {
        Some((file, true)) => Ok(file),
        Some((_, false)) => Err(std::io::Error::new(std::io::ErrorKind::Unsupported, "this file system gives no locks, so two running apps could not keep from writing over each other")),
        None => Err(std::io::Error::new(std::io::ErrorKind::TimedOut, BUSY)),
    }
}

/// Open the lock file, never waiting for it: a new one is made as a regular file (and only
/// where the name is free: nothing is followed or opened by the making), one that is there
/// is opened only if it is a regular file (`fs::open_regular`). A named pipe under the name
/// would let a plain open wait for a reader for ever, before the wait for the lock, which
/// has an end, has even begun; such a name is an error at once. The name can change hands
/// between the two tries, so they are made again a few times.
fn open_lock(path: &Path) -> std::io::Result<std::fs::File> {
    use std::io::ErrorKind::{AlreadyExists, NotFound};
    let mut last = None;
    for _ in 0..8 {
        match std::fs::OpenOptions::new().write(true).create_new(true).open(path) {
            Err(e) if e.kind() == AlreadyExists => {}
            done => return done,
        }
        match crate::fs::open_regular(path, std::fs::OpenOptions::new().write(true), true) {
            Err(e) if e.kind() == NotFound => last = Some(e),
            done => return done,
        }
    }
    Err(last.unwrap_or_else(|| NotFound.into()))
}

/// The bytes of the regular file of this very name: no link is followed.
fn read_own(path: &Path) -> std::io::Result<Vec<u8>> {
    use std::io::Read as _;
    let mut bytes = vec![];
    crate::fs::open_regular(path, std::fs::OpenOptions::new().read(true), false)?.read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// The JSON object these bytes are, if they are one.
/// The file at `path` is its owner's alone to read and write from now on; where there is
/// none yet, an empty one is made that way, for what is written into it to take its place
/// with those permissions (`fs::write_replacing` keeps them). Where the system has no such
/// permissions, nothing is done: there the key is in the password store, not in this file.
fn owner_alone(path: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::{OpenOptionsExt as _, PermissionsExt as _};
        match std::fs::metadata(path) {
            Ok(_) => std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(path)?;
            }
            Err(e) => return Err(e),
        }
    }
    let _ = path;
    Ok(())
}

fn object(bytes: &[u8]) -> Option<Map<String, Value>> {
    match serde_json::from_str(std::str::from_utf8(bytes).ok()?).ok()? {
        Value::Object(map) => Some(map),
        _ => None,
    }
}

/// The format of the settings in `map`, where it is a later one than this version's.
fn newer(map: &Map<String, Value>) -> Option<u64> {
    map.get("version").and_then(Value::as_u64).filter(|v| *v > VERSION)
}

/// `theirs` (the settings in the file now) with what `ours` changed of `base`, each the
/// text `Settings::to_json` gives.
fn merged(base: &str, ours: &str, theirs: &str) -> String {
    let map = |text: &str| object(text.as_bytes()).unwrap_or_default();
    let (base, ours, theirs) = (map(base), map(ours), map(theirs));
    // (the recent files are a list in an order that means something, and of a fixed length)
    let list = |m: &Map<String, Value>| m.get("recent").and_then(Value::as_array).cloned();
    let recent = match (list(&base), list(&ours), list(&theirs)) {
        (Some(b), Some(o), Some(t)) if o != b && t != b => Some(merge_recent(&b, &o, &t)),
        _ => None,
    };
    let mut all = merge(&base, &ours, theirs);
    if let Some(recent) = recent {
        all.insert("recent".into(), recent.into());
    }
    let mut text = serde_json::to_string_pretty(&Value::Object(all)).unwrap_or_default();
    text.push('\n');
    text
}

/// `theirs` with what `ours` changed of `base`, key by key. A key both changed: of two
/// objects (the sessions, the layouts) the entries are merged the same way, of two lists
/// (the vaults, the bookmarks) the items (`merge_list`), and of anything else ours stands.
fn merge(base: &Map<String, Value>, ours: &Map<String, Value>, mut theirs: Map<String, Value>) -> Map<String, Value> {
    let keys: std::collections::BTreeSet<&String> = base.keys().chain(ours.keys()).collect();
    for k in keys {
        let (b, o) = (base.get(k), ours.get(k));
        if o == b {
            continue;
        }
        let new = match (o, theirs.get(k)) {
            (o, t) if t == b => o.cloned(),
            (Some(Value::Object(o)), Some(Value::Object(t))) => Some(Value::Object(merge(b.and_then(Value::as_object).unwrap_or(&Map::new()), o, t.clone()))),
            (Some(Value::Array(o)), Some(Value::Array(t))) => Some(Value::Array(merge_list(b.and_then(Value::as_array).map_or(&[], Vec::as_slice), o, t))),
            (o, _) => o.cloned(),
        };
        match new {
            Some(v) => theirs.insert(k.clone(), v),
            None => theirs.remove(k),
        };
    }
    theirs
}

/// Our list in our order, without the items of `base` they removed, then the items they added.
fn merge_list(base: &[Value], ours: &[Value], theirs: &[Value]) -> Vec<Value> {
    let mut out: Vec<Value> = ours.iter().filter(|x| !base.contains(x) || theirs.contains(x)).cloned().collect();
    for x in theirs {
        if !base.contains(x) && !out.contains(x) {
            out.push(x.clone());
        }
    }
    out
}

/// The bytes of a regular file (`fs::open_regular`).
fn read_bytes(path: &Path) -> std::io::Result<Vec<u8>> {
    use std::io::Read as _;
    let mut bytes = vec![];
    crate::fs::open_regular(path, std::fs::OpenOptions::new().read(true), true)?.read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// The keys and values of eframe's `app.ron` (a RON map of text to text), as eframe reads it.
fn read_legacy(path: &Path) -> Option<HashMap<String, String>> {
    ron::from_str(&crate::fs::read_text(path).ok()?).ok()
}

/// `#rgb`, `#rgba`, `#rrggbb` or `#rrggbbaa`, as egui reads a colour (`Color32::from_hex`).
fn hex_color(s: &str) -> Option<[u8; 4]> {
    let digits = s.strip_prefix('#')?;
    if !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let n: Vec<u8> = digits.bytes().map(|b| (b as char).to_digit(16).unwrap() as u8).collect();
    let pair = |i: usize| n[i] << 4 | n[i + 1];
    match n.len() {
        3 | 4 => Some([n[0] * 17, n[1] * 17, n[2] * 17, n.get(3).map_or(255, |a| a * 17)]),
        6 => Some([pair(0), pair(2), pair(4), 255]),
        8 => Some([pair(0), pair(2), pair(4), pair(6)]),
        _ => None,
    }
}

fn hex_text([r, g, b, a]: [u8; 4]) -> String {
    format!("#{r:02x}{g:02x}{b:02x}{a:02x}")
}

impl Settings {
    /// The settings an earlier version kept in eframe's storage, read as it read them.
    pub fn from_legacy(map: &HashMap<String, String>) -> Settings {
        let get = |k: &str| map.get(k).cloned();
        let on = |k: &str| get(k).is_some_and(|v| v == "true");
        let not_off = |k: &str| get(k).is_none_or(|v| v == "true");
        let paths = |k: &str| -> Vec<PathBuf> { get(k).unwrap_or_default().lines().filter_map(text_path).collect() };
        Settings {
            vaults: paths("vaults"),
            vault: get("vault").and_then(|v| text_path(&v)),
            // (an earlier version kept them under the text of the path, whatever the path)
            sessions: map.iter().filter_map(|(k, v)| Some((text_path(k.strip_prefix("session:")?)?, v.clone()))).collect(),
            recent: paths("recent"),
            bookmarks: bookmarks_from(&get("bookmarks").unwrap_or_default()),
            workspaces: get("workspaces").and_then(|v| serde_json::from_str(&v).ok()).unwrap_or_default(),
            dark: not_off("dark"),
            theme: get("theme").and_then(|v| v.parse().ok()).unwrap_or(0),
            accent: get("accent").and_then(|v| hex_color(&v)),
            font_size: get("font").and_then(|v| v.parse().ok()).unwrap_or(16.0),
            readable: not_off("readable"),
            diff_split: on("diff_split"),
            git_suggest: false,
            source_mode: on("source"),
            reading: on("reading"),
            ribbon: not_off("ribbon"),
            template_folder: get("templates").unwrap_or_else(|| "Templates".into()),
            attachment_folder: get("attach").unwrap_or_default(),
            unique_folder: get("unique").unwrap_or_default(),
            snapshot_minutes: get("snap_minutes").and_then(|v| v.parse().ok()).unwrap_or(5),
            snapshot_days: get("snap_days").and_then(|v| v.parse().ok()).unwrap_or(7),
            smart_quotes: on("smart_quotes"),
            smart_dashes: on("smart_dashes"),
            text_replace: on("text_replace"),
            web_links: on("web_links"),
            doc_backlinks: on("doc_backlinks"),
            language: get("lang").and_then(|v| v.parse().ok()).unwrap_or(0),
            hotkeys: get("hotkeys").unwrap_or_default(),
            agent: Value::Null,
            agent_key: Default::default(),
            git_signins: BTreeMap::new(),
            git_secrets: BTreeMap::new(),
            vault_prefs: BTreeMap::new(),
            limits: crate::content::Limits::DEFAULT,
            unknown: Map::new(),
        }
    }

    /// The folder `which` of the vault kept under `vault`: its own, else the one named for
    /// every vault.
    pub fn vault_folder(&self, vault: &Path, which: VaultFolder) -> &str {
        let own = self.vault_prefs.get(vault);
        match which {
            VaultFolder::Template => own.and_then(|own| own.template_folder.as_deref()).unwrap_or(&self.template_folder),
            VaultFolder::Attachment => own.and_then(|own| own.attachment_folder.as_deref()).unwrap_or(&self.attachment_folder),
            VaultFolder::Unique => own.and_then(|own| own.unique_folder.as_deref()).unwrap_or(&self.unique_folder),
        }
    }

    /// The folder `which` of the vault kept under `vault` is `folder` from now on. Nothing
    /// is noted where it is that already (a vault that never had one of its own set goes
    /// on with what is named for every vault).
    pub fn set_vault_folder(&mut self, vault: &Path, which: VaultFolder, folder: &str) {
        if self.vault_folder(vault, which) == folder {
            return;
        }
        let own = self.vault_prefs.entry(vault.to_path_buf()).or_default();
        let slot = match which {
            VaultFolder::Template => &mut own.template_folder,
            VaultFolder::Attachment => &mut own.attachment_folder,
            VaultFolder::Unique => &mut own.unique_folder,
        };
        *slot = Some(folder.to_string());
    }

    /// The settings as `settings.json` holds them. Paths are written as the settings always
    /// wrote them (`path_text`): as they are, and exactly where their text would not give them back.
    pub fn to_json(&self) -> String {
        let paths = |ps: &[PathBuf]| Value::from(ps.iter().map(|p| path_text(p)).collect::<Vec<_>>());
        let mut m = self.unknown.clone();
        let mut put = |k: &str, v: Value| {
            m.insert(k.into(), v);
        };
        put("version", VERSION.into());
        put("vaults", paths(&self.vaults));
        put("vault", self.vault.as_deref().map_or(Value::Null, |v| path_text(v).into()));
        put("sessions", Value::Object(self.sessions.iter().map(|(k, v)| (path_text(k), Value::from(v.as_str()))).collect()));
        put("recent", paths(&self.recent));
        put("bookmarks", Value::from(self.bookmarks.iter().map(|(v, r)| Value::from(vec![path_text(v), rel_text(r)])).collect::<Vec<_>>()));
        put("workspaces", Value::Object(self.workspaces.iter().map(|(k, v)| (k.clone(), Value::from(v.as_str()))).collect()));
        put("dark", self.dark.into());
        put("theme", self.theme.into());
        put("accent", self.accent.map_or(Value::Null, |c| hex_text(c).into()));
        // (as the shortest text that gives back this f32, not its value as an f64)
        put("font_size", self.font_size.to_string().parse::<f64>().map_or(Value::Null, Value::from));
        put("readable", self.readable.into());
        put("diff_split", self.diff_split.into());
        put("git_suggest", self.git_suggest.into());
        put("source_mode", self.source_mode.into());
        put("reading", self.reading.into());
        put("ribbon", self.ribbon.into());
        put("template_folder", self.template_folder.as_str().into());
        put("attachment_folder", self.attachment_folder.as_str().into());
        put("unique_folder", self.unique_folder.as_str().into());
        put("snapshot_minutes", self.snapshot_minutes.into());
        put("snapshot_days", self.snapshot_days.into());
        put("smart_quotes", self.smart_quotes.into());
        put("smart_dashes", self.smart_dashes.into());
        put("text_replace", self.text_replace.into());
        put("web_links", self.web_links.into());
        put("doc_backlinks", self.doc_backlinks.into());
        put("language", self.language.into());
        put("hotkeys", self.hotkeys.as_str().into());
        put("agent", self.agent.clone());
        put("agent_key", self.agent_key.expose().into());
        put("git_signins", Value::Object(self.git_signins.iter().map(|(host, refused)| (host.clone(), Value::from(*refused))).collect()));
        put("git_secrets", Value::Object(self.git_secrets.iter().map(|(account, secret)| (account.clone(), Value::from(secret.expose()))).collect()));
        put("vault_prefs", Value::Object(self.vault_prefs.iter().filter(|(_, prefs)| **prefs != VaultPrefs::default()).map(|(vault, prefs)| (path_text(vault), prefs.to_value())).collect()));
        put("limits", Value::Object(crate::content::Limit::ALL.iter().map(|l| (l.key().to_string(), Value::from(self.limits.get(*l)))).collect()));
        let mut text = serde_json::to_string_pretty(&Value::Object(m)).unwrap_or_default();
        text.push('\n');
        text
    }

    /// The settings `to_json` wrote, and the keys whose values could not be read (those
    /// keep what could be read of them, else their defaults). Keys it does not know are kept.
    fn from_json(map: &Map<String, Value>) -> (Settings, Vec<String>) {
        let mut s = Settings::default();
        let mut bad = vec![];
        for (k, v) in map {
            let ok = match k.as_str() {
                "version" => v.is_u64(),
                "vaults" => list(v, &mut s.vaults, |e| text_path(e.as_str()?)),
                "recent" => list(v, &mut s.recent, |e| text_path(e.as_str()?)),
                "bookmarks" => list(v, &mut s.bookmarks, |e| match e.as_array()?.as_slice() {
                    [a, b] => Some((text_path(a.as_str()?)?, text_path(b.as_str()?)?)),
                    _ => None,
                }),
                "vault" => v.is_null() || set(&mut s.vault, v.as_str().and_then(text_path).map(Some)),
                "sessions" => entries(v, &mut s.sessions, |k, v| Some((text_path(k)?, v.as_str()?.to_string()))),
                "workspaces" => entries(v, &mut s.workspaces, |k, v| Some((k.to_string(), v.as_str()?.to_string()))),
                "accent" => v.is_null() || set(&mut s.accent, v.as_str().and_then(hex_color).map(Some)),
                "font_size" => set(&mut s.font_size, v.as_number().and_then(|n| n.to_string().parse().ok())),
                "theme" => set(&mut s.theme, v.as_u64().and_then(|n| n.try_into().ok())),
                "language" => set(&mut s.language, v.as_u64().and_then(|n| n.try_into().ok())),
                "snapshot_minutes" => set(&mut s.snapshot_minutes, v.as_u64().and_then(|n| n.try_into().ok())),
                "snapshot_days" => set(&mut s.snapshot_days, v.as_u64().and_then(|n| n.try_into().ok())),
                "template_folder" => set(&mut s.template_folder, v.as_str().map(str::to_string)),
                "attachment_folder" => set(&mut s.attachment_folder, v.as_str().map(str::to_string)),
                "unique_folder" => set(&mut s.unique_folder, v.as_str().map(str::to_string)),
                "hotkeys" => set(&mut s.hotkeys, v.as_str().map(str::to_string)),
                "agent" => set(&mut s.agent, (v.is_null() || v.is_object()).then(|| v.clone())),
                "agent_key" => set(&mut s.agent_key, v.as_str().map(crate::secrets::Secret::new)),
                "git_signins" => entries(v, &mut s.git_signins, |host, refused| Some((host.to_string(), refused.as_bool()?))),
                "git_secrets" => entries(v, &mut s.git_secrets, |account, secret| Some((account.to_string(), crate::secrets::Secret::new(secret.as_str()?)))),
                "vault_prefs" => entries(v, &mut s.vault_prefs, |vault, prefs| Some((text_path(vault)?, VaultPrefs::from_value(prefs)?))),
                // (each that is there and a number; the others keep their defaults)
                "limits" => v.as_object().is_some_and(|o| {
                    let mut all = true;
                    for l in crate::content::Limit::ALL {
                        if let Some(n) = o.get(l.key()) {
                            match n.as_u64().and_then(|n| u32::try_from(n).ok()) {
                                Some(n) => s.limits.set(l, n),
                                None => all = false,
                            }
                        }
                    }
                    all
                }),
                "dark" => set(&mut s.dark, v.as_bool()),
                "readable" => set(&mut s.readable, v.as_bool()),
                "diff_split" => set(&mut s.diff_split, v.as_bool()),
                "git_suggest" => set(&mut s.git_suggest, v.as_bool()),
                "source_mode" => set(&mut s.source_mode, v.as_bool()),
                "reading" => set(&mut s.reading, v.as_bool()),
                "ribbon" => set(&mut s.ribbon, v.as_bool()),
                "smart_quotes" => set(&mut s.smart_quotes, v.as_bool()),
                "smart_dashes" => set(&mut s.smart_dashes, v.as_bool()),
                "text_replace" => set(&mut s.text_replace, v.as_bool()),
                "web_links" => set(&mut s.web_links, v.as_bool()),
                "doc_backlinks" => set(&mut s.doc_backlinks, v.as_bool()),
                _ => {
                    s.unknown.insert(k.clone(), v.clone());
                    true
                }
            };
            if !ok {
                bad.push(k.clone());
            }
        }
        (s, bad)
    }
}

/// `v` in place of `to`; whether there was one.
fn set<T>(to: &mut T, v: Option<T>) -> bool {
    let some = v.is_some();
    if let Some(v) = v {
        *to = v;
    }
    some
}

/// The entries of the object `v` that `read` can read, into `to`; whether all of them could be.
fn entries<K: Ord, V>(v: &Value, to: &mut BTreeMap<K, V>, read: impl Fn(&str, &Value) -> Option<(K, V)>) -> bool {
    let Some(items) = v.as_object() else { return false };
    items.iter().fold(true, |all, (k, v)| match read(k, v) {
        Some((k, v)) => {
            to.insert(k, v);
            all
        }
        None => false,
    })
}

/// The entries of the array `v` that `read` can read, into `to`; whether all of them could be.
fn list<T>(v: &Value, to: &mut Vec<T>, read: impl Fn(&Value) -> Option<T>) -> bool {
    let Some(items) = v.as_array() else { return false };
    let before = to.len();
    to.extend(items.iter().filter_map(read));
    to.len() - before == items.len()
}

/// The recent files (the newest first) of two programs that both changed the list `base`:
/// what we opened or opened again since (the items at our front that are not in the order
/// `base` had them in) stays in front, then theirs as they have it, cut to `RECENT_MAX`.
/// What we took out (a list cleared, a file that is gone) stays out; with a full list of
/// ours nothing counts as taken out: its last items made room for newer ones.
fn merge_recent(base: &[Value], ours: &[Value], theirs: &[Value]) -> Vec<Value> {
    let in_base_order = |rest: &[Value]| {
        let mut base = base.iter();
        rest.iter().all(|x| base.any(|b| b == x))
    };
    let front = (0..=ours.len()).find(|&k| in_base_order(&ours[k..])).unwrap_or(ours.len());
    let front = &ours[..front];
    let removed = |x: &Value| ours.len() < RECENT_MAX && base.contains(x) && !ours.contains(x);
    let mut out = front.to_vec();
    out.extend(theirs.iter().filter(|x| !front.contains(x) && !removed(x)).cloned());
    out.truncate(RECENT_MAX);
    out
}

#[cfg(test)]
mod tests;
