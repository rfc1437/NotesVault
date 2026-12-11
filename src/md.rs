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
    /// how a file differs from the commit checked out (`Pal::git`): readable as text on
    /// `bg`, `side` and `hover` in every theme
    pub added: Color32,
    pub modified: Color32,
    pub deleted: Color32,
    pub conflict: Color32,
}

impl Pal {
    /// What is behind a line of a comparison that was put in (`added`) or taken out
    /// (`deleted`): the page with a little of that colour in it, on which the colour itself
    /// is still read as text (`tests::the_git_colours_are_readable`).
    pub fn tint(&self, colour: Color32) -> Color32 {
        let mix = |page: u8, colour: u8| (f32::from(page) + (f32::from(colour) - f32::from(page)) * 0.12).round() as u8;
        Color32::from_rgb(mix(self.bg.r(), colour.r()), mix(self.bg.g(), colour.g()), mix(self.bg.b(), colour.b()))
    }

    /// The colour of a change of this kind, wherever git's changes are shown (the file
    /// tree, the git panel, a diff). A renamed file is shown as a modified one: it is in the
    /// commit, and not as it is there.
    pub fn git(&self, kind: notes_core::git::Kind) -> Color32 {
        use notes_core::git::Kind;
        match kind {
            Kind::Added => self.added,
            Kind::Modified | Kind::Renamed => self.modified,
            Kind::Deleted => self.deleted,
            Kind::Conflicted => self.conflict,
        }
    }
}

/// Built-in color themes (index stored in the settings).
pub const THEMES: [&str; 5] = ["Default", "Nord", "Solarized", "Sepia", "High contrast"];

thread_local! {
    static THEME: std::cell::Cell<(usize, Option<Color32>)> = const { std::cell::Cell::new((0, None)) };
}

/// Pick a theme and an optional accent color for every palette from now on.
pub fn set_theme(theme: usize, accent: Option<Color32>) {
    THEME.with(|t| t.set((theme, accent)));
}

pub fn pal(dark: bool) -> Pal {
    let (theme, accent) = THEME.with(|t| t.get());
    let c = |h: u32| Color32::from_rgb((h >> 16) as u8, (h >> 8) as u8, h as u8);
    // bg, side, border, hover, text, muted, faint, accent, code_bg
    let v: [u32; 9] = match (theme, dark) {
        (1, true) => [0x2e3440, 0x3b4252, 0x434c5e, 0x434c5e, 0xeceff4, 0xd8dee9, 0x7b88a1, 0x88c0d0, 0x3b4252],
        (1, false) => [0xeceff4, 0xe5e9f0, 0xd8dee9, 0xd8dee9, 0x2e3440, 0x4c566a, 0x9aa5b8, 0x5e81ac, 0xe5e9f0],
        (2, true) => [0x002b36, 0x073642, 0x0f4a57, 0x0f4a57, 0xeee8d5, 0x93a1a1, 0x586e75, 0x268bd2, 0x073642],
        (2, false) => [0xfdf6e3, 0xeee8d5, 0xddd6c1, 0xe4ddc8, 0x073642, 0x586e75, 0x93a1a1, 0x268bd2, 0xeee8d5],
        (3, true) => [0x2b2520, 0x332c26, 0x453c33, 0x453c33, 0xe8dccb, 0xb8a893, 0x7a6c5c, 0xd08c4a, 0x3a322b],
        (3, false) => [0xf8f1e3, 0xefe6d4, 0xded2bb, 0xe6dcc6, 0x3b3024, 0x6b5c49, 0xa8987f, 0xb0662a, 0xefe6d4],
        (4, true) => [0x000000, 0x111111, 0x5a5a5a, 0x2a2a2a, 0xffffff, 0xdddddd, 0xaaaaaa, 0xb9a6ff, 0x1a1a1a],
        (4, false) => [0xffffff, 0xf2f2f2, 0x8a8a8a, 0xdedede, 0x000000, 0x222222, 0x555555, 0x4b2fc2, 0xeeeeee],
        (_, true) => [0x1e1e1e, 0x262626, 0x363636, 0x363636, 0xdadada, 0xa3a3a3, 0x666666, 0x9b87f5, 0x2a2a2a],
        (_, false) => [0xffffff, 0xf6f6f6, 0xe0e0e0, 0xe9e9e9, 0x222222, 0x5c5c5c, 0xababab, 0x705dcf, 0xf3f3f3],
    };
    // added, modified, deleted, conflict: one set for the dark themes and one for the light
    // ones, each readable on all of their backgrounds (`tests::the_git_colours_are_readable`)
    let g: [u32; 4] = if dark { [0x7ee0a1, 0xf0c674, 0xff9a90, 0xf49ac1] } else { [0x116329, 0x7d4e00, 0xb3261e, 0x99286e] };
    Pal { bg: c(v[0]), side: c(v[1]), border: c(v[2]), hover: c(v[3]), text: c(v[4]), muted: c(v[5]), faint: c(v[6]), accent: accent.unwrap_or(c(v[7])), code_bg: c(v[8]), added: c(g[0]), modified: c(g[1]), deleted: c(g[2]), conflict: c(g[3]) }
}

pub fn bold(r: RichText) -> RichText {
    r.variation("wght", 700.0)
}

// ---------- parsing ----------

pub use notes_core::md::{Task, blocks, find_ranges, fold_end, fold_step, foldable, fuzzy, heading, is_image, is_media, is_tag_char, section, task, unfold_over};
#[cfg(test)]
pub use notes_core::md::toggle_task;
use notes_core::md::{Span, display_math, embed, footnote_def, footnote_num, inline_note_index, list_level, spans, strip_block_id, table_rows};
#[cfg(test)]
pub use notes_core::md::{embeds, wikilinks};

// ---------- source editor highlighting ----------

