//! The rows a text of the reading view is wrapped to, as they are drawn: a character as it
//! is seen (an emoji of several joined, a letter with its accent) is whole in one row, one
//! style and one mark, a row is as wide as it is drawn, a link starts on the row it is drawn
//! in however many there are (in steps as many as the characters), and the find goes on
//! from the match that is marked. All with the keys, read from the screen.
use super::*;
use notes_core::command::Command;
use notes_core::workspace::Tab;
use ratatui::buffer::Cell;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier};

/// Where the rows of the note are drawn.
fn place(app: &App) -> Rect {
    let c = crate::draw::column(app, app.areas().expect("a screen").main);
    Rect {
        height: app.main_size().1 as u16,
        ..c
    }
}

/// What is drawn in the rows of the note, row by row: the column (of the note's place) and
/// the cell of each that is no blank. A sign two columns wide is one cell, a blank after it.
fn signs(app: &App) -> Vec<Vec<(u16, Cell)>> {
    let (b, p) = (buffer(app), place(app));
    (p.y..p.bottom())
        .map(|y| {
            (p.x..p.right())
                .filter(|x| b[(*x, y)].symbol() != " ")
                .map(|x| (x - p.x, b[(x, y)].clone()))
                .collect()
        })
        .collect()
}

/// The rows between the empty ones: the title, then each block of the note.
fn blocks(rows: &[Vec<(u16, Cell)>]) -> Vec<Vec<Vec<(u16, Cell)>>> {
    rows.split(|r| r.is_empty())
        .filter(|g| !g.is_empty())
        .map(|g| g.to_vec())
        .collect()
}

fn reversed(c: &Cell) -> bool {
    c.modifier.contains(Modifier::REVERSED)
}

/// Marked as found (with colours: the match moved to is reversed, the others yellow).
fn found(c: &Cell) -> bool {
    reversed(c) || c.bg == Color::Yellow
}

// ---------- the find goes on from the match that is marked ----------

/// A note of these lines, each far from the next (not on one screen with it).
fn far(lines: &[&str]) -> String {
    lines
        .iter()
        .map(|l| format!("{l}\n\n{}", "filler\n\n".repeat(12)))
        .collect()
}

/// What the find shows: its count, and the row of the note the match moved to is marked in
/// (none where it is not in sight).
fn moved_to(app: &App) -> (String, Option<String>) {
    let s = screen(app);
    let count = s
        .lines()
        .find(|l| l.contains("Find:"))
        .map(|l| l.rsplit("  ").next().unwrap_or("").trim().to_string())
        .expect("the find");
    let p = place(app);
    let b = buffer(app);
    let row = (p.y..p.bottom())
        .find(|y| (p.x..p.right()).any(|x| reversed(&b[(x, *y)])))
        .map(|y| {
            (p.x..p.right())
                .map(|x| b[(x, y)].symbol())
                .collect::<String>()
                .trim()
                .to_string()
        });
    (count, row)
}

/// The find at its last match of five, each far from the others.
fn at_the_fifth(name: &str) -> (Dir, App) {
    let (d, mut app) = app(
        name,
        &[(
            "Welcome.md",
            &far(&["hit one", "hit two", "hit three", "hit four", "hit five"]),
        )],
        60,
        16,
    );
    // (with colours the match moved to is told from the others: it alone is reversed)
    app.theme = Theme { color: true };
    app.left = false;
    typ(&mut app, "/hit<Down><Down><Down><Down>");
    assert_eq!(
        moved_to(&app),
        ("5 / 5".to_string(), Some("hit five".to_string())),
        "{}",
        screen(&app)
    );
    assert_eq!(app.find.as_ref().unwrap().at, 4);
    (d, app)
}

