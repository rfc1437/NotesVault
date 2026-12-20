//! Source mode (PERFPLAN step 6, A7): the note is highlighted once per change of its text, its
//! size or the theme, not in every frame; a jump goes to where the laid-out text has the line,
//! wrapped lines above it included.
use super::frame_counts::frame_out;
use super::reading_view::long_note;
use super::*;
use notes_core::test_hooks::HIGHLIGHTS;

/// A vault whose note `Long.md` holds `text`, open in source mode.
fn source(name: &str, text: &str) -> (Vault, App, egui::Context) {
    let (vault, mut app) = Vault::open(name, &[("Long.md", text.as_bytes())]);
    app.open(PathBuf::from("Long.md"), false);
    app.core.ws.tabs[app.core.ws.active].mode = Mode::Source;
    (vault, app, egui::Context::default())
}

/// A frame: where the source editor painted the note's text (the laid-out text and its place),
/// the rectangle it was clipped to (the view), and whether egui asked for another frame.
fn editor(
    app: &mut App,
    ctx: &egui::Context,
    events: Vec<egui::Event>,
) -> (Option<(Arc<egui::Galley>, Pos2, Rect)>, bool) {
    let text = app
        .core
        .vault
        .note(Path::new("Long.md"))
        .unwrap()
        .text
        .clone();
    let out = frame_out(app, ctx, events);
    let more = (out.viewport_output.get(&egui::ViewportId::ROOT))
        .is_some_and(|v| v.repaint_delay.is_zero());
    let found = out.shapes.iter().find_map(|s| match &s.shape {
        egui::Shape::Text(t) if t.galley.text() == text => {
            Some((t.galley.clone(), t.pos, s.clip_rect))
        }
        _ => None,
    });
    (found, more)
}

/// Frames until egui asks for none (a scroll eased in): the last.
fn until_rest(app: &mut App, ctx: &egui::Context) -> (Arc<egui::Galley>, Pos2, Rect) {
    for _ in 0..200 {
        let (found, more) = editor(app, ctx, vec![]);
        if !more {
            return found.expect("the note is shown in the source editor");
        }
    }
    panic!("still asking for frames");
}

/// At rest the note is not highlighted again; each key typed highlights it once; another width
/// or zoom lays the same highlighted text out anew without highlighting it.
#[test]
fn the_note_is_highlighted_once_per_change() {
    let (_vault, mut app, ctx) = source("source-highlight", &long_note(40));
    let (galley, pos, _) = until_rest(&mut app, &ctx);
    let before = HIGHLIGHTS.get();
    for _ in 0..10 {
        editor(&mut app, &ctx, vec![]);
    }
    assert_eq!(HIGHLIGHTS.get() - before, 0, "highlighted at rest");
    // (into the text: the editor takes the focus)
    let at = pos + galley.rows[0].rect().center().to_vec2();
    let click = |pressed| egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    editor(
        &mut app,
        &ctx,
        vec![egui::Event::PointerMoved(at), click(true)],
    );
    editor(&mut app, &ctx, vec![click(false)]);
    until_rest(&mut app, &ctx);
    for (i, key) in ["§", "¶", "¤"].into_iter().enumerate() {
        let before = HIGHLIGHTS.get();
        editor(&mut app, &ctx, vec![egui::Event::Text(key.into())]);
        editor(&mut app, &ctx, vec![]);
        let typed = &app.core.vault.note(Path::new("Long.md")).unwrap().text;
        assert_eq!(typed.matches(['§', '¶', '¤']).count(), i + 1, "typed");
        assert_eq!(HIGHLIGHTS.get() - before, 1, "key {key}");
    }
    let before = HIGHLIGHTS.get();
    app.readable = !app.readable;
    ctx.set_zoom_factor(1.5);
    let (wide, _, _) = until_rest(&mut app, &ctx);
    assert_ne!(wide.rect.width(), galley.rect.width(), "laid out anew");
    assert_eq!(
        HIGHLIGHTS.get() - before,
        0,
        "highlighted for a width or zoom"
    );
}

