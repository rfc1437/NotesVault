//! Drawing a base: toolbar (views, results, sort, group, filter, properties, search, new)
//! and the table, cards, list and kanban layouts.
use super::expr::{Index, Value, display};
use super::*;
use crate::icons;
use crate::md::{Pal, bold};
use eframe::egui::{self, Align, Align2, Color32, FontId, Id, Layout, PopupCloseBehavior, Rect, RichText, Sense, Stroke, Vec2};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// Per-tab state that is not stored in the file.
#[derive(Default)]
pub struct BaseUi {
    pub view: usize,
    pub search: Option<String>,
    pub collapsed: HashSet<String>,
    /// the cell being edited: (note, property, text). It is bound to the note and the
    /// property, not to a place in the table: rows and columns come and go while it is open.
    /// A note is meant by the path of its file as the system has it, here and below: what is
    /// shown of a path (`Row::path`) can be the same for two files (`A\B.md` and `A/B.md`,
    /// names that are no UTF-8).
    pub edit: Option<(PathBuf, String, String)>,
    /// label of the group the editor is shown in (a note can stand in several groups)
    edit_group: String,
    /// the text the editor was opened with
    edit_from: String,
    /// what was typed into a cell that left the view before it was committed: (note,
    /// property, text). Shown above the table until it is dismissed (`draft_ui`).
    pub draft: Option<(PathBuf, String, String)>,
    /// this base is drawn where the keyboard does not work now (another pane, a tab behind
    /// the active one): set by `show` for the table it draws
    no_keys: bool,
    pub new_formula: Option<(String, String)>,
    /// filter being edited: [all views, this view]
    filter_buf: [Option<Filter>; 2],
    /// selected cells: group, anchor (row, column), cursor (row, column)
    sel: Option<(usize, (usize, usize), (usize, usize))>,
    /// what `sel` stands on: label of the group, (note path, column) of anchor and cursor.
    /// The places in `sel` are found again from these when the table changes (`reconcile_sel`).
    sel_ids: Option<(String, [(PathBuf, String); 2])>,
    /// property changes made in the table, for undo / redo: (note, property, old, new)
    undo: Vec<Vec<Change>>,
    redo: Vec<Vec<Change>>,
    /// new custom summary: column, name, formula
    new_summary: Option<(String, String, String)>,
    pub map: Option<super::map::MapState>,
}

/// One edit of a cell, as undo and redo keep it: the note, the property, what the property
/// was before (`None`: it was not there; its type and spelling otherwise), and the text the
/// edit set (`None`: it removed the property). Undo puts the old value back as it was; redo
/// makes the edit again. Each only where the property still is what the edit, or its undo,
/// left there (`Out::History`).
pub type Change = (PathBuf, String, Option<crate::props::Val>, Option<String>);

impl BaseUi {
    /// Notes or folders were renamed or moved (`remap`: old path -> new path): what is held
    /// of a note (undo and redo, the open editor, a draft, the selection) goes with it.
    pub(crate) fn moved(&mut self, remap: &dyn Fn(&Path) -> Option<PathBuf>) {
        let mv = |p: &mut PathBuf| {
            if let Some(n) = remap(p) {
                *p = n;
            }
        };
        self.undo.iter_mut().chain(&mut self.redo).flatten().for_each(|c| mv(&mut c.0));
        self.edit.iter_mut().chain(&mut self.draft).for_each(|e| mv(&mut e.0));
        self.sel_ids.iter_mut().flat_map(|(_, ids)| ids).for_each(|id| mv(&mut id.0));
    }

    /// Of `batch`, a step of the history that was asked for (`Out::History`), the changes
    /// `skipped` were not made: the property was edited since. They leave the stack the
    /// batch went to, so that no later step writes over that edit; what was made stays to
    /// be made again (after an undo) or taken back (after a redo).
    pub(crate) fn passed_over(&mut self, redo: bool, batch: &[Change], skipped: &[Change]) {
        let stack = if redo { &mut self.undo } else { &mut self.redo };
        let Some(i) = stack.iter().rposition(|b| b == batch).filter(|_| !skipped.is_empty()) else { return };
        stack[i].retain(|c| !skipped.contains(c));
        if stack[i].is_empty() {
            stack.remove(i);
        }
    }

    /// Notes are gone (deleted, in the trash): a note that stands at such a path from now on
    /// is another one. No undo or redo reaches it, no editor opened on the old note writes
    /// into it (what was typed is kept as a draft), and the selection does not pass to it.
    pub(crate) fn gone(&mut self, gone: &dyn Fn(&Path) -> bool) {
        for h in [&mut self.undo, &mut self.redo] {
            h.iter_mut().for_each(|batch| batch.retain(|c| !gone(&c.0)));
            h.retain(|batch| !batch.is_empty());
        }
        if self.edit.as_ref().is_some_and(|e| gone(&e.0)) {
            self.draft = self.edit.take().filter(|(_, _, text)| *text != self.edit_from).or(self.draft.take());
        }
        if self.sel.is_some() && self.sel_ids.as_ref().is_none_or(|(_, ids)| ids.iter().any(|id| gone(&id.0))) {
            (self.sel, self.sel_ids) = (None, None);
        }
    }
}

/// The property of a note as its front matter has it. Looked at where it is: only an undo
/// record takes a copy.
fn source_of<'a>(row: &'a expr::Row, key: &str) -> Option<&'a crate::props::Val> {
    row.source.iter().find(|(k, _)| k == key).map(|(_, v)| v)
}

/// The property a cell edits: of notes only, and none that the editor has no form for.
fn cell_key(row: &expr::Row, col: &str, embedded: bool) -> Option<String> {
    let key = if row.ext == "md" && !embedded { note_key(col)? } else { return None };
    (!matches!(source_of(row, &key), Some(crate::props::Val::Raw(_)))).then_some(key)
}

/// The text a cell is edited as, copied as, and compared with what is typed or pasted. For
/// a property of a note that is the property as the note spells it (`1.0`, not 1; a time
/// with its seconds): an editor that is left untouched then changes nothing, and what is
/// typed differently is a change, also where it shows the same. Other cells have only their
/// value to show.
fn editable_text(row: &expr::Row, key: Option<&str>, v: &Value, ix: &Index) -> String {
    use crate::props::Val;
    match key.and_then(|k| source_of(row, k)) {
        Some(Val::List(items)) => items.iter().map(|(s, q)| crate::props::flow_item(s, *q)).collect::<Vec<_>>().join(", "),
        Some(Val::Text(s, _)) => s.clone(),
        _ => edit_text(v, ix),
    }
}

/// Select cells of a group, remembering which notes and columns they are.
fn select(st: &mut BaseUi, gi: usize, g: &Group, cols: &[String], ix: &Index, a: (usize, usize), c: (usize, usize)) {
    let id = |(r, ci): (usize, usize)| (ix.rows[g.rows[r].row].rel.clone(), cols[ci].clone());
    st.sel_ids = Some((g.label.clone(), [id(a), id(c)]));
    st.sel = Some((gi, a, c));
}

/// The selection follows its cells when rows, columns or groups came or went: it stands on
/// the same notes and columns as before, and is dropped when one of them is no longer shown.
/// It never slides onto another note that took the place.
fn reconcile_sel(st: &mut BaseUi, res: &Results, ix: &Index) {
    let Some((gi, a, c)) = st.sel else { return };
    let id = |g: &Group, (r, ci): (usize, usize)| Some((ix.rows[g.rows.get(r)?.row].rel.as_path(), res.cols.get(ci)?.as_str()));
    let here = res.groups.get(gi);
    let Some((label, ids)) = &st.sel_ids else {
        // set without its cells: it is bound to the ones it stands on
        match here.and_then(|g| Some((g.label.clone(), [id(g, a)?, id(g, c)?].map(|(p, c)| (p.to_path_buf(), c.to_string()))))) {
            Some(ids) => st.sel_ids = Some(ids),
            None => st.sel = None,
        }
        return;
    };
    let same = |g: &Group, at, i: usize| id(g, at) == Some((ids[i].0.as_path(), ids[i].1.as_str()));
    if here.is_some_and(|g| g.label == *label && same(g, a, 0) && same(g, c, 1)) {
        return;
    }
    let found = res.groups.iter().enumerate().find(|(_, g)| g.label == *label).and_then(|(gi, g)| {
        let at = |(path, col): &(PathBuf, String)| Some((g.rows.iter().position(|r| ix.rows[r.row].rel == *path)?, res.cols.iter().position(|c| c == col)?));
        Some((gi, at(&ids[0])?, at(&ids[1])?))
    });
    st.sel = found;
    if found.is_none() {
        st.sel_ids = None;
    }
}

/// Undo (`redo`: make again) the last change made in the table. The batch goes to the other
/// stack; what of it is then not done leaves that one again (`BaseUi::passed_over`).
fn undo_redo(st: &mut BaseUi, redo: bool, out: &mut Vec<Out>) {
    let Some(batch) = (if redo { st.redo.pop() } else { st.undo.pop() }) else { return };
    out.push(Out::History(batch.clone(), redo));
    if redo { st.undo.push(batch) } else { st.redo.push(batch) }
}

