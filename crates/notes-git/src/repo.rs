//! What is read of a repository with libgit2. All of it runs on the worker's thread
//! (`crate::work`), and gives plain data of the core (`notes_core::git`).
use git2::{Delta, DiffFindOptions, DiffOptions, ErrorCode, Repository, RepositoryState, Status, StatusEntry, StatusOptions};
use notes_core::git::{Changes, FileChange, Kind, Problem, Repo, State, Upstream};
use notes_core::vaults::real;
use std::path::{Component, Path, PathBuf};

/// How the repository of the vault in `folder` stands, and the folders it keeps what it
/// knows in (its `.git`; for a linked worktree also the `.git` it shares) where those are
/// not below `folder`: what changes there changes what is told here, and no watch of the
/// vault sees it.
pub(crate) fn state(folder: &Path) -> (State, Vec<PathBuf>) {
    // (the vault may be a folder of a larger repository: looked for upwards)
    let repo = match Repository::discover(folder) {
        Ok(repo) => repo,
        Err(e) if e.code() == ErrorCode::NotFound => return (State::NoRepo, vec![]),
        Err(e) => return (failed(&e), vec![]),
    };
    let state = read(&repo, folder).unwrap_or_else(|e| failed(&e));
    (state, outside(&repo, folder))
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
