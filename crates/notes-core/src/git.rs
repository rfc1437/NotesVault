//! Git for the vault, as the core knows it: who does it (`Host`), and what it tells of the
//! repository, as plain data (`State`).
//!
//! The core knows no git library. That is what a frontend installs as `Core::git`
//! (`notes-git`, which works on the public interface of the core alone, as `notes-agent`
//! does for the agent). Nothing of git is done on the thread the core lives on: the host
//! asks a thread of its own, and the core lets it take in what that read once a frame
//! (`Core::tick`). The tasks named in comments (`G1`…) are those of GITPLAN.md.
use crate::app::Core;
use crate::vault::{Docs, Effect};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// A change below the vault folder (`Vault::stirred`) is followed by a new reading of the
/// repository once nothing more came for this long: a burst of them — a save, a checkout by
/// another program — is read once.
pub const SETTLE: Duration = Duration::from_millis(400);

/// Where changes keep coming (a file another program writes all the time), the repository is
/// read all the same once the first of them is this old: what else changed meanwhile does
/// not wait for an end that never comes.
pub const SETTLE_AT_MOST: Duration = Duration::from_secs(5);

/// What is known of the repository the vault is in.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum State {
    /// nothing yet: no vault is open, or its folder is still being looked at
    #[default]
    Unknown,
    /// the vault is in no repository
    NoRepo,
    Repo(Repo),
    /// there is a repository, and it could not be read: why
    Failed(Problem),
}

impl State {
    /// The repository the vault is in, where it is in one that was read.
    pub fn repo(&self) -> Option<&Repo> {
        match self {
            State::Repo(repo) => Some(repo),
            _ => None,
        }
    }
}

/// The repository the vault is in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Repo {
    /// the folder of its files (its worktree), by its real path
    pub root: PathBuf,
    /// the vault's folder below `root`; empty where the vault is the worktree itself. All
    /// that is told of a larger repository is told of the files below this alone.
    pub prefix: PathBuf,
    /// the branch checked out, also one that has no commit yet; none: a commit is checked
    /// out by itself (a detached head)
    pub branch: Option<String>,
    /// the branch of a remote that `branch` follows, where it follows one that was fetched
    pub upstream: Option<Upstream>,
    /// a merge was begun and is not concluded: the files that conflict are among `changes`
    /// (`Kind::Conflicted`), and the next commit concludes it
    pub merging: bool,
    /// the files of the vault that are not as the commit checked out holds them
    pub changes: Changes,
}

/// The branch of a remote that the branch checked out follows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Upstream {
    /// as git names it: `origin/main`
    pub name: String,
    /// commits here that it has not (a push sends them), and commits it has that are not
    /// here (a pull brings them)
    pub ahead: usize,
    pub behind: usize,
}

/// How a file differs from what the commit checked out holds of it. One per file: the app
/// commits all of the vault at once (G8), so what is staged and what is not are told as
/// one, as the next commit would record them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// not in the commit: new, also where git was never told of it (untracked)
    Added,
    Modified,
    /// in the commit, and no longer in the vault
    Deleted,
    /// in the commit under another name (told under the new one)
    Renamed,
    /// both sides of a merge changed it, and which change stands is not said yet
    Conflicted,
}

impl Kind {
    /// The letter a change of this kind is marked with, as git's own lists mark it.
    pub fn letter(self) -> char {
        match self {
            Kind::Added => 'A',
            Kind::Modified => 'M',
            Kind::Deleted => 'D',
            Kind::Renamed => 'R',
            Kind::Conflicted => '!',
        }
    }
}

/// A file of the vault that differs from the commit checked out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileChange {
    /// relative to the vault's folder
    pub rel: PathBuf,
    pub kind: Kind,
}

/// The changed files of the vault, in the order of their paths. A file's change and whether
/// a folder holds any are looked up without going through them all and without making
/// anything: the file tree asks for every row it draws.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Changes {
    /// sorted by `rel`, each once: what is below a folder stands together, right after
    /// where the folder itself would stand
    files: Vec<FileChange>,
}

impl Changes {
    /// `files` in any order; of two changes of one path the first is kept.
    pub fn new(mut files: Vec<FileChange>) -> Changes {
        files.sort_by(|a, b| a.rel.cmp(&b.rel));
        files.dedup_by(|later, first| later.rel == first.rel);
        Changes { files }
    }

