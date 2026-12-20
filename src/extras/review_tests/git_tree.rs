use super::*;
use notes_git::test_hooks::{commit, init, waker};

/// The colour each name of `names` is drawn in by `draw`; none: it is not drawn.
fn colours<const N: usize>(
    names: [&str; N],
    mut draw: impl FnMut(&mut egui::Ui),
) -> [Option<Color32>; N] {
    let ctx = egui::Context::default();
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 700.0))),
        ..Default::default()
    };
    let mut out = ctx.run_ui(input, |ui| draw(ui));
    out.textures_delta.clear();
    names.map(|name| {
        out.shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == name => {
                Some(t.galley.job.sections[0].format.color)
            }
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
    let root = notes_core::test_hooks::TestDir::named("nv-review-git-tree");
    let vault = Vault(root.join("V"));
    for (file, text) in [
        ("Welcome.md", "w\n"),
        ("Sub/Changed.md", "before\n"),
        ("Sub/Same.md", "same\n"),
        ("Clean/Same too.md", "same\n"),
    ] {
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
    let names = [
        "Changed", "Fresh", "Sub", "Same", "Same too", "Clean", "Welcome",
    ];
    let tree = |app: &App| {
        colours(names, |ui| {
            app.file_tree(ui, Path::new(""), 0, &mut vec![], &p)
        })
    };
    assert_eq!(
        tree(&app),
        names.map(|name| Some(if name == "Welcome" { p.text } else { plain })),
        "no repository was read yet"
    );

    // the worker reads the repository, and wakes the app when it has: the frame after that.
    // (The reading is held until the frame that asked for it is over: it cannot be taken in
    // by that one.)
    let frame = |app: &mut App| app.core_call(|c, d| ((), c.tick(Instant::now(), d)), None);
    let (reading, read) = notes_git::test_hooks::held_at(&vault.0, "status");
    frame(&mut app);
    reading.recv().unwrap();
    assert_eq!(
        tree(&app),
        names.map(|name| Some(if name == "Welcome" { p.text } else { plain })),
        "nothing was read yet"
    );
    read.send(()).unwrap();
    woken.wait();
    frame(&mut app);
    let told = [p.modified, p.added, p.modified, plain, plain, plain, p.text];
    assert_eq!(tree(&app), told.map(Some));
    // a folder that is closed keeps its colour, and the file shown the one of its change
    app.core.ws.collapsed.insert("Sub".into());
    assert_eq!(tree(&app)[..3], [None, Some(p.added), Some(p.modified)]);
    app.core.ws.collapsed.clear();
    app.apply(
        Act::Open("Sub/Changed.md".into(), false),
        &egui::Context::default(),
    );
    assert_eq!(tree(&app)[0], Some(p.modified));

    drop(app);
}

/// Every text `draw` paints, with its colour, in the order it is painted.
fn painted(mut draw: impl FnMut(&mut egui::Ui)) -> Vec<(String, Color32)> {
    let ctx = egui::Context::default();
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 700.0))),
        ..Default::default()
    };
    let mut out = ctx.run_ui(input, |ui| draw(ui));
    out.textures_delta.clear();
    let text = |s: &egui::epaint::ClippedShape| match &s.shape {
        egui::Shape::Text(t) => Some((
            t.galley.text().to_string(),
            t.galley
                .job
                .sections
                .first()
                .map_or(t.fallback_color, |s| s.format.color),
        )),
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
    settle(&mut app, &woken);
    (app, woken)
}

/// The repository of `app` is read again, and that very reading taken in (a frame may have
/// taken in one asked for before, or this one with another thing the app was woken for).
fn reread(app: &mut App, woken: &notes_git::test_hooks::Woken) {
    let before = notes_git::test_hooks::readings(&app.core).0;
    let mut git = app.core.git.take().unwrap();
    git.refresh(&app.core);
    app.core.git = Some(git);
    let asked = notes_git::test_hooks::readings(&app.core).0;
    assert!(
        asked > before,
        "the repository was not asked to be read again"
    );
    while notes_git::test_hooks::readings(&app.core).1 < asked {
        woken.wait();
        frame(app);
    }
}

/// A turn of the core, as a frame begins with one.
fn frame(app: &mut App) {
    app.core_call(|c, d| ((), c.tick(Instant::now(), d)), None);
}

/// A frame, and one each time the worker woke the app after that, until nothing git asked
/// for is on its way (`notes_git::test_hooks::settled`): all of it is taken in, whichever
/// frame took what in (one can take in more than it was woken for).
fn settle(app: &mut App, woken: &notes_git::test_hooks::Woken) {
    frame(app);
    while !notes_git::test_hooks::settled(&app.core) {
        woken.wait();
        frame(app);
    }
}

/// The git panel says where the repository stands and lists the changed files by their
/// groups — a group without files has no title — each with its letter, its name in the
/// colour of its change and its folder; a file that is gone is listed here. A click opens
/// the file, and does nothing for one that is gone. A repository without changes, and a
/// vault in none, say so. The palette shows the panel.
#[test]
fn the_git_panel_lists_the_changes() {
    let root = notes_core::test_hooks::TestDir::named("nv-review-git-panel");
    let (vault, plain) = (Vault(root.join("V")), root.join("Plain"));
    for (file, text) in [
        ("Welcome.md", "w\n"),
        ("Sub/Changed.md", "before\n"),
        ("Gone.md", "gone\n"),
    ] {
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
    let shown = |text: &str| {
        texts
            .iter()
            .find(|(t, _)| t == text)
            .map(|(_, colour)| *colour)
    };
    assert_eq!(
        texts
            .iter()
            .map(|(t, _)| t.as_str())
            .filter(|t| notes_core::git::GROUPS.contains(t))
            .collect::<Vec<_>>(),
        ["Changes", "Added", "Deleted"],
        "{texts:?}"
    );
    assert!(shown("trunk").is_some(), "the branch: {texts:?}");
    for (letter, name, colour) in [
        ("M", "Changed.md", p.modified),
        ("A", "Fresh.md", p.added),
        ("D", "Gone.md", p.deleted),
    ] {
        assert_eq!(
            (shown(letter), shown(name)),
            (Some(colour), Some(colour)),
            "{name}: {texts:?}"
        );
    }
    assert_eq!(shown("Sub"), Some(p.faint), "the folder of a file in one");

    // a click shows the changes of the file in a tab, also of one that is gone
    let ctx = egui::Context::default();
    let shows = |acts: &[Act], rel: &str| matches!(acts, [Act::Cmd(Command::Show { tab: Tab::Diff { rel: of, rev: None }, new_tab: false })] if of == Path::new(rel));
    let mut acts = vec![];
    assert!(click_label(&ctx, "Gone.md", |ui| app.git_view(ui, &p, &mut acts)));
    assert!(shows(&acts, "Gone.md"));
    acts.clear();
    assert!(click_label(&ctx, "Fresh.md", |ui| app.git_view(ui, &p, &mut acts)));
    assert!(shows(&acts, "Fresh.md"));
    for act in acts {
        app.apply(act, &ctx);
    }
    assert_eq!(
        app.tab(),
        Tab::Diff {
            rel: "Fresh.md".into(),
            rev: None
        }
    );

    // all committed: nothing is listed, and the panel says so
    commit(&vault.0);
    reread(&mut app, &woken);
    let texts: Vec<String> = painted(|ui| app.git_view(ui, &p, &mut vec![]))
        .into_iter()
        .map(|(t, _)| t)
        .collect();
    assert!(
        texts.starts_with(&[
            "trunk".to_string(),
            "No changes since the last commit.".to_string()
        ]) && !texts
            .iter()
            .any(|t| notes_core::git::GROUPS.contains(&t.as_str())),
        "{texts:?}"
    );

    // the palette shows the panel in the right sidebar
    assert!(
        commands()
            .iter()
            .any(|(name, _, act)| *name == "Git: Show changes"
                && matches!(act, Act::RightView(RightView::Git)))
    );
    assert!(!app.right);
    app.apply(Act::RightView(RightView::Git), &ctx);
    assert!(app.right && app.right_view == RightView::Git);
    drop(app);

    // a vault in no repository
    fs::create_dir_all(&plain).unwrap();
    fs::write(plain.join("Note.md"), "n\n").unwrap();
    let (mut app, _woken) = read(&plain);
    let texts: Vec<String> = painted(|ui| app.git_view(ui, &p, &mut vec![]))
        .into_iter()
        .map(|(t, _)| t)
        .collect();
    assert_eq!(
        texts,
        [
            "This vault is not a git repository.",
            "Initialise repository"
        ]
    );
    drop(app);
}

/// The history panel lists the commits that changed the file shown, the newest first, each
/// with when it was made, by whom and its short name, and none of the commits that changed
/// other files; the file's changes that are not committed stand above them. A long history
/// is read on from the button under it. Another file that is shown is read for; a file git
/// was never told of says so. A click on a commit does nothing yet. The palette shows the
/// panel.
#[test]
fn the_history_panel_lists_the_commits_of_the_file_shown() {
    use notes_core::git::LOG_PAGE;
    use notes_git::test_hooks::commit_as;
    let root = notes_core::test_hooks::TestDir::named("nv-review-git-history");
    let vault = Vault(root.join("V"));
    fs::create_dir_all(&vault.0).unwrap();
    fs::write(vault.0.join("Welcome.md"), "w\n").unwrap();
    fs::write(vault.0.join("Other.md"), "o\n").unwrap();
    init(&vault.0);
    commit_as(&vault.0, "both are new", 1_000_000);
    for i in 0..LOG_PAGE + 3 {
        fs::write(vault.0.join("Welcome.md"), format!("{i}\n")).unwrap();
        commit_as(&vault.0, &format!("welcome {i}"), 2_000_000 + i as i64 * 60);
    }
    fs::write(vault.0.join("Other.md"), "changed\n").unwrap();
    commit_as(&vault.0, "the other one", 3_000_000);
    fs::write(vault.0.join("Welcome.md"), "not committed\n").unwrap();
    fs::write(vault.0.join("Fresh.md"), "new\n").unwrap();

    let (mut app, woken) = read(&vault.0);
    let (p, ctx) = (pal(true), egui::Context::default());
    // the panel as it is drawn, and what it asks for done; `wait`: the worker reads for it
    let draw = |app: &mut App, wait: bool| {
        let mut acts = vec![];
        let texts = painted(|ui| app.history_view(ui, &p, &mut acts));
        let asked = !acts.is_empty();
        for act in acts {
            app.apply(act, &ctx);
        }
        assert_eq!(asked, wait, "{texts:?}");
        if wait {
            settle(app, &woken);
        }
        texts
    };
    app.apply(Act::Open("Welcome.md".into(), false), &ctx);
    let texts = draw(&mut app, true);
    assert!(
        texts.iter().any(|(t, _)| t == "Reading the history…"),
        "{texts:?}"
    );
    let texts = draw(&mut app, false);
    let newest = LOG_PAGE + 2;
    let at = |text: &str| {
        texts
            .iter()
            .position(|(t, _)| t == text)
            .unwrap_or_else(|| panic!("{text} is not drawn: {texts:?}"))
    };
    let when = notes_core::snapshots::fmt_ts(2_000_000 + newest as i64 * 60);
    let order = [
        "Welcome.md",
        "M  Uncommitted changes",
        &format!("welcome {newest}"),
        when.as_str(),
        "Test",
        &format!("welcome {}", newest - 1),
    ]
    .map(at);
    assert!(
        order.is_sorted() && !texts.iter().any(|(t, _)| t == "the other one"),
        "{texts:?}"
    );
    assert_eq!(texts[at("M  Uncommitted changes")].1, p.modified);
    let log = app.core.git_log().unwrap();
    assert!(
        log.commits.len() == LOG_PAGE
            && log.more
            && texts.iter().any(|(t, _)| *t == log.commits[0].short)
    );

    // a click on a commit shows what it changed in the file, one on the changes that are
    // not committed those, each in a tab
    let newest_id = app.core.git_log().unwrap().commits[0].id.clone();
    let mut acts = vec![];
    assert!(click_label(&ctx, &format!("welcome {newest}"), |ui| app
        .history_view(ui, &p, &mut acts)));
    assert!(
        matches!(&acts[..], [Act::Cmd(Command::Show { tab: Tab::Diff { rel, rev: Some(id) }, new_tab: false })] if rel == Path::new("Welcome.md") && *id == newest_id)
    );
    acts.clear();
    assert!(click_label(&ctx, "M  Uncommitted changes", |ui| app
        .history_view(ui, &p, &mut acts)));
    assert!(
        matches!(&acts[..], [Act::Cmd(Command::Show { tab: Tab::Diff { rel, rev: None }, new_tab: false })] if rel == Path::new("Welcome.md"))
    );
    // the rest of the history is read when it is asked for
    app.apply(Act::Cmd(Command::GitLogMore), &ctx);
    settle(&mut app, &woken);
    let log = app.core.git_log().unwrap();
    assert!(
        log.commits.len() == LOG_PAGE + 4
            && !log.more
            && log.commits.last().unwrap().summary == "both are new"
    );

    // another file is shown: its history
    app.apply(Act::Open("Other.md".into(), false), &ctx);
    draw(&mut app, true);
    let texts: Vec<String> = draw(&mut app, false).into_iter().map(|(t, _)| t).collect();
    assert!(
        texts.starts_with(&["Other.md".to_string(), "the other one".to_string()])
            && texts.contains(&"both are new".to_string())
            && !texts.iter().any(|t| t.starts_with("welcome")),
        "{texts:?}"
    );
    // a file git was never told of
    app.apply(Act::Open("Fresh.md".into(), false), &ctx);
    draw(&mut app, true);
    let texts: Vec<String> = draw(&mut app, false).into_iter().map(|(t, _)| t).collect();
    assert_eq!(
        texts,
        [
            "Fresh.md",
            "A  Uncommitted changes",
            "This file is not committed yet."
        ]
    );

    // the palette shows the panel in the right sidebar
    assert!(
        commands()
            .iter()
            .any(|(name, _, act)| *name == "Git: Show file history"
                && matches!(act, Act::RightView(RightView::History)))
    );
    app.apply(Act::RightView(RightView::History), &ctx);
    assert!(app.right && app.right_view == RightView::History);
    drop(app);
}

/// What `draw` paints behind its texts: the colours of the areas it fills.
fn filled(mut draw: impl FnMut(&mut egui::Ui)) -> Vec<Color32> {
    let ctx = egui::Context::default();
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 700.0))),
        ..Default::default()
    };
    let mut out = ctx.run_ui(input, |ui| draw(ui));
    out.textures_delta.clear();
    out.shapes
        .iter()
        .filter_map(|s| {
            if let egui::Shape::Rect(r) = &s.shape {
                Some(r.fill)
            } else {
                None
            }
        })
        .collect()
}

