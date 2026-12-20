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
    (frame_out(app, ctx, events).shapes.iter()).for_each(|s| collect(&s.shape, &mut texts));
    texts
}

/// `window_frame`: all it gave.
pub(super) fn frame_out(
    app: &mut App,
    ctx: &egui::Context,
    events: Vec<egui::Event>,
) -> egui::FullOutput {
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
    out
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

/// The panels of the right sidebar at rest scan no note: the tags are kept until the tags of a
/// note change (PERFPLAN step 2.7), the lines that link until the linking note changes (step
/// 2.8; each was done over all notes every frame before, C1). A keystroke in the body of a note
/// counts no tag; one that writes a tag counts them once. An edit of one linking note finds the
/// lines of that note alone again.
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
    assert_eq!(work.vault_scans - note.vault_scans, 0, "{work:?}");
    let rel = PathBuf::from("Main.md");
    app.apply(Act::StartEdit(rel.clone(), 2, 1), &ctx);
    let rest = at_rest(&mut app, &ctx, 2);
    let typed = |app: &mut App, text: &str| {
        let before = Work::now();
        window_frame(app, &ctx, vec![egui::Event::Text(text.into())]);
        window_frame(app, &ctx, vec![]);
        before.since()
    };
    let work = typed(&mut app, "x");
    assert!(app.core.vault.note(&rel).unwrap().text.contains("#topic.x"));
    assert_eq!(
        work.vault_scans, rest.vault_scans,
        "{work:?}, at rest {rest:?}"
    );
    let work = typed(&mut app, " #new");
    assert!(app.core.vault.tags().contains_key("#new"));
    assert_eq!(work.vault_scans, rest.vault_scans + 1, "{work:?}");
    app.apply(Act::StopEdit(2), &ctx);
    app.right_view = RightView::Backlinks;
    let work = at_rest(&mut app, &ctx, 3);
    // the unlinked mentions are kept for the state of the vault: none at rest already
    assert_eq!(work.vault_scans, note.vault_scans, "{work:?}");
    // (two notes link to "Main")
    assert_eq!(work.link_lines, 0, "{work:?}");
    // one of them edited: its lines alone are found again, once
    let before = Work::now();
    app.set_text(
        Path::new("Linking.md"),
        "A line about [[Main]], edited.\n\nAnd [[Main]] again.".into(),
    );
    for _ in 0..3 {
        window_frame(&mut app, &ctx, vec![]);
    }
    let work = before.since();
    assert_eq!(work.link_lines, 1, "{work:?}");
}

/// A keystroke in a note searches no other note (R2): neither the search of the left
/// sidebar, which searches the edited note again and keeps what it found in the others
/// (PERFPLAN step 2.5), nor the unlinked mentions, which the edited note cannot change (step
/// 2.6; each ran over the whole vault again before, C1).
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
    assert_eq!(more(|w| w.vault_scans), 0, "{work:?}, at rest {rest:?}");
    // the edited note, searched again for the query (the mentions: not at all)
    assert_eq!(more(|w| w.notes_searched), 1, "{work:?}, at rest {rest:?}");
    // (the row of the edited note in the index of Bases takes its times from what the vault
    // knows of its file: PERFPLAN step 1.3)
    assert_eq!(work.file_calls(), 0, "{work:?}, at rest {rest:?}");
}

/// A vault of `n` notes that each have "apple" on a line of their own, and the window with the
/// search panel open (nothing typed yet) and the first note open.
fn apples(name: &str, n: usize) -> (Vault, App) {
    let notes: Vec<(String, Vec<u8>)> = (0..n)
        .map(|i| {
            let text = format!("# Note {i}\n\nAn apple, a pear.\nAnother apple.\n");
            (format!("Note {i:03}.md"), text.into_bytes())
        })
        .collect();
    let files: Vec<(&str, &[u8])> = notes
        .iter()
        .map(|(f, t)| (f.as_str(), t.as_slice()))
        .collect();
    let (vault, mut app) = Vault::open(name, &files);
    app.open(PathBuf::from("Note 000.md"), false);
    app.left = true;
    app.left_view = LeftView::Search;
    (vault, app)
}

