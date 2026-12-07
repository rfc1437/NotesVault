//! The app without its frontend: the settings, the open vault, what is open in it
//! (`Workspace`) and the vaults the app knows. A frontend makes one `Core`, starts it
//! (`start`), runs the user's commands on it (`run`), lets it look at the disk and save once a
//! frame (`tick`), and saves it when it quits (`save`, `shutdown`; `end` where it ends
//! without a choice); what it shows beside the core follows the `Effect`s these return. What
//! it holds of the open canvases and bases it lends to each call (`Docs`).
use crate::command::Command;
use crate::i18n::{self, tr};
use crate::md;
use crate::paths::inside;
use crate::settings::{self, Settings, Store};
use crate::vault::{AUTOSAVE, Docs, Effect, Vault};
use crate::workspace::{Mode, Tab, TabS, Workspace};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

#[cfg(test)]
mod tests;

pub struct Core {
    /// the open vault (none: `root` is `None`): its files, what is read from them, and what
    /// its saves keep
    pub vault: Vault,
    /// the tabs of the open vault, their history, recent files and bookmarks
    pub ws: Workspace,
    /// known vaults (shown in the vault switcher and manager)
    pub vaults: Vec<PathBuf>,
    /// the open tabs of each vault (`Workspace::session`)
    pub sessions: HashMap<PathBuf, String>,
    /// saved layouts by name
    pub workspaces: BTreeMap<String, String>,
    /// the layout loaded or saved last
    pub workspace: String,
    /// the shared settings as last loaded or saved (`restore`), and where they are saved:
    /// none in a test or a screenshot run
    pub stored: Settings,
    pub store: Option<Store>,
    /// called on the watcher thread when the vault changed on disk: wakes the frontend
    pub wake: fn(),
    /// another vault was opened in this call: the frontend shows nothing more of the last one
    /// (`Effect::Opened`), so what it shows elsewhere keeps nothing open
    fresh: bool,
    /// why the last save could not write the settings and the tabs (`settings_error`)
    settings_error: Option<String>,
    /// a save found the settings locked by another program, and is tried again (`tick`):
    /// since when, and whether its failure is told at each try (`store_into`)
    settings_wait: Option<(Instant, bool)>,
    /// what runs the scripts of the vault (`crate::script::Host`), installed by the frontend;
    /// none: the commands that run a script do nothing
    pub scripts: Option<Box<dyn crate::script::Host>>,
    /// what holds the agent of the vault (`crate::agent::Host`), installed by the frontend;
    /// none: there is no agent
    pub agent: Option<Box<dyn crate::agent::Host>>,
    /// what does git for the vault (`crate::git::Host`), installed by the frontend; none:
    /// there is no git
    pub git: Option<Box<dyn crate::git::Host>>,
    /// what the start made of the settings by itself (`restore_into`), which is no change
    /// to save while nothing else is changed (`keep`); none once something was
    shown: Option<Shown>,
}

/// What a start shows of the settings where that is not what they hold: the recent files and
/// the vaults that are there now (one on a drive that is not plugged in is not), and the
/// tabs that came back of those saved (a file that is gone has none; a vault without saved
/// tabs shows its first note). None of that is the user's doing, and by itself it is
/// nothing to save: while the settings differ from the ones loaded (`held`) in this alone,
/// they stay as they were loaded (`Core::keep`), so that a run in which nothing was done
/// writes nothing, and a quit right after a start is not held back for a save that cannot
/// be made. With the first change that is the user's (a note opened, a tab closed, a
/// preference, a vault, the recent files cleared), this is over: the settings are written
/// as they are shown, as ever.
struct Shown {
    /// the settings as they were loaded
    held: Settings,
    /// the recent files as the start showed them
    recent: Vec<PathBuf>,
    /// the known vaults as the start showed them (without one the start was asked for
    /// that was new to them: that is the user's)
    vaults: Vec<PathBuf>,
    /// the vault the settings named as open last, and its tabs as the start brought them
    /// back (`Workspace::session`)
    session: Option<(PathBuf, String)>,
    /// the path the vault the settings named as open last is kept under (`Core::vault_at`):
    /// the settings may name it by another spelling of its folder, and that it is open
    /// under this one is no change of the user's
    own: Option<PathBuf>,
}

/// How long until a save that found the settings locked is tried again (`Core::tick`).
pub const SETTINGS_RETRY: Duration = Duration::from_millis(20);

/// What came of quitting (`Core::shutdown`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Quit {
    /// all is saved: the frontend ends
    Saved,
    /// an edit could be saved nowhere, not even as a draft: the frontend stays, and holds it
    Edits,
    /// the edits are safe, but the settings and the tabs could not be written (`Core::settings_error`)
    Settings,
    /// the edits are safe, and another program is writing the settings just now: the save is
    /// tried again shortly (`Core::tick`, without waiting in it), and the frontend stays
    /// meanwhile, taking input. Once that is over (`Core::settings_waiting`) the settings
    /// are written, or could not be (`Core::settings_error`).
    Waiting,
    /// all else is safe, but what was said to the agent could not be kept (`agent::Host::keep`)
    Sessions,
}

/// What ending the frontend now would lose (`Core::at_stake`): what the user is shown before
/// they say to quit all the same, and all that this word is given for (`Core::leave`). A
/// loss of the same kind in another file is another loss, and so is one that came to it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Loss {
    /// the files with a pending edit that could be kept nowhere, in the order of their paths
    pub edits: Vec<PathBuf>,
    /// the settings and the open tabs are not written
    pub settings: bool,
    /// what was said to the agent since its sessions were last kept is not written
    pub sessions: bool,
}

impl Loss {
    pub fn is_empty(&self) -> bool {
        self.edits.is_empty() && !self.settings && !self.sessions
    }

    /// Nothing is lost by this that is not lost by `agreed` as well.
    pub fn within(&self, agreed: &Loss) -> bool {
        (!self.settings || agreed.settings) && (!self.sessions || agreed.sessions) && self.edits.iter().all(|rel| agreed.edits.contains(rel))
    }

    /// As what a quit is held back for it: for the edits where there are any (the settings
    /// and the sessions of the agent may be lost beside them), else for the settings, else
    /// for the sessions.
    pub fn held_as(&self) -> Quit {
        if !self.edits.is_empty() {
            Quit::Edits
        } else if self.settings {
            Quit::Settings
        } else if self.sessions {
            Quit::Sessions
        } else {
            Quit::Saved
        }
    }
}

/// What came of ending without a choice (`Core::end`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ended {
    /// every pending edit is saved or has a copy that outlasts the program
    pub kept: bool,
    /// where not: what was said of the edits (each names its file and the system's reason)
    pub lost: Vec<String>,
    /// why the settings and the tabs could not be written, where they could not
    pub settings: Option<String>,
    /// why what was said to the agent could not be kept, where it could not
    pub sessions: Option<String>,
}

impl Default for Core {
    fn default() -> Self {
        Core { vault: Vault::default(), ws: Workspace::default(), vaults: vec![], sessions: HashMap::new(), workspaces: BTreeMap::new(), workspace: String::new(), stored: Settings::default(), store: None, wake: || {}, fresh: false, settings_error: None, settings_wait: None, scripts: None, agent: None, git: None, shown: None }
    }
}

/// The data folder the app had under its old name. In tests, one inside the test's own.
fn old_data_dir() -> Option<PathBuf> {
    #[cfg(any(test, feature = "test-hooks"))]
    return settings::data_dir().map(|d| d.join(settings::OLD_APP_ID));
    #[cfg(not(any(test, feature = "test-hooks")))]
    settings::storage_dir(settings::OLD_APP_ID)
}

impl Core {
    /// Settings used to live under the old name "Notizen"; copy them over once.
    pub fn adopt_old_name() {
        if let (Some(new), Some(old)) = (settings::data_dir(), old_data_dir()) {
            settings::adopt_old_name(&old, &new);
        }
    }

    /// The settings of the last run and where they are kept: a warning about a damaged file
    /// printed, and the language they name made the one of the interface.
    pub fn open_store() -> (Option<Store>, Settings) {
        let (store, stored, warning) = Core::load_store();
        if let Some(w) = warning {
            eprintln!("{w}");
        }
        (store, stored)
    }

    /// `open_store`, the warning about a damaged file handed back in place of printed: for
    /// a frontend whose screen is not the one such a line can be read on (a terminal that
    /// draws on it), to show or print when it can be read.
    pub fn load_store() -> (Option<Store>, Settings, Option<String>) {
        let (store, stored, warning) = match Store::app() {
            Some(mut store) => {
                let (stored, origin) = store.load();
                (Some(store), stored, origin.warning())
            }
            None => (None, Settings::default(), None),
        };
        i18n::set_lang(stored.language);
        (store, stored, warning)
    }

    /// Start: the settings of the last run (`adopt_old_name`, `open_store`), and the vault
    /// open then with its tabs.
    pub fn start(&mut self, docs: &mut dyn Docs) -> Vec<Effect> {
        let (warning, fx) = self.start_on(None, docs);
        if let Some(w) = warning {
            eprintln!("{w}");
        }
        fx
    }

