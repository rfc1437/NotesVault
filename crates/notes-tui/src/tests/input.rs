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
    let names = |app: &App| {
        app.tree_rows()
            .iter()
            .map(|r| r.name.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        names(&app),
        [
            "Projects", "Deep", "Inner", "Plan", "Board", "data", "Library", "Other", "Pic",
            "Report", "Sample", "Song", "Welcome"
        ]
    );
    typ(&mut app, "<Tab>");
    assert_eq!(app.focus, Focus::Tree);
    typ(&mut app, "<Enter>");
    assert!(app.core.ws.collapsed.contains(Path::new("Projects")) && names(&app).len() == 10);
    typ(&mut app, "lj"); // open again, down to Deep
    assert_eq!(app.tree_sel.as_deref(), Some(Path::new("Projects/Deep")));
    typ(&mut app, "hh"); // Deep closes, then up to its folder
    assert_eq!(
        (app.tree_sel.as_deref(), names(&app).len()),
        (Some(Path::new("Projects")), 12)
    );
    typ(&mut app, "Gkk<Enter>");
    assert_eq!(
        (app.core.ws.tab(), app.core.ws.tabs.len(), app.focus),
        (note("Sample.md"), 1, Focus::Main)
    );
    typ(&mut app, "<Tab>kkkt");
    assert_eq!(
        (app.core.ws.tab(), app.core.ws.tabs.len()),
        (note("Other.md"), 2)
    );
    // a file only another program could open is not handed to one: its tab says what it is
    typ(&mut app, "<Tab>ggjjjj");
    assert_eq!(app.tree_sel.as_deref(), Some(Path::new("data.zip")));
    typ(&mut app, "<Enter>");
    assert_eq!(
        (app.core.ws.tab(), app.core.ws.tabs.len(), app.focus),
        (Tab::File("data.zip".into()), 2, Focus::Main)
    );
    assert!(app.msg.as_ref().is_none_or(|m| !m.error), "{:?}", app.msg);
    let s = screen(&app);
    assert!(
        s.contains("data.zip") && s.contains("The terminal cannot show this yet."),
        "{s}"
    );
}

/// Tabs: next and previous (`]`, `[`, `gt`, `gT`), closed (`x`, `Ctrl-w c`), and back and
/// forward through the history (`H`, `L`, `Alt-←`, `Alt-→`).
#[test]
fn tabs_and_history_follow_the_keys() {
    let (_d, mut app) = app("tabkeys", FILES, 100, 30);
    app.run(Command::Open {
        rel: "Sample.md".into(),
        new_tab: true,
    });
    app.run(Command::Open {
        rel: "Other.md".into(),
        new_tab: false,
    });
    assert_eq!(
        (app.core.ws.active, app.core.ws.tab()),
        (1, note("Other.md"))
    );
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
    // vim's: gt, gT, round the end; from a list as from the note (a t alone opens in a new tab there)
    typ(&mut app, "gt");
    assert_eq!((app.core.ws.active, app.core.ws.tabs.len()), (0, 2));
    typ(&mut app, "<Tab>gT");
    assert_eq!(
        (app.core.ws.active, app.core.ws.tabs.len(), app.focus),
        (1, 2, Focus::Tree)
    );
    typ(&mut app, "<Esc><C-w>");
    assert_eq!(
        app.core.ws.tabs.len(),
        2,
        "Ctrl-w alone waits for the key after it"
    );
    typ(&mut app, "c");
    assert_eq!(
        (app.core.ws.tabs.len(), app.core.ws.tab()),
        (1, note("Welcome.md"))
    );
    app.run(Command::NewTab);
    typ(&mut app, "x");
    assert_eq!(app.core.ws.tabs.len(), 1);
}

