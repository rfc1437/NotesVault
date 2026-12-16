//! What the note's place shows besides a note, and what is done in the reading view beyond
//! moving around: a base as a table (in its tab and embedded), the properties edited, the
//! file recovery, the find, the folds, the vaults and the settings, a canvas as an outline,
//! the tree's collapse and reveal, the mouse in the lists, a note with CRLF line ends.
use super::*;
use crate::app::{Focus, Go, LeftView, Overlay, Question};
use crate::keys::Ctx;
use crate::pick::{Ask, PKind};
use notes_core::command::Command;
use notes_core::settings::Store;
use notes_core::vault::AUTOSAVE;
use notes_core::workspace::Tab;
use ratatui::style::Modifier;
use std::path::{Path, PathBuf};
use std::time::Instant;

fn note(rel: &str) -> Tab {
    Tab::Note(rel.into())
}

fn read(d: &Dir, rel: &str) -> String {
    fs::read_to_string(d.vault().join(rel)).unwrap()
}

fn saved(app: &mut App) {
    app.tick(Instant::now() + AUTOSAVE * 3);
}

fn picker(app: &App) -> Option<PKind> {
    match &app.overlay {
        Some(Overlay::Picker(p)) => Some(p.kind.clone()),
        _ => None,
    }
}

fn asked(app: &App) -> Option<(Ask, String, Option<String>)> {
    match &app.overlay {
        Some(Overlay::Prompt(p)) => Some((p.ask.clone(), p.field.text.clone(), p.error.clone())),
        _ => None,
    }
}

pub(super) const BOOKS: &[(&str, &str)] = &[
    (
        "Books/Dune.md",
        "---\nauthor: Frank Herbert\nstatus: reading\npages: 612\nrating: 5\ntags: [book]\n---\nDune\n",
    ),
    (
        "Books/Emma.md",
        "---\nauthor: Jane Austen\nstatus: done\npages: 400\nrating: 4\ntags: [book]\n---\nEmma\n",
    ),
    (
        "Books/Ubik.md",
        "---\nauthor: Philip K. Dick\nstatus: done\npages: 200\nrating: 4\ntags: [book]\n---\nUbik\n",
    ),
    (
        "Library.base",
        "filters:\n  and:\n    - file.hasTag(\"book\")\nformulas:\n  ppr: \"(pages / rating).toFixed(0)\"\nproperties:\n  formula.ppr:\n    displayName: Pages per star\nviews:\n  - type: table\n    name: All\n    order: [file.name, author, status, pages, formula.ppr, rating, file.folder]\n    sort:\n      - property: pages\n        direction: DESC\n    summaries:\n      pages: Sum\n  - type: kanban\n    name: By status\n    groupBy: status\n    order: [file.name, author]\n  - type: map\n    name: Where\n",
    ),
    (
        "Reading.md",
        "# Reading\n\n![[Library.base#By status]]\n\n```base\nfilters: file.hasTag(\"book\")\nviews:\n  - type: table\n    name: Short\n    order: [file.name, pages]\n    limit: 1\n```\n",
    ),
];

/// A base's tab is its view as a table: the views on top, the columns with their headings
/// (the sort marked), the rows as the core computes them (filtered, sorted, a formula, the
/// summary under them); `j` and `k` move the row, Enter opens its note, `t` in a new tab;
/// `h` and `l` scroll the columns where they do not fit; `>` and `<` go to the other views.
#[test]
fn a_base_tab_is_a_table() {
    let (_d, mut app) = app("basetab", BOOKS, 100, 16);
    app.left = false;
    app.run(Command::Open {
        rel: "Library.base".into(),
        new_tab: false,
    });
    assert_eq!(app.ctx(), Ctx::Base);
    let s = screen(&app);
    assert!(s.contains(" All  · By status · Where"), "{s}");
    let head = s
        .lines()
        .find(|l| l.contains("file name"))
        .expect("the headings");
    assert!(
        head.contains("author") && head.contains("pages  ↓") && head.contains("Pages per star"),
        "{head}"
    );
    let names: Vec<&str> = s
        .lines()
        .filter_map(|l| {
            ["Dune", "Emma", "Ubik"]
                .into_iter()
                .find(|n| l.trim_start().starts_with(n))
        })
        .collect();
    assert_eq!(names, ["Dune", "Emma", "Ubik"], "{s}");
    let dune = s.lines().find(|l| l.contains("Dune")).unwrap();
    assert!(
        dune.contains("Frank Herbert")
            && dune.contains("612")
            && dune.contains("122")
            && dune.contains("Books"),
        "{dune}"
    );
    assert!(
        s.lines().any(|l| l.contains("1212")),
        "the sum of the pages: {s}"
    );
    // the row selected is shown so
    let b = buffer(&app);
    let (x, y) = find(&b, "Dune").unwrap();
    assert!(b[(x, y)].modifier.contains(Modifier::REVERSED));
    typ(&mut app, "j<Enter>");
    assert_eq!(app.core.ws.tab(), note("Books/Emma.md"));
    typ(&mut app, "H");
    assert_eq!(
        (app.core.ws.tab(), app.base_view().unwrap().sel),
        (Tab::Base("Library.base".into()), 1),
        "the tab keeps its row"
    );
    typ(&mut app, "Gt");
    assert_eq!(
        (app.core.ws.tab(), app.core.ws.tabs.len()),
        (note("Books/Ubik.md"), 2)
    );
    typ(&mut app, "[");
    // narrow: the columns scroll
    app.size = (40, 16);
    assert!(screen(&app).contains("columns 1–"), "{}", screen(&app));
    typ(&mut app, "ll");
    let s = screen(&app);
    assert!(s.contains("columns 3–") && !s.contains("file name"), "{s}");
    typ(&mut app, "hh");
    assert!(screen(&app).contains("file name"));
    app.size = (100, 16);
    // the other views: the kanban board by its groups, the map's rows
    typ(&mut app, ">");
    let s = screen(&app);
    assert!(
        s.contains("Kanban view, shown as a table")
            && s.contains("▾ done  2")
            && s.contains("▾ reading  1"),
        "{s}"
    );
    typ(&mut app, ">");
    assert!(screen(&app).contains("Map view: the map is not shown in the terminal"));
    typ(&mut app, "><<>");
    assert!(
        screen(&app).contains("Map view"),
        "round to the first and back"
    );
}

/// A base embedded in a note, as a code block or `![[x.base#View]]`, is its view as a
/// table that fits the note; its rows are moved to as links (`n`) and open their notes.
#[test]
fn an_embedded_base_is_a_table_of_links() {
    let (_d, mut app) = app("baseembed", BOOKS, 100, 30);
    app.left = false;
    app.run(Command::Open {
        rel: "Reading.md".into(),
        new_tab: false,
    });
    let s = screen(&app);
    assert!(
        s.contains("▦ Library.base › By status") && s.contains("▾ done  2") && s.contains(" Short"),
        "{s}"
    );
    // the code block's view: one row (its limit)
    let short = s.split(" Short").nth(1).unwrap();
    assert!(short.contains("Dune") && !short.contains("Emma"), "{short}");
    for w in [12, 30, 60] {
        let p = crate::read::page(&app.core.vault, Path::new("Reading.md"), w, app.theme);
        assert!(p.lines.iter().all(|l| l.width() <= w), "{w}");
    }
    typ(&mut app, "n<Enter>");
    assert_eq!(
        app.core.ws.tab(),
        note("Books/Emma.md"),
        "the first row of the first group"
    );
}

const TRIP: &str = "---\ntitle: Trip\nstart: 2026-10-09\ntags:\n  - travel\n  - lake\nbooked: false\nnested:\n  x: 1   # keep\n# a comment\ncities: [\"Berlin, Germany\", Paris]\n---\nBody\n";

/// The properties: shown by type (a date as the window writes it, a checkbox, the tags);
/// `n` moves to each; Enter edits one as a line (a date checked, a list's items between
/// commas, a checkbox ticked at once); `P` adds one, `T` changes its type, `d` removes it
/// (asked first). What the editor does not understand stays as it is in the file.
#[test]
fn properties_are_edited_added_retyped_and_removed() {
    let (d, mut app) = app("props", &[("Trip.md", TRIP)], 100, 30);
    app.run(Command::Open {
        rel: "Trip.md".into(),
        new_tab: false,
    });
    let s = screen(&app);
    assert!(
        s.contains("start   Oct 9, 2026")
            && s.contains("booked  [ ]")
            && s.contains("tags    travel, lake"),
        "{s}"
    );
    let keep = |d: &Dir| {
        let t = read(d, "Trip.md");
        assert!(
            t.contains("nested:\n  x: 1   # keep\n# a comment\n") && t.ends_with("---\nBody\n"),
            "{t}"
        );
        t
    };
    // the date: refused as no date, taken as one
    typ(&mut app, "nn<Enter>");
    assert_eq!(
        asked(&app),
        Some((
            Ask::Prop("Trip.md".into(), "start".into()),
            "2026-10-09".into(),
            None
        ))
    );
    typ(&mut app, "<C-u>soon<Enter>");
    assert_eq!(
        asked(&app).and_then(|a| a.2).as_deref(),
        Some("Type a date as YYYY-MM-DD.")
    );
    typ(&mut app, "<C-u>2026-10-12<Enter>");
    assert!(app.overlay.is_none());
    saved(&mut app);
    assert!(keep(&d).contains("start: 2026-10-12\n"));
    // the tags, as their items
    typ(&mut app, "n<Enter>");
    assert_eq!(asked(&app).map(|a| a.1).as_deref(), Some("travel, lake"));
    typ(&mut app, "<C-u>#travel, hiking<Enter>");
    saved(&mut app);
    assert!(keep(&d).contains("tags:\n  - travel\n  - hiking\n"));
    // a checkbox is ticked at once
    typ(&mut app, "n<Enter>");
    assert!(app.overlay.is_none());
    saved(&mut app);
    assert!(keep(&d).contains("booked: true\n"));
    assert!(screen(&app).contains("booked  [x]"));
    // a value the editor has no form for is not edited
    typ(&mut app, "n<Enter>");
    assert!(
        app.overlay.is_none()
            && app
                .msg
                .as_ref()
                .is_some_and(|m| m.text.contains("cannot be edited"))
    );
    // a list's item with a comma stays whole
    typ(&mut app, "n<Enter>");
    assert_eq!(
        asked(&app).map(|a| a.1).as_deref(),
        Some("\"Berlin, Germany\", Paris")
    );
    typ(&mut app, "<BS><BS><BS><BS><BS>Rome<Enter>");
    saved(&mut app);
    assert!(
        keep(&d).contains("cities: [\"Berlin, Germany\", Rome]\n")
            || keep(&d).contains("- \"Berlin, Germany\"\n  - Rome"),
        "{}",
        read(&d, "Trip.md")
    );
    // a new one: its name, then its value
    typ(&mut app, "P");
    assert_eq!(
        asked(&app).map(|a| a.0),
        Some(Ask::NewProp("Trip.md".into()))
    );
    typ(&mut app, "title<Enter>");
    assert!(
        asked(&app)
            .and_then(|a| a.2)
            .is_some_and(|e| e.contains("already")),
        "a name taken"
    );
    typ(&mut app, "<C-u>status<Enter>");
    assert_eq!(
        asked(&app).map(|a| a.0),
        Some(Ask::Prop("Trip.md".into(), "status".into()))
    );
    typ(&mut app, "open<Enter>");
    saved(&mut app);
    assert!(keep(&d).contains("status: open\n---"));
    // another type: the new one is the one selected
    typ(&mut app, "T");
    assert_eq!(
        picker(&app),
        Some(PKind::PropType("Trip.md".into(), "status".into()))
    );
    typ(&mut app, "checkbox<Enter>");
    saved(&mut app);
    assert!(keep(&d).contains("status: false\n"));
    // removed, asked first
    typ(&mut app, "d");
    assert_eq!(
        app.overlay,
        Some(Overlay::Ask(Question::RemoveProp(
            "Trip.md".into(),
            "status".into()
        )))
    );
    assert!(screen(&app).contains("Remove the property “status”"));
    typ(&mut app, "n");
    assert!(app.overlay.is_none() && read(&d, "Trip.md").contains("status:"));
    typ(&mut app, "dy");
    saved(&mut app);
    assert!(!keep(&d).contains("status:"));
    // a note whose front matter is no list of properties takes no edit, and stays
    let bad = "---\n- a\n- b\n---\nx\n";
    fs::write(d.vault().join("Bad.md"), bad).unwrap();
    app.run(Command::Reload);
    app.run(Command::Open {
        rel: "Bad.md".into(),
        new_tab: false,
    });
    typ(&mut app, "P");
    typ(&mut app, "k<Enter>");
    saved(&mut app);
    assert_eq!(read(&d, "Bad.md"), bad);
}

/// The file recovery lists the notes with snapshots; Enter shows a note's snapshots, the one
/// selected beside them (`D`: against the note now); `r` restores it, asked first. A
/// snapshot kept by an earlier version is restored where the user says.
#[test]
fn a_snapshot_is_previewed_and_restored() {
    let (d, mut app) = app(
        "recovery",
        &[("Plan.md", "now\n"), ("Welcome.md", "w")],
        100,
        20,
    );
    let snap1 = app
        .core
        .vault
        .snap_new(Path::new("Plan.md"), b"first version\n")
        .unwrap();
    app.core
        .vault
        .snap_new(Path::new("Plan.md"), b"second version\n")
        .unwrap();
    typ(&mut app, ":file recovery<Enter>");
    assert_eq!(app.ctx(), Ctx::Recovery);
    let s = screen(&app);
    assert!(
        s.contains("File recovery")
            && s.contains("Plan.md")
            && s.contains("Enter shows the snapshots"),
        "{s}"
    );
    typ(&mut app, "<Enter>");
    let s = screen(&app);
    assert!(
        s.contains("‹ Plan.md") && s.contains("second version"),
        "the newest first: {s}"
    );
    typ(&mut app, "j");
    assert!(screen(&app).contains("first version"));
    typ(&mut app, "D");
    let s = screen(&app);
    assert!(s.contains("− first version") && s.contains("+ now"), "{s}");
    typ(&mut app, "r");
    assert!(
        matches!(&app.overlay, Some(Overlay::Ask(Question::Restore { rel, .. })) if rel == Path::new("Plan.md"))
    );
    typ(&mut app, "y");
    assert_eq!(read(&d, "Plan.md"), "first version\n");
    assert!(
        app.recovery.is_none()
            && app
                .msg
                .as_ref()
                .is_some_and(|m| m.text.contains("is back as it was"))
    );
    // an earlier version's folder, whose name more than one file can mean
    let dests: Vec<PathBuf> = vec!["Plan.md".into(), "Other.md".into()];
    let entry = notes_core::snapshots::SnapEntry {
        id: "old".into(),
        label: "Plan.md (kept by an earlier version)".into(),
        dests: dests.clone(),
        legacy: true,
        dirs: vec![snap1.parent().unwrap().to_path_buf()],
    };
    app.recovery = Some(crate::views::Rec {
        files: vec![entry],
        ..Default::default()
    });
    typ(&mut app, "<Enter>j");
    assert!(
        screen(&app).contains("first version"),
        "shown before it is restored"
    );
    typ(&mut app, "r");
    assert_eq!(picker(&app), Some(PKind::RestoreTo(dests)));
    typ(&mut app, "other<Enter>");
    assert!(
        matches!(&app.overlay, Some(Overlay::Ask(Question::Restore { rel, .. })) if rel == Path::new("Other.md"))
    );
    typ(&mut app, "y");
    assert_eq!(read(&d, "Other.md"), "first version\n");
    // Esc closes it; nothing to show is said so
    typ(&mut app, ":file recovery<Enter>");
    typ(&mut app, "<Esc>");
    assert!(app.recovery.is_none() && app.ctx() == Ctx::Main);
}

/// `/` finds in the note (as vim's and less's): what is typed is marked where the reading view shows it (case
/// and accents as the window's find takes them), the count and the match moved to shown;
/// Enter and ↓ go to the next, ↑ to the one before, scrolling to it; Esc closes it.
#[test]
fn find_in_the_note_marks_and_moves_to_the_matches() {
    let text = format!("Alpha beta\n\n{}ÄLPHA and alpha\n", "filler\n".repeat(30));
    let (_d, mut app) = app("find", &[("Welcome.md", &text)], 80, 12);
    typ(&mut app, "/");
    assert_eq!(app.ctx(), Ctx::Find);
    typ(&mut app, "alpha");
    assert!(!app.quit, "the letters are typed");
    assert_eq!(app.find_hits().len(), 2);
    assert!(screen(&app).contains("Find: alpha") && screen(&app).contains("1 / 2"));
    let b = buffer(&app);
    let (x, y) = find(&b, "Alpha").unwrap();
    assert!(
        b[(x, y)].modifier.contains(Modifier::REVERSED),
        "the match moved to is marked"
    );
    typ(&mut app, "<Enter>");
    assert!(
        screen(&app).contains("2 / 2") && app.view().scroll > 20,
        "scrolled to it"
    );
    typ(&mut app, "<Up>");
    assert!(screen(&app).contains("1 / 2"));
    typ(&mut app, "<C-u>älpha");
    assert_eq!(app.find_hits().len(), 1, "ä is no a");
    typ(&mut app, "<Esc>");
    assert!(app.find.is_none() && app.ctx() == Ctx::Main && !screen(&app).contains("Find:"));
}

