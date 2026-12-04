//! What is read of a repository with libgit2. All of it runs on the worker's thread
//! (`crate::work`), and gives plain data of the core (`notes_core::git`).
use git2::{Delta, DiffFindOptions, DiffOptions, ErrorCode, Repository, RepositoryState, Status, StatusEntry, StatusOptions};
use notes_core::git::{Changes, Commit, FileChange, Kind, LOG_PAGE, Problem, Repo, State, Upstream};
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
/// names that is the same file to the file system; a part the tree has not at all (a file
/// git was never told of) stays as it is.
fn as_git_has_it(repo: &Repository, tree: &git2::Tree<'_>, root: &Path, file: &Path) -> PathBuf {
    let (mut git, mut dir, mut tree) = (PathBuf::new(), root.to_path_buf(), Some(tree.clone()));
    for part in file.components().filter_map(|c| if let Component::Normal(part) = c { Some(part) } else { None }) {
        let named = tree.as_ref().and_then(|tree| {
            if let Some(name) = part.to_str().filter(|name| tree.get_name(name).is_some()) {
                return Some(name.to_string());
            }
            let same = real(&dir.join(part))?;
            tree.iter().filter_map(|entry| entry.name().ok().map(str::to_string)).find(|name| real(&dir.join(name)).as_ref() == Some(&same))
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
