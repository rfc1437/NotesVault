//! The open vault: its notes, files and folders as last read, what is made from them for
//! every frame (link index, backlinks, search, names, file tree, the index for Bases), and the
//! state its saves and the watcher keep. Reading it is here, writing it in write.rs, the
//! commands on its files in files.rs, snapshots, drafts, merges and recovery in recover.rs;
//! the frontend keeps what it shows beside it (open canvases and bases: see `Docs`) up to date
//! from what that tells (`Effect`).
use crate::index::{NoteIndex, find_note};
use crate::note::{FileFacts, Note, reconcile_saved_notes, scan};
use crate::paths::rel_str;
use crate::watch::Watch;
use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

mod bases;
mod files;
mod read;
mod recover;
mod search;
#[cfg(test)]
mod tests;
mod trash;
mod write;

pub use bases::{IndexJob, IndexTicket};
pub use read::{LinkTo, SearchLines};
pub use recover::{Keeping, Spare};
pub use search::{Found, Needle, SearchJob, Seen, Texts, Update, Wanted, note_lines};
pub use trash::{TRASH, Trashed};
pub use write::{AUTOSAVE, Docs, Effect, JUST_SAVED};

/// For `Vault::made_of`.
pub const ALIASES: usize = 0;
pub const NAMES: usize = 1;
pub const LINKS: usize = 2;
pub const TAGS: usize = 3;

/// What a cache made from the notes and files was made from (see `Vault::made_from`).
pub type Made = (u64, usize, usize);

/// A number for `Vault::data_gen` that no vault had before.
fn next_gen() -> u64 {
    static GEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    GEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

/// How a link is written once files have moved, `None` for one that stays as it is
/// (`Vault::retargeter`).
type Retarget<'a> = Box<dyn Fn(&str) -> Option<String> + 'a>;

/// How the links of the notes are written once files have moved (`Vault::retargeter`): the
/// wiki links, and the Markdown links `[label](path)` that name a file of the vault.
pub(crate) struct Relink<'a> {
    /// how a wiki link is written then
    target: Retarget<'a>,
    /// old path -> new path, of what moves
    remap: &'a dyn Fn(&Path) -> Option<PathBuf>,
    /// what links mean before the move, and after it
    now: Rc<crate::index::LinkIndex>,
    then: Rc<crate::index::LinkIndex>,
}

impl Relink<'_> {
    /// Where the file at `rel` is after the move, `None` for one that stays.
    pub(crate) fn moved(&self, rel: &Path) -> Option<PathBuf> {
        (self.remap)(rel)
    }

    /// The text `text` of the note that is at `rel` before the move, with its links as they
    /// are written after it. `None` where none of them changes.
    pub(crate) fn text(&self, rel: &Path, text: &str) -> Option<String> {
        let wiki = if text.contains("[[") {
            crate::md::retarget(text, &*self.target)
        } else {
            None
        };
        let urls = self.urls(rel, wiki.as_deref().unwrap_or(text));
        urls.or(wiki)
    }

    /// As `text`, the Markdown links alone.
    pub(crate) fn urls(&self, rel: &Path, text: &str) -> Option<String> {
        if !text.contains("](") {
            return None;
        }
        crate::md::retarget_urls(text, &|written| self.url(rel, written))
    }

    /// How the path `written` in a Markdown link of the note at `from` is written after the
    /// move, `None` for one that stays. It is read as Obsidian reads it: from the folder of
    /// the note first (`./` and `../` only so), with a `/` in front from the top of the
    /// vault, else by its name or its path in the vault as a wiki link is. It names the
    /// same file afterwards, from where the note is then, and keeps its kind: a path from
    /// the note's folder stays one, a bare name stays one where it still means the file.
    /// A link to a folder (shown as its `README.md`) names no file and stays as it is.
    fn url(&self, from: &Path, written: &str) -> Option<String> {
        let to = (self.remap)(from).unwrap_or_else(|| from.to_path_buf());
        let top = Path::new("");
        let dir_then = to.parent().unwrap_or(top);
        let root = written.starts_with('/');
        let near = self.now.near(from, written);
        let old = self.now.file_url(from, written)?;
        let new = (self.remap)(&old).unwrap_or_else(|| old.clone());
        if new == old && to == from {
            return None;
        }
        // a note is named with its `.md` where it was
        let ext = written.to_lowercase().ends_with(".md")
            || !old
                .extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("md"));
        let spelled = if ext {
            new.clone()
        } else {
            new.with_extension("")
        };
        let relative = || {
            let r = crate::paths::relative(dir_then, &spelled);
            if written.starts_with("./") && !r.starts_with("../") {
                format!("./{r}")
            } else {
                r
            }
        };
        let s = if root {
            format!("/{}", rel_str(&spelled))
        } else if near.is_some() {
            relative()
        } else {
            let s = (self.target)(written).unwrap_or_else(|| written.to_string());
            // (unless a file next to the note would answer to that first)
            match crate::paths::joined(dir_then, &s).and_then(|p| self.then.at(&p)) {
                Some(p) if p != new => relative(),
                _ => s,
            }
        };
        (s.to_lowercase() != written.to_lowercase()).then_some(s)
    }
}

