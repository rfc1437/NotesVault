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
use notes_core::git::{DiffOf, Doing, Host, Log, Outcome, Problem, SETTLE, SETTLE_AT_MOST, State};
use notes_core::workspace::Tab;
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
    /// the commit that is checked out, as the repository was read last (`repo::Read::head`)
    head: Option<String>,
    /// the history of a file that a panel asked for (`Host::follow`), as far as it is read
    log: Option<Log>,
    /// the commit `log` was read from: where `head` is another, the history is stale
    log_head: Option<String>,
    /// which history `log` is: another number with every one that is asked for. Pages of
    /// one asked for before are not taken.
    serial: u64,
    /// what was read for the diff tabs that are open (`Host::compare`, `keep_diffs`)
    diffs: Vec<Held>,
    change: Change,
    /// how many outcomes there were, of all vaults: the number of the next (a frontend
    /// knows the last it took in by its number, whichever vault it was of)
    outcomes: u64,
    /// how often a comparison was asked for, or one that is held changed: the numbers of
    /// the requests (`Held::serial`) and of what is held (`DiffOf::stamp`)
    asked: u64,
}

/// What is being done that changes the repository, and what is kept for it.
#[derive(Default)]
struct Change {
    doing: Option<Doing>,
    /// the commit or merge that is being made, or that waits for the user to say who they
    /// are (`Host::identify` goes on with it)
    waits: Option<Waits>,
    /// who makes the commits was written down, and what waited for it (`waits`) is done
    /// with the next frame, once all that is typed is saved again (`Git::pump`)
    resume: bool,
    /// files of the vault were written by git (a merge, or one given up): the vault is
    /// read again with the next frame (`Git::pump`), also where nothing watches its folder
    reread: bool,
    /// what became of the last one, and the number of that
    outcome: Option<(u64, Outcome)>,
    /// what is to be told of it with the next frame (`Git::pump`)
    tell: Vec<Effect>,
}

/// What needs to know who makes a commit.
enum Waits {
    /// a commit, with its message
    Commit(String),
    Merge,
}