/// Undo and redo for the whole base: they need no selected cell and no row to be shown (the
/// note that was changed may have left the filter or its group). A text field that has the
/// focus keeps the keys for itself.
fn history_keys(ui: &mut egui::Ui, st: &mut BaseUi, out: &mut Vec<Out>) {
    if st.no_keys || st.edit.is_some() || ui.ctx().memory(|m| m.focused().is_some()) {
        return;
    }
    let mut todo = vec![];
    ui.input_mut(|i| {
        i.events.retain(|e| match e {
            egui::Event::Key { key: egui::Key::Z, pressed: true, modifiers, .. } if modifiers.command => {
                todo.push(modifiers.shift);
                false
            }
            _ => true,
        })
    });
    for redo in todo {
        undo_redo(st, redo, out);
    }
}

pub enum Out {
    /// the file to open, by its path as the system has it (`Row::rel`)
    Open(PathBuf, bool),
    /// note, property, new value as typed (None removes it)
    SetProp(PathBuf, String, Option<String>),
    /// a batch of the history to take back (`true`: to make again), each change where the
    /// property still is what the step before left there: an edit made to it since, here or
    /// anywhere else, stays. What was not done is told to `BaseUi::passed_over`.
    History(Vec<Change>, bool),
    NewNote(String),
    /// the base definition changed and must be written back
    Save,
    ExportCsv(String),
}

const KINDS: [(&str, &str, &str); 5] = [("table", "Table", "table"), ("cards", "Cards", "cards"), ("list", "List", "list"), ("kanban", "Kanban", "kanban"), ("map", "Map", "globe")];

const ROW_HEIGHTS: [(&str, &str, f32); 4] = [("short", "Short", 30.0), ("medium", "Medium", 46.0), ("tall", "Tall", 70.0), ("extra", "Extra tall", 100.0)];

/// Text for editing a value (lists comma-separated, links in brackets).
fn edit_text(v: &Value, ix: &Index) -> String {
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
pub(crate) fn list_item(v: &Value) -> String {
    match v {
        Value::Str(s) => {
            let t = s.trim();
            let other = ["true", "false", "null"].iter().any(|w| t.eq_ignore_ascii_case(w)) || t == "~" || t.parse::<f64>().is_ok() || expr::parse_date(t).is_some();
            crate::props::flow_item(s, other)
        }
        Value::Link(t, d) => crate::props::flow_item(&format!("[[{t}{}]]", d.as_ref().map(|d| format!("|{d}")).unwrap_or_default()), true),
        Value::Null => "null".into(),
        Value::Bool(b) => b.to_string(),
        // Written from the value: `1.0` shows as 1, and a time without seconds without its
        // "T". An item that is not edited keeps its spelling all the same (`set_note_prop`).
        Value::Num(n) => n.to_string(),
        Value::Date(d, true) if d.second() != 0 => d.to_string(),
        Value::Date(d, time) => expr::fmt_date(d, *time),
        Value::Dur(s) => expr::fmt_dur(s),
        Value::List(_) | Value::File(_) | Value::Obj(_) => String::new(), // no item of a property is one
    }
}

#[test]
fn editing_a_base_cell_preserves_commas_inside_list_items() {
    let (vault, mut app) = crate::extras::review_tests::Vault::open("base-list-edit", &[("Trip.md", b"---\ncities: [\"Berlin, Germany\", Paris]\n---\nbody")]);
    let ix = app.base_index();
    let (key, value) = &ix.rows[0].props[0];
    assert_eq!(key, "cities");
    let original = edit_text(value, &ix);
    let edited = original.replace("Paris", "Rome");
    assert_ne!(edited, original);
    // Undo sends the original editor text back through the same SetProp action.
    for (input, last) in [(edited, "Rome"), (original, "Paris")] {
        app.base_outs(vec![Out::SetProp("Trip.md".into(), key.clone(), Some(input))], None, &mut vec![]);
        let disk = std::fs::read_to_string(vault.0.join("Trip.md")).unwrap();
        let yaml = disk.strip_prefix("---\n").unwrap().split_once("\n---").unwrap().0;
        let doc = yaml_rust2::YamlLoader::load_from_str(yaml).unwrap();
        let cities = doc[0]["cities"].as_vec().unwrap();
        assert_eq!(cities.iter().map(|v| v.as_str()).collect::<Vec<_>>(), [Some("Berlin, Germany"), Some(last)]);
    }
}

fn kind_icon(k: &str) -> &'static str {
    KINDS.iter().find(|(x, _, _)| *x == k).map_or("table", |(_, _, i)| i)
}

fn tool_btn(ui: &mut egui::Ui, icon: &str, tip: &str, on: bool, p: &Pal) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(Vec2::splat(28.0), Sense::click());
    if resp.hovered() || on {
        ui.painter().rect_filled(r, 5.0, p.hover);
    }
    icons::draw(ui.painter(), r, icon, if on || resp.hovered() { p.text } else { p.muted });
    resp.on_hover_text(tip)
}

/// Toolbar dropdown. Its open state lives in `ui.data`, not in egui's popup memory: that
/// memory holds one popup per viewport, so a combo box opened inside the menu would evict
/// the menu and, with its button gone, never get drawn itself.
fn menu<R>(resp: &egui::Response, add: impl FnOnce(&mut egui::Ui) -> R) -> Option<R> {
    let ctx = resp.ctx.clone();
    let key = resp.id.with("menu_open");
    let mut open = ctx.data(|d| d.get_temp::<bool>(key)).unwrap_or(false);
    if resp.clicked() {
        open = !open;
    }
    // a popup opened from inside the menu (a combo box) handles the clicks itself
    let inner_popup = egui::Popup::is_any_open(&ctx);
    let r = egui::Popup::menu(resp)
        .open_bool(&mut open)
        .close_behavior(if inner_popup { PopupCloseBehavior::IgnoreClicks } else { PopupCloseBehavior::CloseOnClickOutside })
        .show(add)
        .map(|r| r.inner);
    ctx.data_mut(|d| d.insert_temp(key, open));
    r
}

fn fmt_value(v: &Value, ix: &Index) -> String {
    match v {
        Value::Date(d, t) => {
            let date = d.date().strftime("%b %-d, %Y").to_string();
            if *t { format!("{date} {}", d.strftime("%H:%M")) } else { date }
        }
        Value::Bool(b) => if *b { "Yes".into() } else { "No".into() },
        _ => display(ix, v),
    }
}

/// Draw a value; links and file names are clickable.
fn value_ui(ui: &mut egui::Ui, v: &Value, ix: &Index, p: &Pal, out: &mut Vec<Out>) {
    match v {
        Value::Link(t, _) => {
            let r = ui.add(egui::Label::new(RichText::new(display(ix, v)).color(p.accent)).sense(Sense::click()).truncate());
            if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                if let Some(i) = ix.resolve(t) {
                    out.push(Out::Open(ix.rows[i].rel.clone(), false));
                } else if t.starts_with("http") {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(t));
                }
            }
        }
        Value::File(i) => {
            if ui.add(egui::Label::new(RichText::new(&ix.rows[*i].basename).color(p.accent)).sense(Sense::click()).truncate()).clicked() {
                out.push(Out::Open(ix.rows[*i].rel.clone(), false));
            }
        }
        Value::List(l) => {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                for x in l {
                    egui::Frame::new().fill(p.hover).corner_radius(10.0).inner_margin(egui::Margin::symmetric(7, 1)).show(ui, |ui| value_ui(ui, x, ix, p, out));
                }
            });
        }
        Value::Str(s) if s.starts_with("http://") || s.starts_with("https://") => {
            ui.hyperlink_to(RichText::new(s).color(p.accent), s);
        }
        _ => {
            ui.add(egui::Label::new(fmt_value(v, ix)).truncate());
        }
    }
}

/// What was typed into a cell that is no longer shown: kept in sight, to copy or to dismiss.
fn draft_ui(ui: &mut egui::Ui, st: &mut BaseUi, p: &Pal) {
    let Some((path, key, text)) = &st.draft else { return };
    let mut dismiss = false;
    egui::Frame::new().stroke(Stroke::new(1.0, p.accent)).corner_radius(6.0).inner_margin(10.0).show(ui, |ui| {
        let note = path.file_stem().unwrap_or_default().to_string_lossy();
        ui.label(crate::i18n::tr("The cell being edited is no longer shown. What was typed for “{key}” of “{note}” was not saved:").replace("{key}", key).replace("{note}", &note));
        ui.label(RichText::new(text).monospace());
        ui.horizontal(|ui| {
            if ui.button(crate::i18n::tr("Copy")).clicked() {
                ui.ctx().copy_text(text.clone());
            }
            dismiss = ui.button(crate::i18n::tr("Dismiss")).clicked();
        });
    });
    if dismiss {
        st.draft = None;
    }
}

