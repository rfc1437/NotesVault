//! What the tools of the agent read of the repository: each answered here,
//! on the worker's thread, as text for a model — in English, bounded, and of the vault
//! alone. Nothing here changes anything.
//!
//! A path is one of the vault (`notes_core::git::Query`: relative to it, as the agent's
//! tools check it), looked up in what git holds — its commits and its index — or compared
//! with the vault's file by the code a diff tab uses (`repo::diff`, which reads nothing
//! through a link). Nothing of the repository's own folder can be asked for: its settings
//! are in no commit.
use crate::repo;
use notes_core::git::{Kind, Query};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

/// How many commits a history is searched through at most for one answer: a file that
/// changed long ago, or never, is not looked for through all of a long history.
const LOOKED: usize = 20_000;

/// The answer to `query` for the vault in `folder`: no more than about `most` bytes of it
/// (the caller cuts what is longer; here the parts are held to their shares, so that the
/// last of them is not what is cut away). Why there is none: for the model too. `cancel`:
/// nobody waits for it any more — a long search ends at its next pause.
pub(crate) fn answer(
    folder: &Path,
    query: &Query,
    most: usize,
    cancel: &AtomicBool,
) -> Result<String, String> {
    repo::between(folder, "query");
    match query {
        Query::Status { last } => Ok(notes_core::git::told_to_agent(
            &repo::state(folder).state,
            last.as_deref(),
            most,
        )),
        Query::Commit { message } => commit_asked(folder, message),
        Query::Standing => repo::standing(folder)
            .map(|stands| stood(&stands))
            .map_err(|problem| problem.text()),
        Query::Settleable { rel } => repo::in_conflict(folder, rel)
            .map(|conflict| {
                conflict
                    .map_or("", |yours| if yours { "yours" } else { "conflict" })
                    .to_string()
            })
            .map_err(|problem| problem.text()),
        Query::Diff { rel, rev } => diff(folder, rel, rev.as_deref(), most),
        Query::Log { rel, skip, count } => Ok(log(folder, rel.as_deref(), *skip, *count, cancel)),
        Query::Show { rel, rev } => show(folder, rel, rev.as_deref(), most),
    }
}

/// How far back `~N` and `^N` may go in what names a commit, all of them together.
const BACK: u32 = 1000;

/// What a commit with `message` would be (`Query::Commit`): how many files it takes in
/// as the repository is read at this moment (what was typed is saved before this is
/// asked) and whether it concludes a merge, on a line; then its message as it would be.
fn commit_asked(folder: &Path, message: &str) -> Result<String, String> {
    // Where the repository stands is read first, and once more when all that is said of
    // the commit is gathered: what is said is of the repository as it stood at the
    // first, and is given only where it stands so still (a merge given up while its files
    // were counted would have "it concludes the merge" said of a repository with none).
    let stands = repo::standing(folder).map_err(|problem| problem.text())?;
    let (repo, ..) = repo::place(folder).map_err(|problem| problem.text())?;
    let (message, merging) = repo::message_of(&repo, message).map_err(|problem| problem.text())?;
    drop(repo);
    // (a repository whose changes cannot be read just now has not none of them: nothing
    // is asked of the user with a number that is not known)
    let files = match repo::state(folder).state {
        notes_core::git::State::Repo(repo) => repo.changes.files().len(),
        _ => return Err("The changes of the repository could not be read just now (another program may be at work on it), so nothing was committed and the user was not asked. Try again.".into()),
    };
    repo::between(folder, "commit asked");
    if repo::standing(folder).map_err(|problem| problem.text())? != stands
        || merging != stands.merge.is_some()
    {
        return Err("The repository changed while the commit was being prepared (another program is at work on it). Look at git_status, and ask again.".into());
    }
    Ok(format!(
        "{files} {}\n{}\n{message}",
        u8::from(merging),
        stood(&stands)
    ))
}

/// Where a repository stands, as `Query::Standing` writes it: the branch checked out, the
/// commit checked out and the commit that is merged in, a line each, empty for one there
/// is not.
fn stood(stands: &notes_core::git::Standing) -> String {
    format!(
        "{}\n{}\n{}",
        stands.branch.as_deref().unwrap_or_default(),
        stands.head.as_deref().unwrap_or_default(),
        stands.merge.as_deref().unwrap_or_default()
    )
}

