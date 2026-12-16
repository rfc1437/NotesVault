//! The thread all git work is done on, one for the app: it takes jobs (`Job`), does them one
//! after the other, and tells what came of each (`Done`, with `wake`). The thread the core
//! lives on takes that in between two frames (`crate::Git::pump`). That is the pattern the
//! agent's turns use (`notes_agent::turn`).
use crate::repo::{Page, Read, Step};
use notes_core::git::{Doing, Outcome, Problem};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};

/// What says that something the worker is asked is wanted no more: set by whoever asked,
/// looked at by the worker where it can stop.
#[derive(Clone, Debug, Default)]
pub(crate) struct Cancel(pub(crate) std::sync::Arc<std::sync::atomic::AtomicBool>);

impl Cancel {
    pub(crate) fn set(&self) {
        self.0.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

/// (Two jobs are the same job whatever stops them.)
impl PartialEq for Cancel {
    fn eq(&self, _: &Cancel) -> bool {
        true
    }
}
impl Eq for Cancel {}

/// What the worker is asked to do.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Job {
    /// read what the repository of the vault in `folder` is and how it stands, for the
    /// visit `visit` of it (`crate::Git::visit`); `serial`: the how-manieth reading asked for
    Status {
        folder: PathBuf,
        visit: u64,
        serial: u64,
    },
    /// read the history of the file at `rel` of the vault in `folder`, its first page, as
    /// the history number `serial` (`crate::Git::serial`); a history that is being read is
    /// given up for it
    Log {
        folder: PathBuf,
        rel: PathBuf,
        serial: u64,
    },
    /// read the next page of the history number `serial`, which waits at the end of a page
    LogMore { serial: u64 },
    /// no history is wanted any more: the one that is being read is given up
    LogEnd,
    /// read what changed in the file at `rel` of the vault in `folder` (`crate::repo::diff`),
    /// as the request number `serial` (`crate::Git::asked`)
    Diff {
        folder: PathBuf,
        serial: u64,
        rel: PathBuf,
        rev: Option<String>,
    },
    /// say what changed in the vault in `folder` as the agent is told it, for a commit
    /// message it suggests (`crate::suggest::describe`); the request number `serial`
    /// — `files`: its changes as the status just listed them, `prefix`: where the vault is
    /// in its repository
    Describe {
        folder: PathBuf,
        visit: u64,
        serial: u64,
        prefix: PathBuf,
        files: Vec<notes_core::git::FileChange>,
    },
    /// read `query` of the repository of the vault in `folder` for a tool of the agent
    /// (`crate::query::answer`), under the ticket `ticket`; no more than about `most` bytes
    /// — `cancel`: it is wanted no more (looked at where a long search pauses)
    Query {
        folder: PathBuf,
        ticket: u64,
        query: notes_core::git::Query,
        most: usize,
        cancel: Cancel,
    },
    /// tell apart where `doing` (a fetch, a pull, a push) would go from the vault in
    /// `folder` (`crate::net::plan`), under the ticket `ticket`: nothing is asked of the remote
    Plan {
        folder: PathBuf,
        ticket: u64,
        doing: Doing,
    },
    /// commit all of the vault in `folder` with `message`, as made at the second `now`
    /// (`crate::repo::commit`)
    /// — `expect`: only where the repository stands so still (`crate::repo::stands`)
    Commit {
        folder: PathBuf,
        visit: u64,
        message: String,
        now: i64,
        expect: Option<notes_core::git::Expecting>,
    },
    /// merge the upstream of the branch checked out into it, as done at the second `now`
    /// (`crate::repo::merge`)
    /// (`pull`: as the second half of a pull, of which it is told as the end, held to what
    /// the pull looked at before it fetched)
    /// — `expect`: only where the repository stands so still (a merge that waited for who
    /// makes its commit)
    Merge {
        folder: PathBuf,
        visit: u64,
        now: i64,
        pull: Option<crate::repo::Pulled>,
        expect: Option<notes_core::git::Expecting>,
    },
    /// the file at `rel`, which is in conflict, is settled as it is on disk
    /// (`crate::repo::resolve`)
    Resolve {
        folder: PathBuf,
        visit: u64,
        rel: PathBuf,
        anyway: bool,
        expect: Option<notes_core::git::Expecting>,
    },
    /// the merge that is going on is given up (`crate::repo::abort`)
    Abort {
        folder: PathBuf,
        visit: u64,
        expect: Option<notes_core::git::Expecting>,
    },
    /// git is told who makes the commits of the repository (`crate::repo::identify`)
    Identify {
        folder: PathBuf,
        visit: u64,
        name: String,
        email: String,
    },
    /// the vault's folder is made a repository (`crate::repo::init`)
    Init { folder: PathBuf, visit: u64 },
    /// the remote `origin` is at `url` (`crate::repo::set_remote`)
    Remote {
        folder: PathBuf,
        visit: u64,
        url: String,
    },
    /// a job that goes wrong as none should: the worker's thread ends with it
    #[cfg(test)]
    Panic,
}

impl Job {
    /// Whether `older`, which waits, need not be done once this is asked: what it would read
    /// is read by this one, later, or is wanted no more.
    fn replaces(&self, older: &Job) -> bool {
        matches!(
            (self, older),
            (Job::Status { .. }, Job::Status { .. })
                | (Job::Describe { .. }, Job::Describe { .. })
                | (Job::LogMore { .. }, Job::LogMore { .. })
                | (
                    Job::Log { .. } | Job::LogEnd,
                    Job::Log { .. } | Job::LogMore { .. } | Job::LogEnd
                )
        ) || matches!((self, older), (Job::Diff { rel, rev, .. }, Job::Diff { rel: of, rev: at, .. }) if rel == of && rev == at)
    }

