//! The reading view draws the blocks in sight only (PERFPLAN step 3.3, `md::rows`): what is in
//! sight is drawn where drawing every block draws it, and the text at the top of the view does
//! not move while the blocks above it are measured, after a jump, a fold, a change from outside,
//! another width or zoom, a picture whose header comes. Texts are compared where the painter
//! puts them (on whole pixels); only the frames egui asks for are run where it matters.
use super::*;

/// The window of these tests, as `frame_counts` has it.
const SCREEN: Vec2 = Vec2::new(1400.0, 900.0);

/// A long note: headings that fold, paragraphs that wrap once, several times or not, lists, a
/// quote, a table, code; blocks of other heights than one row a line (the guess).
pub(super) fn long_note(sections: usize) -> String {
    let words = "the apple of the orchard under the willow and the long road home ";
    let mut text = String::new();
    for i in 0..sections {
        text += &format!("## Heading {i}\n\n");
        text += &format!("Paragraph {i}a: {}\n\n", words.repeat(1 + i % 4));
        text += &format!(
            "- Item {i} one\n- Item {i} two, {}\n\n",
            words.repeat(i % 3)
        );
        if i % 5 == 0 {
            text += &format!(
                "| Cell {i} | B |\n|---|---|\n| {} | 2 |\n\n",
                words.repeat(2)
            );
        }
        if i % 7 == 3 {
            text += &format!("```\ncode {i}\nmore code\n```\n\n> Quote {i}: {words}\n\n");
        }
        text += &format!("Paragraph {i}b: short.\n\n");
    }
    text
}

/// What a frame of the window showed: the texts painted with their places (where the painter
/// puts them: at the pixel nearest to their place), and whether egui was asked for another
/// frame.
pub(super) struct Shown {
    pub(super) texts: Vec<(String, Rect)>,
    pub(super) more: bool,
    /// the text the frame copied
    pub(super) copied: Option<String>,
}

/// A window with a vault whose note `Long.md` is open in the reading view.
pub(super) struct Win {
    pub(super) app: App,
    pub(super) ctx: egui::Context,
    time: f64,
    /// every block drawn in each frame (`sight::WHOLE`)
    pub(super) whole: bool,
    /// the window's size (`frame`)
    pub(super) screen: Vec2,
    pub(super) _vault: Vault,
}

impl Win {
    pub(super) fn new(name: &str, files: &[(&str, &[u8])], zoom: f32) -> Win {
        let (vault, mut app) = Vault::open(name, files);
        app.open(PathBuf::from("Long.md"), false);
        app.core.ws.tabs[app.core.ws.active].mode = Mode::Reading;
        let ctx = egui::Context::default();
        ctx.options_mut(|o| o.max_passes = crate::sight::PASSES.try_into().unwrap());
        ctx.set_zoom_factor(zoom);
        Win {
            app,
            ctx,
            time: 0.0,
            whole: false,
            screen: SCREEN,
            _vault: vault,
        }
    }

    pub(super) fn frame(&mut self, events: Vec<egui::Event>) -> Shown {
        self.frame_at(self.screen, events)
    }

    pub(super) fn frame_at(&mut self, screen: Vec2, events: Vec<egui::Event>) -> Shown {
        self.time += 1.0 / 60.0;
        let mut input = egui::RawInput {
            time: Some(self.time),
            focused: true,
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, screen)),
            events,
            ..Default::default()
        };
        input
            .viewports
            .entry(egui::ViewportId::ROOT)
            .or_default()
            .monitor_size = Some(Vec2::new(2560.0, 1600.0));
        self.app.base_keys_hook(&self.ctx, &mut input);
        let mut frame = eframe::Frame::_new_kittest();
        crate::sight::WHOLE.set(self.whole);
        let app = &mut self.app;
        let mut out = self
            .ctx
            .run_ui(input, |ui| eframe::App::ui(app, ui, &mut frame));
        crate::sight::WHOLE.set(false);
        out.textures_delta.clear();
        let more = out
            .viewport_output
            .get(&egui::ViewportId::ROOT)
            .is_some_and(|v| v.repaint_delay.is_zero());
        let copied = out.platform_output.commands.iter().find_map(|c| match c {
            egui::OutputCommand::CopyText(t) => Some(t.clone()),
            _ => None,
        });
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
        Shown {
            texts,
            more,
            copied,
        }
    }

    /// Frames as egui asks for them, up to `cap` (a loop fails): the last.
    pub(super) fn until_rest(&mut self, cap: usize) -> Shown {
        for _ in 0..cap {
            let shown = self.frame(vec![]);
            if !shown.more {
                return shown;
            }
        }
        panic!("still asking for frames after {cap}");
    }

    /// The note's scroll area.
    pub(super) fn area(&self) -> egui::Id {
        let kept = self.app.reading.values().next().expect("a reading view");
        kept.sight.area().expect("drawn")
    }

    /// The largest offset of the note's view, as the last frame had it.
    fn max(&self) -> f32 {
        self.max_in(self.area())
    }

    /// The largest offset of the scroll area `id`, as the last frame had it.
    pub(super) fn max_in(&self, id: egui::Id) -> f32 {
        let state = egui::scroll_area::State::load(&self.ctx, id).expect("scrolled");
        let value = serde_json::to_value(state).unwrap();
        let max = &value["max_offset"];
        let max = max.get("y").or_else(|| max.get(1)).and_then(|m| m.as_f64());
        max.unwrap_or(0.0).max(0.0) as f32
    }

    /// The offset of the scroll area `id`, as the last frame left it.
    pub(super) fn offset_in(&self, id: egui::Id) -> f32 {
        let state = egui::scroll_area::State::load(&self.ctx, id).expect("scrolled");
        state.unclamped_offset().y
    }

    /// The keyboard's focus.
    fn focused(&self) -> Option<egui::Id> {
        self.ctx.memory(|m| m.focused())
    }

    /// The view scrolled to `y` (as a wheel or the thumb leaves it, between two frames).
    fn scroll(&self, y: f32) {
        self.scroll_in(self.area(), y);
    }

    /// The scroll area `id` scrolled to `y`, as `scroll`.
    pub(super) fn scroll_in(&self, id: egui::Id, y: f32) {
        // (within the content: one past its end springs back over the frames after)
        let y = y.min(self.max_in(id));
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

/// A key pressed.
pub(super) fn key(key: egui::Key, modifiers: egui::Modifiers) -> egui::Event {
    egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    }
}

/// The view of the note in the window (`md::rows::VIEW`, as the last frame had it).
fn view() -> Rect {
    crate::md::rows::VIEW.get()
}

/// The texts of the note's blocks painted in its view, by their places.
fn in_view(shown: &Shown) -> Vec<(String, Rect)> {
    let v = view();
    let body = |t: &str| {
        [
            "Heading",
            "Paragraph",
            "Item",
            "Cell",
            "code",
            "Quote",
            "B",
            "2",
        ]
        .iter()
        .any(|w| t.starts_with(w))
            || t.starts_with("the apple")
    };
    let mut t: Vec<(String, Rect)> = (shown.texts.iter())
        .filter(|(t, r)| body(t) && r.bottom() > v.top() + 1.0 && r.top() < v.bottom() - 1.0)
        .cloned()
        .collect();
    t.sort_by(|a, b| {
        (a.1.top(), a.1.left(), &a.0)
            .partial_cmp(&(b.1.top(), b.1.left(), &b.0))
            .unwrap()
    });
    t
}

/// The text at the top of the note's view and where it is.
fn top_text(shown: &Shown) -> (String, Rect) {
    in_view(shown).into_iter().next().expect("a text in sight")
}

/// What is in sight is drawn where drawing every block draws it (R7), at four zooms and five
/// places in the note, the note measured whole once the frames egui asks for are run; a frame
/// draws a few dozen blocks, not all.
#[test]
fn the_blocks_in_sight_are_drawn_where_all_are_drawn() {
    let note = long_note(80);
    let files: &[(&str, &[u8])] = &[("Long.md", note.as_bytes())];
    for zoom in [1.0, 1.1, 1.25, 1.5] {
        let mut culled = Win::new("reading-places", files, zoom);
        let mut whole = Win::new("reading-places-whole", files, zoom);
        whole.whole = true;
        culled.frame(vec![]);
        whole.frame(vec![]);
        for offset in [0.0, 333.3, 4000.0, 9000.0, 1e5] {
            for win in [&mut culled, &mut whole] {
                let mut frames = 0;
                loop {
                    win.scroll(offset);
                    if !win.frame(vec![]).more {
                        break;
                    }
                    frames += 1;
                    assert!(frames < 200, "measured within the frames asked for");
                }
            }
            culled.scroll(offset);
            let blocks = notes_core::test_hooks::BLOCKS_DRAWN.get();
            let shown = culled.frame(vec![]);
            let drawn = notes_core::test_hooks::BLOCKS_DRAWN.get() - blocks;
            let culled_view = (view(), in_view(&shown));
            whole.scroll(offset);
            let all = whole.frame(vec![]);
            let whole_view = (view(), in_view(&all));
            assert!(!whole_view.1.is_empty(), "zoom {zoom}, at {offset}");
            assert_eq!(culled_view, whole_view, "zoom {zoom}, at {offset}");
            assert!(drawn < 80, "zoom {zoom}, at {offset}: {drawn} blocks drawn");
        }
    }
}

