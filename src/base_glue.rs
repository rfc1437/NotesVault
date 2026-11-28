//! Connects Bases to the vault: the file index formulas run on, writing property edits
//! back into notes, and the actions coming out of a base view.
use super::*;
use bases::expr::{Index, Row, Value};
use std::rc::Rc;

fn to_datetime(t: std::io::Result<SystemTime>) -> Option<jiff::civil::DateTime> {
    let ts = jiff::Timestamp::try_from(t.ok()?).ok()?;
    Some(ts.to_zoned(jiff::tz::TimeZone::system()).datetime())
}

/// A front matter value as Bases sees it (links, numbers, booleans, dates are recognised).
fn prop_value(s: &str, quoted: bool) -> Value {
    let t = s.trim();
    if let Some(inner) = t.strip_prefix("[[").and_then(|x| x.strip_suffix("]]")) {
        let (target, disp) = inner.split_once('|').map(|(a, b)| (a.to_string(), Some(b.to_string()))).unwrap_or((inner.to_string(), None));
        return Value::Link(target, disp);
    }
    if quoted {
        return Value::Str(s.to_string());
    }
    match t {
        "true" => return Value::Bool(true),
        "false" => return Value::Bool(false),
        "" | "null" | "~" => return Value::Null,
        _ => {}
    }
    if let Ok(n) = t.parse::<f64>() {
        return Value::Num(n);
    }
    if let Some((d, time)) = bases::expr::parse_date(t) {
        return Value::Date(d, time);
    }
    Value::Str(s.to_string())
}

/// Where the user wants an export saved (asked in a dialog).
fn ask_csv(name: &str) -> Option<PathBuf> {
    #[cfg(test)]
    return crate::extras::review_tests::EXPORT_DIR.take().map(|dir| dir.join(format!("{name}.csv")));
    #[cfg(not(test))]
    rfd::FileDialog::new().set_file_name(format!("{name}.csv")).add_filter("CSV", &["csv"]).save_file()
}

impl App {
    /// The row of a note in the index for Bases.
    fn note_row(&self, n: &Note) -> Row {
        #[cfg(test)]
        crate::extras::review_tests::BASE_INDEX_ROWS.with(|v| v.set(v.get() + 1));
        let m = self.vault.as_ref().and_then(|v| fs::metadata(v.join(&n.rel)).ok());
        let source: Vec<(String, props::Val)> = props::parse(&n.text).map(|(ps, _)| ps.into_iter().filter(|p| !p.key.is_empty()).map(|p| (p.key, p.val)).collect()).unwrap_or_default();
        let props = source
            .iter()
            .map(|(key, val)| {
                let val = match val {
                    props::Val::Text(s, q) => prop_value(s, *q),
                    props::Val::List(l) => Value::List(l.iter().map(|(x, q)| prop_value(x, *q)).collect()),
                    props::Val::Raw(r) => Value::Str(r.iter().skip(1).map(|l| l.trim()).collect::<Vec<_>>().join(" ")),
                };
                (key.clone(), val)
            })
            .collect();
        Row {
            rel: n.rel.clone(),
            path: rel_str(&n.rel),
            name: n.rel.file_name().unwrap_or_default().to_string_lossy().into_owned(),
            basename: n.name.clone(),
            folder: n.rel.parent().map(rel_str).unwrap_or_default(),
            ext: "md".into(),
            size: m.as_ref().map_or(n.text.len() as f64, |m| m.len() as f64),
            ctime: m.as_ref().and_then(|m| to_datetime(m.created())),
            mtime: m.as_ref().and_then(|m| to_datetime(m.modified())),
            tags: n.tags.clone(),
            links: n.links.clone(),
            embeds: md::embeds(&n.text),
            props,
            source,
        }
    }

