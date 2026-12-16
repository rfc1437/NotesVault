//! Moving is the same in every place: the table holds each list and view to the movement
//! group (`keys::MOVING`) and each line typed into to its letters (`keys::TYPING`), and the
//! keys move what each place has, through the app on a vault of the test's own.
use super::screens::FILES;
use super::*;
use crate::app::{Focus, LeftView, Overlay, RightView};
use crate::editor::Vim;
use crate::keys::{Act, Ctx, KEYS, MOVING, Pre, TYPING, lookup};
use crate::pick::PKind;
use notes_core::command::Command;
use notes_core::workspace::Tab;
use std::path::Path;

fn note(rel: &str) -> Tab {
    Tab::Note(rel.into())
}

fn ch(c: char) -> KeyEvent {
    key(
        KeyCode::Char(c),
        if c.is_uppercase() {
            KeyModifiers::SHIFT
        } else {
            KeyModifiers::NONE
        },
    )
}

fn ctrl(c: char) -> KeyEvent {
    key(KeyCode::Char(c), KeyModifiers::CONTROL)
}

fn is_move(a: &Option<Act>) -> bool {
    matches!(
        a,
        Some(
            Act::Down
                | Act::Up
                | Act::Top
                | Act::Bottom
                | Act::HalfDown
                | Act::HalfUp
                | Act::PageDown
                | Act::PageUp
        )
    )
}

/// The places that are neither a list or view to move in nor a line typed into, and why:
/// a test fails for a place added to the table that is in none of the three lists.
const NEITHER: &[Ctx] = &[
    // what holds for the places, not a place
    Ctx::Global,
    Ctx::Move,
    // the key after a prefix: one key, then back
    Ctx::Window,
    Ctx::G,
    Ctx::Z,
    // a question (r/o, y/n): nothing to move between
    Ctx::Conflict,
    Ctx::Confirm,
    Ctx::QuitAsk,
    // vim's own keys (edtui): they move as vim does
    Ctx::Editor(Vim::Normal),
    Ctx::Editor(Vim::Visual),
];

