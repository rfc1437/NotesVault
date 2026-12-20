//! The runs of scripts: for each script that was run, the program that runs it (while it
//! does), what it printed, and how it stands. The program is `notes-vault-script`, started
//! next to the app's own; a thread reads what it tells (`crate::proto`) and wakes the
//! frontend, and it is taken in once a frame (`notes_core::app::Core::tick`, which asks
//! `crate::Scripts`), its calls answered there. Nothing of a run is kept on disk: its output
//! is text in memory, shown as Markdown, and gone with the next run of the script or with
//! the vault.
use crate::proto::{FromWorker, Limits, ToWorker};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, Instant};

/// The name of the program that runs scripts, without what the system adds to it.
pub const WORKER: &str = "notes-vault-script";

/// Output that waits for the end of its block is shown all the same once nothing came for
/// this long (`crate::committed`).
pub const IDLE: Duration = Duration::from_millis(300);

/// A run is ended where its script printed more than this: no page of that length is read,
/// and it is drawn on every update.
pub const MAX_OUTPUT: usize = 1 << 20;

/// A run is ended where its script asked more of the app than this: each call is answered
/// between two frames.
pub const MAX_CALLS: usize = 200_000;

/// How a run stands.
#[derive(Debug, Clone, PartialEq)]
pub enum State {
    Running,
    /// It waits for the user's word before it changes this (`Command::AllowScript`).
    Asking(String),
    /// It waits for what the user answers to this (`vault.ask`, `vault.pick`;
    /// `Command::AnswerScript`).
    Input(Question),
    /// The script ran to its end.
    Done,
    /// It ended with an error of its own (shown in its output), or could not be run (why).
    Failed(String),
    /// The user stopped it.
    Stopped,
}

/// Who a run is for, which says what it must be allowed before it does it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Gate {
    /// A script of the vault, run by the user: it changes notes as it likes (they keep their
    /// snapshots), and is allowed once per run to take files away from where they are.
    Script,
    /// Code the agent wrote (`crate::Scripts::run_code`): it reads without asking, and may
    /// make the kinds of change named here; before a call of any other kind it asks.
    Agent { may: Vec<Ask> },
}

/// The kind of change a call makes: what a run waits to be allowed (`State::Asking`), and
/// what the agent's code is allowed by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Ask {
    /// notes made or changed: their text, properties, tasks
    Notes,
    /// other files made or changed: bases, canvases, folders, a PDF written
    Files,
    /// scripts made or changed: code that is run later, with what a script may do
    Scripts,
    /// files renamed or moved (the links to them are rewritten)
    Move,
    /// files moved to the trash, or merged into another and trashed
    Delete,
}

/// The user's word on what a run waits to be allowed (`crate::Scripts::decide`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// not this: the call raises `PermissionError` in the script, which goes on
    Reject,
    /// this call, and the next of its kind is asked again
    Once,
    /// this call and every later one of its kind in this run
    Kind,
}

/// What a script asks the user.
#[derive(Debug, Clone, PartialEq)]
pub struct Question {
    pub text: String,
    /// the answers to pick from; none: a text is typed
    pub options: Vec<String>,
    /// what stands in the field before the user types (`vault.ask`)
    pub default: String,
}

/// What the thread that reads the runner hands on.
pub(crate) enum Event {
    Msg(FromWorker),
    /// a line of its error output: why it ended, where it did by itself
    Stderr(String),
    /// its output ended: it is gone
    Eof,
    /// the runner is started: the program, and where it is told things
    Spawned(Child, ChildStdin),
    /// the runner could not be started: why, as the system says it
    Unstarted(String),
}

/// A call the script waits for.
pub(crate) struct Call {
    pub name: String,
    pub args: Vec<serde_json::Value>,
    pub kwargs: serde_json::Map<String, serde_json::Value>,
}

