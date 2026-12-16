//! What is read of a repository with libgit2. All of it runs on the worker's thread
//! (`crate::work`), and gives plain data of the core (`notes_core::git`).
use git2::{
    Delta, DiffFindOptions, DiffOptions, ErrorCode, Repository, RepositoryState, Status,
    StatusEntry, StatusOptions,
};
use notes_core::git::{
    Changes, Coming, Commit, DIFF_MAX, DiffLine, FileChange, FileDiff, Incoming, IncomingFile,
    Kind, LOG_PAGE, Outcome, Problem, Repo, Side, State, Upstream,
};
use notes_core::vaults::real;
use std::collections::HashMap;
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
    /// the repository is there and was opened, and reading how it stands failed (`state`
    /// is `State::Failed`): something was in the way for a moment — a file that was being
    /// written while it was read —, or will be until somebody mends it. What was known
    /// before stays known, and it is read again (`crate::Git::take`).
    pub(crate) passing: bool,
}

/// How the repository of the vault in `folder` stands.
pub(crate) fn state(folder: &Path) -> Read {
    between(folder, "status");
    // (the vault may be a folder of a larger repository: looked for upwards)
    let repo = match Repository::discover(folder) {
        Ok(repo) => repo,
        Err(e) if e.code() == ErrorCode::NotFound => {
            return Read {
                state: State::NoRepo,
                watch: vec![],
                head: None,
                passing: false,
            };
        }
        Err(e) => {
            return Read {
                state: failed(&e),
                watch: vec![],
                head: None,
                passing: false,
            };
        }
    };
    let (state, passing) = match read(&repo, folder) {
        Ok(state) => (state, false),
        Err(e) => (failed(&e), true),
    };
    // (a test has this reading fail in passing, as libgit2 does where a file is written
    // while it is read — which no test can time)
    #[cfg(test)]
    let (state, passing) = {
        let mut failing = PASSING
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        match failing.iter().position(|of| of == folder) {
            Some(at) => {
                failing.swap_remove(at);
                (
                    State::Failed(Problem::Other("error reading file for hashing: ".into())),
                    true,
                )
            }
            None => (state, passing),
        }
    };
    Read {
        state,
        watch: outside(&repo, folder),
        head: repo
            .head()
            .ok()
            .and_then(|head| head.target())
            .map(|id| id.to_string()),
        passing,
    }
}

/// The folders whose next reading a test has fail in passing (`state`), one entry a reading.
#[cfg(test)]
pub(crate) static PASSING: std::sync::Mutex<Vec<PathBuf>> = std::sync::Mutex::new(vec![]);

fn failed(e: &git2::Error) -> State {
    State::Failed(Problem::Other(e.message().to_string()))
}

/// The folders of `repo` that are not below `folder`, none of them below another.
fn outside(repo: &Repository, folder: &Path) -> Vec<PathBuf> {
    let Some(folder) = real(folder) else {
        return vec![];
    };
    let mut dirs: Vec<PathBuf> = [repo.commondir(), repo.path()]
        .into_iter()
        .filter_map(real)
        .filter(|dir| !dir.starts_with(&folder))
        .collect();
    dirs.dedup_by(|own, shared| own.starts_with(shared));
    dirs
}

/// The address of the remote that is spoken to, with `HEAD` as `head`: the one the branch
/// follows, else `origin`.
fn spoken_to(repo: &Repository, head: &git2::Reference) -> Option<String> {
    let named = head
        .symbolic_target_bytes()
        .and_then(|branch| std::str::from_utf8(branch).ok())
        .and_then(|branch| followed(repo, branch))
        .map_or_else(|| "origin".to_string(), |(remote, _)| remote);
    repo.find_remote(&named)
        .ok()
        .and_then(|remote| remote.url().ok().map(str::to_string))
}

/// The host of the remote of the repository `folder` is in, as a sign-in is kept for it
/// (`site`): read here and now, of a vault that is not the open one (`Repo::remote_host`
/// is the open one's). None: no repository, no remote, or none that is signed in at.
pub(crate) fn site_at(folder: &Path) -> Option<String> {
    let repo = Repository::discover(folder).ok()?;
    let head = repo.find_reference("HEAD").ok()?;
    spoken_to(&repo, &head).as_deref().and_then(site)
}

fn read(repo: &Repository, folder: &Path) -> Result<State, git2::Error> {
    // a repository without files of its own (a bare one) holds no vault
    let Some(root) = repo.workdir().and_then(real) else {
        return Ok(State::NoRepo);
    };
    let Some(prefix) = real(folder).and_then(|f| f.strip_prefix(&root).map(Path::to_path_buf).ok())
    else {
        return Ok(State::NoRepo);
    };
    // (`HEAD` names a branch also where that has no commit yet, which `Repository::head` refuses)
    let head = repo.find_reference("HEAD")?;
    // (as bytes: git takes a branch name that is no UTF-8, shown with what cannot be read replaced)
    let branch = head
        .symbolic_target_bytes()
        .and_then(|to| to.strip_prefix(b"refs/heads/"))
        .map(|name| String::from_utf8_lossy(name).into_owned());
    let upstream = head
        .symbolic_target_bytes()
        .and_then(|local| upstream(repo, local));
    let merging = repo.state() == RepositoryState::Merge;
    // (the remote that is spoken to: the one the branch follows, else `origin` — by its
    // address without what signs in there, which is for nobody to read)
    let url = spoken_to(repo, &head);
    let (remote, remote_host) = (url.as_deref().map(shown), url.as_deref().and_then(site));
    let changes = changes(repo, &root, &prefix)?;
    // (a merge is of the whole repository: what it left in conflict outside the vault is no
    // file of the vault's, and is told by the path git has for it)
    let index = repo.index()?;
    // (Git LFS: by the repository's own attributes, and by every `.gitattributes` git knows
    // of, in whatever folder — and the one at the top, which may be new)
    let nested = index
        .iter()
        .filter(|entry| entry.path == b".gitattributes" || entry.path.ends_with(b"/.gitattributes"))
        .map(|entry| root.join(git_path(&entry.path)));
    let lfs = [
        root.join(".gitattributes"),
        root.join(&prefix).join(".gitattributes"),
        repo.path().join("info/attributes"),
    ]
    .into_iter()
    .chain(nested)
    .any(|at| uses_lfs(&at));
    let conflicts_outside = conflicts(&index)
        .into_iter()
        .filter(|path| !held(&root, path).starts_with(&prefix))
        .map(|path| notes_core::paths::rel_str(&path))
        .collect();
    let merge = if merging {
        merge_of_now(repo, &index, &root, &prefix, upstream.as_ref())
    } else {
        None
    };
    let head = repo
        .head()
        .ok()
        .and_then(|head| head.target())
        .map(|id| id.to_string());
    // (what a pull would bring: only where the upstream has commits the branch has not)
    let incoming = match &upstream {
        // (where it cannot be told, nothing is: the rest of the reading stands)
        Some(upstream) if upstream.behind > 0 => {
            incoming(repo, &root, &prefix, upstream, &changes).unwrap_or_default()
        }
        _ => Incoming::default(),
    };
    Ok(State::Repo(Box::new(Repo {
        root,
        prefix,
        branch,
        upstream,
        remote,
        remote_host,
        lfs,
        merging,
        merge,
        head,
        stale: false,
        conflicts_outside,
        changes,
        incoming,
    })))
}

/// The two comparisons what is incoming is told from (`incoming`), by the paths git has:
/// what changed from where the branch and its upstream last met to the upstream's tip, and
/// (where the branch has commits of its own) to the commit checked out.
#[derive(Clone, Default)]
struct Diffs {
    coming: Vec<(PathBuf, Coming)>,
    here: Vec<PathBuf>,
}

/// The repository's folder, the vault's below it, where the branch and its upstream last
/// met, the upstream's tip and the commit checked out: what `Diffs` are of.
type DiffsOf = (PathBuf, PathBuf, Option<git2::Oid>, git2::Oid, git2::Oid);

