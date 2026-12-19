//! Drawing a base: toolbar (views, results, sort, group, filter, properties, search, new)
//! and the table, cards, list and kanban layouts.
use super::expr::{Index, Value, display};
use super::work::{Computed, Extra, Heights, Kept, Live};
use super::*;
// the state of a shown base, what is done to it and what it asks for are the core's
use super::shown::{Cells, LAYOUTS, Op};
pub use super::shown::{Change, Out, Shown as BaseUi};
// (the tests of this view look at cells as the core does)
#[cfg(test)]
use super::shown::{cell_key, edit_text};
// what a cell shows, and the exports, are the core's
use super::table::{Cover, fmt_value, head};
pub use super::table::{csv, markdown_table};
use crate::icons;
use crate::md::{Pal, bold};
use eframe::egui::{
    self, Align, Align2, Color32, FontId, Id, Layout, PopupCloseBehavior, Rect, RichText, Sense,
    Stroke, Vec2,
};
#[cfg(test)]
use std::path::{Path, PathBuf};
use std::sync::Arc;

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
            egui::Event::Key {
                key: egui::Key::Z,
                pressed: true,
                modifiers,
                ..
            } if modifiers.command => {
                todo.push(modifiers.shift);
                false
            }
            _ => true,
        })
    });
    for redo in todo {
        st.undo_redo(redo, out);
    }
}

const ROW_HEIGHTS: [(&str, &str, f32); 4] = [
    ("short", "Short", 30.0),
    ("medium", "Medium", 46.0),
    ("tall", "Tall", 70.0),
    ("extra", "Extra tall", 100.0),
];

#[test]
fn editing_a_base_cell_preserves_commas_inside_list_items() {
    let (vault, mut app) = crate::extras::review_tests::Vault::open(
        "base-list-edit",
        &[(
            "Trip.md",
            b"---\ncities: [\"Berlin, Germany\", Paris]\n---\nbody",
        )],
    );
    let ix = app.core.vault.base_index();
    let (key, value) = &ix.rows[0].props[0];
    assert_eq!(key, "cities");
    let original = edit_text(value, &ix);
    let edited = original.replace("Paris", "Rome");
    assert_ne!(edited, original);
    // Undo sends the original editor text back through the same SetProp action.
    for (input, last) in [(edited, "Rome"), (original, "Paris")] {
        app.base_outs(
            vec![Out::SetProp("Trip.md".into(), key.clone(), Some(input))],
            None,
            &mut vec![],
        );
        let disk = std::fs::read_to_string(vault.0.join("Trip.md")).unwrap();
        let yaml = disk
            .strip_prefix("---\n")
            .unwrap()
            .split_once("\n---")
            .unwrap()
            .0;
        let doc = yaml_rust2::YamlLoader::load_from_str(yaml).unwrap();
        let cities = doc[0]["cities"].as_vec().unwrap();
        assert_eq!(
            cities.iter().map(|v| v.as_str()).collect::<Vec<_>>(),
            [Some("Berlin, Germany"), Some(last)]
        );
    }
}

fn kind_icon(k: &str) -> &'static str {
    match k {
        "cards" => "cards",
        "list" => "list",
        "kanban" => "kanban",
        "map" => "globe",
        _ => "table",
    }
}

fn tool_btn(ui: &mut egui::Ui, icon: &str, tip: &str, on: bool, p: &Pal) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(Vec2::splat(28.0), Sense::click());
    if resp.hovered() || on {
        ui.painter().rect_filled(r, 5.0, p.hover);
    }
    icons::draw(
        ui.painter(),
        r,
        icon,
        if on || resp.hovered() {
            p.text
        } else {
            p.muted
        },
    );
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
        .close_behavior(if inner_popup {
            PopupCloseBehavior::IgnoreClicks
        } else {
            PopupCloseBehavior::CloseOnClickOutside
        })
        .show(add)
        .map(|r| r.inner);
    ctx.data_mut(|d| d.insert_temp(key, open));
    r
}