/// Every list and view moves with the same keys, vim's and their others; `h` and `l` are
/// bound in each (what they mean is the place's); a place typed into takes every plain
/// letter as text, and moves its list with control keys that are no editing of the line.
#[test]
fn every_place_moves_with_the_same_keys() {
    for b in KEYS {
        assert!(
            MOVING.contains(&b.ctx) || TYPING.contains(&b.ctx) || NEITHER.contains(&b.ctx),
            "{:?} is in no list of tests/moves.rs",
            b.ctx
        );
    }
    let down = [ch('j'), key(KeyCode::Down, KeyModifiers::NONE)];
    let up = [ch('k'), key(KeyCode::Up, KeyModifiers::NONE)];
    for &ctx in MOVING {
        for k in down.iter().chain(&up).chain(&[
            ch('G'),
            ctrl('d'),
            ctrl('u'),
            ctrl('f'),
            ctrl('b'),
            key(KeyCode::PageDown, KeyModifiers::NONE),
            key(KeyCode::PageUp, KeyModifiers::NONE),
            key(KeyCode::Home, KeyModifiers::NONE),
            key(KeyCode::End, KeyModifiers::NONE),
        ]) {
            assert!(is_move(&lookup(ctx, k)), "{ctx:?}: {:?} moves", k.code);
        }
        assert!(
            down.iter().all(|k| lookup(ctx, k) == Some(Act::Down))
                && up.iter().all(|k| lookup(ctx, k) == Some(Act::Up)),
            "{ctx:?}"
        );
        assert_eq!(
            lookup(ctx, &ch('g')),
            Some(Act::Prefix(Pre::G)),
            "{ctx:?}: g waits for g (first), t, T"
        );
        for c in ['h', 'l'] {
            assert!(lookup(ctx, &ch(c)).is_some(), "{ctx:?}: {c} is bound");
        }
        // the arrows are what h and l are
        assert_eq!(
            lookup(ctx, &key(KeyCode::Left, KeyModifiers::NONE)),
            lookup(ctx, &ch('h')),
            "{ctx:?}"
        );
        assert_eq!(
            lookup(ctx, &key(KeyCode::Right, KeyModifiers::NONE)),
            lookup(ctx, &ch('l')),
            "{ctx:?}"
        );
    }
    assert_eq!(
        (
            lookup(Ctx::G, &ch('g')),
            lookup(Ctx::G, &ch('t')),
            lookup(Ctx::G, &ch('T'))
        ),
        (Some(Act::Top), Some(Act::NextTab), Some(Act::PrevTab))
    );
    for &ctx in TYPING {
        for c in [
            'h', 'j', 'k', 'l', 'g', 'G', 'q', 'x', 'd', 'z', '/', ':', '?',
        ] {
            assert_eq!(lookup(ctx, &ch(c)), None, "{ctx:?}: {c} is typed");
        }
    }
    // a line (not the editor): Backspace where the terminal sends ^H, the shell's keys
    for ctx in [Ctx::Query, Ctx::Find, Ctx::Picker, Ctx::Prompt] {
        for c in ['h', 'u', 'a', 'e', 'w', 'd'] {
            assert_eq!(
                lookup(ctx, &ctrl(c)),
                None,
                "{ctx:?}: Ctrl-{c} edits the line"
            );
        }
    }
    // a line with a list under it moves it with Ctrl-j, Ctrl-n and ↓ (the search's goes into it)
    for ctx in [Ctx::Picker, Ctx::Find, Ctx::Complete, Ctx::Query] {
        let next = lookup(ctx, &ctrl('j'));
        assert!(
            next.is_some()
                && [ctrl('n'), key(KeyCode::Down, KeyModifiers::NONE)]
                    .iter()
                    .all(|k| lookup(ctx, k) == next),
            "{ctx:?}"
        );
    }
    for ctx in [Ctx::Picker, Ctx::Find, Ctx::Complete] {
        let prev = lookup(ctx, &ctrl('k'));
        assert!(
            prev.is_some()
                && [ctrl('p'), key(KeyCode::Up, KeyModifiers::NONE)]
                    .iter()
                    .all(|k| lookup(ctx, k) == prev),
            "{ctx:?}"
        );
    }
    for ctx in [Ctx::Picker, Ctx::Find] {
        assert_eq!(
            (lookup(ctx, &ctrl('f')), lookup(ctx, &ctrl('b'))),
            (Some(Act::PageDown), Some(Act::PageUp)),
            "{ctx:?}"
        );
    }
    // a prompt has no list: Ctrl-k is the shell's there
    assert_eq!(lookup(Ctx::Prompt, &ctrl('k')), None);
    // Ctrl-w waits for its key everywhere but in a line typed into (there it takes a word away)
    for ctx in [
        Ctx::Tree,
        Ctx::Search,
        Ctx::Bookmarks,
        Ctx::Main,
        Ctx::Base,
        Ctx::Recovery,
        Ctx::Right,
        Ctx::Editor(Vim::Normal),
    ] {
        assert_eq!(
            lookup(ctx, &ctrl('w')),
            Some(Act::Prefix(Pre::Window)),
            "{ctx:?}"
        );
    }
}

