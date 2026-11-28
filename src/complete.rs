//! Markdown text editor with `[[` link completion and click-to-cursor placement.
use crate::md::{self, Pal};
use eframe::egui::{self, Align2, FontId, Id, Key, Modifiers, Pos2, RichText, Stroke, Vec2, text::CCursor, text::CCursorRange};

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

/// After a character was typed at char index `ci` (cursor after it): curly quotes, em dashes
/// and replacements like (c) → ©. Returns the new cursor when the text changed.
/// Code (inside backticks or a code block) and the front matter are left alone.
pub fn smart_fix(text: &mut String, ci: usize, (quotes, dashes, replace): (bool, bool, bool)) -> Option<usize> {
    let bi = text.char_indices().nth(ci).map_or(text.len(), |(b, _)| b);
    let before_owned = text[..bi].to_string();
    let before = before_owned.as_str();
    let typed = before.chars().last()?;
    let line_start = before.rfind('\n').map_or(0, |i| i + 1);
    let line = &before[line_start..];
    let fences = before.lines().filter(|l| l.trim_start().starts_with("```")).count();
    let in_front = text.starts_with("---\n") && !before[4.min(before.len())..].contains("\n---");
    if fences % 2 == 1 || line.matches('`').count() % 2 == 1 || in_front {
        return None;
    }
    let prev = line[..line.len() - typed.len_utf8()].chars().last();
    let swap = |text: &mut String, from_chars: usize, to: &str| -> Option<usize> {
        let start = text[..bi].char_indices().rev().nth(from_chars - 1).map(|(b, _)| b)?;
        text.replace_range(start..bi, to);
        Some(ci - from_chars + to.chars().count())
    };
    if quotes && (typed == '"' || typed == '\'') {
        let open = prev.is_none_or(|c| c.is_whitespace() || "([{“‘".contains(c));
        let q = match (typed, open) {
            ('"', true) => "“",
            ('"', false) => "”",
            (_, true) => "‘",
            _ => "’",
        };
        return swap(text, 1, q);
    }
    // "--" becomes an em dash, but not at the start of a line (lists, rules, front matter)
    if dashes && typed == '-' && prev == Some('-') && line.trim_start().len() > 2 {
        return swap(text, 2, "—");
    }
    if replace {
        for (from, to) in [("(c)", "©"), ("(r)", "®"), ("(tm)", "™"), ("->", "→"), ("<-", "←"), ("...", "…")] {
            if line.ends_with(from) && !(from == "->" && line.trim_start() == "->") {
                return swap(text, from.chars().count(), to);
            }
        }
    }
    None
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
        for (l, id) in [("Bold", "bold"), ("Italic", "italic"), ("Strikethrough", "strike"), ("Highlight", "highlight"), ("Code", "code"), ("Math", "math"), ("Comment", "comment")] {
            item(ui, l, id);
        }
        ui.separator();
        item(ui, "Clear formatting", "clear");
    });
    ui.menu_button(tr("Paragraph"), |ui| {
        for (l, id) in [("Bullet list", "bullet"), ("Numbered list", "number"), ("Task list", "task")] {
            item(ui, l, id);
        }
        ui.separator();
        for (l, id) in [("Heading 1", "h1"), ("Heading 2", "h2"), ("Heading 3", "h3"), ("Heading 4", "h4"), ("Heading 5", "h5"), ("Heading 6", "h6"), ("Body", "h0")] {
            item(ui, l, id);
        }
        ui.separator();
        item(ui, "Quote", "quote");
    });
    ui.menu_button(tr("Insert"), |ui| {
        for (l, id) in [("Footnote", "ins_footnote"), ("Table", "ins_table"), ("Callout", "ins_callout"), ("Code block", "ins_code"), ("Math block", "ins_math"), ("Horizontal rule", "ins_hr")] {
            item(ui, l, id);
        }
        ui.separator();
        for (l, id) in [("Current date", "ins_date"), ("Current time", "ins_time"), ("Attachment…", "ins_attachment"), ("Template…", "ins_template")] {
            item(ui, l, id);
        }
    });
    ui.separator();
    for (l, id) in [("Cut", "cut"), ("Copy", "copy"), ("Paste", "paste"), ("Paste as plain text", "paste_plain"), ("Select all", "select_all")] {
        item(ui, l, id);
    }
}

/// The parts of a line that continue on the next one: (quote prefix like "> ", indent,
/// list marker like "- " / "3. " / "- [ ] ", length of all that in bytes).
fn line_parts(line: &str) -> (String, String, String, usize) {
    let mut i = 0;
    let b = line.as_bytes();
    // quotes ("> ", "> > ")
    let mut quote = String::new();
    loop {
        let ws = line[i..].len() - line[i..].trim_start_matches([' ', '\t']).len();
        if b.get(i + ws) == Some(&b'>') {
            i += ws + 1;
            if b.get(i) == Some(&b' ') {
                i += 1;
            }
            quote = line[..i].to_string();
        } else {
            break;
        }
    }
    let rest = &line[i..];
    let indent: String = rest.chars().take_while(|c| *c == ' ' || *c == '\t').collect();
    let t = &rest[indent.len()..];
    let marker = if let Some(k) = md::task(t) {
        t[..t.len() - k.body.len()].to_string()
    } else if let Some(m) = ["- ", "* ", "+ "].iter().find(|m| t.starts_with(**m)) {
        m.to_string()
    } else if let Some(d) = t.find(['.', ')']).filter(|d| *d > 0 && *d < 10 && t[..*d].bytes().all(|c| c.is_ascii_digit()) && t[*d + 1..].starts_with(' ')) {
        t[..d + 2].to_string()
    } else {
        String::new()
    };
    let n = i + indent.len() + marker.len();
    (quote, indent, marker, n)
}

