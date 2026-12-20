//! Writing the vault: edits that wait to be saved, the checked write that never replaces
//! unseen what another program wrote, and what becomes of each change the watcher reports.
//! A file that is changed on disk while it has unsaved edits here, or right after it was
//! saved, is a conflict: it is held back from every save until the user answers. What a
//! frontend holds beside the vault (an open canvas, the pictures it drew, the message it
//! shows) learns what happened from the `Effect`s these calls return.
use super::*;
use crate::canvas::file_reads;
use crate::fs::read_text;
use crate::md::{line_ending, unify};
use crate::watch::{Changes, SETTLE};

/// An edit is saved once it is this old (see `Vault::save_due`).
pub const AUTOSAVE: Duration = Duration::from_millis(400);
/// Outside changes within this time of our own save are concurrent edits, not a plain update.
pub const JUST_SAVED: Duration = Duration::from_secs(2);

/// The moment a save is stamped with (`Vault::written`). In a test time stands still
/// (`test_hooks::still`): how old a save is there is what the test says, not how long the
/// machine took.
fn saved_now() -> Instant {
    #[cfg(any(test, feature = "test-hooks"))]
    return crate::test_hooks::still();
    #[cfg(not(any(test, feature = "test-hooks")))]
    Instant::now()
}

/// How long ago the save stamped `at` was made (`saved_now`).
fn saved_for(at: Instant) -> Duration {
    saved_now().saturating_duration_since(at)
}

/// What came of a call that writes the vault or takes in what changed on disk, in the order it
/// happened. The vault is up to date already; these are for what a frontend holds beside it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    /// Something failed that the user must know about. `file`: the file whose save failed;
    /// the message is over once that file is written (`Written`).
    Error { msg: String, file: Option<PathBuf> },
    /// The file holds what the vault has now: a message about a failed save of it is over.
    Written(PathBuf),
    /// The settings and the tabs could not be written (`crate::app::Core::settings_error`):
    /// the message for the user, in the language of the interface as it is now. A frontend
    /// knows the message it shows for this by the effect, never by its text (the language
    /// may be another by the time it is over): `SettingsWritten` ends it.
    SettingsError(String),
    /// The settings and the tabs were written after a save had failed to
    /// (`crate::app::Core::settings_error` is none again): the message that told of that
    /// failure (`SettingsError`) is over, and a quit held back for it no longer is.
    SettingsWritten,
    /// A save wrote this note (a snapshot of it was taken, where one was due).
    NoteSaved(PathBuf),
    /// The file changed on disk and here at once. It waits for the user's answer
    /// (`Vault::answer_conflict`, in the order of `Vault::conflicts`); no save writes it before.
    Conflict(PathBuf),
    /// The note took the text its file holds now: an editor of it follows.
    NoteReloaded(PathBuf),
    /// The open canvas or base took the text its file holds now (`known`): its view shows it,
    /// and the changes made there are dropped (`Docs::reload`). Where that text is no canvas
    /// or base, the view keeps what it shows; the file is marked unreadable and never written.
    DocReloaded(PathBuf),
    /// A file that is no note, and no canvas or base held open (`DocReloaded` tells of
    /// those), changed on disk: what is shown of it is read anew (also a canvas or base
    /// embedded in a note).
    FileChanged(PathBuf),
    /// The open canvases and bases at this path or inside it are gone from disk, and no edit
    /// of them waits: nothing more is held of them, their views go too (`Docs::forget`).
    Gone(PathBuf),
    /// A canvas held without a tab for an edit made from outside it (`held`) is let go: that
    /// edit is on disk (`Docs::release`).
    Released(PathBuf),
    /// Files appeared, vanished or were renamed: the vault is to be read again
    /// (`Vault::refresh`).
    Rescan,
    /// The reports no longer tell what changed: every file is to be read again, also a note
    /// whose file has the time and length it had (`Vault::forget_stamps`, then as `Rescan`),
    /// and everything shown of the files anew.
    Reread,
    /// Look again after this long: changes are still settling.
    WakeAfter(Duration),
    /// Git could not do what it was asked (`crate::git::problem_effect`): `title` says what
    /// was being done, `detail` why it was not, both in the language of the interface. A
    /// frontend shows it in a dialog that offers to ask the agent about it
    /// (`Command::GitChat`).
    GitProblem { title: String, detail: String },
    /// A merge or a pull the user asked for stopped at files both sides changed
    /// (`crate::git::Outcome::Conflicts`). A frontend says so in a dialog that offers the
    /// agent's help (`Command::GitConflictChat`), to settle them by hand, or to give the
    /// merge up — with what `Core::git_conflicts` tells of them.
    GitConflicts,
    /// The remote was checked as announcing (`crate::git::Host::check`) and commits wait
    /// to be pulled: `commits` of them on the branch `upstream` (`origin/main`), which
    /// change `files` files of the vault, `clashes` of them changed here too. A frontend
    /// says so in a notice that offers to pull (`Command::GitPull`) and to show the changes.
    GitIncoming {
        commits: usize,
        files: usize,
        clashes: usize,
        upstream: String,
    },
    /// The vault was read again (`Vault::refresh`): what is shown of notes and files that
    /// are gone goes (their tabs, unless an edit of them waits; what is folded in them, their
    /// editors, what a base holds of them), and a block being edited follows its note. Told
    /// once per call, after its last read of the vault.
    Rescanned,
    /// The file or folder `from`, and all inside it, is at `to` now: tabs, bookmarks, what is
    /// folded and the editors of its notes follow it. (The open canvases and bases were told
    /// already: `Docs::moved`.)
    Moved { from: PathBuf, to: PathBuf },
    /// The file or folder at this path went to the trash: what is held of the notes it was
    /// (a base's undo, an open cell) goes, as a note made there later is another one.
    Trashed(PathBuf),
    /// A note was changed by a command (not typed), or the tab shown is another one now
    /// (`crate::app::Core`): a block being edited on its own (Live Preview) is left; an editor
    /// of the whole text shows the new one.
    StopEditing,
    /// A file was made by a command (a new note, canvas or base): it is shown, in a new tab
    /// unless the one shown is empty.
    Created(PathBuf),
    /// The command shows this file (`new_tab`: beside what is shown).
    Open { rel: PathBuf, new_tab: bool },
    /// Another vault is open and read: nothing shown of the last one stays (tabs, panes,
    /// editors, what is folded, questions asked of its files). `first` is the note shown first;
    /// none: an empty tab. (The open canvases and bases were let go already: `Docs::clear`.)
    Opened { first: Option<PathBuf> },
    /// A link led to line `line` of the note `rel`, shown now (a heading or block of it): it
    /// is scrolled to, and what is folded over it opens (`crate::app::Core`).
    ShowLine { rel: PathBuf, line: usize },
}