/// Scrolled far down in the first frames of a note not measured yet: the text at the top of
/// the view stays where it is in every frame egui asks for while the blocks above it are
/// measured, and at rest.
#[test]
fn the_text_at_the_top_stays_while_the_blocks_above_are_measured() {
    let note = long_note(120);
    for zoom in [1.0, 1.25] {
        let mut win = Win::new("reading-still", &[("Long.md", note.as_bytes())], zoom);
        win.frame(vec![]);
        // (half way down what the guesses make of the note)
        win.scroll(win.max() / 2.0);
        let first = win.frame(vec![]);
        let top = top_text(&first);
        assert!(first.more, "the rest is measured in the frames after");
        let mut frames = 0;
        loop {
            let shown = win.frame(vec![]);
            assert_eq!(top_text(&shown), top, "zoom {zoom}, frame {frames}");
            if !shown.more {
                break;
            }
            frames += 1;
            assert!(frames < 200, "measured within the frames asked for");
        }
        assert!(frames > 2, "measured over several frames: {frames}");
    }
}

/// A jump to a heading far down a note not measured yet (the outline, a link to `#heading`,
/// find): the heading is at the top of the view from the first frame, and stays there while
/// the blocks above it are measured.
#[test]
fn a_jump_far_down_lands_on_the_heading_and_stays() {
    let note = long_note(120);
    let line = note.lines().position(|l| l == "## Heading 97").unwrap();
    let mut win = Win::new("reading-jump", &[("Long.md", note.as_bytes())], 1.0);
    win.frame(vec![]);
    win.app.scroll_to = Some(line);
    let first = win.frame(vec![]);
    let top = top_text(&first);
    assert_eq!(top.0, "Heading 97");
    // (below the room a heading leaves above it)
    assert!(
        (top.1.top() - view().top()).abs() < 20.0,
        "{top:?} {:?}",
        view()
    );
    loop {
        let shown = win.frame(vec![]);
        assert_eq!(top_text(&shown), top);
        if !shown.more {
            break;
        }
    }
}

/// The window made narrower and the zoom changed far down: the block at the top of the view
/// stays there, its first row where it was when the width alone changed.
#[test]
fn another_width_or_zoom_keeps_the_block_at_the_top() {
    let note = long_note(120);
    let mut win = Win::new("reading-width", &[("Long.md", note.as_bytes())], 1.0);
    win.app.readable = false;
    win.frame(vec![]);
    win.until_rest(300);
    win.scroll(15_000.0);
    let top = top_text(&win.until_rest(10));
    for (i, width) in [1300.0, 1150.0].into_iter().enumerate() {
        let shown = win.frame_at(Vec2::new(width, 900.0), vec![]);
        let now = top_text(&shown);
        assert_eq!(
            now.0.split(':').next(),
            top.0.split(':').next(),
            "at {width}"
        );
        assert!(
            (now.1.top() - top.1.top()).abs() < 1.0,
            "at {width}, {i}: {now:?} {top:?}"
        );
    }
    win.ctx.set_zoom_factor(1.25);
    let at = win.frame_at(Vec2::new(1150.0, 900.0), vec![]);
    let zoomed = top_text(&at);
    assert_eq!(
        zoomed.0.split(':').next(),
        top.0.split(':').next(),
        "zoomed"
    );
}

/// The window's edge dragged narrower a few points a frame with a button held (as a
/// sidebar's edge is): in every frame what is in sight is drawn where drawing every block
/// draws it at that width and offset (R4: the text reflows at the real width, nothing
/// overlaps or leaves a gap).
#[test]
fn a_width_dragged_with_a_button_held_reflows_what_is_in_sight() {
    let note = long_note(80);
    let files: &[(&str, &[u8])] = &[("Long.md", note.as_bytes())];
    let mut culled = Win::new("reading-drag", files, 1.0);
    let mut whole = Win::new("reading-drag-whole", files, 1.0);
    whole.whole = true;
    for win in [&mut culled, &mut whole] {
        win.app.readable = false;
        win.frame(vec![]);
        win.until_rest(300);
    }
    culled.scroll(4000.0);
    culled.until_rest(300);
    // (on the margin left of the note's column)
    let at = egui::pos2(view().left() + 4.0, view().center().y);
    culled.frame(vec![egui::Event::PointerMoved(at)]);
    culled.frame(vec![egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    }]);
    for k in 1..=12 {
        let size = Vec2::new(1400.0 - 31.0 * k as f32, 900.0);
        let shown = culled.frame_at(size, vec![]);
        let mine = in_view(&shown);
        let top = mine[0].clone();
        // (every block drawn at this width, its offset such that the same text is at the top:
        // its block brought to the top, then moved by where the text is)
        let wid = whole.area();
        let start: String = top.0.chars().take(12).collect();
        whole.app.scroll_to = note.lines().position(|l| l.contains(&start));
        whole.frame_at(size, vec![]);
        let mut offset = whole.offset_in(wid);
        let mut all = whole.frame_at(size, vec![]);
        for _ in 0..50 {
            whole.scroll_in(wid, offset);
            all = whole.frame_at(size, vec![]);
            let there = (all.texts.iter())
                .find(|(t, _)| *t == top.0)
                .map(|t| t.1.top());
            let off = there.map_or(0.0, |y| y - top.1.top());
            if !all.more && off == 0.0 {
                break;
            }
            offset += off;
        }
        assert_eq!(mine, in_view(&all), "frame {k}");
    }
}

/// A heading above the view folded, then unfolded, and the note changed from outside (lines
/// added above the view, as a sync would): the text at the top of the view stays where it is.
#[test]
fn a_fold_or_a_change_above_keeps_the_text_at_the_top() {
    let note = long_note(120);
    let (vault, mut app) = Vault::open("reading-fold", &[("Long.md", note.as_bytes())]);
    app.open(PathBuf::from("Long.md"), false);
    app.core.ws.tabs[app.core.ws.active].mode = Mode::Reading;
    let mut win = Win {
        app,
        ctx: egui::Context::default(),
        time: 0.0,
        whole: false,
        screen: SCREEN,
        _vault: vault,
    };
    win.frame(vec![]);
    win.until_rest(300);
    win.scroll(15_000.0);
    let top = top_text(&win.until_rest(10));
    let heading = note.lines().position(|l| l == "## Heading 3").unwrap();
    let ctx = win.ctx.clone();
    for what in ["folded", "unfolded"] {
        win.app.apply(Act::Fold(heading), &ctx);
        let first = win.frame(vec![]);
        assert_eq!(top_text(&first), top, "{what}");
        assert_eq!(top_text(&win.until_rest(50)), top, "{what}, at rest");
    }
    let path = win._vault.0.join("Long.md");
    std::fs::write(
        &path,
        format!("# Added\n\nA paragraph added above.\n\n{note}"),
    )
    .unwrap();
    win.app.rescan();
    let first = win.frame(vec![]);
    assert_eq!(top_text(&first), top, "changed outside");
    assert_eq!(
        top_text(&win.until_rest(50)),
        top,
        "changed outside, at rest"
    );
}

/// A picture above the view whose header is read while the view is far down (read ahead, as
/// the blocks above are measured: it was never drawn): its room comes with the header, and
/// the text at the top of the view does not move.
#[test]
fn a_picture_above_keeps_the_text_at_the_top() {
    let png = {
        let mut out = vec![];
        let img = image::RgbaImage::new(400, 900);
        img.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
            .unwrap();
        out
    };
    // (below the first screen: its header is not read for drawing it)
    let note = format!("{}![[pic.png]]\n\n{}", long_note(20), long_note(60));
    let mut win = Win::new(
        "reading-picture",
        &[("Long.md", note.as_bytes()), ("pic.png", &png)],
        1.0,
    );
    win.frame(vec![]);
    win.scroll(win.max() / 2.0);
    let top = top_text(&win.frame(vec![]));
    for _ in 0..100 {
        crate::loads::settle();
        let shown = win.frame(vec![]);
        assert_eq!(top_text(&shown), top);
        if !shown.more {
            break;
        }
    }
    let size = crate::files::known_picture_size(&win.ctx, &win._vault.0.join("pic.png"));
    assert!(size.flatten().is_some(), "the header was read ahead");
}

/// Tab goes through the links, folds and checkboxes of the note as when every block is drawn,
/// also from the title down past the blocks in sight, and back with Shift+Tab.
#[test]
fn tab_reaches_what_it_reached() {
    let words = "the apple of the orchard under the willow ";
    let mut note = String::new();
    for i in 0..150 {
        note += &match i % 6 {
            0 => format!("Paragraph {i} with a [[Link {i}]] in it.\n\n"),
            3 => format!("- [ ] Item {i} to do\n\n"),
            _ => format!("Paragraph {i}: {}\n\n", words.repeat(1 + i % 3)),
        };
    }
    let focus = |whole: bool| {
        let name = if whole {
            "reading-tab-whole"
        } else {
            "reading-tab"
        };
        let mut win = Win::new(name, &[("Long.md", note.as_bytes())], 1.0);
        win.whole = whole;
        win.frame(vec![]);
        win.frame(vec![]);
        // (from the note's title)
        win.app.focus_title = Some(PathBuf::from("Long.md"));
        win.frame(vec![]);
        win.frame(vec![]);
        let mut seen = vec![];
        for (tabs, back) in [(3, 0), (30, 0), (12, 5), (20, 0)] {
            for _ in 0..tabs {
                win.frame(vec![key(egui::Key::Tab, egui::Modifiers::NONE)]);
                win.frame(vec![]);
            }
            for _ in 0..back {
                win.frame(vec![key(egui::Key::Tab, egui::Modifiers::SHIFT)]);
                win.frame(vec![]);
            }
            seen.push(win.ctx.memory(|m| m.focused()));
        }
        seen
    };
    let culled = focus(false);
    assert!(culled.iter().all(Option::is_some), "{culled:?}");
    assert_eq!(culled, focus(true));
}

