//! The core's thread. `Core` is not `Send` and wants a look at the vault every so often
//! (`Core::tick`): one thread owns it, with what the app holds beside it (`Host`), and waits
//! on one channel for what makes it look: a call from Swift (`NotesApp`, which sends a closure
//! and waits for its answer), a wake from a worker (`Core::wake`), or the time the core
//! asked to be woken at (`Effect::WakeAfter`). After each it ticks and hands what came of
//! the call and the tick to the listener. This is the frame loop of the window and the
//! terminal; Swift never ticks.
//!
//! The listener is called on this thread, after the core was let go of: a call back into
//! `NotesApp` from inside it is taken at once, on this thread, and what comes of that is told
//! in a call of the listener inside the first one. A listener must not wait for another
//! thread that is itself waiting for `NotesApp` (the main thread, in a call): hop, do not
//! block.
use crate::command::{Command, Effect};
use crate::docs::Docs;
use notes_core::app::Core;
use notes_core::paths::rekey;
use notes_core::vault::Effect as CoreEffect;
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

/// What the app is told came of its commands, of the saves and of what else the core does
/// by itself. Called on the core's thread, never on the one that called `NotesApp`: hand the
/// effects to the main actor and return (`Task { @MainActor in … }`); do not wait for it.
/// What is shown is asked for afterwards with the getters of `NotesApp`.
#[uniffi::export(callback_interface)]
pub trait Listener: Send + Sync {
    fn effects(&self, effects: Vec<Effect>);
}

/// What wakes the core's thread.
pub(crate) enum Msg {
    /// a call of `NotesApp`: run on the thread, where it takes its turn (`turn`) and answers
    Call(Box<dyn FnOnce() + Send>),
    /// a worker has something for the core (`Core::wake`)
    Wake,
    /// the app is gone: save, and end
    Quit,
}

/// How long the end waits for a lock another program holds on the settings: none does on
/// iOS, and a test on the host is not held up for long.
const END_LOCK_WAIT: Duration = Duration::from_secs(2);

/// The core, and what the app holds beside it that is no drawing: the frontend, as far as
/// it is Rust.
pub(crate) struct Host {
    pub core: Core,
    /// the open canvases and bases (`crate::docs`)
    pub docs: Docs,
    /// the graph of the notes, once it was asked for (`crate::graph`): its dots stay where
    /// they stand from one step to the next
    pub graph: Option<notes_core::graph::Graph>,
    /// the folder the vaults are in (Documents), by its real path
    pub documents: PathBuf,
    /// what is folded of each note: the lines that fold what is below them (`md::fold_end`)
    pub folds: HashMap<PathBuf, Vec<usize>>,
    listener: Rc<dyn Listener>,
    /// when the core wants to look again (`Effect::WakeAfter`)
    wake_at: Option<Instant>,
    /// what of git the app was told last (`crate::git::look`)
    pub git: crate::git::Seen,
    /// what came of this turn, not told yet
    out: Vec<Effect>,
    /// how often the thread took a turn
    #[cfg(test)]
    pub turns: u64,
}

impl Host {
    /// Run a command of the app, and take in what came of it. One the core has no command
    /// for as it stands (`Command::into_core`) is told as an error.
    pub fn run(&mut self, cmd: Command) {
        let fx = match cmd.into_core(self) {
            Ok(cmd) => {
                // (where a clone goes, should this begin one: `crate::data::vaults`)
                let into =
                    crate::git::clone_folder(&cmd).filter(|_| self.core.git_doing().is_none());
                let fx = self.core.run(cmd, &mut self.docs);
                if let Some(into) =
                    into.filter(|_| self.core.git_doing() == Some(notes_core::git::Doing::Clone))
                {
                    self.git.cloning = Some(into);
                }
                fx
            }
            Err(msg) => vec![CoreEffect::Error { msg, file: None }],
        };
        self.take_in(fx);
    }

