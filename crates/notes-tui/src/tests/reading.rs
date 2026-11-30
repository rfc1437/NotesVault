//! Where the links of the reading view lead by the file they stand in (the file card of a
//! canvas, a link to a section of a note embedded), and the find in a note whose rows are
//! wrapped: all with the keys, and with what they do to the files, the tabs and the place.
use super::*;
use crate::read::{Hit, Target};
use notes_core::command::Command;
use notes_core::workspace::Tab;
use ratatui::style::Modifier;
use std::path::{Path, PathBuf};

fn note(rel: &str) -> Tab {
    Tab::Note(rel.into())
}

/// The files and folders at the top of the vault.
fn top(d: &Dir) -> Vec<String> {
    let mut v: Vec<String> = fs::read_dir(d.vault()).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
    v.sort();
    v
}

/// `file` shown again, and the link `i` of its page moved to with `n`.
fn move_to(app: &mut App, file: &str, i: usize) -> Target {
    app.run(Command::Open { rel: file.into(), new_tab: false });
    for _ in 0..40 {
        if app.view().link == Some(i) {
            break;
        }
        typ(app, "n");
    }
    assert_eq!(app.view().link, Some(i));
    app.page().unwrap().links[i].target.clone()
}

/// The row of the page the line `line` of `text` is shown at, as far as the note scrolls.
fn row_of(app: &App, text: &str, line: &str) -> usize {
    let page = app.page().unwrap();
    let at = text.split('\n').position(|l| l == line).expect("the line");
    page.row_of(at).min(page.lines.len().saturating_sub(app.main_size().1))
}

const CARDS: &str = r##"{"nodes":[
{"id":"a","type":"file","x":0,"y":0,"width":200,"height":100,"file":"Road#map.md"},
{"id":"b","type":"file","x":0,"y":200,"width":200,"height":100,"file":"Sub/Plan.md","subpath":"#Steps"},
{"id":"c","type":"file","x":0,"y":400,"width":200,"height":100,"file":"Alias.md"},
{"id":"d","type":"file","x":0,"y":600,"width":200,"height":100,"file":"Pic.png"},
{"id":"e","type":"file","x":0,"y":800,"width":200,"height":100,"file":"data.zip"},
{"id":"f","type":"file","x":0,"y":1000,"width":200,"height":100,"file":"../Outside.md"},
{"id":"g","type":"file","x":0,"y":1200,"width":200,"height":100,"file":"Plan.md"}],"edges":[]}"##;

