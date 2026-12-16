//! The agent of the vault, as the core knows it: who holds it (`Host`).
//!
//! The core talks to no model. That is done by what a frontend installs as `Core::agent`
//! (`notes-agent`, which works on the public interface of the core alone, as `notes-script`
//! does for the scripts). The core lets it work once a frame (`Core::tick`): what the model
//! asks of the vault is answered there, on the thread the core lives on.
use crate::app::Core;
use crate::vault::{Docs, Effect};
use std::time::Instant;

/// What the user answers when the agent asks before it changes the vault
/// (`Command::AgentDecide`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    /// not this: the model is told, and goes on without it
    Reject,
    /// this once
    Allow,
    /// this and every later change of its kind, until this session ends
    AllowSession,
    /// this and every later change of its kind in this vault, until taken back in the settings
    AllowAlways,
}

/// Why the model was not asked (`Host::ask_once`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unasked {
    /// not yet: the agent is getting ready (its key is being read from the password
    /// store). Asked again in a later frame, it may be.
    NotYet,
    /// there is nobody to ask: no endpoint is set up, or it is known to be out of reach
    Nobody,
}

/// What holds the agent for the core, installed by the frontend (`Core::agent`). The core
/// tells it what the commands ask (`Command::AgentSend`…) and lets it work once a frame
/// (`Core::tick`). While it is asked, the core holds none (`Core::agent` is empty), as with
/// `crate::script::Host`.
pub trait Host: std::any::Any {
    /// Once a frame: take in what the model sent, and answer what it asked of the vault.
    fn pump(&mut self, core: &mut Core, now: Instant, docs: &mut dyn Docs, out: &mut Vec<Effect>);
    /// Another vault is opened: the turn that runs is ended, and nothing of the last vault
    /// is sent on. Its session stays that vault's, also where it could not be kept yet.
    fn clear(&mut self);
    /// The user sends `text` to the model, with the note they are looking at, the line their
    /// cursor is in and what is selected, where that goes with it. While a turn runs the
    /// message waits for its end. Nothing happens where it cannot be sent (no endpoint, one
    /// out of reach).
    fn send(
        &mut self,
        core: &mut Core,
        text: String,
        note: Option<std::path::PathBuf>,
        line: Option<usize>,
        selection: String,
    );
    /// A message can be sent: an endpoint is set up, and not known to be out of reach.
    fn ready(&self) -> bool;
    /// An endpoint is set up, whether it can be reached or not.
    fn set_up(&self) -> bool;
    /// Stop the turn that runs.
    fn stop(&mut self);
    /// Keep now what was said and is not kept yet, with no later try to wait for (the app
    /// is about to end): the session there is, and those of vaults that were left before
    /// they could be kept. Why not, where one could not be.
    fn keep(&mut self) -> Result<(), String>;
    /// The last try to keep what was said failed, and none went through since.
    fn unkept(&self) -> bool;
    /// Start a new session. The one there is stays kept; where it cannot be kept, it stays
    /// the one there is, and the user is told (`out`). Whether there is a new one.
    fn new_session(&mut self, out: &mut Vec<Effect>) -> bool;
    /// The user's word on the change the agent asks for.
    fn decide(
        &mut self,
        core: &mut Core,
        answer: Answer,
        docs: &mut dyn Docs,
        out: &mut Vec<Effect>,
    );
    /// The user's answer to what the agent's code asks them.
    fn answer(
        &mut self,
        core: &mut Core,
        answer: String,
        docs: &mut dyn Docs,
        out: &mut Vec<Effect>,
    );
    /// Go on with the session kept under the name `id`, as `new_session` starts one.
    fn resume(&mut self, core: &mut Core, id: &str, out: &mut Vec<Effect>);
    /// The session kept under the name `id` is called `title`.
    fn rename(&mut self, core: &mut Core, id: &str, title: &str, out: &mut Vec<Effect>);
    /// The session kept under the name `id` is kept no longer. Where it cannot be taken
    /// away it stays as it is, and the user is told (`out`).
    fn delete(&mut self, core: &mut Core, id: &str, out: &mut Vec<Effect>);
    /// Ask again for the answer to the last message of the user.
    fn retry(&mut self, core: &mut Core);
    /// The message of the user at place `item` of the session is `text`, and is sent again.
    fn resend(&mut self, core: &mut Core, item: usize, text: String);
    /// Summarise the older turns of the session now.
    fn compact(&mut self, core: &mut Core);
    /// The model asked from the next message of this session on; empty: the one of the settings.
    fn set_model(&mut self, model: String);
    /// The session as a note: the name it is given, and its text as Markdown. None where
    /// there is nothing to save.
    fn transcript(&self) -> Option<(String, String)>;
    /// What the model answered last, as Markdown.
    fn last_answer(&self) -> Option<String>;
    /// Ask the model one thing, beside the session: `system` says what it is to do, `prompt`
    /// is what it is given. Nothing of it is part of the session — no message, no title,
    /// nothing counted to its context, nothing kept — and it does not wait for a turn that
    /// runs: it is a request of its own, on a thread of its own. Asked by parts of the app
    /// that want a few words of the model (a commit message).
    ///
    /// What comes back is the ticket the answer is taken with (`take_once`), by whoever
    /// asked, in a frame after the frontend was woken. Or why nothing was sent (`Unasked`).
    fn ask_once(&mut self, core: &Core, system: String, prompt: String) -> Result<u64, Unasked>;
    /// The answer to what was asked under `ticket`, once it is there: the model's words, or
    /// why there are none. Given once; none: not yet (or no such ticket).
    fn take_once(&mut self, ticket: u64) -> Option<Result<String, String>>;
    /// What was asked under `ticket` is wanted no more: its request is ended, and its
    /// answer is given to nobody.
    fn drop_once(&mut self, ticket: u64);
}

