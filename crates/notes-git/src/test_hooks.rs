//! For tests, here and in the frontends: repositories a test makes in folders of its own,
//! and the wake of the worker to wait for. Compiled for the tests of this crate, and with the
//! feature `test-hooks` for the tests of a frontend; never part of a release build.
use git2::{Repository, RepositoryInitOptions, Signature, Time};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex, PoisonError};
use std::time::Duration;

/// How long a test waits to be woken before it fails, in place of waiting for ever. Far more
/// than a reading takes: no test fails because the machine was busy, and none passes or
/// fails by it otherwise.
const PATIENCE: Duration = Duration::from_secs(60);

/// How often each test's app was woken and has not taken a frame for it yet. `Core::wake`
/// is a plain function, called on the worker's thread: each test has one of its own
/// (`WAKES`), so that no test is woken by the worker of another.
static WOKEN: [(Mutex<usize>, Condvar); 128] = [const { (Mutex::new(0), Condvar::new()) }; 128];
#[rustfmt::skip]
const WAKES: [fn(); 128] = [
    wake::<0>, wake::<1>, wake::<2>, wake::<3>, wake::<4>, wake::<5>, wake::<6>, wake::<7>,
    wake::<8>, wake::<9>, wake::<10>, wake::<11>, wake::<12>, wake::<13>, wake::<14>, wake::<15>,
    wake::<16>, wake::<17>, wake::<18>, wake::<19>, wake::<20>, wake::<21>, wake::<22>, wake::<23>,
    wake::<24>, wake::<25>, wake::<26>, wake::<27>, wake::<28>, wake::<29>, wake::<30>, wake::<31>,
    wake::<32>, wake::<33>, wake::<34>, wake::<35>, wake::<36>, wake::<37>, wake::<38>, wake::<39>,
    wake::<40>, wake::<41>, wake::<42>, wake::<43>, wake::<44>, wake::<45>, wake::<46>, wake::<47>,
    wake::<48>, wake::<49>, wake::<50>, wake::<51>, wake::<52>, wake::<53>, wake::<54>, wake::<55>,
    wake::<56>, wake::<57>, wake::<58>, wake::<59>, wake::<60>, wake::<61>, wake::<62>, wake::<63>,
    wake::<64>, wake::<65>, wake::<66>, wake::<67>, wake::<68>, wake::<69>, wake::<70>, wake::<71>,
    wake::<72>, wake::<73>, wake::<74>, wake::<75>, wake::<76>, wake::<77>, wake::<78>, wake::<79>,
    wake::<80>, wake::<81>, wake::<82>, wake::<83>, wake::<84>, wake::<85>, wake::<86>, wake::<87>,
    wake::<88>, wake::<89>, wake::<90>, wake::<91>, wake::<92>, wake::<93>, wake::<94>, wake::<95>,
    wake::<96>, wake::<97>, wake::<98>, wake::<99>, wake::<100>, wake::<101>, wake::<102>, wake::<103>,
    wake::<104>, wake::<105>, wake::<106>, wake::<107>, wake::<108>, wake::<109>, wake::<110>, wake::<111>,
    wake::<112>, wake::<113>, wake::<114>, wake::<115>, wake::<116>, wake::<117>, wake::<118>, wake::<119>,
    wake::<120>, wake::<121>, wake::<122>, wake::<123>, wake::<124>, wake::<125>, wake::<126>, wake::<127>,
];
/// The next of `WAKES` that no test has yet.
static NEXT: AtomicUsize = AtomicUsize::new(0);

fn wake<const N: usize>() {
    let (woken, told) = &WOKEN[N];
    *woken.lock().unwrap_or_else(PoisonError::into_inner) += 1;
    told.notify_all();
}

/// The wakes of one test's app (`waker`).
pub struct Woken(usize);

/// What a test sets as `Core::wake` before its app takes its first frame, and what it waits
/// with for the worker to have told the end of a job.
pub fn waker() -> (fn(), Woken) {
    let slot = NEXT.fetch_add(1, Ordering::Relaxed);
    (*WAKES.get(slot).expect("one of `WAKES` for every test: add to them"), Woken(slot))
}

