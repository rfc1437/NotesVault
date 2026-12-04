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
use std::path::PathBuf;
use std::time::Instant;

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
    /// Once a frame: take in what was read of the repository, and look at the folder of a
    /// vault that was opened since.
    fn pump(&mut self, core: &mut Core, now: Instant, docs: &mut dyn Docs, out: &mut Vec<Effect>);
    /// Another vault is opened: nothing of the last one's repository is told any more.
    fn clear(&mut self);
    /// Read the repository again. What is known (`state`) stays until that is done; a
    /// reading that was asked for and has not begun is given up for this one.
    fn refresh(&mut self, core: &Core);
    /// What is known of the repository the vault is in.
    fn state(&self) -> &State;
}

impl Core {
    /// Ask what does git (`Core::git`), which is handed the core meanwhile.
    pub(crate) fn with_git(&mut self, f: impl FnOnce(&mut dyn Host, &mut Core)) {
        if let Some(mut host) = self.git.take() {
            f(host.as_mut(), self);
            self.git = Some(host);
        }
    }
}
