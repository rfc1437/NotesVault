//! Markdown text editor with `[[` link completion and click-to-cursor placement.
use crate::md::{self, Pal};
use eframe::egui::{self, Align2, FontId, Id, Key, Modifiers, Pos2, RichText, Stroke, Vec2, text::CCursor, text::CCursorRange};

/// Completion popup state, kept between frames.
#[derive(Default)]
pub struct Ac {
    sel: usize,
    active: bool,
    dismissed: Option<String>,
}

/// Show the editor. `focus`: take the focus now and put the cursor at `click` (or the end).
/// Returns (response, changed).
#[allow(clippy::too_many_arguments)]
pub fn editor(ui: &mut egui::Ui, id: Id, text: &mut String, rows: usize, size: f32, p: &Pal, names: &[String], ac: &mut Ac, focus: bool, click: Option<Pos2>) -> (egui::Response, bool) {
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
    // ponytail: re-highlights every frame; cache by text hash if huge notes get slow.
    let mut lay = |ui: &egui::Ui, b: &dyn egui::TextBuffer, wrap: f32| {
        let mut job = md::highlight(b.as_str(), size, p);
        job.wrap.max_width = wrap;
        ui.fonts_mut(|f| f.layout_job(job))
    };
    let out = egui::TextEdit::multiline(text).id(id).frame(egui::Frame::NONE).margin(Vec2::ZERO).desired_width(f32::INFINITY).desired_rows(rows).lock_focus(true).layouter(&mut lay).show(ui);
    let resp = out.response.response.clone();
    let mut changed = resp.changed();
    let set_cursor = |ui: &egui::Ui, at: CCursor| {
        let mut st = out.state.clone();
        st.cursor.set_char_range(Some(CCursorRange::one(at)));
        st.store(ui.ctx(), id);
    };
    if focus {
        resp.request_focus();
        let at = match click {
            Some(pos) => out.galley.cursor_from_pos(pos - out.galley_pos),
            None => CCursor::new(text.chars().count()),
        };
        set_cursor(ui, at);
    }

    ac.active = false;
    if !resp.has_focus() {
        return (resp, changed);
    }
    let Some(cr) = out.cursor_range else { return (resp, changed) };
    let ci = cr.primary.index.0;
    let bi = text.char_indices().nth(ci).map_or(text.len(), |(b, _)| b);
    let line_start = text[..bi].rfind('\n').map_or(0, |i| i + 1);
    let Some(open) = text[line_start..bi].rfind("[[") else { return (resp, changed) };
    let q_start = line_start + open + 2;
    let q = text[q_start..bi].to_string();
    if q.contains("]]") || q.contains('|') || q.contains('#') || ac.dismissed.as_deref() == Some(q.as_str()) {
        return (resp, changed);
    }
    if esc {
        ac.dismissed = Some(q);
        return (resp, changed);
    }
    let mut cands: Vec<(usize, &String)> = names.iter().filter_map(|n| md::fuzzy(&q, n).map(|s| (s, n))).collect();
    cands.sort_by_key(|(s, n)| (*s, n.len()));
    cands.truncate(8);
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
        let name = cands[ac.sel].1.clone();
        let close = if text[bi..].starts_with("]]") { "" } else { "]]" };
        text.replace_range(q_start..bi, &format!("{name}{close}"));
        let at = text[..q_start].chars().count() + name.chars().count() + 2;
        set_cursor(ui, CCursor::new(at));
        ac.sel = 0;
        return (resp, true);
    }
    ac.active = true;
    // popup under the cursor
    let cpos = out.galley.pos_from_cursor(cr.primary).translate(out.galley_pos.to_vec2());
    egui::Area::new(id.with("ac")).order(egui::Order::Foreground).fixed_pos(cpos.left_bottom() + Vec2::new(0.0, 4.0)).show(ui.ctx(), |ui| {
        egui::Frame::new().fill(p.side).stroke(Stroke::new(1.0, p.border)).corner_radius(8.0).inner_margin(6.0).show(ui, |ui| {
            ui.set_width(300.0);
            for (i, (_, n)) in cands.iter().enumerate() {
                let (r, _) = ui.allocate_exact_size(Vec2::new(300.0, 28.0), egui::Sense::hover());
                if i == ac.sel {
                    ui.painter().rect_filled(r, 5.0, p.hover);
                }
                ui.painter().text(r.left_center() + Vec2::new(10.0, 0.0), Align2::LEFT_CENTER, n.as_str(), FontId::proportional(14.5), p.text);
            }
            ui.label(RichText::new("↑↓ wählen · Enter einfügen · Esc schließen").size(11.5).color(p.faint));
        });
    });
    changed |= false;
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
            let mut input = egui::RawInput { focused: true, ..Default::default() };
            if frame == 4 {
                input.events.push(egui::Event::Key { key: Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE });
            }
            let mut out = ctx.run_ui(input, |ui| {
                editor(ui, Id::new("t"), &mut text, 1, 14.0, &p, &names, &mut ac, frame == 0, None);
            });
            out.textures_delta.clear();
        }
        assert_eq!(text, "siehe [[Wochenplanung]]");
    }
}
