//! Git for the vault as the app shows it: flat copies of what the core tells of the
//! repository (`notes_core::git`), which `notes-git` reads and changes on threads of its own.
//!
//! Nothing of git waits for the app: a command begins it and returns, and what comes of it
//! is told through the listener. The window and the terminal look at the host with every
//! frame; Swift never ticks, so the core's thread looks for it after each turn (`look`) and
//! tells what is another now: the repository as it was read, the history or a comparison
//! (`Effect::GitChanged`), what is being done and how far it is (`Effect::GitProgress`),
//! how it ended (`Effect::GitOutcome`). The app then asks for what it shows of those.
//!
//! The app commits all of the vault at once: the core tells one change per file, as the
//! next commit would record it, and nothing of what is staged.
use crate::command::Effect;
use crate::thread::Host;
use notes_core::app::Core;
use notes_core::command::Command as CoreCommand;
use notes_core::git::{self, Doing, Help, Kind, Outcome, Problem, Progress, State, Tone};
use notes_core::i18n::tr;
use notes_core::paths::rel_str;
use notes_core::secrets::Secret;
use notes_core::vault::{Docs, Effect as CoreEffect};
use notes_core::workspace::Tab;
use std::path::Path;

/// What signs in at a remote, on its way from where it was typed to the Keychain: a text
/// for Swift, and here something that is never printed (`notes_core::secrets::Secret`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Password(pub(crate) Secret);

uniffi::custom_type!(Password, String, {
    lower: |password| password.0.expose().to_string(),
    try_lift: |text| Ok(Password(Secret::new(text))),
});

/// How a file differs from the last commit (`notes_core::git::Kind`): what a row of the
/// file tree and of the Git panel is coloured by.
#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum GitKind {
    Added,
    Modified,
    Deleted,
    Renamed,
    /// both sides of a merge changed it, and which change stands is not said yet
    Conflicted,
}

impl From<Kind> for GitKind {
    fn from(kind: Kind) -> Self {
        match kind {
            Kind::Added => GitKind::Added,
            Kind::Modified => GitKind::Modified,
            Kind::Deleted => GitKind::Deleted,
            Kind::Renamed => GitKind::Renamed,
            Kind::Conflicted => GitKind::Conflicted,
        }
    }
}

/// How a change of a kind is marked where colour alone would say it (`git_mark`).
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct GitMark {
    /// the letter git's own lists mark such a change with
    pub letter: String,
    /// what it is called, in the language of the interface: the group the panel lists it in
    pub name: String,
}

/// The letter and the name of a change of this kind: what a row of the file tree shows
/// and says beside its colour.
#[uniffi::export]
pub fn git_mark(kind: GitKind) -> GitMark {
    let kind = match kind {
        GitKind::Added => Kind::Added,
        GitKind::Modified => Kind::Modified,
        GitKind::Deleted => Kind::Deleted,
        GitKind::Renamed => Kind::Renamed,
        GitKind::Conflicted => Kind::Conflicted,
    };
    GitMark {
        letter: kind.letter().to_string(),
        name: tr(git::GROUPS[kind.group()]).to_string(),
    }
}

/// What git is doing, or was (`notes_core::git::Doing`).
#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum GitDoing {
    Commit,
    Identity,
    Init,
    Remote,
    Merge,
    Resolve,
    Abort,
    Fetch,
    Push,
    Pull,
    SignIn,
    SignOut,
    Clone,
}

impl From<Doing> for GitDoing {
    fn from(doing: Doing) -> Self {
        match doing {
            Doing::Commit => GitDoing::Commit,
            Doing::Identity => GitDoing::Identity,
            Doing::Init => GitDoing::Init,
            Doing::Remote => GitDoing::Remote,
            Doing::Merge => GitDoing::Merge,
            Doing::Resolve => GitDoing::Resolve,
            Doing::Abort => GitDoing::Abort,
            Doing::Fetch => GitDoing::Fetch,
            Doing::Push => GitDoing::Push,
            Doing::Pull => GitDoing::Pull,
            Doing::SignIn => GitDoing::SignIn,
            Doing::SignOut => GitDoing::SignOut,
            Doing::Clone => GitDoing::Clone,
        }
    }
}