/// Draw a value; links and file names are clickable.
fn value_ui(ui: &mut egui::Ui, v: &Value, ix: &Index, p: &Pal, out: &mut Vec<Out>) {
    match v {
        Value::Link(t, _) => {
            let r = ui.add(
                egui::Label::new(RichText::new(display(ix, v)).color(p.accent))
                    .sense(Sense::click())
                    .truncate(),
            );
            if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                if let Some(i) = ix.resolve(t) {
                    out.push(Out::Open(ix.rows[i].rel.clone(), false));
                } else if t.starts_with("http") {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(t));
                }
            }
        }
        Value::File(i) => {
            if ui
                .add(
                    egui::Label::new(RichText::new(&ix.rows[*i].basename).color(p.accent))
                        .sense(Sense::click())
                        .truncate(),
                )
                .clicked()
            {
                out.push(Out::Open(ix.rows[*i].rel.clone(), false));
            }
        }
        Value::List(l) => {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                for x in l {
                    egui::Frame::new()
                        .fill(p.hover)
                        .corner_radius(10.0)
                        .inner_margin(egui::Margin::symmetric(7, 1))
                        .show(ui, |ui| value_ui(ui, x, ix, p, out));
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
    let Some((path, key, text)) = &st.draft else {
        return;
    };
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

#[cfg(test)]
thread_local! {
    /// rows of base tables built (`table`), for the tests that count them
    pub static ROWS_BUILT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// The room the results of a base take while they are computed, where they were never drawn.
const COMPUTING_H: f32 = 120.0;

/// Draw the base. `ix`: the index of the vault, None while it is read. `embedded`: inside a
/// note (no editing of the base itself). `keys`: the keyboard works on this base (it is the
/// active tab of the focused pane). `kept`: what was computed for it, kept until what it was
/// computed from changes; while its results are computed (on a thread, in a large vault) the
/// toolbar is drawn, and below it the base says so in the room its results took; an open
/// editor of a cell stays where it was, and the keys wait for them (`work::Waiting`).
#[allow(clippy::too_many_arguments)]
pub fn show(
    ui: &mut egui::Ui,
    base: &mut Base,
    st: &mut BaseUi,
    ix: Option<&Arc<Index>>,
    this: Option<usize>,
    folder: &str,
    p: &Pal,
    embedded: bool,
    keys: bool,
    kept: &mut Kept,
) -> Vec<Out> {
    if let Some(error) = &base.error {
        ui.label(error);
        return vec![];
    }
    let mut out = vec![];
    st.view = st.view.min(base.views.len().saturating_sub(1));
    let vi = st.view;
    let ctx = ui.ctx().clone();
    let search = st.search.as_deref().unwrap_or("");
    let got = ix.and_then(|ix| kept.results(&ctx, base, vi, ix, this, search));
    // (only the menus of a base in its own tab offer properties)
    let props = match ix {
        Some(ix) if !embedded => kept.props(&ctx, base, ix),
        _ => None,
    };
    // an editor whose cell is no longer shown is closed; what was typed into it is kept as a draft
    if let (Some(got), Some(ix)) = (&got, ix) {
        st.settle(base, &got.res, ix, embedded);
    }
    let views = base.views.len();
    let props = props.as_deref().map_or(&[][..], Vec::as_slice);
    // (what is copied or exported: the results that are current, not those shown while the
    // view is computed again)
    let current = got.as_ref().filter(|g| g.current).zip(ix);
    let view_before = st.view;
    toolbar(
        ui,
        base,
        st,
        got.as_ref().map(|g| &*g.res),
        current.map(|(g, ix)| (&*g.res, &**ix)),
        props,
        folder,
        p,
        embedded,
        &mut out,
    );
    // another view picked, the base changed in its toolbar: the keys that waited were for
    // what was shown before, and are dropped
    if st.view != view_before || out.iter().any(|o| matches!(o, Out::Save)) {
        super::work::drop_keys(&ctx);
    }
    // a view was deleted: what is drawn below is the view that is shown now, not the one that went
    let (vi, got) = if base.views.len() < views {
        st.view = st.view.min(base.views.len().saturating_sub(1));
        let search = st.search.as_deref().unwrap_or("");
        let got = ix.and_then(|ix| kept.results(&ctx, base, st.view, ix, this, search));
        (st.view, got)
    } else {
        (vi, got)
    };
    // The keyboard of a base in its tab, where nothing else has the focus (its cell editor
    // may): while its results are not current it waits, in order, and is then given to it
    // as it comes (`work::Waiting`); embedded, it is not taken meanwhile (nothing to copy).
    // (After the toolbar: a field of it that took the focus in this frame has the keys.)
    let fresh = got.as_ref().is_some_and(|g| g.current);
    let editor = kept.live.editor.map(|(id, _)| id);
    let owner = kept.owner.filter(|_| {
        keys && !embedded && ctx.memory(|m| m.focused().is_none_or(|f| Some(f) == editor))
    });
    if let Some(owner) = owner {
        super::work::sort_keys(ui, owner, !fresh);
    }
    st.no_keys = !keys || !fresh;
    if !embedded {
        history_keys(ui, st, &mut out);
    }
    summary_form(ui, base, st, p, &mut out);
    draft_ui(ui, st, p);
    let top = ui.cursor().top();
    // where the results are drawn in sight (and the editor of a cell): presses of the pointer
    // there wait with the keys (`work::hook`)
    let results = |ui: &egui::Ui, live: &Live| {
        let c = ui.clip_rect();
        let r = Rect::from_min_max(egui::pos2(c.left(), top.max(c.top())), c.max);
        live.editor.map_or(r, |(_, e)| r.union(e))
    };
    let (Some(Computed { res, extra, .. }), Some(ix)) = (got, ix) else {
        let room = kept.room.unwrap_or(COMPUTING_H);
        crate::loads::waiting(ui, room, crate::i18n::tr("Computing…"), p);
        keep_editor(ui, st, &kept.live);
        if let Some(owner) = owner {
            let at = results(ui, &kept.live);
            super::work::has_keys(&ctx, owner, editor, at, true);
        }
        return out;
    };
    let ix: &Index = ix;
    // (set again where the editor is drawn)
    kept.live.editor = None;
    for e in res.errors.iter().take(3) {
        ui.label(
            RichText::new(format!("⚠ {e}"))
                .size(12.5)
                .color(Color32::from_rgb(0xe0, 0x6c, 0x6c)),
        );
    }
    ui.add_space(6.0);
    let view = base.views[vi].clone();
    match view.kind.as_str() {
        "cards" => grouped(
            ui,
            &res,
            st,
            p,
            None,
            |ui, _, g, _, out| cards(ui, base, &view, g, ix, &extra, p, out),
            &mut out,
        ),
        "list" => grouped(
            ui,
            &res,
            st,
            p,
            None,
            |ui, _, g, _, out| list(ui, base, &view, g, &res.cols, ix, p, out),
            &mut out,
        ),
        "map" => super::map::map(
            ui,
            base,
            &view,
            extra.pins.as_deref(),
            ix,
            &mut st.map,
            p,
            embedded,
            &mut out,
        ),
        "kanban" => kanban(
            ui,
            base,
            &view,
            (&res, &extra),
            ix,
            folder,
            p,
            embedded,
            &mut out,
        ),
        _ => {
            let mut changed = false;
            let live = &mut kept.live;
            grouped(
                ui,
                &res,
                st,
                p,
                Some(&mut kept.heights),
                |ui, gi, g, st, out| {
                    egui::ScrollArea::horizontal()
                        .id_salt("table-x")
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            let at = (vi, gi, g);
                            changed |= table(ui, base, at, &res, ix, st, live, p, embedded, out)
                        });
                },
                &mut out,
            );
            if changed {
                out.push(Out::Save);
            }
        }
    }
    if res.total == 0 {
        ui.add_space(8.0);
        ui.label(RichText::new(crate::i18n::tr("No results")).color(p.muted));
    }
    kept.room = Some(ui.min_rect().bottom() - top);
    // (what was done now, an edit or an undo, is computed before the next key is given,
    // where it is computed on a thread; in the frame, it is computed when the next is given)
    if let Some(owner) = owner {
        let changed = !out.is_empty() && super::work::computed_on_a_thread(ix);
        let at = results(ui, &kept.live);
        super::work::has_keys(
            &ctx,
            owner,
            kept.live.editor.map(|(id, _)| id),
            at,
            !fresh || changed,
        );
    }
    out
}

/// Whether `e` is a key the selected cells of a table take (`table_keys`).
fn table_key(e: &egui::Event) -> bool {
    use egui::{Event, Key};
    match e {
        Event::Copy | Event::Paste(_) => true,
        Event::Key {
            key,
            pressed: true,
            modifiers,
            ..
        } => {
            matches!(
                key,
                Key::ArrowUp
                    | Key::ArrowDown
                    | Key::ArrowLeft
                    | Key::ArrowRight
                    | Key::Home
                    | Key::End
                    | Key::PageUp
                    | Key::PageDown
                    | Key::Tab
                    | Key::Enter
                    | Key::Escape
                    | Key::Backspace
                    | Key::Delete
            ) || (modifiers.command && matches!(key, Key::A | Key::Z | Key::C))
                || (*key == Key::Space && (modifiers.shift || modifiers.ctrl))
        }
        _ => false,
    }
}

/// While the results of a table are computed (after an edit of a cell, in a large vault),
/// the editor of a cell that is open stays where it was drawn, with what was typed into it,
/// and keeps the focus where nothing else took it: the keys typed meanwhile wait for the
/// results (`work::Waiting`) and then come to it.
fn keep_editor(ui: &mut egui::Ui, st: &mut BaseUi, live: &Live) {
    let (Some((_, _, buf)), Some((id, rect))) = (&mut st.edit, live.editor) else {
        return;
    };
    let te = ui.put(
        rect,
        egui::TextEdit::singleline(buf)
            .id(id)
            .desired_width(f32::INFINITY),
    );
    if !te.has_focus() && ui.ctx().memory(|m| m.focused().is_none()) {
        te.request_focus();
    }
}

/// Draw each group (with a collapsible heading when grouped). `heights`: where given, a group
/// out of sight whose height is known (from when it was last drawn, as it is now) takes that
/// height and is not built; the group of the selected cells or of the open editor is always
/// built (it takes their keys).
fn grouped(
    ui: &mut egui::Ui,
    res: &Arc<Results>,
    st: &mut BaseUi,
    p: &Pal,
    heights: Option<&mut Heights>,
    mut each: impl FnMut(&mut egui::Ui, usize, &Group, &mut BaseUi, &mut Vec<Out>),
    out: &mut Vec<Out>,
) {
    let width = ui.available_width();
    let mut heights = heights.map(|h| h.of(res, width));
    let clip = ui.clip_rect();
    for (gi, g) in res.groups.iter().enumerate() {
        let open = g.key.is_none() || !st.collapsed.contains(&g.label);
        let top = ui.cursor().top();
        let busy =
            st.sel.is_some_and(|s| s.0 == gi) || (st.edit.is_some() && st.edit_group == g.label);
        let known = heights
            .as_ref()
            .and_then(|h| h.get(gi).copied().flatten())
            .filter(|&(was_open, _)| was_open == open)
            .map(|(_, h)| h);
        if let Some(h) = known
            && !busy
            && (top + h < clip.top() || top > clip.bottom())
        {
            // (as tall as it is drawn, and as far from what follows)
            ui.allocate_exact_size(Vec2::new(0.0, h), Sense::hover());
            continue;
        }
        'draw: {
            if g.key.is_some() {
                ui.add_space(if gi == 0 { 2.0 } else { 12.0 });
                let r = ui.horizontal(|ui| {
                    let (ir, _) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
                    icons::draw(
                        ui.painter(),
                        ir,
                        if open { "chev-down" } else { "chev-right" },
                        p.muted,
                    );
                    ui.label(bold(
                        RichText::new(if g.label.is_empty() {
                            "None".to_string()
                        } else {
                            g.label.clone()
                        })
                        .size(15.0),
                    ));
                    ui.label(RichText::new(g.rows.len().to_string()).color(p.faint));
                    for s in g.summaries.iter().flatten() {
                        ui.label(RichText::new(s).size(12.5).color(p.muted));
                    }
                });
                if ui
                    .interact(
                        r.response.rect,
                        Id::unique(("grp", gi, &g.label)),
                        Sense::click(),
                    )
                    .clicked()
                {
                    st.fold(&g.label);
                }
                if !open {
                    break 'draw;
                }
            }
            ui.push_id(("group", gi), |ui| each(ui, gi, g, st, out));
        }
        if let Some(h) = heights.as_mut().and_then(|h| h.get_mut(gi)) {
            *h = Some((open, ui.min_rect().bottom() - top));
        }
    }
}

