//! Lookups over the note list: where a note stands, what a link means, how a name ranks.
use crate::md;
use crate::note::Note;
use crate::paths::{exact_target, rel_str};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// Where each note stands in a list of notes, and how long that list was when this was read
/// (`usize::MAX`: to be read again).
pub type NoteIndex = std::cell::RefCell<(usize, HashMap<PathBuf, usize>)>;

/// Where the note at `rel` stands in `notes`. That is looked up, not searched for: the
/// positions are read once, and again only when the list has another length or another
/// order by now. (Whatever fills the list anew says so: see `rescan`.) The tests count every
/// note that is looked at here.
pub fn find_note(notes: &[Note], index: &NoteIndex, rel: &Path) -> Option<usize> {
    let visit = || {
        #[cfg(any(test, feature = "test-hooks"))]
        crate::test_hooks::NOTE_VISITS.with(|visits| visits.set(visits.get() + 1));
    };
    let mut ix = index.borrow_mut();
    let read = |ix: &mut (usize, HashMap<PathBuf, usize>)| {
        ix.1.clear();
        for (i, n) in notes.iter().enumerate() {
            visit();
            ix.1.entry(n.rel.clone()).or_insert(i); // the first one, as a search finds it
        }
        ix.0 = notes.len();
    };
    if ix.0 != notes.len() {
        read(&mut ix);
    }
    let i = *ix.1.get(rel)?;
    visit();
    if notes[i].rel == rel {
        return Some(i);
    }
    read(&mut ix); // the list was put into another order
    ix.1.get(rel).copied()
}

/// The link targets of the vault without the note texts: resolves many links cheaply
/// (every link drawn on every frame, rewriting links when files move). A link means the note
/// of that path, else of that name, else of that alias, else the attachment of that path or
/// name; of several, the first one in the list.
#[derive(Default)]
pub struct LinkIndex {
    pub path: HashMap<String, PathBuf>,
    name: HashMap<String, PathBuf>,
    alias: HashMap<String, PathBuf>,
    /// attachments by path and by file name
    file: HashMap<String, PathBuf>,
    /// how many notes share a name
    pub names: HashMap<String, usize>,
    /// every note and file, for a link that names one by its exact path (`exact_link`)
    all: HashSet<PathBuf>,
}