/// The changes of a file are shown in a tab: its lines with their numbers and signs in the
/// colours of their sides, on a tint of those, in one column or — the button at the top,
/// kept in the settings — side by side. Read again when the file changes. "Open file" opens
/// the file. What was read is let go with the tab. The tab follows its file when that is
/// renamed, and stays when it is moved to the trash. The palette shows the changes of the
/// file shown.
#[test]
fn the_changes_of_a_file_are_shown_in_a_tab() {
    let root = notes_core::test_hooks::TestDir::named("nv-review-git-diff");
    let vault = Vault(root.join("V"));
    fs::create_dir_all(&vault.0).unwrap();
    let lines = |changed: &[(u32, &str)]| {
        (1..=12)
            .map(|n| {
                changed
                    .iter()
                    .find(|(at, _)| *at == n)
                    .map_or(format!("line {n}\n"), |(_, text)| format!("{text}\n"))
            })
            .collect::<String>()
    };
    fs::write(vault.0.join("Welcome.md"), lines(&[])).unwrap();
    fs::write(vault.0.join("Same.md"), "same\n").unwrap();
    init(&vault.0);
    commit(&vault.0);
    fs::write(vault.0.join("Welcome.md"), lines(&[(6, "line six")])).unwrap();
    let (mut app, woken) = read(&vault.0);
    let (p, ctx) = (pal(true), egui::Context::default());
    let diff = |rel: &str| Tab::Diff {
        rel: rel.into(),
        rev: None,
    };
    // the tab as it is drawn, and what it asks for done; `wait`: the worker reads for it
    let draw = |app: &mut App, wait: bool| {
        let Tab::Diff { rel, rev } = app.tab() else {
            panic!("no diff tab is shown: {:?}", app.tab())
        };
        let mut acts = vec![];
        let texts = painted(|ui| app.diff_view(ui, &rel, rev.as_deref(), &p, &mut acts));
        assert_eq!(!acts.is_empty(), wait, "{texts:?}");
        for act in acts {
            app.apply(act, &ctx);
        }
        if wait {
            settle(app, &woken);
        }
        texts
    };

    // the palette: the changes of the file shown, and an error where it has none
    assert!(commands().iter().any(
        |(name, _, act)| *name == "Git: Show changes of current file"
            && matches!(act, Act::Cmd(Command::GitChanges(None)))
    ));
    app.apply(Act::Open("Same.md".into(), false), &ctx);
    app.apply(Act::Cmd(Command::GitChanges(None)), &ctx);
    assert!(
        app.tab() != diff("Same.md")
            && app
                .error
                .as_ref()
                .is_some_and(|e| e.0.contains("no changes")),
        "{:?}",
        app.error
    );
    app.apply(Act::Open("Welcome.md".into(), false), &ctx);
    app.apply(Act::Cmd(Command::GitChanges(None)), &ctx);
    assert_eq!(app.tab(), diff("Welcome.md"));
    assert_eq!(
        notes_core::workspace::tab_title(&app.tab()),
        "Welcome.md (changes)"
    );
    assert!(
        draw(&mut app, true)
            .iter()
            .any(|(t, _)| t == "Reading the changes…")
    );

    // one column: the line that was and the line that is under each other
    let texts = draw(&mut app, false);
    let at = |texts: &[(String, Color32)], text: &str| {
        texts
            .iter()
            .position(|(t, _)| t == text)
            .unwrap_or_else(|| panic!("{text} is not drawn: {texts:?}"))
    };
    let order = [
        "@@ -3,7 +3,7 @@ line 2",
        "line 5",
        "-",
        "line 6",
        "+",
        "line six",
        "line 7",
    ]
    .map(|text| at(&texts, text));
    assert!(order.is_sorted(), "{texts:?}");
    let colour = |texts: &[(String, Color32)], text: &str| texts[at(texts, text)].1;
    assert_eq!(
        (
            colour(&texts, "line 6"),
            colour(&texts, "line six"),
            colour(&texts, "line 5")
        ),
        (p.deleted, p.added, p.text)
    );
    let Tab::Diff { rel, .. } = app.tab() else {
        unreachable!()
    };
    let behind = filled(|ui| app.diff_view(ui, &rel, None, &p, &mut vec![]));
    assert!(
        behind.contains(&p.tint(p.deleted)) && behind.contains(&p.tint(p.added)),
        "{behind:?}"
    );

    // side by side, kept in the settings: what was beside what is, without the signs
    let mut acts = vec![];
    assert!(click_label(&ctx, "Side by side", |ui| app
        .diff_view(ui, &rel, None, &p, &mut acts)));
    assert!(matches!(
        &acts[..],
        [Act::Cmd(Command::SetPref(
            notes_core::settings::Pref::DiffSplit(true)
        ))]
    ));
    acts.drain(..).for_each(|act| app.apply(act, &ctx));
    assert!(
        app.core.stored.diff_split && app.core.stored.to_json().contains("\"diff_split\": true")
    );
    let texts = draw(&mut app, false);
    assert!(
        texts.iter().any(|(t, _)| t == "One column")
            && !texts.iter().any(|(t, _)| t == "+" || t == "-"),
        "{texts:?}"
    );
    assert_eq!(
        (colour(&texts, "line 6"), colour(&texts, "line six")),
        (p.deleted, p.added)
    );
    assert_eq!(
        texts.iter().filter(|(t, _)| t == "line 5").count(),
        2,
        "a line that did not change is on both sides"
    );
    app.apply(
        Act::Cmd(Command::SetPref(notes_core::settings::Pref::DiffSplit(
            false,
        ))),
        &ctx,
    );

    // the file changes: read again, with what was read in sight meanwhile
    fs::write(
        vault.0.join("Welcome.md"),
        lines(&[(6, "line six"), (7, "line seven")]),
    )
    .unwrap();
    reread(&mut app, &woken);
    let texts = draw(&mut app, true);
    assert!(
        texts.iter().any(|(t, _)| t == "line six") && !texts.iter().any(|(t, _)| t == "line seven"),
        "{texts:?}"
    );
    assert!(draw(&mut app, false).iter().any(|(t, _)| t == "line seven"));

    // "Open file" leads to the file; the tab follows a rename and stays when the file is trashed
    let mut acts = vec![];
    assert!(click_label(&ctx, "Open file", |ui| app
        .diff_view(ui, &rel, None, &p, &mut acts)));
    assert!(matches!(&acts[..], [Act::Open(of, false)] if *of == rel));
    app.command(
        Command::Rename {
            rel: "Welcome.md".into(),
            name: "Hello".into(),
        },
        &ctx,
    );
    assert_eq!(app.tab(), diff("Hello.md"));
    app.command(Command::Trash("Hello.md".into()), &ctx);
    assert_eq!(app.tab(), diff("Hello.md"));

    // what was read is let go with its tab: under the old name once the tab asked under the new
    draw(&mut app, true);
    app.release_diffs(&ctx);
    assert!(
        app.core.git_diff(Path::new("Welcome.md"), None).is_none(),
        "no tab shows it under that name any more"
    );
    assert!(app.core.git_diff(Path::new("Hello.md"), None).is_some());
    app.command(Command::CloseTab(None), &ctx);
    app.release_diffs(&ctx);
    assert!(!app.core.git_diffs_over(0));

    drop(app);
}

/// Side by side, each side keeps its half of the tab however long a line is; and a diff tab
/// says what there is to say, each thing for what it is: a file without lines what became
/// of it, a line that ends its file without a line end that, what cannot be read why (and
/// not that it is being read), and a vault that is in no repository any more that, not what
/// was read before. The palette lists what the tab's buttons do while it is shown.
#[test]
fn a_diff_tab_keeps_its_halves_and_says_what_there_is_to_say() {
    let root = notes_core::test_hooks::TestDir::named("nv-review-git-diff-says");
    let vault = Vault(root.join("V"));
    fs::create_dir_all(&vault.0).unwrap();
    let long = "a very long line\twith a tab and wide signs 漢字 ".repeat(60);
    fs::write(
        vault.0.join("Welcome.md"),
        format!("short was\n{long}was\nend"),
    )
    .unwrap();
    init(&vault.0);
    commit(&vault.0);
    fs::write(
        vault.0.join("Welcome.md"),
        format!("short is\n{long}is\nend\n"),
    )
    .unwrap();
    fs::write(vault.0.join("Empty.md"), "").unwrap();
    let (mut app, woken) = read(&vault.0);
    let (p, ctx) = (pal(true), egui::Context::default());
    // the tab of these changes as it is drawn, when they are read: its texts, and where each begins
    let shown = |app: &mut App, rel: &str, rev: Option<&str>| {
        app.apply(
            Act::Cmd(Command::Show {
                tab: Tab::Diff {
                    rel: rel.into(),
                    rev: rev.map(str::to_string),
                },
                new_tab: false,
            }),
            &ctx,
        );
        let mut acts = vec![];
        painted(|ui| app.diff_view(ui, Path::new(rel), rev, &p, &mut acts));
        if !acts.is_empty() {
            acts.drain(..).for_each(|act| app.apply(act, &ctx));
            settle(app, &woken);
        }
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 700.0))),
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| {
            app.diff_view(ui, Path::new(rel), rev, &p, &mut vec![])
        });
        out.textures_delta.clear();
        let text = |s: &egui::epaint::ClippedShape| {
            if let egui::Shape::Text(t) = &s.shape {
                Some((t.galley.text().to_string(), t.pos.x))
            } else {
                None
            }
        };
        out.shapes.iter().filter_map(text).collect::<Vec<_>>()
    };

    assert!(
        notes_core::command::git(&app.core).is_empty(),
        "no diff tab is shown"
    );
    app.apply(
        Act::Cmd(Command::SetPref(notes_core::settings::Pref::DiffSplit(
            true,
        ))),
        &ctx,
    );
    let texts = shown(&mut app, "Welcome.md", None);
    assert_eq!(
        notes_core::command::git(&app.core)
            .into_iter()
            .map(|(name, _)| name)
            .collect::<Vec<_>>(),
        [
            "Git: Open the file of these changes",
            "Git: Toggle changes side by side"
        ]
    );
    let at = |text: &str| {
        texts
            .iter()
            .find(|(t, _)| t == text)
            .map(|(_, x)| *x)
            .unwrap_or_else(|| {
                panic!(
                    "{text} is not drawn: {:?}",
                    texts
                        .iter()
                        .map(|(t, _)| t.chars().take(30).collect::<String>())
                        .collect::<Vec<_>>()
                )
            })
    };
    // what was is in the left half and what is in the right, the long line as the short one
    assert!(
        at("short was") < 500.0 && at("short is") > 500.0,
        "{} {}",
        at("short was"),
        at("short is")
    );
    assert!(at(&format!("{long}was")) < 500.0 && at(&format!("{long}is")) > 500.0);
    // (the file ended without a line end, and has one now: said on the left)
    assert!(at("No newline at end of file") < 500.0);
    app.apply(
        Act::Cmd(Command::SetPref(notes_core::settings::Pref::DiffSplit(
            false,
        ))),
        &ctx,
    );

    let said = |texts: Vec<(String, f32)>| texts.into_iter().map(|(t, _)| t).collect::<Vec<_>>();
    let texts = said(shown(&mut app, "Empty.md", None));
    assert!(
        texts.contains(&"A new file, and empty.".to_string())
            && !texts.contains(&"No changes.".to_string()),
        "{texts:?}"
    );
    // a commit there is none of: why, and not that it is being read
    let texts = said(shown(
        &mut app,
        "Welcome.md",
        Some("0123456789012345678901234567890123456789"),
    ));
    let Some(notes_core::git::Problem::Other(why)) = app
        .core
        .git_diff(
            Path::new("Welcome.md"),
            Some("0123456789012345678901234567890123456789"),
        )
        .and_then(|held| held.problem.clone())
    else {
        panic!("{texts:?}")
    };
    assert!(
        texts.contains(&why) && !texts.contains(&"Reading the changes…".to_string()),
        "{texts:?}"
    );

    // the repository is gone: that is said, and nothing of what was read
    assert!(said(shown(&mut app, "Welcome.md", None)).contains(&"short is".to_string()));
    fs::remove_dir_all(vault.0.join(".git")).unwrap();
    reread(&mut app, &woken);
    assert_eq!(
        said(shown(&mut app, "Welcome.md", None)),
        ["This vault is not a git repository."]
    );
    drop(app);
}

