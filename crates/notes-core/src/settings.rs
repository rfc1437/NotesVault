//! The settings both frontends share: the vaults, the open tabs of each, bookmarks, folders,
//! theme and the other preferences. They live in `settings.json` in the data folder of the
//! app, the folder the window's own state (`app.ron`, egui's memory, the window geometry)
//! and the recovery snapshots are in. JSON because the core reads and writes it already, a
//! person can read and mend it, and nested values (sessions, layouts) need no escaping of
//! their own. Read whole by each frontend at its start; a save puts what that frontend
//! changed into the file as it is then (`Store::save`), so two that run at once keep each
//! other's changes.
use crate::paths::{bookmarks_from, path_text, rel_text, text_path};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

/// The name of the app's data folder (`storage_dir`), the one eframe was given.
pub const APP_ID: &str = "NotesVault";
/// The name the app had before: its settings are taken over once (`adopt_old_name`).
pub const OLD_APP_ID: &str = "Notizen";
const FILE: &str = "settings.json";
/// The format of `settings.json` this version writes (its `version`). A file that names
/// another keeps its number; keys this version does not know are kept as they are.
const VERSION: u64 = 1;
/// What a `settings.json` that cannot be read as settings is kept as (`set_aside`).
const DAMAGED: &str = "settings.json.damaged";
/// The file of eframe's own storage, which held these settings before.
const LEGACY: &str = "app.ron";
/// How many recently opened files are kept (`Settings::recent`).
pub const RECENT_MAX: usize = 10;
/// The file the programs that save settings lock meanwhile (`lock`).
const LOCK: &str = "settings.json.lock";
/// How long a save waits for another program's save to end where it may keep its caller
/// (`Store::save`, and `lock`).
pub const LOCK_WAIT: std::time::Duration = std::time::Duration::from_secs(10);
/// How long a save waits that is made while the user works (`crate::app::Core`): about what
/// another program's save takes, so that two saves that meet are both made. One that finds
/// the lock held for longer has failed, and the next save tries again.
pub const LOCK_MOMENT: std::time::Duration = std::time::Duration::from_millis(100);
/// Why a save gave up that found the lock held by another program for all of its wait.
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
        std::env::home_dir().map(|p| {
            p.join("Library")
                .join("Application Support")
                .join(app_id.replace(|c: char| c.is_ascii_whitespace(), "-"))
        })
    } else if cfg!(target_os = "windows") {
        roaming_appdata().map(|p| p.join(app_id).join("data"))
    } else if cfg!(any(
        target_os = "linux",
        target_os = "dragonfly",
        target_os = "freebsd",
        target_os = "netbsd",
        target_os = "openbsd"
    )) {
        var("XDG_DATA_HOME")
            .filter(|p| p.is_absolute())
            .or_else(|| std::env::home_dir().map(|p| p.join(".local").join("share")))
            .map(|p| {
                p.join(
                    app_id
                        .to_lowercase()
                        .replace(|c: char| c.is_ascii_whitespace(), ""),
                )
            })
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
    use windows_sys::Win32::UI::Shell::{
        FOLDERID_RoamingAppData, KF_FLAG_DONT_VERIFY, SHGetKnownFolderPath,
    };
    let mut raw: *mut u16 = std::ptr::null_mut();
    // SAFETY: the shell allocates the path and writes its address to `raw`; no token (the
    // user of the process).
    let result = unsafe {
        SHGetKnownFolderPath(
            &FOLDERID_RoamingAppData,
            KF_FLAG_DONT_VERIFY as u32,
            std::ptr::null_mut(),
            &raw mut raw,
        )
    };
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

/// The folders the frontend named at its start (`name_data_dir`, `name_base`), for as long
/// as the program runs.
#[cfg(not(any(test, feature = "test-hooks")))]
static NAMED_DATA: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
#[cfg(not(any(test, feature = "test-hooks")))]
static NAMED_BASE: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// The data folder of the app is `dir` from now on (`data_dir`), whatever the system would
/// name: for a frontend on a system `storage_dir` knows no folder of, which is told its
/// folder by that system. Named once, at the start, before anything asks for the folder; a
/// second naming changes nothing. (In tests it is the folder of the test's thread:
/// `test_hooks::DATA_DIR`.)
pub fn name_data_dir(dir: PathBuf) {
    #[cfg(any(test, feature = "test-hooks"))]
    crate::test_hooks::DATA_DIR.set(Some(dir));
    #[cfg(not(any(test, feature = "test-hooks")))]
    let _ = NAMED_DATA.set(dir);
}

/// The data folder of the app: the one the frontend named (`name_data_dir`), else
/// `storage_dir(APP_ID)`. In tests, the folder the test named (`test_hooks::DATA_DIR`) or
/// one of the test run's own, removed at its end (`test_hooks::run_folder`): never the
/// developer's.
pub fn data_dir() -> Option<PathBuf> {
    #[cfg(any(test, feature = "test-hooks"))]
    {
        let named = crate::test_hooks::DATA_DIR.with_borrow(|d| d.clone());
        Some(named.unwrap_or_else(|| crate::test_hooks::run_folder("notesvault-test-data")))
    }
    #[cfg(not(any(test, feature = "test-hooks")))]
    NAMED_DATA.get().cloned().or_else(|| storage_dir(APP_ID))
}

/// The folder the vaults of this frontend live below is `dir` from now on, on a system that
/// may move it between two runs (the container of an app). A path below it is kept without
/// it and read back below the folder as it is named then (`below_base`, `on_base`): the
/// vaults, their tabs and settings, the recent files and the bookmarks are found where the
/// folder has moved to. By its real path (`vaults::real`), as vaults are kept by theirs.
/// Named once, at the start, before the settings are read; a second naming changes nothing.
/// Not named (the window, the terminal): every path is kept as it is. (In tests it is the
/// folder of the test's thread: `test_hooks::BASE_DIR`.)
pub fn name_base(dir: PathBuf) {
    let dir = crate::vaults::real(&dir).unwrap_or(dir);
    #[cfg(any(test, feature = "test-hooks"))]
    crate::test_hooks::BASE_DIR.set(Some(dir));
    #[cfg(not(any(test, feature = "test-hooks")))]
    let _ = NAMED_BASE.set(dir);
}

/// The folder `name_base` named, where one was.
fn base() -> Option<PathBuf> {
    #[cfg(any(test, feature = "test-hooks"))]
    return crate::test_hooks::BASE_DIR.with_borrow(|d| d.clone());
    #[cfg(not(any(test, feature = "test-hooks")))]
    NAMED_BASE.get().cloned()
}

/// The path `p` is kept as, outside the program: without the base folder where it is below
/// the one that was named (`name_base`), else as it is. Below it by its spelling, or by the
/// folder it is (`vaults::real`, as the base is named by): a vault opened by a link to the
/// base, or by another spelling of it, is below it all the same. What is gone cannot be
/// asked what it is, and is taken by its spelling. With no base named nothing is asked.
pub fn below_base(p: &Path) -> PathBuf {
    let Some(base) = base() else {
        return p.to_path_buf();
    };
    let below = |p: &Path| p.strip_prefix(&base).ok().map(Path::to_path_buf);
    below(p)
        .or_else(|| below(&crate::vaults::real(p).filter(|_| p.is_absolute())?))
        .unwrap_or_else(|| p.to_path_buf())
}

/// The path that was kept as `kept` (`below_base`): below the base folder as it is named
/// now where it names none of its own, else as it is.
fn on_base(kept: PathBuf) -> PathBuf {
    match base() {
        Some(base) if kept.is_relative() => base.join(kept),
        _ => kept,
    }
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
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct VaultPrefs {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub template_folder: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attachment_folder: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unique_folder: Option<String>,
    /// the host of the git remote the vault has a sign-in of its own kept for (as
    /// `Settings::git_signins` names hosts). Never what signs in. That sign-in is offered
    /// to this host alone, and before the one that is kept for the host (`git_signins`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub signin: Option<String>,
    /// the remote refused that sign-in when it was last offered
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub signin_refused: bool,
    /// what a later version keeps here
    #[serde(flatten)]
    unknown: Map<String, Value>,
}

impl VaultPrefs {
    /// The sign-in of its own is kept for `host` from now on (none: there is none any
    /// more), and was not refused yet.
    pub fn set_signin(&mut self, host: Option<String>) {
        (self.signin, self.signin_refused) = (host, false);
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
    pub const ALL: [VaultFolder; 3] = [
        VaultFolder::Template,
        VaultFolder::Attachment,
        VaultFolder::Unique,
    ];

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
            VaultFolder::Template => {
                "Notes in this folder are offered by “Insert template”. Placeholders: {{title}}, {{date}}, {{time}}."
            }
            VaultFolder::Attachment => {
                "Files dropped or pasted into a note are copied here. Empty = vault root folder."
            }
            VaultFolder::Unique => {
                "“Create new unique note” puts notes named by date and time here. Empty = vault root folder."
            }
        }
    }
}

/// How fast a trackpad scrolls where nothing else is set (`Settings::scroll_speed`), and
/// the least and the most it can be set to.
pub const SCROLL_SPEED: f32 = 1.5;
pub const SCROLL_SPEED_MIN: f32 = 0.5;
pub const SCROLL_SPEED_MAX: f32 = 4.0;

/// The shared settings, as plain values. What a frontend does not know (written by a later
/// version) is kept and written back as it was.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    version: u64,
    /// the vaults the app knows, and the one open last
    #[serde(with = "kept")]
    pub vaults: Vec<PathBuf>,
    #[serde(with = "kept")]
    pub vault: Option<PathBuf>,
    /// the open tabs of each vault (`Workspace::session` text); kept for vaults out of the list too
    #[serde(with = "kept")]
    pub sessions: BTreeMap<PathBuf, String>,
    /// recently opened files (absolute paths), the newest first
    #[serde(with = "kept")]
    pub recent: Vec<PathBuf>,
    /// (vault, file of the vault)
    #[serde(with = "kept")]
    pub bookmarks: Vec<(PathBuf, PathBuf)>,
    /// saved layouts by name
    pub workspaces: BTreeMap<String, String>,
    pub dark: bool,
    /// a theme of the list `md::THEMES`, and its accent colour (sRGB with alpha, not premultiplied)
    pub theme: usize,
    #[serde(with = "kept")]
    pub accent: Option<[u8; 4]>,
    #[serde(serialize_with = "short")]
    pub font_size: f32,
    /// how fast two fingers on a trackpad scroll, as a factor of what the system reports
    /// (`SCROLL_SPEED_MIN` to `SCROLL_SPEED_MAX`); used by the window on Linux alone, where
    /// the system leaves that to the program
    #[serde(serialize_with = "short")]
    pub scroll_speed: f32,
    pub readable: bool,
    /// the changes of a file (`workspace::Tab::Diff`) are shown side by side: what was
    /// beside what is. Else in one column.
    pub diff_split: bool,
    /// the remote of the open vault's repository is checked by itself, now and then, for
    /// what waits to be pulled (`crate::git::Host::check`): one setting for all vaults
    pub git_auto_fetch: bool,
    /// minutes between two of those checks (`Settings::git_fetch_every`)
    pub git_fetch_minutes: u32,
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
    /// the search engine searched with where none is named, by its name
    /// (`Settings::engine`); empty or unknown: the first of the list
    pub web_engine: String,
    /// the search engines of the user's own; empty: the ones the app knows
    /// (`crate::web::ENGINES`, `Settings::engines`)
    pub web_engines: Vec<crate::web::Engine>,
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
    #[serde(with = "kept")]
    pub agent_key: crate::secrets::Secret,
    /// the agent may search the web and open web pages (`crate::web`), where the frontend
    /// has a browser for it; off until the user switches it on
    pub agent_web: bool,
    /// where the browser of the agent's web tools is on Linux: Ladybird's `ladybird-driver`,
    /// the folder it is in, or the program `ladybird` beside it; empty: looked for by
    /// itself (`notes_web::ladybird::find_driver`)
    pub web_ladybird: String,
    /// where Obscura is for the agent's web tools on Linux: the program `obscura`, or the
    /// folder it is in; empty: looked for on `PATH` (`notes_web::obscura::find`)
    pub web_obscura: String,
    /// the browser of the agent's web tools on Linux that is used where both are found
    pub web_browser: crate::web::WebBrowser,
    /// the git remotes there is a sign-in kept for, by their hosts (with the port, where
    /// their address names one), each with whether the remote refused it when it was last
    /// offered. Never what signs in: that is the password store's, which cannot be asked
    /// what it keeps — this list is what the app knows it put there.
    pub git_signins: BTreeMap<String, bool>,
    /// what signs in at git remotes, on a system without a password store alone (as
    /// `agent_key`): by the account it would be kept under there
    #[serde(with = "kept")]
    pub git_secrets: BTreeMap<String, crate::secrets::Secret>,
    /// what is set for one vault alone, by the path its tabs are kept under (`sessions`);
    /// kept for vaults out of the list too
    #[serde(with = "kept")]
    pub vault_prefs: BTreeMap<PathBuf, VaultPrefs>,
    /// how much of a file that is no note is shown, and read by the agent and the scripts
    pub limits: crate::content::Limits,
    /// what a later version keeps here
    #[serde(flatten)]
    unknown: Map<String, Value>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            version: VERSION,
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
            scroll_speed: SCROLL_SPEED,
            readable: true,
            diff_split: false,
            git_auto_fetch: true,
            git_fetch_minutes: 5,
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
            web_engine: String::new(),
            web_engines: vec![],
            doc_backlinks: false,
            language: 0,
            hotkeys: String::new(),
            agent: Value::Null,
            agent_key: Default::default(),
            agent_web: false,
            web_ladybird: String::new(),
            web_obscura: String::new(),
            web_browser: crate::web::WebBrowser::Ladybird,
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
    /// the remote is checked by itself now and then (`Settings::git_auto_fetch`)
    GitAutoFetch(bool),
    /// minutes between two checks of the remote (1 to `FETCH_MINUTES_MAX`)
    GitFetchMinutes(u32),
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
    /// the search engine searched with where none is named, by its name (`web_engine`)
    WebEngine(String),
    /// the user's own list of search engines (`web_engines`; empty: the app's), and the
    /// name of the default one with it (`web_engine`: one that was renamed in it)
    WebEngines(Vec<crate::web::Engine>, String),
    /// where Ladybird is for the agent's web tools on Linux (`web_ladybird`; empty: looked
    /// for by itself): the browser is looked for again at once (`Core::web_setup`)
    WebLadybird(String),
    /// where Obscura is (`web_obscura`; empty: looked for by itself): as `WebLadybird`
    WebObscura(String),
    /// the browser used where both are found (`web_browser`): as `WebLadybird`
    WebBrowser(crate::web::WebBrowser),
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
    /// `settings.json` could not be read as settings: it is kept as `kept` (none: it could
    /// not be, and the next save replaces it), and the values come from `app.ron` where
    /// there is one, else the defaults
    Damaged { kept: Option<PathBuf> },
    /// `settings.json` could not be read at all: the defaults. A save says so for as long
    /// as that goes on, and writes nothing (`Store::save`)
    Unreadable(String),
}

