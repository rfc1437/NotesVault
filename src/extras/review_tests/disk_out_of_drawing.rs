//! What a frame shows of the files of the vault comes from memory, or from a thread that
//! read them (PERFPLAN.md, step 1): an embedded note as the vault holds it, an embedded base
//! and a file view read once and kept until the file changes. The counts are in
//! `frame_counts`; these are about what is shown.
use super::links_and_titles::Window;
use super::*;

/// The texts a frame of the whole app painted.
fn painted(w: &mut Window, app: &mut App) -> Vec<String> {
    w.run(app, vec![]).into_iter().map(|(t, _)| t).collect()
}

/// The texts painted once what the frames before asked to be read is read.
fn settled(w: &mut Window, app: &mut App) -> Vec<String> {
    painted(w, app);
    crate::loads::settle();
    painted(w, app);
    painted(w, app)
}

/// An embedded note shows what the vault holds of it: an edit typed into it and not saved
/// yet too, in Live Preview and in the reading view.
#[test]
fn an_embedded_note_shows_the_edit_not_saved_yet() {
    let _still = Still::new();
    for mode in [Mode::Live, Mode::Reading] {
        let (vault, mut app) = Vault::open(
            "embed-unsaved",
            &[
                ("Main.md", b"# Main\n\n![[Other]]\n"),
                ("Other.md", b"As on disk"),
            ],
        );
        app.open(PathBuf::from("Main.md"), false);
        app.core.ws.tabs[app.core.ws.active].mode = mode;
        app.set_text(Path::new("Other.md"), "Typed here".into());
        let mut w = Window::new();
        let seen = settled(&mut w, &mut app);
        assert!(
            seen.iter().any(|t| t == "Typed here") && !seen.iter().any(|t| t == "As on disk"),
            "{mode:?}: {seen:?}"
        );
        assert_eq!(
            fs::read_to_string(vault.0.join("Other.md")).unwrap(),
            "As on disk",
            "not saved meanwhile"
        );
    }
}

/// A `.base` file embedded in a note is read on a thread of its own: the place says that it
/// is loading until then, and shows the base once it is read. It is kept as read while the
/// file does not change (a write by another program is not seen before it is told of), and
/// read anew once the watcher reports the change, after "Reload vault", and after a rescan
/// that finds it changed (a pull).
#[test]
fn an_embedded_base_is_read_once_and_again_when_it_changes() {
    let _still = Still::new();
    let base = |name: &str| format!("views:\n  - type: table\n    name: {name}\n");
    let (vault, mut app) = Vault::open(
        "embed-base",
        &[
            ("Main.md", b"# Main\n\n![[Books.base]]\n"),
            ("Books.base", base("Shelf").as_bytes()),
        ],
    );
    app.open(PathBuf::from("Main.md"), false);
    let mut w = Window::new();
    let gate = crate::loads::hold();
    let first = painted(&mut w, &mut app);
    assert!(first.iter().any(|t| t == "Loading…"), "{first:?}");
    gate.release();
    let seen = settled(&mut w, &mut app);
    assert!(
        seen.iter().any(|t| t.contains("Shelf")) && !seen.iter().any(|t| t == "Loading…"),
        "{seen:?}"
    );
    let shows = |w: &mut Window, app: &mut App, now: &str, was: &str| {
        let seen = settled(w, app);
        assert!(
            seen.iter().any(|t| t.contains(now)) && !seen.iter().any(|t| t.contains(was)),
            "{now}: {seen:?}"
        );
    };
    let file = vault.0.join("Books.base");
    fs::write(&file, base("Stack")).unwrap();
    shows(&mut w, &mut app, "Shelf", "Stack");
    let ctx = w.ctx.clone();
    assert!(!app.outside_change(Path::new("Books.base"), &ctx));
    shows(&mut w, &mut app, "Stack", "Shelf");
    // "Reload vault"
    fs::write(&file, base("Heap of books")).unwrap();
    app.run_cmd(Command::Reload);
    shows(&mut w, &mut app, "Heap of books", "Stack");
    // a rescan that finds it changed (as after a pull)
    fs::write(&file, base("Pile")).unwrap();
    app.rescan();
    shows(&mut w, &mut app, "Pile", "Heap of books");
}

