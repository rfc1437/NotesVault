//! The files of a vault that are no notes, for the app: what kind each is, and with that
//! which view shows it (`FileKind`); where a file is, for the views of the system that read
//! it themselves (`at`); a text or data file as the core formats it (`text_file`); and a
//! picture the system does not read, as pixels (`picture`: an SVG drawn at the size asked
//! for, `qoi` and the `pnm` family decoded and made smaller).
//!
//! What is read here comes from a vault that may have been cloned from anywhere: a file is
//! read up to a bound, a picture is no larger than a bound in what it holds and in what is
//! made of it, and what cannot be read is said (`Unreadable`), never a panic.
use crate::offsets::units_at;
use crate::thread::Host;
use notes_core::content::{self, Kind, Lang, code};
use notes_core::i18n::tr;
use notes_core::paths::inside;
use notes_core::workspace::Tab;
use resvg::{tiny_skia, usvg};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

/// What a file of the vault is, by its name: which view a tab or an embed shows it in.
#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileKind {
    Note,
    Canvas,
    Base,
    /// a picture the system reads itself (ImageIO), from its file (`NotesApp::file_path`)
    Picture,
    /// a picture the system does not read (`qoi`, `pnm`, `pbm`, `pgm`, `ppm`): shown from its
    /// pixels (`NotesApp::picture`)
    Pixels,
    /// an SVG: shown from its pixels, drawn at the size it is shown in (`NotesApp::picture`)
    Svg,
    /// for PDFKit, from its file
    Pdf,
    /// for AVFoundation, from its file
    Audio,
    /// a text or data file (`txt`, `json`, `xml`, `yaml`, `csv`…, the source of a web page),
    /// and a script, which is shown as text and never run: `NotesApp::text_file`
    Text,
    /// a workbook, a document of a word processor, a presentation: for Quick Look, from its
    /// file
    Office,
    /// anything else: for Quick Look and the share sheet, from its file
    Other,
}

/// The extensions of the pictures that are decoded here, because ImageIO does not read
/// them (lower case). Every other of `content::IMAGES` but `svg` is the system's.
const DECODED: [&str; 5] = ["qoi", "pnm", "pbm", "pgm", "ppm"];

impl FileKind {
    /// The kind of the file `rel`: as the core chooses its tab (`Tab::of_file`), and among
    /// the files that are no notes by what they hold (`content::kind`).
    pub(crate) fn of(rel: &Path) -> FileKind {
        match Tab::of_file(rel.to_path_buf()) {
            Tab::Note(_) => FileKind::Note,
            Tab::Canvas(_) => FileKind::Canvas,
            Tab::Base(_) => FileKind::Base,
            Tab::Script(_) => FileKind::Text,
            _ => match content::kind_of(rel) {
                Kind::Image if content::is_svg(&rel.to_string_lossy()) => FileKind::Svg,
                Kind::Image
                    if DECODED.contains(&content::extension(&rel.to_string_lossy()).as_str()) =>
                {
                    FileKind::Pixels
                }
                Kind::Image => FileKind::Picture,
                Kind::Pdf => FileKind::Pdf,
                Kind::Audio => FileKind::Audio,
                Kind::Text(_) => FileKind::Text,
                Kind::Sheets | Kind::Document | Kind::Slides => FileKind::Office,
                Kind::Other => FileKind::Other,
            },
        }
    }
}

/// What the file named `rel` is (a path will do; upper and lower case are the same): which
/// view shows it. By its name alone: there need be no such file.
#[uniffi::export]
pub fn file_kind(rel: String) -> FileKind {
    FileKind::of(Path::new(&rel))
}

/// Where the file `rel` of the open vault is, for who reads it: none where no vault is
/// open, where `rel` is no path inside the vault as it is written (a way up, another
/// root), where nothing or no file stands there, and where the file stands outside the
/// folder of the vault once every link on the way is followed. A vault that was cloned may
/// hold links to anywhere: nothing outside it is read, shown or handed on.
///
/// The path is the one that was looked at, every link followed: who reads it reads the
/// file that was found to be in the vault, not what a link on the way leads to.
pub(crate) fn at(host: &Host, rel: &Path) -> Option<PathBuf> {
    let root = host.core.vault.folder()?;
    if !inside(rel) {
        return None;
    }
    let real = std::fs::canonicalize(root.join(rel)).ok()?;
    (real.starts_with(std::fs::canonicalize(root).ok()?) && real.is_file()).then_some(real)
}

// ---------- text and data files ----------