thread_local! {
    /// The last `Diffs` that were made, on the worker's thread: the repository is read
    /// after every save, and those two comparisons are the same until a commit is made or
    /// fetched.
    static DIFFS: std::cell::RefCell<Option<(DiffsOf, Diffs)>> = const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
thread_local! {
    /// How often `Diffs` were made on this thread (what a test counts).
    pub(crate) static DIFFED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// The files below `prefix` of the worktree in `root` that a pull of `upstream` would
/// change, each marked where it is changed here too: among `changes`, or in the commits of
/// the branch that the upstream has not. By their paths in the vault, mapped as `changes`
/// maps them. Trees are compared, no file is read, and renames are not looked for.
fn incoming(
    repo: &Repository,
    root: &Path,
    prefix: &Path,
    upstream: &Upstream,
    changes: &Changes,
) -> Result<Incoming, git2::Error> {
    let tip = git2::Oid::from_str(&upstream.tip)?;
    let Some(head) = repo.head().ok().and_then(|head| head.target()) else {
        return Ok(Incoming::default());
    };
    // (none: the two have no commit in common, and all the upstream has is new here)
    let base = repo.merge_base(head, tip).ok();
    let of: DiffsOf = (root.to_path_buf(), prefix.to_path_buf(), base, tip, head);
    let made = DIFFS.with(|memo| {
        memo.borrow()
            .as_ref()
            .filter(|(at, _)| *at == of)
            .map(|(_, diffs)| diffs.clone())
    });
    let diffs = match made {
        Some(diffs) => diffs,
        None => {
            let diffs = diffs(
                repo,
                prefix,
                base,
                tip,
                (upstream.ahead > 0).then_some(head),
            )?;
            DIFFS.with(|memo| *memo.borrow_mut() = Some((of, diffs.clone())));
            diffs
        }
    };
    let folds = repo
        .config()
        .and_then(|config| config.get_bool("core.ignorecase"))
        .unwrap_or(false);
    let in_vault = |path: &Path| {
        let plain = !folds && path.to_str().is_some_and(str::is_ascii);
        let held = if plain {
            path.to_path_buf()
        } else {
            held(root, path)
        };
        held.strip_prefix(prefix).ok().map(Path::to_path_buf)
    };
    let mut here: Vec<PathBuf> = diffs
        .here
        .iter()
        .filter_map(|path| in_vault(path))
        .collect();
    here.sort();
    let files = diffs
        .coming
        .iter()
        .filter(|(path, _)| !left_alone(root, path))
        .filter_map(|(path, kind)| {
            let rel = in_vault(path)?;
            let clash = changes.kind(&rel).is_some() || here.binary_search(&rel).is_ok();
            Some(IncomingFile {
                rel,
                kind: *kind,
                clash,
            })
        });
    Ok(Incoming::new(files.collect()))
}

/// The two comparisons of `Diffs`: `base` to `tip`, and (some `head`) `base` to `head`,
/// both of the files below `prefix` alone.
fn diffs(
    repo: &Repository,
    prefix: &Path,
    base: Option<git2::Oid>,
    tip: git2::Oid,
    head: Option<git2::Oid>,
) -> Result<Diffs, git2::Error> {
    #[cfg(test)]
    DIFFED.with(|diffed| diffed.set(diffed.get() + 1));
    let tree = |id: Option<git2::Oid>| -> Result<Option<git2::Tree<'_>>, git2::Error> {
        id.map(|id| repo.find_commit(id)?.tree()).transpose()
    };
    let from = tree(base)?;
    let compare = |to: git2::Oid| -> Result<Vec<(PathBuf, Coming)>, git2::Error> {
        let mut options = DiffOptions::new();
        // (the vault's folder alone, where its name is spelled in one way: as `changes`
        // asks for it; what is outside is left out in any case)
        let below: Option<Vec<_>> = prefix
            .components()
            .map(|c| {
                if let Component::Normal(part) = c {
                    part.to_str().filter(|part| part.is_ascii())
                } else {
                    None
                }
            })
            .collect();
        if let Some(below) = below.filter(|below| !below.is_empty()) {
            options
                .pathspec(below.join("/"))
                .disable_pathspec_match(true);
        }
        options.ignore_submodules(true);
        let diff =
            repo.diff_tree_to_tree(from.as_ref(), tree(Some(to))?.as_ref(), Some(&mut options))?;
        Ok(diff
            .deltas()
            .filter_map(|delta| {
                Some(match delta.status() {
                    Delta::Added => (delta.new_file().path()?.to_path_buf(), Coming::Added),
                    Delta::Deleted => (delta.old_file().path()?.to_path_buf(), Coming::Deleted),
                    Delta::Modified | Delta::Typechange => {
                        (delta.new_file().path()?.to_path_buf(), Coming::Modified)
                    }
                    _ => return None,
                })
            })
            .collect())
    };
    let coming = compare(tip)?;
    let here = match head {
        Some(head) => compare(head)?.into_iter().map(|(path, _)| path).collect(),
        None => vec![],
    };
    Ok(Diffs { coming, here })
}

/// Where the repository of the vault in `folder` stands (`Standing`), read now.
pub(crate) fn standing(folder: &Path) -> Result<notes_core::git::Standing, Problem> {
    let (repo, ..) = place(folder)?;
    // (as the status tells them: the branch by the name `HEAD` gives it, where it names one)
    let branch = repo.find_reference("HEAD").ok().and_then(|head| {
        head.symbolic_target_bytes()
            .and_then(|to| to.strip_prefix(b"refs/heads/"))
            .map(|name| String::from_utf8_lossy(name).into_owned())
    });
    let head = repo
        .head()
        .ok()
        .and_then(|head| head.target())
        .map(|id| id.to_string());
    let merge = if repo.state() == RepositoryState::Merge {
        merge_heads(&repo).first().map(|id| id.to_string())
    } else {
        None
    };
    Ok(notes_core::git::Standing {
        branch,
        head,
        merge,
    })
}

/// What is expected of the repository of the vault in `folder` right before something is
/// done to it (`notes_core::git::Expecting`) holds: it stands as it is to (`stands`), and
/// — for a file a tool of the agent marks as resolved — the file at `settles` is none
/// that is the user's alone, as the merge has its sides at this moment.
pub(crate) fn expected(
    folder: &Path,
    expect: Option<&notes_core::git::Expecting>,
    settles: Option<&Path>,
) -> Result<(), Problem> {
    let Some(expect) = expect else { return Ok(()) };
    stands(folder, expect.standing.as_ref())?;
    match settles.filter(|_| expect.agent) {
        Some(rel) => settleable(folder, rel),
        None => Ok(()),
    }
}

/// The file at `rel` of the vault in `folder` is one a tool of the agent may settle where
/// a merge left it in conflict — or is in no conflict —, told from the merge as it is
/// now: not one that is the user's alone (`Merge::yours`).
pub(crate) fn settleable(folder: &Path, rel: &Path) -> Result<(), Problem> {
    if in_conflict(folder, rel)? == Some(true) {
        return Err(Problem::Other(notes_core::i18n::tr("“{}” is in conflict and is yours to settle: a side of it is no text, or too large to compare, or it is in a folder whose name starts with a dot.").replace("{}", &notes_core::paths::rel_str(rel))));
    }
    Ok(())
}

/// Whether the file at `rel` of the vault in `folder` is in conflict, as the index is at
/// this moment (read anew: whatever the app last read of the repository), and then
/// whether it is the user's alone to settle (`Merge::yours`). None: it is in none.
pub(crate) fn in_conflict(folder: &Path, rel: &Path) -> Result<Option<bool>, Problem> {
    let (repo, root, prefix) = place(folder)?;
    let mut index = repo.index().map_err(told)?;
    index.read(true).map_err(told)?;
    if yours(&repo, &index, &root, &prefix)
        .iter()
        .any(|theirs| theirs == rel)
    {
        return Ok(Some(true));
    }
    let at = |side: &git2::IndexEntry| {
        held(&root, &git_path(&side.path))
            .strip_prefix(&prefix)
            .is_ok_and(|at| at == rel)
    };
    let conflicted = index.conflicts().map_err(told)?.flatten().any(|conflict| {
        [&conflict.ancestor, &conflict.our, &conflict.their]
            .into_iter()
            .flatten()
            .any(at)
    });
    Ok(conflicted.then_some(false))
}

/// The files of the vault in conflict that are the user's alone to settle (`Merge::yours`):
/// a path the agent's tools do not take, or a side that is no text, or one too large to
/// compare — told from what the merge holds of the sides (their sizes without reading
/// them; the first bytes of those that are read).
fn yours(repo: &Repository, index: &git2::Index, root: &Path, prefix: &Path) -> Vec<PathBuf> {
    let unreadable = |entry: &git2::IndexEntry| {
        let size = repo
            .odb()
            .and_then(|objects| objects.read_header(entry.id))
            .map(|(size, _)| size as u64);
        match size {
            Ok(size) if size <= notes_core::git::DIFF_MAX => repo
                .find_blob(entry.id)
                .is_ok_and(|blob| blob.content().iter().take(8000).any(|byte| *byte == 0)),
            _ => true,
        }
    };
    let mut yours = vec![];
    for conflict in index.conflicts().into_iter().flatten().flatten() {
        let sides: Vec<&git2::IndexEntry> = [&conflict.ancestor, &conflict.our, &conflict.their]
            .into_iter()
            .flatten()
            .collect();
        let Some(path) = sides.first().map(|side| held(root, &git_path(&side.path))) else {
            continue;
        };
        let Ok(rel) = path.strip_prefix(prefix) else {
            continue;
        };
        let hidden = rel
            .components()
            .any(|part| part.as_os_str().to_string_lossy().starts_with('.'));
        if hidden || sides.iter().any(|side| unreadable(side)) {
            yours.push(rel.to_path_buf());
        }
    }
    yours.sort();
    yours.dedup();
    yours
}

/// What was asked for and allowed is done where the repository stands as it stood then
/// (`expect`), and not where it does not: another commit is checked out, the merge it was
/// of is over, or another one is going on. Looked at right before it is done.
pub(crate) fn stands(
    folder: &Path,
    expect: Option<&notes_core::git::Standing>,
) -> Result<(), Problem> {
    match expect {
        Some(expect) if standing(folder)? != *expect => Err(refused(
            "The repository is not as it was when this was asked for (another branch or commit is checked out, or the merge is over or another one): nothing was done.",
        )),
        _ => Ok(()),
    }
}

/// The merge that is going on in `repo` (`Merge`): the commit that is merged in, what it
/// is called, and which of the vault's files in conflict are the user's alone to settle.
/// ponytail: the sides of every file in conflict are looked at with every reading of the
/// repository while a merge goes on (their sizes; of those that can be compared, their
/// first bytes); remember them by their names in the index if a merge with hundreds of
/// conflicts reads slowly.
fn merge_of_now(
    repo: &Repository,
    index: &git2::Index,
    root: &Path,
    prefix: &Path,
    upstream: Option<&Upstream>,
) -> Option<notes_core::git::Merge> {
    let head = *merge_heads(repo).first()?;
    // what it is called: the branch that is followed, where that stands at it; else
    // another branch that does; else its name cut short
    let stands_at = |name: &str| repo.refname_to_id(name).ok() == Some(head);
    let followed = upstream
        .map(|upstream| upstream.name.clone())
        .filter(|name| stands_at(&format!("refs/remotes/{name}")));
    let other = || {
        repo.references()
            .ok()?
            .flatten()
            .filter(|at| at.is_branch() || at.is_remote())
            .find(|at| at.target() == Some(head))
            .and_then(|at| at.shorthand().ok().map(str::to_string))
    };
    let incoming = followed.or_else(other).unwrap_or_else(|| short(repo, head));
    Some(notes_core::git::Merge {
        head: head.to_string(),
        incoming,
        yours: yours(repo, index, root, prefix),
    })
}

/// The branch of a remote that the branch `local` (`refs/heads/…`) follows, and how far the
/// two are apart. None where it follows none, or one of which nothing was fetched yet.
fn upstream(repo: &Repository, local: &[u8]) -> Option<Upstream> {
    let local = std::str::from_utf8(local).ok()?;
    let name = repo.branch_upstream_name(local).ok()?;
    let name = std::str::from_utf8(&name).ok()?;
    let tip = repo.refname_to_id(name).ok()?;
    let (ahead, behind) = repo
        .graph_ahead_behind(repo.refname_to_id(local).ok()?, tip)
        .ok()?;
    Some(Upstream {
        name: name
            .strip_prefix("refs/remotes/")
            .unwrap_or(name)
            .to_string(),
        ahead,
        behind,
        tip: tip.to_string(),
    })
}

/// The files below `prefix` of the worktree in `root` that are not as the commit checked
/// out holds them, by their paths below it, each as the one change the next commit records,
/// which takes all there is: the file as it is now against that commit. Ignored files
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
pub(crate) fn changes(
    repo: &Repository,
    root: &Path,
    prefix: &Path,
) -> Result<Changes, git2::Error> {
    let mut options = StatusOptions::new();
    // (the index is read and never written: a reading changes nothing below `.git`, so it
    // is no change that asks for another reading. Submodules are left out: the commit
    // of all of the vault must leave them alone as well, so that the two agree)
    options
        .include_untracked(true)
        .recurse_untracked_dirs(true)
        .include_ignored(false)
        .exclude_submodules(true)
        .renames_index_to_workdir(true)
        .update_index(false);
    // Git is asked for the vault's folder alone where its name is spelled in one way but
    // for large and small letters, which git tells apart as the file system does (the
    // folder as it is spelled, not as a pattern; git's paths have `/` on every system). A
    // name with other letters git may hold in another spelling than the folder has
    // (`held`): all is asked for then, and what is outside is left out below, as it is in
    // any case.
    let below: Option<Vec<_>> = prefix
        .components()
        .map(|c| {
            if let Component::Normal(part) = c {
                part.to_str().filter(|part| part.is_ascii())
            } else {
                None
            }
        })
        .collect();
    if let Some(below) = below.filter(|below| !below.is_empty()) {
        options
            .pathspec(below.join("/"))
            .disable_pathspec_match(true);
    }
    let statuses = repo.statuses(Some(&mut options))?;
    let staged = Status::INDEX_NEW
        | Status::INDEX_MODIFIED
        | Status::INDEX_DELETED
        | Status::INDEX_RENAMED
        | Status::INDEX_TYPECHANGE;
    // by the paths git has for them; of two for one path the first stands (`Changes::new`):
    // that a file conflicts is said by the index alone
    let mut told: Vec<(PathBuf, Kind)> = statuses
        .iter()
        .filter(|entry| entry.status().contains(Status::CONFLICTED))
        .filter_map(|entry| Some((now(&entry)?.to_path_buf(), Kind::Conflicted)))
        .collect();
    if statuses
        .iter()
        .any(|entry| entry.status().intersects(staged))
    {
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
    let folds = repo
        .config()
        .and_then(|config| config.get_bool("core.ignorecase"))
        .unwrap_or(false);
    // (and nothing the commit of all leaves alone: `left_alone`)
    let files = told
        .into_iter()
        .filter(|(path, _)| !left_alone(root, path))
        .filter_map(|(path, kind)| {
            let plain = !folds && path.to_str().is_some_and(str::is_ascii);
            let held = if plain { path } else { held(root, &path) };
            Some(FileChange {
                rel: held.strip_prefix(prefix).ok()?.to_path_buf(),
                kind,
            })
        });
    Ok(Changes::new(files.collect()))
}

/// The path of the worktree a status entry is about, as the file is called now.
fn now<'a>(entry: &'a StatusEntry<'_>) -> Option<&'a Path> {
    entry
        .index_to_workdir()
        .and_then(|d| d.new_file().path())
        .or_else(|| entry.head_to_index().and_then(|d| d.new_file().path()))
}

/// How the files `statuses` names — under their old names and their new ones — differ from
/// the commit checked out, whatever the index says of them: one comparison of that commit
/// with the worktree for all of them, in which only those files are read. Renames are found
/// among them, a file git was never told of included.
fn net(
    repo: &Repository,
    statuses: &git2::Statuses<'_>,
) -> Result<Vec<(PathBuf, Kind)>, git2::Error> {
    let mut options = DiffOptions::new();
    // (the paths as they are spelled, looked up and not matched one by one)
    // (a file that became a link, or a link a file, is one change, not a deletion and an addition)
    options
        .disable_pathspec_match(true)
        .include_untracked(true)
        .recurse_untracked_dirs(true)
        .include_typechange(true)
        .ignore_submodules(true);
    for entry in statuses.iter() {
        for delta in [entry.head_to_index(), entry.index_to_workdir()]
            .into_iter()
            .flatten()
        {
            for path in [delta.old_file().path(), delta.new_file().path()]
                .into_iter()
                .flatten()
            {
                options.pathspec(path);
            }
        }
    }
    // (none: there is no commit yet, and every file is new)
    let head = repo.head().ok().and_then(|head| head.peel_to_tree().ok());
    let mut diff = repo.diff_tree_to_workdir(head.as_ref(), Some(&mut options))?;
    diff.find_similar(Some(
        DiffFindOptions::new().renames(true).for_untracked(true),
    ))?;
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
    let kept = statuses.iter().filter(|entry| {
        entry.status().contains(Status::INDEX_NEW) && !entry.status().intersects(gone)
    });
    let kept = kept.filter_map(|entry| {
        Some((
            entry.head_to_index()?.new_file().path()?.to_path_buf(),
            Kind::Added,
        ))
    });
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
        if let Some(held) = real(&root.join(there))
            .and_then(|held| held.strip_prefix(root).map(Path::to_path_buf).ok())
        {
            return rest
                .iter()
                .rev()
                .fold(held, |spelled, part| spelled.join(part));
        }
        let (Some(above), Some(name)) = (there.parent(), there.file_name()) else {
            return path.to_path_buf();
        };
        rest.push(name.to_os_string());
        there = above;
    }
}

/// The name the folder `dir` lists `file` under, which is in it.
#[cfg(unix)]
fn listed(dir: &Path, file: &Path) -> Option<std::ffi::OsString> {
    use std::os::unix::fs::{DirEntryExt, MetadataExt};
    let number = std::fs::symlink_metadata(file).ok()?.ino();
    Some(
        std::fs::read_dir(dir)
            .ok()?
            .flatten()
            .find(|entry| entry.ino() == number)?
            .file_name(),
    )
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
    /// the reading was told to stop at a pause: the commits found since the last page
    Left(Vec<Commit>),
}

/// How many commits are looked at between two `Step::Pause`: little enough that what waits
/// meanwhile does not wait long (a commit takes some thousandths of a millisecond).
pub(crate) const LOOK_UP: usize = 200;

/// The history of the file at `rel` of the vault in `folder`: the commits, from the one
/// checked out back, in which the file is not what it is in the commit before — in a merge,
/// in none of the commits it joins (as `git log` shows a file's merges), and also where both
/// of them had changed the file and the merge took one as it was (more than `git log` shows:
/// it is the commit in which the other side's text went). Handed to `step`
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
        step(Step::Page(Page {
            commits: vec![],
            more: false,
            head: None,
            problem: Some(Problem::Other(e.message().to_string())),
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
    let place = repo
        .workdir()
        .and_then(real)
        .and_then(|root| Some((real(folder)?.strip_prefix(&root).ok()?.to_path_buf(), root)));
    // (no commit yet: no file has a history)
    let (Some((prefix, root)), Some(first)) = (
        place,
        repo.head().ok().and_then(|head| head.peel_to_commit().ok()),
    ) else {
        step(nothing(None));
        return Ok(());
    };
    let head = Some(first.id().to_string());
    let path = as_git_has_it(&repo, &first.tree()?, &root, &prefix.join(rel));
    // what a commit holds at the path: the name of the object and its mode (git tells a file
    // that was only made executable as changed), none where it has no such file
    let at = |commit: &git2::Commit<'_>| match commit.tree()?.get_path(&path) {
        // (the vault that is all of its repository: every commit's tree is what it holds)
        _ if path.as_os_str().is_empty() => Ok(Some((commit.tree_id(), 0o040000))),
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
            step(Step::Left(page));
            return Ok(());
        }
        looked += 1;
        let commit = repo.find_commit(id)?;
        let here = match held.remove(&id) {
            Some(here) => here,
            None => at(&commit)?,
        };
        // The first commit of all changed the file where it has it; a commit with one
        // before it, where the file is another there. A merge, where the file is another
        // than in all of the commits it joins (as `git log` has it) — and also where both
        // sides had changed the file and the merge took one of them as it was: that is
        // the commit in which the other side's text went, which is what somebody who
        // looks for "the merge that changed my note" looks for. (A merge that only
        // brought along a file one side alone had changed is not that.)
        let mut theres = vec![];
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
            theres.push(there);
        }
        let mut changed = if theres.is_empty() {
            here.is_some()
        } else {
            theres.iter().all(|there| *there != here)
        };
        // ponytail: of two sides with more than one commit in common that is no
        // ancestor of another (their histories were merged into each other before), git's
        // one best is taken; a merge of more than two is listed as `git log` lists it.
        if !changed
            && theres.len() == 2
            && theres[0] != theres[1]
            && let Ok(base) = repo.merge_base(commit.parent_id(0)?, commit.parent_id(1)?)
        {
            // (what the two had in common: both changed the file where neither has that)
            let before = at(&repo.find_commit(base)?)?;
            changed = theres.iter().all(|there| *there != before);
        }
        if changed {
            let author = commit.author();
            page.push(Commit {
                id: commit.id().to_string(),
                short: commit
                    .as_object()
                    .short_id()
                    .ok()
                    .and_then(|short| short.as_str().ok().map(str::to_string))
                    .unwrap_or_default(),
                author: String::from_utf8_lossy(author.name_bytes()).into_owned(),
                time: author.when().seconds(),
                summary: commit
                    .summary_bytes()
                    .map(|line| String::from_utf8_lossy(line).into_owned())
                    .unwrap_or_default(),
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
pub(crate) fn as_git_has_it(
    repo: &Repository,
    tree: &git2::Tree<'_>,
    root: &Path,
    file: &Path,
) -> PathBuf {
    let (mut git, mut dir, mut tree) = (PathBuf::new(), root.to_path_buf(), Some(tree.clone()));
    for part in file.components().filter_map(|c| {
        if let Component::Normal(part) = c {
            Some(part)
        } else {
            None
        }
    }) {
        let named = tree.as_ref().and_then(|tree| {
            if let Some(name) = part.to_str().filter(|name| tree.get_name(name).is_some()) {
                return Some(name.to_string());
            }
            tree.iter()
                .filter_map(|entry| entry.name().ok().map(str::to_string))
                .find(|name| same_entry(&dir.join(part), &dir.join(name)))
        });
        // (on into a folder: an entry that is a file is not read for it, whatever its size)
        tree = named.as_deref().zip(tree).and_then(|(name, tree)| {
            let entry = tree.get_name(name)?;
            (entry.kind() == Some(git2::ObjectType::Tree))
                .then(|| repo.find_tree(entry.id()).ok())
                .flatten()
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
    compare(folder, rel, rev).map_err(|e| {
        Problem::Other(
            e.downcast_ref::<git2::Error>()
                .map_or_else(|| e.to_string(), |git| git.message().to_string()),
        )
    })
}

type Failed = Box<dyn std::error::Error>;

fn compare(folder: &Path, rel: &Path, rev: Option<&str>) -> Result<FileDiff, Failed> {
    let repo = Repository::discover(folder)?;
    let place = repo
        .workdir()
        .and_then(real)
        .and_then(|root| Some((real(folder)?.strip_prefix(&root).ok()?.to_path_buf(), root)));
    let Some((prefix, root)) = place else {
        return Ok(FileDiff::default());
    };
    let file = prefix.join(rel);
    let mut options = DiffOptions::new();
    options
        .disable_pathspec_match(true)
        .context_lines(CONTEXT)
        .include_typechange(true);
    let diff = match rev {
        None => {
            let head = repo.head().ok().and_then(|head| head.peel_to_tree().ok());
            let path = head.as_ref().map_or_else(
                || file.clone(),
                |tree| as_git_has_it(&repo, tree, &root, &file),
            );
            // A file the commit has not is new, all of it: read here, from the folder (git
            // is not asked for a file it was never told of: it may spell its name another way).
            // Nothing is read through a link on the way to it: a folder of the vault that
            // was put aside for a link leads anywhere, and what is there is shown in a tab
            // and sent to the agent (`suggest`). Git does not go through one either: to it
            // a file below is not there.
            let linked = through_a_link(&root, &file);
            if head
                .as_ref()
                .is_none_or(|tree| tree.get_path(&path).is_err())
            {
                return if linked {
                    Ok(FileDiff::default())
                } else {
                    all_new(&root.join(&file))
                };
            }
            if !linked
                && std::fs::symlink_metadata(root.join(&file))
                    .is_ok_and(|on_disk| on_disk.is_file() && on_disk.len() > DIFF_MAX)
            {
                let mut large = FileDiff::of_too_large();
                large.kind = Some(Kind::Modified);
                return Ok(large);
            }
            options.pathspec(&path);
            repo.diff_tree_to_workdir(head.as_ref(), Some(&mut options))?
        }
        Some(rev) => {
            let tree = |id: &str| -> Result<git2::Tree<'_>, git2::Error> {
                repo.find_commit(git2::Oid::from_str(id)?)?.tree()
            };
            let (was, is) = match rev {
                // what a pull would bring (`notes_core::git::INCOMING`), as the repository
                // stands now: the commit where the branch and its upstream last met against
                // the upstream's tip — none, where they have none in common: all of the file
                // is new then. Nothing, where nothing waits.
                notes_core::git::INCOMING => {
                    let head = repo.find_reference("HEAD")?;
                    let upstream = head
                        .symbolic_target_bytes()
                        .and_then(|local| upstream(&repo, local))
                        .filter(|upstream| upstream.behind > 0);
                    let (Some(upstream), Some(at)) =
                        (upstream, head.resolve().ok().and_then(|head| head.target()))
                    else {
                        return Ok(FileDiff::default());
                    };
                    let base = repo
                        .merge_base(at, git2::Oid::from_str(&upstream.tip)?)
                        .ok();
                    (
                        base.map(|base| tree(&base.to_string())).transpose()?,
                        tree(&upstream.tip)?,
                    )
                }
                // a commit against the one before it
                _ => {
                    let commit = repo.find_commit(git2::Oid::from_str(rev)?)?;
                    (
                        commit
                            .parent(0)
                            .ok()
                            .map(|before| before.tree())
                            .transpose()?,
                        commit.tree()?,
                    )
                }
            };
            // (the name as the later one spells it, or the earlier one where the file went with it)
            let path = [Some(&is), was.as_ref()]
                .into_iter()
                .flatten()
                .map(|tree| as_git_has_it(&repo, tree, &root, &file))
                .find(|path| {
                    is.get_path(path).is_ok()
                        || was.as_ref().is_some_and(|was| was.get_path(path).is_ok())
                })
                .unwrap_or_else(|| file.clone());
            options.pathspec(&path);
            repo.diff_tree_to_tree(was.as_ref(), Some(&is), Some(&mut options))?
        }
    };
    let Some(delta) = diff.get_delta(0) else {
        return Ok(FileDiff::default());
    };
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
    let large = |file: git2::DiffFile<'_>| {
        !file.id().is_zero()
            && repo
                .odb()
                .and_then(|odb| odb.read_header(file.id()))
                .is_ok_and(|(size, _)| size as u64 > DIFF_MAX)
    };
    if large(delta.old_file()) || large(delta.new_file()) {
        return Ok(told(FileDiff::of_too_large()));
    }
    let Some(patch) = git2::Patch::from_diff(&diff, 0)? else {
        return Ok(told(FileDiff::default()));
    };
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
                    lines
                        .last_mut()
                        .into_iter()
                        .for_each(|last| last.no_newline = true);
                    continue;
                }
                _ => continue,
            };
            lines.push(DiffLine {
                side,
                old: line.old_lineno(),
                new: line.new_lineno(),
                text: text_of(line.content()),
                no_newline: false,
            });
        }
        hunks.push((
            String::from_utf8_lossy(hunk.header())
                .trim_end()
                .to_string(),
            lines,
        ));
    }
    Ok(told(FileDiff::new(hunks)))
}

/// A line as it is shown: without its end, and what is no UTF-8 in it replaced.
fn text_of(line: &[u8]) -> String {
    let line = line.strip_suffix(b"\n").unwrap_or(line);
    String::from_utf8_lossy(line.strip_suffix(b"\r").unwrap_or(line)).into_owned()
}

/// Whether a folder on the way from `root` to `file` (which is below it) is a link: each
/// of them is asked, not the file itself (a link there is told as one: `all_new`).
// ponytail: asked before the file is opened, not while (a folder swapped in between the
// two is followed); open below the root without following links (openat2,
// O_NOFOLLOW_ANY) where that gap matters.
fn through_a_link(root: &Path, file: &Path) -> bool {
    file.ancestors()
        .skip(1)
        .take_while(|folder| !folder.as_os_str().is_empty())
        .any(|folder| {
            std::fs::symlink_metadata(root.join(folder))
                .is_ok_and(|on_disk| on_disk.file_type().is_symlink())
        })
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
        std::fs::read_link(at)?
            .to_string_lossy()
            .into_owned()
            .into_bytes()
    } else if on_disk.is_file() {
        let mut bytes = vec![];
        std::fs::File::open(at)?
            .take(DIFF_MAX + 1)
            .read_to_end(&mut bytes)?;
        bytes
    } else {
        let name = at.file_name().unwrap_or_default().to_string_lossy();
        return Err(notes_core::i18n::tr(
            "“{}” is no file that can be compared: it is neither a file nor a link.",
        )
        .replace("{}", &name)
        .into());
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
    let mut lines: Vec<DiffLine> = bytes
        .strip_suffix(b"\n")
        .unwrap_or(&bytes)
        .split(|b| *b == b'\n')
        .zip(1..)
        .map(|(line, n)| DiffLine {
            side: Side::Added,
            old: None,
            new: Some(n),
            text: text_of(line),
            no_newline: false,
        })
        .collect();
    if !bytes.ends_with(b"\n") {
        lines
            .last_mut()
            .into_iter()
            .for_each(|last| last.no_newline = true);
    }
    // (as git writes the header of such a stretch: a single line without its count)
    let header = if lines.len() == 1 {
        "@@ -0,0 +1 @@".to_string()
    } else {
        format!("@@ -0,0 +1,{} @@", lines.len())
    };
    Ok(new(FileDiff::new(vec![(header, lines)])))
}

/// Whether `a` and `b` name one entry of a folder, spelled two ways (large and small
/// letters, composed ones). The entries themselves, not what they lead to: a link to a
/// file is not that file.
#[cfg(unix)]
fn same_entry(a: &Path, b: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    let entry = |at: &Path| {
        std::fs::symlink_metadata(at)
            .ok()
            .map(|of| (of.dev(), of.ino()))
    };
    entry(a).is_some_and(|a| Some(a) == entry(b))
}

/// (Where the entries of a folder have no numbers to tell them by: by where they are, and
/// never for a link, which leads elsewhere.)
#[cfg(not(unix))]
fn same_entry(a: &Path, b: &Path) -> bool {
    !a.is_symlink() && !b.is_symlink() && real(a).is_some_and(|a| Some(a) == real(b))
}

/// Whether the attributes file at `at` keeps files with Git LFS (its first part is looked at).
fn uses_lfs(at: &Path) -> bool {
    use std::io::Read;
    let mut text = vec![];
    std::fs::File::open(at).is_ok_and(|file| file.take(1 << 16).read_to_end(&mut text).is_ok())
        && String::from_utf8_lossy(&text).contains("filter=lfs")
}

/// Whether the commit of all of the vault leaves `path` of the worktree in `root` alone,
/// and the status tells nothing of it, so that the two agree — as far as the folders say:
/// a repository of its own inside this one (a folder with a `.git`), and what is in it,
/// which is committed there (submodules are not for this version).
///
/// The vault's `.trash` and `.obsidian` are files like any other: whether they are committed
/// is said by the `.gitignore` of the vault.
fn left_alone(root: &Path, path: &Path) -> bool {
    let mut at = root.to_path_buf();
    path.components().any(|part| {
        at.push(part);
        at.join(".git").exists()
    })
}

/// A failure of git as it is told: another program holding the index as that, what else it
/// said in its own words.
pub(crate) fn told(e: git2::Error) -> Problem {
    if e.code() == ErrorCode::Locked {
        return refused(
            "Another git program is working on this repository (its index is locked). Try again when it is done.",
        );
    }
    Problem::Other(e.message().to_string())
}

/// What is not done, and why, in the language of the interface.
pub(crate) fn refused(why: &str) -> Problem {
    Problem::Other(notes_core::i18n::tr(why).to_string())
}

/// The name and the e-mail address git is told for the commits of the repository of the
/// vault in `folder` (in its own settings or the user's), each empty where it is told none.
pub(crate) fn who(folder: &Path) -> (String, String) {
    let config = Repository::discover(folder)
        .and_then(|repo| repo.config())
        .ok();
    let told = |key: &str| {
        config
            .as_ref()
            .and_then(|config| config.get_string(key).ok())
            .unwrap_or_default()
    };
    (told("user.name"), told("user.email"))
}

#[cfg(any(test, feature = "test-hooks"))]
type Between = Box<dyn FnMut(&str) + Send>;

/// What tests do between the steps of what git does in a folder, by folder. Each is held
/// by itself: the list is not, while one of them waits for its test — another folder's
/// steps, and another test's, go on.
#[cfg(any(test, feature = "test-hooks"))]
type Hooks = std::sync::Mutex<Vec<(PathBuf, std::sync::Arc<std::sync::Mutex<Between>>)>>;

#[cfg(any(test, feature = "test-hooks"))]
/// What a test does between two steps of a commit in a folder: another program's doing,
/// at the moment the test names (`between`).
pub(crate) static BETWEEN: Hooks = std::sync::Mutex::new(vec![]);

/// The same for the step `status`, the reading of a repository: on its own, since a
/// repository is read while another step waits for its test.
#[cfg(any(test, feature = "test-hooks"))]
pub(crate) static READING: Hooks = std::sync::Mutex::new(vec![]);

/// Where a test's doing at `step` is kept.
#[cfg(any(test, feature = "test-hooks"))]
pub(crate) fn hooks(step: &str) -> &'static Hooks {
    if step == "status" { &READING } else { &BETWEEN }
}

/// A test does `then` at the steps of what git does in `folder` from now on (`between`
/// calls it with each step's name).
#[cfg(any(test, feature = "test-hooks"))]
pub(crate) fn hooked(step: &str, folder: PathBuf, then: Between) {
    hooks(step)
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .push((folder, std::sync::Arc::new(std::sync::Mutex::new(then))));
}

/// The commit in `folder` is between two of its steps: `step` is done.
pub(crate) fn between(_folder: &Path, _step: &str) {
    #[cfg(any(test, feature = "test-hooks"))]
    {
        // (the hooks of this folder, taken with the list held for that moment alone: one
        // that waits for its test keeps nobody else's step waiting)
        let mine: Vec<_> = hooks(_step)
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .iter()
            .filter(|(of, _)| of == _folder)
            .map(|(_, then)| then.clone())
            .collect();
        for then in mine {
            // (one that is at another step of this folder right now, waiting: not asked twice at once)
            if let Ok(mut then) = then.try_lock() {
                then(_step);
            }
        }
    }
}

/// The bytes git has for the path `path` of a worktree.
fn git_bytes(path: &Path) -> Vec<u8> {
    #[cfg(unix)]
    return std::os::unix::ffi::OsStrExt::as_bytes(path.as_os_str()).to_vec();
    #[cfg(not(unix))]
    return path.to_string_lossy().replace('\\', "/").into_bytes();
}

/// The path git means by these bytes.
pub(crate) fn git_path(bytes: &[u8]) -> PathBuf {
    #[cfg(unix)]
    return PathBuf::from(<std::ffi::OsStr as std::os::unix::ffi::OsStrExt>::from_bytes(bytes));
    #[cfg(not(unix))]
    return PathBuf::from(String::from_utf8_lossy(bytes).into_owned());
}

const OTHER_OPERATION: &str = "The repository is in the middle of another operation (a rebase, a revert…). Finish it with your git tool first.";

/// The repository the vault in `folder` is in, its worktree, and the vault's path below that.
pub(crate) fn place(folder: &Path) -> Result<(Repository, PathBuf, PathBuf), Problem> {
    let repo = Repository::discover(folder).map_err(told)?;
    let place = repo
        .workdir()
        .and_then(real)
        .and_then(|root| Some((real(folder)?.strip_prefix(&root).ok()?.to_path_buf(), root)));
    let Some((prefix, root)) = place else {
        return Err(refused("This vault is not a git repository."));
    };
    Ok((repo, root, prefix))
}

/// Not where another git program is at work on the repository: nothing is begun beside it.
pub(crate) fn unlocked(repo: &Repository) -> Result<(), Problem> {
    if repo
        .index()
        .ok()
        .and_then(|index| index.path().map(|at| at.with_extension("lock")))
        .is_some_and(|lock| lock.exists())
    {
        return Err(refused(
            "Another git program is working on this repository (its index is locked). Try again when it is done.",
        ));
    }
    Ok(())
}

/// Who makes a commit at the second `now`, as git is told (`Problem::NoIdentity`: it is not).
fn author(repo: &Repository, now: i64) -> Result<git2::Signature<'static>, Problem> {
    let config = repo.config().map_err(told)?;
    let known = |key: &str| {
        config
            .get_string(key)
            .ok()
            .filter(|told| !told.trim().is_empty())
    };
    let (Some(name), Some(email)) = (known("user.name"), known("user.email")) else {
        return Err(Problem::NoIdentity);
    };
    // (the time is the caller's; how far the user's clock is from Greenwich is asked of git)
    let offset = repo
        .signature()
        .map_or(0, |now| now.when().offset_minutes());
    git2::Signature::new(&name, &email, &git2::Time::new(now, offset)).map_err(told)
}