/// What is known of the repository the vault is in.
#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum GitStatus {
    /// no vault is open, or its folder is still being looked at
    Unknown,
    /// the vault is in no repository (`Command::GitInit` makes it one)
    NoRepo,
    Repo,
    /// there is a repository, and it could not be read: `GitView::summary` says why
    Failed,
}

/// How a line of what the panel says is meant.
#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum GitTone {
    /// where the vault stands: its branch
    Title,
    /// a remark
    Muted,
    /// what asks for the user's eye
    Warn,
}

/// A line of what the panel says of the repository, in the language of the interface.
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct GitLine {
    pub tone: GitTone,
    pub text: String,
}

/// The branch of the remote that the branch checked out follows.
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct GitUpstream {
    /// as git names it: `origin/main`
    pub name: String,
    /// commits here that it has not (a push sends them), and commits it has that are not
    /// here (a pull brings them)
    pub ahead: u32,
    pub behind: u32,
}

/// A file of the vault that is not as the last commit has it.
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct GitChange {
    pub rel: String,
    pub kind: GitKind,
    /// the letter git's own lists mark such a change with
    pub letter: String,
}

/// The changed files of one kind, as the panel lists them under a title.
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct GitGroup {
    /// in the language of the interface: Conflicts, Changes, Added, Deleted
    pub title: String,
    pub changes: Vec<GitChange>,
}

/// The repository the vault is in, as the Git panel shows it (`NotesApp::git`).
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct GitView {
    pub status: GitStatus,
    /// what the panel says above the list of changed files: the branch, how far it is from
    /// the branch it follows, a merge that is going on, or why there is no list
    pub summary: Vec<GitLine>,
    /// the branch checked out; none: no repository, or a commit is checked out by itself
    pub branch: Option<String>,
    pub upstream: Option<GitUpstream>,
    /// where the remote `origin` is (`Command::GitSetRemote`), as it is shown: never with
    /// what signs in
    pub remote: Option<String>,
    /// the host of that remote as a sign-in is kept for it; none: it is none that is
    /// signed in at
    pub remote_host: Option<String>,
    /// a merge was begun and is not concluded (`NotesApp::git_conflicts`): the next commit
    /// concludes it, `Command::GitAbortMerge` gives it up
    pub merging: bool,
    /// there is something to push, and a pull can be begun
    pub can_push: bool,
    pub can_pull: bool,
    /// what the panel says under what can be asked of the remote: why there is nothing to
    /// push, what a pull waits for
    pub hints: Vec<String>,
    /// the remote did not take the last push, because it has commits the branch has not:
    /// what is said of it, where a pull is offered
    pub push_rejected: Option<String>,
    /// the changed files of the vault, by their groups
    pub groups: Vec<GitGroup>,
}

fn state(core: &Core) -> Option<&State> {
    core.git.as_ref().map(|git| git.state())
}

fn change(change: &git::FileChange) -> GitChange {
    GitChange {
        rel: rel_str(&change.rel),
        kind: change.kind.into(),
        letter: change.kind.letter().to_string(),
    }
}

