//! A base is computed once per change, and draws the rows in sight (PERFPLAN.md, step 2.1
//! and 2.2): what it shows is what it showed when computed every frame, and is computed again
//! on exactly the changes that make it wrong. The counts per frame at rest are in
//! `frame_counts`.
use super::links_and_titles::Window;
use super::*;
use notes_core::test_hooks::Work;

/// The texts a frame with `events` painted right of the left sidebar (whose file tree names
/// the notes too), with their places.
fn run(w: &mut Window, app: &mut App, events: Vec<egui::Event>) -> Vec<(String, Rect)> {
    let mut seen = w.run(app, events);
    seen.retain(|(_, r)| r.left() > app.left_w + 40.0);
    seen
}

/// The texts painted once what the frames before asked to be read or computed is there.
fn settled(w: &mut Window, app: &mut App) -> Vec<(String, Rect)> {
    run(w, app, vec![]);
    crate::loads::settle();
    run(w, app, vec![]);
    crate::loads::settle();
    run(w, app, vec![])
}

fn has(seen: &[(String, Rect)], text: &str) -> bool {
    seen.iter().any(|(t, _)| t == text)
}

/// Where `text` was painted (its top).
fn at(seen: &[(String, Rect)], text: &str) -> f32 {
    seen.iter()
        .find(|(t, _)| t == text)
        .map(|(_, r)| r.top())
        .unwrap_or_else(|| panic!("{text} is not shown: {seen:?}"))
}

const BOOKS: &str = "filters:\n  and:\n    - file.hasTag(\"book\")\nviews:\n  - type: table\n    name: Shelf\n  - type: table\n    name: All\n    filters:\n      and:\n        - file.hasTag(\"none\")\n";

/// The clock of the core's tick held still: no autosave in the middle of a test.
struct Still;

impl Still {
    fn new() -> Still {
        AUTOSAVE_NOW.set(Some(Instant::now()));
        Still
    }
}

impl Drop for Still {
    fn drop(&mut self) {
        AUTOSAVE_NOW.set(None);
    }
}

/// A base in its own tab runs its view again when a row it shows changes, when another view
/// is picked, when the search changes, when its file changes, and after a rescan or a reread
/// that found a note changed: once each, and shows what that gives. Text typed into the body
/// of a note changes no row (its size is that of its file until it is saved), and runs
/// nothing.
#[test]
fn a_base_runs_again_on_the_changes_that_make_it_wrong_and_on_no_other() {
    let _still = Still::new();
    let (vault, mut app) = Vault::open(
        "bases-once",
        &[
            ("Book.md", b"---\ntags: [book]\n---\nA book"),
            ("Other.md", b"Some other note"),
            ("Books.base", BOOKS.as_bytes()),
        ],
    );
    let rel = PathBuf::from("Books.base");
    app.open(rel.clone(), false);
    let mut w = Window::new();
    let seen = settled(&mut w, &mut app);
    assert!(has(&seen, "Book") && !has(&seen, "Other"), "{seen:?}");
    // (the frames of `settled` after `change`: their runs, and what the last one showed)
    let after = |w: &mut Window, app: &mut App, change: &dyn Fn(&mut App)| {
        change(app);
        let before = Work::now();
        let seen = settled(w, app);
        (before.since().base_runs, seen)
    };
    let (runs, _) = after(&mut w, &mut app, &|_| {});
    assert_eq!(runs, 0, "at rest");
    let (runs, seen) = after(&mut w, &mut app, &|app| {
        app.set_text(
            Path::new("Book.md"),
            "---\ntags: [book]\n---\nA book, longer".into(),
        )
    });
    assert_eq!(runs, 0, "typed into the body");
    assert!(has(&seen, "Book"), "{seen:?}");
    let (runs, seen) = after(&mut w, &mut app, &|app| {
        app.set_text(
            Path::new("Other.md"),
            "---\ntags: [book]\n---\nOther".into(),
        )
    });
    assert_eq!(runs, 1, "a row changed");
    assert!(has(&seen, "Book") && has(&seen, "Other"), "{seen:?}");
    let (runs, seen) = after(&mut w, &mut app, &|app| {
        app.bases.get_mut(Path::new("Books.base")).unwrap().1.view = 1
    });
    assert_eq!(runs, 1, "another view");
    assert!(has(&seen, "No results"), "{seen:?}");
    app.bases.get_mut(&rel).unwrap().1.view = 0;
    settled(&mut w, &mut app);
    let (runs, seen) = after(&mut w, &mut app, &|app| {
        app.bases.get_mut(Path::new("Books.base")).unwrap().1.search = Some("oth".into())
    });
    assert_eq!(runs, 1, "a search");
    assert!(has(&seen, "Other") && !has(&seen, "Book"), "{seen:?}");
    let (runs, _) = after(&mut w, &mut app, &|app| {
        app.bases.get_mut(Path::new("Books.base")).unwrap().1.search = None
    });
    assert_eq!(runs, 1, "no search");
    // its file changed (as the watcher reports it)
    fs::write(vault.0.join(&rel), BOOKS.replace("Shelf", "Stack")).unwrap();
    let ctx = w.ctx.clone();
    let (runs, seen) = after(&mut w, &mut app, &|app| {
        app.outside_change(Path::new("Books.base"), &ctx);
    });
    assert_eq!(runs, 1, "its file changed");
    assert!(has(&seen, "Stack  ⌄") && has(&seen, "Other"), "{seen:?}");
    // a rescan, a reread that found a note changed
    app.flush();
    fs::write(vault.0.join("Other.md"), "No tags now").unwrap();
    let (runs, seen) = after(&mut w, &mut app, &|app| app.rescan());
    assert_eq!(runs, 1, "a rescan");
    assert!(has(&seen, "Book") && !has(&seen, "Other"), "{seen:?}");
    fs::write(vault.0.join("Other.md"), "---\ntags: [book]\n---\nback").unwrap();
    let (runs, seen) = after(&mut w, &mut app, &|app| {
        app.core_call(|c, d| ((), c.reread(d)), None);
    });
    assert_eq!(runs, 1, "a reread");
    assert!(has(&seen, "Book") && has(&seen, "Other"), "{seen:?}");
}

