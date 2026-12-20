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
//! What changes the vault is asked for first (`allow`): the session then holds a question
//! (`Session::asking`), which the user answers (`Agent::decide`). Before code runs
//! (`run_python`), the model is asked in a request of its own, which holds the code and
//! nothing else, what kinds of change the code makes: the user is asked for those kinds,
//! and the sandbox holds the code to them.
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
use notes_script::{Gate, Scripts, Verdict};
use rig_core::completion::Message;
use serde_json::{Map, Value};
use std::any::Any;
use std::path::Path;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, Instant};

pub mod allow;
pub mod config;
mod http;
/// Where the API key is kept: the store of the app's secrets (`notes_core::secrets`),
/// under the account `key::AGENT_KEY`.
pub use notes_core::secrets as key;
pub mod message;
pub mod opencode;
mod provider;
pub mod skills;
pub mod store;
#[cfg(any(test, feature = "test-hooks"))]
#[doc(hidden)]
pub mod stub;
pub mod tools;
mod turn;

pub use allow::{Answer, Change};
pub use config::{COMPACT_AT, DEFAULT_CONTEXT, Effort, Endpoint, Kind};
pub use notes_script::Question;
pub use provider::ModelInfo;
pub use turn::{MAX_ROUNDS, Usage};

/// The note at the top of a vault that holds the user's instructions for the agent: what it
/// says is told to the model at the start of every turn.
pub const AGENTS_MD: &str = "AGENTS.md";

/// How long a turn may take, the time it waits for the user not counted: a model that goes
/// on calling tools without an end is stopped by this, or by `MAX_ROUNDS`, whichever is first.
pub const MAX_TURN: Duration = Duration::from_secs(30 * 60);

/// How a session stands.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum State {
    /// nothing runs: a message can be sent
    #[default]
    Idle,
    /// the model is asked, answers, or waits for a tool
    Running,
    /// the user stopped the last turn; what was streamed of it stays
    Stopped,
    /// the last turn could not go on: why
    Failed(String),
}

/// Why a picture of a page that was asked for is not given: the model of the endpoint is
/// not set to read pictures (`Endpoint::vision`).
const NO_VISION: &str =
    "the model is not set to read pictures (Settings → AI agent → The model reads pictures).";

/// A tool the model called, as it is shown.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ToolUse {
    pub name: String,
    pub args: Map<String, Value>,
    /// what it gave, or what it refused with; none while it runs, or waits for the user
    pub result: Option<Result<String, String>>,
    /// the picture of a web page it gave the model, as a file of the session's own (its
    /// name: `Agent::shot`), where one was given and could be kept
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shot: Option<String>,
}

impl ToolUse {
    /// One line that says what it does: `read Projects/Plan.md`.
    pub fn summary(&self) -> String {
        tools::summary(&self.name, &self.args)
    }
}

/// One piece of a session, in the order they came.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Item {
    /// what the user sent
    User(String),
    /// what the model thought, where the endpoint sends that
    Thinking(String),
    /// what the model answered, as Markdown; it grows while it is streamed
    Text(String),
    Tool(ToolUse),
    /// what the app says in the session, as Markdown: the answer to a command of the input
    /// field. The model is not sent it.
    Note(String),
}

/// What the agent asks the user before it changes the vault (`Agent::decide`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asking {
    /// the kinds of change: what an answer for more than this once allows
    pub kinds: Vec<Change>,
    /// what it wants to do, in a line
    pub what: String,
    /// the change itself: the lines that go and come, or the code that would run
    pub detail: String,
    /// the most lasting answer there is to it (`offers`): `Answer::AllowAlways` for most;
    /// for a session at most what talks to a git remote; this once alone the giving up
    /// of a merge
    pub most: Answer,
}

impl Asking {
    /// A question for the changes `kinds`: what is wanted (`what`, a line) and the change
    /// itself (`detail`), each as the user can see it for what it is — what the model or
    /// the repository chose of it (a path, a message, code, the lines of a file) with
    /// every character written out that would not be seen (`visible_text`: line breaks
    /// and tabs stay).
    fn of(kinds: Vec<Change>, what: String, detail: String, most: Answer) -> Asking {
        Asking {
            kinds,
            what: notes_core::i18n::visible(&what),
            detail: notes_core::i18n::visible_text(&detail),
            most,
        }
    }

    /// The answers there are, from the least to the most lasting.
    pub const ANSWERS: [Answer; 4] = [
        Answer::Reject,
        Answer::Allow,
        Answer::AllowSession,
        Answer::AllowAlways,
    ];

    /// Whether `answer` is one the user is offered for this.
    pub fn offers(&self, answer: Answer) -> bool {
        let rank = |of: Answer| Self::ANSWERS.iter().position(|a| *a == of);
        rank(answer) <= rank(self.most)
    }
}

/// A conversation with the model: what a frontend draws.
#[derive(Default)]
pub struct Session {
    /// the name it is kept under (`store`); empty before its first message
    pub id: String,
    /// what it is called in the list of sessions: the start of its first message, or what
    /// the user called it
    pub title: String,
    pub items: Vec<Item>,
    pub state: State,
    /// counted with every change of what is shown of it
    pub rev: u64,
    /// what the last request took, as far as the endpoint told
    pub usage: Usage,
    /// the turn waits for the user's word on this change (`Agent::decide`)
    pub asking: Option<Asking>,
    /// the turn waits for the user's answer to what its Python asks (`vault.ask`,
    /// `vault.pick`; `Agent::answer`)
    pub input: Option<Question>,
    /// the messages the user sent while a turn ran: each is sent when the turn before it is
    /// over, in this order
    pub queued: Vec<String>,
    /// the endpoint is too busy, and is asked again shortly: said in the session meanwhile
    pub waiting: Option<String>,
    /// about how many tokens of the model's context the conversation fills: what the
    /// endpoint counted at its last answer, and an estimate of what was added since (and of
    /// all of it, where the endpoint counts nothing)
    pub context: u64,
    /// the vault it is of: where it is kept by
    vault: Option<PathBuf>,
    /// the conversation as the model is sent it
    history: Vec<Message>,
    /// where each message of the user begins: its place in `items`, and how long `history`
    /// was before it. What a message is sent again from (`Agent::resend`).
    marks: Vec<(usize, usize)>,
    /// what was said before the turns `history` holds, where older ones were summarised
    /// (`Agent::compact`), and the place in `items` up to which that is
    summary: Option<String>,
    summarised: usize,
    /// what the model answered in the request that runs, which `history` holds only once
    /// that is answered whole
    partial: String,
}

impl Session {
    /// The model answered, or thought, `text` more.
    fn grow(&mut self, text: String, thinking: bool) {
        self.waiting = None;
        match (self.items.last_mut(), thinking) {
            (Some(Item::Text(t)), false) | (Some(Item::Thinking(t)), true) => t.push_str(&text),
            (_, false) => self.items.push(Item::Text(text)),
            (_, true) => self.items.push(Item::Thinking(text)),
        }
        self.rev += 1;
    }

    /// The turn is over as `state` says. Of a request that was not answered whole, the
    /// conversation keeps what the user saw of its answer; a tool that was not answered
    /// is shown as that.
    fn end(&mut self, state: State) {
        let seen = std::mem::take(&mut self.partial);
        if !seen.trim().is_empty() {
            self.history.push(Message::assistant(seen));
        }
        for item in &mut self.items {
            if let Item::Tool(ToolUse {
                result: result @ None,
                ..
            }) = item
            {
                *result = Some(Err(tr("Not done: the turn ended first.").to_string()));
            }
        }
        (self.asking, self.input, self.waiting) = (None, None, None);
        self.state = state;
        self.rev += 1;
    }