    /// Do it, where it is done in one go; none for what is about a history: that is done by
    /// the walk through one (`Inbox::walk`).
    fn run(self) -> Option<Done> {
        match self {
            Job::Status {
                folder,
                visit,
                serial,
            } => Some(Done::Status {
                visit,
                serial,
                read: crate::repo::state(&folder),
            }),
            Job::Log { .. } | Job::LogMore { .. } | Job::LogEnd => None,
            Job::Diff {
                folder,
                serial,
                rel,
                rev,
            } => Some(Done::Diff {
                serial,
                read: crate::repo::diff(&folder, &rel, rev.as_deref()),
            }),
            Job::Describe {
                folder,
                visit,
                serial,
                prefix,
                files,
            } => Some(Done::Described {
                visit,
                serial,
                read: crate::suggest::describe(&folder, &prefix, &files),
            }),
            Job::Query {
                folder,
                ticket,
                query,
                most,
                cancel,
            } => Some(Done::Queried {
                ticket,
                text: crate::query::answer(&folder, &query, most, &cancel.0),
            }),
            Job::Plan {
                folder,
                ticket,
                doing,
            } => Some(Done::Planned {
                ticket,
                doing,
                plan: crate::net::plan(&folder, doing),
            }),
            Job::Commit {
                folder,
                visit,
                message,
                now,
                expect,
            } => {
                // (where the repository stands as this is begun: what it is held to where
                // it is made later, once who makes it is known)
                let stood = crate::repo::standing(&folder).ok();
                let made = crate::repo::expected(&folder, expect.as_ref(), None)
                    .and_then(|()| crate::repo::commit(&folder, &message, now))
                    .map(|crate::repo::Made { id, short, note }| Outcome::Committed {
                        id,
                        short,
                        note,
                    });
                // (who git knows of, where it does not know enough: asked for with that filled in)
                let who = if made == Err(Problem::NoIdentity) {
                    crate::repo::who(&folder)
                } else {
                    Default::default()
                };
                Some(Done::Changed {
                    visit,
                    doing: Doing::Commit,
                    stood: stood
                        .filter(|_| made == Err(Problem::NoIdentity))
                        .map(|stood| (stood, None)),
                    made,
                    who,
                })
            }
            Job::Merge {
                folder,
                visit,
                now,
                pull,
                expect,
            } => {
                let stood = crate::repo::standing(&folder).ok();
                // (a merge that is no pull's is held to what the repository knows of the
                // upstream now, as a pull is to what it fetched)
                let pull = pull.or_else(|| crate::repo::merging(&folder));
                let made = crate::repo::expected(&folder, expect.as_ref(), None)
                    .and_then(|()| crate::repo::merge(&folder, now, pull.as_ref()));
                let who = if made == Err(Problem::NoIdentity) {
                    crate::repo::who(&folder)
                } else {
                    Default::default()
                };
                let doing = if pull.as_ref().is_some_and(|pull| !pull.plain) {
                    Doing::Pull
                } else {
                    Doing::Merge
                };
                Some(Done::Changed {
                    visit,
                    doing,
                    stood: stood
                        .filter(|_| made == Err(Problem::NoIdentity))
                        .map(|stood| (stood, pull)),
                    made,
                    who,
                })
            }
            Job::Resolve {
                folder,
                visit,
                rel,
                anyway,
                expect,
            } => Some(Done::Changed {
                visit,
                doing: Doing::Resolve,
                made: crate::repo::expected(&folder, expect.as_ref(), Some(&rel))
                    .and_then(|()| crate::repo::resolve(&folder, &rel, anyway)),
                who: Default::default(),
                stood: None,
            }),
            Job::Abort {
                folder,
                visit,
                expect,
            } => Some(Done::Changed {
                visit,
                doing: Doing::Abort,
                made: crate::repo::expected(&folder, expect.as_ref(), None)
                    .and_then(|()| crate::repo::abort(&folder)),
                who: Default::default(),
                stood: None,
            }),
            // (`who`: what was given, which is asked for again where it was not taken)
            Job::Identify {
                folder,
                visit,
                name,
                email,
            } => Some(Done::Changed {
                visit,
                doing: Doing::Identity,
                made: crate::repo::identify(&folder, &name, &email).map(|()| Outcome::Identified),
                who: (name, email),
                stood: None,
            }),
            Job::Init { folder, visit } => Some(Done::Changed {
                visit,
                doing: Doing::Init,
                made: crate::repo::init(&folder).map(|()| Outcome::Initialised),
                who: Default::default(),
                stood: None,
            }),
            Job::Remote { folder, visit, url } => Some(Done::Changed {
                visit,
                doing: Doing::Remote,
                made: crate::repo::set_remote(&folder, &url).map(|()| Outcome::RemoteSet),
                who: Default::default(),
                stood: None,
            }),
            #[cfg(test)]
            Job::Panic => panic!("a job of a test's that ends the worker"),
        }
    }
}

/// What came of a job.
pub(crate) enum Done {
    /// how the repository of the vault stands that was open at the visit `visit`, read for
    /// the reading `serial` (`Job::Status`)
    Status { visit: u64, serial: u64, read: Read },
    /// a page of the history number `serial`; `first`: its first, the others follow it
    Log {
        serial: u64,
        first: bool,
        page: Page,
    },
    /// what came of something that changes the repository, done at the visit `visit` of the
    /// vault; `who`: the name and address git knows, where a commit lacks them
    /// — `stood`: where the repository stood when a commit or a merge was begun that now
    /// waits for who makes it: what it is held to when it is made (`crate::Waits`), and
    /// for a merge what it merges (`repo::Pulled`)
    Changed {
        visit: u64,
        doing: Doing,
        made: Result<Outcome, Problem>,
        who: (String, String),
        stood: Option<(notes_core::git::Standing, Option<crate::repo::Pulled>)>,
    },
    /// a pull has fetched, for the visit `visit`: its merge is next, held to `pulled`
    Fetched {
        visit: u64,
        pulled: crate::repo::Pulled,
    },
    /// what signs in at `host` was put into the password store, or taken out of it
    /// (`doing`): where it is kept now, or why it could not be (`Worker::keep`); `kept`:
    /// what was to be kept, as it is kept (for the settings, where they stand in for a store)
    Kept {
        visit: u64,
        doing: Doing,
        host: String,
        vault: Option<PathBuf>,
        kept: notes_core::secrets::Secret,
        placed: Result<notes_core::secrets::Place, String>,
    },
    /// where what was asked of a remote went, as its thread told it apart (`Worker::remote`)
    Went {
        visit: u64,
        went: Option<crate::net::Destination>,
    },
    /// the changes of the vault as the agent is told them, for the request number `serial`
    /// (`Job::Describe`)
    Described {
        visit: u64,
        serial: u64,
        read: Result<String, Problem>,
    },
    /// what was read for a tool of the agent, under the ticket `ticket` (`Job::Query`)
    Queried {
        ticket: u64,
        text: Result<String, String>,
    },
    /// where `doing` would go, and what the user is told of it (`Job::Plan`)
    Planned {
        ticket: u64,
        doing: Doing,
        plan: Result<(crate::net::Expect, String), Problem>,
    },
    /// how far what is fetched or sent is, for the visit `visit` (`Worker::remote`)
    Progress {
        visit: u64,
        progress: notes_core::git::Progress,
    },
    /// what changed in a file, read for the request number `serial` (`Job::Diff`)
    Diff {
        serial: u64,
        read: Result<notes_core::git::FileDiff, notes_core::git::Problem>,
    },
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
    /// what the threads that talk to a remote tell (`remote`), and what they tell it with
    remote: (Sender<Done>, Receiver<Done>),
    wake: fn(),
}

/// The worker's thread is gone without a word (it cannot be, short of a panic there).
pub(crate) struct Gone;

impl Worker {
    /// Start the thread. `wake` is called on it with everything it tells.
    pub(crate) fn start(wake: fn()) -> std::io::Result<Worker> {
        let (jobs, asked) = channel();
        let (tx, done) = channel();
        std::thread::Builder::new()
            .name("notes-git".into())
            .spawn(move || run(&asked, tx, wake))?;
        Ok(Worker {
            jobs,
            done,
            remote: channel(),
            wake,
        })
    }

