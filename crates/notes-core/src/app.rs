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
    /// The folder of a vault is watched from when it is opened, for what other programs
    /// change in it (`Vault::watch_folder`). A frontend on a system where nothing but itself
    /// writes there sets this to false before it opens a vault: no watcher is asked for,
    /// and what the vault writes itself is told in its place (`Vault::stirred`).
    pub watch: bool,
    /// another vault was opened in this call: the frontend shows nothing more of the last one
    /// (`Effect::Opened`), so what it shows elsewhere keeps nothing open
    fresh: bool,
    /// why the last save could not write the settings and the tabs (`settings_error`)
    settings_error: Option<String>,
    /// what runs the scripts of the vault (`crate::script::Host`), installed by the frontend;
    /// none: the commands that run a script do nothing
    pub scripts: Option<Box<dyn crate::script::Host>>,
    /// what holds the agent of the vault (`crate::agent::Host`), installed by the frontend;
    /// none: there is no agent
    pub agent: Option<Box<dyn crate::agent::Host>>,
    /// what does git for the vault (`crate::git::Host`), installed by the frontend; none:
    /// there is no git
    pub git: Option<Box<dyn crate::git::Host>>,
    /// what loads web pages for the agent (`crate::web::Host`), installed by a frontend
    /// that has a browser for it; none: the agent has no web tools
    pub web: Option<Box<dyn crate::web::Host>>,
    /// why there is no `web`, as the user is told where they ask for it (a text of
    /// `i18n::tr`): the frontend's to say, `crate::web::NO_BROWSER` where it says nothing
    pub web_why: &'static str,
    /// what puts `web` (and `web_why`) in place by the settings as they stand, installed by
    /// the frontend with its browser (`notes_web::install`): called again where the setting
    /// of the browser changes (`Pref::WebLadybird`, `WebObscura`, `WebBrowser`), which takes effect at once
    pub web_setup: Option<fn(&mut Core)>,
    /// what the start made of the settings by itself (`restore_into`), which is no change
    /// to save while nothing else is changed (`keep`); none once something was
    shown: Option<Shown>,
    /// what is in the vault's trash, as last read: when the trash tab is shown, after each
    /// change of it here, and when the frontend asks (`Command::ListTrash`)
    pub trash: Vec<crate::vault::Trashed>,
    /// something went to the trash since it was read (`Effect::Trashed`, whoever moved it: a
    /// delete, a merge, a script): read again where a trash view is shown (`fresh_trash`)
    pub trash_stale: bool,
    /// where the last item restored from the trash went, said in the language of the
    /// interface (`Command::RestoreTrashed`); none after another change of the trash
    pub trash_said: Option<String>,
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