impl Woken {
    /// The worker wakes the app: it told the end of a job, which no frame has taken in yet.
    /// A test takes a frame after this, as the app does, and never by itself: a job whose
    /// end the worker did not tell fails the test here.
    pub fn wait(&self) {
        let (woken, told) = &WOKEN[self.0];
        let (mut woken, late) = told.wait_timeout_while(woken.lock().unwrap_or_else(PoisonError::into_inner), PATIENCE, |n| *n == 0).unwrap_or_else(PoisonError::into_inner);
        assert!(!late.timed_out(), "the worker did not wake the app");
        *woken -= 1;
    }
}

/// Nothing of how git is set up on the machine or for its user reaches a test (a list of
/// ignored files, a name to commit with): libgit2 looks for those settings in a folder that
/// holds none, for the whole run. In place before any worker reads a repository: whatever
/// gives an app its git does this first (`crate::install`), and waits here while another
/// thread is at it.
pub fn own_settings() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let none = notes_core::test_hooks::temp_dir().join(format!("nv-git-settings-{}", std::process::id()));
        std::fs::create_dir_all(&none).unwrap();
        for level in [git2::ConfigLevel::ProgramData, git2::ConfigLevel::System, git2::ConfigLevel::XDG, git2::ConfigLevel::Global] {
            // SAFETY: libgit2 asks that no other thread uses it meanwhile. Whatever uses
            // it in a test begins here (`crate::install`, and the helpers of this module),
            // and waits here until this is done.
            unsafe { git2::opts::set_search_path(level, &none) }.unwrap();
        }
    });
}

/// A new repository in the folder `dir`, on the branch `trunk` (whatever the machine's git
/// is set up to call a first branch).
pub fn init(dir: &Path) {
    init_in(dir);
}

pub(crate) fn init_in(dir: &Path) -> Repository {
    own_settings();
    Repository::init_opts(dir, RepositoryInitOptions::new().initial_head("trunk")).unwrap()
}

/// A commit of the files in the worktree of the repository in `dir` as they are.
pub fn commit(dir: &Path) {
    own_settings();
    commit_in(&Repository::open(dir).unwrap());
}

/// As `commit`, with the first line of its message, and made at the second `time`.
pub fn commit_as(dir: &Path, message: &str, time: i64) {
    own_settings();
    commit_with(&Repository::open(dir).unwrap(), message, time);
}

#[cfg(test)]
pub(crate) fn who() -> Signature<'static> {
    at(0)
}

/// Who makes the commits of a test, at the second `time`.
pub(crate) fn at(time: i64) -> Signature<'static> {
    Signature::new("Test", "test@example.invalid", &Time::new(time, 0)).unwrap()
}

/// A commit of the files in the worktree of `repo` as they are (new ones, changed ones, and
/// without those that are gone), on the branch checked out.
pub(crate) fn commit_in(repo: &Repository) -> git2::Oid {
    commit_with(repo, "a commit", 0)
}

pub(crate) fn commit_with(repo: &Repository, message: &str, time: i64) -> git2::Oid {
    let mut index = repo.index().unwrap();
    index.add_all(["*"], git2::IndexAddOption::DEFAULT, None).unwrap();
    index.update_all(["*"], None).unwrap();
    index.write().unwrap();
    let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
    let parent = repo.head().ok().and_then(|head| head.peel_to_commit().ok());
    repo.commit(Some("HEAD"), &at(time), &at(time), message, &tree, &parent.iter().collect::<Vec<_>>()).unwrap()
}

