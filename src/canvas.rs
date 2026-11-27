//! Canvas: cards on an infinite board, stored as JSON Canvas (`.canvas`).
use crate::md::{self, Pal, Rx};
use eframe::egui::{self, Align, Align2, Color32, CornerRadius, FontId, Id, Layout, Pos2, Rect, RichText, Sense, Shape, Stroke, Vec2, epaint::CubicBezierShape};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

#[derive(Serialize, Deserialize, Clone, Default)]
pub struct Doc {
    #[serde(default)]
    pub nodes: Vec<Node>,
    #[serde(default)]
    pub edges: Vec<Edge>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Deserialize, Clone)]
pub struct Node {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub file: Option<String>,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
    /// x, y, width and height as the file spells them (see `Doc::parse`): drawing works with
    /// less precision, and a card that was not moved or resized is saved as it was read
    #[serde(skip)]
    pub(crate) disk: [Option<serde_json::Number>; 4],
}

impl Serialize for Node {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let mut m = s.serialize_map(None)?;
        m.serialize_entry("id", &self.id)?;
        m.serialize_entry("type", &self.kind)?;
        for (i, (key, v)) in [("x", self.x), ("y", self.y), ("width", self.width), ("height", self.height)].into_iter().enumerate() {
            match self.disk[i].as_ref().filter(|n| n.as_f64().map(|f| f as f32) == Some(v)) {
                Some(n) => m.serialize_entry(key, n)?,
                None => m.serialize_entry(key, &(v.round() as i64))?, // set here: whole numbers
            }
        }
        for (key, v) in [("text", &self.text), ("file", &self.file), ("url", &self.url), ("label", &self.label), ("color", &self.color)] {
            if let Some(v) = v {
                m.serialize_entry(key, v)?;
            }
        }
        for (key, v) in &self.extra {
            m.serialize_entry(key, v)?;
        }
        m.end()
    }
}

