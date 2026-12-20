//! What came of the core's calls, taken in (`App::take_in`): what the terminal keeps beside
//! the core follows the vault.
use super::screens::FILES;
use super::*;
use notes_core::command::Command;
use notes_core::vault::{AUTOSAVE, Effect};
use notes_core::workspace::Tab;
use std::path::Path;
use std::time::{Duration, Instant};

/// A deadline of the core wakes the loop (`deadline`); a pending edit is saved by the tick
/// that comes then, and a note in the status bar goes by itself.
#[test]
fn deadlines_wake_the_loop_and_saves_follow() {
    let (d, mut app) = app("wake", FILES, 100, 20);
    assert_eq!(app.deadline(), None);
    app.run(Command::SetText {
        rel: "Welcome.md".into(),
        text: "typed".into(),
    });
    app.tick(Instant::now());
    assert!(
        app.deadline()
            .is_some_and(|t| t <= Instant::now() + AUTOSAVE)
    );
    app.tick(Instant::now() + AUTOSAVE * 3);
    assert_eq!(
        fs::read_to_string(d.vault().join("Welcome.md")).unwrap(),
        "typed"
    );
    app.apply(crate::keys::Act::Save);
    assert_eq!(
        app.msg.as_ref().map(|m| m.text.as_str()),
        Some("All saved.")
    );
    let until = app.msg.as_ref().and_then(|m| m.until).unwrap();
    app.tick(until + Duration::from_millis(1));
    assert!(app.msg.is_none());
}

/// The links a rename rewrote are written in the turns of the loop after it: the status line
/// says how many are left meanwhile, and the loop is woken at once for them.
#[test]
fn the_links_a_rename_rewrote_are_told_while_they_are_written() {
    let files = [("Hub.md", "hub"), ("A.md", "[[Hub]]"), ("B.md", "[[Hub]]")];
    let (d, mut app) = app("relinks", &files, 100, 20);
    app.run(Command::Rename {
        rel: "Hub.md".into(),
        name: "Center".into(),
    });
    app.msg = None;
    assert!(
        screen(&app).contains("Updating links… (2 left)"),
        "{}",
        screen(&app)
    );
    assert_eq!(
        fs::read_to_string(d.vault().join("A.md")).unwrap(),
        "[[Hub]]"
    );
    notes_core::test_hooks::RELINKS_PER_TICK.set(Some(1));
    app.tick(Instant::now());
    assert!(app.deadline().is_some_and(|t| t <= Instant::now()));
    assert!(screen(&app).contains("Updating links… (1 left)"));
    app.tick(Instant::now());
    notes_core::test_hooks::RELINKS_PER_TICK.set(Some(4));
    assert!(!screen(&app).contains("Updating links"), "{}", screen(&app));
    for f in ["A.md", "B.md"] {
        assert_eq!(fs::read_to_string(d.vault().join(f)).unwrap(), "[[Center]]");
    }
}

/// A folder renamed: the folders closed and the row selected in the tree follow it.
#[test]
fn a_move_is_followed_by_the_tree() {
    let (_d, mut app) = app("moved", FILES, 100, 20);
    app.core.ws.collapsed.insert("Projects/Deep".into());
    app.tree_sel = Some("Projects/Plan.md".into());
    app.run(Command::Rename {
        rel: "Projects".into(),
        name: "Work".into(),
    });
    assert!(
        app.core.ws.collapsed.contains(Path::new("Work/Deep")),
        "{:?}",
        app.core.ws.collapsed
    );
    assert_eq!(app.tree_sel.as_deref(), Some(Path::new("Work/Plan.md")));
    assert!(app.tree_rows().iter().any(|r| r.name == "Work"));
}

/// The vault read again: what is gone leaves the tree's selection; another vault leaves
/// nothing of what was shown of the last one.
#[test]
fn rescans_and_another_vault_reset_what_is_gone() {
    let (d, mut app) = app("rescan", FILES, 100, 20);
    app.tree_sel = Some("Report.pdf".into());
    app.views.insert(
        12345,
        crate::app::View {
            tab: Tab::Empty,
            scroll: 3,
            link: None,
        },
    );
    fs::remove_file(d.vault().join("Report.pdf")).unwrap();
    let fx = app.core.rescan(&mut app.docs);
    assert!(fx.contains(&Effect::Rescanned));
    app.take_in(fx);
    assert!(app.tree_sel.is_none() && !app.views.contains_key(&12345));

    let other = d.0.join("W");
    fs::create_dir_all(&other).unwrap();
    fs::write(other.join("Only.md"), "only").unwrap();
    app.core.ws.collapsed.insert("Projects".into());
    app.tree_sel = Some("Sample.md".into());
    app.run(Command::SwitchVault(other));
    *app.core.vault.watch_mut() = None;
    assert!(app.core.ws.collapsed.is_empty() && app.tree_sel.is_none());
    assert_eq!(app.core.ws.tab(), Tab::Note("Only.md".into()));
    assert!(screen(&app).contains("Only"));
}