/// The tree: `j` `k` `gg` `G` and the pages; `l` on a file opens it and goes to the note, `h`
/// there comes back to the tree (left, then left again: up the folders).
#[test]
fn the_tree_moves_and_walks_left_and_right() {
    let (_d, mut app) = app("mv-tree", FILES, 100, 12);
    typ(&mut app, "<Tab>");
    assert_eq!(app.ctx(), Ctx::Tree);
    let sel = |app: &App| app.tree_index(&app.tree_rows());
    let n = app.tree_rows().len();
    typ(&mut app, "G");
    assert_eq!(sel(&app), n - 1);
    typ(&mut app, "g");
    assert_eq!((app.ctx(), sel(&app)), (Ctx::G, n - 1), "g alone waits");
    assert!(
        screen(&app).contains("g: g first, t next tab"),
        "the status bar says what may follow"
    );
    typ(&mut app, "g");
    assert_eq!((app.ctx(), sel(&app)), (Ctx::Tree, 0));
    let h = crate::draw::list_area(app.areas().unwrap().left.unwrap(), true).height as usize;
    typ(&mut app, "<C-d>");
    assert_eq!(sel(&app), h / 2);
    typ(&mut app, "<C-u><C-f>");
    assert_eq!(sel(&app), h);
    typ(&mut app, "<C-b>jjk");
    assert_eq!(sel(&app), 1);
    typ(&mut app, "<End><Home>");
    assert_eq!(sel(&app), 0);
    // Welcome, the last row: l opens it, the note has the focus; h goes back to the row
    typ(&mut app, "Gl");
    assert_eq!(
        (app.core.ws.tab(), app.focus),
        (note("Welcome.md"), Focus::Main)
    );
    typ(&mut app, "h");
    assert_eq!(
        (app.focus, app.tree_sel.as_deref()),
        (Focus::Tree, Some(Path::new("Welcome.md")))
    );
    // in a folder: h closes it, then up to the folder above; l opens it again and goes in
    typ(&mut app, "gg");
    typ(&mut app, "ljl");
    assert_eq!(
        app.tree_sel.as_deref(),
        Some(Path::new("Projects/Deep/Inner.md")),
        "into Deep, onto its note"
    );
    typ(&mut app, "hh");
    assert_eq!(app.tree_sel.as_deref(), Some(Path::new("Projects/Deep")));
}

/// The search results and the bookmarks move as the tree does; `l` (or Enter) opens the
/// entry, as `l` opens a file of the tree; a typed `j` `k` `h` `l` is text in the search line.
#[test]
fn the_search_results_and_the_bookmarks_move_alike() {
    let files = [
        ("Welcome.md", "w"),
        ("A.md", "needle\n"),
        ("B.md", "needle\n"),
        ("C.md", "needle\n"),
    ];
    let (_d, mut app) = app("mv-search", &files, 100, 20);
    typ(&mut app, "Shjkl<BS><BS><BS><BS>needle");
    assert_eq!(
        (app.search.text.as_str(), app.ctx()),
        ("needle", Ctx::Query),
        "hjkl typed, then taken back"
    );
    typ(&mut app, "<C-h>e");
    assert_eq!(app.search.text, "needle", "Ctrl-h is Backspace");
    typ(&mut app, "<C-j>");
    assert_eq!(
        app.ctx(),
        Ctx::Search,
        "Ctrl-j goes to the results, as Enter and ↓ do"
    );
    // the results: a note, then its line, for each of the three
    let n = app.search_rows().iter().filter(|r| r.go.is_some()).count();
    assert_eq!(n, 6);
    typ(&mut app, "G");
    assert_eq!(app.search_sel, 5);
    typ(&mut app, "kgg");
    assert_eq!(app.search_sel, 0);
    typ(&mut app, "jj<C-u>");
    assert_eq!(app.search_sel, 0);
    let third = app.search_rows().into_iter().filter_map(|r| r.go).nth(2);
    let Some(crate::app::Go::Open(rel)) = third else {
        panic!("a note: {third:?}")
    };
    typ(&mut app, "jjl");
    assert_eq!(
        (app.core.ws.tab(), app.focus),
        (Tab::Note(rel), Focus::Main)
    );
    // the bookmarks
    for f in ["A.md", "B.md", "C.md"] {
        app.run(Command::ToggleBookmark(Some(f.into())));
    }
    typ(&mut app, "M");
    assert_eq!(app.ctx(), Ctx::Bookmarks);
    typ(&mut app, "Gk");
    assert_eq!(app.mark_sel, 1);
    typ(&mut app, "ggj<Right>");
    assert_eq!((app.core.ws.tab(), app.focus), (note("B.md"), Focus::Main));
    typ(&mut app, "<C-w>h<C-f>");
    assert_eq!((app.ctx(), app.mark_sel), (Ctx::Bookmarks, 2));
}

