//! The thread all git work is done on, one for the app: it takes jobs (`Job`), does them one
//! after the other, and tells what came of each (`Done`, with `wake`). The thread the core
//! lives on takes that in between two frames (`crate::Git::pump`). That is the pattern the
//! agent's turns use (`notes_agent::turn`).
use notes_core::git::State;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};

/// What the worker is asked to do.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Job {
    /// read what the repository of the vault in `folder` is and how it stands, for the
    /// visit `visit` of it (`crate::Git::visit`)
    Status { folder: PathBuf, visit: u64 },
    /// a job that goes wrong as none should: the worker's thread ends with it
    #[cfg(test)]
    Panic,
}

impl Job {
    /// Whether `older`, which waits, need not be done once this is asked: what it would read
    /// is read by this one, later.
    fn replaces(&self, older: &Job) -> bool {
        matches!((self, older), (Job::Status { .. }, Job::Status { .. }))
    }

    fn run(self) -> Done {
        match self {
            Job::Status { folder, visit } => {
                let (state, watch) = crate::repo::state(&folder);
                Done::Status { visit, state, watch }
            }
            #[cfg(test)]
            Job::Panic => panic!("a job of a test's that ends the worker"),
        }
    }
}

/// What came of a job.
pub(crate) enum Done {
    /// how the repository of the vault stands that was open at the visit `visit`, and the
    /// folders it keeps what it knows in that are not below the vault's (`crate::repo::state`)
    Status { visit: u64, state: State, watch: Vec<PathBuf> },
}

/// `job` waits with `waiting` from now on, in place of those it makes needless.
fn queue(waiting: &mut VecDeque<Job>, job: Job) {
    waiting.retain(|older| !job.replaces(older));
    waiting.push_back(job);
}

/// The worker, as the thread of the core holds it. Let go, its thread ends after the job it
/// is at.
pub(crate) struct Worker {
    jobs: Sender<Job>,
    done: Receiver<Done>,
}

/// The worker's thread is gone without a word (it cannot be, short of a panic there).
pub(crate) struct Gone;

impl Worker {
    /// Start the thread. `wake` is called on it with everything it tells.
    pub(crate) fn start(wake: fn()) -> std::io::Result<Worker> {
        let (jobs, asked) = channel();
        let (tx, done) = channel();
        std::thread::Builder::new().name("notes-git".into()).spawn(move || run(&asked, tx, wake))?;
        Ok(Worker { jobs, done })
    }

    pub(crate) fn ask(&self, job: Job) {
        let _ = self.jobs.send(job);
    }

    /// The next thing the worker told, if any is there.
    pub(crate) fn next(&self) -> Result<Option<Done>, Gone> {
        match self.done.try_recv() {
            Ok(done) => Ok(Some(done)),
            Err(TryRecvError::Empty) => Ok(None),
            Err(TryRecvError::Disconnected) => Err(Gone),
        }
    }
}

/// What the worker tells with. Where its thread ends with a panic, the app is woken once
/// more, after the channel is shut: the frame it takes for that finds the worker gone
/// (`Worker::next`) and says so, and does not wait for a job that is never done.
struct Teller {
    tx: Option<Sender<Done>>,
    wake: fn(),
}

impl Teller {
    /// Whether there was somebody to tell.
    fn tell(&self, done: Done) -> bool {
        let told = self.tx.as_ref().is_some_and(|tx| tx.send(done).is_ok());
        if told {
            (self.wake)();
        }
        told
    }
}

impl Drop for Teller {
    fn drop(&mut self) {
        self.tx = None;
        // (not where the worker was let go: nobody waits for it then)
        if std::thread::panicking() {
            (self.wake)();
        }
    }
}

fn run(asked: &Receiver<Job>, tx: Sender<Done>, wake: fn()) {
    let teller = Teller { tx: Some(tx), wake };
    let mut waiting = VecDeque::new();
    loop {
        if waiting.is_empty() {
            // (nobody is left to ask: the worker was let go)
            let Ok(job) = asked.recv() else { return };
            waiting.push_back(job);
        }
        // all that was asked meanwhile, so that a job never runs for what a later one covers
        for job in asked.try_iter() {
            queue(&mut waiting, job);
        }
        let Some(job) = waiting.pop_front() else { continue };
        if !teller.tell(job.run()) {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A newer request for the status takes the place of one that still waits.
    #[test]
    fn a_newer_status_request_replaces_one_that_waits() {
        let status = |folder: &str| Job::Status { folder: folder.into(), visit: 1 };
        let mut waiting = VecDeque::new();
        queue(&mut waiting, status("a"));
        queue(&mut waiting, status("b"));
        assert_eq!(waiting, [status("b")]);
    }
}