/// Fewer matches than when the find was moved (the note was changed by another program):
/// the last one is counted and marked as the one moved to, and the next and the one before
/// are gone to from it, around the ends, each scrolled into sight; not from a match that is
/// no more. The same after nothing was found for a while, and where more are found.
#[test]
fn the_find_goes_on_from_the_match_that_is_marked() {
    let two = far(&["hit first", "hit second"]);
    let three = far(&["hit first", "hit second", "hit third"]);
    let four = far(&["hit first", "hit second", "hit third", "hit fourth"]);

    // the next one of the last: around to the first (not the second again)
    let (d, mut app) = at_the_fifth("find-fewer-next");
    outside(&mut app, &d, "Welcome.md", &two);
    assert_eq!(moved_to(&app).0, "2 / 2", "{}", screen(&app));
    typ(&mut app, "<Down>");
    assert_eq!(
        moved_to(&app),
        ("1 / 2".to_string(), Some("hit first".to_string())),
        "{}",
        screen(&app)
    );
    typ(&mut app, "<Down>");
    assert_eq!(
        moved_to(&app),
        ("2 / 2".to_string(), Some("hit second".to_string())),
        "{}",
        screen(&app)
    );
    typ(&mut app, "<Enter>");
    assert_eq!(
        moved_to(&app),
        ("1 / 2".to_string(), Some("hit first".to_string()))
    );
    drop((app, d));

    // the one before the last
    let (d, mut app) = at_the_fifth("find-fewer-prev");
    outside(&mut app, &d, "Welcome.md", &three);
    assert_eq!(moved_to(&app).0, "3 / 3");
    typ(&mut app, "<Up>");
    assert_eq!(
        moved_to(&app),
        ("2 / 3".to_string(), Some("hit second".to_string())),
        "{}",
        screen(&app)
    );
    typ(&mut app, "<Up><Up>");
    assert_eq!(
        moved_to(&app),
        ("3 / 3".to_string(), Some("hit third".to_string())),
        "around: {}",
        screen(&app)
    );
    // (the match marked is the one the keys went to: nothing of before is left)
    assert_eq!(app.find.as_ref().unwrap().at, 2);
    drop((app, d));

    // nothing found, keys that go nowhere, then found again: from the one marked, both ways
    for (name, key, count, row) in [
        ("find-again-next", "<Down>", "1 / 4", "hit first"),
        ("find-again-prev", "<Up>", "3 / 4", "hit third"),
    ] {
        let (d, mut app) = at_the_fifth(name);
        outside(
            &mut app,
            &d,
            "Welcome.md",
            &far(&["nothing here", "nor here"]),
        );
        assert_eq!(
            moved_to(&app),
            ("No matches.".to_string(), None),
            "{}",
            screen(&app)
        );
        typ(&mut app, "<Down><Up><Enter>");
        assert_eq!(moved_to(&app), ("No matches.".to_string(), None));
        outside(&mut app, &d, "Welcome.md", &four);
        assert_eq!(moved_to(&app).0, "4 / 4", "{}", screen(&app));
        // (it is where the note is scrolled to or not: the key brings what it goes to in sight)
        typ(&mut app, key);
        assert_eq!(
            moved_to(&app),
            (count.to_string(), Some(row.to_string())),
            "{name}: {}",
            screen(&app)
        );
    }

    // a match that is still there stays the one moved to: fewer, and more
    let (d, mut app) = at_the_fifth("find-fewer-kept");
    typ(&mut app, "<Up><Up><Up>");
    assert_eq!(
        moved_to(&app),
        ("2 / 5".to_string(), Some("hit two".to_string()))
    );
    outside(&mut app, &d, "Welcome.md", &three);
    assert_eq!(moved_to(&app).0, "2 / 3");
    typ(&mut app, "<Down>");
    assert_eq!(
        moved_to(&app),
        ("3 / 3".to_string(), Some("hit third".to_string()))
    );
    outside(
        &mut app,
        &d,
        "Welcome.md",
        &far(&["hit one", "hit two", "hit three", "hit four", "hit five"]),
    );
    assert_eq!(moved_to(&app).0, "3 / 5");
    typ(&mut app, "<Down>");
    assert_eq!(
        moved_to(&app),
        ("4 / 5".to_string(), Some("hit four".to_string()))
    );
}

// ---------- links: where they start, in steps as many as the characters ----------

/// The steps `f` takes to wrap texts to rows (`read::work`: a character told from the
/// next, a character put in its row, a link looked up).
fn laid(f: impl FnOnce()) -> usize {
    crate::read::work::take_laid();
    f();
    crate::read::work::take_laid()
}