/// Whether `rev` names a commit in one of the ways that are taken: its name in hex (in
/// full or cut short), `HEAD`, `MERGE_HEAD` (the side a merge brings in), or the name of
/// a branch or tag — each followed, where wanted, by steps back (`~`, `~3`, `^`, `^2`:
/// `BACK` of them at most, all together). A name is one git takes for a branch (its own
/// rule: `Café+notes` is one), without what would make git read more into it: no search
/// through the messages of all commits (`:/text`), no path (`rev:path`), no log of a
/// reference (`@`, `@{…}`), no range (`..`), no `^{…}`, nothing that reads as an option.
/// What a search finds, or that it finds nothing, would tell of commits that are no
/// business of the vault's.
fn named(rev: &str) -> bool {
    let name_end = rev.find(['~', '^']).unwrap_or(rev.len());
    let (name, mut steps) = rev.split_at(name_end);
    let plain = name.len() <= 200
        && !name.starts_with('-')
        && !name.contains(['@', ':'])
        && !name.contains("..")
        && git2::Reference::is_valid_name(&format!("refs/heads/{name}"));
    if !plain {
        return false;
    }
    let mut back = 0u32;
    while !steps.is_empty() {
        // (a step back, and nothing else: `^{…}`, `..` and what else git reads here are not)
        if !steps.starts_with(['~', '^']) {
            return false;
        }
        let rest = &steps[1..];
        let digits = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        let Some(by) = (if digits == 0 {
            Some(1)
        } else {
            rest[..digits].parse::<u32>().ok()
        }) else {
            return false;
        };
        back = back.saturating_add(by);
        if back > BACK {
            return false;
        }
        steps = &rest[digits..];
    }
    true
}

/// The commit `rev` names (`named`). Only looked up: nothing is checked out or moved.
fn commit<'a>(repo: &'a git2::Repository, rev: &str) -> Result<git2::Commit<'a>, String> {
    let rev = rev.trim();
    if !named(rev) {
        return Err(format!(
            "“{rev}” is not taken as a commit here. Give a commit as git_log names it, HEAD, or a branch or tag, with ~N or ^N after it where wanted."
        ));
    }
    repo.revparse_single(rev)
        .and_then(|found| found.peel_to_commit())
        .map_err(|_| format!("There is no commit “{rev}”. Use git_log to find one."))
}

/// Whether the file at `file` of the worktree (its path in the repository) is one a tool
/// may be told the text of as it is in the vault: one the commit checked out has, or one
/// the status lists — changed, or new and not ignored. A file git ignores is none of the
/// repository's, whatever it is called, and nothing of it is read here.
fn of_the_repository(repo: &git2::Repository, root: &Path, file: &Path) -> bool {
    let in_head = || {
        repo.head()
            .ok()
            .and_then(|head| head.peel_to_tree().ok())
            .is_some_and(|tree| {
                tree.get_path(&repo::as_git_has_it(repo, &tree, root, file))
                    .is_ok()
            })
    };
    match repo.status_file(file) {
        Ok(status) => !status.contains(git2::Status::IGNORED) && (!status.is_empty() || in_head()),
        // (no file there, or a folder: what the commit has of that name can be told of)
        Err(_) => in_head(),
    }
}

fn diff(folder: &Path, rel: &Path, rev: Option<&str>, most: usize) -> Result<String, String> {
    let name = notes_core::paths::rel_str(rel);
    let (repo, root, prefix) = repo::place(folder).map_err(|problem| problem.text())?;
    let id = match rev {
        Some(rev) => Some(commit(&repo, rev)?.id().to_string()),
        // (what is in the vault is read for this: only of a file that is the repository's)
        None if !of_the_repository(&repo, &root, &prefix.join(rel)) => {
            return Err(format!(
                "“{name}” is no file of the repository: git ignores it, or it is not there."
            ));
        }
        None => None,
    };
    drop(repo);
    let diff = repo::diff(folder, rel, id.as_deref()).map_err(|problem| problem.text())?;
    let of = match rev {
        Some(rev) => format!("in the commit {}, against the commit before it", rev.trim()),
        None => "in the vault, against the commit checked out".to_string(),
    };
    let Some(kind) = diff.kind else {
        return Ok(format!("“{name}” has no changes {of}.\n"));
    };
    let kind = match kind {
        Kind::Added => "added",
        Kind::Deleted => "deleted",
        _ => "modified",
    };
    Ok(format!(
        "“{name}”, {kind} {of}:\n{}",
        crate::suggest::lines_of(&diff, most.saturating_sub(200))
    ))
}

