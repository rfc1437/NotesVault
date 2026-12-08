//! The sidebars' lists: the search (typed into, its results with what was found marked,
//! opened at their line), the right sidebar's outgoing links, tags and unlinked mentions.
use super::screens::same;
use super::*;
use crate::app::{Focus, Go, LeftView, Look, RightView};
use crate::keys::Ctx;
use notes_core::workspace::Tab;
use ratatui::style::Modifier;
use std::path::Path;

fn note(rel: &str) -> Tab {
    Tab::Note(rel.into())
}

/// `S` (or `/` outside the note) shows the search and takes what is typed (letters are no
/// commands there); Enter (or Ctrl-j, ↓) goes
/// to the results: each note found and its lines, the search marked in them; Enter opens a
/// line's note at that line, `t` in a new tab; Esc goes back to the note.
#[test]
fn the_search_finds_marks_and_opens_at_the_line() {
    let long = format!("# Long\n\n{}the Needle is here\n{}", "filler\n".repeat(40), "more\n".repeat(40));
    let files = [("Welcome.md", "no match"), ("Long.md", long.as_str()), ("Projects/Hay.md", "needle one\nneedle two\nneedle three\nneedle four")];
    let (_d, mut app) = app("search", &files, 100, 20);
    typ(&mut app, "S");
    assert_eq!((app.left, app.left_view, app.focus, app.ctx()), (true, LeftView::Search, Focus::Tree, Ctx::Query));
    assert_eq!(app.search_rows()[0].text, "Tip: #tag finds notes with that tag.");
    assert!(screen(&app).contains("Tip: #tag finds notes"), "wrapped in the sidebar");
    typ(&mut app, "nEEdle");
    assert!(!app.quit && app.search.text == "nEEdle", "q and the others are typed");
    let rows = app.search_rows();
    assert_eq!(rows[0].text, "Results  2");
    let hits: Vec<(&str, Look)> = rows.iter().map(|r| (r.text.as_str(), r.look)).collect();
    assert_eq!(hits[1..4], [("Long", Look::Item), ("  the Needle is here", Look::Hit), ("Hay", Look::Item)]);
    assert_eq!(rows.last().unwrap().text, "  +1 more lines");
    assert_eq!(rows[2].go, Some(Go::At("Long.md".into(), 42)));
    let b = buffer(&app);
    let (x, y) = find(&b, "Needle").expect("the hit on the screen");
    assert!(b[(x, y)].modifier.contains(Modifier::REVERSED) && !b[(x - 2, y)].modifier.contains(Modifier::REVERSED), "the search is marked");
    assert!(screen(&app).lines().any(|l| l.contains("Hay") && l.contains("Projects")));
    typ(&mut app, "<Enter>");
    assert_eq!(app.ctx(), Ctx::Search);
    typ(&mut app, "j<Enter>");
    assert_eq!((app.core.ws.tab(), app.focus), (note("Long.md"), Focus::Main));
    let row = app.page().unwrap().row_of(42);
    assert!(row > 10 && app.view().scroll == row, "{} {row}", app.view().scroll);
    // the search stays; a hit of the other note in a new tab
    typ(&mut app, "<Tab>");
    assert_eq!(app.ctx(), Ctx::Search);
    typ(&mut app, "jjt");
    assert_eq!((app.core.ws.tab(), app.core.ws.tabs.len()), (note("Projects/Hay.md"), 2));
    typ(&mut app, "S");
    assert_eq!(app.ctx(), Ctx::Query);
    typ(&mut app, "<C-u>zzz<Esc>");
    assert_eq!(app.ctx(), Ctx::Search);
    assert!(screen(&app).contains("No matches."));
    typ(&mut app, "<Esc>");
    assert_eq!(app.focus, Focus::Main);
}

