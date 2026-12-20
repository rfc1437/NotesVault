//! Hooks for tests: failures a test injects into the file operations, and counters of work
//! done. Compiled for the tests of this crate, and with the feature `test-hooks` for the tests
//! of a frontend; never part of a release build. Each is per thread, as each test is.
use std::fs;
use std::path::{Path, PathBuf};

thread_local! {
    pub static MOVE_BACKEND: std::cell::Cell<Option<std::io::ErrorKind>> = const { std::cell::Cell::new(None) };
    pub static COPY_ATTEMPT: std::cell::Cell<Option<fn(&Path)>> = const { std::cell::Cell::new(None) };
    pub static MAX_COPY_READ: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    pub static COPY_BYTES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    // A file system that refuses to set the permissions of a copy.
    pub static DENY_COPY_MODE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    pub static SHORT_COPY: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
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
    // The work PERFPLAN.md (step 0) counts, so that a guard counts work instead of timing it.
    // Files read, looked at (their metadata) and written by this thread: each read or write
    // of `crate::fs` counts once, whatever calls it makes inside, and so do the other places
    // a frame of a frontend can reach (`bump` at each; the window marks its own). A frame
    // must make none (PERFPLAN R1).
    pub static FILE_READS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    pub static FILE_STATS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    pub static FILE_WRITES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    // Passes over every note (or every row of the index of Bases) of the vault: a search, the
    // unlinked mentions, the tags and their names, the properties a base can show. Once per
    // change of the vault, never per frame or keystroke (PERFPLAN R2).
    pub static VAULT_SCANS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    // Notes searched one by one for a query, or for the name of the note whose unlinked
    // mentions are shown, where a kept result is brought up to date with the notes changed
    // (`vault::Found::update`, `Vault::unlinked_mentions`): a search of the whole vault counts
    // as a vault scan, not here.
    pub static NOTES_SEARCHED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    // Results of the search panel drawn by the window (a note found, with its lines).
    pub static SEARCH_ROWS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    // Notes searched for the lines that link to another (`Vault::link_lines`).
    pub static LINK_LINES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    // Views of a base computed (`bases::run`), and bases read from their YAML (`Base::parse`).
    pub static BASE_RUNS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    pub static BASE_PARSES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    // Covers of cards found (`table::cover`, a row each), and pins of a map view (`map::pins`).
    pub static CARD_COVERS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    pub static MAP_PINS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    // Top-level blocks of a note laid out and drawn by a frontend (the window's `md::render`).
    pub static BLOCKS_DRAWN: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    // Mermaid charts parsed and laid out by the window (`mermaid::draw`).
    pub static CHART_LAYOUTS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    // Notes highlighted for the source editor by the window (`md::highlight`), and lists of
    // the quick switcher and its kin ranked (`command::candidates`).
    pub static HIGHLIGHTS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    pub static RANKINGS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    // SVG pictures rasterised on this thread (`svg::raster`: on a thread of the pool, so the
    // window's thread counts none), and the rasters begun from this thread for a thread of
    // the pool (`svg::Svgs`, counted where they are begun).
    pub static SVG_RASTERS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    pub static SVG_JOBS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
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
    // The folder paths are kept relative to in a test (`settings::name_base`); none: none is named.
    pub static BASE_DIR: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
    // The second `clock::unix_now` answers with (the time a snapshot is taken).
    pub static SNAP_SECOND: std::cell::Cell<Option<i64>> = const { std::cell::Cell::new(None) };
    // A system that refuses to watch a folder.
    pub static DENY_WATCH: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    // A disk that takes no save (`vault::write`).
    pub static DENY_SAVE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    // Called with the target of a merge just before the merged text takes its place.
    pub static BEFORE_MERGE_REPLACE: std::cell::Cell<Option<fn(&Path)>> = const { std::cell::Cell::new(None) };
    // Called with the trash entry a file is about to be moved to, and once it is there.
    pub static BEFORE_TRASH_MOVE: std::cell::Cell<Option<fn(&Path)>> = const { std::cell::Cell::new(None) };
    pub static AFTER_TRASH_MOVE: std::cell::Cell<Option<fn(&Path)>> = const { std::cell::Cell::new(None) };
    // How many of the links a rename rewrote a frame writes (`Vault::save_relinks`), in place
    // of its time budget; none: the time budget, as in the app (the benchmark).
    pub static RELINKS_PER_TICK: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(Some(4)) };
    // How many of the tools the agent's model called a frame answers at most (`notes_agent`'s
    // `Agent::take_in`), in place of the app's number (its time budget applies as well); none:
    // the app's number.
    pub static TOOLS_PER_TICK: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(Some(4)) };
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