/// What a frontend holds of the open canvases and bases, as the vault asks for it and keeps
/// it in step. The vault keeps their text as on disk (`known`); the documents as shown are
/// the frontend's. Their changes become pending edits when they are handed over
/// (`hand_over`). What the vault does to them is done at once, through these calls; the
/// `Effect`s that tell of it (`DocReloaded`, `Gone`, `Released`) come after.
pub trait Docs {
    /// A canvas or base is open at `rel`.
    fn open(&self, rel: &Path) -> bool;
    /// The text the open canvas or base at `rel` is saved as now.
    fn text(&self, rel: &Path) -> Option<String>;
    /// It has changes that were not handed over yet.
    fn unsaved(&self, rel: &Path) -> bool;
    /// It holds what was typed and not handed over yet, also where that is no change of the
    /// file yet (a cell of a base being edited): it is not let go (`Vault::let_go`).
    fn busy(&self, rel: &Path) -> bool {
        self.unsaved(rel)
    }
    /// The canvases and bases held now.
    fn paths(&self) -> Vec<PathBuf> {
        vec![]
    }
    /// The open canvases and bases with changes not handed over yet, which are pending edits
    /// from now on: no longer marked as unsaved there.
    fn hand_over(&mut self) -> Vec<PathBuf> {
        vec![]
    }
    /// The open canvas or base at `rel` takes `text`, what its file holds now, keeping its view
    /// (pan, zoom, selection); its changes are dropped. Text that is no canvas or base leaves
    /// what it shows (the vault marked the file unreadable).
    fn reload(&mut self, _rel: &Path, _text: &str) {}
    /// Nothing more is held of the open canvases and bases at `rel` or inside it.
    fn forget(&mut self, _rel: &Path) {}
    /// Nothing more is held of the canvas or base at `rel`: no tab shows it (a canvas held
    /// without one, `hold`, is let go once its edit is on disk).
    fn release(&mut self, _rel: &Path) {}
    /// Another vault is opened: nothing of the open canvases and bases stays.
    fn clear(&mut self) {}
    /// Files moved (`remap`: old path -> new path): the open canvases and bases are known by
    /// their new paths, and what they hold of notes (a base's undo, its selection) follows.
    fn moved(&mut self, _remap: &dyn Fn(&Path) -> Option<PathBuf>) {}
    /// The cards of the open canvases follow files that moved: `follow` is asked for each one
    /// with its path and its document, and true where it changed that (its file cards, the
    /// links in its text cards: `Vault::recard`). The canvases that have changed for it,
    /// their changes not handed over yet.
    fn recard(&mut self, _follow: &dyn Fn(&Path, &mut crate::canvas::Doc) -> bool) -> Vec<PathBuf> {
        vec![]
    }
    /// Hold `doc`, the canvas at `rel` that has no tab, changed (its cards followed a move):
    /// as an open one with changes not handed over yet, until they are on disk.
    fn hold(&mut self, _rel: &Path, _doc: crate::canvas::Doc) {}
    /// A tab shows the canvas at `rel` from now on: `doc`, as read (`Vault::open_canvas`).
    fn show_canvas(&mut self, _rel: &Path, _doc: crate::canvas::Doc) {}
    /// A tab shows the base at `rel` from now on: `base`, as read (`Vault::open_base`).
    fn show_base(&mut self, _rel: &Path, _base: crate::bases::Base) {}
    /// A tab shows the script at `rel` from now on: `text`, as read (`Vault::open_script`).
    /// The frontend holds it (`crate::script::Open`), and tells what is typed into it
    /// (`Vault::edit_doc`); `text` gives it back as it is shown.
    fn show_script(&mut self, _rel: &Path, _text: &str) {}
    /// The files the frontend shows besides the tabs of the workspace (`crate::app::Core`):
    /// in other panes and windows. None while it cannot tell (a part of what it shows is
    /// being drawn on its own): nothing is let go then (`crate::app::Core::release`).
    fn shown_elsewhere(&self) -> Option<Vec<PathBuf>> {
        Some(vec![])
    }
}

/// A frontend that holds no canvases or bases.
impl Docs for () {
    fn open(&self, _: &Path) -> bool {
        false
    }
    fn text(&self, _: &Path) -> Option<String> {
        None
    }
    fn unsaved(&self, _: &Path) -> bool {
        false
    }
}

/// What a write may take the place of (`Vault::write`).
#[derive(Clone, Copy, Default)]
struct Over<'a> {
    /// only a file that still holds what was last seen of it; a file changed by another
    /// program is a conflict then, and not written. Without it the user has decided that
    /// this text replaces what is there.
    guard: bool,
    /// with `guard`: the text the file must hold, where nothing is held of it here to
    /// compare with — what a caller read of a file no tab shows (`Vault::replace`)
    base: Option<&'a str>,
    /// also a file that could not be read: for a version the user picked to put in its
    /// place, the way out when a file went bad (`Vault::restore`)
    unread: bool,
    /// only a file that is there: one that is gone was moved away by another program, and
    /// writing it would bring it back under its old name (`publish`)
    must_exist: bool,
}

/// Another of the links a rename rewrote may be written in this frame (`save_relinks`):
/// `done` are, since `start`, and a frame spends about 4 ms on them. In a test the budget is
/// a count (`test_hooks::RELINKS_PER_TICK`), so that no outcome depends on how fast the
/// machine is.
fn within_budget(done: usize, start: Instant) -> bool {
    #[cfg(any(test, feature = "test-hooks"))]
    if let Some(count) = crate::test_hooks::RELINKS_PER_TICK.get() {
        return done < count;
    }
    let _ = done;
    start.elapsed() < Duration::from_millis(4)
}

/// `msg` with “{}” for the file, and the system's reason.
fn failed(msg: &str, rel: &Path, why: impl std::fmt::Display) -> Effect {
    Effect::Error {
        msg: format!(
            "{} ({why})",
            crate::i18n::tr(msg).replace("{}", &rel_str(rel))
        ),
        file: None,
    }
}

/// Put `text` in the place of the file at `at` (a link: of the file it leads to), which must
/// hold a text that `expect` accepts (`None`: whatever it holds, as the user decided). A file
/// that is not there is written anew, unless it `must_exist`: then another program moved it
/// away, and putting a file there would undo that.
///
/// The whole text goes into a file of our own next to it, onto the disk, and takes the name
/// in one step (`fs::write_over`): at no moment is the name free or half a file under it,
/// whatever ends the program. What the file holds is read right before; a change another
/// program makes after that look is found by the watcher, as any other.
/// What became of a save (`publish`).
pub(super) enum Published {
    /// the new text is in place
    Done,
    /// nothing was written: the file held something else than expected, or is gone, or
    /// another program put one there at that moment. What is there is left as it was found.
    Changed,
    /// it could not be done; the file is as it was
    Failed(String),
}