/// The changes of a canvas that has an edit which is not saved yet are shown when they are
/// asked for from the palette: the edit is saved first, and is among them, also where the
/// canvas was as committed before.
#[test]
fn the_changes_of_a_canvas_with_a_pending_edit_are_shown() {
    let root = notes_core::test_hooks::TestDir::named("nv-review-git-canvas");
    let vault = Vault(root.join("V"));
    fs::create_dir_all(&vault.0).unwrap();
    let rel = Path::new("Board.canvas");
    fs::write(vault.0.join(rel), r#"{"nodes":[],"edges":[]}"#).unwrap();
    fs::write(vault.0.join("Welcome.md"), "w\n").unwrap();
    init(&vault.0);
    commit(&vault.0);
    let (mut app, woken) = read(&vault.0);
    let (p, ctx) = (pal(true), egui::Context::default());
    app.open(rel.into(), false);
    let view = app.canvases.get_mut(rel).unwrap();
    let mut node = canvas::Node::new("text", Vec2::ZERO, Vec2::splat(50.0));
    node.text = Some("a card that is not saved".into());
    view.doc.nodes.push(node);
    view.dirty = true;
    assert!(
        app.core
            .git_changes()
            .is_some_and(|c| c.kind(rel).is_none()),
        "git knows of no change of it"
    );

    app.apply(Act::Cmd(Command::GitChanges(None)), &ctx);
    assert_eq!(
        app.tab(),
        Tab::Diff {
            rel: rel.into(),
            rev: None
        },
        "{:?}",
        app.error
    );
    assert!(
        fs::read_to_string(vault.0.join(rel))
            .unwrap()
            .contains("a card that is not saved"),
        "saved before it is compared"
    );
    let mut acts = vec![];
    painted(|ui| app.diff_view(ui, rel, None, &p, &mut acts));
    acts.drain(..).for_each(|act| app.apply(act, &ctx));
    settle(&mut app, &woken);
    let texts = painted(|ui| app.diff_view(ui, rel, None, &p, &mut vec![]));
    assert!(
        texts
            .iter()
            .any(|(t, colour)| t.contains("a card that is not saved") && *colour == p.added),
        "{texts:?}"
    );
    drop(app);
}

/// The changes of a note typed into a moment ago are shown also while links a rename rewrote
/// wait to be written: what is typed is known as a change before anything is saved.
#[test]
fn the_changes_of_a_typed_note_are_shown_while_links_wait() {
    let root = notes_core::test_hooks::TestDir::named("nv-review-git-relinks");
    let vault = Vault(root.join("V"));
    fs::create_dir_all(&vault.0).unwrap();
    fs::write(vault.0.join("Hub.md"), "hub\n").unwrap();
    fs::write(vault.0.join("Ref.md"), "[[Hub]]\n").unwrap();
    fs::write(vault.0.join("Same.md"), "same\n").unwrap();
    init(&vault.0);
    commit(&vault.0);
    let (mut app, woken) = read(&vault.0);
    let ctx = egui::Context::default();
    app.rename("Hub.md".into(), "Center".into());
    // (not due in any frame here: only what reads the disk writes them)
    let later = Instant::now() + Duration::from_secs(3600);
    app.core
        .vault
        .dirty_mut()
        .values_mut()
        .for_each(|t| *t = later);
    settle(&mut app, &woken);
    assert_eq!(app.core.vault.relinks_waiting(), 1);
    app.apply(Act::Open("Same.md".into(), false), &ctx);
    app.core
        .vault
        .set_text(Path::new("Same.md"), "typed\n".into());
    app.apply(Act::Cmd(Command::GitChanges(None)), &ctx);
    assert_eq!(
        app.tab(),
        Tab::Diff {
            rel: "Same.md".into(),
            rev: None
        },
        "{:?}",
        app.error
    );
    assert_eq!(
        fs::read_to_string(vault.0.join("Same.md")).unwrap(),
        "typed\n"
    );
    assert_eq!(
        fs::read_to_string(vault.0.join("Ref.md")).unwrap(),
        "[[Center]]\n"
    );
    drop(app);
}

/// A diff tab in sight is read again once the repository changed, but not while links a
/// rename rewrote are being written: that would write all of them in one frame. Once they
/// are written, it is read again.
#[test]
fn a_diff_tab_waits_for_the_links_being_written() {
    let root = notes_core::test_hooks::TestDir::named("nv-review-git-diff-relinks");
    let vault = Vault(root.join("V"));
    fs::create_dir_all(&vault.0).unwrap();
    fs::write(vault.0.join("Hub.md"), "hub\n").unwrap();
    fs::write(vault.0.join("Same.md"), "same\n").unwrap();
    for i in 0..10 {
        fs::write(vault.0.join(format!("R{i}.md")), "[[Hub]]\n").unwrap();
    }
    init(&vault.0);
    commit(&vault.0);
    fs::write(vault.0.join("Same.md"), "changed\n").unwrap();
    let (mut app, woken) = read(&vault.0);
    let (p, ctx) = (pal(true), egui::Context::default());
    app.apply(Act::Cmd(Command::GitChanges(Some("Same.md".into()))), &ctx);
    // the tab drawn, and what it asks for done
    let draw = |app: &mut App| {
        let mut acts = vec![];
        painted(|ui| app.diff_view(ui, Path::new("Same.md"), None, &p, &mut acts));
        let before = app.core.vault.relinks_waiting();
        let asked = !acts.is_empty();
        for act in acts {
            app.apply(act, &ctx);
        }
        assert_eq!(
            app.core.vault.relinks_waiting(),
            before,
            "reading the diff again wrote the links"
        );
        asked
    };
    assert!(draw(&mut app));
    settle(&mut app, &woken);
    assert!(!draw(&mut app), "read");
    notes_core::test_hooks::RELINKS_PER_TICK.set(Some(1));
    app.rename("Hub.md".into(), "Center".into());
    frame(&mut app);
    // the repository changed (a link was written): read again, the tab's diff is stale
    reread(&mut app, &woken);
    assert!(app.core.vault.relinks_waiting() > 0);
    assert!(!draw(&mut app), "not read again while links wait");
    while app.core.vault.relinks_waiting() > 0 {
        let before = app.core.vault.relinks_waiting();
        frame(&mut app);
        assert_eq!(app.core.vault.relinks_waiting(), before - 1);
        if app.core.vault.relinks_waiting() > 0 {
            assert!(!draw(&mut app), "not read again while links wait");
        }
    }
    notes_core::test_hooks::RELINKS_PER_TICK.set(Some(4));
    assert!(draw(&mut app), "read again once they are written");
    settle(&mut app, &woken);
    drop(app);
}

/// A diff tab follows its file when the file is renamed: the frontend tells git which diff
/// tabs are open (`GitDiffKeep`) and draws the tab, which writes none of the links the rename
/// rewrote; the frames write them, one each here (the budget).
#[test]
fn a_diff_tab_that_follows_a_rename_leaves_the_links_to_the_frames() {
    let root = notes_core::test_hooks::TestDir::named("nv-review-git-diff-follows");
    let vault = Vault(root.join("V"));
    fs::create_dir_all(&vault.0).unwrap();
    fs::write(vault.0.join("Same.md"), "same\n").unwrap();
    for i in 0..10 {
        fs::write(vault.0.join(format!("R{i}.md")), "[[Same]]\n").unwrap();
    }
    init(&vault.0);
    commit(&vault.0);
    fs::write(vault.0.join("Same.md"), "changed\n").unwrap();
    let (mut app, woken) = read(&vault.0);
    let (p, ctx) = (pal(true), egui::Context::default());
    app.apply(Act::Cmd(Command::GitChanges(Some("Same.md".into()))), &ctx);
    app.release_diffs(&ctx);
    settle(&mut app, &woken);
    notes_core::test_hooks::RELINKS_PER_TICK.set(Some(1));
    app.rename("Same.md".into(), "Other".into());
    assert_eq!(
        app.tab(),
        Tab::Diff {
            rel: "Other.md".into(),
            rev: None
        }
    );
    assert_eq!(app.core.vault.relinks_waiting(), 10);
    app.release_diffs(&ctx);
    let mut acts = vec![];
    painted(|ui| app.diff_view(ui, Path::new("Other.md"), None, &p, &mut acts));
    for act in acts {
        app.apply(act, &ctx);
    }
    assert_eq!(
        app.core.vault.relinks_waiting(),
        10,
        "the diff tab wrote the links"
    );
    while app.core.vault.relinks_waiting() > 0 {
        let before = app.core.vault.relinks_waiting();
        frame(&mut app);
        assert_eq!(app.core.vault.relinks_waiting(), before - 1);
    }
    notes_core::test_hooks::RELINKS_PER_TICK.set(Some(4));
    settle(&mut app, &woken);
    drop(app);
}

/// A commit is made from the git panel: its message is typed into the field, which keeps it
/// whatever is read of the repository and whatever the sidebar shows; the button is for
/// when there is a message and something to commit, and not twice while a commit is made.
/// Where git does not know who commits, the panel asks, and goes on. Afterwards the field
/// is empty and the panel says what was committed. A vault in no repository is made one
/// from the panel, and a repository without a remote is given one. All of it is in the
/// palette, and what cannot be done is told as an error.
#[test]
fn a_commit_is_made_from_the_git_panel() {
    use notes_core::git::Doing;
    let root = notes_core::test_hooks::TestDir::named("nv-review-git-commit");
    let (vault, plain) = (Vault(root.join("V")), root.join("Plain"));
    fs::create_dir_all(&vault.0).unwrap();
    fs::write(vault.0.join("Welcome.md"), "w\n").unwrap();
    init(&vault.0);
    let (mut app, woken) = read(&vault.0);
    let (p, ctx) = (pal(true), egui::Context::default());
    let texts = |app: &mut App| {
        painted(|ui| app.git_view(ui, &p, &mut vec![]))
            .into_iter()
            .map(|(t, _)| t)
            .collect::<Vec<_>>()
    };
    // a click on the button `label` of the panel: what it asks for
    let click = |app: &mut App, label: &str| {
        let mut acts = vec![];
        click_label(&ctx, label, |ui| app.git_view(ui, &p, &mut acts));
        acts
    };
    // the worker did what was asked of it: the frame after that
    let done = |app: &mut App| settle(app, &woken);
    for name in [
        "Git: Commit…",
        "Git: Set remote…",
        "Git: Initialise repository",
    ] {
        assert!(
            commands().iter().any(|(n, _, _)| *n == name),
            "{name} is not in the palette"
        );
    }

    // no message: nothing to press
    assert!(texts(&mut app).contains(&"Commit".to_string()));
    assert!(
        click(&mut app, "Commit").is_empty(),
        "a commit needs a message"
    );
    app.apply(Act::GitAsk(false), &ctx);
    assert!(app.right && app.right_view == RightView::Git);
    app.git_ui.message = "The first commit".into();
    // what is typed stays: the repository is read again, the sidebar shows something else
    reread(&mut app, &woken);
    app.apply(Act::RightView(RightView::Tags), &ctx);
    app.apply(Act::RightView(RightView::Git), &ctx);
    assert!(texts(&mut app).contains(&"The first commit".to_string()));

    let acts = click(&mut app, "Commit");
    assert!(
        matches!(&acts[..], [Act::Cmd(Command::GitCommit { message })] if message == "The first commit"),
        "pressed once"
    );
    acts.into_iter().for_each(|act| app.apply(act, &ctx));
    // while it is made, there is nothing to press
    assert_eq!(app.core.git_doing(), Some(Doing::Commit));
    assert!(
        texts(&mut app).contains(&"Committing…".to_string())
            && click(&mut app, "Committing…").is_empty()
    );
    done(&mut app);
    // git does not know who commits: asked for here, and the message is kept
    let shown = texts(&mut app);
    assert!(
        shown.contains(&"Save and commit".to_string())
            && shown.contains(&"The first commit".to_string())
            && app.git_ui.who.is_some(),
        "{shown:?}"
    );
    assert!(
        click(&mut app, "Save and commit").is_empty(),
        "a name and an address first"
    );
    app.git_ui.who = Some(("Ann".into(), "ann@example.invalid".into()));
    let acts = click(&mut app, "Save and commit");
    assert!(
        matches!(&acts[..], [Act::Cmd(Command::GitIdentity { name, email })] if name == "Ann" && email == "ann@example.invalid")
    );
    acts.into_iter().for_each(|act| app.apply(act, &ctx));
    done(&mut app); // (written down)
    done(&mut app); // (committed)
    done(&mut app); // (and the repository read again)
    let shown = texts(&mut app);
    let committed = shown
        .iter()
        .find(|t| t.starts_with("Committed "))
        .unwrap_or_else(|| panic!("{shown:?}"));
    assert!(
        committed.len() > "Committed .".len()
            && app.git_ui.message.is_empty()
            && app.git_ui.who.is_none()
    );
    assert!(
        shown.contains(&"No changes since the last commit.".to_string())
            && !shown.contains(&"The first commit".to_string()),
        "{shown:?}"
    );

    // what is typed while a commit is made is for the next one: it stays
    fs::write(vault.0.join("Welcome.md"), "changed\n").unwrap();
    reread(&mut app, &woken);
    app.git_ui.message = "The second commit".into();
    click(&mut app, "Commit")
        .into_iter()
        .for_each(|act| app.apply(act, &ctx));
    app.git_ui.message = "Typed meanwhile".into();
    done(&mut app);
    done(&mut app);
    let shown = texts(&mut app);
    assert!(
        shown.iter().any(|t| t.starts_with("Committed "))
            && app.git_ui.message == "Typed meanwhile",
        "{shown:?}"
    );
    app.git_ui.message.clear();

    // nothing to commit: told as an error, and the message stays
    app.git_ui.message = "Nothing".into();
    app.apply(
        Act::Cmd(Command::GitCommit {
            message: "Nothing".into(),
        }),
        &ctx,
    );
    done(&mut app);
    assert!(
        app.git_ui
            .problem_due
            .take()
            .is_some_and(|(title, detail)| title == "The commit was not made."
                && detail.contains("nothing to commit")),
        "{:?}",
        app.error
    );
    assert!(texts(&mut app).contains(&"Nothing".to_string()));

    // no remote: its address is typed here
    assert!(texts(&mut app).contains(&"No remote is set.".to_string()));
    app.apply(Act::GitAsk(true), &ctx);
    assert!(click(&mut app, "Set remote").is_empty(), "an address first");
    app.git_ui.remote = Some("https://example.invalid/notes.git".into());
    let acts = click(&mut app, "Set remote");
    assert!(
        matches!(&acts[..], [Act::Cmd(Command::GitSetRemote { url })] if url == "https://example.invalid/notes.git")
    );
    acts.into_iter().for_each(|act| app.apply(act, &ctx));
    done(&mut app);
    done(&mut app);
    let shown = texts(&mut app);
    assert!(
        shown.contains(&"The remote is set.".to_string())
            && !shown.contains(&"No remote is set.".to_string())
            && app.git_ui.remote.is_none(),
        "{shown:?}"
    );
    drop(app);

    // a vault in no repository is made one from the panel
    fs::create_dir_all(&plain).unwrap();
    fs::write(plain.join("Note.md"), "n\n").unwrap();
    let (mut app, woken) = read(&plain);
    let acts = click(&mut app, "Initialise repository");
    assert!(matches!(&acts[..], [Act::Cmd(Command::GitInit)]));
    acts.into_iter().for_each(|act| app.apply(act, &ctx));
    settle(&mut app, &woken);
    let shown = texts(&mut app);
    assert!(
        shown.contains(&"main".to_string())
            && shown.contains(&"Note.md".to_string())
            && shown.contains(&"The vault is a git repository now.".to_string()),
        "{shown:?}"
    );
    drop(app);
}

/// A commit is not made while a cell of a base is being typed into: what is typed there is
/// no change of a file yet, and would be left out unseen.
#[test]
fn a_commit_waits_for_a_cell_that_is_being_typed() {
    let root = notes_core::test_hooks::TestDir::named("nv-review-git-base");
    let vault = Vault(root.join("V"));
    fs::create_dir_all(&vault.0).unwrap();
    let rel = Path::new("List.base");
    fs::write(
        vault.0.join(rel),
        "views:\n  - type: table\n    name: All\n    order: [file.name, status]\n",
    )
    .unwrap();
    fs::write(vault.0.join("Welcome.md"), "---\nstatus: open\n---\nw\n").unwrap();
    init(&vault.0);
    let (mut app, woken) = read(&vault.0);
    let ctx = egui::Context::default();
    app.open(rel.into(), false);
    app.bases
        .get_mut(rel)
        .expect("the base that is open")
        .1
        .edit = Some(("Welcome.md".into(), "status".into(), "done".into()));
    app.apply(
        Act::Cmd(Command::GitCommit {
            message: "with a cell half typed".into(),
        }),
        &ctx,
    );
    assert!(
        app.error
            .as_ref()
            .is_some_and(|e| e.0.contains("Finish what you are typing in “List.base”")),
        "{:?}",
        app.error
    );
    assert!(app.core.git_doing().is_none(), "nothing was asked of git");
    // settled: the commit is asked for (and waits for who makes it, in a repository that is told none)
    app.bases.get_mut(rel).unwrap().1.edit = None;
    app.apply(
        Act::Cmd(Command::GitCommit {
            message: "settled".into(),
        }),
        &ctx,
    );
    assert_eq!(app.core.git_doing(), Some(notes_core::git::Doing::Commit));
    settle(&mut app, &woken);
    assert!(matches!(
        app.core.git_outcome(),
        Some((_, notes_core::git::Outcome::NeedsIdentity { .. }))
    ));
    drop(app);
}

/// A merge is begun from the palette and settled from the git panel. Where it stops at a
/// conflict, the panel says so and lists the file in conflict at its top, with "Mark
/// resolved" on its row (not taken while the file holds git's marks); the commit button
/// concludes the merge once nothing is in conflict, and "Abort merge" asks first, saying
/// what is lost. The note that is shown holds what the merge wrote, and after the merge is
/// given up what the last commit has, in its tab.
#[test]
fn a_merge_is_settled_from_the_git_panel() {
    use notes_git::test_hooks::{known, upstream_with};
    let root = notes_core::test_hooks::TestDir::named("nv-review-git-merge");
    let vault = Vault(root.join("V"));
    fs::create_dir_all(&vault.0).unwrap();
    fs::write(vault.0.join("Welcome.md"), "w\n").unwrap();
    init(&vault.0);
    known(&vault.0);
    commit(&vault.0);
    upstream_with(&vault.0, "Welcome.md", "theirs\n");
    fs::write(vault.0.join("Welcome.md"), "ours\n").unwrap();
    commit(&vault.0);
    let (mut app, woken) = read(&vault.0);
    let (p, ctx) = (pal(true), egui::Context::default());
    let texts = |app: &mut App| {
        painted(|ui| app.git_view(ui, &p, &mut vec![]))
            .into_iter()
            .map(|(t, _)| t)
            .collect::<Vec<_>>()
    };
    let click = |app: &mut App, label: &str| {
        let mut acts = vec![];
        click_label(&ctx, label, |ui| app.git_view(ui, &p, &mut acts));
        acts
    };
    // a click in the question that is asked before a merge is given up
    let answer = |app: &mut App, label: &str| {
        let mut acts = vec![];
        assert!(
            click_label(&ctx, label, |ui| app.abort_merge_ui(ui.ctx(), &mut acts)),
            "“{label}” is not asked"
        );
        acts
    };
    // the worker did what was asked, and the repository is read again
    let done = |app: &mut App| settle(app, &woken);
    let note = |app: &App| {
        app.core
            .vault
            .note(Path::new("Welcome.md"))
            .map(|note| note.text.clone())
            .unwrap_or_default()
    };
    for name in [
        "Git: Merge upstream",
        "Git: Mark file resolved",
        "Git: Mark file resolved (keep conflict markers)",
        "Git: Abort merge",
    ] {
        assert!(
            commands().iter().any(|(n, _, _)| *n == name),
            "{name} is not in the palette"
        );
    }
    app.apply(
        Act::Cmd(Command::Open {
            rel: "Welcome.md".into(),
            new_tab: false,
        }),
        &ctx,
    );
    app.apply(Act::RightView(RightView::Git), &ctx);
    assert!(
        !texts(&mut app)
            .iter()
            .any(|t| t == "Abort merge" || t == "Mark resolved")
    );

    app.apply(Act::Cmd(Command::GitMerge), &ctx);
    assert_eq!(app.core.git_doing(), Some(notes_core::git::Doing::Merge));
    done(&mut app);
    let shown = texts(&mut app);
    for text in [
        "A merge is in progress.",
        "Conflicts",
        "Mark resolved",
        "Conclude merge",
        "Abort merge",
    ] {
        assert!(shown.iter().any(|t| t == text), "{text}: {shown:?}");
    }
    assert!(
        shown
            .iter()
            .any(|t| t.starts_with("The merge stopped: 1 files conflict")),
        "{shown:?}"
    );
    assert!(
        note(&app).contains("<<<<<<<") && app.tab() == Tab::Note("Welcome.md".into()),
        "the note shown holds both sides: {}",
        note(&app)
    );
    assert!(
        click(&mut app, "Conclude merge").is_empty(),
        "not with a conflict left"
    );

    // given up: asked first, and nothing is done where the answer is no
    assert!(click(&mut app, "Abort merge").is_empty() && app.git_ui.abort);
    assert!(answer(&mut app, "Cancel").is_empty() && !app.git_ui.abort);
    app.apply(Act::GitAbortAsk, &ctx);
    assert!(app.git_ui.abort, "asked from the palette as well");
    let acts = answer(&mut app, "Abort merge");
    assert!(
        matches!(&acts[..], [Act::Cmd(Command::GitAbortMerge { expect: Some(expect) })] if expect.merge.is_some())
            && !app.git_ui.abort
    );
    acts.into_iter().for_each(|act| app.apply(act, &ctx));
    done(&mut app);
    let shown = texts(&mut app);
    assert!(
        shown.iter().any(|t| t == "The merge was aborted.")
            && !shown
                .iter()
                .any(|t| t == "Abort merge" || t == "A merge is in progress."),
        "{shown:?}"
    );
    assert_eq!(
        (
            fs::read_to_string(vault.0.join("Welcome.md"))
                .unwrap()
                .as_str(),
            note(&app).as_str(),
            app.tab()
        ),
        ("ours\n", "ours\n", Tab::Note("Welcome.md".into()))
    );
    // (no merge that is known of: said, and git is asked nothing — one that another
    // program began since the repository was read is not given up without the question)
    app.apply(Act::GitAbortAsk, &ctx);
    assert!(
        !app.git_ui.abort
            && app.core.git_doing().is_none()
            && app
                .error
                .take()
                .is_some_and(|e| e.0.contains("No merge is in progress"))
    );

    // merged again, and settled: not while the file holds the marks of both sides
    app.apply(Act::Cmd(Command::GitMerge), &ctx);
    done(&mut app);
    let acts = click(&mut app, "Mark resolved");
    assert!(
        matches!(&acts[..], [Act::Cmd(Command::GitResolve { rel: Some(rel), anyway: false })] if rel == Path::new("Welcome.md")),
        "and the file's changes are not opened"
    );
    acts.into_iter().for_each(|act| app.apply(act, &ctx));
    settle(&mut app, &woken);
    assert!(
        app.git_ui
            .problem_due
            .take()
            .is_some_and(|(_, detail)| detail.contains("conflict markers"))
    );
    // what is typed into the note settles it, saved first
    app.apply(
        Act::Cmd(Command::SetText {
            rel: "Welcome.md".into(),
            text: "ours and theirs\n".into(),
        }),
        &ctx,
    );
    click(&mut app, "Mark resolved")
        .into_iter()
        .for_each(|act| app.apply(act, &ctx));
    done(&mut app);
    let shown = texts(&mut app);
    assert!(
        shown.iter().any(|t| t.contains("is marked as resolved"))
            && !shown
                .iter()
                .any(|t| t == "Mark resolved" || t == "Conflicts"),
        "{shown:?}"
    );
    assert_eq!(
        fs::read_to_string(vault.0.join("Welcome.md")).unwrap(),
        "ours and theirs\n"
    );

    // concluded by the commit, with git's message where none is typed
    let acts = click(&mut app, "Conclude merge");
    assert!(matches!(&acts[..], [Act::Cmd(Command::GitCommit { message })] if message.is_empty()));
    acts.into_iter().for_each(|act| app.apply(act, &ctx));
    done(&mut app);
    let shown = texts(&mut app);
    assert!(
        shown.iter().any(|t| t.starts_with("Committed "))
            && shown.iter().any(|t| t == "Commit")
            && !shown.iter().any(|t| t == "A merge is in progress."),
        "{shown:?}"
    );
    assert!(
        !vault.0.join(".git/MERGE_HEAD").exists() && app.error.is_none(),
        "{:?}",
        app.error
    );
    drop(app);
}

/// A merge that needs a commit, where git does not know who commits: the panel asks, and
/// its button says that the merge goes on.
#[test]
fn a_merge_that_waits_for_who_makes_it_says_so() {
    use notes_git::test_hooks::upstream_with;
    let root = notes_core::test_hooks::TestDir::named("nv-review-git-merge-who");
    let vault = Vault(root.join("V"));
    fs::create_dir_all(&vault.0).unwrap();
    fs::write(vault.0.join("Welcome.md"), "w\n").unwrap();
    init(&vault.0);
    commit(&vault.0);
    upstream_with(&vault.0, "Theirs.md", "theirs\n");
    fs::write(vault.0.join("Ours.md"), "ours\n").unwrap();
    commit(&vault.0);
    let (mut app, woken) = read(&vault.0);
    let (p, ctx) = (pal(true), egui::Context::default());
    app.apply(Act::Cmd(Command::GitMerge), &ctx);
    settle(&mut app, &woken);
    let shown: Vec<String> = painted(|ui| app.git_view(ui, &p, &mut vec![]))
        .into_iter()
        .map(|(t, _)| t)
        .collect();
    assert!(
        shown.iter().any(|t| t == "Save and merge")
            && !shown.iter().any(|t| t == "Save and commit"),
        "{shown:?}"
    );
    drop(app);
}

/// The remote is fetched from, pulled from and pushed to from the git panel: its buttons
/// say how far the branch is from the one it follows, and are for what can be done. The
/// first push sets up what the branch follows. A push the remote does not take says so,
/// and that a pull comes first. While something is fetched the panel says how far it is,
/// and has a button to give it up. All of it is in the palette.
#[test]
fn the_remote_is_fetched_pulled_and_pushed_from_the_git_panel() {
    use notes_core::git::Outcome;
    use notes_git::test_hooks::{held_at, known, pushed_by_another, remote_at};
    let root = notes_core::test_hooks::TestDir::named("nv-review-git-remote");
    let (vault, bare) = (Vault(root.join("V")), root.join("Remote.git"));
    fs::create_dir_all(&vault.0).unwrap();
    fs::write(vault.0.join("Welcome.md"), "w\n").unwrap();
    init(&vault.0);
    known(&vault.0);
    commit(&vault.0);
    let (mut app, woken) = read(&vault.0);
    let (p, ctx) = (pal(true), egui::Context::default());
    let texts = |app: &mut App| {
        painted(|ui| app.git_view(ui, &p, &mut vec![]))
            .into_iter()
            .map(|(t, _)| t)
            .collect::<Vec<_>>()
    };
    let click = |app: &mut App, label: &str| {
        let mut acts = vec![];
        click_label(&ctx, label, |ui| app.git_view(ui, &p, &mut acts));
        acts
    };
    // frames, each when the app was woken, until `there`
    let until = |app: &mut App, there: &dyn Fn(&App) -> bool| {
        // (a frame first: what was changed since the last may be asked of git only by one)
        if !there(app) {
            frame(app);
        }
        while !there(app) {
            woken.wait();
            frame(app);
        }
    };
    // how far the branch is from the one it follows, once nothing is being done
    let apart = |app: &App| {
        app.core
            .git
            .as_ref()
            .and_then(|git| git.state().repo())
            .and_then(|repo| repo.upstream.as_ref().map(|up| (up.ahead, up.behind)))
            .filter(|_| app.core.git_doing().is_none())
    };
    let refresh = |app: &mut App| {
        let mut git = app.core.git.take().unwrap();
        git.refresh(&app.core);
        app.core.git = Some(git);
    };
    for name in [
        "Git: Fetch",
        "Git: Pull",
        "Git: Push",
        "Git: Cancel",
        "Git: Check for remote changes",
    ] {
        assert!(
            commands().iter().any(|(n, _, _)| *n == name),
            "{name} is not in the palette"
        );
    }
    // no remote: nothing to ask of one
    assert!(!texts(&mut app).iter().any(|t| t == "Fetch" || t == "Push"));
    remote_at(&vault.0, &bare);
    refresh(&mut app);
    until(&mut app, &|app| {
        app.core
            .git
            .as_ref()
            .and_then(|git| git.state().repo())
            .is_some_and(|repo| repo.remote.is_some())
    });
    let shown = texts(&mut app);
    assert!(
        ["Fetch", "Pull", "Push"]
            .iter()
            .all(|name| shown.iter().any(|t| t == name))
            && shown
                .iter()
                .any(|t| t.contains("the first push sets that up")),
        "{shown:?}"
    );

    // the first push
    let acts = click(&mut app, "Push");
    assert!(matches!(&acts[..], [Act::Cmd(Command::GitPush)]));
    acts.into_iter().for_each(|act| app.apply(act, &ctx));
    until(&mut app, &|app| apart(app) == Some((0, 0)));
    let shown = texts(&mut app);
    assert!(
        shown
            .iter()
            .any(|t| t == "Pushed to origin/trunk, which this branch follows from now on.")
            && shown.iter().any(|t| t.starts_with("Nothing to push")),
        "{shown:?}"
    );
    assert!(click(&mut app, "Push").is_empty(), "nothing to push");

    // somebody else pushed: fetched, and the panel says how far the remote is
    pushed_by_another(&bare, "Theirs.md", "theirs\n");
    click(&mut app, "Fetch")
        .into_iter()
        .for_each(|act| app.apply(act, &ctx));
    until(&mut app, &|app| apart(app) == Some((0, 1)));
    let shown = texts(&mut app);
    assert!(
        shown.iter().any(|t| t == "Pull ↓1") && shown.iter().any(|t| t == "Fetched."),
        "{shown:?}"
    );

    // a commit here: the remote does not take the push, and a pull is what comes first
    fs::write(vault.0.join("Ours.md"), "ours\n").unwrap();
    assert!(texts(&mut app).iter().any(|t| t == "Pull ↓1"));
    refresh(&mut app);
    until(&mut app, &|app| {
        app.core
            .git
            .as_ref()
            .and_then(|git| git.state().repo())
            .is_some_and(|repo| !repo.changes.is_empty())
    });
    assert!(
        texts(&mut app)
            .iter()
            .any(|t| t == "Commit your changes before you pull.")
            && click(&mut app, "Pull ↓1").is_empty()
    );
    commit(&vault.0);
    refresh(&mut app);
    until(&mut app, &|app| apart(app) == Some((1, 1)));
    let acts = click(&mut app, "Push ↑1");
    assert!(matches!(&acts[..], [Act::Cmd(Command::GitPush)]));
    acts.into_iter().for_each(|act| app.apply(act, &ctx));
    until(&mut app, &|app| {
        app.core.git_doing().is_none()
            && app
                .core
                .git_outcome()
                .is_some_and(|(_, outcome)| *outcome == Outcome::PushRejected)
    });
    let shown = texts(&mut app);
    assert!(
        shown
            .iter()
            .any(|t| t.starts_with("Not pushed: the remote has commits"))
            && !shown.iter().any(|t| t.starts_with("Pushed to")),
        "{shown:?}"
    );
    // (and in a dialog, which offers to ask the agent about it)
    assert!(
        app.git_ui
            .problem_due
            .take()
            .is_some_and(|(title, detail)| title == "Nothing was pushed."
                && detail.contains("Pull them first"))
    );
    let acts = click(&mut app, "Pull ↓1");
    assert!(matches!(&acts[..], [Act::Cmd(Command::GitPull)]));
    acts.into_iter().for_each(|act| app.apply(act, &ctx));
    until(&mut app, &|app| apart(app) == Some((2, 0)));
    let shown = texts(&mut app);
    assert!(
        shown.iter().any(|t| t.starts_with("Merged: "))
            && !shown.iter().any(|t| t.starts_with("Not pushed"))
            && vault.0.join("Theirs.md").exists(),
        "{shown:?}"
    );

    // the push, held before the remote is spoken to: how far it is, and given up
    let (reached, go) = held_at(&vault.0, "push");
    click(&mut app, "Push ↑2")
        .into_iter()
        .for_each(|act| app.apply(act, &ctx));
    reached.recv().unwrap();
    let shown = texts(&mut app);
    assert!(
        shown.iter().any(|t| t == "Pushing…") && shown.iter().any(|t| t == "Cancel"),
        "{shown:?}"
    );
    assert!(
        click(&mut app, "Fetch").is_empty() && click(&mut app, "Push ↑2").is_empty(),
        "one at a time"
    );
    let acts = click(&mut app, "Cancel");
    assert!(matches!(&acts[..], [Act::Cmd(Command::GitCancel)]));
    acts.into_iter().for_each(|act| app.apply(act, &ctx));
    assert!(texts(&mut app).iter().any(|t| t == "Cancelling…"));
    go.send(()).unwrap();
    until(&mut app, &|app| app.core.git_doing().is_none());
    assert!(texts(&mut app).iter().any(|t| t == "Cancelled."));
    until(&mut app, &|app| apart(app) == Some((2, 0)));
    // and sent
    click(&mut app, "Push ↑2")
        .into_iter()
        .for_each(|act| app.apply(act, &ctx));
    until(&mut app, &|app| apart(app) == Some((0, 0)));
    assert!(
        texts(&mut app)
            .iter()
            .any(|t| t == "Pushed to origin/trunk.")
            && app.error.is_none(),
        "{:?}",
        app.error
    );

    // an address with a token in it, at which nobody answers: what is shown of the
    // repository and of what went wrong has nothing of the token
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    for (n, who) in ["ann", "o'brien", "ann:x@y", "a b"].into_iter().enumerate() {
        notes_git::test_hooks::remote_url(
            &vault.0,
            &format!(
                "https://{who}:s3ntinel-t0ken@127.0.0.1:{port}/notes{n}.git?token=s3ntinel-query#s3ntinel-fragment"
            ),
        );
        refresh(&mut app);
        until(&mut app, &|app| {
            app.core
                .git
                .as_ref()
                .and_then(|git| git.state().repo())
                .is_some_and(|repo| {
                    repo.remote
                        .as_ref()
                        .is_some_and(|remote| remote.contains(&format!("notes{n}")))
                })
        });
        app.git_ui.problem_due = None;
        click(&mut app, "Fetch")
            .into_iter()
            .for_each(|act| app.apply(act, &ctx));
        until(&mut app, &|app| app.core.git_doing().is_none());
        let shown = format!(
            "{:?} {:?} {:?}",
            texts(&mut app),
            app.git_ui.problem_due,
            app.core.git.as_ref().map(|git| git.state().clone())
        );
        assert!(
            app.git_ui
                .problem_due
                .as_ref()
                .is_some_and(|(title, _)| title == "Nothing was fetched.")
                && shown.contains(&format!("https://127.0.0.1:{port}/notes{n}.git"))
                && !shown.contains("s3ntinel"),
            "{who}: {shown}"
        );
    }
    drop(app);
}

/// A repository is cloned from the palette and from the vault manager: a form asks for
/// its address, the name of the folder and where that goes. Cloned, the form and the
/// manager are left for the vault that is open now, a known one. A remote that asks who is
/// there is signed in at over the form, and the clone goes on; what cannot be cloned is
/// said in a dialog over it, and nothing is touched.
#[test]
fn a_repository_is_cloned_from_a_form() {
    use notes_core::git::{Doing, Outcome, Problem};
    use notes_git::test_hooks::{local_address, server};
    const TOKEN: &str = "s3ntinel-t0ken";
    let root = notes_core::test_hooks::TestDir::named("nv-review-git-clone");
    let vault = Vault(root.join("V"));
    fs::create_dir_all(&vault.0).unwrap();
    fs::write(vault.0.join("Welcome.md"), "w\n").unwrap();
    // (what is cloned: a repository of the test's own)
    let source = root.join("Remote").join("notes.git");
    fs::create_dir_all(&source).unwrap();
    fs::write(source.join("Cloned.md"), "# Cloned\n").unwrap();
    init(&source);
    commit(&source);
    let (mut app, woken) = read(&vault.0);
    // (only the test changes a vault, also the one the clone opens)
    DENY_WATCH.set(true);
    let ctx = egui::Context::default();
    let answer = |app: &mut App, label: &str| {
        let mut acts = vec![];
        assert!(
            click_label(&ctx, label, |ui| app.clone_ui(ui.ctx(), &mut acts)),
            "“{label}” is not asked"
        );
        acts
    };
    let until = |app: &mut App, there: &dyn Fn(&App) -> bool| {
        // (a frame first: what was changed since the last may be asked of git only by one)
        if !there(app) {
            frame(app);
        }
        while !there(app) {
            woken.wait();
            frame(app);
        }
    };
    let came = |app: &App, of: &dyn Fn(&Outcome) -> bool| {
        app.core.git_doing().is_none()
            && app
                .core
                .git_outcome()
                .is_some_and(|(_, outcome)| of(outcome))
    };
    assert!(
        commands()
            .iter()
            .any(|(n, _, _)| *n == "Git: Clone repository…"),
        "not in the palette"
    );

    // from the palette: nothing is cloned without an address; with one, into the folder it names
    app.apply(Act::GitCloneAsk, &ctx);
    assert!(app.git_ui.clone.is_some() && app.modal_open());
    assert!(answer(&mut app, "Clone").is_empty(), "an address first");
    let form = app.git_ui.clone.as_mut().unwrap();
    (form.url, form.parent) = (local_address(&source), Some(root.clone()));
    let acts = answer(&mut app, "Clone");
    assert!(
        matches!(&acts[..], [Act::Cmd(Command::GitClone { parent, name, .. })] if *parent == *root && name.is_empty()),
        "the form asks for the clone"
    );
    acts.into_iter().for_each(|act| app.apply(act, &ctx));
    until(&mut app, &|app| {
        came(app, &|outcome| matches!(outcome, Outcome::Cloned { .. }))
    });
    app.git_outcomes();
    let notes = root.join("notes");
    assert!(
        app.core.is_open(&notes)
            && app.core.vaults.contains(&notes)
            && notes.join("Cloned.md").is_file(),
        "{:?} {:?}",
        app.core.vaults,
        app.error
    );
    assert!(app.git_ui.clone.is_none() && !app.modal_open() && app.error.is_none());

    // from the vault manager, of a remote that asks who is there: asked over the form
    let remote = server(Some(("ann", TOKEN)), None, None);
    let host = format!("127.0.0.1:{}", remote.port);
    app.manage = true;
    app.apply(Act::GitCloneAsk, &ctx);
    let form = app.git_ui.clone.as_mut().unwrap();
    (form.url, form.name, form.parent) =
        (remote.url("notes.git"), "Asked".into(), Some(root.clone()));
    answer(&mut app, "Clone")
        .into_iter()
        .for_each(|act| app.apply(act, &ctx));
    until(&mut app, &|app| {
        came(app, &|outcome| {
            matches!(
                outcome,
                Outcome::Failed(Doing::Clone, Problem::NeedsAuth { .. })
            )
        })
    });
    app.git_outcomes();
    assert!(
        app.git_ui
            .sign_in
            .as_ref()
            .is_some_and(|form| form.host == host)
            && app.git_ui.clone.is_some()
            && !root.join("Asked").exists()
    );
    let form = app.git_ui.sign_in.as_mut().unwrap();
    (form.user, form.secret) = ("ann".into(), TOKEN.into());
    let mut acts = vec![];
    assert!(click_label(&ctx, "Sign in", |ui| app.sign_in_ui(ui.ctx(), &mut acts)));
    acts.into_iter().for_each(|act| app.apply(act, &ctx));
    until(&mut app, &|app| {
        came(app, &|outcome| matches!(outcome, Outcome::Cloned { .. }))
    });
    app.git_outcomes();
    assert!(
        app.core.is_open(&root.join("Asked"))
            && !app.manage
            && app.git_ui.clone.is_none()
            && app.error.is_none(),
        "{:?}",
        app.error
    );

    // into a folder that holds something: said over the form, which stays, and nothing is touched
    app.apply(Act::GitCloneAsk, &ctx);
    let form = app.git_ui.clone.as_mut().unwrap();
    (form.url, form.parent) = (local_address(&source), Some(root.clone()));
    answer(&mut app, "Clone")
        .into_iter()
        .for_each(|act| app.apply(act, &ctx));
    until(&mut app, &|app| {
        came(app, &|outcome| {
            matches!(outcome, Outcome::Failed(Doing::Clone, _))
        })
    });
    frame(&mut app);
    app.git_outcomes();
    let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
        app.problem_ui(ui.ctx(), &mut vec![])
    });
    out.textures_delta.clear();
    assert!(
        app.git_ui
            .problem
            .as_ref()
            .is_some_and(|(title, detail)| title == "Nothing was cloned."
                && detail.contains("is not an empty folder")),
        "{:?}",
        app.git_ui.problem
    );
    assert!(
        app.git_ui.clone.is_some()
            && app.core.is_open(&root.join("Asked"))
            && fs::read_to_string(notes.join("Cloned.md")).unwrap() == "# Cloned\n"
    );
    app.git_ui.problem = None;

    // A clone that waits for a sign-in is the one of the form as it was asked: with the
    // form left it is given up — a form opened anew offers no sign-in for it, and who
    // signs in at that host later clones nothing.
    let remote = server(Some(("ann", TOKEN)), None, None);
    let host = format!("127.0.0.1:{}", remote.port);
    let form = app.git_ui.clone.as_mut().unwrap();
    (form.url, form.name) = (remote.url("notes.git"), "Left".into());
    answer(&mut app, "Clone")
        .into_iter()
        .for_each(|act| app.apply(act, &ctx));
    until(&mut app, &|app| {
        came(app, &|outcome| {
            matches!(
                outcome,
                Outcome::Failed(Doing::Clone, Problem::NeedsAuth { .. })
            )
        })
    });
    app.git_outcomes();
    assert!(
        app.git_ui
            .sign_in
            .take()
            .is_some_and(|form| form.host == host),
        "asked, and the question left"
    );
    let mut acts = vec![];
    assert!(
        click_label(&ctx, "Sign in…", |ui| app.clone_ui(ui.ctx(), &mut acts))
            && app.git_ui.sign_in.take().is_some(),
        "the way back, while the form stands"
    );
    let acts = answer(&mut app, "Close");
    assert!(matches!(&acts[..], [Act::Cmd(Command::GitCancel)]) && app.git_ui.clone.is_none());
    acts.into_iter().for_each(|act| app.apply(act, &ctx));
    app.apply(Act::GitCloneAsk, &ctx);
    let form = app.git_ui.clone.as_mut().unwrap();
    (form.url, form.parent) = (remote.url("other.git"), Some(root.clone()));
    assert!(
        !click_label(&ctx, "Sign in…", |ui| app.clone_ui(ui.ctx(), &mut vec![])),
        "no sign-in for a clone of the last form"
    );
    app.apply(
        Act::Cmd(Command::GitSignIn {
            host: Some(host),
            user: "ann".into(),
            secret: notes_core::secrets::Secret::new(TOKEN),
        }),
        &ctx,
    );
    until(&mut app, &|app| {
        came(app, &|outcome| matches!(outcome, Outcome::SignedIn { .. }))
    });
    assert!(
        !root.join("Left").exists()
            && !root.join("other").exists()
            && app.core.is_open(&root.join("Asked"))
    );

    DENY_WATCH.set(false);
    drop(app);
}

