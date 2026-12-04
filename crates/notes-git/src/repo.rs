//! What is read of a repository with libgit2. All of it runs on the worker's thread
//! (`crate::work`), and gives plain data of the core (`notes_core::git`).
use git2::{Delta, DiffFindOptions, DiffOptions, ErrorCode, Repository, RepositoryState, Status, StatusEntry, StatusOptions};
use notes_core::git::{Changes, Commit, DIFF_MAX, DiffLine, FileChange, FileDiff, Kind, LOG_PAGE, Problem, Repo, Side, State, Upstream};
use std::collections::HashMap;
use notes_core::vaults::real;
use std::path::{Component, Path, PathBuf};

/// What was read of the repository of a vault.
pub(crate) struct Read {
    pub(crate) state: State,
    /// the folders it keeps what it knows in (its `.git`; for a linked worktree also the
    /// `.git` it shares) where those are not below the vault's: what changes there changes
    /// what is told here, and no watch of the vault sees it
    pub(crate) watch: Vec<PathBuf>,
    /// the commit that is checked out, by its name; none: there is none yet
    pub(crate) head: Option<String>,
}

/// How the repository of the vault in `folder` stands.
pub(crate) fn state(folder: &Path) -> Read {
    // (the vault may be a folder of a larger repository: looked for upwards)
    let repo = match Repository::discover(folder) {
        Ok(repo) => repo,
        Err(e) if e.code() == ErrorCode::NotFound => return Read { state: State::NoRepo, watch: vec![], head: None },
        Err(e) => return Read { state: failed(&e), watch: vec![], head: None },
    };
    let state = read(&repo, folder).unwrap_or_else(|e| failed(&e));
    Read { state, watch: outside(&repo, folder), head: repo.head().ok().and_then(|head| head.target()).map(|id| id.to_string()) }
}

fn failed(e: &git2::Error) -> State {
    State::Failed(Problem::Other(e.message().to_string()))
}

/// The folders of `repo` that are not below `folder`, none of them below another.
fn outside(repo: &Repository, folder: &Path) -> Vec<PathBuf> {
    let Some(folder) = real(folder) else { return vec![] };
    let mut dirs: Vec<PathBuf> = [repo.commondir(), repo.path()].into_iter().filter_map(real).filter(|dir| !dir.starts_with(&folder)).collect();
    dirs.dedup_by(|own, shared| own.starts_with(shared));
    dirs
}

fn read(repo: &Repository, folder: &Path) -> Result<State, git2::Error> {
    // a repository without files of its own (a bare one) holds no vault
    let Some(root) = repo.workdir().and_then(real) else { return Ok(State::NoRepo) };
    let Some(prefix) = real(folder).and_then(|f| f.strip_prefix(&root).map(Path::to_path_buf).ok()) else { return Ok(State::NoRepo) };
    // (`HEAD` names a branch also where that has no commit yet, which `Repository::head` refuses)
    let head = repo.find_reference("HEAD")?;
    // (as bytes: git takes a branch name that is no UTF-8, shown with what cannot be read replaced)
    let branch = head.symbolic_target_bytes().and_then(|to| to.strip_prefix(b"refs/heads/")).map(|name| String::from_utf8_lossy(name).into_owned());
    let upstream = head.symbolic_target_bytes().and_then(|local| upstream(repo, local));
    let merging = repo.state() == RepositoryState::Merge;
    let changes = changes(repo, &root, &prefix)?;
    Ok(State::Repo(Repo { root, prefix, branch, upstream, merging, changes }))
}

/// The branch of a remote that the branch `local` (`refs/heads/…`) follows, and how far the
/// two are apart. None where it follows none, or one of which nothing was fetched yet.
fn upstream(repo: &Repository, local: &[u8]) -> Option<Upstream> {
    let local = std::str::from_utf8(local).ok()?;
    let name = repo.branch_upstream_name(local).ok()?;
    let name = std::str::from_utf8(&name).ok()?;
    let (ahead, behind) = repo.graph_ahead_behind(repo.refname_to_id(local).ok()?, repo.refname_to_id(name).ok()?).ok()?;
    Some(Upstream { name: name.strip_prefix("refs/remotes/").unwrap_or(name).to_string(), ahead, behind })
}

