//! What is read from the notes and files of a vault: links and backlinks, mentions, search,
//! tags, the names for completion, the file tree. Each is made once for a state of the vault
//! (see `made_from`, `made_of`): a frontend asks for them on every frame.
use super::{ALIASES, LINKS, NAMES, Vault};

/// The notes a search finds (where they stand in `notes`), each with its matching lines: the
/// line of the note, and the line as it is shown (`Vault::search_lines`).
pub type SearchLines = Vec<(usize, Vec<(usize, String)>)>;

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
use std::path::{Path, PathBuf};
use std::rc::Rc;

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
    /// The lines of the note `from` with a link to the file at `to`, of either kind.
    pub fn link_lines<'a>(&self, from: &'a Note, to: &Path) -> Vec<&'a str> {
        #[cfg(any(test, feature = "test-hooks"))]
        crate::test_hooks::bump(&crate::test_hooks::LINK_LINES);
        let ix = self.link_index();
        crate::md::link_lines(&from.text, &|t, url| {
            if url {
                ix.resolve_url(&from.rel, t)
            } else {
                ix.resolve(t)
            }
            .as_deref()
                == Some(to)
        })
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
    /// `notes`). Worked out once for a note and a state of the vault, like `search_hits`.
    pub fn unlinked_mentions(&self, rel: &Path, name: &str) -> Rc<Vec<usize>> {
        let mut cache = self.mention_cache.borrow_mut();
        if let Some((made, of, found)) = &*cache
            && *made == self.made_from()
            && of == rel
        {
            return found.clone();
        }
        #[cfg(any(test, feature = "test-hooks"))]
        crate::test_hooks::MENTION_SCANS.with(|scans| scans.set(scans.get() + 1));
        #[cfg(any(test, feature = "test-hooks"))]
        crate::test_hooks::bump(&crate::test_hooks::VAULT_SCANS);
        let name = name.to_lowercase();
        let back = self.back_index();
        let linked: HashSet<usize> = back.get(rel).into_iter().flatten().copied().collect();
        let found: Vec<usize> = self
            .notes
            .iter()
            .enumerate()
            .filter(|(i, o)| {
                o.rel != rel && !linked.contains(i) && o.text.to_lowercase().contains(&name)
            })
            .map(|(i, _)| i)
            .collect();
        let found = Rc::new(found);
        *cache = Some((self.made_from(), rel.to_path_buf(), found.clone()));
        found
    }
    /// The notes a search for `q` (lower case) finds, each with its first three matching
    /// lines as they are shown. Worked out once for a query and a state of the vault: the
    /// search panel is drawn on every frame.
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
        let mut found = vec![];
        for (i, n) in self.notes.iter().enumerate() {
            let hits: Vec<String> = n
                .text
                .lines()
                .filter(|l| l.to_lowercase().contains(q))
                .take(3)
                .map(|l| l.trim().chars().take(140).collect())
                .collect();
            if !hits.is_empty() || n.name.to_lowercase().contains(q) {
                found.push((i, hits));
            }
        }
        let found = Rc::new(found);
        *cache = Some((self.made_from(), q.to_string(), found.clone()));
        found
    }
    /// As `search_hits`, each matching line with the line of the note it is (from 0): for a
    /// frontend that opens the note there. Every matching line, not only the first three.
    pub fn search_lines(&self, q: &str) -> Rc<SearchLines> {
        let mut cache = self.lines_cache.borrow_mut();
        if let Some((made, query, found)) = &*cache
            && *made == self.made_from()
            && query == q
        {
            return found.clone();
        }
        #[cfg(any(test, feature = "test-hooks"))]
        crate::test_hooks::LINE_SEARCHES.with(|n| n.set(n.get() + 1));
        #[cfg(any(test, feature = "test-hooks"))]
        crate::test_hooks::bump(&crate::test_hooks::VAULT_SCANS);
        let mut found = vec![];
        for (i, n) in self.notes.iter().enumerate() {
            let hits: Vec<(usize, String)> = n
                .text
                .split('\n')
                .enumerate()
                .filter(|(_, l)| l.to_lowercase().contains(q))
                .map(|(k, l)| (k, l.trim().chars().take(140).collect()))
                .collect();
            if !hits.is_empty() || n.name.to_lowercase().contains(q) {
                found.push((i, hits));
            }
        }
        let found = Rc::new(found);
        *cache = Some((self.made_from(), q.to_string(), found.clone()));
        found
    }
    /// Every tag of the notes (lower case), with how often they carry it.
    pub fn tags(&self) -> BTreeMap<String, usize> {
        #[cfg(any(test, feature = "test-hooks"))]
        crate::test_hooks::bump(&crate::test_hooks::VAULT_SCANS);
        let mut counts: BTreeMap<String, usize> = BTreeMap::new();
        for n in &self.notes {
            for t in &n.tags {
                *counts.entry(t.to_lowercase()).or_default() += 1;
            }
        }
        counts
    }
    /// The tags of the vault as `#tag`, each once, as the first note that has it writes it
    /// (tags differ by more than their case): what a tag typed in a note completes to.
    pub fn tag_names(&self) -> Vec<String> {
        #[cfg(any(test, feature = "test-hooks"))]
        crate::test_hooks::bump(&crate::test_hooks::VAULT_SCANS);
        let mut seen: BTreeMap<String, &String> = BTreeMap::new();
        for t in self.notes.iter().flat_map(|n| &n.tags) {
            seen.entry(t.to_lowercase()).or_insert(t);
        }
        seen.into_values().cloned().collect()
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