/// A remote that asks who is there is answered in a dialog: it names the host and what
/// such a host takes, and its password field shows nothing of what is typed. Left, the
/// failure stands in the panel with the way back; signed in, what failed is done again,
/// and the sign-in is kept in the password store. It is asked for from the palette too,
/// and forgotten from there. Nothing of the password is in anything that is shown.
#[test]
fn a_remote_that_asks_who_is_there_is_signed_in_at() {
    use notes_core::git::{Doing, Outcome};
    use notes_git::test_hooks::{known, remote_url, server, tip};
    const TOKEN: &str = "s3ntinel-t0ken";
    let root = notes_core::test_hooks::TestDir::named("nv-review-git-sign-in");
    let vault = Vault(root.join("V"));
    fs::create_dir_all(&vault.0).unwrap();
    fs::write(vault.0.join("Welcome.md"), "w\n").unwrap();
    init(&vault.0);
    known(&vault.0);
    commit(&vault.0);
    let remote = server(Some(("ann", TOKEN)), Some(&tip(&vault.0)), None);
    remote_url(&vault.0, &remote.url("notes.git"));
    let host = format!("127.0.0.1:{}", remote.port);
    let (mut app, woken) = read(&vault.0);
    let (p, ctx) = (pal(true), egui::Context::default());
    let texts = |app: &mut App| {
        painted(|ui| app.git_view(ui, &p, &mut vec![]))
            .into_iter()
            .map(|(t, _)| t)
            .collect::<Vec<_>>()
    };
    // what the dialog shows (in its second frame: a dialog is laid out in the first)
    let asked = |app: &mut App| {
        let mut shown = vec![];
        for _ in 0..2 {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 700.0))),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| app.sign_in_ui(ui.ctx(), &mut vec![]));
            out.textures_delta.clear();
            shown = out
                .shapes
                .iter()
                .filter_map(|s| {
                    if let egui::Shape::Text(t) = &s.shape {
                        Some(t.galley.text().to_string())
                    } else {
                        None
                    }
                })
                .collect();
        }
        shown
    };
    let answer = |app: &mut App, label: &str| {
        let mut acts = vec![];
        assert!(
            click_label(&ctx, label, |ui| app.sign_in_ui(ui.ctx(), &mut acts)),
            "“{label}” is not asked"
        );
        acts
    };
    let until = |app: &mut App, there: &dyn Fn(&App) -> bool| {
        // (a frame first: what was changed since the last may be asked of git only by one)
        if !there(app) {
            frame(app);
        }
        while !there(app) {
            woken.wait();
            frame(app);
        }
    };
    let came = |app: &App, of: &dyn Fn(&Outcome) -> bool| {
        app.core.git_doing().is_none()
            && app
                .core
                .git_outcome()
                .is_some_and(|(_, outcome)| of(outcome))
    };
    for name in ["Git: Sign in…", "Git: Sign out"] {
        assert!(
            commands().iter().any(|(n, _, _)| *n == name),
            "{name} is not in the palette"
        );
    }

    // a fetch, asked from the palette with the panel out of sight: the remote asks
    app.apply(Act::Cmd(Command::GitFetch), &ctx);
    until(&mut app, &|app| {
        came(app, &|outcome| {
            matches!(outcome, Outcome::Failed(Doing::Fetch, _))
        })
    });
    app.git_outcomes();
    assert!(
        app.git_ui
            .sign_in
            .as_ref()
            .is_some_and(|form| form.host == host)
            && app.error.is_none(),
        "{:?}",
        app.error
    );
    let shown = asked(&mut app);
    assert!(
        shown.contains(&format!("Sign in to {host}"))
            && shown
                .iter()
                .any(|t| t.starts_with("Your user name and password")),
        "{shown:?}"
    );
    assert!(answer(&mut app, "Sign in").is_empty(), "a password first");
    // left: the failure stands in the panel, with the way back
    assert!(answer(&mut app, "Cancel").is_empty() && app.git_ui.sign_in.is_none());
    let shown = texts(&mut app);
    assert!(
        shown.contains(&format!(
            "Nothing was fetched. “{host}” asks you to sign in."
        )),
        "{shown:?}"
    );
    let mut acts = vec![];
    assert!(
        click_label(&ctx, "Sign in…", |ui| app.git_view(ui, &p, &mut acts))
            && acts.is_empty()
            && app.git_ui.sign_in.is_some()
    );

    // typed: the password is not shown; signed in, the fetch is done
    let form = app.git_ui.sign_in.as_mut().unwrap();
    (form.user, form.secret) = ("ann".into(), TOKEN.into());
    let shown = asked(&mut app);
    assert!(
        shown.contains(&"ann".to_string()) && !format!("{shown:?}").contains("s3ntinel"),
        "{shown:?}"
    );
    let acts = answer(&mut app, "Sign in");
    assert!(
        matches!(&acts[..], [Act::Cmd(Command::GitSignIn { host: Some(at), user, .. })] if *at == host && user == "ann")
            && app.git_ui.sign_in.is_none()
    );
    if let [Act::Cmd(command)] = &acts[..] {
        assert!(!format!("{command:?}").contains("s3ntinel"), "{command:?}");
    }
    acts.into_iter().for_each(|act| app.apply(act, &ctx));
    until(&mut app, &|app| {
        came(app, &|outcome| *outcome == Outcome::Fetched)
    });
    let shown = format!(
        "{:?} {:?} {:?} {:?}",
        texts(&mut app),
        asked(&mut app),
        app.error,
        app.core.git.as_ref().map(|git| git.state().clone())
    );
    assert!(
        shown.contains("Fetched.")
            && !shown.contains("s3ntinel")
            && !shown.contains("asks you to sign in"),
        "{shown}"
    );
    assert_eq!(
        notes_core::secrets::store()
            .get(&format!("git:{host}"))
            .unwrap()
            .as_deref(),
        Some("ann\ns3ntinel-t0ken")
    );
    assert_eq!(app.core.git_signins(), [(host.clone(), false)]);

    // from the palette: asked for the remote's host, and forgotten
    app.apply(Act::GitSignInAsk, &ctx);
    assert!(
        app.git_ui
            .sign_in
            .as_ref()
            .is_some_and(|form| form.host == host && form.secret.is_empty())
    );
    // What is typed into the password field goes with the dialog: opened again, nothing of
    // it comes back, also not by undoing in the field (egui keeps a field's steps by name).
    let keys = |app: &mut App, events: Vec<egui::Event>| {
        let input = egui::RawInput {
            focused: true,
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 700.0))),
            events,
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| app.sign_in_ui(ui.ctx(), &mut vec![]));
        out.textures_delta.clear();
    };
    let undo = egui::Event::Key {
        key: egui::Key::Z,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::COMMAND,
    };
    assert!(
        answer(&mut app, "Password or token").is_empty(),
        "the field has the keys"
    );
    keys(&mut app, vec![egui::Event::Text("typed-s3ntinel".into())]);
    assert_eq!(
        app.git_ui.sign_in.as_ref().map(|form| form.secret.as_str()),
        Some("typed-s3ntinel")
    );
    answer(&mut app, "Cancel");
    app.apply(Act::GitSignInAsk, &ctx);
    assert!(answer(&mut app, "Password or token").is_empty());
    for _ in 0..3 {
        keys(&mut app, vec![undo.clone()]);
    }
    assert_eq!(
        app.git_ui.sign_in.as_ref().map(|form| form.secret.as_str()),
        Some(""),
        "nothing to undo to"
    );
    assert!(!format!("{:?}", asked(&mut app)).contains("s3ntinel"));
    answer(&mut app, "Cancel");

    // a remote that asks while the user is at another dialog waits for that to be over
    app.apply(Act::Cmd(Command::GitSignOut { host: None }), &ctx);
    until(&mut app, &|app| {
        came(app, &|outcome| matches!(outcome, Outcome::SignedOut { .. }))
    });
    app.git_outcomes();
    app.confirm_delete = Some("Welcome.md".into());
    app.apply(Act::Cmd(Command::GitFetch), &ctx);
    until(&mut app, &|app| {
        came(app, &|outcome| {
            matches!(outcome, Outcome::Failed(Doing::Fetch, _))
        })
    });
    app.git_outcomes();
    assert!(
        app.git_ui.sign_in.is_none()
            && app.git_ui.sign_in_due.is_some()
            && app.confirm_delete.is_some()
    );
    app.confirm_delete = None;
    app.git_outcomes();
    assert!(
        app.git_ui
            .sign_in
            .as_ref()
            .is_some_and(|form| form.host == host)
            && app.git_ui.sign_in_due.is_none()
    );
    let form = app.git_ui.sign_in.as_mut().unwrap();
    (form.user, form.secret) = ("ann".into(), TOKEN.into());
    answer(&mut app, "Sign in")
        .into_iter()
        .for_each(|act| app.apply(act, &ctx));
    until(&mut app, &|app| {
        came(app, &|outcome| *outcome == Outcome::Fetched)
    });
    // The settings page of git: how a diff tab is laid out, and the remotes a sign-in is
    // kept for — forgotten there by its button.
    let page: Vec<String> = painted(|ui| app.git_settings_ui(ui, &p, &mut vec![]))
        .into_iter()
        .map(|(t, _)| t)
        .collect();
    assert!(
        page.contains(&host)
            && page.contains(&"Stored sign-ins".to_string())
            && !page.contains(&"No sign-in is kept.".to_string()),
        "{page:?}"
    );
    let mut acts = vec![];
    assert!(click_label(&ctx, "Show changes side by side", |ui| app
        .git_settings_ui(ui, &p, &mut acts)));
    assert!(matches!(
        &acts[..],
        [Act::Cmd(Command::SetPref(
            notes_core::settings::Pref::DiffSplit(true)
        ))]
    ));
    acts.clear();
    assert!(click_label(&ctx, "Forget", |ui| app.git_settings_ui(ui, &p, &mut acts)));
    assert!(matches!(&acts[..], [Act::Cmd(Command::GitSignOut { host: Some(at) })] if *at == host));
    acts.drain(..).for_each(|act| app.apply(act, &ctx));
    until(&mut app, &|app| {
        came(app, &|outcome| matches!(outcome, Outcome::SignedOut { .. }))
    });
    let page: Vec<String> = painted(|ui| app.git_settings_ui(ui, &p, &mut vec![]))
        .into_iter()
        .map(|(t, _)| t)
        .collect();
    assert!(
        page.contains(&"No sign-in is kept.".to_string()) && !page.contains(&host),
        "{page:?}"
    );
    assert!(
        texts(&mut app).contains(&format!("The sign-in for “{host}” is forgotten."))
            && app.core.git_signins().is_empty()
    );
    assert_eq!(
        notes_core::secrets::store()
            .get(&format!("git:{host}"))
            .unwrap(),
        None
    );
    drop(app);
}

