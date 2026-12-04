//! The tests of git for a vault: repositories a test makes in folders of its own, read
//! through the core as the app reads them (`Core::tick`). None looks at a repository of the
//! machine, and none depends on how long anything took: a test takes a frame when the worker
//! woke it (`App::settle`), as the app does, and never by itself.
use crate::work::{Done, Job};
use crate::{Git, install};
use git2::{Repository, RepositoryInitOptions, Signature, Time};
use notes_core::app::Core;
use notes_core::git::{Changes, FileChange, Kind, Problem, Repo, SETTLE, SETTLE_AT_MOST, State, Upstream};
use notes_core::watch::Watch;
use notes_core::vault::Effect;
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
static WOKEN: [(Mutex<usize>, Condvar); 32] = [const { (Mutex::new(0), Condvar::new()) }; 32];
#[rustfmt::skip]
const WAKES: [fn(); 32] = [
    wake::<0>, wake::<1>, wake::<2>, wake::<3>, wake::<4>, wake::<5>, wake::<6>, wake::<7>,
    wake::<8>, wake::<9>, wake::<10>, wake::<11>, wake::<12>, wake::<13>, wake::<14>, wake::<15>,
    wake::<16>, wake::<17>, wake::<18>, wake::<19>, wake::<20>, wake::<21>, wake::<22>, wake::<23>,
    wake::<24>, wake::<25>, wake::<26>, wake::<27>, wake::<28>, wake::<29>, wake::<30>, wake::<31>,
];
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
        // Nothing of how git is set up on the machine or for its user reaches a test (a
        // list of ignored files, a name to commit with): libgit2 looks for those settings
        // in a folder that holds none, for the whole run.
        static OWN_SETTINGS: std::sync::Once = std::sync::Once::new();
        OWN_SETTINGS.call_once(|| {
            let none = notes_core::test_hooks::temp_dir().join(format!("nv-git-settings-{}", std::process::id()));
            std::fs::create_dir_all(&none).unwrap();
            for level in [git2::ConfigLevel::ProgramData, git2::ConfigLevel::System, git2::ConfigLevel::XDG, git2::ConfigLevel::Global] {
                // SAFETY: libgit2 asks that no other thread uses it meanwhile. Every test
                // that does begins here, and waits here until this is done.
                unsafe { git2::opts::set_search_path(level, &none) }.unwrap();
            }
        });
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
        self.frame_at(Instant::now());
    }

    /// One frame at `now`: what it asks of the frontend.
    fn frame_at(&mut self, now: Instant) -> Vec<Effect> {
        self.core.tick(now, &mut ())
    }

    /// The worker wakes the app, which takes one frame for it: what is known then. A job
    /// whose end the worker did not tell fails the test here.
    fn settle(&mut self) -> State {
        self.woken();
        self.frame();
        self.state().clone()
    }

    /// The worker wakes the app: it told the end of a job, which no frame has taken in yet.
    fn woken(&self) {
        let (woken, told) = &WOKEN[self.slot];
        let (mut woken, late) = told.wait_timeout_while(woken.lock().unwrap_or_else(PoisonError::into_inner), PATIENCE, |n| *n == 0).unwrap_or_else(PoisonError::into_inner);
        assert!(!late.timed_out(), "the worker did not wake the app: {:?}", self.state());
        *woken -= 1;
    }

    /// The vault in `dir` is opened, and its folder looked at.
    fn read(&mut self, dir: &Path) -> State {
        self.open(dir);
        assert_eq!(*self.state(), State::Unknown, "nothing of the last vault is told");
        self.frame();
        let read = self.settle();
        // (a repository with folders outside the vault's is read once more, when the
        // watch on those is in place)
        if self.git().outside.is_empty() { read } else { self.settle() }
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

fn who() -> Signature<'static> {
    Signature::new("Test", "test@example.invalid", &Time::new(0, 0)).unwrap()
}

