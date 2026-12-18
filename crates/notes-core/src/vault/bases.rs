//! The index of all files that the formulas of Bases run on.
use super::Vault;
use crate::bases::expr::{Index, Row, Value};
use crate::bases::{prop_value, to_datetime};
use crate::note::Note;
use crate::paths::rel_str;
use crate::{md, props};
use std::fs;
use std::path::Path;
use std::rc::Rc;

impl Vault {
    /// The row of a note in the index for Bases.
    fn note_row(&self, n: &Note) -> Row {
        #[cfg(any(test, feature = "test-hooks"))]
        crate::test_hooks::BASE_INDEX_ROWS.with(|v| v.set(v.get() + 1));
        #[cfg(any(test, feature = "test-hooks"))]
        crate::test_hooks::bump(&crate::test_hooks::FILE_STATS);
        let m = self
            .folder()
            .and_then(|v| fs::metadata(v.join(&n.rel)).ok());
        let source: Vec<(String, props::Val)> = props::parse(&n.text)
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
            rel: n.rel.clone(),
            path: rel_str(&n.rel),
            name: n
                .rel
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            basename: n.name.clone(),
            folder: n.rel.parent().map(rel_str).unwrap_or_default(),
            ext: "md".into(),
            size: m.as_ref().map_or(n.text.len() as f64, |m| m.len() as f64),
            ctime: m.as_ref().and_then(|m| to_datetime(m.created())),
            mtime: m.as_ref().and_then(|m| to_datetime(m.modified())),
            tags: n.tags.clone(),
            // (a Markdown link as the path of the file it means, which is how a row is found)
            links: n
                .links
                .iter()
                .cloned()
                .chain(n.urls.iter().map(|u| {
                    self.link_index()
                        .resolve_url(&n.rel, u)
                        .map_or_else(|| u.clone(), |to| rel_str(&to))
                }))
                .collect(),
            embeds: md::embeds(&n.text),
            props,
            source,
        }
    }

    /// Index of all files for Bases. It is read from the whole vault only after the lists of
    /// notes and files changed. After an edit of single notes (every keystroke is one) only
    /// their rows are read anew: the rows stand as the notes do, notes first. It is read when
    /// it is asked for and kept from then on, whoever asks: also what only draws the vault
    /// (a base embedded in a note, however deep) and so cannot change it. Nothing is read
    /// for a vault whose bases are never shown.
    pub fn base_index(&self) -> Rc<Index> {
        let made = self.made_from();
        let mut cache = self.index_cache.borrow_mut();
        let mut touched = self.index_touched.borrow_mut();
        if let Some((m, ix)) = &*cache {
            if *m == made {
                return ix.clone();
            }
            if let Some(mut edited) = touched.take().filter(|_| (m.1, m.2) == (made.1, made.2)) {
                edited.sort();
                edited.dedup();
                let rows: Option<Vec<(usize, Row)>> = edited
                    .iter()
                    .map(|rel| {
                        self.note_at(rel)
                            .map(|i| (i, self.note_row(&self.notes[i])))
                    })
                    .collect();
                if let Some(rows) = rows.filter(|rows| {
                    rows.iter()
                        .all(|(i, row)| ix.rows.get(*i).is_some_and(|old| old.rel == row.rel))
                }) {
                    let mut ix = ix.clone();
                    *cache = None; // the only holder, if no view kept it: no copy is made
                    let patched = Rc::make_mut(&mut ix);
                    for (i, row) in rows {
                        patched.rows[i] = row;
                    }
                    *cache = Some((made, ix.clone()));
                    *touched = Some(vec![]);
                    return ix;
                }
            }
        }
        let ix = self.whole_index();
        *cache = Some((made, ix.clone()));
        *touched = Some(vec![]);
        ix
    }

    /// The text of the canvas or base at `rel`: as the tab that shows it read it, else as it
    /// is on disk (one embedded in a note, which no tab holds). None where it cannot be read.
    pub fn doc_text(&self, rel: &Path) -> Option<String> {
        if let Some(t) = self.known.get(rel) {
            return Some(t.clone());
        }
        crate::fs::read_text(&self.folder()?.join(rel)).ok()
    }

    /// The index read from every note and file.
    fn whole_index(&self) -> Rc<Index> {
        let v = self.dir().unwrap_or_default();
        let meta = |rel: &Path| {
            #[cfg(any(test, feature = "test-hooks"))]
            crate::test_hooks::bump(&crate::test_hooks::FILE_STATS);
            fs::metadata(v.join(rel)).ok()
        };
        let mut rows: Vec<Row> = self.notes.iter().map(|n| self.note_row(n)).collect();
        for f in &self.files {
            let m = meta(f);
            rows.push(Row {
                rel: f.clone(),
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
                size: m.as_ref().map_or(0.0, |m| m.len() as f64),
                ctime: m.as_ref().and_then(|m| to_datetime(m.created())),
                mtime: m.as_ref().and_then(|m| to_datetime(m.modified())),
                ..Default::default()
            });
        }
        Rc::new(Index::new(rows))
    }
}
