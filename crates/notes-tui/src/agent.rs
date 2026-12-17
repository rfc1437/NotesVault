//! The agent in the terminal: its session is a tab (`Tab::Agent`), read as a page of
//! Markdown like what a script printed; a message is typed into a prompt; what the agent
//! asks is answered from a picker; and its endpoint is set in the settings list. The agent
//! itself is `notes_agent`'s, which the core holds: what is done here becomes a command of
//! the core, as in the window.
//!
//! On its tab the keys of a script's output mean the same of the agent: `i` (or `e`) writes
//! a message, `y` answers what it asks, `s` stops it, `r` asks again for the last answer.
use crate::app::{App, Overlay};
use crate::keys::Act;
use crate::pick::{Ask, Field, Item, PKind, Picker, Prompt};
use notes_agent::message::{self, Slash};
use notes_agent::{Change, Effort, Endpoint, KeyState, Kind, Models, State, Tested};
use notes_core::agent::Answer;
use notes_core::command::Command;
use notes_core::i18n::tr;
use notes_core::md::fuzzy;
use notes_core::vault::Effect;
use notes_core::workspace::Tab;

/// What the user asks of the agent that is no command of the core: what opens a prompt or
/// a picker here, or changes its settings.
#[derive(Clone, Debug, PartialEq)]
pub enum AgentAct {
    /// type a message
    Write,
    /// answer what it asks: its question before a change, or what its code asks
    Answer,
    /// the settings: the other kind of endpoint, the next reasoning effort, whether the
    /// model reads pictures (the other way round)
    Kind,
    Effort,
    Vision,
    /// ask the model to call a tool, with the settings as they are
    Test,
    /// a kind of change is always allowed no longer
    Revoke(Change),
    /// ask for a setting that is typed
    Ask(AgentField),
    /// the model of the settings is this one, with the context size the endpoint told for it
    Model {
        id: String,
        context: Option<u32>,
    },
    /// take over this model of the ones opencode is set up with on this machine
    Import {
        provider: String,
        model: String,
    },
}

/// A setting of the agent that is typed (`Ask::AgentPref`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AgentField {
    BaseUrl,
    Key,
    Model,
    Context,
    CompactAt,
}

impl AgentField {
    /// Its name in the settings list, as the window's page names it.
    pub fn name(&self) -> &'static str {
        match self {
            AgentField::BaseUrl => "Agent: Base URL",
            AgentField::Key => "Agent: API key",
            AgentField::Model => "Agent: Model",
            AgentField::Context => "Agent: Context size",
            AgentField::CompactAt => "Agent: Summarise after",
        }
    }

    pub fn hint(&self) -> &'static str {
        match self {
            AgentField::BaseUrl => {
                "Where the endpoint is, such as http://localhost:11434/v1. Empty: there is no agent."
            }
            AgentField::Key => "Kept in the system's password store, never in the vault.",
            AgentField::Model => "The name the endpoint knows it by.",
            AgentField::Context => {
                "Tokens the model's context holds. Older turns are summarised when the conversation nears it. Never sent."
            }
            AgentField::CompactAt => {
                "Tokens a conversation may fill before its older turns are summarised. Empty: four fifths of the context size."
            }
        }
    }
}

/// The endpoint of the agent as the settings hold it.
fn endpoint(app: &App) -> Endpoint {
    notes_agent::agent(&app.core)
        .map(|a| a.endpoint().clone())
        .unwrap_or_default()
}

fn kind_name(kind: Kind) -> &'static str {
    tr(if kind == Kind::OpenAi {
        "OpenAI-compatible"
    } else {
        "Anthropic-compatible"
    })
}

fn effort_name(effort: Effort) -> &'static str {
    tr(match effort {
        Effort::Default => "Default",
        Effort::Low => "Low",
        Effort::Medium => "Medium",
        Effort::High => "High",
        Effort::XHigh => "Extra high",
    })
}