/// In a note `n` and `N` go from link to link (scrolling to each), `Enter` follows it; a link
/// to a heading shows the heading at the top (`Effect::ShowLine`).
#[test]
fn links_are_moved_to_and_followed() {
    let long = format!(
        "# Top\n\n{}## Part\n\nhere\n{}",
        "line\n".repeat(30),
        "more\n".repeat(30)
    );
    let files = [
        (
            "Welcome.md",
            "See [[Long#Part]], [[Long]] and [web](https://example.org).\n",
        ),
        ("Long.md", long.as_str()),
    ];
    let (_d, mut app) = app("links", &files, 80, 12);
    typ(&mut app, "<Enter>");
    assert!(
        app.msg
            .as_ref()
            .is_some_and(|m| m.text.contains("Move to a link or a task first"))
    );
    typ(&mut app, "nnn");
    assert_eq!(app.view().link, Some(2));
    typ(&mut app, "<Enter>");
    assert!(
        app.msg
            .as_ref()
            .is_some_and(|m| m.text.contains("https://example.org")),
        "a web link is shown, not opened"
    );
    typ(&mut app, "nN"); // round to the first, back to the last, back again
    typ(&mut app, "N");
    assert_eq!(app.view().link, Some(1));
    typ(&mut app, "N<Enter>");
    assert_eq!(app.core.ws.tab(), note("Long.md"));
    let page = app.page().unwrap();
    let row = page.row_of(app.core.vault.note(Path::new("Long.md")).unwrap().headings[1].2);
    assert_eq!(app.view().scroll, row);
    assert!(
        screen(&app).lines().nth(2).unwrap().contains("Part"),
        "{}",
        screen(&app)
    );
    // scrolling
    typ(&mut app, "ggjj");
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
    assert_eq!(
        (app.core.ws.tab(), app.view().scroll),
        (note("Welcome.md"), 0)
    );
}

/// The right sidebar: backlinks of the note, opened with `Enter`; the outline (`h` from the
/// backlinks, or `O`), whose `Enter` scrolls the note to the heading.
#[test]
fn the_right_sidebar_lists_backlinks_and_the_outline() {
    let (_d, mut app) = app("right", FILES, 120, 14);
    app.run(Command::Open {
        rel: "Sample.md".into(),
        new_tab: false,
    });
    typ(&mut app, "B");
    assert_eq!(
        (app.right, app.focus, app.right_view),
        (true, Focus::Right, RightView::Backlinks)
    );
    assert_eq!(
        app.backlinks()
            .iter()
            .map(|b| b.0.as_str())
            .collect::<Vec<_>>(),
        ["Other", "Welcome"]
    );
    assert!(screen(&app).contains("Linked mentions  2"));
    // (the views before the first are the last ones, git's two; the outline is before those)
    typ(&mut app, "hhh");
    assert_eq!(app.right_view, RightView::Outline);
    typ(&mut app, "j<Enter>");
    let row = app.page().unwrap().row_of(app.outline()[1].2);
    assert!(
        row > 0
            && app.view().scroll == row.min(app.page().unwrap().lines.len() - app.main_size().1)
    );
    // (over git's views to the first again)
    typ(&mut app, "lll<Enter>");
    assert_eq!(app.core.ws.tab(), note("Other.md"));
    typ(&mut app, "O");
    assert_eq!((app.right, app.right_view), (true, RightView::Outline));
    typ(&mut app, "O");
    assert!(!app.right && app.focus == Focus::Main);
    typ(&mut app, "F");
    assert!(!app.left);
    typ(&mut app, "F");
    assert!(app.left && app.focus == Focus::Tree);
    typ(&mut app, "<Esc>");
    assert_eq!(app.focus, Focus::Main);
}