/// What a part of a text file is, for its colour (`notes_content::code::Token`).
#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextToken {
    /// `true`, `false`, `null`; the name of an XML element
    Keyword,
    /// a string value, with its quotes
    String,
    Number,
    Comment,
    /// the key of a value; the name of an attribute
    Name,
    /// what is about the document, not in it: `<?xml …?>`, `<!DOCTYPE …>`, `---`
    Meta,
}

/// A part of the text of a file that has a colour, in UTF-16 units: from `start` to before
/// `end`.
#[derive(uniffi::Record, Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextMark {
    pub start: u32,
    pub end: u32,
    pub token: TextToken,
}

/// The view a text file has beside its text as it is in the file.
#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextViews {
    /// none: there is one view
    One,
    /// its text formatted (JSON, XML that is not written so already)
    Formatted,
    /// its rows as a table (CSV, TSV)
    Table,
}

/// The rows of a CSV or TSV file, as the file has them: a row may have fewer cells than
/// the table has columns (`cols`), also the head, and the cells it has not are empty. A
/// cell shows the first line of its value, cut where it is long.
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct TextTable {
    /// how many columns the table has: the cells of its longest row (200 at most)
    pub cols: u32,
    /// the first row of the file
    pub head: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

/// A text or data file as it is shown.
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct TextDoc {
    /// what it is, as the line above it says: `JSON · 12 lines · UTF-8`
    pub summary: String,
    /// the view it has beside the one that shows it as it is in the file
    pub views: TextViews,
    /// Its text, formatted where that was asked for and the file has such a view; empty
    /// where its table is shown. Line ends are `\n`; the line break at the end of the file
    /// makes no empty line; a line of more than 4000 characters is cut and ends in ` …`.
    pub text: String,
    /// the parts of `text` that have a colour, in its order
    pub marks: Vec<TextMark>,
    /// how many lines `text` has
    pub lines: u32,
    /// its rows, where the formatted view was asked for and the file is a table
    pub table: Option<TextTable>,
    /// what is not shown of it, in the words of the core: columns of a wide table, rows of
    /// a long one, and what follows the megabytes that are read of a long file
    pub notices: Vec<String>,
    /// the file is longer than what was read, and `whole` reads more of it
    pub more: bool,
}

/// What `NotesApp::text_file` answers.
#[derive(uniffi::Enum, Clone, Debug, PartialEq, Eq)]
pub enum TextFile {
    Text {
        doc: TextDoc,
    },
    /// the file is no text, or could not be read: why, in the words of the core
    Unreadable {
        why: String,
    },
}

/// How many megabytes of a text file are read at most, whatever the preference says and
/// also where all of the file is asked for: its text is held in memory several times over
/// on its way to the screen.
const MOST_TEXT_MB: u32 = 64;
/// How many characters of a line are shown, as in the window.
const MAX_COLS: usize = 4000;
/// How many columns of a table are shown, as in the window.
const MAX_TABLE_COLS: usize = 200;
/// How many characters of a value are shown in its cell, as in the window.
const MAX_CELL: usize = 200;
/// How many cells of a table are handed over (a row without any counts as one): the window
/// lays out the rows in sight alone, here each cell is a text of its own on its way to the
/// screen. The rows after these are not shown, and a notice says so.
pub(crate) const MOST_TABLE_CELLS: usize = 200_000;

/// What a text file is written in, where `rel` is one: a script is plain text here.
fn lang_of(rel: &Path) -> Option<Lang> {
    content::text_lang(rel).or_else(|| notes_core::script::is_script(rel).then_some(Lang::Plain))
}

/// The text or data file `rel` of the open vault as it is shown (`content::read_text`, as
/// the window and the terminal read it): formatted or as a table (`formatted`) where it
/// has such a view, else as it is in the file; its first megabytes as the preference says
/// (`Pref::ViewTextMb`), or (`whole`) as much of it as is read at all (`MOST_TEXT_MB`).
/// None: no such file in the vault, or none that is shown as text.
pub(crate) fn text_file(host: &Host, rel: &Path, formatted: bool, whole: bool) -> Option<TextFile> {
    let lang = lang_of(rel)?;
    let at = at(host, rel)?;
    let was = content::limits();
    let megabytes = if whole || was.view_text_mb == 0 {
        MOST_TEXT_MB
    } else {
        was.view_text_mb.min(MOST_TEXT_MB)
    };
    content::set_limits(content::Limits {
        view_text_mb: megabytes,
        ..was
    });
    let read = content::read_text(&at, lang);
    content::set_limits(was);
    let doc = match read {
        Ok(doc) => doc,
        Err(why) => return Some(TextFile::Unreadable { why }),
    };
    let table = doc.table.as_ref().filter(|_| formatted);
    let shown = doc.text(formatted);
    let name = if notes_core::script::is_script(rel) {
        "PYTHON".to_string()
    } else {
        doc.lang.name().to_uppercase()
    };
    let what = match table {
        Some(t) => tr("{} rows").replace("{}", &t.rows.len().saturating_sub(1).to_string()),
        None => tr("{} lines").replace("{}", &content::text::lines(shown).len().to_string()),
    };
    let mut notices = vec![];
    if table.is_some_and(|t| t.cols > MAX_TABLE_COLS) {
        notices.push(
            tr("Only the first {} columns are shown.").replace("{}", &MAX_TABLE_COLS.to_string()),
        );
    }
    if doc.truncated {
        notices.push(
            tr("Only the first {} MB of this file are shown.")
                .replace("{}", &megabytes.to_string()),
        );
    }
    let (text, marks, lines) = match table {
        Some(_) => (String::new(), vec![], 0),
        None => lines_of(doc.lang, shown),
    };
    let table = table.map(table_of);
    if let Some((shown, of)) = table.as_ref().map(|t| {
        (
            t.rows.len(),
            doc.table
                .as_ref()
                .map_or(0, |all| all.rows.len().saturating_sub(1)),
        )
    }) && shown < of
    {
        // (before what says how much of the file was read at all)
        let at = notices.len() - usize::from(doc.truncated);
        notices.insert(
            at,
            tr("Only the first {} rows are shown.").replace("{}", &shown.to_string()),
        );
    }
    Some(TextFile::Text {
        doc: TextDoc {
            summary: format!("{name} · {what} · {}", doc.encoding.name()),
            views: if doc.table.is_some() {
                TextViews::Table
            } else if doc.pretty.is_some() {
                TextViews::Formatted
            } else {
                TextViews::One
            },
            text,
            marks,
            lines,
            table,
            notices,
            more: doc.truncated && megabytes < MOST_TEXT_MB,
        },
    })
}

/// `text`, written in `lang`, as its lines are shown: each cut where it is long, the parts
/// that have a colour (`code::spans`) in UTF-16 units of what is shown, and how many lines.
fn lines_of(lang: Lang, text: &str) -> (String, Vec<TextMark>, u32) {
    let by_line = code::by_line(text, &code::spans(lang, text));
    let lines = content::text::lines(text);
    let mut out = String::with_capacity(text.len());
    // (the bytes of `out` each part begins and ends at, in rising order)
    let mut parts = vec![];
    for (i, line) in lines.iter().enumerate() {
        if i > 0 {
            out.push('\n');
        }
        // (only a long line is counted through)
        let cut = if line.len() > MAX_COLS {
            line.char_indices().nth(MAX_COLS).map(|(i, _)| i)
        } else {
            None
        };
        let (start, end) = (out.len(), cut.unwrap_or(line.len()));
        let mut done = 0;
        for &(a, b, token) in by_line.get(i).map_or(&[][..], Vec::as_slice) {
            let (a, b) = (a.min(end), b.min(end));
            // (never back, and never inside a character)
            if a < done || b <= a || !line.is_char_boundary(a) || !line.is_char_boundary(b) {
                continue;
            }
            parts.push((start + a, start + b, token));
            done = b;
        }
        out.push_str(&line[..end]);
        if cut.is_some() {
            out.push_str(" …");
        }
    }
    let units = units_at(&out, parts.iter().flat_map(|p| [p.0, p.1]));
    let marks = parts
        .iter()
        .zip(units.as_chunks::<2>().0)
        .map(|(part, at)| TextMark {
            start: at[0],
            end: at[1],
            token: match part.2 {
                code::Token::Keyword => TextToken::Keyword,
                code::Token::String => TextToken::String,
                code::Token::Number => TextToken::Number,
                code::Token::Comment => TextToken::Comment,
                code::Token::Name => TextToken::Name,
                code::Token::Meta => TextToken::Meta,
            },
        })
        .collect();
    (out, marks, lines.len() as u32)
}

/// What a cell shows of a value: its first line, cut where it is long (as in the window).
fn cell_text(value: &str) -> String {
    let first = value.lines().next().unwrap_or("");
    match first.char_indices().nth(MAX_CELL) {
        Some((i, _)) => format!("{}…", &first[..i]),
        None if first.len() < value.trim_end().len() => format!("{first} …"),
        None => first.to_string(),
    }
}

/// The table of a CSV file as it is shown: its first row as the head, each row with the
/// cells it has (no more than `MAX_TABLE_COLS`), and of a long table the rows that
/// `MOST_TABLE_CELLS` cells make.
fn table_of(t: &content::csv::Table) -> TextTable {
    let cols = t.cols.min(MAX_TABLE_COLS);
    let mut left = MOST_TABLE_CELLS;
    let mut rows = t
        .rows
        .iter()
        .take_while(|row| {
            let fits = left > 0;
            left = left.saturating_sub(row.len().clamp(1, cols.max(1)));
            fits
        })
        .map(|row| {
            row.iter()
                .take(cols)
                .map(|v| cell_text(v))
                .collect::<Vec<_>>()
        });
    TextTable {
        cols: cols as u32,
        head: rows.next().unwrap_or_default(),
        rows: rows.collect(),
    }
}

// ---------- pictures ----------

/// What `NotesApp::picture` answers.
#[derive(uniffi::Enum, Clone, Debug, PartialEq, Eq)]
pub enum Picture {
    /// The picture as pixels: `width` × `height` of them, row after row from the top, four
    /// bytes each (red, green, blue, alpha), the colours **premultiplied** with the alpha
    /// (`CGImageAlphaInfo.premultipliedLast`), in sRGB. `natural_width` × `natural_height`
    /// is the size the picture has by itself: the pixels of its file, or the size an SVG
    /// gives itself.
    Pixels {
        width: u32,
        height: u32,
        natural_width: u32,
        natural_height: u32,
        rgba: Vec<u8>,
    },
    /// the file holds no picture that can be read, or one too large to be shown: why, in
    /// the words of the core
    Unreadable { why: String },
}

/// The longer side of what `picture` makes, at most, in pixels: what is asked for beyond it
/// is this (64 MB of pixels).
pub(crate) const MOST_PX: u32 = 4096;
/// How many pixels a picture may hold to be decoded (128 MB of them once decoded).
const MOST_SOURCE_PIXELS: u64 = 1 << 25;
/// How many bytes of a picture's file are read; a larger one is not shown.
const MOST_PICTURE_BYTES: usize = 128 << 20;
/// How many bytes of an SVG are read; a larger one is not shown.
const MOST_SVG_BYTES: usize = 32 << 20;

const NO_FILE: &str = "The file could not be read.";
const NO_PICTURE: &str = "This picture could not be read.";
const TOO_LARGE: &str = "This picture is too large to be shown here.";

/// The picture `rel` of the vault, whose file is at `at` (`at` of this module found it), as pixels,
/// its longer side `max_px` at most (and `MOST_PX` at most, and one at least): an SVG drawn
/// at that size, a picture of pixels made smaller where it is larger and left as it is
/// where it is not. None: the file is no picture that is shown from pixels
/// (`FileKind::Pixels`, `FileKind::Svg`). An error: why it is not shown, in English, for the
/// core to say in the language of the app (`unreadable`).
///
/// Asks nothing of the core: run on the thread that asked.
pub(crate) fn picture(rel: &Path, at: &Path, max_px: u32) -> Option<Result<Picture, &'static str>> {
    let max_px = max_px.clamp(1, MOST_PX);
    let (svg, most) = match FileKind::of(rel) {
        FileKind::Svg => (true, MOST_SVG_BYTES),
        FileKind::Pixels => (false, MOST_PICTURE_BYTES),
        _ => return None,
    };
    let Ok((bytes, more)) = notes_core::fs::read_start(at, most) else {
        return Some(Err(NO_FILE));
    };
    if more {
        return Some(Err(TOO_LARGE));
    }
    Some(if svg {
        drawn(&bytes, max_px)
    } else {
        decoded(rel, &bytes, max_px)
    })
}

