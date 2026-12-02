//! The agent of a vault: a model at an endpoint the user configured (`config`), asked in
//! sessions (`Session`), which works on the vault with a few tools (`tools`).
//!
//! It is built like `notes-script`: on the public interface of the core
//! (`notes_core::app::Core`), installed into it by a frontend (`install`), and let work once
//! a frame (`notes_core::agent::Host`). A turn runs on a thread of its own (`turn`), which
//! talks to the endpoint through rig over the HTTP client the build has (`http`), and
//! reaches the vault only by asking here: a tool call is answered in `Agent::pump`, on the
//! thread the core lives on, as a command of the user's is.
//!
//! A frontend draws a `Session` and turns keys into calls of `Agent`. It sees nothing of
//! rig: those types stay in `provider` and `turn`.
//!
//! Nothing of a vault is sent anywhere before the user sends a message, and nothing at all
//! while no endpoint is configured. And nothing here waits for the endpoint on the thread
//! of the app: one that is slow, down or not there makes the agent say so and take no
//! message (`Agent::available`), and leaves the rest of the app as it is.
use notes_core::app::Core;
use notes_core::i18n::tr;
use notes_core::vault::{Docs, Effect};
use rig_core::completion::Message;
use serde_json::{Map, Value};
use std::any::Any;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, Instant};

pub mod config;
mod http;
pub mod key;
mod provider;
#[cfg(any(test, feature = "test-hooks"))]
#[doc(hidden)]
pub mod stub;
pub mod tools;
mod turn;

pub use config::{DEFAULT_CONTEXT, Effort, Endpoint, Kind};
pub use provider::ModelInfo;
pub use turn::{MAX_ROUNDS, Usage};

/// How a session stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    /// nothing runs: a message can be sent
    Idle,
    /// the model is asked, answers, or waits for a tool
    Running,
    /// the user stopped the last turn; what was streamed of it stays
    Stopped,
    /// the last turn could not go on: why
    Failed(String),
}

/// A tool the model called, as it is shown.
#[derive(Clone, Debug, PartialEq)]
pub struct ToolUse {
    pub name: String,
    pub args: Map<String, Value>,
    /// what it gave, or what it refused with; none while it is answered
    pub result: Option<Result<String, String>>,
}

impl ToolUse {
    /// One line that says what it does: `read Projects/Plan.md`.
    pub fn summary(&self) -> String {
        tools::summary(&self.name, &self.args)
    }
}

/// One piece of a session, in the order they came.
#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    /// what the user sent
    User(String),
    /// what the model thought, where the endpoint sends that
    Thinking(String),
    /// what the model answered, as Markdown; it grows while it is streamed
    Text(String),
    Tool(ToolUse),
}

/// A conversation with the model: what a frontend draws.
pub struct Session {
    pub items: Vec<Item>,
    pub state: State,
    /// counted with every change of what is shown of it
    pub rev: u64,
    /// what the last request took, as far as the endpoint told
    pub usage: Usage,
    /// the conversation as the model is sent it
    history: Vec<Message>,
    /// what the model answered in the request that runs, which `history` holds only once
    /// that is answered whole
    partial: String,
}

impl Default for Session {
    fn default() -> Session {
        Session { items: vec![], state: State::Idle, rev: 0, usage: Usage::default(), history: vec![], partial: String::new() }
    }
}

impl Session {
    /// The model answered, or thought, `text` more.
    fn grow(&mut self, text: String, thinking: bool) {
        match (self.items.last_mut(), thinking) {
            (Some(Item::Text(t)), false) | (Some(Item::Thinking(t)), true) => t.push_str(&text),
            (_, false) => self.items.push(Item::Text(text)),
            (_, true) => self.items.push(Item::Thinking(text)),
        }
        self.rev += 1;
    }

    /// The turn is over as `state` says. Of a request that was not answered whole, the
    /// conversation keeps what the user saw of its answer.
    fn end(&mut self, state: State) {
        let seen = std::mem::take(&mut self.partial);
        if !seen.trim().is_empty() {
            self.history.push(Message::assistant(seen));
        }
        self.state = state;
        self.rev += 1;
    }
}

/// How the list of an endpoint's models stands (`Agent::list_models`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Models {
    /// not asked
    #[default]
    None,
    /// asked, not answered yet
    Asking,
    /// what the endpoint offers, in its order
    Listed(Vec<ModelInfo>),
    /// why it gave no list
    Failed(String),
}

/// Whether the endpoint can be reached, as far as is known. An endpoint that answers with an
/// error (a key it refuses, a model it does not know) is reached: that is told where it
/// happens, and the agent stays usable.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Reach {
    /// not asked since it was configured
    #[default]
    Unknown,
    /// asked, not answered yet (`Agent::check`)
    Checking,
    Reachable,
    /// no answer came from it: why. The agent takes no message meanwhile, and looks again
    /// by itself (`RETRY`).
    Unreachable(String),
}

/// How long the agent waits before it looks again for an endpoint that did not answer.
pub const RETRY: Duration = Duration::from_secs(15);