    /// Take in what came of a call of the core, in the order it happened: what is held
    /// beside the core follows it, and the listener is told at the end of the turn.
    pub fn take_in(&mut self, fx: Vec<CoreEffect>) {
        for e in &fx {
            match e {
                CoreEffect::WakeAfter(after) => {
                    let at = Instant::now() + *after;
                    self.wake_at = Some(self.wake_at.map_or(at, |t| t.min(at)));
                }
                CoreEffect::Rescanned => {
                    let vault = &self.core.vault;
                    self.folds.retain(|rel, _| vault.note(rel).is_some());
                    // a note that is gone takes along what the bases held of it: one made
                    // at its path later is another one
                    self.docs.gone(&|p| {
                        vault.note_at(p).is_none()
                            && vault
                                .files
                                .binary_search_by(|f| f.as_path().cmp(p))
                                .is_err()
                    });
                }
                CoreEffect::Moved { from, to } => {
                    rekey(&mut self.folds, &|p: &Path| {
                        notes_core::paths::moved(p, from, to)
                    });
                    // the dots of the graph stay where they are under their new names
                    if let Some(graph) = &mut self.graph {
                        graph.moved(from, to);
                    }
                }
                // undo in a base must not reach a file that stands at this path from now on
                CoreEffect::Trashed(rel) => self.docs.gone(&|p| p.starts_with(rel)),
                // another vault: a relative path means another file here
                CoreEffect::Opened { .. } => {
                    self.folds.clear();
                    self.graph = None;
                }
                CoreEffect::GitConflicts => self.git.conflicts_due = true,
                CoreEffect::ShowLine { rel, line } => {
                    // what is folded over the line opens
                    if let (Some(folds), Some(n)) =
                        (self.folds.get_mut(rel), self.core.vault.note(rel))
                    {
                        let lines: Vec<&str> = n.text.split('\n').collect();
                        notes_core::md::unfold_over(&lines, folds, *line);
                    }
                }
                _ => {}
            }
        }
        self.out.extend(fx.into_iter().filter_map(Effect::of));
    }

    /// The folder of the vault the app names `dir` (`VaultRow::dir`): a folder in Documents,
    /// whatever is written (no way up, no other root).
    pub fn vault_folder(&self, dir: &str) -> PathBuf {
        let inside: PathBuf = Path::new(dir)
            .components()
            .filter(|c| matches!(c, std::path::Component::Normal(_)))
            .collect();
        self.documents.join(inside)
    }

    /// Save at once, as before the program is stopped and may never be continued: the
    /// edits, the tabs and the settings (`Core::save_at_once`), and of an edit a save cannot
    /// write a copy that outlasts the program (`Vault::keep_copies`). Where one could be
    /// kept nowhere, the user is told.
    pub fn save_at_once(&mut self) {
        let fx = self.core.save_at_once(&mut self.docs);
        self.take_in(fx);
        let (all, fx) = self.core.vault.keep_copies(&self.docs);
        if !all {
            self.take_in(fx);
        }
    }

    /// The look at the vault that ends each turn (`Core::tick`): the saves that are due,
    /// and when to look again.
    fn tick(&mut self) {
        let now = Instant::now();
        if self.wake_at.is_some_and(|t| t <= now) {
            self.wake_at = None;
        }
        let fx = self.core.tick(now, &mut self.docs);
        self.take_in(fx);
        // what the window sees of git with every frame, the app is told (`crate::git`)
        let mut fx = vec![];
        let told = crate::git::look(self, &mut fx);
        self.take_in(fx);
        self.out.extend(told);
        // what no tab shows any more and nothing waits for is let go, as once a frame elsewhere
        self.core.release(&mut self.docs);
        #[cfg(test)]
        {
            self.turns += 1;
        }
    }

    /// What came of this turn, as the app is told it.
    fn told(&mut self) -> Vec<Effect> {
        std::mem::take(&mut self.out)
    }
}

thread_local! {
    /// The core of this thread, where this is a core's thread and for as long as it runs.
    static HOST: RefCell<Option<Host>> = const { RefCell::new(None) };
}

/// One turn of the core's thread, which this is: `f` with the core, the tick, and then,
/// with the core let go of, the listener told what came of both. So a listener that calls
/// `NotesApp` finds the core free (`NotesApp::call` takes its turn here, inside this one).
pub(crate) fn turn<R>(f: impl FnOnce(&mut Host) -> R) -> R {
    let (answer, listener, told) = HOST.with_borrow_mut(|host| {
        let host = host
            .as_mut()
            .expect("a turn is taken on the core's thread, while it runs");
        let answer = f(host);
        host.tick();
        (answer, host.listener.clone(), host.told())
    });
    if !told.is_empty() {
        listener.effects(told);
    }
    answer
}

