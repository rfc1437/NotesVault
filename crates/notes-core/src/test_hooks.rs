//! Hooks for tests: failures a test injects into the file operations, and counters of work
//! done. Compiled for the tests of this crate, and with the feature `test-hooks` for the tests
//! of a frontend; never part of a release build. Each is per thread, as each test is.
use std::fs;
use std::path::{Path, PathBuf};

/// What removes a file in place of `fs::remove_file` (`UNLINK_ACTION`).
pub type Unlink = fn(&Path) -> std::io::Result<()>;
/// What is shown each stage folder recovery claims (`OBSERVE_CLAIM`).
pub type ClaimSeen = fn(&Path, &crate::stage::Claim);

thread_local! {
    pub static MOVE_BACKEND: std::cell::Cell<Option<std::io::ErrorKind>> = const { std::cell::Cell::new(None) };
    pub static UNLINK_ACTION: std::cell::Cell<Option<Unlink>> = const { std::cell::Cell::new(None) };
    pub static COPY_ATTEMPT: std::cell::Cell<Option<fn(&Path)>> = const { std::cell::Cell::new(None) };
    pub static MAX_COPY_READ: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    pub static COPY_BYTES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    pub static BEFORE_MOVE_UNLINK: std::cell::Cell<Option<fn(&Path)>> = const { std::cell::Cell::new(None) };
    pub static AFTER_MOVE_UNLINK: std::cell::Cell<Option<fn(&Path)>> = const { std::cell::Cell::new(None) };
    // Called with the new name once the copy of a copied move stands there, before the source goes.
    pub static AFTER_COPY_PLACED: std::cell::Cell<Option<fn(&Path)>> = const { std::cell::Cell::new(None) };
    // A file system that refuses to set the permissions of a copy.
    pub static DENY_COPY_MODE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    pub static SHORT_COPY: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
    pub static DENY_DRAFT_MOVE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    // How often the front matter of a text was read (`props::parse`).
    pub static YAML_PARSES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    pub static NOTE_VISITS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    // How often the vault was searched for the notes naming one without a link
    // (`Vault::unlinked_mentions`, where it is not known for that note and state).
    pub static MENTION_SCANS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    // How often the notes were searched for the lines of a query (`Vault::search_lines`, where
    // they are not known for that query and state).
    pub static LINE_SEARCHES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    // Rows of notes read for the index of Bases (`Vault::base_index`).
    pub static BASE_INDEX_ROWS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    // Cards examined to find the ends of arrows (`canvas::by_id`).
    pub static NODE_VISITS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    // Called with the final name once a new file's bytes are written, before it gets that name.
    pub static BEFORE_NEW_FILE: std::cell::Cell<Option<fn(&Path)>> = const { std::cell::Cell::new(None) };
    // The file system gives no locks (`settings::lock_within` finds it so).
    pub static NO_LOCKS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    // Called with the file a save of the vault is about to write (`Vault::write_checked`).
    pub static BEFORE_VAULT_WRITE: std::cell::Cell<Option<fn(&Path)>> = const { std::cell::Cell::new(None) };
    // The folder "Open Sandbox Vault" uses in a test, in place of the developer's own sandbox.
    pub static SANDBOX_DIR: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
    // The data folder of the app in a test (`settings::data_dir`), in place of one of the run's own.
    pub static DATA_DIR: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
    // The second `clock::unix_now` answers with (the time a snapshot is taken).
    pub static SNAP_SECOND: std::cell::Cell<Option<i64>> = const { std::cell::Cell::new(None) };
    // A system that refuses to watch a folder.
    pub static DENY_WATCH: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    pub static DENY_STAGE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    // One-shot external action after the last comparison, at the save or merge publication boundary.
    pub static AFTER_PUBLICATION: std::cell::Cell<Option<Box<dyn FnOnce()>>> = const { std::cell::Cell::new(None) };
    pub static AT_PUBLICATION: std::cell::Cell<Option<Box<dyn FnOnce()>>> = const { std::cell::Cell::new(None) };
    // Called with each stage folder recovery claims, and what came of it (`Vault::recover`).
    pub static OBSERVE_CLAIM: std::cell::Cell<Option<ClaimSeen>> = const { std::cell::Cell::new(None) };
    // Files that recovery cannot read, as with a disk that does not answer.
    pub static DENY_READ: std::cell::RefCell<Vec<PathBuf>> = const { std::cell::RefCell::new(Vec::new()) };
    // Called with the target of a merge just before its staged result takes its place.
    pub static BEFORE_MERGE_REPLACE: std::cell::Cell<Option<fn(&Path)>> = const { std::cell::Cell::new(None) };
    // Called with the trash entry a file is about to be moved to, and once it is there.
    pub static BEFORE_TRASH_MOVE: std::cell::Cell<Option<fn(&Path)>> = const { std::cell::Cell::new(None) };
    pub static AFTER_TRASH_MOVE: std::cell::Cell<Option<fn(&Path)>> = const { std::cell::Cell::new(None) };
    // Called with the vault's folder just before a file or folder is renamed, and right after.
    pub static BEFORE_RENAME: std::cell::Cell<Option<fn(&Path)>> = const { std::cell::Cell::new(None) };
    pub static AFTER_RENAME: std::cell::Cell<Option<fn(&Path)>> = const { std::cell::Cell::new(None) };
}