    /// `start`, on the vault at `vault` where one is named: that one is opened with its tabs
    /// in place of the one open last, which is not opened at all (nothing of it is read,
    /// recovered or written). Where the named one cannot be opened, none is open after this
    /// (`Vault::root`), and the effects say why. Nothing is printed: the warning about
    /// damaged settings (`load_store`) comes first, for the caller to show.
    pub fn start_on(&mut self, vault: Option<PathBuf>, docs: &mut dyn Docs) -> (Option<String>, Vec<Effect>) {
        Core::adopt_old_name();
        let (store, stored, warning) = Core::load_store();
        self.store = store;
        (warning, self.call(|c, out| c.restore_into(stored, vault, docs, out)).1)
    }

    /// Take the shared settings loaded at the start, and open the vault they name with its tabs.
    pub fn restore(&mut self, s: Settings, docs: &mut dyn Docs) -> Vec<Effect> {
        self.call(|c, out| c.restore_into(s, None, docs, out)).1
    }

    /// `named`: the vault to open in place of the one the settings name as open last.
    fn restore_into(&mut self, s: Settings, named: Option<PathBuf>, docs: &mut dyn Docs, out: &mut Vec<Effect>) {
        self.ws.default_mode = if s.source_mode { Mode::Source } else { Mode::Live };
        self.ws.default_reading = s.reading;
        self.vault.config.take(&s);
        crate::content::set_limits(s.limits);
        self.workspaces = s.workspaces.clone();
        self.ws.bookmarks = s.bookmarks.clone();
        self.vaults = s.vaults.iter().filter(|v| v.is_dir()).cloned().collect();
        // (each where its vault's folder is, `recent_file`: one opened through a link that
        // leads elsewhere by now is still there)
        self.ws.recent = s.recent.iter().filter(|p| self.recent_file(p).exists()).cloned().collect();
        // (each by the path its folder is kept under, whatever it is spelled as here: `vault_at`)
        let own = s.vault.clone().filter(|v| v.is_dir()).map(|v| self.vault_at(&v));
        let asked = named.or_else(|| s.vault.clone()).filter(|v| v.is_dir());
        let last = asked.as_ref().map(|v| self.vault_at(v));
        let mut shown = Shown { held: s.clone(), recent: self.ws.recent.clone(), vaults: self.vaults.clone(), session: None, own: own.clone() };
        if let Some(v) = &last
            && !self.vaults.contains(v) {
                self.vaults.push(v.clone());
                // (the vault open last, back in the list; one the user named is their change)
                if own.as_ref() == Some(v) {
                    shown.vaults.push(v.clone());
                }
            }
        for v in &self.vaults {
            // (an earlier version kept them under the text of the path, whatever the path)
            if let Some(text) = s.sessions.get(v).or_else(|| s.sessions.get(Path::new(&*v.to_string_lossy()))) {
                self.sessions.insert(v.clone(), text.clone());
            }
        }
        self.stored = s;
        if let (Some(v), Some(asked)) = (last, asked) {
            // (asked for as it was spelled: what was kept under that spelling is found too)
            if self.switch_into(asked, docs, out) && own.as_ref() == Some(&v) {
                // (under the path its tabs are kept by: `keep_session`)
                let at = if self.vault.foreign() { self.vault.key() } else { v };
                shown.session = Some((at, self.ws.session()));
            }
        }
        self.shown = Some(shown);
    }

    /// What the core holds put into the settings as loaded (`stored`): the sessions of vaults
    /// that are not open in this run stay, as do the keys this version does not know. Where
    /// that changes nothing of the settings as they were loaded but what the start made of
    /// them by itself (`Shown`), they stay as they were loaded: there is nothing to save.
    pub fn keep(&mut self) {
        let s = &mut self.stored;
        if let Some(v) = &self.vault.root {
            s.vault = Some(v.clone());
        }
        s.vaults = self.vaults.clone();
        for (k, text) in &self.sessions {
            // (found as `restore_into` finds it: one an earlier version kept under the text
            // of the path stays there while it is the same)
            let held = s.sessions.get(k).or_else(|| s.sessions.get(Path::new(&*k.to_string_lossy())));
            if held != Some(text) {
                s.sessions.insert(k.clone(), text.clone());
            }
        }
        s.source_mode = self.ws.default_mode == Mode::Source;
        s.reading = self.ws.default_reading;
        let open = self.vault.root.is_some().then(|| self.vault.key());
        self.vault.config.keep(s, open.as_deref());
        s.workspaces = self.workspaces.clone();
        // (a language this version does not have is shown as the last one it has, and stays)
        if i18n::lang() != s.language.min(i18n::LANGUAGES.len() - 1) {
            s.language = i18n::lang();
        }
        s.recent = self.ws.recent.clone();
        s.bookmarks = self.ws.bookmarks.clone();
        let Some(shown) = &self.shown else { return };
        // the same without what the start made of them by itself: the lists and the tabs
        // that are still as it showed them, as the settings held them
        let mut as_held = s.clone();
        if self.vaults == shown.vaults {
            as_held.vaults = shown.held.vaults.clone();
        }
        if self.ws.recent == shown.recent {
            as_held.recent = shown.held.recent.clone();
        }
        // (the vault open last, open again: named as the settings named it)
        if shown.own.is_some() && s.vault == shown.own {
            as_held.vault = shown.held.vault.clone();
        }
        if let Some((v, tabs)) = &shown.session
            && s.sessions.get(v) == Some(tabs)
        {
            match shown.held.sessions.get(v) {
                Some(held) => as_held.sessions.insert(v.clone(), held.clone()),
                None => as_held.sessions.remove(v),
            };
        }
        if as_held == shown.held {
            *s = as_held;
        } else {
            self.shown = None; // (the user changed something: all of it is written as it is)
        }
    }

    /// The tabs of the open vault put where the settings take them from (`sessions`, `keep`):
    /// restored on the next start. Under the path the vault is kept by; where what is kept
    /// under that path is another folder's (`Vault::foreign`), under this vault's own
    /// (`Vault::key`), and the tabs of that folder stay as they are.
    fn keep_session(&mut self) {
        if self.vault.root.is_some() {
            self.sessions.insert(self.vault.key(), self.ws.session());
        }
    }

    /// Save: the pending edits, the tabs of the open vault, and the settings (`keep`, then
    /// the store).
    ///
    /// The user is told where the settings could not be written (and `settings_error` says
    /// so until a save writes them): the edits are saved all the same, and the next save
    /// tries again. Where another program is writing the settings just now, nothing waits
    /// here for it: the save of the settings is tried again shortly (`settings_waiting`,
    /// `tick`), and only told as failed once that went on for too long.
    pub fn save(&mut self, docs: &mut dyn Docs) -> Vec<Effect> {
        self.save_telling(docs, true, None)
    }

    /// `save`, as a frontend does it by itself every so often: a failure to write the
    /// settings is told when it is new, and not again at each try while it lasts.
    pub fn save_in_background(&mut self, docs: &mut dyn Docs) -> Vec<Effect> {
        self.save_telling(docs, false, None)
    }

    /// `save`, by a frontend that cannot look again: it is about to be stopped, and may
    /// never be continued. A lock another program holds on the settings is waited for here
    /// (for as long as `settings::LOCK_WAIT` at most).
    pub fn save_at_once(&mut self, docs: &mut dyn Docs) -> Vec<Effect> {
        self.save_telling(docs, true, Some(settings::LOCK_WAIT))
    }

    /// Why the last save could not write the settings and the tabs; none once one did.
    pub fn settings_error(&self) -> Option<&str> {
        self.settings_error.as_deref()
    }

    /// A save found the settings locked by another program and is tried again (`tick`):
    /// neither written nor failed yet.
    pub fn settings_waiting(&self) -> bool {
        self.settings_wait.is_some()
    }

    fn save_telling(&mut self, docs: &mut dyn Docs, again: bool, wait: Option<Duration>) -> Vec<Effect> {
        let mut out = self.flush(docs);
        self.settings_into(again, wait, &mut out);
        out
    }

    /// The part of a save that is not the edits: the tabs of the open vault (`keep_session`)
    /// and the settings (`store_into`).
    fn settings_into(&mut self, again: bool, wait: Option<Duration>, out: &mut Vec<Effect>) {
        self.keep_session();
        self.store_into(again, wait, Instant::now(), out);
    }