/// The file card of a canvas opens the file at the very path it names, as the window does
/// (`Command::Open`): a `#` in the name is part of it (no note `Road` is made for
/// `Road#map.md`), no alias and no other note of the name answers, its `#subpath` is shown
/// where it has one. A picture is its tab, what only another program opens is said to be
/// that, and nothing outside the vault is opened. In its tab and embedded in a note.
#[test]
fn a_file_card_opens_the_file_at_its_very_path() {
    let plan = format!("# Plan\n\n{}## Steps\n\nthe steps\n{}", "filler\n".repeat(40), "filler\n".repeat(40));
    let files = [
        ("Welcome.md", "![[Board.canvas]]\n"),
        ("Road#map.md", "the map"),
        ("Plan.md", "the plan at the top"),
        ("Sub/Plan.md", plan.as_str()),
        ("Keep.md", "---\naliases: [Alias]\n---\nkept"),
        ("Pic.png", "png"),
        ("data.zip", "zip"),
        ("Board.canvas", CARDS),
    ];
    let (d, mut app) = app("card-path", &files, 100, 30);
    fs::write(d.0.join("Outside.md"), "outside").unwrap();
    app.left = false;
    let before = top(&d);
    let open = |f: &str| Target::Open(PathBuf::from(f));
    app.run(Command::Open { rel: "Board.canvas".into(), new_tab: false });
    let targets: Vec<Target> = app.page().unwrap().links.iter().map(|l| l.target.clone()).collect();
    assert_eq!(targets, [open("Road#map.md"), Target::Section { rel: "Sub/Plan.md".into(), frag: "Steps".into() }, open("Alias.md"), open("Pic.png"), open("data.zip"), open("../Outside.md"), open("Plan.md")]);
    let s = screen(&app);
    assert!(s.contains("▤ Road#map.md") && s.contains("▤ Sub/Plan.md#Steps"), "{s}");

    // a `#` in the name of the file
    move_to(&mut app, "Board.canvas", 0);
    typ(&mut app, "<Enter>");
    assert_eq!(app.core.ws.tab(), note("Road#map.md"));
    assert!(screen(&app).contains("the map"));
    assert!(app.core.vault.note(Path::new("Road.md")).is_none() && !d.vault().join("Road.md").exists(), "no note was made");

    // the file in the folder (not the one of its name at the top), at the heading
    move_to(&mut app, "Board.canvas", 1);
    typ(&mut app, "<Enter>");
    assert_eq!(app.core.ws.tab(), note("Sub/Plan.md"));
    let row = row_of(&app, &plan, "## Steps");
    assert!(row > 30 && app.view().scroll == row, "{} {row}", app.view().scroll);
    assert!(screen(&app).contains("the steps"));
    move_to(&mut app, "Board.canvas", 6);
    typ(&mut app, "<Enter>");
    assert_eq!(app.core.ws.tab(), note("Plan.md"));
    assert!(screen(&app).contains("the plan at the top"));

    // a path no file has: the note of that alias is not meant, and no note is made
    move_to(&mut app, "Board.canvas", 2);
    typ(&mut app, "<Enter>");
    assert_ne!(app.core.ws.tab(), note("Keep.md"));
    assert!(!screen(&app).contains("kept"));

    // a picture is shown as one; a file for another program is not handed anywhere here
    move_to(&mut app, "Board.canvas", 3);
    typ(&mut app, "<Enter>");
    assert_eq!(app.core.ws.tab(), Tab::File("Pic.png".into()));
    move_to(&mut app, "Board.canvas", 4);
    typ(&mut app, "<Enter>");
    assert_eq!(app.core.ws.tab(), Tab::Canvas("Board.canvas".into()));
    let msg = app.msg.clone().expect("said");
    assert!(msg.error && msg.text.contains("data.zip") && msg.text.contains("another program"), "{}", msg.text);

    // nothing outside the vault
    move_to(&mut app, "Board.canvas", 5);
    typ(&mut app, "<Enter>");
    assert_eq!(app.core.ws.tab(), Tab::Canvas("Board.canvas".into()));
    let msg = app.msg.clone().expect("said");
    assert!(msg.error && msg.text.contains("../Outside.md") && msg.text.contains("not a file in the vault"), "{}", msg.text);
    assert!(app.core.ws.tabs.iter().all(|t| t.tab.file().is_none_or(|f| !f.ends_with("Outside.md"))));

    // the same card of the canvas embedded in a note (its first link is the canvas)
    assert_eq!(move_to(&mut app, "Welcome.md", 1), open("Road#map.md"));
    typ(&mut app, "<Enter>");
    assert_eq!(app.core.ws.tab(), note("Road#map.md"));
    assert_eq!(top(&d), before, "no file was made or removed");
    assert_eq!(fs::read_to_string(d.vault().join("Road#map.md")).unwrap(), "the map");
}

