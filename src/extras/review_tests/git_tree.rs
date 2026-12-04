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

/// Every text `draw` paints, with its colour, in the order it is painted.
fn painted(mut draw: impl FnMut(&mut egui::Ui)) -> Vec<(String, Color32)> {
    let ctx = egui::Context::default();
    let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 700.0))), ..Default::default() };
    let mut out = ctx.run_ui(input, |ui| draw(ui));
    out.textures_delta.clear();
    let text = |s: &egui::epaint::ClippedShape| match &s.shape {
        egui::Shape::Text(t) => Some((t.galley.text().to_string(), t.galley.job.sections.first().map_or(t.fallback_color, |s| s.format.color))),
        _ => None,
    };
    out.shapes.iter().filter_map(text).collect()
}

/// An app on the vault in `dir`, with what the worker read of its repository taken in.
fn read(dir: &Path) -> (App, notes_git::test_hooks::Woken) {
    // (only the test changes the vault, and only the worker wakes the app)
    DENY_WATCH.set(true);
    let mut app = App::new();
    let woken;
    (app.core.wake, woken) = waker();
    app.open_vault(dir.to_path_buf());
    DENY_WATCH.set(false);
    frame(&mut app);
    woken.wait();
    frame(&mut app);
    (app, woken)
}

fn frame(app: &mut App) {
    app.core_call(|c, d| ((), c.tick(Instant::now(), d)), None);
}

/// The git panel says where the repository stands and lists the changed files by their
/// groups — a group without files has no title — each with its letter, its name in the
/// colour of its change and its folder; a file that is gone is listed here. A click opens
/// the file, and does nothing for one that is gone. A repository without changes, and a
/// vault in none, say so. The palette shows the panel.
#[test]
fn the_git_panel_lists_the_changes() {
    let root = notes_core::test_hooks::temp_dir().join(format!("nv-review-git-panel-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let (vault, plain) = (Vault(root.join("V")), root.join("Plain"));
    for (file, text) in [("Welcome.md", "w\n"), ("Sub/Changed.md", "before\n"), ("Gone.md", "gone\n")] {
        fs::create_dir_all(vault.0.join(file).parent().unwrap()).unwrap();
        fs::write(vault.0.join(file), text).unwrap();
    }
    init(&vault.0);
    commit(&vault.0);
    fs::write(vault.0.join("Sub/Changed.md"), "after\n").unwrap();
    fs::write(vault.0.join("Fresh.md"), "new\n").unwrap();
    fs::remove_file(vault.0.join("Gone.md")).unwrap();

    let (mut app, woken) = read(&vault.0);
    let p = pal(true);
    let texts = painted(|ui| app.git_view(ui, &p, &mut vec![]));
    let shown = |text: &str| texts.iter().find(|(t, _)| t == text).map(|(_, colour)| *colour);
    assert_eq!(texts.iter().map(|(t, _)| t.as_str()).filter(|t| notes_core::git::GROUPS.contains(t)).collect::<Vec<_>>(), ["Changes", "Added", "Deleted"], "{texts:?}");
    assert!(shown("trunk").is_some(), "the branch: {texts:?}");
    for (letter, name, colour) in [("M", "Changed.md", p.modified), ("A", "Fresh.md", p.added), ("D", "Gone.md", p.deleted)] {
        assert_eq!((shown(letter), shown(name)), (Some(colour), Some(colour)), "{name}: {texts:?}");
    }
    assert_eq!(shown("Sub"), Some(p.faint), "the folder of a file in one");

    // a click opens the file; one that is gone has nothing to open
    let ctx = egui::Context::default();
    let mut acts = vec![];
    assert!(click_label(&ctx, "Gone.md", |ui| app.git_view(ui, &p, &mut acts)));
    assert!(acts.is_empty());
    assert!(click_label(&ctx, "Fresh.md", |ui| app.git_view(ui, &p, &mut acts)));
    assert!(matches!(&acts[..], [Act::Open(rel, false)] if rel == Path::new("Fresh.md")));
    for act in acts {
        app.apply(act, &ctx);
    }
    assert_eq!(app.tab(), Tab::Note("Fresh.md".into()));

    // all committed: nothing is listed, and the panel says so
    commit(&vault.0);
    let mut git = app.core.git.take().unwrap();
    git.refresh(&app.core);
    app.core.git = Some(git);
    woken.wait();
    frame(&mut app);
    let texts: Vec<String> = painted(|ui| app.git_view(ui, &p, &mut vec![])).into_iter().map(|(t, _)| t).collect();
    assert_eq!(texts, ["trunk", "No changes since the last commit."]);

    // the palette shows the panel in the right sidebar
    assert!(commands().iter().any(|(name, _, act)| *name == "Git: Show changes" && matches!(act, Act::RightView(RightView::Git))));
    assert!(!app.right);
    app.apply(Act::RightView(RightView::Git), &ctx);
    assert!(app.right && app.right_view == RightView::Git);
    drop(app);

    // a vault in no repository
    fs::create_dir_all(&plain).unwrap();
    fs::write(plain.join("Note.md"), "n\n").unwrap();
    let (app, _woken) = read(&plain);
    let texts: Vec<String> = painted(|ui| app.git_view(ui, &p, &mut vec![])).into_iter().map(|(t, _)| t).collect();
    assert_eq!(texts, ["This vault is not a git repository."]);
    drop(app);
    let _ = fs::remove_dir_all(&root);
}