    /// What the core holds put into the settings (`keep`) and those written (the store).
    /// Where they could not be, `settings_error` says why until a save writes them, and the
    /// user is told (`Effect::SettingsError`): at each try (`again`), or when the failure is
    /// a new one.
    ///
    /// A lock another program holds is waited for here only by a caller that cannot look
    /// again (`wait`: for as long at most, and the save has failed where it is held for all
    /// of that). For any other it is waited for no longer than two saves that meet need
    /// (`settings::LOCK_MOMENT`, once: not again while it is known to be held), and
    /// nothing is told yet: `settings_wait` says since when (`now`) the save waits, the
    /// frontend is asked to look again shortly, and the try made then (`tick`) is this one
    /// again. Once that went on for `settings::LOCK_WAIT`, the save has failed as one that
    /// waited here for as long. No try writes without the lock.
    fn store_into(&mut self, again: bool, wait: Option<Duration>, now: Instant, out: &mut Vec<Effect>) {
        self.keep();
        let again = again || self.settings_wait.is_some_and(|(_, again)| again);
        // (a moment, as two saves that meet need; none once the lock is known to be held)
        let within = wait.unwrap_or(if self.settings_wait.is_some() { Duration::ZERO } else { settings::LOCK_MOMENT });
        let tried = match self.store.as_mut() {
            Some(store) => store.save_within(&self.stored, within),
            None => Ok(Some(false)),
        };
        let failed = match tried {
            Ok(Some(_)) => None,
            Ok(None) if wait.is_none() => {
                let since = self.settings_wait.map_or(now, |(since, _)| since);
                if now.saturating_duration_since(since) < settings::LOCK_WAIT {
                    self.settings_wait = Some((since, again));
                    out.push(Effect::WakeAfter(SETTINGS_RETRY));
                    return;
                }
                Some(settings::BUSY.to_string())
            }
            Ok(None) => Some(settings::BUSY.to_string()),
            Err(e) => Some(e.to_string()),
        };
        self.settings_wait = None;
        if let Some(e) = failed.as_ref().filter(|e| again || self.settings_error.as_ref() != Some(*e)) {
            out.push(Effect::SettingsError(format!("{} ({e})", tr("The settings could not be saved."))));
        }
        if failed.is_none() && self.settings_error.is_some() {
            out.push(Effect::SettingsWritten);
        }
        self.settings_error = failed;
    }

    /// Quit: all is saved (`save`), and what a save cannot write (the write fails, or a
    /// conflict about the file waits for its answer) is kept in a copy that outlasts the
    /// program (`keep_pending`). Anything but `Quit::Saved` is told to the user, and the
    /// frontend stays: an edit could be kept nowhere (the settings are not written then), or
    /// the settings and the tabs could not be written, or another program is writing them
    /// just now (`Quit::Waiting`: nothing waits here, the frontend looks again). Nothing is
    /// given up by a quit that is held back: every edit is pending as it was, with its
    /// conflict, its canvas and its text, also one whose copy was written, until the
    /// frontend ends for good. Quitting again tries all of it again; a copy made before
    /// stands for the same text then.
    ///
    /// What was said to the agent is kept with it, whatever comes of the rest (its sessions,
    /// also those of vaults that were left: `agent::Host::keep`, which does not wait for its
    /// next try): where it cannot be, and all else is safe, that is what the quit is held
    /// back for (`Quit::Sessions`).
    pub fn shutdown(&mut self, docs: &mut dyn Docs) -> (Quit, Vec<Effect>) {
        let (kept, mut out) = self.keep_pending(docs);
        let sessions = self.keep_sessions(&mut out);
        if !kept {
            return (Quit::Edits, out);
        }
        out.extend(self.save(docs));
        let quit = if self.settings_wait.is_some() {
            Quit::Waiting
        } else if self.settings_error.is_some() {
            Quit::Settings
        } else if sessions.is_some() {
            Quit::Sessions
        } else {
            Quit::Saved
        };
        (quit, out)
    }

    /// The frontend ends whatever comes of it, with no one to ask (the terminal is gone, a
    /// signal to end) or by the user's word to quit all the same: there is no later try, so
    /// each of the two is tried for itself, and neither is given up for the other. The
    /// pending edits are saved or kept in a copy (`keep_pending`: one try, and what is said
    /// of the edits is what came of that try); and the tabs and the settings are written
    /// (they alone, `settings_into`: the edits are not saved a second time), also where an
    /// edit could be kept nowhere; and so is what was said to the agent (`keep_sessions`).
    /// What failed of any is said (`Ended`), all where all did.
    ///
    /// `wait`: how long a lock another program holds on the settings is waited for here, at
    /// most. Nothing looks again after this (`settings_waiting` is over): where the lock is
    /// held for all of that, the settings are not written, and that is said. The caller
    /// names what it can wait: the time it has left to end in, or as good as none where the
    /// user said to quit all the same.
    pub fn end(&mut self, wait: Duration, docs: &mut dyn Docs) -> (Ended, Vec<Effect>) {
        let (kept, mut out) = self.keep_pending(docs);
        let lost = if kept { vec![] } else { out.iter().filter_map(|e| if let Effect::Error { msg, .. } = e { Some(msg.clone()) } else { None }).collect() };
        let sessions = self.keep_sessions(&mut out);
        self.settings_into(true, Some(wait), &mut out);
        (Ended { kept, lost, settings: self.settings_error.clone(), sessions }, out)
    }

    /// What was said to the agent is kept now (`agent::Host::keep`). Why not, where it
    /// could not be: also told to the user.
    fn keep_sessions(&mut self, out: &mut Vec<Effect>) -> Option<String> {
        let why = self.agent.as_mut()?.keep().err()?;
        out.push(Effect::Error { msg: crate::i18n::tr("The session of the agent could not be kept ({}). Quitting now loses what was said in it since it was last kept.").replace("{}", &why), file: None });
        Some(why)
    }

    /// What ending the frontend now would lose, from what the core holds (the disk is not
    /// read, as for `quit_held`): the files whose pending edit has no copy that outlasts the
    /// program, as the last try to keep them left it (`shutdown`, `end`, `keep_pending`),
    /// whether the settings and the tabs are unwritten (their last save failed, or still
    /// waits for another program), and whether what was said to the agent is not kept (its
    /// last try failed). What a frontend shows with the question about a quit held back.
    pub fn at_stake(&self, docs: &dyn Docs) -> Loss {
        Loss { edits: self.vault.uncopied_files(docs), settings: self.settings_error.is_some() || self.settings_wait.is_some(), sessions: self.sessions_unkept() }
    }

    fn sessions_unkept(&self) -> bool {
        self.agent.as_ref().is_some_and(|a| a.unkept())
    }

    /// The user said to quit all the same, and said so to `agreed`: what they were shown
    /// that it loses. All of it is tried once more (`end`, which waits for a lock on the
    /// settings no longer than two saves that meet need: it is the user's word), and what
    /// is lost now is held against what they agreed to. Only where nothing is lost beyond
    /// that (`Loss::within`: less is fine, the obstacle may be gone) may the frontend end.
    /// Else it stays (`Err`: what would be lost now, to ask about anew): an edit that was
    /// safe when the question was asked and is not any more (its copy went, and no new one
    /// can be made), another file than the one named, settings that could not be written
    /// after all. Nothing is given up by a leave that is refused: every edit stays pending.
    pub fn leave(&mut self, agreed: &Loss, docs: &mut dyn Docs) -> (Result<(), Loss>, Vec<Effect>) {
        let (_, out) = self.end(settings::LOCK_MOMENT, docs);
        let now = self.at_stake(&*docs);
        (if now.within(agreed) { Ok(()) } else { Err(now) }, out)
    }

    /// The pending edits saved (`flush`), and of each one a save cannot write a copy kept
    /// where it outlasts the program (`Vault::keep_copies`: a draft next to the file, else a
    /// snapshot). The edits stay pending here, their conflicts open. False when one could be
    /// kept nowhere.
    pub fn keep_pending(&mut self, docs: &mut dyn Docs) -> (bool, Vec<Effect>) {
        self.call(|c, out| {
            c.flush_into(docs, out);
            let (kept, fx) = c.vault.keep_copies(&*docs);
            c.settle_into(fx, docs, out);
            kept
        })
    }

    /// A quit that was held back is still held for its reason: a pending edit has no copy
    /// that outlasts the program (`Quit::Edits`: `Vault::uncopied`, from what is held here,
    /// without reading the disk), the settings are not written (`Quit::Settings`), or the
    /// save of the settings still waits for another program (`Quit::Waiting`), or what was
    /// said to the agent is not kept (`Quit::Sessions`). False once
    /// that is over (the save went through meanwhile, the edit was saved or answered):
    /// there is nothing left to ask about. (After `Quit::Waiting` the settings are written,
    /// or could not be: `settings_error`.)
    pub fn quit_held(&self, quit: Quit, docs: &dyn Docs) -> bool {
        match quit {
            Quit::Saved => false,
            Quit::Edits => self.vault.uncopied(docs),
            Quit::Settings => self.settings_error.is_some(),
            Quit::Waiting => self.settings_wait.is_some(),
            Quit::Sessions => self.sessions_unkept(),
        }
    }

