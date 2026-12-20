//! Markdown text editor with `[[` link completion and click-to-cursor placement.
use crate::md::{self, Pal};
use eframe::egui::{
    self, Align2, FontId, Id, Key, Modifiers, Pos2, RichText, Stroke, Vec2, text::CCursor,
    text::CCursorRange,
};
// what the keys and commands do to the text is the core's
pub use notes_core::edit::{EditOp, LineOp, on_enter};
// (the slash commands are offered by `offer`; the tests look them up by name)
use crate::seen::Seen;
#[cfg(test)]
pub use notes_core::edit::slash_commands;
use notes_core::edit::{
    apply, indent_line, line_span, list_line, offer, remove_lines, smart_fix, take,
};
use std::sync::{Arc, Mutex};

/// The highlighted text an editor showed (`edit`), what it was made from, and the windows it
/// was drawn in.
struct Lit {
    id: Id,
    seen: Seen,
    size: f32,
    p: Pal,
    /// what find marks in it (`md::find_q`)
    find: String,
    job: Arc<egui::text::LayoutJob>,
}

/// The highlighted texts of the editors drawn (`Lit`), for all windows of the app.
type Lits = Arc<Mutex<Vec<Lit>>>;

fn lits(ctx: &egui::Context) -> Lits {
    ctx.data_mut(|d| {
        d.get_temp_mut_or_default::<Lits>(Id::NULL.with("highlighted"))
            .clone()
    })
}

/// Let go of the highlighted texts of the editors no window drew in its last two passes (a
/// note closed or shown in another mode): once a frame, whether an editor is drawn or not.
pub fn forget_hidden(ctx: &egui::Context) {
    let lits = lits(ctx);
    let mut lits = lits.lock().unwrap_or_else(|e| e.into_inner());
    lits.retain_mut(|l| l.seen.shown(ctx));
}

/// Completion popup state, kept between frames.
#[derive(Default)]
pub struct Ac {
    sel: usize,
    pub(crate) active: bool,
    dismissed: Option<String>,
    /// where the cursor was after the last frame: on the first / last row, and its screen x.
    /// Live Preview moves on into the neighbouring block from there.
    pub(crate) top_row: bool,
    pub(crate) bottom_row: bool,
    pub(crate) cursor_x: f32,
    /// Page Up / Down wanted to go to this screen position, outside the editor's text
    pub(crate) page_to: Option<Pos2>,
    /// Delete line / cut line removed all of the editor's text: its lines are to go too
    pub(crate) gone: bool,
    /// the character (from 0) the next editor drawn brings to the middle of the view, where
    /// its laid-out text has it (a jump in source mode: to a line, or to a match of find)
    pub(crate) jump: Option<usize>,
    /// the focused editor and its selection, kept alive while a menu is in use
    keep: Option<(Id, CCursorRange)>,
}

thread_local! {
    /// Edit ▸ Substitutions: smart quotes, smart dashes, text replacement
    static SUBST: std::cell::Cell<(bool, bool, bool)> = const { std::cell::Cell::new((false, false, false)) };
}

pub fn set_substitutions(quotes: bool, dashes: bool, replace: bool) {
    SUBST.with(|s| s.set((quotes, dashes, replace)));
}

thread_local! {
    /// the context menu entry picked this frame (an Edit/Format/Insert menu id)
    static PICKED: std::cell::RefCell<Option<&'static str>> = const { std::cell::RefCell::new(None) };
    /// open the context menu on the next editor drawn (right-click on a line not yet edited)
    static OPEN_MENU: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// the window's menu (Windows / Linux) is hovered or open
    static APP_MENU: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The window's menu is in use: the editor keeps its focus and selection meanwhile.
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub fn set_app_menu(active: bool) {
    APP_MENU.with(|m| m.set(active));
}

/// The context menu entry picked since the last call.
pub fn take_picked() -> Option<&'static str> {
    PICKED.with(|p| p.borrow_mut().take())
}

/// Show the context menu on the editor of the next frame.
pub fn open_menu_next() {
    OPEN_MENU.with(|o| o.set(true));
}