pub fn highlight(text: &str, size: f32, p: &Pal) -> LayoutJob {
    let mut job = LayoutJob::default();
    let base = |color: Color32, s: f32, mono: bool| TextFormat {
        font_id: if mono { FontId::monospace(s * 0.88) } else { FontId::proportional(s) },
        color,
        line_height: Some(s * 1.5),
        ..Default::default()
    };
    let mut fence = notes_core::md::Fence::default();
    for line in text.split_inclusive('\n') {
        let t = line.trim_start();
        let inside = fence.open();
        if fence.take(line) && !(inside && fence.open()) {
            // the line that opens a block, or closes it
            job.append(line, 0.0, base(p.muted, size, true));
            continue;
        }
        if inside {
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
            } else if let Some(bold) = r.strip_prefix("**") {
                if let Some(e) = bold.find("**") {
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
    mark_find(&mut job);
    job
}

pub const HSCALE: [f32; 7] = [1.0, 1.62, 1.42, 1.25, 1.12, 1.05, 1.0];

// ---------- rendering ----------

pub enum Click {
    Link(String),
    /// this very file of the vault (a row of an embedded base): no link text to resolve
    Open(PathBuf),
    Tag(String),
    Task(usize),
    /// fold or unfold the heading / list item / callout on this line
    Fold(usize),
    /// a web link, when web links open inside the app
    Url(String),
    /// the rows of an embedded base as CSV, to be saved where the user says
    ExportCsv(String),
}

/// Draws a base (YAML text, view name) inside a note (`Rx::base`).
pub type DrawBase<'a> = &'a dyn Fn(&mut egui::Ui, &str, Option<&str>, &mut Vec<Click>);

/// The address the image loader reads the file at `path` from. A path that starts with a
/// drive (`C:\…`) needs a third slash before it: without one the loader takes what follows
/// `file://` for the name of a machine, and looks for the file on the network.
pub fn file_uri(path: &Path) -> String {
    let p = path.display().to_string();
    match p.strip_prefix(r"\\") {
        // (a share `\\server\folder`, not a long path `\\?\C:\…`: the machine is named)
        Some(share) if !share.starts_with(['?', '.']) => format!("file://{share}"),
        _ if p.starts_with('/') => format!("file://{p}"),
        _ => format!("file:///{p}"),
    }
}

/// A picture inside a note, `w` wide at most and as tall as that makes it. Its size follows
/// from the width alone, not from the height left: a scroll area leaves none below its first
/// screenful, and an SVG drawn into no height fails to load.
fn picture(ui: &egui::Ui, uri: String, w: f32) -> egui::Image<'static> {
    egui::Image::new(uri).fit_to_exact_size(Vec2::new(w.min(ui.available_width()), f32::INFINITY))
}

/// Where a picture that is no file of the vault is loaded from, by the name an embed gives
/// it (`Rx::pictures`).
pub type Pictures<'a> = &'a dyn Fn(&str) -> Option<String>;

/// What the renderer needs to know about the vault.
#[derive(Clone, Copy)]
pub struct Rx<'a> {
    pub p: &'a Pal,
    pub size: f32,
    pub vault: &'a Path,
    /// link target -> vault-relative path of a note or attachment
    pub resolve: &'a dyn Fn(&str) -> Option<PathBuf>,
    pub depth: u8,
    /// draws a base (YAML text, view name) inside a note
    pub base: Option<DrawBase<'a>>,
    /// every line of the note (footnotes, folding); empty outside notes
    pub lines: &'a [&'a str],
    /// folded heading / list lines
    pub folded: &'a [usize],
    /// scroll this line into view
    pub scroll_line: Option<usize>,
    /// the pictures of what is drawn that are no files of the vault (those a document
    /// holds): the name an embed gives -> where the picture is loaded from
    pub pictures: Option<Pictures<'a>>,
    /// the note whose text is drawn, and what a Markdown link `[label](place)` of a note
    /// means as a wiki link (`Vault::url_link`): none where such a link is only an address
    pub local: Option<(&'a Path, LocalLink<'a>)>,
}

/// (note, place of a Markdown link) -> the wiki link to the file of the vault it means
pub type LocalLink<'a> = &'a dyn Fn(&Path, &str) -> Option<String>;

impl<'a> Rx<'a> {
    pub fn new(p: &'a Pal, size: f32, vault: &'a Path, resolve: &'a dyn Fn(&str) -> Option<PathBuf>) -> Self {
        Rx { p, size, vault, resolve, depth: 0, base: None, lines: &[], folded: &[], scroll_line: None, pictures: None, local: None }
    }
}

thread_local! {
    static WEB_LINKS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static FIND: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
}

/// Open http(s) links in the app's web viewer instead of the browser.
pub fn set_web_links(on: bool) {
    WEB_LINKS.with(|w| w.set(on));
}

/// The text of the find bar; matches are highlighted everywhere notes are drawn.
pub fn set_find(q: &str) {
    FIND.with(|f| {
        if *f.borrow() != q {
            *f.borrow_mut() = q.to_string();
        }
    });
}

fn find_q() -> String {
    FIND.with(|f| f.borrow().to_lowercase())
}

const FIND_BG: Color32 = Color32::from_rgba_premultiplied(120, 100, 0, 120);

/// Give find matches a background in a laid-out text.
fn mark_find(job: &mut LayoutJob) {
    let ranges = find_ranges(&job.text, &find_q());
    if ranges.is_empty() {
        return;
    }
    let mut out = vec![];
    for s in job.sections.drain(..) {
        let (s0, s1) = (s.byte_range.start.0, s.byte_range.end.0);
        let mut cuts = vec![s0, s1];
        for &(a, b) in &ranges {
            cuts.extend([a, b].into_iter().filter(|c| *c > s0 && *c < s1));
        }
        cuts.sort_unstable();
        cuts.dedup();
        for w in cuts.windows(2) {
            let mut f = s.format.clone();
            if ranges.iter().any(|&(a, b)| w[0] >= a && w[1] <= b) {
                f.background = FIND_BG;
            }
            let leading_space = if w[0] == s0 { s.leading_space } else { 0.0 };
            out.push(egui::text::LayoutSection { leading_space, byte_range: egui::text::ByteIndex(w[0])..egui::text::ByteIndex(w[1]), format: f });
        }
    }
    job.sections = out;
}