pub(super) fn publish(
    at: &Path,
    text: &str,
    expect: Option<&dyn Fn(&str) -> bool>,
    must_exist: bool,
) -> Published {
    use std::io::ErrorKind::{AlreadyExists, InvalidData, NotFound};
    #[cfg(any(test, feature = "test-hooks"))]
    if crate::test_hooks::DENY_SAVE.get() {
        return Published::Failed(
            std::io::Error::from(std::io::ErrorKind::PermissionDenied).to_string(),
        );
    }
    match read_text(at) {
        Err(e) if e.kind() == NotFound && must_exist => return Published::Changed,
        Err(e) if e.kind() == NotFound => {
            return match crate::fs::write_new(at, text.as_bytes()) {
                Ok(()) => Published::Done,
                // (another program put a file there at this very moment: that one stays)
                Err(e) if e.kind() == AlreadyExists => Published::Changed,
                Err(e) => Published::Failed(e.to_string()),
            };
        }
        Ok(disk) if expect.is_some_and(|accepts| !accepts(&disk)) => return Published::Changed,
        Ok(_) => {}
        // (what is no text is no version of ours)
        Err(e) if e.kind() == InvalidData && expect.is_some() => return Published::Changed,
        Err(e) if e.kind() == InvalidData => {}
        Err(e) => return Published::Failed(e.to_string()),
    }
    match crate::fs::write_over(at, text.as_bytes()) {
        Ok(()) => Published::Done,
        Err(e) => Published::Failed(e.to_string()),
    }
}

impl Vault {
    /// The notes, canvases and bases whose text is not on disk yet, each with the time its
    /// save is due.
    pub fn dirty(&self) -> &HashMap<PathBuf, Instant> {
        &self.dirty
    }

    /// The files changed on disk and here at the same time, in the order they were noticed.
    pub fn conflicts(&self) -> &[PathBuf] {
        &self.conflicts
    }

    /// The folders that could not be listed when the vault was last read.
    pub fn blind(&self) -> &[PathBuf] {
        &self.blind
    }

    /// A folder that could not be listed is due to be read again (by a rescan).
    pub fn retry_due(&self, now: Instant) -> bool {
        !self.blind.is_empty() && now >= self.blind_due
    }

    /// The system reports changes made to the vault by other programs.
    pub fn is_watched(&self) -> bool {
        self.watch.is_some()
    }

    /// Why the open vault is not watched, until the user has seen it.
    pub fn watch_error(&self) -> Option<&str> {
        self.watch_error.as_deref()
    }

    /// The user has seen why the vault is not watched.
    pub fn dismiss_watch_error(&mut self) {
        self.watch_error = None;
    }

    /// Watch the vault at `dir`, which is being opened or read again; `wake` is called on the
    /// watcher thread after each report. Where the system refuses, the vault is shown and
    /// edited all the same: `watch_error` says why changes made by other programs do not show
    /// up, and how they are read.
    pub fn watch_folder(&mut self, dir: &Path, wake: impl Fn() + Send + 'static) {
        self.unwatched = false;
        (self.watch, self.watch_error) = match Watch::new(dir, wake) {
            Ok(w) => (Some(w), None),
            Err(e) => (None, Some(crate::i18n::tr("Changes made by other programs do not show up in this vault: the folder could not be watched ({}). View > Force Reload reads the vault again.").replace("{}", &e.to_string()))),
        };
    }

    /// The vault that is being opened is watched by nothing, as its frontend wants it
    /// (`Core::watch`): no watcher is asked for and nothing is amiss (`watch_error`). What
    /// the vault writes itself is told in the watcher's place (`stirred`).
    pub(super) fn leave_unwatched(&mut self) {
        (self.watch, self.watch_error, self.unwatched) = (None, None, true);
    }

    /// The note at `rel` holds `text` now, typed here: pending until it is saved. A note
    /// that could not be read takes no edit. The text is held with `\n` alone, and saved in
    /// the note's style (`Note::eol`) whatever line ends it was handed with.
    pub fn set_text(&mut self, rel: &Path, text: String) {
        if self.unreadable.iter().any(|p| p == rel) {
            return; // what is on disk was never seen: no edit may replace it
        }
        self.edited(rel);
        let first = !self.dirty.contains_key(rel);
        // (links a rename rewrote, and now more: no longer a relink alone)
        let relink = self.relinks.remove(rel);
        // whose edit it is: a command's alone only while nothing the user typed waits with it
        if !self.by_command {
            self.replacing.remove(rel);
        } else if first || relink {
            self.replacing.insert(rel.to_path_buf());
        }
        if let Some(n) = self.note_mut(rel) {
            let old = first.then(|| n.file_text().into_owned());
            n.take_edit(text);
            let shape = n.reparse();
            self.reshaped(shape);
            if let Some(old) = old {
                self.seen.insert(rel.to_path_buf(), old); // what the file holds, until this is saved
            }
            self.dirty.insert(rel.to_path_buf(), Instant::now());
        }
    }

    /// The file at `rel` has an edit that is not on disk yet; a save that was due already
    /// stays due.
    pub fn keep_pending(&mut self, rel: &Path) {
        self.dirty
            .entry(rel.to_path_buf())
            .or_insert_with(Instant::now);
    }

    /// The open canvas or base at `rel` was changed just now: saved like any edit.
    pub fn edit_doc(&mut self, rel: &Path) {
        self.dirty.insert(rel.to_path_buf(), Instant::now());
    }

    /// An edit not held back by a conflict is old enough at `now` to be saved (`flush`). The
    /// links a rename rewrote have their own time (`relink_due`).
    pub fn save_due(&self, now: Instant) -> bool {
        self.dirty
            .iter()
            .filter(|(r, _)| !self.conflicts.contains(r) && !self.relinks.contains(*r))
            .map(|(_, t)| now.saturating_duration_since(*t))
            .max()
            .is_some_and(|t| t > AUTOSAVE)
    }

    /// An edit not held back by a conflict waits to be saved: look again after `AUTOSAVE`.
    /// Not the links a rename rewrote (`relink_due`).
    pub fn saves_waiting(&self) -> bool {
        self.dirty
            .keys()
            .any(|r| !self.conflicts.contains(r) && !self.relinks.contains(r))
    }

    /// The links a rename or move rewrote that are not on disk yet (`save_relinks`): how many
    /// notes, not those that wait for the answer to a conflict.
    pub fn relinks_waiting(&self) -> usize {
        self.relinks
            .iter()
            .filter(|r| self.dirty.contains_key(*r) && !self.conflicts.contains(r))
            .count()
    }

    /// When the next of those is to be written: at once, or after a save of it failed, a
    /// few seconds later. None where none waits.
    pub fn relink_due(&self) -> Option<Instant> {
        self.relinks
            .iter()
            .filter(|r| !self.conflicts.contains(r))
            .filter_map(|r| self.dirty.get(r).copied())
            .min()
    }

