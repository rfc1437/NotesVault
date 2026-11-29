//! Keys as the terminal delivers them, through the table (`keys::lookup`) to what the app
//! does and the commands the core runs.
use super::screens::FILES;
use super::*;
use crate::app::{Focus, Overlay, RightView};
use crate::keys::{Act, Ctx, KEYS, lookup};
use notes_core::workspace::Tab;
use std::path::Path;

fn note(rel: &str) -> Tab {
    Tab::Note(rel.into())
}

/// The tree: folders open and close (`Enter`, `h`, `l`), the selection moves, a note opens
/// in the tab shown (`Enter`, the focus going to it) or in a new one (`t`).
#[test]
fn the_tree_opens_folders_and_notes() {
    let (_d, mut app) = app("tree", FILES, 100, 30);
    let names = |app: &App| app.tree_rows().iter().map(|r| r.name.clone()).collect::<Vec<_>>();
    assert_eq!(names(&app), ["Projects", "Deep", "Inner", "Plan", "Board", "data", "Library", "Other", "Pic", "Report", "Sample", "Song", "Welcome"]);
    typ(&mut app, "<Tab>");
    assert_eq!(app.focus, Focus::Tree);
    typ(&mut app, "<Enter>");
    assert!(app.collapsed.contains(Path::new("Projects")) && names(&app).len() == 10);
    typ(&mut app, "lj"); // open again, down to Deep
    assert_eq!(app.tree_sel.as_deref(), Some(Path::new("Projects/Deep")));
    typ(&mut app, "hh"); // Deep closes, then up to its folder
    assert_eq!((app.tree_sel.as_deref(), names(&app).len()), (Some(Path::new("Projects")), 12));
    typ(&mut app, "Gkk<Enter>");
    assert_eq!((app.core.ws.tab(), app.core.ws.tabs.len(), app.focus), (note("Sample.md"), 1, Focus::Main));
    typ(&mut app, "<Tab>kkkt");
    assert_eq!((app.core.ws.tab(), app.core.ws.tabs.len()), (note("Other.md"), 2));
    // a file only another program could open is not handed to one: the user is told
    typ(&mut app, "<Tab>gjjjj");
    assert_eq!(app.tree_sel.as_deref(), Some(Path::new("data.zip")));
    typ(&mut app, "<Enter>");
    let m = app.msg.clone().expect("a message");
    assert!(m.error && m.text.contains("data.zip"), "{m:?}");
    assert_eq!((app.core.ws.tab(), app.focus), (note("Other.md"), Focus::Tree));
}

/// Tabs: next and previous (`]`, `[`), closed (`Ctrl-w`), and back and forward through the
/// history (`H`, `L`, `Alt-←`, `Alt-→`).
#[test]
fn tabs_and_history_follow_the_keys() {
    let (_d, mut app) = app("tabkeys", FILES, 100, 30);
    app.run(Command::Open { rel: "Sample.md".into(), new_tab: true });
    app.run(Command::Open { rel: "Other.md".into(), new_tab: false });
    assert_eq!((app.core.ws.active, app.core.ws.tab()), (1, note("Other.md")));
    typ(&mut app, "]");
    assert_eq!(app.core.ws.active, 0);
    typ(&mut app, "[");
    assert_eq!(app.core.ws.active, 1);
    typ(&mut app, "H");
    assert_eq!(app.core.ws.tab(), note("Sample.md"));
    typ(&mut app, "<A-Right>");
    assert_eq!(app.core.ws.tab(), note("Other.md"));
    typ(&mut app, "<A-Left>L");
    assert_eq!(app.core.ws.tab(), note("Other.md"));
    typ(&mut app, "<C-w>");
    assert_eq!((app.core.ws.tabs.len(), app.core.ws.tab()), (1, note("Welcome.md")));
}