    /// Index of all files for Bases. It is read from the whole vault only after the lists of
    /// notes and files changed. After an edit of single notes (every keystroke is one) only
    /// their rows are read anew: the rows stand as the notes do, notes first.
    pub(crate) fn base_index(&mut self) -> Rc<Index> {
        let made = self.made_from();
        if let Some((m, ix)) = &self.index_cache {
            if *m == made {
                return ix.clone();
            }
            if let Some(mut touched) = self.index_touched.take().filter(|_| (m.1, m.2) == (made.1, made.2)) {
                touched.sort();
                touched.dedup();
                let rows: Option<Vec<(usize, Row)>> = touched.iter().map(|rel| self.note_at(rel).map(|i| (i, self.note_row(&self.notes[i])))).collect();
                if let Some(rows) = rows.filter(|rows| rows.iter().all(|(i, row)| ix.rows.get(*i).is_some_and(|old| old.rel == row.rel))) {
                    let mut ix = ix.clone();
                    self.index_cache = None; // the only holder, if no view kept it: no copy is made
                    let patched = Rc::make_mut(&mut ix);
                    for (i, row) in rows {
                        patched.rows[i] = row;
                    }
                    self.index_cache = Some((made, ix.clone()));
                    self.index_touched = Some(vec![]);
                    return ix;
                }
            }
        }
        let v = self.vault.clone().unwrap_or_default();
        let meta = |rel: &Path| fs::metadata(v.join(rel)).ok();
        let mut rows: Vec<Row> = self.notes.iter().map(|n| self.note_row(n)).collect();
        for f in &self.files {
            let m = meta(f);
            rows.push(Row {
                rel: f.clone(),
                path: rel_str(f),
                name: f.file_name().unwrap_or_default().to_string_lossy().into_owned(),
                basename: f.file_stem().unwrap_or_default().to_string_lossy().into_owned(),
                folder: f.parent().map(rel_str).unwrap_or_default(),
                ext: f.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default(),
                size: m.as_ref().map_or(0.0, |m| m.len() as f64),
                ctime: m.as_ref().and_then(|m| to_datetime(m.created())),
                mtime: m.as_ref().and_then(|m| to_datetime(m.modified())),
                ..Default::default()
            });
        }
        let ix = Rc::new(Index::new(rows));
        self.index_cache = Some((made, ix.clone()));
        self.index_touched = Some(vec![]);
        ix
    }

    /// Set (or remove) one property of a note, as an edit typed into a base view. What is
    /// typed is taken as it is typed: the cell shows the property as the note spells it
    /// (`editable_text`), so what was not touched comes back unchanged, and `1` over `1.0` is a
    /// change.
    pub(crate) fn set_note_prop(&mut self, path: &Path, key: &str, value: Option<String>) {
        self.edit_note_prop(path, key, |old| Some(typed(key, old, value)));
    }

    /// One change of a base view's history, taken back or (`redo`) made again: the property
    /// gets what it was before the edit, with its type and spelling, or what the edit typed.
    /// Only where it still is what that step expects to find, the value the edit made (undo)
    /// or the one it replaced (redo). A property that was edited since keeps that edit,
    /// each one of a batch by itself.
    /// False when the property was left as it is.
    pub(crate) fn history_note_prop(&mut self, (path, key, old, new): &bases::ui::Change, redo: bool) -> bool {
        // as a note spells them: what is read from the file compares with what was typed
        let spelled = |v: Option<&props::Val>| v.map(|v| props::write(&[props::Prop { key: String::new(), val: v.clone() }]));
        self.edit_note_prop(path, key, |now| {
            let made = typed(key, old.as_ref(), new.clone());
            let (expected, to) = if redo { (old.clone(), made) } else { (made, old.clone()) };
            (spelled(now) == spelled(expected.as_ref())).then_some(to)
        })
    }

    /// One edit of one property, by the rules of `props::edit`, saved at once.
    /// False when the note stays as it is.
    fn edit_note_prop(&mut self, rel: &Path, key: &str, change: impl FnOnce(Option<&props::Val>) -> Option<Option<props::Val>>) -> bool {
        let Some(new) = self.note(rel).and_then(|n| props::edit(&n.text, key, change)) else { return false };
        // (a note that was never read takes no edit: see `set_text`)
        if self.unreadable.iter().any(|p| p == rel) {
            return false;
        }
        self.set_text(rel, new);
        self.flush();
        true
    }

