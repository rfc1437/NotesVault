//! A base's tab as its view changes under it: rows that go and come while the tab is shown
//! (the selection and what is in sight stay on what there is), the rows and the line that
//! counts them at any size, views that read the clock (made again when the day or the second
//! is another one, and only they; not while they are out of sight), and what a move in a long
//! view reads of it.
use super::effects::changed_outside;
use super::*;
use crate::base::{CELLS, MAKES};
use notes_core::clock::TEST_NOW;
use notes_core::command::Command;
use notes_core::workspace::Tab;
use ratatui::style::Modifier;
use std::rc::Rc;
use std::time::{Duration, Instant};

fn name(i: usize) -> String {
    format!("N{i:04}")
}

/// `n` notes `N0001`… in `Items`, each in one of three groups, due on a day of December.
fn items(n: usize) -> Vec<(String, String)> {
    (1..=n).map(|i| (format!("Items/{}.md", name(i)), format!("---\ntags: [item]\ngroup: g{}\ndue: 2026-12-{:02}\nsize: {i}\n---\n", (i - 1) * 3 / n, (i - 1) % 28 + 1))).collect()
}

const LIST: &str = "filters:\n  and:\n    - file.hasTag(\"item\")\nviews:\n  - type: table\n    name: All\n    order: [file.name, size]\n    sort:\n      - property: file.name\n        direction: ASC\n  - type: table\n    name: Groups\n    groupBy: group\n    order: [file.name, size]\n    sort:\n      - property: file.name\n        direction: ASC\n    summaries:\n      size: Sum\n";

/// The app on `n` items and the base `List.base`, shown in its tab, `w`×`h`, without the
/// sidebar; another program's changes are reported by the test (`outside`).
fn listed(test: &str, n: usize, base: &str, w: u16, h: u16) -> (Dir, App) {
    let mut files = items(n);
    files.push(("List.base".into(), base.into()));
    let files: Vec<(&str, &str)> = files.iter().map(|(f, t)| (f.as_str(), t.as_str())).collect();
    let (d, mut app) = app(test, &files, w, h);
    app.left = false;
    fs::create_dir_all(d.0.join("idle")).unwrap();
    *app.core.vault.watch_mut() = Some(notes_core::watch::Watch::new(&d.0.join("idle"), || {}).unwrap());
    app.run(Command::Open { rel: "List.base".into(), new_tab: false });
    (d, app)
}

/// The row shown selected on the screen (its first cell), if one is.
fn selected(app: &App) -> Option<String> {
    let b = buffer(app);
    (0..b.area.height).find_map(|y| {
        let row: String = (0..b.area.width).filter(|x| b[(*x, y)].modifier.contains(Modifier::REVERSED)).map(|x| b[(x, y)].symbol()).collect();
        row.split_whitespace().next().filter(|w| w.starts_with('N')).map(str::to_string)
    })
}

/// The items `from..=to` are taken away by another program (or written again).
fn remove(d: &Dir, app: &mut App, from: usize, to: usize) {
    for i in from..=to {
        fs::remove_file(d.vault().join(format!("Items/{}.md", name(i)))).unwrap();
        changed_outside(app, &format!("Items/{}.md", name(i)));
    }
}

fn open_tab(app: &App) -> Tab {
    app.core.ws.tab()
}

/// Finding 10. Another program takes rows away while the last one is selected: without a
/// key the selection is on the last row left, in sight, with no empty line where rows
/// were; Enter opens that row's note. With no row left the view says so and Enter opens
/// nothing; rows that come back are selected from the first.
#[test]
fn a_view_that_lost_rows_keeps_its_selection_on_a_row() {
    let (d, mut app) = listed("base-shrink", 30, LIST, 60, 14);
    typ(&mut app, "G");
    assert_eq!(selected(&app).as_deref(), Some("N0030"));
    remove(&d, &mut app, 4, 30);
    let s = screen(&app);
    assert!(s.contains("3 results") && s.contains("N0001") && !s.contains("row "), "all three rows are in sight: {s}");
    assert_eq!(selected(&app).as_deref(), Some("N0003"), "{s}");
    typ(&mut app, "<Enter>");
    assert_eq!(open_tab(&app), Tab::Note("Items/N0003.md".into()), "Enter opens the row shown selected");
    typ(&mut app, "H");
    assert_eq!(open_tab(&app), Tab::Base("List.base".into()));
    // no row left
    remove(&d, &mut app, 1, 3);
    let s = screen(&app);
    assert!(s.contains("No results") && s.contains("0 results") && selected(&app).is_none(), "{s}");
    typ(&mut app, "jG<Enter>");
    assert_eq!(open_tab(&app), Tab::Base("List.base".into()), "nothing to open");
    assert_eq!(app.msg.as_ref().map(|m| m.text.as_str()), Some("No results"));
    // rows again: the first is selected, not the place of a selection long gone
    for (f, t) in items(30) {
        fs::write(d.vault().join(&f), t).unwrap();
        changed_outside(&mut app, &f);
    }
    assert_eq!(selected(&app).as_deref(), Some("N0001"), "{}", screen(&app));
}