/// `za` folds the heading (or list item, or callout) looked at, and opens it again (vim's);
/// `Z` folds all headings and lists, and opens all (`zM`, `zR`); a link into a fold opens it.
#[test]
fn headings_lists_and_callouts_fold() {
    let text =
        "# A\n\ntext a\n\n## B\n\n- item\n  - sub\n\n# C\n\nc\n\n> [!note]- Closed\n> hidden\n";
    let (_d, mut app) = app("fold", &[("Welcome.md", text)], 80, 30);
    let shown = |app: &App| screen(app);
    typ(&mut app, "za");
    let s = shown(&app);
    assert!(
        s.contains("A …") && !s.contains("text a") && !s.contains("item") && s.contains("C"),
        "{s}"
    );
    typ(&mut app, "za");
    assert!(shown(&app).contains("text a"));
    typ(&mut app, "Z");
    let s = shown(&app);
    assert!(
        s.contains("A …") && s.contains("C …") && !s.contains("c\n"),
        "{s}"
    );
    typ(&mut app, "Z");
    assert!(shown(&app).contains("sub"));
    typ(&mut app, "zM");
    assert!(shown(&app).contains("C …"));
    typ(&mut app, "zMzR");
    assert!(
        shown(&app).contains("sub"),
        "zM again folds all, zR opens all"
    );
    // a list item with what is under it
    app.folds.insert("Welcome.md".into(), vec![6]);
    let s = shown(&app);
    assert!(s.contains("item …") && !s.contains("sub"), "{s}");
    // a callout written closed opens
    assert!(!shown(&app).contains("hidden"));
    app.folds.insert("Welcome.md".into(), vec![13]);
    assert!(shown(&app).contains("hidden"));
    // a link into a fold opens it
    app.folds.insert("Welcome.md".into(), vec![0]);
    app.run(Command::OpenLink("Welcome#B".into()));
    assert!(shown(&app).contains("text a") && app.folds[Path::new("Welcome.md")].is_empty());
    // the palette's names
    typ(&mut app, ":fold all headings<Enter>");
    assert!(!app.folds[Path::new("Welcome.md")].is_empty());
    typ(&mut app, ":unfold all<Enter>");
    assert!(app.folds[Path::new("Welcome.md")].is_empty());
}

/// The vault manager: a new vault (its name, then where it goes), made and opened; one that
/// cannot be made says why; a known vault taken off the list (not the open one).
#[test]
fn vaults_are_created_and_forgotten() {
    let (d, mut app) = app("manage", &[("Welcome.md", "w")], 100, 20);
    let old = d.vault();
    app.core.vaults.push(old.clone());
    typ(&mut app, ":manage vaults<Enter>");
    assert_eq!(picker(&app), Some(PKind::ManageVaults));
    typ(&mut app, "create new<Enter>");
    assert_eq!(asked(&app).map(|a| a.0), Some(Ask::VaultName));
    typ(&mut app, "<Enter>");
    assert!(asked(&app).and_then(|a| a.2).is_some(), "a name is needed");
    typ(&mut app, "Fresh<Enter>");
    assert_eq!(
        asked(&app).map(|a| a.0),
        Some(Ask::VaultParent("Fresh".into()))
    );
    // a file is no place for a vault
    fs::write(d.0.join("afile"), "x").unwrap();
    typ(
        &mut app,
        &format!("<C-u>{}<Enter>", d.0.join("afile").display()),
    );
    assert!(
        asked(&app)
            .and_then(|a| a.2)
            .is_some_and(|e| e.contains("could not be made")),
        "{:?}",
        asked(&app)
    );
    typ(&mut app, &format!("<C-u>{}<Enter>", d.0.display()));
    *app.core.vault.watch_mut() = None;
    assert!(app.overlay.is_none());
    assert_eq!(
        app.core.vault.root.as_deref(),
        Some(d.0.join("Fresh").as_path())
    );
    assert!(app.core.vaults.contains(&old) && app.core.vaults.contains(&d.0.join("Fresh")));
    typ(&mut app, ":manage vaults<Enter>");
    let names: Vec<String> = match &app.overlay {
        Some(Overlay::Picker(p)) => crate::pick::items(&app, p)
            .into_iter()
            .map(|i| i.name)
            .collect(),
        _ => vec![],
    };
    assert!(
        names.contains(&"Remove from list: V".to_string())
            && !names.contains(&"Remove from list: Fresh".to_string()),
        "{names:?}"
    );
    typ(&mut app, "remove from<Enter>");
    assert!(
        !app.core.vaults.contains(&old) && picker(&app) == Some(PKind::ManageVaults),
        "the list stays"
    );
}

/// The settings the terminal offers: each changed from the list (a switch at once, a text
/// asked for, a number checked), applied, and written to the settings file at once, where
/// the window reads them on its next start.
#[test]
fn settings_are_changed_and_saved() {
    let (d, mut app) = app("settings", &[("Welcome.md", "w")], 100, 24);
    app.core.store = Some(Store::at(d.0.join("data")));
    let stored = |d: &Dir| Store::at(d.0.join("data")).load().0;
    typ(&mut app, ":open settings<Enter>");
    assert_eq!(picker(&app), Some(PKind::Settings));
    let s = screen(&app);
    assert!(
        s.lines()
            .any(|l| l.contains("Readable line length") && l.contains("on")),
        "{s}"
    );
    for (name, check) in [
        (
            "default view",
            Box::new(|s: &notes_core::settings::Settings| s.reading)
                as Box<dyn Fn(&notes_core::settings::Settings) -> bool>,
        ),
        ("default editing", Box::new(|s| s.source_mode)),
        ("readable", Box::new(|s| !s.readable)),
        ("smart quotes", Box::new(|s| s.smart_quotes)),
        ("smart dashes", Box::new(|s| s.smart_dashes)),
        ("text replacement", Box::new(|s| s.text_replace)),
    ] {
        typ(&mut app, &format!("<C-u>{name}<Enter>"));
        assert_eq!(
            picker(&app),
            Some(PKind::Settings),
            "{name}: the list stays"
        );
        assert!(check(&stored(&d)), "{name} saved");
    }
    assert!(app.core.ws.default_reading && app.core.stored.smart_quotes);
    // texts and numbers
    // (the folders are the vault's own: its preferences are reached from here, and come back)
    let open = app.core.vault.root.clone().unwrap();
    typ(&mut app, "<C-u>vault preferences<Enter>");
    assert_eq!(picker(&app), Some(PKind::VaultPrefs(open.clone())));
    typ(&mut app, "template folder<Enter>");
    assert_eq!(
        asked(&app).map(|a| (a.0, a.1)),
        Some((
            Ask::VaultFolder(open.clone(), notes_core::settings::VaultFolder::Template),
            "Templates".into()
        ))
    );
    typ(&mut app, "Tpl<Enter>");
    let kept = stored(&d);
    assert_eq!(
        (
            kept.vault_folder(&open, notes_core::settings::VaultFolder::Template),
            kept.template_folder.as_str(),
            app.core.vault.config.template_folder.as_str()
        ),
        ("Tpl", "Templates", "Tpl")
    );
    assert_eq!(picker(&app), Some(PKind::VaultPrefs(open)));
    typ(&mut app, "<Esc>");
    app.apply(crate::keys::Act::Palette(PKind::Settings));
    typ(&mut app, "<C-u>snapshot interval<Enter>0<Enter>");
    assert!(
        asked(&app)
            .and_then(|a| a.2)
            .is_some_and(|e| e.contains("1 to 120"))
    );
    typ(&mut app, "<C-u>15<Enter>");
    assert_eq!(stored(&d).snapshot_minutes, 15);
    typ(
        &mut app,
        "<C-u>keep for<Enter>30<Enter><C-u>vault preferences<Enter>attachments<Enter>files<Enter><C-u>unique<Enter>Inbox<Enter>",
    );
    let s = stored(&d);
    let folder = |which| s.vault_folder(app.core.vault.root.as_ref().unwrap(), which);
    assert_eq!(
        (
            s.snapshot_days,
            folder(notes_core::settings::VaultFolder::Attachment),
            folder(notes_core::settings::VaultFolder::Unique)
        ),
        (30, "files", "Inbox")
    );
    typ(&mut app, "<Esc>");
    app.apply(crate::keys::Act::Palette(PKind::Settings));
    // the language, at once
    typ(&mut app, "<C-u>language<Enter>");
    assert_eq!(picker(&app), Some(PKind::Language));
    typ(&mut app, "deutsch<Enter>");
    assert_eq!(
        (notes_core::i18n::lang(), stored(&d).language, picker(&app)),
        (1, 1, Some(PKind::Settings))
    );
    typ(&mut app, "<C-u>sprache<Enter>english<Enter>");
    assert_eq!(notes_core::i18n::lang(), 0);
    typ(&mut app, "<Esc>");
}

/// A readable line length (the default) keeps the note in a column of its own width in the
/// middle; without it the note takes the whole width.
#[test]
fn a_readable_line_length_caps_the_column() {
    let long = "word ".repeat(60);
    let (_d, mut app) = app("readable", &[("Welcome.md", long.as_str())], 140, 10);
    app.left = false;
    assert_eq!(app.main_size().0, crate::views::READABLE);
    let s = screen(&app);
    assert!(
        s.lines().nth(4).unwrap().starts_with(&" ".repeat(20)),
        "in the middle: {s}"
    );
    app.run(Command::SetPref(notes_core::settings::Pref::Readable(
        false,
    )));
    assert_eq!(app.main_size().0, 138);
}

const BOARD: &str = r##"{"nodes":[
{"id":"g","type":"group","x":0,"y":200,"width":600,"height":400,"label":"Later"},
{"id":"t","type":"text","x":0,"y":0,"width":200,"height":100,"text":"# Start\nSome **bold** and [[Plan]]"},
{"id":"f","type":"file","x":20,"y":250,"width":200,"height":100,"file":"Plan.md"},
{"id":"u","type":"link","x":300,"y":250,"width":200,"height":100,"url":"https://example.org"}],
"edges":[{"id":"e","fromNode":"t","toNode":"f","label":"next"}]}"##;

/// A canvas is an outline of its cards, said to be one: text cards as Markdown, groups as
/// headings over their cards, file cards and web cards as links, then the arrows. In its
/// tab and embedded in a note.
#[test]
fn a_canvas_is_an_outline() {
    let (_d, mut app) = app(
        "canvas",
        &[
            ("Board.canvas", BOARD),
            ("Plan.md", "plan"),
            ("Welcome.md", "![[Board.canvas]]\n"),
        ],
        100,
        30,
    );
    app.left = false;
    app.run(Command::Open {
        rel: "Board.canvas".into(),
        new_tab: false,
    });
    let s = screen(&app);
    for want in [
        "Outline of a canvas — its layout is not shown.",
        "│ Start",
        "│ Some bold and Plan",
        "▣ Later",
        "  ▤ Plan.md",
        "  ↗ https://example.org",
        "Arrows",
        "Start → Plan (next)",
    ] {
        assert!(s.contains(want), "{want}: {s}");
    }
    assert!(!s.contains("**"), "the Markdown is read");
    // the links: the one in the text, the file card, the web card
    typ(&mut app, "nn<Enter>");
    assert_eq!(app.core.ws.tab(), note("Plan.md"));
    app.run(Command::Open {
        rel: "Welcome.md".into(),
        new_tab: false,
    });
    let s = screen(&app);
    assert!(
        s.contains("┃ ▦ Board.canvas") && s.contains("▣ Later"),
        "{s}"
    );
}

/// In the tree `Z` closes all folders (and opens all again); `f` shows the file of the note
/// in the tree, its folders opened.
#[test]
fn the_tree_collapses_and_reveals_the_file_shown() {
    let (_d, mut app) = app(
        "reveal",
        &[("Welcome.md", "w"), ("A/B/Deep.md", "d"), ("C/x.md", "x")],
        100,
        20,
    );
    app.run(Command::Open {
        rel: "A/B/Deep.md".into(),
        new_tab: false,
    });
    typ(&mut app, "<Tab>Z");
    let rows: Vec<String> = app.tree_rows().into_iter().map(|r| r.name).collect();
    assert_eq!(rows, ["A", "C", "Welcome"]);
    typ(&mut app, "f");
    assert_eq!(
        (app.tree_sel.as_deref(), app.focus),
        (Some(Path::new("A/B/Deep.md")), Focus::Tree)
    );
    assert!(
        app.tree_rows().iter().any(|r| r.name == "Deep")
            && !app.tree_rows().iter().any(|r| r.name == "x")
    );
    typ(&mut app, "Z");
    assert!(app.core.ws.collapsed.is_empty());
    typ(&mut app, ":reveal file<Enter>");
    assert_eq!(app.left_view, LeftView::Files);
}

/// In the note `d` (or Delete) asks before the file goes to the trash.
#[test]
fn the_note_shown_is_deleted_with_a_key() {
    let (d, mut app) = app("delkey", &[("Welcome.md", "w"), ("Other.md", "o")], 100, 20);
    assert_eq!(app.core.ws.tab(), note("Welcome.md"));
    typ(&mut app, "d");
    assert_eq!(app.overlay, Some(Overlay::Confirm("Welcome.md".into())));
    typ(&mut app, "n<Del>");
    assert_eq!(app.overlay, Some(Overlay::Confirm("Welcome.md".into())));
    typ(&mut app, "y");
    assert!(!d.vault().join("Welcome.md").exists() && d.vault().join("Other.md").exists());
}

/// A click in the search, the bookmarks and the right sidebar opens the entry under it; the
/// wheel moves through those lists.
#[test]
fn the_mouse_opens_entries_of_the_lists() {
    let (_d, mut app) = app(
        "mouselists",
        &[
            ("Welcome.md", "see [[Plan]]"),
            ("Plan.md", "# Plan\n\nback [[Welcome]]"),
            ("Other.md", "plan here"),
        ],
        100,
        20,
    );
    typ(&mut app, "Splan<Esc>");
    let b = buffer(&app);
    let (x, y) = find(&b, "Other").expect("a result");
    app.apply(crate::keys::Act::Click(x, y));
    assert_eq!(app.core.ws.tab(), note("Other.md"));
    app.run(Command::ToggleBookmark(Some("Plan.md".into())));
    typ(&mut app, "M");
    let b = buffer(&app);
    let (x, y) = find(&b, "Plan").unwrap();
    app.apply(crate::keys::Act::Click(x, y));
    assert_eq!(app.core.ws.tab(), note("Plan.md"));
    typ(&mut app, "B");
    // the right sidebar: "Linked mentions 1", then the note that links here
    let list = crate::draw::list_area(app.areas().unwrap().right.unwrap(), false);
    let (x, y) = (list.x + 1, list.y + 1);
    assert!(
        screen(&app)
            .lines()
            .nth(y as usize)
            .unwrap()
            .contains("Welcome"),
        "{}",
        screen(&app)
    );
    app.apply(crate::keys::Act::Wheel { x, y, down: true });
    assert_eq!(app.right_sel, 1);
    app.apply(crate::keys::Act::Wheel { x, y, down: false });
    app.apply(crate::keys::Act::Click(x, y));
    assert_eq!(app.core.ws.tab(), note("Welcome.md"));
}

/// A note whose lines end in CRLF is edited without the `\r`s; left unedited it is not
/// written, edited it keeps CRLF on every line.
#[test]
fn a_crlf_note_is_edited_without_carriage_returns() {
    let (d, mut app) = app("crlf", &[("Welcome.md", "one\r\ntwo\r\n")], 80, 12);
    typ(&mut app, "e");
    let rows: Vec<String> = app
        .editor()
        .unwrap()
        .state
        .borrow()
        .lines
        .iter_row()
        .map(|r| r.iter().collect())
        .collect();
    assert_eq!(rows, ["one", "two", ""]);
    typ(&mut app, "<Esc>");
    saved(&mut app);
    assert!(app.core.vault.dirty().is_empty() && read(&d, "Welcome.md") == "one\r\ntwo\r\n");
    typ(&mut app, "eA!<Enter>new<Esc>");
    saved(&mut app);
    assert_eq!(read(&d, "Welcome.md"), "one!\r\nnew\r\ntwo\r\n");
    // the cursor's place is the one in the core's text (a completion there finds what is typed)
    typ(&mut app, "jA [[We");
    assert!(
        app.offer().is_some_and(|o| o.query == "We"),
        "{:?}",
        app.offer()
    );
}

/// A note with mixed line ends shows no `\r` in the editor; looked at and moved through it
/// is not written; text appended to a line goes at its visible end, and the note is saved
/// in the style most of its lines had (before, the text went in between `\r` and `\n`).
#[test]
fn a_mixed_note_is_edited_without_carriage_returns_and_saved_in_one_style() {
    let file = "one\r\ntwo\nthree\r\nfour\r\n";
    let (d, mut app) = app("mixed", &[("Welcome.md", file)], 80, 12);
    typ(&mut app, "e");
    let rows = |app: &App| {
        app.editor()
            .unwrap()
            .state
            .borrow()
            .lines
            .iter_row()
            .map(|r| r.iter().collect::<String>())
            .collect::<Vec<_>>()
    };
    assert_eq!(rows(&app), ["one", "two", "three", "four", ""]);
    typ(&mut app, "jjlk");
    typ(&mut app, "<Esc>");
    saved(&mut app);
    assert!(app.core.vault.dirty().is_empty() && read(&d, "Welcome.md") == file);
    typ(&mut app, "e");
    typ(&mut app, "ggA!<Esc>");
    saved(&mut app);
    assert_eq!(read(&d, "Welcome.md"), "one!\r\ntwo\r\nthree\r\nfour\r\n");
    assert!(app.core.vault.dirty().is_empty() && app.core.vault.conflicts().is_empty());
    assert_eq!(rows(&app), ["one!", "two", "three", "four", ""]);
}