/// The editor's right-click menu, laid out like the original: links, Format ▸, Paragraph ▸,
/// Insert ▸, clipboard. Entries use the menu bar's ids.
fn context_menu(ui: &mut egui::Ui) {
    let tr = crate::i18n::tr;
    let item = |ui: &mut egui::Ui, label: &str, id: &'static str| {
        if ui.button(tr(label)).clicked() {
            PICKED.with(|p| *p.borrow_mut() = Some(id));
            ui.close();
        }
    };
    ui.set_min_width(220.0);
    item(ui, "Add link", "ctx_link");
    item(ui, "Add external link", "ins_link");
    ui.separator();
    ui.menu_button(tr("Format"), |ui| {
        for (l, id) in [
            ("Bold", "bold"),
            ("Italic", "italic"),
            ("Strikethrough", "strike"),
            ("Highlight", "highlight"),
            ("Code", "code"),
            ("Math", "math"),
            ("Comment", "comment"),
        ] {
            item(ui, l, id);
        }
        ui.separator();
        item(ui, "Clear formatting", "clear");
    });
    ui.menu_button(tr("Paragraph"), |ui| {
        for (l, id) in [
            ("Bullet list", "bullet"),
            ("Numbered list", "number"),
            ("Task list", "task"),
        ] {
            item(ui, l, id);
        }
        ui.separator();
        for (l, id) in [
            ("Heading 1", "h1"),
            ("Heading 2", "h2"),
            ("Heading 3", "h3"),
            ("Heading 4", "h4"),
            ("Heading 5", "h5"),
            ("Heading 6", "h6"),
            ("Body", "h0"),
        ] {
            item(ui, l, id);
        }
        ui.separator();
        item(ui, "Quote", "quote");
    });
    ui.menu_button(tr("Insert"), |ui| {
        for (l, id) in [
            ("Footnote", "ins_footnote"),
            ("Table", "ins_table"),
            ("Callout", "ins_callout"),
            ("Code block", "ins_code"),
            ("Math block", "ins_math"),
            ("Horizontal rule", "ins_hr"),
        ] {
            item(ui, l, id);
        }
        ui.separator();
        for (l, id) in [
            ("Current date", "ins_date"),
            ("Current time", "ins_time"),
            ("Attachment…", "ins_attachment"),
            ("Template…", "ins_template"),
        ] {
            item(ui, l, id);
        }
    });
    ui.separator();
    for (l, id) in [
        ("Cut", "cut"),
        ("Copy", "copy"),
        ("Paste", "paste"),
        ("Paste as plain text", "paste_plain"),
        ("Select all", "select_all"),
    ] {
        item(ui, l, id);
    }
}

/// Where the cursor goes in an editor that opens: at a place on the screen, or at a
/// character of its text.
#[derive(Clone, Copy)]
pub enum At {
    Pos(Pos2),
    Char(usize),
}

/// Show the editor. `focus`: take the focus now and put the cursor at `click` (or the end).
/// Returns (response, changed).
#[allow(clippy::too_many_arguments)]
pub fn editor(
    ui: &mut egui::Ui,
    id: Id,
    text: &mut String,
    rows: usize,
    size: f32,
    p: &Pal,
    names: &[String],
    ac: &mut Ac,
    focus: bool,
    click: Option<At>,
    op: &mut Option<EditOp>,
) -> (egui::Response, bool) {
    // The undo history is of the text this editor held last. A text that was changed since
    // from anywhere else (another pane, a property, a task box, another program, a block that
    // grew) is not the one its steps lead back from: undo would put an old text over that
    // change. The history starts anew there.
    #[derive(Clone, Copy, PartialEq)]
    struct Held(u64);
    let held = |text: &str| Held(egui::util::hash(text));
    if ui
        .data(|d| d.get_temp::<Held>(id))
        .is_some_and(|h| h != held(text))
        && let Some(mut st) = egui::TextEdit::load_state(ui.ctx(), id)
    {
        st.clear_undoer();
        st.store(ui.ctx(), id);
    }
    let out = edit(ui, id, text, rows, size, p, names, ac, focus, click, op);
    ui.data_mut(|d| d.insert_temp(id, held(text)));
    out
}

