//! Notes as the app holds them, and the scan that reads a vault folder into them.
use crate::fs::read_text;
use crate::md::{Eol, line_ending, unify};
use crate::{md, props};
use std::borrow::Cow;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

/// A note of the vault, with what is read from its text.
#[derive(Clone)]
pub struct Note {
    /// its path in the vault
    pub rel: PathBuf,
    /// its file name without `.md`
    pub name: String,
    /// the whole text, front matter included, its lines ending in `\n` alone whatever its
    /// file has (`take_file`): what every frontend, search and parse sees
    pub text: String,
    /// how the lines of its file end, and so how it is written (`file_text`): the style most
    /// of them had when it was read (`md::line_ending`), kept through every edit
    pub eol: Eol,
    /// what its file holds where that is not `text` written in `eol` (its line endings were
    /// mixed): the file as it is, until the note is edited. A note that is not edited is
    /// never written in another form.
    pub raw: Option<String>,
    /// the targets of its wiki links
    pub links: Vec<String>,
    /// the paths its Markdown links `[label](path)` name in the vault, as they are written
    /// (`md::url_paths`): read from the folder of the note (`LinkIndex::resolve_url`)
    pub urls: Vec<String>,
    /// its tags as "#tag": from the properties, then from the body
    pub tags: Vec<String>,
    /// (level, text, line)
    pub headings: Vec<(usize, String, usize)>,
    /// the `aliases` of its properties
    pub aliases: Vec<String>,
    /// When its file was last changed and how long it was, when the note was read from it:
    /// a scan that finds both unchanged keeps the note as it is (see `scan`). `None` for
    /// what must be read again in any case.
    pub stamp: Option<(SystemTime, u64)>,
    /// Which text it holds: another number with every text it takes (`take_file`,
    /// `take_edit`, `keep_pending`), and none is given twice while the program runs. What is
    /// made of the text of this one note (the buffer of an editor) asks this, and is made
    /// anew or compared only when it is another one: the state of the vault (`Vault::made_from`)
    /// is another one with every edit of any note.
    pub rev: u64,
}

/// The next `Note::rev`.
fn next_rev() -> u64 {
    static REV: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    REV.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

impl Note {
    /// A note of the file text `file` at `rel` (`take_file`), read through (`reparse`).
    pub fn new(rel: PathBuf, file: String) -> Self {
        Self::with_eol(rel, file, Eol::Lf)
    }
    /// As `new`, the style `eol` where `file` has no line break (it was the note's before).
    pub fn with_eol(rel: PathBuf, file: String, eol: Eol) -> Self {
        let name = rel.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let mut n = Note { rel, name, text: String::new(), eol, raw: None, links: vec![], urls: vec![], tags: vec![], headings: vec![], aliases: vec![], stamp: None, rev: 0 };
        n.take_file(file);
        n.reparse();
        n
    }
    /// Take `file`, what the note's file holds now: its style is the one most of its lines
    /// have (one without a line break keeps the style the note had), and the text is held
    /// with `\n` alone. (`reparse` is the caller's.)
    pub fn take_file(&mut self, file: String) {
        self.rev = next_rev();
        self.eol = line_ending(&file).unwrap_or(self.eol);
        // (a file without `\r\n` is the same text in its style: `\n`, or no line break at all)
        (self.text, self.raw) = match unify(&file, Eol::Lf) {
            Cow::Borrowed(_) => (file, None),
            Cow::Owned(text) => {
                let raw = (*unify(&text, self.eol) != *file).then_some(file);
                (text, raw)
            }
        };
    }
    /// The note holds `text` now, an edit: with `\n` alone, as every text it holds, and
    /// written in its style from now on. (`reparse` is the caller's.)
    pub fn take_edit(&mut self, text: String) {
        self.rev = next_rev();
        self.raw = None;
        self.text = match unify(&text, Eol::Lf) {
            Cow::Borrowed(_) => text,
            Cow::Owned(t) => t,
        };
    }
    /// The note was read from its file again while an edit of it waited (`Vault::rescan`),
    /// and holds that edit again as it waited: its `text`, and the form it is written in,
    /// its style `eol` and its `raw` (of a note that waits without having been edited: its
    /// file as it was, mixed line ends and all). Also where the file holds the same text by
    /// now, in another style or with mixed line ends: what is written over it, once the
    /// user says so, is the version here, not the file's own bytes in the edit's name.
    /// True where the text is another one than the file's (`reparse` is the caller's then;
    /// the same text reads the same). What is remembered of the file (`stamp`) goes where
    /// the note is not what the file holds: it is read again by the next scan.
    pub fn keep_pending(&mut self, text: String, eol: Eol, raw: Option<String>) -> bool {
        let retext = self.text != text;
        if retext || self.eol != eol || self.raw != raw {
            self.stamp = None;
            (self.eol, self.raw) = (eol, raw);
        }
        if retext {
            self.rev = next_rev();
            self.text = text;
        }
        retext
    }
    /// The text its file holds while the note is as it was read, and the text it is written
    /// as: `text` with its lines ending in its style (`eol`).
    pub fn file_text(&self) -> Cow<'_, str> {
        match &self.raw {
            Some(raw) => Cow::Borrowed(raw),
            None => unify(&self.text, self.eol),
        }
    }
    /// Read links, tags, headings and aliases from the text. What of them is another one
    /// now: the aliases, the headings (their texts), the links. Most edits change none.
    pub fn reparse(&mut self) -> [bool; 3] {
        let was = (std::mem::take(&mut self.aliases), std::mem::take(&mut self.headings), std::mem::take(&mut self.links), std::mem::take(&mut self.urls));
        self.read();
        let titles = |h: &[(usize, String, usize)]| h.iter().map(|(_, t, _)| t.clone()).collect::<Vec<_>>();
        [was.0 != self.aliases, titles(&was.1) != titles(&self.headings), was.2 != self.links || was.3 != self.urls]
    }
    fn read(&mut self) {
        self.links = md::wikilinks(&self.text).into_iter().map(|(t, _)| t).collect();
        self.urls = if self.text.contains("](") { md::url_paths(&self.text) } else { vec![] };
        self.headings.clear();
        // the properties are read once: the tags, the aliases and where the body starts are of that one reading
        let (properties, body_start) = props::parse(&self.text).unwrap_or_default();
        // tags from the properties first, then #tags in the body
        self.tags = props::tags_of(&properties);
        self.aliases = properties.iter().filter(|p| matches!(p.key.to_lowercase().as_str(), "aliases" | "alias")).flat_map(|p| props::items(&p.val)).filter(|a| !a.is_empty()).collect();
        let mut fence = md::Fence::default();
        for (ln, line) in self.text.split('\n').enumerate().skip(body_start) {
            if fence.take(line) {
                continue;
            }
            // a heading is a heading and has its tags: "# Plan #work" is tagged as a line of text is
            let heading = md::heading(line);
            if let Some((lvl, h)) = heading {
                self.headings.push((lvl, h.to_string(), ln));
            }
            for t in md::tags_in(heading.map_or(line, |(_, h)| h)) {
                if !self.tags.contains(&t) {
                    self.tags.push(t);
                }
            }
        }
    }
}