/// The branch `branch` is moved from the commit `tip` (none: it has none yet) to `id`, or
/// not at all. Whether it was: not where it stands elsewhere by now, or another branch is
/// checked out.
fn published(
    repo: &Repository,
    branch: &str,
    tip: Option<git2::Oid>,
    id: git2::Oid,
    log: &str,
) -> Result<bool, Problem> {
    if repo
        .find_reference("HEAD")
        .map_err(told)?
        .symbolic_target_bytes()
        != Some(branch.as_bytes())
    {
        return Ok(false);
    }
    let published = match tip {
        Some(tip) => repo.reference_matching(branch, id, true, tip, log),
        // (a first commit: only where the branch has none still)
        None => repo.reference(branch, id, false, log),
    };
    match published {
        Ok(_) => Ok(true),
        Err(e) if matches!(e.code(), ErrorCode::Modified | ErrorCode::Exists) => Ok(false),
        Err(e) => Err(told(e)),
    }
}

/// The short name of the commit `id`.
fn short(repo: &Repository, id: git2::Oid) -> String {
    repo.find_object(id, None)
        .and_then(|commit| commit.short_id())
        .ok()
        .and_then(|short| short.as_str().ok().map(str::to_string))
        .unwrap_or_else(|| id.to_string())
}

/// The paths `index` holds in conflict, as git has them, each once.
pub(crate) fn conflicts(index: &git2::Index) -> Vec<PathBuf> {
    let mut paths: Vec<PathBuf> = index
        .iter()
        .filter(|entry| (entry.flags >> 12) & 3 != 0)
        .map(|entry| git_path(&entry.path))
        .collect();
    paths.dedup();
    paths
}