/// One run of a script.
pub struct Run {
    /// the script, by its path in the vault (it follows a move)
    pub rel: PathBuf,
    /// the file the user was on when they ran it (`vault.active`); it follows a move too
    pub active: Option<PathBuf>,
    /// what it printed so far, and how much of that is shown (`crate::committed`)
    raw: String,
    shown: usize,
    /// counted with every change of what is shown of it: its text, how it stands
    pub rev: u64,
    pub state: State,
    pub started: Instant,
    pub ended: Option<Instant>,
    /// when it last printed
    last_out: Instant,
    /// what the runner is told first, once it is started (`spawned`): the script to run
    first: Option<ToWorker>,
    child: Option<Child>,
    stdin: Option<ChildStdin>,
    rx: Option<Receiver<Event>>,
    /// what the runner wrote as it ended by itself
    stderr: Vec<String>,
    /// what it must be allowed before it does it
    pub gate: Gate,
    /// the user allowed it to rename, move and trash files (`Gate::Script`)
    pub(crate) allowed: bool,
    /// the call that waits for that word (`State::Asking`), and of which kind it is
    pub(crate) held: Option<Call>,
    pub asking: Option<Ask>,
    calls: usize,
}

impl Run {
    /// A run that could not be started: `why`.
    pub(crate) fn failed(rel: PathBuf, why: String) -> Run {
        let now = Instant::now();
        Run {
            rel,
            active: None,
            raw: String::new(),
            shown: 0,
            rev: 1,
            state: State::Failed(why),
            started: now,
            ended: Some(now),
            last_out: now,
            first: None,
            child: None,
            stdin: None,
            rx: None,
            stderr: vec![],
            gate: Gate::Script,
            allowed: false,
            held: None,
            asking: None,
            calls: 0,
        }
    }