/// Something asked of the endpoint beside a turn: its answer, and the connections it is
/// asked over, which are closed where nobody waits for it any more.
struct Asked<T> {
    rx: Receiver<T>,
    http: http::Ureq,
}

impl<T: Send + 'static> Asked<T> {
    /// Ask on a thread of its own, which wakes the frontend with the answer.
    fn ask<F>(work: impl FnOnce(http::Ureq) -> F + Send + 'static, wake: fn()) -> Asked<T>
    where
        F: Future<Output = T>,
    {
        let (tx, rx) = channel();
        let http = http::Ureq::new();
        let worker = http.clone();
        // (a thread that could not be started leaves the sender dropped: `taken` tells)
        let _ = std::thread::Builder::new().name("notes-agent-ask".into()).spawn(move || {
            let _ = tx.send(futures::executor::block_on(work(worker)));
            wake();
        });
        Asked { rx, http }
    }

    /// The answer, once it is there; none where there will be none.
    fn taken(&self) -> Option<Option<T>> {
        match self.rx.try_recv() {
            Ok(answer) => Some(Some(answer)),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(None),
        }
    }
}

impl<T> Drop for Asked<T> {
    fn drop(&mut self) {
        self.http.stop();
    }
}

type Listed = Result<Vec<ModelInfo>, provider::Failure>;

/// The agent of the open vault: what a core holds as its `notes_core::agent::Host`.
///
/// Nothing it does waits for the endpoint on the thread it is called on: a turn, a list of
/// models and a look whether the endpoint is there each run on a thread of their own, and
/// are taken in by `pump`. An endpoint that cannot be reached makes the agent read-only
/// (`available`), and nothing else of the app waits for it.
#[derive(Default)]
pub struct Agent {
    /// the endpoint it talks to, and the key it does so with; set by the frontend from the
    /// settings (`configure`)
    endpoint: Endpoint,
    key: String,
    pub session: Session,
    turn: Option<turn::Turn>,
    /// the models of an endpoint, as last asked for
    pub models: Models,
    listing: Option<Asked<Listed>>,
    /// whether the endpoint can be reached
    pub reach: Reach,
    /// a look whether it can (`check`), and when the next one is due while it cannot
    probe: Option<Asked<Listed>>,
    probe_at: Option<Instant>,
}

impl Agent {
    /// It talks to `endpoint` with `key` from the next message on. A turn that runs goes on
    /// with what it was started with. Whether another endpoint can be reached is not known.
    pub fn configure(&mut self, endpoint: Endpoint, key: String) {
        if (&self.endpoint, &self.key) != (&endpoint, &key) {
            (self.reach, self.probe, self.probe_at) = (Reach::Unknown, None, None);
        }
        (self.endpoint, self.key) = (endpoint, key);
    }

    pub fn endpoint(&self) -> &Endpoint {
        &self.endpoint
    }

    /// There is an endpoint to talk to: the agent is shown.
    pub fn configured(&self) -> bool {
        self.endpoint.configured()
    }

    /// A message can be sent, as far as the endpoint goes: there is one, and it is not
    /// known to be out of reach. Where this is false the session is shown and nothing is
    /// typed into it (`notice` says why).
    pub fn available(&self) -> bool {
        self.configured() && !matches!(self.reach, Reach::Unreachable(_))
    }

    /// What the panel says in place of its input field while the agent takes no message.
    pub fn notice(&self) -> Option<String> {
        match &self.reach {
            _ if !self.configured() => Some(tr("The agent is not set up: give it an endpoint in the settings.").to_string()),
            Reach::Unreachable(why) => Some(format!("{}\n{why}", tr("The agent is not available: its endpoint does not answer. It is looked for again every few seconds."))),
            _ => None,
        }
    }

    /// A turn runs.
    pub fn running(&self) -> bool {
        self.turn.is_some()
    }

    /// The user sends `text`: the model is asked to go on from it. False where nothing was
    /// sent: no endpoint or one out of reach (`available`), an empty message, or a turn
    /// that still runs. `wake` wakes the frontend from the worker thread.
    pub fn send(&mut self, text: &str, wake: fn()) -> bool {
        let text = text.trim();
        if text.is_empty() || self.running() || !self.available() {
            return false;
        }
        let s = &mut self.session;
        s.items.push(Item::User(text.to_string()));
        s.history.push(Message::user(text));
        s.state = State::Running;
        s.rev += 1;
        self.turn = Some(turn::Turn::start(&self.endpoint, &self.key, s.history.clone(), wake));
        true
    }

    /// The user stops the turn that runs: at once, and what was streamed of it stays.
    pub fn stop(&mut self) {
        if self.turn.take().is_some() {
            self.session.end(State::Stopped);
        }
    }

    /// A new session: the turn that runs is ended, and nothing is kept of the last one.
    pub fn new_session(&mut self) {
        self.turn = None;
        self.session = Session { rev: self.session.rev + 1, ..Session::default() };
    }

    /// Ask `endpoint` now for the models it offers, with `key`: what stands in the fields of
    /// the settings at this moment, saved or not. The answer is `models`, taken in by the
    /// next `pump` after `wake`. A list that is still asked for is let go.
    pub fn list_models(&mut self, endpoint: Endpoint, key: String, wake: fn()) {
        self.models = Models::Asking;
        self.listing = Some(Asked::ask(move |http| async move { provider::list(&endpoint, &key, http).await }, wake));
    }

