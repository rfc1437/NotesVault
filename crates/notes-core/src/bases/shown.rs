//! A shown base without how it is drawn: which view, the search, the selected cells, the
//! cell being edited, and the history of the property changes made in it (`Shown`). What a
//! toolbar does to the base is an `Op`, what the keyboard does to the selected cells a `Key`;
//! what comes of either for the notes and the app is an `Out`. A frontend turns its input
//! into these and draws.
use super::expr::{self, Index, Value, display};
use super::{
    Base, Filter, Group, Results, group_yaml, list_yaml, new_view, note_key, same_prop, set_key,
    sort_yaml, view_at, ystring,
};
use crate::props::{self, Val};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use yaml_rust2::Yaml;
use yaml_rust2::yaml::Hash;

/// A cell of a table: (row, column).
pub type At = (usize, usize);

/// One edit of a cell, as undo and redo keep it: the note, the property, what the property
/// was before (`None`: it was not there; its type and spelling otherwise), and the text the
/// edit set (`None`: it removed the property). Undo puts the old value back as it was; redo
/// makes the edit again. Each only where the property still is what the edit, or its undo,
/// left there (`Out::History`).
pub type Change = (PathBuf, String, Option<Val>, Option<String>);

/// The layouts a view can have, as the file names them, and as they are called.
pub const LAYOUTS: [(&str, &str); 5] = [
    ("table", "Table"),
    ("cards", "Cards"),
    ("list", "List"),
    ("kanban", "Kanban"),
    ("map", "Map"),
];

/// What a shown base asks for.
pub enum Out {
    /// the file to open, by its path as the system has it (`Row::rel`)
    Open(PathBuf, bool),
    /// note, property, new value as typed (None removes it)
    SetProp(PathBuf, String, Option<String>),
    /// a batch of the history to take back (`true`: to make again), each change where the
    /// property still is what the step before left there: an edit made to it since, here or
    /// anywhere else, stays (`Vault::history_prop`). What was not done is told to
    /// `Shown::passed_over`.
    History(Vec<Change>, bool),
    /// a new note: "folder", or "folder\u{1}property\u{1}value" (a new card in a kanban column)
    NewNote(String),
    /// the base definition changed and must be written back
    Save,
    ExportCsv(String),
}

/// The state of a shown base that is not stored in its file.
#[derive(Default)]
pub struct Shown {
    pub view: usize,
    pub search: Option<String>,
    /// the labels of the groups that are folded
    pub collapsed: HashSet<String>,
    /// the cell being edited: (note, property, text). It is bound to the note and the
    /// property, not to a place in the table: rows and columns come and go while it is open.
    /// A note is meant by the path of its file as the system has it, here and below: what is
    /// shown of a path (`Row::path`) can be the same for two files (`A\B.md` and `A/B.md`,
    /// names that are no UTF-8).
    pub edit: Option<(PathBuf, String, String)>,
    /// label of the group the editor is shown in (a note can stand in several groups)
    pub edit_group: String,
    /// the text the editor was opened with
    pub edit_from: String,
    /// what was typed into a cell that left the view before it was committed: (note,
    /// property, text). Kept in sight until it is dismissed.
    pub draft: Option<(PathBuf, String, String)>,
    /// this base is shown where the keyboard does not work now (another pane, a tab behind
    /// the active one): set by the frontend for what it draws
    pub no_keys: bool,
    /// the formula being added: name, source
    pub new_formula: Option<(String, String)>,
    /// filter being edited: [all views, this view] (`cond::editable`)
    pub filter_buf: [Option<Filter>; 2],
    /// selected cells: group, anchor (row, column), cursor (row, column)
    pub sel: Option<(usize, At, At)>,
    /// what `sel` stands on: label of the group, (note path, column) of anchor and cursor.
    /// The places in `sel` are found again from these when the table changes (`reconcile`).
    pub sel_ids: Option<(String, [(PathBuf, String); 2])>,
    /// property changes made in the table, for undo / redo
    pub undo: Vec<Vec<Change>>,
    pub redo: Vec<Vec<Change>>,
    /// new custom summary: column, name, formula
    pub new_summary: Option<(String, String, String)>,
    /// where a map view stands
    pub map: Option<super::map::MapState>,
}

/// A change of a shown base (`Shown::apply`). All but the first change the definition of
/// the base, in the view that is shown where they are about a view.
#[derive(Clone, Debug)]
pub enum Op {
    /// Show another view.
    Show(usize),
    /// A new view of this layout (`LAYOUTS`), named after it, with the properties of the
    /// one shown. It is shown.
    AddView(String),
    RenameView(String),
    /// Delete the view, where it is not the only one. The first one is shown.
    DeleteView,
    /// Move a view to another place among the views. The view that is shown stays shown.
    MoveView {
        from: usize,
        to: usize,
    },
    Layout(String),
    /// A setting of the view that is a text (`rowHeight`, `markers`, `image`, …), or none.
    Opt {
        key: String,
        value: Option<String>,
    },
    CardSize(f32),
    ImageRatio(f32),
    /// The most rows shown; 0 for all.
    Limit(usize),
    /// Sort by this property alone.
    SortBy {
        prop: String,
        desc: bool,
    },
    /// Sort by this property alone: upwards, and downwards where it is sorted upwards by it.
    ToggleSort(String),
    /// Sort by this property too, after the others.
    AddSort(String),
    /// Turn the direction of one of the sorts around.
    FlipSort(usize),
    RemoveSort(usize),
    /// Group by this property, or not at all.
    Group(Option<String>),
    /// Turn the order of the groups around. An order made by hand is given up.
    FlipGroup,
    /// Of the groups as they are shown (`labels`), one takes the place of another.
    MoveGroup {
        labels: Vec<String>,
        from: usize,
        to: usize,
    },
    /// Give up the order of the groups made by hand.
    ResetGroups,
    /// Set the filter of all views or of this one, or take it away.
    Filter {
        all_views: bool,
        filter: Option<Filter>,
    },
    /// Show a property, after the others.
    ShowProp(String),
    /// Hide the property at this place among the shown ones.
    HideProp(usize),
    /// Hide the columns of this property.
    HideColumn(String),
    /// Of the shown properties, one changes places with another.
    MoveProp {
        from: usize,
        to: usize,
    },
    /// What a property is called in this base (`displayName`), or its own name again.
    Label {
        prop: String,
        name: Option<String>,
    },
    /// How wide the column of a property is (`columnSize`), or as wide as any.
    Width {
        prop: String,
        width: Option<f32>,
    },
    /// The summary under a column (`SUMMARIES`, or one of the base's own), or none.
    Summary {
        prop: String,
        name: Option<String>,
    },
    /// A summary of the base's own (a formula over `values`), put under a column.
    NewSummary {
        prop: String,
        name: String,
        formula: String,
    },
    /// A formula of the base. It is shown as a property.
    Formula {
        name: String,
        source: String,
    },
}

/// What the keyboard does to the selected cells of a table (`Shown::keys`).
#[derive(Clone, Debug, PartialEq)]
pub enum Key {
    /// Move the cursor by so many rows and columns, no further than the table goes.
    /// `extend`: the selection reaches from where it began to the cursor.
    Move {
        rows: isize,
        cols: isize,
        extend: bool,
    },
    /// To the next cell, or (`back`) the one before, row after row.
    Next {
        back: bool,
    },
    /// Select all cells, the row of the cursor, its column.
    All,
    Row,
    Column,
    /// Select nothing.
    Leave,
    /// Tick or untick a checkbox, edit any other cell of a note, open the file of a name.
    Enter,
    /// Remove the properties of the selected cells.
    Clear,
    Copy,
    /// Text from the clipboard: lines are rows, tabs columns, from the top left of the selection.
    Paste(String),
    Undo {
        redo: bool,
    },
}

/// One group of a table as it is shown: where the selection and the keys work.
#[derive(Clone, Copy)]
pub struct Cells<'a> {
    /// the place of the group among the groups
    pub gi: usize,
    pub group: &'a Group,
    pub cols: &'a [String],
    pub ix: &'a Index,
    /// shown inside a note: nothing is edited
    pub embedded: bool,
}

impl Cells<'_> {
    fn row(&self, r: usize) -> &expr::Row {
        &self.ix.rows[self.group.rows[r].row]
    }
    /// The property the cell edits (`cell_key`).
    pub fn key(&self, (r, ci): At) -> Option<String> {
        cell_key(self.row(r), &self.cols[ci], self.embedded)
    }
    /// The text of the cell as it is edited and copied (`editable_text`).
    pub fn text(&self, (r, ci): At, key: Option<&str>) -> String {
        editable_text(self.row(r), key, &self.group.rows[r].cells[ci], self.ix)
    }
}

