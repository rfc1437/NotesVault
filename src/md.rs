//! Markdown parsing, highlighting (source editor) and rendering (preview / reading view).
use eframe::egui::{
    self, Align, Color32, FontId, RichText, Sense, Stroke, TextFormat, Vec2, text::LayoutJob,
};
use notes_core::md::doc::{Block, Kind, Marker};
use std::collections::HashMap;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub(crate) mod measure;
pub(crate) mod rows;

#[derive(Clone, PartialEq)]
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
    /// what a pull would bring to a file that is not changed here (`Pal::mark`): readable
    /// as the colours of git's changes are
    pub incoming: Color32,
}

impl Pal {
    /// What is behind a line of a comparison that was put in (`added`) or taken out
    /// (`deleted`): the page with a little of that colour in it, on which the colour itself
    /// is still read as text (`tests::the_git_colours_are_readable`).
    pub fn tint(&self, colour: Color32) -> Color32 {
        let mix = |page: u8, colour: u8| {
            (f32::from(page) + (f32::from(colour) - f32::from(page)) * 0.12).round() as u8
        };
        Color32::from_rgb(
            mix(self.bg.r(), colour.r()),
            mix(self.bg.g(), colour.g()),
            mix(self.bg.b(), colour.b()),
        )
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

    /// The colour a file name is drawn in by what git knows of it (`Mark`), in the file
    /// tree and the bookmarks: a change here as its kind, what is incoming in blue, and
    /// what is incoming and changed here too in red (`deleted`'s, which no name in a list
    /// of the vault's files has otherwise: a deleted file is not listed there).
    pub fn mark(&self, mark: notes_core::git::Mark) -> Color32 {
        use notes_core::git::Mark;
        match mark {
            Mark::Local(kind) => self.git(kind),
            Mark::Incoming => self.incoming,
            Mark::Clash => self.deleted,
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
        (1, true) => [
            0x2e3440, 0x3b4252, 0x434c5e, 0x434c5e, 0xeceff4, 0xd8dee9, 0x7b88a1, 0x88c0d0,
            0x3b4252,
        ],
        (1, false) => [
            0xeceff4, 0xe5e9f0, 0xd8dee9, 0xd8dee9, 0x2e3440, 0x4c566a, 0x9aa5b8, 0x5e81ac,
            0xe5e9f0,
        ],
        (2, true) => [
            0x002b36, 0x073642, 0x0f4a57, 0x0f4a57, 0xeee8d5, 0x93a1a1, 0x586e75, 0x268bd2,
            0x073642,
        ],
        (2, false) => [
            0xfdf6e3, 0xeee8d5, 0xddd6c1, 0xe4ddc8, 0x073642, 0x586e75, 0x93a1a1, 0x268bd2,
            0xeee8d5,
        ],
        (3, true) => [
            0x2b2520, 0x332c26, 0x453c33, 0x453c33, 0xe8dccb, 0xb8a893, 0x7a6c5c, 0xd08c4a,
            0x3a322b,
        ],
        (3, false) => [
            0xf8f1e3, 0xefe6d4, 0xded2bb, 0xe6dcc6, 0x3b3024, 0x6b5c49, 0xa8987f, 0xb0662a,
            0xefe6d4,
        ],
        (4, true) => [
            0x000000, 0x111111, 0x5a5a5a, 0x2a2a2a, 0xffffff, 0xdddddd, 0xaaaaaa, 0xb9a6ff,
            0x1a1a1a,
        ],
        (4, false) => [
            0xffffff, 0xf2f2f2, 0x8a8a8a, 0xdedede, 0x000000, 0x222222, 0x555555, 0x4b2fc2,
            0xeeeeee,
        ],
        (_, true) => [
            0x1e1e1e, 0x262626, 0x363636, 0x363636, 0xdadada, 0xa3a3a3, 0x666666, 0x9b87f5,
            0x2a2a2a,
        ],
        (_, false) => [
            0xffffff, 0xf6f6f6, 0xe0e0e0, 0xe9e9e9, 0x222222, 0x5c5c5c, 0xababab, 0x705dcf,
            0xf3f3f3,
        ],
    };
    // added, modified, deleted, conflict, incoming: one set for the dark themes and one for the light
    // ones, each readable on all of their backgrounds (`tests::the_git_colours_are_readable`)
    let g: [u32; 5] = if dark {
        [0x7ee0a1, 0xf0c674, 0xff9a90, 0xf49ac1, 0x6cb6ff]
    } else {
        [0x116329, 0x7d4e00, 0xb3261e, 0x99286e, 0x0a5fb4]
    };
    Pal {
        bg: c(v[0]),
        side: c(v[1]),
        border: c(v[2]),
        hover: c(v[3]),
        text: c(v[4]),
        muted: c(v[5]),
        faint: c(v[6]),
        accent: accent.unwrap_or(c(v[7])),
        code_bg: c(v[8]),
        added: c(g[0]),
        modified: c(g[1]),
        deleted: c(g[2]),
        conflict: c(g[3]),
        incoming: c(g[4]),
    }
}

pub fn bold(r: RichText) -> RichText {
    r.variation("wght", 700.0)
}

// ---------- parsing ----------

pub use notes_core::md::live;
#[cfg(test)]
pub use notes_core::md::toggle_task;
use notes_core::md::{Span, footnote_def, footnote_num, inline_note_index, spans, strip_block_id};
pub use notes_core::md::{
    blocks, find_ranges, find_replace, find_step, fold_end, fold_step, foldable, fuzzy, heading,
    is_image, is_media, is_tag_char, section, unfold_over,
};
#[cfg(test)]
pub use notes_core::md::{embeds, wikilinks};

// ---------- source editor highlighting ----------

pub fn highlight(text: &str, size: f32, p: &Pal) -> LayoutJob {
    #[cfg(test)]
    notes_core::test_hooks::bump(&notes_core::test_hooks::HIGHLIGHTS);
    let mut job = LayoutJob::default();
    let base = |color: Color32, s: f32, mono: bool| TextFormat {
        font_id: if mono {
            FontId::monospace(s * 0.88)
        } else {
            FontId::proportional(s)
        },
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
                let len: usize = r[1..]
                    .chars()
                    .take_while(|c| is_tag_char(*c))
                    .map(char::len_utf8)
                    .sum();
                if len > 0 {
                    hit = Some((len + 1, base(p.accent, size, false)));
                }
            } else if i == 0 && (t.starts_with("- ") || t.starts_with("* ") || t.starts_with("> "))
            {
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

/// A picture inside a note, `w` wide (`w` asked for, at most the width there is: `room`) and
/// as tall as that makes it. Its size follows from the width alone, not from the height left:
/// a scroll area leaves none below its first screenful, and an SVG drawn into no height fails
/// to load.
fn picture(uri: String, w: f32, room: f32) -> egui::Image<'static> {
    egui::Image::new(uri).fit_to_exact_size(Vec2::new(w.min(room), f32::INFINITY))
}

/// The room `image` takes in `room` where its size is known (`files::picture_size`, from its
/// file's header): as egui sizes it, its height on the grid egui places things on (a 32nd of
/// a point lower at most), which egui's rounding of places leaves as it is.
fn picture_room(image: &egui::Image, room: Vec2, size: Vec2) -> Vec2 {
    let s = image.calc_size(room, Some(size));
    Vec2::new(s.x, egui::emath::GuiRounding::floor_ui(s.y))
}

/// Draw a picture as `egui::Image` draws itself; but where its size is known (`size`), in the
/// room of that size (`picture_room`): also while egui loads it and knows no size of it yet,
/// so nothing below it moves when it comes (A6). (It is loaded at the size egui asks for: the
/// same in every frame.)
fn draw_picture(ui: &mut egui::Ui, image: egui::Image<'static>, size: Option<Vec2>) {
    let Some(size) = size else {
        ui.add(image);
        return;
    };
    let room = ui.available_size();
    let loaded = image.load_for_size(ui.ctx(), room);
    let (rect, r) = ui.allocate_exact_size(picture_room(&image, room, size), Sense::hover());
    r.widget_info(|| egui::WidgetInfo::new(egui::Role::Image));
    let uri = image.uri().unwrap_or("image");
    match loaded {
        Ok(egui::load::TexturePoll::Ready { texture }) => {
            // (in its own proportions, in its room: a picture replaced by one of another shape
            // whose header was read before egui loaded it is not stretched to that room)
            let t = texture.size;
            let at = egui::Rect::from_min_size(
                rect.min,
                t * (rect.width() / t.x).min(rect.height() / t.y),
            );
            egui::paint_texture_at(ui.painter(), at, image.image_options(), &texture);
        }
        Ok(egui::load::TexturePoll::Pending { .. }) => {
            if ui.visuals().image_loading_spinners {
                egui::Spinner::new().paint_at(ui, rect);
            }
            r.on_hover_text(format!("Loading {uri}…"));
        }
        Err(e) => {
            let says = format!("Failed loading {uri}: {e}");
            let font = egui::TextStyle::Body.resolve(ui.style());
            let color = ui.visuals().error_fg_color;
            ui.painter().with_clip_rect(rect).text(
                rect.left_top(),
                egui::Align2::LEFT_TOP,
                "⚠",
                font,
                color,
            );
            r.on_hover_text(says);
        }
    }
}

/// What the live preview leaves between two blocks that do not touch, in font sizes.
pub(crate) const LIVE_GAP: f32 = 0.55;

/// The room a base embedded from its file takes while the file is read (`files::embedded_text`).
pub(crate) const EMBED_BASE_LOADING_H: f32 = 120.0;
/// The room the preview of a file that is no note takes while the file is read.
const PREVIEW_LOADING_H: f32 = 40.0;

/// Whether `rel` names a note (a Markdown file).
fn is_note(rel: &Path) -> bool {
    rel.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("md"))
}

/// Where a picture that is no file of the vault is loaded from, by the name an embed gives
/// it (`Rx::pictures`).
pub type Pictures<'a> = &'a dyn Fn(&str) -> Option<String>;

/// The texts a vault holds, by vault-relative path (`Rx::texts`): what an embedded note and
/// a hover preview show. Nothing that draws reads a file.
pub trait Texts {
    fn text(&self, rel: &Path) -> Option<&str>;
    /// Which text the note at `rel` holds (`Note::rev`): another number with every text it
    /// takes, an edit not saved yet too.
    fn rev(&self, _: &Path) -> Option<u64> {
        None
    }
}

/// A note as the vault holds it now (with an edit that is not saved yet), an open canvas or
/// base as it was read.
impl Texts for notes_core::vault::Vault {
    fn text(&self, rel: &Path) -> Option<&str> {
        self.note(rel)
            .map(|n| n.text.as_str())
            .or_else(|| self.known().get(rel).map(String::as_str))
    }

    fn rev(&self, rel: &Path) -> Option<u64> {
        self.note(rel).map(|n| n.rev)
    }
}

/// No texts: for what draws Markdown that embeds nothing of a vault.
pub struct NoTexts;

impl Texts for NoTexts {
    fn text(&self, _: &Path) -> Option<&str> {
        None
    }
}

/// What the renderer needs to know about the vault.
#[derive(Clone, Copy)]
pub struct Rx<'a> {
    pub p: &'a Pal,
    pub size: f32,
    pub vault: &'a Path,
    /// link target -> vault-relative path of a note or attachment
    pub resolve: &'a dyn Fn(&str) -> Option<PathBuf>,
    /// vault-relative path -> the text the vault holds of it
    pub texts: &'a dyn Texts,
    pub depth: u8,
    /// draws a base (YAML text, view name) inside a note
    pub base: Option<DrawBase<'a>>,
    /// every line of the note (footnotes, folding); empty outside notes
    pub lines: &'a [&'a str],
    /// for each of `lines`, how many lines above it are the same (`same_lines`; empty: none
    /// counted): which of a note's identical embeds a block is (`own_content`)
    pub same: &'a [u32],
    /// folded heading / list lines
    pub folded: &'a [usize],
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
    pub fn new(
        p: &'a Pal,
        size: f32,
        vault: &'a Path,
        resolve: &'a dyn Fn(&str) -> Option<PathBuf>,
        texts: &'a dyn Texts,
    ) -> Self {
        Rx {
            p,
            size,
            vault,
            resolve,
            texts,
            depth: 0,
            base: None,
            lines: &[],
            same: &[],
            folded: &[],
            pictures: None,
            local: None,
        }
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

pub(crate) fn find_q() -> String {
    FIND.with(|f| f.borrow().to_lowercase())
}

pub(crate) const FIND_BG: Color32 = Color32::from_rgba_premultiplied(120, 100, 0, 120);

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
            out.push(egui::text::LayoutSection {
                leading_space,
                byte_range: egui::text::ByteIndex(w[0])..egui::text::ByteIndex(w[1]),
                format: f,
            });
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
        ui.add(picture(
            file_uri(&rx.vault.join(&rel)),
            380.0,
            ui.available_width(),
        ));
        return;
    }
    // A note as the vault holds it; another file (a CSV, a base) as the vault holds it where
    // a tab has it open, else as its file holds it, read on a thread of its own and kept
    // until it changes (`files::embedded_text`), drawn as Markdown. What is no text shows the
    // name alone.
    let held = rx.texts.text(&rel);
    let text: std::borrow::Cow<str> = match held {
        Some(t) => t.into(),
        None if is_note(&rel) => "".into(),
        None => match crate::files::embedded_text(ui.ctx(), &rx.vault.join(&rel)) {
            Some(read) => read.unwrap_or_default().into(),
            None => {
                ui.label(bold(
                    RichText::new(rel.file_stem().unwrap_or_default().to_string_lossy()).size(15.0),
                ));
                crate::loads::loading(ui, PREVIEW_LOADING_H, rx.p);
                return;
            }
        },
    };
    let ls: Vec<&str> = text.split('\n').collect();
    let body = crate::props::parse(&text)
        .map_or(0, |(_, s)| s)
        .min(ls.len());
    let (s, e) = if frag.is_empty() {
        None
    } else {
        section(&ls, frag)
    }
    .unwrap_or((body, ls.len()));
    ui.set_max_width(420.0);
    ui.label(bold(
        RichText::new(rel.file_stem().unwrap_or_default().to_string_lossy()).size(15.0),
    ));
    let sub = Rx {
        depth: 2,
        size: 13.5,
        lines: &ls,
        same: &[],
        folded: &[],
        ..*rx
    };
    egui::ScrollArea::vertical()
        .max_height(320.0)
        .show(ui, |ui| {
            render(ui, &ls[s..e.min(s + 40)], s, &sub, &mut vec![]);
        });
}