/// A base shown however deep (in a note embedded in the one shown, in a card of a canvas, in
/// a canvas embedded in a note) reads the index of the vault once: the page made again for a
/// link moved to reads no row, an edit the row of its note only. A note that shows no base
/// reads none at all.
#[test]
fn a_base_shown_however_deep_reads_the_index_once() {
    use notes_core::test_hooks::BASE_INDEX_ROWS;
    let fence = "```base\nfilters: file.hasTag(\"book\")\nviews:\n  - type: table\n    name: Deep\n    order: [file.name, pages]\n```";
    let board = serde_json::json!({"nodes": [{"type": "text", "id": "1", "text": fence, "x": 0, "y": 0, "width": 70, "height": 80}], "edges": []}).to_string();
    let mut files = BOOKS.to_vec();
    files.extend([
        ("Outer.md", "[[Plain]] and [[Holder]]\n\n![[Reading]]\n"),
        ("Board.canvas", board.as_str()),
        (
            "Holder.md",
            "[[Plain]] and [[Outer]]\n\n![[Board.canvas]]\n",
        ),
        ("Plain.md", "No base here, [[Outer]] and [[Holder]].\n"),
    ]);
    let (_d, mut app) = app("deepbase", &files, 100, 40);
    app.left = false;
    let notes = app.core.vault.notes().len();
    let edit = |app: &mut App, pages: usize| {
        app.run(Command::SetText { rel: "Books/Ubik.md".into(), text: format!("---\nauthor: Dick {pages}\nstatus: done\npages: {pages}\nrating: 4\ntags: [book]\n---\nUbik\n") })
    };
    BASE_INDEX_ROWS.set(0);
    app.run(Command::Open {
        rel: "Plain.md".into(),
        new_tab: false,
    });
    let _ = screen(&app);
    typ(&mut app, "nn");
    edit(&mut app, 201);
    let _ = screen(&app);
    assert_eq!(BASE_INDEX_ROWS.get(), 0, "no base is shown: no row is read");

    for (k, (rel, shows)) in [
        ("Outer.md", " Short"),
        ("Board.canvas", " Deep"),
        ("Holder.md", " Deep"),
    ]
    .into_iter()
    .enumerate()
    {
        BASE_INDEX_ROWS.set(0);
        app.run(Command::Open {
            rel: rel.into(),
            new_tab: false,
        });
        let s = screen(&app);
        assert!(s.contains(shows) && s.contains("Ubik"), "{rel}: {s}");
        assert_eq!(
            BASE_INDEX_ROWS.get(),
            if k == 0 { notes } else { 0 },
            "{rel}: read once, and kept"
        );
        BASE_INDEX_ROWS.set(0);
        for _ in 0..3 {
            typ(&mut app, "n");
            let _ = screen(&app);
        }
        assert!(app.view().link.is_some(), "{rel}");
        assert_eq!(
            BASE_INDEX_ROWS.get(),
            0,
            "{rel}: a link moved to reads no row"
        );
        edit(&mut app, 300 + k);
        let s = screen(&app);
        assert!(s.contains(&(300 + k).to_string()), "{rel}: {s}");
        assert_eq!(
            BASE_INDEX_ROWS.get(),
            1,
            "{rel}: an edit reads the row of its note"
        );
        // (the save of the edit is another state of that note: its file's time is another)
        saved(&mut app);
        let _ = screen(&app);
        assert!(BASE_INDEX_ROWS.get() <= 2, "{rel}: and so does its save");
    }
}

/// A file git has a change for is drawn in the colour of its kind in the file tree, and a
/// folder with one below it as a changed file, open or not; what is as committed looks as
/// it always did. Drawn without a key, when the worker has read the repository; without
/// colours a letter says the same. The bookmarks show a changed file the same way.
#[test]
fn the_file_tree_shows_what_git_tells_changed() {
    use ratatui::style::Color;
    let files = [
        ("Welcome.md", "w\n"),
        ("Sub/Changed.md", "before\n"),
        ("Sub/Same.md", "same\n"),
        ("Clean/Same too.md", "same\n"),
    ];
    let (d, _) = app("gittree", &files, 100, 30);
    notes_git::test_hooks::init(&d.vault());
    notes_git::test_hooks::commit(&d.vault());
    fs::write(d.vault().join("Sub/Changed.md"), "after\n").unwrap();
    fs::write(d.vault().join("Fresh.md"), "new\n").unwrap();
    fs::write(
        d.vault()
            .join("A name that is far too long for the list of the files of a vault.md"),
        "new\n",
    )
    .unwrap();
    let mut app = reopen(&d, 100, 30);
    app.run(Command::ToggleBookmark(Some("Sub/Changed.md".into())));
    app.theme = Theme { color: true };
    let colour = |app: &App, name: &str| {
        let b = buffer(app);
        let (x, y) = find(&b, name)
            .unwrap_or_else(|| panic!("{name} is not on the screen:\n{}", screen(app)));
        b[(x, y)].fg
    };
    assert_eq!(
        colour(&app, "Changed"),
        Color::Reset,
        "no repository was read yet"
    );

    // the worker reads the repository, and wakes the loop when it has: the reading is held
    // until the turn of the loop that asked for it is over (it cannot be taken in by that)
    let woken;
    (app.core.wake, woken) = notes_git::test_hooks::waker();
    notes_git::install(&mut app.core);
    let (reading, read) = notes_git::test_hooks::held_at(&d.vault(), "status");
    let now = Instant::now();
    app.tick(now);
    reading.recv().unwrap();
    app.dirty = false;
    read.send(()).unwrap();
    woken.wait();
    app.tick(now);
    assert!(app.dirty, "what was read is drawn without a key");
    for (name, shown) in [
        ("Changed", Color::Yellow),
        ("Fresh", Color::Green),
        ("Sub", Color::Yellow),
        ("Same", Color::Reset),
        ("Clean", Color::Reset),
    ] {
        assert_eq!(colour(&app, name), shown, "{name}:\n{}", screen(&app));
    }
    // the file shown keeps its weight, a folder that is closed its colour
    app.run(Command::Open {
        rel: "Sub/Changed.md".into(),
        new_tab: false,
    });
    let b = buffer(&app);
    // (in the tree, below its folder: its name stands in the title of the tab as well)
    let (x, y) = find(&b, "    Changed").map(|(x, y)| (x + 4, y)).unwrap();
    assert!(b[(x, y)].fg == Color::Yellow && b[(x, y)].modifier.contains(Modifier::BOLD));
    app.run(Command::Open {
        rel: "Welcome.md".into(),
        new_tab: false,
    });
    app.core.ws.collapsed.insert("Sub".into());
    assert_eq!(colour(&app, "Sub"), Color::Yellow);
    app.core.ws.collapsed.clear();

    app.left_view = LeftView::Bookmarks;
    assert_eq!(colour(&app, "Changed"), Color::Yellow, "in the bookmarks");
    app.left_view = LeftView::Files;

    // without colours: a letter after the name
    app.theme = Theme { color: false };
    let s = screen(&app);
    assert!(
        s.contains("Changed M")
            && s.contains("Sub M")
            && s.contains("Fresh A")
            && !s.contains("Same M")
            && !s.contains("Clean M"),
        "{s}"
    );
    // (a name too long for its row is cut, and its letter stays on it)
    assert!(
        s.lines()
            .any(|l| l.contains("A name that is") && l.contains("… A")),
        "{s}"
    );
    app.run(Command::ToggleBookmark(Some("Sub/Same.md".into())));
    app.left_view = LeftView::Bookmarks;
    let s = screen(&app);
    assert!(
        s.contains("Changed M") && s.contains("Same") && !s.contains("Same M"),
        "in the bookmarks:\n{s}"
    );
}

/// An app on the vault of `d`, with what the worker read of its repository taken in.
pub(super) fn with_git(d: &Dir, w: u16, h: u16) -> (App, notes_git::test_hooks::Woken) {
    let mut app = reopen(d, w, h);
    let woken;
    (app.core.wake, woken) = notes_git::test_hooks::waker();
    notes_git::install(&mut app.core);
    settle(&mut app, &woken);
    (app, woken)
}

/// A turn of the loop, and one each time the worker woke it after that, until nothing git
/// asked for is on its way (`notes_git::test_hooks::settled`): all of it is taken in,
/// whichever turn took what in (one can take in more than it was woken for).
pub(super) fn settle(app: &mut App, woken: &notes_git::test_hooks::Woken) {
    app.tick(Instant::now());
    while !notes_git::test_hooks::settled(&app.core) {
        woken.wait();
        app.tick(Instant::now());
    }
}

/// The git panel of the right sidebar says where the repository stands and lists the changed
/// files by their groups — a group without files has no title — each with its letter, its
/// name in the colour of its change and its folder; a file that is gone is listed here.
/// Enter opens the file, and does nothing for one that is gone. A repository without
/// changes, and a vault in none, say so. The palette shows the panel, and it is one of the
/// views the sidebar goes through.
#[test]
fn the_git_panel_lists_the_changes() {
    use crate::app::RightView;
    use ratatui::style::Color;
    let files = [
        ("Welcome.md", "w\n"),
        ("Sub/Changed.md", "before\n"),
        ("Gone.md", "gone\n"),
    ];
    let (d, _) = app("gitpanel", &files, 140, 30);
    notes_git::test_hooks::init(&d.vault());
    notes_git::test_hooks::commit(&d.vault());
    fs::write(d.vault().join("Sub/Changed.md"), "after\n").unwrap();
    fs::write(d.vault().join("Fresh.md"), "new\n").unwrap();
    fs::remove_file(d.vault().join("Gone.md")).unwrap();
    let (mut app, woken) = with_git(&d, 140, 30);

    typ(&mut app, ":git: show<Enter>");
    assert!(app.right && app.right_view == RightView::Git && app.focus == Focus::Right);
    let s = screen(&app);
    let at = |text: &str| {
        s.find(text)
            .unwrap_or_else(|| panic!("{text} is not on the screen:\n{s}"))
    };
    let order = [
        "trunk",
        "Changes  1",
        "M Changed.md",
        "Added  1",
        "A Fresh.md",
        "Deleted  1",
        "D Gone.md",
    ]
    .map(at);
    assert!(order.is_sorted() && !s.contains("Conflicts"), "{s}");
    assert!(
        s.lines()
            .any(|l| l.contains("M Changed.md") && l.trim_end().ends_with("Sub")),
        "the folder of a file in one:\n{s}"
    );
    app.theme = Theme { color: true };
    let b = buffer(&app);
    for (name, colour) in [
        ("M Changed.md", Color::Yellow),
        ("A Fresh.md", Color::Green),
        ("D Gone.md", Color::Red),
    ] {
        let (x, y) = find(&b, name).unwrap();
        assert_eq!((b[(x, y)].fg, b[(x + 2, y)].fg), (colour, colour), "{name}");
    }
    app.theme = Theme { color: false };

    // Enter shows the changes of the file selected in a tab, also of one that is gone
    typ(&mut app, "j<Enter>");
    assert_eq!(
        app.core.ws.tab(),
        Tab::Diff {
            rel: "Fresh.md".into(),
            rev: None
        }
    );
    typ(&mut app, ":git: show<Enter>jj<Enter>");
    assert_eq!(
        app.core.ws.tab(),
        Tab::Diff {
            rel: "Gone.md".into(),
            rev: None
        }
    );
    typ(&mut app, ":git: show<Enter>");

    // one of the views of the sidebar, after the outline and before the backlinks again
    app.right_view = RightView::Outline;
    typ(&mut app, "l");
    assert_eq!(app.right_view, RightView::Git);
    typ(&mut app, "ll");
    assert_eq!(app.right_view, RightView::Backlinks);
    typ(&mut app, "hh");
    assert_eq!(app.right_view, RightView::Git);

    // all committed: nothing is listed, and the panel says so
    notes_git::test_hooks::commit(&d.vault());
    reread(&mut app, &woken);
    let s = screen(&app);
    assert!(
        s.contains("trunk") && s.contains("No changes since the last") && !s.contains("Changes  "),
        "{s}"
    );

    // a vault in no repository
    let (plain, _) = super::app("gitpanel-plain", &[("Welcome.md", "w\n")], 140, 30);
    let (mut app, _woken) = with_git(&plain, 140, 30);
    typ(&mut app, ":git: show<Enter>");
    assert!(
        screen(&app).contains("This vault is not a git"),
        "{}",
        screen(&app)
    );
}

/// A list of changed files longer than the panel follows its selection, and a click picks
/// the file under it.
#[test]
fn a_long_list_of_changes_scrolls() {
    let names: Vec<String> = (0..60).map(|i| format!("N{i:02}.md")).collect();
    let files: Vec<(&str, &str)> = names.iter().map(|n| (n.as_str(), "n\n")).collect();
    let (d, _) = app("gitlong", &files, 140, 20);
    notes_git::test_hooks::init(&d.vault());
    let (mut app, _woken) = with_git(&d, 140, 20);
    typ(&mut app, ":git: show<Enter>");
    let s = screen(&app);
    assert!(
        s.contains("Added  60") && s.contains("A N00.md") && !s.contains("A N59.md"),
        "{s}"
    );
    typ(&mut app, "G");
    let s = screen(&app);
    assert!(s.contains("A N59.md") && !s.contains("A N00.md"), "{s}");
    // a click on the row of a file shows its changes
    let b = buffer(&app);
    let (x, y) = find(&b, "A N57.md").unwrap();
    app.mouse(crossterm::event::MouseEvent {
        kind: crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left),
        column: x,
        row: y,
        modifiers: crossterm::event::KeyModifiers::NONE,
    });
    assert_eq!(
        app.core.ws.tab(),
        Tab::Diff {
            rel: "N57.md".into(),
            rev: None
        }
    );
}

/// Two changed files of one name are told apart in the Git panel: where the row is too
/// narrow for a folder, its end is shown.
#[test]
fn changed_files_of_one_name_are_told_apart() {
    let files = [
        ("Welcome.md", "w\n"),
        ("Projects/Work/Alpha/Meeting notes.md", "a\n"),
        ("Projects/Work/Beta/Meeting notes.md", "b\n"),
    ];
    let (d, _) = app("gitsame", &files, 80, 20);
    notes_git::test_hooks::init(&d.vault());
    let (mut app, _woken) = with_git(&d, 80, 20);
    typ(&mut app, ":git: show<Enter>");
    let s = screen(&app);
    for folder in ["Alpha", "Beta"] {
        assert!(
            s.lines()
                .any(|l| l.contains("A Meeting") && l.trim_end().ends_with(folder)),
            "{folder}:\n{s}"
        );
    }
}

/// The history panel of the right sidebar lists the commits that changed the file shown,
/// the newest first, each with when it was made, by whom and its short name, and none of
/// the commits that changed other files; the file's changes that are not committed stand
/// above them. A long history is read on from its last row. Another file that is shown is
/// read for; a file git was never told of says so. Enter on a commit does nothing yet.
#[test]
fn the_history_panel_lists_the_commits_of_the_file_shown() {
    use crate::app::RightView;
    use notes_core::git::LOG_PAGE;
    use notes_git::test_hooks::commit_as;
    let (d, _) = app(
        "githistory",
        &[("Welcome.md", "w\n"), ("Other.md", "o\n")],
        140,
        30,
    );
    let vault = d.vault();
    notes_git::test_hooks::init(&vault);
    commit_as(&vault, "both are new", 1_000_000);
    for i in 0..LOG_PAGE + 3 {
        fs::write(vault.join("Welcome.md"), format!("{i}\n")).unwrap();
        commit_as(&vault, &format!("welcome {i}"), 2_000_000 + i as i64 * 60);
    }
    fs::write(vault.join("Other.md"), "changed\n").unwrap();
    commit_as(&vault, "the other one", 3_000_000);
    fs::write(vault.join("Welcome.md"), "not committed\n").unwrap();
    fs::write(vault.join("Fresh.md"), "new\n").unwrap();
    let (mut app, woken) = with_git(&d, 140, 30);
    // a frame when the worker has read what was asked of it
    let read = |app: &mut App| settle(app, &woken);

    typ(&mut app, ":git: show file history<Enter>");
    assert!(app.right && app.right_view == RightView::History && app.focus == Focus::Right);
    assert!(
        screen(&app).contains("Reading the history…"),
        "{}",
        screen(&app)
    );
    // (the turn of the loop in which the panel is in sight asks for the history)
    app.tick(Instant::now());
    read(&mut app);
    let s = screen(&app);
    let newest = LOG_PAGE + 2;
    let when = notes_core::snapshots::fmt_ts(2_000_000 + newest as i64 * 60);
    let at = |text: &str| {
        s.find(text)
            .unwrap_or_else(|| panic!("{text} is not on the screen:\n{s}"))
    };
    let order = [
        "Welcome.md",
        "Uncommitted changes",
        &format!("welcome {newest}"),
        &format!("{when}  Test"),
        &format!("welcome {}", newest - 1),
    ]
    .map(at);
    assert!(order.is_sorted() && !s.contains("the other one"), "{s}");
    // the entries: the changes that are not committed, a page of commits, and "Show more"
    assert_eq!(app.git_entries(), LOG_PAGE + 2);
    assert_eq!(
        (app.git_go(0), app.git_go(LOG_PAGE + 1)),
        (
            Some(Go::Uncommitted("Welcome.md".into())),
            Some(Go::MoreHistory)
        )
    );
    assert!(
        matches!(app.git_go(1), Some(Go::Commit(rel, id)) if rel == Path::new("Welcome.md") && id == app.core.git_log().unwrap().commits[0].id)
    );
    // (what both palettes list beside their own commands: `pick::items`)
    let in_palette = |app: &App| {
        notes_core::command::git(&app.core).iter().any(|(name, c)| {
            name == "Git: Show more of the file history" && *c == Command::GitLogMore
        })
    };
    assert!(in_palette(&app), "while the history has more");
    // (of the file shown alone: not of the one shown before, whose history is still held)
    app.run(Command::Open {
        rel: "Other.md".into(),
        new_tab: false,
    });
    assert!(!in_palette(&app), "the history held is of another file");
    app.run(Command::Open {
        rel: "Welcome.md".into(),
        new_tab: false,
    });
    assert!(in_palette(&app));

    // Enter on the changes that are not committed shows them in a tab, on a commit what it
    // changed in the file; the panel stays with the file the tab is about
    typ(&mut app, "<Enter>");
    assert_eq!(
        app.core.ws.tab(),
        Tab::Diff {
            rel: "Welcome.md".into(),
            rev: None
        }
    );
    typ(&mut app, ":git: show file history<Enter>j<Enter>");
    let newest_id = app.core.git_log().unwrap().commits[0].id.clone();
    assert_eq!(
        app.core.ws.tab(),
        Tab::Diff {
            rel: "Welcome.md".into(),
            rev: Some(newest_id)
        }
    );
    assert_eq!(
        app.git_entries(),
        LOG_PAGE + 2,
        "the history of the file whose changes are shown"
    );
    app.run(Command::Open {
        rel: "Welcome.md".into(),
        new_tab: false,
    });
    typ(&mut app, ":git: show file history<Enter>");
    // the list follows the selection, and its last row reads on
    typ(&mut app, "G");
    let s = screen(&app);
    assert!(
        s.contains("Show more")
            && s.contains(&format!("welcome {}", newest + 1 - LOG_PAGE))
            && !s.contains(&format!("welcome {newest}")),
        "{s}"
    );
    typ(&mut app, "<Enter>");
    assert!(screen(&app).contains("Reading the history…"));
    read(&mut app);
    assert_eq!(
        app.git_entries(),
        LOG_PAGE + 5,
        "all of them, and nothing to read on"
    );
    assert!(!in_palette(&app));
    typ(&mut app, "G");
    let s = screen(&app);
    assert!(
        s.contains("both are new") && !s.contains("Show more"),
        "{s}"
    );
    // a click on a commit selects it
    let b = buffer(&app);
    let (x, y) = find(&b, "welcome 0").unwrap();
    app.mouse(crossterm::event::MouseEvent {
        kind: crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left),
        column: x,
        row: y,
        modifiers: crossterm::event::KeyModifiers::NONE,
    });
    assert_eq!(
        app.right_sel,
        LOG_PAGE + 3,
        "after the changes and the commits before it"
    );

    // another file is shown: its history
    app.run(Command::Open {
        rel: "Other.md".into(),
        new_tab: false,
    });
    app.tick(Instant::now());
    read(&mut app);
    let s = screen(&app);
    assert!(
        s.contains("the other one")
            && s.contains("both are new")
            && !s.contains("welcome")
            && app.git_entries() == 2,
        "{s}"
    );
    // a file git was never told of
    app.run(Command::Open {
        rel: "Fresh.md".into(),
        new_tab: false,
    });
    app.tick(Instant::now());
    read(&mut app);
    let s = screen(&app);
    assert!(
        s.contains("A Uncommitted changes")
            && s.contains("This file is not committed")
            && app.git_entries() == 1,
        "{s}"
    );

    // a vault in no repository
    let (plain, _) = super::app("githistory-plain", &[("Welcome.md", "w\n")], 140, 30);
    let (mut app, _woken) = with_git(&plain, 140, 30);
    typ(&mut app, ":git: show file history<Enter>");
    assert!(
        screen(&app).contains("This vault is not a git"),
        "{}",
        screen(&app)
    );
}