/// The marker for the next item: numbers count up, checked tasks start unchecked.
fn next_marker(m: &str) -> String {
    if m.contains('[') {
        return format!("{}[ ] ", &m[..2]);
    }
    if let Some(d) = m.find(['.', ')']) {
        if let Ok(n) = m[..d].parse::<u64>() {
            return format!("{}{}", n + 1, &m[d..]);
        }
    }
    m.to_string()
}

fn line_bounds(text: &str, bi: usize) -> (usize, usize) {
    let s = text[..bi].rfind('\n').map_or(0, |i| i + 1);
    let e = text[bi..].find('\n').map_or(text.len(), |i| bi + i);
    (s, e)
}

fn char_at(text: &str, ci: usize) -> usize {
    text.char_indices().nth(ci).map_or(text.len(), |(b, _)| b)
}

/// Is the cursor's line a list item?
fn list_line(text: &str, ci: usize) -> bool {
    let (s, e) = line_bounds(text, char_at(text, ci));
    !line_parts(&text[s..e]).2.is_empty()
}

/// Enter at char `ci`: a new line that keeps the quote, indent and list marker. On an empty
/// item it ends the structure instead (an indented item moves out one level). Returns the
/// new cursor.
pub fn on_enter(text: &mut String, ci: usize) -> usize {
    let bi = char_at(text, ci);
    let (s, e) = line_bounds(text, bi);
    let line = text[s..e].to_string();
    let (quote, indent, marker, n) = line_parts(&line);
    let content_empty = line[n.min(line.len())..].trim().is_empty();
    let at = bi - s;
    let is_callout = line[quote.len()..].trim_start().starts_with("[!");
    if (quote.is_empty() && marker.is_empty()) || at < n {
        // nothing to continue (or the cursor sits inside the marker): a plain line break
        text.insert(bi, '\n');
        return ci + 1;
    }
    if content_empty && !is_callout {
        let new_line = if !marker.is_empty() && !indent.is_empty() {
            // move out one level
            let less = if indent.ends_with('\t') { &indent[..indent.len() - 1] } else { &indent[..indent.len().saturating_sub(4.min(indent.len()))] };
            format!("{quote}{less}{marker}")
        } else if !marker.is_empty() {
            quote.clone()
        } else {
            // empty quote line: leave the quote
            String::new()
        };
        text.replace_range(s..e, &new_line);
        return text[..s].chars().count() + new_line.chars().count();
    }
    let next = format!("\n{quote}{indent}{}", next_marker(&marker));
    text.insert_str(bi, &next);
    ci + next.chars().count()
}

/// Tab / Shift+Tab on a list item: indent or outdent the whole line by one tab (or up to
/// four spaces). Returns the new cursor.
pub fn indent_line(text: &mut String, ci: usize, more: bool) -> usize {
    let bi = char_at(text, ci);
    let (s, e) = line_bounds(text, bi);
    let line = text[s..e].to_string();
    let (quote, indent, _, _) = line_parts(&line);
    let at = s + quote.len();
    if more {
        text.insert(at, '\t');
        return ci + 1;
    }
    let cut = if indent.starts_with('\t') { 1 } else { indent.chars().take(4).take_while(|c| *c == ' ').count() };
    text.replace_range(at..at + cut, "");
    ci.saturating_sub(cut).max(text[..s].chars().count())
}

/// Bytes of the whole lines the char range a..b touches (without the last line break).
fn line_span(text: &str, a: usize, b: usize) -> (usize, usize) {
    let (ba, bb) = (byte(text, a), byte(text, b));
    (text[..ba].rfind('\n').map_or(0, |i| i + 1), text[bb..].find('\n').map_or(text.len(), |i| bb + i))
}

/// Remove the lines ls..le with their line break; returns the cursor (chars): the start of the
/// line that moved up, or of the last line when the end was removed.
fn remove_lines(text: &mut String, ls: usize, le: usize) -> usize {
    if le < text.len() {
        text.replace_range(ls..le + 1, "");
        text[..ls].chars().count()
    } else {
        text.truncate(ls.saturating_sub(1));
        text[..text.rfind('\n').map_or(0, |i| i + 1)].chars().count()
    }
}

/// Show the editor. `focus`: take the focus now and put the cursor at `click` (or the end).
/// Returns (response, changed).
#[allow(clippy::too_many_arguments)]
pub fn editor(ui: &mut egui::Ui, id: Id, text: &mut String, rows: usize, size: f32, p: &Pal, names: &[String], ac: &mut Ac, focus: bool, click: Option<Pos2>, op: &mut Option<EditOp>) -> (egui::Response, bool) {
    // The undo history is of the text this editor held last. A text that was changed since
    // from anywhere else (another pane, a property, a task box, another program, a block that
    // grew) is not the one its steps lead back from: undo would put an old text over that
    // change. The history starts anew there.
    #[derive(Clone, Copy, PartialEq)]
    struct Held(u64);
    let held = |text: &str| Held(egui::util::hash(text));
    if ui.data(|d| d.get_temp::<Held>(id)).is_some_and(|h| h != held(text)) {
        if let Some(mut st) = egui::TextEdit::load_state(ui.ctx(), id) {
            st.clear_undoer();
            st.store(ui.ctx(), id);
        }
    }
    let out = edit(ui, id, text, rows, size, p, names, ac, focus, click, op);
    ui.data_mut(|d| d.insert_temp(id, held(text)));
    out
}