// ---------- where a click on drawn text is in its Markdown ----------

/// A piece of text as it was drawn, the characters `chars` of a galley (as egui counts them,
/// `glyphs_of`), and the Markdown it shows (`live::Piece`).
pub struct Hit {
    pos: egui::Pos2,
    galley: Arc<egui::Galley>,
    chars: Range<usize>,
    piece: live::Piece,
}

thread_local! {
    static HITS: std::cell::RefCell<Option<Vec<Hit>>> = const { std::cell::RefCell::new(None) };
}

/// Note the text drawn from now on (`on`) or stop doing so; returns what was noted so far.
pub fn record_hits(on: bool) -> Vec<Hit> {
    HITS.with(|h| h.replace(on.then(Vec::new)).unwrap_or_default())
}

fn recording() -> bool {
    HITS.with(|h| h.borrow().is_some())
}

fn note_hit(hit: Hit) {
    HITS.with(|h| {
        if let Some(h) = h.borrow_mut().as_mut() {
            h.push(hit);
        }
    });
}

fn hit_count() -> usize {
    HITS.with(|h| h.borrow().as_ref().map_or(0, Vec::len))
}

/// The pieces noted since there were `from` of them were drawn from `copy`, a copy of the
/// Markdown at `src`: they show that Markdown.
fn rebase_hits(from: usize, copy: &str, src: &str) {
    HITS.with(|h| {
        h.borrow_mut()
            .iter_mut()
            .flatten()
            .skip(from)
            .for_each(|hit| hit.piece.rebase(copy, src))
    });
}

/// The character of `block` (a piece of the note's text) that the drawn text nearest to
/// `at` shows; none where nothing that was drawn shows text of the block.
pub fn hit_at(hits: &[Hit], at: egui::Pos2, block: &str) -> Option<usize> {
    // the row first (pieces of one row differ a little in height), then the place along it
    let dist = |h: &Hit| {
        let rows = rows_of(&h.galley, &h.chars).into_iter().map(|(.., r)| {
            let r = r.translate(h.pos.to_vec2());
            let dy = (at.y - at.y.clamp(r.top(), r.bottom())).abs();
            (
                if dy < 4.0 { 0.0 } else { dy },
                (at.x - at.x.clamp(r.left(), r.right())).abs(),
            )
        });
        rows.fold(
            (f32::INFINITY, f32::INFINITY),
            |a, b| if b < a { b } else { a },
        )
    };
    let h = hits
        .iter()
        .filter(|h| h.piece.offset(block).is_some())
        .min_by(|a, b| {
            dist(a)
                .partial_cmp(&dist(b))
                .unwrap_or(std::cmp::Ordering::Equal)
        })?;
    // (beside the piece: its nearer end)
    let c = h.galley.cursor_from_pos(at - h.pos).index.0;
    h.piece
        .cursor(block, c.clamp(h.chars.start, h.chars.end) - h.chars.start)
}

/// Where the characters `chars` of `galley` are, row by row (relative to the galley): the
/// row, its glyphs that they are, and the rectangle from the left of the first to the right
/// of the last, as high as the row. An empty row among them, and no characters, stand where
/// they are, as wide as nothing.
fn rows_of(galley: &egui::Galley, chars: &Range<usize>) -> Vec<(usize, Range<usize>, egui::Rect)> {
    let mut out = vec![];
    let mut first = 0;
    for (i, row) in galley.rows.iter().enumerate() {
        let n = row.glyphs.len();
        let (a, b) = (
            chars.start.clamp(first, first + n) - first,
            chars.end.clamp(first, first + n) - first,
        );
        let empty_row = n == 0 && chars.contains(&first);
        let here = chars.is_empty() && out.is_empty() && (first..=first + n).contains(&chars.start);
        if a < b || empty_row || here {
            let left = row.glyphs.get(a).map_or(row.size.x, |g| g.pos.x);
            let right = row.glyphs[..b]
                .last()
                .filter(|_| b > a)
                .map_or(left, |g| g.pos.x + g.advance_width);
            let rect = egui::Rect::from_x_y_ranges(left..=right, 0.0..=row.size.y);
            out.push((i, a..b, rect.translate(row.pos.to_vec2())));
        }
        first += row.char_count_including_newline().0;
    }
    out
}

/// A line below what is painted of the characters `rows` (`rows_of`) of a galley at `pos`, on
/// each row, as egui underlines a text of its own; `bg`: how far their background reaches.
fn underline(
    ui: &egui::Ui,
    pos: egui::Pos2,
    galley: &egui::Galley,
    rows: &[(usize, Range<usize>, egui::Rect)],
    bg: Option<f32>,
    stroke: Stroke,
) {
    for (i, glyphs, _) in rows {
        let row = &galley.rows[*i];
        let ink = row.glyphs[glyphs.clone()]
            .iter()
            .flat_map(|g| {
                let quad = (!g.uv_rect.is_nothing())
                    .then(|| egui::Rect::from_min_size(g.pos + g.uv_rect.offset, g.uv_rect.size));
                quad.into_iter()
                    .chain(bg.map(|e| g.logical_rect().expand(e)))
            })
            .reduce(|a, b| a.union(b));
        if let Some(ink) = ink {
            let ink = ink.translate(pos.to_vec2() + row.pos.to_vec2());
            ui.painter()
                .line_segment([ink.left_bottom(), ink.right_bottom()], stroke);
        }
    }
}

/// Where each section of `galley` is among its glyphs, which egui counts as its characters
/// (`CCursor`). That is where its characters are, but in a run of right-to-left text, for
/// which egui 0.37 lays out a glyph of no width more for each character but one: there the
/// glyphs of each section are counted by laying it out alone, as each is shaped alone.
fn glyphs_of(ui: &egui::Ui, galley: &egui::Galley) -> Vec<Range<usize>> {
    let count = |g: &egui::Galley| -> usize {
        (g.rows.iter())
            .map(|r| r.char_count_including_newline().0)
            .sum()
    };
    let job = &galley.job;
    let even = count(galley) == job.text.chars().count();
    let mut at = 0;
    (job.sections.iter())
        .map(|s| {
            let text = &job.text[s.byte_range.start.0..s.byte_range.end.0];
            let n = if even {
                text.chars().count()
            } else {
                let alone = LayoutJob::single_section(text.to_string(), s.format.clone());
                count(&ui.fonts_mut(|f| f.layout_job(alone)))
            };
            at += n;
            at - n..at
        })
        .collect()
}

/// A label of a code block that shows the Markdown `piece`, noted as such while hits are
/// recorded.
fn lbl_at(ui: &mut egui::Ui, label: egui::Label, piece: live::Piece) -> egui::Response {
    if !recording() {
        return ui.add(label);
    }
    // (as `Label::ui` draws one that is not selectable, which no text is while a block opens)
    let (pos, galley, r) = label.layout_in_ui(ui);
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, ui.is_enabled(), galley.text()));
    if ui.is_rect_visible(r.rect) {
        ui.painter().add(egui::epaint::TextShape::new(
            pos,
            galley.clone(),
            ui.visuals().text_color(),
        ));
    }
    let chars = 0..galley.text().chars().count();
    note_hit(Hit {
        pos,
        galley,
        chars,
        piece,
    });
    r
}

/// What a part of a paragraph does when it is pointed at (`Para`).
enum Does {
    /// nothing: text, emphasis, code, math
    Nothing,
    /// a footnote's mark: shows the footnote's text
    Foot(Option<String>),
    /// a wiki link: its target, the colour it is drawn in
    Wiki(String, Color32),
    /// a Markdown link to a file of the vault: the wiki link it means, its address
    Local(String, String),
    /// a web link opened in the app
    Web(String),
    /// a web link opened in the browser, as `egui::Hyperlink` does
    Browser(String),
    Tag(String),
}