/// In a large vault the index of Bases is read, and the view run, on a thread: the base says
/// that it is computing meanwhile, shows nothing it computed before, and keeps the room it
/// took, so that the text below it does not move. Then it shows what was computed.
#[test]
fn a_large_vault_computes_a_base_on_a_thread_and_says_so() {
    let _still = Still::new();
    let _thread = crate::bases::work::thread_from(0);
    let main = "# Main\n\n```base\nfilters:\n  and:\n    - file.hasTag(\"book\")\nviews:\n  - type: table\n    name: Shelf\n```\n\nBelow it";
    let (_vault, mut app) = Vault::open(
        "bases-thread",
        &[
            ("Main.md", main.as_bytes()),
            ("Book.md", b"---\ntags: [book]\n---\nA book"),
            ("Other.md", b"Some other note"),
        ],
    );
    app.open(PathBuf::from("Main.md"), false);
    let mut w = Window::new();
    let gate = crate::loads::hold();
    let first = run(&mut w, &mut app, vec![]);
    assert!(
        has(&first, "Computing…") && !has(&first, "Book") && has(&first, "Below it"),
        "{first:?}"
    );
    gate.release();
    let seen = settled(&mut w, &mut app);
    assert!(
        has(&seen, "Book") && !has(&seen, "Other") && !has(&seen, "Computing…"),
        "{seen:?}"
    );
    let below = at(&seen, "Below it");
    // a row changes: the index takes it in the frame, the view runs on a thread (counted
    // where it is begun), once
    let gate = crate::loads::hold();
    app.set_text(
        Path::new("Other.md"),
        "---\ntags: [book]\n---\nOther".into(),
    );
    let before = Work::now();
    let computing = run(&mut w, &mut app, vec![]);
    assert!(
        has(&computing, "Computing…") && !has(&computing, "Book"),
        "nothing of before: {computing:?}"
    );
    assert_eq!(at(&computing, "Below it"), below, "in the room it took");
    gate.release();
    let seen = settled(&mut w, &mut app);
    assert!(
        has(&seen, "Book") && has(&seen, "Other") && !has(&seen, "Computing…"),
        "{seen:?}"
    );
    assert_eq!(before.since().base_runs, 1, "once, on its thread");
    // and at rest nothing is computed again
    let before = Work::now();
    settled(&mut w, &mut app);
    let work = before.since();
    assert_eq!((work.base_runs, work.base_parses), (0, 0), "{work:?}");
}

/// The names of the notes `N000`… a frame painted.
fn names(seen: &[(String, Rect)]) -> Vec<&str> {
    seen.iter()
        .map(|(t, _)| t.as_str())
        .filter(|t| {
            t.len() == 4 && t.starts_with('N') && t[1..].bytes().all(|b| b.is_ascii_digit())
        })
        .collect()
}

fn wheel(at: Pos2, dy: f32) -> Vec<egui::Event> {
    vec![
        egui::Event::PointerMoved(at),
        egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: Vec2::new(0.0, dy),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
            modifiers: Modifiers::NONE,
        },
    ]
}

fn click(at: Pos2) -> Vec<Vec<egui::Event>> {
    let button = |pressed| egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    vec![
        vec![egui::Event::PointerMoved(at)],
        vec![button(true)],
        vec![button(false)],
    ]
}

/// The rows of base tables a frame with `events` built (`bases::ui::table`), and what it
/// painted.
fn built(w: &mut Window, app: &mut App, events: Vec<egui::Event>) -> (usize, Vec<(String, Rect)>) {
    let before = crate::bases::ui::ROWS_BUILT.get();
    let seen = run(w, app, events);
    (crate::bases::ui::ROWS_BUILT.get() - before, seen)
}

/// A table of a base draws the rows in sight, in its own tab and embedded in a note: the
/// rows above and below are passed over at their height. Scrolled down, the rows there are
/// drawn where they were, and a click on one opens its note.
#[test]
fn a_base_table_draws_the_rows_in_sight() {
    let _still = Still::new();
    let notes: Vec<(String, Vec<u8>)> = (0..300)
        .map(|i| (format!("N{i:03}.md"), format!("note {i}").into_bytes()))
        .collect();
    let base = "filters:\n  and:\n    - file.ext == \"md\"\nviews:\n  - type: table\n    name: All\n    order: [file.name]\n";
    let main = format!("# Main\n\n```base\n{base}```\n\nBelow it");
    let mut files: Vec<(&str, &[u8])> = notes
        .iter()
        .map(|(n, b)| (n.as_str(), b.as_slice()))
        .collect();
    files.push(("All.base", base.as_bytes()));
    files.push(("Main.md", main.as_bytes()));
    let (_vault, mut app) = Vault::open("bases-rows", &files);
    for (tab, mode) in [
        ("All.base", Mode::Live),
        ("Main.md", Mode::Reading),
        ("Main.md", Mode::Live),
    ] {
        app.open(PathBuf::from(tab), false);
        app.core.ws.tabs[app.core.ws.active].mode = mode;
        let mut w = Window::new();
        settled(&mut w, &mut app);
        let (rows, seen) = built(&mut w, &mut app, vec![]);
        let shown = names(&seen);
        assert!(
            shown.contains(&"N000") && !shown.contains(&"N299") && shown.len() < 60,
            "{tab} {mode:?}: {shown:?}"
        );
        assert!(rows < 60, "{tab} {mode:?}: {rows} rows built");
        // down to the end of it
        let pointer = Pos2::new(800.0, 500.0);
        for _ in 0..80 {
            w.run(&mut app, wheel(pointer, -200.0));
        }
        let seen = settled(&mut w, &mut app);
        let shown = names(&seen);
        assert!(
            shown.contains(&"N299") && !shown.contains(&"N000") && shown.len() < 60,
            "{tab} {mode:?}: {shown:?}"
        );
        // each row one row below the one before it: none left out, none twice
        let tops: Vec<f32> = (290..300).map(|i| at(&seen, &format!("N{i}"))).collect();
        let steps: Vec<f32> = tops.windows(2).map(|t| t[1] - t[0]).collect();
        assert!(
            steps
                .iter()
                .all(|s| (s - steps[0]).abs() < 0.5 && *s > 20.0),
            "{tab} {mode:?}: {steps:?}"
        );
        let target = seen
            .iter()
            .find(|(t, _)| t == "N295")
            .map(|(_, r)| r.center())
            .unwrap();
        for events in click(target) {
            w.run(&mut app, events);
        }
        w.run(&mut app, vec![]);
        assert_eq!(
            app.current(),
            Some(PathBuf::from("N295.md")),
            "{tab} {mode:?}: the click opens the note of its row"
        );
    }
}

/// A view that reads the clock (`today()`) is computed again when it is drawn on another
/// day, once, as it was whenever it was drawn before; on the same day it is not.
#[test]
fn a_view_of_today_is_computed_again_on_another_day() {
    let _still = Still::new();
    let clock = |at: &str| {
        notes_core::clock::TEST_NOW.with(|n| *n.borrow_mut() = Some(at.parse().unwrap()))
    };
    let base = "formulas:\n  year: \"today().year\"\nviews:\n  - type: table\n    name: Years\n    order: [file.name, formula.year]\n";
    let (_vault, mut app) = Vault::open(
        "bases-today",
        &[("Note.md", b"a note"), ("Years.base", base.as_bytes())],
    );
    clock("2025-06-01T12:00:00+00:00[UTC]");
    app.open(PathBuf::from("Years.base"), false);
    let mut w = Window::new();
    let seen = settled(&mut w, &mut app);
    assert!(has(&seen, "2025"), "{seen:?}");
    let before = Work::now();
    clock("2025-06-01T18:00:00+00:00[UTC]");
    settled(&mut w, &mut app);
    assert_eq!(before.since().base_runs, 0, "the same day");
    clock("2026-06-01T12:00:00+00:00[UTC]");
    let before = Work::now();
    let seen = settled(&mut w, &mut app);
    assert_eq!(before.since().base_runs, 1, "another day");
    assert!(has(&seen, "2026") && !has(&seen, "2025"), "{seen:?}");
    notes_core::clock::TEST_NOW.with(|n| *n.borrow_mut() = None);
}