fn edit(ui: &mut egui::Ui, id: Id, text: &mut String, rows: usize, size: f32, p: &Pal, names: &[String], ac: &mut Ac, focus: bool, click: Option<Pos2>, op: &mut Option<EditOp>) -> (egui::Response, bool) {
    // while the popup is open, the arrow/enter/tab/escape keys belong to it
    let (mut up, mut down, mut pick, mut esc) = (false, false, false, false);
    if ac.active {
        ui.input_mut(|i| {
            down = i.consume_key(Modifiers::NONE, Key::ArrowDown);
            up = i.consume_key(Modifiers::NONE, Key::ArrowUp);
            pick = i.consume_key(Modifiers::NONE, Key::Enter) || i.consume_key(Modifiers::NONE, Key::Tab);
            esc = i.consume_key(Modifiers::NONE, Key::Escape);
        });
    }
    // Enter continues lists and quotes, Tab / Shift+Tab indent list items
    let mut structured = false;
    (ac.gone, ac.page_to) = (false, None);
    if ui.memory(|m| m.has_focus(id)) && !ac.active {
        let range = egui::TextEdit::load_state(ui.ctx(), id).and_then(|s| s.cursor.char_range());
        if let Some(r) = range {
            let (a, b) = (r.primary.index.0.min(r.secondary.index.0), r.primary.index.0.max(r.secondary.index.0));
            let mut cursor = None;
            // Escape drops the selection and keeps the cursor
            if a != b && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
                cursor = Some(r.primary.index.0);
            }
            // Cmd+Shift+K deletes the line(s); copy and cut without a selection take the whole line
            let del = ui.input_mut(|i| i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::K));
            let (copy, cut) = ui.input(|i| (a == b && i.events.contains(&egui::Event::Copy), a == b && i.events.contains(&egui::Event::Cut)));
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
                st.cursor.set_char_range(Some(CCursorRange::one(CCursor::new(c))));
                st.store(ui.ctx(), id);
            }
        }
        let range = egui::TextEdit::load_state(ui.ctx(), id).and_then(|s| s.cursor.char_range());
        if let Some(r) = range.filter(|r| r.primary.index == r.secondary.index) {
            let ci = r.primary.index.0;
            let (enter, tab, untab) = ui.input_mut(|i| (i.consume_key(Modifiers::NONE, Key::Enter), i.key_pressed(Key::Tab) && list_line(text, ci), i.key_pressed(Key::Tab) && i.modifiers.shift && list_line(text, ci)));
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
                st.cursor.set_char_range(Some(CCursorRange::one(CCursor::new(nc))));
                st.store(ui.ctx(), id);
                structured = true;
            }
        }
    }
    // ponytail: re-highlights every frame; cache by text hash if huge notes get slow.
    let mut lay = |ui: &egui::Ui, b: &dyn egui::TextBuffer, wrap: f32| {
        let mut job = md::highlight(b.as_str(), size, p);
        job.wrap.max_width = wrap;
        ui.fonts_mut(|f| f.layout_job(job))
    };
    let out = egui::TextEdit::multiline(text).id(id).frame(egui::Frame::NONE).margin(Vec2::ZERO).desired_width(f32::INFINITY).desired_rows(rows).lock_focus(true).layouter(&mut lay).show(ui);
    let resp = out.response.response.clone();
    if let Some(cr) = out.cursor_range {
        let row = out.galley.layout_from_cursor(cr.primary).row;
        (ac.top_row, ac.bottom_row) = (row == 0, row + 1 >= out.galley.rows.len());
        ac.cursor_x = out.galley_pos.x + out.galley.pos_from_cursor(cr.primary).min.x;
        if resp.has_focus() && !ac.active {
            // with a selection Escape must reach us (above) instead of taking the focus away
            if cr.primary != cr.secondary {
                ui.memory_mut(|m| m.set_focus_lock_filter(id, egui::EventFilter { tab: true, horizontal_arrows: true, vertical_arrows: true, escape: true }));
            }
            // Page Up / Down: the cursor moves by most of the visible height
            let page = ui.input(|i| i.key_pressed(Key::PageDown) as i32 - i.key_pressed(Key::PageUp) as i32) as f32;
            if page != 0.0 {
                let cur = out.galley.pos_from_cursor(cr.primary);
                let v = Vec2::new(cur.min.x, cur.center().y + page * ui.clip_rect().height() * 0.9);
                let h = out.galley.rect.height();
                if v.y < 0.0 || v.y > h {
                    ac.page_to = Some(out.galley_pos + v);
                }
                let at = out.galley.cursor_from_pos(Vec2::new(v.x, v.y.clamp(0.0, (h - 1.0).max(0.0))));
                let secondary = if ui.input(|i| i.modifiers.shift) { cr.secondary } else { at };
                let mut st = out.state.clone();
                st.cursor.set_char_range(Some(CCursorRange { primary: at, secondary, ..cr }));
                st.store(ui.ctx(), id);
                ui.scroll_to_rect(out.galley.pos_from_cursor(at).translate(out.galley_pos.to_vec2()), None);
            }
        }
    }
    // right-click menu; the text keeps the focus (and its selection) while it is open
    if OPEN_MENU.with(|o| o.take()) {
        egui::Popup::open_id(ui.ctx(), egui::Popup::default_response_id(&resp));
    }
    let ctx_menu = resp.context_menu(context_menu).is_some() || PICKED.with(|p| p.borrow().is_some());
    if ctx_menu {
        ui.memory_mut(|m| m.request_focus(id));
    }
    // egui drops the selection on any button press and when the focus leaves, so while a
    // right-click or a menu is going on, the selection from before is put back every frame
    let right = egui::PointerButton::Secondary;
    let (rdown, rpress, ppos) = ui.input(|i| (i.pointer.button_down(right) || i.pointer.button_released(right), i.pointer.button_pressed(right), i.pointer.interact_pos()));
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
        let at = ppos.filter(|_| rpress).map(|pos| out.galley.cursor_from_pos(pos - out.galley_pos).index.0);
        let (a, b) = (k.primary.index.0.min(k.secondary.index.0), k.primary.index.0.max(k.secondary.index.0));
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
    if changed && (subst.0 || subst.1 || subst.2) && ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Text(_)))) {
        if let Some(cr) = out.cursor_range {
            if let Some(nc) = smart_fix(text, cr.primary.index.0, subst) {
                let mut st = out.state.clone();
                st.cursor.set_char_range(Some(CCursorRange::one(CCursor::new(nc))));
                st.store(ui.ctx(), id);
            }
        }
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
            Some(pos) => {
                let v = pos - out.galley_pos;
                out.galley.cursor_from_pos(Vec2::new(v.x.clamp(-1e5, 1e5), v.y.clamp(0.0, (out.galley.rect.height() - 1.0).max(0.0))))
            }
            None => CCursor::new(text.chars().count()),
        };
        set_cursor(ui, at);
        // opened from the keyboard, the line may be outside the view
        ui.scroll_to_rect(out.galley.pos_from_cursor(at).translate(out.galley_pos.to_vec2()), None);
    }

    // a pending Format/Insert menu action applies to the focused editor
    if resp.has_focus() {
        if let Some(o) = op.take() {
            let (a, b) = sel.map_or((text.chars().count(), text.chars().count()), |r| {
                let (x, y) = (r.primary.index.0, r.secondary.index.0);
                (x.min(y), x.max(y))
            });
            let (ca, cb) = apply(text, a, b, &o);
            let mut st = out.state.clone();
            st.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(ca), CCursor::new(cb))));
            st.store(ui.ctx(), id);
            ui.ctx().request_repaint();
            return (resp, true);
        }
    }
    ac.active = false;
    if !resp.has_focus() {
        return (resp, changed);
    }
    let Some(cr) = out.cursor_range else { return (resp, changed) };
    let ci = cr.primary.index.0;
    let bi = text.char_indices().nth(ci).map_or(text.len(), |(b, _)| b);
    let line_start = text[..bi].rfind('\n').map_or(0, |i| i + 1);
    let before = &text[line_start..bi];
    // what is being completed: a link after "[[" or a slash command after "/"
    let (q_start, q, slash) = if let Some(open) = before.rfind("[[") {
        (line_start + open + 2, before[open + 2..].to_string(), false)
    } else if let Some(sl) = before.rfind('/').filter(|i| (*i == 0 || before[..*i].ends_with(' ')) && !before[i + 1..].contains(' ') && before[i + 1..].len() < 24) {
        (line_start + sl + 1, before[sl + 1..].to_string(), true)
    } else {
        return (resp, changed);
    };
    if (!slash && (q.contains("]]") || q.contains('|'))) || ac.dismissed.as_deref() == Some(q.as_str()) {
        return (resp, changed);
    }
    if esc {
        ac.dismissed = Some(q);
        return (resp, changed);
    }
    let cands: Vec<(String, Option<EditOp>)> = if slash {
        let mut v: Vec<(usize, (String, EditOp))> = slash_commands().into_iter().filter_map(|(n, o)| md::fuzzy(&q, n).map(|s| (s, (n.to_string(), o)))).collect();
        v.sort_by_key(|(s, _)| *s);
        v.into_iter().take(10).map(|(_, (n, o))| (n, Some(o))).collect()
    } else {
        // "Note#Hea" completes headings of that note, plain text completes note names
        let (note_q, head_q) = match q.split_once('#') {
            Some((n, h)) => (n.to_lowercase(), Some(h)),
            None => (q.to_lowercase(), None),
        };
        let mut v: Vec<(usize, &String)> = names
            .iter()
            .filter_map(|n| match (head_q, n.split_once('#')) {
                (None, None) => md::fuzzy(&q, n).map(|s| (s, n)),
                (Some(h), Some((nn, nh))) if nn.to_lowercase() == note_q => md::fuzzy(h, nh).map(|s| (s, n)),
                _ => None,
            })
            .collect();
        v.sort_by_key(|(s, n)| (*s, n.len()));
        v.into_iter().take(8).map(|(_, n)| (n.clone(), None)).collect()
    };
    if cands.is_empty() {
        return (resp, changed);
    }
    if down {
        ac.sel += 1;
    }
    if up {
        ac.sel = ac.sel.saturating_sub(1);
    }
    ac.sel = ac.sel.min(cands.len() - 1);
    if pick {
        let (name, op) = cands[ac.sel].clone();
        ac.sel = 0;
        match op {
            Some(op) => {
                // drop the typed "/query", then run the command there
                text.replace_range(q_start - 1..bi, "");
                let at = text[..q_start - 1].chars().count();
                let (ca, cb) = apply(text, at, at, &op);
                let mut st = out.state.clone();
                st.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(ca), CCursor::new(cb))));
                st.store(ui.ctx(), id);
            }
            None => {
                let close = if text[bi..].starts_with("]]") { "" } else { "]]" };
                text.replace_range(q_start..bi, &format!("{name}{close}"));
                let at = text[..q_start].chars().count() + name.chars().count() + 2;
                set_cursor(ui, CCursor::new(at));
            }
        }
        return (resp, true);
    }
    ac.active = true;
    // popup under the cursor
    let cpos = out.galley.pos_from_cursor(cr.primary).translate(out.galley_pos.to_vec2());
    egui::Area::new(id.with("ac")).order(egui::Order::Foreground).fixed_pos(cpos.left_bottom() + Vec2::new(0.0, 4.0)).show(ui.ctx(), |ui| {
        egui::Frame::new().fill(p.side).stroke(Stroke::new(1.0, p.border)).corner_radius(8.0).inner_margin(6.0).show(ui, |ui| {
            ui.set_width(300.0);
            for (i, (n, _)) in cands.iter().enumerate() {
                let (r, _) = ui.allocate_exact_size(Vec2::new(300.0, 28.0), egui::Sense::hover());
                if i == ac.sel {
                    ui.painter().rect_filled(r, 5.0, p.hover);
                }
                let shown = n.split_once('#').map_or(n.clone(), |(a, b)| format!("{a} › {b}"));
                ui.painter().text(r.left_center() + Vec2::new(10.0, 0.0), Align2::LEFT_CENTER, shown, FontId::proportional(14.5), p.text);
            }
            ui.label(RichText::new(crate::i18n::tr("↑↓ to navigate · Enter to insert · Esc to dismiss")).size(11.5).color(p.faint));
        });
    });
    (resp, changed)
}