    /// Write the links a rename or move rewrote that are due at `now`, in the order of their
    /// paths: one at least, then while this has taken less than 4 ms (`within_budget`).
    /// Called after the typed edits are saved; each is saved as they are (`save_into`), and
    /// only over its file: one that another program deleted or moved away meanwhile is given
    /// up (the note goes back to what its file held, and the vault is read again).
    pub fn save_relinks(&mut self, now: Instant, docs: &mut dyn Docs) -> Vec<Effect> {
        let mut fx = vec![];
        let (start, mut done, mut from) = (Instant::now(), 0, PathBuf::new());
        // (one written is due no more in this frame: saved, given up, failed or in conflict)
        while done == 0 || within_budget(done, start) {
            let Some(rel) = self
                .relinks
                .range(from..)
                .find(|r| {
                    !self.conflicts.contains(r) && self.dirty.get(*r).is_some_and(|t| *t <= now)
                })
                .cloned()
            else {
                break;
            };
            self.save_into(&rel, true, docs, &mut fx);
            (done, from) = (done + 1, rel);
        }
        if done > 0 {
            self.after_flush(docs, &mut fx);
        }
        fx
    }

    /// The files a flush saves, in the order it saves them: the pending edits but those
    /// held back by a conflict that waits for an answer.
    pub fn pending_saves(&self) -> Vec<PathBuf> {
        let mut rels: Vec<PathBuf> = self
            .dirty
            .keys()
            .filter(|r| !self.conflicts.contains(r))
            .cloned()
            .collect();
        rels.sort(); // a fixed order: the message of the last failure stays the same one
        rels
    }

    /// The text a file with a pending edit is saved as: a note's text, or an open canvas or
    /// base written out; its lines ending as its file's do (`Note::file_text`).
    pub fn pending_text(&self, rel: &Path, docs: &dyn Docs) -> Option<String> {
        if let Some(n) = self.note(rel) {
            return Some(n.file_text().into_owned());
        }
        // a canvas or base keeps the line ends of its file as well (JSON and YAML read either)
        let eol = self
            .known
            .get(rel)
            .and_then(|k| line_ending(k))
            .unwrap_or_default();
        docs.text(rel).map(|t| unify(&t, eol).into_owned())
    }

    /// Write one pending edit to disk. When the write fails it stays pending (the user is
    /// told, and the autosave tries again in a few seconds).
    /// `guard`: not over a version another program wrote in the meantime (see `write_checked`).
    pub fn save(&mut self, rel: &Path, guard: bool, docs: &mut dyn Docs) -> (bool, Vec<Effect>) {
        let mut fx = vec![];
        let saved = self.save_into(rel, guard, docs, &mut fx);
        (saved, fx)
    }

    fn save_into(
        &mut self,
        rel: &Path,
        guard: bool,
        docs: &mut dyn Docs,
        fx: &mut Vec<Effect>,
    ) -> bool {
        let Some(t) = self.pending_text(rel, &*docs) else {
            self.dirty.remove(rel); // nothing is held of it any more
            return true;
        };
        // (an edit a command made, and the links a rename rewrote, take the place of their
        // file only: `by_command`, `relinks`)
        let only_over = guard && (self.replacing.contains(rel) || self.relinks.contains(rel));
        if self.write(
            rel,
            &t,
            Over {
                guard,
                must_exist: only_over,
                ..Over::default()
            },
            fx,
        ) {
            self.dirty.remove(rel);
            self.replacing.remove(rel);
            self.relinks.remove(rel);
            if self.note(rel).is_some() {
                fx.push(Effect::NoteSaved(rel.to_path_buf()));
                self.snapshot(rel, &t); // right after the write, before the next one
            }
            true
        } else if only_over && self.dir().is_some_and(|v| !v.join(rel).is_file()) {
            // its file was moved away or deleted: the edit is taken back (the note holds
            // what its file held, and goes with the next reading of the vault), not kept
            // to make the file anew under its old name, now or at a later try
            self.replacing.remove(rel);
            self.relinks.remove(rel);
            match self.seen.remove(rel) {
                Some(before) => self.reload_note_into(rel, before, fx),
                None => drop(self.dirty.remove(rel)),
            }
            fx.push(Effect::Rescan);
            false
        } else {
            self.dirty
                .insert(rel.to_path_buf(), Instant::now() + Duration::from_secs(5));
            false
        }
    }

    /// The edits of notes made from now on are a command's (a script's, the agent's), not
    /// typed by the user (`on`), or no longer. Such an edit of a note that had none pending
    /// is saved only over the note's file, at once and at every later try: where another
    /// program moved the file away or deleted it meanwhile, it is not made anew under its
    /// old name — the edit is taken back, and whoever looks is told. What the user types
    /// into the note makes the edit theirs again: that is kept, and saved, as ever.
    pub fn by_command(&mut self, on: bool) {
        self.by_command = on;
    }

    /// What follows the saves of a flush (`pending_saves`, each `save`d).
    fn after_flush(&mut self, docs: &mut dyn Docs, fx: &mut Vec<Effect>) {
        // the text a file held before an edit is kept only while that edit is pending
        self.seen.retain(|rel, _| self.dirty.contains_key(rel));
        self.replacing.retain(|rel| self.dirty.contains_key(rel));
        self.relinks.retain(|rel| self.dirty.contains_key(rel));
        self.release_held_into(docs, fx);
    }

    /// Let go of the canvases held without a tab (`held`) whose edit is pending no more: it
    /// is on disk, or was dropped for the version there. A flush does this for what it saved;
    /// a frontend calls it after an answer to a conflict (`answer_conflict`), which saves or
    /// drops one edit without a flush. Nothing else is saved or changed by it.
    pub fn release_held(&mut self, docs: &mut dyn Docs) -> Vec<Effect> {
        let mut fx = vec![];
        self.release_held_into(docs, &mut fx);
        fx
    }

    fn release_held_into(&mut self, docs: &mut dyn Docs, fx: &mut Vec<Effect>) {
        // a canvas held only for such an edit goes with it; one that still waits (a failed
        // save, a conflict without an answer) stays
        if !self.held.is_empty() {
            let done: Vec<PathBuf> = self
                .held
                .iter()
                .filter(|rel| !self.dirty.contains_key(*rel))
                .cloned()
                .collect();
            for rel in done {
                self.held.remove(&rel);
                self.known.remove(&rel);
                self.written.remove(&rel);
                docs.release(&rel);
                fx.push(Effect::Released(rel));
            }
        }
    }

    /// Write the pending edits to disk: notes, canvases and bases alike. One stays pending
    /// while a conflict about its file waits for an answer, and when the write fails. A file
    /// that another program changed in the meantime is not written over: that is a conflict.
    pub fn flush(&mut self, docs: &mut dyn Docs) -> Vec<Effect> {
        let mut fx = vec![];
        self.flush_into(docs, &mut fx);
        fx
    }

    pub(super) fn flush_into(&mut self, docs: &mut dyn Docs, fx: &mut Vec<Effect>) {
        self.flush_some(true, docs, fx);
    }