/// The settings of the agent, as entries of the settings list: each with what it is now and
/// what taking it does.
pub fn settings(app: &App) -> Vec<(&'static str, String, Act)> {
    let Some(agent) = notes_agent::agent(&app.core) else {
        return vec![];
    };
    let e = agent.endpoint();
    let act = |a: AgentAct| Act::Agent(a);
    let key = match &agent.key_state {
        Some(KeyState::Reading) => tr("Reading the key from the password store…").to_string(),
        Some(KeyState::Read { set: true, place: notes_agent::key::Place::System }) => tr("A key is kept in the system's password store.").to_string(),
        Some(KeyState::Read { set: true, place: notes_agent::key::Place::Settings }) => tr("This system has no password store: the key is kept in settings.json, readable by anyone who can read your files.").to_string(),
        Some(KeyState::Unavailable(why)) => format!("{} {why}", tr("The password store could not be asked:")),
        _ => tr("none").to_string(),
    };
    let tested = match &agent.tested {
        Tested::None => String::new(),
        Tested::Asking => tr("Asking…").to_string(),
        Tested::Works(found) | Tested::Failed(found) => found.clone(),
    };
    let mut v = vec![
        ("Agent: Import from opencode", tr("Take over a model opencode is set up with on this machine: its address, key, model and context size.").to_string(), Act::Palette(PKind::AgentImport)),
        ("Agent: Endpoint", kind_name(e.kind).to_string(), act(AgentAct::Kind)),
        (AgentField::BaseUrl.name(), e.base_url.clone(), act(AgentAct::Ask(AgentField::BaseUrl))),
        (AgentField::Key.name(), key, act(AgentAct::Ask(AgentField::Key))),
        (AgentField::Model.name(), e.model.clone(), act(AgentAct::Ask(AgentField::Model))),
        ("Agent: List models", tr("Ask the endpoint now for the models it offers").to_string(), Act::Palette(PKind::AgentModels)),
        (AgentField::Context.name(), e.context().to_string(), act(AgentAct::Ask(AgentField::Context))),
        (AgentField::CompactAt.name(), e.compact_at().to_string(), act(AgentAct::Ask(AgentField::CompactAt))),
        ("Agent: Reasoning effort", effort_name(e.effort).to_string(), act(AgentAct::Effort)),
        ("Agent: The model reads pictures", tr(if e.vision { "on" } else { "off" }).to_string(), act(AgentAct::Vision)),
        ("Agent: Test connection", tested, act(AgentAct::Test)),
    ];
    // (the web, as the window's page of the agent has it, before what is always allowed)
    v.extend(crate::web::settings(app));
    for kind in agent.allowed.always() {
        v.push((
            "Agent: Take back what is always allowed",
            kind.label().to_string(),
            act(AgentAct::Revoke(*kind)),
        ));
    }
    v
}

