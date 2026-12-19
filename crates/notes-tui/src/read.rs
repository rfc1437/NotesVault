//! The reading view of a note in the terminal: its blocks (`notes_core::md::doc`) as lines of
//! styled text, wrapped to the width they are shown at, with the links in them (for `n`/`N`
//! and Enter) and the row each block starts on (for a link to a heading, and the outline).
//! What a terminal cannot draw (pictures, PDFs, sound, diagrams) is a line that names it; a
//! base is its view as a table of text (`crate::base`), a canvas an outline of its cards
//! (`canvas_page`). The task boxes and the properties of the note are moved to like its
//! links, to be checked and edited: the one moved to is no part of the page, it is marked
//! where the page is drawn, in the rows in sight (`Link::shown`), so moving from one to the
//! next makes no page again. What the user folded (`folds`) is left out, as the window
//! leaves it out. What is found in the page (`Page::find`) is looked for in its texts
//! as they are before they are wrapped (`Text`), and shown in the rows they are wrapped to.
//! A row ends, and a text is cut, between two characters as they are seen (`glyphs`), each
//! as wide as the screen draws it.
use crate::theme::Theme;
use notes_core::mathtext;
use notes_core::md::doc::{self, Embedded, Kind, Marker};
use notes_core::md::{Span as Md, footnote_num, inline_note_index, spans, strip_block_id};
use notes_core::props::{self, Val};
use notes_core::vault::Vault;
use ratatui::buffer::CellWidth;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use std::path::Path;

/// Where a link leads.
#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    /// a wiki link or an embedded note: followed by `Command::OpenLink`
    Wiki(String),
    /// a web address: shown, not opened (the terminal may be on another machine)
    Url(String),
    /// the task box of this line of the note (not of a note embedded in it): checked or
    /// unchecked (`Command::ToggleTask`)
    Task(usize),
    /// a file of the vault by its very path: a row of a base, a file card of a canvas
    /// (`Command::Open`: no note is made for it, nothing outside the vault is opened)
    Open(std::path::PathBuf),
    /// a heading or block (`frag`, without the `#`) of the file at this very path: a link
    /// to a section of the note it stands in (`[[#Heading]]`) where that note is embedded in
    /// the one shown, a file card of a canvas with a `#subpath`
    Section {
        rel: std::path::PathBuf,
        frag: String,
    },
    /// a property of the note (not of one embedded in it), by its key: edited
    Prop(String),
}

/// A link (or task box) of the page, and the row its text starts on. `shown`: what is marked
/// of the page while it is the one moved to, in the order of the rows (row, start, end:
/// bytes of the row's text) — its text in every row it is wrapped to, the box of a task, the
/// key of a property, the row of a base.
#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    pub row: usize,
    pub target: Target,
    pub shown: Vec<(usize, usize, usize)>,
}

impl Link {
    /// What is marked of the row `row` while this is the link moved to.
    pub fn shown_in(&self, row: usize) -> &[(usize, usize, usize)] {
        let from = self.shown.partition_point(|p| p.0 < row);
        &self.shown[from..from + self.shown[from..].partition_point(|p| p.0 == row)]
    }
}

/// Bytes of a `Text` as they stand in a row of the page: `len` of them from byte `at` of
/// the text, from byte `col` of the text of row `row`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seg {
    pub at: usize,
    pub len: usize,
    pub row: usize,
    pub col: usize,
}

/// A text of the page as it is before it is wrapped: a paragraph, a heading, a list item
/// (with what stands before its first row: its mark, the bars it is in), the cell of a
/// table, a line of a code block; a row that is not wrapped is its own. `segs`: where its
/// bytes are shown, in their order. The blanks a row ended at are in the text and in no row;
/// what only stands before the rows after the first (bars, the indent) is in no text.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Text {
    pub text: String,
    pub segs: Vec<Seg>,
}

/// A match of the find: the row it starts on and the byte of that row's text, and what is
/// marked of each row it is shown in (row, start, end: bytes of the row's text).
#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub row: usize,
    pub col: usize,
    pub parts: Vec<(usize, usize, usize)>,
}

impl Hit {
    /// The last row the match is shown in.
    pub fn last_row(&self) -> usize {
        self.parts.last().map_or(self.row, |p| p.0)
    }
}

/// A note as it is shown: its lines, its links in their order, for each block of the note
/// (not of what it embeds) the line of the note it starts on and its row, and its texts as
/// they are found in (`find`).
#[derive(Default)]
pub struct Page {
    pub lines: Vec<Line<'static>>,
    pub links: Vec<Link>,
    pub rows: Vec<(usize, usize)>,
    pub texts: Vec<Text>,
    /// the page of a diff tab: where the lines of the comparison stand on it. Their rows
    /// in `lines` are empty, and are made when they are drawn (`crate::git::diff_lines`).
    pub diff: Option<crate::git::DiffIndex>,
}

impl Page {
    /// The row that shows line `line` of the note: that of the block it is in.
    pub fn row_of(&self, line: usize) -> usize {
        self.rows
            .iter()
            .take_while(|(l, _)| *l <= line)
            .last()
            .map_or(0, |(_, r)| *r)
    }

    /// The line of the note the block shown at row `row` starts on (the first block where
    /// the title or something embedded is shown there).
    pub fn line_at(&self, row: usize) -> usize {
        self.rows
            .iter()
            .take_while(|(_, r)| *r <= row)
            .last()
            .or(self.rows.first())
            .map_or(0, |(l, _)| *l)
    }

    /// Where `q` (lower case) stands in the page, case and accents as `md::find_ranges`
    /// takes them, in the order of the rows: looked for in each text as a whole, so what a
    /// row ends in the middle of is one match (however wide the page is), and nothing is
    /// found across two texts.
    pub fn find(&self, q: &str) -> Vec<Hit> {
        let mut out = vec![];
        for t in &self.texts {
            // (the matches and the segments both go in the order of the text: a cursor goes
            // over the segments once, whatever the number of matches)
            let mut i = 0;
            for (a, b) in notes_core::md::find_ranges(&t.text, q) {
                while i < t.segs.len() && t.segs[i].at + t.segs[i].len <= a {
                    step();
                    i += 1;
                }
                let parts: Vec<(usize, usize, usize)> = t.segs[i..]
                    .iter()
                    .take_while(|s| s.at < b)
                    .map(|s| {
                        step();
                        let (x, y) = (a.max(s.at), b.min(s.at + s.len));
                        (s.row, s.col + x - s.at, s.col + y - s.at)
                    })
                    .collect();
                // (blanks a row ended at and nothing else: it stands at the end of that row,
                // the last before them)
                let at = parts.first().map(|p| (p.0, p.1)).or_else(|| {
                    i.checked_sub(1)
                        .and_then(|j| t.segs.get(j))
                        .or(t.segs.first())
                        .map(|s| (s.row, s.col + s.len))
                });
                if let Some((row, col)) = at {
                    out.push(Hit { row, col, parts });
                }
            }
        }
        out.sort_by_key(|h| (h.row, h.col));
        out
    }
}

/// What of the matches `hits` (in the order of their rows, `Page::find`) is marked in the
/// rows `rows`: for each of them, (start, end, whether of the match `at`) in its order. Only
/// the parts of these rows are gone over, of a match that starts above them too.
pub fn marks(
    hits: &[Hit],
    at: usize,
    rows: std::ops::Range<usize>,
) -> Vec<Vec<(usize, usize, bool)>> {
    let mut out = vec![vec![]; rows.len()];
    let end = hits.partition_point(|h| h.row < rows.end);
    for (i, h) in hits[..end].iter().enumerate() {
        step();
        if h.last_row() < rows.start {
            continue;
        }
        let from = h.parts.partition_point(|p| p.0 < rows.start);
        for p in h.parts[from..].iter().take_while(|p| p.0 < rows.end) {
            step();
            out[p.0 - rows.start].push((p.1, p.2, i == at));
        }
    }
    for m in &mut out {
        m.sort_by_key(|m| m.0);
    }
    out
}

/// A step of the find or of the rows of a table, counted in tests (`work`): that the work
/// stays bounded is shown by the count, not by the time.
fn step() {
    #[cfg(test)]
    work::STEPS.with(|s| s.set(s.get() + 1));
}

/// A step of the rows a text is wrapped to, counted in tests (`work`): a character told from
/// the next (`glyphs`), a character put in its row, a link looked up.
fn lay() {
    #[cfg(test)]
    work::LAID.with(|s| s.set(s.get() + 1));
}

/// Embedded notes are shown in place this deep (as the window shows them); deeper, a line
/// names them.
const EMBED_DEPTH: u8 = 1;

/// The page of the note `rel` (its title, then its text), `width` columns wide.
#[cfg(test)]
pub fn page(vault: &Vault, rel: &Path, width: usize, theme: Theme) -> Page {
    page_with(vault, rel, width, theme, &[], &|r| vault.doc_text(r))
}

/// The text of a canvas or base, by its file: asked of whoever holds the documents
/// (`App::doc_text`), so that one embedded is the document its own tab shows.
pub type DocText<'a> = &'a dyn Fn(&Path) -> Option<String>;

