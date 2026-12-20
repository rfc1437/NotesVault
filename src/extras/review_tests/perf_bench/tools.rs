//! The agent's tools on the reference vault (PERFPLAN.md step 5, D5): each as a turn calls it
//! in a frame (`tools::run`, `tools::plan_edit`), and what the agent's sidebar asks of the
//! vault in its frames (`Agent::loaded`, the completions of `@` and `/`). A part of
//! `perf_bench`; alone:
//!
//! ```sh
//! cargo test --release --features timing-tests --bin notes-vault perf_bench_tools -- --ignored --nocapture
//! ```
use super::*;
use notes_agent::{message, tools};
use serde_json::{Map, Value, json};

/// `n` runs of `run`, each timed: one row.
fn timed(b: &mut Bench, name: &str, n: usize, mut run: impl FnMut(&mut App)) {
    let before = Work::now();
    let times: Vec<f64> = (0..n)
        .map(|_| {
            let start = Instant::now();
            run(&mut b.app);
            start.elapsed().as_secs_f64() * 1000.0
        })
        .collect();
    b.row(name, &times, Some(before.since()));
}

fn args(v: Value) -> Map<String, Value> {
    v.as_object().unwrap().clone()
}

/// A tool that only reads, called with `a`, as the agent calls it in the tick.
fn tool(app: &App, name: &str, a: &Map<String, Value>) -> usize {
    let given = tools::run(&app.core, &(), name, a);
    std::hint::black_box(given.map_or_else(|e| e.len(), |t| t.len()))
}