impl Doc {
    /// Read a canvas. `None` for what is no canvas.
    pub fn parse(text: &str) -> Option<Doc> {
        let raw: Value = serde_json::from_str(text).ok()?;
        let mut doc: Doc = serde_json::from_value(raw.clone()).ok()?;
        for (n, r) in doc.nodes.iter_mut().zip(raw["nodes"].as_array().into_iter().flatten()) {
            n.disk = ["x", "y", "width", "height"].map(|k| r[k].as_number().cloned());
        }
        Some(doc)
    }
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Edge {
    pub id: String,
    pub from_node: String,
    pub to_node: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_side: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to_side: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

pub fn new_id() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos() as u64;
    format!("{:016x}", t ^ (N.fetch_add(1, Ordering::Relaxed) << 48))
}

impl Node {
    pub fn new(kind: &str, pos: Vec2, size: Vec2) -> Self {
        Node { id: new_id(), kind: kind.into(), x: pos.x, y: pos.y, width: size.x, height: size.y, text: None, file: None, url: None, label: None, color: None, extra: Map::new(), disk: Default::default() }
    }
}

pub struct View {
    pub doc: Doc,
    pub pan: Vec2,
    pub zoom: f32,
    pub sel: Option<String>,
    pub editing: Option<String>,
    pub linking: Option<(String, &'static str)>,
    pub dirty: bool,
    fit: bool,
}

impl View {
    pub fn new(doc: Doc) -> Self {
        // centre the existing cards
        let mut v = View { doc, pan: Vec2::ZERO, zoom: 1.0, sel: None, editing: None, linking: None, dirty: false, fit: true };
        if let Some(b) = v.bounds() {
            v.pan = -b.center().to_vec2();
        }
        v
    }
    fn fit_to(&mut self, rect: Rect) {
        if let Some(b) = self.bounds() {
            self.pan = -b.center().to_vec2();
            self.zoom = (rect.width() / (b.width() + 120.0)).min(rect.height() / (b.height() + 160.0)).clamp(0.1, 1.0);
        } else {
            self.pan = Vec2::ZERO;
            self.zoom = 1.0;
        }
    }
    fn bounds(&self) -> Option<Rect> {
        self.doc.nodes.iter().map(rect_of).reduce(|a, b| a.union(b))
    }
}

pub enum Out {
    OpenFile(String),
    AddNote(Vec2),
}

fn rect_of(n: &Node) -> Rect {
    Rect::from_min_size(Pos2::new(n.x, n.y), Vec2::new(n.width, n.height))
}

pub fn color_of(c: &Option<String>, p: &Pal) -> Color32 {
    match c.as_deref() {
        Some("1") => Color32::from_rgb(0xe9, 0x31, 0x47),
        Some("2") => Color32::from_rgb(0xec, 0x75, 0x00),
        Some("3") => Color32::from_rgb(0xe0, 0xac, 0x00),
        Some("4") => Color32::from_rgb(0x08, 0xb9, 0x4e),
        Some("5") => Color32::from_rgb(0x00, 0xbf, 0xbc),
        Some("6") => Color32::from_rgb(0x78, 0x52, 0xee),
        Some(h) if h.starts_with('#') && h.len() == 7 => {
            let v = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).unwrap_or(128);
            Color32::from_rgb(v(1), v(3), v(5))
        }
        _ => p.faint,
    }
}

const SIDES: [&str; 4] = ["top", "right", "bottom", "left"];

fn side_pt(r: Rect, side: &str) -> Pos2 {
    match side {
        "top" => r.center_top(),
        "bottom" => r.center_bottom(),
        "left" => r.left_center(),
        _ => r.right_center(),
    }
}

fn normal(side: &str) -> Vec2 {
    match side {
        "top" => -Vec2::Y,
        "bottom" => Vec2::Y,
        "left" => -Vec2::X,
        _ => Vec2::X,
    }
}

fn auto_sides(a: Rect, b: Rect) -> (&'static str, &'static str) {
    let d = b.center() - a.center();
    if d.x.abs() > d.y.abs() {
        if d.x > 0.0 { ("right", "left") } else { ("left", "right") }
    } else if d.y > 0.0 {
        ("bottom", "top")
    } else {
        ("top", "bottom")
    }
}

fn curve(painter: &egui::Painter, a: Pos2, an: Vec2, b: Pos2, bn: Vec2, stroke: Stroke, arrow: bool) {
    let k = ((b - a).length() * 0.4).clamp(20.0, 150.0);
    let c1 = a + an * k;
    let c2 = b + bn * k;
    painter.add(CubicBezierShape::from_points_stroke([a, c1, c2, b], false, Color32::TRANSPARENT, stroke));
    if arrow {
        let dir = (b - c2).normalized();
        let side = Vec2::new(-dir.y, dir.x);
        let s = 6.0 + stroke.width * 2.0;
        painter.add(Shape::convex_polygon(vec![b, b - dir * s * 1.6 + side * s * 0.8, b - dir * s * 1.6 - side * s * 0.8], stroke.color, Stroke::NONE));
    }
}

/// Draw and edit the canvas. `note_text` reads a vault file for file cards.
pub fn show(ui: &mut egui::Ui, v: &mut View, rx: &Rx, note_text: &dyn Fn(&str) -> Option<String>) -> Vec<Out> {
    let p = rx.p;
    let mut out = vec![];
    let (rect, bg) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, p.bg);
    // keep the cards framed until the first pan/zoom/edit (window may still be settling)
    if v.fit {
        v.fit_to(rect);
    }

    // pan & zoom
    if bg.dragged() {
        v.fit = false;
        v.pan += bg.drag_delta() / v.zoom;
    }
    if ui.rect_contains_pointer(rect) && v.editing.is_none() {
        let (scroll, zoom, ptr) = ui.input(|i| (i.smooth_scroll_delta, i.zoom_delta(), i.pointer.hover_pos()));
        if zoom != 1.0 || scroll != Vec2::ZERO {
            v.fit = false;
        }
        if zoom != 1.0 {
            let old = v.zoom;
            v.zoom = (v.zoom * zoom).clamp(0.1, 4.0);
            if let Some(m) = ptr {
                // keep the point under the pointer still
                let c = rect.center().to_vec2();
                let w = (m.to_vec2() - c) / old - v.pan;
                v.pan = (m.to_vec2() - c) / v.zoom - w;
            }
        } else {
            v.pan += scroll / v.zoom;
        }
    }
    let z = v.zoom;
    let origin = rect.center() + v.pan * z;
    let to_s = |w: Pos2| origin + w.to_vec2() * z;
    let to_w = |s: Pos2| Pos2::ZERO + (s - origin) / z;
    let srect = |n: &Node| Rect::from_min_max(to_s(rect_of(n).min), to_s(rect_of(n).max));

    // dot grid
    let step = 20.0 * z * if z < 0.5 { 4.0 } else { 1.0 };
    let dot = p.border;
    let mut x = rect.left() + (origin.x - rect.left()).rem_euclid(step);
    while x < rect.right() {
        let mut y = rect.top() + (origin.y - rect.top()).rem_euclid(step);
        while y < rect.bottom() {
            painter.circle_filled(Pos2::new(x, y), 1.0, dot);
            y += step;
        }
        x += step;
    }

