//! The agent of the vault, as the core knows it: who holds it (`Host`).
//!
//! The core talks to no model. That is done by what a frontend installs as `Core::agent`
//! (`notes-agent`, which works on the public interface of the core alone, as `notes-script`
//! does for the scripts). The core lets it work once a frame (`Core::tick`): what the model
//! asks of the vault is answered there, on the thread the core lives on.
use crate::app::Core;
use crate::vault::{Docs, Effect};
use std::time::Instant;

/// What holds the agent for the core, installed by the frontend (`Core::agent`). While it is
/// asked, the core holds none (`Core::agent` is empty), as with `crate::script::Host`.
pub trait Host: std::any::Any {
    /// Once a frame: take in what the model sent, and answer what it asked of the vault.
    fn pump(&mut self, core: &mut Core, now: Instant, docs: &mut dyn Docs, out: &mut Vec<Effect>);
    /// Another vault is opened: the turn that runs is ended, and nothing of the last vault
    /// is sent on.
    fn clear(&mut self);
}

impl Core {
    /// Ask what holds the agent (`Core::agent`), which is handed the core meanwhile.
    pub(crate) fn with_agent(&mut self, f: impl FnOnce(&mut dyn Host, &mut Core)) {
        if let Some(mut host) = self.agent.take() {
            f(host.as_mut(), self);
            self.agent = Some(host);
        }
    }
}