/// A link to a section of "this note" (`[[#Heading]]`, `[[#^block]]`) in a note embedded in
/// the one shown leads to that note, the very file embedded (another note of its name, a
/// `#` in its name), not to the heading of that name in the note the tab shows. In the
/// card of a canvas embedded it leads to the canvas. In the note's own tab it is as it was.
#[test]
fn a_link_to_a_section_of_an_embedded_note_leads_into_that_note() {
    let filler = "filler\n".repeat(40);
    let inner = format!("See [[#Details]] and [[#^blk]].\n\n{filler}# Details\n\nthe inner details\n\n{filler}a block of it ^blk\n\n{filler}");
    let map = format!("To the [[#Legend]].\n\n{filler}## Legend\n\nthe legend\n\n{filler}");
    let welcome = format!("# Details\n\nthe outer details\n\n![[Sub/Inner]]\n\n![[/Road%23map.md]]\n\n![[Board.canvas]]\n\n{filler}# Legend\n\nouter legend\n");
    let board = r##"{"nodes":[{"id":"t","type":"text","x":0,"y":0,"width":200,"height":100,"text":"card [[#Details]]"}],"edges":[]}"##;
    let files = [("Welcome.md", welcome.as_str()), ("Inner.md", "# Details\n\nthe wrong note\n"), ("Sub/Inner.md", inner.as_str()), ("Road#map.md", map.as_str()), ("Board.canvas", board)];
    let (d, mut app) = app("embed-section", &files, 100, 20);
    app.left = false;
    let before = top(&d);
    let section = |rel: &str, frag: &str| Target::Section { rel: rel.into(), frag: frag.into() };
    let wiki = |t: &str| Target::Wiki(t.to_string());
    let targets: Vec<Target> = app.page().unwrap().links.iter().map(|l| l.target.clone()).collect();
    assert_eq!(targets, [
        wiki("Sub/Inner"),
        section("Sub/Inner.md", "Details"),
        section("Sub/Inner.md", "^blk"),
        wiki("/Road%23map.md"),
        section("Road#map.md", "Legend"),
        wiki("Board.canvas"),
        section("Board.canvas", "Details"),
    ]);

    // the heading of the note embedded: that note, at its heading
    move_to(&mut app, "Welcome.md", 1);
    typ(&mut app, "<Enter>");
    assert_eq!(app.core.ws.tab(), note("Sub/Inner.md"));
    let row = row_of(&app, &inner, "# Details");
    assert!(row > 30 && app.view().scroll == row, "{} {row}", app.view().scroll);
    assert!(screen(&app).contains("the inner details"));
    // its block
    move_to(&mut app, "Welcome.md", 2);
    typ(&mut app, "<Enter>");
    assert_eq!(app.core.ws.tab(), note("Sub/Inner.md"));
    let row = row_of(&app, &inner, "a block of it ^blk");
    assert!(row > 70 && app.view().scroll == row, "{} {row}", app.view().scroll);
    // a `#` in the name of the note embedded
    move_to(&mut app, "Welcome.md", 4);
    typ(&mut app, "<Enter>");
    assert_eq!(app.core.ws.tab(), note("Road#map.md"));
    let row = row_of(&app, &map, "## Legend");
    assert!(row > 30 && app.view().scroll == row, "{} {row}", app.view().scroll);
    // in the card of a canvas embedded: the canvas (it has no headings)
    move_to(&mut app, "Welcome.md", 6);
    typ(&mut app, "<Enter>");
    assert_eq!(app.core.ws.tab(), Tab::Canvas("Board.canvas".into()));
    assert_eq!(app.page().unwrap().links[0].target, wiki("#Details"), "in its own tab the canvas is the file shown");

    // in the tab of the note itself the link is the note's own, as before
    assert_eq!(move_to(&mut app, "Sub/Inner.md", 0), wiki("#Details"));
    app.view_mut().scroll = 0;
    typ(&mut app, "<Enter>");
    assert_eq!(app.core.ws.tab(), note("Sub/Inner.md"));
    assert_eq!(app.view().scroll, row_of(&app, &inner, "# Details"));
    assert_eq!(top(&d), before, "no note was made");
}

/// What is marked of the match `h` in the rows of the page, one after the other.
fn marked(app: &App, h: &Hit) -> String {
    let page = app.page().unwrap();
    h.parts
        .iter()
        .map(|&(row, a, b)| {
            let text: String = page.lines[row].spans.iter().map(|s| s.content.as_ref()).collect();
            text[a..b].to_string()
        })
        .collect()
}

fn squeezed(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace()).collect::<String>().to_lowercase()
}

const WRAPS: &str = "# A heading long enough to be wrapped where the place is narrow, alpha beta in it

A paragraph that goes on for a while, so that it is wrapped somewhere, and alpha beta stands in the middle of it and Alpha  Beta with two blanks does not.

- an item that is long enough to be wrapped under its mark, where ALPHA BETA stands once more
  1. an item under it, long enough as well to be wrapped below, alpha beta

> a quote that is long enough to be wrapped behind its bar, alpha beta here too

Marked up: **al**pha *be*ta, `alpha` beta and [[Inner|alpha beta]] after words that fill the row up to here.

| name | what |
| --- | --- |
| alpha | beta |
| a cell | long enough to be wrapped in its column: alpha beta in the cell |

```text
a line of code that is cut where its place ends, not at a blank: alpha beta is in it once
```

![[Inner]]

alpha
beta