/// The property of a note as its front matter has it. Looked at where it is: only an undo
/// record takes a copy.
fn source_of<'a>(row: &'a expr::Row, key: &str) -> Option<&'a Val> {
    row.source.iter().find(|(k, _)| k == key).map(|(_, v)| v)
}

/// The property a cell edits: of notes only, and none that the editor has no form for.
pub fn cell_key(row: &expr::Row, col: &str, embedded: bool) -> Option<String> {
    let key = if row.ext == "md" && !embedded {
        note_key(col)?
    } else {
        return None;
    };
    (!matches!(source_of(row, &key), Some(Val::Raw(_)))).then_some(key)
}

/// The text a cell is edited as, copied as, and compared with what is typed or pasted. For
/// a property of a note that is the property as the note spells it (`1.0`, not 1; a time
/// with its seconds): an editor that is left untouched then changes nothing, and what is
/// typed differently is a change, also where it shows the same. Other cells have only their
/// value to show.
pub fn editable_text(row: &expr::Row, key: Option<&str>, v: &Value, ix: &Index) -> String {
    match key.and_then(|k| source_of(row, k)) {
        Some(Val::List(items)) => items
            .iter()
            .map(|(s, q)| props::flow_item(s, *q))
            .collect::<Vec<_>>()
            .join(", "),
        Some(Val::Text(s, _)) => s.clone(),
        _ => edit_text(v, ix),
    }
}

/// Text for editing a value (lists comma-separated, links in brackets).
pub fn edit_text(v: &Value, ix: &Index) -> String {
    match v {
        Value::List(l) => l.iter().map(list_item).collect::<Vec<_>>().join(", "),
        Value::Link(t, _) => format!("[[{t}]]"),
        Value::Null => String::new(),
        _ => display(ix, v),
    }
}

/// An item of a list as it is edited: as YAML writes it in a list on one line, so that a
/// comma inside it, an empty text and a text like "7" or "true" come back as what they are.
/// It needs no index: saving a cell must not read the vault again.
pub fn list_item(v: &Value) -> String {
    match v {
        Value::Str(s) => {
            let t = s.trim();
            let other = ["true", "false", "null"]
                .iter()
                .any(|w| t.eq_ignore_ascii_case(w))
                || t == "~"
                || t.parse::<f64>().is_ok()
                || expr::parse_date(t).is_some();
            props::flow_item(s, other)
        }
        Value::Link(t, d) => props::flow_item(
            &format!(
                "[[{t}{}]]",
                d.as_ref().map(|d| format!("|{d}")).unwrap_or_default()
            ),
            true,
        ),
        Value::Null => "null".into(),
        Value::Bool(b) => b.to_string(),
        // Written from the value: `1.0` shows as 1, and a time without seconds without its
        // "T". An item that is not edited keeps its spelling all the same (`Vault::set_prop`).
        Value::Num(n) => n.to_string(),
        Value::Date(d, true) if d.second() != 0 => d.to_string(),
        Value::Date(d, time) => expr::fmt_date(d, *time),
        Value::Dur(s) => expr::fmt_dur(s),
        Value::List(_) | Value::File(_) | Value::Obj(_) => String::new(), // no item of a property is one
    }
}

/// The summaries of a view as its YAML has them, or none.
fn summaries_yaml(sums: &[(String, String)]) -> Option<Yaml> {
    (!sums.is_empty())
        .then(|| Yaml::Hash(sums.iter().map(|(k, v)| (ystring(k), ystring(v))).collect()))
}

/// The mapping at `key` of `h`, made where there is none (or something else).
fn hash_at<'a>(h: &'a mut Hash, key: &str) -> &'a mut Hash {
    let e = h
        .entry(ystring(key))
        .or_insert_with(|| Yaml::Hash(Hash::new()));
    if !matches!(e, Yaml::Hash(_)) {
        *e = Yaml::Hash(Hash::new());
    }
    match e {
        Yaml::Hash(m) => m,
        _ => unreachable!(),
    }
}

impl Shown {
    /// Make the change. True when the definition of the base changed: it is to be written
    /// back (`Out::Save`).
    pub fn apply(&mut self, base: &mut Base, op: Op) -> bool {
        let vi = self.view.min(base.views.len().saturating_sub(1));
        let Some(view) = base.views.get(vi).cloned() else {
            return false;
        };
        let set = |base: &mut Base, key: &str, v: Option<Yaml>| {
            base.edit_view(vi, |h| set_key(h, key, v))
        };
        match op {
            Op::Show(i) => {
                self.view = i;
                self.filter_buf = Default::default();
                return false;
            }
            Op::AddView(kind) => {
                let label = LAYOUTS
                    .iter()
                    .find(|l| l.0 == kind)
                    .map_or(kind.as_str(), |l| l.1);
                let name = (1..)
                    .map(|n| {
                        if n == 1 {
                            label.to_string()
                        } else {
                            format!("{label} {n}")
                        }
                    })
                    .find(|n| !base.views.iter().any(|v| v.name == *n))
                    .unwrap_or_default();
                base.edit(|h| {
                    if let Some(Yaml::Array(vs)) = h.get_mut(&ystring("views")) {
                        vs.push(new_view(&kind, &name, &view.order));
                    } else {
                        h.insert(
                            ystring("views"),
                            Yaml::Array(vec![
                                new_view("table", "Table", &view.order),
                                new_view(&kind, &name, &view.order),
                            ]),
                        );
                    }
                });
                self.view = base.views.len() - 1;
            }
            Op::RenameView(name) => set(base, "name", Some(ystring(&name))),
            Op::DeleteView => {
                if base.views.len() < 2 {
                    return false;
                }
                base.edit(|h| {
                    if let Some(Yaml::Array(vs)) = h.get_mut(&ystring("views"))
                        && let Some(at) = view_at(vs, vi)
                    {
                        vs.remove(at);
                    }
                });
                self.view = 0;
                self.filter_buf = Default::default();
            }
            Op::MoveView { from, to } => {
                if from == to || from.max(to) >= base.views.len() {
                    return false;
                }
                base.edit(|h| {
                    if let Some(Yaml::Array(vs)) = h.get_mut(&ystring("views"))
                        && let Some(at) = view_at(vs, from)
                    {
                        let v = vs.remove(at);
                        // before the view that stands there now; after the last one, where it is none
                        let at = view_at(vs, to)
                            .unwrap_or_else(|| view_at(vs, to - 1).map_or(vs.len(), |i| i + 1));
                        vs.insert(at, v);
                    }
                });
                self.view = match vi {
                    v if v == from => to,
                    v if from < v && v <= to => v - 1,
                    v if to <= v && v < from => v + 1,
                    v => v,
                };
            }
            Op::Layout(kind) => set(base, "type", Some(ystring(&kind))),
            Op::Opt { key, value } => {
                set(base, &key, value.as_deref().map(ystring));
                if matches!(
                    key.as_str(),
                    "center" | "defaultZoom" | "mapHeight" | "mapTiles"
                ) {
                    self.map = None; // the map opens again as the view says
                }
            }
            Op::CardSize(size) => set(base, "cardSize", Some(Yaml::Integer(size as i64))),
            Op::ImageRatio(ratio) => set(
                base,
                "imageAspectRatio",
                Some(Yaml::Real(format!("{ratio:.2}"))),
            ),
            Op::Limit(n) => set(base, "limit", (n > 0).then_some(Yaml::Integer(n as i64))),
            Op::SortBy { prop, desc } => set(base, "sort", sort_yaml(&[(prop, desc)])),
            Op::ToggleSort(prop) => {
                let desc = view.sort.first().is_some_and(|(p, d)| *p == prop && !d);
                set(base, "sort", sort_yaml(&[(prop, desc)]));
            }
            Op::AddSort(prop) => {
                let mut s = view.sort;
                s.push((prop, false));
                set(base, "sort", sort_yaml(&s));
            }
            Op::FlipSort(i) => {
                let mut s = view.sort;
                let Some(one) = s.get_mut(i) else {
                    return false;
                };
                one.1 = !one.1;
                set(base, "sort", sort_yaml(&s));
            }
            Op::RemoveSort(i) => {
                let mut s = view.sort;
                if i >= s.len() {
                    return false;
                }
                s.remove(i);
                set(base, "sort", sort_yaml(&s));
            }
            Op::Group(prop) => set(base, "groupBy", group_yaml(&prop.map(|p| (p, false)))),
            Op::FlipGroup => {
                let Some((prop, desc)) = view.group else {
                    return false;
                };
                set(base, "groupBy", group_yaml(&Some((prop, !desc))));
                set(base, "groupOrder", None);
            }
            Op::MoveGroup {
                mut labels,
                from,
                to,
            } => {
                if from.max(to) >= labels.len() {
                    return false;
                }
                labels.swap(from, to);
                let order: Vec<String> = labels
                    .into_iter()
                    .map(|l| if l.is_empty() { "null".into() } else { l })
                    .collect();
                set(base, "groupOrder", list_yaml(&order));
            }
            Op::ResetGroups => set(base, "groupOrder", None),
            Op::Filter { all_views, filter } => {
                let y = filter.map(|f| f.to_yaml());
                if all_views {
                    base.edit(|h| set_key(h, "filters", y))
                } else {
                    set(base, "filters", y)
                }
            }
            Op::ShowProp(prop) => {
                let mut o = view.order;
                o.push(prop);
                set(base, "order", list_yaml(&o));
            }
            Op::HideProp(i) => {
                let mut o = view.order;
                if i >= o.len() {
                    return false;
                }
                o.remove(i);
                set(base, "order", list_yaml(&o));
            }
            Op::HideColumn(prop) => {
                let o: Vec<String> = view.order.into_iter().filter(|x| *x != prop).collect();
                set(base, "order", list_yaml(&o));
            }
            Op::MoveProp { from, to } => {
                let mut o = view.order;
                if from.max(to) >= o.len() {
                    return false;
                }
                o.swap(from, to);
                set(base, "order", list_yaml(&o));
            }
            Op::Label { prop, name } => base.edit(|h| {
                let props = hash_at(h, "properties");
                // under the name the base has the property by, with `note.` or without
                let key = props
                    .keys()
                    .find(|k| k.as_str().is_some_and(|k| same_prop(k, &prop)))
                    .cloned()
                    .unwrap_or_else(|| ystring(&prop));
                let of = hash_at(props, key.as_str().unwrap_or(&prop));
                set_key(of, "displayName", name.as_deref().map(ystring));
                if of.is_empty() {
                    props.remove(&key);
                }
                if props.is_empty() {
                    h.remove(&ystring("properties"));
                }
            }),
            Op::Width { prop, width } => base.edit_view(vi, |h| {
                let sizes = hash_at(h, "columnSize");
                // under the name the file has the property by; a new one of a note as `note.…`
                let had: Vec<Yaml> = sizes
                    .keys()
                    .filter(|k| k.as_str().is_some_and(|k| same_prop(k, &prop)))
                    .cloned()
                    .collect();
                match width.map(|w| Yaml::Integer(w.round() as i64)) {
                    Some(w) => {
                        let key = had.into_iter().next().unwrap_or_else(|| {
                            ystring(&note_key(&prop).map_or(prop.clone(), |k| format!("note.{k}")))
                        });
                        sizes.insert(key, w);
                    }
                    None => had.iter().for_each(|k| {
                        sizes.remove(k);
                    }),
                }
                if sizes.is_empty() {
                    h.remove(&ystring("columnSize"));
                }
            }),
            Op::Summary { prop, name } => {
                let mut sums: Vec<(String, String)> = view
                    .summaries
                    .into_iter()
                    .filter(|(k, _)| *k != prop)
                    .collect();
                sums.extend(name.map(|n| (prop, n)));
                set(base, "summaries", summaries_yaml(&sums));
            }
            Op::NewSummary {
                prop,
                name,
                formula,
            } => {
                base.edit(|h| {
                    hash_at(h, "summaries").insert(ystring(&name), ystring(&formula));
                });
                let mut sums: Vec<(String, String)> = view
                    .summaries
                    .into_iter()
                    .filter(|(k, _)| *k != prop)
                    .collect();
                sums.push((prop, name));
                set(base, "summaries", summaries_yaml(&sums));
            }
            Op::Formula { name, source } => {
                base.edit(|h| {
                    hash_at(h, "formulas").insert(ystring(&name), ystring(&source));
                });
                let mut o = view.order;
                o.push(format!("formula.{name}"));
                set(base, "order", list_yaml(&o));
            }
        }
        true
    }