/// Draw the base. `embedded`: inside a note (no editing of the base itself). `keys`: the
/// keyboard works on this base (it is the active tab of the focused pane).
#[allow(clippy::too_many_arguments)]
pub fn show(ui: &mut egui::Ui, base: &mut Base, st: &mut BaseUi, ix: &Index, this: Option<usize>, folder: &str, p: &Pal, embedded: bool, keys: bool) -> Vec<Out> {
    if let Some(error) = &base.error {
        ui.label(error);
        return vec![];
    }
    let mut out = vec![];
    st.no_keys = !keys;
    st.view = st.view.min(base.views.len().saturating_sub(1));
    let vi = st.view;
    let res = run(base, vi, ix, this, st.search.as_deref().unwrap_or(""));
    // an editor whose cell is no longer shown (the note left the view or the group, the
    // column was hidden, another layout) is closed without a change to any note; what was
    // typed into it is kept as a draft
    if let Some((path, key, _)) = &st.edit {
        let is_table = !matches!(base.views[vi].kind.as_str(), "cards" | "list" | "map" | "kanban");
        let shown = |g: &Group| g.label == st.edit_group && !(g.key.is_some() && st.collapsed.contains(&g.label)) && g.rows.iter().any(|r| {
            let row = &ix.rows[r.row];
            row.rel == *path && res.cols.iter().any(|c| cell_key(row, c, embedded).as_ref() == Some(key))
        });
        if !is_table || !res.groups.iter().any(shown) {
            st.draft = st.edit.take().filter(|(_, _, text)| *text != st.edit_from).or(st.draft.take());
        }
    }
    if !embedded {
        history_keys(ui, st, &mut out);
    }
    let views = base.views.len();
    toolbar(ui, base, st, ix, &res, folder, p, embedded, &mut out);
    // a view was deleted: what is drawn below is the view that is shown now, not the one that went
    let (vi, res) = if base.views.len() < views {
        st.view = st.view.min(base.views.len().saturating_sub(1));
        (st.view, run(base, st.view, ix, this, st.search.as_deref().unwrap_or("")))
    } else {
        (vi, res)
    };
    summary_form(ui, base, st, p, &mut out);
    draft_ui(ui, st, p);
    for e in res.errors.iter().take(3) {
        ui.label(RichText::new(format!("⚠ {e}")).size(12.5).color(Color32::from_rgb(0xe0, 0x6c, 0x6c)));
    }
    ui.add_space(6.0);
    let view = base.views[vi].clone();
    match view.kind.as_str() {
        "cards" => grouped(ui, &res, st, p, |ui, _, g, st, out| cards(ui, base, &view, g, ix, st, p, out), &mut out),
        "list" => grouped(ui, &res, st, p, |ui, _, g, _, out| list(ui, base, &view, g, &res.cols, ix, p, out), &mut out),
        "map" => super::map::map(ui, base, &view, &res, ix, &mut st.map, p, embedded, &mut out),
        "kanban" => kanban(ui, base, &view, &res, ix, folder, p, embedded, &mut out),
        _ => {
            let mut changed = false;
            grouped(ui, &res, st, p, |ui, gi, g, st, out| {
                egui::ScrollArea::horizontal().id_salt("table-x").auto_shrink([false, true]).show(ui, |ui| changed |= table(ui, base, vi, gi, g, &res, ix, st, p, embedded, out));
            }, &mut out);
            if changed {
                out.push(Out::Save);
            }
        }
    }
    if res.total == 0 {
        ui.add_space(8.0);
        ui.label(RichText::new(crate::i18n::tr("No results")).color(p.muted));
    }
    out
}

/// Draw each group (with a collapsible heading when grouped).
fn grouped(ui: &mut egui::Ui, res: &Results, st: &mut BaseUi, p: &Pal, mut each: impl FnMut(&mut egui::Ui, usize, &Group, &mut BaseUi, &mut Vec<Out>), out: &mut Vec<Out>) {
    for (gi, g) in res.groups.iter().enumerate() {
        if g.key.is_some() {
            let open = !st.collapsed.contains(&g.label);
            ui.add_space(if gi == 0 { 2.0 } else { 12.0 });
            let r = ui.horizontal(|ui| {
                let (ir, _) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
                icons::draw(ui.painter(), ir, if open { "chev-down" } else { "chev-right" }, p.muted);
                ui.label(bold(RichText::new(if g.label.is_empty() { "None".to_string() } else { g.label.clone() }).size(15.0)));
                ui.label(RichText::new(g.rows.len().to_string()).color(p.faint));
                for s in g.summaries.iter().flatten() {
                    ui.label(RichText::new(s).size(12.5).color(p.muted));
                }
            });
            if ui.interact(r.response.rect, Id::new(("grp", gi, &g.label)), Sense::click()).clicked() {
                if !st.collapsed.remove(&g.label) {
                    st.collapsed.insert(g.label.clone());
                }
            }
            if !open {
                continue;
            }
        }
        ui.push_id(("group", gi), |ui| each(ui, gi, g, st, out));
    }
}