/// The agent suggests a message for the next commit when the user asks for one: by the
/// command of the palette, or by the button in the Git panel, which is that command. The
/// message stands in the field, to be changed like any other, and is committed only by the
/// commit. What the user typed is never replaced: a suggestion that comes after it is let
/// go. Nothing is asked unasked.
#[test]
fn a_commit_message_is_suggested_in_the_git_panel() {
    use notes_agent::stub::{Reply, Stub, openai};
    use notes_core::git::Outcome;
    use notes_git::test_hooks::known;
    let root = notes_core::test_hooks::TestDir::named("nv-review-git-suggest");
    let vault = Vault(root.join("V"));
    fs::create_dir_all(&vault.0).unwrap();
    fs::write(vault.0.join("Welcome.md"), "w\n").unwrap();
    init(&vault.0);
    known(&vault.0);
    commit(&vault.0);
    fs::write(vault.0.join("Welcome.md"), "welcome, and pears\n").unwrap();
    let stub = Stub::start(
        [
            "\"Add pears to the welcome.\"",
            "Come too late",
            "Asked for again",
        ]
        .map(|text| Reply::Json(200, openai::whole(text)))
        .into(),
    );
    let (mut app, woken) = read(&vault.0);
    let endpoint = notes_agent::Endpoint {
        kind: notes_agent::Kind::OpenAi,
        base_url: format!("{}/v1", stub.url),
        model: "stub-model".into(),
        ..Default::default()
    };
    notes_agent::agent_mut(&mut app.core)
        .unwrap()
        .configure(endpoint, "sk-test".into());
    let (p, ctx) = (pal(true), egui::Context::default());
    let texts = |app: &mut App| {
        painted(|ui| app.git_view(ui, &p, &mut vec![]))
            .into_iter()
            .map(|(t, _)| t)
            .collect::<Vec<_>>()
    };
    let click = |app: &mut App, label: &str| {
        let mut acts = vec![];
        click_label(&ctx, label, |ui| app.git_view(ui, &p, &mut acts));
        acts
    };
    let until = |app: &mut App, there: &dyn Fn(&App) -> bool| {
        // (a frame first: what was changed since the last may be asked of git only by one)
        if !there(app) {
            frame(app);
        }
        while !there(app) {
            woken.wait();
            frame(app);
        }
    };
    // the suggestion number `n` is there
    let suggested = |app: &mut App, n: u64| {
        until(app, &|app| {
            app.core
                .git_suggestion()
                .is_some_and(|told| told.text.as_ref().is_some_and(|(at, _)| *at == n))
        })
    };
    assert!(
        commands()
            .iter()
            .any(|(name, _, _)| *name == "Git: Suggest commit message")
    );

    // not asked for: the panel asks nothing
    (app.right, app.right_view) = (true, RightView::Git);
    frame(&mut app);
    assert!(!texts(&mut app).iter().any(|t| t.starts_with("Suggest")) && stub.asked().is_empty());
    // the button beside “Commit” is the command (an icon: found by where it is drawn)
    let at = |app: &mut App, events: Vec<egui::Event>, acts: &mut Vec<Act>| {
        super::frame(&ctx, events, "Commit", &mut |ui| app.git_view(ui, &p, acts)).unwrap()
    };
    let commit = at(&mut app, vec![], &mut vec![]);
    let mut acts = vec![];
    for dx in (30..160).step_by(6) {
        let pos = commit + Vec2::new(dx as f32, 0.0);
        at(&mut app, vec![egui::Event::PointerMoved(pos)], &mut acts);
        for pressed in [true, false] {
            at(
                &mut app,
                vec![egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                }],
                &mut acts,
            );
        }
        if !acts.is_empty() {
            break;
        }
    }
    assert!(
        matches!(&acts[..], [Act::Cmd(Command::GitSuggest)]),
        "the button is not found beside “Commit”"
    );
    acts.into_iter().for_each(|act| app.apply(act, &ctx));
    frame(&mut app);
    assert!(texts(&mut app).contains(&"Suggesting a commit message…".to_string()));
    suggested(&mut app, 1);
    let shown = texts(&mut app);
    assert!(
        shown.contains(&"Add pears to the welcome".to_string())
            && shown.contains(&"Suggested by the agent: change it as you like.".to_string()),
        "{shown:?}"
    );
    assert_eq!(app.git_ui.message, "Add pears to the welcome");
    let sent = stub.asked()[0].body.to_string();
    assert!(
        sent.contains("M Welcome.md") && sent.contains("+welcome, and pears"),
        "{sent}"
    );
    // (shown again and again, the notes changed and read: not asked again)
    fs::write(vault.0.join("Welcome.md"), "welcome, pears and quinces\n").unwrap();
    for _ in 0..3 {
        frame(&mut app);
        texts(&mut app);
    }
    assert_eq!(stub.asked().len(), 1);

    // changed by the user: theirs — a suggestion that comes after is let go
    app.git_ui.message = "Add pears, as I say it".into();
    app.apply(Act::Cmd(Command::GitSuggest), &ctx);
    suggested(&mut app, 2);
    let shown = texts(&mut app);
    assert!(
        app.git_ui.message == "Add pears, as I say it"
            && !shown
                .iter()
                .any(|t| t == "Come too late" || t.starts_with("Suggested by")),
        "{shown:?}"
    );
    // an empty field, asked for again: put there
    app.git_ui.message.clear();
    app.apply(Act::Cmd(Command::GitSuggest), &ctx);
    suggested(&mut app, 3);
    texts(&mut app);
    assert_eq!(
        (app.git_ui.message.as_str(), stub.asked().len()),
        ("Asked for again", 3)
    );

    // committed by the commit, and by nothing else; the next message is nobody's again
    let acts = click(&mut app, "Commit");
    assert!(
        matches!(&acts[..], [Act::Cmd(Command::GitCommit { message })] if message == "Asked for again")
    );
    acts.into_iter().for_each(|act| app.apply(act, &ctx));
    until(&mut app, &|app| {
        app.core.git_doing().is_none()
            && app
                .core
                .git_outcome()
                .is_some_and(|(_, outcome)| matches!(outcome, Outcome::Committed { .. }))
    });
    texts(&mut app);
    assert!(app.git_ui.message.is_empty() && app.git_ui.suggested.is_none() && app.error.is_none());

    // a message is for the repository of its vault: typed or suggested, it is gone with
    // another vault
    let other = root.join("Other");
    fs::create_dir_all(&other).unwrap();
    fs::write(other.join("Note.md"), "n\n").unwrap();
    for suggested in [false, true] {
        app.git_ui.message = "A message for the vault that is left".into();
        app.git_ui.suggested = suggested.then(|| app.git_ui.message.clone());
        app.open_vault(if suggested {
            vault.0.clone()
        } else {
            other.clone()
        });
        assert!(
            app.git_ui.message.is_empty() && app.git_ui.suggested.is_none(),
            "suggested: {suggested}"
        );
    }
    drop(app);
}

