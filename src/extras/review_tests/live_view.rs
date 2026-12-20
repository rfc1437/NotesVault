//! Live Preview draws the blocks in sight only (PERFPLAN step 3.3, `md::rows::Live`), as the
//! reading view does (`reading_view`): what is in sight is drawn where drawing every block
//! draws it (`sight::WHOLE`), the text at the top of the view does not move while the blocks
//! above it are measured, nor while a block below it is typed in; the editor is drawn wherever
//! it is, as high as it is; keys and drags over blocks not drawn do what they did.
use super::reading_view::{Shown, Win, books, key, long_note, report_pdf, settle, until_pages};
use super::*;

/// The note's file.
fn rel() -> PathBuf {
    PathBuf::from("Long.md")
}

/// A window on `files` (`Long.md` among them) in Live Preview, drawn once in the reading view
/// before (which gives the scroll area's id, `Win::area`), at rest.
fn live(name: &str, files: &[(&str, &[u8])], zoom: f32, whole: bool) -> Win {
    let mut win = Win::new(name, files, zoom);
    win.whole = whole;
    win.frame(vec![]);
    win.app.core.ws.tabs[win.app.core.ws.active].mode = Mode::Live;
    win.until_rest(300);
    win
}

/// The view of the last Live Preview drawn (`md::rows::LIVE_VIEW`).
fn view() -> Rect {
    crate::md::rows::LIVE_VIEW.get()
}