/// What the file tree was made from (`Vault::tree`).
type TreeMade = (u64, usize, usize, usize);
/// What each folder holds (`Vault::tree_cache`).
type Tree = HashMap<PathBuf, crate::note::Folder>;
/// The notes that link to each file, by where they stand in `notes` (`Vault::back_cache`).
type Backlinks = HashMap<PathBuf, Vec<usize>>;
/// Every tag of the notes (lower case) with how many carry it (`Vault::tags_cache`).
type Tags = std::collections::BTreeMap<String, usize>;
/// The notes a search finds, each with its first matching lines (`Vault::search_cache`).
type Hits = Vec<(usize, Vec<String>)>;

/// A cache of the vault: what it was made from, and what was made.
type Cache<T> = RefCell<Option<T>>;

/// What the settings say of where commands put files and of the snapshots
/// (`crate::settings::Settings`): kept from one vault to the next.
#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    /// the folder of the notes `Vault::insert_template` offers
    pub template_folder: String,
    /// the folder new attachments go to (`Vault::attach_dir`); empty: the vault's own
    pub attach_folder: String,
    /// the folder of the notes `Vault::unique_note` makes
    pub unique_folder: String,
    /// a snapshot of a note is kept at most this often while it is edited
    pub snap_minutes: u32,
    /// and kept this long
    pub snap_days: u32,
    /// no snapshots are kept (a screenshot run)
    pub snapshots: bool,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            template_folder: "Templates".into(),
            attach_folder: String::new(),
            unique_folder: String::new(),
            snap_minutes: 5,
            snap_days: 7,
            snapshots: true,
        }
    }
}

impl Config {
    /// Take what the settings say.
    pub fn take(&mut self, s: &crate::settings::Settings) {
        self.template_folder = s.template_folder.clone();
        self.attach_folder = s.attachment_folder.clone();
        self.unique_folder = s.unique_folder.clone();
        self.snap_minutes = s.snapshot_minutes;
        self.snap_days = s.snapshot_days;
    }

    /// Put it into the settings. The folders are those of the open vault, kept under
    /// `vault` (`Settings::vault_prefs`); with no vault open, those named for every vault.
    pub fn keep(&self, s: &mut crate::settings::Settings, vault: Option<&Path>) {
        use crate::settings::VaultFolder;
        match vault {
            Some(vault) => {
                for (which, folder) in [
                    (VaultFolder::Template, &self.template_folder),
                    (VaultFolder::Attachment, &self.attach_folder),
                    (VaultFolder::Unique, &self.unique_folder),
                ] {
                    s.set_vault_folder(vault, which, folder);
                }
            }
            None => {
                s.template_folder = self.template_folder.clone();
                s.attachment_folder = self.attach_folder.clone();
                s.unique_folder = self.unique_folder.clone();
            }
        }
        s.snapshot_minutes = self.snap_minutes;
        s.snapshot_days = self.snap_days;
    }