/// A paragraph of `n` links and a cell of a table of `n` more are wrapped to rows in steps
/// as many as their characters: no link is looked for among those before it (that took
/// about 100 000 comparisons for 200 links and 400 000 for 400), and no character is told
/// from the next more often than a paragraph (twice) or a cell (four times: its width, its
/// rows, each row fitted to its column) is gone over. Twice the links, twice the steps.
#[test]
fn many_links_are_laid_out_in_steps_as_many_as_their_characters() {
    let mut counts = vec![];
    for n in [200, 400, 800] {
        let links = vec!["[[Welcome|there]]"; n].join(" ");
        // (a link of a cell has no name of its own: a bar ends the cell)
        let text = format!(
            "{links}\n\n| links | more |\n| --- | --- |\n| {} | end |\n",
            vec!["[[Welcome]]"; n].join(" ")
        );
        let (_d, mut app) = app("links-laid", &[("Welcome.md", &text)], 100, 22);
        app.left = false;
        // (another width: the page is made here, not before)
        app.size = (101, 22);
        let mut page = None;
        let steps = laid(|| page = app.page());
        let page = page.unwrap();
        assert_eq!(page.links.len(), 2 * n);
        assert!(page.lines.len() > n / 8, "wrapped: {}", page.lines.len());
        let shown: usize = page.texts.iter().map(|t| t.text.chars().count()).sum();
        assert!(shown >= n * ("there".len() + "Welcome".len()));
        assert!(steps >= shown, "counted: {steps} for {shown}");
        assert!(
            steps <= 4 * shown + 2 * n + 100,
            "{steps} steps for {shown} characters and {} links",
            2 * n
        );
        counts.push(steps);
    }
    assert!(
        counts[1] <= 2 * counts[0] + 100 && counts[2] <= 2 * counts[1] + 100,
        "{counts:?}"
    );
}

/// The links of a long paragraph and of the cells of a table, their names of two words (a
/// row may end between them, or inside the first where it is longer than its column), some
/// with nothing between them: each starts on the row the first word of its name is drawn
/// in, at every width; moved to (`n`), its name and nothing else is shown selected, in all
/// of its rows, and Enter leads where it names: to its note, or to its address.
#[test]
fn every_link_starts_on_the_row_it_is_drawn_in_and_leads_where_it_names() {
    use crate::read::Target;
    const N: usize = 48;
    const ALL: usize = N + 12;
    let name = |i: usize| (format!("L{i:03}q"), format!("x{i:03}"));
    let both = |i: usize| format!("{} {}", name(i).0, name(i).1);
    // in the paragraph a link to a note under another name; in the table (where a bar ends
    // the cell) one to a note of that very name on the left, a web link on the right
    let target = |i: usize| match i {
        i if i < N => Target::Wiki(format!("T{i:03}")),
        i if i % 2 == 0 => Target::Wiki(both(i)),
        i => Target::Url(format!("https://example.org/{i}")),
    };
    let link = |i: usize| match target(i) {
        Target::Wiki(t) if i < N => format!("[[{t}|{}]]", both(i)),
        Target::Url(u) => format!("[{}]({u})", both(i)),
        _ => format!("[[{}]]", both(i)),
    };
    // every third right after the one before, the others after words
    let para: String = (0..N)
        .map(|i| {
            if i % 3 == 2 {
                link(i)
            } else {
                format!(" some words {}", link(i))
            }
        })
        .collect();
    let cells: String = (N..ALL)
        .step_by(2)
        .map(|i| {
            format!(
                "| the cell with {} in it | and {} |\n",
                link(i),
                link(i + 1)
            )
        })
        .collect();
    let text = format!(
        "{}\n\n| left | right |\n| --- | --- |\n{cells}",
        para.trim()
    );
    let mut files: Vec<(String, String)> = (0..ALL)
        .filter_map(|i| {
            if let Target::Wiki(t) = target(i) {
                Some((format!("{t}.md"), format!("the note {i}\n")))
            } else {
                None
            }
        })
        .collect();
    files.push(("Welcome.md".to_string(), text));
    let files: Vec<(&str, &str)> = files
        .iter()
        .map(|(f, t)| (f.as_str(), t.as_str()))
        .collect();
    let (_d, mut app) = app("links-rows", &files, 80, 20);
    app.left = false;
    app.run(Command::Open {
        rel: "Welcome.md".into(),
        new_tab: false,
    });
    let mut split = 0;
    for w in [30, 33, 38, 47, 60, 80, 120] {
        app.resize(w, 20);
        (app.view_mut().link, app.view_mut().scroll) = (None, 0);
        let page = app.page().unwrap();
        assert_eq!(page.links.len(), ALL, "{w}:\n{}", screen(&app));
        // the row each name starts in, read from the rows as they are (not from the links)
        let rows: Vec<String> = page
            .lines
            .iter()
            .map(|l| l.spans.iter().map(|s| s.content.as_ref()).collect())
            .collect();
        for (i, l) in page.links.iter().enumerate() {
            let at: Vec<usize> = rows
                .iter()
                .enumerate()
                .filter(|(_, r)| r.contains(&name(i).0))
                .map(|(k, _)| k)
                .collect();
            assert_eq!(at, [l.row], "{w}: the link {i}");
            assert_eq!(l.target, target(i));
        }
        // moved to with the key and followed: some of the paragraph, all of the table
        for i in (0..N).step_by(5).chain(N..ALL) {
            app.view_mut().link = i.checked_sub(1);
            typ(&mut app, "n");
            assert_eq!(app.view().link, Some(i), "{w}");
            let page = app.page().unwrap();
            let (row, h) = (page.links[i].row, app.main_size().1);
            assert!(
                (app.view().scroll..app.view().scroll + h).contains(&row),
                "{w}: the link {i} in sight"
            );
            // (the row it starts on is brought in sight, not the one its name goes on in:
            // both are looked at)
            let scroll = row
                .saturating_sub(1)
                .min(page.lines.len().saturating_sub(h));
            app.view_mut().scroll = scroll;
            let rows = signs(&app);
            let marked: Vec<(usize, String)> = rows
                .iter()
                .enumerate()
                .filter(|(_, r)| r.iter().any(|(_, c)| reversed(c)))
                .map(|(y, r)| {
                    (
                        y,
                        r.iter()
                            .filter(|(_, c)| reversed(c))
                            .map(|(_, c)| c.symbol())
                            .collect(),
                    )
                })
                .collect();
            let (first, second) = name(i);
            assert_eq!(
                marked.iter().map(|m| m.1.as_str()).collect::<String>(),
                format!("{first}{second}"),
                "{w}: the link {i} selected\n{}",
                screen(&app)
            );
            assert_eq!(
                marked[0].0 + scroll,
                row,
                "{w}: the link {i} where it starts\n{}",
                screen(&app)
            );
            split += (marked.len() > 1) as usize;
            // (underlined as a link in all of its rows, the blank inside its name too where
            // a row shows it)
            let (b, p) = (buffer(&app), place(&app));
            for (y, _) in &marked {
                assert!(
                    (p.x..p.right())
                        .map(|x| &b[(x, p.y + *y as u16)])
                        .filter(|c| reversed(c))
                        .all(|c| c.modifier.contains(Modifier::UNDERLINED)),
                    "{w}: {i}"
                );
            }
            typ(&mut app, "<Enter>");
            match target(i) {
                Target::Wiki(t) => assert_eq!(
                    app.core.ws.tab(),
                    Tab::Note(format!("{t}.md").into()),
                    "{w}: the link {i} followed"
                ),
                Target::Url(u) => assert!(
                    app.msg.as_ref().is_some_and(|m| m.text.ends_with(&u))
                        && app.core.ws.tab() == Tab::Note("Welcome.md".into()),
                    "{w}: {:?}",
                    app.msg
                ),
                t => panic!("{t:?}"),
            }
            app.run(Command::Open {
                rel: "Welcome.md".into(),
                new_tab: false,
            });
        }
    }
    assert!(split > 20, "names over two rows: {split}");
}