/// The commits that are being merged into the one checked out (git's `MERGE_HEAD`); none:
/// no merge is going on.
fn merge_heads(repo: &Repository) -> Vec<git2::Oid> {
    std::fs::read_to_string(repo.path().join("MERGE_HEAD"))
        .unwrap_or_default()
        .lines()
        .filter_map(|line| git2::Oid::from_str(line.trim()).ok())
        .collect()
}

/// Not where one of `paths` (as git has them) is a file git is told to change on its way in
/// or out — through a filter (`filter=lfs`, or any other program), or into another encoding
/// (`working-tree-encoding`): none of that is done here. `rules`: where the rules for that
/// are read (the `.gitattributes` of the worktree, or of the index of `repo` alone). `why`:
/// what is said then, before the names of the first of them.
fn fit(
    repo: &Repository,
    root: &Path,
    prefix: &Path,
    paths: &[PathBuf],
    rules: git2::AttrCheckFlags,
    why: &str,
) -> Result<(), Problem> {
    let mut unfit: Vec<(String, String)> = vec![];
    for path in paths {
        for attribute in ["filter", "working-tree-encoding"] {
            if let git2::AttrValue::String(how) =
                git2::AttrValue::from_string(repo.get_attr(path, attribute, rules).map_err(told)?)
            {
                unfit.push((
                    notes_core::paths::rel_str(
                        held(root, path).strip_prefix(prefix).unwrap_or(path),
                    ),
                    format!("{attribute}={how}"),
                ));
            }
        }
    }
    let Some((_, how)) = unfit.first() else {
        return Ok(());
    };
    Err(Problem::Other(format!(
        "{} {}",
        notes_core::i18n::tr(why).replace("{}", how),
        some(unfit.iter().map(|(name, _)| name.as_str()))
    )))
}

/// The first few of `names`, as a list to read.
fn some<'a>(names: impl Iterator<Item = &'a str>) -> String {
    let all: Vec<&str> = names.collect();
    format!(
        "{}{}",
        all[..all.len().min(5)].join(", "),
        if all.len() > 5 { ", …" } else { "" }
    )
}

/// A commit that was made (`commit`).
pub(crate) struct Made {
    pub(crate) id: String,
    pub(crate) short: String,
    /// what could not be done after it: git's index brought up to date
    pub(crate) note: Option<String>,
}

/// The message a commit of `repo` has that is asked for with `message`, and whether it
/// concludes a merge: what `commit` commits with, and what whoever is asked for a commit
/// is shown before (`crate::query`).
pub(crate) fn message_of(repo: &Repository, message: &str) -> Result<(String, bool), Problem> {
    // (every state but the plain one: a merge, a cherry-pick, a revert, a rebase, a bisect,
    // a mailbox being applied)
    let merging = match repo.state() {
        RepositoryState::Clean => false,
        // (the commit that concludes it: see `commit`)
        RepositoryState::Merge => true,
        _ => return Err(refused(OTHER_OPERATION)),
    };
    // (as git tidies a message: no blanks at the ends of its lines, one line end at its end.
    // Nothing is taken for a comment: a line of Markdown may begin with `#`)
    let message = git2::message_prettify(message, None).map_err(told)?;
    // (a merge has a message of its own where none is typed: the one git wrote down for it,
    // without the lines that are for its reader alone)
    let message = if merging && message.trim().is_empty() {
        git2::message_prettify(
            repo.message().unwrap_or_else(|_| "Merge".to_string()),
            Some(b'#'),
        )
        .map_err(told)?
    } else {
        message
    };
    if message.trim().is_empty() {
        return Err(refused("A commit needs a message that says what changed."));
    }
    Ok((message, merging))
}