/// In a note `n` and `N` go from link to link (scrolling to each), `Enter` follows it; a link
/// to a heading shows the heading at the top (`Effect::ShowLine`).
#[test]
fn links_are_moved_to_and_followed() {
    let long = format!("# Top\n\n{}## Part\n\nhere\n{}", "line\n".repeat(30), "more\n".repeat(30));
    let files = [("Welcome.md", "See [[Long#Part]], [[Long]] and [web](https://example.org).\n"), ("Long.md", long.as_str())];
    let (_d, mut app) = app("links", &files, 80, 12);
    typ(&mut app, "<Enter>");
    assert!(app.msg.as_ref().is_some_and(|m| m.text.contains("Move to a link or a task first")));
    typ(&mut app, "nnn");
    assert_eq!(app.view().link, Some(2));
    typ(&mut app, "<Enter>");
    assert!(app.msg.as_ref().is_some_and(|m| m.text.contains("https://example.org")), "a web link is shown, not opened");
    typ(&mut app, "nN"); // round to the first, back to the last, back again
    typ(&mut app, "N");
    assert_eq!(app.view().link, Some(1));
    typ(&mut app, "N<Enter>");
    assert_eq!(app.core.ws.tab(), note("Long.md"));
    let page = app.page().unwrap();
    let row = page.row_of(app.core.vault.note(Path::new("Long.md")).unwrap().headings[1].2);
    assert_eq!(app.view().scroll, row);
    assert!(screen(&app).lines().nth(2).unwrap().contains("Part"), "{}", screen(&app));
    // scrolling
    typ(&mut app, "gjj");
    assert_eq!(app.view().scroll, 2);
    typ(&mut app, "G");
    let max = page.lines.len() - app.main_size().1;
    assert_eq!(app.view().scroll, max);
    typ(&mut app, "<C-u>");
    assert_eq!(app.view().scroll, max - app.main_size().1 / 2);
    typ(&mut app, "jjjjjjjjjjjjjjjjjjjj");
    assert_eq!(app.view().scroll, max, "not past the end");
    // each tab keeps where it is
    typ(&mut app, "H");
    assert_eq!((app.core.ws.tab(), app.view().scroll), (note("Welcome.md"), 0));
}

/// The right sidebar: backlinks of the note, opened with `Enter`; the outline (`h` from the
/// backlinks, or `O`), whose `Enter` scrolls the note to the heading.
#[test]
fn the_right_sidebar_lists_backlinks_and_the_outline() {
    let (_d, mut app) = app("right", FILES, 120, 14);
    app.run(Command::Open { rel: "Sample.md".into(), new_tab: false });
    typ(&mut app, "B");
    assert_eq!((app.right, app.focus, app.right_view), (true, Focus::Right, RightView::Backlinks));
    assert_eq!(app.backlinks().iter().map(|b| b.0.as_str()).collect::<Vec<_>>(), ["Other", "Welcome"]);
    assert!(screen(&app).contains("Linked mentions  2"));
    typ(&mut app, "h");
    assert_eq!(app.right_view, RightView::Outline);
    typ(&mut app, "j<Enter>");
    let row = app.page().unwrap().row_of(app.outline()[1].2);
    assert!(row > 0 && app.view().scroll == row.min(app.page().unwrap().lines.len() - app.main_size().1));
    typ(&mut app, "l<Enter>");
    assert_eq!(app.core.ws.tab(), note("Other.md"));
    typ(&mut app, "O");
    assert_eq!((app.right, app.right_view), (true, RightView::Outline));
    typ(&mut app, "O");
    assert!(!app.right && app.focus == Focus::Main);
    typ(&mut app, "F");
    assert!(!app.left);
    typ(&mut app, "<C-b>");
    assert!(app.left && app.focus == Focus::Tree);
    typ(&mut app, "<Esc>");
    assert_eq!(app.focus, Focus::Main);
}