    /// Take the folders of the vault kept under `vault`, as the settings have them.
    pub fn take_folders(&mut self, s: &crate::settings::Settings, vault: &Path) {
        use crate::settings::VaultFolder;
        self.template_folder = s.vault_folder(vault, VaultFolder::Template).to_string();
        self.attach_folder = s.vault_folder(vault, VaultFolder::Attachment).to_string();
        self.unique_folder = s.vault_folder(vault, VaultFolder::Unique).to_string();
    }
}

/// One vault, or none (`root` is `None`): what is known of its files, and the caches of what
/// is read from them.
pub struct Vault {
    /// the path the vault is kept under and shown as: the name of its tabs, bookmarks and
    /// recent files in the settings, and of its snapshots (`recovery_dir`). The path the
    /// user chose, which may lead through a link: no file is read or written by it
    /// (`folder`)
    pub root: Option<PathBuf>,
    /// the folder itself, as it was found when the vault was opened (`reset`), and the
    /// `root` it was found for: every file of the vault is read and written there
    /// (`folder`).
    place: Option<(PathBuf, PathBuf)>,
    /// what the settings say for the commands (folders, snapshots)
    pub config: Config,
    notes: Vec<Note>,
    pub files: Vec<PathBuf>,
    /// what is known of each of `files` (`file_facts`): as the scan found it, and since then
    /// as a save here or a report of the watcher found it
    facts: HashMap<PathBuf, FileFacts>,
    /// files that are no notes and that a scan found changed (other size or times than the
    /// scan before; every one after `forget_stamps`): told of by the next `refresh`
    /// (`Effect::FileChanged`), so that what shows them reads them anew
    restated: Vec<PathBuf>,
    /// trust nothing remembered of the files: the next scan finds every one changed
    restate_all: bool,
    pub folders: Vec<PathBuf>,
    /// notes, canvases and bases whose text is not on disk yet, each with the time its save is
    /// due. An entry leaves only when the text is written, put into a draft, or given up by
    /// the user (Reload in a conflict, a restored snapshot).
    dirty: HashMap<PathBuf, Instant>,
    /// system change notifications for the vault folder (see watch.rs)
    watch: Option<Watch>,
    /// why the open vault is not watched, until the user has seen it (`watch_vault`)
    watch_error: Option<String>,
    /// how often something below the vault folder was reported as changed (`stirred`)
    stirred: u64,
    /// the frontend has the folder of its vaults watched by nothing (`Core::watch`): what the
    /// vault writes itself is counted as a report (`wrote`)
    unwatched: bool,
    /// the text last written per file, and when: our own changes are not outside changes
    written: HashMap<PathBuf, (String, Instant)>,
    /// open canvases and bases as last read from or written to disk
    known: HashMap<PathBuf, String>,
    /// notes with a pending edit: the text their file held before it (see `is_ours`)
    seen: HashMap<PathBuf, String>,
    /// notes whose pending edit a command made and no one typed into since: saved only
    /// over their file (`by_command`)
    replacing: HashSet<PathBuf>,
    /// the edits made now are a command's (`by_command`)
    by_command: bool,
    /// notes whose pending edit is only the links a rename or move rewrote in them, which no
    /// one typed into since: written a few per frame after the typed edits (`save_relinks`),
    /// in the order of their paths, and only over their file. A path no longer in `dirty`
    /// counts for nothing.
    relinks: BTreeSet<PathBuf>,
    /// files changed on disk and here at the same time, in the order they were noticed: the
    /// user is asked about one after the other, and none is written before its answer
    conflicts: Vec<PathBuf>,
    /// files that could not be read (not UTF-8, a broken canvas): shown as such and never written
    unreadable: Vec<PathBuf>,
    /// folders that could not be listed when the vault was last read (see `scan`): what was
    /// seen of them before stays, and they are read again at `blind_due`
    blind: Vec<PathBuf>,
    blind_due: Instant,
    /// when the last snapshot of a note was made, as far as that was asked (see `snapshot`)
    snapped: RefCell<HashMap<PathBuf, i64>>,
    /// counts the snapshots kept: what is shown of them is listed anew (`snaps_made`)
    snaps_made: std::cell::Cell<u64>,
    /// canvases held without a tab, for an edit made from outside them (their cards followed
    /// a move): they go again once that edit is on disk
    held: HashSet<PathBuf>,
    /// the copies kept of the edits that were pending when the app was last about to end or
    /// to be stopped (`keep_copies`): each stands for its text the next time too, while its
    /// file holds it (no second one is made of the same text). Each names its vault.
    spares: Vec<Spare>,
    /// bumped whenever note contents or the file list change: to a number no vault had before
    /// (`next_gen`), so what was made from another vault, also of the same folder, is not
    /// taken for this one's
    data_gen: u64,
    /// (kept by what reads it, `base_index`: also one that only draws, and cannot change the vault)
    index_cache: Cache<(Made, std::sync::Arc<crate::bases::expr::Index>)>,
    /// the notes edited and other files changed since `index_cache` was made, or since what
    /// an `index_job` reads was taken, while nothing else changed (`None`: something else
    /// did, and the index is read anew): see `base_index`
    index_touched: RefCell<Option<Vec<PathBuf>>>,
    /// counts the readings of the whole index for Bases begun (`index_job`): only the last
    /// one's index is taken
    index_jobs: std::cell::Cell<u64>,
    /// counts the changes of the notes' aliases, of their headings or aliases, of their
    /// links or aliases, and of their tags (see `reshaped`)
    shape_gen: [u64; 4],
    /// counts the scans of the vault: what is made from the lists of files alone depends on it
    lists_gen: u64,
    /// what each folder holds, as the file tree shows it
    tree_cache: Cache<(TreeMade, Rc<Tree>)>,
    /// the names `[[` completes to
    names_cache: Cache<(Made, Rc<Vec<String>>)>,
    link_cache: Cache<(Made, Rc<crate::index::LinkIndex>)>,
    back_cache: Cache<(Made, Rc<Backlinks>)>,
    /// the tags of the notes with their counts, and as they complete (`tags`, `tag_names`)
    tags_cache: Cache<(Made, Rc<Tags>, Rc<Vec<String>>)>,
    /// the lines of each note that link to the notes last shown with their backlinks
    /// (`link_lines`)
    lines_kept: RefCell<read::Kept>,
    /// the notes that name the given note without linking to it (`unlinked_mentions`)
    mention_cache: Cache<read::Mentions>,
    /// the notes a search finds, each with its first matching lines
    search_cache: Cache<(Made, String, Rc<Hits>)>,
    /// the same, each matching line with its number (`search_lines`)
    lines_cache: Cache<(Made, String, Rc<SearchLines>)>,
    /// where each note stands in `notes`, and how long that list was when this was read
    /// (`usize::MAX`: to be read again; see `note_at`)
    note_ix: NoteIndex,
}

