//! Changes made to the vault by other programs, as the system reports them.
//!
//! A watcher thread (the `notify` crate: ReadDirectoryChangesW on Windows, FSEvents on macOS,
//! inotify on Linux) queues the paths that changed and wakes the frontend; the frontend picks
//! them up (`Watch::take`) once a burst of events has settled, and decides what becomes of
//! each change.
use notify::Watcher as _;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Wait for a burst of events (truncate + write, copy in chunks) to settle before reading.
pub const SETTLE: Duration = Duration::from_millis(300);

/// The watch on one vault folder, for as long as it lives.
pub struct Watch {
    _watcher: notify::RecommendedWatcher,
    /// absolute paths reported by the watcher thread
    queue: Arc<Mutex<Vec<PathBuf>>>,
    /// vault-relative paths waiting for their burst of events to settle
    pending: HashMap<PathBuf, Instant>,
    /// The notifications no longer tell what the vault holds: some were dropped, the system
    /// asked for a new look (with or without a path), or the watcher reported an error.
    rescan: Arc<std::sync::atomic::AtomicBool>,
    /// Something below the vault folder was reported since this was asked last
    /// (`take_stirred`), hidden or not.
    stirred: bool,
}

/// What the watcher thread does with one report of the system: the paths are queued; a
/// report that names none, asks for a new look or is an error means the whole vault. Then
/// the frontend is woken.
fn report(
    res: notify::Result<notify::Event>,
    queue: &Mutex<Vec<PathBuf>>,
    rescan: &std::sync::atomic::AtomicBool,
    wake: &dyn Fn(),
) {
    match res {
        Ok(ev) if matches!(ev.kind, notify::EventKind::Access(_)) && !ev.need_rescan() => return,
        Ok(ev) if !ev.need_rescan() && !ev.paths.is_empty() => {
            queue.lock().unwrap().extend(ev.paths)
        }
        _ => rescan.store(true, std::sync::atomic::Ordering::SeqCst),
    }
    wake();
}

/// What the reports that arrived say (see `Watch::take`).
pub enum Changes {
    /// The reports no longer tell what changed: every file of the vault is to be looked at again.
    All,
    /// These vault-relative paths changed and have settled. `waiting`: others are still
    /// settling; look again after `SETTLE`.
    Settled { due: Vec<PathBuf>, waiting: bool },
}

impl Watch {
    /// Watch the vault folder recursively; the system's reason when it refuses. `wake` is
    /// called on the watcher thread after each report that is queued.
    pub fn new(root: &Path, wake: impl Fn() + Send + 'static) -> notify::Result<Self> {
        #[cfg(any(test, feature = "test-hooks"))]
        if crate::test_hooks::DENY_WATCH.get() {
            return Err(notify::Error::generic("no watches left"));
        }
        let queue: Arc<Mutex<Vec<PathBuf>>> = Arc::default();
        let rescan: Arc<std::sync::atomic::AtomicBool> = Arc::default();
        let (q, r) = (queue.clone(), rescan.clone());
        let mut watcher =
            notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
                report(res, &q, &r, &wake)
            })?;
        watcher.watch(root, notify::RecursiveMode::Recursive)?;
        Ok(Watch {
            _watcher: watcher,
            queue,
            pending: HashMap::new(),
            rescan,
            stirred: false,
        })
    }

    /// Take what was reported since the last look, for the vault in the folder `vault`
    /// (`Vault::folder`, the one that is watched), which is shown as `named` (`Vault::root`:
    /// a system may report a file by the path it was asked with): the paths that have
    /// settled, or that the whole vault is to be looked at again. Hidden files and folders
    /// (a name with a leading dot: the trash, a file being saved) are left out. Nothing here
    /// touches the disk.
    pub fn take(&mut self, vault: &Path, named: &Path) -> Changes {
        let now = Instant::now();
        let mut all = self.rescan.swap(false, std::sync::atomic::Ordering::SeqCst);
        self.stirred |= all;
        for p in std::mem::take(&mut *self.queue.lock().unwrap()) {
            let rel = p.strip_prefix(vault).or_else(|_| p.strip_prefix(named));
            // (also a hidden one, which is no change of the vault's files: below `.git` it is
            // one of the repository)
            self.stirred |= rel.is_ok();
            match rel {
                // the vault folder itself: which of its files is meant is not told
                Ok(rel) if rel.as_os_str().is_empty() => all = true,
                Ok(rel) if !hidden(rel) => drop(self.pending.insert(rel.to_path_buf(), now)),
                _ => {}
            }
        }
        if all {
            // every file is looked at again: the single paths that still wait are among them
            self.pending.clear();
            return Changes::All;
        }
        let due: Vec<PathBuf> = self
            .pending
            .iter()
            .filter(|(_, t)| t.elapsed() >= SETTLE)
            .map(|(p, _)| p.clone())
            .collect();
        for p in &due {
            self.pending.remove(p);
        }
        Changes::Settled {
            due,
            waiting: !self.pending.is_empty(),
        }
    }
}

