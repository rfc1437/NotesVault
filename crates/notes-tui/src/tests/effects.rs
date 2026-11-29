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
    let fx = app.core.rescan(&mut ());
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