impl Core {
    /// Ask what holds the agent (`Core::agent`), which is handed the core meanwhile.
    pub(crate) fn with_agent(&mut self, f: impl FnOnce(&mut dyn Host, &mut Core)) {
        if let Some(mut host) = self.agent.take() {
            f(host.as_mut(), self);
            self.agent = Some(host);
        }
    }

    /// Save the session of the agent as a note at the top of the vault, and show it.
    pub(crate) fn save_agent_session(&mut self, docs: &mut dyn Docs, out: &mut Vec<Effect>) {
        let Some((name, text)) = self.agent.as_ref().and_then(|a| a.transcript()) else {
            return out.push(Effect::Error {
                msg: crate::i18n::tr("There is no session of the agent to save yet.").to_string(),
                file: None,
            });
        };
        let Some(folder) = self.vault.folder().map(std::path::Path::to_path_buf) else {
            return;
        };
        // (never over a file that is there: the next free name)
        let free = (1..1000)
            .map(|i| {
                if i == 1 {
                    format!("{name}.md")
                } else {
                    format!("{name} {i}.md")
                }
            })
            .map(std::path::PathBuf::from)
            .find(|rel| std::fs::symlink_metadata(folder.join(rel)).is_err());
        let Some(rel) = free else { return };
        let fx = self.vault.create(&rel, &text, docs);
        self.settle_into(fx, docs, out);
    }

    /// Insert what the agent answered last into the note shown, before line `at` (none: at
    /// its end).
    pub(crate) fn insert_agent_answer(
        &mut self,
        at: Option<usize>,
        docs: &mut dyn Docs,
        out: &mut Vec<Effect>,
    ) {
        let tr = crate::i18n::tr;
        let Some(text) = self.agent.as_ref().and_then(|a| a.last_answer()) else {
            return out.push(Effect::Error {
                msg: tr("The agent has not answered anything yet.").to_string(),
                file: None,
            });
        };
        let Some(rel) = self
            .ws
            .current()
            .filter(|rel| self.vault.note(rel).is_some())
        else {
            return out.push(Effect::Error {
                msg: tr("Open a note first: the answer is inserted into the note shown.")
                    .to_string(),
                file: None,
            });
        };
        let fx = self.vault.insert_text(&rel, at, &text, docs);
        self.settle_into(fx, docs, out);
    }
}
