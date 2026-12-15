//! Git for a vault of Notes Vault: the repository the vault is in, read in-process with
//! libgit2 (`git2`), which this crate alone knows. The app sees it as `notes_core::git::Host`
//! and as the plain data of that module.
//!
//! Nothing of git runs on the thread the core lives on: every job goes to a thread of its
//! own (`work`), and what came of it is taken in once a frame (`Git::pump`).
mod net;
mod query;
mod repo;
// (the `ssh` program of the machine: not where the app can start no program)
#[cfg(not(target_os = "ios"))]
mod ssh;
mod suggest;
#[cfg(any(test, feature = "test-hooks"))]
pub mod test_hooks;
#[cfg(test)]
mod tests;
mod work;

use notes_core::app::Core;
use notes_core::git::{DiffOf, Doing, Host, Log, Outcome, Problem, Progress, SETTLE, SETTLE_AT_MOST, State};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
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
    /// how the remote is checked by itself (`Host::sync`)
    sync: notes_core::git::Sync,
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
    /// the frontend has the folders of its vaults watched by nothing (`Core::watch`, as it
    /// was at the last frame): none of `outside` is watched either
    unwatched: bool,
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
    /// how far what is fetched or sent is, while something is (`Host::progress`)
    progress: Option<Progress>,
    /// the user gave up what is fetched or sent: its thread looks at this (another one for
    /// every vault that is opened: a transfer of the last vault's is given up, and is told
    /// nothing through the next one's)
    cancel: Arc<AtomicBool>,
    /// the thread of the clone that is being made lets go of the other end of this when it
    /// is over (`Drop`)
    cloned: Option<std::sync::mpsc::Receiver<()>>,
    /// what the settings are told of sign-ins with the next frame (`Git::pump`: the list
    /// of hosts, and what stands in for a password store). Of whichever vault it was
    /// found out in: a sign-in is for a host, and is kept or forgotten whatever vault is
    /// open by the time the password store has answered.
    noted: Vec<Noted>,
    /// the sign-in of its own the vault had when a remote was last spoken to: the path
    /// the vault is kept under, and the host (`own_signin`)
    own: Option<(PathBuf, String)>,
    /// the sign-in that is being kept is the own one of a vault that is not the open one:
    /// what waited for a sign-in here goes on waiting
    keeping_elsewhere: bool,
    /// how often the repository was read
    readings: u64,
    /// what the tools of the agent asked to be read (`Host::read`): the tickets that are
    /// not answered yet, the answers that are not taken yet, and the last ticket given
    reads: Vec<(u64, work::Cancel)>,
    read: Vec<(u64, Result<String, String>)>,
    tickets: u64,
    /// where a fetch, a pull or a push would go, as it was told apart for a tool of the
    /// agent that asks the user for it (`Host::plan`): by the ticket of that, until it is
    /// done as that (`Host::remote_planned`) or wanted no more
    plans: Vec<(u64, Doing, net::Expect)>,
    /// how many things that change the repository were begun, of all vaults: the number
    /// of the last (`Host::op`)
    ops: u64,
    /// what is expected of the repository for what is begun next (`Host::expecting`)
    expect: Option<notes_core::git::Expecting>,
    /// the merge that is begun next is one that waited for who makes its commit: held to
    /// where the repository stood when it was asked for
    resumed: bool,
    /// how often in a row reading the repository failed in passing (`repo::Read::passing`)
    failed_reads: u32,
    /// it is to be read once more, a moment from now: the last reading failed in passing
    read_again: bool,
    /// a test has the agent's answer wait: not taken while this is set
    #[cfg(test)]
    answers_wait: bool,
    /// how many messages were suggested, of all vaults: the number of the next (a frontend
    /// knows the last it took by its number)
    suggested: u64,
    /// the commit message the agent is asked for (`Host::suggest`)
    suggest: Suggest,
    /// questions to the agent whose answers are wanted no more (of a vault that was left):
    /// told to it with the next frame
    unasked: Vec<u64>,
}

/// A commit message the agent suggests, on its way: asked for by the user (the command),
/// the changes are said on the worker's thread (`suggest::describe`), the agent is asked
/// on a thread of its own (`agent::Host::ask_once`), and what it answers is put before the
/// frontend (`told`).
// ponytail: the answer is for the changes as they were when the user asked; it is let go
// only where the vault is left or git begins something (`Git::drop_suggestion`)
#[derive(Default)]
struct Suggest {
    told: notes_core::git::Suggestion,
    /// which request for the changes the worker is at: an earlier one's answer is not taken
    serial: u64,
    /// the user asked, and the changes are not being said yet
    asked: bool,
    /// the changes are being said
    describing: bool,
    /// the changes as they were said, to ask the agent for with the next frame (or once
    /// it is ready: its key may be being read)
    described: Option<String>,
    /// the question the agent has not answered yet
    ticket: Option<u64>,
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
    /// a pull has fetched: its merge is asked for with the next frame, once all that was
    /// typed meanwhile is saved (`Git::pump`)
    pulled: Option<repo::Pulled>,
    /// files of the vault were written by git (a merge, or one given up): the vault is
    /// read again with the next frame (`Git::pump`), also where nothing watches its folder
    reread: bool,
    /// what was asked of a remote last and ended for the want of a sign-in, and the host
    /// that asked for it: asked again once a sign-in for that host is kept (`again`)
    unsigned: Option<Unsigned>,
    /// where what is being asked of a remote goes, as its thread told it apart
    went: Option<net::Destination>,
    /// a sign-in was kept: what waited for it is asked of the remote with the next frame,
    /// as it would be asked afresh (`Git::pump`)
    again: Option<Again>,
    /// what became of the last one, and the number of that
    outcome: Option<(u64, Outcome)>,
    /// what is to be told of it with the next frame (`Git::pump`)
    tell: Vec<Effect>,
    /// which thing it is that is being done, or was done last (`Git::ops`), and which
    /// one `outcome` is of
    op: u64,
    ended: Option<u64>,
    /// the next thing that is begun goes on with the one before it (the merge of a pull,
    /// after its fetch): it is the same one
    same: bool,
    /// this one was asked by a tool of the agent, which is told how it ends: no dialog
    /// says so where it fails (`Host::quietly`)
    quiet: Option<u64>,
    /// what is being done of the remote was asked of the user and allowed: the commit a
    /// push was allowed to send, and where the repository stood (`net::Expect`)
    approved: Option<(Option<git2::Oid>, Option<notes_core::git::Standing>)>,
    /// what is being cloned, and into which folder: kept for when it is cloned again
    /// after a sign-in
    cloning: Option<(String, PathBuf)>,
    /// a clone is there, in this folder: opened as a vault with the next frame
    /// (`Git::pump`), and told as cloned then
    opens: Option<PathBuf>,
}

