//! Files that are no notes, shown in the window: a picture with its zoom, a text file
//! (`notes_core::content`) as its lines in their colours or as a table, and a workbook as the
//! tables of its sheets, a document of a word processor as the Markdown made from it. As tabs and as embeds
//! in notes. Nothing here changes a file: these are views.
use crate::md::Pal;
use eframe::egui::{
    self, Color32, FontId, RichText, Stroke, Vec2, text::LayoutJob, text::TextFormat,
};
use notes_core::content::{
    self, Lang, code::Span, code::Token, csv::Table, sheets::Book, text::Doc,
};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// How many characters of a line are shown: a longer one (a file written as one line) is cut.
const MAX_COLS: usize = 4000;
/// How many columns of a table are shown.
const MAX_TABLE_COLS: usize = 200;
/// How many characters of a value are shown in its cell.
const MAX_CELL: usize = 200;
/// A view that was not drawn for this long lets go of its file's text.
const KEEP: Duration = Duration::from_secs(10);

/// The text of a file as one of its two views shows it, by lines.
struct Shown {
    formatted: bool,
    /// the lines: first byte, byte after the last, of the text shown
    lines: Vec<(usize, usize)>,
    /// the coloured parts of each line
    marks: Vec<Vec<Span>>,
    /// the characters of the longest line (as far as lines are shown)
    widest: usize,
}

struct TextView {
    doc: Result<Doc, String>,
    shown: Option<Shown>,
    /// when it was last drawn
    seen: Instant,
}

/// A workbook that is shown, and which of its sheets.
struct BookView {
    book: Result<Book, String>,
    sheet: usize,
    /// when it was last drawn
    seen: Instant,
}

/// A document that is shown: its Markdown, and where each of its pictures is loaded from
/// (its name in the Markdown -> the address its bytes are held under).
pub struct Document {
    pub markdown: String,
    pub pictures: HashMap<String, String>,
}

struct DocumentView {
    doc: std::rc::Rc<Result<Document, String>>,
    /// when it was last drawn
    seen: Instant,
}

thread_local! {
    static DOCUMENTS: RefCell<HashMap<PathBuf, DocumentView>> = RefCell::new(HashMap::new());
    /// the addresses of pictures of documents no longer shown: let go of in `gc`
    static STALE: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    /// counts the documents read: a document read again holds its pictures under new addresses
    static READS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    static TEXTS: RefCell<HashMap<PathBuf, TextView>> = RefCell::new(HashMap::new());
    static BOOKS: RefCell<HashMap<PathBuf, BookView>> = RefCell::new(HashMap::new());
    /// the files shown as they are written, not formatted or as a table (until the app ends)
    static RAW: RefCell<HashSet<PathBuf>> = RefCell::new(HashSet::new());
    /// the pictures shown at a size chosen (1.0: a pixel a point); the others fit their pane
    static ZOOM: RefCell<HashMap<PathBuf, f32>> = RefCell::new(HashMap::new());
    /// the files shown whole, whatever the limits of the settings say (until the app ends)
    static FULL: RefCell<HashSet<PathBuf>> = RefCell::new(HashSet::new());
}

/// Show all of the file from now on, whatever the limits of the settings say.
pub fn load_whole(path: &Path) {
    FULL.with(|f| f.borrow_mut().insert(path.to_path_buf()));
    forget(path);
}

/// The limits changed: every file is read anew the next time it is shown.
pub fn forget_all() {
    TEXTS.with(|m| m.borrow_mut().clear());
    BOOKS.with(|m| m.borrow_mut().clear());
    for (_, v) in DOCUMENTS.with(|m| std::mem::take(&mut *m.borrow_mut())) {
        stale(&v.doc);
    }
}

/// What `f` reads of the file at `path`: within the limits, or all of it where that was
/// asked for (`load_whole`).
fn bounded<T>(path: &Path, f: impl FnOnce() -> T) -> T {
    if FULL.with(|s| s.borrow().contains(path)) {
        content::whole(f)
    } else {
        f()
    }
}

/// `add`, and under it, where `cut` says what of the file is not shown, a line that says so
/// and offers all of it. True: that was asked for. `max_h`: as `text_ui` has it.
fn with_notice(
    ui: &mut egui::Ui,
    p: &Pal,
    cut: Option<String>,
    max_h: Option<f32>,
    add: impl FnOnce(&mut egui::Ui),
) -> bool {
    let Some(cut) = cut else {
        add(ui);
        return false;
    };
    if max_h.is_some() {
        add(ui);
    } else {
        // (a tab: what is shown fills it down to the line)
        let h = (ui.available_height() - 40.0).max(40.0);
        ui.allocate_ui_with_layout(
            Vec2::new(ui.available_width(), h),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.set_min_height(h);
                add(ui);
            },
        );
    }
    ui.add_space(4.0);
    let mut load = false;
    egui::Frame::new()
        .fill(p.hover)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(6.0)
        .inner_margin(egui::Margin::symmetric(10, 4))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(cut).size(13.0).color(p.text));
                load = ui
                    .button(RichText::new(crate::i18n::tr("Load the whole file")).size(13.0))
                    .clicked();
            });
        });
    load
}

/// Why the file at `path` is not shown (`e`), and where it is only too large for the limit
/// of the settings, a button that shows it all the same. True: that was asked for.
fn unread(ui: &mut egui::Ui, p: &Pal, path: &Path, e: &str) -> bool {
    ui.label(RichText::new(e).color(p.muted));
    if !content::too_large(path) || FULL.with(|s| s.borrow().contains(path)) {
        return false;
    }
    ui.add_space(6.0);
    ui.button(crate::i18n::tr("Load the whole file")).clicked()
}

/// Let go of the text of the files that are no longer shown. Call after drawing a frame.
pub fn gc(ctx: &egui::Context) {
    TEXTS.with(|m| {
        let mut m = m.borrow_mut();
        m.retain(|_, v| v.seen.elapsed() < KEEP);
        if !m.is_empty() {
            ctx.request_repaint_after(KEEP);
        }
    });
    BOOKS.with(|m| {
        let mut m = m.borrow_mut();
        m.retain(|_, v| v.seen.elapsed() < KEEP);
        if !m.is_empty() {
            ctx.request_repaint_after(KEEP);
        }
    });
    DOCUMENTS.with(|m| {
        let mut m = m.borrow_mut();
        m.retain(|_, v| {
            let keep = v.seen.elapsed() < KEEP;
            if !keep {
                stale(&v.doc);
            }
            keep
        });
        if !m.is_empty() {
            ctx.request_repaint_after(KEEP);
        }
    });
    for uri in STALE.with(|s| std::mem::take(&mut *s.borrow_mut())) {
        ctx.forget_image(&uri);
    }
}