    /// Carry out what a base view asked for.
    pub(crate) fn base_outs(&mut self, outs: Vec<bases::ui::Out>, base_rel: Option<&Path>, acts: &mut Vec<Act>) {
        use bases::ui::Out;
        for o in outs {
            match o {
                Out::Open(path, new_tab) => acts.push(Act::Open(path, new_tab)),
                Out::SetProp(path, key, value) => self.set_note_prop(&path, &key, value),
                Out::History(batch, redo) => {
                    let skipped: Vec<_> = batch.iter().filter(|c| !self.history_note_prop(c, redo)).cloned().collect();
                    if let Some((_, st)) = base_rel.and_then(|r| self.bases.get_mut(r)) {
                        st.passed_over(redo, &batch, &skipped);
                    }
                }
                Out::NewNote(spec) => {
                    // "folder" or "folder\u{1}property\u{1}value" (new card in a kanban column)
                    let mut parts = spec.split('\u{1}');
                    // the folder of the base itself, not what is shown of its name (`A\B` is no `A/B`)
                    let shown = parts.next().unwrap_or("");
                    let folder = base_rel.and_then(|r| r.parent()).map_or_else(|| PathBuf::from(shown), Path::to_path_buf);
                    let rel = self.unique(&folder, "Untitled", ".md");
                    let body = match (parts.next(), parts.next()) {
                        (Some(k), Some(v)) if !v.is_empty() => props::write(&[props::Prop { key: k.to_string(), val: props::Val::Text(v.to_string(), false) }]) + "\n",
                        _ => String::new(),
                    };
                    self.create(rel, &body);
                    self.focus_title = self.current();
                }
                Out::Save => {
                    // as a pending edit: held back by a conflict, and kept and tried again when the write fails
                    if let Some(rel) = base_rel.filter(|r| self.bases.contains_key(*r)) {
                        self.dirty.insert(rel.to_path_buf(), Instant::now());
                        self.flush();
                    }
                }
                Out::ExportCsv(csv) => {
                    let name = base_rel.and_then(|r| r.file_stem()).map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "export".into());
                    if let Some(f) = ask_csv(&name) {
                        self.export(&f, csv.as_bytes());
                    }
                }
            }
        }
    }

    /// Draws bases embedded in the note `rel` (code blocks and ![[File.base]]); read-only views.
    pub(crate) fn embed_base_fn<'a>(&mut self, rel: &Path, vault: &Path, p: &'a md::Pal) -> impl Fn(&mut egui::Ui, &str, Option<&str>, &mut Vec<Click>) + 'a {
        let ix = self.base_index();
        let this = ix.rel_index(rel);
        let states = self.embed_states.clone();
        let vault = vault.to_path_buf();
        let note = rel_str(rel);
        let keys = self.keys_here;
        move |ui: &mut egui::Ui, yaml: &str, view: Option<&str>, clicks: &mut Vec<Click>| {
            let mut b = bases::Base::parse(yaml);
            let key = format!("{note}\u{1}{yaml}\u{1}{}", view.unwrap_or(""));
            let mut map = states.borrow_mut();
            let fresh = !map.contains_key(&key);
            let st = map.entry(key).or_default();
            if fresh {
                if let Some(v) = view {
                    st.view = b.views.iter().position(|x| x.name == v).unwrap_or(0);
                }
            }
            bases::ui::set_vault(&vault);
            ui.push_id(("embedded-base", yaml.len(), view), |ui| {
                for o in bases::ui::show(ui, &mut b, st, &ix, this, "", p, true, keys) {
                    match o {
                        bases::ui::Out::Open(path, _) => clicks.push(Click::Open(path)),
                        bases::ui::Out::ExportCsv(csv) => clicks.push(Click::ExportCsv(csv)),
                        _ => {} // read only: neither the notes nor the base are changed from here
                    }
                }
            });
        }
    }
}

/// What a text typed into a base cell makes of the property `key`, which was `old`: `None`
/// removes it. What is typed is taken as it is typed.
fn typed(key: &str, old: Option<&props::Val>, value: Option<String>) -> Option<props::Val> {
    let v = value?;
    if !matches!(old, Some(props::Val::List(_))) && !(old.is_none() && (key == "tags" || key == "aliases")) {
        // a text in quotes stays one: `"true"` edited to false is the text "false"
        return Some(props::Val::Text(v, matches!(old, Some(props::Val::Text(_, true)))));
    }
    // a list is edited as the items of a YAML list on one line; what YAML does not
    // read as one is taken item by item between the commas
    let mut items = props::flow_items(&v).unwrap_or_else(|| v.split(',').map(|s| (s.trim().to_string(), false)).collect());
    if key == "tags" {
        items.iter_mut().for_each(|(s, _)| *s = s.trim_start_matches('#').to_string());
    }
    Some(props::Val::List(items.into_iter().filter(|(s, q)| *q || !s.is_empty()).collect()))
}