pub(crate) fn view(host: &Host) -> GitView {
    let core = &host.core;
    let unknown = State::Unknown;
    let state = state(core).unwrap_or(&unknown);
    let summary = state
        .summary(core.git_sync(), std::time::SystemTime::now())
        .into_iter()
        .map(|(tone, text)| {
            let tone = match tone {
                Tone::Title => GitTone::Title,
                Tone::Muted => GitTone::Muted,
                Tone::Warn => GitTone::Warn,
            };
            GitLine { tone, text }
        })
        .collect();
    let status = match state {
        State::Unknown => GitStatus::Unknown,
        State::NoRepo => GitStatus::NoRepo,
        State::Repo(_) => GitStatus::Repo,
        State::Failed(_) => GitStatus::Failed,
    };
    let Some(repo) = state.repo() else {
        return GitView {
            status,
            summary,
            branch: None,
            upstream: None,
            remote: None,
            remote_host: None,
            merging: false,
            can_push: false,
            can_pull: false,
            hints: vec![],
            push_rejected: None,
            groups: vec![],
        };
    };
    let mut groups: Vec<GitGroup> = vec![];
    for row in (0..repo.changes.rows()).filter_map(|k| repo.changes.row(k)) {
        match (row, groups.last_mut()) {
            (git::Row::Group { title, .. }, _) => groups.push(GitGroup {
                title: tr(title).to_string(),
                changes: vec![],
            }),
            (git::Row::File { change: file, .. }, Some(group)) => group.changes.push(change(file)),
            (git::Row::File { .. }, None) => {}
        }
    }
    GitView {
        status,
        summary,
        branch: repo.branch.clone(),
        upstream: repo.upstream.as_ref().map(|up| GitUpstream {
            name: up.name.clone(),
            ahead: up.ahead as u32,
            behind: up.behind as u32,
        }),
        remote: repo.remote.clone(),
        remote_host: repo.remote_host.clone(),
        merging: repo.merging,
        can_push: repo.to_push(),
        can_pull: repo.to_pull(),
        hints: repo
            .remote_hints()
            .into_iter()
            .map(|hint| tr(hint).to_string())
            .collect(),
        push_rejected: core
            .git_outcome()
            .filter(|(_, outcome)| *outcome == Outcome::PushRejected)
            .and_then(|(_, outcome)| outcome.told()),
        groups,
    }
}

/// What git is doing that changes the repository, one thing at a time, and how far a
/// transfer to or from the remote is (`NotesApp::git_progress`).
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct GitProgress {
    pub doing: GitDoing,
    /// it talks to a remote, and can be given up (`Command::GitCancel`)
    pub remote: bool,
    /// it in a line, in the language of the interface; empty for what tells nothing of
    /// how far it is
    pub text: String,
    /// the objects received or sent, and how many there are in all (0: not known yet)
    pub objects: u32,
    pub total: u32,
    /// the user asked for it to be given up, and git has not stopped yet
    pub cancelling: bool,
}

pub(crate) fn progress(host: &Host) -> Option<GitProgress> {
    let doing = host.core.git_doing()?;
    let at = host.core.git_progress();
    Some(GitProgress {
        doing: doing.into(),
        remote: doing.remote(),
        text: at.map(|at| at.told(doing)).unwrap_or_default(),
        objects: at.map_or(0, |at| at.objects as u32),
        total: at.map_or(0, |at| at.total as u32),
        cancelling: at.is_some_and(|at| at.cancelling),
    })
}

/// Where the repository stood when the user was asked whether to give a merge up
/// (`GitConflicts::standing`): handed back as it was with their yes
/// (`Command::GitAbortMerge`), so that the merge they were asked about is given up and
/// nothing else — not where another branch or commit is checked out by then, or another
/// merge goes on. Not to be made up or changed by the app.
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct GitStanding {
    pub branch: Option<String>,
    pub head: Option<String>,
    pub merge: Option<String>,
}

impl From<git::Standing> for GitStanding {
    fn from(s: git::Standing) -> Self {
        GitStanding {
            branch: s.branch,
            head: s.head,
            merge: s.merge,
        }
    }
}

impl From<GitStanding> for git::Standing {
    fn from(s: GitStanding) -> Self {
        git::Standing {
            branch: s.branch,
            head: s.head,
            merge: s.merge,
        }
    }
}

/// The files a merge that is going on left in conflict (`NotesApp::git_conflicts`). Each is
/// settled by editing it until no conflict markers are left and marking it as resolved
/// (`Command::GitResolve`); the merge is concluded by a commit, or given up
/// (`Command::GitAbortMerge`).
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct GitConflicts {
    /// which merge it is: the commit that is merged in, by its name
    pub merge: String,
    /// where the repository stands with it, as it was read: kept when the user is asked
    /// whether to give the merge up, and handed to `Command::GitAbortMerge`
    pub standing: GitStanding,
    /// the branch that is merged into, where one is checked out, and what is merged in
    pub branch: Option<String>,
    pub incoming: String,
    /// the files of the vault in conflict that are text
    pub files: Vec<String>,
    /// those that are not, are too large to compare, or are hidden: settled as a whole
    pub yours: Vec<String>,
    /// how many files beside the vault are in conflict: the merge cannot be concluded here
    pub outside: u32,
    /// what the user is told when the merge stops, in the language of the interface
    pub said: String,
}