/// The pictures of `doc` are shown no longer.
fn stale(doc: &Result<Document, String>) {
    if let Ok(d) = doc {
        STALE.with(|s| s.borrow_mut().extend(d.pictures.values().cloned()));
    }
}

/// The file changed on disk: read it anew the next time it is shown.
pub fn forget(path: &Path) {
    TEXTS.with(|m| m.borrow_mut().remove(path));
    BOOKS.with(|m| m.borrow_mut().remove(path));
    if let Some(v) = DOCUMENTS.with(|m| m.borrow_mut().remove(path)) {
        stale(&v.doc);
    }
}

/// Show the file as it is written, or formatted (as a table) again: the other of its views.
pub fn toggle_raw(path: &Path) {
    set_raw(path, !is_raw(path));
}

pub(crate) fn is_raw(path: &Path) -> bool {
    RAW.with(|r| r.borrow().contains(path))
}

pub(crate) fn set_raw(path: &Path, raw: bool) {
    RAW.with(|r| {
        let mut r = r.borrow_mut();
        if raw {
            r.insert(path.to_path_buf());
        } else {
            r.remove(path);
        }
    });
}

/// The colour of a part of a text file in the palette `p`: those of a script, by what the
/// part is there.
fn token_color(t: Token, p: &Pal) -> Color32 {
    use notes_script::highlight::Kind;
    crate::scripts::syntax_color(
        match t {
            Token::Keyword => Kind::Keyword,
            Token::String => Kind::String,
            Token::Number => Kind::Number,
            Token::Comment => Kind::Comment,
            Token::Name => Kind::Def,
            Token::Meta => Kind::Decorator,
        },
        p,
    )
}

/// A line of a text file in the fixed-width font, its parts (`marks`: bytes of the line) in
/// their colours. A line longer than `MAX_COLS` characters is cut, with `…` for the rest.
fn line_job(line: &str, marks: &[Span], size: f32, p: &Pal) -> LayoutJob {
    let format = |color: Color32| TextFormat {
        font_id: FontId::monospace(size),
        color,
        ..Default::default()
    };
    // (only a long line is counted through)
    let cut = if line.len() > MAX_COLS {
        line.char_indices().nth(MAX_COLS).map(|(i, _)| i)
    } else {
        None
    };
    let end = cut.unwrap_or(line.len());
    let mut job = LayoutJob::default();
    let mut at = 0;
    for &(a, b, token) in marks {
        let (a, b) = (a.min(end), b.min(end));
        // (never back, and never inside a character: a part is appended once)
        if a < at || b <= a || !line.is_char_boundary(a) || !line.is_char_boundary(b) {
            continue;
        }
        job.append(&line[at..a], 0.0, format(p.text));
        job.append(&line[a..b], 0.0, format(token_color(token, p)));
        at = b;
    }
    job.append(&line[at..end], 0.0, format(p.text));
    if cut.is_some() {
        job.append(" …", 0.0, format(p.faint));
    }
    job.wrap.max_width = f32::INFINITY;
    job
}

impl Shown {
    fn of(doc: &Doc, formatted: bool) -> Shown {
        let text = doc.text(formatted);
        // (the line break at the end of the file makes no empty line)
        let body = text.strip_suffix('\n').unwrap_or(text);
        let mut lines = Vec::new();
        let mut at = 0;
        for l in body.split('\n') {
            lines.push((at, at + l.len()));
            at += l.len() + 1;
        }
        let widest = lines
            .iter()
            .map(|(a, b)| (b - a).min(MAX_COLS + 2))
            .max()
            .unwrap_or(0);
        let marks = content::code::by_line(text, &content::code::spans(doc.lang, text));
        Shown {
            formatted,
            lines,
            marks,
            widest,
        }
    }
}

/// The lines of `doc` in the view `shown`, numbered, only those in sight laid out.
fn code_ui(
    ui: &mut egui::Ui,
    id: &Path,
    doc: &Doc,
    shown: &Shown,
    size: f32,
    p: &Pal,
    max_h: Option<f32>,
) {
    let text = doc.text(shown.formatted);
    let font = FontId::monospace(size);
    let (row_h, char_w) = ui.fonts_mut(|f| (f.row_height(&font), f.glyph_width(&font, '0')));
    let digits = shown.lines.len().to_string().len();
    let gutter = (digits as f32 + 2.0) * char_w;
    let mut area = egui::ScrollArea::both()
        .id_salt(("text", id))
        .auto_shrink([false, max_h.is_some()]);
    if let Some(h) = max_h {
        area = area.max_height(h);
    }
    area.show_rows(ui, row_h, shown.lines.len(), |ui, rows| {
        // as wide as the longest line, so that the bar below scrolls over all of them
        ui.set_min_width(gutter + (shown.widest as f32 + 2.0) * char_w);
        for i in rows {
            let (a, b) = shown.lines[i];
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.set_height(row_h);
                let number = RichText::new(format!("{:>digits$}  ", i + 1))
                    .font(font.clone())
                    .color(p.faint);
                // (the numbers are no text of the file: a selection leaves them out)
                ui.add(egui::Label::new(number).selectable(false));
                let marks = shown.marks.get(i).map_or(&[][..], Vec::as_slice);
                ui.add(
                    egui::Label::new(line_job(&text[a..b], marks, size, p))
                        .wrap_mode(egui::TextWrapMode::Extend),
                );
            });
        }
    });
}

/// What a cell shows of a value: its first line, cut where it is long.
fn cell_text(value: &str) -> String {
    let first = value.lines().next().unwrap_or("");
    let cut = first.char_indices().nth(MAX_CELL).map(|(i, _)| i);
    match cut {
        Some(i) => format!("{}…", &first[..i]),
        None if first.len() < value.trim_end().len() => format!("{first} …"),
        None => first.to_string(),
    }
}

