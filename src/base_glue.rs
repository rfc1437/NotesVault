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
        "" | "null" => return Value::Null,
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

fn embeds_in(text: &str) -> Vec<String> {
    let mut out = vec![];
    let mut rest = text;
    while let Some(i) = rest.find("![[") {
        let after = &rest[i + 3..];
        let Some(e) = after.find("]]") else { break };
        out.push(after[..e].split(['|', '#']).next().unwrap_or("").to_string());
        rest = &after[e + 2..];
    }
    out
}

impl App {
    /// Index of all files for Bases (rebuilt only after notes or files changed).
    pub(crate) fn base_index(&mut self) -> Rc<Index> {
        if let Some((g, ix)) = &self.index_cache {
            if *g == self.data_gen {
                return ix.clone();
            }
        }
        let v = self.vault.clone().unwrap_or_default();
        let mut rows = vec![];
        let meta = |rel: &Path| fs::metadata(v.join(rel)).ok();
        for n in &self.notes {
            let m = meta(&n.rel);
            let props = props::parse(&n.text)
                .map(|(ps, _)| {
                    ps.into_iter()
                        .filter(|p| !p.key.is_empty())
                        .map(|p| {
                            let val = match p.val {
                                props::Val::Text(s, q) => prop_value(&s, q),
                                props::Val::List(l) => Value::List(l.iter().map(|x| prop_value(x, false)).collect()),
                                props::Val::Raw(r) => Value::Str(r.iter().skip(1).map(|l| l.trim()).collect::<Vec<_>>().join(" ")),
                            };
                            (p.key, val)
                        })
                        .collect()
                })
                .unwrap_or_default();
            rows.push(Row {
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
                embeds: embeds_in(&n.text),
                props,
            });
        }
        for f in &self.files {
            let m = meta(f);
            rows.push(Row {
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
        self.index_cache = Some((self.data_gen, ix.clone()));
        ix
    }

    /// Set (or remove) one property of a note, as an edit from a base view.
    pub(crate) fn set_note_prop(&mut self, path: &str, key: &str, value: Option<String>) {
        let rel = PathBuf::from(path);
        let Some(text) = self.note(&rel).map(|n| n.text.clone()) else { return };
        let mut ps = props::parse(&text).map(|(p, _)| p).unwrap_or_default();
        let pos = ps.iter().position(|p| p.key == key);
        match value {
            None => {
                if let Some(i) = pos {
                    ps.remove(i);
                }
            }
            Some(v) => {
                let was_list = pos.is_some_and(|i| matches!(ps[i].val, props::Val::List(_))) || key == "tags" || key == "aliases";
                let val = if was_list { props::Val::List(v.split(',').map(|s| s.trim().trim_start_matches('#').to_string()).filter(|s| !s.is_empty()).collect()) } else { props::Val::Text(v, false) };
                match pos {
                    Some(i) => ps[i].val = val,
                    None => ps.push(props::Prop { key: key.to_string(), val }),
                }
            }
        }
        let new = props::replace(&text, &ps);
        self.set_text(&rel, new);
        self.flush();
    }

    /// Carry out what a base view asked for.
    pub(crate) fn base_outs(&mut self, outs: Vec<bases::ui::Out>, base_rel: Option<&Path>, acts: &mut Vec<Act>) {
        use bases::ui::Out;
        for o in outs {
            match o {
                Out::Open(path, new_tab) => acts.push(Act::Open(PathBuf::from(path), new_tab)),
                Out::SetProp(path, key, value) => self.set_note_prop(&path, &key, value),
                Out::NewNote(spec) => {
                    // "folder" or "folder\u{1}property\u{1}value" (new card in a kanban column)
                    let mut parts = spec.split('\u{1}');
                    let folder = PathBuf::from(parts.next().unwrap_or(""));
                    let rel = self.unique(&folder, "Untitled", ".md");
                    let body = match (parts.next(), parts.next()) {
                        (Some(k), Some(v)) if !v.is_empty() => props::write(&[props::Prop { key: k.to_string(), val: props::Val::Text(v.to_string(), false) }]) + "\n",
                        _ => String::new(),
                    };
                    self.create(rel, &body);
                    self.focus_title = true;
                }
                Out::Save => {
                    if let (Some(rel), Some(v)) = (base_rel, self.vault.clone()) {
                        if let Some((b, _)) = self.bases.get(rel) {
                            let _ = fs::write(v.join(rel), b.to_text());
                        }
                    }
                }
                Out::ExportCsv(csv) => {
                    let name = base_rel.and_then(|r| r.file_stem()).map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "export".into());
                    if let Some(f) = rfd::FileDialog::new().set_file_name(format!("{name}.csv")).add_filter("CSV", &["csv"]).save_file() {
                        let _ = fs::write(f, csv);
                    }
                }
            }
        }
    }

    /// Draws bases embedded in the note `rel` (code blocks and ![[File.base]]); read-only views.
    pub(crate) fn embed_base_fn<'a>(&mut self, rel: &Path, vault: &Path, p: &'a md::Pal) -> impl Fn(&mut egui::Ui, &str, Option<&str>, &mut Vec<Click>) + 'a {
        let ix = self.base_index();
        let this = ix.path_index(&rel_str(rel));
        let states = self.embed_states.clone();
        let vault = vault.to_path_buf();
        let note = rel_str(rel);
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
                for o in bases::ui::show(ui, &mut b, st, &ix, this, "", p, true) {
                    if let bases::ui::Out::Open(path, _) = o {
                        clicks.push(Click::Link(path));
                    }
                }
            });
        }
    }
}
