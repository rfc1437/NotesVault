//! What is read from the notes and files of a vault: links and backlinks, mentions, search,
//! tags, the names for completion, the file tree. Each is made once for a state of the vault
//! (see `made_from`, `made_of`): a frontend asks for them on every frame.
use super::{ALIASES, LINKS, NAMES, TAGS, Vault};

/// The notes a search finds (where they stand in `notes`), each with its matching lines: the
/// line of the note, and the line as it is shown (`Vault::search_lines`).
pub type SearchLines = Vec<(usize, Vec<(usize, String)>)>;

/// The notes of `notes` (name, text) that a search for `q` (lower case) finds, as
/// `Vault::search_lines` gives them.
pub(super) fn lines_of<'a>(
    q: &str,
    notes: impl Iterator<Item = (&'a str, &'a str)>,
) -> SearchLines {
    let needle = super::Needle::new(q);
    let mut found = vec![];
    for (i, (name, text)) in notes.enumerate() {
        // (a line that has the query is in a text that has it)
        let hits: Vec<(usize, String)> = if needle.in_text(text) {
            text.split('\n')
                .enumerate()
                .filter(|(_, l)| needle.in_text(l))
                .map(|(k, l)| (k, l.trim().chars().take(140).collect()))
                .collect()
        } else {
            vec![]
        };
        if !hits.is_empty() || needle.in_text(name) {
            found.push((i, hits));
        }
    }
    found
}

/// What a link of a note means (`Vault::outgoing`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkTo {
    /// this note or file (for a link to a folder: its `README.md`)
    File(PathBuf),
    /// this folder, which has no `README.md`: nothing to open, and nothing to make
    Folder(PathBuf),
    /// nothing yet: following it makes the note
    Missing,
}

impl LinkTo {
    /// The file it means, if any.
    pub fn file(self) -> Option<PathBuf> {
        match self {
            LinkTo::File(rel) => Some(rel),
            _ => None,
        }
    }
}
use crate::index::LinkIndex;
use crate::note::{Folder, Note};
use crate::paths::{exact_link, link_plain, rel_str};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;

/// How many notes `Vault::link_lines` keeps the lines that link to: more than are shown with
/// their backlinks at once (the sidebar, and below the note in each pane). Lines to more
/// notes than that are found again when asked for.
pub(super) const KEEP_TARGETS: usize = 8;

/// The lines that link to the notes last asked for (`Vault::link_lines`), the note asked
/// for last first: for each note asked about, which text it had (`Note::rev`) and its lines
/// as places in that text. All are let go of when what a link means may be another file
/// now (`made_of(ALIASES)`, which a scan changes too).
#[derive(Default)]
pub(super) struct Kept {
    made: Option<super::Made>,
    targets: Vec<(PathBuf, HashMap<PathBuf, Lines>)>,
}

/// Which text of a note (`Note::rev`) its lines that link to a note were found in, and where
/// they are in it.
type Lines = (u64, Vec<Range<usize>>);

/// The unlinked mentions of one note, as `Vault::unlinked_mentions` keeps them.
pub(super) struct Mentions {
    /// the note they are of
    of: PathBuf,
    /// its name, in lower case
    needle: super::Needle,
    /// every note as it was searched for the name, in the order of `notes`: its path, its
    /// text (`Note::rev`) and whether it has the name (the note `of` itself: never)
    notes: Vec<(PathBuf, u64, bool)>,
    /// the state of the vault it was last brought up to date with
    made: super::Made,
    /// the state of the links it left out the notes linking with (`Vault::made_of`)
    links: Option<super::Made>,
    found: Rc<Vec<usize>>,
}

impl Mentions {
    /// Search the notes of `notes` whose text or path is not as it was searched (all of
    /// them, the first time) for the name, but the note it is of. Whether what has the
    /// name changed. `one_by_one`: counted as notes searched (else the caller counted a
    /// search of the vault).
    fn update(&mut self, notes: &[Note], one_by_one: bool) -> bool {
        let Mentions {
            of,
            needle,
            notes: seen,
            ..
        } = self;
        let search = |n: &Note| {
            #[cfg(any(test, feature = "test-hooks"))]
            if one_by_one {
                crate::test_hooks::bump(&crate::test_hooks::NOTES_SEARCHED);
            }
            #[cfg(not(any(test, feature = "test-hooks")))]
            let _ = one_by_one;
            n.rel != *of && needle.in_text(&n.text)
        };
        // (the same notes in the same order, as after an edit: each compared in its place)
        if seen.len() == notes.len() && seen.iter().zip(notes).all(|(s, n)| s.0 == n.rel) {
            let mut changed = false;
            for (s, n) in seen.iter_mut().zip(notes).filter(|(s, n)| s.1 != n.rev) {
                s.1 = n.rev;
                if n.rel != *of {
                    let names = search(n);
                    changed |= names != s.2;
                    s.2 = names;
                }
            }
            return changed;
        }
        let had: HashMap<&Path, (u64, bool)> = seen
            .iter()
            .map(|(rel, rev, names)| (rel.as_path(), (*rev, *names)))
            .collect();
        let now: Vec<(PathBuf, u64, bool)> = notes
            .iter()
            .map(|n| {
                let names = match had.get(n.rel.as_path()) {
                    Some((rev, names)) if *rev == n.rev => *names,
                    _ => search(n),
                };
                (n.rel.clone(), n.rev, names)
            })
            .collect();
        drop(had);
        *seen = now;
        true
    }
}

