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
    painted(app, ctx, events);
}

/// `window_frame`, and the texts it painted with their places.
fn painted(app: &mut App, ctx: &egui::Context, events: Vec<egui::Event>) -> Vec<(String, Rect)> {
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
    app.base_keys_hook(ctx, &mut input);
    let mut frame = eframe::Frame::_new_kittest();
    let mut out = ctx.run_ui(input, |ui| eframe::App::ui(app, ui, &mut frame));
    out.textures_delta.clear();
    let mut texts = vec![];
    fn collect(shape: &egui::Shape, texts: &mut Vec<(String, Rect)>) {
        match shape {
            egui::Shape::Text(t) => {
                texts.push((t.galley.text().to_string(), t.visual_bounding_rect()))
            }
            egui::Shape::Vec(v) => v.iter().for_each(|s| collect(s, texts)),
            _ => {}
        }
    }
    out.shapes
        .iter()
        .for_each(|s| collect(&s.shape, &mut texts));
    texts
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

/// The work of `n` frames without input, after the window has settled: also what it reads
/// on threads of its own (`loads::settle`) is there.
fn at_rest(app: &mut App, ctx: &egui::Context, n: usize) -> Work {
    for _ in 0..2 {
        window_frame(app, ctx, vec![]);
    }
    crate::loads::settle();
    for _ in 0..2 {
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

/// Drawing touches no file (R1): no read, no look at a file, no write. The embedded note
/// comes from the vault's memory, the embedded `.base` file is read once on a thread of its
/// own (PERFPLAN step 1.1, 1.2): neither the first frames nor those at rest read anything.
#[test]
fn a_frame_at_rest_touches_no_file() {
    let _still = Still::new();
    for mode in [Mode::Live, Mode::Reading] {
        let (_vault, mut app) = vault("counts-rest");
        app.core.ws.tabs[app.core.ws.active].mode = mode;
        let ctx = egui::Context::default();
        let before = Work::now();
        let work = at_rest(&mut app, &ctx, 3);
        assert_eq!(work.file_calls(), 0, "{mode:?}: {work:?}");
        let all = before.since();
        assert_eq!(
            all.file_calls(),
            0,
            "{mode:?}, from the first frame: {all:?}"
        );
    }
}

/// A base shown and not changed is not computed again (R2): neither the bases of a note nor
/// one in its own tab is run, read from its YAML or scanned for the properties of its menus
/// in a frame at rest (PERFPLAN step 2.1; each frame did all three before, B1). A keystroke
/// in the body of the note changes no row of the index, and runs no base either.
#[test]
fn a_base_at_rest_is_not_run_again() {
    let _still = Still::new();
    let (_vault, mut app) = vault("counts-base");
    let ctx = egui::Context::default();
    let work = at_rest(&mut app, &ctx, 3);
    assert_eq!(
        (work.base_runs, work.base_parses, work.vault_scans),
        (0, 0, 0),
        "{work:?}"
    );
    // typed into the body: the row of the note in the index is what it was
    let rel = PathBuf::from("Main.md");
    app.apply(Act::StartEdit(rel.clone(), 2, 1), &ctx);
    at_rest(&mut app, &ctx, 1);
    let before = Work::now();
    window_frame(&mut app, &ctx, vec![egui::Event::Text("x".into())]);
    window_frame(&mut app, &ctx, vec![]);
    let work = before.since();
    assert!(app.core.vault.note(&rel).unwrap().text.contains("#topic.x"));
    assert_eq!((work.base_runs, work.base_parses), (0, 0), "{work:?}");
    app.apply(Act::StopEdit(2), &ctx);
    // a base in its own tab
    app.open(PathBuf::from("Books.base"), false);
    let work = at_rest(&mut app, &ctx, 3);
    assert_eq!((work.base_runs, work.vault_scans), (0, 0), "{work:?}");
    assert_eq!(work.file_calls(), 0, "{work:?}");
    // the same in a large vault, where the views and the properties of the menus are
    // computed on a thread (counted where they are begun): once per change, none at rest
    let _thread = crate::bases::work::thread_from(0);
    app.set_text(
        Path::new("Book.md"),
        "---\ntags: [book, read]\n---\nA book #topic".into(),
    );
    let before = Work::now();
    for _ in 0..3 {
        window_frame(&mut app, &ctx, vec![]);
        crate::loads::settle();
    }
    let change = before.since();
    assert_eq!((change.base_runs, change.vault_scans), (1, 1), "{change:?}");
    let work = at_rest(&mut app, &ctx, 3);
    assert_eq!((work.base_runs, work.vault_scans), (0, 0), "{work:?}");
    app.open(PathBuf::from("Main.md"), false);
    let work = at_rest(&mut app, &ctx, 3);
    assert_eq!(
        (work.base_runs, work.base_parses, work.vault_scans),
        (0, 0, 0),
        "{work:?}"
    );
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
    // (the row of the edited note in the index of Bases takes its times from what the vault
    // knows of its file: PERFPLAN step 1.3)
    assert_eq!(work.file_calls(), 0, "{work:?}, at rest {rest:?}");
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
    // snapshots and the first snapshot; the looks are the size and times of the saved file
    // (what the vault knows of it, `Vault::file_facts`) and the snapshot folders (where they
    // are, whether they are folders of their own).
    assert_eq!((work.reads, work.stats, work.writes), (1, 8, 3), "{work:?}");
}

/// The view of a file that is no note reads it on a thread of its own, and says what it is
/// from what that found (a file the app shows nothing of, a workbook that could not be read:
/// its size): no frame touches the file, the first neither (PERFPLAN step 1.4, E1). Nor does
/// the page of an HTML file, whose address follows what the vault knows of the file (A4).
#[test]
fn a_file_view_at_rest_touches_no_file() {
    let _still = Still::new();
    let docx = notes_core::content::docx::fixture::sample();
    let xlsx = notes_core::content::sheets::fixture::xlsx(&[("One", &[&["a", "b"], &["1", "2"]])]);
    for (file, bytes) in [
        ("Blob.xyz", &b"no such content"[..]),
        ("Broken.xlsx", b"no such content"),
        ("Book.xlsx", &xlsx),
        ("table.csv", b"a,b\n1,2\n"),
        ("data.json", b"{\"a\": [1, 2]}"),
        ("Letter.docx", &docx),
        ("Page.html", b"<p>a page</p>"),
    ] {
        let (_vault, mut app) = Vault::open("counts-file-view", &[(file, bytes)]);
        app.open(PathBuf::from(file), false);
        let ctx = egui::Context::default();
        let before = Work::now();
        let work = at_rest(&mut app, &ctx, 3);
        assert_eq!(work.file_calls(), 0, "{file}: {work:?}");
        let all = before.since();
        assert_eq!(all.file_calls(), 0, "{file}, from the first frame: {all:?}");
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

/// A link hovered shows the preview of what it leads to, and no frame touches a file for it:
/// a note comes from the vault's memory, another file is read on a thread (PERFPLAN step 1.1).
#[test]
fn a_hover_preview_touches_no_file() {
    let _still = Still::new();
    let (_vault, mut app) = Vault::open(
        "counts-hover",
        &[
            ("Main.md", b"Text with [[Other]] and [[data.csv]] in it.\n"),
            ("Other.md", b"Words of the other note"),
            ("data.csv", b"first,second\n"),
        ],
    );
    app.open(PathBuf::from("Main.md"), false);
    app.core.ws.tabs[app.core.ws.active].mode = Mode::Reading;
    let ctx = egui::Context::default();
    at_rest(&mut app, &ctx, 1);
    for (link, shows) in [
        ("Other", "Words of the other note"),
        ("data.csv", "first,second"),
    ] {
        let shown = painted(&mut app, &ctx, vec![]);
        let at = shown
            .iter()
            .filter(|(t, _)| t == link)
            .max_by(|a, b| a.1.left().total_cmp(&b.1.left()))
            .unwrap_or_else(|| panic!("{link} is not shown: {shown:?}"))
            .1
            .center();
        let before = Work::now();
        window_frame(&mut app, &ctx, vec![egui::Event::PointerMoved(at)]);
        // (a tooltip waits for the pointer to stand still a moment)
        for _ in 0..45 {
            window_frame(&mut app, &ctx, vec![]);
        }
        crate::loads::settle();
        window_frame(&mut app, &ctx, vec![]);
        let seen = painted(&mut app, &ctx, vec![]);
        assert!(seen.iter().any(|(t, _)| t == shows), "{link}: {seen:?}");
        let work = before.since();
        assert_eq!(work.file_calls(), 0, "{link}: {work:?}");
    }
}