    /// `flush`, but the links a rename or move rewrote stay pending, for the frames after
    /// (`save_relinks`): what a command does that only wants what was typed on disk (another
    /// tab shown, a task ticked). What reads or changes the files on disk otherwise (a
    /// script, git, another rename, quitting) calls `flush`.
    pub fn save_typed(&mut self, docs: &mut dyn Docs) -> Vec<Effect> {
        let mut fx = vec![];
        self.save_typed_into(docs, &mut fx);
        fx
    }

    pub(super) fn save_typed_into(&mut self, docs: &mut dyn Docs, fx: &mut Vec<Effect>) {
        self.flush_some(false, docs, fx);
    }

    /// The pending edits saved; the links a rename rewrote too where `relinks`.
    fn flush_some(&mut self, relinks: bool, docs: &mut dyn Docs, fx: &mut Vec<Effect>) {
        // a canvas marks its own changes; from here on they are pending edits like any other
        for rel in docs.hand_over() {
            self.keep_pending(&rel);
        }
        // each note's snapshot is taken right after its write, before the next one
        for rel in self.pending_saves() {
            if relinks || !self.relinks.contains(&rel) {
                // ponytail: one read of the file per save; compare mtime and size first if that ever shows
                self.save_into(&rel, true, docs, fx);
            }
        }
        self.after_flush(docs, fx);
    }

    /// Write a file of the vault, remembering the text so the watcher knows the change was ours.
    /// False when it could not be written: the user is told, and nothing counts as saved.
    /// With `guard` only where the file still holds what was last seen of it; a file changed
    /// by another program is a conflict then, and not written. Without it the user has
    /// decided that this text replaces what is there. See `publish` for how.
    pub fn write_checked(&mut self, rel: &Path, text: &str, guard: bool) -> (bool, Vec<Effect>) {
        let mut fx = vec![];
        let written = self.write(
            rel,
            text,
            Over {
                guard,
                ..Over::default()
            },
            &mut fx,
        );
        (written, fx)
    }

    /// `write_checked`, over what stands at the file as `over` says (`publish`).
    fn write(&mut self, rel: &Path, text: &str, over: Over<'_>, fx: &mut Vec<Effect>) -> bool {
        let Over {
            guard,
            base,
            unread,
            must_exist,
        } = over;
        let Some(v) = self.dir() else { return false };
        #[cfg(any(test, feature = "test-hooks"))]
        if let Some(hook) = crate::test_hooks::BEFORE_VAULT_WRITE.get() {
            hook(&v.join(rel));
        }
        let published = if !unread && self.unreadable.iter().any(|p| p == rel) {
            Published::Failed(
                crate::i18n::tr("it could not be read, so it is left untouched").to_string(),
            )
        } else {
            let ours = |disk: &str| {
                disk == text || base.map_or_else(|| self.is_ours(rel, disk), |base| disk == base)
            };
            publish(
                &v.join(rel),
                text,
                guard.then_some(&ours as &dyn Fn(&str) -> bool),
                must_exist,
            )
        };
        let tr = crate::i18n::tr;
        match published {
            Published::Done => {}
            Published::Changed => {
                // both versions stay, and the user is asked; where no version is held here
                // (a file no tab shows), or none is on disk any more (the file was moved
                // away: the vault is read again), there is nothing to ask about: the caller is told
                let there = v.join(rel).is_file();
                let held = (self.note(rel).is_some() || self.known.contains_key(rel)) && there;
                if held {
                    self.conflict(rel, fx);
                } else {
                    let msg = tr(if there {
                        "“{}” was changed by another program"
                    } else {
                        "“{}” was moved away or deleted by another program, so it was not written"
                    })
                    .replace("{}", &rel_str(rel));
                    fx.push(Effect::Error { msg, file: None });
                }
                return false;
            }
            Published::Failed(e) => {
                let msg = tr(
                    "“{}” could not be saved. The changes are kept here and saving is tried again.",
                )
                .replace("{}", &rel_str(rel));
                fx.push(Effect::Error {
                    msg: format!("{msg} ({e})"),
                    file: Some(rel.to_path_buf()),
                });
                return false;
            }
        }
        self.wrote();
        fx.push(Effect::Written(rel.to_path_buf())); // the save that failed went through now
        if let Some(k) = self.known.get_mut(rel) {
            *k = text.to_string();
        }
        self.written
            .insert(rel.to_path_buf(), (text.to_string(), saved_now()));
        // the file has another size and time now: what is known of it is looked up here,
        // once, and not by what draws it (`file_facts`)
        self.restat(rel);
        if self.note(rel).is_some() {
            // the row Bases made of this note before the write (the edit came first, the
            // autosave later) is made anew
            self.edited(rel);
        } else {
            // a saved .base or canvas: its row is another one now, not only once the watcher
            // reports the write (`outside_change`, which does it again)
            self.file_changed(rel);
        }
        true
    }

    /// Put `text`, a version the user chose (a snapshot), in place of the file at `rel`:
    /// written like every save, the whole text or nothing, over whatever is there, also a
    /// version another program wrote, and a file that could not be read. It replaces what
    /// is being typed, too, but only once it is on disk: when the write fails (the user is
    /// told why), the edit made here, and its conflict, are as they were.
    pub fn restore(&mut self, rel: &Path, text: &str, docs: &mut dyn Docs) -> (bool, Vec<Effect>) {
        let mut fx = vec![];
        if !self.write(
            rel,
            text,
            Over {
                unread: true,
                ..Over::default()
            },
            &mut fx,
        ) {
            return (false, fx);
        }
        self.replaced(rel, text, docs, &mut fx);
        (true, fx)
    }