pub(crate) fn conflicts(host: &Host) -> Option<GitConflicts> {
    let told = host.core.git_conflicts()?;
    let standing = state(&host.core)?.repo()?.standing().into();
    // (there is no agent in this app, and none to set up: the remark that says where one
    // is set up is the window's and the terminal's)
    let said = told.said(Help::None);
    let said = said
        .strip_suffix(&format!(
            " {}",
            tr("(No agent is set up: its endpoint is set in the settings, AI agent.)")
        ))
        .map(str::to_string)
        .unwrap_or(said);
    let rels = |files: &[std::path::PathBuf]| files.iter().map(|rel| rel_str(rel)).collect();
    Some(GitConflicts {
        merge: told.merge,
        standing,
        branch: told.branch,
        incoming: told.incoming,
        files: rels(&told.files),
        yours: rels(&told.yours),
        outside: told.outside as u32,
        said,
    })
}

/// A commit, as the history of a file lists it.
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct GitCommit {
    /// its name in full (`Command::ShowDiff` shows what it changed), and cut short
    pub id: String,
    pub short: String,
    pub author: String,
    /// when it was made, where the user is, as the app shows every date
    pub date: String,
    /// the first line of its message
    pub summary: String,
}

/// The history of a file, as far as it was read (`NotesApp::git_log`).
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct GitLog {
    pub rel: String,
    /// the commits that changed the file, the newest first
    pub commits: Vec<GitCommit>,
    /// older commits were not looked at yet (`Command::GitLogMore`)
    pub more: bool,
    /// a page is being read: `Effect::GitChanged` tells when it is there
    pub reading: bool,
    /// why it could not be read
    pub problem: Option<String>,
    /// the file has changes that are not committed (`Command::GitChanges` shows them)
    pub uncommitted: Option<GitKind>,
}

/// The history of the file at `rel`, where that is the one git holds.
pub(crate) fn log(host: &Host, rel: &Path) -> Option<GitLog> {
    let held = host.core.git_log().filter(|log| log.rel == rel)?;
    Some(GitLog {
        rel: rel_str(&held.rel),
        commits: held
            .commits
            .iter()
            .map(|c| GitCommit {
                id: c.id.clone(),
                short: c.short.clone(),
                author: c.author.clone(),
                date: c.date(),
                summary: c.summary.clone(),
            })
            .collect(),
        more: held.more,
        reading: held.reading,
        problem: held.problem.as_ref().map(Problem::text),
        uncommitted: host
            .core
            .git_changes()
            .and_then(|changes| changes.kind(rel))
            .map(GitKind::from),
    })
}

/// Which side of a comparison a line is of.
#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum GitSide {
    /// in both: shown around what changed
    Context,
    Added,
    Removed,
}

/// A line of a comparison, with its number in the file as it was and as it is.
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct GitDiffLine {
    pub side: GitSide,
    pub old: Option<u32>,
    pub new: Option<u32>,
    /// without the end of its line
    pub text: String,
}

/// A row of a comparison shown in one column.
#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum GitDiffRow {
    /// the header of a stretch of changes: an entry of `GitDiff::headers`
    Hunk { header: u32 },
    /// an entry of `GitDiff::lines`
    Line { line: u32 },
    /// under a line that ends its file without a line end: the remark that says so
    /// (`GitDiff::no_newline`)
    NoNewline,
}

/// A row of a comparison shown side by side: the line as it was and the line as it is
/// (entries of `GitDiff::lines`), one of which may be missing.
#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum GitDiffPair {
    Hunk {
        header: u32,
    },
    Lines {
        was: Option<u32>,
        is: Option<u32>,
    },
    /// on which side the remark stands that the file ends without a line end
    NoNewline {
        was: bool,
        is: bool,
    },
}