#[allow(clippy::too_many_arguments)]
fn edit(
    ui: &mut egui::Ui,
    id: Id,
    text: &mut String,
    rows: usize,
    size: f32,
    p: &Pal,
    names: &[String],
    ac: &mut Ac,
    focus: bool,
    click: Option<At>,
    op: &mut Option<EditOp>,
) -> (egui::Response, bool) {
    // while the popup is open, the arrow/enter/tab/escape keys belong to it
    let (mut up, mut down, mut pick, mut esc) = (false, false, false, false);
    if ac.active {
        ui.input_mut(|i| {
            down = i.consume_key(Modifiers::NONE, Key::ArrowDown);
            up = i.consume_key(Modifiers::NONE, Key::ArrowUp);
            pick = i.consume_key(Modifiers::NONE, Key::Enter)
                || i.consume_key(Modifiers::NONE, Key::Tab);
            esc = i.consume_key(Modifiers::NONE, Key::Escape);
        });
    }
    // Enter continues lists and quotes, Tab / Shift+Tab indent list items
    let mut structured = false;
    (ac.gone, ac.page_to) = (false, None);
    if ui.memory(|m| m.has_focus(id)) && !ac.active {
        let range = egui::TextEdit::load_state(ui.ctx(), id).and_then(|s| s.cursor.char_range());
        if let Some(r) = range {
            let (a, b) = (
                r.primary.index.0.min(r.secondary.index.0),
                r.primary.index.0.max(r.secondary.index.0),
            );
            let mut cursor = None;
            // Escape drops the selection and keeps the cursor
            if a != b && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
                cursor = Some(r.primary.index.0);
            }
            // Cmd+Shift+K deletes the line(s); copy and cut without a selection take the whole line
            let del =
                ui.input_mut(|i| i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::K));
            let (copy, cut) = ui.input(|i| {
                (
                    a == b && i.events.contains(&egui::Event::Copy),
                    a == b && i.events.contains(&egui::Event::Cut),
                )
            });
            if del || copy || cut {
                let (ls, le) = line_span(text, a, b);
                if copy || cut {
                    ui.ctx().copy_text(format!("{}\n", &text[ls..le]));
                }
                if del || cut {
                    ac.gone = ls == 0 && le == text.len();
                    cursor = Some(remove_lines(text, ls, le));
                    structured = true;
                }
            }
            if let Some(c) = cursor {
                let mut st = egui::TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
                st.cursor
                    .set_char_range(Some(CCursorRange::one(CCursor::new(c))));
                st.store(ui.ctx(), id);
            }
        }
        let range = egui::TextEdit::load_state(ui.ctx(), id).and_then(|s| s.cursor.char_range());
        if let Some(r) = range.filter(|r| r.primary.index == r.secondary.index) {
            let ci = r.primary.index.0;
            let (enter, tab, untab) = ui.input_mut(|i| {
                (
                    i.consume_key(Modifiers::NONE, Key::Enter),
                    i.key_pressed(Key::Tab) && list_line(text, ci),
                    i.key_pressed(Key::Tab) && i.modifiers.shift && list_line(text, ci),
                )
            });
            let new = if enter {
                Some(on_enter(text, ci))
            } else if tab || untab {
                ui.input_mut(|i| {
                    i.consume_key(Modifiers::SHIFT, Key::Tab);
                    i.consume_key(Modifiers::NONE, Key::Tab);
                });
                Some(indent_line(text, ci, !untab))
            } else {
                None
            };
            if let Some(nc) = new {
                let mut st = egui::TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
                st.cursor
                    .set_char_range(Some(CCursorRange::one(CCursor::new(nc))));
                st.store(ui.ctx(), id);
                structured = true;
            }
        }
    }
    // The highlighted text of each editor shown (`md::highlight`) is kept, and made anew only
    // when its text, its size, the theme or what find marks changes: the width and the zoom
    // lay the same one out (egui's cache of laid-out text).
    let lits = lits(ui.ctx());
    let mut lit = {
        let mut lits = lits.lock().unwrap_or_else(|e| e.into_inner());
        (lits.iter().position(|l| l.id == id)).map(|i| lits.swap_remove(i))
    };
    let find = md::find_q();
    let mut lay = |ui: &egui::Ui, b: &dyn egui::TextBuffer, wrap: f32| {
        let same =
            |l: &Lit| l.size == size && l.p == *p && l.find == find && l.job.text == b.as_str();
        let job = match lit.as_ref().filter(|l| same(l)) {
            Some(l) => l.job.clone(),
            None => {
                let job = Arc::new(md::highlight(b.as_str(), size, p));
                let (p, find) = (p.clone(), find.clone());
                let seen = Seen::default();
                lit = Some(Lit {
                    id,
                    seen,
                    size,
                    p,
                    find,
                    job: job.clone(),
                });
                job
            }
        };
        let mut job = (*job).clone();
        job.wrap.max_width = wrap;
        ui.fonts_mut(|f| f.layout_job(job))
    };
    let out = egui::TextEdit::multiline(text)
        .id(id)
        .frame(egui::Frame::NONE)
        .margin(Vec2::ZERO)
        .desired_width(f32::INFINITY)
        .desired_rows(rows)
        .lock_focus(true)
        .layouter(&mut lay)
        .show(ui);
    if let Some(mut lit) = lit {
        lit.seen.mark(ui.ctx());
        lits.lock().unwrap_or_else(|e| e.into_inner()).push(lit);
    }
    if let Some(at) = ac.jump.take() {
        // (a match at the start of a wrapped row belongs to that row, not the one before)
        let row = out.galley.pos_from_cursor(CCursor {
            prefer_next_row: true,
            ..CCursor::new(at)
        });
        ui.scroll_to_rect(
            row.translate(out.galley_pos.to_vec2()),
            Some(egui::Align::Center),
        );
    }
    let resp = out.response.response.clone();
    if let Some(cr) = out.cursor_range {
        let row = out.galley.layout_from_cursor(cr.primary).row;
        (ac.top_row, ac.bottom_row) = (row == 0, row + 1 >= out.galley.rows.len());
        ac.cursor_x = out.galley_pos.x + out.galley.pos_from_cursor(cr.primary).min.x;
        if resp.has_focus() && !ac.active {
            // with a selection Escape must reach us (above) instead of taking the focus away
            if cr.primary != cr.secondary {
                ui.memory_mut(|m| {
                    m.set_focus_lock_filter(
                        id,
                        egui::EventFilter {
                            tab: true,
                            horizontal_arrows: true,
                            vertical_arrows: true,
                            escape: true,
                        },
                    )
                });
            }
            // Page Up / Down: the cursor moves by most of the visible height
            let page = ui
                .input(|i| i.key_pressed(Key::PageDown) as i32 - i.key_pressed(Key::PageUp) as i32)
                as f32;
            if page != 0.0 {
                let cur = out.galley.pos_from_cursor(cr.primary);
                let v = Vec2::new(
                    cur.min.x,
                    cur.center().y + page * ui.clip_rect().height() * 0.9,
                );
                let h = out.galley.rect.height();
                if v.y < 0.0 || v.y > h {
                    ac.page_to = Some(out.galley_pos + v);
                }
                let at = out
                    .galley
                    .cursor_from_pos(Vec2::new(v.x, v.y.clamp(0.0, (h - 1.0).max(0.0))));
                let secondary = if ui.input(|i| i.modifiers.shift) {
                    cr.secondary
                } else {
                    at
                };
                let mut st = out.state.clone();
                st.cursor.set_char_range(Some(CCursorRange {
                    primary: at,
                    secondary,
                    ..cr
                }));
                st.store(ui.ctx(), id);
                ui.scroll_to_rect(
                    out.galley
                        .pos_from_cursor(at)
                        .translate(out.galley_pos.to_vec2()),
                    None,
                );
            }
        }
    }
    // right-click menu; the text keeps the focus (and its selection) while it is open
    if OPEN_MENU.with(|o| o.take()) {
        egui::Popup::open_id(ui.ctx(), egui::Popup::default_response_id(&resp));
    }
    let ctx_menu =
        resp.context_menu(context_menu).is_some() || PICKED.with(|p| p.borrow().is_some());
    if ctx_menu {
        ui.memory_mut(|m| m.request_focus(id));
    }
    // egui drops the selection on any button press and when the focus leaves, so while a
    // right-click or a menu is going on, the selection from before is put back every frame
    let right = egui::PointerButton::Secondary;
    let (rdown, rpress, ppos) = ui.input(|i| {
        (
            i.pointer.button_down(right) || i.pointer.button_released(right),
            i.pointer.button_pressed(right),
            i.pointer.interact_pos(),
        )
    });
    let hold = ctx_menu || (rdown && resp.contains_pointer()) || APP_MENU.with(|m| m.get());
    let mut sel = out.cursor_range;
    if !hold {
        if resp.has_focus() {
            ac.keep = out.cursor_range.map(|r| (id, r));
        } else if ac.keep.is_some_and(|k| k.0 == id) {
            ac.keep = None;
        }
    } else if let Some((_, k)) = ac.keep.filter(|k| k.0 == id) {
        // a right-click outside the selection moves the cursor there, as usual
        let at = ppos
            .filter(|_| rpress)
            .map(|pos| out.galley.cursor_from_pos(pos - out.galley_pos).index.0);
        let (a, b) = (
            k.primary.index.0.min(k.secondary.index.0),
            k.primary.index.0.max(k.secondary.index.0),
        );
        if let (Some(r), true) = (out.cursor_range, at.is_some_and(|c| c < a || c > b)) {
            ac.keep = Some((id, r));
        } else {
            let mut st = out.state.clone();
            st.cursor.set_char_range(Some(k));
            st.store(ui.ctx(), id);
            ui.memory_mut(|m| m.request_focus(id));
            sel = Some(k);
        }
    }
    let changed = resp.changed() || structured;
    // substitutions right after a typed character
    let subst = SUBST.with(|s| s.get());
    if changed
        && (subst.0 || subst.1 || subst.2)
        && ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Text(_))))
        && let Some(cr) = out.cursor_range
        && let Some(nc) = smart_fix(text, cr.primary.index.0, subst)
    {
        let mut st = out.state.clone();
        st.cursor
            .set_char_range(Some(CCursorRange::one(CCursor::new(nc))));
        st.store(ui.ctx(), id);
    }
    let set_cursor = |ui: &egui::Ui, at: CCursor| {
        let mut st = out.state.clone();
        st.cursor.set_char_range(Some(CCursorRange::one(at)));
        st.store(ui.ctx(), id);
    };
    if focus {
        resp.request_focus();
        let at = match click {
            // clamped into the text: a position far above / below means its first / last row
            Some(At::Char(c)) => CCursor::new(c.min(text.chars().count())),
            Some(At::Pos(pos)) => {
                let v = pos - out.galley_pos;
                out.galley.cursor_from_pos(Vec2::new(
                    v.x.clamp(-1e5, 1e5),
                    v.y.clamp(0.0, (out.galley.rect.height() - 1.0).max(0.0)),
                ))
            }
            None => CCursor::new(text.chars().count()),
        };
        set_cursor(ui, at);
        // opened from the keyboard, the line may be outside the view
        ui.scroll_to_rect(
            out.galley
                .pos_from_cursor(at)
                .translate(out.galley_pos.to_vec2()),
            None,
        );
    }

    // a pending Format/Insert menu action applies to the focused editor
    if resp.has_focus()
        && let Some(o) = op.take()
    {
        let (a, b) = sel.map_or((text.chars().count(), text.chars().count()), |r| {
            let (x, y) = (r.primary.index.0, r.secondary.index.0);
            (x.min(y), x.max(y))
        });
        let (ca, cb) = apply(text, a, b, &o);
        let mut st = out.state.clone();
        st.cursor
            .set_char_range(Some(CCursorRange::two(CCursor::new(ca), CCursor::new(cb))));
        st.store(ui.ctx(), id);
        ui.ctx().request_repaint();
        return (resp, true);
    }
    ac.active = false;
    if !resp.has_focus() {
        return (resp, changed);
    }
    let Some(cr) = out.cursor_range else {
        return (resp, changed);
    };
    let ci = cr.primary.index.0;
    // what is being completed: a link after "[[" or a slash command after "/" (the core's)
    let Some(o) = offer(text, ci, names) else {
        return (resp, changed);
    };
    if ac.dismissed.as_deref() == Some(o.query.as_str()) {
        return (resp, changed);
    }
    if esc {
        ac.dismissed = Some(o.query);
        return (resp, changed);
    }
    let cands = &o.items;
    if down {
        ac.sel += 1;
    }
    if up {
        ac.sel = ac.sel.saturating_sub(1);
    }
    ac.sel = ac.sel.min(cands.len() - 1);
    if pick {
        let i = std::mem::take(&mut ac.sel);
        // a slash command takes the place of the "/query", a name completes the link
        let (ca, cb) = take(text, ci, &o, i);
        let mut st = out.state.clone();
        st.cursor
            .set_char_range(Some(CCursorRange::two(CCursor::new(ca), CCursor::new(cb))));
        st.store(ui.ctx(), id);
        return (resp, true);
    }
    ac.active = true;
    // popup under the cursor
    let cpos = out
        .galley
        .pos_from_cursor(cr.primary)
        .translate(out.galley_pos.to_vec2());
    egui::Area::new(id.with("ac"))
        .order(egui::Order::Foreground)
        .fixed_pos(cpos.left_bottom() + Vec2::new(0.0, 4.0))
        .show(ui.ctx(), |ui| {
            egui::Frame::new()
                .fill(p.side)
                .stroke(Stroke::new(1.0, p.border))
                .corner_radius(8.0)
                .inner_margin(6.0)
                .show(ui, |ui| {
                    ui.set_width(300.0);
                    for (i, (n, _)) in cands.iter().enumerate() {
                        let (r, _) =
                            ui.allocate_exact_size(Vec2::new(300.0, 28.0), egui::Sense::hover());
                        if i == ac.sel {
                            ui.painter().rect_filled(r, 5.0, p.hover);
                        }
                        let shown = n
                            .split_once('#')
                            .map_or(n.clone(), |(a, b)| format!("{a} › {b}"));
                        ui.painter().text(
                            r.left_center() + Vec2::new(10.0, 0.0),
                            Align2::LEFT_CENTER,
                            shown,
                            FontId::proportional(14.5),
                            p.text,
                        );
                    }
                    ui.label(
                        RichText::new(crate::i18n::tr(
                            "↑↓ to navigate · Enter to insert · Esc to dismiss",
                        ))
                        .size(11.5)
                        .color(p.faint),
                    );
                });
        });
    (resp, changed)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn enter_completes_link() {
        let ctx = egui::Context::default();
        let p = md::pal(true);
        let names = vec!["Wochenplanung".to_string(), "Ideen".to_string()];
        let mut text = String::from("siehe [[Wo");
        let mut ac = Ac::default();
        for frame in 0..5 {
            let mut input = egui::RawInput {
                focused: true,
                ..Default::default()
            };
            if frame == 4 {
                input.events.push(egui::Event::Key {
                    key: Key::Enter,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                });
            }
            let mut out = ctx.run_ui(input, |ui| {
                editor(
                    ui,
                    Id::unique("t"),
                    &mut text,
                    1,
                    14.0,
                    &p,
                    &names,
                    &mut ac,
                    frame == 0,
                    None,
                    &mut None,
                );
            });
            out.textures_delta.clear();
        }
        assert_eq!(text, "siehe [[Wochenplanung]]");
    }
    fn type_and_enter(start: &str, names: &[String]) -> String {
        let ctx = egui::Context::default();
        let p = md::pal(true);
        let mut text = String::from(start);
        let mut ac = Ac::default();
        for frame in 0..5 {
            let mut input = egui::RawInput {
                focused: true,
                ..Default::default()
            };
            if frame == 4 {
                input.events.push(egui::Event::Key {
                    key: Key::Enter,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                });
            }
            let mut out = ctx.run_ui(input, |ui| {
                editor(
                    ui,
                    Id::unique("t"),
                    &mut text,
                    1,
                    14.0,
                    &p,
                    names,
                    &mut ac,
                    frame == 0,
                    None,
                    &mut None,
                );
            });
            out.textures_delta.clear();
        }
        text
    }
    /// A right-click opens the menu and the editor keeps the focus (so the selection survives).
    #[test]
    fn right_click_menu() {
        let ctx = egui::Context::default();
        let p = md::pal(true);
        let mut text = String::from("hello world");
        let mut ac = Ac::default();
        let pos = egui::pos2(20.0, 8.0);
        let mut open = false;
        let mut focused = false;
        for frame in 0..7 {
            let mut input = egui::RawInput {
                focused: true,
                ..Default::default()
            };
            input.events.push(egui::Event::PointerMoved(pos));
            if frame == 1 {
                input.events.push(egui::Event::Key {
                    key: Key::A,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::COMMAND,
                });
            }
            if frame == 2 || frame == 3 {
                input.events.push(egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Secondary,
                    pressed: frame == 2,
                    modifiers: Modifiers::NONE,
                });
            }
            // a menu entry was picked: it applies to the text selected before the right-click
            let mut op = (frame == 6).then_some(EditOp::Wrap("**", "**"));
            let mut out = ctx.run_ui(input, |ui| {
                let (r, _) = editor(
                    ui,
                    Id::unique("t"),
                    &mut text,
                    1,
                    14.0,
                    &p,
                    &[],
                    &mut ac,
                    frame == 0,
                    None,
                    &mut op,
                );
                open = egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&r));
                focused = r.has_focus();
            });
            out.textures_delta.clear();
        }
        assert!(open, "menu open after right-click");
        assert!(focused, "editor keeps the focus");
        assert_eq!(text, "**hello world**");
    }
    /// The window's menu takes the focus on its press; the selection is still there for its command.
    #[test]
    fn app_menu_keeps_selection() {
        let ctx = egui::Context::default();
        let p = md::pal(true);
        let mut text = String::from("hello world");
        let mut ac = Ac::default();
        let away = egui::pos2(300.0, 300.0);
        for frame in 0..7 {
            let mut input = egui::RawInput {
                focused: true,
                ..Default::default()
            };
            input.events.push(egui::Event::PointerMoved(away));
            if frame == 1 {
                input.events.push(egui::Event::Key {
                    key: Key::A,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::COMMAND,
                });
            }
            set_app_menu((2..5).contains(&frame));
            if frame == 3 || frame == 4 {
                input.events.push(egui::Event::PointerButton {
                    pos: away,
                    button: egui::PointerButton::Primary,
                    pressed: frame == 3,
                    modifiers: Modifiers::NONE,
                });
            }
            let mut op = (frame == 5).then_some(EditOp::Wrap("**", "**"));
            let mut out = ctx.run_ui(input, |ui| {
                let (r, _) = editor(
                    ui,
                    Id::unique("t"),
                    &mut text,
                    1,
                    14.0,
                    &p,
                    &[],
                    &mut ac,
                    frame == 0,
                    None,
                    &mut op,
                );
                assert!(!r.lost_focus(), "frame {frame}");
            });
            out.textures_delta.clear();
        }
        assert_eq!(text, "**hello world**");
    }
    /// Backspace / Delete remove the selection, typing replaces it.
    #[test]
    fn selection_is_deleted_or_replaced() {
        let run = |ev: egui::Event| {
            let ctx = egui::Context::default();
            let p = md::pal(true);
            let mut text = String::from("hello world");
            let mut ac = Ac::default();
            for frame in 0..5 {
                let mut input = egui::RawInput {
                    focused: true,
                    ..Default::default()
                };
                if frame == 2 {
                    input.events.push(egui::Event::Key {
                        key: Key::A,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: Modifiers::COMMAND,
                    });
                }
                if frame == 4 {
                    input.events.push(ev.clone());
                }
                let mut out = ctx.run_ui(input, |ui| {
                    editor(
                        ui,
                        Id::unique("t"),
                        &mut text,
                        1,
                        14.0,
                        &p,
                        &[],
                        &mut ac,
                        frame == 0,
                        None,
                        &mut None,
                    );
                });
                out.textures_delta.clear();
            }
            text
        };
        let key = |key| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        assert_eq!(run(key(Key::Backspace)), "");
        assert_eq!(run(key(Key::Delete)), "");
        assert_eq!(run(egui::Event::Text("x".into())), "x");
    }
    /// Escape drops a selection, Cmd+Shift+K deletes the line, cut without a selection takes the line.
    #[test]
    fn line_shortcuts() {
        let key = |key, modifiers| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        };
        let run = |evs: &[egui::Event]| {
            let ctx = egui::Context::default();
            let p = md::pal(true);
            let mut text = String::from("one\ntwo\nthree");
            let mut ac = Ac::default();
            let mut copied = String::new();
            for frame in 0..(4 + evs.len() * 2) {
                let mut input = egui::RawInput {
                    focused: true,
                    ..Default::default()
                };
                // the cursor starts at the end, in "three"
                if frame >= 4 && frame % 2 == 0 {
                    input.events.push(evs[(frame - 4) / 2].clone());
                }
                let mut out = ctx.run_ui(input, |ui| {
                    editor(
                        ui,
                        Id::unique("t"),
                        &mut text,
                        1,
                        14.0,
                        &p,
                        &[],
                        &mut ac,
                        frame == 0,
                        None,
                        &mut None,
                    );
                });
                for c in &out.platform_output.commands {
                    if let egui::OutputCommand::CopyText(t) = c {
                        copied = t.clone();
                    }
                }
                out.textures_delta.clear();
            }
            (text, copied)
        };
        let up = key(Key::ArrowUp, Modifiers::NONE);
        assert_eq!(
            run(&[key(Key::K, Modifiers::COMMAND | Modifiers::SHIFT)]).0,
            "one\ntwo"
        );
        assert_eq!(
            run(&[
                up.clone(),
                key(Key::K, Modifiers::COMMAND | Modifiers::SHIFT),
                egui::Event::Text("x".into())
            ])
            .0,
            "one\nxthree"
        );
        assert_eq!(
            run(&[up.clone(), egui::Event::Cut]),
            ("one\nthree".into(), "two\n".into())
        );
        assert_eq!(
            run(&[egui::Event::Copy]),
            ("one\ntwo\nthree".into(), "three\n".into())
        );
        // select all, Escape, type: nothing is replaced and the editor still has the focus
        assert_eq!(
            run(&[
                key(Key::A, Modifiers::COMMAND),
                key(Key::Escape, Modifiers::NONE),
                egui::Event::Text("x".into())
            ])
            .0,
            "one\ntwo\nthreex"
        );
    }
    #[test]
    fn enter_in_editor_continues_list() {
        assert_eq!(type_and_enter("\t- item", &[]), "\t- item\n\t- ");
        assert_eq!(type_and_enter("> quote", &[]), "> quote\n> ");
    }
    #[test]
    fn slash_and_headings() {
        assert_eq!(type_and_enter("Title /head", &[]), "# Title ");
        let names = vec![
            "Plan".to_string(),
            "Plan#Goals".to_string(),
            "Plan#Budget".to_string(),
        ];
        assert_eq!(
            type_and_enter("see [[Plan#bud", &names),
            "see [[Plan#Budget]]"
        );
    }

    /// PERFPLAN step 6 (A7): an editor in the main window and one in the window of a
    /// popped-out tab keep their highlighted texts, however each window counts its passes
    /// (none highlighted again at rest); once neither is drawn, both are let go of, also in
    /// frames that draw no editor at all.
    #[test]
    fn editors_in_two_windows_keep_their_highlighted_texts() {
        use notes_core::test_hooks::HIGHLIGHTS;
        let ctx = egui::Context::default();
        let window = egui::ViewportId::from_hash_of("window");
        let p = md::pal(false);
        let edit = |ui: &mut egui::Ui, id: &str, text: &mut String| {
            let (mut ac, mut op) = (Ac::default(), None);
            let id = Id::unique(id);
            editor(
                ui,
                id,
                text,
                5,
                14.0,
                &p,
                &[],
                &mut ac,
                false,
                None,
                &mut op,
            );
        };
        let (mut one, mut two) = ("# One\n\ntext".to_string(), "# Two\n\ntext".to_string());
        let mut frame = |draw: bool| {
            crate::seen::frame(
                &ctx,
                &mut |ui| {
                    forget_hidden(ui.ctx());
                    if draw {
                        edit(ui, "one", &mut one);
                    }
                },
                &mut [(window, &mut |ui| {
                    if draw {
                        edit(ui, "two", &mut two);
                    }
                })],
            )
            .textures_delta
            .clear();
        };
        for _ in 0..3 {
            frame(true);
        }
        let before = HIGHLIGHTS.get();
        for _ in 0..10 {
            frame(true);
        }
        assert_eq!(HIGHLIGHTS.get() - before, 0, "highlighted at rest");
        assert_eq!(lits(&ctx).lock().unwrap().len(), 2);
        for _ in 0..3 {
            frame(false);
        }
        assert_eq!(lits(&ctx).lock().unwrap().len(), 0, "kept while not drawn");
    }
}