impl Origin {
    /// What a person should be told about the settings at the start, if anything.
    pub fn warning(&self) -> Option<String> {
        match self {
            Origin::Damaged { kept } => {
                let kept = kept
                    .as_ref()
                    .map_or("it could not be kept aside".to_string(), |k| {
                        format!("it is kept as {}", k.display())
                    });
                Some(format!(
                    "Notes Vault: {FILE} could not be read; the settings of before or the defaults are used; {kept}."
                ))
            }
            Origin::Unreadable(e) => Some(format!(
                "Notes Vault: {FILE} could not be read ({e}); the defaults are used, and it is not written while it cannot be read."
            )),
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
    /// nothing is to be written for `view`: the file held it when this store last looked,
    /// or could not be read then
    synced: bool,
}

/// (Without what it read of the file: that may hold a secret, on a system without a
/// password store, and is printed with nothing.)
impl std::fmt::Debug for Store {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Store")
            .field("dir", &self.dir)
            .field("read", &self.view.is_some())
            .field("synced", &self.synced)
            .finish()
    }
}

impl Store {
    pub fn at(dir: impl Into<PathBuf>) -> Store {
        Store {
            dir: dir.into(),
            view: None,
            synced: false,
        }
    }

    /// The store in the app's data folder (`data_dir`).
    pub fn app() -> Option<Store> {
        data_dir().map(Store::at)
    }