/// Each view of the right sidebar moves alike; `h` and `l` go through the views; `l` in the
/// note goes to the sidebar, `h` and `Ctrl-w h` back.
#[test]
fn the_right_sidebar_views_move_alike() {
    let files = [
        (
            "Welcome.md",
            "# One\n\n## Two\n\n## Three\n\n#a #b #c [[A]] [[B]] [[C]]\n",
        ),
        ("A.md", "[[Welcome]]"),
        ("B.md", "[[Welcome]]"),
        ("C.md", "[[Welcome]] Welcome"),
    ];
    let (_d, mut app) = app("mv-right", &files, 120, 20);
    typ(&mut app, "l");
    assert_eq!(app.focus, Focus::Main, "no right sidebar shown: l stays");
    typ(&mut app, "B<C-w>h");
    assert_eq!(app.focus, Focus::Main);
    typ(&mut app, "l");
    assert_eq!(app.focus, Focus::Right);
    for view in [
        RightView::Backlinks,
        RightView::Outgoing,
        RightView::Tags,
        RightView::Outline,
    ] {
        assert_eq!(app.right_view, view);
        let n = app.right_rows().iter().filter(|r| r.go.is_some()).count();
        assert!(n >= 3, "{view:?}: {n}");
        typ(&mut app, "G");
        assert_eq!(app.right_sel, n - 1, "{view:?}");
        typ(&mut app, "k");
        assert_eq!(app.right_sel, n - 2, "{view:?}");
        typ(&mut app, "gg");
        assert_eq!(app.right_sel, 0, "{view:?}");
        typ(&mut app, "j<C-d><End><C-b>");
        assert_eq!(app.right_sel, 0, "{view:?}");
        typ(&mut app, "l");
    }
    // (the last views are git's, which list nothing of a vault in no repository)
    assert_eq!(app.right_view, RightView::Git);
    typ(&mut app, "l");
    assert_eq!(app.right_view, RightView::History);
    typ(&mut app, "l");
    assert_eq!(app.right_view, RightView::Backlinks, "round to the first");
    typ(&mut app, "hhh");
    assert_eq!(app.right_view, RightView::Outline);
    typ(&mut app, "<C-w>h");
    assert_eq!(app.focus, Focus::Main);
    // the note itself: h to the tree, l to the right sidebar
    typ(&mut app, "h");
    assert_eq!(app.focus, Focus::Tree);
}

/// A base's rows move with `j` `k` `gg` `G` and the pages, its columns with `h` `l`.
#[test]
fn a_base_moves_its_rows_and_columns() {
    let (_d, mut app) = app("mv-base", super::views::BOOKS, 40, 16);
    app.left = false;
    app.run(Command::Open {
        rel: "Library.base".into(),
        new_tab: false,
    });
    let bv = |app: &App| app.base_view().unwrap();
    typ(&mut app, "G");
    assert_eq!(bv(&app).sel, 2);
    typ(&mut app, "k");
    assert_eq!(bv(&app).sel, 1);
    typ(&mut app, "gg");
    assert_eq!(bv(&app).sel, 0);
    typ(&mut app, "<C-d>");
    assert!(bv(&app).sel > 0);
    typ(&mut app, "<C-b>");
    assert_eq!(bv(&app).sel, 0);
    typ(&mut app, "ll");
    assert_eq!(bv(&app).col, 2);
    typ(&mut app, "h<Left>");
    assert_eq!(bv(&app).col, 0);
    typ(&mut app, "<Right>");
    assert_eq!(bv(&app).col, 1);
}

/// The file recovery: `j` `k` `gg` `G` choose, `l` goes into a file's snapshots and `h` back,
/// the pages and `Ctrl-e` `Ctrl-y` scroll the snapshot shown.
#[test]
fn the_file_recovery_moves_alike() {
    let (_d, mut app) = app(
        "mv-recovery",
        &[("Plan.md", "now\n"), ("Welcome.md", "w")],
        100,
        12,
    );
    let long = "line\n".repeat(60);
    for t in ["one\n", "two\n", long.as_str()] {
        app.core
            .vault
            .snap_new(Path::new("Plan.md"), t.as_bytes())
            .unwrap();
    }
    typ(&mut app, ":file recovery<Enter>");
    assert_eq!(app.ctx(), Ctx::Recovery);
    typ(&mut app, "l");
    let rec = |app: &App| app.recovery.clone().unwrap();
    assert!(
        rec(&app).snaps.as_ref().is_some_and(|s| s.len() == 3),
        "into the snapshots"
    );
    typ(&mut app, "G");
    assert_eq!(rec(&app).snap, 2);
    typ(&mut app, "ggj");
    assert_eq!(rec(&app).snap, 1);
    typ(&mut app, "k");
    assert_eq!(rec(&app).snap, 0, "the newest: the long one");
    typ(&mut app, "<C-e><C-e><C-y>");
    assert_eq!(rec(&app).scroll, 1);
    // (by the rows of the snapshot in sight: under the title and its blank row)
    let rows = app.main_size().1 - 2;
    typ(&mut app, "<C-d>");
    assert_eq!(rec(&app).scroll, 1 + rows / 2);
    typ(&mut app, "<C-u><C-f>");
    assert_eq!(rec(&app).scroll, 1 + rows - 1);
    typ(&mut app, "<C-b><C-b>");
    assert_eq!(rec(&app).scroll, 0);
    typ(&mut app, "h");
    assert!(rec(&app).snaps.is_none(), "back to the files");
}