    /// Fetch, push or pull (`doing`) in the repository of the vault in `folder`, for the
    /// visit `visit` of it — on a thread of its own, which ends with it: a transfer takes
    /// as long as the remote and the line to it take, and the worker's thread is not held
    /// by it (the repository is read on, with a look at it of its own; libgit2 shares no
    /// look between threads, and two may read and write the objects of one repository).
    /// What it comes to is told like the end of every job; how far it is, now and then.
    /// `cancel`: the user gave it up.
    pub(crate) fn remote(
        &self,
        doing: Doing,
        folder: PathBuf,
        visit: u64,
        cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
        signs: crate::net::Signs,
    ) -> std::io::Result<()> {
        let (tx, wake) = (self.remote.0.clone(), self.wake);
        std::thread::Builder::new()
            .name("notes-git-remote".into())
            .spawn(move || {
                let mut end = End {
                    tx: tx.clone(),
                    wake,
                    visit,
                    doing,
                    told: false,
                };
                let mut report = |progress| {
                    if tx.send(Done::Progress { visit, progress }).is_ok() {
                        wake();
                    }
                };
                let wire =
                    crate::net::Wire::new(&folder, &cancel, &std::time::Instant::now, &mut report)
                        .signing(signs);
                let made = match doing {
                    Doing::Push => crate::net::push(&folder, &wire).map(Err),
                    Doing::Pull => crate::net::pull(&folder, &wire),
                    _ => crate::net::fetch(&folder, &wire).map(Err),
                };
                // (what the settings are to know of sign-ins, before the end is told)
                let _ = end.tx.send(Done::Went {
                    visit,
                    went: wire.went(),
                });
                end.tell(match made {
                    Ok(Ok(pulled)) => Done::Fetched { visit, pulled },
                    Ok(Err(ended)) => Done::Changed {
                        visit,
                        doing,
                        made: Ok(ended),
                        who: Default::default(),
                        stood: None,
                    },
                    Err(problem) => Done::Changed {
                        visit,
                        doing,
                        made: Err(problem),
                        who: Default::default(),
                        stood: None,
                    },
                });
            })?;
        Ok(())
    }