/// The branch `trunk` of `repo` follows `origin/trunk` from now on, of which the commit
/// `at` was fetched (written down as a fetch does it: no remote is asked).
pub(crate) fn fetched(repo: &Repository, at: git2::Oid) {
    if repo.find_remote("origin").is_err() {
        repo.remote("origin", "https://example.invalid/notes.git").unwrap();
    }
    repo.reference("refs/remotes/origin/trunk", at, true, "fetched").unwrap();
    let mut config = repo.config().unwrap().open_level(git2::ConfigLevel::Local).unwrap();
    config.set_str("branch.trunk.remote", "origin").unwrap();
    config.set_str("branch.trunk.merge", "refs/heads/trunk").unwrap();
}

/// The branch `trunk` of the repository in `dir` has an upstream from now on, of which a
/// commit was fetched that the branch does not have: the commit checked out, with the file
/// at `rel` holding `text`.
pub fn upstream_with(dir: &Path, rel: &str, text: &str) {
    own_settings();
    let repo = Repository::open(dir).unwrap();
    let parent = repo.head().unwrap().peel_to_commit().unwrap();
    let mut tree = git2::build::TreeUpdateBuilder::new();
    tree.upsert(rel, repo.blob(text.as_bytes()).unwrap(), git2::FileMode::Blob);
    let tree = repo.find_tree(tree.create_updated(&repo, &parent.tree().unwrap()).unwrap()).unwrap();
    fetched(&repo, repo.commit(None, &at(0), &at(0), "theirs", &tree, &[&parent]).unwrap());
}

/// Who makes the commits is written down for the repository in `dir`.
pub fn known(dir: &Path) {
    own_settings();
    let mut config = Repository::open(dir).unwrap().config().unwrap().open_level(git2::ConfigLevel::Local).unwrap();
    config.set_str("user.name", "Test").unwrap();
    config.set_str("user.email", "test@example.invalid").unwrap();
}

/// A remote of a test's own for the repository in `dir`: a repository without files in the
/// folder `at`, known to the one in `dir` as `origin`, by its path.
pub fn remote_at(dir: &Path, at: &Path) {
    own_settings();
    Repository::init_bare(at).unwrap();
    Repository::open(dir).unwrap().remote("origin", at.to_str().unwrap()).unwrap();
}

/// Somebody else pushes to the remote in `at`: a commit on its `trunk`, with the file at
/// `rel` holding `text`.
pub fn pushed_by_another(at: &Path, rel: &str, text: &str) {
    own_settings();
    let bare = Repository::open_bare(at).unwrap();
    let parent = bare.find_commit(bare.refname_to_id("refs/heads/trunk").unwrap()).unwrap();
    let mut tree = git2::build::TreeUpdateBuilder::new();
    tree.upsert(rel, bare.blob(text.as_bytes()).unwrap(), git2::FileMode::Blob);
    let tree = bare.find_tree(tree.create_updated(&bare, &parent.tree().unwrap()).unwrap()).unwrap();
    bare.commit(Some("refs/heads/trunk"), &self::at(0), &self::at(0), "theirs", &tree, &[&parent]).unwrap();
}

/// A step of what git does in the vault's folder `folder` that waits for the test, once
/// (`crate::repo::between`: `fetch` and `push` are the steps before a remote is spoken to):
/// (the step is reached, the test lets it go on).
pub fn held_at(folder: &Path, step: &'static str) -> (std::sync::mpsc::Receiver<()>, std::sync::mpsc::Sender<()>) {
    let (reached, at) = std::sync::mpsc::channel();
    let (go, on) = std::sync::mpsc::channel::<()>();
    let mut waits = true;
    // (the folder as the app has it: by its real path)
    crate::repo::BETWEEN.lock().unwrap().push((
        notes_core::vaults::real(folder).unwrap(),
        Box::new(move |at| {
            if at == step && std::mem::take(&mut waits) {
                reached.send(()).unwrap();
                let _ = on.recv();
            }
        }),
    ));
    (at, go)
}

/// The remote `origin` of the repository in `dir` is at `url` from now on, whatever that is.
pub fn remote_url(dir: &Path, url: &str) {
    own_settings();
    Repository::open(dir).unwrap().remote_set_url("origin", url).unwrap();
}