/// `page`, with what is folded at these lines of the note left out (`md::fold_end`; a
/// callout's line opens or closes it). `docs`: the text of a canvas or base embedded in it.
pub fn page_with(
    vault: &Vault,
    rel: &Path,
    width: usize,
    theme: Theme,
    folds: &[usize],
    docs: DocText,
) -> Page {
    let text = vault.note(rel).map(|n| n.text.as_str()).unwrap_or("");
    let mut b = Builder {
        vault,
        theme,
        width: width.max(1),
        pre: vec![],
        page: Page::default(),
        blank: true,
        folds,
        ix: None,
        this: rel,
        src: None,
        docs,
    };
    let title = rel
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    b.emit(&[piece(&title, theme.title(), None)], vec![], vec![]);
    b.blank_line();
    let lines: Vec<&str> = text.split('\n').collect();
    b.blocks(text, &lines, 0, &lines, 0);
    // (a note's last line break makes no empty line at its end)
    while b.page.lines.len() > 1 && b.page.lines.last().is_some_and(|l| l.width() == 0) {
        b.page.lines.pop();
    }
    b.page
}

/// The canvas `rel` (its text `text`) as an outline of its cards, `width` columns wide:
/// headed as what it is, its layout not shown. `docs`: the text of a base embedded in a card
/// of it.
pub fn canvas_page(
    vault: &Vault,
    rel: &Path,
    text: &str,
    width: usize,
    theme: Theme,
    docs: DocText,
) -> Page {
    let mut b = Builder {
        vault,
        theme,
        width: width.max(1),
        pre: vec![],
        page: Page::default(),
        blank: true,
        folds: &[],
        ix: None,
        this: rel,
        src: None,
        docs,
    };
    let title = rel
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    b.emit(&[piece(&title, theme.title(), None)], vec![], vec![]);
    b.emit(
        &[piece(
            notes_core::i18n::tr("Outline of a canvas — its layout is not shown."),
            theme.dim(),
            None,
        )],
        vec![],
        vec![],
    );
    b.blank_line();
    match notes_core::canvas::canvas_doc(text) {
        Some(doc) => b.canvas(&doc, 1),
        None => b.emit(
            &[piece(
                notes_core::i18n::tr("This canvas could not be read. It is left as it is."),
                theme.error(),
                None,
            )],
            vec![],
            vec![],
        ),
    }
    b.page
}

/// The script `rel` (its text `text`, as its tab holds it) as it is read: its name, the keys
/// that edit and run it, and its lines as code. `running`: a run of it goes on.
pub fn script_page(
    vault: &Vault,
    rel: &Path,
    text: &str,
    running: bool,
    width: usize,
    theme: Theme,
    docs: DocText,
) -> Page {
    let tr = notes_core::i18n::tr;
    let mut b = Builder {
        vault,
        theme,
        width: width.max(1),
        pre: vec![],
        page: Page::default(),
        blank: true,
        folds: &[],
        ix: None,
        this: rel,
        src: None,
        docs,
    };
    let title = rel
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    b.emit(&[piece(&title, theme.title(), None)], vec![], vec![]);
    let keys = if running {
        tr("Running… — s stops it; i, e edit")
    } else {
        tr("Script — r runs it; i, e edit")
    };
    b.emit(&[piece(keys, theme.dim(), None)], vec![], vec![]);
    b.blank_line();
    // (the line break at its end makes no empty line of code)
    let lines: Vec<&str> = text
        .strip_suffix('\n')
        .unwrap_or(text)
        .split('\n')
        .collect();
    b.listing(&lines);
    b.page
}

/// How many lines of a text file a page lists, and how many rows of its table: the page is
/// laid out whole. The window shows all of them.
pub const FILE_LINES: usize = 5000;
pub const FILE_ROWS: usize = 1000;
/// How many lines, and rows, of a text file embedded in a note are shown.
const EMBED_LINES: usize = 30;
const EMBED_ROWS: usize = 15;
/// How all of a file is shown that the limits of the settings cut.
pub const LOAD_HINT: &str = "The command “Load the whole file” shows all of it.";
/// How many characters of a line of a text file are shown.
const LINE_CHARS: usize = 2000;

/// The text file `rel` (`doc`: what was read of it, or why nothing was) as it is read: its
/// name, what it is and the key for its other view, then its lines as code or its table.
/// `raw`: as it is in the file, not formatted or as a table.
pub fn file_page(
    vault: &Vault,
    rel: &Path,
    doc: &Result<notes_core::content::text::Doc, String>,
    raw: bool,
    width: usize,
    theme: Theme,
    docs: DocText,
) -> Page {
    let tr = notes_core::i18n::tr;
    let mut b = Builder {
        vault,
        theme,
        width: width.max(1),
        pre: vec![],
        page: Page::default(),
        blank: true,
        folds: &[],
        ix: None,
        this: rel,
        src: None,
        docs,
    };
    let title = rel
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    b.emit(&[piece(&title, theme.title(), None)], vec![], vec![]);
    let doc = match doc {
        Ok(doc) => doc,
        Err(e) => {
            b.emit(&[piece(e, theme.error(), None)], vec![], vec![]);
            return b.page;
        }
    };
    let table = doc.table.as_ref().filter(|_| !raw);
    let what = match table {
        Some(t) => tr("{} rows").replace("{}", &t.rows.len().saturating_sub(1).to_string()),
        None => tr("{} lines").replace(
            "{}",
            &notes_core::content::text::lines(doc.text(!raw))
                .len()
                .to_string(),
        ),
    };
    let mut head = format!(
        "{} · {what} · {}",
        doc.lang.name().to_uppercase(),
        doc.encoding.name()
    );
    if doc.has_views() {
        let other = if raw && doc.table.is_some() {
            tr("v shows it as a table")
        } else if raw {
            tr("v shows it formatted")
        } else {
            tr("v shows it as in the file")
        };
        head.push_str(&format!(" — {other}"));
    }
    b.emit(&[piece(&head, theme.dim(), None)], vec![], vec![]);
    if doc.truncated {
        let p = [piece(
            &format!(
                "{} {}",
                tr("Only the first {} MB of this file are shown.").replace(
                    "{}",
                    &notes_core::content::limits().view_text_mb.to_string()
                ),
                tr(LOAD_HINT)
            ),
            theme.dim(),
            None,
        )];
        b.emit(&p, vec![], vec![]);
    }
    b.blank_line();
    if doc.raw.is_empty() {
        b.emit(
            &[piece(tr("This file is empty."), theme.dim(), None)],
            vec![],
            vec![],
        );
        return b.page;
    }
    match table {
        Some(t) => b.file_table(t, FILE_ROWS),
        None => b.file_lines(doc.lang, doc.text(!raw), FILE_LINES),
    }
    b.page
}

/// The workbook `rel` (`book`: what was read of it, or why nothing was) as it is read: its
/// name, then each of its sheets under its own name, as a table.
pub fn book_page(
    vault: &Vault,
    rel: &Path,
    book: &Result<notes_core::content::sheets::Book, String>,
    width: usize,
    theme: Theme,
    docs: DocText,
) -> Page {
    let tr = notes_core::i18n::tr;
    let mut b = Builder {
        vault,
        theme,
        width: width.max(1),
        pre: vec![],
        page: Page::default(),
        blank: true,
        folds: &[],
        ix: None,
        this: rel,
        src: None,
        docs,
    };
    let title = rel
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    b.emit(&[piece(&title, theme.title(), None)], vec![], vec![]);
    let book = match book {
        Ok(book) => book,
        Err(e) => {
            b.emit(&[piece(e, theme.error(), None)], vec![], vec![]);
            return b.page;
        }
    };
    let kind = rel
        .extension()
        .map(|e| e.to_string_lossy().to_uppercase())
        .unwrap_or_default();
    let head = if book.sheets.is_empty() {
        tr("This workbook has no sheets.").to_string()
    } else {
        tr("{} sheets").replace("{}", &book.sheets.len().to_string())
    };
    b.emit(
        &[piece(&format!("{kind} · {head}"), theme.dim(), None)],
        vec![],
        vec![],
    );
    for s in &book.sheets {
        b.blank_line();
        let rows = tr("{} rows").replace(
            "{}",
            &(s.table.rows.len().saturating_sub(1) + s.more_rows).to_string(),
        );
        b.emit(
            &[
                piece(
                    &format!("▤ {}", s.name),
                    theme.accent().add_modifier(Modifier::BOLD),
                    None,
                ),
                piece(&format!("  {rows}"), theme.dim(), None),
            ],
            vec![],
            vec![],
        );
        if s.table.cols == 0 {
            b.emit(
                &[piece(tr("This sheet is empty."), theme.dim(), None)],
                vec![],
                vec![],
            );
            continue;
        }
        b.file_table(&s.table, FILE_ROWS);
        if s.more_rows > 0 && s.table.rows.len() <= FILE_ROWS + 1 {
            let more = format!(
                "{} {}",
                tr("{} more rows are not shown here.").replace("{}", &s.more_rows.to_string()),
                tr(LOAD_HINT)
            );
            b.emit(&[piece(&more, theme.dim(), None)], vec![], vec![]);
        }
    }
    b.page
}