/// `?` shows every binding of the table the keys are looked up in; keys go to the help while
/// it is shown (`q` closes it, it does not quit).
#[test]
fn the_help_lists_the_key_table() {
    let (_d, mut app) = app("help", FILES, 100, 300);
    typ(&mut app, "?");
    assert_eq!(app.overlay, Some(Overlay::Help { scroll: 0 }));
    let s = screen(&app);
    for b in KEYS {
        assert!(s.contains(b.help), "{} is not in the help", b.help);
    }
    assert!(
        s.contains("Movement (everywhere)") && s.contains("j / ↓") && s.contains("Ctrl-f / PgDn"),
        "the vim key first, then the other"
    );
    assert!(s.contains("Window keys: then h, l, w, W, p, c") && s.contains("Close current tab"));
    assert!(
        s.contains("Esc, q or ? closes"),
        "the title tells how to close it"
    );
    typ(&mut app, "jj");
    assert_eq!(
        app.overlay,
        Some(Overlay::Help { scroll: 0 }),
        "it all fits: nothing to scroll"
    );
    // it moves as everywhere, no further than its end
    app.size = (100, 30);
    let scroll = |app: &App| match app.overlay {
        Some(Overlay::Help { scroll }) => scroll,
        _ => usize::MAX,
    };
    screen(&app);
    let max = app.help_max.get().unwrap();
    assert!(max > 100, "{max}");
    typ(&mut app, "jj<Down><C-e>k");
    assert_eq!(scroll(&app), 3);
    typ(&mut app, "<C-d>");
    assert_eq!(scroll(&app), 3 + 13);
    typ(&mut app, "<C-u><C-y><C-f>");
    assert_eq!(scroll(&app), 2 + 26);
    typ(&mut app, "<C-b>G");
    assert_eq!(scroll(&app), max);
    typ(&mut app, "jk");
    assert_eq!(scroll(&app), max - 1, "up from the end at once");
    typ(&mut app, "gg");
    assert_eq!(scroll(&app), 0);
    typ(&mut app, "<End><PgUp><Home>");
    assert_eq!(scroll(&app), 0);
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
    assert_eq!(
        lookup(Ctx::Main, &k(KeyCode::Char('G'), KeyModifiers::SHIFT)),
        Some(Act::Bottom)
    );
    assert_eq!(
        lookup(Ctx::Main, &k(KeyCode::Char('G'), KeyModifiers::NONE)),
        Some(Act::Bottom)
    );
    assert_eq!(
        lookup(Ctx::Tree, &k(KeyCode::Char('?'), KeyModifiers::SHIFT)),
        Some(Act::Help)
    );
    assert_eq!(
        lookup(Ctx::Main, &k(KeyCode::BackTab, KeyModifiers::SHIFT)),
        Some(Act::FocusPrev)
    );
    assert_eq!(
        lookup(Ctx::Tree, &k(KeyCode::Char('j'), KeyModifiers::NONE)),
        Some(Act::Down)
    );
    assert_eq!(
        lookup(Ctx::Help, &k(KeyCode::Char('x'), KeyModifiers::NONE)),
        None,
        "the help takes no other keys"
    );
    let mut up = k(KeyCode::Char('q'), KeyModifiers::NONE);
    up.kind = KeyEventKind::Release;
    assert_eq!(lookup(Ctx::Main, &up), None);
    // no key is bound twice in one place
    for (i, a) in KEYS.iter().enumerate() {
        assert!(
            !KEYS[..i]
                .iter()
                .any(|b| b.ctx == a.ctx && b.code == a.code && b.mods == a.mods),
            "{:?} twice",
            a.code
        );
    }
}

/// `q` saves and leaves: the session (the tabs) is in the settings the window reads.
#[test]
fn quitting_saves_the_session() {
    let (d, mut app) = app("quit", FILES, 100, 20);
    app.core.store = Some(notes_core::settings::Store::at(d.0.join("data")));
    app.run(Command::Open {
        rel: "Sample.md".into(),
        new_tab: true,
    });
    typ(&mut app, "q");
    assert!(app.quit);
    let saved = fs::read_to_string(d.0.join("data/settings.json")).unwrap();
    assert!(
        saved.contains("Sample.md") && saved.contains("Welcome.md"),
        "{saved}"
    );
}

/// The mouse: a click in the tree opens what it hits, the wheel scrolls the note, a click on
/// a tab shows it.
#[test]
fn the_mouse_clicks_and_scrolls() {
    let long = "line\n".repeat(80);
    let (_d, mut app) = app(
        "mouse",
        &[("Welcome.md", "w"), ("Long.md", long.as_str())],
        80,
        12,
    );
    // the tree: row 3 of the screen is its first row, Long
    app.apply(Act::Click(4, 3));
    assert_eq!(
        (app.core.ws.tab(), app.focus),
        (note("Long.md"), Focus::Main)
    );
    app.apply(Act::Wheel {
        x: 40,
        y: 6,
        down: true,
    });
    assert_eq!(app.view().scroll, 3);
    app.run(Command::Open {
        rel: "Welcome.md".into(),
        new_tab: true,
    });
    app.apply(Act::Click(2, 0));
    assert_eq!(app.core.ws.tab(), note("Long.md"));
}