/// The reading of the repository that is told as failed where it and all before it in a
/// row failed in passing (`repo::Read::passing`): the third. The two before it leave what
/// was known, and are followed by another.
const READ_TRIES: u32 = 3;

/// What is asked of a remote again once the user signed in (`Change::again`).
struct Again {
    doing: Doing,
    expect: Option<net::Expect>,
    /// it was a tool of the agent's (`Unsigned::quiet`)
    quiet: bool,
    /// it was a clone: of this address, into this folder
    cloning: Option<(String, PathBuf)>,
}

/// What was asked of a remote and ended for the want of a sign-in (`Change::unsigned`): it
/// is asked again once the user signed in — for the branch and the remote it was asked
/// for, and not where another branch is checked out or the remote is another by then.
struct Unsigned {
    doing: Doing,
    /// the host that asked who is there
    host: String,
    /// where it went (`net::Destination`): asked again, it goes there or nowhere
    went: Option<net::Destination>,
    /// what was allowed of it, where a tool of the agent asked the user for it (the commit
    /// a push sends, where the repository stood): asked again, it is that or nothing
    approved: Option<(Option<git2::Oid>, Option<notes_core::git::Standing>)>,
    /// a tool of the agent asked for it: asked again, it is that tool's still, and what
    /// comes of it is told as that (no dialog for a failure, none for conflicts)
    quiet: bool,
    /// it was a clone (`Change::cloning`): cloned again, which has no branch and no
    /// repository to go by
    cloning: Option<(String, PathBuf)>,
}

/// What the settings are told of a sign-in (`Change::noted`): of the one for a host, or
/// (some path) of the one the vault kept under that path has of its own for the host.
enum Noted {
    /// the store could not be asked to forget the sign-in of the host: the settings hold
    /// none of it any more all the same (the host stays listed)
    Uncopied(String, Option<PathBuf>),
    /// one is kept for the host; (some): in the settings themselves, as this
    Kept(String, Option<PathBuf>, Option<notes_core::secrets::Secret>),
    /// none is kept for the host any more
    Forgotten(String, Option<PathBuf>),
    /// the remote did not take the one that is kept for the host
    Refused(String, Option<PathBuf>),
}

/// The sign-in a vault has of its own, as the settings name it: the path the vault is
/// kept under, and the host.
fn own_signin(core: &Core) -> Option<(PathBuf, String)> {
    core.vault.root.as_ref()?;
    let key = core.vault.key();
    let host = core.stored.vault_prefs.get(&key)?.signin.clone()?;
    Some((key, host))
}

/// What needs to know who makes a commit.
enum Waits {
    /// a commit, with its message — and with what was expected of the repository when it
    /// was asked for (`Host::expecting`): made once who makes it is known, it is that
    /// commit still, of the repository as it stood, or none
    Commit(String, Option<notes_core::git::Expecting>),
    /// a merge; of a pull: held to what the pull fetched for it, also when it is begun
    /// again once who makes its commit is known. With where the repository stood when it
    /// was asked for.
    Merge(Option<repo::Pulled>, Option<notes_core::git::Expecting>),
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
        // (what the agent asked of the last vault's repository is answered to nobody)
        self.unread();
        (self.read, self.plans) = (vec![], vec![]);
        // (what was being done to the last vault's repository is done there, or not: it
        // is no longer told here. The message typed for it is the frontend's to keep.)
        self.change = Change::default();
        // (nor is a message suggested for it any more)
        self.drop_suggestion();
        self.suggest = Suggest { serial: self.suggest.serial, ..Suggest::default() };
        // (and what was fetched or sent for it is given up)
        self.cancel.store(true, Ordering::Relaxed);
        (self.cancel, self.progress) = (Arc::default(), None);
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

    /// Something that changes the repository is begun: another one than the last
    /// (`Git::ops`), unless it goes on with it (`Change::same`).
    fn start(&mut self, doing: Doing) {
        if !self.change.same {
            self.ops += 1;
            self.change.op = self.ops;
        }
        self.change.doing = Some(doing);
    }

    /// What became of the thing that was being done.
    fn end(&mut self, outcome: Outcome) {
        self.outcomes += 1;
        (self.change.outcome, self.change.ended) = (Some((self.outcomes, outcome)), Some(self.change.op));
    }

