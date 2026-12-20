//! The benchmark of PERFPLAN.md (step 0): milliseconds on the reference vault and the
//! reference complex note (`reference`), on request only. Run it in a release build:
//!
//! ```sh
//! cargo test --release --features timing-tests --bin notes-vault perf_bench -- --ignored --nocapture
//! ```
//!
//! `NV_BENCH_NOTES` sets the number of notes (4000 without), `NV_BENCH_SECTIONS` the length
//! of the complex note (30 sections without: some 740 lines, 100 KB). Each scenario drives frames of
//! the whole window as the tests do (`eframe::App::ui` in `egui::Context::run_ui`), on the
//! app's own fonts and picture loaders, and times each frame: the window's drawing and
//! egui's tessellation, which is the program's part of a frame (painting on the GPU is not
//! in it). The work counted per frame (`notes_core::test_hooks::Work`) is shown beside.
//! Commands that are no frame (opening the vault, a rescan, a save, a rename) are timed
//! as they run in the frame that asks for them.
use super::*;
use notes_core::test_hooks::Work;

mod agent;
mod reference;
mod tools;

/// The window of the benchmark: 1600 × 1000 points, the left sidebar open.
const SCREEN: Vec2 = Vec2::new(1600.0, 1000.0);

struct Bench {
    app: App,
    ctx: egui::Context,
    time: f64,
    rows: Vec<String>,
}