/// The folder of this test process's own: made for it alone in the folder for temporary
/// files (`temp_dir`), under a name of its process and a random part that nothing had
/// (an exclusive create, tried again under another name where one was there), its owner's
/// alone. Removed when the process ends, as the test harness ends it (whether its tests
/// passed or not). Every folder of a test (`TestDir`) and of the run (`run_folder`) is
/// made in it: nothing that was there before is ever removed.
fn own_folder() -> &'static Path {
    static OWN: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    // (at the exit other threads may run still: nothing here waits for them, or unwinds out
    // of a C function)
    extern "C" fn remove_own() {
        if let Some(dir) = OWN.get()
            && let Err(e) = remove_tree(dir)
        {
            eprintln!(
                "the folder of the test run {} could not be removed: {e}",
                dir.display()
            );
        }
    }
    OWN.get_or_init(|| {
        let temp = temp_dir();
        loop {
            use std::hash::{BuildHasher, Hasher};
            let random = std::collections::hash_map::RandomState::new()
                .build_hasher()
                .finish();
            let dir = temp.join(format!("nv-test-{}-{random:016x}", std::process::id()));
            match make_own(&dir) {
                Ok(()) => {
                    // SAFETY: `remove_own` is a function without arguments that neither
                    // unwinds nor returns anything, as `atexit` asks.
                    unsafe { libc::atexit(remove_own) };
                    return dir;
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(e) => panic!("no folder of the test run in {}: {e}", temp.display()),
            }
        }
    })
}

/// The folder `dir` made, and only where nothing is there yet (`AlreadyExists` else); its
/// owner's alone.
fn make_own(dir: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    let make = {
        let mut make = fs::DirBuilder::new();
        std::os::unix::fs::DirBuilderExt::mode(&mut make, 0o700);
        make
    };
    #[cfg(not(unix))]
    let make = fs::DirBuilder::new();
    make.create(dir)
}

/// A folder of one test's own, in the folder of the test process (`own_folder`): made
/// there by it alone, empty (a name taken by another test of the process gets a number),
/// and removed with all that is in it when it is dropped — when the test ends, whether it
/// passed or failed. A removal that fails fails the test, saying which folder (not where
/// the test failed already). Read as the path it is.
#[derive(Debug)]
pub struct TestDir(PathBuf);

impl TestDir {
    pub fn new(name: &str) -> TestDir {
        let own = own_folder();
        for n in 1.. {
            let dir = if n == 1 {
                own.join(name)
            } else {
                own.join(format!("{name}-{n}"))
            };
            match make_own(&dir) {
                Ok(()) => return TestDir(dir),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(e) => panic!("no folder {} for the test: {e}", dir.display()),
            }
        }
        unreachable!()
    }

    /// As `new`, not there yet: the test makes it (the name is its own all the same).
    pub fn named(name: &str) -> TestDir {
        let dir = TestDir::new(name);
        fs::remove_dir(&dir.0).unwrap();
        dir
    }

    /// The folder, for a guard of the test's own that removes it in this one's place (it is
    /// not removed when this is given up); still in the folder of the test process, which
    /// goes at its end in any case.
    pub fn handed_over(self) -> PathBuf {
        let this = std::mem::ManuallyDrop::new(self);
        this.0.clone()
    }
}

// (as a `PathBuf`: `clone` gives the path)
impl std::ops::Deref for TestDir {
    type Target = PathBuf;
    fn deref(&self) -> &PathBuf {
        &self.0
    }
}

impl AsRef<Path> for TestDir {
    fn as_ref(&self) -> &Path {
        &self.0
    }
}

