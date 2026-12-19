//! The index of all files that the formulas of Bases run on.
use super::{Made, Vault};
use crate::bases::expr::{Index, Row, Value};
use crate::bases::{prop_value, to_datetime};
use crate::note::{FileFacts, Note};
use crate::paths::rel_str;
use crate::{md, props};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

/// A file time as Bases have it (`to_datetime`).
fn time(t: Option<SystemTime>) -> Option<jiff::civil::DateTime> {
    to_datetime(t.ok_or_else(|| std::io::ErrorKind::Unsupported.into()))
}

/// The row of a note in the index for Bases, from what the vault holds of it: its path and
/// name, its text, what was found of its file (its size and times as the scan, a save or the
/// watcher found them: no look at the disk here, where a frame that draws a base asks for
/// the row), its tags, and its links (`Vault::row_links`).
fn note_row(
    rel: &Path,
    name: &str,
    text: &str,
    facts: Option<FileFacts>,
    tags: &[String],
    links: Vec<String>,
) -> Row {
    #[cfg(any(test, feature = "test-hooks"))]
    crate::test_hooks::BASE_INDEX_ROWS.with(|v| v.set(v.get() + 1));
    let source: Vec<(String, props::Val)> = props::parse(text)
        .map(|(ps, _)| {
            ps.into_iter()
                .filter(|p| !p.key.is_empty())
                .map(|p| (p.key, p.val))
                .collect()
        })
        .unwrap_or_default();
    let props = source
        .iter()
        .map(|(key, val)| {
            let val = match val {
                props::Val::Text(s, q) => prop_value(s, *q),
                props::Val::List(l) => {
                    Value::List(l.iter().map(|(x, q)| prop_value(x, *q)).collect())
                }
                props::Val::Raw(r) => Value::Str(
                    r.iter()
                        .skip(1)
                        .map(|l| l.trim())
                        .collect::<Vec<_>>()
                        .join(" "),
                ),
            };
            (key.clone(), val)
        })
        .collect();
    Row {
        rel: rel.to_path_buf(),
        path: rel_str(rel),
        name: rel
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned(),
        basename: name.to_string(),
        folder: rel.parent().map(rel_str).unwrap_or_default(),
        ext: "md".into(),
        size: facts.map_or(text.len() as f64, |m| m.size as f64),
        ctime: facts.and_then(|m| time(m.created)),
        mtime: facts.and_then(|m| time(m.modified)),
        tags: tags.to_vec(),
        links,
        embeds: md::embeds(text),
        props,
        source,
    }
}

/// The row of a file that is no note.
fn file_row(f: &Path, m: Option<FileFacts>) -> Row {
    Row {
        rel: f.to_path_buf(),
        path: rel_str(f),
        name: f
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned(),
        basename: f
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned(),
        folder: f.parent().map(rel_str).unwrap_or_default(),
        ext: f
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default(),
        size: m.map_or(0.0, |m| m.size as f64),
        ctime: m.and_then(|m| time(m.created)),
        mtime: m.and_then(|m| time(m.modified)),
        ..Default::default()
    }
}

/// What a note's row is read from, taken from the vault (`IndexJob`): its path and name,
/// its text, what is known of its file, its tags and its links (`Vault::row_links`).
struct NoteSource {
    rel: PathBuf,
    name: String,
    text: String,
    facts: Option<FileFacts>,
    tags: Vec<String>,
    links: Vec<String>,
}

/// The reading of the whole index for Bases, to be done on another thread
/// (`Vault::index_job`): it holds a copy of what it reads of the vault, and nothing of the
/// vault itself.
pub struct IndexJob {
    ticket: IndexTicket,
    notes: Vec<NoteSource>,
    files: Vec<(PathBuf, Option<FileFacts>)>,
}

/// Which reading of the whole index an index is (`IndexJob::ticket`): the last begun, from
/// the vault in this state. Only that one is taken (`Vault::take_index`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IndexTicket {
    job: u64,
    made: Made,
}

impl IndexJob {
    /// Which reading this is (`Vault::take_index`).
    pub fn ticket(&self) -> IndexTicket {
        self.ticket
    }

    /// Read the index, notes first, as `Vault::base_index` has it.
    pub fn run(self) -> Index {
        let rows = self
            .notes
            .into_iter()
            .map(|n| note_row(&n.rel, &n.name, &n.text, n.facts, &n.tags, n.links))
            .chain(self.files.iter().map(|(f, m)| file_row(f, *m)))
            .collect();
        Index::new(rows)
    }
}

impl Vault {
    /// The links of a note as the index for Bases has them: its wiki links, then its
    /// Markdown links as the path of the file each means, which is how a row is found.
    fn row_links(&self, n: &Note) -> Vec<String> {
        n.links
            .iter()
            .cloned()
            .chain(n.urls.iter().map(|u| {
                self.link_index()
                    .resolve_url(&n.rel, u)
                    .map_or_else(|| u.clone(), |to| rel_str(&to))
            }))
            .collect()
    }

    /// How many rows the index for Bases has: one for each note and each other file.
    pub fn index_len(&self) -> usize {
        self.notes.len() + self.files.len()
    }

    /// The row of a note in the index for Bases.
    fn row_of(&self, n: &Note) -> Row {
        note_row(
            &n.rel,
            &n.name,
            &n.text,
            n.facts,
            &n.tags,
            self.row_links(n),
        )
    }