/// A commit of the files in the worktree of `repo` as they are (new ones, changed ones, and
/// without those that are gone), on the branch checked out.
fn commit(repo: &Repository) -> git2::Oid {
    let mut index = repo.index().unwrap();
    index.add_all(["*"], git2::IndexAddOption::DEFAULT, None).unwrap();
    index.update_all(["*"], None).unwrap();
    index.write().unwrap();
    let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
    let parent = repo.head().ok().and_then(|head| head.peel_to_commit().ok());
    repo.commit(Some("HEAD"), &who(), &who(), "a commit", &tree, &parent.iter().collect::<Vec<_>>()).unwrap()
}

/// The file `rel` below `dir` holds `text` from now on.
fn write(dir: &Path, rel: &str, text: &str) {
    let path = dir.join(rel);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

/// A repository as it is read where nothing is changed and no remote is followed.
fn clean(root: PathBuf, prefix: &str, branch: Option<&str>) -> Repo {
    Repo { root, prefix: prefix.split('/').filter(|part| !part.is_empty()).collect(), branch: branch.map(str::to_string), upstream: None, merging: false, changes: Changes::default() }
}

/// As `clean`, with the note every vault of a test has, which git was never told of.
fn fresh(root: PathBuf, prefix: &str, branch: Option<&str>) -> Repo {
    Repo { changes: Changes::new(vec![FileChange { rel: "Note.md".into(), kind: Kind::Added }]), ..clean(root, prefix, branch) }
}

/// The changes `state` tells, with their paths as git spells them.
fn changes(state: &State) -> Vec<(String, Kind)> {
    let repo = state.repo().unwrap_or_else(|| panic!("a repository that was read: {state:?}"));
    repo.changes.files().iter().map(|c| (c.rel.to_str().unwrap().replace('\\', "/"), c.kind)).collect()
}

/// Every file below `dir` with what it holds and when it was written.
fn files(dir: &Path) -> Vec<(PathBuf, Vec<u8>, std::time::SystemTime)> {
    let mut found = vec![];
    let mut folders = vec![dir.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(&folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
            } else {
                let written = std::fs::metadata(&path).unwrap().modified().unwrap();
                found.push((path.clone(), std::fs::read(&path).unwrap(), written));
            }
        }
    }
    found.sort();
    found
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
    let on_trunk = State::Repo(fresh(root.clone(), "", Some("trunk")));
    assert_eq!(app.read(&dir), on_trunk);

    let first = commit(&repo);
    repo.set_head_detached(first).unwrap();
    app.refresh();
    assert_eq!(*app.state(), on_trunk, "nothing was read yet");
    assert_eq!(app.settle(), State::Repo(clean(root, "", None)));
}

/// A vault in a folder of a larger repository is told with where it is in that.
#[test]
fn a_vault_below_a_repository_is_told_with_its_place() {
    let mut app = App::new("below");
    let dir = app.vault("Work/Notes/V");
    app.init("Work");
    let root = notes_core::vaults::real(&app.root.join("Work")).unwrap();
    assert_eq!(app.read(&dir), State::Repo(fresh(root, "Notes/V", Some("trunk"))));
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
    let late = || Done::Status { visit: earlier, state: State::NoRepo, watch: vec![] };
    app.open(&versioned);
    app.git().take(late(), || {});
    assert_eq!(*app.state(), State::Unknown, "that was read before the vault was left");
    app.frame();
    app.git().take(late(), || {});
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
    assert_eq!(app.read(&dir), State::Repo(fresh(root, "", Some("caf\u{fffd}"))));
}