impl Watch {
    /// Whether anything below the vault folder was reported since this was asked last, the
    /// hidden files and folders included (`take` leaves those out): what git tells of the
    /// vault may be another thing now (`Vault::stirred`), also where no file of the vault
    /// changed — a commit made by another program changes what is below `.git` alone.
    pub fn take_stirred(&mut self) -> bool {
        std::mem::take(&mut self.stirred)
    }
}

fn hidden(rel: &Path) -> bool {
    rel.components()
        .any(|c| c.as_os_str().to_string_lossy().starts_with('.'))
}

/// For tests of a frontend: the watch as its thread sees it.
#[cfg(any(test, feature = "test-hooks"))]
#[doc(hidden)]
impl Watch {
    /// The absolute paths the watcher thread queued.
    pub fn queue(&self) -> &Mutex<Vec<PathBuf>> {
        &self.queue
    }

    /// The vault-relative paths waiting to settle, with the time of their last report.
    pub fn pending_mut(&mut self) -> &mut HashMap<PathBuf, Instant> {
        &mut self.pending
    }

    /// Set when the reports no longer tell what the vault holds.
    pub fn rescan(&self) -> &std::sync::atomic::AtomicBool {
        &self.rescan
    }

    /// A watch that watches nothing: only what a test queues (`queue`) is reported.
    pub fn idle() -> Watch {
        let watcher = notify::recommended_watcher(|_: notify::Result<notify::Event>| {})
            .expect("a watcher that watches nothing");
        Watch {
            _watcher: watcher,
            queue: Arc::default(),
            pending: HashMap::new(),
            rescan: Arc::default(),
            stirred: false,
        }
    }

    /// One report of the system, as the watcher thread takes it (without waking anyone).
    pub fn report(&self, res: notify::Result<notify::Event>) {
        report(res, &self.queue, &self.rescan, &|| {});
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::atomic::AtomicBool;

    /// The system watcher itself: a write inside a subfolder reaches the queue.
    #[test]
    #[cfg_attr(
        not(feature = "timing-tests"),
        ignore = "depends on real time: cargo test --features timing-tests"
    )]
    fn system_reports_changes() {
        let dir = std::env::temp_dir().join(format!("nv-watch-sys-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("Sub")).unwrap();
        let w = Watch::new(&dir, || {}).expect("watcher");
        std::thread::sleep(Duration::from_millis(200)); // the watch is being set up
        fs::write(dir.join("Sub/B.md"), "hello").unwrap();
        let start = Instant::now();
        let seen = loop {
            let q = w.queue.lock().unwrap();
            if q.iter().any(|p| p.ends_with("B.md")) {
                break true;
            }
            drop(q);
            if start.elapsed() > Duration::from_secs(5) {
                break false;
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        let _ = fs::remove_dir_all(&dir);
        assert!(seen, "the system did not report the write");
    }

    /// A report below `.git` is no change of the vault's files, and is told all the same
    /// (`take_stirred`), once; one outside the vault is not.
    #[test]
    fn a_change_below_git_stirs_without_being_a_change_of_the_vault() {
        let mut w = Watch::idle();
        let dir = PathBuf::from("/vault");
        let mut told = |path: PathBuf| {
            w.queue.lock().unwrap().push(path);
            let Changes::Settled { .. } = w.take(&dir, &dir) else {
                panic!("no report asked for the whole vault")
            };
            (
                w.take_stirred(),
                w.take_stirred(),
                w.pending.keys().any(|p| p.starts_with(".git")),
            )
        };
        assert_eq!(told(PathBuf::from("/other/A.md")), (false, false, false));
        assert_eq!(
            told(dir.join(".git").join("index")),
            (true, false, false),
            "told, once, and no file of the vault"
        );
        assert_eq!(told(dir.join("A.md")), (true, false, false));
    }

    #[test]
    fn errors_and_reports_without_a_path_ask_for_the_whole_vault() {
        use notify::event::{AccessKind, Event, EventKind, Flag};
        let told = |res: notify::Result<Event>| {
            let (queue, rescan) = (Mutex::new(vec![]), AtomicBool::new(false));
            report(res, &queue, &rescan, &|| {});
            (queue.into_inner().unwrap(), rescan.into_inner())
        };
        let path = PathBuf::from("/vault/A.md");
        assert_eq!(
            told(Ok(Event::new(EventKind::Any).add_path(path.clone()))),
            (vec![path.clone()], false)
        );
        assert_eq!(
            told(Ok(
                Event::new(EventKind::Access(AccessKind::Any)).add_path(path.clone())
            )),
            (vec![], false)
        );
        assert_eq!(
            told(Err(notify::Error::generic("the queue ran over"))),
            (vec![], true)
        );
        assert_eq!(
            told(Ok(Event::new(EventKind::Other).set_flag(Flag::Rescan))),
            (vec![], true)
        );
        assert_eq!(
            told(Ok(Event::new(EventKind::Other)
                .set_flag(Flag::Rescan)
                .add_path(path.clone()))),
            (vec![], true)
        );
        assert_eq!(
            told(Ok(
                Event::new(EventKind::Access(AccessKind::Any)).set_flag(Flag::Rescan)
            )),
            (vec![], true)
        );
        assert_eq!(told(Ok(Event::new(EventKind::Any))), (vec![], true));
    }
}