    /// Start the runner `worker` on `source`, the script at `rel` in the vault folder
    /// `vault`; `wake` is called on the reading thread with everything it tells.
    ///
    /// The program is started on a thread of its own, not here: starting one can take long
    /// (a system that looks at every program before it runs it), and the caller is the thread
    /// the app is drawn on. The run is there at once, running; the program follows
    /// (`Event::Spawned`), and is told its script then.
    pub fn start(
        worker: &Path,
        rel: PathBuf,
        source: String,
        vault: &Path,
        limits: Limits,
        wake: fn(),
    ) -> Run {
        let (tx, rx) = channel();
        let now = Instant::now();
        let first = ToWorker::Start {
            path: notes_core::paths::rel_str(&rel),
            source,
            vault: vault.to_string_lossy().into_owned(),
            limits,
        };
        let mut run = Run {
            rel,
            active: None,
            raw: String::new(),
            shown: 0,
            rev: 1,
            state: State::Running,
            started: now,
            ended: None,
            last_out: now,
            first: Some(first),
            child: None,
            stdin: None,
            rx: Some(rx),
            stderr: vec![],
            gate: Gate::Script,
            allowed: false,
            held: None,
            asking: None,
            calls: 0,
        };
        let worker = worker.to_path_buf();
        let started = std::thread::Builder::new()
            .name("notes-script-run".into())
            .spawn(move || {
                let mut cmd = Command::new(&worker);
                cmd.stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped());
                #[cfg(windows)]
                {
                    use std::os::windows::process::CommandExt as _;
                    cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW: no console flashes up beside the window
                }
                let mut child = match cmd.spawn() {
                    Ok(c) => c,
                    Err(e) => {
                        let _ = tx.send(Event::Unstarted(format!("“{}” ({e})", worker.display())));
                        return wake();
                    }
                };
                let (out, err) = (child.stdout.take(), child.stderr.take());
                let Some(stdin) = child.stdin.take() else {
                    reap(child);
                    let _ = tx.send(Event::Unstarted(format!("“{}”", worker.display())));
                    return wake();
                };
                // (nobody waits for it any more: the run was stopped or let go meanwhile)
                if let Err(std::sync::mpsc::SendError(Event::Spawned(child, _))) =
                    tx.send(Event::Spawned(child, stdin))
                {
                    return reap(child);
                }
                wake();
                if let Some(err) = err {
                    let tx = tx.clone();
                    std::thread::spawn(move || {
                        for line in BufReader::new(err).lines().map_while(Result::ok) {
                            if tx.send(Event::Stderr(line)).is_err() {
                                return;
                            }
                        }
                    });
                }
                for line in out.into_iter().flat_map(|out| BufReader::new(out).lines()) {
                    let Ok(line) = line else { break };
                    let event = match serde_json::from_str::<FromWorker>(&line) {
                        Ok(m) => Event::Msg(m),
                        Err(_) => Event::Stderr(line), // (nothing the runner says: shown as what it is)
                    };
                    if tx.send(event).is_err() {
                        return;
                    }
                    wake();
                }
                let _ = tx.send(Event::Eof);
                wake();
            });
        if let Err(e) = started {
            run.unstarted(e.to_string());
        }
        run
    }

    /// The runner is started: it is told the script it runs.
    pub(crate) fn spawned(&mut self, child: Child, stdin: ChildStdin) {
        (self.child, self.stdin) = (Some(child), Some(stdin));
        if let Some(first) = self.first.take()
            && !self.tell(&first)
        {
            self.end(State::Failed(
                notes_core::i18n::tr("The script runner ended before the script was run.")
                    .to_string(),
            ));
        }
    }

    /// The runner could not be started: `why`.
    pub(crate) fn unstarted(&mut self, why: String) {
        self.end(State::Failed(format!(
            "{} {why}",
            notes_core::i18n::tr("The script runner could not be started:")
        )));
    }

    /// The script still runs (or waits for the user's word or answer).
    pub fn active(&self) -> bool {
        matches!(
            self.state,
            State::Running | State::Asking(_) | State::Input(_)
        )
    }

    /// What is shown of its output, as Markdown.
    pub fn text(&self) -> &str {
        &self.raw[..self.shown]
    }

    /// How long it ran, or has been running.
    pub fn elapsed(&self) -> Duration {
        self.ended
            .unwrap_or_else(Instant::now)
            .duration_since(self.started)
    }

    /// One line that says how the run stands, in the language of the interface.
    pub fn status(&self) -> String {
        let tr = notes_core::i18n::tr;
        let secs = format!("{:.1} s", self.elapsed().as_secs_f32());
        match &self.state {
            State::Running => tr("Running…").to_string(),
            State::Asking(what) => what.clone(),
            State::Input(q) => q.text.clone(),
            State::Done => tr("Finished in {}.").replace("{}", &secs),
            State::Failed(why) if why.is_empty() => tr("Failed after {}.").replace("{}", &secs),
            State::Failed(why) => why.clone(),
            State::Stopped => tr("Stopped after {}.").replace("{}", &secs),
        }
    }

    /// Send one message to the runner; false where it takes none any more.
    pub(crate) fn tell(&mut self, m: &ToWorker) -> bool {
        let Some(stdin) = &mut self.stdin else {
            return false;
        };
        let Ok(mut line) = serde_json::to_string(m) else {
            return false;
        };
        line.push('\n');
        stdin
            .write_all(line.as_bytes())
            .and_then(|()| stdin.flush())
            .is_ok()
    }

    /// The next thing the runner told, if any is there: never waited for (its reading thread
    /// wakes the frontend with each).
    pub(crate) fn next(&mut self) -> Option<Event> {
        match self.rx.as_ref()?.try_recv() {
            Ok(e) => Some(e),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Event::Eof),
        }
    }

    /// The script printed `text`. False where that is more than a run may print: it is ended.
    pub(crate) fn print(&mut self, text: &str) -> bool {
        self.raw.push_str(text);
        self.last_out = Instant::now();
        if self.raw.len() > MAX_OUTPUT {
            self.raw.push_str("\n\n");
            self.end(State::Failed(
                notes_core::i18n::tr("Stopped: the script printed more than the output tab shows.")
                    .to_string(),
            ));
            return false;
        }
        true
    }

    /// A line of the runner's own error output, kept for why it ended.
    pub(crate) fn complain(&mut self, line: String) {
        if self.stderr.len() < 20 {
            self.stderr.push(line);
        }
    }

    /// One more call was asked. False where that is more than a run may ask: it is ended.
    pub(crate) fn count_call(&mut self) -> bool {
        self.calls += 1;
        if self.calls > MAX_CALLS {
            self.end(State::Failed(
                notes_core::i18n::tr("Stopped: the script asked more of the app than a run may.")
                    .to_string(),
            ));
            return false;
        }
        true
    }

    /// Show what can be shown of the output by `now` (`crate::committed`): when to look again
    /// for what is held back, if anything is.
    pub(crate) fn commit(&mut self, now: Instant) -> Option<Duration> {
        if !self.active() {
            return self.show_to(self.raw.len());
        }
        let idle = now.saturating_duration_since(self.last_out);
        let to = crate::committed(&self.raw, idle >= IDLE);
        self.show_to(to.max(self.shown));
        // (a line that is not ended waits for its end, not for the clock)
        (crate::committed(&self.raw, true) > self.shown).then(|| IDLE.saturating_sub(idle))
    }

    fn show_to(&mut self, to: usize) -> Option<Duration> {
        if to != self.shown {
            self.shown = to;
            self.rev += 1;
        }
        None
    }

    /// The script ended with the error `error` of its own, or with none.
    pub(crate) fn finish(&mut self, error: Option<String>) {
        match error {
            None => self.end(State::Done),
            Some(trace) => {
                // the traceback under what was printed, as the code it is
                if !self.raw.is_empty() && !self.raw.ends_with('\n') {
                    self.raw.push('\n');
                }
                let fence = if trace.contains("```") { "~~~~" } else { "```" };
                self.raw
                    .push_str(&format!("\n{fence}\n{}\n{fence}\n", trace.trim_end()));
                self.end(State::Failed(String::new()));
            }
        }
    }

    /// The runner is gone without saying that the script is over: why, as far as it said.
    pub(crate) fn lost(&mut self) {
        if !self.active() {
            return;
        }
        let code = self
            .child
            .as_mut()
            .and_then(|c| c.wait().ok())
            .and_then(|s| s.code());
        let tr = notes_core::i18n::tr;
        let mut why = match code {
            Some(OOM_EXIT) => {
                tr("Stopped: the script used more memory than a run may.").to_string()
            }
            Some(c) => tr("The script runner ended unexpectedly (exit code {}).")
                .replace("{}", &c.to_string()),
            None => tr("The script runner ended unexpectedly.").to_string(),
        };
        if code != Some(OOM_EXIT) && !self.stderr.is_empty() {
            why = format!("{why} {}", self.stderr.join(" "));
        }
        self.end(State::Failed(why));
    }

    /// The run is over as `state` says: the runner is ended where it still runs, and all
    /// that was printed is shown.
    pub(crate) fn end(&mut self, state: State) {
        self.state = state;
        self.ended = Some(Instant::now());
        (self.held, self.asking) = (None, None);
        (self.stdin, self.first) = (None, None);
        if let Some(c) = self.child.take() {
            reap(c);
        }
        self.rx = None;
        self.shown = self.raw.len();
        self.rev += 1;
    }

    /// The user stopped it.
    pub fn stop(&mut self) {
        if self.active() {
            self.end(State::Stopped);
        }
    }

    /// It waits for the user's word on `what` it wants to do, a thing of the kind `kind`,
    /// with the call that does it.
    pub(crate) fn ask(&mut self, kind: Ask, what: String, call: Call) {
        (self.held, self.asking) = (Some(call), Some(kind));
        self.state = State::Asking(what);
        // (all it printed so far is shown with the question: it may say what it is about to do)
        self.shown = self.raw.len();
        self.rev += 1;
    }

    /// It waits for the user's answer to `question`: the call that asked is answered then.
    pub(crate) fn input(&mut self, question: Question) {
        self.state = State::Input(question);
        self.shown = self.raw.len();
        self.rev += 1;
    }

    /// The user answered `answer`: it runs on with that. False where it asked nothing, or
    /// not for this (a choice that is none of its options): nothing is done.
    pub(crate) fn reply(&mut self, answer: String) -> bool {
        match &self.state {
            State::Input(q) if q.options.is_empty() || q.options.contains(&answer) => {}
            _ => return false,
        }
        self.state = State::Running;
        self.rev += 1;
        if !self.tell(&ToWorker::Return(serde_json::Value::String(answer))) {
            self.lost();
        }
        true
    }

    /// It runs on after the user's word.
    pub(crate) fn resume(&mut self) -> Option<Call> {
        let call = self.held.take()?;
        self.asking = None;
        self.state = State::Running;
        self.rev += 1;
        Some(call)
    }
}