    /// Once a frame: what other programs changed in the vault (once a burst has settled), a
    /// folder that could not be listed read again when that is due, and the edits saved that
    /// are due by `now` (autosave shortly after the last keystroke; an edit whose conflict
    /// waits for a choice is held back, the others are saved meanwhile). A save of the
    /// settings that found them locked by another program is tried again (`store_into`).
    /// `WakeAfter` says when to look again.
    pub fn tick(&mut self, now: Instant, docs: &mut dyn Docs) -> Vec<Effect> {
        self.call(|c, out| {
            if c.settings_wait.is_some() {
                c.store_into(false, None, now, out);
            }
            let fx = c.vault.take_changes(docs);
            c.settle_into(fx, docs, out);
            c.blind_into(docs, out);
            if c.vault.save_due(now) {
                c.flush_into(docs, out);
            }
            // what the scripts that run printed and asked for since the last frame
            c.with_scripts(|host, c| host.pump(c, now, docs, out));
            // what was read of the repository since then — before the agent's turn: a tool
            // of its that waits for git (what it asked to be read, how a commit ended) is
            // answered in the frame git's worker woke the app for, which is the only one
            // there may be
            c.with_git(|host, c| host.pump(c, now, docs, out));
            // what the model sent and asked of the vault since then
            c.with_agent(|host, c| host.pump(c, now, docs, out));
            if c.vault.saves_waiting() {
                out.push(Effect::WakeAfter(AUTOSAVE));
            }
        })
        .1
    }

    /// Read the vault again once a folder that could not be listed is due for it; while one
    /// is left, look again in a while (`WakeAfter`).
    pub fn retry_blind(&mut self, docs: &mut dyn Docs) -> Vec<Effect> {
        self.call(|c, out| c.blind_into(docs, out)).1
    }

    fn blind_into(&mut self, docs: &mut dyn Docs, out: &mut Vec<Effect>) {
        if self.vault.blind().is_empty() {
            return;
        }
        if self.vault.retry_due(Instant::now()) {
            self.rescan_into(docs, out);
        }
        if !self.vault.blind().is_empty() {
            out.push(Effect::WakeAfter(Duration::from_secs(5)));
        }
    }

    /// Run a command; what came of it, in the order it happened.
    pub fn run(&mut self, cmd: Command, docs: &mut dyn Docs) -> Vec<Effect> {
        self.call(|c, out| c.run_into(cmd, docs, out)).1
    }

    /// What came of a call of the vault made by the frontend itself, with what follows of it
    /// in the core (tabs open what was made or asked for, follow moves, leave files that are
    /// gone; the vault is read again where it says so): for the frontend to take in.
    pub fn settle(&mut self, fx: Vec<Effect>, docs: &mut dyn Docs) -> Vec<Effect> {
        self.call(|c, out| c.settle_into(fx, docs, out)).1
    }

    /// A call from the frontend: what came of it, in order. A vault opened in it leaves
    /// nothing shown elsewhere (`fresh`) for this call only.
    fn call<R>(&mut self, f: impl FnOnce(&mut Core, &mut Vec<Effect>) -> R) -> (R, Vec<Effect>) {
        let mut out = vec![];
        let r = f(self, &mut out);
        self.fresh = false;
        (r, out)
    }

    pub(crate) fn settle_into(&mut self, fx: Vec<Effect>, docs: &mut dyn Docs, out: &mut Vec<Effect>) {
        for e in fx {
            out.push(e.clone());
            match e {
                Effect::Rescan => self.rescan_into(docs, out),
                Effect::Reread => self.reread_into(docs, out),
                Effect::Rescanned => {
                    // a file that is gone leaves its tab; it keeps it while an edit of it
                    // waits to be saved (so does one in a folder that could not be listed:
                    // whether it is gone is not known. A folder, a pipe or a device that took
                    // the place of a file is no file to show.)
                    let vault = &self.vault;
                    self.ws.lose(&|p| vault.lost(p));
                    self.ws.collapsed.retain(|f| vault.folders.contains(f));
                }
                Effect::Moved { from, to } => {
                    let remap = |p: &Path| crate::paths::moved(p, &from, &to);
                    self.ws.moved(&remap);
                    if let Some(host) = &mut self.scripts {
                        host.moved(&remap);
                    }
                    let keys = self.mark_keys();
                    crate::bookmarks::moved_in(&mut self.ws.bookmarks, &keys, &remap);
                }
                Effect::Created(rel) => {
                    let new_tab = !matches!(self.ws.tab(), Tab::Empty);
                    self.open_into(rel, new_tab, docs, out);
                }
                Effect::Open { rel, new_tab } => self.open_into(rel, new_tab, docs, out),
                Effect::Opened { first } => {
                    self.fresh = true;
                    // no script of the last vault runs on in this one
                    if let Some(host) = &mut self.scripts {
                        host.clear();
                    }
                    // nor does a turn of the agent, which was asked about the last one
                    if let Some(host) = &mut self.agent {
                        host.clear();
                    }
                    // and nothing read of the last vault's repository is this one's
                    if let Some(host) = &mut self.git {
                        host.clear();
                    }
                    // ponytail: the session brings back the focused pane's tabs only; save the panes and windows with it if they should return
                    self.ws.tabs.clear();
                    self.ws.hist.clear();
                    (self.ws.active, self.ws.hist_pos) = (0, 0);
                    match first {
                        Some(rel) => {
                            // shown by the app, not opened by the user (and gone again where
                            // the tabs of the vault come back): no recent file of theirs
                            let recent = self.ws.recent.clone();
                            self.open_into(rel, false, docs, out);
                            self.ws.recent = recent;
                        }
                        None => self.ws.tabs.push(TabS::new(Tab::Empty, self.ws.default_mode)),
                    }
                }
                _ => {}
            }
        }
    }