/// Finding 10, in a grouped view with summaries: the last group goes with the row selected
/// in it. The selection is on the last row of the group before, its summary under it; the
/// first row of a group is shown with the label of its group.
#[test]
fn a_grouped_view_that_lost_rows_shows_the_group_of_its_selection() {
    let (d, mut app) = listed("base-shrink-groups", 30, LIST, 60, 12);
    typ(&mut app, ">G");
    let s = screen(&app);
    assert_eq!(selected(&app).as_deref(), Some("N0030"));
    assert!(s.lines().any(|l| l.trim_end().ends_with("│ 255")), "the sum of the last group is under its last row: {s}");
    // the groups g1 and g2 go (the items 11 to 30)
    remove(&d, &mut app, 11, 30);
    let s = screen(&app);
    assert_eq!(selected(&app).as_deref(), Some("N0010"), "{s}");
    assert!(s.contains("10 results") && s.lines().any(|l| l.trim_end().ends_with("│ 55")) && !s.contains("▾ g2"), "{s}");
    typ(&mut app, "<Enter>");
    assert_eq!(open_tab(&app), Tab::Note("Items/N0010.md".into()));
    typ(&mut app, "Hgg");
    let s = screen(&app);
    assert!(s.contains("▾ g0  10") && selected(&app).as_deref() == Some("N0001"), "the first row with the label of its group: {s}");
    // a view of the file that is gone (the base written with a third view, shown, then
    // without it): the last one left is shown, and the one before it is the first
    fs::write(d.vault().join("List.base"), format!("{LIST}  - type: table\n    name: Third\n    order: [file.name]\n")).unwrap();
    changed_outside(&mut app, "List.base");
    typ(&mut app, ">");
    assert_eq!((app.base_view().unwrap().view, screen(&app).contains("▾ g0")), (2, false));
    fs::write(d.vault().join("List.base"), LIST).unwrap();
    changed_outside(&mut app, "List.base");
    let s = screen(&app);
    assert!(s.contains("▾ g0  10") && !s.contains("Third") && selected(&app).is_some(), "{s}");
    typ(&mut app, "<<>");
    let s = screen(&app);
    assert!(app.base_view().unwrap().view == 0 && !s.contains("▾ g0") && s.contains("N0001"), "{s}");
}