/// Each change of the query begins one search of the vault, on a thread where the vault is
/// not small (counted in the frame that begins it), and none follows at rest or for a
/// keystroke in a note, which searches that note alone (PERFPLAN step 2.5; each letter
/// searched the vault in its frame before, and each keystroke in a note once more, C1).
#[test]
fn a_query_is_searched_once_per_change_on_a_thread() {
    let _still = Still::new();
    let _thread = crate::search::in_frame_up_to(0);
    let (_vault, mut app) = apples("counts-search", 30);
    let ctx = egui::Context::default();
    at_rest(&mut app, &ctx, 1);
    for (i, query) in ["a", "ap", "app", "ap", "pear"].into_iter().enumerate() {
        app.search = query.into();
        let before = Work::now();
        window_frame(&mut app, &ctx, vec![]);
        assert_eq!(before.since().vault_scans, 1, "{query}: begun in its frame");
        if i % 2 == 0 {
            // (the next change comes while this one is searched for: it is let go of)
            continue;
        }
        let work = at_rest(&mut app, &ctx, 3);
        assert_eq!(work.vault_scans, 0, "{query}, at rest: {work:?}");
    }
    let rel = PathBuf::from("Note 000.md");
    app.apply(Act::StartEdit(rel.clone(), 2, 1), &ctx);
    at_rest(&mut app, &ctx, 1);
    let before = Work::now();
    window_frame(&mut app, &ctx, vec![egui::Event::Text("x".into())]);
    window_frame(&mut app, &ctx, vec![]);
    let work = before.since();
    assert!(app.core.vault.note(&rel).unwrap().text.contains("pear.x"));
    assert_eq!((work.vault_scans, work.notes_searched), (0, 1), "{work:?}");
}