/// The document `rel` of a word processor, or the presentation (`text`: the Markdown made from it, or why there
/// is none) as it is read: its name, then its text as a note's. A picture in it is named.
pub fn document_page(
    vault: &Vault,
    rel: &Path,
    text: &Result<String, String>,
    width: usize,
    theme: Theme,
    docs: DocText,
) -> Page {
    let tr = notes_core::i18n::tr;
    let mut b = Builder {
        vault,
        theme,
        width: width.max(1),
        pre: vec![],
        page: Page::default(),
        blank: true,
        folds: &[],
        ix: None,
        this: rel,
        src: None,
        docs,
    };
    let title = rel
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    b.emit(&[piece(&title, theme.title(), None)], vec![], vec![]);
    let text = match text {
        Ok(text) => text,
        Err(e) => {
            b.emit(&[piece(e, theme.error(), None)], vec![], vec![]);
            return b.page;
        }
    };
    let kind = rel
        .extension()
        .map(|e| e.to_string_lossy().to_uppercase())
        .unwrap_or_default();
    b.emit(
        &[piece(
            &format!("{kind} · {}", tr("shown as text; it is not changed here")),
            theme.dim(),
            None,
        )],
        vec![],
        vec![],
    );
    b.blank_line();
    if text.trim().is_empty() {
        b.emit(
            &[piece(tr("This document is empty."), theme.dim(), None)],
            vec![],
            vec![],
        );
        return b.page;
    }
    // (after an empty line: what a document starts with is no front matter of a note)
    let text = format!("\n{text}");
    let lines: Vec<&str> = text.split('\n').collect();
    b.blocks(&text, &lines, 0, &lines, 0);
    while b.page.lines.len() > 1 && b.page.lines.last().is_some_and(|l| l.width() == 0) {
        b.page.lines.pop();
    }
    b.page
}

/// What the last run of the script `rel` printed (`run`; none: it was not run yet), as
/// Markdown, under how the run stands and the keys for it. Links in it are followed as in a
/// note; a task box or a property in it belongs to no note, and is only shown.
pub fn output_page(
    vault: &Vault,
    rel: &Path,
    run: Option<&notes_script::Run>,
    width: usize,
    theme: Theme,
    docs: DocText,
) -> Page {
    use notes_script::State;
    let tr = notes_core::i18n::tr;
    let mut b = Builder {
        vault,
        theme,
        width: width.max(1),
        pre: vec![],
        page: Page::default(),
        blank: true,
        folds: &[],
        ix: None,
        this: rel,
        src: None,
        docs,
    };
    let title = format!(
        "▶ {}",
        rel.file_name().unwrap_or_default().to_string_lossy()
    );
    b.emit(&[piece(&title, theme.title(), None)], vec![], vec![]);
    let (status, keys, failed) = match run {
        None => (
            tr("This script was not run yet.").to_string(),
            tr("r runs it"),
            false,
        ),
        Some(r) => (
            r.status(),
            match r.state {
                State::Asking(_) => tr("y allows it; s stops the script"),
                State::Input(_) => tr("y answers it; s stops the script"),
                State::Running => tr("s stops it"),
                _ => tr("r runs it again"),
            },
            matches!(r.state, State::Failed(_)),
        ),
    };
    b.emit(
        &[piece(
            &status,
            if failed { theme.error() } else { theme.dim() },
            None,
        )],
        vec![],
        vec![],
    );
    b.emit(&[piece(keys, theme.dim(), None)], vec![], vec![]);
    b.blank_line();
    // (after an empty line: what it printed first is no front matter of a note)
    let text = format!("\n{}", run.map_or("", |r| r.text()));
    let lines: Vec<&str> = text.split('\n').collect();
    b.blocks(&text, &lines, 0, &lines, 0);
    while b.page.lines.len() > 1 && b.page.lines.last().is_some_and(|l| l.width() == 0) {
        b.page.lines.pop();
    }
    b.page
}

/// The session of the agent, `text` as Markdown, under how it stands and the keys for it
/// (`head`: the line, the keys, and whether the line tells of a failure). Links in it are
/// followed as in a note.
pub fn agent_page(
    vault: &Vault,
    text: &str,
    head: (String, &'static str, bool),
    width: usize,
    theme: Theme,
    docs: DocText,
) -> Page {
    let tr = notes_core::i18n::tr;
    let this = Path::new("Agent");
    let mut b = Builder {
        vault,
        theme,
        width: width.max(1),
        pre: vec![],
        page: Page::default(),
        blank: true,
        folds: &[],
        ix: None,
        this,
        src: None,
        docs,
    };
    b.emit(&[piece(tr("Agent"), theme.title(), None)], vec![], vec![]);
    let (status, keys, failed) = head;
    b.emit(
        &[piece(
            &status,
            if failed { theme.error() } else { theme.dim() },
            None,
        )],
        vec![],
        vec![],
    );
    b.emit(&[piece(keys, theme.dim(), None)], vec![], vec![]);
    b.blank_line();
    // (after an empty line: what was said first is no front matter of a note)
    let text = format!("\n{text}");
    let lines: Vec<&str> = text.split('\n').collect();
    b.blocks(&text, &lines, 0, &lines, 0);
    while b.page.lines.len() > 1 && b.page.lines.last().is_some_and(|l| l.width() == 0) {
        b.page.lines.pop();
    }
    b.page
}

/// A piece of inline text in one style, part of the link `link` if any.
struct Piece {
    text: String,
    style: Style,
    link: Option<usize>,
}

fn piece(text: &str, style: Style, link: Option<usize>) -> Piece {
    Piece {
        text: text.to_string(),
        style,
        link,
    }
}

/// The columns the spans take on the screen.
fn width(spans: &[Span]) -> usize {
    spans.iter().map(|s| cols(&s.content)).sum()
}

/// What the terminal is given of a character: a tab or another control character is a blank
/// (it would move the cursor, or show nothing).
fn shown_char(c: char) -> char {
    if c.is_control() { ' ' } else { c }
}

/// A character as it is seen (a grapheme cluster: an emoji of several joined, a letter with
/// its accents, a flag): its bytes `a..b` of the text it is in, and the columns it takes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Glyph {
    pub a: usize,
    pub b: usize,
    pub w: usize,
}

/// The characters of `text` as they are seen, in their order: told apart and measured as
/// the screen does it (`Paragraph` places these very clusters, each `cell_width` columns
/// wide), so a row is as wide here as it is there, and what is one sign on the screen is in
/// one row, one style and one mark. A control character is none of them, as it is not shown
/// (the texts of the page have none: `shown_char`).
pub(crate) fn glyphs(text: &str) -> Vec<Glyph> {
    let start = text.as_ptr() as usize;
    Span::raw(text)
        .styled_graphemes(Style::new())
        .map(|g| {
            lay();
            // (each is a part of `text`: where it starts there)
            let a = g.symbol.as_ptr() as usize - start;
            Glyph {
                a,
                b: a + g.symbol.len(),
                w: g.symbol.cell_width() as usize,
            }
        })
        .collect()
}

/// The columns `text` takes on the screen: those of its characters as they are seen.
pub(crate) fn cols(text: &str) -> usize {
    Span::raw(text)
        .styled_graphemes(Style::new())
        .map(|g| {
            lay();
            g.symbol.cell_width() as usize
        })
        .sum()
}

/// The columns the pieces take in one row.
fn pieces_width(pieces: &[Piece]) -> usize {
    cols(
        &pieces
            .iter()
            .flat_map(|p| p.text.chars().map(shown_char))
            .collect::<String>(),
    )
}

/// Lines, the row each link in them starts on, what of each row is of a link (the link, the
/// row, start and end: bytes of the row's text; in the order of the rows), and the text they
/// are wrapped from (`first` and the pieces; its rows counted from the first of these lines).
struct Wrapped {
    lines: Vec<Line<'static>>,
    links: Vec<(usize, usize)>,
    shown: Vec<(usize, usize, usize, usize)>,
    text: Text,
}

fn bytes(spans: &[Span]) -> usize {
    spans.iter().map(|s| s.content.len()).sum()
}

/// The rows of a text being wrapped (`wrap`): the one being filled, those before it, the
/// text they are found in, and the links met so far.
struct Rows<'a> {
    pieces: &'a [Piece],
    /// what is shown of the pieces, one after the other, and the byte each ends before
    shown: &'a str,
    ends: &'a [usize],
    /// the piece the character last put starts in (they are put in their order)
    piece: usize,
    lines: Vec<Line<'static>>,
    /// the row being filled: its spans, its columns, the bytes of its text
    cur: Vec<Span<'static>>,
    w: usize,
    at: usize,
    /// what stands before every row after the first: its spans, columns and bytes
    rest: Vec<Span<'static>>,
    rest_w: usize,
    rest_b: usize,
    text: Text,
    /// the row each link starts on, in the order they are met; those met (each is asked
    /// for once where its characters follow one another: not once for every character,
    /// and never by going over the links before it)
    links: Vec<(usize, usize)>,
    met: std::collections::HashSet<usize>,
    last: Option<usize>,
    /// what of each row is of a link (`Wrapped::shown`): every character put that starts in
    /// a piece of it, the blanks between its words too
    marked: Vec<(usize, usize, usize, usize)>,
}