/// The texts of the note's blocks painted in Live Preview's view, by their places (the
/// editor's among them where it shows one of these), with the view.
fn in_view(shown: &Shown) -> (Rect, Vec<(String, Rect)>) {
    let v = view();
    let body = |t: &str| {
        [
            "Heading",
            "Paragraph",
            "Item",
            "Cell",
            "code",
            "Quote",
            "Typed",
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
    (v, t)
}

/// The text at the top of the view and where it is.
fn top_text(shown: &Shown) -> (String, Rect) {
    in_view(shown)
        .1
        .into_iter()
        .next()
        .expect("a text in sight")
}

/// The line of the note `note` that is `text`.
fn line_of(note: &str, text: &str) -> usize {
    note.lines().position(|l| l == text).expect(text)
}

/// Two windows on the same note in Live Preview, one drawing the blocks in sight, the other
/// every block (`sight::WHOLE`), given the same frames: what each shows of the note in its
/// view is the same, in every frame.
struct Pair {
    culled: Win,
    whole: Win,
}

impl Pair {
    fn new(name: &str, files: &[(&str, &[u8])], zoom: f32) -> Pair {
        Pair {
            culled: live(name, files, zoom, false),
            whole: live(&format!("{name}-whole"), files, zoom, true),
        }
    }

    /// Both windows: `act` done to each.
    fn each(&mut self, act: impl Fn(&mut Win)) {
        act(&mut self.culled);
        act(&mut self.whole);
    }

    /// A frame of both with `events` at `screen`: what the culled one shows, the same as the
    /// other shows (`case`), and the blocks it drew; and whether either asks for another.
    fn frame_at(&mut self, screen: Vec2, events: Vec<egui::Event>, case: &str) -> (Shown, usize) {
        let blocks = notes_core::test_hooks::BLOCKS_DRAWN.get();
        let culled = self.culled.frame_at(screen, events.clone());
        let drawn = notes_core::test_hooks::BLOCKS_DRAWN.get() - blocks;
        let seen = in_view(&culled);
        let whole = self.whole.frame_at(screen, events);
        assert_eq!(seen, in_view(&whole), "{case}");
        assert_eq!(
            self.culled.app.live_edit, self.whole.app.live_edit,
            "{case}: the block edited"
        );
        let more = culled.more || whole.more;
        (Shown { more, ..culled }, drawn)
    }

    fn frame(&mut self, events: Vec<egui::Event>, case: &str) -> Shown {
        self.frame_at(Vec2::new(1400.0, 900.0), events, case).0
    }

    /// Frames of both until neither asks for another (each the same in both).
    fn until_rest(&mut self, case: &str) -> Shown {
        for _ in 0..300 {
            let shown = self.frame(vec![], case);
            if !shown.more {
                return shown;
            }
        }
        panic!("{case}: still asking for frames");
    }

    /// The view of both scrolled to `y`, then frames until both are at rest.
    fn scroll(&mut self, y: f32, case: &str) -> Shown {
        self.each(|w| w.scroll_in(w.area(), y));
        self.until_rest(case)
    }

    /// Both edit the lines `start..start + count` of the note, the editor taking the keys.
    fn edit(&mut self, start: usize, count: usize, case: &str) -> Shown {
        self.each(|w| {
            let ctx = w.ctx.clone();
            w.app.apply(Act::StartEdit(rel(), start, count), &ctx);
        });
        self.until_rest(case)
    }
}

/// What is in sight is drawn where drawing every block draws it (R7), at two zooms, five
/// places in the note and the editor open in a block in the middle of it (drawn where it is
/// in every frame, in sight or not); a frame draws a few dozen blocks, not all.
#[test]
fn live_blocks_in_sight_are_drawn_where_all_are_drawn() {
    let note = long_note(60);
    let files: &[(&str, &[u8])] = &[("Long.md", note.as_bytes())];
    let edited = line_of(&note, "Paragraph 30b: short.");
    for zoom in [1.0, 1.25] {
        let mut pair = Pair::new("live-places", files, zoom);
        pair.edit(edited, 1, "the editor");
        for offset in [0.0, 333.3, 4000.0, 9000.0, 1e5] {
            let case = format!("zoom {zoom}, at {offset}");
            pair.scroll(offset, &case);
            let (shown, drawn) = pair.frame_at(Vec2::new(1400.0, 900.0), vec![], &case);
            assert!(!in_view(&shown).1.is_empty(), "{case}");
            assert!(drawn < 80, "{case}: {drawn} blocks drawn");
        }
    }
}

/// Scrolled far down in the first frames of Live Preview, the note not measured yet: the text
/// at the top of the view stays where it is in every frame egui asks for while the blocks above
/// it are measured, and at rest.
#[test]
fn live_text_at_the_top_stays_while_the_blocks_above_are_measured() {
    let note = long_note(120);
    for zoom in [1.0, 1.25] {
        let mut win = Win::new("live-still", &[("Long.md", note.as_bytes())], zoom);
        win.frame(vec![]);
        let id = win.area();
        win.app.core.ws.tabs[win.app.core.ws.active].mode = Mode::Live;
        win.frame(vec![]);
        // (half way down what the guesses make of the note)
        win.scroll_in(id, win.max_in(id) / 2.0);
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

/// A jump to a heading far down a note not measured yet (the outline, a link, find) in Live
/// Preview: the heading is at the top of the view from the first frame, and stays there while
/// the blocks above it are measured.
#[test]
fn a_live_jump_far_down_lands_on_the_heading_and_stays() {
    let note = long_note(120);
    let line = line_of(&note, "## Heading 97");
    let mut win = Win::new("live-jump", &[("Long.md", note.as_bytes())], 1.0);
    win.app.core.ws.tabs[win.app.core.ws.active].mode = Mode::Live;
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
    assert!(first.more, "the rest is measured in the frames after");
    loop {
        let shown = win.frame(vec![]);
        assert_eq!(top_text(&shown), top);
        if !shown.more {
            break;
        }
    }
}

/// A block far down typed in, Enter pressed in it, and typed on until it wraps: in every
/// frame the view shows what drawing every block shows, the text at the top of the view does
/// not move, nor does anything above the editor; what is below it moves down by as much as
/// the editor grew.
#[test]
fn typing_far_down_keeps_the_view_and_moves_only_what_is_below() {
    let note = long_note(120);
    let mut pair = Pair::new("live-typing", &[("Long.md", note.as_bytes())], 1.0);
    let heading = line_of(&note, "## Heading 90");
    pair.each(|w| w.app.scroll_to = Some(heading));
    pair.until_rest("the jump");
    let edited = line_of(&note, "Paragraph 90b: short.");
    let before = pair.edit(edited, 1, "the editor opened");
    let top = top_text(&before);
    assert_eq!(top.0, "Heading 90");
    let editor = |shown: &Shown| {
        (in_view(shown).1.into_iter())
            .find(|(t, _)| t.starts_with("Paragraph 90b"))
            .expect("the editor in view")
            .1
    };
    let at = editor(&before);
    let words = " the apple of the orchard under the willow";
    let mut events: Vec<Vec<egui::Event>> = vec![];
    events.push(vec![egui::Event::Text(" typed".into())]);
    events.push(vec![key(egui::Key::Enter, egui::Modifiers::NONE)]);
    events.extend((0..6).map(|_| vec![egui::Event::Text(words.into())]));
    for (n, ev) in events.into_iter().enumerate() {
        let case = format!("keystroke {n}");
        let shown = pair.frame(ev, &case);
        assert_eq!(top_text(&shown), top, "{case}");
        assert_eq!(editor(&shown).top(), at.top(), "{case}: the editor");
        // (what is above the editor where it was, what is below moved down, all alike, by as
        // much as the editor grew)
        let mut moved = vec![];
        for (t, r) in in_view(&shown).1 {
            if let Some((_, was)) = (in_view(&before).1.iter()).find(|(b, _)| *b == t) {
                if r.bottom() <= at.top() {
                    assert_eq!(r, *was, "{case}: {t} above");
                } else if !t.starts_with("Paragraph 90b") {
                    moved.push(r.top() - was.top());
                }
            }
        }
        assert!(!moved.is_empty(), "{case}: below the editor");
        let least = moved.iter().copied().fold(f32::INFINITY, f32::min);
        assert!(moved.iter().all(|m| *m - least < 1.0), "{case}: {moved:?}");
        assert!(
            n == 0 || least > 10.0,
            "{case}: moved down by a row at least, {moved:?}"
        );
        pair.until_rest(&case);
    }
    let text = &pair.culled.app.core.vault.note(&rel()).unwrap().text;
    assert!(
        text.contains("Paragraph 90b: short. typed\n the apple"),
        "typed"
    );
}

/// The editor walked down from the last block in the view with the arrow key, past the
/// bottom of the view into blocks not drawn: each block it opens is brought into the view, as
/// where every block is drawn; then Page Down and Page Up open the block where every block
/// drawn opens it.
#[test]
fn keys_move_the_editor_into_blocks_not_drawn() {
    let note = long_note(80);
    let mut pair = Pair::new("live-keys", &[("Long.md", note.as_bytes())], 1.0);
    let shown = pair.scroll(4000.0, "scrolled");
    // (the last paragraph that is all in the view)
    let (v, texts) = in_view(&shown);
    let last = (texts.iter().rev())
        .find(|(t, r)| t.starts_with("Paragraph") && r.bottom() < v.bottom())
        .expect("a paragraph in view");
    let line = (note.lines())
        .position(|l| l.trim_end() == last.0.trim_end())
        .expect("its line");
    pair.edit(line, 1, "the editor opened");
    let down = key(egui::Key::ArrowDown, egui::Modifiers::NONE);
    for n in 0..30 {
        let case = format!("arrow {n}");
        pair.frame(vec![down.clone()], &case);
        let shown = pair.until_rest(&case);
        let (_, start, count) = pair.culled.app.live_edit.clone().expect("editing");
        let lines: Vec<&str> = note.lines().collect();
        let text = lines[start..start + count].join("\n");
        // (its first row in the view, where the cursor is)
        let v = view();
        let shows = (shown.texts.iter())
            .any(|(t, r)| *t == text && r.top() >= v.top() - 1.0 && r.top() + 10.0 <= v.bottom());
        assert!(shows || text.trim().is_empty(), "{case}: {text:?}");
    }
    for (n, k) in [egui::Key::PageDown, egui::Key::PageDown, egui::Key::PageUp]
        .iter()
        .enumerate()
    {
        let case = format!("page {n}");
        pair.frame(vec![key(*k, egui::Modifiers::NONE)], &case);
        pair.until_rest(&case);
    }
}

/// The last block of a long note opened for editing in the first frames of Live Preview, as
/// Cmd+Down opens it, the blocks between not measured yet (ten rows measured a frame besides
/// those in sight, `sight::ROWS`): the editor is in the view from that frame on, and no frame
/// measures or draws more than what is in sight and those rows (not the blocks between).
#[test]
fn an_editor_opened_far_down_at_once_comes_into_the_view() {
    crate::sight::ROWS.set(10);
    let note = long_note(120);
    let mut win = Win::new("live-far-edit", &[("Long.md", note.as_bytes())], 1.0);
    win.app.core.ws.tabs[win.app.core.ws.active].mode = Mode::Live;
    win.frame(vec![]);
    let last = note.lines().count() - 2;
    let text = note.lines().nth(last).unwrap().to_string();
    assert!(text.starts_with("Paragraph 119b"), "{text}");
    let ctx = win.ctx.clone();
    win.app.apply(Act::StartEdit(rel(), last, 1), &ctx);
    for frame in 0.. {
        let (measured, drawn) = (
            crate::md::measure::MEASURED.get(),
            notes_core::test_hooks::BLOCKS_DRAWN.get(),
        );
        let shown = win.frame(vec![]);
        let measured = crate::md::measure::MEASURED.get() - measured;
        let drawn = notes_core::test_hooks::BLOCKS_DRAWN.get() - drawn;
        assert!(measured < 80, "frame {frame}: {measured} blocks measured");
        assert!(drawn < 80, "frame {frame}: {drawn} blocks drawn");
        let v = view();
        let at = (shown.texts.iter())
            .find(|(t, _)| *t == text)
            .expect("the editor")
            .1;
        assert!(v.contains_rect(at), "frame {frame}: {at:?} in {v:?}");
        if !shown.more {
            break;
        }
        assert!(frame < 600, "at rest");
    }
}

/// A drag that begins on a block and goes on below the view: the editor grows over the
/// blocks the pointer passed, those below the view (not drawn) as where every block is
/// drawn, with the button held and after it is let go of.
#[test]
fn a_drag_below_the_view_selects_as_over_blocks_drawn() {
    let note = long_note(80);
    let mut pair = Pair::new("live-drag", &[("Long.md", note.as_bytes())], 1.0);
    let shown = pair.scroll(4000.0, "scrolled");
    let (v, texts) = in_view(&shown);
    let from = (texts.iter())
        .rfind(|(t, r)| t.starts_with("Paragraph") && r.bottom() < v.bottom() - 100.0)
        .expect("a paragraph in view")
        .1
        .left_center()
        + Vec2::new(20.0, 0.0);
    let button = |pos: Pos2, pressed: bool| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    pair.frame(vec![egui::Event::PointerMoved(from)], "over it");
    pair.frame(vec![button(from, true)], "pressed");
    let mut at = from;
    for n in 0..12 {
        at.y += 25.0;
        pair.frame(vec![egui::Event::PointerMoved(at)], &format!("drag {n}"));
    }
    let held = pair.culled.app.live_edit.clone().expect("editing");
    assert!(held.2 > 2, "grown over the blocks passed: {held:?}");
    // (the text selected in the editor, as where every block is drawn)
    let selected = |w: &mut Win| {
        let id = w.app.editor_id(&w.ctx, "live", &rel());
        let state = egui::TextEdit::load_state(&w.ctx, id).expect("the editor");
        let r = state.cursor.char_range().expect("a selection");
        let (a, b) = (r.primary.index.0, r.secondary.index.0);
        let buf: String = w
            .app
            .edit_buf
            .chars()
            .skip(a.min(b))
            .take(a.abs_diff(b))
            .collect();
        buf
    };
    let held_text = selected(&mut pair.culled);
    assert!(held_text.lines().count() > 2, "{held_text:?}");
    assert_eq!(held_text, selected(&mut pair.whole), "with the button held");
    pair.frame(vec![button(at, false)], "let go");
    pair.until_rest("at rest");
    assert_eq!(selected(&mut pair.culled), held_text, "let go of");
    assert_eq!(selected(&mut pair.whole), held_text, "let go of");
}

/// A section above the view folded and opened again, then the section at the top of the view:
/// what is in the view is what drawing every block shows, from the frame of the fold on; the
/// text at the top stays while a section above it folds.
#[test]
fn a_fold_above_or_at_the_top_draws_as_all() {
    let note = long_note(80);
    let mut pair = Pair::new("live-fold", &[("Long.md", note.as_bytes())], 1.0);
    let shown = pair.scroll(6000.0, "scrolled");
    let top = top_text(&shown);
    let fold = |pair: &mut Pair, line: usize, case: &str| {
        pair.each(|w| {
            let ctx = w.ctx.clone();
            w.app.apply(Act::Fold(line), &ctx);
        });
        pair.until_rest(case)
    };
    let above = line_of(&note, "## Heading 3");
    assert_eq!(top_text(&fold(&mut pair, above, "folded above")), top);
    assert_eq!(top_text(&fold(&mut pair, above, "opened above")), top);
    let heading = line_of(&note, "## Heading 50");
    pair.each(|w| w.app.scroll_to = Some(heading));
    pair.until_rest("the jump");
    fold(&mut pair, heading, "folded at the top");
    let opened = fold(&mut pair, heading, "opened at the top");
    assert_eq!(top_text(&opened).0, "Heading 50");
}

/// The window made narrower and wider, far down, the editor open: what is in the view is what
/// drawing every block shows, from the frame the width changes in, and the block at the top
/// stays the one at the top.
#[test]
fn another_width_draws_as_all_and_keeps_the_block_at_the_top() {
    let note = long_note(80);
    let mut pair = Pair::new("live-width", &[("Long.md", note.as_bytes())], 1.0);
    pair.each(|w| w.app.readable = false);
    pair.until_rest("the whole width");
    pair.edit(line_of(&note, "Paragraph 52b: short."), 1, "the editor");
    let shown = pair.scroll(9000.0, "scrolled");
    let top = top_text(&shown).0;
    for width in [1300.0, 1150.0, 1000.0, 1400.0] {
        let case = format!("width {width}");
        let (shown, _) = pair.frame_at(Vec2::new(width, 900.0), vec![], &case);
        assert_eq!(top_text(&shown).0, top, "{case}");
        for _ in 0..50 {
            let (shown, _) = pair.frame_at(Vec2::new(width, 900.0), vec![], &case);
            if !shown.more {
                break;
            }
        }
    }
}

/// Two panes on the note in Live Preview: each has its own place and rooms; the one scrolled
/// moves, the other does not.
#[test]
fn live_split_panes_keep_their_own_places() {
    let note = long_note(120);
    let mut win = Win::new("live-split", &[("Long.md", note.as_bytes())], 1.0);
    win.app.core.ws.tabs[win.app.core.ws.active].mode = Mode::Live;
    win.frame(vec![]);
    win.app.split(false);
    win.app.core.ws.tabs[win.app.core.ws.active].mode = Mode::Live;
    win.frame(vec![]);
    win.until_rest(300);
    let mid = (win.app.left_w + 1400.0) / 2.0;
    let side = |shown: &Shown, right: bool| -> Vec<(String, Rect)> {
        let mut t: Vec<(String, Rect)> = (shown.texts.iter())
            .filter(|(t, r)| {
                (r.center().x > mid) == right
                    && (t.starts_with("Paragraph") || t.starts_with("Heading"))
                    && r.top() > 120.0
                    && r.bottom() < 860.0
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
    win.frame(vec![egui::Event::PointerMoved(Pos2::new(
        1400.0 * 0.85,
        400.0,
    ))]);
    for _ in 0..10 {
        win.frame(vec![wheel.clone()]);
    }
    let moved = win.until_rest(300);
    assert_eq!(side(&moved, false), left, "the other pane");
    assert_ne!(side(&moved, true), right, "the pane scrolled");
}

/// A text file embedded below a paragraph in Live Preview, scrolled inside; the note scrolled
/// until the embed is out of sight (not drawn) and back; a paragraph added above it from
/// outside; its section folded and opened again: the file is where it was scrolled to.
#[test]
fn a_live_embed_keeps_its_state_out_of_sight_and_when_lines_come_above() {
    let log: String = (0..300).map(|i| format!("entry {i}\n")).collect();
    let note = format!(
        "Paragraph top.\n\n## Reports\n\n![[log.txt]]\n\n{}",
        long_note(40)
    );
    let mut win = live(
        "live-embed-ids",
        &[("Long.md", note.as_bytes()), ("log.txt", log.as_bytes())],
        1.0,
        false,
    );
    let id = win.area();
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
    // (the pointer away from the note, so that what follows does not scroll the file)
    win.frame(vec![egui::Event::PointerMoved(Pos2::new(10.0, 10.0))]);
    let scrolled = entry(&win.until_rest(100)).expect("in sight");
    assert_ne!(scrolled, "entry 0", "scrolled inside");
    win.scroll_in(id, 6000.0);
    assert_eq!(entry(&win.until_rest(300)), None, "out of sight");
    win.scroll_in(id, 0.0);
    let back = entry(&win.until_rest(300));
    assert_eq!(back.as_deref(), Some(scrolled.as_str()), "back in sight");
    std::fs::write(
        win._vault.0.join("Long.md"),
        format!("Paragraph added.\n\n{note}"),
    )
    .unwrap();
    win.app.rescan();
    let after = entry(&settle(&mut win));
    assert_eq!(after.as_deref(), Some(scrolled.as_str()), "lines above");
    let ctx = win.ctx.clone();
    let heading = 4;
    win.app.apply(Act::Fold(heading), &ctx);
    assert_eq!(entry(&settle(&mut win)), None, "folded");
    win.app.apply(Act::Fold(heading), &ctx);
    let after = entry(&settle(&mut win));
    assert_eq!(after.as_deref(), Some(scrolled.as_str()), "unfolded");
}

/// A note of many embedded notes in Live Preview, at rest: no block is measured.
#[test]
fn a_live_note_of_many_embeds_at_rest_measures_nothing() {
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
    let mut win = live("live-embeds", &files, 1.0, false);
    win.until_rest(300);
    let before = crate::md::measure::MEASURED.get();
    for _ in 0..5 {
        win.frame(vec![]);
    }
    assert_eq!(crate::md::measure::MEASURED.get() - before, 0);
}

/// A note of three embedded notes of 3000 paragraphs each in Live Preview (one row measured a
/// frame besides those in sight, `sight::ROWS`), opened: no frame measures the whole note.
#[test]
fn no_live_frame_measures_the_whole_note() {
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
    let mut win = Win::new("live-dashboard", &files, 1.0);
    win.app.core.ws.tabs[win.app.core.ws.active].mode = Mode::Live;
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
    assert!(
        most < 2 * one + one / 2,
        "the most a frame measured: {most} of {all}"
    );
}

/// A tag typed into the empty list of a note's properties, then the first paragraph clicked:
/// the click that takes the focus from the tag field writes the tag (the front matter grows by
/// lines), and the paragraph clicked is the block that opens, so what is typed next lands in it.
#[test]
fn a_click_that_writes_a_tag_opens_the_paragraph_clicked() {
    let note = "---\ntags: []\n---\nParagraph one.\n\nParagraph two.\n";
    let mut win = live(
        "live-tag-click",
        &[("Long.md", note.as_bytes())],
        1.0,
        false,
    );
    let shown = win.frame(vec![]);
    let place = |shown: &Shown, text: &str| {
        (shown.texts.iter())
            .find(|(t, _)| t == text)
            .unwrap_or_else(|| panic!("{text} drawn"))
            .1
            .center()
    };
    let click = |win: &mut Win, at: Pos2| {
        let button = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        win.frame(vec![egui::Event::PointerMoved(at)]);
        win.frame(vec![button(true)]);
        win.frame(vec![button(false)])
    };
    click(&mut win, place(&shown, "Add tag"));
    win.frame(vec![egui::Event::Text("work".into())]);
    let shown = win.until_rest(100);
    click(&mut win, place(&shown, "Paragraph one."));
    win.until_rest(100);
    win.frame(vec![egui::Event::Text("X".into())]);
    win.until_rest(100);
    let text = &win.app.core.vault.note(&rel()).unwrap().text;
    assert!(text.starts_with("---\ntags:\n  - work\n---\n"), "{text:?}");
    let typed = text.lines().find(|l| l.contains('X')).expect("typed");
    assert_eq!(typed.replace('X', ""), "Paragraph one.", "{text:?}");
}

/// The same PDF embedded the Markdown way under two headings, the second far out of sight, in
/// Live Preview and in the reading view: each has a room of its own (the one not drawn does not
/// take the room of the one drawn), so the PDF drawn pushes down what follows it, and the view
/// comes to rest.
#[test]
fn identical_markdown_embeds_each_keep_their_room() {
    let filler =
        |s: &str| -> String { (0..60).map(|i| format!("Paragraph {s}{i}.\n\n")).collect() };
    let note = format!(
        "## One\n\n![](Report.pdf)\n\nParagraph after.\n\n{}## Two\n\n![](Report.pdf)\n\nParagraph after.\n\n{}",
        filler("a"),
        filler("b")
    );
    let pdf = report_pdf();
    for mode in [Mode::Live, Mode::Reading] {
        let files: &[(&str, &[u8])] = &[("Long.md", note.as_bytes()), ("Report.pdf", &pdf)];
        let mut win = Win::new(&format!("same-pdf-{mode:?}"), files, 1.0);
        win.app.core.ws.tabs[win.app.core.ws.active].mode = mode;
        let mut shown = until_pages(&mut win);
        for frame in 0.. {
            let at = |w: &str| {
                (shown.texts.iter())
                    .find(|(t, _)| t.ends_with(w))
                    .map(|t| t.1)
            };
            let (pages, after) = (at(" pages").unwrap(), at("Paragraph after.").unwrap());
            assert!(
                after.top() - pages.bottom() > 480.0,
                "{mode:?}, frame {frame}: {pages:?} over {after:?}"
            );
            if !shown.more {
                break;
            }
            assert!(frame < 300, "{mode:?}: still asking for frames");
            shown = win.frame(vec![]);
        }
    }
}

/// The last block of a long note open for editing, the view at the top, the blocks between not
/// measured yet (one row measured a frame besides those in sight, `sight::ROWS`); the scroll
/// bar's thumb dragged down, the blocks coming into sight taller than guessed (so that what
/// follows them is past the length the held button keeps), and let go of: the editor still
/// has the keys, and what is typed lands in its block.
#[test]
fn the_editor_keeps_the_keys_through_a_drag_of_the_thumb() {
    crate::sight::ROWS.set(1);
    let note = long_note(120);
    let mut win = Win::new("live-thumb", &[("Long.md", note.as_bytes())], 1.0);
    win.app.core.ws.tabs[win.app.core.ws.active].mode = Mode::Live;
    win.frame(vec![]);
    let last = note.lines().count() - 2;
    let ctx = win.ctx.clone();
    win.app.apply(Act::StartEdit(rel(), last, 1), &ctx);
    for _ in 0..3 {
        win.frame(vec![]);
    }
    let id = win.app.live.values().next().unwrap().sight.area().unwrap();
    win.scroll_in(id, 0.0);
    for _ in 0..3 {
        win.frame(vec![]);
    }
    let v = view();
    let mut at = egui::pos2(v.right() - 3.0, v.top() + 5.0);
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    win.frame(vec![egui::Event::PointerMoved(at)]);
    win.frame(vec![button(at, true)]);
    for _ in 0..40 {
        at.y += 4.0;
        win.frame(vec![egui::Event::PointerMoved(at)]);
    }
    assert!(
        win.offset_in(id) > 1000.0,
        "the thumb dragged: {}",
        win.offset_in(id)
    );
    win.frame(vec![button(at, false)]);
    win.frame(vec![]);
    win.frame(vec![egui::Event::Text("X".into())]);
    crate::sight::ROWS.set(100);
    win.until_rest(300);
    let text = &win.app.core.vault.note(&rel()).unwrap().text;
    let typed = text.lines().find(|l| l.contains('X')).expect("typed");
    assert!(typed.starts_with("Paragraph 119b"), "{typed}");
}

/// The same base written in the note as a `~~~base` block under two headings, the second far
/// out of sight, in Live Preview and in the reading view: each has a room of its own, so the
/// table drawn pushes down what follows it, in every frame, and the view comes to rest.
#[test]
fn identical_base_blocks_each_keep_their_room() {
    let base = "~~~ base\nfilters:\n  and:\n    - file.hasTag(\"book\")\nviews:\n  - type: table\n    name: Books\n~~~\n";
    let filler =
        |s: &str| -> String { (0..60).map(|i| format!("Paragraph {s}{i}.\n\n")).collect() };
    let note = format!(
        "## One\n\n{base}\nParagraph after.\n\n{}## Two\n\n{base}\nParagraph after.\n\n{}",
        filler("a"),
        filler("b")
    );
    let books = books(30);
    let mut files: Vec<(&str, &[u8])> = vec![("Long.md", note.as_bytes())];
    files.extend(books.iter().map(|(n, t)| (n.as_str(), t.as_slice())));
    for mode in [Mode::Live, Mode::Reading] {
        let mut win = Win::new(&format!("same-base-{mode:?}"), &files, 1.0);
        win.app.core.ws.tabs[win.app.core.ws.active].mode = mode;
        let mut rows = 0;
        for frame in 0.. {
            crate::loads::settle();
            let shown = win.frame(vec![]);
            let after = (shown.texts.iter()).find(|(t, _)| t == "Paragraph after.");
            let drawn: Vec<&Rect> = (shown.texts.iter())
                .filter(|(t, _)| t.starts_with("Book "))
                .map(|(_, r)| r)
                .collect();
            rows = rows.max(drawn.len());
            if let Some((_, after)) = after {
                for r in drawn {
                    assert!(
                        r.bottom() <= after.top() + 1.0,
                        "{mode:?}, frame {frame}: {r:?} over {after:?}"
                    );
                }
            }
            if !shown.more && rows > 0 {
                break;
            }
            assert!(frame < 300, "{mode:?}: still asking for frames");
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert!(rows >= 10, "{mode:?}: the base's rows drawn: {rows}");
    }
}