/// The table of a CSV file: its first row as the head, the others numbered under it, only
/// those in sight laid out.
fn table_ui(ui: &mut egui::Ui, id: &Path, t: &Table, size: f32, p: &Pal, max_h: Option<f32>) {
    use egui_extras::{Column, TableBuilder};
    let cols = t.cols.min(MAX_TABLE_COLS);
    let row_h = ui.fonts_mut(|f| f.row_height(&FontId::proportional(size))) + 6.0;
    let cell = |row: &[String], c: usize| row.get(c).map(|v| cell_text(v)).unwrap_or_default();
    egui::ScrollArea::horizontal()
        .id_salt(("table", id))
        .auto_shrink([false, max_h.is_some()])
        .show(ui, |ui| {
            let mut tb = TableBuilder::new(ui)
                .id_salt(("table rows", id))
                .striped(true)
                .resizable(true)
                .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
                .column(Column::auto().at_least(28.0))
                .columns(
                    Column::auto().at_least(40.0).at_most(420.0).clip(true),
                    cols,
                );
            tb = match max_h {
                Some(h) => tb.max_scroll_height(h).auto_shrink([false, true]),
                None => tb.auto_shrink([false, false]),
            };
            let head = t.rows.first().map(Vec::as_slice).unwrap_or_default();
            tb.header(row_h + 2.0, |mut h| {
                h.col(|_| {});
                for c in 0..cols {
                    h.col(|ui| {
                        ui.add(
                            egui::Label::new(crate::md::bold(
                                RichText::new(cell(head, c)).size(size),
                            ))
                            .truncate(),
                        );
                    });
                }
            })
            .body(|body| {
                body.rows(row_h, t.rows.len().saturating_sub(1), |mut row| {
                    let i = row.index() + 1;
                    row.col(|ui| {
                        ui.add(
                            egui::Label::new(
                                RichText::new(i.to_string())
                                    .size(size * 0.85)
                                    .color(p.faint),
                            )
                            .selectable(false),
                        );
                    });
                    for c in 0..cols {
                        row.col(|ui| {
                            ui.add(
                                egui::Label::new(RichText::new(cell(&t.rows[i], c)).size(size))
                                    .truncate(),
                            );
                        });
                    }
                });
            });
        });
}

/// A text file: a line that says what it is and offers its two views, then its lines or its
/// table. `max_h`: no higher than this (embedded in a note).
fn text_ui(ui: &mut egui::Ui, path: &Path, lang: Lang, size: f32, p: &Pal, max_h: Option<f32>) {
    let tr = crate::i18n::tr;
    let load = TEXTS.with(|m| {
        let mut m = m.borrow_mut();
        // ponytail: read, formatted and coloured here, in the frame that first shows it (as
        // much as the settings say); move it to a thread like the PDF's if large files stall
        let v = m.entry(path.to_path_buf()).or_insert_with(|| TextView {
            doc: bounded(path, || content::read_text(path, lang)),
            shown: None,
            seen: Instant::now(),
        });
        v.seen = Instant::now();
        let doc = match &v.doc {
            Ok(doc) => doc,
            Err(e) => {
                ui.label(RichText::new(e).color(p.muted));
                return false;
            }
        };
        let raw = is_raw(path);
        let table = doc.table.as_ref().filter(|_| !raw);
        ui.horizontal(|ui| {
            let small = |s: String| RichText::new(s).size(12.5).color(p.muted);
            let what = match table {
                Some(t) => tr("{} rows").replace("{}", &t.rows.len().saturating_sub(1).to_string()),
                None => tr("{} lines").replace(
                    "{}",
                    &content::text::lines(doc.text(!raw)).len().to_string(),
                ),
            };
            ui.label(small(format!(
                "{} · {what} · {}",
                doc.lang.name().to_uppercase(),
                doc.encoding.name()
            )));
            if doc.has_views() {
                ui.add_space(8.0);
                let formatted = if doc.table.is_some() {
                    "Table"
                } else {
                    "Formatted"
                };
                if ui
                    .add(egui::Button::selectable(
                        !raw,
                        RichText::new(tr(formatted)).size(12.5),
                    ))
                    .clicked()
                {
                    set_raw(path, false);
                }
                if ui
                    .add(egui::Button::selectable(
                        raw,
                        RichText::new(tr("As in file")).size(12.5),
                    ))
                    .clicked()
                {
                    set_raw(path, true);
                }
            }
        });
        if doc.raw.is_empty() {
            ui.label(RichText::new(tr("This file is empty.")).color(p.muted));
            return false;
        }
        let cut = doc.truncated.then(|| {
            tr("Only the first {} MB of this file are shown.")
                .replace("{}", &content::limits().view_text_mb.to_string())
        });
        let shown = &mut v.shown;
        with_notice(ui, p, cut, max_h, |ui| match table {
            Some(t) => {
                if t.cols > MAX_TABLE_COLS {
                    ui.label(
                        RichText::new(
                            tr("Only the first {} columns are shown.")
                                .replace("{}", &MAX_TABLE_COLS.to_string()),
                        )
                        .size(12.5)
                        .color(p.muted),
                    );
                }
                table_ui(ui, path, t, size, p, max_h);
            }
            None => {
                if shown.as_ref().is_none_or(|s| s.formatted == raw) {
                    *shown = Some(Shown::of(doc, !raw));
                }
                if let Some(shown) = shown {
                    code_ui(ui, path, doc, shown, size, p, max_h);
                }
            }
        })
    });
    if load {
        load_whole(path);
    }
}

/// A text file as a whole tab.
pub fn text_view(ui: &mut egui::Ui, path: &Path, lang: Lang, size: f32, p: &Pal) {
    egui::Frame::new()
        .inner_margin(egui::Margin {
            left: 16,
            right: 8,
            top: 6,
            bottom: 0,
        })
        .show(ui, |ui| text_ui(ui, path, lang, size, p, None));
}

/// `![[data.json]]` / `![[table.csv]]` inside a note: the file in a frame that scrolls.
pub fn text_embed(ui: &mut egui::Ui, path: &Path, lang: Lang, size: f32, p: &Pal) {
    egui::Frame::new()
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(6.0)
        .inner_margin(8.0)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new(path.file_name().unwrap_or_default().to_string_lossy())
                    .size(12.5)
                    .color(p.muted),
            );
            // (each embed of a file in its own scroll place, wherever it stands)
            ui.push_id(ui.next_auto_id(), |ui| {
                text_ui(ui, path, lang, size * 0.95, p, Some(360.0))
            });
        });
}