impl Rows<'_> {
    /// The row being filled is done: the next one starts after `rest`.
    fn new_row(&mut self) {
        self.lines.push(Line::from(std::mem::replace(
            &mut self.cur,
            self.rest.clone(),
        )));
        (self.w, self.at) = (self.rest_w, self.rest_b);
    }

    /// The character `g` at the end of the row being filled, and of the text: whole, in the
    /// style of the piece it starts in. `word`: no blank between words (a link starts on
    /// the row of the first of its characters that is none).
    fn put(&mut self, g: Glyph, word: bool) {
        lay();
        while self.ends[self.piece] <= g.a {
            self.piece += 1;
        }
        let p = &self.pieces[self.piece];
        let row = self.lines.len();
        if word
            && let Some(l) = p.link
            && self.last != Some(l)
        {
            lay();
            self.last = Some(l);
            if self.met.insert(l) {
                self.links.push((l, row));
            }
        }
        let s = &self.shown[g.a..g.b];
        if let Some(l) = p.link {
            match self.marked.last_mut() {
                Some(m) if m.0 == l && m.1 == row && m.3 == self.at => m.3 += s.len(),
                _ => self.marked.push((l, row, self.at, self.at + s.len())),
            }
        }
        match self.cur.last_mut() {
            Some(sp) if sp.style == p.style && !sp.content.is_empty() => {
                sp.content.to_mut().push_str(s)
            }
            _ => self.cur.push(Span::styled(s.to_string(), p.style)),
        }
        match self.text.segs.last_mut() {
            Some(sg)
                if sg.row == row
                    && sg.at + sg.len == self.text.text.len()
                    && sg.col + sg.len == self.at =>
            {
                sg.len += s.len()
            }
            _ => self.text.segs.push(Seg {
                at: self.text.text.len(),
                len: s.len(),
                row,
                col: self.at,
            }),
        }
        self.text.text.push_str(s);
        self.at += s.len();
        self.w += g.w;
    }
}

/// The pieces wrapped at blanks to `cols` columns, the first line after `first`, the others
/// after `rest`; a word longer than a line is cut, between two characters as they are seen
/// (`glyphs`: never inside one, whatever its pieces and their styles). With the row each
/// link starts on.
fn wrap(
    pieces: &[Piece],
    cols: usize,
    first: Vec<Span<'static>>,
    rest: Vec<Span<'static>>,
) -> Wrapped {
    // the text as it is found in: what stands before the first row, then every character
    // shown and the blanks a row ended at
    let lead: String = first.iter().map(|s| s.content.as_ref()).collect();
    let text = Text {
        segs: if lead.is_empty() {
            vec![]
        } else {
            vec![Seg {
                at: 0,
                len: lead.len(),
                row: 0,
                col: 0,
            }]
        },
        text: lead,
    };
    let mut shown = String::new();
    let ends: Vec<usize> = pieces
        .iter()
        .map(|p| {
            shown.extend(p.text.chars().map(shown_char));
            shown.len()
        })
        .collect();
    let seen = glyphs(&shown);
    let blank = |g: &Glyph| &shown[g.a..g.b] == " ";
    let mut r = Rows {
        pieces,
        shown: &shown,
        ends: &ends,
        piece: 0,
        lines: vec![],
        w: width(&first),
        at: text.text.len(),
        cur: first,
        rest_w: width(&rest),
        rest_b: bytes(&rest),
        rest,
        text,
        links: vec![],
        met: Default::default(),
        last: None,
        marked: vec![],
    };
    // the words, each a run of characters without a blank, and the blanks between them:
    // those before a word are shown with it, or are what the row ends at
    let mut content = false;
    let mut gap: &[Glyph] = &[];
    let mut k = 0;
    while k < seen.len() {
        let space = blank(&seen[k]);
        let n = seen[k..].iter().take_while(|g| blank(g) == space).count();
        let run = &seen[k..k + n];
        k += n;
        if space {
            if content {
                gap = run;
            }
            continue;
        }
        let ww: usize = run.iter().map(|g| g.w).sum();
        let gw: usize = gap.iter().map(|g| g.w).sum();
        if content && r.w + gw + ww > cols {
            // (the blanks the row ends at: part of the text, shown in no row)
            if let (Some(a), Some(b)) = (gap.first(), gap.last()) {
                r.text.text.push_str(&shown[a.a..b.b]);
            }
            r.new_row();
            content = false;
        } else {
            for g in gap {
                r.put(*g, false);
            }
        }
        gap = &[];
        for g in run {
            if r.w + g.w > cols && content {
                r.new_row();
            }
            r.put(*g, true);
            content = true;
        }
    }
    r.lines.push(Line::from(r.cur));
    Wrapped {
        lines: r.lines,
        links: r.links,
        shown: r.marked,
        text: r.text,
    }
}

/// Text cut or filled with blanks to `w` columns, and how many bytes of the text are kept
/// (before the blanks it is filled with): cut before the first character as it is seen
/// (`glyphs`) that has no room, not inside it.
fn fit_kept(spans: Vec<Span<'static>>, w: usize) -> (Vec<Span<'static>>, usize) {
    let mut out = vec![];
    let mut at = 0;
    let mut kept = 0;
    let mut cut = false;
    for s in spans {
        let mut end = 0;
        if !cut {
            end = s.content.len();
            for g in glyphs(&s.content) {
                if at + g.w > w {
                    (cut, end) = (true, g.a);
                    break;
                }
                at += g.w;
            }
        }
        kept += end;
        out.push(Span::styled(s.content[..end].to_string(), s.style));
    }
    if at < w {
        out.push(Span::raw(" ".repeat(w - at)));
    }
    (out, kept)
}

struct Builder<'a> {
    vault: &'a Vault,
    theme: Theme,
    width: usize,
    /// what stands before every line here: the bars of the embeds and callouts it is in
    pre: Vec<Span<'static>>,
    page: Page,
    /// the last line is empty (or there is none yet)
    blank: bool,
    /// the lines of the note folded
    folds: &'a [usize],
    /// the index of the vault for Bases, asked for once where the page shows a base (in a
    /// code block, embedded, in a note or a canvas card embedded in it): the vault keeps it
    /// (`Vault::base_index`), so a page made again reads no row that did not change
    ix: Option<std::sync::Arc<notes_core::bases::expr::Index>>,
    /// the note (or canvas) shown: what its embedded bases run for (`this`)
    this: &'a Path,
    /// the note or canvas embedded whose text is being shown; none: that of `this`. A link
    /// to a section of "this note" (`[[#Heading]]`) means the note it is written in
    src: Option<std::path::PathBuf>,
    /// the text of a canvas or base embedded here
    docs: DocText<'a>,
}

