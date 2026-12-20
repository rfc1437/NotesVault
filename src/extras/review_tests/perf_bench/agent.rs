//! The agent's sidebar (PERFPLAN.md step 5, A5): a long transcript at rest, a drag of the
//! sidebar's edge, an answer streamed at its end. A part of `perf_bench`; alone:
//!
//! ```sh
//! cargo test --release --features timing-tests --bin notes-vault perf_bench_agent -- --ignored --nocapture
//! ```
use super::*;
use notes_agent::stub::{Part, Reply, Stub, openai};
use notes_agent::{Endpoint, Item, ToolUse};

/// A session of `n` items: messages of the user, answers in Markdown with lists, code,
/// headings and tables, tools, thoughts.
fn transcript(n: usize) -> Vec<Item> {
    let words = "the apple of the orchard under the willow and the long road home ";
    (0..n)
        .map(|i| match i % 5 {
            0 => Item::User(format!("Question {i}: {}", words.repeat(1 + i % 3))),
            1 => Item::Text(format!(
                "Answer {i}: {}\n\n- one [[Hub]]\n- two, {}\n\n```\ncode {i}\n```\n\n## Heading {i}\n\n| Cell | B |\n|---|---|\n| {words} | 2 |",
                words.repeat(2 + i % 4),
                words.repeat(i % 2)
            )),
            2 => Item::Tool(ToolUse {
                name: "read".into(),
                args: serde_json::json!({"path": format!("Note {i}.md")})
                    .as_object()
                    .unwrap()
                    .clone(),
                result: Some(Ok(format!("line {i}"))),
                shot: None,
            }),
            3 => Item::Thinking(format!("Thought {i}")),
            _ => Item::Text(format!("Answer {i}b: {}", words.repeat(3))),
        })
        .collect()
}

/// The rows of the agent's sidebar, in the window of `b`.
pub(super) fn rows(b: &mut Bench) {
    println!("\nThe agent's sidebar:\n");
    let messages = 400;
    notes_agent::agent_mut(&mut b.app.core)
        .unwrap()
        .session
        .items = transcript(messages);
    (b.app.right, b.app.right_view) = (true, RightView::Agent);
    b.frames(
        &format!("Agent sidebar ({messages} messages): first frame"),
        1,
        |_, _| vec![],
    );
    // (until all are measured, a few milliseconds a frame)
    for _ in 0..300 {
        b.frame(vec![]);
    }
    b.frames(
        &format!("Agent sidebar ({messages} messages), at rest"),
        30,
        |_, _| vec![],
    );
    // the sidebar's left edge (at its width as it opens) dragged 120 points out and in, 4 a
    // frame
    let button = |pos: Pos2, pressed: bool| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    let mut at = Pos2::new(SCREEN.x - 277.0, 500.0);
    b.frame(vec![egui::Event::PointerMoved(at)]);
    b.frame(vec![button(at, true)]);
    let measured = crate::agent::transcript::MEASURED.get();
    b.frames(
        "Agent sidebar, drag of its edge, width follows",
        60,
        |i, _| {
            at.x += if i < 30 { -4.0 } else { 4.0 };
            vec![egui::Event::PointerMoved(at)]
        },
    );
    b.frame(vec![button(at, false)]);
    b.frame(vec![]);
    // (the drag reached the edge: the transcript was measured at other widths)
    assert!(crate::agent::transcript::MEASURED.get() > measured);
    // an answer streamed at the end: a turn waits on an endpoint that holds its answer, the
    // answer grows by a few words a frame
    let stub = Stub::start(vec![Reply::Stream(vec![
        Part::Send(openai::open()),
        Part::Hold,
    ])]);
    let agent = notes_agent::agent_mut(&mut b.app.core).unwrap();
    agent.configure(
        Endpoint {
            base_url: format!("{}/v1", stub.url),
            model: "stub-model".into(),
            ..Endpoint::default()
        },
        "sk-test".into(),
    );
    b.app.run_cmd(Command::AgentSend {
        text: "Tell me more".into(),
        note: None,
        line: None,
        selection: String::new(),
    });
    let agent = notes_agent::agent_mut(&mut b.app.core).unwrap();
    agent.session.items.push(Item::Text("Streamed:".into()));
    for _ in 0..5 {
        b.frame(vec![]);
    }
    b.frames(
        "Agent sidebar, an answer streamed at the end (words a frame)",
        60,
        |i, app| {
            let agent = notes_agent::agent_mut(&mut app.core).unwrap();
            if let Some(Item::Text(t)) = agent.session.items.last_mut() {
                t.push_str(&format!(" word{i} of the long road home"));
                if i % 10 == 9 {
                    t.push_str("\n\n- a list item\n- another\n\nMore text");
                }
            }
            vec![]
        },
    );
    b.app.run_cmd(Command::AgentStop);
    b.app.right = false;
    b.frame(vec![]);
    drop(stub);
}

#[test]
#[ignore = "a benchmark: cargo test --release --features timing-tests --bin notes-vault perf_bench_agent -- --ignored --nocapture"]
fn perf_bench_agent() {
    let dir = notes_core::test_hooks::TestDir::new("nv-bench-agent");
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
    println!("| scenario | frames | median ms | p95 ms | max ms | per frame |");
    println!("|---|---:|---:|---:|---:|---|");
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
    b.app.open_vault(dir.to_path_buf());
    *b.app.core.vault.watch_mut() = None;
    b.app.open(PathBuf::from("Plain.md"), false);
    b.settle();
    rows(&mut b);
}