/// A part of a paragraph: what was a label of its own before PERFPLAN step 3.1.
struct Part {
    /// its characters in the paragraph's text
    chars: Range<usize>,
    /// the Markdown it shows
    src: live::Piece,
    does: Does,
    /// how far its background reaches past its text, where it has one
    bg: Option<f32>,
}

/// A paragraph of inline Markdown laid out as one text (`para`): the job, and its parts.
pub(crate) struct Para {
    pub(crate) job: LayoutJob,
    parts: Vec<Part>,
}

/// The inline Markdown `s` as one text that wraps at `width`, a section for each of its spans
/// and each find match, as `inline_styled` draws it in a row of a wrapping layout: what
/// is drawn, and what is measured, without a `Ui`. `strong` draws it bold, `done` struck
/// through and muted (checked tasks).
pub(crate) fn para(
    s: &str,
    size: f32,
    strong: bool,
    done: bool,
    rx: &Rx,
    style: &egui::Style,
    width: f32,
) -> Para {
    let p = rx.p;
    let s = strip_block_id(s);
    let q = find_q();
    // (a row of a wrapping layout centres what is in it)
    let valign = style.override_text_valign.unwrap_or(Align::Center);
    let (mut job, mut parts) = (LayoutJob::default(), Vec::<Part>::new());
    let mut add = |rich: RichText, src: &str, does: Does| {
        let start = parts.last().map_or(0, |p| p.chars.end);
        let chars = start..start + rich.text().chars().count();
        let (sections, from) = (job.sections.len(), job.text.len());
        rich.append_to(&mut job, style, egui::FontSelection::Default, valign);
        // (a section of its own, also where it looks as the one before: `glyphs_of`)
        if job.sections.len() == sections
            && let Some(last) = job.sections.last_mut()
        {
            let mut own = last.clone();
            last.byte_range.end = egui::text::ByteIndex(from);
            own.byte_range.start = egui::text::ByteIndex(from);
            job.sections.push(own);
        }
        let bg = (job.sections.last())
            .filter(|s| s.format.background != Color32::TRANSPARENT)
            .map(|s| s.format.expand_bg);
        parts.push(Part {
            chars,
            src: live::Piece::of(src),
            does,
            bg,
        });
    };
    // where the Markdown of the span before ends in `s`
    let mut at = 0;
    for sp in spans(s) {
        let own = match &sp {
            Span::Text(t)
            | Span::Bold(t)
            | Span::Italic(t)
            | Span::Code(t)
            | Span::Strike(t)
            | Span::Mark(t)
            | Span::Tag(t)
            | Span::Math(t)
            | Span::Url(t, _) => Some(*t),
            _ => None,
        };
        let before = at;
        if let Some(t) = own.filter(|t| !t.is_empty()) {
            at = t.as_ptr() as usize + t.len() - s.as_ptr() as usize;
        }
        let rt = |t: &str| {
            let r = RichText::new(t).size(size).line_height(Some(size * 1.5));
            let r = if done {
                r.strikethrough().color(p.muted)
            } else {
                r
            };
            if strong { bold(r) } else { r }
        };
        match sp {
            Span::Text(t) => {
                let mut at = 0;
                for (a, b) in find_ranges(t, &q) {
                    add(rt(&t[at..a]), &t[at..a], Does::Nothing);
                    add(
                        rt(&t[a..b]).background_color(FIND_BG),
                        &t[a..b],
                        Does::Nothing,
                    );
                    at = b;
                }
                add(rt(&t[at..]), &t[at..], Does::Nothing);
            }
            Span::Bold(t) => add(bold(rt(t)), t, Does::Nothing),
            Span::Italic(t) => add(rt(t).italics(), t, Does::Nothing),
            Span::Strike(t) => add(rt(t).strikethrough().color(p.muted), t, Does::Nothing),
            Span::Mark(t) => add(
                rt(t).background_color(Color32::from_rgba_unmultiplied(255, 208, 0, 70)),
                t,
                Does::Nothing,
            ),
            Span::Code(t) => add(
                RichText::new(t)
                    .monospace()
                    .size(size * 0.88)
                    .background_color(p.code_bg),
                t,
                Does::Nothing,
            ),
            Span::Math(t) => add(rt(&crate::mathtext::to_text(t)).italics(), t, Does::Nothing),
            Span::Foot(id) => {
                let (n, body) = match id.strip_prefix('\u{1}') {
                    Some(txt) => (
                        footnote_num(rx.lines, &format!("^{}", inline_note_index(rx.lines, txt))),
                        Some(txt.to_string()),
                    ),
                    None => (
                        footnote_num(rx.lines, &id),
                        footnote_def(rx.lines, &id).map(String::from),
                    ),
                };
                let label = if n > 0 {
                    n.to_string()
                } else {
                    id.trim_start_matches('\u{1}').chars().take(3).collect()
                };
                add(
                    RichText::new(format!("[{label}]"))
                        .size(size * 0.7)
                        .raised()
                        .color(p.accent),
                    &s[before..before],
                    Does::Foot(body),
                );
            }
            Span::Wiki(t, l) => {
                let file = t.split('#').next().unwrap_or("");
                let exists = file.is_empty() || (rx.resolve)(file).is_some();
                let color = if exists {
                    p.accent
                } else {
                    p.accent.gamma_multiply(0.55)
                };
                // (the label is written in the link, but for one like `Note > Heading`)
                let src = s[before..]
                    .find(l.as_str())
                    .map_or(&s[before..before], |i| &s[before + i..before + i + l.len()]);
                at = before + (src.as_ptr() as usize - s[before..].as_ptr() as usize) + src.len();
                add(rt(&l).color(color), src, Does::Wiki(t, color));
            }
            Span::Url(l, u) => match rx.local.and_then(|(from, link)| link(from, u)) {
                // a file of the vault: followed as a wiki link is
                Some(t) => add(rt(l).color(p.accent), l, Does::Local(t, u.to_string())),
                None if WEB_LINKS.with(|w| w.get()) && u.starts_with("http") => add(
                    rt(l).color(p.accent).underline(),
                    l,
                    Does::Web(u.to_string()),
                ),
                None => add(rt(l).color(p.accent), l, Does::Browser(u.to_string())),
            },
            Span::Tag(t) => add(
                rt(t)
                    .color(p.accent)
                    .background_color(p.accent.gamma_multiply(0.15)),
                t,
                Does::Tag(t.to_string()),
            ),
        }
    }
    // (as a label in a row of a wrapping layout is laid out: its first row as high as the row)
    job.wrap.max_width = width;
    job.first_row_min_height = style.spacing.interact_size.y;
    job.halign = Align::LEFT;
    job.justify = false;
    Para { job, parts }
}

pub fn inline(ui: &mut egui::Ui, s: &str, size: f32, strong: bool, rx: &Rx, out: &mut Vec<Click>) {
    inline_styled(ui, s, size, strong, false, rx, out);
}

/// Inline Markdown that wraps at the available width, laid out and painted as one text
/// (`para`); `done` draws it struck through and muted (checked tasks). What its links,
/// tags and footnotes do is found by where they are in it: each is a widget of its own
/// there, as each was a label, so the tab key reaches the links.
pub fn inline_styled(
    ui: &mut egui::Ui,
    s: &str,
    size: f32,
    strong: bool,
    done: bool,
    rx: &Rx,
    out: &mut Vec<Click>,
) {
    ui.horizontal_wrapped(|ui| {
        let Para { job, parts } = para(s, size, strong, done, rx, ui.style(), ui.available_width());
        // (no spans, no text: nothing, as there was no label)
        if parts.is_empty() {
            return;
        }
        let (pos, galley, whole) = egui::Label::new(job).layout_in_ui(ui);
        whole.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Label, ui.is_enabled(), galley.text())
        });
        let recording = recording();
        // (as `Label::ui` draws it; not selectable while a block opens)
        if ui.is_rect_visible(whole.rect) {
            let color = ui.visuals().text_color();
            let line = if whole.has_focus() || whole.highlighted() {
                Stroke::new(1.0, color)
            } else {
                Stroke::NONE
            };
            if ui.style().interaction.selectable_labels && !recording {
                egui::text_selection::LabelSelectionState::label_text_selection(
                    ui,
                    &whole,
                    pos,
                    galley.clone(),
                    color,
                    line,
                );
            } else {
                ui.painter().add(
                    egui::epaint::TextShape::new(pos, galley.clone(), color).with_underline(line),
                );
            }
        }
        let glyphs = glyphs_of(ui, &galley);
        for (k, (part, glyphs)) in parts.into_iter().zip(glyphs).enumerate() {
            // (a web link for the browser is no place in the Markdown, as its label was not)
            if recording && !matches!(part.does, Does::Browser(_)) {
                note_hit(Hit {
                    pos,
                    galley: galley.clone(),
                    chars: glyphs.clone(),
                    piece: part.src,
                });
            }
            let sense = match part.does {
                Does::Nothing => continue,
                Does::Foot(_) => Sense::hover(),
                _ => Sense::click(),
            };
            // a widget on each row it is on, as a label that wraps has; its first row is the
            // same widget wherever the part wraps to
            let rows = rows_of(&galley, &glyphs);
            let Some(r) = (rows.iter().enumerate())
                .map(|(j, (.., rect))| {
                    ui.interact(rect.translate(pos.to_vec2()), whole.id.with((k, j)), sense)
                })
                .reduce(|a, b| a | b)
            else {
                continue;
            };
            let role = match part.does {
                Does::Browser(_) => egui::Role::Link,
                _ => egui::Role::Label,
            };
            r.widget_info(|| {
                let text: String = (galley.text().chars())
                    .skip(part.chars.start)
                    .take(part.chars.len())
                    .collect();
                egui::WidgetInfo::labeled(role, ui.is_enabled(), text)
            });
            // a focused link is underlined, as a label that is
            let focused = r.has_focus() || r.highlighted();
            if focused && !recording && !matches!(part.does, Does::Browser(_) | Does::Foot(_)) {
                let color = ui.style().interact(&r).text_color();
                underline(ui, pos, &galley, &rows, part.bg, Stroke::new(1.0, color));
            }
            match part.does {
                Does::Nothing => {}
                Does::Foot(body) => {
                    if let Some(b) = body {
                        r.on_hover_ui(|ui| {
                            ui.set_max_width(360.0);
                            inline(ui, &b, 14.0, false, rx, &mut vec![]);
                        });
                    }
                }
                Does::Wiki(t, color) => {
                    let r = r.on_hover_cursor(egui::CursorIcon::PointingHand);
                    if r.hovered() {
                        ui.painter().hline(
                            r.rect.x_range(),
                            r.rect.bottom() - 2.0,
                            Stroke::new(1.0, color),
                        );
                    }
                    if r.clicked() {
                        out.push(Click::Link(t.clone()));
                    }
                    // page preview on hover
                    let file = t.split('#').next().unwrap_or("");
                    if rx.depth < 2 && !file.is_empty() {
                        r.on_hover_ui(|ui| preview(ui, &t, rx));
                    }
                }
                Does::Local(t, u) => {
                    let r = r.on_hover_text(u);
                    if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        out.push(Click::Link(t));
                    }
                }
                Does::Web(u) => {
                    let r = r.on_hover_text(&u);
                    if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        out.push(Click::Url(u));
                    }
                }
                Does::Browser(u) => {
                    if r.hovered() || r.has_focus() {
                        let width = ui.style().interact(&r).fg_stroke.width;
                        let line = Stroke::new(width, ui.visuals().hyperlink_color);
                        underline(ui, pos, &galley, &rows, part.bg, line);
                    }
                    let r = r.on_hover_cursor(egui::CursorIcon::PointingHand);
                    let new_tab = r.clicked_with_open_in_background();
                    if new_tab || r.clicked() {
                        ui.open_url(egui::OpenUrl {
                            url: u.clone(),
                            new_tab,
                        });
                    }
                    if ui.style().url_in_tooltip {
                        r.on_hover_text(u);
                    }
                }
                Does::Tag(t) => {
                    if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        out.push(Click::Tag(t));
                    }
                }
            }
        }
    });
}