Ünïcode: 日本語のテキストは幅が広いので早く折り返される älpha βeta 日本語 wörter and 🙂 älpha βeta again.
";

/// The find looks in the text of the note as it is before it is wrapped: what a row ends in
/// the middle of is one match, however wide the place is, in a paragraph, a heading, a list
/// item, a quote, a cell of a table, a line of code and a note embedded; marked is the text
/// itself in each row (not the bars and indents before it). Nothing is found across two
/// lines of the note or two cells.
#[test]
fn the_find_counts_a_match_once_however_the_rows_are_wrapped() {
    let inner = "The note embedded has a line long enough to be wrapped behind its bar: alpha beta.\n";
    let (_d, mut app) = app("find-wrap", &[("Welcome.md", WRAPS), ("Inner.md", inner)], 120, 40);
    app.left = false;
    typ(&mut app, "/alpha beta");
    let mut split = 0;
    let mut widths = vec![];
    for w in (24..=150).rev() {
        app.size = (w, 40);
        let hits = app.find_hits();
        let width = app.main_size().0;
        // the heading, the paragraph, the two items, the quote, the three of the marked up
        // line, the cell, the code, the note embedded
        assert_eq!(hits.len(), 11, "{w} ({width}): {:?}\n{}", hits.iter().map(|h| marked(&app, h)).collect::<Vec<_>>(), screen(&app));
        for h in &hits {
            assert_eq!(squeezed(&marked(&app, h)), "alphabeta", "{w}: {h:?}");
            assert!(h.parts.windows(2).all(|p| p[0].0 < p[1].0) && h.row == h.parts[0].0, "{h:?}");
        }
        assert!(hits.windows(2).all(|p| (p[0].row, p[0].col) < (p[1].row, p[1].col)), "in the order of the rows");
        split += hits.iter().filter(|h| h.parts.len() > 1).count();
        widths.push(width);
    }
    widths.dedup();
    assert!(widths.len() > 40, "{widths:?}");
    assert!(split > 60, "the rows ended inside the matches: {split}");

    // letters of more than one byte, wide ones, and what is no match: ä is no a
    typ(&mut app, "<C-u>älpha βeta");
    for w in (24..=150).rev() {
        app.size = (w, 40);
        let hits = app.find_hits();
        assert_eq!(hits.len(), 2, "{w}");
        assert!(hits.iter().all(|h| squeezed(&marked(&app, h)) == "älphaβeta"), "{w}: {hits:?}");
    }
    typ(&mut app, "<C-u>日本語 wörter");
    for w in (24..=150).rev() {
        app.size = (w, 40);
        let hits = app.find_hits();
        assert_eq!(hits.iter().map(|h| squeezed(&marked(&app, h))).collect::<Vec<_>>(), ["日本語wörter"], "{w}");
    }
    // a word longer than the row, cut into rows
    typ(&mut app, "<C-u>折り返される");
    for w in (24..=40).rev() {
        app.size = (w, 40);
        assert_eq!(app.find_hits().iter().map(|h| marked(&app, h)).collect::<Vec<_>>(), ["折り返される"], "{w}");
    }
}