/// A picker (the settings, the vault manager, the palette) is typed into: `h` `j` `k` `l` are
/// letters there; its list moves with `Ctrl-j` `Ctrl-k`, `Ctrl-n` `Ctrl-p`, the arrows and
/// the pages; a prompt takes the letters too.
#[test]
fn a_picker_moves_with_control_keys_and_takes_the_letters() {
    let (_d, mut app) = app("mv-picker", FILES, 100, 20);
    let sel = |app: &App| match &app.overlay {
        Some(Overlay::Picker(p)) => (p.kind.clone(), p.field.text.clone(), p.sel),
        _ => panic!("no picker"),
    };
    typ(&mut app, ":open settings<Enter>");
    assert_eq!(sel(&app), (PKind::Settings, String::new(), 0));
    typ(&mut app, "<C-j><C-n><Down>");
    assert_eq!(sel(&app).2, 3);
    typ(&mut app, "<C-k><C-p>");
    assert_eq!(sel(&app).2, 1);
    typ(&mut app, "<C-f>");
    assert!(sel(&app).2 > 1);
    typ(&mut app, "<C-b><Up>");
    assert_eq!(sel(&app).2, 0);
    typ(&mut app, "hjkl");
    assert_eq!(sel(&app).1, "hjkl", "typed");
    typ(&mut app, "<C-h><C-h><C-u>");
    assert_eq!(sel(&app).1, "", "Ctrl-h takes a char back, Ctrl-u the line");
    typ(&mut app, "<Esc>:manage vaults<Enter>");
    assert_eq!(sel(&app).0, PKind::ManageVaults);
    typ(&mut app, "<C-j>");
    assert_eq!(sel(&app).2, 1);
    typ(&mut app, "<Esc>");
    // a prompt: the letters are its text
    typ(&mut app, "<F2><C-u>jkgGqx<Esc>");
    assert!(app.overlay.is_none() && !app.quit);
    // the find in the note: letters typed, Ctrl-j and Ctrl-k to the matches
    typ(&mut app, "/hjkl");
    assert_eq!(
        (app.ctx(), app.find.as_ref().map(|f| f.field.text.clone())),
        (Ctx::Find, Some("hjkl".to_string()))
    );
    typ(&mut app, "<Esc>");
}