impl Default for Vault {
    fn default() -> Self {
        Vault {
            root: None,
            place: None,
            config: Config::default(),
            notes: vec![],
            files: vec![],
            facts: HashMap::new(),
            restated: vec![],
            restate_all: false,
            folders: vec![],
            dirty: HashMap::new(),
            watch: None,
            watch_error: None,
            stirred: 0,
            unwatched: false,
            written: HashMap::new(),
            known: HashMap::new(),
            seen: HashMap::new(),
            replacing: HashSet::new(),
            by_command: false,
            relinks: BTreeSet::new(),
            conflicts: vec![],
            unreadable: vec![],
            blind: vec![],
            blind_due: Instant::now(),
            snapped: Default::default(),
            snaps_made: Default::default(),
            held: HashSet::new(),
            spares: vec![],
            data_gen: next_gen(),
            index_cache: Default::default(),
            index_touched: Default::default(),
            index_jobs: Default::default(),
            shape_gen: [0; 4],
            lists_gen: 0,
            tree_cache: Default::default(),
            names_cache: Default::default(),
            link_cache: Default::default(),
            back_cache: Default::default(),
            tags_cache: Default::default(),
            lines_kept: Default::default(),
            mention_cache: Default::default(),
            search_cache: Default::default(),
            lines_cache: Default::default(),
            note_ix: RefCell::new((usize::MAX, HashMap::new())),
        }
    }
}