impl LinkIndex {
    /// From the notes and the attachments of the vault (`build`).
    pub fn new(notes: &[Note], files: &[PathBuf]) -> Self {
        Self::build(notes.iter().map(|n| (&n.rel, &n.aliases)), files)
    }
    /// From the paths and aliases of the notes, in the order of the note list. This also
    /// answers what links will mean in a vault that is not on disk yet (after a move).
    pub fn build<'a>(
        notes: impl Iterator<Item = (&'a PathBuf, &'a Vec<String>)>,
        files: &[PathBuf],
    ) -> Self {
        let mut ix = LinkIndex::default();
        // the first one in the list wins
        for (rel, aliases) in notes {
            ix.all.insert(rel.clone());
            ix.path
                .entry(rel_str(&rel.with_extension("")).to_lowercase())
                .or_insert_with(|| rel.clone());
            let name = rel
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .to_lowercase();
            *ix.names.entry(name.clone()).or_default() += 1;
            ix.name.entry(name).or_insert_with(|| rel.clone());
            for a in aliases {
                ix.alias
                    .entry(a.to_lowercase())
                    .or_insert_with(|| rel.clone());
            }
        }
        for f in files {
            ix.all.insert(f.clone());
            ix.file
                .entry(rel_str(f).to_lowercase())
                .or_insert_with(|| f.clone());
            if let Some(n) = f.file_name() {
                ix.file
                    .entry(n.to_string_lossy().to_lowercase())
                    .or_insert_with(|| f.clone());
            }
        }
        ix
    }
    /// The note or file at the path `p` of the vault, upper and lower case the same: a note
    /// also without its `.md`. What a Markdown link names by a path from its own folder.
    pub fn at(&self, p: &Path) -> Option<PathBuf> {
        let k = rel_str(p).to_lowercase();
        let file = self.file.get(&k).filter(|f| rel_str(f).to_lowercase() == k);
        file.or_else(|| self.path.get(k.strip_suffix(".md").unwrap_or(&k)))
            .cloned()
    }
    /// The file next to the note at `from` that the path `written` in a Markdown link names:
    /// from the folder of the note, with a `/` in front from the top of the vault.
    pub fn near(&self, from: &Path, written: &str) -> Option<PathBuf> {
        let top = Path::new("");
        let dir = if written.starts_with('/') {
            top
        } else {
            from.parent().unwrap_or(top)
        };
        crate::paths::joined(dir, written).and_then(|p| self.at(&p))
    }
    /// The note or file the path `written` in a Markdown link of the note at `from` names,
    /// as Obsidian reads it: from the folder of the note first (`near`; `/`, `./` and `../`
    /// only so), else by its name or its path in the vault as a wiki link is.
    pub fn file_url(&self, from: &Path, written: &str) -> Option<PathBuf> {
        let only_near =
            written.starts_with('/') || written.starts_with("./") || written.starts_with("../");
        self.near(from, written).or_else(|| {
            if only_near {
                None
            } else {
                self.resolve(written)
            }
        })
    }
    /// The `README.md` of the folder the path `written` in a Markdown link of the note at
    /// `from` names (read as `near` reads it), upper and lower case the same: what a link to
    /// a folder shows where git hosts the vault.
    pub fn readme(&self, from: &Path, written: &str) -> Option<PathBuf> {
        let top = Path::new("");
        let dir = if written.starts_with('/') {
            top
        } else {
            from.parent().unwrap_or(top)
        };
        crate::paths::joined(dir, written).and_then(|p| self.at(&p.join("README.md")))
    }
    /// The note or file the path `written` in a Markdown link of the note at `from` means:
    /// the file it names (`file_url`), else the `README.md` of the folder it names
    /// (`readme`).
    pub fn resolve_url(&self, from: &Path, written: &str) -> Option<PathBuf> {
        self.file_url(from, written)
            .or_else(|| self.readme(from, written))
    }
    /// The wiki link that means what the Markdown link `[label](place)` of the note at `from`
    /// means: the exact target of the file (`exact_link`) and the `#section`, to be followed
    /// as any link is (`Command::OpenLink`). `place` is all that stands between the
    /// parentheses (a title may follow the path). `None` for what means no file of the
    /// vault: a web address, a section of the note itself, a file that is not there.
    pub fn url_link(&self, from: &Path, place: &str) -> Option<String> {
        let place = place.trim();
        let place = match place.strip_prefix('<') {
            Some(angled) => angled.split('>').next()?,
            None => place.split_whitespace().next()?,
        };
        let rel = self.resolve_url(from, &crate::md::url_path(place)?)?;
        let frag = place.split_once('#').map_or(String::new(), |(_, f)| {
            format!("#{}", crate::paths::pct_decode_path(f))
        });
        Some(format!("{}{frag}", crate::paths::exact_link(&rel)))
    }
    /// The note or file a link to `target` means, if any.
    pub fn resolve(&self, target: &str) -> Option<PathBuf> {
        if target.trim().starts_with('/') {
            // that very file, or none: nothing else answers to an exact path
            return exact_target(target).filter(|rel| self.all.contains(rel));
        }
        let t = target.trim().to_lowercase();
        let t_md = t.trim_end_matches(".md");
        self.path
            .get(t_md)
            .or_else(|| self.name.get(t_md))
            .or_else(|| self.alias.get(t_md))
            .or_else(|| self.file.get(&t))
            .cloned()
    }
}

/// Rank a file for the switcher by its name, then by its path.
pub fn fuzzy_rank(q: &str, name: &str, rel: &Path) -> Option<usize> {
    md::fuzzy(q, name).or_else(|| md::fuzzy(q, &rel_str(rel)).map(|s| s + 50))
}
