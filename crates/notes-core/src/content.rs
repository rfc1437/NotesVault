//! The files of the vault that are no notes, canvases, bases or scripts: what kind each is
//! and what is shown of it (`notes_content`, which reads no file), read from the vault here.
pub use notes_content::*;
use std::path::Path;

/// How much of a file that is no note is read: numbers the user sets (`Limit`), each with 0
/// for no limit. What a view shows has its own, and so has what the agent and the scripts
/// read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Limits {
    /// megabytes of a text file a view shows
    pub view_text_mb: u32,
    /// megabytes a workbook, a document or a presentation may have to be shown
    pub view_file_mb: u32,
    /// rows of a sheet a view shows
    pub view_rows: u32,
    /// megabytes a workbook, a document or a presentation may have to be read as Markdown
    pub agent_file_mb: u32,
    /// rows of a sheet given as Markdown
    pub agent_rows: u32,
    /// kilobytes a tool of the agent gives at once
    pub agent_kb: u32,
    /// lines the agent reads of a file at once
    pub agent_lines: u32,
}

impl Limits {
    /// What they are unless the user sets them.
    pub const DEFAULT: Limits = Limits {
        view_text_mb: 4,
        view_file_mb: 32,
        view_rows: 50_000,
        agent_file_mb: 32,
        agent_rows: 2000,
        agent_kb: 48,
        agent_lines: 2000,
    };

    pub fn get(&self, l: Limit) -> u32 {
        match l {
            Limit::ViewTextMb => self.view_text_mb,
            Limit::ViewFileMb => self.view_file_mb,
            Limit::ViewRows => self.view_rows,
            Limit::AgentFileMb => self.agent_file_mb,
            Limit::AgentRows => self.agent_rows,
            Limit::AgentKb => self.agent_kb,
            Limit::AgentLines => self.agent_lines,
        }
    }

    pub fn set(&mut self, l: Limit, n: u32) {
        *match l {
            Limit::ViewTextMb => &mut self.view_text_mb,
            Limit::ViewFileMb => &mut self.view_file_mb,
            Limit::ViewRows => &mut self.view_rows,
            Limit::AgentFileMb => &mut self.agent_file_mb,
            Limit::AgentRows => &mut self.agent_rows,
            Limit::AgentKb => &mut self.agent_kb,
            Limit::AgentLines => &mut self.agent_lines,
        } = n;
    }
}

impl Default for Limits {
    fn default() -> Self {
        Limits::DEFAULT
    }
}

/// One of the `Limits`: what the settings of both frontends list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Limit {
    ViewTextMb,
    ViewFileMb,
    ViewRows,
    AgentFileMb,
    AgentRows,
    AgentKb,
    AgentLines,
}

impl Limit {
    pub const ALL: [Limit; 7] = [
        Limit::ViewTextMb,
        Limit::ViewFileMb,
        Limit::ViewRows,
        Limit::AgentFileMb,
        Limit::AgentRows,
        Limit::AgentKb,
        Limit::AgentLines,
    ];

    /// Its name in the file of the settings.
    pub fn key(self) -> &'static str {
        match self {
            Limit::ViewTextMb => "view_text_mb",
            Limit::ViewFileMb => "view_file_mb",
            Limit::ViewRows => "view_rows",
            Limit::AgentFileMb => "agent_file_mb",
            Limit::AgentRows => "agent_rows",
            Limit::AgentKb => "agent_kb",
            Limit::AgentLines => "agent_lines",
        }
    }

    /// Its name, as the settings call it.
    pub fn name(self) -> &'static str {
        match self {
            Limit::ViewTextMb => "Text files: megabytes shown",
            Limit::ViewFileMb => "Workbooks, documents, presentations: megabytes shown",
            Limit::ViewRows => "Sheets: rows shown",
            Limit::AgentFileMb => {
                "Agent and scripts: megabytes of a workbook, document or presentation read"
            }
            Limit::AgentRows => "Agent and scripts: rows of a sheet read",
            Limit::AgentKb => "Agent: kilobytes a tool gives at once",
            Limit::AgentLines => "Agent: lines of a file read at once",
        }
    }
}