/// The toolbar. `res`: the results of the view, None while they are computed; `current`:
/// those that are current, with the index (what is copied and exported); `props`: the
/// properties the menus offer (none while they are computed, and none embedded).
#[allow(clippy::too_many_arguments)]
fn toolbar(
    ui: &mut egui::Ui,
    base: &mut Base,
    st: &mut BaseUi,
    res: Option<&Results>,
    current: Option<(&Results, &Index)>,
    props: &[String],
    folder: &str,
    p: &Pal,
    embedded: bool,
    out: &mut Vec<Out>,
) {
    let vi = st.view;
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
            let mut picked = None;
            for (i, v) in base.views.iter().enumerate() {
                let r = ui.horizontal(|ui| {
                    let (ir, _) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::hover());
                    icons::draw(ui.painter(), ir, kind_icon(&v.kind), p.muted);
                    ui.selectable_label(i == vi, &v.name)
                });
                if r.inner.clicked() {
                    picked = Some(i);
                }
            }
            if let Some(i) = picked {
                st.apply(base, Op::Show(i));
            }
            if embedded {
                return;
            }
            ui.separator();
            ui.menu_button(crate::i18n::tr("+  Add view"), |ui| {
                for (k, label) in LAYOUTS {
                    if ui.button(crate::i18n::tr(label)).clicked() {
                        save |= st.apply(base, Op::AddView(k.into()));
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
                    save |= st.apply(base, Op::RenameView(name));
                }
                ui.end_row();
                ui.label(crate::i18n::tr("Layout"));
                egui::ComboBox::from_id_salt("layout").selected_text(LAYOUTS.iter().find(|k| k.0 == view.kind).map_or("Table", |k| k.1)).show_ui(ui, |ui| {
                    for (k, label) in LAYOUTS {
                        if ui.selectable_label(view.kind == k, label).clicked() {
                            save |= st.apply(base, Op::Layout(k.into()));
                        }
                    }
                });
                ui.end_row();
                if view.kind == "table" {
                    let hs: Vec<(&str, &str)> = ROW_HEIGHTS.iter().map(|(k, l, _)| (*k, *l)).collect();
                    save |= opt_combo(ui, &view, "Row height", "rowHeight", &hs, "short").is_some_and(|op| st.apply(base, op));
                }
                if view.kind == "list" {
                    save |= opt_combo(ui, &view, "Markers", "markers", &[("bullet", "Bullets"), ("number", "Numbers"), ("none", "None")], "bullet").is_some_and(|op| st.apply(base, op));
                    save |= opt_combo(ui, &view, "Indent properties", "indentProperties", &[("false", "Off"), ("true", "On")], "false").is_some_and(|op| st.apply(base, op));
                    ui.label(crate::i18n::tr("Separator"));
                    let mut sep = view.opt("separator").unwrap_or_else(|| ",".into());
                    if ui.add(egui::TextEdit::singleline(&mut sep).desired_width(40.0)).changed() {
                        save |= st.apply(base, Op::Opt { key: "separator".into(), value: Some(sep) });
                    }
                    ui.end_row();
                }
                if view.kind == "cards" {
                    ui.label(crate::i18n::tr("Card size"));
                    let mut cs = view.opt_f("cardSize").unwrap_or(220.0);
                    if ui.add(egui::Slider::new(&mut cs, 140.0..=420.0).step_by(10.0)).changed() {
                        save |= st.apply(base, Op::CardSize(cs));
                    }
                    ui.end_row();
                    save |= opt_combo(ui, &view, "Image fit", "imageFit", &[("cover", "Cover"), ("contain", "Contain")], "cover").is_some_and(|op| st.apply(base, op));
                    ui.label(crate::i18n::tr("Image aspect ratio"));
                    let mut ar = view.opt_f("imageAspectRatio").unwrap_or(1.0);
                    if ui.add(egui::Slider::new(&mut ar, 0.25..=2.0).step_by(0.05)).changed() {
                        save |= st.apply(base, Op::ImageRatio(ar));
                    }
                    ui.end_row();
                }
                if view.kind == "map" {
                    save |= prop_combo(ui, base, &view, props, "Marker coordinates", "coordinates").is_some_and(|op| st.apply(base, op));
                    save |= prop_combo(ui, base, &view, props, "Marker color", "markerColor").is_some_and(|op| st.apply(base, op));
                    for (label, key, hint) in [("Center", "center", "lat, lng"), ("Default zoom", "defaultZoom", "1 – 18"), ("Embedded height", "mapHeight", "400"), ("Map tiles", "mapTiles", "https://…/{z}/{x}/{y}.png")] {
                        ui.label(label);
                        let mut v = view.opt(key).unwrap_or_default();
                        if ui.add(egui::TextEdit::singleline(&mut v).hint_text(hint).desired_width(170.0)).changed() {
                            // (the map opens again as the view then says)
                            save |= st.apply(base, Op::Opt { key: key.into(), value: Some(v.trim().to_string()).filter(|v| !v.is_empty()) });
                        }
                        ui.end_row();
                    }
                }
                if view.kind == "cards" || view.kind == "kanban" {
                    ui.label(crate::i18n::tr("Image property"));
                    egui::ComboBox::from_id_salt("image").selected_text(view.image.clone().unwrap_or_else(|| "None".into())).show_ui(ui, |ui| {
                        if ui.selectable_label(view.image.is_none(), "None").clicked() {
                            save |= st.apply(base, Op::Opt { key: "image".into(), value: None });
                        }
                        for pr in props.iter().filter(|p| p.starts_with("note.") || p.starts_with("formula.")) {
                            if ui.selectable_label(view.image.as_deref() == Some(pr.as_str()), base.label(pr)).clicked() {
                                save |= st.apply(base, Op::Opt { key: "image".into(), value: Some(pr.clone()) });
                            }
                        }
                    });
                    ui.end_row();
                }
            });
            if base.views.len() > 1 && ui.button(crate::i18n::tr("Delete view")).clicked() {
                deleted = st.apply(base, Op::DeleteView);
                save |= deleted;
                ui.close();
            }
        });
        if deleted {
            return; // `vi` and `res` are of the view that is gone: the rest of the toolbar comes with the next frame
        }
        // results
        // (results shown while they are computed again, for another second or day, are not
        // counted as current: the count says they are being computed)
        let count = current.map_or_else(|| crate::i18n::tr("Computing…").to_string(), |(res, _)| format!("{} result{}", res.total, if res.total == 1 { "" } else { "s" }));
        let rr = ui.add(egui::Button::new(RichText::new(count).size(13.5).color(p.muted)).frame(false).min_size(Vec2::new(0.0, 28.0)));
        menu(&rr, |ui| {
            ui.set_min_width(220.0);
            if !embedded {
                ui.horizontal(|ui| {
                    ui.label(crate::i18n::tr("Limit"));
                    let mut lim = view.limit.unwrap_or(0) as i64;
                    if ui.add(egui::DragValue::new(&mut lim).range(0..=100_000)).on_hover_text(crate::i18n::tr("0 = no limit")).changed() {
                        save |= st.apply(base, Op::Limit(lim.max(0) as usize));
                    }
                });
                ui.separator();
            }
            // (while the results are computed, or computed again for another second or day, there
            // is nothing to copy yet)
            if ui.add_enabled(current.is_some(), egui::Button::new(crate::i18n::tr("Copy to clipboard"))).clicked()
                && let Some((res, ix)) = current
            {
                ui.ctx().copy_text(markdown_table(base, res, ix));
                ui.close();
            }
            if ui.add_enabled(current.is_some(), egui::Button::new(crate::i18n::tr("Export CSV"))).clicked()
                && let Some((res, ix)) = current
            {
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
                                save |= st.apply(base, Op::HideProp(i));
                            }
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if i + 1 < order.len() && ui.small_button("↓").clicked() {
                                    save |= st.apply(base, Op::MoveProp { from: i, to: i + 1 });
                                }
                                if i > 0 && ui.small_button("↑").clicked() {
                                    save |= st.apply(base, Op::MoveProp { from: i, to: i - 1 });
                                }
                            });
                        });
                    }
                    ui.separator();
                    for c in props.iter().filter(|c| !order.contains(c) && !(c.starts_with("note.") && order.contains(&c[5..].to_string()))) {
                        let mut on = false;
                        if ui.checkbox(&mut on, base.label(c)).changed() {
                            save |= st.apply(base, Op::ShowProp(c.clone()));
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
                        if let Err(e) = &parsed
                            && !src.is_empty() {
                                ui.label(RichText::new(e).size(12.0).color(Color32::from_rgb(0xe0, 0x6c, 0x6c)));
                            }
                        let ok = !name.trim().is_empty() && parsed.is_ok();
                        let (n, s) = (name.trim().to_string(), src.clone());
                        let (mut do_save, mut do_cancel) = (false, false);
                        ui.horizontal(|ui| {
                            do_save = ui.add_enabled(ok, egui::Button::new(crate::i18n::tr("Save"))).clicked();
                            do_cancel = ui.button(crate::i18n::tr("Cancel")).clicked();
                        });
                        if do_save {
                            st.new_formula = None;
                            save |= st.apply(base, Op::Formula { name: n, source: s });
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
                    if let Some(filter) = super::filter_ui::editor(ui, &current, &mut st.filter_buf[slot], props, base, p, slot) {
                        save |= st.apply(base, Op::Filter { all_views: slot == 0, filter });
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
                            save |= st.apply(base, Op::Group(None));
                        }
                        for pr in props {
                            if ui.selectable_label(g.as_ref().is_some_and(|(x, _)| x == pr), base.label(pr)).clicked() {
                                save |= st.apply(base, Op::Group(Some(pr.clone())));
                            }
                        }
                    });
                });
                if let Some((_, desc)) = g {
                    if ui.button(if desc { "Order: Z → A" } else { "Order: A → Z" }).clicked() {
                        save |= st.apply(base, Op::FlipGroup);
                    }
                    // manual order: move groups up and down
                    ui.separator();
                    ui.label(RichText::new(crate::i18n::tr("Group order")).size(12.0).color(p.faint));
                    let labels: Vec<String> = res.map_or_else(Vec::new, |res| res.groups.iter().map(|g| g.label.clone()).collect());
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
                    if let Some((from, to)) = moved {
                        save |= st.apply(base, Op::MoveGroup { labels, from, to });
                    }
                    if base.views[vi].group_order.is_some() && ui.button(crate::i18n::tr("Reset order")).clicked() {
                        save |= st.apply(base, Op::ResetGroups);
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
                                save |= st.apply(base, Op::RemoveSort(i));
                            }
                            if ui.button(if *desc { "Z → A" } else { "A → Z" }).clicked() {
                                save |= st.apply(base, Op::FlipSort(i));
                            }
                        });
                    });
                }
                ui.separator();
                ui.menu_button(crate::i18n::tr("+  Add sort"), |ui| {
                    egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                        for pr in props.iter().filter(|p| !sort.iter().any(|(x, _)| x == *p)) {
                            if ui.button(base.label(pr)).clicked() {
                                save |= st.apply(base, Op::AddSort(pr.clone()));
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
fn table(
    ui: &mut egui::Ui,
    base: &mut Base,
    (vi, gi, g): (usize, usize, &Group),
    res: &Results,
    ix: &Index,
    st: &mut BaseUi,
    live: &mut Live,
    p: &Pal,
    embedded: bool,
    out: &mut Vec<Out>,
) -> bool {
    use egui_extras::{Column, TableBuilder};
    let cols = &res.cols;
    let view = base.views[vi].clone();
    let mut changed = false;
    let row_h = view
        .opt("rowHeight")
        .and_then(|k| ROW_HEIGHTS.iter().find(|h| h.0 == k))
        .map_or(30.0, |h| h.2);
    st.reconcile(res, ix);
    table_keys(ui, gi, g, cols, ix, st, embedded, out);
    let cells = Cells {
        gi,
        group: g,
        cols,
        ix,
        embedded,
    };
    let mut editor_shown = false; // one editor, also where two columns show the same property
    let sel = st.sel.filter(|s| s.0 == gi).map(|(_, a, c)| {
        (
            (a.0.min(c.0), a.1.min(c.1)),
            (a.0.max(c.0), a.1.max(c.1)),
            c,
        )
    });
    let has_summary = g.summaries.iter().any(|s| s.is_some());
    // the row of the open editor, drawn wherever it is: its field keeps the focus and the
    // keys typed into it
    let edited = st
        .edit
        .as_ref()
        .filter(|_| st.edit_group == g.label)
        .and_then(|(path, _, _)| g.rows.iter().position(|r| ix.rows[r.row].rel == *path));
    let mut tb = TableBuilder::new(ui)
        .striped(false)
        .resizable(true)
        .vscroll(false)
        .cell_layout(Layout::left_to_right(Align::Center));
    for c in cols {
        tb = tb.column(
            Column::initial(if c == "file.name" { 200.0 } else { 130.0 })
                .at_least(50.0)
                .clip(true),
        );
    }
    tb.header(30.0, |mut h| {
        for c in cols {
            h.col(|ui| {
                let label = head(base, &view, c);
                let r = ui.add(
                    egui::Label::new(RichText::new(label).size(13.0).color(p.muted))
                        .sense(Sense::click())
                        .truncate(),
                );
                if embedded {
                    return;
                }
                if r.clicked() {
                    // click: sort by this column, again to reverse
                    changed |= st.apply(base, Op::ToggleSort(c.clone()));
                }
                r.context_menu(|ui| {
                    if ui.button(crate::i18n::tr("Sort A → Z")).clicked() {
                        changed |= st.apply(
                            base,
                            Op::SortBy {
                                prop: c.clone(),
                                desc: false,
                            },
                        );
                        ui.close();
                    }
                    if ui.button(crate::i18n::tr("Sort Z → A")).clicked() {
                        changed |= st.apply(
                            base,
                            Op::SortBy {
                                prop: c.clone(),
                                desc: true,
                            },
                        );
                        ui.close();
                    }
                    ui.menu_button(crate::i18n::tr("Summarize…"), |ui| {
                        let names: Vec<String> = SUMMARIES
                            .iter()
                            .map(|s| s.to_string())
                            .chain(base.custom_summaries.iter().map(|(k, _)| k.clone()))
                            .collect();
                        if ui.button(crate::i18n::tr("+  Add summary…")).clicked() {
                            st.new_summary = Some((c.clone(), String::new(), String::new()));
                            ui.close();
                        }
                        ui.separator();
                        for n in std::iter::once("None".to_string()).chain(names) {
                            if ui.button(&n).clicked() {
                                changed |= st.apply(
                                    base,
                                    Op::Summary {
                                        prop: c.clone(),
                                        name: Some(n).filter(|n| n != "None"),
                                    },
                                );
                                ui.close();
                            }
                        }
                    });
                    if ui.button(crate::i18n::tr("Hide column")).clicked() {
                        changed |= st.apply(base, Op::HideColumn(c.clone()));
                        ui.close();
                    }
                });
            });
        }
    })
    .body(|mut body| {
        // (the ids of the cells are their own: not those of the rows the table counts, which
        // the rows passed over change)
        let cell_id = body.ui_mut().scope_id().with("cell");
        // one row of the group
        let mut row_ui = |mut r: egui_extras::TableRow<'_, '_>, ri: usize| {
            #[cfg(test)]
            ROWS_BUILT.set(ROWS_BUILT.get() + 1);
            let orow = &g.rows[ri];
            for (ci, c) in cols.iter().enumerate() {
                r.col(|ui| {
                    // (all in the cell has ids of its row of the index and its column: not of
                    // its place among the rows drawn, which another row has when the table
                    // scrolled between a press and its release)
                    let id = cell_id.with((orow.row, ci));
                    ui.scope_builder(egui::UiBuilder::new().scope_id(id), |ui| {
                        let row = &ix.rows[orow.row];
                        let v = &orow.cells[ci];
                        // cell selection: click, shift-click extends
                        ui.style_mut().interaction.selectable_labels = false;
                        let cell_rect = ui.max_rect();
                        let hit = ui.interact(cell_rect, id.with("hit"), Sense::click());
                        if let Some(((r0, c0), (r1, c1), cur)) = sel {
                            if (r0..=r1).contains(&ri) && (c0..=c1).contains(&ci) {
                                ui.painter().rect_filled(
                                    cell_rect,
                                    0.0,
                                    p.accent.gamma_multiply(0.16),
                                );
                            }
                            if cur == (ri, ci) {
                                ui.painter().rect_stroke(
                                    cell_rect.shrink(1.0),
                                    2.0,
                                    Stroke::new(1.5, p.accent),
                                    egui::StrokeKind::Inside,
                                );
                            }
                        }
                        if hit.clicked() {
                            let shift = ui.input(|i| i.modifiers.shift);
                            let anchor = match st.sel {
                                Some((sg, a, _)) if shift && sg == gi => a,
                                _ => (ri, ci),
                            };
                            st.select(&cells, anchor, (ri, ci));
                            ui.ctx().memory_mut(|m| m.stop_text_input());
                        }
                        if c == "file.name" || c == "file.basename" {
                            let rr = ui.add(
                                egui::Label::new(RichText::new(&row.basename).color(p.text))
                                    .sense(Sense::click())
                                    .truncate(),
                            );
                            if rr.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                                out.push(Out::Open(
                                    row.rel.clone(),
                                    ui.input(|i| i.modifiers.command),
                                ));
                            }
                            return;
                        }
                        let key = cells.key((ri, ci));
                        // editing this cell?
                        if let Some(k) = &key
                            && !editor_shown
                            && st.edits(&cells, ri, k)
                            && let Some((_, _, buf)) = &mut st.edit
                        {
                            editor_shown = true;
                            // its own id: the focus stays with it when the row moves
                            let id = Id::unique(("base-cell-edit", &g.label, &row.rel, k));
                            let te = ui.add(
                                egui::TextEdit::singleline(buf)
                                    .id(id)
                                    .desired_width(f32::INFINITY),
                            );
                            live.editor = Some((id, te.rect));
                            if !te.has_focus() && !te.lost_focus() {
                                te.request_focus();
                            }
                            if te.lost_focus() {
                                st.commit(&cells, (ri, ci), out);
                            }
                            return;
                        }
                        if let (Value::Bool(b), true) = (v, key.is_some()) {
                            let mut b = *b;
                            if ui.checkbox(&mut b, "").changed() {
                                // (the box takes the click from the cell: the core selects it, so that undo has a table to go to)
                                st.check(&cells, (ri, ci), out);
                            }
                            return;
                        }
                        let cell = ui.scope(|ui| value_ui(ui, v, ix, p, out)).response;
                        if hit.double_clicked() || cell.double_clicked() {
                            st.open_editor(&cells, (ri, ci));
                        }
                    });
                });
            }
        };
        let summary_ui = |mut r: egui_extras::TableRow<'_, '_>| {
            for s in &g.summaries {
                r.col(|ui| {
                    if let Some(s) = s {
                        ui.label(RichText::new(s).size(12.5).color(p.muted));
                    }
                });
            }
        };
        // the rows in sight only (and the one of the open editor), those above and below
        // them passed over by their height: as many and as high as they are drawn, so that
        // the table is as tall as it is wherever it is scrolled to. The clip rectangle says
        // which, of the tab or of the note the base is in (no scroll box of its own).
        let rows = g.rows.len();
        let (top, clip, gap) = {
            let ui = body.ui_mut();
            (
                ui.max_rect().top(),
                ui.clip_rect(),
                ui.spacing().item_spacing.y,
            )
        };
        let step = row_h + gap;
        let first = (((clip.top() - top) / step).floor().max(0.0) as usize).min(rows);
        let end = (((clip.bottom() - top) / step).ceil().max(0.0) as usize).clamp(first, rows);
        let mut drawn: Vec<usize> = (first..end).collect();
        if let Some(e) = edited.filter(|e| !(first..end).contains(e)) {
            drawn.insert(drawn.partition_point(|&ri| ri < e), e);
        }
        let pass = |body: &mut egui_extras::TableBody<'_>, n: usize| {
            if n > 0 {
                // (one empty cell as high as the rows: a row advances by its height and the gap)
                body.row(n as f32 * step - gap, |mut r| {
                    r.col(|_| {});
                });
            }
        };
        let mut next = 0;
        for ri in drawn {
            pass(&mut body, ri - next);
            body.row(row_h, |r| row_ui(r, ri));
            next = ri + 1;
        }
        pass(&mut body, rows - next);
        if has_summary {
            body.row(26.0, summary_ui);
        }
    });
    changed
}

/// A view option chosen from fixed values (one settings grid row): the choice that was made.
fn opt_combo(
    ui: &mut egui::Ui,
    view: &View,
    label: &str,
    key: &str,
    choices: &[(&str, &str)],
    default: &str,
) -> Option<Op> {
    let mut op = None;
    ui.label(label);
    let cur = view.opt(key).unwrap_or_else(|| default.to_string());
    egui::ComboBox::from_id_salt(key)
        .selected_text(
            choices
                .iter()
                .find(|c| c.0 == cur)
                .map_or(cur.as_str(), |c| c.1)
                .to_string(),
        )
        .show_ui(ui, |ui| {
            for (k, l) in choices {
                if ui.selectable_label(cur == *k, *l).clicked() {
                    op = Some(Op::Opt {
                        key: key.into(),
                        value: Some(k.to_string()),
                    });
                }
            }
        });
    ui.end_row();
    op
}

/// A view option that names a property (one settings grid row): the choice that was made.
fn prop_combo(
    ui: &mut egui::Ui,
    base: &Base,
    view: &View,
    props: &[String],
    label: &str,
    key: &str,
) -> Option<Op> {
    let mut op = None;
    ui.label(label);
    let cur = view.opt(key);
    egui::ComboBox::from_id_salt(key)
        .selected_text(
            cur.as_deref()
                .map(|c| base.label(c))
                .unwrap_or_else(|| "None".into()),
        )
        .show_ui(ui, |ui| {
            if ui.selectable_label(cur.is_none(), "None").clicked() {
                op = Some(Op::Opt {
                    key: key.into(),
                    value: None,
                });
            }
            for pr in props
                .iter()
                .filter(|p| p.starts_with("note.") || p.starts_with("formula."))
            {
                if ui
                    .selectable_label(cur.as_deref() == Some(pr.as_str()), base.label(pr))
                    .clicked()
                {
                    op = Some(Op::Opt {
                        key: key.into(),
                        value: Some(pr.clone()),
                    });
                }
            }
        });
    ui.end_row();
    op
}

/// Form for a new custom summary (a formula over `values`).
fn summary_form(ui: &mut egui::Ui, base: &mut Base, st: &mut BaseUi, p: &Pal, out: &mut Vec<Out>) {
    let Some((col, name, src)) = &mut st.new_summary else {
        return;
    };
    let mut done = false;
    let mut made = None;
    egui::Frame::new()
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(6.0)
        .inner_margin(10.0)
        .show(ui, |ui| {
            ui.label(bold(
                RichText::new(format!("New summary for “{}”", base.label(col))).size(13.5),
            ));
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(name)
                        .hint_text(crate::i18n::tr("Name"))
                        .desired_width(140.0),
                );
                ui.add(
                    egui::TextEdit::singleline(src)
                        .hint_text("values.filter(value > 3).length")
                        .desired_width(280.0)
                        .font(egui::TextStyle::Monospace),
                );
            });
            let parsed = expr::parse(src);
            if let (Err(e), false) = (&parsed, src.is_empty()) {
                ui.label(
                    RichText::new(e)
                        .size(12.0)
                        .color(Color32::from_rgb(0xe0, 0x6c, 0x6c)),
                );
            }
            ui.label(
                RichText::new(crate::i18n::tr(
                    "The formula sees the column's values as “values”.",
                ))
                .size(11.5)
                .color(p.faint),
            );
            ui.horizontal(|ui| {
                let ok = !name.trim().is_empty() && parsed.is_ok();
                if ui
                    .add_enabled(ok, egui::Button::new(crate::i18n::tr("Save")))
                    .clicked()
                {
                    made = Some(Op::NewSummary {
                        prop: col.clone(),
                        name: name.trim().to_string(),
                        formula: src.clone(),
                    });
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
    if made.is_some_and(|op| st.apply(base, op)) {
        out.push(Out::Save);
    }
}

/// Keyboard work on the selected cells: move, extend, copy, paste, clear, edit, undo.
#[allow(clippy::too_many_arguments)]
fn table_keys(
    ui: &mut egui::Ui,
    gi: usize,
    g: &Group,
    cols: &[String],
    ix: &Index,
    st: &mut BaseUi,
    embedded: bool,
    out: &mut Vec<Out>,
) {
    use super::shown::Key as Cell;
    use egui::{Event, Key};
    let cells = Cells {
        gi,
        group: g,
        cols,
        ix,
        embedded,
    };
    // (a selection whose cells are gone is dropped there: no key may reach whatever is there now)
    if !st.selected_in(&cells) {
        return;
    }
    if st.no_keys || st.edit.is_some() || ui.ctx().memory(|m| m.focused().is_some()) {
        return;
    }
    let evs: Vec<Event> = ui.input_mut(|i| {
        let (mine, rest): (Vec<Event>, Vec<Event>) = std::mem::take(&mut i.events)
            .into_iter()
            .partition(table_key);
        i.events = rest;
        mine
    });
    // each as what it does to the selected cells
    let keys = evs.into_iter().filter_map(|e| match e {
        Event::Copy => Some(Cell::Copy),
        Event::Paste(t) => Some(Cell::Paste(t)),
        Event::Key {
            key, modifiers: m, ..
        } => {
            // with ⌘ and Shift an arrow goes as far as the table does
            let far = if m.command && m.shift { isize::MAX } else { 1 };
            let step = |rows: isize, cols: isize| {
                Some(Cell::Move {
                    rows,
                    cols,
                    extend: m.shift,
                })
            };
            match key {
                Key::ArrowUp => step(-far, 0),
                Key::ArrowDown => step(far, 0),
                Key::ArrowLeft => step(0, -far),
                Key::ArrowRight => step(0, far),
                Key::Home => step(0, -isize::MAX),
                Key::End => step(0, isize::MAX),
                Key::PageUp => step(-10, 0),
                Key::PageDown => step(10, 0),
                Key::Tab => Some(Cell::Next { back: m.shift }),
                Key::Escape => Some(Cell::Leave),
                Key::Enter => Some(Cell::Enter),
                Key::Backspace | Key::Delete => Some(Cell::Clear),
                Key::A => Some(Cell::All),
                Key::Z => Some(Cell::Undo { redo: m.shift }),
                Key::Space if m.shift => Some(Cell::Row),
                Key::Space => Some(Cell::Column),
                // ⌘C without the menu bar (other systems deliver Event::Copy)
                _ => None,
            }
        }
        _ => None,
    });
    if let Some(text) = st.keys(&cells, keys.collect(), out) {
        ui.ctx().copy_text(text);
    }
}

/// Cover image for a card: an attachment, a picture on the web, or a color.
fn card_image(
    ui: &mut egui::Ui,
    cover: &Cover,
    size: Vec2,
    p: &Pal,
    vault: &std::path::Path,
    fill: bool,
) {
    let (r, _) = ui.allocate_exact_size(size, Sense::hover());
    let round = egui::CornerRadius {
        nw: 8,
        ne: 8,
        sw: 0,
        se: 0,
    };
    let uri = match cover {
        Cover::File(rel) => crate::md::file_uri(&vault.join(rel)),
        Cover::Url(url) => url.clone(),
        Cover::Color(_) | Cover::Blank => {
            let fill = if let Cover::Color([red, green, blue]) = cover {
                Color32::from_rgb(*red, *green, *blue)
            } else {
                p.hover
            };
            ui.painter().rect_filled(r, round, fill);
            return;
        }
    };
    let img = egui::Image::new(uri).corner_radius(round);
    // cover: crop to fill; contain: fit inside
    let isz = img
        .load_for_size(ui.ctx(), size)
        .ok()
        .and_then(|t| t.size());
    match (isz, fill) {
        (Some(isz), true) => {
            let (ia, ba) = (isz.x / isz.y.max(1.0), size.x / size.y.max(1.0));
            let uv = if ia > ba {
                let w = ba / ia;
                Rect::from_min_max(
                    egui::pos2(0.5 - w / 2.0, 0.0),
                    egui::pos2(0.5 + w / 2.0, 1.0),
                )
            } else {
                let h = ia / ba;
                Rect::from_min_max(
                    egui::pos2(0.0, 0.5 - h / 2.0),
                    egui::pos2(1.0, 0.5 + h / 2.0),
                )
            };
            ui.put(
                r,
                img.uv(uv)
                    .fit_to_exact_size(size)
                    .maintain_aspect_ratio(false),
            );
        }
        _ => {
            ui.painter().rect_filled(r, round, p.code_bg);
            ui.put(r, img.fit_to_exact_size(size));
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
fn card(
    ui: &mut egui::Ui,
    base: &Base,
    view: &View,
    cols: &[String],
    orow: &OutRow,
    ix: &Index,
    cover: Option<&Cover>,
    width: f32,
    p: &Pal,
    out: &mut Vec<Out>,
) {
    let row = &ix.rows[orow.row];
    let frame = egui::Frame::new()
        .fill(p.side)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(8.0);
    let r = frame
        .show(ui, |ui| {
            ui.vertical(|ui| {
                ui.set_width(width);
                if let Some(cover) = cover {
                    let vault = VAULT.with(|x| x.borrow().clone());
                    let ratio = view
                        .opt_f("imageAspectRatio")
                        .unwrap_or(1.0)
                        .clamp(0.1, 3.0);
                    card_image(
                        ui,
                        cover,
                        Vec2::new(width, width * ratio),
                        p,
                        &vault,
                        view.opt("imageFit").as_deref() != Some("contain"),
                    );
                }
                egui::Frame::new().inner_margin(10.0).show(ui, |ui| {
                    ui.set_width(width - 20.0);
                    ui.add(
                        egui::Label::new(bold(RichText::new(&row.basename).size(14.5))).truncate(),
                    );
                    for (ci, c) in cols.iter().enumerate() {
                        if c == "file.name" || orow.cells[ci].is_empty() {
                            continue;
                        }
                        ui.add_space(4.0);
                        ui.label(RichText::new(base.label(c)).size(11.5).color(p.faint));
                        value_ui(ui, &orow.cells[ci], ix, p, out);
                    }
                });
            })
        })
        .response;
    if ui
        .interact(r.rect, Id::unique(("card", orow.row)), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
    {
        out.push(Out::Open(row.rel.clone(), false));
    }
}

#[allow(clippy::too_many_arguments)]
fn cards(
    ui: &mut egui::Ui,
    base: &Base,
    view: &View,
    g: &Group,
    ix: &Index,
    extra: &Extra,
    p: &Pal,
    out: &mut Vec<Out>,
) {
    let cols: Vec<String> = if view.order.is_empty() {
        vec!["file.name".into()]
    } else {
        view.order.clone()
    };
    // rows of cards as wide as the visible area (the base scrolls sideways for wide tables)
    let w = view.opt_f("cardSize").unwrap_or(220.0).clamp(100.0, 600.0);
    let visible = ui.clip_rect().right().min(ui.max_rect().right()) - ui.cursor().left();
    let per_row = ((visible + 12.0) / (w + 14.0)).floor().max(1.0) as usize;
    ui.spacing_mut().item_spacing.y = 12.0;
    for chunk in g.rows.chunks(per_row) {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            for orow in chunk {
                ui.push_id(orow.row, |ui| {
                    let cover = extra.covers.get(&orow.row);
                    card(ui, base, view, &cols, orow, ix, cover, w, p, out)
                });
            }
        });
    }
}

#[allow(clippy::too_many_arguments)]
fn list(
    ui: &mut egui::Ui,
    base: &Base,
    view: &View,
    g: &Group,
    cols: &[String],
    ix: &Index,
    p: &Pal,
    out: &mut Vec<Out>,
) {
    let markers = view.opt("markers").unwrap_or_else(|| "bullet".into());
    let indent = view.opt_bool("indentProperties");
    // the first property is the list item; the others follow it
    let first = cols.first().cloned().unwrap_or_else(|| "file.name".into());
    for (n, orow) in g.rows.iter().enumerate() {
        let row = &ix.rows[orow.row];
        ui.horizontal(|ui| {
            ui.add_space(6.0);
            match markers.as_str() {
                "number" => {
                    ui.add_sized(
                        [24.0, 22.0],
                        egui::Label::new(RichText::new(format!("{}.", n + 1)).color(p.muted)),
                    );
                }
                "none" => {}
                _ => {
                    let (r, _) = ui.allocate_exact_size(Vec2::new(14.0, 22.0), Sense::hover());
                    ui.painter()
                        .circle_filled(r.left_center() + Vec2::new(3.0, 0.0), 2.5, p.faint);
                }
            }
            if first == "file.name" || first == "file.basename" {
                if ui
                    .add(
                        egui::Label::new(RichText::new(&row.basename).color(p.accent))
                            .sense(Sense::click()),
                    )
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    out.push(Out::Open(row.rel.clone(), false));
                }
            } else if let Some(v) = orow.cells.first() {
                let r = ui.add(
                    egui::Label::new(RichText::new(fmt_value(v, ix)).color(p.accent))
                        .sense(Sense::click()),
                );
                if r.clicked() {
                    out.push(Out::Open(row.rel.clone(), false));
                }
            }
            if !indent {
                let rest: Vec<String> = cols
                    .iter()
                    .enumerate()
                    .skip(1)
                    .map(|(i, _)| fmt_value(&orow.cells[i], ix))
                    .collect();
                let rest = super::table::list_rest(view, &rest);
                if !rest.is_empty() {
                    ui.label(RichText::new(rest).color(p.muted));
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
fn kanban(
    ui: &mut egui::Ui,
    base: &Base,
    view: &View,
    (res, extra): (&Results, &Extra),
    ix: &Index,
    folder: &str,
    p: &Pal,
    embedded: bool,
    out: &mut Vec<Out>,
) {
    if view.group.is_none() {
        ui.label(RichText::new(crate::i18n::tr("A Kanban view needs a property to group by. Open Group in the toolbar and choose one.")).color(p.muted));
        return;
    }
    // embedded in a note the board is read only: no new cards, none dragged; a card still opens its note
    let key = super::table::column_key(view, embedded);
    let cols: Vec<String> = if view.order.is_empty() {
        vec!["file.name".into()]
    } else {
        view.order.clone()
    };
    egui::ScrollArea::horizontal()
        .id_salt("kanban")
        .show(ui, |ui| {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                for (gi, g) in res.groups.iter().enumerate() {
                    let label = if g.label.is_empty() {
                        "None".to_string()
                    } else {
                        g.label.clone()
                    };
                    let frame = egui::Frame::new()
                        .fill(p.code_bg)
                        .corner_radius(10.0)
                        .inner_margin(10.0);
                    let column = |ui: &mut egui::Ui| {
                        ui.vertical(|ui| {
                            ui.set_width(250.0);
                            ui.horizontal(|ui| {
                                ui.label(bold(RichText::new(&label).size(14.5)));
                                ui.label(RichText::new(g.rows.len().to_string()).color(p.faint));
                                if let Some(k) = &key {
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if tool_btn(ui, "plus", "New note in this column", false, p)
                                            .clicked()
                                        {
                                            out.push(super::table::new_card(folder, k, &g.label));
                                        }
                                    });
                                }
                            });
                            ui.add_space(6.0);
                            for orow in &g.rows {
                                let cover = extra.covers.get(&orow.row);
                                ui.push_id((gi, orow.row), |ui| {
                                    if embedded {
                                        card(ui, base, view, &cols, orow, ix, cover, 250.0, p, out);
                                    } else {
                                        ui.dnd_drag_source(
                                            Id::unique(("kcard", gi, orow.row)),
                                            orow.row,
                                            |ui| {
                                                card(
                                                    ui, base, view, &cols, orow, ix, cover, 250.0,
                                                    p, out,
                                                )
                                            },
                                        );
                                    }
                                });
                                ui.add_space(6.0);
                            }
                            ui.allocate_space(Vec2::new(250.0, 30.0));
                        })
                    };
                    let dropped = if embedded {
                        frame.show(ui, column);
                        None
                    } else {
                        ui.dnd_drop_zone::<usize, _>(frame, column).1
                    };
                    if let (Some(row), Some(k)) = (dropped, &key) {
                        out.extend(super::table::card_move(ix, *row, k, &g.label));
                    }
                }
            });
        });
    let _ = Align2::CENTER_CENTER;
    let _ = FontId::default();
}

#[cfg(test)]
pub(crate) mod list_regressions;