/// Commit all of the vault in `folder` as it is on disk, with `message`, as made at the
/// second `now`.
///
/// Everything of the vault that the status tells as changed is in it — new files, changed
/// ones, and those that are gone — and nothing else: no ignored file, nothing the status
/// leaves alone (`left_alone`, and every submodule, which is committed as it is staged),
/// and of a larger repository nothing outside the vault's folder. What was staged of those by other means stays staged, and is
/// in no commit made here. So the commit holds the vault as it is on disk at this moment:
/// what changed since the status was shown is in it.
///
/// While a merge is going on (`merge` stopped at conflicts, or another program began one),
/// the commit concludes it: it is of the whole repository as the index has it, with the
/// vault as it is on disk, has the commits that were merged as its further parents and,
/// where no message is given, the one git wrote down for the merge; what git kept of the
/// merge is cleared away after it. Not while a file is in conflict still, wherever it is.
///
/// Nothing is committed where there is nothing to say (no message), nothing to commit,
/// nobody to name as its author (`Problem::NoIdentity`), another operation going on (a
/// rebase, a revert…), no branch to commit on, or a file that goes through a filter of git's that cannot be run here (Git
/// LFS: its file would be committed whole, where git keeps a pointer). Git's hooks are not
/// run: libgit2 has none.
///
/// The order of its steps, which is git's own:
/// 1. the branch that is checked out and the commit it stands at are taken together;
/// 2. the vault is staged, in git's index on disk, once nothing keeps it from being
///    committed (a commit that is not made after that leaves its files staged);
/// 3. the tree — the last commit's, with the vault's folder as it is staged — and the commit
///    are written as objects no branch names yet (which harms nothing where the rest fails);
/// 4. that branch is moved from that commit to the new one, or not at all: where it stands
///    elsewhere by now, or another branch is checked out, nothing is committed.
pub(crate) fn commit(folder: &Path, message: &str, now: i64) -> Result<Made, Problem> {
    let (repo, root, prefix) = place(folder)?;
    // (the vault's folder was taken away and something else put in its place: no folder to commit)
    if !root.join(&prefix).is_dir() {
        return Err(refused(
            "The vault's folder is no folder any more: there is nothing of it to commit.",
        ));
    }
    let (message, merging) = message_of(&repo, message)?;
    // A commit made with no branch checked out belongs to none, and is hard to find again
    // once another is checked out: not made here, where no branch can be made for it.
    let detached = || {
        refused(
            "No branch is checked out (a detached HEAD): a commit made now would belong to no branch. Check out a branch with your git tool first.",
        )
    };
    let branch = repo
        .find_reference("HEAD")
        .map_err(told)?
        .symbolic_target_bytes()
        .and_then(|name| std::str::from_utf8(name).ok().map(str::to_string))
        .ok_or_else(detached)?;
    // (none: the branch has no commit yet, and this is its first)
    let tip = match repo.refname_to_id(&branch) {
        Ok(tip) => Some(tip),
        Err(e) if e.code() == ErrorCode::NotFound => None,
        Err(e) => return Err(told(e)),
    };
    let parent = tip
        .map(|tip| repo.find_commit(tip))
        .transpose()
        .map_err(told)?;
    let base = match &parent {
        Some(parent) => parent.tree().map_err(told)?,
        None => repo
            .find_tree(
                repo.treebuilder(None)
                    .and_then(|empty| empty.write())
                    .map_err(told)?,
            )
            .map_err(told)?,
    };
    unlocked(&repo)?;
    // (a merge is concluded also where it changed nothing)
    if !merging && changes(&repo, &root, &prefix).map_err(told)?.is_empty() {
        return Err(refused(
            "Nothing changed since the last commit: there is nothing to commit.",
        ));
    }
    let config = repo.config().map_err(told)?;
    let author = author(&repo, now)?;

    // Which paths git has are the vault's: those below its folder as git spells it, where
    // that name is of plain letters (compared without their case where the repository does
    // not tell it); else by where the path is on disk (`held`), as the status does.
    let folds = config.get_bool("core.ignorecase").unwrap_or(false);
    let spelled = as_git_has_it(&repo, &base, &root, &prefix);
    let plain: Option<Vec<String>> = spelled
        .components()
        .map(|c| {
            if let Component::Normal(part) = c {
                part.to_str()
                    .filter(|part| part.is_ascii())
                    .map(str::to_string)
            } else {
                None
            }
        })
        .collect();
    let in_vault = |path: &Path| match &plain {
        Some(folder) => {
            let mut parts = path.components();
            folder.iter().all(|of| {
                parts
                    .next()
                    .and_then(|part| part.as_os_str().to_str())
                    .is_some_and(|part| {
                        if folds {
                            part.eq_ignore_ascii_case(of)
                        } else {
                            part == of
                        }
                    })
            })
        }
        None => held(&root, path).starts_with(&prefix),
    };

    // 2. Staged: in this index, which is written once nothing keeps the commit from being made.
    let mut index = repo.index().map_err(told)?;
    index.read(true).map_err(told)?;
    // A merge is concluded once nothing of it is in conflict any more, in the vault or
    // outside it: the commit is of the whole repository then.
    let left = if merging { conflicts(&index).len() } else { 0 };
    if left > 0 {
        return Err(Problem::Other(notes_core::i18n::tr("{} files are still in conflict. Mark each as resolved first (outside the vault: with your git tool).").replace("{}", &left.to_string())));
    }
    // A file of the vault that git holds in conflict — also where no merge is going on any
    // more: after a stash that did not apply, say — has the marks of both sides in it, and
    // is not committed so: nothing is, until it is settled.
    let conflicted: Vec<String> = index
        .iter()
        .filter(|entry| (entry.flags >> 12) & 3 != 0)
        .map(|entry| git_path(&entry.path))
        .filter(|path| in_vault(path))
        .map(|path| {
            notes_core::paths::rel_str(held(&root, &path).strip_prefix(&prefix).unwrap_or(&path))
        })
        .collect();
    if let Some(first) = conflicted.first() {
        return Err(Problem::Other(notes_core::i18n::tr("“{}” has a conflict that is not settled. Settle it with your git tool first: nothing is committed while a file holds both sides of a conflict.").replace("{}", first)));
    }
    // what the index has of the vault now, to tell afterwards what the staging changed
    let before: HashMap<Vec<u8>, (git2::Oid, u32)> = index
        .iter()
        .filter(|entry| in_vault(&git_path(&entry.path)))
        .map(|entry| (entry.path, (entry.id, entry.mode)))
        .collect();
    // ponytail: a submodule is committed as git's index has it (also where its folder is
    // gone, which is no deletion to commit), not put back to what the last commit had
    let links: Vec<PathBuf> = index
        .iter()
        .filter(|entry| entry.mode == u32::from(git2::FileMode::Commit))
        .map(|entry| git_path(&entry.path))
        .collect();
    let ours = |path: &Path| {
        in_vault(path)
            && !links.iter().any(|link| path.starts_with(link))
            && !left_alone(&root, path)
    };
    // The vault's files: what git has and the folder has changed or has no more, then what
    // git was never told of. Git's own matching narrows that to the folder where its name
    // can be no pattern; which paths are taken is said here in every case.
    let exact = plain
        .as_ref()
        .filter(|folder| {
            !folder.is_empty()
                && !folder
                    .iter()
                    .any(|part| part.contains(['*', '?', '[', ']', '\\']))
        })
        .map(|folder| folder.join("/"));
    let (spec, flags) = match &exact {
        Some(folder) => (
            folder.as_str(),
            git2::IndexAddOption::DISABLE_PATHSPEC_MATCH,
        ),
        None => ("*", git2::IndexAddOption::DEFAULT),
    };
    // (0: staged; 1: left as it is)
    let mut take = |path: &Path, _: &[u8]| i32::from(!ours(path));
    index.update_all([spec], Some(&mut take)).map_err(told)?;
    index
        .add_all([spec], flags, Some(&mut take))
        .map_err(told)?;
    // What that changed in the index: the files that are staged anew, and (none) those it
    // has no more. This is what is committed beyond the last commit.
    let mut staged: Vec<(Vec<u8>, Option<git2::IndexEntry>)> = index
        .iter()
        .filter(|entry| before.get(&entry.path) != Some(&(entry.id, entry.mode)))
        .map(|entry| (entry.path.clone(), Some(entry)))
        .collect();
    staged.extend(
        before
            .keys()
            .filter(|path| index.get_path(&git_path(path), 0).is_none())
            .map(|path| (path.clone(), None)),
    );
    staged.retain(|(path, _)| in_vault(&git_path(path)));
    // A file that git is told to change on its way in — through a filter (`filter=lfs`, or
    // any other program), or into another encoding (`working-tree-encoding`) — would be
    // committed as it is on disk, since none of that is done here: where git keeps a small
    // pointer to a large file, the large file itself. Not committed at all, then. (A file
    // that is gone is committed as gone: nothing of it is read.)
    // A file of the merge that was settled and holds git's marks now — put back, by an
    // undo, after it was marked as settled — is not committed so: the marks were looked for
    // when it was settled, and what is staged here is another text. (One that was settled
    // with its marks, on purpose, is not staged anew: it is as it was settled.)
    if merging {
        let settled = match (&parent, &merge_heads(&repo)[..]) {
            (Some(ours), [theirs]) => of_merge(&repo, ours, *theirs)
                .ok()
                .map(|(_, conflicted)| conflicted),
            _ => None,
        };
        for (path, entry) in &staged {
            let (path, Some(entry)) = (git_path(path), entry) else {
                continue;
            };
            // (where the files of the merge cannot be told: every file that is staged)
            if settled
                .as_ref()
                .is_none_or(|settled| settled.contains(&path))
                && repo
                    .find_blob(entry.id)
                    .is_ok_and(|text| has_marks(&repo, &path, text.content()))
            {
                let name = notes_core::paths::rel_str(
                    held(&root, &path).strip_prefix(&prefix).unwrap_or(&path),
                );
                return Err(Problem::Other(notes_core::i18n::tr("“{}” has conflict markers (<<<<<<<, >>>>>>>) that were not in it when it was marked as resolved. Edit them away, or use “Git: Mark file resolved (keep conflict markers)”.").replace("{}", &name)));
            }
        }
    }
    let taken: Vec<PathBuf> = staged
        .iter()
        .filter(|(_, entry)| entry.is_some())
        .map(|(path, _)| git_path(path))
        .collect();
    fit(
        &repo,
        &root,
        &prefix,
        &taken,
        git2::AttrCheckFlags::FILE_THEN_INDEX,
        "These files are kept through a git filter the app cannot run ({}), and would be committed as they are, unfiltered. Commit them with your git tool, or leave them out with .gitignore:",
    )?;
    index.write().map_err(told)?;
    // 3. The tree: the last commit's, with the vault's folder as it is staged now. Nothing
    // that git has outside the vault is in this index any more when its tree is written:
    // whatever is staged there, or in conflict, is not read for the commit, nor changed.
    // (A merge is of the whole repository, and so is its commit: all of the index, which
    // holds what the merge brought, and the vault as it is staged now.)
    let tree = if merging {
        repo.find_tree(index.write_tree().map_err(told)?)
            .map_err(told)?
    } else {
        let of_vault: Vec<git2::IndexEntry> = index
            .iter()
            .filter(|entry| in_vault(&git_path(&entry.path)))
            .collect();
        index.clear().map_err(told)?;
        for entry in &of_vault {
            index.add(entry).map_err(told)?;
        }
        let all = repo
            .find_tree(index.write_tree().map_err(told)?)
            .map_err(told)?;
        if prefix.as_os_str().is_empty() {
            all
        } else {
            let spelled = as_git_has_it(&repo, &all, &root, &prefix);
            let folder = all.get_path(&spelled).ok().map(|folder| folder.id());
            let parts: Vec<&std::ffi::OsStr> =
                spelled.components().map(|part| part.as_os_str()).collect();
            repo.find_tree(grafted(&repo, Some(&base), &parts, folder).map_err(told)?)
                .map_err(told)?
        }
    };
    between(folder, "staged");

    // The commit, on no branch yet: of the last one, and in a merge of what was merged into it.
    let mut parents: Vec<git2::Commit<'_>> = parent.into_iter().collect();
    if merging {
        let merged = merge_heads(&repo);
        if merged.is_empty() {
            return Err(refused("No merge is in progress."));
        }
        for id in merged {
            parents.push(repo.find_commit(id).map_err(told)?);
        }
    }
    let id = repo
        .commit(
            None,
            &author,
            &author,
            &message,
            &tree,
            &parents.iter().collect::<Vec<_>>(),
        )
        .map_err(told)?;
    between(folder, "made");

    // 4. The branch moves from where it stood to the commit, or nothing does.
    let log = format!(
        "commit{}: {}",
        if tip.is_none() {
            " (initial)"
        } else if merging {
            " (merge)"
        } else {
            ""
        },
        message.lines().next().unwrap_or_default()
    );
    if !published(&repo, &branch, tip, id, &log)? {
        return Err(refused(
            "The repository changed meanwhile (another program committed or checked out a branch). Nothing was committed; try again.",
        ));
    }
    between(folder, "published");
    // (the merge is concluded: what git kept of it below `.git` is taken away)
    let kept = if merging {
        repo.cleanup_state().err()
    } else {
        None
    };

    let note = kept.map(|why| notes_core::i18n::tr("The merge was committed, but what git kept of it could not be cleared away ({}): git still tells a merge in progress. Abort that one; the commit stands.").replace("{}", why.message()));
    Ok(Made {
        id: id.to_string(),
        short: short(&repo, id),
        note,
    })
}

/// The tree `base` (none: an empty one) with the tree `folder` at the path `parts` below it
/// (none: with nothing there), whatever was at that path or on the way to it before — a
/// file where a folder is now is replaced. A folder that is left empty by it is not kept.
fn grafted(
    repo: &Repository,
    base: Option<&git2::Tree<'_>>,
    parts: &[&std::ffi::OsStr],
    folder: Option<git2::Oid>,
) -> Result<git2::Oid, git2::Error> {
    let Some((first, rest)) = parts.split_first() else {
        return folder.map_or_else(|| repo.treebuilder(None)?.write(), Ok);
    };
    let name = Path::new(first);
    let mut tree = repo.treebuilder(base)?;
    let child = if rest.is_empty() {
        folder
    } else {
        let below = base
            .and_then(|base| base.get_path(name).ok())
            .filter(|entry| entry.kind() == Some(git2::ObjectType::Tree))
            .and_then(|entry| repo.find_tree(entry.id()).ok());
        let below = grafted(repo, below.as_ref(), rest, folder)?;
        (!repo.find_tree(below)?.is_empty()).then_some(below)
    };
    match child {
        Some(child) => drop(tree.insert(name, child, i32::from(git2::FileMode::Tree))?),
        None if tree.get(name)?.is_some() => tree.remove(name)?,
        None => {}
    }
    tree.write()
}

/// Git is told who makes the commits of the repository of the vault in `folder`: in the
/// repository's own settings, which leaves the user's as they are.
pub(crate) fn identify(folder: &Path, name: &str, email: &str) -> Result<(), Problem> {
    let (name, email) = (name.trim(), email.trim());
    if name.is_empty()
        || email.is_empty()
        || [name, email]
            .iter()
            .any(|told| told.contains(['<', '>', '\n', '\r']))
    {
        return Err(refused(
            "A name and an e-mail address are both needed, without <, > or line breaks.",
        ));
    }
    let repo = Repository::discover(folder).map_err(told)?;
    let mut own = repo
        .config()
        .and_then(|config| config.open_level(git2::ConfigLevel::Local))
        .map_err(told)?;
    own.set_str("user.name", name)
        .and_then(|()| own.set_str("user.email", email))
        .map_err(told)
}

/// The vault's folder `folder` is made a repository, with no commit yet (the first is made
/// as every other). Its first branch is called as git is set up to call one, else `main`.
/// Not where the folder is in a repository already, its own or one around it.
pub(crate) fn init(folder: &Path) -> Result<(), Problem> {
    // (only where there is none: a repository around it that cannot be read is one all the same)
    match Repository::discover(folder) {
        Ok(_) => return Err(refused("This folder is in a git repository already.")),
        Err(e) if e.code() == ErrorCode::NotFound => {}
        Err(e) => return Err(told(e)),
    }
    let branch = git2::Config::open_default()
        .and_then(|config| config.get_string("init.defaultBranch"))
        .ok()
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| "main".to_string());
    Repository::init_opts(
        folder,
        git2::RepositoryInitOptions::new()
            .initial_head(&branch)
            .no_reinit(true),
    )
    .map(drop)
    .map_err(told)
}

/// The remote `origin` of the repository of the vault in `folder` is at `url` from now on:
/// made where there is none. Nothing is sent or fetched.
pub(crate) fn set_remote(folder: &Path, url: &str) -> Result<(), Problem> {
    let url = url.trim();
    // (an address with a host in it: `https:///notes.git` has none)
    // (after who signs in, and before the port)
    let https = url.starts_with("https://") && !host(url).is_empty();
    if !(https || crate::net::by_ssh(url, crate::net::SSH)) || url.contains(char::is_whitespace) {
        return Err(crate::net::unspoken(crate::net::SSH));
    }
    let repo = Repository::discover(folder).map_err(told)?;
    match repo.find_remote("origin") {
        Ok(_) => repo.remote_set_url("origin", url),
        Err(_) => repo.remote("origin", url).map(drop),
    }
    .map_err(told)
}

/// The paths a merge writes: those that are not the same in the commit checked out (its
/// tree `ours`; none: there is no commit yet) and in what the merge comes to (`merged`, the
/// two sides merged in memory), and those `merged` holds in conflict. As git has them, in
/// their order. A file both sides have alike is none of them, whatever the two began with:
/// the merge leaves it alone, and so does all that is done about a merge here.
fn written(
    repo: &Repository,
    ours: Option<&git2::Tree<'_>>,
    merged: &git2::Index,
) -> Result<Vec<PathBuf>, git2::Error> {
    let diff = repo.diff_tree_to_index(ours, Some(merged), None)?;
    let mut paths: Vec<PathBuf> = diff
        .deltas()
        .flat_map(|delta| {
            [
                delta.old_file().path().map(Path::to_path_buf),
                delta.new_file().path().map(Path::to_path_buf),
            ]
        })
        .flatten()
        .collect();
    paths.extend(conflicts(merged));
    paths.sort();
    paths.dedup();
    Ok(paths)
}

