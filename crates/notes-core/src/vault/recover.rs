//! What keeps a note from being lost: snapshots of it while it is edited, drafts of edits that
//! cannot be saved, and the merge of one note into another. Opening a vault is here as well:
//! the one that is left is put into drafts first.
use super::files::{failed, links_unread};
use super::*;
use crate::clock::unix_now;
use crate::fs::{read_text, write_new};
use crate::i18n::tr;
use crate::paths::{bytes_path, inside, path_bytes, shown, within};
use crate::snapshots::{SNAP_PATH, Snap, SnapEntry, legacy_name, legacy_unclear, own_dir, read_snap, short_key, snap_holds, snap_key, snap_rel, snap_said, snapshot_meta, snaps_in};
use super::write::{Published, publish};

/// A copy of a pending edit, kept where it outlasts the program (`Vault::copy_pending`).
/// It is never removed by the app: it stays until the user takes it away (a draft is a file
/// of the vault like any other), or with the snapshots of its note for as long as they are kept.
#[derive(Clone, Debug, PartialEq)]
pub struct Spare {
    /// the vault the edit was made in: exactly this folder, not one in it or around it
    pub vault: PathBuf,
    /// the file of that vault the edit is of
    pub rel: PathBuf,
    /// where the copy is
    pub at: PathBuf,
    /// what it was written with: the text that was pending
    pub text: String,
    /// a draft next to the file, in the vault (else a snapshot, outside of it)
    pub draft: bool,
}

impl Spare {
    /// What stands at `at` now is a regular file with the text the copy was written with: it
    /// still keeps that text, whoever wrote the file that is there. A link there is not
    /// followed and nothing that is no file is read (`fs::open_regular`); such a name, one
    /// that is gone and one that cannot be read keep nothing.
    pub fn holds(&self) -> bool {
        use std::io::Read as _;
        let mut bytes = vec![];
        crate::fs::open_regular(&self.at, fs::OpenOptions::new().read(true), false).and_then(|mut f| f.read_to_end(&mut bytes)).is_ok() && bytes == self.text.as_bytes()
    }
}

/// The folder of the snapshots of the vault kept under the path `root`.
fn recovery_of(root: &Path) -> Option<PathBuf> {
    crate::vaults::kept_of(root)
}

/// What came of keeping a snapshot that was asked for (`Vault::keep_snapshot`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keeping {
    /// the file recovery has it
    Kept,
    /// snapshots are switched off: none is wanted
    Off,
    /// one is wanted, and could not be kept
    Failed,
}

impl Vault {
    /// Where the snapshots of this vault are kept, in the app's data folder
    /// (`settings::data_dir`): named after the path the vault is kept under (`root`, the same
    /// for every spelling of its folder: `Core::vault_at`). Every snapshot is written here.
    ///
    /// Where what is kept under that path is another folder's (`foreign`: a link stood here
    /// once, and its history is the history of the folder it led to), this vault keeps its
    /// own under a name of its own, which no path has, and the other one's stays apart.
    pub fn recovery_dir(&self) -> Option<PathBuf> {
        let root = self.root.as_ref()?;
        if self.foreign() { recovery_of(&crate::vaults::own_key(root)) } else { recovery_of(root) }
    }

    /// Where snapshots of this vault are read from: its own folder (`recovery_dir`) first,
    /// then those kept under another path that is, or was, a spelling of the vault's folder
    /// (`set_aliases`). Those are listed and restored from, and stay as they are: nothing is
    /// written into them, moved out of them or removed from them, so two histories of one
    /// vault are both there, side by side, and neither takes the place of the other.
    pub fn recovery_dirs(&self) -> Vec<PathBuf> {
        let mut dirs: Vec<PathBuf> = self.recovery_dir().into_iter().collect();
        for dir in self.aliases.iter().filter_map(|a| recovery_of(a)) {
            if !dirs.contains(&dir) {
                dirs.push(dir);
            }
        }
        dirs
    }

    /// The other paths what is kept of this vault's folder is found under (`Core::aliases_of`:
    /// those written down as this folder's, and those that lead to it and are no other
    /// folder's): what was kept under them is read with its own (`recovery_dirs`). Over when
    /// another vault is opened (`reset`).
    pub fn set_aliases(&mut self, aliases: Vec<PathBuf>) {
        self.aliases = aliases;
        self.snaps_made.set(self.snaps_made.get() + 1); // (what is shown of the snapshots is listed anew)
    }

    /// The paths `set_aliases` was told.
    pub fn aliases(&self) -> &[PathBuf] {
        &self.aliases
    }

    /// The folder of the snapshots of the note at `rel`.
    #[cfg(any(test, feature = "test-hooks"))]
    #[doc(hidden)]
    pub fn snap_dir(&self, rel: &Path) -> Option<PathBuf> {
        Some(self.recovery_dir()?.join(snap_key(rel).0))
    }

