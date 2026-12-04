use super::*;
use notes_git::test_hooks::{commit, init, waker};

/// The colour each name of `names` is drawn in by `draw`; none: it is not drawn.
fn colours<const N: usize>(names: [&str; N], mut draw: impl FnMut(&mut egui::Ui)) -> [Option<Color32>; N] {
    let ctx = egui::Context::default();
    let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 700.0))), ..Default::default() };
    let mut out = ctx.run_ui(input, |ui| draw(ui));
    out.textures_delta.clear();
    names.map(|name| {
        out.shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == name => Some(t.galley.job.sections[0].format.color),
            _ => None,
        })
    })
}

/// A file git has a change for is drawn in the colour of its kind in the file tree and in
/// the bookmarks, and a folder with one below it as a changed file, open or not; what is as
/// committed, and every name of a vault in no repository, looks as it always did. Shown with
/// the frame that follows the worker's wake.
#[test]
fn the_file_tree_shows_what_git_tells_changed() {
    let root = notes_core::test_hooks::temp_dir().join(format!("nv-review-git-tree-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let vault = Vault(root.join("V"));
    for (file, text) in [("Welcome.md", "w\n"), ("Sub/Changed.md", "before\n"), ("Sub/Same.md", "same\n"), ("Clean/Same too.md", "same\n")] {
        fs::create_dir_all(vault.0.join(file).parent().unwrap()).unwrap();
        fs::write(vault.0.join(file), text).unwrap();
    }
    init(&vault.0);
    commit(&vault.0);
    fs::write(vault.0.join("Sub/Changed.md"), "after\n").unwrap();
    fs::write(vault.0.join("Fresh.md"), "new\n").unwrap();

    // (only the test changes the vault, and only the worker wakes the app)
    DENY_WATCH.set(true);
    let mut app = App::new();
    let woken;
    (app.core.wake, woken) = waker();
    app.open_vault(vault.0.clone());
    DENY_WATCH.set(false);
    let p = pal(true);
    let plain = p.text.gamma_multiply(0.88);
    let names = ["Changed", "Fresh", "Sub", "Same", "Same too", "Clean", "Welcome"];
    let tree = |app: &App| colours(names, |ui| app.file_tree(ui, Path::new(""), 0, &mut vec![], &p));
    assert_eq!(tree(&app), names.map(|name| Some(if name == "Welcome" { p.text } else { plain })), "no repository was read yet");

    // the worker reads the repository, and wakes the app when it has: the frame after that
    let frame = |app: &mut App| app.core_call(|c, d| ((), c.tick(Instant::now(), d)), None);
    frame(&mut app);
    woken.wait();
    frame(&mut app);
    let told = [p.modified, p.added, p.modified, plain, plain, plain, p.text];
    assert_eq!(tree(&app), told.map(Some));
    // a folder that is closed keeps its colour, and the file shown the one of its change
    app.core.ws.collapsed.insert("Sub".into());
    assert_eq!(tree(&app)[..3], [None, Some(p.added), Some(p.modified)]);
    app.core.ws.collapsed.clear();
    app.apply(Act::Open("Sub/Changed.md".into(), false), &egui::Context::default());
    assert_eq!(tree(&app)[0], Some(p.modified));

    drop(app);
    let _ = fs::remove_dir_all(&root);
}