    /// Clone the repository at `url` into the folder `dir` (`crate::net::clone`), for the
    /// visit `visit` — on a thread of its own, as `remote`: told how far it is, and given
    /// up, the same way.
    pub(crate) fn clone_into(
        &self,
        url: String,
        dir: PathBuf,
        visit: u64,
        cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
        signs: crate::net::Signs,
    ) -> std::io::Result<std::sync::mpsc::Receiver<()>> {
        let (tx, wake) = (self.remote.0.clone(), self.wake);
        // (let go of when the thread ends: whoever waits for the clone to be over sees that)
        let (over, ended) = std::sync::mpsc::channel::<()>();
        std::thread::Builder::new()
            .name("notes-git-remote".into())
            .spawn(move || {
                let _over = over;
                // (let go of before `over`, as all else the thread holds: whoever sees it over
                // sees nothing of it held any more — the closure's own would be let go after)
                let cancel = cancel;
                let mut end = End {
                    tx: tx.clone(),
                    wake,
                    visit,
                    doing: Doing::Clone,
                    told: false,
                };
                let mut report = |progress| {
                    if tx.send(Done::Progress { visit, progress }).is_ok() {
                        wake();
                    }
                };
                let wire =
                    crate::net::Wire::new(&dir, &cancel, &std::time::Instant::now, &mut report)
                        .signing(signs);
                let made = crate::net::clone(&url, &dir, &wire);
                end.tell(Done::Changed {
                    visit,
                    doing: Doing::Clone,
                    made,
                    who: Default::default(),
                    stood: None,
                });
            })?;
        Ok(ended)
    }