/// The files below `prefix` of the worktree in `root` that are not as the commit checked
/// out holds them, by their paths below it, each as the one change the next commit records,
/// which takes all there is (G8): the file as it is now against that commit. Ignored files
/// are none of them; a folder git knows nothing of is told file by file.
///
/// Git tells this in two steps: the commit against the index (what is staged), and the index
/// against the worktree. The second is cheap — the index knows the files it has seen by
/// their time and length, and none of those is read — and where nothing is staged it is the
/// whole answer, which is how the app leaves a repository. Where something is staged, the
/// two steps do not add up (the second may undo the first, or go on from it), and the files
/// git named in either are compared with the commit itself (`net`). That reads those files,
/// and none of the others: all of the worktree against the commit would be one rule for
/// both cases, and reads every file of the vault each time (a second for a gigabyte).
fn changes(repo: &Repository, root: &Path, prefix: &Path) -> Result<Changes, git2::Error> {
    let mut options = StatusOptions::new();
    // (the index is read and never written: a reading changes nothing below `.git`, so it
    // is no change that asks for another reading. Submodules are left out, G2: the commit
    // of all of the vault, G8, must leave them alone as well, so that the two agree)
    options.include_untracked(true).recurse_untracked_dirs(true).include_ignored(false).exclude_submodules(true).renames_index_to_workdir(true).update_index(false);
    // Git is asked for the vault's folder alone where its name is spelled in one way but
    // for large and small letters, which git tells apart as the file system does (the
    // folder as it is spelled, not as a pattern; git's paths have `/` on every system). A
    // name with other letters git may hold in another spelling than the folder has
    // (`held`): all is asked for then, and what is outside is left out below, as it is in
    // any case.
    let below: Option<Vec<_>> = prefix.components().map(|c| if let Component::Normal(part) = c { part.to_str().filter(|part| part.is_ascii()) } else { None }).collect();
    if let Some(below) = below.filter(|below| !below.is_empty()) {
        options.pathspec(below.join("/")).disable_pathspec_match(true);
    }
    let statuses = repo.statuses(Some(&mut options))?;
    let staged = Status::INDEX_NEW | Status::INDEX_MODIFIED | Status::INDEX_DELETED | Status::INDEX_RENAMED | Status::INDEX_TYPECHANGE;
    // by the paths git has for them; of two for one path the first stands (`Changes::new`):
    // that a file conflicts is said by the index alone
    let mut told: Vec<(PathBuf, Kind)> = statuses.iter().filter(|entry| entry.status().contains(Status::CONFLICTED)).filter_map(|entry| Some((now(&entry)?.to_path_buf(), Kind::Conflicted))).collect();
    if statuses.iter().any(|entry| entry.status().intersects(staged)) {
        told.extend(net(repo, &statuses)?);
    } else {
        told.extend(statuses.iter().filter_map(|entry| {
            let (status, delta) = (entry.status(), entry.index_to_workdir()?);
            Some(if status.contains(Status::WT_DELETED) {
                (delta.old_file().path()?.to_path_buf(), Kind::Deleted)
            } else if status.contains(Status::WT_NEW) {
                (delta.new_file().path()?.to_path_buf(), Kind::Added)
            } else if status.contains(Status::WT_RENAMED) {
                (delta.new_file().path()?.to_path_buf(), Kind::Renamed)
            } else if status.intersects(Status::WT_MODIFIED | Status::WT_TYPECHANGE) {
                (delta.new_file().path()?.to_path_buf(), Kind::Modified)
            } else {
                return None;
            })
        }));
    }
    // (a name has one spelling where it is of plain letters and the repository tells large
    // and small ones apart: nothing is asked of the folders then)
    let folds = repo.config().and_then(|config| config.get_bool("core.ignorecase")).unwrap_or(false);
    let files = told.into_iter().filter_map(|(path, kind)| {
        let plain = !folds && path.to_str().is_some_and(str::is_ascii);
        let held = if plain { path } else { held(root, &path) };
        Some(FileChange { rel: held.strip_prefix(prefix).ok()?.to_path_buf(), kind })
    });
    Ok(Changes::new(files.collect()))
}

/// The path of the worktree a status entry is about, as the file is called now.
fn now<'a>(entry: &'a StatusEntry<'_>) -> Option<&'a Path> {
    entry.index_to_workdir().and_then(|d| d.new_file().path()).or_else(|| entry.head_to_index().and_then(|d| d.new_file().path()))
}