/// Fold arrow left of a heading or list item; shown on hover or while folded.
fn fold_arrow(
    ui: &mut egui::Ui,
    row: egui::Rect,
    line: usize,
    folded: bool,
    rx: &Rx,
    out: &mut Vec<Click>,
) {
    let first_line_h = if heading(rx.lines.get(line).unwrap_or(&"")).is_some() {
        row.height().min(rx.size * 2.6)
    } else {
        rx.size * 1.5
    };
    let r = egui::Rect::from_center_size(
        egui::pos2(row.left() - 14.0, row.top() + first_line_h / 2.0),
        Vec2::splat(16.0),
    );
    let resp = ui.interact(
        r,
        ui.scope_id().with(("fold", line, rx.depth)),
        Sense::click(),
    );
    let zone = egui::Rect::from_min_max(egui::pos2(row.left() - 26.0, row.top()), row.max);
    if folded || resp.hovered() || ui.rect_contains_pointer(zone) {
        crate::icons::draw(
            ui.painter(),
            r,
            if folded { "chev-right" } else { "chev-down" },
            if resp.hovered() {
                rx.p.text
            } else {
                rx.p.faint
            },
        );
    }
    if resp.clicked() {
        out.push(Click::Fold(line));
    }
}

/// Width of one list nesting level.
const LIST_STEP: f32 = 26.0;

/// How far in from the left a list item's own mark begins: its level's indent, and a little
/// more for a bullet or a number.
fn item_indent(level: usize, marker: &Marker) -> f32 {
    level as f32 * LIST_STEP
        + match marker {
            Marker::Task(_) => 0.0,
            Marker::Bullet => 8.0,
            Marker::Ordered(_) => 4.0,
        }
}

/// The room of a list item's bullet, or of its number (a task's box is egui's checkbox).
fn mark_room(marker: &Marker, size: f32) -> Vec2 {
    let w = if matches!(marker, Marker::Bullet) {
        14.0 * size / 16.0
    } else {
        20.0
    };
    Vec2::new(w, size * 1.5)
}

/// The room of a task's box, egui's checkbox, as large as the text of `size` (as egui draws
/// it at 16) and as high as its first row; `spacing` made to draw it so.
fn task_room(spacing: &mut egui::style::Spacing, size: f32) -> Vec2 {
    let k = size / 16.0;
    spacing.icon_width *= k;
    spacing.icon_width_inner *= k;
    spacing.interact_size.y *= k;
    Vec2::new(spacing.interact_size.y, size * 1.5)
}

/// The room between the columns, and between the rows, of a table.
const TABLE_GAP: Vec2 = Vec2::new(18.0, 8.0);

/// How wide each of the `cols` columns of a table is in `room`: an even share within bounds,
/// on egui's grid (to which egui takes the edges of a cell, and so the width it wraps at). Its
/// cells wrap at that width (a wider table is scrolled sideways).
fn column_width(room: f32, cols: usize) -> f32 {
    let cols = cols.max(1) as f32;
    egui::emath::GuiRounding::floor_ui(((room - TABLE_GAP.x * cols) / cols).clamp(60.0, 240.0))
}

/// The room of the name of a property, before its value.
const PROP_KEY: Vec2 = Vec2::new(140.0, 20.0);

/// The frames blocks are drawn in (`frame`).
#[derive(Clone, Copy)]
enum Boxed {
    Props,
    Base,
    Chart,
    Code,
    Table,
    Callout,
    Quote,
    Note,
}

/// The frame of a block: one for drawing and measuring it (`measure` takes its margins).
fn frame(of: Boxed, p: &Pal) -> egui::Frame {
    let lined = |corner: f32, margin: f32| {
        egui::Frame::new()
            .stroke(Stroke::new(1.0, p.border))
            .corner_radius(corner)
            .inner_margin(margin)
    };
    match of {
        Boxed::Props | Boxed::Chart => lined(6.0, 10.0),
        Boxed::Base => lined(8.0, 10.0),
        Boxed::Table => lined(4.0, 8.0),
        Boxed::Code => egui::Frame::new()
            .fill(p.code_bg)
            .corner_radius(4.0)
            .inner_margin(12.0),
        Boxed::Callout => egui::Frame::new()
            .fill(p.accent.gamma_multiply(0.12))
            .corner_radius(4.0)
            .inner_margin(12.0),
        Boxed::Quote => egui::Frame::new().inner_margin(egui::Margin {
            left: 16,
            right: 4,
            top: 2,
            bottom: 2,
        }),
        Boxed::Note => egui::Frame::new().inner_margin(egui::Margin {
            left: 16,
            right: 0,
            top: 4,
            bottom: 4,
        }),
    }
}

/// The room left above and below a block of this kind (none where 0).
fn gaps(kind: &Kind, size: f32) -> (f32, f32) {
    match kind {
        Kind::FrontMatter(_) => (0.0, 8.0),
        Kind::Base(_)
        | Kind::Mermaid(_)
        | Kind::Code { .. }
        | Kind::Table(_)
        | Kind::Callout { .. } => (0.0, 4.0),
        Kind::Math(_) => (4.0, 4.0),
        Kind::Heading { .. } => (size * 0.5, 0.0),
        Kind::Rule => (8.0, 8.0),
        Kind::Blank => (size * 0.6, 0.0),
        _ => (0.0, 0.0),
    }
}

/// `Ui::add_space`, where there is room to leave (an `add_space(0)` would still take in the
/// spacing after the widget before it).
fn gap(ui: &mut egui::Ui, room: f32) {
    if room > 0.0 {
        ui.add_space(room);
    }
}

// The texts of the blocks that are labels of their own, for drawing and measuring.

fn props_title(size: f32, p: &Pal) -> RichText {
    RichText::new(crate::i18n::tr("Properties"))
        .size(size * 0.8)
        .color(p.muted)
}

fn prop_key(k: &str, size: f32, p: &Pal) -> RichText {
    RichText::new(k).size(size * 0.85).color(p.muted)
}

fn prop_value(v: &str, size: f32) -> RichText {
    RichText::new(v).size(size * 0.85)
}

fn lang_text(lang: &str, size: f32, p: &Pal) -> RichText {
    RichText::new(lang).size(size * 0.7).color(p.faint)
}

fn code_text(code: String, size: f32) -> RichText {
    RichText::new(code).monospace().size(size * 0.88)
}

fn math_text(src: &str, size: f32) -> RichText {
    RichText::new(crate::mathtext::to_text(src))
        .size(size * 1.15)
        .italics()
}

/// The number before a footnote's text.
fn foot_number(id: &str, rx: &Rx) -> RichText {
    let n = footnote_num(rx.lines, id);
    RichText::new(format!(
        "{}.",
        if n > 0 { n.to_string() } else { id.to_string() }
    ))
    .size(rx.size * 0.85)
    .color(rx.p.muted)
}

fn missing(name: &str, size: f32, p: &Pal) -> RichText {
    RichText::new(format!("“{name}” could not be found."))
        .size(size * 0.9)
        .color(p.muted)
        .italics()
}

/// The title of an embedded note (`frag`: the part of it embedded).
fn note_title(rel: &Path, frag: Option<&str>, size: f32, p: &Pal) -> RichText {
    let name = rel
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let title = match frag {
        Some(f) => format!("{name} > {}", f.trim_start_matches('^')),
        None => name,
    };
    bold(RichText::new(title).size(size * 1.1).color(p.accent))
}

fn callout_title(title: &str, size: f32, p: &Pal) -> RichText {
    bold(RichText::new(title).size(size).color(p.accent))
}

fn number(n: &str, size: f32, p: &Pal) -> RichText {
    RichText::new(n).size(size).color(p.muted)
}

/// For each of `lines`, how many lines above it are the same (`Rx::same`): counted once per
/// note, not for each embed.
pub(crate) fn same_lines(lines: &[&str]) -> Vec<u32> {
    let mut seen: HashMap<&str, u32> = HashMap::new();
    (lines.iter())
        .map(|l| {
            let n = seen.entry(l).or_default();
            *n += 1;
            *n - 1
        })
        .collect()
}

/// What a block embeds that is drawn by what draws such a file (a base, a sound, a PDF, a
/// workbook, a document, a text file): its content is not measured but drawn, and the room
/// it took is kept by this key (`measure::drawn`). None: the block is measured as it is.
/// (The key holds which of the blocks begun by the same line in the note it is: the same embed
/// twice keeps a room for each, as lines are typed above them too.)
fn own_content(b: &notes_core::md::doc::Block, rx: &Rx) -> Option<String> {
    let key = match &b.kind {
        Kind::Base(yaml) if rx.base.is_some() => format!("\u{1}{yaml}"),
        Kind::Embed { target, file, .. } => {
            let drawn = if file.to_lowercase().ends_with(".base") {
                (rx.resolve)(file).is_some() && rx.base.is_some()
            } else if rx.pictures.and_then(|f| f(file)).is_some() {
                false
            } else {
                let rel = (rx.resolve)(file)?;
                let name = rel.to_string_lossy();
                !is_image(&name)
                    && (is_media(&name)
                        || notes_core::content::kind_of(&rel) == notes_core::content::Kind::Sheets
                        || notes_core::content::is_document(&rel)
                        || notes_core::content::text_lang(&rel).is_some())
            };
            if !drawn {
                return None;
            }
            target.clone()
        }
        _ => return None,
    };
    let nth = rx.same.get(b.line).copied().unwrap_or(0);
    Some(format!("{key}\n{nth}"))
}

/// Thin vertical lines below the bullets of the parent levels, so nested items show
/// where they belong. Drawn per row; consecutive rows join into one line.
fn indent_guides(ui: &egui::Ui, row: egui::Rect, level: usize, p: &Pal) {
    let gap = ui.spacing().item_spacing.y;
    for k in 0..level {
        let x = (row.left() + k as f32 * LIST_STEP + 11.0).round() + 0.5;
        ui.painter().vline(
            x,
            (row.top() - gap)..=row.bottom(),
            Stroke::new(1.0, p.border),
        );
    }
}

