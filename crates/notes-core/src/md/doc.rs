//! A note as blocks, for both frontends to draw (`render` in the GUI's md.rs, `Reader::blocks`
//! in the terminal's read.rs): what each line is, decided once and kept as data. Each block says which line of the note it starts on, so a link
//! to a heading or block, the outline and a search can find it. Inline Markdown stays text:
//! `md::spans` reads it, as the window does.
use super::{Task, embed, heading, list_level, task};
use std::path::Path;

/// One block of a note, and the line it starts on (of the whole note).
#[derive(Clone, Debug, PartialEq)]
pub struct Block<'a> {
    pub line: usize,
    pub kind: Kind<'a>,
}

/// What a list item begins with.
#[derive(Clone, Debug, PartialEq)]
pub enum Marker<'a> {
    /// `-`, `*` or `+`
    Bullet,
    /// `1.` (as written, with the dot)
    Ordered(&'a str),
    /// a task: done or not
    Task(bool),
}

/// The kinds of blocks, in the order the reading view tells them apart.
#[derive(Clone, Debug, PartialEq)]
pub enum Kind<'a> {
    /// The front matter, as the lines show it: each with its key (as YAML reads it) and what
    /// stands behind the colon; a line that begins no entry is its own key, with nothing
    /// behind it. Only at the top of a note, where a closing `---` ends it.
    FrontMatter(Vec<(String, &'a str)>),
    /// A fenced code block that is no base, diagram or math: its language (may be empty) and
    /// its lines. An unclosed fence runs to the end.
    Code { lang: &'a str, lines: Vec<&'a str> },
    /// A ```` ```base ```` block: the YAML of a base embedded in the note.
    Base(String),
    /// A ```` ```mermaid ```` block that parses (`crate::mermaid::parse`); one that does not
    /// is shown as code.
    Mermaid(String),
    /// Display math, ```` ```math ```` or `$$ .. $$`: its source on one line
    /// (`crate::mathtext::to_text` makes it readable).
    Math(String),
    /// `# Heading`: its level (1 to 6) and text.
    Heading { level: usize, text: &'a str },
    /// `---`, `***` or `___`
    Rule,
    /// `[^id]: text`
    Footnote { id: &'a str, text: &'a str },
    /// `![[target|300]]`, `![[Note#Heading]]`, `![alt](path)` on a line of its own: the target
    /// as written, split at its `#`, and the width asked for (see `embedded`).
    Embed {
        target: String,
        file: String,
        frag: Option<String>,
        width: Option<f32>,
    },
    /// The rows of a table, the header first; the rule below the header is left out. The
    /// cells are as `md::table_cells` reads them: a `\|` of the source is a `|` here.
    Table(Vec<Vec<String>>),
    /// `> [!kind] Title` and the `>` lines below it. `folded`: written to start closed
    /// (`[!kind]-`). The title is the kind where none is written.
    Callout {
        kind: &'a str,
        title: String,
        folded: bool,
        body: Vec<&'a str>,
    },
    /// `> text`: one line of a quote.
    Quote(&'a str),
    /// A list item: its nesting level (`md::list_level`), what it begins with, and its text.
    Item {
        level: usize,
        marker: Marker<'a>,
        text: &'a str,
    },
    /// An empty line: space between blocks.
    Blank,
    /// Any other line, as it is written (each line its own paragraph, as the window shows it).
    Text(&'a str),
}

/// The blocks of `lines`, the first of which is line `first` of the note (front matter is
/// read at the top of a note only). A lone block id (`^id`) belongs to the block above and
/// is no block of its own.
pub fn parse<'a>(lines: &[&'a str], first: usize) -> Vec<Block<'a>> {
    let mut out = vec![];
    let mut i = 0;
    let at = |i: usize| first + i;
    if lines.first() == Some(&"---")
        && first == 0
        && let Some(e) = lines[1..].iter().position(|l| *l == "---")
    {
        let rows = lines[1..e + 1]
            .iter()
            .map(|l| {
                crate::props::key_of(l).map_or((l.trim().to_string(), ""), |(k, at)| {
                    (k.trim().to_string(), l[at + 1..].trim())
                })
            })
            .collect();
        out.push(Block {
            line: 0,
            kind: Kind::FrontMatter(rows),
        });
        i = e + 2;
    }
    while i < lines.len() {
        let line = lines[i];
        let t = line.trim_start();
        let start = i;
        let kind = if let Some(end) = super::Fence::end(lines, i) {
            let lang = super::Fence::lang(t);
            // (the line that closes it is no code; one that is not closed runs to the end)
            let closed = !super::Fence::open_after(lines[i..end].iter().copied());
            let code = lines[i + 1..end - closed as usize].to_vec();
            i = end - 1;
            match lang {
                "base" => Kind::Base(code.join("\n")),
                "mermaid" if crate::mermaid::parse(&code.join("\n")).is_some() => {
                    Kind::Mermaid(code.join("\n"))
                }
                "math" => Kind::Math(code.join(" ")),
                _ => Kind::Code { lang, lines: code },
            }
        } else if let Some((src, end)) = super::display_math(lines, i) {
            i = end;
            Kind::Math(src)
        } else if let Some((level, text)) = heading(line) {
            Kind::Heading { level, text }
        } else if t == "---" || t == "***" || t == "___" {
            Kind::Rule
        } else if let Some((id, text)) = t.strip_prefix("[^").and_then(|x| x.split_once("]:")) {
            Kind::Footnote {
                id,
                text: text.trim(),
            }
        } else if let Some((target, width)) = embed(t) {
            let (file, frag) = target
                .split_once('#')
                .map(|(a, b)| (a.to_string(), Some(b.to_string())))
                .unwrap_or((target.clone(), None));
            Kind::Embed {
                target,
                file,
                frag,
                width,
            }
        } else if t.starts_with('|') {
            let (rows, n) = super::table_rows(&lines[i..]);
            i += n - 1;
            Kind::Table(rows)
        } else if let Some(q) = t
            .strip_prefix('>')
            .map(|q| q.strip_prefix(' ').unwrap_or(q))
            .filter(|q| q.starts_with("[!"))
        {
            // callout: > [!note] Title; "[!note]-" starts it folded, "+" open
            let (kind, title) = q[2..].split_once(']').unwrap_or((&q[2..], ""));
            let (title, folded) = match title.strip_prefix('-') {
                Some(t) => (t, true),
                None => (title.strip_prefix('+').unwrap_or(title), false),
            };
            let title = if title.trim().is_empty() {
                kind.to_string()
            } else {
                title.trim().to_string()
            };
            let mut body = vec![];
            while i + 1 < lines.len() && lines[i + 1].trim_start().starts_with('>') {
                i += 1;
                body.push(lines[i].trim_start()[1..].trim_start());
            }
            Kind::Callout {
                kind,
                title,
                folded,
                body,
            }
        } else if let Some(q) = t.strip_prefix('>') {
            Kind::Quote(q.strip_prefix(' ').unwrap_or(q))
        } else if let Some(Task { done, body, .. }) = task(t) {
            Kind::Item {
                level: list_level(line),
                marker: Marker::Task(done),
                text: body.trim_start(),
            }
        } else if let Some(body) = t
            .strip_prefix("- ")
            .or_else(|| t.strip_prefix("* "))
            .or_else(|| t.strip_prefix("+ "))
        {
            Kind::Item {
                level: list_level(line),
                marker: Marker::Bullet,
                text: body,
            }
        } else if let Some(dot) = t
            .find(". ")
            .filter(|d| *d > 0 && *d < 4 && t[..*d].bytes().all(|b| b.is_ascii_digit()))
        {
            Kind::Item {
                level: list_level(line),
                marker: Marker::Ordered(&t[..dot + 1]),
                text: &t[dot + 2..],
            }
        } else if t.is_empty() {
            Kind::Blank
        } else if t.starts_with('^')
            && t.len() > 1
            && t[1..]
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-')
        {
            // a lone block id belongs to the block above; nothing to show
            i += 1;
            continue;
        } else {
            Kind::Text(line)
        };
        out.push(Block {
            line: at(start),
            kind,
        });
        i += 1;
    }
    out
}

/// What an embed shows, as the reading view decides it from the file its target means
/// (`resolved`; none: no file of the vault).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Embedded {
    /// a base (`.base`), the view after the `#` if one is named
    Base,
    Image,
    /// a PDF
    Pdf,
    /// a sound file
    Audio,
    /// a text file that is no note (`crate::content::Lang`): its text, or its table
    Text,
    /// a workbook: the table of its first sheet
    Sheets,
    /// a document of a word processor or a presentation: its text, as Markdown
    Document,
    /// a note: its text, or the section the `#` names, shown in place
    Note,
    Canvas,
    /// a file the reading view shows nothing of
    Other,
    /// no file of the vault has that name
    Missing,
}