/// A note (or one of its sections) shown in a hover popup.
fn preview(ui: &mut egui::Ui, target: &str, rx: &Rx) {
    let (file, frag) = target.split_once('#').unwrap_or((target, ""));
    let Some(rel) = (rx.resolve)(file) else {
        ui.label(RichText::new(crate::i18n::tr("Not created yet")).color(rx.p.muted));
        return;
    };
    if is_image(&rel.to_string_lossy()) {
        ui.add(picture(ui, file_uri(&rx.vault.join(&rel)), 380.0));
        return;
    }
    let text = crate::read_text(&rx.vault.join(&rel)).unwrap_or_default();
    let ls: Vec<&str> = text.split('\n').collect();
    let body = crate::props::parse(&text).map_or(0, |(_, s)| s).min(ls.len());
    let (s, e) = if frag.is_empty() { None } else { section(&ls, frag) }.unwrap_or((body, ls.len()));
    ui.set_max_width(420.0);
    ui.label(bold(RichText::new(rel.file_stem().unwrap_or_default().to_string_lossy()).size(15.0)));
    let sub = Rx { depth: 2, size: 13.5, lines: &ls, folded: &[], scroll_line: None, ..*rx };
    egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
        render(ui, &ls[s..e.min(s + 40)], s, &sub, &mut vec![]);
    });
}

// ---------- where a click on drawn text is in its Markdown ----------

/// A piece of text as it was drawn and the Markdown it shows: `len` bytes that begin at the
/// address `src`, inside the text of the note.
pub struct Hit {
    pos: egui::Pos2,
    galley: std::sync::Arc<egui::Galley>,
    src: usize,
    len: usize,
}

thread_local! {
    static HITS: std::cell::RefCell<Option<Vec<Hit>>> = const { std::cell::RefCell::new(None) };
}

/// Note the text drawn from now on (`on`) or stop doing so; returns what was noted so far.
pub fn record_hits(on: bool) -> Vec<Hit> {
    HITS.with(|h| h.replace(on.then(Vec::new)).unwrap_or_default())
}

fn hit_count() -> usize {
    HITS.with(|h| h.borrow().as_ref().map_or(0, Vec::len))
}

/// The pieces noted since there were `from` of them were drawn from `copy`, a copy of the
/// Markdown at `src`: they show that Markdown.
fn rebase_hits(from: usize, copy: &str, src: &str) {
    let (a, to) = (copy.as_ptr() as usize, src.as_ptr() as usize);
    HITS.with(|h| {
        for hit in h.borrow_mut().iter_mut().flatten().skip(from).filter(|hit| (a..=a + copy.len()).contains(&hit.src)) {
            hit.src = to + (hit.src - a);
        }
    });
}

/// The character of `block` (a piece of the note's text) that the drawn text nearest to
/// `at` shows; none where nothing that was drawn shows text of the block.
pub fn hit_at(hits: &[Hit], at: egui::Pos2, block: &str) -> Option<usize> {
    let base = block.as_ptr() as usize;
    // the row first (pieces of one row differ a little in height), then the place along it
    let dist = |h: &Hit| {
        let rows = h.galley.rows.iter().map(|r| {
            let r = r.rect_without_leading_space().translate(h.pos.to_vec2());
            let dy = (at.y - at.y.clamp(r.top(), r.bottom())).abs();
            (if dy < 4.0 { 0.0 } else { dy }, (at.x - at.x.clamp(r.left(), r.right())).abs())
        });
        rows.fold((f32::INFINITY, f32::INFINITY), |a, b| if b < a { b } else { a })
    };
    let h = hits.iter().filter(|h| (base..=base + block.len()).contains(&h.src)).min_by(|a, b| dist(a).partial_cmp(&dist(b)).unwrap_or(std::cmp::Ordering::Equal))?;
    let off = h.src - base;
    let shown = block.get(off..off + h.len)?;
    let chars = h.galley.cursor_from_pos(at - h.pos).index.0;
    let bytes = shown.char_indices().nth(chars).map_or(shown.len(), |(i, _)| i);
    Some(block[..off + bytes].chars().count())
}

/// A label that shows the Markdown `src`, noted as such while hits are recorded.
fn lbl(ui: &mut egui::Ui, label: egui::Label, src: &str) -> egui::Response {
    lbl_at(ui, label, src.as_ptr() as usize, src.len())
}

fn lbl_at(ui: &mut egui::Ui, label: egui::Label, src: usize, len: usize) -> egui::Response {
    if HITS.with(|h| h.borrow().is_none()) {
        return ui.add(label);
    }
    // (as `Label::ui` draws one that is not selectable, which no text is while a block opens)
    let (pos, galley, r) = label.layout_in_ui(ui);
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, ui.is_enabled(), galley.text()));
    if ui.is_rect_visible(r.rect) {
        ui.painter().add(egui::epaint::TextShape::new(pos, galley.clone(), ui.visuals().text_color()));
    }
    HITS.with(|h| {
        if let Some(h) = h.borrow_mut().as_mut() {
            h.push(Hit { pos, galley, src, len });
        }
    });
    r
}

pub fn inline(ui: &mut egui::Ui, s: &str, size: f32, strong: bool, rx: &Rx, out: &mut Vec<Click>) {
    inline_styled(ui, s, size, strong, false, rx, out);
}