    /// Put `text` in place of the file at `rel` that is no note, for a change a command made
    /// to it (a script's, the agent's) and not the user in its tab: `text` is the whole file,
    /// made from `base`, what the caller read of it. Unlike `restore` this is no answer to
    /// anything: it is written only where the file still holds what `text` was made from —
    /// for a canvas or base that is open the version it was read as (`known`), with what was
    /// changed in its tab, else `base` itself. What another program wrote meanwhile is taken
    /// in first, as when the watcher reports it: an open file with changes here is in
    /// conflict then and waits for the user, one without shows the new version. Either way,
    /// and for a file that waits for an answer already or could not be read, nothing is
    /// written and nothing held here is changed: the caller is told why (an `Effect::Error`
    /// without a file) and works the change out anew.
    pub fn replace(
        &mut self,
        rel: &Path,
        text: &str,
        base: &str,
        docs: &mut dyn Docs,
    ) -> (bool, Vec<Effect>) {
        let mut fx = vec![];
        let before = self.known.get(rel).cloned();
        if self.changed_on_disk(rel, docs, &mut fx) {
            fx.push(Effect::Rescan); // gone, or no file any more
        }
        let tr = crate::i18n::tr;
        let name = rel_str(rel);
        let stale = if self.conflicts.iter().any(|c| c == rel) {
            Some(tr(
                "“{}” was changed by another program and here at once: it waits for an answer, and is not written before.",
            ))
        } else if self.known.get(rel) != before.as_ref() || fx.contains(&Effect::Rescan) {
            Some(tr(
                "“{}” was changed by another program meanwhile, so it was not written.",
            ))
        } else {
            None
        };
        if let Some(why) = stale {
            fx.push(Effect::Error {
                msg: why.replace("{}", &name),
                file: None,
            });
            return (false, fx);
        }
        // (and it takes the place of a file only: one that is gone by the time it is written
        // was moved away, and is not made anew where it was)
        if !self.write(
            rel,
            text,
            Over {
                guard: true,
                base: before.is_none().then_some(base),
                must_exist: true,
                ..Over::default()
            },
            &mut fx,
        ) {
            if self.dir().is_some_and(|v| !v.join(rel).is_file()) {
                fx.push(Effect::Rescan);
            }
            return (false, fx);
        }
        self.replaced(rel, text, docs, &mut fx);
        (true, fx)
    }

    /// The file at `rel` holds `text` now, put there whole (`restore`, `replace`): nothing
    /// that was held of it here waits any more.
    fn replaced(&mut self, rel: &Path, text: &str, docs: &mut dyn Docs, fx: &mut Vec<Effect>) {
        // the version is the user's answer, also to a conflict that was still open
        self.dirty.remove(rel);
        self.conflicts.retain(|c| c != rel);
        // what is on disk now is what was last saved and seen: no notification about this
        // write, and no save after the next edit, may take it for an outside change
        self.written.remove(rel);
        if self.known.contains_key(rel) {
            self.reload_doc(rel, text.to_string(), docs, fx); // an open canvas or base shows it
        }
    }

    /// A free name next to the file at `rel` for another file of it: "Note (label).md". A
    /// name that is long already is shortened for it, so that the label still fits what a
    /// file system takes as a name.
    pub fn spare(&self, rel: &Path, label: &str) -> PathBuf {
        let (base, ext) = spare_name(rel, label);
        self.unique(rel.parent().unwrap_or(Path::new("")), &base, &ext)
    }

    /// The names `spare` passed over for the file at `rel`, in their order: something stands
    /// at each (an earlier file of that label, or whatever else took the name).
    pub(super) fn spares_taken(&self, rel: &Path, label: &str) -> Vec<PathBuf> {
        let (base, ext) = spare_name(rel, label);
        let v = self.dir().unwrap_or_default();
        numbered(rel.parent().unwrap_or(Path::new("")), &base, &ext)
            .take_while(|p| fs::symlink_metadata(v.join(p)).is_ok())
            .collect()
    }

    /// A name in `folder` that nothing stands at: "base.ext", else "base 1.ext", and so on.
    pub fn unique(&self, folder: &Path, base: &str, ext: &str) -> PathBuf {
        let v = self.dir().unwrap_or_default();
        numbered(folder, base, ext)
            .find(|p| fs::symlink_metadata(v.join(p)).is_err())
            .unwrap()
    }

    /// Text of a canvas or base being opened. One that cannot be read is marked, so nothing overwrites it.
    pub fn read_open(&mut self, rel: &Path) -> String {
        self.unreadable.retain(|p| p != rel);
        match self.folder().map(|v| read_text(&v.join(rel))) {
            Some(Ok(t)) => t,
            _ => {
                self.unreadable.push(rel.to_path_buf());
                String::new()
            }
        }
    }

    /// The file at `rel` holds what cannot be shown and edited: it is never written.
    pub fn mark_unreadable(&mut self, rel: &Path) {
        if !self.unreadable.iter().any(|p| p == rel) {
            self.unreadable.push(rel.to_path_buf());
        }
    }

    /// Trust nothing that is remembered of the notes' files: the next rescan reads every
    /// note again, also one whose file has the time and length it had when it was read.
    /// Another program can have replaced it with a text as long and put its time back.
    pub fn forget_stamps(&mut self) {
        self.notes.iter_mut().for_each(|n| n.stamp = None);
        // (and every other file is read anew where it is shown)
        self.restate_all = true;
    }

    /// Take the change notifications the system delivered, once a burst has settled, and
    /// act on each path. Nothing here scans the disk: what needs that is asked for
    /// (`Effect::Rescan`, `Effect::Reread`).
    pub fn take_changes(&mut self, docs: &mut dyn Docs) -> Vec<Effect> {
        let mut fx = vec![];
        // (the folder that is watched; a report that names a file by the path the vault is
        // shown as is of the vault as well)
        let (folder, named) = (self.dir(), self.root.clone());
        let (Some(w), Some(v), Some(named)) = (&mut self.watch, folder, named) else {
            return fx;
        };
        let changes = w.take(&v, &named);
        self.stirred += u64::from(w.take_stirred());
        let Changes::Settled { due, waiting } = changes else {
            // Every file is looked at again, as when the vault is opened: the single paths
            // that still wait are among them. And every note is read, whatever time and
            // length its file has: what was missed may be a file put in its place with both.
            // A file saved here a moment ago is asked first, as if its own report had come:
            // another version of it is a conflict, here as there, and not taken silently.
            let just_saved: Vec<PathBuf> = self
                .written
                .iter()
                .filter(|(_, (_, at))| saved_for(*at) < JUST_SAVED)
                .map(|(rel, _)| rel.clone())
                .collect();
            for rel in just_saved {
                self.changed_on_disk(&rel, docs, &mut fx);
            }
            fx.push(Effect::Reread);
            return fx;
        };
        if waiting {
            fx.push(Effect::WakeAfter(SETTLE));
        }
        let mut rescan = false;
        for rel in due {
            rescan |= self.changed_on_disk(&rel, docs, &mut fx);
        }
        if rescan {
            fx.push(Effect::Rescan);
        }
        fx
    }

    /// A path changed on disk. True when the file list must be read again (something
    /// appeared, vanished or was renamed).
    pub fn outside_change(&mut self, rel: &Path, docs: &mut dyn Docs) -> (bool, Vec<Effect>) {
        let mut fx = vec![];
        let rescan = self.changed_on_disk(rel, docs, &mut fx);
        (rescan, fx)
    }