    /// Counts the snapshots kept since the vault was made: what is shown of them is listed
    /// anew when it changed.
    pub fn snaps_made(&self) -> u64 {
        self.snaps_made.get()
    }

    /// Keep `text` with the snapshots of the note, under a time of its own: the current
    /// second, or the next one that no snapshot has yet. So no snapshot is ever replaced,
    /// also where several are kept within one second, and each is written whole. Where it
    /// is now; `None` when it could not be kept, or only where the file recovery would not
    /// find it for this note (a folder with a shortened name that says another note, or
    /// nothing: `snap_folder`).
    pub fn snap_new(&self, rel: &Path, text: &[u8]) -> Option<PathBuf> {
        let dir = self.snap_folder(rel)?;
        self.snap_write(&dir, rel, text)
    }

    /// The folder the snapshots of the note at `rel` are written to, made where there is
    /// none: a folder of its own that is this note's. `None` where there can be none.
    fn snap_folder(&self, rel: &Path) -> Option<PathBuf> {
        let (key, shortened) = snap_key(rel);
        let dir = self.recovery_dir()?.join(key);
        fs::create_dir_all(&dir).ok()?;
        if !own_dir(&dir) {
            return None; // a link stands there: no snapshot is written to where it leads
        }
        if shortened {
            // Which note this folder is for stands in it: its name no longer says. Written
            // where the folder says nothing yet, and never over what stands there. Then it
            // is read, as the file recovery reads it (`snap_said`): a folder that says
            // another note (two long paths can have the same name), or nothing that can be
            // read (a cut-off record, a link, a pipe, a folder under that name), is not this
            // note's. A snapshot written there would be found for no file, or for the wrong
            // one: none is written, and what stands there stays as it is.
            let _ = write_new(&dir.join(SNAP_PATH), &path_bytes(rel));
            if !snap_said(&dir).is_some_and(|said| said == path_bytes(rel)) {
                return None;
            }
        }
        Some(dir)
    }