/// Finding 11. The rows end above the line that counts them: `G` and the pages select a row
/// that is in sight, at any size, also one too short for the headings; a terminal made
/// smaller keeps the row selected in sight without a key.
#[test]
fn the_row_selected_is_in_sight_above_the_line_that_counts_the_rows() {
    let (_d, mut app) = listed("base-footer", 30, LIST, 60, 14);
    typ(&mut app, "G");
    let s = screen(&app);
    assert_eq!(selected(&app).as_deref(), Some("N0030"), "{s}");
    let last = s.lines().rfind(|l| !l.trim().is_empty()).unwrap();
    let rows: Vec<&str> = s.lines().collect();
    let at = rows.iter().position(|l| l.contains("30 results")).expect("the line that counts the rows");
    assert!(rows[at].contains("row 30") && rows[at - 1].contains("N0030"), "the last row is right above it: {s}");
    assert!(last.contains("30 results") || rows[at + 1..].iter().all(|l| !l.contains("N00")), "{s}");
    // a page is the rows in sight: the row a page down selects is the last of the next page
    typ(&mut app, "gg");
    let body = s.lines().filter(|l| l.trim_start().starts_with("N00")).count();
    typ(&mut app, "<C-f>");
    assert_eq!(selected(&app), Some(name(1 + body)), "{}", screen(&app));
    let s = screen(&app);
    assert!(s.contains(&name(2)) && !s.contains(&name(1)), "the view moved by one row: {s}");
    // any size: every move leaves the selection in sight
    for (w, h) in [(60, 14), (40, 9), (30, 7), (30, 6), (60, 6)] {
        app.resize(w, h);
        for keys in ["G", "gg", "<C-f>", "<C-d>", "j", "<C-b>", "G", "k", "<C-u>", "<C-f><C-f>", "G"] {
            typ(&mut app, keys);
            let sel = app.base_view().unwrap().sel;
            assert_eq!(selected(&app), Some(name(sel + 1)), "{w}×{h} after {keys}:\n{}", screen(&app));
        }
        assert_eq!(app.base_view().unwrap().sel, 29, "{w}×{h}");
    }
    // made shorter while the last row is selected: it stays in sight
    app.resize(60, 20);
    typ(&mut app, "ggG");
    for h in [12, 8, 7, 6] {
        app.resize(60, h);
        assert_eq!(selected(&app).as_deref(), Some("N0030"), "60×{h}:\n{}", screen(&app));
    }
    // and made narrow: the columns that fit, the same row
    app.resize(30, 8);
    assert_eq!(selected(&app).as_deref(), Some("N0030"), "{}", screen(&app));
    // (the app draws nothing in fewer rows than these; the rule for any number of them)
    use crate::views::base_split;
    assert_eq!([base_split(0, 3), base_split(1, 3), base_split(2, 3), base_split(3, 3), base_split(5, 3), base_split(9, 3)], [(0, 0, false), (0, 1, false), (0, 1, true), (1, 1, true), (3, 1, true), (3, 5, true)]);
}

fn clock(at: &str) {
    TEST_NOW.with(|n| *n.borrow_mut() = Some(at.parse().unwrap()));
}

const TIMED: &str = "filters:\n  and:\n    - file.hasTag(\"item\")\nformulas:\n  day: \"today()\"\n  at: \"now()\"\n  ss: 'now().format(\"ss\")'\nviews:\n  - type: table\n    name: Due\n    filters:\n      and:\n        - due <= today()\n    order: [file.name, due, formula.day]\n  - type: table\n    name: Clock\n    order: [file.name, formula.at, formula.ss]\n  - type: table\n    name: Late\n    filters:\n      and:\n        - now().second >= 30\n    order: [file.name]\n  - type: table\n    name: Plain\n    order: [file.name, due]\n";

/// A turn of the loop with nothing typed and nothing changed in the vault: whether it has
/// anything drawn.
fn idle(app: &mut App) -> bool {
    app.dirty = false;
    app.tick(Instant::now());
    app.dirty
}

/// How long until the loop wakes of itself.
fn wakes_in(app: &App) -> Option<Duration> {
    app.deadline().map(|t| t.saturating_duration_since(Instant::now()))
}

/// Finding 12. A view that asks for today is made again when the day is another one, with
/// no key and no change of the vault: the loop is asked to wake at midnight, and the turn
/// after it draws the view of the new day. Within the day it is not made again. One that
/// reads no clock never, and the loop is not woken for it.
#[test]
fn a_view_of_today_is_made_again_at_midnight_and_a_plain_one_never() {
    clock("2026-12-02T23:59:30[UTC]");
    let (_d, mut app) = listed("base-clock", 6, TIMED, 70, 16);
    let s = screen(&app);
    assert!(s.contains("2 results") && s.contains("Dec 2, 2026") && s.contains("N0002") && !s.contains("N0003"), "what is due by the 2nd: {s}");
    // the same day: nothing to draw, the view is not made again; the loop wakes at midnight
    let made = app.base_made().unwrap();
    clock("2026-12-02T23:59:50[UTC]");
    assert!(!idle(&mut app));
    assert!(Rc::ptr_eq(&made, &app.base_made().unwrap()));
    let due = wakes_in(&app).expect("a view of today wakes the loop");
    assert!(due > Duration::from_secs(8) && due <= Duration::from_secs(10), "at midnight: {due:?}");
    clock("2026-12-02T10:00:00[UTC]");
    let due = wakes_in(&app).unwrap();
    assert!(due > Duration::from_secs(3590) && due <= Duration::from_secs(3600), "and looks once an hour until then: {due:?}");
    // the next day; the loop that comes to wait only after midnight went by waits no more
    clock("2026-12-03T00:00:00[UTC]");
    assert!(wakes_in(&app).unwrap() < Duration::from_millis(10));
    assert!(idle(&mut app), "the turn after midnight draws");
    let s = screen(&app);
    assert!(s.contains("3 results") && s.contains("Dec 3, 2026") && s.contains("N0003"), "{s}");
    assert!(!idle(&mut app), "once");
    // a redraw alone shows the day it is (no turn of the loop between)
    clock("2026-12-04T08:00:00[UTC]");
    assert!(screen(&app).contains("4 results"));

    // no clock read: made once, however late it gets, and the loop sleeps
    typ(&mut app, ">>>");
    let s = screen(&app);
    assert!(s.contains(" Plain") && s.contains("6 results"), "{s}");
    let made = app.base_made().unwrap();
    clock("2027-01-01T00:00:00[UTC]");
    app.wake_at = None;
    assert!(!idle(&mut app));
    assert!(app.deadline().is_none(), "nothing wakes the loop for a view that reads no clock");
    screen(&app);
    assert!(Rc::ptr_eq(&made, &app.base_made().unwrap()));
    TEST_NOW.with(|n| *n.borrow_mut() = None);
}