fn log(
    folder: &Path,
    rel: Option<&Path>,
    skip: usize,
    count: usize,
    cancel: &AtomicBool,
) -> String {
    let wanted = skip.saturating_add(count);
    let (mut commits, mut more, mut problem, mut pauses, mut stopped) =
        (vec![], false, None, 0usize, false);
    repo::log(
        folder,
        rel.unwrap_or(Path::new("")),
        &mut |step| match step {
            repo::Step::Page(page) => {
                commits.extend(page.commits);
                (more, problem) = (page.more, page.problem);
                commits.len() < wanted
            }
            // (given up where nobody waits for it, or it was searched far enough)
            repo::Step::Pause => {
                pauses += 1;
                stopped = cancel.load(Ordering::Relaxed)
                    || pauses.saturating_mul(repo::LOOK_UP) >= LOOKED;
                !stopped
            }
            // (what was found before it stopped is found all the same)
            repo::Step::Left(found) => {
                commits.extend(found);
                false
            }
        },
    );
    let of = rel.map_or_else(
        || "the vault".to_string(),
        |rel| format!("“{}”", notes_core::paths::rel_str(rel)),
    );
    if let Some(problem) = problem {
        return format!("The history could not be read: {}\n", problem.text());
    }
    let listed: Vec<String> = commits
        .iter()
        .skip(skip)
        .take(count)
        .map(|commit| {
            format!(
                "{}  {}  {}  {}\n",
                commit.short,
                commit.date(),
                commit.author,
                commit.summary
            )
        })
        .collect();
    // (not searched to its end: nothing is said of what was not looked at)
    let unsearched = format!(
        "[The search stopped after the newest {LOOKED} commits: older ones were not looked at.]\n"
    );
    if listed.is_empty() {
        return match (stopped, skip) {
            (true, _) => format!("No commit that changed {of} was found. {unsearched}"),
            (false, 0) => format!("No commit changed {of}.\n"),
            (false, _) => format!("No more commits changed {of}.\n"),
        };
    }
    let mut told = format!(
        "Commits that changed {of}, the newest first (commit, date, author, first line of the message):\n{}",
        listed.concat()
    );
    if stopped {
        told += &unsearched;
    } else if more || commits.len() > wanted {
        told += &format!(
            "[There may be more: ask again with skip {}.]\n",
            skip + listed.len()
        );
    }
    told
}

/// The text git holds under `id`, no more than `most` bytes of it; a word on it where it is
/// no text, or larger than any text that is compared (`DIFF_MAX`: its size is asked of
/// git before anything of it is read).
fn blob(repo: &git2::Repository, id: git2::Oid, most: usize) -> String {
    let size = repo
        .odb()
        .and_then(|objects| objects.read_header(id))
        .map(|(size, _)| size as u64);
    match size {
        Err(_) => return "(not a file)\n".into(),
        Ok(size) if size > notes_core::git::DIFF_MAX => {
            return format!("(too large to give: {size} bytes)\n");
        }
        Ok(_) => {}
    }
    let Ok(blob) = repo.find_blob(id) else {
        return "(not a file)\n".into();
    };
    let bytes = blob.content();
    // (as git tells a text from other files: by a zero byte near its start)
    if bytes.iter().take(8000).any(|byte| *byte == 0) {
        return "(not text)\n".into();
    }
    let mut end = bytes.len().min(most);
    // (cut at a line where there is one, and never inside a character)
    if end < bytes.len() {
        end = bytes[..end]
            .iter()
            .rposition(|byte| *byte == b'\n')
            .map_or(end, |at| at + 1);
    }
    let mut text = String::from_utf8_lossy(&bytes[..end]).into_owned();
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    if end < bytes.len() {
        text += "[Cut here: the file is longer than a tool may give.]\n";
    }
    text
}