/// The entries of a picker of the agent's for what is typed in it; none: the picker is none
/// of the agent's.
pub fn items(app: &App, kind: &PKind, q: &str) -> Option<Vec<Item>> {
    let agent = notes_agent::agent(&app.core)?;
    let it = |name: String, hint: String, act: Act| Item { name, hint, act };
    let found = match kind {
        PKind::AgentAnswer => {
            let kinds = agent
                .session
                .asking
                .as_ref()
                .map(|a| {
                    a.kinds
                        .iter()
                        .map(Change::label)
                        .collect::<Vec<_>>()
                        .join("; ")
                })
                .unwrap_or_default();
            [
                (Answer::Reject, "Reject", ""),
                (Answer::Allow, "Allow", ""),
                (Answer::AllowSession, "Allow for session", kinds.as_str()),
                (Answer::AllowAlways, "Always allow", kinds.as_str()),
            ]
            .into_iter()
            .filter(|(answer, ..)| {
                agent
                    .session
                    .asking
                    .as_ref()
                    .is_none_or(|asking| asking.offers(*answer))
            })
            .map(|(answer, name, hint)| {
                it(
                    tr(name).to_string(),
                    hint.to_string(),
                    Act::Cmd(Command::AgentDecide(answer)),
                )
            })
            .collect()
        }
        PKind::AgentPick => agent
            .session
            .input
            .iter()
            .flat_map(|q| q.options.clone())
            .map(|o| it(o.clone(), String::new(), Act::Cmd(Command::AgentAnswer(o))))
            .collect(),
        PKind::AgentSessions => {
            let mut out = vec![];
            for kept in agent.sessions(&app.core) {
                let title = if kept.title.is_empty() {
                    tr("(no name)").to_string()
                } else {
                    kept.title.clone()
                };
                let current = kept.id == agent.session.id;
                out.push(it(
                    title.clone(),
                    if current {
                        tr("current").to_string()
                    } else {
                        String::new()
                    },
                    if current {
                        Act::Escape
                    } else {
                        Act::Cmd(Command::AgentResume(kept.id.clone()))
                    },
                ));
                out.push(it(
                    format!("{}: {title}", tr("Delete this session")),
                    String::new(),
                    Act::Cmd(Command::AgentDelete(kept.id)),
                ));
            }
            if out.is_empty() {
                out.push(it(
                    tr("No sessions are kept for this vault yet.").to_string(),
                    String::new(),
                    Act::Escape,
                ));
            }
            out
        }
        // the models opencode is set up with, read as the picker is drawn: one to take over
        PKind::AgentImport => match notes_agent::opencode::read_all() {
            Ok(found) => found
                .iter()
                .map(|f| {
                    it(
                        f.label(),
                        f.endpoint.base_url.clone(),
                        Act::Agent(AgentAct::Import {
                            provider: f.provider.clone(),
                            model: f.endpoint.model.clone(),
                        }),
                    )
                })
                .collect(),
            Err(why) => vec![it(why, String::new(), Act::Escape)],
        },
        PKind::AgentModels => match &agent.models {
            Models::None | Models::Asking => vec![it(
                tr("Asking the endpoint for its models…").to_string(),
                String::new(),
                Act::Escape,
            )],
            Models::Failed(why) => vec![it(
                tr("The endpoint gave no list of models. Type the model's name into the field.")
                    .to_string(),
                why.clone(),
                Act::Agent(AgentAct::Ask(AgentField::Model)),
            )],
            Models::Listed(models) => models
                .iter()
                .map(|m| {
                    it(
                        m.id.clone(),
                        m.name.clone().unwrap_or_default(),
                        Act::Agent(AgentAct::Model {
                            id: m.id.clone(),
                            context: m.context,
                        }),
                    )
                })
                .collect(),
        },
        _ => return None,
    };
    Some(
        found
            .into_iter()
            .filter(|i| fuzzy(q, &i.name).is_some())
            .collect(),
    )
}

/// What is shown of the agent anywhere — its tab (`page_key`), the answers to what it asks,
/// its settings (the models listed, a test of the connection, where the key is) — as far as
/// it changes off the user's keys: what its threads bring is drawn once this is another
/// (`App::tick`).
pub type Seen = Option<(String, Models, Tested, Option<KeyState>)>;

pub fn seen(app: &App) -> Seen {
    let agent = notes_agent::agent(&app.core)?;
    Some((
        page_key(app),
        agent.models.clone(),
        agent.tested.clone(),
        agent.key_state.clone(),
    ))
}

/// What the page of the agent's tab is made from: another one whenever what it shows changed.
pub fn page_key(app: &App) -> String {
    let Some(agent) = notes_agent::agent(&app.core) else {
        return String::new();
    };
    format!(
        "{}-{}-{}-{}",
        agent.session.rev,
        agent.running(),
        agent.notice().is_some(),
        agent.model()
    )
}