    /// What signs in at `host` — for every vault, or for the one kept under `vault` alone —
    /// is `kept` from now on in `store`, under its account (an
    /// empty one: nothing is, any more) — on a thread of its own, which ends with it: a
    /// password store may ask the user first, and takes as long as they take.
    pub(crate) fn keep(
        &self,
        doing: Doing,
        host: String,
        vault: Option<PathBuf>,
        kept: notes_core::secrets::Secret,
        visit: u64,
        store: Box<dyn notes_core::secrets::Store + Send>,
    ) -> std::io::Result<()> {
        let (tx, wake) = (self.remote.0.clone(), self.wake);
        let account = crate::repo::account_for(&host, vault.as_deref());
        std::thread::Builder::new()
            .name("notes-git-secret".into())
            .spawn(move || {
                let mut end = End {
                    tx,
                    wake,
                    visit,
                    doing,
                    told: false,
                };
                let placed = match doing {
                    // (taken out of the store by the store alone: where it cannot be asked, it
                    // may keep the sign-in still, and that is not told as forgotten)
                    Doing::SignOut => notes_core::secrets::forget(&*store, &account)
                        .map(|()| notes_core::secrets::Place::System),
                    _ => notes_core::secrets::save(
                        &*store,
                        &account,
                        kept.expose(),
                        notes_core::secrets::FALLBACK,
                    ),
                };
                end.tell(Done::Kept {
                    visit,
                    doing,
                    host,
                    vault,
                    kept,
                    placed: placed.map_err(|notes_core::secrets::Unavailable(why)| why),
                });
            })?;
        Ok(())
    }

    pub(crate) fn ask(&self, job: Job) {
        let _ = self.jobs.send(job);
    }