use notes_core::command::Command;

fn held_text(app: &App) -> String {
    app.core
        .vault
        .note(Path::new("Sub/N.md"))
        .unwrap()
        .text
        .clone()
}

/// The question of a quit held back is on the screen, over what else is there.
fn asked_on_screen(app: &App) -> bool {
    let s = screen(app);
    s.contains("Not quit: not all could be saved")
        && s.contains("y Quit anyway")
        && s.contains("q Try again")
        && s.contains("Esc Stay")
}

/// A quit that could not save asks, over all else and with why: here from the editor, where
/// `y` would be vim's. `y` pressed at once is the answer: it tries once more, and quits
/// without the edit. That is the user's word, not a failure of the program.
#[test]
fn a_held_quit_asks_and_y_quits_without_what_could_not_be_saved() {
    let (_d, mut app) = held_edit("quit-held-y");
    assert_eq!(app.ctx(), Ctx::Editor(crate::editor::Vim::Normal));
    typ(&mut app, "<C-c>");
    assert!(!app.quit && app.quit_ask.as_ref().is_some_and(|l| !l.edits.is_empty()));
    assert!(
        app.quit_why
            .iter()
            .any(|w| w.contains("“Sub/N.md” could not be saved anywhere")),
        "{:?}",
        app.quit_why
    );
    assert!(asked_on_screen(&app), "{}", screen(&app));
    assert!(
        screen(&app).contains("could not be saved anywhere")
            && screen(&app).contains("Quitting now loses the changes to “Sub/N.md”."),
        "{}",
        screen(&app)
    );
    // (an effect that comes meanwhile does not hide the question: it is drawn from the state)
    app.msg = None;
    assert!(asked_on_screen(&app));
    typ(&mut app, "y");
    assert!(app.quit && app.quit_ask.is_none());
    assert_eq!(app.left_unsaved, None);
    assert!(app.clip.take_out().is_empty(), "the y was the editor's");
}

/// A key held down never quits without an edit: from a terminal that says a key is held
/// (`Repeat`) or one that sends it as pressed again and again, as fast as it likes. The
/// key to quit tries again each time it comes, and the question stays as it was; only `y`
/// gives up, and a `y` held down too is no answer (where the terminal tells it is held).
#[test]
fn a_burst_of_the_key_to_quit_never_quits_without_the_edit() {
    for (name, code, mods) in [
        ("q", KeyCode::Char('q'), KeyModifiers::NONE),
        ("ctrl-c", KeyCode::Char('c'), KeyModifiers::CONTROL),
    ] {
        let (_d, mut app) = held_edit(&format!("quit-burst-{name}"));
        // (the editor takes `q` as text: the note is left first)
        typ(&mut app, "<Esc>");
        app.key(key(code, mods));
        assert!(!app.quit && app.quit_ask.is_some(), "{name}");
        let why = app.quit_why.clone();
        for i in 0..200 {
            let mut k = key(code, mods);
            if i % 2 == 1 {
                k.kind = KeyEventKind::Repeat;
            }
            app.key(k);
            assert!(
                !app.quit,
                "{name}: a burst of the key quit without the edit after {i}"
            );
        }
        assert!(
            app.quit_ask.is_some() && app.quit_why == why && asked_on_screen(&app),
            "{name}: the question stands as it was asked"
        );
        assert_eq!(held_text(&app), "n typed");
        let mut y = key(KeyCode::Char('y'), KeyModifiers::NONE);
        y.kind = KeyEventKind::Repeat;
        app.key(y);
        assert!(!app.quit && app.quit_ask.is_some(), "{name}: a held y");
        typ(&mut app, "y");
        assert!(app.quit, "{name}");
    }
}