/// Inline Markdown that wraps at the available width; `done` draws it struck through and
/// muted (checked tasks).
pub fn inline_styled(ui: &mut egui::Ui, s: &str, size: f32, strong: bool, done: bool, rx: &Rx, out: &mut Vec<Click>) {
    let p = rx.p;
    let s = strip_block_id(s);
    let q = find_q();
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        ui.spacing_mut().interact_size.y = size * 1.5;
        // where the Markdown of the span before ends in `s`
        let mut at = 0;
        for sp in spans(s) {
            let own = match &sp {
                Span::Text(t) | Span::Bold(t) | Span::Italic(t) | Span::Code(t) | Span::Strike(t) | Span::Mark(t) | Span::Tag(t) | Span::Math(t) | Span::Url(t, _) => Some(*t),
                _ => None,
            };
            let before = at;
            if let Some(t) = own.filter(|t| !t.is_empty()) {
                at = t.as_ptr() as usize + t.len() - s.as_ptr() as usize;
            }
            let rt = |t: &str| {
                let r = RichText::new(t).size(size).line_height(Some(size * 1.5));
                let r = if done { r.strikethrough().color(p.muted) } else { r };
                if strong { bold(r) } else { r }
            };
            match sp {
                Span::Text(t) => {
                    let mut at = 0;
                    for (a, b) in find_ranges(t, &q) {
                        lbl(ui, egui::Label::new(rt(&t[at..a])), &t[at..a]);
                        lbl(ui, egui::Label::new(rt(&t[a..b]).background_color(FIND_BG)), &t[a..b]);
                        at = b;
                    }
                    lbl(ui, egui::Label::new(rt(&t[at..])), &t[at..]);
                }
                Span::Bold(t) => {
                    lbl(ui, egui::Label::new(bold(rt(t))), t);
                }
                Span::Italic(t) => {
                    lbl(ui, egui::Label::new(rt(t).italics()), t);
                }
                Span::Strike(t) => {
                    lbl(ui, egui::Label::new(rt(t).strikethrough().color(p.muted)), t);
                }
                Span::Mark(t) => {
                    lbl(ui, egui::Label::new(rt(t).background_color(Color32::from_rgba_unmultiplied(255, 208, 0, 70))), t);
                }
                Span::Code(t) => {
                    lbl(ui, egui::Label::new(RichText::new(t).monospace().size(size * 0.88).background_color(p.code_bg)), t);
                }
                Span::Math(t) => {
                    lbl(ui, egui::Label::new(rt(&crate::mathtext::to_text(t)).italics()), t);
                }
                Span::Foot(id) => {
                    let (n, body) = match id.strip_prefix('\u{1}') {
                        Some(txt) => (footnote_num(rx.lines, &format!("^{}", inline_note_index(rx.lines, txt))), Some(txt.to_string())),
                        None => (footnote_num(rx.lines, &id), footnote_def(rx.lines, &id).map(String::from)),
                    };
                    let label = if n > 0 { n.to_string() } else { id.trim_start_matches('\u{1}').chars().take(3).collect() };
                    let r = lbl(ui, egui::Label::new(RichText::new(format!("[{label}]")).size(size * 0.7).raised().color(p.accent)).sense(Sense::hover()), &s[before..before]);
                    if let Some(b) = body {
                        r.on_hover_ui(|ui| {
                            ui.set_max_width(360.0);
                            inline(ui, &b, 14.0, false, rx, &mut vec![]);
                        });
                    }
                }
                Span::Wiki(t, l) => {
                    let file = t.split('#').next().unwrap_or("");
                    let exists = file.is_empty() || (rx.resolve)(file).is_some();
                    let color = if exists { p.accent } else { p.accent.gamma_multiply(0.55) };
                    // (the label is written in the link, but for one like `Note > Heading`)
                    let src = s[before..].find(l.as_str()).map_or(&s[before..before], |i| &s[before + i..before + i + l.len()]);
                    at = before + (src.as_ptr() as usize - s[before..].as_ptr() as usize) + src.len();
                    let r = lbl(ui, egui::Label::new(rt(&l).color(color)).sense(Sense::click()), src);
                    let r = r.on_hover_cursor(egui::CursorIcon::PointingHand);
                    if r.hovered() {
                        ui.painter().hline(r.rect.x_range(), r.rect.bottom() - 2.0, Stroke::new(1.0, color));
                    }
                    if r.clicked() {
                        out.push(Click::Link(t.clone()));
                    }
                    // page preview on hover
                    if rx.depth < 2 && !file.is_empty() {
                        r.on_hover_ui(|ui| preview(ui, &t, rx));
                    }
                }
                // a file of the vault: followed as a wiki link is
                Span::Url(l, u) if rx.local.is_some_and(|(from, link)| link(from, u).is_some()) => {
                    let r = lbl(ui, egui::Label::new(rt(l).color(p.accent)).sense(Sense::click()), l).on_hover_text(u);
                    if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
                        && let Some(t) = rx.local.and_then(|(from, link)| link(from, u)) {
                            out.push(Click::Link(t));
                        }
                }
                Span::Url(l, u) if WEB_LINKS.with(|w| w.get()) && u.starts_with("http") => {
                    let r = lbl(ui, egui::Label::new(rt(l).color(p.accent).underline()).sense(Sense::click()), l).on_hover_text(u);
                    if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        out.push(Click::Url(u.to_string()));
                    }
                }
                Span::Url(l, u) => {
                    ui.hyperlink_to(rt(l).color(p.accent), u);
                }
                Span::Tag(t) => {
                    let r = lbl(ui, egui::Label::new(rt(t).color(p.accent).background_color(p.accent.gamma_multiply(0.15))).sense(Sense::click()), t);
                    if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        out.push(Click::Tag(t.to_string()));
                    }
                }
            }
        }
    });
}