/// Read the folder `dir` of the vault at `root` into the lists. `had` holds the notes as they
/// were read before: one whose file has the same time and length as then is taken from
/// there, not read and worked through again. That is most of a large vault on most scans.
///
/// `above` holds where `dir` and the folders above it really are, the vault first: a linked
/// folder that leads back to one of them is left out, or the scan would never end. Only a
/// link is asked where it leads; an ordinary folder is its parent's place and its name.
///
/// A folder that cannot be listed whole at this moment (no permission, a disk that does not
/// answer) is not an empty one: it is put into `blind`, and nothing of it into the lists. One
/// that is gone is gone.
#[allow(clippy::too_many_arguments)]
pub fn scan(root: &Path, dir: &Path, above: &mut Vec<PathBuf>, notes: &mut Vec<Note>, files: &mut Vec<PathBuf>, folders: &mut Vec<PathBuf>, unreadable: &mut Vec<PathBuf>, stages: &mut Vec<PathBuf>, blind: &mut Vec<PathBuf>, had: &mut HashMap<PathBuf, Note>) {
    let entries: Vec<fs::DirEntry> = match fs::read_dir(dir).and_then(|rd| rd.collect()) {
        Ok(entries) => entries,
        Err(e) => {
            if dir == root || e.kind() != std::io::ErrorKind::NotFound {
                blind.push(dir.strip_prefix(root).unwrap().to_path_buf());
            }
            return;
        }
    };
    for e in entries {
        let p = e.path();
        let name = e.file_name();
        let name = name.to_string_lossy();
        // what kind of entry it is comes with the listing; only a link must be followed, and
        // where it leads is asked without opening anything
        let linked = e.file_type().is_ok_and(|t| t.is_symlink());
        let kind = if linked { fs::metadata(&p).map(|m| m.file_type()) } else { e.file_type() };
        let is_dir = kind.as_ref().is_ok_and(|t| t.is_dir());
        if name.starts_with('.') {
            // .trash, .git, app settings; and what a save left behind that was cut short
            if is_dir && crate::fs::stage_number(&name).is_some() {
                stages.push(p);
            }
            continue;
        }
        let rel = p.strip_prefix(root).unwrap().to_path_buf();
        if is_dir {
            let real = if linked { fs::canonicalize(&p).ok() } else { above.last().map(|a| a.join(e.file_name())) };
            // ponytail: a folder linked into a loop is not shown at all; list it empty if it should be seen
            let Some(real) = real.filter(|r| !above.contains(r)) else { continue };
            folders.push(rel);
            above.push(real);
            scan(root, &p, above, notes, files, folders, unreadable, stages, blind, had);
            above.pop();
        } else if kind.is_ok_and(|t| !t.is_file()) {
            // A named pipe, a socket, a device, also at the end of a link: no note and no
            // attachment, whatever its name. Reading one waits for another program, for
            // ever if none comes. (A link that leads nowhere, or an entry that does not say
            // what it is, is listed as before: a note of that name is one that cannot be read.)
        } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("md")) {
            let stamp = if linked { fs::metadata(&p) } else { e.metadata() }.ok().and_then(|m| Some((m.modified().ok()?, m.len())));
            match had.remove(&rel) {
                Some(n) if n.stamp.is_some() && n.stamp == stamp => notes.push(n),
                before => {
                    // a note that cannot be read (not UTF-8, no permission) is listed, but never written
                    let text = read_text(&p);
                    let readable = text.is_ok();
                    if !readable {
                        unreadable.push(rel.clone());
                    }
                    let mut n = Note::with_eol(rel, text.unwrap_or_default(), before.map_or(Eol::Lf, |b| b.eol));
                    // Remembered only for a file that had been at rest for a while: one
                    // written this very moment can be written again without its time
                    // changing, where the file system keeps time in whole seconds.
                    n.stamp = stamp.filter(|(at, _)| readable && at.elapsed().is_ok_and(|age| age > Duration::from_secs(2)));
                    notes.push(n);
                }
            }
        } else {
            files.push(rel);
        }
    }
}