/// The question ends with Esc (which does nothing else), and with any other input, which is
/// taken as usual: typed text is the editor's, a move, the mouse, a paste. The next quit
/// saves (and asks) anew, so that what was typed since is not thrown away by a question
/// answered long ago; and `y` after it is no answer any more, but the editor's.
#[test]
fn a_held_quit_ends_with_esc_or_other_input() {
    let (_d, mut app) = held_edit("quit-held-esc");
    typ(&mut app, "<C-c>");
    assert!(app.quit_ask.is_some());
    typ(&mut app, "<Esc>");
    assert!(
        !app.quit && app.quit_ask.is_none() && app.quit_why.is_empty() && !asked_on_screen(&app),
        "{}",
        screen(&app)
    );
    assert_eq!(
        app.ctx(),
        Ctx::Editor(crate::editor::Vim::Normal),
        "the Esc was the question's"
    );
    // the failure itself is still said, until the edit is saved
    assert!(
        app.msg
            .as_ref()
            .is_some_and(|m| m.error && m.text.contains("“Sub/N.md” could not be saved anywhere")),
        "{:?}",
        app.msg
    );
    // `y` is vim's again; more is typed, and a quit holds again with the new text
    typ(&mut app, "yy");
    assert!(!app.quit);
    typ(&mut app, "<C-c>");
    typ(&mut app, "A more<Esc>");
    assert!(app.quit_ask.is_none() && !app.quit);
    assert_eq!(held_text(&app), "n typed more");
    typ(&mut app, "<C-c>");
    assert!(
        !app.quit && app.quit_ask.is_some(),
        "the quit left with an edit made after the question"
    );
    // so do a move, the mouse and pasted text
    typ(&mut app, "j");
    assert_eq!(app.quit_ask, None);
    typ(&mut app, "<C-c>");
    app.mouse(crossterm::event::MouseEvent {
        kind: crossterm::event::MouseEventKind::ScrollDown,
        column: 40,
        row: 6,
        modifiers: KeyModifiers::NONE,
    });
    assert_eq!(app.quit_ask, None);
    typ(&mut app, "<C-c>");
    app.paste("x".into());
    assert_eq!(app.quit_ask, None);
    assert!(!app.quit);
}

/// What held the quit is over by itself: the folder is back, and the autosave writes the
/// edit. The question goes, with the message of the failure, and the next quit quits.
#[test]
fn a_held_quit_is_over_when_the_write_goes_through() {
    let (d, mut app) = held_edit("quit-recovered");
    typ(&mut app, "<C-c>");
    assert!(!app.quit && app.quit_ask.is_some() && app.msg.as_ref().is_some_and(|m| m.error));
    // still held at a tick that cannot write either
    app.tick(std::time::Instant::now() + std::time::Duration::from_secs(60));
    assert!(app.quit_ask.is_some());
    fs::create_dir(d.vault().join("Sub")).unwrap();
    app.tick(std::time::Instant::now() + std::time::Duration::from_secs(120));
    assert_eq!(
        fs::read_to_string(d.vault().join("Sub/N.md")).unwrap(),
        "n typed"
    );
    assert!(
        app.quit_ask.is_none() && app.msg.is_none() && !asked_on_screen(&app),
        "{:?} {}",
        app.msg,
        screen(&app)
    );
    typ(&mut app, "<C-c>");
    assert!(app.quit && app.left_unsaved.is_none());
}

/// The quit tried again (`q` in the question) saves first: where that works by now, it
/// quits, nothing left behind.
#[test]
fn a_quit_tried_again_saves_what_can_be_saved_by_then() {
    let (d, mut app) = held_edit("quit-again");
    typ(&mut app, "<C-c>");
    assert!(!app.quit && app.quit_ask.is_some());
    fs::create_dir(d.vault().join("Sub")).unwrap();
    typ(&mut app, "q");
    assert!(app.quit);
    assert_eq!(
        fs::read_to_string(d.vault().join("Sub/N.md")).unwrap(),
        "n typed"
    );
}