/// What the settings say under each `Limit`.
pub const LIMIT_HINT: &str = "A longer file is cut here. 0 = no limit.";

// The limits in force: those of the settings (`set_limits`, by the core on the thread it
// runs on, which is the one that reads the files shown and answers the agent).
thread_local!(static LIMITS: std::cell::Cell<Limits> = const { std::cell::Cell::new(Limits::DEFAULT) });

pub fn limits() -> Limits {
    LIMITS.with(|l| l.get())
}

pub fn set_limits(l: Limits) {
    LIMITS.with(|c| c.set(l));
}

/// What `f` reads for a view, with no limit: the whole file, as the user asked for it.
pub fn whole<T>(f: impl FnOnce() -> T) -> T {
    let was = limits();
    set_limits(Limits {
        view_text_mb: 0,
        view_file_mb: 0,
        view_rows: 0,
        ..was
    });
    let out = f();
    set_limits(was);
    out
}

/// `n` units of `1 << shift` bytes (or lines, rows: `shift` 0) as a count; 0 is no limit.
pub fn within(n: u32, shift: u32) -> usize {
    if n == 0 {
        usize::MAX
    } else {
        (n as usize).checked_shl(shift).unwrap_or(usize::MAX)
    }
}

/// Whether the workbook, document or presentation at `path` is larger than a view shows.
pub fn too_large(path: &Path) -> bool {
    let most = limits().view_file_mb;
    most != 0 && facts(path).is_some_and(|f| f.size > within(most, 20) as u64)
}

/// The text file at `path`, written in `lang`, ready to be shown: its first bytes
/// (`Limits::view_text_mb`) as text, formatted and as a table where its language has that.
/// An error says, in the language of the app, why there is nothing to show.
pub fn read_text(path: &Path, lang: Lang) -> Result<text::Doc, String> {
    let tr = crate::i18n::tr;
    let (bytes, more) = crate::fs::read_start(path, within(limits().view_text_mb, 20))
        .map_err(|_| tr("The file could not be read.").to_string())?;
    text::Doc::open(lang, &bytes, more)
        .ok_or_else(|| tr("This file is no text: it is not shown.").to_string())
}

/// The workbook at `path`, ready to be shown: its sheets as tables. An error says, in the
/// language of the app, why there is nothing to show.
pub fn read_book(path: &Path) -> Result<sheets::Book, String> {
    let tr = crate::i18n::tr;
    let l = limits();
    // ponytail: a workbook is unpacked whole by its reader, whatever is shown of it; the
    // limit keeps what that can cost within bounds
    let (bytes, more) = crate::fs::read_start(path, within(l.view_file_mb, 20))
        .map_err(|_| tr("The file could not be read.").to_string())?;
    if more {
        return Err(
            tr("This file is too large to be shown here ({} MB at most).")
                .replace("{}", &l.view_file_mb.to_string()),
        );
    }
    sheets::open(bytes, within(l.view_rows, 0))
        .ok_or_else(|| tr("This workbook could not be read.").to_string())
}

/// The document of a word processor or the presentation at `path`, ready to be shown: as
/// Markdown, with its pictures. A note (`.md`, one in the trash) is its own Markdown. An
/// error says, in the language of the app, why there is nothing to show.
pub fn read_document(path: &Path) -> Result<docx::Converted, String> {
    let tr = crate::i18n::tr;
    let most = limits().view_file_mb;
    let (bytes, more) = crate::fs::read_start(path, within(most, 20))
        .map_err(|_| tr("The file could not be read.").to_string())?;
    if more {
        return Err(
            tr("This file is too large to be shown here ({} MB at most).")
                .replace("{}", &most.to_string()),
        );
    }
    if extension(&path.to_string_lossy()) == "md" {
        return Ok(docx::Converted {
            markdown: String::from_utf8_lossy(&bytes).into_owned(),
            pictures: vec![],
        });
    }
    document(&path.to_string_lossy(), bytes)
        .ok_or_else(|| tr("This document could not be read.").to_string())
}