/// Every kind of change is told, once per file and as the next commit would record it,
/// whether git was told of it (staged) or not; a folder git knows nothing of is told file
/// by file, and what the vault's `.gitignore` names is not told at all.
#[test]
fn the_changes_of_the_vault_are_told_each_by_its_kind() {
    let mut app = App::new("kinds");
    let dir = app.vault("V");
    let repo = app.init("V");
    for name in ["Changed", "Gone", "Old name", "Unstaged", "Unstaged and changed", "Staged away", "Restored", "Changed twice", "Back"] {
        write(&dir, &format!("{name}.md"), &format!("# {name}\n\nWhat the note called {name} holds, at some length.\n"));
    }
    write(&dir, ".gitignore", "Ignored.md\nCache/\n");
    commit(&repo);

    write(&dir, "Changed.md", "# Changed\n\nAnother text.\n");
    std::fs::remove_file(dir.join("Gone.md")).unwrap();
    std::fs::rename(dir.join("Old name.md"), dir.join("New name.md")).unwrap();
    write(&dir, "New.md", "# New\n");
    write(&dir, "Folder/Deep/Inside.md", "# Inside\n");
    write(&dir, "Ignored.md", "# Ignored\n");
    write(&dir, "Cache/Kept out.md", "# Kept out\n");
    // what git was told of: a new file, one that is gone again, and two taken out of what
    // it holds, of which one is still there
    write(&dir, "Staged.md", "# Staged\n");
    write(&dir, "Staged and gone.md", "# Staged and gone\n");
    let mut index = repo.index().unwrap();
    for name in ["Staged.md", "Staged and gone.md"] {
        index.add_path(Path::new(name)).unwrap();
    }
    for name in ["Unstaged.md", "Unstaged and changed.md", "Staged away.md"] {
        index.remove_path(Path::new(name)).unwrap();
    }
    write(&dir, "Unstaged and changed.md", "# Unstaged and changed\n\nAnother text.\n");
    // what git was told of and is no longer so: a change that is undone, one that is
    // followed by another, and a new name the file has no more
    let restored = std::fs::read(dir.join("Restored.md")).unwrap();
    for name in ["Restored.md", "Changed twice.md"] {
        write(&dir, name, "# Told to git\n");
        index.add_path(Path::new(name)).unwrap();
    }
    std::fs::write(dir.join("Restored.md"), restored).unwrap();
    write(&dir, "Changed twice.md", "# Changed once more\n");
    std::fs::rename(dir.join("Back.md"), dir.join("Forth.md")).unwrap();
    index.remove_path(Path::new("Back.md")).unwrap();
    index.add_path(Path::new("Forth.md")).unwrap();
    std::fs::rename(dir.join("Forth.md"), dir.join("Back.md")).unwrap();
    index.write().unwrap();
    std::fs::remove_file(dir.join("Staged and gone.md")).unwrap();
    std::fs::remove_file(dir.join("Staged away.md")).unwrap();

    let state = app.read(&dir);
    let told = [
        ("Changed twice.md", Kind::Modified),
        ("Changed.md", Kind::Modified),
        ("Folder/Deep/Inside.md", Kind::Added),
        ("Gone.md", Kind::Deleted),
        ("New name.md", Kind::Renamed),
        ("New.md", Kind::Added),
        ("Staged away.md", Kind::Deleted),
        ("Staged.md", Kind::Added),
        ("Unstaged and changed.md", Kind::Modified),
    ];
    assert_eq!(changes(&state), told.map(|(rel, kind)| (rel.to_string(), kind)));
    let changes = &state.repo().unwrap().changes;
    assert_eq!((changes.kind(Path::new("Changed.md")), changes.kind(Path::new("Note.md"))), (Some(Kind::Modified), None));
    assert!(changes.within(Path::new("Folder")) && changes.within(Path::new("Folder/Deep")) && !changes.within(Path::new("Cache")));
}

/// Of a larger repository the changes below the vault are told, by their paths in the
/// vault; what changed outside it is not.
#[test]
fn a_vault_below_a_repository_tells_its_own_changes_alone() {
    let mut app = App::new("inside");
    let dir = app.vault("Work/Notes/V");
    let repo = app.init("Work");
    let work = app.root.join("Work");
    write(&work, "Outside.md", "# Outside\n");
    write(&work, "Notes/Beside.md", "# Beside\n");
    write(&work, "Notes/V2/Other vault.md", "# Other vault\n");
    commit(&repo);
    for rel in ["Outside.md", "Notes/Beside.md", "Notes/V2/Other vault.md", "Notes/V/Note.md"] {
        write(&work, rel, "# Changed\n");
    }
    write(&work, "New outside.md", "# New outside\n");
    write(&dir, "Sub/New inside.md", "# New inside\n");
    assert_eq!(changes(&app.read(&dir)), [("Note.md".to_string(), Kind::Modified), ("Sub/New inside.md".to_string(), Kind::Added)]);
}