/// The changes of a file are shown in a tab: its lines with their numbers and signs in the
/// colours of their sides, in one column or — `v`, kept in the settings — side by side,
/// where the terminal is wide enough for two columns. Read again when the file changes;
/// `o` opens the file. What was read is let go with the tab. The tab follows its file when
/// that is renamed, and stays when it is moved to the trash. The palette shows the changes
/// of the file shown, and says so where it has none.
#[test]
fn the_changes_of_a_file_are_shown_in_a_tab() {
    use ratatui::style::Color;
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
    let (d, _) = app(
        "gitdiff",
        &[("Welcome.md", &lines(&[])), ("Same.md", "same\n")],
        140,
        40,
    );
    notes_git::test_hooks::init(&d.vault());
    notes_git::test_hooks::commit(&d.vault());
    fs::write(d.vault().join("Welcome.md"), lines(&[(6, "line six")])).unwrap();
    let (mut app, woken) = with_git(&d, 140, 40);
    // a turn of the loop in which the tab asks for what it shows, and one when that is read
    let read = |app: &mut App| settle(app, &woken);
    let diff = |rel: &str| Tab::Diff {
        rel: rel.into(),
        rev: None,
    };

    app.run(Command::Open {
        rel: "Same.md".into(),
        new_tab: false,
    });
    typ(&mut app, ":git: show changes of current<Enter>");
    assert!(
        app.core.ws.tab() == Tab::File("Same.md".into())
            || app.core.ws.tab() == Tab::Note("Same.md".into())
    );
    assert!(
        app.msg
            .as_ref()
            .is_some_and(|m| m.error && m.text.contains("no changes")),
        "{:?}",
        app.msg
    );
    typ(&mut app, "<Esc>");
    app.run(Command::Open {
        rel: "Welcome.md".into(),
        new_tab: false,
    });
    typ(&mut app, ":git: show changes of current<Enter>");
    assert_eq!(app.core.ws.tab(), diff("Welcome.md"));
    assert!(
        screen(&app).contains("Welcome.md (changes)")
            && screen(&app).contains("Reading the changes…"),
        "{}",
        screen(&app)
    );
    read(&mut app);

    // one column: the line that was and the line that is under each other
    let s = screen(&app);
    let at = |s: &str, text: &str| {
        s.find(text)
            .unwrap_or_else(|| panic!("{text} is not on the screen:\n{s}"))
    };
    let order = [
        "@@ -3,7 +3,7 @@",
        "   5    5   line 5",
        "   6      - line 6",
        "        6 + line six",
        "   7    7   line 7",
    ]
    .map(|text| at(&s, text));
    assert!(order.is_sorted(), "{s}");
    app.theme = Theme { color: true };
    let colour = |app: &App, text: &str| {
        let b = buffer(app);
        let (x, y) = find(&b, text)
            .unwrap_or_else(|| panic!("{text} is not on the screen:\n{}", screen(app)));
        b[(x, y)].fg
    };
    assert_eq!(
        (
            colour(&app, "- line 6"),
            colour(&app, "+ line six"),
            colour(&app, "line 5")
        ),
        (Color::Red, Color::Green, Color::Reset)
    );

    // side by side, kept in the settings: what was beside what is
    typ(&mut app, "v");
    assert!(
        app.core.stored.diff_split && app.core.stored.to_json().contains("\"diff_split\": true"),
        "{}",
        app.core.stored.to_json()
    );
    let s = screen(&app);
    let row = s
        .lines()
        .find(|l| l.contains("line 6"))
        .unwrap_or_else(|| panic!("{s}"));
    assert!(
        row.contains("   6 line 6") && row.contains(" │    6 line six") && !s.contains("- line 6"),
        "{s}"
    );
    assert_eq!(
        (colour(&app, "line 6"), colour(&app, "line six")),
        (Color::Red, Color::Green)
    );
    // (a line that did not change is on both sides)
    assert!(s.lines().any(|l| l.matches("line 5").count() == 2), "{s}");
    // a terminal too narrow for two columns shows one, whatever is set
    app.size = (crate::git::SPLIT_FROM as u16 - 1, 40);
    app.right = false;
    app.left = false;
    assert!(
        screen(&app).contains("- line 6") && !screen(&app).contains(" │    6 line six"),
        "{}",
        screen(&app)
    );
    app.size = (140, 40);
    app.theme = Theme { color: false };
    typ(&mut app, "v");
    assert!(!app.core.stored.diff_split);

    // the file changes: read again, with what was read in sight meanwhile
    fs::write(
        d.vault().join("Welcome.md"),
        lines(&[(6, "line six"), (7, "line seven")]),
    )
    .unwrap();
    reread(&mut app, &woken);
    assert!(screen(&app).contains("+ line six") && !screen(&app).contains("line seven"));
    settle(&mut app, &woken);
    assert!(screen(&app).contains("+ line seven"), "{}", screen(&app));

    // the tab follows its file when that is renamed, and stays when it is trashed
    app.run(Command::Rename {
        rel: "Welcome.md".into(),
        name: "Hello".into(),
    });
    assert_eq!(app.core.ws.tab(), diff("Hello.md"));
    app.run(Command::Trash("Hello.md".into()));
    typ(&mut app, "y");
    assert_eq!(app.core.ws.tab(), diff("Hello.md"), "{}", screen(&app));

    // o opens the file whose changes are shown; closing the tab lets go of what was read
    fs::write(d.vault().join("Same.md"), "changed\n").unwrap();
    app.run(Command::Show {
        tab: diff("Same.md"),
        new_tab: true,
    });
    read(&mut app);
    assert!(app.core.git_diff(Path::new("Same.md"), None).is_some());
    typ(&mut app, "o");
    assert!(
        app.core.ws.current() == Some("Same.md".into())
            && app.core.ws.tabs.iter().all(|t| t.tab != diff("Same.md"))
    );
    app.tick(Instant::now());
    assert!(
        app.core.git_diff(Path::new("Same.md"), None).is_none(),
        "its tab shows the file now"
    );
}

/// What a pull would bring to a file is shown in a diff tab titled as incoming, which says
/// what it compares: the remote's lines as added, a file the remote adds all added. `o`
/// opens the file where it is in the vault, and says that it is not where it is not.
#[test]
fn what_a_pull_would_bring_to_a_file_is_shown_in_a_tab() {
    use notes_git::test_hooks::{commit, init, upstream_of};
    use ratatui::style::Color;
    let (d, _) = app(
        "gitdiff-incoming",
        &[("Welcome.md", "w\n"), ("Theirs.md", "one\ntwo\n")],
        140,
        30,
    );
    init(&d.vault());
    commit(&d.vault());
    upstream_of(
        &d.vault(),
        &[
            ("Theirs.md", Some("one\ntwo, theirs\n")),
            ("New.md", Some("new\n")),
        ],
    );
    let (mut app, woken) = with_git(&d, 140, 30);
    let read = |app: &mut App| settle(app, &woken);
    typ(&mut app, ":git: show<Enter>G<Enter>");
    let rev = app
        .core
        .git
        .as_ref()
        .and_then(|git| git.state().repo())
        .and_then(notes_core::git::Repo::incoming_rev)
        .expect("commits wait");
    assert_eq!(
        app.core.ws.tab(),
        Tab::Diff {
            rel: "Theirs.md".into(),
            rev: Some(rev.clone())
        }
    );
    read(&mut app);
    let s = screen(&app);
    assert!(
        s.contains("Theirs.md (incoming)")
            && s.contains("What a pull would bring")
            && s.contains("   2      - two")
            && s.contains("        2 + two, theirs"),
        "{s}"
    );
    app.theme = Theme { color: true };
    let b = buffer(&app);
    let (x, y) = find(&b, "+ two, theirs").unwrap();
    assert_eq!(b[(x, y)].fg, Color::Green);
    app.theme = Theme { color: false };

    // a file the remote adds: all of it added, and no file to open
    typ(&mut app, ":git: show<Enter>k<Enter>");
    assert_eq!(
        app.core.ws.tab(),
        Tab::Diff {
            rel: "New.md".into(),
            rev: Some(rev.clone())
        }
    );
    read(&mut app);
    let s = screen(&app);
    assert!(
        s.contains("New.md (incoming)") && s.contains("        1 + new"),
        "{s}"
    );
    app.focus = Focus::Main;
    typ(&mut app, "o");
    assert!(
        app.core.ws.tab()
            == Tab::Diff {
                rel: "New.md".into(),
                rev: Some(rev.clone())
            }
            && app
                .msg
                .as_ref()
                .is_some_and(|m| m.text == "This file is not in the vault."),
        "{:?}",
        app.msg
    );
    // the one that is there opens
    app.run(Command::Show {
        tab: Tab::Diff {
            rel: "Theirs.md".into(),
            rev: Some(rev),
        },
        new_tab: false,
    });
    typ(&mut app, "o");
    assert_eq!(app.core.ws.current(), Some("Theirs.md".into()));
}

/// A long comparison costs what is in sight: its page holds no row of it, the rows shown are
/// made when they are drawn, and the page is made again only when the comparison itself is
/// another — not when git read something else. Line numbers of five figures have their room,
/// and the line between the two sides stands in one column all the way down.
#[test]
fn a_long_comparison_is_laid_out_for_what_is_in_sight() {
    let lines = |changed: &[(u32, &str)]| {
        (1..=12_000)
            .map(|n| {
                changed
                    .iter()
                    .find(|(at, _)| *at == n)
                    .map_or(format!("line {n}\n"), |(_, text)| format!("{text}\n"))
            })
            .collect::<String>()
    };
    let (d, _) = app(
        "gitdiff-long",
        &[("Welcome.md", "w\n"), ("Long.md", &lines(&[]))],
        140,
        30,
    );
    notes_git::test_hooks::init(&d.vault());
    notes_git::test_hooks::commit(&d.vault());
    let changed: Vec<(u32, String)> = (1..=12_000)
        .filter(|n| n % 3 == 0)
        .map(|n| (n, format!("line {n} changed")))
        .collect();
    fs::write(
        d.vault().join("Long.md"),
        lines(
            &changed
                .iter()
                .map(|(n, text)| (*n, text.as_str()))
                .collect::<Vec<_>>(),
        ),
    )
    .unwrap();
    let (mut app, woken) = with_git(&d, 140, 30);
    app.run(Command::Show {
        tab: Tab::Diff {
            rel: "Long.md".into(),
            rev: None,
        },
        new_tab: false,
    });
    settle(&mut app, &woken);

    let page = app.page().unwrap();
    assert!(page.lines.len() > 12_000 && page.diff.is_some());
    assert!(
        page.lines
            .iter()
            .filter(|line| !line.spans.is_empty())
            .count()
            < 10,
        "the page holds its head, and no row of the comparison"
    );
    assert!(
        screen(&app).contains("    3       - line 3")
            && screen(&app).contains("          3 + line 3 changed"),
        "{}",
        screen(&app)
    );
    typ(&mut app, "G");
    let s = screen(&app);
    assert!(
        s.contains("12000       - line 12000") && s.contains("      12000 + line 12000 changed"),
        "{s}"
    );
    // side by side: the line between the sides stands in one column, whatever the numbers
    typ(&mut app, "v");
    typ(&mut app, "G");
    let bottom: Vec<usize> = screen(&app)
        .lines()
        .filter(|l| l.contains("line 1199"))
        .filter_map(|l| l.find(" │ "))
        .collect();
    typ(&mut app, "gg");
    let top: Vec<usize> = screen(&app)
        .lines()
        .filter(|l| l.contains("line 2"))
        .filter_map(|l| l.find(" │ "))
        .collect();
    assert!(
        !bottom.is_empty() && !top.is_empty() && bottom.iter().chain(&top).all(|at| *at == top[0]),
        "{top:?} {bottom:?}\n{}",
        screen(&app)
    );
    typ(&mut app, "v");

    // git reads something else: the page is the one that was made
    let made = app.page().unwrap();
    app.run(Command::GitLog("Welcome.md".into()));
    settle(&mut app, &woken);
    assert!(
        app.core.git_log().is_some_and(|log| !log.reading)
            && std::rc::Rc::ptr_eq(&made, &app.page().unwrap())
    );
    // the terminal is another width: made again, once
    app.size = (120, 30);
    let narrower = app.page().unwrap();
    assert!(
        !std::rc::Rc::ptr_eq(&made, &narrower)
            && std::rc::Rc::ptr_eq(&narrower, &app.page().unwrap())
    );
}

/// A diff tab says what there is to say, each thing for what it is: an edit that is typed
/// and not saved is saved when its changes are asked for, and is among them; a file without
/// lines says what became of it; a line that ends its file without a line end has that said
/// under it; what cannot be read says why, and is not shown as being read; and a vault that
/// is in no repository any more says that, not what was read before. The palette lists what
/// the tab's keys do while it is shown.
#[test]
fn a_diff_tab_says_what_there_is_to_say() {
    let (d, _) = app(
        "gitdiff-says",
        &[("Welcome.md", "welcome\n"), ("End.md", "a\nb\n")],
        140,
        30,
    );
    notes_git::test_hooks::init(&d.vault());
    notes_git::test_hooks::commit(&d.vault());
    fs::write(d.vault().join("End.md"), "a\nb").unwrap();
    fs::write(d.vault().join("Empty.md"), "").unwrap();
    let (mut app, woken) = with_git(&d, 140, 30);
    let read = |app: &mut App| settle(app, &woken);
    let shows = |app: &mut App, rel: &str, rev: Option<&str>| {
        app.run(Command::Show {
            tab: Tab::Diff {
                rel: rel.into(),
                rev: rev.map(str::to_string),
            },
            new_tab: false,
        })
    };
    let listed = |app: &App| {
        notes_core::command::git(&app.core)
            .into_iter()
            .map(|(name, _)| name)
            .collect::<Vec<_>>()
    };

    // typed and not saved: saved when the changes are asked for, and among them
    assert!(listed(&app).is_empty());
    typ(&mut app, "eA typed<Esc>");
    assert!(app.core.vault.dirty().contains_key(Path::new("Welcome.md")));
    typ(&mut app, "<Esc>:git: show changes of current<Enter>");
    assert_eq!(
        app.core.ws.tab(),
        Tab::Diff {
            rel: "Welcome.md".into(),
            rev: None
        }
    );
    assert!(
        fs::read_to_string(d.vault().join("Welcome.md"))
            .unwrap()
            .contains("typed"),
        "saved before it is compared"
    );
    read(&mut app);
    assert!(screen(&app).contains("+ welcome typed"), "{}", screen(&app));
    assert_eq!(
        listed(&app),
        [
            "Git: Open the file of these changes",
            "Git: Toggle changes side by side"
        ]
    );

    shows(&mut app, "End.md", None);
    read(&mut app);
    let s = screen(&app);
    assert!(
        s.find("+ b")
            .is_some_and(|at| s[at..].contains("No newline at end of file")),
        "{s}"
    );
    typ(&mut app, "v");
    assert!(
        screen(&app)
            .lines()
            .any(|l| l.contains(" │ ") && l.contains("No newline at end of file")),
        "{}",
        screen(&app)
    );
    typ(&mut app, "v");
    shows(&mut app, "Empty.md", None);
    read(&mut app);
    assert!(
        screen(&app).contains("A new file, and empty.") && !screen(&app).contains("No changes."),
        "{}",
        screen(&app)
    );

    // a commit there is none of: why, and not "reading" for ever
    shows(
        &mut app,
        "End.md",
        Some("0123456789012345678901234567890123456789"),
    );
    assert!(screen(&app).contains("Reading the changes…"));
    read(&mut app);
    let held = app
        .core
        .git_diff(
            Path::new("End.md"),
            Some("0123456789012345678901234567890123456789"),
        )
        .unwrap()
        .clone();
    let Some(notes_core::git::Problem::Other(why)) = &held.problem else {
        panic!("{held:?}")
    };
    assert!(
        screen(&app).contains(why.split_whitespace().next().unwrap())
            && !screen(&app).contains("Reading the changes…"),
        "{}",
        screen(&app)
    );

    // the repository is gone: that is said, and nothing of what was read
    shows(&mut app, "End.md", None);
    read(&mut app);
    assert!(screen(&app).contains("+ b"));
    fs::remove_dir_all(d.vault().join(".git")).unwrap();
    reread(&mut app, &woken);
    let s = screen(&app);
    assert!(
        s.contains("This vault is not a git repository.") && !s.contains("+ b"),
        "{s}"
    );
}