/// For the tests of a frontend.
#[cfg(any(test, feature = "test-hooks"))]
#[doc(hidden)]
impl Run {
    /// A run of the script at `rel` that printed `text` and stands as `state`, with no
    /// runner behind it.
    pub fn stand_in(rel: PathBuf, text: &str, state: State) -> Run {
        let mut run = Run::failed(rel, String::new());
        (run.raw, run.shown, run.state) = (text.to_string(), text.len(), state);
        run
    }
}

impl Drop for Run {
    fn drop(&mut self) {
        // (no script outlives the app, or the vault it was run in)
        if let Some(c) = self.child.take() {
            reap(c);
        }
    }
}

/// End the program `child`, and take note of its end: on a thread of its own, since waiting
/// for a program to be gone can take a moment, and the caller draws the app.
fn reap(mut child: Child) {
    let _ = child.kill();
    let waited = std::thread::Builder::new()
        .name("notes-script-end".into())
        .spawn(move || {
            let _ = child.wait();
        });
    // (no thread to be had: the system takes note of it when the app ends)
    let _ = waited;
}

/// The exit code of a runner that ended because its script took more memory than allowed
/// (`monty_types::OOM_EXIT_CODE`; the runner is told by its allocator).
pub const OOM_EXIT: i32 = 65;

