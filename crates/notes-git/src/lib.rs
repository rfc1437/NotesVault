//! Git for a vault of Notes Vault: the repository the vault is in, read in-process with
//! libgit2 (`git2`), which this crate alone knows. The app sees it as `notes_core::git::Host`
//! and as the plain data of that module.
//!
//! Nothing of git runs on the thread the core lives on: every job goes to a thread of its
//! own (`work`), and what came of it is taken in once a frame (`Git::pump`). The tasks named
//! in comments (`G1`…) are those of GITPLAN.md.
mod repo;
#[cfg(any(test, feature = "test-hooks"))]
pub mod test_hooks;
#[cfg(test)]
mod tests;
mod work;

use notes_core::app::Core;
use notes_core::git::{Host, Problem, SETTLE, SETTLE_AT_MOST, State};
use notes_core::i18n::tr;
use notes_core::vault::{Docs, Effect};
use notes_core::watch::Watch;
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
    /// another number with every other `state` (`Host::rev`)
    rev: u64,
    /// what the vault told of changes below its folder when it was asked last (`Vault::stirred`)
    stirred: u64,
    /// something changed below the folder since the repository was read: it is read again
    /// at this time, unless more changes by then (`SETTLE`)
    due: Option<Instant>,
    /// when the first of those changes was seen: however many follow, the repository is
    /// read once that is `SETTLE_AT_MOST` ago
    first: Option<Instant>,
    /// the folders of the repository that are not below the vault's (`repo::state`): what
    /// changes there is a change like one below the vault's
    outside: Vec<Outside>,
}

/// A folder the repository keeps what it knows in, outside the vault's folder.
struct Outside {
    dir: PathBuf,
    /// none: the system refuses to watch it (what changes there is seen with the next
    /// change in the vault)
    watch: Option<Watch>,
}

impl Git {
    /// The vault in `folder` is the one that is open from now on (none: no vault is).
    fn turn_to(&mut self, folder: Option<PathBuf>) {
        (self.folder, self.due, self.first) = (folder, None, None);
        self.know(State::Unknown);
        self.outside.clear();
        self.visit += 1;
    }

    /// What is known of the repository is `state` from now on.
    fn know(&mut self, state: State) {
        if self.state != state {
            self.state = state;
            self.rev += 1;
        }
    }

    /// Ask the worker to read the repository of the vault again.
    fn ask(&mut self, wake: fn()) {
        let Some(folder) = self.folder.clone() else { return };
        if self.worker.is_none() {
            match Worker::start(wake) {
                Ok(worker) => self.worker = Some(worker),
                Err(e) => return self.know(State::Failed(Problem::Other(e.to_string()))),
            }
        }
        if let Some(worker) = &self.worker {
            worker.ask(Job::Status { folder, visit: self.visit });
        }
    }

    fn take(&mut self, done: Done, wake: fn()) {
        match done {
            // (not what was read for a vault that was left meanwhile)
            Done::Status { visit, state, watch } if visit == self.visit => {
                self.know(state);
                if !self.outside.iter().map(|o| &o.dir).eq(&watch) {
                    self.outside = watch.into_iter().map(|dir| Outside { watch: Watch::new(&dir, wake).ok(), dir }).collect();
                    // What changed in those folders between that reading and the watch
                    // on them no report tells (another branch with the same files
                    // changes nothing else): read once more, with the watch in place.
                    if !self.outside.is_empty() {
                        self.ask(wake);
                    }
                }
            }
            Done::Status { .. } => {}
        }
    }

    /// Whether anything was reported in the folders of the repository outside the vault's
    /// since this was asked last.
    fn stirred_outside(&mut self) -> bool {
        let mut stirred = false;
        for Outside { dir, watch } in &mut self.outside {
            if let Some(watch) = watch {
                // (which files: not asked, the repository is read as a whole)
                watch.take(dir, dir);
                stirred |= watch.take_stirred();
            }
        }
        stirred
    }
}

impl Host for Git {
    fn pump(&mut self, core: &mut Core, now: Instant, _docs: &mut dyn Docs, out: &mut Vec<Effect>) {
        let folder = core.vault.folder().map(Path::to_path_buf);
        let stirred = std::mem::replace(&mut self.stirred, core.vault.stirred()) != core.vault.stirred();
        let stirred = self.stirred_outside() || stirred;
        if folder != self.folder {
            // (read now: what changed before is in what is read)
            self.turn_to(folder);
            self.ask(core.wake);
        } else if stirred && self.folder.is_some() {
            let first = *self.first.get_or_insert(now);
            self.due = Some((now + SETTLE).min(first + SETTLE_AT_MOST));
        }
        match self.due {
            Some(due) if now >= due => {
                (self.due, self.first) = (None, None);
                self.ask(core.wake);
            }
            Some(due) => out.push(Effect::WakeAfter(due - now)),
            None => {}
        }
        while let Some(worker) = &self.worker {
            match worker.next() {
                Ok(Some(done)) => self.take(done, core.wake),
                Ok(None) => break,
                // (the next job starts another)
                Err(work::Gone) => {
                    self.worker = None;
                    self.know(State::Failed(Problem::Other(tr("Git stopped working unexpectedly.").to_string())));
                }
            }
        }
    }

    fn clear(&mut self) {
        // (the vault that is opened is found by the next `pump`, also where it is this one again)
        self.turn_to(None);
    }

    fn refresh(&mut self, core: &Core) {
        // (and not once more for what changed before)
        (self.due, self.first) = (None, None);
        self.ask(core.wake);
    }

    fn state(&self) -> &State {
        &self.state
    }

    fn rev(&self) -> u64 {
        self.rev
    }
}

/// `core` has git from now on: a `Git` of its own, which looks at the vault's folder with
/// the next frame.
pub fn install(core: &mut Core) {
    // (in a test, before any worker there can be: nothing of how git is set up on the
    // machine reaches it, and no test has to think of that)
    #[cfg(any(test, feature = "test-hooks"))]
    test_hooks::own_settings();
    core.git = Some(Box::new(Git::default()));
}