/// How the files `statuses` names — under their old names and their new ones — differ from
/// the commit checked out, whatever the index says of them: one comparison of that commit
/// with the worktree for all of them, in which only those files are read. Renames are found
/// among them, a file git was never told of included.
fn net(repo: &Repository, statuses: &git2::Statuses<'_>) -> Result<Vec<(PathBuf, Kind)>, git2::Error> {
    let mut options = DiffOptions::new();
    // (the paths as they are spelled, looked up and not matched one by one)
    // (a file that became a link, or a link a file, is one change, not a deletion and an addition)
    options.disable_pathspec_match(true).include_untracked(true).recurse_untracked_dirs(true).include_typechange(true).ignore_submodules(true);
    for entry in statuses.iter() {
        for delta in [entry.head_to_index(), entry.index_to_workdir()].into_iter().flatten() {
            for path in [delta.old_file().path(), delta.new_file().path()].into_iter().flatten() {
                options.pathspec(path);
            }
        }
    }
    // (none: there is no commit yet, and every file is new)
    let head = repo.head().ok().and_then(|head| head.peel_to_tree().ok());
    let mut diff = repo.diff_tree_to_workdir(head.as_ref(), Some(&mut options))?;
    diff.find_similar(Some(DiffFindOptions::new().renames(true).for_untracked(true)))?;
    let told = diff.deltas().filter_map(|delta| {
        let (was, is) = (delta.old_file().path(), delta.new_file().path());
        Some(match delta.status() {
            Delta::Added | Delta::Untracked => (is?.to_path_buf(), Kind::Added),
            Delta::Deleted => (was?.to_path_buf(), Kind::Deleted),
            Delta::Renamed => (is?.to_path_buf(), Kind::Renamed),
            Delta::Modified | Delta::Typechange => (is?.to_path_buf(), Kind::Modified),
            _ => return None,
        })
    });
    // A new file git was told of that an ignore rule matches since is left out by the
    // comparison, and is in the next commit all the same: told last, so that what the
    // comparison says of the path stands (`Changes::new`).
    let gone = Status::WT_DELETED | Status::WT_RENAMED;
    let kept = statuses.iter().filter(|entry| entry.status().contains(Status::INDEX_NEW) && !entry.status().intersects(gone));
    let kept = kept.filter_map(|entry| Some((entry.head_to_index()?.new_file().path()?.to_path_buf(), Kind::Added)));
    Ok(told.chain(kept).collect())
}

/// `path` of the worktree in `root`, which git told, as the folders hold it. Git may have
/// another spelling: composed letters where the folder holds the letter and its accent
/// apart (`core.precomposeunicode`, on a Mac), or the large and small letters it was first
/// told where a folder was renamed since (`core.ignorecase`). The vault lists its files by
/// the names the folders hold (`Vault::folder`: real paths), and that is what a change is
/// looked up by (`Changes::kind`) and what says whether it is in the vault at all. Of a
/// file that is gone, the folders that are left are spelled so. A link is not followed: it
/// is told under its own name, not as what it leads to.
/// ponytail: the file system is asked once per changed file; keep the folders that were
/// asked if a vault with very many changes reads slowly.
fn held(root: &Path, path: &Path) -> PathBuf {
    // the deepest part of it that is there, by its real name, and the rest as git has it
    let (mut there, mut rest) = (path, vec![]);
    let link = root.join(path);
    if let (true, Some(above), Some(name)) = (link.is_symlink(), path.parent(), path.file_name()) {
        rest.push(listed(&root.join(above), &link).unwrap_or_else(|| name.to_os_string()));
        there = above;
    }
    loop {
        if let Some(held) = real(&root.join(there)).and_then(|held| held.strip_prefix(root).map(Path::to_path_buf).ok()) {
            return rest.iter().rev().fold(held, |spelled, part| spelled.join(part));
        }
        let (Some(above), Some(name)) = (there.parent(), there.file_name()) else { return path.to_path_buf() };
        rest.push(name.to_os_string());
        there = above;
    }
}

/// The name the folder `dir` lists `file` under, which is in it.
#[cfg(unix)]
fn listed(dir: &Path, file: &Path) -> Option<std::ffi::OsString> {
    use std::os::unix::fs::{DirEntryExt, MetadataExt};
    let number = std::fs::symlink_metadata(file).ok()?.ino();
    Some(std::fs::read_dir(dir).ok()?.flatten().find(|entry| entry.ino() == number)?.file_name())
}

