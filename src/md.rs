//! Markdown parsing, highlighting (source editor) and rendering (preview / reading view).
use eframe::egui::{self, Align, Color32, FontId, RichText, Sense, Stroke, TextFormat, Vec2, text::LayoutJob};
use std::path::{Path, PathBuf};

pub struct Pal {
    pub bg: Color32,
    pub side: Color32,
    pub border: Color32,
    pub hover: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub faint: Color32,
    pub accent: Color32,
    pub code_bg: Color32,
}

pub fn pal(dark: bool) -> Pal {
    if dark {
        Pal {
            bg: Color32::from_rgb(0x1e, 0x1e, 0x1e),
            side: Color32::from_rgb(0x26, 0x26, 0x26),
            border: Color32::from_rgb(0x36, 0x36, 0x36),
            hover: Color32::from_rgb(0x36, 0x36, 0x36),
            text: Color32::from_rgb(0xda, 0xda, 0xda),
            muted: Color32::from_rgb(0xa3, 0xa3, 0xa3),
            faint: Color32::from_rgb(0x66, 0x66, 0x66),
            accent: Color32::from_rgb(0x9b, 0x87, 0xf5),
            code_bg: Color32::from_rgb(0x2a, 0x2a, 0x2a),
        }
    } else {
        Pal {
            bg: Color32::WHITE,
            side: Color32::from_rgb(0xf6, 0xf6, 0xf6),
            border: Color32::from_rgb(0xe0, 0xe0, 0xe0),
            hover: Color32::from_rgb(0xe9, 0xe9, 0xe9),
            text: Color32::from_rgb(0x22, 0x22, 0x22),
            muted: Color32::from_rgb(0x5c, 0x5c, 0x5c),
            faint: Color32::from_rgb(0xab, 0xab, 0xab),
            accent: Color32::from_rgb(0x70, 0x5d, 0xcf),
            code_bg: Color32::from_rgb(0xf3, 0xf3, 0xf3),
        }
    }
}

pub fn bold(r: RichText) -> RichText {
    r.variation("wght", 700.0)
}

// ---------- parsing ----------

pub fn heading(line: &str) -> Option<(usize, &str)> {
    let lvl = line.bytes().take_while(|b| *b == b'#').count();
    if (1..=6).contains(&lvl) && line[lvl..].starts_with(' ') { Some((lvl, line[lvl..].trim())) } else { None }
}

/// `[[Target|Label]]` -> (target without #section, label). Embeds `![[..]]` count too.
pub fn wikilinks(text: &str) -> Vec<(String, String)> {
    let mut out = vec![];
    let mut rest = text;
    while let Some(s) = rest.find("[[") {
        let after = &rest[s + 2..];
        let Some(e) = after.find("]]") else { break };
        let inner = &after[..e];
        if !inner.contains('\n') && !inner.is_empty() {
            let (t, label) = inner.split_once('|').unwrap_or((inner, inner));
            let t = t.split('#').next().unwrap_or("").trim().to_string();
            if !t.is_empty() {
                out.push((t, label.to_string()));
            }
        }
        rest = &after[e + 2..];
    }
    out
}

pub fn is_tag_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '-' | '/')
}

pub fn tags_in(line: &str) -> Vec<String> {
    let mut out = vec![];
    let chars: Vec<char> = line.chars().collect();
    let mut prev = ' ';
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '#' && prev.is_whitespace() {
            let tag: String = chars[i + 1..].iter().take_while(|c| is_tag_char(**c)).collect();
            if tag.chars().any(|c| !c.is_numeric()) {
                i += tag.chars().count();
                out.push(format!("#{tag}"));
            }
        }
        prev = chars[i];
        i += 1;
    }
    out
}

/// Subsequence fuzzy match; lower score is better.
pub fn fuzzy(query: &str, cand: &str) -> Option<usize> {
    let q = query.to_lowercase();
    let c = cand.to_lowercase();
    if q.is_empty() {
        return Some(0);
    }
    if let Some(p) = c.find(&q) {
        return Some(p);
    }
    let mut it = c.chars();
    let mut gaps = 100;
    for qc in q.chars() {
        loop {
            match it.next() {
                Some(cc) if cc == qc => break,
                Some(_) => gaps += 1,
                None => return None,
            }
        }
    }
    Some(gaps)
}