    if bg.double_clicked() {
        if let Some(m) = bg.interact_pointer_pos() {
            let n = Node { text: Some(String::new()), ..Node::new("text", to_w(m).to_vec2() - Vec2::new(125.0, 30.0), Vec2::new(250.0, 60.0)) };
            v.sel = Some(n.id.clone());
            v.editing = Some(n.id.clone());
            v.doc.nodes.push(n);
            v.dirty = true;
        }
    } else if bg.clicked() {
        v.sel = None;
        v.editing = None;
    }

    // edges
    for e in &v.doc.edges {
        let (Some(a), Some(b)) = (v.doc.nodes.iter().find(|n| n.id == e.from_node), v.doc.nodes.iter().find(|n| n.id == e.to_node)) else { continue };
        let (ra, rb) = (srect(a), srect(b));
        let (sa, sb) = auto_sides(ra, rb);
        let sa = e.from_side.as_deref().unwrap_or(sa);
        let sb = e.to_side.as_deref().unwrap_or(sb);
        let col = if e.color.is_some() { color_of(&e.color, p) } else { p.muted };
        curve(&painter, side_pt(ra, sa), normal(sa), side_pt(rb, sb), normal(sb), Stroke::new(2.0 * z.sqrt(), col), true);
        if let Some(l) = &e.label {
            let mid = side_pt(ra, sa).lerp(side_pt(rb, sb), 0.5);
            let g = painter.layout_no_wrap(l.clone(), FontId::proportional(13.0 * z), p.text);
            painter.rect_filled(Rect::from_center_size(mid, g.size() + Vec2::splat(6.0)), 4.0, p.bg);
            painter.galley(mid - g.size() / 2.0, g, p.text);
        }
    }

    // nodes: groups first so they sit behind cards
    let mut order: Vec<usize> = (0..v.doc.nodes.len()).collect();
    order.sort_by_key(|&i| v.doc.nodes[i].kind != "group");
    let mut remove: Option<String> = None;
    let mut new_edge: Option<Edge> = None;
    for i in order {
        let n = v.doc.nodes[i].clone();
        let r = srect(&n);
        if !r.intersects(rect) {
            continue;
        }
        let selected = v.sel.as_ref() == Some(&n.id);
        let col = color_of(&n.color, p);
        let border = if selected { p.accent } else if n.color.is_some() { col } else { p.border };
        if n.kind == "group" {
            painter.rect(r, CornerRadius::same(8), col.gamma_multiply(0.08), Stroke::new(1.5, border), egui::StrokeKind::Inside);
            if let Some(l) = &n.label {
                painter.text(r.left_top() - Vec2::new(0.0, 4.0), Align2::LEFT_BOTTOM, l, FontId::proportional(15.0 * z), p.muted);
            }
        } else {
            let fill = if n.color.is_some() { p.side.lerp_to_gamma(col, 0.12) } else { p.side };
            painter.rect(r, CornerRadius::same(8), fill, Stroke::new(if selected { 2.0 } else { 1.5 }, border), egui::StrokeKind::Inside);
            let editing = v.editing.as_ref() == Some(&n.id);
            if z > 0.25 && !editing {
                let inner = r.shrink(12.0 * z);
                let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(Layout::top_down(Align::Min)));
                cui.set_clip_rect(inner.intersect(rect));
                let sub = Rx { size: 15.0 * z, depth: 1, ..*rx };
                let mut ignore = vec![];
                match n.kind.as_str() {
                    "text" => {
                        let t = n.text.clone().unwrap_or_default();
                        let ls: Vec<&str> = t.split('\n').collect();
                        md::render(&mut cui, &ls, 1, &sub, &mut ignore);
                    }
                    "file" => {
                        let f = n.file.clone().unwrap_or_default();
                        if md::is_image(&f) {
                            let uri = format!("file://{}", rx.vault.join(&f).display());
                            cui.add(egui::Image::new(uri).fit_to_exact_size(inner.size()).corner_radius(4.0));
                        } else {
                            let name = std::path::Path::new(&f).file_stem().unwrap_or_default().to_string_lossy().into_owned();
                            cui.label(md::bold(RichText::new(name).size(18.0 * z)));
                            match note_text(&f) {
                                Some(t) => {
                                    let ls: Vec<&str> = t.split('\n').collect();
                                    md::render(&mut cui, &ls, 1, &sub, &mut ignore);
                                }
                                None => {
                                    cui.label(RichText::new(crate::i18n::tr("File not found")).color(p.muted).size(14.0 * z));
                                }
                            }
                        }
                    }
                    "link" => {
                        cui.label(RichText::new(n.url.clone().unwrap_or_default()).color(p.accent).size(15.0 * z));
                    }
                    _ => {}
                }
            }
        }