impl Vault {
    /// The vault at `root`, read (not watched).
    pub fn open(root: PathBuf) -> Self {
        let mut v = Vault::default();
        v.reset(root);
        v.rescan();
        v
    }

    /// Leave the vault that is open for the one at `root`, not read yet: nothing of the old
    /// one stays, a relative path means another file here. The pending edits are not dropped
    /// (the caller saved them or put them into drafts), nor is the watcher.
    ///
    /// The folder `root` leads to is asked now, once (`vaults::real`), and is the vault's
    /// from here on (`folder`).
    pub fn reset(&mut self, root: PathBuf) {
        let folder = crate::vaults::real(&root).unwrap_or_else(|| root.clone());
        self.reset_in(root, folder);
    }

    /// `reset`, for the vault kept under `root` in the folder `folder`, which the caller
    /// found `root` to lead to.
    pub(crate) fn reset_in(&mut self, root: PathBuf, folder: PathBuf) {
        self.written.clear();
        self.known.clear();
        self.held.clear();
        self.conflicts.clear();
        self.place = Some((root.clone(), folder));
        self.root = Some(root);
        self.snaps_made.set(self.snaps_made.get() + 1); // (another vault's snapshots: listed anew)
        self.snapped.borrow_mut().clear();
        self.notes.clear(); // another vault's notes: none of them is this vault's, whatever its path
        self.unreadable.clear();
        self.blind.clear();
        self.files.clear(); // (a folder of this vault that cannot be listed keeps nothing of the last one)
        self.facts.clear();
        self.restated.clear();
        self.folders.clear();
        // (nothing made from the vault before is this one's, also where the lists are the same)
        self.lists_gen += 1;
        self.changed_all();
    }

    /// The path the open vault is kept under, or an empty path: what its bookmarks, its
    /// saved tabs and its recent files are kept under.
    pub fn key(&self) -> PathBuf {
        self.root.clone().unwrap_or_default()
    }

    /// The folder of the open vault: where its files are read and written. The folder
    /// `root` led to when the vault was opened, with every link on the way followed, and
    /// that one for as long as the vault is open: a link in `root` that is pointed at
    /// another folder meanwhile changes nothing here, no edit made in this vault is ever
    /// written into that one, and nothing of that one is read as this vault's. (`root`
    /// itself where it was set without being opened.)
    pub fn folder(&self) -> Option<&Path> {
        let root = self.root.as_deref()?;
        Some(match &self.place {
            Some((of, folder)) if of == root => folder,
            _ => root,
        })
    }

    /// Another number whenever something below the vault folder was reported as changed by
    /// the system (taken in once a frame, `take_changes`): a file of the vault, a hidden one,
    /// or what is below `.git`. For what follows the folder as a whole and not its single
    /// files (`crate::git::Host`): it reads again when this is another number than before.
    ///
    /// Where the frontend has nothing watch the folder (`Core::watch`), no report comes: the
    /// number is another one after each file the vault itself wrote, moved or made (`wrote`).
    pub fn stirred(&self) -> u64 {
        self.stirred
    }