/// What the embed of `file` (the target before its `#`) shows, the file it means being
/// `resolved`. A base is known by the name as written, as the reading view knows it.
pub fn embedded(file: &str, resolved: Option<&Path>) -> Embedded {
    let Some(rel) = resolved else {
        return Embedded::Missing;
    };
    let name = rel.to_string_lossy();
    if file.to_lowercase().ends_with(".base") {
        Embedded::Base
    } else if let Some(shown) = match notes_content::kind(&name) {
        notes_content::Kind::Image => Some(Embedded::Image),
        notes_content::Kind::Pdf => Some(Embedded::Pdf),
        notes_content::Kind::Audio => Some(Embedded::Audio),
        notes_content::Kind::Text(_) => Some(Embedded::Text),
        notes_content::Kind::Sheets => Some(Embedded::Sheets),
        notes_content::Kind::Document | notes_content::Kind::Slides => Some(Embedded::Document),
        notes_content::Kind::Other => None,
    } {
        shown
    } else if rel.extension().is_some_and(|e| e == "md") {
        Embedded::Note
    } else if rel
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("canvas"))
    {
        Embedded::Canvas
    } else {
        Embedded::Other
    }
}

/// The lines of a note that an embed of it shows: those of the section `frag` names (a
/// heading or a block id), else the body below the front matter. (start, end) of `lines`.
pub fn embed_range(text: &str, lines: &[&str], frag: Option<&str>) -> (usize, usize) {
    let body = crate::props::parse(text)
        .map_or(0, |(_, s)| s)
        .min(lines.len());
    frag.and_then(|f| super::section(lines, f))
        .unwrap_or((body, lines.len()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds<'a>(text: &'a str) -> Vec<(usize, Kind<'a>)> {
        let lines: Vec<&str> = text.split('\n').collect();
        parse(&lines, 0)
            .into_iter()
            .map(|b| (b.line, b.kind))
            .collect()
    }

    /// Display math on one line, on several, closed right above a heading, and not closed.
    #[test]
    fn display_math_blocks() {
        assert_eq!(
            kinds("$$x^2$$\n$$\na\nb\n$$\n# H"),
            [
                (0, Kind::Math("x^2".into())),
                (1, Kind::Math(" a b ".into())),
                (
                    5,
                    Kind::Heading {
                        level: 1,
                        text: "H"
                    }
                )
            ]
        );
        assert_eq!(kinds("$$ a\nb"), [(0, Kind::Math(" a b".into()))]);
    }

    /// Every kind of block, each on the line it starts on, told apart as the reading view does.
    #[test]
    fn every_kind_of_block() {
        let text = "---\ntitle: Hi\n\"a:b\": c\n  - item\n---\n# Head\n## Sub ^h\ntext **b**\n\n---\n***\n[^1]: note\n![[Pic.png|200]]\n![alt](my%20pic.png)\n![[Note#Part]]\n| A | B |\n| --- | :-: |\n| 1 | 2 |\n> [!tip]- Title\n> one\n> two\n> [!note]\n> quoted\n- [ ] open\n\t- [x] done\n* star\n+ plus\n12. twelve\n1234. no item\n^blk\n```rust\nfn x() {}\n```\n```math\na^2\nb\n```\n$$x^2$$\n$$\ny\n$$\n```base\nviews: []\n```\n```mermaid\ngraph LR\nA-->B\n```\n```mermaid\npie\n```\n```\nopen";
        let k = kinds(text);
        let want: Vec<(usize, Kind)> = vec![
            (
                0,
                Kind::FrontMatter(vec![
                    ("title".into(), "Hi"),
                    ("a:b".into(), "c"),
                    ("- item".into(), ""),
                ]),
            ),
            (
                5,
                Kind::Heading {
                    level: 1,
                    text: "Head",
                },
            ),
            (
                6,
                Kind::Heading {
                    level: 2,
                    text: "Sub ^h",
                },
            ),
            (7, Kind::Text("text **b**")),
            (8, Kind::Blank),
            (9, Kind::Rule),
            (10, Kind::Rule),
            (
                11,
                Kind::Footnote {
                    id: "1",
                    text: "note",
                },
            ),
            (
                12,
                Kind::Embed {
                    target: "Pic.png".into(),
                    file: "Pic.png".into(),
                    frag: None,
                    width: Some(200.0),
                },
            ),
            (
                13,
                Kind::Embed {
                    target: "my pic.png".into(),
                    file: "my pic.png".into(),
                    frag: None,
                    width: None,
                },
            ),
            (
                14,
                Kind::Embed {
                    target: "Note#Part".into(),
                    file: "Note".into(),
                    frag: Some("Part".into()),
                    width: None,
                },
            ),
            (
                15,
                Kind::Table(vec![
                    vec!["A".into(), "B".into()],
                    vec!["1".into(), "2".into()],
                ]),
            ),
            // a callout takes every `>` line below it, another callout's too
            (
                18,
                Kind::Callout {
                    kind: "tip",
                    title: "Title".into(),
                    folded: true,
                    body: vec!["one", "two", "[!note]", "quoted"],
                },
            ),
            (
                23,
                Kind::Item {
                    level: 0,
                    marker: Marker::Task(false),
                    text: "open",
                },
            ),
            (
                24,
                Kind::Item {
                    level: 1,
                    marker: Marker::Task(true),
                    text: "done",
                },
            ),
            (
                25,
                Kind::Item {
                    level: 0,
                    marker: Marker::Bullet,
                    text: "star",
                },
            ),
            (
                26,
                Kind::Item {
                    level: 0,
                    marker: Marker::Bullet,
                    text: "plus",
                },
            ),
            (
                27,
                Kind::Item {
                    level: 0,
                    marker: Marker::Ordered("12."),
                    text: "twelve",
                },
            ),
            (28, Kind::Text("1234. no item")),
            // (29: a lone block id, no block)
            (
                30,
                Kind::Code {
                    lang: "rust",
                    lines: vec!["fn x() {}"],
                },
            ),
            (33, Kind::Math("a^2 b".into())),
            (37, Kind::Math("x^2".into())),
            (38, Kind::Math(" y ".into())),
            (41, Kind::Base("views: []".into())),
            (44, Kind::Mermaid("graph LR\nA-->B".into())),
            // a diagram that is not drawn shows its source
            (
                48,
                Kind::Code {
                    lang: "mermaid",
                    lines: vec!["pie"],
                },
            ),
            (
                51,
                Kind::Code {
                    lang: "",
                    lines: vec!["open"],
                },
            ),
        ];
        assert_eq!(k.len(), want.len(), "{k:#?}");
        for (got, want) in k.iter().zip(&want) {
            assert_eq!(got, want);
        }
    }

    /// Front matter is read at the top of the note only, and only where it is closed; a part
    /// of a note (an embedded section) counts its lines from where it stands.
    #[test]
    fn front_matter_and_parts() {
        assert_eq!(
            kinds("---\nopen: yes\n# H"),
            vec![
                (0, Kind::Rule),
                (1, Kind::Text("open: yes")),
                (
                    2,
                    Kind::Heading {
                        level: 1,
                        text: "H"
                    }
                )
            ]
        );
        let lines = ["---", "a: b", "---", "x"];
        assert_eq!(
            parse(&lines, 4)[0],
            Block {
                line: 4,
                kind: Kind::Rule
            }
        );
        // an indented heading is text, an indented bullet a nested item
        assert_eq!(
            kinds("  # no\n    - deep"),
            vec![
                (0, Kind::Text("  # no")),
                (
                    1,
                    Kind::Item {
                        level: 1,
                        marker: Marker::Bullet,
                        text: "deep"
                    }
                )
            ]
        );
        // a quote is one block per line; a link in a list is no task
        assert_eq!(
            kinds("> a\n>b\n- [a](u)"),
            vec![
                (0, Kind::Quote("a")),
                (1, Kind::Quote("b")),
                (
                    2,
                    Kind::Item {
                        level: 0,
                        marker: Marker::Bullet,
                        text: "[a](u)"
                    }
                )
            ]
        );
    }

    /// The cells of a table are the ones `md::table_cells` reads: an escaped pipe is of its
    /// cell, so a link with a label is one cell; the rule below the header is no row.
    #[test]
    fn a_table_keeps_an_escaped_pipe_in_its_cell() {
        let row = |cells: &[&str]| cells.iter().map(|c| c.to_string()).collect::<Vec<_>>();
        let text = "| Title | Value |\n| --- | --- |\n| one | [[Book\\|Read this]] |\n| a \\| b | `x\\|y` |\n| C:\\\\| end\\\\\\| |\n|| edge ||\nafter";
        let table = Kind::Table(vec![
            row(&["Title", "Value"]),
            row(&["one", "[[Book|Read this]]"]),
            row(&["a | b", "`x|y`"]),
            row(&["C:\\\\", "end\\\\|"]),
            row(&["", "edge", ""]),
        ]);
        assert_eq!(kinds(text), vec![(0, table), (6, Kind::Text("after"))]);
    }

    #[test]
    fn what_an_embed_shows() {
        let r = |p: &str| Some(std::path::PathBuf::from(p));
        assert_eq!(
            embedded("Library.base", r("Library.base").as_deref()),
            Embedded::Base
        );
        assert_eq!(embedded("Pic", r("a/Pic.PNG").as_deref()), Embedded::Image);
        assert_eq!(embedded("R", r("R.pdf").as_deref()), Embedded::Pdf);
        assert_eq!(embedded("S", r("S.m4a").as_deref()), Embedded::Audio);
        assert_eq!(embedded("D", r("D.svg").as_deref()), Embedded::Image);
        assert_eq!(
            embedded("data.json", r("data.json").as_deref()),
            Embedded::Text
        );
        assert_eq!(embedded("t.csv", r("a/t.CSV").as_deref()), Embedded::Text);
        assert_eq!(
            embedded("b.xlsx", r("a/b.XLSX").as_deref()),
            Embedded::Sheets
        );
        assert_eq!(
            embedded("Letter", r("Letter.docx").as_deref()),
            Embedded::Document
        );
        assert_eq!(
            embedded("Talk.pptx", r("a/Talk.pptx").as_deref()),
            Embedded::Document
        );
        assert_eq!(embedded("Note", r("Note.md").as_deref()), Embedded::Note);
        assert_eq!(
            embedded("Board", r("Board.canvas").as_deref()),
            Embedded::Canvas
        );
        assert_eq!(embedded("x.zip", r("x.zip").as_deref()), Embedded::Other);
        assert_eq!(embedded("Gone", None), Embedded::Missing);
        let text = "---\na: b\n---\n# One\nx\n# Two\ny ^id\n";
        let lines: Vec<&str> = text.split('\n').collect();
        assert_eq!(embed_range(text, &lines, None), (3, lines.len()));
        assert_eq!(embed_range(text, &lines, Some("two")), (5, lines.len()));
        assert_eq!(embed_range(text, &lines, Some("^id")), (6, 7));
    }
}