/// Not where one of `paths`, which a merge would write, has a staged change (`staged`:
/// git's index, against the commit checked out, `ours`): the worktree may be as the commit
/// has it all the same, so the checkout would see nothing in its way, and the index would
/// be written over. Said with the names of the first of them.
// ponytail: all else that stands in a merge's way (a changed file, one git knows nothing
// of) is the safe checkout's to find (`safely`), which writes nothing where it does
fn unstaged(
    repo: &Repository,
    ours: Option<&git2::Tree<'_>>,
    staged: &git2::Index,
    paths: &[PathBuf],
) -> Result<(), Problem> {
    let among = |path: Option<&Path>| {
        path.filter(|path| paths.binary_search_by(|of| of.as_path().cmp(path)).is_ok())
            .map(notes_core::paths::rel_str)
    };
    let diff = repo
        .diff_tree_to_index(ours, Some(staged), None)
        .map_err(told)?;
    let held: Vec<String> = diff
        .deltas()
        .filter_map(|delta| {
            among(delta.new_file().path()).or_else(|| among(delta.old_file().path()))
        })
        .collect();
    if !held.is_empty() {
        return Err(Problem::Other(notes_core::i18n::tr("Files the merge would change have staged changes of their own ({}). Commit or unstage them with your git tool first.").replace("{}", &some(held.iter().map(String::as_str)))));
    }
    Ok(())
}

/// How files are checked out here: none is written over that has something the repository
/// does not have — a change, or a file git knows nothing of, also an ignored one. The
/// paths that stand in the way are put into `way`; where there is one, nothing is written
/// at all (libgit2 looks at every file before it writes the first).
fn safely(way: &mut Vec<String>) -> git2::build::CheckoutBuilder<'_> {
    let mut how = git2::build::CheckoutBuilder::new();
    how.safe()
        .overwrite_ignored(false)
        .notify_on(git2::CheckoutNotificationType::CONFLICT)
        .notify(move |_, path, _, _, _| {
            way.extend(path.map(notes_core::paths::rel_str));
            true
        });
    how
}

/// What a checkout came to: where files stood in its way, that is said with their names.
fn checked(done: Result<(), git2::Error>, way: &[String]) -> Result<(), Problem> {
    match done {
        Ok(()) => Ok(()),
        Err(e) if way.is_empty() => Err(told(e)),
        Err(_) => Err(in_the_way(way)),
    }
}

/// Nothing is merged: the files `way` stand in its way.
fn in_the_way(way: &[String]) -> Problem {
    Problem::Other(notes_core::i18n::tr("A file stands where the merge would put one, or has changes the merge would overwrite ({}). Move it away or commit it first; nothing was changed.").replace("{}", &some(way.iter().map(String::as_str))))
}

/// The files of the worktree and git's index are made those of the commit (or tree)
/// `target`, safely (`safely`).
fn check_out(repo: &Repository, target: &git2::Object<'_>) -> Result<(), Problem> {
    let mut way = vec![];
    let done = repo.checkout_tree(target, Some(&mut safely(&mut way)));
    checked(done, &way)
}

/// The files at `paths` — those a merge wrote (`written`) — are made those of `commit`
/// again, in git's index and in the worktree, whatever they hold: as it has them, and gone
/// where it has none. No other path is touched. This is what writes over a file without a
/// look at what it holds: for a merge that is given up (the user was asked).
///
/// The files are libgit2's to write and to take away, not this code's, by their paths: a
/// folder on the way that was made a link meanwhile is not followed out of the worktree.
fn restore(repo: &Repository, commit: &git2::Commit<'_>, paths: &[PathBuf]) -> Result<(), Problem> {
    // (a checkout that is given no path takes every file there is)
    if paths.is_empty() {
        return Ok(());
    }
    let tree = commit.tree().map_err(told)?;
    // What the user put where a file of the merge was is not the merge's to take away: a
    // folder with something in it at the path of a file, or a file where a folder was on
    // the way to one, would go with the checkout (it clears the path for what it writes).
    // Looked at before anything is written; a link on the way is left to libgit2, which
    // does not follow it.
    let root = repo
        .workdir()
        .ok_or_else(|| refused("This vault is not a git repository."))?;
    let kind = |path: &Path| {
        std::fs::symlink_metadata(root.join(path))
            .ok()
            .map(|meta| meta.file_type())
    };
    let full = |path: &Path| {
        kind(path).is_some_and(|kind| kind.is_dir())
            && std::fs::read_dir(root.join(path)).is_ok_and(|mut held| held.next().is_some())
    };
    let file = |path: &Path| kind(path).is_some_and(|kind| !kind.is_dir() && !kind.is_symlink());
    let way: Vec<String> = paths
        .iter()
        .filter_map(|path| {
            if full(path) {
                Some(path.as_path())
            } else {
                path.ancestors()
                    .skip(1)
                    .find(|above| !above.as_os_str().is_empty() && file(above))
            }
        })
        .map(notes_core::paths::rel_str)
        .collect();
    if !way.is_empty() {
        return Err(Problem::Other(notes_core::i18n::tr("Something was put where the merge wrote a file ({}), and would be lost. Move it away first; nothing was changed.").replace("{}", &some(way.iter().map(String::as_str)))));
    }
    let mut index = repo.index().map_err(told)?;
    index.read(true).map_err(told)?;
    let zero = git2::IndexTime::new(0, 0);
    let mut back = git2::build::CheckoutBuilder::new();
    back.force()
        .remove_untracked(true)
        .remove_ignored(true)
        .disable_pathspec_match(true);
    for path in paths {
        drop(index.conflict_remove(path));
        match tree.get_path(path) {
            Ok(entry) if entry.kind() != Some(git2::ObjectType::Tree) => index
                .add(&git2::IndexEntry {
                    ctime: zero,
                    mtime: zero,
                    dev: 0,
                    ino: 0,
                    mode: entry.filemode().cast_unsigned(),
                    uid: 0,
                    gid: 0,
                    file_size: 0,
                    id: entry.id(),
                    flags: 0,
                    flags_extended: 0,
                    path: git_bytes(path),
                })
                .map_err(told)?,
            _ => drop(index.remove_path(path)),
        }
        back.path(path);
    }
    index.write().map_err(told)?;
    repo.checkout_tree(commit.as_object(), Some(&mut back))
        .map_err(told)
}

/// What the branch `branch` (`refs/heads/…`) is set up to follow: (the remote, its branch
/// there by its whole name). None: it follows none (or one of this repository).
///
/// For what is shown: not where it is set up to follow a branch of this repository
/// (`branch.….remote = .`), which is no remote to speak to — told from following none
/// where a remote is spoken to (`follows`).
pub(crate) fn followed(repo: &Repository, branch: &str) -> Option<(String, String)> {
    let name = branch.strip_prefix("refs/heads/")?;
    let config = repo.config().ok()?;
    let set = |key: &str| {
        config
            .get_string(&format!("branch.{name}.{key}"))
            .ok()
            .filter(|set| !set.is_empty())
    };
    Some((set("remote").filter(|remote| remote != ".")?, set("merge")?))
}

/// What the branch `branch` (`refs/heads/…`) of `repo` is set up to follow, for what is
/// asked of a remote: (the remote, its branch there by its whole name); none: it is set up
/// to follow nothing at all. Not (Err) where it follows a branch of this repository
/// (`branch.….remote = .`: nothing is fetched, pulled or pushed for it here, and what it
/// follows is not set up anew), nor where it is set up by half: neither is following none.
pub(crate) fn follows(
    repo: &Repository,
    branch: &str,
) -> Result<Option<(String, String)>, Problem> {
    let name = branch.strip_prefix("refs/heads/").unwrap_or(branch);
    let config = repo
        .config()
        .and_then(|mut config| config.snapshot())
        .map_err(told)?;
    let set = |key: &str| {
        config
            .get_string(&format!("branch.{name}.{key}"))
            .ok()
            .filter(|set| !set.is_empty())
    };
    match (set("remote"), set("merge")) {
        (None, None) => Ok(None),
        (Some(here), _) if here == "." => Err(refused(
            "This branch follows a branch of this repository, not one of a remote: fetching, pulling and pushing it are not supported here. Use your git tool.",
        )),
        (Some(remote), Some(theirs)) => Ok(Some((remote, theirs))),
        _ => Err(refused(
            "This branch is set up to follow a branch only by half (branch.<name>.remote without branch.<name>.merge, or the other way round). Set that right with your git tool.",
        )),
    }
}

/// The branch `branch` of `repo` follows the branch `theirs` of `remote` from now on (both
/// by their whole names), unless it was given something to follow meanwhile (false).
pub(crate) fn follow(
    repo: &Repository,
    branch: &str,
    remote: &str,
    theirs: &str,
) -> Result<bool, Problem> {
    let name = branch.strip_prefix("refs/heads/").unwrap_or(branch);
    let mut own = repo
        .config()
        .and_then(|config| config.open_level(git2::ConfigLevel::Local))
        .map_err(told)?;
    // (only where it still follows none: what another program set meanwhile stays)
    if ["remote", "merge"]
        .iter()
        .any(|key| own.get_entry(&format!("branch.{name}.{key}")).is_ok())
    {
        return Ok(false);
    }
    own.set_str(&format!("branch.{name}.remote"), remote)
        .and_then(|()| own.set_str(&format!("branch.{name}.merge"), theirs))
        .map_err(told)?;
    Ok(true)
}

/// The address `url` in its parts, as far as they are told apart here: (who signs in
/// there, where it says so; the host with its port; what follows them). The host and who
/// signs in stand between `://` and the first `/`, `?` or `#`, and who signs in is all of
/// that up to its last `@` — whatever letters it is of (a name may have a `'` in it, a
/// password an `@`). None: it is no address with a `://`.
///
/// The one place an address is taken apart: for what is shown of a remote (`unsigned`),
/// for what is kept out of all that is told (`crate::net::Wire`), and for the host of a
/// remote that is set (`set_remote`).
pub(crate) fn address(url: &str) -> Option<(Option<&str>, &str, &str)> {
    let rest = &url[url.find("://")? + 3..];
    let (authority, after) = rest.split_at(rest.find(['/', '?', '#']).unwrap_or(rest.len()));
    Some(match authority.rsplit_once('@') {
        Some((signs, host)) => (Some(signs), host, after),
        None => (None, authority, after),
    })
}

/// The address `url` of a remote as it is shown, and as it is told to anybody (the panel,
/// the agent's endpoint): how it is spoken to, its host and its path, made anew of those
/// parts (no stretch of what was written is shown as it stands, whatever letters and
/// blanks are in it). Not who signs in there, and nothing after the path: what follows a
/// `?` or a `#` may be a token as well, and says nothing the user needs. An address
/// without `://` is a folder, and has nobody to sign in.
pub(crate) fn shown(url: &str) -> String {
    match (url.split_once("://"), address(url)) {
        (Some((how, _)), Some((_, host, after))) => format!(
            "{how}://{host}{}",
            &after[..after.find(['?', '#']).unwrap_or(after.len())]
        ),
        _ => url.to_string(),
    }
}

#[cfg(any(test, feature = "test-hooks"))]
/// A test talks to a server of its own on this machine, which has no certificate
/// (`crate::test_hooks::Server`): `http://` to this machine is spoken as `https://` is.
pub(crate) static PLAIN_HTTP: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// Whether the address `url` is one of a remote that is signed in at: `https://` alone —
/// what signs in is sent over no other line.
pub(crate) fn signed_in_at(url: &str) -> bool {
    #[cfg(any(test, feature = "test-hooks"))]
    if PLAIN_HTTP.load(std::sync::atomic::Ordering::Relaxed)
        && ["http://127.0.0.1:", "http://localhost:", "http://[::1]:"]
            .iter()
            .any(|own| shown(url).starts_with(own))
    {
        return true;
    }
    url.get(..8)
        .is_some_and(|how| how.eq_ignore_ascii_case("https://"))
}

/// The host of the address `url` as a sign-in is kept for it: with its port where the
/// address names another than the usual one (another port is another server), in small
/// letters. None: it is no
/// address that is signed in at (`signed_in_at`), or has no host.
pub(crate) fn site(url: &str) -> Option<String> {
    let (_, host, _) = address(url).filter(|_| signed_in_at(url))?;
    // (the port every such address has unsaid is not said here either: one name for a
    // host, however its address is written)
    let usual = if url
        .get(..5)
        .is_some_and(|how| how.eq_ignore_ascii_case("http:"))
    {
        ":80"
    } else {
        ":443"
    };
    let host = host.to_ascii_lowercase();
    Some(
        host.strip_suffix(usual)
            .filter(|name| !name.contains(':') || name.ends_with(']'))
            .unwrap_or(&host)
            .to_string(),
    )
    .filter(|host| !host.is_empty())
}

/// The account of the password store that what signs in at `site` is kept under.
pub(crate) fn account(site: &str) -> String {
    format!("git:{site}")
}

/// The account of the password store that what signs in at `site` is kept under: for
/// every vault (`account`), or for the vault kept under the path `vault` alone. That path
/// as the settings keep it (`settings::below_base`): whole, or where a base folder is named
/// and the vault is below it, without it, so that the account is the same one where the
/// base has moved to.
pub(crate) fn account_for(site: &str, vault: Option<&Path>) -> String {
    match vault {
        // (a host has no blank in it: where the host ends is told without a doubt)
        Some(vault) => format!(
            "git:{site} vault:{}",
            notes_core::settings::below_base(vault).to_string_lossy()
        ),
        None => account(site),
    }
}