    pub(crate) fn run_into(&mut self, cmd: Command, docs: &mut dyn Docs, out: &mut Vec<Effect>) {
        match cmd {
            Command::Open { rel, new_tab } => self.open_into(rel, new_tab, docs, out),
            Command::OpenAt { rel, line, new_tab } => {
                self.open_into(rel.clone(), new_tab, docs, out);
                // (a line past the end shows the end; a note that did not open shows nothing)
                if let Some(n) = self.vault.note(&rel).filter(|_| self.ws.tab() == Tab::Note(rel.clone())) {
                    let line = line.min(n.text.split('\n').count() - 1);
                    self.line_into(&rel, line, out);
                }
            }
            Command::OpenLink(t) if t.contains('#') => {
                // [[Note#Heading]], [[Note#^block]], [[#Heading]]
                let (file, frag) = t.split_once('#').unwrap_or((&t, ""));
                let rel = if file.trim().is_empty() { self.ws.current() } else { self.vault.resolve(file) };
                match rel {
                    Some(rel) => {
                        self.open_into(rel.clone(), false, docs, out);
                        self.goto_section(&rel, frag, out);
                    }
                    None => self.run_into(Command::OpenLink(file.to_string()), docs, out),
                }
            }
            Command::OpenLink(t) => {
                let fx = self.vault.open_link(&t, docs);
                self.settle_into(fx, docs, out);
            }
            Command::Show { tab, new_tab } => self.show_into(tab, new_tab, true, docs, out),
            Command::NewNote(folder) => {
                let fx = self.vault.new_note(&folder, docs);
                self.settle_into(fx, docs, out);
                let dm = self.ws.default_mode;
                if let Some(t) = self.ws.tabs.get_mut(self.ws.active)
                    && t.mode == Mode::Reading {
                        t.mode = dm;
                    }
            }
            Command::NewCanvas => {
                let fx = self.vault.new_canvas(docs);
                self.settle_into(fx, docs, out);
            }
            Command::NewFolder(parent) => {
                let (_, fx) = self.vault.new_folder(&parent, docs);
                self.settle_into(fx, docs, out);
            }
            Command::NewBase(folder) => {
                let folder = folder.unwrap_or_else(|| self.ws.current().and_then(|c| c.parent().map(Path::to_path_buf)).unwrap_or_default());
                let fx = self.vault.new_base(&folder, docs);
                self.settle_into(fx, docs, out);
            }
            Command::NewTab => {
                self.flush_into(docs, out);
                self.ws.tabs.push(TabS::new(Tab::Empty, self.ws.default_mode));
                self.ws.active = self.ws.tabs.len() - 1;
            }
            Command::Daily => {
                let fx = self.vault.daily_note(docs);
                self.settle_into(fx, docs, out);
            }
            Command::RandomNote => {
                let cur = self.ws.current();
                let fx = self.vault.random_note(cur.as_deref());
                self.settle_into(fx, docs, out);
            }
            Command::UniqueNote => {
                let fx = self.vault.unique_note(docs);
                self.settle_into(fx, docs, out);
            }
            Command::Rename { rel, name } => {
                let fx = self.vault.rename(&rel, &name, docs);
                self.settle_into(fx, docs, out);
            }
            Command::Move { from, to_folder } => {
                let fx = self.vault.move_path(&from, &to_folder, docs);
                self.settle_into(fx, docs, out);
            }
            Command::Trash(rel) => {
                let fx = self.vault.trash(&rel, docs);
                self.settle_into(fx, docs, out);
            }
            Command::ToggleTask { rel, line } => {
                let fx = self.vault.toggle_task(&rel, line, docs);
                self.settle_into(fx, docs, out);
            }
            Command::SetText { rel, text } => self.vault.set_text(&rel, text),
            Command::InsertText { rel, at, text } => {
                let fx = self.vault.insert_text(&rel, at, &text, docs);
                self.settle_into(fx, docs, out);
            }
            Command::InsertTemplate { template, at } => {
                if let Some(rel) = self.ws.current() {
                    let fx = self.vault.insert_template(&rel, &template, at, docs);
                    self.settle_into(fx, docs, out);
                }
            }
            Command::InsertBase { at } => {
                if let Tab::Note(rel) = self.ws.tab() {
                    let body = format!("```base\n{}```", crate::bases::NEW_BASE);
                    let fx = self.vault.insert_text(&rel, at, &body, docs);
                    self.settle_into(fx, docs, out);
                }
            }
            Command::MergeInto(target) => {
                let Some(cur) = self.ws.current() else { return };
                let fx = self.vault.merge_into(&cur, &target, docs);
                self.settle_into(fx, docs, out);
            }
            Command::Extract { rel, range } => {
                if self.vault.note(&rel).is_none() {
                    return;
                }
                let (_, fx) = self.vault.extract(&rel, range, docs);
                self.settle_into(fx, docs, out);
            }
            Command::ToggleBookmark(p) => {
                let p = p.or_else(|| self.ws.current()).unwrap_or_default();
                if p.as_os_str().is_empty() {
                    return;
                }
                let keys = self.mark_keys();
                crate::bookmarks::toggle_in(&mut self.ws.bookmarks, &keys, &p);
            }
            Command::SelectTab(i) => {
                self.flush_into(docs, out);
                out.push(Effect::StopEditing);
                self.ws.active = i.min(self.ws.tabs.len().saturating_sub(1));
            }
            Command::CloseTab(i) => {
                self.flush_into(docs, out);
                out.push(Effect::StopEditing);
                let i = i.unwrap_or(self.ws.active);
                self.ws.take(i);
                self.release(docs);
            }
            Command::MoveTab { from, to } => self.ws.move_tab(from, to),
            Command::Back | Command::Forward => {
                let ws = &self.ws;
                let to = if cmd == Command::Back { ws.hist_pos.checked_sub(1) } else { Some(ws.hist_pos + 1).filter(|i| *i < ws.hist.len()) };
                if let Some(i) = to {
                    self.ws.hist_pos = i;
                    let t = self.ws.hist[i].clone();
                    self.show_into(t, false, false, docs, out);
                }
            }
            Command::ToggleReading => {
                let dm = self.ws.default_mode;
                if let Some(t) = self.ws.tabs.get_mut(self.ws.active) {
                    t.mode = if t.mode == Mode::Reading { dm } else { Mode::Reading };
                }
            }
            Command::ToggleLiveSource => {
                if let Some(t) = self.ws.tabs.get_mut(self.ws.active) {
                    t.mode = if t.mode == Mode::Live { Mode::Source } else { Mode::Live };
                }
            }
            Command::SetMode(m) => {
                if let Some(t) = self.ws.tabs.get_mut(self.ws.active) {
                    t.mode = m;
                }
            }
            Command::SwitchVault(d) => {
                if d.is_dir() {
                    self.switch_into(d, docs, out);
                }
            }
            Command::ForgetVault(d) => {
                // (its own sign-in is not left in the password store with nothing to show it)
                self.vault_sign_out(d.clone(), out);
                self.vaults.retain(|v| *v != d);
                self.sessions.remove(&d);
            }
            Command::CreateVault { parent, name } => match crate::vaults::make(&parent, &name) {
                Some(dir) => {
                    self.switch_into(dir, docs, out);
                }
                None if !name.trim().is_empty() => out.push(Effect::Error { msg: tr("The vault “{}” could not be made there.").replace("{}", name.trim()), file: None }),
                None => {}
            },
            Command::SaveLayout { name, left, right } => {
                let name = name.trim();
                if name.is_empty() {
                    return;
                }
                let w = format!("{left}\t{right}\n{}", self.ws.session());
                self.workspaces.insert(name.to_string(), w);
                self.workspace = name.to_string();
            }
            Command::LoadLayout(name) => {
                self.layout_into(&name, docs, out);
            }
            Command::ClearRecent => {
                // (all of them, also those the start did not show: `Shown`)
                self.ws.recent.clear();
                self.shown = None;
            }
            Command::Reload => {
                // a vault that could not be watched gets its watcher now, if the system allows
                if let (false, Some(v)) = (self.vault.is_watched(), self.vault.folder().map(Path::to_path_buf)) {
                    self.vault.watch_folder(&v, self.wake);
                }
                // Rescan checks every cached base and canvas against disk, preserving its editor.
                self.reread_into(docs, out);
                let t = self.ws.tab();
                self.show_into(t, false, false, docs, out);
            }
            Command::SetProperty { rel, key, value } => self.prop_into(&rel, &key, |_| Some(value), docs, out),
            Command::AddProperty { rel, key } => {
                let key = key.trim().to_string();
                let taken = self.vault.note(&rel).and_then(|n| crate::props::parse(&n.text)).is_some_and(|(ps, _)| ps.iter().any(|p| p.key == key));
                if key.is_empty() || taken {
                    let msg = if key.is_empty() { tr("Type the name of the property.").to_string() } else { tr("The note has a property “{}” already.").replace("{}", &key) };
                    return out.push(Effect::Error { msg, file: None });
                }
                let val = crate::props::blank(&key);
                self.prop_into(&rel, &key, |_| Some(Some(val)), docs, out);
            }
            Command::RetypeProperty { rel, key, to } => self.prop_into(&rel, &key, |old| old.map(|v| Some(crate::props::convert(v, to))), docs, out),
            Command::RestoreSnapshot { rel, text } => {
                let fx = self.vault.restore_snapshot(&rel, &text, docs);
                self.settle_into(fx, docs, out);
            }
            Command::SetPref(p) => self.pref_into(p, out),
            Command::NewScript(folder) => {
                let folder = folder.unwrap_or_else(|| PathBuf::from(crate::script::FOLDER));
                let fx = self.vault.new_script(&folder, docs);
                self.settle_into(fx, docs, out);
            }
            Command::RunScript(rel) => self.run_script_into(rel, docs, out),
            Command::StopScript(rel) => self.stop_script(rel),
            Command::AgentSend { text, note, line, selection } => self.with_agent(|host, c| host.send(c, text, note, line, selection)),
            Command::AgentStop => self.with_agent(|host, _| host.stop()),
            Command::AgentNew => self.with_agent(|host, _| {
                host.new_session(out);
            }),
            Command::AgentDecide(answer) => self.with_agent(|host, c| host.decide(c, answer, docs, out)),
            Command::AgentAnswer(answer) => self.with_agent(|host, c| host.answer(c, answer, docs, out)),
            Command::AgentModel(model) => self.with_agent(|host, _| host.set_model(model)),
            Command::AgentResume(id) => self.with_agent(|host, c| host.resume(c, &id, out)),
            Command::AgentRename { id, title } => self.with_agent(|host, c| host.rename(c, &id, &title, out)),
            Command::AgentDelete(id) => self.with_agent(|host, c| host.delete(c, &id, out)),
            Command::AgentRetry => self.with_agent(|host, c| host.retry(c)),
            Command::AgentResend { item, text } => self.with_agent(|host, c| host.resend(c, item, text)),
            Command::AgentCompact => self.with_agent(|host, c| host.compact(c)),
            Command::GitLog(rel) => self.with_git(|host, c| host.follow(c, rel)),
            Command::GitLogMore => self.with_git(|host, c| host.more(c)),
            Command::GitDiff { rel, rev } => self.with_git(|host, c| host.compare(c, rel, rev)),
            Command::GitDiffKeep(tabs) => self.with_git(|host, _| host.keep_diffs(&tabs)),
            Command::GitChanges(rel) => self.show_changes(rel, docs, out),
            Command::GitCommit { message } => self.git_commit(message, docs, out),
            Command::GitIdentity { name, email } => self.with_git(|host, c| host.identify(c, name, email)),
            Command::GitInit => self.with_git(|host, c| host.init(c)),
            Command::GitMerge => self.git_merge(docs, out),
            Command::GitResolve { rel, anyway } => self.git_resolve(rel, anyway, docs, out),
            Command::GitAbortMerge { expect } => self.git_abort_merge(expect, out),
            Command::GitFetch => self.git_remote(crate::git::Doing::Fetch, None, docs, out),
            Command::GitPush => self.git_remote(crate::git::Doing::Push, None, docs, out),
            Command::GitPull => self.git_remote(crate::git::Doing::Pull, None, docs, out),
            Command::GitCancel => self.with_git(|host, c| host.cancel(c)),
            Command::GitSuggest => self.with_git(|host, c| host.suggest(c, true)),
            Command::GitChat { about } => self.git_chat(about, docs, out),
            Command::GitConflictChat => self.git_conflict_chat(docs, out),
            Command::GitSignIn { host, user, secret } => self.git_sign_in(host, user, secret, out),
            Command::GitSignOut { host } => self.git_sign_out(host, out),
            Command::VaultSignIn { vault, user, secret } => self.vault_sign_in(vault, user, secret, out),
            Command::VaultSignOut { vault } => self.vault_sign_out(vault, out),
            Command::SetVaultFolder { vault, which, folder } => {
                let folder = folder.trim();
                if self.vault.root.as_deref() == Some(vault.as_path()) {
                    let c = &mut self.vault.config;
                    let slot = match which {
                        crate::settings::VaultFolder::Template => &mut c.template_folder,
                        crate::settings::VaultFolder::Attachment => &mut c.attach_folder,
                        crate::settings::VaultFolder::Unique => &mut c.unique_folder,
                    };
                    *slot = folder.to_string();
                } else {
                    self.stored.set_vault_folder(&vault, which, folder);
                }
                self.store_into(true, None, Instant::now(), out);
            }
            Command::GitSetRemote { url } => self.with_git(|host, c| host.set_remote(c, url)),
            Command::AgentSaveNote => self.save_agent_session(docs, out),
            Command::AgentInsert { at } => self.insert_agent_answer(at, docs, out),
            Command::AllowScript { rel, allow } => self.with_scripts(|host, c| host.allow(c, &rel, allow, docs, out)),
            Command::AnswerScript { rel, answer } => self.with_scripts(|host, c| host.answer(c, &rel, answer, docs, out)),
        }
    }