    /// The list of models is not shown any more: one that is asked for is let go.
    pub fn close_models(&mut self) {
        (self.models, self.listing) = (Models::None, None);
    }

    /// Look whether the endpoint can be reached (`reach`), without waiting for it: when the
    /// panel is opened, and by itself while it cannot (`RETRY`). It is asked for its list of
    /// models: nothing of the vault is sent.
    pub fn check(&mut self, wake: fn()) {
        if !self.configured() || self.probe.is_some() {
            return;
        }
        // (while it is known to be out of reach, the panel goes on saying so)
        if !matches!(self.reach, Reach::Unreachable(_)) {
            self.reach = Reach::Checking;
        }
        let (endpoint, key) = (self.endpoint.clone(), self.key.clone());
        self.probe = Some(Asked::ask(move |http| async move { provider::list(&endpoint, &key, http).await }, wake));
    }

    /// No answer came from the endpoint: `why`. It is looked for again after `RETRY`.
    fn lost(&mut self, why: String, now: Instant) {
        (self.reach, self.probe_at) = (Reach::Unreachable(why), Some(now + RETRY));
    }

    /// Take in what was answered since the last look, answer the tools the model called,
    /// and look again for an endpoint that was out of reach, where that is due.
    fn take_in(&mut self, core: &Core, now: Instant, docs: &dyn Docs, out: &mut Vec<Effect>) {
        if let Some(listed) = self.listing.as_ref().and_then(Asked::taken) {
            self.listing = None;
            // (what was asked may be another endpoint than the agent's — the fields of the
            // settings as they stand — so this says nothing of `reach`)
            self.models = match listed {
                Some(Ok(models)) => Models::Listed(models),
                Some(Err(f)) => Models::Failed(f.why),
                None => Models::Failed(tr("The request could not be started.").to_string()),
            };
        }
        if let Some(probed) = self.probe.as_ref().and_then(Asked::taken) {
            self.probe = None;
            match probed {
                Some(Err(f)) if f.unreachable => self.lost(f.why, now),
                // (an answer, also one that is an error: it is there)
                _ => (self.reach, self.probe_at) = (Reach::Reachable, None),
            }
        }
        while let Some(up) = self.turn.as_ref().and_then(turn::Turn::next) {
            self.take(up, core, now, docs);
        }
        if matches!(self.reach, Reach::Unreachable(_)) && self.probe.is_none() {
            if self.probe_at.is_none_or(|due| due <= now) {
                self.check(core.wake);
                self.probe_at = Some(now + RETRY);
            }
            // (the frontend looks in again when the next look is due)
            out.push(Effect::WakeAfter(self.probe_at.map_or(RETRY, |at| at.saturating_duration_since(now))));
        }
    }

    fn take(&mut self, up: turn::Up, core: &Core, now: Instant, docs: &dyn Docs) {
        let s = &mut self.session;
        match up {
            turn::Up::Text(text) => {
                s.partial.push_str(&text);
                s.grow(text, false);
            }
            turn::Up::Thinking(text) => s.grow(text, true),
            turn::Up::Call { name, args } => {
                let result = tools::run(core, docs, &name, &args);
                if let Some(turn) = &self.turn {
                    turn.answer(result.clone());
                }
                s.items.push(Item::Tool(ToolUse { name, args, result: Some(result) }));
                s.rev += 1;
            }
            turn::Up::Step { messages, usage } => {
                s.history.extend(messages);
                s.partial.clear();
                s.usage = usage;
                s.rev += 1;
                self.reach = Reach::Reachable;
            }
            turn::Up::Done => {
                self.turn = None;
                s.end(State::Idle);
            }
            turn::Up::Failed(f) => {
                self.turn = None;
                let why = if f.why.is_empty() { tr("The endpoint did not answer.").to_string() } else { f.why };
                s.end(State::Failed(why.clone()));
                if f.unreachable {
                    self.lost(why, now);
                }
            }
        }
    }
}

impl notes_core::agent::Host for Agent {
    fn pump(&mut self, core: &mut Core, now: Instant, docs: &mut dyn Docs, out: &mut Vec<Effect>) {
        self.take_in(core, now, docs, out);
    }

    fn clear(&mut self) {
        self.new_session();
        self.close_models();
    }
}

/// `core` has an agent from now on: an `Agent` of its own, with no endpoint yet (`Agent::configure`).
pub fn install(core: &mut Core) {
    core.agent = Some(Box::new(Agent::default()));
}

/// The agent of `core`, where `install` gave it one.
pub fn agent(core: &Core) -> Option<&Agent> {
    let host: &dyn Any = core.agent.as_deref()?;
    host.downcast_ref()
}

/// As `agent`, to tell it something: a message, an endpoint.
pub fn agent_mut(core: &mut Core) -> Option<&mut Agent> {
    let host: &mut dyn Any = core.agent.as_deref_mut()?;
    host.downcast_mut()
}

#[cfg(test)]
mod tests;
