//! The tests of git for a vault: repositories a test makes in folders of its own, read
//! through the core as the app reads them (`Core::tick`). None looks at a repository of the
//! machine, and none depends on how long anything took: a test takes a frame when the worker
//! woke it (`App::settle`), as the app does, and never by itself.
use crate::work::{Done, Job};
use crate::{Git, install};
use git2::{Repository, RepositoryInitOptions, Signature, Time};
use notes_core::app::Core;
use notes_core::git::{Problem, Repo, State};
use notes_core::test_hooks::{DATA_DIR, DENY_WATCH};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};

/// How long a test waits to be woken before it fails, in place of waiting for ever. Far more
/// than a reading takes: no test fails because the machine was busy, and none passes or
/// fails by it otherwise.
const PATIENCE: Duration = Duration::from_secs(60);

/// How often each test's app was woken and has not taken a frame for it yet. `Core::wake`
/// is a plain function, called on the worker's thread: each test has one of its own
/// (`WAKES`), so that no test is woken by the worker of another.
static WOKEN: [(Mutex<usize>, Condvar); 8] = [const { (Mutex::new(0), Condvar::new()) }; 8];
const WAKES: [fn(); 8] = [wake::<0>, wake::<1>, wake::<2>, wake::<3>, wake::<4>, wake::<5>, wake::<6>, wake::<7>];
/// The next of `WAKES` that no test has yet.
static NEXT: AtomicUsize = AtomicUsize::new(0);

fn wake<const N: usize>() {
    let (woken, told) = &WOKEN[N];
    *woken.lock().unwrap_or_else(PoisonError::into_inner) += 1;
    told.notify_all();
}

/// Folders for one test with the app and its git on them, gone again at its end.
struct App {
    root: PathBuf,
    core: Core,
    /// which of `WOKEN` is this test's
    slot: usize,
}