    /// A property of a note changed as `change` says (`Vault::edit_prop`); where the note
    /// stays as it is, the user is told: its properties are kept as they are.
    fn prop_into(&mut self, rel: &Path, key: &str, change: impl FnOnce(Option<&crate::props::Val>) -> Option<Option<crate::props::Val>>, docs: &mut dyn Docs, out: &mut Vec<Effect>) {
        let (edited, fx) = self.vault.edit_prop(rel, key, change, docs);
        self.settle_into(fx, docs, out);
        if !edited {
            out.push(Effect::Error { msg: tr("“{}” cannot be changed here: the properties of this note are kept as they are.").replace("{}", key), file: None });
        }
    }

    /// A preference put where it lives, and the settings saved.
    fn pref_into(&mut self, p: crate::settings::Pref, out: &mut Vec<Effect>) {
        use crate::settings::Pref;
        let c = &mut self.vault.config;
        match p {
            Pref::Reading(on) => self.ws.default_reading = on,
            Pref::SourceMode(on) => self.ws.default_mode = if on { Mode::Source } else { Mode::Live },
            Pref::Readable(on) => self.stored.readable = on,
            Pref::DiffSplit(on) => self.stored.diff_split = on,
            Pref::GitSuggest(on) => self.stored.git_suggest = on,
            Pref::SmartQuotes(on) => self.stored.smart_quotes = on,
            Pref::SmartDashes(on) => self.stored.smart_dashes = on,
            Pref::TextReplace(on) => self.stored.text_replace = on,
            Pref::Language(i) => i18n::set_lang(i.min(i18n::LANGUAGES.len() - 1)),
            Pref::TemplateFolder(f) => c.template_folder = f.trim().to_string(),
            Pref::AttachmentFolder(f) => c.attach_folder = f.trim().to_string(),
            Pref::UniqueFolder(f) => c.unique_folder = f.trim().to_string(),
            Pref::SnapshotMinutes(n) => c.snap_minutes = n.clamp(1, 120),
            Pref::SnapshotDays(n) => c.snap_days = n.clamp(1, 365),
            Pref::Limit(l, n) => {
                self.stored.limits.set(l, n);
                crate::content::set_limits(self.stored.limits);
            }
        }
        self.store_into(true, None, Instant::now(), out);
    }

    /// A new folder in `parent` (`Command::NewFolder`): the folder made, if one was.
    pub fn new_folder(&mut self, parent: &Path, docs: &mut dyn Docs) -> (Option<PathBuf>, Vec<Effect>) {
        self.call(|c, out| {
            let (made, fx) = c.vault.new_folder(parent, docs);
            c.settle_into(fx, docs, out);
            made
        })
    }

    /// Bring back the layout `name` (`Command::LoadLayout`): whether the left and the right
    /// side panel are shown in it, where there is one.
    pub fn load_layout(&mut self, name: &str, docs: &mut dyn Docs) -> (Option<(bool, bool)>, Vec<Effect>) {
        self.call(|c, out| c.layout_into(name, docs, out))
    }

    fn layout_into(&mut self, name: &str, docs: &mut dyn Docs, out: &mut Vec<Effect>) -> Option<(bool, bool)> {
        let w = self.workspaces.get(name).cloned()?;
        let (head, session) = w.split_once('\n').unwrap_or((&w, ""));
        let (l, r) = head.split_once('\t').unwrap_or(("true", "false"));
        self.session_into(session, docs, out);
        self.workspace = name.to_string();
        Some((l == "true", r == "true"))
    }

    /// Open the vault at `dir` (`Vault::open_folder`). False when the open vault still holds
    /// changes that could be saved nowhere: it stays open. Also when `dir` cannot be read.
    ///
    /// One folder is one vault, whatever it is spelled as (`vault_at`): it is opened under the
    /// path it is kept by, and `Vault::root` is that path, which need not be `dir`
    /// (`is_open` tells whether a folder is the open vault).
    pub fn open_vault(&mut self, dir: PathBuf, docs: &mut dyn Docs) -> (bool, Vec<Effect>) {
        self.call(|c, out| c.enter(dir, docs, out).is_some())
    }

    /// The path the vault in the folder `dir` is opened and kept under (`vaults::spelled`,
    /// of the open vault and the known ones): the same for every spelling of one folder
    /// (through `..`, through a link), so that its tabs, bookmarks, recent files and
    /// snapshots are those of the folder.
    pub fn vault_at(&self, dir: &Path) -> PathBuf {
        match crate::vaults::real(dir) {
            Some(real) => self.kept_as(dir, &real),
            None => dir.to_path_buf(),
        }
    }

    /// `vault_at`, of the folder `real` that `dir` was found to be. The folder of the open
    /// vault goes by the path that vault is open under, wherever that path leads by now.
    fn kept_as(&self, dir: &Path, real: &Path) -> PathBuf {
        match &self.vault.root {
            Some(root) if self.vault.folder() == Some(real) => root.clone(),
            _ => crate::vaults::spelled(self.vaults.iter(), dir, real),
        }
    }

    /// The folder `dir` is the open vault, under whatever spelling: the folder it leads to
    /// now (`vaults::real`) is the one the vault was opened in (`Vault::folder`). A path that
    /// led there when the vault was opened and leads elsewhere by now is another folder.
    pub fn is_open(&self, dir: &Path) -> bool {
        match (self.vault.folder(), crate::vaults::real(dir)) {
            (Some(folder), Some(real)) => folder == real,
            // (where that cannot be asked: the path the vault is open under)
            (Some(_), None) => self.vault.root.as_deref() == Some(dir),
            _ => false,
        }
    }

    /// Every other path that what is kept of the folder `folder` is found under, for the
    /// vault kept under `root` there: an earlier version kept the tabs and the snapshots of
    /// a vault under the spelling it was opened by, and what it kept under these is this
    /// vault's as well (`Vault::set_aliases`, the saved tabs in `switch_into`).
    ///
    /// Those that lead to the folder now and are written down as no other folder's
    /// (`vaults::bound`): the spelling it was asked for by (`asked`), the folder's own path,
    /// and what the settings name (the vaults, the one open last, the saved tabs: also of a
    /// vault that left the list). Then those written down as this folder's
    /// (`vaults::bound_to`), wherever they lead by now and whether or not anything names
    /// them any more: what was found to be this vault's once is found again by every way of
    /// opening it. A path that is written down as another folder's is none, though it leads
    /// here now: a link that was pointed at this folder brings nothing of the folder it
    /// led to before.
    fn aliases_of(&self, root: &Path, asked: &Path, folder: &Path) -> Vec<PathBuf> {
        use crate::vaults::{bound, bound_to, real};
        let s = &self.stored;
        let known = self.vaults.iter().chain(&s.vaults).chain(&s.vault).chain(self.sessions.keys()).chain(s.sessions.keys());
        let written = bound_to(folder);
        let mut aliases: Vec<PathBuf> = vec![];
        for a in [asked, folder].into_iter().chain(known.map(PathBuf::as_path)) {
            if a != root && !aliases.iter().any(|have| have == a) && real(a).as_deref() == Some(folder) && bound(a).is_none_or(|whose| whose == folder) {
                aliases.push(a.to_path_buf());
            }
        }
        for a in written {
            if a != root && !aliases.contains(&a) {
                aliases.push(a);
            }
        }
        aliases
    }

