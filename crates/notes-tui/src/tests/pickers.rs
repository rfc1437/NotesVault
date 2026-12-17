//! The pickers: the command palette, the quick switcher, the templates, the notes to merge
//! into, the folders to move to, the vaults, the layouts; each typed into, moved in, taken.
use super::screens::{FILES, same};
use super::*;
use crate::app::Overlay;
use crate::pick::{self, PKind};
use notes_core::command::Command;
use notes_core::workspace::Tab;
use std::path::Path;

fn note(rel: &str) -> Tab {
    Tab::Note(rel.into())
}

fn kind(app: &App) -> Option<PKind> {
    match &app.overlay {
        Some(Overlay::Picker(p)) => Some(p.kind.clone()),
        _ => None,
    }
}

/// The names the picker lists now.
fn names(app: &App) -> Vec<String> {
    match &app.overlay {
        Some(Overlay::Picker(p)) => pick::items(app, p).into_iter().map(|i| i.name).collect(),
        _ => vec![],
    }
}

/// `:` and Ctrl-p open the palette, which runs a command of the core's catalogue by its
/// name; each entry shows the key it is on in the terminal. Esc closes it.
#[test]
fn the_palette_runs_a_catalogue_command() {
    let (d, mut app) = app("palette", FILES, 100, 24);
    typ(&mut app, ":");
    assert_eq!(kind(&app), Some(PKind::Commands));
    // all of them, alphabetical before anything is typed (as the window's)
    let all = names(&app);
    assert!(
        all.len() > 30
            && all
                .windows(2)
                .all(|w| w[0].to_lowercase() <= w[1].to_lowercase()),
        "{all:?}"
    );
    assert!(
        !all.iter().any(|n| n.contains("Live Preview")),
        "the same as the editor here"
    );
    typ(&mut app, "<Esc><C-p>daily");
    assert_eq!(names(&app)[0], "Open today's daily note");
    typ(&mut app, "<Enter>");
    let (day, _) = notes_core::clock::date_time();
    assert!(app.overlay.is_none());
    assert_eq!(app.core.ws.tab(), note(&format!("{day}.md")));
    assert!(d.vault().join(format!("{day}.md")).exists());
    // the keys beside the names, as the terminal has them
    typ(&mut app, ":new");
    let s = screen(&app);
    assert!(s.contains("Command palette") && s.contains("› new"), "{s}");
    let row = s
        .lines()
        .find(|l| l.contains("Create new note"))
        .expect("the entry");
    assert!(row.contains("Ctrl-n"), "{row}");
    assert!(
        s.lines()
            .any(|l| l.contains("New tab") && l.contains("Ctrl-t")),
        "{s}"
    );
    typ(&mut app, "<Down><Up><C-n>");
    assert!(matches!(&app.overlay, Some(Overlay::Picker(p)) if p.sel == 1));
    typ(&mut app, "<C-c>");
    assert!(
        app.overlay.is_none() && !app.quit,
        "Ctrl-c closes the picker"
    );
}

/// Every entry of the palette runs on a small vault, from the note or from the editor,
/// without a panic, and leaves the app in a state it can draw and go on from; a picker or a
/// prompt it opens closes with Esc.
#[test]
fn every_palette_entry_runs() {
    let n = pick::commands().len();
    for i in 0..n {
        for editing in [false, true] {
            let (_d, mut app) = app(&format!("every{i}{editing}"), FILES, 100, 24);
            app.run(Command::Open {
                rel: "Other.md".into(),
                new_tab: false,
            });
            if editing {
                typ(&mut app, "e");
            }
            let (name, _) = pick::commands()[i];
            typ(&mut app, ":");
            let at = names(&app)
                .iter()
                .position(|n| n == notes_core::i18n::tr(name))
                .unwrap_or_else(|| panic!("{name} is not listed"));
            let Some(Overlay::Picker(p)) = &mut app.overlay else {
                panic!("no palette")
            };
            p.sel = at;
            typ(&mut app, "<Enter>");
            for _ in 0..3 {
                if app.overlay.is_some() {
                    typ(&mut app, "<Esc>");
                }
            }
            let _ = screen(&app);
            let ws = &app.core.ws;
            assert!(
                ws.active < ws.tabs.len().max(1),
                "{name}: tab {} of {}",
                ws.active,
                ws.tabs.len()
            );
            assert!(
                app.overlay.is_none() || matches!(app.overlay, Some(Overlay::Help { .. })),
                "{name}: {:?}",
                app.overlay
            );
            assert_eq!(app.quit, name.starts_with("Quit"), "{name}");
            // (a stop is asked for on Unix only: elsewhere the app says it cannot be suspended)
            assert_eq!(
                app.suspend,
                cfg!(unix) && name.starts_with("Suspend"),
                "{name}"
            );
            if app.overlay.is_some() {
                typ(&mut app, "<Esc>");
            }
            typ(&mut app, "j");
        }
    }
}

