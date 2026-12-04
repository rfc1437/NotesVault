//! Git for a vault of Notes Vault: the repository the vault is in, read in-process with
//! libgit2 (`git2`), which this crate alone knows. The app sees it as `notes_core::git::Host`
//! and as the plain data of that module.
//!
//! Nothing of git runs on the thread the core lives on: every job goes to a thread of its
//! own (`work`), and what came of it is taken in once a frame (`Git::pump`). The tasks named
//! in comments (`G1`…) are those of GITPLAN.md.
mod repo;
#[cfg(test)]
mod tests;
mod work;

use notes_core::app::Core;
use notes_core::git::{Host, Problem, State};
use notes_core::i18n::tr;
use notes_core::vault::{Docs, Effect};
use std::path::{Path, PathBuf};
use std::time::Instant;
use work::{Done, Job, Worker};

/// Git for the vault that is open, as the core holds it (`Core::git`).
#[derive(Default)]
pub struct Git {
    /// the thread the work is done on, from the first job on
    worker: Option<Worker>,
    /// the folder of the vault `state` is told of
    folder: Option<PathBuf>,
    /// which visit of a vault this is: another number with every vault that is opened, also
    /// where it is one that was open before. What was read for an earlier visit is not told
    /// (a folder alone does not say so: the vault may have been left and opened again).
    visit: u64,
    state: State,
}

impl Git {
    /// The vault in `folder` is the one that is open from now on (none: no vault is).
    fn turn_to(&mut self, folder: Option<PathBuf>) {
        (self.folder, self.state) = (folder, State::Unknown);
        self.visit += 1;
    }

    /// Ask the worker to read the repository of the vault again.
    fn ask(&mut self, wake: fn()) {
        let Some(folder) = self.folder.clone() else { return };
        if self.worker.is_none() {
            match Worker::start(wake) {
                Ok(worker) => self.worker = Some(worker),
                Err(e) => return self.state = State::Failed(Problem::Other(e.to_string())),
            }
        }
        if let Some(worker) = &self.worker {
            worker.ask(Job::Status { folder, visit: self.visit });
        }
    }

    fn take(&mut self, done: Done) {
        match done {
            // (not what was read for a vault that was left meanwhile)
            Done::Status { visit, state } if visit == self.visit => self.state = state,
            Done::Status { .. } => {}
        }
    }
}

impl Host for Git {
    fn pump(&mut self, core: &mut Core, _now: Instant, _docs: &mut dyn Docs, _out: &mut Vec<Effect>) {
        let folder = core.vault.folder().map(Path::to_path_buf);
        if folder != self.folder {
            self.turn_to(folder);
            self.ask(core.wake);
        }
        while let Some(worker) = &self.worker {
            match worker.next() {
                Ok(Some(done)) => self.take(done),
                Ok(None) => break,
                // (the next job starts another)
                Err(work::Gone) => {
                    self.worker = None;
                    self.state = State::Failed(Problem::Other(tr("Git stopped working unexpectedly.").to_string()));
                }
            }
        }
    }

    fn clear(&mut self) {
        // (the vault that is opened is found by the next `pump`, also where it is this one again)
        self.turn_to(None);
    }

    fn refresh(&mut self, core: &Core) {
        self.ask(core.wake);
    }

    fn state(&self) -> &State {
        &self.state
    }
}

/// `core` has git from now on: a `Git` of its own, which looks at the vault's folder with
/// the next frame.
pub fn install(core: &mut Core) {
    core.git = Some(Box::new(Git::default()));
}
