//! Hooks for tests: failures a test injects into the file operations, and counters of work
//! done. Compiled for the tests of this crate, and with the feature `test-hooks` for the tests
//! of a frontend; never part of a release build. Each is per thread, as each test is.
use std::fs;
use std::path::{Path, PathBuf};

thread_local! {
    pub static MOVE_BACKEND: std::cell::Cell<Option<std::io::ErrorKind>> = const { std::cell::Cell::new(None) };
    pub static UNLINK_ACTION: std::cell::Cell<Option<fn(&Path) -> std::io::Result<()>>> = const { std::cell::Cell::new(None) };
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
    pub static OBSERVE_CLAIM: std::cell::Cell<Option<fn(&Path, &crate::stage::Claim)>> = const { std::cell::Cell::new(None) };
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