    /// The settings of this folder: `settings.json`, or where it is not there yet, the
    /// settings eframe's `app.ron` holds (written to `settings.json` at once), or the
    /// defaults. Unknown and missing keys are no error. A file that is no settings (no
    /// JSON object, or a value of another kind than it is written as) is kept aside
    /// (`Origin::Damaged`); one that cannot be read at all is left as it is
    /// (`Origin::Unreadable`).
    pub fn load(&mut self) -> (Settings, Origin) {
        let path = self.dir.join(FILE);
        let legacy = |dir: &Path| read_legacy(&dir.join(LEGACY)).map(|m| Settings::from_legacy(&m));
        let (s, origin) = match read_bytes(&path) {
            Ok(bytes) => match Settings::from_json(&bytes) {
                Some(s) => {
                    self.synced = true;
                    (s, Origin::File)
                }
                None => (
                    legacy(&self.dir).unwrap_or_default(),
                    Origin::Damaged {
                        kept: set_aside(&path),
                    },
                ),
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => match legacy(&self.dir) {
                Some(s) => {
                    self.view = Some(s.to_json());
                    let _ = self.save(&s);
                    return (s, Origin::Legacy);
                }
                None => (Settings::default(), Origin::Fresh),
            },
            Err(e) => {
                self.synced = true;
                (Settings::default(), Origin::Unreadable(e.to_string()))
            }
        };
        self.view = Some(s.to_json());
        (s, origin)
    }

    /// Save `s`, waiting for another program's save for `LOCK_WAIT` at most (`save_within`).
    pub fn save(&mut self, s: &Settings) -> std::io::Result<bool> {
        self.save_within(s, LOCK_WAIT)
    }

    /// Save `s`: what it changes of the settings this store last loaded or saved is put
    /// into `settings.json` as it stands now, which keeps what other programs saved
    /// meanwhile (their vaults, tabs, layouts, bookmarks, preferences, and keys this
    /// version does not know). Where both changed the same value, this one stands. The
    /// whole of it happens under the lock of the folder and the file is replaced whole, so
    /// that no save is lost between two programs and a reader sees one whole file.
    ///
    /// `false` where nothing was written: the same settings as last time, or a file that
    /// holds the result already. An error, and nothing written (the next save tries again):
    /// the file cannot be read now, or another program held the lock for all of `wait`
    /// (`BUSY`). A file that is no settings is kept aside and replaced.
    pub fn save_within(
        &mut self,
        s: &Settings,
        wait: std::time::Duration,
    ) -> std::io::Result<bool> {
        let text = s.to_json();
        if self.synced && self.view.as_ref() == Some(&text) {
            return Ok(false);
        }
        std::fs::create_dir_all(&self.dir)?;
        let path = self.dir.join(FILE);
        let Some(_lock) = lock_or_none(&self.dir, wait)? else {
            return Err(std::io::Error::new(std::io::ErrorKind::TimedOut, BUSY));
        };
        let disk = match read_bytes(&path) {
            Ok(bytes) => Some(bytes),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => {
                return Err(std::io::Error::new(
                    e.kind(),
                    format!("{FILE} could not be read ({e}); it is left as it is"),
                ));
            }
        };
        let mut result = text.clone();
        if let Some(bytes) = &disk {
            match (&self.view, Settings::from_json(bytes)) {
                (Some(base), Some(theirs)) => result = merged(base, &text, &theirs.to_json()),
                (_, Some(_)) => {}
                (_, None) => drop(set_aside(&path)),
            }
        }
        let wrote = disk.as_deref() != Some(result.as_bytes());
        // a secret in it (the agent's key, a git sign-in, on a system without a password
        // store): the file is its owner's alone to read, from before the secret is in it
        if object(result.as_bytes()).is_some_and(|map| {
            map.get("agent_key")
                .and_then(Value::as_str)
                .is_some_and(|key| !key.is_empty())
                || map
                    .get("git_secrets")
                    .and_then(Value::as_object)
                    .is_some_and(|kept| !kept.is_empty())
        }) {
            owner_alone(&path)?;
        }
        if wrote {
            crate::fs::write_replacing(&path, result.as_bytes())?;
        }
        (self.view, self.synced) = (Some(text), true);
        Ok(wrote)
    }
}

/// Take a `settings.json` that is no settings out of the way: it is kept as
/// `settings.json.damaged` beside it, in the place of one kept there before. Where it is
/// now; none where it could not be moved. The copy is its owner's alone to read.
fn set_aside(path: &Path) -> Option<PathBuf> {
    let to = path.with_file_name(DAMAGED);
    // (it may hold a secret, whatever its permissions were: its owner's alone before it moves)
    owner_alone(path).ok()?;
    std::fs::rename(path, &to).ok().map(|()| to)
}

/// The lock of the settings in `dir`, held until it is dropped, and whether it is really
/// held: a file of its own beside `settings.json` (which is replaced at each save, and so
/// cannot carry a lock), locked as the system locks files for programs that ask
/// (`File::try_lock`: `flock`, `LockFileEx`). It is never removed. Waited for for `wait` at
/// most (not at all: tried once): `None` where another program held it for all of that.
fn lock_or_none(
    dir: &Path,
    wait: std::time::Duration,
) -> std::io::Result<Option<(std::fs::File, bool)>> {
    let file = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join(LOCK))
        .map_err(|e| {
            std::io::Error::new(
                e.kind(),
                format!("the lock file of the settings could not be opened ({e})"),
            )
        })?;
    let start = std::time::Instant::now();
    loop {
        #[cfg(any(test, feature = "test-hooks"))]
        if crate::test_hooks::NO_LOCKS.get() {
            return Ok(Some((file, false)));
        }
        match file.try_lock() {
            Ok(()) => return Ok(Some((file, true))),
            Err(std::fs::TryLockError::WouldBlock) if start.elapsed() < wait => {
                std::thread::sleep(std::time::Duration::from_millis(2))
            }
            Err(std::fs::TryLockError::WouldBlock) => return Ok(None),
            // ponytail: a file system that gives no locks (some network and FUSE mounts) is
            // saved to without one. The file is still replaced whole; only two programs
            // that save in the same moment may lose one's change.
            Err(std::fs::TryLockError::Error(_)) => return Ok(Some((file, false))),
        }
    }
}

/// The lock of the settings, waited for for `LOCK_WAIT`: an error where another program held
/// it for all of that. Also taken by what else is kept in the data folder and changed by
/// reading it first (the sessions of the agent): the running apps change such a file one
/// after the other. A file system without locks gives the file unlocked.
pub fn lock(dir: &Path) -> std::io::Result<std::fs::File> {
    lock_or_none(dir, LOCK_WAIT)?
        .map(|(file, _)| file)
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::TimedOut, BUSY))
}

