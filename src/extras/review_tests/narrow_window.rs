use super::*;

thread_local! {
    /// the time of the next frame of a test, in seconds
    static CLOCK: std::cell::Cell<f64> = const { std::cell::Cell::new(0.0) };
}

/// A frame of the window of a test with the `events`: 1000 points wide on a screen of
/// `monitor` points, 0.15 s after the frame before by the clock the test gives the frames
/// (no real time passes or is read: the delay is well between two frames). As on Wayland,
/// the system tells no rectangle of the window on the screen. Tells where the file "Beta"
/// of the tree is drawn, if it is.
fn frame_with(
    app: &mut App,
    ctx: &egui::Context,
    monitor: f32,
    events: Vec<egui::Event>,
) -> Option<Pos2> {
    let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 700.0));
    let time = CLOCK.with(|c| c.replace(c.get() + 0.15));
    let mut input = egui::RawInput {
        time: Some(time),
        focused: true,
        screen_rect: Some(rect),
        events,
        ..Default::default()
    };
    let info = input.viewports.entry(egui::ViewportId::ROOT).or_default();
    // (no `inner_rect`: Wayland tells none, and the width is not to be read from it)
    info.monitor_size = Some(Vec2::new(monitor, 1200.0));
    let mut frame = eframe::Frame::_new_kittest();
    let mut out = ctx.run_ui(input, |ui| eframe::App::ui(app, ui, &mut frame));
    out.textures_delta.clear();
    out.shapes.iter().find_map(|s| match &s.shape {
        egui::Shape::Text(t) if t.galley.text() == "Beta" => {
            Some(t.visual_bounding_rect().center())
        }
        _ => None,
    })
}

/// Such a frame with the pointer moved to `at`. Tells whether the file "Beta" is drawn.
fn frame(app: &mut App, ctx: &egui::Context, monitor: f32, at: Option<Pos2>) -> bool {
    frame_with(
        app,
        ctx,
        monitor,
        at.map(egui::Event::PointerMoved).into_iter().collect(),
    )
    .is_some()
}

/// A window at most half as wide as its screen closes the left sidebar, a wider one opens
/// it: at the start and when a resize crosses that width, not on every frame, so what the
/// user toggled stays.
#[test]
fn the_left_sidebar_is_closed_in_a_window_of_half_the_screen() {
    let (_vault, mut app) = Vault::open("narrow-default", &[("Alpha.md", b"a"), ("Beta.md", b"b")]);
    let ctx = egui::Context::default();
    assert!(
        frame(&mut app, &ctx, 1900.0, None) && app.left,
        "wider than half: open"
    );
    assert!(
        !frame(&mut app, &ctx, 2000.0, None) && !app.left,
        "half the screen: closed"
    );
    app.apply(Act::ToggleLeft, &ctx);
    assert!(
        frame(&mut app, &ctx, 2400.0, None) && app.left,
        "the user's choice stays at this size"
    );
    app.apply(Act::ToggleLeft, &ctx);
    assert!(!frame(&mut app, &ctx, 2400.0, None));
    assert!(
        frame(&mut app, &ctx, 1600.0, None) && app.left,
        "wide again: open"
    );

    // under 800 points the window is a small one on any screen, and where none is told
    let window = |width: f32, monitor: Option<f32>| {
        crate::view::narrow_window(width, monitor.map(|m| Vec2::new(m, 1200.0)))
    };
    assert_eq!(
        [
            window(799.0, Some(1280.0)),
            window(799.0, None),
            window(800.0, Some(1280.0)),
            window(800.0, None)
        ],
        [true, true, false, false]
    );

    let (_vault, mut app) = Vault::open("narrow-start", &[("Alpha.md", b"a"), ("Beta.md", b"b")]);
    assert!(
        !frame(&mut app, &egui::Context::default(), 2400.0, None) && !app.left,
        "started narrow: closed"
    );
}

/// The closed sidebar is shown over the notes while the pointer is on the ribbon or on the
/// sidebar so shown, and goes when the pointer leaves; it takes no room and stays closed.
#[test]
fn the_closed_left_sidebar_is_shown_while_the_pointer_is_on_the_ribbon() {
    let (_vault, mut app) = Vault::open("narrow-peek", &[("Alpha.md", b"a"), ("Beta.md", b"b")]);
    let ctx = egui::Context::default();
    let (ribbon, side, notes) = (
        Pos2::new(18.0, 400.0),
        Pos2::new(200.0, 400.0),
        Pos2::new(700.0, 400.0),
    );
    assert!(!frame(&mut app, &ctx, 2400.0, Some(notes)));
    // (not at once: a pointer that crosses the ribbon shows nothing)
    assert!(
        !frame(&mut app, &ctx, 2400.0, Some(ribbon))
            && !frame(&mut app, &ctx, 2400.0, None)
            && app.peek.is_none(),
        "0.15 s on the ribbon: not yet"
    );
    frame(&mut app, &ctx, 2400.0, Some(notes));
    assert!(
        !frame(&mut app, &ctx, 2400.0, Some(ribbon)) && !frame(&mut app, &ctx, 2400.0, None),
        "the rest starts anew"
    );
    frame(&mut app, &ctx, 2400.0, None);
    frame(&mut app, &ctx, 2400.0, None);
    assert!(
        frame(&mut app, &ctx, 2400.0, None) && app.peek.is_some() && !app.left,
        "rested on the ribbon: shown"
    );
    frame(&mut app, &ctx, 2400.0, Some(side));
    assert!(
        frame(&mut app, &ctx, 2400.0, None) && app.peek.is_some(),
        "on the sidebar: stays"
    );
    frame(&mut app, &ctx, 2400.0, Some(notes));
    assert!(
        !frame(&mut app, &ctx, 2400.0, None) && app.peek.is_none() && !app.left,
        "away: gone"
    );
    // a click on a file in it opens the file: in the sidebar shown over the notes, which
    // stays closed and is shown until the pointer leaves
    for at in [Some(ribbon), None, None] {
        frame(&mut app, &ctx, 2400.0, at);
    }
    let beta = frame_with(&mut app, &ctx, 2400.0, vec![]).expect("the file is listed");
    frame(&mut app, &ctx, 2400.0, Some(beta));
    for pressed in [true, false] {
        let click = egui::Event::PointerButton {
            pos: beta,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        frame_with(&mut app, &ctx, 2400.0, vec![click]);
        assert!(
            app.peek.is_some() && !app.left,
            "clicked in the sidebar shown over the notes"
        );
    }
    assert_eq!(app.current(), Some(PathBuf::from("Beta.md")));
}