/// What ending the frontend now would lose (`Core::at_stake`): what the user is shown before
/// they say to quit all the same. Empty: all is saved, and the frontend ends.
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
        Core {
            vault: Vault::default(),
            ws: Workspace::default(),
            vaults: vec![],
            sessions: HashMap::new(),
            workspaces: BTreeMap::new(),
            workspace: String::new(),
            stored: Settings::default(),
            store: None,
            wake: || {},
            watch: true,
            fresh: false,
            settings_error: None,
            scripts: None,
            agent: None,
            git: None,
            web: None,
            web_why: crate::web::NO_BROWSER,
            web_setup: None,
            shown: None,
            trash: vec![],
            trash_stale: false,
            trash_said: None,
        }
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

    /// The settings of the last run and where they are kept, and the language they name
    /// made the one of the interface. The warning about a damaged file is handed back, for
    /// the frontend to show or print where it can be read.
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

    /// Start: the settings of the last run (`adopt_old_name`, `load_store`), and the vault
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
    pub fn start_on(
        &mut self,
        vault: Option<PathBuf>,
        docs: &mut dyn Docs,
    ) -> (Option<String>, Vec<Effect>) {
        Core::adopt_old_name();
        let (store, stored, warning) = Core::load_store();
        self.store = store;
        (
            warning,
            self.call(|c, out| c.restore_into(stored, vault, docs, out))
                .1,
        )
    }

    /// Take the shared settings loaded at the start, and open the vault they name with its tabs.
    pub fn restore(&mut self, s: Settings, docs: &mut dyn Docs) -> Vec<Effect> {
        self.call(|c, out| c.restore_into(s, None, docs, out)).1
    }

    /// `named`: the vault to open in place of the one the settings name as open last.
    fn restore_into(
        &mut self,
        s: Settings,
        named: Option<PathBuf>,
        docs: &mut dyn Docs,
        out: &mut Vec<Effect>,
    ) {
        self.ws.default_mode = if s.source_mode {
            Mode::Source
        } else {
            Mode::Live
        };
        self.ws.default_reading = s.reading;
        self.vault.config.take(&s);
        crate::content::set_limits(s.limits);
        self.workspaces = s.workspaces.clone();
        self.ws.bookmarks = s.bookmarks.clone();
        self.vaults = s.vaults.iter().filter(|v| v.is_dir()).cloned().collect();
        self.ws.recent = s.recent.iter().filter(|p| p.exists()).cloned().collect();
        // (each by the path its folder is kept under, whatever it is spelled as here: `vault_at`)
        let own = s
            .vault
            .clone()
            .filter(|v| v.is_dir())
            .map(|v| self.vault_at(&v));
        let asked = named.or_else(|| s.vault.clone()).filter(|v| v.is_dir());
        let last = asked.as_ref().map(|v| self.vault_at(v));
        let mut shown = Shown {
            held: s.clone(),
            recent: self.ws.recent.clone(),
            vaults: self.vaults.clone(),
            session: None,
            own: own.clone(),
        };
        if let Some(v) = &last
            && !self.vaults.contains(v)
        {
            self.vaults.push(v.clone());
            // (the vault open last, back in the list; one the user named is their change)
            if own.as_ref() == Some(v) {
                shown.vaults.push(v.clone());
            }
        }
        for v in &self.vaults {
            // (an earlier version kept them under the text of the path, whatever the path)
            if let Some(text) = s
                .sessions
                .get(v)
                .or_else(|| s.sessions.get(Path::new(&*v.to_string_lossy())))
            {
                self.sessions.insert(v.clone(), text.clone());
            }
        }
        self.stored = s;
        if let (Some(v), Some(asked)) = (last, asked)
            && self.switch_into(asked, docs, out)
            && own.as_ref() == Some(&v)
        {
            shown.session = Some((v, self.ws.session()));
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
            let held = s
                .sessions
                .get(k)
                .or_else(|| s.sessions.get(Path::new(&*k.to_string_lossy())));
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
    /// restored on the next start. Under the path the vault is kept by (`Vault::key`).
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
    /// tries again. Another program that is writing the settings just now is waited for
    /// for a moment (`settings::LOCK_MOMENT`).
    pub fn save(&mut self, docs: &mut dyn Docs) -> Vec<Effect> {
        self.save_telling(docs, true, None)
    }

    /// `save`, as a frontend does it by itself every so often: a failure to write the
    /// settings is told when it is new, and not again at each try while it lasts. The links
    /// a rename rewrote stay for the frames that write them (`Vault::save_typed`).
    pub fn save_in_background(&mut self, docs: &mut dyn Docs) -> Vec<Effect> {
        let mut out = self.save_typed(docs);
        self.settings_into(false, None, &mut out);
        out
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

    fn save_telling(
        &mut self,
        docs: &mut dyn Docs,
        again: bool,
        wait: Option<Duration>,
    ) -> Vec<Effect> {
        let mut out = self.flush(docs);
        self.settings_into(again, wait, &mut out);
        out
    }

    /// The part of a save that is not the edits: the tabs of the open vault (`keep_session`)
    /// and the settings (`store_into`).
    fn settings_into(&mut self, again: bool, wait: Option<Duration>, out: &mut Vec<Effect>) {
        self.keep_session();
        self.store_into(again, wait, out);
    }

    /// What the core holds put into the settings (`keep`) and those written (the store).
    /// Where they could not be, `settings_error` says why until a save writes them, and the
    /// user is told (`Effect::SettingsError`): at each try (`again`), or when the failure is
    /// a new one.
    ///
    /// A lock another program holds on them is waited for for `wait` (none: a moment,
    /// `settings::LOCK_MOMENT`); one held for longer is a failure like any, and the next
    /// save tries again.
    fn store_into(&mut self, again: bool, wait: Option<Duration>, out: &mut Vec<Effect>) {
        self.keep();
        let failed = self
            .store
            .as_mut()
            .and_then(|store| {
                store
                    .save_within(&self.stored, wait.unwrap_or(settings::LOCK_MOMENT))
                    .err()
            })
            .map(|e| e.to_string());
        if let Some(e) = failed
            .as_ref()
            .filter(|e| again || self.settings_error.as_ref() != Some(*e))
        {
            out.push(Effect::SettingsError(format!(
                "{} ({e})",
                tr("The settings could not be saved.")
            )));
        }
        if failed.is_none() && self.settings_error.is_some() {
            out.push(Effect::SettingsWritten);
        }
        self.settings_error = failed;
    }

    /// Quit: all is saved (`save`), and what a save cannot write (the write fails, or a
    /// conflict about the file waits for its answer) is kept in a copy that outlasts the
    /// program (`keep_pending`). What is left unsaved (`Loss`) is told to the user, and the
    /// frontend stays: an edit could be kept nowhere (the settings are not written then), or
    /// the settings and the tabs could not be written. Nothing is
    /// given up by a quit that is held back: every edit is pending as it was, with its
    /// conflict, its canvas and its text, also one whose copy was written, until the
    /// frontend ends for good. Quitting again tries all of it again; a copy made before
    /// stands for the same text then.
    ///
    /// What was said to the agent is kept with it, whatever comes of the rest (its sessions,
    /// also those of vaults that were left: `agent::Host::keep`, which does not wait for its
    /// next try): where it cannot be, the quit is held back for that too.
    pub fn shutdown(&mut self, docs: &mut dyn Docs) -> (Loss, Vec<Effect>) {
        let (kept, mut out) = self.keep_pending(docs);
        self.keep_sessions(&mut out);
        if kept {
            out.extend(self.save(docs));
        }
        (self.at_stake(&*docs), out)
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
    /// most. Where the lock is
    /// held for all of that, the settings are not written, and that is said. The caller
    /// names what it can wait: the time it has left to end in, or as good as none where the
    /// user said to quit all the same.
    pub fn end(&mut self, wait: Duration, docs: &mut dyn Docs) -> (Ended, Vec<Effect>) {
        let (kept, mut out) = self.keep_pending(docs);
        let lost = if kept {
            vec![]
        } else {
            out.iter()
                .filter_map(|e| {
                    if let Effect::Error { msg, .. } = e {
                        Some(msg.clone())
                    } else {
                        None
                    }
                })
                .collect()
        };
        let sessions = self.keep_sessions(&mut out);
        self.settings_into(true, Some(wait), &mut out);
        (
            Ended {
                kept,
                lost,
                settings: self.settings_error.clone(),
                sessions,
            },
            out,
        )
    }

    /// What was said to the agent is kept now (`agent::Host::keep`). Why not, where it
    /// could not be: also told to the user.
    fn keep_sessions(&mut self, out: &mut Vec<Effect>) -> Option<String> {
        let why = self.agent.as_mut()?.keep().err()?;
        out.push(Effect::Error { msg: crate::i18n::tr("The session of the agent could not be kept ({}). Quitting now loses what was said in it since it was last kept.").replace("{}", &why), file: None });
        Some(why)
    }

    /// What ending the frontend now would lose, from what the core holds (the disk is not
    /// read): the files whose pending edit has no copy that outlasts the
    /// program, as the last try to keep them left it (`shutdown`, `end`, `keep_pending`),
    /// whether the settings and the tabs are unwritten (their last save failed), and whether what was said to the agent is not kept (its
    /// last try failed). What a frontend shows with the question about a quit held back.
    pub fn at_stake(&self, docs: &dyn Docs) -> Loss {
        Loss {
            edits: self.vault.uncopied_files(docs),
            settings: self.settings_error.is_some(),
            sessions: self.sessions_unkept(),
        }
    }

    fn sessions_unkept(&self) -> bool {
        self.agent.as_ref().is_some_and(|a| a.unkept())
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

    /// Once a frame: what other programs changed in the vault (once a burst has settled), a
    /// folder that could not be listed read again when that is due, and the edits saved that
    /// are due by `now` (autosave shortly after the last keystroke; an edit whose conflict
    /// waits for a choice is held back, the others are saved meanwhile).
    /// `WakeAfter` says when to look again.
    pub fn tick(&mut self, now: Instant, docs: &mut dyn Docs) -> Vec<Effect> {
        self.call(|c, out| {
            let fx = c.vault.take_changes(docs);
            c.settle_into(fx, docs, out);
            c.blind_into(docs, out);
            if c.vault.save_due(now) {
                c.save_typed_into(docs, out);
            }
            // then the links a rename rewrote, a few per frame (`Vault::save_relinks`)
            if c.vault.relink_due().is_some_and(|due| due <= now) {
                let fx = c.vault.save_relinks(now, docs);
                c.settle_into(fx, docs, out);
            }
            // what the scripts that run printed and asked for since the last frame
            c.with_scripts(|host, c| host.pump(c, now, docs, out));
            // what was read of the repository since then — before the agent's turn: a tool
            // of its that waits for git (what it asked to be read, how a commit ended) is
            // answered in the frame git's worker woke the app for, which is the only one
            // there may be
            c.with_git(|host, c| host.pump(c, now, docs, out));
            // the pages asked for: what the browser did since then is taken in before the
            // agent's turn (its answer is given in this frame), and what the agent asked in
            // its turn is started after it
            let mut again = c.web.as_mut().and_then(|web| web.pump(now));
            // what the model sent and asked of the vault since then
            c.with_agent(|host, c| host.pump(c, now, docs, out));
            if let Some(after) = c.web.as_mut().and_then(|web| web.pump(now)) {
                again = Some(again.map_or(after, |before| before.min(after)));
            }
            if let Some(after) = again {
                out.push(Effect::WakeAfter(after));
            }
            if c.vault.saves_waiting() {
                out.push(Effect::WakeAfter(AUTOSAVE));
            }
            if let Some(due) = c.vault.relink_due() {
                out.push(Effect::WakeAfter(due.saturating_duration_since(now)));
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
        if self.ws.tab() == Tab::Trash {
            self.fresh_trash();
        }
        (r, out)
    }

    pub(crate) fn settle_into(
        &mut self,
        fx: Vec<Effect>,
        docs: &mut dyn Docs,
        out: &mut Vec<Effect>,
    ) {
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
                    crate::bookmarks::moved(&mut self.ws.bookmarks, &self.vault.key(), &remap);
                }
                Effect::Created(rel) => {
                    let new_tab = !matches!(self.ws.tab(), Tab::Empty);
                    self.open_into(rel, new_tab, docs, out);
                }
                Effect::Open { rel, new_tab } => self.open_into(rel, new_tab, docs, out),
                Effect::Trashed(_) => self.trash_stale = true,
                Effect::Opened { first } => {
                    self.fresh = true;
                    // (nothing of the last vault's trash is this one's: a trash view left
                    // in another pane reads this one's)
                    (self.trash, self.trash_said, self.trash_stale) = (vec![], None, true);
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
                        None => self
                            .ws
                            .tabs
                            .push(TabS::new(Tab::Empty, self.ws.default_mode)),
                    }
                }
                _ => {}
            }
        }
    }

    pub(crate) fn run_into(&mut self, cmd: Command, docs: &mut dyn Docs, out: &mut Vec<Effect>) {
        // git reads and changes the files as they are on disk: where links a rename rewrote
        // wait (`Vault::save_relinks`), all that waits is written first, for what the user
        // asks of git that reads the files. Not for what a frontend asks by itself as it
        // draws (`GitLog`, `GitDiff`, `GitDiffKeep`: a diff read before the links are written
        // is read again once they are, `git_diff_due`), what reads the commits alone
        // (`GitLogMore`), what reads no file of the vault (`GitCancel`, `GitClone`,
        // `GitSignOut`, `GitSetRemote`), nor `GitChanges`, which writes it itself once it
        // has noted what was typed (`show_changes`).
        if matches!(
            cmd,
            Command::GitCommit { .. }
                | Command::GitIdentity { .. }
                | Command::GitInit
                | Command::GitMerge
                | Command::GitResolve { .. }
                | Command::GitAbortMerge { .. }
                | Command::GitFetch
                | Command::GitPush
                | Command::GitPull
                | Command::GitCheck
                | Command::GitSuggest
                | Command::GitSignIn { .. }
                | Command::GitChat { .. }
                | Command::GitConflictChat
        ) {
            self.relinks_first_into(docs, out);
        }
        match cmd {
            Command::Open { rel, new_tab } => self.open_into(rel, new_tab, docs, out),
            Command::OpenAt { rel, line, new_tab } => {
                self.open_into(rel.clone(), new_tab, docs, out);
                // (a line past the end shows the end; a note that did not open shows nothing)
                if let Some(n) = self
                    .vault
                    .note(&rel)
                    .filter(|_| self.ws.tab() == Tab::Note(rel.clone()))
                {
                    let line = line.min(n.text.split('\n').count() - 1);
                    self.line_into(&rel, line, out);
                }
            }
            Command::OpenLink(t) if t.contains('#') => {
                // [[Note#Heading]], [[Note#^block]], [[#Heading]]
                let (file, frag) = t.split_once('#').unwrap_or((&t, ""));
                let rel = if file.trim().is_empty() {
                    self.ws.current()
                } else {
                    self.vault.resolve(file)
                };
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
                    && t.mode == Mode::Reading
                {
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
                let folder = folder.unwrap_or_else(|| {
                    self.ws
                        .current()
                        .and_then(|c| c.parent().map(Path::to_path_buf))
                        .unwrap_or_default()
                });
                let fx = self.vault.new_base(&folder, docs);
                self.settle_into(fx, docs, out);
            }
            Command::NewTab => {
                self.save_typed_into(docs, out);
                self.ws
                    .tabs
                    .push(TabS::new(Tab::Empty, self.ws.default_mode));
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
                self.relinks_now_into(docs, out);
            }
            Command::Move { from, to_folder } => {
                let fx = self.vault.move_path(&from, &to_folder, docs);
                self.settle_into(fx, docs, out);
                self.relinks_now_into(docs, out);
            }
            Command::Trash(rel) => {
                let fx = self.vault.trash(&rel, docs);
                self.settle_into(fx, docs, out);
            }
            Command::ListTrash => self.list_trash(self.trash_said.clone()),
            Command::RestoreTrashed(name) => {
                let (to, fx) = self.vault.restore_trashed(&name, docs);
                self.settle_into(fx, docs, out);
                let said = to.map(|to| {
                    tr("“{}” is back as “{}”.")
                        .replacen("{}", &name, 1)
                        .replacen("{}", &crate::paths::rel_str(&to), 1)
                });
                self.list_trash(said);
            }
            Command::DeleteTrashed(name) => {
                let fx = self.vault.delete_trashed(&name);
                self.settle_into(fx, docs, out);
                self.list_trash(None);
            }
            Command::EmptyTrash => {
                let fx = self.vault.empty_trash();
                self.settle_into(fx, docs, out);
                self.list_trash(None);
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
                crate::bookmarks::toggle(&mut self.ws.bookmarks, &self.vault.key(), &p);
            }
            Command::SelectTab(i) => {
                self.save_typed_into(docs, out);
                out.push(Effect::StopEditing);
                self.ws.active = i.min(self.ws.tabs.len().saturating_sub(1));
                if self.ws.tab() == Tab::Trash {
                    self.list_trash(self.trash_said.clone());
                }
            }
            Command::CloseTab(i) => {
                self.save_typed_into(docs, out);
                out.push(Effect::StopEditing);
                let i = i.unwrap_or(self.ws.active);
                self.ws.take(i);
                self.release(docs);
            }
            Command::MoveTab { from, to } => self.ws.move_tab(from, to),
            Command::Back | Command::Forward => {
                let ws = &self.ws;
                let to = if cmd == Command::Back {
                    ws.hist_pos.checked_sub(1)
                } else {
                    Some(ws.hist_pos + 1).filter(|i| *i < ws.hist.len())
                };
                if let Some(i) = to {
                    self.ws.hist_pos = i;
                    let t = self.ws.hist[i].clone();
                    self.show_into(t, false, false, docs, out);
                }
            }
            Command::ToggleReading => {
                let dm = self.ws.default_mode;
                if let Some(t) = self.ws.tabs.get_mut(self.ws.active) {
                    t.mode = if t.mode == Mode::Reading {
                        dm
                    } else {
                        Mode::Reading
                    };
                }
            }
            Command::ToggleLiveSource => {
                if let Some(t) = self.ws.tabs.get_mut(self.ws.active) {
                    t.mode = if t.mode == Mode::Live {
                        Mode::Source
                    } else {
                        Mode::Live
                    };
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
                None if !name.trim().is_empty() => out.push(Effect::Error {
                    msg: tr("The vault “{}” could not be made there.").replace("{}", name.trim()),
                    file: None,
                }),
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
                if let (true, false, Some(v)) = (
                    self.watch,
                    self.vault.is_watched(),
                    self.vault.folder().map(Path::to_path_buf),
                ) {
                    self.vault.watch_folder(&v, self.wake);
                }
                // Rescan checks every cached base and canvas against disk, preserving its editor.
                self.reread_into(docs, out);
                let t = self.ws.tab();
                self.show_into(t, false, false, docs, out);
            }
            Command::SetProperty { rel, key, value } => {
                self.prop_into(&rel, &key, |_| Some(value), docs, out)
            }
            Command::AddProperty { rel, key } => {
                let key = key.trim().to_string();
                let taken = self
                    .vault
                    .note(&rel)
                    .and_then(|n| crate::props::parse(&n.text))
                    .is_some_and(|(ps, _)| ps.iter().any(|p| p.key == key));
                if key.is_empty() || taken {
                    let msg = if key.is_empty() {
                        tr("Type the name of the property.").to_string()
                    } else {
                        tr("The note has a property “{}” already.").replace("{}", &key)
                    };
                    return out.push(Effect::Error { msg, file: None });
                }
                let val = crate::props::blank(&key);
                self.prop_into(&rel, &key, |_| Some(Some(val)), docs, out);
            }
            Command::RetypeProperty { rel, key, to } => self.prop_into(
                &rel,
                &key,
                |old| old.map(|v| Some(crate::props::convert(v, to))),
                docs,
                out,
            ),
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
            Command::AgentSend {
                text,
                note,
                line,
                selection,
            } => self.with_agent(|host, c| host.send(c, text, note, line, selection)),
            Command::AgentStop => self.with_agent(|host, _| host.stop()),
            Command::AgentNew => self.with_agent(|host, _| {
                host.new_session(out);
            }),
            Command::AgentDecide(answer) => {
                self.with_agent(|host, c| host.decide(c, answer, docs, out))
            }
            Command::AgentAnswer(answer) => {
                self.with_agent(|host, c| host.answer(c, answer, docs, out))
            }
            Command::AgentModel(model) => self.with_agent(|host, _| host.set_model(model)),
            Command::AgentResume(id) => self.with_agent(|host, c| host.resume(c, &id, out)),
            Command::AgentRename { id, title } => {
                self.with_agent(|host, c| host.rename(c, &id, &title, out))
            }
            Command::AgentDelete(id) => self.with_agent(|host, c| host.delete(c, &id, out)),
            Command::AgentRetry => self.with_agent(|host, c| host.retry(c)),
            Command::AgentResend { item, text } => {
                self.with_agent(|host, c| host.resend(c, item, text))
            }
            Command::AgentCompact => self.with_agent(|host, c| host.compact(c)),
            Command::AgentWeb(on) => self.agent_web(on, out),
            Command::GitLog(rel) => self.with_git(|host, c| host.follow(c, rel)),
            Command::GitLogMore => self.with_git(|host, c| host.more(c)),
            Command::GitDiff { rel, rev } => self.with_git(|host, c| host.compare(c, rel, rev)),
            Command::GitDiffKeep(tabs) => self.with_git(|host, _| host.keep_diffs(&tabs)),
            Command::GitChanges(rel) => self.show_changes(rel, docs, out),
            Command::GitCommit { message } => self.git_commit(message, docs, out),
            Command::GitIdentity { name, email } => {
                self.with_git(|host, c| host.identify(c, name, email))
            }
            Command::GitInit => self.with_git(|host, c| host.init(c)),
            Command::GitMerge => self.git_merge(docs, out),
            Command::GitResolve { rel, anyway } => self.git_resolve(rel, anyway, docs, out),
            Command::GitAbortMerge { expect } => self.git_abort_merge(expect, out),
            Command::GitFetch => self.git_remote(crate::git::Doing::Fetch, None, docs, out),
            Command::GitPush => self.git_remote(crate::git::Doing::Push, None, docs, out),
            Command::GitPull => self.git_remote(crate::git::Doing::Pull, None, docs, out),
            Command::GitCheck => self.git_check(out),
            Command::GitClone { url, parent, name } => self.git_clone(url, parent, name, out),
            Command::GitCancel => self.with_git(|host, c| host.cancel(c)),
            Command::GitSuggest => self.with_git(|host, c| host.suggest(c)),
            Command::GitChat { about } => self.git_chat(about, docs, out),
            Command::GitConflictChat => self.git_conflict_chat(docs, out),
            Command::GitSignIn { host, user, secret } => self.git_sign_in(host, user, secret, out),
            Command::GitSignOut { host } => self.git_sign_out(host, out),
            Command::VaultSignIn {
                vault,
                user,
                secret,
            } => self.vault_sign_in(vault, user, secret, out),
            Command::VaultSignOut { vault } => self.vault_sign_out(vault, out),
            Command::SetVaultFolder {
                vault,
                which,
                folder,
            } => {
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
                self.store_into(true, None, out);
            }
            Command::GitSetRemote { url } => self.with_git(|host, c| host.set_remote(c, url)),
            Command::AgentSaveNote => self.save_agent_session(docs, out),
            Command::AgentInsert { at } => self.insert_agent_answer(at, docs, out),
            Command::AllowScript { rel, allow } => {
                self.with_scripts(|host, c| host.allow(c, &rel, allow, docs, out))
            }
            Command::AnswerScript { rel, answer } => {
                self.with_scripts(|host, c| host.answer(c, &rel, answer, docs, out))
            }
        }
    }

    /// A property of a note changed as `change` says (`Vault::edit_prop`); where the note
    /// stays as it is, the user is told: its properties are kept as they are.
    fn prop_into(
        &mut self,
        rel: &Path,
        key: &str,
        change: impl FnOnce(Option<&crate::props::Val>) -> Option<Option<crate::props::Val>>,
        docs: &mut dyn Docs,
        out: &mut Vec<Effect>,
    ) {
        let (edited, fx) = self.vault.edit_prop(rel, key, change, docs);
        self.settle_into(fx, docs, out);
        if !edited {
            out.push(Effect::Error { msg: tr("“{}” cannot be changed here: the properties of this note are kept as they are.").replace("{}", key), file: None });
        }
    }

    /// A preference put where it lives, and the settings saved.
    /// The agent may use the web from its next turn on (`on`), or no longer; none: the
    /// other way round from now. Where no frontend gave it a browser (`web`), nothing
    /// changes, and the user is told why (`web_why`).
    fn agent_web(&mut self, on: Option<bool>, out: &mut Vec<Effect>) {
        if self.web.is_none() {
            return out.push(Effect::Error {
                msg: i18n::tr(self.web_why).to_string(),
                file: None,
            });
        }
        self.stored.agent_web = on.unwrap_or(!self.stored.agent_web);
        self.store_into(true, None, out);
    }

    /// The browser of the web is looked for again, by the settings as they stand now
    /// (`web_setup`).
    fn web_again(&mut self) {
        if let Some(setup) = self.web_setup {
            setup(self);
        }
    }

    fn pref_into(&mut self, p: crate::settings::Pref, out: &mut Vec<Effect>) {
        use crate::settings::Pref;
        let c = &mut self.vault.config;
        match p {
            Pref::Reading(on) => self.ws.default_reading = on,
            Pref::SourceMode(on) => {
                self.ws.default_mode = if on { Mode::Source } else { Mode::Live }
            }
            Pref::Readable(on) => self.stored.readable = on,
            Pref::DiffSplit(on) => self.stored.diff_split = on,
            Pref::GitAutoFetch(on) => self.stored.git_auto_fetch = on,
            Pref::GitFetchMinutes(n) => {
                self.stored.git_fetch_minutes = n.clamp(1, crate::settings::FETCH_MINUTES_MAX)
            }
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
            Pref::WebEngine(name) => self.stored.web_engine = name.trim().to_string(),
            Pref::WebEngines(list, chosen) => {
                self.stored.web_engines = list;
                self.stored.web_engine = chosen.trim().to_string();
            }
            Pref::WebLadybird(at) => {
                self.stored.web_ladybird = at.trim().to_string();
                self.web_again();
            }
            Pref::WebObscura(at) => {
                self.stored.web_obscura = at.trim().to_string();
                self.web_again();
            }
            Pref::WebBrowser(browser) => {
                self.stored.web_browser = browser;
                self.web_again();
            }
        }
        self.store_into(true, None, out);
    }

    /// A new folder in `parent` (`Command::NewFolder`): the folder made, if one was.
    pub fn new_folder(
        &mut self,
        parent: &Path,
        docs: &mut dyn Docs,
    ) -> (Option<PathBuf>, Vec<Effect>) {
        self.call(|c, out| {
            let (made, fx) = c.vault.new_folder(parent, docs);
            c.settle_into(fx, docs, out);
            made
        })
    }

    /// Bring back the layout `name` (`Command::LoadLayout`): whether the left and the right
    /// side panel are shown in it, where there is one.
    pub fn load_layout(
        &mut self,
        name: &str,
        docs: &mut dyn Docs,
    ) -> (Option<(bool, bool)>, Vec<Effect>) {
        self.call(|c, out| c.layout_into(name, docs, out))
    }

    fn layout_into(
        &mut self,
        name: &str,
        docs: &mut dyn Docs,
        out: &mut Vec<Effect>,
    ) -> Option<(bool, bool)> {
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
        self.call(|c, out| c.enter(dir, docs, out))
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

    /// Open the vault in the folder `dir`, under the path it is kept by (`vault_at`).
    ///
    /// The folder `dir` leads to is asked once, here, and all that follows is about that
    /// folder: the path it is kept under, and where its files are read and written for as
    /// long as it is open (`Vault::folder`).
    // ponytail: what is kept under a path is of the folder the path leads to now; nothing
    // is written down of whose it was, and nothing kept under another spelling is looked for
    fn enter(&mut self, dir: PathBuf, docs: &mut dyn Docs, out: &mut Vec<Effect>) -> bool {
        let folder = crate::vaults::real(&dir).unwrap_or_else(|| dir.clone());
        let root = self.kept_as(&dir, &folder);
        // (the folders of the vault that is left are its own: noted before another's are taken)
        if self.vault.root.is_some() {
            let left = self.vault.key();
            self.vault.config.keep(&mut self.stored, Some(&left));
        }
        let (opened, fx) = self
            .vault
            .open_in(root, folder, self.watch.then_some(self.wake), docs);
        self.settle_into(fx, docs, out);
        if opened {
            let entered = self.vault.key();
            self.vault.config.take_folders(&self.stored, &entered);
        }
        opened
    }

    /// Remember the open vault's tabs, then open `dir` and bring back its own tabs
    /// (`Command::SwitchVault`, whose folder is not looked at first). False when the open
    /// vault could not be left (see `open_vault`).
    pub fn switch_vault(&mut self, dir: PathBuf, docs: &mut dyn Docs) -> (bool, Vec<Effect>) {
        self.call(|c, out| c.switch_into(dir, docs, out))
    }

    fn switch_into(&mut self, dir: PathBuf, docs: &mut dyn Docs, out: &mut Vec<Effect>) -> bool {
        self.keep_session();
        if !self.enter(dir, docs, out) {
            return false;
        }
        let Some(dir) = self.vault.root.clone() else {
            return false;
        };
        // (another vault: a relative path means another folder here)
        self.ws.collapsed.clear();
        if let Some(s) = self.sessions.get(&dir).cloned() {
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
        let Some(v) = self.vault.folder().map(Path::to_path_buf) else {
            return;
        };
        self.ws.collapsed = Workspace::read_collapsed(s, &v);
        let Some((tabs, active)) = Workspace::read_session(s, &v) else {
            return;
        };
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
    pub fn show_tab(
        &mut self,
        tab: Tab,
        new_tab: bool,
        record: bool,
        docs: &mut dyn Docs,
    ) -> Vec<Effect> {
        self.call(|c, out| c.show_into(tab, new_tab, record, docs, out))
            .1
    }

    /// Open a file in the current tab (or a new one).
    fn open_into(
        &mut self,
        rel: PathBuf,
        new_tab: bool,
        docs: &mut dyn Docs,
        out: &mut Vec<Effect>,
    ) {
        if !inside(&rel) {
            // a file card, a menu entry or a link that leads out of the vault (`/etc/hosts`,
            // `../other/app`): nothing is read, shown or handed to the system
            out.push(Effect::Error {
                msg: tr("“{}” is not a file in the vault. It was not opened.")
                    .replace("{}", &rel.display().to_string()),
                file: None,
            });
            return;
        }
        // (a file the app shows nothing of gets a tab as well, which says what it is: no other
        // program is started because a file was clicked)
        self.show_into(Tab::of_file(rel), new_tab, true, docs, out);
    }

    pub(crate) fn show_into(
        &mut self,
        tab: Tab,
        new_tab: bool,
        record: bool,
        docs: &mut dyn Docs,
        out: &mut Vec<Effect>,
    ) {
        self.place(tab, new_tab, record, docs, out);
        self.release(docs); // of the tab this one took the place of
    }

    /// Read the canvas or base of `tab`, unless it is held already.
    fn load_doc(&mut self, tab: &Tab, docs: &mut dyn Docs) {
        if let Tab::Base(p) = tab
            && !docs.open(p)
        {
            let base = self.vault.open_base(p);
            docs.show_base(p, base);
        }
        if let Tab::Canvas(p) = tab
            && let Some(doc) = self.vault.open_canvas(p, docs.open(p))
        {
            docs.show_canvas(p, doc);
        }
        if let Tab::Script(p) = tab
            && !docs.open(p)
        {
            let text = self.vault.open_script(p);
            docs.show_script(p, &text);
        }
    }

    /// `show_into`, keeping what the tabs that are gone held: for the caller to let go.
    fn place(
        &mut self,
        tab: Tab,
        new_tab: bool,
        record: bool,
        docs: &mut dyn Docs,
        out: &mut Vec<Effect>,
    ) {
        self.save_typed_into(docs, out);
        if let (Some(p), Some(_)) = (tab.file(), &self.vault.root) {
            // (under the path the vault is kept by)
            let abs = self.vault.key().join(p);
            let recent = &mut self.ws.recent;
            if recent.first() != Some(&abs) {
                recent.retain(|r| *r != abs);
                recent.insert(0, abs);
                recent.truncate(crate::settings::RECENT_MAX);
            }
        }
        out.push(Effect::StopEditing);
        self.load_doc(&tab, docs);
        if tab == Tab::Trash {
            self.list_trash(self.trash_said.clone());
        }
        let ws = &mut self.ws;
        let existing = ws
            .tabs
            .get(ws.active)
            .filter(|t| t.tab == tab)
            .map(|_| ws.active)
            .or_else(|| ws.tabs.iter().position(|t| t.tab == tab));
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

    /// Read what is in the trash again (`trash`), and say `said` with it.
    fn list_trash(&mut self, said: Option<String>) {
        self.trash = self.vault.trash_items();
        self.trash_said = said;
        self.trash_stale = false;
    }

    /// Read the trash again where something went to it since (`trash_stale`): for a trash
    /// view as it is shown, in whichever pane or window. A call of the core does it itself
    /// where the trash tab is the one shown.
    pub fn fresh_trash(&mut self) {
        if self.trash_stale {
            self.list_trash(None);
        }
    }

    /// Show a heading or block of a note (`Effect::ShowLine`), in Live Preview where the note
    /// is shown as source.
    fn goto_section(&mut self, rel: &Path, frag: &str, out: &mut Vec<Effect>) {
        let Some(text) = self.vault.note(rel).map(|n| n.text.clone()) else {
            return;
        };
        let lines: Vec<&str> = text.split('\n').collect();
        if let Some((s, _)) = md::section(&lines, frag) {
            self.line_into(rel, s, out);
        }
    }

    /// Show line `line` of the note `rel` the active tab shows (`Effect::ShowLine`), in Live
    /// Preview where the note is shown as source.
    fn line_into(&mut self, rel: &Path, line: usize, out: &mut Vec<Effect>) {
        out.push(Effect::ShowLine {
            rel: rel.to_path_buf(),
            line,
        });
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
        if self.vault.known().is_empty()
            && self.vault.written().is_empty()
            && docs.paths().is_empty()
        {
            return;
        }
        let mut shown: HashSet<PathBuf> = self
            .ws
            .tabs
            .iter()
            .filter_map(|t| t.tab.file().cloned())
            .collect();
        if !self.fresh {
            // the frontend is asked only where something is not shown here: what it shows
            // elsewhere lets go of no more
            if !self.vault.lets_go(&shown, docs) {
                return;
            }
            // (the frontend cannot tell now what it shows: nothing is let go)
            let Some(elsewhere) = docs.shown_elsewhere() else {
                return;
            };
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

    /// Where links a rename or move rewrote still wait to be written (`Vault::save_relinks`),
    /// all that waits is written now (`flush`): before what reads or changes the files on
    /// disk itself (git, the agent's Python, a script that goes on after its rename).
    pub fn relinks_first(&mut self, docs: &mut dyn Docs) -> Vec<Effect> {
        self.call(|c, out| c.relinks_first_into(docs, out)).1
    }

    pub(crate) fn relinks_first_into(&mut self, docs: &mut dyn Docs, out: &mut Vec<Effect>) {
        if self.vault.relinks_waiting() > 0 {
            self.flush_into(docs, out);
        }
    }

    /// While a script or the agent's Python runs (`script::Host::running`), the links a
    /// rename or move rewrote are written at once, as before they were left to the frames:
    /// the run reads the files itself, at any moment.
    fn relinks_now_into(&mut self, docs: &mut dyn Docs, out: &mut Vec<Effect>) {
        if self.scripts.as_ref().is_some_and(|h| h.running()) {
            self.relinks_first_into(docs, out);
        }
    }

    /// Write what was typed (`Vault::save_typed`): the links a rename rewrote stay for the
    /// frames that write them. For a frontend that only wants an edit of its own on disk now
    /// (a canvas let go after a drag).
    pub fn save_typed(&mut self, docs: &mut dyn Docs) -> Vec<Effect> {
        self.call(|c, out| c.save_typed_into(docs, out)).1
    }

    fn save_typed_into(&mut self, docs: &mut dyn Docs, out: &mut Vec<Effect>) {
        let fx = self.vault.save_typed(docs);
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

    /// The vault a recent file is in (`Workspace::recent`: its whole path, under the path
    /// its vault is kept by), and the file in it: the innermost of the known vaults and the
    /// open one whose path it is under. None for a file of no vault that is known.
    pub fn recent_place(&self, path: &Path) -> Option<(PathBuf, PathBuf)> {
        let known = self
            .vaults
            .iter()
            .chain(&self.vault.root)
            .filter(|v| path.starts_with(v))
            .max_by_key(|v| v.components().count())?;
        Some((known.clone(), path.strip_prefix(known).ok()?.to_path_buf()))
    }

    /// The file `rel` of the open vault is bookmarked.
    pub fn bookmarked(&self, rel: &Path) -> bool {
        crate::bookmarks::marked(&self.ws.bookmarks, &self.vault.key(), rel)
    }

    /// The bookmarked files of the open vault, in the order they were marked.
    pub fn marks(&self) -> Vec<PathBuf> {
        crate::bookmarks::files(&self.ws.bookmarks, &self.vault.key())
    }

    /// Link that opens the file `rel` from anywhere (`vaults::uri_for`).
    pub fn uri_for(&self, rel: &Path) -> String {
        crate::vaults::uri_for(self.vault.root.as_deref(), &self.vaults, rel)
    }

    /// The vault the link `link` means, and the file in it it names (`Link::vault`).
    pub fn link_vault(
        &self,
        link: &crate::vaults::Link,
        chosen: Option<PathBuf>,
    ) -> (crate::vaults::LinkVault, Option<String>) {
        link.vault(&self.vaults, self.vault.root.as_deref(), chosen)
    }
}