impl Builder<'_> {
    fn blank_line(&mut self) {
        if !self.blank {
            self.page.lines.push(Line::from(self.pre.clone()));
            self.blank = true;
        }
    }

    /// A line of its own (not wrapped) after `pre`: found in as the row it is.
    fn raw(&mut self, line: Vec<Span<'static>>) {
        let row = self.page.lines.len();
        self.row(line);
        let text: String = self.page.lines[row]
            .spans
            .iter()
            .map(|s| s.content.as_ref())
            .collect();
        if !text.is_empty() {
            self.page.texts.push(Text {
                segs: vec![Seg {
                    at: 0,
                    len: text.len(),
                    row,
                    col: 0,
                }],
                text,
            });
        }
    }

    /// A line of its own after `pre`, of a text the caller tells the page of (`Page::texts`).
    fn row(&mut self, line: Vec<Span<'static>>) {
        let mut l = self.pre.clone();
        l.extend(line);
        self.page.lines.push(Line::from(l));
        self.blank = false;
    }

    /// The pieces as wrapped lines: the first after `first`, the others after `rest` (and
    /// all of them after `pre`).
    fn emit(&mut self, pieces: &[Piece], first: Vec<Span<'static>>, rest: Vec<Span<'static>>) {
        let mut f = self.pre.clone();
        f.extend(first);
        let mut r = self.pre.clone();
        r.extend(rest);
        let Wrapped {
            lines,
            links,
            shown,
            mut text,
        } = wrap(pieces, self.width, f, r);
        let base = self.page.lines.len();
        for (l, row) in links {
            self.page.links[l].row = base + row;
        }
        for (l, row, a, b) in shown {
            self.page.links[l].shown.push((base + row, a, b));
        }
        self.page.lines.extend(lines);
        if !text.segs.is_empty() {
            text.segs.iter_mut().for_each(|s| s.row += base);
            self.page.texts.push(text);
        }
        self.blank = false;
    }

    /// A new link to `target`: its number. What is shown of it is told where it is put in
    /// its rows (`emit`, `table`), or by who makes it (`shown_here`).
    fn link(&mut self, target: Target) -> usize {
        self.page.links.push(Link {
            row: self.page.lines.len(),
            target,
            shown: vec![],
        });
        self.page.links.len() - 1
    }

    /// A new link to `target` that is `len` bytes of the next row, from byte `at` of what
    /// stands there after `pre`: the box of a task, the key of a property.
    fn shown_here(&mut self, target: Target, at: usize, len: usize) {
        let i = self.link(target);
        let (row, at) = (self.page.lines.len(), bytes(&self.pre) + at);
        self.page.links[i].shown.push((row, at, at + len));
    }

    /// The inline Markdown of `s` as pieces in the style `base`; `all`: the lines of the note
    /// it is in (footnotes are numbered across them).
    fn inline(&mut self, s: &str, base: Style, all: &[&str]) -> Vec<Piece> {
        let th = self.theme;
        let mut out = vec![];
        for sp in spans(strip_block_id(s)) {
            match sp {
                Md::Text(t) => out.push(piece(t, base, None)),
                Md::Bold(t) => out.push(piece(t, base.add_modifier(Modifier::BOLD), None)),
                Md::Italic(t) => out.push(piece(t, base.add_modifier(Modifier::ITALIC), None)),
                Md::Strike(t) => out.push(piece(t, base.patch(th.strike()), None)),
                Md::Mark(t) => out.push(piece(t, base.patch(th.mark()), None)),
                Md::Code(t) => out.push(piece(t, base.patch(th.code()), None)),
                Md::Math(t) => out.push(piece(
                    &mathtext::to_text(t),
                    base.add_modifier(Modifier::ITALIC),
                    None,
                )),
                Md::Foot(id) => {
                    let n = match id.strip_prefix('\u{1}') {
                        Some(txt) => {
                            footnote_num(all, &format!("^{}", inline_note_index(all, txt)))
                        }
                        None => footnote_num(all, &id),
                    };
                    let label = if n > 0 {
                        n.to_string()
                    } else {
                        id.trim_start_matches('\u{1}').chars().take(3).collect()
                    };
                    out.push(piece(&format!("[{label}]"), base.patch(th.accent()), None));
                    // an inline note is written nowhere else (the window shows it on hover)
                    if let Some(txt) = id.strip_prefix('\u{1}') {
                        out.push(piece(&format!(" ({txt})"), base.patch(th.dim()), None));
                    }
                }
                Md::Wiki(t, l) => {
                    let file = t.split('#').next().unwrap_or("");
                    let exists = file.is_empty() || self.vault.resolve(file).is_some();
                    // (a section of "this note", written in a note or canvas embedded here: of
                    // that one, by its path, not of the note the tab shows)
                    let target = match (&self.src, t.split_once('#')) {
                        (Some(src), Some((file, frag))) if file.trim().is_empty() => {
                            Target::Section {
                                rel: src.clone(),
                                frag: frag.to_string(),
                            }
                        }
                        _ => Target::Wiki(t.clone()),
                    };
                    let i = self.link(target);
                    out.push(piece(&l, base.patch(th.link(exists)), Some(i)));
                }
                Md::Url(l, u) => {
                    // a file of the vault is followed as a wiki link is, from the note it is written in
                    let local = self
                        .vault
                        .url_link(self.src.as_deref().unwrap_or(self.this), u);
                    let i =
                        self.link(local.map_or_else(|| Target::Url(u.to_string()), Target::Wiki));
                    out.push(piece(l, base.patch(th.url()), Some(i)));
                }
                Md::Tag(t) => out.push(piece(t, base.patch(th.tag()), None)),
            }
        }
        out
    }

    /// One line that stands for what the terminal cannot show: its kind (in the language of
    /// the app) and its name.
    fn placeholder(&mut self, kind: &str, name: &str) {
        let p = [piece(
            &format!("▢ {}: {name}", notes_core::i18n::tr(kind)),
            self.theme.placeholder(),
            None,
        )];
        self.emit(&p, vec![], vec![Span::raw("  ")]);
    }

    /// The blocks of `lines`, which start at line `first` of the note; `all`: every line of
    /// it, `text` its whole text; `depth`: how deep in embeds this is.
    fn blocks(&mut self, text: &str, lines: &[&str], first: usize, all: &[&str], depth: u8) {
        let th = self.theme;
        // what the folds hide: from the line after each one folded to its end
        let hidden: Vec<(usize, usize)> = if depth == 0 {
            self.folds
                .iter()
                .map(|&f| (f + 1, notes_core::md::fold_end(all, f)))
                .collect()
        } else {
            vec![]
        };
        for b in doc::parse(lines, first) {
            let line = b.line;
            if hidden.iter().any(|(a, e)| (*a..*e).contains(&line)) {
                continue;
            }
            // folded here: its first line stands for it, marked
            let folded = depth == 0
                && self.folds.contains(&line)
                && notes_core::md::fold_end(all, line) > line + 1;
            let more = |p: &mut Vec<Piece>| {
                if folded {
                    p.push(piece(" …", th.dim(), None));
                }
            };
            if depth == 0 {
                self.page.rows.push((b.line, self.page.lines.len()));
            }
            match b.kind {
                Kind::FrontMatter(rows) => self.properties(text, rows, depth == 0),
                Kind::Heading { level, text } => {
                    self.blank_line();
                    if depth == 0 {
                        // (the row of a heading is its own, below the space before it)
                        if let Some(r) = self.page.rows.last_mut() {
                            r.1 = self.page.lines.len();
                        }
                    }
                    let mut p = self.inline(text, th.heading(level), all);
                    more(&mut p);
                    self.emit(&p, vec![], vec![]);
                }
                Kind::Text(line) => {
                    let p = self.inline(line, Style::new(), all);
                    self.emit(&p, vec![], vec![]);
                }
                Kind::Blank => self.blank_line(),
                Kind::Rule => self.raw(vec![Span::styled(
                    "─".repeat(self.width.saturating_sub(width(&self.pre))),
                    th.dim(),
                )]),
                Kind::Item {
                    level,
                    marker,
                    text,
                } => {
                    let indent = "  ".repeat(level);
                    let (mark, body) = match marker {
                        Marker::Bullet => (
                            Span::styled(format!("{} ", ["•", "◦", "▪"][level % 3]), th.accent()),
                            Style::new(),
                        ),
                        Marker::Ordered(n) => {
                            (Span::styled(format!("{n} "), th.dim()), Style::new())
                        }
                        Marker::Task(false) => (Span::styled("[ ] ", th.accent()), Style::new()),
                        Marker::Task(true) => (Span::styled("[x] ", th.accent()), th.strike()),
                    };
                    let rest = vec![Span::raw(format!(
                        "{indent}{}",
                        " ".repeat(cols(&mark.content))
                    ))];
                    // a task of the note itself can be moved to and checked: its box is its "link"
                    if matches!(marker, Marker::Task(_)) && depth == 0 {
                        self.shown_here(
                            Target::Task(line),
                            indent.len(),
                            mark.content.trim_end().len(),
                        );
                    }
                    let first = vec![Span::raw(indent), mark];
                    let mut p = self.inline(text, body, all);
                    more(&mut p);
                    self.emit(&p, first, rest);
                }
                Kind::Quote(q) => {
                    let bar = || vec![Span::styled("│ ", th.accent())];
                    let p = self.inline(q, Style::new(), all);
                    self.emit(&p, bar(), bar());
                }
                Kind::Callout {
                    kind,
                    title,
                    folded,
                    body,
                } => {
                    // (the line of a callout in the folds turns it the other way, as in the window)
                    let folded = folded != (depth == 0 && self.folds.contains(&line));
                    let st = th.callout(kind);
                    let bar = || vec![Span::styled("▌ ", st)];
                    let arrow = if body.is_empty() {
                        ""
                    } else if folded {
                        "▸ "
                    } else {
                        "▾ "
                    };
                    let mut p = vec![piece(arrow, st, None)];
                    p.extend(self.inline(&title, st, all));
                    self.emit(&p, bar(), bar());
                    if !folded {
                        for l in body {
                            let p = self.inline(l, Style::new(), all);
                            self.emit(&p, bar(), bar());
                        }
                    }
                }
                Kind::Code { lang, lines } => self.code(lang, &lines),
                Kind::Math(src) => {
                    let t = mathtext::to_text(&src);
                    let free = self.width.saturating_sub(width(&self.pre) + cols(&t)) / 2;
                    let p = [piece(
                        t.trim(),
                        Style::new().add_modifier(Modifier::ITALIC),
                        None,
                    )];
                    self.emit(&p, vec![Span::raw(" ".repeat(free))], vec![]);
                }
                Kind::Mermaid(src) => {
                    let (n, e) = notes_core::mermaid::parse(&src)
                        .map_or((0, 0), |c| (c.nodes.len(), c.edges.len()));
                    let count = |n: usize, one: &str, more: &str| {
                        format!(
                            "{n} {}",
                            notes_core::i18n::tr(if n == 1 { one } else { more })
                        )
                    };
                    self.placeholder(
                        "diagram",
                        &notes_core::i18n::tr("mermaid flowchart ({}, {})")
                            .replacen("{}", &count(n, "box", "boxes"), 1)
                            .replacen("{}", &count(e, "arrow", "arrows"), 1),
                    );
                }
                Kind::Base(yaml) => self.base(&yaml, None),
                Kind::Footnote { id, text } => {
                    let n = footnote_num(all, id);
                    let label = format!("{}. ", if n > 0 { n.to_string() } else { id.to_string() });
                    let rest = vec![Span::raw(" ".repeat(cols(&label)))];
                    let p = self.inline(text, th.dim(), all);
                    self.emit(&p, vec![Span::styled(label, th.dim())], rest);
                }
                Kind::Embed {
                    target, file, frag, ..
                } => self.embed(&target, &file, frag.as_deref(), depth),
                Kind::Table(rows) => self.table(&rows, all),
            }
        }
    }

    /// The front matter as a list of properties, as the window shows them: by type (the items
    /// of a list, tags marked, a date as the window writes it, a checkbox ticked or not; its
    /// lines as they are where YAML does not read them). `own`: of the note shown (not of one
    /// embedded), each row moved to as a link, to be edited (`Target::Prop`).
    fn properties(&mut self, text: &str, rows: Vec<(String, &str)>, own: bool) {
        let th = self.theme;
        let props: Vec<(String, Vec<Piece>)> = match props::parse(text) {
            Some((props, _)) => props
                .into_iter()
                .map(|p| {
                    let k = props::kind(&p);
                    let v = match (&p.val, k) {
                        (_, props::Kind::Tags) => props::tag_items(&p.val)
                            .into_iter()
                            .map(|t| piece(&t, th.tag(), None))
                            .collect(),
                        (Val::List(_), _) => props::items(&p.val)
                            .into_iter()
                            .map(|t| piece(&t, Style::new(), None))
                            .collect(),
                        (Val::Text(s, _), props::Kind::Bool) => vec![piece(
                            if s == "true" { "[x]" } else { "[ ]" },
                            th.accent(),
                            None,
                        )],
                        (Val::Text(s, _), props::Kind::Date) => vec![piece(
                            &props::ymd(s)
                                .map_or(s.clone(), |d| d.strftime("%b %-d, %Y").to_string()),
                            Style::new(),
                            None,
                        )],
                        (Val::Text(s, _), props::Kind::Text | props::Kind::List)
                            if s.is_empty() =>
                        {
                            vec![piece(notes_core::i18n::tr("Empty"), th.dim(), None)]
                        }
                        (Val::Text(s, _), _) => vec![piece(s, Style::new(), None)],
                        (Val::Raw(lines), _) => vec![piece(
                            &lines
                                .iter()
                                .skip(1)
                                .map(|l| l.trim())
                                .collect::<Vec<_>>()
                                .join(" "),
                            th.dim(),
                            None,
                        )],
                    };
                    // the items of a list one after the other, a comma between them
                    let mut out = vec![];
                    for (i, it) in v.into_iter().enumerate() {
                        if i > 0 {
                            out.push(piece(", ", Style::new(), None));
                        }
                        out.push(it);
                    }
                    (p.key, out)
                })
                .collect(),
            None => rows
                .into_iter()
                .map(|(k, v)| (k, vec![piece(v, Style::new(), None)]))
                .collect(),
        };
        self.raw(vec![Span::styled(
            notes_core::i18n::tr("Properties").to_string(),
            th.dim(),
        )]);
        let kw = props
            .iter()
            .map(|(k, _)| cols(k))
            .max()
            .unwrap_or(0)
            .min(16);
        for (k, v) in props {
            // (a line that is no entry, kept as it is, is no property to edit)
            let link = (own && !k.is_empty()).then(|| Target::Prop(k.clone()));
            let (key, kept) = fit_kept(vec![Span::styled(k, th.dim())], kw);
            if let Some(target) = link {
                self.shown_here(target, "  ".len(), kept);
            }
            let mut first = vec![Span::raw("  ")];
            first.extend(key);
            first.push(Span::raw("  "));
            let rest = vec![Span::raw(" ".repeat(kw + 4))];
            self.emit(&v, first, rest);
        }
        self.blank = false;
        self.blank_line();
    }

    /// A base embedded in the note (```` ```base ```` or `![[x.base#View]]`): the view named,
    /// else the first, as a table that fits the width; each row a link to its note.
    fn base(&mut self, yaml: &str, view: Option<&str>) {
        let ix = self
            .ix
            .get_or_insert_with(|| self.vault.base_index())
            .clone();
        let m = crate::base::make(yaml, Err(view), &ix, ix.rel_index(self.this), true);
        let room = self.width.saturating_sub(width(&self.pre));
        let d = crate::base::embedded(&m, self.theme, room);
        let (base, pre) = (self.page.lines.len(), bytes(&self.pre));
        // the rows are links: each is shown as the whole of its row
        for (row, rel) in d.rows {
            self.page.links.push(Link {
                row: base + row,
                target: Target::Open(rel),
                shown: vec![(base + row, pre, pre + bytes(&d.lines[row].spans))],
            });
        }
        for l in d.lines {
            self.raw(l.spans);
        }
    }

    /// The cards of a canvas in reading order, its arrows after them (`canvas::outline`):
    /// a group as a heading over its cards, a text card as Markdown, a file card and a web
    /// card as links.
    fn canvas(&mut self, doc: &notes_core::canvas::Doc, depth: u8) {
        use notes_core::canvas::Card;
        let th = self.theme;
        let (cards, edges) = notes_core::canvas::outline(doc);
        if cards.is_empty() {
            let p = [piece(
                notes_core::i18n::tr("No cards on this canvas."),
                th.dim(),
                None,
            )];
            self.emit(&p, vec![], vec![]);
        }
        for c in cards {
            let indent = "  ".repeat(c.depth);
            match &c.card {
                Card::Group(label) => {
                    self.blank_line();
                    let p = [piece(&format!("{indent}▣ {label}"), th.heading(3), None)];
                    self.emit(&p, vec![], vec![]);
                }
                Card::Text(text) => {
                    self.pre.push(Span::raw(format!("{indent}│ ")));
                    let lines: Vec<&str> = text.split('\n').collect();
                    self.blank = false;
                    self.blocks(text, &lines, 0, &lines, depth.max(1));
                    if self.blank {
                        self.page.lines.pop();
                    }
                    self.pre.pop();
                    self.blank = false;
                }
                Card::File { file, subpath } => {
                    // the file at this very path, as the window opens it: no link that a note
                    // of another name answers to, or that makes one (`Road#map.md` is no `Road`)
                    let rel = std::path::PathBuf::from(file);
                    let exists = self.vault.note(&rel).is_some()
                        || self
                            .vault
                            .files
                            .iter()
                            .any(|p| notes_core::paths::rel_str(p) == *file);
                    let target = match subpath.strip_prefix('#').filter(|f| !f.is_empty()) {
                        Some(frag) => Target::Section {
                            rel,
                            frag: frag.to_string(),
                        },
                        None => Target::Open(rel),
                    };
                    let i = self.link(target);
                    let p = [
                        piece(&format!("{indent}▤ "), th.dim(), None),
                        piece(&format!("{file}{subpath}"), th.link(exists), Some(i)),
                    ];
                    self.emit(&p, vec![], vec![Span::raw(format!("{indent}  "))]);
                }
                Card::Link(u) => {
                    let i = self.link(Target::Url(u.clone()));
                    let p = [
                        piece(&format!("{indent}↗ "), th.dim(), None),
                        piece(u, th.url(), Some(i)),
                    ];
                    self.emit(&p, vec![], vec![Span::raw(format!("{indent}  "))]);
                }
                Card::Other(kind) => self.placeholder(kind, ""),
            }
        }
        if !edges.is_empty() {
            self.blank_line();
            self.raw(vec![Span::styled(
                notes_core::i18n::tr("Arrows").to_string(),
                th.dim(),
            )]);
            for (a, b, label) in edges {
                let label = label.map(|l| format!(" ({l})")).unwrap_or_default();
                let p = [piece(&format!("{a} → {b}{label}"), Style::new(), None)];
                self.emit(&p, vec![Span::raw("  ")], vec![Span::raw("    ")]);
            }
        }
    }

    /// A code block in a frame, its lines cut into pieces of the width (not wrapped at words).
    fn code(&mut self, lang: &str, lines: &[&str]) {
        let th = self.theme;
        let inner = self.width.saturating_sub(width(&self.pre) + 2).max(1);
        let head = if lang.is_empty() {
            "╭".to_string()
        } else {
            format!("╭─ {lang} ")
        };
        let fill = (inner + 2).saturating_sub(cols(&head));
        self.raw(vec![Span::styled(
            format!("{head}{}", "─".repeat(fill)),
            th.dim(),
        )]);
        for l in lines {
            self.code_line(l, inner, &[]);
        }
        self.raw(vec![Span::styled(
            format!("╰{}", "─".repeat(inner + 1)),
            th.dim(),
        )]);
    }

    /// One line of a code block `inner` columns wide: cut into rows, and one text. `marks`
    /// are the parts of it in a style of their own: (first char, char after the last, style).
    fn code_line(&mut self, l: &str, inner: usize, marks: &[(usize, usize, Style)]) {
        let th = self.theme;
        {
            // the style of each character as it is shown (a tab is four of them)
            let styles: Vec<Style> = if marks.is_empty() {
                vec![]
            } else {
                l.chars()
                    .enumerate()
                    .flat_map(|(i, c)| {
                        std::iter::repeat_n(
                            marks
                                .iter()
                                .find(|m| m.0 <= i && i < m.1)
                                .map_or(th.code(), |m| m.2),
                            if c == '\t' { 4 } else { 1 },
                        )
                    })
                    .collect()
            };
            let mut shown = 0;
            let l: String = l.replace('\t', "    ").chars().map(shown_char).collect();
            // (cut between two characters as they are seen, as the rows of a text are)
            let (mut from, mut w) = (0, 0);
            let mut out = vec![];
            for g in glyphs(&l) {
                if w + g.w > inner {
                    out.push(&l[from..g.a]);
                    (from, w) = (g.a, 0);
                }
                w += g.w;
            }
            out.push(&l[from..]);
            // the line is one text, whatever rows it is cut into
            let mut text = Text::default();
            let col = bytes(&self.pre) + "│ ".len();
            for part in out {
                if !part.is_empty() {
                    text.segs.push(Seg {
                        at: text.text.len(),
                        len: part.len(),
                        row: self.page.lines.len(),
                        col,
                    });
                    text.text.push_str(part);
                }
                let mut spans = vec![Span::styled("│ ", th.dim())];
                // (runs of one style; all of it as code where nothing is marked)
                let (mut run, mut of) = (String::new(), th.code());
                for c in part.chars() {
                    let style = styles.get(shown).copied().unwrap_or(th.code());
                    if style != of && !run.is_empty() {
                        spans.push(Span::styled(std::mem::take(&mut run), of));
                    }
                    of = style;
                    run.push(c);
                    shown += 1;
                }
                spans.push(Span::styled(run, of));
                self.row(spans);
            }
            if !text.segs.is_empty() {
                self.page.texts.push(text);
            }
        }
    }

    /// The lines of a script in a frame, as `code` shows a block: each is a line of the page
    /// the editor's cursor is found by (`Page::rows`).
    fn listing(&mut self, lines: &[&str]) {
        let marks = notes_script::highlight::marks(&lines.join("\n"), 0..lines.len());
        let th = self.theme;
        let inner = self.width.saturating_sub(width(&self.pre) + 2).max(1);
        let head = "╭─ python ";
        self.raw(vec![Span::styled(
            format!(
                "{head}{}",
                "─".repeat((inner + 2).saturating_sub(cols(head)))
            ),
            th.dim(),
        )]);
        for (i, l) in lines.iter().enumerate() {
            self.page.rows.push((i, self.page.lines.len()));
            let marks: Vec<(usize, usize, Style)> = marks
                .iter()
                .filter(|m| m.0 == i)
                .map(|m| (m.1, m.2, th.syntax(m.3)))
                .collect();
            self.code_line(l, inner, &marks);
        }
        self.raw(vec![Span::styled(
            format!("╰{}", "─".repeat(inner + 1)),
            th.dim(),
        )]);
    }

    /// The first `limit` lines of the text file `text` in a frame headed with its language,
    /// as `code` shows a block, each part in the colour of what it is in `lang`; a line under
    /// the frame says how many lines it leaves out.
    fn file_lines(&mut self, lang: notes_core::content::Lang, text: &str, limit: usize) {
        use notes_core::content::{code, text::lines};
        let th = self.theme;
        let all = lines(text);
        let marks = code::by_line(text, &code::spans(lang, text));
        let inner = self.width.saturating_sub(width(&self.pre) + 2).max(1);
        let head = format!("╭─ {} ", lang.name());
        self.raw(vec![Span::styled(
            format!(
                "{head}{}",
                "─".repeat((inner + 2).saturating_sub(cols(&head)))
            ),
            th.dim(),
        )]);
        for (i, l) in all.iter().enumerate().take(limit) {
            // (a line too long for a terminal is cut at a character, and says so)
            let cut = if l.len() > LINE_CHARS {
                l.char_indices().nth(LINE_CHARS).map(|(at, _)| at)
            } else {
                None
            };
            let shown = &l[..cut.unwrap_or(l.len())];
            let chars = |byte: usize| shown[..byte.min(shown.len())].chars().count();
            let whole = |m: &&(usize, usize, code::Token)| {
                m.0 < shown.len()
                    && shown.is_char_boundary(m.0)
                    && shown.is_char_boundary(m.1.min(shown.len()))
            };
            let mine: Vec<(usize, usize, Style)> = marks.get(i).map_or(vec![], |m| {
                m.iter()
                    .filter(whole)
                    .map(|m| (chars(m.0), chars(m.1), th.token(m.2)))
                    .collect()
            });
            match cut {
                Some(_) => self.code_line(&format!("{shown} …"), inner, &mine),
                None => self.code_line(shown, inner, &mine),
            }
        }
        self.raw(vec![Span::styled(
            format!("╰{}", "─".repeat(inner + 1)),
            th.dim(),
        )]);
        if all.len() > limit {
            let more = notes_core::i18n::tr("{} more lines are not shown here.")
                .replace("{}", &(all.len() - limit).to_string());
            self.emit(&[piece(&more, th.dim(), None)], vec![], vec![]);
        }
    }

    /// The table of a CSV file: its first row as the head, then its first `limit` rows, in as
    /// many columns as the width has room for; lines under it say what it leaves out. A value
    /// is shown as it is written (no Markdown is read in it), its first line only.
    fn file_table(&mut self, t: &notes_core::content::csv::Table, limit: usize) {
        let th = self.theme;
        let tr = notes_core::i18n::tr;
        // (a column needs some room, and the bar before it)
        let cols = t
            .cols
            .min((self.width.saturating_sub(width(&self.pre)) / 9).max(1));
        let cell = |v: &str| {
            let first = v.lines().next().unwrap_or("");
            let cut = first.char_indices().nth(200).map(|(at, _)| at);
            match cut {
                Some(at) => format!("{}…", &first[..at]),
                None if first.len() < v.trim_end().len() => format!("{first} …"),
                None => first.to_string(),
            }
        };
        let style = |r: usize| {
            if r == 0 {
                Style::new().add_modifier(Modifier::BOLD)
            } else {
                Style::new()
            }
        };
        let cells: Vec<Vec<Vec<Piece>>> = t
            .rows
            .iter()
            .take(limit + 1)
            .enumerate()
            .map(|(r, row)| {
                (0..cols)
                    .map(|c| {
                        vec![piece(
                            &cell(row.get(c).map_or("", String::as_str)),
                            style(r),
                            None,
                        )]
                    })
                    .collect()
            })
            .collect();
        self.table_of(cells, cols, t.rows.len() > 1);
        if t.rows.len() > limit + 1 {
            let more = tr("{} more rows are not shown here.")
                .replace("{}", &(t.rows.len() - limit - 1).to_string());
            self.emit(&[piece(&more, th.dim(), None)], vec![], vec![]);
        }
        if t.cols > cols {
            let more = tr("Only the first {} columns are shown.").replace("{}", &cols.to_string());
            self.emit(&[piece(&more, th.dim(), None)], vec![], vec![]);
        }
    }

    /// `![[target]]`: a note in place (with a bar, under its name), or a line naming what is
    /// embedded where the terminal cannot show it.
    fn embed(&mut self, target: &str, file: &str, frag: Option<&str>, depth: u8) {
        let th = self.theme;
        let rel = self.vault.resolve(file);
        let name = rel
            .as_ref()
            .and_then(|r| r.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| file.to_string());
        let with_frag = |n: &str| match frag {
            Some(f) => format!("{n} › {}", f.trim_start_matches('^')),
            None => n.to_string(),
        };
        match doc::embedded(file, rel.as_deref()) {
            Embedded::Missing => {
                let p = [piece(
                    &notes_core::i18n::tr("“{}” could not be found.").replace("{}", target),
                    th.dim().add_modifier(Modifier::ITALIC),
                    None,
                )];
                self.emit(&p, vec![], vec![]);
            }
            Embedded::Base => match rel.as_deref().and_then(|r| (self.docs)(r)) {
                Some(yaml) => {
                    let st = th.accent().add_modifier(Modifier::BOLD);
                    self.emit(
                        &[piece(&format!("▦ {}", with_frag(&name)), st, None)],
                        vec![],
                        vec![],
                    );
                    self.base(&yaml, frag);
                }
                None => self.placeholder("base", &with_frag(&name)),
            },
            Embedded::Image => self.placeholder("image", &name),
            Embedded::Pdf => self.placeholder("PDF", &name),
            Embedded::Audio => self.placeholder("audio", &name),
            // a text file: its first lines, or the first rows of its table, under its name
            Embedded::Text => {
                let read = rel
                    .as_deref()
                    .and_then(|r| {
                        Some((
                            self.vault.folder()?.join(r),
                            notes_core::content::text_lang(r)?,
                        ))
                    })
                    .map(|(at, lang)| notes_core::content::read_text(&at, lang));
                match read {
                    Some(Ok(doc)) if !doc.raw.is_empty() => {
                        let i = self.link(Target::Wiki(target.to_string()));
                        self.emit(
                            &[piece(
                                &format!("▤ {name}"),
                                th.accent().add_modifier(Modifier::BOLD),
                                Some(i),
                            )],
                            vec![],
                            vec![],
                        );
                        match &doc.table {
                            Some(t) => self.file_table(t, EMBED_ROWS),
                            None => self.file_lines(doc.lang, doc.text(true), EMBED_LINES),
                        }
                    }
                    _ => self.placeholder("file", &name),
                }
            }
            Embedded::Sheets => {
                let book = rel
                    .as_deref()
                    .and_then(|r| Some(self.vault.folder()?.join(r)))
                    .map(|at| notes_core::content::read_book(&at));
                match book.as_ref().map(|b| b.as_ref().map(|b| b.sheets.first())) {
                    Some(Ok(Some(s))) if s.table.cols > 0 => {
                        let i = self.link(Target::Wiki(target.to_string()));
                        self.emit(
                            &[
                                piece(
                                    &format!("▤ {name}"),
                                    th.accent().add_modifier(Modifier::BOLD),
                                    Some(i),
                                ),
                                piece(&format!("  {}", s.name), th.dim(), None),
                            ],
                            vec![],
                            vec![],
                        );
                        self.file_table(&s.table, EMBED_ROWS);
                    }
                    _ => self.placeholder("file", &name),
                }
            }
            Embedded::Document => {
                let doc = rel
                    .as_deref()
                    .and_then(|r| Some(self.vault.folder()?.join(r)))
                    .and_then(|at| notes_core::content::read_document(&at).ok());
                match doc
                    .map(|d| d.without_pictures())
                    .filter(|t| !t.trim().is_empty())
                {
                    Some(text) => {
                        let i = self.link(Target::Wiki(target.to_string()));
                        self.pre.push(Span::styled("┃ ", th.accent()));
                        self.emit(
                            &[piece(
                                &format!("▤ {name}"),
                                th.accent().add_modifier(Modifier::BOLD),
                                Some(i),
                            )],
                            vec![],
                            vec![],
                        );
                        // (its first lines: the document itself is a key away)
                        let all: Vec<&str> = text.split('\n').collect();
                        let shown = format!("\n{}", all[..all.len().min(EMBED_LINES)].join("\n"));
                        let lines: Vec<&str> = shown.split('\n').collect();
                        self.blocks(&shown, &lines, 0, &lines, 0);
                        if all.len() > EMBED_LINES {
                            let more = notes_core::i18n::tr("{} more lines are not shown here.")
                                .replace("{}", &(all.len() - EMBED_LINES).to_string());
                            self.emit(&[piece(&more, th.dim(), None)], vec![], vec![]);
                        }
                        self.pre.pop();
                        self.blank = false;
                    }
                    None => self.placeholder("file", &name),
                }
            }
            Embedded::Canvas if depth >= EMBED_DEPTH => self.placeholder("canvas", &name),
            Embedded::Canvas => match rel
                .as_deref()
                .and_then(|r| (self.docs)(r))
                .and_then(|t| notes_core::canvas::canvas_doc(&t))
            {
                Some(doc) => {
                    let i = self.link(Target::Wiki(target.to_string()));
                    let st = th.accent().add_modifier(Modifier::BOLD);
                    self.pre.push(Span::styled("┃ ", th.accent()));
                    self.emit(&[piece(&format!("▦ {name}"), st, Some(i))], vec![], vec![]);
                    let outer = std::mem::replace(&mut self.src, rel.clone());
                    self.canvas(&doc, depth + 1);
                    self.src = outer;
                    self.pre.pop();
                    self.blank = false;
                }
                None => self.placeholder("canvas", &name),
            },
            Embedded::Other => self.placeholder("file", &name),
            Embedded::Note if depth >= EMBED_DEPTH => {
                let stem = rel
                    .as_ref()
                    .and_then(|r| r.file_stem())
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                self.placeholder("note", &with_frag(&stem));
            }
            Embedded::Note => {
                let rel = rel.expect("a note that is there");
                let text = self
                    .vault
                    .note(&rel)
                    .map(|n| n.text.clone())
                    .unwrap_or_default();
                let stem = rel
                    .file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
                let title = match frag {
                    Some(f) => format!("{stem} > {}", f.trim_start_matches('^')),
                    None => stem,
                };
                let i = self.link(Target::Wiki(target.to_string()));
                let st = th.accent().add_modifier(Modifier::BOLD);
                let bar = Span::styled("┃ ", th.accent());
                self.pre.push(bar);
                self.emit(&[piece(&title, st, Some(i))], vec![], vec![]);
                let lines: Vec<&str> = text.split('\n').collect();
                let (s, e) = doc::embed_range(&text, &lines, frag);
                self.blank = false;
                let outer = self.src.replace(rel);
                self.blocks(&text, &lines[s..e], s, &lines, depth + 1);
                self.src = outer;
                // (the empty line its text ends with stays outside)
                if self.blank {
                    self.page.lines.pop();
                }
                self.pre.pop();
                self.blank = false;
            }
        }
    }

    /// A table in columns: each as wide as its widest cell where the width allows, else the
    /// widest ones narrower (their cells wrapped); the header bold, a rule under it.
    fn table(&mut self, rows: &[Vec<String>], all: &[&str]) {
        let cols = rows.iter().map(Vec::len).max().unwrap_or(0);
        if cols == 0 {
            return;
        }
        let cells: Vec<Vec<Vec<Piece>>> = rows
            .iter()
            .enumerate()
            .map(|(r, row)| {
                (0..cols)
                    .map(|c| {
                        self.inline(
                            row.get(c).map_or("", String::as_str),
                            if r == 0 {
                                Style::new().add_modifier(Modifier::BOLD)
                            } else {
                                Style::new()
                            },
                            all,
                        )
                    })
                    .collect()
            })
            .collect();
        self.table_of(cells, cols, rows.len() > 1);
    }

    /// The rows of a table whose cells are `cells` (`cols` in each row), laid out in columns;
    /// `ruled`: a rule stands under the first row.
    fn table_of(&mut self, cells: Vec<Vec<Vec<Piece>>>, cols: usize, ruled: bool) {
        let th = self.theme;
        if cols == 0 {
            return;
        }
        let natural = |c: usize| {
            cells
                .iter()
                .map(|row| pieces_width(&row[c]))
                .max()
                .unwrap_or(0)
                .max(1)
        };
        let mut colw: Vec<usize> = (0..cols).map(natural).collect();
        let avail = self
            .width
            .saturating_sub(width(&self.pre) + 3 * (cols - 1))
            .max(cols * 3);
        while colw.iter().sum::<usize>() > avail {
            let (i, w) = colw
                .iter()
                .enumerate()
                .max_by_key(|(_, w)| **w)
                .map(|(i, w)| (i, *w))
                .unwrap();
            if w <= 3 {
                break;
            }
            colw[i] = w - 1;
        }
        let pre = bytes(&self.pre);
        for (r, row) in cells.iter().enumerate() {
            let mut wrapped: Vec<Wrapped> = row
                .iter()
                .zip(&colw)
                .map(|(p, w)| wrap(p, *w, vec![], vec![]))
                .collect();
            let height = wrapped.iter().map(|w| w.lines.len()).max().unwrap_or(1);
            let base = self.page.lines.len();
            for (l, k) in wrapped.iter().flat_map(|w| &w.links) {
                self.page.links[*l].row = base + k;
            }
            // each cell is a text of its own, shown where its column stands in the rows; its
            // segments go in the order of its rows, a cursor of each goes over them once
            let mut texts: Vec<Text> = wrapped
                .iter_mut()
                .map(|w| Text {
                    text: std::mem::take(&mut w.text.text),
                    segs: vec![],
                })
                .collect();
            let mut next = vec![0; cols];
            // (and what is of a link in each cell, the same way)
            let mut link = vec![0; cols];
            for k in 0..height {
                let mut line = vec![];
                let mut col = pre;
                for (c, (cell, w)) in wrapped.iter().zip(&colw).enumerate() {
                    if c > 0 {
                        line.push(Span::styled(" │ ", th.dim()));
                        col += " │ ".len();
                    }
                    let (shown, kept) = fit_kept(
                        cell.lines
                            .get(k)
                            .map(|l| l.spans.clone())
                            .unwrap_or_default(),
                        *w,
                    );
                    let segs = &cell.text.segs;
                    while next[c] < segs.len() && segs[next[c]].row == k {
                        step();
                        let s = segs[next[c]];
                        // (what a column too narrow for a character cuts is in no row)
                        if s.col < kept {
                            texts[c].segs.push(Seg {
                                at: s.at,
                                len: s.len.min(kept - s.col),
                                row: base + k,
                                col: col + s.col,
                            });
                        }
                        next[c] += 1;
                    }
                    while let Some(&(l, _, a, b)) = cell.shown.get(link[c]).filter(|m| m.1 == k) {
                        step();
                        if a < kept {
                            self.page.links[l]
                                .shown
                                .push((base + k, col + a, col + b.min(kept)));
                        }
                        link[c] += 1;
                    }
                    col += bytes(&shown);
                    line.extend(shown);
                }
                self.row(line);
            }
            self.page
                .texts
                .extend(texts.into_iter().filter(|t| !t.segs.is_empty()));
            if r == 0 && ruled {
                let rule: Vec<String> = colw.iter().map(|w| "─".repeat(*w)).collect();
                self.raw(vec![Span::styled(rule.join("─┼─"), th.dim())]);
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod work {
    thread_local! { pub static STEPS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) }; }
    thread_local! { pub static LAID: std::cell::Cell<usize> = const { std::cell::Cell::new(0) }; }

    /// The steps since the last call.
    pub fn take() -> usize {
        STEPS.with(|s| s.replace(0))
    }

    /// The steps of the rows texts were wrapped to (`lay`) since the last call.
    pub fn take_laid() -> usize {
        LAID.with(|s| s.replace(0))
    }
}