/// The rows of the agent's tools, on the vault `b` has open in `dir`.
pub(super) fn rows(b: &mut Bench, dir: &Path) {
    // a large text file that is no note: 200,000 lines, some 5 MB
    let big: String = (0..200_000)
        .map(|i| format!("{i},garden,{},some more text of the row\n", i * 7))
        .collect();
    fs::write(dir.join("big.csv"), &big).unwrap();
    b.app.rescan();
    b.frame(vec![]);
    println!("\nThe agent's tools (one call each, as in the tick):\n");

    let glob = args(json!({"pattern": "**/*.md"}));
    timed(b, "agent tool: glob **/*.md", 10, |app| {
        tool(app, "glob", &glob);
    });
    // (the search as `tools::run` makes it: in the frame where it was not kept for the query
    // and state, before step 5; now only where it was)
    let search = args(json!({"query": "garden"}));
    timed(
        b,
        "agent tool: search “garden”, cold (tools::run)",
        1,
        |app| {
            tool(app, "search", &search);
        },
    );
    timed(
        b,
        "agent tool: search “garden”, kept (tools::run)",
        10,
        |app| {
            tool(app, "search", &search);
        },
    );
    let edited = PathBuf::from("Area 0/Note 1.md");
    let mut k = 0;
    timed(
        b,
        "agent tool: search “garden”, after a note edited (tools::run)",
        5,
        |app| {
            k += 1;
            app.core
                .vault
                .set_text(&edited, format!("garden edit {k}\n"));
            tool(app, "search", &search);
        },
    );
    // (what the frame does now where it was not kept, `Agent::search`: the notes copied, the
    // first time whole and after that those changed, and a thread begun; and that thread)
    let mut kept = None;
    let mut threads = vec![];
    let mut begin = |app: &mut App, kept: &mut Option<notes_core::vault::Texts>| {
        k += 1;
        app.core
            .vault
            .set_text(&edited, format!("garden edit {k}\n"));
        let start = Instant::now();
        assert!(app.core.vault.lines_kept("garden").is_none());
        let texts = app.core.vault.texts(kept.take());
        *kept = Some(texts.clone());
        threads.push(std::thread::spawn(move || {
            let lines = texts.search_lines("garden");
            let found = lines
                .iter()
                .filter_map(|(i, hits)| Some((texts.rel(*i)?, hits)));
            tools::search_text(found, "garden", None, None).len()
        }));
        start.elapsed().as_secs_f64() * 1000.0
    };
    let first = begin(&mut b.app, &mut kept);
    b.row(
        "agent tool: search, not kept: the frame now, first copy",
        &[first],
        None,
    );
    let again: Vec<f64> = (0..5).map(|_| begin(&mut b.app, &mut kept)).collect();
    b.row(
        "agent tool: search, not kept: the frame now, after a note edited",
        &again,
        None,
    );
    for t in threads.drain(..) {
        t.join().unwrap();
    }
    let texts = b.app.core.vault.texts(kept);
    let runs: Vec<f64> = (0..5)
        .map(|_| {
            let start = Instant::now();
            let lines = texts.search_lines("garden");
            let found = lines
                .iter()
                .filter_map(|(i, hits)| Some((texts.rel(*i)?, hits)));
            std::hint::black_box(tools::search_text(found, "garden", None, None).len());
            start.elapsed().as_secs_f64() * 1000.0
        })
        .collect();
    b.row("agent tool: search on its thread", &runs, None);
    let note = args(json!({"path": "Area 0/Note 5.md"}));
    timed(b, "agent tool: read a note", 10, |app| {
        tool(app, "read", &note);
    });
    let long = args(json!({"path": "Reference.md"}));
    timed(b, "agent tool: read the reference note", 10, |app| {
        tool(app, "read", &long);
    });
    let csv = args(json!({"path": "big.csv"}));
    timed(b, "agent tool: read big.csv (5 MB), its start", 10, |app| {
        tool(app, "read", &csv);
    });
    let far = args(json!({"path": "big.csv", "offset": 150_000}));
    timed(b, "agent tool: read big.csv at line 150,000", 5, |app| {
        tool(app, "read", &far);
    });
    let edit = args(json!({"path": "Area 0/Note 5.md", "old": "# Note 5", "new": "# Note five"}));
    timed(b, "agent tool: plan_edit of a note", 10, |app| {
        std::hint::black_box(tools::plan_edit(&app.core, &(), &edit).is_ok());
    });
    let edit_csv = args(json!({"path": "big.csv", "old": "0,garden,0,", "new": "0,meadow,0,"}));
    timed(b, "agent tool: plan_edit of big.csv", 5, |app| {
        std::hint::black_box(tools::plan_edit(&app.core, &(), &edit_csv).is_ok());
    });

    println!("\nWhat the agent's sidebar asks of the vault in a frame:\n");
    timed(b, "agent sidebar: Agent::loaded", 20, |app| {
        let agent = notes_agent::agent(&app.core).unwrap();
        std::hint::black_box(agent.loaded(&app.core).skills.len());
    });
    for typed in ["", "note 12", "zzz"] {
        timed(
            b,
            &format!("agent sidebar: mention_names “@{typed}”"),
            20,
            |app| {
                std::hint::black_box(message::mention_names(&app.core, typed, 8).len());
            },
        );
    }
    timed(b, "agent sidebar: slash_names “/”", 20, |app| {
        std::hint::black_box(message::slash_names(&app.core, "").len());
    });
}

#[test]
#[ignore = "a benchmark: cargo test --release --features timing-tests --bin notes-vault perf_bench_tools -- --ignored --nocapture"]
fn perf_bench_tools() {
    let dir = notes_core::test_hooks::TestDir::new("nv-bench-tools");
    let made = reference::make(&dir, 4000, 30);
    println!(
        "reference vault: {} notes ({})",
        made.notes,
        if cfg!(debug_assertions) {
            "a debug build: these times say nothing"
        } else {
            "release build"
        }
    );
    println!("| scenario | runs | median ms | p95 ms | max ms | per run |");
    println!("|---|---:|---:|---:|---:|---|");
    AUTOSAVE_NOW.set(Some(Instant::now()));
    let ctx = egui::Context::default();
    install_fonts(&ctx);
    let mut b = Bench {
        app: App::new(),
        ctx,
        time: 0.0,
        rows: vec![],
    };
    b.app.open_vault(dir.to_path_buf());
    *b.app.core.vault.watch_mut() = None;
    b.frame(vec![]);
    rows(&mut b, &dir);
}