// ---------- characters as they are seen: whole in a row, a style, a mark ----------

/// Characters as they are seen, most of more than one `char`, and the columns the screen
/// gives each: a letter, a letter with its accent, a wide one, four people joined to a
/// family, a flag of two letters, a hand with its skin, a halfwidth letter with its sound
/// mark (three columns, as this ratatui places the two: the rows are made for what it
/// places, or it would cut them), a syllable of three parts, a heart shown as an emoji.
const SIGNS: [(&str, u16); 10] = [
    ("a", 1),
    ("e\u{301}", 1),
    ("日", 2),
    ("👩\u{200d}👩\u{200d}👧\u{200d}👦", 2),
    ("🇩🇪", 2),
    ("👍🏽", 2),
    ("ｶﾞ", 3),
    ("\u{1112}\u{1161}\u{11ab}", 2),
    ("\u{2764}\u{fe0f}", 2),
    ("Z", 1),
];
const FAMILY: &str = SIGNS[3].0;

/// `n` of the signs, one kind after the other from the `from`th.
fn run(from: usize, n: usize) -> Vec<&'static str> {
    (from..from + n).map(|i| SIGNS[i % SIGNS.len()].0).collect()
}

/// The columns of a sign of the note of the signs: one of `SIGNS`, or of the others in it
/// (two people joined, a wide letter, the hand with what is joined to it: two columns).
fn cols(sign: &str) -> u16 {
    SIGNS.iter().find(|s| s.0 == sign).map_or(
        if ["👩\u{200d}👧", "本", "👍🏽\u{200d}"].contains(&sign) {
            2
        } else {
            1
        },
        |s| s.1,
    )
}

/// The words of the second paragraph: of one to four signs each.
fn words() -> Vec<Vec<&'static str>> {
    (0..40).map(|i| run(i * 3, 1 + i % 4)).collect()
}