    /// The tabs the settings hold under the path `key`: those of the vaults in the list
    /// (`sessions`), else as they were loaded (of a vault that left the list).
    fn tabs_under(&self, key: &Path) -> Option<&String> {
        self.sessions.get(key).or_else(|| self.stored.sessions.get(key))
    }

    /// Open the vault in the folder `dir`, under the path it is kept by (`vault_at`), with
    /// what was kept of it under its other spellings (`aliases_of`): those, where it opened.
    ///
    /// The folder `dir` leads to is asked once, here, and all that follows is about that
    /// folder: the path it is kept under, what else is its, and where its files are read
    /// and written for as long as it is open (`Vault::folder`). Whose the data under each
    /// of these paths is, is written down (`vaults::bind`: under the vault's own path where
    /// that is not the folder's, and under every other one that holds tabs, snapshots,
    /// bookmarks or recent files),
    /// so that it stays this folder's when a link among them is pointed elsewhere, and is
    /// found again when the vault is opened by any other way.
    fn enter(&mut self, dir: PathBuf, docs: &mut dyn Docs, out: &mut Vec<Effect>) -> Option<Vec<PathBuf>> {
        use crate::vaults::{bind, kept_of};
        let folder = crate::vaults::real(&dir).unwrap_or_else(|| dir.clone());
        let mut root = self.kept_as(&dir, &folder);
        // (written down first: where another program wrote it down as another folder's at
        // this moment, the path is not this vault's, and it goes by its folder)
        if root != folder && bind(&root, &folder).is_some_and(|whose| whose != folder) {
            root = folder.clone();
        }
        let aliases = self.aliases_of(&root, &dir, &folder);
        // (the folders of the vault that is left are its own: noted before another's are taken)
        if self.vault.root.is_some() {
            let left = self.vault.key();
            self.vault.config.keep(&mut self.stored, Some(&left));
        }
        let (opened, fx) = self.vault.open_in(root, folder.clone(), self.wake, docs);
        self.settle_into(fx, docs, out);
        if !opened {
            return None;
        }
        let entered = self.vault.key();
        self.vault.config.take_folders(&self.stored, &entered);
        // (not under the folder's own path: what is kept there is the folder's while nothing
        // says otherwise, and follows it when the folder is moved and a link left in its place)
        for a in aliases.iter().filter(|a| **a != folder) {
            let marks = self.ws.bookmarks.iter().any(|(key, _)| key == a) || self.ws.recent.iter().any(|r| crate::vaults::kept_file(a, r).is_some_and(|(key, _)| key == **a));
            if marks || self.tabs_under(a).is_some() || kept_of(a).is_some_and(|kept| kept.is_dir()) {
                bind(a, &folder);
            }
        }
        self.vault.set_aliases(aliases.clone());
        Some(aliases)
    }

    /// Remember the open vault's tabs, then open `dir` and bring back its own tabs
    /// (`Command::SwitchVault`, whose folder is not looked at first). False when the open
    /// vault could not be left (see `open_vault`).
    pub fn switch_vault(&mut self, dir: PathBuf, docs: &mut dyn Docs) -> (bool, Vec<Effect>) {
        self.call(|c, out| c.switch_into(dir, docs, out))
    }

    fn switch_into(&mut self, dir: PathBuf, docs: &mut dyn Docs, out: &mut Vec<Effect>) -> bool {
        self.keep_session();
        let Some(aliases) = self.enter(dir, docs, out) else { return false };
        let Some(dir) = self.vault.root.clone() else { return false };
        // (another vault: a relative path means another folder here)
        self.ws.collapsed.clear();
        // The tabs saved for the vault; where none are, those an earlier version saved under
        // another spelling of its folder. They are read, and stay where they are: from now
        // on the tabs are saved under the vault's own path.
        // (Where the data under the vault's path is another folder's, `Vault::foreign`, its
        // own are kept under `Vault::key`, and those under the path stay that folder's:
        // also under a path that is a folder of its own by now, whose vault saves apart.)
        let own = if self.vault.foreign() { self.tabs_under(&self.vault.key()) } else { self.sessions.get(&dir) };
        let saved = own.or_else(|| aliases.iter().find_map(|a| self.tabs_under(a))).cloned();
        if let Some(s) = saved {
            self.session_into(&s, docs, out);
        }
        crate::vaults::remember(&mut self.vaults, &dir);
        true
    }

    /// Reopen the tabs saved by `Workspace::session`; files that no longer exist are skipped.
    pub fn restore_session(&mut self, s: &str, docs: &mut dyn Docs) -> Vec<Effect> {
        self.call(|c, out| c.session_into(s, docs, out)).1
    }

    fn session_into(&mut self, s: &str, docs: &mut dyn Docs, out: &mut Vec<Effect>) {
        // (which of the files are still there is asked of the folder itself)
        let Some(v) = self.vault.folder().map(Path::to_path_buf) else { return };
        self.ws.collapsed = Workspace::read_collapsed(s, &v);
        let Some((tabs, active)) = Workspace::read_session(s, &v) else { return };
        self.ws.tabs.clear();
        self.ws.hist.clear();
        // the tabs come back as they were left: none of their files was opened just now, so
        // the recent files stay as they are, in their order (a start that changes nothing
        // has nothing to save: `Store::save`)
        let recent = self.ws.recent.clone();
        for (tab, mode) in tabs {
            self.ws.tabs.push(TabS::new(tab.clone(), mode));
            self.ws.active = self.ws.tabs.len() - 1;
            // what the tabs before held stays for those that come back: view, undo, typed text
            self.place(tab, false, true, docs, out);
        }
        self.ws.active = active;
        let t = self.ws.tab();
        self.show_into(t, false, true, docs, out);
        self.ws.recent = recent;
    }

    /// Show `tab`, in the active tab or a new one (`record`: in the history), and let go of
    /// what the tab it took the place of held.
    pub fn show_tab(&mut self, tab: Tab, new_tab: bool, record: bool, docs: &mut dyn Docs) -> Vec<Effect> {
        self.call(|c, out| c.show_into(tab, new_tab, record, docs, out)).1
    }

    /// Open a file in the current tab (or a new one).
    fn open_into(&mut self, rel: PathBuf, new_tab: bool, docs: &mut dyn Docs, out: &mut Vec<Effect>) {
        if !inside(&rel) {
            // a file card, a menu entry or a link that leads out of the vault (`/etc/hosts`,
            // `../other/app`): nothing is read, shown or handed to the system
            out.push(Effect::Error { msg: tr("“{}” is not a file in the vault. It was not opened.").replace("{}", &rel.display().to_string()), file: None });
            return;
        }
        // (a file the app shows nothing of gets a tab as well, which says what it is: no other
        // program is started because a file was clicked)
        self.show_into(Tab::of_file(rel), new_tab, true, docs, out);
    }

    pub(crate) fn show_into(&mut self, tab: Tab, new_tab: bool, record: bool, docs: &mut dyn Docs, out: &mut Vec<Effect>) {
        self.place(tab, new_tab, record, docs, out);
        self.release(docs); // of the tab this one took the place of
    }

    /// Read the canvas or base of `tab`, unless it is held already.
    fn load_doc(&mut self, tab: &Tab, docs: &mut dyn Docs) {
        if let Tab::Base(p) = tab
            && !docs.open(p) {
                let base = self.vault.open_base(p);
                docs.show_base(p, base);
            }
        if let Tab::Canvas(p) = tab
            && let Some(doc) = self.vault.open_canvas(p, docs.open(p)) {
                docs.show_canvas(p, doc);
            }
        if let Tab::Script(p) = tab
            && !docs.open(p) {
                let text = self.vault.open_script(p);
                docs.show_script(p, &text);
            }
    }

    /// `show_into`, keeping what the tabs that are gone held: for the caller to let go.
    fn place(&mut self, tab: Tab, new_tab: bool, record: bool, docs: &mut dyn Docs, out: &mut Vec<Effect>) {
        self.flush_into(docs, out);
        if let (Some(p), Some(_)) = (tab.file(), &self.vault.root) {
            // (under the path the vault is kept by, as ever: `recent_place` finds its folder;
            // of a folder in the place of a link under its own, `Vault::key`, apart from the
            // files of the folder the link led to)
            let abs = self.vault.key().join(p);
            let recent = &mut self.ws.recent;
            if recent.first() != Some(&abs) {
                // once: not also as it was opened under another path of this vault's folder
                let aliases = self.vault.aliases();
                recent.retain(|r| *r != abs && !aliases.iter().any(|a| *r == a.join(p)));
                recent.insert(0, abs);
                recent.truncate(crate::settings::RECENT_MAX);
            }
        }
        out.push(Effect::StopEditing);
        self.load_doc(&tab, docs);
        let ws = &mut self.ws;
        let existing = ws.tabs.get(ws.active).filter(|t| t.tab == tab).map(|_| ws.active).or_else(|| ws.tabs.iter().position(|t| t.tab == tab));
        if let Some(i) = existing {
            ws.active = i;
        } else if new_tab || ws.tabs.is_empty() {
            let mode = ws.new_mode();
            ws.tabs.push(TabS::new(tab.clone(), mode));
            ws.active = ws.tabs.len() - 1;
        } else {
            ws.tabs[ws.active].tab = tab.clone();
        }
        if record {
            ws.hist.truncate(ws.hist_pos + 1);
            if ws.hist.last() != Some(&tab) {
                ws.hist.push(tab);
            }
            ws.hist_pos = ws.hist.len() - 1;
        }
    }