/// The session of the agent as Markdown, with how it stands and the keys for it: what its
/// tab shows.
pub fn page_text(app: &App) -> String {
    let Some(agent) = notes_agent::agent(&app.core) else {
        return String::new();
    };
    let s = &agent.session;
    let mut text = String::new();
    for item in &s.items {
        match item {
            notes_agent::Item::User(said) => {
                text.push_str(&format!("### {}\n\n{}\n\n", tr("You"), said.trim()))
            }
            notes_agent::Item::Text(said) => text.push_str(&format!("{}\n\n", said.trim())),
            notes_agent::Item::Note(said) => {
                text.push_str(&format!("> {}\n\n", said.trim().replace('\n', "\n> ")))
            }
            // (what it thought is not what it said)
            notes_agent::Item::Thinking(_) => {}
            notes_agent::Item::Tool(tool) => {
                let mark = match &tool.result {
                    None => "…",
                    Some(Ok(_)) => "▸",
                    Some(Err(_)) => "✕",
                };
                text.push_str(&format!(
                    "`{mark} {}`\n\n",
                    tool.summary().replace('`', "'")
                ));
            }
        }
    }
    if let Some(asking) = &s.asking {
        let fence = if asking.detail.contains("```") {
            "~~~~"
        } else {
            "```"
        };
        text.push_str(&format!(
            "---\n\n**{}**\n\n{fence}\n{}\n{fence}\n\n",
            asking.what,
            asking.detail.trim_end()
        ));
    }
    if let Some(q) = &s.input {
        text.push_str(&format!("---\n\n**{}**\n\n", q.text));
    }
    if let Some(waiting) = &s.waiting {
        text.push_str(&format!("*{waiting}*\n\n"));
    }
    for waits in &s.queued {
        text.push_str(&format!(
            "> *{}*\n> {}\n\n",
            tr("Waits for the answer before it"),
            waits.trim().replace('\n', "\n> ")
        ));
    }
    match &s.state {
        State::Failed(why) => text.push_str(&format!("**{why}**\n\n")),
        State::Stopped => text.push_str(&format!("*{}*\n\n", tr("Stopped."))),
        _ => {}
    }
    text
}

/// How the session stands, and the keys for it: the two lines over the page.
pub fn page_head(app: &App) -> (String, &'static str, bool) {
    let Some(agent) = notes_agent::agent(&app.core) else {
        return (String::new(), "", false);
    };
    let s = &agent.session;
    if let Some(notice) = agent.notice() {
        return (
            notice.replace('\n', " "),
            tr("The settings have the agent's endpoint (Agent: Settings)."),
            true,
        );
    }
    let model = if agent.model().is_empty() {
        tr("(no model)").to_string()
    } else {
        agent.model().to_string()
    };
    let used = Some(agent.context_used())
        .filter(|used| *used > 0)
        .map(|used| {
            format!(
                " · {}%",
                used * 100 / u64::from(agent.endpoint().context()).max(1)
            )
        })
        .unwrap_or_default();
    let keys = if s.asking.is_some() || s.input.is_some() {
        tr("y answers it; s stops the agent")
    } else if agent.running() {
        tr("s stops it; i writes a message that waits for it")
    } else if s.items.is_empty() {
        tr("i writes a message")
    } else {
        tr("i writes a message; r asks again for the last answer")
    };
    (
        format!("{model}{used}"),
        keys,
        matches!(s.state, State::Failed(_)),
    )
}

impl App {
    /// On the agent's tab a key of a script's output means the same of the agent: what `a`
    /// stands for there. None: `a` is what it is everywhere.
    pub(crate) fn on_agent_tab(&self, a: &Act) -> Option<Act> {
        if self.core.ws.tab() != Tab::Agent
            || self.focus != crate::app::Focus::Main
            || self.overlay.is_some()
        {
            return None;
        }
        match a {
            Act::Edit { .. } => Some(Act::Agent(AgentAct::Write)),
            Act::AllowScript => Some(Act::Agent(AgentAct::Answer)),
            Act::Cmd(Command::StopScript(None)) => Some(Act::Cmd(Command::AgentStop)),
            Act::Cmd(Command::RunScript(None)) => Some(Act::Cmd(Command::AgentRetry)),
            _ => None,
        }
    }

    /// The settings list again, on the entry `name`.
    fn agent_settings_at(&mut self, name: &str) {
        let sel = crate::pick::settings(self)
            .iter()
            .position(|(n, ..)| *n == name)
            .unwrap_or(0);
        self.overlay = Some(Overlay::Picker(Picker {
            kind: PKind::Settings,
            field: Field::default(),
            sel,
        }));
    }

    /// The settings of the agent are `endpoint` from now on, and its key `key` where one is given.
    fn agent_save(&mut self, endpoint: Endpoint, key: Option<String>) {
        if let Err(why) = notes_agent::save_settings(&mut self.core, endpoint, key) {
            self.take_in(vec![Effect::Error {
                msg: format!("{} {why}", tr("The password store could not be asked:")),
                file: None,
            }]);
        }
    }

