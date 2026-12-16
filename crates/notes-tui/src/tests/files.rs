//! What is done to files with a prompt or a question: a new note or folder named at once,
//! a rename (links following, a name taken refused with the core's words), a delete asked
//! first; bookmarks; a task checked in the reading view; a selection extracted.
use super::screens::FILES;
use super::*;
use crate::app::{Focus, LeftView, Overlay};
use crate::pick::Ask;
use notes_core::command::Command;
use notes_core::vault::AUTOSAVE;
use notes_core::workspace::Tab;
use std::path::Path;
use std::time::Instant;

fn note(rel: &str) -> Tab {
    Tab::Note(rel.into())
}

fn asked(app: &App) -> Option<(Ask, String, Option<String>)> {
    match &app.overlay {
        Some(Overlay::Prompt(p)) => Some((p.ask.clone(), p.field.text.clone(), p.error.clone())),
        _ => None,
    }
}

/// Ctrl-n makes "Untitled" and asks for its name at once (the window's title field takes the
/// keys): the name typed replaces the one offered. In the tree, `a` and `A` make a note and a
/// folder in the folder selected; Esc keeps the name made.
#[test]
fn a_new_note_is_named_at_once() {
    let (d, mut app) = app("newnote", FILES, 100, 20);
    typ(&mut app, "<C-n>");
    assert_eq!(
        asked(&app),
        Some((Ask::Rename("Untitled.md".into()), "Untitled".into(), None))
    );
    assert_eq!(app.core.ws.tab(), note("Untitled.md"));
    let s = screen(&app);
    assert!(
        s.contains("Rename file")
            && s.contains("› Untitled")
            && s.contains("Enter done · Esc cancel"),
        "{s}"
    );
    typ(&mut app, "Ideas<Enter>");
    assert!(app.overlay.is_none());
    assert!(d.vault().join("Ideas.md").exists() && !d.vault().join("Untitled.md").exists());
    assert_eq!(app.core.ws.tab(), note("Ideas.md"));
    // in the tree: the folder of the row selected
    typ(&mut app, "<Tab>");
    app.tree_sel = Some("Projects/Plan.md".into());
    typ(&mut app, "a");
    assert_eq!(
        asked(&app).map(|a| a.0),
        Some(Ask::Rename("Projects/Untitled.md".into()))
    );
    typ(&mut app, "<Esc>");
    assert!(d.vault().join("Projects/Untitled.md").exists());
    typ(&mut app, "<Tab>");
    assert_eq!(app.focus, Focus::Tree);
    app.tree_sel = Some("Projects".into());
    typ(&mut app, "A");
    assert_eq!(
        asked(&app),
        Some((
            Ask::Rename("Projects/Untitled folder".into()),
            "Untitled folder".into(),
            None
        ))
    );
    assert!(screen(&app).contains("Rename folder"));
    typ(&mut app, "Archive<Enter>");
    assert!(d.vault().join("Projects/Archive").is_dir());
    assert_eq!(
        app.tree_sel.as_deref(),
        Some(Path::new("Projects/Archive")),
        "the folder made is selected"
    );
}

/// A rename (F2 for the note shown, `r` in the tree) takes the links to it along: the other
/// note says the new name on disk. A name another file has is refused, the core's words in
/// the prompt, and nothing changes.
#[test]
fn a_rename_follows_links_and_refuses_a_name_taken() {
    let (d, mut app) = app("rename", FILES, 100, 20);
    app.run(Command::Open {
        rel: "Sample.md".into(),
        new_tab: false,
    });
    typ(&mut app, "<F2>");
    assert_eq!(asked(&app).map(|a| a.1), Some("Sample".into()));
    typ(&mut app, "Other<Enter>");
    let (_, typed, err) = asked(&app).expect("the prompt stays");
    assert_eq!(typed, "Other");
    let err = err.expect("why");
    assert!(err.contains("could not be moved"), "{err}");
    assert!(app.msg.is_none(), "said once, in the prompt");
    assert!(screen(&app).contains("could not be moved"));
    assert!(
        d.vault().join("Sample.md").exists()
            && fs::read_to_string(d.vault().join("Other.md"))
                .unwrap()
                .starts_with("# Other")
    );
    typ(&mut app, "x");
    assert_eq!(
        asked(&app).and_then(|a| a.2),
        None,
        "typing forgets the error"
    );
    typ(&mut app, "<C-u>Renamed<Enter>");
    assert!(app.overlay.is_none());
    assert!(d.vault().join("Renamed.md").exists() && !d.vault().join("Sample.md").exists());
    app.tick(Instant::now() + AUTOSAVE * 3);
    let welcome = fs::read_to_string(d.vault().join("Welcome.md")).unwrap();
    assert!(
        welcome.contains("[[Renamed]]") && !welcome.contains("[[Sample]]"),
        "{welcome}"
    );
    assert_eq!(app.core.ws.tab(), note("Renamed.md"));
    // a folder, from the tree
    typ(&mut app, "<Tab>gg");
    typ(&mut app, "r");
    assert_eq!(asked(&app).map(|a| a.1), Some("Projects".into()));
    typ(&mut app, "Work<Enter>");
    assert!(d.vault().join("Work/Plan.md").exists());
}