/// Why a picture is not shown (an error of `picture`), in the language of the app: asked on
/// the core's thread, which is where the app's language is known.
pub(crate) fn unreadable(why: &'static str) -> Picture {
    Picture::Unreadable {
        why: tr(why).to_string(),
    }
}

/// The picture of pixels that `bytes` hold (the file named `rel`: `qoi`, or one of the `pnm`
/// family), no larger than `max_px`. An error: why not, to be said in the app's language.
fn decoded(rel: &Path, bytes: &[u8], max_px: u32) -> Result<Picture, &'static str> {
    let format = if content::extension(&rel.to_string_lossy()) == "qoi" {
        image::ImageFormat::Qoi
    } else {
        image::ImageFormat::Pnm
    };
    let reader = || image::ImageReader::with_format(std::io::Cursor::new(bytes), format);
    // (what the file says of its size, before anything is made of it)
    let (w, h) = reader().into_dimensions().map_err(|_| NO_PICTURE)?;
    if w == 0 || h == 0 {
        return Err(NO_PICTURE);
    }
    if u64::from(w) * u64::from(h) > MOST_SOURCE_PIXELS {
        return Err(TOO_LARGE);
    }
    let mut rgba = reader().decode().map_err(|_| NO_PICTURE)?.into_rgba8();
    // (before it is made smaller: the colour of a pixel that is not seen must not shine
    // into the ones beside it)
    for px in rgba.pixels_mut() {
        let a = u16::from(px.0[3]);
        if a < 255 {
            for c in &mut px.0[..3] {
                // (rounded: c · a / 255)
                *c = ((u16::from(*c) * a + 127) / 255) as u8;
            }
        }
    }
    let rgba = if w.max(h) > max_px {
        image::DynamicImage::ImageRgba8(rgba)
            .thumbnail(max_px, max_px)
            .into_rgba8()
    } else {
        rgba
    };
    Ok(Picture::Pixels {
        width: rgba.width(),
        height: rgba.height(),
        natural_width: w,
        natural_height: h,
        rgba: rgba.into_raw(),
    })
}