/// What `scan` comes by at `rel` in the vault at `root`, as the disk is now: `Some(true)` for a
/// folder it lists, `Some(false)` for a file it lists, `None` where it lists neither. Asked as
/// the scan asks, folder by folder from the vault down: each one on the way must be listed
/// whole (one that cannot be listed shows nothing of what it holds, whatever can be opened
/// in it by name), must have the next name in its list, and that name must be one the scan
/// does not leave out (`.…`, a linked folder that leads back to one above it). A name the
/// file system lists in another spelling than it was written with is found by the file it
/// is (`same_file`). What is found here is what the file tree shows a user who looks for it.
pub fn reached(root: &Path, rel: &Path) -> Option<bool> {
    let mut above = vec![fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf())];
    let mut dir = root.to_path_buf();
    let mut parts = rel.components().peekable();
    parts.peek()?;
    while let Some(part) = parts.next() {
        let std::path::Component::Normal(name) = part else { return None };
        let entries: Vec<fs::DirEntry> = fs::read_dir(&dir).and_then(|rd| rd.collect()).ok()?;
        let at = dir.join(name);
        let e = entries.iter().find(|e| e.file_name() == name).or_else(|| entries.iter().find(|e| crate::fs::same_file(&e.path(), &at)))?;
        if e.file_name().to_string_lossy().starts_with('.') {
            return None;
        }
        let p = e.path();
        let linked = e.file_type().is_ok_and(|t| t.is_symlink());
        let kind = if linked { fs::metadata(&p).map(|m| m.file_type()) } else { e.file_type() }.ok()?;
        if kind.is_dir() {
            let real = if linked { fs::canonicalize(&p).ok() } else { above.last().map(|a| a.join(e.file_name())) };
            above.push(real.filter(|r| !above.contains(r))?);
            dir = p;
        } else {
            return (kind.is_file() && parts.peek().is_none()).then_some(false);
        }
    }
    Some(true)
}

/// What a folder holds, as the file tree shows it: its folders, and its notes and files with
/// the name and the badge they are shown with, each in the order they are shown in.
#[derive(Default)]
pub struct Folder {
    /// its folders, in the order they are shown in
    pub folders: Vec<PathBuf>,
    /// its notes and files: (name, path, badge)
    pub items: Vec<(String, PathBuf, String)>,
}

/// What was last written of each note (`written`: its text, and when): a saved version that
/// differs from what a rescan read is no longer on disk, and is forgotten.
pub fn reconcile_saved_notes<'a>(written: &mut HashMap<PathBuf, (String, Instant)>, notes: impl Iterator<Item = &'a Note>) {
    for n in notes {
        if written.get(&n.rel).is_some_and(|(w, _)| **w != *n.file_text()) {
            written.remove(&n.rel);
        }
    }
}
