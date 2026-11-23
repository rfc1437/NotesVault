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
pub fn editor(ui: &mut egui::Ui, id: Id, text: &mut String, rows: usize, size: f32, p: &Pal, names: &[String], ac: &mut Ac, focus: bool, click: Option<Pos2>, op: &mut Option<EditOp>) -> (egui::Response, bool) {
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

    // a pending Format/Insert menu action applies to the focused editor
    if resp.has_focus() {
        if let Some(o) = op.take() {
            let (a, b) = out.cursor_range.map_or((text.chars().count(), text.chars().count()), |r| {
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
            ui.label(RichText::new("↑↓ to navigate · Enter to insert · Esc to dismiss").size(11.5).color(p.faint));
        });
    });
    changed |= false;
    (resp, changed)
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
    } else if t.starts_with("- [ ] ") || t.starts_with("- [x] ") || t.starts_with("- [X] ") {
        6
    } else if t.starts_with("- ") || t.starts_with("* ") || t.starts_with("+ ") || t.starts_with("> ") {
        2
    } else if let Some(d) = t.find(". ").filter(|d| *d > 0 && *d < 4 && t[..*d].bytes().all(|b| b.is_ascii_digit())) {
        d + 2
    } else {
        0
    };
    (indent, &t[..n], &t[n..])
}

/// Apply `op` to the char range a..b of `text`; returns the new selection (chars).
pub fn apply(text: &mut String, a: usize, b: usize, op: &EditOp) -> (usize, usize) {
    let (ba, bb) = (byte(text, a), byte(text, b));
    match op {
        EditOp::Wrap(pre, post) => {
            let sel = text[ba..bb].to_string();
            text.replace_range(ba..bb, &format!("{pre}{sel}{post}"));
            let s = a + pre.chars().count();
            (s, s + sel.chars().count())
        }
        EditOp::Insert(ins) => {
            let (before, after) = ins.split_once('\u{0}').unwrap_or((ins.as_str(), ""));
            text.replace_range(ba..bb, &format!("{before}{after}"));
            let c = a + before.chars().count();
            (c, c)
        }
        EditOp::Clear => {
            let mut sel = text[ba..bb].to_string();
            for m in ["**", "__", "~~", "==", "*", "_", "`"] {
                sel = sel.replace(m, "");
            }
            let n = sel.chars().count();
            text.replace_range(ba..bb, &sel);
            (a, a + n)
        }
        EditOp::Line(l) => {
            let ls = text[..ba].rfind('\n').map_or(0, |i| i + 1);
            let le = text[bb..].find('\n').map_or(text.len(), |i| bb + i);
            let block = text[ls..le].to_string();
            let mut lines: Vec<String> = Vec::new();
            for (k, line) in block.split('\n').enumerate() {
                let (indent, marker, rest) = split_marker(line);
                let want = match l {
                    LineOp::Heading(0) => String::new(),
                    LineOp::Heading(n) => format!("{} ", "#".repeat(*n)),
                    LineOp::Bullet => "- ".into(),
                    LineOp::Number => format!("{}. ", k + 1),
                    LineOp::Task => "- [ ] ".into(),
                    LineOp::Quote => "> ".into(),
                };
                // same marker again toggles it off
                let same = marker == want || (*l == LineOp::Number && !marker.is_empty() && marker.ends_with(". ")) || (*l == LineOp::Task && marker.starts_with("- ["));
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
}