/// Finding 12, the time: a view that asks for `now()` is made again each second, within one
/// minute as well: its cells (the seconds shown) and its rows (a filter on the second) are
/// the ones of the second it is, after a turn of the loop as after a redraw. Redrawn within
/// the second it is not made again. One that took long to make is not made again before it
/// rested as long: what it showed stays until then, and the loop does not spin on it.
#[test]
fn a_view_of_the_time_is_made_again_each_second() {
    clock("2026-12-04T08:00:00[UTC]");
    let (_d, mut app) = listed("base-clock-seconds", 6, TIMED, 70, 16);
    typ(&mut app, ">");
    let s = screen(&app);
    assert!(s.contains("Dec 4, 2026 08:00") && s.contains("│ 00"), "{s}");
    let made = app.base_made().unwrap();
    clock("2026-12-04T08:00:00.6[UTC]");
    assert!(!idle(&mut app), "the same second");
    let due = wakes_in(&app).unwrap();
    assert!(due > Duration::from_millis(300) && due <= Duration::from_millis(400), "the next second: {due:?}");
    screen(&app);
    assert!(Rc::ptr_eq(&made, &app.base_made().unwrap()), "a redraw within the second makes nothing");
    // the next second went by before the loop came to wait: it does not wait for the one after
    clock("2026-12-04T08:00:01[UTC]");
    assert!(wakes_in(&app).unwrap() < Duration::from_millis(10));
    assert!(idle(&mut app));
    let s = screen(&app);
    assert!(s.contains("Dec 4, 2026 08:00") && s.contains("│ 01"), "{s}");
    clock("2026-12-04T08:00:17[UTC]");
    assert!(screen(&app).contains("│ 17"), "a redraw alone shows the second it is");
    // the rows a filter on the second lets through, within the minute
    typ(&mut app, ">");
    let s = screen(&app);
    assert!(s.contains("0 results") && s.contains("No results"), "{s}");
    clock("2026-12-04T08:00:30[UTC]");
    assert!(idle(&mut app));
    let s = screen(&app);
    assert!(s.contains("6 results") && s.contains("N0006"), "{s}");
    // made slowly: it rests as long as it took
    notes_core::clock::TEST_COST.set(Some(Duration::from_secs(2)));
    clock("2026-12-04T08:00:31[UTC]");
    screen(&app);
    notes_core::clock::TEST_COST.set(None);
    let made = app.base_made().unwrap();
    clock("2026-12-04T08:00:32[UTC]");
    MAKES.set(0);
    let due = wakes_in(&app).unwrap();
    assert!(due > Duration::from_millis(1900) && due <= Duration::from_secs(2), "not at once: {due:?}");
    assert!(!idle(&mut app));
    let s = screen(&app);
    assert!(s.contains("6 results") && Rc::ptr_eq(&made, &app.base_made().unwrap()) && MAKES.get() == 0, "{s}");
    TEST_NOW.with(|n| *n.borrow_mut() = None);
}