/// Git could not do something: said in a dialog, which waits for another one that is open
/// and offers to ask the agent about it — where an agent is set up. *Close* closes it.
/// *Start chat* starts a new session, the one there was kept, whose first message says
/// what was being done and what git said, shown in a tab. The palette asks about the last
/// problem. What the app refuses before it asks git is a line of the status.
#[test]
fn a_problem_of_git_is_told_in_a_dialog_that_starts_a_chat() {
    use notes_agent::stub::{Reply, Stub, openai};
    use notes_agent::{Item, State};
    use notes_core::git::Outcome;
    use notes_git::test_hooks::known;
    let root = notes_core::test_hooks::TestDir::named("nv-review-git-problem");
    let vault = Vault(root.join("V"));
    fs::create_dir_all(&vault.0).unwrap();
    fs::write(vault.0.join("Welcome.md"), "w\n").unwrap();
    init(&vault.0);
    known(&vault.0);
    commit(&vault.0);
    fs::write(vault.0.join("Welcome.md"), "changed\n").unwrap();
    fs::write(vault.0.join(".git/index.lock"), "").unwrap();
    let (mut app, woken) = read(&vault.0);
    let ctx = egui::Context::default();
    // what the dialog shows (in its second frame: a dialog is laid out in the first)
    let shown = |app: &mut App| {
        let mut texts = vec![];
        for _ in 0..2 {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 700.0))),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| app.problem_ui(ui.ctx(), &mut vec![]));
            out.textures_delta.clear();
            texts = out
                .shapes
                .iter()
                .filter_map(|s| {
                    if let egui::Shape::Text(t) = &s.shape {
                        Some(t.galley.text().to_string())
                    } else {
                        None
                    }
                })
                .collect();
        }
        texts
    };
    let answer = |app: &mut App, label: &str| {
        let mut acts = vec![];
        assert!(
            click_label(&ctx, label, |ui| app.problem_ui(ui.ctx(), &mut acts)),
            "“{label}” is not offered"
        );
        acts
    };
    let until = |app: &mut App, there: &dyn Fn(&App) -> bool| {
        // (a frame first: what was changed since the last may be asked of git only by one)
        if !there(app) {
            frame(app);
        }
        while !there(app) {
            woken.wait();
            frame(app);
        }
    };
    let failed = |app: &App| {
        app.core.git_doing().is_none()
            && app
                .core
                .git_outcome()
                .is_some_and(|(_, outcome)| matches!(outcome, Outcome::Failed(..)))
    };
    let session = |app: &App| {
        notes_agent::agent(&app.core)
            .map(|agent| {
                (
                    agent.session.id.clone(),
                    agent.session.state.clone(),
                    agent.session.items.clone(),
                )
            })
            .unwrap()
    };
    let talk_to = |app: &mut App, stub: &Stub| {
        let endpoint = notes_agent::Endpoint {
            kind: notes_agent::Kind::OpenAi,
            base_url: format!("{}/v1", stub.url),
            model: "stub-model".into(),
            ..Default::default()
        };
        notes_agent::agent_mut(&mut app.core)
            .unwrap()
            .configure(endpoint, "sk-test".into());
    };
    let said = |text: &str| {
        Stub::start(vec![Reply::stream(
            openai::open() + &openai::text(text) + &openai::close("stop", 50, 5),
        )])
    };
    assert!(
        commands()
            .iter()
            .any(|(name, _, _)| *name == "Git: Ask the agent about the last problem")
    );

    // refused before git is asked: a line of the status, no dialog
    app.apply(
        Act::Cmd(Command::GitCommit {
            message: String::new(),
        }),
        &ctx,
    );
    assert!(
        app.error
            .take()
            .is_some_and(|e| e.0.contains("needs a message"))
            && app.git_ui.problem_due.is_none()
            && shown(&mut app).is_empty()
    );

    // a commit git cannot make, while another dialog is open: it waits for that one
    app.help = true;
    app.apply(
        Act::Cmd(Command::GitCommit {
            message: "Kept".into(),
        }),
        &ctx,
    );
    until(&mut app, &failed);
    assert!(
        app.error.is_none()
            && shown(&mut app).is_empty()
            && app.git_ui.problem.is_none()
            && app.git_ui.problem_due.is_some()
    );
    app.help = false;
    let texts = shown(&mut app);
    assert!(
        texts.contains(&"The commit was not made.".to_string())
            && texts.iter().any(|t| t.contains("index is locked"))
            && texts.contains(&"Start chat".to_string())
            && texts.contains(&"Close".to_string()),
        "{texts:?}"
    );
    assert!(app.modal_open() && app.git_ui.problem_due.is_none());
    // no agent is set up: there is nobody to start a chat with
    assert!(
        answer(&mut app, "Start chat").is_empty()
            && app.git_ui.problem.is_some()
            && session(&app).2.is_empty()
    );
    assert!(
        answer(&mut app, "Close").is_empty()
            && app.git_ui.problem.is_none()
            && shown(&mut app).is_empty()
    );

    // a session there is, with something said in it
    let hello = said("Hello.");
    talk_to(&mut app, &hello);
    app.apply(
        Act::Cmd(Command::AgentSend {
            text: "Hello?".into(),
            note: None,
            line: None,
            selection: String::new(),
        }),
        &ctx,
    );
    until(&mut app, &|app| {
        session(app).1 == State::Idle && session(app).2.len() == 2
    });
    let earlier = session(&app).0;

    // the same problem again: *Start chat* asks the agent, in a new session, in a tab
    app.apply(
        Act::Cmd(Command::GitCommit {
            message: "Kept".into(),
        }),
        &ctx,
    );
    until(&mut app, &|app| {
        failed(app) && app.git_ui.problem_due.is_some()
    });
    shown(&mut app);
    let model = said("The index is locked by another program.");
    talk_to(&mut app, &model);
    let acts = answer(&mut app, "Start chat");
    assert!(
        matches!(&acts[..], [Act::Cmd(Command::GitChat { about: Some((title, detail)) })] if title == "The commit was not made." && detail.contains("index is locked")),
        "the dialog asks for it"
    );
    assert!(app.git_ui.problem.is_none() && !app.modal_open());
    acts.into_iter().for_each(|act| app.apply(act, &ctx));
    assert_eq!(app.tab(), Tab::Agent);
    until(&mut app, &|app| {
        session(app).1 == State::Idle && session(app).2.len() == 2
    });
    let (id, _, items) = session(&app);
    let Some(Item::User(first)) = items.first() else {
        panic!("{items:?}")
    };
    assert!(
        id != earlier
            && first.contains("The commit was not made.")
            && first.contains("index is locked")
            && first.contains("M Welcome.md"),
        "{first}"
    );
    assert!(
        model.asked()[0]
            .body
            .to_string()
            .contains("index is locked")
    );
    let kept = |app: &App| {
        notes_agent::agent(&app.core)
            .unwrap()
            .sessions(&app.core)
            .into_iter()
            .map(|kept| kept.id)
            .collect::<Vec<_>>()
    };
    assert!(
        kept(&app).contains(&earlier) && kept(&app).len() == 2,
        "{:?}",
        kept(&app)
    );

    // from the palette: about the last problem there was
    let again = said("As I said.");
    talk_to(&mut app, &again);
    app.apply(Act::Cmd(Command::GitChat { about: None }), &ctx);
    until(&mut app, &|app| {
        session(app).1 == State::Idle && session(app).2.len() == 2
    });
    assert!(
        kept(&app).len() == 3
            && again.asked()[0]
                .body
                .to_string()
                .contains("index is locked")
    );
    drop(app);
}