/// Settings and tabs that cannot be written hold the quit as well: the user reads why, `q`
/// tries again (and quits once they can be written), `y` quits without them. The edits are
/// saved in any case. Written by other means meanwhile, the question and the message go.
#[test]
fn settings_that_cannot_be_saved_hold_the_quit() {
    let (d, mut app) = app("quit-settings", FILES, 100, 20);
    let data = d.0.join("data");
    app.core.store = Some(notes_core::settings::Store::at(&data));
    fs::create_dir_all(data.join("settings.json.lock")).unwrap();
    app.run(Command::Open {
        rel: "Sample.md".into(),
        new_tab: true,
    });
    typ(&mut app, "q");
    assert!(
        !app.quit
            && app
                .quit_ask
                .as_ref()
                .is_some_and(|l| l.edits.is_empty() && l.settings)
    );
    let m = app.msg.clone().expect("why");
    assert!(
        m.error && m.text.starts_with("The settings could not be saved."),
        "{m:?}"
    );
    let s = screen(&app);
    assert!(
        asked_on_screen(&app)
            && s.contains("The settings could not be saved.")
            && s.contains("loses the changes to the settings"),
        "{s}"
    );
    // tried again: asked again
    typ(&mut app, "q");
    assert!(!app.quit && app.quit_ask.is_some() && !data.join("settings.json").exists());
    // it can be written now: the next try saves it, and quits
    fs::remove_dir(data.join("settings.json.lock")).unwrap();
    typ(&mut app, "q");
    assert!(app.quit);
    assert!(
        fs::read_to_string(data.join("settings.json"))
            .unwrap()
            .contains("Sample.md")
    );

    // `y` quits without them, once the question was on the screen
    let (d, mut app) = app_again("quit-settings-anyway");
    typ(&mut app, "q");
    assert!(!app.quit && asked_on_screen(&app));
    typ(&mut app, "y");
    assert!(app.quit && !d.0.join("data/settings.json").exists());
    // (the user's word: the app did not end by itself with something unsaved)
    assert_eq!(app.left_unsaved, None);

    // written by a change of a preference meanwhile: the question goes at the next tick,
    // and the message of the failure with it; another failure's message stays
    let (d, mut app) = app_again("quit-settings-recovered");
    typ(&mut app, "q");
    assert!(app.quit_ask.is_some());
    fs::remove_dir(d.0.join("data/settings.json.lock")).unwrap();
    app.run(Command::SetPref(notes_core::settings::Pref::Reading(true)));
    app.tick(std::time::Instant::now());
    assert!(app.quit_ask.is_none() && app.msg.is_none(), "{:?}", app.msg);
    app.msg = Some(crate::app::Msg {
        text: "Something else failed.".into(),
        error: true,
        file: None,
        until: None,
        settings: false,
    });
    app.take_in(vec![notes_core::vault::Effect::SettingsWritten]);
    assert!(
        app.msg
            .as_ref()
            .is_some_and(|m| m.text == "Something else failed.")
    );
}

fn app_again(name: &str) -> (Dir, App) {
    let (d, mut app) = app(name, FILES, 100, 20);
    app.core.store = Some(notes_core::settings::Store::at(d.0.join("data")));
    fs::create_dir_all(d.0.join("data/settings.json.lock")).unwrap();
    (d, app)
}

/// Three notes of long names in a folder that is gone: none of their edits can be kept.
fn held_edits(name: &str, w: u16, h: u16) -> (Dir, App) {
    let files = [
        "Sub/A note with a rather long name.md",
        "Sub/Another note of the same folder.md",
        "Sub/N.md",
    ];
    let (d, mut app) = app(
        name,
        &[
            ("Welcome.md", "w"),
            (files[0], "a"),
            (files[1], "b"),
            (files[2], "n"),
        ],
        w,
        h,
    );
    // (edited by the core, all three before any is saved)
    for f in files {
        app.run(Command::SetText {
            rel: f.into(),
            text: "typed".into(),
        });
    }
    fs::remove_dir_all(d.vault().join("Sub")).unwrap();
    // (no snapshots either: a file stands where their folder was)
    let _ = fs::remove_dir_all(d.0.join("data"));
    fs::create_dir_all(d.0.join("data")).unwrap();
    fs::write(d.0.join("data").join("recovery"), "").unwrap();
    (d, app)
}