/// What changed in a file (`NotesApp::git_diff`): its changed lines in stretches, each with
/// a few lines around it, laid out in one column (`unified`) and side by side (`split`).
/// Which of the two is drawn is the app's (`Prefs::diff_split`, the width there is).
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct GitDiff {
    pub rel: String,
    /// none: the file as it is in the vault against the last commit; else the commit that
    /// is compared with the one before it
    pub rev: Option<String>,
    /// it is being read: `Effect::GitChanged` tells when it is there. What was read before
    /// stays in sight meanwhile.
    pub reading: bool,
    /// why it could not be read
    pub problem: Option<String>,
    /// what is said in place of lines, where there are none to show: the file is no text,
    /// too large, empty, or unchanged
    pub note: Option<String>,
    /// what became of the file as a whole
    pub kind: Option<GitKind>,
    /// the headers of its stretches, as git writes them: `@@ -3,7 +3,8 @@`
    pub headers: Vec<String>,
    pub lines: Vec<GitDiffLine>,
    pub unified: Vec<GitDiffRow>,
    pub split: Vec<GitDiffPair>,
    /// the largest line number it shows: how wide the numbers stand
    pub numbers: u32,
    /// how many characters its longest line has
    pub longest: u32,
    /// the remark under a line that ends its file without a line end
    pub no_newline: String,
}

/// What git holds of the changes of the file at `rel` in the commit `rev` (none: against
/// the last commit).
pub(crate) fn diff(host: &Host, rel: &Path, rev: Option<&str>) -> Option<GitDiff> {
    let held = host.core.git_diff(rel, rev)?;
    let mut shown = GitDiff {
        rel: rel_str(&held.rel),
        rev: held.rev.clone(),
        reading: held.reading,
        problem: held.problem.as_ref().map(Problem::text),
        note: None,
        kind: None,
        headers: vec![],
        lines: vec![],
        unified: vec![],
        split: vec![],
        numbers: 0,
        longest: 0,
        no_newline: tr("No newline at end of file").to_string(),
    };
    let Some(read) = &held.diff else {
        return Some(shown);
    };
    shown.note = read.note().map(|note| tr(note).to_string());
    shown.kind = read.kind.map(GitKind::from);
    (shown.numbers, shown.longest) = (read.numbers(), read.longest() as u32);
    for row in read.unified() {
        shown.unified.push(match *row {
            git::DiffRow::Hunk(at) => {
                shown.headers.push(read.header(at).to_string());
                GitDiffRow::Hunk { header: at as u32 }
            }
            git::DiffRow::Line(at) => {
                let line = read.line(at);
                let side = match line.side {
                    git::Side::Context => GitSide::Context,
                    git::Side::Added => GitSide::Added,
                    git::Side::Removed => GitSide::Removed,
                };
                shown.lines.push(GitDiffLine {
                    side,
                    old: line.old,
                    new: line.new,
                    text: line.text.clone(),
                });
                GitDiffRow::Line { line: at as u32 }
            }
            git::DiffRow::NoNewline => GitDiffRow::NoNewline,
        });
    }
    let at = |at: Option<usize>| at.map(|at| at as u32);
    shown.split = read
        .split()
        .iter()
        .map(|pair| match *pair {
            git::DiffPair::Hunk(header) => GitDiffPair::Hunk {
                header: header as u32,
            },
            git::DiffPair::Lines(was, is) => GitDiffPair::Lines {
                was: at(was),
                is: at(is),
            },
            git::DiffPair::NoNewline { was, is } => GitDiffPair::NoNewline { was, is },
        })
        .collect();
    Some(shown)
}

/// A sign-in that is kept (`NotesApp::git_signins`): never what signs in.
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct GitSignIn {
    pub host: String,
    /// the remote did not take it when it was last offered
    pub refused: bool,
    /// the vault that has it for itself alone (`VaultRow::dir`, `Command::VaultSignIn`);
    /// none: it is the one of the host, for every vault (`Command::GitSignIn`)
    pub vault: Option<String>,
}

