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

/// How a line of what a panel says of the repository is meant (`State::summary`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    /// where the vault stands: its branch
    Title,
    /// a remark
    Muted,
    /// what asks for the user's eye: a merge that is going on, a repository that cannot be read
    Warn,
}

impl State {
    /// What a panel says of the repository above the list of changed files, line by line,
    /// in the language of the interface: the branch, the branch it follows and how far the
    /// two are apart (↑ commits here alone, ↓ commits there alone), a merge that is going
    /// on, that nothing is changed; or why there is no list.
    pub fn summary(&self) -> Vec<(Tone, String)> {
        use crate::i18n::tr;
        let said = |tone, text: &str| (tone, text.to_string());
        match self {
            State::Unknown => vec![said(Tone::Muted, tr("Reading the repository…"))],
            State::NoRepo => vec![said(Tone::Muted, tr("This vault is not a git repository."))],
            State::Failed(Problem::Other(why)) => vec![said(Tone::Warn, tr("The repository could not be read.")), said(Tone::Muted, why)],
            State::Repo(repo) => {
                let mut lines = vec![said(Tone::Title, repo.branch.as_deref().unwrap_or(tr("No branch (detached HEAD)")))];
                if let Some(Upstream { name, ahead, behind }) = &repo.upstream {
                    lines.push((Tone::Muted, format!("{name}  ↑{ahead} ↓{behind}")));
                }
                if repo.merging {
                    lines.push(said(Tone::Warn, tr("A merge is in progress.")));
                }
                if repo.changes.is_empty() {
                    lines.push(said(Tone::Muted, tr("No changes since the last commit.")));
                }
                lines
            }
        }
    }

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
    /// Which of the groups a panel lists the changed files in a change of this kind is of
    /// (`GROUPS`): a renamed file stands with the changed ones.
    pub fn group(self) -> usize {
        match self {
            Kind::Conflicted => 0,
            Kind::Modified | Kind::Renamed => 1,
            Kind::Added => 2,
            Kind::Deleted => 3,
        }
    }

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
    /// `files` as a panel lists them: by their groups (`GROUPS`), and by their paths in each
    listed: Vec<usize>,
    /// where each group begins in `listed`, and where the last ends
    starts: [usize; GROUPS.len() + 1],
}

/// The groups a panel lists the changed files in, in their order: what each is called
/// (`Kind::group` says which a change is of).
pub const GROUPS: [&str; 4] = ["Conflicts", "Changes", "Added", "Deleted"];