    /// Show a heading or block of a note (`Effect::ShowLine`), in Live Preview where the note
    /// is shown as source.
    fn goto_section(&mut self, rel: &Path, frag: &str, out: &mut Vec<Effect>) {
        let Some(text) = self.vault.note(rel).map(|n| n.text.clone()) else { return };
        let lines: Vec<&str> = text.split('\n').collect();
        if let Some((s, _)) = md::section(&lines, frag) {
            self.line_into(rel, s, out);
        }
    }

    /// Show line `line` of the note `rel` the active tab shows (`Effect::ShowLine`), in Live
    /// Preview where the note is shown as source.
    fn line_into(&mut self, rel: &Path, line: usize, out: &mut Vec<Effect>) {
        out.push(Effect::ShowLine { rel: rel.to_path_buf(), line });
        if let Some(t) = self.ws.tabs.get_mut(self.ws.active)
            && t.mode == Mode::Source
        {
            t.mode = Mode::Live;
        }
    }

    /// Let go of the canvases and bases no tab shows any more, here or elsewhere in the
    /// frontend (`Docs::shown_elsewhere`): the document, the text its file was known to hold,
    /// and what else is kept per file (`Vault::let_go`). A tab opened on the file later reads
    /// it anew. Called whenever tabs went; a frontend also calls it once a frame for what
    /// was settled meanwhile (a save that went through on a later try).
    pub fn release(&mut self, docs: &mut dyn Docs) {
        if self.vault.known().is_empty() && self.vault.written().is_empty() && docs.paths().is_empty() {
            return;
        }
        let mut shown: HashSet<PathBuf> = self.ws.tabs.iter().filter_map(|t| t.tab.file().cloned()).collect();
        if !self.fresh {
            // the frontend is asked only where something is not shown here: what it shows
            // elsewhere lets go of no more
            if !self.vault.lets_go(&shown, docs) {
                return;
            }
            // (the frontend cannot tell now what it shows: nothing is let go)
            let Some(elsewhere) = docs.shown_elsewhere() else { return };
            shown.extend(elsewhere);
        }
        self.vault.let_go(&shown, docs);
    }

    /// Write the pending edits to disk (`Vault::flush`): notes, canvases and bases alike.
    pub fn flush(&mut self, docs: &mut dyn Docs) -> Vec<Effect> {
        self.call(|c, out| c.flush_into(docs, out)).1
    }

    pub(crate) fn flush_into(&mut self, docs: &mut dyn Docs, out: &mut Vec<Effect>) {
        let fx = self.vault.flush(docs);
        self.settle_into(fx, docs, out);
    }

    /// Read the vault again (`Vault::refresh`).
    pub fn rescan(&mut self, docs: &mut dyn Docs) -> Vec<Effect> {
        self.call(|c, out| c.rescan_into(docs, out)).1
    }

    fn rescan_into(&mut self, docs: &mut dyn Docs, out: &mut Vec<Effect>) {
        let fx = self.vault.refresh(docs);
        self.settle_into(fx, docs, out);
    }

    /// `rescan`, trusting nothing that is remembered of the files: every note is read again,
    /// also one whose file has the time and length it had when it was read. Another program
    /// can have replaced it with a text as long and put its time back.
    pub fn reread(&mut self, docs: &mut dyn Docs) -> Vec<Effect> {
        self.call(|c, out| c.reread_into(docs, out)).1
    }

    fn reread_into(&mut self, docs: &mut dyn Docs, out: &mut Vec<Effect>) {
        self.vault.forget_stamps();
        self.rescan_into(docs, out);
    }

    /// The folder of the vault that something the app wrote down under the path `key` is of:
    /// a recent file, a bookmark, a link it made (`place`, `uri_for`, `Vault::key`). They
    /// name a vault by the path it is kept under, which can be a link, and a link can be
    /// pointed at another folder afterwards. What was written down is still of the folder
    /// the vault was in:
    ///
    /// - the open vault's own path is the folder it is open in (`Vault::folder`), unless
    ///   what is kept under that path is another folder's (`Vault::foreign`);
    /// - a path that is written down as a folder's (`vaults::bound`, by `enter`) is that
    ///   folder, wherever the path leads by now;
    /// - any other path is what it leads to, as ever (also what an earlier version wrote).
    ///
    /// A vault in a folder that stands where a link stood is kept under a path of its own
    /// (`vaults::own_key`, `Vault::key`), so that what is written down of it and of the
    /// folder the link led to stays apart, file names and all: that path is the folder
    /// that stands there itself, for as long as one does (where a link stands there again,
    /// or nothing, it is no folder: the path as it was given, which nothing is at).
    ///
    /// Not asked where the user names a folder to open (the switcher, the folder dialog, a
    /// start on a path): that opens what the path leads to now (`enter`).
    pub fn folder_kept(&self, key: &Path) -> PathBuf {
        if let Some(path) = crate::vaults::own_of(key) {
            let stands = crate::vaults::real(path).is_some_and(|folder| folder == path);
            return if stands { path.to_path_buf() } else { key.to_path_buf() };
        }
        match (&self.vault.root, self.vault.folder()) {
            (Some(root), Some(folder)) if root == key && !self.vault.foreign() => folder.to_path_buf(),
            _ => crate::vaults::bound(key).filter(|folder| folder.is_absolute()).unwrap_or_else(|| key.to_path_buf()),
        }
    }

    /// The vault a recent file is in (`Workspace::recent`: its whole path, under the path
    /// its vault was kept by), and the file in it: the innermost of the known vaults and
    /// the open one whose path it is under, as the folder to open (`folder_kept`: the one
    /// that was kept under that path, or the one kept under its own next to it,
    /// `vaults::kept_file`). None for a file of no vault that is known.
    pub fn recent_place(&self, path: &Path) -> Option<(PathBuf, PathBuf)> {
        let known = self.vaults.iter().chain(&self.vault.root).filter(|v| path.starts_with(v)).max_by_key(|v| v.components().count())?;
        let (key, rel) = crate::vaults::kept_file(known, path)?;
        Some((self.folder_kept(&key), rel))
    }

    /// Where the recent file `path` is found now (`recent_place`), to ask whether it is there.
    pub fn recent_file(&self, path: &Path) -> PathBuf {
        self.recent_place(path).map_or_else(|| path.to_path_buf(), |(folder, rel)| folder.join(rel))
    }

    /// The paths the bookmarks of the open vault are kept under: its own (`Vault::key`,
    /// which a new one is kept under), then the other paths what is kept of its folder is
    /// found under (`Vault::aliases`: a link it was opened through before).
    fn mark_keys(&self) -> Vec<PathBuf> {
        std::iter::once(self.vault.key()).chain(self.vault.aliases().iter().cloned()).collect()
    }

    /// The file `rel` of the open vault is bookmarked.
    pub fn bookmarked(&self, rel: &Path) -> bool {
        crate::bookmarks::marked_in(&self.ws.bookmarks, &self.mark_keys(), rel)
    }

    /// The bookmarked files of the open vault, in the order they were marked.
    pub fn marks(&self) -> Vec<PathBuf> {
        crate::bookmarks::files_in(&self.ws.bookmarks, &self.mark_keys())
    }

    /// Link that opens the file `rel` from anywhere (`vaults::uri_for`). Where what is kept
    /// under the vault's path is another folder's (`Vault::foreign`), the link says that it
    /// means the folder that stands there itself (`vaults::OWN_PARAM`): one made in the
    /// folder the path led to before names that folder still, in the form it always had.
    pub fn uri_for(&self, rel: &Path) -> String {
        let uri = crate::vaults::uri_for(self.vault.root.as_deref(), &self.vaults, rel);
        if self.vault.foreign() { format!("{uri}&{}=1", crate::vaults::OWN_PARAM) } else { uri }
    }

    /// The vault the link `link` means, and the file in it it names (`Link::vault`). A
    /// vault it names by the path the app keeps it under (as `uri_for` wrote it: its name,
    /// or its whole path) is the folder that path was the vault of (`folder_kept`).
    pub fn link_vault(&self, link: &crate::vaults::Link, chosen: Option<PathBuf>) -> (crate::vaults::LinkVault, Option<String>) {
        link.vault_kept(&self.vaults, self.vault.root.as_deref(), chosen, &|key| self.folder_kept(key))
    }
}