impl Bench {
    /// One frame with `events`; its time in milliseconds.
    fn frame(&mut self, events: Vec<egui::Event>) -> f64 {
        self.time += 1.0 / 60.0;
        let mut input = egui::RawInput {
            time: Some(self.time),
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
        let start = Instant::now();
        let mut out = self
            .ctx
            .run_ui(input, |ui| eframe::App::ui(&mut self.app, ui, &mut frame));
        let shapes = std::mem::take(&mut out.shapes);
        let _ = self.ctx.tessellate(shapes, out.pixels_per_point);
        let ms = start.elapsed().as_secs_f64() * 1000.0;
        out.textures_delta.clear();
        ms
    }

    /// `n` frames, the events of frame `i` from `events(i)`: one row of the table.
    fn frames(
        &mut self,
        name: &str,
        n: usize,
        mut events: impl FnMut(usize, &mut App) -> Vec<egui::Event>,
    ) -> Vec<f64> {
        let before = Work::now();
        let times: Vec<f64> = (0..n)
            .map(|i| {
                let ev = events(i, &mut self.app);
                self.frame(ev)
            })
            .collect();
        self.row(name, &times, Some(before.since()));
        times
    }

    /// Frames until the pictures, drawings and pages are loaded (the loaders work on threads
    /// of their own), and the files the views read (`loads::settle`): not measured.
    fn settle(&mut self) {
        for _ in 0..30 {
            self.frame(vec![]);
            crate::loads::settle();
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn row(&mut self, name: &str, times: &[f64], work: Option<Work>) {
        let mut sorted = times.to_vec();
        sorted.sort_by(f64::total_cmp);
        let at = |q: f64| sorted[((sorted.len() - 1) as f64 * q).round() as usize];
        let per = |n: usize| n as f64 / times.len() as f64;
        let work = work.map_or(String::new(), |w| {
            format!(
                "files {:.1} · scans {:.1} · link lines {:.0} · base runs {:.1} · blocks {:.0}",
                per(w.file_calls()),
                per(w.vault_scans),
                per(w.link_lines),
                per(w.base_runs),
                per(w.blocks)
            )
        });
        let line = format!(
            "| {name} | {} | {:.2} | {:.2} | {:.2} | {work} |",
            times.len(),
            at(0.5),
            at(0.95),
            sorted[sorted.len() - 1]
        );
        println!("{line}");
        self.rows.push(line);
    }

    /// A command that is no frame, run once and timed.
    fn once(&mut self, name: &str, run: impl FnOnce(&mut App)) {
        let before = Work::now();
        let start = Instant::now();
        run(&mut self.app);
        let ms = start.elapsed().as_secs_f64() * 1000.0;
        self.row(name, &[ms], Some(before.since()));
    }

    fn mode(&mut self, mode: Mode) {
        let active = self.app.core.ws.active;
        self.app.core.ws.tabs[active].mode = mode;
    }

    /// Drag the left sidebar's edge 120 points in and out again, 4 points a frame.
    fn drag_sidebar(&mut self, name: &str) {
        let button = |pos: Pos2, pressed: bool| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let mut at = Pos2::new(37.0 + self.app.left_w, 500.0);
        self.frame(vec![egui::Event::PointerMoved(at)]);
        self.frame(vec![button(at, true)]);
        self.frames(name, 60, |i, _| {
            at.x += if i < 30 { -4.0 } else { 4.0 };
            vec![egui::Event::PointerMoved(at)]
        });
        self.frame(vec![button(at, false)]);
        self.frame(vec![]);
    }

    /// Wheel 40 frames down by 60 points a frame, then back up.
    fn scroll(&mut self, name: &str) {
        self.scroll_by(name, 60.0);
    }

    /// Wheel 40 frames down by `by` points a frame, then back up.
    fn scroll_by(&mut self, name: &str, by: f32) {
        let wheel = |dy: f32| egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: Vec2::new(0.0, dy),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
            modifiers: Modifiers::NONE,
        };
        let centre = Pos2::new(1000.0, 500.0);
        self.frame(vec![egui::Event::PointerMoved(centre)]);
        self.frames(name, 40, |_, _| vec![wheel(-by)]);
        for _ in 0..40 {
            self.frame(vec![wheel(by)]);
        }
        for _ in 0..30 {
            self.frame(vec![]);
        }
    }

    /// 30 keystrokes, a frame each, into the block of `line`.
    fn typing(&mut self, name: &str, rel: &Path, line: usize) {
        let ctx = self.ctx.clone();
        self.app
            .apply(Act::StartEdit(rel.to_path_buf(), line, 1), &ctx);
        for _ in 0..4 {
            self.frame(vec![]);
        }
        self.frames(name, 30, |_, _| vec![egui::Event::Text("a".into())]);
        let ctx = self.ctx.clone();
        self.app.apply(Act::StopEdit(line), &ctx);
        self.frame(vec![]);
    }
}

#[test]
#[ignore = "a benchmark: cargo test --release --features timing-tests --bin notes-vault perf_bench -- --ignored --nocapture"]
fn perf_bench() {
    let number = |name: &str, or: usize| {
        std::env::var(name)
            .ok()
            .and_then(|n| n.parse().ok())
            .unwrap_or(or)
    };
    let notes = number("NV_BENCH_NOTES", 4000);
    let dir = notes_core::test_hooks::TestDir::new("nv-bench");
    let start = Instant::now();
    let made = reference::make(&dir, notes, number("NV_BENCH_SECTIONS", 30));
    println!(
        "reference vault: {} notes, the complex note {} lines, {} KB; made in {:.1} s ({})",
        made.notes,
        made.lines,
        made.bytes / 1024,
        start.elapsed().as_secs_f64(),
        if cfg!(debug_assertions) {
            "a debug build: these times say nothing"
        } else {
            "release build"
        }
    );
    println!("| scenario | frames | median ms | p95 ms | max ms | per frame |");
    println!("|---|---:|---:|---:|---:|---|");
    // (the settings stay the test's: autosave waits for the bench's own row below)
    AUTOSAVE_NOW.set(Some(Instant::now()));
    let ctx = egui::Context::default();
    install_fonts(&ctx);
    ctx.options_mut(|o| o.max_passes = crate::sight::PASSES.try_into().unwrap());
    crate::svg::install(&ctx);
    apply_theme(&ctx, false);
    let mut b = Bench {
        app: App::new(),
        ctx,
        time: 0.0,
        rows: vec![],
    };
    let vault = dir.to_path_buf();
    b.once("open the vault", |app| {
        app.open_vault(vault);
    });
    *b.app.core.vault.watch_mut() = None;
    b.app.right = false;
    b.frame(vec![]);
    b.frame(vec![]);

    // ---- the reference note ----
    let reference = PathBuf::from("Reference.md");
    let r = reference.clone();
    b.once("open the note (command)", |app| app.open(r, false));
    let first = b.frame(vec![]);
    b.row("open the note: first frame", &[first], None);
    let loading: Vec<f64> = (0..30)
        .map(|_| {
            std::thread::sleep(Duration::from_millis(5));
            b.frame(vec![])
        })
        .collect();
    b.row("open the note: frames while pictures load", &loading, None);
    b.settle();
    b.frames("Live, at rest (a repaint)", 30, |_, _| vec![]);
    b.typing("Live, typing", &reference, 4);
    b.scroll("Live, scrolling");
    b.app.readable = false;
    b.drag_sidebar("Live, sidebar drag, width follows (A2 case 1)");
    b.app.readable = true;
    b.drag_sidebar("Live, sidebar drag, width fixed 700 (A2 case 2)");
    let ctx = b.ctx.clone();
    b.app.apply(Act::ScrollTo(made.far_heading), &ctx);
    let jump = b.frames("jump to a heading (7/8 down)", 20, |_, _| vec![]);
    b.row("jump to a heading: first frame", &jump[..1], None);
    for _ in 0..30 {
        b.frame(vec![]);
    }
    b.mode(Mode::Reading);
    b.settle();
    b.frames("Reading, at rest (a repaint)", 30, |_, _| vec![]);
    b.scroll("Reading, scrolling");
    b.app.readable = false;
    b.drag_sidebar("Reading, sidebar drag, width follows");
    // (PERFPLAN step 3.3: far down, and at a width the note was not measured at)
    b.app.apply(Act::ScrollTo(made.far_heading), &ctx);
    for _ in 0..30 {
        b.frame(vec![]);
    }
    b.drag_sidebar("Reading, sidebar drag far down (7/8), width follows");
    b.app.readable = true;
    b.scroll_by(
        "Reading, scrolling fast (400 a frame) at a width not measured",
        400.0,
    );
    b.mode(Mode::Live);

    // ---- the same text without tables, pictures, drawings, charts, embeds; and with one
    // kind of them (open question 2: where the time of the drag goes) ----
    b.app.open(PathBuf::from("Plain.md"), false);
    b.frames("Plain, Live: first frame", 1, |_, _| vec![]);
    b.settle();
    b.frames("Plain, Live, at rest", 30, |_, _| vec![]);
    b.app.readable = false;
    b.drag_sidebar("Plain, Live, sidebar drag, width follows");
    b.app.readable = true;
    b.mode(Mode::Reading);
    b.frames("Plain, Reading, at rest", 30, |_, _| vec![]);
    b.mode(Mode::Live);
    for kind in ["tables", "pictures", "drawings", "charts"] {
        b.app.open(PathBuf::from(format!("With {kind}.md")), false);
        b.frames(&format!("With {kind}, Live: first frame"), 1, |_, _| vec![]);
        b.settle();
        b.frames(&format!("With {kind}, Live, at rest"), 30, |_, _| vec![]);
        b.app.readable = false;
        b.drag_sidebar(&format!("With {kind}, Live, sidebar drag, width follows"));
        b.app.readable = true;
    }

    // ---- the reference note opened in the reading view, its galleys not laid out since
    // (PERFPLAN step 3.3) ----
    b.app.open(reference.clone(), false);
    b.mode(Mode::Reading);
    let mut opened = b.frames("Reading, open the note: first frame", 1, |_, _| vec![]);
    opened.extend(b.frames(
        "Reading, open the note: the 30 frames after",
        30,
        |_, _| vec![],
    ));
    let each: Vec<String> = opened[..10].iter().map(|ms| format!("{ms:.2}")).collect();
    println!(
        "\nReading, open the note, ms of each of the first 10 frames: {}\n",
        each.join(", ")
    );
    b.settle();
    b.mode(Mode::Live);

    // ---- what the frame computes from the note's text (Deferred, open question 5) ----
    let text = b.app.core.vault.note(&reference).unwrap().text.clone();
    let parse: Vec<f64> = (0..50)
        .map(|_| {
            let start = Instant::now();
            let copy = text.clone();
            let lines: Vec<&str> = copy.split('\n').collect();
            std::hint::black_box(notes_core::md::doc::parse(&lines, 0).len());
            start.elapsed().as_secs_f64() * 1000.0
        })
        .collect();
    b.row(
        &format!("Reference: copy, split and parse ({} bytes)", text.len()),
        &parse,
        None,
    );

    // ---- the room of every block of the note, measured without drawing (step 3.2) ----
    // (cold: in a context that laid nothing out yet, its fonts loaded)
    let cold = egui::Context::default();
    install_fonts(&cold);
    apply_theme(&cold, false);
    cold.run_ui(egui::RawInput::default(), |_| {})
        .textures_delta
        .clear();
    let first = measure(&b.app, &dir, &text, &cold);
    b.row(
        "Reference: measure every block at 700, cold galley cache",
        &[first],
        None,
    );
    let warm: Vec<f64> = (0..30)
        .map(|_| measure(&b.app, &dir, &text, &b.ctx))
        .collect();
    b.row(
        "Reference: measure every block at 700, warm galley cache",
        &warm,
        None,
    );

    // ---- the panels ----
    b.app.open(reference.clone(), false);
    b.settle();
    // (the pointer away from the note and its links)
    b.frame(vec![egui::Event::PointerMoved(Pos2::new(5.0, 990.0))]);
    b.frames("Reference, at rest, before the panels", 20, |_, _| vec![]);
    b.app.right = true;
    b.app.right_view = RightView::Outline;
    b.frames("Reference + Outline, at rest", 20, |_, _| vec![]);
    b.app.right_view = RightView::Backlinks;
    b.frames("Reference + Backlinks, at rest", 20, |_, _| vec![]);
    b.app.right_view = RightView::Tags;
    b.frames("Reference + Tags, at rest", 20, |_, _| vec![]);
    b.app.right = false;
    b.frames("Reference, at rest, after the panels", 20, |_, _| vec![]);
    b.app.right = true;
    let hub = PathBuf::from("Hub.md");
    b.app.open(hub.clone(), false);
    b.app.right_view = RightView::Backlinks;
    b.settle();
    b.frames(
        &format!("Hub ({} backlinks) + Backlinks, at rest", notes.div_ceil(4)),
        20,
        |_, _| vec![],
    );
    b.typing("Hub + Backlinks, typing", &hub, 2);
    b.app.right = false;
    b.app.open(reference.clone(), false);
    b.settle();
    b.app.left_view = LeftView::Search;
    let query = "garden";
    b.frames(
        "Search, typing the query “garden”",
        query.len(),
        |i, app| {
            app.search = query[..=i].to_string();
            vec![]
        },
    );
    // (each letter begins its search on a thread: the last one's result comes in a frame of
    // its own, and the results out of sight are measured in the frames after it)
    crate::loads::settle();
    b.frames("Search: the frame the result comes in", 1, |_, _| vec![]);
    b.frames("Search: the 10 frames after it", 10, |_, _| vec![]);
    // (until all are measured: some 4000 results, a few milliseconds a frame)
    for _ in 0..200 {
        b.frame(vec![]);
    }
    b.frames("Reference + Search, at rest", 20, |_, _| vec![]);
    b.typing("Reference + Search, typing in the note", &reference, 4);
    // what the thread does: the copy of the notes (in the frame, the first time; after that
    // the notes changed alone), and the search
    let copies: Vec<f64> = (0..10)
        .map(|_| {
            let start = Instant::now();
            std::hint::black_box(b.app.core.vault.texts(None).len());
            start.elapsed().as_secs_f64() * 1000.0
        })
        .collect();
    b.row(
        "Search: the notes copied for its thread (Vault::texts)",
        &copies,
        None,
    );
    let texts = b.app.core.vault.texts(None);
    let runs: Vec<f64> = (0..10)
        .map(|_| {
            let job = notes_core::vault::SearchJob::new(query, texts.clone());
            let start = Instant::now();
            std::hint::black_box(job.run().map(|f| f.notes().len()));
            start.elapsed().as_secs_f64() * 1000.0
        })
        .collect();
    b.row(
        "Search: the vault searched on its thread (SearchJob::run)",
        &runs,
        None,
    );
    b.app.left_view = LeftView::Files;
    b.app.search.clear();

    // ---- a base ----
    let base = notes_core::bases::Base::parse(&fs::read_to_string(dir.join("Books.base")).unwrap());
    let ix = b.app.core.vault.base_index();
    let runs: Vec<f64> = (0..20)
        .map(|_| {
            let start = Instant::now();
            std::hint::black_box(notes_core::bases::run(&base, 0, &ix, None, "").total);
            start.elapsed().as_secs_f64() * 1000.0
        })
        .collect();
    b.row("base: one run of the view (bases::run)", &runs, None);
    // (what `base_index_ready` does for an edit that changed a row while a view or a thread
    // holds the index: its rows are shared, not copied)
    let clones: Vec<f64> = (0..10)
        .map(|_| {
            let start = Instant::now();
            let copy = (*ix).clone();
            let ms = start.elapsed().as_secs_f64() * 1000.0;
            drop(copy);
            ms
        })
        .collect();
    b.row(
        "base index: copied to patch a row a view still holds",
        &clones,
        None,
    );
    drop(ix);
    b.app.open(PathBuf::from("Books.base"), false);
    b.frames("base tab: first frame", 1, |_, _| vec![]);
    // (its view is run on a thread: the frames until it is shown are not measured)
    b.settle();
    b.frames("base tab, at rest", 20, |_, _| vec![]);

    // ---- what comes from outside: a rescan, a reread ----
    b.app.open(reference.clone(), false);
    b.settle();
    b.once(
        "watcher rescan, nothing changed (Core::rescan)",
        App::rescan,
    );
    b.frames(
        "first frame after the rescan that found nothing",
        1,
        |_, _| vec![],
    );
    b.settle();
    fs::write(dir.join("Area 0/Note 1.md"), "changed elsewhere").unwrap();
    b.once(
        "watcher rescan, one note changed (Core::rescan)",
        App::rescan,
    );
    b.frames(
        "first frame after the rescan (base index)",
        1,
        |_, _| vec![],
    );
    b.settle();
    b.frames("frames after the rescan, at rest", 20, |_, _| vec![]);
    // (`index_job` drops the index: it is read whole)
    let mut jobs = vec![];
    let copies: Vec<f64> = (0..10)
        .map(|_| {
            let start = Instant::now();
            jobs.push(b.app.core.vault.index_job());
            start.elapsed().as_secs_f64() * 1000.0
        })
        .collect();
    b.row(
        "base index: what its thread reads, copied in the frame (Vault::index_job)",
        &copies,
        None,
    );
    let reads: Vec<f64> = jobs
        .into_iter()
        .map(|job| {
            let start = Instant::now();
            std::hint::black_box(job.run());
            start.elapsed().as_secs_f64() * 1000.0
        })
        .collect();
    b.row(
        "base index: read on its thread (IndexJob::run)",
        &reads,
        None,
    );
    b.once("base index from scratch (Vault::base_index)", |app| {
        drop(app.core.vault.base_index());
    });
    b.once("full reread (Core::reread)", |app| {
        app.core_call(|c, d| ((), c.reread(d)), None);
    });
    b.frames("first frame after the reread", 1, |_, _| vec![]);

    // ---- saving, renaming ----
    let changed = format!("{text}\nOne more line.");
    b.app.set_text(&reference, changed);
    b.once("autosave of the reference note (Core::flush)", App::flush);
    // (PERFPLAN step 4.3: the command moves the file and rewrites the links in the vault; the
    // frames after write them, after what was typed, for about 4 ms each, as in the app)
    let start = Instant::now();
    b.once("rename of the much-linked note Hub: the command", |app| {
        app.rename(PathBuf::from("Hub.md"), "Hub renamed".into());
    });
    AUTOSAVE_NOW.set(None);
    notes_core::test_hooks::RELINKS_PER_TICK.set(None);
    let waiting = b.app.core.vault.relinks_waiting();
    let before = Work::now();
    let mut times = vec![];
    while b.app.core.vault.relinks_waiting() > 0 {
        times.push(b.frame(vec![]));
        assert!(times.len() < 1_000_000, "the links are never written");
    }
    let total = start.elapsed().as_secs_f64() * 1000.0;
    notes_core::test_hooks::RELINKS_PER_TICK.set(Some(4));
    b.row(
        &format!("rename of Hub: the frames that write its {waiting} links"),
        &times,
        Some(before.since()),
    );
    b.row(
        "rename of Hub: from the command until all links are on disk",
        &[total],
        None,
    );
    small_ones(&mut b, &dir, made.far_heading);
    agent::rows(&mut b);
    tools::rows(&mut b, &dir);
    assert!(b.rows.len() > 30);
}

/// PERFPLAN step 6: the canvas's grid zoomed out, the reference note in source mode, the quick
/// switcher with a query.
fn small_ones(b: &mut Bench, dir: &Path, far_heading: usize) {
    // (no autosave in these frames)
    AUTOSAVE_NOW.set(Some(Instant::now()));
    let centre = Pos2::new(1000.0, 500.0);
    // ---- a canvas of 40 cards, framed at 100 % ----
    let nodes: Vec<String> = (0..40)
        .map(|i| {
            format!(
                r#"{{"id":"n{i}","type":"text","text":"Card {i}","x":{},"y":{},"width":120,"height":60}}"#,
                (i % 8) * 140,
                (i / 8) * 90
            )
        })
        .collect();
    let board = format!(r#"{{"nodes":[{}],"edges":[]}}"#, nodes.join(","));
    fs::write(dir.join("Board.canvas"), board).unwrap();
    b.app.rescan();
    b.app.open(PathBuf::from("Board.canvas"), false);
    b.settle();
    b.frame(vec![egui::Event::PointerMoved(centre)]);
    b.frames("canvas at 100 %, at rest", 30, |_, _| vec![]);
    for (zoom, by) in [("25", 0.25), ("10", 0.4)] {
        b.frame(vec![egui::Event::Zoom(by)]);
        b.frame(vec![]);
        b.frames(&format!("canvas at {zoom} %, at rest"), 30, |_, _| vec![]);
    }
    // ---- the reference note in source mode ----
    let reference = PathBuf::from("Reference.md");
    b.app.open(reference.clone(), false);
    b.mode(Mode::Source);
    b.settle();
    b.frames("Source, at rest (a repaint)", 30, |_, _| vec![]);
    let button = |pressed: bool| egui::Event::PointerButton {
        pos: Pos2::new(1000.0, 400.0),
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    b.frame(vec![
        egui::Event::PointerMoved(Pos2::new(1000.0, 400.0)),
        button(true),
    ]);
    b.frame(vec![button(false)]);
    b.frame(vec![]);
    b.frames("Source, typing", 30, |_, _| {
        vec![egui::Event::Text("a".into())]
    });
    let typed = &b.app.core.vault.note(&reference).unwrap().text;
    assert!(
        typed.contains(&"a".repeat(30)),
        "typed into the source editor"
    );
    // (as find does: the outline's `Act::ScrollTo` goes to Live Preview)
    b.app.scroll_to = Some(far_heading);
    let jump = b.frames("Source, jump to a heading (7/8 down)", 20, |_, _| vec![]);
    b.row("Source, jump to a heading: first frame", &jump[..1], None);
    b.mode(Mode::Live);
    b.settle();
    // ---- the quick switcher over the vault's notes ----
    b.app.palette = Some((PKind::Switcher, String::new(), 0));
    b.frames("switcher open, no query, at rest", 20, |_, _| vec![]);
    let query = "garden";
    b.frames(
        "switcher, typing the query “garden”",
        query.len(),
        |i, _| vec![egui::Event::Text(query[i..=i].into())],
    );
    b.frames("switcher, query “garden”, at rest", 20, |_, _| vec![]);
    assert_eq!(b.app.palette.as_ref().unwrap().1, query);
    b.app.palette = None;
    b.frame(vec![]);
    AUTOSAVE_NOW.set(None);
}

/// Milliseconds to measure every block of the note `text` of `app` at 700 points (what the
/// note's column is at most), in a pass of `ctx`, as the reading view draws it.
fn measure(app: &App, root: &Path, text: &str, ctx: &egui::Context) -> f64 {
    let (p, vault) = (crate::md::pal(false), &app.core.vault);
    let lines: Vec<&str> = text.split('\n').collect();
    let resolve = |t: &str| vault.resolve(t);
    let base: crate::md::DrawBase = &|_, _, _, _| {};
    let rx = Rx {
        lines: &lines,
        base: Some(base),
        ..Rx::new(&p, 14.0, root, &resolve, vault)
    };
    let mut ms = 0.0;
    ctx.run_ui(egui::RawInput::default(), |ui| {
        // (the spacing of the note's column, `view`)
        let mut style = (**ui.style()).clone();
        style.spacing.item_spacing.y = 2.0;
        let gauge = crate::md::measure::Gauge::new(ctx, &style, egui::Id::NULL);
        let start = Instant::now();
        std::hint::black_box(gauge.blocks(&lines, 0, &rx, 700.0).len());
        ms = start.elapsed().as_secs_f64() * 1000.0;
    })
    .textures_delta
    .clear();
    ms
}