#[allow(clippy::too_many_arguments)]
fn toolbar(ui: &mut egui::Ui, base: &mut Base, st: &mut BaseUi, ix: &Index, res: &Results, folder: &str, p: &Pal, embedded: bool, out: &mut Vec<Out>) {
    let vi = st.view;
    let props = known_props(base, ix);
    let mut save = false;
    let mut filter_shown = false;
    let mut deleted = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        // view menu
        let view = base.views[vi].clone();
        let label = ui.painter().layout_no_wrap(format!("{}  ⌄", view.name), FontId::proportional(14.5), p.text);
        let (vrect, vr) = ui.allocate_exact_size(Vec2::new(label.size().x + 40.0, 28.0), Sense::click());
        if vr.hovered() {
            ui.painter().rect_filled(vrect, 5.0, p.hover);
        }
        icons::draw(ui.painter(), Rect::from_center_size(vrect.left_center() + Vec2::new(16.0, 0.0), Vec2::splat(16.0)), kind_icon(&view.kind), p.muted);
        ui.painter().galley(egui::pos2(vrect.left() + 32.0, vrect.center().y - label.size().y / 2.0), label, p.text);
        let vr = vr.on_hover_text(crate::i18n::tr("Views"));
        menu(&vr, |ui| {
            ui.set_min_width(260.0);
            for (i, v) in base.views.iter().enumerate() {
                let r = ui.horizontal(|ui| {
                    let (ir, _) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::hover());
                    icons::draw(ui.painter(), ir, kind_icon(&v.kind), p.muted);
                    ui.selectable_label(i == vi, &v.name)
                });
                if r.inner.clicked() {
                    st.view = i;
                    st.filter_buf = Default::default();
                }
            }
            if embedded {
                return;
            }
            ui.separator();
            ui.menu_button(crate::i18n::tr("+  Add view"), |ui| {
                for (k, label, _) in KINDS {
                    if ui.button(crate::i18n::tr(label)).clicked() {
                        let name = (1..).map(|n| if n == 1 { label.to_string() } else { format!("{label} {n}") }).find(|n| !base.views.iter().any(|v| v.name == *n)).unwrap();
                        let order = base.views[vi].order.clone();
                        base.edit(|h| {
                            if let Some(Yaml::Array(vs)) = h.get_mut(&ystring("views")) {
                                vs.push(new_view(k, &name, &order));
                            } else {
                                h.insert(ystring("views"), Yaml::Array(vec![new_view("table", "Table", &order), new_view(k, &name, &order)]));
                            }
                        });
                        st.view = base.views.len() - 1;
                        save = true;
                        ui.close();
                    }
                }
            });
            ui.separator();
            ui.label(RichText::new(crate::i18n::tr("View settings")).size(12.0).color(p.faint));
            egui::Grid::new("viewsettings").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
                ui.label(crate::i18n::tr("Name"));
                let mut name = view.name.clone();
                if ui.text_edit_singleline(&mut name).changed() {
                    base.edit_view(vi, |h| set_key(h, "name", Some(ystring(&name))));
                    save = true;
                }
                ui.end_row();
                ui.label(crate::i18n::tr("Layout"));
                egui::ComboBox::from_id_salt("layout").selected_text(KINDS.iter().find(|k| k.0 == view.kind).map_or("Table", |k| k.1)).show_ui(ui, |ui| {
                    for (k, label, _) in KINDS {
                        if ui.selectable_label(view.kind == k, label).clicked() {
                            base.edit_view(vi, |h| set_key(h, "type", Some(ystring(k))));
                            save = true;
                        }
                    }
                });
                ui.end_row();
                if view.kind == "table" {
                    let hs: Vec<(&str, &str)> = ROW_HEIGHTS.iter().map(|(k, l, _)| (*k, *l)).collect();
                    save |= opt_combo(ui, base, vi, &view, "Row height", "rowHeight", &hs, "short");
                }
                if view.kind == "list" {
                    save |= opt_combo(ui, base, vi, &view, "Markers", "markers", &[("bullet", "Bullets"), ("number", "Numbers"), ("none", "None")], "bullet");
                    save |= opt_combo(ui, base, vi, &view, "Indent properties", "indentProperties", &[("false", "Off"), ("true", "On")], "false");
                    ui.label(crate::i18n::tr("Separator"));
                    let mut sep = view.opt("separator").unwrap_or_else(|| ",".into());
                    if ui.add(egui::TextEdit::singleline(&mut sep).desired_width(40.0)).changed() {
                        base.edit_view(vi, |h| set_key(h, "separator", Some(ystring(&sep))));
                        save = true;
                    }
                    ui.end_row();
                }
                if view.kind == "cards" {
                    ui.label(crate::i18n::tr("Card size"));
                    let mut cs = view.opt_f("cardSize").unwrap_or(220.0);
                    if ui.add(egui::Slider::new(&mut cs, 140.0..=420.0).step_by(10.0)).changed() {
                        base.edit_view(vi, |h| set_key(h, "cardSize", Some(Yaml::Integer(cs as i64))));
                        save = true;
                    }
                    ui.end_row();
                    save |= opt_combo(ui, base, vi, &view, "Image fit", "imageFit", &[("cover", "Cover"), ("contain", "Contain")], "cover");
                    ui.label(crate::i18n::tr("Image aspect ratio"));
                    let mut ar = view.opt_f("imageAspectRatio").unwrap_or(1.0);
                    if ui.add(egui::Slider::new(&mut ar, 0.25..=2.0).step_by(0.05)).changed() {
                        base.edit_view(vi, |h| set_key(h, "imageAspectRatio", Some(Yaml::Real(format!("{ar:.2}")))));
                        save = true;
                    }
                    ui.end_row();
                }
                if view.kind == "map" {
                    save |= prop_combo(ui, base, vi, &view, &props, "Marker coordinates", "coordinates");
                    save |= prop_combo(ui, base, vi, &view, &props, "Marker color", "markerColor");
                    for (label, key, hint) in [("Center", "center", "lat, lng"), ("Default zoom", "defaultZoom", "1 – 18"), ("Embedded height", "mapHeight", "400"), ("Map tiles", "mapTiles", "https://…/{z}/{x}/{y}.png")] {
                        ui.label(label);
                        let mut v = view.opt(key).unwrap_or_default();
                        if ui.add(egui::TextEdit::singleline(&mut v).hint_text(hint).desired_width(170.0)).changed() {
                            base.edit_view(vi, |h| set_key(h, key, (!v.trim().is_empty()).then(|| ystring(v.trim()))));
                            st.map = None;
                            save = true;
                        }
                        ui.end_row();
                    }
                }
                if view.kind == "cards" || view.kind == "kanban" {
                    ui.label(crate::i18n::tr("Image property"));
                    egui::ComboBox::from_id_salt("image").selected_text(view.image.clone().unwrap_or_else(|| "None".into())).show_ui(ui, |ui| {
                        if ui.selectable_label(view.image.is_none(), "None").clicked() {
                            base.edit_view(vi, |h| set_key(h, "image", None));
                            save = true;
                        }
                        for pr in props.iter().filter(|p| p.starts_with("note.") || p.starts_with("formula.")) {
                            if ui.selectable_label(view.image.as_deref() == Some(pr.as_str()), base.label(pr)).clicked() {
                                base.edit_view(vi, |h| set_key(h, "image", Some(ystring(pr))));
                                save = true;
                            }
                        }
                    });
                    ui.end_row();
                }
            });
            if base.views.len() > 1 && ui.button(crate::i18n::tr("Delete view")).clicked() {
                base.edit(|h| {
                    if let Some(Yaml::Array(vs)) = h.get_mut(&ystring("views")) {
                        if let Some(at) = super::view_at(vs, vi) {
                            vs.remove(at);
                        }
                    }
                });
                st.view = 0;
                st.filter_buf = Default::default();
                (save, deleted) = (true, true);
                ui.close();
            }
        });
        if deleted {
            return; // `vi` and `res` are of the view that is gone: the rest of the toolbar comes with the next frame
        }
        // results
        let rr = ui.add(egui::Button::new(RichText::new(format!("{} result{}", res.total, if res.total == 1 { "" } else { "s" })).size(13.5).color(p.muted)).frame(false).min_size(Vec2::new(0.0, 28.0)));
        menu(&rr, |ui| {
            ui.set_min_width(220.0);
            if !embedded {
                ui.horizontal(|ui| {
                    ui.label(crate::i18n::tr("Limit"));
                    let mut lim = view.limit.unwrap_or(0) as i64;
                    if ui.add(egui::DragValue::new(&mut lim).range(0..=100_000)).on_hover_text(crate::i18n::tr("0 = no limit")).changed() {
                        base.edit_view(vi, |h| set_key(h, "limit", (lim > 0).then_some(Yaml::Integer(lim))));
                        save = true;
                    }
                });
                ui.separator();
            }
            if ui.button(crate::i18n::tr("Copy to clipboard")).clicked() {
                ui.ctx().copy_text(markdown_table(base, res, ix));
                ui.close();
            }
            if ui.button(crate::i18n::tr("Export CSV")).clicked() {
                out.push(Out::ExportCsv(csv(base, res, ix)));
                ui.close();
            }
        });
        if embedded {
            return;
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            if tool_btn(ui, "plus", "New note", false, p).clicked() {
                out.push(Out::NewNote(folder.to_string()));
            }
            if tool_btn(ui, "search", "Search", st.search.is_some(), p).clicked() {
                st.search = if st.search.is_some() { None } else { Some(String::new()) };
            }
            if let Some(q) = &mut st.search {
                let r = ui.add(egui::TextEdit::singleline(q).hint_text(crate::i18n::tr("Search…")).desired_width(160.0));
                if q.is_empty() && !r.has_focus() && !r.lost_focus() {
                    r.request_focus();
                }
            }
            // properties
            let pr = tool_btn(ui, "list", "Properties", false, p);
            menu(&pr, |ui| {
                ui.set_min_width(260.0);
                ui.label(RichText::new(crate::i18n::tr("Properties")).size(12.0).color(p.faint));
                let order = base.views[vi].order.clone();
                egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                    // shown first (in order, movable), then the rest
                    for (i, c) in order.iter().enumerate() {
                        ui.horizontal(|ui| {
                            let mut on = true;
                            if ui.checkbox(&mut on, base.label(c)).changed() {
                                let mut o = order.clone();
                                o.remove(i);
                                base.edit_view(vi, |h| set_key(h, "order", list_yaml(&o)));
                                save = true;
                            }
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if i + 1 < order.len() && ui.small_button("↓").clicked() {
                                    let mut o = order.clone();
                                    o.swap(i, i + 1);
                                    base.edit_view(vi, |h| set_key(h, "order", list_yaml(&o)));
                                    save = true;
                                }
                                if i > 0 && ui.small_button("↑").clicked() {
                                    let mut o = order.clone();
                                    o.swap(i, i - 1);
                                    base.edit_view(vi, |h| set_key(h, "order", list_yaml(&o)));
                                    save = true;
                                }
                            });
                        });
                    }
                    ui.separator();
                    for c in props.iter().filter(|c| !order.contains(c) && !(c.starts_with("note.") && order.contains(&c[5..].to_string()))) {
                        let mut on = false;
                        if ui.checkbox(&mut on, base.label(c)).changed() {
                            let mut o = order.clone();
                            o.push(c.clone());
                            base.edit_view(vi, |h| set_key(h, "order", list_yaml(&o)));
                            save = true;
                        }
                    }
                });
                ui.separator();
                match &mut st.new_formula {
                    None => {
                        if ui.button(crate::i18n::tr("+  Add formula")).clicked() {
                            st.new_formula = Some((String::new(), String::new()));
                        }
                    }
                    Some((name, src)) => {
                        ui.add(egui::TextEdit::singleline(name).hint_text(crate::i18n::tr("Formula name")));
                        ui.add(egui::TextEdit::singleline(src).hint_text("e.g. price / pages").font(egui::TextStyle::Monospace));
                        let parsed = expr::parse(src);
                        if let Err(e) = &parsed {
                            if !src.is_empty() {
                                ui.label(RichText::new(e).size(12.0).color(Color32::from_rgb(0xe0, 0x6c, 0x6c)));
                            }
                        }
                        let ok = !name.trim().is_empty() && parsed.is_ok();
                        let (n, s) = (name.trim().to_string(), src.clone());
                        let (mut do_save, mut do_cancel) = (false, false);
                        ui.horizontal(|ui| {
                            do_save = ui.add_enabled(ok, egui::Button::new(crate::i18n::tr("Save"))).clicked();
                            do_cancel = ui.button(crate::i18n::tr("Cancel")).clicked();
                        });
                        if do_save {
                            base.edit(|h| {
                                let f = h.entry(ystring("formulas")).or_insert_with(|| Yaml::Hash(Hash::new()));
                                if !matches!(f, Yaml::Hash(_)) {
                                    *f = Yaml::Hash(Hash::new());
                                }
                                if let Yaml::Hash(fh) = f {
                                    fh.insert(ystring(&n), ystring(&s));
                                }
                            });
                            let mut o = base.views[vi].order.clone();
                            o.push(format!("formula.{n}"));
                            base.edit_view(vi, |h| set_key(h, "order", list_yaml(&o)));
                            st.new_formula = None;
                            save = true;
                        } else if do_cancel {
                            st.new_formula = None;
                        }
                    }
                }
            });
            // filter
            let fr = tool_btn(ui, "filter", "Filter", base.filters.is_some() || base.views[vi].filters.is_some(), p);
            menu(&fr, |ui| {
                filter_shown = true;
                ui.set_min_width(420.0);
                for (slot, title) in [(0usize, "All views"), (1, "This view")] {
                    ui.label(bold(RichText::new(title).size(13.5)));
                    let current = if slot == 0 { base.filters.clone() } else { base.views[vi].filters.clone() };
                    if let Some(f) = super::filter_ui::editor(ui, &current, &mut st.filter_buf[slot], &props, base, p, slot) {
                        let y = f.map(|f| f.to_yaml());
                        if slot == 0 {
                            base.edit(|h| set_key(h, "filters", y));
                        } else {
                            base.edit_view(vi, |h| set_key(h, "filters", y));
                        }
                        save = true;
                    }
                    ui.add_space(8.0);
                }
                ui.label(RichText::new(crate::i18n::tr("“Formula…” adds a condition in the formula syntax, e.g. price / pages > 0.05.")).size(11.5).color(p.faint));
            });
            // group
            let gr = tool_btn(ui, "group", "Group", base.views[vi].group.is_some(), p);
            menu(&gr, |ui| {
                ui.set_min_width(260.0);
                let g = base.views[vi].group.clone();
                ui.horizontal(|ui| {
                    ui.label(crate::i18n::tr("Group by"));
                    egui::ComboBox::from_id_salt("groupby").selected_text(g.as_ref().map(|(p, _)| base.label(p)).unwrap_or_else(|| "None".into())).show_ui(ui, |ui| {
                        if ui.selectable_label(g.is_none(), "None").clicked() {
                            base.edit_view(vi, |h| set_key(h, "groupBy", None));
                            save = true;
                        }
                        for pr in &props {
                            if ui.selectable_label(g.as_ref().is_some_and(|(x, _)| x == pr), base.label(pr)).clicked() {
                                base.edit_view(vi, |h| set_key(h, "groupBy", group_yaml(&Some((pr.clone(), false)))));
                                save = true;
                            }
                        }
                    });
                });
                if let Some((pr, desc)) = g {
                    if ui.button(if desc { "Order: Z → A" } else { "Order: A → Z" }).clicked() {
                        base.edit_view(vi, |h| set_key(h, "groupBy", group_yaml(&Some((pr.clone(), !desc)))));
                        set_key_none(base, vi, "groupOrder");
                        save = true;
                    }
                    // manual order: move groups up and down
                    ui.separator();
                    ui.label(RichText::new(crate::i18n::tr("Group order")).size(12.0).color(p.faint));
                    let labels: Vec<String> = res.groups.iter().map(|g| g.label.clone()).collect();
                    let mut moved = None;
                    for (i, l) in labels.iter().enumerate() {
                        ui.horizontal(|ui| {
                            ui.label(if l.is_empty() { "None" } else { l });
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if i + 1 < labels.len() && ui.small_button("↓").clicked() {
                                    moved = Some((i, i + 1));
                                }
                                if i > 0 && ui.small_button("↑").clicked() {
                                    moved = Some((i, i - 1));
                                }
                            });
                        });
                    }
                    if let Some((a, b)) = moved {
                        let mut o = labels.clone();
                        o.swap(a, b);
                        let o: Vec<String> = o.into_iter().map(|l| if l.is_empty() { "null".into() } else { l }).collect();
                        base.edit_view(vi, |h| set_key(h, "groupOrder", list_yaml(&o)));
                        save = true;
                    }
                    if base.views[vi].group_order.is_some() && ui.button(crate::i18n::tr("Reset order")).clicked() {
                        set_key_none(base, vi, "groupOrder");
                        save = true;
                    }
                }
            });
            // sort
            let sr = tool_btn(ui, "sort", "Sort", !base.views[vi].sort.is_empty(), p);
            menu(&sr, |ui| {
                ui.set_min_width(280.0);
                let sort = base.views[vi].sort.clone();
                if sort.is_empty() {
                    ui.label(RichText::new(crate::i18n::tr("No sort; files keep vault order.")).color(p.muted));
                }
                for (i, (pr, desc)) in sort.iter().enumerate() {
                    ui.horizontal(|ui| {
                        ui.label(base.label(pr));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if tool_btn(ui, "close", "Remove sort", false, p).clicked() {
                                let mut s = sort.clone();
                                s.remove(i);
                                base.edit_view(vi, |h| set_key(h, "sort", sort_yaml(&s)));
                                save = true;
                            }
                            if ui.button(if *desc { "Z → A" } else { "A → Z" }).clicked() {
                                let mut s = sort.clone();
                                s[i].1 = !desc;
                                base.edit_view(vi, |h| set_key(h, "sort", sort_yaml(&s)));
                                save = true;
                            }
                        });
                    });
                }
                ui.separator();
                ui.menu_button(crate::i18n::tr("+  Add sort"), |ui| {
                    egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                        for pr in props.iter().filter(|p| !sort.iter().any(|(x, _)| x == *p)) {
                            if ui.button(base.label(pr)).clicked() {
                                let mut s = sort.clone();
                                s.push((pr.clone(), false));
                                base.edit_view(vi, |h| set_key(h, "sort", sort_yaml(&s)));
                                save = true;
                                ui.close();
                            }
                        }
                    });
                });
            });
        });
    });
    if !filter_shown && !deleted {
        st.filter_buf = Default::default();
    }
    if save {
        out.push(Out::Save);
    }
}