/// A base table scrolled past keeps its height, embedded in a note, grouped or not: what
/// follows it moves as far as the note is scrolled and no further (a table out of sight above
/// was as high as one row, and the note jumped up), and it stays where it is at rest. Out of
/// sight, no row of it is built (a group out of sight is passed over at its height).
#[test]
fn a_base_table_scrolled_past_keeps_its_height() {
    let _still = Still::new();
    let notes: Vec<(String, Vec<u8>)> = (0..300)
        .map(|i| {
            let text = format!("---\nkind: k{}\n---\nnote {i}", i % 3);
            (format!("N{i:03}.md"), text.into_bytes())
        })
        .collect();
    let view = "filters:\n  and:\n    - file.ext == \"md\"\n    - file.name != \"Main\"\nviews:\n  - type: table\n    name: All\n    order: [file.name]\n";
    let after: String = (0..40).map(|i| format!("Line {i}\n\n")).collect();
    let note = |base: &str| format!("# Main\n\n```base\n{base}```\n\nBelow it\n\n{after}");
    let (plain, grouped) = (note(view), note(&format!("{view}    groupBy: note.kind\n")));
    for (what, main) in [("plain", &plain), ("grouped", &grouped)] {
        let mut files: Vec<(&str, &[u8])> = notes
            .iter()
            .map(|(n, b)| (n.as_str(), b.as_slice()))
            .collect();
        files.push(("Main.md", main.as_bytes()));
        let (_vault, mut app) = Vault::open("bases-past", &files);
        for mode in [Mode::Reading, Mode::Live] {
            app.open(PathBuf::from("Main.md"), false);
            app.core.ws.tabs[app.core.ws.active].mode = mode;
            let mut w = Window::new();
            let seen = settled(&mut w, &mut app);
            assert!(
                has(&seen, "N000") && !has(&seen, "Below it"),
                "{what} {mode:?}"
            );
            if what == "grouped" {
                assert!(
                    has(&seen, "k0") && !has(&seen, "k1"),
                    "{what} {mode:?}: {seen:?}"
                );
            }
            // down a little at a time, until the table is out of sight above
            let pointer = Pos2::new(800.0, 500.0);
            let mut below: Option<f32> = None;
            for _ in 0..1000 {
                let seen = run(&mut w, &mut app, wheel(pointer, -90.0));
                let now = seen
                    .iter()
                    .find(|(t, _)| t == "Below it")
                    .map(|(_, r)| r.top());
                if let (Some(was), Some(now)) = (below, now) {
                    assert!(
                        now <= was + 0.5 && was - now < 400.0,
                        "{what} {mode:?}: from {was} to {now}"
                    );
                }
                assert!(
                    below.is_none() || now.is_some(),
                    "{what} {mode:?}: it went away"
                );
                below = now.or(below);
                if below.is_some() && names(&seen).is_empty() {
                    break;
                }
            }
            assert!(below.is_some(), "{what} {mode:?}: scrolled past the table");
            // at rest there (the scrolling done), nothing moves and no row is built
            for _ in 0..30 {
                run(&mut w, &mut app, vec![]);
            }
            let (rows, seen) = built(&mut w, &mut app, vec![]);
            assert!(names(&seen).is_empty(), "{what} {mode:?}: {seen:?}");
            assert_eq!(rows, 0, "{what} {mode:?}");
            let line = |seen: &[(String, Rect)]| {
                seen.iter()
                    .find(|(t, _)| t.starts_with("Line "))
                    .cloned()
                    .unwrap_or_else(|| panic!("{what} {mode:?}: {seen:?}"))
            };
            let (text, was) = line(&seen);
            let again = run(&mut w, &mut app, vec![]);
            assert_eq!(at(&again, &text), was.top(), "{what} {mode:?}");
        }
    }
}

/// A grouped base table in its own tab whose cells are selected keeps building the group of
/// the selection (it takes the keys), also scrolled out of sight above: it keeps its height
/// there, and the groups below it move as far as the tab is scrolled and no further (it was
/// as high as one row, and they jumped up).
#[test]
fn a_selected_group_out_of_sight_keeps_its_height() {
    let _still = Still::new();
    let mut files: Vec<(String, Vec<u8>)> = (0..300)
        .map(|i| {
            let text = format!("---\nkind: k{}\n---\nnote {i}", i % 3);
            (format!("N{i:03}.md"), text.into_bytes())
        })
        .collect();
    let base = "filters:\n  and:\n    - file.ext == \"md\"\nviews:\n  - type: table\n    name: All\n    order: [file.name, file.ext]\n    groupBy: note.kind\n";
    files.push(("Kinds.base".into(), base.into()));
    let files: Vec<(&str, &[u8])> = files
        .iter()
        .map(|(n, b)| (n.as_str(), b.as_slice()))
        .collect();
    let (_vault, mut app) = Vault::open("bases-selected-group", &files);
    let rel = PathBuf::from("Kinds.base");
    app.open(rel.clone(), false);
    let mut w = Window::new();
    let seen = settled(&mut w, &mut app);
    // a cell of the first group is selected
    let cell = seen.iter().find(|(t, _)| t == "md").expect("a cell").1;
    for events in click(cell.center()) {
        run(&mut w, &mut app, events);
    }
    assert_eq!(app.bases[&rel].1.sel.map(|s| s.0), Some(0));
    // down a little at a time, until the first group is out of sight above, and a row of
    // the second (N028, its tenth) too: it leaves at the top, not from the middle of the tab
    let pointer = Pos2::new(800.0, 500.0);
    let mut row: Option<f32> = None;
    let mut past = false;
    for _ in 0..1000 {
        let seen = run(&mut w, &mut app, wheel(pointer, -90.0));
        let now = seen.iter().find(|(t, _)| t == "N028").map(|(_, r)| r.top());
        match (row, now) {
            (Some(was), Some(now)) => {
                assert!(now <= was + 0.5 && was - now < 400.0, "from {was} to {now}")
            }
            (Some(was), None) => {
                assert!(was < 250.0, "it went away from {was}");
                break;
            }
            _ => {}
        }
        row = now;
        let first_group = names(&seen)
            .iter()
            .any(|n| n[1..].parse::<usize>().is_ok_and(|i| i % 3 == 0));
        past |= now.is_some() && !first_group;
    }
    assert!(past, "scrolled past the first group");
    assert_eq!(
        app.bases[&rel].1.sel.map(|s| s.0),
        Some(0),
        "still selected"
    );
}

fn key(key: egui::Key) -> Vec<egui::Event> {
    vec![egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    }]
}

/// The property `status` of a note, as its file has it now.
fn status(app: &App, note: &str) -> String {
    let text = &app.core.vault.note(Path::new(note)).unwrap().text;
    text.lines()
        .find_map(|l| l.strip_prefix("status: "))
        .unwrap_or_default()
        .to_string()
}