    /// The tool that waits for its answer has it.
    fn answered(&mut self, given: Result<String, String>, shot: Option<String>) {
        if let Some(Item::Tool(tool)) = self
            .items
            .iter_mut()
            .rev()
            .find(|i| matches!(i, Item::Tool(ToolUse { result: None, .. })))
        {
            (tool.result, tool.shot) = (Some(given), shot);
        }
        (self.asking, self.input) = (None, None);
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

/// How often what is always allowed is read again while the settings show it.
const LOOK: Duration = Duration::from_secs(1);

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
        let _ = std::thread::Builder::new()
            .name("notes-agent-ask".into())
            .spawn(move || {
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

/// How a test of the connection stands (`Agent::test`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Tested {
    /// not asked
    #[default]
    None,
    /// asked, not answered yet
    Asking,
    /// it works: what was found
    Works(String),
    /// it does not: why
    Failed(String),
}

/// What of the vault the model is told at the start of a turn, for the panel to show.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Loaded {
    /// the vault has an `AGENTS.md` with something in it
    pub agents_md: bool,
    /// the skills there are: the vault's own, and the app's
    pub skills: Vec<skills::Listed>,
}

/// Where the API key is, as the settings say it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeyState {
    /// it is being read from the system's password store
    Reading,
    /// read: whether there is one, and where it is kept
    Read { set: bool, place: key::Place },
    /// the password store could not be asked: why. There is no key to send.
    Unavailable(String),
}

/// The older turns of the session are being summarised (`Agent::compact`).
struct Compacting {
    asked: Asked<Result<String, provider::Failure>>,
    /// the message that is sent once that is done: the one that found the context full
    then: Option<String>,
    /// the place in the session up to which it is summarised: where the note of it goes
    at: usize,
}

/// How long the title a session is given from its first message is at most.
const TITLE: usize = 60;

/// What the tool that is being answered waits for.
enum Pending {
    /// the user's word on this edit
    Edit(tools::Edit),
    /// the end of this code, which runs under the name `key` (`notes_script::run_of`)
    Python { key: PathBuf, code: String },
    /// git's word on whether this edit's file is one a tool may settle, where a merge
    /// goes on (`notes_core::git::Query::Settleable`), under this ticket
    EditCheck {
        edit: tools::Edit,
        ticket: u64,
        asked: bool,
    },
    /// the user's word on this edit, of which git could not say whether its file is in
    /// conflict (`Agent::unsure`): asked whatever is allowed, for this once
    EditUnsure(tools::Edit),
    /// what git's worker reads of the repository, under this ticket
    /// (`notes_core::git::Host::read`)
    GitRead { ticket: u64 },
    /// what this would be, as the user is asked for it, told by git's worker under this
    /// ticket: where a fetch, a pull or a push would go (`notes_core::git::Host::plan`),
    /// what a commit would be (`notes_core::git::Query::Commit`)
    GitPlan {
        change: tools::GitChange,
        ticket: u64,
    },
    /// the user's word on this change of the repository; `plan`: where it goes, as they
    /// are shown it — it is done as that, or not at all. `bound`: where the repository
    /// stood when they were asked, as git's worker read it — a commit, a file marked, a
    /// merge given up is done only where it stands so still.
    // ponytail: the question stays while the repository changes under it; the yes is
    // refused by git's worker then (`bound`)
    GitAsk {
        change: tools::GitChange,
        plan: Option<u64>,
        bound: Option<notes_core::git::Standing>,
    },
    /// what becomes of the thing git was asked to do, by its number
    /// (`notes_core::git::Host::op`): its end is waited for, and nobody else's
    Git { op: u64 },
    /// the user's word on loading this page of the web
    WebAsk(tools::WebCall),
    /// the page the web's host loads under this ticket (`notes_core::web::Host::ask`)
    Web { ticket: u64, call: tools::WebCall },
    /// the lines of the query `q` (lower case), searched on a thread of its own in the notes
    /// as they were in the state `made` (`Agent::search`): what it found, and the answer
    Search {
        made: notes_core::vault::Made,
        q: String,
        found: Receiver<(notes_core::vault::SearchLines, String)>,
    },
}

/// Another of the tools the model called may be answered in this frame (`Agent::take_in`):
/// `called` are, since `start`; a frame answers at most `TOOLS_PER_FRAME` (a test sets
/// another number, `test_hooks::TOOLS_PER_TICK`) and spends about 4 ms on them.
fn tools_within(called: usize, start: Instant) -> bool {
    #[cfg(any(test, feature = "test-hooks"))]
    let most = notes_core::test_hooks::TOOLS_PER_TICK
        .get()
        .unwrap_or(TOOLS_PER_FRAME);
    #[cfg(not(any(test, feature = "test-hooks")))]
    let most = TOOLS_PER_FRAME;
    called < most && start.elapsed() < Duration::from_millis(4)
}

/// How many of the tools the model called a frame answers at most (`tools_within`).
const TOOLS_PER_FRAME: usize = 4;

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
    /// when the turn is stopped for taking too long (`MAX_TURN`); none while it waits for
    /// the user, and before its first frame
    turn_until: Option<Instant>,
    /// the models of an endpoint, as last asked for
    pub models: Models,
    listing: Option<Asked<Listed>>,
    /// whether the endpoint can be reached
    pub reach: Reach,
    /// a look whether it can (`check`), and when the next one is due while it cannot
    probe: Option<Asked<Listed>>,
    probe_at: Option<Instant>,
    /// the model asked in this session, where it is another than the endpoint's
    model: Option<String>,
    /// where the key is; none before the settings were taken (`setup`)
    pub key_state: Option<KeyState>,
    key_load: Option<Receiver<Result<key::Loaded, key::Unavailable>>>,
    /// a test of the connection, as last asked for
    pub tested: Tested,
    testing: Option<Asked<Result<String, provider::Failure>>>,
    /// the messages that wait for the turn that runs to end, as the model is sent them
    /// (`Session::queued` shows them)
    queue: Vec<String>,
    /// the session has changes its file does not hold yet (`persist`)
    unsaved: bool,
    /// what is to be told to the user with the next frame (`lost`)
    told: Vec<String>,
    /// something could not be kept, which the user was told: when it is tried again
    keep_at: Option<Instant>,
    /// what is always allowed is read again no sooner, while something shows it (`take_in`)
    allowed_at: Option<Instant>,
    /// the session a vault opens with is brought back with the next frame (`setup`, `clear`)
    restore: bool,
    compacting: Option<Compacting>,
    /// what was asked of the model once, beside the session (`Host::ask_once`), each under
    /// its ticket until its answer is taken or it is wanted no more
    once: Vec<(u64, Asked<Result<String, provider::Failure>>)>,
    /// the ticket of the next of those
    tickets: u64,
    /// what it may change without asking
    pub allowed: allow::Allowed,
    pending: Option<Pending>,
    /// code of a turn that is over, which may still run: ended with the next frame
    orphans: Vec<PathBuf>,
    /// what a turn that is over asked git to read: wanted no more, said with the next frame
    unread: Vec<u64>,
    /// the notes as its last search of the turn read them (`Vault::texts`): the next copies
    /// only those changed since
    texts: Option<notes_core::vault::Texts>,
    /// the same of the pages it asked the web's host for
    unloaded: Vec<u64>,
    /// the page of the web loaded last in the session, under the address it was asked
    /// by: `web_fetch` reads on in it with an `offset`, without loading it again
    web_page: Option<(String, notes_core::web::Page)>,
    /// how many pieces of code it ran: each under a name of its own
    codes: u64,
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

    /// The model this session asks: the endpoint's, or the one picked for the session.
    pub fn model(&self) -> &str {
        self.model.as_deref().unwrap_or(&self.endpoint.model)
    }

    /// The endpoint as this session asks it.
    fn asked_endpoint(&self) -> Endpoint {
        Endpoint {
            model: self.model().to_string(),
            ..self.endpoint.clone()
        }
    }

    /// What of the vault `core` has open the model is told at the start of a turn.
    pub fn loaded(&self, core: &Core) -> Loaded {
        Loaded {
            agents_md: core
                .vault
                .note(Path::new(AGENTS_MD))
                .is_some_and(|n| !n.text.trim().is_empty()),
            skills: skills::all(core),
        }
    }

    /// There is an endpoint to talk to: the agent is shown.
    pub fn configured(&self) -> bool {
        self.endpoint.configured()
    }

    /// A message can be sent, as far as the endpoint goes: there is one, and it is not
    /// known to be out of reach. Where this is false the session is shown and nothing is
    /// typed into it (`notice` says why).
    pub fn available(&self) -> bool {
        self.configured() && !matches!(self.reach, Reach::Unreachable(_)) && self.key_load.is_none()
    }

    /// What the panel says in place of its input field while the agent takes no message.
    pub fn notice(&self) -> Option<String> {
        match &self.reach {
            _ if !self.configured() => Some(
                tr("The agent is not set up: give it an endpoint in the settings.").to_string(),
            ),
            _ if self.key_load.is_some() => Some(
                tr("The agent is getting ready: its key is read from the password store.")
                    .to_string(),
            ),
            Reach::Unreachable(why) => Some(format!(
                "{}\n{why}",
                tr(
                    "The agent is not available: its endpoint does not answer. It is looked for again every few seconds."
                )
            )),
            _ => None,
        }
    }

    /// A turn runs, or the session is being summarised for the turn to come.
    pub fn running(&self) -> bool {
        self.turn.is_some() || self.compacting.is_some()
    }

    /// About how many tokens of the model's context the conversation fills
    /// (`Session::context`).
    pub fn context_used(&self) -> u64 {
        self.session.context
    }

    /// With `more` tokens added, the conversation fills so much of the model's context that
    /// its older turns are summarised first (`Endpoint::compact_at`).
    fn full_with(&self, more: u64) -> bool {
        self.session.context + more >= self.endpoint.compact_at()
    }

    /// The conversation fills so much of the model's context that its older turns are
    /// summarised before the next message.
    pub fn full(&self) -> bool {
        self.full_with(0)
    }

    /// The message of the user at place `item` of the session can be sent again
    /// (`resend`): it was sent in this session, after its older turns were last summarised.
    pub fn can_resend(&self, item: usize) -> bool {
        self.session.marks.iter().any(|(at, _)| *at == item)
    }

    /// The user sends `text`: the model is asked to go on from it. False where nothing was
    /// sent: no endpoint or one out of reach (`available`), an empty message, or a turn
    /// that still runs. The model is told what the vault of `core` says of itself
    /// (`turn::preamble`: its `AGENTS.md`, its skills) as it is at this moment.
    pub fn send(&mut self, text: &str, core: &Core) -> bool {
        self.send_with(text, None, None, "", core)
    }

    /// As `send`, with what the user is looking at: the note `note`, the line `line` of it
    /// their cursor is in (from 0), and what is selected in it. The session shows what was
    /// typed; the model is sent that with the note named, the cursor, the selection, and the
    /// files the text mentions under it (`message::compose`). While a turn runs, the message
    /// waits for its end (`Session::queued`).
    pub fn send_with(
        &mut self,
        text: &str,
        note: Option<&Path>,
        line: Option<usize>,
        selection: &str,
        core: &Core,
    ) -> bool {
        let text = text.trim();
        if text.is_empty() || !self.available() {
            return false;
        }
        let composed = message::compose(core, text, note, line, selection);
        if self.running() {
            self.session.queued.push(text.to_string());
            self.queue.push(composed);
            self.session.rev += 1;
            return true;
        }
        self.next_message(text, composed, core);
        true
    }

    /// The message `text` of the user is next: shown in the session, and the model sent
    /// `composed` for it — after a summary of the older turns, where the context is nearly full.
    fn next_message(&mut self, text: &str, composed: String, core: &Core) {
        let full = self.full_with(provider::tokens(&composed));
        let s = &mut self.session;
        if s.id.is_empty() {
            // (kept from its first message on, under the time it began and by how it began)
            s.id = store::new_id();
            let line = text.lines().next().unwrap_or_default();
            s.title = if line.chars().count() > TITLE {
                line.chars().take(TITLE - 1).chain(['…']).collect()
            } else {
                line.to_string()
            };
        }
        s.vault = core.vault.folder().map(Path::to_path_buf);
        s.items.push(Item::User(text.to_string()));
        s.state = State::Running;
        s.rev += 1;
        let at = s.items.len() - 1;
        if full && self.summarise(Some(composed.clone()), at, core.wake) {
            return;
        }
        self.begin(composed, core);
    }

    /// Ask the model to go on from `composed`, the message of the user the session shows last.
    fn begin(&mut self, composed: String, core: &Core) {
        let s = &mut self.session;
        let item = s
            .items
            .iter()
            .rposition(|i| matches!(i, Item::User(_)))
            .unwrap_or(0);
        s.marks.push((item, s.history.len()));
        s.context += provider::tokens(&composed);
        s.history.push(Message::user(composed));
        s.state = State::Running;
        let history = s.history.clone();
        self.turn = Some(turn::Turn::start(
            &self.asked_endpoint(),
            &self.key,
            history,
            turn::preamble(core),
            (turn::in_repository(core), turn::web_on(core)),
            core.wake,
        ));
        (self.turn_until, self.unsaved) = (None, true);
    }

    /// The message of the user at place `item` of the session is `text`, and is sent again:
    /// what came after it is gone from the session. False where it cannot be (`can_resend`,
    /// and all that keeps `send` from sending).
    pub fn resend(&mut self, item: usize, text: &str, core: &Core) -> bool {
        let Some((_, before)) = self
            .session
            .marks
            .iter()
            .copied()
            .find(|(at, _)| *at == item)
        else {
            return false;
        };
        if text.trim().is_empty() || self.running() || !self.available() {
            return false;
        }
        let s = &mut self.session;
        // (the pictures the tools after it gave go with them)
        if let Some(vault) = s.vault.as_deref() {
            for gone in &s.items[item.min(s.items.len())..] {
                if let Item::Tool(ToolUse {
                    shot: Some(name), ..
                }) = gone
                {
                    store::drop_shot(vault, &s.id, name);
                }
            }
        }
        s.items.truncate(item);
        s.history.truncate(before);
        s.marks.retain(|(at, _)| *at < item);
        s.usage = Usage::default();
        // (what is left of it is counted anew: the endpoint's count was of all of it)
        s.context = provider::size(&s.history);
        self.send(text, core)
    }

    /// Ask again for the answer to the last message of the user.
    pub fn retry(&mut self, core: &Core) -> bool {
        let Some((item, _)) = self.session.marks.last().copied() else {
            return false;
        };
        let Some(Item::User(text)) = self.session.items.get(item).cloned() else {
            return false;
        };
        self.resend(item, &text, core)
    }