/// What is known of a file without reading it: how large it is, and when it was last
/// changed (local time), where the system tells.
#[derive(Debug, Clone, PartialEq)]
pub struct Facts {
    pub size: u64,
    pub modified: Option<String>,
}

/// The `Facts` of the file at `path`. None: there is no such file.
pub fn facts(path: &Path) -> Option<Facts> {
    #[cfg(any(test, feature = "test-hooks"))]
    crate::test_hooks::bump(&crate::test_hooks::FILE_STATS);
    let m = std::fs::metadata(path).ok().filter(|m| m.is_file())?;
    let modified = m
        .modified()
        .ok()
        .and_then(|t| jiff::Timestamp::try_from(t).ok())
        .map(|t| {
            t.to_zoned(jiff::tz::TimeZone::system())
                .strftime("%Y-%m-%d %H:%M")
                .to_string()
        });
    Some(Facts {
        size: m.len(),
        modified,
    })
}

/// 1536 -> "1.5 KB"
pub fn size_text(bytes: u64) -> String {
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let (mut n, mut unit) = (bytes as f64 / 1024.0, 0);
    while n >= 1024.0 && unit < 3 {
        n /= 1024.0;
        unit += 1;
    }
    format!("{n:.1} {}", ["KB", "MB", "GB", "TB"][unit])
}

/// The kind of the file `rel`.
pub fn kind_of(rel: &Path) -> Kind {
    kind(&rel.to_string_lossy())
}

/// Whether the file `rel` is shown as the Markdown made from it: a document, a presentation.
pub fn is_document(rel: &Path) -> bool {
    matches!(kind_of(rel), Kind::Document | Kind::Slides)
}

/// Whether the file `rel` is read as Markdown made from it (`converted`): a workbook, a
/// document, a presentation. Such
/// a file is no text file: nothing writes text to it.
pub fn is_converted(rel: &Path) -> bool {
    converted(kind(&rel.to_string_lossy()))
}

/// The file at `path` as Markdown, for who reads text (the agent, a script), where it
/// `is_converted`, within what the agent and the scripts read (`Limits::agent_file_mb`,
/// `Limits::agent_rows`). None: it is not, or it could not be read.
pub fn read_markdown(path: &Path) -> Option<String> {
    if !is_converted(path) {
        return None;
    }
    let l = limits();
    let (bytes, more) = crate::fs::read_start(path, within(l.agent_file_mb, 20)).ok()?;
    if more {
        return None;
    }
    markdown(&path.to_string_lossy(), bytes, l.agent_rows as usize)
}

