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
    app.run(Command::SetText { rel: "Welcome.md".into(), text: "typed".into() });
    app.tick(Instant::now());
    assert!(app.deadline().is_some_and(|t| t <= Instant::now() + AUTOSAVE));
    app.tick(Instant::now() + AUTOSAVE * 3);
    assert_eq!(fs::read_to_string(d.vault().join("Welcome.md")).unwrap(), "typed");
    app.apply(crate::keys::Act::Save);
    assert_eq!(app.msg.as_ref().map(|m| m.text.as_str()), Some("All saved."));
    let until = app.msg.as_ref().and_then(|m| m.until).unwrap();
    app.tick(until + Duration::from_millis(1));
    assert!(app.msg.is_none());
}

/// A folder renamed: the folders closed and the row selected in the tree follow it.
#[test]
fn a_move_is_followed_by_the_tree() {
    let (_d, mut app) = app("moved", FILES, 100, 20);
    app.collapsed.insert("Projects/Deep".into());
    app.tree_sel = Some("Projects/Plan.md".into());
    app.run(Command::Rename { rel: "Projects".into(), name: "Work".into() });
    assert!(app.collapsed.contains(Path::new("Work/Deep")), "{:?}", app.collapsed);
    assert_eq!(app.tree_sel.as_deref(), Some(Path::new("Work/Plan.md")));
    assert!(app.tree_rows().iter().any(|r| r.name == "Work"));
}

/// The vault read again: what is gone leaves the tree's selection; another vault leaves
/// nothing of what was shown of the last one.
#[test]
fn rescans_and_another_vault_reset_what_is_gone() {
    let (d, mut app) = app("rescan", FILES, 100, 20);
    app.tree_sel = Some("Report.pdf".into());
    app.views.insert(12345, crate::app::View { tab: Tab::Empty, scroll: 3, link: None });
    fs::remove_file(d.vault().join("Report.pdf")).unwrap();
    let fx = app.core.rescan(&mut app.docs);
    assert!(fx.contains(&Effect::Rescanned));
    app.take_in(fx);
    assert!(app.tree_sel.is_none() && !app.views.contains_key(&12345));

    let other = d.0.join("W");
    fs::create_dir_all(&other).unwrap();
    fs::write(other.join("Only.md"), "only").unwrap();
    app.collapsed.insert("Projects".into());
    app.tree_sel = Some("Sample.md".into());
    app.run(Command::SwitchVault(other));
    *app.core.vault.watch_mut() = None;
    assert!(app.collapsed.is_empty() && app.tree_sel.is_none());
    assert_eq!(app.core.ws.tab(), Tab::Note("Only.md".into()));
    assert!(screen(&app).contains("Only"));
}

/// A line of another note than the one shown is not scrolled to.
#[test]
fn a_line_of_another_note_is_not_shown() {
    let (_d, mut app) = app("showline", FILES, 100, 20);
    app.take_in(vec![Effect::ShowLine { rel: "Other.md".into(), line: 4 }]);
    assert_eq!(app.view().scroll, 0);
}

/// The right sidebar hidden (as it starts): an edit does not search the vault for the notes
/// that name the one shown, which only its list of backlinks tells. Its selection is put
/// on its list as it is shown, and while it is shown as the list gets shorter.
#[test]
fn a_hidden_right_sidebar_costs_an_edit_nothing() {
    use notes_core::test_hooks::MENTION_SCANS;
    let files = [("Welcome.md", "text\n"), ("Other.md", "Welcome back"), ("Third.md", "a welcome word")];
    let (_d, mut app) = app("hiddenright", &files, 100, 20);
    assert!(!app.right);
    MENTION_SCANS.set(0);
    typ(&mut app, "ione two<Esc>dwu");
    app.run(Command::SetText { rel: "Third.md".into(), text: "a welcome word, twice welcome".into() });
    app.take_in(vec![Effect::Rescanned]);
    let _ = screen(&app);
    assert_eq!(MENTION_SCANS.get(), 0, "nothing of the hidden sidebar is worked out");
    assert_eq!(app.core.vault.note(Path::new("Welcome.md")).unwrap().text, "one twotext\n");

    // shown: the selection is on an entry of its list, wherever it was left
    app.right_sel = 9;
    app.apply(crate::keys::Act::ToggleRight);
    assert!(app.right);
    assert_eq!(app.right_sel, 1, "the last of Other and Third");
    assert!(MENTION_SCANS.get() >= 1);
    assert!(screen(&app).contains("Unlinked mentions  2"));
    // and stays on it when the list gets shorter under it
    app.run(Command::SetText { rel: "Third.md".into(), text: "no word of it".into() });
    assert_eq!(app.right_sel, 0);
    // hidden again, it is left alone again
    app.apply(crate::keys::Act::ToggleRight);
    assert!(!app.right);
    let scans = MENTION_SCANS.get();
    app.right_sel = 5;
    app.run(Command::SetText { rel: "Other.md".into(), text: "nothing".into() });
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
    let files = [("Welcome.md", "text\n"), ("Other.md", "Welcome back"), ("Third.md", "a welcome word")];
    let edit = |app: &mut App, what: &str| {
        MENTION_SCANS.set(0);
        typ(app, "ione<Esc>dwu");
        app.run(Command::SetText { rel: "Third.md".into(), text: format!("a welcome word, {what}") });
        let _ = screen(app);
        assert_eq!(MENTION_SCANS.get(), 0, "{what}: nothing of the sidebar out of sight is worked out");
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
    assert_eq!((app.focus, app.right_shown(), app.right_sel), (Focus::Right, true, 1), "shown by the focus");
    assert!(MENTION_SCANS.get() >= 1);
    // while in sight it follows its list
    app.run(Command::SetText { rel: "Third.md".into(), text: "no word of it".into() });
    assert_eq!(app.right_sel, 0);

    // medium: one sidebar beside the note, the left one unless the right one has the focus
    app.run(Command::SetText { rel: "Third.md".into(), text: "a welcome word".into() });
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
    assert_eq!(app.right_sel_in(&app.right_rows()), 1, "drawn on the last entry");
    app.focus = Focus::Right;
    app.apply(crate::keys::Act::Up);
    assert_eq!(app.right_sel, 0, "up from the last entry, not from the ninth");
}