/// A note of the signs: a word of 70 of them (longer than a row: cut), a paragraph of
/// words of them (wrapped at blanks), one where a sign is written over two styles (its
/// first `char` bold or italic, the rest plain), a line of code of 50 (cut), and a table
/// with them in both of its cells.
fn signs_note() -> String {
    let para: Vec<String> = words().iter().map(|w| w.concat()).collect();
    format!(
        "{}\n\n{}\n\n**👩**\u{200d}👧 *e*\u{301}x **日**本 [[Welcome|🇩🇪👍🏽]]\u{200d}\n\n```text\n{}\n```\n\n| left | right |\n| --- | --- |\n| {} | {} |\n",
        run(0, 70).concat(),
        para.join(" "),
        run(3, 50).concat(),
        run(1, 45).concat(),
        words()[20..]
            .iter()
            .map(|w| w.concat())
            .collect::<Vec<_>>()
            .join(" ")
    )
}

/// The symbols of the cells, one after the other.
fn seen(row: &[(u16, Cell)]) -> Vec<&str> {
    row.iter().map(|(_, c)| c.symbol()).collect()
}

/// The columns of `row` up to the end of its last sign.
fn wide(row: &[(u16, Cell)]) -> u16 {
    row.last().map_or(0, |(x, c)| x + cols(c.symbol()))
}