/// The blocks of `lines` (the first is line `first` of the note) that are drawn: those a
/// fold of `rx` does not hide (`rx.folded`, a heading or a list item).
pub(crate) fn unfolded<'a>(lines: &[&'a str], first: usize, rx: &Rx) -> Vec<Block<'a>> {
    let mut hidden_to = 0;
    let mut shown = vec![];
    for b in notes_core::md::doc::parse(lines, first) {
        if b.line < hidden_to {
            continue;
        }
        let folds = matches!(b.kind, Kind::Heading { .. } | Kind::Item { .. });
        if folds && rx.folded.contains(&b.line) && !rx.lines.is_empty() {
            hidden_to = fold_end(rx.lines, b.line);
        }
        shown.push(b);
    }
    shown
}

/// Render `lines`; the first one has index `first` in the note. The blocks are the core's
/// (`notes_core::md::doc::parse`), as the terminal's reading view draws them too, each by
/// `draw_block`; what a fold hides is not drawn (`unfolded`). Each block keeps to the room
/// `measure` gives it (checked as it is drawn, in a debug build, `measure::check`). Returns
/// what the blocks drew reaches over, wider than the column where one drew wider: where it
/// answers a click.
pub fn render(
    ui: &mut egui::Ui,
    lines: &[&str],
    first: usize,
    rx: &Rx,
    out: &mut Vec<Click>,
) -> egui::Rect {
    let blocks = unfolded(lines, first, rx);
    // how high each block drawn was drawn, in this room (checked in a debug build only)
    let (mut heights, room) = (vec![], cfg!(debug_assertions).then(|| block_room(ui)));
    // what the blocks drew reaches over
    let mut drew = egui::Rect::NOTHING;
    for (n, b) in blocks.iter().enumerate() {
        let next = blocks.get(n + 1).map(|b| b.line);
        let (rect, h) = draw_block(ui, (b, next), (lines, first), rx, out);
        drew |= rect;
        heights.push((b, h));
    }
    if let Some(room) = room {
        measure::check(ui, (lines, first), rx, room, &heights);
    }
    drew
}

/// Draw the block `b` of `lines` (the first is line `first` of the note; `next`: the line the
/// block after it begins at) at the cursor of `ui`: what it drew reaches over, and how high it
/// was drawn (`measure::drawn`, which keeps the room of a block with content of its own).
pub(crate) fn draw_block(
    ui: &mut egui::Ui,
    (b, next): (&Block, Option<usize>),
    (lines, first): (&[&str], usize),
    rx: &Rx,
    out: &mut Vec<Click>,
) -> (egui::Rect, f32) {
    let (p, size) = (rx.p, rx.size);
    // code in its box; `src`: where it is written in the note (none: not as it is shown)
    let code_box = |ui: &mut egui::Ui, lang: &str, code: String, src: Option<live::Piece>| {
        frame(Boxed::Code, p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            if !lang.is_empty() {
                // (the code at the box's width, whatever its language's name drew wider)
                unwidened(ui, |ui| ui.label(lang_text(lang, size, p)));
            }
            let label = egui::Label::new(code_text(code, size));
            match src {
                Some(piece) => drop(lbl_at(ui, label, piece)),
                None => drop(ui.add(label)),
            }
        });
    };
    let li = b.line;
    #[cfg(test)]
    if rx.depth == 0 {
        notes_core::test_hooks::bump(&notes_core::test_hooks::BLOCKS_DRAWN);
    }
    let top = ui.cursor().top();
    let folded = rx.folded.contains(&li);
    let foldable = rx.depth == 0 && !rx.lines.is_empty() && fold_end(rx.lines, li) > li + 1;
    let fold = |ui: &mut egui::Ui, row: egui::Rect, out: &mut Vec<Click>| {
        if foldable {
            fold_arrow(ui, row, li, folded, rx, out);
        }
    };
    let (above, below) = gaps(&b.kind, size);
    // (what it draws wider than the column, a row of controls or a long name, does not
    // widen the column for the blocks after it)
    let drew = unwidened(ui, |ui| {
        gap(ui, above);
        match b.kind.clone() {
            Kind::FrontMatter(rows) => {
                // front matter shown as properties
                frame(Boxed::Props, p).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    // (a row wider than the frame, in a narrow column, does not widen it
                    // for the rows after it; nor does the title)
                    unwidened(ui, |ui| ui.label(props_title(size, p)));
                    for (k, v) in rows {
                        unwidened(ui, |ui| {
                            ui.horizontal(|ui| {
                                let key = egui::Label::new(prop_key(&k, size, p));
                                ui.add_sized(PROP_KEY, key);
                                ui.add(egui::Label::new(prop_value(v, size)).wrap());
                            })
                        });
                    }
                });
            }
            Kind::Base(yaml) => match rx.base {
                Some(base) => {
                    frame(Boxed::Base, p).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        base(ui, &yaml, None, out);
                    });
                }
                None => code_box(ui, "base", yaml, None),
            },
            Kind::Mermaid(src) => {
                frame(Boxed::Chart, p).show(ui, |ui| crate::mermaid::draw(ui, &src, p));
            }
            Kind::Code { lang, lines: code } => {
                // (the lines of a note follow each other in its text, a line break between them)
                let src = live::Piece {
                    src: code.first().map_or(0, |l| l.as_ptr() as usize),
                    len: code
                        .iter()
                        .map(|l| l.len() + 1)
                        .sum::<usize>()
                        .saturating_sub(1),
                };
                code_box(ui, lang, code.join("\n"), Some(src));
            }
            Kind::Math(src) => {
                ui.vertical_centered(|ui| ui.label(math_text(&src, size)));
            }
            Kind::Heading { level, text } => {
                let r = ui
                    .scope(|ui| inline(ui, text, size * HSCALE[level], true, rx, out))
                    .response;
                fold(ui, r.rect, out);
            }
            Kind::Rule => {
                ui.separator();
            }
            Kind::Footnote { id, text } => {
                ui.horizontal(|ui| {
                    ui.label(foot_number(id, rx));
                    inline(ui, text, size * 0.85, false, rx, out);
                });
            }
            Kind::Embed {
                target,
                file,
                frag,
                width: w,
            } => {
                // ![[File.base]] or ![[File.base#View]], ![[Note#Heading]], ![[Note#^block]]
                let file_part = file;
                if file_part.to_lowercase().ends_with(".base") {
                    match ((rx.resolve)(&file_part), rx.base) {
                        (Some(rel), Some(b)) => {
                            // as the vault holds it (open in a tab), else as its file holds
                            // it, read on a thread of its own and kept until it changes
                            let abs = rx.vault.join(&rel);
                            let text = match rx.texts.text(&rel) {
                                Some(t) => Some(t.to_string()),
                                None => crate::files::embedded_text(ui.ctx(), &abs)
                                    .map(Option::unwrap_or_default),
                            };
                            frame(Boxed::Base, p).show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                // (while it is read: the room it took when last drawn)
                                match &text {
                                    Some(text) => {
                                        let r = ui.scope(|ui| b(ui, text, frag.as_deref(), out));
                                        crate::files::keep_room(
                                            &abs,
                                            frag.as_deref().unwrap_or(""),
                                            r.response.rect.height(),
                                        );
                                    }
                                    None => crate::loads::loading(
                                        ui,
                                        crate::files::embed_room(
                                            &abs,
                                            frag.as_deref().unwrap_or(""),
                                            EMBED_BASE_LOADING_H,
                                        ),
                                        p,
                                    ),
                                }
                            });
                        }
                        _ => {
                            ui.label(missing(&file_part, size, p));
                        }
                    }
                } else if let Some(uri) = rx.pictures.and_then(|f| f(&file_part)) {
                    let room = ui.available_width();
                    let image = picture(uri, w.unwrap_or(f32::INFINITY), room);
                    ui.add(image.corner_radius(4.0));
                } else {
                    match (rx.resolve)(&file_part) {
                        Some(rel) if is_image(&rel.to_string_lossy()) => {
                            let abs = rx.vault.join(&rel);
                            let size = crate::files::picture_size(ui.ctx(), &abs);
                            if size.is_none() {
                                // (its header is still read: its room is to come)
                                crate::loads::wait();
                            }
                            let size = size.flatten();
                            let room = ui.available_width();
                            let w = w.unwrap_or(f32::INFINITY);
                            let image = picture(file_uri(&abs), w, room);
                            draw_picture(ui, image.corner_radius(4.0), size);
                        }
                        Some(rel) if is_media(&rel.to_string_lossy()) => {
                            crate::media::embed(ui, &rx.vault.join(&rel), p);
                        }
                        Some(rel)
                            if notes_core::content::kind_of(&rel)
                                == notes_core::content::Kind::Sheets =>
                        {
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
                            // the note as the vault holds it: also an edit not saved yet
                            let text = rx.texts.text(&rel).unwrap_or_default();
                            let r = frame(Boxed::Note, p).show(ui, |ui| {
                                // (its blocks at the frame's width, whatever its title
                                // drew wider)
                                let title =
                                    egui::Label::new(note_title(&rel, frag.as_deref(), size, p))
                                        .sense(Sense::click());
                                let mut clicked = false;
                                unwidened(ui, |ui| clicked = ui.add(title).clicked());
                                if clicked {
                                    out.push(Click::Link(target.clone()));
                                }
                                let ls: Vec<&str> = text.split('\n').collect();
                                let (s, e) = embedded_part(text, &ls, frag.as_deref());
                                let sub = Rx {
                                    depth: rx.depth + 1,
                                    lines: &ls,
                                    same: &[],
                                    folded: &[],
                                    local: rx.local.map(|(_, link)| (rel.as_path(), link)),
                                    ..*rx
                                };
                                render(ui, &ls[s..e], s, &sub, &mut vec![]);
                            });
                            let r = r.response.rect;
                            ui.painter().vline(
                                r.left() + 2.0,
                                r.y_range(),
                                Stroke::new(2.0, p.accent),
                            );
                        }
                        _ => {
                            ui.label(missing(&target, size, p));
                        }
                    }
                }
            }
            Kind::Table(rows) => {
                // where each cell is written: looked for in the order the cells come in
                // ponytail: a cell with `\|` is not found as written; a click on it goes by its place on the screen
                let table = &lines[li - first..next.map_or(lines.len(), |n| n - first)];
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
                frame(Boxed::Table, p).show(ui, |ui| {
                    let cols = rows.iter().map(|r| r.len()).max().unwrap_or(1);
                    // (each cell wraps at the width of its column, whatever egui kept of
                    // the widths of the frame before: so it is measured, `measure`)
                    let colw = column_width(ui.available_width(), cols);
                    // (a table wider than the room it has is scrolled sideways in it:
                    // it does not widen what it is in)
                    egui::ScrollArea::horizontal()
                        .id_salt(("table scroll", li))
                        .show(ui, |ui| {
                            egui::Grid::new(("table", li))
                                .spacing(TABLE_GAP)
                                .min_col_width(colw)
                                .max_col_width(colw)
                                .show(ui, |ui| {
                                    for (r, row) in rows.iter().enumerate() {
                                        for c in row {
                                            let drawn = hit_count();
                                            // (a column of its own, from its row's top: in
                                            // the grid's row a cell would be centred in the
                                            // height a cell before it drew, and its text
                                            // pushed down by half of what that is over
                                            // egui's least height)
                                            let cell = egui::UiBuilder::new()
                                                .layout(egui::Layout::top_down(Align::Min));
                                            ui.scope_builder(cell, |ui| {
                                                // (at its column's width, whatever a
                                                // cell above drew wider: the grid
                                                // widens a column to its widest cell)
                                                ui.set_max_width(colw);
                                                // (its first row as high as a line of
                                                // text, also where it is code: as a list
                                                // item's)
                                                ui.spacing_mut().interact_size.y =
                                                    size * 0.95 * 1.5;
                                                inline(ui, c, size * 0.95, r == 0, rx, out)
                                            });
                                            if let Some(w) = written(c) {
                                                rebase_hits(drawn, c, w);
                                            }
                                        }
                                        ui.end_row();
                                    }
                                });
                        });
                });
            }
            Kind::Callout {
                title,
                folded: start_folded,
                body,
                ..
            } => {
                // "[!note]-" starts it folded, "+" open; its line in the folds turns it the other way
                let closed = start_folded != folded;
                frame(Boxed::Callout, p).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    // (each line at the frame's width, whatever one before drew wider)
                    let r = unwidened(ui, |ui| ui.label(callout_title(&title, size, p)));
                    if !body.is_empty() && rx.depth == 0 {
                        let ar = egui::Rect::from_min_size(
                            egui::pos2(r.right() + 6.0, r.center().y - 8.0),
                            Vec2::splat(16.0),
                        );
                        let resp =
                            ui.interact(ar, ui.scope_id().with(("callout", li)), Sense::click());
                        crate::icons::draw(
                            ui.painter(),
                            ar,
                            if closed { "chev-right" } else { "chev-down" },
                            p.accent,
                        );
                        if resp.clicked() {
                            out.push(Click::Fold(li));
                        }
                    }
                    if !closed {
                        for b in body {
                            unwidened(ui, |ui| inline(ui, b, size, false, rx, out));
                        }
                    }
                });
            }
            Kind::Quote(q) => {
                let r = frame(Boxed::Quote, p).show(ui, |ui| {
                    inline(ui, q, size, false, rx, out);
                });
                let r = r.response.rect;
                ui.painter()
                    .vline(r.left() + 2.0, r.y_range(), Stroke::new(2.0, p.accent));
            }
            Kind::Item {
                level,
                marker,
                text,
            } => {
                let indent = item_indent(level, &marker);
                // (a row as `Ui::horizontal` begins one, each in it from its top: centred,
                // the text would be pushed down by half of what its mark is over egui's least
                // height, as its first row is not known yet; the mark is as high as that row,
                // `mark_room`)
                let row = Vec2::new(ui.available_width(), ui.spacing().interact_size.y);
                let top = egui::Layout::left_to_right(Align::Min);
                let r = ui.allocate_ui_with_layout(row, top, |ui| {
                    ui.add_space(indent);
                    match marker {
                        Marker::Task(done) => {
                            let mut c = done;
                            // (as large as the text, centred on its first row: `task_room`)
                            let changed = ui
                                .scope(|ui| {
                                    let room = task_room(ui.spacing_mut(), size);
                                    ui.add_sized(room, egui::Checkbox::without_text(&mut c))
                                })
                                .inner
                                .changed();
                            if changed {
                                out.push(Click::Task(li));
                            }
                        }
                        Marker::Bullet => {
                            let (r, _) =
                                ui.allocate_exact_size(mark_room(&marker, size), Sense::hover());
                            // (as large as the text: 2.5 at 16)
                            let k = size / 16.0;
                            ui.painter().circle_filled(
                                r.left_center() + Vec2::new(3.0 * k, 0.0),
                                2.5 * k,
                                if folded { p.accent } else { p.faint },
                            );
                        }
                        Marker::Ordered(n) => {
                            ui.add_sized(
                                mark_room(&marker, size),
                                egui::Label::new(number(n, size, p)),
                            );
                        }
                    }
                    // (its first row as high as a line of text, also where it begins with
                    // code, whose font is smaller: the row of a wrapping layout begins as high
                    // as egui's least height, and a label's first row is as high as that)
                    ui.spacing_mut().interact_size.y = size * 1.5;
                    let done = matches!(marker, Marker::Task(true));
                    inline_styled(ui, text, size, false, done, rx, out);
                });
                indent_guides(ui, r.response.rect, level, p);
                fold(
                    ui,
                    r.response.rect.with_min_x(r.response.rect.left() + indent),
                    out,
                );
            }
            Kind::Blank => {}
            Kind::Text(line) => inline(ui, line, size, false, rx, out),
        }
        gap(ui, below);
    });
    (drew, measure::drawn(ui, top, b, rx))
}