    fn changed_on_disk(&mut self, rel: &Path, docs: &mut dyn Docs, fx: &mut Vec<Effect>) -> bool {
        let Some(v) = self.dir() else { return false };
        let abs = v.join(rel);
        // looked up: the notes by their index, files and folders in their sorted lists
        let listed = |paths: &[PathBuf]| paths.binary_search_by(|p| p.as_path().cmp(rel)).is_ok();
        let folder = listed(&self.folders);
        let known = self.note(rel).is_some() || listed(&self.files) || folder;
        // (one look at what is there: what kind of entry, and what is known of a file)
        #[cfg(any(test, feature = "test-hooks"))]
        crate::test_hooks::bump(&crate::test_hooks::FILE_STATS);
        let meta = fs::metadata(&abs).ok();
        // a folder where a file was listed, or a file where a folder was, is another entry
        if meta.as_ref().is_some_and(|m| m.is_dir()) {
            return !folder;
        }
        let Some(meta) = meta.filter(|m| m.is_file()) else {
            return known;
        };
        if !known || folder {
            return true;
        }
        // its size and times are other ones now (Bases list them; the window says them)
        self.set_facts(rel, Some(crate::note::FileFacts::of(&meta)));
        let s = rel_str(rel).to_lowercase();
        if s.ends_with(".md") {
            let Ok(text) = read_text(&abs) else {
                self.mark_unreadable(rel); // what is there now was never seen: no edit may replace it
                return false;
            };
            self.unreadable.retain(|p| p != rel);
            let Some(n) = self.note(rel) else { return true };
            if *n.file_text() == text
                || self.written.get(rel).is_some_and(|(w, _)| *w == text)
                || self.seen.get(rel) == Some(&text)
            {
                self.edited(rel); // the row Bases has of it: its time may be another one
                return false; // our own write, or only the metadata changed: also under a pending edit
            }
            let editing_here = self.dirty.contains_key(rel)
                || self
                    .written
                    .get(rel)
                    .is_some_and(|(_, t)| saved_for(*t) < JUST_SAVED);
            if editing_here {
                self.conflict(rel, fx);
                self.edited(rel); // (the row Bases has of it: its time is another one)
            } else {
                self.reload_note_into(rel, text, fx);
            }
        } else {
            let doc =
                s.ends_with(".canvas") || s.ends_with(".base") || crate::script::is_script(rel);
            if doc && self.known.contains_key(rel) {
                // its tab takes the new text (`DocReloaded`), or asks (a conflict)
                self.check_doc(rel, docs, fx);
            } else {
                // a picture or other attachment, or a canvas or base no tab holds (shown
                // embedded in a note): show the new one next time
                fx.push(Effect::FileChanged(rel.to_path_buf()));
            }
            // Bases list it with its size and times, which are other ones now.
            self.file_changed(rel);
        }
        false
    }

    /// The open canvases and bases after the vault was read again: what is held of them
    /// must still be what is on disk. One whose file is gone is let go, unless an edit of it
    /// waits or its folder could not be listed; a file put there later is read anew.
    pub fn check_open_docs(&mut self, docs: &mut dyn Docs) -> Vec<Effect> {
        let mut fx = vec![];
        let Some(v) = self.dir() else { return fx };
        let under_blind = |blind: &[PathBuf], p: &Path| blind.iter().any(|b| p.starts_with(b));
        let mut open: Vec<PathBuf> = self.known.keys().cloned().collect();
        open.sort();
        for rel in open {
            if v.join(&rel).is_file() {
                self.check_doc(&rel, docs, &mut fx);
            } else if !self.dirty.contains_key(&rel) && !under_blind(&self.blind, &rel) {
                self.forget_under(&rel, docs, &mut fx); // a file put there later is read anew
            }
        }
        fx
    }

    /// The file at `rel` is gone, and nothing of it waits here: no edit of it is pending, and
    /// its folder was listed (what could not be listed may still be there). A folder, a pipe
    /// or a device that took the place of a file is no file to show.
    pub fn lost(&self, rel: &Path) -> bool {
        let Some(v) = self.folder() else { return false };
        let abs = v.join(rel);
        !self.dirty.contains_key(rel)
            && !self.blind.iter().any(|b| rel.starts_with(b))
            && !abs.is_file()
    }

    /// Drop what is held of the open canvases and bases at `rel` or inside it.
    fn forget_under(&mut self, rel: &Path, docs: &mut dyn Docs, fx: &mut Vec<Effect>) {
        docs.forget(rel);
        fx.push(Effect::Gone(rel.to_path_buf()));
        self.held.retain(|k| !k.starts_with(rel));
        self.known.retain(|k, _| !k.starts_with(rel));
        self.written.retain(|k, _| !k.starts_with(rel));
        self.unreadable.retain(|k| !k.starts_with(rel));
    }

    /// Take the new text of a note, `text` as its file holds it (`Note::take_file`: its line
    /// ends say its style from now on), keeping the editor as it is (`Effect::NoteReloaded`).
    pub(super) fn reload_note_into(&mut self, rel: &Path, text: String, fx: &mut Vec<Effect>) {
        fx.push(Effect::NoteReloaded(rel.to_path_buf()));
        if let Some(n) = self.note_mut(rel) {
            n.take_file(text);
            let shape = n.reparse();
            self.reshaped(shape);
        }
        // what we wrote before is no longer on disk: seeing that text again is an outside change
        self.written.remove(rel);
        self.edited(rel);
        self.dirty.remove(rel);
    }

    /// True when `disk`, the text a file holds, is what was last seen of it or what the app
    /// last wrote to it: no other program changed it since. (So it is when nothing was seen
    /// of the file yet: there is nothing to compare.)
    fn is_ours(&self, rel: &Path, disk: &str) -> bool {
        let Some(seen) = self.known.get(rel).or_else(|| self.seen.get(rel)) else {
            return true;
        };
        disk == seen || self.written.get(rel).is_some_and(|(w, _)| w == disk)
    }

    /// The version here and the one on disk differ, and the user has not chosen yet. The one
    /// here counts as unsaved until then: no save writes it, it survives a rescan, and it
    /// becomes a draft when the app is left without an answer.
    pub fn add_conflict(&mut self, rel: &Path) -> Vec<Effect> {
        let mut fx = vec![];
        self.conflict(rel, &mut fx);
        fx
    }

    fn conflict(&mut self, rel: &Path, fx: &mut Vec<Effect>) {
        self.dirty
            .entry(rel.to_path_buf())
            .or_insert_with(Instant::now);
        if !self.conflicts.iter().any(|c| c == rel) {
            self.conflicts.push(rel.to_path_buf());
            fx.push(Effect::Conflict(rel.to_path_buf()));
        }
    }