    /// `text` written into the snapshot folder `dir` of the note at `rel` (`snap_folder`),
    /// under a second no snapshot there has yet.
    fn snap_write(&self, dir: &Path, rel: &Path, text: &[u8]) -> Option<PathBuf> {
        self.snaps_made.set(self.snaps_made.get() + 1);
        let mut second = unix_now();
        loop {
            let path = dir.join(format!("{second}.md"));
            match write_new(&path, text) {
                Ok(()) => {
                    self.snapped.borrow_mut().insert(rel.to_path_buf(), second);
                    return Some(path);
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => second += 1,
                Err(_) => return None,
            }
        }
    }

    /// Keep `text` with the snapshots of the note as the only copy there is of it (an edit
    /// that can be saved nowhere else, `copy_pending`): where it is, and only where the file recovery finds exactly that
    /// file for this note and reads `text` from it (`snap_found`). A snapshot can be written
    /// where it is never found again: into a folder that takes files and does not list them,
    /// or under a list of the vault's folders that cannot be read. Such a copy is none: the
    /// next start shows nothing of it, and the caller must go on holding the text.
    ///
    /// Asked before anything is written: where the file recovery does not find the folder
    /// for this note as it stands, or cannot list it, no snapshot is written into it, however
    /// often this is asked (nothing piles up where no one sees it). Where the newest one
    /// listed there holds `text` already, it stands for it and no second one is written.
    pub(crate) fn snap_kept(&self, rel: &Path, text: &[u8]) -> Option<PathBuf> {
        let dir = self.snap_folder(rel)?;
        if !self.snap_folder_found(rel, &dir) {
            return None;
        }
        if let Some(last) = snaps_in(std::slice::from_ref(&dir)).first()
            && snap_holds(&last.path, text)
        {
            return Some(last.path.clone());
        }
        let at = self.snap_write(&dir, rel, text)?;
        self.snap_found(rel, &at, text).then_some(at)
    }

    /// Keep `text` — what the note at `rel` holds now — as a snapshot of it, whenever the
    /// last one was made: before something replaces that text which the user did not type
    /// (the agent settling a merge conflict in it), so that the file recovery has it.
    /// What came of it (`Keeping`): where one is wanted and could not be kept so that the
    /// file recovery finds it again, the caller does not go on to replace the text.
    pub fn keep_snapshot(&self, rel: &Path, text: &str) -> Keeping {
        if !self.config.snapshots {
            return Keeping::Off;
        }
        if self.snap_kept(rel, text.as_bytes()).is_some() { Keeping::Kept } else { Keeping::Failed }
    }

    /// Keep a copy of the note every few minutes while it is edited (`Config::snap_minutes`),
    /// for some days (`Config::snap_days`). Asked after every save of it.
    pub fn snapshot(&self, rel: &Path, text: &str) {
        if !self.config.snapshots {
            return;
        }
        // Asked after every save: when the last snapshot of a note was made is remembered,
        // and its folder is listed only once another one may be due.
        let (now, wait) = (unix_now(), self.config.snap_minutes as i64 * 60);
        if self.snapped.borrow().get(rel).is_some_and(|last| now - last < wait) {
            return;
        }
        let snaps = self.snapshots(rel);
        if let Some(last) = snaps.first() {
            self.snapped.borrow_mut().insert(rel.to_path_buf(), last.ts);
            if now - last.ts < wait || read_snap(&last.path).is_ok_and(|t| t == text) {
                return;
            }
        }
        if self.snap_new(rel, text.as_bytes()).is_none() {
            return; // nothing new was kept: the old ones stay, however old
        }
        // (the old ones of its own folder: what an earlier version kept under another
        // spelling of the vault stays as it is, `recovery_dirs`)
        let own = self.recovery_dir();
        for s in snaps.iter().filter(|s| now - s.ts > self.config.snap_days as i64 * 86400 && own.as_ref().is_some_and(|own| s.path.starts_with(own))) {
            if snapshot_meta(&s.path).is_some() {
                let _ = fs::remove_file(&s.path);
            }
        }
    }

    /// The folders that hold the snapshots of the note at `rel`: its own, and the one an
    /// earlier version kept them in, where that one's name can only mean this note. A folder
    /// with a shortened name is the note's only where it says so (`snap_said`): one that
    /// says another note holds that note's snapshots, which are not listed for this one, not
    /// compared with it and not removed as its old ones.
    fn snap_dirs(&self, rel: &Path) -> Vec<PathBuf> {
        let ((key, shortened), (old, cut)) = (snap_key(rel), short_key(legacy_name(rel)));
        let mut dirs = vec![];
        // (the vault's own folder, then what was kept under other spellings of it: `recovery_dirs`)
        for root in self.recovery_dirs() {
            let own = root.join(&key);
            if !shortened || snap_said(&own).is_some_and(|b| b == path_bytes(rel)) {
                dirs.push(own);
            }
            let old_dir = root.join(&old);
            if old != key && !legacy_unclear(&rel_str(rel)) && (!cut || snap_said(&old_dir).is_some_and(|b| b == path_bytes(rel))) {
                dirs.push(old_dir);
            }
        }
        dirs
    }

    /// The file recovery finds the folder `dir` for the note at `rel`, as the disk is now:
    /// its own list (`snapshot_files`, of this one name) has it for exactly this file, which
    /// takes that the folders of the vault's snapshots can be listed, that the folder is
    /// one of its own among them and that its name, or what it says where the name is a
    /// shortened one, is read back as this note by the one who lists (not by the one who
    /// writes: the two need not agree); and the folder itself can be listed to its end, which
    /// is how its snapshots are found (`snaps_in`). That it can be written to, or what its
    /// metadata says, tells none of this: it is listed.
    fn snap_folder_found(&self, rel: &Path, dir: &Path) -> bool {
        // (among its folders: one kept under another spelling of the vault may be listed with it)
        let found = self.snap_entries(Some(&snap_key(rel).0)).iter().any(|e| !e.legacy && e.dests == [rel] && e.dirs.iter().any(|d| d == dir));
        found && fs::read_dir(dir).is_ok_and(|mut all| all.all(|e| e.is_ok()))
    }

    /// The copy at `at` is a snapshot the file recovery finds for the note at `rel` and
    /// reads `text` from: its folder is found for that note (`snap_folder_found`), the list
    /// of that folder has this very file as a snapshot (`snaps_in`), and the file holds
    /// `text`, opened as a snapshot is (`snap_holds`). Asked of the disk as it is now: the
    /// folder may say another note by now, or be one that cannot be listed any more.
    fn snap_found(&self, rel: &Path, at: &Path, text: &[u8]) -> bool {
        let Some(dir) = self.recovery_dir().map(|d| d.join(snap_key(rel).0)) else { return false };
        at.parent() == Some(&dir) && self.snap_folder_found(rel, &dir) && snaps_in(&[dir]).iter().any(|s| s.path == at) && snap_holds(at, text)
    }

    /// Snapshots of a note, newest first.
    pub fn snapshots(&self, rel: &Path) -> Vec<Snap> {
        snaps_in(&self.snap_dirs(rel))
    }

    /// Put a snapshot back in place of the note. It replaces what is being typed, too, but
    /// only once it is on disk: when the write fails, the unsaved edit stays as it was.
    pub fn restore_snapshot(&mut self, rel: &Path, text: &str, docs: &mut dyn Docs) -> Vec<Effect> {
        let mut fx = vec![];
        if self.root.is_none() {
            return fx;
        }
        self.flush_into(docs, &mut fx);
        // Written like every save: the whole text takes the place of the file, or the file
        // stays as it is. The user chose this version, so it replaces whatever is there,
        // also a version another program wrote, and a file that could not be read.
        // (The snapshot is the user's answer, also to a conflict that was still open.)
        let (restored, written) = self.restore(rel, text, docs);
        fx.extend(written);
        if !restored {
            return fx; // told why; the edit made here, and its conflict, are as they were
        }
        self.refresh_into(docs, &mut fx);
        fx.push(Effect::StopEditing);
        fx
    }

    /// What the snapshot picker lists: the notes that have snapshots, each known by its
    /// very path, which is read back from the folder's name, or from the folder where the
    /// name is a shortened one. A folder of an earlier version, whose name is the name of
    /// more than one path, is a line of its own: nothing is guessed about where its
    /// snapshots belong, the user says so before one is restored. A folder that says nothing
    /// about its note, or leads out of the vault, is left out, and left alone.
    pub fn snapshot_files(&self) -> Vec<SnapEntry> {
        self.snap_entries(None)
    }

    /// What `snapshot_files` lists; with `only`, what it lists of the folder of that name
    /// alone (`snap_folder_found`: the same list, asked about one folder).
    fn snap_entries(&self, only: Option<&str>) -> Vec<SnapEntry> {
        let shortened = |name: &str| name.len() > 200 && name.rsplit_once('~').is_some_and(|(_, n)| n.len() == 16 && n.bytes().all(|b| b.is_ascii_hexdigit()));
        let mut files: Vec<SnapEntry> = vec![];
        for e in self.recovery_dirs().into_iter().filter_map(|d| fs::read_dir(d).ok()).flatten().flatten() {
            if only.is_some_and(|only| e.file_name() != only) { continue; }
            if !e.file_type().is_ok_and(|t| t.is_dir()) { continue; }
            let Ok(name) = e.file_name().into_string() else { continue };
            // a shortened name says nothing: the folder holds the path
            let said = shortened(&name).then(|| snap_said(&e.path()).and_then(|b| bytes_path(&b)));
            let exact = match &said {
                Some(rel) => rel.clone().filter(|rel| snap_key(rel).0 == name),
                None => snap_rel(&name),
            };
            // else an earlier version's folder, if the name is one it made
            let (rel, text) = match (exact, said) {
                (Some(rel), _) => (Some(rel), String::new()),
                (None, Some(Some(rel))) if short_key(legacy_name(&rel)).0 == name => (None, rel_str(&rel)),
                (None, Some(_)) => continue,
                (None, None) => {
                    let text = name.replace("%2F", "/").replace("%25", "%");
                    if legacy_name(Path::new(&text)) != name {
                        continue;
                    }
                    (None, text)
                }
            };
            // that name can still mean one note only
            let rel = rel.or_else(|| (!legacy_unclear(&text)).then(|| PathBuf::from(&text)));
            match rel {
                Some(rel) if !inside(&rel) => {}
                Some(rel) => {
                    let id = snap_key(&rel).0;
                    match files.iter_mut().find(|f| f.id == id) {
                        Some(f) => f.dirs.push(e.path()),
                        None => files.push(SnapEntry { id, label: shown(&rel), dests: vec![rel], legacy: false, dirs: vec![e.path()] }),
                    }
                }
                None => {
                    let dests = self.legacy_readings(&text);
                    // (one line for one name, also where it was kept under two spellings of the vault)
                    if let Some(f) = files.iter_mut().find(|f| f.legacy && f.id == name) {
                        f.dirs.push(e.path());
                    } else if !dests.is_empty() {
                        let label = tr("{} (kept by an earlier version)").replace("{}", &text);
                        files.push(SnapEntry { id: name, label, dests, legacy: true, dirs: vec![e.path()] });
                    }
                }
            }
        }
        files
    }

    /// Every path of this vault that an earlier version wrote as `text` (see `legacy_name`):
    /// the files that are there now, first, then what the text can be read as, each `/` as
    /// the end of a folder's name or as a `\` inside a name.
    // ponytail: beyond four `/` only the reading as folders is offered besides the files that
    // exist; a deleted file with a `\` in a name that deep is restored from the clipboard
    pub fn legacy_readings(&self, text: &str) -> Vec<PathBuf> {
        let mut dests: Vec<PathBuf> = self.notes.iter().map(|n| &n.rel).chain(&self.files).filter(|p| rel_str(p) == text).cloned().collect();
        let parts: Vec<&str> = text.split('/').collect();
        let readings = if cfg!(unix) && parts.len() <= 5 { 1u32 << (parts.len() - 1) } else { 1 };
        for reading in 0..readings {
            let mut path = parts[0].to_string();
            for (i, part) in parts[1..].iter().enumerate() {
                path.push(if readings > 1 && reading >> i & 1 == 1 { '\\' } else { '/' });
                path.push_str(part);
            }
            dests.push(path.into());
        }
        let mut seen = HashSet::new();
        dests.retain(|d| inside(d) && seen.insert(d.clone()));
        dests
    }

    /// The draft at `at` is a file of the open vault that a user who looks for it finds, and
    /// that holds `text`: every folder from the vault down to it lists the next one, and the
    /// last one lists the draft as a file (`note::reached`, which asks as the scan of the
    /// vault does: what it leaves out, the file tree does not show), and the file is read
    /// back as exactly these bytes (`Spare::holds`). A draft can be written where it is never
    /// seen again: into a folder that takes files and does not list them, or below one that
    /// cannot be listed. Such a copy is none.
    fn draft_found(&self, at: &Path, text: &[u8]) -> bool {
        use std::io::Read as _;
        let Some(rel) = self.folder().and_then(|v| at.strip_prefix(v).ok()) else { return false };
        let mut bytes = vec![];
        let v = self.folder().unwrap_or(Path::new(""));
        // (read first: the folders are listed only for a file that holds the text)
        crate::fs::open_regular(at, fs::OpenOptions::new().read(true), false).and_then(|mut f| f.read_to_end(&mut bytes)).is_ok() && bytes == text && crate::note::reached(v, rel) == Some(false)
    }

    /// The file tree shows the folder `folder` of the open vault and what a file written
    /// into it now would be listed in: it is reached from the vault (`note::reached`; the
    /// vault itself is) and can be listed whole. Asked before a draft is written there.
    fn folder_shown(&self, folder: &Path) -> bool {
        let Some(v) = self.folder() else { return false };
        (folder.as_os_str().is_empty() || crate::note::reached(v, folder) == Some(true)) && fs::read_dir(v.join(folder)).is_ok_and(|mut all| all.all(|e| e.is_ok()))
    }

    /// Keep `text` as a draft next to the file at `rel`, under a free name: where it is, and
    /// only where it is found there afterwards (`draft_found`). Asked before anything is
    /// written: into a folder the file tree does not show, or cannot list, no draft is
    /// written, however often this is asked (no copy piles up where no one sees it); the
    /// caller keeps the text elsewhere (`snap_kept`) or goes on holding it. Where a draft of
    /// the file that is found there holds `text` already (one made before, which did not
    /// count while its folder could not be listed), it stands for it and no second one is
    /// written.
    fn draft_kept(&self, rel: &Path, text: &[u8]) -> std::io::Result<PathBuf> {
        let unseen = || std::io::Error::other(tr("a draft next to it would not be shown in the vault"));
        let v = self.dir().ok_or_else(unseen)?;
        let name = self.spare(rel, "unsaved draft");
        if !self.folder_shown(name.parent().unwrap_or(Path::new(""))) {
            return Err(unseen());
        }
        if let Some(there) = self.spares_taken(rel, "unsaved draft").into_iter().map(|taken| v.join(taken)).find(|at| self.draft_found(at, text)) {
            return Ok(there);
        }
        let draft = v.join(name);
        write_new(&draft, text)?;
        if self.draft_found(&draft, text) { Ok(draft) } else { Err(unseen()) }
    }

    /// Last resort for the edits that cannot be saved before their vault is left (the save
    /// fails, or a conflict was left unanswered): each is kept next to its file, else with
    /// the snapshots (`keep_copies`). That goes for notes, canvases and bases alike.
    /// All of them or none: only once every one has its copy are they pending no more. False
    /// when one could be kept nowhere: the user is told, every edit and every conflict is
    /// still here as it was (also those whose copy was written), and the caller must not
    /// drop the notes.
    pub fn stash_draft(&mut self, docs: &mut dyn Docs) -> (bool, Vec<Effect>) {
        let mut fx = vec![];
        let stashed = self.stash_into(docs, &mut fx);
        (stashed, fx)
    }

    fn stash_into(&mut self, docs: &mut dyn Docs, fx: &mut Vec<Effect>) -> bool {
        self.flush_into(docs, fx);
        let (all, told) = self.keep_copies(&*docs);
        fx.extend(told);
        if all {
            self.dirty.clear();
        }
        all
    }

    /// The copies that stand for the pending edits, as `keep_copies` last made or found them.
    pub fn spares(&self) -> &[Spare] {
        &self.spares
    }

    /// A pending edit of the open vault has no copy that outlasts the program: none was made
    /// of the text pending now (`keep_copies`, `spares`). Asked of what is held here only,
    /// the disk is not read (a copy that went from it since counts until the next
    /// `keep_copies`): cheap enough to ask at every frame while a quit is held back.
    pub fn uncopied(&self, docs: &dyn Docs) -> bool {
        self.folder().is_some_and(|v| self.dirty.keys().any(|rel| self.lacks_copy(v, rel, docs)))
    }

    /// The files `uncopied` is about, in the order of their paths: each has a pending edit
    /// that ending the program now would lose. What a frontend names before the user says
    /// to quit all the same, and what that word is held to (`crate::app::Loss`).
    pub fn uncopied_files(&self, docs: &dyn Docs) -> Vec<PathBuf> {
        let Some(v) = self.folder() else { return vec![] };
        let mut rels: Vec<PathBuf> = self.dirty.keys().filter(|rel| self.lacks_copy(v, rel, docs)).cloned().collect();
        rels.sort();
        rels
    }

    /// The edit pending for `rel` in the vault `v` has no copy of its text (`uncopied`).
    fn lacks_copy(&self, v: &Path, rel: &Path, docs: &dyn Docs) -> bool {
        self.pending_text(rel, docs).is_some_and(|text| !self.spares.iter().any(|s| s.vault == v && s.rel == rel && s.text == text))
    }

    /// A copy of every pending edit kept where it outlasts the program (`copy_pending`, with
    /// the copies made before: `spares`), while the edits stay pending and their conflicts
    /// open: for a program that is about to end or to be stopped, and may yet go on (a quit
    /// that is held back, Ctrl-z in the terminal). False, with why, when an edit could be
    /// kept nowhere.
    pub fn keep_copies(&mut self, docs: &dyn Docs) -> (bool, Vec<Effect>) {
        let (all, spares, fx) = self.copy_pending(docs, &self.spares);
        self.spares = spares;
        (all, fx)
    }

    /// A copy of every pending edit kept where it outlasts the program, as `stash_draft`
    /// keeps them (next to the file, else with the snapshots), while the edit itself stays
    /// pending and a conflict about it stays open: for a program that is about to be stopped
    /// and may be continued or never (Ctrl-z in the terminal). Nothing is saved by it: the
    /// caller has flushed, and what is pending still is what a save could not write.
    ///
    /// `have`: the copies made before. One of this vault whose file still holds the text
    /// pending now (`Spare::holds`) stands for it, and no second one is made; where its file
    /// was changed, replaced or removed since, a new copy is written under a free name. So
    /// it is where a copy kept with the snapshots is no longer one the file recovery finds
    /// for this file and can read (`snap_found`: its folder says another note by now, or
    /// nothing, or cannot be listed any more); and where no new one can be kept that is found
    /// for it (`snap_kept`, which writes none where it would not be found), the edit counts
    /// as kept nowhere: it stays pending, as every edit does here.
    /// Nothing is ever removed or written over here. The copies that stand for the pending
    /// edits now, and false (with why, for the user) when an edit could be kept nowhere.
    pub fn copy_pending(&self, docs: &dyn Docs, have: &[Spare]) -> (bool, Vec<Spare>, Vec<Effect>) {
        let (mut all, mut spares, mut fx) = (true, vec![], vec![]);
        let Some(v) = self.dir() else { return (all, spares, fx) };
        let mut rels: Vec<PathBuf> = self.dirty.keys().cloned().collect();
        rels.sort();
        for rel in rels {
            let Some(text) = self.pending_text(&rel, docs) else { continue };
            // (of this very vault: the same path in one inside or around it is another file)
            // (and one kept with the snapshots only while the file recovery still finds it
            // for this file and reads this text from it: `snap_found`)
            // (a draft only while the file tree still shows it and it is read back as this text:
            // `draft_found`)
            let stands = |s: &Spare| if s.draft { self.draft_found(&s.at, text.as_bytes()) } else { self.snap_found(&rel, &s.at, text.as_bytes()) };
            if let Some(s) = have.iter().find(|s| s.vault == v && s.rel == rel && s.text == text && stands(s)) {
                spares.push(s.clone());
                continue;
            }
            let kept = match self.draft_kept(&rel, text.as_bytes()) {
                Ok(draft) => Ok((draft, true)),
                Err(e) => self.snap_kept(&rel, text.as_bytes()).map(|at| (at, false)).ok_or(e),
            };
            match kept {
                Ok((at, draft)) => spares.push(Spare { vault: v.clone(), rel, at, text, draft }),
                Err(e) => {
                    all = false;
                    // (over once the file is written: `Effect::Written`)
                    let why = failed("The changes to “{}” could not be saved anywhere. They are kept here.", &rel, e);
                    fx.push(match why {
                        Effect::Error { msg, .. } => Effect::Error { msg, file: Some(rel) },
                        other => other,
                    });
                }
            }
        }
        (all, spares, fx)
    }

    /// Leave the open vault (its edits saved, else put into drafts: `stash_draft`) for the
    /// folder `dir`, watched from now on (`wake`: see `watch_folder`). An empty folder gets a
    /// note to start with. The note to show first is told (`Effect::Opened`).
    /// False when the open vault still holds changes that could be saved nowhere: it stays
    /// open. Also when `dir` cannot be read (it is gone, or may not be listed): nothing is left
    /// for a vault that cannot be shown.
    ///
    /// The folder `dir` leads to is asked once, here (`vaults::real`): that folder is looked
    /// at, watched, read and written from now on, whatever a link in `dir` leads to later
    /// (`folder`).
    pub fn open_folder(&mut self, dir: PathBuf, wake: impl Fn() + Send + 'static, docs: &mut dyn Docs) -> (bool, Vec<Effect>) {
        let folder = crate::vaults::real(&dir).unwrap_or_else(|| dir.clone());
        self.open_in(dir, folder, wake, docs)
    }

    /// `open_folder`, of the vault kept under the path `root` in the folder `folder`, which
    /// the caller found `root` to lead to (`Core::enter`: what it decided about the vault, it
    /// decided about that folder).
    pub(crate) fn open_in(&mut self, root: PathBuf, folder: PathBuf, wake: impl Fn() + Send + 'static, docs: &mut dyn Docs) -> (bool, Vec<Effect>) {
        let mut fx = vec![];
        if let Err(e) = fs::read_dir(&folder) {
            fx.push(Effect::Error { msg: format!("{} ({e})", tr("“{}” could not be opened as a vault.").replace("{}", &root.display().to_string())), file: None });
            return (false, fx);
        }
        if !self.stash_into(docs, &mut fx) {
            return (false, fx);
        }
        if fs::read_dir(&folder).map(|mut r| r.next().is_none()).unwrap_or(false) {
            // whole, and only while the name is free: a file that got there since the look
            // at the folder stays as it is, and is the note that opens
            let _ = write_new(&folder.join("Welcome.md"), crate::demo::WELCOME.as_bytes());
        }
        self.watch_folder(&folder, wake);
        self.reset_in(root, folder);
        // by relative path: another vault's "List.base" is another file
        docs.clear();
        self.refresh_into(docs, &mut fx);
        let first = self.resolve("Welcome").or_else(|| self.notes.first().map(|n| n.rel.clone()));
        fx.push(Effect::Opened { first });
        (true, fx)
    }

    /// Append the note `cur` to the note `target`, point links at the target and trash `cur`.
    pub fn merge_into(&mut self, cur: &Path, target: &Path, docs: &mut dyn Docs) -> Vec<Effect> {
        let mut fx = vec![];
        let (cur, target) = (cur.to_path_buf(), target.to_path_buf());
        let Some(v) = self.dir() else { return fx };
        if cur == target || self.unreadable.contains(&cur) || self.unreadable.contains(&target) {
            return fx;
        }
        // only notes merge: an attachment has no text to take, and none to be replaced by
        if self.note(&cur).is_none() || self.note(&target).is_none() {
            return fx;
        }
        let fail = |why: &dyn std::fmt::Display| failed("“{}” could not be written, so nothing was changed.", &target, why);
        // Source, target and trash must stand in the vault for the file system as well, not
        // only by their paths: a folder on the way that is a link may lead out of it. A
        // merge writes and moves nothing out there, so it is not begun. The trash folder is made in the vault where there is none yet.
        let bin = Path::new(".trash");
        let trash_within = match fs::symlink_metadata(v.join(bin)) {
            Err(e) => e.kind() == std::io::ErrorKind::NotFound,
            Ok(_) => within(&v, &bin.join("x")),
        };
        if let Some(out) = [(&*cur, within(&v, &cur)), (&*target, within(&v, &target)), (bin, trash_within)].into_iter().find_map(|(rel, ok)| (!ok).then_some(rel)) {
            let why = tr("“{}” leads out of the vault through a link").replace("{}", &rel_str(out));
            fx.push(fail(&why));
            return fx;
        }
        self.flush_into(docs, &mut fx);
        self.reread_unread(docs, &mut fx);
        // an edit of either note that still waits (failed save, open conflict) is not on disk:
        // merging would write around it, or over the version it conflicts with
        if let Some(d) = [&cur, &target].into_iter().find(|r| self.dirty.contains_key(*r)) {
            fx.push(fail(&tr("“{}” has changes that are not saved yet").replace("{}", &rel_str(d))));
            return fx;
        }
        // what another program wrote in the meantime is shown first: nothing is merged into,
        // or out of, a text that was never seen
        if let Some(r) = [&cur, &target].into_iter().find(|r| read_text(&v.join(r)).ok() != self.note(r).map(|n| n.file_text().into_owned())) {
            let why = tr("“{}” was changed by another program").replace("{}", &rel_str(r));
            self.refresh_into(docs, &mut fx);
            fx.push(fail(&why));
            return fx;
        }
        let src = self.note(&cur).map(|n| n.text.clone()).unwrap_or_default();
        let body = &src[crate::props::parse(&src).map_or(0, |(_, s)| src.split('\n').take(s).map(|l| l.len() + 1).sum::<usize>().min(src.len()))..];
        let mut t = self.note(&target).map(|n| n.text.clone()).unwrap_or_default();
        if !t.is_empty() && !t.ends_with('\n') {
            t.push('\n');
        }
        t.push('\n');
        let brought = t.len();
        t.push_str(body.trim_start_matches('\n'));
        // The links that open the source open the target from now on, and only those: also
        // the ones in the merged text itself, in what the target held and in what the source
        // brings.
        let remap = |p: &Path| (p == cur).then(|| target.clone());
        let relink = self.retargeter(&remap);
        // (the Markdown links the source brings are read from its folder, and written from the target's)
        // ponytail: what the source brings is read by itself for that, not as what follows the target's text
        if cur.parent() != target.parent()
            && let Some(from_target) = relink.urls(&cur, &t[brought..]) {
                t.replace_range(brought.., &from_target);
            }
        if let Some(linked) = relink.text(&target, &t) {
            t = linked;
        }
        // what the target's file is to hold: the merged text in the target's style, the
        // source's lines with it
        let t = crate::md::unify(&t, self.note(&target).map(|n| n.eol).unwrap_or_default()).into_owned();
        let unread = self.unread_referrer(Some(&relink), &*docs);
        drop(relink);
        if let Some(unread) = unread {
            fx.push(fail(&links_unread(&unread)));
            return fx;
        }
        // The target is written first, whole and in one step (`publish`), and only over the
        // text that was read: another program may have written it meanwhile, and one that
        // was moved away is not made anew. Only then the source goes to the trash. A merge
        // that is cut short between the two leaves the merged target and the source next to
        // it, which is seen and loses nothing.
        // ponytail: no record of the merge is kept, so one cut short by the end of the
        // program is not finished at the next start (the links may still name the source)
        let at = v.join(&target);
        let old_target = self.note(&target).map(|n| n.file_text().into_owned());
        // A target that is a link is merged into the file the link leads to, which must be
        // in the vault.
        let linked_target = fs::symlink_metadata(&at).is_ok_and(|m| m.is_symlink());
        if linked_target && !fs::canonicalize(&at).is_ok_and(|real| fs::canonicalize(&v).is_ok_and(|root| real.starts_with(root))) {
            fx.push(fail(&tr("it is a link that leads out of the vault")));
            return fx;
        }
        #[cfg(any(test, feature = "test-hooks"))]
        if let Some(sync) = crate::test_hooks::BEFORE_MERGE_REPLACE.take() {
            sync(&at);
        }
        match publish(&at, &t, Some(&|disk: &str| Some(disk) == old_target.as_deref()), true) {
            Published::Done => {}
            Published::Changed => {
                let why = tr("“{}” was changed by another program").replace("{}", &rel_str(&target));
                self.refresh_into(docs, &mut fx);
                fx.push(fail(&why));
                return fx;
            }
            Published::Failed(e) => {
                fx.push(fail(&e));
                return fx;
            }
        }
        self.reload_note_into(&target, t.clone(), &mut fx);
        // The source that cannot go to the trash (the user is told why) stays a note of its
        // own, and the links to it stay its links. The target gets its text back, where it
        // still holds the merged one: a merge asked for again would bring the source twice.
        if self.to_trash_into(&cur, docs, &mut fx).is_none() {
            if let Some(old) = old_target
                && matches!(publish(&at, &old, Some(&|disk: &str| disk == t), true), Published::Done) {
                    self.reload_note_into(&target, old, &mut fx);
                }
            self.refresh_into(docs, &mut fx);
            return fx;
        }
        // the same for the links in the other notes
        // (and in the text cards of the canvases, below: asked now, while the source is still listed)
        let relink = self.retargeter(&remap);
        let edits: Vec<(PathBuf, String)> = self.notes.iter().filter(|n| n.rel != cur).filter_map(|n| Some((n.rel.clone(), relink.text(&n.rel, &n.text)?))).collect();
        // the new links are edits like any other: a note waiting in a conflict is not written
        // over, and a write that fails is kept and tried again (the rescan saves them)
        for (rel, x) in edits {
            self.set_text(&rel, x);
        }
        fx.push(Effect::StopEditing);
        self.refresh_into(docs, &mut fx);
        // the cards of the source in the canvases show the target from now on, as after a rename
        let (_, mut unread) = self.recard(&relink, &Path::to_path_buf, docs);
        drop(relink);
        unread.extend(self.unread_referrer(None, &*docs));
        // (the links and the cards that could not be written yet are edits that wait, as any)
        self.flush_into(docs, &mut fx);
        if let Some(unread) = unread.first() {
            fx.push(Effect::Error { msg: links_unread(unread), file: None });
        }
        fx.push(Effect::Open { rel: target, new_tab: false });
        fx
    }
}