/// Delete asks first, in the window's words: no leaves the file, yes moves it to the vault's
/// trash.
#[test]
fn a_delete_is_asked_first() {
    let (d, mut app) = app("delete", FILES, 100, 20);
    typ(&mut app, "<Tab>");
    app.tree_sel = Some("Other.md".into());
    typ(&mut app, "d");
    assert_eq!(app.overlay, Some(Overlay::Confirm("Other.md".into())));
    let s = screen(&app);
    assert!(
        s.contains("Delete file")
            && s.contains("Move “Other.md” to the vault's trash?")
            && s.contains("y Delete    n Cancel"),
        "{s}"
    );
    typ(&mut app, "n");
    assert!(app.overlay.is_none() && d.vault().join("Other.md").exists());
    typ(&mut app, "<Del><Esc>");
    assert!(d.vault().join("Other.md").exists());
    typ(&mut app, "dy");
    assert!(!d.vault().join("Other.md").exists() && d.vault().join(".trash/Other.md").exists());
    // the note shown, from the palette
    typ(&mut app, ":delete current<Enter>");
    assert_eq!(app.overlay, Some(Overlay::Confirm("Welcome.md".into())));
    typ(&mut app, "<Enter>");
    assert!(d.vault().join(".trash/Welcome.md").exists());
}

/// `b` bookmarks the note shown (a star beside its name); `M` lists the bookmarks, Enter opens
/// one, `b` there takes the mark away.
#[test]
fn bookmarks_are_set_listed_and_opened() {
    let (_d, mut app) = app("marks", FILES, 100, 20);
    app.run(Command::Open {
        rel: "Sample.md".into(),
        new_tab: false,
    });
    typ(&mut app, "b");
    assert!(app.core.bookmarked(Path::new("Sample.md")));
    assert!(screen(&app).lines().nth(1).unwrap().contains("Sample ★"));
    app.run(Command::Open {
        rel: "Other.md".into(),
        new_tab: false,
    });
    typ(&mut app, "M");
    assert_eq!(
        (app.left_view, app.focus),
        (LeftView::Bookmarks, Focus::Tree)
    );
    assert_eq!(app.bookmarks(), [Path::new("Sample.md")]);
    let s = screen(&app);
    assert!(
        s.contains("★ Bookmarks") && s.lines().any(|l| l.contains("Sample")),
        "{s}"
    );
    typ(&mut app, "<Enter>");
    assert_eq!(
        (app.core.ws.tab(), app.focus),
        (note("Sample.md"), Focus::Main)
    );
    typ(&mut app, "M");
    assert!(!app.left, "M again hides it");
    typ(&mut app, "Mb");
    assert!(app.bookmarks().is_empty());
    assert!(screen(&app).contains("No bookmarks yet."));
    // in the tree: the file selected
    typ(&mut app, "F");
    app.tree_sel = Some("Other.md".into());
    typ(&mut app, "b");
    assert_eq!(app.bookmarks(), [Path::new("Other.md")]);
}

/// In the reading view `n` goes to the task boxes as to the links, and Enter checks the one
/// moved to: the file says so.
#[test]
fn a_task_is_checked_in_the_reading_view() {
    let (d, mut app) = app(
        "task",
        &[("Welcome.md", "# Tasks\n\n- [ ] one\n- [ ] two [[Other]]\n")],
        100,
        20,
    );
    typ(&mut app, "nn");
    assert_eq!(app.view().link, Some(1));
    typ(&mut app, "<Enter>");
    app.tick(Instant::now() + AUTOSAVE * 3);
    assert_eq!(
        fs::read_to_string(d.vault().join("Welcome.md")).unwrap(),
        "# Tasks\n\n- [ ] one\n- [x] two [[Other]]\n"
    );
    assert!(screen(&app).contains("[x] two"));
    typ(&mut app, "<Enter>");
    assert_eq!(
        fs::read_to_string(d.vault().join("Welcome.md")).unwrap(),
        "# Tasks\n\n- [ ] one\n- [ ] two [[Other]]\n"
    );
    // the link after it is the next one; Enter follows it
    typ(&mut app, "n<Enter>");
    assert_eq!(app.core.ws.tab(), note("Other.md"));
}

/// The selection of the editor (visual mode) goes into a new note through the palette, a
/// link to it in its place; without one the user is told.
#[test]
fn a_selection_is_extracted() {
    let (d, mut app) = app(
        "extract",
        &[("Welcome.md", "keep Moved part here")],
        100,
        20,
    );
    typ(&mut app, ":extract<Enter>");
    assert!(
        app.msg
            .as_ref()
            .is_some_and(|m| m.text.contains("Select text"))
    );
    typ(&mut app, "e0wv");
    typ(&mut app, "e");
    typ(&mut app, "e:extract<Enter>");
    app.tick(Instant::now() + AUTOSAVE * 3);
    assert_eq!(
        fs::read_to_string(d.vault().join("Moved part.md")).unwrap(),
        "Moved part"
    );
    assert_eq!(
        fs::read_to_string(d.vault().join("Welcome.md")).unwrap(),
        "keep [[Moved part]] here"
    );
    // whole lines (V)
    let (d, mut app) = super::app(
        "extractlines",
        &[("Welcome.md", "a\nb line\nc line\nd")],
        100,
        20,
    );
    typ(&mut app, "ejVj:extract<Enter>");
    app.tick(Instant::now() + AUTOSAVE * 3);
    assert_eq!(
        fs::read_to_string(d.vault().join("b line.md")).unwrap(),
        "b line\nc line"
    );
    assert_eq!(
        fs::read_to_string(d.vault().join("Welcome.md")).unwrap(),
        "a\n[[b line]]\nd"
    );
}