/// (Not asked where a folder has no numbers for its files: the name git has stands.)
#[cfg(not(unix))]
fn listed(_dir: &Path, _file: &Path) -> Option<std::ffi::OsString> {
    None
}

/// A page of the history of a file (`log`).
pub(crate) struct Page {
    /// the commits that changed the file, the newest first, after those of the page before
    pub(crate) commits: Vec<Commit>,
    /// older commits were not looked at yet
    pub(crate) more: bool,
    /// the commit the history was read from (`Read::head`); none where that is not known
    /// (there is none, or the reading failed before it was)
    pub(crate) head: Option<String>,
    pub(crate) problem: Option<Problem>,
    /// how many commits were looked at for this history so far (what a test counts)
    #[cfg(test)]
    pub(crate) looked: usize,
}

/// What the reading of a history hands its caller, which says whether it goes on.
pub(crate) enum Step {
    /// a page is read. Where it has more behind it, the reading goes on when the caller
    /// says so: it may take its time, the place in the history is kept.
    Page(Page),
    /// some commits were looked at: the moment for what else waits to be done
    Pause,
}

/// How many commits are looked at between two `Step::Pause`: little enough that what waits
/// meanwhile does not wait long (a commit takes some thousandths of a millisecond).
const LOOK_UP: usize = 200;

/// The history of the file at `rel` of the vault in `folder`: the commits, from the one
/// checked out back, in which the file is not what it is in the commit before — in a merge,
/// in none of the commits it joins (as `git log` shows a file's merges). Handed to `step`
/// page by page (`LOG_PAGE`), which also says whether to go on.
///
/// Git has no list of the commits of a file: every commit is looked at, and what it holds
/// at the path compared with what its parents hold there (two names of objects, no file is
/// read). The file is followed by its path: before it was renamed, it is another file.
///
/// The commits are gone through here, the newest first of those reached so far, and each
/// is read when its turn comes: nothing is read ahead of the page that is asked for.
/// (libgit2's own walk, asked for an order by time, reads all of the history before it
/// hands out the first commit.) Commits whose clocks were wrong may so come a little out of
/// the order of their times, as they do in `git log`.
/// ponytail: a side of a merge whose change to the file was not taken is listed all the
/// same (`git log` leaves such commits out); simplify the history as git does if that
/// matters.
pub(crate) fn log(folder: &Path, rel: &Path, step: &mut dyn FnMut(Step) -> bool) {
    if let Err(e) = walk(folder, rel, step) {
        step(Step::Page(Page { commits: vec![], more: false, head: None, problem: Some(Problem::Other(e.message().to_string())),
            #[cfg(test)]
            looked: 0,
        }));
    }
}