/// The quick switcher (Ctrl-o) opens a note by its name or an alias, makes a note it does
/// not find, and opens one in a new tab (Ctrl-t, Alt-Enter).
#[test]
fn the_quick_switcher_opens_and_creates_notes() {
    let files = [
        ("Welcome.md", "w"),
        ("Projects/Plan.md", "---\naliases: [Roadmap]\n---\nplan"),
        ("Other.md", "o"),
    ];
    let (d, mut app) = app("switcher", &files, 100, 20);
    typ(&mut app, "<C-o>");
    assert_eq!(kind(&app), Some(PKind::Switcher));
    assert!(screen(&app).contains("› Find or create a note…"));
    typ(&mut app, "pla");
    assert_eq!(names(&app)[0], "Plan");
    assert!(
        screen(&app)
            .lines()
            .any(|l| l.contains("Plan") && l.contains("Projects")),
        "the folder beside it"
    );
    typ(&mut app, "<Enter>");
    assert_eq!(
        (app.core.ws.tab(), app.core.ws.tabs.len()),
        (note("Projects/Plan.md"), 1)
    );
    typ(&mut app, "<C-o>roadm");
    assert_eq!(names(&app), ["Roadmap → Plan", "Create “roadm”"]);
    typ(&mut app, "<Esc><C-o>Oth<C-t>");
    assert_eq!(
        (app.core.ws.tab(), app.core.ws.tabs.len()),
        (note("Other.md"), 2)
    );
    typ(&mut app, "<C-o>Roadmap<A-Enter>");
    // (an alias names its note: nothing to create; the tab it is in already is shown)
    assert_eq!(
        (
            app.core.ws.tab(),
            app.core.ws.tabs.len(),
            app.core.ws.active
        ),
        (note("Projects/Plan.md"), 2, 0)
    );
    typ(&mut app, "<C-o>Brand new");
    assert_eq!(
        names(&app).last().map(String::as_str),
        Some("Create “Brand new”")
    );
    typ(&mut app, "<Up><Up><Up>");
    let last = names(&app).len() - 1;
    let Some(Overlay::Picker(p)) = &mut app.overlay else {
        panic!()
    };
    p.sel = last;
    typ(&mut app, "<Enter>");
    assert_eq!(app.core.ws.tab(), note("Brand new.md"));
    assert!(d.vault().join("Brand new.md").exists());
    // what is typed is edited as on a shell's line
    typ(&mut app, "<C-o>abc<Left><BS><Home>x<End><C-w>q");
    assert!(
        matches!(&app.overlay, Some(Overlay::Picker(p)) if p.field.text == "q"),
        "{:?}",
        app.overlay
    );
    app.paste("one\ntwo".into());
    assert!(matches!(&app.overlay, Some(Overlay::Picker(p)) if p.field.text == "qone two"));
}