/// One very long line is cut into rows once, when the page of its comparison is laid out:
/// drawing goes through the rows in sight and not through the line, wherever in it they
/// are, and its end is shown as its end however many rows it takes.
#[test]
fn a_very_long_line_costs_the_rows_in_sight() {
    let long = |end: &str| format!("{}{end}\n", "0123456789".repeat(100_000));
    let (d, _) = app(
        "gitdiff-line",
        &[
            ("Welcome.md", "w\n"),
            ("Long.md", &long(" THE END AS IT WAS")),
        ],
        40,
        20,
    );
    notes_git::test_hooks::init(&d.vault());
    notes_git::test_hooks::commit(&d.vault());
    fs::write(d.vault().join("Long.md"), long(" THE END AS IT IS")).unwrap();
    let (mut app, woken) = with_git(&d, 40, 20);
    app.left = false;
    app.run(Command::Show {
        tab: Tab::Diff {
            rel: "Long.md".into(),
            rev: None,
        },
        new_tab: false,
    });
    settle(&mut app, &woken);
    // (more rows than a number of sixteen bits counts)
    let page = app.page().unwrap();
    assert!(
        page.lines.len() > usize::from(u16::MAX),
        "{}",
        page.lines.len()
    );
    assert!(screen(&app).contains("- 0123456789"), "{}", screen(&app));
    typ(&mut app, "G");
    crate::git::SHOWN.set(0);
    let s = screen(&app);
    // (its last rows, put together again without their blanks: the end may stand on two
    // of them, cut at a blank)
    let text: String = s
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '█')
        .collect();
    assert!(
        text.contains("THEENDASITIS") && !text.contains("THEENDASITWAS"),
        "{s}"
    );
    let drawn = crate::git::SHOWN.get();
    assert!(
        drawn > 0 && drawn <= 20 * 60,
        "{drawn} characters were gone through for a screen of 20 rows"
    );
    // the rows before the end are of the line's own text there, not of its start again
    typ(&mut app, "k".repeat(5).as_str());
    let s = screen(&app);
    assert!(
        s.lines().filter(|l| l.contains("0123456789")).count() >= 5 && !s.contains("+ 0123456789"),
        "{s}"
    );
}

/// A commit is made from the git panel: `c` asks for its message, which is kept until a
/// commit took it; where git does not know who commits, that is asked for, and the commit
/// goes on. The panel says that it is being made, and afterwards the status bar what was
/// committed. A vault in no repository is made one with Enter, and a remote is set from
/// the palette.
#[test]
fn a_commit_is_made_from_the_git_panel() {
    use crate::pick::{Ask, Prompt};
    let (d, _) = app("gitcommit", &[("Welcome.md", "w\n")], 140, 30);
    notes_git::test_hooks::init(&d.vault());
    let (mut app, woken) = with_git(&d, 140, 30);
    let done = |app: &mut App| settle(app, &woken);
    let asked = |app: &App| {
        if let Some(Overlay::Prompt(Prompt { ask, field, .. })) = &app.overlay {
            Some((ask.clone(), field.text.clone()))
        } else {
            None
        }
    };

    typ(&mut app, ":git: show<Enter>");
    let s = screen(&app);
    assert!(
        s.contains("c: commit") && s.contains("No remote is set."),
        "{s}"
    );
    typ(&mut app, "c");
    assert_eq!(asked(&app), Some((Ask::GitCommit, String::new())));
    typ(&mut app, "The first commit<Enter>");
    assert!(
        app.overlay.is_none()
            && app.core.git_doing() == Some(notes_core::git::Doing::Commit)
            && screen(&app).contains("Committing…"),
        "{}",
        screen(&app)
    );
    // (asked for again while it is made: not taken, and what is typed stays in the prompt)
    typ(&mut app, ":git: commit<Enter>");
    typ(&mut app, "<C-u>Twice<Enter>");
    assert!(
        matches!(&app.overlay, Some(Overlay::Prompt(Prompt { ask: Ask::GitCommit, field, error: Some(_) })) if field.text == "Twice"),
        "{:?}",
        app.overlay
    );
    assert_eq!(app.git_message, "The first commit");
    typ(&mut app, "<Esc>");
    done(&mut app);
    // git does not know who commits: the name, then the address; the message is kept
    assert_eq!(
        (asked(&app), app.git_message.as_str()),
        (Some((Ask::GitName, String::new())), "The first commit")
    );
    typ(&mut app, "<Enter>");
    assert!(
        matches!(
            &app.overlay,
            Some(Overlay::Prompt(Prompt {
                ask: Ask::GitName,
                error: Some(_),
                ..
            }))
        ),
        "a name is needed"
    );
    typ(&mut app, "Ann<Enter>");
    assert_eq!(
        asked(&app),
        Some((Ask::GitEmail("Ann".into()), String::new()))
    );
    // (the repository is read again after the commit: held, so that what the commit came
    // to is seen before that reading is through)
    let (reading, read) = notes_git::test_hooks::held_at(&d.vault(), "status");
    typ(&mut app, "ann@example.invalid<Enter>");
    assert!(app.overlay.is_none());
    // written down, and committed
    let committed = |app: &App| {
        app.core.git_doing().is_none()
            && matches!(
                app.core.git_outcome(),
                Some((_, notes_core::git::Outcome::Committed { .. }))
            )
    };
    app.tick(Instant::now());
    while !committed(&app) {
        woken.wait();
        app.tick(Instant::now());
    }
    reading.recv().unwrap();
    assert!(
        app.msg
            .as_ref()
            .is_some_and(|m| !m.error && m.text.starts_with("Committed "))
            && app.git_message.is_empty(),
        "{:?}",
        app.msg
    );
    assert!(
        screen(&app).contains("c: commit"),
        "the reading after the commit is not through: {}",
        screen(&app)
    );
    read.send(()).unwrap();
    done(&mut app); // (and the repository read again)
    let s = screen(&app);
    assert!(
        s.contains("No changes since the last") && !s.contains("c: commit"),
        "{s}"
    );

    // a commit that is not made keeps its message for the next try
    fs::write(d.vault().join("Welcome.md"), "changed\n").unwrap();
    fs::write(d.vault().join(".git/index.lock"), "").unwrap();
    typ(&mut app, ":git: commit<Enter>");
    assert_eq!(
        asked(&app),
        Some((Ask::GitCommit, String::new())),
        "from the palette"
    );
    typ(&mut app, "Kept<Enter>");
    done(&mut app);
    assert!(
        matches!(&app.overlay, Some(Overlay::Ask(crate::app::Question::GitProblem { title, detail })) if title == "The commit was not made." && detail.contains("index is locked")),
        "{:?}",
        app.overlay
    );
    fs::remove_file(d.vault().join(".git/index.lock")).unwrap();
    typ(&mut app, "<Esc>:git: commit<Enter>");
    assert_eq!(asked(&app), Some((Ask::GitCommit, "Kept".into())));
    typ(&mut app, "<Enter>");
    done(&mut app);
    done(&mut app);
    assert!(
        app.git_message.is_empty() && screen(&app).contains("No changes since the last"),
        "{}",
        screen(&app)
    );

    // a remote, from the palette
    typ(&mut app, ":git: set remote<Enter>");
    assert_eq!(asked(&app), Some((Ask::GitRemote, String::new())));
    typ(&mut app, "https://example.invalid/notes.git<Enter>");
    done(&mut app);
    done(&mut app);
    assert!(
        !screen(&app).contains("No remote is set.")
            && app
                .msg
                .as_ref()
                .is_some_and(|m| m.text == "The remote is set."),
        "{}",
        screen(&app)
    );

    // a vault in no repository is made one from the panel
    let (plain, _) = super::app("gitcommit-plain", &[("Welcome.md", "w\n")], 140, 30);
    let (mut app, woken) = with_git(&plain, 140, 30);
    typ(&mut app, ":git: show<Enter>");
    assert!(
        screen(&app).contains("Enter: make this folder a git"),
        "{}",
        screen(&app)
    );
    typ(&mut app, "<Enter>");
    settle(&mut app, &woken);
    let s = screen(&app);
    assert!(
        s.contains("main") && s.contains("A Welcome.md") && plain.vault().join(".git").is_dir(),
        "{s}"
    );
}

/// A merge is begun from the palette and settled from the git panel. Where it stops at a
/// conflict, the panel says so and names its keys: `r` marks the file selected as settled
/// (not while it holds git's marks), `c` concludes the merge with a commit — with git's
/// message where none is typed — and `A` gives it up, after a question that says what is
/// lost. The note that is shown holds what the merge wrote.
#[test]
fn a_merge_is_settled_from_the_git_panel() {
    use crate::app::Question;
    use crate::pick::{Ask, Prompt};
    use notes_git::test_hooks::{commit, init, known, upstream_with};
    let (d, _) = app("gitmerge", &[("Welcome.md", "w\n")], 140, 30);
    let at = d.vault().join("Welcome.md");
    init(&d.vault());
    known(&d.vault());
    commit(&d.vault());
    upstream_with(&d.vault(), "Welcome.md", "theirs\n");
    fs::write(&at, "ours\n").unwrap();
    commit(&d.vault());
    let (mut app, woken) = with_git(&d, 140, 30);
    // the worker did what was asked, and the repository is read again
    let done = |app: &mut App| settle(app, &woken);
    let said = |app: &App, text: &str, error: bool| {
        app.msg
            .as_ref()
            .is_some_and(|m| m.error == error && m.text.contains(text))
    };

    typ(&mut app, ":git: merge upstream<Enter>");
    assert_eq!(app.core.git_doing(), Some(notes_core::git::Doing::Merge));
    done(&mut app);
    assert!(
        said(&app, "The merge stopped: 1 files conflict", false),
        "{:?}",
        app.msg
    );
    // (the user is asked what to do about the conflicts: settled by hand here)
    assert!(
        matches!(
            &app.overlay,
            Some(Overlay::Ask(Question::GitConflicts { .. }))
        ),
        "{:?}",
        app.overlay
    );
    typ(&mut app, "n");
    typ(&mut app, ":git: show<Enter>");
    let s = screen(&app);
    assert!(
        s.contains("A merge is in progress.")
            && s.contains("r: mark resolved")
            && s.contains("Conflicts")
            && s.contains("<<<<<<<"),
        "{s}"
    );

    // given up: asked first, and nothing is done where the answer is no
    typ(&mut app, "A");
    assert!(
        matches!(&app.overlay, Some(Overlay::Ask(Question::AbortMerge { expect: Some(expect) })) if expect.merge.is_some()),
        "{:?}",
        app.overlay
    );
    let s = screen(&app);
    assert!(
        s.contains("Abort the merge?") && s.contains("is lost"),
        "{s}"
    );
    typ(&mut app, "n");
    assert!(
        app.overlay.is_none()
            && app.core.git_doing().is_none()
            && d.vault().join(".git/MERGE_HEAD").exists()
    );
    typ(&mut app, ":git: abort merge<Enter>");
    assert!(
        matches!(&app.overlay, Some(Overlay::Ask(Question::AbortMerge { expect: Some(expect) })) if expect.merge.is_some()),
        "asked from the palette as well: {:?}",
        app.overlay
    );
    typ(&mut app, "y");
    done(&mut app);
    assert!(
        said(&app, "The merge was aborted.", false) && !d.vault().join(".git/MERGE_HEAD").exists(),
        "{:?}",
        app.msg
    );
    let s = screen(&app);
    assert!(
        fs::read_to_string(&at).unwrap() == "ours\n"
            && s.contains("ours")
            && !s.contains("<<<<<<<")
            && !s.contains("r: mark resolved"),
        "{s}"
    );
    // (no merge that is known of: said, and git is asked nothing — one that another
    // program began since the repository was read is not given up without the question)
    typ(&mut app, ":git: abort merge<Enter>");
    assert!(
        app.overlay.is_none()
            && app.core.git_doing().is_none()
            && said(&app, "No merge is in progress", false),
        "{:?}",
        app.msg
    );

    // merged again, and settled: not while the file holds the marks of both sides
    typ(&mut app, ":git: merge upstream<Enter>");
    done(&mut app);
    assert!(
        matches!(
            &app.overlay,
            Some(Overlay::Ask(Question::GitConflicts { .. }))
        ),
        "{:?}",
        app.overlay
    );
    typ(&mut app, "n:git: show<Enter>r");
    settle(&mut app, &woken);
    assert!(
        matches!(&app.overlay, Some(Overlay::Ask(Question::GitProblem { detail, .. })) if detail.contains("conflict markers")),
        "{:?}",
        app.overlay
    );
    typ(&mut app, "n");
    fs::write(&at, "ours and theirs\n").unwrap();
    typ(&mut app, "r");
    done(&mut app);
    assert!(
        said(&app, "is marked as resolved", false) && !screen(&app).contains("Conflicts"),
        "{:?}\n{}",
        app.msg,
        screen(&app)
    );

    // concluded by the commit, with git's message where none is typed
    typ(&mut app, "c");
    assert!(
        matches!(
            &app.overlay,
            Some(Overlay::Prompt(Prompt {
                ask: Ask::GitCommit,
                ..
            }))
        ) && screen(&app).contains("Concludes the merge"),
        "{}",
        screen(&app)
    );
    typ(&mut app, "<Enter>");
    done(&mut app);
    assert!(
        said(&app, "Committed ", false) && !d.vault().join(".git/MERGE_HEAD").exists(),
        "{:?}",
        app.msg
    );
    let s = screen(&app);
    assert!(
        !s.contains("A merge is in progress.") && s.contains("No changes since the last"),
        "{s}"
    );
}

/// A note that is read keeps its tab and its place through a merge that changes it: the
/// page is the merged text, at the row it was scrolled to.
#[test]
fn a_note_keeps_its_place_through_a_merge() {
    use notes_git::test_hooks::{commit, init, known, upstream_with};
    let long = |last: &str| {
        (1..=120)
            .map(|n| format!("line {n}\n\n"))
            .collect::<String>()
            + last
    };
    let (d, _) = app(
        "gitmerge-place",
        &[("Welcome.md", &long("the end\n"))],
        100,
        20,
    );
    init(&d.vault());
    known(&d.vault());
    commit(&d.vault());
    upstream_with(&d.vault(), "Welcome.md", &long("the end, theirs\n"));
    let (mut app, woken) = with_git(&d, 100, 20);
    typ(&mut app, "<C-d><C-d>");
    let (tab, row) = (app.core.ws.tab(), app.view().scroll);
    assert!(row > 10 && tab == Tab::Note("Welcome.md".into()), "{row}");

    typ(&mut app, ":git: merge upstream<Enter>");
    settle(&mut app, &woken);
    assert!(
        app.msg
            .as_ref()
            .is_some_and(|m| !m.error && m.text.starts_with("Updated to ")),
        "{:?}",
        app.msg
    );
    assert_eq!((app.core.ws.tab(), app.view().scroll), (tab, row));
    assert!(
        app.core
            .vault
            .note(Path::new("Welcome.md"))
            .is_some_and(|note| note.text.ends_with("the end, theirs\n"))
    );
    typ(&mut app, "G");
    assert!(screen(&app).contains("the end, theirs"), "{}", screen(&app));
}