/// A large vault (views computed on a thread) with the base `S.base` in its tab, a table of
/// the notes A, B and C and their `status` (a, b, c), drawn and settled, the status of A
/// selected (`T.base` is the same base).
fn statuses(name: &str) -> (Vault, App, Window, PathBuf) {
    let base = "filters:\n  and:\n    - file.ext == \"md\"\nviews:\n  - type: table\n    name: All\n    order: [file.name, note.status]\n";
    let (vault, mut app) = Vault::open(
        name,
        &[
            ("A.md", b"---\nstatus: a\n---\nA"),
            ("B.md", b"---\nstatus: b\n---\nB"),
            ("C.md", b"---\nstatus: c\n---\nC"),
            ("S.base", base.as_bytes()),
            ("T.base", base.as_bytes()),
        ],
    );
    let rel = PathBuf::from("S.base");
    app.open(rel.clone(), false);
    let mut w = Window::new();
    settled(&mut w, &mut app);
    // the status of A selected
    app.bases.get_mut(&rel).unwrap().1.sel = Some((0, (0, 1), (0, 1)));
    run(&mut w, &mut app, vec![]);
    (vault, app, w, rel)
}

fn text(t: &str) -> Vec<egui::Event> {
    vec![egui::Event::Text(t.into())]
}

/// Each of `frames` given in a frame of its own.
fn frames(w: &mut Window, app: &mut App, frames: Vec<Vec<egui::Event>>) {
    for events in frames {
        run(w, app, events);
    }
}

/// Everything computed and every key given (as many frames as that takes).
fn done(w: &mut Window, app: &mut App) {
    for _ in 0..6 {
        settled(w, app);
    }
}

fn all(app: &App) -> [String; 3] {
    ["A.md", "B.md", "C.md"].map(|n| status(app, n))
}

/// In a large vault a table is computed again on a thread after each edit of a cell: what the
/// user does in it meanwhile is not lost. The keys wait for the results and are then taken in
/// order (down, open the editor, type, set); an editor that is open stays where it was with
/// the focus and what was typed into it, and takes what is typed meanwhile once they are there.
#[test]
fn what_is_typed_into_a_table_while_it_is_computed_is_kept() {
    let _still = Still::new();
    let _thread = crate::bases::work::thread_from(0);
    let (_vault, mut app, mut w, rel) = statuses("bases-typed");
    use egui::Key::{ArrowDown, Enter};
    // the editor of A opened, typed into and set
    frames(&mut w, &mut app, vec![key(Enter), vec![]]);
    assert!(app.bases[&rel].1.edit.is_some(), "the editor is open");
    let gate = crate::loads::hold();
    frames(&mut w, &mut app, vec![text("1"), key(Enter)]);
    // computed again: down to B, its editor opened and typed into, set
    let seen = run(&mut w, &mut app, key(ArrowDown));
    assert!(has(&seen, "Computing…"), "{seen:?}");
    frames(&mut w, &mut app, vec![key(Enter), text("2"), key(Enter)]);
    assert_eq!(all(&app), ["a1", "b", "c"]);
    gate.release();
    done(&mut w, &mut app);
    assert_eq!(all(&app), ["a1", "b2", "c"]);
    // the editor of B open while the table is computed (another note changed): it stays,
    // with what it had; what is typed comes to it once the results are there
    frames(&mut w, &mut app, vec![key(Enter), vec![]]);
    assert!(app.bases[&rel].1.edit.is_some(), "the editor is open");
    let gate = crate::loads::hold();
    app.set_text(Path::new("C.md"), "---\nstatus: c9\n---\nC".into());
    let seen = run(&mut w, &mut app, text("3"));
    assert!(has(&seen, "Computing…") && has(&seen, "b2"), "{seen:?}");
    run(&mut w, &mut app, key(Enter));
    gate.release();
    done(&mut w, &mut app);
    assert_eq!(all(&app), ["a1", "b23", "c9"]);
    assert!(app.bases[&rel].1.edit.is_none());
}

/// Undo waits with the keys before it: an edit, then down, delete, undo, down and delete
/// while the table is computed undo the first delete, not the edit (undo came first, and
/// the deletes then hit B and C).
#[test]
fn undo_keeps_its_place_among_the_keys_that_wait() {
    let _still = Still::new();
    let _thread = crate::bases::work::thread_from(0);
    let (_vault, mut app, mut w, _rel) = statuses("bases-undo");
    use egui::Key::{ArrowDown, Delete, Enter, Z};
    let gate = crate::loads::hold();
    let undo = vec![egui::Event::Key {
        key: Z,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::COMMAND,
    }];
    frames(
        &mut w,
        &mut app,
        vec![
            key(Enter),
            vec![],
            text("1"),
            key(Enter),
            key(ArrowDown),
            key(Delete),
            undo,
            key(ArrowDown),
            key(Delete),
        ],
    );
    assert_eq!(all(&app), ["a1", "b", "c"]);
    gate.release();
    done(&mut w, &mut app);
    assert_eq!(all(&app), ["a1", "b", ""]);
}

/// Keys after an editor left while the table is computed are not lost: the editor of A open
/// while another note changes, then set, down, B's editor opened, typed into and set.
#[test]
fn keys_after_an_editor_left_meanwhile_are_kept() {
    let _still = Still::new();
    let _thread = crate::bases::work::thread_from(0);
    let (_vault, mut app, mut w, _rel) = statuses("bases-left");
    use egui::Key::{ArrowDown, Enter};
    frames(&mut w, &mut app, vec![key(Enter), vec![]]);
    let gate = crate::loads::hold();
    app.set_text(Path::new("C.md"), "---\nstatus: c9\n---\nC".into());
    frames(
        &mut w,
        &mut app,
        vec![
            text("x"),
            key(Enter),
            key(ArrowDown),
            key(Enter),
            text("y"),
            key(Enter),
        ],
    );
    gate.release();
    done(&mut w, &mut app);
    assert_eq!(all(&app), ["ax", "by", "c9"]);
}

/// An Escape that waited does to the editor what it does at once: down, the editor opened,
/// typed into and left with Escape, while the table is computed, ends as the same keys end
/// with the results there (on C).
#[test]
fn an_escape_that_waited_leaves_the_editor_as_one_at_once() {
    let _still = Still::new();
    let _thread = crate::bases::work::thread_from(0);
    let (_vault, mut app, mut w, rel) = statuses("bases-escape");
    use egui::Key::{ArrowDown, Enter, Escape};
    let keys = || vec![key(ArrowDown), key(Enter), vec![], text("z"), key(Escape)];
    let gate = crate::loads::hold();
    app.set_text(Path::new("C.md"), "---\nstatus: c9\n---\nC".into());
    frames(&mut w, &mut app, keys());
    gate.release();
    done(&mut w, &mut app);
    let waited = (status(&app, "B.md"), app.bases[&rel].1.edit.is_some());
    // the same at once, from B to C
    frames(&mut w, &mut app, keys());
    done(&mut w, &mut app);
    let at_once = (status(&app, "C.md"), app.bases[&rel].1.edit.is_some());
    assert_eq!(at_once, ("c9z".into(), false), "Escape sets and leaves");
    assert_eq!(waited, ("bz".into(), false));
}