fn show(folder: &Path, rel: &Path, rev: Option<&str>, most: usize) -> Result<String, String> {
    let name = notes_core::paths::rel_str(rel);
    let (repo, root, prefix) = repo::place(folder).map_err(|problem| problem.text())?;
    let file = prefix.join(rel);
    // A file in conflict, and no commit named: the three texts the merge has of it.
    if rev.is_none() {
        let index = repo.index().map_err(|e| e.message().to_string())?;
        let sides = index.conflicts().ok().and_then(|mut all| {
            all.find_map(|conflict| {
                conflict.ok().filter(|conflict| {
                    [&conflict.ancestor, &conflict.our, &conflict.their]
                        .into_iter()
                        .flatten()
                        .any(|entry| repo::git_path(&entry.path) == file)
                })
            })
        });
        if let Some(conflict) = sides {
            let share = most.saturating_sub(600) / 3;
            let mut told = format!(
                "“{name}” is in conflict. What the merge has of it (the file in the vault holds both sides, marked: read it with `read`):\n"
            );
            for (side, entry) in [
                ("the common ancestor (base)", &conflict.ancestor),
                ("this branch (ours)", &conflict.our),
                ("the branch that is merged in (theirs)", &conflict.their),
            ] {
                told += &format!("\n===== {side} =====\n");
                told += &entry.as_ref().map_or_else(
                    || "(the file is not there on this side)\n".to_string(),
                    |entry| blob(&repo, entry.id, share),
                );
            }
            return Ok(told);
        }
    }
    let commit = commit(&repo, rev.unwrap_or("HEAD"))?;
    let tree = commit.tree().map_err(|e| e.message().to_string())?;
    let at = rev.map_or("the commit checked out", str::trim);
    match tree.get_path(&repo::as_git_has_it(&repo, &tree, &root, &file)) {
        Ok(entry) if entry.kind() == Some(git2::ObjectType::Blob) => Ok(format!(
            "“{name}” as {at} has it:\n{}",
            blob(&repo, entry.id(), most.saturating_sub(200))
        )),
        Ok(_) => Err(format!("“{name}” is a folder in {at}.")),
        Err(_) => Err(format!("{at} has no file “{name}”.")),
    }
}

#[cfg(test)]
mod tests {
    /// What names a commit is a name with steps back, and nothing git would search for.
    #[test]
    fn a_commit_is_named_and_not_searched_for() {
        for rev in [
            "HEAD",
            "HEAD~1",
            "HEAD^",
            "HEAD^2~3",
            "trunk",
            "origin/trunk",
            "v1.2.0",
            "0a1b2c3",
            "0a1b2c3d4e5f60718293a4b5c6d7e8f901234567",
            "feature/my-notes_2~1000",
            "Café+notes",
            "MERGE_HEAD",
            "refs/heads/trunk",
            "HEAD~500~500",
        ] {
            assert!(super::named(rev), "{rev}");
        }
        for rev in [
            "",
            ":/fix",
            ":/",
            "HEAD:Note.md",
            ":0:Note.md",
            "HEAD@{1}",
            "@{u}",
            "@",
            "trunk@{yesterday}",
            "user@host",
            "HEAD^{tree}",
            "HEAD^{/fix}",
            "a..b",
            "a...b",
            "^HEAD",
            "~1",
            "-n",
            "--all",
            "HEAD~1001",
            "HEAD~99999999999",
            "HEAD~500~501",
            "a b",
            "a\0b",
            "a//b",
            "a/",
            "/a",
            ".a",
            "a.",
            "*",
            "trunk?",
            "a.lock",
        ] {
            assert!(!super::named(rev), "{rev}");
        }
        // (many steps are counted together: a long chain is no way round the bound)
        assert!(
            super::named(&format!("HEAD{}", "~".repeat(1000)))
                && !super::named(&format!("HEAD{}", "^".repeat(1001)))
                && !super::named(&format!("HEAD{}", "~1000".repeat(50)))
        );
    }
}