/// The branch a branch follows is told with how far the two are apart: the commits here
/// that the remote has not, and those of the remote that are not here.
#[test]
fn the_upstream_is_told_with_how_far_it_is() {
    let mut app = App::new("upstream");
    let dir = app.vault("V");
    let repo = app.init("V");
    let first = commit(&repo);
    let remote = app.root.join("Remote.git");
    Repository::init_bare(&remote).unwrap();
    let mut origin = repo.remote("origin", remote.to_str().unwrap()).unwrap();
    assert_eq!(app.read(&dir).repo().unwrap().upstream, None, "the branch follows none");

    // the remote takes two commits, and the branch here goes another way after the first
    write(&dir, "Second.md", "# Second\n");
    commit(&repo);
    origin.push(&["refs/heads/trunk:refs/heads/trunk"], None).unwrap();
    repo.find_branch("trunk", git2::BranchType::Local).unwrap().set_upstream(Some("origin/trunk")).unwrap();
    app.refresh();
    assert_eq!(app.settle().repo().unwrap().upstream, Some(Upstream { name: "origin/trunk".into(), ahead: 0, behind: 0 }));

    repo.reference("refs/heads/trunk", first, true, "back to the first").unwrap();
    for name in ["Third", "Fourth"] {
        write(&dir, &format!("{name}.md"), "# Here alone\n");
        commit(&repo);
    }
    app.refresh();
    assert_eq!(app.settle().repo().unwrap().upstream, Some(Upstream { name: "origin/trunk".into(), ahead: 2, behind: 1 }));
}

/// A merge that was begun and stopped at a conflict is told as going on, with the file both
/// sides changed.
#[test]
fn a_merge_that_is_not_concluded_is_told_with_its_conflicts() {
    let mut app = App::new("merge");
    let dir = app.vault("V");
    let repo = app.init("V");
    let base = commit(&repo);
    assert!(!app.read(&dir).repo().unwrap().merging);

    // another branch changes the note from the same commit, without being checked out
    let theirs = {
        let mut tree = repo.treebuilder(Some(&repo.find_commit(base).unwrap().tree().unwrap())).unwrap();
        tree.insert("Note.md", repo.blob(b"# Note\n\ntheirs\n").unwrap(), 0o100_644).unwrap();
        let tree = repo.find_tree(tree.write().unwrap()).unwrap();
        repo.commit(Some("refs/heads/other"), &who(), &who(), "theirs", &tree, &[&repo.find_commit(base).unwrap()]).unwrap()
    };
    write(&dir, "Note.md", "# Note\n\nours\n");
    commit(&repo);
    repo.merge(&[&repo.find_annotated_commit(theirs).unwrap()], None, None).unwrap();

    app.refresh();
    let state = app.settle();
    assert!(state.repo().unwrap().merging);
    assert_eq!(changes(&state), [("Note.md".to_string(), Kind::Conflicted)]);
}

/// Changes below the vault's folder are followed by one reading of the repository, once
/// nothing more came for `SETTLE`: each change moves that on, and until then the frontend is
/// asked to look again.
#[test]
fn a_burst_of_changes_is_read_once_when_it_has_settled() {
    let mut app = App::new("settle");
    let dir = app.vault("V");
    let repo = app.init("V");
    let before = app.read(&dir);
    assert_eq!(changes(&before), [("Note.md".to_string(), Kind::Added)]);
    commit(&repo);

    let wakes_after = |fx: &[Effect]| fx.iter().filter_map(|e| if let Effect::WakeAfter(wait) = e { Some(*wait) } else { None }).collect::<Vec<_>>();
    let start = Instant::now();
    assert_eq!((wakes_after(&app.frame_at(start)), app.git().due), (vec![], None), "nothing changed");
    app.core.vault.stir();
    assert_eq!((wakes_after(&app.frame_at(start)), app.git().due), (vec![SETTLE], Some(start + SETTLE)));
    app.core.vault.stir();
    assert_eq!((wakes_after(&app.frame_at(start + SETTLE / 2)), app.git().due), (vec![SETTLE], Some(start + SETTLE * 3 / 2)), "the later change moves it on");
    assert_eq!((wakes_after(&app.frame_at(start + SETTLE)), app.git().due), (vec![SETTLE / 2], Some(start + SETTLE * 3 / 2)));
    assert_eq!(*app.state(), before, "nothing was read meanwhile");
    assert_eq!((wakes_after(&app.frame_at(start + SETTLE * 3 / 2)), app.git().due), (vec![], None), "it is read now");
    assert_eq!(changes(&app.settle()), []);
    assert_eq!((wakes_after(&app.frame_at(start + SETTLE * 4)), app.git().due), (vec![], None), "and not again");
}