    pub(crate) fn agent_act(&mut self, a: AgentAct) {
        let wake = self.core.wake;
        match a {
            AgentAct::Write => {
                match notes_agent::agent(&self.core).and_then(|a| a.notice()) {
                    // (out of reach, or not set up: nothing is typed)
                    Some(notice) => self.note(notice.replace('\n', " ")),
                    None => {
                        self.overlay = Some(Overlay::Prompt(Prompt {
                            ask: Ask::Agent,
                            field: Field::default(),
                            error: None,
                        }))
                    }
                }
            }
            AgentAct::Answer => {
                let Some(agent) = notes_agent::agent(&self.core) else {
                    return;
                };
                match (&agent.session.asking, &agent.session.input) {
                    (Some(_), _) => {
                        self.overlay = Some(Overlay::Picker(Picker {
                            kind: PKind::AgentAnswer,
                            field: Field::default(),
                            sel: 0,
                        }))
                    }
                    (None, Some(q)) if q.options.is_empty() => {
                        self.overlay = Some(Overlay::Prompt(Prompt {
                            ask: Ask::AgentAnswer,
                            field: Field::selected(&q.default),
                            error: None,
                        }))
                    }
                    (None, Some(_)) => {
                        self.overlay = Some(Overlay::Picker(Picker {
                            kind: PKind::AgentPick,
                            field: Field::default(),
                            sel: 0,
                        }))
                    }
                    (None, None) => self.note(tr("The agent asks for nothing here.").to_string()),
                }
            }
            AgentAct::Kind => {
                let e = endpoint(self);
                self.agent_save(
                    Endpoint {
                        kind: if e.kind == Kind::OpenAi {
                            Kind::Anthropic
                        } else {
                            Kind::OpenAi
                        },
                        ..e
                    },
                    None,
                );
            }
            AgentAct::Effort => {
                let e = endpoint(self);
                let next =
                    Effort::ALL[(Effort::ALL.iter().position(|x| *x == e.effort).unwrap_or(0) + 1)
                        % Effort::ALL.len()];
                self.agent_save(Endpoint { effort: next, ..e }, None);
            }
            AgentAct::Vision => {
                let e = endpoint(self);
                self.agent_save(
                    Endpoint {
                        vision: !e.vision,
                        ..e
                    },
                    None,
                );
            }
            AgentAct::Test => {
                let e = endpoint(self);
                if let Some(agent) = notes_agent::agent_mut(&mut self.core) {
                    agent.test(e, None, wake);
                }
            }
            AgentAct::Revoke(kind) => {
                let failed = notes_agent::with_agent(&mut self.core, |agent, core| {
                    agent.set_always(core, kind, false)
                })
                .and_then(Result::err);
                if let Some(e) = failed {
                    self.take_in(vec![Effect::Error {
                        msg: e.to_string(),
                        file: None,
                    }]);
                }
            }
            AgentAct::Ask(field) => {
                let e = endpoint(self);
                let now = match field {
                    AgentField::BaseUrl => e.base_url,
                    AgentField::Model => e.model,
                    AgentField::Context => {
                        e.context_size.map(|n| n.to_string()).unwrap_or_default()
                    }
                    AgentField::CompactAt => {
                        e.compact_at.map(|n| n.to_string()).unwrap_or_default()
                    }
                    // (the key is typed anew: what is kept of it is not shown)
                    AgentField::Key => String::new(),
                };
                self.overlay = Some(Overlay::Prompt(Prompt {
                    ask: Ask::AgentPref(field),
                    field: Field::selected(&now),
                    error: None,
                }));
            }
            AgentAct::Import { provider, model } => {
                let chosen = notes_agent::opencode::read_all().map(|found| {
                    found
                        .into_iter()
                        .find(|f| f.provider == provider && f.endpoint.model == model)
                });
                match chosen {
                    Ok(Some(found)) => {
                        let said = tr("Taken from opencode: the model “{}” of its provider “{}”.")
                            .replacen("{}", &found.endpoint.model, 1)
                            .replacen("{}", &found.provider, 1);
                        self.agent_save(
                            found.endpoint,
                            (!found.key.is_empty()).then_some(found.key),
                        );
                        self.agent_settings_at("Agent: Import from opencode");
                        self.note(said);
                    }
                    Ok(None) => {}
                    Err(why) => self.take_in(vec![Effect::Error {
                        msg: why,
                        file: None,
                    }]),
                }
            }
            AgentAct::Model { id, context } => {
                let e = endpoint(self);
                // (where the endpoint tells the size of its context, that goes with the model)
                self.agent_save(
                    Endpoint {
                        model: id,
                        context_size: context.or(e.context_size),
                        ..e
                    },
                    None,
                );
                if let Some(agent) = notes_agent::agent_mut(&mut self.core) {
                    agent.close_models();
                }
                self.agent_settings_at(AgentField::Model.name());
            }
        }
    }