/// `?` shows every binding of the table the keys are looked up in; keys go to the help while
/// it is shown (`q` closes it, it does not quit).
#[test]
fn the_help_lists_the_key_table() {
    let (_d, mut app) = app("help", FILES, 100, 200);
    typ(&mut app, "?");
    assert_eq!(app.overlay, Some(Overlay::Help { scroll: 0 }));
    let s = screen(&app);
    for b in KEYS {
        assert!(s.contains(b.help), "{} is not in the help", b.help);
    }
    assert!(s.contains("Ctrl-w / x") && s.contains("Close current tab"));
    assert!(s.contains("Esc, q or ? closes"), "the title tells how to close it");
    typ(&mut app, "jj");
    assert_eq!(app.overlay, Some(Overlay::Help { scroll: 2 }));
    typ(&mut app, "q");
    assert!(app.overlay.is_none() && !app.quit);
    for k in ["?", "<Esc>"] {
        typ(&mut app, "?");
        typ(&mut app, k);
        assert!(app.overlay.is_none() && !app.quit);
    }
}

/// A key is looked up in the focused panel, then everywhere; a letter matches whether or not
/// the terminal reports Shift with it; a key let go is nothing.
#[test]
fn the_table_is_looked_up_as_the_terminal_reports_keys() {
    let k = |code, mods| key(code, mods);
    assert_eq!(lookup(Ctx::Main, &k(KeyCode::Char('G'), KeyModifiers::SHIFT)), Some(Act::Bottom));
    assert_eq!(lookup(Ctx::Main, &k(KeyCode::Char('G'), KeyModifiers::NONE)), Some(Act::Bottom));
    assert_eq!(lookup(Ctx::Tree, &k(KeyCode::Char('?'), KeyModifiers::SHIFT)), Some(Act::Help));
    assert_eq!(lookup(Ctx::Main, &k(KeyCode::BackTab, KeyModifiers::SHIFT)), Some(Act::FocusPrev));
    assert_eq!(lookup(Ctx::Tree, &k(KeyCode::Char('j'), KeyModifiers::NONE)), Some(Act::Down));
    assert_eq!(lookup(Ctx::Help, &k(KeyCode::Char('x'), KeyModifiers::NONE)), None, "the help takes no other keys");
    let mut up = k(KeyCode::Char('q'), KeyModifiers::NONE);
    up.kind = KeyEventKind::Release;
    assert_eq!(lookup(Ctx::Main, &up), None);
    // no key is bound twice in one place
    for (i, a) in KEYS.iter().enumerate() {
        assert!(!KEYS[..i].iter().any(|b| b.ctx == a.ctx && b.code == a.code && b.mods == a.mods), "{:?} twice", a.code);
    }
}

/// `q` saves and leaves: the session (the tabs) is in the settings the window reads.
#[test]
fn quitting_saves_the_session() {
    let (d, mut app) = app("quit", FILES, 100, 20);
    app.core.store = Some(notes_core::settings::Store::at(d.0.join("data")));
    app.run(Command::Open { rel: "Sample.md".into(), new_tab: true });
    typ(&mut app, "q");
    assert!(app.quit);
    let saved = fs::read_to_string(d.0.join("data/settings.json")).unwrap();
    assert!(saved.contains("Sample.md") && saved.contains("Welcome.md"), "{saved}");
}

/// The mouse: a click in the tree opens what it hits, the wheel scrolls the note, a click on
/// a tab shows it.
#[test]
fn the_mouse_clicks_and_scrolls() {
    let long = "line\n".repeat(80);
    let (_d, mut app) = app("mouse", &[("Welcome.md", "w"), ("Long.md", long.as_str())], 80, 12);
    // the tree: row 3 of the screen is its first row, Long
    app.apply(Act::Click(4, 3));
    assert_eq!((app.core.ws.tab(), app.focus), (note("Long.md"), Focus::Main));
    app.apply(Act::Wheel { x: 40, y: 6, down: true });
    assert_eq!(app.view().scroll, 3);
    app.run(Command::Open { rel: "Welcome.md".into(), new_tab: true });
    app.apply(Act::Click(2, 0));
    assert_eq!(app.core.ws.tab(), note("Long.md"));
}

use notes_core::command::Command;
