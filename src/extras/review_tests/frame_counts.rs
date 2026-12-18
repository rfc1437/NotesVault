//! The counts of PERFPLAN.md, step 0: the work a frame of the window does, counted (not
//! timed) through `notes_core::test_hooks::Work`, so that they hold on a busy machine too.
//!
//! Most of them do not hold yet. Each test asserts what the app does today, with the step of
//! the plan that turns the number into its target (0, or bounded by what is visible): that
//! step changes the number here, and the guard then holds for good.
use super::*;
use notes_core::test_hooks::Work;

thread_local! {
    /// the time of the next frame of a test, in seconds
    static CLOCK: std::cell::Cell<f64> = const { std::cell::Cell::new(0.0) };
}

/// The window of these tests: 1400 × 900 points on a screen of 2560 (wider than half of it:
/// the left sidebar is open), with no real time passing between frames.
const SCREEN: Vec2 = Vec2::new(1400.0, 900.0);

/// A frame of the whole window with `events`, 1/60 s after the one before by the test's clock.
pub(crate) fn window_frame(app: &mut App, ctx: &egui::Context, events: Vec<egui::Event>) {
    let time = CLOCK.with(|c| c.replace(c.get() + 1.0 / 60.0));
    let mut input = egui::RawInput {
        time: Some(time),
        focused: true,
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, SCREEN)),
        events,
        ..Default::default()
    };
    input
        .viewports
        .entry(egui::ViewportId::ROOT)
        .or_default()
        .monitor_size = Some(Vec2::new(2560.0, 1600.0));
    let mut frame = eframe::Frame::_new_kittest();
    ctx.run_ui(input, |ui| eframe::App::ui(app, ui, &mut frame))
        .textures_delta
        .clear();
}

/// The clock of the core's tick held still for a test (`AUTOSAVE_NOW`), from before its
/// first edit: an autosave comes only in the frame a test moves it on for (`later`), not
/// in whichever frame a busy machine makes late. Let go when the test ends, however.
struct Still(Instant);

impl Still {
    fn new() -> Still {
        let at = Instant::now();
        AUTOSAVE_NOW.set(Some(at));
        Still(at)
    }

    /// The tick's clock `by` later than where it was held.
    fn later(&self, by: Duration) {
        AUTOSAVE_NOW.set(Some(self.0 + by));
    }
}

impl Drop for Still {
    fn drop(&mut self) {
        AUTOSAVE_NOW.set(None);
    }
}

/// The work of `n` frames without input, after the window has settled.
fn at_rest(app: &mut App, ctx: &egui::Context, n: usize) -> Work {
    for _ in 0..4 {
        window_frame(app, ctx, vec![]);
    }
    let before = Work::now();
    for _ in 0..n {
        window_frame(app, ctx, vec![]);
    }
    before.since()
}

const BOOKS: &str =
    "filters:\n  and:\n    - file.hasTag(\"book\")\nviews:\n  - type: table\n    name: Books\n";

/// A small vault: the note "Main" embeds a note, a `.base` file and a base of its own, and is
/// linked from two notes and named without a link in a third.
fn vault(name: &str) -> (Vault, App) {
    let main = "# Main\n\nSome text with [[Other]] and #topic.\n\n![[Other]]\n\n![[Books.base]]\n\n```base\nviews:\n  - type: table\n    name: Inline\n```\n\nThe last paragraph.";
    let (vault, mut app) = Vault::open(
        name,
        &[
            ("Main.md", main.as_bytes()),
            ("Other.md", b"Other text, back to [[Main]]."),
            (
                "Linking.md",
                b"A line about [[Main]].\n\nAnd [[Main]] again.",
            ),
            ("Naming.md", b"Main is named here, with no link."),
            ("Book.md", b"---\ntags: [book]\n---\nA book #topic"),
            ("Books.base", BOOKS.as_bytes()),
        ],
    );
    app.open(PathBuf::from("Main.md"), false);
    (vault, app)
}