thread_local! {
    // The one moment of a test's thread (`still`).
    static STILL: std::time::Instant = std::time::Instant::now();
}

/// The moment a save is made at, and the moment its age is asked at, in a test: one and the
/// same for the whole test (`Vault::saved_now`, `Vault::saved_for`). So a file a test saved
/// was "just saved" (`vault::JUST_SAVED`) however long the machine took between two of its
/// lines, and is an old save exactly when the test moved its time back. No test's outcome
/// depends on how fast it ran.
pub fn still() -> std::time::Instant {
    STILL.with(|at| *at)
}

/// The folder a test makes its vaults in: the system's folder for temporary files, by its
/// real path (`vaults::real`). On a system where that folder stands behind a link or a short
/// name, a path made in it is then the path the files of the vault are read and written by
/// as well (`Vault::folder`), as it is for a vault in an ordinary folder, and a test can
/// name a draft or a copy by the path it made.
pub fn temp_dir() -> PathBuf {
    let temp = std::env::temp_dir();
    crate::vaults::real(&temp).unwrap_or(temp)
}

/// Held exclusively while a child process of a test lives (`spawn`, `output`), shared while
/// the lock of a stage folder is tried (`stage::claim`): one for the whole process, not per
/// thread. A child holds a copy of every file the process has open from its fork until its
/// exec has closed them, so a lock one test let go meanwhile still looks held
/// (`Claim::Live`) to that test's next claim, as if another program were running. Waiting
/// for the spawn is not enough: it returns once the child has begun its exec, and the copies
/// go a little later (measured: up to 9 ms for the test binary). When the child has ended,
/// they are gone.
pub static FORKS: std::sync::RwLock<()> = std::sync::RwLock::new(());

/// A child of a test, and the gate (`FORKS`) it holds until it is dropped.
pub struct Gated {
    pub child: std::process::Child,
    _gate: std::sync::RwLockWriteGuard<'static, ()>,
}

impl std::ops::Deref for Gated {
    type Target = std::process::Child;
    fn deref(&self) -> &std::process::Child {
        &self.child
    }
}

impl std::ops::DerefMut for Gated {
    fn deref_mut(&mut self) -> &mut std::process::Child {
        &mut self.child
    }
}

/// `cmd` started under the gate (`FORKS`), which stays shut until the `Gated` is dropped
/// (after `wait`): a test that starts a child does it through this or `output`.
pub fn spawn(cmd: &mut std::process::Command) -> std::io::Result<Gated> {
    let gate = FORKS.write().unwrap_or_else(std::sync::PoisonError::into_inner);
    Ok(Gated { child: cmd.spawn()?, _gate: gate })
}

/// `cmd` run to its end under the gate, its output kept (as `Command::output`).
pub fn output(cmd: &mut std::process::Command) -> std::io::Result<std::process::Output> {
    use std::process::Stdio;
    let Gated { child, _gate } = spawn(cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()))?;
    child.wait_with_output()
}

/// Names the data folder for a test binary run as the other program of `Peer` (`settings_peer`).
pub const SETTINGS_PEER: &str = "NV_SETTINGS_PEER";
const PEER_READY: &str = "peer-ready";
const PEER_RELEASE: &str = "peer-release";
const PEER_WRITE: &str = "peer-write";