/// Another note opened in the tab and this one again: it is where it was, the same text at
/// the same place at the top of the view (its rooms and view kept for the scroll area).
#[test]
fn a_note_opened_again_is_where_it_was() {
    let note = long_note(120);
    let other = long_note(10);
    let mut win = Win::new(
        "reading-again",
        &[("Long.md", note.as_bytes()), ("Other.md", other.as_bytes())],
        1.0,
    );
    win.frame(vec![]);
    win.scroll(win.max() / 2.0);
    let top = top_text(&win.until_rest(300));
    win.app.open(PathBuf::from("Other.md"), false);
    win.until_rest(300);
    win.app.open(PathBuf::from("Long.md"), false);
    let first = win.frame(vec![]);
    assert_eq!(top_text(&first), top);
    assert_eq!(top_text(&win.until_rest(300)), top, "at rest");
}

/// A selection dragged from a paragraph near the top to one near the bottom of the view
/// copies the same text as where every block is drawn. (One dragged past the view is let go
/// of by egui itself, drawn or not: it keeps a selection only while it sees both its ends.)
#[test]
fn a_selection_over_the_view_copies_what_it_copied() {
    let note: String = (0..200)
        .map(|i| format!("Paragraph {i}: the apple of the orchard.\n\n"))
        .collect();
    let copy = |whole: bool| {
        let mut win = Win::new("reading-select", &[("Long.md", note.as_bytes())], 1.0);
        win.whole = whole;
        win.frame(vec![]);
        let shown = win.frame(vec![]);
        let at = |name: &str| {
            (in_view(&shown).into_iter())
                .find(|(t, _)| t.starts_with(name))
                .map(|(_, r)| r.left_center())
                .expect("in sight")
        };
        let (start, low) = (at("Paragraph 2:"), at("Paragraph 20:"));
        let button = |pos: Pos2, pressed: bool| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        win.frame(vec![egui::Event::PointerMoved(start)]);
        win.frame(vec![button(start, true)]);
        for k in 1..=10 {
            let to = start + (low - start) * (k as f32 / 10.0);
            win.frame(vec![egui::Event::PointerMoved(to)]);
        }
        win.frame(vec![button(low, false)]);
        win.frame(vec![]);
        win.frame(vec![egui::Event::Copy]).copied.expect("copied")
    };
    let copied = copy(false);
    assert!(copied.starts_with("Paragraph 2:"), "{copied:.60}");
    for i in 3..20 {
        assert!(
            copied.contains(&format!("Paragraph {i}:")),
            "{i} in {copied}"
        );
    }
    assert_eq!(copied, copy(true));
}

/// Live Preview scrolled far down, then the reading view of the note for the first time (or
/// after its rooms were let go of), then Live Preview again: each opens on the block that was
/// at the top of the view (the view began in), at its top, the reading view drawing the note
/// from its first frame on; from Source too, where the view is.
#[test]
fn another_mode_opens_on_the_block_at_the_top() {
    let note = long_note(120);
    let mut win = Win::new("reading-switch", &[("Long.md", note.as_bytes())], 1.0);
    let tab = win.app.core.ws.active;
    win.frame(vec![]);
    let id = win.area();
    let mode = |win: &mut Win, mode: Mode| win.app.core.ws.tabs[tab].mode = mode;
    // (the first block of the note whose top is in the view, in either mode)
    let first = |shown: &Shown| {
        let mut t = in_view(shown);
        t.retain(|(_, r)| r.top() >= view().top() - 1.0);
        t.into_iter().next().expect("a text in the view").0
    };
    mode(&mut win, Mode::Live);
    win.app.reading.clear();
    win.until_rest(50);
    win.scroll_in(id, 8000.0);
    // (the block the view begins in: its top may be above the view)
    let began = in_view(&win.until_rest(50))
        .into_iter()
        .find(|(_, r)| r.bottom() > view().top());
    let live = began.expect("a text in the view").0;
    mode(&mut win, Mode::Reading);
    let opened = win.frame(vec![]);
    assert_eq!(first(&opened), live, "the reading view's first frame");
    let reading = win.until_rest(300);
    assert_eq!(first(&reading), live, "the reading view");
    mode(&mut win, Mode::Live);
    assert_eq!(first(&win.until_rest(50)), live, "Live Preview again");
    // (from Source, which knows no block at the top: where egui keeps the view, drawn in the
    // first frame)
    mode(&mut win, Mode::Source);
    win.until_rest(50);
    win.app.reading.clear();
    mode(&mut win, Mode::Reading);
    let opened = win.frame(vec![]);
    assert!(
        !in_view(&opened).is_empty(),
        "the first frame from Source draws the note"
    );
}

/// A mode switch where the view begins in the title or the properties (at the top, as a note
/// opens, or inside the properties) keeps the offset, in both directions, from the first
/// frame: the head is drawn the same in both modes. Where it begins in the blocks the other
/// mode opens on the top of the block it began in; at the very end, the end stays in view.
#[test]
fn a_mode_switch_keeps_the_head_and_the_end() {
    let note = with_properties(&long_note(120));
    let last = "Paragraph 119a";
    let mut win = Win::new("reading-switch-head", &[("Long.md", note.as_bytes())], 1.0);
    let tab = win.app.core.ws.active;
    win.frame(vec![]);
    let id = win.area();
    let at = |shown: &Shown, text: &str| {
        (shown.texts.iter())
            .find(|(t, r)| t == text && view().contains(r.center()))
            .map(|t| t.1.top())
    };
    for (from, to) in [(Mode::Live, Mode::Reading), (Mode::Reading, Mode::Live)] {
        for place in ["top", "properties", "blocks", "end"] {
            win.app.core.ws.tabs[tab].mode = from;
            win.until_rest(300);
            let y = match place {
                "top" => 0.0,
                "properties" => 250.0,
                "blocks" => 9000.0,
                _ => win.max_in(id) + 1000.0,
            };
            win.scroll_in(id, y);
            let before = win.until_rest(300);
            win.app.core.ws.tabs[tab].mode = to;
            let after = win.frame(vec![]);
            let case = format!("{from:?} to {to:?}, {place}");
            match place {
                "top" | "properties" => {
                    let keys = ["key4", "key14", "key20"];
                    let seen: Vec<&str> = (keys.into_iter())
                        .filter(|k| at(&before, k).is_some())
                        .collect();
                    assert!(!seen.is_empty(), "{case}: properties in view before");
                    for text in seen {
                        assert_eq!(at(&after, text), at(&before, text), "{case}: {text}");
                    }
                    if place == "top" {
                        assert!(at(&after, "Long").is_some(), "{case}: the title");
                    }
                }
                "blocks" => {
                    // (the block the view began in, at the top: its top, as the modes draw it
                    // at other heights)
                    let began = (in_view(&before).into_iter())
                        .find(|(_, r)| r.bottom() > view().top())
                        .expect("a text in the view");
                    let mut t = in_view(&after);
                    t.retain(|(_, r)| r.top() >= view().top() - 1.0);
                    let first = t.into_iter().next().expect("a text in the view");
                    assert_eq!(first.0, began.0, "{case}");
                    assert!(first.1.top() - view().top() < 30.0, "{case}: {first:?}");
                }
                _ => {
                    let has = |s: &Shown| in_view(s).iter().any(|(t, _)| t.starts_with(last));
                    assert!(has(&before), "{case}: the end before");
                    assert!(has(&after), "{case}: the end");
                }
            }
        }
    }
}

/// The front matter of a note with many properties: its title and properties are drawn above
/// its blocks.
fn with_properties(note: &str) -> String {
    let props: String = (0..30).map(|i| format!("key{i}: value {i}\n")).collect();
    format!("---\n{props}---\n{note}")
}

/// A jump to a heading of a note not drawn before, many properties above its blocks (a link
/// `[[Long#Heading 97]]` followed): the heading is at the top of the view from the first
/// frame, and stays.
#[test]
fn a_jump_into_a_note_not_drawn_lands_below_its_properties() {
    let note = with_properties(&long_note(120));
    let line = note.lines().position(|l| l == "## Heading 97").unwrap();
    let mut win = Win::new("reading-jump-props", &[("Long.md", note.as_bytes())], 1.0);
    win.app.scroll_to = Some(line);
    for frame in 0.. {
        let shown = win.frame(vec![]);
        let top = top_text(&shown);
        assert_eq!(top.0, "Heading 97", "frame {frame}");
        assert!(
            (top.1.top() - view().top()).abs() < 20.0,
            "frame {frame}: {top:?}"
        );
        if !shown.more {
            break;
        }
        assert!(frame < 300, "at rest");
    }
}

/// A jump right after opening to a heading near the end of a note, the many paragraphs below
/// it longer than guessed (one row a line), more than are measured besides those in sight: the
/// heading is at the top in every frame from the first, as they are measured.
#[test]
fn a_jump_near_the_end_lands_on_the_heading() {
    let words = "the apple of the orchard under the willow and the long road home ".repeat(3);
    let mut note = long_note(60);
    note += "## Heading End\n\n";
    for i in 0..25 {
        note += &format!("Paragraph L{i}: {words}\n\n");
    }
    let line = note.lines().position(|l| l == "## Heading End").unwrap();
    let mut win = Win::new("reading-jump-end", &[("Long.md", note.as_bytes())], 1.0);
    // (a tall window: the paragraphs below the heading, as guessed, end above its bottom)
    let screen = Vec2::new(SCREEN.x, 1600.0);
    win.app.scroll_to = Some(line);
    for frame in 0.. {
        let shown = win.frame_at(screen, vec![]);
        let top = top_text(&shown);
        assert_eq!(top.0, "Heading End", "frame {frame}");
        assert!(
            (top.1.top() - view().top()).abs() < 20.0,
            "frame {frame}: {top:?}"
        );
        if !shown.more {
            break;
        }
        assert!(frame < 300, "at rest");
    }
}