/// `lock`, for what must not be written at all unless no other running app writes it
/// meanwhile (what the agent is always allowed: a change read and written back by two at
/// once would bring back what one of them took away). An error on a file system that has
/// no locks to give: there nothing is written.
pub fn lock_held(dir: &Path) -> std::io::Result<std::fs::File> {
    match lock_or_none(dir, LOCK_WAIT)? {
        Some((file, true)) => Ok(file),
        Some((_, false)) => Err(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            "this file system gives no locks, so two running apps could not keep from writing over each other",
        )),
        None => Err(std::io::Error::new(std::io::ErrorKind::TimedOut, BUSY)),
    }
}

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
                std::fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .mode(0o600)
                    .open(path)?;
            }
            Err(e) => return Err(e),
        }
    }
    let _ = path;
    Ok(())
}

/// The JSON object these bytes are, if they are one.
fn object(bytes: &[u8]) -> Option<Map<String, Value>> {
    match serde_json::from_str(std::str::from_utf8(bytes).ok()?).ok()? {
        Value::Object(map) => Some(map),
        _ => None,
    }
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
fn merge(
    base: &Map<String, Value>,
    ours: &Map<String, Value>,
    mut theirs: Map<String, Value>,
) -> Map<String, Value> {
    let keys: std::collections::BTreeSet<&String> = base.keys().chain(ours.keys()).collect();
    for k in keys {
        let (b, o) = (base.get(k), ours.get(k));
        if o == b {
            continue;
        }
        let new = match (o, theirs.get(k)) {
            (o, t) if t == b => o.cloned(),
            (Some(Value::Object(o)), Some(Value::Object(t))) => Some(Value::Object(merge(
                b.and_then(Value::as_object).unwrap_or(&Map::new()),
                o,
                t.clone(),
            ))),
            (Some(Value::Array(o)), Some(Value::Array(t))) => Some(Value::Array(merge_list(
                b.and_then(Value::as_array).map_or(&[], Vec::as_slice),
                o,
                t,
            ))),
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
    let mut out: Vec<Value> = ours
        .iter()
        .filter(|x| !base.contains(x) || theirs.contains(x))
        .cloned()
        .collect();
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
    crate::fs::open_regular(path, std::fs::OpenOptions::new().read(true), true)?
        .read_to_end(&mut bytes)?;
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
    let n: Vec<u8> = digits
        .bytes()
        .map(|b| (b as char).to_digit(16).unwrap() as u8)
        .collect();
    let pair = |i: usize| n[i] << 4 | n[i + 1];
    match n.len() {
        3 | 4 => Some([
            n[0] * 17,
            n[1] * 17,
            n[2] * 17,
            n.get(3).map_or(255, |a| a * 17),
        ]),
        6 => Some([pair(0), pair(2), pair(4), 255]),
        8 => Some([pair(0), pair(2), pair(4), pair(6)]),
        _ => None,
    }
}

fn hex_text([r, g, b, a]: [u8; 4]) -> String {
    format!("#{r:02x}{g:02x}{b:02x}{a:02x}")
}

/// The most minutes between two checks of the remote that can be set (`Pref::GitFetchMinutes`):
/// a day.
pub const FETCH_MINUTES_MAX: u32 = 1440;

impl Settings {
    /// How long between two checks of the remote (`git_fetch_minutes`): a minute at least,
    /// also where the file names fewer (written by hand).
    pub fn git_fetch_every(&self) -> std::time::Duration {
        std::time::Duration::from_secs(
            60 * u64::from(self.git_fetch_minutes.clamp(1, FETCH_MINUTES_MAX)),
        )
    }

    /// The settings an earlier version kept in eframe's storage, read as it read them.
    pub fn from_legacy(map: &HashMap<String, String>) -> Settings {
        let get = |k: &str| map.get(k).cloned();
        let on = |k: &str| get(k).is_some_and(|v| v == "true");
        let not_off = |k: &str| get(k).is_none_or(|v| v == "true");
        let paths = |k: &str| -> Vec<PathBuf> {
            get(k)
                .unwrap_or_default()
                .lines()
                .filter_map(text_path)
                .collect()
        };
        Settings {
            vaults: paths("vaults"),
            vault: get("vault").and_then(|v| text_path(&v)),
            // (an earlier version kept them under the text of the path, whatever the path)
            sessions: map
                .iter()
                .filter_map(|(k, v)| Some((text_path(k.strip_prefix("session:")?)?, v.clone())))
                .collect(),
            recent: paths("recent"),
            bookmarks: bookmarks_from(&get("bookmarks").unwrap_or_default()),
            workspaces: get("workspaces")
                .and_then(|v| serde_json::from_str(&v).ok())
                .unwrap_or_default(),
            dark: not_off("dark"),
            theme: get("theme").and_then(|v| v.parse().ok()).unwrap_or(0),
            accent: get("accent").and_then(|v| hex_color(&v)),
            font_size: get("font").and_then(|v| v.parse().ok()).unwrap_or(16.0),
            readable: not_off("readable"),
            diff_split: on("diff_split"),
            source_mode: on("source"),
            reading: on("reading"),
            ribbon: not_off("ribbon"),
            template_folder: get("templates").unwrap_or_else(|| "Templates".into()),
            attachment_folder: get("attach").unwrap_or_default(),
            unique_folder: get("unique").unwrap_or_default(),
            snapshot_minutes: get("snap_minutes")
                .and_then(|v| v.parse().ok())
                .unwrap_or(5),
            snapshot_days: get("snap_days").and_then(|v| v.parse().ok()).unwrap_or(7),
            smart_quotes: on("smart_quotes"),
            smart_dashes: on("smart_dashes"),
            text_replace: on("text_replace"),
            web_links: on("web_links"),
            doc_backlinks: on("doc_backlinks"),
            language: get("lang").and_then(|v| v.parse().ok()).unwrap_or(0),
            hotkeys: get("hotkeys").unwrap_or_default(),
            ..Settings::default()
        }
    }

    /// The folder `which` of the vault kept under `vault`: its own, else the one named for
    /// every vault.
    pub fn vault_folder(&self, vault: &Path, which: VaultFolder) -> &str {
        let own = self.vault_prefs.get(vault);
        match which {
            VaultFolder::Template => own
                .and_then(|own| own.template_folder.as_deref())
                .unwrap_or(&self.template_folder),
            VaultFolder::Attachment => own
                .and_then(|own| own.attachment_folder.as_deref())
                .unwrap_or(&self.attachment_folder),
            VaultFolder::Unique => own
                .and_then(|own| own.unique_folder.as_deref())
                .unwrap_or(&self.unique_folder),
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

    /// The settings as `settings.json` holds them, the keys in their order. Paths are
    /// written as the settings always wrote them (`path_text`): as they are, and exactly
    /// where their text would not give them back. Only where a base folder is named
    /// (`name_base`), a path below it is written without it.
    pub fn to_json(&self) -> String {
        let mut s = self.clone();
        s.vault_prefs
            .retain(|_, prefs| *prefs != VaultPrefs::default());
        // (by way of a `Value`, whose keys are in one order whatever wrote them)
        let mut text = serde_json::to_value(&s)
            .and_then(|v| serde_json::to_string_pretty(&v))
            .unwrap_or_default();
        text.push('\n');
        text
    }

    /// The settings `to_json` wrote. Keys it does not know are kept, missing ones have
    /// their defaults. None: no JSON object, or a value of another kind than it is written as.
    fn from_json(bytes: &[u8]) -> Option<Settings> {
        serde_json::from_value(Value::Object(object(bytes)?)).ok()
    }
}

/// How a value is written into `settings.json` where that is not how serde writes it: a
/// path as its text (`path_text`), a colour as hex, a secret as what it is.
trait Kept: Sized {
    type As: Serialize + serde::de::DeserializeOwned;
    fn keep(&self) -> Self::As;
    fn read(kept: Self::As) -> Option<Self>;
}

/// `#[serde(with = "kept")]`
mod kept {
    use super::Kept;
    use serde::{Deserialize as _, Serialize as _};

    pub fn serialize<T: Kept, S: serde::Serializer>(v: &T, s: S) -> Result<S::Ok, S::Error> {
        v.keep().serialize(s)
    }

    pub fn deserialize<'de, T: Kept, D: serde::Deserializer<'de>>(d: D) -> Result<T, D::Error> {
        T::read(T::As::deserialize(d)?)
            .ok_or_else(|| serde::de::Error::custom("a value that cannot be read"))
    }
}

impl Kept for PathBuf {
    type As = String;
    fn keep(&self) -> String {
        path_text(&below_base(self))
    }
    fn read(kept: String) -> Option<PathBuf> {
        text_path(&kept).map(on_base)
    }
}

/// A bookmark: the vault, and the file of the vault.
impl Kept for (PathBuf, PathBuf) {
    type As = (String, String);
    fn keep(&self) -> (String, String) {
        (self.0.keep(), rel_text(&self.1))
    }
    fn read((vault, rel): (String, String)) -> Option<Self> {
        Some((PathBuf::read(vault)?, text_path(&rel)?))
    }
}

impl Kept for [u8; 4] {
    type As = String;
    fn keep(&self) -> String {
        hex_text(*self)
    }
    fn read(kept: String) -> Option<Self> {
        hex_color(&kept)
    }
}

impl Kept for crate::secrets::Secret {
    type As = String;
    fn keep(&self) -> String {
        self.expose().to_string()
    }
    fn read(kept: String) -> Option<Self> {
        Some(crate::secrets::Secret::new(kept))
    }
}

/// (as serde writes them)
macro_rules! kept_as_is {
    ($($t:ty),*) => {$(
        impl Kept for $t {
            type As = $t;
            fn keep(&self) -> $t {
                self.clone()
            }
            fn read(kept: $t) -> Option<$t> {
                Some(kept)
            }
        }
    )*};
}
kept_as_is!(String, VaultPrefs);

impl<T: Kept> Kept for Option<T> {
    type As = Option<T::As>;
    fn keep(&self) -> Self::As {
        self.as_ref().map(T::keep)
    }
    fn read(kept: Self::As) -> Option<Self> {
        kept.map(T::read).map_or(Some(None), |v| v.map(Some))
    }
}

impl<T: Kept> Kept for Vec<T> {
    type As = Vec<T::As>;
    fn keep(&self) -> Self::As {
        self.iter().map(T::keep).collect()
    }
    fn read(kept: Self::As) -> Option<Self> {
        kept.into_iter().map(T::read).collect()
    }
}

impl<K: Kept<As = String> + Ord, V: Kept> Kept for BTreeMap<K, V> {
    type As = BTreeMap<String, V::As>;
    fn keep(&self) -> Self::As {
        self.iter().map(|(k, v)| (k.keep(), v.keep())).collect()
    }
    fn read(kept: Self::As) -> Option<Self> {
        kept.into_iter()
            .map(|(k, v)| Some((K::read(k)?, V::read(v)?)))
            .collect()
    }
}

/// The size of the font as the shortest text that gives back this f32, not its value as an f64.
fn short<S: serde::Serializer>(size: &f32, s: S) -> Result<S::Ok, S::Error> {
    s.serialize_f64(size.to_string().parse().unwrap_or(f64::from(*size)))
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
    let front = (0..=ours.len())
        .find(|&k| in_base_order(&ours[k..]))
        .unwrap_or(ours.len());
    let front = &ours[..front];
    let removed = |x: &Value| ours.len() < RECENT_MAX && base.contains(x) && !ours.contains(x);
    let mut out = front.to_vec();
    out.extend(
        theirs
            .iter()
            .filter(|x| !front.contains(x) && !removed(x))
            .cloned(),
    );
    out.truncate(RECENT_MAX);
    out
}

#[cfg(test)]
mod tests;