/// The remote is fetched from, pulled from and pushed to from the git panel, by its keys:
/// `f`, `p` and `P`, which the panel names with how far the branch is from the one it
/// follows. The first push sets up what the branch follows. A push the remote does not
/// take says so, and that a pull comes first. While something is sent the panel says how
/// far it is, and `X` gives it up.
#[test]
fn the_remote_is_fetched_pulled_and_pushed_from_the_git_panel() {
    use notes_core::git::Outcome;
    use notes_git::test_hooks::{commit, held_at, init, known, pushed_by_another, remote_at};
    let (d, _) = app("gitremote", &[("Welcome.md", "w\n")], 140, 30);
    let bare = d.vault().parent().unwrap().join("gitremote-Remote.git");
    let _ = fs::remove_dir_all(&bare);
    init(&d.vault());
    known(&d.vault());
    commit(&d.vault());
    remote_at(&d.vault(), &bare);
    let (mut app, woken) = with_git(&d, 140, 30);
    // frames, each when the app was woken, until `there`
    let until = |app: &mut App, there: &dyn Fn(&App) -> bool| {
        // (a turn first: what was changed since the last may be asked of git only by one)
        if !there(app) {
            app.tick(Instant::now());
        }
        while !there(app) {
            woken.wait();
            app.tick(Instant::now());
        }
    };
    let apart = |app: &App| {
        app.core
            .git
            .as_ref()
            .and_then(|git| git.state().repo())
            .and_then(|repo| repo.upstream.as_ref().map(|up| (up.ahead, up.behind)))
            .filter(|_| app.core.git_doing().is_none())
    };
    let said = |app: &App, text: &str| {
        app.msg
            .as_ref()
            .is_some_and(|m| !m.error && m.text.contains(text))
    };
    typ(&mut app, ":git: show<Enter>");
    let s = screen(&app);
    assert!(
        s.contains("f: fetch · p: pull ↓0 · P: push") && s.contains("the first push"),
        "{s}"
    );

    // the first push
    typ(&mut app, "P");
    assert_eq!(app.core.git_doing(), Some(notes_core::git::Doing::Push));
    until(&mut app, &|app| apart(app) == Some((0, 0)));
    assert!(
        said(
            &app,
            "Pushed to origin/trunk, which this branch follows from now on."
        ),
        "{:?}",
        app.msg
    );
    assert!(screen(&app).contains("Nothing to push"), "{}", screen(&app));

    // somebody else pushed: fetched, and the panel says how far the remote is
    pushed_by_another(&bare, "Theirs.md", "theirs\n");
    typ(&mut app, "f");
    until(&mut app, &|app| apart(app) == Some((0, 1)));
    assert!(
        said(&app, "Fetched.") && screen(&app).contains("p: pull ↓1"),
        "{:?}\n{}",
        app.msg,
        screen(&app)
    );

    // a commit here: the remote does not take the push, and a pull is what comes first
    fs::write(d.vault().join("Ours.md"), "ours\n").unwrap();
    commit(&d.vault());
    typ(&mut app, ":read the vault again<Enter>:git: show<Enter>");
    let mut git = app.core.git.take().unwrap();
    git.refresh(&app.core);
    app.core.git = Some(git);
    until(&mut app, &|app| apart(app) == Some((1, 1)));
    typ(&mut app, "P");
    until(&mut app, &|app| {
        app.core.git_doing().is_none()
            && app
                .core
                .git_outcome()
                .is_some_and(|(_, outcome)| *outcome == Outcome::PushRejected)
    });
    // (said in a question, which offers to ask the agent about it, and in the panel)
    let s = screen(&app);
    assert!(
        matches!(&app.overlay, Some(Overlay::Ask(crate::app::Question::GitProblem { title, detail })) if title == "Nothing was pushed." && detail.contains("Pull them first"))
            && s.contains("Not pushed: the remote has"),
        "{s}"
    );
    typ(&mut app, "n");
    assert!(app.overlay.is_none() && screen(&app).contains("Not pushed: the remote has"));
    typ(&mut app, "p");
    assert_eq!(app.core.git_doing(), Some(notes_core::git::Doing::Pull));
    until(&mut app, &|app| apart(app) == Some((2, 0)));
    let s = screen(&app);
    assert!(
        !s.contains("Not pushed") && s.contains("↑2") && d.vault().join("Theirs.md").exists(),
        "{s}"
    );

    // the push, held before the remote is spoken to: how far it is, and given up
    let (reached, go) = held_at(&d.vault(), "push");
    typ(&mut app, "P");
    reached.recv().unwrap();
    assert!(
        screen(&app).contains("Pushing… · X: cancel"),
        "{}",
        screen(&app)
    );
    typ(&mut app, "f");
    assert!(
        app.msg
            .as_ref()
            .is_some_and(|m| m.error && m.text.contains("Something else is being done")),
        "{:?}",
        app.msg
    );
    typ(&mut app, "X");
    assert!(screen(&app).contains("Cancelling…"), "{}", screen(&app));
    go.send(()).unwrap();
    until(&mut app, &|app| app.core.git_doing().is_none());
    assert!(said(&app, "Cancelled."), "{:?}", app.msg);
    until(&mut app, &|app| apart(app) == Some((2, 0)));
    // and sent, from the palette
    typ(&mut app, ":git: push<Enter>");
    until(&mut app, &|app| apart(app) == Some((0, 0)));
    assert!(said(&app, "Pushed to origin/trunk."), "{:?}", app.msg);

    // an address with a token in it, at which nobody answers: what is shown of the
    // repository and of what went wrong has nothing of the token
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    for (n, who) in ["ann", "o'brien", "ann:x@y", "a b"].into_iter().enumerate() {
        notes_git::test_hooks::remote_url(
            &d.vault(),
            &format!(
                "https://{who}:s3ntinel-t0ken@127.0.0.1:{port}/notes{n}.git?token=s3ntinel-query#s3ntinel-fragment"
            ),
        );
        let mut git = app.core.git.take().unwrap();
        git.refresh(&app.core);
        app.core.git = Some(git);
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
        typ(&mut app, "<Esc>:git: show<Enter>f");
        until(&mut app, &|app| app.core.git_doing().is_none());
        let shown = format!(
            "{} {:?} {:?}",
            screen(&app),
            app.msg,
            app.core.git.as_ref().map(|git| git.state().clone())
        );
        assert!(
            matches!(&app.overlay, Some(Overlay::Ask(crate::app::Question::GitProblem { title, .. })) if title == "Nothing was fetched.")
                && !shown.contains("s3ntinel"),
            "{who}: {shown}"
        );
    }
    let _ = fs::remove_dir_all(&bare);
}

/// A remote that asks who is there is answered in two prompts: the user name, then the
/// password or token, which is typed unseen (a dot for each letter). Left, what the remote
/// said stays in the status bar; signed in, what failed is done again, and the sign-in is
/// kept in the password store. It is asked for from the palette too, and forgotten from
/// there. Nothing of the password is in anything that is shown.
#[test]
fn a_remote_that_asks_who_is_there_is_signed_in_at() {
    use crate::pick::{Ask, Prompt};
    use notes_core::git::{Doing, Outcome};
    use notes_git::test_hooks::{commit, init, known, remote_url, server, tip};
    const TOKEN: &str = "s3ntinel-t0ken";
    let (d, _) = app("gitsignin", &[("Welcome.md", "w\n")], 140, 30);
    init(&d.vault());
    known(&d.vault());
    commit(&d.vault());
    let remote = server(Some(("ann", TOKEN)), Some(&tip(&d.vault())), None);
    remote_url(&d.vault(), &remote.url("notes.git"));
    let host = format!("127.0.0.1:{}", remote.port);
    let (mut app, woken) = with_git(&d, 140, 30);
    let until = |app: &mut App, there: &dyn Fn(&App) -> bool| {
        // (a turn first: what was changed since the last may be asked of git only by one)
        if !there(app) {
            app.tick(Instant::now());
        }
        while !there(app) {
            woken.wait();
            app.tick(Instant::now());
        }
    };
    let came = |app: &App, of: &dyn Fn(&Outcome) -> bool| {
        app.core.git_doing().is_none()
            && app
                .core
                .git_outcome()
                .is_some_and(|(_, outcome)| of(outcome))
    };
    let asked = |app: &App| {
        if let Some(Overlay::Prompt(Prompt { ask, .. })) = &app.overlay {
            Some(ask.clone())
        } else {
            None
        }
    };
    let said = |app: &App, text: &str, error: bool| {
        app.msg
            .as_ref()
            .is_some_and(|m| m.error == error && m.text.contains(text))
    };

    // a fetch: the remote asks, and so does the app — the name first
    typ(&mut app, ":git: fetch<Enter>");
    until(&mut app, &|app| {
        came(app, &|outcome| {
            matches!(outcome, Outcome::Failed(Doing::Fetch, _))
        })
    });
    app.tick(Instant::now());
    assert_eq!(asked(&app), Some(Ask::GitUser(host.clone())));
    assert!(
        said(&app, "asks you to sign in", true)
            && screen(&app).contains("Your user name and password"),
        "{:?}\n{}",
        app.msg,
        screen(&app)
    );
    // left: what the remote said stays
    typ(&mut app, "<Esc>");
    assert!(
        app.overlay.is_none()
            && said(
                &app,
                &format!("Nothing was fetched. “{host}” asks you to sign in."),
                true
            ),
        "{:?}",
        app.msg
    );

    // from the palette: the name, then the password, unseen
    typ(&mut app, ":git: sign in<Enter>");
    assert_eq!(asked(&app), Some(Ask::GitUser(host.clone())));
    typ(&mut app, "ann<Enter>");
    assert_eq!(
        asked(&app),
        Some(Ask::GitSecret {
            host: host.clone(),
            user: "ann".into()
        })
    );
    typ(&mut app, "<Enter>");
    assert!(
        matches!(
            &app.overlay,
            Some(Overlay::Prompt(Prompt { error: Some(_), .. }))
        ),
        "a password first"
    );
    typ(&mut app, TOKEN);
    let shown = format!("{} {:?}", screen(&app), app.overlay);
    assert!(
        shown.contains(&"•".repeat(TOKEN.len()))
            && !shown.contains("s3ntinel")
            && !shown.contains("t0ken"),
        "{shown}"
    );
    typ(&mut app, "<Enter>");
    assert!(app.overlay.is_none());
    // signed in: the fetch that failed is done
    until(&mut app, &|app| {
        came(app, &|outcome| *outcome == Outcome::Fetched)
    });
    app.tick(Instant::now());
    let shown = format!(
        "{} {:?} {:?}",
        screen(&app),
        app.msg,
        app.core.git.as_ref().map(|git| git.state().clone())
    );
    assert!(
        said(&app, "Fetched.", false) && !shown.contains("s3ntinel"),
        "{shown}"
    );
    assert_eq!(
        notes_core::secrets::store()
            .get(&format!("git:{host}"))
            .unwrap()
            .as_deref(),
        Some("ann\ns3ntinel-t0ken")
    );

    // forgotten, in the settings: they list the remotes a sign-in is kept for
    typ(&mut app, ":open settings<Enter>forget the sign");
    assert!(
        screen(&app)
            .lines()
            .any(|l| l.contains("Git: Forget the sign-in") && l.contains(&host)),
        "{}",
        screen(&app)
    );
    typ(&mut app, "<Enter>");
    until(&mut app, &|app| {
        came(app, &|outcome| matches!(outcome, Outcome::SignedOut { .. }))
    });
    app.tick(Instant::now());
    assert!(
        app.overlay.is_none()
            && said(&app, "is forgotten", false)
            && app.core.git_signins().is_empty(),
        "{:?}",
        app.msg
    );
    assert_eq!(
        notes_core::secrets::store()
            .get(&format!("git:{host}"))
            .unwrap(),
        None
    );
    typ(&mut app, ":open settings<Enter>forget the sign");
    assert!(
        !screen(&app).contains("Git: Forget the sign-in"),
        "{}",
        screen(&app)
    );
    // (and how a diff tab is laid out is a setting there)
    typ(&mut app, "<Esc>:open settings<Enter>changes side by<Enter>");
    assert!(
        app.core.stored.diff_split
            && screen(&app)
                .lines()
                .any(|l| l.contains("Git: Show changes side by side") && l.contains("on")),
        "{}",
        screen(&app)
    );
    typ(&mut app, "<Enter><Esc>");
    assert!(!app.core.stored.diff_split && app.overlay.is_none());
    // signed in again, and forgotten from the palette
    typ(
        &mut app,
        &format!(":git: sign in<Enter>ann<Enter>{TOKEN}<Enter>"),
    );
    until(&mut app, &|app| {
        came(app, &|outcome| matches!(outcome, Outcome::SignedIn { .. }))
    });
    app.tick(Instant::now());
    assert_eq!(app.core.git_signins(), [(host.clone(), false)]);
    typ(&mut app, ":git: sign out<Enter>");
    until(&mut app, &|app| {
        came(app, &|outcome| matches!(outcome, Outcome::SignedOut { .. }))
    });
    app.tick(Instant::now());
    assert!(
        said(&app, "is forgotten", false) && app.core.git_signins().is_empty(),
        "{:?}",
        app.msg
    );
    assert_eq!(
        notes_core::secrets::store()
            .get(&format!("git:{host}"))
            .unwrap(),
        None
    );

    // a remote that asks while something is typed elsewhere waits for that to be over:
    // nothing typed is taken away
    typ(
        &mut app,
        ":git: fetch<Enter>:git: set remote<Enter>half an addr",
    );
    until(&mut app, &|app| {
        came(app, &|outcome| {
            matches!(outcome, Outcome::Failed(Doing::Fetch, _))
        })
    });
    app.tick(Instant::now());
    assert!(
        matches!(&app.overlay, Some(Overlay::Prompt(Prompt { ask: Ask::GitRemote, field, .. })) if field.text == "half an addr"),
        "{:?}",
        app.overlay
    );
    assert!(said(&app, "asks you to sign in", true));
    typ(&mut app, "<Esc>");
    app.tick(Instant::now());
    assert_eq!(asked(&app), Some(Ask::GitUser(host.clone())));

    // another vault is opened before the user was asked: they are not asked for the last
    // one's remote there
    typ(
        &mut app,
        "<Esc>:git: fetch<Enter>:git: set remote<Enter>half an addr",
    );
    until(&mut app, &|app| {
        came(app, &|outcome| {
            matches!(outcome, Outcome::Failed(Doing::Fetch, _))
        })
    });
    app.tick(Instant::now());
    assert!(app.git_sign_in_due.is_some());
    let (other, _) = super::app("gitsignin-other", &[("Welcome.md", "w\n")], 140, 30);
    let (_, fx) = app.core.switch_vault(other.vault(), &mut app.docs);
    app.take_in(fx);
    typ(&mut app, "<Esc>");
    app.tick(Instant::now());
    assert!(
        app.git_sign_in_due.is_none() && asked(&app).is_none(),
        "{:?}",
        app.overlay
    );
}

/// A repository is cloned from the palette, and from the list of vaults: asked for are its
/// address, the name of its folder (as the address ends, unless another is typed) and the
/// folder that one goes into. How far the clone is stands in the status bar, with the
/// command that gives it up; given up, nothing is left of it. Cloned, it is the vault that
/// is open, and a known one. A remote that asks who is there is signed in at, and the clone
/// goes on; what cannot be cloned is said in a dialog.
#[test]
fn a_repository_is_cloned_from_the_palette() {
    use crate::pick::{Ask, Prompt};
    use notes_core::git::{Doing, Outcome, Problem};
    use notes_git::test_hooks::{commit, held_at, init, local_address, server};
    const TOKEN: &str = "s3ntinel-t0ken";
    let (d, _) = app("gitclone", &[("Welcome.md", "w\n")], 140, 30);
    // (what is cloned: a repository of the test's own)
    let source = d.0.join("Remote").join("notes.git");
    fs::create_dir_all(&source).unwrap();
    fs::write(source.join("Cloned.md"), "# Cloned\n").unwrap();
    init(&source);
    commit(&source);
    let url = local_address(&source);
    let (mut app, woken) = with_git(&d, 140, 30);
    let until = |app: &mut App, there: &dyn Fn(&App) -> bool| {
        // (a turn first: what was changed since the last may be asked of git only by one)
        if !there(app) {
            app.tick(Instant::now());
        }
        while !there(app) {
            woken.wait();
            app.tick(Instant::now());
        }
    };
    let came = |app: &App, of: &dyn Fn(&Outcome) -> bool| {
        app.core.git_doing().is_none()
            && app
                .core
                .git_outcome()
                .is_some_and(|(_, outcome)| of(outcome))
    };
    let said = |app: &App, text: &str, error: bool| {
        app.msg
            .as_ref()
            .is_some_and(|m| m.error == error && m.text.contains(text))
    };
    let into = d.0.join("notes");

    // the address, the name it ends in, the place
    typ(&mut app, ":git: clone<Enter>");
    assert_eq!(asked(&app), Some((Ask::CloneUrl, String::new(), None)));
    typ(&mut app, "<Enter>");
    assert!(
        asked(&app).and_then(|a| a.2).is_some(),
        "an address is needed"
    );
    typ(&mut app, &format!("{url}<Enter>"));
    assert_eq!(
        asked(&app),
        Some((Ask::CloneName(url.clone()), "notes".into(), None))
    );
    typ(&mut app, "<Enter>");
    assert_eq!(
        asked(&app).map(|a| a.0),
        Some(Ask::CloneParent {
            url: url.clone(),
            name: "notes".into()
        })
    );
    assert!(
        screen(&app).contains("Git: Clone repository…")
            && screen(&app).contains("Location of “notes”"),
        "{}",
        screen(&app)
    );

    // given up while it runs: said where it stands, and nothing is left of it
    let (reached, go) = held_at(&d.0, "clone");
    typ(&mut app, &format!("<C-u>{}<Enter>", d.0.display()));
    reached.recv().unwrap();
    assert!(app.overlay.is_none() && app.core.git_doing() == Some(Doing::Clone));
    assert!(
        screen(&app).contains("Cloning… · Git: Cancel"),
        "{}",
        screen(&app)
    );
    typ(&mut app, ":git: cancel<Enter>");
    assert!(
        screen(&app).contains("Cancelling… · Git: Cancel"),
        "{}",
        screen(&app)
    );
    go.send(()).unwrap();
    until(&mut app, &|app| {
        came(app, &|outcome| *outcome == Outcome::Cancelled)
    });
    assert!(
        said(&app, "Cancelled.", false) && !into.exists() && app.core.is_open(&d.vault()),
        "{:?}",
        app.msg
    );

    // from the list of vaults, with a name of the user's: cloned, opened, known
    typ(&mut app, ":manage vaults<Enter>git: clone<Enter>");
    assert_eq!(asked(&app).map(|a| a.0), Some(Ask::CloneUrl));
    typ(
        &mut app,
        &format!("{url}<Enter><C-u>Mine<Enter><C-u>{}<Enter>", d.0.display()),
    );
    until(&mut app, &|app| {
        came(app, &|outcome| matches!(outcome, Outcome::Cloned { .. }))
    });
    *app.core.vault.watch_mut() = None;
    let mine = d.0.join("Mine");
    assert!(
        app.core.is_open(&mine)
            && app.core.vaults.contains(&mine)
            && mine.join("Cloned.md").is_file(),
        "{:?}",
        app.core.vaults
    );
    assert!(
        said(&app, "Cloned into", false) && screen(&app).contains("Cloned"),
        "{:?}\n{}",
        app.msg,
        screen(&app)
    );

    // into a folder that holds something: said in a dialog, and nothing is touched
    typ(
        &mut app,
        &format!(
            ":git: clone<Enter>{url}<Enter><C-u>Mine<Enter><C-u>{}<Enter>",
            d.0.display()
        ),
    );
    until(&mut app, &|app| {
        came(app, &|outcome| {
            matches!(outcome, Outcome::Failed(Doing::Clone, _))
        })
    });
    app.tick(Instant::now());
    assert!(
        matches!(&app.overlay, Some(Overlay::Ask(Question::GitProblem { title, detail })) if title == "Nothing was cloned." && detail.contains("is not an empty folder")),
        "{:?}",
        app.overlay
    );
    typ(&mut app, "<Esc>");

    // a remote that asks who is there: signed in at, and the clone goes on
    let remote = server(Some(("ann", TOKEN)), None, None);
    let host = format!("127.0.0.1:{}", remote.port);
    typ(
        &mut app,
        &format!(
            ":git: clone<Enter>{}<Enter><Enter><C-u>{}<Enter>",
            remote.url("signed.git"),
            d.0.display()
        ),
    );
    until(&mut app, &|app| {
        came(app, &|outcome| {
            matches!(
                outcome,
                Outcome::Failed(Doing::Clone, Problem::NeedsAuth { .. })
            )
        })
    });
    app.tick(Instant::now());
    assert!(
        matches!(&app.overlay, Some(Overlay::Prompt(Prompt { ask: Ask::GitUser(at), .. })) if *at == host),
        "{:?}",
        app.overlay
    );
    assert!(
        said(&app, "Nothing was cloned.", true) && !d.0.join("signed").exists(),
        "{:?}",
        app.msg
    );
    typ(&mut app, &format!("ann<Enter>{TOKEN}<Enter>"));
    until(&mut app, &|app| {
        came(app, &|outcome| matches!(outcome, Outcome::Cloned { .. }))
    });
    *app.core.vault.watch_mut() = None;
    assert!(
        app.core.is_open(&d.0.join("signed"))
            && app.overlay.is_none()
            && app.core.git_signins() == [(host, false)]
    );
    assert!(!format!("{} {:?}", screen(&app), app.msg).contains("s3ntinel"));

    // the question who is there left: the clone is given up, and a sign-in at that host
    // later clones nothing
    let remote = server(Some(("ann", TOKEN)), None, None);
    let host = format!("127.0.0.1:{}", remote.port);
    typ(
        &mut app,
        &format!(
            ":git: clone<Enter>{}<Enter><Enter><C-u>{}<Enter>",
            remote.url("left.git"),
            d.0.display()
        ),
    );
    until(&mut app, &|app| {
        came(app, &|outcome| {
            matches!(
                outcome,
                Outcome::Failed(Doing::Clone, Problem::NeedsAuth { .. })
            )
        })
    });
    app.tick(Instant::now());
    assert!(
        matches!(
            &app.overlay,
            Some(Overlay::Prompt(Prompt {
                ask: Ask::GitUser(_),
                ..
            }))
        ),
        "{:?}",
        app.overlay
    );
    typ(&mut app, "<Esc>");
    let fx = app.core.run(
        Command::GitSignIn {
            host: Some(host),
            user: "ann".into(),
            secret: notes_core::secrets::Secret::new(TOKEN),
        },
        &mut app.docs,
    );
    app.take_in(fx);
    until(&mut app, &|app| {
        came(app, &|outcome| matches!(outcome, Outcome::SignedIn { .. }))
    });
    assert!(!d.0.join("left").exists() && app.core.is_open(&d.0.join("signed")));
}