/// Finding 12, embedded: a note that shows a base asking for today is drawn again at
/// midnight like the base's own tab (they are made the same way, `base::make`), one asking
/// for the time each second; a note that shows none, or one that reads no clock, wakes
/// nothing. Under a sidebar (a narrow terminal) the note is not made again and wakes
/// nothing; in sight again it shows the second it is.
#[test]
fn a_note_with_an_embedded_view_of_today_is_drawn_again_at_midnight() {
    clock("2026-12-02T23:59:59[UTC]");
    let (d, mut app) = listed("base-clock-embed", 6, TIMED, 70, 30);
    for (f, t) in [("Today.md", "![[List.base]]\n"), ("Plain.md", "![[List.base#Plain]]\n"), ("Clock.md", "![[List.base#Clock]]\n")] {
        fs::write(d.vault().join(f), t).unwrap();
        changed_outside(&mut app, f);
    }
    app.run(Command::Open { rel: "Today.md".into(), new_tab: false });
    let s = screen(&app);
    assert!(s.contains("Dec 2, 2026") && s.contains("N0002") && !s.contains("N0003"), "{s}");
    let due = wakes_in(&app).expect("woken at midnight");
    assert!(due <= Duration::from_secs(1), "{due:?}");
    clock("2026-12-03T00:00:00[UTC]");
    assert!(idle(&mut app));
    let s = screen(&app);
    assert!(s.contains("Dec 3, 2026") && s.contains("N0003"), "{s}");
    // its rows are links still
    typ(&mut app, "n<Enter>");
    assert_eq!(open_tab(&app), Tab::Note("Items/N0001.md".into()));
    app.run(Command::Open { rel: "Plain.md".into(), new_tab: false });
    assert!(screen(&app).contains("6 results") || screen(&app).contains("N0006"));
    app.wake_at = None;
    assert!(app.deadline().is_none(), "a view that reads no clock wakes nothing");

    // the time, each second within the minute
    clock("2026-12-03T00:00:05[UTC]");
    app.run(Command::Open { rel: "Clock.md".into(), new_tab: false });
    assert!(screen(&app).contains("│ 05"));
    clock("2026-12-03T00:00:06[UTC]");
    assert!(wakes_in(&app).unwrap() < Duration::from_millis(10));
    assert!(idle(&mut app));
    assert!(screen(&app).contains("│ 06"));
    // under the left sidebar of a narrow terminal: not made, not woken for
    (app.left, app.wake_at) = (true, None);
    app.resize(50, 30);
    typ(&mut app, "<Tab>");
    assert!(app.areas().unwrap().main_hidden);
    MAKES.set(0);
    clock("2026-12-03T00:00:07[UTC]");
    app.wake_at = None;
    assert!((app.deadline(), idle(&mut app)) == (None, false));
    screen(&app);
    assert_eq!(MAKES.get(), 0);
    clock("2026-12-03T00:00:09[UTC]");
    typ(&mut app, "<Tab>");
    assert!(!app.areas().unwrap().main_hidden);
    assert!(screen(&app).contains("│ 09"), "in sight: the second it is");
    assert_eq!(MAKES.get(), 1);
    assert!(wakes_in(&app).is_some_and(|d| d <= Duration::from_secs(1)));
    TEST_NOW.with(|n| *n.borrow_mut() = None);
}