/// A line of another note than the one shown is not scrolled to.
#[test]
fn a_line_of_another_note_is_not_shown() {
    let (_d, mut app) = app("showline", FILES, 100, 20);
    app.take_in(vec![Effect::ShowLine {
        rel: "Other.md".into(),
        line: 4,
    }]);
    assert_eq!(app.view().scroll, 0);
}

/// The right sidebar hidden (as it starts): an edit does not search the vault for the notes
/// that name the one shown, which only its list of backlinks tells. Its selection is put
/// on its list as it is shown, and while it is shown as the list gets shorter.
#[test]
fn a_hidden_right_sidebar_costs_an_edit_nothing() {
    use notes_core::test_hooks::MENTION_SCANS;
    let files = [
        ("Welcome.md", "text\n"),
        ("Other.md", "Welcome back"),
        ("Third.md", "a welcome word"),
    ];
    let (_d, mut app) = app("hiddenright", &files, 100, 20);
    assert!(!app.right);
    MENTION_SCANS.set(0);
    typ(&mut app, "ione two<Esc>dwu");
    app.run(Command::SetText {
        rel: "Third.md".into(),
        text: "a welcome word, twice welcome".into(),
    });
    app.take_in(vec![Effect::Rescanned]);
    let _ = screen(&app);
    assert_eq!(
        MENTION_SCANS.get(),
        0,
        "nothing of the hidden sidebar is worked out"
    );
    assert_eq!(
        app.core.vault.note(Path::new("Welcome.md")).unwrap().text,
        "one twotext\n"
    );

    // shown: the selection is on an entry of its list, wherever it was left
    app.right_sel = 9;
    app.apply(crate::keys::Act::ToggleRight);
    assert!(app.right);
    assert_eq!(app.right_sel, 1, "the last of Other and Third");
    assert!(MENTION_SCANS.get() >= 1);
    assert!(screen(&app).contains("Unlinked mentions  2"));
    // and stays on it when the list gets shorter under it
    app.run(Command::SetText {
        rel: "Third.md".into(),
        text: "no word of it".into(),
    });
    assert_eq!(app.right_sel, 0);
    // hidden again, it is left alone again
    app.apply(crate::keys::Act::ToggleRight);
    assert!(!app.right);
    let scans = MENTION_SCANS.get();
    app.right_sel = 5;
    app.run(Command::SetText {
        rel: "Other.md".into(),
        text: "nothing".into(),
    });
    assert_eq!((MENTION_SCANS.get(), app.right_sel), (scans, 5));
    app.apply(crate::keys::Act::ToggleRight);
    assert_eq!(app.right_sel, 0);
}