impl App {
    fn new(name: &str) -> App {
        let root = notes_core::test_hooks::temp_dir().join(format!("nv-git-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        DATA_DIR.set(Some(root.join("data")));
        // (only the test changes its vaults, and only the worker wakes the app)
        DENY_WATCH.set(true);
        let slot = NEXT.fetch_add(1, Ordering::Relaxed);
        let mut core = Core::default();
        core.wake = *WAKES.get(slot).expect("one of `WAKES` for every test: add to them");
        install(&mut core);
        App { root, core, slot }
    }

    /// A vault in the folder `rel` of the test's own, with one note.
    fn vault(&self, rel: &str) -> PathBuf {
        let dir = self.root.join(rel);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("Note.md"), "# Note\n").unwrap();
        dir
    }

    /// A new repository in the folder `rel`, on the branch `trunk` (whatever the machine's
    /// git is set up to call a first branch).
    fn init(&self, rel: &str) -> Repository {
        Repository::init_opts(self.root.join(rel), RepositoryInitOptions::new().initial_head("trunk")).unwrap()
    }

    fn open(&mut self, dir: &Path) {
        self.core.open_vault(dir.to_path_buf(), &mut ());
    }

    fn state(&self) -> &State {
        self.core.git.as_ref().expect("the git that was installed").state()
    }

    fn git(&mut self) -> &mut Git {
        let host: &mut dyn std::any::Any = self.core.git.as_deref_mut().expect("the git that was installed");
        host.downcast_mut().expect("the git that was installed")
    }

    /// One frame.
    fn frame(&mut self) {
        self.core.tick(Instant::now(), &mut ());
    }

    /// The worker wakes the app, which takes one frame for it: what is known then. A job
    /// whose end the worker did not tell fails the test here.
    fn settle(&mut self) -> State {
        let (woken, told) = &WOKEN[self.slot];
        let (mut woken, late) = told.wait_timeout_while(woken.lock().unwrap_or_else(PoisonError::into_inner), PATIENCE, |n| *n == 0).unwrap_or_else(PoisonError::into_inner);
        assert!(!late.timed_out(), "the worker did not wake the app: {:?}", self.state());
        *woken -= 1;
        drop(woken);
        self.frame();
        self.state().clone()
    }

    /// The vault in `dir` is opened, and its folder looked at.
    fn read(&mut self, dir: &Path) -> State {
        self.open(dir);
        assert_eq!(*self.state(), State::Unknown, "nothing of the last vault is told");
        self.frame();
        self.settle()
    }

    fn refresh(&mut self) {
        let mut host = self.core.git.take().expect("the git that was installed");
        host.refresh(&self.core);
        self.core.git = Some(host);
    }
}

impl Drop for App {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// A commit of the files in the worktree of `repo`, on the branch checked out.
fn commit(repo: &Repository) -> git2::Oid {
    let mut index = repo.index().unwrap();
    index.add_all(["*"], git2::IndexAddOption::DEFAULT, None).unwrap();
    index.write().unwrap();
    let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
    let who = Signature::new("Test", "test@example.invalid", &Time::new(0, 0)).unwrap();
    repo.commit(Some("HEAD"), &who, &who, "first", &tree, &[]).unwrap()
}

/// A vault that is a repository is told as one, with its branch — also before the first
/// commit — and a commit checked out by itself has none. What is known stays until the
/// repository was read again.
#[test]
fn a_vault_that_is_a_repository_tells_its_branch() {
    let mut app = App::new("repo");
    let dir = app.vault("V");
    assert_eq!(*app.state(), State::Unknown, "no vault is open");
    let repo = app.init("V");
    let root = notes_core::vaults::real(&dir).unwrap();
    let on_trunk = State::Repo(Repo { root: root.clone(), prefix: PathBuf::new(), branch: Some("trunk".into()) });
    assert_eq!(app.read(&dir), on_trunk);

    let first = commit(&repo);
    repo.set_head_detached(first).unwrap();
    app.refresh();
    assert_eq!(*app.state(), on_trunk, "nothing was read yet");
    assert_eq!(app.settle(), State::Repo(Repo { root, prefix: PathBuf::new(), branch: None }));
}

/// A vault in a folder of a larger repository is told with where it is in that.
#[test]
fn a_vault_below_a_repository_is_told_with_its_place() {
    let mut app = App::new("below");
    let dir = app.vault("Work/Notes/V");
    app.init("Work");
    let root = notes_core::vaults::real(&app.root.join("Work")).unwrap();
    assert_eq!(app.read(&dir), State::Repo(Repo { root, prefix: PathBuf::from("Notes").join("V"), branch: Some("trunk".into()) }));
}

/// A vault in no repository is told so, and another vault that is opened is told for
/// itself: nothing of the last one stays.
#[test]
fn another_vault_is_read_for_itself() {
    let mut app = App::new("other");
    let (plain, versioned) = (app.vault("Plain"), app.vault("Versioned"));
    app.init("Versioned");
    assert_eq!(app.read(&plain), State::NoRepo);
    assert!(matches!(app.read(&versioned), State::Repo(_)));
    assert_eq!(app.read(&plain), State::NoRepo);
}

/// What was read for a vault is not told once that vault was left, also where it is the one
/// that is open again: it waits for what is read of it now.
#[test]
fn a_reading_of_an_earlier_visit_is_not_told() {
    let mut app = App::new("visit");
    let (versioned, plain) = (app.vault("Versioned"), app.vault("Plain"));
    app.init("Versioned");
    let read = app.read(&versioned);
    assert!(matches!(read, State::Repo(_)));
    let earlier = app.git().visit;
    assert_eq!(app.read(&plain), State::NoRepo);
    // (as if the worker had told it only now: before the app looked at the vault again, and after)
    let late = || Done::Status { visit: earlier, state: State::NoRepo };
    app.open(&versioned);
    app.git().take(late());
    assert_eq!(*app.state(), State::Unknown, "that was read before the vault was left");
    app.frame();
    app.git().take(late());
    assert_ne!(*app.state(), State::NoRepo, "that was read before the vault was left");
    assert_eq!(app.settle(), read);
}

/// A worker that ends without a word wakes the app, which says that git failed and does not
/// wait for it; the next reading starts another.
#[test]
fn a_worker_that_is_gone_is_told_and_replaced() {
    let mut app = App::new("gone");
    let dir = app.vault("V");
    app.init("V");
    let read = app.read(&dir);
    assert!(matches!(read, State::Repo(_)));
    app.git().worker.as_ref().expect("the worker that read it").ask(Job::Panic);
    assert_eq!(app.settle(), State::Failed(Problem::Other("Git stopped working unexpectedly.".into())));
    app.refresh();
    assert_eq!(app.settle(), read);
}

/// A repository that cannot be read is told with what git said of it.
#[test]
fn a_repository_that_cannot_be_read_is_told_as_failed() {
    let mut app = App::new("broken");
    let dir = app.vault("V");
    app.init("V");
    std::fs::write(dir.join(".git").join("HEAD"), "nothing git can read\n").unwrap();
    assert!(matches!(app.read(&dir), State::Failed(_)), "{:?}", app.state());
}

/// A branch whose name is no UTF-8 (git takes it) is told with what cannot be read replaced:
/// the repository is read all the same.
#[test]
fn a_branch_whose_name_is_no_utf8_is_told() {
    let mut app = App::new("bytes");
    let dir = app.vault("V");
    app.init("V");
    std::fs::write(dir.join(".git").join("HEAD"), b"ref: refs/heads/caf\xe9\n").unwrap();
    let root = notes_core::vaults::real(&dir).unwrap();
    assert_eq!(app.read(&dir), State::Repo(Repo { root, prefix: PathBuf::new(), branch: Some("caf\u{fffd}".into()) }));
}