    /// Fold the group of this label, or unfold it.
    pub fn fold(&mut self, label: &str) {
        if !self.collapsed.remove(label) {
            self.collapsed.insert(label.to_string());
        }
    }

    /// Notes or folders were renamed or moved (`remap`: old path -> new path): what is held
    /// of a note (undo and redo, the open editor, a draft, the selection) goes with it.
    pub fn moved(&mut self, remap: &dyn Fn(&Path) -> Option<PathBuf>) {
        let mv = |p: &mut PathBuf| {
            if let Some(n) = remap(p) {
                *p = n;
            }
        };
        self.undo
            .iter_mut()
            .chain(&mut self.redo)
            .flatten()
            .for_each(|c| mv(&mut c.0));
        self.edit
            .iter_mut()
            .chain(&mut self.draft)
            .for_each(|e| mv(&mut e.0));
        self.sel_ids
            .iter_mut()
            .flat_map(|(_, ids)| ids)
            .for_each(|id| mv(&mut id.0));
    }

    /// Of `batch`, a step of the history that was asked for (`Out::History`), the changes
    /// `skipped` were not made: the property was edited since. They leave the stack the
    /// batch went to, so that no later step writes over that edit; what was made stays to
    /// be made again (after an undo) or taken back (after a redo).
    pub fn passed_over(&mut self, redo: bool, batch: &[Change], skipped: &[Change]) {
        let stack = if redo { &mut self.undo } else { &mut self.redo };
        let Some(i) = stack
            .iter()
            .rposition(|b| b == batch)
            .filter(|_| !skipped.is_empty())
        else {
            return;
        };
        stack[i].retain(|c| !skipped.contains(c));
        if stack[i].is_empty() {
            stack.remove(i);
        }
    }

    /// Notes are gone (deleted, in the trash): a note that stands at such a path from now on
    /// is another one. No undo or redo reaches it, no editor opened on the old note writes
    /// into it (what was typed is kept as a draft), and the selection does not pass to it.
    pub fn gone(&mut self, gone: &dyn Fn(&Path) -> bool) {
        for h in [&mut self.undo, &mut self.redo] {
            h.iter_mut().for_each(|batch| batch.retain(|c| !gone(&c.0)));
            h.retain(|batch| !batch.is_empty());
        }
        if self.edit.as_ref().is_some_and(|e| gone(&e.0)) {
            self.keep_draft();
        }
        if self.sel.is_some()
            && self
                .sel_ids
                .as_ref()
                .is_none_or(|(_, ids)| ids.iter().any(|id| gone(&id.0)))
        {
            (self.sel, self.sel_ids) = (None, None);
        }
    }

    /// Close the editor without a change to any note: what was typed into it is kept as a draft.
    fn keep_draft(&mut self) {
        self.draft = self
            .edit
            .take()
            .filter(|(_, _, text)| *text != self.edit_from)
            .or(self.draft.take());
    }

    /// The view `res` was made of is about to be shown: an editor whose cell is no longer
    /// there (the note left the view or the group, the column was hidden, the group folded,
    /// another layout) is closed without a change to any note. What was typed is kept as a draft.
    pub fn settle(&mut self, base: &Base, res: &Results, ix: &Index, embedded: bool) {
        let Some((path, key, _)) = &self.edit else {
            return;
        };
        let is_table = !base
            .views
            .get(self.view)
            .is_some_and(|v| matches!(v.kind.as_str(), "cards" | "list" | "map" | "kanban"));
        let shown = |g: &Group| {
            g.label == self.edit_group
                && !(g.key.is_some() && self.collapsed.contains(&g.label))
                && g.rows.iter().any(|r| {
                    let row = &ix.rows[r.row];
                    row.rel == *path
                        && res
                            .cols
                            .iter()
                            .any(|c| cell_key(row, c, embedded).as_ref() == Some(key))
                })
        };
        if !is_table || !res.groups.iter().any(shown) {
            self.keep_draft();
        }
    }

    /// Select cells of a group, remembering which notes and columns they are.
    pub fn select(&mut self, cells: &Cells, a: At, c: At) {
        let id = |(r, ci): At| (cells.row(r).rel.clone(), cells.cols[ci].clone());
        self.sel_ids = Some((cells.group.label.clone(), [id(a), id(c)]));
        self.sel = Some((cells.gi, a, c));
    }