/// A text file embedded in a note: loading first, in the room it may take, then its lines,
/// counted from the lines shown. A change reported by the watcher reads it anew, in the room
/// it took: the text below it does not move, while it loads nor after.
#[test]
fn an_embedded_text_file_loads_and_follows_its_file() {
    let _still = Still::new();
    let (vault, mut app) = Vault::open(
        "embed-text",
        &[
            ("Main.md", b"# Main\n\n![[data.txt]]\n\nBelow it"),
            ("data.txt", b"one\ntwo\nthree\n"),
        ],
    );
    app.open(PathBuf::from("Main.md"), false);
    let mut w = Window::new();
    let at = |shown: &[(String, Rect)], text: &str| {
        shown
            .iter()
            .find(|(t, _)| t == text)
            .map(|(_, r)| r.top())
            .unwrap_or_else(|| panic!("{text} is not shown: {shown:?}"))
    };
    let gate = crate::loads::hold();
    let first = w.run(&mut app, vec![]);
    let (loading, below) = (at(&first, "Loading…"), at(&first, "Below it"));
    assert!(below - loading >= 360.0, "{loading} {below}");
    gate.release();
    let seen = settled(&mut w, &mut app);
    assert!(
        seen.iter().any(|t| t == "two") && seen.iter().any(|t| t.contains("3 lines")),
        "{seen:?}"
    );
    let below = at(&w.run(&mut app, vec![]), "Below it");
    fs::write(vault.0.join("data.txt"), "one\nfive\nsix\n").unwrap();
    let ctx = w.ctx.clone();
    let gate = crate::loads::hold();
    app.outside_change(Path::new("data.txt"), &ctx);
    let reading = w.run(&mut app, vec![]);
    assert!(reading.iter().any(|(t, _)| t == "Loading…"), "{reading:?}");
    assert_eq!(at(&reading, "Below it"), below, "while it is read again");
    gate.release();
    settled(&mut w, &mut app);
    let read = w.run(&mut app, vec![]);
    assert!(read.iter().any(|(t, _)| t == "five"), "{read:?}");
    assert_eq!(at(&read, "Below it"), below, "once read again");
}

/// Two views of one base embedded in a note, of different heights, each keep their own room
/// while the base is read again: the text below each does not move.
#[test]
fn two_views_of_a_base_keep_their_own_room_while_it_is_read_again() {
    let _still = Still::new();
    let base =
        "views:\n  - type: table\n    name: Few\n    limit: 1\n  - type: table\n    name: All\n";
    let (_vault, mut app) = Vault::open(
        "embed-views",
        &[
            (
                "Main.md",
                b"# Main\n\n![[Books.base#Few]]\n\nBetween\n\n![[Books.base#All]]\n\nBelow it",
            ),
            ("Books.base", base.as_bytes()),
            ("A.md", b"a"),
            ("B.md", b"b"),
            ("C.md", b"c"),
            ("D.md", b"d"),
            ("E.md", b"e"),
            ("F.md", b"f"),
        ],
    );
    app.open(PathBuf::from("Main.md"), false);
    let mut w = Window::new();
    let at = |shown: &[(String, Rect)], text: &str| {
        shown
            .iter()
            .find(|(t, _)| t == text)
            .map(|(_, r)| r.top())
            .unwrap_or_else(|| panic!("{text} is not shown: {shown:?}"))
    };
    settled(&mut w, &mut app);
    let shown = w.run(&mut app, vec![]);
    let (top, between, below) = (
        at(&shown, "Main"),
        at(&shown, "Between"),
        at(&shown, "Below it"),
    );
    assert!(
        below - between > between - top + 40.0,
        "views of one height: {shown:?}"
    );
    let ctx = w.ctx.clone();
    let gate = crate::loads::hold();
    app.outside_change(Path::new("Books.base"), &ctx);
    let reading = w.run(&mut app, vec![]);
    assert_eq!(
        reading.iter().filter(|(t, _)| t == "Loading…").count(),
        2,
        "{reading:?}"
    );
    assert_eq!(
        at(&reading, "Between"),
        between,
        "below the first, while read again"
    );
    assert_eq!(
        at(&reading, "Below it"),
        below,
        "below the second, while read again"
    );
    gate.release();
    settled(&mut w, &mut app);
    let read = w.run(&mut app, vec![]);
    assert_eq!(
        (at(&read, "Between"), at(&read, "Below it")),
        (between, below)
    );
}

/// A note without a base asks nothing of the index of Bases: it is made only when a base is
/// drawn (PERFPLAN step 1.3).
#[test]
fn the_index_of_bases_is_made_only_for_a_base_drawn() {
    let _still = Still::new();
    let (_vault, mut app) = Vault::open(
        "index-on-demand",
        &[("Plain.md", b"# Plain\n\nNo base here."), ("B.md", b"b")],
    );
    app.open(PathBuf::from("Plain.md"), false);
    let mut w = Window::new();
    let before = BASE_INDEX_ROWS.get();
    for mode in [Mode::Live, Mode::Reading] {
        app.core.ws.tabs[app.core.ws.active].mode = mode;
        settled(&mut w, &mut app);
    }
    assert_eq!(BASE_INDEX_ROWS.get(), before);
}

/// The clock of the core's tick held still (as `frame_counts` does): no autosave comes in
/// the middle of a test.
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