        // interaction (registered after the background, so cards win)
        let resp = ui.interact(if n.kind == "group" { Rect::from_min_size(r.min, Vec2::new(r.width(), 28.0 * z)) } else { r }, Id::new(("cnode", &n.id)), Sense::click_and_drag());
        if resp.clicked() || resp.drag_started() {
            v.sel = Some(n.id.clone());
            if v.editing.as_ref() != Some(&n.id) {
                v.editing = None;
            }
        }
        if resp.double_clicked() {
            match n.kind.as_str() {
                "text" => v.editing = Some(n.id.clone()),
                "file" => out.push(Out::OpenFile(n.file.clone().unwrap_or_default())),
                "link" => ui.ctx().open_url(egui::OpenUrl::new_tab(n.url.clone().unwrap_or_default())),
                _ => {}
            }
        }
        if resp.dragged() && v.editing.as_ref() != Some(&n.id) {
            let d = resp.drag_delta() / z;
            let node = &mut v.doc.nodes[i];
            node.x += d.x;
            node.y += d.y;
            v.dirty = true;
        }
        resp.context_menu(|ui| {
            ui.horizontal(|ui| {
                for c in ["1", "2", "3", "4", "5", "6"] {
                    let cc = color_of(&Some(c.into()), p);
                    if ui.add(egui::Button::new(RichText::new("●").color(cc)).frame(false)).clicked() {
                        v.doc.nodes[i].color = Some(c.into());
                        v.dirty = true;
                        ui.close();
                    }
                }
                let (xr, xresp) = ui.allocate_exact_size(Vec2::splat(22.0), Sense::click());
                crate::icons::draw(ui.painter(), xr, "close", if xresp.hovered() { p.text } else { p.muted });
                if xresp.on_hover_text(crate::i18n::tr("Remove color")).clicked() {
                    v.doc.nodes[i].color = None;
                    v.dirty = true;
                    ui.close();
                }
            });
            if n.kind == "text" && ui.button(crate::i18n::tr("Edit")).clicked() {
                v.editing = Some(n.id.clone());
                ui.close();
            }
            if ui.button(crate::i18n::tr("Remove connections")).clicked() {
                v.doc.edges.retain(|e| e.from_node != n.id && e.to_node != n.id);
                v.dirty = true;
                ui.close();
            }
            if ui.button(crate::i18n::tr("Delete")).clicked() {
                remove = Some(n.id.clone());
                ui.close();
            }
        });