/// The same task under several headings, the first at the top of the view: ticked, it stays
/// at the top with what follows it; an identical line added above (another pane, a sync)
/// does not move it either.
#[test]
fn identical_blocks_keep_the_one_at_the_top() {
    let mut note = String::new();
    for s in 0..6 {
        note += &format!("## Heading {s}\n\n- [ ] Item review\n\n");
        for j in 0..30 {
            note += &format!("Paragraph {s}-{j}.\n\n");
        }
    }
    let line = note.lines().position(|l| l == "- [ ] Item review").unwrap();
    let mut win = Win::new("reading-same", &[("Long.md", note.as_bytes())], 1.0);
    win.frame(vec![]);
    win.until_rest(300);
    win.app.scroll_to = Some(line);
    let at_rest = win.until_rest(300);
    let texts = |shown: &Shown| -> Vec<String> {
        in_view(shown).into_iter().take(2).map(|t| t.0).collect()
    };
    assert_eq!(texts(&at_rest), ["Item review", "Paragraph 0-0."]);
    let top = top_text(&at_rest);
    let ctx = win.ctx.clone();
    win.app
        .apply(Act::ToggleTask(PathBuf::from("Long.md"), line), &ctx);
    let ticked = win.frame(vec![]);
    assert_eq!(texts(&ticked), ["Item review", "Paragraph 0-0."], "ticked");
    assert_eq!(top_text(&ticked).1.top(), top.1.top(), "ticked");
    let now = std::fs::read_to_string(win._vault.0.join("Long.md")).unwrap();
    assert!(now.contains("- [x] Item review"), "{:.80}", now);
    std::fs::write(
        win._vault.0.join("Long.md"),
        format!("- [ ] Item review\n\n{now}"),
    )
    .unwrap();
    win.app.rescan();
    let added = win.frame(vec![]);
    assert_eq!(
        texts(&added),
        ["Item review", "Paragraph 0-0."],
        "added above"
    );
    assert_eq!(top_text(&added).1.top(), top.1.top(), "added above");
}

/// The notes a base lists: many, so that its table is higher than the room it waits in.
pub(super) fn books(n: usize) -> Vec<(String, Vec<u8>)> {
    (0..n)
        .map(|i| {
            let text = format!("---\ntags: [book]\n---\nA book {i}");
            (format!("Book {i}.md"), text.into_bytes())
        })
        .collect()
}