    /// A picker of the agent's is opened: what it lists is asked for, where that is asked of
    /// the endpoint.
    pub(crate) fn agent_picker_opened(&mut self, kind: &PKind) {
        let wake = self.core.wake;
        if *kind == PKind::AgentModels {
            let e = endpoint(self);
            if let Some(agent) = notes_agent::agent_mut(&mut self.core) {
                agent.list_models(e, None, wake);
            }
        }
    }

    /// What was typed for the agent is sent, or done where it is a command (`/new`, `/save`…).
    pub(crate) fn agent_submit(&mut self, text: &str) -> Result<Vec<Effect>, String> {
        if text.trim().is_empty() {
            return Err(tr("Type a message.").to_string());
        }
        let run = |app: &mut App, c: Command| Ok(app.core.run(c, &mut app.docs));
        let say = |app: &mut App, said: String| {
            if let Some(agent) = notes_agent::agent_mut(&mut app.core) {
                agent.say(said);
            }
            Ok(vec![])
        };
        match message::slash(&self.core, text) {
            Slash::Message => run(
                self,
                Command::AgentSend {
                    text: text.trim().to_string(),
                    note: None,
                    line: None,
                    selection: String::new(),
                },
            ),
            Slash::Send(text) => run(
                self,
                Command::AgentSend {
                    text,
                    note: None,
                    line: None,
                    selection: String::new(),
                },
            ),
            Slash::New => run(self, Command::AgentNew),
            Slash::Save => run(self, Command::AgentSaveNote),
            Slash::Compact => run(self, Command::AgentCompact),
            Slash::Retry => run(self, Command::AgentRetry),
            Slash::Model(name) if name.is_empty() => {
                let model = notes_agent::agent(&self.core)
                    .map(|a| a.model().to_string())
                    .unwrap_or_default();
                say(
                    self,
                    tr("This session asks the model “{}”.").replace("{}", &model),
                )
            }
            Slash::Model(name) => {
                let fx = self
                    .core
                    .run(Command::AgentModel(name.clone()), &mut self.docs);
                say(
                    self,
                    tr("This session asks the model “{}” from now on.").replace("{}", &name),
                )
                .map(|_: Vec<Effect>| fx)
            }
            Slash::Say(said) => say(self, said),
        }
    }

    /// A setting of the agent that was typed is taken; the settings list comes back on it.
    pub(crate) fn agent_set(
        &mut self,
        field: AgentField,
        text: &str,
    ) -> Result<Vec<Effect>, String> {
        let e = endpoint(self);
        let text = text.trim();
        let tokens = || {
            if text.is_empty() {
                Ok(None)
            } else {
                text.parse::<u32>()
                    .ok()
                    .filter(|n| *n > 0)
                    .map(Some)
                    .ok_or_else(|| tr("Type a number of tokens, or nothing.").to_string())
            }
        };
        match field {
            AgentField::BaseUrl => self.agent_save(
                Endpoint {
                    base_url: text.to_string(),
                    ..e
                },
                None,
            ),
            AgentField::Model => self.agent_save(
                Endpoint {
                    model: text.to_string(),
                    ..e
                },
                None,
            ),
            AgentField::Key => self.agent_save(e, Some(text.to_string())),
            AgentField::Context => self.agent_save(
                Endpoint {
                    context_size: tokens()?,
                    ..e
                },
                None,
            ),
            AgentField::CompactAt => self.agent_save(
                Endpoint {
                    compact_at: tokens()?,
                    ..e
                },
                None,
            ),
        }
        Ok(vec![])
    }
}