/// `Ctrl-w` and then `h` `l` `w` `W` `p` `c`, from the lists and the note alike, as from the
/// editor; `gt` `gT` in the editor's normal mode, its own `g` keys untouched.
#[test]
fn window_keys_and_tab_keys_work_everywhere() {
    let (_d, mut app) = app("mv-window", FILES, 140, 20);
    app.right = true;
    // the note, then right and left as far as there are panels
    typ(&mut app, "<C-w>l");
    assert_eq!(app.focus, Focus::Right);
    typ(&mut app, "<C-w>l");
    assert_eq!(app.focus, Focus::Right, "none further");
    typ(&mut app, "<C-w>h<C-w>h");
    assert_eq!(app.focus, Focus::Tree);
    typ(&mut app, "<C-w>p");
    assert_eq!(app.focus, Focus::Main, "the panel before");
    typ(&mut app, "<C-w>p");
    assert_eq!(app.focus, Focus::Tree, "and back");
    typ(&mut app, "<C-w>w<C-w>w<C-w><C-w>");
    assert_eq!(app.focus, Focus::Tree, "round");
    typ(&mut app, "<C-w>W");
    assert_eq!(app.focus, Focus::Right);
    typ(&mut app, "<C-w>q");
    assert_eq!(
        (app.focus, app.quit, app.ctx()),
        (Focus::Right, false, Ctx::Right),
        "any other key: nothing"
    );
    // the tab closed (vim's Ctrl-w c), from a list
    app.run(Command::Open {
        rel: "Sample.md".into(),
        new_tab: true,
    });
    typ(&mut app, "<C-w>h<C-w>h");
    assert_eq!(app.ctx(), Ctx::Tree);
    typ(&mut app, "<C-w>c");
    assert_eq!(app.core.ws.tabs.len(), 1);
    // the editor: gt, gT go to the tabs; gg, gj and the rest stay vim's
    app.run(Command::Open {
        rel: "Other.md".into(),
        new_tab: true,
    });
    typ(&mut app, "<C-w>l");
    assert_eq!(app.focus, Focus::Main);
    typ(&mut app, "eG");
    assert_eq!(app.ctx(), Ctx::Editor(Vim::Normal));
    let row = |app: &App| app.editor().unwrap().state.borrow().cursor.row;
    assert!(row(&app) > 0);
    typ(&mut app, "gg");
    assert_eq!(row(&app), 0, "gg is the editor's");
    typ(&mut app, "gT");
    assert_eq!(
        (app.core.ws.active, app.core.ws.tab()),
        (0, note("Welcome.md"))
    );
    typ(&mut app, "gt");
    assert_eq!(
        (app.core.ws.active, app.ctx()),
        (1, Ctx::Editor(Vim::Normal))
    );
    typ(&mut app, "j");
    assert_eq!(row(&app), 1, "the g was forgotten: j alone");
    typ(&mut app, "dgg");
    assert!(
        app.core
            .vault
            .note(Path::new("Other.md"))
            .unwrap()
            .text
            .starts_with("Intro"),
        "d with gg is still vim's"
    );
    // the left sidebar's own: Ctrl-w goes there from the editor too, the editor staying
    typ(&mut app, "<C-w>h");
    assert_eq!((app.focus, app.left_view), (Focus::Tree, LeftView::Files));
    assert!(app.editors.values().any(|e| e.on));
}

/// The note moves as the lists do (`gg`, `G`, the pages, `Home`, `End`); `zt` `zz` `zb` put
/// the link selected at the top, the middle, the bottom of what is shown (vim's, for the
/// line of its cursor); without one selected it says how to get one.
#[test]
fn the_note_moves_alike_and_shows_the_link_selected_where_asked() {
    let text = format!(
        "{}[[Far]]\n{}",
        "line\n\n".repeat(30),
        "more\n\n".repeat(30)
    );
    let (_d, mut app) = app("mv-note", &[("Welcome.md", text.as_str())], 80, 14);
    app.left = false;
    let (_, h) = app.main_size();
    let max = app.page().unwrap().lines.len() - h;
    typ(&mut app, "G");
    assert_eq!(app.view().scroll, max);
    typ(&mut app, "gg<C-f>");
    assert_eq!(app.view().scroll, h - 1);
    typ(&mut app, "<C-b><C-d>");
    assert_eq!(app.view().scroll, h / 2);
    typ(&mut app, "<Home>zz");
    assert!(
        app.msg
            .as_ref()
            .is_some_and(|m| m.text.contains("Move to a link or a task first"))
    );
    typ(&mut app, "n");
    let row = app.page().unwrap().links[0].row;
    typ(&mut app, "zt");
    assert_eq!(app.view().scroll, row);
    typ(&mut app, "zz");
    assert_eq!(app.view().scroll, row - h / 2);
    typ(&mut app, "zb");
    assert_eq!(app.view().scroll, row + 1 - h);
    typ(&mut app, "zq");
    assert_eq!(
        (app.view().scroll, app.ctx()),
        (row + 1 - h, Ctx::Main),
        "any other key after z: nothing"
    );
}