/// The covers of the cards and the pins of a map are found with the results, once per change
/// (each read a property of every row, a formula maybe): a frame at rest finds none.
#[test]
fn covers_and_pins_are_found_once() {
    use notes_core::test_hooks::{CARD_COVERS, MAP_PINS};
    let _still = Still::new();
    let base = "views:\n  - type: cards\n    name: Cards\n    image: note.cover\n  - type: map\n    name: Map\n    coordinates: note.place\n";
    let (_vault, mut app) = Vault::open(
        "bases-covers",
        &[
            (
                "A.md",
                b"---\ncover: \"#ff0000\"\nplace: [48.8, 2.3]\n---\nA",
            ),
            (
                "B.md",
                b"---\ncover: \"#00ff00\"\nplace: [52.5, 13.4]\n---\nB",
            ),
            ("V.base", base.as_bytes()),
        ],
    );
    let rel = PathBuf::from("V.base");
    app.open(rel.clone(), false);
    let mut w = Window::new();
    let counts = || (CARD_COVERS.get(), MAP_PINS.get());
    let start = counts();
    settled(&mut w, &mut app);
    let first = counts();
    assert_eq!(
        (first.0 - start.0, first.1 - start.1),
        (3, 0),
        "a cover for each card"
    );
    settled(&mut w, &mut app);
    assert_eq!(counts(), first, "at rest");
    app.bases.get_mut(&rel).unwrap().1.view = 1;
    settled(&mut w, &mut app);
    let map = counts();
    assert_eq!(
        (map.0 - first.0, map.1 - first.1),
        (0, 1),
        "the pins of the map"
    );
    settled(&mut w, &mut app);
    assert_eq!(counts(), map, "at rest");
}