/// The language of the file `rel`, where it is a text file the app shows (`Kind::Text`).
pub fn text_lang(rel: &Path) -> Option<Lang> {
    match kind(&rel.to_string_lossy()) {
        Kind::Text(lang) => Some(lang),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A text file is read up to the limit and said to be longer; what is no text, or no
    /// file, is an error and never a panic.
    #[test]
    fn a_text_file_is_read_for_its_view() {
        let dir = crate::test_hooks::TestDir::new("nv-core-content");
        std::fs::write(dir.join("a.json"), "{\"a\":1}").unwrap();
        std::fs::write(dir.join("bin.txt"), [0u8, 1, 2, 0, 0, 0]).unwrap();
        std::fs::write(dir.join("long.txt"), vec![b'x'; (4 << 20) + 10]).unwrap();
        let doc = read_text(&dir.join("a.json"), Lang::Json).unwrap();
        assert_eq!(
            (doc.text(true), doc.truncated),
            ("{\n  \"a\": 1\n}\n", false)
        );
        let long = read_text(&dir.join("long.txt"), Lang::Plain).unwrap();
        assert_eq!((long.raw.len(), long.truncated), (4 << 20, true));
        // all of it where that is asked for, and where the limit is another one or none
        let all = whole(|| read_text(&dir.join("long.txt"), Lang::Plain)).unwrap();
        assert_eq!((all.raw.len(), all.truncated), ((4 << 20) + 10, false));
        assert_eq!(
            limits(),
            Limits::DEFAULT,
            "the limits are back after the whole file was read"
        );
        set_limits(Limits {
            view_text_mb: 1,
            ..Limits::DEFAULT
        });
        assert_eq!(
            read_text(&dir.join("long.txt"), Lang::Plain)
                .unwrap()
                .raw
                .len(),
            1 << 20
        );
        set_limits(Limits {
            view_text_mb: 0,
            ..Limits::DEFAULT
        });
        assert!(
            !read_text(&dir.join("long.txt"), Lang::Plain)
                .unwrap()
                .truncated
        );
        set_limits(Limits::DEFAULT);
        assert!(read_text(&dir.join("bin.txt"), Lang::Plain).is_err());
        assert!(read_text(&dir.join("none.txt"), Lang::Plain).is_err());
        assert!(read_text(&dir, Lang::Plain).is_err(), "a folder is no file");
        std::fs::write(
            dir.join("b.xlsx"),
            sheets::fixture::xlsx(&[("One", &[&["a", "b"], &["1", "2"]])]),
        )
        .unwrap();
        std::fs::write(dir.join("bad.xlsx"), "no workbook").unwrap();
        assert_eq!(
            read_book(&dir.join("b.xlsx")).unwrap().sheets[0].table.rows,
            [["a", "b"], ["1", "2"]]
        );
        assert!(
            read_book(&dir.join("bad.xlsx")).is_err() && read_book(&dir.join("none.xlsx")).is_err()
        );
        // a sheet is cut at the rows the settings say, for a view and for who reads text
        set_limits(Limits {
            view_rows: 1,
            agent_rows: 0,
            ..Limits::DEFAULT
        });
        let cut = read_book(&dir.join("b.xlsx")).unwrap();
        assert_eq!(
            (cut.sheets[0].table.rows.len(), cut.sheets[0].more_rows),
            (1, 1)
        );
        assert_eq!(
            whole(|| read_book(&dir.join("b.xlsx"))).unwrap().sheets[0].more_rows,
            0
        );
        assert!(!too_large(&dir.join("b.xlsx")));
        set_limits(Limits::DEFAULT);
        assert_eq!(
            read_markdown(&dir.join("b.xlsx")).as_deref(),
            Some("## One\n\n| a | b |\n| --- | --- |\n| 1 | 2 |\n")
        );
        assert_eq!(
            (
                read_markdown(&dir.join("bad.xlsx")),
                read_markdown(&dir.join("a.json"))
            ),
            (None, None)
        );
        assert!(is_converted(Path::new("x/B.XLS")) && !is_converted(Path::new("t.csv")));
        std::fs::write(dir.join("d.docx"), docx::fixture::sample()).unwrap();
        std::fs::write(dir.join("bad.docx"), "no document").unwrap();
        let doc = read_document(&dir.join("d.docx")).unwrap();
        assert!(doc.markdown.starts_with("# Report\n") && doc.pictures.len() == 1);
        assert_eq!(read_markdown(&dir.join("d.docx")), Some(doc.markdown));
        assert!(
            read_document(&dir.join("bad.docx")).is_err()
                && read_markdown(&dir.join("bad.docx")).is_none()
        );
        assert_eq!(
            (
                kind_of(Path::new("a/D.DOCX")),
                is_converted(Path::new("d.docm"))
            ),
            (Kind::Document, true)
        );
        std::fs::write(dir.join("t.pptx"), pptx::fixture::sample()).unwrap();
        let deck = read_document(&dir.join("t.pptx")).unwrap();
        assert!(deck.markdown.starts_with("## 1. Fruit report\n") && deck.pictures.len() == 1);
        assert_eq!(read_markdown(&dir.join("t.pptx")), Some(deck.markdown));
        assert!(
            is_document(Path::new("T.PPTX"))
                && is_document(Path::new("d.docx"))
                && !is_document(Path::new("b.xlsx"))
                && is_converted(Path::new("t.pptx"))
        );
        assert_eq!(
            (
                text_lang(Path::new("a/b.YML")),
                text_lang(Path::new("a.png")),
                text_lang(Path::new("a.md"))
            ),
            (Some(Lang::Yaml), None, None)
        );
    }
}