    /// The selection follows its cells when rows, columns or groups came or went: it stands on
    /// the same notes and columns as before, and is dropped when one of them is no longer shown.
    /// It never slides onto another note that took the place.
    pub fn reconcile(&mut self, res: &Results, ix: &Index) {
        let Some((gi, a, c)) = self.sel else { return };
        let id = |g: &Group, (r, ci): At| {
            Some((
                ix.rows[g.rows.get(r)?.row].rel.as_path(),
                res.cols.get(ci)?.as_str(),
            ))
        };
        let here = res.groups.get(gi);
        let Some((label, ids)) = &self.sel_ids else {
            // set without its cells: it is bound to the ones it stands on
            match here.and_then(|g| {
                Some((
                    g.label.clone(),
                    [id(g, a)?, id(g, c)?].map(|(p, c)| (p.to_path_buf(), c.to_string())),
                ))
            }) {
                Some(ids) => self.sel_ids = Some(ids),
                None => self.sel = None,
            }
            return;
        };
        let same =
            |g: &Group, at, i: usize| id(g, at) == Some((ids[i].0.as_path(), ids[i].1.as_str()));
        if here.is_some_and(|g| g.label == *label && same(g, a, 0) && same(g, c, 1)) {
            return;
        }
        let found = res
            .groups
            .iter()
            .enumerate()
            .find(|(_, g)| g.label == *label)
            .and_then(|(gi, g)| {
                let at = |(path, col): &(PathBuf, String)| {
                    Some((
                        g.rows.iter().position(|r| ix.rows[r.row].rel == *path)?,
                        res.cols.iter().position(|c| c == col)?,
                    ))
                };
                Some((gi, at(&ids[0])?, at(&ids[1])?))
            });
        self.sel = found;
        if found.is_none() {
            self.sel_ids = None;
        }
    }

    /// Whether the selection is in these cells. Where its cells are gone (the table shrank)
    /// nothing is selected any more: no key may reach whatever is there now.
    pub fn selected_in(&mut self, cells: &Cells) -> bool {
        let Some((sg, a, c)) = self.sel else {
            return false;
        };
        if sg != cells.gi {
            return false;
        }
        if [a, c]
            .iter()
            .any(|p| p.0 >= cells.group.rows.len() || p.1 >= cells.cols.len())
        {
            (self.sel, self.sel_ids) = (None, None);
            return false;
        }
        true
    }

    /// Undo (`redo`: make again) the last change made in the table. The batch goes to the other
    /// stack; what of it is then not done leaves that one again (`passed_over`).
    pub fn undo_redo(&mut self, redo: bool, out: &mut Vec<Out>) {
        let Some(batch) = (if redo {
            self.redo.pop()
        } else {
            self.undo.pop()
        }) else {
            return;
        };
        out.push(Out::History(batch.clone(), redo));
        if redo {
            self.undo.push(batch)
        } else {
            self.redo.push(batch)
        }
    }

    /// Ask for the changes, as one step of the history.
    fn change(&mut self, changes: Vec<Change>, out: &mut Vec<Out>) {
        if changes.is_empty() {
            return;
        }
        for (path, key, _, new) in &changes {
            out.push(Out::SetProp(path.clone(), key.clone(), new.clone()));
        }
        self.undo.push(changes);
        self.redo.clear();
    }

    /// Open the editor on a cell, where it edits a property of a note.
    pub fn open_editor(&mut self, cells: &Cells, at: At) {
        let Some(key) = cells.key(at) else { return };
        let text = cells.text(at, Some(&key));
        self.edit_from = text.clone();
        self.edit = Some((cells.row(at.0).rel.clone(), key, text));
        self.edit_group = cells.group.label.clone();
    }

    /// Whether the editor that is open is the one of this property of the note of this row,
    /// in this group.
    pub fn edits(&self, cells: &Cells, r: usize, key: &str) -> bool {
        self.edit
            .as_ref()
            .is_some_and(|(path, k, _)| *path == cells.row(r).rel && k == key)
            && self.edit_group == cells.group.label
    }

    /// The editor, shown in the cell `at`, is left: what was typed is set where it differs
    /// from what the cell had.
    pub fn commit(&mut self, cells: &Cells, at: At, out: &mut Vec<Out>) {
        let Some((path, key, text)) = self.edit.take() else {
            return;
        };
        let new = Some(text.trim().to_string()).filter(|s| !s.is_empty());
        let old = Some(cells.text(at, Some(&key))).filter(|s| !s.is_empty());
        if new != old {
            let was = source_of(cells.row(at.0), &key).cloned();
            self.change(vec![(path, key, was, new)], out);
        }
    }

    /// Tick the checkbox in the cell `at`, or untick it. The cell is selected, so that undo
    /// has a table to go to.
    pub fn check(&mut self, cells: &Cells, at: At, out: &mut Vec<Out>) {
        let (Value::Bool(b), Some(key)) = (&cells.group.rows[at.0].cells[at.1], cells.key(at))
        else {
            return;
        };
        let row = cells.row(at.0);
        self.change(
            vec![(
                row.rel.clone(),
                key.clone(),
                source_of(row, &key).cloned(),
                Some((!b).to_string()),
            )],
            out,
        );
        self.select(cells, at, at);
    }

    /// The selected cells as text: tabs between the columns, a line for each row.
    fn copied(cells: &Cells, a: At, c: At) -> String {
        let ((r0, c0), (r1, c1)) = corners(a, c);
        let line = |r: usize| {
            (c0..=c1)
                .map(|ci| {
                    if cells.cols[ci] == "file.name" {
                        cells.row(r).basename.clone()
                    } else {
                        cells.text((r, ci), cells.key((r, ci)).as_deref())
                    }
                })
                .collect::<Vec<_>>()
                .join("\t")
        };
        (r0..=r1).map(line).collect::<Vec<_>>().join("\n")
    }

    /// Keyboard work on the selected cells, which are in `cells` (`selected_in`): move,
    /// extend, copy, paste, clear, edit, undo. The text that was copied, if any was.
    pub fn keys(&mut self, cells: &Cells, keys: Vec<Key>, out: &mut Vec<Out>) -> Option<String> {
        if !self.selected_in(cells) {
            return None;
        }
        let (_, mut a, mut c) = self.sel?;
        let (g, cols, ix) = (cells.group, cells.cols, cells.ix);
        let (nr, nc) = (g.rows.len() as isize, cols.len() as isize);
        // what the property of a cell is now, for undo
        let before = |r: usize, key: &str| source_of(cells.row(r), key).cloned();
        let mut copied = None;
        for key in keys {
            match key {
                Key::Copy => copied = Some(Self::copied(cells, a, c)),
                Key::Paste(t) => {
                    let ((r0, c0), _) = corners(a, c);
                    let mut changes = vec![];
                    for (i, line) in t.trim_end_matches('\n').split('\n').enumerate() {
                        for (j, val) in line.split('\t').enumerate() {
                            let at = (r0 + i, c0 + j);
                            if at.0 >= g.rows.len() || at.1 >= cols.len() {
                                continue;
                            }
                            if let Some(key) = cells.key(at) {
                                let old =
                                    Some(cells.text(at, Some(&key))).filter(|s| !s.is_empty());
                                let new = Some(val.trim().to_string()).filter(|s| !s.is_empty());
                                if old != new {
                                    let was = before(at.0, &key);
                                    changes.push((cells.row(at.0).rel.clone(), key, was, new));
                                }
                            }
                        }
                    }
                    self.change(changes, out);
                }
                Key::Move { rows, cols, extend } => {
                    c = (
                        ((c.0 as isize).saturating_add(rows).clamp(0, nr - 1)) as usize,
                        ((c.1 as isize).saturating_add(cols).clamp(0, nc - 1)) as usize,
                    );
                    if !extend {
                        a = c;
                    }
                }
                Key::Next { back } => {
                    let i = (c.0 as isize * nc + c.1 as isize + if back { -1 } else { 1 })
                        .clamp(0, nr * nc - 1);
                    c = ((i / nc) as usize, (i % nc) as usize);
                    a = c;
                }
                Key::Leave => {
                    self.sel = None;
                    return copied;
                }
                Key::Enter => match (&g.rows[c.0].cells[c.1], cells.key(c)) {
                    (Value::Bool(b), Some(k)) => {
                        let was = before(c.0, &k);
                        self.change(
                            vec![(cells.row(c.0).rel.clone(), k, was, Some((!b).to_string()))],
                            out,
                        )
                    }
                    (_, Some(_)) => self.open_editor(cells, c),
                    _ if cols[c.1] == "file.name" => {
                        out.push(Out::Open(ix.rows[g.rows[c.0].row].rel.clone(), false))
                    }
                    _ => {}
                },
                Key::Clear => {
                    let ((r0, c0), (r1, c1)) = corners(a, c);
                    let mut changes = vec![];
                    for r in r0..=r1 {
                        for ci in c0..=c1 {
                            if let Some(k) = cells.key((r, ci)) {
                                // whatever is there goes, also an empty list or text
                                let old = before(r, &k);
                                if old.is_some() {
                                    changes.push((cells.row(r).rel.clone(), k, old, None));
                                }
                            }
                        }
                    }
                    self.change(changes, out);
                }
                Key::All => {
                    a = (0, 0);
                    c = ((nr - 1) as usize, (nc - 1) as usize);
                }
                Key::Row => {
                    a = (c.0, 0);
                    c = (c.0, (nc - 1) as usize);
                }
                Key::Column => {
                    a = (0, c.1);
                    c = ((nr - 1) as usize, c.1);
                }
                Key::Undo { redo } => self.undo_redo(redo, out),
            }
        }
        if self.sel.is_some() && self.sel != Some((cells.gi, a, c)) {
            self.select(cells, a, c);
        }
        copied
    }
}