/// A base whose rows come after the frame it is first drawn in, higher than the room it waits
/// in: in no frame is the paragraph after it drawn over it.
#[test]
fn a_base_that_comes_pushes_down_what_follows() {
    let base =
        "filters:\n  and:\n    - file.hasTag(\"book\")\nviews:\n  - type: table\n    name: Books\n";
    let note = "Paragraph before.\n\n![[Books.base]]\n\nParagraph after the base.\n";
    let books = books(30);
    let mut files: Vec<(&str, &[u8])> = vec![
        ("Long.md", note.as_bytes()),
        ("Books.base", base.as_bytes()),
    ];
    files.extend(books.iter().map(|(n, t)| (n.as_str(), t.as_slice())));
    let mut win = Win::new("reading-base-comes", &files, 1.0);
    let mut rows = 0;
    for frame in 0..200 {
        crate::loads::settle();
        let shown = win.frame(vec![]);
        let after = (shown.texts.iter()).find(|(t, _)| t == "Paragraph after the base.");
        let drawn: Vec<&Rect> = (shown.texts.iter())
            .filter(|(t, r)| t.starts_with("Book ") && r.left() > view().left())
            .map(|(_, r)| r)
            .collect();
        rows = rows.max(drawn.len());
        if let Some((_, after)) = after {
            for r in drawn {
                assert!(
                    r.bottom() <= after.top() + 1.0,
                    "frame {frame}: {r:?} over {after:?}"
                );
            }
        }
        if !shown.more && rows > 0 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert!(rows >= 10, "the base's rows drawn: {rows}");
}

/// A PDF of several pages, as export makes it.
pub(super) fn report_pdf() -> Vec<u8> {
    let words = "the apple of the orchard under the willow and the long road home ".repeat(40);
    let md: String = (0..12)
        .map(|i| format!("# Page {i}\n\n{words}\n\n"))
        .collect();
    notes_core::export::pdf("Report", &md)
}

/// Frames until the embedded PDF says how many pages it has: that frame.
pub(super) fn until_pages(win: &mut Win) -> Shown {
    for _ in 0..500 {
        let shown = win.frame(vec![]);
        if shown.texts.iter().any(|(t, _)| t.ends_with(" pages")) {
            return shown;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("the PDF was not read");
}

/// A short note beginning with an embedded PDF: the PDF's view is as high as it is at most
/// (480 points: it has room in the note's column, as when every block is drawn) from the
/// frame its pages come in, and does not grow after.
#[test]
fn an_embedded_pdf_opens_at_its_height() {
    let note = "![[Report.pdf]]\n\nParagraph after the PDF.\n";
    let pdf = report_pdf();
    let mut win = Win::new(
        "reading-pdf",
        &[("Long.md", note.as_bytes()), ("Report.pdf", &pdf)],
        1.0,
    );
    let gap = |shown: &Shown| {
        let at = |w: &str| {
            (shown.texts.iter())
                .find(|(t, _)| t.ends_with(w))
                .map(|t| t.1)
        };
        let (pages, after) = (at(" pages").unwrap(), at("after the PDF.").unwrap());
        after.top() - pages.bottom()
    };
    let first = gap(&until_pages(&mut win));
    assert!(first > 480.0, "{first}");
    for _ in 0..30 {
        let shown = win.frame(vec![]);
        assert_eq!(gap(&shown), first);
    }
}

/// An embedded PDF zoomed, scrolled out of sight for longer than its viewer is kept while it
/// is not drawn, and back: it is as it was left (its viewer kept for the note shown).
#[test]
fn an_embed_out_of_sight_keeps_what_was_set() {
    let filler: String = (0..200).map(|i| format!("Paragraph {i}.\n\n")).collect();
    let note = format!("![[Report.pdf]]\n\n{filler}");
    let pdf = report_pdf();
    let mut win = Win::new(
        "reading-pdf-kept",
        &[("Long.md", note.as_bytes()), ("Report.pdf", &pdf)],
        1.0,
    );
    let shown = until_pages(&mut win);
    let plus = (shown.texts.iter())
        .find(|(t, _)| t == "+")
        .expect("zoom in")
        .1;
    let button = |pressed: bool| egui::Event::PointerButton {
        pos: plus.center(),
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    win.frame(vec![egui::Event::PointerMoved(plus.center())]);
    win.frame(vec![button(true)]);
    win.frame(vec![button(false)]);
    let zoomed = win.frame(vec![egui::Event::PointerMoved(Pos2::new(5.0, 5.0))]);
    assert!(zoomed.texts.iter().any(|(t, _)| t == "120%"), "zoomed");
    crate::media::KEEP_FOR.set(Some(std::time::Duration::from_millis(100)));
    win.scroll(win.max());
    win.until_rest(300);
    for _ in 0..3 {
        std::thread::sleep(std::time::Duration::from_millis(150));
        win.frame(vec![]);
    }
    win.scroll(0.0);
    let back = win.until_rest(300);
    crate::media::KEEP_FOR.set(None);
    assert!(back.texts.iter().any(|(t, _)| t == "120%"), "kept");
}

/// The arrow of a folding heading with the keyboard's focus (where Tab put it), scrolled out
/// of sight: it keeps the focus; and the arrow keys move the focus as when every block is
/// drawn, also to an arrow out of sight.
#[test]
fn a_fold_arrow_keeps_the_focus() {
    let note = long_note(60);
    let focus = |whole: bool| {
        let name = if whole {
            "reading-arrow-whole"
        } else {
            "reading-arrow"
        };
        let mut win = Win::new(name, &[("Long.md", note.as_bytes())], 1.0);
        win.whole = whole;
        win.frame(vec![]);
        win.until_rest(300);
        win.app.focus_title = Some(PathBuf::from("Long.md"));
        win.frame(vec![]);
        win.frame(vec![]);
        // (from the title, the arrows of the headings: that of "Heading 5")
        for _ in 0..6 {
            win.frame(vec![key(egui::Key::Tab, egui::Modifiers::NONE)]);
            win.frame(vec![]);
        }
        let arrow = win.focused();
        let mut seen = vec![arrow];
        // (scrolled away: the heading out of sight above, the focus kept)
        let at = win.offset_in(win.area());
        win.scroll(at + 3000.0);
        win.frame(vec![]);
        win.frame(vec![]);
        seen.push(win.focused());
        // (the heading of the arrow at the bottom of the view: down goes to the arrow below
        // it, out of sight)
        let line = note.lines().position(|l| l == "## Heading 5").unwrap();
        win.app.scroll_to = Some(line);
        let shown = win.until_rest(50);
        assert_eq!(top_text(&shown).0, "Heading 5");
        let at = win.offset_in(win.area());
        win.scroll(at - view().height() + 40.0);
        let shown = win.until_rest(50);
        let h5 = (shown.texts.iter())
            .find(|(t, _)| t == "Heading 5")
            .expect("in sight")
            .1;
        assert!(
            h5.bottom() < view().bottom() && h5.top() > view().bottom() - 80.0,
            "{h5:?}"
        );
        win.frame(vec![key(egui::Key::ArrowDown, egui::Modifiers::NONE)]);
        win.frame(vec![]);
        seen.push(win.focused());
        seen
    };
    let culled = focus(false);
    assert!(culled.iter().all(Option::is_some), "{culled:?}");
    assert_eq!(culled[0], culled[1], "kept out of sight");
    assert_ne!(culled[1], culled[2], "moved down");
    assert_eq!(culled, focus(true));
}

/// "Backlinks in document" below a long note with links near both ends: Shift+Tab from the
/// end through the backlinks into the note and Tab back reach what they reach where every
/// block is drawn, and keep it in the frame after (the ids of what is drawn below the blocks
/// do not depend on how many blocks are drawn).
#[test]
fn tab_through_the_backlinks_keeps_their_ids() {
    let mut note = String::from("Paragraph first with a [[Link A]] in it.\n\n");
    for i in 0..150 {
        note += &format!("Paragraph {i}: the apple of the orchard.\n\n");
    }
    note += "Paragraph last with a [[Link B]] in it.\n";
    let linkers: Vec<(String, String)> = (0..3)
        .map(|i| {
            (
                format!("Linker {i}.md"),
                format!("A line about [[Long]] {i}."),
            )
        })
        .collect();
    let focus = |whole: bool| {
        let name = if whole {
            "reading-back-whole"
        } else {
            "reading-back"
        };
        let mut files: Vec<(&str, &[u8])> = vec![("Long.md", note.as_bytes())];
        files.extend(linkers.iter().map(|(n, t)| (n.as_str(), t.as_bytes())));
        let mut win = Win::new(name, &files, 1.0);
        win.whole = whole;
        win.app.doc_backlinks = true;
        win.frame(vec![]);
        win.until_rest(300);
        win.scroll(1e6);
        win.until_rest(300);
        let mut seen = vec![];
        for (n, m) in [(6, egui::Modifiers::SHIFT), (4, egui::Modifiers::NONE)] {
            for _ in 0..n {
                win.frame(vec![key(egui::Key::Tab, m)]);
                seen.push(win.focused());
                win.frame(vec![]);
                seen.push(win.focused());
            }
        }
        seen
    };
    let culled = focus(false);
    assert!(culled.iter().all(Option::is_some), "{culled:?}");
    assert_eq!(culled, focus(true));
}

/// A note of many embedded notes, at rest: no block is measured (an embedded note's room is
/// sure for its text, measured again only when that changes).
#[test]
fn a_note_of_many_embeds_at_rest_measures_nothing() {
    let note: String = (0..40)
        .map(|i| format!("## Heading {i}\n\n![[Meeting {i}]]\n\n"))
        .collect();
    let meetings: Vec<(String, String)> = (0..40)
        .map(|i| {
            let text: String = (0..20)
                .map(|j| format!("Point {i}-{j} of the meeting.\n\n"))
                .collect();
            (format!("Meeting {i}.md"), text)
        })
        .collect();
    let mut files: Vec<(&str, &[u8])> = vec![("Long.md", note.as_bytes())];
    files.extend(meetings.iter().map(|(n, t)| (n.as_str(), t.as_bytes())));
    let mut win = Win::new("reading-embeds", &files, 1.0);
    win.frame(vec![]);
    win.until_rest(300);
    let before = crate::md::measure::MEASURED.get();
    for _ in 0..5 {
        win.frame(vec![]);
    }
    assert_eq!(crate::md::measure::MEASURED.get() - before, 0);
    // (an embedded note changed: measured again)
    win.app
        .set_text(Path::new("Meeting 0.md"), "One line now.".into());
    win.frame(vec![]);
    assert!(
        crate::md::measure::MEASURED.get() > before,
        "measured again"
    );
}

/// Two panes side by side on the note in the reading view: each has its own place and rooms;
/// the one scrolled moves, the other does not.
#[test]
fn split_panes_keep_their_own_places() {
    let note = long_note(120);
    let mut win = Win::new("reading-split", &[("Long.md", note.as_bytes())], 1.0);
    win.frame(vec![]);
    win.app.split(false);
    win.app.core.ws.tabs[win.app.core.ws.active].mode = Mode::Reading;
    win.frame(vec![]);
    win.until_rest(300);
    let mid = (win.app.left_w + SCREEN.x) / 2.0;
    let side = |shown: &Shown, right: bool| -> Vec<(String, Rect)> {
        let mut t: Vec<(String, Rect)> = (shown.texts.iter())
            .filter(|(t, r)| {
                (r.center().x > mid) == right
                    && (t.starts_with("Paragraph") || t.starts_with("Heading"))
                    && r.top() > 120.0
                    && r.bottom() < SCREEN.y - 40.0
            })
            .cloned()
            .collect();
        t.sort_by(|a, b| a.1.top().total_cmp(&b.1.top()));
        t
    };
    let rest = win.frame(vec![]);
    let (left, right) = (side(&rest, false), side(&rest, true));
    assert!(!left.is_empty() && !right.is_empty());
    let wheel = egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: Vec2::new(0.0, -400.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
        modifiers: egui::Modifiers::NONE,
    };
    let over = Pos2::new(SCREEN.x * 0.85, 400.0);
    win.frame(vec![egui::Event::PointerMoved(over)]);
    for _ in 0..10 {
        win.frame(vec![wheel.clone()]);
    }
    let moved = win.until_rest(300);
    assert_eq!(side(&moved, false), left, "the other pane");
    assert_ne!(side(&moved, true), right, "the pane scrolled");
}

/// A note in two panes, typed at the top of its blocks in Live Preview in one, the reading
/// view in the other at its top and inside its properties: the reading pane keeps its offset
/// (its title and properties where they were), not following its first block down.
#[test]
fn text_typed_above_keeps_a_view_in_the_head() {
    let note = with_properties(&long_note(40));
    let body = note.find("---\n## Heading 0").unwrap() + 4;
    let mut win = Win::new("reading-typed-head", &[("Long.md", note.as_bytes())], 1.0);
    win.frame(vec![]);
    win.app.split(false);
    win.app.core.ws.tabs[win.app.core.ws.active].mode = Mode::Live;
    win.frame(vec![]);
    win.until_rest(300);
    let id = win.area();
    let mid = (win.app.left_w + SCREEN.x) / 2.0;
    let at = |shown: &Shown, name: &str| {
        (shown.texts.iter())
            .find(|(t, r)| t == name && r.center().x < mid && view().contains(r.center()))
            .map(|t| t.1.top())
    };
    for offset in [0.0, 250.0] {
        win.scroll_in(id, offset);
        let before = win.until_rest(300);
        let key = at(&before, "key14").expect("the properties in view");
        let mut text = win
            .app
            .core
            .vault
            .note(Path::new("Long.md"))
            .unwrap()
            .text
            .clone();
        for k in 0..5 {
            text.insert_str(body, &format!("Typed paragraph {offset} {k}.\n\n"));
            win.app.set_text(Path::new("Long.md"), text.clone());
            for frame in 0..5 {
                let shown = win.frame(vec![]);
                assert_eq!(
                    at(&shown, "key14"),
                    Some(key),
                    "at {offset}, {k}, frame {frame}"
                );
            }
        }
    }
}

/// A note `text` (with the `files` it embeds) in two panes of a window `height` high, Live
/// Preview in the focused one and the reading view in the other, all it embeds come; jumped
/// to in the reading pane at `line`, then the frames after it, the loads' work done between.
fn two_panes(name: &str, text: &str, files: &[(&str, &[u8])], line: usize, height: f32) -> Win {
    let mut all = vec![("Long.md", text.as_bytes())];
    all.extend_from_slice(files);
    let mut win = Win::new(name, &all, 1.0);
    win.screen.y = height;
    win.frame(vec![]);
    win.app.split(false);
    win.app.core.ws.tabs[win.app.core.ws.active].mode = Mode::Live;
    settle(&mut win);
    win.app.scroll_to = Some(line);
    settle(&mut win);
    win
}

/// Where the text `name` is in the reading pane (the left), in view.
fn on_left(win: &Win, shown: &Shown, name: &str) -> Option<f32> {
    let mid = (win.app.left_w + SCREEN.x) / 2.0;
    (shown.texts.iter())
        .find(|(t, r)| t == name && r.center().x < mid && view().contains(r.center()))
        .map(|t| t.1.top())
}

/// The note's text, `insert`ed at `at` from the other pane (as typing there does), then five
/// frames each.
fn typed(
    win: &mut Win,
    at: impl Fn(&str) -> usize,
    insert: &str,
    check: impl Fn(&Win, &Shown, usize),
) {
    for k in 0..12 {
        let mut text = (win.app.core.vault.note(Path::new("Long.md")).unwrap().text).clone();
        text.insert_str(at(&text), &insert.replace("{k}", &k.to_string()));
        win.app.set_text(Path::new("Long.md"), text);
        for frame in 0..5 {
            let shown = win.frame(vec![]);
            check(win, &shown, k * 5 + frame);
        }
    }
}

/// A short note in two panes, jumped to its last heading in the reading pane while all of it
/// fits the view (so the heading cannot come to the top), then paragraphs typed above that
/// heading in the other pane until the note is longer than the view: the jump came to rest,
/// so the reading pane stays on its title, in every frame.
#[test]
fn a_jump_at_rest_ends() {
    let note = "## Plan\n\nFirst.\n\n## Notes\n\nLast.\n";
    let mut win = two_panes("reading-jump-ends", note, &[], 4, SCREEN.y);
    let shown = win.frame(vec![]);
    let title = on_left(&win, &shown, "Long").expect("the title in view");
    let at = |t: &str| t.find("## Notes").unwrap();
    let words = "the apple of the orchard under the willow and the long road home ".repeat(4);
    typed(
        &mut win,
        at,
        &format!("Typed {{k}}: {words}\n\n"),
        |win, shown, frame| {
            assert_eq!(on_left(win, shown, "Long"), Some(title), "frame {frame}");
        },
    );
}

/// As `a_jump_at_rest_ends`, with a PDF of one page and with a base below the heading jumped
/// to, there (the PDF's page, the base's rows), in a window high enough for all of it: their
/// rooms are known from drawing them only, yet nothing in them is still to come, so the jump
/// comes to rest as well.
#[test]
fn a_jump_at_rest_ends_below_a_pdf_or_a_base() {
    let pdf = notes_core::export::pdf("Report", "# Page\n\nA page.\n");
    let base =
        "filters:\n  and:\n    - file.hasTag(\"book\")\nviews:\n  - type: table\n    name: Books\n";
    let books = books(3);
    let mut with_base: Vec<(&str, &[u8])> = vec![("Books.base", base.as_bytes())];
    with_base.extend(books.iter().map(|(n, t)| (n.as_str(), t.as_slice())));
    let cases = [
        (
            "pdf",
            "![[Report.pdf]]",
            vec![("Report.pdf", pdf.as_slice())],
        ),
        ("base", "![[Books.base]]", with_base),
    ];
    for (what, embed, files) in cases {
        let note = format!("## Plan\n\nFirst.\n\n## Notes\n\n{embed}\n");
        let name = format!("reading-jump-ends-{what}");
        let mut win = two_panes(&name, &note, &files, 4, 1600.0);
        let shown = settle(&mut win);
        let mid = (win.app.left_w + SCREEN.x) / 2.0;
        let left: Vec<_> = (shown.texts.iter())
            .filter(|(_, r)| r.center().x < mid)
            .map(|(t, r)| (t.chars().take(20).collect::<String>(), r.top()))
            .collect();
        let title = on_left(&win, &shown, "Long")
            .unwrap_or_else(|| panic!("{what}: the title in view, {left:?}, view {:?}", view()));
        let at = |t: &str| t.find("## Notes").unwrap();
        let words = "the apple of the orchard under the willow and the long road home ".repeat(4);
        typed(
            &mut win,
            at,
            &format!("Typed {{k}}: {words}\n\n"),
            |win, shown, frame| {
                assert_eq!(
                    on_left(win, shown, "Long"),
                    Some(title),
                    "{what}, frame {frame}"
                );
            },
        );
    }
}

/// A long note in two panes, jumped to a heading near its end in the reading pane (the end
/// holds it back from the top), at rest; then paragraphs typed at the end in the other pane:
/// the reading pane stays where it is, as a view at rest does, not going on to the heading.
#[test]
fn a_jump_held_back_by_the_end_stays_when_the_note_grows() {
    let note = long_note(30);
    let line = note.lines().position(|l| l == "## Heading 29").unwrap();
    let mut win = two_panes("reading-jump-end-grows", &note, &[], line, SCREEN.y);
    let shown = win.frame(vec![]);
    let held = on_left(&win, &shown, "Heading 29").expect("the heading in view");
    assert!(held > view().top() + 40.0, "the end holds it back: {held}");
    let words = "the apple of the orchard under the willow and the long road home ".repeat(4);
    typed(
        &mut win,
        |t| t.len(),
        &format!("\nTyped {{k}}: {words}\n"),
        |win, shown, frame| {
            assert_eq!(
                on_left(win, shown, "Heading 29"),
                Some(held),
                "frame {frame}"
            );
        },
    );
}

/// Find's match in the properties (`status: draft`), stepped to at the top of a long note and
/// from far down, then a match in the blocks, then the one in the properties again: a match in
/// the properties brings the head into view (the view at its top), never the first block to
/// the top of the view; one in the blocks is brought into view (at the end, here).
#[test]
fn a_match_in_the_properties_shows_the_head() {
    let note = format!(
        "---\nstatus: draft\nkind: note\n---\n{}Paragraph of the draft.\n",
        long_note(60)
    );
    let line = |l: &str| note.lines().position(|n| n.starts_with(l)).unwrap();
    let (prop, body) = (line("status:"), line("Paragraph of the draft."));
    let mut win = Win::new("reading-find-props", &[("Long.md", note.as_bytes())], 1.0);
    let opened = win.until_rest(300);
    let id = win.area();
    let status = |shown: &Shown| {
        (shown.texts.iter()).any(|(t, r)| t == "status" && view().contains(r.center()))
    };
    assert!(status(&opened), "opened at the top");
    for (case, before) in [("at the top", None), ("far down", Some(6000.0))] {
        if let Some(y) = before {
            win.scroll_in(id, y);
            win.until_rest(300);
        }
        win.app.scroll_to = Some(prop);
        for frame in 0..3 {
            let shown = win.frame(vec![]);
            assert!(
                status(&shown),
                "{case}, frame {frame}: the property in view"
            );
        }
        assert_eq!(win.offset_in(id), 0.0, "{case}");
    }
    win.app.scroll_to = Some(body);
    let shown = win.frame(vec![]);
    let found = in_view(&shown)
        .into_iter()
        .any(|(t, _)| t.starts_with("Paragraph of the"));
    assert!(found, "the match in the blocks");
    win.app.scroll_to = Some(prop);
    assert!(status(&win.frame(vec![])), "back in the properties");
}

/// Two vaults, each with `Long.md` showing `banner.png` at the same relative paths, directly and
/// in the embedded `Inner.md`, of other
/// proportions: after the second is opened, its note's paragraph lies below its own banner
/// (nothing measured in the first is taken for the second).
#[test]
fn another_vault_measures_its_own_files() {
    let note = "![[banner.png]]\n\n![[Inner]]\n\nParagraph after the banner.\n";
    let inner = "![[banner.png]]\n";
    let first: &[(&str, &[u8])] = &[
        ("Long.md", note.as_bytes()),
        ("Inner.md", inner.as_bytes()),
        ("banner.png", &png(800, 40)),
    ];
    let mut win = Win::new("reading-vault-a", first, 1.0);
    let place = |shown: &Shown| {
        (shown.texts.iter())
            .find(|(t, _)| t == "Paragraph after the banner.")
            .map(|t| t.1.top())
    };
    let after = |shown: &Shown| place(shown).expect("the paragraph");
    let low = after(&settle(&mut win));
    let other = super::Vault(
        notes_core::test_hooks::TestDir::new("nv-review-reading-vault-b").handed_over(),
    );
    std::fs::write(other.0.join("Long.md"), note).unwrap();
    std::fs::write(other.0.join("Inner.md"), inner).unwrap();
    std::fs::write(other.0.join("banner.png"), png(800, 160)).unwrap();
    assert!(win.app.open_vault(other.0.clone()));
    *win.app.core.vault.watch_mut() = None;
    win.app.open(PathBuf::from("Long.md"), false);
    win.app.core.ws.tabs[win.app.core.ws.active].mode = Mode::Reading;
    // (the first frame asks the pool for the banner's header and does not wait for it: held
    // there, as a busy pool holds it, the paragraph lies below egui's placeholder, never where
    // the banner of the vault left put it)
    let gate = crate::loads::hold();
    let first = place(&win.frame(vec![]));
    gate.release();
    assert_ne!(first, Some(low), "the first frame");
    // (from the header read on: in one place, no room of the vault left taken for a while)
    let mut at = None;
    for frame in 1.. {
        crate::loads::settle();
        let shown = win.frame(vec![]);
        let now = after(&shown);
        assert_eq!(*at.get_or_insert(now), now, "frame {frame}");
        if !shown.more {
            break;
        }
        assert!(frame < 300, "at rest");
    }
    let moved = at.unwrap() - low;
    assert!(moved > 150.0, "moved {moved}");
}

/// A long note with many properties opened in the reading view (no jump): from the first
/// frame on, its title and properties are at the top of the view, in the same place in every
/// frame.
#[test]
fn a_note_opens_at_its_title() {
    let note = with_properties(&long_note(120));
    let mut win = Win::new("reading-open", &[("Long.md", note.as_bytes())], 1.0);
    let mut at = None;
    for frame in 0.. {
        let shown = win.frame(vec![]);
        let place = |name: &str| {
            (shown.texts.iter())
                .find(|(t, r)| t == name && view().contains(r.center()))
                .map(|t| t.1)
                .unwrap_or_else(|| panic!("frame {frame}: no {name:?}"))
        };
        let now = (place("Long"), place("key0"));
        assert_eq!(*at.get_or_insert(now), now, "frame {frame}");
        if !shown.more {
            break;
        }
        assert!(frame < 300, "at rest");
    }
}

/// The notes linking to `Long`, each with a line that does.
fn linkers(n: usize) -> Vec<(String, String)> {
    (0..n)
        .map(|i| {
            (
                format!("Linker {i}.md"),
                format!("A line about [[Long]] {i}."),
            )
        })
        .collect()
}

/// A jump to the last heading of a note not drawn before: with "Backlinks in document" filling
/// the screen below it, the heading is at the top of the view from the first frame; without,
/// the view is at the end of the note (as `scroll_to_rect` at HEAD clamped it), the same in
/// every frame.
#[test]
fn a_jump_to_the_last_heading_counts_what_is_below() {
    let note = format!("{}## Heading Last\n\nParagraph last.\n", long_note(120));
    let line = note.lines().position(|l| l == "## Heading Last").unwrap();
    let linkers = linkers(40);
    for backlinks in [true, false] {
        let mut files: Vec<(&str, &[u8])> = vec![("Long.md", note.as_bytes())];
        files.extend(linkers.iter().map(|(n, t)| (n.as_str(), t.as_bytes())));
        let mut win = Win::new("reading-jump-last", &files, 1.0);
        win.app.doc_backlinks = backlinks;
        win.app.scroll_to = Some(line);
        let mut at = None;
        for frame in 0.. {
            let shown = win.frame(vec![]);
            let heading = (shown.texts.iter())
                .find(|(t, _)| t == "Heading Last")
                .unwrap_or_else(|| panic!("{backlinks} frame {frame}: not drawn"))
                .1;
            if backlinks {
                assert!(
                    (heading.top() - view().top()).abs() < 20.0,
                    "frame {frame}: {heading:?}"
                );
            } else {
                let id = win.area();
                let (o, max) = (win.offset_in(id), win.max_in(id));
                assert!((o - max).abs() < 1.0, "frame {frame}: {o} of {max}");
                assert_eq!(*at.get_or_insert(heading), heading, "frame {frame}");
            }
            if !shown.more {
                break;
            }
            assert!(frame < 300, "at rest");
        }
    }
}

/// A PNG `w` × `h` pixels.
fn png(w: u32, h: u32) -> Vec<u8> {
    let mut out = vec![];
    let img = image::RgbaImage::new(w, h);
    img.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
        .unwrap();
    out
}

/// Frames, the pool's work done between them, until egui asks for none and nothing drawn
/// waits for what it is to show: the last. What is waited for asks for no frame in the frame
/// that draws it waiting: the thread that makes it must ask for one once it is there (as the
/// window's loop would be woken), or this fails.
pub(super) fn settle(win: &mut Win) -> Shown {
    use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
    let asked = std::sync::Arc::new(AtomicBool::new(false));
    let flag = asked.clone();
    win.ctx.set_request_repaint_callback(move |info| {
        if info.delay.is_zero() {
            flag.store(true, SeqCst);
        }
    });
    for _ in 0..300 {
        crate::loads::settle();
        let waits = crate::loads::waits();
        asked.store(false, SeqCst);
        let shown = win.frame(vec![]);
        if !shown.more {
            if crate::loads::waits() == waits {
                return shown;
            }
            // (the pool's loads are waited for; egui's own loaders are given 2 s)
            let woken = (0..1000).any(|_| {
                crate::loads::settle();
                let woken = asked.load(SeqCst);
                if !woken {
                    std::thread::sleep(std::time::Duration::from_millis(2));
                }
                woken
            });
            assert!(woken, "something drawn waits, and no frame is asked for");
        } else {
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }
    panic!("still asking for frames");
}

/// A picture missing at first and made later, then a picture replaced by one of another size
/// at the same path: the paragraph after each moves by what the new picture takes.
#[test]
fn a_picture_replaced_or_made_later_takes_its_room() {
    let note = "![[photo.png]]\n\nParagraph after the photo.\n\n![[later.png]]\n\nParagraph after the later one.\n";
    let mut win = Win::new(
        "reading-replaced",
        &[("Long.md", note.as_bytes()), ("photo.png", &png(800, 200))],
        1.0,
    );
    let top = |shown: &Shown, name: &str| {
        (shown.texts.iter())
            .find(|(t, _)| t == name)
            .map(|t| t.1.top())
            .unwrap_or_else(|| panic!("no {name:?}"))
    };
    let before = settle(&mut win);
    let later = top(&before, "Paragraph after the later one.");
    // (made: the watcher has the vault read again)
    std::fs::write(win._vault.0.join("later.png"), png(800, 200)).unwrap();
    win.app.rescan();
    let made = settle(&mut win);
    let moved = top(&made, "Paragraph after the later one.") - later;
    assert!(moved > 120.0, "made later: moved {moved}");
    let photo = top(&made, "Paragraph after the photo.");
    // (changed: as the watcher tells)
    std::fs::write(win._vault.0.join("photo.png"), png(800, 400)).unwrap();
    let ctx = win.ctx.clone();
    let changed = notes_core::vault::Effect::FileChanged(PathBuf::from("photo.png"));
    win.app.take_in(vec![changed], Some(&ctx));
    let replaced = settle(&mut win);
    let moved = top(&replaced, "Paragraph after the photo.") - photo;
    assert!(moved > 120.0, "replaced: moved {moved}");
}

/// The thumb of the scroll bar held still halfway down a long note (wrapped paragraphs and a
/// picture above, short items below), while a file changes: the picture above (as the
/// watcher tells) and another note (saved in another pane): what is in sight does not move
/// under the thumb, nor the thumb, until it is let go of. Another note saved after measures
/// nothing again: a room is let go of for the files it shows only.
#[test]
fn a_file_changed_under_a_held_thumb_moves_nothing() {
    let words = "the apple of the orchard under the willow and the long road home ";
    let mut note = String::new();
    for i in 0..40 {
        note += &format!("Paragraph {i}: {}\n\n", words.repeat(1 + i % 5));
    }
    note += "![[photo.png]]\n\n";
    for i in 40..60 {
        note += &format!("Paragraph {i}: {}\n\n", words.repeat(1 + i % 5));
    }
    for i in 0..300 {
        note += &format!("- Item {i}\n");
    }
    let files: &[(&str, &[u8])] = &[
        ("Long.md", note.as_bytes()),
        ("photo.png", &png(800, 200)),
        ("Other.md", b"Another note."),
    ];
    let mut win = Win::new("reading-held-thumb", files, 1.0);
    settle(&mut win);
    let id = win.area();
    win.scroll(win.max() * 0.5);
    settle(&mut win);
    // (the thumb's middle, from where egui puts it)
    let (offset, max, v) = (win.offset_in(id), win.max(), view());
    let handle = (v.height() * v.height() / (max + v.height())).max(12.0);
    let y = v.top() + (v.height() - handle) * offset / max + handle / 2.0;
    let at = egui::pos2(v.right() - 4.0, y);
    let button = |pressed: bool| egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    win.frame(vec![egui::Event::PointerMoved(at)]);
    win.frame(vec![button(true)]);
    let mut held = win.frame(vec![]);
    for _ in 0..5 {
        held = win.frame(vec![]);
    }
    let still = (top_text(&held), win.offset_in(id));
    let ctx = win.ctx.clone();
    for (name, effect) in [
        (
            "another note saved",
            notes_core::vault::Effect::Written(PathBuf::from("Other.md")),
        ),
        ("the picture changed", {
            std::fs::write(win._vault.0.join("photo.png"), png(800, 600)).unwrap();
            notes_core::vault::Effect::FileChanged(PathBuf::from("photo.png"))
        }),
    ] {
        win.app.take_in(vec![effect], Some(&ctx));
        for frame in 0..20 {
            crate::loads::settle();
            let shown = win.frame(vec![]);
            let now = (top_text(&shown), win.offset_in(id));
            assert_eq!(now, still, "{name}, frame {frame}");
        }
    }
    win.frame(vec![button(false)]);
    let after = settle(&mut win);
    assert_eq!(top_text(&after).0, still.0.0, "let go of");
    // (a note that none of these blocks shows, saved: no room is let go of)
    let before = crate::md::measure::MEASURED.get();
    let saved = notes_core::vault::Effect::Written(PathBuf::from("Other.md"));
    win.app.take_in(vec![saved], Some(&ctx));
    settle(&mut win);
    assert_eq!(
        crate::md::measure::MEASURED.get() - before,
        0,
        "another note saved"
    );
}

/// A picture missing at first and made later inside an embedded note (neither the note's
/// text nor its path changes; the vault read again finds it): the paragraph after the embed
/// moves by what the picture takes.
#[test]
fn a_picture_made_later_in_an_embedded_note_takes_its_room() {
    let note = "![[Meeting]]\n\nParagraph after the meeting.\n";
    let meeting = "Before the photo.\n\n![[photo.png]]\n\nAfter the photo.\n";
    let files: &[(&str, &[u8])] = &[
        ("Long.md", note.as_bytes()),
        ("Meeting.md", meeting.as_bytes()),
    ];
    let mut win = Win::new("reading-embedded-later", files, 1.0);
    let top = |shown: &Shown| {
        (shown.texts.iter())
            .find(|(t, _)| t == "Paragraph after the meeting.")
            .map(|t| t.1.top())
            .expect("the paragraph")
    };
    let before = top(&settle(&mut win));
    std::fs::write(win._vault.0.join("photo.png"), png(800, 200)).unwrap();
    win.app.rescan();
    let moved = top(&settle(&mut win)) - before;
    assert!(moved > 120.0, "moved {moved}");
}

/// A jump to the last heading of a note, a tall picture below it whose header is not read
/// yet (it waits in egui's square): the view is at the end, the heading in it; once the
/// header is read the heading comes to the top of the view and stays there, the view not
/// following the end the picture moves (the jump put the view there, not the user, who had
/// put it at the end before).
#[test]
fn a_picture_coming_below_a_jump_keeps_the_heading() {
    let note = format!("{}## Last\n\n![[Screenshot.png|300]]\n", long_note(40));
    let line = note.lines().position(|l| l == "## Last").unwrap();
    let files: &[(&str, &[u8])] = &[
        ("Long.md", note.as_bytes()),
        ("Screenshot.png", &png(300, 1500)),
    ];
    let gate = crate::loads::hold();
    let mut win = Win::new("reading-jump-picture", files, 1.0);
    // (the user put the view at the end before: the jump is no longer there by the user)
    win.until_rest(300);
    win.scroll(win.max());
    win.until_rest(300);
    win.app.scroll_to = Some(line);
    let last = |shown: &Shown| {
        (shown.texts.iter())
            .find(|(t, r)| t == "Last" && r.left() > view().left())
            .map(|t| t.1)
    };
    for frame in 0..10 {
        let shown = win.frame(vec![]);
        let at = last(&shown).unwrap_or_else(|| panic!("frame {frame}: no heading"));
        assert!(view().contains(at.center()), "frame {frame}: {at:?}");
    }
    drop(gate);
    for frame in 0..200 {
        crate::loads::settle();
        let shown = win.frame(vec![]);
        let at = last(&shown).unwrap_or_else(|| panic!("after, frame {frame}: no heading"));
        assert!(view().contains(at.center()), "after, frame {frame}: {at:?}");
        if !shown.more {
            assert!(at.top() - view().top() < 20.0, "at rest: {at:?}");
            return;
        }
    }
    panic!("at rest");
}

/// The view scrolled to the end of a note by the wheel, a tall picture there whose header is
/// not read yet: once it is, the view follows the end (the user put it there).
#[test]
fn a_picture_coming_at_the_end_keeps_the_view_at_the_end() {
    let note = format!("{}Last words.\n\n![[Screenshot.png|300]]\n", long_note(40));
    let files: &[(&str, &[u8])] = &[
        ("Long.md", note.as_bytes()),
        ("Screenshot.png", &png(300, 1500)),
    ];
    let gate = crate::loads::hold();
    let mut win = Win::new("reading-end-picture", files, 1.0);
    win.until_rest(300);
    let id = win.area();
    let wheel = egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: Vec2::new(0.0, -2000.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
        modifiers: egui::Modifiers::NONE,
    };
    win.frame(vec![egui::Event::PointerMoved(view().center())]);
    for _ in 0..40 {
        win.frame(vec![wheel.clone()]);
    }
    win.until_rest(300);
    assert!(win.offset_in(id) >= win.max() - 1.0, "at the end");
    drop(gate);
    settle(&mut win);
    let (offset, max) = (win.offset_in(id), win.max());
    assert!(offset >= max - 1.0, "{offset} of {max}");
}

/// A fenced code block edited in Live Preview filling the view, then the reading view: it
/// opens on the code block, which was at the top of the view.
#[test]
fn the_block_edited_gives_its_place() {
    let code: String = (0..200).map(|i| format!("code line {i}\n")).collect();
    let note = format!(
        "```\n{code}```\n\nParagraph after the code.\n\n{}",
        long_note(10)
    );
    let start = note.lines().position(|l| l == "```").unwrap();
    let mut win = Win::new("reading-edited", &[("Long.md", note.as_bytes())], 1.0);
    let tab = win.app.core.ws.active;
    win.frame(vec![]);
    let id = win.area();
    win.app.core.ws.tabs[tab].mode = Mode::Live;
    win.until_rest(50);
    let ctx = win.ctx.clone();
    win.app
        .apply(Act::StartEdit(PathBuf::from("Long.md"), start, 202), &ctx);
    let shown = win.until_rest(50);
    assert!(
        (shown.texts.iter()).any(|(t, _)| t.starts_with("```\ncode line 0")),
        "the editor"
    );
    win.scroll_in(id, 1000.0);
    win.until_rest(50);
    win.app.core.ws.tabs[tab].mode = Mode::Reading;
    let top = top_text(&win.until_rest(300));
    assert!(top.0.starts_with("code line"), "{top:?}");
}

/// A text file embedded below a paragraph, scrolled inside, and a paragraph added above it
/// from outside, and after its section is folded and opened again: the file is where it was
/// scrolled to (the ids of a block's widgets do not hang on its line, nor on its being shown).
#[test]
fn an_embed_keeps_its_state_when_lines_come_above() {
    let log: String = (0..300).map(|i| format!("entry {i}\n")).collect();
    let note = format!(
        "Paragraph top.\n\n## Reports\n\n![[log.txt]]\n\n{}",
        long_note(10)
    );
    let mut win = Win::new(
        "reading-embed-ids",
        &[("Long.md", note.as_bytes()), ("log.txt", log.as_bytes())],
        1.0,
    );
    let entry = |shown: &Shown| {
        let mut e: Vec<(String, Rect)> = (shown.texts.iter())
            .filter(|(t, _)| t.starts_with("entry "))
            .cloned()
            .collect();
        e.sort_by(|a, b| a.1.top().total_cmp(&b.1.top()));
        e.into_iter().next().map(|e| e.0)
    };
    let shown = settle(&mut win);
    let first = (shown.texts.iter())
        .find(|(t, _)| t == "entry 0")
        .expect("the file")
        .1;
    let wheel = egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: Vec2::new(0.0, -300.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
        modifiers: egui::Modifiers::NONE,
    };
    win.frame(vec![egui::Event::PointerMoved(
        first.center() + Vec2::new(0.0, 40.0),
    )]);
    for _ in 0..5 {
        win.frame(vec![wheel.clone()]);
    }
    let scrolled = entry(&win.until_rest(100)).expect("in sight");
    assert_ne!(scrolled, "entry 0", "scrolled inside");
    std::fs::write(
        win._vault.0.join("Long.md"),
        format!("Paragraph added.\n\n{note}"),
    )
    .unwrap();
    win.app.rescan();
    let after = entry(&settle(&mut win));
    assert_eq!(after.as_deref(), Some(scrolled.as_str()));
    // (the section folded and opened again)
    let ctx = win.ctx.clone();
    let heading = 4;
    win.app.apply(Act::Fold(heading), &ctx);
    assert_eq!(entry(&settle(&mut win)), None, "folded");
    win.app.apply(Act::Fold(heading), &ctx);
    let after = entry(&settle(&mut win));
    assert_eq!(after.as_deref(), Some(scrolled.as_str()), "unfolded");
}

/// A note embedding a note that holds a block whose room is not sure (an embedded PDF), at
/// rest: no block is measured (that of the embedded note is not measured again whole), and
/// the files its blocks looked up, kept with it, do not grow over 500 frames.
#[test]
fn an_embed_with_content_to_come_measures_nothing_at_rest() {
    let meeting: String = (0..50)
        .map(|j| format!("Point {j} of the meeting.\n\n"))
        .collect::<String>()
        + "![[Report.pdf]]\n";
    let note = format!("## Heading 0\n\n![[Meeting]]\n\n{}", long_note(20));
    let pdf = report_pdf();
    let mut win = Win::new(
        "reading-embed-unsure",
        &[
            ("Long.md", note.as_bytes()),
            ("Meeting.md", meeting.as_bytes()),
            ("Report.pdf", &pdf),
        ],
        1.0,
    );
    settle(&mut win);
    let before = crate::md::measure::MEASURED.get();
    for _ in 0..5 {
        win.frame(vec![]);
    }
    assert_eq!(crate::md::measure::MEASURED.get() - before, 0);
    // (nor does what its blocks looked up grow: once each)
    let held = crate::md::measure::kept_deps();
    for _ in 0..500 {
        win.frame(vec![]);
    }
    assert_eq!(crate::md::measure::kept_deps(), held, "the files looked up");
}

/// A note of three embedded notes of 3000 paragraphs each (each takes longer to measure
/// than a frame's time allows: one row a frame, `sight::ROWS`), opened: a frame measures what
/// is in sight (the first) and one block besides (the second), across all of egui's passes of
/// the frame (the first frame is drawn again for its head), never the third; counted in blocks
/// measured, the embedded notes' too.
#[test]
fn no_frame_measures_the_whole_note() {
    crate::sight::ROWS.set(1);
    let note: String = (0..3).map(|i| format!("![[Meeting {i}]]\n\n")).collect();
    let meetings: Vec<(String, String)> = (0..3)
        .map(|i| {
            let text: String = (0..3000)
                .map(|j| format!("Point {i}-{j} of the meeting, which went on and on.\n\n"))
                .collect();
            (format!("Meeting {i}.md"), text)
        })
        .collect();
    let mut files: Vec<(&str, &[u8])> = vec![("Long.md", note.as_bytes())];
    files.extend(meetings.iter().map(|(n, t)| (n.as_str(), t.as_bytes())));
    let mut win = Win::new("reading-dashboard", &files, 1.0);
    let (mut most, mut all) = (0, 0);
    for frame in 0.. {
        let before = crate::md::measure::MEASURED.get();
        let shown = win.frame(vec![]);
        let work = crate::md::measure::MEASURED.get() - before;
        (most, all) = (most.max(work), all + work);
        if !shown.more {
            break;
        }
        assert!(frame < 600, "at rest");
    }
    let one = all / 3;
    assert!(one >= 6000, "all measured: {all}");
    // (two embedded notes and the note's own blank lines between them, not three)
    assert!(
        most < 2 * one + one / 2,
        "the most a frame measured: {most} of {all}"
    );
}
