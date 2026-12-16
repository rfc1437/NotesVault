//! What the screen shows: the layout at each size, the tree, the tab strip, the status bar,
//! and the reading view of a note with every kind of block and every placeholder.
use super::*;
use notes_core::command::Command;
use notes_core::vault::Effect;
use notes_core::workspace::{Tab, tab_title};

pub const SAMPLE: &str = "---
title: Sample
tags:
  - demo
  - tui
---
# Heading one

Some **bold**, *italic*, ~~gone~~, ==marked==, `code`, $x^2$ and a [[Other|link]] to [[Missing]], a [site](https://example.org) and #tag.[^1]

## Lists

- bullet
\t- nested
1. first
- [ ] open task
- [x] done task

> a quote

> [!tip] Callout title
> callout body

| Name | Value |
| --- | --- |
| alpha | 1 |
| beta | 22 |

---

```rust
fn main() {}
```

$$
\\sum_{i=1}^{n} i
$$

```mermaid
graph LR
A --> B
```

```base
views: []
```

![[Pic.png]]
![[Report.pdf]]
![[Song.mp3]]
![[Board.canvas]]
![[Library.base#All]]
![[data.zip]]
![[Nowhere]]
![[Other#Part]]

[^1]: The footnote.
";

pub const FILES: &[(&str, &str)] = &[
    ("Sample.md", SAMPLE),
    (
        "Other.md",
        "# Other\n\nIntro\n\n## Part\n\nPart text [[Sample]]\n",
    ),
    ("Welcome.md", "Hello [[Sample]] and [[Other#Part]].\n"),
    ("Projects/Plan.md", "# Plan\n"),
    ("Projects/Deep/Inner.md", "x"),
    ("Pic.png", "png"),
    ("Report.pdf", "pdf"),
    ("Song.mp3", "mp3"),
    ("Board.canvas", "{\"nodes\":[],\"edges\":[]}"),
    ("Library.base", "views:\n  - type: table\n    name: All\n"),
    ("data.zip", "zip"),
];

fn page_text(app: &App, rel: &str, w: usize) -> String {
    let p = crate::read::page(&app.core.vault, std::path::Path::new(rel), w, app.theme);
    p.lines
        .iter()
        .map(|l| {
            l.spans
                .iter()
                .map(|s| s.content.as_ref())
                .collect::<String>()
                .trim_end()
                .to_string()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The screen against what it should show; on a difference both are printed whole.
#[track_caller]
pub fn same(got: &str, want: &str) {
    let want = want
        .strip_prefix('\n')
        .unwrap_or(want)
        .trim_end_matches('\n');
    let got = got.trim_end_matches('\n');
    assert!(
        got == want,
        "the screen shows:\n{got}\n---- instead of:\n{want}\n----"
    );
}

const SMALL: &[(&str, &str)] = &[
    ("Welcome.md", "Hello [[Plan]].\n"),
    (
        "Projects/Plan.md",
        "# Plan\n\n## Steps\n\nSee [[Welcome]] and **this**.\n",
    ),
    ("Board.canvas", "{\"nodes\":[],\"edges\":[]}"),
    ("Pic.png", "png"),
];

/// Wide: the tree, the tab strip, the header with where the note is, the note, the right
/// sidebar with its backlinks, the status bar with the counts and the vault's name.
#[test]
fn a_wide_terminal_shows_every_part() {
    let (_d, mut app) = app("wide", SMALL, 100, 11);
    typ(&mut app, "<Tab>jt"); // the tree: Plan, in a new tab
    app.apply(crate::keys::Act::ToggleRight);
    same(
        &screen(&app),
        "
 Welcome │ Plan
 ‹ ›  Projects / Plan
 ▤ Files  / ★           │ Plan                                             │ ← Backlinks  → # ≡ ± ↺
 ▾ Projects             │                                                  │ Linked mentions  1
     Plan               │ Plan                                             │ Welcome
   Board CANVAS         │                                                  │   Hello [[Plan]].
   Pic PNG              │ Steps                                            │
   Welcome              │                                                  │ Unlinked mentions  0
                        │ See Welcome and this.                            │
                        │                                                  │
 READ   ? keys                                               1 backlinks  8 words  48 characters  V",
    );
}

/// Narrower: one sidebar beside the note, the one with the focus (else the left one); the
/// counts give way to the message in the status bar.
#[test]
fn a_narrow_terminal_shows_one_sidebar() {
    let (_d, mut app) = app("narrow", SMALL, 70, 7);
    app.right = true;
    same(
        &screen(&app),
        "
 Welcome
 ‹ ›  Welcome
 ▤ Files  / ★        │ Welcome
 ▾ Projects          │
     Plan            │ Hello Plan.
   Board CANVAS      │
 READ   ? keys                 1 backlinks  2 words  16 characters  V",
    );
    typ(&mut app, "<Tab>"); // to the right sidebar
    same(
        &screen(&app),
        "
 Welcome
 ‹ ›  Welcome
 Welcome                                        │ ← Backli…  → # ≡ ± ↺
                                                │ Linked mentions  1
 Hello Plan.                                    │ Plan
                                                │   See [[Welcome]] …
 READ   ? keys                 1 backlinks  2 words  16 characters  V",
    );
}

/// Very narrow: only the panel with the focus, the whole width.
#[test]
fn a_very_narrow_terminal_shows_the_focused_panel_alone() {
    let (_d, mut app) = app("tiny", SMALL, 40, 7);
    same(
        &screen(&app),
        "
 Welcome
 ‹ ›  Welcome
 Welcome

 Hello Plan.

 READ   ? keys                        V",
    );
    typ(&mut app, "<Tab>");
    same(
        &screen(&app),
        "
 Welcome
 ‹ ›  Welcome
 Files · Search · Bookmarks            │
 ▾ Projects                            │
     Plan                              │
   Board CANVAS                        │
 READ   ? keys                        V",
    );
}

/// Too small for anything: it says so (and nothing panics).
#[test]
fn a_tiny_terminal_says_it_is_too_small() {
    let (_d, mut app) = app("toosmall", SMALL, 20, 4);
    same(
        &screen(&app),
        "
Terminal too small
(30×6)",
    );
    for (w, h) in [(0, 0), (1, 1), (29, 40), (200, 5), (30, 6)] {
        app.size = (w, h);
        screen(&app);
    }
}

/// Many tabs: the strip is scrolled so the active one is in sight; an unsaved note is marked.
#[test]
fn the_tab_strip_keeps_the_active_tab_in_sight() {
    let (_d, mut app) = app("tabs", FILES, 40, 6);
    for f in ["Sample.md", "Other.md", "Projects/Plan.md", "Board.canvas"] {
        app.run(Command::Open {
            rel: f.into(),
            new_tab: true,
        });
    }
    app.run(Command::SetText {
        rel: "Other.md".into(),
        text: "changed".into(),
    });
    same(
        screen(&app).lines().next().unwrap(),
        "
lcome │ Sample │ Other ● │ Plan │ Board",
    );
    // (going to another tab saves the note)
    app.run(Command::SelectTab(0));
    same(
        screen(&app).lines().next().unwrap(),
        "
 Welcome │ Sample │ Other │ Plan │ Board",
    );
}

/// A session of very many tabs, the strip far wider than 65535 columns (names of wide
/// characters among them): the first, a middle and the last tab are shown with the active one
/// in sight, the keys go from one to the next, and a click selects the tab drawn at its column.
#[test]
fn a_tab_strip_wider_than_any_terminal_is_shown_and_clicked_where_it_is_drawn() {
    const N: usize = 2500;
    let name = |i: usize| {
        format!(
            "{i:04} {}",
            if i.is_multiple_of(2) {
                "長".repeat(30)
            } else {
                format!("👩‍💻{}", "x".repeat(59))
            }
        )
    };
    let files: Vec<(String, &str)> = (0..N)
        .map(|i| (format!("{}.md", name(i)), "text"))
        .collect();
    let files: Vec<(&str, &str)> = files.iter().map(|(f, t)| (f.as_str(), *t)).collect();
    let (_d, mut app) = app("wide-tabs", &files, 120, 10);
    app.left = false;
    for (f, _) in &files {
        app.run(Command::Open {
            rel: (*f).into(),
            new_tab: true,
        });
    }
    let tab = |app: &App, i: usize| {
        app.core
            .ws
            .tabs
            .iter()
            .position(|t| {
                t.tab
                    .file()
                    .is_some_and(|p| p.file_stem().unwrap().to_string_lossy() == name(i))
            })
            .unwrap()
    };
    let shown = |app: &App| tab_title(&app.core.ws.tab());
    // (the text of cells: the cell a wide character also fills is not part of it)
    let text = |cells: &[String]| {
        let mut skip = false;
        let t: String = cells
            .iter()
            .filter(|c| {
                !std::mem::replace(
                    &mut skip,
                    unicode_width::UnicodeWidthStr::width(c.as_str()) > 1,
                )
            })
            .map(|c| c.as_str())
            .collect();
        t
    };
    let cells = |app: &App| {
        let b = buffer(app);
        (0..b.area.width)
            .map(|x| b[(x, 0)].symbol().to_string())
            .collect::<Vec<_>>()
    };
    let strip = |app: &App| text(&cells(app)).trim_end().to_string();
    let click = |app: &mut App, x: u16| {
        app.mouse(crossterm::event::MouseEvent {
            kind: crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left),
            column: x,
            row: 0,
            modifiers: KeyModifiers::NONE,
        });
    };
    assert!(app.core.ws.tabs.len() >= N && N * 60 > 2 * usize::from(u16::MAX));

    // the last one (the one opened last): at the right end of the strip, the one before it beside it
    assert_eq!(shown(&app), name(N - 1));
    assert!(
        strip(&app).ends_with(&format!("長長長 │ {}", name(N - 1))),
        "{}",
        strip(&app)
    );
    // a middle one and the first: selected, drawn in sight, and left with the keys
    for i in [N / 2, N / 2 + 1, 0] {
        app.run(Command::SelectTab(tab(&app, i)));
        assert!(strip(&app).contains(&name(i)), "{}", strip(&app));
        typ(&mut app, "]");
        assert_eq!(shown(&app), name(i + 1));
        assert!(strip(&app).ends_with(&name(i + 1)), "{}", strip(&app));
        typ(&mut app, "[");
        assert_eq!(shown(&app), name(i));
    }
    app.run(Command::SelectTab(0));
    assert!(
        strip(&app).starts_with(&format!(" {}", tab_title(&app.core.ws.tabs[0].tab))),
        "{}",
        strip(&app)
    );

    // every column of the strip, wherever it is scrolled to: a click selects the tab whose
    // name is drawn there (a name cut off at the left edge is the one before its neighbour),
    // and the line between two tabs selects none
    for active in [N - 1, N / 2, N / 2 + 1, 1, 0] {
        let active = tab(&app, active);
        app.run(Command::SelectTab(active));
        let row = cells(&app);
        // the parts of the row between the lines, and the tab each one is of
        let mut parts: Vec<(usize, usize, Option<usize>)> = vec![];
        let mut start = 0;
        for x in 0..=row.len() {
            if x == row.len() || row[x] == "│" {
                let part = text(&row[start..x]);
                let n = part
                    .trim()
                    .split(' ')
                    .next()
                    .and_then(|n| n.parse::<usize>().ok())
                    .filter(|n| part.contains(&name(*n)));
                parts.push((start, x, n.map(|n| tab(&app, n))));
                start = x + 1;
            }
        }
        assert!(parts.len() >= 2, "{row:?}");
        let known = parts.iter().position(|p| p.2.is_some()).unwrap();
        for (k, (from, to, n)) in parts.clone().into_iter().enumerate() {
            let i = n.unwrap_or_else(|| parts[known].2.unwrap() + k - known);
            if !row[from..to].concat().trim().is_empty() {
                assert!(i < app.core.ws.tabs.len(), "{row:?}");
            }
            for x in from..to {
                app.run(Command::SelectTab(active));
                click(&mut app, x as u16);
                let want = if i < app.core.ws.tabs.len() {
                    i
                } else {
                    active
                };
                assert_eq!(app.core.ws.active, want, "column {x} of {row:?}");
            }
            if to < row.len() {
                app.run(Command::SelectTab(active));
                click(&mut app, to as u16);
                assert_eq!(app.core.ws.active, active, "the line at column {to}");
            }
        }
    }
}

/// What the terminal cannot show is a panel that names it, never an empty screen.
#[test]
fn tabs_the_terminal_cannot_show_name_what_they_hold() {
    let (_d, mut app) = app("kinds", FILES, 80, 14);
    app.left = false;
    for (tab, kind, name) in [
        (Tab::File("Pic.png".into()), "▢ Image", "Pic.png"),
        (Tab::File("Report.pdf".into()), "▢ PDF", "Report.pdf"),
        (Tab::File("Song.mp3".into()), "▢ Audio", "Song.mp3"),
        (Tab::Graph, "▢ Graph view", "Graph view"),
        (
            Tab::Web("https://example.org/a".into()),
            "▢ Web page",
            "https://example.org/a",
        ),
    ] {
        app.run(Command::Show {
            tab,
            new_tab: false,
        });
        let s = screen(&app);
        assert!(
            s.contains(kind)
                && s.contains(name)
                && s.contains("The terminal cannot show this yet."),
            "{s}"
        );
    }
    app.run(Command::NewTab);
    assert!(screen(&app).contains("Open a note from the file tree"));
    // a canvas and a base it shows (as an outline, as a table)
    app.run(Command::Show {
        tab: Tab::Canvas("Board.canvas".into()),
        new_tab: false,
    });
    assert!(
        screen(&app).contains("Outline of a canvas"),
        "{}",
        screen(&app)
    );
    app.run(Command::Show {
        tab: Tab::Base("Library.base".into()),
        new_tab: false,
    });
    assert!(
        screen(&app).contains("file name") && !screen(&app).contains("cannot show"),
        "{}",
        screen(&app)
    );
}

/// The status bar: the mode, a message (an error until it is dismissed), the counts of the
/// note as the window counts them, the vault.
#[test]
fn the_status_bar_tells_the_counts_and_the_messages() {
    let (_d, mut app) = app("status", SMALL, 90, 6);
    let last = |app: &App| screen(app).lines().last().unwrap().to_string();
    same(
        &last(&app),
        "
 READ   ? keys                                     1 backlinks  2 words  16 characters  V",
    );
    app.take_in(vec![Effect::Error {
        msg: "It went wrong".into(),
        file: Some("Welcome.md".into()),
    }]);
    same(
        &last(&app),
        "
 READ   It went wrong                              1 backlinks  2 words  16 characters  V",
    );
    // the save that failed went through
    app.take_in(vec![Effect::Written("Welcome.md".into())]);
    assert!(last(&app).contains("? keys"));
    // another one stays until it is dismissed
    app.take_in(vec![Effect::Error {
        msg: "Another".into(),
        file: None,
    }]);
    app.tick(std::time::Instant::now() + std::time::Duration::from_secs(60));
    assert!(last(&app).contains("Another"));
    typ(&mut app, "<Esc>");
    assert!(last(&app).contains("? keys"));
    // a narrow bar keeps the message and the vault, not the counts
    app.size = (40, 6);
    app.take_in(vec![Effect::Error {
        msg: "Short".into(),
        file: None,
    }]);
    same(
        &last(&app),
        "
 READ   Short                         V",
    );
}

/// The reading view: every kind of block as the window tells them apart, each placeholder
/// naming what is embedded, the note embedded in place, a base as its table, a canvas as
/// its outline.
#[test]
fn the_reading_view_shows_every_kind_of_block() {
    let (_d, app) = app("blocks", FILES, 100, 30);
    same(
        &page_text(&app, "Sample.md", 60),
        "
Sample

Properties
  title  Sample
  tags   demo, tui

Heading one

Some bold, italic, gone, marked, code, x² and a link to
Missing, a site and #tag.[1]

Lists

• bullet
  ◦ nested
1. first
[ ] open task
[x] done task

│ a quote

▌ ▾ Callout title
▌ callout body

Name  │ Value
──────┼──────
alpha │ 1
beta  │ 22

────────────────────────────────────────────────────────────

╭─ rust ────────────────────────────────────────────────────
│ fn main() {}
╰───────────────────────────────────────────────────────────

                         ∑ᵢ₌₁ⁿ i

▢ diagram: mermaid flowchart (2 boxes, 1 arrow)

 Table
file name
─────────
Other
Inner
Plan
Sample
Welcome
Board
Library
Pic
Report
Song
data

▢ image: Pic.png
▢ PDF: Report.pdf
▢ audio: Song.mp3
┃ ▦ Board.canvas
┃ No cards on this canvas.
▦ Library.base › All
 All
file name
─────────
Other
Inner
Plan
Sample
Welcome
Board
Library
Pic
Report
Song
data
▢ file: data.zip
“Nowhere” could not be found.
┃ Other > Part
┃
┃ Part
┃
┃ Part text Sample

1. The footnote.",
    );
}

/// Narrow: nothing is wider than the column; long words are cut, tables made narrower.
#[test]
fn the_reading_view_fits_any_width() {
    let long = format!(
        "{}\n\n- {}\n| {} | b |\n| - | - |\n| c | d |\n```\n{}\n```\n# {}\n> [!note] {}\n",
        "word ".repeat(30),
        "x".repeat(70),
        "y".repeat(50),
        "z".repeat(45),
        "w ".repeat(30),
        "v".repeat(40)
    );
    let (_d, app) = app(
        "fit",
        &[("Long.md", &long), ("Sample.md", SAMPLE), ("Other.md", "x")],
        100,
        30,
    );
    for w in [12, 20, 33, 60] {
        for rel in ["Long.md", "Sample.md"] {
            let p = crate::read::page(&app.core.vault, std::path::Path::new(rel), w, app.theme);
            for l in &p.lines {
                assert!(l.width() <= w, "{} columns at {w}: {l:?}", l.width());
            }
        }
    }
    same(
        &page_text(&app, "Long.md", 20),
        "
Long

word word word word
word word word word
word word word word
word word word word
word word word word
word word word word
word word word word
word word

• xxxxxxxxxxxxxxxxxx
  xxxxxxxxxxxxxxxxxx
  xxxxxxxxxxxxxxxxxx
  xxxxxxxxxxxxxxxx
yyyyyyyyyyyyyyyy │ b
yyyyyyyyyyyyyyyy │
yyyyyyyyyyyyyyyy │
yy               │
─────────────────┼──
c                │ d
╭───────────────────
│ zzzzzzzzzzzzzzzzzz
│ zzzzzzzzzzzzzzzzzz
│ zzzzzzzzz
╰───────────────────

w w w w w w w w w w
w w w w w w w w w w
w w w w w w w w w w
▌ vvvvvvvvvvvvvvvvvv
▌ vvvvvvvvvvvvvvvvvv
▌ vvvv",
    );
}

/// Colours are the terminal's own; with `NO_COLOR` there are none, the attributes stay.
#[test]
fn no_color_means_no_colour() {
    use ratatui::style::{Color, Modifier};
    let (_d, mut app) = app("color", FILES, 80, 30);
    app.run(Command::Open {
        rel: "Sample.md".into(),
        new_tab: false,
    });
    let cells = |app: &App| {
        let mut t = Terminal::new(TestBackend::new(80, 30)).unwrap();
        t.draw(|f| crate::draw::draw(f, app)).unwrap();
        t.backend().buffer().content().to_vec()
    };
    assert!(
        cells(&app)
            .iter()
            .all(|c| c.fg == Color::Reset && c.bg == Color::Reset)
    );
    assert!(
        cells(&app)
            .iter()
            .any(|c| c.modifier.contains(Modifier::BOLD))
    );
    app.theme = Theme { color: true };
    let c = cells(&app);
    assert!(
        c.iter().any(|c| c.fg == Color::Cyan)
            && c.iter()
                .all(|c| !matches!(c.fg, Color::Rgb(..)) && !matches!(c.bg, Color::Rgb(..)))
    );
}

/// A document of a word processor is read in the terminal as the Markdown made from it:
/// headings, lists and tables as a note has them, a picture named. Embedded in a note, its
/// first lines.
#[test]
fn documents_are_read_in_the_terminal() {
    let dir = Dir::new("documents");
    std::fs::write(
        dir.vault().join("Letter.docx"),
        notes_core::content::docx::fixture::sample(),
    )
    .unwrap();
    std::fs::write(dir.vault().join("bad.docx"), "no document").unwrap();
    std::fs::write(dir.vault().join("Note.md"), "see\n\n![[Letter.docx]]\n").unwrap();
    let mut app = reopen(&dir, 80, 30);
    app.left = false;
    app.run(Command::Open {
        rel: "Letter.docx".into(),
        new_tab: false,
    });
    assert_eq!(app.core.ws.tab(), Tab::File("Letter.docx".into()));
    let s = screen(&app);
    assert!(
        s.contains("Letter.docx")
            && s.contains("DOCX · shown as text")
            && s.contains("Report")
            && s.contains("Fruit is good.")
            && s.contains("Pear"),
        "{s}"
    );
    assert!(
        s.lines()
            .any(|l| l.contains("Fruit") && l.contains('│') && l.contains("Count"))
            && s.contains("(picture: A red dot)"),
        "{s}"
    );
    assert!(
        !s.contains("cannot show")
            && !s.contains("could not be found")
            && !s.contains("**")
            && app.msg.is_none(),
        "{s}"
    );
    app.run(Command::Open {
        rel: "Note.md".into(),
        new_tab: false,
    });
    let s = screen(&app);
    assert!(
        s.contains("▤ Letter.docx") && s.contains("Report") && s.contains("Apple"),
        "{s}"
    );
    app.run(Command::Open {
        rel: "bad.docx".into(),
        new_tab: false,
    });
    assert!(screen(&app).contains("This document could not be read."));
    // a presentation is read the same way: its slides as an outline
    std::fs::write(
        dir.vault().join("Talk.pptx"),
        notes_core::content::pptx::fixture::sample(),
    )
    .unwrap();
    let mut app = reopen(&dir, 80, 30);
    app.left = false;
    app.run(Command::Open {
        rel: "Talk.pptx".into(),
        new_tab: false,
    });
    let s = screen(&app);
    assert!(
        s.contains("PPTX · shown as text")
            && s.contains("1. Fruit report")
            && s.contains("Autumn")
            && s.contains("2. Stock")
            && s.contains("three left"),
        "{s}"
    );
    assert!(
        s.contains("(picture: A red dot)") && s.contains("Mention the pears.") && app.msg.is_none(),
        "{s}"
    );
}

/// A workbook is read in the terminal: each of its sheets as a table under its name;
/// embedded in a note, its first sheet. A change of the file on disk is read again.
#[test]
fn workbooks_are_read_in_the_terminal() {
    let dir = Dir::new("workbooks");
    let book = notes_core::content::sheets::fixture::xlsx(&[
        (
            "Stock",
            &[&["Fruit", "Count"], &["Apple", "3"], &["Pear", "0.5"]],
        ),
        ("Notes", &[]),
        ("Third", &[&["only"]]),
    ]);
    std::fs::write(dir.vault().join("b.xlsx"), book).unwrap();
    std::fs::write(dir.vault().join("bad.xlsx"), "no workbook").unwrap();
    std::fs::write(dir.vault().join("Note.md"), "see\n\n![[b.xlsx]]\n").unwrap();
    let mut app = reopen(&dir, 80, 30);
    app.left = false;
    app.run(Command::Open {
        rel: "b.xlsx".into(),
        new_tab: false,
    });
    assert_eq!(app.core.ws.tab(), Tab::File("b.xlsx".into()));
    let s = screen(&app);
    assert!(
        s.contains("XLSX · 3 sheets")
            && s.contains("▤ Stock  2 rows")
            && s.contains("▤ Notes")
            && s.contains("This sheet is empty.")
            && s.contains("▤ Third"),
        "{s}"
    );
    assert!(
        s.lines()
            .any(|l| l.contains("Fruit") && l.contains('│') && l.contains("Count"))
            && s.lines().any(|l| l.contains("Pear") && l.contains("0.5"))
            && s.contains("only"),
        "{s}"
    );
    assert!(!s.contains("cannot show") && app.msg.is_none(), "{s}");
    // embedded: its first sheet, under its name
    app.run(Command::Open {
        rel: "Note.md".into(),
        new_tab: false,
    });
    let s = screen(&app);
    assert!(
        s.contains("▤ b.xlsx  Stock")
            && s.lines().any(|l| l.contains("Apple") && l.contains('│'))
            && !s.contains("only"),
        "{s}"
    );
    // the file changed on disk: its page is read again
    std::fs::write(
        dir.vault().join("b.xlsx"),
        notes_core::content::sheets::fixture::xlsx(&[("New", &[&["fresh"]])]),
    )
    .unwrap();
    app.take_in(vec![Effect::FileChanged("b.xlsx".into())]);
    app.run(Command::Open {
        rel: "b.xlsx".into(),
        new_tab: false,
    });
    let s = screen(&app);
    assert!(
        s.contains("XLSX · 1 sheets") && s.contains("fresh") && !s.contains("Apple"),
        "{s}"
    );
    app.run(Command::Open {
        rel: "bad.xlsx".into(),
        new_tab: false,
    });
    assert!(screen(&app).contains("This workbook could not be read."));
}

/// A text file that is no note is read in the terminal: JSON formatted, and as it is in the
/// file after `v`; CSV as a table; either embedded in a note under its name. A change of the
/// file on disk is read again.
#[test]
fn text_files_are_read_in_the_terminal() {
    let long = "line\n".repeat(crate::read::FILE_LINES + 3);
    let files = [
        ("Note.md", "see\n\n![[data.json]]\n\n![[t.csv]]\n"),
        ("data.json", "{\"name\":\"Ada\",\"n\":[1,2]}"),
        ("t.csv", "name;city\nAda;London\nBob;Paris\n"),
        ("c.yml", "key: 1 # why\n"),
        ("bin.txt", "\0\0\0\u{1}\u{2}"),
        ("long.txt", long.as_str()),
    ];
    let (d, mut app) = app("textfiles", &files, 80, 24);
    app.left = false;
    app.run(Command::Open {
        rel: "data.json".into(),
        new_tab: false,
    });
    assert_eq!(app.core.ws.tab(), Tab::File("data.json".into()));
    let s = screen(&app);
    assert!(
        s.contains("data.json")
            && s.contains("JSON · 7 lines · UTF-8")
            && s.contains("\"name\": \"Ada\",")
            && s.contains("v shows it as in the file"),
        "{s}"
    );
    assert!(!s.contains("cannot show") && app.msg.is_none(), "{s}");
    typ(&mut app, "v");
    let s = screen(&app);
    assert!(
        s.contains("{\"name\":\"Ada\",\"n\":[1,2]}")
            && s.contains("JSON · 1 lines")
            && s.contains("v shows it formatted"),
        "{s}"
    );
    typ(&mut app, "v");
    assert!(screen(&app).contains("JSON · 7 lines"));
    // a table, and its lines
    app.run(Command::Open {
        rel: "t.csv".into(),
        new_tab: false,
    });
    let s = screen(&app);
    assert!(
        s.contains("CSV · 2 rows") && s.contains("v shows it as in the file"),
        "{s}"
    );
    assert!(
        s.lines()
            .any(|l| l.contains("name") && l.contains('│') && l.contains("city"))
            && s.lines()
                .any(|l| l.contains("Ada") && l.contains('│') && l.contains("London")),
        "{s}"
    );
    typ(&mut app, "v");
    let s = screen(&app);
    assert!(
        s.contains("name;city")
            && s.contains("CSV · 3 lines")
            && s.contains("v shows it as a table"),
        "{s}"
    );
    // YAML has one view: nothing to switch to
    app.run(Command::Open {
        rel: "c.yml".into(),
        new_tab: false,
    });
    let s = screen(&app);
    assert!(
        s.contains("YAML · 1 lines · UTF-8")
            && s.contains("key: 1 # why")
            && !s.contains("v shows"),
        "{s}"
    );
    // embedded in a note, under their names
    app.run(Command::Open {
        rel: "Note.md".into(),
        new_tab: false,
    });
    let s = screen(&app);
    assert!(
        s.contains("▤ data.json")
            && s.contains("\"name\": \"Ada\",")
            && s.contains("▤ t.csv")
            && s.lines().any(|l| l.contains("Bob") && l.contains("Paris")),
        "{s}"
    );
    // the file changed on disk: its page is read again
    std::fs::write(d.vault().join("data.json"), "[true]").unwrap();
    app.take_in(vec![Effect::FileChanged("data.json".into())]);
    app.run(Command::Open {
        rel: "data.json".into(),
        new_tab: false,
    });
    let s = screen(&app);
    assert!(s.contains("true") && !s.contains("Ada"), "{s}");
    // a file that is no text says so, and one too long to list says what it leaves out
    app.run(Command::Open {
        rel: "bin.txt".into(),
        new_tab: false,
    });
    assert!(
        screen(&app).contains("This file is no text: it is not shown."),
        "{}",
        screen(&app)
    );
    app.run(Command::Open {
        rel: "long.txt".into(),
        new_tab: false,
    });
    typ(&mut app, "G");
    assert!(
        screen(&app).contains("3 more lines are not shown here."),
        "{}",
        screen(&app)
    );
}