/// The left top and the right bottom of the cells between `a` and `c`.
pub fn corners(a: At, c: At) -> (At, At) {
    ((a.0.min(c.0), a.1.min(c.1)), (a.0.max(c.0), a.1.max(c.1)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bases::run;

    fn note(n: &str, props: &[(&str, &str)]) -> expr::Row {
        let source: Vec<(String, Val)> = props
            .iter()
            .map(|(k, v)| {
                (
                    k.to_string(),
                    props::parse(&format!("---\n{k}: {v}\n---\n"))
                        .unwrap()
                        .0
                        .remove(0)
                        .val,
                )
            })
            .collect();
        let shown = source
            .iter()
            .map(|(k, v)| {
                let value = match v {
                    Val::Text(s, q) => crate::bases::prop_value(s, *q),
                    Val::List(items) => Value::List(
                        items
                            .iter()
                            .map(|(s, q)| crate::bases::prop_value(s, *q))
                            .collect(),
                    ),
                    Val::Raw(_) => Value::Null,
                };
                (k.clone(), value)
            })
            .collect();
        expr::Row {
            rel: format!("{n}.md").into(),
            path: format!("{n}.md"),
            name: format!("{n}.md"),
            basename: n.into(),
            ext: "md".into(),
            props: shown,
            source,
            ..Default::default()
        }
    }

    const SAMPLE: &str = "# kept as it is read, until something changes it\nfilters:\n  and:\n    - file.hasTag(\"book\")\nformulas:\n  ppp: \"price / pages\"\nproperties:\n  status:\n    displayName: Status\nviews:\n  - type: table\n    name: Books\n    order:\n      - file.name\n      - status\n    sort:\n      - property: price\n        direction: DESC\n    columnSize:\n      note.status: 120\n    unknownToUs: [1, 2]\n  - soon\n  - type: cards\n    name: Gallery\n    image: note.cover\n";

    /// Each operation of the toolbar, by what the base is after it and by what is written:
    /// the same again when it is read back, and all that the operation was not about as it was.
    #[test]
    fn each_operation_changes_its_part_of_the_file_and_no_other() {
        let on = |view: usize, op: Op| -> (Base, Shown, Hash) {
            let (mut b, mut st) = (
                Base::parse(SAMPLE),
                Shown {
                    view,
                    ..Default::default()
                },
            );
            assert!(st.apply(&mut b, op.clone()), "{op:?}");
            let again = Base::parse(&b.to_text());
            assert_eq!(
                (again.doc.clone(), again.errors()),
                (b.doc.clone(), b.errors()),
                "{op:?}: read back as written"
            );
            let before = Base::parse(SAMPLE);
            // of the top of the file, and of each view, only the keys the operation names differ
            let diff = |a: &Hash, b: &Hash| -> Vec<String> {
                a.keys()
                    .chain(b.keys())
                    .filter(|k| a.get(k) != b.get(k))
                    .filter_map(|k| k.as_str().map(str::to_string))
                    .collect::<HashSet<_>>()
                    .into_iter()
                    .collect()
            };
            let mut changed = Hash::new();
            let (h0, h1) = (before.doc.as_hash().unwrap(), b.doc.as_hash().unwrap());
            for k in diff(h0, h1).into_iter().filter(|k| k != "views") {
                changed.insert(
                    ystring(&k),
                    h1.get(&ystring(&k)).cloned().unwrap_or(Yaml::BadValue),
                );
            }
            if before.views.len() == b.views.len() {
                for (i, (v0, v1)) in before.views.iter().zip(&b.views).enumerate() {
                    for k in diff(&v0.raw, &v1.raw) {
                        changed.insert(
                            ystring(&format!("{i}.{k}")),
                            v1.raw.get(&ystring(&k)).cloned().unwrap_or(Yaml::BadValue),
                        );
                    }
                }
                assert_eq!(
                    b.doc["views"][1].as_str(),
                    Some("soon"),
                    "{op:?}: what is no view stays where it was"
                );
            }
            (b, st, changed)
        };
        let only = |view: usize, op: Op, key: &str| -> Yaml {
            let (_, _, changed) = on(view, op.clone());
            assert_eq!(
                changed
                    .keys()
                    .filter_map(|k| k.as_str())
                    .collect::<Vec<_>>(),
                [key],
                "{op:?}"
            );
            changed[&ystring(key)].clone()
        };
        let s = |t: &str| t.to_string();
        let text = |y: &Yaml| y.as_str().map(str::to_string);
        let list = |y: &Yaml| {
            y.as_vec().map(|v| {
                v.iter()
                    .filter_map(|x| x.as_str())
                    .collect::<Vec<_>>()
                    .join(" ")
            })
        };

        assert_eq!(
            text(&only(0, Op::RenameView(s("Read")), "0.name")).as_deref(),
            Some("Read")
        );
        assert_eq!(
            text(&only(1, Op::Layout(s("list")), "1.type")).as_deref(),
            Some("list")
        );
        assert_eq!(
            text(&only(
                0,
                Op::Opt {
                    key: s("rowHeight"),
                    value: Some(s("tall"))
                },
                "0.rowHeight"
            ))
            .as_deref(),
            Some("tall")
        );
        assert_eq!(
            only(
                1,
                Op::Opt {
                    key: s("image"),
                    value: None
                },
                "1.image"
            ),
            Yaml::BadValue
        );
        assert_eq!(
            only(1, Op::CardSize(260.0), "1.cardSize"),
            Yaml::Integer(260)
        );
        assert_eq!(
            only(1, Op::ImageRatio(0.5), "1.imageAspectRatio"),
            Yaml::Real(s("0.50"))
        );
        assert_eq!(only(0, Op::Limit(7), "0.limit"), Yaml::Integer(7));
        assert!(
            on(0, Op::Limit(0)).2.is_empty(),
            "no limit where there was none"
        );

        let sort = |b: &Base| b.views[0].sort.clone();
        assert_eq!(
            sort(
                &on(
                    0,
                    Op::SortBy {
                        prop: s("pages"),
                        desc: true
                    }
                )
                .0
            ),
            [(s("pages"), true)]
        );
        assert_eq!(
            sort(&on(0, Op::ToggleSort(s("price"))).0),
            [(s("price"), false)],
            "sorted downwards by it: upwards"
        );
        let (mut b, mut st, _) = on(0, Op::ToggleSort(s("price")));
        assert!(st.apply(&mut b, Op::ToggleSort(s("price"))));
        assert_eq!(sort(&b), [(s("price"), true)], "and downwards again");
        assert_eq!(
            sort(&on(0, Op::AddSort(s("pages"))).0),
            [(s("price"), true), (s("pages"), false)]
        );
        assert_eq!(sort(&on(0, Op::FlipSort(0)).0), [(s("price"), false)]);
        assert_eq!(only(0, Op::RemoveSort(0), "0.sort"), Yaml::BadValue);

        let (b, ..) = on(0, Op::Group(Some(s("note.status"))));
        assert_eq!(b.views[0].group, Some((s("note.status"), false)));
        let (mut b, mut st, _) = on(0, Op::Group(Some(s("status"))));
        assert!(st.apply(
            &mut b,
            Op::MoveGroup {
                labels: vec![s("done"), s(""), s("open")],
                from: 1,
                to: 0
            }
        ));
        assert_eq!(
            b.views[0].group_order,
            Some(vec![s("null"), s("done"), s("open")])
        );
        assert!(st.apply(&mut b, Op::FlipGroup));
        assert_eq!(
            (b.views[0].group.clone(), b.views[0].group_order.clone()),
            (Some((s("status"), true)), None)
        );
        assert!(
            st.apply(
                &mut b,
                Op::MoveGroup {
                    labels: vec![s("a"), s("b")],
                    from: 0,
                    to: 1
                }
            ) && st.apply(&mut b, Op::ResetGroups)
        );
        assert_eq!(b.views[0].group_order, None);
        assert!(st.apply(&mut b, Op::Group(None)));
        assert_eq!(b.views[0].group, None);

        let f = Filter::And(vec![cond_leaf("pages > 300")]);
        assert_eq!(
            on(
                1,
                Op::Filter {
                    all_views: false,
                    filter: Some(f.clone())
                }
            )
            .0
            .views[1]
                .filters
                .as_ref()
                .map(|f| f.to_yaml()),
            Some(f.to_yaml())
        );
        assert_eq!(
            only(
                0,
                Op::Filter {
                    all_views: true,
                    filter: None
                },
                "filters"
            ),
            Yaml::BadValue
        );

        assert_eq!(
            list(&only(0, Op::ShowProp(s("note.pages")), "0.order")).as_deref(),
            Some("file.name status note.pages")
        );
        assert_eq!(
            list(&only(0, Op::HideProp(0), "0.order")).as_deref(),
            Some("status")
        );
        assert_eq!(
            list(&only(0, Op::HideColumn(s("status")), "0.order")).as_deref(),
            Some("file.name")
        );
        assert_eq!(
            list(&only(0, Op::MoveProp { from: 0, to: 1 }, "0.order")).as_deref(),
            Some("status file.name")
        );

        let (b, ..) = on(
            0,
            Op::Label {
                prop: s("note.status"),
                name: Some(s("State")),
            },
        );
        assert_eq!(
            (b.label("status"), b.display.len()),
            (s("State"), 1),
            "under the name the file has it by"
        );
        assert_eq!(
            only(
                0,
                Op::Label {
                    prop: s("status"),
                    name: None
                },
                "properties"
            ),
            Yaml::BadValue
        );
        assert_eq!(
            on(
                1,
                Op::Label {
                    prop: s("file.mtime"),
                    name: Some(s("Changed"))
                }
            )
            .0
            .label("file.mtime"),
            "Changed"
        );
        assert_eq!(
            on(
                0,
                Op::Width {
                    prop: s("file.name"),
                    width: Some(200.4)
                }
            )
            .0
            .views[0]
                .width("file.name"),
            Some(200.0)
        );
        assert_eq!(
            only(
                0,
                Op::Width {
                    prop: s("note.status"),
                    width: None
                },
                "0.columnSize"
            ),
            Yaml::BadValue
        );
        assert_eq!(
            Base::parse(SAMPLE).views[0].width("note.status"),
            Some(120.0)
        );

        let (mut b, mut st, _) = on(
            0,
            Op::Summary {
                prop: s("status"),
                name: Some(s("Filled")),
            },
        );
        assert_eq!(b.views[0].summaries, [(s("status"), s("Filled"))]);
        assert!(st.apply(
            &mut b,
            Op::NewSummary {
                prop: s("status"),
                name: s("Many"),
                formula: s("values.length")
            }
        ));
        assert_eq!(
            (b.views[0].summaries.clone(), b.custom_summaries.clone()),
            (
                vec![(s("status"), s("Many"))],
                vec![(s("Many"), s("values.length"))]
            )
        );
        assert!(st.apply(
            &mut b,
            Op::Summary {
                prop: s("status"),
                name: None
            }
        ));
        assert!(
            b.views[0].summaries.is_empty() && b.views[0].raw.get(&ystring("summaries")).is_none()
        );

        let (b, ..) = on(
            1,
            Op::Formula {
                name: s("half"),
                source: s("pages / 2"),
            },
        );
        assert_eq!(
            (b.formula_src.clone(), b.views[1].order.clone()),
            (
                vec![(s("ppp"), s("price / pages")), (s("half"), s("pages / 2"))],
                vec![s("formula.half")]
            )
        );

        // views: added with the properties of the one shown, and shown; deleted; moved
        let names = |b: &Base| {
            b.views
                .iter()
                .map(|v| v.name.as_str())
                .collect::<Vec<_>>()
                .join(" ")
        };
        let (mut b, mut st, _) = on(0, Op::AddView(s("cards")));
        assert_eq!(
            (names(&b), st.view, b.views[2].order.clone()),
            (s("Books Gallery Cards"), 2, b.views[0].order.clone())
        );
        assert!(st.apply(&mut b, Op::AddView(s("cards"))));
        assert_eq!((names(&b), st.view), (s("Books Gallery Cards Cards 2"), 3));
        assert!(st.apply(&mut b, Op::MoveView { from: 3, to: 0 }));
        assert_eq!(
            (names(&b), st.view, b.doc["views"][2].as_str()),
            (s("Cards 2 Books Gallery Cards"), 0, Some("soon"))
        );
        st.view = 1;
        assert!(st.apply(&mut b, Op::MoveView { from: 0, to: 3 }));
        assert_eq!(
            (names(&b), st.view),
            (s("Books Gallery Cards Cards 2"), 0),
            "the view that is shown stays shown"
        );
        assert!(
            !st.apply(&mut b, Op::MoveView { from: 0, to: 4 })
                && !st.apply(&mut b, Op::MoveView { from: 2, to: 2 })
        );
        st.view = 1;
        st.filter_buf[1] = Some(Filter::And(vec![]));
        assert!(st.apply(&mut b, Op::DeleteView));
        assert_eq!(
            (names(&b), st.view, st.filter_buf[1].is_none()),
            (s("Books Cards Cards 2"), 0, true)
        );
        let mut one = Base::parse("views:\n  - type: table\n    name: Only\n");
        assert!(
            !Shown::default().apply(&mut one, Op::DeleteView),
            "the only view stays"
        );
        // a base without a view in its file gets the one that is shown, and the new one
        let (mut none, mut st) = (Base::parse(""), Shown::default());
        assert!(st.apply(&mut none, Op::AddView(s("list"))));
        assert_eq!(
            (none.to_text().as_str(), st.view),
            (
                "views:\n  - type: table\n    name: Table\n    order:\n      - file.name\n  - type: list\n    name: List\n    order:\n      - file.name\n",
                1
            )
        );

        // what is no change to the file
        let (mut b, mut st) = (Base::parse(SAMPLE), Shown::default());
        st.filter_buf[0] = Some(Filter::And(vec![]));
        assert!(!st.apply(&mut b, Op::Show(1)));
        st.fold("done");
        assert_eq!(
            (
                st.view,
                st.filter_buf[0].is_none(),
                st.collapsed.contains("done")
            ),
            (1, true, true)
        );
        st.fold("done");
        assert!(st.collapsed.is_empty());
        assert!(
            !st.apply(&mut b, Op::FlipSort(3))
                && !st.apply(&mut b, Op::RemoveSort(3))
                && !st.apply(&mut b, Op::HideProp(9))
                && !st.apply(&mut b, Op::MoveProp { from: 0, to: 9 })
                && !st.apply(&mut b, Op::FlipGroup)
        );
        assert_eq!(b.doc, Base::parse(SAMPLE).doc);
        // a map opens again as its view says, once that says something else
        st.map = Some(crate::bases::map::MapState {
            lat: 1.0,
            lon: 2.0,
            zoom: 3.0,
            auto: None,
        });
        assert!(
            st.apply(
                &mut b,
                Op::Opt {
                    key: s("markerColor"),
                    value: Some(s("note.color"))
                }
            ) && st.map.is_some()
        );
        assert!(
            st.apply(
                &mut b,
                Op::Opt {
                    key: s("center"),
                    value: Some(s("48, 2"))
                }
            ) && st.map.is_none()
        );
    }

    /// A base as Obsidian writes it names a note's property bare in `order` and with `note.`
    /// under `columnSize`: the width is read, set and taken away by either name, in the one
    /// entry the file has.
    #[test]
    fn a_width_is_one_entry_whichever_way_the_property_is_named() {
        let src = "views:\n  - type: table\n    name: Tasks\n    order:\n      - file.name\n      - dueDate\n    columnSize:\n      file.name: 300\n      note.dueDate: 140\n";
        let sizes = |b: &Base| {
            b.views[0].raw[&ystring("columnSize")].as_hash().map(|m| {
                m.iter()
                    .map(|(k, v)| format!("{}={}", k.as_str().unwrap(), v.as_i64().unwrap()))
                    .collect::<Vec<_>>()
                    .join(" ")
            })
        };
        let (mut b, mut st) = (Base::parse(src), Shown::default());
        let col = b.views[0].order[1].clone();
        assert_eq!(
            (
                col.as_str(),
                b.views[0].width(&col),
                b.views[0].width("note.dueDate")
            ),
            ("dueDate", Some(140.0), Some(140.0))
        );
        assert!(st.apply(
            &mut b,
            Op::Width {
                prop: col.clone(),
                width: Some(180.0)
            }
        ));
        assert_eq!(
            (sizes(&b).as_deref(), b.views[0].width(&col)),
            (Some("file.name=300 note.dueDate=180"), Some(180.0)),
            "the entry the file has, not a second one"
        );
        assert!(st.apply(
            &mut b,
            Op::Width {
                prop: col.clone(),
                width: None
            }
        ));
        assert_eq!(
            (sizes(&b).as_deref(), b.views[0].width(&col)),
            (Some("file.name=300"), None)
        );
        // a new entry: a note's property with `note.`, as Obsidian writes it; others as they are
        assert!(
            st.apply(
                &mut b,
                Op::Width {
                    prop: col.clone(),
                    width: Some(90.0)
                }
            ) && st.apply(
                &mut b,
                Op::Width {
                    prop: "formula.f".into(),
                    width: Some(50.0)
                }
            )
        );
        assert_eq!(
            sizes(&b).as_deref(),
            Some("file.name=300 note.dueDate=90 formula.f=50")
        );
        // the bare spelling in the file is kept too, and found by the other
        let mut bare =
            Base::parse("views:\n  - type: table\n    columnSize:\n      dueDate: 140\n");
        assert_eq!(bare.views[0].width("note.dueDate"), Some(140.0));
        assert!(st.apply(
            &mut bare,
            Op::Width {
                prop: "note.dueDate".into(),
                width: Some(150.0)
            }
        ));
        assert_eq!(sizes(&bare).as_deref(), Some("dueDate=150"));
        assert!(st.apply(
            &mut bare,
            Op::Width {
                prop: "note.dueDate".into(),
                width: None
            }
        ));
        assert!(bare.views[0].raw.get(&ystring("columnSize")).is_none());
    }

    fn cond_leaf(src: &str) -> Filter {
        Filter::Expr(src.into(), expr::parse(src))
    }

    /// A base that cannot be read takes no operation, and one that nothing changed is the
    /// text it was read from.
    #[test]
    fn a_base_nothing_changed_is_written_as_it_was_read() {
        for text in [
            SAMPLE,
            crate::bases::NEW_BASE,
            "views:\n  - type: table\n    name: A\n    filters:\n      or:\n        - 'x == \"a: b\"'\n        - not:\n            - y > 1\n    groupBy:\n      property: note.g\n      direction: ASC\n",
        ] {
            let (mut b, mut st) = (Base::parse(text), Shown::default());
            let doc = b.doc.clone();
            // looked at in every way a frontend does, with nothing changed
            assert!(!st.apply(&mut b, Op::Show(0)));
            st.fold("x");
            let ix = Index::new(vec![note("A", &[("status", "open")])]);
            let res = run(&b, 0, &ix, None, "");
            st.settle(&b, &res, &ix, false);
            st.reconcile(&res, &ix);
            assert_eq!(b.doc, doc);
            // what is written is the document that was read: the same to whoever reads it next
            let written = b.to_text();
            assert_eq!(Base::parse(&written).doc, doc, "{text}");
            assert_eq!(Base::parse(&written).to_text(), written, "{text}");
        }
        // a filter put back as the form has it is the filter that was read (the key it is
        // under goes to the end of the file's settings: a key that is set is written last)
        let (mut b, mut st) = (Base::parse(SAMPLE), Shown::default());
        let (doc, f) = (
            b.doc.clone(),
            crate::bases::cond::prune(&crate::bases::cond::editable(&b.filters)),
        );
        assert!(st.apply(
            &mut b,
            Op::Filter {
                all_views: true,
                filter: f
            }
        ));
        assert_eq!(
            (
                &b.doc["filters"],
                &b.doc["views"],
                b.doc.as_hash().map(|h| h.len())
            ),
            (
                &doc["filters"],
                &doc["views"],
                doc.as_hash().map(|h| h.len())
            )
        );
        let mut bad = Base::parse("views: soon\n");
        let doc = bad.doc.clone();
        Shown::default().apply(&mut bad, Op::RenameView("Mine".into()));
        Shown::default().apply(&mut bad, Op::AddView("cards".into()));
        assert_eq!(bad.doc, doc);
    }

    fn table() -> (Base, Index) {
        let b = Base::parse(
            "views:\n  - type: table\n    order: [file.name, status, done, tags, formula.f, more]\nformulas:\n  f: '1 + 1'\n",
        );
        let ix = Index::new(vec![
            note(
                "A",
                &[
                    ("status", "open"),
                    ("done", "false"),
                    ("tags", "[a, \"b, c\"]"),
                    ("more", "\n  x: 1"),
                ],
            ),
            note("B", &[("status", "1.0"), ("done", "true")]),
            note("C", &[]),
        ]);
        (b, ix)
    }

    fn sets(out: &[Out]) -> Vec<(String, String, Option<String>)> {
        out.iter()
            .filter_map(|o| {
                if let Out::SetProp(p, k, v) = o {
                    Some((p.to_string_lossy().into_owned(), k.clone(), v.clone()))
                } else {
                    None
                }
            })
            .collect()
    }

    /// Which cells are edited, and as what text: a property as its note spells it.
    #[test]
    fn a_cell_is_edited_as_the_note_spells_its_property() {
        let (b, ix) = table();
        let res = run(&b, 0, &ix, None, "");
        let cells = Cells {
            gi: 0,
            group: &res.groups[0],
            cols: &res.cols,
            ix: &ix,
            embedded: false,
        };
        let keys: Vec<Option<String>> = (0..6).map(|ci| cells.key((0, ci))).collect();
        assert_eq!(
            keys,
            [
                None,
                Some("status".into()),
                Some("done".into()),
                Some("tags".into()),
                None,
                None
            ],
            "no file property, no formula, nothing the editor has no form for"
        );
        assert!(
            (0..6).all(|ci| Cells {
                embedded: true,
                ..cells
            }
            .key((0, ci))
            .is_none()),
            "nothing inside a note"
        );
        assert_eq!(
            cells.text((1, 1), Some("status")),
            "1.0",
            "as spelled, not as shown"
        );
        assert_eq!(display(&ix, &res.groups[0].rows[1].cells[1]), "1");
        assert_eq!(cells.text((0, 3), Some("tags")), "a, \"b, c\"");
        assert_eq!(cells.text((2, 1), Some("status")), "");
        assert_eq!(
            edit_text(
                &Value::List(vec![
                    Value::Str("7".into()),
                    Value::Num(7.0),
                    Value::Str("x, y".into()),
                    Value::Link("N".into(), Some("n".into())),
                    Value::Null
                ]),
                &ix
            ),
            "\"7\", 7, \"x, y\", \"[[N|n]]\", null"
        );
        assert_eq!(edit_text(&Value::Link("N".into(), None), &ix), "[[N]]");
    }

    /// The keys on selected cells: where the cursor goes, what is copied, and each change of
    /// a note as a step of the history that undo takes back and redo makes again.
    #[test]
    fn keys_move_the_selection_and_change_notes_as_steps_of_the_history() {
        let (b, ix) = table();
        let res = run(&b, 0, &ix, None, "");
        let cells = Cells {
            gi: 0,
            group: &res.groups[0],
            cols: &res.cols,
            ix: &ix,
            embedded: false,
        };
        let mut st = Shown {
            sel: Some((0, (0, 0), (0, 0))),
            ..Default::default()
        };
        let mut out = vec![];
        let mv = |rows, cols, extend| Key::Move { rows, cols, extend };
        st.reconcile(&res, &ix);
        assert_eq!(
            st.sel_ids,
            Some((
                String::new(),
                [
                    ("A.md".into(), "file.name".into()),
                    ("A.md".into(), "file.name".into())
                ]
            ))
        );
        st.keys(&cells, vec![mv(1, 1, false)], &mut out);
        assert_eq!(st.sel, Some((0, (1, 1), (1, 1))));
        st.keys(
            &cells,
            vec![mv(isize::MAX, 0, true), mv(0, 1, true)],
            &mut out,
        );
        assert_eq!(
            st.sel,
            Some((0, (1, 1), (2, 2))),
            "no further than the table goes"
        );
        assert_eq!(
            st.keys(&cells, vec![Key::Copy], &mut out).as_deref(),
            Some("1.0\ttrue\n\t")
        );
        st.keys(
            &cells,
            vec![mv(0, -isize::MAX, false), Key::Next { back: true }],
            &mut out,
        );
        assert_eq!(st.sel, Some((0, (1, 5), (1, 5))));
        st.keys(&cells, vec![Key::Next { back: false }, Key::Row], &mut out);
        assert_eq!(st.sel, Some((0, (2, 0), (2, 5))));
        st.keys(&cells, vec![Key::Column], &mut out);
        assert_eq!(st.sel, Some((0, (0, 5), (2, 5))));
        st.keys(&cells, vec![Key::All], &mut out);
        assert_eq!((st.sel, out.len()), (Some((0, (0, 0), (2, 5))), 0));
        assert_eq!(
            st.keys(&cells, vec![Key::Copy], &mut out)
                .unwrap()
                .lines()
                .next(),
            Some("A\topen\tfalse\ta, \"b, c\"\t2\t")
        );

        // paste from the top left of the selection: only what differs, in one step
        st.keys(
            &cells,
            vec![
                mv(-9, -9, false),
                mv(0, 1, false),
                Key::Paste("open\ttrue\nnew\ttrue\n".into()),
            ],
            &mut out,
        );
        assert_eq!(
            sets(&out),
            [
                ("A.md".into(), "done".into(), Some("true".into())),
                ("B.md".into(), "status".into(), Some("new".into()))
            ]
        );
        assert_eq!(
            (st.undo.len(), st.undo[0][1].2.clone()),
            (1, Some(Val::Text("1.0".into(), false))),
            "what it was, as it was spelled"
        );
        // Enter: a checkbox is ticked, a name opens its file, another cell is edited
        out.clear();
        st.keys(
            &cells,
            vec![mv(0, 1, false), Key::Enter, mv(0, -2, false), Key::Enter],
            &mut out,
        );
        assert!(
            matches!(&out[..], [Out::SetProp(p, k, Some(v)), Out::Open(o, false)] if p.as_os_str() == "A.md" && k == "done" && v == "true" && o.as_os_str() == "A.md")
        );
        st.keys(&cells, vec![mv(1, 1, false), Key::Enter], &mut out);
        assert_eq!(
            (
                st.edit.clone(),
                st.edit_from.as_str(),
                st.edits(&cells, 1, "status"),
                st.edits(&cells, 0, "status")
            ),
            (
                Some(("B.md".into(), "status".into(), "1.0".into())),
                "1.0",
                true,
                false
            )
        );
        // left untouched it changes nothing; typed differently it is a change, also where it shows the same
        out.clear();
        st.commit(&cells, (1, 1), &mut out);
        assert!(out.is_empty() && st.edit.is_none() && st.undo.len() == 2);
        st.open_editor(&cells, (1, 1));
        st.edit.as_mut().unwrap().2 = " 1 ".into();
        st.commit(&cells, (1, 1), &mut out);
        assert_eq!(
            (sets(&out), st.undo.len()),
            (vec![("B.md".into(), "status".into(), Some("1".into()))], 3)
        );
        // clear: whatever is there goes, what is not there is no change
        out.clear();
        st.keys(&cells, vec![Key::All, Key::Clear], &mut out);
        assert_eq!(
            sets(&out)
                .iter()
                .map(|s| format!("{} {}", s.0, s.1))
                .collect::<Vec<_>>(),
            [
                "A.md status",
                "A.md done",
                "A.md tags",
                "B.md status",
                "B.md done"
            ]
        );
        assert!(sets(&out).iter().all(|s| s.2.is_none()));
        // undo and redo: the last step, to the other stack
        out.clear();
        st.keys(&cells, vec![Key::Undo { redo: false }], &mut out);
        assert!(
            matches!(&out[..], [Out::History(batch, false)] if batch.len() == 5)
                && (st.undo.len(), st.redo.len()) == (3, 1)
        );
        st.undo_redo(true, &mut out);
        assert!(
            matches!(&out[1], Out::History(batch, true) if batch.len() == 5)
                && (st.undo.len(), st.redo.len()) == (4, 0)
        );
        // what of a step was not done (the property was edited since) is no part of it any more
        st.undo_redo(false, &mut out);
        let batch = st.redo[0].clone();
        st.passed_over(false, &batch, &batch[..4]);
        assert_eq!(st.redo, [vec![batch[4].clone()]]);
        st.passed_over(false, &batch[4..], &batch[4..]);
        assert!(st.redo.is_empty());
        // a new change ends what could be made again
        st.undo_redo(false, &mut out);
        assert_eq!(st.redo.len(), 1);
        out.clear();
        st.check(&cells, (1, 2), &mut out);
        assert_eq!(
            (sets(&out), st.redo.len(), st.sel),
            (
                vec![("B.md".into(), "done".into(), Some("false".into()))],
                0,
                Some((0, (1, 2), (1, 2)))
            )
        );
        // Leave: nothing is selected, and no key after it is carried out
        out.clear();
        st.keys(&cells, vec![Key::Leave, Key::Clear], &mut out);
        assert!(st.sel.is_none() && out.is_empty());
        assert_eq!(st.keys(&cells, vec![Key::Copy, Key::Clear], &mut out), None);
        // nothing of this where the base is shown inside a note
        let inside = Cells {
            embedded: true,
            ..cells
        };
        st.sel = Some((0, (0, 1), (0, 1)));
        st.keys(
            &inside,
            vec![Key::Enter, Key::Clear, Key::Paste("x".into())],
            &mut out,
        );
        assert!(out.is_empty() && st.edit.is_none());
    }

    /// The selection stands on notes and columns: it follows them, and is dropped with them.
    /// An editor whose cell is gone is closed, and what was typed kept.
    #[test]
    fn selection_and_editor_follow_their_cells() {
        let (b, ix) = table();
        let res = run(&b, 0, &ix, None, "");
        let cells = Cells {
            gi: 0,
            group: &res.groups[0],
            cols: &res.cols,
            ix: &ix,
            embedded: false,
        };
        let mut st = Shown::default();
        st.select(&cells, (1, 1), (2, 2));
        st.open_editor(&cells, (1, 1));
        st.edit.as_mut().unwrap().2 = "typed".into();
        // sorted the other way round: the same notes, other rows
        let sorted = Base::parse(
            "views:\n  - type: table\n    order: [done, status]\n    sort:\n      - property: file.name\n        direction: DESC\n",
        );
        let res2 = run(&sorted, 0, &ix, None, "");
        st.reconcile(&res2, &ix);
        st.settle(&sorted, &res2, &ix, false);
        assert_eq!(
            (st.sel, st.edit.is_some()),
            (Some((0, (1, 1), (0, 0))), true)
        );
        // a note is renamed: all that is held of it goes with it
        st.undo.push(vec![(
            "B.md".into(),
            "status".into(),
            None,
            Some("x".into()),
        )]);
        st.moved(&|p| (p == Path::new("B.md")).then(|| "Sub/B2.md".into()));
        assert_eq!(
            (
                st.edit.as_ref().unwrap().0.as_path(),
                st.undo[0][0].0.as_path(),
                st.sel_ids.as_ref().unwrap().1[0].0.as_path()
            ),
            (
                Path::new("Sub/B2.md"),
                Path::new("Sub/B2.md"),
                Path::new("Sub/B2.md")
            )
        );
        st.moved(&|p| (p == Path::new("Sub/B2.md")).then(|| "B.md".into()));
        // the column is hidden: no selection on another cell, the editor closed with a draft
        let fewer = Base::parse("views:\n  - type: table\n    order: [done]\n");
        let res3 = run(&fewer, 0, &ix, None, "");
        st.reconcile(&res3, &ix);
        st.settle(&fewer, &res3, &ix, false);
        assert_eq!(
            (st.sel, st.sel_ids.clone(), st.edit.clone()),
            (None, None, None)
        );
        assert_eq!(
            st.draft,
            Some(("B.md".into(), "status".into(), "typed".into()))
        );
        // another layout closes it too; an editor nothing was typed into leaves no draft
        st.draft = None;
        st.open_editor(&cells, (0, 1));
        let cards = Base::parse("views:\n  - type: cards\n    order: [status]\n");
        st.settle(&cards, &run(&cards, 0, &ix, None, ""), &ix, false);
        assert_eq!((st.edit.clone(), st.draft.clone()), (None, None));
        // a selection whose cells are gone takes no key
        st.sel = Some((0, (2, 5), (2, 5)));
        let small = Cells {
            cols: &res3.cols,
            group: &res3.groups[0],
            ..cells
        };
        assert!(!st.selected_in(&small) && st.sel.is_none());
        st.sel = Some((1, (0, 0), (0, 0)));
        assert!(
            !st.selected_in(&small) && st.sel.is_some(),
            "the selection of another group stays"
        );
        // a note is gone: no step of the history reaches the one that takes its place
        st.select(&cells, (1, 1), (1, 1));
        st.open_editor(&cells, (1, 1));
        st.edit.as_mut().unwrap().2 = "lost?".into();
        st.undo.push(vec![
            ("A.md".into(), "status".into(), None, None),
            ("B.md".into(), "done".into(), None, None),
        ]);
        st.gone(&|p| p == Path::new("B.md"));
        assert_eq!(st.undo.iter().map(|b| b.len()).collect::<Vec<_>>(), [1]);
        assert_eq!(
            (st.sel, st.edit.clone(), st.draft.clone()),
            (
                None,
                None,
                Some(("B.md".into(), "status".into(), "lost?".into()))
            )
        );
    }
}