/// The threads to wake (`wake`), each by the number it took its place with (`run`).
static WAKERS: Mutex<Vec<(u64, Sender<Msg>)>> = Mutex::new(Vec::new());

fn wakers() -> std::sync::MutexGuard<'static, Vec<(u64, Sender<Msg>)>> {
    WAKERS.lock().unwrap_or_else(|e| e.into_inner())
}

/// `Core::wake`: called by a worker that has something for the core, on the worker's
/// thread. A plain function, so it wakes every core's thread there is: one in the app
/// (more only in tests, where a wake too many is a look too many).
pub(crate) fn wake() {
    for (_, tx) in wakers().iter() {
        let _ = tx.send(Msg::Wake);
    }
}

/// The thread's place among those to wake, given up when the thread ends, however it ends.
struct Woken(u64);

impl Woken {
    fn new(tx: Sender<Msg>) -> Woken {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        wakers().push((id, tx));
        Woken(id)
    }
}

impl Drop for Woken {
    fn drop(&mut self) {
        wakers().retain(|(id, _)| *id != self.0);
    }
}

/// The core's thread, from its start to its end. `tx` sends into `rx`, the channel it
/// waits on. `started` is told once the core has started and the listener heard of it.
///
/// It ends when the app says so (`Msg::Quit`) or is gone: all that can be saved is, as
/// when the terminal is gone (`Core::end`), and what could not be is said on stderr; there
/// is no one to ask.
pub(crate) fn run(
    data: PathBuf,
    documents: PathBuf,
    listener: Box<dyn Listener>,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    started: Sender<()>,
) {
    let _woken = Woken::new(tx);
    let documents = notes_core::vaults::real(&documents).unwrap_or(documents);
    // (before anything asks for either folder: R7)
    notes_core::settings::name_data_dir(data);
    notes_core::settings::name_base(documents.clone());
    // nothing but the app writes its vaults (D4): none is watched, and neither an agent nor
    // a scripts host is installed. Git is: its workers wake this thread as every worker
    // does (`wake`), and what they read is taken in with the look that ends each turn.
    let mut core = Core::default();
    core.wake = wake;
    core.watch = false;
    notes_git::install(&mut core);
    let mut docs = Docs::default();
    let (warning, fx) = core.start_on(None, &mut docs);
    let mut host = Host {
        core,
        docs,
        graph: None,
        documents,
        folds: HashMap::new(),
        git: crate::git::Seen::default(),
        listener: Rc::from(listener),
        wake_at: None,
        out: vec![],
        #[cfg(test)]
        turns: 0,
    };
    host.take_in(
        warning
            .into_iter()
            .map(|msg| CoreEffect::Error { msg, file: None })
            .collect(),
    );
    host.take_in(fx);
    HOST.set(Some(host));
    turn(|_| ());
    let _ = started.send(());
    loop {
        let wake_at = HOST.with_borrow(|host| host.as_ref().and_then(|h| h.wake_at));
        let msg = match wake_at {
            Some(at) => match rx.recv_timeout(at.saturating_duration_since(Instant::now())) {
                Ok(msg) => msg,
                Err(RecvTimeoutError::Timeout) => Msg::Wake,
                Err(RecvTimeoutError::Disconnected) => break,
            },
            None => match rx.recv() {
                Ok(msg) => msg,
                Err(_) => break,
            },
        };
        match msg {
            Msg::Call(call) => call(),
            Msg::Wake => turn(|_| ()),
            Msg::Quit => break,
        }
    }
    if let Some(mut host) = HOST.take() {
        let (ended, _) = host.core.end(END_LOCK_WAIT, &mut host.docs);
        if !ended.kept {
            eprintln!(
                "notes-ios: ended with changes that could be saved nowhere: {}",
                ended.lost.join(" ")
            );
        }
        if let Some(why) = ended.settings {
            eprintln!("notes-ios: ended without saving the settings and the open tabs ({why})");
        }
    }
}