/// A template goes into the note at the end in the reading view, after the cursor's line in
/// the editor; filled in for the note.
#[test]
fn a_template_is_inserted() {
    let files = [
        ("Welcome.md", "first\nsecond"),
        ("Templates/Meeting.md", "## {{title}} agenda"),
    ];
    let (d, mut app) = app("template", &files, 100, 20);
    typ(&mut app, ":insert template<Enter>");
    assert_eq!(kind(&app), Some(PKind::Templates));
    assert_eq!(names(&app), ["Meeting"]);
    typ(&mut app, "<Enter>");
    assert_eq!(
        fs::read_to_string(d.vault().join("Welcome.md")).unwrap(),
        "first\nsecond\n## Welcome agenda"
    );
    typ(&mut app, "egg:insert template<Enter><Enter>");
    assert_eq!(
        fs::read_to_string(d.vault().join("Welcome.md")).unwrap(),
        "first\n## Welcome agenda\nsecond\n## Welcome agenda"
    );
    // none in the folder: the picker says where they are looked for
    let (_d, mut app) = super::app("notemplate", &[("Welcome.md", "w")], 100, 20);
    typ(&mut app, ":insert template<Enter>");
    assert_eq!(
        names(&app),
        ["No templates in folder “Templates” — add notes there."]
    );
    typ(&mut app, "<Enter>");
    assert!(app.overlay.is_none());
}

/// Merge: the file shown goes into the note picked (and to the trash); move: the file shown
/// goes into the folder picked (`m`), the tab with it.
#[test]
fn merge_and_move_pick_their_target() {
    let files = [
        ("Welcome.md", "w"),
        ("Draft.md", "draft text"),
        ("Projects/Plan.md", "plan"),
        ("Archive/Old.md", "old"),
    ];
    let (d, mut app) = app("mergemove", &files, 100, 20);
    app.run(Command::Open {
        rel: "Draft.md".into(),
        new_tab: false,
    });
    typ(&mut app, ":merge current<Enter>");
    assert_eq!(kind(&app), Some(PKind::Merge));
    typ(&mut app, "Plan<Enter>");
    let plan = fs::read_to_string(d.vault().join("Projects/Plan.md")).unwrap();
    assert!(
        plan.contains("plan") && plan.contains("draft text"),
        "{plan}"
    );
    assert!(!d.vault().join("Draft.md").exists() && d.vault().join(".trash/Draft.md").exists());
    app.run(Command::Open {
        rel: "Welcome.md".into(),
        new_tab: false,
    });
    typ(&mut app, "m");
    assert_eq!(kind(&app), Some(PKind::MoveTo("Welcome.md".into())));
    assert_eq!(names(&app), ["Archive", "Projects"], "not where it is");
    typ(&mut app, "arch<Enter>");
    assert!(
        d.vault().join("Archive/Welcome.md").exists() && !d.vault().join("Welcome.md").exists()
    );
    assert_eq!(app.core.ws.tab(), note("Archive/Welcome.md"));
    // from the tree: the row selected (a folder here)
    typ(&mut app, "<Tab>gg");
    assert_eq!(app.tree_sel.as_deref(), Some(Path::new("Archive")));
    typ(&mut app, "m");
    assert_eq!(kind(&app), Some(PKind::MoveTo("Archive".into())));
    typ(&mut app, "Proj<Enter>");
    assert!(d.vault().join("Projects/Archive/Welcome.md").exists());
    assert_eq!(app.core.ws.tab(), note("Projects/Archive/Welcome.md"));
}