/// The right sidebar's other views: the links of the note (one not made yet said so, made
/// when followed), every tag with its count (Enter searches for it), the notes that name
/// the note without a link under its backlinks; as the core tells them.
#[test]
fn a_link_to_a_folder_is_listed_as_its_readme_or_as_a_folder() {
    let files = [("Welcome.md", "[a](Docs/) [b](Bare/) [c](Gone/)
"), ("Docs/README.md", "docs"), ("Bare/Note.md", "")];
    let (d, mut app) = app("folderlinks", &files, 120, 16);
    typ(&mut app, "Bl");
    assert_eq!(app.right_view, RightView::Outgoing);
    let texts: Vec<String> = app.right_rows().into_iter().map(|r| r.text).collect();
    assert_eq!(texts, ["Outgoing links", "Docs/", "Bare  (is a folder)", "Gone  (not created yet)"]);
    // the folder without a README is shown in the file list: no note is made for it
    typ(&mut app, "j<Enter>");
    assert_eq!((app.focus, app.tree_sel.clone()), (Focus::Tree, Some(PathBuf::from("Bare"))));
    assert!(!d.vault().join("Bare.md").exists());
    assert_eq!(app.core.ws.tab(), note("Welcome.md"));
}

#[test]
fn the_right_sidebar_lists_links_tags_and_mentions() {
    let files = [("Welcome.md", "See [[Other]] and [[Nowhere]]. #Work\n"), ("Other.md", "Welcome back #work #home"), ("Third.md", "a welcome word")];
    let (d, mut app) = app("rightviews", &files, 120, 16);
    typ(&mut app, "B");
    let texts = |app: &App| app.right_rows().into_iter().map(|r| r.text).collect::<Vec<_>>();
    assert_eq!(texts(&app), ["Linked mentions  0", "No backlinks found.", "", "Unlinked mentions  2", "Other", "Third"]);
    let unl = app.core.vault.unlinked_mentions(Path::new("Welcome.md"), "Welcome");
    assert_eq!(unl.len(), 2);
    typ(&mut app, "l");
    assert_eq!(app.right_view, RightView::Outgoing);
    assert_eq!(texts(&app), ["Outgoing links", "Other", "Nowhere  (not created yet)"]);
    assert_eq!(app.core.vault.outgoing(Path::new("Welcome.md")).len(), 2);
    let s = screen(&app);
    assert!(s.contains("→ Outgoing") || s.contains("Outgoing ·"), "{s}");
    typ(&mut app, "j<Enter>");
    assert_eq!(app.core.ws.tab(), note("Nowhere.md"));
    assert!(d.vault().join("Nowhere.md").exists());
    typ(&mut app, "l");
    assert_eq!(app.right_view, RightView::Tags);
    let rows = app.right_rows();
    assert_eq!(rows.iter().map(|r| (r.text.as_str(), r.extra.as_str())).collect::<Vec<_>>(), [("#home", "1"), ("#work", "2")]);
    assert!(screen(&app).lines().any(|l| l.contains("#work") && l.trim_end().ends_with('2')));
    typ(&mut app, "j<Enter>");
    assert_eq!((app.left_view, app.search.text.as_str(), app.focus, app.ctx()), (LeftView::Search, "#work", Focus::Tree, Ctx::Search));
    assert_eq!(app.search_rows()[0].text, "Results  2");
    typ(&mut app, "<Esc>B");
    assert!(!app.right);
}

/// The search and the bookmarks in the left sidebar, as drawn.
#[test]
fn the_left_sidebar_views_on_the_screen() {
    let (_d, mut app) = app("leftscreen", &[("Welcome.md", "Hello there\n"), ("Plan.md", "say hello\n")], 72, 10);
    typ(&mut app, "Shello");
    same(
        &screen(&app),
        "
 Welcome
 ‹ ›  Welcome
 ▤ / Search  ★       │ Welcome
 / hello             │
 Results  2          │ Hello there
 Plan                │
   say hello         │
 Welcome             │
   Hello there       │
 READ   ? keys                   0 backlinks  2 words  12 characters  V",
    );
    app.run(notes_core::command::Command::ToggleBookmark(None));
    typ(&mut app, "<Esc>M");
    same(
        &screen(&app),
        "
 Welcome
 ‹ ›  Welcome ★
 ▤ / ★ Bookmarks     │ Welcome
 Welcome             │
                     │ Hello there
                     │
                     │
                     │
                     │
 READ   ? keys                   0 backlinks  2 words  12 characters  V",
    );
}