/// Commands offered after typing "/" in the editor.
pub fn slash_commands() -> Vec<(&'static str, EditOp)> {
    let now = crate::now();
    vec![
        ("Heading 1", EditOp::Line(LineOp::Heading(1))),
        ("Heading 2", EditOp::Line(LineOp::Heading(2))),
        ("Heading 3", EditOp::Line(LineOp::Heading(3))),
        ("Bullet list", EditOp::Line(LineOp::Bullet)),
        ("Numbered list", EditOp::Line(LineOp::Number)),
        ("Task", EditOp::Line(LineOp::Task)),
        ("Quote", EditOp::Line(LineOp::Quote)),
        ("Callout", EditOp::Insert("> [!note] \u{0}\n> ".into())),
        ("Code block", EditOp::Insert("```\n\u{0}\n```".into())),
        ("Table", EditOp::Insert("| Column 1 | Column 2 |\n| --- | --- |\n| \u{0} |  |".into())),
        ("Divider", EditOp::Insert("---\n\u{0}".into())),
        ("Math block", EditOp::Insert("$$\n\u{0}\n$$".into())),
        ("Mermaid diagram", EditOp::Insert("```mermaid\ngraph TD\n  A[Start\u{0}] --> B[End]\n```".into())),
        ("Footnote", EditOp::Insert("[^1]\u{0}".into())),
        ("Internal link", EditOp::Insert("[[\u{0}]]".into())),
        ("Embed file", EditOp::Insert("![[\u{0}]]".into())),
        ("Bold", EditOp::Wrap("**", "**")),
        ("Italic", EditOp::Wrap("*", "*")),
        ("Highlight", EditOp::Wrap("==", "==")),
        ("Base", EditOp::Insert(format!("```base\n{}```\n\u{0}", crate::bases::NEW_BASE))),
        ("Today's date", EditOp::Insert(now.strftime("%Y-%m-%d").to_string())),
        ("Current time", EditOp::Insert(now.strftime("%H:%M").to_string())),
    ]
}