/// Another vault opens from a folder typed (its errors said in the prompt); switching back
/// brings that vault's tabs back.
#[test]
fn switching_vaults_brings_their_tabs_back() {
    let (d, mut app) = app("vaults", FILES, 100, 20);
    // (as the settings of an earlier run would tell)
    app.core.vaults.push(d.vault());
    app.run(Command::Open {
        rel: "Sample.md".into(),
        new_tab: true,
    });
    let other = d.0.join("W");
    fs::create_dir_all(&other).unwrap();
    fs::write(other.join("Only.md"), "only").unwrap();
    typ(&mut app, ":open another vault<Enter>");
    assert!(matches!(&app.overlay, Some(Overlay::Prompt(_))));
    typ(&mut app, "<Enter>");
    assert!(
        matches!(&app.overlay, Some(Overlay::Prompt(p)) if p.error.is_some()),
        "nothing typed"
    );
    // (a long path, as a user's may be: what happened is read all the same, before it)
    let gone =
        d.0.join(format!("nowhere {}", "with a long name ".repeat(5)));
    typ(&mut app, &gone.to_string_lossy());
    typ(&mut app, "<Enter>");
    let Some(Overlay::Prompt(p)) = &app.overlay else {
        panic!("the prompt stays")
    };
    assert!(
        p.error
            .as_deref()
            .is_some_and(|e| e.contains("could not be opened")),
        "{:?}",
        p.error
    );
    assert!(app.msg.is_none() && screen(&app).contains("could not be opened as a vault"));
    assert_eq!(app.core.vault.root.as_deref(), Some(d.vault().as_path()));
    typ(&mut app, "<C-u>");
    typ(&mut app, &other.to_string_lossy());
    typ(&mut app, "<Enter>");
    *app.core.vault.watch_mut() = None;
    assert!(app.overlay.is_none());
    assert_eq!(
        (app.core.vault.root.as_deref(), app.core.ws.tab()),
        (Some(other.as_path()), note("Only.md"))
    );
    typ(&mut app, ":switch vault<Enter>");
    assert_eq!(kind(&app), Some(PKind::Vaults));
    assert_eq!(names(&app), ["V", "W", "Open folder…"]);
    assert!(
        screen(&app)
            .lines()
            .any(|l| l.contains("W") && l.contains("current"))
    );
    typ(&mut app, "<Enter>");
    *app.core.vault.watch_mut() = None;
    assert_eq!(app.core.vault.root.as_deref(), Some(d.vault().as_path()));
    let tabs: Vec<Tab> = app.core.ws.tabs.iter().map(|t| t.tab.clone()).collect();
    assert_eq!(
        (tabs, app.core.ws.tab()),
        (
            vec![note("Welcome.md"), note("Sample.md")],
            note("Sample.md")
        )
    );
}

/// A layout is saved under a name typed, and brought back with its sidebars.
#[test]
fn layouts_are_saved_and_loaded() {
    let (_d, mut app) = app("layouts", FILES, 100, 20);
    typ(&mut app, ":load layout<Enter>");
    assert_eq!(
        names(&app),
        ["No saved layouts yet — use “Workspaces: Save layout…”"]
    );
    typ(&mut app, "<Enter>");
    assert_eq!(kind(&app), Some(PKind::SaveLayout));
    typ(&mut app, "Writing<Enter>");
    assert!(app.core.workspaces.contains_key("Writing"));
    app.run(Command::Open {
        rel: "Sample.md".into(),
        new_tab: true,
    });
    typ(&mut app, "F");
    assert!(!app.left);
    typ(&mut app, ":load layout<Enter>Wri<Enter>");
    assert!(app.left && app.core.ws.tabs.len() == 1 && app.core.ws.tab() == note("Welcome.md"));
}

/// The palette over the screen, as drawn: its title, the line typed into, the entries with
/// their keys, the keys of the picker in its border.
#[test]
fn the_palette_on_the_screen() {
    let (_d, mut app) = app("palettescreen", &[("Welcome.md", "w")], 64, 12);
    typ(&mut app, ":bookm");
    same(
        &screen(&app),
        "
 Welcome
 ‹ ›  Welcome
 ▤┌ Command palette ─────────────────────────────────────────┐
  │ › bookm                                                  │
  │ ──────────────────────────────────────────────────────── │
  │ Bookmark/unbookmark current file                       b │
  │ Bookmarks in the left sidebar                          M │
  └───────────────── Enter take · Ctrl-t new tab · Esc close ┘
                     │
                     │
                     │
 READ   ? keys                                                V",
    );
    // nothing found
    typ(&mut app, "zzzz");
    assert!(screen(&app).contains("No matches."));
    assert_eq!(app.ctx(), crate::keys::Ctx::Picker);
}