fn walk(folder: &Path, rel: &Path, step: &mut dyn FnMut(Step) -> bool) -> Result<(), git2::Error> {
    let nothing = |head| {
        Step::Page(Page {
            commits: vec![],
            more: false,
            head,
            problem: None,
            #[cfg(test)]
            looked: 0,
        })
    };
    let repo = match Repository::discover(folder) {
        Ok(repo) => repo,
        Err(e) if e.code() == ErrorCode::NotFound => {
            step(nothing(None));
            return Ok(());
        }
        Err(e) => return Err(e),
    };
    let place = repo.workdir().and_then(real).and_then(|root| Some((real(folder)?.strip_prefix(&root).ok()?.to_path_buf(), root)));
    // (no commit yet: no file has a history)
    let (Some((prefix, root)), Some(first)) = (place, repo.head().ok().and_then(|head| head.peel_to_commit().ok())) else {
        step(nothing(None));
        return Ok(());
    };
    let head = Some(first.id().to_string());
    let path = as_git_has_it(&repo, &first.tree()?, &root, &prefix.join(rel));
    // what a commit holds at the path: the name of the object and its mode (git tells a file
    // that was only made executable as changed), none where it has no such file
    let at = |commit: &git2::Commit<'_>| match commit.tree()?.get_path(&path) {
        Ok(entry) => Ok(Some((entry.id(), entry.filemode()))),
        Err(e) if e.code() == ErrorCode::NotFound => Ok(None),
        Err(e) => Err(e),
    };
    // the commits reached and not looked at yet, the newest on top; and all that were reached
    let mut reached = std::collections::BinaryHeap::from([(first.time().seconds(), first.id())]);
    let mut seen = std::collections::HashSet::from([first.id()]);
    // (of the parents looked at, each of which is a commit of its own a little later)
    let mut held: HashMap<git2::Oid, Option<(git2::Oid, i32)>> = HashMap::new();
    let (mut page, mut looked) = (vec![], 0);
    while let Some((_, id)) = reached.pop() {
        if looked % LOOK_UP == LOOK_UP - 1 && !step(Step::Pause) {
            return Ok(());
        }
        looked += 1;
        let commit = repo.find_commit(id)?;
        let here = match held.remove(&id) {
            Some(here) => here,
            None => at(&commit)?,
        };
        // the first commit of all changed the file where it has it
        let mut changed = commit.parent_count() > 0 || here.is_some();
        for parent in commit.parent_ids() {
            let there = match held.get(&parent) {
                Some(there) => *there,
                None => {
                    let parent = repo.find_commit(parent)?;
                    if seen.insert(parent.id()) {
                        reached.push((parent.time().seconds(), parent.id()));
                    }
                    *held.entry(parent.id()).or_insert(at(&parent)?)
                }
            };
            changed &= there != here;
        }
        if changed {
            let author = commit.author();
            page.push(Commit {
                id: commit.id().to_string(),
                short: commit.as_object().short_id().ok().and_then(|short| short.as_str().ok().map(str::to_string)).unwrap_or_default(),
                author: String::from_utf8_lossy(author.name_bytes()).into_owned(),
                time: author.when().seconds(),
                summary: commit.summary_bytes().map(|line| String::from_utf8_lossy(line).into_owned()).unwrap_or_default(),
            });
            // (a page that ends with the history itself has nothing behind it; whether
            // one that ends before it has, only the commits that follow can tell)
            if page.len() == LOG_PAGE && !reached.is_empty() {
                let full = Page {
                    commits: std::mem::take(&mut page),
                    more: true,
                    head: head.clone(),
                    problem: None,
                    #[cfg(test)]
                    looked,
                };
                if !step(Step::Page(full)) {
                    return Ok(());
                }
            }
        }
    }
    step(Step::Page(Page {
        commits: page,
        more: false,
        head,
        problem: None,
        #[cfg(test)]
        looked,
    }));
    Ok(())
}

/// The path `file` of the worktree in `root`, as the folders hold it, as git has it in
/// `tree` (`held` the other way round): git may spell a name with composed letters where
/// the folder holds the letter and its accent apart, or with other large and small letters.
/// Part by part: the name the tree has where it has that very name, else the one of its
/// names that is the same entry of the folder to the file system (`same_entry`); a part the
/// tree has not at all (a file git was never told of) stays as it is.
fn as_git_has_it(repo: &Repository, tree: &git2::Tree<'_>, root: &Path, file: &Path) -> PathBuf {
    let (mut git, mut dir, mut tree) = (PathBuf::new(), root.to_path_buf(), Some(tree.clone()));
    for part in file.components().filter_map(|c| if let Component::Normal(part) = c { Some(part) } else { None }) {
        let named = tree.as_ref().and_then(|tree| {
            if let Some(name) = part.to_str().filter(|name| tree.get_name(name).is_some()) {
                return Some(name.to_string());
            }
            tree.iter().filter_map(|entry| entry.name().ok().map(str::to_string)).find(|name| same_entry(&dir.join(part), &dir.join(name)))
        });
        // (on into a folder: an entry that is a file is not read for it, whatever its size)
        tree = named.as_deref().zip(tree).and_then(|(name, tree)| {
            let entry = tree.get_name(name)?;
            (entry.kind() == Some(git2::ObjectType::Tree)).then(|| repo.find_tree(entry.id()).ok()).flatten()
        });
        match named {
            Some(name) => git.push(name),
            None => git.push(part),
        }
        dir.push(part);
    }
    git
}

/// How many lines that did not change are shown around those that did.
const CONTEXT: u32 = 3;