/// Fold arrow left of a heading or list item; shown on hover or while folded.
fn fold_arrow(ui: &mut egui::Ui, row: egui::Rect, line: usize, folded: bool, rx: &Rx, out: &mut Vec<Click>) {
    let first_line_h = if heading(rx.lines.get(line).unwrap_or(&"")).is_some() { row.height().min(rx.size * 2.6) } else { rx.size * 1.5 };
    let r = egui::Rect::from_center_size(egui::pos2(row.left() - 14.0, row.top() + first_line_h / 2.0), Vec2::splat(16.0));
    let resp = ui.interact(r, ui.scope_id().with(("fold", line, rx.depth)), Sense::click());
    let zone = egui::Rect::from_min_max(egui::pos2(row.left() - 26.0, row.top()), row.max);
    if folded || resp.hovered() || ui.rect_contains_pointer(zone) {
        crate::icons::draw(ui.painter(), r, if folded { "chev-right" } else { "chev-down" }, if resp.hovered() { rx.p.text } else { rx.p.faint });
    }
    if resp.clicked() {
        out.push(Click::Fold(line));
    }
}

/// Width of one list nesting level.
const LIST_STEP: f32 = 26.0;

/// Thin vertical lines below the bullets of the parent levels, so nested items show
/// where they belong. Drawn per row; consecutive rows join into one line.
fn indent_guides(ui: &egui::Ui, row: egui::Rect, level: usize, p: &Pal) {
    let gap = ui.spacing().item_spacing.y;
    for k in 0..level {
        let x = (row.left() + k as f32 * LIST_STEP + 11.0).round() + 0.5;
        ui.painter().vline(x, (row.top() - gap)..=row.bottom(), Stroke::new(1.0, p.border));
    }
}