pub fn is_image(name: &str) -> bool {
    let l = name.to_lowercase();
    [".png", ".jpg", ".jpeg", ".gif", ".webp", ".bmp"].iter().any(|e| l.ends_with(e))
}

/// Split lines into blocks (start, end-exclusive): fenced code and front matter stay whole,
/// every other non-empty line is its own block (line-by-line live preview).
pub fn blocks(lines: &[&str]) -> Vec<(usize, usize)> {
    let mut out = vec![];
    let mut i = 0;
    if lines.first() == Some(&"---") {
        if let Some(e) = lines[1..].iter().position(|l| *l == "---") {
            out.push((0, e + 2));
            i = e + 2;
        }
    }
    while i < lines.len() {
        let t = lines[i].trim_start();
        if t.is_empty() {
            i += 1;
            continue;
        }
        let s = i;
        if t.starts_with("```") {
            i += 1;
            while i < lines.len() && !lines[i].trim_start().starts_with("```") {
                i += 1;
            }
            i = (i + 1).min(lines.len());
        } else if t.starts_with("> [!") {
            // a callout stays together
            i += 1;
            while i < lines.len() && lines[i].trim_start().starts_with('>') {
                i += 1;
            }
        } else if t.starts_with('|') {
            // a table stays together
            while i < lines.len() && lines[i].trim_start().starts_with('|') {
                i += 1;
            }
        } else {
            // every other line is its own block, so a click edits just that line
            i += 1;
        }
        out.push((s, i));
    }
    out
}

// ---------- source editor highlighting ----------

pub fn highlight(text: &str, size: f32, p: &Pal) -> LayoutJob {
    let mut job = LayoutJob::default();
    let base = |color: Color32, s: f32, mono: bool| TextFormat {
        font_id: if mono { FontId::monospace(s * 0.88) } else { FontId::proportional(s) },
        color,
        line_height: Some(s * 1.5),
        ..Default::default()
    };
    let mut fence = false;
    for line in text.split_inclusive('\n') {
        let t = line.trim_start();
        if t.starts_with("```") {
            fence = !fence;
            job.append(line, 0.0, base(p.muted, size, true));
            continue;
        }
        if fence {
            let mut f = base(p.text, size, true);
            f.background = p.code_bg;
            job.append(line, 0.0, f);
            continue;
        }
        if let Some((lvl, _)) = heading(line) {
            let s = size * HSCALE[lvl];
            job.append(&line[..lvl + 1], 0.0, base(p.faint, s, false));
            let mut f = base(p.text, s, false);
            f.coords.push("wght", 700.0);
            job.append(&line[lvl + 1..], 0.0, f);
            continue;
        }
        let b = line.as_bytes();
        let (mut i, mut start) = (0, 0);
        let plain = |job: &mut LayoutJob, a: usize, z: usize| {
            if z > a {
                job.append(&line[a..z], 0.0, base(p.text, size, false));
            }
        };
        while i < b.len() {
            let r = &line[i..];
            let mut hit: Option<(usize, TextFormat)> = None;
            if r.starts_with("[[") || r.starts_with("![[") {
                if let Some(e) = r.find("]]") {
                    hit = Some((e + 2, base(p.accent, size, false)));
                }
            } else if r.starts_with("**") {
                if let Some(e) = r[2..].find("**") {
                    let mut f = base(p.text, size, false);
                    f.coords.push("wght", 700.0);
                    hit = Some((e + 4, f));
                }
            } else if b[i] == b'`' {
                if let Some(e) = r[1..].find('`') {
                    let mut f = base(p.text, size, true);
                    f.background = p.code_bg;
                    hit = Some((e + 2, f));
                }
            } else if b[i] == b'#' && (i == 0 || b[i - 1].is_ascii_whitespace()) {
                let len: usize = r[1..].chars().take_while(|c| is_tag_char(*c)).map(char::len_utf8).sum();
                if len > 0 {
                    hit = Some((len + 1, base(p.accent, size, false)));
                }
            } else if i == 0 && (t.starts_with("- ") || t.starts_with("* ") || t.starts_with("> ")) {
                let n = line.len() - t.len() + 2;
                hit = Some((n, base(p.faint, size, false)));
            }
            if let Some((n, f)) = hit {
                plain(&mut job, start, i);
                job.append(&line[i..i + n], 0.0, f);
                i += n;
                start = i;
            } else {
                i += r.chars().next().map_or(1, char::len_utf8);
            }
        }
        plain(&mut job, start, b.len());
    }
    job
}