/// A reading changes nothing below `.git` — not the index either, which git itself brings
/// up to date when it tells the status: so what is watched there never asks for a reading
/// because of a reading.
#[test]
fn a_reading_changes_nothing_below_git() {
    let mut app = App::new("still");
    let dir = app.vault("V");
    let repo = app.init("V");
    commit(&repo);
    // (written again with what it held: the index holds another time for it, so git reads
    // the file to know that it is the same, and would write that down where it is let)
    let touched = std::time::SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000);
    std::fs::File::options().write(true).open(dir.join("Note.md")).unwrap().set_modified(touched).unwrap();
    write(&dir, "New.md", "# New\n");
    drop(repo);
    let before = files(&dir.join(".git"));
    assert_eq!(changes(&app.read(&dir)), [("New.md".to_string(), Kind::Added)]);
    app.refresh();
    app.settle();
    assert_eq!(files(&dir.join(".git")), before);
}

/// A name git spells with composed letters and the folder holds with the letter and its
/// accent apart (a Mac's way) is told as the folder holds it — the vault's folder, a folder
/// in it, a file, and the folder of a file that is gone: the vault lists its files by those
/// names, and finds their changes by them.
#[test]
fn a_name_is_told_as_the_folder_spells_it() {
    let mut app = App::new("spelling");
    // (each with its accent apart: "é", "ü", "ö")
    let (cafe, uber, hoehe) = ("Cafe\u{301}", "U\u{308}ber", "Ho\u{308}he");
    let dir = app.vault(&format!("Work/{cafe}"));
    let repo = app.init("Work");
    repo.config().unwrap().set_bool("core.precomposeunicode", true).unwrap();
    write(&dir, &format!("{hoehe}/Gone.md"), "# Gone\n");
    write(&dir, &format!("{uber}.md"), "# Über\n");
    commit(&repo);
    drop(repo);
    write(&dir, &format!("{uber}.md"), "# Changed\n");
    write(&dir, &format!("{uber}/Neu.md"), "# Neu\n");
    std::fs::remove_file(dir.join(hoehe).join("Gone.md")).unwrap();

    let state = app.read(&dir);
    let told = [(format!("{hoehe}/Gone.md"), Kind::Deleted), (format!("{uber}/Neu.md"), Kind::Added), (format!("{uber}.md"), Kind::Modified)];
    assert_eq!(changes(&state), told);
    // as the vault lists them
    let listed = |folder: &Path| std::fs::read_dir(folder).unwrap().map(|e| e.unwrap().file_name()).collect::<Vec<_>>();
    let changes = &state.repo().unwrap().changes;
    for name in listed(&dir).into_iter().filter(|name| name.to_str().is_some_and(|n| !n.is_ascii())) {
        let rel = Path::new(&name);
        assert!(changes.kind(rel).is_some() || changes.within(rel), "{rel:?} of {:?}", changes.files());
    }
}