/// A workbook: a line that says what it is and offers its sheets, then the table of the
/// sheet chosen. `max_h`: no higher than this (embedded in a note).
fn book_ui(ui: &mut egui::Ui, path: &Path, size: f32, p: &Pal, max_h: Option<f32>) {
    let tr = crate::i18n::tr;
    let load = BOOKS.with(|m| {
        let mut m = m.borrow_mut();
        // ponytail: read and unpacked here, in the frame that first shows it (as large as
        // the settings say); move it to a thread like the PDF's if large workbooks stall
        let v = m.entry(path.to_path_buf()).or_insert_with(|| BookView {
            book: bounded(path, || content::read_book(path)),
            sheet: 0,
            seen: Instant::now(),
        });
        v.seen = Instant::now();
        let BookView { book, sheet, .. } = v;
        let book = match book {
            Ok(book) => book,
            Err(e) => return unread(ui, p, path, e),
        };
        let small = |s: String| RichText::new(s).size(12.5).color(p.muted);
        let kind = path
            .extension()
            .map(|e| e.to_string_lossy().to_uppercase())
            .unwrap_or_default();
        let Some(shown) = book
            .sheets
            .get((*sheet).min(book.sheets.len().saturating_sub(1)))
        else {
            ui.label(small(format!(
                "{kind} · {}",
                tr("This workbook has no sheets.")
            )));
            return false;
        };
        ui.horizontal_wrapped(|ui| {
            ui.label(small(format!(
                "{kind} · {}",
                tr("{} rows").replace("{}", &shown.table.rows.len().saturating_sub(1).to_string())
            )));
            ui.add_space(8.0);
            for (i, s) in book.sheets.iter().enumerate() {
                if ui
                    .add(egui::Button::selectable(
                        std::ptr::eq(s, shown),
                        RichText::new(&s.name).size(12.5),
                    ))
                    .clicked()
                {
                    *sheet = i;
                }
            }
        });
        let t = &shown.table;
        if t.cols == 0 {
            ui.label(RichText::new(tr("This sheet is empty.")).color(p.muted));
            return false;
        }
        if t.cols > MAX_TABLE_COLS || shown.more_cols > 0 {
            ui.label(small(
                tr("Only the first {} columns are shown.")
                    .replace("{}", &t.cols.min(MAX_TABLE_COLS).to_string()),
            ));
        }
        let cut = (shown.more_rows > 0).then(|| {
            tr("Only the first {} rows are shown.").replace("{}", &t.rows.len().to_string())
        });
        // (each sheet with its own widths and scroll place)
        with_notice(ui, p, cut, max_h, |ui| {
            ui.push_id(("sheet", &shown.name), |ui| {
                table_ui(ui, path, t, size, p, max_h)
            });
        })
    });
    if load {
        load_whole(path);
    }
}

/// A workbook as a whole tab.
pub fn book_view(ui: &mut egui::Ui, path: &Path, size: f32, p: &Pal) {
    egui::Frame::new()
        .inner_margin(egui::Margin {
            left: 16,
            right: 8,
            top: 6,
            bottom: 0,
        })
        .show(ui, |ui| book_ui(ui, path, size, p, None));
}

/// `![[book.xlsx]]` inside a note: the workbook in a frame that scrolls.
pub fn book_embed(ui: &mut egui::Ui, path: &Path, size: f32, p: &Pal) {
    egui::Frame::new()
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(6.0)
        .inner_margin(8.0)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new(path.file_name().unwrap_or_default().to_string_lossy())
                    .size(12.5)
                    .color(p.muted),
            );
            ui.push_id(ui.next_auto_id(), |ui| {
                book_ui(ui, path, size * 0.95, p, Some(360.0))
            });
        });
}

/// The document at `path`, read when it is first shown: its Markdown, its pictures handed
/// to the loader of `ctx` under addresses of their own.
pub fn document(ctx: &egui::Context, path: &Path) -> std::rc::Rc<Result<Document, String>> {
    DOCUMENTS.with(|m| {
        let mut m = m.borrow_mut();
        // ponytail: read and converted here, in the frame that first shows it (as large as
        // the settings say); move it to a thread like the PDF's if large documents stall
        let v = m.entry(path.to_path_buf()).or_insert_with(|| {
            let read = READS.with(|r| {
                r.set(r.get() + 1);
                r.get()
            });
            let doc = bounded(path, || content::read_document(path)).map(|d| {
                let mut pictures = HashMap::new();
                for pic in d.pictures {
                    let uri = format!("bytes://document/{read}/{}", pic.name);
                    ctx.include_bytes(uri.clone(), pic.bytes);
                    pictures.insert(pic.name, uri);
                }
                Document {
                    markdown: d.markdown,
                    pictures,
                }
            });
            DocumentView {
                doc: std::rc::Rc::new(doc),
                seen: Instant::now(),
            }
        });
        v.seen = Instant::now();
        v.doc.clone()
    })
}

/// The Markdown of a document, drawn as a note is. A link in it is clicked like a note's
/// (`out`).
fn document_ui(
    ui: &mut egui::Ui,
    doc: &Document,
    rx: &crate::md::Rx,
    out: &mut Vec<crate::md::Click>,
) {
    if doc.markdown.trim().is_empty() {
        ui.label(RichText::new(crate::i18n::tr("This document is empty.")).color(rx.p.muted));
        return;
    }
    let lines: Vec<&str> = doc.markdown.split('\n').collect();
    let pictures = |name: &str| doc.pictures.get(name).cloned();
    // (after an empty line: what a document starts with is no front matter of a note)
    let rx = crate::md::Rx {
        lines: &lines,
        folded: &[],
        scroll_line: None,
        pictures: Some(&pictures),
        ..*rx
    };
    ui.spacing_mut().item_spacing.y = 2.0;
    crate::md::render(ui, &lines, 1, &rx, out);
}