/// The room `render` draws its next block in (`unwidened`): egui takes its edges to its grid,
/// so it is the width the block is drawn at, and measured at (`measure::check`).
pub(crate) fn block_room(ui: &egui::Ui) -> egui::Rect {
    ui.available_rect_before_wrap()
}

/// Draw with `add` in a `Ui` of its own begun at the cursor of `ui`, which takes it down to
/// where its cursor ends, as `Ui::scope` takes a child, but no wider than the room it had:
/// what is drawn wider (a row of controls, a long name) does not widen `ui`, as egui widens a
/// `Ui` to what it holds, for what comes after it. Returns what it drew reaches over.
fn unwidened<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> egui::Rect {
    let room = block_room(ui);
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(room));
    add(&mut child);
    let (reach, end) = (child.min_rect(), child.cursor().top());
    if end > room.top() {
        let right = reach.right().clamp(room.left(), room.right());
        let gap = ui.spacing().item_spacing.y;
        ui.advance_cursor_after_rect(egui::Rect::from_min_max(
            room.min,
            egui::pos2(right, end - gap),
        ));
        // (a space at its end reaches as far as its cursor, as in `ui` itself)
        if reach.bottom() >= ui.cursor().top() {
            ui.expand_to_include_y(reach.bottom());
        }
    }
    reach
}

/// The lines of an embedded note that are embedded (`frag`: a heading or block, else all but
/// its properties), as a range of `ls`, the lines of its `text`.
fn embedded_part(text: &str, ls: &[&str], frag: Option<&str>) -> (usize, usize) {
    let body = crate::props::parse(text)
        .map_or(0, |(_, s)| s)
        .min(ls.len());
    frag.and_then(|f| section(ls, f))
        .unwrap_or((body, ls.len()))
}

/// Where `needle` is painted among `shapes`: the place of its characters (of their first row
/// where they wrap), as a text of its own or a piece of one (a span of a paragraph). It is
/// painted once, else the test stops.
#[cfg(test)]
pub(crate) fn painted(shapes: &[egui::epaint::ClippedShape], needle: &str) -> egui::Rect {
    use egui::text::CCursor;
    let texts: Vec<&egui::epaint::TextShape> = (shapes.iter())
        .filter_map(|s| match &s.shape {
            egui::Shape::Text(t) => Some(t),
            _ => None,
        })
        .collect();
    // (the characters as egui counts them: its glyphs, more than the text has where it lays
    // out text from right to left)
    let laid = |t: &egui::epaint::TextShape| -> String {
        (t.galley.rows.iter())
            .flat_map(|r| {
                (r.glyphs.iter().map(|g| g.chr)).chain(r.ends_with_newline.then_some('\n'))
            })
            .collect()
    };
    let own: Vec<_> = (texts.iter())
        .filter(|t| t.galley.text() == needle)
        .map(|t| (t, 0))
        .collect();
    let found: Vec<_> = if own.len() == 1 {
        own
    } else {
        (texts.iter())
            .flat_map(|t| {
                let laid = laid(t);
                let at: Vec<usize> = (laid.match_indices(needle))
                    .map(|(b, _)| laid[..b].chars().count())
                    .collect();
                at.into_iter().map(move |c| (t, c))
            })
            .collect()
    };
    assert_eq!(
        found.len(),
        1,
        "{needle:?} is painted {} times",
        found.len()
    );
    let (t, c) = found[0];
    // (where a row wraps: the character at the start of the next one)
    let a = t.galley.pos_from_cursor(CCursor {
        index: c.into(),
        prefer_next_row: true,
    });
    let z = t
        .galley
        .pos_from_cursor(CCursor::new(c + needle.chars().count()));
    let right = if (z.center().y - a.center().y).abs() < 1.0 {
        z.left()
    } else {
        a.left() + 1.0
    };
    egui::Rect::from_min_max(a.min, egui::pos2(right, a.max.y)).translate(t.pos.to_vec2())
}