    /// An open canvas or base (only open ones are held in memory) may have changed on disk:
    /// take the new version, or ask when there are changes here as well.
    fn check_doc(&mut self, rel: &Path, docs: &mut dyn Docs, fx: &mut Vec<Effect>) {
        let Some(v) = self.dir() else { return };
        if !self.known.contains_key(rel) {
            return;
        }
        let Ok(text) = read_text(&v.join(rel)) else {
            self.mark_unreadable(rel); // what is there now was never seen: no edit may replace it
            return;
        };
        if self.unreadable.iter().any(|p| p == rel) {
            // It can be read (again). Whether it can be shown and edited is for the text to
            // say, and that is asked before anything else: also of the very text held from
            // before the file went bad, which ends the lock, and of the text that was bad
            // when the file was opened, which does not.
            if !file_reads(rel, &text) {
                return;
            }
            self.unreadable.retain(|p| p != rel);
        }
        if self.known.get(rel) == Some(&text)
            || self.written.get(rel).is_some_and(|(w, _)| *w == text)
        {
            return; // our own write, or only the metadata changed
        }
        let editing_here = self.dirty.contains_key(rel)
            || docs.unsaved(rel)
            || self
                .written
                .get(rel)
                .is_some_and(|(_, t)| t.elapsed() < JUST_SAVED);
        if editing_here {
            self.conflict(rel, fx);
        } else {
            self.reload_doc(rel, text, docs, fx);
        }
    }

    /// Take the new text of an open canvas or base, keeping its view (pan, zoom, selection).
    /// The changes made here are dropped. Text that is no canvas or base leaves the old one
    /// in memory, marked: it is not shown, and nothing saves it over the new bytes.
    pub fn reload_file(&mut self, rel: &Path, text: String, docs: &mut dyn Docs) -> Vec<Effect> {
        let mut fx = vec![];
        self.reload_doc(rel, text, docs, &mut fx);
        fx
    }

    fn reload_doc(&mut self, rel: &Path, text: String, docs: &mut dyn Docs, fx: &mut Vec<Effect>) {
        // (the view takes the text where it reads: `Effect::DocReloaded`)
        let readable = !docs.open(rel) || file_reads(rel, &text);
        self.unreadable.retain(|p| p != rel);
        if !readable {
            self.unreadable.push(rel.to_path_buf());
        }
        self.written.remove(rel);
        self.dirty.remove(rel);
        docs.reload(rel, &text);
        self.known.insert(rel.to_path_buf(), text);
        fx.push(Effect::DocReloaded(rel.to_path_buf()));
    }

    /// The user's answer for one conflict: take the version on disk (`reload`), or write the
    /// one here over it. The others keep waiting for theirs. (A frontend hands over what its
    /// open document holds before keeping its version: see `Docs`.)
    pub fn answer_conflict(
        &mut self,
        rel: &Path,
        reload: bool,
        docs: &mut dyn Docs,
    ) -> Vec<Effect> {
        let mut fx = vec![];
        self.conflicts.retain(|c| c != rel);
        if reload {
            self.take_disk_into(rel, docs, &mut fx);
        } else {
            self.keep_mine_into(rel, docs, &mut fx);
        }
        fx
    }

    /// Write what is shown here over the version on disk. When that fails the edit stays
    /// pending and is tried again, like any save.
    pub fn keep_mine(&mut self, rel: &Path, docs: &mut dyn Docs) -> Vec<Effect> {
        let mut fx = vec![];
        self.keep_mine_into(rel, docs, &mut fx);
        fx
    }

    fn keep_mine_into(&mut self, rel: &Path, docs: &mut dyn Docs, fx: &mut Vec<Effect>) {
        self.dirty
            .entry(rel.to_path_buf())
            .or_insert_with(Instant::now);
        self.save_into(rel, false, docs, fx);
    }

    /// Take the version on disk, dropping the changes made here.
    pub fn take_disk(&mut self, rel: &Path, docs: &mut dyn Docs) -> Vec<Effect> {
        let mut fx = vec![];
        self.take_disk_into(rel, docs, &mut fx);
        fx
    }

    fn take_disk_into(&mut self, rel: &Path, docs: &mut dyn Docs, fx: &mut Vec<Effect>) {
        let Some(v) = self.dir() else { return };
        match read_text(&v.join(rel)) {
            Ok(text) if self.note(rel).is_some() => {
                self.unreadable.retain(|p| p != rel);
                self.restat(rel); // (its size and times are the file's now: `edited` follows)
                self.reload_note_into(rel, text, fx);
            }
            Ok(text) => {
                self.restat(rel);
                self.file_changed(rel); // (its row in the index of Bases)
                self.reload_doc(rel, text, docs, fx)
            }
            Err(e) => {
                // nothing to take: the version here stays, held back, and the question stays open
                fx.push(failed(
                    "“{}” could not be read, so nothing was changed.",
                    rel,
                    e,
                ));
                self.conflict(rel, fx);
            }
        }
    }
}

/// For tests of a frontend: the state its tests set by hand.
#[cfg(any(test, feature = "test-hooks"))]
#[doc(hidden)]
impl Vault {
    pub fn dirty_mut(&mut self) -> &mut HashMap<PathBuf, Instant> {
        &mut self.dirty
    }
    pub fn conflicts_mut(&mut self) -> &mut Vec<PathBuf> {
        &mut self.conflicts
    }
    /// `None`: the test feeds the changes by hand.
    pub fn watch_mut(&mut self) -> &mut Option<Watch> {
        &mut self.watch
    }
    pub fn watch_error_mut(&mut self) -> &mut Option<String> {
        &mut self.watch_error
    }
    pub fn blind_due_mut(&mut self) -> &mut Instant {
        &mut self.blind_due
    }
    pub fn watch(&self) -> &Option<Watch> {
        &self.watch
    }
    /// The text a note's file held before its pending edit.
    pub fn seen(&self) -> &HashMap<PathBuf, String> {
        &self.seen
    }
    pub fn notes_mut(&mut self) -> &mut Vec<Note> {
        &mut self.notes
    }
    pub fn written_mut(&mut self) -> &mut HashMap<PathBuf, (String, Instant)> {
        &mut self.written
    }
    pub fn spares_mut(&mut self) -> &mut Vec<Spare> {
        &mut self.spares
    }
    pub fn snapped_mut(&mut self) -> &mut HashMap<PathBuf, i64> {
        self.snapped.get_mut()
    }
}

/// "Note (label)" and ".md" for another file of the one at `rel` (`Vault::spare`). A name
/// that is long already is shortened for it, so that the label still fits what a file
/// system takes as a name.
fn spare_name(rel: &Path, label: &str) -> (String, String) {
    let ext = rel
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    let stem = rel.file_stem().unwrap_or_default().to_string_lossy();
    // 255 bytes for a name, with room for the number `unique` may add
    let room = 255usize.saturating_sub(ext.len() + label.len() + " ()".len() + " 9999".len());
    let mut end = stem.len().min(room);
    while !stem.is_char_boundary(end) {
        end -= 1;
    }
    (format!("{} ({label})", &stem[..end]), ext)
}

/// "base.ext", "base 1.ext", "base 2.ext" and so on in `folder` (`Vault::unique`).
pub(super) fn numbered<'a>(
    folder: &'a Path,
    base: &'a str,
    ext: &'a str,
) -> impl Iterator<Item = PathBuf> + 'a {
    (0..).map(move |i| {
        folder.join(if i == 0 {
            format!("{base}{ext}")
        } else {
            format!("{base} {i}{ext}")
        })
    })
}