/// What is in a cell is its row's, not the place's among the rows drawn: a note's name
/// pressed while the table scrolls on (a wheel's last motion) and let go of where another row
/// is now opens the note pressed, if any; it opened the note that came under the pointer,
/// whose name had the press's id, being drawn as many rows down. The same holds for the
/// checkboxes and links of the cells.
#[test]
fn a_cell_pressed_while_the_table_scrolls_is_its_rows() {
    let _still = Still::new();
    let notes: Vec<(String, Vec<u8>)> = (0..300)
        .map(|i| (format!("N{i:03}.md"), format!("note {i}").into_bytes()))
        .collect();
    let base = "filters:\n  and:\n    - file.ext == \"md\"\nviews:\n  - type: table\n    name: All\n    order: [file.name]\n";
    let mut files: Vec<(&str, &[u8])> = notes
        .iter()
        .map(|(n, b)| (n.as_str(), b.as_slice()))
        .collect();
    files.push(("All.base", base.as_bytes()));
    let (_vault, mut app) = Vault::open("bases-press", &files);
    let rel = PathBuf::from("All.base");
    app.open(rel.clone(), false);
    let mut w = Window::new();
    settled(&mut w, &mut app);
    // down some rows: the rows above are passed over
    let pointer = Pos2::new(800.0, 500.0);
    for _ in 0..10 {
        run(&mut w, &mut app, wheel(pointer, -60.0));
    }
    // (until it is still)
    for _ in 0..60 {
        run(&mut w, &mut app, vec![]);
    }
    let seen = settled(&mut w, &mut app);
    assert!(!has(&seen, "N000"), "{seen:?}");
    let (name, rect) = seen
        .iter()
        .filter(|(t, r)| names(&[(t.clone(), *r)]).len() == 1)
        .find(|(_, r)| r.top() > 400.0)
        .cloned()
        .expect("a row in the middle");
    let spot = rect.center();
    let button = |pressed| egui::Event::PointerButton {
        pos: spot,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    run(&mut w, &mut app, vec![egui::Event::PointerMoved(spot)]);
    run(&mut w, &mut app, vec![button(true)]);
    let mut moving = wheel(spot, -100.0);
    moving.remove(0);
    run(&mut w, &mut app, moving);
    for _ in 0..30 {
        run(&mut w, &mut app, vec![]);
    }
    let seen = run(&mut w, &mut app, vec![button(false)]);
    run(&mut w, &mut app, vec![]);
    assert!(spot.y - at(&seen, &name) > 20.0, "it scrolled: {name}");
    let pressed = PathBuf::from(format!("{name}.md"));
    assert!(
        [Some(rel), Some(pressed)].contains(&app.current()),
        "pressed on {name}, opened {:?}",
        app.current()
    );
}

/// A base embedded in a note, computed on a thread, keeps the room it took while it is
/// computed again after other notes' bases were drawn (which let go of its results): the
/// text below it does not move when the note is shown again.
#[test]
fn an_embedded_base_shown_again_keeps_its_room() {
    let _still = Still::new();
    let _thread = crate::bases::work::thread_from(0);
    let rows: Vec<(String, Vec<u8>)> = (0..12)
        .map(|i| {
            (
                format!("R{i:02}.md"),
                b"---\ntags: [row]\n---\nrow".to_vec(),
            )
        })
        .collect();
    let embed = |name: &str| {
        format!(
            "# {name}\n\n```base\nfilters:\n  and:\n    - file.hasTag(\"row\")\nviews:\n  - type: table\n    name: {name}\n```\n\nBelow it"
        )
    };
    let (one, two, three) = (embed("One"), embed("Two"), embed("Three"));
    let mut files: Vec<(&str, &[u8])> = rows
        .iter()
        .map(|(n, b)| (n.as_str(), b.as_slice()))
        .collect();
    files.extend([
        ("One.md", one.as_bytes()),
        ("Two.md", two.as_bytes()),
        ("Three.md", three.as_bytes()),
    ]);
    let (_vault, mut app) = Vault::open("bases-room", &files);
    let mut w = Window::new();
    app.open(PathBuf::from("One.md"), false);
    let below = at(&settled(&mut w, &mut app), "Below it");
    // (a base new to the window lets go of the results of those not drawn just before)
    for other in ["Two.md", "Three.md"] {
        app.open(PathBuf::from(other), false);
        settled(&mut w, &mut app);
    }
    let gate = crate::loads::hold();
    app.open(PathBuf::from("One.md"), false);
    let seen = run(&mut w, &mut app, vec![]);
    assert!(has(&seen, "Computing…"), "computed again: {seen:?}");
    assert_eq!(at(&seen, "Below it"), below, "in the room it took");
    gate.release();
    assert_eq!(at(&settled(&mut w, &mut app), "Below it"), below);
}

/// A view of `today()` computed again on a thread for another day shows its results of the
/// day before meanwhile, but not as current: its count says it is computing, and a copy of
/// a selected cell waits for the new results (it copied the year before).
#[test]
fn results_of_the_day_before_are_not_copied() {
    let _still = Still::new();
    let _thread = crate::bases::work::thread_from(0);
    let clock = |at: Option<&str>| {
        notes_core::clock::TEST_NOW.with(|n| *n.borrow_mut() = at.map(|a| a.parse().unwrap()))
    };
    let base = "formulas:\n  year: \"today().year\"\nviews:\n  - type: table\n    name: Years\n    order: [formula.year]\n";
    let (_vault, mut app) = Vault::open(
        "bases-today-copy",
        &[("Note.md", b"a note"), ("Years.base", base.as_bytes())],
    );
    clock(Some("2025-06-01T12:00:00+00:00[UTC]"));
    let rel = PathBuf::from("Years.base");
    app.open(rel.clone(), false);
    let mut w = Window::new();
    let seen = settled(&mut w, &mut app);
    assert!(has(&seen, "2025") && has(&seen, "2 results"), "{seen:?}");
    app.bases.get_mut(&rel).unwrap().1.sel = Some((0, (0, 0), (0, 0)));
    run(&mut w, &mut app, vec![]);
    clock(Some("2026-06-01T12:00:00+00:00[UTC]"));
    let gate = crate::loads::hold();
    let (seen, copied) = w.run_out(&mut app, vec![egui::Event::Copy]);
    assert!(
        has(&seen, "2025") && has(&seen, "Computing…") && !has(&seen, "2 results"),
        "{seen:?}"
    );
    assert_eq!(copied, Vec::<String>::new());
    gate.release();
    crate::loads::settle();
    let mut copies = vec![];
    for _ in 0..4 {
        copies.extend(w.run_out(&mut app, vec![]).1);
        crate::loads::settle();
    }
    assert_eq!(copies, ["2026"]);
    clock(None);
}

/// `T.base` opened in a tab of its own with the status of B selected, then the tab of
/// `S.base` (as `statuses` left it, A selected) made the active one again.
fn other_base_selected(w: &mut Window, app: &mut App) -> PathBuf {
    let ctx = w.ctx.clone();
    let s = app.core.ws.active;
    let t = PathBuf::from("T.base");
    app.open(t.clone(), true);
    settled(w, app);
    app.bases.get_mut(&t).unwrap().1.sel = Some((0, (1, 1), (1, 1)));
    run(w, app, vec![]);
    app.apply(Act::SelectTab(s), &ctx);
    settled(w, app);
    t
}

/// Keys that wait for a base are its own: a Delete that waits for S (A selected) is not
/// given to T (B selected, in another tab) when T's tab is made the active one, nor when
/// S's tab is closed; it is dropped (S is no longer in front).
#[test]
fn keys_that_wait_for_a_base_are_not_given_to_another() {
    let _still = Still::new();
    let _thread = crate::bases::work::thread_from(0);
    for close in [false, true] {
        let (_vault, mut app, mut w, s) = statuses("bases-own-keys");
        let t = other_base_selected(&mut w, &mut app);
        assert_eq!(app.current(), Some(s));
        let gate = crate::loads::hold();
        app.set_text(Path::new("C.md"), "---\nstatus: c9\n---\nC".into());
        let seen = run(&mut w, &mut app, key(egui::Key::Delete));
        assert!(has(&seen, "Computing…"), "{seen:?}");
        let ctx = w.ctx.clone();
        let of_t = |app: &App| {
            app.core
                .ws
                .tabs
                .iter()
                .position(|x| x.tab == Tab::Base(t.clone()))
        };
        if close {
            app.apply(Act::CloseTab(usize::MAX), &ctx);
        }
        app.apply(Act::SelectTab(of_t(&app).unwrap()), &ctx);
        gate.release();
        done(&mut w, &mut app);
        assert_eq!(app.current(), Some(t.clone()), "close {close}");
        assert!(app.bases[&t].1.sel.is_some(), "close {close}");
        assert_eq!(all(&app), ["a", "b", "c9"], "close {close}");
    }
}

/// Undo from the menu (also the macOS menu's ⌘Z, which comes as a menu command) takes its
/// place at the end of the keys that wait, as the key does
/// (`undo_keeps_its_place_among_the_keys_that_wait`).
#[test]
fn undo_from_the_menu_keeps_its_place_among_the_keys_that_wait() {
    let _still = Still::new();
    let _thread = crate::bases::work::thread_from(0);
    let (_vault, mut app, mut w, _rel) = statuses("bases-menu-undo");
    use egui::Key::{ArrowDown, Delete, Enter};
    let gate = crate::loads::hold();
    frames(
        &mut w,
        &mut app,
        vec![
            key(Enter),
            vec![],
            text("1"),
            key(Enter),
            key(ArrowDown),
            key(Delete),
        ],
    );
    app.menu_q.lock().unwrap().push("undo".into());
    frames(&mut w, &mut app, vec![vec![], key(ArrowDown), key(Delete)]);
    assert_eq!(all(&app), ["a1", "b", "c"]);
    gate.release();
    done(&mut w, &mut app);
    assert_eq!(all(&app), ["a1", "b", ""]);
}

/// What an input method gives waits with the rest: typed into an editor open while the
/// table is computed, `1` and then `あ` (an input method's) come in that order.
#[test]
fn what_an_input_method_gives_waits_in_its_place() {
    let _still = Still::new();
    let _thread = crate::bases::work::thread_from(0);
    let (_vault, mut app, mut w, _rel) = statuses("bases-ime");
    use egui::{Event::Ime, ImeEvent, Key::Enter};
    frames(&mut w, &mut app, vec![key(Enter), vec![]]);
    let gate = crate::loads::hold();
    app.set_text(Path::new("C.md"), "---\nstatus: c9\n---\nC".into());
    frames(
        &mut w,
        &mut app,
        vec![
            text("1"),
            vec![Ime(ImeEvent::Preedit {
                text: "あ".into(),
                active_range_chars: None,
            })],
            vec![Ime(ImeEvent::Commit("あ".into()))],
            key(Enter),
        ],
    );
    gate.release();
    done(&mut w, &mut app);
    assert_eq!(all(&app), ["a1あ", "b", "c9"]);
}

/// A paste that waits behind a copy that waits is dropped: it carries what the clipboard
/// had when it was pressed, before that copy, and would write that into B.
#[test]
fn a_paste_behind_a_copy_that_waits_is_dropped() {
    let _still = Still::new();
    let _thread = crate::bases::work::thread_from(0);
    let (_vault, mut app, mut w, _rel) = statuses("bases-paste");
    let gate = crate::loads::hold();
    app.set_text(Path::new("C.md"), "---\nstatus: c9\n---\nC".into());
    frames(
        &mut w,
        &mut app,
        vec![
            vec![egui::Event::Copy],
            key(egui::Key::ArrowDown),
            vec![egui::Event::Paste("from before".into())],
        ],
    );
    gate.release();
    done(&mut w, &mut app);
    assert_eq!(all(&app), ["a", "b", "c9"]);
    // with nothing copied before it, a paste that waits is given
    let gate = crate::loads::hold();
    app.set_text(Path::new("C.md"), "---\nstatus: c8\n---\nC".into());
    frames(
        &mut w,
        &mut app,
        vec![vec![egui::Event::Paste("pasted".into())]],
    );
    gate.release();
    done(&mut w, &mut app);
    assert_eq!(all(&app), ["a", "pasted", "c8"]);
}

thread_local! {
    /// what the window of its own of a test is given in its next frame
    static POPOUT_KEYS: std::cell::RefCell<Vec<egui::Event>> = const { std::cell::RefCell::new(vec![]) };
}

/// Keys pressed in a window of its own stay there: a Delete in a window whose base is
/// computing (B selected there) changes nothing in the main window (A selected); there,
/// where nothing is given back, it is dropped.
#[test]
fn keys_in_a_window_of_its_own_stay_there() {
    let _still = Still::new();
    let _thread = crate::bases::work::thread_from(0);
    let (_vault, mut app, mut w, s) = statuses("bases-popout");
    // windows of their own, drawn as eframe draws them, with their own input
    w.ctx.set_embed_viewports(false);
    egui::Context::set_immediate_viewport_renderer(|ctx, mut viewport| {
        let mut input = egui::RawInput {
            viewport_id: viewport.ids.this,
            focused: true,
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(820.0, 720.0))),
            events: POPOUT_KEYS.take(),
            ..Default::default()
        };
        input
            .viewports
            .insert(viewport.ids.this, Default::default());
        ctx.run_ui(input, |ui| (viewport.viewport_ui_cb)(ui))
            .textures_delta
            .clear();
    });
    let t = PathBuf::from("T.base");
    app.open(t.clone(), true);
    settled(&mut w, &mut app);
    app.pop_out();
    app.open(s.clone(), false);
    settled(&mut w, &mut app);
    app.bases.get_mut(&t).unwrap().1.sel = Some((0, (1, 1), (1, 1)));
    settled(&mut w, &mut app);
    assert_eq!(app.current(), Some(s.clone()));
    let gate = crate::loads::hold();
    app.set_text(Path::new("C.md"), "---\nstatus: c9\n---\nC".into());
    run(&mut w, &mut app, vec![]);
    POPOUT_KEYS.set(key(egui::Key::Delete));
    run(&mut w, &mut app, vec![]);
    gate.release();
    done(&mut w, &mut app);
    assert!(app.bases[&s].1.sel.is_some() && app.bases[&t].1.sel.is_some());
    assert_eq!(all(&app), ["a", "b", "c9"]);
}