/// The runs, one for each script that was run: the last one of it.
#[derive(Default)]
pub struct Runs {
    runs: Vec<Run>,
}

impl Runs {
    pub fn get(&self, rel: &Path) -> Option<&Run> {
        self.runs.iter().find(|r| r.rel == rel)
    }
    pub fn get_mut(&mut self, rel: &Path) -> Option<&mut Run> {
        self.runs.iter_mut().find(|r| r.rel == rel)
    }
    pub fn iter(&self) -> impl Iterator<Item = &Run> {
        self.runs.iter()
    }
    pub(crate) fn iter_mut(&mut self) -> impl Iterator<Item = &mut Run> {
        self.runs.iter_mut()
    }
    /// A script still runs.
    pub fn any_active(&self) -> bool {
        self.runs.iter().any(Run::active)
    }
    /// `run` takes the place of the last run of its script (which is ended, where it still ran).
    pub fn put(&mut self, run: Run) {
        self.runs.retain(|r| r.rel != run.rel);
        self.runs.push(run);
    }
    /// The run of `rel` is taken out: it is ended where it still ran, and nothing is kept of it.
    pub fn take(&mut self, rel: &Path) -> Option<Run> {
        let at = self.runs.iter().position(|r| r.rel == rel)?;
        Some(self.runs.remove(at))
    }
    /// Nothing is kept of any run: another vault is opened.
    pub fn clear(&mut self) {
        self.runs.clear();
    }
    /// The runs follow their scripts where those moved.
    pub fn moved(&mut self, remap: &dyn Fn(&Path) -> Option<PathBuf>) {
        for r in &mut self.runs {
            if let Some(n) = remap(&r.rel) {
                r.rel = n;
            }
            if let Some(n) = r.active.as_deref().and_then(remap) {
                r.active = Some(n);
            }
        }
    }
}

/// Where the program that runs scripts is: next to the program that asks (as it is
/// installed and built), under its name with what the system adds to it.
pub fn worker_path() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    let name = format!("{WORKER}{}", std::env::consts::EXE_SUFFIX);
    // (a test or an example is built one folder below the programs)
    [dir.join(&name), dir.parent()?.join(&name)]
        .into_iter()
        .find(|p| p.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The frame never waits for the runner (PERFPLAN step 5, D5): with nothing told, `next`
    /// gives nothing while the runner's side is still there (a wait for it would never end
    /// here: nothing is ever sent before it gives); what was told comes in its order; the
    /// runner gone is its end.
    #[test]
    fn next_takes_only_what_was_told() {
        let mut run = Run::failed("s.py".into(), String::new());
        let (tx, rx) = channel();
        run.rx = Some(rx);
        assert!(run.next().is_none());
        for line in ["one", "two"] {
            tx.send(Event::Stderr(line.into())).unwrap();
        }
        assert!(matches!(run.next(), Some(Event::Stderr(l)) if l == "one"));
        assert!(matches!(run.next(), Some(Event::Stderr(l)) if l == "two"));
        assert!(run.next().is_none());
        drop(tx);
        assert!(matches!(run.next(), Some(Event::Eof)));
    }
}