/// The host of the address `url`, without its port; empty where it has none.
pub(crate) fn host(url: &str) -> &str {
    let host = address(url).map_or("", |(_, host, _)| host);
    if host.starts_with('[') {
        host.split(']')
            .next()
            .unwrap_or_default()
            .trim_start_matches('[')
    } else {
        host.split(':').next().unwrap_or_default()
    }
}

/// Whether an address in a running text ends before `c`: at a blank, at what closes a
/// bracket or a quotation around it, at what separates it from the next thing, and at
/// any character that controls. (A short list, and all of it: what is not on it is taken
/// for part of the address — and of what is dropped from it.)
fn ends_an_address(c: char) -> bool {
    c.is_whitespace()
        || c.is_control()
        || matches!(
            c,
            '<' | '>' | '"' | '\'' | '`' | ',' | ';' | ')' | ']' | '}'
        )
}

/// `text` without what an address in it may hold that is for nobody to read: who signs in
/// there (`https://user:token@host/…` is `https://host/…`), and what follows its path
/// (after a `?` or a `#`: `https://host/repo?access_token=…` is `https://host/repo`) — as
/// an address is shown anywhere (`shown`). What git or a remote says may name any address.
///
/// Every `<scheme>://` in the text begins an address of its own, wherever it stands and
/// however it is written (`HTTPS://`), also right after another one. It runs to the first
/// character that ends an address in a text (`ends_an_address`). Who signs in is all up to
/// the last `@` before its path — looked for up to the first `/`, `?` or `#`, or blank:
/// a password may hold a quote or a bracket, and is dropped with them.
///
/// And what is written with no `://` at all (`unnamed`): `//name:secret@host/…`,
/// `name:secret@host:path` — in all the text that is no address of the first kind.
pub(crate) fn unsigned(text: &str) -> String {
    // An address that names no way to speak (`//host/path?…`, as a remote may write where
    // it sends on) is one all the same — who signs in, with whatever letters, and what
    // follows `?` and `#` go as for the others. It is read as one of a way of its own,
    // which is taken off again: at the start of a word alone (not `a//b`, not `://`), and
    // not where a blank follows (`// a remark`).
    const WAY: &str = "\u{1}w";
    let text = text.replace('\u{1}', "");
    let mut marked = String::with_capacity(text.len());
    let mut before = None;
    let mut letters = text.char_indices().peekable();
    while let Some((at, c)) = letters.next() {
        let starts = c == '/'
            && text[at + 1..].starts_with('/')
            && before.is_none_or(|b: char| {
                b.is_whitespace() || ends_an_address(b) || matches!(b, '(' | '[' | '{' | '=')
            })
            && text[at + 2..]
                .chars()
                .next()
                .is_some_and(|next| !next.is_whitespace() && next != '/');
        if starts {
            marked.push_str(WAY);
            marked.push_str("://");
            letters.next();
            before = Some('/');
            continue;
        }
        marked.push(c);
        before = Some(c);
    }
    with_a_way(&marked).replace(&format!("{WAY}://"), "//")
}

/// `unsigned`, of the addresses that name how they are spoken to, and of what stands
/// between them.
fn with_a_way(text: &str) -> String {
    let (mut clean, mut rest) = (String::with_capacity(text.len()), text);
    while let Some(at) = rest.find("://") {
        let (before, after) = (&rest[..at], &rest[at + 3..]);
        // (what names how it is spoken to: letters, digits, `+`, `.`, `-`, a letter first)
        let named = before.len()
            - before
                .trim_end_matches(|c: char| {
                    c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-')
                })
                .len();
        let scheme =
            before[before.len() - named..].trim_start_matches(|c: char| !c.is_ascii_alphabetic());
        clean.push_str(&unnamed(
            &before[..before.len() - scheme.len()],
            !scheme.is_empty(),
        ));
        clean.push_str(scheme);
        clean.push_str("://");
        rest = after;
        if scheme.is_empty() {
            continue;
        }
        // (an address that begins inside this one is one of its own: this one ends
        // before it, and that one is taken apart in its turn)
        let scheme_part = |c: char| c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-');
        let own = match after.find("://") {
            Some(next) => after[..next].trim_end_matches(scheme_part),
            None => after,
        };
        // who signs in, and the host
        let authority = &own[..own
            .find(|c: char| matches!(c, '/' | '?' | '#') || c.is_whitespace() || c.is_control())
            .unwrap_or(own.len())];
        let (host, from) = match authority.rfind('@') {
            Some(signs) => (&authority[signs + 1..], signs + 1),
            None => (authority, 0),
        };
        // (a host that is an address in numbers stands in brackets, which are its own)
        let numbers = host.strip_prefix('[').and_then(|within| within.find(']'));
        let host = match numbers {
            Some(end) => {
                &host[..end
                    + 2
                    + host[end + 2..]
                        .find(ends_an_address)
                        .unwrap_or(host.len() - end - 2)]
            }
            None => &host[..host.find(ends_an_address).unwrap_or(host.len())],
        };
        clean.push_str(host);
        // its path, up to where the address ends or something follows the path
        let beyond = &own[from + host.len()..];
        let whole = &beyond[..beyond.find(ends_an_address).unwrap_or(beyond.len())];
        clean.push_str(&whole[..whole.find(['?', '#']).unwrap_or(whole.len())]);
        rest = &after[from + host.len() + whole.len()..];
    }
    clean + &unnamed(rest, false)
}

/// `text` — in which no address with `://` stands — without who signs in where it is
/// written as `name:secret@host`, with nothing before it that says how the host is
/// spoken to: after `//`, or bare, as an address for SSH is (`name:secret@host:path`). In
/// every run of characters that is not cut by one that ends an address
/// (`ends_an_address`), all up to the last `@` goes that has a `:` somewhere before it and
/// a host behind it. A name alone before the `@` is no secret, and stays: an e-mail
/// address, `git@host:org/repo`. `followed`: an address with `://` follows right after
/// the text (a run that ends in `@` there has its host in that one).
fn unnamed(text: &str, followed: bool) -> String {
    let (mut clean, mut rest) = (String::with_capacity(text.len()), text);
    loop {
        let (run, after) = rest.split_at(rest.find(ends_an_address).unwrap_or(rest.len()));
        let mut signs = run
            .char_indices()
            .filter(|(at, c)| *c == '@' && run[..*at].contains(':'))
            .filter(|(at, _)| match run[at + 1..].chars().next() {
                Some(host) => host.is_alphanumeric() || host == '[',
                None => followed && after.is_empty(),
            });
        clean.push_str(signs.next_back().map_or(run, |(at, _)| &run[at + 1..]));
        let Some(ends) = after.chars().next() else {
            return clean;
        };
        clean.push(ends);
        rest = &after[ends.len_utf8()..];
    }
}

/// What a pull looked at before it fetched, and what its merge is held to: where the
/// repository is another by then, nothing is merged.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Pulled {
    /// the branch checked out (`refs/heads/…`)
    pub(crate) branch: String,
    /// the branch of the remote that is merged into it, as the repository knows it
    /// (`refs/remotes/…`)
    pub(crate) upstream: String,
    /// the commit the remote said that branch stands at when it was fetched: this one is
    /// merged, and no other the repository may know under that name
    pub(crate) id: git2::Oid,
    /// the commit the branch stood at before the remote was spoken to (none: a branch
    /// without a commit): it is merged into this one, and into no other that another
    /// program made while the fetch went on — nobody has agreed to that one
    pub(crate) head: Option<git2::Oid>,
    /// the branch follows none yet: `upstream` is its namesake at `origin`, which it
    /// follows from this pull on — once the merge was begun, and not where it was not
    pub(crate) adopt: bool,
    /// no pull: a merge of what the repository knew of the upstream when it was asked for
    /// (`merging`), held to that across the question of who makes its commit
    pub(crate) plain: bool,
}

/// What a merge of the upstream, asked for now in the vault in `folder`, merges into what:
/// the commit the repository knows that branch to stand at, and where the branch checked
/// out stands. The merge is held to it from its first try on — a fetch that goes on in the
/// background while the user is asked who makes its commit brings nothing into it that
/// was not there when it was asked for. None where there is nothing to hold it to (no
/// upstream, nothing fetched of it: the merge says so itself).
pub(crate) fn merging(folder: &Path) -> Option<Pulled> {
    let (repo, ..) = place(folder).ok()?;
    let branch = merged_into(&repo).ok()?;
    let upstream = repo
        .branch_upstream_name(&branch)
        .ok()?
        .as_str()
        .ok()?
        .to_string();
    let id = repo.refname_to_id(&upstream).ok()?;
    Some(Pulled {
        head: repo.refname_to_id(&branch).ok(),
        branch,
        upstream,
        id,
        adopt: false,
        plain: true,
    })
}

/// The branch a merge is made into: the one checked out in `repo`, by its whole name. Not
/// where none is, or a merge or another operation is going on.
pub(crate) fn merged_into(repo: &Repository) -> Result<String, Problem> {
    match repo.state() {
        RepositoryState::Clean => {}
        RepositoryState::Merge => {
            return Err(refused(
                "A merge is in progress already: conclude or abort it first.",
            ));
        }
        _ => return Err(refused(OTHER_OPERATION)),
    }
    let detached = || {
        refused(
            "No branch is checked out (a detached HEAD): there is none to merge into. Check out a branch with your git tool first.",
        )
    };
    repo.find_reference("HEAD")
        .map_err(told)?
        .symbolic_target_bytes()
        .and_then(|name| std::str::from_utf8(name).ok().map(str::to_string))
        .ok_or_else(detached)
}

/// Not where a merge cannot start for what the vault below `prefix` of the worktree `root`
/// holds: a file in conflict (anywhere in `index`), or a change of the vault's.
pub(crate) fn without_changes(
    repo: &Repository,
    index: &git2::Index,
    root: &Path,
    prefix: &Path,
) -> Result<(), Problem> {
    if let Some(first) = conflicts(index).first() {
        return Err(Problem::Other(notes_core::i18n::tr("“{}” has a conflict that is not settled. Settle it with your git tool first: nothing is merged while a file holds both sides of a conflict.").replace("{}", &notes_core::paths::rel_str(first))));
    }
    if !root.join(prefix).is_dir() || !changes(repo, root, prefix).map_err(told)?.is_empty() {
        return Err(refused(
            "Commit your changes first: a merge starts from a vault without changes, so that it can be taken back.",
        ));
    }
    Ok(())
}

/// Merge the branch that the branch checked out in the repository of the vault in `folder`
/// follows into it, as done at the second `now`. The merge is of the whole repository, also
/// where the vault is a folder of it: a commit has no half that could be merged alone.
///
/// - The branch has all its upstream has: nothing is done (said also where the vault has
///   changes).
/// - It has nothing of its own (or no commit at all): it is moved on to its upstream's
///   commit, a fast-forward — unless git is set never to do that (`merge.ff = false`).
/// - Else the two are merged. Without a conflict the merge is committed at once, with both
///   as its parents and git's message for it. With one, the merge is done in the worktree
///   as git does it: the files in conflict hold both sides between git's marks, the index
///   holds their three versions, `MERGE_HEAD` and `MERGE_MSG` are written, and it is the
///   user's to settle them (`resolve`), then to conclude the merge with a commit
///   (`commit`) — or to give it up (`abort`).
///
/// Whichever it is, the merge is made in memory first, which tells the paths it writes
/// (`written`). Nothing is merged where the vault has a change (so that the merge can be
/// taken back whole, and nothing typed stands against it), no branch is checked out, the
/// branch follows none or nothing was fetched of that one, a merge or another operation is
/// going on, a file is in conflict already, the two share no history, a file the merge
/// writes goes through a filter that cannot be run here (Git LFS, by the rules the merged
/// files will have), or has a staged change (`unstaged`): all of that is looked at before
/// the first file is written. A file with a change that is not staged, or one git knows
/// nothing of, is the checkout's to find, which writes nothing then (`safely`).
///
/// The files are brought up to date first, the branch is moved after, from where it stood
/// or not at all (as `commit` moves it). Were the program to end in between, the new files
/// would show as changes against the old commit, which loses nothing; the other order would
/// show the old files as changes that undo what was merged. Where the branch was moved by
/// another program in between, it stays where that program put it, and the files stay as
/// the merge wrote them: changes against the branch, which is said.
///
/// `pull`: the merge is the second half of a pull, which names the branch and what is
/// merged into it. Where the branch checked out, or what it follows, is another than the
/// pull saw (another program checked out a branch while the remote was fetched), nothing
/// is merged. A branch that followed none follows what was pulled once the merge was begun
/// — by whichever of its ways — and not where it was refused.
pub(crate) fn merge(folder: &Path, now: i64, pull: Option<&Pulled>) -> Result<Outcome, Problem> {
    let made = merge_of(folder, now, pull)?;
    if let Some(pull) = pull.filter(|pull| pull.adopt) {
        // (not written: the next pull finds the namesake again)
        drop(
            place(folder)
                .and_then(|(repo, _, _)| follow(&repo, &pull.branch, "origin", &pull.branch)),
        );
    }
    Ok(made)
}