/// Table layout; returns true when the base definition changed.
#[allow(clippy::too_many_arguments)]
fn table(ui: &mut egui::Ui, base: &mut Base, vi: usize, gi: usize, g: &Group, res: &Results, ix: &Index, st: &mut BaseUi, p: &Pal, embedded: bool, out: &mut Vec<Out>) -> bool {
    use egui_extras::{Column, TableBuilder};
    let cols = &res.cols;
    let view = base.views[vi].clone();
    let mut changed = false;
    let row_h = view.opt("rowHeight").and_then(|k| ROW_HEIGHTS.iter().find(|h| h.0 == k)).map_or(30.0, |h| h.2);
    reconcile_sel(st, res, ix);
    table_keys(ui, gi, g, cols, ix, st, embedded, out);
    let mut editor_shown = false; // one editor, also where two columns show the same property
    let sel = st.sel.filter(|s| s.0 == gi).map(|(_, a, c)| ((a.0.min(c.0), a.1.min(c.1)), (a.0.max(c.0), a.1.max(c.1)), c));
    let has_summary = g.summaries.iter().any(|s| s.is_some());
    let mut tb = TableBuilder::new(ui).striped(false).resizable(true).vscroll(false).cell_layout(Layout::left_to_right(Align::Center));
    for c in cols {
        tb = tb.column(Column::initial(if c == "file.name" { 200.0 } else { 130.0 }).at_least(50.0).clip(true));
    }
    tb.header(30.0, |mut h| {
        for c in cols {
            h.col(|ui| {
                let sort = view.sort.first().filter(|(x, _)| x == c).map(|(_, d)| *d);
                let label = format!("{}{}", base.label(c), match sort {
                    Some(true) => "  ↓",
                    Some(false) => "  ↑",
                    None => "",
                });
                let r = ui.add(egui::Label::new(RichText::new(label).size(13.0).color(p.muted)).sense(Sense::click()).truncate());
                if embedded {
                    return;
                }
                if r.clicked() {
                    // click: sort by this column, again to reverse
                    let s = vec![(c.clone(), sort == Some(false))];
                    base.edit_view(vi, |h| set_key(h, "sort", sort_yaml(&s)));
                    changed = true;
                }
                r.context_menu(|ui| {
                    if ui.button(crate::i18n::tr("Sort A → Z")).clicked() {
                        base.edit_view(vi, |h| set_key(h, "sort", sort_yaml(&[(c.clone(), false)])));
                        changed = true;
                        ui.close();
                    }
                    if ui.button(crate::i18n::tr("Sort Z → A")).clicked() {
                        base.edit_view(vi, |h| set_key(h, "sort", sort_yaml(&[(c.clone(), true)])));
                        changed = true;
                        ui.close();
                    }
                    ui.menu_button(crate::i18n::tr("Summarize…"), |ui| {
                        let names: Vec<String> = SUMMARIES.iter().map(|s| s.to_string()).chain(base.custom_summaries.iter().map(|(k, _)| k.clone())).collect();
                        if ui.button(crate::i18n::tr("+  Add summary…")).clicked() {
                            st.new_summary = Some((c.clone(), String::new(), String::new()));
                            ui.close();
                        }
                        ui.separator();
                        for n in std::iter::once("None".to_string()).chain(names) {
                            if ui.button(&n).clicked() {
                                let mut sums: Vec<(String, String)> = view.summaries.iter().filter(|(k, _)| k != c).cloned().collect();
                                if n != "None" {
                                    sums.push((c.clone(), n.clone()));
                                }
                                base.edit_view(vi, |h| {
                                    let mut m = Hash::new();
                                    for (k, v) in &sums {
                                        m.insert(ystring(k), ystring(v));
                                    }
                                    set_key(h, "summaries", (!sums.is_empty()).then_some(Yaml::Hash(m)));
                                });
                                changed = true;
                                ui.close();
                            }
                        }
                    });
                    if ui.button(crate::i18n::tr("Hide column")).clicked() {
                        let o: Vec<String> = view.order.iter().filter(|x| *x != c).cloned().collect();
                        base.edit_view(vi, |h| set_key(h, "order", list_yaml(&o)));
                        changed = true;
                        ui.close();
                    }
                });
            });
        }
    })
    .body(|mut body| {
        for (ri, orow) in g.rows.iter().enumerate() {
            body.row(row_h, |mut r| {
                for (ci, c) in cols.iter().enumerate() {
                    r.col(|ui| {
                        let row = &ix.rows[orow.row];
                        let v = &orow.cells[ci];
                        // cell selection: click, shift-click extends
                        ui.style_mut().interaction.selectable_labels = false;
                        let cell_rect = ui.max_rect();
                        let hit = ui.interact(cell_rect, ui.id().with(("cell", orow.row, ci)), Sense::click());
                        if let Some(((r0, c0), (r1, c1), cur)) = sel {
                            if (r0..=r1).contains(&ri) && (c0..=c1).contains(&ci) {
                                ui.painter().rect_filled(cell_rect, 0.0, p.accent.gamma_multiply(0.16));
                            }
                            if cur == (ri, ci) {
                                ui.painter().rect_stroke(cell_rect.shrink(1.0), 2.0, Stroke::new(1.5, p.accent), egui::StrokeKind::Inside);
                            }
                        }
                        if hit.clicked() {
                            let shift = ui.input(|i| i.modifiers.shift);
                            let anchor = match st.sel {
                                Some((sg, a, _)) if shift && sg == gi => a,
                                _ => (ri, ci),
                            };
                            select(st, gi, g, cols, ix, anchor, (ri, ci));
                            ui.ctx().memory_mut(|m| m.stop_text_input());
                        }
                        if c == "file.name" || c == "file.basename" {
                            let rr = ui.add(egui::Label::new(RichText::new(&row.basename).color(p.text)).sense(Sense::click()).truncate());
                            if rr.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                                out.push(Out::Open(row.rel.clone(), ui.input(|i| i.modifiers.command)));
                            }
                            return;
                        }
                        let key = cell_key(row, c, embedded);
                        // editing this cell?
                        if let (Some((ep, ek, buf)), Some(k)) = (&mut st.edit, &key) {
                            if !editor_shown && *ep == row.rel && ek == k && st.edit_group == g.label {
                                editor_shown = true;
                                // its own id: the focus stays with it when the row moves
                                let te = ui.add(egui::TextEdit::singleline(buf).id(Id::new(("base-cell-edit", &g.label, &row.rel, k))).desired_width(f32::INFINITY));
                                if !te.has_focus() && !te.lost_focus() {
                                    te.request_focus();
                                }
                                if te.lost_focus() {
                                    let val = buf.trim().to_string();
                                    let new = (!val.is_empty()).then_some(val);
                                    let old = Some(editable_text(row, Some(k), v, ix)).filter(|s| !s.is_empty());
                                    if new != old {
                                        st.undo.push(vec![(row.rel.clone(), k.clone(), source_of(row, k).cloned(), new.clone())]);
                                        st.redo.clear();
                                        out.push(Out::SetProp(row.rel.clone(), k.clone(), new));
                                    }
                                    st.edit = None;
                                }
                                return;
                            }
                        }
                        if let (Value::Bool(b), Some(k)) = (v, &key) {
                            let mut b = *b;
                            if ui.checkbox(&mut b, "").changed() {
                                st.undo.push(vec![(row.rel.clone(), k.clone(), source_of(row, k).cloned(), Some(b.to_string()))]);
                                st.redo.clear();
                                // the box takes the click from the cell: select it here, so that undo has a table to go to
                                select(st, gi, g, cols, ix, (ri, ci), (ri, ci));
                                out.push(Out::SetProp(row.rel.clone(), k.clone(), Some(b.to_string())));
                            }
                            return;
                        }
                        let cell = ui.scope(|ui| value_ui(ui, v, ix, p, out)).response;
                        if let Some(k) = key.filter(|_| hit.double_clicked() || cell.double_clicked()) {
                            let text = editable_text(row, Some(&k), v, ix);
                            st.edit_from = text.clone();
                            st.edit = Some((row.rel.clone(), k, text));
                            st.edit_group = g.label.clone();
                        }
                    });
                }
            });
        }
        if has_summary {
            body.row(26.0, |mut r| {
                for s in &g.summaries {
                    r.col(|ui| {
                        if let Some(s) = s {
                            ui.label(RichText::new(s).size(12.5).color(p.muted));
                        }
                    });
                }
            });
        }
    });
    changed
}