pub const HSCALE: [f32; 7] = [1.0, 1.62, 1.42, 1.25, 1.12, 1.05, 1.0];

// ---------- rendering ----------

pub enum Click {
    Link(String),
    Tag(String),
    Task(usize),
}

/// What the renderer needs to know about the vault.
pub struct Rx<'a> {
    pub p: &'a Pal,
    pub size: f32,
    pub vault: &'a Path,
    /// link target -> vault-relative path of a note or attachment
    pub resolve: &'a dyn Fn(&str) -> Option<PathBuf>,
    pub depth: u8,
}

enum Span<'a> {
    Text(&'a str),
    Bold(&'a str),
    Italic(&'a str),
    Code(&'a str),
    Strike(&'a str),
    Mark(&'a str),
    Wiki(String, String),
    Url(&'a str, &'a str),
    Tag(&'a str),
}

fn spans<'a>(s: &'a str) -> Vec<Span<'a>> {
    let mut out = vec![];
    let (mut start, mut i) = (0, 0);
    let push_text = |out: &mut Vec<Span<'a>>, a: usize, z: usize| {
        if z > a {
            out.push(Span::Text(&s[a..z]));
        }
    };
    while i < s.len() {
        let r = &s[i..];
        let mut took: Option<(Span, usize)> = None;
        let wr = r.strip_prefix('!').unwrap_or(r);
        let bang = r.len() - wr.len();
        if wr.starts_with("[[") {
            if let Some(e) = wr.find("]]") {
                let inner = &wr[2..e];
                let (t, l) = inner.split_once('|').unwrap_or((inner, inner));
                took = Some((Span::Wiki(t.split('#').next().unwrap_or("").to_string(), l.to_string()), e + 2 + bang));
            }
        } else if r.starts_with("**") || r.starts_with("__") {
            if let Some(e) = r[2..].find(&r[..2]) {
                took = Some((Span::Bold(&r[2..2 + e]), e + 4));
            }
        } else if r.starts_with("~~") || r.starts_with("==") {
            if let Some(e) = r[2..].find(&r[..2]) {
                let inner = &r[2..2 + e];
                took = Some((if r.starts_with('~') { Span::Strike(inner) } else { Span::Mark(inner) }, e + 4));
            }
        } else if r.starts_with('*') || (r.starts_with('_') && (i == 0 || s.as_bytes()[i - 1] == b' ')) {
            if let Some(e) = r[1..].find(&r[..1]) {
                if e > 0 {
                    took = Some((Span::Italic(&r[1..1 + e]), e + 2));
                }
            }
        } else if r.starts_with('`') {
            if let Some(e) = r[1..].find('`') {
                took = Some((Span::Code(&r[1..1 + e]), e + 2));
            }
        } else if wr.starts_with('[') {
            if let Some(m) = wr.find("](") {
                if let Some(e) = wr[m..].find(')') {
                    took = Some((Span::Url(&wr[1..m], &wr[m + 2..m + e]), m + e + 1 + bang));
                }
            }
        } else if r.starts_with('#') && (i == 0 || s.as_bytes()[i - 1].is_ascii_whitespace()) {
            let len: usize = r[1..].chars().take_while(|c| is_tag_char(*c)).map(char::len_utf8).sum();
            if len > 0 {
                took = Some((Span::Tag(&r[..1 + len]), 1 + len));
            }
        }
        if let Some((sp, n)) = took {
            push_text(&mut out, start, i);
            out.push(sp);
            i += n;
            start = i;
        } else {
            i += r.chars().next().map_or(1, char::len_utf8);
        }
    }
    push_text(&mut out, start, s.len());
    out
}

pub fn inline(ui: &mut egui::Ui, s: &str, size: f32, strong: bool, rx: &Rx, out: &mut Vec<Click>) {
    let p = rx.p;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        ui.spacing_mut().interact_size.y = size * 1.5;
        for sp in spans(s) {
            let rt = |t: &str| {
                let r = RichText::new(t).size(size).line_height(Some(size * 1.5));
                if strong { bold(r) } else { r }
            };
            match sp {
                Span::Text(t) => {
                    ui.label(rt(t));
                }
                Span::Bold(t) => {
                    ui.label(bold(rt(t)));
                }
                Span::Italic(t) => {
                    ui.label(rt(t).italics());
                }
                Span::Strike(t) => {
                    ui.label(rt(t).strikethrough().color(p.muted));
                }
                Span::Mark(t) => {
                    ui.label(rt(t).background_color(Color32::from_rgba_unmultiplied(255, 208, 0, 70)));
                }
                Span::Code(t) => {
                    ui.label(RichText::new(t).monospace().size(size * 0.88).background_color(p.code_bg));
                }
                Span::Wiki(t, l) => {
                    let exists = (rx.resolve)(&t).is_some();
                    let color = if exists { p.accent } else { p.accent.gamma_multiply(0.55) };
                    let r = ui.add(egui::Label::new(rt(&l).color(color)).sense(Sense::click()));
                    let r = r.on_hover_cursor(egui::CursorIcon::PointingHand);
                    if r.hovered() {
                        ui.painter().hline(r.rect.x_range(), r.rect.bottom() - 2.0, Stroke::new(1.0, color));
                    }
                    if r.clicked() {
                        out.push(Click::Link(t));
                    }
                }
                Span::Url(l, u) => {
                    ui.hyperlink_to(rt(l).color(p.accent), u);
                }
                Span::Tag(t) => {
                    let r = ui.add(egui::Label::new(rt(t).color(p.accent).background_color(p.accent.gamma_multiply(0.15))).sense(Sense::click()));
                    if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        out.push(Click::Tag(t.to_string()));
                    }
                }
            }
        }
    });
}