fn merge_of(folder: &Path, now: i64, pull: Option<&Pulled>) -> Result<Outcome, Problem> {
    let (repo, root, prefix) = place(folder)?;
    let branch = merged_into(&repo)?;
    let tip = match repo.refname_to_id(&branch) {
        Ok(tip) => Some(tip),
        Err(e) if e.code() == ErrorCode::NotFound => None,
        Err(e) => return Err(told(e)),
    };
    let nothing =
        || refused("The branch follows no branch of a remote: there is nothing to merge.");
    let meanwhile = || {
        refused(
            "The repository changed meanwhile (another program committed or checked out a branch). Nothing was merged; try again.",
        )
    };
    let set_up = repo
        .branch_upstream_name(&branch)
        .ok()
        .and_then(|name| name.as_str().ok().map(str::to_string));
    let upstream = match pull {
        None => set_up.ok_or_else(nothing)?,
        // (the branch the pull was asked for, following what it followed then)
        Some(pull)
            if pull.branch != branch
                || pull.head != tip
                || set_up
                    .as_ref()
                    .is_some_and(|set_up| *set_up != pull.upstream)
                || (set_up.is_none() && !pull.adopt) =>
        {
            return Err(meanwhile());
        }
        Some(pull) => pull.upstream.clone(),
    };
    let named = upstream.strip_prefix("refs/remotes/").unwrap_or(&upstream);
    let unfetched = || {
        Problem::Other(
            notes_core::i18n::tr("Nothing was fetched of “{}” yet: there is nothing to merge.")
                .replace("{}", named),
        )
    };
    // What is merged: for a pull the commit that was fetched for it, and no other; else
    // what the repository knows the branch of the remote to stand at.
    let (theirs, annotated) = match pull {
        Some(pull) => (
            repo.find_commit(pull.id).map_err(|_| unfetched())?,
            repo.find_annotated_commit(pull.id).map_err(told)?,
        ),
        None => {
            let from = repo.find_reference(&upstream).map_err(|_| unfetched())?;
            (
                from.peel_to_commit().map_err(told)?,
                repo.reference_to_annotated_commit(&from).map_err(told)?,
            )
        }
    };
    unlocked(&repo)?;
    let (analysis, wish) = repo.merge_analysis(&[&annotated]).map_err(told)?;
    if analysis.is_up_to_date() {
        return Ok(Outcome::UpToDate);
    }
    let index = repo.index().map_err(told)?;
    without_changes(&repo, &index, &root, &prefix)?;
    let ours = tip
        .map(|tip| repo.find_commit(tip))
        .transpose()
        .map_err(told)?;
    let our_tree = ours
        .as_ref()
        .map(git2::Commit::tree)
        .transpose()
        .map_err(told)?;
    if ours
        .as_ref()
        .is_some_and(|ours| repo.merge_base(ours.id(), theirs.id()).is_err())
    {
        return Err(refused(
            "The two branches share no history: they cannot be merged here.",
        ));
    }
    // What the merge comes to, in memory (for a branch without a commit: the other side),
    // and with it the paths it writes.
    let mut merged = match &ours {
        Some(ours) => repo.merge_commits(ours, &theirs, None).map_err(told)?,
        None => {
            let mut all = git2::Index::new().map_err(told)?;
            all.read_tree(&theirs.tree().map_err(told)?).map_err(told)?;
            all
        }
    };
    let written = written(&repo, our_tree.as_ref(), &merged).map_err(told)?;
    // A file that is written through a filter here would be written unfiltered. By the
    // rules the files will have once they are merged — a `.gitattributes` may come with the
    // merge, together with the files it is about — which are read from what was merged,
    // as the index of a second look at the repository.
    // (of every path the merge leaves a file at, one in conflict included)
    let there: Vec<PathBuf> = written
        .iter()
        .filter(|path| (0..=3).any(|stage| merged.get_path(path, stage).is_some()))
        .cloned()
        .collect();
    let probe = Repository::open(repo.path()).map_err(told)?;
    probe.set_index(&mut merged).map_err(told)?;
    fit(
        &probe,
        &root,
        &prefix,
        &there,
        git2::AttrCheckFlags::INDEX_ONLY,
        "These files are kept through a git filter the app cannot run ({}), and the merge would write them unfiltered. Merge with your git tool:",
    )?;
    drop(probe);
    unstaged(&repo, our_tree.as_ref(), &index, &written)?;
    // ponytail: the branch is moved only from where it stood (`published`); where another
    // program moved it while the files were written, they stay as the merge left them,
    // and that is said — they are not put back
    let moved = || {
        refused(
            "The branch was moved by another program while the files were brought up to date. The files are as the merge left them, and show as changes against the branch now; nothing is lost. Look at the repository with your git tool.",
        )
    };

    if ours.is_none() || (analysis.is_fast_forward() && !wish.is_no_fast_forward()) {
        check_out(&repo, theirs.as_object())?;
        between(folder, "checked out");
        if !published(
            &repo,
            &branch,
            tip,
            theirs.id(),
            &format!("merge {named}: Fast-forward"),
        )? {
            return Err(moved());
        }
        return Ok(Outcome::FastForwarded {
            from: tip.map(|tip| short(&repo, tip)),
            to: short(&repo, theirs.id()),
        });
    }
    let Some(ours) = ours else {
        return Err(nothing());
    };
    if wish.is_fastforward_only() {
        return Err(refused(
            "Git is set to move a branch on only (merge.ff = only), and this branch has commits of its own: they are not merged here.",
        ));
    }
    // (git's own words for it)
    let message = format!("Merge remote-tracking branch '{named}'\n");
    if merged.has_conflicts() {
        // The merge as git does it, into the worktree.
        let mut way = vec![];
        // (the two sides are marked in a file as git names them: libgit2 would call the
        // other one by the last part of its name alone)
        let done = repo.merge(
            &[&annotated],
            None,
            Some(safely(&mut way).our_label("HEAD").their_label(named)),
        );
        checked(done, &way)?;
        let left = repo.index().map(|index| conflicts(&index)).map_err(told)?;
        // (the message the commit that concludes it has where none is given, as git writes
        // it down: libgit2 names the branch by its whole reference. Not written: it is
        // libgit2's then.)
        let listed: String = left
            .iter()
            .map(|path| format!("#\t{}\n", notes_core::paths::rel_str(path)))
            .collect();
        drop(std::fs::write(
            repo.path().join("MERGE_MSG"),
            format!("{message}\n# Conflicts:\n{listed}"),
        ));
        return Ok(Outcome::Conflicts { files: left.len() });
    }
    let author = author(&repo, now)?;
    let tree = repo
        .find_tree(merged.write_tree_to(&repo).map_err(told)?)
        .map_err(told)?;
    let id = repo
        .commit(None, &author, &author, &message, &tree, &[&ours, &theirs])
        .map_err(told)?;
    check_out(&repo, &repo.find_object(id, None).map_err(told)?)?;
    between(folder, "checked out");
    if !published(
        &repo,
        &branch,
        tip,
        id,
        &format!("merge {named}: Merge made by the 'ort' strategy."),
    )? {
        return Err(moved());
    }
    Ok(Outcome::Merged {
        id: id.to_string(),
        short: short(&repo, id),
    })
}

/// Whether a folder on the way from `root` to the file at `at` is no folder: something else
/// stands there (a file, a link), so the file is not gone but cannot be looked at.
fn no_folder(root: &Path, at: &Path) -> bool {
    let nearest = at
        .ancestors()
        .skip(1)
        .take_while(|dir| dir.starts_with(root))
        .find_map(|dir| std::fs::symlink_metadata(dir).ok());
    nearest.is_some_and(|nearest| !nearest.is_dir())
}

/// The file at `rel` of the vault in `folder`, which git holds in conflict, is settled as
/// it is on disk: staged so, with the three versions of the conflict gone from the index. A
/// file that is no longer there is settled as deleted. Not while it still has the marks git
/// put around the two sides (a line that begins with `<<<<<<<` and a later one with
/// `>>>>>>>`), unless `anyway`: a note may be about such marks. With `anyway`, a file that
/// was settled before is taken once more as it is now, while the merge goes on: the commit
/// that concludes it takes no marks that came after a file was settled (`commit`).
pub(crate) fn resolve(folder: &Path, rel: &Path, anyway: bool) -> Result<Outcome, Problem> {
    let (repo, root, prefix) = place(folder)?;
    unlocked(&repo)?;
    let mut index = repo.index().map_err(told)?;
    index.read(true).map_err(told)?;
    let name = notes_core::paths::rel_str(rel);
    // (by where the file is: git may spell its path another way than the folder does)
    let is_it = |path: &PathBuf| *path == prefix.join(rel) || held(&root, path) == prefix.join(rel);
    let path = match conflicts(&index).into_iter().find(is_it) {
        Some(path) => path,
        None => {
            let known = index
                .iter()
                .map(|entry| git_path(&entry.path))
                .find(is_it)
                .filter(|_| anyway && repo.state() == RepositoryState::Merge);
            known.ok_or_else(|| {
                Problem::Other(
                    notes_core::i18n::tr("“{}” is not in conflict.").replace("{}", &name),
                )
            })?
        }
    };
    let at = root.join(&path);
    match std::fs::symlink_metadata(&at) {
        // (gone, and only then: a file that cannot be looked at is not taken for deleted)
        // (Windows says "not found" also where a file stands in the place of one of its
        // folders, which is told apart elsewhere: the file cannot be looked at, then)
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && no_folder(&root, &at) => {
            return Err(Problem::Other(format!(
                "{name}: {}",
                std::io::Error::from(std::io::ErrorKind::NotADirectory)
            )));
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            index.conflict_remove(&path).map_err(told)?
        }
        Err(e) => return Err(Problem::Other(format!("{name}: {e}"))),
        Ok(file) => {
            if file.is_file()
                && !anyway
                && has_marks(
                    &repo,
                    &path,
                    &std::fs::read(&at).map_err(|e| Problem::Other(format!("{name}: {e}")))?,
                )
            {
                return Err(Problem::Other(notes_core::i18n::tr("“{}” still has conflict markers (<<<<<<<, >>>>>>>). Edit them away, or use “Git: Mark file resolved (keep conflict markers)”.").replace("{}", &name)));
            }
            fit(
                &repo,
                &root,
                &prefix,
                std::slice::from_ref(&path),
                git2::AttrCheckFlags::FILE_THEN_INDEX,
                "These files are kept through a git filter the app cannot run ({}), and would be committed as they are, unfiltered. Commit them with your git tool, or leave them out with .gitignore:",
            )?;
            index.add_path(&path).map_err(told)?;
        }
    }
    index.write().map_err(told)?;
    Ok(Outcome::Resolved {
        rel: rel.to_path_buf(),
    })
}

/// How long the marks of a conflict are in the file at `path` of `repo` (its path in the
/// repository): seven signs, unless the file is set up for another length
/// (`conflict-marker-size` in a `.gitattributes`: any number above none, as git takes it).
pub(crate) fn mark_size(repo: &Repository, path: &Path) -> usize {
    let set = repo
        .get_attr(
            path,
            "conflict-marker-size",
            git2::AttrCheckFlags::FILE_THEN_INDEX,
        )
        .ok()
        .flatten()
        .and_then(|size| size.trim().parse().ok());
    set.filter(|size| *size > 0).unwrap_or(7)
}

/// Whether the file at `path` of `repo`, holding `text`, has a mark of a conflict in it:
/// one as long as the file is set up for (what a merge made with git's own program
/// writes), or of the seven signs the app's own merge writes whatever is set up.
fn has_marks(repo: &Repository, path: &Path, text: &[u8]) -> bool {
    let size = mark_size(repo, path);
    marked(text, size) || (size != 7 && marked(text, 7))
}

/// Whether `text` holds a mark git puts around or between the sides of a conflict, of
/// `size` signs: a line where a side begins (`<<<<<<<`, and a blank or the end of the
/// line) or where the last ends (`>>>>>>>`). One of them left of a conflict half edited
/// away is a mark as much as both. The lines between them are none by themselves — where
/// the common text begins (`|||||||`: also a row of a table in Markdown), between the
/// sides (`=======`: also what underlines a heading there) —, and git stages a file that
/// has one; beside a line that opens or closes, the file is marked anyway.
pub(crate) fn marked(text: &[u8], size: usize) -> bool {
    text.split(|byte| *byte == b'\n')
        .map(|line| line.strip_suffix(b"\r").unwrap_or(line))
        .any(|line| {
            let Some(sign) = line
                .first()
                .copied()
                .filter(|sign| matches!(sign, b'<' | b'>'))
            else {
                return false;
            };
            let run = line.iter().take_while(|byte| **byte == sign).count();
            run == size && line.get(run).is_none_or(|next| *next == b' ')
        })
}

/// The files that the merge going on in `repo`, of `theirs` into `ours`, wrote and left in
/// conflict, told by making the merge once more in memory: (all it wrote, those in conflict).
fn of_merge(
    repo: &Repository,
    ours: &git2::Commit<'_>,
    theirs: git2::Oid,
) -> Result<(Vec<PathBuf>, Vec<PathBuf>), git2::Error> {
    let merged = repo.merge_commits(ours, &repo.find_commit(theirs)?, None)?;
    Ok((
        written(repo, Some(&ours.tree()?), &merged)?,
        conflicts(&merged),
    ))
}

/// The merge that is going on in the repository of the vault in `folder` is given up: the
/// files it wrote (`of_merge`: those that are other in what was merged than in the commit
/// checked out, and every one in conflict) are as that commit has them again, in the
/// worktree and in git's index, whatever was done to them since (`restore`: the user was
/// asked); what git kept of the merge is cleared away once that is done, and not where it
/// could not be. No other file is touched: one git knows nothing of stays, and so does a
/// change to a file the merge did not write — also one both sides changed alike.
pub(crate) fn abort(folder: &Path) -> Result<Outcome, Problem> {
    let (repo, _, _) = place(folder)?;
    let merged = merge_heads(&repo);
    if repo.state() != RepositoryState::Merge || merged.is_empty() {
        return Err(refused("No merge is in progress."));
    }
    // (what a merge of more than two wrote is not told by the merge of two)
    let [theirs] = merged[..] else {
        return Err(refused(
            "More than two branches are being merged: abort this merge with your git tool.",
        ));
    };
    unlocked(&repo)?;
    let head = repo
        .head()
        .and_then(|head| head.peel_to_commit())
        .map_err(told)?;
    let (mut wrote, _) = of_merge(&repo, &head, theirs).map_err(told)?;
    let mut index = repo.index().map_err(told)?;
    index.read(true).map_err(told)?;
    wrote.extend(conflicts(&index));
    wrote.sort();
    wrote.dedup();
    between(folder, "abort");
    restore(&repo, &head, &wrote)?;
    repo.cleanup_state().map_err(told)?;
    Ok(Outcome::Aborted)
}