/// The question of a quit held back can be read and answered on every terminal the app
/// draws on, down to the smallest (30×6), in English and in German, whatever the system
/// said went wrong and however long that is (here: two messages for each of one or three
/// files, or the settings' with its paths): every key with what it does, and what quitting
/// loses, are on the screen; what failed takes the rows that are left, cut where they end.
/// One file is named in full; of several, how many they are stands first. The frame is
/// one that can be answered: `y` leaves.
#[test]
fn the_question_of_a_held_quit_is_whole_on_a_small_terminal() {
    use notes_core::i18n::{set_lang, tr};
    for lang in [0, 1] {
        for (w, h) in [
            (30, 6),
            (31, 7),
            (46, 7),
            (55, 13),
            (56, 14),
            (80, 10),
            (100, 20),
        ] {
            let at = format!("{w}×{h}, language {lang}");
            let keys = |app: &App, retry: bool| {
                let s = screen(app);
                for (key, what) in [("y", "Quit anyway"), ("q", "Try again"), ("Esc", "Stay")] {
                    assert!(
                        s.contains(&format!("{key} {}", tr(what))) == (retry || key != "q"),
                        "{key} {what} at {at}:\n{s}"
                    );
                }
            };
            // one file: named in full, in a sentence that is whole
            let (_d, mut app) = held_edit(&format!("quit-small-{lang}-{w}-{h}"));
            app.size = (w, h);
            set_lang(lang);
            typ(&mut app, "<C-c>");
            keys(&app, true);
            let s = quit_text(&app);
            let whole = if lang == 0 {
                [
                    "Quitting now loses the changes to “Sub/N.md”.",
                    "Lost on quitting: “Sub/N.md”.",
                ]
            } else {
                [
                    "Wer jetzt beendet, verliert die Änderungen an „Sub/N.md“.",
                    "Beim Beenden verloren: „Sub/N.md“.",
                ]
            };
            assert!(
                whole.iter().any(|t| s.contains(t)),
                "what is lost, at {at}:\n{}",
                screen(&app)
            );
            typ(&mut app, "y");
            assert!(app.quit, "the question at {at} cannot be answered");

            // three files of long names, six messages: how many are lost, and the first by name
            let (_d, mut app) = held_edits(&format!("quit-small-many-{lang}-{w}-{h}"), w, h);
            set_lang(lang);
            typ(&mut app, "<C-c>");
            assert!(app.quit_why.len() >= 6, "{:?}", app.quit_why);
            keys(&app, true);
            let s = quit_text(&app);
            let lost = if lang == 0 {
                [
                    "loses the changes to 3 files (“Sub/A note",
                    "Lost on quitting: 3 files (“Sub/A note",
                ]
            } else {
                [
                    "verliert die Änderungen an 3 Dateien („Sub/A note",
                    "Beim Beenden verloren: 3 Dateien („Sub/A note",
                ]
            };
            assert!(
                lost.iter().any(|t| s.contains(t)),
                "what is lost, at {at}:\n{}",
                screen(&app)
            );
            typ(&mut app, "y");
            assert!(app.quit, "the question at {at} cannot be answered");

            // the settings, with the system's words for why (the path of the lock file)
            let (_d, mut app) = app_again(&format!("quit-small-settings-{lang}-{w}-{h}"));
            app.size = (w, h);
            app.run(Command::Open {
                rel: "Sample.md".into(),
                new_tab: true,
            });
            set_lang(lang);
            typ(&mut app, "q");
            assert!(
                app.quit_why.iter().any(|t| t.len() > 100),
                "{:?}",
                app.quit_why
            );
            keys(&app, true);
            let s = quit_text(&app);
            let whole = if lang == 0 {
                [
                    "loses the changes to the settings and the open tabs; the notes are saved.",
                    "Lost on quitting: the settings and the open tabs.",
                ]
            } else {
                [
                    "verliert die Änderungen an den Einstellungen und den offenen Tabs; die Notizen sind gespeichert.",
                    "Beim Beenden verloren: Einstellungen und offene Tabs.",
                ]
            };
            assert!(
                whole.iter().any(|t| s.contains(t)),
                "what is lost, at {at}:\n{}",
                screen(&app)
            );
            typ(&mut app, "y");
            assert!(app.quit, "the question at {at} cannot be answered");
            set_lang(0);
        }
    }
}