/// What changes in the repository's own folder is followed where that is outside the
/// vault's: a branch checked out by another program changes no file of a vault that is a
/// folder of a larger repository, and is told all the same.
#[test]
fn a_change_of_the_repository_outside_the_vault_is_read() {
    let mut app = App::new("outside");
    let dir = app.vault("Work/Notes/V");
    let repo = app.init("Work");
    commit(&repo);
    assert_eq!(app.read(&dir).repo().unwrap().branch.as_deref(), Some("trunk"));
    let git = notes_core::vaults::real(&app.root.join("Work/.git")).unwrap();
    assert_eq!(app.git().outside.iter().map(|o| o.dir.as_path()).collect::<Vec<_>>(), [git.as_path()]);

    // (the system's report of it is the test's to make: a watch that watches nothing)
    let watch = app.git().outside[0].watch.insert(Watch::idle());
    repo.set_head("refs/heads/other").unwrap();
    watch.queue().lock().unwrap().push(git.join("HEAD"));
    let start = Instant::now();
    app.frame_at(start);
    assert_eq!(app.git().due, Some(start + SETTLE));
    app.frame_at(start + SETTLE);
    assert_eq!(app.settle().repo().unwrap().branch.as_deref(), Some("other"));
    assert_eq!(app.git().outside.len(), 1, "followed on");

    // and a vault that holds its repository has nothing outside to follow
    let own = app.vault("Own");
    app.init("Own");
    assert!(app.read(&own).repo().is_some());
    assert!(app.git().outside.is_empty());
}

/// Changes that never stop do not keep the repository from being read for ever: it is read
/// once the first of them is `SETTLE_AT_MOST` ago, and then the wait begins anew.
#[test]
fn changes_without_end_are_read_after_a_while() {
    let mut app = App::new("endless");
    let dir = app.vault("V");
    let repo = app.init("V");
    let before = app.read(&dir);
    commit(&repo);

    // a change with every frame, half of `SETTLE` apart
    let start = Instant::now();
    let step = SETTLE / 2;
    let mut frames = 0;
    while app.git().due.is_some() || frames == 0 {
        assert_eq!(*app.state(), before, "nothing was read meanwhile");
        app.core.vault.stir();
        app.frame_at(start + step * frames);
        assert!(app.git().due.is_none_or(|due| due <= start + SETTLE_AT_MOST), "never later than that");
        frames += 1;
    }
    assert_eq!(start + step * (frames - 1), start + SETTLE_AT_MOST, "read when the first change was that old, and not before");
    assert_eq!(changes(&app.settle()), []);
    // the next change waits as the first did
    let next = start + SETTLE_AT_MOST + step;
    app.core.vault.stir();
    app.frame_at(next);
    assert_eq!(app.git().due, Some(next + SETTLE));
}

/// A vault's folder that was renamed in its large and small letters alone, where the file
/// system takes both for one, is the folder git knows by the old name: its changes are told.
#[test]
fn a_vault_folder_renamed_in_its_letters_alone_tells_its_changes() {
    let mut app = App::new("letters");
    let dir = app.vault("Work/Vault");
    if !app.root.join("WORK").exists() {
        return; // (a file system that tells them apart: the folder is another one there)
    }
    let repo = app.init("Work");
    commit(&repo);
    drop(repo);
    let renamed = app.root.join("Work/vault");
    std::fs::rename(&dir, &renamed).unwrap();
    write(&renamed, "Note.md", "# Changed\n");
    write(&renamed, "Sub/New.md", "# New\n");
    let state = app.read(&renamed);
    assert_eq!(state.repo().unwrap().prefix, Path::new("vault"), "as the folder is called now");
    assert_eq!(changes(&state), [("Note.md".to_string(), Kind::Modified), ("Sub/New.md".to_string(), Kind::Added)]);
}

/// A file git was told is renamed, of which the old name holds what it held again, is new
/// under the other name and nothing else: so the next commit records it.
#[test]
fn a_staged_rename_whose_source_is_back_is_a_new_file() {
    let mut app = App::new("copied");
    let dir = app.vault("V");
    let repo = app.init("V");
    commit(&repo);
    let text = std::fs::read(dir.join("Note.md")).unwrap();
    std::fs::rename(dir.join("Note.md"), dir.join("Copy.md")).unwrap();
    let mut index = repo.index().unwrap();
    index.remove_path(Path::new("Note.md")).unwrap();
    index.add_path(Path::new("Copy.md")).unwrap();
    index.write().unwrap();
    std::fs::write(dir.join("Note.md"), text).unwrap();
    assert_eq!(changes(&app.read(&dir)), [("Copy.md".to_string(), Kind::Added)]);
}