/// The note of the signs as it is drawn `w` columns wide: every sign is one cell, whole
/// and in its order, nothing left out and nothing cut; each cell stands where the widths of
/// those before it put it; no row is wider than its place, and none ends where the next
/// sign (of a word cut) or the next word had room. Returns the cells of the signs (not of
/// the frames) in the order they are read.
fn check_signs(app: &mut App, w: u16) -> Vec<Cell> {
    app.resize(w, 70);
    let room = place(app).width;
    assert_eq!(room as usize, app.main_size().0);
    let rows = signs(app);
    let blocks = blocks(&rows);
    assert_eq!(blocks.len(), 6, "{w}:\n{}", screen(app));
    assert_eq!(seen(&blocks[0][0]).concat(), "Welcome");
    let mut all = vec![];
    let at = |rows: &[Vec<(u16, Cell)>]| {
        rows.iter()
            .flatten()
            .map(|(_, c)| c.clone())
            .collect::<Vec<_>>()
    };
    // every cell after the first of a row: as far right as the one before it is wide, and
    // one more where a blank is between them
    let placed = |row: &[(u16, Cell)], blanks: bool| {
        for p in row.windows(2) {
            let gap = p[1].0 - p[0].0 - cols(p[0].1.symbol());
            assert!(
                gap == 0 || (blanks && gap == 1),
                "{w}: {:?} at {}, {:?} at {}",
                p[0].1.symbol(),
                p[0].0,
                p[1].1.symbol(),
                p[1].0
            );
        }
        assert!(
            wide(row) <= room,
            "{w}: a row of {} columns in {room}",
            wide(row)
        );
    };

    // the long word: cut where the next sign has no room
    let word = &blocks[1];
    assert_eq!(
        word.iter().flat_map(|r| seen(r)).collect::<Vec<_>>(),
        run(0, 70),
        "{w}:\n{}",
        screen(app)
    );
    for (k, row) in word.iter().enumerate() {
        placed(row, false);
        assert_eq!(row[0].0, 0);
        if let Some(next) = word.get(k + 1) {
            assert!(
                wide(row) + cols(next[0].1.symbol()) > room,
                "{w}: the row {k} ends early\n{}",
                screen(app)
            );
        }
    }
    all.extend(at(word));

    // the words: a row ends at a blank, where the next word has no room
    let para = &blocks[2];
    assert_eq!(
        para.iter().flat_map(|r| seen(r)).collect::<Vec<_>>(),
        words().concat(),
        "{w}:\n{}",
        screen(app)
    );
    let mut next_word = 0;
    for (k, row) in para.iter().enumerate() {
        placed(row, true);
        // (the words of this row: a blank before each but the first)
        let n = 1 + row
            .windows(2)
            .filter(|p| p[1].0 - p[0].0 > cols(p[0].1.symbol()))
            .count();
        assert_eq!(
            seen(row),
            words()[next_word..next_word + n].concat(),
            "{w}: whole words in the row {k}"
        );
        next_word += n;
        if k + 1 < para.len() {
            let more: u16 = words()[next_word].iter().map(|s| cols(s)).sum();
            assert!(
                wide(row) + 1 + more > room,
                "{w}: the row {k} ends early\n{}",
                screen(app)
            );
        }
    }
    all.extend(at(para));

    // a sign over two styles: one cell, in the style it starts in; a link ends before what
    // is joined to its last sign
    let styled = at(&blocks[3]);
    assert_eq!(
        styled.iter().map(Cell::symbol).collect::<Vec<_>>(),
        [
            "👩\u{200d}👧",
            "e\u{301}",
            "x",
            "日",
            "本",
            "🇩🇪",
            "👍🏽\u{200d}"
        ],
        "{w}:\n{}",
        screen(app)
    );
    let has = |i: usize, m: Modifier| styled[i].modifier.contains(m);
    assert!(
        has(0, Modifier::BOLD)
            && has(1, Modifier::ITALIC)
            && !has(2, Modifier::ITALIC)
            && has(3, Modifier::BOLD)
            && !has(4, Modifier::BOLD),
        "{w}"
    );
    assert!(
        !has(4, Modifier::UNDERLINED)
            && has(5, Modifier::UNDERLINED)
            && has(6, Modifier::UNDERLINED),
        "{w}"
    );
    blocks[3].iter().for_each(|r| placed(r, true));

    // the line of code, in its frame: cut where the next sign has no room
    let code = &blocks[4];
    let inner: Vec<&[(u16, Cell)]> = code[1..code.len() - 1].iter().map(|r| &r[1..]).collect();
    assert!(
        code[1..code.len() - 1]
            .iter()
            .all(|r| r[0].1.symbol() == "│"),
        "{w}:\n{}",
        screen(app)
    );
    assert_eq!(
        inner.iter().flat_map(|r| seen(r)).collect::<Vec<_>>(),
        run(3, 50),
        "{w}:\n{}",
        screen(app)
    );
    for (k, row) in inner.iter().enumerate() {
        placed(row, false);
        assert_eq!(row[0].0, 2);
        if let Some(next) = inner.get(k + 1) {
            assert!(
                wide(row) + cols(next[0].1.symbol()) > room,
                "{w}: the row {k} of the code ends early\n{}",
                screen(app)
            );
        }
    }
    all.extend(inner.iter().flat_map(|r| r.iter().map(|(_, c)| c.clone())));

    // the table: its bar in the same column of every row, the signs of each cell whole
    let table = &blocks[5];
    assert!(
        seen(&table[1]).iter().all(|s| ["─", "┼"].contains(s)),
        "{w}:\n{}",
        screen(app)
    );
    let bar = table[0]
        .iter()
        .find(|(_, c)| c.symbol() == "│")
        .expect("the bar")
        .0;
    let (mut left, mut right) = (vec![], vec![]);
    for row in &table[2..] {
        let i = row
            .iter()
            .position(|(x, c)| *x == bar && c.symbol() == "│")
            .unwrap_or_else(|| panic!("{w}: the bar at {bar}\n{}", screen(app)));
        assert!(
            row[..i]
                .last()
                .is_none_or(|(x, c)| x + cols(c.symbol()) < bar),
            "{w}: the left cell ends before the bar"
        );
        placed(&row[..i], false);
        placed(&row[i + 1..], true);
        left.extend(row[..i].iter().map(|(_, c)| c.clone()));
        right.extend(row[i + 1..].iter().map(|(_, c)| c.clone()));
    }
    assert_eq!(
        left.iter().map(Cell::symbol).collect::<Vec<_>>(),
        run(1, 45),
        "{w}:\n{}",
        screen(app)
    );
    assert_eq!(
        right.iter().map(Cell::symbol).collect::<Vec<_>>(),
        words()[20..].concat(),
        "{w}:\n{}",
        screen(app)
    );
    // (as they are read, and as the find goes: the left cell, then the right one, where
    // both start in one row)
    all.extend(left);
    all.extend(right);
    all
}

/// The word of the audit: 59 letters, a family of four joined, a letter. At every width the
/// family is one sign of the screen, in the row it has room in.
#[test]
fn a_family_joined_is_never_cut_by_the_end_of_a_row() {
    let body = format!("{}{FAMILY}Z", "a".repeat(59));
    let (_d, mut app) = app("wrap-family", &[("Welcome.md", &body)], 65, 22);
    app.left = false;
    for w in 30..=100 {
        app.resize(w, 22);
        let room = place(&app).width;
        let rows = blocks(&signs(&app)).remove(1);
        assert_eq!(
            rows.iter().flat_map(|r| seen(r)).collect::<String>(),
            body,
            "{w}:\n{}",
            screen(&app)
        );
        let family: Vec<&(u16, Cell)> = rows
            .iter()
            .flatten()
            .filter(|(_, c)| c.symbol() == FAMILY)
            .collect();
        assert!(
            family.len() == 1 && family[0].0 + 2 <= room,
            "{w}: {family:?}"
        );
        // every row is full, but where the family (two columns) is next and one is left
        for (k, row) in rows.iter().enumerate().take(rows.len() - 1) {
            let next = cols(rows[k + 1][0].1.symbol());
            assert!(
                wide(row) <= room && wide(row) + next > room,
                "{w}: {} of {room}\n{}",
                wide(row),
                screen(&app)
            );
        }
    }
}