/// Drawing touches no file (R1): no read, no look at a file, no write. Today each frame
/// reads the embedded note and the embedded `.base` file again (A4).
#[test]
fn a_frame_at_rest_touches_no_file() {
    let _still = Still::new();
    for mode in [Mode::Live, Mode::Reading] {
        let (_vault, mut app) = vault("counts-rest");
        app.core.ws.tabs[app.core.ws.active].mode = mode;
        let ctx = egui::Context::default();
        let work = at_rest(&mut app, &ctx, 3);
        // PERFPLAN step 1 (1.1, 1.2): 0 reads
        assert_eq!(work.reads, 2 * 3, "{mode:?}: {work:?}");
        assert_eq!((work.stats, work.writes), (0, 0), "{mode:?}: {work:?}");
    }
}

/// A base shown and not changed is not computed again (R2). Today each frame runs both
/// bases of the note, parses their YAML again and scans the properties of every row of the
/// vault for their menus (B1).
#[test]
fn a_base_at_rest_is_not_run_again() {
    let _still = Still::new();
    let (_vault, mut app) = vault("counts-base");
    let ctx = egui::Context::default();
    let work = at_rest(&mut app, &ctx, 3);
    // PERFPLAN step 2.1: 0 runs, 0 parses, 0 scans of the properties
    assert_eq!(
        (work.base_runs, work.base_parses, work.vault_scans),
        (2 * 3, 2 * 3, 2 * 3),
        "{work:?}"
    );
    // a base in its own tab: run, and the properties of all rows scanned for its menus (B1)
    app.open(PathBuf::from("Books.base"), false);
    let work = at_rest(&mut app, &ctx, 3);
    // PERFPLAN step 2.1: 0 and 0
    assert_eq!((work.base_runs, work.vault_scans), (3, 3), "{work:?}");
    assert_eq!(work.file_calls(), 0, "{work:?}");
}

/// The panels of the right sidebar at rest: the tags are counted over every note each frame,
/// the lines that link are searched in each linking note each frame (C1).
#[test]
fn the_panels_at_rest_scan_no_note() {
    let _still = Still::new();
    let (_vault, mut app) = vault("counts-panels");
    let ctx = egui::Context::default();
    // (what the note itself costs, its embedded bases: `a_base_at_rest_is_not_run_again`)
    app.right = false;
    let note = at_rest(&mut app, &ctx, 3);
    app.right = true;
    app.right_view = RightView::Tags;
    let work = at_rest(&mut app, &ctx, 3);
    // PERFPLAN step 2.7: 0
    assert_eq!(work.vault_scans - note.vault_scans, 3, "{work:?}");
    app.right_view = RightView::Backlinks;
    let work = at_rest(&mut app, &ctx, 3);
    // the unlinked mentions are kept for the state of the vault: none at rest already
    assert_eq!(work.vault_scans, note.vault_scans, "{work:?}");
    // PERFPLAN step 2.8: 0 (two notes link to "Main")
    assert_eq!(work.link_lines, 2 * 3, "{work:?}");
}

/// A keystroke in a note searches no other note (R2): neither the search of the left
/// sidebar nor the unlinked mentions, which the edited note cannot change. Today each runs
/// over the whole vault again (C1), and the index of Bases looks at the file of the note (B2).
#[test]
fn a_keystroke_scans_no_vault() {
    let _still = Still::new();
    let (_vault, mut app) = vault("counts-keystroke");
    let ctx = egui::Context::default();
    let rel = PathBuf::from("Main.md");
    app.left = true;
    app.left_view = LeftView::Search;
    app.search = "text".into();
    app.right = true;
    app.right_view = RightView::Backlinks;
    app.apply(Act::StartEdit(rel.clone(), 2, 1), &ctx);
    let rest = at_rest(&mut app, &ctx, 2);
    let before = Work::now();
    window_frame(&mut app, &ctx, vec![egui::Event::Text("x".into())]);
    window_frame(&mut app, &ctx, vec![]);
    let work = before.since();
    assert!(
        app.core
            .vault
            .note(&rel)
            .unwrap()
            .text
            .contains("Some text with [[Other]] and #topic.x"),
        "the key was typed into the note"
    );
    // (beyond what the same two frames do at rest: `a_frame_at_rest_touches_no_file`,
    // `a_base_at_rest_is_not_run_again`)
    let more = |of: fn(&Work) -> usize| of(&work) - of(&rest);
    // PERFPLAN steps 2.5 and 2.6: 0 (one search, one search for unlinked mentions)
    assert_eq!(more(|w| w.vault_scans), 2, "{work:?}, at rest {rest:?}");
    // PERFPLAN step 1.3: 0 (the row of the edited note in the index of Bases)
    assert_eq!(more(|w| w.stats), 1, "{work:?}, at rest {rest:?}");
    assert_eq!(
        (more(|w| w.reads), work.writes),
        (0, 0),
        "{work:?}, at rest {rest:?}"
    );
}