/// Finding 12 and 10, out of sight: a base's tab under a sidebar (a narrow terminal), under
/// the file recovery or in a terminal too small to show it is not made again, neither for
/// the clock nor for rows that go, and the loop is not woken for it. In sight again it is
/// made once, as it is then: the rows and the second it is, the selection on a row left
/// (drawn, and what Enter opens).
#[test]
fn a_view_out_of_sight_is_not_made_and_wakes_nothing() {
    clock("2026-12-04T08:00:40[UTC]");
    let (d, mut app) = listed("base-hidden", 6, TIMED, 50, 16);
    app.left = true;
    typ(&mut app, ">>G");
    let s = screen(&app);
    assert!(s.contains(" Late") && s.contains("6 results") && selected(&app).as_deref() == Some("N0006"), "{s}");
    let quiet = |app: &mut App| {
        (app.wake_at, app.msg) = (None, None);
        MAKES.set(0);
    };
    let unseen = |app: &mut App| {
        app.wake_at = None;
        assert_eq!((app.deadline(), idle(app)), (None, false));
        screen(app);
        assert_eq!(MAKES.get(), 0);
    };
    // under the sidebar
    typ(&mut app, "<Tab>");
    assert!(app.areas().unwrap().main_hidden);
    quiet(&mut app);
    clock("2026-12-04T08:00:50[UTC]");
    unseen(&mut app);
    remove(&d, &mut app, 4, 6);
    unseen(&mut app);
    clock("2026-12-04T08:00:55[UTC]");
    typ(&mut app, "<Tab>");
    assert_eq!(MAKES.get(), 1, "made once, as it is now");
    assert_eq!(app.base_view().unwrap().sel, 2);
    let s = screen(&app);
    assert!(s.contains("3 results") && selected(&app).as_deref() == Some("N0003"), "{s}");
    assert!(wakes_in(&app).is_some_and(|d| d <= Duration::from_secs(1)));
    // under the file recovery
    typ(&mut app, ":file recovery<Enter>");
    assert!(app.recovery.is_some());
    quiet(&mut app);
    clock("2026-12-04T08:00:57[UTC]");
    unseen(&mut app);
    remove(&d, &mut app, 3, 3);
    unseen(&mut app);
    typ(&mut app, "<Esc>");
    assert!(app.recovery.is_none());
    assert_eq!((MAKES.get(), app.base_view().unwrap().sel), (1, 1));
    let s = screen(&app);
    assert!(s.contains("2 results") && selected(&app).as_deref() == Some("N0002"), "{s}");
    // a terminal too small
    app.resize(20, 5);
    quiet(&mut app);
    clock("2026-12-04T08:00:59[UTC]");
    unseen(&mut app);
    remove(&d, &mut app, 2, 2);
    unseen(&mut app);
    app.resize(50, 16);
    assert_eq!((MAKES.get(), app.base_view().unwrap().sel), (1, 0));
    let s = screen(&app);
    assert!(s.contains("1 result") && selected(&app).as_deref() == Some("N0001"), "{s}");
    typ(&mut app, "<Enter>");
    assert_eq!(open_tab(&app), Tab::Note("Items/N0001.md".into()));
    TEST_NOW.with(|n| *n.borrow_mut() = None);
}

/// What one `j` and the drawing after it read of a view of `n` rows: the cells made into
/// text, and the screen.
fn a_move_reads(test: &str, n: usize) -> (usize, usize, String) {
    let (_d, mut app) = listed(test, n, LIST, 60, 16);
    typ(&mut app, ">");
    CELLS.set(0);
    screen(&app);
    let first = CELLS.get();
    typ(&mut app, "jj");
    CELLS.set(0);
    typ(&mut app, "j");
    app.tick(Instant::now());
    let s = screen(&app);
    (first, CELLS.get(), s)
}

/// Finding 14. A move in a long view reads the cells of the rows in sight and no others:
/// as many in a view of 1001 rows as in one of 101, and the first drawing reads each cell
/// once. The headings, the groups, the order and the summaries are the view's as before.
#[test]
fn a_move_in_a_long_view_reads_the_rows_in_sight_only() {
    let (first, moved, s) = a_move_reads("base-long", 1001);
    let rows = s.lines().filter(|l| l.trim_start().starts_with("N0")).count();
    assert!(rows >= 5, "{s}");
    assert_eq!(moved, rows * 2, "two columns of the {rows} rows in sight: {s}");
    assert!(first <= 1001 * 2 + rows * 2, "each cell once for the widths, then the rows in sight: {first}");
    let (_, short, _) = a_move_reads("base-short", 101);
    assert_eq!(moved, short, "as many as in a view a tenth as long");
    // what the view shows is what it showed
    assert!(s.contains("file name  ↑ │ size") && s.contains("▾ g0  334") && s.contains("1001 results  ·  row 4"), "{s}");
    assert_eq!(selected_in(&s), ["N0001", "N0002", "N0003", "N0004"][..], "{s}");
    let (_d, mut app) = listed("base-long-end", 1001, LIST, 60, 16);
    typ(&mut app, ">G");
    let s = screen(&app);
    assert_eq!(selected(&app).as_deref(), Some("N1001"));
    // (the sum of 669..=1001)
    assert!(s.lines().any(|l| l.trim_end().ends_with("│ 278055")) && s.contains("row 1001"), "the last row with the sum of its group: {s}");
    typ(&mut app, "<Enter>");
    assert_eq!(open_tab(&app), Tab::Note("Items/N1001.md".into()));
}

/// The first rows of the screen `s`, by their names.
fn selected_in(s: &str) -> Vec<&str> {
    s.lines().filter_map(|l| l.split_whitespace().next().filter(|w| w.starts_with("N0"))).take(4).collect()
}
