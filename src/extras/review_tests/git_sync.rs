use super::*;
use crate::git::Chip;
use notes_git::test_hooks::{commit, init, upstream_of, waker};

/// The colour each name of `names` is drawn in by `draw`; none: it is not drawn.
fn colours<const N: usize>(
    names: [&str; N],
    mut draw: impl FnMut(&mut egui::Ui),
) -> [Option<Color32>; N] {
    let painted = painted(|ui| draw(ui));
    names.map(|name| {
        painted
            .iter()
            .find(|(text, _)| text == name)
            .map(|(_, colour)| *colour)
    })
}

/// Every text `draw` paints, with its colour, in the order it is painted (in every layer:
/// a notice is an area of its own — drawn from its second frame on, the first measures it).
fn painted(mut draw: impl FnMut(&mut egui::Ui)) -> Vec<(String, Color32)> {
    let ctx = egui::Context::default();
    let input = || egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 700.0))),
        ..Default::default()
    };
    ctx.run_ui(input(), |ui| draw(ui)).textures_delta.clear();
    let mut out = ctx.run_ui(input(), |ui| draw(ui));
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

/// A vault in the folder `name` of the test's own, with `files`, made a repository with one
/// commit of them.
fn repository(name: &str, files: &[(&str, &str)]) -> Vault {
    let root = notes_core::test_hooks::temp_dir()
        .join(format!("nv-review-git-sync-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    for (file, text) in files {
        fs::create_dir_all(root.join(file).parent().unwrap()).unwrap();
        fs::write(root.join(file), text).unwrap();
    }
    init(&root);
    commit(&root);
    Vault(root)
}

/// An app on the vault in `dir`, with what the worker read of its repository taken in; and
/// how to wait for the worker.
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

/// The repository is read again, and frames are made until `there`.
fn reread(app: &mut App, woken: &notes_git::test_hooks::Woken, there: impl Fn(&App) -> bool) {
    let before = notes_git::test_hooks::readings(&app.core).0;
    let mut git = app.core.git.take().unwrap();
    git.refresh(&app.core);
    app.core.git = Some(git);
    // (that very reading first: what was known before may be `there` already)
    let asked = notes_git::test_hooks::readings(&app.core).0;
    assert!(
        asked > before,
        "the repository was not asked to be read again"
    );
    while notes_git::test_hooks::readings(&app.core).1 < asked || !there(app) {
        woken.wait();
        frame(app);
    }
}

/// How many commits wait to be pulled, as the repository was read last.
fn behind(app: &App) -> Option<usize> {
    app.core
        .git
        .as_ref()?
        .state()
        .repo()?
        .upstream
        .as_ref()
        .map(|upstream| upstream.behind)
}

/// A name in the file tree and in the bookmarks is coloured by what git knows of it: a
/// file a pull would change in blue, one that is changed here too in red, a change here
/// alone as before. A folder takes the colour of what is below it — a clash before a
/// change here, a change here before what is incoming. A file the remote added is not in
/// the tree.
#[test]
fn the_file_tree_colours_what_waits_on_the_remote() {
    let files = [
        "Welcome.md",
        "Theirs.md",
        "Both.md",
        "Mine.md",
        "Mixed/Theirs too.md",
        "Mixed/Mine too.md",
        "Far/Clash.md",
        "Far/Plain.md",
        "Coming/Read.md",
        "Gone.md",
    ];
    let vault = repository("tree", &files.map(|file| (file, "before\n")));
    let changed = Some("theirs\n");
    upstream_of(
        &vault.0,
        &[
            ("Theirs.md", changed),
            ("Both.md", changed),
            ("Mixed/Theirs too.md", changed),
            ("Far/Clash.md", changed),
            ("Coming/Read.md", changed),
            ("New.md", changed),
            ("Gone.md", changed),
        ],
    );
    // (deleted here, in a commit of its own: changed on both sides)
    fs::remove_file(vault.0.join("Gone.md")).unwrap();
    commit(&vault.0);
    for file in ["Both.md", "Mine.md", "Mixed/Mine too.md", "Far/Clash.md"] {
        fs::write(vault.0.join(file), "mine\n").unwrap();
    }
    let (mut app, _woken) = read(&vault.0);
    app.core.ws.collapsed.clear();
    let p = pal(true);
    let names = [
        "Theirs",
        "Both",
        "Mine",
        "Mixed",
        "Theirs too",
        "Mine too",
        "Far",
        "Clash",
        "Coming",
        "Read",
        "New",
    ];
    let told = colours(names, |ui| {
        app.file_tree(ui, Path::new(""), 0, &mut vec![], &p)
    });
    let (blue, red, yellow) = (Some(p.incoming), Some(p.deleted), Some(p.modified));
    assert_eq!(
        told,
        [
            blue, red, yellow, yellow, blue, yellow, red, red, blue, blue, None
        ]
    );
    // (a file nothing is known of, as it always was)
    let plain = colours(["Plain"], |ui| {
        app.file_tree(ui, Path::new(""), 0, &mut vec![], &p)
    })[0];
    assert!(
        plain.is_some_and(|colour| ![p.incoming, p.deleted, p.modified].contains(&colour)),
        "{plain:?}"
    );
    // a closed folder keeps its colour
    app.core.ws.collapsed.insert("Far".into());
    assert_eq!(
        colours(["Far", "Clash"], |ui| app.file_tree(
            ui,
            Path::new(""),
            0,
            &mut vec![],
            &p
        )),
        [red, None]
    );
    // (the bookmarks ask the same of each name: `Core::git_mark`)
    assert_eq!(
        (
            app.core.git_mark(Path::new("Theirs.md")),
            app.core.git_mark(Path::new("Both.md"))
        ),
        (
            Some(notes_core::git::Mark::Incoming),
            Some(notes_core::git::Mark::Clash)
        )
    );

    // The Git panel lists them below the changes here: what clashes, then the rest. A click
    // shows what a pull would bring to the file in a tab — also to one the remote added, or
    // one deleted here.
    let panel = painted(|ui| app.git_view(ui, &p, &mut vec![]));
    let at = |text: &str, colour: Color32| {
        panel
            .iter()
            .position(|told| *told == (text.to_string(), colour))
            .unwrap_or_else(|| panic!("{text}: {panel:?}"))
    };
    let (clashing, coming) = (
        at("Changed here and on the remote", p.muted),
        at("Incoming", p.muted),
    );
    assert!(
        clashing < at("Both.md", p.deleted)
            && clashing < at("Clash.md", p.deleted)
            && clashing < at("Gone.md", p.deleted),
        "{panel:?}"
    );
    assert!(
        coming > at("Clash.md", p.deleted)
            && [
                at("Theirs.md", p.incoming),
                at("New.md", p.incoming),
                at("Read.md", p.incoming)
            ]
            .iter()
            .all(|row| *row > coming),
        "{panel:?}"
    );
    let ctx = egui::Context::default();
    let mut acts = vec![];
    let rev = app
        .core
        .git
        .as_ref()
        .and_then(|git| git.state().repo())
        .and_then(notes_core::git::Repo::incoming_rev)
        .expect("commits wait");
    for name in ["Theirs.md", "New.md", "Gone.md"] {
        acts.clear();
        assert!(click_label(&ctx, name, |ui| app.git_view(ui, &p, &mut acts)));
        assert!(
            matches!(&acts[..], [Act::Cmd(Command::Show { tab: Tab::Diff { rel, rev: Some(of) }, new_tab: false })] if rel == Path::new(name) && *of == rev),
            "{name}: {}",
            acts.len()
        );
    }
}

/// What a pull would bring to a file is shown in a diff tab titled as incoming, which says
/// what it compares: the remote's lines as added, a file the remote adds all added. Its
/// file is opened from it where it is in the vault.
#[test]
fn what_a_pull_would_bring_to_a_file_is_shown_in_a_diff_tab() {
    let vault = repository(
        "diff",
        &[("Welcome.md", "w\n"), ("Theirs.md", "one\ntwo\n")],
    );
    upstream_of(
        &vault.0,
        &[
            ("Theirs.md", Some("one\ntwo, theirs\n")),
            ("New.md", Some("new\n")),
        ],
    );
    let (mut app, woken) = read(&vault.0);
    let (p, ctx) = (pal(true), egui::Context::default());
    let rev = app
        .core
        .git
        .as_ref()
        .and_then(|git| git.state().repo())
        .and_then(notes_core::git::Repo::incoming_rev)
        .expect("commits wait");
    // the tab as it is drawn once what it asks for is read
    let shown = |app: &mut App, rel: &str| {
        app.apply(
            Act::Cmd(Command::Show {
                tab: Tab::Diff {
                    rel: rel.into(),
                    rev: Some(rev.clone()),
                },
                new_tab: false,
            }),
            &ctx,
        );
        assert_eq!(
            notes_core::workspace::tab_title(&app.tab()),
            format!("{rel} (incoming)")
        );
        let mut acts = vec![];
        painted(|ui| app.diff_view(ui, Path::new(rel), Some(&rev), &p, &mut acts));
        // (asked in each of the two frames `painted` makes)
        assert!(
            !acts.is_empty()
                && acts
                    .iter()
                    .all(|act| matches!(act, Act::Cmd(Command::GitDiff { .. }))),
            "{}",
            acts.len()
        );
        app.apply(acts.remove(0), &ctx);
        // (a frame first: the tab may ask for what it shows only with one)
        if app
            .core
            .git_diff(Path::new(rel), Some(&rev))
            .is_none_or(|held| held.reading)
        {
            frame(app);
        }
        while app
            .core
            .git_diff(Path::new(rel), Some(&rev))
            .is_none_or(|held| held.reading)
        {
            woken.wait();
            frame(app);
        }
        painted(|ui| app.diff_view(ui, Path::new(rel), Some(&rev), &p, &mut vec![]))
    };
    let texts = shown(&mut app, "Theirs.md");
    let has = |texts: &[(String, Color32)], text: &str, colour: Color32| {
        texts.iter().any(|told| *told == (text.to_string(), colour))
    };
    assert!(
        has(&texts, "What a pull would bring to the file.", p.muted),
        "{texts:?}"
    );
    assert!(
        has(&texts, "two", p.deleted)
            && has(&texts, "two, theirs", p.added)
            && texts.iter().any(|(t, _)| t == "Open file"),
        "{texts:?}"
    );
    let texts = shown(&mut app, "New.md");
    assert!(
        has(&texts, "new", p.added) && !texts.iter().any(|(t, _)| t == "Open file"),
        "not in the vault: {texts:?}"
    );
}

/// The sync chip of the vault bar says how many commits wait to be pulled, in blue — red
/// once a file they change is changed here too; while the remote is checked, a dim sign;
/// where the last check failed, a dim `!` with why. Nothing where there is nothing to say.
/// Its menu checks the remote.
#[test]
fn the_sync_chip_says_what_waits_and_how_the_last_check_went() {
    use notes_git::test_hooks::{held_at, local_address, remote_url};
    let vault = repository("chip", &[("Welcome.md", "w\n"), ("Theirs.md", "before\n")]);
    let (mut app, woken) = read(&vault.0);
    let p = pal(true);
    let chip = |app: &App| painted(|ui| app.sync_chip(ui, &p, &mut vec![]));
    assert!(
        app.chip().is_none() && chip(&app).is_empty(),
        "nothing to say"
    );

    // a commit waits
    upstream_of(&vault.0, &[("Theirs.md", Some("theirs\n"))]);
    reread(&mut app, &woken, |app| behind(app) == Some(1));
    assert_eq!(app.chip(), Some(Chip::Behind(1, false)));
    assert_eq!(chip(&app), [("↓1".to_string(), p.incoming)]);
    // and the file it changes is changed here too
    fs::write(vault.0.join("Theirs.md"), "mine\n").unwrap();
    reread(&mut app, &woken, |app| {
        app.chip() == Some(Chip::Behind(1, true))
    });
    assert_eq!(chip(&app), [("↓1".to_string(), p.deleted)]);

    // a vault whose remote cannot be reached, checked: while it is, and after
    let other = repository("chip-failed", &[("Welcome.md", "w\n")]);
    remote_url(&other.0, &local_address(&other.0.join("Nowhere.git")));
    let (mut app, woken) = read(&other.0);
    let ctx = egui::Context::default();
    let mut acts = vec![];
    // (its menu, opened with a click: checked now)
    let (reached, go) = held_at(&other.0, "fetch");
    app.run_cmd(Command::GitCheck);
    frame(&mut app);
    reached.recv().unwrap();
    assert_eq!(app.chip(), Some(Chip::Checking));
    assert!(chip(&app).is_empty(), "a sign, no text");
    go.send(()).unwrap();
    while app.core.git_sync().checking {
        woken.wait();
        frame(&mut app);
    }
    let Some(Chip::Failed(why)) = app.chip() else {
        panic!("{:?}", app.chip())
    };
    assert!(why.starts_with("The remote could not be checked:"), "{why}");
    assert_eq!(chip(&app), [("!".to_string(), p.faint)]);
    assert!(click_label(&ctx, "!", |ui| app.sync_chip(ui, &p, &mut acts)));
    assert!(click_label(&ctx, "Check now", |ui| app.sync_chip(ui, &p, &mut acts)));
    assert!(
        acts.iter()
            .any(|act| matches!(act, Act::Cmd(Command::GitCheck))),
        "{}",
        acts.len()
    );
}

/// What waits to be pulled is told in a notice once it is announced (`Effect::GitIncoming`):
/// how many commits, how many files, how many of them are changed here too. It waits for a
/// dialog that is open, and is not drawn below one opened over it. Its Pull is the pull of the palette, its other button shows the
/// Git panel; where a pull cannot begin, what to do first is said in its place. It closes
/// by itself once nothing waits any more, and with the vault.
#[test]
fn the_notice_says_what_waits_with_and_without_a_possible_pull() {
    let vault = repository(
        "notice",
        &[("Welcome.md", "w\n"), ("Theirs.md", "before\n")],
    );
    upstream_of(
        &vault.0,
        &[("Theirs.md", Some("theirs\n")), ("New.md", Some("new\n"))],
    );
    let (mut app, woken) = read(&vault.0);
    let (p, ctx) = (pal(true), egui::Context::default());
    let main = Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 700.0));
    let announce = |app: &mut App| {
        app.take_in(
            vec![notes_core::vault::Effect::GitIncoming {
                commits: 1,
                files: 2,
                clashes: 0,
                upstream: "origin/trunk".into(),
            }],
            None,
        )
    };
    let texts = |app: &mut App| {
        painted(|ui| app.incoming_ui(&ui.ctx().clone(), main, &p, &mut vec![]))
            .into_iter()
            .map(|(text, _)| text)
            .collect::<Vec<_>>()
    };
    assert!(texts(&mut app).is_empty(), "nothing was announced");

    // announced while a dialog is open: shown once it is closed
    announce(&mut app);
    app.help = true;
    assert!(texts(&mut app).is_empty() && app.git_ui.incoming_due);
    app.help = false;
    assert!(!texts(&mut app).is_empty() && app.git_ui.incoming);
    // a dialog opened over it: not drawn, but kept, and back once it is closed
    app.help = true;
    assert!(texts(&mut app).is_empty() && app.git_ui.incoming);
    app.help = false;
    let shown = texts(&mut app);
    assert!(
        [
            "1 new commit on origin/trunk",
            "2 files",
            "Pull",
            "Show changes"
        ]
        .iter()
        .all(|text| shown.iter().any(|t| t == text)),
        "{shown:?}"
    );
    assert!(
        !shown
            .iter()
            .any(|t| t == "Commit your changes before you pull."),
        "{shown:?}"
    );
    // stays, whatever else is drawn, until it is answered: Pull is the palette's
    assert!(app.git_ui.incoming);
    let mut acts = vec![];
    assert!(click_label(&ctx, "Pull", |ui| app.incoming_ui(
        &ui.ctx().clone(),
        main,
        &p,
        &mut acts
    )));
    assert!(matches!(&acts[..], [Act::Cmd(Command::GitPull)]) && !app.git_ui.incoming);

    // a change here: no pull can begin, and what to do first is said in its place
    fs::write(vault.0.join("Theirs.md"), "mine\n").unwrap();
    reread(&mut app, &woken, |app| {
        app.chip() == Some(Chip::Behind(1, true))
    });
    announce(&mut app);
    let shown = texts(&mut app);
    assert!(
        shown
            .iter()
            .any(|t| t == "Commit your changes before you pull.")
            && !shown.iter().any(|t| t == "Pull")
            && shown.iter().any(|t| t == "2 files · 1 also changed here"),
        "{shown:?}"
    );
    let mut acts = vec![];
    assert!(click_label(&ctx, "Show changes", |ui| app.incoming_ui(
        &ui.ctx().clone(),
        main,
        &p,
        &mut acts
    )));
    assert!(matches!(&acts[..], [Act::RightView(RightView::Git)]) && !app.git_ui.incoming);

    // nothing waits any more (merged by other means): closed by itself
    announce(&mut app);
    assert!(!texts(&mut app).is_empty());
    fs::write(vault.0.join("Theirs.md"), "before\n").unwrap();
    app.run_cmd(Command::GitMerge);
    while app.core.git_doing().is_some() || behind(&app) != Some(0) {
        woken.wait();
        frame(&mut app);
    }
    assert!(texts(&mut app).is_empty() && !app.git_ui.incoming);

    // and with the vault
    announce(&mut app);
    app.git_ui.incoming = true;
    let other = repository("notice-other", &[("Welcome.md", "w\n")]);
    app.open_vault(other.0.clone());
    assert!(!app.git_ui.incoming && !app.git_ui.incoming_due);
}

/// The settings page of git turns the checks of the remote that come by themselves off and
/// on, and sets how many minutes lie between two of them.
#[test]
fn the_checks_of_the_remote_are_set_on_the_git_settings_page() {
    use notes_core::settings::Pref;
    let (_vault, app) = Vault::open("git-sync-settings", &[("Welcome.md", b"w\n")]);
    let (p, ctx) = (pal(true), egui::Context::default());
    let page: Vec<String> = painted(|ui| app.git_settings_ui(ui, &p, &mut vec![]))
        .into_iter()
        .map(|(text, _)| text)
        .collect();
    assert!(
        [
            "Check the remote in the background",
            "Minutes between checks",
            "5"
        ]
        .iter()
        .all(|text| page.iter().any(|t| t == text)),
        "{page:?}"
    );
    let mut acts = vec![];
    assert!(click_label(
        &ctx,
        "Check the remote in the background",
        |ui| app.git_settings_ui(ui, &p, &mut acts)
    ));
    assert!(
        matches!(
            &acts[..],
            [Act::Cmd(Command::SetPref(Pref::GitAutoFetch(false)))]
        ),
        "{}",
        acts.len()
    );
}