/// The sign-ins that are kept: those of the hosts, then those vaults have of their own.
pub(crate) fn signins(host: &Host) -> Vec<GitSignIn> {
    let core = &host.core;
    let hosts = core
        .git_signins()
        .into_iter()
        .map(|(host, refused)| GitSignIn {
            host,
            refused,
            vault: None,
        });
    let own = core.vaults.iter().filter_map(|vault| {
        let (at, refused) = core.vault_signin(vault)?;
        Some(GitSignIn {
            host: at,
            refused,
            vault: Some(rel_str(vault.strip_prefix(&host.documents).ok()?)),
        })
    });
    hosts.chain(own).collect()
}

/// How the last thing ended that git did to the repository (`Effect::GitOutcome`).
#[derive(uniffi::Enum, Clone, Debug, PartialEq, Eq)]
pub enum GitOutcome {
    /// a commit was made: the message that was typed for it is used up
    Committed {
        id: String,
        short: String,
    },
    /// the commit waits for the user's name and e-mail address (`Command::GitIdentity`),
    /// with its message kept; where git knows one of the two, that one
    NeedsIdentity {
        name: String,
        email: String,
    },
    /// the name and address were written down, and no commit waited for them
    Identified,
    Initialised,
    RemoteSet,
    /// nothing to merge
    UpToDate,
    FastForwarded,
    Merged,
    /// the merge stopped at this many files both sides changed (`NotesApp::git_conflicts`)
    Conflicts {
        files: u32,
    },
    Resolved {
        rel: String,
    },
    Aborted,
    Fetched,
    Pushed,
    NothingToPush,
    /// the remote has commits the branch has not: they are to be pulled first
    PushRejected,
    /// the repository was cloned into this folder of Documents, which is a known vault
    /// now; `opened`: and the open one (`Effect::Opened` told so)
    Cloned {
        dir: String,
        opened: bool,
    },
    Cancelled,
    /// the sign-in is kept in the Keychain; what failed for the want of it is done again
    SignedIn {
        host: String,
    },
    SignedOut {
        host: String,
    },
    /// the remote at `host` asks who is there (`Command::GitSignIn` with this host):
    /// what was asked of it is done again once the user signed in. `rejected`: a sign-in
    /// that is kept was offered and not taken. `hint`: what to sign in with there.
    NeedsSignIn {
        doing: GitDoing,
        host: String,
        rejected: bool,
        hint: String,
    },
    /// it could not be done, and nothing was changed: said already (`Effect::GitProblem`,
    /// `Effect::Error`)
    Failed {
        doing: GitDoing,
    },
}