/// A document as a whole tab: a line that says what it is, then its text at the width of
/// a note (`width`, with `side` beside it).
pub fn document_view(
    ui: &mut egui::Ui,
    path: &Path,
    rx: &crate::md::Rx,
    width: f32,
    side: f32,
    out: &mut Vec<crate::md::Click>,
) {
    let doc = document(ui.ctx(), path);
    let doc = match &*doc {
        Ok(doc) => doc,
        Err(e) => {
            if egui::Frame::new()
                .inner_margin(egui::Margin {
                    left: 16,
                    right: 8,
                    top: 6,
                    bottom: 0,
                })
                .show(ui, |ui| unread(ui, rx.p, path, e))
                .inner
            {
                load_whole(path);
            }
            return;
        }
    };
    egui::ScrollArea::vertical()
        .id_salt(("document", path))
        .auto_shrink(false)
        .show(ui, |ui| {
            ui.horizontal_top(|ui| {
                ui.add_space(side);
                ui.vertical(|ui| {
                    ui.set_width(width);
                    ui.add_space(6.0);
                    let kind = path
                        .extension()
                        .map(|e| e.to_string_lossy().to_uppercase())
                        .unwrap_or_default();
                    ui.label(
                        RichText::new(format!(
                            "{kind} · {}",
                            crate::i18n::tr("shown as text; it is not changed here")
                        ))
                        .size(12.5)
                        .color(rx.p.muted),
                    );
                    ui.add_space(8.0);
                    document_ui(ui, doc, rx, out);
                    ui.add_space(60.0);
                });
            });
        });
}

/// `![[Letter.docx]]` inside a note: the document in a frame that scrolls.
pub fn document_embed(
    ui: &mut egui::Ui,
    path: &Path,
    rx: &crate::md::Rx,
    out: &mut Vec<crate::md::Click>,
) {
    let p = rx.p;
    let doc = document(ui.ctx(), path);
    egui::Frame::new()
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(6.0)
        .inner_margin(8.0)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new(path.file_name().unwrap_or_default().to_string_lossy())
                    .size(12.5)
                    .color(p.muted),
            );
            match &*doc {
                Err(e) => {
                    if unread(ui, p, path, e) {
                        load_whole(path);
                    }
                }
                Ok(doc) => {
                    let sub = crate::md::Rx {
                        depth: rx.depth + 1,
                        size: rx.size * 0.95,
                        ..*rx
                    };
                    egui::ScrollArea::vertical()
                        .id_salt(("document embed", path, ui.next_auto_id()))
                        .max_height(360.0)
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            document_ui(ui, doc, &sub, out);
                        });
                }
            }
        });
}

/// The zoom a click on − or + gives from `now`: a step, within what can be shown (`most`).
fn zoom_step(now: f32, up: bool, most: f32) -> f32 {
    (if up { now * 1.25 } else { now / 1.25 }).clamp(0.05, most.max(0.05))
}

/// A picture as a whole tab: at the size that fits the pane (never larger than it is), or at
/// the zoom chosen, with bars to move it where it is larger than the pane.
pub fn image_view(ui: &mut egui::Ui, path: &Path, p: &Pal) {
    let tr = crate::i18n::tr;
    let uri = crate::md::file_uri(path);
    // its size, once it is read (an SVG: the size it gives itself)
    let natural = ui
        .ctx()
        .try_load_texture(
            &uri,
            egui::TextureOptions::default(),
            egui::load::SizeHint::default(),
        )
        .ok()
        .and_then(|t| t.size())
        .filter(|n| n.x >= 1.0 && n.y >= 1.0);
    let zoom = ZOOM.with(|z| z.borrow().get(path).copied());
    let room = (ui.available_size() - Vec2::new(40.0, 70.0)).max(Vec2::splat(40.0));
    let fit = natural.map_or(1.0, |n| (room.x / n.x).min(room.y / n.y).min(1.0));
    // an SVG is drawn anew at the size shown: no larger than a texture can be
    let most = match natural {
        Some(n) if content::is_svg(&path.to_string_lossy()) => {
            (ui.ctx().input(|i| i.max_texture_side) as f32
                / ui.ctx().pixels_per_point()
                / n.x.max(n.y))
            .min(16.0)
        }
        _ => 16.0,
    };
    let mut set = None;
    ui.horizontal(|ui| {
        ui.add_space(16.0);
        if let Some(n) = natural {
            ui.label(
                RichText::new(format!("{:.0} × {:.0}", n.x, n.y))
                    .size(12.5)
                    .color(p.muted),
            );
            let now = zoom.unwrap_or(fit);
            if ui.small_button("−").on_hover_text(tr("Zoom out")).clicked() {
                set = Some(Some(zoom_step(now, false, most)));
            }
            ui.label(RichText::new(format!("{:.0}%", now * 100.0)).size(12.5));
            if ui.small_button("+").on_hover_text(tr("Zoom in")).clicked() {
                set = Some(Some(zoom_step(now, true, most)));
            }
            if ui
                .add(egui::Button::selectable(
                    zoom.is_none(),
                    RichText::new(tr("Fit")).size(12.5),
                ))
                .clicked()
            {
                set = Some(None);
            }
            if ui
                .add(egui::Button::selectable(
                    zoom == Some(1.0),
                    RichText::new("100%").size(12.5),
                ))
                .clicked()
            {
                set = Some(Some(1.0f32.min(most)));
            }
        }
    });
    if let Some(z) = set {
        ZOOM.with(|m| match z {
            Some(z) => m.borrow_mut().insert(path.to_path_buf(), z),
            None => m.borrow_mut().remove(path),
        });
    }
    egui::ScrollArea::both()
        .id_salt(("image", path))
        .auto_shrink(false)
        .show(ui, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(12.0);
                let image = egui::Image::new(uri);
                match (zoom, natural) {
                    (Some(z), Some(n)) => ui.add(image.fit_to_exact_size(n * z)),
                    _ => ui.add(image.max_size(room)),
                };
                ui.add_space(12.0);
            });
        });
}

