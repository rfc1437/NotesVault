//! What the screen shows: the layout at each size, the tree, the tab strip, the status bar,
//! and the reading view of a note with every kind of block and every placeholder.
use super::*;
use notes_core::command::Command;
use notes_core::vault::Effect;
use notes_core::workspace::Tab;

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
    ("Other.md", "# Other\n\nIntro\n\n## Part\n\nPart text [[Sample]]\n"),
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
    let p = crate::read::page(&app.core.vault, std::path::Path::new(rel), w, app.theme, None);
    p.lines.iter().map(|l| l.spans.iter().map(|s| s.content.as_ref()).collect::<String>().trim_end().to_string()).collect::<Vec<_>>().join("\n")
}

/// The screen against what it should show; on a difference both are printed whole.
#[track_caller]
pub fn same(got: &str, want: &str) {
    let want = want.strip_prefix('\n').unwrap_or(want).trim_end_matches('\n');
    let got = got.trim_end_matches('\n');
    assert!(got == want, "the screen shows:\n{got}\n---- instead of:\n{want}\n----");
}

const SMALL: &[(&str, &str)] = &[("Welcome.md", "Hello [[Plan]].\n"), ("Projects/Plan.md", "# Plan\n\n## Steps\n\nSee [[Welcome]] and **this**.\n"), ("Board.canvas", "{\"nodes\":[],\"edges\":[]}"), ("Pic.png", "png")];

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
 ▤ Files  / ★           │ Plan                                             │ ← Backlinks  → # ≡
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
 Welcome                                        │ ← Backlinks  → # ≡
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
        app.run(Command::Open { rel: f.into(), new_tab: true });
    }
    app.run(Command::SetText { rel: "Other.md".into(), text: "changed".into() });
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
        (Tab::Web("https://example.org/a".into()), "▢ Web page", "https://example.org/a"),
    ] {
        app.run(Command::Show { tab, new_tab: false });
        let s = screen(&app);
        assert!(s.contains(kind) && s.contains(name) && s.contains("The terminal cannot show this yet."), "{s}");
    }
    app.run(Command::NewTab);
    assert!(screen(&app).contains("Open a note from the file tree"));
    // a canvas and a base it shows (as an outline, as a table)
    app.run(Command::Show { tab: Tab::Canvas("Board.canvas".into()), new_tab: false });
    assert!(screen(&app).contains("Outline of a canvas"), "{}", screen(&app));
    app.run(Command::Show { tab: Tab::Base("Library.base".into()), new_tab: false });
    assert!(screen(&app).contains("file name") && !screen(&app).contains("cannot show"), "{}", screen(&app));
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
    app.take_in(vec![Effect::Error { msg: "It went wrong".into(), file: Some("Welcome.md".into()) }]);
    same(
        &last(&app),
        "
 READ   It went wrong                              1 backlinks  2 words  16 characters  V",
    );
    // the save that failed went through
    app.take_in(vec![Effect::Written("Welcome.md".into())]);
    assert!(last(&app).contains("? keys"));
    // another one stays until it is dismissed
    app.take_in(vec![Effect::Error { msg: "Another".into(), file: None }]);
    app.tick(std::time::Instant::now() + std::time::Duration::from_secs(60));
    assert!(last(&app).contains("Another"));
    typ(&mut app, "<Esc>");
    assert!(last(&app).contains("? keys"));
    // a narrow bar keeps the message and the vault, not the counts
    app.size = (40, 6);
    app.take_in(vec![Effect::Error { msg: "Short".into(), file: None }]);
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
    let long = format!("{}\n\n- {}\n| {} | b |\n| - | - |\n| c | d |\n```\n{}\n```\n# {}\n> [!note] {}\n", "word ".repeat(30), "x".repeat(70), "y".repeat(50), "z".repeat(45), "w ".repeat(30), "v".repeat(40));
    let (_d, app) = app("fit", &[("Long.md", &long), ("Sample.md", SAMPLE), ("Other.md", "x")], 100, 30);
    for w in [12, 20, 33, 60] {
        for rel in ["Long.md", "Sample.md"] {
            let p = crate::read::page(&app.core.vault, std::path::Path::new(rel), w, app.theme, None);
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
    app.run(Command::Open { rel: "Sample.md".into(), new_tab: false });
    let cells = |app: &App| {
        let mut t = Terminal::new(TestBackend::new(80, 30)).unwrap();
        t.draw(|f| crate::draw::draw(f, app)).unwrap();
        t.backend().buffer().content().to_vec()
    };
    assert!(cells(&app).iter().all(|c| c.fg == Color::Reset && c.bg == Color::Reset));
    assert!(cells(&app).iter().any(|c| c.modifier.contains(Modifier::BOLD)));
    app.theme = Theme { color: true };
    let c = cells(&app);
    assert!(c.iter().any(|c| c.fg == Color::Cyan) && c.iter().all(|c| !matches!(c.fg, Color::Rgb(..)) && !matches!(c.bg, Color::Rgb(..))));
}