impl Drop for TestDir {
    fn drop(&mut self) {
        removed(&self.0);
    }
}

/// Set for a program of a test build that a test starts and looks into after it ended (the
/// app, in a folder of the test's own for temporary files): its run folders (`run_folder`)
/// are where the test looks for them, `{name}-{pid}` in the folder for temporary files the
/// test gave it, neither made nor removed by the program: the test's, in its folder.
pub const KEEP_RUN_FOLDERS: &str = "NV_KEEP_RUN_FOLDERS";

/// A folder for what the test process needs as long as it runs (made once, for all its
/// tests), in the folder of the process (`own_folder`): made where it is not there yet, and
/// gone with that folder when the process ends. (Where `KEEP_RUN_FOLDERS` is set, the
/// folder the test laid out for it instead.)
pub fn run_folder(name: &str) -> PathBuf {
    if std::env::var_os(KEEP_RUN_FOLDERS).is_some() {
        return temp_dir().join(format!("{name}-{}", std::process::id()));
    }
    let dir = own_folder().join(name);
    // (in the process's own folder: whatever is there is the process's)
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// A shell script at `path` that can be run (`#!/bin/sh`, then `script`), written by a
/// process of its own. Written here, the file would be open for writing in this process for
/// a moment, and a program another test thread starts in that moment holds it so until it
/// runs: running the script then fails with "Text file busy" (`ETXTBSY`).
#[cfg(unix)]
pub fn program(path: &Path, script: &str) -> PathBuf {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let mut child = Command::new("/bin/sh")
        .args(["-c", "cat > \"$1\" && chmod 755 \"$1\"", "sh"])
        .arg(path)
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    input
        .write_all(format!("#!/bin/sh\n{script}\n").as_bytes())
        .unwrap();
    drop(input);
    assert!(
        child.wait().unwrap().success(),
        "{} not written",
        path.display()
    );
    path.to_path_buf()
}

/// `dir` removed with all that is in it, folders a test made read-only too (made writable
/// first); fine where it is not there. What stands there in place of a folder (a file, a
/// link: a test may have put one where a folder would go) is removed as it is.
pub fn remove_tree(dir: &Path) -> std::io::Result<()> {
    fn writable(at: &Path) {
        let Ok(meta) = fs::symlink_metadata(at) else {
            return;
        };
        // (a folder needs to be writable on every system to lose its entries; a file on
        // Windows, too, to be removed)
        #[cfg(unix)]
        if meta.is_dir() {
            use std::os::unix::fs::PermissionsExt;
            let mut perms = meta.permissions();
            perms.set_mode(perms.mode() | 0o700);
            let _ = fs::set_permissions(at, perms);
        }
        #[cfg(not(unix))]
        if meta.permissions().readonly() {
            let mut perms = meta.permissions();
            #[expect(
                clippy::permissions_set_readonly_false,
                reason = "not built for Unix, where this would make the file writable for all"
            )]
            perms.set_readonly(false);
            let _ = fs::set_permissions(at, perms);
        }
        if meta.is_dir() {
            for entry in fs::read_dir(at).into_iter().flatten().flatten() {
                writable(&entry.path());
            }
        }
    }
    match fs::symlink_metadata(dir) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Ok(meta) if !meta.is_dir() => return fs::remove_file(dir),
        _ => {}
    }
    match fs::remove_dir_all(dir) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(_) => {
            writable(dir);
            match fs::remove_dir_all(dir) {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
                done => done,
            }
        }
        Ok(()) => Ok(()),
    }
}

