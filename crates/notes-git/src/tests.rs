//! The tests of git for a vault: repositories a test makes in folders of its own, read
//! through the core as the app reads them (`Core::tick`). None looks at a repository of the
//! machine, and none depends on how long anything took: a test takes a frame when the worker
//! woke it (`App::settle`), as the app does, and never by itself.
use crate::test_hooks::{
    Woken, at, commit_in, commit_with, fetched, held_at, init_in, own_settings, waker, who,
};
use crate::work::{Done, Job};
use crate::{Git, install};
use git2::Repository;
use notes_core::app::Core;
use notes_core::git::{
    Changes, FileChange, Kind, Problem, Repo, SETTLE, SETTLE_AT_MOST, State, Upstream,
};
use notes_core::test_hooks::{DATA_DIR, DENY_WATCH};
use notes_core::vault::Effect;
use notes_core::watch::Watch;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Folders for one test with the app and its git on them, gone again at its end.
struct App {
    root: PathBuf,
    core: Core,
    woken: Woken,
    /// The wakes, counted against what the worker told (`Git::told`): every thing it tells
    /// comes with a wake, and a frame takes in all it told by then — more than the one
    /// thing it was woken for, where the worker was quick (also what the frame asked for
    /// itself). How many wakes are on their way, or there, for what a frame took in
    /// without having been woken for it: let pass by `woken`.
    owed: u64,
    /// how many things frames took in without having been woken for them, which nobody
    /// waited for yet: `woken` waits for none, while there are (`settle` takes the next
    /// thing the worker tells, also one a frame took in before)
    unclaimed: u64,
    /// `woken` took a wake for what is not taken in yet: the next frame takes it in
    prepaid: bool,
}

impl App {
    fn new(name: &str) -> App {
        own_settings();
        let root = notes_core::test_hooks::temp_dir()
            .join(format!("nv-git-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        DATA_DIR.set(Some(root.join("data")));
        // (only the test changes its vaults, and only the worker wakes the app)
        DENY_WATCH.set(true);
        let mut core = Core::default();
        let woken;
        (core.wake, woken) = waker();
        install(&mut core);
        App {
            root,
            core,
            woken,
            owed: 0,
            unclaimed: 0,
            prepaid: false,
        }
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
        init_in(&self.root.join(rel))
    }

    fn open(&mut self, dir: &Path) {
        self.core.open_vault(dir.to_path_buf(), &mut ());
    }

    fn state(&self) -> &State {
        self.core
            .git
            .as_ref()
            .expect("the git that was installed")
            .state()
    }

    fn git(&mut self) -> &mut Git {
        let host: &mut dyn std::any::Any = self
            .core
            .git
            .as_deref_mut()
            .expect("the git that was installed");
        host.downcast_mut().expect("the git that was installed")
    }

    /// One frame.
    fn frame(&mut self) {
        self.frame_at(Instant::now());
    }

    /// One frame at `now`: what it asks of the frontend.
    fn frame_at(&mut self, now: Instant) -> Vec<Effect> {
        self.frame_with(now, &mut ())
    }

    /// One frame at `now` with `docs`: what it asks of the frontend. What it takes in of
    /// what the worker told is counted (`owed`, `unclaimed`).
    fn frame_with(&mut self, now: Instant, docs: &mut dyn notes_core::vault::Docs) -> Vec<Effect> {
        let before = self.taken();
        let fx = self.core.tick(now, docs);
        let mut taken = self.taken().saturating_sub(before);
        // (the one it was woken for; none was: what is not the worker's woke the app — the
        // agent, say)
        if std::mem::take(&mut self.prepaid) && taken > 0 {
            taken -= 1;
        }
        self.owed += taken;
        self.unclaimed += taken;
        fx
    }

    /// The worker wakes the app, which takes a frame for it, as one of the frames a test
    /// takes until something is so (`until`): what that asks of the frontend. All the
    /// frame took in is what the test waited for (the condition looks at it): nothing of
    /// it is left for the next `settle`.
    fn woken_frame(&mut self, now: Instant, docs: &mut dyn notes_core::vault::Docs) -> Vec<Effect> {
        self.woken();
        let fx = self.frame_with(now, docs);
        self.unclaimed = 0;
        fx
    }

    /// How many things the worker told have been taken in (`Git::told`).
    fn taken(&self) -> u64 {
        self.core
            .git
            .as_deref()
            .and_then(|host| (host as &dyn std::any::Any).downcast_ref::<Git>())
            .map_or(0, |git| git.told)
    }

    /// The worker wakes the app, which takes one frame for it: what is known then. A job
    /// whose end the worker did not tell fails the test here.
    fn settle(&mut self) -> State {
        self.woken();
        self.frame();
        self.state().clone()
    }

    /// The worker wakes the app: it told the end of a job, which no frame has taken in yet
    /// — or a frame took it in already, unwoken, and nobody waited for it yet (`unclaimed`).
    /// The wakes for what frames took in already are let pass (`owed`).
    fn woken(&mut self) {
        if self.unclaimed > 0 {
            self.unclaimed -= 1;
            return;
        }
        loop {
            self.woken.wait();
            if self.owed == 0 {
                self.prepaid = true;
                return;
            }
            self.owed -= 1;
        }
    }

    /// The vault in `dir` is opened, and its folder looked at.
    fn read(&mut self, dir: &Path) -> State {
        self.open(dir);
        assert_eq!(
            *self.state(),
            State::Unknown,
            "nothing of the last vault is told"
        );
        self.frame();
        // (a repository with folders outside the vault's is read once more, when the
        // watch on those is in place: asked for with the frame that takes the first in)
        self.until(|app| *app.state() != State::Unknown);
        self.read_in();
        self.state().clone()
    }

    /// The history of the file at `rel` is asked for.
    fn follow(&mut self, rel: &str) {
        let mut host = self.core.git.take().expect("the git that was installed");
        host.follow(&self.core, rel.into());
        self.core.git = Some(host);
    }

    /// The next page of the history is asked for.
    fn more(&mut self) {
        let mut host = self.core.git.take().expect("the git that was installed");
        host.more(&self.core);
        self.core.git = Some(host);
    }

    fn log(&self) -> &notes_core::git::Log {
        self.core.git_log().expect("a history that was asked for")
    }

    /// The first lines of the commits of the history, as far as it is read.
    fn told(&self) -> Vec<&str> {
        self.log()
            .commits
            .iter()
            .map(|c| c.summary.as_str())
            .collect()
    }

    /// The history of the file at `rel`, its first page, when it is read.
    fn history(&mut self, rel: &str) -> Vec<String> {
        self.follow(rel);
        assert!(self.log().reading && self.log().rel == Path::new(rel));
        // (the app can be woken for something else first: a reading of the repository)
        self.until(|app| !app.log().reading);
        assert!(
            !self.log().reading && self.log().problem.is_none(),
            "{:?}",
            self.log()
        );
        self.told().into_iter().map(str::to_string).collect()
    }

    /// What changed in the file at `rel` is asked for (`rev`: in that commit).
    fn compare(&mut self, rel: &str, rev: Option<&str>) {
        let mut host = self.core.git.take().expect("the git that was installed");
        host.compare(&self.core, rel.into(), rev.map(str::to_string));
        self.core.git = Some(host);
    }

    /// What is held of that.
    fn held(&self, rel: &str, rev: Option<&str>) -> &notes_core::git::DiffOf {
        self.core
            .git_diff(Path::new(rel), rev)
            .expect("a comparison that was asked for")
    }

    /// What changed in the file at `rel`, when it is read.
    fn diff(&mut self, rel: &str, rev: Option<&str>) -> notes_core::git::FileDiff {
        self.compare(rel, rev);
        assert!(self.held(rel, rev).reading);
        self.until(|app| !app.held(rel, rev).reading);
        let held = self.held(rel, rev);
        assert!(
            !held.reading && !held.stale && held.problem.is_none(),
            "{held:?}"
        );
        held.diff.clone().expect("what was read")
    }

    /// A command, as a frontend sends it: what it tells the user of.
    fn run(&mut self, command: notes_core::command::Command) -> Vec<String> {
        let fx = self.core.run(command, &mut ());
        fx.into_iter()
            .filter_map(|e| {
                if let notes_core::vault::Effect::Error { msg, .. } = e {
                    Some(msg)
                } else {
                    None
                }
            })
            .collect()
    }

    /// Commit all with `message`, as a frontend asks for it.
    fn commit(&mut self, message: &str) -> Vec<String> {
        self.run(notes_core::command::Command::GitCommit {
            message: message.into(),
        })
    }

    /// The worker wakes the app, which takes one frame for it: what that frame tells the user.
    fn said(&mut self) -> Vec<String> {
        self.woken();
        let fx = self.frame_at(Instant::now());
        fx.into_iter()
            .filter_map(|e| match e {
                notes_core::vault::Effect::Error { msg, .. } => Some(msg),
                // (what a dialog says: what was being done, and why not)
                notes_core::vault::Effect::GitProblem { title, detail } => {
                    Some(format!("{title} {detail}"))
                }
                _ => None,
            })
            .collect()
    }

    /// What became of the last thing that changes the repository.
    fn outcome(&self) -> notes_core::git::Outcome {
        self.core
            .git_outcome()
            .expect("something that was done")
            .1
            .clone()
    }

    /// The commit is made and the repository read again: the commit's name.
    fn committed(&mut self, message: &str) -> String {
        let before = self.git().statuses;
        assert_eq!(self.commit(message), [""; 0]);
        assert_eq!(self.core.git_doing(), Some(notes_core::git::Doing::Commit));
        self.until(|app| app.core.git_doing().is_none());
        let notes_core::git::Outcome::Committed {
            id,
            short,
            note: None,
        } = self.outcome()
        else {
            panic!("{:?}", self.outcome())
        };
        assert!(id.starts_with(&short));
        self.read_after(before);
        id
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

fn commit(repo: &Repository) -> git2::Oid {
    commit_in(repo)
}

/// The file `rel` below `dir` holds `text` from now on.
fn write(dir: &Path, rel: &str, text: &str) {
    let path = dir.join(rel);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

/// A repository as it is read where nothing is changed and no remote is followed.
fn clean(root: PathBuf, prefix: &str, branch: Option<&str>) -> Repo {
    Repo {
        root,
        prefix: prefix.split('/').filter(|part| !part.is_empty()).collect(),
        branch: branch.map(str::to_string),
        upstream: None,
        remote: None,
        remote_host: None,
        lfs: false,
        merging: false,
        merge: None,
        head: None,
        stale: false,
        conflicts_outside: vec![],
        changes: Changes::default(),
        incoming: Default::default(),
    }
}

/// The branch that is followed as a test names it: its name and how far it is apart, not
/// the commit it stands at (`Upstream::tip`).
fn apart(upstream: &Option<Upstream>) -> Option<(&str, usize, usize)> {
    upstream
        .as_ref()
        .map(|upstream| (upstream.name.as_str(), upstream.ahead, upstream.behind))
}

/// As `clean`, with the note every vault of a test has, which git was never told of.
fn fresh(root: PathBuf, prefix: &str, branch: Option<&str>) -> Repo {
    Repo {
        changes: Changes::new(vec![FileChange {
            rel: "Note.md".into(),
            kind: Kind::Added,
        }]),
        ..clean(root, prefix, branch)
    }
}

/// The changes `state` tells, with their paths as git spells them.
fn changes(state: &State) -> Vec<(String, Kind)> {
    let repo = state
        .repo()
        .unwrap_or_else(|| panic!("a repository that was read: {state:?}"));
    repo.changes
        .files()
        .iter()
        .map(|c| (c.rel.to_str().unwrap().replace('\\', "/"), c.kind))
        .collect()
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
    let on_trunk = State::Repo(Box::new(fresh(root.clone(), "", Some("trunk"))));
    assert_eq!(app.read(&dir), on_trunk);

    let first = commit(&repo);
    repo.set_head_detached(first).unwrap();
    app.refresh();
    assert_eq!(*app.state(), on_trunk, "nothing was read yet");
    assert_eq!(
        app.settle(),
        State::Repo(Box::new(Repo {
            head: Some(first.to_string()),
            ..clean(root, "", None)
        }))
    );
}

/// A vault in a folder of a larger repository is told with where it is in that.
#[test]
fn a_vault_below_a_repository_is_told_with_its_place() {
    let mut app = App::new("below");
    let dir = app.vault("Work/Notes/V");
    app.init("Work");
    let root = notes_core::vaults::real(&app.root.join("Work")).unwrap();
    assert_eq!(
        app.read(&dir),
        State::Repo(Box::new(fresh(root, "Notes/V", Some("trunk"))))
    );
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
    let late = || Done::Status {
        visit: earlier,
        serial: 0,
        read: crate::repo::Read {
            state: State::NoRepo,
            watch: vec![],
            head: None,
            passing: false,
        },
    };
    app.open(&versioned);
    app.git().take(late(), || {});
    assert_eq!(
        *app.state(),
        State::Unknown,
        "that was read before the vault was left"
    );
    app.frame();
    app.git().take(late(), || {});
    assert_ne!(
        *app.state(),
        State::NoRepo,
        "that was read before the vault was left"
    );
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
    app.git()
        .worker
        .as_ref()
        .expect("the worker that read it")
        .ask(Job::Panic);
    assert_eq!(
        app.settle(),
        State::Failed(Problem::Other("Git stopped working unexpectedly.".into()))
    );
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
    assert!(
        matches!(app.read(&dir), State::Failed(_)),
        "{:?}",
        app.state()
    );
}

/// A branch whose name is no UTF-8 (git takes it) is told with what cannot be read replaced:
/// the repository is read all the same.
/// (Not on Windows: a branch is a file of its name, and Windows makes no file whose name is
/// no Unicode — the situation cannot be set up there.)
#[cfg(not(windows))]
#[test]
fn a_branch_whose_name_is_no_utf8_is_told() {
    let mut app = App::new("bytes");
    let dir = app.vault("V");
    app.init("V");
    std::fs::write(dir.join(".git").join("HEAD"), b"ref: refs/heads/caf\xe9\n").unwrap();
    let root = notes_core::vaults::real(&dir).unwrap();
    assert_eq!(
        app.read(&dir),
        State::Repo(Box::new(fresh(root, "", Some("caf\u{fffd}"))))
    );
}

/// Every kind of change is told, once per file and as the next commit would record it,
/// whether git was told of it (staged) or not; a folder git knows nothing of is told file
/// by file, and what the vault's `.gitignore` names is not told at all.
#[test]
fn the_changes_of_the_vault_are_told_each_by_its_kind() {
    let mut app = App::new("kinds");
    let dir = app.vault("V");
    let repo = app.init("V");
    for name in [
        "Changed",
        "Gone",
        "Old name",
        "Unstaged",
        "Unstaged and changed",
        "Staged away",
        "Restored",
        "Changed twice",
        "Back",
    ] {
        write(
            &dir,
            &format!("{name}.md"),
            &format!("# {name}\n\nWhat the note called {name} holds, at some length.\n"),
        );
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
    write(
        &dir,
        "Unstaged and changed.md",
        "# Unstaged and changed\n\nAnother text.\n",
    );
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
    assert_eq!(
        changes(&state),
        told.map(|(rel, kind)| (rel.to_string(), kind))
    );
    let changes = &state.repo().unwrap().changes;
    assert_eq!(
        (
            changes.kind(Path::new("Changed.md")),
            changes.kind(Path::new("Note.md"))
        ),
        (Some(Kind::Modified), None)
    );
    assert!(
        changes.within(Path::new("Folder"))
            && changes.within(Path::new("Folder/Deep"))
            && !changes.within(Path::new("Cache"))
    );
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
    for rel in [
        "Outside.md",
        "Notes/Beside.md",
        "Notes/V2/Other vault.md",
        "Notes/V/Note.md",
    ] {
        write(&work, rel, "# Changed\n");
    }
    write(&work, "New outside.md", "# New outside\n");
    write(&dir, "Sub/New inside.md", "# New inside\n");
    assert_eq!(
        changes(&app.read(&dir)),
        [
            ("Note.md".to_string(), Kind::Modified),
            ("Sub/New inside.md".to_string(), Kind::Added)
        ]
    );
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
    assert_eq!(
        apart(&app.read(&dir).repo().unwrap().upstream),
        None,
        "the branch follows none"
    );

    // the remote takes two commits, and the branch here goes another way after the first
    write(&dir, "Second.md", "# Second\n");
    commit(&repo);
    origin
        .push(&["refs/heads/trunk:refs/heads/trunk"], None)
        .unwrap();
    repo.find_branch("trunk", git2::BranchType::Local)
        .unwrap()
        .set_upstream(Some("origin/trunk"))
        .unwrap();
    app.refresh();
    assert_eq!(
        apart(&app.settle().repo().unwrap().upstream),
        Some(("origin/trunk", 0, 0))
    );

    repo.reference("refs/heads/trunk", first, true, "back to the first")
        .unwrap();
    for name in ["Third", "Fourth"] {
        write(&dir, &format!("{name}.md"), "# Here alone\n");
        commit(&repo);
    }
    app.refresh();
    assert_eq!(
        apart(&app.settle().repo().unwrap().upstream),
        Some(("origin/trunk", 2, 1))
    );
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
        let mut tree = repo
            .treebuilder(Some(&repo.find_commit(base).unwrap().tree().unwrap()))
            .unwrap();
        tree.insert(
            "Note.md",
            repo.blob(b"# Note\n\ntheirs\n").unwrap(),
            0o100_644,
        )
        .unwrap();
        let tree = repo.find_tree(tree.write().unwrap()).unwrap();
        repo.commit(
            Some("refs/heads/other"),
            &who(),
            &who(),
            "theirs",
            &tree,
            &[&repo.find_commit(base).unwrap()],
        )
        .unwrap()
    };
    write(&dir, "Note.md", "# Note\n\nours\n");
    commit(&repo);
    repo.merge(&[&repo.find_annotated_commit(theirs).unwrap()], None, None)
        .unwrap();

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

    let wakes_after = |fx: &[Effect]| {
        fx.iter()
            .filter_map(|e| {
                if let Effect::WakeAfter(wait) = e {
                    Some(*wait)
                } else {
                    None
                }
            })
            .collect::<Vec<_>>()
    };
    let start = Instant::now();
    assert_eq!(
        (wakes_after(&app.frame_at(start)), app.git().due),
        (vec![], None),
        "nothing changed"
    );
    app.core.vault.stir();
    assert_eq!(
        (wakes_after(&app.frame_at(start)), app.git().due),
        (vec![SETTLE], Some(start + SETTLE))
    );
    app.core.vault.stir();
    assert_eq!(
        (
            wakes_after(&app.frame_at(start + SETTLE / 2)),
            app.git().due
        ),
        (vec![SETTLE], Some(start + SETTLE * 3 / 2)),
        "the later change moves it on"
    );
    assert_eq!(
        (wakes_after(&app.frame_at(start + SETTLE)), app.git().due),
        (vec![SETTLE / 2], Some(start + SETTLE * 3 / 2))
    );
    assert_eq!(*app.state(), before, "nothing was read meanwhile");
    assert_eq!(
        (
            wakes_after(&app.frame_at(start + SETTLE * 3 / 2)),
            app.git().due
        ),
        (vec![], None),
        "it is read now"
    );
    assert_eq!(changes(&app.settle()), []);
    assert_eq!(
        (
            wakes_after(&app.frame_at(start + SETTLE * 4)),
            app.git().due
        ),
        (vec![], None),
        "and not again"
    );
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
    std::fs::File::options()
        .write(true)
        .open(dir.join("Note.md"))
        .unwrap()
        .set_modified(touched)
        .unwrap();
    write(&dir, "New.md", "# New\n");
    drop(repo);
    let before = files(&dir.join(".git"));
    assert_eq!(
        changes(&app.read(&dir)),
        [("New.md".to_string(), Kind::Added)]
    );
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
    repo.config()
        .unwrap()
        .set_bool("core.precomposeunicode", true)
        .unwrap();
    write(&dir, &format!("{hoehe}/Gone.md"), "# Gone\n");
    write(&dir, &format!("{uber}.md"), "# Über\n");
    commit(&repo);
    drop(repo);
    write(&dir, &format!("{uber}.md"), "# Changed\n");
    write(&dir, &format!("{uber}/Neu.md"), "# Neu\n");
    std::fs::remove_file(dir.join(hoehe).join("Gone.md")).unwrap();

    let state = app.read(&dir);
    let told = [
        (format!("{hoehe}/Gone.md"), Kind::Deleted),
        (format!("{uber}/Neu.md"), Kind::Added),
        (format!("{uber}.md"), Kind::Modified),
    ];
    assert_eq!(changes(&state), told);
    // as the vault lists them
    let listed = |folder: &Path| {
        std::fs::read_dir(folder)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect::<Vec<_>>()
    };
    let changes = &state.repo().unwrap().changes;
    for name in listed(&dir)
        .into_iter()
        .filter(|name| name.to_str().is_some_and(|n| !n.is_ascii()))
    {
        let rel = Path::new(&name);
        assert!(
            changes.kind(rel).is_some() || changes.within(rel),
            "{rel:?} of {:?}",
            changes.files()
        );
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
    assert_eq!(
        app.read(&dir).repo().unwrap().branch.as_deref(),
        Some("trunk")
    );
    let git = notes_core::vaults::real(&app.root.join("Work/.git")).unwrap();
    assert_eq!(
        app.git()
            .outside
            .iter()
            .map(|o| o.dir.as_path())
            .collect::<Vec<_>>(),
        [git.as_path()]
    );

    // (the system's report of it is the test's to make: a watch that watches nothing)
    let watch = app.git().outside[0].watch.insert(Watch::idle());
    repo.set_head("refs/heads/other").unwrap();
    watch.queue().lock().unwrap().push(git.join("HEAD"));
    let start = Instant::now();
    app.frame_at(start);
    assert_eq!(app.git().due, Some(start + SETTLE));
    app.frame_at(start + SETTLE);
    assert_eq!(
        app.settle().repo().unwrap().branch.as_deref(),
        Some("other")
    );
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
        assert!(
            app.git()
                .due
                .is_none_or(|due| due <= start + SETTLE_AT_MOST),
            "never later than that"
        );
        frames += 1;
    }
    assert_eq!(
        start + step * (frames - 1),
        start + SETTLE_AT_MOST,
        "read when the first change was that old, and not before"
    );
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
    assert_eq!(
        state.repo().unwrap().prefix,
        Path::new("vault"),
        "as the folder is called now"
    );
    assert_eq!(
        changes(&state),
        [
            ("Note.md".to_string(), Kind::Modified),
            ("Sub/New.md".to_string(), Kind::Added)
        ]
    );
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
    assert_eq!(
        changes(&app.read(&dir)),
        [("Copy.md".to_string(), Kind::Added)]
    );
}

/// A link git was never told of is told under its own name, as its folder spells it, and
/// what it leads to is not told as changed.
#[cfg(unix)]
#[test]
fn a_link_is_told_under_its_own_name() {
    let mut app = App::new("link");
    let dir = app.vault("V");
    let repo = app.init("V");
    repo.config()
        .unwrap()
        .set_bool("core.precomposeunicode", true)
        .unwrap();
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
        write(
            &dir,
            &name(i),
            &format!("# Note {i}\n\nWhat note {i} holds.\n"),
        );
    }
    commit(&repo);
    // each staged with another text; then every other one has its own text again
    let mut index = repo.index().unwrap();
    for i in 0..200 {
        write(&dir, &name(i), &format!("# Note {i}\n\nStaged.\n"));
        index.add_path(Path::new(&name(i))).unwrap();
        let text = if i % 2 == 0 {
            format!("# Note {i}\n\nWhat note {i} holds.\n")
        } else {
            format!("# Note {i}\n\nChanged again.\n")
        };
        write(&dir, &name(i), &text);
    }
    index.write().unwrap();
    let told = changes(&app.read(&dir));
    assert_eq!(
        told,
        (0..200)
            .filter(|i| i % 2 == 1)
            .map(|i| (name(i), Kind::Modified))
            .collect::<Vec<_>>()
    );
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
    // (the first reading waits until the second has a hold of its own: the frame that takes
    // the first in asks for the second, which waits for that frame to be over — the worker
    // could be done with it before the frame is, which would take it in too)
    let (first, go) = held_at(&dir, "status");
    app.open(&dir);
    app.frame();
    first.recv().unwrap();
    let (second, again) = held_at(&dir, "status");
    go.send(()).unwrap();
    // the worker has read it, and no frame has taken that in: now the branch is another
    app.woken();
    repo.set_head("refs/heads/other").unwrap();
    app.frame();
    assert_eq!(
        app.state().repo().unwrap().branch.as_deref(),
        Some("trunk"),
        "as it was read"
    );
    second.recv().unwrap();
    again.send(()).unwrap();
    assert_eq!(
        app.settle().repo().unwrap().branch.as_deref(),
        Some("other")
    );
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
    assert_eq!(
        changes(&app.read(&dir)),
        [
            (".gitignore".to_string(), Kind::Added),
            ("Scan.pdf".to_string(), Kind::Added)
        ]
    );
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
    assert_eq!(
        changes(&app.read(&dir)),
        [
            ("Note.md".to_string(), Kind::Modified),
            ("Other.md".to_string(), Kind::Added)
        ]
    );
}

/// The history of a file has the commits that changed it, the newest first, each with who
/// made it and when, and none of the commits that changed other files; a file git was never
/// told of has none.
#[test]
fn the_history_of_a_file_has_the_commits_that_changed_it() {
    let mut app = App::new("log");
    let dir = app.vault("V");
    let repo = app.init("V");
    write(&dir, "Other.md", "# Other\n");
    commit_with(&repo, "both are new", 100);
    write(&dir, "Other.md", "# Other, changed\n");
    commit_with(&repo, "the other one", 200);
    write(&dir, "Note.md", "# Note, changed\n");
    commit_with(&repo, "the note", 300);
    std::fs::remove_file(dir.join("Note.md")).unwrap();
    commit_with(&repo, "the note is gone", 400);
    write(&dir, "Note.md", "# Note, again\n");
    let last = commit_with(&repo, "the note is back", 500);
    write(&dir, "New.md", "# New\n");
    app.read(&dir);
    assert_eq!(app.core.git_log(), None, "none was asked for");

    assert_eq!(
        app.history("Note.md"),
        [
            "the note is back",
            "the note is gone",
            "the note",
            "both are new"
        ]
    );
    let newest = &app.log().commits[0];
    assert_eq!(
        (newest.id.as_str(), newest.author.as_str(), newest.time),
        (last.to_string().as_str(), "Test", 500)
    );
    assert!(
        newest.id.starts_with(&newest.short) && (4..40).contains(&newest.short.len()),
        "{newest:?}"
    );
    assert!(!app.log().more && !app.log().stale);
    assert_eq!(app.history("Other.md"), ["the other one", "both are new"]);
    assert_eq!(app.history("New.md"), [""; 0], "git was never told of it");
    assert_eq!(app.history("Not there.md"), [""; 0]);
}

/// A long history is read a page at a time, the next when it is asked for; while the worker
/// waits at the end of a page, and while it reads, the status is read as ever.
#[test]
fn a_long_history_is_read_in_pages() {
    use notes_core::git::LOG_PAGE;
    let mut app = App::new("pages");
    let dir = app.vault("V");
    let repo = app.init("V");
    // (more commits than are looked at in one go, every other one of the note)
    let all = LOG_PAGE * 5;
    for i in 0..all {
        write(
            &dir,
            if i % 2 == 0 { "Note.md" } else { "Other.md" },
            &format!("{i}\n"),
        );
        commit_with(&repo, &format!("commit {i}"), i as i64);
    }
    app.read(&dir);
    let page = |from: usize, to: usize| {
        (from..to)
            .map(|k| format!("commit {}", all - 2 - 2 * k))
            .collect::<Vec<_>>()
    };
    assert_eq!(app.history("Note.md"), page(0, LOG_PAGE));
    assert!(app.log().more);

    // the worker waits for the next page to be asked for, and reads the status meanwhile
    write(&dir, "New.md", "# New\n");
    app.refresh();
    assert_eq!(
        changes(&app.settle()),
        [("New.md".to_string(), Kind::Added)]
    );
    assert_eq!(app.told(), page(0, LOG_PAGE), "the history is as it was");

    app.more();
    assert!(app.log().reading);
    app.more(); // (asked twice: read once)
    app.settle();
    assert_eq!(app.told(), page(0, 2 * LOG_PAGE));
    assert!(app.log().more && !app.log().reading);
    app.more();
    app.settle();
    assert_eq!(app.told(), page(0, all / 2));
    assert!(!app.log().more && !app.log().reading);
    let read = app.core.git.as_ref().unwrap().rev();
    app.more();
    assert!(
        !app.log().reading && app.core.git.as_ref().unwrap().rev() == read,
        "there is no more to ask for"
    );
}

/// A merge is in the history of a file where the file is in none of the commits it joins;
/// one that took a side's file as it was is not.
#[test]
fn a_merge_is_in_the_history_of_a_file_it_changed() {
    let mut app = App::new("log-merge");
    let dir = app.vault("V");
    let repo = app.init("V");
    write(&dir, "Side.md", "# Side\n");
    let base = repo.find_commit(commit_with(&repo, "base", 100)).unwrap();
    // a tree as `of`, with the file `name` holding `text`
    let with = |of: &git2::Commit, name: &str, text: &str| {
        let mut tree = repo.treebuilder(Some(&of.tree().unwrap())).unwrap();
        tree.insert(name, repo.blob(text.as_bytes()).unwrap(), 0o100_644)
            .unwrap();
        repo.find_tree(tree.write().unwrap()).unwrap()
    };
    let commit =
        |branch: &str, time: i64, message: &str, tree: &git2::Tree, parents: &[&git2::Commit]| {
            repo.find_commit(
                repo.commit(Some(branch), &at(time), &at(time), message, tree, parents)
                    .unwrap(),
            )
            .unwrap()
        };
    let (trunk, other) = ("refs/heads/trunk", "refs/heads/other");
    // each side changes a file of its own, and the merge takes both as they are
    let theirs = commit(
        other,
        200,
        "theirs: the side",
        &with(&base, "Side.md", "# Side, theirs\n"),
        &[&base],
    );
    let ours = commit(
        trunk,
        300,
        "ours: the note",
        &with(&base, "Note.md", "# Note, ours\n"),
        &[&base],
    );
    let joined = commit(
        trunk,
        400,
        "merge",
        &with(&ours, "Side.md", "# Side, theirs\n"),
        &[&ours, &theirs],
    );
    // both sides change the note, and the merge makes a third text of it
    let theirs = commit(
        other,
        500,
        "theirs: the note",
        &with(&joined, "Note.md", "# Note, theirs\n"),
        &[&theirs],
    );
    let ours = commit(
        trunk,
        600,
        "ours: the note again",
        &with(&joined, "Note.md", "# Note, ours again\n"),
        &[&joined],
    );
    commit(
        trunk,
        700,
        "merge of both",
        &with(&ours, "Note.md", "# Note, of both\n"),
        &[&ours, &theirs],
    );
    repo.checkout_head(Some(git2::build::CheckoutBuilder::new().force()))
        .unwrap();

    app.read(&dir);
    assert_eq!(
        app.history("Note.md"),
        [
            "merge of both",
            "ours: the note again",
            "theirs: the note",
            "ours: the note",
            "base"
        ]
    );
    assert_eq!(app.history("Side.md"), ["theirs: the side", "base"]);
}

/// The history of a file of a vault below a larger repository is that of the file in the
/// vault, not of one of its name elsewhere; and a file is found in the history under the
/// name git has for it, where the folder spells it another way (a Mac's: the letter and its
/// accent apart).
#[test]
fn the_history_is_of_the_file_as_the_repository_has_it() {
    let mut app = App::new("log-place");
    let (cafe, uber) = ("Cafe\u{301}", "U\u{308}ber");
    let dir = app.vault(&format!("Work/{cafe}"));
    let repo = app.init("Work");
    repo.config()
        .unwrap()
        .set_bool("core.precomposeunicode", true)
        .unwrap();
    let work = app.root.join("Work");
    write(&work, "Note.md", "# Outside\n");
    write(&dir, &format!("{uber}/{uber}.md"), "# Über\n");
    commit_with(&repo, "all new", 100);
    write(&work, "Note.md", "# Outside, changed\n");
    commit_with(&repo, "the note outside", 200);
    write(&dir, "Note.md", "# Inside, changed\n");
    commit_with(&repo, "the note inside", 300);
    write(&dir, &format!("{uber}/{uber}.md"), "# Über, changed\n");
    commit_with(&repo, "the one with the accents", 400);
    app.read(&dir);
    assert_eq!(app.history("Note.md"), ["the note inside", "all new"]);
    assert_eq!(
        app.history(&format!("{uber}/{uber}.md")),
        ["the one with the accents", "all new"]
    );
}

/// Another file that is asked for takes the place of the one whose history is read or
/// waits at a page: nothing more of that one is told. Nor is anything of it after another
/// vault was opened.
#[test]
fn another_file_takes_the_place_of_the_history_that_is_read() {
    use notes_core::git::LOG_PAGE;
    let mut app = App::new("log-other");
    let (dir, plain) = (app.vault("V"), app.vault("Plain"));
    let repo = app.init("V");
    write(&dir, "Other.md", "# Other\n");
    for i in 0..LOG_PAGE + 5 {
        write(&dir, "Note.md", &format!("{i}\n"));
        commit_with(&repo, &format!("commit {i}"), i as i64);
    }
    app.read(&dir);
    assert_eq!(app.history("Note.md").len(), LOG_PAGE);
    let earlier = app.git().serial;
    assert_eq!(app.history("Other.md"), ["commit 0"]);
    // (as if the worker had told a page of the first one only now)
    let late = crate::repo::Page {
        commits: app.log().commits.clone(),
        more: true,
        head: None,
        problem: None,
        looked: 0,
    };
    app.git().take(
        Done::Log {
            serial: earlier,
            first: false,
            page: late,
        },
        || {},
    );
    assert_eq!(app.told(), ["commit 0"]);
    // and the worker reads on for the one that is wanted now
    assert_eq!(app.history("Note.md").len(), LOG_PAGE);
    app.more();
    app.settle();
    assert_eq!(app.told().len(), LOG_PAGE + 5);

    assert_eq!(app.read(&plain), State::NoRepo);
    assert_eq!(app.core.git_log(), None, "of the last vault");
    app.follow("Note.md");
    assert_eq!(app.core.git_log(), None, "no repository, no history");
}

/// A history is as the repository was when it was read: once another commit is checked
/// out, it says so (and a panel that shows it asks again), and read again it has the commit.
#[test]
fn a_history_is_read_again_when_the_repository_has_a_new_commit() {
    let mut app = App::new("log-new");
    let dir = app.vault("V");
    let repo = app.init("V");
    commit_with(&repo, "first", 100);
    app.read(&dir);
    let note = Path::new("Note.md");
    assert!(app.core.git_log_due(note), "none is held");
    assert_eq!(app.history("Note.md"), ["first"]);
    assert!(!app.core.git_log_due(note) && app.core.git_log_due(Path::new("Other.md")));

    // the status is read again, and nothing moved: the history stands
    write(&dir, "Note.md", "# Note, changed\n");
    app.refresh();
    app.settle();
    assert!(!app.log().stale && !app.core.git_log_due(note));
    // a commit made by another program
    commit_with(&repo, "second", 200);
    app.refresh();
    app.settle();
    assert!(app.log().stale && app.core.git_log_due(note));
    assert_eq!(app.told(), ["first"], "as it was read, meanwhile");
    app.follow("Note.md");
    assert_eq!(app.told(), ["first"], "and while it is read again");
    assert!(!app.core.git_log_due(note), "it is being read");
    app.settle();
    assert_eq!(app.told(), ["second", "first"]);
    assert!(!app.log().stale && !app.core.git_log_due(note));
}

/// A history that cannot be read says why, and is not asked for again and again: the panel
/// that shows it asks anew only once another commit is checked out, or for another file.
#[test]
fn a_history_that_cannot_be_read_is_not_asked_for_again() {
    let mut app = App::new("log-broken");
    let dir = app.vault("V");
    let repo = app.init("V");
    let first = commit_with(&repo, "first", 100).to_string();
    write(&dir, "Note.md", "# Note, changed\n");
    commit_with(&repo, "second", 200);
    // (the first commit is gone from the repository: its history ends in nothing)
    std::fs::remove_file(dir.join(".git/objects").join(&first[..2]).join(&first[2..])).unwrap();
    app.read(&dir);
    let note = Path::new("Note.md");
    app.follow("Note.md");
    app.settle();
    assert!(
        matches!(app.log().problem, Some(Problem::Other(_))) && !app.log().reading,
        "{:?}",
        app.log()
    );
    let asked = app.git().serial;
    for _ in 0..3 {
        app.frame();
        assert!(
            !app.log().stale && !app.core.git_log_due(note),
            "{:?}",
            app.log()
        );
    }
    app.refresh();
    app.settle();
    assert!(
        !app.core.git_log_due(note) && app.git().serial == asked && app.log().problem.is_some(),
        "the status was read again, and no commit moved"
    );
    assert!(app.core.git_log_due(Path::new("Other.md")));
    // another commit is checked out: asked for again
    write(&dir, "Note.md", "# Note, changed again\n");
    commit_with(&repo, "third", 300);
    app.refresh();
    app.settle();
    assert!(app.log().stale && app.core.git_log_due(note));
}

/// A worker that ends while a page of a history is awaited takes the history with it: it
/// is not shown as being read for ever, nor can more of it be asked of the next worker. The
/// panel that shows it asks for it anew once the repository is read again.
#[test]
fn a_history_does_not_outlive_the_worker_that_reads_it() {
    use notes_core::git::LOG_PAGE;
    let mut app = App::new("log-gone");
    let dir = app.vault("V");
    let repo = app.init("V");
    for i in 0..LOG_PAGE + 5 {
        write(&dir, "Note.md", &format!("{i}\n"));
        commit_with(&repo, &format!("commit {i}"), i as i64);
    }
    app.read(&dir);
    let note = Path::new("Note.md");
    assert_eq!(app.history("Note.md").len(), LOG_PAGE);
    // (the worker waits at the end of the page: it is given what ends it first, so that it
    // never reads the page that is asked for after that — whichever of the two threads is faster)
    app.git()
        .worker
        .as_ref()
        .expect("the worker that reads it")
        .ask(Job::Panic);
    app.more();
    assert!(app.log().reading);
    assert!(matches!(app.settle(), State::Failed(_)));
    assert_eq!(app.core.git_log(), None);
    app.more();
    assert!(
        app.core.git_log().is_none() && !app.core.git_log_due(note),
        "nothing to ask more of, and no repository that is read"
    );
    app.refresh();
    assert!(app.settle().repo().is_some());
    assert!(app.core.git_log_due(note));
    assert_eq!(app.history("Note.md").len(), LOG_PAGE);
}

/// A commit that changed nothing of a file but that it may be run is in its history, as
/// git lists it.
#[cfg(unix)]
#[test]
fn a_commit_that_made_a_file_executable_is_in_its_history() {
    use std::os::unix::fs::PermissionsExt;
    let mut app = App::new("log-mode");
    let dir = app.vault("V");
    let repo = app.init("V");
    commit_with(&repo, "the note", 100);
    std::fs::set_permissions(dir.join("Note.md"), std::fs::Permissions::from_mode(0o755)).unwrap();
    commit_with(&repo, "the note may be run", 200);
    app.read(&dir);
    assert_eq!(app.history("Note.md"), ["the note may be run", "the note"]);
}

/// A comparison as it is shown in one column: the headers, and each line with its sign and
/// its numbers in the file as it was and as it is.
fn rows(diff: &notes_core::git::FileDiff) -> Vec<String> {
    use notes_core::git::{DiffRow, Side};
    let number = |n: Option<u32>| n.map_or("-".to_string(), |n| n.to_string());
    diff.unified()
        .iter()
        .map(|row| match row {
            DiffRow::Hunk(at) => diff.header(*at).to_string(),
            DiffRow::NoNewline => "\\ No newline at end of file".to_string(),
            DiffRow::Line(at) => {
                let line = diff.line(*at);
                let sign = match line.side {
                    Side::Added => '+',
                    Side::Removed => '-',
                    Side::Context => ' ',
                };
                format!(
                    "{sign}{}/{} {}",
                    number(line.old),
                    number(line.new),
                    line.text
                )
            }
        })
        .collect()
}

/// The numbered lines `from..=to`, one to a line, with `changed` in place of the ones named.
fn text(from: u32, to: u32, changed: &[(u32, &str)]) -> String {
    (from..=to)
        .map(|n| {
            changed
                .iter()
                .find(|(at, _)| *at == n)
                .map_or(format!("line {n}\n"), |(_, text)| format!("{text}\n"))
        })
        .collect()
}

/// What a file is against the last commit is told with the lines around each change and
/// the numbers of every line, whatever of it git was told (staged) in between; a change
/// that was undone is none. Read again when it is asked for again, with what was read
/// before in sight meanwhile; and marked as of before once the repository was read again.
#[test]
fn the_changes_of_a_file_are_told_against_the_last_commit() {
    let mut app = App::new("diff");
    let dir = app.vault("V");
    let repo = app.init("V");
    write(&dir, "Note.md", &text(1, 12, &[]));
    write(&dir, "Same.md", "as it was\r\n");
    commit(&repo);
    app.read(&dir);
    assert!(
        app.core.git_diff_due(Path::new("Note.md"), None),
        "none is held"
    );
    assert!(app.diff("Note.md", None).is_empty(), "nothing changed");
    assert!(!app.core.git_diff_due(Path::new("Note.md"), None));

    // git is told of one change, and the file is changed again after that
    write(&dir, "Note.md", &text(1, 12, &[(2, "staged")]));
    let mut index = repo.index().unwrap();
    index.add_path(Path::new("Note.md")).unwrap();
    index.write().unwrap();
    write(
        &dir,
        "Note.md",
        &(text(1, 12, &[(6, "line six"), (7, "")]) + "a new last line\n"),
    );
    write(&dir, "Same.md", "changed\r\n");
    index.add_path(Path::new("Same.md")).unwrap();
    index.write().unwrap();
    write(&dir, "Same.md", "as it was\r\n");
    app.refresh();
    app.settle();
    let before = app.held("Note.md", None).clone();
    assert!(
        before.stale
            && before.diff.as_ref().is_some_and(|d| d.is_empty())
            && app.core.git_diff_due(Path::new("Note.md"), None)
    );
    app.compare("Note.md", None);
    assert_eq!(
        app.held("Note.md", None).diff,
        before.diff,
        "what was read stays in sight"
    );
    assert!(
        !app.core.git_diff_due(Path::new("Note.md"), None),
        "it is being read"
    );
    app.settle();
    let told = [
        // (with what git names the place by: the line before it that begins at the margin)
        "@@ -3,10 +3,11 @@ line 2",
        " 3/3 line 3",
        " 4/4 line 4",
        " 5/5 line 5",
        "-6/- line 6",
        "-7/- line 7",
        "+-/6 line six",
        "+-/7 ",
        " 8/8 line 8",
        " 9/9 line 9",
        " 10/10 line 10",
        " 11/11 line 11",
        " 12/12 line 12",
        "+-/13 a new last line",
    ];
    assert_eq!(rows(app.held("Note.md", None).diff.as_ref().unwrap()), told);
    assert!(
        app.diff("Same.md", None).is_empty(),
        "told to git as changed, and as it was again"
    );

    // another commit is checked out: the file is as that has it
    commit(&repo);
    app.refresh();
    app.settle();
    assert!(app.held("Note.md", None).stale);
    assert!(app.diff("Note.md", None).is_empty());
}

/// A file the last commit has not is all new, one that is gone is all taken out, and a
/// renamed one is both, each under its name. A file that is no text and one that is too
/// large are told as that.
#[test]
fn new_gone_and_other_files_are_told_whole_or_not_at_all() {
    let mut app = App::new("diff-kinds");
    let dir = app.vault("V");
    let repo = app.init("V");
    write(&dir, "Gone.md", "one\ntwo\n");
    write(&dir, "Old name.md", "a\nb\nc\n");
    std::fs::write(dir.join("Picture.bin"), [1u8, 0, 2, 0, 3]).unwrap();
    std::fs::write(dir.join("Large.md"), "x\n".repeat(600_000)).unwrap();
    commit(&repo);
    write(&dir, "New.md", "first\nsecond, without an end");
    write(&dir, "Empty.md", "");
    std::fs::remove_file(dir.join("Gone.md")).unwrap();
    std::fs::rename(dir.join("Old name.md"), dir.join("New name.md")).unwrap();
    std::fs::write(dir.join("Picture.bin"), [1u8, 0, 2, 0, 4]).unwrap();
    std::fs::write(dir.join("New picture.bin"), [0u8, 1, 2]).unwrap();
    std::fs::write(dir.join("Large.md"), "y\n".repeat(600_000)).unwrap();
    std::fs::write(dir.join("New large.md"), "z\n".repeat(600_000)).unwrap();
    app.read(&dir);

    assert_eq!(
        rows(&app.diff("New.md", None)),
        [
            "@@ -0,0 +1,2 @@",
            "+-/1 first",
            "+-/2 second, without an end",
            "\\ No newline at end of file"
        ]
    );
    assert_eq!(
        rows(&app.diff("Gone.md", None)),
        ["@@ -1,2 +0,0 @@", "-1/- one", "-2/- two"]
    );
    assert_eq!(
        rows(&app.diff("Old name.md", None)),
        ["@@ -1,3 +0,0 @@", "-1/- a", "-2/- b", "-3/- c"]
    );
    assert_eq!(
        rows(&app.diff("New name.md", None)),
        ["@@ -0,0 +1,3 @@", "+-/1 a", "+-/2 b", "+-/3 c"]
    );
    // a file without lines says what became of it all the same
    assert_eq!(
        app.diff("Empty.md", None).note(),
        Some("A new file, and empty.")
    );
    assert_eq!(app.diff("Not there.md", None).note(), Some("No changes."));
    assert_eq!(
        (
            app.diff("New.md", None).kind,
            app.diff("Gone.md", None).kind
        ),
        (Some(Kind::Added), Some(Kind::Deleted))
    );
    for (rel, binary, too_large) in [
        ("Picture.bin", true, false),
        ("New picture.bin", true, false),
        ("Large.md", false, true),
        ("New large.md", false, true),
    ] {
        let diff = app.diff(rel, None);
        assert_eq!(
            (diff.binary, diff.too_large, diff.unified().len()),
            (binary, too_large, 0),
            "{rel}"
        );
    }
}

/// What a commit changed in a file is told against the commit before it: the first of all
/// against nothing, a merge against the first of those it joins. It is what it always was:
/// a later reading of the repository leaves it as it is.
#[test]
fn the_changes_of_a_commit_are_told_against_the_one_before() {
    let mut app = App::new("diff-commit");
    let dir = app.vault("V");
    let repo = app.init("V");
    write(&dir, "Note.md", "one\ntwo\n");
    let first = repo.find_commit(commit_with(&repo, "first", 100)).unwrap();
    write(&dir, "Note.md", "one\ntwo, ours\n");
    write(&dir, "Other.md", "other\n");
    let ours = repo.find_commit(commit_with(&repo, "ours", 200)).unwrap();
    // a side that changed the note its own way, and a merge that made a third text of it
    let with = |of: &git2::Commit, text: &str| {
        let mut tree = repo.treebuilder(Some(&of.tree().unwrap())).unwrap();
        tree.insert("Note.md", repo.blob(text.as_bytes()).unwrap(), 0o100_644)
            .unwrap();
        repo.find_tree(tree.write().unwrap()).unwrap()
    };
    let theirs = repo
        .find_commit(
            repo.commit(
                Some("refs/heads/other"),
                &at(300),
                &at(300),
                "theirs",
                &with(&first, "one\ntwo, theirs\n"),
                &[&first],
            )
            .unwrap(),
        )
        .unwrap();
    let merge = repo
        .commit(
            Some("HEAD"),
            &at(400),
            &at(400),
            "merge",
            &with(&ours, "one\ntwo, of both\n"),
            &[&ours, &theirs],
        )
        .unwrap();
    repo.checkout_head(Some(git2::build::CheckoutBuilder::new().force()))
        .unwrap();
    app.read(&dir);

    let (first, ours, merge) = (
        first.id().to_string(),
        ours.id().to_string(),
        merge.to_string(),
    );
    assert_eq!(
        rows(&app.diff("Note.md", Some(&first))),
        ["@@ -0,0 +1,2 @@", "+-/1 one", "+-/2 two"]
    );
    assert_eq!(
        rows(&app.diff("Note.md", Some(&ours))),
        ["@@ -1,2 +1,2 @@", " 1/1 one", "-2/- two", "+-/2 two, ours"]
    );
    assert_eq!(
        rows(&app.diff("Note.md", Some(&merge))),
        [
            "@@ -1,2 +1,2 @@",
            " 1/1 one",
            "-2/- two, ours",
            "+-/2 two, of both"
        ]
    );
    assert!(
        app.diff("Other.md", Some(&merge)).is_empty(),
        "the merge did not change it"
    );
    assert!(app.diff("Note.md", None).is_empty());

    // the repository is read again: what the file is now may be another thing, a commit not
    app.refresh();
    app.settle();
    assert!(app.held("Note.md", None).stale && !app.held("Note.md", Some(&ours)).stale);
    // a commit there is none of
    app.compare("Note.md", Some("0123456789012345678901234567890123456789"));
    app.settle();
    assert!(
        app.held("Note.md", Some("0123456789012345678901234567890123456789"))
            .problem
            .is_some()
    );
}

/// The changes of a file are those of the file as the repository has it: in a vault below a
/// larger repository, and under a name the folder spells another way than git (a Mac's: the
/// letter and its accent apart), also where git was never told of the file.
#[test]
fn the_changes_are_of_the_file_as_the_repository_has_it() {
    let mut app = App::new("diff-place");
    let (cafe, uber) = ("Cafe\u{301}", "U\u{308}ber");
    let dir = app.vault(&format!("Work/{cafe}"));
    let repo = app.init("Work");
    repo.config()
        .unwrap()
        .set_bool("core.precomposeunicode", true)
        .unwrap();
    let work = app.root.join("Work");
    write(&work, "Note.md", "outside\n");
    write(&dir, &format!("{uber}/{uber}.md"), "über\n");
    commit(&repo);
    write(&work, "Note.md", "outside, changed\n");
    write(&dir, "Note.md", "inside, changed\n");
    write(&dir, &format!("{uber}/{uber}.md"), "über, changed\n");
    write(&dir, &format!("{uber}/Neu {uber}.md"), "neu\n");
    app.read(&dir);
    assert_eq!(
        rows(&app.diff("Note.md", None)),
        ["@@ -1 +1 @@", "-1/- # Note", "+-/1 inside, changed"]
    );
    assert_eq!(
        rows(&app.diff(&format!("{uber}/{uber}.md"), None)),
        ["@@ -1 +1 @@", "-1/- über", "+-/1 über, changed"]
    );
    assert_eq!(
        rows(&app.diff(&format!("{uber}/Neu {uber}.md"), None)),
        ["@@ -0,0 +1 @@", "+-/1 neu"]
    );
}

/// What was read for a diff tab is held while the tab is open, and let go when the frontend
/// says it has no such tab any more, when another vault is opened, and never read where the
/// vault is in no repository.
#[test]
fn a_comparison_is_held_for_as_long_as_its_tab_is_open() {
    use notes_core::git::Host as _;
    use notes_core::workspace::Tab;
    let mut app = App::new("diff-held");
    let (dir, plain) = (app.vault("V"), app.vault("Plain"));
    let repo = app.init("V");
    let first = commit(&repo).to_string();
    write(&dir, "Note.md", "changed\n");
    app.read(&dir);
    app.diff("Note.md", None);
    app.diff("Note.md", Some(&first));
    let open = |rev: Option<&str>| Tab::Diff {
        rel: "Note.md".into(),
        rev: rev.map(str::to_string),
    };
    assert!(app.core.git_diffs_over(1) && !app.core.git_diffs_over(2));
    app.git()
        .keep_diffs(&[open(None), Tab::Note("Note.md".into()), open(Some(&first))]);
    assert!(!app.core.git_diffs_over(2));
    app.git().keep_diffs(&[open(Some(&first))]);
    assert!(
        app.core.git_diff(Path::new("Note.md"), None).is_none()
            && app
                .core
                .git_diff(Path::new("Note.md"), Some(&first))
                .is_some()
    );
    // one that is asked for and whose tab is closed before it is read: nothing is kept of it
    app.compare("Note.md", None);
    app.git().keep_diffs(&[]);
    app.settle();
    assert!(!app.core.git_diffs_over(0));

    app.diff("Note.md", None);
    assert_eq!(app.read(&plain), State::NoRepo);
    assert!(!app.core.git_diffs_over(0), "of the last vault");
    app.compare("Note.md", None);
    assert!(
        !app.core.git_diffs_over(0) && !app.core.git_diff_due(Path::new("Note.md"), None),
        "no repository, nothing to compare with"
    );
}

/// A change of the end of a file alone is told as that: the line that ends the file
/// without a line end has git's remark under it, which is no line of the file. A file that
/// is gone and was empty, and one of which only the mode changed, say so.
#[test]
fn what_no_line_shows_is_told_all_the_same() {
    let mut app = App::new("diff-ends");
    let dir = app.vault("V");
    let repo = app.init("V");
    write(&dir, "End.md", "a\nb\n");
    write(&dir, "Open.md", "a\nb");
    write(&dir, "Was empty.md", "");
    write(&dir, "Run.md", "run\n");
    commit(&repo);
    write(&dir, "End.md", "a\nb");
    write(&dir, "Open.md", "a\nb\n");
    std::fs::remove_file(dir.join("Was empty.md")).unwrap();
    app.read(&dir);
    let end = "\\ No newline at end of file";
    assert_eq!(
        rows(&app.diff("End.md", None)),
        ["@@ -1,2 +1,2 @@", " 1/1 a", "-2/- b", "+-/2 b", end]
    );
    assert_eq!(
        rows(&app.diff("Open.md", None)),
        ["@@ -1,2 +1,2 @@", " 1/1 a", "-2/- b", end, "+-/2 b"]
    );
    let gone = app.diff("Was empty.md", None);
    assert_eq!(
        (gone.kind, gone.note()),
        (
            Some(Kind::Deleted),
            Some("The file is deleted; it was empty.")
        )
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir.join("Run.md"), std::fs::Permissions::from_mode(0o755))
            .unwrap();
        let run = app.diff("Run.md", None);
        assert_eq!(
            (run.kind, run.mode, run.note()),
            (
                Some(Kind::Modified),
                true,
                Some("Only the mode of the file changed, not its text.")
            )
        );
    }
}

/// A link git was never told of is told as git would take it: where it leads, and nothing
/// of what is there (which may be outside the vault). What is neither a file nor a link is
/// not read at all, and says so.
#[cfg(unix)]
#[test]
fn a_new_link_is_told_as_a_link() {
    let mut app = App::new("diff-link");
    let dir = app.vault("V");
    let repo = app.init("V");
    commit(&repo);
    write(&app.root, "Outside.md", "what is outside the vault\n");
    std::os::unix::fs::symlink("../Outside.md", dir.join("Link.md")).unwrap();
    std::os::unix::fs::symlink("Nowhere.md", dir.join("Broken.md")).unwrap();
    // (to a file of the same folder that git has, and that is as committed)
    std::os::unix::fs::symlink("Note.md", dir.join("Beside.md")).unwrap();
    let pipe = std::process::Command::new("mkfifo")
        .arg(dir.join("Pipe.md"))
        .output()
        .unwrap();
    assert!(pipe.status.success(), "{pipe:?}");
    app.read(&dir);
    assert_eq!(
        rows(&app.diff("Link.md", None)),
        [
            "@@ -0,0 +1 @@",
            "+-/1 ../Outside.md",
            "\\ No newline at end of file"
        ]
    );
    assert_eq!(
        rows(&app.diff("Broken.md", None)),
        [
            "@@ -0,0 +1 @@",
            "+-/1 Nowhere.md",
            "\\ No newline at end of file"
        ]
    );
    // a link is not the file it leads to: its own changes, and its own history (none yet)
    assert_eq!(
        rows(&app.diff("Beside.md", None)),
        [
            "@@ -0,0 +1 @@",
            "+-/1 Note.md",
            "\\ No newline at end of file"
        ]
    );
    assert!(app.diff("Note.md", None).is_empty());
    assert_eq!(
        (app.history("Note.md").len(), app.history("Beside.md").len()),
        (1, 0)
    );
    // (nobody writes to the pipe: a reader that opened it would wait for ever)
    app.compare("Pipe.md", None);
    app.settle();
    let held = app.held("Pipe.md", None);
    assert!(
        held.diff.is_none()
            && !held.reading
            && matches!(&held.problem, Some(Problem::Other(why)) if why.contains("Pipe.md")),
        "{held:?}"
    );
}

/// The answer to a request is taken by the tab that waits for it alone: not by one that was
/// closed and opened again meanwhile, nor after the same was asked anew. And what is asked
/// for a tab that was closed is not kept.
#[test]
fn an_answer_is_taken_for_the_request_that_waits_for_it() {
    use notes_core::git::{FileDiff, Host as _};
    let mut app = App::new("diff-serial");
    let dir = app.vault("V");
    let repo = app.init("V");
    commit(&repo);
    write(&dir, "Note.md", "changed\n");
    app.read(&dir);
    let read = app.diff("Note.md", None);
    let earlier = app.git().diffs[0].serial;
    // the tab is closed and opened again, and asks anew
    app.git().keep_diffs(&[]);
    app.compare("Note.md", None);
    assert!(app.held("Note.md", None).reading && app.held("Note.md", None).diff.is_none());
    // (as if the worker told only now what it was asked for the tab that was closed)
    app.git().take(
        Done::Diff {
            serial: earlier,
            read: Ok(FileDiff::of_binary()),
        },
        || {},
    );
    assert!(
        app.held("Note.md", None).reading && app.held("Note.md", None).diff.is_none(),
        "an answer to another request"
    );
    app.settle();
    assert_eq!(app.held("Note.md", None).diff.as_ref(), Some(&read));
    // each thing that changes of it is told by its stamp, and nothing else is
    let stamp = app.held("Note.md", None).stamp;
    app.follow("Note.md");
    app.settle();
    assert_eq!(
        app.held("Note.md", None).stamp,
        stamp,
        "a history was read: the comparison is as it was"
    );
    app.refresh();
    app.settle();
    assert!(app.held("Note.md", None).stale && app.held("Note.md", None).stamp != stamp);
}

/// Git is told who makes the commits of `repo`, in its own settings.
fn known(repo: &Repository) {
    let mut config = repo
        .config()
        .unwrap()
        .open_level(git2::ConfigLevel::Local)
        .unwrap();
    config.set_str("user.name", "Test").unwrap();
    config
        .set_str("user.email", "test@example.invalid")
        .unwrap();
}

/// The files the commit `id` of `repo` holds below `prefix`, each with its bytes.
fn committed_files(repo: &Repository, id: &str, prefix: &str) -> Vec<(String, Vec<u8>)> {
    let tree = repo
        .find_commit(git2::Oid::from_str(id).unwrap())
        .unwrap()
        .tree()
        .unwrap();
    let mut files = vec![];
    tree.walk(git2::TreeWalkMode::PreOrder, |dir, entry| {
        let path = format!("{dir}{}", entry.name().unwrap());
        if entry.kind() == Some(git2::ObjectType::Blob) && path.starts_with(prefix) {
            files.push((
                path[prefix.len()..].to_string(),
                repo.find_blob(entry.id()).unwrap().content().to_vec(),
            ));
        }
        git2::TreeWalkResult::Ok
    })
    .unwrap();
    files.sort();
    files
}

/// The files below `dir` that are not left out by `skip` (a part of their path), each with
/// its bytes, by their paths below `dir`.
fn on_disk(dir: &Path, skip: &[&str]) -> Vec<(String, Vec<u8>)> {
    let mut found: Vec<(String, Vec<u8>)> = files(dir)
        .into_iter()
        .map(|(path, bytes, _)| {
            (
                path.strip_prefix(dir)
                    .unwrap()
                    .to_str()
                    .unwrap()
                    .replace('\\', "/"),
                bytes,
            )
        })
        .filter(|(path, _)| !skip.iter().any(|part| path.split('/').any(|p| p == *part)))
        .collect();
    found.sort();
    found
}

/// A commit holds the vault as it is on disk: what is new, changed, gone and renamed since
/// the last one, as the status told it — and nothing that is ignored, no file of the app's
/// while it saves, and nothing of a repository inside the vault. It says who made it and
/// when, and comes after the commit that was checked out; the status is read again, and a
/// history that is shown is of before.
#[test]
fn a_commit_holds_the_vault_as_it_is() {
    let mut app = App::new("commit");
    let dir = app.vault("V");
    let repo = app.init("V");
    known(&repo);
    for name in ["Changed", "Gone", "Old name"] {
        write(
            &dir,
            &format!("{name}.md"),
            &format!("# {name}\n\nWhat the note called {name} holds, at some length.\n"),
        );
    }
    write(&dir, ".gitignore", "Ignored.md\n");
    let first = commit(&repo);
    write(&dir, "Changed.md", "# Changed\n\nAnother text.\n");
    std::fs::remove_file(dir.join("Gone.md")).unwrap();
    std::fs::rename(dir.join("Old name.md"), dir.join("New name.md")).unwrap();
    write(&dir, "Folder/New.md", "# New\n");
    write(&dir, "Ignored.md", "# Ignored\n");
    write(&dir, ".trash/Trashed.md", "# Trashed\n");
    // a repository of its own inside the vault
    Repository::init(dir.join("Inner")).unwrap();
    write(&dir, "Inner/Theirs.md", "# Theirs\n");
    notes_core::test_hooks::SNAP_SECOND.set(Some(1_700_000_000));
    let status = app.read(&dir);
    let told = [
        (".trash/Trashed.md", Kind::Added),
        ("Changed.md", Kind::Modified),
        ("Folder/New.md", Kind::Added),
        ("Gone.md", Kind::Deleted),
        ("New name.md", Kind::Renamed),
    ];
    assert_eq!(
        changes(&status),
        told.map(|(rel, kind)| (rel.to_string(), kind))
    );
    assert_eq!(app.history("Changed.md").len(), 1);

    let id = app.committed("What changed\n\n# and a line that is no comment   \n\n\n");
    assert_eq!(changes(app.state()), [], "all of it is committed");
    assert!(app.log().stale, "the history that is shown is of before");
    let made = repo.find_commit(git2::Oid::from_str(&id).unwrap()).unwrap();
    assert_eq!(
        made.message(),
        Ok("What changed\n\n# and a line that is no comment\n")
    );
    assert_eq!(
        (
            made.author().name(),
            made.author().email(),
            made.time().seconds()
        ),
        (Ok("Test"), Ok("test@example.invalid"), 1_700_000_000)
    );
    assert_eq!(
        (
            made.parent_count(),
            made.parent_id(0).unwrap(),
            repo.head().unwrap().target()
        ),
        (1, first, Some(made.id()))
    );
    assert_eq!(repo.head().unwrap().shorthand(), Ok("trunk"));
    // the commit is the vault as it is on disk, but for what is left alone
    assert_eq!(
        committed_files(&repo, &id, ""),
        on_disk(&dir, &[".git", "Ignored.md", "Inner"])
    );
    assert!(dir.join("Ignored.md").exists() && dir.join("Inner/Theirs.md").exists());
    notes_core::test_hooks::SNAP_SECOND.set(None);
}

/// Of a larger repository a commit takes the vault's folder and nothing else: what changed
/// outside it is as it was, also what was staged there by other means, which stays staged.
/// So does the first commit of a repository that has none.
#[test]
fn a_commit_takes_nothing_outside_the_vault() {
    let mut app = App::new("commit-inside");
    let dir = app.vault("Work/Notes/V");
    let repo = app.init("Work");
    known(&repo);
    let work = app.root.join("Work");
    write(&work, "Outside.md", "# Outside\n");
    write(&work, "Notes/Beside.md", "# Beside\n");
    // git is told of a file outside the vault, before there is any commit
    let mut index = repo.index().unwrap();
    index.add_path(Path::new("Outside.md")).unwrap();
    index.write().unwrap();
    app.read(&dir);
    let first = app.committed("the vault's first");
    assert_eq!(
        committed_files(&repo, &first, ""),
        [("Notes/V/Note.md".to_string(), b"# Note\n".to_vec())]
    );
    assert!(
        repo.status_file(Path::new("Outside.md"))
            .unwrap()
            .contains(git2::Status::INDEX_NEW),
        "still staged"
    );
    assert!(
        repo.status_file(Path::new("Notes/Beside.md"))
            .unwrap()
            .contains(git2::Status::WT_NEW)
    );

    // all is committed by other means; then things change in the vault and outside it
    let all = commit(&repo);
    write(&work, "Outside.md", "# Outside, changed\n");
    write(&work, "Notes/Beside.md", "# Beside, staged\n");
    let mut index = repo.index().unwrap();
    index.add_path(Path::new("Notes/Beside.md")).unwrap();
    index.write().unwrap();
    write(&dir, "Note.md", "# Note, changed\n");
    write(&dir, "Sub/New.md", "# New\n");
    app.refresh();
    app.settle();
    let second = app.committed("the vault's second");
    let made = repo
        .find_commit(git2::Oid::from_str(&second).unwrap())
        .unwrap();
    assert_eq!(made.parent_id(0).unwrap(), all);
    let held = committed_files(&repo, &second, "");
    let text = |path: &str| {
        held.iter()
            .find(|(p, _)| p == path)
            .map(|(_, bytes)| String::from_utf8_lossy(bytes).into_owned())
    };
    assert_eq!(
        held.iter().map(|(p, _)| p.as_str()).collect::<Vec<_>>(),
        [
            "Notes/Beside.md",
            "Notes/V/Note.md",
            "Notes/V/Sub/New.md",
            "Outside.md"
        ]
    );
    assert_eq!(
        (
            text("Outside.md").as_deref(),
            text("Notes/Beside.md").as_deref(),
            text("Notes/V/Note.md").as_deref()
        ),
        (
            Some("# Outside\n"),
            Some("# Beside\n"),
            Some("# Note, changed\n")
        )
    );
    assert!(
        repo.status_file(Path::new("Notes/Beside.md"))
            .unwrap()
            .contains(git2::Status::INDEX_MODIFIED),
        "what was staged outside is staged still"
    );
    assert!(
        repo.status_file(Path::new("Outside.md"))
            .unwrap()
            .contains(git2::Status::WT_MODIFIED)
    );
}

/// A commit gives git no second entry for a file whose name the folder spells another way
/// than git does: with the letter and its accent apart (a Mac's), or — where the file
/// system takes large and small letters for one — in other letters than git was told.
#[test]
fn a_commit_keeps_one_entry_for_a_name_spelled_two_ways() {
    let mut app = App::new("commit-names");
    let (cafe, uber) = ("Cafe\u{301}", "U\u{308}ber");
    let dir = app.vault(&format!("Work/{cafe}"));
    let repo = app.init("Work");
    known(&repo);
    repo.config()
        .unwrap()
        .set_bool("core.precomposeunicode", true)
        .unwrap();
    write(&dir, &format!("{uber}/{uber}.md"), "über\n");
    write(&app.root.join("Work"), "Vault/Plain.md", "plain\n");
    commit(&repo);
    let entries = |repo: &Repository| {
        let mut index = repo.index().unwrap();
        index.read(true).unwrap();
        index
            .iter()
            .map(|entry| String::from_utf8_lossy(&entry.path).into_owned())
            .collect::<Vec<_>>()
    };
    let before = entries(&repo);
    assert_eq!(before.len(), 3);
    write(&dir, &format!("{uber}/{uber}.md"), "über, changed\n");
    write(&dir, "Note.md", "note, changed\n");
    app.read(&dir);
    let id = app.committed("names");
    assert_eq!(
        entries(&repo),
        before,
        "the same entries, under the names git had"
    );
    assert_eq!(committed_files(&repo, &id, "").len(), 3);

    // the folder of a vault renamed in its letters alone, where those are one to the file system
    if !app.root.join("WORK").exists() {
        return;
    }
    let renamed = app.root.join("Work/vault");
    std::fs::rename(app.root.join("Work/Vault"), &renamed).unwrap();
    write(&renamed, "Plain.md", "plain, changed\n");
    app.read(&renamed);
    let id = app.committed("letters");
    assert_eq!(entries(&repo), before);
    let held = committed_files(&repo, &id, "");
    assert!(
        held.iter()
            .any(|(path, bytes)| path == "Vault/Plain.md" && bytes == b"plain, changed\n")
            && held.len() == 3,
        "{:?}",
        held.iter().map(|(p, _)| p).collect::<Vec<_>>()
    );
}

/// A commit is not made, and nothing is staged for it, where it has no message, nothing
/// changed, a cherry-pick or the like is going on, no branch is checked out, or another git
/// program holds the repository — whose lock is left where it is. Each says why. And one
/// that is being made is not asked for twice.
#[test]
fn a_commit_that_cannot_be_made_changes_nothing() {
    use notes_core::git::{Doing, Outcome};
    let mut app = App::new("commit-refused");
    let dir = app.vault("V");
    let repo = app.init("V");
    known(&repo);
    let first = commit(&repo);
    app.read(&dir);
    let index = || std::fs::read(dir.join(".git/index")).unwrap();
    let staged = index();
    let refused = |app: &mut App, why: &str| {
        assert_eq!(app.commit("a message"), [""; 0]);
        app.settle();
        let Outcome::Failed(Doing::Commit, problem) = app.outcome() else {
            panic!("{:?}", app.outcome())
        };
        assert!(problem.text().contains(why), "{problem:?}");
        // (and it is told to the user with the frame that takes it in)
        assert!(app.core.git_doing().is_none());
    };

    // no message: not even asked of the worker
    let said = app.commit("  \n ");
    assert!(
        said.len() == 1
            && said[0].contains("needs a message")
            && app.core.git_doing().is_none()
            && app.core.git_outcome().is_none(),
        "{said:?}"
    );
    refused(&mut app, "nothing to commit");

    write(&dir, "Note.md", "# Note, changed\n");
    write(&dir, "New.md", "# New\n");
    // another git program holds the index
    std::fs::write(dir.join(".git/index.lock"), "").unwrap();
    refused(&mut app, "index is locked");
    assert!(
        dir.join(".git/index.lock").exists()
            && index() == staged
            && repo.head().unwrap().target() == Some(first)
    );
    std::fs::remove_file(dir.join(".git/index.lock")).unwrap();
    // no branch is checked out
    repo.set_head_detached(first).unwrap();
    refused(&mut app, "No branch is checked out");
    repo.set_head("refs/heads/trunk").unwrap();
    // another operation is going on (a merge is concluded by a commit: see the merges)
    std::fs::write(dir.join(".git/CHERRY_PICK_HEAD"), format!("{first}\n")).unwrap();
    refused(&mut app, "in the middle of another operation");
    std::fs::remove_file(dir.join(".git/CHERRY_PICK_HEAD")).unwrap();
    assert!(
        index() == staged && repo.head().unwrap().target() == Some(first),
        "nothing was staged, nothing committed"
    );

    // asked twice while it is made: made once — and the second asking is told why not
    assert_eq!(app.commit("once"), [""; 0]);
    assert_eq!(
        app.commit("twice"),
        [
            "The commit was not made. Something else is being done with the repository. Try again when it is finished."
        ]
    );
    app.settle();
    let Outcome::Committed { id, .. } = app.outcome() else {
        panic!("{:?}", app.outcome())
    };
    app.settle();
    let made = repo.find_commit(git2::Oid::from_str(&id).unwrap()).unwrap();
    assert_eq!(
        (
            made.message(),
            made.parent_id(0).unwrap(),
            repo.head().unwrap().target()
        ),
        (Ok("once\n"), first, Some(made.id()))
    );
    assert_eq!(changes(app.state()), []);
}

/// A commit needs to say who made it: where git is told no name and address, it waits, and
/// goes on once they are given — written to the repository's own settings and to no others.
#[test]
fn a_commit_waits_for_who_makes_it() {
    use notes_core::command::Command;
    use notes_core::git::{Doing, Outcome};
    let mut app = App::new("commit-who");
    let dir = app.vault("V");
    let repo = app.init("V");
    app.read(&dir);
    assert_eq!(app.commit("the first of all"), [""; 0]);
    app.settle();
    assert_eq!(
        app.outcome(),
        Outcome::NeedsIdentity {
            name: String::new(),
            email: String::new()
        }
    );
    assert!(
        repo.head().is_err() && repo.index().unwrap().is_empty(),
        "nothing was staged or committed"
    );

    // what is no name and address is not taken: said, and asked for again with what was
    // given, for the commit that still waits
    let asked = app.core.git_outcome().unwrap().0;
    assert_eq!(
        app.run(Command::GitIdentity {
            name: "Ann <ann>".into(),
            email: "ann@example.invalid".into()
        }),
        [""; 0]
    );
    let said = app.said();
    assert!(
        said.iter().any(|msg| msg.contains("both needed")),
        "{said:?}"
    );
    assert_eq!(
        app.outcome(),
        Outcome::NeedsIdentity {
            name: "Ann <ann>".into(),
            email: "ann@example.invalid".into()
        }
    );
    assert!(app.core.git_outcome().unwrap().0 > asked && repo.head().is_err());
    // something is typed while it is asked for
    assert_eq!(
        app.run(Command::SetText {
            rel: "Note.md".into(),
            text: "# Note\n\ntyped meanwhile\n".into()
        }),
        [""; 0]
    );
    // given: the commit that waited is made (an unborn branch's first), by them, with all
    // that is typed saved first
    app.run(Command::GitIdentity {
        name: " Ann ".into(),
        email: "ann@example.invalid".into(),
    });
    assert_eq!(app.core.git_doing(), Some(Doing::Identity));
    app.settle();
    assert_eq!(
        app.core.git_doing(),
        Some(Doing::Commit),
        "and now the commit"
    );
    app.settle();
    let Outcome::Committed { id, .. } = app.outcome() else {
        panic!("{:?}", app.outcome())
    };
    app.settle();
    assert_eq!(
        committed_files(&repo, &id, ""),
        [(
            "Note.md".to_string(),
            b"# Note\n\ntyped meanwhile\n".to_vec()
        )]
    );
    let made = repo.find_commit(git2::Oid::from_str(&id).unwrap()).unwrap();
    assert_eq!(
        (
            made.author().name(),
            made.author().email(),
            made.parent_count(),
            made.message()
        ),
        (
            Ok("Ann"),
            Ok("ann@example.invalid"),
            0,
            Ok("the first of all\n")
        )
    );
    assert_eq!(repo.head().unwrap().shorthand(), Ok("trunk"));
    // in the repository's settings, and nowhere else
    let own = std::fs::read_to_string(dir.join(".git/config")).unwrap();
    assert!(
        own.contains("name = Ann") && own.contains("email = ann@example.invalid"),
        "{own}"
    );
    let none =
        notes_core::test_hooks::temp_dir().join(format!("nv-git-settings-{}", std::process::id()));
    assert_eq!(
        std::fs::read_dir(none).unwrap().count(),
        0,
        "the user's settings are as they were"
    );

    // what is typed while it is asked for cannot be saved: the commit that waited is not made
    let mut config = repo
        .config()
        .unwrap()
        .open_level(git2::ConfigLevel::Local)
        .unwrap();
    config.set_str("user.name", "").unwrap();
    write(&dir, "New.md", "# New\n");
    app.refresh();
    app.settle();
    app.commit("the second");
    app.settle();
    assert!(matches!(app.outcome(), Outcome::NeedsIdentity { .. }));
    app.run(Command::SetText {
        rel: "Note.md".into(),
        text: "# Note\n\nnot to be saved\n".into(),
    });
    app.run(Command::GitIdentity {
        name: "Ann".into(),
        email: "ann@example.invalid".into(),
    });
    notes_core::test_hooks::DENY_SAVE.set(true);
    let said = app.said();
    notes_core::test_hooks::DENY_SAVE.set(false);
    assert!(
        said.iter().any(|msg| msg.contains("could be saved"))
            && matches!(app.outcome(), Outcome::Failed(Doing::Commit, _))
            && app.core.git_doing().is_none(),
        "{said:?} {:?}",
        app.outcome()
    );
    assert_eq!(
        repo.head().unwrap().target().map(|id| id.to_string()),
        Some(id)
    );
    // and an identity that is given with no commit waiting is written down, or refused
    app.run(Command::GitIdentity {
        name: "".into(),
        email: "ann@example.invalid".into(),
    });
    app.settle();
    assert!(matches!(app.outcome(), Outcome::Failed(Doing::Identity, _)));
}

/// What is typed and not saved is saved before a commit, and is in it; where it cannot be
/// saved, there is no commit.
#[test]
fn a_commit_saves_what_was_typed_first() {
    use notes_core::command::Command;
    let mut app = App::new("commit-typed");
    let dir = app.vault("V");
    let repo = app.init("V");
    known(&repo);
    let first = commit(&repo);
    app.read(&dir);
    assert_eq!(
        app.run(Command::SetText {
            rel: "Note.md".into(),
            text: "# Note\n\ntyped\n".into()
        }),
        [""; 0]
    );
    assert!(
        app.core.vault.dirty().contains_key(Path::new("Note.md"))
            && std::fs::read_to_string(dir.join("Note.md")).unwrap() == "# Note\n"
    );
    // it cannot be saved: no commit, and the user is told
    notes_core::test_hooks::DENY_SAVE.set(true);
    let said = app.commit("typed");
    notes_core::test_hooks::DENY_SAVE.set(false);
    assert!(
        said.iter().any(|msg| msg.contains("could be saved")) && app.core.git_doing().is_none(),
        "{said:?}"
    );
    assert_eq!(repo.head().unwrap().target(), Some(first));
    // it can: saved, and committed
    let id = app.committed("typed");
    assert_eq!(
        committed_files(&repo, &id, ""),
        [("Note.md".to_string(), b"# Note\n\ntyped\n".to_vec())]
    );
}

/// A vault in no repository is made one, with no commit, and its files are all new; a
/// folder that is in a repository is not made another. A remote is set to an https or an
/// SSH address, and to nothing else.
#[test]
fn a_repository_is_made_and_given_a_remote() {
    use notes_core::command::Command;
    use notes_core::git::{Doing, Outcome};
    let mut app = App::new("init");
    let (dir, inner) = (app.vault("V"), app.vault("V/Inner"));
    assert_eq!(app.read(&dir), State::NoRepo);
    app.run(Command::GitSetRemote {
        url: "https://example.invalid/notes.git".into(),
    });
    assert!(app.core.git_doing().is_none(), "no repository, no remote");
    app.run(Command::GitInit);
    assert_eq!(app.core.git_doing(), Some(Doing::Init));
    app.settle();
    assert_eq!(app.outcome(), Outcome::Initialised);
    let state = app.settle();
    let repo = state.repo().expect("a repository now");
    assert_eq!(
        (
            repo.branch.as_deref(),
            repo.remote.as_deref(),
            repo.prefix.as_os_str().is_empty()
        ),
        (Some("main"), None, true)
    );
    assert_eq!(
        changes(&state),
        [
            ("Inner/Note.md".to_string(), Kind::Added),
            ("Note.md".to_string(), Kind::Added)
        ]
    );
    assert!(
        Repository::open(&dir).unwrap().head().is_err(),
        "no commit yet"
    );
    // again, and in a folder of it: there is one already
    for folder in [dir.clone(), inner] {
        app.read(&folder);
        app.run(Command::GitInit);
        app.settle();
        assert!(
            matches!(app.outcome(), Outcome::Failed(Doing::Init, _)),
            "{:?}",
            app.outcome()
        );
        assert!(!folder.join("Inner/.git").exists() && !folder.join(".git/Inner").exists());
    }
    assert!(!dir.join("Inner/.git").exists());

    app.read(&dir);
    for url in [
        "git://example.invalid/notes.git",
        "ssh://-oProxyCommand=x/notes.git",
        "git@example.invalid:a b",
        "ssh://example.invalid",
        "http://example.invalid/notes.git",
        "https://",
        "https:///notes.git",
        "https://:443/notes.git",
        "https://ann@/notes.git",
        "https://ann@:443/notes.git",
        "https://example.invalid/a b",
    ] {
        app.run(Command::GitSetRemote { url: url.into() });
        app.settle();
        assert!(
            matches!(app.outcome(), Outcome::Failed(Doing::Remote, _)),
            "{url}: {:?}",
            app.outcome()
        );
    }
    for url in [
        "https://example.invalid/notes.git",
        "https://ann@example.invalid:8443/other.git",
        "https://[::1]:8443/third.git",
    ] {
        app.run(Command::GitSetRemote {
            url: format!(" {url} "),
        });
        app.settle();
        assert_eq!(app.outcome(), Outcome::RemoteSet);
        // (told without who signs in there)
        assert_eq!(
            app.settle().repo().unwrap().remote.as_deref(),
            Some(url.replace("ann@", "").as_str())
        );
        assert_eq!(
            Repository::discover(app.core.vault.folder().unwrap())
                .unwrap()
                .find_remote("origin")
                .unwrap()
                .url(),
            Ok(url)
        );
    }
    for (url, shown) in [
        (
            "ssh://git@example.invalid:2222/notes.git",
            "ssh://example.invalid:2222/notes.git",
        ),
        (
            "git@example.invalid:notes.git",
            "git@example.invalid:notes.git",
        ),
    ] {
        app.run(Command::GitSetRemote { url: url.into() });
        app.settle();
        assert_eq!(app.outcome(), Outcome::RemoteSet);
        assert_eq!(app.settle().repo().unwrap().remote.as_deref(), Some(shown));
    }
}

/// What another program does while a commit is made in `folder`: `then` at the step `at`
/// (`crate::repo::between`), once.
fn meanwhile(folder: &Path, at: &'static str, then: impl FnOnce() + Send + 'static) {
    let mut then = Some(then);
    // (the folder as the app has it: by its real path)
    crate::repo::hooked(
        at,
        notes_core::vaults::real(folder).unwrap(),
        Box::new(move |step| {
            if step == at
                && let Some(then) = then.take()
            {
                then();
            }
        }),
    );
}

/// A commit takes the files of its vault alone, also where the name of the vault's folder
/// reads as a pattern that fits the folder beside it: what is there is not staged.
#[cfg(unix)]
#[test]
fn a_commit_in_a_folder_named_like_a_pattern_stages_nothing_beside_it() {
    let mut app = App::new("commit-pattern");
    for (name, sibling) in [("v*", "vOther"), ("[x]y?", "xyz")] {
        let work = format!("Work {sibling}");
        let dir = app.vault(&format!("{work}/{name}"));
        let repo = app.init(&work);
        known(&repo);
        write(
            &app.root.join(&work),
            &format!("{sibling}/Note.md"),
            "# Beside\n",
        );
        commit(&repo);
        write(
            &app.root.join(&work),
            &format!("{sibling}/Note.md"),
            "# Beside, changed\n",
        );
        write(
            &app.root.join(&work),
            &format!("{sibling}/New.md"),
            "# Beside, new\n",
        );
        write(&dir, "Note.md", "# Note, changed\n");
        app.read(&dir);
        let id = app.committed("in the vault");
        assert_eq!(
            repo.status_file(Path::new(&format!("{sibling}/Note.md")))
                .unwrap(),
            git2::Status::WT_MODIFIED,
            "{name}: not staged"
        );
        assert_eq!(
            repo.status_file(Path::new(&format!("{sibling}/New.md")))
                .unwrap(),
            git2::Status::WT_NEW,
            "{name}"
        );
        let held = committed_files(&repo, &id, "");
        assert!(
            held.contains(&(format!("{name}/Note.md"), b"# Note, changed\n".to_vec()))
                && held.contains(&(format!("{sibling}/Note.md"), b"# Beside\n".to_vec()))
                && held.len() == 2,
            "{name}"
        );
    }
}

/// A commit that cannot be published changes nothing, the user's index least of all: where
/// the branch stands elsewhere by then, another branch is checked out, or the first commit
/// of a branch was made by another program meanwhile. And what another program stages while
/// a commit is made is not lost.
#[test]
fn a_commit_leaves_what_another_program_does_meanwhile() {
    use notes_core::git::{Doing, Outcome};
    let mut app = App::new("commit-meanwhile");
    let dir = app.vault("Work/V");
    let work = app.root.join("Work");
    let repo = app.init("Work");
    known(&repo);
    write(&work, "Outside.md", "# Outside\n");
    write(&work, "Partly.md", "one\n");
    let first = commit(&repo);
    repo.branch("other", &repo.find_commit(first).unwrap(), false)
        .unwrap();
    // the user has staged a part of a file's changes outside the vault
    write(&work, "Partly.md", "one\ntwo\n");
    let mut index = repo.index().unwrap();
    index.add_path(Path::new("Partly.md")).unwrap();
    index.write().unwrap();
    write(&work, "Partly.md", "one\ntwo\nthree\n");
    write(&dir, "Note.md", "# Note, changed\n");
    app.read(&dir);
    let changed = |app: &mut App, repo: &Repository, tip: git2::Oid| {
        assert_eq!(app.commit("a commit"), [""; 0]);
        let said = app.said();
        let Outcome::Failed(Doing::Commit, problem) = app.outcome() else {
            panic!("{:?}", app.outcome())
        };
        assert!(
            problem.text().contains("changed meanwhile")
                && said.iter().any(|msg| msg.contains("changed meanwhile")),
            "{problem:?} {said:?}"
        );
        assert_eq!(
            repo.refname_to_id("refs/heads/trunk").unwrap(),
            tip,
            "the branch is where it was"
        );
    };

    // another program commits on the branch while this one is staged
    let (at, folder) = (work.clone(), dir.clone());
    meanwhile(&folder, "made", move || {
        let other = Repository::open(&at).unwrap();
        let tip = other.head().unwrap().peel_to_commit().unwrap();
        other
            .commit(
                Some("HEAD"),
                &who(),
                &who(),
                "by another program",
                &tip.tree().unwrap(),
                &[&tip],
            )
            .unwrap();
    });
    let theirs = {
        assert_eq!(app.commit("a commit"), [""; 0]);
        app.said();
        repo.refname_to_id("refs/heads/trunk").unwrap()
    };
    assert!(
        matches!(app.outcome(), Outcome::Failed(Doing::Commit, problem) if problem.text().contains("changed meanwhile")),
        "{:?}",
        app.outcome()
    );
    assert!(
        theirs != first && repo.find_commit(theirs).unwrap().message() == Ok("by another program")
    );
    assert_eq!(
        repo.status_file(Path::new("Partly.md")).unwrap(),
        git2::Status::INDEX_MODIFIED | git2::Status::WT_MODIFIED
    );

    // another branch at the same commit is checked out while this one is staged
    let at = work.clone();
    meanwhile(&dir, "staged", move || {
        Repository::open(&at)
            .unwrap()
            .set_head("refs/heads/other")
            .unwrap()
    });
    repo.reference("refs/heads/other", theirs, true, "to the same commit")
        .unwrap();
    changed(&mut app, &repo, theirs);
    assert_eq!(
        repo.refname_to_id("refs/heads/other").unwrap(),
        theirs,
        "nor did the other branch move"
    );
    repo.set_head("refs/heads/trunk").unwrap();

    // another program stages a file once the commit is published: kept
    let at = work.clone();
    meanwhile(&dir, "published", move || {
        let other = Repository::open(&at).unwrap();
        let mut index = other.index().unwrap();
        index.add_path(Path::new("Outside.md")).unwrap_or(());
        std::fs::write(at.join("Staged meanwhile.md"), "# Staged meanwhile\n").unwrap();
        index.add_path(Path::new("Staged meanwhile.md")).unwrap();
        index.write().unwrap();
    });
    let id = app.committed("a commit");
    assert_eq!(
        repo.status_file(Path::new("Staged meanwhile.md")).unwrap(),
        git2::Status::INDEX_NEW,
        "what was staged meanwhile is staged"
    );
    assert_eq!(
        repo.status_file(Path::new("Partly.md")).unwrap(),
        git2::Status::INDEX_MODIFIED | git2::Status::WT_MODIFIED,
        "and what was staged before"
    );
    assert_eq!(
        repo.status_file(Path::new("V/Note.md")).unwrap(),
        git2::Status::CURRENT,
        "the vault's file is as committed, to git too"
    );
    let held = committed_files(&repo, &id, "");
    assert!(
        held.contains(&("Partly.md".to_string(), b"one\n".to_vec()))
            && !held.iter().any(|(path, _)| path == "Staged meanwhile.md")
    );
    crate::repo::BETWEEN
        .lock()
        .unwrap()
        .retain(|(of, _)| *of != notes_core::vaults::real(&dir).unwrap());
}

/// The first commit of a branch is made only where the branch has none still: one that
/// another program made meanwhile stays, and nothing is committed over it.
#[test]
fn a_first_commit_is_not_made_over_another() {
    use notes_core::git::{Doing, Outcome};
    let mut app = App::new("commit-first");
    let dir = app.vault("V");
    let repo = app.init("V");
    known(&repo);
    app.read(&dir);
    let at = dir.clone();
    meanwhile(&dir, "made", move || {
        let other = Repository::open(&at).unwrap();
        let empty = other
            .find_tree(other.treebuilder(None).unwrap().write().unwrap())
            .unwrap();
        other
            .commit(
                Some("HEAD"),
                &who(),
                &who(),
                "theirs, the first",
                &empty,
                &[],
            )
            .unwrap();
    });
    assert_eq!(app.commit("ours, the first"), [""; 0]);
    app.settle();
    assert!(
        matches!(app.outcome(), Outcome::Failed(Doing::Commit, problem) if problem.text().contains("changed meanwhile")),
        "{:?}",
        app.outcome()
    );
    assert_eq!(
        repo.head().unwrap().peel_to_commit().unwrap().message(),
        Ok("theirs, the first")
    );
    crate::repo::BETWEEN
        .lock()
        .unwrap()
        .retain(|(of, _)| *of != notes_core::vaults::real(&dir).unwrap());
}

/// The panel's warning of Git LFS goes by every `.gitattributes` git knows of: one in a
/// folder below the top counts as the one at the top does.
#[test]
fn lfs_is_seen_in_a_gitattributes_of_any_folder() {
    let mut app = App::new("lfs-nested");
    let dir = app.vault("V");
    let repo = app.init("V");
    known(&repo);
    write(&dir, "deep/er/.gitattributes", "*.md -filter\n");
    write(&dir, "deep/er/Note.md", "# Note\n");
    commit(&repo);
    assert!(!app.read(&dir).repo().unwrap().lfs);
    write(
        &dir,
        "deep/er/.gitattributes",
        "*.bin filter=lfs diff=lfs merge=lfs -text\n",
    );
    let state = app.reread();
    assert!(
        state.repo().unwrap().lfs
            && state
                .summary(&Default::default(), std::time::SystemTime::now())
                .iter()
                .any(|(_, line)| line.contains("Git LFS")),
        "{:?}",
        state.summary(&Default::default(), std::time::SystemTime::now())
    );
}

/// A file that git keeps through a filter the app cannot run (Git LFS) is not committed as
/// it is: the whole commit is refused, with the file named, and the panel says that the
/// repository uses LFS.
#[test]
fn a_file_kept_with_lfs_is_not_committed_whole() {
    use notes_core::git::{Doing, Outcome};
    let mut app = App::new("commit-lfs");
    let dir = app.vault("V");
    let repo = app.init("V");
    known(&repo);
    write(
        &dir,
        ".gitattributes",
        "*.bin filter=lfs diff=lfs merge=lfs -text\n*.md -filter\n",
    );
    let first = commit(&repo);
    write(&dir, "Large.bin", "what LFS would keep elsewhere\n");
    write(&dir, "Note.md", "# Note, changed\n");
    let state = app.read(&dir);
    assert!(
        state.repo().unwrap().lfs
            && state
                .summary(&Default::default(), std::time::SystemTime::now())
                .iter()
                .any(|(_, line)| line.contains("Git LFS")),
        "{:?}",
        state.summary(&Default::default(), std::time::SystemTime::now())
    );
    let index = std::fs::read(dir.join(".git/index")).unwrap();
    assert_eq!(app.commit("with a large file"), [""; 0]);
    app.settle();
    let Outcome::Failed(Doing::Commit, problem) = app.outcome() else {
        panic!("{:?}", app.outcome())
    };
    assert!(
        problem.text().contains("Large.bin")
            && problem.text().contains("lfs")
            && !problem.text().contains("Note.md"),
        "{problem:?}"
    );
    assert!(
        repo.head().unwrap().target() == Some(first)
            && std::fs::read(dir.join(".git/index")).unwrap() == index
    );
    // left out, the rest is committed
    write(&dir, ".gitignore", "*.bin\n");
    app.refresh();
    app.settle();
    let id = app.committed("without it");
    assert!(
        !committed_files(&repo, &id, "")
            .iter()
            .any(|(path, _)| path == "Large.bin")
    );
}

/// A submodule is left alone by a commit, by the entry git's index has for it: it is
/// committed as it is staged, also where its folder is gone.
#[test]
fn a_commit_leaves_a_submodule_as_it_is_staged() {
    let mut app = App::new("commit-submodule");
    let dir = app.vault("V");
    let repo = app.init("V");
    known(&repo);
    let first = commit(&repo);
    // a commit that has a submodule `Lib` (of which nothing is in the folder)
    let pointer = |at: &str| git2::Oid::from_str(at).unwrap();
    let (was, staged) = (
        pointer("1111111111111111111111111111111111111111"),
        pointer("2222222222222222222222222222222222222222"),
    );
    let base = repo.find_commit(first).unwrap();
    let mut tree = repo.treebuilder(Some(&base.tree().unwrap())).unwrap();
    tree.insert("Lib", was, i32::from(git2::FileMode::Commit))
        .unwrap();
    let with = repo.find_tree(tree.write().unwrap()).unwrap();
    repo.commit(
        Some("HEAD"),
        &who(),
        &who(),
        "with a submodule",
        &with,
        &[&base],
    )
    .unwrap();
    // another program stages another pointer for it
    let mut index = repo.index().unwrap();
    index.read_tree(&with).unwrap();
    let zero = git2::IndexTime::new(0, 0);
    index
        .add(&git2::IndexEntry {
            ctime: zero,
            mtime: zero,
            dev: 0,
            ino: 0,
            mode: u32::from(git2::FileMode::Commit),
            uid: 0,
            gid: 0,
            file_size: 0,
            id: staged,
            flags: 0,
            flags_extended: 0,
            path: b"Lib".to_vec(),
        })
        .unwrap();
    index.write().unwrap();
    write(&dir, "Note.md", "# Note, changed\n");
    let state = app.read(&dir);
    assert_eq!(changes(&state), [("Note.md".to_string(), Kind::Modified)]);
    let id = app.committed("a note");
    let made = repo
        .find_commit(git2::Oid::from_str(&id).unwrap())
        .unwrap()
        .tree()
        .unwrap();
    assert_eq!(
        made.get_name("Lib").map(|entry| entry.id()),
        Some(staged),
        "as it is staged"
    );
    let mut index = repo.index().unwrap();
    index.read(true).unwrap();
    assert_eq!(
        index.get_path(Path::new("Lib"), 0).map(|entry| entry.id),
        Some(staged),
        "and stays so"
    );
    assert_eq!(changes(app.state()), []);
}

/// The outcomes of what changes a repository are numbered through all vaults: a frontend
/// that took in the last one of a vault does not miss the first of the next.
#[test]
fn outcomes_are_numbered_through_all_vaults() {
    use notes_core::command::Command;
    let mut app = App::new("outcomes");
    let (one, two) = (app.vault("One"), app.vault("Two"));
    app.read(&one);
    app.run(Command::GitInit);
    app.settle();
    app.settle();
    let first = app.core.git_outcome().unwrap().0;
    app.read(&two);
    assert_eq!(app.core.git_outcome(), None, "nothing of the last vault");
    app.run(Command::GitInit);
    app.settle();
    assert!(app.core.git_outcome().unwrap().0 > first);
}

/// The index entry git has for the file `path` of `repo`, read anew from disk.
fn entry(repo: &Repository, path: &str) -> Option<git2::IndexEntry> {
    let mut index = repo.index().unwrap();
    index.read(true).unwrap();
    index.get_path(Path::new(path), 0)
}

/// What git's index holds beside its entries stays in it through a commit: the record of a
/// conflict that was settled outside the vault (which git offers to undo). And a file
/// outside the vault whose change git can tell only by reading it — changed within the
/// moment its entry was written, to the same length — is told as changed afterwards too.
#[test]
fn a_commit_keeps_what_else_the_index_knows() {
    let mut app = App::new("commit-index-kept");
    let dir = app.vault("Work/V");
    let work = app.root.join("Work");
    let repo = app.init("Work");
    known(&repo);
    write(&work, "Settled.md", "base\n");
    write(&work, "Racy.md", "aaaa\n");
    let base = repo.find_commit(commit(&repo)).unwrap();
    // a conflict in a file outside the vault, settled: the index keeps how it stood (`REUC`)
    let with = |text: &str| {
        let mut tree = repo.treebuilder(Some(&base.tree().unwrap())).unwrap();
        tree.insert("Settled.md", repo.blob(text.as_bytes()).unwrap(), 0o100_644)
            .unwrap();
        repo.find_tree(tree.write().unwrap()).unwrap()
    };
    let theirs = repo
        .commit(
            Some("refs/heads/other"),
            &who(),
            &who(),
            "theirs",
            &with("theirs\n"),
            &[&base],
        )
        .unwrap();
    write(&work, "Settled.md", "ours\n");
    commit(&repo);
    repo.merge(&[&repo.find_annotated_commit(theirs).unwrap()], None, None)
        .unwrap();
    write(&work, "Settled.md", "ours\n");
    let mut index = repo.index().unwrap();
    index.add_path(Path::new("Settled.md")).unwrap();
    index.write().unwrap();
    repo.cleanup_state().unwrap();
    let index_file = work.join(".git/index");
    let has_record = || {
        std::fs::read(&index_file)
            .unwrap()
            .windows(4)
            .any(|sign| sign == b"REUC")
    };
    assert!(has_record(), "the index has the record of the conflict");

    // a file changed to the same length, at the very time git's index was written
    let racy = entry(&repo, "Racy.md").unwrap();
    let written = std::time::SystemTime::UNIX_EPOCH
        + Duration::new(racy.mtime.seconds() as u64, racy.mtime.nanoseconds());
    write(&work, "Racy.md", "bbbb\n");
    for file in [work.join("Racy.md"), index_file.clone()] {
        std::fs::File::options()
            .write(true)
            .open(file)
            .unwrap()
            .set_modified(written)
            .unwrap();
    }
    let seen = |path: &str| {
        Repository::open(&work)
            .unwrap()
            .status_file(Path::new(path))
            .unwrap()
    };
    assert_eq!(
        seen("Racy.md"),
        git2::Status::WT_MODIFIED,
        "git reads it to know"
    );

    write(&dir, "Note.md", "# Note, changed\n");
    app.read(&dir);
    app.committed("in the vault");
    assert!(has_record(), "the record is in the index still");
    assert_eq!(
        seen("Racy.md"),
        git2::Status::WT_MODIFIED,
        "and the change git has to read for is still seen"
    );
    assert_eq!(seen("V/Note.md"), git2::Status::CURRENT);
}

/// A commit in the vault is made whatever is staged outside it, and leaves that staged: a
/// folder outside the vault that was replaced by a file of its name.
#[test]
fn a_commit_is_made_beside_any_staging_outside_the_vault() {
    let mut app = App::new("commit-beside");
    let dir = app.vault("Work/V");
    let work = app.root.join("Work");
    let repo = app.init("Work");
    known(&repo);
    write(&work, "outside/child.md", "# Child\n");
    commit(&repo);
    std::fs::remove_dir_all(work.join("outside")).unwrap();
    write(&work, "outside", "a file where the folder was\n");
    let mut index = repo.index().unwrap();
    index.remove_path(Path::new("outside/child.md")).unwrap();
    index.add_path(Path::new("outside")).unwrap();
    index.write().unwrap();
    write(&dir, "Note.md", "# Note, changed\n");
    app.read(&dir);
    let id = app.committed("in the vault");
    let held = committed_files(&repo, &id, "");
    assert_eq!(
        held.iter()
            .map(|(path, _)| path.as_str())
            .collect::<Vec<_>>(),
        ["V/Note.md", "outside/child.md"],
        "outside, the commit has what the last one had"
    );
    // (and git's index has what was staged there: the file, and the folder's file no more)
    assert!(entry(&repo, "outside").is_some() && entry(&repo, "outside/child.md").is_none());
    assert_eq!(
        repo.status_file(Path::new("V/Note.md")).unwrap(),
        git2::Status::CURRENT
    );
}

/// A file git would change on its way in is not committed as it is: one in another encoding
/// (`working-tree-encoding`) is refused like one kept through a filter, also where it
/// appeared after the status was read. That such a file is gone is committed.
#[test]
fn a_file_git_would_convert_is_not_committed_as_it_is() {
    use notes_core::git::{Doing, Outcome};
    let mut app = App::new("commit-encoding");
    let dir = app.vault("V");
    let repo = app.init("V");
    known(&repo);
    write(&dir, "Old.txt", "committed before the rule\n");
    let first = commit(&repo);
    write(
        &dir,
        ".gitattributes",
        "*.txt working-tree-encoding=UTF-16LE\n*.bin filter=lfs\n",
    );
    write(&dir, "New.txt", "would be stored as it is\n");
    app.read(&dir);
    // (appeared since the status was read)
    write(&dir, "Late.bin", "what LFS would keep elsewhere\n");
    assert_eq!(app.commit("converted files"), [""; 0]);
    app.settle();
    let Outcome::Failed(Doing::Commit, problem) = app.outcome() else {
        panic!("{:?}", app.outcome())
    };
    let why = problem.text();
    assert!(
        why.contains("New.txt")
            && why.contains("Late.bin")
            && (why.contains("working-tree-encoding=UTF-16LE") || why.contains("filter=lfs"))
            && !why.contains("Old.txt"),
        "{why}"
    );
    assert_eq!(repo.head().unwrap().target(), Some(first));
    // gone: that is committed
    for name in ["New.txt", "Late.bin", "Old.txt"] {
        std::fs::remove_file(dir.join(name)).unwrap();
    }
    app.refresh();
    app.settle();
    let id = app.committed("without them");
    assert_eq!(
        committed_files(&repo, &id, "")
            .iter()
            .map(|(path, _)| path.as_str())
            .collect::<Vec<_>>(),
        [".gitattributes", "Note.md"]
    );
}

/// An entry of git's index as another program adds it: the blob `text` at `path`.
fn stage_as(repo: &Repository, path: &str, text: &str) {
    let zero = git2::IndexTime::new(0, 0);
    let mut index = repo.index().unwrap();
    index
        .add(&git2::IndexEntry {
            ctime: zero,
            mtime: zero,
            dev: 0,
            ino: 0,
            mode: 0o100_644,
            uid: 0,
            gid: 0,
            file_size: 0,
            id: repo.blob(text.as_bytes()).unwrap(),
            flags: 0,
            flags_extended: 0,
            path: path.as_bytes().to_vec(),
        })
        .unwrap();
    index.write().unwrap();
}

/// A file that git holds in conflict is not committed with both sides in it, also where no
/// merge is going on any more: nothing of the vault is, until it is settled. A conflict
/// outside the vault is none of the vault's: the commit is made, and the conflict stays.
#[test]
fn a_conflict_is_not_committed() {
    use notes_core::git::{Doing, Outcome};
    let mut app = App::new("commit-conflict");
    let dir = app.vault("Work/V");
    let work = app.root.join("Work");
    let repo = app.init("Work");
    known(&repo);
    write(&work, "Outside.md", "base\n");
    let base = repo.find_commit(commit(&repo)).unwrap();
    // both sides change a file: the merge stops, and its state is cleared (as after a
    // stash that did not apply): git holds the file in conflict, and no merge is going on
    let conflict = |path: &str| {
        let mut theirs = git2::build::TreeUpdateBuilder::new();
        theirs.upsert(path, repo.blob(b"theirs\n").unwrap(), git2::FileMode::Blob);
        let theirs = repo
            .find_tree(theirs.create_updated(&repo, &base.tree().unwrap()).unwrap())
            .unwrap();
        let theirs = repo
            .commit(None, &who(), &who(), "theirs", &theirs, &[&base])
            .unwrap();
        write(&work, path, "ours\n");
        commit(&repo);
        repo.merge(&[&repo.find_annotated_commit(theirs).unwrap()], None, None)
            .unwrap();
        repo.cleanup_state().unwrap();
        assert!(
            repo.state() == git2::RepositoryState::Clean && repo.index().unwrap().has_conflicts()
        );
    };
    conflict("V/Note.md");
    let tip = repo.head().unwrap().target();
    let state = app.read(&dir);
    assert_eq!(changes(&state), [("Note.md".to_string(), Kind::Conflicted)]);
    assert_eq!(app.commit("with a conflict"), [""; 0]);
    app.settle();
    let Outcome::Failed(Doing::Commit, problem) = app.outcome() else {
        panic!("{:?}", app.outcome())
    };
    assert!(
        problem.text().contains("Note.md") && problem.text().contains("conflict"),
        "{problem:?}"
    );
    assert!(
        repo.head().unwrap().target() == tip
            && std::fs::read_to_string(dir.join("Note.md"))
                .unwrap()
                .contains("<<<<<<<")
    );

    // settled by other means; then a conflict outside the vault, and a change in it
    write(&dir, "Note.md", "settled\n");
    let mut index = repo.index().unwrap();
    index.add_path(Path::new("V/Note.md")).unwrap();
    index.write().unwrap();
    commit(&repo);
    conflict("Outside.md");
    write(&dir, "Note.md", "changed in the vault\n");
    app.refresh();
    app.settle();
    let id = app.committed("beside a conflict outside");
    let held = committed_files(&repo, &id, "");
    assert!(
        held.contains(&("V/Note.md".to_string(), b"changed in the vault\n".to_vec()))
            && held.contains(&("Outside.md".to_string(), b"ours\n".to_vec())),
        "{:?}",
        held.iter()
            .map(|(p, b)| (p, String::from_utf8_lossy(b).into_owned()))
            .collect::<Vec<_>>()
    );
    let mut index = repo.index().unwrap();
    index.read(true).unwrap();
    assert!(
        index.has_conflicts(),
        "the conflict outside the vault is as it was"
    );
}

/// A vault's folder is committed where the last commit has a file of its name, in its
/// place; and where the folder is gone and a file stands there, the commit says so.
#[test]
fn a_vault_folder_takes_the_place_of_a_file() {
    use notes_core::git::{Doing, Outcome};
    let mut app = App::new("commit-place");
    std::fs::create_dir_all(app.root.join("Work/deep")).unwrap();
    let repo = app.init("Work");
    known(&repo);
    let work = app.root.join("Work");
    write(&work, "deep/V", "a file where the vault will be\n");
    write(&work, "deep/Beside.md", "# Beside\n");
    commit(&repo);
    std::fs::remove_file(work.join("deep/V")).unwrap();
    let dir = app.vault("Work/deep/V");
    app.read(&dir);
    let id = app.committed("a folder where the file was");
    assert_eq!(
        committed_files(&repo, &id, "")
            .iter()
            .map(|(path, _)| path.as_str())
            .collect::<Vec<_>>(),
        ["deep/Beside.md", "deep/V/Note.md"]
    );

    // the folder is taken away, and a file put where it was
    std::fs::remove_dir_all(&dir).unwrap();
    std::fs::write(&dir, "a file again\n").unwrap();
    assert_eq!(app.commit("no folder"), [""; 0]);
    if app.core.git_doing().is_some() {
        let Outcome::Failed(Doing::Commit, problem) = app.ended() else {
            panic!("{:?}", app.outcome())
        };
        assert!(problem.text().contains("no folder any more"), "{problem:?}");
    }
    assert_eq!(
        repo.head().unwrap().target().map(|tip| tip.to_string()),
        Some(id)
    );
}

/// A commit after `parent` that no branch of `repo` has, as the remote's: the files of
/// `parent` with each of `files` as given (none: without it).
fn theirs(repo: &Repository, parent: git2::Oid, files: &[(&str, Option<&str>)]) -> git2::Oid {
    let parent = repo.find_commit(parent).unwrap();
    let mut tree = git2::build::TreeUpdateBuilder::new();
    for (path, text) in files {
        match text {
            Some(text) => tree.upsert(
                *path,
                repo.blob(text.as_bytes()).unwrap(),
                git2::FileMode::Blob,
            ),
            None => tree.remove(*path),
        };
    }
    let tree = repo
        .find_tree(tree.create_updated(repo, &parent.tree().unwrap()).unwrap())
        .unwrap();
    repo.commit(None, &who(), &who(), "theirs", &tree, &[&parent])
        .unwrap()
}

/// What git has below `.git` that says where the repository stands: the branch, what is
/// checked out, the index, and whether a merge is going on.
fn standing(repo: &Repository) -> (Option<git2::Oid>, Vec<u8>, Option<Vec<u8>>, bool) {
    (
        repo.refname_to_id("refs/heads/trunk").ok(),
        std::fs::read(repo.path().join("HEAD")).unwrap(),
        std::fs::read(repo.path().join("index")).ok(),
        repo.path().join("MERGE_HEAD").exists(),
    )
}

/// The paths git's index holds in conflict, each with the versions it has of it (1: what
/// both began with, 2: ours, 3: theirs).
fn stages(repo: &Repository) -> Vec<(String, Vec<u16>)> {
    let mut index = repo.index().unwrap();
    index.read(true).unwrap();
    let mut found: Vec<(String, Vec<u16>)> = vec![];
    for entry in index.iter().filter(|entry| (entry.flags >> 12) & 3 != 0) {
        let path = String::from_utf8(entry.path.clone()).unwrap();
        match found.last_mut().filter(|(of, _)| *of == path) {
            Some((_, stages)) => stages.push((entry.flags >> 12) & 3),
            None => found.push((path, vec![(entry.flags >> 12) & 3])),
        }
    }
    found
}

impl App {
    /// The upstream is merged, as a frontend asks for it, and the repository read again
    /// where that changed it: what became of it.
    fn merged(&mut self) -> notes_core::git::Outcome {
        self.done(
            notes_core::command::Command::GitMerge,
            notes_core::git::Doing::Merge,
        )
    }

    /// `command`, which changes the repository as `doing`, is done, and the repository read
    /// again where it was: what became of it.
    fn done(
        &mut self,
        command: notes_core::command::Command,
        doing: notes_core::git::Doing,
    ) -> notes_core::git::Outcome {
        use notes_core::git::Outcome;
        let before = self.git().statuses;
        assert_eq!(self.run(command), [""; 0]);
        assert_eq!(self.core.git_doing(), Some(doing));
        self.until(|app| app.core.git_doing().is_none());
        let outcome = self.outcome();
        if !matches!(outcome, Outcome::Failed(..) | Outcome::NeedsIdentity { .. }) {
            self.read_after(before);
        }
        outcome
    }

    /// What was not done, and why.
    fn refused(
        &mut self,
        command: notes_core::command::Command,
        doing: notes_core::git::Doing,
    ) -> String {
        match self.done(command, doing) {
            notes_core::git::Outcome::Failed(of, problem) if of == doing => problem.text(),
            other => panic!("{other:?}"),
        }
    }
}

/// A branch that has all its upstream has is told as up to date, also where the vault has
/// changes; one that follows no branch, or is not checked out, has nothing to merge.
#[test]
fn a_branch_that_has_all_of_its_upstream_is_up_to_date() {
    use notes_core::command::Command;
    use notes_core::git::{Doing, Outcome};
    let mut app = App::new("merge-none");
    let dir = app.vault("V");
    let repo = app.init("V");
    known(&repo);
    let first = commit(&repo);
    app.read(&dir);
    let said = app.refused(Command::GitMerge, Doing::Merge);
    assert!(said.contains("follows no branch"), "{said}");

    fetched(&repo, first);
    write(&dir, "Second.md", "# Second\n");
    let second = commit(&repo);
    write(&dir, "Note.md", "# Note\n\nchanged\n");
    app.refresh();
    app.settle();
    let before = standing(&repo);
    assert_eq!(app.merged(), Outcome::UpToDate);
    assert_eq!(standing(&repo), before);
    assert_eq!(
        std::fs::read_to_string(dir.join("Note.md")).unwrap(),
        "# Note\n\nchanged\n"
    );

    // no branch is checked out
    repo.set_head_detached(second).unwrap();
    app.refresh();
    app.settle();
    let said = app.refused(Command::GitMerge, Doing::Merge);
    assert!(said.contains("detached HEAD"), "{said}");
}

/// A branch with nothing of its own is moved on to its upstream's commit, with the files of
/// that; also one that has no commit yet. Where a file stands in the way that the
/// repository does not have, nothing at all is written, and the branch stays.
#[test]
fn a_branch_with_nothing_of_its_own_is_moved_on() {
    use notes_core::command::Command;
    use notes_core::git::{Doing, Outcome};
    let mut app = App::new("merge-ff");
    let dir = app.vault("V");
    let repo = app.init("V");
    known(&repo);
    write(&dir, ".gitignore", "Zebra.md\n");
    write(&dir, "Gone.md", "# Gone\n");
    let first = commit(&repo);
    let next = theirs(
        &repo,
        first,
        &[
            ("Note.md", Some("# Note\n\ntheirs\n")),
            ("Added.md", Some("# Added\n")),
            ("deep/New.md", Some("# New\n")),
            ("Zebra.md", Some("# Zebra\n")),
            ("Gone.md", None),
        ],
    );
    fetched(&repo, next);
    assert_eq!(
        apart(&app.read(&dir).repo().unwrap().upstream),
        Some(("origin/trunk", 0, 1))
    );

    // an ignored file of the user's where the merge brings one: nothing is written, not
    // the files that come before it either
    write(&dir, "Zebra.md", "mine, and ignored\n");
    let before = (standing(&repo), on_disk(&dir, &[".git"]));
    let said = app.refused(Command::GitMerge, Doing::Merge);
    assert!(
        said.contains("stands where the merge would put one") && said.contains("Zebra.md"),
        "{said}"
    );
    assert_eq!((standing(&repo), on_disk(&dir, &[".git"])), before);

    std::fs::remove_file(dir.join("Zebra.md")).unwrap();
    let Outcome::FastForwarded {
        from: Some(from),
        to,
    } = app.merged()
    else {
        panic!("{:?}", app.outcome())
    };
    assert!(first.to_string().starts_with(&from) && next.to_string().starts_with(&to));
    assert_eq!(repo.refname_to_id("refs/heads/trunk").unwrap(), next);
    assert_eq!(repo.head().unwrap().shorthand(), Ok("trunk"));
    assert_eq!(
        on_disk(&dir, &[".git"]),
        committed_files(&repo, &next.to_string(), "")
    );
    let state = app.state().clone();
    assert!(
        changes(&state).is_empty()
            && apart(&state.repo().unwrap().upstream) == Some(("origin/trunk", 0, 0)),
        "{state:?}"
    );
    assert!(
        repo.reflog("refs/heads/trunk")
            .unwrap()
            .get(0)
            .unwrap()
            .message()
            .unwrap()
            .unwrap_or_default()
            .contains("Fast-forward")
    );

    // a branch without a commit, in a folder with nothing but what is ignored
    let empty = app.root.join("Empty");
    std::fs::create_dir_all(&empty).unwrap();
    let other = app.init("Empty");
    other
        .remote("origin", dir.to_str().unwrap())
        .unwrap()
        .fetch(&["refs/heads/trunk:refs/remotes/origin/trunk"], None, None)
        .unwrap();
    fetched(&other, next);
    app.read(&empty);
    let Outcome::FastForwarded { from: None, to } = app.merged() else {
        panic!("{:?}", app.outcome())
    };
    assert!(next.to_string().starts_with(&to) && other.head().unwrap().target() == Some(next));
    assert_eq!(
        on_disk(&empty, &[".git"]),
        committed_files(&repo, &next.to_string(), "")
    );
    assert!(changes(app.state()).is_empty());
}

/// Two sides that changed other files are merged and the merge is committed: by the user,
/// with both sides as its parents, git's message, and the files of both — on disk too.
#[test]
fn two_sides_that_do_not_conflict_are_merged_and_committed() {
    use notes_core::git::Outcome;
    let mut app = App::new("merge-clean");
    let dir = app.vault("V");
    let repo = app.init("V");
    known(&repo);
    write(&dir, "Lines.md", "one\ntwo\nthree\nfour\nfive\n");
    let first = commit(&repo);
    let their = theirs(
        &repo,
        first,
        &[
            ("Theirs.md", Some("# Theirs\n")),
            ("Lines.md", Some("one\ntwo\nthree\nfour\nfive, theirs\n")),
        ],
    );
    fetched(&repo, their);
    write(&dir, "Ours.md", "# Ours\n");
    write(&dir, "Lines.md", "one, ours\ntwo\nthree\nfour\nfive\n");
    let ours = commit(&repo);
    app.read(&dir);

    let Outcome::Merged { id, short } = app.merged() else {
        panic!("{:?}", app.outcome())
    };
    assert!(id.starts_with(&short));
    let made = repo.find_commit(git2::Oid::from_str(&id).unwrap()).unwrap();
    assert_eq!(made.parent_ids().collect::<Vec<_>>(), [ours, their]);
    assert_eq!(
        (
            made.message(),
            made.author().name(),
            made.committer().email()
        ),
        (
            Ok("Merge remote-tracking branch 'origin/trunk'\n"),
            Ok("Test"),
            Ok("test@example.invalid")
        )
    );
    assert_eq!(repo.head().unwrap().target(), Some(made.id()));
    let held = committed_files(&repo, &id, "");
    assert_eq!(
        held.iter()
            .map(|(path, _)| path.as_str())
            .collect::<Vec<_>>(),
        ["Lines.md", "Note.md", "Ours.md", "Theirs.md"]
    );
    assert_eq!(held[0].1, b"one, ours\ntwo\nthree\nfour\nfive, theirs\n");
    assert_eq!(on_disk(&dir, &[".git"]), held);
    let state = app.state().clone();
    assert!(
        changes(&state).is_empty()
            && !state.repo().unwrap().merging
            && repo.state() == git2::RepositoryState::Clean,
        "{state:?}"
    );
    assert_eq!(
        apart(&state.repo().unwrap().upstream),
        Some(("origin/trunk", 2, 0))
    );

    // where git is told never to move a branch on (`merge.ff = false`), a merge is
    // committed also for a branch that has nothing of its own
    let next = theirs(&repo, made.id(), &[("Next.md", Some("# Next\n"))]);
    fetched(&repo, next);
    repo.config()
        .unwrap()
        .open_level(git2::ConfigLevel::Local)
        .unwrap()
        .set_str("merge.ff", "false")
        .unwrap();
    app.refresh();
    app.settle();
    let Outcome::Merged { id, .. } = app.merged() else {
        panic!("{:?}", app.outcome())
    };
    assert_eq!(
        repo.find_commit(git2::Oid::from_str(&id).unwrap())
            .unwrap()
            .parent_ids()
            .collect::<Vec<_>>(),
        [made.id(), next]
    );
    assert!(dir.join("Next.md").exists() && changes(app.state()).is_empty());
}

/// A vault whose note both sides changed since the commit they share, and which follows
/// the other side: (the vault's folder, the repository, our commit, theirs). Theirs also
/// brings a file, changes one that we deleted, deletes one, and one that we deleted too.
fn two_sides(app: &App, vault: &str, work: &str) -> (PathBuf, Repository, git2::Oid, git2::Oid) {
    let dir = app.vault(vault);
    let repo = app.init(work);
    known(&repo);
    let below = if vault == work {
        String::new()
    } else {
        format!("{}/", &vault[work.len() + 1..])
    };
    write(&dir, "Left.md", "# Left\n");
    write(&dir, "Dropped.md", "# Dropped\n");
    write(&dir, "Old.md", "# Old\n");
    write(&dir, "Both.md", "# Deleted by both\n");
    let first = commit(&repo);
    let path = |name: &str| format!("{below}{name}");
    let their = theirs(
        &repo,
        first,
        &[
            (&path("Note.md"), Some("# Note\n\ntheirs\n")),
            (&path("Brought.md"), Some("# Brought\n")),
            (&path("deep/Brought.md"), Some("# Brought\n")),
            (&path("Dropped.md"), Some("# Dropped\n\nkept by them\n")),
            (&path("Old.md"), None),
            (&path("Both.md"), None),
        ],
    );
    fetched(&repo, their);
    write(&dir, "Note.md", "# Note\n\nours\n");
    write(&dir, "Left.md", "# Left\n\nours\n");
    std::fs::remove_file(dir.join("Dropped.md")).unwrap();
    std::fs::remove_file(dir.join("Both.md")).unwrap();
    let ours = commit(&repo);
    (dir, repo, ours, their)
}

/// A merge of two sides that changed the same lines stops: the files in conflict hold both
/// sides between git's marks, git's index their versions, and the merge is told as going
/// on. A file is marked as settled once its marks are gone (or anyway, where that is
/// asked), one that was deleted as deleted; with none left, a commit concludes the merge.
#[test]
fn a_merge_that_conflicts_is_settled_and_concluded() {
    use notes_core::command::Command;
    use notes_core::git::{Doing, Outcome};
    let mut app = App::new("merge-conflict");
    let (dir, repo, ours, their) = two_sides(&app, "V", "V");
    app.read(&dir);

    assert_eq!(app.merged(), Outcome::Conflicts { files: 2 });
    let text = std::fs::read_to_string(dir.join("Note.md")).unwrap();
    assert_eq!(
        text,
        "# Note\n\n<<<<<<< HEAD\nours\n=======\ntheirs\n>>>>>>> origin/trunk\n"
    );
    assert_eq!(
        stages(&repo),
        [
            ("Dropped.md".to_string(), vec![1, 3]),
            ("Note.md".to_string(), vec![1, 2, 3])
        ]
    );
    assert_eq!(
        std::fs::read_to_string(repo.path().join("MERGE_HEAD"))
            .unwrap()
            .trim(),
        their.to_string()
    );
    assert!(
        std::fs::read_to_string(repo.path().join("MERGE_MSG"))
            .unwrap()
            .starts_with(
                "Merge remote-tracking branch 'origin/trunk'\n\n# Conflicts:\n#\tDropped.md\n"
            )
    );
    assert_eq!(repo.head().unwrap().target(), Some(ours));
    // what did not conflict is merged: brought, and gone
    assert!(
        dir.join("Brought.md").exists()
            && dir.join("deep/Brought.md").exists()
            && !dir.join("Old.md").exists()
    );
    let state = app.state().clone();
    assert!(state.repo().unwrap().merging && state.repo().unwrap().conflicts_outside.is_empty());
    assert_eq!(
        changes(&state)
            .into_iter()
            .filter(|(_, kind)| *kind == Kind::Conflicted)
            .map(|(path, _)| path)
            .collect::<Vec<_>>(),
        ["Dropped.md", "Note.md"]
    );

    // not concluded with a conflict left, and no second merge beside it
    assert_eq!(app.commit(""), [""; 0]);
    app.settle();
    let Outcome::Failed(Doing::Commit, problem) = app.outcome() else {
        panic!("{:?}", app.outcome())
    };
    assert!(
        problem.text().contains("2 files are still in conflict"),
        "{problem:?}"
    );
    let said = app.refused(Command::GitMerge, Doing::Merge);
    assert!(said.contains("in progress already"), "{said}");

    // the marks are still there: not settled, unless that is asked for
    let resolve = |rel: &str, anyway| Command::GitResolve {
        rel: Some(rel.into()),
        anyway,
    };
    let said = app.refused(resolve("Note.md", false), Doing::Resolve);
    assert!(
        said.contains("conflict markers") && stages(&repo).len() == 2,
        "{said}"
    );
    let said = app.refused(resolve("Left.md", false), Doing::Resolve);
    assert!(said.contains("not in conflict"), "{said}");
    assert_eq!(
        app.done(resolve("Note.md", true), Doing::Resolve),
        Outcome::Resolved {
            rel: "Note.md".into()
        }
    );
    assert_eq!(
        repo.find_blob(entry(&repo, "Note.md").unwrap().id)
            .unwrap()
            .content(),
        text.as_bytes()
    );
    // settled by the file that is shown, as it is typed (saved first)
    assert_eq!(
        app.run(Command::SetText {
            rel: "Note.md".into(),
            text: "# Note\n\nours and theirs\n".into()
        }),
        [""; 0]
    );
    // (it is no longer in conflict: git takes it as it is with the commit)
    // the file we deleted and they changed: there as they have it; deleted, it is settled as gone
    assert_eq!(
        std::fs::read_to_string(dir.join("Dropped.md")).unwrap(),
        "# Dropped\n\nkept by them\n"
    );
    std::fs::remove_file(dir.join("Dropped.md")).unwrap();
    assert_eq!(
        app.done(resolve("Dropped.md", false), Doing::Resolve),
        Outcome::Resolved {
            rel: "Dropped.md".into()
        }
    );
    assert!(stages(&repo).is_empty() && entry(&repo, "Dropped.md").is_none());
    assert!(app.state().repo().unwrap().merging && repo.state() == git2::RepositoryState::Merge);

    // concluded, with git's message for it
    assert_eq!(app.commit(""), [""; 0]);
    let Outcome::Committed { id, note: None, .. } = app.ended() else {
        panic!("{:?}", app.outcome())
    };
    let made = repo.find_commit(git2::Oid::from_str(&id).unwrap()).unwrap();
    assert_eq!(made.parent_ids().collect::<Vec<_>>(), [ours, their]);
    assert_eq!(
        made.message(),
        Ok("Merge remote-tracking branch 'origin/trunk'\n")
    );
    let held = committed_files(&repo, &id, "");
    assert_eq!(
        held.iter()
            .map(|(path, _)| path.as_str())
            .collect::<Vec<_>>(),
        ["Brought.md", "Left.md", "Note.md", "deep/Brought.md"]
    );
    assert_eq!(held[2].1, b"# Note\n\nours and theirs\n");
    assert_eq!(on_disk(&dir, &[".git"]), held);
    let state = app.state().clone();
    assert!(
        changes(&state).is_empty() && !state.repo().unwrap().merging,
        "{state:?}"
    );
    assert!(
        repo.state() == git2::RepositoryState::Clean
            && !repo.path().join("MERGE_HEAD").exists()
            && !repo.path().join("MERGE_MSG").exists()
    );
    assert_eq!(repo.head().unwrap().target(), Some(made.id()));
}

/// A merge that is given up leaves the files it brought as the last commit has them, in the
/// worktree and in git's index, and nothing of the merge below `.git`. A file git knows
/// nothing of stays, and so does a change to a file the merge did not bring.
#[test]
fn a_merge_that_is_given_up_leaves_the_last_commit() {
    use notes_core::command::Command;
    use notes_core::git::{Doing, Outcome};
    let mut app = App::new("merge-abort");
    let (dir, repo, ours, _) = two_sides(&app, "V", "V");
    app.read(&dir);
    let said = app.refused(Command::GitAbortMerge { expect: None }, Doing::Abort);
    assert!(said.contains("No merge is in progress"), "{said}");
    let before = on_disk(&dir, &[".git"]);

    assert_eq!(app.merged(), Outcome::Conflicts { files: 2 });
    // meanwhile: a file of the user's that git knows nothing of, a change to a file the
    // merge did not bring, and work on the conflicts
    write(&dir, "Mine.md", "# Mine\n");
    write(&dir, "deep/Mine.md", "# Mine\n");
    // (also where both sides deleted a file: nothing of the merge is there)
    write(&dir, "Both.md", "# Mine now\n");
    write(&dir, "Left.md", "# Left\n\nours, and more\n");
    write(&dir, "Note.md", "# Note\n\nhalf settled\n");
    assert_eq!(
        app.done(
            Command::GitResolve {
                rel: Some("Note.md".into()),
                anyway: false
            },
            Doing::Resolve
        ),
        Outcome::Resolved {
            rel: "Note.md".into()
        }
    );

    assert_eq!(
        app.done(Command::GitAbortMerge { expect: None }, Doing::Abort),
        Outcome::Aborted
    );
    let mut kept = before.clone();
    kept.extend([
        ("Both.md".to_string(), b"# Mine now\n".to_vec()),
        ("Mine.md".to_string(), b"# Mine\n".to_vec()),
        ("deep/Mine.md".to_string(), b"# Mine\n".to_vec()),
    ]);
    kept.sort();
    kept.iter_mut()
        .find(|(path, _)| path == "Left.md")
        .unwrap()
        .1 = b"# Left\n\nours, and more\n".to_vec();
    assert_eq!(on_disk(&dir, &[".git"]), kept);
    assert!(
        repo.state() == git2::RepositoryState::Clean
            && !repo.path().join("MERGE_HEAD").exists()
            && !repo.path().join("MERGE_MSG").exists()
    );
    assert_eq!(repo.head().unwrap().target(), Some(ours));
    // git's index is the last commit's again
    assert!(stages(&repo).is_empty());
    let mut index = repo.index().unwrap();
    index.read(true).unwrap();
    assert_eq!(
        repo.diff_tree_to_index(
            Some(&repo.find_commit(ours).unwrap().tree().unwrap()),
            Some(&index),
            None
        )
        .unwrap()
        .deltas()
        .count(),
        0
    );
    let state = app.state().clone();
    assert!(!state.repo().unwrap().merging);
    assert_eq!(
        changes(&state),
        [
            ("Both.md".to_string(), Kind::Added),
            ("Left.md".to_string(), Kind::Modified),
            ("Mine.md".to_string(), Kind::Added),
            ("deep/Mine.md".to_string(), Kind::Added)
        ]
    );
}

/// Nothing is merged, and nothing changed, where the vault has a change (also one that was
/// typed and is saved for it), a file the merge brings has something staged or is kept
/// through a filter, the two sides share no history, or git is set to move a branch on only.
#[test]
fn a_merge_that_cannot_be_made_changes_nothing() {
    use notes_core::command::Command;
    use notes_core::git::Doing;
    let mut app = App::new("merge-refused");
    let dir = app.vault("V");
    let repo = app.init("V");
    known(&repo);
    write(
        &dir,
        ".gitattributes",
        "*.bin filter=lfs diff=lfs merge=lfs -text\n",
    );
    let first = commit(&repo);
    let their = theirs(&repo, first, &[("Note.md", Some("# Note\n\ntheirs\n"))]);
    fetched(&repo, their);
    app.read(&dir);
    let refused = |app: &mut App, why: &str| {
        app.refresh();
        app.settle();
        let before = (standing(&repo), on_disk(&dir, &[".git"]));
        let said = app.refused(Command::GitMerge, Doing::Merge);
        assert!(said.contains(why), "{said}");
        assert_eq!((standing(&repo), on_disk(&dir, &[".git"])), before, "{why}");
    };

    // a file git knows nothing of
    write(&dir, "New.md", "# New\n");
    refused(&mut app, "Commit your changes first");
    std::fs::remove_file(dir.join("New.md")).unwrap();
    // what is typed is saved first, and is a change then
    app.refresh();
    app.settle();
    assert_eq!(
        app.run(Command::SetText {
            rel: "Note.md".into(),
            text: "# Note\n\ntyped\n".into()
        }),
        [""; 0]
    );
    let said = app.refused(Command::GitMerge, Doing::Merge);
    assert!(
        said.contains("Commit your changes first")
            && std::fs::read_to_string(dir.join("Note.md")).unwrap() == "# Note\n\ntyped\n",
        "{said}"
    );
    assert_eq!(repo.head().unwrap().target(), Some(first));
    // staged by other means, with the file as the commit has it: no change of the vault's,
    // and not written over
    write(&dir, "Note.md", "# Note\n");
    stage_as(&repo, "Note.md", "# Note\n\nstaged\n");
    refused(&mut app, "staged changes of their own (Note.md)");
    let mut index = repo.index().unwrap();
    index.add_path(Path::new("Note.md")).unwrap();
    index.write().unwrap();
    // a file that Git LFS keeps
    fetched(
        &repo,
        theirs(&repo, their, &[("Large.bin", Some("a pointer\n"))]),
    );
    refused(&mut app, "filter=lfs");
    // a commit that has nothing to do with ours
    let tree = repo.find_commit(their).unwrap().tree().unwrap();
    fetched(
        &repo,
        repo.commit(None, &who(), &who(), "of another history", &tree, &[])
            .unwrap(),
    );
    refused(&mut app, "share no history");
    // two sides, where git is told to merge none
    fetched(&repo, their);
    write(&dir, "Ours.md", "# Ours\n");
    commit(&repo);
    repo.config()
        .unwrap()
        .open_level(git2::ConfigLevel::Local)
        .unwrap()
        .set_str("merge.ff", "only")
        .unwrap();
    refused(&mut app, "merge.ff = only");
}

/// A merge that is to be committed waits for who makes the commits, as a commit does, and
/// is made once that is said.
#[test]
fn a_merge_waits_for_who_makes_it() {
    use notes_core::command::Command;
    use notes_core::git::{Doing, Outcome};
    let mut app = App::new("merge-who");
    let dir = app.vault("V");
    let repo = app.init("V");
    let first = commit(&repo);
    let their = theirs(&repo, first, &[("Theirs.md", Some("# Theirs\n"))]);
    fetched(&repo, their);
    write(&dir, "Ours.md", "# Ours\n");
    let ours = commit(&repo);
    app.read(&dir);
    assert_eq!(
        app.merged(),
        Outcome::NeedsIdentity {
            name: String::new(),
            email: String::new()
        }
    );
    assert!(repo.head().unwrap().target() == Some(ours) && !dir.join("Theirs.md").exists());
    // (what the repository knows of the upstream moves on while they are asked, as by a
    // fetch in the background: the merge is of the commit it was asked for)
    fetched(
        &repo,
        theirs(&repo, their, &[("Newer.md", Some("# Newer\n"))]),
    );

    app.run(Command::GitIdentity {
        name: "Ann".into(),
        email: "ann@example.invalid".into(),
    });
    assert_eq!(app.core.git_doing(), Some(Doing::Identity));
    app.settle();
    assert_eq!(
        app.core.git_doing(),
        Some(Doing::Merge),
        "and now the merge"
    );
    app.settle();
    let Outcome::Merged { id, .. } = app.outcome() else {
        panic!("{:?}", app.outcome())
    };
    app.settle();
    let made = repo.find_commit(git2::Oid::from_str(&id).unwrap()).unwrap();
    assert_eq!(
        (made.author().name(), made.parent_ids().collect::<Vec<_>>()),
        (Ok("Ann"), vec![ours, their])
    );
    assert!(
        dir.join("Theirs.md").exists()
            && !dir.join("Newer.md").exists()
            && changes(app.state()).is_empty()
    );
}

/// The merge of a vault that is a folder of a larger repository is of all of that: what
/// conflicts outside the vault is told by its path there, is not settled here, and keeps
/// the merge from being concluded until it is settled by other means. A file outside the
/// vault that stands in the way keeps the merge from being begun.
#[test]
fn a_merge_is_of_the_whole_repository() {
    use notes_core::command::Command;
    use notes_core::git::{Doing, Outcome};
    let mut app = App::new("merge-larger");
    let dir = app.vault("Work/V");
    let work = app.root.join("Work");
    let repo = app.init("Work");
    known(&repo);
    write(&work, "Outside.md", "base\n");
    let first = commit(&repo);
    let their = theirs(
        &repo,
        first,
        &[
            ("Outside.md", Some("theirs\n")),
            ("V/Note.md", Some("# Note\n\ntheirs\n")),
            ("Beside.md", Some("# Beside\n")),
        ],
    );
    fetched(&repo, their);
    write(&work, "Outside.md", "ours\n");
    write(&dir, "Note.md", "# Note\n\nours\n");
    let ours = commit(&repo);
    app.read(&dir);

    // a file of the user's outside the vault, where the merge brings one
    write(&work, "Beside.md", "mine\n");
    let before = (standing(&repo), on_disk(&work, &[".git"]));
    let said = app.refused(Command::GitMerge, Doing::Merge);
    assert!(said.contains("would be overwritten by merge"), "{said}");
    assert_eq!((standing(&repo), on_disk(&work, &[".git"])), before);
    std::fs::remove_file(work.join("Beside.md")).unwrap();

    assert_eq!(app.merged(), Outcome::Conflicts { files: 2 });
    let state = app.state().clone();
    assert_eq!(state.repo().unwrap().conflicts_outside, ["Outside.md"]);
    assert_eq!(changes(&state), [("Note.md".to_string(), Kind::Conflicted)]);
    assert!(
        state
            .summary(&Default::default(), std::time::SystemTime::now())
            .iter()
            .any(|(_, line)| line.contains("Conflicts outside the vault")
                && line.contains("Outside.md")),
        "{:?}",
        state.summary(&Default::default(), std::time::SystemTime::now())
    );
    assert!(
        std::fs::read_to_string(work.join("Outside.md"))
            .unwrap()
            .contains("<<<<<<<")
            && work.join("Beside.md").exists()
    );

    // the vault's file is settled here; the other is not the vault's
    write(&dir, "Note.md", "# Note\n\nsettled\n");
    assert_eq!(
        app.done(
            Command::GitResolve {
                rel: Some("Note.md".into()),
                anyway: false
            },
            Doing::Resolve
        ),
        Outcome::Resolved {
            rel: "Note.md".into()
        }
    );
    let said = app.refused(
        Command::GitResolve {
            rel: Some("../Outside.md".into()),
            anyway: true,
        },
        Doing::Resolve,
    );
    assert!(said.contains("not in conflict"), "{said}");
    assert_eq!(app.commit("not yet"), [""; 0]);
    app.settle();
    let Outcome::Failed(Doing::Commit, problem) = app.outcome() else {
        panic!("{:?}", app.outcome())
    };
    assert!(
        problem.text().contains("1 files are still in conflict")
            && repo.head().unwrap().target() == Some(ours),
        "{problem:?}"
    );

    // settled with another tool: concluded, with all of the repository in the commit
    write(&work, "Outside.md", "settled outside\n");
    let mut index = repo.index().unwrap();
    index.read(true).unwrap();
    index.add_path(Path::new("Outside.md")).unwrap();
    index.write().unwrap();
    app.refresh();
    assert!(app.settle().repo().unwrap().conflicts_outside.is_empty());
    let id = app.committed("merged by hand");
    let made = repo.find_commit(git2::Oid::from_str(&id).unwrap()).unwrap();
    assert_eq!(
        (made.parent_ids().collect::<Vec<_>>(), made.message()),
        (vec![ours, their], Ok("merged by hand\n"))
    );
    assert_eq!(committed_files(&repo, &id, ""), on_disk(&work, &[".git"]));
    assert_eq!(
        std::fs::read_to_string(work.join("Outside.md")).unwrap(),
        "settled outside\n"
    );
    assert!(repo.state() == git2::RepositoryState::Clean && !app.state().repo().unwrap().merging);
}

/// A merge that was begun and not concluded — the app was closed, or it ended — is found
/// again as going on by an app that starts, which settles, concludes or gives it up from
/// there: all of it is in the repository, nothing in the app.
#[test]
fn a_merge_that_was_interrupted_is_gone_on_with() {
    use notes_core::command::Command;
    use notes_core::git::{Doing, Outcome};
    let mut app = App::new("merge-again");
    let (dir, repo, ours, their) = two_sides(&app, "V", "V");
    app.read(&dir);
    let before = on_disk(&dir, &[".git"]);
    assert_eq!(app.merged(), Outcome::Conflicts { files: 2 });

    // another git for the app, which knows nothing of what the last did
    install(&mut app.core);
    let state = app.read(&dir);
    assert!(
        state.repo().unwrap().merging
            && changes(&state)
                .iter()
                .filter(|(_, kind)| *kind == Kind::Conflicted)
                .count()
                == 2,
        "{state:?}"
    );
    assert_eq!(
        app.done(Command::GitAbortMerge { expect: None }, Doing::Abort),
        Outcome::Aborted
    );
    assert!(
        on_disk(&dir, &[".git"]) == before
            && repo.state() == git2::RepositoryState::Clean
            && changes(app.state()).is_empty()
    );

    assert_eq!(app.merged(), Outcome::Conflicts { files: 2 });
    install(&mut app.core);
    assert!(app.read(&dir).repo().unwrap().merging);
    write(&dir, "Note.md", "# Note\n\nsettled\n");
    for rel in ["Note.md", "Dropped.md"] {
        assert_eq!(
            app.done(
                Command::GitResolve {
                    rel: Some(rel.into()),
                    anyway: false
                },
                Doing::Resolve
            ),
            Outcome::Resolved { rel: rel.into() }
        );
    }
    install(&mut app.core);
    assert!(app.read(&dir).repo().unwrap().merging);
    let id = app.committed("");
    let made = repo.find_commit(git2::Oid::from_str(&id).unwrap()).unwrap();
    assert_eq!(
        (made.parent_ids().collect::<Vec<_>>(), made.message()),
        (
            vec![ours, their],
            Ok("Merge remote-tracking branch 'origin/trunk'\n")
        )
    );
    assert!(
        repo.state() == git2::RepositoryState::Clean
            && committed_files(&repo, &id, "") == on_disk(&dir, &[".git"])
    );
}

/// A branch that another program moves while it is merged stays where that program put it:
/// it is moved from where it stood, or not at all. The files are as the merge left them,
/// and that is said.
#[test]
fn a_merge_leaves_a_branch_that_was_moved_meanwhile() {
    use notes_core::command::Command;
    use notes_core::git::Doing;
    let mut app = App::new("merge-meanwhile");
    let dir = app.vault("V");
    let repo = app.init("V");
    known(&repo);
    let first = commit(&repo);
    let their = theirs(&repo, first, &[("Note.md", Some("# Note\n\ntheirs\n"))]);
    let other = theirs(&repo, first, &[("Else.md", Some("# Else\n"))]);
    fetched(&repo, their);
    app.read(&dir);
    let moves = |at: &'static str| {
        let at_dir = dir.clone();
        meanwhile(&dir, at, move || {
            drop(
                Repository::open(at_dir)
                    .unwrap()
                    .reference("refs/heads/trunk", other, true, "another program")
                    .unwrap(),
            )
        });
    };

    // moved while the files were written (a branch that is moved on: the upstream's files
    // by then): they stay, and show as changes against the branch
    moves("checked out");
    let said = app.refused(Command::GitMerge, Doing::Merge);
    assert!(
        said.contains("was moved by another program") && said.contains("as the merge left them"),
        "{said}"
    );
    assert_eq!(repo.refname_to_id("refs/heads/trunk").unwrap(), other);
    assert_eq!(
        std::fs::read_to_string(dir.join("Note.md")).unwrap(),
        "# Note\n\ntheirs\n"
    );
    assert!(!repo.path().join("MERGE_HEAD").exists());
}

/// The notes a merge wrote are read again right after it, also in a vault whose folder
/// nothing watches: the one that is open shows what the merge brought, in its tab, with
/// nothing to ask.
#[test]
fn an_open_note_is_read_again_after_a_merge() {
    use notes_core::command::Command;
    use notes_core::git::{Doing, Outcome};
    use notes_core::workspace::Tab;
    let mut app = App::new("merge-reload");
    let (dir, repo, _, _) = two_sides(&app, "V", "V");
    let ours = repo.head().unwrap().target().unwrap();
    // (first as a branch that is moved on: from the commit the two share)
    let first = repo.find_commit(ours).unwrap().parent_id(0).unwrap();
    repo.reference("refs/heads/trunk", first, true, "back")
        .unwrap();
    repo.checkout_head(Some(git2::build::CheckoutBuilder::new().force()))
        .unwrap();
    app.read(&dir);
    assert!(!app.core.vault.is_watched());
    app.run(Command::Open {
        rel: "Old.md".into(),
        new_tab: false,
    });
    app.run(Command::Open {
        rel: "Note.md".into(),
        new_tab: true,
    });
    let shown = |app: &App| {
        (
            app.core.ws.tab(),
            app.core
                .vault
                .note(Path::new("Note.md"))
                .map(|note| note.text.clone()),
            app.core.vault.dirty().is_empty(),
        )
    };
    assert_eq!(
        shown(&app),
        (
            Tab::Note("Note.md".into()),
            Some("# Note\n".to_string()),
            true
        )
    );

    assert!(matches!(app.merged(), Outcome::FastForwarded { .. }));
    assert_eq!(
        shown(&app),
        (
            Tab::Note("Note.md".into()),
            Some("# Note\n\ntheirs\n".to_string()),
            true
        )
    );
    assert!(
        app.core.vault.note(Path::new("Brought.md")).is_some()
            && app.core.vault.note(Path::new("Old.md")).is_none()
    );
    // (the tab of a file the merge deleted shows no file any more, and is not the one in front)
    assert_eq!(
        app.core
            .ws
            .tabs
            .iter()
            .map(|tab| tab.tab.clone())
            .collect::<Vec<_>>(),
        [Tab::Empty, Tab::Note("Note.md".into())]
    );

    // two sides: the note holds both, and after the merge is given up ours again
    repo.reference("refs/heads/trunk", ours, true, "ours")
        .unwrap();
    repo.checkout_head(Some(git2::build::CheckoutBuilder::new().force()))
        .unwrap();
    app.core.rescan(&mut ());
    app.refresh();
    app.settle();
    assert_eq!(app.merged(), Outcome::Conflicts { files: 2 });
    assert!(shown(&app).1.is_some_and(|text| text.contains("<<<<<<<")) && shown(&app).2);
    assert_eq!(
        app.done(Command::GitAbortMerge { expect: None }, Doing::Abort),
        Outcome::Aborted
    );
    assert_eq!(
        shown(&app),
        (
            Tab::Note("Note.md".into()),
            Some("# Note\n\nours\n".to_string()),
            true
        )
    );
}

/// A merge writes no file that holds something of the user's, anywhere in the repository:
/// one of the files it would write that has a change, staged or not, keeps the merge from
/// being begun. A file both sides changed alike is none the merge writes: a change the
/// user made to it stays through the merge, and through giving the merge up.
#[test]
fn a_merge_writes_no_file_that_holds_something_of_the_users() {
    use notes_core::command::Command;
    use notes_core::git::{Doing, Outcome};
    let mut app = App::new("merge-free");
    let dir = app.vault("Work/V");
    let work = app.root.join("Work");
    let repo = app.init("Work");
    known(&repo);
    write(&work, "Outside.md", "base\n");
    write(&work, "Shared.md", "base\n");
    let first = commit(&repo);
    let their = theirs(
        &repo,
        first,
        &[
            ("Outside.md", Some("theirs\n")),
            ("Shared.md", Some("shared\n")),
            ("V/Note.md", Some("# Note\n\ntheirs\n")),
        ],
    );
    fetched(&repo, their);
    write(&work, "Shared.md", "shared\n");
    write(&dir, "Note.md", "# Note\n\nours\n");
    let ours = commit(&repo);
    app.read(&dir);
    let refused = |app: &mut App, why: &str| {
        let before = (standing(&repo), on_disk(&work, &[".git"]));
        let said = app.refused(Command::GitMerge, Doing::Merge);
        assert!(said.contains(why), "{said}");
        assert_eq!(
            (standing(&repo), on_disk(&work, &[".git"])),
            before,
            "{why}"
        );
    };

    // a file the merge would write, outside the vault, changed and not committed
    write(&work, "Outside.md", "mine\n");
    refused(&mut app, "would be overwritten by merge");
    // staged, with the file as the commit has it
    write(&work, "Outside.md", "base\n");
    stage_as(&repo, "Outside.md", "staged\n");
    refused(&mut app, "staged changes of their own (Outside.md)");
    let mut index = repo.index().unwrap();
    index.add_path(Path::new("Outside.md")).unwrap();
    index.write().unwrap();

    // a file both sides have alike, changed here: the merge leaves it alone, and so does
    // giving the merge up
    write(&work, "Shared.md", "personal\n");
    assert_eq!(app.merged(), Outcome::Conflicts { files: 1 });
    assert_eq!(
        std::fs::read_to_string(work.join("Shared.md")).unwrap(),
        "personal\n"
    );
    assert_eq!(
        std::fs::read_to_string(work.join("Outside.md")).unwrap(),
        "theirs\n"
    );
    assert_eq!(
        app.done(Command::GitAbortMerge { expect: None }, Doing::Abort),
        Outcome::Aborted
    );
    assert_eq!(
        std::fs::read_to_string(work.join("Shared.md")).unwrap(),
        "personal\n"
    );
    assert_eq!(
        (
            std::fs::read_to_string(work.join("Outside.md"))
                .unwrap()
                .as_str(),
            std::fs::read_to_string(dir.join("Note.md"))
                .unwrap()
                .as_str()
        ),
        ("base\n", "# Note\n\nours\n")
    );
    assert!(
        repo.state() == git2::RepositoryState::Clean
            && repo.head().unwrap().target() == Some(ours)
            && changes(app.state()).is_empty()
    );
}

/// Giving a merge up takes away nothing outside the worktree: where a folder with a file
/// of the merge was made a link to another folder meanwhile, the file there stays. And it
/// puts back what the merge renamed and what it made executable.
#[cfg(unix)]
#[test]
fn a_merge_that_is_given_up_follows_no_link_and_puts_back_names_and_modes() {
    use notes_core::command::Command;
    use notes_core::git::{Doing, Outcome};
    use std::os::unix::fs::PermissionsExt;
    let mut app = App::new("merge-abort-link");
    let dir = app.vault("V");
    let repo = app.init("V");
    known(&repo);
    write(
        &dir,
        "Left.md",
        "# Left, a text long enough to be found again under another name\n",
    );
    write(&dir, "Run.sh", "#!/bin/sh\n");
    let first = repo.find_commit(commit(&repo)).unwrap();
    // theirs: the note changed (ours too), a file renamed, one made executable, one brought
    let their = {
        let mut tree = git2::build::TreeUpdateBuilder::new();
        let blob = |path: &str| {
            first
                .tree()
                .unwrap()
                .get_path(Path::new(path))
                .unwrap()
                .id()
        };
        tree.upsert(
            "Note.md",
            repo.blob(b"# Note\n\ntheirs\n").unwrap(),
            git2::FileMode::Blob,
        );
        tree.remove("Left.md")
            .upsert("Moved.md", blob("Left.md"), git2::FileMode::Blob);
        tree.upsert("Run.sh", blob("Run.sh"), git2::FileMode::BlobExecutable);
        tree.upsert(
            "deep/Brought.md",
            repo.blob(b"# Brought\n").unwrap(),
            git2::FileMode::Blob,
        );
        let tree = repo
            .find_tree(tree.create_updated(&repo, &first.tree().unwrap()).unwrap())
            .unwrap();
        repo.commit(None, &who(), &who(), "theirs", &tree, &[&first])
            .unwrap()
    };
    fetched(&repo, their);
    write(&dir, "Note.md", "# Note\n\nours\n");
    commit(&repo);
    app.read(&dir);
    let before = on_disk(&dir, &[".git"]);
    let runs = |dir: &Path| {
        std::fs::metadata(dir.join("Run.sh"))
            .unwrap()
            .permissions()
            .mode()
            & 0o111
            != 0
    };

    assert_eq!(app.merged(), Outcome::Conflicts { files: 1 });
    assert!(
        dir.join("Moved.md").exists()
            && !dir.join("Left.md").exists()
            && runs(&dir)
            && dir.join("deep/Brought.md").exists()
    );
    // the folder of a file the merge brought is a link out of the repository now
    let elsewhere = app.root.join("Elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    std::fs::write(elsewhere.join("Brought.md"), "not the merge's\n").unwrap();
    std::fs::remove_dir_all(dir.join("deep")).unwrap();
    std::os::unix::fs::symlink(&elsewhere, dir.join("deep")).unwrap();

    // What the user put where the merge wrote a file is not taken away with it: a folder
    // with a file in it at the place of a file, a file at the place of a folder on the way.
    std::fs::remove_file(dir.join("Moved.md")).unwrap();
    write(&dir, "Moved.md/precious", "the user's\n");
    let Outcome::Failed(Doing::Abort, problem) =
        app.done(Command::GitAbortMerge { expect: None }, Doing::Abort)
    else {
        panic!("{:?}", app.outcome())
    };
    assert!(problem.text().contains("Moved.md"), "{problem:?}");
    assert!(
        dir.join("Moved.md/precious").exists() && repo.state() == git2::RepositoryState::Merge,
        "nothing was changed"
    );
    std::fs::remove_dir_all(dir.join("Moved.md")).unwrap();

    assert_eq!(
        app.done(Command::GitAbortMerge { expect: None }, Doing::Abort),
        Outcome::Aborted
    );
    assert_eq!(
        std::fs::read_to_string(elsewhere.join("Brought.md")).unwrap(),
        "not the merge's\n"
    );
    assert!(dir.join("Left.md").exists() && !dir.join("Moved.md").exists() && !runs(&dir));
    // (the link is the user's, and stays: nothing else is left of the merge)
    assert_eq!(changes(app.state()), [("deep".to_string(), Kind::Added)]);
    std::fs::remove_file(dir.join("deep")).unwrap();
    assert_eq!(on_disk(&dir, &[".git"]), before);
    assert!(repo.state() == git2::RepositoryState::Clean);
}

/// The rules that say which files go through a filter may come with the merge, together
/// with the files they are about: they are read from what is merged, not from the files
/// that are there, and such a merge is not made — whichever way it would go.
#[test]
fn a_filter_that_comes_with_the_merge_is_seen() {
    use notes_core::command::Command;
    use notes_core::git::Doing;
    let mut app = App::new("merge-filter");
    let dir = app.vault("V");
    let repo = app.init("V");
    known(&repo);
    let first = commit(&repo);
    app.read(&dir);
    let refused = |app: &mut App, why: &str, name: &str| {
        app.refresh();
        app.settle();
        let before = (standing(&repo), on_disk(&dir, &[".git"]));
        let said = app.refused(Command::GitMerge, Doing::Merge);
        assert!(said.contains(why) && said.contains(name), "{said}");
        assert_eq!((standing(&repo), on_disk(&dir, &[".git"])), before, "{why}");
    };
    // a branch that is moved on: an encoding, then a filter
    fetched(
        &repo,
        theirs(
            &repo,
            first,
            &[
                (
                    ".gitattributes",
                    Some("*.txt working-tree-encoding=UTF-16\n"),
                ),
                ("Wide.txt", Some("wide\n")),
            ],
        ),
    );
    refused(&mut app, "working-tree-encoding=UTF-16", "Wide.txt");
    let their = theirs(
        &repo,
        first,
        &[
            (
                "deep/.gitattributes",
                Some("*.bin filter=lfs diff=lfs merge=lfs -text\n"),
            ),
            ("deep/Large.bin", Some("a pointer\n")),
        ],
    );
    fetched(&repo, their);
    refused(&mut app, "filter=lfs", "deep/Large.bin");
    // two sides that are merged and committed
    write(&dir, "Ours.md", "# Ours\n");
    commit(&repo);
    refused(&mut app, "filter=lfs", "deep/Large.bin");
    // two sides that conflict
    fetched(
        &repo,
        theirs(&repo, their, &[("Note.md", Some("# Note\n\ntheirs\n"))]),
    );
    write(&dir, "Note.md", "# Note\n\nours\n");
    commit(&repo);
    refused(&mut app, "filter=lfs", "deep/Large.bin");
    // the filter is for the very file the two sides conflict in
    fetched(
        &repo,
        theirs(
            &repo,
            first,
            &[
                (".gitattributes", Some("Note.md filter=lfs\n")),
                ("Note.md", Some("# Note\n\ntheirs\n")),
            ],
        ),
    );
    refused(&mut app, "filter=lfs", "Note.md");
}

/// The commit that concludes a merge takes no marks of a conflict that came back after
/// their file was marked as settled (an edit undone): it says which file. Marked as
/// settled with its marks, on purpose, the file is committed with them. And a file that
/// cannot be looked at is not settled as deleted: only one that is gone is.
#[test]
fn marks_that_came_back_are_not_committed() {
    use notes_core::command::Command;
    use notes_core::git::{Doing, Outcome};
    let mut app = App::new("merge-marks");
    let dir = app.vault("V");
    let repo = app.init("V");
    known(&repo);
    write(&dir, "deep/Both.md", "base\n");
    let first = commit(&repo);
    fetched(
        &repo,
        theirs(
            &repo,
            first,
            &[
                ("Note.md", Some("# Note\n\ntheirs\n")),
                ("deep/Both.md", Some("theirs\n")),
            ],
        ),
    );
    write(&dir, "Note.md", "# Note\n\nours\n");
    write(&dir, "deep/Both.md", "ours\n");
    let ours = commit(&repo);
    app.read(&dir);
    assert_eq!(app.merged(), Outcome::Conflicts { files: 2 });
    let marks = std::fs::read_to_string(dir.join("Note.md")).unwrap();
    let resolve = |rel: &str, anyway| Command::GitResolve {
        rel: Some(rel.into()),
        anyway,
    };

    // a file that cannot be looked at (its folder is a file now) is not taken for deleted
    let both = std::fs::read(dir.join("deep/Both.md")).unwrap();
    std::fs::remove_dir_all(dir.join("deep")).unwrap();
    std::fs::write(dir.join("deep"), "a file where the folder was\n").unwrap();
    let said = app.refused(resolve("deep/Both.md", false), Doing::Resolve);
    assert!(
        said.contains("deep/Both.md") && stages(&repo).len() == 2,
        "{said}"
    );
    std::fs::remove_file(dir.join("deep")).unwrap();
    write(&dir, "deep/Both.md", &String::from_utf8(both).unwrap());
    // gone: settled as deleted
    std::fs::remove_file(dir.join("deep/Both.md")).unwrap();
    assert_eq!(
        app.done(resolve("deep/Both.md", false), Doing::Resolve),
        Outcome::Resolved {
            rel: "deep/Both.md".into()
        }
    );

    // settled, and then the marks are back
    write(&dir, "Note.md", "# Note\n\nsettled\n");
    assert_eq!(
        app.done(resolve("Note.md", false), Doing::Resolve),
        Outcome::Resolved {
            rel: "Note.md".into()
        }
    );
    write(&dir, "Note.md", &marks);
    assert_eq!(app.commit(""), [""; 0]);
    app.settle();
    let Outcome::Failed(Doing::Commit, problem) = app.outcome() else {
        panic!("{:?}", app.outcome())
    };
    assert!(
        problem.text().contains("Note.md")
            && problem
                .text()
                .contains("were not in it when it was marked as resolved"),
        "{problem:?}"
    );
    assert!(
        repo.head().unwrap().target() == Some(ours) && repo.state() == git2::RepositoryState::Merge
    );
    assert_eq!(
        repo.find_blob(entry(&repo, "Note.md").unwrap().id)
            .unwrap()
            .content(),
        b"# Note\n\nsettled\n",
        "git's index is as it was"
    );

    // kept on purpose: settled once more as it is, and committed so
    let said = app.refused(resolve("Note.md", false), Doing::Resolve);
    assert!(said.contains("not in conflict"), "{said}");
    assert_eq!(
        app.done(resolve("Note.md", true), Doing::Resolve),
        Outcome::Resolved {
            rel: "Note.md".into()
        }
    );
    let id = app.committed("");
    assert_eq!(
        committed_files(&repo, &id, ""),
        [("Note.md".to_string(), marks.into_bytes())]
    );
    assert!(repo.state() == git2::RepositoryState::Clean);
}

/// A remote of the test's own for `repo`: a repository without files beside it, in the
/// folder `name` of the test's, known to `repo` as `origin` by its path.
fn remote(app: &App, repo: &Repository, name: &str) -> Repository {
    let at = app.root.join(name);
    crate::test_hooks::remote_at(repo.workdir().unwrap(), &at);
    Repository::open_bare(&at).unwrap()
}

/// Somebody else pushes to the remote `bare`: a commit on its `trunk`, with `files`.
fn pushed_by_another(bare: &Repository, files: &[(&str, Option<&str>)]) -> git2::Oid {
    let id = theirs(bare, bare.refname_to_id("refs/heads/trunk").unwrap(), files);
    bare.reference("refs/heads/trunk", id, true, "pushed by another")
        .unwrap();
    id
}

impl App {
    /// Frames, each when the app was woken, until `there`.
    ///
    /// What the test changed since the last frame (a vault opened, a setting) may be asked
    /// of the worker only by a frame, and nothing wakes the app for it: a frame is taken
    /// first, unwoken, where `there` is not so yet.
    fn until(&mut self, there: impl Fn(&mut App) -> bool) {
        if !there(self) {
            self.frame();
        }
        while !there(self) {
            self.woken_frame(Instant::now(), &mut ());
        }
        // (what the frames before took in is what the test waited for, too)
        self.unclaimed = 0;
    }

    /// The repository is read again, and that reading taken in.
    fn reread(&mut self) -> State {
        let before = self.git().statuses;
        self.refresh();
        self.read_after(before);
        self.state().clone()
    }

    /// Every reading of the repository that was asked for is taken in: also one a frame
    /// took in together with what it was asked after, and none that is asked later.
    fn read_in(&mut self) {
        let asked = self.git().statuses;
        self.until(|app| app.git().read_serial >= asked);
    }

    /// The repository was asked to be read again since `before` readings were asked for
    /// (`Git::statuses`), and that reading is taken in (`read_in`): a reading taken in
    /// before does not stand for it.
    fn read_after(&mut self, before: u64) {
        assert!(
            self.git().statuses > before,
            "the repository was not asked to be read again"
        );
        self.read_in();
    }

    /// `command`, which asks something of the remote as `doing`, is done (however often
    /// the app is told how far it is meanwhile), and the repository read again where
    /// that went well: what became of it.
    fn remotely(
        &mut self,
        command: notes_core::command::Command,
        doing: notes_core::git::Doing,
    ) -> notes_core::git::Outcome {
        assert_eq!(self.run(command), [""; 0]);
        assert_eq!(self.core.git_doing(), Some(doing));
        self.ended()
    }

    /// What is being done ends, and the repository is read again where that went well.
    fn ended(&mut self) -> notes_core::git::Outcome {
        use notes_core::git::Outcome;
        // (asked for once it is over: not yet)
        assert!(self.core.git_doing().is_some(), "something is being done");
        let before = self.git().statuses;
        self.until(|app| app.core.git_doing().is_none());
        assert!(self.core.git_progress().is_none());
        let outcome = self.outcome();
        // (a sign-in that is kept or forgotten changes nothing of the repository: not read)
        if !matches!(
            outcome,
            Outcome::Failed(..)
                | Outcome::NeedsIdentity { .. }
                | Outcome::SignedIn { .. }
                | Outcome::SignedOut { .. }
        ) {
            self.read_after(before);
        }
        outcome
    }

    /// What was asked of the remote and not done, and why.
    fn not_done(
        &mut self,
        command: notes_core::command::Command,
        doing: notes_core::git::Doing,
    ) -> String {
        match self.remotely(command, doing) {
            notes_core::git::Outcome::Failed(of, problem) if of == doing => problem.text(),
            other => panic!("{other:?}"),
        }
    }
}

/// A remote at an SSH address, in either way of writing one, is pushed to and fetched from
/// through the program that stands in for `ssh` (`ssh_stand_in`), which nobody signs in at.
#[cfg(unix)]
#[test]
fn a_remote_is_spoken_to_over_ssh() {
    use notes_core::command::Command;
    use notes_core::git::{Doing, Outcome};
    if !crate::test_hooks::has_git() {
        return;
    }
    crate::test_hooks::ssh_stand_in();
    let mut app = App::new("ssh");
    let dir = app.vault("V");
    let repo = app.init("V");
    known(&repo);
    let first = commit(&repo);
    app.read(&dir);
    let bare = remote(&app, &repo, "Remote.git");
    let at = crate::test_hooks::local_address(bare.path());
    assert_eq!(
        app.done(
            Command::GitSetRemote {
                url: format!("ssh://git@example.invalid{at}")
            },
            Doing::Remote
        ),
        Outcome::RemoteSet
    );
    assert_eq!(
        app.remotely(Command::GitPush, Doing::Push),
        Outcome::Pushed {
            to: "origin/trunk".into(),
            upstream_set: true
        }
    );
    assert_eq!(bare.refname_to_id("refs/heads/trunk").unwrap(), first);
    // somebody else pushes; it is fetched over the other way of writing the address
    crate::test_hooks::pushed_by_another(bare.path(), "Theirs.md", "theirs\n");
    assert_eq!(
        app.done(
            Command::GitSetRemote {
                url: format!("git@example.invalid:{at}")
            },
            Doing::Remote
        ),
        Outcome::RemoteSet
    );
    assert_eq!(
        app.remotely(Command::GitFetch, Doing::Fetch),
        Outcome::Fetched
    );
    assert_eq!(
        repo.refname_to_id("refs/remotes/origin/trunk").unwrap(),
        bare.refname_to_id("refs/heads/trunk").unwrap()
    );
    assert_ne!(
        repo.refname_to_id("refs/remotes/origin/trunk").unwrap(),
        first
    );
}

/// A push sends the branch checked out to the remote: the first to the branch of its name
/// at `origin`, which it follows from then on; later ones to the branch it follows. What is
/// not committed is no part of it. Where the remote has all there is, that is said.
#[test]
fn a_branch_is_pushed_to_the_branch_it_follows() {
    use notes_core::command::Command;
    use notes_core::git::{Doing, Outcome};
    let mut app = App::new("push");
    let dir = app.vault("V");
    let repo = app.init("V");
    known(&repo);
    let first = commit(&repo);
    app.read(&dir);
    // no remote, no commit, no branch: nothing is pushed
    let said = app.not_done(Command::GitPush, Doing::Push);
    assert!(
        said.contains("No remote is set") && said.contains("Git: Set remote…"),
        "{said}"
    );
    let bare = remote(&app, &repo, "Remote.git");
    repo.set_head_detached(first).unwrap();
    let said = app.not_done(Command::GitPush, Doing::Push);
    assert!(said.contains("detached HEAD"), "{said}");
    repo.set_head("refs/heads/unborn").unwrap();
    let said = app.not_done(Command::GitPush, Doing::Push);
    assert!(
        said.contains("no commit yet") && bare.references().unwrap().count() == 0,
        "{said}"
    );
    repo.set_head("refs/heads/trunk").unwrap();

    // the first push: with a change that is not committed, which stays here
    write(&dir, "Note.md", "# Note\n\nnot committed\n");
    assert_eq!(app.reread().repo().unwrap().upstream, None);
    assert_eq!(
        app.remotely(Command::GitPush, Doing::Push),
        Outcome::Pushed {
            to: "origin/trunk".into(),
            upstream_set: true
        }
    );
    assert_eq!(bare.refname_to_id("refs/heads/trunk").unwrap(), first);
    assert_eq!(
        committed_files(&bare, &first.to_string(), ""),
        [("Note.md".to_string(), b"# Note\n".to_vec())]
    );
    let state = app.state().clone();
    assert_eq!(
        apart(&state.repo().unwrap().upstream),
        Some(("origin/trunk", 0, 0))
    );
    assert_eq!(changes(&state), [("Note.md".to_string(), Kind::Modified)]);
    let own = std::fs::read_to_string(dir.join(".git/config")).unwrap();
    assert!(
        own.contains("[branch \"trunk\"]") && own.contains("merge = refs/heads/trunk"),
        "{own}"
    );

    // nothing new: said so
    assert_eq!(
        app.remotely(Command::GitPush, Doing::Push),
        Outcome::NothingToPush
    );
    // a commit more
    let second = commit(&repo);
    assert_eq!(
        app.reread()
            .repo()
            .unwrap()
            .upstream
            .as_ref()
            .map(|up| up.ahead),
        Some(1)
    );
    assert_eq!(
        app.remotely(Command::GitPush, Doing::Push),
        Outcome::Pushed {
            to: "origin/trunk".into(),
            upstream_set: false
        }
    );
    assert_eq!(bare.refname_to_id("refs/heads/trunk").unwrap(), second);
    assert_eq!(
        app.state()
            .repo()
            .unwrap()
            .upstream
            .as_ref()
            .map(|up| (up.ahead, up.behind)),
        Some((0, 0))
    );

    // the remote has the branch no more (the repository still knows it there): the push
    // makes it again, and is told as that — by what the remote says it has
    bare.find_reference("refs/heads/trunk")
        .unwrap()
        .delete()
        .unwrap();
    assert_eq!(
        repo.refname_to_id("refs/remotes/origin/trunk").unwrap(),
        second
    );
    assert_eq!(
        app.remotely(Command::GitPush, Doing::Push),
        Outcome::Pushed {
            to: "origin/trunk".into(),
            upstream_set: false
        }
    );
    assert_eq!(bare.refname_to_id("refs/heads/trunk").unwrap(), second);

    // a branch that follows one of a remote that is not called `origin`: that one is
    // spoken to, and the panels know of it
    let team = app.root.join("Team.git");
    Repository::init_bare(&team).unwrap();
    repo.remote_rename("origin", "team").unwrap();
    repo.remote_set_url("team", &crate::test_hooks::local_address(&team))
        .unwrap();
    write(&dir, "Third.md", "# Third\n");
    let third = commit(&repo);
    let state = app.reread();
    assert!(
        state.repo().unwrap().remote == Some(crate::test_hooks::local_address(&team))
            && state.repo().unwrap().to_push(),
        "{state:?}"
    );
    assert_eq!(
        app.remotely(Command::GitPush, Doing::Push),
        Outcome::Pushed {
            to: "team/trunk".into(),
            upstream_set: false
        }
    );
    assert_eq!(
        Repository::open_bare(&team)
            .unwrap()
            .refname_to_id("refs/heads/trunk")
            .unwrap(),
        third
    );
    assert_eq!(
        app.remotely(Command::GitFetch, Doing::Fetch),
        Outcome::Fetched
    );
    assert_eq!(
        apart(&app.state().repo().unwrap().upstream),
        Some(("team/trunk", 0, 0))
    );

    // an address that cannot be read is not used, for what it is used for: the one a push
    // goes to, where there is one, and else the one that is fetched from
    let config = std::fs::read(dir.join(".git/config")).unwrap();
    let unread = |key: &str| {
        let mut bytes = config.clone();
        bytes.extend(format!("[remote \"team\"]\n\t{key} = /nowhere/").into_bytes());
        bytes.extend(b"\xff\xfe.git\n");
        std::fs::write(dir.join(".git/config"), bytes).unwrap();
    };
    unread("pushurl");
    write(&dir, "More.md", "# More\n");
    commit(&repo);
    app.reread();
    let said = app.not_done(Command::GitPush, Doing::Push);
    assert!(said.contains("cannot be read"), "{said}");
    assert_eq!(
        app.remotely(Command::GitFetch, Doing::Fetch),
        Outcome::Fetched,
        "fetched from the other address"
    );
    unread("url");
    for (command, doing) in [
        (Command::GitFetch, Doing::Fetch),
        (Command::GitPush, Doing::Push),
    ] {
        let said = app.not_done(command, doing);
        assert!(said.contains("cannot be read"), "{said}");
    }
    assert_eq!(
        Repository::open_bare(&team)
            .unwrap()
            .refname_to_id("refs/heads/trunk")
            .unwrap(),
        third
    );
}

/// A push that the remote does not take — it has commits the branch has not — is told as
/// that, not as done: nothing is sent, and nothing changes here. After a pull, it is taken.
#[test]
fn a_push_the_remote_does_not_take_is_not_told_as_done() {
    use notes_core::command::Command;
    use notes_core::git::{Doing, Outcome};
    let mut app = App::new("push-rejected");
    let dir = app.vault("V");
    let repo = app.init("V");
    known(&repo);
    commit(&repo);
    let bare = remote(&app, &repo, "Remote.git");
    app.read(&dir);
    assert!(matches!(
        app.remotely(Command::GitPush, Doing::Push),
        Outcome::Pushed { .. }
    ));
    let their = pushed_by_another(&bare, &[("Theirs.md", Some("# Theirs\n"))]);
    write(&dir, "Ours.md", "# Ours\n");
    let ours = commit(&repo);
    app.reread();

    // (the repository does not know of the remote's commit yet; then it does)
    for known in [false, true] {
        let before = (
            standing(&repo),
            on_disk(&dir, &[".git"]),
            repo.refname_to_id("refs/remotes/origin/trunk").unwrap(),
        );
        assert_eq!(
            app.remotely(Command::GitPush, Doing::Push),
            Outcome::PushRejected,
            "known: {known}"
        );
        assert_eq!(bare.refname_to_id("refs/heads/trunk").unwrap(), their);
        assert_eq!(
            (
                standing(&repo),
                on_disk(&dir, &[".git"]),
                repo.refname_to_id("refs/remotes/origin/trunk").unwrap()
            ),
            before
        );
        assert!(
            app.outcome()
                .told()
                .is_some_and(|told| told.contains("Pull them first"))
        );
        if !known {
            assert_eq!(
                app.remotely(Command::GitFetch, Doing::Fetch),
                Outcome::Fetched
            );
            assert_eq!(
                app.state()
                    .repo()
                    .unwrap()
                    .upstream
                    .as_ref()
                    .map(|up| (up.ahead, up.behind)),
                Some((1, 1))
            );
        }
    }
    // pulled, and pushed
    let Outcome::Merged { id, .. } = app.remotely(Command::GitPull, Doing::Pull) else {
        panic!("{:?}", app.outcome())
    };
    let merged = git2::Oid::from_str(&id).unwrap();
    assert_eq!(
        repo.find_commit(merged)
            .unwrap()
            .parent_ids()
            .collect::<Vec<_>>(),
        [ours, their]
    );
    assert!(matches!(
        app.remotely(Command::GitPush, Doing::Push),
        Outcome::Pushed {
            upstream_set: false,
            ..
        }
    ));
    assert_eq!(bare.refname_to_id("refs/heads/trunk").unwrap(), merged);
}

/// A fetch brings what the remote has, and tells how far the branch is from it by then;
/// the branches the remote has no more are forgotten where git is set up so. No branch of
/// the repository's own and no file changes by it. A history that is shown is told as of
/// another commit once a pull moved the branch.
#[test]
fn a_fetch_tells_how_far_the_remote_is() {
    use notes_core::command::Command;
    use notes_core::git::{Doing, Outcome};
    let mut app = App::new("fetch");
    let dir = app.vault("V");
    let repo = app.init("V");
    known(&repo);
    let first = commit(&repo);
    let bare = remote(&app, &repo, "Remote.git");
    app.read(&dir);
    assert!(matches!(
        app.remotely(Command::GitPush, Doing::Push),
        Outcome::Pushed { .. }
    ));
    let their = pushed_by_another(&bare, &[("Note.md", Some("# Note\n\ntheirs\n"))]);
    bare.branch("side", &bare.find_commit(first).unwrap(), false)
        .unwrap();
    let before = on_disk(&dir, &[".git"]);

    assert_eq!(
        app.remotely(Command::GitFetch, Doing::Fetch),
        Outcome::Fetched
    );
    assert_eq!(
        (
            repo.refname_to_id("refs/remotes/origin/trunk").unwrap(),
            repo.refname_to_id("refs/remotes/origin/side").unwrap()
        ),
        (their, first)
    );
    assert_eq!(
        apart(&app.state().repo().unwrap().upstream),
        Some(("origin/trunk", 0, 1))
    );
    assert!(repo.head().unwrap().target() == Some(first) && on_disk(&dir, &[".git"]) == before);

    // a branch the remote has no more stays known, until git is told to forget such
    bare.find_reference("refs/heads/side")
        .unwrap()
        .delete()
        .unwrap();
    assert_eq!(
        app.remotely(Command::GitFetch, Doing::Fetch),
        Outcome::Fetched
    );
    assert!(repo.refname_to_id("refs/remotes/origin/side").is_ok());
    repo.config()
        .unwrap()
        .open_level(git2::ConfigLevel::Local)
        .unwrap()
        .set_bool("fetch.prune", true)
        .unwrap();
    assert_eq!(
        app.remotely(Command::GitFetch, Doing::Fetch),
        Outcome::Fetched
    );
    assert!(
        repo.refname_to_id("refs/remotes/origin/side").is_err()
            && repo.refname_to_id("refs/remotes/origin/trunk").is_ok()
    );

    // the history that is shown is of another commit once the branch is pulled on
    assert_eq!(app.history("Note.md"), ["a commit"]);
    assert!(matches!(
        app.remotely(Command::GitPull, Doing::Pull),
        Outcome::FastForwarded { .. }
    ));
    assert!(app.log().stale && repo.head().unwrap().target() == Some(their));
}

/// A pull fetches and merges what the branch follows: nothing where it has all, by moving
/// the branch on, by a merge that is committed, or up to the conflicts. A vault with a
/// change is refused before anything is fetched. A branch that follows none follows its
/// namesake at `origin` from the pull on, where that has one.
#[test]
fn a_pull_fetches_and_merges() {
    use notes_core::command::Command;
    use notes_core::git::{Doing, Outcome};
    let mut app = App::new("pull");
    let dir = app.vault("V");
    let repo = app.init("V");
    known(&repo);
    let first = commit(&repo);
    let bare = remote(&app, &repo, "Remote.git");
    app.read(&dir);
    // (the remote has nothing of the branch, which follows none)
    let said = app.not_done(Command::GitPull, Doing::Pull);
    assert!(said.contains("follows no branch"), "{said}");
    // the remote has the branch, which is not set up to follow it: it is from now on
    repo.find_remote("origin")
        .unwrap()
        .push(&["refs/heads/trunk:refs/heads/trunk"], None)
        .unwrap();
    repo.find_reference("refs/remotes/origin/trunk")
        .unwrap()
        .delete()
        .unwrap();
    assert_eq!(
        app.remotely(Command::GitPull, Doing::Pull),
        Outcome::UpToDate
    );
    assert_eq!(
        apart(&app.state().repo().unwrap().upstream),
        Some(("origin/trunk", 0, 0))
    );

    // a change in the vault: refused before anything is fetched
    let their = pushed_by_another(&bare, &[("Note.md", Some("# Note\n\ntheirs\n"))]);
    assert_eq!(
        app.run(Command::SetText {
            rel: "Note.md".into(),
            text: "# Note\n\ntyped\n".into()
        }),
        [""; 0]
    );
    let said = app.not_done(Command::GitPull, Doing::Pull);
    assert!(said.contains("Commit your changes first"), "{said}");
    assert_eq!(
        repo.refname_to_id("refs/remotes/origin/trunk").unwrap(),
        first,
        "nothing was fetched"
    );
    assert_eq!(
        std::fs::read_to_string(dir.join("Note.md")).unwrap(),
        "# Note\n\ntyped\n",
        "saved first"
    );
    write(&dir, "Note.md", "# Note\n");
    app.core.rescan(&mut ());
    app.reread();

    // moved on
    let Outcome::FastForwarded { .. } = app.remotely(Command::GitPull, Doing::Pull) else {
        panic!("{:?}", app.outcome())
    };
    assert!(
        repo.head().unwrap().target() == Some(their)
            && std::fs::read_to_string(dir.join("Note.md")).unwrap() == "# Note\n\ntheirs\n"
    );
    assert_eq!(
        app.core
            .vault
            .note(Path::new("Note.md"))
            .map(|note| note.text.as_str()),
        Some("# Note\n\ntheirs\n"),
        "read again"
    );
    // two sides: merged; then two sides of one line: up to the conflict
    let their = pushed_by_another(&bare, &[("Theirs.md", Some("# Theirs\n"))]);
    write(&dir, "Ours.md", "# Ours\n");
    let ours = commit(&repo);
    app.reread();
    let Outcome::Merged { id, .. } = app.remotely(Command::GitPull, Doing::Pull) else {
        panic!("{:?}", app.outcome())
    };
    assert_eq!(
        repo.find_commit(git2::Oid::from_str(&id).unwrap())
            .unwrap()
            .parent_ids()
            .collect::<Vec<_>>(),
        [ours, their]
    );
    pushed_by_another(&bare, &[("Note.md", Some("# Note\n\ntheirs, again\n"))]);
    write(&dir, "Note.md", "# Note\n\nours\n");
    commit(&repo);
    app.reread();
    assert_eq!(
        app.remotely(Command::GitPull, Doing::Pull),
        Outcome::Conflicts { files: 1 }
    );
    assert!(
        app.state().repo().unwrap().merging
            && std::fs::read_to_string(dir.join("Note.md"))
                .unwrap()
                .contains(">>>>>>> origin/trunk")
    );
}

/// A vault whose folder nothing watches, as its frontend chose (`Core::watch`): no report
/// of the system comes. The files a pull wrote are read into the vault all the same
/// (`Effect::Rescanned`), and what the vault saves itself is followed by a reading of the
/// repository as a report would be (`Vault::stirred`), with nothing else asking for one.
#[test]
fn an_unwatched_vault_follows_a_pull_and_its_own_saves() {
    use notes_core::command::Command;
    use notes_core::git::{Doing, Outcome};
    let mut app = App::new("unwatched");
    app.core.watch = false;
    let dir = app.vault("V");
    let repo = app.init("V");
    known(&repo);
    commit(&repo);
    let bare = remote(&app, &repo, "Remote.git");
    assert_eq!(changes(&app.read(&dir)), []);
    assert!(!app.core.vault.is_watched() && app.core.vault.watch_error().is_none());
    assert!(matches!(
        app.remotely(Command::GitPush, Doing::Push),
        Outcome::Pushed { .. }
    ));

    // a pull that wrote files: the vault is read again
    pushed_by_another(
        &bare,
        &[
            ("Note.md", Some("# Note\n\ntheirs\n")),
            ("Brought.md", Some("# Brought\n")),
        ],
    );
    assert_eq!(app.run(Command::GitPull), [""; 0]);
    let (before, mut fx) = (app.git().readings, vec![]);
    while app.core.git_doing().is_some() || app.git().readings == before {
        fx.extend(app.woken_frame(Instant::now(), &mut ()));
    }
    assert!(
        matches!(app.outcome(), Outcome::FastForwarded { .. }),
        "{:?}",
        app.outcome()
    );
    assert!(fx.contains(&Effect::Rescanned), "{fx:?}");
    assert_eq!(
        app.core
            .vault
            .note(Path::new("Note.md"))
            .map(|note| note.text.as_str()),
        Some("# Note\n\ntheirs\n")
    );
    assert!(app.core.vault.note(Path::new("Brought.md")).is_some());
    assert_eq!(changes(app.state()), []);

    // a save: the repository is read again once it has settled, and tells the file as changed
    assert_eq!(
        app.run(Command::SetText {
            rel: "Note.md".into(),
            text: "# Note\n\ntyped\n".into()
        }),
        [""; 0]
    );
    let start = Instant::now();
    app.frame_at(start);
    assert_eq!(app.git().due, None, "nothing is on disk yet");
    app.core.flush(&mut ());
    assert_eq!(
        std::fs::read_to_string(dir.join("Note.md")).unwrap(),
        "# Note\n\ntyped\n"
    );
    app.frame_at(start);
    assert_eq!(
        (app.git().due, changes(app.state())),
        (Some(start + SETTLE), vec![]),
        "not read before it has settled"
    );
    app.frame_at(start + SETTLE);
    assert_eq!(
        changes(&app.settle()),
        [("Note.md".to_string(), Kind::Modified)]
    );
}

/// The same where the repository is a folder above the vault's: its own folder is watched
/// by nothing either (the frontend chose so for all of them), and a save in the vault is
/// followed by a reading all the same.
#[test]
fn an_unwatched_vault_below_a_repository_follows_its_own_saves() {
    use notes_core::command::Command;
    let mut app = App::new("unwatched-below");
    app.core.watch = false;
    let dir = app.vault("Work/Notes/V");
    let repo = app.init("Work");
    commit(&repo);
    assert_eq!(changes(&app.read(&dir)), []);
    assert!(
        app.git().outside.is_empty() && !app.core.vault.is_watched(),
        "nothing is watched"
    );

    assert_eq!(
        app.run(Command::SetText {
            rel: "Note.md".into(),
            text: "# Note\n\ntyped\n".into()
        }),
        [""; 0]
    );
    app.core.flush(&mut ());
    let start = Instant::now();
    app.frame_at(start);
    assert_eq!(
        (app.git().due, changes(app.state())),
        (Some(start + SETTLE), vec![]),
        "not read before it has settled"
    );
    app.frame_at(start + SETTLE);
    assert_eq!(
        changes(&app.settle()),
        [("Note.md".to_string(), Kind::Modified)]
    );
    assert!(app.git().outside.is_empty());
}

/// While something is fetched, the repository is read all the same (on another thread),
/// and nothing else is asked of the remote beside it. Given up, a fetch leaves the
/// repository as it was, a pull merges nothing, and a push sends nothing.
#[test]
fn a_transfer_holds_nothing_up_and_is_given_up() {
    use notes_core::command::Command;
    use notes_core::git::{Doing, Outcome};
    let mut app = App::new("transfer");
    let dir = app.vault("V");
    let repo = app.init("V");
    known(&repo);
    let first = commit(&repo);
    let bare = remote(&app, &repo, "Remote.git");
    app.read(&dir);
    assert!(matches!(
        app.remotely(Command::GitPush, Doing::Push),
        Outcome::Pushed { .. }
    ));
    let their = pushed_by_another(&bare, &[("Note.md", Some("# Note\n\ntheirs\n"))]);

    // a fetch that takes its time
    let (reached, go) = held_at(&dir, "fetch");
    assert_eq!(app.run(Command::GitFetch), [""; 0]);
    reached.recv().unwrap();
    assert!(app.core.git_doing() == Some(Doing::Fetch) && app.core.git_progress().is_some());
    // the repository is read meanwhile
    write(&dir, "New.md", "# New\n");
    assert_eq!(
        changes(&app.reread()),
        [("New.md".to_string(), Kind::Added)]
    );
    assert_eq!(app.core.git_doing(), Some(Doing::Fetch));
    // nothing else beside it: said
    // (a sign-in is not forgotten beside it either, and that is said, not dropped)
    for command in [
        Command::GitPush,
        Command::GitPull,
        Command::GitFetch,
        Command::GitSignOut {
            host: Some("example.invalid".into()),
        },
    ] {
        let said = app.run(command);
        assert!(
            said.len() == 1 && said[0].contains("Something else is being done"),
            "{said:?}"
        );
    }
    // given up: git is told at its next question
    assert_eq!(app.run(Command::GitCancel), [""; 0]);
    assert!(
        app.core
            .git_progress()
            .is_some_and(|at| at.cancelling && at.told(Doing::Fetch).starts_with("Cancelling"))
    );
    go.send(()).unwrap();
    assert_eq!(app.ended(), Outcome::Cancelled);
    assert_eq!(
        repo.refname_to_id("refs/remotes/origin/trunk").unwrap(),
        first,
        "nothing of it is known"
    );
    std::fs::remove_file(dir.join("New.md")).unwrap();
    app.reread();

    // a pull that is given up merges nothing
    let (reached, go) = held_at(&dir, "fetch");
    assert_eq!(app.run(Command::GitPull), [""; 0]);
    reached.recv().unwrap();
    app.run(Command::GitCancel);
    go.send(()).unwrap();
    assert_eq!(app.ended(), Outcome::Cancelled);
    assert!(
        repo.head().unwrap().target() == Some(first)
            && std::fs::read_to_string(dir.join("Note.md")).unwrap() == "# Note\n"
            && repo.state() == git2::RepositoryState::Clean
    );
    // (and both are as good as before: fetched and merged now)
    assert!(matches!(
        app.remotely(Command::GitPull, Doing::Pull),
        Outcome::FastForwarded { .. }
    ));
    assert_eq!(repo.head().unwrap().target(), Some(their));

    // a push that is given up sends nothing
    write(&dir, "Ours.md", "# Ours\n");
    let ours = commit(&repo);
    app.reread();
    let (reached, go) = held_at(&dir, "push");
    assert_eq!(app.run(Command::GitPush), [""; 0]);
    reached.recv().unwrap();
    app.run(Command::GitCancel);
    go.send(()).unwrap();
    assert_eq!(app.ended(), Outcome::Cancelled);
    assert_eq!(
        (
            bare.refname_to_id("refs/heads/trunk").unwrap(),
            repo.refname_to_id("refs/remotes/origin/trunk").unwrap()
        ),
        (their, their)
    );
    assert!(matches!(
        app.remotely(Command::GitPush, Doing::Push),
        Outcome::Pushed { .. }
    ));
    assert_eq!(bare.refname_to_id("refs/heads/trunk").unwrap(), ours);
    // nothing to give up: nothing is done
    assert_eq!(app.run(Command::GitCancel), [""; 0]);
    assert!(app.core.git_doing().is_none());
}

/// A remote that is spoken to in a way the app does not speak is not tried, one over SSH
/// that takes no key or has a key nobody knows is told as that (asked nothing: the app
/// keeps no key), one that does not answer is told as that, and one that asks who is there ends what was asked at once, with the host that
/// asked: nobody signs in yet, and nothing is asked twice.
#[test]
fn a_remote_that_cannot_be_spoken_to_is_told() {
    use notes_core::command::Command;
    use notes_core::git::{Doing, Outcome, Problem};
    use std::io::{Read, Write};
    let mut app = App::new("remote-refused");
    let dir = app.vault("V");
    let repo = app.init("V");
    known(&repo);
    commit(&repo);
    app.read(&dir);
    #[cfg(unix)]
    crate::test_hooks::ssh_stand_in();
    // (where the test has no program in the place of `ssh`, none is run at all)
    let stands_in = |said: &'static str| {
        if cfg!(unix) {
            said
        } else {
            "could not be started"
        }
    };
    for (url, why) in [
        (
            "git://example.invalid/notes.git",
            "Only https:// and SSH addresses",
        ),
        (
            "git@denied.invalid:notes.git",
            stands_in(
                "“denied.invalid” took none of your SSH keys (git@denied.invalid: Permission denied (publickey).)",
            ),
        ),
        (
            "ssh://git@unknown.invalid:2222/notes.git",
            stands_in("Connect once in a terminal (“ssh -T -p 2222 git@unknown.invalid”)"),
        ),
    ] {
        let _ = repo.remote_delete("origin");
        repo.remote("origin", url).unwrap();
        for (command, doing) in [
            (Command::GitFetch, Doing::Fetch),
            (Command::GitPush, Doing::Push),
            (Command::GitPull, Doing::Pull),
        ] {
            let said = app.not_done(command, doing);
            assert!(said.contains(why), "{url}: {said}");
        }
    }

    // a server of the test's own on this machine, which asks who is there, every time
    let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = server.local_addr().unwrap().port();
    let asked = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let count = asked.clone();
    std::thread::spawn(move || {
        for mut stream in server.incoming().flatten() {
            let (mut request, mut byte) = (vec![], [0]);
            while !request.ends_with(b"\r\n\r\n") && stream.read(&mut byte).is_ok_and(|n| n == 1) {
                request.push(byte[0]);
            }
            count.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let _ = stream.write_all(b"HTTP/1.1 401 Unauthorized\r\nWWW-Authenticate: Basic realm=\"notes\"\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        }
    });
    crate::repo::PLAIN_HTTP.store(true, std::sync::atomic::Ordering::Relaxed);
    repo.remote_set_url("origin", &format!("http://127.0.0.1:{port}/notes.git"))
        .unwrap();
    for (command, doing) in [
        (Command::GitFetch, Doing::Fetch),
        (Command::GitPush, Doing::Push),
    ] {
        let before = asked.load(std::sync::atomic::Ordering::Relaxed);
        assert_eq!(
            app.remotely(command, doing),
            Outcome::Failed(
                doing,
                Problem::NeedsAuth {
                    host: format!("127.0.0.1:{port}"),
                    rejected: false
                }
            )
        );
        assert_eq!(
            asked.load(std::sync::atomic::Ordering::Relaxed),
            before + 1,
            "asked once, and not again"
        );
    }
    assert!(
        Problem::NeedsAuth {
            host: "127.0.0.1".into(),
            rejected: false
        }
        .text()
        .contains("asks you to sign in")
    );

    // nobody answers there (the server of the test is gone with its port)
    let nobody = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    repo.remote_set_url("origin", &format!("http://127.0.0.1:{nobody}/notes.git"))
        .unwrap();
    let said = app.not_done(Command::GitFetch, Doing::Fetch);
    assert!(said.contains("could not be reached"), "{said}");
}

/// What is typed into a note while a pull fetches is saved before the pull merges — the
/// file would be as the last commit has it, and the merge would write another text under
/// the one typed — and is a change then: nothing is merged, and the pull says to commit.
/// Where it cannot be saved, nothing is merged either. What was fetched stays fetched.
#[test]
fn a_pull_does_not_merge_over_what_is_typed_while_it_fetches() {
    use notes_core::command::Command;
    use notes_core::git::{Doing, Outcome};
    let mut app = App::new("pull-typed");
    let dir = app.vault("V");
    let repo = app.init("V");
    known(&repo);
    let first = commit(&repo);
    let bare = remote(&app, &repo, "Remote.git");
    app.read(&dir);
    assert!(matches!(
        app.remotely(Command::GitPush, Doing::Push),
        Outcome::Pushed { .. }
    ));
    let their = pushed_by_another(&bare, &[("Note.md", Some("# Note\n\ntheirs\n"))]);

    // typed while the remote is fetched, and it cannot be saved
    let (reached, go) = held_at(&dir, "fetch");
    assert_eq!(app.run(Command::GitPull), [""; 0]);
    reached.recv().unwrap();
    assert_eq!(
        app.run(Command::SetText {
            rel: "Note.md".into(),
            text: "# Note\n\ntyped meanwhile\n".into()
        }),
        [""; 0]
    );
    notes_core::test_hooks::DENY_SAVE.set(true);
    go.send(()).unwrap();
    let mut said = vec![];
    while app.core.git_doing().is_some() {
        said.extend(app.said());
    }
    notes_core::test_hooks::DENY_SAVE.set(false);
    assert!(
        said.iter().any(|msg| msg.contains("could be saved"))
            && matches!(app.outcome(), Outcome::Failed(Doing::Pull, _)),
        "{said:?} {:?}",
        app.outcome()
    );
    assert_eq!(
        (
            repo.head().unwrap().target(),
            repo.refname_to_id("refs/remotes/origin/trunk").unwrap()
        ),
        (Some(first), their),
        "fetched, and not merged"
    );
    assert_eq!(
        std::fs::read_to_string(dir.join("Note.md")).unwrap(),
        "# Note\n"
    );
    assert!(
        app.core.vault.dirty().contains_key(Path::new("Note.md")),
        "what was typed is kept"
    );

    // it can be saved: saved, and a change then — the pull says to commit it
    let their = pushed_by_another(&bare, &[("Other.md", Some("# Other\n"))]);
    let (reached, go) = held_at(&dir, "fetch");
    assert_eq!(app.run(Command::GitPull), [""; 0]);
    // (the pull itself saved what was typed before, and stops at it: before it fetches)
    let said = match app.ended() {
        Outcome::Failed(Doing::Pull, problem) => problem.text(),
        other => panic!("{other:?}"),
    };
    assert!(
        said.contains("Commit your changes first")
            && std::fs::read_to_string(dir.join("Note.md")).unwrap()
                == "# Note\n\ntyped meanwhile\n",
        "{said}"
    );
    commit(&repo);
    app.reread();
    assert_eq!(app.run(Command::GitPull), [""; 0]);
    reached.recv().unwrap();
    assert_eq!(
        app.run(Command::SetText {
            rel: "Note.md".into(),
            text: "# Note\n\ntyped again\n".into()
        }),
        [""; 0]
    );
    go.send(()).unwrap();
    let said = match app.ended() {
        Outcome::Failed(Doing::Pull, problem) => problem.text(),
        other => panic!("{other:?}"),
    };
    assert!(said.contains("Commit your changes first"), "{said}");
    assert_eq!(
        std::fs::read_to_string(dir.join("Note.md")).unwrap(),
        "# Note\n\ntyped again\n",
        "saved, and not merged over"
    );
    assert!(
        repo.refname_to_id("refs/remotes/origin/trunk").unwrap() == their
            && repo.state() == git2::RepositoryState::Clean
            && !dir.join("Other.md").exists()
    );
}

/// A pull merges into the branch it was asked for, what that branch followed then: where
/// another program checks out another branch, or has the branch follow another, while the
/// remote is fetched, nothing is merged. A branch that follows none follows its namesake
/// only once the merge was begun: not after a pull that was refused or given up.
#[test]
fn a_pull_is_held_to_what_it_was_asked_for() {
    use notes_core::command::Command;
    use notes_core::git::{Doing, Outcome};
    let mut app = App::new("pull-held");
    let dir = app.vault("V");
    let repo = app.init("V");
    known(&repo);
    let first = commit(&repo);
    let bare = remote(&app, &repo, "Remote.git");
    app.read(&dir);
    let follows = |repo: &Repository| {
        let config = repo.config().unwrap().snapshot().unwrap();
        (
            config.get_string("branch.trunk.remote").ok(),
            config.get_string("branch.trunk.merge").ok(),
        )
    };
    let changed = |app: &mut App| match app.ended() {
        Outcome::Failed(Doing::Pull, problem) => assert!(
            problem.text().contains("changed meanwhile")
                && problem.text().contains("Nothing was merged"),
            "{problem:?}"
        ),
        other => panic!("{other:?}"),
    };

    // the remote's branch has nothing to do with ours: refused, and not followed
    let unrelated = {
        let tree = bare
            .find_tree(bare.treebuilder(None).unwrap().write().unwrap())
            .unwrap();
        bare.commit(
            Some("refs/heads/trunk"),
            &who(),
            &who(),
            "of another history",
            &tree,
            &[],
        )
        .unwrap()
    };
    let said = app.not_done(Command::GitPull, Doing::Pull);
    assert!(
        said.contains("share no history")
            && repo.refname_to_id("refs/remotes/origin/trunk").unwrap() == unrelated,
        "{said}"
    );
    assert_eq!(follows(&repo), (None, None));
    // given up: not followed
    let (reached, go) = held_at(&dir, "fetch");
    assert_eq!(app.run(Command::GitPull), [""; 0]);
    reached.recv().unwrap();
    app.run(Command::GitCancel);
    go.send(()).unwrap();
    assert_eq!(app.ended(), Outcome::Cancelled);
    assert_eq!(follows(&repo), (None, None));

    // the remote has our branch, and a commit more
    repo.find_remote("origin")
        .unwrap()
        .push(&["+refs/heads/trunk:refs/heads/trunk"], None)
        .unwrap();
    assert_eq!(bare.refname_to_id("refs/heads/trunk").unwrap(), first);
    let their = pushed_by_another(&bare, &[("Note.md", Some("# Note\n\ntheirs\n"))]);
    // another branch is checked out while the remote is fetched
    repo.branch("other", &repo.find_commit(first).unwrap(), false)
        .unwrap();
    let (reached, go) = held_at(&dir, "fetch");
    assert_eq!(app.run(Command::GitPull), [""; 0]);
    reached.recv().unwrap();
    repo.set_head("refs/heads/other").unwrap();
    go.send(()).unwrap();
    changed(&mut app);
    assert!(
        repo.refname_to_id("refs/heads/other").unwrap() == first
            && repo.refname_to_id("refs/heads/trunk").unwrap() == first
            && follows(&repo) == (None, None)
    );
    assert_eq!(
        repo.refname_to_id("refs/remotes/origin/trunk").unwrap(),
        their
    );
    repo.set_head("refs/heads/trunk").unwrap();
    app.reread();

    // pulled: merged, and followed from now on
    assert!(matches!(
        app.remotely(Command::GitPull, Doing::Pull),
        Outcome::FastForwarded { .. }
    ));
    assert_eq!(
        follows(&repo),
        (
            Some("origin".to_string()),
            Some("refs/heads/trunk".to_string())
        )
    );
    // another program commits on the branch while the remote is fetched (nothing of the
    // files is changed by it): what was fetched is not merged into a commit nobody asked
    // to pull into
    pushed_by_another(&bare, &[("Later.md", Some("# Later\n"))]);
    let (reached, go) = held_at(&dir, "fetch");
    assert_eq!(app.run(Command::GitPull), [""; 0]);
    reached.recv().unwrap();
    let head = repo.head().unwrap().peel_to_commit().unwrap();
    let beside = repo
        .commit(
            Some("HEAD"),
            &who(),
            &who(),
            "by another program",
            &head.tree().unwrap(),
            &[&head],
        )
        .unwrap();
    go.send(()).unwrap();
    changed(&mut app);
    assert!(
        repo.refname_to_id("refs/heads/trunk").unwrap() == beside
            && repo.state() == git2::RepositoryState::Clean
            && !dir.join("Later.md").exists()
    );
    app.reread();
    // (asked again, of the repository as it is now: merged)
    assert!(
        matches!(
            app.remotely(Command::GitPull, Doing::Pull),
            Outcome::Merged { .. }
        ),
        "{:?}",
        app.outcome()
    );
    assert!(dir.join("Later.md").exists());
    // the branch is told to follow another while the remote is fetched
    let their = pushed_by_another(&bare, &[("More.md", Some("# More\n"))]);
    bare.branch("side", &bare.find_commit(first).unwrap(), false)
        .unwrap();
    let (reached, go) = held_at(&dir, "fetch");
    assert_eq!(app.run(Command::GitPull), [""; 0]);
    reached.recv().unwrap();
    repo.config()
        .unwrap()
        .open_level(git2::ConfigLevel::Local)
        .unwrap()
        .set_str("branch.trunk.merge", "refs/heads/side")
        .unwrap();
    go.send(()).unwrap();
    changed(&mut app);
    assert!(
        repo.refname_to_id("refs/remotes/origin/trunk").unwrap() == their
            && !dir.join("More.md").exists()
    );
}

/// What signs in at a remote, where its address has that, is told to nobody: not with how
/// the repository stands, not in what went wrong. And a transfer of an app that lets its
/// git go is given up.
#[test]
fn what_signs_in_at_a_remote_is_told_to_nobody() {
    use notes_core::command::Command;
    use notes_core::git::{Doing, Outcome, Problem};
    const TOKEN: &str = "s3ntinel-t0ken";
    let mut app = App::new("remote-token");
    let dir = app.vault("V");
    let repo = app.init("V");
    known(&repo);
    commit(&repo);
    // (an address at which nobody answers: the port of a listener that is gone)
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    crate::repo::PLAIN_HTTP.store(true, std::sync::atomic::Ordering::Relaxed);
    repo.remote(
        "origin",
        &format!("http://ann:{TOKEN}@127.0.0.1:{port}/notes.git"),
    )
    .unwrap();
    let state = app.read(&dir);
    assert_eq!(
        state.repo().unwrap().remote,
        Some(format!("http://127.0.0.1:{port}/notes.git"))
    );
    assert!(
        !format!(
            "{state:?} {:?}",
            state.summary(&Default::default(), std::time::SystemTime::now())
        )
        .contains(TOKEN)
    );
    for (command, doing) in [
        (Command::GitFetch, Doing::Fetch),
        (Command::GitPush, Doing::Push),
        (Command::GitPull, Doing::Pull),
    ] {
        assert_eq!(app.run(command), [""; 0]);
        let mut said = vec![];
        while app.core.git_doing().is_some() {
            assert!(!format!("{:?}", app.core.git_progress()).contains(TOKEN));
            said.extend(app.said());
        }
        let Outcome::Failed(of, Problem::Other(why)) = app.outcome() else {
            panic!("{:?}", app.outcome())
        };
        assert!(
            of == doing
                && why.contains("could not be reached")
                && !why.contains(TOKEN)
                && !format!("{said:?}").contains(TOKEN),
            "{why} {said:?}"
        );
    }

    // who signs in is all up to the last `@` before the path, whatever it is written with
    for (url, shown) in [
        (
            "https://o'brien:DEMO_TOKEN@example.invalid/vault",
            "https://example.invalid/vault",
        ),
        (
            "https://ann:DEMO@TOKEN@example.invalid:8443/vault",
            "https://example.invalid:8443/vault",
        ),
        (
            "https://ann:DEMO%40TOKEN%2Fx@example.invalid/vault",
            "https://example.invalid/vault",
        ),
        (
            "https://a b:DEMO_TOKEN@example.invalid/vault",
            "https://example.invalid/vault",
        ),
    ] {
        repo.remote_set_url("origin", url).unwrap();
        let state = app.reread();
        assert_eq!(state.repo().unwrap().remote.as_deref(), Some(shown));
        assert!(
            !format!(
                "{state:?} {:?}",
                state.summary(&Default::default(), std::time::SystemTime::now())
            )
            .contains("DEMO"),
            "{state:?}"
        );
    }

    // a fetch that is held, and the app lets its git go: given up
    let _ = repo.remote_delete("origin");
    remote(&app, &repo, "Remote.git");
    app.reread();
    let (reached, go) = held_at(&dir, "fetch");
    assert_eq!(app.run(Command::GitFetch), [""; 0]);
    reached.recv().unwrap();
    let given_up = app.git().cancel.clone();
    assert!(!given_up.load(std::sync::atomic::Ordering::Relaxed));
    install(&mut app.core);
    assert!(given_up.load(std::sync::atomic::Ordering::Relaxed));
    go.send(()).unwrap();
}

/// A repository that is set up to fetch into its own branches (as a mirror is) is not
/// fetched from here: that would put the branch that is checked out back to what the
/// remote has, under the files, and take a commit that was never pushed with it. Nor is
/// anything asked of a remote for a branch that follows one of this repository.
#[test]
fn nothing_is_fetched_into_the_branches_of_the_repository() {
    use notes_core::command::Command;
    use notes_core::git::{Doing, Outcome};
    let mut app = App::new("fetch-mirror");
    let dir = app.vault("V");
    let repo = app.init("V");
    known(&repo);
    let first = commit(&repo);
    let bare = remote(&app, &repo, "Remote.git");
    app.read(&dir);
    assert!(matches!(
        app.remotely(Command::GitPush, Doing::Push),
        Outcome::Pushed { .. }
    ));
    write(&dir, "Ours.md", "# Ours, not pushed\n");
    let ours = commit(&repo);
    app.reread();
    let mut config = repo
        .config()
        .unwrap()
        .open_level(git2::ConfigLevel::Local)
        .unwrap();
    let own = |repo: &Repository| std::fs::read_to_string(repo.path().join("config")).unwrap();

    repo.branch("private", &repo.find_commit(first).unwrap(), false)
        .unwrap();
    for spec in [
        "+refs/heads/*:refs/heads/*",
        "+refs/heads/trunk:refs/heads/private",
        "+refs/heads/trunk:refs/remotes/other/trunk",
        "refs/heads/trunk:HEAD",
    ] {
        config.set_str("remote.origin.fetch", spec).unwrap();
        let before = (
            standing(&repo),
            on_disk(&dir, &[".git"]),
            repo.refname_to_id("refs/heads/private").unwrap(),
        );
        // (a push as well: git writes down what the remote took by the same rules)
        for (command, doing) in [
            (Command::GitFetch, Doing::Fetch),
            (Command::GitPull, Doing::Pull),
            (Command::GitPush, Doing::Push),
        ] {
            let said = app.not_done(command, doing);
            assert!(
                said.contains("set up to fetch into the repository's own branches")
                    && said.contains(spec)
                    && said.contains("your git tool"),
                "{said}"
            );
        }
        assert_eq!(
            (
                standing(&repo),
                on_disk(&dir, &[".git"]),
                repo.refname_to_id("refs/heads/private").unwrap()
            ),
            before,
            "{spec}"
        );
        assert_eq!(
            (
                repo.refname_to_id("refs/heads/trunk").unwrap(),
                bare.refname_to_id("refs/heads/trunk").unwrap()
            ),
            (ours, first)
        );
    }
    config
        .set_str("remote.origin.fetch", "+refs/heads/*:refs/remotes/origin/*")
        .unwrap();
    assert_eq!(
        app.remotely(Command::GitFetch, Doing::Fetch),
        Outcome::Fetched
    );

    // a rule that names no destination, or leaves branches out, is not fetched or pushed by
    // (git's library fetches what the one leaves out, and cannot note a push by the other)
    for spec in ["refs/heads/trunk", "^refs/heads/hidden", "^refs/heads/hid*"] {
        repo.remote_add_fetch("origin", spec).unwrap();
        let before = (standing(&repo), on_disk(&dir, &[".git"]));
        for (command, doing) in [
            (Command::GitFetch, Doing::Fetch),
            (Command::GitPull, Doing::Pull),
            (Command::GitPush, Doing::Push),
        ] {
            let said = app.not_done(command, doing);
            assert!(
                said.contains("a rule for fetching that the app does not follow")
                    && said.contains(spec)
                    && said.contains("your git tool"),
                "{said}"
            );
        }
        assert_eq!(
            (standing(&repo), on_disk(&dir, &[".git"])),
            before,
            "{spec}"
        );
        config.remove_multivar("remote.origin.fetch", ".*").unwrap();
        config
            .set_str("remote.origin.fetch", "+refs/heads/*:refs/remotes/origin/*")
            .unwrap();
    }
    assert_eq!(
        bare.refname_to_id("refs/heads/trunk").unwrap(),
        first,
        "nothing was pushed"
    );
    // And a name the remote has that is no text is nobody's reason to fail. (Not on
    // Windows: fetched, the name becomes a file, and Windows makes no file whose name is
    // no Unicode — there such a remote cannot be fetched from by any git.)
    #[cfg(not(windows))]
    {
        let packed = [
            format!("{first} refs/odd/b").into_bytes(),
            b"\xff\xfe\n".to_vec(),
        ]
        .concat();
        std::fs::write(bare.path().join("packed-refs"), packed).unwrap();
    }
    assert_eq!(
        app.remotely(Command::GitFetch, Doing::Fetch),
        Outcome::Fetched
    );
    assert_eq!(
        app.remotely(Command::GitPull, Doing::Pull),
        Outcome::UpToDate
    );
    assert_eq!(
        app.remotely(Command::GitPush, Doing::Push),
        Outcome::Pushed {
            to: "origin/trunk".into(),
            upstream_set: false
        }
    );
    assert_eq!(bare.refname_to_id("refs/heads/trunk").unwrap(), ours);

    // a branch that follows one of this repository: no remote is spoken to for it, and
    // what it follows stays what it is
    repo.branch("other", &repo.find_commit(first).unwrap(), false)
        .unwrap();
    config.set_str("branch.trunk.remote", ".").unwrap();
    config
        .set_str("branch.trunk.merge", "refs/heads/other")
        .unwrap();
    app.reread();
    let before = (own(&repo), standing(&repo));
    for (command, doing) in [
        (Command::GitFetch, Doing::Fetch),
        (Command::GitPull, Doing::Pull),
        (Command::GitPush, Doing::Push),
    ] {
        let said = app.not_done(command, doing);
        assert!(
            said.contains("follows a branch of this repository"),
            "{said}"
        );
    }
    assert_eq!((own(&repo), standing(&repo)), before);
    assert_eq!(
        bare.refname_to_id("refs/heads/trunk").unwrap(),
        ours,
        "nothing was pushed"
    );
}

/// A pull merges what the remote has now: a branch the remote has no more is not merged
/// from what the repository remembers of it, and is not what a branch comes to follow.
#[test]
fn a_branch_the_remote_has_no_more_is_not_pulled() {
    use notes_core::command::Command;
    use notes_core::git::{Doing, Outcome};
    let mut app = App::new("pull-gone");
    let dir = app.vault("V");
    let repo = app.init("V");
    known(&repo);
    let first = commit(&repo);
    let bare = remote(&app, &repo, "Remote.git");
    app.read(&dir);
    assert!(matches!(
        app.remotely(Command::GitPush, Doing::Push),
        Outcome::Pushed { .. }
    ));
    let their = pushed_by_another(&bare, &[("Note.md", Some("# Note\n\ntheirs\n"))]);
    assert_eq!(
        app.remotely(Command::GitFetch, Doing::Fetch),
        Outcome::Fetched
    );
    // the remote's branch is gone; the repository still knows it, a commit ahead of ours
    bare.find_reference("refs/heads/trunk")
        .unwrap()
        .delete()
        .unwrap();
    bare.reference("refs/heads/else", first, true, "another branch")
        .unwrap();
    let before = (standing(&repo), on_disk(&dir, &[".git"]));
    let said = app.not_done(Command::GitPull, Doing::Pull);
    assert!(said.contains("has no branch “trunk” any more"), "{said}");
    assert_eq!((standing(&repo), on_disk(&dir, &[".git"])), before);
    assert_eq!(
        (
            repo.head().unwrap().target(),
            repo.refname_to_id("refs/remotes/origin/trunk").unwrap()
        ),
        (Some(first), their)
    );

    // nor does a branch that follows none come to follow what is remembered of it
    // (with a look of its own at the settings: the one above has them as they were read first)
    let mut config = Repository::open(&dir)
        .unwrap()
        .config()
        .unwrap()
        .open_level(git2::ConfigLevel::Local)
        .unwrap();
    config.remove("branch.trunk.remote").unwrap();
    config.remove("branch.trunk.merge").unwrap();
    app.reread();
    let said = app.not_done(Command::GitPull, Doing::Pull);
    assert!(said.contains("follows no branch"), "{said}");
    let own = std::fs::read_to_string(dir.join(".git/config")).unwrap();
    assert!(
        repo.head().unwrap().target() == Some(first)
            && !own.contains("merge =")
            && !own.contains("remote = origin"),
        "{own}"
    );
}

/// A pull whose merge waits for who makes its commit is the same pull when it goes on: it
/// merges into the branch it was asked for, or nothing where another one is checked out
/// by then; and a branch that followed none follows what was pulled once it is merged.
#[test]
fn a_pull_that_waits_for_who_merges_goes_on_as_it_was_asked() {
    use notes_core::command::Command;
    use notes_core::git::{Doing, Outcome};
    let mut app = App::new("pull-who");
    let dir = app.vault("V");
    let repo = app.init("V");
    let first = commit(&repo);
    let bare = remote(&app, &repo, "Remote.git");
    // (the remote has the branch, which is not set up to follow it)
    repo.find_remote("origin")
        .unwrap()
        .push(&["refs/heads/trunk:refs/heads/trunk"], None)
        .unwrap();
    let their = pushed_by_another(&bare, &[("Theirs.md", Some("# Theirs\n"))]);
    write(&dir, "Ours.md", "# Ours\n");
    let ours = commit(&repo);
    app.read(&dir);
    let follows = |repo: &Repository| {
        repo.config()
            .unwrap()
            .snapshot()
            .unwrap()
            .get_string("branch.trunk.merge")
            .ok()
    };
    let who = |app: &mut App, name: &str| {
        assert_eq!(
            app.run(Command::GitIdentity {
                name: name.into(),
                email: "ann@example.invalid".into()
            }),
            [""; 0]
        );
        app.ended()
    };

    // two sides: the merge needs a commit, and git does not know who makes it
    assert!(matches!(
        app.remotely(Command::GitPull, Doing::Pull),
        Outcome::NeedsIdentity { .. }
    ));
    assert!(follows(&repo).is_none() && repo.head().unwrap().target() == Some(ours));
    // said: merged, as the pull that was asked for — and followed from now on
    let Outcome::Merged { id, .. } = who(&mut app, "Ann") else {
        panic!("{:?}", app.outcome())
    };
    let merged = git2::Oid::from_str(&id).unwrap();
    assert_eq!(
        repo.find_commit(merged)
            .unwrap()
            .parent_ids()
            .collect::<Vec<_>>(),
        [ours, their]
    );
    assert_eq!(follows(&repo).as_deref(), Some("refs/heads/trunk"));

    // again, and another branch is checked out while the question is open: not merged
    repo.config()
        .unwrap()
        .open_level(git2::ConfigLevel::Local)
        .unwrap()
        .set_str("user.name", "")
        .unwrap();
    let their = pushed_by_another(&bare, &[("More.md", Some("# More\n"))]);
    write(&dir, "Ours.md", "# Ours, again\n");
    let ours = commit(&repo);
    app.reread();
    assert!(matches!(
        app.remotely(Command::GitPull, Doing::Pull),
        Outcome::NeedsIdentity { .. }
    ));
    repo.branch("other", &repo.find_commit(first).unwrap(), false)
        .unwrap();
    repo.branch("other", &repo.find_commit(first).unwrap(), true)
        .unwrap()
        .set_upstream(Some("origin/trunk"))
        .unwrap();
    repo.set_head("refs/heads/other").unwrap();
    let Outcome::Failed(Doing::Pull, problem) = who(&mut app, "Ann") else {
        panic!("{:?}", app.outcome())
    };
    // (held to where the repository stood when the pull was asked for: another branch is
    // checked out, and nothing is done)
    assert!(
        problem
            .text()
            .contains("not as it was when this was asked for")
            && problem.text().contains("nothing was done"),
        "{problem:?}"
    );
    assert_eq!(
        (
            repo.refname_to_id("refs/heads/other").unwrap(),
            repo.refname_to_id("refs/heads/trunk").unwrap(),
            repo.refname_to_id("refs/remotes/origin/trunk").unwrap()
        ),
        (first, ours, their)
    );
    assert!(repo.state() == git2::RepositoryState::Clean && !dir.join("More.md").exists());
}

/// How a branch and its remote are set up says where the app pulls from and pushes to, and
/// what it leaves to a git tool: it merges what the branch follows, and never a namesake
/// in its place; it pushes one branch to the remote it pulls from, as git would unasked.
#[test]
fn what_is_set_up_for_a_branch_is_followed_or_left_alone() {
    use notes_core::command::Command;
    use notes_core::git::{Doing, Outcome};
    let mut app = App::new("remote-setup");
    let dir = app.vault("V");
    let repo = app.init("V");
    known(&repo);
    let first = commit(&repo);
    let bare = remote(&app, &repo, "Remote.git");
    app.read(&dir);
    assert!(matches!(
        app.remotely(Command::GitPush, Doing::Push),
        Outcome::Pushed { .. }
    ));
    let their = pushed_by_another(&bare, &[("Note.md", Some("# Note\n\ntheirs\n"))]);
    bare.reference("refs/heads/release", first, true, "another branch")
        .unwrap();
    // (each time with a look of its own at the settings, as another program has)
    let set = |key: &str, value: Option<&str>| {
        let mut config = Repository::open(&dir)
            .unwrap()
            .config()
            .unwrap()
            .open_level(git2::ConfigLevel::Local)
            .unwrap();
        match value {
            Some(value) => config.set_str(key, value).unwrap(),
            None => drop(config.remove(key)),
        }
    };
    let own = || std::fs::read_to_string(dir.join(".git/config")).unwrap();
    let refused = |app: &mut App, command: Command, doing: Doing, why: &str| {
        let before = (
            own(),
            standing(&repo),
            bare.refname_to_id("refs/heads/trunk").unwrap(),
            bare.refname_to_id("refs/heads/release").unwrap(),
        );
        let said = app.not_done(command, doing);
        assert!(said.contains(why), "{why}: {said}");
        assert_eq!(
            (
                own(),
                standing(&repo),
                bare.refname_to_id("refs/heads/trunk").unwrap(),
                bare.refname_to_id("refs/heads/release").unwrap()
            ),
            before,
            "{why}"
        );
    };

    // the branch follows one the repository does not fetch: not pulled, and its namesake
    // is not taken in its place
    set("branch.trunk.merge", Some("refs/heads/release"));
    set(
        "remote.origin.fetch",
        Some("+refs/heads/trunk:refs/remotes/origin/trunk"),
    );
    refused(
        &mut app,
        Command::GitPull,
        Doing::Pull,
        "is not set up to fetch",
    );
    assert!(
        repo.head().unwrap().target() == Some(first)
            && own().contains("merge = refs/heads/release")
    );
    // set up by half: not following none
    set("branch.trunk.merge", None);
    for (command, doing) in [
        (Command::GitPull, Doing::Pull),
        (Command::GitPush, Doing::Push),
        (Command::GitFetch, Doing::Fetch),
    ] {
        refused(&mut app, command, doing, "only by half");
    }

    // it follows a branch of another name, which is fetched: pulled from that one; pushed
    // there only where git is told to
    set(
        "remote.origin.fetch",
        Some("+refs/heads/*:refs/remotes/origin/*"),
    );
    set("branch.trunk.merge", Some("refs/heads/release"));
    assert_eq!(
        app.remotely(Command::GitPull, Doing::Pull),
        Outcome::UpToDate
    );
    write(&dir, "Ours.md", "# Ours\n");
    let ours = commit(&repo);
    app.reread();
    refused(
        &mut app,
        Command::GitPush,
        Doing::Push,
        "a branch of another name",
    );
    for how in ["nothing", "matching"] {
        set("push.default", Some(how));
        refused(
            &mut app,
            Command::GitPush,
            Doing::Push,
            &format!("push.default = {how}"),
        );
    }
    // to another remote than it follows; by rules of the remote's own; all there is
    set("push.default", Some("upstream"));
    for (key, value, why) in [
        (
            "branch.trunk.pushRemote",
            "elsewhere",
            "another than the one it follows",
        ),
        (
            "remote.pushDefault",
            "elsewhere",
            "another than the one it follows",
        ),
        (
            "remote.origin.push",
            "refs/heads/*:refs/for/*",
            "rules of its own",
        ),
        ("remote.origin.mirror", "true", "rules of its own"),
    ] {
        set(key, Some(value));
        refused(&mut app, Command::GitPush, Doing::Push, why);
        set(key, None);
    }
    // told to: to the branch it follows, whatever that is called
    assert_eq!(
        app.remotely(Command::GitPush, Doing::Push),
        Outcome::Pushed {
            to: "origin/release".into(),
            upstream_set: false
        }
    );
    assert_eq!(
        (
            bare.refname_to_id("refs/heads/release").unwrap(),
            bare.refname_to_id("refs/heads/trunk").unwrap()
        ),
        (ours, their)
    );
    // or to its namesake
    set("push.default", Some("current"));
    assert_eq!(
        app.remotely(Command::GitPush, Doing::Push),
        Outcome::PushRejected,
        "the namesake has a commit of another's"
    );
    assert!(own().contains("merge = refs/heads/release"));
}

/// A vault whose repository has one commit, and whose remote is a server of the test's
/// that takes who signs in as `ann` with `secret` and has that commit: (the vault's
/// folder, the repository, the server, the host a sign-in is kept for).
fn signed(app: &mut App, secret: &str) -> (PathBuf, Repository, crate::test_hooks::Server, String) {
    signed_in(app, "V", secret)
}

/// `signed`, with the vault in the folder `rel` of the test's own.
fn signed_in(
    app: &mut App,
    rel: &str,
    secret: &str,
) -> (PathBuf, Repository, crate::test_hooks::Server, String) {
    let dir = app.vault(rel);
    let repo = app.init(rel);
    known(&repo);
    let first = commit(&repo);
    let server = crate::test_hooks::server(Some(("ann", secret)), Some(&first.to_string()), None);
    repo.remote("origin", &server.url("notes.git")).unwrap();
    let host = format!("127.0.0.1:{}", server.port);
    assert_eq!(
        app.read(&dir).repo().unwrap().remote_host.as_deref(),
        Some(host.as_str())
    );
    (dir, repo, server, host)
}

impl App {
    /// The user signs in at the host of the remote, as a frontend sends it: what became
    /// of it, and of what was asked again for it.
    fn sign_in(&mut self, user: &str, secret: &str) -> notes_core::git::Outcome {
        let command = notes_core::command::Command::GitSignIn {
            host: None,
            user: user.into(),
            secret: notes_core::secrets::Secret::new(secret),
        };
        assert!(!format!("{command:?}").contains(secret), "{command:?}");
        self.remotely(command, notes_core::git::Doing::SignIn)
    }

    /// What the password store of the test keeps for `host`.
    fn kept(&self, host: &str) -> Option<String> {
        notes_core::secrets::store()
            .get(&format!("git:{host}"))
            .unwrap()
    }
}

/// A vault may have a sign-in of its own: kept under an account of that vault, offered to
/// the host of its remote before the one that is kept for the host, and to no other host.
/// The settings name the host under the vault, and nothing of what signs in. Forgotten,
/// the vault signs in with what is kept for the host again. One is kept for a listed
/// vault that is not open, too: for the host of the remote its folder names.
#[test]
fn a_vault_signs_in_with_its_own_sign_in_before_the_hosts() {
    use notes_core::command::Command;
    use notes_core::git::{Doing, Outcome, Problem};
    use notes_core::secrets::{Place, Secret};
    let mut app = App::new("vault-sign-in");
    let (_dir, _repo, server, host) = signed(&mut app, "s3cret-t0ken");
    let vault = app.core.vault.root.clone().unwrap();
    let own = |vault: &Path| {
        notes_core::secrets::store()
            .get(&format!("git:{host} vault:{}", vault.to_string_lossy()))
            .unwrap()
    };
    let sign_in = |vault: &Path, user: &str, secret: &str| Command::VaultSignIn {
        vault: vault.to_path_buf(),
        user: user.into(),
        secret: Secret::new(secret),
    };
    assert_eq!(
        app.core.vault_remote_host(&vault).as_deref(),
        Some(host.as_str())
    );

    // nobody is signed in; the vault signs in for itself, and the fetch that waited is done
    assert_eq!(
        app.remotely(Command::GitFetch, Doing::Fetch),
        Outcome::Failed(
            Doing::Fetch,
            Problem::NeedsAuth {
                host: host.clone(),
                rejected: false
            }
        )
    );
    assert_eq!(
        app.remotely(sign_in(&vault, "ann", "s3cret-t0ken"), Doing::SignIn),
        Outcome::Fetched
    );
    assert_eq!(
        (
            own(&vault).as_deref(),
            app.kept(&host),
            app.core.git_signins()
        ),
        (Some("ann\ns3cret-t0ken"), None, vec![])
    );
    assert_eq!(app.core.vault_signin(&vault), Some((host.clone(), false)));
    let written = app.core.stored.to_json();
    assert!(
        written.contains("vault_prefs") && written.contains(&host) && !written.contains("s3cret"),
        "{written}"
    );

    // another one is kept for the host: the vault's own is the one that is offered
    assert_eq!(
        app.sign_in("ann", "h0st-t0ken"),
        Outcome::SignedIn {
            host: host.clone(),
            place: Place::System
        }
    );
    assert_eq!(
        app.remotely(Command::GitFetch, Doing::Fetch),
        Outcome::Fetched
    );
    assert!(
        !server
            .asked()
            .1
            .contains(&Some(crate::test_hooks::basic("ann", "h0st-t0ken"))),
        "{:?}",
        server.asked()
    );

    // a listed vault that is not open: its folder says where its remote is; its sign-in
    // is kept apart, and nothing is asked again of the open vault's remote
    let other = app.vault("Other");
    app.init("Other")
        .remote("origin", &server.url("other.git"))
        .unwrap();
    assert_eq!(
        app.core.vault_remote_host(&other).as_deref(),
        Some(host.as_str())
    );
    let before = server.asked().0;
    assert_eq!(
        app.remotely(sign_in(&other, "", "0ther-t0ken"), Doing::SignIn),
        Outcome::SignedIn {
            host: host.clone(),
            place: Place::System
        }
    );
    assert_eq!(
        (
            own(&other).as_deref(),
            own(&vault).as_deref(),
            server.asked().0
        ),
        (
            Some("x-access-token\n0ther-t0ken"),
            Some("ann\ns3cret-t0ken"),
            before
        )
    );
    assert_eq!(app.core.vault_signin(&other), Some((host.clone(), false)));
    // (taken off the list: its sign-in goes with it)
    assert_eq!(
        app.remotely(Command::ForgetVault(other.clone()), Doing::SignOut),
        Outcome::SignedOut { host: host.clone() }
    );
    assert_eq!(
        (
            own(&other),
            app.core.vault_signin(&other),
            app.core.vault_signin(&vault).is_some()
        ),
        (None, None, true)
    );

    // forgotten: the vault signs in with what is kept for the host, which the remote refuses
    assert_eq!(
        app.remotely(
            Command::VaultSignOut {
                vault: vault.clone()
            },
            Doing::SignOut
        ),
        Outcome::SignedOut { host: host.clone() }
    );
    assert_eq!(
        (
            own(&vault),
            app.core.vault_signin(&vault),
            app.kept(&host).as_deref()
        ),
        (None, None, Some("ann\nh0st-t0ken"))
    );
    assert_eq!(
        app.remotely(Command::GitFetch, Doing::Fetch),
        Outcome::Failed(
            Doing::Fetch,
            Problem::NeedsAuth {
                host: host.clone(),
                rejected: true
            }
        )
    );
    app.frame();
    assert_eq!(app.core.git_signins(), vec![(host.clone(), true)]);
    // one of its own that the remote refuses is marked as that, under the vault
    assert_eq!(
        app.remotely(sign_in(&vault, "ann", "wr0ng-t0ken"), Doing::SignIn),
        Outcome::Failed(
            Doing::Fetch,
            Problem::NeedsAuth {
                host: host.clone(),
                rejected: true
            }
        )
    );
    app.frame();
    assert_eq!(app.core.vault_signin(&vault), Some((host.clone(), true)));
}

/// Where the vaults live below a base folder that is named (`settings::name_base`), the
/// sign-in of a vault is kept under the vault's path below it: the base has moved between
/// two runs, and the vault signs in with its own still, and can forget it.
#[test]
fn a_vaults_own_sign_in_follows_a_base_that_moved() {
    use notes_core::command::Command;
    use notes_core::git::{Doing, Outcome, Problem};
    use notes_core::secrets::Secret;
    let mut app = App::new("vault-sign-in-moved");
    notes_core::settings::name_base(app.root.join("Before").join("Documents"));
    let (vault, repo, _server, host) = signed_in(&mut app, "Before/Documents/V", "s3cret-t0ken");
    let own = || {
        notes_core::secrets::store()
            .get(&format!("git:{host} vault:V"))
            .unwrap()
    };
    assert_eq!(
        app.remotely(Command::GitFetch, Doing::Fetch),
        Outcome::Failed(
            Doing::Fetch,
            Problem::NeedsAuth {
                host: host.clone(),
                rejected: false
            }
        )
    );
    assert_eq!(
        app.remotely(
            Command::VaultSignIn {
                vault: vault.clone(),
                user: "ann".into(),
                secret: Secret::new("s3cret-t0ken")
            },
            Doing::SignIn
        ),
        Outcome::Fetched
    );
    assert_eq!(own().as_deref(), Some("ann\ns3cret-t0ken"));
    let mut store = notes_core::settings::Store::at(app.root.join("data"));
    store.save(&app.core.stored).unwrap();

    // the next run: the folder above the base is another, and the settings are read there
    drop(repo);
    std::fs::rename(app.root.join("Before"), app.root.join("After")).unwrap();
    notes_core::settings::name_base(app.root.join("After").join("Documents"));
    let moved = app.root.join("After").join("Documents").join("V");
    app.core.stored = store.load().0;
    assert_eq!(
        app.core.stored.vault_prefs.keys().collect::<Vec<_>>(),
        [&moved]
    );
    app.read(&moved);
    assert_eq!(app.core.vault_signin(&moved), Some((host.clone(), false)));
    // (the remote answers to that sign-in alone, and none is kept for its host)
    assert_eq!(
        app.remotely(Command::GitFetch, Doing::Fetch),
        Outcome::Fetched
    );
    assert_eq!(app.kept(&host), None);
    // and it is forgotten where it was kept
    assert_eq!(
        app.remotely(
            Command::VaultSignOut {
                vault: moved.clone()
            },
            Doing::SignOut
        ),
        Outcome::SignedOut { host: host.clone() }
    );
    assert_eq!((own(), app.core.vault_signin(&moved)), (None, None));
    assert_eq!(
        app.remotely(Command::GitFetch, Doing::Fetch),
        Outcome::Failed(
            Doing::Fetch,
            Problem::NeedsAuth {
                host: host.clone(),
                rejected: false
            }
        )
    );
    notes_core::test_hooks::BASE_DIR.set(None);
}

/// A remote that asks who is there ends what was asked with the host that asks; signed in
/// there, what was asked is asked again, and is done. The sign-in is kept in the password
/// store, for that host, and is offered there from then on: for a fetch, a pull, a push.
/// A token alone signs in under a name of its own. Signed out, nothing is kept.
#[test]
fn a_sign_in_is_kept_and_what_waited_for_it_is_done() {
    use notes_core::command::Command;
    use notes_core::git::{Doing, Outcome, Problem};
    use notes_core::secrets::Place;
    let mut app = App::new("sign-in");
    let (dir, repo, server, host) = signed(&mut app, "s3cret-t0ken");
    let unsigned = |doing| {
        Outcome::Failed(
            doing,
            Problem::NeedsAuth {
                host: host.clone(),
                rejected: false,
            },
        )
    };
    let signed_with = crate::test_hooks::basic("ann", "s3cret-t0ken");

    // nobody is signed in: asked once, with nothing, and not again
    assert_eq!(
        app.remotely(Command::GitFetch, Doing::Fetch),
        unsigned(Doing::Fetch)
    );
    assert_eq!(server.asked(), (1, vec![None]));
    assert!(app.core.git_signins().is_empty() && app.kept(&host).is_none());
    // signed in: kept, and the fetch that waited is done
    assert_eq!(app.sign_in("ann", "s3cret-t0ken"), Outcome::Fetched);
    assert_eq!(
        (app.kept(&host).as_deref(), app.core.git_signins()),
        (Some("ann\ns3cret-t0ken"), vec![(host.clone(), false)])
    );
    assert!(
        server.asked().1.contains(&Some(signed_with.clone()))
            && app.core.stored.git_secrets.is_empty()
    );
    // (in what the settings would write: the host, and nothing of the secret)
    let written = app.core.stored.to_json();
    assert!(
        written.contains(&host) && !written.contains("s3cret"),
        "{written}"
    );

    // from then on it is offered: a pull, a push
    assert_eq!(
        app.remotely(Command::GitPull, Doing::Pull),
        Outcome::UpToDate
    );
    write(&dir, "More.md", "# More\n");
    commit(&repo);
    app.reread();
    assert_eq!(
        app.remotely(Command::GitPush, Doing::Push),
        Outcome::Pushed {
            to: "origin/trunk".into(),
            upstream_set: false
        }
    );
    assert!(server.seen.lock().unwrap().iter().any(|(asked, with)| {
        asked.contains("git-receive-pack")
            && asked.starts_with("POST")
            && *with == Some(signed_with.clone())
    }));

    // signed in again with nothing waiting: kept, and nothing is asked of the remote
    let before = server.asked().0;
    assert_eq!(
        app.sign_in("", "an0ther-t0ken"),
        Outcome::SignedIn {
            host: host.clone(),
            place: Place::System
        }
    );
    assert_eq!(
        (app.kept(&host).as_deref(), server.asked().0),
        (Some("x-access-token\nan0ther-t0ken"), before),
        "a token alone, under the name git hosts take one by"
    );
    // signed out: nothing is kept, and the remote asks again
    assert_eq!(
        app.remotely(Command::GitSignOut { host: None }, Doing::SignOut),
        Outcome::SignedOut { host: host.clone() }
    );
    assert!(app.kept(&host).is_none() && app.core.git_signins().is_empty());
    assert_eq!(
        app.remotely(Command::GitPush, Doing::Push),
        unsigned(Doing::Push)
    );
    // and the push that waits is the one that is done once they sign in
    assert!(
        matches!(
            app.sign_in("ann", "s3cret-t0ken"),
            Outcome::Pushed { .. } | Outcome::NothingToPush
        ),
        "{:?}",
        app.outcome()
    );
    // A pull of the user's own that waited for a sign-in is asked anew once they sign in:
    // of the same remote and branch, into the branch as it stands then — a commit made
    // while the dialog was open is what it merges into, with all a pull looks at first.
    // (Only what the agent was allowed is held to the commit it was allowed for.)
    assert_eq!(
        app.remotely(Command::GitSignOut { host: None }, Doing::SignOut),
        Outcome::SignedOut { host: host.clone() }
    );
    assert_eq!(
        app.remotely(Command::GitPull, Doing::Pull),
        unsigned(Doing::Pull)
    );
    write(&dir, "Meanwhile.md", "# Meanwhile\n");
    let made = commit(&repo);
    app.reread();
    assert_eq!(app.sign_in("ann", "s3cret-t0ken"), Outcome::UpToDate);
    assert!(repo.head().unwrap().target() == Some(made) && changes(app.state()).is_empty());
    // without a password there is nothing to keep
    let said = app.run(Command::GitSignIn {
        host: None,
        user: "ann".into(),
        secret: Default::default(),
    });
    assert!(
        said.len() == 1 && said[0].contains("password or token is needed"),
        "{said:?}"
    );
}

/// A sign-in the remote does not take is offered once, and not again: what was asked ends,
/// with the host and that the kept sign-in was refused — which is kept all the same, and
/// marked. The right one, typed, is kept in its place. A name and password in the remote's
/// own address are git's to offer first; the kept ones are not sent after them where they
/// are the same. No program of git's is asked for a sign-in.
#[test]
fn a_sign_in_that_is_refused_is_not_offered_twice() {
    use notes_core::command::Command;
    use notes_core::git::{Doing, Outcome, Problem};
    use notes_core::secrets::Place;
    let mut app = App::new("sign-in-refused");
    let (_dir, repo, server, host) = signed(&mut app, "s3cret-t0ken");
    let offered = |server: &crate::test_hooks::Server, user: &str, secret: &str| {
        server
            .seen
            .lock()
            .unwrap()
            .iter()
            .filter(|(_, with)| *with == Some(crate::test_hooks::basic(user, secret)))
            .count()
    };
    let refused = |rejected| {
        Outcome::Failed(
            Doing::Fetch,
            Problem::NeedsAuth {
                host: host.clone(),
                rejected,
            },
        )
    };

    // a sign-in that is kept, and wrong
    assert_eq!(
        app.sign_in("ann", "wr0ng-t0ken"),
        Outcome::SignedIn {
            host: host.clone(),
            place: Place::System
        }
    );
    let before = server.asked().0;
    assert_eq!(app.remotely(Command::GitFetch, Doing::Fetch), refused(true));
    assert!(
        app.outcome().told().is_none()
            && Problem::NeedsAuth {
                host: host.clone(),
                rejected: true
            }
            .text()
            .contains("was not accepted")
    );
    assert_eq!(offered(&server, "ann", "wr0ng-t0ken"), 1, "offered once");
    assert!(
        server.asked().0 - before <= 3,
        "and the remote is not asked on and on: {:?}",
        server.seen.lock().unwrap()
    );
    assert_eq!(
        (app.kept(&host).as_deref(), app.core.git_signins()),
        (Some("ann\nwr0ng-t0ken"), vec![(host.clone(), true)]),
        "kept, and marked"
    );
    // git's helper is no part of it: what the repository names as one is not run, nor asked
    Repository::open(repo.workdir().unwrap())
        .unwrap()
        .config()
        .unwrap()
        .open_level(git2::ConfigLevel::Local)
        .unwrap()
        .set_str(
            "credential.helper",
            "!echo username=ann; echo password=s3cret-t0ken",
        )
        .unwrap();
    assert_eq!(app.remotely(Command::GitFetch, Doing::Fetch), refused(true));

    // typed anew for what waits: kept in place of the old one, and no longer marked
    assert_eq!(app.sign_in("ann", "s3cret-t0ken"), Outcome::Fetched);
    assert_eq!(
        (app.kept(&host).as_deref(), app.core.git_signins()),
        (Some("ann\ns3cret-t0ken"), vec![(host.clone(), false)])
    );

    // a name and password in the remote's own address are git's to offer, before any other
    assert!(matches!(
        app.remotely(Command::GitSignOut { host: None }, Doing::SignOut),
        Outcome::SignedOut { .. }
    ));
    repo.remote_set_url(
        "origin",
        &format!("http://ann:s3cret-t0ken@{host}/notes.git"),
    )
    .unwrap();
    app.reread();
    assert_eq!(
        app.remotely(Command::GitFetch, Doing::Fetch),
        Outcome::Fetched
    );
    repo.remote_set_url("origin", &format!("http://ann:n0t-it@{host}/notes.git"))
        .unwrap();
    app.reread();
    let before = server.asked().0;
    assert_eq!(
        app.remotely(Command::GitFetch, Doing::Fetch),
        refused(false)
    );
    assert!(
        offered(&server, "ann", "n0t-it") == 1 && server.asked().0 - before <= 3,
        "{:?}",
        server.seen.lock().unwrap()
    );
    // the same ones kept as well: not sent a second time, and told as refused
    assert_eq!(app.sign_in("ann", "n0t-it"), refused(true));
    assert_eq!(
        offered(&server, "ann", "n0t-it"),
        2,
        "once by the address for each fetch, never from the store: {:?}",
        server.seen.lock().unwrap()
    );
    // the kept ones are other, and right: taken after those of the address
    assert_eq!(app.sign_in("ann", "s3cret-t0ken"), Outcome::Fetched);
}

/// The host a sign-in is for is the remote's as its address is set up, read before
/// anything of the address is read anew: a name or password with a `/`, `?`, `#` or `@`
/// in it (written with `%`) does not make another host of it. A usual port that is
/// written out is the same host as without it.
#[test]
fn the_host_of_a_sign_in_is_the_remotes_whatever_its_address_holds() {
    use notes_core::command::Command;
    use notes_core::git::{Doing, Outcome};
    let mut app = App::new("sign-in-address");
    let (_dir, repo, server, host) = signed(&mut app, "s3cret-t0ken");
    assert_eq!(
        app.sign_in("ann", "s3cret-t0ken"),
        Outcome::SignedIn {
            host: host.clone(),
            place: notes_core::secrets::Place::System
        }
    );
    let offered = |server: &crate::test_hooks::Server| {
        server
            .seen
            .lock()
            .unwrap()
            .iter()
            .filter(|(_, with)| *with == Some(crate::test_hooks::basic("ann", "s3cret-t0ken")))
            .count()
    };

    // (sign-ins that are kept for what a careless reading would take for the host)
    for wrong in [
        "o",
        "a",
        "evil.example",
        "ann",
        &format!("ss@{host}"),
        "brien:pw",
        "x:p",
    ] {
        notes_core::secrets::store()
            .set(&format!("git:{wrong}"), "mallory\nan0ther-h0sts")
            .unwrap();
    }
    for by in [
        "o%2Fbrien:pw",
        "a%3Fb:p%23w",
        "evil.example%2Fx:p%40ss",
        "ann%40evil.example:pw",
        "o%2Fbrien",
    ] {
        repo.remote_set_url("origin", &format!("http://{by}@{host}/notes.git"))
            .unwrap();
        let state = app.reread();
        assert_eq!(
            (
                state.repo().unwrap().remote_host.as_deref(),
                state.repo().unwrap().remote.as_deref()
            ),
            (
                Some(host.as_str()),
                Some(format!("http://{host}/notes.git").as_str())
            ),
            "{by}"
        );
        // (the address's own sign-in is wrong; the one kept for the remote's host is offered)
        let before = offered(&server);
        assert_eq!(
            app.remotely(Command::GitFetch, Doing::Fetch),
            Outcome::Fetched,
            "{by}"
        );
        assert_eq!(
            offered(&server),
            before + 1,
            "{by}: the one kept for the remote's host, once"
        );
        assert!(
            !server.seen.lock().unwrap().iter().any(
                |(_, with)| *with == Some(crate::test_hooks::basic("mallory", "an0ther-h0sts"))
            ),
            "{by}: no other host's"
        );
        assert_eq!(app.core.git_signins(), [(host.clone(), false)], "{by}");
    }

    // one name for a host, with its usual port written out or not
    for (url, site) in [
        ("https://Example.org:443/n.git", "example.org"),
        ("https://example.org/n.git", "example.org"),
        ("https://example.org:8443/n", "example.org:8443"),
        ("https://[::1]:443/n", "[::1]"),
        ("https://[::1]/n", "[::1]"),
        ("https://ann:pw@example.org:443/n", "example.org"),
    ] {
        assert_eq!(crate::repo::site(url).as_deref(), Some(site), "{url}");
    }
}

/// A sign-in is for the host it was kept for, and goes to no other: a remote that sends
/// on to another host is asked there for that host's sign-in, of which there is none. And
/// what signs in is told nowhere: not in what is known of the repository, not in how far a
/// transfer is, not in what came of it or what the user is told.
#[test]
fn a_sign_in_goes_to_its_host_alone_and_is_told_to_nobody() {
    use notes_core::command::Command;
    use notes_core::git::{Doing, Outcome, Problem};
    const TOKEN: &str = "s3ntinel-t0ken";
    let mut app = App::new("sign-in-host");
    let dir = app.vault("V");
    let repo = app.init("V");
    known(&repo);
    let first = commit(&repo);
    let other = crate::test_hooks::server(Some(("ann", TOKEN)), Some(&first.to_string()), None);
    let server = crate::test_hooks::server(
        None,
        None,
        Some(format!("http://localhost:{}/moved.git/", other.port)),
    );
    repo.remote("origin", &server.url("notes.git")).unwrap();
    let host = format!("127.0.0.1:{}", server.port);
    app.read(&dir);
    assert_eq!(
        app.sign_in("ann", TOKEN),
        Outcome::SignedIn {
            host: host.clone(),
            place: notes_core::secrets::Place::System
        }
    );

    let mut told = String::new();
    assert_eq!(app.run(Command::GitFetch), [""; 0]);
    while app.core.git_doing().is_some() {
        told += &format!("{:?}", app.core.git_progress());
        told += &format!("{:?}", app.said());
    }
    // (no sign-in goes to another host, and none is asked for it)
    let Outcome::Failed(Doing::Fetch, Problem::Other(why)) = app.outcome() else {
        panic!("{:?}", app.outcome())
    };
    assert!(
        why.contains(&format!("sends the app on to “localhost:{}”", other.port))
            && why.contains("only to the host it is kept for"),
        "{why}"
    );
    assert!(
        other.asked().0 >= 1 && other.asked().1 == [None],
        "the other host was sent nothing that signs in: {:?}",
        other.seen.lock().unwrap()
    );
    assert_eq!(server.asked().1, [None]);
    told += &format!(
        "{:?} {:?} {:?} {:?}",
        app.state(),
        app.state()
            .summary(&Default::default(), std::time::SystemTime::now()),
        app.core.git_outcome(),
        app.core.git_signins()
    );
    assert!(
        !told.contains(TOKEN) && !told.contains("s3ntinel"),
        "{told}"
    );
    assert_eq!(
        app.core.git_signins(),
        [(host.clone(), false)],
        "nothing was refused: it was not offered"
    );
    // nor does a sign-in that is kept for that other host go there by way of this remote
    notes_core::secrets::store()
        .set(
            &format!("git:localhost:{}", other.port),
            &format!(
                "ann
{TOKEN}"
            ),
        )
        .unwrap();
    assert!(matches!(
        app.remotely(Command::GitFetch, Doing::Fetch),
        Outcome::Failed(Doing::Fetch, Problem::Other(_))
    ));
    assert_eq!(other.asked().1, [None]);
    // a name with a line break is none
    let said = app.run(Command::GitSignIn {
        host: None,
        user: "ann
x"
        .into(),
        secret: notes_core::secrets::Secret::new("pw"),
    });
    assert!(
        said.len() == 1 && said[0].contains("no line breaks"),
        "{said:?}"
    );

    // GitHub is told by its host, and asked for a token there
    for (host, github) in [
        ("github.com", true),
        ("acme.ghe.com", true),
        ("github.acme.example:8443", true),
        ("gitlab.com", false),
        ("example.org:443", false),
    ] {
        assert_eq!(
            (
                notes_core::git::is_github(host),
                notes_core::git::sign_in_hint(host).contains("personal access token")
            ),
            (github, github),
            "{host}"
        );
    }
    // nor is one sent over a line that is not signed in at: only `https://`
    assert_eq!(
        (
            crate::repo::site("https://Example.org:8443/notes.git").as_deref(),
            crate::repo::site("https://ann:pw@example.org/n").as_deref()
        ),
        (Some("example.org:8443"), Some("example.org"))
    );
    assert!(
        crate::repo::site("http://example.org/notes.git").is_none()
            && crate::repo::site("/srv/notes.git").is_none()
            && crate::repo::site("ssh://git@example.org/n").is_none()
    );
}

/// On a system without a password store (a Linux without a Secret Service) a sign-in is
/// kept with the settings, and said to be; it signs in from there, and is taken out of
/// them when the user signs out. Once a store answers, what the settings held is moved
/// into it, and is the one that signs in.
#[test]
fn without_a_password_store_a_sign_in_is_kept_with_the_settings() {
    use notes_core::command::Command;
    use notes_core::git::{Doing, Outcome, Problem};
    use notes_core::secrets::Place;
    let mut app = App::new("sign-in-settings");
    let (_dir, _repo, _server, host) = signed(&mut app, "s3cret-t0ken");
    let account = format!("git:{host}");
    let unsigned = || {
        Outcome::Failed(
            Doing::Fetch,
            Problem::NeedsAuth {
                host: host.clone(),
                rejected: false,
            },
        )
    };
    // (an old sign-in the store keeps from before it stopped answering)
    notes_core::secrets::store()
        .set(&account, "ann\n0ld-and-wr0ng")
        .unwrap();
    notes_core::secrets::test_store_answers(false);
    assert_eq!(app.remotely(Command::GitFetch, Doing::Fetch), unsigned());
    assert_eq!(app.sign_in("ann", "s3cret-t0ken"), Outcome::Fetched);
    assert_eq!(
        app.core
            .stored
            .git_secrets
            .get(&account)
            .map(|kept| kept.expose()),
        Some("ann\ns3cret-t0ken")
    );
    assert_eq!(app.core.git_signins(), [(host.clone(), false)]);
    assert!(
        !format!("{:?}", app.core.stored).contains("s3cret"),
        "the settings do not print it"
    );
    assert!(
        Outcome::SignedIn {
            host: host.clone(),
            place: Place::Settings
        }
        .told()
        .is_some_and(|told| told.contains("settings.json") && told.contains("readable by anyone"))
    );

    // the store answers again: what the settings hold is the one typed last, and signs
    // in. A fetch moves nothing (it may be an app's that knows an older sign-in than
    // another app kept meanwhile): the store has it once it is signed in again.
    notes_core::secrets::test_store_answers(true);
    assert_eq!(
        app.remotely(Command::GitFetch, Doing::Fetch),
        Outcome::Fetched
    );
    app.frame();
    assert_eq!(
        (app.kept(&host), app.core.stored.git_secrets.len()),
        (None, 1),
        "nothing was written into the store"
    );
    assert_eq!(
        app.sign_in("ann", "s3cret-t0ken"),
        Outcome::SignedIn {
            host: host.clone(),
            place: Place::System
        }
    );
    app.frame();
    assert_eq!(
        (
            app.kept(&host).as_deref(),
            app.core.stored.git_secrets.is_empty(),
            app.core.git_signins()
        ),
        (Some("ann\ns3cret-t0ken"), true, vec![(host.clone(), false)])
    );

    // signed out while no store answers: what the settings hold of it is out of them —
    // and that the store could not be asked is told, with the host still listed
    notes_core::secrets::test_store_answers(false);
    assert_eq!(
        app.sign_in("ann", "s3cret-t0ken"),
        Outcome::SignedIn {
            host: host.clone(),
            place: Place::Settings
        }
    );
    assert_eq!(app.run(Command::GitSignOut { host: None }), [""; 0]);
    let said = app.said();
    let Outcome::Failed(Doing::SignOut, problem) = app.outcome() else {
        panic!("{:?}", app.outcome())
    };
    assert!(
        problem.text().contains("could not be asked")
            && problem.text().contains("may still be used")
            && said
                .iter()
                .any(|msg| msg.contains("could not be forgotten")),
        "{problem:?} {said:?}"
    );
    app.frame();
    assert!(
        app.core.stored.git_secrets.is_empty() && app.core.git_signins() == [(host.clone(), false)]
    );
    assert_eq!(
        app.remotely(Command::GitFetch, Doing::Fetch),
        unsigned(),
        "nothing signs in from the settings any more"
    );
    notes_core::secrets::test_store_answers(true);
}

/// A sign-in the password store keeps is not told as forgotten while the store cannot be
/// asked: the user is told that it could not be, and that it may still be used; the host
/// stays among those with a sign-in, and nothing is done about it later unasked. Once the
/// store answers, the sign-in is what it was — used —, and is forgotten when that is asked
/// again. What comes of a sign-in or a sign-out reaches the settings whichever vault is
/// open by then: it is about the host.
#[test]
fn a_sign_in_is_not_told_as_forgotten_while_the_store_keeps_it() {
    use notes_core::command::Command;
    use notes_core::git::{Doing, Outcome};
    let mut app = App::new("sign-out-unasked");
    let (dir, _repo, _server, host) = signed(&mut app, "s3cret-t0ken");
    assert!(matches!(
        app.sign_in("ann", "s3cret-t0ken"),
        Outcome::SignedIn { .. }
    ));
    assert_eq!(
        app.remotely(Command::GitFetch, Doing::Fetch),
        Outcome::Fetched
    );

    // (the test's store keeps nothing through "no answer": what it kept is put back after)
    notes_core::secrets::test_store_answers(false);
    assert_eq!(app.run(Command::GitSignOut { host: None }), [""; 0]);
    let said = app.said();
    let Outcome::Failed(Doing::SignOut, problem) = app.outcome() else {
        panic!("{:?}", app.outcome())
    };
    assert!(
        problem.text().contains("could not be asked")
            && problem.text().contains("may still be used")
            && said
                .iter()
                .any(|msg| msg.contains("could not be forgotten")),
        "{problem:?} {said:?}"
    );
    app.frame();
    assert_eq!(
        app.core.git_signins(),
        [(host.clone(), false)],
        "still listed"
    );

    // the store answers, and has the sign-in still: it signs in, as the user was told it may
    notes_core::secrets::test_store_answers(true);
    notes_core::secrets::store()
        .set(&format!("git:{host}"), "ann\ns3cret-t0ken")
        .unwrap();
    assert_eq!(
        app.remotely(Command::GitFetch, Doing::Fetch),
        Outcome::Fetched
    );
    assert_eq!(
        (app.kept(&host).as_deref(), app.core.git_signins()),
        (Some("ann\ns3cret-t0ken"), vec![(host.clone(), false)])
    );

    // asked again, with another vault opened before the store has answered: forgotten, and
    // the settings know
    assert_eq!(app.run(Command::GitSignOut { host: None }), [""; 0]);
    let other = app.vault("Other");
    app.open(&other);
    app.until(|app| app.core.git_signins().is_empty());
    assert_eq!(app.kept(&host), None);
    // and so for a sign-in: kept, and listed, though its vault is left
    app.open(&dir);
    app.until(|app| app.state().repo().is_some());
    assert_eq!(
        app.run(Command::GitSignIn {
            host: None,
            user: "ann".into(),
            secret: notes_core::secrets::Secret::new("s3cret-t0ken")
        }),
        [""; 0]
    );
    app.open(&other);
    app.until(|app| !app.core.git_signins().is_empty());
    assert_eq!(
        (app.kept(&host).as_deref(), app.core.git_signins()),
        (Some("ann\ns3cret-t0ken"), vec![(host, false)])
    );
}

/// What waits for a sign-in is asked again only where it still goes to the same: the
/// branch that was checked out, the address that is spoken to (the one a push is sent to,
/// for a push), the branch there. Where any of those is another by the time the user signs
/// in, nothing is sent: the sign-in is kept, and the user is told. Looked at on the thread
/// that asks, with the repository as it is set up then.
#[test]
fn what_waits_for_a_sign_in_is_not_sent_elsewhere() {
    use notes_core::command::Command;
    use notes_core::git::{Doing, Outcome, Problem};
    let mut app = App::new("sign-in-bound");
    let (dir, repo, server, host) = signed(&mut app, "s3cret-t0ken");
    let first = repo.head().unwrap().target().unwrap();
    // (a second server, which takes the same sign-in: where a push must not go)
    let elsewhere = crate::test_hooks::server(
        Some(("ann", "s3cret-t0ken")),
        Some(&first.to_string()),
        None,
    );
    write(&dir, "More.md", "# More\n");
    commit(&repo);
    app.reread();
    let set = |key: &str, value: Option<&str>| {
        let mut config = Repository::open(&dir)
            .unwrap()
            .config()
            .unwrap()
            .open_level(git2::ConfigLevel::Local)
            .unwrap();
        match value {
            Some(value) => config.set_str(key, value).unwrap(),
            None => drop(config.remove(key)),
        }
    };
    let waits = |app: &mut App| {
        assert_eq!(
            app.remotely(Command::GitPush, Doing::Push),
            Outcome::Failed(
                Doing::Push,
                Problem::NeedsAuth {
                    host: host.clone(),
                    rejected: false
                }
            )
        )
    };
    let pushes = |server: &crate::test_hooks::Server| {
        server
            .seen
            .lock()
            .unwrap()
            .iter()
            .filter(|(asked, _)| asked.starts_with("POST"))
            .count()
    };
    // signed in for what waits: kept, and nothing sent — said
    let kept_alone = |app: &mut App, why: &str| {
        let Outcome::Failed(Doing::Push, Problem::Other(said)) = app.sign_in("ann", "s3cret-t0ken")
        else {
            panic!("{why}: {:?}", app.outcome())
        };
        assert!(
            said.contains("another than when you were asked to sign in")
                && said.contains("nothing was sent"),
            "{why}: {said}"
        );
        assert_eq!(
            (
                app.kept(&host).as_deref(),
                pushes(&server),
                pushes(&elsewhere)
            ),
            (Some("ann\ns3cret-t0ken"), 0, 0),
            "{why}"
        );
        assert!(matches!(
            app.remotely(Command::GitSignOut { host: None }, Doing::SignOut),
            Outcome::SignedOut { .. }
        ));
    };

    // the address a push is sent to is another by then (what is fetched from is the same)
    waits(&mut app);
    set(
        "remote.origin.pushurl",
        Some(&elsewhere.url("notes.git").replace("127.0.0.1", "localhost")),
    );
    app.reread();
    kept_alone(&mut app, "pushurl");
    set("remote.origin.pushurl", None);
    // the same address, but with a name in it to sign in with by then: who signs in may
    // say which repository it is
    waits(&mut app);
    set(
        "remote.origin.pushurl",
        Some(
            &server
                .url("notes.git")
                .replacen("://", "://bob:an0ther@", 1),
        ),
    );
    app.reread();
    kept_alone(&mut app, "pushurl with a name");
    set("remote.origin.pushurl", None);
    // another branch is checked out
    waits(&mut app);
    repo.branch("other", &repo.find_commit(first).unwrap(), false)
        .unwrap();
    repo.set_head("refs/heads/other").unwrap();
    app.reread();
    kept_alone(&mut app, "branch");
    repo.set_head("refs/heads/trunk").unwrap();
    app.reread();
    // the remote is another (the same host, another repository)
    waits(&mut app);
    repo.remote_set_url("origin", &server.url("another.git"))
        .unwrap();
    app.reread();
    kept_alone(&mut app, "remote");
    // as it was asked: done
    waits(&mut app);
    assert!(matches!(
        app.sign_in("ann", "s3cret-t0ken"),
        Outcome::Pushed { .. }
    ));
    assert!(pushes(&server) >= 1 && pushes(&elsewhere) == 0);
}

/// A remote whose host is written as a number of the newer kind (`[::1]`) is signed in at
/// like any other, with its usual port or another: libgit2 gives such a host back without
/// its brackets, and it is the remote's all the same.
#[test]
fn a_host_in_brackets_is_signed_in_at() {
    use notes_core::command::Command;
    use notes_core::git::{Doing, Outcome};
    let mut app = App::new("sign-in-v6");
    let dir = app.vault("V");
    let repo = app.init("V");
    known(&repo);
    let first = commit(&repo);
    // (a machine that speaks no IPv6 has nothing to ask here)
    let Some(server) = crate::test_hooks::server_at(
        "[::1]",
        Some(("ann", "s3cret-t0ken")),
        Some(&first.to_string()),
        None,
    ) else {
        return;
    };
    repo.remote("origin", &server.url("notes.git")).unwrap();
    let host = format!("[::1]:{}", server.port);
    assert_eq!(
        app.read(&dir).repo().unwrap().remote_host.as_deref(),
        Some(host.as_str())
    );
    assert!(matches!(
        app.sign_in("ann", "s3cret-t0ken"),
        Outcome::SignedIn { .. }
    ));
    assert_eq!(
        app.remotely(Command::GitFetch, Doing::Fetch),
        Outcome::Fetched
    );
    assert!(
        server
            .asked()
            .1
            .contains(&Some(crate::test_hooks::basic("ann", "s3cret-t0ken")))
    );
}

/// A repository of the test's own to clone: the folder `Source` with one note and one
/// commit — (the folder, its address, the commit).
fn source(app: &App) -> (PathBuf, String, git2::Oid) {
    let dir = app.vault("Source");
    let first = commit(&app.init("Source"));
    let url = crate::test_hooks::local_address(&dir);
    (dir, url, first)
}

/// A clone of a remote ends with its folder made (and those above it), holding what the
/// remote has, known as a vault and opened — with no vault open before, and from one that
/// is. Without a name it is called as its address ends. The remote is left as it is.
#[test]
fn a_clone_is_a_known_vault_that_is_opened() {
    use notes_core::command::Command;
    use notes_core::git::{Doing, Outcome};
    let mut app = App::new("clone");
    let (source, url, first) = source(&app);
    let before = on_disk(&source, &[]);
    app.frame();
    assert!(app.core.vault.root.is_none() && app.core.vaults.is_empty());

    let shelf = app.root.join("Shelf");
    let dir = shelf.join("Copy");
    let made = app.remotely(
        Command::GitClone {
            url: url.clone(),
            parent: shelf.clone(),
            name: " Copy ".into(),
        },
        Doing::Clone,
    );
    assert_eq!(made, Outcome::Cloned { dir: dir.clone() });
    assert!(
        made.told()
            .is_some_and(|told| told.starts_with("Cloned into"))
    );
    // it is there, with what the remote has, and follows it
    let repo = Repository::open(&dir).unwrap();
    assert_eq!(
        (
            repo.head().unwrap().target(),
            repo.head().unwrap().name().ok()
        ),
        (Some(first), Some("refs/heads/trunk"))
    );
    assert_eq!(repo.find_remote("origin").unwrap().url().unwrap(), url);
    assert_eq!(
        std::fs::read_to_string(dir.join("Note.md")).unwrap(),
        "# Note\n"
    );
    // known as a vault, opened, and read as the repository it is
    assert!(
        app.core.is_open(&dir) && app.core.vaults == [app.core.vault.root.clone().unwrap()],
        "{:?}",
        app.core.vaults
    );
    assert!(app.core.vault.note(Path::new("Note.md")).is_some());
    let read = app.state().repo().cloned().expect("the clone, read");
    assert_eq!(
        (
            read.branch.as_deref(),
            apart(&read.upstream),
            read.changes.files().len()
        ),
        (Some("trunk"), Some(("origin/trunk", 0, 0)), 0)
    );
    assert_eq!(on_disk(&source, &[]), before, "the remote is as it was");

    // from an open vault, without a name: called as the address ends, and opened in its place
    let second = shelf.join("Source");
    assert_eq!(
        app.remotely(
            Command::GitClone {
                url,
                parent: shelf,
                name: String::new()
            },
            Doing::Clone
        ),
        Outcome::Cloned {
            dir: second.clone()
        }
    );
    assert!(
        app.core.is_open(&second) && app.core.vaults.len() == 2 && app.state().repo().is_some()
    );
    assert_eq!(
        notes_core::git::clone_name("https://example.invalid/ann/notes.git/"),
        "notes"
    );
    assert_eq!(
        (
            notes_core::git::clone_name("git@example.invalid:notes.git"),
            notes_core::git::clone_name(" /srv/vault ")
        ),
        ("notes".to_string(), "vault".to_string())
    );
}

/// A clone is told how far it is and given up as a fetch is, with nothing begun beside it.
/// Given up, nothing of it is left: no folder — and a folder that was there before, empty,
/// is there still. The vault that is open stays open.
#[test]
fn a_clone_that_is_given_up_leaves_nothing() {
    use notes_core::command::Command;
    use notes_core::git::{Doing, Outcome};
    let mut app = App::new("clone-cancel");
    let (_, url, _) = source(&app);
    let dir = app.vault("V");
    app.init("V");
    app.read(&dir);
    let (into, parent) = (app.root.join("Copy"), app.root.clone());
    let clone = |name: &str| Command::GitClone {
        url: url.clone(),
        parent: parent.clone(),
        name: name.into(),
    };

    let (reached, go) = held_at(&parent, "clone");
    assert_eq!(app.run(clone("Copy")), [""; 0]);
    reached.recv().unwrap();
    assert!(
        app.core.git_doing() == Some(Doing::Clone)
            && app
                .core
                .git_progress()
                .is_some_and(|at| at.told(Doing::Clone).starts_with("Cloning"))
    );
    for command in [Command::GitFetch, clone("Other")] {
        let said = app.run(command);
        assert!(
            said.len() == 1 && said[0].contains("Something else is being done"),
            "{said:?}"
        );
    }
    assert_eq!(app.run(Command::GitCancel), [""; 0]);
    assert!(
        app.core
            .git_progress()
            .is_some_and(|at| at.cancelling && at.told(Doing::Clone).starts_with("Cancelling"))
    );
    go.send(()).unwrap();
    assert_eq!(app.ended(), Outcome::Cancelled);
    assert!(
        !into.exists()
            && !app.root.join("Other").exists()
            && app.core.is_open(&dir)
            && app.core.vaults.is_empty()
    );

    // into an empty folder that was there: the folder stays, empty
    std::fs::create_dir(&into).unwrap();
    let (reached, go) = held_at(&parent, "clone");
    assert_eq!(app.run(clone("Copy")), [""; 0]);
    reached.recv().unwrap();
    app.run(Command::GitCancel);
    go.send(()).unwrap();
    assert_eq!(app.ended(), Outcome::Cancelled);
    assert!(
        into.is_dir()
            && std::fs::read_dir(&into).unwrap().next().is_none()
            && app.core.is_open(&dir)
    );

    // (and it is as good as before: cloned now, into that folder)
    assert_eq!(
        app.remotely(clone("Copy"), Doing::Clone),
        Outcome::Cloned { dir: into.clone() }
    );
    assert!(app.core.is_open(&into) && into.join("Note.md").is_file());
}

/// A clone is never made into what is there — a folder that holds something, a file —,
/// which is not touched. An address that is not spoken to, or leads nowhere, is a problem
/// that is told, with nothing left of the try; one that is not given is said at once.
#[test]
fn a_clone_that_cannot_be_made_touches_nothing() {
    use notes_core::command::Command;
    use notes_core::git::Doing;
    let mut app = App::new("clone-refused");
    let (_, url, _) = source(&app);
    let parent = app.root.clone();
    let clone = |url: &str, name: &str| Command::GitClone {
        url: url.into(),
        parent: parent.clone(),
        name: name.into(),
    };

    // a folder with something in it, and a file
    let taken = app.vault("Taken");
    std::fs::write(parent.join("File"), "mine").unwrap();
    let before = files(&taken);
    for name in ["Taken", "File"] {
        let said = app.not_done(clone(&url, name), Doing::Clone);
        assert!(
            said.contains("is not an empty folder") && said.contains(name),
            "{said}"
        );
    }
    assert!(
        files(&taken) == before && std::fs::read_to_string(parent.join("File")).unwrap() == "mine"
    );
    assert_eq!(
        app.core.git_problem().map(|(title, _)| title).as_deref(),
        Some("Nothing was cloned.")
    );

    // an address the app does not speak, and one where nothing is
    let said = app.not_done(
        clone("http://example.invalid/notes.git", "Copy"),
        Doing::Clone,
    );
    assert!(said.contains("Only https://"), "{said}");
    let nowhere = crate::test_hooks::local_address(&parent.join("Nowhere"));
    assert!(
        !app.not_done(clone(&nowhere, "Copy"), Doing::Clone)
            .is_empty()
    );
    assert!(
        !app.not_done(
            Command::GitClone {
                url: nowhere,
                parent: parent.join("New").join("Deeper"),
                name: "Copy".into()
            },
            Doing::Clone
        )
        .is_empty()
    );
    assert!(!parent.join("Copy").exists() && !parent.join("New").exists());

    // no address, or no name to be had of it: said, and nothing begun
    for (url, why) in [
        ("  ", "Type the address of the repository."),
        ("/", "Type the name of the folder the clone goes into."),
    ] {
        assert_eq!(
            app.run(clone(url, "")),
            [format!("Nothing was cloned. {why}")]
        );
        assert!(app.core.git_doing().is_none());
    }
    assert!(app.core.vault.root.is_none() && app.core.vaults.is_empty());
}

/// A remote that asks who is there ends a clone with the host that asks, and nothing left
/// of it; signed in there — no vault is open —, the sign-in is kept for the host and the
/// clone is made.
#[test]
fn a_clone_asks_who_is_there_and_goes_on() {
    use notes_core::command::Command;
    use notes_core::git::{Doing, Outcome, Problem};
    let mut app = App::new("clone-sign-in");
    let server = crate::test_hooks::server(Some(("ann", "s3cret-t0ken")), None, None);
    let host = format!("127.0.0.1:{}", server.port);
    let (url, parent, dir) = (
        server.url("notes.git"),
        app.root.clone(),
        app.root.join("notes"),
    );

    let asked = app.remotely(
        Command::GitClone {
            url: url.clone(),
            parent,
            name: String::new(),
        },
        Doing::Clone,
    );
    assert_eq!(
        asked,
        Outcome::Failed(
            Doing::Clone,
            Problem::NeedsAuth {
                host: host.clone(),
                rejected: false
            }
        )
    );
    assert!(!dir.exists() && app.kept(&host).is_none() && server.asked().1 == [None]);

    let sign_in = Command::GitSignIn {
        host: Some(host.clone()),
        user: "ann".into(),
        secret: notes_core::secrets::Secret::new("s3cret-t0ken"),
    };
    assert_eq!(
        app.remotely(sign_in, Doing::SignIn),
        Outcome::Cloned { dir: dir.clone() }
    );
    assert_eq!(
        (app.kept(&host).as_deref(), app.core.git_signins()),
        (Some("ann\ns3cret-t0ken"), vec![(host.clone(), false)])
    );
    assert!(
        server
            .asked()
            .1
            .contains(&Some(crate::test_hooks::basic("ann", "s3cret-t0ken")))
    );
    assert!(app.core.is_open(&dir) && app.core.vaults.len() == 1);
    assert_eq!(
        Repository::open(&dir)
            .unwrap()
            .find_remote("origin")
            .unwrap()
            .url()
            .unwrap(),
        url
    );
    assert_eq!(
        app.state().repo().and_then(|repo| repo.remote_host.clone()),
        Some(host)
    );
}

/// A clone that waits for a sign-in and is given up (`Command::GitCancel`: the form or
/// the question it was asked with is left) is cloned no more: who signs in at that host
/// later is signed in, and nothing else.
#[test]
fn a_clone_that_is_given_up_is_not_made_by_a_later_sign_in() {
    use notes_core::command::Command;
    use notes_core::git::{Doing, Outcome, Problem};
    let mut app = App::new("clone-left");
    let server = crate::test_hooks::server(Some(("ann", "s3cret-t0ken")), None, None);
    let host = format!("127.0.0.1:{}", server.port);
    let (parent, dir) = (app.root.clone(), app.root.join("notes"));
    let asked = app.remotely(
        Command::GitClone {
            url: server.url("notes.git"),
            parent,
            name: String::new(),
        },
        Doing::Clone,
    );
    assert_eq!(
        asked,
        Outcome::Failed(
            Doing::Clone,
            Problem::NeedsAuth {
                host: host.clone(),
                rejected: false
            }
        )
    );
    assert_eq!(app.run(Command::GitCancel), [""; 0]);
    let sign_in = Command::GitSignIn {
        host: Some(host.clone()),
        user: "ann".into(),
        secret: notes_core::secrets::Secret::new("s3cret-t0ken"),
    };
    // (with no vault open and nothing that waits, there is nothing to sign in for)
    assert_eq!(app.run(sign_in.clone()), [""; 0]);
    assert!(app.core.git_doing().is_none() && !dir.exists() && app.core.vault.root.is_none());
    // and with a vault open: signed in, and that is all
    let vault = app.vault("V");
    app.init("V");
    app.read(&vault);
    assert!(matches!(
        app.remotely(sign_in, Doing::SignIn),
        Outcome::SignedIn { .. }
    ));
    assert!(!dir.exists() && app.core.is_open(&vault) && app.core.vaults.is_empty());
}

/// The name of a clone's folder is a name: `.`, `..` and a path — typed, or as the
/// address ends — are refused before anything is begun, and nothing is made anywhere.
#[test]
fn a_clone_is_named_by_a_name() {
    use notes_core::command::Command;
    let mut app = App::new("clone-named");
    let (_, url, _) = source(&app);
    let parent = app.root.join("Into");
    std::fs::create_dir(&parent).unwrap();
    for (url, name) in [
        (url.as_str(), "."),
        (&url, " .. "),
        (&url, "../Out"),
        (&url, "a/b"),
        (&url, "a\\b"),
        ("https://example.invalid/..", ""),
        ("https://example.invalid/.", ""),
    ] {
        let said = app.run(Command::GitClone {
            url: url.into(),
            parent: parent.clone(),
            name: name.into(),
        });
        assert!(
            said.len() == 1 && said[0].contains("Type the name of the folder"),
            "{name:?}: {said:?}"
        );
        assert!(app.core.git_doing().is_none());
    }
    assert!(std::fs::read_dir(&parent).unwrap().next().is_none() && !app.root.join("Out").exists());
    // (so a new vault is: the same rule)
    for name in [".", "..", " . "] {
        assert_eq!(notes_core::vaults::folder_for(&parent, name), None);
    }
}

/// The app is left while a clone is made: the clone is given up and waited for, a moment —
/// its thread is over when the app's git is gone, and its folder is not left half made (it
/// is gone, or it is the whole clone).
#[test]
fn a_clone_is_not_left_half_made_when_the_app_ends() {
    use notes_core::command::Command;
    let mut app = App::new("clone-quit");
    let (_, url, _) = source(&app);
    let (parent, into) = (app.root.clone(), app.root.join("Copy"));
    let (reached, go) = held_at(&parent, "clone");
    assert_eq!(
        app.run(Command::GitClone {
            url,
            parent,
            name: "Copy".into()
        }),
        [""; 0]
    );
    reached.recv().unwrap();
    // (what the clone's thread looks at to see that it is given up: held by the app's git
    // and by that thread, so gone once both are)
    let cancel = app.git().cancel.clone();
    let held = std::sync::Arc::downgrade(&cancel);
    // The clone goes on only once it is given up, and a moment later: a `drop` that does
    // not wait for it is back long before its thread ends.
    let lets_go = std::thread::spawn(move || {
        while !cancel.load(std::sync::atomic::Ordering::Relaxed) {
            std::thread::yield_now();
        }
        drop(cancel);
        std::thread::sleep(Duration::from_millis(100));
        go.send(()).unwrap();
    });
    drop(app.core.git.take());
    assert!(held.upgrade().is_none(), "the clone was not waited for");
    lets_go.join().unwrap();
    assert!(
        !into.exists() || Repository::open(&into).is_ok_and(|repo| repo.head().is_ok()),
        "half a clone is left"
    );
}

mod agent;

/// The agent of `app` talks to `stub` from now on.
fn agent_at(app: &mut App, stub: &notes_agent::stub::Stub) {
    use notes_agent::{Endpoint, Kind};
    if app.core.agent.is_none() {
        notes_agent::install(&mut app.core);
    }
    let endpoint = Endpoint {
        kind: Kind::OpenAi,
        base_url: format!("{}/v1", stub.url),
        model: "stub-model".into(),
        ..Endpoint::default()
    };
    notes_agent::agent_mut(&mut app.core)
        .unwrap()
        .configure(endpoint, "sk-test".into());
}

/// The agent suggests a message for the next commit: it is told the changed files the
/// status lists, what changed in them up to a bound, and how the last commits read — and
/// nothing of a file git ignores. Its answer is kept as one line. It is asked only when the
/// user asks (the command), not while a merge is going on, and not where there is nobody
/// to ask. Nothing of it is part of the agent's session, and a failure is silent.
#[test]
fn a_commit_message_is_suggested_for_the_changes() {
    use notes_agent::stub::{Reply, Stub, openai};
    use notes_core::command::Command;
    let stub = Stub::start(vec![
        Reply::Json(
            200,
            openai::whole("\"Add notes on pears.\"\n\nThis commit adds a note."),
        ),
        Reply::Json(200, openai::whole("Rewrite the note on pears")),
        Reply::Json(
            500,
            serde_json::json!({"error": {"message": "the model is down"}}),
        ),
    ]);
    let mut app = App::new("suggest");
    let dir = app.vault("V");
    let repo = app.init("V");
    known(&repo);
    write(&dir, ".gitignore", "Secret.md\n");
    commit_with(&repo, "Start the vault", 1);
    write(&dir, "Plan.md", "# Plan\n");
    commit_with(&repo, "Add the plan for the orchard", 2);
    // changes: a note changed, one new, a large one new — and one git ignores
    write(&dir, "Note.md", "# Note\n\nPears are ripe in autumn.\n");
    write(&dir, "New.md", "# New\n\nA note on quinces.\n");
    write(
        &dir,
        "Large.md",
        &"A long line about apples, again and again.\n".repeat(2000),
    );
    write(&dir, "Secret.md", "IGNORED-S3NTINEL\n");
    agent_at(&mut app, &stub);
    app.read(&dir);
    let told = |app: &App| app.core.git_suggestion().cloned().unwrap_or_default();
    let asked = |stub: &Stub| stub.asked().len();
    // the changes are said, and the agent has answered or was not asked
    let settled =
        |app: &mut App| app.until(|app| app.core.git_suggestion().is_some_and(|told| !told.asking));

    // not asked for: nothing is sent
    app.frame();
    assert!(told(&app) == Default::default() && asked(&stub) == 0);

    assert_eq!(app.run(Command::GitSuggest), [""; 0]);
    assert!(told(&app).asking);
    settled(&mut app);
    assert_eq!(
        told(&app).text.map(|(_, text)| text).as_deref(),
        Some("Add notes on pears"),
        "one line, without its quotes and its period"
    );
    let sent = stub.asked()[0].body.to_string();
    for part in [
        "first line of a git commit message",
        "M Note.md",
        "A New.md",
        "A Large.md",
        "+Pears are ripe in autumn.",
        "+A note on quinces.",
        "Add the plan for the orchard",
        "Start the vault",
        "(cut)",
    ] {
        assert!(sent.contains(part), "{part}: {sent}");
    }
    assert!(
        !sent.contains("S3NTINEL") && !sent.contains("Secret.md") && !sent.contains("\"tools\""),
        "{sent}"
    );
    assert!(
        sent.len() < crate::suggest::BUDGET + 4000,
        "a large change is cut: {} characters were sent",
        sent.len()
    );
    assert!(
        app.core.agent.as_ref().unwrap().transcript().is_none(),
        "nothing of it is in the agent's session"
    );

    // other changes, read: nothing is asked unasked — and asked again by the command
    write(
        &dir,
        "Note.md",
        "# Note\n\nPears are ripe in autumn, and so are quinces.\n",
    );
    app.reread();
    app.frame();
    assert_eq!(asked(&stub), 1);
    app.run(Command::GitSuggest);
    settled(&mut app);
    assert_eq!(
        (asked(&stub), told(&app).text),
        (2, Some((2, "Rewrite the note on pears".to_string())))
    );
    assert!(
        stub.asked()[1]
            .body
            .to_string()
            .contains("and so are quinces")
    );

    // a merge has git's message: nothing is asked
    std::fs::write(
        dir.join(".git/MERGE_HEAD"),
        format!("{}\n", repo.head().unwrap().target().unwrap()),
    )
    .unwrap();
    write(&dir, "Note.md", "# Note\n\nOther again.\n");
    assert!(app.reread().repo().unwrap().merging);
    app.run(Command::GitSuggest);
    settled(&mut app);
    assert!(!told(&app).asking && asked(&stub) == 2);
    std::fs::remove_file(dir.join(".git/MERGE_HEAD")).unwrap();
    app.reread();

    // the model fails: silent, and nothing is told
    app.run(Command::GitSuggest);
    let mut said = vec![];
    while app.core.git_suggestion().is_some_and(|told| told.asking) {
        said.extend(app.said());
    }
    assert_eq!(
        (asked(&stub), told(&app).text, said),
        (3, None, Vec::<String>::new())
    );
    // nobody to ask: said so, quietly, and nothing is sent
    notes_agent::agent_mut(&mut app.core)
        .unwrap()
        .configure(notes_agent::Endpoint::default(), String::new());
    write(&dir, "Note.md", "# Note\n\nAnd once more.\n");
    app.reread();
    app.run(Command::GitSuggest);
    settled(&mut app);
    assert!(told(&app).no_agent && asked(&stub) == 3);
}

/// Nothing is read through a link on the way to a file: a folder of the vault that was
/// put aside for a link to a folder elsewhere, after the status listed a file below it,
/// tells nothing of what is there — not in a diff tab, and not to the agent.
#[cfg(unix)]
#[test]
fn a_folder_that_became_a_link_shows_nothing_from_outside() {
    use notes_agent::stub::{Reply, Stub, openai};
    use notes_core::command::Command;
    let stub = Stub::start(vec![Reply::Json(200, openai::whole("Change the note"))]);
    let mut app = App::new("suggest-link");
    let dir = app.vault("V");
    let repo = app.init("V");
    known(&repo);
    write(&dir, "Sub/Kept.md", "# Kept\n\nas it was committed\n");
    commit_with(&repo, "Start", 1);
    write(&dir, "Sub/Kept.md", "# Kept\n\nchanged inside\n");
    write(&dir, "Note.md", "# Note\n\nchanged words\n");
    write(&dir, "Sub/New.md", "# New\n\ninside words\n");
    let outside = app.root.join("Outside");
    write(&outside, "New.md", "OUTSIDE-S3NTINEL\n");
    write(&outside, "Kept.md", "OUTSIDE-S3NTINEL of a file git has\n");
    agent_at(&mut app, &stub);
    let listed = app.read(&dir);
    assert!(
        listed
            .repo()
            .unwrap()
            .changes
            .files()
            .iter()
            .any(|change| change.rel == Path::new("Sub/New.md")),
        "{listed:?}"
    );
    assert!(format!("{:?}", app.diff("Sub/New.md", None)).contains("inside words"));
    // the folder is another's now, and nothing told the app
    std::fs::rename(dir.join("Sub"), app.root.join("Sub-aside")).unwrap();
    std::os::unix::fs::symlink(&outside, dir.join("Sub")).unwrap();
    assert_eq!(
        std::fs::read_to_string(dir.join("Sub/New.md")).unwrap(),
        "OUTSIDE-S3NTINEL\n"
    );
    let shown = format!(
        "{:?} {:?}",
        app.diff("Sub/New.md", None),
        app.diff("Sub/Kept.md", None)
    );
    assert!(!shown.contains("S3NTINEL"), "{shown}");
    app.run(Command::GitSuggest);
    app.until(|app| {
        app.core
            .git_suggestion()
            .is_some_and(|told| told.text.is_some())
    });
    let sent = stub.asked()[0].body.to_string();
    assert!(
        sent.contains("+changed words")
            && sent.contains("A Sub/New.md")
            && sent.contains("M Sub/Kept.md")
            && !sent.contains("S3NTINEL"),
        "{sent}"
    );
}

/// Many changed files: the first of them share what is sent, each with enough of it to
/// say something, and the others are told by their names.
#[test]
fn many_changed_files_share_what_is_sent_of_them() {
    let mut app = App::new("suggest-many");
    let dir = app.vault("V");
    let repo = app.init("V");
    known(&repo);
    commit(&repo);
    for n in 0..31 {
        write(
            &dir,
            &format!("F{n:02}.md"),
            &format!("words of the file {n:02}\n"),
        );
    }
    let files = app.read(&dir).repo().unwrap().changes.files().to_vec();
    assert_eq!(files.len(), 31);
    let prompt = crate::suggest::describe(&dir, Path::new(""), &files).unwrap();
    assert!(
        prompt.contains("+words of the file 00")
            && prompt.contains("+words of the file 29")
            && prompt.contains("A F30.md")
            && !prompt.contains("+words of the file 30"),
        "{prompt}"
    );
}

/// What the model is told of how commits read here is the vault's own: in a larger
/// repository, the first lines of commits that changed nothing in the vault are not sent.
/// The agent that is getting ready (its key is being read) is asked once it is.
#[test]
fn a_suggestion_tells_nothing_of_what_is_beside_the_vault() {
    use notes_agent::stub::{Reply, Stub, openai};
    use notes_core::command::Command;
    let stub = Stub::start(vec![Reply::Json(
        200,
        openai::whole("Add words to the note"),
    )]);
    let mut app = App::new("suggest-beside");
    let dir = app.vault("Work/V");
    let work = app.root.join("Work");
    let repo = app.init("Work");
    known(&repo);
    commit_with(&repo, "Start the vault's notes", 1);
    write(&work, "Other/Plan.md", "# A plan of another project\n");
    commit_with(&repo, "SIBLING-ONLY: plan the other project", 2);
    write(&dir, "Note.md", "# Note\n\nwords\n");
    commit_with(&repo, "Add words to the vault's note", 3);
    write(
        &work,
        "Other/Plan.md",
        "# A plan of another project, changed\n",
    );
    commit_with(&repo, "SIBLING-ONLY: change the plan", 4);
    write(&dir, "Note.md", "# Note\n\nmore words\n");
    write(
        &work,
        "Other/Plan.md",
        "# Not committed, and not the vault's\n",
    );
    agent_at(&mut app, &stub);
    app.read(&dir);

    // the agent's key is being read: not asked yet — and asked once it is there
    let key = notes_agent::hold_key(&mut app.core);
    app.run(Command::GitSuggest);
    app.until(|app| app.git().suggest.described.is_some());
    let waits = app.core.git_suggestion().cloned().unwrap();
    assert!(waits.asking && !waits.no_agent && stub.asked().is_empty());
    key.send(Ok(notes_agent::key::Loaded {
        key: Some("sk-test".into()),
        place: notes_agent::key::Place::System,
        moved: false,
    }))
    .unwrap();
    // (the frame that has the key asks; the answer wakes the app)
    for _ in 0..2 {
        app.frame();
    }
    app.until(|app| {
        app.core
            .git_suggestion()
            .is_some_and(|told| told.text.is_some())
    });
    let sent = stub.asked()[0].body.to_string();
    assert!(
        sent.contains("Add words to the vault's note")
            && sent.contains("Start the vault's notes")
            && sent.contains("+more words"),
        "{sent}"
    );
    assert!(
        !sent.contains("SIBLING-ONLY")
            && !sent.contains("another project")
            && !sent.contains("Other/Plan.md"),
        "{sent}"
    );
}

/// What is incoming of `repo`, each file by its path, its letter, and whether it clashes.
fn incoming(repo: &Repo) -> Vec<(PathBuf, char, bool)> {
    repo.incoming
        .files()
        .iter()
        .map(|file| (file.rel.clone(), file.kind.letter(), file.clash))
        .collect()
}

/// The repository of the vault in `dir` as it is read now, on this thread.
fn read_now(dir: &Path) -> Repo {
    crate::repo::state(&notes_core::vaults::real(dir).unwrap())
        .state
        .repo()
        .expect("a repository")
        .clone()
}

/// How often what is incoming was compared on this thread (`crate::repo::DIFFED`).
fn diffed() -> usize {
    crate::repo::DIFFED.with(std::cell::Cell::get)
}

/// What a pull would bring is told of the files of the vault, each marked where it is
/// changed here too: not committed (also a file the remote adds or deletes), or in a commit
/// that is not pushed. Nothing where the upstream has nothing the branch has not. The two
/// comparisons are made once for the same commits, however often the status is read.
#[test]
fn what_is_incoming_is_told_with_what_clashes() {
    let app = App::new("incoming");
    let dir = app.vault("V");
    let repo = app.init("V");
    for name in ["Mine", "Ours", "Theirs", "Gone"] {
        write(&dir, &format!("{name}.md"), "# Base\n");
    }
    let first = commit(&repo);
    let changed = Some("theirs\n");
    fetched(
        &repo,
        theirs(
            &repo,
            first,
            &[
                ("Mine.md", changed),
                ("Ours.md", changed),
                ("Theirs.md", changed),
                ("Gone.md", None),
                ("New.md", changed),
                ("Sub/Deep.md", changed),
            ],
        ),
    );
    let all = |clashes: [bool; 6]| -> Vec<(PathBuf, char, bool)> {
        let files = [
            ("Gone.md", 'D'),
            ("Mine.md", 'M'),
            ("New.md", 'A'),
            ("Ours.md", 'M'),
            ("Sub/Deep.md", 'A'),
            ("Theirs.md", 'M'),
        ];
        files
            .into_iter()
            .zip(clashes)
            .map(|((rel, letter), clash)| (PathBuf::from(rel), letter, clash))
            .collect()
    };

    // nothing changed here: all of it comes, and nothing clashes
    let before = diffed();
    let read = read_now(&dir);
    assert_eq!(
        (incoming(&read), apart(&read.upstream)),
        (all([false; 6]), Some(("origin/trunk", 0, 1)))
    );
    assert!(
        read.incoming.within(Path::new("Sub"))
            && !read.incoming.clash_within(Path::new(""))
            && read.incoming.kind(Path::new("Sub/Deep.md")) == Some(notes_core::git::Coming::Added)
    );
    assert_eq!(
        (incoming(&read_now(&dir)), diffed() - before),
        (all([false; 6]), 1),
        "read again: compared once"
    );

    // a commit that is not pushed, and changes that are not committed
    write(&dir, "Ours.md", "# Ours\n");
    commit(&repo);
    let read = read_now(&dir);
    assert_eq!(
        (incoming(&read), apart(&read.upstream), diffed() - before),
        (
            all([false, false, false, true, false, false]),
            Some(("origin/trunk", 1, 1)),
            2
        )
    );
    for (rel, text) in [
        ("Mine.md", "# Mine\n"),
        ("Gone.md", "# Kept\n"),
        ("New.md", "# Mine too\n"),
    ] {
        write(&dir, rel, text);
    }
    let read = read_now(&dir);
    assert_eq!(
        (incoming(&read), read.incoming.clashes(), diffed() - before),
        (all([true, true, true, true, false, false]), 4, 2),
        "the commits are the same: not compared again"
    );

    // the upstream has nothing new: nothing comes
    fetched(&repo, repo.head().unwrap().target().unwrap());
    let read = read_now(&dir);
    assert!(
        read.incoming.is_empty() && diffed() - before == 2,
        "{:?}",
        read.incoming
    );
}

/// Of a vault that is a folder of a larger repository, what is incoming is told of the
/// files below that folder alone, by their paths in the vault — also what clashes.
#[test]
fn what_is_incoming_is_told_of_the_vaults_folder_alone() {
    let app = App::new("incoming-folder");
    let dir = app.vault("Work/V");
    let work = app.root.join("Work");
    let repo = app.init("Work");
    write(&work, "Outside.md", "base\n");
    write(&work, "Vault.md", "base\n");
    let first = commit(&repo);
    let changed = Some("theirs\n");
    fetched(
        &repo,
        theirs(
            &repo,
            first,
            &[
                ("Outside.md", changed),
                ("Vault.md", changed),
                ("V/Note.md", changed),
                ("V/Sub/New.md", changed),
            ],
        ),
    );
    // a commit here that is not pushed: of a file outside, and of one in the vault
    write(&work, "Outside.md", "ours\n");
    write(&dir, "Sub/New.md", "ours\n");
    commit(&repo);
    let expect = |note: bool| {
        vec![
            (PathBuf::from("Note.md"), 'M', note),
            (PathBuf::from("Sub/New.md"), 'A', true),
        ]
    };
    assert_eq!(incoming(&read_now(&dir)), expect(false));
    write(&dir, "Note.md", "# Note\n\nours\n");
    assert_eq!(incoming(&read_now(&dir)), expect(true));
}

/// What a pull would bring to a file (`Repo::incoming_rev`) is told from where the branch
/// and its upstream last met to the upstream's tip, of the file as the repository has it —
/// here in a vault below a larger repository: a file the remote changed against that, one
/// it adds all new, one it deletes all taken out. What is changed here, committed or not,
/// does not come into it. It follows the repository: read again once the upstream moved
/// on, and nothing once nothing waits (pulled).
#[test]
fn what_a_pull_would_bring_to_a_file_is_told_from_where_the_branch_last_met_it() {
    use notes_core::git::INCOMING;
    let mut app = App::new("diff-incoming");
    let dir = app.vault("Work/V");
    let work = app.root.join("Work");
    let repo = app.init("Work");
    write(&dir, "Note.md", "one\ntwo\n");
    write(&dir, "Gone.md", "a\nb\n");
    write(&work, "Outside.md", "base\n");
    let first = commit(&repo);
    let second = theirs(
        &repo,
        first,
        &[
            ("V/Note.md", Some("one\ntwo, theirs\n")),
            ("V/Gone.md", None),
            ("V/New.md", Some("new\n")),
            ("Outside.md", Some("theirs\n")),
        ],
    );
    fetched(&repo, second);
    write(&dir, "Note.md", "one, ours\ntwo\n");
    commit(&repo);
    write(&dir, "Note.md", "one, ours\ntwo\nthree\n");
    app.read(&dir);
    assert_eq!(
        app.state()
            .repo()
            .and_then(notes_core::git::Repo::incoming_rev)
            .as_deref(),
        Some(INCOMING),
        "commits wait"
    );
    let rev = Some(INCOMING);
    assert_eq!(
        rows(&app.diff("Note.md", rev)),
        [
            "@@ -1,2 +1,2 @@",
            " 1/1 one",
            "-2/- two",
            "+-/2 two, theirs"
        ]
    );
    let (new, gone) = (app.diff("New.md", rev), app.diff("Gone.md", rev));
    assert_eq!(
        (rows(&new), new.kind),
        (
            vec!["@@ -0,0 +1 @@".to_string(), "+-/1 new".to_string()],
            Some(Kind::Added)
        )
    );
    assert_eq!(
        (rows(&gone), gone.kind),
        (
            vec![
                "@@ -1,2 +0,0 @@".to_string(),
                "-1/- a".to_string(),
                "-2/- b".to_string()
            ],
            Some(Kind::Deleted)
        )
    );
    assert!(app.diff("Outside.md", rev).is_empty(), "not of the vault");

    // the upstream moves on: what was read is of before, and read again it is of now
    let third = theirs(
        &repo,
        second,
        &[("V/Note.md", Some("one\ntwo, theirs again\n"))],
    );
    fetched(&repo, third);
    app.refresh();
    app.settle();
    assert!(app.held("Note.md", rev).stale && app.core.git_diff_due(Path::new("Note.md"), rev));
    assert_eq!(
        rows(&app.diff("Note.md", rev)),
        [
            "@@ -1,2 +1,2 @@",
            " 1/1 one",
            "-2/- two",
            "+-/2 two, theirs again"
        ]
    );

    // pulled: nothing waits, and nothing is told
    repo.reset(
        &repo.find_object(third, None).unwrap(),
        git2::ResetType::Hard,
        None,
    )
    .unwrap();
    app.refresh();
    app.settle();
    assert!(
        app.held("Note.md", rev).stale
            && app
                .state()
                .repo()
                .is_some_and(|repo| repo.incoming_rev().is_none())
    );
    let left = app.diff("Note.md", rev);
    assert!(
        left.is_empty() && left.note() == Some("No changes."),
        "{left:?}"
    );
}

/// A vault in the folder `rel` whose branch follows `trunk` of a remote of the test's own,
/// to which somebody else pushed a commit with `files` since: (its folder, its repository,
/// the remote). Nobody is known to make its commits.
fn behind(
    app: &App,
    rel: &str,
    files: &[(&str, Option<&str>)],
) -> (PathBuf, Repository, Repository) {
    let dir = app.vault(rel);
    let repo = app.init(rel);
    commit(&repo);
    let bare = remote(app, &repo, &format!("{rel}.git"));
    repo.find_remote("origin")
        .unwrap()
        .push(&["refs/heads/trunk:refs/heads/trunk"], None)
        .unwrap();
    repo.find_branch("trunk", git2::BranchType::Local)
        .unwrap()
        .set_upstream(Some("origin/trunk"))
        .unwrap();
    pushed_by_another(&bare, files);
    (dir, repo, bare)
}

/// What of `fx` announces what waits to be pulled.
fn announced(fx: &[Effect]) -> Vec<&Effect> {
    fx.iter()
        .filter(|e| matches!(e, Effect::GitIncoming { .. }))
        .collect()
}

/// The longest wait `fx` asks the frontend for (the checks' are of minutes, any other of
/// seconds).
fn longest_wait(fx: &[Effect]) -> Option<Duration> {
    fx.iter()
        .filter_map(|e| {
            if let Effect::WakeAfter(wait) = e {
                Some(*wait)
            } else {
                None
            }
        })
        .max()
}

/// Whether `fx` tells the user of a problem: a message, or a dialog.
fn tells_a_problem(fx: &[Effect]) -> bool {
    fx.iter()
        .any(|e| matches!(e, Effect::Error { .. } | Effect::GitProblem { .. }))
}

impl App {
    /// Frames, each when the app was woken, until `there`: what they asked of the frontend.
    fn gather(&mut self, there: impl Fn(&mut App) -> bool) -> Vec<Effect> {
        let mut fx = vec![];
        // (a frame first, unwoken, as `until` takes one)
        if !there(self) {
            fx.extend(self.frame_at(Instant::now()));
        }
        while !there(self) {
            fx.extend(self.woken_frame(Instant::now(), &mut ()));
        }
        self.unclaimed = 0;
        fx
    }

    /// The check of the remote that runs ends, and the repository is read again after it
    /// (what announces it is taken in): what the frames asked of the frontend meanwhile.
    /// (A frame the app was woken for can have taken in its end already: what announces it
    /// is not.)
    fn checked(&mut self) -> Vec<Effect> {
        let checking = self.core.git_sync().checking;
        let git = self.git();
        assert!(
            checking || git.checks.running.is_some() || git.checks.announce.is_some(),
            "a check runs"
        );
        self.gather(|app| !app.core.git_sync().checking && app.git().checks.announce.is_none())
    }

    /// The open vault is switched for the one in `dir`, as a frontend switches vaults, and
    /// its folder looked at.
    fn switch(&mut self, dir: &Path) {
        let (opened, _) = self.core.switch_vault(dir.to_path_buf(), &mut ());
        assert!(
            opened && *self.state() == State::Unknown,
            "nothing of the last vault is told"
        );
        self.frame();
        self.gather(|app| *app.state() != State::Unknown);
    }
}

/// The remote is checked by itself once a vault is opened, and then every
/// `git_fetch_minutes` after the end of the last fetch. Nothing of it is told as being
/// done, and nothing it comes to is an outcome. What waits to be pulled is announced after
/// the first check of a visit — again with every visit, also after a switch to another
/// vault and back —, and after every check the user asks for; not after the periodic ones.
#[test]
fn the_remote_is_checked_by_itself_and_what_waits_is_announced() {
    use notes_core::command::Command;
    use notes_core::git::{Doing, Outcome};
    crate::test_hooks::CHECKS.set(true);
    let mut app = App::new("checks");
    let (dir, _repo, _bare) = behind(
        &app,
        "V",
        &[
            ("Note.md", Some("# Note\n\ntheirs\n")),
            ("New.md", Some("# New\n")),
        ],
    );
    write(&dir, "Note.md", "# Note\n\nmine\n");
    app.read(&dir);
    // the startup check
    assert!(app.core.git_sync().checking && app.core.git_sync().checked.is_none());
    assert!(
        app.core.git_doing().is_none()
            && app.core.git_progress().is_none()
            && app.core.git_outcome().is_none()
    );
    let fx = app.checked();
    let incoming = Effect::GitIncoming {
        commits: 1,
        files: 2,
        clashes: 1,
        upstream: "origin/trunk".into(),
    };
    assert_eq!(announced(&fx), [&incoming]);
    assert!(app.core.git_sync().checked.is_some() && app.core.git_sync().failed.is_none());
    assert!(
        app.core.git_doing().is_none() && app.core.git_outcome().is_none() && !tells_a_problem(&fx)
    );
    assert_eq!(
        apart(&app.state().repo().unwrap().upstream),
        Some(("origin/trunk", 0, 1))
    );
    // another reading announces nothing
    app.refresh();
    let before = app.git().readings;
    assert_eq!(
        announced(&app.gather(|app| app.git().readings > before)),
        [&incoming; 0]
    );

    // the next check comes `git_fetch_minutes` after the last fetch, the user's too: the
    // frontend is woken for it. What the user did stays what is told as done.
    assert_eq!(
        app.remotely(Command::GitFetch, Doing::Fetch),
        Outcome::Fetched
    );
    let done = app.core.git_outcome().cloned();
    let every = app.core.stored.git_fetch_every();
    let now = Instant::now();
    let wait = longest_wait(&app.frame_at(now)).expect("a wake for the next check");
    assert!(
        wait <= every && wait > every - Duration::from_secs(60),
        "{wait:?}"
    );
    app.frame_at(now + wait - Duration::from_secs(1));
    assert!(!app.core.git_sync().checking, "not before");
    app.frame_at(now + wait);
    assert!(app.core.git_sync().checking && app.core.git_doing().is_none());
    let fx = app.checked();
    assert_eq!(
        announced(&fx),
        [&incoming; 0],
        "a periodic check announces nothing"
    );
    assert_eq!(app.core.git_outcome().cloned(), done);

    // one the user asks for announces, whatever was announced before
    assert_eq!(app.run(Command::GitCheck), [""; 0]);
    app.frame();
    assert!(app.core.git_sync().checking && app.core.git_doing().is_none());
    assert_eq!(announced(&app.checked()), [&incoming]);

    // a visit of another vault, and again of this one: each announces
    let (other, _, _) = behind(&app, "W", &[("Other.md", Some("# Other\n"))]);
    app.switch(&other);
    assert_eq!(
        announced(&app.checked()),
        [&Effect::GitIncoming {
            commits: 1,
            files: 1,
            clashes: 0,
            upstream: "origin/trunk".into()
        }]
    );
    app.switch(&dir);
    assert_eq!(announced(&app.checked()), [&incoming], "a visit of its own");
}

/// While a check of the remote runs, a fetch the user asks for takes it over: told as being
/// done, and ended as the user's fetch. Anything else they ask for that changes the
/// repository gives the check up and is done once it has stopped — told as being done
/// meanwhile. A switch to another vault leaves the check that runs behind.
#[test]
fn a_check_is_taken_over_by_a_fetch_and_waited_for_by_a_commit() {
    use notes_core::command::Command;
    use notes_core::git::{Doing, Outcome};
    crate::test_hooks::CHECKS.set(true);
    let mut app = App::new("check-over");
    let (dir, repo, _bare) = behind(&app, "V", &[("Theirs.md", Some("# Theirs\n"))]);
    known(&repo);
    let incoming = Effect::GitIncoming {
        commits: 1,
        files: 1,
        clashes: 0,
        upstream: "origin/trunk".into(),
    };
    let (reached, go) = held_at(&dir, "fetch");
    app.read(&dir);
    reached.recv().unwrap();
    assert!(app.core.git_sync().checking && app.core.git_doing().is_none());

    // the user's fetch: the check goes on as that, and is told as it ends
    assert_eq!(app.run(Command::GitFetch), [""; 0]);
    assert_eq!(
        (app.core.git_doing(), app.core.git_sync().checking),
        (Some(Doing::Fetch), false)
    );
    assert!(app.core.git_progress().is_some());
    go.send(()).unwrap();
    let before = app.git().readings;
    let fx = app.gather(|app| app.core.git_doing().is_none() && app.git().readings > before);
    assert_eq!(app.outcome(), Outcome::Fetched);
    assert!(
        app.core.git_sync().checked.is_some() && announced(&fx) == [&incoming],
        "{fx:?}"
    );

    // a commit while a check runs: the check is given up, and the commit made after it
    write(&dir, "Mine.md", "# Mine\n");
    app.reread();
    let (reached, go) = held_at(&dir, "fetch");
    assert_eq!(app.run(Command::GitCheck), [""; 0]);
    app.frame();
    reached.recv().unwrap();
    assert_eq!(app.commit("Mine"), [""; 0]);
    assert_eq!(
        app.core.git_doing(),
        Some(Doing::Commit),
        "told as being done while it waits"
    );
    go.send(()).unwrap();
    // (and the check that was asked for comes after it, where it was given up before it ended)
    let fx = app.gather(|app| {
        let git = app.git();
        git.change.doing.is_none()
            && git.change.deferred.is_none()
            && git.checks.want.is_none()
            && git.checks.running.is_none()
            && git.checks.announce.is_none()
    });
    assert!(
        matches!(app.outcome(), Outcome::Committed { .. }),
        "{:?}",
        app.outcome()
    );
    assert_eq!(
        repo.head().unwrap().peel_to_commit().unwrap().summary(),
        Ok(Some("Mine"))
    );
    assert!(
        announced(&fx) == [&incoming] && !tells_a_problem(&fx),
        "{fx:?}"
    );

    // a switch while a check runs: what it comes to is told of nothing
    let (other, _, _) = behind(&app, "W", &[("Other.md", Some("# Other\n"))]);
    let (reached, go) = held_at(&dir, "fetch");
    assert_eq!(app.run(Command::GitCheck), [""; 0]);
    app.frame();
    reached.recv().unwrap();
    app.switch(&other);
    assert_eq!(announced(&app.checked()).len(), 1);
    let sync = app.core.git_sync().clone();
    go.send(()).unwrap();
    app.settle();
    assert!(
        *app.core.git_sync() == sync
            && app.core.git_doing().is_none()
            && app.core.git_outcome().is_none()
    );
}

/// A check of the remote that fails opens nothing: no outcome, nothing told as being done,
/// no message — it is told in how the remote is checked alone (`Sync`), and the next one
/// waits twice as long after each that failed, up to an hour. One that goes well waits as
/// long as ever again.
#[test]
fn a_check_that_fails_opens_nothing_and_backs_off() {
    crate::test_hooks::CHECKS.set(true);
    let mut app = App::new("check-fails");
    let dir = app.vault("V");
    let repo = app.init("V");
    commit(&repo);
    let nowhere = app.root.join("Nowhere.git");
    crate::test_hooks::remote_url(&dir, &crate::test_hooks::local_address(&nowhere));
    app.read(&dir);
    let every = app.core.stored.git_fetch_every();
    for failed in 1..=5u32 {
        let fx = app.checked();
        assert!(!tells_a_problem(&fx) && announced(&fx).is_empty(), "{fx:?}");
        assert!(app.core.git_sync().failed.is_some() && app.core.git_sync().checked.is_none());
        assert!(app.core.git_doing().is_none() && app.core.git_outcome().is_none());
        let now = Instant::now();
        let wait = longest_wait(&app.frame_at(now)).expect("a wake for the next check");
        let longer = (every * 2u32.pow(failed)).min(Duration::from_secs(3600));
        assert!(
            wait <= longer && wait > longer - Duration::from_secs(60),
            "{wait:?} after {failed}"
        );
        app.frame_at(now + wait - Duration::from_secs(1));
        assert!(!app.core.git_sync().checking, "not before");
        // (the remote is there for the last one)
        if failed == 5 {
            Repository::init_bare(&nowhere).unwrap();
        }
        app.frame_at(now + wait);
    }
    app.checked();
    assert!(app.core.git_sync().failed.is_none() && app.core.git_sync().checked.is_some());
    let wait = longest_wait(&app.frame_at(Instant::now())).expect("a wake for the next check");
    assert!(
        wait <= every && wait > every - Duration::from_secs(60),
        "{wait:?}"
    );
}

/// A check the remote asks a sign-in for asks nobody: no outcome, so no dialog. No check is
/// begun again until the user signs in — which fetches, and the checks go on from there.
#[test]
fn a_check_the_remote_asks_a_sign_in_for_asks_nobody() {
    use notes_core::git::{Outcome, Problem};
    crate::test_hooks::CHECKS.set(true);
    let mut app = App::new("check-unsigned");
    let (_dir, _repo, server, host) = signed(&mut app, "s3cret-t0ken");
    let fx = app.checked();
    assert!(
        !tells_a_problem(&fx) && app.core.git_outcome().is_none() && app.core.git_doing().is_none(),
        "{fx:?}"
    );
    assert_eq!(
        app.core.git_sync().failed,
        Some(Problem::NeedsAuth {
            host: host.clone(),
            rejected: false
        })
    );
    let asked = server.asked().0;
    for hours in [1, 3] {
        app.frame_at(Instant::now() + Duration::from_secs(3600 * hours));
        assert!(!app.core.git_sync().checking && app.core.git_doing().is_none());
    }
    assert_eq!(
        server.asked().0,
        asked,
        "nothing more was asked of the remote"
    );
    assert_eq!(app.sign_in("ann", "s3cret-t0ken"), Outcome::Fetched);
    assert!(app.core.git_sync().failed.is_none() && app.core.git_sync().checked.is_some());
    let every = app.core.stored.git_fetch_every();
    let wait = longest_wait(&app.frame_at(Instant::now())).expect("a wake for the next check");
    assert!(
        !app.core.git_sync().checking && wait <= every && wait > every - Duration::from_secs(60),
        "{wait:?}"
    );
}

/// A merge that waits for who makes its commit is not held up by the checks of the remote,
/// nor changed by them: none is begun while it waits — neither one that is due nor one
/// the user asks for —, and once who makes it is said, it merges what it was asked to
/// merge. The check that was asked for comes after it, and brings what was pushed since.
#[test]
fn a_waiting_merge_merges_what_it_was_asked_for_whatever_is_checked() {
    use notes_core::command::Command;
    use notes_core::git::{Doing, Outcome};
    crate::test_hooks::CHECKS.set(true);
    let mut app = App::new("check-merge");
    let (dir, repo, bare) = behind(&app, "V", &[("Theirs.md", Some("# Theirs\n"))]);
    write(&dir, "Ours.md", "# Ours\n");
    let ours = commit(&repo);
    app.read(&dir);
    app.checked();
    let their = repo.refname_to_id("refs/remotes/origin/trunk").unwrap();
    assert_eq!(
        app.merged(),
        Outcome::NeedsIdentity {
            name: String::new(),
            email: String::new()
        }
    );
    // somebody pushes again; no check is begun while the merge waits, however late it is,
    // nor where the user asks for one
    pushed_by_another(&bare, &[("Newer.md", Some("# Newer\n"))]);
    app.frame_at(Instant::now() + Duration::from_secs(3 * 3600));
    assert!(!app.core.git_sync().checking && app.git().change.waits.is_some());
    assert_eq!(app.run(Command::GitCheck), [""; 0]);
    app.frame();
    assert!(!app.core.git_sync().checking && app.git().change.waits.is_some());

    app.run(Command::GitIdentity {
        name: "Ann".into(),
        email: "ann@example.invalid".into(),
    });
    assert_eq!(app.core.git_doing(), Some(Doing::Identity));
    app.settle();
    assert_eq!(
        app.core.git_doing(),
        Some(Doing::Merge),
        "and now the merge"
    );
    app.settle();
    let Outcome::Merged { id, .. } = app.outcome() else {
        panic!("{:?}", app.outcome())
    };
    app.settle();
    let made = repo.find_commit(git2::Oid::from_str(&id).unwrap()).unwrap();
    assert_eq!(made.parent_ids().collect::<Vec<_>>(), vec![ours, their]);
    assert!(dir.join("Theirs.md").exists() && !dir.join("Newer.md").exists());
    let fx = app.checked();
    assert_eq!(
        announced(&fx),
        [&Effect::GitIncoming {
            commits: 1,
            files: 1,
            clashes: 0,
            upstream: "origin/trunk".into()
        }]
    );
    assert_eq!(
        repo.refname_to_id("refs/remotes/origin/trunk").unwrap(),
        bare.refname_to_id("refs/heads/trunk").unwrap()
    );
}

/// A reading of the repository that was asked for before a check ended (a save while it
/// ran) knows nothing of what it fetched: it announces nothing, and the one asked for
/// after the check does.
#[test]
fn a_reading_asked_before_a_check_ended_announces_nothing() {
    crate::test_hooks::CHECKS.set(true);
    let mut app = App::new("check-reading");
    let (dir, _repo, _bare) = behind(&app, "V", &[("Theirs.md", Some("# Theirs\n"))]);
    let (fetching, fetch) = held_at(&dir, "fetch");
    app.read(&dir);
    fetching.recv().unwrap();
    // a reading while the check runs, held until the check has ended; and the next one
    let (reading, read) = held_at(&dir, "status");
    app.refresh();
    reading.recv().unwrap();
    // (a hook of the next reading alone: the one that is held does not see it)
    let (rereading, reread) = held_at(&dir, "status");
    fetch.send(()).unwrap();
    let mut fx = app.gather(|app| !app.core.git_sync().checking);
    let before = app.git().readings;
    read.send(()).unwrap();
    rereading.recv().unwrap();
    fx.extend(app.gather(|app| app.git().readings > before));
    assert!(
        announced(&fx).is_empty() && app.git().checks.announce.is_some(),
        "{fx:?}"
    );
    reread.send(()).unwrap();
    let fx = app.gather(|app| app.git().checks.announce.is_none());
    assert_eq!(
        announced(&fx),
        [&Effect::GitIncoming {
            commits: 1,
            files: 1,
            clashes: 0,
            upstream: "origin/trunk".into()
        }]
    );
}

/// What waited for a check saves all that is typed again before it is begun: where that
/// cannot be done (something is being typed meanwhile), it is not done, and that is said.
#[test]
fn what_waited_for_a_check_saves_what_was_typed_meanwhile_first() {
    use notes_core::git::{Doing, Outcome, Problem};
    /// A frontend in which a canvas is being typed into.
    struct Typing;
    impl notes_core::vault::Docs for Typing {
        fn open(&self, _: &Path) -> bool {
            false
        }
        fn text(&self, _: &Path) -> Option<String> {
            None
        }
        fn unsaved(&self, _: &Path) -> bool {
            false
        }
        fn busy(&self, _: &Path) -> bool {
            true
        }
        fn paths(&self) -> Vec<PathBuf> {
            vec!["Plan.canvas".into()]
        }
    }
    crate::test_hooks::CHECKS.set(true);
    let mut app = App::new("check-typed");
    let (dir, repo, _bare) = behind(&app, "V", &[("Theirs.md", Some("# Theirs\n"))]);
    known(&repo);
    write(&dir, "Mine.md", "# Mine\n");
    let before = repo.head().unwrap().target();
    let (reached, go) = held_at(&dir, "fetch");
    app.read(&dir);
    reached.recv().unwrap();
    assert_eq!(app.commit("Mine"), [""; 0]);
    assert_eq!(app.core.git_doing(), Some(Doing::Commit));
    go.send(()).unwrap();
    let mut fx = vec![];
    while app.core.git_doing() == Some(Doing::Commit) {
        fx.extend(app.woken_frame(Instant::now(), &mut Typing));
    }
    assert_eq!(
        app.outcome(),
        Outcome::Failed(Doing::Commit, Problem::Other(String::new()))
    );
    assert!(
        fx.iter()
            .any(|e| matches!(e, Effect::Error { msg, .. } if msg.contains("Plan.canvas"))),
        "{fx:?}"
    );
    assert_eq!(repo.head().unwrap().target(), before, "nothing committed");
}

/// After a check the remote asked a sign-in for, a fetch of the user's that fails for
/// another reason does not let the checks go on; a sign-in does, also one nothing waits
/// for. A periodic check that is not made is due again after the wait, and woken for.
#[test]
fn the_checks_wait_for_a_sign_in_whatever_else_fails() {
    use notes_core::command::Command;
    use notes_core::git::{Doing, Outcome, Problem};
    crate::test_hooks::CHECKS.set(true);
    let mut app = App::new("check-unsigned-offline");
    let (dir, _repo, server, host) = signed(&mut app, "s3cret-t0ken");
    app.checked();
    let unsigned = Some(Problem::NeedsAuth {
        host: host.clone(),
        rejected: false,
    });
    assert_eq!(app.core.git_sync().failed, unsigned);
    // a check the user asks for is made all the same, and asks nobody either
    assert_eq!(app.run(Command::GitCheck), [""; 0]);
    app.frame();
    let fx = app.checked();
    assert!(
        !tells_a_problem(&fx)
            && app.core.git_outcome().is_none()
            && app.core.git_sync().failed == unsigned,
        "{fx:?}"
    );
    // the user fetches, and the remote cannot be reached
    crate::test_hooks::remote_url(
        &dir,
        &crate::test_hooks::local_address(&app.root.join("Nowhere.git")),
    );
    app.not_done(Command::GitFetch, Doing::Fetch);
    crate::test_hooks::remote_url(&dir, &server.url("notes.git"));
    let later = Instant::now() + Duration::from_secs(3 * 3600);
    let wait = longest_wait(&app.frame_at(later)).expect("a wake for the next check");
    assert!(!app.core.git_sync().checking && app.core.git_sync().failed == unsigned);
    // signed in: the next check is made
    assert!(
        matches!(app.sign_in("ann", "s3cret-t0ken"), Outcome::SignedIn { .. }),
        "{:?}",
        app.outcome()
    );
    assert!(app.core.git_sync().failed.is_none());
    app.frame_at(later + wait);
    assert!(app.core.git_sync().checking);
    app.checked();
    assert!(app.core.git_sync().failed.is_none() && app.core.git_sync().checked.is_some());
}

/// A check the user took over with a fetch that fails still announces what is known to
/// wait, with a reading after it.
#[test]
fn a_check_taken_over_by_a_fetch_that_fails_still_announces() {
    use notes_core::command::Command;
    use notes_core::git::{Doing, Outcome};
    crate::test_hooks::CHECKS.set(true);
    let mut app = App::new("check-over-fails");
    let (dir, repo, bare) = behind(&app, "V", &[("Theirs.md", Some("# Theirs\n"))]);
    drop(bare);
    // (what was pushed is known here already)
    repo.find_remote("origin")
        .unwrap()
        .fetch(&["refs/heads/trunk:refs/remotes/origin/trunk"], None, None)
        .unwrap();
    let (reached, go) = held_at(&dir, "fetch");
    app.read(&dir);
    reached.recv().unwrap();
    assert_eq!(app.run(Command::GitFetch), [""; 0]);
    // the remote is gone before it is spoken to
    std::fs::rename(app.root.join("V.git"), app.root.join("Gone.git")).unwrap();
    go.send(()).unwrap();
    let fx =
        app.gather(|app| app.core.git_doing().is_none() && app.git().checks.announce.is_none());
    assert!(
        matches!(app.outcome(), Outcome::Failed(Doing::Fetch, _)),
        "{:?}",
        app.outcome()
    );
    assert_eq!(
        announced(&fx),
        [&Effect::GitIncoming {
            commits: 1,
            files: 1,
            clashes: 0,
            upstream: "origin/trunk".into()
        }]
    );
}

/// A check of the user's that goes well after a check asked for a sign-in (signed in by
/// other means: here in the remote's own address) lets go of that sign-in, and the checks
/// that come by themselves go on.
#[test]
fn a_check_that_goes_well_lets_go_of_the_sign_in_a_check_waited_for() {
    use notes_core::command::Command;
    use notes_core::git::Problem;
    crate::test_hooks::CHECKS.set(true);
    let mut app = App::new("check-signed-elsewhere");
    let (dir, _repo, server, _host) = signed(&mut app, "s3cret-t0ken");
    app.checked();
    assert!(
        matches!(app.core.git_sync().failed, Some(Problem::NeedsAuth { .. }))
            && app.git().change.unsigned.is_some()
    );
    crate::test_hooks::remote_url(
        &dir,
        &server
            .url("notes.git")
            .replacen("http://", "http://ann:s3cret-t0ken@", 1),
    );
    assert_eq!(app.run(Command::GitCheck), [""; 0]);
    app.frame();
    app.checked();
    assert!(app.core.git_sync().failed.is_none() && app.git().change.unsigned.is_none());
    let now = Instant::now();
    let wait = longest_wait(&app.frame_at(now)).expect("a wake for the next check");
    app.frame_at(now + wait);
    assert!(app.core.git_sync().checking, "the next one is made");
}