    /// Summarise the older turns of the session now, to make room in the model's context:
    /// the model is sent the summary in their place from then on. The session shows all
    /// that was said as before. False where there is nothing to summarise, or a turn runs.
    pub fn compact(&mut self, core: &Core) -> bool {
        !self.running()
            && self.available()
            && self.summarise(None, self.session.items.len(), core.wake)
    }

    /// Start to summarise what the model holds of the session: what was said up to the
    /// place `at` of it. `then` is the message sent once that is done. False where there is
    /// nothing to summarise.
    fn summarise(&mut self, then: Option<String>, at: usize, wake: fn()) -> bool {
        let s = &self.session;
        // (all that was said since the last summary)
        let said = Self::markdown_of(s.items.get(s.summarised..at).unwrap_or_default());
        if said.trim().is_empty() || s.history.len() < 2 {
            return false;
        }
        let transcript = match &s.summary {
            Some(before) => format!(
                "## {}\n\n{before}\n\n{said}",
                tr("Summary of what was said before")
            ),
            None => said,
        };
        let (endpoint, key) = (self.asked_endpoint(), self.key.clone());
        let asked = Asked::ask(
            move |http| async move { provider::summarise(&endpoint, &key, http, &transcript).await },
            wake,
        );
        self.compacting = Some(Compacting { asked, then, at });
        self.session.state = State::Running;
        self.session.rev += 1;
        true
    }

    /// The summary is there (or why there is none): it takes the place of what the model
    /// held of the session up to the place `at`, and the message that waited for it is sent.
    fn summarised(
        &mut self,
        summary: Option<Result<String, provider::Failure>>,
        then: Option<String>,
        at: usize,
        core: &Core,
    ) {
        let s = &mut self.session;
        let at = at.min(s.items.len());
        match summary {
            Some(Ok(summary)) => {
                s.context = provider::tokens(&summary);
                s.history = vec![Message::user(format!(
                    "[What was said so far in this conversation, summarised to save room:]\n\n{summary}"
                ))];
                s.marks.clear();
                (s.summary, s.summarised) = (Some(summary), at + 1);
                s.usage = Usage::default();
                s.items.insert(at, Item::Note(tr("The older turns were summarised to make room. The model goes on from the summary; what was said stays to be read here.").to_string()));
            }
            Some(Err(f)) => s.items.insert(
                at,
                Item::Note(format!(
                    "{} {}",
                    tr("The older turns could not be summarised:"),
                    f.why
                )),
            ),
            None => {}
        }
        s.rev += 1;
        self.unsaved = true;
        match then {
            Some(composed) => self.begin(composed, core),
            None => self.session.state = State::Idle,
        }
    }

    /// The session as its file holds it, and the vault it is of; none before its first
    /// message. While a turn runs, that is the session as it would be were the turn ended
    /// now (`Session::end`): what was shown of an answer that is still coming is in the
    /// conversation the model is sent as well, once, and a tool that is not answered yet
    /// says so — a file is what the app is started from again, and no turn goes on then.
    fn saved(&self) -> Option<(PathBuf, store::Saved)> {
        let s = &self.session;
        let vault = s.vault.clone().filter(|_| !s.id.is_empty())?;
        let (mut items, mut history) = (s.items.clone(), s.history.clone());
        if !s.partial.trim().is_empty() {
            history.push(Message::assistant(s.partial.clone()));
        }
        for item in &mut items {
            if let Item::Tool(ToolUse {
                result: result @ None,
                ..
            }) = item
            {
                *result = Some(Err(tr("Not done: the turn ended first.").to_string()));
            }
        }
        Some((
            vault,
            store::Saved {
                id: s.id.clone(),
                title: s.title.clone(),
                updated: rig_core::now_ms(),
                model: self.model.clone(),
                items,
                history,
                marks: s.marks.clone(),
                usage: s.usage,
                summary: s.summary.clone(),
                context: s.context,
            },
        ))
    }

    /// Keep the session in its file, where it has changes that are not in it yet: they count
    /// as kept only once they are.
    fn persist(&mut self) -> std::io::Result<()> {
        if self.unsaved
            && let Some((vault, saved)) = self.saved()
        {
            store::save(&vault, &saved)?;
        }
        self.unsaved = false;
        Ok(())
    }

    /// The session is left although it could not be kept (`e`): the user is told what is lost.
    fn lost_unkept(&mut self, e: &std::io::Error) {
        self.told.push(tr("The session of the agent could not be kept ({}). What was said in it since it was last kept is lost.").replace("{}", &e.to_string()));
    }

    /// The session there is is left for another (`new_session`, `resume`): its turn is
    /// ended, what waited in it is not sent, and it is kept. One that cannot be kept is not
    /// left, and nothing of it is ended for the try: it is written as it is first, with its
    /// turn running on and its messages waiting, and only where that worked is it ended.
    fn leave(&mut self) -> std::io::Result<()> {
        self.unsaved |= self.running() || !self.queue.is_empty();
        self.persist()?;
        self.stop();
        // (its end could not be written right after the session itself was)
        if let Err(e) = self.persist() {
            self.lost_unkept(&e);
        }
        self.fresh();
        Ok(())
    }

    /// Once a frame: keep what of the session is not kept yet. What cannot be kept is told
    /// once, and tried again every `RETRY` until it is.
    fn keep(&mut self, now: Instant, out: &mut Vec<Effect>) {
        if !self.unsaved || self.keep_at.is_some_and(|at| now < at) {
            return;
        }
        let Err(e) = self.persist() else {
            return self.keep_at = None;
        };
        if self.keep_at.is_none() {
            out.push(Effect::Error { msg: tr("The session of the agent could not be kept ({}). It is tried again every few seconds.").replace("{}", &e.to_string()), file: None });
        }
        self.keep_at = Some(now + RETRY);
        out.push(Effect::WakeAfter(RETRY));
    }

    /// A session of its own takes the place of the one there is, of which nothing goes on:
    /// no message that waited, nothing that was allowed for it, not the model picked for it.
    /// What every way out of a session ends with (`new_session`, `resume`, `delete`, `clear`).
    fn fresh(&mut self) {
        self.session = Session {
            rev: self.session.rev + 1,
            ..Session::default()
        };
        self.queue.clear();
        self.allowed.new_session();
        (self.model, self.unsaved, self.web_page) = (None, false, None);
    }

    /// Go on with the session kept under the name `id` for the vault `core` has open, in
    /// place of the one there is (which is kept). Nothing that was allowed for a session is
    /// allowed in it. False where no such session is kept. Why the one there is could not
    /// be kept, where it could not: then it stays, with all that was said in it.
    pub fn resume(&mut self, id: &str, core: &Core) -> std::io::Result<bool> {
        let Some(vault) = core.vault.folder().map(Path::to_path_buf) else {
            return Ok(false);
        };
        // (the one there is: what is not in its file yet is not given up for its file)
        if !id.is_empty() && id == self.session.id {
            return Ok(true);
        }
        let Some(saved) = store::load(&vault, id) else {
            return Ok(false);
        };
        self.leave()?;
        let summarised = saved
            .items
            .iter()
            .rposition(|i| matches!(i, Item::Note(_)))
            .map_or(0, |i| i + 1);
        self.model = saved.model;
        self.session = Session {
            id: saved.id,
            title: saved.title,
            items: saved.items,
            usage: saved.usage,
            context: saved.context,
            vault: Some(vault),
            history: saved.history,
            marks: saved.marks,
            summarised: if saved.summary.is_some() {
                summarised
            } else {
                0
            },
            summary: saved.summary,
            rev: self.session.rev + 1,
            ..Session::default()
        };
        Ok(true)
    }

    /// The session kept under the name `id` is called `title` from now on.
    pub fn rename(&mut self, id: &str, title: &str, core: &Core) -> std::io::Result<()> {
        if id == self.session.id {
            self.session.title = title.trim().to_string();
            (self.session.rev, self.unsaved) = (self.session.rev + 1, true);
            return self.persist();
        }
        let Some(vault) = core.vault.folder() else {
            return Ok(());
        };
        store::rename(vault, id, title)
    }

    /// The session kept under the name `id` is kept no longer; where it is the one there
    /// is, its turn is ended and a new one takes its place, as with `new_session`: nothing
    /// that was allowed for it is allowed any more, and nothing keeps it again. Why its file
    /// could not be taken away, where it could not: then nothing is changed, and the session
    /// there is stays with all that was said in it.
    pub fn delete(&mut self, id: &str, core: &Core) -> std::io::Result<()> {
        let Some(vault) = core.vault.folder() else {
            return Ok(());
        };
        store::delete(vault, id)?;
        if !id.is_empty() && id == self.session.id {
            self.stop();
            self.fresh();
        }
        Ok(())
    }

    /// The sessions kept for the vault `core` has open, the one added to last first.
    pub fn sessions(&self, core: &Core) -> Vec<store::Listed> {
        core.vault.folder().map(store::list).unwrap_or_default()
    }

    /// The turn that runs is over as `state` says: nothing of it goes on, and code it ran
    /// is ended with the next frame.
    fn end_turn(&mut self, state: State) {
        (self.turn, self.compacting, self.unsaved, self.texts) = (None, None, true, None);
        match self.pending.take() {
            Some(Pending::Python { key, .. }) => self.orphans.push(key),
            Some(
                Pending::GitRead { ticket, .. }
                | Pending::GitPlan { ticket, .. }
                | Pending::EditCheck { ticket, .. }
                | Pending::GitAsk {
                    plan: Some(ticket), ..
                },
            ) => self.unread.push(ticket),
            Some(Pending::Web { ticket, .. }) => self.unloaded.push(ticket),
            // (what git was asked to do is done, or not: its outcome is the panel's to tell)
            _ => {}
        }
        self.session.end(state);
    }

    /// The user stops the turn that runs: at once, and what was streamed of it stays.
    pub fn stop(&mut self) {
        // (and what waited for its end is not sent)
        self.queue.clear();
        if !self.session.queued.is_empty() {
            self.session.queued.clear();
            self.session.rev += 1;
        }
        if self.running() {
            self.end_turn(State::Stopped);
        }
    }

    /// A new session: the turn that runs is ended, the session there is stays kept
    /// (`sessions`), and nothing that was allowed for it is allowed any more. Why the one
    /// there is could not be kept, where it could not: then it stays, with all that was
    /// said in it.
    pub fn new_session(&mut self) -> std::io::Result<()> {
        self.leave()
    }

    /// The session as Markdown: what was said under headings, each tool the model called
    /// as a folded callout with what it gave. None while nothing was said.
    pub fn markdown(&self) -> Option<String> {
        (!self.session.items.is_empty()).then(|| Self::markdown_of(&self.session.items))
    }