/// A merge that stops at conflicts says so in a dialog — behind another one that is open —
/// with three ways on: the agent's help (where one is set up: a new session in a tab,
/// begun with the files in conflict), settling them by hand (the merge stays as it is),
/// and giving the merge up (through the question that says what is lost). The panel offers
/// the agent while files are in conflict.
#[test]
fn a_merge_that_stops_at_conflicts_offers_the_agent() {
    use notes_agent::stub::{Reply, Stub, openai};
    use notes_agent::{Item, State};
    use notes_core::git::Outcome;
    use notes_git::test_hooks::{known, upstream_with};
    let root = notes_core::test_hooks::TestDir::named("nv-review-git-conflicts");
    let vault = Vault(root.join("V"));
    fs::create_dir_all(&vault.0).unwrap();
    fs::write(vault.0.join("Welcome.md"), "w\n").unwrap();
    init(&vault.0);
    known(&vault.0);
    commit(&vault.0);
    upstream_with(&vault.0, "Welcome.md", "theirs\n");
    fs::write(vault.0.join("Welcome.md"), "ours\n").unwrap();
    commit(&vault.0);
    let (mut app, woken) = read(&vault.0);
    let (p, ctx) = (pal(true), egui::Context::default());
    let panel = |app: &mut App| {
        painted(|ui| app.git_view(ui, &p, &mut vec![]))
            .into_iter()
            .map(|(t, _)| t)
            .collect::<Vec<_>>()
    };
    let shown = |app: &mut App| {
        let mut texts = vec![];
        for _ in 0..2 {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 700.0))),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| app.conflicts_ui(ui.ctx(), &mut vec![]));
            out.textures_delta.clear();
            texts = out
                .shapes
                .iter()
                .filter_map(|s| {
                    if let egui::Shape::Text(t) = &s.shape {
                        Some(t.galley.text().to_string())
                    } else {
                        None
                    }
                })
                .collect();
        }
        texts
    };
    let answer = |app: &mut App, label: &str| {
        let mut acts = vec![];
        assert!(
            click_label(&ctx, label, |ui| app.conflicts_ui(ui.ctx(), &mut acts)),
            "“{label}” is not offered"
        );
        acts
    };
    let until = |app: &mut App, there: &dyn Fn(&App) -> bool| {
        // (a frame first: what was changed since the last may be asked of git only by one)
        if !there(app) {
            frame(app);
        }
        while !there(app) {
            woken.wait();
            frame(app);
        }
    };
    let merging = |app: &App| {
        app.core.git_doing().is_none()
            && app
                .core
                .git
                .as_ref()
                .and_then(|git| git.state().repo())
                .is_some_and(|repo| repo.merging)
    };
    let clean = |app: &App| {
        app.core.git_doing().is_none()
            && app
                .core
                .git
                .as_ref()
                .and_then(|git| git.state().repo())
                .is_some_and(|repo| !repo.merging && repo.changes.is_empty())
    };
    let merged = |app: &mut App| {
        app.apply(Act::Cmd(Command::GitMerge), &ctx);
        until(app, &|app| {
            merging(app)
                && app
                    .core
                    .git_outcome()
                    .is_some_and(|(_, outcome)| matches!(outcome, Outcome::Conflicts { .. }))
        });
    };
    let session = |app: &App| {
        notes_agent::agent(&app.core)
            .map(|agent| {
                (
                    agent.session.id.clone(),
                    agent.session.state.clone(),
                    agent.session.items.clone(),
                )
            })
            .unwrap()
    };
    assert!(
        commands()
            .iter()
            .any(|(name, _, _)| *name == "Git: Let the agent help with the conflicts")
    );

    // while another dialog is open it waits; then it says what there is, and — with no
    // agent set up — how to settle the files by hand
    app.help = true;
    merged(&mut app);
    assert!(
        app.git_ui.conflicts_due
            && shown(&mut app).is_empty()
            && app.git_ui.conflicts.is_none()
            && app.git_ui.conflicts_for.is_some(),
        "it waits, for this merge"
    );
    app.help = false;
    let texts = shown(&mut app);
    assert!(
        texts.contains(&"Merge conflicts".to_string())
            && texts
                .iter()
                .any(|t| t.contains("conflict with yours in 1 files")
                    && t.contains("To settle a file yourself")
                    && t.contains("No agent is set up")),
        "{texts:?}"
    );
    for label in ["Let the agent help", "Settle them myself", "Abort merge"] {
        assert!(texts.contains(&label.to_string()), "{label}: {texts:?}");
    }
    assert!(app.modal_open());
    // nobody to help: not to be had, here or in the panel
    assert!(
        answer(&mut app, "Let the agent help").is_empty()
            && app.git_ui.conflicts.is_some()
            && session(&app).2.is_empty()
    );
    // by hand: nothing is begun, and the merge is as it was
    assert!(
        answer(&mut app, "Settle them myself").is_empty()
            && app.git_ui.conflicts.is_none()
            && !app.modal_open()
            && merging(&app)
    );
    let texts = panel(&mut app);
    assert!(
        texts.contains(&"Ask the agent".to_string()) && texts.contains(&"Abort merge".to_string()),
        "{texts:?}"
    );
    let mut acts = vec![];
    click_label(&ctx, "Ask the agent", |ui| app.git_view(ui, &p, &mut acts));
    assert!(
        acts.is_empty(),
        "the panel's button has nobody to ask either"
    );

    // given up: by the question every giving up of a merge has, which says what is lost
    app.git_ui.conflicts_due = true;
    shown(&mut app);
    assert!(
        answer(&mut app, "Abort merge").is_empty()
            && app.git_ui.conflicts.is_none()
            && app.git_ui.abort
    );
    let mut acts = vec![];
    assert!(click_label(&ctx, "Abort merge", |ui| app
        .abort_merge_ui(ui.ctx(), &mut acts)));
    assert!(
        matches!(&acts[..], [Act::Cmd(Command::GitAbortMerge { expect: Some(expect) })] if expect.merge.is_some())
    );
    acts.into_iter().for_each(|act| app.apply(act, &ctx));
    until(&mut app, &clean);
    assert_eq!(
        fs::read_to_string(vault.0.join("Welcome.md")).unwrap(),
        "ours\n"
    );

    // A dialog that waits behind another one is for its merge: given up meanwhile, it is
    // never shown — and the one that is shown goes when its merge is over.
    app.help = true;
    merged(&mut app);
    assert!(shown(&mut app).is_empty() && app.git_ui.conflicts_for.is_some());
    app.apply(Act::Cmd(Command::GitAbortMerge { expect: None }), &ctx);
    until(&mut app, &clean);
    app.help = false;
    assert!(
        shown(&mut app).is_empty()
            && app.git_ui.conflicts.is_none()
            && app.git_ui.conflicts_for.is_none()
            && !app.git_ui.conflicts_due
    );
    merged(&mut app);
    assert!(!shown(&mut app).is_empty() && app.git_ui.conflicts.is_some());
    app.apply(Act::Cmd(Command::GitAbortMerge { expect: None }), &ctx);
    until(&mut app, &clean);
    assert!(shown(&mut app).is_empty() && app.git_ui.conflicts.is_none() && !app.modal_open());

    // (so is the question whether to give a merge up: about the merge that goes on when
    // it is put, and gone with it)
    merged(&mut app);
    shown(&mut app);
    assert!(answer(&mut app, "Abort merge").is_empty() && app.git_ui.abort);
    let input = || egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 700.0))),
        ..Default::default()
    };
    let mut out = ctx.run_ui(input(), |ui| app.abort_merge_ui(ui.ctx(), &mut vec![]));
    out.textures_delta.clear();
    assert!(
        app.git_ui.abort
            && app
                .git_ui
                .abort_of
                .as_ref()
                .is_some_and(|asked| asked.merge.is_some())
    );
    app.apply(Act::Cmd(Command::GitAbortMerge { expect: None }), &ctx);
    until(&mut app, &clean);
    let mut out = ctx.run_ui(input(), |ui| app.abort_merge_ui(ui.ctx(), &mut vec![]));
    out.textures_delta.clear();
    assert!(!app.git_ui.abort && app.git_ui.abort_of.is_none() && !app.modal_open());
    // (and about the branch it is made into: another branch that another program checked
    // out, merging the same commit, is not what was asked about)
    merged(&mut app);
    shown(&mut app);
    assert!(answer(&mut app, "Abort merge").is_empty() && app.git_ui.abort);
    let mut out = ctx.run_ui(input(), |ui| app.abort_merge_ui(ui.ctx(), &mut vec![]));
    out.textures_delta.clear();
    assert!(
        app.git_ui.abort
            && app
                .git_ui
                .abort_of
                .as_ref()
                .is_some_and(|asked| asked.branch.as_deref() == Some("trunk"))
    );
    let git_dir = vault.0.join(".git");
    fs::copy(
        git_dir.join("refs/heads/trunk"),
        git_dir.join("refs/heads/other"),
    )
    .unwrap();
    let checked_out = |app: &mut App, branch: &str| {
        fs::write(git_dir.join("HEAD"), format!("ref: refs/heads/{branch}\n")).unwrap();
        let mut git = app.core.git.take().unwrap();
        git.refresh(&app.core);
        app.core.git = Some(git);
        until(app, &|app| {
            app.core
                .git
                .as_ref()
                .and_then(|git| git.state().repo())
                .is_some_and(|repo| repo.standing().branch.as_deref() == Some(branch))
        });
    };
    checked_out(&mut app, "other");
    let mut out = ctx.run_ui(input(), |ui| app.abort_merge_ui(ui.ctx(), &mut vec![]));
    out.textures_delta.clear();
    assert!(!app.git_ui.abort && app.git_ui.abort_of.is_none() && merging(&app));
    checked_out(&mut app, "trunk");
    app.apply(Act::Cmd(Command::GitAbortMerge { expect: None }), &ctx);
    until(&mut app, &clean);

    // with an agent: its help is a session of its own, in a tab
    let model = Stub::start(vec![Reply::stream(
        openai::open()
            + &openai::text("I will look at Welcome.md.")
            + &openai::close("stop", 50, 5),
    )]);
    let endpoint = notes_agent::Endpoint {
        kind: notes_agent::Kind::OpenAi,
        base_url: format!("{}/v1", model.url),
        model: "stub-model".into(),
        ..Default::default()
    };
    notes_agent::agent_mut(&mut app.core)
        .unwrap()
        .configure(endpoint, "sk-test".into());
    merged(&mut app);
    let texts = shown(&mut app);
    assert!(
        texts.iter().any(
            |t| t.contains("nothing is changed or committed without your yes")
                && !t.contains("No agent is set up")
        ),
        "{texts:?}"
    );
    let acts = answer(&mut app, "Let the agent help");
    assert!(
        matches!(&acts[..], [Act::Cmd(Command::GitConflictChat)]) && app.git_ui.conflicts.is_none()
    );
    acts.into_iter().for_each(|act| app.apply(act, &ctx));
    assert_eq!(app.tab(), Tab::Agent);
    until(&mut app, &|app| {
        session(app).1 == State::Idle && session(app).2.len() == 2
    });
    let Some(Item::User(first)) = session(&app).2.first().cloned() else {
        panic!()
    };
    assert!(
        first.contains("stopped at conflicts")
            && first.contains("~~~~\nWelcome.md\n~~~~")
            && merging(&app),
        "{first}"
    );
    // (and the panel's button asks for the same, later)
    let mut acts = vec![];
    click_label(&ctx, "Ask the agent", |ui| app.git_view(ui, &p, &mut acts));
    assert!(matches!(&acts[..], [Act::Cmd(Command::GitConflictChat)]));
    drop(app);
}
