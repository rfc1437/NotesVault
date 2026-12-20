//! The agent's transcript draws the rows in sight only (PERFPLAN step 5, A5,
//! `agent::transcript`): what is in sight is drawn where drawing every row draws it
//! (`sight::WHOLE`), frame by frame, through scrolling, an answer streamed at the end, scrolling
//! up while it streams, a width dragged; the view sticks to the end; nothing is measured at rest
//! and no frame measures the whole transcript. Texts are compared where the painter puts them
//! (on whole pixels), between two panes given the same frames: no font's metrics are assumed.
use super::*;
use crate::agent::transcript::{DEP_LOOKS, DRAWN, MEASURED, VIEW};
use notes_agent::stub::{Part, Reply, Stub, openai};
use notes_agent::{Endpoint, Item, ToolUse};

/// A session of `n` items: messages of the user, answers in Markdown that wrap, with lists,
/// code, headings and tables, tools, thoughts, notes of the app.
fn transcript(n: usize) -> Vec<Item> {
    let words = "the apple of the orchard under the willow and the long road home ";
    (0..n)
        .map(|i| match i % 6 {
            0 => Item::User(format!("Question {i}: {}", words.repeat(1 + i % 3))),
            1 => Item::Text(format!(
                "Answer {i}a: {}\n\n- Item {i} one\n- Item {i} two, {}\n\n```\ncode {i}\n```\n\nAnswer {i}b.",
                words.repeat(1 + i % 4),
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
            4 => Item::Text(format!(
                "## Heading {i}\n\n| Cell {i} | B |\n|---|---|\n| {words} | 2 |"
            )),
            _ => Item::Note(format!("Note {i}: {words}")),
        })
        .collect()
}

/// The agent's panel alone in a window of its own size, its session `items`.
struct Pane {
    app: App,
    ctx: egui::Context,
    time: f64,
    /// every row drawn in each frame (`sight::WHOLE`)
    whole: bool,
    size: Vec2,
    acts: Vec<Act>,
    /// (the endpoint a turn waits on, where one runs)
    _stub: Option<Stub>,
    _vault: Vault,
}

/// What a frame showed: the texts painted with their places, whether egui asked for another
/// frame.
struct Shown {
    texts: Vec<(String, Rect)>,
    more: bool,
}

impl Pane {
    fn new(name: &str, items: Vec<Item>) -> Pane {
        let (vault, mut app) = Vault::open(
            name,
            &[("A.md", b"a"), ("Project.md", b"Project start".as_slice())],
        );
        let agent = notes_agent::agent_mut(&mut app.core).unwrap();
        agent.configure(
            Endpoint {
                base_url: "http://127.0.0.1:9/v1".into(),
                model: "stub-model".into(),
                ..Endpoint::default()
            },
            String::new(),
        );
        agent.session.items = items;
        let ctx = egui::Context::default();
        ctx.options_mut(|o| o.max_passes = crate::sight::PASSES.try_into().unwrap());
        Pane {
            app,
            ctx,
            time: 0.0,
            whole: false,
            size: Vec2::new(320.0, 700.0),
            acts: vec![],
            _stub: None,
            _vault: vault,
        }
    }

    /// A turn runs, waiting on an endpoint that holds its answer: an answer is streamed (the
    /// test grows it, `grow`).
    fn streaming(&mut self) {
        let stub = Stub::start(vec![Reply::Stream(vec![
            Part::Send(openai::open()),
            Part::Hold,
        ])]);
        notes_agent::agent_mut(&mut self.app.core)
            .unwrap()
            .configure(
                Endpoint {
                    base_url: format!("{}/v1", stub.url),
                    model: "stub-model".into(),
                    ..Endpoint::default()
                },
                "sk-test".into(),
            );
        self.app.run_cmd(Command::AgentSend {
            text: "Tell me more".into(),
            note: None,
            line: None,
            selection: String::new(),
        });
        let agent = notes_agent::agent_mut(&mut self.app.core).unwrap();
        assert!(agent.running());
        agent.session.items.push(Item::Text("Streamed".into()));
        self._stub = Some(stub);
    }

    /// The streamed answer grows by `words`.
    fn grow(&mut self, words: &str) {
        let agent = notes_agent::agent_mut(&mut self.app.core).unwrap();
        if let Some(Item::Text(t)) = agent.session.items.last_mut() {
            t.push_str(words);
        }
    }

    fn frame(&mut self, events: Vec<egui::Event>) -> Shown {
        self.time += 1.0 / 60.0;
        let input = egui::RawInput {
            time: Some(self.time),
            focused: true,
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
            events,
            ..Default::default()
        };
        crate::sight::WHOLE.set(self.whole);
        let vault = self.app.core.vault.folder().unwrap().to_path_buf();
        let (app, acts) = (&mut self.app, &mut self.acts);
        let mut out = self.ctx.run_ui(input, |ui| {
            app.agent_view(ui, &vault, &md::pal(false), acts, false)
        });
        crate::sight::WHOLE.set(false);
        out.textures_delta.clear();
        let more = (out.viewport_output.get(&egui::ViewportId::ROOT))
            .is_some_and(|v| v.repaint_delay.is_zero());
        let ppp = self.ctx.pixels_per_point();
        let mut texts = vec![];
        let mut shapes: Vec<&egui::Shape> = out.shapes.iter().map(|s| &s.shape).collect();
        while let Some(shape) = shapes.pop() {
            match shape {
                egui::Shape::Text(t) => {
                    let painted = (t.pos.to_vec2() * ppp).round() / ppp;
                    let rect = t
                        .visual_bounding_rect()
                        .translate(painted - t.pos.to_vec2());
                    texts.push((t.galley.text().to_string(), rect));
                }
                egui::Shape::Vec(v) => shapes.extend(v),
                _ => {}
            }
        }
        Shown { texts, more }
    }

    /// Frames as egui asks for them, up to `cap` (a loop fails).
    fn until_rest(&mut self, cap: usize) -> Shown {
        for _ in 0..cap {
            let shown = self.frame(vec![]);
            if !shown.more {
                return shown;
            }
        }
        panic!("still asking for frames after {cap}");
    }

    fn area(&self) -> egui::Id {
        self.app.agent_ui.transcript_area().expect("drawn")
    }

    /// The largest offset of the transcript's view, as the last frame had it.
    fn max(&self) -> f32 {
        let state = egui::scroll_area::State::load(&self.ctx, self.area()).expect("scrolled");
        let value = serde_json::to_value(state).unwrap();
        let max = &value["max_offset"];
        let max = (max.get("y").or_else(|| max.get(1)).and_then(|m| m.as_f64())).unwrap_or(0.0);
        max.max(0.0) as f32
    }

    /// The transcript scrolled to `y` (as a wheel or the thumb leaves it, between two frames),
    /// within its content.
    fn scroll(&self, y: f32) {
        let id = self.area();
        let y = y.min(self.max());
        let state = egui::scroll_area::State::load(&self.ctx, id).expect("scrolled");
        let mut value = serde_json::to_value(state).unwrap();
        let offset = &mut value["offset"];
        if offset.get("y").is_some() {
            offset["y"] = serde_json::json!(y);
        } else {
            offset[1] = serde_json::json!(y);
        }
        let state: egui::scroll_area::State = serde_json::from_value(value).unwrap();
        state.store(&self.ctx, id);
    }
}

/// The texts of the transcript in its view, in their order on the screen.
fn in_view(shown: &Shown) -> Vec<(String, Rect)> {
    let v = VIEW.get();
    let mut t: Vec<(String, Rect)> = (shown.texts.iter())
        .filter(|(_, r)| {
            r.bottom() > v.top() + 1.0 && r.top() < v.bottom() - 1.0 && r.left() < v.right()
        })
        .cloned()
        .collect();
    t.sort_by(|a, b| {
        (a.1.top(), a.1.left(), &a.0)
            .partial_cmp(&(b.1.top(), b.1.left(), &b.0))
            .unwrap()
    });
    t
}

/// What is in sight is drawn where drawing every row draws it (R7), at two zooms and five
/// places, the transcript measured whole once the frames egui asks for are run; a frame draws
/// a few dozen rows, not all; the transcript opens at its end.
#[test]
fn the_rows_in_sight_are_drawn_where_all_are_drawn() {
    let items = transcript(150);
    let mut culled = Pane::new("agent-places", items.clone());
    let mut whole = Pane::new("agent-places-whole", items);
    whole.whole = true;
    for zoom in [1.0, 1.25] {
        for pane in [&mut culled, &mut whole] {
            pane.ctx.set_zoom_factor(zoom);
        }
        let (opened, all) = (culled.until_rest(300), whole.until_rest(300));
        assert_eq!(in_view(&opened), in_view(&all), "zoom {zoom}, opened");
        assert!(
            in_view(&all).iter().any(|(t, _)| t.starts_with("Note 149")),
            "at the end"
        );
        for offset in [0.0, 333.3, 3000.0, 9000.0, 1e6] {
            for pane in [&mut culled, &mut whole] {
                let mut frames = 0;
                loop {
                    pane.scroll(offset);
                    if !pane.frame(vec![]).more {
                        break;
                    }
                    frames += 1;
                    assert!(frames < 200, "measured within the frames asked for");
                }
            }
            culled.scroll(offset);
            let drawn = DRAWN.get();
            let shown = culled.frame(vec![]);
            let drawn = DRAWN.get() - drawn;
            whole.scroll(offset);
            let all = whole.frame(vec![]);
            assert!(!in_view(&all).is_empty(), "zoom {zoom}, at {offset}");
            assert_eq!(in_view(&shown), in_view(&all), "zoom {zoom}, at {offset}");
            assert!(drawn < 40, "zoom {zoom}, at {offset}: {drawn} rows drawn");
        }
    }
}

/// An answer streamed at the end of a long transcript: the view sticks to the end, its last
/// words in sight in every frame; scrolled up while it streams, the view stays where it was put
/// (nothing pulls it down), and the answer out of sight is drawn all the same, at its real
/// height (the length of the content is what drawing every row gives); brought back to the
/// end, it sticks again. In every frame what is in sight is what drawing every row shows.
#[test]
fn a_streamed_answer_sticks_to_the_end_and_scrolling_up_stays() {
    let items = transcript(90);
    let mut culled = Pane::new("agent-stream", items.clone());
    let mut whole = Pane::new("agent-stream-whole", items);
    whole.whole = true;
    for pane in [&mut culled, &mut whole] {
        pane.until_rest(300);
        pane.streaming();
    }
    let mut n = 0;
    // (`to`: the view scrolled there first, as the thumb or a wheel leaves it between two
    // frames; not by wheel events, of which egui takes the same again in a pass it draws
    // again, as for a table coming into sight, which the panes do not share)
    let mut step = |culled: &mut Pane, whole: &mut Pane, to: Option<f32>| {
        n += 1;
        let words = format!(" word{n} and more of the long road home");
        culled.grow(&words);
        whole.grow(&words);
        if let Some(y) = to {
            culled.scroll(y);
            whole.scroll(y);
        }
        let (mine, all) = (culled.frame(vec![]), whole.frame(vec![]));
        assert_eq!(in_view(&mine), in_view(&all), "frame {n}");
        let word = format!("word{n}");
        // (the answer streamed, the last row, is drawn, in sight or not)
        let (drawn, rows) = culled.app.agent_ui.transcript_drawn();
        assert!(drawn.contains(&(rows - 1)), "{word} drawn: {drawn:?}");
        (in_view(&mine), word)
    };
    let last_in_sight = |view: &[(String, Rect)], word: &str| {
        view.iter()
            .any(|(t, r)| t.contains(word) && r.bottom() <= VIEW.get().bottom())
    };
    for _ in 0..40 {
        let (view, word) = step(&mut culled, &mut whole, None);
        assert!(last_in_sight(&view, &word), "{word} at the end: {view:?}");
    }
    // (scrolled up while it streams)
    let up = culled.max() - 3000.0;
    step(&mut culled, &mut whole, Some(up));
    for _ in 0..20 {
        step(&mut culled, &mut whole, None);
    }
    let top = step(&mut culled, &mut whole, None).0[0].clone();
    for _ in 0..40 {
        let (view, word) = step(&mut culled, &mut whole, None);
        assert_eq!(view[0], top, "not pulled down");
        assert!(!last_in_sight(&view, &word));
        assert_eq!(culled.max(), whole.max(), "{word}: the content as long");
    }
    // (back to the end: it sticks again)
    step(&mut culled, &mut whole, Some(1e6));
    for _ in 0..20 {
        step(&mut culled, &mut whole, None);
    }
    for _ in 0..20 {
        let (view, word) = step(&mut culled, &mut whole, None);
        assert!(last_in_sight(&view, &word), "{word} at the end again");
    }
}

/// The panel's width changed a few points a frame with a button held (as the sidebar's edge
/// is dragged), at the end and in the middle of the transcript: in every frame what is in
/// sight is drawn where drawing every row draws it at that width (R4: reflowed at the real
/// width), and only the rows in sight are drawn.
#[test]
fn a_width_dragged_reflows_what_is_in_sight() {
    let items = transcript(150);
    for offset in [None, Some(5000.0)] {
        let mut culled = Pane::new("agent-drag", items.clone());
        let mut whole = Pane::new("agent-drag-whole", items.clone());
        whole.whole = true;
        for pane in [&mut culled, &mut whole] {
            pane.size.x = 420.0;
            pane.until_rest(300);
            if let Some(y) = offset {
                pane.scroll(y);
                pane.until_rest(300);
            }
            // (pressed beside the transcript: nothing there takes it)
            let at = Pos2::new(1.0, 1.0);
            pane.frame(vec![egui::Event::PointerMoved(at)]);
            pane.frame(vec![egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            }]);
        }
        for k in 1..=16 {
            let mut views = vec![];
            for pane in [&mut culled, &mut whole] {
                pane.size.x = 420.0 - 13.0 * k as f32;
                views.push(in_view(&pane.frame(vec![])));
            }
            assert!(!views[1].is_empty());
            assert_eq!(views[0], views[1], "{offset:?}, frame {k}");
        }
        let before = DRAWN.get();
        culled.size.x -= 13.0;
        culled.frame(vec![]);
        let drawn = DRAWN.get() - before;
        assert!(drawn < 3 * 40, "{offset:?}: {drawn} rows drawn");
    }
}

/// Nothing is measured at rest; a transcript opened never measures itself whole in one frame
/// (one row a frame besides those in sight, `sight::ROWS`), and is measured whole over the
/// frames egui asks for.
#[test]
fn a_transcript_is_measured_over_frames_and_not_at_rest() {
    crate::sight::ROWS.set(1);
    let rows = 400;
    let mut pane = Pane::new("agent-measure", transcript(rows));
    let mut frames = 0;
    loop {
        let before = MEASURED.get();
        let more = pane.frame(vec![]).more;
        let measured = MEASURED.get() - before;
        assert!(measured < 40, "frame {frames}: {measured} rows measured");
        frames += 1;
        if !more {
            break;
        }
        assert!(frames < 2000, "measured within the frames asked for");
    }
    assert!(frames > 100, "measured over several frames: {frames}");
    let before = MEASURED.get();
    for _ in 0..10 {
        pane.frame(vec![]);
    }
    assert_eq!(MEASURED.get() - before, 0, "nothing measured at rest");
    crate::sight::ROWS.set(100);
}

/// An answer embeds a note (`![[Project]]`) that grows while the transcript is shown: the
/// answer's room follows the note (as the reading view's does), the rows after it move down,
/// and what is in sight is what drawing every row shows, at the top and at the end.
#[test]
fn an_embedded_note_that_grows_moves_the_rows_after_it() {
    let mut items = transcript(40);
    items[1] = Item::Text("Answer:\n\n![[Project]]".into());
    items[37] = Item::Text("Answer:\n\n![[Project]]".into());
    let mut culled = Pane::new("agent-embed", items.clone());
    let mut whole = Pane::new("agent-embed-whole", items);
    whole.whole = true;
    let grown: String = (0..12)
        .map(|i| format!("Paragraph {i} of the project.\n\n"))
        .collect();
    for offset in [1e6, 0.0] {
        for pane in [&mut culled, &mut whole] {
            pane.app
                .set_text(Path::new("Project.md"), "Project start".into());
            pane.until_rest(300);
            pane.scroll(offset);
            pane.until_rest(300);
        }
        let (mine, all) = (culled.frame(vec![]), whole.frame(vec![]));
        assert_eq!(in_view(&mine), in_view(&all), "at {offset}, before");
        for pane in [&mut culled, &mut whole] {
            pane.app.set_text(Path::new("Project.md"), grown.clone());
        }
        let (mine, all) = (culled.until_rest(300), whole.until_rest(300));
        assert!(
            in_view(&all)
                .iter()
                .any(|(t, _)| t.starts_with("Paragraph")),
            "at {offset}: the note grown is in sight"
        );
        assert_eq!(in_view(&mine), in_view(&all), "at {offset}, grown");
    }
}

/// A session that embeds a note (`![[Project]]`) left for another, the note grown meanwhile,
/// and the first one taken up again at the same width: the answer's room follows the note, and
/// what is in sight is what drawing every row shows.
#[test]
fn an_embed_grown_while_another_session_is_shown_moves_the_rows_after_it() {
    let mut first = transcript(30);
    first[27] = Item::Text("Answer:\n\n![[Project]]".into());
    let mut culled = Pane::new("agent-embed-switch", first.clone());
    let mut whole = Pane::new("agent-embed-switch-whole", first.clone());
    whole.whole = true;
    let grown: String = (0..12)
        .map(|i| format!("Paragraph {i} of the project.\n\n"))
        .collect();
    let mut views = vec![];
    for pane in [&mut culled, &mut whole] {
        let session = |pane: &mut Pane, id: &str, items: Vec<Item>| {
            let agent = notes_agent::agent_mut(&mut pane.app.core).unwrap();
            (agent.session.id, agent.session.items) = (id.into(), items);
        };
        pane.until_rest(300);
        session(pane, "other", transcript(12));
        pane.until_rest(300);
        pane.app.set_text(Path::new("Project.md"), grown.clone());
        pane.until_rest(300);
        session(pane, "first", first.clone());
        views.push(in_view(&pane.until_rest(300)));
    }
    assert!(views[1].iter().any(|(t, _)| t.starts_with("Paragraph")));
    assert_eq!(views[0], views[1]);
}

/// An answer streamed that begins with an embedded note (`![[Project]]`): what a frame looks
/// at to see whether the rooms still hold does not grow with the versions the answer went
/// through (only the rows there are keep what they embed), and at rest it is one look a frame
/// for the one embed there is.
#[test]
fn an_answer_streamed_with_an_embed_looks_at_it_once_a_frame() {
    let mut pane = Pane::new("agent-embed-stream", transcript(20));
    pane.app.set_text(
        Path::new("Project.md"),
        "Paragraph of the project.\n\n".repeat(200),
    );
    pane.until_rest(300);
    pane.streaming();
    if let Some(Item::Text(t)) = (notes_agent::agent_mut(&mut pane.app.core).unwrap())
        .session
        .items
        .last_mut()
    {
        *t = "![[Project]]\n\nThe project, explained:".into();
    }
    for n in 0..80 {
        pane.grow(&format!(" word{n} of the long road home"));
        let before = DEP_LOOKS.get();
        pane.frame(vec![]);
        let looked = DEP_LOOKS.get() - before;
        assert!(looked <= 8, "frame {n}: {looked} embedded notes looked at");
    }
    pane.app.run_cmd(Command::AgentStop);
    pane.until_rest(300);
    for _ in 0..5 {
        let before = DEP_LOOKS.get();
        pane.frame(vec![]);
        assert_eq!(DEP_LOOKS.get() - before, 1, "at rest");
    }
}

/// Tab moves the keyboard's focus through what takes it in the transcript (a link of an
/// answer, the label that changes a message, a thought, a tool's line, the buttons under the
/// last answer) as where every row is drawn, also to rows out of sight.
#[test]
fn tab_goes_through_the_transcript_as_where_all_are_drawn() {
    let mut items = transcript(150);
    for i in (1..150).step_by(12) {
        items[i] = Item::Text(format!("See [[A|link {i}]] here."));
    }
    let mut culled = Pane::new("agent-tab", items.clone());
    let mut whole = Pane::new("agent-tab-whole", items);
    whole.whole = true;
    // (the focus given to the first tool's line, as a screen reader or an arrow key gives it:
    // the field to type in keeps Tab, so the transcript is gone through from a control of its
    // own)
    for pane in [&mut culled, &mut whole] {
        pane.until_rest(300);
        pane.scroll(0.0);
        let shown = pane.until_rest(300);
        let at = (shown.texts.iter())
            .find(|(t, _)| t.contains("read Note 2.md"))
            .map(|(_, r)| r.center())
            .expect("the first tool's line is shown");
        pane.frame(vec![egui::Event::PointerMoved(at)]);
        let ctx = pane.ctx.clone();
        let hovered: Vec<egui::Id> =
            ctx.interaction_snapshot(|s| s.hovered.iter().copied().collect());
        let line = (hovered.into_iter()).find(|id| {
            ctx.read_response(*id)
                .is_some_and(|r| r.sense.is_focusable())
        });
        ctx.memory_mut(|m| m.request_focus(line.expect("the tool's line takes the focus")));
        pane.frame(vec![egui::Event::PointerMoved(Pos2::new(1.0, 1.0))]);
        pane.until_rest(300);
        assert!(ctx.memory(|m| m.focused()).is_some(), "focused");
    }
    let tab = egui::Event::Key {
        key: egui::Key::Tab,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    };
    let mut lowest = f32::MIN;
    for n in 0..80 {
        let mut focused = vec![];
        for pane in [&mut culled, &mut whole] {
            pane.frame(vec![tab.clone()]);
            pane.until_rest(300);
            let id = pane.ctx.memory(|m| m.focused());
            focused.push(id.and_then(|id| pane.ctx.read_response(id)).map(|r| r.rect));
        }
        assert_eq!(focused[0], focused[1], "tab {n}");
        lowest = lowest.max(focused[1].map_or(f32::MIN, |r| r.top()));
    }
    let view = VIEW.get();
    assert!(
        lowest > view.bottom() + 2.0 * view.height(),
        "Tab reached rows far out of sight: {lowest}"
    );
}

/// What can be clicked in the transcript works after it was scrolled out of sight and back:
/// a tool's line unfolds, a link of an answer opens its note.
#[test]
fn what_is_clicked_works_after_scrolling_out_and_back() {
    let mut items = transcript(120);
    items[1] = Item::Text("See [[A|the first note]] here.".into());
    let mut pane = Pane::new("agent-clicks", items);
    pane.until_rest(300);
    let click = |pane: &mut Pane, needle: &str| {
        let shown = pane.frame(vec![]);
        let at = (shown.texts.iter())
            .find(|(t, _)| t.contains(needle))
            .map(|(_, r)| r.center())
            .unwrap_or_else(|| panic!("{needle} is shown"));
        let button = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        pane.frame(vec![egui::Event::PointerMoved(at)]);
        pane.frame(vec![button(true)]);
        pane.frame(vec![button(false)]);
        pane.frame(vec![egui::Event::PointerMoved(Pos2::new(1.0, 1.0))]);
    };
    for _ in 0..2 {
        pane.scroll(0.0);
        pane.until_rest(300);
        pane.scroll(1e6);
        pane.until_rest(300);
    }
    pane.scroll(0.0);
    pane.until_rest(300);
    click(&mut pane, "read Note 2.md");
    assert!(pane.app.agent_ui.is_open(2), "the tool unfolds");
    pane.acts.clear();
    click(&mut pane, "the first note");
    assert!(
        (pane.acts.iter()).any(|a| matches!(a, Act::OpenLink(t) if t.starts_with('A'))),
        "the link is followed"
    );
}