        // text editing
        if v.editing.as_ref() == Some(&n.id) && n.kind == "text" {
            let inner = r.shrink(10.0 * z);
            let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(Layout::top_down(Align::Min)));
            let mut t = n.text.clone().unwrap_or_default();
            let size = 15.0 * z;
            let pal = p;
            let mut lay = |ui: &egui::Ui, buf: &dyn egui::TextBuffer, wrap: f32| {
                let mut job = md::highlight(buf.as_str(), size, pal);
                job.wrap.max_width = wrap;
                ui.fonts_mut(|f| f.layout_job(job))
            };
            let te = cui.add(egui::TextEdit::multiline(&mut t).id(Id::new(("cedit", &n.id))).frame(egui::Frame::NONE).desired_width(inner.width()).layouter(&mut lay));
            if !te.has_focus() && !te.lost_focus() {
                te.request_focus();
            }
            if te.changed() {
                let node = &mut v.doc.nodes[i];
                node.text = Some(t);
                // grow to fit the text
                let need = te.rect.height() / z + 24.0;
                if need > node.height {
                    node.height = need;
                }
                v.dirty = true;
            }
            if te.lost_focus() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                v.editing = None;
            }
        }

        // resize handle
        if selected {
            let hr = Rect::from_center_size(r.right_bottom() - Vec2::splat(4.0), Vec2::splat(14.0));
            let h = ui.interact(hr, Id::new(("cresize", &n.id)), Sense::drag()).on_hover_cursor(egui::CursorIcon::ResizeNwSe);
            painter.line_segment([hr.center() + Vec2::new(-5.0, 3.0), hr.center() + Vec2::new(3.0, -5.0)], Stroke::new(1.5, p.muted));
            if h.dragged() {
                let d = h.drag_delta() / z;
                let node = &mut v.doc.nodes[i];
                node.width = (node.width + d.x).max(60.0);
                node.height = (node.height + d.y).max(40.0);
                v.dirty = true;
            }
        }

        // connection handles
        if (selected || resp.hovered()) && v.editing.is_none() && n.kind != "group" {
            for s in SIDES {
                let c = side_pt(r, s);
                let hr = Rect::from_center_size(c, Vec2::splat(14.0));
                let h = ui.interact(hr, Id::new(("clink", &n.id, s)), Sense::drag());
                painter.circle(c, if h.hovered() { 6.0 } else { 4.5 }, p.bg, Stroke::new(1.5, p.accent));
                if h.drag_started() {
                    v.linking = Some((n.id.clone(), s));
                }
                if h.dragged() {
                    if let Some(m) = ui.input(|i| i.pointer.hover_pos()) {
                        curve(&painter, c, normal(s), m, Vec2::ZERO, Stroke::new(2.0, p.accent), true);
                    }
                }
                if h.drag_stopped() {
                    if let (Some((from, fs)), Some(m)) = (v.linking.take(), ui.input(|i| i.pointer.hover_pos())) {
                        if let Some(t) = v.doc.nodes.iter().find(|t| t.id != from && t.kind != "group" && srect(t).contains(m)) {
                            let tr = srect(t);
                            let ts = SIDES.iter().min_by(|a, b| side_pt(tr, a).distance(m).total_cmp(&side_pt(tr, b).distance(m))).unwrap();
                            new_edge = Some(Edge { id: new_id(), from_node: from, to_node: t.id.clone(), from_side: Some(fs.into()), to_side: Some((*ts).into()), color: None, label: None, extra: Map::new() });
                        }
                    }
                }
            }
        }
    }
    if let Some(e) = new_edge {
        v.doc.edges.push(e);
        v.dirty = true;
    }
    if v.editing.is_none() && ui.input(|i| i.key_pressed(egui::Key::Delete) || i.key_pressed(egui::Key::Backspace)) && !ui.ctx().egui_wants_keyboard_input() {
        remove = remove.or(v.sel.clone());
    }
    if let Some(id) = remove {
        v.doc.nodes.retain(|n| n.id != id);
        v.doc.edges.retain(|e| e.from_node != id && e.to_node != id);
        v.sel = None;
        v.dirty = true;
    }

    if v.dirty || v.sel.is_some() {
        v.fit = false;
    }
    // toolbar
    let center_w = to_w(rect.center()).to_vec2();
    let bar = Rect::from_center_size(Pos2::new(rect.center().x, rect.bottom() - 34.0), Vec2::new(360.0, 40.0));
    let mut bui = ui.new_child(egui::UiBuilder::new().max_rect(bar).layout(Layout::left_to_right(Align::Center)));
    egui::Frame::new().fill(p.side).stroke(Stroke::new(1.0, p.border)).corner_radius(8.0).inner_margin(6.0).show(&mut bui, |ui| {
        if ui.button(crate::i18n::tr("+ Card")).on_hover_text(crate::i18n::tr("Add a text card (or double-click the canvas)")).clicked() {
            let n = Node { text: Some(String::new()), ..Node::new("text", center_w - Vec2::new(125.0, 30.0), Vec2::new(250.0, 60.0)) };
            v.sel = Some(n.id.clone());
            v.editing = Some(n.id.clone());
            v.doc.nodes.push(n);
            v.dirty = true;
        }
        if ui.button(crate::i18n::tr("+ Note")).on_hover_text(crate::i18n::tr("Add a note from the vault as a card")).clicked() {
            out.push(Out::AddNote(center_w));
        }
        ui.separator();
        if ui.button("−").clicked() {
            v.zoom = (v.zoom / 1.25).max(0.1);
        }
        ui.label(RichText::new(format!("{:.0}%", v.zoom * 100.0)).color(p.muted));
        if ui.button("+").clicked() {
            v.zoom = (v.zoom * 1.25).min(4.0);
        }
        if ui.button(crate::i18n::tr("Zoom to fit")).clicked() {
            v.fit_to(rect);
        }
    });
    if v.doc.nodes.is_empty() {
        painter.text(rect.center(), Align2::CENTER_CENTER, "Double-click to add a card", FontId::proportional(15.0), p.faint);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn roundtrip_keeps_unknown_fields() {
        let src = r#"{"nodes":[{"id":"a","type":"text","x":1,"y":2,"width":3,"height":4,"text":"hi","styleAttributes":{}}],"edges":[{"id":"e","fromNode":"a","toNode":"a","toEnd":"arrow"}]}"#;
        let d: Doc = serde_json::from_str(src).unwrap();
        let back = serde_json::to_string(&d).unwrap();
        assert!(back.contains("\"x\":1") && back.contains("styleAttributes") && back.contains("toEnd") && back.contains("fromNode"));
    }
}