/// A file the app shows nothing of: its name, what is known of it, and a button that hands
/// it to the program the system uses for it. True: the button was clicked.
pub fn other_view(ui: &mut egui::Ui, path: &Path, p: &Pal) -> bool {
    let tr = crate::i18n::tr;
    let name = path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let facts = content::facts(path);
    let mut open = false;
    ui.add_space(48.0);
    ui.vertical_centered(|ui| {
        ui.label(RichText::new(name).size(20.0).strong().color(p.text));
        ui.add_space(6.0);
        ui.label(RichText::new(tr("Notes Vault does not show files of this kind.")).color(p.muted));
        ui.add_space(16.0);
        let mut row = |label: &str, value: String| {
            ui.label(
                RichText::new(format!("{}: {value}", tr(label)))
                    .size(13.0)
                    .color(p.muted),
            );
        };
        if let Some(ext) = path.extension() {
            row("Type", ext.to_string_lossy().to_uppercase());
        }
        match &facts {
            Some(f) => {
                row("Size", content::size_text(f.size));
                if let Some(m) = &f.modified {
                    row("Modified", m.clone());
                }
            }
            None => row("Size", tr("The file could not be read.").to_string()),
        }
        if let Some(folder) = path.parent() {
            row(
                "Folder",
                folder
                    .display()
                    .to_string()
                    .trim_start_matches(r"\\?\")
                    .to_string(),
            );
        }
        ui.add_space(18.0);
        open = ui
            .add_enabled(
                facts.is_some(),
                egui::Button::new(tr("Open in default app")),
            )
            .on_hover_text(tr("Opens the file in the program your system uses for it."))
            .clicked();
    });
    open
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("nv-gui-files-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d.canonicalize().unwrap()
    }

    /// All that is shown in a frame of `add`, as the labels have it.
    fn texts(add: impl FnMut(&mut egui::Ui)) -> Vec<String> {
        let ctx = egui::Context::default();
        let mut add = add;
        let mut seen = vec![];
        // (twice: a table sizes its columns in the first frame)
        for _ in 0..2 {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    Vec2::new(900.0, 600.0),
                )),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| add(ui));
            out.textures_delta.clear();
            seen.clear();
            out.shapes.iter().for_each(|s| collect(&s.shape, &mut seen));
        }
        seen
    }

    /// The texts of a shape, also of those it holds.
    fn collect(shape: &egui::Shape, out: &mut Vec<String>) {
        match shape {
            egui::Shape::Text(t) => out.push(t.galley.text().to_string()),
            egui::Shape::Vec(v) => v.iter().for_each(|s| collect(s, out)),
            _ => {}
        }
    }

    /// A line is shown whole, its parts in their colours and the rest as text; a line too
    /// long is cut at a character.
    #[test]
    fn a_line_is_coloured_and_cut() {
        let p = crate::md::pal(true);
        let line = "\"ü\": 12";
        let job = line_job(
            line,
            &[(0, 4, Token::Name), (6, 8, Token::Number)],
            14.0,
            &p,
        );
        assert_eq!(job.text, line);
        let color = |at: usize| {
            job.sections
                .iter()
                .find(|s| s.byte_range.start.0 <= at && at < s.byte_range.end.0)
                .unwrap()
                .format
                .color
        };
        assert_eq!(
            (
                color(4),
                color(0) != p.text,
                color(6) != p.text,
                color(0) != color(6)
            ),
            (p.text, true, true, true)
        );
        // marks that are out of order, inside a character or past the end colour nothing wrongly
        assert_eq!(
            line_job(
                line,
                &[
                    (6, 8, Token::Number),
                    (0, 2, Token::Name),
                    (2, 99, Token::String)
                ],
                14.0,
                &p
            )
            .text,
            line
        );
        let long = "é".repeat(MAX_COLS + 50);
        let cut = line_job(&long, &[(0, long.len(), Token::String)], 14.0, &p).text;
        assert_eq!(
            (cut.chars().count(), cut.ends_with(" …")),
            (MAX_COLS + 2, true)
        );
    }

    /// A JSON file is shown formatted, line by line, and as it is in the file once that is
    /// asked for; a change of the file is read when it is forgotten.
    #[test]
    fn a_text_file_is_shown_in_both_views() {
        let d = dir("json");
        let path = d.join("data.json");
        std::fs::write(&path, "{\"name\":\"Ada\",\"n\":[1,2]}").unwrap();
        let p = crate::md::pal(false);
        let seen = texts(|ui| text_view(ui, &path, Lang::Json, 14.0, &p));
        assert!(seen.iter().any(|t| t == "  \"name\": \"Ada\","), "{seen:?}");
        assert!(
            seen.iter()
                .any(|t| t.contains("JSON") && t.contains("7 lines") && t.contains("UTF-8")),
            "{seen:?}"
        );
        assert!(
            seen.iter().any(|t| t == "Formatted") && seen.iter().any(|t| t == "As in file"),
            "{seen:?}"
        );
        toggle_raw(&path);
        let seen = texts(|ui| text_view(ui, &path, Lang::Json, 14.0, &p));
        assert!(
            seen.iter().any(|t| t == "{\"name\":\"Ada\",\"n\":[1,2]}")
                && seen.iter().any(|t| t.contains("1 lines")),
            "{seen:?}"
        );
        toggle_raw(&path);
        std::fs::write(&path, "[]").unwrap();
        forget(&path);
        let seen = texts(|ui| text_view(ui, &path, Lang::Json, 14.0, &p));
        assert!(
            seen.iter().any(|t| t == "[]") && !seen.iter().any(|t| t == "Formatted"),
            "{seen:?}"
        );
        forget(&path);
        let _ = std::fs::remove_dir_all(d);
    }

    /// A CSV file is a table under its first row; as it is in the file, it is its lines. A
    /// file that is no text, or is empty, says so.
    #[test]
    fn a_csv_file_is_a_table() {
        let d = dir("csv");
        let (csv, bin, empty) = (d.join("t.csv"), d.join("b.txt"), d.join("e.txt"));
        std::fs::write(&csv, "name;city\nAda;\"London\nUK\"\nBob;Paris\n").unwrap();
        std::fs::write(&bin, [0u8, 0, 0, 0, 1]).unwrap();
        std::fs::write(&empty, "").unwrap();
        let p = crate::md::pal(false);
        let seen = texts(|ui| text_view(ui, &csv, Lang::Csv, 14.0, &p));
        for want in ["name", "city", "Ada", "London …", "Bob", "Paris", "Table"] {
            assert!(seen.iter().any(|t| t == want), "{want}: {seen:?}");
        }
        assert!(seen.iter().any(|t| t.contains("2 rows")), "{seen:?}");
        toggle_raw(&csv);
        let seen = texts(|ui| text_view(ui, &csv, Lang::Csv, 14.0, &p));
        assert!(
            seen.iter().any(|t| t == "name;city") && seen.iter().any(|t| t.contains("4 lines")),
            "{seen:?}"
        );
        toggle_raw(&csv);
        let seen = texts(|ui| text_view(ui, &bin, Lang::Plain, 14.0, &p));
        assert_eq!(seen, ["This file is no text: it is not shown."]);
        let seen = texts(|ui| text_view(ui, &empty, Lang::Plain, 14.0, &p));
        assert!(seen.iter().any(|t| t == "This file is empty."), "{seen:?}");
        [&csv, &bin, &empty].into_iter().for_each(|f| forget(f));
        let _ = std::fs::remove_dir_all(d);
    }

    /// A workbook is the table of one of its sheets, the others a click away; what is no
    /// workbook says so.
    #[test]
    fn a_workbook_is_its_sheets() {
        let d = dir("book");
        let (book, bad) = (d.join("b.xlsx"), d.join("bad.xlsx"));
        std::fs::write(
            &book,
            content::sheets::fixture::xlsx(&[
                (
                    "Stock",
                    &[&["Fruit", "Count"], &["Apple", "3"], &["Pear", "0.5"]],
                ),
                ("Notes", &[]),
                ("Third", &[&["only"]]),
            ]),
        )
        .unwrap();
        std::fs::write(&bad, "no workbook").unwrap();
        let p = crate::md::pal(false);
        let seen = texts(|ui| book_view(ui, &book, 14.0, &p));
        for want in [
            "Stock",
            "Notes",
            "Third",
            "Fruit",
            "Count",
            "Apple",
            "3",
            "Pear",
            "0.5",
            "XLSX · 2 rows",
        ] {
            assert!(seen.iter().any(|t| t == want), "{want}: {seen:?}");
        }
        assert!(!seen.iter().any(|t| t == "only"), "{seen:?}");
        BOOKS.with(|m| m.borrow_mut().get_mut(&book).unwrap().sheet = 1);
        let seen = texts(|ui| book_view(ui, &book, 14.0, &p));
        assert!(
            seen.iter().any(|t| t == "This sheet is empty.") && !seen.iter().any(|t| t == "Apple"),
            "{seen:?}"
        );
        // (a sheet that is not there any more: the last one)
        BOOKS.with(|m| m.borrow_mut().get_mut(&book).unwrap().sheet = 9);
        let seen = texts(|ui| book_embed(ui, &book, 14.0, &p));
        assert!(
            seen.iter().any(|t| t == "only") && seen.iter().any(|t| t == "b.xlsx"),
            "{seen:?}"
        );
        let seen = texts(|ui| book_view(ui, &bad, 14.0, &p));
        assert_eq!(seen, ["This workbook could not be read."]);
        [&book, &bad].into_iter().for_each(|f| forget(f));
        assert!(BOOKS.with(|m| m.borrow().is_empty()));
        let _ = std::fs::remove_dir_all(d);
    }

    /// A document is drawn as the Markdown made from it, with its pictures; embedded in a
    /// note it is the same in a frame. What is no document says so.
    #[test]
    fn a_document_is_drawn_as_markdown() {
        let d = dir("docx");
        let (doc, bad) = (d.join("Letter.docx"), d.join("bad.docx"));
        std::fs::write(&doc, content::docx::fixture::sample()).unwrap();
        std::fs::write(&bad, "no document").unwrap();
        let p = crate::md::pal(false);
        let resolve = |_: &str| None;
        let seen = texts(|ui| {
            let rx = crate::md::Rx::new(&p, 14.0, &d, &resolve);
            document_view(ui, &doc, &rx, 600.0, 16.0, &mut vec![]);
        });
        assert!(
            seen.iter().any(|t| t == "Report")
                && seen.iter().any(|t| t.contains("Fruit is"))
                && seen.iter().any(|t| t == "Pear")
                && seen.iter().any(|t| t == "Count"),
            "{seen:?}"
        );
        assert!(
            seen.iter().any(|t| t.starts_with("DOCX · "))
                && !seen
                    .iter()
                    .any(|t| t.contains("could not be found") || t.contains("image1")),
            "{seen:?}"
        );
        let held = document(&egui::Context::default(), &doc);
        let held = held.as_ref().as_ref().unwrap();
        assert_eq!(held.pictures.keys().collect::<Vec<_>>(), ["image1.png"]);
        assert!(
            held.pictures["image1.png"].starts_with("bytes://document/")
                && held.pictures["image1.png"].ends_with("/image1.png")
        );
        let seen = texts(|ui| {
            let rx = crate::md::Rx::new(&p, 14.0, &d, &resolve);
            document_embed(ui, &doc, &rx, &mut vec![]);
            document_embed(ui, &bad, &rx, &mut vec![]);
        });
        assert!(
            seen.iter().any(|t| t == "Letter.docx")
                && seen.iter().any(|t| t == "Report")
                && seen.iter().any(|t| t == "This document could not be read."),
            "{seen:?}"
        );
        // a presentation is drawn the same way: its slides as an outline
        let deck = d.join("Talk.pptx");
        std::fs::write(&deck, content::pptx::fixture::sample()).unwrap();
        let seen = texts(|ui| {
            let rx = crate::md::Rx::new(&p, 14.0, &d, &resolve);
            document_view(ui, &deck, &rx, 600.0, 16.0, &mut vec![]);
        });
        assert!(
            seen.iter().any(|t| t == "1. Fruit report")
                && seen.iter().any(|t| t == "2. Stock")
                && seen.iter().any(|t| t == "three left")
                && seen.iter().any(|t| t.starts_with("PPTX · ")),
            "{seen:?}"
        );
        forget(&deck);
        gc(&egui::Context::default());
        // forgotten: its pictures are let go of with the next frame
        [&doc, &bad].into_iter().for_each(|f| forget(f));
        assert!(DOCUMENTS.with(|m| m.borrow().is_empty()) && STALE.with(|s| s.borrow().len()) == 1);
        gc(&egui::Context::default());
        assert!(STALE.with(|s| s.borrow().is_empty()));
        let _ = std::fs::remove_dir_all(d);
    }

    /// A text file and an SVG picture of the vault open in a tab of the app: neither is
    /// handed to another program.
    #[test]
    fn text_files_and_svg_open_in_the_app() {
        use notes_core::workspace::Tab;
        let d = dir("open");
        for (name, text) in [
            ("Note.md", "n"),
            ("data.json", "{}"),
            ("t.csv", "a,b\n"),
            ("log.txt", "x"),
            ("c.yaml", "a: 1"),
            ("f.xml", "<a/>"),
            ("page.html", "<p>x</p>"),
            ("book.xlsx", "PK"),
            ("Letter.docx", "PK"),
            ("Talk.pptx", "PK"),
            ("old.doc", "x"),
            ("pack.zip", "x"),
            (
                "draw.svg",
                "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"4\" height=\"4\"/>",
            ),
        ] {
            std::fs::write(d.join(name), text).unwrap();
        }
        let mut app = crate::App::new();
        app.core.sessions.clear();
        assert!(app.switch_vault(d.clone()));
        for name in [
            "data.json",
            "t.csv",
            "log.txt",
            "c.yaml",
            "f.xml",
            "page.html",
            "book.xlsx",
            "Letter.docx",
            "Talk.pptx",
            "draw.svg",
            "old.doc",
            "pack.zip",
        ] {
            app.open(name.into(), false);
            assert_eq!(
                (app.tab(), app.error.is_none()),
                (Tab::File(name.into()), true),
                "{name}"
            );
        }
        let _ = std::fs::remove_dir_all(d);
    }

    /// A file longer than the settings allow says so under what is shown of it, and is
    /// shown whole once that is asked for; a file too large to be opened offers the same.
    #[test]
    fn a_file_that_is_cut_says_so_and_is_loaded_whole() {
        use content::{Limits, set_limits};
        let d = dir("cut");
        let p = crate::md::pal(false);
        let long = d.join("long.txt");
        std::fs::write(&long, format!("{}end of it\n", "line\n".repeat(300_000))).unwrap();
        set_limits(Limits {
            view_text_mb: 1,
            view_rows: 1,
            ..Limits::DEFAULT
        });
        let seen = texts(|ui| text_view(ui, &long, Lang::Plain, 14.0, &p));
        assert!(
            seen.iter()
                .any(|t| t == "Only the first 1 MB of this file are shown.")
                && seen.iter().any(|t| t == "Load the whole file"),
            "{:?}",
            &seen[..seen.len().min(4)]
        );
        load_whole(&long);
        let seen = texts(|ui| text_view(ui, &long, Lang::Plain, 14.0, &p));
        assert!(
            seen.iter().any(|t| t.contains("300001"))
                && !seen.iter().any(|t| t == "Load the whole file"),
            "{:?}",
            &seen[..seen.len().min(4)]
        );
        // a sheet: its rows
        let book = d.join("b.xlsx");
        std::fs::write(
            &book,
            content::sheets::fixture::xlsx(&[("One", &[&["a"], &["1"], &["2"]])]),
        )
        .unwrap();
        let seen = texts(|ui| book_view(ui, &book, 14.0, &p));
        assert!(
            seen.iter().any(|t| t == "Only the first 1 rows are shown.")
                && seen.iter().any(|t| t == "Load the whole file"),
            "{seen:?}"
        );
        load_whole(&book);
        let seen = texts(|ui| book_view(ui, &book, 14.0, &p));
        assert!(
            seen.iter().any(|t| t == "2") && !seen.iter().any(|t| t == "Load the whole file"),
            "{seen:?}"
        );
        set_limits(Limits::DEFAULT);
        let _ = std::fs::remove_dir_all(d);
    }

    /// A file the app shows nothing of says what it is, and offers the program of the system.
    #[test]
    fn a_file_of_another_kind_says_what_it_is() {
        let d = dir("other");
        let path = d.join("old.doc");
        std::fs::write(&path, vec![b'x'; 1536]).unwrap();
        let p = crate::md::pal(false);
        let seen = texts(|ui| {
            other_view(ui, &path, &p);
        });
        for want in [
            "old.doc",
            "Type: DOC",
            "Size: 1.5 KB",
            "Open in default app",
        ] {
            assert!(seen.iter().any(|t| t == want), "{want}: {seen:?}");
        }
        assert!(
            seen.iter().any(|t| t.starts_with("Modified: 20")),
            "{seen:?}"
        );
        let _ = std::fs::remove_dir_all(d);
    }

    /// A picture is loaded from its file, whatever its path looks like: one that starts with
    /// a drive is not taken for the name of a machine.
    #[test]
    fn a_picture_is_loaded_from_its_file() {
        use crate::md::file_uri;
        assert_eq!(file_uri(Path::new("/home/a/p.png")), "file:///home/a/p.png");
        assert_eq!(
            file_uri(Path::new(r"C:\Users\a\p.png")),
            r"file:///C:\Users\a\p.png"
        );
        assert_eq!(
            file_uri(Path::new(r"\\?\C:\Users\a\p.png")),
            r"file:///\\?\C:\Users\a\p.png"
        );
        assert_eq!(
            file_uri(Path::new(r"\\server\share\p.png")),
            r"file://server\share\p.png"
        );
        // the loader reads the very file: as a tab shows it
        let d = dir("uri");
        let pic = d.join("dot one.png");
        std::fs::write(&pic, content::docx::fixture::png()).unwrap();
        // (also the path as the app holds it, which is not the long form `canonicalize` gives)
        let plain = PathBuf::from(pic.display().to_string().trim_start_matches(r"\\?\"));
        let ctx = egui::Context::default();
        egui_extras::install_image_loaders(&ctx);
        for path in [&pic, &plain] {
            let uri = file_uri(path);
            let mut loaded = None;
            for _ in 0..400 {
                match ctx.try_load_bytes(&uri) {
                    Ok(egui::load::BytesPoll::Ready { bytes, .. }) => {
                        loaded = Some(bytes.len());
                        break;
                    }
                    Ok(egui::load::BytesPoll::Pending { .. }) => {
                        std::thread::sleep(Duration::from_millis(5))
                    }
                    Err(e) => panic!("{uri}: {e}"),
                }
            }
            assert_eq!(loaded, Some(content::docx::fixture::png().len()), "{uri}");
        }
        let _ = std::fs::remove_dir_all(d);
    }

    /// What a cell shows of a long or many-lined value, and the steps of the zoom.
    #[test]
    fn cells_and_zoom_steps_stay_within_bounds() {
        assert_eq!(
            (
                cell_text("a"),
                cell_text("a\nb"),
                cell_text("a\n"),
                cell_text("")
            ),
            (
                "a".to_string(),
                "a …".to_string(),
                "a".to_string(),
                String::new()
            )
        );
        assert_eq!(
            cell_text(&"ü".repeat(MAX_CELL + 5)).chars().count(),
            MAX_CELL + 1
        );
        assert_eq!(
            (
                zoom_step(1.0, true, 16.0),
                zoom_step(1.0, false, 16.0),
                zoom_step(15.0, true, 16.0),
                zoom_step(0.05, false, 16.0),
                zoom_step(1.0, true, 1.1)
            ),
            (1.25, 0.8, 16.0, 0.05, 1.1)
        );
    }
}