/// What changed in the file at `rel` of the vault in `folder`. `rev` none: the file as it
/// is in the vault against the commit checked out — whatever the index holds of it, as the
/// changes are told (`changes`), so what the next commit of all would record. Else the
/// commit of that name against the one before it (a merge: against the first of those it
/// joins; the first commit of all: against nothing).
///
/// A file one of the two has not is all added or all taken out, under another name too
/// (renames are not followed). One that is no text or larger than `DIFF_MAX` is told as
/// that, with no lines. Line ends are compared as they are: a file whose line ends were
/// all changed is changed in every line, unless git is set up to convert them.
pub(crate) fn diff(folder: &Path, rel: &Path, rev: Option<&str>) -> Result<FileDiff, Problem> {
    // (what git said of it, or the system where a file of the folder could not be read)
    compare(folder, rel, rev).map_err(|e| Problem::Other(e.downcast_ref::<git2::Error>().map_or_else(|| e.to_string(), |git| git.message().to_string())))
}

type Failed = Box<dyn std::error::Error>;

fn compare(folder: &Path, rel: &Path, rev: Option<&str>) -> Result<FileDiff, Failed> {
    let repo = Repository::discover(folder)?;
    let place = repo.workdir().and_then(real).and_then(|root| Some((real(folder)?.strip_prefix(&root).ok()?.to_path_buf(), root)));
    let Some((prefix, root)) = place else { return Ok(FileDiff::default()) };
    let file = prefix.join(rel);
    let mut options = DiffOptions::new();
    options.disable_pathspec_match(true).context_lines(CONTEXT).include_typechange(true);
    let diff = match rev {
        None => {
            let head = repo.head().ok().and_then(|head| head.peel_to_tree().ok());
            let path = head.as_ref().map_or_else(|| file.clone(), |tree| as_git_has_it(&repo, tree, &root, &file));
            // A file the commit has not is new, all of it: read here, from the folder (git
            // is not asked for a file it was never told of: it may spell its name another way).
            if head.as_ref().is_none_or(|tree| tree.get_path(&path).is_err()) {
                return all_new(&root.join(&file));
            }
            if std::fs::symlink_metadata(root.join(&file)).is_ok_and(|on_disk| on_disk.is_file() && on_disk.len() > DIFF_MAX) {
                let mut large = FileDiff::of_too_large();
                large.kind = Some(Kind::Modified);
                return Ok(large);
            }
            options.pathspec(&path);
            repo.diff_tree_to_workdir(head.as_ref(), Some(&mut options))?
        }
        Some(id) => {
            let commit = repo.find_commit(git2::Oid::from_str(id)?)?;
            let (is, was) = (commit.tree()?, commit.parent(0).ok().map(|before| before.tree()).transpose()?);
            // (the name as that commit spells it, or the one before it where the file went with it)
            let path = [Some(&is), was.as_ref()].into_iter().flatten().map(|tree| as_git_has_it(&repo, tree, &root, &file)).find(|path| is.get_path(path).is_ok() || was.as_ref().is_some_and(|was| was.get_path(path).is_ok())).unwrap_or_else(|| file.clone());
            options.pathspec(&path);
            repo.diff_tree_to_tree(was.as_ref(), Some(&is), Some(&mut options))?
        }
    };
    let Some(delta) = diff.get_delta(0) else { return Ok(FileDiff::default()) };
    // what became of the file as a whole, which is told also where no line of it is
    let kind = match delta.status() {
        Delta::Added | Delta::Untracked => Kind::Added,
        Delta::Deleted => Kind::Deleted,
        _ => Kind::Modified,
    };
    let mode = kind == Kind::Modified && delta.old_file().mode() != delta.new_file().mode();
    let told = |mut diff: FileDiff| {
        (diff.kind, diff.mode) = (Some(kind), mode);
        diff
    };
    // (the size of what git holds is asked of its header: the file is not read for it)
    let large = |file: git2::DiffFile<'_>| !file.id().is_zero() && repo.odb().and_then(|odb| odb.read_header(file.id())).is_ok_and(|(size, _)| size as u64 > DIFF_MAX);
    if large(delta.old_file()) || large(delta.new_file()) {
        return Ok(told(FileDiff::of_too_large()));
    }
    let Some(patch) = git2::Patch::from_diff(&diff, 0)? else { return Ok(told(FileDiff::default())) };
    if patch.delta().flags().is_binary() {
        return Ok(told(FileDiff::of_binary()));
    }
    let mut hunks = vec![];
    for h in 0..patch.num_hunks() {
        let (hunk, count) = patch.hunk(h)?;
        let mut lines: Vec<DiffLine> = vec![];
        for l in 0..count {
            let line = patch.line_in_hunk(h, l)?;
            let side = match line.origin() {
                '+' => Side::Added,
                '-' => Side::Removed,
                ' ' => Side::Context,
                // git's remark that the file ends without a line end: no line of the file,
                // told of the line before it, which is the one that ends so
                '=' | '>' | '<' => {
                    lines.last_mut().into_iter().for_each(|last| last.no_newline = true);
                    continue;
                }
                _ => continue,
            };
            lines.push(DiffLine { side, old: line.old_lineno(), new: line.new_lineno(), text: text_of(line.content()), no_newline: false });
        }
        hunks.push((String::from_utf8_lossy(hunk.header()).trim_end().to_string(), lines));
    }
    Ok(told(FileDiff::new(hunks)))
}