/// A jump (the outline, find, a link) puts the line in the middle of the view, where the
/// laid-out text has it: below paragraphs that wrap (it was put at its number of rows, well
/// above), at two widths and two zooms.
#[test]
fn a_jump_lands_on_the_line_where_it_is_laid_out() {
    let note = long_note(60);
    let line = note.lines().position(|l| l == "## Heading 40").unwrap();
    let start: usize = note
        .split('\n')
        .take(line)
        .map(|l| l.chars().count() + 1)
        .sum();
    for zoom in [1.0, 1.5] {
        for readable in [true, false] {
            let (_vault, mut app, ctx) = source("source-jump", &note);
            ctx.set_zoom_factor(zoom);
            app.readable = readable;
            until_rest(&mut app, &ctx);
            app.scroll_to = Some(line);
            let (galley, pos, view) = until_rest(&mut app, &ctx);
            let wrapped = galley.rows.len() - note.lines().count();
            assert!(wrapped > 20, "{wrapped} rows wrapped");
            let row = galley.pos_from_cursor(egui::text::CCursor::new(start));
            let row = row.translate(pos.to_vec2());
            assert!(
                (row.center().y - view.center().y).abs() <= 1.0,
                "zoom {zoom}, readable {readable}: the line at {row:?}, the view {view:?}"
            );
            assert!(
                galley.text()[galley.text().char_indices().nth(start).unwrap().0..]
                    .starts_with("## Heading 40")
            );
        }
    }
}

/// The byte ranges of the laid-out text that find marks (`md::FIND_BG`), the sections of one
/// mark joined.
fn marked(galley: &egui::Galley) -> Vec<(usize, usize)> {
    let mut marks: Vec<(usize, usize)> = vec![];
    for s in (galley.job.sections.iter()).filter(|s| s.format.background == md::FIND_BG) {
        let (a, b) = (s.byte_range.start.0, s.byte_range.end.0);
        match marks.last_mut() {
            Some(last) if last.1 == a => last.1 = b,
            _ => marks.push((a, b)),
        }
    }
    marks
}

/// Find opened, its query changed and find closed, nothing edited: the editor marks what a
/// fresh highlighting marks each time (it kept the text it had highlighted before find), and
/// highlights nothing at rest.
#[test]
fn find_marks_what_it_finds_in_the_kept_text() {
    let (_vault, mut app, ctx) = source("source-find-marks", &long_note(10));
    until_rest(&mut app, &ctx);
    for q in ["apple", "orchard", "Willow", ""] {
        app.find = (!q.is_empty()).then(|| crate::extras::FindBar {
            q: q.into(),
            ..Default::default()
        });
        let (galley, _, _) = until_rest(&mut app, &ctx);
        let fresh = notes_core::md::find_ranges(galley.text(), &q.to_lowercase());
        assert!(q.is_empty() || fresh.len() > 1, "{q}: {fresh:?}");
        assert_eq!(marked(&galley), fresh, "find “{q}”");
        let before = HIGHLIGHTS.get();
        for _ in 0..5 {
            editor(&mut app, &ctx, vec![]);
        }
        assert_eq!(
            HIGHLIGHTS.get() - before,
            0,
            "highlighted at rest, find “{q}”"
        );
    }
}

/// Find goes to a match far down a line that wraps into more rows than the view holds: the
/// match is in the middle of the view (the line's first row was), at two widths.
#[test]
fn find_goes_to_the_match_inside_a_long_line() {
    let words = "the apple of the orchard under the willow and the long road home ";
    let note = format!(
        "{}{} zebracorn {}\n\n{}",
        long_note(10),
        words.repeat(150),
        words,
        long_note(10)
    );
    let at = note[..note.find("zebracorn").unwrap()].chars().count();
    let start = long_note(10).chars().count();
    for readable in [true, false] {
        let (_vault, mut app, ctx) = source("source-find-jump", &note);
        app.readable = readable;
        until_rest(&mut app, &ctx);
        app.find = Some(crate::extras::FindBar {
            focus: true,
            ..Default::default()
        });
        until_rest(&mut app, &ctx);
        editor(&mut app, &ctx, vec![egui::Event::Text("zebracorn".into())]);
        let enter = super::reading_view::key(egui::Key::Enter, Modifiers::NONE);
        editor(&mut app, &ctx, vec![enter]);
        let (galley, pos, view) = until_rest(&mut app, &ctx);
        let line = galley.pos_from_cursor(egui::text::CCursor::new(start));
        let row = galley.pos_from_cursor(egui::text::CCursor {
            prefer_next_row: true,
            ..egui::text::CCursor::new(at)
        });
        assert!(
            row.top() - line.top() > view.height(),
            "the line is longer than the view"
        );
        let row = row.translate(pos.to_vec2());
        assert!(
            (row.center().y - view.center().y).abs() <= 1.0,
            "readable {readable}: the match at {row:?}, the view {view:?}"
        );
    }
}