impl Vault {
    /// The note or file a link to `target` means, if any.
    pub fn resolve(&self, target: &str) -> Option<PathBuf> {
        self.link_index().resolve(target)
    }
    /// What a link or an embed is given to mean the file `rel` and no other, as the lists
    /// stand: its name, where no other file has that name; else its path in the vault; and
    /// where neither is read back as this file (a note or an alias answers to it first,
    /// another file of the name is listed first, a sign in it ends a link's target, it is
    /// no text), its exact target (`exact_link`). A file at the top of the vault whose name
    /// others have gets that as well: its path is its name.
    // ponytail: a path with a folder can be taken later by a note or an alias of that very
    // spelling; write the exact target always if that should never be
    pub fn link_to(&self, rel: &Path) -> String {
        let name = rel
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let shared = self
            .files_named()
            .get(&name.to_lowercase())
            .is_some_and(|n| *n > 1);
        let path = rel_str(rel);
        [
            (!shared).then_some(name),
            Some(path).filter(|p| p.contains('/')),
        ]
        .into_iter()
        .flatten()
        .find(|t| self.reads_as(t, rel))
        .unwrap_or_else(|| exact_link(rel))
    }
    /// As `link_to`, for a note, whose name and path stand in a link without the `.md`: a
    /// name that ends in `.md` itself, or that a note listed first answers to, or a folder
    /// with a `#` in its name, leaves the exact target.
    pub fn note_link(&self, rel: &Path) -> String {
        let name = rel
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let path = rel_str(&rel.with_extension(""));
        [Some(name), Some(path).filter(|p| p.contains('/'))]
            .into_iter()
            .flatten()
            .find(|t| self.reads_as(t, rel))
            .unwrap_or_else(|| exact_link(rel))
    }
    /// Whether the target `t`, written into a link as it is, is read back as the file `rel`.
    pub fn reads_as(&self, t: &str, rel: &Path) -> bool {
        t.chars().all(link_plain)
            && t.trim() == t
            && !t.starts_with('/')
            && self.resolve(t).as_deref() == Some(rel)
    }
    /// How many files of the vault (notes aside) have each name, as links read names.
    pub fn files_named(&self) -> HashMap<String, usize> {
        let mut names = HashMap::new();
        for n in self.files.iter().filter_map(|f| f.file_name()) {
            *names.entry(n.to_string_lossy().to_lowercase()).or_default() += 1;
        }
        names
    }
    /// Link targets of the vault (rebuilt only after notes or files changed). Every link is
    /// resolved through this: one lookup, where a search would go through all notes.
    pub fn link_index(&self) -> Rc<LinkIndex> {
        let mut cache = self.link_cache.borrow_mut();
        match &*cache {
            Some((made, ix)) if *made == self.made_of(ALIASES) => ix.clone(),
            _ => {
                let ix = Rc::new(LinkIndex::new(&self.notes, &self.files));
                *cache = Some((self.made_of(ALIASES), ix.clone()));
                ix
            }
        }
    }
    /// For each file the notes that link to it (where they stand in `notes`, in that order),
    /// read from all links once after a change.
    pub fn back_index(&self) -> Rc<HashMap<PathBuf, Vec<usize>>> {
        let mut cache = self.back_cache.borrow_mut();
        if let Some((made, back)) = &*cache
            && *made == self.made_of(LINKS)
        {
            return back.clone();
        }
        let ix = self.link_index();
        let mut back: HashMap<PathBuf, Vec<usize>> = HashMap::new();
        for (i, n) in self.notes.iter().enumerate() {
            for to in Self::targets_in(&ix, n).filter(|to| *to != n.rel) {
                let from = back.entry(to).or_default();
                if from.last() != Some(&i) {
                    from.push(i);
                }
            }
        }
        let back = Rc::new(back);
        *cache = Some((self.made_of(LINKS), back.clone()));
        back
    }
    /// The files the links of the note `n` mean, one for each link that means one: its wiki
    /// links, then its Markdown links `[label](path)` (`LinkIndex::resolve_url`). The one
    /// place that says what a note links to, for the backlinks, the graph and Bases alike.
    pub fn targets(&self, n: &Note) -> Vec<PathBuf> {
        Self::targets_in(&self.link_index(), n).collect()
    }
    fn targets_in<'a>(ix: &'a LinkIndex, n: &'a Note) -> impl Iterator<Item = PathBuf> + 'a {
        n.links
            .iter()
            .filter_map(|l| ix.resolve(l))
            .chain(n.urls.iter().filter_map(|u| ix.resolve_url(&n.rel, u)))
    }
    /// The wiki link that means what the Markdown link `[label](place)` of the note at `from`
    /// means (`LinkIndex::url_link`).
    pub fn url_link(&self, from: &Path, place: &str) -> Option<String> {
        self.link_index().url_link(from, place)
    }
    /// The lines of the note `from` with a link to the file at `to`, of either kind. Found
    /// once for a text of `from` (`Note::rev`) and kept (`Kept`): the backlinks ask on every
    /// frame.
    pub fn link_lines<'a>(&self, from: &'a Note, to: &Path) -> Vec<&'a str> {
        let mut kept = self.lines_kept.borrow_mut();
        let made = self.made_of(ALIASES);
        if kept.made != Some(made) {
            *kept = Kept {
                made: Some(made),
                targets: vec![],
            };
        }
        match kept.targets.iter().position(|(t, _)| t == to) {
            Some(i) => kept.targets[..=i].rotate_right(1),
            None => {
                kept.targets.insert(0, (to.to_path_buf(), HashMap::new()));
                kept.targets.truncate(KEEP_TARGETS);
            }
        }
        let notes = &mut kept.targets[0].1;
        let lines = |at: &Vec<Range<usize>>| at.iter().map(|r| &from.text[r.clone()]).collect();
        if let Some((rev, at)) = notes.get(&from.rel)
            && *rev == from.rev
        {
            return lines(at);
        }
        #[cfg(any(test, feature = "test-hooks"))]
        crate::test_hooks::bump(&crate::test_hooks::LINK_LINES);
        let ix = self.link_index();
        let found = crate::md::link_lines(&from.text, &|t, url| {
            if url {
                ix.resolve_url(&from.rel, t)
            } else {
                ix.resolve(t)
            }
            .as_deref()
                == Some(to)
        });
        // (each line is a slice of the text)
        let at: Vec<Range<usize>> = found
            .iter()
            .map(|l| {
                let a = l.as_ptr() as usize - from.text.as_ptr() as usize;
                a..a + l.len()
            })
            .collect();
        let found = lines(&at);
        notes.insert(from.rel.clone(), (from.rev, at));
        found
    }
    /// The notes that link to the file at `rel`, in the order of the list.
    pub fn backlinks(&self, rel: &Path) -> Vec<&Note> {
        self.back_index()
            .get(rel)
            .map(|from| from.iter().map(|i| &self.notes[*i]).collect())
            .unwrap_or_default()
    }
    /// The links of the note at `rel` as it writes them, each once and in its order, with the
    /// each means (`LinkTo`): the wiki links, then the Markdown links `[label](path)`. One of
    /// those that means no file stands as the path it names in the vault, which is what
    /// following it makes (`open_link`), unless that is a folder: a link to a folder means
    /// its `README.md`, and the folder itself where it has none. One that leads out of the
    /// vault is left out.
    pub fn outgoing(&self, rel: &Path) -> Vec<(String, LinkTo)> {
        let mut seen: Vec<(String, LinkTo)> = vec![];
        let Some(n) = self.note(rel) else { return seen };
        let ix = self.link_index();
        let dir = |u: &str| {
            if u.starts_with('/') {
                Path::new("")
            } else {
                rel.parent().unwrap_or(Path::new(""))
            }
        };
        let folder = |p: &Path| {
            let k = rel_str(p).to_lowercase();
            self.folders
                .iter()
                .find(|f| rel_str(f).to_lowercase() == k)
                .cloned()
        };
        let urls = n.urls.iter().filter_map(|u| match ix.resolve_url(rel, u) {
            Some(to) => Some((u.clone(), LinkTo::File(to))),
            None => crate::paths::joined(dir(u), u).map(|p| {
                (
                    rel_str(&p),
                    folder(&p).map_or(LinkTo::Missing, LinkTo::Folder),
                )
            }),
        });
        let wiki = n.links.iter().map(|l| {
            (
                l.clone(),
                ix.resolve(l).map_or(LinkTo::Missing, LinkTo::File),
            )
        });
        for (l, to) in wiki.chain(urls) {
            if !seen.iter().any(|(s, _)| *s == l) {
                seen.push((l, to));
            }
        }
        seen
    }
    /// The notes that name the note at `rel` without linking to it (where they stand in
    /// `notes`): whose text has `name`, case aside. Each note is searched for the name once,
    /// and again only when its text changed: an edit of the note at `rel` itself searches
    /// nothing (it is not among them). Which of them link to it is asked of the backlinks.
    pub fn unlinked_mentions(&self, rel: &Path, name: &str) -> Rc<Vec<usize>> {
        let mut cache = self.mention_cache.borrow_mut();
        let made = self.made_from();
        let name = name.to_lowercase();
        let kept = cache
            .as_mut()
            .filter(|m| m.of == rel && m.needle.query() == name);
        let m = match kept {
            Some(m) if m.made == made => return m.found.clone(),
            Some(m) => m,
            None => {
                #[cfg(any(test, feature = "test-hooks"))]
                crate::test_hooks::MENTION_SCANS.with(|scans| scans.set(scans.get() + 1));
                #[cfg(any(test, feature = "test-hooks"))]
                crate::test_hooks::bump(&crate::test_hooks::VAULT_SCANS);
                cache.insert(Mentions {
                    of: rel.to_path_buf(),
                    needle: super::Needle::new(&name),
                    notes: vec![],
                    made,
                    links: None,
                    found: Rc::default(),
                })
            }
        };
        let changed = m.update(&self.notes, !m.notes.is_empty());
        let links = self.made_of(LINKS);
        if changed || m.links != Some(links) {
            let back = self.back_index();
            let linked: HashSet<usize> = back.get(rel).into_iter().flatten().copied().collect();
            m.found = Rc::new(
                m.notes
                    .iter()
                    .enumerate()
                    .filter(|(i, (_, _, names))| *names && !linked.contains(i))
                    .map(|(i, _)| i)
                    .collect(),
            );
            m.links = Some(links);
        }
        m.made = made;
        m.found.clone()
    }
    /// The notes a search for `q` (lower case) finds, each with its first three matching
    /// lines as they are shown (`note_lines`). Worked out once for a query and a state of the
    /// vault.
    pub fn search_hits(&self, q: &str) -> Rc<Vec<(usize, Vec<String>)>> {
        let mut cache = self.search_cache.borrow_mut();
        if let Some((made, query, found)) = &*cache
            && *made == self.made_from()
            && query == q
        {
            return found.clone();
        }
        #[cfg(any(test, feature = "test-hooks"))]
        crate::test_hooks::bump(&crate::test_hooks::VAULT_SCANS);
        let needle = super::Needle::new(q);
        let found: Vec<(usize, Vec<String>)> = self
            .notes
            .iter()
            .enumerate()
            .filter_map(|(i, n)| Some((i, super::note_lines(&needle, &n.name, &n.text)?)))
            .collect();
        let found = Rc::new(found);
        *cache = Some((self.made_from(), q.to_string(), found.clone()));
        found
    }
    /// As `search_hits`, each matching line with the line of the note it is (from 0): for a
    /// frontend that opens the note there. Every matching line, not only the first three.
    pub fn search_lines(&self, q: &str) -> Rc<SearchLines> {
        if let Some(found) = self.lines_kept(q) {
            return found;
        }
        #[cfg(any(test, feature = "test-hooks"))]
        crate::test_hooks::LINE_SEARCHES.with(|n| n.set(n.get() + 1));
        #[cfg(any(test, feature = "test-hooks"))]
        crate::test_hooks::bump(&crate::test_hooks::VAULT_SCANS);
        let found = lines_of(q, self.notes.iter().map(|n| (&*n.name, &*n.text)));
        self.keep_lines(self.made_from(), q, found)
    }
    /// What `search_lines` gives for `q` where it is known for this state of the vault,
    /// without searching.
    pub fn lines_kept(&self, q: &str) -> Option<Rc<SearchLines>> {
        match &*self.lines_cache.borrow() {
            Some((made, query, found)) if *made == self.made_from() && query == q => {
                Some(found.clone())
            }
            _ => None,
        }
    }
    /// `found`, what a search for `q` found in the notes as they were in the state `made`
    /// (`Texts::search_lines`, on another thread), is what `search_lines` gives from now on,
    /// where the vault is still in that state.
    pub fn keep_lines(&self, made: super::Made, q: &str, found: SearchLines) -> Rc<SearchLines> {
        let found = Rc::new(found);
        if made == self.made_from() {
            *self.lines_cache.borrow_mut() = Some((made, q.to_string(), found.clone()));
        }
        found
    }
    /// Every tag of the notes (lower case), with how often they carry it.
    pub fn tags(&self) -> Rc<BTreeMap<String, usize>> {
        self.tag_lists().0
    }
    /// The tags of the vault as `#tag`, each once, as the first note that has it writes it
    /// (tags differ by more than their case): what a tag typed in a note completes to.
    pub fn tag_names(&self) -> Vec<String> {
        self.tag_lists().1.to_vec()
    }
    /// `tags` and `tag_names`, read from all notes once, and again only after the tags of a
    /// note changed (`made_of(TAGS)`): the Tags panel asks on every frame.
    fn tag_lists(&self) -> (Rc<BTreeMap<String, usize>>, Rc<Vec<String>>) {
        let mut cache = self.tags_cache.borrow_mut();
        if let Some((made, counts, names)) = &*cache
            && *made == self.made_of(TAGS)
        {
            return (counts.clone(), names.clone());
        }
        #[cfg(any(test, feature = "test-hooks"))]
        crate::test_hooks::bump(&crate::test_hooks::VAULT_SCANS);
        let mut counts: BTreeMap<String, usize> = BTreeMap::new();
        let mut seen: BTreeMap<String, &String> = BTreeMap::new();
        for t in self.notes.iter().flat_map(|n| &n.tags) {
            let low = t.to_lowercase();
            *counts.entry(low.clone()).or_default() += 1;
            seen.entry(low).or_insert(t);
        }
        let (counts, names) = (
            Rc::new(counts),
            Rc::new(seen.into_values().cloned().collect::<Vec<_>>()),
        );
        *cache = Some((self.made_of(TAGS), counts.clone(), names.clone()));
        (counts, names)
    }
    /// Names offered by `[[` completion: notes by name, attachments by file name.
    /// The names `[[` completes to. Collected once after a change: the editor asks on every frame.
    pub fn link_names(&self) -> Rc<Vec<String>> {
        let mut cache = self.names_cache.borrow_mut();
        if let Some((made, names)) = &*cache
            && *made == self.made_of(NAMES)
        {
            return names.clone();
        }
        let names: Vec<String> = self
            .notes
            .iter()
            .flat_map(|n| {
                std::iter::once(n.name.clone())
                    .chain(n.aliases.iter().cloned())
                    .chain(
                        n.headings
                            .iter()
                            .map(move |(_, h, _)| format!("{}#{h}", n.name)),
                    )
            })
            .chain(self.files.iter().map(|f| {
                f.file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned()
            }))
            .collect();
        let names = Rc::new(names);
        *cache = Some((self.made_of(NAMES), names.clone()));
        names
    }
    /// What every folder holds (see `Folder`), sorted out once after a scan of the vault: the
    /// file tree is drawn on every frame, folder by folder.
    pub fn tree(&self) -> Rc<HashMap<PathBuf, Folder>> {
        let made = (
            self.lists_gen,
            self.notes.len(),
            self.files.len(),
            self.folders.len(),
        );
        let mut cache = self.tree_cache.borrow_mut();
        if let Some((m, tree)) = &*cache
            && *m == made
        {
            return tree.clone();
        }
        let mut tree: HashMap<PathBuf, Folder> = HashMap::new();
        let parent = |p: &Path| p.parent().unwrap_or(Path::new("")).to_path_buf();
        for f in &self.folders {
            tree.entry(parent(f)).or_default().folders.push(f.clone());
        }
        for n in &self.notes {
            tree.entry(parent(&n.rel)).or_default().items.push((
                n.name.clone(),
                n.rel.clone(),
                String::new(),
            ));
        }
        for f in &self.files {
            let stem = f
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            let ext = f
                .extension()
                .map(|e| e.to_string_lossy().to_uppercase())
                .unwrap_or_default();
            tree.entry(parent(f))
                .or_default()
                .items
                .push((stem, f.clone(), ext));
        }
        for held in tree.values_mut() {
            held.folders
                .sort_by_cached_key(|f| rel_str(f).to_lowercase());
            held.items
                .sort_by_cached_key(|(name, _, _)| name.to_lowercase());
        }
        let tree = Rc::new(tree);
        *cache = Some((made, tree.clone()));
        tree
    }
}