/// A line as it is shown: without its end, and what is no UTF-8 in it replaced.
fn text_of(line: &[u8]) -> String {
    let line = line.strip_suffix(b"\n").unwrap_or(line);
    String::from_utf8_lossy(line.strip_suffix(b"\r").unwrap_or(line)).into_owned()
}

/// The file at `at` as one that is all new: every line of it added. Nothing where it is
/// not there. As git would take it: a link as where it leads (what it leads to is not
/// read, which may be outside the vault), and nothing but a file or a link at all (a pipe
/// would keep the worker waiting for whoever writes to it). No more than `DIFF_MAX` is
/// read of it, however it grows meanwhile.
fn all_new(at: &Path) -> Result<FileDiff, Failed> {
    use std::io::Read;
    let new = |mut diff: FileDiff| {
        diff.kind = Some(Kind::Added);
        diff
    };
    let on_disk = match std::fs::symlink_metadata(at) {
        Ok(on_disk) => on_disk,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(FileDiff::default()),
        Err(e) => return Err(e.into()),
    };
    let bytes = if on_disk.file_type().is_symlink() {
        std::fs::read_link(at)?.to_string_lossy().into_owned().into_bytes()
    } else if on_disk.is_file() {
        let mut bytes = vec![];
        std::fs::File::open(at)?.take(DIFF_MAX + 1).read_to_end(&mut bytes)?;
        bytes
    } else {
        let name = at.file_name().unwrap_or_default().to_string_lossy();
        return Err(notes_core::i18n::tr("“{}” is no file that can be compared: it is neither a file nor a link.").replace("{}", &name).into());
    };
    if bytes.len() as u64 > DIFF_MAX {
        return Ok(new(FileDiff::of_too_large()));
    }
    // (as git tells a text from other files: by a zero byte near its start)
    if bytes.iter().take(8000).any(|b| *b == 0) {
        return Ok(new(FileDiff::of_binary()));
    }
    if bytes.is_empty() {
        return Ok(new(FileDiff::default()));
    }
    let mut lines: Vec<DiffLine> = bytes.strip_suffix(b"\n").unwrap_or(&bytes).split(|b| *b == b'\n').zip(1..).map(|(line, n)| DiffLine { side: Side::Added, old: None, new: Some(n), text: text_of(line), no_newline: false }).collect();
    if !bytes.ends_with(b"\n") {
        lines.last_mut().into_iter().for_each(|last| last.no_newline = true);
    }
    // (as git writes the header of such a stretch: a single line without its count)
    let header = if lines.len() == 1 { "@@ -0,0 +1 @@".to_string() } else { format!("@@ -0,0 +1,{} @@", lines.len()) };
    Ok(new(FileDiff::new(vec![(header, lines)])))
}

/// Whether `a` and `b` name one entry of a folder, spelled two ways (large and small
/// letters, composed ones). The entries themselves, not what they lead to: a link to a
/// file is not that file.
#[cfg(unix)]
fn same_entry(a: &Path, b: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    let entry = |at: &Path| std::fs::symlink_metadata(at).ok().map(|of| (of.dev(), of.ino()));
    entry(a).is_some_and(|a| Some(a) == entry(b))
}

/// (Where the entries of a folder have no numbers to tell them by: by where they are, and
/// never for a link, which leads elsewhere.)
#[cfg(not(unix))]
fn same_entry(a: &Path, b: &Path) -> bool {
    !a.is_symlink() && !b.is_symlink() && real(a).is_some_and(|a| Some(a) == real(b))
}