/// A link git was never told of is told under its own name, as its folder spells it, and
/// what it leads to is not told as changed.
#[cfg(unix)]
#[test]
fn a_link_is_told_under_its_own_name() {
    let mut app = App::new("link");
    let dir = app.vault("V");
    let repo = app.init("V");
    repo.config().unwrap().set_bool("core.precomposeunicode", true).unwrap();
    commit(&repo);
    drop(repo);
    let cafe = "cafe\u{301}"; // (its accent apart)
    std::os::unix::fs::symlink("Note.md", dir.join(cafe)).unwrap();
    assert_eq!(changes(&app.read(&dir)), [(cafe.to_string(), Kind::Added)]);
}

/// Many files that git was told of and that changed again are compared with the commit in
/// one go: each is told as it is now, whatever was staged of it.
#[test]
fn many_staged_files_are_compared_with_the_commit_at_once() {
    let mut app = App::new("many");
    let dir = app.vault("V");
    let repo = app.init("V");
    let name = |i: usize| format!("N{i:03}.md");
    for i in 0..200 {
        write(&dir, &name(i), &format!("# Note {i}\n\nWhat note {i} holds.\n"));
    }
    commit(&repo);
    // each staged with another text; then every other one has its own text again
    let mut index = repo.index().unwrap();
    for i in 0..200 {
        write(&dir, &name(i), &format!("# Note {i}\n\nStaged.\n"));
        index.add_path(Path::new(&name(i))).unwrap();
        let text = if i % 2 == 0 { format!("# Note {i}\n\nWhat note {i} holds.\n") } else { format!("# Note {i}\n\nChanged again.\n") };
        write(&dir, &name(i), &text);
    }
    index.write().unwrap();
    let told = changes(&app.read(&dir));
    assert_eq!(told, (0..200).filter(|i| i % 2 == 1).map(|i| (name(i), Kind::Modified)).collect::<Vec<_>>());
}

/// What changes in the repository's folder outside the vault between the first reading and
/// the watch on that folder is not missed: once the watch is in place, the repository is
/// read once more. (Another branch with the same files changes nothing a report tells.)
#[test]
fn the_repository_is_read_again_once_its_folder_is_watched() {
    let mut app = App::new("gap");
    let dir = app.vault("Work/Notes/V");
    let repo = app.init("Work");
    commit(&repo);
    app.open(&dir);
    app.frame();
    // the worker has read it, and no frame has taken that in: now the branch is another
    app.woken();
    repo.set_head("refs/heads/other").unwrap();
    app.frame();
    assert_eq!(app.state().repo().unwrap().branch.as_deref(), Some("trunk"), "as it was read");
    assert_eq!(app.settle().repo().unwrap().branch.as_deref(), Some("other"));
}

/// A new file git was told of, which an ignore rule matches since, is told as new: the
/// next commit holds it.
#[test]
fn a_staged_file_that_is_ignored_since_is_told() {
    let mut app = App::new("ignored-since");
    let dir = app.vault("V");
    let repo = app.init("V");
    commit(&repo);
    write(&dir, "Scan.pdf", "pages");
    let mut index = repo.index().unwrap();
    index.add_path(Path::new("Scan.pdf")).unwrap();
    index.write().unwrap();
    write(&dir, ".gitignore", "*.pdf\n");
    assert_eq!(changes(&app.read(&dir)), [(".gitignore".to_string(), Kind::Added), ("Scan.pdf".to_string(), Kind::Added)]);
}

/// A note that is a link now is told as changed, also where something else is staged.
#[cfg(unix)]
#[test]
fn a_note_that_became_a_link_is_told_as_changed() {
    let mut app = App::new("became-link");
    let dir = app.vault("V");
    let repo = app.init("V");
    commit(&repo);
    write(&dir, "Other.md", "other");
    let mut index = repo.index().unwrap();
    index.add_path(Path::new("Other.md")).unwrap();
    index.write().unwrap();
    std::fs::remove_file(dir.join("Note.md")).unwrap();
    std::os::unix::fs::symlink("Other.md", dir.join("Note.md")).unwrap();
    assert_eq!(changes(&app.read(&dir)), [("Note.md".to_string(), Kind::Modified), ("Other.md".to_string(), Kind::Added)]);
}