/// The search panel draws the results in sight (and the first and the last), not all of them
/// (PERFPLAN step 2.5; all were drawn in every frame before, C1).
#[test]
fn the_search_panel_draws_the_results_in_sight() {
    let _still = Still::new();
    let (_vault, mut app) = apples("counts-search-rows", 300);
    app.search = "apple".into();
    let ctx = egui::Context::default();
    // (the results out of sight are measured in the frames the panel asks for)
    for _ in 0..10 {
        window_frame(&mut app, &ctx, vec![]);
    }
    let work = at_rest(&mut app, &ctx, 3);
    // 900 points of a window, some 120 points a result
    assert!(work.search_rows <= 3 * 12, "{work:?}");
    assert!(work.search_rows >= 3 * 5, "{work:?}");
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

/// A frame lays out the blocks that are visible, not the whole note (A1). The reading view
/// and Live Preview draw those in sight (PERFPLAN step 3.3: what fits into the 900 points of
/// the window, a margin, and those Tab reaches; in Live Preview the editor too).
#[test]
fn a_frame_lays_out_the_visible_blocks_only() {
    let _still = Still::new();
    let blocks = 400;
    let text: String = (0..blocks)
        .map(|i| format!("Paragraph {i} with **bold**, `code` and a [[link]].\n\n"))
        .collect();
    for (mode, most) in [(Mode::Live, 60), (Mode::Reading, 60)] {
        let (_vault, mut app) = Vault::open("counts-blocks", &[("Long.md", text.as_bytes())]);
        app.open(PathBuf::from("Long.md"), false);
        app.core.ws.tabs[app.core.ws.active].mode = mode;
        let ctx = egui::Context::default();
        let work = at_rest(&mut app, &ctx, 2);
        assert!(work.blocks <= 2 * most, "{mode:?}: {work:?}");
        assert!(work.blocks >= 2 * 20, "{mode:?}: {work:?}");
    }
}

/// A block out of sight draws nothing, so it starts nothing (PERFPLAN step 3.3): a base far
/// down the note in the reading view runs no view, embedded from its file or written in the
/// note, a drawing there is not rasterised, from the first frame on; scrolled to, they are.
#[test]
fn blocks_out_of_sight_start_nothing() {
    let _still = Still::new();
    let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="800" height="400" viewBox="0 0 800 400"><rect x="10" y="10" width="780" height="380" fill="#38c"/></svg>"##;
    let filler: String = (0..200).map(|i| format!("Paragraph {i}.\n\n")).collect();
    let main = format!(
        "{filler}```base\nviews:\n  - type: table\n    name: Inline\n```\n\n![[a.svg]]\n\n![[Books.base]]\n"
    );
    let (_vault, mut app) = Vault::open(
        "counts-out-of-sight",
        &[
            ("Main.md", main.as_bytes()),
            ("a.svg", svg),
            ("Books.base", BOOKS.as_bytes()),
            ("Book.md", b"---\ntags: [book]\n---\nA book"),
        ],
    );
    app.open(PathBuf::from("Main.md"), false);
    app.core.ws.tabs[app.core.ws.active].mode = Mode::Reading;
    let ctx = egui::Context::default();
    crate::svg::install(&ctx);
    let uri = crate::md::file_uri(&app.core.vault.folder().unwrap().join("a.svg"));
    while !matches!(
        ctx.try_load_bytes(&uri),
        Ok(egui::load::BytesPoll::Ready { .. })
    ) {
        std::thread::yield_now();
    }
    let before = Work::now();
    at_rest(&mut app, &ctx, 3);
    let top = before.since();
    assert_eq!(
        (top.base_runs, top.svg_jobs, top.svg_rasters),
        (0, 0, 0),
        "{top:?}"
    );
    // (the wheel, over the note, to its end)
    let wheel = egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: Vec2::new(0.0, -100_000.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
        modifiers: egui::Modifiers::NONE,
    };
    let before = Work::now();
    window_frame(
        &mut app,
        &ctx,
        vec![egui::Event::PointerMoved(Pos2::new(800.0, 400.0))],
    );
    for _ in 0..30 {
        window_frame(&mut app, &ctx, vec![wheel.clone()]);
    }
    at_rest(&mut app, &ctx, 3);
    let end = before.since();
    assert!(
        end.base_runs > 0 && end.svg_jobs > 0,
        "scrolled to them: {end:?}"
    );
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
    // (the links where the note shows them, not the names in the list of files)
    for (link, shows) in [
        ("Other and", "Words of the other note"),
        ("data.csv in", "first,second"),
    ] {
        let at = md::painted_at(&frame_out(&mut app, &ctx, vec![]).shapes, link);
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

/// A frame of the whole window with `events`: the SVG textures it made (uploaded), and the
/// rectangles it painted SVG textures into, with the width of each texture.
fn svg_frame(
    app: &mut App,
    ctx: &egui::Context,
    events: Vec<egui::Event>,
) -> (usize, Vec<(Rect, usize)>) {
    let time = CLOCK.with(|c| c.replace(c.get() + 1.0 / 60.0));
    let input = egui::RawInput {
        time: Some(time),
        focused: true,
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, SCREEN)),
        events,
        ..Default::default()
    };
    let mut frame = eframe::Frame::_new_kittest();
    let mut out = ctx.run_ui(input, |ui| eframe::App::ui(app, ui, &mut frame));
    let svg = |id: &egui::TextureId| {
        ctx.tex_manager()
            .read()
            .meta(*id)
            .is_some_and(|m| m.name.ends_with(".svg"))
    };
    let made = out
        .textures_delta
        .set
        .iter()
        .filter(|(id, _)| svg(id))
        .count();
    let mut drawn = vec![];
    for s in &out.shapes {
        if let egui::Shape::Rect(r) = &s.shape
            && let Some(b) = &r.brush
            && svg(&b.fill_texture_id)
            && let Some(meta) = ctx.tex_manager().read().meta(b.fill_texture_id)
        {
            drawn.push((r.rect, meta.size[0]));
        }
    }
    out.textures_delta.clear();
    (made, drawn)
}

/// SVG pictures are rasterised on a thread of the pool, at a width rounded up to a step, and
/// drawn scaled to the width they are shown at (PERFPLAN step 2.4; A3: each width of a drag
/// rasterised every picture of the note again in the frame, visible or not). A note opened
/// and read rasterises each picture once. At rest no picture is rasterised or made a texture
/// again; during a drag of the sidebar, where the width of the note follows, none in a frame,
/// and on the thread, ahead, the step above each step the drag reaches, once per picture
/// (dragged back, the rasters of before are drawn again). The test settles the workers each
/// frame: it pins the count of jobs and that none is drawn from a raster narrower than it is
/// shown when the workers keep up, not how soon a raster comes.
#[test]
fn svg_pictures_are_rasterised_once_per_step_and_never_in_a_frame() {
    let _still = Still::new();
    let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="800" height="400" viewBox="0 0 800 400"><rect x="10" y="10" width="780" height="380" fill="#38c"/></svg>"##;
    let (_vault, mut app) = Vault::open(
        "counts-svg",
        &[
            (
                "Main.md",
                b"# Drawings\n\n![[a.svg]]\n\nSome text.\n\n![[b.svg]]\n",
            ),
            ("a.svg", svg),
            ("b.svg", svg),
        ],
    );
    app.open(PathBuf::from("Main.md"), false);
    app.readable = false;
    let ctx = egui::Context::default();
    crate::svg::install(&ctx);
    // (the files are read by egui's loader, on a thread of its own)
    let folder = app.core.vault.folder().unwrap().to_path_buf();
    for f in ["a.svg", "b.svg"] {
        let uri = crate::md::file_uri(&folder.join(f));
        while !matches!(
            ctx.try_load_bytes(&uri),
            Ok(egui::load::BytesPoll::Ready { .. })
        ) {
            std::thread::yield_now();
        }
    }
    // the first frames: each picture's raster
    let before = Work::now();
    let mut made = 0;
    for _ in 0..2 {
        made += svg_frame(&mut app, &ctx, vec![]).0;
    }
    crate::loads::settle();
    let (last, drawn) = svg_frame(&mut app, &ctx, vec![]);
    let first = before.since();
    assert_eq!((made + last, drawn.len()), (2, 2), "both drawn: {drawn:?}");
    assert_eq!((first.svg_jobs, first.svg_rasters), (2, 0), "{first:?}");
    // at rest
    let before = Work::now();
    for _ in 0..3 {
        let (made, drawn) = svg_frame(&mut app, &ctx, vec![]);
        assert_eq!((made, drawn.len()), (0, 2));
    }
    let rest = before.since();
    assert_eq!((rest.svg_jobs, rest.svg_rasters), (0, 0), "{rest:?}");
    // a drag of the left sidebar's edge: 100 points in and out, 4 a frame (within its
    // smallest width: the note's width changes every frame, it is never at rest)
    let button = |pos: Pos2, pressed: bool| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    let mut at = Pos2::new(37.0 + app.left_w, 500.0);
    svg_frame(&mut app, &ctx, vec![egui::Event::PointerMoved(at)]);
    svg_frame(&mut app, &ctx, vec![button(at, true)]);
    let before = Work::now();
    let (mut widths, mut made_in_drag) = (vec![], 0);
    for i in 0..50 {
        at.x += if i < 25 { -4.0 } else { 4.0 };
        let (made, drawn) = svg_frame(&mut app, &ctx, vec![egui::Event::PointerMoved(at)]);
        assert!(made <= 2, "frame {i}: {made} textures made");
        made_in_drag += made;
        assert_eq!(drawn.len(), 2, "frame {i}: drawn {drawn:?}");
        for (rect, px) in &drawn {
            // (the window's scale is 1: a point is a pixel)
            assert!(
                *px as f32 >= rect.width().round(),
                "frame {i}: {rect:?} drawn from {px} pixels"
            );
        }
        widths.push(drawn[0].0.width());
        // (each raster is waited for as a frame of the window would, a little later)
        crate::loads::settle();
    }
    svg_frame(&mut app, &ctx, vec![button(at, false)]);
    let drag = before.since();
    let (narrow, wide) = widths
        .iter()
        .fold((f32::MAX, 0f32), |(a, b), w| (a.min(*w), b.max(*w)));
    assert!(wide - narrow > 90.0, "the width followed: {widths:?}");
    // the steps the widths of the drag fall into, at the window's scale (1): the one it
    // started in was made before
    let mut steps: Vec<u32> = widths
        .iter()
        .map(|w| crate::svg::step(w.round()) as u32)
        .collect();
    steps.sort_unstable();
    steps.dedup();
    assert!(steps.len() >= 2, "a step was crossed: {steps:?}");
    assert_eq!(drag.svg_rasters, 0, "none in a frame: {drag:?}");
    assert_eq!(
        drag.svg_jobs,
        2 * steps.len(),
        "the step above each step reached, once per picture: {drag:?}, steps {steps:?}"
    );
    assert_eq!(made_in_drag, drag.svg_jobs, "a texture per raster");
    // the file changed (the watcher tells): read and rasterised anew, at its new size
    fs::write(
        folder.join("a.svg"),
        br#"<svg xmlns="http://www.w3.org/2000/svg" width="800" height="200"/>"#,
    )
    .unwrap();
    app.take_in(
        vec![notes_core::vault::Effect::FileChanged(PathBuf::from(
            "a.svg",
        ))],
        Some(&ctx),
    );
    let uri = crate::md::file_uri(&folder.join("a.svg"));
    while !matches!(
        ctx.try_load_bytes(&uri),
        Ok(egui::load::BytesPoll::Ready { .. })
    ) {
        std::thread::yield_now();
    }
    svg_frame(&mut app, &ctx, vec![]);
    crate::loads::settle();
    let (_, drawn) = svg_frame(&mut app, &ctx, vec![]);
    let ratio = |r: &(Rect, usize)| (r.0.width() / r.0.height()).round();
    assert_eq!(
        drawn.iter().map(ratio).collect::<Vec<_>>(),
        [4.0, 2.0],
        "{drawn:?}"
    );
}

/// A Mermaid chart is parsed and laid out once per text, not per frame (PERFPLAN step 2.3; A3):
/// neither at rest nor during a drag of the sidebar that scales it to the column.
#[test]
fn a_chart_is_laid_out_once() {
    let _still = Still::new();
    // (a chain from left to right, wider than the column: drawn scaled to it)
    let wide: String = (0..12)
        .map(|i| format!("  N{i}[A node of its own {i}] --> N{}\n", i + 1))
        .collect();
    let note = format!("# Chart\n\n```mermaid\nflowchart LR\n{wide}```\n\nAfter it.\n");
    let (_vault, mut app) = Vault::open("counts-chart", &[("Main.md", note.as_bytes())]);
    app.open(PathBuf::from("Main.md"), false);
    app.readable = false;
    let ctx = egui::Context::default();
    let before = Work::now();
    let work = at_rest(&mut app, &ctx, 3);
    assert_eq!(
        before.since().chart_layouts,
        1,
        "laid out in the first frame"
    );
    assert_eq!(work.chart_layouts, 0, "{work:?}");
    let mut at = Pos2::new(37.0 + app.left_w, 500.0);
    let button = |pos: Pos2, pressed: bool| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    window_frame(&mut app, &ctx, vec![egui::Event::PointerMoved(at)]);
    window_frame(&mut app, &ctx, vec![button(at, true)]);
    let left = app.left_w;
    let before = Work::now();
    for _ in 0..20 {
        at.x -= 4.0;
        window_frame(&mut app, &ctx, vec![egui::Event::PointerMoved(at)]);
    }
    window_frame(&mut app, &ctx, vec![button(at, false)]);
    assert!(app.left_w < left, "the sidebar was dragged");
    assert_eq!(before.since().chart_layouts, 0);
}

/// A frame lays out the messages of the agent's transcript that are visible, not all of them
/// (PERFPLAN step 5, A5): of 400, those in the right sidebar's view, at rest; and measures
/// none at rest.
#[test]
fn a_frame_lays_out_the_visible_messages_only() {
    use crate::agent::transcript::{DRAWN, MEASURED};
    let _still = Still::new();
    let (_vault, mut app) = Vault::open("counts-transcript", &[("A.md", b"a")]);
    let agent = notes_agent::agent_mut(&mut app.core).unwrap();
    agent.session.items = (0..400)
        .map(|i| match i % 2 {
            0 => notes_agent::Item::User(format!("Question {i} about the orchard")),
            _ => notes_agent::Item::Text(format!("Answer {i}: the **apple** and a [[link]].")),
        })
        .collect();
    (app.right, app.right_view) = (true, RightView::Agent);
    let ctx = egui::Context::default();
    // (measured whole: the frames egui asks for)
    at_rest(&mut app, &ctx, 100);
    let (drawn, measured, before) = (DRAWN.get(), MEASURED.get(), Work::now());
    for _ in 0..2 {
        window_frame(&mut app, &ctx, vec![]);
    }
    let (drawn, measured, work) = (
        DRAWN.get() - drawn,
        MEASURED.get() - measured,
        before.since(),
    );
    assert!(drawn <= 2 * 30, "{drawn} rows drawn in 2 frames at rest");
    assert!(drawn >= 2 * 5, "{drawn}");
    assert!(work.blocks <= 2 * 30, "{work:?}");
    assert_eq!(measured, 0);
}