/// A Format or Insert menu action.
#[derive(Clone, Debug)]
pub enum EditOp {
    /// wrap the selection: prefix, suffix
    Wrap(&'static str, &'static str),
    /// line formatting for every selected line
    Line(LineOp),
    /// replace the selection; `\u{0}` marks where the cursor goes
    Insert(String),
    /// strip inline markers from the selection
    Clear,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LineOp {
    Heading(usize),
    Bullet,
    Number,
    Task,
    Quote,
}

fn byte(text: &str, ci: usize) -> usize {
    text.char_indices().nth(ci).map_or(text.len(), |(b, _)| b)
}

/// Strip a heading/list/task/quote marker; returns (indent, marker, rest).
fn split_marker(line: &str) -> (&str, &str, &str) {
    let t = line.trim_start();
    let indent = &line[..line.len() - t.len()];
    let n = if let Some((lvl, _)) = md::heading(t) {
        lvl + 1
    } else if let Some(k) = md::task(t) {
        t.len() - k.body.len()
    } else if t.starts_with("- ") || t.starts_with("* ") || t.starts_with("+ ") || t.starts_with("> ") {
        2
    } else if let Some(d) = t.find(". ").filter(|d| *d > 0 && *d < 4 && t[..*d].bytes().all(|b| b.is_ascii_digit())) {
        d + 2
    } else {
        0
    };
    (indent, &t[..n], &t[n..])
}

/// Lines a selection over several lines leaves alone: blank lines, table rows, rules.
fn keep_line(t: &str) -> bool {
    t.is_empty() || t.starts_with('|') || (t.len() >= 3 && ["-", "*", "_"].iter().any(|c| t.replace(' ', "").trim_matches(c.chars().next().unwrap()).is_empty()))
}

fn is_fence(t: &str) -> bool {
    t.starts_with("```") || t.starts_with("~~~")
}

/// Rewrite the selected text (bytes ba..bb) line by line, so the structure survives:
/// heading/list/quote markers stay in front, and a selection over several lines
/// skips blank lines, table rows, rules and code blocks. Returns the new selection (chars).
fn map_lines(text: &mut String, ba: usize, bb: usize, f: impl Fn(&str) -> String) -> (usize, usize) {
    let multi = text[ba..bb].contains('\n');
    let mut out = String::with_capacity(text.len() + 16);
    let (mut fence, mut pos) = (false, 0);
    let (mut first, mut last) = (None, 0);
    for line in text.split('\n') {
        let (ls, le) = (pos, pos + line.len());
        pos = le + 1;
        if ls > 0 {
            out.push('\n');
        }
        let t = line.trim_start();
        let skip = multi && (fence || is_fence(t) || keep_line(t));
        fence ^= is_fence(t);
        let (indent, marker, _) = split_marker(line);
        let (s, e) = (ba.max(ls + indent.len() + marker.len()), bb.min(le));
        let core = if skip || s >= e { "" } else { text[s..e].trim() };
        if core.is_empty() {
            out.push_str(line);
            continue;
        }
        let cs = s + text[s..e].len() - text[s..e].trim_start().len();
        out.push_str(&text[ls..cs]);
        first.get_or_insert(out.len());
        out.push_str(&f(core));
        last = out.len();
        out.push_str(&text[cs + core.len()..le]);
    }
    let Some(first) = first else { return (text[..ba].chars().count(), text[..bb].chars().count()) };
    let sel = (out[..first].chars().count(), out[..last].chars().count());
    *text = out;
    sel
}

/// Apply `op` to the char range a..b of `text`; returns the new selection (chars).
pub fn apply(text: &mut String, a: usize, b: usize, op: &EditOp) -> (usize, usize) {
    let (ba, bb) = (byte(text, a), byte(text, b));
    match op {
        // nothing selected: an empty pair with the cursor inside
        EditOp::Wrap(pre, post) if ba == bb => {
            text.insert_str(ba, &format!("{pre}{post}"));
            let s = a + pre.chars().count();
            (s, s)
        }
        EditOp::Wrap(pre, post) => {
            let (s, e) = map_lines(text, ba, bb, |t| format!("{pre}{t}{post}"));
            // one line: select the text inside the markers
            if text.chars().skip(s).take(e - s).any(|c| c == '\n') { (s, e) } else { (s + pre.chars().count(), e - post.chars().count()) }
        }
        EditOp::Insert(ins) => {
            let (before, after) = ins.split_once('\u{0}').unwrap_or((ins.as_str(), ""));
            text.replace_range(ba..bb, &format!("{before}{after}"));
            let c = a + before.chars().count();
            (c, c)
        }
        EditOp::Clear => map_lines(text, ba, bb, |t| ["**", "__", "~~", "==", "*", "_", "`"].iter().fold(t.to_string(), |t, m| t.replace(m, ""))),
        EditOp::Line(l) => {
            let ls = text[..ba].rfind('\n').map_or(0, |i| i + 1);
            let le = text[bb..].find('\n').map_or(text.len(), |i| bb + i);
            let block = text[ls..le].to_string();
            let mut lines: Vec<String> = Vec::new();
            // several lines: blank lines, tables, rules and code blocks keep out of it
            let multi = block.contains('\n');
            let mut fence = text[..ls].split('\n').filter(|l| is_fence(l.trim_start())).count() % 2 == 1;
            let mut k = 0;
            for line in block.split('\n') {
                let t = line.trim_start();
                let skip = multi && (fence || is_fence(t) || keep_line(t));
                fence ^= is_fence(t);
                if skip {
                    lines.push(line.to_string());
                    continue;
                }
                k += 1;
                let (indent, marker, rest) = split_marker(line);
                let want = match l {
                    LineOp::Heading(0) => String::new(),
                    LineOp::Heading(n) => format!("{} ", "#".repeat(*n)),
                    LineOp::Bullet => "- ".into(),
                    LineOp::Number => format!("{k}. "),
                    LineOp::Task => "- [ ] ".into(),
                    LineOp::Quote => "> ".into(),
                };
                // same marker again toggles it off
                let same = marker == want || (*l == LineOp::Number && !marker.is_empty() && marker.ends_with(". ")) || (*l == LineOp::Task && md::task(marker).is_some());
                lines.push(format!("{indent}{}{rest}", if same { "" } else { want.as_str() }));
            }
            let new = lines.join("\n");
            let start = text[..ls].chars().count();
            let n = new.chars().count();
            text.replace_range(ls..le, &new);
            (start + n, start + n)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn edit_ops() {
        let mut t = String::from("hello world");
        assert_eq!(apply(&mut t, 6, 11, &EditOp::Wrap("**", "**")), (8, 13));
        assert_eq!(t, "hello **world**");
        let mut t = String::from("## Title\nnext");
        apply(&mut t, 3, 3, &EditOp::Line(LineOp::Heading(1)));
        assert_eq!(t, "# Title\nnext");
        apply(&mut t, 2, 2, &EditOp::Line(LineOp::Heading(1)));
        assert_eq!(t, "Title\nnext");
        let mut t = String::from("a\nb");
        apply(&mut t, 0, 3, &EditOp::Line(LineOp::Task));
        assert_eq!(t, "- [ ] a\n- [ ] b");
        // over several lines the structure stays: markers, blank lines, code
        let src = "# Title\n\n- one\n- two\n\n```\ncode\n```\nend";
        let mut t = String::from(src);
        let n = t.chars().count();
        apply(&mut t, 0, n, &EditOp::Wrap("**", "**"));
        assert_eq!(t, "# **Title**\n\n- **one**\n- **two**\n\n```\ncode\n```\n**end**");
        let n = t.chars().count();
        apply(&mut t, 0, n, &EditOp::Clear);
        assert_eq!(t, src);
        // from the middle of one line to the middle of another
        let mut t = String::from("- alpha beta\n- gamma delta");
        apply(&mut t, 8, 20, &EditOp::Wrap("*", "*"));
        assert_eq!(t, "- alpha *beta*\n- *gamma* delta");
        let mut t = String::from("a\n\nb");
        apply(&mut t, 0, 4, &EditOp::Line(LineOp::Number));
        assert_eq!(t, "1. a\n\n2. b");
        let mut t = String::from("x");
        assert_eq!(apply(&mut t, 1, 1, &EditOp::Insert("[[\u{0}]]".into())), (3, 3));
        assert_eq!(t, "x[[]]");
    }
    #[test]
    fn enter_completes_link() {
        let ctx = egui::Context::default();
        let p = md::pal(true);
        let names = vec!["Wochenplanung".to_string(), "Ideen".to_string()];
        let mut text = String::from("siehe [[Wo");
        let mut ac = Ac::default();
        for frame in 0..5 {
            let mut input = egui::RawInput { focused: true, ..Default::default() };
            if frame == 4 {
                input.events.push(egui::Event::Key { key: Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE });
            }
            let mut out = ctx.run_ui(input, |ui| {
                editor(ui, Id::new("t"), &mut text, 1, 14.0, &p, &names, &mut ac, frame == 0, None, &mut None);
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
            let mut input = egui::RawInput { focused: true, ..Default::default() };
            if frame == 4 {
                input.events.push(egui::Event::Key { key: Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE });
            }
            let mut out = ctx.run_ui(input, |ui| {
                editor(ui, Id::new("t"), &mut text, 1, 14.0, &p, names, &mut ac, frame == 0, None, &mut None);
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
            let mut input = egui::RawInput { focused: true, ..Default::default() };
            input.events.push(egui::Event::PointerMoved(pos));
            if frame == 1 {
                input.events.push(egui::Event::Key { key: Key::A, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::COMMAND });
            }
            if frame == 2 || frame == 3 {
                input.events.push(egui::Event::PointerButton { pos, button: egui::PointerButton::Secondary, pressed: frame == 2, modifiers: Modifiers::NONE });
            }
            // a menu entry was picked: it applies to the text selected before the right-click
            let mut op = (frame == 6).then_some(EditOp::Wrap("**", "**"));
            let mut out = ctx.run_ui(input, |ui| {
                let (r, _) = editor(ui, Id::new("t"), &mut text, 1, 14.0, &p, &[], &mut ac, frame == 0, None, &mut op);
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
            let mut input = egui::RawInput { focused: true, ..Default::default() };
            input.events.push(egui::Event::PointerMoved(away));
            if frame == 1 {
                input.events.push(egui::Event::Key { key: Key::A, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::COMMAND });
            }
            set_app_menu((2..5).contains(&frame));
            if frame == 3 || frame == 4 {
                input.events.push(egui::Event::PointerButton { pos: away, button: egui::PointerButton::Primary, pressed: frame == 3, modifiers: Modifiers::NONE });
            }
            let mut op = (frame == 5).then_some(EditOp::Wrap("**", "**"));
            let mut out = ctx.run_ui(input, |ui| {
                let (r, _) = editor(ui, Id::new("t"), &mut text, 1, 14.0, &p, &[], &mut ac, frame == 0, None, &mut op);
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
                let mut input = egui::RawInput { focused: true, ..Default::default() };
                if frame == 2 {
                    input.events.push(egui::Event::Key { key: Key::A, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::COMMAND });
                }
                if frame == 4 {
                    input.events.push(ev.clone());
                }
                let mut out = ctx.run_ui(input, |ui| {
                    editor(ui, Id::new("t"), &mut text, 1, 14.0, &p, &[], &mut ac, frame == 0, None, &mut None);
                });
                out.textures_delta.clear();
            }
            text
        };
        let key = |key| egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE };
        assert_eq!(run(key(Key::Backspace)), "");
        assert_eq!(run(key(Key::Delete)), "");
        assert_eq!(run(egui::Event::Text("x".into())), "x");
    }
    /// Escape drops a selection, Cmd+Shift+K deletes the line, cut without a selection takes the line.
    #[test]
    fn line_shortcuts() {
        let key = |key, modifiers| egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers };
        let run = |evs: &[egui::Event]| {
            let ctx = egui::Context::default();
            let p = md::pal(true);
            let mut text = String::from("one\ntwo\nthree");
            let mut ac = Ac::default();
            let mut copied = String::new();
            for frame in 0..(4 + evs.len() * 2) {
                let mut input = egui::RawInput { focused: true, ..Default::default() };
                // the cursor starts at the end, in "three"
                if frame >= 4 && frame % 2 == 0 {
                    input.events.push(evs[(frame - 4) / 2].clone());
                }
                let mut out = ctx.run_ui(input, |ui| {
                    editor(ui, Id::new("t"), &mut text, 1, 14.0, &p, &[], &mut ac, frame == 0, None, &mut None);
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
        assert_eq!(run(&[key(Key::K, Modifiers::COMMAND | Modifiers::SHIFT)]).0, "one\ntwo");
        assert_eq!(run(&[up.clone(), key(Key::K, Modifiers::COMMAND | Modifiers::SHIFT), egui::Event::Text("x".into())]).0, "one\nxthree");
        assert_eq!(run(&[up.clone(), egui::Event::Cut]), ("one\nthree".into(), "two\n".into()));
        assert_eq!(run(&[egui::Event::Copy]), ("one\ntwo\nthree".into(), "three\n".into()));
        // select all, Escape, type: nothing is replaced and the editor still has the focus
        assert_eq!(run(&[key(Key::A, Modifiers::COMMAND), key(Key::Escape, Modifiers::NONE), egui::Event::Text("x".into())]).0, "one\ntwo\nthreex");
    }
    #[test]
    fn enter_in_editor_continues_list() {
        assert_eq!(type_and_enter("\t- item", &[]), "\t- item\n\t- ");
        assert_eq!(type_and_enter("> quote", &[]), "> quote\n> ");
    }
    #[test]
    fn enter_keeps_structure() {
        let go = |t: &str| {
            let mut s = t.to_string();
            let c = on_enter(&mut s, t.chars().count());
            (s, c)
        };
        assert_eq!(go("- one").0, "- one\n- ");
        assert_eq!(go("\t- one").0, "\t- one\n\t- ");
        assert_eq!(go("    * deep").0, "    * deep\n    * ");
        assert_eq!(go("3. three").0, "3. three\n4. ");
        assert_eq!(go("- [x] done").0, "- [x] done\n- [ ] ");
        assert_eq!(go("> quoted").0, "> quoted\n> ");
        assert_eq!(go("> - in quote").0, "> - in quote\n> - ");
        assert_eq!(go("> [!note] Title").0, "> [!note] Title\n> ");
        assert_eq!(go("plain").0, "plain\n");
        // empty items end the structure, indented ones move out a level
        assert_eq!(go("- one\n- ").0, "- one\n");
        assert_eq!(go("- one\n\t- ").0, "- one\n- ");
        assert_eq!(go("> a\n> ").0, "> a\n");
        // splitting in the middle carries the rest onto the new item
        let mut s = String::from("- abcd");
        assert_eq!(on_enter(&mut s, 4), 7);
        assert_eq!(s, "- ab\n- cd");
        // tab / shift+tab
        let mut s = String::from("- a");
        assert_eq!(indent_line(&mut s, 3, true), 4);
        assert_eq!(s, "\t- a");
        indent_line(&mut s, 4, false);
        assert_eq!(s, "- a");
    }
    #[test]
    fn substitutions() {
        let all = (true, true, true);
        let mut t = String::from("say \"");
        assert_eq!(smart_fix(&mut t, 5, all), Some(5));
        assert_eq!(t, "say “");
        let mut t = String::from("“hi\"");
        smart_fix(&mut t, 4, all);
        assert_eq!(t, "“hi”");
        let mut t = String::from("it'");
        smart_fix(&mut t, 3, all);
        assert_eq!(t, "it’");
        let mut t = String::from("a --");
        smart_fix(&mut t, 4, all);
        assert_eq!(t, "a —");
        let mut t = String::from("--");
        assert_eq!(smart_fix(&mut t, 2, all), None);
        let mut t = String::from("x (c)");
        smart_fix(&mut t, 5, all);
        assert_eq!(t, "x ©");
        let mut t = String::from("`a \"");
        assert_eq!(smart_fix(&mut t, 4, all), None);
        let mut t = String::from("---\ntitle: \"");
        assert_eq!(smart_fix(&mut t, 12, all), None);
    }
    #[test]
    fn slash_and_headings() {
        assert_eq!(type_and_enter("Title /head", &[]), "# Title ");
        let names = vec!["Plan".to_string(), "Plan#Goals".to_string(), "Plan#Budget".to_string()];
        assert_eq!(type_and_enter("see [[Plan#bud", &names), "see [[Plan#Budget]]");
    }
}