/// A field of the toolbar that takes the focus while the base is computed has the keys from
/// that frame on: Search opened (as its button does, which gives its field the focus), then
/// `a` and `b` typed in two frames, all of `ab` is in the field (none waits for the table).
#[test]
fn what_is_typed_into_a_field_that_took_the_focus_is_its_own() {
    let _still = Still::new();
    let _thread = crate::bases::work::thread_from(0);
    let (_vault, mut app, mut w, rel) = statuses("bases-search-focus");
    let gate = crate::loads::hold();
    app.set_text(Path::new("C.md"), "---\nstatus: c9\n---\nC".into());
    let seen = run(&mut w, &mut app, vec![]);
    assert!(has(&seen, "Computing…"), "{seen:?}");
    app.bases.get_mut(&rel).unwrap().1.search = Some(String::new());
    frames(&mut w, &mut app, vec![vec![], text("a"), text("b")]);
    assert_eq!(app.bases[&rel].1.search.as_deref(), Some("ab"));
    gate.release();
    done(&mut w, &mut app);
    assert_eq!(app.bases[&rel].1.search.as_deref(), Some("ab"));
    assert_eq!(all(&app), ["a", "b", "c9"]);
}

/// Another tab made the active one in the very frame the results of the base come (Ctrl+Tab):
/// the Delete that waited for S (A selected) is dropped, not given to T (B selected).
#[test]
fn keys_that_wait_are_not_given_to_a_tab_made_active_as_the_results_come() {
    let _still = Still::new();
    let _thread = crate::bases::work::thread_from(0);
    let (_vault, mut app, mut w, s) = statuses("bases-ctrl-tab");
    let t = other_base_selected(&mut w, &mut app);
    // C changed; T computed again for it (it takes keys at once), S not yet
    let ctx = w.ctx.clone();
    let (of_s, of_t) = (app.core.ws.active, app.core.ws.active + 1);
    app.set_text(Path::new("C.md"), "---\nstatus: c9\n---\nC".into());
    app.apply(Act::SelectTab(of_t), &ctx);
    settled(&mut w, &mut app);
    assert_eq!(app.current(), Some(t.clone()));
    let gate = crate::loads::hold();
    app.apply(Act::SelectTab(of_s), &ctx);
    assert_eq!(app.current(), Some(s));
    let seen = run(&mut w, &mut app, key(egui::Key::Delete));
    assert!(has(&seen, "Computing…"), "{seen:?}");
    gate.release();
    crate::loads::settle();
    let ctrl_tab = vec![egui::Event::Key {
        key: egui::Key::Tab,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::CTRL,
    }];
    run(&mut w, &mut app, ctrl_tab);
    assert_eq!(app.current(), Some(t.clone()));
    done(&mut w, &mut app);
    assert!(app.bases[&t].1.sel.is_some());
    assert_eq!(all(&app), ["a", "b", "c9"]);
}

/// Undo from the menu in the very frame the last key that waited is given waits behind it:
/// the Delete that waited clears A, then the undo gives A back.
#[test]
fn undo_from_the_menu_as_the_last_key_is_given_comes_after_it() {
    let _still = Still::new();
    let _thread = crate::bases::work::thread_from(0);
    let (_vault, mut app, mut w, _rel) = statuses("bases-menu-undo-last");
    let gate = crate::loads::hold();
    app.set_text(Path::new("C.md"), "---\nstatus: c9\n---\nC".into());
    let seen = run(&mut w, &mut app, key(egui::Key::Delete));
    assert!(has(&seen, "Computing…"), "{seen:?}");
    gate.release();
    crate::loads::settle();
    // the results come: the Delete is given in the next frame, with the menu's undo
    run(&mut w, &mut app, vec![]);
    assert_eq!(all(&app), ["a", "b", "c9"]);
    app.menu_q.lock().unwrap().push("undo".into());
    run(&mut w, &mut app, vec![]);
    assert_eq!(all(&app), ["", "b", "c9"], "the Delete came first");
    done(&mut w, &mut app);
    assert_eq!(all(&app), ["a", "b", "c9"]);
}