/// What is held for a diff tab.
struct Held {
    of: DiffOf,
    /// the request whose answer is awaited: that of an earlier one is not taken (its tab
    /// was closed and opened again meanwhile, or it was asked again)
    serial: u64,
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
        self.diffs.clear();
        // (what was being done to the last vault's repository is done there, or not: it
        // is no longer told here. The message typed for it is the frontend's to keep.)
        self.change = Change::default();
        self.visit += 1;
        // the history that was read is of a file of the last vault
        if self.log.take().is_some() {
            self.serial += 1;
            self.rev += 1;
            if let Some(worker) = &self.worker {
                worker.ask(Job::LogEnd);
            }
        }
    }

    /// The worker, started where there is none yet. None where it cannot be started, which
    /// is told as the state of the repository.
    fn worker(&mut self, wake: fn()) -> Option<&Worker> {
        if self.worker.is_none() {
            match Worker::start(wake) {
                Ok(worker) => self.worker = Some(worker),
                Err(e) => self.know(State::Failed(Problem::Other(e.to_string()))),
            }
        }
        self.worker.as_ref()
    }

    /// Whether the history held is of the repository as it was: `Log::stale`.
    fn date_log(&mut self) {
        let stale = self.head != self.log_head;
        if let Some(log) = self.log.as_mut().filter(|log| log.stale != stale) {
            log.stale = stale;
            self.rev += 1;
        }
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
        let (Some(folder), visit) = (self.folder.clone(), self.visit) else { return };
        if let Some(worker) = self.worker(wake) {
            worker.ask(Job::Status { folder, visit });
        }
    }

    fn take(&mut self, done: Done, wake: fn()) {
        match done {
            // (not what was read for a vault that was left meanwhile)
            Done::Status { visit, read: repo::Read { state, watch, head } } if visit == self.visit => {
                self.know(state);
                self.head = head;
                self.date_log();
                // The repository was read again because something changed, in the vault
                // or in what is committed: what a file is against the last commit may be
                // another thing now. (What a commit changed is what it always was.)
                for held in self.diffs.iter_mut().map(|held| &mut held.of).filter(|held| held.rev.is_none() && !held.stale) {
                    self.asked += 1;
                    (held.stale, held.stamp) = (true, self.asked);
                    self.rev += 1;
                }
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
            // (not a page of a history that was asked for before the one that is wanted)
            Done::Log { serial, first, page } if serial == self.serial => {
                let Some(log) = &mut self.log else { return };
                if first {
                    log.commits.clear();
                }
                log.commits.extend(page.commits);
                (log.more, log.reading, log.problem) = (page.more, false, page.problem);
                // (where the reading failed, the history is still the one asked for at that
                // commit: it is not asked for again until another is checked out)
                if let Some(head) = page.head {
                    self.log_head = Some(head);
                }
                self.rev += 1;
                self.date_log();
            }
            Done::Log { .. } => {}
            Done::Changed { visit, doing, made, who } if visit == self.visit => {
                self.change.doing = None;
                self.rev += 1;
                let waits = self.change.waits.is_some();
                // (whatever came of a merge, or of giving one up: files may be other ones now)
                self.change.reread = matches!(doing, Doing::Merge | Doing::Abort) && made != Ok(Outcome::UpToDate);
                let outcome = match made {
                    // the commit (or merge) waits for who makes it, with its message kept
                    Err(Problem::NoIdentity) if waits => Outcome::NeedsIdentity { name: who.0, email: who.1 },
                    // what was given is no name and address: told, and asked for again, for
                    // the commit that still waits
                    Err(problem) if doing == Doing::Identity && waits => {
                        self.change.tell.push(notes_core::git::problem_effect(doing, &problem));
                        Outcome::NeedsIdentity { name: who.0, email: who.1 }
                    }
                    Err(problem) => {
                        self.change.waits = None;
                        self.change.tell.push(notes_core::git::problem_effect(doing, &problem));
                        Outcome::Failed(doing, problem)
                    }
                    // (the commit that waited for it is made with the next frame: `pump`)
                    Ok(Outcome::Identified) if waits => return self.change.resume = true,
                    Ok(done) => {
                        self.change.waits = None;
                        done
                    }
                };
                let failed = matches!(outcome, Outcome::Failed(..) | Outcome::NeedsIdentity { .. });
                self.outcomes += 1;
                self.change.outcome = Some((self.outcomes, outcome));
                // the repository is another now: read again (and with it the history shown)
                if !failed {
                    self.ask(wake);
                }
            }
            Done::Changed { .. } => {}
            Done::Diff { serial, read } => {
                // (none: its tab was closed meanwhile, or what it shows was asked for anew)
                let Some(held) = self.diffs.iter_mut().find(|held| held.serial == serial).map(|held| &mut held.of) else { return };
                held.reading = false;
                match read {
                    // (what was read before stays where it could not be read again)
                    Ok(diff) => (held.diff, held.problem) = (Some(diff), None),
                    Err(problem) => held.problem = Some(problem),
                }
                self.asked += 1;
                held.stamp = self.asked;
                self.rev += 1;
            }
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
    fn pump(&mut self, core: &mut Core, now: Instant, docs: &mut dyn Docs, out: &mut Vec<Effect>) {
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
                    // (what it was doing is not told done: whether it was, the next reading says)
                    (self.change.doing, self.change.waits) = (None, None);
                    // (and with it what read the history: no page of it follows, and none
                    // can be asked of the next worker)
                    if self.log.take().is_some() {
                        self.serial += 1;
                        self.rev += 1;
                    }
                    // (nor does what was asked of it for a diff tab: asked again by the
                    // tab once the repository is read)
                    for held in &mut self.diffs {
                        self.asked += 1;
                        (held.of.reading, held.of.stale, held.of.stamp, held.serial) = (false, true, self.asked, 0);
                    }
                    self.know(State::Failed(Problem::Other(tr("Git stopped working unexpectedly.").to_string())));
                }
            }
        }
        // The commit that waited for who makes it: made now, where all that is typed is
        // saved still (something may have been typed, or a conflict come up, meanwhile).
        if std::mem::take(&mut self.change.resume)
            && let Some(waits) = self.change.waits.take()
        {
            let mut said = vec![];
            match (core.git_save_first(docs, &mut said), waits) {
                (true, Waits::Commit(message)) => self.commit(core, message),
                (true, Waits::Merge) => self.merge(core),
                (false, waits) => {
                    self.outcomes += 1;
                    let doing = if matches!(waits, Waits::Merge) { Doing::Merge } else { Doing::Commit };
                    self.change.outcome = Some((self.outcomes, Outcome::Failed(doing, Problem::Other(String::new()))));
                }
            }
            out.append(&mut said);
        }
        // What git wrote of the vault's files is read now: nothing typed stands against it
        // (all was saved before), and a folder that nothing watches tells of no change.
        if std::mem::take(&mut self.change.reread) {
            out.extend(core.rescan(docs));
        }
        // (what came of something that changed the repository is told with the frame that takes it in)
        out.append(&mut self.change.tell);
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

    fn follow(&mut self, core: &Core, rel: PathBuf) {
        let (Some(folder), true) = (self.folder.clone(), self.state.repo().is_some()) else { return };
        self.serial += 1;
        self.rev += 1;
        // (the history of the same file as it was read before stays in sight meanwhile)
        let commits = self.log.take().filter(|log| log.rel == rel).map(|log| log.commits).unwrap_or_default();
        self.log = Some(Log { rel: rel.clone(), commits, more: false, reading: true, stale: false, problem: None });
        self.log_head = self.head.clone();
        let serial = self.serial;
        if let Some(worker) = self.worker(core.wake) {
            worker.ask(Job::Log { folder, rel, serial });
        }
    }

    fn more(&mut self, _core: &Core) {
        let (Some(log), Some(worker)) = (&mut self.log, &self.worker) else { return };
        if log.more && !log.reading {
            log.reading = true;
            self.rev += 1;
            worker.ask(Job::LogMore { serial: self.serial });
        }
    }

    fn log(&self) -> Option<&Log> {
        self.log.as_ref()
    }

    fn compare(&mut self, core: &Core, rel: PathBuf, rev: Option<String>) {
        let (Some(folder), true) = (self.folder.clone(), self.state.repo().is_some()) else { return };
        self.asked += 1;
        let serial = self.asked;
        match self.diffs.iter_mut().find(|held| held.of.rel == rel && held.of.rev == rev) {
            // (what was read stays in sight until it is read again)
            Some(held) => (held.of.reading, held.of.stale, held.of.stamp, held.serial) = (true, false, serial, serial),
            None => self.diffs.push(Held { of: DiffOf { rel: rel.clone(), rev: rev.clone(), diff: None, reading: true, stale: false, problem: None, stamp: serial }, serial }),
        }
        self.rev += 1;
        if let Some(worker) = self.worker(core.wake) {
            worker.ask(Job::Diff { folder, serial, rel, rev });
        }
    }

    fn diff(&self, rel: &Path, rev: Option<&str>) -> Option<&DiffOf> {
        self.diffs.iter().map(|held| &held.of).find(|held| held.rel == rel && held.rev.as_deref() == rev)
    }

    fn diffs(&self) -> usize {
        self.diffs.len()
    }

    fn commit(&mut self, core: &Core, message: String) {
        let (Some(folder), true, None) = (self.folder.clone(), self.state.repo().is_some(), self.change.doing) else { return };
        (self.change.doing, self.change.waits) = (Some(Doing::Commit), Some(Waits::Commit(message.clone())));
        self.rev += 1;
        let (visit, now) = (self.visit, notes_core::clock::unix_now());
        if let Some(worker) = self.worker(core.wake) {
            worker.ask(Job::Commit { folder, visit, message, now });
        }
    }

    fn identify(&mut self, core: &Core, name: String, email: String) {
        let (Some(folder), true, None) = (self.folder.clone(), self.state.repo().is_some(), self.change.doing) else { return };
        self.change.doing = Some(Doing::Identity);
        self.rev += 1;
        let visit = self.visit;
        if let Some(worker) = self.worker(core.wake) {
            worker.ask(Job::Identify { folder, visit, name, email });
        }
    }

    fn init(&mut self, core: &Core) {
        // (in a folder that is in a repository there is nothing to make: told by the worker,
        // which looks at the folder as it is then)
        let (Some(folder), None) = (self.folder.clone(), self.change.doing) else { return };
        self.change.doing = Some(Doing::Init);
        self.rev += 1;
        let visit = self.visit;
        if let Some(worker) = self.worker(core.wake) {
            worker.ask(Job::Init { folder, visit });
        }
    }

    fn set_remote(&mut self, core: &Core, url: String) {
        let (Some(folder), true, None) = (self.folder.clone(), self.state.repo().is_some(), self.change.doing) else { return };
        self.change.doing = Some(Doing::Remote);
        self.rev += 1;
        let visit = self.visit;
        if let Some(worker) = self.worker(core.wake) {
            worker.ask(Job::Remote { folder, visit, url });
        }
    }

    fn merge(&mut self, core: &Core) {
        let (Some(folder), true, None) = (self.folder.clone(), self.state.repo().is_some(), self.change.doing) else { return };
        (self.change.doing, self.change.waits) = (Some(Doing::Merge), Some(Waits::Merge));
        self.rev += 1;
        let (visit, now) = (self.visit, notes_core::clock::unix_now());
        if let Some(worker) = self.worker(core.wake) {
            worker.ask(Job::Merge { folder, visit, now });
        }
    }

    fn resolve(&mut self, core: &Core, rel: PathBuf, anyway: bool) {
        let (Some(folder), true, None) = (self.folder.clone(), self.state.repo().is_some(), self.change.doing) else { return };
        self.change.doing = Some(Doing::Resolve);
        self.rev += 1;
        let visit = self.visit;
        if let Some(worker) = self.worker(core.wake) {
            worker.ask(Job::Resolve { folder, visit, rel, anyway });
        }
    }

    fn abort_merge(&mut self, core: &Core) {
        let (Some(folder), true, None) = (self.folder.clone(), self.state.repo().is_some(), self.change.doing) else { return };
        self.change.doing = Some(Doing::Abort);
        self.rev += 1;
        let visit = self.visit;
        if let Some(worker) = self.worker(core.wake) {
            worker.ask(Job::Abort { folder, visit });
        }
    }

    fn doing(&self) -> Option<Doing> {
        self.change.doing
    }

    fn waits(&self) -> Option<Doing> {
        self.change.waits.as_ref().map(|waits| if matches!(waits, Waits::Merge) { Doing::Merge } else { Doing::Commit })
    }

    fn outcome(&self) -> Option<&(u64, Outcome)> {
        self.change.outcome.as_ref()
    }

    fn keep_diffs(&mut self, shown: &[Tab]) {
        self.diffs.retain(|held| shown.iter().any(|tab| matches!(tab, Tab::Diff { rel, rev } if *rel == held.of.rel && *rev == held.of.rev)));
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