/// A word longer than the row (cut into rows) is found as the one it is, and so is one a
/// row ends inside of: marked in each of its rows, counted once, and Enter, ↓ and ↑ go from
/// match to match (not from row to row), scrolling to where the match starts.
#[test]
fn the_find_moves_from_match_to_match_over_wrapped_rows() {
    let word = "ab".repeat(40);
    let text = format!("{word}\n\n{}one two three four five six seven eight needle in the hay and more\n\n{}the needle in the hay at the end\n", "filler\n".repeat(30), "filler\n".repeat(30));
    let (_d, mut app) = app("find-move", &[("Welcome.md", &text)], 48, 14);
    app.left = false;
    let width = app.main_size().0;
    typ(&mut app, "/");
    typ(&mut app, &word);
    let hits = app.find_hits();
    assert_eq!(hits.len(), 1, "{}", screen(&app));
    assert!(word.len() > width && hits[0].parts.len() == word.len().div_ceil(width), "{width}: {hits:?}");
    assert_eq!(marked(&app, &hits[0]), word);
    assert!(screen(&app).contains("1 / 1"));

    typ(&mut app, "<C-u>needle in the hay");
    let hits = app.find_hits();
    assert_eq!(hits.len(), 2);
    assert_eq!(hits[0].parts.len(), 2, "the row ends inside the first: {}", screen(&app));
    assert!(screen(&app).contains("1 / 2") && app.view().scroll > 20, "scrolled to the first: {}", screen(&app));
    // both of its rows are in sight and marked as the match moved to; the other is not
    let b = buffer(&app);
    let page = app.page().unwrap();
    let scroll = app.view().scroll;
    let reversed = |b: &ratatui::buffer::Buffer, text: &str| {
        let (x, y) = find(b, text).unwrap_or_else(|| panic!("{text} on the screen"));
        (0..text.chars().count() as u16).all(|i| b[(x + i, y)].modifier.contains(Modifier::REVERSED))
    };
    for &(row, a, e) in &hits[0].parts {
        assert!((scroll..scroll + app.main_size().1).contains(&row));
        let text: String = page.lines[row].spans.iter().map(|s| s.content.as_ref()).collect();
        assert!(reversed(&b, text[a..e].trim()), "{}", &text[a..e]);
    }
    assert_eq!(squeezed(&marked(&app, &hits[0])), "needleinthehay");
    typ(&mut app, "<Enter>");
    assert!(screen(&app).contains("2 / 2") && app.view().scroll > scroll + 20, "{}", screen(&app));
    assert_eq!(app.find.as_ref().unwrap().at, 1);
    assert!(reversed(&buffer(&app), "needle in the hay"));
    typ(&mut app, "<Down>");
    assert!(screen(&app).contains("1 / 2") && app.view().scroll == scroll, "around to the first");
    typ(&mut app, "<Up>");
    assert!(screen(&app).contains("2 / 2"));
    typ(&mut app, "<Up>");
    assert!(screen(&app).contains("1 / 2") && app.view().scroll == scroll);
    // a wider place: the same matches, the first in one row
    app.size = (120, 14);
    let wide = app.find_hits();
    assert_eq!((wide.len(), wide[0].parts.len()), (2, 1));
}

/// The steps `f` takes in the find, its marks and the rows of tables (`read::work`).
fn steps(f: impl FnOnce()) -> usize {
    crate::read::work::take();
    f();
    crate::read::work::take()
}

/// Whether the cell (x, y) of the screen is marked.
fn reversed_at(b: &ratatui::buffer::Buffer, x: u16, y: u16) -> bool {
    b[(x, y)].modifier.contains(Modifier::REVERSED)
}

/// A paragraph of `n` letters a, one word cut into rows of 40 columns, and one of words
/// with blanks the rows end at, looked for "a" with the find, scrolled to the middle: the
/// steps of the find and of the screen drawn (the steps of the find, and those of the
/// matches up to the rows shown and the parts in them), the matches, the rows of the page.
fn long_find(n: usize) -> (usize, usize, usize, usize) {
    let text = format!("{}\n\n{}\n", "a".repeat(n), "ab ".repeat(n / 3));
    let (_d, mut app) = app("find-long", &[("Welcome.md", &text)], 40, 20);
    app.left = false;
    typ(&mut app, "/a");
    let rows = app.page().unwrap().lines.len();
    assert!(rows > n / 40, "{rows}");
    let find = steps(|| assert_eq!(app.find_hits().len(), n + n / 3));
    let scroll = rows / 2;
    app.view_mut().scroll = scroll;
    let mut b = None;
    let draw = steps(|| b = Some(buffer(&app)));
    let b = b.unwrap();
    // what is shown of the matches is marked: every a of the rows shown, nothing else
    let h = app.main_size().1;
    let mut shown = 0;
    for y in 0..b.area.height {
        let row: String = (0..b.area.width).map(|x| b[(x, y)].symbol()).collect();
        if row.contains("Find:") {
            continue;
        }
        for x in 0..b.area.width {
            let a = b[(x, y)].symbol() == "a";
            shown += a as usize;
            if a || row.trim_start().starts_with("ab") {
                assert_eq!(reversed_at(&b, x, y), a, "{x},{y}: {row}");
            }
        }
    }
    assert!(shown > h * 10, "{shown}");
    (find, draw, n + n / 3, rows)
}