    /// What the agent asked to be read is read for nobody any more.
    fn unread(&mut self) {
        for (_, cancel) in self.reads.drain(..) {
            cancel.set();
        }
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
        // (a kept sign-in the remote refused is marked as that, whichever vault is open)
        if let Done::Changed { made: Err(Problem::NeedsAuth { host, rejected: true }), .. } = &done {
            let own = self.own.as_ref().filter(|(_, at)| at == host).map(|(vault, _)| vault.clone());
            self.noted.push(Noted::Refused(host.clone(), own));
        }
        match done {
            // (not what was read for a vault that was left meanwhile)
            Done::Status { visit, read: repo::Read { state, watch: dirs, head, passing }, .. } if visit == self.visit => {
                self.readings += 1;
                // The repository is there, and reading it failed in passing (a file was
                // being written while it was read): what is known of it stays known —
                // marked as what it was a moment ago — and it is read once more. Not for
                // ever: what fails again and again is told as what it is.
                if passing && self.state.repo().is_some() && self.failed_reads + 1 < READ_TRIES {
                    self.failed_reads += 1;
                    self.read_again = true;
                    if let State::Repo(repo) = &mut self.state
                        && !std::mem::replace(&mut repo.stale, true)
                    {
                        self.rev += 1;
                    }
                    return;
                }
                self.failed_reads = 0;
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
                // (nothing is watched where the frontend has no folder watched: what the
                // vault writes itself is followed all the same, `Vault::stirred`)
                if !self.unwatched && !self.outside.iter().map(|o| &o.dir).eq(&dirs) {
                    self.outside = dirs.into_iter().map(|dir| Outside { watch: Watch::new(&dir, wake).ok(), dir }).collect();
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
            // (how far a transfer is, while the app waits for it)
            Done::Progress { visit, progress } if visit == self.visit && self.change.doing.is_some_and(Doing::remote) => {
                if let Some(at) = &mut self.progress {
                    *at = Progress { cancelling: at.cancelling, ..progress };
                    self.rev += 1;
                }
            }
            Done::Progress { .. } => {}
            // A pull has fetched: its second half is the merge (asked for by `pump`, which
            // can save what was typed meanwhile) — unless it was given up, and so merges nothing.
            Done::Fetched { visit, pulled } if visit == self.visit && self.change.doing == Some(Doing::Pull) => {
                self.progress = None;
                self.rev += 1;
                if self.cancel.load(Ordering::Relaxed) {
                    return self.take(Done::Changed { visit, doing: Doing::Pull, made: Ok(Outcome::Cancelled), who: Default::default(), stood: None }, wake);
                }
                self.change.pulled = Some(pulled);
            }
            Done::Fetched { .. } => {}
            // A sign-in is kept, or forgotten: the settings are told (the list of hosts;
            // the sign-in itself only where the system has no password store) — whichever
            // vault is open by now. What was asked of that host in this vault and ended
            // for the want of one is asked again.
            Done::Kept { visit, doing, host, vault, kept, placed } => {
                match (&placed, doing) {
                    (Ok(_), Doing::SignOut) => self.noted.push(Noted::Forgotten(host.clone(), vault)),
                    // (the store could not be asked to forget: what the settings held of
                    // it is out of them all the same, and the host stays listed)
                    (Err(_), Doing::SignOut) => self.noted.push(Noted::Uncopied(host.clone(), vault)),
                    (Ok(place), _) => self.noted.push(Noted::Kept(host.clone(), vault, (*place == notes_core::secrets::Place::Settings).then_some(kept))),
                    (Err(_), _) => {}
                }
                if visit != self.visit {
                    return;
                }
                self.change.doing = None;
                self.rev += 1;
                let outcome = match placed {
                    Ok(_) if doing == Doing::SignOut => {
                        if !self.keeping_elsewhere {
                            self.change.unsigned = None;
                        }
                        Outcome::SignedOut { host }
                    }
                    Ok(place) if self.keeping_elsewhere => Outcome::SignedIn { host, place },
                    Ok(place) => {
                        self.change.again = self.change.unsigned.take().filter(|waits| waits.host == host && (waits.went.is_some() || waits.cloning.is_some())).map(|waits| Again { doing: waits.doing, quiet: waits.quiet, cloning: waits.cloning, expect: waits.went.map(|goes| net::Expect { goes, approved: waits.approved.is_some(), tip: waits.approved.as_ref().and_then(|(tip, _)| *tip), stands: waits.approved.and_then(|(_, stands)| stands) }) });
                        Outcome::SignedIn { host, place }
                    }
                    // (told as it is: where the store could not be asked to forget, it
                    // may keep the sign-in, and give it out again)
                    Err(why) => {
                        let more = if doing == Doing::SignOut { format!(" {}", tr("The sign-in may still be used: try again when the password store can be reached.")) } else { String::new() };
                        let problem = Problem::Other(format!("{} {why}{more}", tr("The password store could not be asked:")));
                        self.change.tell.push(notes_core::git::problem_effect(doing, &problem));
                        Outcome::Failed(doing, problem)
                    }
                };
                self.end(outcome);
            }
            Done::Queried { ticket, text } => {
                if let Some(at) = self.reads.iter().position(|(asked, _)| *asked == ticket) {
                    self.reads.swap_remove(at);
                    self.read.push((ticket, text));
                }
            }
            // (where it would go is kept for when it is done; what it would do is said)
            Done::Planned { ticket, doing, plan } => {
                if let Some(at) = self.reads.iter().position(|(asked, _)| *asked == ticket) {
                    self.reads.swap_remove(at);
                    self.read.push((ticket, plan.map(|(goes, said)| {
                        self.plans.push((ticket, doing, goes));
                        said
                    }).map_err(|problem| problem.text())));
                }
            }
            Done::Went { visit, went } if visit == self.visit => self.change.went = went,
            Done::Went { .. } => {}
            // The changes as the agent is told them: asked for a message with the next
            // frame (`pump`).
            Done::Described { visit, serial, read } if visit == self.visit && serial == self.suggest.serial => {
                if std::mem::take(&mut self.suggest.describing) {
                    self.suggest.described = read.ok();
                }
                self.rev += 1;
            }
            Done::Described { .. } => {}
            Done::Changed { visit, doing, made, who, stood } if visit == self.visit => {
                let quiet = self.change.quiet.take() == Some(self.change.op);
                let cloning = self.change.cloning.take();
                self.change.doing = None;
                self.progress = None;
                self.rev += 1;
                let waits = self.change.waits.is_some();
                // (whatever came of a merge, or of giving one up: files may be other ones now)
                self.change.reread = matches!(doing, Doing::Merge | Doing::Abort | Doing::Pull) && !matches!(made, Ok(Outcome::UpToDate | Outcome::Cancelled));
                let outcome = match made {
                    // the commit (or merge) waits for who makes it, with its message kept
                    Err(Problem::NoIdentity) if waits => {
                        // (made once who makes it is known: as it was decided on — of the
                        // repository as it stood when it was begun, where nothing more
                        // was said of that)
                        let (stood, held) = stood.unzip();
                        // (and a merge of the commit it was to merge at its first try: a
                        // fetch in the background meanwhile brings no other into it)
                        if let Some(Waits::Merge(pulled @ None, _)) = &mut self.change.waits {
                            *pulled = held.flatten();
                        }
                        if let Some(Waits::Commit(_, expect) | Waits::Merge(_, expect)) = &mut self.change.waits
                            && expect.as_ref().is_none_or(|expect| expect.standing.is_none())
                        {
                            *expect = Some(notes_core::git::Expecting { standing: stood, agent: expect.as_ref().is_some_and(|expect| expect.agent) });
                        }
                        Outcome::NeedsIdentity { name: who.0, email: who.1 }
                    }
                    // what was given is no name and address: told, and asked for again, for
                    // the commit that still waits
                    Err(problem) if doing == Doing::Identity && waits => {
                        self.change.tell.push(notes_core::git::problem_effect(doing, &problem));
                        Outcome::NeedsIdentity { name: who.0, email: who.1 }
                    }
                    // The remote asks who is there: the frontend asks the user (its sign-in
                    // dialog, for this outcome), and what was asked is asked again once
                    // they said (`Host::sign_in`). A kept sign-in the remote refused is
                    // marked as that, and kept.
                    Err(Problem::NeedsAuth { host, rejected }) => {
                        self.change.waits = None;
                        self.change.unsigned = Some(Unsigned { doing, host: host.clone(), went: self.change.went.take(), approved: self.change.approved.take(), quiet, cloning });
                        Outcome::Failed(doing, Problem::NeedsAuth { host, rejected })
                    }
                    Err(problem) => {
                        self.change.waits = None;
                        if !quiet {
                            self.change.tell.push(notes_core::git::problem_effect(doing, &problem));
                        }
                        Outcome::Failed(doing, problem)
                    }
                    // (the commit that waited for it is made with the next frame: `pump`)
                    Ok(Outcome::Identified) if waits => return self.change.resume = true,
                    // (the folder is opened as a vault with this frame, and the clone
                    // told as done once it is: `pump`)
                    Ok(Outcome::Cloned { dir }) => return self.change.opens = Some(dir),
                    Ok(done) => {
                        self.change.waits = None;
                        // (a push the remote did not take: said where the user sees it and
                        // can ask the agent about it, as what could not be done is)
                        if let (Outcome::PushRejected, false, Some(told)) = (&done, quiet, done.told()) {
                            self.change.tell.push(Effect::GitProblem { title: tr(notes_core::git::failure_title(Doing::Push)).to_string(), detail: told });
                        }
                        // (a merge or a pull of the user's that stopped at conflicts: they
                        // are offered the agent's help. One a tool of the agent began is
                        // told to the model, which is at it already.)
                        if matches!(done, Outcome::Conflicts { .. }) && !quiet {
                            self.change.tell.push(Effect::GitConflicts);
                        }
                        done
                    }
                };
                let failed = matches!(outcome, Outcome::Failed(..) | Outcome::NeedsIdentity { .. });
                self.end(outcome);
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

    /// Merge the upstream of the branch checked out; `pulled`: as the second half of a
    /// pull, held to what that fetched (`repo::merge`). Kept with what waits, so that the
    /// merge that is begun again once who makes its commit is known is the same one.
    fn merge_of(&mut self, core: &Core, pulled: Option<repo::Pulled>) {
        let (Some(folder), true, None) = (self.folder.clone(), self.state.repo().is_some(), self.change.doing) else { return };
        self.start(if pulled.as_ref().is_some_and(|pulled| !pulled.plain) { Doing::Pull } else { Doing::Merge });
        let again = std::mem::take(&mut self.resumed);
        let expect = self.expect.take();
        self.change.waits = Some(Waits::Merge(pulled.clone(), expect.clone()));
        self.rev += 1;
        let (visit, now) = (self.visit, notes_core::clock::unix_now());
        if let Some(worker) = self.worker(core.wake) {
            worker.ask(Job::Merge { folder, visit, now, pull: pulled, expect: expect.filter(|_| again) });
        }
    }

    /// What is on its way for a suggestion is let go (another vault, or git begins
    /// something: the message would be for changes that are over): the changes being said
    /// are not taken, those said are not sent, the question at the agent is ended, and an
    /// answer no frontend took yet is told to nobody.
    fn drop_suggestion(&mut self) {
        (self.suggest.asked, self.suggest.describing, self.suggest.described) = (false, false, None);
        self.unasked.extend(self.suggest.ticket.take());
        if self.suggest.told.text.take().is_some() {
            self.rev += 1;
        }
        // (what the worker says of the changes now is not taken)
        self.suggest.serial += 1;
        self.told_asking();
    }

    /// Whether a suggestion is on its way, as the frontend is told.
    fn told_asking(&mut self) {
        let asking = self.suggest.asked || self.suggest.describing || self.suggest.described.is_some() || self.suggest.ticket.is_some();
        if std::mem::replace(&mut self.suggest.told.asking, asking) != asking {
            self.rev += 1;
        }
    }

    /// Begin the suggestion the user asked for: the changes are said on the worker's
    /// thread, from what the status listed (which is not read again for it). Not while
    /// the repository is about to be read again or git is at something. Nor while a merge
    /// is going on (it has git's message), or with nothing changed: then it is over.
    fn begin(&mut self, core: &Core) {
        let settled = self.due.is_none() && self.change.doing.is_none();
        if self.suggest.asked && settled {
            self.suggest.asked = false;
            if let (Some(folder), Some(repo)) = (self.folder.clone(), self.state.repo().filter(|repo| !repo.merging && !repo.changes.is_empty())) {
                let (prefix, files) = (repo.prefix.clone(), repo.changes.files().to_vec());
                self.suggest.serial += 1;
                self.suggest.describing = true;
                let (visit, serial) = (self.visit, self.suggest.serial);
                if let Some(worker) = self.worker(core.wake) {
                    worker.ask(Job::Describe { folder, visit, serial, prefix, files });
                }
            }
        }
        self.told_asking();
    }

    /// Fetch, push or pull (`doing`), on a thread of its own (`Worker::remote`).
    fn remote(&mut self, core: &Core, doing: Doing, expect: Option<net::Expect>) {
        let (Some(folder), true, None) = (self.folder.clone(), self.state.repo().is_some(), self.change.doing) else { return };
        let (visit, cancel) = (self.visit, self.cancel.clone());
        cancel.store(false, Ordering::Relaxed);
        // (which password store it is, and what the settings hold in place of one: asked
        // on the thread that speaks to the remote, never here)
        let in_settings = core.stored.git_secrets.iter().map(|(account, kept)| (account.clone(), kept.expose().to_string())).collect();
        // (what was allowed of it, where it was asked of the user: kept for when it is
        // asked again after a sign-in)
        let approved = expect.as_ref().filter(|expect| expect.approved).map(|expect| (expect.tip, expect.stands.clone()));
        // (the vault's own sign-in, where it has one: before the one of the host)
        self.own = own_signin(core);
        let own = self.own.as_ref().map(|(vault, host)| (host.clone(), repo::account_for(host, Some(vault))));
        let signs = net::Signs::new(notes_core::secrets::store(), in_settings, expect).of_vault(own);
        let started = match self.worker(core.wake) {
            Some(worker) => worker.remote(doing, folder, visit, cancel, signs),
            None => return,
        };
        if let Err(e) = started {
            self.change.tell.push(notes_core::git::problem_effect(doing, &Problem::Other(e.to_string())));
            return;
        }
        self.start(doing);
        self.change.approved = approved;
        // (the merge of a pull may wait for who makes its commit, as every merge)
        self.change.waits = None;
        // (what waited for a sign-in is this, or is asked for no more)
        self.change.unsigned = None;
        self.progress = Some(Progress::default());
        self.rev += 1;
    }

    /// What signs in at `host` is `kept` from now on (an empty one: nothing), as `doing`:
    /// put into the password store on a thread of its own (`Worker::keep`). `vault`: for
    /// the vault kept under that path alone — which need not be the open one, nor is any
    /// vault open for it. Without a vault it is kept only for what waits for it (a clone,
    /// which needs none).
    fn keep(&mut self, core: &Core, doing: Doing, host: String, vault: Option<PathBuf>, kept: notes_core::secrets::Secret) {
        if self.change.doing.is_some() || (self.folder.is_none() && vault.is_none() && self.change.unsigned.is_none()) {
            return;
        }
        let visit = self.visit;
        self.keeping_elsewhere = vault.as_ref().is_some_and(|vault| core.vault.root.is_none() || *vault != core.vault.key());
        let started = match self.worker(core.wake) {
            Some(worker) => worker.keep(doing, host, vault, kept, visit, notes_core::secrets::store()),
            None => return,
        };
        if let Err(e) = started {
            self.change.tell.push(notes_core::git::problem_effect(doing, &Problem::Other(e.to_string())));
            return;
        }
        self.start(doing);
        self.rev += 1;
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
        self.unwatched = !core.watch;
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
        if std::mem::take(&mut self.read_again) && self.folder.is_some() {
            self.due.get_or_insert(now + SETTLE);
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
                    // (what was being done ends here, as not done: whoever waits for how it
                    // ended — a tool of the agent — is told that, and nobody takes what
                    // the next thing comes to for it)
                    if let Some(doing) = self.change.doing.take() {
                        let problem = Problem::Other(tr("Git stopped working unexpectedly.").to_string());
                        if self.change.quiet.take() != Some(self.change.op) {
                            self.change.tell.push(notes_core::git::problem_effect(doing, &problem));
                        }
                        self.end(Outcome::Failed(doing, problem));
                    }
                    self.change.waits = None;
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
                    // (nor what the agent asked: it is told so when it looks — `take_read`)
                    self.unread();
                    self.know(State::Failed(Problem::Other(tr("Git stopped working unexpectedly.").to_string())));
                }
            }
        }
        // A clone is there: its folder is a known vault from now on, and the open one —
        // where the vault that is open can be left (what is typed there is saved first,
        // as whenever another vault is opened; where it cannot be, it stays open).
        if let Some(dir) = self.change.opens.take() {
            let op = self.change.op;
            let (opened, fx) = core.switch_vault(dir.clone(), docs);
            out.extend(fx);
            if opened {
                // (it is the vault git looks at from here on: turned to now, not with the
                // next frame — which would let go of what the clone came to with all
                // that was the last vault's)
                self.turn_to(core.vault.folder().map(Path::to_path_buf));
                (self.stirred, self.change.op) = (core.vault.stirred(), op);
                self.ask(core.wake);
            } else {
                let kept_as = core.vault_at(&dir);
                notes_core::vaults::remember(&mut core.vaults, &kept_as);
            }
            self.end(Outcome::Cloned { dir });
            self.rev += 1;
        }
        // The commit that waited for who makes it: made now, where all that is typed is
        // saved still (something may have been typed, or a conflict come up, meanwhile).
        if std::mem::take(&mut self.change.resume)
            && let Some(waits) = self.change.waits.take()
        {
            let mut said = vec![];
            match (core.git_save_first(docs, &mut said), waits) {
                // (as it was decided on: where the repository stands otherwise by now —
                // the merge it concluded was given up, another branch is checked out —
                // git's worker does nothing)
                (true, Waits::Commit(message, expect)) => {
                    self.expect = expect;
                    self.commit(core, message);
                }
                (true, Waits::Merge(pulled, expect)) => {
                    (self.expect, self.resumed) = (expect, true);
                    self.merge_of(core, pulled);
                    self.resumed = false;
                }
                (false, waits) => {
                    let doing = match waits {
                        Waits::Commit(..) => Doing::Commit,
                        Waits::Merge(Some(pulled), _) if !pulled.plain => Doing::Pull,
                        Waits::Merge(..) => Doing::Merge,
                    };
                    self.end(Outcome::Failed(doing, Problem::Other(String::new())));
                }
            }
            out.append(&mut said);
        }
        // The merge of a pull, after what was fetched: the fetch took its time, and what
        // was typed into a note meanwhile is saved first, as before every merge (the file
        // would be as the last commit has it, and the merge would write another text under
        // what is typed). Saved, it is a change: the merge refuses, and says to commit.
        // Where it cannot be saved, nothing is merged; what was fetched stays fetched.
        if let Some(pulled) = self.change.pulled.take() {
            let mut said = vec![];
            match (core.git_save_first(docs, &mut said), self.folder.clone()) {
                (true, Some(_)) => {
                    (self.change.doing, self.change.same) = (None, true);
                    self.merge_of(core, Some(pulled));
                    self.change.same = false;
                }
                _ => {
                    (self.change.doing, self.change.waits) = (None, None);
                    self.end(Outcome::Failed(Doing::Pull, Problem::Other(String::new())));
                    self.rev += 1;
                    // (how far the branch is from what was fetched)
                    self.ask(core.wake);
                }
            }
            out.append(&mut said);
        }
        // A commit message the agent suggests. It is asked on a thread of its own, beside
        // its session and whatever turn runs there; what it is told was said on the
        // worker's thread, and is what the status lists, up to a bound (`suggest`).
        // (git begins something: a message for the changes before it is wanted no more)
        if self.change.doing.is_some() {
            self.drop_suggestion();
        }
        let mut agent = core.agent.take();
        if let Some(agent) = &mut agent {
            for ticket in self.unasked.drain(..) {
                agent.drop_once(ticket);
            }
        }
        // The changes are said, and wait to be sent.
        if let Some(prompt) = self.suggest.described.take() {
            match agent.as_mut().map(|agent| agent.ask_once(core, suggest::SYSTEM.to_string(), prompt.clone())) {
                Some(Ok(ticket)) => (self.suggest.ticket, self.suggest.told.no_agent) = (Some(ticket), false),
                // (the agent is getting ready: asked with a later frame — the frame its
                // key is read in wakes the app)
                Some(Err(notes_core::agent::Unasked::NotYet)) => self.suggest.described = Some(prompt),
                // (nobody to ask: said)
                Some(Err(notes_core::agent::Unasked::Nobody)) | None => self.suggest.told.no_agent = true,
            }
        }
        // The agent answered: told. (No answer, or none to keep: nothing is said of it.)
        #[cfg(test)]
        let waits = self.answers_wait;
        #[cfg(not(test))]
        let waits = false;
        if let Some(answer) = self.suggest.ticket.filter(|_| !waits).and_then(|ticket| agent.as_mut()?.take_once(ticket)) {
            self.suggest.ticket = None;
            if let Some(text) = answer.ok().and_then(|answer| suggest::tidy(&answer)) {
                self.suggested += 1;
                self.suggest.told.text = Some((self.suggested, text));
            }
        }
        core.agent = agent;
        self.begin(core);
        // What the settings are told of sign-ins: the hosts one is kept for (never what
        // signs in — but where the system has no password store, that stands in the
        // settings in its place, in a file its owner alone can read).
        for noted in self.noted.drain(..) {
            match noted {
                Noted::Kept(host, vault, in_settings) => {
                    let account = repo::account_for(&host, vault.as_deref());
                    match in_settings {
                        Some(kept) => drop(core.stored.git_secrets.insert(account, kept)),
                        None => drop(core.stored.git_secrets.remove(&account)),
                    }
                    match vault {
                        Some(vault) => core.stored.vault_prefs.entry(vault).or_default().set_signin(Some(host)),
                        None => drop(core.stored.git_signins.insert(host, false)),
                    }
                }
                Noted::Forgotten(host, vault) => {
                    core.stored.git_secrets.remove(&repo::account_for(&host, vault.as_deref()));
                    match vault {
                        Some(vault) => {
                            if let Some(prefs) = core.stored.vault_prefs.get_mut(&vault) {
                                prefs.set_signin(None);
                            }
                        }
                        None => drop(core.stored.git_signins.remove(&host)),
                    }
                }
                Noted::Uncopied(host, vault) => drop(core.stored.git_secrets.remove(&repo::account_for(&host, vault.as_deref()))),
                Noted::Refused(host, Some(vault)) => {
                    if let Some(prefs) = core.stored.vault_prefs.get_mut(&vault).filter(|prefs| prefs.signin.as_ref() == Some(&host)) {
                        prefs.signin_refused = true;
                    }
                }
                Noted::Refused(host, None) => {
                    core.stored.git_signins.entry(host).and_modify(|refused| *refused = true);
                }
            }
        }
        // What ended for the want of a sign-in, now that one is kept: asked again, as it
        // would be asked afresh (before a pull, all that is typed is saved).
        if let Some(Again { doing, expect, quiet, cloning }) = self.change.again.take() {
            let mut said = vec![];
            if let Some((url, dir)) = cloning {
                self.clone_into(core, url, dir);
            } else if doing != Doing::Pull || core.git_save_first(docs, &mut said) {
                // (to where it went then, or nowhere: looked at on its thread, with the
                // repository as it is set up by then)
                let before = self.ops;
                self.remote(core, doing, expect);
                // (whose it was, it is still: a tool of the agent's is told how it ends)
                if quiet && self.ops != before {
                    self.change.quiet = Some(self.change.op);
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

    fn sync(&self) -> &notes_core::git::Sync {
        &self.sync
    }

    // (nothing is checked yet: that comes with the reading of what is incoming)
    fn check(&mut self, _core: &Core, _announce: bool) {}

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
        // (what it was decided on, where somebody said: kept for when it is made later,
        // once who makes it is known)
        let expect = self.expect.take();
        self.start(Doing::Commit);
        self.change.waits = Some(Waits::Commit(message.clone(), expect.clone()));
        self.rev += 1;
        let (visit, now) = (self.visit, notes_core::clock::unix_now());
        if let Some(worker) = self.worker(core.wake) {
            worker.ask(Job::Commit { folder, visit, message, now, expect });
        }
    }

    fn identify(&mut self, core: &Core, name: String, email: String) {
        let (Some(folder), true, None) = (self.folder.clone(), self.state.repo().is_some(), self.change.doing) else { return };
        self.start(Doing::Identity);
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
        self.start(Doing::Init);
        self.rev += 1;
        let visit = self.visit;
        if let Some(worker) = self.worker(core.wake) {
            worker.ask(Job::Init { folder, visit });
        }
    }

    fn set_remote(&mut self, core: &Core, url: String) {
        let (Some(folder), true, None) = (self.folder.clone(), self.state.repo().is_some(), self.change.doing) else { return };
        self.start(Doing::Remote);
        self.rev += 1;
        let visit = self.visit;
        if let Some(worker) = self.worker(core.wake) {
            worker.ask(Job::Remote { folder, visit, url });
        }
    }

    fn merge(&mut self, core: &Core) {
        self.merge_of(core, None);
    }

    fn resolve(&mut self, core: &Core, rel: PathBuf, anyway: bool) {
        let (Some(folder), true, None) = (self.folder.clone(), self.state.repo().is_some(), self.change.doing) else { return };
        let expect = self.expect.take();
        self.start(Doing::Resolve);
        self.rev += 1;
        let visit = self.visit;
        if let Some(worker) = self.worker(core.wake) {
            worker.ask(Job::Resolve { folder, visit, rel, anyway, expect });
        }
    }

    fn abort_merge(&mut self, core: &Core) {
        let (Some(folder), true, None) = (self.folder.clone(), self.state.repo().is_some(), self.change.doing) else { return };
        let expect = self.expect.take();
        self.start(Doing::Abort);
        self.rev += 1;
        let visit = self.visit;
        if let Some(worker) = self.worker(core.wake) {
            worker.ask(Job::Abort { folder, visit, expect });
        }
    }

    fn doing(&self) -> Option<Doing> {
        self.change.doing
    }

    fn fetch(&mut self, core: &Core) {
        self.remote(core, Doing::Fetch, None);
    }

    fn push(&mut self, core: &Core) {
        self.remote(core, Doing::Push, None);
    }

    fn pull(&mut self, core: &Core) {
        self.remote(core, Doing::Pull, None);
    }

    fn clone_into(&mut self, core: &Core, url: String, dir: PathBuf) {
        if self.change.doing.is_some() {
            return;
        }
        let (visit, cancel) = (self.visit, self.cancel.clone());
        cancel.store(false, Ordering::Relaxed);
        let in_settings = core.stored.git_secrets.iter().map(|(account, kept)| (account.clone(), kept.expose().to_string())).collect();
        // (signed in at with what is kept for the host: no vault's own sign-in is a clone's)
        self.own = None;
        let signs = net::Signs::new(notes_core::secrets::store(), in_settings, None);
        let started = match self.worker(core.wake) {
            Some(worker) => worker.clone_into(url.clone(), dir.clone(), visit, cancel, signs),
            None => return,
        };
        match started {
            Ok(over) => self.cloned = Some(over),
            Err(e) => return self.change.tell.push(notes_core::git::problem_effect(Doing::Clone, &Problem::Other(e.to_string()))),
        }
        self.start(Doing::Clone);
        self.change.cloning = Some((url, dir));
        (self.change.waits, self.change.unsigned) = (None, None);
        self.progress = Some(Progress::default());
        self.rev += 1;
    }

    fn cancel(&mut self, _core: &Core) {
        // (only while something is fetched or sent: the merge of a pull is not given up
        // half done, and is over in a moment)
        if let Some(at) = &mut self.progress {
            self.cancel.store(true, Ordering::Relaxed);
            at.cancelling = true;
            self.rev += 1;
        } else if self.change.doing.is_none() && self.change.unsigned.as_ref().is_some_and(|waits| waits.cloning.is_some()) {
            // (a clone that waits for a sign-in is given up as well: whoever signs in at
            // that host later clones nothing they asked for no more)
            self.change.unsigned = None;
        }
    }

    fn sign_in(&mut self, core: &Core, host: String, vault: Option<PathBuf>, user: String, secret: notes_core::secrets::Secret) {
        self.keep(core, Doing::SignIn, host, vault, notes_core::secrets::Secret::new(net::kept_as(&user, secret.expose())));
    }

    fn sign_out(&mut self, core: &Core, host: String, vault: Option<PathBuf>) {
        self.keep(core, Doing::SignOut, host, vault, notes_core::secrets::Secret::default());
    }

    fn remote_host_at(&self, folder: &Path) -> Option<String> {
        repo::site_at(folder)
    }

    fn suggest(&mut self, core: &Core) {
        // (asked now: in place of whatever is on its way)
        self.drop_suggestion();
        self.suggest.asked = true;
        self.begin(core);
    }

    fn read(&mut self, core: &Core, query: notes_core::git::Query) -> Option<u64> {
        // (whether a file may be edited is asked also of a repository that could not be
        // read: the worker says so, and nothing is written into it unasked)
        let unread = matches!((&self.state, &query), (State::Failed(_), notes_core::git::Query::Settleable { .. }));
        let folder = self.folder.clone().filter(|_| self.state.repo().is_some() || unread)?;
        // (what a tool of the agent may give, as the settings say: known on this thread)
        let most = notes_core::content::within(notes_core::content::limits().agent_kb, 10);
        self.tickets += 1;
        let (ticket, cancel) = (self.tickets, work::Cancel::default());
        self.worker(core.wake)?.ask(Job::Query { folder, ticket, query, most, cancel: cancel.clone() });
        self.reads.push((ticket, cancel));
        Some(ticket)
    }

    fn plan(&mut self, core: &Core, doing: Doing) -> Option<u64> {
        let folder = self.folder.clone().filter(|_| self.state.repo().is_some())?;
        self.tickets += 1;
        let ticket = self.tickets;
        self.worker(core.wake)?.ask(Job::Plan { folder, ticket, doing });
        self.reads.push((ticket, work::Cancel::default()));
        Some(ticket)
    }

    fn remote_planned(&mut self, core: &Core, plan: u64) {
        // (no such plan: nothing is done, and nothing begun — whoever asked sees that)
        let Some(at) = self.plans.iter().position(|(ticket, ..)| *ticket == plan) else { return };
        let (_, doing, goes) = self.plans.swap_remove(at);
        self.remote(core, doing, Some(goes));
    }

    fn expecting(&mut self, expect: Option<notes_core::git::Expecting>) {
        self.expect = expect;
    }

    fn op(&self) -> u64 {
        self.ops
    }

    fn outcome_op(&self) -> Option<u64> {
        self.change.ended
    }

    fn take_read(&mut self, ticket: u64) -> Option<Result<String, String>> {
        if let Some(at) = self.read.iter().position(|(of, _)| *of == ticket) {
            return Some(self.read.swap_remove(at).1);
        }
        // (asked of a vault that was left since, or of a worker that is gone)
        (!self.reads.iter().any(|(asked, _)| *asked == ticket)).then(|| Err("Nothing was read: the vault was closed meanwhile, or git stopped working. Ask again.".to_string()))
    }

    fn drop_read(&mut self, ticket: u64) {
        // (what the worker is at for it is given up at its next pause)
        self.reads.retain(|(asked, cancel)| {
            if *asked == ticket {
                cancel.set();
            }
            *asked != ticket
        });
        self.read.retain(|(of, _)| *of != ticket);
        self.plans.retain(|(of, ..)| *of != ticket);
    }

    fn quietly(&mut self, op: u64) {
        self.change.quiet = Some(op).filter(|op| *op == self.change.op && self.change.doing.is_some());
    }

    fn suggestion(&self) -> Option<&notes_core::git::Suggestion> {
        Some(&self.suggest.told)
    }

    fn progress(&self) -> Option<&Progress> {
        self.progress.as_ref()
    }

    fn waits(&self) -> Option<Doing> {
        self.change.waits.as_ref().map(|waits| if matches!(waits, Waits::Merge(..)) { Doing::Merge } else { Doing::Commit })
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

/// How long a remote may take is libgit2's from now on (`net::limits`: it has that once
/// for the whole program), and SSH remotes are spoken to (`ssh::register`; not on iOS,
/// where the app can start no `ssh`). Err: what could
/// not be set — the app works all the same, and waits for a remote that does not answer as
/// long as git does, or speaks to no SSH remote.
///
/// # Safety
///
/// libgit2 takes these settings only while nothing else uses it: this is called once, first
/// thing in the `main` of a program, before the program has a second thread.
pub unsafe fn init() -> Result<(), String> {
    // SAFETY: the caller's (see above).
    let limits = unsafe { net::limits() };
    // (where there is no `ssh` to run, nothing is registered: an SSH address is refused
    // before libgit2 is asked, `net::spoken`)
    #[cfg(target_os = "ios")]
    return limits;
    #[cfg(not(target_os = "ios"))]
    {
        // SAFETY: the caller's (see above).
        let ssh = unsafe { ssh::register() };
        limits.and(ssh)
    }
}

impl Drop for Git {
    /// What is fetched or sent when the app lets its git go is given up: its thread ends
    /// at git's next question, and is not waited for here. But for a clone, for a moment:
    /// it takes away what it made of the new folder, which the end of the program would
    /// leave half made. (Never for long: quitting does not hang on a remote that is silent.)
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
        // (one that is over let go already, and nothing is waited for)
        if let Some(over) = self.cloned.take() {
            let _ = over.recv_timeout(std::time::Duration::from_secs(2));
        }
    }
}