/// Another program that is saving the settings in a data folder, for a test of what this one
/// does meanwhile: a process of its own (this test binary run again, as `Peer::hold` starts
/// it) that holds the lock of the settings as a save holds it (`settings::lock`: the real
/// lock on the regular lock file), for as long as the test says. Before it lets go it writes
/// what the test gave it into `settings.json`, as the save it stands for would: what this
/// program saves afterwards has to keep that.
///
/// Each test binary that uses `Peer` has one test that only calls this; run as a test of its
/// own (no `SETTINGS_PEER`) it does nothing.
pub fn settings_peer() {
    let Some(dir) = std::env::var_os(SETTINGS_PEER).map(PathBuf::from) else { return };
    fs::create_dir_all(&dir).unwrap();
    let lock = crate::settings::lock(&dir).expect("the other program has the lock");
    fs::write(dir.join(PEER_READY), "").unwrap();
    let start = std::time::Instant::now();
    while !dir.join(PEER_RELEASE).exists() {
        // (a test that never lets go has failed: the lock is not held for ever)
        assert!(start.elapsed() < std::time::Duration::from_secs(120), "never told to let go");
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    if let Ok(changes) = fs::read_to_string(dir.join(PEER_WRITE)) {
        let object = |text: &str| serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(text).unwrap();
        let file = dir.join("settings.json");
        let mut all = fs::read_to_string(&file).map(|t| object(&t)).unwrap_or_default();
        all.extend(object(&changes));
        crate::fs::write_replacing(&file, serde_json::to_string_pretty(&all).unwrap().as_bytes()).unwrap();
    }
    drop(lock);
}

/// The other program (`settings_peer`) while it holds the lock of the settings in `dir`.
pub struct Peer {
    child: Option<std::process::Child>,
    dir: PathBuf,
}

impl Peer {
    /// Start it, and return once it holds the lock. `test`: the test of this binary that
    /// calls `settings_peer`, by its full name.
    pub fn hold(dir: &Path, test: &str) -> Peer {
        fs::create_dir_all(dir).unwrap();
        for f in [PEER_READY, PEER_RELEASE, PEER_WRITE] {
            let _ = fs::remove_file(dir.join(f));
        }
        let mut cmd = std::process::Command::new(std::env::current_exe().unwrap());
        cmd.args(["--exact", test, "--test-threads=1"]).env(SETTINGS_PEER, dir).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
        // under the gate of the forks until its exec is through (it is, once it has the lock):
        // not for as long as it lives, which is while this program saves beside it
        let gate = FORKS.write().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut child = cmd.spawn().unwrap();
        let start = std::time::Instant::now();
        while !dir.join(PEER_READY).exists() {
            assert!(child.try_wait().unwrap().is_none(), "the other program ended before it had the lock: is “{test}” the test that calls `settings_peer`?");
            assert!(start.elapsed() < std::time::Duration::from_secs(60), "the other program did not get the lock");
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        drop(gate);
        Peer { child: Some(child), dir: dir.to_path_buf() }
    }

    /// Whether the other program still runs (and so still holds the lock).
    pub fn holds(&mut self) -> bool {
        self.child.as_mut().is_some_and(|c| c.try_wait().unwrap().is_none())
    }

    /// The other program writes `changes` (a JSON object: keys of `settings.json` and their
    /// new values; empty: nothing) under its lock, lets go of the lock and ends; returns
    /// once it has.
    pub fn release(mut self, changes: &str) {
        if !changes.is_empty() {
            fs::write(self.dir.join(PEER_WRITE), changes).unwrap();
        }
        self.end();
    }

    fn end(&mut self) {
        let Some(mut child) = self.child.take() else { return };
        let told = fs::write(self.dir.join(PEER_RELEASE), "");
        if told.is_err() {
            let _ = child.kill(); // (its folder is gone: it is not left holding on for two minutes)
        }
        let status = child.wait();
        for f in [PEER_READY, PEER_RELEASE, PEER_WRITE] {
            let _ = fs::remove_file(self.dir.join(f));
        }
        if !std::thread::panicking() {
            assert!(told.is_ok() && status.is_ok_and(|s| s.success()), "the other program failed");
        }
    }
}

impl Drop for Peer {
    fn drop(&mut self) {
        self.end();
    }
}

/// The record in a stage folder that says it is ours (`stage::Stage`), and the first line of
/// the record an earlier version wrote: tests lay out folders as that version left them.
pub const OWNER: &str = crate::stage::OWNER;
pub const STAGE_RECORD_TEXT: &[u8] = crate::stage::STAGE_RECORD_TEXT;

pub fn remove_move_source(path: &Path) -> std::io::Result<()> {
    UNLINK_ACTION.take().unwrap_or(|p| fs::remove_file(p))(path)
}

pub fn observe_copy_read(bytes: usize) {
    COPY_BYTES.set(COPY_BYTES.get() + bytes);
    MAX_COPY_READ.set(MAX_COPY_READ.get().max(bytes));
}

pub struct MeasuredRead(pub fs::File);

impl std::io::Read for MeasuredRead {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        let bytes = self.0.read(buffer)?;
        observe_copy_read(bytes);
        Ok(bytes)
    }
}