/// A paragraph, a line of code and the cells of a table of signs of several `char`s, at
/// every width: each sign whole in one cell of the screen, in its order, where the widths
/// of those before it put it, every row as full as it can be.
#[test]
fn a_row_ends_between_characters_as_they_are_seen() {
    let (_d, mut app) = app("wrap-signs", &[("Welcome.md", &signs_note())], 80, 70);
    app.left = false;
    let mut rooms = vec![];
    for w in 30..=110 {
        check_signs(&mut app, w);
        rooms.push(place(&app).width);
    }
    rooms.dedup();
    assert!(rooms.len() > 50, "{rooms:?}");
}

/// What is found inside a sign of several `char`s (one of the family, the second letter of
/// the flag, the skin of the hand) marks the sign whole, in its cell: the rows stay as they
/// are, every match is counted, and the keys go from sign to sign in the order they are
/// read; two matches in one sign are one mark. A word found over the rows it is cut into
/// is marked in all of them.
#[test]
fn what_is_found_inside_a_character_marks_it_whole() {
    let (_d, mut app) = app("find-signs", &[("Welcome.md", &signs_note())], 80, 70);
    app.theme = Theme { color: true };
    app.left = false;
    for (query, sign) in [("👧", FAMILY), ("🇪", "🇩🇪"), ("🏽", "👍🏽")] {
        typ(&mut app, "/<C-u>");
        typ(&mut app, query);
        for w in (30..=110).step_by(3) {
            let cells = check_signs(&mut app, w);
            let n = cells.iter().filter(|c| c.symbol() == sign).count();
            assert!(n > 20, "{n}");
            for c in &cells {
                assert_eq!(
                    found(c),
                    c.symbol() == sign,
                    "{w}: {:?}\n{}",
                    c.symbol(),
                    screen(&app)
                );
            }
            // (and one in the paragraph of the styles: the two people joined, the flag and
            // the hand of the link)
            let hits = app.find_hits().len();
            assert_eq!(hits, n + 1, "{w}");
            // the match moved to, by its place among the cells of the sign as they are read
            let current = |app: &mut App| {
                let of: Vec<bool> = check_signs(app, w)
                    .iter()
                    .filter(|c| c.symbol() == sign)
                    .map(reversed)
                    .collect();
                assert_eq!(
                    of.iter().filter(|r| **r).count(),
                    1,
                    "{w}: one is moved to: {of:?}"
                );
                of.iter().position(|r| *r).unwrap()
            };
            typ(&mut app, "<C-u>");
            typ(&mut app, query);
            let first = current(&mut app);
            assert_eq!(first, 0, "{w}: the first of the page");
            assert!(screen(&app).contains(&format!("1 / {hits}")), "{w}");
            typ(&mut app, "<Down><Down>");
            assert_eq!(current(&mut app), 2, "{w}");
            assert!(screen(&app).contains(&format!("3 / {hits}")), "{w}");
            typ(&mut app, "<Up>");
            assert_eq!(current(&mut app), 1, "{w}");
        }
        typ(&mut app, "<Esc>");
    }
    // two matches in one sign (the family has two women): it is marked once, and as the
    // match moved to while either of them is
    typ(&mut app, "/<C-u>👩");
    for w in [30, 47, 80] {
        let n = check_signs(&mut app, w)
            .iter()
            .filter(|c| c.symbol() == FAMILY)
            .count();
        let hits = app.find_hits().len();
        assert_eq!(hits, 2 * n + 1, "{w}");
        typ(&mut app, "<C-u>👩");
        for (at, family) in [(1, 0), (2, 0), (3, 1), (4, 1), (5, 2)] {
            let cells = check_signs(&mut app, w);
            assert!(
                cells.iter().all(|c| found(c) == (c.symbol() == FAMILY)),
                "{w}"
            );
            let of: Vec<bool> = cells
                .iter()
                .filter(|c| c.symbol() == FAMILY)
                .map(reversed)
                .collect();
            assert_eq!(
                of.iter()
                    .enumerate()
                    .filter(|(_, r)| **r)
                    .map(|(i, _)| i)
                    .collect::<Vec<_>>(),
                [family],
                "{w}: at the match {at}"
            );
            assert!(
                screen(&app).contains(&format!("{at} / {hits}")),
                "{w}: {at}\n{}",
                screen(&app)
            );
            typ(&mut app, "<Down>");
        }
    }
    typ(&mut app, "<Esc>");
    // the word of 70 signs: one match, marked in every row it is cut into
    typ(&mut app, "/");
    typ(&mut app, &run(0, 70).concat());
    for w in (30..=110).step_by(7) {
        let cells = check_signs(&mut app, w);
        assert_eq!(app.find_hits().len(), 1, "{w}");
        assert!(app.find_hits()[0].parts.len() > 1, "{w}: over rows");
        assert!(
            cells[..70].iter().all(reversed) && !cells[70..].iter().any(found),
            "{w}:\n{}",
            screen(&app)
        );
    }
}