    /// All of them, in the order of their paths.
    pub fn files(&self) -> &[FileChange] {
        &self.files
    }

    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }

    /// How the file at `rel` of the vault is changed; none: it is as committed (or ignored).
    /// `rel` as the vault lists the file: a change is told under the name the folder holds
    /// the file by, whatever git spells it as (composed letters, on a Mac).
    pub fn kind(&self, rel: &Path) -> Option<Kind> {
        let at = self.files.binary_search_by(|c| c.rel.as_path().cmp(rel)).ok()?;
        Some(self.files[at].kind)
    }

    /// Whether a file below the folder `rel` of the vault is changed (the empty path: any).
    pub fn within(&self, rel: &Path) -> bool {
        let from = self.files.partition_point(|c| c.rel.as_path() <= rel);
        self.files.get(from).is_some_and(|c| c.rel.starts_with(rel))
    }
}

/// Why git could not do what it was asked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Problem {
    /// what git said of it
    Other(String),
}

/// What does git for the core, installed by the frontend (`Core::git`). The core lets it
/// work once a frame (`Core::tick`). While it is asked, the core holds none (`Core::git` is
/// empty), as with `crate::agent::Host`.
pub trait Host: std::any::Any {
    /// Once a frame: take in what was read of the repository, look at the folder of a vault
    /// that was opened since, and read again once what changed below it has settled
    /// (`Vault::stirred`, `SETTLE`, `SETTLE_AT_MOST`; `Effect::WakeAfter` says when to look
    /// again). Where the repository's own folder is outside the vault's (the vault is a
    /// folder of a larger one, or a linked worktree), what changes there is followed too.
    fn pump(&mut self, core: &mut Core, now: Instant, docs: &mut dyn Docs, out: &mut Vec<Effect>);
    /// Another vault is opened: nothing of the last one's repository is told any more.
    fn clear(&mut self);
    /// Read the repository again. What is known (`state`) stays until that is done; a
    /// reading that was asked for and has not begun is given up for this one.
    fn refresh(&mut self, core: &Core);
    /// What is known of the repository the vault is in.
    fn state(&self) -> &State;
    /// Another number whenever `state` is another: what is drawn from it is drawn again
    /// when this changed, without the two being compared.
    fn rev(&self) -> u64;
}

impl Core {
    /// The changed files of the vault, where it is in a repository that was read: what a
    /// list of files colours its rows by (`Changes::kind`, `Changes::within`).
    pub fn git_changes(&self) -> Option<&Changes> {
        Some(&self.git.as_ref()?.state().repo()?.changes)
    }

    /// Ask what does git (`Core::git`), which is handed the core meanwhile.
    pub(crate) fn with_git(&mut self, f: impl FnOnce(&mut dyn Host, &mut Core)) {
        if let Some(mut host) = self.git.take() {
            f(host.as_mut(), self);
            self.git = Some(host);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A file's change is found by its path, and a folder is told to hold changes where a
    /// file below it has one — not where a file merely begins with its name.
    #[test]
    fn changes_are_looked_up_by_file_and_by_folder() {
        let change = |rel: &str, kind| FileChange { rel: rel.into(), kind };
        let changes = Changes::new(vec![change("b/c/d.md", Kind::Modified), change("a.md", Kind::Added), change("b/c.md", Kind::Deleted), change("a.md", Kind::Deleted), change("b-side/e.md", Kind::Renamed)]);
        assert_eq!(changes.files().iter().map(|c| c.rel.to_str().unwrap()).collect::<Vec<_>>(), ["a.md", "b/c/d.md", "b/c.md", "b-side/e.md"], "by their parts, not their letters");
        let kind = |rel: &str| changes.kind(Path::new(rel));
        assert_eq!((kind("a.md"), kind("b/c/d.md"), kind("b"), kind("z.md")), (Some(Kind::Added), Some(Kind::Modified), None, None));
        let within = |rel: &str| changes.within(Path::new(rel));
        assert!(within("") && within("b") && within("b/c") && within("b-side"));
        assert!(!within("a.md") && !within("b/c/d.md") && !within("b-") && !within("c") && !within("a"));
        assert!(!Changes::default().within(Path::new("")) && Changes::default().is_empty());
    }
}