/// A view option chosen from fixed values (one settings grid row).
#[allow(clippy::too_many_arguments)]
fn opt_combo(ui: &mut egui::Ui, base: &mut Base, vi: usize, view: &View, label: &str, key: &str, choices: &[(&str, &str)], default: &str) -> bool {
    let mut save = false;
    ui.label(label);
    let cur = view.opt(key).unwrap_or_else(|| default.to_string());
    egui::ComboBox::from_id_salt(key).selected_text(choices.iter().find(|c| c.0 == cur).map_or(cur.as_str(), |c| c.1).to_string()).show_ui(ui, |ui| {
        for (k, l) in choices {
            if ui.selectable_label(cur == *k, *l).clicked() {
                base.edit_view(vi, |h| set_key(h, key, Some(ystring(k))));
                save = true;
            }
        }
    });
    ui.end_row();
    save
}

/// A view option that names a property (one settings grid row).
fn prop_combo(ui: &mut egui::Ui, base: &mut Base, vi: usize, view: &View, props: &[String], label: &str, key: &str) -> bool {
    let mut save = false;
    ui.label(label);
    let cur = view.opt(key);
    egui::ComboBox::from_id_salt(key).selected_text(cur.as_deref().map(|c| base.label(c)).unwrap_or_else(|| "None".into())).show_ui(ui, |ui| {
        if ui.selectable_label(cur.is_none(), "None").clicked() {
            base.edit_view(vi, |h| set_key(h, key, None));
            save = true;
        }
        for pr in props.iter().filter(|p| p.starts_with("note.") || p.starts_with("formula.")) {
            if ui.selectable_label(cur.as_deref() == Some(pr.as_str()), base.label(pr)).clicked() {
                base.edit_view(vi, |h| set_key(h, key, Some(ystring(pr))));
                save = true;
            }
        }
    });
    ui.end_row();
    save
}

fn set_key_none(base: &mut Base, vi: usize, key: &str) {
    base.edit_view(vi, |h| set_key(h, key, None));
}

/// Form for a new custom summary (a formula over `values`).
fn summary_form(ui: &mut egui::Ui, base: &mut Base, st: &mut BaseUi, p: &Pal, out: &mut Vec<Out>) {
    let Some((col, name, src)) = &mut st.new_summary else { return };
    let mut done = false;
    egui::Frame::new().stroke(Stroke::new(1.0, p.border)).corner_radius(6.0).inner_margin(10.0).show(ui, |ui| {
        ui.label(bold(RichText::new(format!("New summary for “{}”", base.label(col))).size(13.5)));
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(name).hint_text(crate::i18n::tr("Name")).desired_width(140.0));
            ui.add(egui::TextEdit::singleline(src).hint_text("values.filter(value > 3).length").desired_width(280.0).font(egui::TextStyle::Monospace));
        });
        let parsed = expr::parse(src);
        if let (Err(e), false) = (&parsed, src.is_empty()) {
            ui.label(RichText::new(e).size(12.0).color(Color32::from_rgb(0xe0, 0x6c, 0x6c)));
        }
        ui.label(RichText::new(crate::i18n::tr("The formula sees the column's values as “values”.")).size(11.5).color(p.faint));
        ui.horizontal(|ui| {
            let ok = !name.trim().is_empty() && parsed.is_ok();
            if ui.add_enabled(ok, egui::Button::new(crate::i18n::tr("Save"))).clicked() {
                let (n, f, c) = (name.trim().to_string(), src.clone(), col.clone());
                base.edit(|h| {
                    let e = h.entry(ystring("summaries")).or_insert_with(|| Yaml::Hash(Hash::new()));
                    if !matches!(e, Yaml::Hash(_)) {
                        *e = Yaml::Hash(Hash::new());
                    }
                    if let Yaml::Hash(m) = e {
                        m.insert(ystring(&n), ystring(&f));
                    }
                });
                let vi = st.view;
                let mut sums: Vec<(String, String)> = base.views[vi].summaries.iter().filter(|(k, _)| *k != c).cloned().collect();
                sums.push((c, n));
                base.edit_view(vi, |h| {
                    let mut m = Hash::new();
                    for (k, v) in &sums {
                        m.insert(ystring(k), ystring(v));
                    }
                    set_key(h, "summaries", Some(Yaml::Hash(m)));
                });
                out.push(Out::Save);
                done = true;
            }
            if ui.button(crate::i18n::tr("Cancel")).clicked() {
                done = true;
            }
        });
    });
    if done {
        st.new_summary = None;
    }
}