/// The agent suggests a message for the next commit where the user asks for one (`s` in
/// the Git panel, or the command). The panel names it; `c` offers it in the prompt, to
/// change and to commit with — Enter there is the commit, and nothing else commits it.
/// What is typed in the prompt is not replaced by one that comes late. Nothing is asked
/// unasked.
#[test]
fn a_commit_message_is_suggested_in_the_git_panel() {
    use crate::pick::{Ask, Prompt};
    use notes_agent::stub::{Reply, Stub, openai};
    use notes_core::git::Outcome;
    use notes_git::test_hooks::{commit, init, known};
    let (d, _) = app("gitsuggest", &[("Welcome.md", "w\n")], 140, 30);
    init(&d.vault());
    known(&d.vault());
    commit(&d.vault());
    fs::write(d.vault().join("Welcome.md"), "welcome, and pears\n").unwrap();
    let stub = Stub::start(
        ["`Add pears to the welcome`", "Come too late"]
            .map(|text| Reply::Json(200, openai::whole(text)))
            .into(),
    );
    let (mut app, woken) = with_git(&d, 140, 30);
    let endpoint = notes_agent::Endpoint {
        kind: notes_agent::Kind::OpenAi,
        base_url: format!("{}/v1", stub.url),
        model: "stub-model".into(),
        ..Default::default()
    };
    notes_agent::agent_mut(&mut app.core)
        .unwrap()
        .configure(endpoint, "sk-test".into());
    let until = |app: &mut App, there: &dyn Fn(&App) -> bool| {
        // (a turn first: what was changed since the last may be asked of git only by one)
        if !there(app) {
            app.tick(Instant::now());
        }
        while !there(app) {
            woken.wait();
            app.tick(Instant::now());
        }
    };
    let suggested = |app: &mut App, n: u64| {
        until(app, &|app| {
            app.core
                .git_suggestion()
                .is_some_and(|told| told.text.as_ref().is_some_and(|(at, _)| *at == n))
        })
    };
    let asked = |app: &App| {
        if let Some(Overlay::Prompt(Prompt { ask, field, .. })) = &app.overlay {
            Some((ask.clone(), field.text.clone()))
        } else {
            None
        }
    };

    // not asked for: nothing is
    typ(&mut app, ":git: show<Enter>");
    app.tick(Instant::now());
    assert!(
        stub.asked().is_empty() && !screen(&app).contains("Suggest"),
        "{}",
        screen(&app)
    );
    // `s` in the panel asks (the command), and it is named there
    typ(&mut app, "s");
    app.tick(Instant::now());
    assert!(
        screen(&app).contains("Suggesting a commit"),
        "{}",
        screen(&app)
    );
    suggested(&mut app, 1);
    app.tick(Instant::now());
    let s = screen(&app);
    assert!(
        app.git_message == "Add pears to the welcome" && s.contains("Suggested: Add pears to the"),
        "{s}"
    );
    assert!(
        stub.asked()[0]
            .body
            .to_string()
            .contains("+welcome, and pears")
    );
    // (the notes change: nothing is asked unasked, and nothing is committed by itself)
    fs::write(d.vault().join("Welcome.md"), "welcome, pears and quinces\n").unwrap();
    for _ in 0..3 {
        app.tick(Instant::now());
    }
    assert!(stub.asked().len() == 1 && app.core.git_doing().is_none());

    // `c`: offered in the prompt; what is typed there is the user's, also while another
    // suggestion comes
    typ(&mut app, "c");
    assert_eq!(
        asked(&app),
        Some((Ask::GitCommit, "Add pears to the welcome".into()))
    );
    typ(&mut app, ", at last");
    app.run(Command::GitSuggest);
    suggested(&mut app, 2);
    app.tick(Instant::now());
    assert_eq!(
        (asked(&app), app.git_message.as_str()),
        (
            Some((Ask::GitCommit, "Add pears to the welcome, at last".into())),
            "Add pears to the welcome"
        )
    );
    // Enter there is the commit
    typ(&mut app, "<Enter>");
    until(&mut app, &|app| {
        app.core.git_doing().is_none()
            && app
                .core
                .git_outcome()
                .is_some_and(|(_, outcome)| matches!(outcome, Outcome::Committed { .. }))
    });
    app.tick(Instant::now());
    assert!(
        app.git_message.is_empty()
            && app.git_suggested.is_none()
            && app
                .msg
                .as_ref()
                .is_some_and(|m| !m.error && m.text.starts_with("Committed ")),
        "{:?}",
        app.msg
    );
    let head = fs::read_to_string(d.vault().join(".git/logs/HEAD")).unwrap();
    assert!(head.contains("Add pears to the welcome, at last"), "{head}");

    // a message is for the repository of its vault: it is gone with another vault, and so
    // is the prompt it is typed in
    (app.git_message, app.git_suggested) = (
        "A message for the vault that is left".into(),
        Some("A message for the vault that is left".into()),
    );
    typ(&mut app, ":git: show<Enter>c");
    assert!(asked(&app).is_some());
    let (other, _) = super::app("gitsuggest-other", &[("Welcome.md", "w\n")], 140, 30);
    let (_, fx) = app.core.switch_vault(other.vault(), &mut app.docs);
    app.take_in(fx);
    assert!(
        app.git_message.is_empty() && app.git_suggested.is_none() && asked(&app).is_none(),
        "{:?}",
        app.overlay
    );
}