/// `remove_tree` for a guard of a test, as it is dropped: a removal that fails fails the
/// test, saying which folder — but not a test that failed already (no second panic while
/// it unwinds; it is said on stderr then).
pub fn removed(dir: &Path) {
    if let Err(e) = remove_tree(dir) {
        if std::thread::panicking() {
            eprintln!("{} could not be removed: {e}", dir.display());
        } else {
            panic!("{} could not be removed: {e}", dir.display());
        }
    }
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
    let Some(dir) = std::env::var_os(SETTINGS_PEER).map(PathBuf::from) else {
        return;
    };
    fs::create_dir_all(&dir).unwrap();
    let lock = crate::settings::lock(&dir).expect("the other program has the lock");
    fs::write(dir.join(PEER_READY), "").unwrap();
    let start = std::time::Instant::now();
    while !dir.join(PEER_RELEASE).exists() {
        // (a test that never lets go has failed: the lock is not held for ever)
        assert!(
            start.elapsed() < std::time::Duration::from_secs(120),
            "never told to let go"
        );
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    if let Ok(changes) = fs::read_to_string(dir.join(PEER_WRITE)) {
        let object = |text: &str| {
            serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(text).unwrap()
        };
        let file = dir.join("settings.json");
        let mut all = fs::read_to_string(&file)
            .map(|t| object(&t))
            .unwrap_or_default();
        all.extend(object(&changes));
        crate::fs::write_replacing(
            &file,
            serde_json::to_string_pretty(&all).unwrap().as_bytes(),
        )
        .unwrap();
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
        cmd.args(["--exact", test, "--test-threads=1"])
            .env(SETTINGS_PEER, dir)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        let mut child = cmd.spawn().unwrap();
        let start = std::time::Instant::now();
        while !dir.join(PEER_READY).exists() {
            assert!(
                child.try_wait().unwrap().is_none(),
                "the other program ended before it had the lock: is “{test}” the test that calls `settings_peer`?"
            );
            assert!(
                start.elapsed() < std::time::Duration::from_secs(60),
                "the other program did not get the lock"
            );
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        Peer {
            child: Some(child),
            dir: dir.to_path_buf(),
        }
    }

    /// Whether the other program still runs (and so still holds the lock).
    pub fn holds(&mut self) -> bool {
        self.child
            .as_mut()
            .is_some_and(|c| c.try_wait().unwrap().is_none())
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
        let Some(mut child) = self.child.take() else {
            return;
        };
        let told = fs::write(self.dir.join(PEER_RELEASE), "");
        if told.is_err() {
            let _ = child.kill(); // (its folder is gone: it is not left holding on for two minutes)
        }
        let status = child.wait();
        for f in [PEER_READY, PEER_RELEASE, PEER_WRITE] {
            let _ = fs::remove_file(self.dir.join(f));
        }
        if !std::thread::panicking() {
            assert!(
                told.is_ok() && status.is_ok_and(|s| s.success()),
                "the other program failed"
            );
        }
    }
}

impl Drop for Peer {
    fn drop(&mut self) {
        self.end();
    }
}

/// One more of the work `counter` counts (`FILE_READS`, `VAULT_SCANS`, …).
pub fn bump(counter: &'static std::thread::LocalKey<std::cell::Cell<usize>>) {
    counter.with(|n| n.set(n.get() + 1));
}

/// What the counters of PERFPLAN.md (step 0) stand at, to compare with a later reading.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Work {
    pub reads: usize,
    pub stats: usize,
    pub writes: usize,
    pub vault_scans: usize,
    pub link_lines: usize,
    pub base_runs: usize,
    pub base_parses: usize,
    pub blocks: usize,
    pub chart_layouts: usize,
    pub svg_rasters: usize,
    pub svg_jobs: usize,
    pub notes_searched: usize,
    pub search_rows: usize,
}

impl Work {
    /// The counters as they stand on this thread.
    pub fn now() -> Work {
        Work {
            reads: FILE_READS.get(),
            stats: FILE_STATS.get(),
            writes: FILE_WRITES.get(),
            vault_scans: VAULT_SCANS.get(),
            link_lines: LINK_LINES.get(),
            base_runs: BASE_RUNS.get(),
            base_parses: BASE_PARSES.get(),
            blocks: BLOCKS_DRAWN.get(),
            chart_layouts: CHART_LAYOUTS.get(),
            svg_rasters: SVG_RASTERS.get(),
            svg_jobs: SVG_JOBS.get(),
            notes_searched: NOTES_SEARCHED.get(),
            search_rows: SEARCH_ROWS.get(),
        }
    }

    /// The work done since `self` was read.
    pub fn since(self) -> Work {
        let now = Work::now();
        Work {
            reads: now.reads - self.reads,
            stats: now.stats - self.stats,
            writes: now.writes - self.writes,
            vault_scans: now.vault_scans - self.vault_scans,
            link_lines: now.link_lines - self.link_lines,
            base_runs: now.base_runs - self.base_runs,
            base_parses: now.base_parses - self.base_parses,
            blocks: now.blocks - self.blocks,
            chart_layouts: now.chart_layouts - self.chart_layouts,
            svg_rasters: now.svg_rasters - self.svg_rasters,
            svg_jobs: now.svg_jobs - self.svg_jobs,
            notes_searched: now.notes_searched - self.notes_searched,
            search_rows: now.search_rows - self.search_rows,
        }
    }

    /// The files read, looked at and written.
    pub fn file_calls(&self) -> usize {
        self.reads + self.stats + self.writes
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder of a test, and one of the run, is made by the process, in a folder of its
    /// own that it made: what was there before, also under a name a folder of the test has
    /// (or had in an earlier version: `{name}-{pid}` in the folder for temporary files), is
    /// left as it was.
    #[test]
    fn what_was_there_before_is_never_removed() {
        let own = own_folder();
        assert!(own.starts_with(temp_dir()) && own != temp_dir());
        // (what stands for "there before" is made by this test alone — it fails where
        // something is there already — and goes with its guard, whatever the test comes to)
        let made = |dir: PathBuf| {
            fs::create_dir(&dir).expect("a folder made by this test alone");
            let dir = TestDir(dir);
            fs::write(dir.join("marker"), "kept").unwrap();
            dir
        };
        let before = made(temp_dir().join(format!("nv-hooks-before-{}", std::process::id())));
        // (a folder of this process under the name a test asks for: the test gets another)
        let taken = made(own.join("nv-hooks-taken"));
        for dir in [
            TestDir::new("nv-hooks-before"),
            TestDir::named("nv-hooks-before"),
            TestDir::new("nv-hooks-taken"),
        ] {
            assert!(dir.starts_with(own) && *dir != *taken, "{dir:?}");
            fs::create_dir_all(dir.join("in")).unwrap();
        }
        let run = run_folder("nv-hooks-before");
        assert!(run.starts_with(own) && run.is_dir());
        assert_eq!(run_folder("nv-hooks-before"), run);
        assert_eq!(fs::read_to_string(before.join("marker")).unwrap(), "kept");
        assert_eq!(fs::read_to_string(taken.join("marker")).unwrap(), "kept");
    }

    /// A folder of a test that cannot be removed (its parent takes no changes) fails the
    /// test, naming it; not where the test failed already (no second panic). A read-only
    /// folder in it is no hindrance.
    #[cfg(unix)]
    #[test]
    fn a_folder_that_cannot_be_removed_fails_the_test() {
        use std::os::unix::fs::PermissionsExt;
        let outer = TestDir::new("nv-hooks-stuck");
        let dir = TestDir(outer.join("inner"));
        fs::create_dir_all(dir.join("locked/deep")).unwrap();
        fs::set_permissions(dir.join("locked"), fs::Permissions::from_mode(0o500)).unwrap();
        let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode();
        let (was, path) = (mode(&outer), dir.display().to_string());
        fs::set_permissions(&*outer, fs::Permissions::from_mode(0o500)).unwrap();
        // (where the system lets this process write anyway, it is removed: nothing to see)
        let stuck = fs::File::create(outer.join("probe")).is_err();
        let said = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| drop(dir)));
        if stuck {
            let said = said.expect_err("a removal that failed is said");
            let said = said.downcast_ref::<String>().cloned().unwrap_or_default();
            assert!(said.contains(&path), "{said}");
            // while a test fails already: said on stderr, no second panic
            let again = TestDir(PathBuf::from(&path));
            let failed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
                let _again = again;
                panic!("the test failed");
            }));
            assert!(failed.is_err());
        }
        fs::set_permissions(&*outer, fs::Permissions::from_mode(was)).unwrap();
        // a file where the folder would be is removed as it is
        let file = outer.join("a file");
        fs::write(&file, "").unwrap();
        removed(&file);
        assert!(!file.exists());
        drop(outer);
    }
}