    /// `items` of a session as Markdown.
    fn markdown_of(items: &[Item]) -> String {
        let mut text = String::new();
        let mut last = "";
        let mut head = |text: &mut String, who: &'static str| {
            if last != who {
                text.push_str(&format!("## {}\n\n", tr(who)));
                last = who;
            }
        };
        for item in items {
            match item {
                Item::User(said) => {
                    head(&mut text, "You");
                    text.push_str(&format!("{}\n\n", said.trim()));
                }
                Item::Text(said) => {
                    head(&mut text, "Agent");
                    text.push_str(&format!("{}\n\n", said.trim()));
                }
                // (what it thought is not what it said, and what the app said was for the
                // moment: left out of the note)
                Item::Thinking(_) | Item::Note(_) => {}
                Item::Tool(tool) => {
                    head(&mut text, "Agent");
                    text.push_str(&format!("> [!example]- {}\n", tool.summary()));
                    let gave = match &tool.result {
                        Some(Ok(gave)) | Some(Err(gave)) => gave.as_str(),
                        None => "",
                    };
                    for line in gave.lines().take(TRANSCRIPT_LINES) {
                        text.push_str(&format!("> {line}\n"));
                    }
                    if gave.lines().count() > TRANSCRIPT_LINES {
                        text.push_str("> …\n");
                    }
                    text.push('\n');
                }
            }
        }
        text
    }

    /// Ask `endpoint` with `key` to call a tool: the test of the connection the settings
    /// offer, with what stands in their fields at this moment. The answer is `tested`.
    pub fn test(&mut self, endpoint: Endpoint, key: Option<String>, wake: fn()) {
        let key = key.unwrap_or_else(|| self.key.clone());
        self.tested = Tested::Asking;
        self.testing = Some(Asked::ask(
            move |http| async move { provider::test(&endpoint, &key, http).await },
            wake,
        ));
    }

    /// The test is not shown any more: one that is asked for is let go.
    pub fn close_test(&mut self) {
        (self.tested, self.testing) = (Tested::None, None);
    }

    /// Ask `endpoint` now for the models it offers, with `key`: what stands in the fields of
    /// the settings at this moment, saved or not. The answer is `models`, taken in by the
    /// next `pump` after `wake`. A list that is still asked for is let go.
    pub fn list_models(&mut self, endpoint: Endpoint, key: Option<String>, wake: fn()) {
        // (no key typed: the one the agent has)
        let key = key.unwrap_or_else(|| self.key.clone());
        self.models = Models::Asking;
        self.listing = Some(Asked::ask(
            move |http| async move { provider::list(&endpoint, &key, http).await },
            wake,
        ));
    }

    /// Ask the agent's own endpoint for its models: what the picker of the panel lists.
    pub fn list_own_models(&mut self, wake: fn()) {
        self.list_models(self.endpoint.clone(), None, wake);
    }

    /// Something is said in the session that the model did not say and is not sent: the
    /// answer to a command of the input field (`message::Slash::Say`).
    pub fn say(&mut self, text: String) {
        self.session.items.push(Item::Note(text));
        self.session.rev += 1;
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
        self.probe = Some(Asked::ask(
            move |http| async move { provider::list(&endpoint, &key, http).await },
            wake,
        ));
    }

    /// No answer came from the endpoint: `why`. It is looked for again after `RETRY`.
    fn lost(&mut self, why: String, now: Instant) {
        (self.reach, self.probe_at) = (Reach::Unreachable(why), Some(now + RETRY));
    }

    /// The user's word on the change the agent asks for (`Session::asking`): it is made,
    /// this once or with every later one of its kind, or it is not — which the model is
    /// told, and goes on from.
    pub fn decide(
        &mut self,
        core: &mut Core,
        answer: Answer,
        docs: &mut dyn Docs,
        out: &mut Vec<Effect>,
    ) {
        let Some(asking) = self.session.asking.take() else {
            return;
        };
        self.session.rev += 1;
        // (an answer that is not offered for this is the most lasting one that is)
        let answer = if asking.offers(answer) {
            answer
        } else {
            asking.most
        };
        // (what was taken back elsewhere meanwhile is not allowed here either)
        self.allowed.follow(core.vault.folder());
        for kind in asking.kinds {
            match answer {
                Answer::AllowSession => self.allowed.allow_session(kind),
                // (what is never allowed for good — the tools that talk to the remote —
                // is allowed for this session by it)
                Answer::AllowAlways if !kind.lasting() => self.allowed.allow_session(kind),
                Answer::AllowAlways => {
                    // (where it could not be kept, it holds until the app ends, and the user is told)
                    if let Err(e) = self.allowed.set_always(kind, true) {
                        out.push(Effect::Error { msg: tr("What the agent is always allowed could not be saved ({}). It holds until the app is closed.").replace("{}", &e.to_string()), file: None });
                    }
                }
                Answer::Reject | Answer::Allow => {}
            }
        }
        let rejected = || {
            Err("The user did not allow this change. Do not try it again in another way: go on without it, or ask the user what they want instead.".to_string())
        };
        match self.pending.take() {
            Some(Pending::GitAsk { plan, .. }) if answer == Answer::Reject => {
                self.unread.extend(plan);
                self.answer_tool(rejected());
            }
            Some(Pending::Edit(_) | Pending::EditUnsure(_) | Pending::WebAsk(_))
                if answer == Answer::Reject =>
            {
                self.answer_tool(rejected())
            }
            Some(Pending::WebAsk(call)) => self.load(call, core),
            // (it may be a file in conflict: what it holds is kept first, as of one)
            Some(Pending::EditUnsure(edit)) => self.write(core, &edit, true, docs, out),
            Some(Pending::Edit(edit)) => self.apply(core, &edit, true, docs, out),
            Some(Pending::GitAsk {
                change,
                plan,
                bound,
                ..
            }) => self.run_git(&change, plan, bound, core, docs, out),
            Some(
                waiting @ (Pending::GitRead { .. }
                | Pending::GitPlan { .. }
                | Pending::EditCheck { .. }
                | Pending::Git { .. }
                | Pending::Web { .. }
                | Pending::Search { .. }),
            ) => self.pending = Some(waiting),
            Some(Pending::Python { key, code }) => {
                let verdict = match answer {
                    Answer::Reject => Verdict::Reject,
                    Answer::Allow => Verdict::Once,
                    Answer::AllowSession | Answer::AllowAlways => Verdict::Kind,
                };
                with_scripts(core, |scripts, core| {
                    scripts.decide(core, &key, verdict, docs, out)
                });
                self.pending = Some(Pending::Python { key, code });
                self.watch(core);
            }
            None => {}
        }
    }

    /// The user's answer to what the agent's Python asks them (`Session::input`).
    pub fn answer(
        &mut self,
        core: &mut Core,
        answer: String,
        docs: &mut dyn Docs,
        out: &mut Vec<Effect>,
    ) {
        let (Some(_), Some(Pending::Python { key, .. })) =
            (self.session.input.take(), &self.pending)
        else {
            return;
        };
        self.session.rev += 1;
        let key = key.clone();
        with_scripts(core, |scripts, core| {
            notes_core::script::Host::answer(scripts, core, &key, answer, docs, out)
        });
        self.watch(core);
    }

    /// `kind` is always allowed in the vault `core` has open from now on (`on`), or no
    /// longer: what the settings do. Why it could not be kept, where it could not.
    pub fn set_always(&mut self, core: &Core, kind: Change, on: bool) -> std::io::Result<()> {
        self.allowed.follow(core.vault.folder());
        self.allowed.set_always(kind, on)
    }

    /// The session there is could not be kept, and stays for it: said to the user.
    fn not_left(e: &std::io::Error, out: &mut Vec<Effect>) {
        out.push(Effect::Error { msg: tr("The session of the agent could not be kept ({}), so it stays open. Try again once its file can be written.").replace("{}", &e.to_string()), file: None });
    }

    /// The tool the turn waits for gave `given`: the model goes on with that.
    fn answer_tool(&mut self, given: Result<String, String>) {
        self.answer_with_picture(given, None);
    }

    /// The tool the turn waits for gave `given`, and the picture of the web page at the
    /// address `picture` names: the model goes on with both. The picture is kept beside the
    /// session to be shown (`Agent::shot`), as long as the session is.
    fn answer_with_picture(
        &mut self,
        given: Result<String, String>,
        picture: Option<(String, notes_core::web::Picture)>,
    ) {
        let given = given.map(tools::bounded).map_err(tools::bounded);
        let s = &self.session;
        let shot = picture
            .as_ref()
            .and_then(|(_, picture)| store::keep_shot(s.vault.as_deref()?, &s.id, picture).ok());
        if let Some(turn) = &self.turn {
            turn.answer(turn::Given {
                result: given.clone(),
                picture,
            });
        }
        self.pending = None;
        self.session.answered(given, shot);
    }

    /// Where the picture `tool` gave is kept, where it gave one: for a frontend to show.
    pub fn shot(&self, tool: &ToolUse) -> Option<PathBuf> {
        let s = &self.session;
        store::shot(s.vault.as_deref()?, &s.id, tool.shot.as_deref()?)
    }

    /// Make the change `edit`, and tell the model that it is made — where the file is still
    /// what the edit was worked out from, and its save went through. Else the model is told
    /// that, and nothing of what the user was shown is made of another text: it asks anew.
    ///
    /// `asked`: the user allowed it (now, or by what is allowed). Else git is asked first,
    /// and the user after: so that they are asked once, for what git said of the file.
    fn apply(
        &mut self,
        core: &mut Core,
        edit: &tools::Edit,
        asked: bool,
        docs: &mut dyn Docs,
        out: &mut Vec<Effect>,
    ) {
        // In a repository, a file may be one a merge left in conflict that is the user's
        // alone to settle: asked of git's worker for every edit, of the index as it is at
        // this moment — what the app last read of the repository may be older than a merge
        // another program began — before anything is written. Without an answer nothing
        // is written unasked: the user decides (`unsure`).
        use notes_core::git::State;
        if !core
            .git
            .as_ref()
            .is_some_and(|git| matches!(git.state(), State::Repo(_) | State::Failed(_)))
        {
            return if asked {
                self.write(core, edit, false, docs, out)
            } else {
                self.ask(edit)
            };
        }
        match core.git_read(notes_core::git::Query::Settleable {
            rel: edit.rel.clone(),
        }) {
            Some(ticket) => {
                self.pending = Some(Pending::EditCheck {
                    edit: edit.clone(),
                    ticket,
                    asked,
                })
            }
            None => self.unsure(edit, tr("git is not at work")),
        }
    }

    /// The user is asked for `edit`: for this once, or for edits from now on.
    fn ask(&mut self, edit: &tools::Edit) {
        self.session.asking = Some(Asking::of(
            vec![edit.kind()],
            edit.what(),
            edit.change(),
            Answer::AllowAlways,
        ));
        self.session.rev += 1;
        self.pending = Some(Pending::Edit(edit.clone()));
    }

    /// Git could not say whether the file of `edit` is in conflict (`why`): the user is
    /// asked for the edit, whatever is allowed, and told so — for this once alone, as a
    /// repository that stays unreadable is asked about with every edit.
    fn unsure(&mut self, edit: &tools::Edit, why: &str) {
        let unasked = tr("Git could not be asked whether this file is in a merge conflict ({}). If it is, this edit may take away one of its sides.").replace("{}", why);
        self.session.asking = Some(Asking::of(
            vec![edit.kind()],
            edit.what(),
            format!("{unasked}\n\n{}", edit.change()),
            Answer::Allow,
        ));
        self.session.rev += 1;
        self.pending = Some(Pending::EditUnsure(edit.clone()));
    }

    /// The edit that waited for git's word on its file (`Pending::EditCheck`) has it.
    fn checked(&mut self, core: &mut Core, docs: &mut dyn Docs, out: &mut Vec<Effect>) {
        let Some(Pending::EditCheck { ticket, .. }) = &self.pending else {
            return;
        };
        let Some(read) = core.git_take_read(*ticket) else {
            return;
        };
        let Some(Pending::EditCheck { edit, asked, .. }) = self.pending.take() else {
            return;
        };
        match read.as_deref() {
            Ok("yours") => self.answer_tool(Err(tools::yours(&edit.rel))),
            Ok(conflict) if asked => self.write(core, &edit, !conflict.is_empty(), docs, out),
            Ok(_) => self.ask(&edit),
            Err(why) => self.unsure(&edit, why),
        }
    }

    /// `apply`, once the file is known to be one that may be edited; `conflict`: git's
    /// worker found it in conflict just now.
    fn write(
        &mut self,
        core: &mut Core,
        edit: &tools::Edit,
        conflict: bool,
        docs: &mut dyn Docs,
        out: &mut Vec<Effect>,
    ) {
        // A note a merge left in conflict holds both sides, marked: the edit that settles
        // it takes one of them away. What it held is kept as a snapshot first — whenever
        // the last one was made — so that the file recovery has both sides also after the
        // merge is concluded.
        let conflicted = conflict
            || core.git_changes().is_some_and(|changes| {
                changes.files().iter().any(|change| {
                    change.rel == edit.rel && change.kind == notes_core::git::Kind::Conflicted
                })
            });
        if let (true, Some(was)) = (conflicted, &edit.source)
            && core.vault.keep_snapshot(&edit.rel, was) == notes_core::vault::Keeping::Failed
        {
            // (it is wanted, and could not be kept: the note stays as it is)
            let name = notes_core::paths::rel_str(&edit.rel);
            out.push(Effect::Error { msg: tr("“{}” is in conflict, and a recovery snapshot of it could not be kept: the agent's edit was not made, so that both sides stay in the file.").replace("{}", &name), file: None });
            return self.answer_tool(Err(format!("“{name}” was not edited: the app could not keep a recovery snapshot of it (both sides of the conflict), and does not overwrite it without one. Tell the user; they can settle this file themselves.")));
        }
        let made = notes_script::write_file(
            core,
            &edit.rel,
            &edit.text,
            edit.source.as_deref(),
            docs,
            out,
        )
        .map(|()| edit.done());
        self.answer_tool(made);
    }

    /// The model calls the tool `name` with `args`: it is answered at once where it only
    /// reads, or may do what it does; else the user is asked, or its code is started.
    fn call(
        &mut self,
        name: String,
        args: Map<String, Value>,
        core: &mut Core,
        docs: &mut dyn Docs,
        out: &mut Vec<Effect>,
    ) {
        self.session.items.push(Item::Tool(ToolUse {
            name: name.clone(),
            args: args.clone(),
            result: None,
            shot: None,
        }));
        self.session.rev += 1;
        match name.as_str() {
            "edit" => match tools::plan_edit(core, docs, &args) {
                Err(refused) => self.answer_tool(Err(refused)),
                // (a file in conflict that is the user's alone to settle is not edited)
                Ok(edit)
                    if core
                        .git_conflicts()
                        .is_some_and(|conflicts| conflicts.yours.contains(&edit.rel)) =>
                {
                    self.answer_tool(Err(tools::yours(&edit.rel)))
                }
                Ok(edit) => {
                    let asked = self.allowed_now(core, edit.kind());
                    self.apply(core, &edit, asked, docs, out)
                }
            },
            "run_python" => match args
                .get("code")
                .and_then(Value::as_str)
                .filter(|c| !c.trim().is_empty())
            {
                None => self.answer_tool(Err("The argument “code” is missing.".into())),
                Some(code) => {
                    // (it reads the files on disk: the links a rename rewrote are written first)
                    out.extend(core.relinks_first(docs));
                    self.run_python(code.to_string(), core)
                }
            },
            "search" => self.search(&args, core),
            name if tools::is_git(name) => self.git(name, &args, core, docs, out),
            name if tools::is_web(name) => self.web(name, &args, core),
            _ => {
                let given = tools::run(core, docs, &name, &args);
                self.answer_tool(given);
            }
        }
    }

    /// The model searches the vault with `args`: answered at once where the vault's search
    /// for the query is known for its state (`Vault::lines_kept`), else searched on a thread
    /// of its own and answered in a later frame (`watch`) — a search of every note is no
    /// work for a frame. It gives what `tools::run` gives, of the notes as they were at the
    /// call.
    fn search(&mut self, args: &Map<String, Value>, core: &Core) {
        let asked = tools::search_args(args).and_then(|(query, within, limit)| {
            Ok((tools::search_query(query)?, query, within, limit))
        });
        let (q, query, within, limit) = match asked {
            Ok(asked) => asked,
            Err(refused) => return self.answer_tool(Err(refused)),
        };
        if core.vault.lines_kept(&q).is_some() {
            return self.answer_tool(tools::run(core, &(), "search", args));
        }
        #[cfg(any(test, feature = "test-hooks"))]
        notes_core::test_hooks::bump(&notes_core::test_hooks::VAULT_SCANS);
        let texts = core.vault.texts(self.texts.take());
        self.texts = Some(texts.clone());
        let (tx, found) = channel();
        let (wanted, query, within) = (q.clone(), query.to_string(), within.map(str::to_string));
        let wake = core.wake;
        let started = std::thread::Builder::new()
            .name("notes-agent-search".into())
            .spawn(move || {
                let lines = texts.search_lines(&wanted);
                let found = lines
                    .iter()
                    .filter_map(|(i, hits)| Some((texts.rel(*i)?, hits)));
                // (bounded where it is answered, by the limits of the settings there: those
                // in force are of the thread the core runs on)
                let text = tools::search_text(found, &query, within.as_deref(), limit);
                let _ = tx.send((lines, text));
                wake();
            });
        match started {
            Ok(_) => {
                self.pending = Some(Pending::Search {
                    made: core.vault.made_from(),
                    q,
                    found,
                })
            }
            Err(e) => self.answer_tool(Err(format!("The search could not be started: {e}"))),
        }
    }

    /// The model calls the tool `name` of git's. What only reads is asked of git's worker,
    /// and answered in a later frame (`watch`): nothing is read of the repository on this
    /// thread. What changes it is asked of the user first, unless its kind is allowed — and
    /// giving up a merge always, whatever is allowed.
    fn git(
        &mut self,
        name: &str,
        args: &Map<String, Value>,
        core: &mut Core,
        docs: &mut dyn Docs,
        out: &mut Vec<Effect>,
    ) {
        // (git reads the files on disk, also where it only reads: the links a rename rewrote
        // are written first)
        out.extend(core.relinks_first(docs));
        use notes_core::git::State as Git;
        match core.git.as_ref().map(|git| git.state()) {
            Some(Git::Repo(_)) => {}
            Some(Git::Unknown) => {
                return self.answer_tool(Err(
                    "The repository is still being read. Ask again in a moment.".into(),
                ));
            }
            Some(Git::Failed(problem)) => {
                return self.answer_tool(Err(format!(
                    "The repository could not be read: {}",
                    problem.text()
                )));
            }
            Some(Git::NoRepo) | None => {
                return self.answer_tool(Err("This vault is not a git repository.".into()));
            }
        }
        match tools::plan_git(name, args) {
            None => self.answer_tool(Err(format!("There is no tool “{name}”."))),
            Some(Err(refused)) => self.answer_tool(Err(refused)),
            Some(Ok(tools::GitCall::Read(query))) => {
                // (with where the repository stands: what git did last, as the user was
                // told it — what a model asked about a problem looks for first)
                let query = match query {
                    notes_core::git::Query::Status { .. } => notes_core::git::Query::Status {
                        last: core.git_outcome().map(|(_, outcome)| {
                            tools::git_outcome(outcome).unwrap_or_else(|why| why)
                        }),
                    },
                    query => query,
                };
                match core.git_read(query) {
                    Some(ticket) => self.pending = Some(Pending::GitRead { ticket }),
                    None => self.answer_tool(Err("This vault is not a git repository.".into())),
                }
            }
            Some(Ok(tools::GitCall::Change(change))) => {
                // (nothing to ask the user for where there is no merge to settle or give up)
                let merging = core
                    .git
                    .as_ref()
                    .and_then(|git| git.state().repo())
                    .is_some_and(|repo| repo.merging);
                if !merging
                    && matches!(
                        change,
                        tools::GitChange::AbortMerge | tools::GitChange::Resolve { .. }
                    )
                {
                    return self.answer_tool(Err("No merge is in progress.".into()));
                }
                // What talks to the remote: where it would go is told apart first, on
                // git's worker — the user is asked for that, and it is done as that.
                if let Some(doing) = change.remote() {
                    return match core.git_plan(doing) {
                        Some(ticket) => self.pending = Some(Pending::GitPlan { change, ticket }),
                        None => self.answer_tool(Err("This vault is not a git repository.".into())),
                    };
                }
                let kinds = change.kinds();
                // (a file in conflict that is the user's alone to settle is not marked for them)
                if let tools::GitChange::Resolve { rel } = &change
                    && core
                        .git_conflicts()
                        .is_some_and(|conflicts| conflicts.yours.contains(rel))
                {
                    return self.answer_tool(Err(tools::yours(rel)));
                }
                if !kinds.is_empty() && kinds.iter().all(|kind| self.allowed_now(core, *kind)) {
                    return self.run_git(&change, None, None, core, docs, out);
                }
                // A commit: the user is asked for what it will really be — its message as
                // git will have it (tidied; a merge's own where none is given), and how
                // many files it takes in, counted once what is typed is saved (which a
                // commit does first in any case) and the repository read for it.
                if let tools::GitChange::Commit { message } = &change {
                    let mut said = vec![];
                    if !core.git_save_first(docs, &mut said) {
                        let why: Vec<String> = said
                            .into_iter()
                            .filter_map(|effect| {
                                if let Effect::Error { msg, .. } = effect {
                                    Some(msg)
                                } else {
                                    None
                                }
                            })
                            .collect();
                        return self.answer_tool(Err(why.join("\n")));
                    }
                    out.extend(said);
                    return match core.git_read(notes_core::git::Query::Commit {
                        message: message.clone(),
                    }) {
                        Some(ticket) => self.pending = Some(Pending::GitPlan { change, ticket }),
                        None => self.answer_tool(Err("This vault is not a git repository.".into())),
                    };
                }
                // A file marked as resolved, a merge given up: where the repository stands
                // is read first, by git's worker, so that the user's yes is for this merge
                // and no other.
                match core.git_read(notes_core::git::Query::Standing) {
                    Some(ticket) => self.pending = Some(Pending::GitPlan { change, ticket }),
                    None => self.answer_tool(Err("This vault is not a git repository.".into())),
                }
            }
        }
    }

    /// Do what a tool of git's asks, which the user allowed: by the command a user gives
    /// for it, with all that guards that one (what is typed is saved first, one thing at a
    /// time, a pull only from a vault without changes). The tool is answered when what was
    /// asked of git is over (`watch`); at once where nothing was begun, with why.
    ///
    /// `plan`: where it goes, as the user was shown it (a fetch, a pull, a push): done as
    /// that, and not at all where the repository is set up to go elsewhere by now.
    /// `bound`: where the repository stood when the user was asked: done only where it
    /// stands so still, as git's worker finds it right before.
    fn run_git(
        &mut self,
        change: &tools::GitChange,
        plan: Option<u64>,
        bound: Option<notes_core::git::Standing>,
        core: &mut Core,
        docs: &mut dyn Docs,
        out: &mut Vec<Effect>,
    ) {
        if core.git_doing().is_some() {
            self.unread.extend(plan);
            return self.answer_tool(Err(
                "Something else is being done with the repository. Try again when it is finished."
                    .into(),
            ));
        }
        // (a merge that was given up or concluded while the user was asked: said as that)
        let merging = core
            .git
            .as_ref()
            .and_then(|git| git.state().repo())
            .is_some_and(|repo| repo.merging);
        if !merging
            && matches!(
                change,
                tools::GitChange::AbortMerge | tools::GitChange::Resolve { .. }
            )
        {
            self.unread.extend(plan);
            return self.answer_tool(Err("No merge is in progress any more: it was aborted or concluded meanwhile. Tell the user, and stop settling its conflicts.".into()));
        }
        let begun = |core: &Core| core.git.as_ref().map(|git| git.op());
        let before = begun(core);
        let fx = match (plan, change.remote()) {
            (Some(plan), Some(doing)) => core.git_remote_planned(doing, plan, docs),
            _ => {
                // (as it was decided on, where the user was asked; and as a tool's: a
                // file that is the user's alone to settle is not marked for them, as
                // git's worker finds the merge when it comes to it)
                core.git_expecting(Some(notes_core::git::Expecting {
                    standing: bound,
                    agent: true,
                }));
                let fx = core.run(change.command(), docs);
                // (used up by what was begun; nothing was: expected of nothing else)
                core.git_expecting(None);
                fx
            }
        };
        self.unread.extend(plan);
        if let Some(op) = begun(core).filter(|op| Some(*op) != before) {
            // (how it ends is told to the model: the user is shown no dialog for it)
            core.git_quietly(op);
            out.extend(fx);
            return self.pending = Some(Pending::Git { op });
        }
        // Nothing was begun. Why, as the user would be told it: the model is, in their place.
        let (mut why, mut other) = (vec![], vec![]);
        for effect in fx {
            match effect {
                Effect::Error { msg, file: None } => why.push(msg),
                Effect::GitProblem { title, detail } => why.push(format!("{title} {detail}")),
                effect => other.push(effect),
            }
        }
        out.extend(other);
        self.answer_tool(Err(if why.is_empty() {
            "Nothing was done: there is nothing to do it to.".to_string()
        } else {
            why.join("\n")
        }));
    }

    /// Where what a tool asks of the remote would go is told apart (`Pending::GitPlan`): it
    /// is done as that where its kind is allowed; else the user is asked, and shown it.
    fn planned(&mut self, core: &mut Core, docs: &mut dyn Docs, out: &mut Vec<Effect>) {
        let Some(Pending::GitPlan { ticket, .. }) = &self.pending else {
            return;
        };
        let ticket = *ticket;
        let Some(read) = core.git_take_read(ticket) else {
            return;
        };
        let Some(Pending::GitPlan { change, .. }) = self.pending.take() else {
            return;
        };
        let goes = match read {
            Ok(goes) => goes,
            // (it cannot be done at all, as things are: said, and the user is not asked)
            Err(why) => return self.answer_tool(Err(why)),
        };
        let kinds = change.kinds();
        // (what talks to the remote is done as it was planned; a commit has no plan to keep)
        let plan = change.remote().map(|_| ticket);
        if !kinds.is_empty() && kinds.iter().all(|kind| self.allowed_now(core, *kind)) {
            return self.run_git(&change, plan, None, core, docs, out);
        }
        // (where the repository stands, as the worker wrote it: `Query::Standing`)
        let stood = |written: &str| {
            let mut lines = written
                .split('\n')
                .map(|line| Some(line.to_string()).filter(|line| !line.is_empty()));
            Some(notes_core::git::Standing {
                branch: lines.next()?,
                head: lines.next()?,
                merge: lines.next()?,
            })
        };
        let mut bound = None;
        let (change, detail) = match change {
            tools::GitChange::Resolve { .. } | tools::GitChange::AbortMerge => {
                bound = stood(&goes);
                // (no merge: there is nothing to ask the user for)
                if bound.as_ref().is_none_or(|stands| stands.merge.is_none()) {
                    return self.answer_tool(Err("No merge is in progress.".into()));
                }
                let detail = change.detail();
                (change, detail)
            }
            // What the worker said the commit would be: how many files it takes in, and
            // its message as it would be. That message is the one the user is asked
            // for, and the one the commit is made with — whatever git would write down
            // for a merge by then.
            tools::GitChange::Commit { .. } => {
                // (a line of what is counted, three of where the repository stands, the message)
                let mut parts = goes.splitn(5, '\n');
                let counted = parts.next().unwrap_or_default();
                let stands = [parts.next(), parts.next(), parts.next()]
                    .map(Option::unwrap_or_default)
                    .join("\n");
                let message = parts.next().unwrap_or_default();
                let (files, merging) = counted.split_once(' ').unwrap_or((counted, "0"));
                bound = stood(&stands);
                let takes = if merging == "1" {
                    tr("It concludes the merge, with {} changed files as of now.")
                } else {
                    tr("{} changed files as of now are committed.")
                };
                let detail = format!("{}\n\n{}", message.trim_end(), takes.replace("{}", files));
                (
                    tools::GitChange::Commit {
                        message: message.to_string(),
                    },
                    detail,
                )
            }
            change => {
                // (a push: about how many commits it sends, as far as that is known —
                // counted against what was last fetched of the remote's branch. Which
                // commit it sends is held to: `Host::plan`.)
                let ahead = core
                    .git
                    .as_ref()
                    .and_then(|git| git.state().repo())
                    .and_then(|repo| repo.upstream.as_ref())
                    .map(|upstream| upstream.ahead);
                let sends = match (&change, ahead) {
                    (tools::GitChange::Push, Some(ahead)) => format!(
                        "\n{}",
                        tr("About {} commits are sent, as of the last fetch.")
                            .replace("{}", &ahead.to_string())
                    ),
                    _ => String::new(),
                };
                let detail = format!("{goes}{sends}\n\n{}", change.detail());
                (change, detail)
            }
        };
        self.session.asking = Some(Asking::of(kinds, change.what(), detail, change.most()));
        self.session.rev += 1;
        self.pending = Some(Pending::GitAsk {
            change,
            plan,
            bound,
        });
    }

    /// The model calls the tool `name` of the web's. The page is loaded by the web's host
    /// and answered in a later frame (`watch`), once the user allowed it: a search, and
    /// opening an address the user typed in the session or a result of it held, for the
    /// session; any other address every time. Reading on in the page held loads nothing,
    /// and asks nothing.
    fn web(&mut self, name: &str, args: &Map<String, Value>, core: &mut Core) {
        if !turn::web_on(core) {
            return self.answer_tool(Err(
                "Web access is turned off: the tools of the web cannot be used now.".into(),
            ));
        }
        let mut call = match tools::plan_web(name, args, &core.stored) {
            Ok(call) => call,
            Err(refused) => return self.answer_tool(Err(refused)),
        };
        // (a picture a model that reads none asks for anyway: the page comes without it,
        // and the model is told why — `watch`)
        let unshot = call.shot != notes_core::web::Shot::None && !self.endpoint.vision;
        if unshot {
            call.shot = notes_core::web::Shot::None;
            call.unshot = true;
        }
        if call.reads_on
            && let Some((_, page)) = self
                .web_page
                .as_ref()
                .filter(|(asked, page)| *asked == call.url || page.url == call.url)
        {
            let given = tools::web_page(page, &call);
            return self.answer_tool(given);
        }
        let (kind, known) = match call.search {
            Some(_) => (Change::WebSearch, true),
            None => (Change::WebFetch, self.known(&call.url)),
        };
        if known && self.allowed_now(core, kind) {
            return self.load(call, core);
        }
        let detail = if known {
            call.url.clone()
        } else {
            format!(
                "{}\n\n{}",
                call.url,
                tr(
                    "Neither you nor a result of this session gave this address: the agent made it. What it holds is sent to the site that is opened."
                )
            )
        };
        self.session.asking = Some(Asking::of(
            vec![kind],
            call.what(),
            detail,
            Answer::AllowSession,
        ));
        self.session.rev += 1;
        self.pending = Some(Pending::WebAsk(call));
    }

    /// Whether the address `url` (as `allowed_url` takes it) is one the user typed in this
    /// session, or a result of the web's tools in it held: one the model did not make up.
    /// Only the numbered text of a result counts, not its head: the lines in brackets before
    /// it (that it is data, the address and title of the page, why there is no picture),
    /// in the order of every version that saved a session. So the address a result says it
    /// is of, once opened unknown, is asked for again.
    fn known(&self, url: &str) -> bool {
        self.session.items.iter().any(|item| {
            let text = match item {
                Item::User(text) => text.as_str(),
                Item::Tool(ToolUse {
                    name,
                    result: Some(Ok(text)),
                    ..
                }) if tools::is_web(name) => {
                    let head: usize = text
                        .split_inclusive('\n')
                        .take_while(|line| line.starts_with('['))
                        .map(str::len)
                        .sum();
                    &text[head..]
                }
                _ => return false,
            };
            tools::links(text).iter().any(|link| link == url)
        })
    }

    /// Ask the web's host for the page `call` names: the tool waits for it (`watch`).
    fn load(&mut self, call: tools::WebCall, core: &mut Core) {
        let request = notes_core::web::Request {
            local: call.local,
            engine: call.engine.clone(),
            screenshot: call.shot,
            ..notes_core::web::Request::page(&call.url)
        };
        match core.web.as_mut().filter(|_| core.stored.agent_web) {
            Some(web) => {
                let ticket = web.ask(request);
                self.pending = Some(Pending::Web { ticket, call });
            }
            None => self.answer_tool(Err(
                "Web access is turned off: the tools of the web cannot be used now.".into(),
            )),
        }
    }

    /// Changes of this kind are made without asking, as it stands at this moment: also
    /// with what another running app allowed or took back since it was last looked at.
    fn allowed_now(&mut self, core: &Core, kind: Change) -> bool {
        self.allowed.follow(core.vault.folder());
        self.allowed.has(kind)
    }

    /// The model wants to run `code`: it is started in the sandbox the scripts of the vault
    /// run in. It reads without asking, and may make the changes of the kinds that are
    /// allowed at this moment; before any other the sandbox asks (`watch`).
    fn run_python(&mut self, code: String, core: &mut Core) {
        let Some(vault) = core.vault.folder().map(Path::to_path_buf) else {
            return self.answer_tool(Err("No vault is open.".into()));
        };
        self.codes += 1;
        // (a name no file of a vault has: folders that start with a dot are not listed)
        let key = PathBuf::from(".agent").join(format!("python-{}.py", self.codes));
        self.allowed.follow(core.vault.folder());
        let may = Change::PYTHON
            .iter()
            .filter(|(_, change)| self.allowed.has(*change))
            .map(|(kind, _)| *kind)
            .collect();
        let wake = core.wake;
        let started = notes_script::scripts_mut(core).map(|scripts| {
            scripts.run_code(
                key.clone(),
                code.clone(),
                &vault,
                None,
                Gate::Agent { may },
                wake,
            )
        });
        match started {
            Some(()) => self.pending = Some(Pending::Python { key, code }),
            None => self.answer_tool(Err(
                "Python is not available in this build of the app.".into()
            )),
        }
    }

    /// Look at the code that runs for the turn: it is over (the model gets what it
    /// printed), or it waits for the user (the session asks them), or it runs on.
    fn watch(&mut self, core: &mut Core) {
        match &self.pending {
            Some(Pending::Search { made, q, found }) => {
                match found.try_recv() {
                    Ok((lines, text)) => {
                        // (kept, where the vault is still as it was searched)
                        core.vault.keep_lines(*made, q, lines);
                        // (bounded as `tools::run` bounds it)
                        self.answer_tool(Ok(tools::bounded(text)));
                    }
                    Err(TryRecvError::Empty) => {}
                    Err(TryRecvError::Disconnected) => {
                        self.answer_tool(Err("The search ended without a result.".into()))
                    }
                }
                return;
            }
            Some(Pending::GitRead { ticket }) => {
                if let Some(read) = core.git_take_read(*ticket) {
                    self.answer_tool(read);
                }
                return;
            }
            Some(
                Pending::GitPlan { .. }
                | Pending::GitAsk { .. }
                | Pending::EditCheck { .. }
                | Pending::WebAsk(_),
            ) => {
                return;
            }
            Some(Pending::Web { ticket, call }) => {
                let taken = match core.web.as_mut() {
                    Some(web) => web.take(*ticket),
                    // (the frontend let its browser go)
                    None => Some(Err(
                        "The page could not be loaded: the browser is gone.".to_string()
                    )),
                };
                match taken {
                    None => {}
                    Some(Ok(mut page)) => {
                        if call.unshot {
                            page.shot = Some(Err(NO_VISION.into()));
                        }
                        let given = tools::web_page(&page, call);
                        // (the page is held for its text: a picture goes with this answer
                        // alone)
                        let picture = page.shot.take().and_then(Result::ok);
                        let picture = picture
                            .filter(|_| given.is_ok())
                            .map(|picture| (call.url.clone(), picture));
                        self.web_page = Some((call.url.clone(), page));
                        self.answer_with_picture(given, picture);
                    }
                    // (the host says why, in a sentence of its own: `notes_web::Host`)
                    Some(Err(why)) => self.answer_tool(Err(why)),
                }
                return;
            }
            // (over once git has told what came of this very thing: a pull is two steps of
            // one, and a commit may wait for who makes it — which is an outcome too)
            Some(Pending::Git { op }) => {
                let git = core.git.as_ref();
                let (ended, begun, doing) = (
                    git.and_then(|git| git.outcome_op()),
                    git.map(|git| git.op()),
                    core.git_doing(),
                );
                if ended == Some(*op) && (doing.is_none() || begun != Some(*op)) {
                    let said = core.git_outcome().map_or_else(
                        || Err("Nothing is known of how it ended.".into()),
                        |(_, outcome)| tools::git_outcome(outcome),
                    );
                    self.answer_tool(said);
                } else if begun != Some(*op) || doing.is_none() {
                    // (the vault was left, or git stopped: what is done there now, or
                    // next, is somebody else's — nothing of it is taken for this)
                    self.answer_tool(Err("Nothing is known of how it ended: the repository is no longer the one it was asked of, or git stopped working.".into()));
                }
                return;
            }
            _ => {}
        }
        let Some(Pending::Python { key, code }) = &self.pending else {
            return;
        };
        let Some(run) = notes_script::run_of(core, key) else {
            return self.answer_tool(Err("The code was stopped.".into()));
        };
        let s = &mut self.session;
        match &run.state {
            notes_script::State::Running => {
                if s.asking.is_some() || s.input.is_some() {
                    (s.asking, s.input) = (None, None);
                    s.rev += 1;
                }
            }
            notes_script::State::Asking(what) => {
                if s.asking.is_none() {
                    let kinds = run.asking.map(Change::of).into_iter().collect();
                    s.asking = Some(Asking::of(
                        kinds,
                        what.clone(),
                        code.clone(),
                        Answer::AllowAlways,
                    ));
                    s.rev += 1;
                }
            }
            notes_script::State::Input(question) => {
                if s.input.as_ref() != Some(question) {
                    s.input = Some(question.clone());
                    s.rev += 1;
                }
            }
            over => {
                let printed = run.text().to_string();
                let given = match over {
                    notes_script::State::Done if printed.trim().is_empty() => {
                        Ok("(The code ran, and printed nothing.)\n".to_string())
                    }
                    notes_script::State::Done => Ok(printed),
                    notes_script::State::Stopped => {
                        Err(format!("{printed}\n[The user stopped the code.]\n"))
                    }
                    // (its traceback is the end of what it printed; what else went wrong is said)
                    notes_script::State::Failed(why) => {
                        Err(format!("{printed}\n{why}").trim_end().to_string() + "\n")
                    }
                    _ => Err(printed),
                };
                let key = key.clone();
                if let Some(scripts) = notes_script::scripts_mut(core) {
                    scripts.runs.take(&key);
                }
                self.answer_tool(given);
            }
        }
    }

    /// Take in what was answered since the last look, answer the tools the model called,
    /// and look again for an endpoint that was out of reach, where that is due.
    fn take_in(
        &mut self,
        core: &mut Core,
        now: Instant,
        docs: &mut dyn Docs,
        out: &mut Vec<Effect>,
    ) {
        // (no file is read for this while the vault stays the same: what another running
        // app changed is read before anything is decided by it — `call`, `run_python`,
        // `run_python`, `decide` — and, every `LOOK`, while the settings show it)
        self.allowed.at(core.vault.folder());
        if self.allowed.shown() && self.allowed_at.is_none_or(|at| now >= at) {
            self.allowed.follow(core.vault.folder());
            self.allowed_at = Some(now + LOOK);
        }
        if let Some(read) = self.key_load.as_ref().and_then(|rx| match rx.try_recv() {
            Ok(read) => Some(read),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err(key::Unavailable(
                tr("The request could not be started.").to_string(),
            ))),
        }) {
            self.key_load = None;
            match read {
                Ok(read) => {
                    // (a key the settings held is in the store now: they let it go)
                    if read.moved {
                        core.stored.agent_key = Default::default();
                    }
                    self.key_state = Some(KeyState::Read {
                        set: read.key.is_some(),
                        place: read.place,
                    });
                    self.key = read.key.unwrap_or_default();
                }
                Err(key::Unavailable(why)) => self.key_state = Some(KeyState::Unavailable(why)),
            }
        }
        if let Some(tested) = self.testing.as_ref().and_then(Asked::taken) {
            self.testing = None;
            self.tested = match tested {
                Some(Ok(found)) => Tested::Works(found),
                Some(Err(f)) => Tested::Failed(f.why),
                None => Tested::Failed(tr("The request could not be started.").to_string()),
            };
        }
        for ticket in std::mem::take(&mut self.unread) {
            core.git_drop_read(ticket);
        }
        for ticket in std::mem::take(&mut self.unloaded) {
            if let Some(web) = core.web.as_mut() {
                web.drop_ticket(ticket);
            }
        }
        for key in std::mem::take(&mut self.orphans) {
            if let Some(scripts) = notes_script::scripts_mut(core) {
                scripts.runs.take(&key);
            }
        }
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
        if self.restore {
            // the session a vault opens with: the one that was added to last
            self.restore = false;
            if self.session.items.is_empty()
                && let Some(last) = self.sessions(core).first().map(|l| l.id.clone())
            {
                // (nothing is left for it: the session there is is empty)
                let _ = self.resume(&last, core);
            }
        }
        if let Some(summary) = self.compacting.as_ref().and_then(|c| c.asked.taken())
            && let Some(done) = self.compacting.take()
        {
            self.summarised(summary, done.then, done.at, core);
        }
        // (the frame's budget for tools begins before a tool that waited is answered: that may
        // write, `checked`)
        let (start, waited) = (Instant::now(), self.pending.is_some());
        self.planned(core, docs, out);
        self.checked(core, docs, out);
        self.watch(core);
        // (one tool at a time: the next thing the turn tells waits for the answer to this one;
        // as many as `tools_within` allows a frame, one that waited and is answered now among
        // them, the next frame asked for at once after)
        let mut called = usize::from(waited && self.pending.is_none());
        while self.pending.is_none() {
            if called > 0 && !tools_within(called, start) {
                if self.turn.is_some() {
                    out.push(Effect::WakeAfter(Duration::ZERO));
                }
                break;
            }
            let Some(up) = self.turn.as_ref().and_then(turn::Turn::next) else {
                break;
            };
            let call = matches!(up, turn::Up::Call { .. });
            self.take(up, core, now, docs, out);
            called += usize::from(call);
        }
        if self.running() {
            if self.session.asking.is_some() || self.session.input.is_some() {
                // (the user's time is not the turn's)
                self.turn_until = None;
            } else if now >= *self.turn_until.get_or_insert(now + MAX_TURN) {
                self.end_turn(State::Failed(
                    tr("Stopped: the turn took longer than {} minutes.")
                        .replace("{}", &(MAX_TURN.as_secs() / 60).to_string()),
                ));
            }
        }
        self.keep(now, out);
        out.extend(
            self.told
                .drain(..)
                .map(|msg| Effect::Error { msg, file: None }),
        );
        if matches!(self.reach, Reach::Unreachable(_)) && self.probe.is_none() {
            if self.probe_at.is_none_or(|due| due <= now) {
                self.check(core.wake);
                self.probe_at = Some(now + RETRY);
            }
            // (the frontend looks in again when the next look is due)
            out.push(Effect::WakeAfter(
                self.probe_at
                    .map_or(RETRY, |at| at.saturating_duration_since(now)),
            ));
        }
    }

    fn take(
        &mut self,
        up: turn::Up,
        core: &mut Core,
        now: Instant,
        docs: &mut dyn Docs,
        out: &mut Vec<Effect>,
    ) {
        let s = &mut self.session;
        match up {
            turn::Up::Text(text) => {
                s.partial.push_str(&text);
                s.grow(text, false);
            }
            turn::Up::Thinking(text) => s.grow(text, true),
            turn::Up::Call { name, args } => self.call(name, args, core, docs, out),
            turn::Up::Waiting(wait) => {
                s.waiting = Some(
                    tr("The endpoint is busy: asking again in {} s.")
                        .replace("{}", &wait.as_secs().max(1).to_string()),
                );
                s.rev += 1;
            }
            turn::Up::Step { messages, usage } => {
                // how full the context is: the endpoint's count of this request and what it
                // answered, and what the tools gave on top; all of it estimated where it counts nothing
                s.context = match usage.context {
                    Some(counted) => {
                        counted
                            + provider::size(
                                messages
                                    .iter()
                                    .filter(|m| matches!(m, Message::User { .. })),
                            )
                    }
                    None => s.context + provider::size(&messages),
                };
                s.waiting = None;
                s.history.extend(messages);
                // (as the turn holds it: `turn::Worker::rounds`; a picture dropped is
                // counted no longer)
                let pictures = |h: &[Message]| h.iter().flat_map(Message::images).count();
                let before = pictures(&s.history);
                provider::drop_old_pictures(&mut s.history);
                let dropped = (before - pictures(&s.history)) as u64;
                s.context = s.context.saturating_sub(dropped * provider::PICTURE_TOKENS);
                s.partial.clear();
                s.usage = usage;
                s.rev += 1;
                (self.reach, self.unsaved) = (Reach::Reachable, true);
            }
            turn::Up::Done => {
                self.end_turn(State::Idle);
                // what waited for this turn to end is sent now
                if !self.queue.is_empty() && !self.session.queued.is_empty() {
                    let (composed, text) = (self.queue.remove(0), self.session.queued.remove(0));
                    self.next_message(&text, composed, core);
                }
            }
            turn::Up::Failed(f) => {
                let why = if f.why.is_empty() {
                    tr("The endpoint did not answer.").to_string()
                } else {
                    f.why
                };
                self.end_turn(State::Failed(why.clone()));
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
        // (the session of the last vault stays kept, and the one of this vault is brought
        // back. Where it cannot be kept now, the user is told what is lost)
        self.stop();
        if let Err(e) = self.persist() {
            self.lost_unkept(&e);
        }
        self.fresh();
        self.close_models();
        self.restore = true;
    }

    fn resume(&mut self, core: &mut Core, id: &str, out: &mut Vec<Effect>) {
        if let Err(e) = Agent::resume(self, id, core) {
            Self::not_left(&e, out);
        }
    }

    fn rename(&mut self, core: &mut Core, id: &str, title: &str, out: &mut Vec<Effect>) {
        if let Err(e) = Agent::rename(self, id, title, core) {
            out.push(Effect::Error {
                msg: tr("The session of the agent could not be renamed ({}).")
                    .replace("{}", &e.to_string()),
                file: None,
            });
        }
    }

    fn delete(&mut self, core: &mut Core, id: &str, out: &mut Vec<Effect>) {
        if let Err(e) = Agent::delete(self, id, core) {
            out.push(Effect::Error {
                msg: tr("The session of the agent could not be deleted ({}). It stays as it is.")
                    .replace("{}", &e.to_string()),
                file: None,
            });
        }
    }

    fn retry(&mut self, core: &mut Core) {
        Agent::retry(self, core);
    }

    fn resend(&mut self, core: &mut Core, item: usize, text: String) {
        Agent::resend(self, item, &text, core);
    }

    fn compact(&mut self, core: &mut Core) {
        Agent::compact(self, core);
    }

    fn send(
        &mut self,
        core: &mut Core,
        text: String,
        note: Option<PathBuf>,
        line: Option<usize>,
        selection: String,
    ) {
        Agent::send_with(self, &text, note.as_deref(), line, &selection, core);
    }

    fn ready(&self) -> bool {
        self.available()
    }

    fn set_up(&self) -> bool {
        self.configured()
    }

    fn stop(&mut self) {
        Agent::stop(self);
    }

    fn keep(&mut self) -> Result<(), String> {
        // (also what is shown of an answer that is still coming: no step of the turn has
        // marked that as unkept, and none may come any more)
        self.unsaved |= self.running();
        let kept = self.persist();
        // (what failed is told by who asked, and tried again as ever: `Agent::keep`)
        self.keep_at = kept
            .as_ref()
            .err()
            .map(|_| self.keep_at.unwrap_or_else(Instant::now));
        kept.map_err(|e| e.to_string())
    }

    fn unkept(&self) -> bool {
        self.keep_at.is_some()
    }

    fn new_session(&mut self, out: &mut Vec<Effect>) -> bool {
        let made = Agent::new_session(self);
        if let Err(e) = &made {
            Self::not_left(e, out);
        }
        made.is_ok()
    }

    fn decide(
        &mut self,
        core: &mut Core,
        answer: Answer,
        docs: &mut dyn Docs,
        out: &mut Vec<Effect>,
    ) {
        Agent::decide(self, core, answer, docs, out);
    }

    fn answer(
        &mut self,
        core: &mut Core,
        answer: String,
        docs: &mut dyn Docs,
        out: &mut Vec<Effect>,
    ) {
        Agent::answer(self, core, answer, docs, out);
    }

    fn set_model(&mut self, model: String) {
        let model = model.trim();
        self.model = (!model.is_empty() && model != self.endpoint.model).then(|| model.to_string());
        (self.session.rev, self.unsaved) = (self.session.rev + 1, true);
    }

    fn transcript(&self) -> Option<(String, String)> {
        let name = tr("Agent session {}").replace(
            "{}",
            &notes_core::clock::now()
                .strftime("%Y-%m-%d %H%M")
                .to_string(),
        );
        Some((name, self.markdown()?))
    }

    fn last_answer(&self) -> Option<String> {
        self.session
            .items
            .iter()
            .rev()
            .find_map(|i| {
                if let Item::Text(said) = i {
                    Some(said.trim().to_string())
                } else {
                    None
                }
            })
            .filter(|said| !said.is_empty())
    }

    fn ask_once(
        &mut self,
        core: &Core,
        system: String,
        prompt: String,
    ) -> Result<u64, notes_core::agent::Unasked> {
        use notes_core::agent::Unasked;
        if !self.configured() || matches!(self.reach, Reach::Unreachable(_)) {
            return Err(Unasked::Nobody);
        }
        // (its key is being read: with the frame that has it, it can be asked)
        if self.key_load.is_some() {
            return Err(Unasked::NotYet);
        }
        // (the model of the settings, whatever the session asks of another: this is no
        // part of the session)
        let (endpoint, key) = (self.endpoint.clone(), self.key.clone());
        self.tickets += 1;
        self.once.push((self.tickets, Asked::ask(move |http| async move { provider::once(&endpoint, &key, http, &system, &prompt).await }, core.wake)));
        Ok(self.tickets)
    }

    fn take_once(&mut self, ticket: u64) -> Option<Result<String, String>> {
        let at = self.once.iter().position(|(of, _)| *of == ticket)?;
        let answer = self.once[at].1.taken()?;
        self.once.remove(at);
        // (none: its thread ended without a word)
        Some(
            answer
                .unwrap_or_else(|| {
                    Err(provider::Failure::ours(
                        tr("The request could not be started.").to_string(),
                    ))
                })
                .map_err(|failure| failure.why),
        )
    }

    fn drop_once(&mut self, ticket: u64) {
        // (let go, its connection is closed: `Asked`)
        self.once.retain(|(of, _)| *of != ticket);
    }
}

/// How many lines of what a tool gave are kept in a session saved as a note.
const TRANSCRIPT_LINES: usize = 30;

/// The agent of `core` takes the endpoint of the settings as they were loaded
/// (`Core::stored`), and reads its key from the system's password store — on a thread of
/// its own, since a keychain may ask the user first: the key is there with a later frame.
pub fn setup(core: &mut Core) {
    let endpoint: Endpoint = serde_json::from_value(core.stored.agent.clone()).unwrap_or_default();
    let in_settings = core.stored.agent_key.expose().to_string();
    let wake = core.wake;
    let Some(agent) = agent_mut(core) else { return };
    agent.configure(endpoint, String::new());
    agent.restore = true;
    let (tx, rx) = channel();
    let store = key::store();
    let started = std::thread::Builder::new()
        .name("notes-agent-key".into())
        .spawn(move || {
            let _ = tx.send(key::load(
                &*store,
                key::AGENT_KEY,
                Some(&in_settings),
                key::FALLBACK,
            ));
            wake();
        });
    (agent.key_state, agent.key_load) = (Some(KeyState::Reading), started.is_ok().then_some(rx));
}

/// The key of the agent is being read, for as long as the test says: (what the reading
/// comes to is sent here). As a password store that takes its time to answer.
#[cfg(any(test, feature = "test-hooks"))]
pub fn hold_key(core: &mut Core) -> std::sync::mpsc::Sender<Result<key::Loaded, key::Unavailable>> {
    let (tx, rx) = channel();
    if let Some(agent) = agent_mut(core) {
        (agent.key_state, agent.key_load) = (Some(KeyState::Reading), Some(rx));
    }
    tx
}

/// The settings of the agent are `endpoint` from now on, and its key `new_key` where one
/// was typed (an empty one: none any more): put into the settings of `core` and into the
/// password store, and taken by the agent at once. Why the key could not be kept, where it
/// could not; the endpoint is taken all the same.
pub fn save_settings(
    core: &mut Core,
    endpoint: Endpoint,
    new_key: Option<String>,
) -> Result<(), String> {
    core.stored.agent = serde_json::to_value(&endpoint).unwrap_or_default();
    let mut kept = Ok(());
    let mut placed = None;
    if let Some(new) = &new_key {
        match key::save(&*key::store(), key::AGENT_KEY, new, key::FALLBACK) {
            Ok(place) => {
                core.stored.agent_key = if place == key::Place::Settings {
                    key::Secret::new(new.clone())
                } else {
                    Default::default()
                };
                placed = Some(place);
            }
            Err(key::Unavailable(why)) => kept = Err(why),
        }
    }
    let Some(agent) = agent_mut(core) else {
        return kept;
    };
    let key = match (&new_key, &kept) {
        (Some(new), Ok(())) => new.clone(),
        _ => agent.key.clone(),
    };
    if let Some(place) = placed {
        (agent.key_state, agent.key_load) = (
            Some(KeyState::Read {
                set: !key.is_empty(),
                place,
            }),
            None,
        );
    }
    agent.configure(endpoint, key);
    kept
}

/// Ask the scripts of `core` (`notes_script::Scripts`), which are handed the core meanwhile:
/// for what they do on it for a run of the agent's code.
fn with_scripts<R>(core: &mut Core, f: impl FnOnce(&mut Scripts, &mut Core) -> R) -> Option<R> {
    let mut host = core.scripts.take()?;
    let any: &mut dyn Any = host.as_mut();
    let done = any
        .downcast_mut::<Scripts>()
        .map(|scripts| f(scripts, core));
    core.scripts = Some(host);
    done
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

/// Tell the agent of `core` something it does on the core: the user's word on a change
/// (`Agent::decide`), their answer to its code (`Agent::answer`). It is handed the core
/// meanwhile, as in `Core::tick`.
pub fn with_agent<R>(core: &mut Core, f: impl FnOnce(&mut Agent, &mut Core) -> R) -> Option<R> {
    let mut host = core.agent.take()?;
    let any: &mut dyn Any = host.as_mut();
    let done = any.downcast_mut::<Agent>().map(|agent| f(agent, core));
    core.agent = Some(host);
    done
}

#[cfg(test)]
mod tests;