/// Git could not do something: said in a question, which waits for whatever else is open
/// and offers to ask the agent about it. `n` closes it. `y` starts a new session — the one
/// there was stays kept — whose first message says what was being done and what git said,
/// shown in the agent's tab; there the model looks with its tools, and what it changes is
/// asked for first. What the app refuses before it asks git is a line of the status.
#[test]
fn a_problem_of_git_is_told_in_a_question_that_starts_a_chat() {
    use crate::app::Question;
    use notes_agent::stub::{Reply, Stub, openai};
    use notes_agent::{Answer, Item, State};
    use notes_core::git::Outcome;
    use notes_git::test_hooks::{commit, init, known, remote_at};
    use serde_json::json;
    let (d, _) = app("gitproblem", &[("Welcome.md", "w\n")], 140, 30);
    let bare = d.vault().parent().unwrap().join("gitproblem-Remote.git");
    let _ = fs::remove_dir_all(&bare);
    init(&d.vault());
    known(&d.vault());
    commit(&d.vault());
    remote_at(&d.vault(), &bare);
    let (mut app, woken) = with_git(&d, 140, 30);
    let until = |app: &mut App, there: &dyn Fn(&App) -> bool| {
        // (a turn first: what was changed since the last may be asked of git only by one)
        if !there(app) {
            app.tick(Instant::now());
        }
        while !there(app) {
            woken.wait();
            app.tick(Instant::now());
        }
    };
    let came = |app: &App, of: &dyn Fn(&Outcome) -> bool| {
        app.core.git_doing().is_none()
            && app
                .core
                .git_outcome()
                .is_some_and(|(_, outcome)| of(outcome))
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
    let asked = |app: &App| matches!(&app.overlay, Some(Overlay::Ask(Question::GitProblem { title, detail })) if title == "The commit was not made." && detail.contains("index is locked"));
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
    // (pushed, so that the branch follows one of the remote: a pull has something to ask)
    typ(&mut app, ":git: push<Enter>");
    until(&mut app, &|app| {
        came(app, &|outcome| matches!(outcome, Outcome::Pushed { .. }))
    });

    // refused before git is asked: a line of the status, no question
    app.run(Command::GitCommit {
        message: String::new(),
    });
    assert!(
        app.overlay.is_none()
            && app
                .msg
                .as_ref()
                .is_some_and(|m| m.error && m.text.contains("needs a message")),
        "{:?}",
        app.msg
    );

    // a commit git cannot make: asked, with what git said; no agent is set up, which is said
    fs::write(d.vault().join("Welcome.md"), "changed\n").unwrap();
    // (git has read the change before anything is asked of it: the agent is told of it below)
    let mut git = app.core.git.take().unwrap();
    git.refresh(&app.core);
    app.core.git = Some(git);
    let modified = |app: &App| {
        app.core
            .git
            .as_ref()
            .unwrap()
            .state()
            .repo()
            .is_some_and(|repo| {
                repo.changes.files().iter().any(|change| {
                    change.rel == std::path::Path::new("Welcome.md")
                        && change.kind == notes_core::git::Kind::Modified
                })
            })
    };
    until(&mut app, &modified);
    fs::write(d.vault().join(".git/index.lock"), "").unwrap();
    app.run(Command::GitCommit {
        message: "Kept".into(),
    });
    until(&mut app, &|app| {
        came(app, &|outcome| matches!(outcome, Outcome::Failed(..)))
    });
    assert!(asked(&app), "{:?}", app.overlay);
    let s = screen(&app);
    for part in [
        "The commit was not made.",
        "Another git program is working on this repository",
        "n Close",
        "The agent is not set up",
    ] {
        assert!(s.contains(part), "{part}: {s}");
    }
    // (nobody to start a chat with: it is not offered, and `y` does nothing)
    assert!(!s.contains("Start chat"), "{s}");
    typ(&mut app, "y<Enter>");
    assert!(
        asked(&app)
            && session(&app).2.is_empty()
            && app.msg.as_ref().is_none_or(|m| !m.text.contains("agent")),
        "{:?}",
        app.msg
    );
    typ(&mut app, "n");
    assert!(app.overlay.is_none() && session(&app).2.is_empty());

    // a session there is, with something said in it
    let hello = Stub::start(vec![Reply::stream(
        openai::open() + &openai::text("Hello.") + &openai::close("stop", 50, 5),
    )]);
    talk_to(&mut app, &hello);
    app.run(Command::AgentSend {
        text: "Hello?".into(),
        note: None,
        line: None,
        selection: String::new(),
    });
    until(&mut app, &|app| {
        session(app).1 == State::Idle && session(app).2.len() == 2
    });
    let earlier = session(&app).0;

    // it comes while the palette is open: asked once that is closed
    app.run(Command::GitCommit {
        message: "Kept".into(),
    });
    typ(&mut app, ":");
    until(&mut app, &|app| {
        app.core.git_doing().is_none() && app.git_problem_due.is_some()
    });
    assert!(
        matches!(&app.overlay, Some(Overlay::Picker(_))),
        "{:?}",
        app.overlay
    );
    typ(&mut app, "<Esc>");
    app.tick(Instant::now());
    assert!(
        asked(&app)
            && app.git_problem_due.is_none()
            && !screen(&app).contains("The agent is not set up"),
        "{}",
        screen(&app)
    );
    fs::remove_file(d.vault().join(".git/index.lock")).unwrap();

    // `y`: a new session in the agent's tab; the model looks, commits and pulls, each
    // change asked for first
    let calls = [
        ("git_status", json!({})),
        ("git_commit", json!({"message": "Kept"})),
        ("git_pull", json!({})),
    ];
    let mut replies: Vec<Reply> = calls
        .iter()
        .enumerate()
        .map(|(n, (name, args))| {
            Reply::stream(
                openai::open()
                    + &openai::call(0, &format!("call_{n}"), name, args)
                    + &openai::close("tool_calls", 50, 5),
            )
        })
        .collect();
    replies.push(Reply::stream(
        openai::open()
            + &openai::text("It is committed, and up to date.")
            + &openai::close("stop", 50, 5),
    ));
    let model = Stub::start(replies);
    talk_to(&mut app, &model);
    typ(&mut app, "y");
    assert!(app.overlay.is_none() && app.core.ws.tab() == Tab::Agent && session(&app).0 != earlier);
    let mut asked_for = vec![];
    while session(&app).1 == State::Running {
        match notes_agent::agent(&app.core).and_then(|agent| agent.session.asking.clone()) {
            Some(asking) => {
                asked_for.push(asking.what.clone());
                app.run(Command::AgentDecide(Answer::Allow));
            }
            None => woken.wait(),
        }
        app.tick(Instant::now());
    }
    assert_eq!(
        asked_for,
        [
            "Commit all changes of the vault",
            "Pull: fetch from the remote, and merge"
        ]
    );
    let (_, state, items) = session(&app);
    let Some(Item::User(first)) = items.first() else {
        panic!("{items:?}")
    };
    assert!(
        state == State::Idle
            && first.contains("The commit was not made.")
            && first.contains("index is locked")
            && first.contains("M Welcome.md"),
        "{first}"
    );
    let gave: Vec<Result<String, String>> = items
        .iter()
        .filter_map(|item| {
            if let Item::Tool(tool) = item {
                tool.result.clone()
            } else {
                None
            }
        })
        .collect();
    assert!(
        gave[0]
            .as_ref()
            .is_ok_and(|status| status.contains("Branch: trunk"))
            && gave[1]
                .as_ref()
                .is_ok_and(|said| said.starts_with("Committed: "))
            && gave[2]
                .as_ref()
                .is_ok_and(|said| said.contains("Up to date")),
        "{gave:?}"
    );
    assert!(
        app.overlay.is_none() && app.git_problem_due.is_none(),
        "what the agent's tools did asks nothing more: {:?}",
        app.overlay
    );
    assert!(
        matches!(items.last(), Some(Item::Text(text)) if text == "It is committed, and up to date.")
            && screen(&app).contains("What was being done: The commit was not made."),
        "{}",
        screen(&app)
    );
    let kept: Vec<String> = notes_agent::agent(&app.core)
        .unwrap()
        .sessions(&app.core)
        .into_iter()
        .map(|kept| kept.id)
        .collect();
    assert!(kept.contains(&earlier) && kept.len() == 2, "{kept:?}");

    // from the palette: about the last problem, while there is one — which there is not
    typ(&mut app, ":git: ask the agent<Enter>");
    assert!(
        app.msg
            .as_ref()
            .is_some_and(|m| m.error && m.text.contains("no git problem")),
        "{:?}",
        app.msg
    );
    let _ = fs::remove_dir_all(&bare);
}

/// A merge that stops at conflicts asks what to do about them: let the agent help (`y`,
/// where one is set up — a new session on the agent's tab, begun with the files in
/// conflict), settle them by hand (`n`: the merge stays as it is), or give the merge up
/// (`a`, which asks once more and says what is lost). Without an agent it says how to
/// settle them by hand. The panel offers the agent later, with `a`; so does the palette.
#[test]
fn a_merge_that_stops_at_conflicts_offers_the_agent() {
    use crate::app::Question;
    use notes_agent::stub::{Reply, Stub, openai};
    use notes_agent::{Item, State};
    use notes_core::git::Outcome;
    use notes_git::test_hooks::{commit, init, known, upstream_with};
    let (d, _) = app("gitconflicts", &[("Welcome.md", "w\n")], 140, 34);
    init(&d.vault());
    known(&d.vault());
    commit(&d.vault());
    upstream_with(&d.vault(), "Welcome.md", "theirs\n");
    fs::write(d.vault().join("Welcome.md"), "ours\n").unwrap();
    commit(&d.vault());
    let (mut app, woken) = with_git(&d, 140, 34);
    let until = |app: &mut App, there: &dyn Fn(&App) -> bool| {
        // (a turn first: what was changed since the last may be asked of git only by one)
        if !there(app) {
            app.tick(Instant::now());
        }
        while !there(app) {
            woken.wait();
            app.tick(Instant::now());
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
        typ(app, ":git: merge upstream<Enter>");
        until(app, &|app| {
            merging(app)
                && app
                    .core
                    .git_outcome()
                    .is_some_and(|(_, outcome)| matches!(outcome, Outcome::Conflicts { .. }))
        });
        app.tick(Instant::now());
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
    let said = |text: &str| {
        Stub::start(vec![Reply::stream(
            openai::open() + &openai::text(text) + &openai::close("stop", 50, 5),
        )])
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

    // no agent: asked all the same, with how to settle them by hand; `y` does nothing
    merged(&mut app);
    assert!(
        matches!(
            &app.overlay,
            Some(Overlay::Ask(Question::GitConflicts { .. }))
        ),
        "{:?}",
        app.overlay
    );
    let s = screen(&app);
    for part in [
        "Merge conflicts",
        "conflict with yours in 1",
        "To settle a file yourself",
        "agent is set up",
        "n Settle them myself",
        "a Abort merge",
    ] {
        assert!(s.contains(part), "{part}: {s}");
    }
    assert!(!s.contains("Let the agent help"), "{s}");
    // (in a terminal too low for all of it, what is said is cut: the answers stay in sight)
    let size = app.size;
    app.size = (140, 11);
    let low = screen(&app);
    assert!(
        low.contains("n Settle them myself") && low.contains("a Abort merge") && low.contains('…'),
        "{low}"
    );
    app.size = size;
    typ(&mut app, "y<Enter>");
    assert!(
        matches!(
            &app.overlay,
            Some(Overlay::Ask(Question::GitConflicts { .. }))
        ),
        "{:?}",
        app.overlay
    );
    // `n`: by hand — nothing is begun, the merge is as it was; the palette says why not
    typ(&mut app, "n");
    assert!(app.overlay.is_none() && merging(&app) && session(&app).2.is_empty());
    typ(&mut app, ":git: show<Enter>");
    assert!(
        !screen(&app).contains("a: ask the agent"),
        "{}",
        screen(&app)
    );
    typ(&mut app, ":git: let the agent help<Enter>");
    assert!(
        app.msg
            .as_ref()
            .is_some_and(|m| m.error && m.text.contains("set up its endpoint")),
        "{:?}",
        app.msg
    );

    // `a`: the merge is given up, after the question that says what is lost
    typ(&mut app, ":git: abort merge<Enter>y");
    until(&mut app, &clean);
    merged(&mut app);
    typ(&mut app, "a");
    assert!(
        matches!(&app.overlay, Some(Overlay::Ask(Question::AbortMerge { expect: Some(expect) })) if expect.merge.is_some()),
        "{:?}",
        app.overlay
    );
    assert!(screen(&app).contains("is lost"), "{}", screen(&app));
    typ(&mut app, "y");
    until(&mut app, &clean);
    assert_eq!(
        fs::read_to_string(d.vault().join("Welcome.md")).unwrap(),
        "ours\n"
    );

    // a question that is open is about its merge: once that is given up by other means,
    // it is gone — and it does not come back for the next one that stops
    merged(&mut app);
    assert!(matches!(
        &app.overlay,
        Some(Overlay::Ask(Question::GitConflicts { .. }))
    ));
    app.run(Command::GitAbortMerge { expect: None });
    until(&mut app, &clean);
    app.tick(Instant::now());
    assert!(
        app.overlay.is_none() && app.git_conflicts_for.is_none() && !app.git_conflicts_due,
        "{:?}",
        app.overlay
    );

    // (so is the question whether to give a merge up: about the merge that went on when
    // it was asked, and gone with it)
    merged(&mut app);
    typ(&mut app, "a");
    let Some(Overlay::Ask(Question::AbortMerge {
        expect: Some(asked),
    })) = app.overlay.clone()
    else {
        panic!("{:?}", app.overlay)
    };
    assert!(asked.merge.is_some() && asked.branch.as_deref() == Some("trunk"));
    app.run(Command::GitAbortMerge { expect: None });
    until(&mut app, &clean);
    app.tick(Instant::now());
    assert!(app.overlay.is_none(), "{:?}", app.overlay);
    // (and about the branch it is made into: another branch that another program checked
    // out, merging the same commit, is not what was asked about)
    merged(&mut app);
    typ(&mut app, "a");
    assert!(
        matches!(
            &app.overlay,
            Some(Overlay::Ask(Question::AbortMerge { .. }))
        ),
        "{:?}",
        app.overlay
    );
    let git_dir = d.vault().join(".git");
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
        app.tick(Instant::now());
    };
    checked_out(&mut app, "other");
    assert!(app.overlay.is_none() && merging(&app), "{:?}", app.overlay);
    checked_out(&mut app, "trunk");
    app.run(Command::GitAbortMerge { expect: None });
    until(&mut app, &clean);

    // with an agent: `y` begins a session of its own on the agent's tab
    let model = said("I will look at Welcome.md.");
    talk_to(&mut app, &model);
    merged(&mut app);
    assert!(
        screen(&app).contains("y Let the agent help")
            && screen(&app).contains("The agent can propose")
            && !screen(&app).contains("To settle a file yourself"),
        "{}",
        screen(&app)
    );
    typ(&mut app, "y");
    assert!(app.overlay.is_none() && app.core.ws.tab() == Tab::Agent);
    until(&mut app, &|app| {
        session(app).1 == State::Idle && session(app).2.len() == 2
    });
    let (first_session, _, items) = session(&app);
    let Some(Item::User(first)) = items.first() else {
        panic!("{items:?}")
    };
    assert!(
        first.contains("stopped at conflicts")
            && first.contains("~~~~\nWelcome.md\n~~~~")
            && merging(&app),
        "{first}"
    );
    assert!(
        model.asked()[0]
            .body
            .to_string()
            .contains("To settle a merge conflict, go file by file")
    );

    // later, from the panel: `a` asks the agent again, in another session
    let again = said("Again.");
    talk_to(&mut app, &again);
    typ(&mut app, ":git: show<Enter>");
    assert!(
        screen(&app).contains("a: ask the agent"),
        "{}",
        screen(&app)
    );
    typ(&mut app, "a");
    until(&mut app, &|app| {
        session(app).1 == State::Idle
            && session(app).2.len() == 2
            && session(app).0 != first_session
    });
    assert!(app.core.ws.tab() == Tab::Agent && again.asked().len() == 1 && merging(&app));
}

/// The repository of `app` read again, and taken in once the worker has read it.
fn reread(app: &mut App, woken: &notes_git::test_hooks::Woken) {
    let before = notes_git::test_hooks::readings(&app.core).0;
    let mut git = app.core.git.take().unwrap();
    git.refresh(&app.core);
    app.core.git = Some(git);
    // (that very reading: a frame may have taken in one asked for before, or this one with
    // another thing the app was woken for)
    let asked = notes_git::test_hooks::readings(&app.core).0;
    assert!(
        asked > before,
        "the repository was not asked to be read again"
    );
    while notes_git::test_hooks::readings(&app.core).1 < asked {
        woken.wait();
        app.tick(Instant::now());
    }
}

/// A file a pull would change is cyan in the file tree and the bookmarks, one that is
/// changed here as well red, a folder by what is below it; without colours `↓` and `↕`
/// say the same. The status line says before the vault's name how many commits wait —
/// cyan, red where a file clashes —, `⟳` while the remote is checked and `!` after a check
/// that failed (whose words the Git panel has), and gives way with the counts where the
/// row is too narrow.
#[test]
fn what_waits_on_the_remote_is_marked_in_the_tree_and_the_status_line() {
    use notes_git::test_hooks::{commit, held_at, init, local_address, remote_url, upstream_of};
    use ratatui::style::Color;
    let files = [
        ("Welcome.md", "w\n"),
        ("Theirs.md", "before\n"),
        ("Both.md", "before\n"),
        ("Sub/Far.md", "before\n"),
    ];
    let (d, _) = app("gitcoming", &files, 100, 30);
    init(&d.vault());
    commit(&d.vault());
    let changed = Some("theirs\n");
    upstream_of(
        &d.vault(),
        &[
            ("Theirs.md", changed),
            ("Both.md", changed),
            ("Sub/Far.md", changed),
        ],
    );
    fs::write(d.vault().join("Both.md"), "mine\n").unwrap();
    let (mut app, woken) = with_git(&d, 100, 30);
    app.run(Command::ToggleBookmark(Some("Theirs.md".into())));
    let status = |app: &App| screen(app).lines().last().unwrap_or_default().to_string();
    app.theme = Theme { color: true };
    let colour = |app: &App, name: &str| {
        let b = buffer(app);
        let (x, y) = find(&b, name)
            .unwrap_or_else(|| panic!("{name} is not on the screen:\n{}", screen(app)));
        b[(x, y)].fg
    };
    for (name, shown) in [
        ("Theirs", Color::Cyan),
        ("Both", Color::Red),
        ("Sub", Color::Cyan),
        ("Welcome", Color::Reset),
    ] {
        assert_eq!(colour(&app, name), shown, "{name}:\n{}", screen(&app));
    }
    assert!(status(&app).ends_with("↓1 V"), "{}", status(&app));
    assert_eq!(colour(&app, "↓1"), Color::Red, "a file clashes");
    app.left_view = LeftView::Bookmarks;
    assert_eq!(colour(&app, "Theirs"), Color::Cyan, "in the bookmarks");
    app.left_view = LeftView::Files;
    app.theme = Theme { color: false };
    let s = screen(&app);
    assert!(
        s.contains("Theirs ↓")
            && s.contains("Both ↕")
            && s.contains("Sub ↓")
            && !s.contains("Welcome ↓")
            && status(&app).ends_with("↕1 V"),
        "{s}"
    );

    // nothing is changed here any more: the commits wait, nothing clashes
    fs::write(d.vault().join("Both.md"), "before\n").unwrap();
    reread(&mut app, &woken);
    assert!(
        status(&app).ends_with("↓1 V") && screen(&app).contains("Both ↓"),
        "{}",
        screen(&app)
    );
    app.theme = Theme { color: true };
    assert_eq!(colour(&app, "↓1"), Color::Cyan);
    app.theme = Theme { color: false };
    // (a row too narrow for the counts has no room for it either)
    app.size = (30, 30);
    assert!(
        !status(&app).contains("↓1") && status(&app).ends_with(" V"),
        "{}",
        status(&app)
    );
    app.size = (100, 30);

    // a vault whose remote cannot be reached, checked: while it is, and after
    let (other, _) = super::app("gitcoming-failed", &[("Welcome.md", "w\n")], 100, 30);
    init(&other.vault());
    commit(&other.vault());
    remote_url(&other.vault(), &local_address(&other.0.join("Nowhere.git")));
    let (mut app, _woken) = with_git(&other, 100, 30);
    assert!(
        status(&app).ends_with("  V") && !status(&app).contains('!'),
        "nothing to say: {}",
        status(&app)
    );
    let (reached, go) = held_at(&other.vault(), "fetch");
    typ(&mut app, ":git: check for remote changes<Enter>");
    // (begun by the turn of the loop that follows)
    app.tick(Instant::now());
    reached.recv().unwrap();
    assert!(status(&app).ends_with("⟳ V"), "{}", status(&app));
    go.send(()).unwrap();
    until(&mut app, |app| !app.core.git_sync().checking);
    assert!(status(&app).ends_with("! V"), "{}", status(&app));
    typ(&mut app, ":git: show<Enter>");
    assert!(
        screen(&app).contains("The remote could not"),
        "{}",
        screen(&app)
    );
}

/// Commits announced to wait on the remote (`Effect::GitIncoming`) are asked about once
/// nothing else is open: how many, how many files, how many of them are changed here too.
/// `y` pulls them, `s` shows the Git panel, `n` leaves them. Where a pull cannot begin,
/// what to do first is said, and there is no `y`. The question goes by itself once nothing
/// waits, and with the vault.
#[test]
fn what_waits_on_the_remote_is_asked_about_once_nothing_else_is_open() {
    use crate::app::RightView;
    use notes_core::git::Doing;
    use notes_core::vault::Effect;
    use notes_git::test_hooks::{commit, init, known, pushed_by_another, remote_at};
    let (d, _) = app("gitasks", &[("Welcome.md", "w\n")], 100, 30);
    let bare = d.0.join("Remote.git");
    init(&d.vault());
    known(&d.vault());
    commit(&d.vault());
    remote_at(&d.vault(), &bare);
    let (mut app, woken) = with_git(&d, 100, 30);
    let behind = |app: &App| {
        app.core
            .git
            .as_ref()
            .and_then(|git| git.state().repo())
            .and_then(|repo| repo.upstream.as_ref().map(|up| up.behind))
            .filter(|_| app.core.git_doing().is_none())
    };
    let until = |app: &mut App, there: &dyn Fn(&App) -> bool| {
        // (a turn first: what was changed since the last may be asked of git only by one)
        if !there(app) {
            app.tick(Instant::now());
        }
        while !there(app) {
            woken.wait();
            app.tick(Instant::now());
        }
    };
    app.run(Command::GitPush);
    until(&mut app, &|app| behind(app) == Some(0));
    pushed_by_another(&bare, "Theirs.md", "theirs\n");
    app.run(Command::GitFetch);
    until(&mut app, &|app| behind(app) == Some(1));
    let announce = |app: &mut App| {
        app.take_in(vec![Effect::GitIncoming {
            commits: 1,
            files: 1,
            clashes: 0,
            upstream: "origin/trunk".into(),
        }]);
        app.tick(Instant::now());
    };
    let asked = |app: &App| app.overlay == Some(Overlay::Ask(Question::GitIncoming));
    assert!(
        app.overlay.is_none(),
        "nothing was announced: {:?}",
        app.overlay
    );

    // announced while the palette is open: asked once it is closed, never over it
    typ(&mut app, ":");
    announce(&mut app);
    assert!(!asked(&app) && picker(&app).is_some());
    typ(&mut app, "<Esc>");
    app.tick(Instant::now());
    assert!(asked(&app), "{:?}", app.overlay);
    let s = screen(&app);
    assert!(
        [
            "1 new commit on origin/trunk",
            "1 file",
            "y Pull",
            "s Show changes",
            "n Later"
        ]
        .iter()
        .all(|text| s.contains(text))
            && !s.contains("Commit your changes"),
        "{s}"
    );
    // (its answers fit on a terminal of 80 columns, in either language)
    app.size = (80, 30);
    assert!(screen(&app).contains("n Later"), "{}", screen(&app));
    notes_core::i18n::set_lang(1);
    let s = screen(&app);
    notes_core::i18n::set_lang(0);
    assert!(
        s.contains("y Pull") && s.contains("s Änderungen anzeigen") && s.contains("n Später"),
        "{s}"
    );
    app.size = (100, 30);
    // later: left, and not asked again
    typ(&mut app, "n");
    app.tick(Instant::now());
    assert!(app.overlay.is_none());
    // `s`: the Git panel
    announce(&mut app);
    typ(&mut app, "s");
    assert!(
        app.overlay.is_none()
            && app.right
            && app.right_view == RightView::Git
            && app.focus == Focus::Right
    );

    // a change here: no pull can begin, and what to do first is said in its place
    fs::write(d.vault().join("Welcome.md"), "mine\n").unwrap();
    reread(&mut app, &woken);
    announce(&mut app);
    let s = screen(&app);
    assert!(
        s.contains("Commit your changes before you pull.")
            && !s.contains("y Pull")
            && s.contains("s Show changes"),
        "{s}"
    );
    typ(&mut app, "y");
    assert!(
        asked(&app) && app.core.git_doing().is_none(),
        "no pull: {:?}",
        app.core.git_doing()
    );
    typ(&mut app, "n");
    fs::write(d.vault().join("Welcome.md"), "w\n").unwrap();
    reread(&mut app, &woken);

    // pulled elsewhere (here: by a command that is not the question's) while it is asked:
    // it goes by itself
    announce(&mut app);
    assert!(asked(&app));
    app.run(Command::GitPull);
    until(&mut app, &|app| behind(app) == Some(0));
    app.tick(Instant::now());
    assert!(app.overlay.is_none(), "{:?}", app.overlay);
    announce(&mut app);
    assert!(app.overlay.is_none(), "nothing waits: nothing is asked");

    // `y`: pulled
    pushed_by_another(&bare, "Theirs.md", "theirs again\n");
    app.run(Command::GitFetch);
    until(&mut app, &|app| behind(app) == Some(1));
    announce(&mut app);
    typ(&mut app, "y");
    assert!(
        app.overlay.is_none() && app.core.git_doing() == Some(Doing::Pull),
        "{:?}",
        app.core.git_doing()
    );
    until(&mut app, &|app| behind(app) == Some(0));
    assert_eq!(
        fs::read_to_string(d.vault().join("Theirs.md")).unwrap(),
        "theirs again\n"
    );

    // another vault: what was asked of this one's remote is not asked there
    pushed_by_another(&bare, "Theirs.md", "theirs once more\n");
    app.run(Command::GitFetch);
    until(&mut app, &|app| behind(app) == Some(1));
    announce(&mut app);
    assert!(asked(&app));
    fs::create_dir_all(d.0.join("W")).unwrap();
    fs::write(d.0.join("W/Other.md"), "o\n").unwrap();
    let (_, fx) = app.core.open_vault(d.0.join("W"), &mut app.docs);
    app.take_in(fx);
    app.tick(Instant::now());
    assert!(app.overlay.is_none(), "{:?}", app.overlay);
}

/// Whether the remote is checked in the background, and how often, are entries of the
/// settings list, as on the window's settings page Git.
#[test]
fn the_checks_of_the_remote_are_entries_of_the_settings_list() {
    let (_d, mut app) = app("gitchecks", &[("Welcome.md", "w\n")], 120, 30);
    typ(&mut app, ":open settings<Enter>");
    let s = screen(&app);
    assert!(
        s.lines()
            .any(|l| l.contains("Git: Check the remote in the background") && l.contains("on"))
            && s.lines()
                .any(|l| l.contains("Git: Minutes between checks") && l.contains('5')),
        "{s}"
    );
    typ(&mut app, "<C-u>check the remote<Enter>");
    assert!(
        !app.core.stored.git_auto_fetch && picker(&app) == Some(PKind::Settings),
        "turned over, and the list stays"
    );
    typ(&mut app, "<C-u>minutes between<Enter>");
    assert!(
        matches!(asked(&app), Some((Ask::Pref(crate::pick::PrefText::FetchMinutes), text, None)) if text == "5"),
        "{:?}",
        asked(&app)
    );
    assert!(screen(&app).contains("(1 to 1440)"), "{}", screen(&app));
    typ(&mut app, "0<Enter>");
    assert!(
        asked(&app)
            .and_then(|a| a.2)
            .is_some_and(|e| e.contains("1 to 1440"))
            && app.core.stored.git_fetch_minutes == 5
    );
    typ(&mut app, "<C-u>15<Enter>");
    assert_eq!(app.core.stored.git_fetch_minutes, 15);
}