/// An outcome of the core as the app is told it, and what is said of it in the language
/// of the interface (empty: nothing, or it was said already).
fn outcome(host: &Host, outcome: &Outcome) -> (GitOutcome, String) {
    let told = match outcome {
        Outcome::Committed { id, short, .. } => GitOutcome::Committed {
            id: id.clone(),
            short: short.clone(),
        },
        Outcome::NeedsIdentity { name, email } => GitOutcome::NeedsIdentity {
            name: name.clone(),
            email: email.clone(),
        },
        Outcome::Identified => GitOutcome::Identified,
        Outcome::Initialised => GitOutcome::Initialised,
        Outcome::RemoteSet => GitOutcome::RemoteSet,
        Outcome::UpToDate => GitOutcome::UpToDate,
        Outcome::FastForwarded { .. } => GitOutcome::FastForwarded,
        Outcome::Merged { .. } => GitOutcome::Merged,
        Outcome::Conflicts { files } => GitOutcome::Conflicts {
            files: *files as u32,
        },
        Outcome::Resolved { rel } => GitOutcome::Resolved { rel: rel_str(rel) },
        Outcome::Aborted => GitOutcome::Aborted,
        Outcome::Fetched => GitOutcome::Fetched,
        Outcome::Pushed { .. } => GitOutcome::Pushed,
        Outcome::NothingToPush => GitOutcome::NothingToPush,
        Outcome::PushRejected => GitOutcome::PushRejected,
        Outcome::Cloned { dir } => GitOutcome::Cloned {
            dir: in_documents(host, dir),
            opened: host.core.is_open(dir),
        },
        Outcome::Cancelled => GitOutcome::Cancelled,
        Outcome::SignedIn { host, .. } => GitOutcome::SignedIn { host: host.clone() },
        Outcome::SignedOut { host } => GitOutcome::SignedOut { host: host.clone() },
        Outcome::Failed(doing, Problem::NeedsAuth { host, rejected }) => GitOutcome::NeedsSignIn {
            doing: (*doing).into(),
            host: host.clone(),
            rejected: *rejected,
            hint: tr(git::sign_in_hint(host)).to_string(),
        },
        Outcome::Failed(doing, _) => GitOutcome::Failed {
            doing: (*doing).into(),
        },
    };
    // (as the window and the terminal say them)
    let said = match outcome {
        Outcome::Committed { short, note, .. } => {
            let done = tr("Committed {}.").replace("{}", short);
            note.as_ref()
                .map_or(done.clone(), |note| format!("{done} {note}"))
        }
        Outcome::Initialised => tr("The vault is a git repository now.").to_string(),
        Outcome::RemoteSet => tr("The remote is set.").to_string(),
        // (by its folder in Documents: where the app's container is says nothing to a user)
        Outcome::Cloned { dir } => tr("Cloned into “{}”.").replace("{}", &in_documents(host, dir)),
        // (what the app asks with for who commits)
        Outcome::NeedsIdentity { .. } => Problem::NoIdentity.text(),
        Outcome::Failed(doing, problem @ Problem::NeedsAuth { .. }) => {
            format!("{} {}", tr(git::failure_title(*doing)), problem.text())
        }
        other => other.told().unwrap_or_default(),
    };
    (told, said)
}

/// The folder `dir` as the app names a vault (`VaultRow::dir`): by its path in Documents.
fn in_documents(host: &Host, dir: &Path) -> String {
    let real = notes_core::vaults::real(dir);
    let inside = real
        .as_deref()
        .and_then(|real| real.strip_prefix(&host.documents).ok())
        .or_else(|| dir.strip_prefix(&host.documents).ok());
    inside.map_or_else(
        || {
            dir.file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned()
        },
        rel_str,
    )
}

/// What of git the app was told last (`look`).
#[derive(Default)]
pub(crate) struct Seen {
    /// `Host::rev`, and the stamps of the comparisons the diff tabs show
    rev: u64,
    diffs: u64,
    /// which outcome
    outcome: u64,
    busy: Option<(Doing, Option<Progress>)>,
    /// the diff tabs that are open (`git::diff_tabs_mark`)
    tabs: u64,
    /// a merge stopped at conflicts (`CoreEffect::GitConflicts`): told once the repository
    /// is read with that merge in it
    pub conflicts_due: bool,
    /// the folder of Documents the last clone that was begun goes into (`clone_folder`)
    pub cloning: Option<String>,
}

/// The folder of its parent a clone goes into, by its name, as the core makes it of what
/// was typed (`Core::git_clone`); none: `cmd` is no clone, or one the core refuses.
pub(crate) fn clone_folder(cmd: &CoreCommand) -> Option<String> {
    let CoreCommand::GitClone { url, parent, name } = cmd else {
        return None;
    };
    let name = if name.trim().is_empty() {
        git::clone_name(url.trim())
    } else {
        name.clone()
    };
    let dir = notes_core::vaults::folder_for(parent, &name)?;
    Some(dir.file_name()?.to_string_lossy().into_owned())
}

/// The folder of Documents a clone is being made in right now: no vault yet, and none to
/// open.
pub(crate) fn being_cloned(host: &Host) -> Option<&str> {
    host.git
        .cloning
        .as_deref()
        .filter(|_| host.core.git_doing() == Some(Doing::Clone))
}