/// Render `lines`; the first one has index `first` in the note.
pub fn render(ui: &mut egui::Ui, lines: &[&str], first: usize, rx: &Rx, out: &mut Vec<Click>) {
    let (p, size) = (rx.p, rx.size);
    let mut i = 0;
    if lines.first() == Some(&"---") && first == 0
        && let Some(e) = lines[1..].iter().position(|l| *l == "---") {
            // front matter shown as properties
            egui::Frame::new().stroke(Stroke::new(1.0, p.border)).corner_radius(6.0).inner_margin(10.0).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new(crate::i18n::tr("Properties")).size(size * 0.8).color(p.muted));
                for l in &lines[1..e + 1] {
                    // the key as YAML reads it: `"order:status": next` is named order:status
                    let (k, v) = crate::props::key_of(l).map_or((l.to_string(), ""), |(k, at)| (k, &l[at + 1..]));
                    ui.horizontal(|ui| {
                        ui.add_sized([140.0, 20.0], egui::Label::new(RichText::new(k.trim()).size(size * 0.85).color(p.muted)));
                        ui.add(egui::Label::new(RichText::new(v.trim()).size(size * 0.85)).wrap());
                    });
                }
            });
            ui.add_space(8.0);
            i = e + 2;
        }
    // scroll to rx.scroll_line once the element holding it is drawn
    let mut prev: Option<(usize, f32)> = None;
    let scroll = |ui: &mut egui::Ui, prev: Option<(usize, f32)>, end: usize| {
        if let (Some((s, top)), Some(t)) = (prev, rx.scroll_line)
            && (s..end.max(s + 1)).contains(&t) {
                let r = egui::Rect::from_x_y_ranges(ui.max_rect().x_range(), top..=ui.cursor().top().max(top + 1.0));
                ui.scroll_to_rect(r, Some(Align::TOP));
            }
    };
    while i < lines.len() {
        scroll(ui, prev, first + i);
        prev = Some((first + i, ui.cursor().top()));
        let line = lines[i];
        let t = line.trim_start();
        let level = list_level(line);
        let indent = level as f32 * LIST_STEP;
        let li = first + i;
        // folded: skip what the fold hides (needs the whole note)
        let folded = rx.folded.contains(&li);
        let skip_to = if folded && !rx.lines.is_empty() { Some(fold_end(rx.lines, li).saturating_sub(first).max(i + 1)) } else { None };
        let foldable = rx.depth == 0 && !rx.lines.is_empty() && fold_end(rx.lines, li) > li + 1;
        if let Some(end) = notes_core::md::Fence::end(lines, i) {
            let lang = notes_core::md::Fence::lang(t).to_string();
            // (the line that closes it is no code; one that is not closed runs to the end)
            let closed = !notes_core::md::Fence::open_after(lines[i..end].iter().copied());
            let code = lines[i + 1..end - closed as usize].to_vec();
            i = end - 1;
            if lang == "base"
                && let Some(b) = rx.base {
                    egui::Frame::new().stroke(Stroke::new(1.0, p.border)).corner_radius(8.0).inner_margin(10.0).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        b(ui, &code.join("\n"), None, out);
                    });
                    ui.add_space(4.0);
                    i += 1;
                    continue;
                }
            if lang == "mermaid" {
                let src = code.join("\n");
                let ok = egui::Frame::new().stroke(Stroke::new(1.0, p.border)).corner_radius(6.0).inner_margin(10.0).show(ui, |ui| crate::mermaid::draw(ui, &src, p)).inner;
                if ok {
                    ui.add_space(4.0);
                    i += 1;
                    continue;
                }
            }
            if lang == "math" {
                ui.vertical_centered(|ui| ui.label(RichText::new(crate::mathtext::to_text(&code.join(" "))).size(size * 1.15).italics()));
                i += 1;
                continue;
            }
            egui::Frame::new().fill(p.code_bg).corner_radius(4.0).inner_margin(12.0).show(ui, |ui| {
                ui.set_width(ui.available_width());
                if !lang.is_empty() {
                    ui.label(RichText::new(lang).size(size * 0.7).color(p.faint));
                }
                // (the lines of a note follow each other in its text, a line break between them)
                let (src, len) = (code.first().map_or(0, |l| l.as_ptr() as usize), code.iter().map(|l| l.len() + 1).sum::<usize>().saturating_sub(1));
                lbl_at(ui, egui::Label::new(RichText::new(code.join("\n")).monospace().size(size * 0.88)), src, len);
            });
            ui.add_space(4.0);
        } else if let Some((src, end)) = display_math(lines, i) {
            i = end;
            ui.add_space(4.0);
            ui.vertical_centered(|ui| ui.label(RichText::new(crate::mathtext::to_text(&src)).size(size * 1.15).italics()));
            ui.add_space(4.0);
        } else if let Some((lvl, h)) = heading(line) {
            ui.add_space(size * 0.5);
            let r = ui.scope(|ui| inline(ui, h, size * HSCALE[lvl], true, rx, out)).response;
            if foldable {
                fold_arrow(ui, r.rect, li, folded, rx, out);
            }
            if let Some(k) = skip_to {
                i = k;
                continue;
            }
        } else if t == "---" || t == "***" || t == "___" {
            ui.add_space(8.0);
            ui.separator();
            ui.add_space(8.0);
        } else if let Some(def) = t.strip_prefix("[^").and_then(|x| x.split_once("]:")) {
            // footnote definition
            let n = footnote_num(rx.lines, def.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("{}.", if n > 0 { n.to_string() } else { def.0.to_string() })).size(size * 0.85).color(p.muted));
                inline(ui, def.1.trim(), size * 0.85, false, rx, out);
            });
        } else if let Some((target, w)) = embed(t) {
            // ![[File.base]] or ![[File.base#View]], ![[Note#Heading]], ![[Note#^block]]
            let (file_part, frag) = target.split_once('#').map(|(a, b)| (a.to_string(), Some(b.to_string()))).unwrap_or((target.clone(), None));
            if file_part.to_lowercase().ends_with(".base") {
                match ((rx.resolve)(&file_part), rx.base) {
                    (Some(rel), Some(b)) => {
                        let text = crate::read_text(&rx.vault.join(&rel)).unwrap_or_default();
                        egui::Frame::new().stroke(Stroke::new(1.0, p.border)).corner_radius(8.0).inner_margin(10.0).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            b(ui, &text, frag.as_deref(), out);
                        });
                    }
                    _ => {
                        ui.label(RichText::new(format!("“{file_part}” could not be found.")).size(size * 0.9).color(p.muted).italics());
                    }
                }
                i += 1;
                continue;
            }
            if let Some(uri) = rx.pictures.and_then(|f| f(&file_part)) {
                ui.add(picture(ui, uri, w.unwrap_or(f32::INFINITY)).corner_radius(4.0));
                i += 1;
                continue;
            }
            match (rx.resolve)(&file_part) {
                Some(rel) if is_image(&rel.to_string_lossy()) => {
                    ui.add(picture(ui, file_uri(&rx.vault.join(&rel)), w.unwrap_or(f32::INFINITY)).corner_radius(4.0));
                }
                Some(rel) if is_media(&rel.to_string_lossy()) => {
                    crate::media::embed(ui, &rx.vault.join(&rel), p);
                }
                Some(rel) if notes_core::content::kind_of(&rel) == notes_core::content::Kind::Sheets => {
                    crate::files::book_embed(ui, &rx.vault.join(&rel), size, p);
                }
                Some(rel) if notes_core::content::is_document(&rel) => {
                    crate::files::document_embed(ui, &rx.vault.join(&rel), rx, out);
                }
                Some(rel) if notes_core::content::text_lang(&rel).is_some() => {
                    if let Some(lang) = notes_core::content::text_lang(&rel) {
                        crate::files::text_embed(ui, &rx.vault.join(&rel), lang, size, p);
                    }
                }
                Some(rel) if rel.extension().is_some_and(|e| e == "md") && rx.depth < 1 => {
                    let text = crate::read_text(&rx.vault.join(&rel)).unwrap_or_default();
                    let r = egui::Frame::new().inner_margin(egui::Margin { left: 16, right: 0, top: 4, bottom: 4 }).show(ui, |ui| {
                        let name = rel.file_stem().unwrap_or_default().to_string_lossy().into_owned();
                        let title = match &frag {
                            Some(f) => format!("{name} > {}", f.trim_start_matches('^')),
                            None => name,
                        };
                        if ui.add(egui::Label::new(bold(RichText::new(title).size(size * 1.1).color(p.accent))).sense(Sense::click())).clicked() {
                            out.push(Click::Link(target.clone()));
                        }
                        let ls: Vec<&str> = text.split('\n').collect();
                        // a heading or block embeds just that part
                        let body = crate::props::parse(&text).map_or(0, |(_, s)| s).min(ls.len());
                        let (s, e) = frag.as_deref().and_then(|f| section(&ls, f)).unwrap_or((body, ls.len()));
                        let sub = Rx { depth: rx.depth + 1, lines: &ls, folded: &[], scroll_line: None, local: rx.local.map(|(_, link)| (rel.as_path(), link)), ..*rx };
                        render(ui, &ls[s..e], s, &sub, &mut vec![]);
                    });
                    let r = r.response.rect;
                    ui.painter().vline(r.left() + 2.0, r.y_range(), Stroke::new(2.0, p.accent));
                }
                _ => {
                    ui.label(RichText::new(format!("“{target}” could not be found.")).size(size * 0.9).color(p.muted).italics());
                }
            }
        } else if t.starts_with('|') {
            // the rows and their cells are the core's, as the terminal reads them (`\|` is a `|` of a cell)
            let (rows, n) = table_rows(&lines[i..]);
            // where each cell is written: looked for in the order the cells come in
            // ponytail: a cell with `\|` is not found as written; a click on it goes by its place on the screen
            let table = &lines[i..i + n];
            let mut next = (0, 0);
            let mut written = |c: &str| {
                let (mut k, mut off) = next;
                while k < table.len() && !c.is_empty() {
                    let line: &str = table[k];
                    if let Some(a) = line[off..].find(c).map(|j| off + j) {
                        next = (k, a + c.len());
                        return Some(&line[a..a + c.len()]);
                    }
                    (k, off) = (k + 1, 0);
                }
                None
            };
            i += n - 1;
            egui::Frame::new().stroke(Stroke::new(1.0, p.border)).corner_radius(4.0).inner_margin(8.0).show(ui, |ui| {
                let cols = rows.iter().map(|r| r.len()).max().unwrap_or(1).max(1) as f32;
                let colw = ((ui.available_width() - 18.0 * cols) / cols).clamp(60.0, 240.0);
                egui::Grid::new(("table", first + i)).spacing([18.0, 8.0]).min_col_width(colw).show(ui, |ui| {
                    for (r, row) in rows.iter().enumerate() {
                        for c in row {
                            let drawn = hit_count();
                            ui.scope(|ui| inline(ui, c, size * 0.95, r == 0, rx, out));
                            if let Some(w) = written(c) {
                                rebase_hits(drawn, c, w);
                            }
                        }
                        ui.end_row();
                    }
                });
            });
            ui.add_space(4.0);
        } else if let Some(q) = t.strip_prefix('>').map(|q| q.strip_prefix(' ').unwrap_or(q)).filter(|q| q.starts_with("[!")) {
            // callout: > [!note] Title; "[!note]-" starts it folded, "+" open
            let (kind, title) = q[2..].split_once(']').unwrap_or((&q[2..], ""));
            let (title, start_folded) = match title.strip_prefix('-') {
                Some(t) => (t, true),
                None => (title.strip_prefix('+').unwrap_or(title), false),
            };
            let title = if title.trim().is_empty() { kind.to_string() } else { title.trim().to_string() };
            let mut body = vec![];
            while i + 1 < lines.len() && lines[i + 1].trim_start().starts_with('>') {
                i += 1;
                body.push(lines[i].trim_start()[1..].trim_start());
            }
            let closed = start_folded != folded;
            egui::Frame::new().fill(p.accent.gamma_multiply(0.12)).corner_radius(4.0).inner_margin(12.0).show(ui, |ui| {
                ui.set_width(ui.available_width());
                let r = ui.label(bold(RichText::new(title).size(size).color(p.accent)));
                if !body.is_empty() && rx.depth == 0 {
                    let ar = egui::Rect::from_min_size(egui::pos2(r.rect.right() + 6.0, r.rect.center().y - 8.0), Vec2::splat(16.0));
                    let resp = ui.interact(ar, ui.scope_id().with(("callout", li)), Sense::click());
                    crate::icons::draw(ui.painter(), ar, if closed { "chev-right" } else { "chev-down" }, p.accent);
                    if resp.clicked() {
                        out.push(Click::Fold(li));
                    }
                }
                if !closed {
                    for b in body {
                        inline(ui, b, size, false, rx, out);
                    }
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
        } else if let Some(Task { done, body, .. }) = task(t) {
            let body = body.trim_start();
            let r = ui.horizontal(|ui| {
                ui.add_space(indent);
                let mut c = done;
                if ui.checkbox(&mut c, "").changed() {
                    out.push(Click::Task(li));
                }
                if done {
                    inline_styled(ui, body, size, false, true, rx, out);
                } else {
                    inline(ui, body, size, false, rx, out);
                }
            });
            indent_guides(ui, r.response.rect, level, p);
            if foldable {
                fold_arrow(ui, r.response.rect.with_min_x(r.response.rect.left() + indent), li, folded, rx, out);
            }
            if let Some(k) = skip_to {
                i = k;
                continue;
            }
        } else if let Some(body) = t.strip_prefix("- ").or_else(|| t.strip_prefix("* ")).or_else(|| t.strip_prefix("+ ")) {
            let r = ui.horizontal(|ui| {
                ui.add_space(indent + 8.0);
                let (r, _) = ui.allocate_exact_size(Vec2::new(14.0, size * 1.5), Sense::hover());
                ui.painter().circle_filled(r.left_center() + Vec2::new(3.0, 0.0), 2.5, if folded { p.accent } else { p.faint });
                inline(ui, body, size, false, rx, out);
            });
            indent_guides(ui, r.response.rect, level, p);
            if foldable {
                fold_arrow(ui, r.response.rect.with_min_x(r.response.rect.left() + indent + 8.0), li, folded, rx, out);
            }
            if let Some(k) = skip_to {
                i = k;
                continue;
            }
        } else if let Some(dot) = t.find(". ").filter(|d| *d > 0 && *d < 4 && t[..*d].bytes().all(|b| b.is_ascii_digit())) {
            let r = ui.horizontal(|ui| {
                ui.add_space(indent + 4.0);
                ui.add_sized([20.0, size * 1.5], egui::Label::new(RichText::new(&t[..dot + 1]).size(size).color(p.muted)));
                inline(ui, &t[dot + 2..], size, false, rx, out);
            });
            indent_guides(ui, r.response.rect, level, p);
            if foldable {
                fold_arrow(ui, r.response.rect.with_min_x(r.response.rect.left() + indent + 4.0), li, folded, rx, out);
            }
            if let Some(k) = skip_to {
                i = k;
                continue;
            }
        } else if t.is_empty() {
            ui.add_space(size * 0.6);
        } else if t.starts_with('^') && t.len() > 1 && t[1..].chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
            // a lone block id belongs to the block above; nothing to show
        } else {
            inline(ui, line, size, false, rx, out);
        }
        i += 1;
    }
    scroll(ui, prev, first + lines.len());
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An SVG picture far down a note is drawn as one near its top is: its size follows from
    /// the width of the page, not from the height a scroll area has left there (none).
    #[test]
    fn a_picture_far_down_a_note_is_drawn() {
        let ctx = egui::Context::default();
        egui_extras::install_image_loaders(&ctx);
        let uri = "bytes://far.svg";
        ctx.include_bytes(uri, &br#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="50"/>"#[..]);
        let mut seen = None;
        let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(400.0, 300.0))), ..Default::default() };
        ctx.run_ui(input, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.add_space(1000.0);
                let left = ui.available_size();
                let image = picture(ui, uri.to_string(), f32::INFINITY);
                let size = image.load_and_calc_size(ui, left);
                seen = Some((left.y <= 0.0,size.map(|s| s.x / s.y), size.is_some_and(|s| (s.x - left.x).abs() < 0.5)));
                ui.add(image);
            });
        })
        .textures_delta
        .clear();
        // (no height is left there; the picture is loaded, in its proportions, as wide as the page)
        assert_eq!(seen, Some((true, Some(2.0), true)));
    }

    /// The colours of git's changes can be read as text in every theme, light and dark: on
    /// the page, on the sidebars, and on a row that is selected or pointed at (WCAG: 4.5 to 1
    /// for text, 3 to 1 at the least).
    #[test]
    fn the_git_colours_are_readable() {
        let light = |c: Color32| {
            let part = |v: u8| {
                let v = f64::from(v) / 255.0;
                if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
            };
            0.2126 * part(c.r()) + 0.7152 * part(c.g()) + 0.0722 * part(c.b())
        };
        let contrast = |a: Color32, b: Color32| (light(a).max(light(b)) + 0.05) / (light(a).min(light(b)) + 0.05);
        for (theme, title) in THEMES.iter().enumerate() {
            set_theme(theme, None);
            for dark in [true, false] {
                let p = pal(dark);
                for (name, colour) in [("added", p.added), ("modified", p.modified), ("deleted", p.deleted), ("conflict", p.conflict)] {
                    // (and on the tint behind a line of a comparison that is of its side)
                    for (on, least) in [(p.bg, 4.5), (p.side, 4.5), (p.hover, 3.0), (p.tint(colour), 4.5)] {
                        assert!(contrast(colour, on) >= least, "{name} in {title} ({}): {:.1}", if dark { "dark" } else { "light" }, contrast(colour, on));
                    }
                }
            }
        }
        set_theme(0, None);
    }

    /// A click on drawn text is at the character of the Markdown that shows it, whatever
    /// the Markdown around it takes up.
    #[test]
    fn a_click_is_where_its_text_is_written() {
        let text = "## A **bold** [[Note|link]] word\n| a | b |\n| - | - |\n| one | `two` |\n```rust\nlet x = 1;\n```";
        let lines: Vec<&str> = text.split('\n').collect();
        let (p, vault, resolve) = (pal(true), std::path::PathBuf::new(), |_: &str| None);
        let ctx = egui::Context::default();
        let mut hits = vec![];
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            let rx = Rx { lines: &lines, ..Rx::new(&p, 16.0, &vault, &resolve) };
            record_hits(true);
            render(ui, &lines, 0, &rx, &mut vec![]);
            hits = record_hits(false);
        });
        out.textures_delta.clear();
        // the left edge of the piece that shows `word`, a little inside it
        let click = |word: &str| {
            let h = hits.iter().find(|h| h.galley.text() == word).unwrap_or_else(|| panic!("{word} is not drawn"));
            let r = h.galley.rows[0].rect_without_leading_space().translate(h.pos.to_vec2());
            let at = hit_at(&hits, r.left_center() + Vec2::new(1.0, 0.0), text).expect("a hit");
            text.chars().skip(at).collect::<String>()
        };
        assert!(click("bold").starts_with("bold** [[Note"));
        assert!(click("link").starts_with("link]] word"));
        assert!(click("one").starts_with("one | `two`"));
        assert!(click("two").starts_with("two` |"));
        assert!(click("let x = 1;").starts_with("let x = 1;\n```"));
        // text of another note (an embed, a copy) is none of this block
        let other = String::from(text);
        assert_eq!(hit_at(&hits, egui::Pos2::ZERO, &other), None);
    }

    /// Nothing may be wider than the column: every element wraps long text.
    #[test]
    fn long_lines_wrap() {
        let long = "word ".repeat(80);
        let samples = [
            long.to_string(),
            format!("- [x] {long}"),
            format!("- [ ] {long}"),
            format!("- {long}"),
            format!("\t\t- {long}"),
            format!("12. {long}"),
            format!("> {long}"),
            format!("> [!note] {long}\n> {long}"),
            format!("# {long}"),
            format!("[^1]: {long}"),
            format!("text[^1] **{long}** ==mark== `code` [[A link|{long}]]"),
            format!("```\n{long}\n```"),
            format!("$$\n{long}\n$$"),
            format!("---\ntitle: {long}\n---\nbody"),
        ];
        let p = pal(true);
        let vault = std::path::PathBuf::new();
        let resolve = |_: &str| None;
        for sample in samples {
            let ctx = egui::Context::default();
            let lines: Vec<&str> = sample.split('\n').collect();
            let mut width = 0.0;
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                ui.allocate_ui(Vec2::new(300.0, 10_000.0), |ui| {
                    ui.set_width(300.0);
                    let rx = Rx { lines: &lines, ..Rx::new(&p, 16.0, &vault, &resolve) };
                    let start = ui.min_rect().left();
                    render(ui, &lines, 0, &rx, &mut vec![]);
                    width = ui.min_rect().right() - start;
                });
            });
            out.textures_delta.clear();
            assert!(width <= 301.0, "{width} wide: {}", &sample[..30.min(sample.len())]);
        }
    }
}