/// A press and release of the pointer at `spot`, in two frames.
fn press(w: &mut Window, app: &mut App, spot: Pos2) {
    let button = |pressed| egui::Event::PointerButton {
        pos: spot,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    run(w, app, vec![egui::Event::PointerMoved(spot), button(true)]);
    run(w, app, vec![button(false)]);
}

/// A click on the table while keys wait for it does not overtake them: typed into A's
/// editor while the table is computed, `abcdef` and Backspace, then B clicked while they are
/// given; the click is dropped (as on a table that says Computing…), all the keys reach A's
/// editor, and B is left as it was.
#[test]
fn a_click_on_the_table_while_keys_wait_is_dropped() {
    let _still = Still::new();
    let _thread = crate::bases::work::thread_from(0);
    let (_vault, mut app, mut w, rel) = statuses("bases-click-drain");
    use egui::Key::{Backspace, Enter};
    frames(&mut w, &mut app, vec![key(Enter), vec![]]);
    assert!(app.bases[&rel].1.edit.is_some(), "the editor is open");
    let gate = crate::loads::hold();
    app.set_text(Path::new("C.md"), "---\nstatus: c9\n---\nC".into());
    let mut typed: Vec<Vec<egui::Event>> = "abcdef".chars().map(|c| text(&c.to_string())).collect();
    typed.push(key(Backspace));
    frames(&mut w, &mut app, typed);
    gate.release();
    crate::loads::settle();
    let seen = run(&mut w, &mut app, vec![]);
    let b = seen
        .iter()
        .find(|(t, _)| t == "b")
        .map(|(_, r)| r.center())
        .unwrap_or_else(|| panic!("B's status is shown: {seen:?}"));
    press(&mut w, &mut app, b);
    done(&mut w, &mut app);
    run(&mut w, &mut app, key(Enter));
    done(&mut w, &mut app);
    assert_eq!(all(&app), ["aabcde", "b", "c9"]);
}

/// A click in the editor held while the table is computed does not overtake what was typed
/// before it: `x`, a click before the `a` it holds, `y`, Enter give `axy`.
#[test]
fn a_click_in_the_held_editor_while_keys_wait_is_dropped() {
    let _still = Still::new();
    let _thread = crate::bases::work::thread_from(0);
    let (_vault, mut app, mut w, rel) = statuses("bases-click-editor");
    use egui::Key::Enter;
    frames(&mut w, &mut app, vec![key(Enter), vec![]]);
    let gate = crate::loads::hold();
    app.set_text(Path::new("C.md"), "---\nstatus: c9\n---\nC".into());
    let seen = run(&mut w, &mut app, text("x"));
    assert!(has(&seen, "Computing…"), "{seen:?}");
    let (_, editor) = app.base_kept[&rel].live.editor.expect("the editor is held");
    press(
        &mut w,
        &mut app,
        Pos2::new(editor.left() + 3.0, editor.center().y),
    );
    frames(&mut w, &mut app, vec![text("y"), key(Enter)]);
    gate.release();
    done(&mut w, &mut app);
    assert_eq!(all(&app), ["axy", "b", "c9"]);
}

/// Every key a text field understands waits with the rest, not only those listed: `b`,
/// Ctrl+U (which empties the line) and `x` typed into A's editor while the table is
/// computed give `x`.
#[test]
fn every_key_of_a_text_field_waits_in_its_place() {
    let _still = Still::new();
    let _thread = crate::bases::work::thread_from(0);
    let (_vault, mut app, mut w, _rel) = statuses("bases-ctrl-u");
    use egui::Key::{Enter, U};
    frames(&mut w, &mut app, vec![key(Enter), vec![]]);
    let gate = crate::loads::hold();
    app.set_text(Path::new("C.md"), "---\nstatus: c9\n---\nC".into());
    let ctrl_u = vec![egui::Event::Key {
        key: U,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::CTRL,
    }];
    frames(
        &mut w,
        &mut app,
        vec![text("b"), ctrl_u, text("x"), key(Enter)],
    );
    gate.release();
    done(&mut w, &mut app);
    assert_eq!(all(&app), ["x", "b", "c9"]);
}

/// Where a view is computed in the frame (a small vault) nothing waits: a key right after an
/// edit is taken in its own frame.
#[test]
fn in_a_small_vault_a_key_after_an_edit_is_taken_at_once() {
    let _still = Still::new();
    let (_vault, mut app, mut w, rel) = statuses("bases-small-at-once");
    use egui::Key::{ArrowDown, Enter};
    frames(
        &mut w,
        &mut app,
        vec![key(Enter), vec![], text("1"), key(Enter)],
    );
    assert_eq!(all(&app), ["a1", "b", "c"]);
    run(&mut w, &mut app, key(ArrowDown));
    let sel = app.bases[&rel].1.sel.expect("a cell is selected");
    assert_eq!((sel.1).0, 1, "B's row is selected: {sel:?}");
}

/// The release of a press that was given is given, also when keys wait by then: pressed at
/// the end of A's editor while the table is computed (nothing waits yet), `x` typed, the
/// button released, the pointer moved left and `y` typed: no drag is left behind to select
/// what `y` would replace.
#[test]
fn the_release_of_a_press_given_is_given() {
    let _still = Still::new();
    let _thread = crate::bases::work::thread_from(0);
    let (_vault, mut app, mut w, rel) = statuses("bases-release");
    use egui::Key::Enter;
    frames(&mut w, &mut app, vec![key(Enter), vec![]]);
    let gate = crate::loads::hold();
    app.set_text(Path::new("C.md"), "---\nstatus: c9\n---\nC".into());
    let seen = run(&mut w, &mut app, vec![]);
    assert!(has(&seen, "Computing…"), "{seen:?}");
    let (_, editor) = app.base_kept[&rel].live.editor.expect("the editor is held");
    let end = Pos2::new(editor.right() - 3.0, editor.center().y);
    let button = |pressed| egui::Event::PointerButton {
        pos: end,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    run(
        &mut w,
        &mut app,
        vec![egui::Event::PointerMoved(end), button(true)],
    );
    run(&mut w, &mut app, text("x"));
    run(&mut w, &mut app, vec![button(false)]);
    assert!(!w.ctx.input(|i| i.pointer.any_down()), "the button is up");
    let left = Pos2::new(editor.left() + 2.0, editor.center().y);
    frames(
        &mut w,
        &mut app,
        vec![vec![egui::Event::PointerMoved(left)], text("y"), key(Enter)],
    );
    gate.release();
    done(&mut w, &mut app);
    assert_eq!(all(&app), ["axy", "b", "c9"]);
}

/// egui's zoom keys are the app's: they act at once while keys wait for a base.
#[test]
fn zoom_keys_act_at_once_while_keys_wait() {
    let _still = Still::new();
    let _thread = crate::bases::work::thread_from(0);
    let (_vault, mut app, mut w, _rel) = statuses("bases-zoom");
    let gate = crate::loads::hold();
    app.set_text(Path::new("C.md"), "---\nstatus: c9\n---\nC".into());
    let seen = run(&mut w, &mut app, key(egui::Key::ArrowDown));
    assert!(has(&seen, "Computing…"), "{seen:?}");
    let before = w.ctx.zoom_factor();
    let zoom_in = vec![egui::Event::Key {
        key: egui::Key::Equals,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::COMMAND,
    }];
    frames(&mut w, &mut app, vec![zoom_in, vec![]]);
    assert!(w.ctx.zoom_factor() > before, "zoomed in at once");
    gate.release();
    done(&mut w, &mut app);
}