/// Autosave writes from the frame's tick (D2): it reads the file (whether another program
/// changed it), writes it and keeps a snapshot of it, on the UI thread.
#[test]
fn autosave_touches_no_file_in_a_frame() {
    let still = Still::new();
    let (vault, mut app) = vault("counts-autosave");
    let ctx = egui::Context::default();
    let rel = PathBuf::from("Main.md");
    at_rest(&mut app, &ctx, 1);
    app.set_text(&rel, "# Main\n\nchanged".into());
    window_frame(&mut app, &ctx, vec![]);
    assert_ne!(
        fs::read_to_string(vault.0.join(&rel)).unwrap(),
        "# Main\n\nchanged",
        "not saved before its frame"
    );
    still.later(Duration::from_secs(60));
    let before = Work::now();
    window_frame(&mut app, &ctx, vec![]);
    let work = before.since();
    assert_eq!(
        fs::read_to_string(vault.0.join(&rel)).unwrap(),
        "# Main\n\nchanged"
    );
    // PERFPLAN step 4.2: 0, 0 and 0 (the save goes to a worker). The read is the check
    // whether another program changed the file; the writes are the note, the folder of its
    // snapshots and the first snapshot; the looks are the row of the saved note in the index
    // of Bases and the snapshot folders (where they are, whether they are folders of their own).
    assert_eq!((work.reads, work.stats, work.writes), (1, 8, 3), "{work:?}");
}

/// A file the app shows nothing of, and a workbook that could not be read: their views
/// look at the file (its size, for what they say of it) in every frame (E1).
#[test]
fn a_file_view_at_rest_touches_no_file() {
    let _still = Still::new();
    for file in ["Blob.xyz", "Broken.xlsx"] {
        let (_vault, mut app) = Vault::open("counts-file-view", &[(file, b"no such content")]);
        app.open(PathBuf::from(file), false);
        let ctx = egui::Context::default();
        let work = at_rest(&mut app, &ctx, 3);
        // PERFPLAN step 1.4: 0
        assert_eq!(work.stats, 3, "{file}: {work:?}");
        assert_eq!((work.reads, work.writes), (0, 0), "{file}: {work:?}");
    }
}

/// A frame lays out the blocks that are visible, not the whole note (A1). Today every block
/// of the note is drawn in every frame, in Live Preview and in the reading view (which
/// counts the blank lines between the paragraphs as blocks of their own).
#[test]
fn a_frame_lays_out_the_visible_blocks_only() {
    let _still = Still::new();
    let blocks = 400;
    let text: String = (0..blocks)
        .map(|i| format!("Paragraph {i} with **bold**, `code` and a [[link]].\n\n"))
        .collect();
    for (mode, drawn) in [(Mode::Live, blocks), (Mode::Reading, 2 * blocks + 1)] {
        let (_vault, mut app) = Vault::open("counts-blocks", &[("Long.md", text.as_bytes())]);
        app.open(PathBuf::from("Long.md"), false);
        app.core.ws.tabs[app.core.ws.active].mode = mode;
        let ctx = egui::Context::default();
        let work = at_rest(&mut app, &ctx, 2);
        // PERFPLAN step 3.3: what fits into the 900 points of the window, and a margin
        assert_eq!(work.blocks, 2 * drawn, "{mode:?}: {work:?}");
    }
}