/// A row of the list of changed files as a panel shows it (`Changes::row`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row<'a> {
    /// the title of a group, and how many files it has
    Group { title: &'static str, count: usize },
    /// a file, and which of the files listed it is (`Changes::nth`)
    File { change: &'a FileChange, nth: usize },
}

impl Changes {
    /// `files` in any order; of two changes of one path the first is kept.
    pub fn new(mut files: Vec<FileChange>) -> Changes {
        files.sort_by(|a, b| a.rel.cmp(&b.rel));
        files.dedup_by(|later, first| later.rel == first.rel);
        // (here, once for a reading, on the thread that read: a panel that draws the list
        // asks for the rows in sight and orders nothing)
        let mut listed: Vec<usize> = (0..files.len()).collect();
        listed.sort_by_key(|i| files[*i].kind.group());
        let mut starts = [0; GROUPS.len() + 1];
        for change in &files {
            starts[change.kind.group() + 1] += 1;
        }
        for group in 0..GROUPS.len() {
            starts[group + 1] += starts[group];
        }
        Changes { files, listed, starts }
    }

    /// How many rows the list of changed files has: a title for each group that has files,
    /// and the files.
    pub fn rows(&self) -> usize {
        self.files.len() + self.starts.windows(2).filter(|of| of[0] < of[1]).count()
    }

    /// Row `k` of the list of changed files.
    pub fn row(&self, mut k: usize) -> Option<Row<'_>> {
        for (group, of) in self.starts.windows(2).enumerate().filter(|(_, of)| of[0] < of[1]) {
            let count = of[1] - of[0];
            match k {
                0 => return Some(Row::Group { title: GROUPS[group], count }),
                _ if k <= count => return Some(Row::File { change: &self.files[self.listed[of[0] + k - 1]], nth: of[0] + k - 1 }),
                _ => k -= count + 1,
            }
        }
        None
    }

    /// The file listed as number `nth` (of the files alone, the titles not counted).
    pub fn nth(&self, nth: usize) -> Option<&FileChange> {
        Some(&self.files[*self.listed.get(nth)?])
    }

    /// The row of the list the file listed as number `nth` stands in.
    pub fn row_of(&self, nth: usize) -> usize {
        nth + self.starts.windows(2).filter(|of| of[0] < of[1] && of[0] <= nth).count()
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

/// A commit, as a list of them shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Commit {
    /// its name in full, and as short as git abbreviates it
    pub id: String,
    pub short: String,
    /// who wrote it
    pub author: String,
    /// when, in seconds since 1970 (`Commit::date` shows it)
    pub time: i64,
    /// the first line of its message
    pub summary: String,
}

impl Commit {
    /// Its date and time where the user is, as the app shows every date.
    pub fn date(&self) -> String {
        crate::snapshots::fmt_ts(self.time)
    }
}

/// How many commits of a file's history are read at a time (`Log`).
pub const LOG_PAGE: usize = 50;

/// The history of one file of the vault, as far as it was read: the commits that changed
/// it, the newest first. Read a page at a time (`LOG_PAGE`, `Host::more`): every commit of
/// the repository is looked at for it, which takes a long history a while.
///
/// A commit is one of them where the file is not what it is in the commit before it; a
/// merge where it is in none of the commits it joins (one that took a side's file as it was
/// is none). The file is followed by its path: under another name it is another file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Log {
    /// the file, relative to the vault's folder
    pub rel: PathBuf,
    pub commits: Vec<Commit>,
    /// older commits were not looked at yet: `Host::more` reads on
    pub more: bool,
    /// a page is being read
    pub reading: bool,
    /// the repository has another commit checked out than when this was read: what is
    /// shown is the history as it was, until it is asked for again (`Host::follow`)
    pub stale: bool,
    /// why it could not be read
    pub problem: Option<Problem>,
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
    /// Another number whenever `state` or `log` is another: what is drawn from them is
    /// drawn again when this changed, without anything being compared.
    fn rev(&self) -> u64;
    /// Read the history of the file at `rel` of the vault, its first page, in place of the
    /// one that is held (`log`): of another file, or of this one as it was before the
    /// repository changed. Nothing where the vault is in no repository that was read.
    fn follow(&mut self, core: &Core, rel: PathBuf);
    /// Read the next page of the history that is held, where there is more of it.
    fn more(&mut self, core: &Core);
    /// The history that was asked for last, as far as it is read.
    fn log(&self) -> Option<&Log>;
}

impl Core {
    /// The changed files of the vault, where it is in a repository that was read: what a
    /// list of files colours its rows by (`Changes::kind`, `Changes::within`).
    pub fn git_changes(&self) -> Option<&Changes> {
        Some(&self.git.as_ref()?.state().repo()?.changes)
    }

    /// The history of a file that git holds for a panel (`Host::log`).
    pub fn git_log(&self) -> Option<&Log> {
        self.git.as_ref()?.log()
    }

    /// Whether a panel that shows the history of the file at `rel` is to ask for it
    /// (`Command::GitLog`): the vault is in a repository, and the history held is of
    /// another file, or of this one before the repository changed. Asked with every frame
    /// the panel is shown in; nothing is made for the answer.
    pub fn git_log_due(&self, rel: &Path) -> bool {
        let Some(git) = &self.git else { return false };
        git.state().repo().is_some() && git.log().is_none_or(|log| log.rel != rel || (log.stale && !log.reading))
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

    /// The list of a panel has the files by their groups, each under its title and by its
    /// path, a renamed file with the changed ones, and no title for a group without files.
    #[test]
    fn changes_are_listed_by_their_groups() {
        let change = |rel: &str, kind| FileChange { rel: rel.into(), kind };
        let changes = Changes::new(vec![change("z.md", Kind::Added), change("b.md", Kind::Renamed), change("a.md", Kind::Added), change("c.md", Kind::Conflicted), change("a/x.md", Kind::Modified)]);
        let rows: Vec<String> = (0..changes.rows())
            .map(|k| match changes.row(k).unwrap() {
                Row::Group { title, count } => format!("{title} {count}"),
                Row::File { change, nth } => format!("{nth} {} {}", change.kind.letter(), change.rel.display()),
            })
            .collect();
        assert_eq!(rows, ["Conflicts 1", "0 ! c.md", "Changes 2", "1 M a/x.md", "2 R b.md", "Added 2", "3 A a.md", "4 A z.md"]);
        assert_eq!(changes.row(changes.rows()), None);
        for nth in 0..5 {
            assert_eq!(changes.row(changes.row_of(nth)), Some(Row::File { change: changes.nth(nth).unwrap(), nth }));
        }
        assert_eq!((changes.nth(5), Changes::default().rows(), Changes::default().row(0)), (None, 0, None));
    }
}