/// The find in a paragraph of 100 000 letters looks at each segment of its rows once (not
/// once for each match), and the screen goes over the matches up to the rows shown and the
/// parts in them (not all of them for each row): the steps grow as the text does.
#[test]
fn the_find_in_a_long_text_takes_steps_as_many_as_its_rows_and_matches() {
    let (find, draw, hits, rows) = long_find(100_000);
    assert!(find <= hits + rows, "{find} for {hits} matches in {rows} rows");
    assert!(draw <= find + hits + rows, "{draw}");
    let (find2, draw2, hits2, _) = long_find(200_000);
    assert_eq!(hits2, 2 * hits);
    assert!(find2 <= 2 * find + 10 && draw2 <= 2 * draw + 10, "linear: {find} {find2}, {draw} {draw2}");
}

const PQ: &str = "pq pq pq pq pq pq pq pq pq pq";

/// A table of two cells, both with the match `PQ` wrapped over rows, the right one starting
/// a row lower, and a cell of `n` words below it: tall, in a narrow column.
fn table(n: usize) -> String {
    format!("intro\n\n| left | right |\n| --- | --- |\n| {PQ} {} | w w w w w w {PQ} |\n| {} | end |\n", "w ".repeat(20), "w ".repeat(n))
}

/// The rows of a table are made with the segments of each of its cells gone over once, not
/// once for each row: a tall cell takes steps as many as its segments.
#[test]
fn a_tall_cell_of_a_table_takes_steps_as_many_as_its_segments() {
    let mut counts = vec![];
    for n in [3000, 6000] {
        let (_d, mut app) = app("tall-cell", &[("Welcome.md", &table(n))], 30, 14);
        app.left = false;
        app.size = (31, 14);
        let build = steps(|| {
            app.page();
        });
        let page = app.page().unwrap();
        let segs: usize = page.texts.iter().map(|t| t.segs.len()).sum();
        assert!(page.lines.len() > n / 8, "tall: {}", page.lines.len());
        assert!(build <= segs, "{build} steps for {segs} segments");
        counts.push(build);
    }
    assert!(counts[1] <= 2 * counts[0] + 10, "{counts:?}");
}

/// The marks of a match that starts above the rows shown, in a cell of a table beside one
/// that starts lower: what is shown of both is marked on the screen, and nothing else.
#[test]
fn a_match_that_starts_above_the_rows_shown_is_marked_in_them() {
    let (_d, mut app) = app("find-cells", &[("Welcome.md", &table(400))], 30, 14);
    app.left = false;
    typ(&mut app, "/");
    typ(&mut app, PQ);
    let hits = app.find_hits();
    assert_eq!(hits.len(), 2, "{}", screen(&app));
    let (l, r) = (&hits[0], &hits[1]);
    assert!(l.parts.len() > 2 && r.parts.len() > 2 && l.row < r.row && r.row <= l.last_row(), "interleaved: {hits:?}");
    let scroll = l.row + 1;
    app.view_mut().scroll = scroll;
    let b = buffer(&app);
    // the p and q of the parts in the rows shown, of both matches
    let page = app.page().unwrap();
    let h = app.main_size().1;
    let expect: usize = hits
        .iter()
        .flat_map(|h| &h.parts)
        .filter(|p| (scroll..scroll + h).contains(&p.0))
        .map(|&(row, a, e)| {
            let text: String = page.lines[row].spans.iter().map(|s| s.content.as_ref()).collect();
            text[a..e].chars().filter(|c| !c.is_whitespace()).count()
        })
        .sum();
    let mut marked = 0;
    let mut top = false;
    for y in 0..b.area.height {
        let row: String = (0..b.area.width).map(|x| b[(x, y)].symbol()).collect();
        if !row.contains('│') || row.contains("Find:") {
            continue;
        }
        for x in 0..b.area.width {
            let s = b[(x, y)].symbol();
            let pq = s == "p" || s == "q";
            assert!(!reversed_at(&b, x, y) || pq || s == " ", "{x},{y}: {row}");
            assert!(!pq || reversed_at(&b, x, y), "{x},{y}: {row}");
            marked += pq as usize;
        }
        // (the first row shown has the rest of the match that starts above it)
        top |= marked > 0 && !top && hits[0].parts.iter().any(|p| p.0 == scroll);
    }
    assert!(top && marked > 0 && marked == expect, "{marked} of {expect}\n{}", screen(&app));
}