    /// The next thing the worker told, if any is there.
    pub(crate) fn next(&self) -> Result<Option<Done>, Gone> {
        match self.done.try_recv() {
            Ok(done) => Ok(Some(done)),
            Err(TryRecvError::Empty) => Ok(self.remote.1.try_recv().ok()),
            Err(TryRecvError::Disconnected) => Err(Gone),
        }
    }
}

/// The end of a thread that talks to a remote (`Worker::remote`), which is told in every
/// case: where the thread ends with a panic, as a failure, so that the app does not wait
/// for a transfer that is never done.
struct End {
    tx: Sender<Done>,
    wake: fn(),
    visit: u64,
    doing: Doing,
    told: bool,
}

impl End {
    fn tell(&mut self, done: Done) {
        self.told = true;
        if self.tx.send(done).is_ok() {
            (self.wake)();
        }
    }
}

impl Drop for End {
    fn drop(&mut self) {
        if !self.told {
            self.tell(Done::Changed {
                visit: self.visit,
                doing: self.doing,
                made: Err(Problem::Other(
                    notes_core::i18n::tr("Git stopped working unexpectedly.").to_string(),
                )),
                who: Default::default(),
                stood: None,
            });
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

/// What the worker's thread is asked, as it takes it in.
struct Inbox<'a> {
    asked: &'a Receiver<Job>,
    /// what was asked and is not done yet, in its order
    waiting: VecDeque<Job>,
    teller: Teller,
    /// nobody is left to ask or to tell: the worker was let go
    gone: bool,
}

impl Inbox<'_> {
    /// All that was asked meanwhile waits with the rest, so that a job never runs for what
    /// a later one covers.
    fn take_in(&mut self) {
        loop {
            match self.asked.try_recv() {
                Ok(job) => queue(&mut self.waiting, job),
                Err(TryRecvError::Empty) => return,
                // (nobody is left to ask: the worker was let go, and so is what it is at)
                Err(TryRecvError::Disconnected) => return self.gone = true,
            }
        }
    }

    /// The next job, waited for where none is there; none: the worker was let go.
    fn next(&mut self) -> Option<Job> {
        if self.waiting.is_empty() {
            self.waiting.push_back(self.asked.recv().ok()?);
        }
        self.take_in();
        self.waiting.pop_front()
    }

    fn tell(&mut self, done: Done) -> bool {
        self.gone |= !self.teller.tell(done);
        !self.gone
    }

    /// Read the history number `serial`, page by page. The thread stays in here for as
    /// long as the history is wanted: at the end of a page it waits for the next to be
    /// asked for, with its place in the history kept. What else is asked meanwhile is done
    /// in between (`between`), every few commits and while it waits: a long history keeps
    /// no reading of the status waiting.
    fn walk(&mut self, folder: &std::path::Path, rel: &std::path::Path, serial: u64) {
        let mut first = true;
        crate::repo::log(folder, rel, &mut |step| match step {
            Step::Pause => self.between(serial, false),
            // (given up: what it had found is of no page any more)
            Step::Left(_) => false,
            Step::Page(page) => {
                let more = page.more;
                self.tell(Done::Log {
                    serial,
                    first: std::mem::take(&mut first),
                    page,
                }) && more
                    && self.between(serial, true)
            }
        });
    }

    /// Between two stretches of the walk through the history number `serial`: what else
    /// was asked is done now. Whether the walk goes on: not where another history is asked
    /// for or none is wanted any more (that job stays, and is the next), nor where the
    /// worker was let go. `page`: the walk is at the end of a page, and waits here until
    /// the next is asked for.
    fn between(&mut self, serial: u64, page: bool) -> bool {
        let mut on = !page;
        loop {
            self.take_in();
            if self.gone {
                return false;
            }
            let mut at = 0;
            while let Some(job) = self.waiting.get(at) {
                match job {
                    Job::Log { .. } | Job::LogEnd => return false,
                    Job::LogMore { serial: of } => {
                        on |= *of == serial;
                        self.waiting.remove(at);
                    }
                    _ => {
                        let done = self.waiting.remove(at).and_then(Job::run);
                        if done.is_some_and(|done| !self.tell(done)) {
                            return false;
                        }
                    }
                }
                at = 0;
            }
            if on {
                return true;
            }
            match self.asked.recv() {
                Ok(job) => queue(&mut self.waiting, job),
                Err(_) => {
                    self.gone = true;
                    return false;
                }
            }
        }
    }
}

fn run(asked: &Receiver<Job>, tx: Sender<Done>, wake: fn()) {
    let mut inbox = Inbox {
        asked,
        waiting: VecDeque::new(),
        teller: Teller { tx: Some(tx), wake },
        gone: false,
    };
    while let Some(job) = inbox.next() {
        if inbox.gone {
            return;
        }
        match job {
            Job::Log {
                folder,
                rel,
                serial,
            } => inbox.walk(&folder, &rel, serial),
            job => {
                // (a page asked for, or the end, of a history that is read no more: nothing)
                if let Some(done) = job.run() {
                    inbox.tell(done);
                }
            }
        }
        if inbox.gone {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A thread that talks to a remote and ends without a word (a panic) is told as a
    /// failure all the same: the app does not wait for it.
    #[test]
    fn a_transfer_that_ends_without_a_word_is_told() {
        let (tx, done) = channel();
        drop(End {
            tx,
            wake: || {},
            visit: 7,
            doing: Doing::Fetch,
            told: false,
        });
        assert!(matches!(
            done.try_recv(),
            Ok(Done::Changed {
                visit: 7,
                doing: Doing::Fetch,
                made: Err(Problem::Other(_)),
                ..
            })
        ));
        assert!(done.try_recv().is_err());
    }

    /// A newer request for the status takes the place of one that still waits.
    #[test]
    fn a_newer_status_request_replaces_one_that_waits() {
        let status = |folder: &str| Job::Status {
            folder: folder.into(),
            visit: 1,
            serial: 1,
        };
        let mut waiting = VecDeque::new();
        queue(&mut waiting, status("a"));
        queue(&mut waiting, status("b"));
        assert_eq!(waiting, [status("b")]);
    }

    /// A history that is asked for takes the place of one that waits and of a page asked of
    /// it, and leaves a reading of the status where it is.
    #[test]
    fn a_newer_history_replaces_one_that_waits() {
        let log = |rel: &str, serial| Job::Log {
            folder: "v".into(),
            rel: rel.into(),
            serial,
        };
        let status = || Job::Status {
            folder: "v".into(),
            visit: 1,
            serial: 1,
        };
        let mut waiting = VecDeque::new();
        for job in [
            log("a.md", 1),
            status(),
            Job::LogMore { serial: 1 },
            Job::LogMore { serial: 1 },
            log("b.md", 2),
        ] {
            queue(&mut waiting, job);
        }
        assert_eq!(waiting, [status(), log("b.md", 2)]);
        queue(&mut waiting, Job::LogEnd);
        assert_eq!(waiting, [status(), Job::LogEnd]);
    }

    /// A comparison that is asked for again takes the place of the one that waits for the
    /// same file and commit, and of no other.
    #[test]
    fn a_newer_comparison_replaces_the_one_of_the_same_tab() {
        let diff = |rel: &str, rev: Option<&str>| Job::Diff {
            folder: "v".into(),
            serial: 1,
            rel: rel.into(),
            rev: rev.map(str::to_string),
        };
        let mut waiting = VecDeque::new();
        for job in [
            diff("a.md", None),
            diff("a.md", Some("c1")),
            diff("b.md", None),
            diff("a.md", None),
        ] {
            queue(&mut waiting, job);
        }
        assert_eq!(
            waiting,
            [
                diff("a.md", Some("c1")),
                diff("b.md", None),
                diff("a.md", None)
            ]
        );
    }

    /// A repository in which `Note.md` is of the first commit alone, with `after` commits
    /// of another file after it.
    fn sparse(name: &str, after: usize) -> PathBuf {
        let dir = notes_core::test_hooks::temp_dir()
            .join(format!("nv-git-work-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let repo = crate::test_hooks::init_in(&dir);
        std::fs::write(dir.join("Note.md"), "# Note\n").unwrap();
        for i in 0..=after {
            std::fs::write(dir.join("Other.md"), format!("{i}\n")).unwrap();
            crate::test_hooks::commit_with(&repo, &format!("commit {i}"), i as i64);
        }
        dir
    }

    /// What is asked while a history is read is done in between, long before the history
    /// is read: a reading of the status does not wait for the walk through the commits.
    #[test]
    fn a_status_is_read_while_a_history_is_walked() {
        let dir = sparse("between", 1000);
        let (jobs, asked) = channel();
        let (tx, done) = channel();
        // (both asked before the worker begins: it finds the status waiting at its first look)
        jobs.send(Job::Log {
            folder: dir.clone(),
            rel: "Note.md".into(),
            serial: 1,
        })
        .unwrap();
        jobs.send(Job::Status {
            folder: dir.clone(),
            visit: 1,
            serial: 1,
        })
        .unwrap();
        let worker = std::thread::spawn(move || run(&asked, tx, || {}));
        assert!(
            matches!(done.recv().unwrap(), Done::Status { .. }),
            "the status first"
        );
        let Done::Log { page, .. } = done.recv().unwrap() else {
            panic!("then the history")
        };
        assert_eq!(
            (page.commits.len(), page.more, page.looked),
            (1, false, 1001)
        );
        drop(jobs);
        worker.join().unwrap();
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A page is told when it is full, with no commit looked at beyond it.
    #[test]
    fn a_page_is_read_without_the_history_behind_it() {
        use notes_core::git::LOG_PAGE;
        let dir = notes_core::test_hooks::temp_dir()
            .join(format!("nv-git-work-lazy-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let repo = crate::test_hooks::init_in(&dir);
        for i in 0..LOG_PAGE * 4 {
            std::fs::write(dir.join("Note.md"), format!("{i}\n")).unwrap();
            crate::test_hooks::commit_with(&repo, &format!("commit {i}"), i as i64);
        }
        let (jobs, asked) = channel();
        let (tx, done) = channel();
        jobs.send(Job::Log {
            folder: dir.clone(),
            rel: "Note.md".into(),
            serial: 1,
        })
        .unwrap();
        let worker = std::thread::spawn(move || run(&asked, tx, || {}));
        let Done::Log {
            page, first: true, ..
        } = done.recv().unwrap()
        else {
            panic!("the first page")
        };
        assert_eq!(
            (page.commits.len(), page.more, page.looked),
            (LOG_PAGE, true, LOG_PAGE)
        );
        jobs.send(Job::LogMore { serial: 1 }).unwrap();
        let Done::Log {
            page, first: false, ..
        } = done.recv().unwrap()
        else {
            panic!("the second page")
        };
        assert_eq!(
            (
                page.commits.len(),
                page.looked,
                page.commits[0].summary.as_str()
            ),
            (
                LOG_PAGE,
                2 * LOG_PAGE,
                format!("commit {}", LOG_PAGE * 3 - 1).as_str()
            )
        );
        drop(jobs);
        worker.join().unwrap();
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A worker that was let go gives up the history it reads at its next look, and tells
    /// nothing of it.
    #[test]
    fn a_worker_that_was_let_go_reads_no_history_on() {
        let dir = sparse("let-go", 1000);
        let (jobs, asked) = channel();
        let (tx, done) = channel();
        jobs.send(Job::Log {
            folder: dir.clone(),
            rel: "Note.md".into(),
            serial: 1,
        })
        .unwrap();
        drop(jobs);
        run(&asked, tx, || {});
        assert_eq!(done.try_iter().count(), 0);
        let _ = std::fs::remove_dir_all(dir);
    }
}