/// Keyboard work on the selected cells: move, extend, copy, paste, clear, edit, undo.
#[allow(clippy::too_many_arguments)]
fn table_keys(ui: &mut egui::Ui, gi: usize, g: &Group, cols: &[String], ix: &Index, st: &mut BaseUi, embedded: bool, out: &mut Vec<Out>) {
    use egui::{Event, Key};
    let Some((sg, mut a, mut c)) = st.sel else { return };
    if sg != gi {
        return;
    }
    if [a, c].iter().any(|p| p.0 >= g.rows.len() || p.1 >= cols.len()) {
        // the cells are gone (the table shrank): no key may reach whatever is there now
        (st.sel, st.sel_ids) = (None, None);
        return;
    }
    if st.no_keys || st.edit.is_some() || ui.ctx().memory(|m| m.focused().is_some()) {
        return;
    }
    let (nr, nc) = (g.rows.len() as isize, cols.len() as isize);
    let handled = |e: &Event| match e {
        Event::Copy | Event::Paste(_) => true,
        Event::Key { key, pressed: true, modifiers, .. } => {
            matches!(key, Key::ArrowUp | Key::ArrowDown | Key::ArrowLeft | Key::ArrowRight | Key::Home | Key::End | Key::PageUp | Key::PageDown | Key::Tab | Key::Enter | Key::Escape | Key::Backspace | Key::Delete)
                || (modifiers.command && matches!(key, Key::A | Key::Z | Key::C))
                || (*key == Key::Space && (modifiers.shift || modifiers.ctrl))
        }
        _ => false,
    };
    let evs: Vec<Event> = ui.input_mut(|i| {
        let (mine, rest): (Vec<Event>, Vec<Event>) = std::mem::take(&mut i.events).into_iter().partition(|e| handled(e));
        i.events = rest;
        mine
    });
    // editable target for a cell: (note, property)
    let target = |r: usize, ci: usize| -> Option<(PathBuf, String)> {
        let row = &ix.rows[g.rows.get(r)?.row];
        Some((row.rel.clone(), cell_key(row, &cols[ci], embedded)?))
    };
    // what the property of a cell is now, for undo
    let before = |r: usize, key: &str| source_of(&ix.rows[g.rows[r].row], key).cloned();
    // a cell as it is edited and copied (see `editable_text`)
    let text = |r: usize, ci: usize, key: Option<&str>| editable_text(&ix.rows[g.rows[r].row], key, &g.rows[r].cells[ci], ix);
    let rect = |a: (usize, usize), c: (usize, usize)| ((a.0.min(c.0), a.1.min(c.1)), (a.0.max(c.0), a.1.max(c.1)));
    let apply = |st: &mut BaseUi, changes: Vec<Change>, out: &mut Vec<Out>| {
        if changes.is_empty() {
            return;
        }
        for (path, key, _, new) in &changes {
            out.push(Out::SetProp(path.clone(), key.clone(), new.clone()));
        }
        st.undo.push(changes);
        st.redo.clear();
    };
    for e in evs {
        match e {
            Event::Copy => {
                let ((r0, c0), (r1, c1)) = rect(a, c);
                let tsv: Vec<String> = (r0..=r1)
                    .map(|r| (c0..=c1).map(|ci| if cols[ci] == "file.name" { ix.rows[g.rows[r].row].basename.clone() } else { text(r, ci, target(r, ci).as_ref().map(|(_, k)| k.as_str())) }).collect::<Vec<_>>().join("\t"))
                    .collect();
                ui.ctx().copy_text(tsv.join("\n"));
            }
            Event::Paste(t) => {
                let ((r0, c0), _) = rect(a, c);
                let mut changes = vec![];
                for (i, line) in t.trim_end_matches('\n').split('\n').enumerate() {
                    for (j, val) in line.split('\t').enumerate() {
                        let (r, ci) = (r0 + i, c0 + j);
                        if r >= g.rows.len() || ci >= cols.len() {
                            continue;
                        }
                        if let Some((path, key)) = target(r, ci) {
                            let old = Some(text(r, ci, Some(&key))).filter(|s| !s.is_empty());
                            let new = Some(val.trim().to_string()).filter(|s| !s.is_empty());
                            if old != new {
                                let was = before(r, &key);
                                changes.push((path, key, was, new));
                            }
                        }
                    }
                }
                apply(st, changes, out);
            }
            Event::Key { key, modifiers: m, .. } => {
                let mv = |p: (usize, usize), dr: isize, dc: isize| (((p.0 as isize + dr).clamp(0, nr - 1)) as usize, ((p.1 as isize + dc).clamp(0, nc - 1)) as usize);
                let far = m.command && m.shift;
                let step = |k: Key| match k {
                    Key::ArrowUp => (-1, 0),
                    Key::ArrowDown => (1, 0),
                    Key::ArrowLeft => (0, -1),
                    _ => (0, 1),
                };
                match key {
                    Key::ArrowUp | Key::ArrowDown | Key::ArrowLeft | Key::ArrowRight => {
                        let (dr, dc) = step(key);
                        let n = if far { nr.max(nc) } else { 1 };
                        c = mv(c, dr * n, dc * n);
                        if !m.shift {
                            a = c;
                        }
                    }
                    Key::Home | Key::End => {
                        c.1 = if key == Key::Home { 0 } else { (nc - 1) as usize };
                        if !m.shift {
                            a = c;
                        }
                    }
                    Key::PageUp | Key::PageDown => {
                        c = mv(c, if key == Key::PageUp { -10 } else { 10 }, 0);
                        if !m.shift {
                            a = c;
                        }
                    }
                    Key::Tab => {
                        let i = (c.0 as isize * nc + c.1 as isize + if m.shift { -1 } else { 1 }).clamp(0, nr * nc - 1);
                        c = ((i / nc) as usize, (i % nc) as usize);
                        a = c;
                    }
                    Key::Escape => {
                        st.sel = None;
                        return;
                    }
                    Key::Enter => {
                        let v = &g.rows[c.0].cells[c.1];
                        match (v, target(c.0, c.1)) {
                            (Value::Bool(b), Some((path, k))) => {
                                let was = before(c.0, &k);
                                apply(st, vec![(path, k, was, Some((!b).to_string()))], out)
                            }
                            (_, Some((path, k))) => {
                                let t = text(c.0, c.1, Some(&k));
                                st.edit_from = t.clone();
                                st.edit = Some((path, k, t));
                                st.edit_group = g.label.clone();
                            }
                            _ if cols[c.1] == "file.name" => out.push(Out::Open(ix.rows[g.rows[c.0].row].rel.clone(), false)),
                            _ => {}
                        }
                    }
                    Key::Backspace | Key::Delete => {
                        let ((r0, c0), (r1, c1)) = rect(a, c);
                        let mut changes = vec![];
                        for r in r0..=r1 {
                            for ci in c0..=c1 {
                                if let Some((path, k)) = target(r, ci) {
                                    // whatever is there goes, also an empty list or text
                                    let old = before(r, &k);
                                    if old.is_some() {
                                        changes.push((path, k, old, None));
                                    }
                                }
                            }
                        }
                        apply(st, changes, out);
                    }
                    Key::A => {
                        a = (0, 0);
                        c = ((nr - 1) as usize, (nc - 1) as usize);
                    }
                    Key::C => {
                        // ⌘C without the menu bar (other systems deliver Event::Copy)
                    }
                    Key::Z => undo_redo(st, m.shift, out),
                    Key::Space if m.shift => {
                        a = (c.0, 0);
                        c = (c.0, (nc - 1) as usize);
                    }
                    Key::Space => {
                        a = (0, c.1);
                        c = ((nr - 1) as usize, c.1);
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
    if st.sel.is_some() && st.sel != Some((gi, a, c)) {
        select(st, gi, g, cols, ix, a, c);
    }
}

/// Cover image for a card: attachment link, URL, or a hex color.
fn card_image(ui: &mut egui::Ui, v: &Value, ix: &Index, size: Vec2, p: &Pal, vault: &std::path::Path, cover: bool) {
    let (r, _) = ui.allocate_exact_size(size, Sense::hover());
    let text = display(ix, v);
    if let Some(hex) = text.strip_prefix('#').filter(|h| h.len() == 6 && u32::from_str_radix(h, 16).is_ok()) {
        let n = u32::from_str_radix(hex, 16).unwrap();
        ui.painter().rect_filled(r, egui::CornerRadius { nw: 8, ne: 8, sw: 0, se: 0 }, Color32::from_rgb((n >> 16) as u8, (n >> 8) as u8, n as u8));
        return;
    }
    let target = match v {
        Value::Link(t, _) => ix.resolve(t),
        Value::Str(s) => ix.resolve(s),
        Value::List(l) => l.first().and_then(|x| if let Value::Link(t, _) | Value::Str(t) = x { ix.resolve(t) } else { None }),
        _ => None,
    };
    let uri = match target.filter(|i| crate::md::is_image(&ix.rows[*i].path)) {
        Some(i) => Some(format!("file://{}", vault.join(&ix.rows[i].rel).display())),
        None => Some(text.clone()).filter(|t| t.starts_with("http://") || t.starts_with("https://")),
    };
    match uri {
        Some(uri) => {
            let img = egui::Image::new(uri).corner_radius(egui::CornerRadius { nw: 8, ne: 8, sw: 0, se: 0 });
            // cover: crop to fill; contain: fit inside
            let isz = img.load_for_size(ui.ctx(), size).ok().and_then(|t| t.size());
            match (isz, cover) {
                (Some(isz), true) => {
                    let (ia, ba) = (isz.x / isz.y.max(1.0), size.x / size.y.max(1.0));
                    let uv = if ia > ba {
                        let w = ba / ia;
                        Rect::from_min_max(egui::pos2(0.5 - w / 2.0, 0.0), egui::pos2(0.5 + w / 2.0, 1.0))
                    } else {
                        let h = ia / ba;
                        Rect::from_min_max(egui::pos2(0.0, 0.5 - h / 2.0), egui::pos2(1.0, 0.5 + h / 2.0))
                    };
                    ui.put(r, img.uv(uv).fit_to_exact_size(size).maintain_aspect_ratio(false));
                }
                _ => {
                    ui.painter().rect_filled(r, egui::CornerRadius { nw: 8, ne: 8, sw: 0, se: 0 }, p.code_bg);
                    ui.put(r, img.fit_to_exact_size(size));
                }
            }
        }
        None => {
            ui.painter().rect_filled(r, egui::CornerRadius { nw: 8, ne: 8, sw: 0, se: 0 }, p.hover);
        }
    }
}

thread_local! {
    static VAULT: std::cell::RefCell<std::path::PathBuf> = Default::default();
}

/// Where attachments for card images live (set by the app before drawing).
pub fn set_vault(v: &std::path::Path) {
    VAULT.with(|x| *x.borrow_mut() = v.to_path_buf());
}

#[allow(clippy::too_many_arguments)]
fn card(ui: &mut egui::Ui, base: &Base, view: &View, cols: &[String], orow: &OutRow, ix: &Index, width: f32, p: &Pal, out: &mut Vec<Out>) {
    let row = &ix.rows[orow.row];
    let frame = egui::Frame::new().fill(p.side).stroke(Stroke::new(1.0, p.border)).corner_radius(8.0);
    let r = frame
        .show(ui, |ui| ui.vertical(|ui| {
            ui.set_width(width);
            if let Some(img) = &view.image {
                let mut env = Env { ix, row: orow.row, this: None, formulas: &base.formulas, vars: vec![], depth: 0 };
                let v = env.eval(&prop_expr(img)).unwrap_or(Value::Null);
                let vault = VAULT.with(|x| x.borrow().clone());
                let ratio = view.opt_f("imageAspectRatio").unwrap_or(1.0).clamp(0.1, 3.0);
                card_image(ui, &v, ix, Vec2::new(width, width * ratio), p, &vault, view.opt("imageFit").as_deref() != Some("contain"));
            }
            egui::Frame::new().inner_margin(10.0).show(ui, |ui| {
                ui.set_width(width - 20.0);
                ui.add(egui::Label::new(bold(RichText::new(&row.basename).size(14.5))).truncate());
                for (ci, c) in cols.iter().enumerate() {
                    if c == "file.name" || orow.cells[ci].is_empty() {
                        continue;
                    }
                    ui.add_space(4.0);
                    ui.label(RichText::new(base.label(c)).size(11.5).color(p.faint));
                    value_ui(ui, &orow.cells[ci], ix, p, out);
                }
            });
        }))
        .response;
    if ui.interact(r.rect, Id::new(("card", orow.row)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
        out.push(Out::Open(row.rel.clone(), false));
    }
}

#[allow(clippy::too_many_arguments)]
fn cards(ui: &mut egui::Ui, base: &Base, view: &View, g: &Group, ix: &Index, _st: &mut BaseUi, p: &Pal, out: &mut Vec<Out>) {
    let cols: Vec<String> = if view.order.is_empty() { vec!["file.name".into()] } else { view.order.clone() };
    // rows of cards as wide as the visible area (the base scrolls sideways for wide tables)
    let w = view.opt_f("cardSize").unwrap_or(220.0).clamp(100.0, 600.0);
    let visible = ui.clip_rect().right().min(ui.max_rect().right()) - ui.cursor().left();
    let per_row = ((visible + 12.0) / (w + 14.0)).floor().max(1.0) as usize;
    ui.spacing_mut().item_spacing.y = 12.0;
    for chunk in g.rows.chunks(per_row) {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            for orow in chunk {
                ui.push_id(orow.row, |ui| card(ui, base, view, &cols, orow, ix, w, p, out));
            }
        });
    }
}

fn list(ui: &mut egui::Ui, base: &Base, view: &View, g: &Group, cols: &[String], ix: &Index, p: &Pal, out: &mut Vec<Out>) {
    let markers = view.opt("markers").unwrap_or_else(|| "bullet".into());
    let indent = view.opt_bool("indentProperties");
    let sep = view.opt("separator").unwrap_or_else(|| ",".into());
    // the first property is the list item; the others follow it
    let first = cols.first().cloned().unwrap_or_else(|| "file.name".into());
    for (n, orow) in g.rows.iter().enumerate() {
        let row = &ix.rows[orow.row];
        ui.horizontal(|ui| {
            ui.add_space(6.0);
            match markers.as_str() {
                "number" => {
                    ui.add_sized([24.0, 22.0], egui::Label::new(RichText::new(format!("{}.", n + 1)).color(p.muted)));
                }
                "none" => {}
                _ => {
                    let (r, _) = ui.allocate_exact_size(Vec2::new(14.0, 22.0), Sense::hover());
                    ui.painter().circle_filled(r.left_center() + Vec2::new(3.0, 0.0), 2.5, p.faint);
                }
            }
            if first == "file.name" || first == "file.basename" {
                if ui.add(egui::Label::new(RichText::new(&row.basename).color(p.accent)).sense(Sense::click())).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    out.push(Out::Open(row.rel.clone(), false));
                }
            } else if let Some(v) = orow.cells.first() {
                let r = ui.add(egui::Label::new(RichText::new(fmt_value(v, ix)).color(p.accent)).sense(Sense::click()));
                if r.clicked() {
                    out.push(Out::Open(row.rel.clone(), false));
                }
            }
            if !indent {
                let rest: Vec<String> = cols.iter().enumerate().skip(1).map(|(i, _)| fmt_value(&orow.cells[i], ix)).filter(|s| !s.is_empty()).collect();
                if !rest.is_empty() {
                    ui.label(RichText::new(rest.join(&format!("{} ", sep.trim_end()))).color(p.muted));
                }
            }
        });
        if indent {
            for (i, c) in cols.iter().enumerate().skip(1) {
                let v = fmt_value(&orow.cells[i], ix);
                if v.is_empty() {
                    continue;
                }
                ui.horizontal(|ui| {
                    ui.add_space(34.0);
                    ui.label(RichText::new(format!("{}:", base.label(c))).color(p.faint));
                    value_ui(ui, &orow.cells[i], ix, p, out);
                });
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn kanban(ui: &mut egui::Ui, base: &Base, view: &View, res: &Results, ix: &Index, folder: &str, p: &Pal, embedded: bool, out: &mut Vec<Out>) {
    let Some((gprop, _)) = &view.group else {
        ui.label(RichText::new(crate::i18n::tr("A Kanban view needs a property to group by. Open Group in the toolbar and choose one.")).color(p.muted));
        return;
    };
    // embedded in a note the board is read only: no new cards, none dragged; a card still opens its note
    let key = note_key(gprop).filter(|_| !embedded);
    let cols: Vec<String> = if view.order.is_empty() { vec!["file.name".into()] } else { view.order.clone() };
    egui::ScrollArea::horizontal().id_salt("kanban").show(ui, |ui| {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            for (gi, g) in res.groups.iter().enumerate() {
                let label = if g.label.is_empty() { "None".to_string() } else { g.label.clone() };
                let frame = egui::Frame::new().fill(p.code_bg).corner_radius(10.0).inner_margin(10.0);
                let column = |ui: &mut egui::Ui| ui.vertical(|ui| {
                    ui.set_width(250.0);
                    ui.horizontal(|ui| {
                        ui.label(bold(RichText::new(&label).size(14.5)));
                        ui.label(RichText::new(g.rows.len().to_string()).color(p.faint));
                        if key.is_some() {
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if tool_btn(ui, "plus", "New note in this column", false, p).clicked() {
                                    out.push(Out::NewNote(format!("{folder}\u{1}{}\u{1}{}", key.clone().unwrap(), g.label)));
                                }
                            });
                        }
                    });
                    ui.add_space(6.0);
                    for orow in &g.rows {
                        ui.push_id((gi, orow.row), |ui| {
                            if embedded {
                                card(ui, base, view, &cols, orow, ix, 250.0, p, out);
                            } else {
                                ui.dnd_drag_source(Id::new(("kcard", gi, orow.row)), orow.row, |ui| card(ui, base, view, &cols, orow, ix, 250.0, p, out));
                            }
                        });
                        ui.add_space(6.0);
                    }
                    ui.allocate_space(Vec2::new(250.0, 30.0));
                });
                let dropped = if embedded {
                    frame.show(ui, column);
                    None
                } else {
                    ui.dnd_drop_zone::<usize, _>(frame, column).1
                };
                if let (Some(row), Some(k)) = (dropped, &key) {
                    let path = ix.rows[*row].rel.clone();
                    if ix.rows[*row].ext == "md" {
                        out.push(Out::SetProp(path, k.clone(), (!g.label.is_empty()).then(|| g.label.clone())));
                    }
                }
            }
        });
    });
    let _ = Align2::CENTER_CENTER;
    let _ = FontId::default();
}

fn cell_text(v: &Value, ix: &Index) -> String {
    fmt_value(v, ix)
}

pub fn markdown_table(base: &Base, res: &Results, ix: &Index) -> String {
    let mut s = format!("| {} |\n|{}|\n", res.cols.iter().map(|c| base.label(c)).collect::<Vec<_>>().join(" | "), res.cols.iter().map(|_| " --- ").collect::<Vec<_>>().join("|"));
    for g in &res.groups {
        for r in &g.rows {
            let cells: Vec<String> = r.cells.iter().enumerate().map(|(i, v)| if res.cols[i] == "file.name" { format!("[[{}]]", ix.rows[r.row].basename) } else { cell_text(v, ix).replace('|', "\\|") }).collect();
            s.push_str(&format!("| {} |\n", cells.join(" | ")));
        }
    }
    s
}

pub fn csv(base: &Base, res: &Results, ix: &Index) -> String {
    let q = |s: String| if s.contains([',', '"', '\n']) { format!("\"{}\"", s.replace('"', "\"\"")) } else { s };
    let mut s = res.cols.iter().map(|c| q(base.label(c))).collect::<Vec<_>>().join(",") + "\n";
    for g in &res.groups {
        for r in &g.rows {
            let cells: Vec<String> = r.cells.iter().enumerate().map(|(i, v)| q(if res.cols[i] == "file.name" { ix.rows[r.row].basename.clone() } else { display(ix, v) })).collect();
            s.push_str(&(cells.join(",") + "\n"));
        }
    }
    s
}

#[cfg(test)]
pub(crate) mod list_regressions;