/// The look at git that ends each turn of the core's thread, in place of the frame of the
/// window: what the core has to be told (which diff tabs are open), and what the app is
/// told is another now (what came of telling the core goes to `fx`).
pub(crate) fn look(host: &mut Host, fx: &mut Vec<CoreEffect>) -> Vec<Effect> {
    let mut told = vec![];
    if host.core.git.is_none() {
        return told;
    }
    // what was read for a diff tab that is closed is let go
    let tabs = || {
        host.core
            .ws
            .tabs
            .iter()
            .map(|t| &t.tab)
            .filter(|tab| matches!(tab, Tab::Diff { .. }))
    };
    let mark = git::diff_tabs_mark(tabs());
    if std::mem::replace(&mut host.git.tabs, mark) != mark {
        let open: Vec<Tab> = tabs().cloned().collect();
        fx.extend(host.core.run(
            CoreCommand::GitDiffKeep(open),
            &mut host.docs as &mut dyn Docs,
        ));
    }
    let core = &host.core;
    let Some(held) = &core.git else { return told };
    // how it ended comes before what is read of the repository after it
    if let Some((n, ended)) = core.git_outcome().filter(|(n, _)| *n != host.git.outcome) {
        let (ended, text) = outcome(host, ended);
        told.push(Effect::GitOutcome {
            outcome: ended,
            text,
        });
        host.git.outcome = *n;
    }
    let diffs = core.ws.tabs.iter().fold(0u64, |sum, t| match &t.tab {
        Tab::Diff { rel, rev } => sum.wrapping_add(
            core.git_diff(rel, rev.as_deref())
                .map_or(0, |held| held.stamp),
        ),
        _ => sum,
    });
    if (held.rev(), diffs) != (host.git.rev, host.git.diffs) {
        (host.git.rev, host.git.diffs) = (held.rev(), diffs);
        told.push(Effect::GitChanged);
    }
    let busy = core
        .git_doing()
        .map(|doing| (doing, core.git_progress().cloned()));
    if busy != host.git.busy {
        host.git.busy = busy;
        told.push(Effect::GitProgress);
    }
    // (asked once the repository is read with the merge in it, which is a moment after
    // the merge stopped; and not at all once git did something else since)
    if host.git.conflicts_due {
        let stopped = matches!(core.git_outcome(), Some((_, Outcome::Conflicts { .. })));
        let going = core.git_conflicts().is_some();
        if !stopped || going {
            host.git.conflicts_due = false;
        }
        if stopped && going {
            told.push(Effect::GitConflicts);
        }
    }
    told
}

/// The Keychain keeps a secret and gives it back: `secret` is written under an account
/// of the test's own (`test:` and `name`, which no sign-in is kept under), read back and
/// removed, through the store the sign-in at a remote uses (`notes_core::secrets`). None:
/// all three went as they should; else what did not. For the app's tests in the simulator
/// and on a device: elsewhere it asks nothing and says so (the tests of this crate never
/// touch the password store of the machine they run on).
#[uniffi::export]
pub fn keychain_check(name: String, secret: String) -> Option<String> {
    #[cfg(target_os = "ios")]
    {
        use notes_core::secrets;
        let account = format!("test:{name}");
        let store = secrets::store();
        let check = || -> Result<(), String> {
            let unavailable = |step: &str, e: secrets::Unavailable| format!("{step}: {}", e.0);
            secrets::save(store.as_ref(), &account, &secret, false)
                .map_err(|e| unavailable("write", e))?;
            let read = secrets::load(store.as_ref(), &account, None, false)
                .map_err(|e| unavailable("read", e))?;
            if read.key.as_deref() != Some(secret.as_str()) {
                return Err(format!(
                    "read: {} came back in place of what was written",
                    if read.key.is_some() {
                        "another secret"
                    } else {
                        "nothing"
                    }
                ));
            }
            secrets::forget(store.as_ref(), &account).map_err(|e| unavailable("remove", e))?;
            match store.get(&account) {
                Ok(None) => Ok(()),
                Ok(Some(_)) => Err("remove: the secret is still there".to_string()),
                Err(e) => Err(unavailable("read after remove", e)),
            }
        };
        let done = check();
        if done.is_err() {
            let _ = secrets::forget(store.as_ref(), &account);
        }
        done.err()
    }
    #[cfg(not(target_os = "ios"))]
    {
        let _ = (name, secret);
        Some("The Keychain is asked on iOS alone.".to_string())
    }
}