/// The right sidebar switched on but given no room by the layout (a narrow terminal showing
/// the editor, a medium one showing the left sidebar) costs an edit nothing either; its
/// selection is on its list as soon as it is in sight again: by the focus, by the size of
/// the terminal, by a click, and when it is drawn or moved in whatever brought it back.
#[test]
fn a_right_sidebar_out_of_sight_costs_an_edit_nothing() {
    use crate::app::Focus;
    use crate::draw::{NARROW, WIDE};
    use notes_core::test_hooks::MENTION_SCANS;
    let files = [
        ("Welcome.md", "text\n"),
        ("Other.md", "Welcome back"),
        ("Third.md", "a welcome word"),
    ];
    let edit = |app: &mut App, what: &str| {
        MENTION_SCANS.set(0);
        typ(app, "ione<Esc>dwu");
        app.run(Command::SetText {
            rel: "Third.md".into(),
            text: format!("a welcome word, {what}"),
        });
        let _ = screen(app);
        assert_eq!(
            MENTION_SCANS.get(),
            0,
            "{what}: nothing of the sidebar out of sight is worked out"
        );
    };
    // narrow: one panel, the one with the focus
    let (_d, mut app) = app("unseenright", &files, NARROW - 10, 20);
    app.apply(crate::keys::Act::ToggleRight);
    assert!(app.right && app.right_shown() && app.focus == Focus::Right);
    app.focus = Focus::Main;
    assert!(app.right && !app.right_shown());
    app.right_sel = 9;
    edit(&mut app, "narrow");
    assert_eq!(app.right_sel, 9, "left alone");
    typ(&mut app, "<Esc><Esc>");
    app.key(key(KeyCode::Tab, KeyModifiers::NONE));
    assert_eq!(
        (app.focus, app.right_shown(), app.right_sel),
        (Focus::Right, true, 1),
        "shown by the focus"
    );
    assert!(MENTION_SCANS.get() >= 1);
    // while in sight it follows its list
    app.run(Command::SetText {
        rel: "Third.md".into(),
        text: "no word of it".into(),
    });
    assert_eq!(app.right_sel, 0);

    // medium: one sidebar beside the note, the left one unless the right one has the focus
    app.run(Command::SetText {
        rel: "Third.md".into(),
        text: "a welcome word".into(),
    });
    app.focus = Focus::Main;
    app.resize(WIDE - 10, 20);
    (app.left, app.right) = (true, true);
    assert!(!app.right_shown() && app.areas().is_some_and(|a| a.left.is_some()));
    app.right_sel = 9;
    edit(&mut app, "medium");
    assert_eq!(app.right_sel, 9);
    // shown by the size of the terminal
    app.resize(WIDE + 20, 20);
    assert_eq!((app.right_shown(), app.right_sel), (true, 1));
    // out of sight and back in a way that tells nobody (the fields set, as a saved layout
    // sets them): drawn on its list, and moved in from it
    app.resize(WIDE - 10, 20);
    app.right_sel = 9;
    edit(&mut app, "medium again");
    app.left = false;
    assert!(app.right_shown());
    let s = screen(&app);
    assert!(s.contains("Unlinked mentions"), "{s}");
    assert_eq!(
        app.right_sel_in(&app.right_rows()),
        1,
        "drawn on the last entry"
    );
    app.focus = Focus::Right;
    app.apply(crate::keys::Act::Up);
    assert_eq!(
        app.right_sel, 0,
        "up from the last entry, not from the ninth"
    );
}

/// What the watcher thread reported of `rel`, taken by the loop's next turns: the first
/// waits for the burst to settle, the second reads the file.
pub(super) fn changed_outside(app: &mut App, rel: &str) {
    use notes_core::watch::SETTLE;
    let abs = app.core.vault.root.clone().unwrap().join(rel);
    app.core
        .vault
        .watch()
        .as_ref()
        .unwrap()
        .queue()
        .lock()
        .unwrap()
        .push(abs);
    app.tick(Instant::now());
    assert!(
        app.deadline().is_some(),
        "the loop looks again once the burst has settled"
    );
    app.core
        .vault
        .watch_mut()
        .as_mut()
        .unwrap()
        .pending_mut()
        .values_mut()
        .for_each(|at| *at -= SETTLE);
    app.tick(Instant::now());
}

/// A canvas or a base no tab holds, embedded in the note shown, is changed by another
/// program: the turn of the loop that reads the change draws the note again, without a key.
/// A turn that finds nothing draws nothing.
#[test]
fn an_embedded_canvas_or_base_changed_outside_is_drawn_without_a_key() {
    let canvas = |text: &str| {
        format!(
            r#"{{"nodes":[{{"type":"text","id":"1","text":"{text}","x":0,"y":0,"width":70,"height":80}}],"edges":[]}}"#
        )
    };
    let base =
        |view: &str| format!("views:\n  - type: table\n    name: {view}\n    order: [file.name]\n");
    let files = [
        ("Welcome.md", "![[Board.canvas]]\n\n![[L.base]]\n"),
        ("Board.canvas", &canvas("before")),
        ("L.base", &base("First")),
    ];
    let (d, mut app) = app("watchembed", &files.map(|(f, t)| (f, t as &str)), 100, 30);
    app.left = false;
    // (without git, which reads the folder again a while after a change and asks for a turn
    // to do so, `notes_core::git::SETTLE`: no turn of this test is one of those)
    app.core.git = None;
    // (a watch of a folder nothing happens in: the test reports what the system would)
    fs::create_dir_all(d.0.join("idle")).unwrap();
    *app.core.vault.watch_mut() =
        Some(notes_core::watch::Watch::new(&d.0.join("idle"), || {}).unwrap());
    let s = screen(&app);
    assert!(s.contains("│ before") && s.contains(" First"), "{s}");
    let idle = |app: &mut App| {
        app.dirty = false;
        app.wake_at = None;
        app.tick(Instant::now());
        assert!(
            !app.dirty && app.deadline().is_none(),
            "an idle turn draws nothing and asks for no other"
        );
    };
    idle(&mut app);

    fs::write(d.vault().join("Board.canvas"), canvas("after")).unwrap();
    changed_outside(&mut app, "Board.canvas");
    assert!(app.dirty, "the canvas is drawn again");
    let s = screen(&app);
    assert!(s.contains("│ after") && !s.contains("│ before"), "{s}");
    idle(&mut app);

    fs::write(d.vault().join("L.base"), base("Second")).unwrap();
    changed_outside(&mut app, "L.base");
    assert!(app.dirty, "the base is drawn again");
    let s = screen(&app);
    assert!(s.contains(" Second") && !s.contains(" First"), "{s}");
    idle(&mut app);
}