    /// The vault changed something below its folder itself (a save, a new file, a move, a
    /// file put into the trash). Where the system reports that, the report tells it
    /// (`take_changes`); where nothing is to watch the folder, this does.
    pub(super) fn wrote(&mut self) {
        self.stirred += u64::from(self.unwatched);
    }

    /// As if the system had reported a change below the vault folder (`stirred`).
    #[cfg(any(test, feature = "test-hooks"))]
    #[doc(hidden)]
    pub fn stir(&mut self) {
        self.stirred += 1;
    }

    /// `folder`, to keep.
    fn dir(&self) -> Option<PathBuf> {
        self.folder().map(Path::to_path_buf)
    }

    /// Read the lists of notes, files and folders again. A note whose file has the time and
    /// length it had is not read again. An edit that is not on disk yet (`dirty`) survives,
    /// also when its file is gone. A folder that cannot be listed keeps what was last seen of
    /// it and is read again at `blind_due`: the first such folder that was readable before
    /// is returned, for the user to be told.
    ///
    /// What is made from the notes and files is made anew as far as they changed: all of it
    /// where a list is another one (`lists`), else for each note or file found changed, and
    /// none where nothing is (PERFPLAN R2).
    pub fn rescan(&mut self) -> Option<PathBuf> {
        let v = self.dir()?;
        let lists = self.lists();
        let keep: Vec<(PathBuf, String, crate::md::Eol, Option<String>)> = self
            .dirty
            .keys()
            .filter_map(|d| self.note(d))
            .map(|n| (n.rel.clone(), n.text.clone(), n.eol, n.raw.clone()))
            .collect();
        let mut had: HashMap<PathBuf, Note> = std::mem::take(&mut self.notes)
            .into_iter()
            .map(|n| (n.rel.clone(), n))
            .collect();
        let (old_files, old_folders) = (
            std::mem::take(&mut self.files),
            std::mem::take(&mut self.folders),
        );
        let (old_unread, other): (Vec<PathBuf>, Vec<PathBuf>) =
            std::mem::take(&mut self.unreadable)
                .into_iter()
                .partition(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("md")));
        self.unreadable = other;
        let mut found = crate::note::Found::default();
        scan(
            &v,
            &v,
            &mut vec![fs::canonicalize(&v).unwrap_or_else(|_| v.clone())],
            &mut found,
            &mut had,
        );
        let blind = found.blind;
        let old_facts = std::mem::replace(&mut self.facts, found.facts);
        // what changed of the files that are no notes (a pull, a sync, a reload): what shows
        // them reads them anew; an unchanged one is kept as read (R2)
        let all = std::mem::take(&mut self.restate_all);
        self.restated.extend(
            found
                .files
                .iter()
                .filter(|f| match (old_facts.get(*f), self.facts.get(*f)) {
                    (Some(old), Some(new)) => all || old != new,
                    (_, new) => all && new.is_some(),
                })
                .cloned(),
        );
        // (their rows in Bases: those whose size or times are other ones)
        let refacted: Vec<PathBuf> = found
            .files
            .iter()
            .filter(|f| old_facts.get(*f) != self.facts.get(*f))
            .cloned()
            .collect();
        let (edited, reshaped) = (found.edited, found.reshaped);
        (self.notes, self.files, self.folders) = (found.notes, found.files, found.folders);
        self.unreadable.extend(found.unreadable);
        // What could not be listed this time stays as it was last seen: its notes with their
        // text, its files and folders, and so their tabs and what is held of them.
        // The user is told once, and the folder is read again shortly (`retry_blind`).
        let mut new_blind = None;
        if !blind.is_empty() {
            let under = |p: &Path| blind.iter().any(|b| p.starts_with(b));
            self.notes
                .extend(had.drain().map(|(_, n)| n).filter(|n| under(&n.rel)));
            self.files
                .extend(old_files.into_iter().filter(|f| under(f)));
            self.facts
                .extend(old_facts.into_iter().filter(|(f, _)| under(f)));
            self.folders.extend(
                old_folders
                    .into_iter()
                    .filter(|f| under(f) && !blind.contains(f)),
            );
            self.unreadable
                .extend(old_unread.into_iter().filter(|p| under(p)));
            new_blind = blind.iter().find(|b| !self.blind.contains(b)).cloned();
            self.blind_due = Instant::now() + Duration::from_secs(5);
        }
        self.blind = blind;
        drop(had); // the notes whose files are gone
        self.notes
            .sort_by_cached_key(|n| rel_str(&n.rel).to_lowercase());
        self.note_ix.get_mut().0 = usize::MAX; // other notes now, whatever their number
        reconcile_saved_notes(&mut self.written, self.notes.iter());
        let mut added = false;
        for (rel, text, eol, raw) in keep {
            match self.note_mut(&rel) {
                // (the edit is written in the form it waited in, whatever the file has now:
                // also where the file holds the same text in another style, `Note::keep_pending`;
                // read through again only where the text is another one than the file's)
                Some(n) => {
                    if n.keep_pending(text, eol, raw) {
                        let shape = n.reparse();
                        self.reshaped(shape);
                        self.edited(&rel);
                    }
                }
                // the file is gone (its folder was removed, say) and the edit could not be
                // written: the note stays, with its text, until that is saved or put into a draft
                None => {
                    self.edited(&rel); // (Bases know no file of it now)
                    let mut n = Note::new(rel, text);
                    (n.eol, n.raw) = (eol, raw);
                    self.notes.push(n);
                    added = true;
                }
            }
        }
        if added {
            self.notes
                .sort_by_cached_key(|n| rel_str(&n.rel).to_lowercase());
        }
        self.files.sort();
        self.folders.sort();
        if self.lists() == lists {
            edited.iter().for_each(|rel| self.edited(rel));
            refacted.iter().for_each(|rel| self.file_changed(rel));
            self.reshaped(reshaped);
        } else {
            self.lists_gen += 1;
            self.changed_all();
        }
        new_blind
    }

    /// The lists a scan reads: the notes, the other files, the folders, the files that cannot
    /// be read, the folders that cannot be listed (`rescan`).
    fn lists(&self) -> [Vec<PathBuf>; 5] {
        let sorted = |mut l: Vec<PathBuf>| {
            l.sort();
            l
        };
        [
            self.notes.iter().map(|n| n.rel.clone()).collect(),
            self.files.clone(),
            self.folders.clone(),
            sorted(self.unreadable.clone()),
            sorted(self.blind.clone()),
        ]
    }

    /// The notes, sorted by their paths (lower case).
    pub fn notes(&self) -> &[Note] {
        &self.notes
    }

    /// What is known of the file at `rel` (a note or another file) without asking the disk:
    /// its size and times as last looked at (`FileFacts`). None: no such file is listed, or
    /// nothing could be learnt of it.
    pub fn file_facts(&self, rel: &Path) -> Option<FileFacts> {
        match self.note(rel) {
            Some(n) => n.facts,
            None => self.facts.get(rel).copied(),
        }
    }

    /// Look at the file at `rel` again (it was written here, or reported as changed): what
    /// is known of it (`file_facts`) is what it is now. One look at the disk, in the call
    /// that wrote or took in the change, never in drawing.
    pub(super) fn restat(&mut self, rel: &Path) {
        let Some(v) = self.dir() else { return };
        let facts = FileFacts::read(&v.join(rel));
        self.set_facts(rel, facts);
    }

    /// What is known of the file at `rel` is `facts` now.
    fn set_facts(&mut self, rel: &Path, facts: Option<FileFacts>) {
        if let Some(n) = self.note_mut(rel) {
            n.facts = facts;
        } else if let Some(f) = facts {
            self.facts.insert(rel.to_path_buf(), f);
        } else {
            self.facts.remove(rel);
        }
    }

    /// The files that are no notes found changed since they were last told of
    /// (`Effect::FileChanged`, by `refresh`).
    pub(super) fn take_restated(&mut self) -> Vec<PathBuf> {
        let mut changed = std::mem::take(&mut self.restated);
        changed.sort();
        changed.dedup();
        changed
    }

    /// The open canvases and bases as last read from or written to disk.
    pub fn known(&self) -> &HashMap<PathBuf, String> {
        &self.known
    }

    /// The text last written per file, and when.
    pub fn written(&self) -> &HashMap<PathBuf, (String, Instant)> {
        &self.written
    }

    /// The files that could not be read: shown as such and never written.
    pub fn unreadable(&self) -> &[PathBuf] {
        &self.unreadable
    }

    /// Where the note at `rel` stands in `notes`.
    pub fn note_at(&self, rel: &Path) -> Option<usize> {
        find_note(&self.notes, &self.note_ix, rel)
    }
    pub fn note(&self, rel: &Path) -> Option<&Note> {
        self.note_at(rel).map(|i| &self.notes[i])
    }
    /// Whether there is a note or another file at `rel` (not a folder).
    pub fn holds(&self, rel: &Path) -> bool {
        self.note(rel).is_some()
            || self
                .files
                .binary_search_by(|file| file.as_path().cmp(rel))
                .is_ok()
    }
    fn note_mut(&mut self, rel: &Path) -> Option<&mut Note> {
        self.note_at(rel).map(|i| &mut self.notes[i])
    }

    /// Everything may be another thing now (the vault was read again): all that is made from
    /// the notes and files is made anew.
    fn changed_all(&mut self) {
        self.data_gen = next_gen();
        self.shape_gen.iter_mut().for_each(|g| *g += 1);
        *self.index_touched.get_mut() = None;
    }

    /// An edit changed the aliases, headings, links or tags of a note (see `Note::reparse`):
    /// what is made from those is made anew. An edit that changed none of them, as most do,
    /// leaves the link index, the names for completion, the backlinks and the tags as they are.
    fn reshaped(&mut self, [aliases, headings, links, tags]: [bool; 4]) {
        // (the index for Bases has the Markdown links of every note as the files they mean,
        // which an alias can name: it is read anew)
        if aliases {
            *self.index_touched.get_mut() = None;
        }
        for (g, changed) in
            self.shape_gen
                .iter_mut()
                .zip([aliases, aliases || headings, aliases || links, tags])
        {
            *g += changed as u64;
        }
    }

    /// The text of this one note changed, and nothing else: what is made from the notes is
    /// made anew, and the index for Bases only as far as this note goes.
    fn edited(&mut self, rel: &Path) {
        self.data_gen = next_gen();
        // (once for a run of edits of the same note, as typing is)
        if let Some(touched) = self.index_touched.get_mut()
            && touched.last().is_none_or(|last| last.as_path() != rel)
        {
            touched.push(rel.to_path_buf());
        }
    }

    /// The file at `rel`, which is no note, changed on disk: Bases list it with its size and
    /// times, which are other ones now (only its row is read anew).
    fn file_changed(&mut self, rel: &Path) {
        self.data_gen = next_gen();
        if let Some(touched) = self.index_touched.get_mut() {
            touched.push(rel.to_path_buf());
        }
    }

    /// What the caches made from the notes and files depend on: any edit, and the lists. No
    /// other vault ever has the same.
    pub fn made_from(&self) -> Made {
        (self.data_gen, self.notes.len(), self.files.len())
    }

    /// What a cache was made from that reads only the aliases (`ALIASES`), also the headings
    /// (`NAMES`), the links (`LINKS`), or the tags (`TAGS`) of the notes.
    pub fn made_of(&self, what: usize) -> Made {
        (self.shape_gen[what], self.notes.len(), self.files.len())
    }
}