/// A point a little inside the first character of `needle`, where it is painted (`painted`).
#[cfg(test)]
pub(crate) fn painted_at(shapes: &[egui::epaint::ClippedShape], needle: &str) -> egui::Pos2 {
    painted(shapes, needle).left_center() + Vec2::new(1.0, 0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Markdown drawn as the note view draws it, 300 wide (or as set), beside a note `Note`: in the reading
    /// view (its text can be selected) or as a block of the live preview (it cannot, and what
    /// is drawn where is noted).
    struct Page {
        ctx: egui::Context,
        text: String,
        live: bool,
        width: std::cell::Cell<f32>,
    }

    /// What a frame of a `Page` gave: its output, the clicks (as words), what was drawn where.
    type Frame = (egui::FullOutput, Vec<String>, Vec<Hit>);

    impl Page {
        fn new(text: &str, live: bool) -> Self {
            let ctx = egui::Context::default();
            ctx.global_style_mut(|s| s.interaction.tooltip_delay = 0.0);
            Page {
                ctx,
                text: text.to_string(),
                live,
                width: std::cell::Cell::new(300.0),
            }
        }

        fn frame(&self, events: Vec<egui::Event>) -> Frame {
            struct Held;
            impl Texts for Held {
                fn text(&self, rel: &Path) -> Option<&str> {
                    (rel == Path::new("Note.md")).then_some("the text of the note")
                }
            }
            let (p, vault) = (pal(true), PathBuf::new());
            let resolve = |t: &str| (t == "Note").then(|| PathBuf::from("Note.md"));
            let local = |_: &Path, u: &str| (u == "Note.md").then(|| "Note".to_string());
            let lines: Vec<&str> = self.text.split('\n').collect();
            let (mut clicks, mut hits) = (vec![], vec![]);
            let input = egui::RawInput {
                focused: true,
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    Vec2::new(800.0, 1000.0),
                )),
                events,
                ..Default::default()
            };
            let mut out = self.ctx.run_ui(input, |ui| {
                ui.allocate_ui(Vec2::new(self.width.get(), 1000.0), |ui| {
                    ui.set_width(self.width.get());
                    let rx = Rx {
                        lines: &lines,
                        local: Some((Path::new("Here.md"), &local)),
                        ..Rx::new(&p, 16.0, &vault, &resolve, &Held)
                    };
                    if self.live {
                        ui.style_mut().interaction.selectable_labels = false;
                    }
                    record_hits(self.live);
                    render(ui, &lines, 0, &rx, &mut clicks);
                    hits = record_hits(false);
                });
            });
            out.textures_delta.clear();
            let said = clicks
                .iter()
                .map(|c| match c {
                    Click::Link(t) => format!("link {t}"),
                    Click::Tag(t) => format!("tag {t}"),
                    Click::Url(u) => format!("url {u}"),
                    Click::Task(l) => format!("task {l}"),
                    Click::Fold(l) => format!("fold {l}"),
                    Click::Open(_) | Click::ExportCsv(_) => "other".to_string(),
                })
                .collect();
            (out, said, hits)
        }

        /// Frames until the page stands still: the last one.
        fn settle(&self, events: Vec<egui::Event>) -> Frame {
            self.frame(events);
            self.frame(vec![]);
            self.frame(vec![])
        }

        /// Where `needle` is painted.
        fn at(&self, needle: &str) -> egui::Pos2 {
            let (out, ..) = self.settle(vec![]);
            painted_at(&out.shapes, needle)
        }

        /// A click at `pos`: what it clicked, and the addresses it asked to open.
        fn click(&self, pos: egui::Pos2) -> (Vec<String>, Vec<String>) {
            let button = |pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            let (mut clicks, mut urls) = (vec![], vec![]);
            for events in [
                vec![egui::Event::PointerMoved(pos)],
                vec![button(true)],
                vec![button(false)],
                vec![],
            ] {
                let (out, said, _) = self.frame(events);
                clicks.extend(said);
                urls.extend(out.platform_output.commands.iter().filter_map(|c| match c {
                    egui::OutputCommand::OpenUrl(u) => Some(u.url.clone()),
                    _ => None,
                }));
            }
            (clicks, urls)
        }
    }

    /// The texts a frame painted.
    fn texts(out: &egui::FullOutput) -> Vec<String> {
        out.shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => Some(t.galley.text().to_string()),
                _ => None,
            })
            .collect()
    }

    /// Whether a line is drawn below the text at `at`: a line of its own, or the underline of
    /// the text painted there.
    fn underlined(out: &egui::FullOutput, at: egui::Pos2) -> bool {
        out.shapes.iter().any(|s| match &s.shape {
            egui::Shape::LineSegment { points, .. } => {
                (points[0].x..=points[1].x).contains(&at.x)
                    && (1.0..20.0).contains(&(points[0].y - at.y))
            }
            // (or a text of its own drawn with a line: a web link in the app)
            egui::Shape::Text(t) if t.visual_bounding_rect().contains(at) => {
                let job = &t.galley.job;
                let c = t.galley.cursor_from_pos(at - t.pos).index.0;
                let b = job
                    .text
                    .char_indices()
                    .nth(c)
                    .map_or(job.text.len(), |(b, _)| b);
                t.underline != Stroke::NONE
                    || job.sections.iter().any(|s| {
                        (s.byte_range.start.0..s.byte_range.end.0).contains(&b)
                            && s.format.underline != Stroke::NONE
                    })
            }
            _ => false,
        })
    }

    /// The note of the tests of spans: every kind of span, a link that wraps over two rows,
    /// links in a list item, a task, a table cell and a quote.
    const SPANS: &str = "Plain **bold** *italic* `code` ~~gone~~ ==marked== $x^2$ note[^1] #tag [[Note|wiki]] [[Missing]] [local](Note.md) [web](https://example.com) and [[Note|a long label of a link that wraps over two rows]] end\n\n- item [[Note|in a list]]\n- [ ] task [[Note|in a task]]\n\n| head |\n| - |\n| [[Note\\|in a cell]] |\n\n> quote [[Note|in a quote]]\n\n[^1]: the footnote";

    /// A click on each kind of span does what it did when each was a label of its own: a
    /// link opens its note (one that is not there too), a Markdown link to a file of the
    /// vault opens that, a web link opens in the app or the browser as set, a tag searches,
    /// and text, emphasis, code, math and a footnote's mark do nothing. Also on the second
    /// row of a link that wraps, in a list item, a task, a table cell and a quote; in the
    /// reading view and in the live preview.
    #[test]
    fn a_click_on_a_span_does_what_its_kind_does() {
        let math = crate::mathtext::to_text("x^2");
        for live in [false, true] {
            for web in [false, true] {
                set_web_links(web);
                let page = Page::new(SPANS, live);
                // (the link wraps: its last word is on a row below its first)
                assert!(page.at("rows").y > page.at("long label").y + 10.0);
                let link = &["link Note"][..];
                let url = if web {
                    (&["url https://example.com"][..], &[][..])
                } else {
                    (&[][..], &["https://example.com"][..])
                };
                for (needle, clicks, urls) in [
                    ("Plain", &[][..], &[][..]),
                    ("bold", &[], &[]),
                    ("italic", &[], &[]),
                    ("code", &[], &[]),
                    ("gone", &[], &[]),
                    ("marked", &[], &[]),
                    (math.as_str(), &[], &[]),
                    ("[1]", &[], &[]),
                    ("#tag", &["tag #tag"], &[]),
                    ("wiki", link, &[]),
                    ("Missing", &["link Missing"], &[]),
                    ("local", link, &[]),
                    ("web", url.0, url.1),
                    ("rows", link, &[]),
                    ("in a list", link, &[]),
                    ("in a task", link, &[]),
                    ("in a cell", link, &[]),
                    ("in a quote", link, &[]),
                ] {
                    assert_eq!(
                        page.click(page.at(needle)),
                        (
                            clicks.iter().map(|c| c.to_string()).collect(),
                            urls.iter().map(|u| u.to_string()).collect()
                        ),
                        "{needle} (live {live}, web links {web})"
                    );
                }
            }
        }
        set_web_links(false);
    }

    /// Pointing at a span shows what it leads to: the hand over a link and a tag, a preview of
    /// the note of a link, where a Markdown link leads, a line below a link, the text of a
    /// footnote over its mark; over text none of it. In the reading view and in the live
    /// preview.
    #[test]
    fn pointing_at_a_span_shows_where_it_leads() {
        for live in [false, true] {
            for web in [false, true] {
                set_web_links(web);
                for (needle, hand, shown, line) in [
                    ("wiki", true, Some("the text of the note"), true),
                    ("rows", true, Some("the text of the note"), true),
                    (
                        "Missing",
                        true,
                        Some(crate::i18n::tr("Not created yet")),
                        true,
                    ),
                    ("local", true, Some("Note.md"), false),
                    (
                        "web",
                        true,
                        web.then_some("https://example.com"),
                        // (in the app: underlined always; in the browser: while pointed at)
                        true,
                    ),
                    ("#tag", true, None, false),
                    ("[1]", false, Some("the footnote"), false),
                    ("in a cell", true, Some("the text of the note"), true),
                ] {
                    let page = Page::new(SPANS, live);
                    let at = page.at(needle);
                    let (out, ..) = page.settle(vec![egui::Event::PointerMoved(at)]);
                    let painted = texts(&out);
                    let what = format!("{needle} (live {live}, web links {web})");
                    assert_eq!(
                        out.platform_output.cursor_icon == egui::CursorIcon::PointingHand,
                        hand,
                        "{what}"
                    );
                    if let Some(shown) = shown {
                        assert!(painted.iter().any(|t| t == shown), "{what}: {painted:?}");
                    }
                    assert_eq!(underlined(&out, at), line, "{what}");
                    // pointed at no more: no preview, no line (but under a web link in the app)
                    let (out, ..) =
                        page.settle(vec![egui::Event::PointerMoved(egui::pos2(790.0, 990.0))]);
                    for gone in ["the text of the note", "the footnote", "Note.md"] {
                        assert_eq!(
                            texts(&out).iter().filter(|t| *t == gone).count(),
                            usize::from(gone == "the footnote"),
                            "{what}: {gone}"
                        );
                    }
                    assert_eq!(underlined(&out, at), needle == "web" && web, "{what}");
                }
            }
        }
        set_web_links(false);
    }

    /// The links of a paragraph are reached with the tab key, in the order they are written,
    /// and a focused one is followed with enter. Text is not reached.
    #[test]
    fn links_are_reached_with_tab_and_followed_with_enter() {
        let key = |key| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        set_web_links(true);
        for live in [false, true] {
            let page = Page::new(
                "Some text, a #tag, [[Note|a link]] and [web](https://example.com).",
                live,
            );
            page.settle(vec![]);
            for expected in ["tag #tag", "link Note", "url https://example.com"] {
                page.settle(vec![key(egui::Key::Tab)]);
                let (_, said, _) = page.frame(vec![key(egui::Key::Enter)]);
                assert_eq!(said, [expected], "live {live}");
            }
        }
        set_web_links(false);
    }

    /// The text of a paragraph dragged over in the reading view is selected and copied as it
    /// is shown, its emphasis and links with it.
    #[test]
    fn a_paragraph_is_selected_and_copied_as_it_is_shown() {
        let page = Page::new("Plain **bold** and [[Note|a link]] text; more", false);
        // (from before its first character to before the semicolon)
        let (from, to) = (page.at("Plain"), page.at(";"));
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        page.settle(vec![egui::Event::PointerMoved(from)]);
        page.frame(vec![button(from, true)]);
        page.frame(vec![egui::Event::PointerMoved(from + Vec2::new(10.0, 0.0))]);
        page.settle(vec![egui::Event::PointerMoved(to)]);
        page.frame(vec![button(to, false)]);
        let (out, ..) = page.frame(vec![egui::Event::Copy]);
        let copied: Vec<&String> = (out.platform_output.commands.iter())
            .filter_map(|c| match c {
                egui::OutputCommand::CopyText(t) => Some(t),
                _ => None,
            })
            .collect();
        assert_eq!(copied, ["Plain bold and a link text"]);
    }

    /// A link focused with the tab key keeps the focus when the paragraph is laid out anew
    /// and the link goes to the next row: enter then follows it.
    #[test]
    fn a_focused_link_keeps_the_focus_when_it_wraps_to_another_row() {
        let key = |key| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        for live in [false, true] {
            let page = Page::new("Read the latest project notes in [[Note|Archive]]", live);
            page.width.set(800.0);
            let before = page.at("Archive");
            page.settle(vec![key(egui::Key::Tab)]);
            // (narrower: the link alone goes to the next row)
            page.width.set(before.x + 10.0);
            assert!(page.at("Archive").y > before.y + 10.0, "live {live}");
            let (_, said, _) = page.frame(vec![key(egui::Key::Enter)]);
            assert_eq!(said, ["link Note"], "live {live}");
        }
    }

    /// Text laid out from right to left before links, for which egui lays out more glyphs
    /// than it has characters, moves none of them: a click on each link opens it, and in the
    /// live preview a click is where its text is written.
    #[test]
    fn links_after_text_from_right_to_left_are_where_they_are_drawn() {
        for live in [false, true] {
            let page = Page::new("**שלום** [[One]] [[Two]] end", live);
            let (out, _, hits) = page.settle(vec![]);
            // (the case: more glyphs than characters)
            let laid = (out.shapes.iter())
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.text().ends_with("end") => Some(&t.galley),
                    _ => None,
                })
                .expect("the paragraph is drawn");
            let glyphs: usize = laid.rows.iter().map(|r| r.glyphs.len()).sum();
            assert!(glyphs > laid.text().chars().count(), "{glyphs} glyphs");
            if live {
                let text = page.text.as_str();
                for word in ["One", "Two", "end"] {
                    let at = hit_at(&hits, painted_at(&out.shapes, word), text).expect("a hit");
                    let from: String = text.chars().skip(at).collect();
                    assert!(from.starts_with(word), "{word}: {from}");
                }
            }
            for link in ["One", "Two"] {
                assert_eq!(
                    page.click(page.at(link)),
                    (vec![format!("link {link}")], vec![]),
                    "live {live}"
                );
            }
        }
    }

    /// Inline text with no span in it (an empty line of a quote or a callout, an empty
    /// heading, list item, task or table cell) takes the room an empty
    /// row takes and paints nothing, as when each span was a label of its own: no row of
    /// text, which would move what is below it.
    #[test]
    fn inline_text_without_spans_takes_no_row() {
        let (p, vault, resolve) = (pal(true), PathBuf::new(), |_: &str| None);
        let ctx = egui::Context::default();
        for done in [false, true] {
            let s = "";
            let mut sizes = vec![];
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                let rx = Rx::new(&p, 16.0, &vault, &resolve, &NoTexts);
                let mut drawn = |add: &mut dyn FnMut(&mut egui::Ui)| {
                    sizes.push(ui.scope(|ui| add(ui)).response.rect.size())
                };
                drawn(&mut |ui| inline_styled(ui, s, 16.0, false, done, &rx, &mut vec![]));
                drawn(&mut |ui| drop(ui.horizontal_wrapped(|_| {})));
            });
            out.textures_delta.clear();
            assert_eq!(sizes[0], sizes[1], "done {done}");
            assert!(texts(&out).is_empty(), "done {done}");
        }
    }

    /// What the find bar asks for is marked in the text of a paragraph, in every match of its
    /// plain text and nowhere else.
    #[test]
    fn the_matches_of_find_are_marked() {
        set_find("bold");
        for live in [false, true] {
            let page = Page::new("bold, **bold**, Bolder and [[Note|bold link]]", live);
            let (out, ..) = page.settle(vec![]);
            let marked: Vec<String> = (out.shapes.iter())
                .filter_map(|s| match &s.shape {
                    egui::Shape::Text(t) => Some(t),
                    _ => None,
                })
                .flat_map(|t| {
                    let job = &t.galley.job;
                    (job.sections.iter())
                        .filter(|s| s.format.background == FIND_BG)
                        .map(|s| job.text[s.byte_range.start.0..s.byte_range.end.0].to_string())
                        .collect::<Vec<_>>()
                })
                .collect();
            assert_eq!(marked, ["bold", "Bold"], "live {live}");
        }
        set_find("");
    }

    /// An embedded note and the preview of a link show the note as the vault holds it (an
    /// edit not saved yet too), and no frame reads a file for them (PERFPLAN step 1.1). The
    /// preview of another file shows its text, read on a thread of its own (loading until
    /// then); of a file that is no text, its name alone.
    #[test]
    fn embeds_and_previews_show_the_text_the_vault_holds() {
        struct Held;
        impl Texts for Held {
            fn text(&self, rel: &Path) -> Option<&str> {
                (rel == Path::new("Other.md")).then_some("---\na: 1\n---\nTyped, not saved")
            }
        }
        // (no note is a file here: what is drawn of one cannot come from a file)
        let dir = notes_core::test_hooks::TestDir::new("nv-gui-md-previews");
        std::fs::write(dir.join("data.csv"), "a,b\n").unwrap();
        std::fs::write(dir.join("bin.dat"), [0xff, 0xfe, 0x00, 0xd8]).unwrap();
        let (p, vault) = (pal(true), dir.to_path_buf());
        let resolve = |t: &str| match t {
            "Other" => Some(PathBuf::from("Other.md")),
            "data.csv" | "bin.dat" => Some(PathBuf::from(t)),
            _ => None,
        };
        let ctx = egui::Context::default();
        let drawn = |add: &dyn Fn(&mut egui::Ui, &Rx)| {
            let before = notes_core::test_hooks::Work::now();
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                add(ui, &Rx::new(&p, 16.0, &vault, &resolve, &Held))
            });
            assert_eq!(before.since().file_calls(), 0);
            out.textures_delta.clear();
            out.shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Text(t) => Some(t.galley.text().to_string()),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let embed = drawn(&|ui, rx| {
            render(ui, &["![[Other]]"], 0, rx, &mut vec![]);
        });
        assert!(
            embed.iter().any(|t| t == "Other") && embed.iter().any(|t| t == "Typed, not saved"),
            "{embed:?}"
        );
        assert!(!embed.iter().any(|t| t.contains("a: 1")), "{embed:?}");
        let shown = drawn(&|ui, rx| preview(ui, "Other", rx));
        assert!(shown.iter().any(|t| t == "Typed, not saved"), "{shown:?}");
        let gate = crate::loads::hold();
        let csv = drawn(&|ui, rx| preview(ui, "data.csv", rx));
        assert_eq!(csv, ["data", "Loading…"]);
        gate.release();
        crate::loads::settle();
        let csv = drawn(&|ui, rx| preview(ui, "data.csv", rx));
        assert_eq!(csv, ["data", "a,b"]);
        drawn(&|ui, rx| preview(ui, "bin.dat", rx));
        crate::loads::settle();
        assert_eq!(drawn(&|ui, rx| preview(ui, "bin.dat", rx)), ["bin"]);
        for f in ["data.csv", "bin.dat"] {
            crate::files::forget(&dir.join(f));
        }
    }

    /// An SVG picture far down a note is drawn as one near its top is: its size follows from
    /// the width of the page, not from the height a scroll area has left there (none).
    #[test]
    fn a_picture_far_down_a_note_is_drawn() {
        let ctx = egui::Context::default();
        crate::svg::install(&ctx);
        let uri = "bytes://far.svg";
        ctx.include_bytes(
            uri,
            &br#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="50"/>"#[..],
        );
        let mut seen = None;
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                Vec2::new(400.0, 300.0),
            )),
            ..Default::default()
        };
        ctx.run_ui(input, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.add_space(1000.0);
                let left = ui.available_size();
                let image = picture(uri.to_string(), f32::INFINITY, ui.available_width());
                let size = image.load_and_calc_size(ui, left);
                seen = Some((
                    left.y <= 0.0,
                    size.map(|s| s.x / s.y),
                    size.is_some_and(|s| (s.x - left.x).abs() < 0.5),
                ));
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
                if v <= 0.03928 {
                    v / 12.92
                } else {
                    ((v + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * part(c.r()) + 0.7152 * part(c.g()) + 0.0722 * part(c.b())
        };
        let contrast = |a: Color32, b: Color32| {
            (light(a).max(light(b)) + 0.05) / (light(a).min(light(b)) + 0.05)
        };
        for (theme, title) in THEMES.iter().enumerate() {
            set_theme(theme, None);
            for dark in [true, false] {
                let p = pal(dark);
                for (name, colour) in [
                    ("added", p.added),
                    ("modified", p.modified),
                    ("deleted", p.deleted),
                    ("conflict", p.conflict),
                    ("incoming", p.incoming),
                ] {
                    // (and on the tint behind a line of a comparison that is of its side)
                    for (on, least) in [
                        (p.bg, 4.5),
                        (p.side, 4.5),
                        (p.hover, 3.0),
                        (p.tint(colour), 4.5),
                    ] {
                        assert!(
                            contrast(colour, on) >= least,
                            "{name} in {title} ({}): {:.1}",
                            if dark { "dark" } else { "light" },
                            contrast(colour, on)
                        );
                    }
                }
            }
        }
        set_theme(0, None);
    }

    /// A click on drawn text is at the character of the Markdown that shows it, whatever
    /// the Markdown around it takes up: in every kind of span, on a wrapped row, in a list
    /// item, a quote, a table's cell and a code block.
    #[test]
    fn a_click_is_where_its_text_is_written() {
        let text = "## A **bold** [[Note|link]] word\n| a | b |\n| - | - |\n| one | `two` |\n```rust\nlet x = 1;\n```\nThen *slanted* ~~struck~~ ==marked== `inline` $x^2$ mark[^1] #tag [[Plain]] [label](https://example.com) and words enough to wrap the row over to its tail\n- item *listed*\n> quoted *phrase*\n\n[^1]: foot";
        let page = Page::new(text, true);
        let (out, _, hits) = page.settle(vec![]);
        // (the block is the page's text: what is drawn shows it)
        let text = page.text.as_str();
        // a little inside the first character of `word`, where it is drawn
        let click = |word: &str| {
            let at = hit_at(&hits, painted_at(&out.shapes, word), text).expect("a hit");
            text.chars().skip(at).collect::<String>()
        };
        assert!(click("bold").starts_with("bold** [[Note"));
        assert!(click("link").starts_with("link]] word"));
        assert!(click("one").starts_with("one | `two`"));
        assert!(click("two").starts_with("two` |"));
        assert!(click("let x = 1;").starts_with("let x = 1;\n```"));
        assert!(click("slanted").starts_with("slanted* ~~struck"));
        assert!(click("struck").starts_with("struck~~ =="));
        assert!(click("marked").starts_with("marked== `"));
        assert!(click("inline").starts_with("inline` $"));
        assert!(click(&crate::mathtext::to_text("x^2")).starts_with("x^2$ mark"));
        // (a footnote's mark is none of its Markdown: the click is where it is written)
        assert!(click("[1]").starts_with("[^1] #tag"));
        assert!(click("#tag").starts_with("#tag [[Plain"));
        assert!(click("Plain").starts_with("Plain]] [label]"));
        // (a link opened in the browser is no place in the Markdown: the click is where the
        // text before it ends)
        assert!(click("label").starts_with("[label](https"));
        assert!(
            painted_at(&out.shapes, "tail").y > painted_at(&out.shapes, "Then").y + 10.0,
            "the paragraph wraps"
        );
        assert!(click("tail").starts_with("tail\n- item"));
        assert!(click("listed").starts_with("listed*\n> quoted"));
        assert!(click("phrase").starts_with("phrase*\n\n[^1]"));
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
                    let rx = Rx {
                        lines: &lines,
                        ..Rx::new(&p, 16.0, &vault, &resolve, &NoTexts)
                    };
                    let start = ui.min_rect().left();
                    render(ui, &lines, 0, &rx, &mut vec![]);
                    width = ui.min_rect().right() - start;
                });
            });
            out.textures_delta.clear();
            assert!(
                width <= 301.0,
                "{width} wide: {}",
                &sample[..30.min(sample.len())]
            );
        }
    }
}