/// The search of the left sidebar switched on with a query, but given no room by the layout
/// (a narrow terminal showing the note, a medium one showing the right sidebar): an edit does
/// not search the vault again. Its selection is on its list as soon as it is in sight again:
/// by the focus, by the size of the terminal, and when it is drawn or moved in whatever
/// brought it back.
#[test]
fn a_search_out_of_sight_costs_an_edit_nothing() {
    use crate::app::{Focus, LeftView};
    use crate::draw::{NARROW, WIDE};
    use notes_core::test_hooks::LINE_SEARCHES;
    let files = [
        ("Welcome.md", "text\n"),
        ("A.md", "needle\n"),
        ("B.md", "needle\n"),
        ("C.md", "needle\n"),
    ];
    let results = |app: &App| app.search_rows().iter().filter(|r| r.go.is_some()).count();
    // narrow: one panel, the one with the focus
    let (_d, mut app) = app("unseensearch", &files, NARROW - 10, 20);
    typ(&mut app, "Sneedle<Enter>G");
    assert!(app.search_shown() && (app.left_view, app.search_sel) == (LeftView::Search, 5));
    typ(&mut app, "<Esc>");
    assert!(app.focus == Focus::Main && app.left && !app.search_shown());
    LINE_SEARCHES.set(0);
    typ(&mut app, "ione two<Esc>dwu");
    app.run(Command::SetText {
        rel: "C.md".into(),
        text: "nothing".into(),
    });
    app.tick(Instant::now());
    let _ = screen(&app);
    assert_eq!(
        LINE_SEARCHES.get(),
        0,
        "narrow: nothing of the search out of sight is worked out"
    );
    assert_eq!(app.search_sel, 5, "left alone");
    typ(&mut app, "<Esc><Esc>");
    app.key(key(KeyCode::Tab, KeyModifiers::NONE));
    assert_eq!(
        (app.focus, app.search_shown(), app.search_sel),
        (Focus::Tree, true, 3),
        "shown by the focus"
    );
    assert!(LINE_SEARCHES.get() >= 1);
    // while in sight it follows its list
    app.run(Command::SetText {
        rel: "B.md".into(),
        text: "nothing".into(),
    });
    assert_eq!(app.search_sel, 1);

    // medium: one sidebar, the right one while it has the focus
    let (_d, mut app) = crate::tests::app("unseensearch-medium", &files, WIDE - 10, 20);
    typ(&mut app, "Sneedle<Enter>G<Esc>");
    app.apply(crate::keys::Act::ToggleRight);
    assert!(
        app.left
            && app.right
            && app.focus == Focus::Right
            && !app.search_shown()
            && app.search_sel == 5
    );
    LINE_SEARCHES.set(0);
    app.run(Command::SetText {
        rel: "C.md".into(),
        text: "nothing".into(),
    });
    app.run(Command::SetText {
        rel: "Welcome.md".into(),
        text: "typed\n".into(),
    });
    app.tick(Instant::now());
    let _ = screen(&app);
    assert_eq!(
        (LINE_SEARCHES.get(), app.search_sel),
        (0, 5),
        "medium: left alone"
    );
    // room for both: shown by the size
    app.resize(WIDE + 20, 20);
    assert_eq!(
        (app.search_shown(), app.search_sel),
        (true, 3),
        "shown by the size"
    );
    // brought back by something else than a key, the mouse or the size: drawn and moved in
    // on the list it has
    app.resize(WIDE - 10, 20);
    app.run(Command::SetText {
        rel: "B.md".into(),
        text: "nothing".into(),
    });
    assert_eq!(
        (app.search_shown(), app.search_sel, results(&app)),
        (false, 3, 2)
    );
    app.focus = Focus::Tree;
    let b = buffer(&app);
    // (what was searched for is marked in every line found; the blanks before it only in the one selected)
    let (x, y) = find(&b, "  needle").expect("the last result on the screen");
    assert!(
        b[(x, y)]
            .modifier
            .contains(ratatui::style::Modifier::REVERSED),
        "the last result is the one selected"
    );
    assert_eq!(app.selected().as_deref(), Some(Path::new("A.md")));
    app.apply(crate::keys::Act::Up);
    assert_eq!(app.search_sel, 0);
}