/// The fonts the text of an SVG is drawn with: the system's, looked for once, their files
/// read where a text uses them.
fn fonts() -> Arc<usvg::fontdb::Database> {
    static FONTS: OnceLock<Arc<usvg::fontdb::Database>> = OnceLock::new();
    FONTS
        .get_or_init(|| {
            let mut fonts = usvg::fontdb::Database::new();
            // `fontdb` knows no iOS: the fonts of the system are in this folder there (in
            // the simulator, in that of the system it plays), and the families a text
            // names by their kind are those it has.
            #[cfg(target_os = "ios")]
            {
                let root = std::env::var("SIMULATOR_ROOT").unwrap_or_default();
                fonts.load_fonts_dir(format!("{root}/System/Library/Fonts"));
                fonts.set_sans_serif_family("Helvetica Neue");
                fonts.set_cursive_family("Snell Roundhand");
                fonts.set_fantasy_family("Papyrus");
            }
            #[cfg(not(target_os = "ios"))]
            fonts.load_system_fonts();
            Arc::new(fonts)
        })
        .clone()
}

/// The SVG that `bytes` hold, drawn so that its longer side is `max_px` pixels. Its shapes
/// and its text are drawn; nothing in it is run (scripts, animations), nothing it refers to
/// outside itself is read (pictures, style sheets, fonts: no file, no address), and
/// pictures inside it are not drawn (in the window one is, where it is an SVG itself). An
/// error: why not.
fn drawn(bytes: &[u8], max_px: u32) -> Result<Picture, &'static str> {
    // An SVG that is compressed is not unpacked: nothing bounds what comes out of it.
    if bytes.starts_with(&[0x1f, 0x8b]) {
        return Err(NO_PICTURE);
    }
    let options = usvg::Options {
        fontdb: fonts(),
        // No picture of an SVG is taken in: one it names by a path or an address is not
        // looked for, and one it holds in itself (a `data:` address) is not unpacked. Of
        // those only another SVG would be drawn at all (no decoder of pictures is built
        // in), and that one may be compressed, with nothing to bound what comes out of it.
        image_href_resolver: usvg::ImageHrefResolver {
            resolve_data: Box::new(|_, _, _| None),
            resolve_string: Box::new(|_, _| None),
        },
        ..usvg::Options::default()
    };
    let tree = usvg::Tree::from_data(bytes, &options).map_err(|_| NO_PICTURE)?;
    let (w, h) = (tree.size().width(), tree.size().height());
    let scale = max_px as f32 / w.max(h);
    let side = |natural: f32| ((natural * scale).round() as u32).clamp(1, max_px);
    let (width, height) = (side(w), side(h));
    let mut pixels = tiny_skia::Pixmap::new(width, height).ok_or(TOO_LARGE)?;
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(width as f32 / w, height as f32 / h),
        &mut pixels.as_mut(),
    );
    Ok(Picture::Pixels {
        width,
        height,
        natural_width: w.ceil() as u32,
        natural_height: h.ceil() as u32,
        rgba: pixels.take(),
    })
}