/// The key of a property longer than its column is cut before the sign that has no room,
/// not inside it: the family that fits is whole, the value starts where every value does.
#[test]
fn a_key_too_long_is_cut_before_a_character_not_inside_it() {
    let key = format!("日本語のテキス{FAMILY}Z{FAMILY}");
    let text = format!("---\n{key}: long\nk: short\n---\n\ntext\n");
    let (_d, mut app) = app("fit-signs", &[("Welcome.md", &text)], 60, 20);
    app.left = false;
    let rows = signs(&app);
    let row = rows
        .iter()
        .find(|r| r.iter().any(|(_, c)| c.symbol() == "日"))
        .unwrap_or_else(|| panic!("the key\n{}", screen(&app)));
    // sixteen columns of the key: seven wide letters and the family; the letter after it
    // has no room, and nothing after that is shown
    assert_eq!(
        seen(row).concat(),
        format!("日本語のテキス{FAMILY}long"),
        "{}",
        screen(&app)
    );
    let value = |r: &[(u16, Cell)], v: &str| {
        r.iter()
            .find(|(_, c)| c.symbol() == &v[..1])
            .map(|(x, _)| *x)
    };
    let short = rows
        .iter()
        .find(|r| seen(r).concat() == "kshort")
        .expect("the short key");
    assert_eq!(value(row, "long"), Some(2 + 16 + 2));
    assert_eq!(value(short, "short"), Some(2 + 16 + 2));
}

/// A column is as wide as its cells are drawn, and a key as its signs: a halfwidth letter
/// with its sound mark is three columns where it is placed (two by the widths of its
/// `char`s, and by those of the text as a whole), and nothing of it is wrapped or cut.
#[test]
fn a_column_is_as_wide_as_its_cells_are_drawn() {
    let three = "ｶﾞ".repeat(3);
    let text = format!("---\n{three}: v\n---\n\n| {three} | x |\n| --- | --- |\n| a | y |\n");
    let (_d, mut app) = app("cols-signs", &[("Welcome.md", &text)], 60, 20);
    app.left = false;
    let rows = signs(&app);
    let at = |text: &str| {
        rows.iter()
            .find(|r| seen(r).concat() == text)
            .unwrap_or_else(|| panic!("{text}\n{}", screen(&app)))
    };
    // the key whole, its value after it
    let key = at(&format!("{three}v"));
    assert_eq!(
        key.iter().map(|(x, _)| *x).collect::<Vec<_>>(),
        [2, 5, 8, 2 + 9 + 2],
        "{}",
        screen(&app)
    );
    // the cell in one row, the bar after its nine columns in every row
    let head = at(&format!("{three}│x"));
    assert_eq!(
        head.iter().map(|(x, _)| *x).collect::<Vec<_>>(),
        [0, 3, 6, 10, 12],
        "{}",
        screen(&app)
    );
    assert_eq!(
        at("a│y").iter().map(|(x, _)| *x).collect::<Vec<_>>(),
        [0, 10, 12]
    );
}

#[test]
fn embedded_base_clips_long_cells_at_a_whole_glyph() {
    let family = "👩‍👩‍👧‍👦";
    let before = "x".repeat(27);
    let file = format!("{before}{family}after.md");
    let (_d, mut app) = app(
        "base-cut-glyph",
        &[
            ("Welcome.md", "![[Shelf.base]]"),
            (
                "Shelf.base",
                "views:\n  - type: table\n    order: [file.name]\n",
            ),
            (&file, "book"),
        ],
        90,
        24,
    );
    app.left = false;
    app.run(Command::Open {
        rel: "Welcome.md".into(),
        new_tab: false,
    });
    let s = screen(&app);
    assert!(
        s.lines()
            .any(|row| row.contains(&format!("{before}{family}")) && row.trim_end().ends_with('…')),
        "{s}"
    );
}