/// `![[target|300]]` or `![alt](path)` on a line of its own.
fn embed(t: &str) -> Option<(String, Option<f32>)> {
    let t = t.trim();
    if let Some(inner) = t.strip_prefix("![[").and_then(|r| r.strip_suffix("]]")) {
        let (target, w) = inner.split_once('|').unwrap_or((inner, ""));
        return Some((target.to_string(), w.trim().parse().ok()));
    }
    let inner = t.strip_prefix("![")?.strip_suffix(')')?;
    let (_, path) = inner.split_once("](")?;
    Some((path.replace("%20", " "), None))
}

/// Render `lines`; the first one has index `first` in the note.
pub fn render(ui: &mut egui::Ui, lines: &[&str], first: usize, rx: &Rx, out: &mut Vec<Click>, hidx: &mut usize, scroll_to: Option<usize>) {
    let (p, size) = (rx.p, rx.size);
    let mut i = 0;
    if lines.first() == Some(&"---") && first == 0 {
        if let Some(e) = lines[1..].iter().position(|l| *l == "---") {
            // front matter shown as properties
            egui::Frame::new().stroke(Stroke::new(1.0, p.border)).corner_radius(6.0).inner_margin(10.0).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new("Properties").size(size * 0.8).color(p.muted));
                for l in &lines[1..e + 1] {
                    let (k, v) = l.split_once(':').unwrap_or((l, ""));
                    ui.horizontal(|ui| {
                        ui.add_sized([140.0, 20.0], egui::Label::new(RichText::new(k.trim()).size(size * 0.85).color(p.muted)));
                        ui.label(RichText::new(v.trim()).size(size * 0.85));
                    });
                }
            });
            ui.add_space(8.0);
            i = e + 2;
        }
    }
    while i < lines.len() {
        let line = lines[i];
        let t = line.trim_start();
        let indent = (line.len() - t.len()) as f32 * 5.0;
        if t.starts_with("```") {
            let lang = t.trim_start_matches('`').trim().to_string();
            let mut code = vec![];
            i += 1;
            while i < lines.len() && !lines[i].trim_start().starts_with("```") {
                code.push(lines[i]);
                i += 1;
            }
            egui::Frame::new().fill(p.code_bg).corner_radius(4.0).inner_margin(12.0).show(ui, |ui| {
                ui.set_width(ui.available_width());
                if !lang.is_empty() {
                    ui.label(RichText::new(lang).size(size * 0.7).color(p.faint));
                }
                ui.label(RichText::new(code.join("\n")).monospace().size(size * 0.88));
            });
            ui.add_space(4.0);
        } else if let Some((lvl, h)) = heading(line) {
            ui.add_space(size * 0.5);
            let r = ui.scope(|ui| inline(ui, h, size * HSCALE[lvl], true, rx, out)).response;
            if scroll_to == Some(*hidx) {
                r.scroll_to_me(Some(Align::TOP));
            }
            *hidx += 1;
        } else if t == "---" || t == "***" || t == "___" {
            ui.add_space(8.0);
            ui.separator();
            ui.add_space(8.0);
        } else if let Some((target, w)) = embed(t) {
            match (rx.resolve)(&target) {
                Some(rel) if is_image(&rel.to_string_lossy()) => {
                    let w = w.unwrap_or(f32::INFINITY).min(ui.available_width());
                    let uri = format!("file://{}", rx.vault.join(&rel).display());
                    ui.add(egui::Image::new(uri).max_width(w).corner_radius(4.0));
                }
                Some(rel) if rel.extension().is_some_and(|e| e == "md") && rx.depth < 1 => {
                    let text = std::fs::read_to_string(rx.vault.join(&rel)).unwrap_or_default();
                    let r = egui::Frame::new().inner_margin(egui::Margin { left: 16, right: 0, top: 4, bottom: 4 }).show(ui, |ui| {
                        let name = rel.file_stem().unwrap_or_default().to_string_lossy().into_owned();
                        if ui.add(egui::Label::new(bold(RichText::new(name).size(size * 1.1).color(p.accent))).sense(Sense::click())).clicked() {
                            out.push(Click::Link(target.clone()));
                        }
                        let ls: Vec<&str> = text.split('\n').collect();
                        let ls = &ls[crate::props::parse(&text).map_or(0, |(_, s)| s).min(ls.len())..];
                        let sub = Rx { depth: rx.depth + 1, ..*rx };
                        let mut ignore = vec![];
                        let mut h = 0;
                        render(ui, ls, 1, &sub, &mut ignore, &mut h, None);
                    });
                    let r = r.response.rect;
                    ui.painter().vline(r.left() + 2.0, r.y_range(), Stroke::new(2.0, p.accent));
                }
                _ => {
                    ui.label(RichText::new(format!("“{target}” could not be found.")).size(size * 0.9).color(p.muted).italics());
                }
            }
        } else if t.starts_with('|') {
            let mut rows: Vec<Vec<String>> = vec![];
            while i < lines.len() && lines[i].trim_start().starts_with('|') {
                let cells: Vec<String> = lines[i].trim().trim_matches('|').split('|').map(|c| c.trim().to_string()).collect();
                if !cells.iter().all(|c| !c.is_empty() && c.chars().all(|ch| matches!(ch, '-' | ':'))) {
                    rows.push(cells);
                }
                i += 1;
            }
            i -= 1;
            egui::Frame::new().stroke(Stroke::new(1.0, p.border)).corner_radius(4.0).inner_margin(8.0).show(ui, |ui| {
                let cols = rows.iter().map(|r| r.len()).max().unwrap_or(1).max(1) as f32;
                let colw = ((ui.available_width() - 18.0 * cols) / cols).clamp(60.0, 240.0);
                egui::Grid::new(("table", first + i)).spacing([18.0, 8.0]).min_col_width(colw).show(ui, |ui| {
                    for (r, row) in rows.iter().enumerate() {
                        for c in row {
                            ui.scope(|ui| inline(ui, c, size * 0.95, r == 0, rx, out));
                        }
                        ui.end_row();
                    }
                });
            });
            ui.add_space(4.0);
        } else if let Some(q) = t.strip_prefix('>').map(|q| q.strip_prefix(' ').unwrap_or(q)).filter(|q| q.starts_with("[!")) {
            // callout: > [!note] Title
            let (kind, title) = q[2..].split_once(']').unwrap_or((&q[2..], ""));
            let title = if title.trim().is_empty() { kind.to_string() } else { title.trim().to_string() };
            let mut body = vec![];
            while i + 1 < lines.len() && lines[i + 1].trim_start().starts_with('>') {
                i += 1;
                body.push(lines[i].trim_start()[1..].trim_start());
            }
            egui::Frame::new().fill(p.accent.gamma_multiply(0.12)).corner_radius(4.0).inner_margin(12.0).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(bold(RichText::new(title).size(size).color(p.accent)));
                for b in body {
                    inline(ui, b, size, false, rx, out);
                }
            });
            ui.add_space(4.0);
        } else if let Some(q) = t.strip_prefix('>') {
            let q = q.strip_prefix(' ').unwrap_or(q);
            let r = egui::Frame::new().inner_margin(egui::Margin { left: 16, right: 4, top: 2, bottom: 2 }).show(ui, |ui| {
                inline(ui, q, size, false, rx, out);
            });
            let r = r.response.rect;
            ui.painter().vline(r.left() + 2.0, r.y_range(), Stroke::new(2.0, p.accent));
        } else if let Some(rest) = t.strip_prefix("- [").or_else(|| t.strip_prefix("* [")).filter(|r| r.get(1..2) == Some("]")) {
            let done = !rest.starts_with(' ');
            let body = rest.get(2..).unwrap_or("").trim_start();
            ui.horizontal(|ui| {
                ui.add_space(indent);
                let mut c = done;
                if ui.checkbox(&mut c, "").changed() {
                    out.push(Click::Task(first + i));
                }
                if done {
                    ui.label(RichText::new(body).size(size).strikethrough().color(p.muted));
                } else {
                    inline(ui, body, size, false, rx, out);
                }
            });
        } else if let Some(body) = t.strip_prefix("- ").or_else(|| t.strip_prefix("* ")).or_else(|| t.strip_prefix("+ ")) {
            ui.horizontal(|ui| {
                ui.add_space(indent + 8.0);
                let (r, _) = ui.allocate_exact_size(Vec2::new(14.0, size * 1.5), Sense::hover());
                ui.painter().circle_filled(r.left_center() + Vec2::new(3.0, 0.0), 2.5, p.faint);
                inline(ui, body, size, false, rx, out);
            });
        } else if let Some(dot) = t.find(". ").filter(|d| *d > 0 && *d < 4 && t[..*d].bytes().all(|b| b.is_ascii_digit())) {
            ui.horizontal(|ui| {
                ui.add_space(indent + 4.0);
                ui.add_sized([20.0, size * 1.5], egui::Label::new(RichText::new(&t[..dot + 1]).size(size).color(p.muted)));
                inline(ui, &t[dot + 2..], size, false, rx, out);
            });
        } else if t.is_empty() {
            ui.add_space(size * 0.6);
        } else {
            inline(ui, line, size, false, rx, out);
        }
        i += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parsing() {
        assert_eq!(wikilinks("see [[A|x]] and ![[B#h]]"), vec![("A".into(), "x".into()), ("B".into(), "B#h".into())]);
        assert_eq!(tags_in("#one two #t-2 #123 a#b"), vec!["#one", "#t-2"]);
        assert_eq!(heading("## Hi"), Some((2, "Hi")));
        assert_eq!(heading("#tag"), None);
        assert!(fuzzy("wlc", "Welcome").is_some() && fuzzy("zz", "Welcome").is_none());
        let l = ["# H", "a", "b", "", "```", "x", "", "```", "c"];
        assert_eq!(blocks(&l), vec![(0, 1), (1, 2), (2, 3), (4, 8), (8, 9)]);
        assert_eq!(embed("![[pic.png|200]]"), Some(("pic.png".into(), Some(200.0))));
    }
}