    /// Index of all files for Bases. It is read from the whole vault only after the lists of
    /// notes and files changed. After an edit of single notes (every keystroke is one) only
    /// their rows are read anew: the rows stand as the notes do, notes first. It is read when
    /// it is asked for and kept from then on, whoever asks: also what only draws the vault
    /// (a base embedded in a note, however deep) and so cannot change it. Nothing is read
    /// for a vault whose bases are never shown. (Where the whole vault would be read in a
    /// frame, the window reads it on a thread: `base_index_ready`, `index_job`.)
    pub fn base_index(&self) -> Arc<Index> {
        self.base_index_ready().unwrap_or_else(|| {
            self.index_jobs.set(self.index_jobs.get() + 1); // (one begun before is not taken)
            let ix = self.whole_index();
            *self.index_cache.borrow_mut() = Some((self.made_from(), ix.clone()));
            *self.index_touched.borrow_mut() = Some(vec![]);
            ix
        })
    }

    /// The index for Bases where it is at hand without reading the whole vault: as it was
    /// made, or with the rows of the notes edited since read anew. An edit that changed
    /// nothing of a row (text typed into the body of a note, as most keystrokes are) leaves
    /// the index as it is, the same one (`Index::stamp`): what is computed from it stands.
    /// None where the whole vault is to be read (`base_index`, `index_job`).
    pub fn base_index_ready(&self) -> Option<Arc<Index>> {
        let made = self.made_from();
        let mut cache = self.index_cache.borrow_mut();
        let mut touched = self.index_touched.borrow_mut();
        let (m, ix) = cache.as_ref()?;
        if *m == made {
            return Some(ix.clone());
        }
        let mut edited = touched.take().filter(|_| (m.1, m.2) == (made.1, made.2))?;
        edited.sort();
        edited.dedup();
        let rows: Option<Vec<(usize, Row)>> = edited.iter().map(|rel| self.row_at(rel)).collect();
        let rows = rows.filter(|rows| {
            rows.iter()
                .all(|(i, row)| ix.rows.get(*i).is_some_and(|old| old.rel == row.rel))
        })?;
        let mut ix = ix.clone();
        if rows.iter().any(|(i, row)| !ix.rows[*i].same(row)) {
            *cache = None; // the only holder, if no view kept it: no copy is made
            let patched = Arc::make_mut(&mut ix);
            for (i, row) in rows {
                patched.rows[i] = Arc::new(row);
            }
            patched.restamp();
        }
        *cache = Some((made, ix.clone()));
        *touched = Some(vec![]);
        Some(ix)
    }

    /// Where the row of the note or other file at `rel` stands in the index (notes first,
    /// then the other files, each in their order), read anew.
    fn row_at(&self, rel: &Path) -> Option<(usize, Row)> {
        if let Some(i) = self.note_at(rel) {
            return Some((i, self.row_of(&self.notes[i])));
        }
        let j = self.files.binary_search_by(|f| f.as_path().cmp(rel)).ok()?;
        Some((
            self.notes.len() + j,
            file_row(rel, self.facts.get(rel).copied()),
        ))
    }

    /// What reading the whole index for Bases needs of the vault, copied, to be read on
    /// another thread (`IndexJob::run`), and its index handed back with `take_index`. The
    /// edits of notes and files made meanwhile are noted for it. A reading begun before is
    /// not taken any more.
    pub fn index_job(&self) -> IndexJob {
        *self.index_cache.borrow_mut() = None;
        *self.index_touched.borrow_mut() = Some(vec![]);
        self.index_jobs.set(self.index_jobs.get() + 1);
        IndexJob {
            ticket: IndexTicket {
                job: self.index_jobs.get(),
                made: self.made_from(),
            },
            notes: self
                .notes
                .iter()
                .map(|n| NoteSource {
                    rel: n.rel.clone(),
                    name: n.name.clone(),
                    text: n.text.clone(),
                    facts: n.facts,
                    tags: n.tags.clone(),
                    links: self.row_links(n),
                })
                .collect(),
            files: self
                .files
                .iter()
                .map(|f| (f.clone(), self.facts.get(f).copied()))
                .collect(),
        }
    }

    /// Keep the index the `index_job` of `ticket` read, where it is the last one begun, and
    /// nothing changed since but notes and files one by one (their rows are read anew by the
    /// next `base_index_ready`), and no index was made meanwhile. Else it is let go of, and
    /// `base_index_ready` still has none: the vault is to be read again.
    pub fn take_index(&self, ticket: IndexTicket, ix: Index) {
        let mut cache = self.index_cache.borrow_mut();
        let now = self.made_from();
        let made = ticket.made;
        if ticket.job == self.index_jobs.get()
            && cache.is_none()
            && self.index_touched.borrow().is_some()
            && (made.1, made.2) == (now.1, now.2)
        {
            *cache = Some((made, Arc::new(ix)));
        }
    }

    /// The text of the canvas or base at `rel`: as the tab that shows it read it, else as it
    /// is on disk (one embedded in a note, which no tab holds). None where it cannot be read.
    pub fn doc_text(&self, rel: &Path) -> Option<String> {
        if let Some(t) = self.known.get(rel) {
            return Some(t.clone());
        }
        crate::fs::read_text(&self.folder()?.join(rel)).ok()
    }

    /// The index read from every note and file (their sizes and times as last looked at:
    /// `file_facts`).
    fn whole_index(&self) -> Arc<Index> {
        let rows = self
            .notes
            .iter()
            .map(|n| self.row_of(n))
            .chain(
                self.files
                    .iter()
                    .map(|f| file_row(f, self.facts.get(f).copied())),
            )
            .collect();
        Arc::new(Index::new(rows))
    }
}
