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
    /// a file the app does not show itself is handed to the system's app for it. Not from a
    /// terminal, which can be on another machine than its user (over SSH) and whose screen
    /// the other app's output would write over: the user is told instead.
    pub hand_off: bool,
    /// another vault was opened in this call: the frontend shows nothing more of the last one
    /// (`Effect::Opened`), so what it shows elsewhere keeps nothing open
    fresh: bool,
    /// why the last save could not write the settings and the tabs (`settings_error`)
    settings_error: Option<String>,
    /// a save found the settings locked by another program, and is tried again (`tick`):
    /// since when, and whether its failure is told at each try (`store_into`)
    settings_wait: Option<(Instant, bool)>,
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
}

impl Loss {
    pub fn is_empty(&self) -> bool {
        self.edits.is_empty() && !self.settings
    }

    /// Nothing is lost by this that is not lost by `agreed` as well.
    pub fn within(&self, agreed: &Loss) -> bool {
        (!self.settings || agreed.settings) && self.edits.iter().all(|rel| agreed.edits.contains(rel))
    }

    /// As what a quit is held back for it: for the edits where there are any (the settings
    /// may be lost beside them), else for the settings.
    pub fn held_as(&self) -> Quit {
        if !self.edits.is_empty() {
            Quit::Edits
        } else if self.settings {
            Quit::Settings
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
}

impl Default for Core {
    fn default() -> Self {
        Core { vault: Vault::default(), ws: Workspace::default(), vaults: vec![], sessions: HashMap::new(), workspaces: BTreeMap::new(), workspace: String::new(), stored: Settings::default(), store: None, wake: || {}, hand_off: true, fresh: false, settings_error: None, settings_wait: None, shown: None }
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
        self.workspaces = s.workspaces.clone();
        self.ws.recent = s.recent.iter().filter(|p| p.exists()).cloned().collect();
        self.ws.bookmarks = s.bookmarks.clone();
        self.vaults = s.vaults.iter().filter(|v| v.is_dir()).cloned().collect();
        let own = s.vault.clone().filter(|v| v.is_dir());
        let last = named.or_else(|| s.vault.clone()).filter(|v| v.is_dir());
        let mut shown = Shown { held: s.clone(), recent: self.ws.recent.clone(), vaults: self.vaults.clone(), session: None };
        if let Some(v) = &last {
            if !self.vaults.contains(v) {
                self.vaults.push(v.clone());
                // (the vault open last, back in the list; one the user named is their change)
                if own.as_ref() == Some(v) {
                    shown.vaults.push(v.clone());
                }
            }
        }
        for v in &self.vaults {
            // (an earlier version kept them under the text of the path, whatever the path)
            if let Some(text) = s.sessions.get(v).or_else(|| s.sessions.get(Path::new(&*v.to_string_lossy()))) {
                self.sessions.insert(v.clone(), text.clone());
            }
        }
        self.stored = s;
        if let Some(v) = last {
            if self.switch_into(v.clone(), docs, out) && own.as_ref() == Some(&v) {
                shown.session = Some((v, self.ws.session()));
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
        self.vault.config.keep(s);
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
    /// restored on the next start.
    fn keep_session(&mut self) {
        if let Some(v) = &self.vault.root {
            self.sessions.insert(v.clone(), self.ws.session());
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
    pub fn shutdown(&mut self, docs: &mut dyn Docs) -> (Quit, Vec<Effect>) {
        let (kept, mut out) = self.keep_pending(docs);
        if !kept {
            return (Quit::Edits, out);
        }
        out.extend(self.save(docs));
        let quit = if self.settings_wait.is_some() {
            Quit::Waiting
        } else if self.settings_error.is_some() {
            Quit::Settings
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
    /// edit could be kept nowhere. What failed of either is said (`Ended`), both where both
    /// did.
    ///
    /// `wait`: how long a lock another program holds on the settings is waited for here, at
    /// most. Nothing looks again after this (`settings_waiting` is over): where the lock is
    /// held for all of that, the settings are not written, and that is said. The caller
    /// names what it can wait: the time it has left to end in, or as good as none where the
    /// user said to quit all the same.
    pub fn end(&mut self, wait: Duration, docs: &mut dyn Docs) -> (Ended, Vec<Effect>) {
        let (kept, mut out) = self.keep_pending(docs);
        let lost = if kept { vec![] } else { out.iter().filter_map(|e| if let Effect::Error { msg, .. } = e { Some(msg.clone()) } else { None }).collect() };
        self.settings_into(true, Some(wait), &mut out);
        (Ended { kept, lost, settings: self.settings_error.clone() }, out)
    }

    /// What ending the frontend now would lose, from what the core holds (the disk is not
    /// read, as for `quit_held`): the files whose pending edit has no copy that outlasts the
    /// program, as the last try to keep them left it (`shutdown`, `end`, `keep_pending`),
    /// and whether the settings and the tabs are unwritten (their last save failed, or
    /// still waits for another program). What a frontend shows with the question about a
    /// quit held back.
    pub fn at_stake(&self, docs: &dyn Docs) -> Loss {
        Loss { edits: self.vault.uncopied_files(docs), settings: self.settings_error.is_some() || self.settings_wait.is_some() }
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
    /// save of the settings still waits for another program (`Quit::Waiting`). False once
    /// that is over (the save went through meanwhile, the edit was saved or answered):
    /// there is nothing left to ask about. (After `Quit::Waiting` the settings are written,
    /// or could not be: `settings_error`.)
    pub fn quit_held(&self, quit: Quit, docs: &dyn Docs) -> bool {
        match quit {
            Quit::Saved => false,
            Quit::Edits => self.vault.uncopied(docs),
            Quit::Settings => self.settings_error.is_some(),
            Quit::Waiting => self.settings_wait.is_some(),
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

    fn settle_into(&mut self, fx: Vec<Effect>, docs: &mut dyn Docs, out: &mut Vec<Effect>) {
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
                }
                Effect::Moved { from, to } => {
                    let remap = |p: &Path| crate::paths::moved(p, &from, &to);
                    self.ws.moved(&remap);
                    crate::bookmarks::moved(&mut self.ws.bookmarks, &self.vault.key(), &remap);
                }
                Effect::Created(rel) => {
                    let new_tab = !matches!(self.ws.tab(), Tab::Empty);
                    self.open_into(rel, new_tab, docs, out);
                }
                Effect::Open { rel, new_tab } => self.open_into(rel, new_tab, docs, out),
                Effect::Opened { first } => {
                    self.fresh = true;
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

    fn run_into(&mut self, cmd: Command, docs: &mut dyn Docs, out: &mut Vec<Effect>) {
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
                if let Some(t) = self.ws.tabs.get_mut(self.ws.active) {
                    if t.mode == Mode::Reading {
                        t.mode = dm;
                    }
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
                crate::bookmarks::toggle(&mut self.ws.bookmarks, &self.vault.key(), &p);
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
                if let (false, Some(v)) = (self.vault.is_watched(), self.vault.root.clone()) {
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
            Pref::SmartQuotes(on) => self.stored.smart_quotes = on,
            Pref::SmartDashes(on) => self.stored.smart_dashes = on,
            Pref::TextReplace(on) => self.stored.text_replace = on,
            Pref::Language(i) => i18n::set_lang(i.min(i18n::LANGUAGES.len() - 1)),
            Pref::TemplateFolder(f) => c.template_folder = f.trim().to_string(),
            Pref::AttachmentFolder(f) => c.attach_folder = f.trim().to_string(),
            Pref::UniqueFolder(f) => c.unique_folder = f.trim().to_string(),
            Pref::SnapshotMinutes(n) => c.snap_minutes = n.clamp(1, 120),
            Pref::SnapshotDays(n) => c.snap_days = n.clamp(1, 365),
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
    pub fn open_vault(&mut self, dir: PathBuf, docs: &mut dyn Docs) -> (bool, Vec<Effect>) {
        self.call(|c, out| {
            let (opened, fx) = c.vault.open_folder(dir, c.wake, docs);
            c.settle_into(fx, docs, out);
            opened
        })
    }

    /// Remember the open vault's tabs, then open `dir` and bring back its own tabs
    /// (`Command::SwitchVault`, whose folder is not looked at first). False when the open
    /// vault could not be left (see `open_vault`).
    pub fn switch_vault(&mut self, dir: PathBuf, docs: &mut dyn Docs) -> (bool, Vec<Effect>) {
        self.call(|c, out| c.switch_into(dir, docs, out))
    }

    fn switch_into(&mut self, dir: PathBuf, docs: &mut dyn Docs, out: &mut Vec<Effect>) -> bool {
        self.keep_session();
        let (opened, fx) = self.vault.open_folder(dir.clone(), self.wake, docs);
        self.settle_into(fx, docs, out);
        if !opened {
            return false;
        }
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
        let Some(v) = self.vault.root.clone() else { return };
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
        let tab = Tab::of_file(rel.clone());
        if let Tab::File(_) = tab {
            let name = crate::paths::rel_str(&rel);
            if !md::is_image(&name) && !md::is_media(&name) {
                if !self.hand_off {
                    out.push(Effect::Error { msg: tr("“{}” can only be opened by another program, which is not possible here.").replace("{}", &name), file: None });
                } else if let Some(v) = &self.vault.root {
                    crate::sys::open_external(&v.join(&rel));
                }
                return;
            }
        }
        self.show_into(tab, new_tab, true, docs, out);
    }

    fn show_into(&mut self, tab: Tab, new_tab: bool, record: bool, docs: &mut dyn Docs, out: &mut Vec<Effect>) {
        self.place(tab, new_tab, record, docs, out);
        self.release(docs); // of the tab this one took the place of
    }

    /// Read the canvas or base of `tab`, unless it is held already.
    fn load_doc(&mut self, tab: &Tab, docs: &mut dyn Docs) {
        if let Tab::Base(p) = tab {
            if !docs.open(p) {
                let base = self.vault.open_base(p);
                docs.show_base(p, base);
            }
        }
        if let Tab::Canvas(p) = tab {
            if let Some(doc) = self.vault.open_canvas(p, docs.open(p)) {
                docs.show_canvas(p, doc);
            }
        }
    }

    /// `show_into`, keeping what the tabs that are gone held: for the caller to let go.
    fn place(&mut self, tab: Tab, new_tab: bool, record: bool, docs: &mut dyn Docs, out: &mut Vec<Effect>) {
        self.flush_into(docs, out);
        if let (Some(p), Some(v)) = (tab.file(), &self.vault.root) {
            let abs = v.join(p);
            let recent = &mut self.ws.recent;
            if recent.first() != Some(&abs) {
                recent.retain(|r| *r != abs);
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

    fn flush_into(&mut self, docs: &mut dyn Docs, out: &mut Vec<Effect>) {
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

    /// The file `rel` of the open vault is bookmarked.
    pub fn bookmarked(&self, rel: &Path) -> bool {
        crate::bookmarks::marked(&self.ws.bookmarks, &self.vault.key(), rel)
    }

    /// Link that opens the file `rel` from anywhere (`vaults::uri_for`).
    pub fn uri_for(&self, rel: &Path) -> String {
        crate::vaults::uri_for(self.vault.root.as_deref(), &self.vaults, rel)
    }
}
