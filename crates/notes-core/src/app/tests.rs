//! The app run by commands alone, with no frontend: vaults in folders of the test's own, and
//! the settings in a data folder of its own (`test_hooks::DATA_DIR`).
use super::*;
use crate::command::catalogue;
use crate::test_hooks::DATA_DIR;
use std::fs;

/// A folder for one test (vaults and the data folder), gone again at its end.
struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Self {
        let root = crate::test_hooks::temp_dir().join(format!("nv-core-app-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        DATA_DIR.set(Some(root.join("data")));
        Dir(root)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        DATA_DIR.set(None);
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn read(v: &Path, rel: &str) -> String {
    fs::read_to_string(v.join(rel)).unwrap()
}

fn tabs(core: &Core) -> Vec<(Tab, Mode)> {
    core.ws.tabs.iter().map(|t| (t.tab.clone(), t.mode)).collect()
}

fn note(rel: &str) -> Tab {
    Tab::Note(rel.into())
}

/// Started with no settings, a vault is made and worked in by commands; the next start brings
/// back the vault, its tabs, the active one and their modes, the bookmarks.
#[test]
fn a_session_of_commands_is_back_at_the_next_start() {
    let dir = Dir::new("session");
    let docs = &mut ();
    let mut core = Core::default();
    assert!(core.start(docs).is_empty());
    assert!(core.vault.root.is_none() && core.store.is_some() && core.vaults.is_empty());

    core.run(Command::CreateVault { parent: dir.0.clone(), name: "Notes".into() }, docs);
    let v = dir.0.join("Notes");
    assert_eq!((core.vault.root.clone(), core.vaults.clone()), (Some(v.clone()), vec![v.clone()]));
    *core.vault.watch_mut() = None; // (only the commands change the vault)
    // an empty folder gets a note to start with, shown first
    assert_eq!(tabs(&core), [(note("Welcome.md"), Mode::Live)]);

    // a new note opens beside the one shown
    let fx = core.run(Command::NewNote(PathBuf::new()), docs);
    assert!(fx.contains(&Effect::Created("Untitled.md".into())) && fx.contains(&Effect::StopEditing), "{fx:?}");
    assert_eq!((core.ws.tabs.len(), core.ws.current()), (2, Some("Untitled.md".into())));

    // typed, and saved once the autosave is due
    core.run(Command::SetText { rel: "Untitled.md".into(), text: "See [[Target]]\n".into() }, docs);
    assert!(core.vault.saves_waiting() && read(&v, "Untitled.md").is_empty());
    let fx = core.tick(Instant::now(), docs);
    assert!(read(&v, "Untitled.md").is_empty() && fx.contains(&Effect::WakeAfter(AUTOSAVE)), "{fx:?}");
    core.tick(Instant::now() + AUTOSAVE * 3, docs);
    assert_eq!(read(&v, "Untitled.md"), "See [[Target]]\n");
    assert!(!core.vault.saves_waiting());

    // a link to a note that is not there makes it, in a new tab; it is bookmarked
    core.run(Command::OpenLink("Target".into()), docs);
    assert_eq!((core.ws.tabs.len(), core.ws.active, core.ws.current()), (3, 2, Some("Target.md".into())));
    core.run(Command::ToggleBookmark(None), docs);
    assert!(core.bookmarked(Path::new("Target.md")));

    // renamed: the link, the tab, the history and the bookmark follow
    let fx = core.run(Command::Rename { rel: "Target.md".into(), name: "Goal".into() }, docs);
    assert!(fx.contains(&Effect::Moved { from: "Target.md".into(), to: "Goal.md".into() }), "{fx:?}");
    assert_eq!(read(&v, "Untitled.md"), "See [[Goal]]\n");
    assert_eq!(core.ws.current(), Some("Goal.md".into()));
    assert_eq!(core.ws.hist, [note("Welcome.md"), note("Untitled.md"), note("Goal.md")]);
    assert!(core.bookmarked(Path::new("Goal.md")) && !core.bookmarked(Path::new("Target.md")));
    assert_eq!(core.ws.recent.first(), Some(&v.join("Target.md")), "(the recent files keep what was opened)");

    // back and forward go through the history, to the tabs that show it
    core.run(Command::Back, docs);
    assert_eq!((core.ws.active, core.ws.hist_pos), (1, 1));
    core.run(Command::Back, docs);
    assert_eq!((core.ws.active, core.ws.current()), (0, Some("Welcome.md".into())));
    core.run(Command::Back, docs);
    assert_eq!(core.ws.hist_pos, 0, "(nothing before the first)");
    core.run(Command::Forward, docs);
    core.run(Command::Forward, docs);
    assert_eq!((core.ws.active, core.ws.current(), core.ws.hist_pos), (2, Some("Goal.md".into()), 2));

    // closing the active tab makes the one before it active
    core.run(Command::CloseTab(None), docs);
    assert_eq!((tabs(&core), core.ws.active), (vec![(note("Welcome.md"), Mode::Live), (note("Untitled.md"), Mode::Live)], 1));

    // the note of a tab goes to the trash: the tab shows nothing from now on
    core.run(Command::Trash("Welcome.md".into()), docs);
    assert!(!v.join("Welcome.md").exists() && core.vault.note(Path::new("Welcome.md")).is_none());
    assert_eq!(core.ws.tabs[0].tab, Tab::Empty);

    // modes, and a graph
    core.run(Command::SetMode(Mode::Reading), docs);
    core.run(Command::Show { tab: Tab::Graph, new_tab: true }, docs);
    core.run(Command::ToggleLiveSource, docs);
    core.run(Command::SelectTab(1), docs);
    let (shown, active) = (tabs(&core), core.ws.active);
    assert_eq!(shown, [(Tab::Empty, Mode::Live), (note("Untitled.md"), Mode::Reading), (Tab::Graph, Mode::Source)]);
    let marks = core.ws.bookmarks.clone();

    // an edit not saved yet is saved when the app quits
    core.run(Command::SetText { rel: "Untitled.md".into(), text: "See [[Goal]]\nlast\n".into() }, docs);
    let (quit, _) = core.shutdown(docs);
    assert_eq!(quit, Quit::Saved);
    assert_eq!(read(&v, "Untitled.md"), "See [[Goal]]\nlast\n");
    assert!(dir.0.join("data").join("settings.json").is_file());

    let mut next = Core::default();
    next.start(docs);
    *next.vault.watch_mut() = None;
    assert_eq!((next.vault.root.clone(), next.vaults.clone()), (Some(v.clone()), vec![v.clone()]));
    assert_eq!((tabs(&next), next.ws.active), (shown, active));
    assert_eq!(next.ws.session(), core.ws.session());
    assert_eq!(next.ws.bookmarks, marks);
    // the recent files are the ones opened, in the order they were opened in (those that
    // are gone left out): the tabs that came back were not opened anew
    assert_eq!(core.ws.recent, ["Goal.md", "Untitled.md", "Welcome.md", "Target.md"].map(|f| v.join(f)));
    assert_eq!(next.ws.recent, ["Goal.md", "Untitled.md"].map(|f| v.join(f)));
    assert_eq!(next.vault.note(Path::new("Untitled.md")).map(|n| n.text.as_str()), Some("See [[Goal]]\nlast\n"));
}

/// The folders of the file tree that are closed are kept with the tabs of their vault: back
/// when the vault is switched to again, and at the next start; a folder that is gone is not.
#[test]
fn the_closed_folders_of_each_vault_are_back() {
    let dir = Dir::new("closed-folders");
    let (v, w) = (dir.0.join("V"), dir.0.join("W"));
    for (vault, folders) in [(&v, ["a", "b/c", "gone"]), (&w, ["a", "x", "y"])] {
        for f in folders {
            fs::create_dir_all(vault.join(f)).unwrap();
        }
        fs::write(vault.join("n.md"), "x").unwrap();
    }
    let closed = |core: &Core| core.ws.collapsed.iter().map(|f| crate::paths::rel_text(f)).collect::<Vec<_>>();
    let docs = &mut ();
    let mut core = Core::default();
    core.start(docs);
    core.run(Command::SwitchVault(v.clone()), docs);
    *core.vault.watch_mut() = None;
    core.ws.collapsed = ["a", "b/c", "gone"].map(PathBuf::from).into();
    assert!(core.ws.session().ends_with("\nclosed\ta\nclosed\tb/c\nclosed\tgone"), "{:?}", core.ws.session());

    // another vault has its own (none yet), and the first one's come back with it
    core.run(Command::SwitchVault(w.clone()), docs);
    *core.vault.watch_mut() = None;
    assert!(core.ws.collapsed.is_empty());
    core.ws.collapsed.insert("x".into());
    core.run(Command::SwitchVault(v.clone()), docs);
    *core.vault.watch_mut() = None;
    assert_eq!(closed(&core), ["a", "b/c", "gone"]);
    // a closed folder follows its move
    core.run(Command::Rename { rel: "b".into(), name: "d".into() }, docs);
    assert_eq!(closed(&core), ["a", "d/c", "gone"]);
    assert_eq!(core.shutdown(docs).0, Quit::Saved);

    fs::remove_dir(v.join("gone")).unwrap();
    let mut next = Core::default();
    next.start(docs);
    *next.vault.watch_mut() = None;
    assert_eq!((next.vault.root.clone(), closed(&next)), (Some(v), vec!["a".to_string(), "d/c".into()]));
    next.run(Command::SwitchVault(w), docs);
    *next.vault.watch_mut() = None;
    assert_eq!(closed(&next), ["x"]);
}

/// The session text is the one the window wrote before (see `session_roundtrip` in its tests),
/// and reads back as it did: what is gone is left out, the active tab stays the one it was
/// or the nearest one before it.
#[test]
fn the_session_text_is_the_one_of_before() {
    let dir = Dir::new("session-text");
    let v = dir.0.join("V");
    fs::create_dir_all(v.join("sub")).unwrap();
    for f in ["a.md", "sub/b.md"] {
        fs::write(v.join(f), "x").unwrap();
    }
    let docs = &mut ();
    let mut core = Core::default();
    core.open_vault(v.clone(), docs);
    *core.vault.watch_mut() = None;
    core.run(Command::Open { rel: "sub/b.md".into(), new_tab: true }, docs);
    core.run(Command::SetMode(Mode::Reading), docs);
    core.run(Command::Show { tab: Tab::Graph, new_tab: true }, docs);
    core.run(Command::SelectTab(1), docs);
    assert_eq!(core.ws.session(), "1\nlive\ta.md\nreading\tsub/b.md\nlive\t\u{1}graph");
    core.run(Command::Show { tab: Tab::Web("https://example.com/x".into()), new_tab: true }, docs);
    core.run(Command::NewTab, docs);
    core.run(Command::SetMode(Mode::Source), docs);
    assert_eq!(core.ws.session(), "4\nlive\ta.md\nreading\tsub/b.md\nlive\t\u{1}graph\nlive\t\u{1}web:https://example.com/x\nsource\t\u{1}empty");

    let mut fresh = Core::default();
    fresh.open_vault(v.clone(), docs);
    *fresh.vault.watch_mut() = None;
    let s = core.ws.session();
    fresh.restore_session(&(s.clone() + "\nlive\tgone.md"), docs);
    assert_eq!(fresh.ws.session(), s);
    fresh.restore_session("1\nlive\ta.md\nreading\tsub/b.md\nlive\t\u{1}graph", docs);
    assert_eq!(fresh.ws.tabs.len(), 3);
    assert!(fresh.ws.tab() == note("sub/b.md") && fresh.ws.mode() == Mode::Reading);
    // tabs before the active one are gone: it is still the active one
    fresh.restore_session("2\nlive\tgone.md\nlive\ta.md\nreading\tsub/b.md\nlive\t\u{1}graph", docs);
    assert_eq!(fresh.ws.tabs.len(), 3);
    assert!(fresh.ws.tab() == note("sub/b.md") && fresh.ws.mode() == Mode::Reading);
    // the active one itself is gone: the nearest one before it
    fresh.restore_session("1\nlive\ta.md\nlive\tgone.md\nreading\tsub/b.md", docs);
    assert!(fresh.ws.tab() == note("a.md"));
    // an index past the end, as an older session may hold: the last tab
    fresh.restore_session("9\nlive\ta.md\nreading\tsub/b.md", docs);
    assert!(fresh.ws.tab() == note("sub/b.md"));
    // nothing that is left: the tabs stay as they are
    fresh.restore_session("0\nlive\tgone.md\nlive\t../a.md", docs);
    assert_eq!(fresh.ws.session(), "1\nlive\ta.md\nreading\tsub/b.md");
}

/// Every command the palettes list runs on a vault with nothing in it, and with no vault.
#[test]
fn every_catalogue_command_runs_on_an_empty_vault() {
    let dir = Dir::new("catalogue");
    let v = dir.0.join("Empty");
    fs::create_dir_all(&v).unwrap();
    let docs = &mut ();
    let mut none = Core::default();
    for e in catalogue() {
        none.run(e.command, docs);
    }
    let mut core = Core::default();
    core.open_vault(v.clone(), docs);
    *core.vault.watch_mut() = None;
    core.run(Command::Trash("Welcome.md".into()), docs);
    assert!(core.vault.notes().is_empty());
    for e in catalogue() {
        assert!(!e.name.is_empty());
        core.run(e.command, docs);
    }
    // twice, now that there are notes
    for e in catalogue() {
        core.run(e.command, docs);
    }
    assert!(!core.vault.notes().is_empty());
    // the palette finds them by name
    let entries: Vec<_> = catalogue().into_iter().map(|e| (e.name, e.keys, e.command)).collect();
    let found = crate::command::rank(entries, vec![], "daily");
    assert_eq!(found.first().map(|(n, _, c)| (n.as_str(), c.clone())), Some(("Open today's daily note", Command::Daily)));
}

/// The language the settings name is the one of the interface from the start.
#[test]
fn the_stored_language_is_applied_at_the_start() {
    let dir = Dir::new("language");
    let mut s = Settings::default();
    s.language = 1;
    Store::at(dir.0.join("data")).save(&s).unwrap();
    i18n::set_lang(0);
    let mut core = Core::default();
    core.start(&mut ());
    assert_eq!(i18n::lang(), 1);
    assert_eq!(crate::workspace::tab_title(&Tab::Graph), tr("Graph view"));
    core.keep();
    assert_eq!(core.stored.language, 1);
    i18n::set_lang(0);
}

/// A link with a heading opens the note and tells the line of the heading; a note shown as
/// source is shown in Live Preview for it.
#[test]
fn a_link_to_a_heading_shows_its_line() {
    let dir = Dir::new("heading");
    let v = dir.0.join("V");
    fs::create_dir_all(&v).unwrap();
    fs::write(v.join("A.md"), "intro\n\n# Part\ntext").unwrap();
    fs::write(v.join("B.md"), "b").unwrap();
    let docs = &mut ();
    let mut core = Core::default();
    core.open_vault(v, docs);
    *core.vault.watch_mut() = None;
    core.run(Command::Open { rel: "B.md".into(), new_tab: false }, docs);
    core.run(Command::SetMode(Mode::Source), docs);
    let fx = core.run(Command::OpenLink("A#Part".into()), docs);
    assert!(fx.contains(&Effect::ShowLine { rel: "A.md".into(), line: 2 }), "{fx:?}");
    assert_eq!((core.ws.current(), core.ws.mode()), (Some("A.md".into()), Mode::Live));
    // a heading that is not there: the note is shown all the same
    let fx = core.run(Command::OpenLink("B#Nothing".into()), docs);
    assert!(!fx.iter().any(|e| matches!(e, Effect::ShowLine { .. })) && core.ws.current() == Some("B.md".into()));
}

/// A search result opens its note at its line, in a new tab where asked; a line past the end
/// is the last one, and a note that is not there shows no line.
#[test]
fn a_note_opens_at_a_line() {
    let dir = Dir::new("openat");
    let v = dir.0.join("V");
    fs::create_dir_all(&v).unwrap();
    fs::write(v.join("A.md"), "one\ntwo\nthree").unwrap();
    fs::write(v.join("B.md"), "b").unwrap();
    let docs = &mut ();
    let mut core = Core::default();
    core.open_vault(v, docs);
    *core.vault.watch_mut() = None;
    core.run(Command::Open { rel: "B.md".into(), new_tab: false }, docs);
    core.run(Command::SetMode(Mode::Source), docs);
    let fx = core.run(Command::OpenAt { rel: "A.md".into(), line: 2, new_tab: true }, docs);
    assert!(fx.contains(&Effect::ShowLine { rel: "A.md".into(), line: 2 }), "{fx:?}");
    assert_eq!((core.ws.tabs.len(), core.ws.current()), (2, Some("A.md".into())));
    let fx = core.run(Command::OpenAt { rel: "A.md".into(), line: 9, new_tab: false }, docs);
    assert!(fx.contains(&Effect::ShowLine { rel: "A.md".into(), line: 2 }), "{fx:?}");
    let fx = core.run(Command::OpenAt { rel: "Gone.md".into(), line: 1, new_tab: false }, docs);
    assert!(!fx.iter().any(|e| matches!(e, Effect::ShowLine { .. })), "{fx:?}");
}

/// A file the app shows nothing of is opened in a tab as any other file: opening it starts
/// no other program, and is no error.
#[test]
fn a_file_of_another_kind_opens_in_a_tab() {
    let dir = Dir::new("handoff");
    let v = dir.0.join("V");
    fs::create_dir_all(&v).unwrap();
    for f in ["A.md", "data.zip", "Pic.png"] {
        fs::write(v.join(f), "x").unwrap();
    }
    let docs = &mut ();
    let mut core = Core::default();
    core.open_vault(v, docs);
    *core.vault.watch_mut() = None;
    core.run(Command::Open { rel: "A.md".into(), new_tab: false }, docs);
    let fx = core.run(Command::Open { rel: "data.zip".into(), new_tab: false }, docs);
    assert!(!fx.iter().any(|e| matches!(e, Effect::Error { .. })), "{fx:?}");
    assert_eq!(core.ws.tab(), Tab::File("data.zip".into()));
    core.run(Command::Open { rel: "Pic.png".into(), new_tab: false }, docs);
    assert_eq!(core.ws.tab(), Tab::File("Pic.png".into()));
}

/// The property commands edit one property by the rules of the property editor: what it does
/// not understand (a nested map, comments) stays as it is; a property that cannot be changed
/// so, or a name taken, is said.
#[test]
fn property_commands_keep_what_they_do_not_understand() {
    let dir = Dir::new("props");
    let v = dir.0.join("V");
    fs::create_dir_all(&v).unwrap();
    let text = "---\ntitle: Trip # the name\nnested:\n  deep: [1, 2]   # odd\n# between\ntags:\n  - a\n---\nBody\n";
    fs::write(v.join("Trip.md"), text).unwrap();
    let docs = &mut ();
    let mut core = Core::default();
    core.open_vault(v.clone(), docs);
    *core.vault.watch_mut() = None;
    let rel = PathBuf::from("Trip.md");
    let run = |core: &mut Core, c: Command| core.run(c, &mut ());
    run(&mut core, Command::SetProperty { rel: rel.clone(), key: "title".into(), value: Some(crate::props::Val::Text("Lake".into(), false)) });
    run(&mut core, Command::AddProperty { rel: rel.clone(), key: "status".into() });
    run(&mut core, Command::SetProperty { rel: rel.clone(), key: "status".into(), value: Some(crate::props::Val::Text("5".into(), false)) });
    run(&mut core, Command::RetypeProperty { rel: rel.clone(), key: "status".into(), to: crate::props::Kind::List });
    run(&mut core, Command::SetProperty { rel: rel.clone(), key: "tags".into(), value: None });
    core.flush(docs);
    assert_eq!(read(&v, "Trip.md"), "---\ntitle: Lake # the name\nnested:\n  deep: [1, 2]   # odd\n# between\nstatus:\n  - 5\n---\nBody\n");
    let said = |fx: &[Effect]| fx.iter().any(|e| matches!(e, Effect::Error { .. }));
    assert!(said(&run(&mut core, Command::SetProperty { rel: rel.clone(), key: "nested".into(), value: Some(crate::props::Val::Text("x".into(), false)) })));
    assert!(said(&run(&mut core, Command::AddProperty { rel: rel.clone(), key: "title".into() })));
    assert!(said(&run(&mut core, Command::AddProperty { rel: rel.clone(), key: " ".into() })));
    core.flush(docs);
    assert!(read(&v, "Trip.md").contains("nested:\n  deep: [1, 2]   # odd\n"));
}

/// A preference set by a command is where the core keeps it at once and in the settings
/// file, as the next start (of either frontend) reads them.
/// The folders for templates, attachments and unique notes are each vault's own: set for
/// the open one or for another one of the list, kept in the settings under the vault, and
/// taken when the vault is opened. A vault that has none set goes by what is named for
/// every vault, which stays as it is.
#[test]
fn the_folders_of_a_vault_are_its_own() {
    use crate::settings::{Pref, VaultFolder};
    let dir = Dir::new("vault-folders");
    let docs = &mut ();
    for name in ["A", "B"] {
        fs::create_dir_all(dir.0.join(name)).unwrap();
    }
    let mut core = Core::default();
    core.start(docs);
    assert!(core.switch_vault(dir.0.join("A"), docs).0);
    let a = core.vault.root.clone().unwrap();
    assert!(core.run(Command::SetPref(Pref::TemplateFolder("TA".into())), docs).is_empty());
    assert!(core.switch_vault(dir.0.join("B"), docs).0);
    let b = core.vault.root.clone().unwrap();
    assert_eq!(core.vault.config.template_folder, "Templates", "B has none of its own");
    // of a listed vault that is not open, and of the open one
    assert!(core.run(Command::SetVaultFolder { vault: a.clone(), which: VaultFolder::Attachment, folder: " assets ".into() }, docs).is_empty());
    assert!(core.run(Command::SetVaultFolder { vault: b.clone(), which: VaultFolder::Unique, folder: "Inbox".into() }, docs).is_empty());
    assert_eq!((core.vault.config.unique_folder.as_str(), core.vault_folder(&a, VaultFolder::Attachment).as_str(), core.vault_folder(&b, VaultFolder::Unique).as_str()), ("Inbox", "assets", "Inbox"));
    let (s, _) = Store::at(dir.0.join("data")).load();
    assert_eq!((s.vault_folder(&a, VaultFolder::Template), s.vault_folder(&a, VaultFolder::Attachment), s.vault_folder(&a, VaultFolder::Unique)), ("TA", "assets", ""));
    assert_eq!((s.vault_folder(&b, VaultFolder::Template), s.vault_folder(&b, VaultFolder::Unique), s.template_folder.as_str(), s.unique_folder.as_str()), ("Templates", "Inbox", "Templates", ""));
    // (as it was written and read: what is set, and nothing for what is not)
    let own = &s.vault_prefs[&b];
    assert_eq!((own.template_folder.as_deref(), own.attachment_folder.as_deref(), own.unique_folder.as_deref(), &own.signin), (None, None, Some("Inbox"), &None));
    // back in A: its own
    assert!(core.switch_vault(a.clone(), docs).0);
    let c = &core.vault.config;
    assert_eq!((c.template_folder.as_str(), c.attach_folder.as_str(), c.unique_folder.as_str()), ("TA", "assets", ""));
    // and at the next start, which opens it (a preference is saved at once, with the vault that is open)
    assert!(core.run(Command::SetPref(Pref::Readable(true)), docs).is_empty());
    let mut next = Core::default();
    next.start(docs);
    assert_eq!((next.vault.root.as_ref(), next.vault.config.template_folder.as_str(), next.vault.config.attach_folder.as_str()), (Some(&a), "TA", "assets"));
}

#[test]
fn preferences_are_saved_at_once() {
    use crate::settings::Pref;
    let dir = Dir::new("prefs");
    let docs = &mut ();
    let mut core = Core::default();
    core.start(docs);
    for p in [Pref::Reading(true), Pref::SourceMode(true), Pref::Readable(false), Pref::SmartQuotes(true), Pref::SmartDashes(true), Pref::TextReplace(true), Pref::TemplateFolder(" T ".into()), Pref::AttachmentFolder("A".into()), Pref::UniqueFolder("U".into()), Pref::SnapshotMinutes(500), Pref::SnapshotDays(0), Pref::Language(1)] {
        assert!(core.run(Command::SetPref(p), docs).is_empty());
    }
    assert_eq!((i18n::lang(), core.ws.default_mode, core.vault.config.snap_minutes), (1, Mode::Source, 120));
    let (s, _) = Store::at(dir.0.join("data")).load();
    assert!(s.reading && s.source_mode && !s.readable && s.smart_quotes && s.smart_dashes && s.text_replace);
    assert_eq!((s.template_folder.as_str(), s.attachment_folder.as_str(), s.unique_folder.as_str(), s.snapshot_minutes, s.snapshot_days, s.language), ("T", "A", "U", 120, 1, 1));
    // the next start has them
    i18n::set_lang(0);
    let mut again = Core::default();
    again.start(docs);
    assert_eq!((again.ws.default_reading, again.vault.config.template_folder.as_str(), i18n::lang()), (true, "T", 1));
    i18n::set_lang(0);
}

/// A vault that cannot be made is said, and nothing else is opened; a snapshot restored is
/// the note's text on disk.
#[test]
fn a_vault_not_made_is_said_and_a_snapshot_is_restored() {
    let dir = Dir::new("mkvault");
    let docs = &mut ();
    let mut core = Core::default();
    fs::write(dir.0.join("file"), "x").unwrap();
    let fx = core.run(Command::CreateVault { parent: dir.0.join("file"), name: "New".into() }, docs);
    assert!(fx.iter().any(|e| matches!(e, Effect::Error { msg, .. } if msg.contains("could not be made"))) && core.vault.root.is_none());
    assert!(core.run(Command::CreateVault { parent: dir.0.clone(), name: "  ".into() }, docs).is_empty());
    core.run(Command::CreateVault { parent: dir.0.clone(), name: "New".into() }, docs);
    *core.vault.watch_mut() = None;
    core.run(Command::RestoreSnapshot { rel: "Welcome.md".into(), text: "as it was\n".into() }, docs);
    assert_eq!(read(&dir.0.join("New"), "Welcome.md"), "as it was\n");
    // what a frontend that holds no documents reads of a base: from the disk; the index as kept
    fs::write(dir.0.join("New/L.base"), "views: []\n").unwrap();
    assert_eq!(core.vault.doc_text(Path::new("L.base")).as_deref(), Some("views: []\n"));
    let kept = core.vault.base_index();
    assert!(std::rc::Rc::ptr_eq(&kept, &core.vault.base_index()));
}

/// Settings that cannot be written are no silent loss: a save tells the user, quitting says
/// so (`Quit::Settings`) while the edits are saved all the same, and the next try writes them.
#[test]
fn settings_that_cannot_be_saved_are_told_and_hold_the_quit() {
    let dir = Dir::new("settings-fail");
    let docs = &mut ();
    let mut core = Core::default();
    core.start(docs);
    core.run(Command::CreateVault { parent: dir.0.clone(), name: "Notes".into() }, docs);
    *core.vault.watch_mut() = None;
    let (v, data) = (dir.0.join("Notes"), dir.0.join("data"));
    let told = |fx: &[Effect]| fx.iter().filter(|e| matches!(e, Effect::SettingsError(msg) if msg.starts_with("The settings could not be saved."))).count();
    assert!(core.save(docs).is_empty() && core.settings_error().is_none());
    let before = fs::read(data.join("settings.json")).unwrap();

    // (no lock, no save: a folder has the lock file's name)
    let lock = data.join("settings.json.lock");
    fs::remove_file(&lock).unwrap();
    fs::create_dir(&lock).unwrap();
    core.run(Command::NewNote(PathBuf::new()), docs);
    core.run(Command::SetText { rel: "Untitled.md".into(), text: "typed\n".into() }, docs);
    let (quit, fx) = core.shutdown(docs);
    assert_eq!((quit, told(&fx)), (Quit::Settings, 1), "{fx:?}");
    assert!(core.settings_error().is_some());
    assert_eq!(read(&v, "Untitled.md"), "typed\n", "the edit is saved without the settings");
    assert_eq!(fs::read(data.join("settings.json")).unwrap(), before);
    // each save asked for tells it; the ones a frontend makes by itself only what is new
    assert_eq!(told(&core.save_in_background(docs)), 0);
    assert_eq!(told(&core.save(docs)), 1);
    assert_eq!(core.shutdown(docs).0, Quit::Settings);

    // the obstacle is gone: quitting again saves them, with the tab opened meanwhile
    fs::remove_dir(&lock).unwrap();
    let (quit, fx) = core.shutdown(docs);
    assert_eq!((quit, told(&fx), core.settings_error()), (Quit::Saved, 0, None), "{fx:?}");
    // the message about the failure is over now, once (a save after it says nothing)
    assert!(fx.contains(&Effect::SettingsWritten), "{fx:?}");
    assert!(!core.save(docs).contains(&Effect::SettingsWritten));
    assert!(fs::read_to_string(data.join("settings.json")).unwrap().contains("Untitled.md"));
    // a failure that comes back is new, and told again
    fs::remove_file(&lock).unwrap();
    fs::create_dir(&lock).unwrap();
    // (told by the change of a preference that could not be saved, and known from then on:
    // the saves a frontend makes by itself do not say it a second time)
    assert_eq!(told(&core.run(Command::SetPref(crate::settings::Pref::Reading(true)), docs)), 1);
    assert!(core.settings_error().is_some());
    assert_eq!(told(&core.save_in_background(docs)), 0);
    // and a save the frontend makes by itself once the obstacle is gone says it is over
    fs::remove_dir(&lock).unwrap();
    assert!(core.save_in_background(docs).contains(&Effect::SettingsWritten));
    assert!(core.settings_error().is_none() && !core.quit_held(Quit::Settings, docs));
}

/// The names in the folder `dir`, sorted.
fn names(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
    v.sort();
    v
}

/// A quit that is held back gives up nothing: of two edits, one gets its draft and one can
/// be kept nowhere, and both are pending afterwards as before, the conflict of the first
/// still open and answered as the user says. A second try makes no second draft; another
/// vault is not opened over them either. Once the other edit can be saved, the quit goes through.
#[test]
fn a_quit_held_back_gives_up_no_edit_and_no_conflict() {
    let dir = Dir::new("quit-held");
    let docs = &mut ();
    let mut core = Core::default();
    core.start(docs);
    core.run(Command::CreateVault { parent: dir.0.clone(), name: "Notes".into() }, docs);
    *core.vault.watch_mut() = None;
    let (v, data) = (dir.0.join("Notes"), dir.0.join("data"));
    fs::create_dir(v.join("Sub")).unwrap();
    fs::write(v.join("A.md"), "a").unwrap();
    fs::write(v.join("Sub/N.md"), "n").unwrap();
    core.rescan(docs);
    let (a, n) = (Path::new("A.md"), Path::new("Sub/N.md"));
    // A: changed here and by another program. N: its folder is gone, and a file stands
    // where the snapshots would go, so that it can be kept nowhere.
    core.run(Command::SetText { rel: a.into(), text: "mine".into() }, docs);
    fs::write(v.join("A.md"), "theirs").unwrap();
    core.flush(docs);
    assert_eq!(core.vault.conflicts(), [a]);
    core.run(Command::SetText { rel: n.into(), text: "typed".into() }, docs);
    fs::remove_dir_all(v.join("Sub")).unwrap();
    fs::create_dir_all(&data).unwrap();
    fs::write(data.join("recovery"), "").unwrap();

    let pending = |core: &Core| {
        let mut d: Vec<PathBuf> = core.vault.dirty().keys().cloned().collect();
        d.sort();
        d
    };
    let draft = v.join("A (unsaved draft).md");
    for round in 0..2 {
        let (quit, fx) = core.shutdown(docs);
        assert_eq!(quit, Quit::Edits, "{round}");
        assert!(fx.iter().any(|e| matches!(e, Effect::Error { msg, .. } if msg.contains("“Sub/N.md” could not be saved anywhere"))), "{fx:?}");
        assert!(core.quit_held(quit, docs));
        // all of it is still here: the edits, the conflict, the texts
        assert_eq!(pending(&core), [a, n], "an edit was given up by a quit that did not happen ({round})");
        assert_eq!(core.vault.conflicts(), [a], "{round}");
        assert_eq!((core.vault.note(a).unwrap().text.as_str(), core.vault.note(n).unwrap().text.as_str()), ("mine", "typed"));
        // on disk: theirs untouched, ours in one draft
        assert_eq!((read(&v, "A.md").as_str(), fs::read_to_string(&draft).unwrap().as_str()), ("theirs", "mine"));
        assert_eq!(names(&v), ["A (unsaved draft).md", "A.md", "Welcome.md"], "{round}");
        // the vault is read again meanwhile: the edits outlast it
        core.rescan(docs);
        assert_eq!((core.vault.note(a).unwrap().text.as_str(), core.vault.note(n).unwrap().text.as_str()), ("mine", "typed"));
    }
    // no other vault is opened over them
    fs::create_dir(dir.0.join("Other")).unwrap();
    let (opened, _) = core.switch_vault(dir.0.join("Other"), docs);
    assert!(!opened && core.vault.root.as_deref() == Some(v.as_path()));
    assert_eq!(pending(&core), [a, n]);
    assert_eq!(core.vault.conflicts(), [a]);
    // what was in the way is gone, and the edit of N is saved: the quit is held for nothing
    // more, though A waits for its answer (its text is in its draft)
    fs::create_dir(v.join("Sub")).unwrap();
    core.flush(docs);
    assert_eq!((read(&v, "Sub/N.md").as_str(), pending(&core)), ("typed", vec![a.to_path_buf()]));
    assert!(!core.quit_held(Quit::Edits, docs), "an edit kept in its draft holds the quit");
    // a text typed since has no copy yet
    core.run(Command::SetText { rel: a.into(), text: "mine again".into() }, docs);
    assert!(core.quit_held(Quit::Edits, docs));
    // the answer to the conflict does what it says
    let fx = core.vault.answer_conflict(a, false, docs);
    core.settle(fx, docs);
    assert_eq!(read(&v, "A.md"), "mine again");
    assert!(pending(&core).is_empty() && !core.quit_held(Quit::Edits, docs));
    let (quit, _) = core.shutdown(docs);
    assert_eq!(quit, Quit::Saved);
    assert!(!core.quit_held(Quit::Edits, docs) && !core.quit_held(Quit::Settings, docs));
}

/// The settings of a later version are used as far as they can be read, said at the start,
/// and never written: a quit with changes to save holds for it and says why, and the file
/// is as the other version left it.
#[test]
fn settings_of_a_later_version_hold_the_quit_and_stay_as_they_are() {
    let dir = Dir::new("newer-settings");
    let docs = &mut ();
    let (v, data) = (dir.0.join("Notes"), dir.0.join("data"));
    fs::create_dir_all(&v).unwrap();
    fs::create_dir_all(&data).unwrap();
    fs::write(v.join("Welcome.md"), "w").unwrap();
    fs::write(v.join("Other.md"), "o").unwrap();
    let theirs = serde_json::json!({"version": 3, "vault": crate::paths::path_text(&v), "vaults": [crate::paths::path_text(&v)], "panels": {"left": 3}}).to_string();
    fs::write(data.join("settings.json"), &theirs).unwrap();
    let mut core = Core::default();
    let (warning, _) = core.start_on(None, docs);
    *core.vault.watch_mut() = None;
    assert!(warning.is_some_and(|w| w.contains("newer version") && w.contains("format 3")));
    assert_eq!(core.vault.root.as_deref(), Some(v.as_path()), "the vault it names is opened");
    // an edit and another tab: the edit is saved, the tabs are not, and that is said
    core.run(Command::Open { rel: "Other.md".into(), new_tab: true }, docs);
    core.run(Command::SetText { rel: "Other.md".into(), text: "typed".into() }, docs);
    let (quit, fx) = core.shutdown(docs);
    assert_eq!(quit, Quit::Settings, "{fx:?}");
    assert!(core.settings_error().is_some_and(|e| e.contains("newer version of Notes Vault (format 3")), "{:?}", core.settings_error());
    assert_eq!(read(&v, "Other.md"), "typed");
    assert_eq!(fs::read_to_string(data.join("settings.json")).unwrap(), theirs);
    // (the snapshot of the note saved, the lock a save takes: nothing kept aside)
    assert_eq!(names(&data), ["recovery", "settings.json", "settings.json.lock"]);
}

/// No save can write the settings in `data`: a folder has the lock file's name.
fn block(data: &Path) {
    let lock = data.join("settings.json.lock");
    let _ = fs::remove_file(&lock);
    fs::create_dir_all(&lock).unwrap();
}

fn unblock(data: &Path) {
    fs::remove_dir(data.join("settings.json.lock")).unwrap();
}

/// How often a failure to write the settings was told.
fn told(fx: &[Effect]) -> usize {
    fx.iter().filter(|e| matches!(e, Effect::SettingsError(_))).count()
}

/// Settings that name the vault `v` (with `Welcome.md`, `A.md`, `B.md`, `C.md`) as open
/// last, with two tabs (B the active one) and three recent files, written to `data`.
fn settings_of_a_last_run(v: &Path, data: &Path) -> Vec<PathBuf> {
    fs::create_dir_all(v).unwrap();
    for f in ["Welcome.md", "A.md", "B.md", "C.md"] {
        fs::write(v.join(f), f).unwrap();
    }
    let recent = ["B.md", "C.md", "A.md"].map(|f| v.join(f)).to_vec();
    let mut s = Settings::default();
    s.vault = Some(v.to_path_buf());
    s.vaults = vec![v.to_path_buf()];
    s.sessions.insert(v.to_path_buf(), "1\nlive\tA.md\nlive\tB.md".into());
    s.recent = recent.clone();
    Store::at(data).save(&s).unwrap();
    recent
}

/// A start brings back the vault and its tabs and changes nothing by that: the recent files
/// are the ones of the last run in their order (the tabs that come back were not opened
/// anew, and the note a vault shows first, which gives way to them, was never opened), and
/// a quit right after has nothing to save. It asks for no lock then: it goes through where
/// no save could. What the user does after a start is saved as ever, and holds the quit
/// where it cannot be.
#[test]
fn a_start_that_changes_nothing_saves_nothing_and_keeps_the_recent_files() {
    let dir = Dir::new("start-no-op");
    let (v, data) = (dir.0.join("V"), dir.0.join("data"));
    let recent = settings_of_a_last_run(&v, &data);
    let file = data.join("settings.json");
    let before = fs::read(&file).unwrap();
    block(&data);
    let docs = &mut ();
    let start = || {
        let mut core = Core::default();
        let fx = core.start(&mut ());
        *core.vault.watch_mut() = None;
        (core, fx)
    };
    for round in 0..2 {
        let (mut core, fx) = start();
        assert_eq!((tabs(&core), core.ws.active), (vec![(note("A.md"), Mode::Live), (note("B.md"), Mode::Live)], 1), "{round}");
        assert_eq!(core.ws.recent, recent, "the start reordered the recent files, or added to them ({round})");
        assert_eq!(told(&fx), 0);
        let (quit, fx) = core.shutdown(docs);
        assert_eq!((quit, told(&fx), core.settings_error()), (Quit::Saved, 0, None), "a start with nothing changed had something to save ({round}): {fx:?}");
        assert_eq!(fs::read(&file).unwrap(), before, "{round}");
    }

    // what the user opens is a recent file, and a change to save: the quit is held for it
    let (mut core, _) = start();
    core.run(Command::Open { rel: "C.md".into(), new_tab: false }, docs);
    let opened = ["C.md", "B.md", "A.md"].map(|f| v.join(f));
    assert_eq!(core.ws.recent, opened);
    let (quit, fx) = core.shutdown(docs);
    assert_eq!((quit, told(&fx)), (Quit::Settings, 1), "{fx:?}");
    assert_eq!(fs::read(&file).unwrap(), before);
    unblock(&data);
    assert_eq!(core.shutdown(docs).0, Quit::Saved);
    let (s, _) = Store::at(&data).load();
    assert_eq!((s.recent.as_slice(), s.sessions.get(&v).map(String::as_str)), (&opened[..], Some("1\nlive\tA.md\nlive\tC.md")));

    // a tab closed, a preference set: saved as well, and said where that fails
    let saved = fs::read(&file).unwrap();
    block(&data);
    let (mut core, _) = start();
    assert_eq!(core.shutdown(docs).0, Quit::Saved, "(nothing changed again)");
    core.run(Command::CloseTab(Some(0)), docs);
    assert_eq!(core.shutdown(docs).0, Quit::Settings);
    let (mut core, _) = start();
    assert_eq!(told(&core.run(Command::SetPref(settings::Pref::SmartQuotes(true)), docs)), 1);
    assert_eq!(core.shutdown(docs).0, Quit::Settings);
    assert_eq!(fs::read(&file).unwrap(), saved);
    unblock(&data);
    assert_eq!(core.shutdown(docs).0, Quit::Saved);
    let (s, _) = Store::at(&data).load();
    assert!(s.smart_quotes && s.recent == opened);
}

/// The settings of a last run (`settings_of_a_last_run`: the vault `v`, three recent files)
/// that hold more than a start can show now: a known vault and a recent file on a drive
/// that is not plugged in, and `tabs` as the saved tabs of `v` (none: as an earlier version
/// left the settings of a vault it never saved tabs for). A second vault that is there is
/// known too. Written to `data`: the recent files and the vaults as a start shows them.
fn settings_with_more_than_is_there(v: &Path, data: &Path, tabs: Option<&str>) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let recent = settings_of_a_last_run(v, data);
    let root = v.parent().unwrap();
    let (second, away) = (root.join("Second"), root.join("Unplugged"));
    fs::create_dir_all(&second).unwrap();
    fs::write(second.join("S.md"), "s").unwrap();
    let mut store = Store::at(data);
    let (mut s, _) = store.load();
    s.vaults = vec![v.to_path_buf(), away.clone(), second.clone()];
    s.recent = vec![recent[0].clone(), away.join("Far.md"), recent[1].clone(), recent[2].clone(), v.join("Gone.md")];
    s.sessions.insert(away.clone(), "0\nlive\tFar.md".into());
    match tabs {
        Some(t) => s.sessions.insert(v.to_path_buf(), t.into()),
        None => s.sessions.remove(v),
    };
    assert!(store.save(&s).unwrap());
    (recent, vec![v.to_path_buf(), second])
}

/// The app as it starts on the settings of the test's data folder, the vault not watched.
fn started() -> (Core, Vec<Effect>) {
    let mut core = Core::default();
    let fx = core.start(&mut ());
    *core.vault.watch_mut() = None;
    (core, fx)
}

/// What a start leaves out of what it shows is no change of the user's, and nothing to
/// save: a recent file and a vault that are not there now (they are shown again once they
/// are), a saved tab whose note is gone, the first note shown where no tabs were saved. The
/// settings are a file that can be read, and no save can be made (the lock cannot be had):
/// a quit right after the start goes through, as do the saves a frontend makes by itself
/// and an end without a choice, and the file holds the bytes it held, at each of two
/// starts. So it does where a save could be made: none is.
#[test]
fn what_a_start_does_not_show_is_no_change_to_save() {
    // (the saved tabs, and the tabs a start shows of them with the active one)
    let cases = [
        (Some("2\nlive\tA.md\nlive\tGone.md\nsource\tB.md"), vec![(note("A.md"), Mode::Live), (note("B.md"), Mode::Source)], 1),
        (None, vec![(note("Welcome.md"), Mode::Live)], 0),
    ];
    for (i, (saved, shown, active)) in cases.into_iter().enumerate() {
        let dir = Dir::new(&format!("start-shows-less-{i}"));
        let (v, data) = (dir.0.join("V"), dir.0.join("data"));
        let (recent, vaults) = settings_with_more_than_is_there(&v, &data, saved);
        let file = data.join("settings.json");
        let before = fs::read(&file).unwrap();
        let docs = &mut ();
        for blocked in [true, true, false] {
            if blocked {
                block(&data);
            }
            let (mut core, fx) = started();
            // shown as ever: what is there
            assert_eq!((tabs(&core), core.ws.active), (shown.clone(), active), "{i}");
            assert_eq!((&core.ws.recent, &core.vaults), (&recent, &vaults), "{i}");
            assert_eq!(told(&fx), 0);
            for fx in [core.save_in_background(docs), core.save(docs), core.tick(Instant::now(), docs)] {
                assert!(fx.is_empty() && core.settings_error().is_none() && !core.settings_waiting(), "a save by itself had something to write ({i}): {fx:?}");
            }
            let (quit, fx) = core.shutdown(docs);
            assert_eq!((quit, told(&fx), core.settings_error()), (Quit::Saved, 0, None), "a start with nothing done had something to save ({i}, the lock {}): {fx:?}", if blocked { "cannot be had" } else { "is free" });
            let (ended, fx) = core.end(Duration::ZERO, docs);
            assert_eq!((ended, told(&fx)), (Ended { kept: true, lost: vec![], settings: None, sessions: None }, 0), "{i}");
            assert_eq!(fs::read(&file).unwrap(), before, "{i}");
            if blocked {
                unblock(&data);
            }
        }
        // (the lock file a save would have made is not even there: none was tried)
        assert!(!data.join("settings.json.lock").exists(), "{i}");
    }
}

/// The control of the test above, on the same settings: what the user does is saved as
/// ever, and holds the quit where it cannot be. With it the settings are written as they
/// are shown, as they always were: the recent files and the vaults that are there, the
/// tabs that came back. The tabs saved for a vault that is not there stay.
#[test]
fn what_the_user_changes_after_such_a_start_is_saved() {
    let dir = Dir::new("start-shows-less-changed");
    let (v, data) = (dir.0.join("V"), dir.0.join("data"));
    let (second, away) = (dir.0.join("Second"), dir.0.join("Unplugged"));
    let saved = "2\nlive\tA.md\nlive\tGone.md\nsource\tB.md";
    let docs = &mut ();
    let file = data.join("settings.json");
    let load = || Store::at(&data).load().0;
    let again = || {
        let _ = fs::remove_dir_all(&data);
        let shown = settings_with_more_than_is_there(&v, &data, Some(saved));
        (shown, load(), fs::read(&file).unwrap())
    };
    let back = "1\nlive\tA.md\nsource\tB.md"; // (the tabs as a start brings them back)

    // a preference: saved at once, and held where it cannot be
    let ((recent, vaults), held, before) = again();
    block(&data);
    let (mut core, _) = started();
    assert_eq!(told(&core.run(Command::SetPref(settings::Pref::SmartQuotes(true)), docs)), 1);
    let (quit, fx) = core.shutdown(docs);
    assert_eq!((quit, told(&fx)), (Quit::Settings, 1), "{fx:?}");
    assert_eq!(fs::read(&file).unwrap(), before);
    unblock(&data);
    assert_eq!(core.shutdown(docs).0, Quit::Saved);
    let s = load();
    assert!(s.smart_quotes);
    assert_eq!((&s.recent, &s.vaults, s.sessions.get(&v).map(String::as_str)), (&recent, &vaults, Some(back)), "written as shown, as ever");
    assert_eq!(s.sessions.get(&away), held.sessions.get(&away), "the tabs of a vault that is not there are lost");

    // a note opened: the newest recent file and a tab
    let ((recent, vaults), held, before) = again();
    block(&data);
    let (mut core, _) = started();
    core.run(Command::Open { rel: "C.md".into(), new_tab: true }, docs);
    assert_eq!(core.shutdown(docs).0, Quit::Settings);
    assert_eq!(fs::read(&file).unwrap(), before);
    unblock(&data);
    assert_eq!(core.shutdown(docs).0, Quit::Saved);
    let s = load();
    assert_eq!(s.recent, [recent[1].clone(), recent[0].clone(), recent[2].clone()]);
    assert_eq!(s.sessions.get(&v).map(String::as_str), Some("2\nlive\tA.md\nsource\tB.md\nlive\tC.md"));
    assert_eq!((&s.vaults, s.sessions.get(&away)), (&vaults, held.sessions.get(&away)));

    // a tab closed, a tab's note changed by going to another: the tabs are written
    for change in [Command::CloseTab(Some(0)), Command::Open { rel: "C.md".into(), new_tab: false }] {
        let (_, _, before) = again();
        block(&data);
        let (mut core, _) = started();
        core.run(change.clone(), docs);
        assert_eq!(core.shutdown(docs).0, Quit::Settings, "{change:?}");
        assert_eq!(fs::read(&file).unwrap(), before);
        unblock(&data);
        assert_eq!(core.shutdown(docs).0, Quit::Saved);
        assert_eq!(load().sessions.get(&v).cloned(), Some(core.ws.session()), "{change:?}");
        assert!(!core.ws.session().contains("Gone.md"));
    }

    // a vault forgotten
    let ((recent, _), _, _) = again();
    block(&data);
    let (mut core, _) = started();
    core.run(Command::ForgetVault(second.clone()), docs);
    assert_eq!(core.shutdown(docs).0, Quit::Settings);
    unblock(&data);
    assert_eq!(core.shutdown(docs).0, Quit::Saved);
    let s = load();
    assert_eq!((&s.vaults, &s.recent, s.sessions.get(&v).map(String::as_str)), (&vec![v.clone()], &recent, Some(back)));

    // the recent files cleared: all of them, also where none of them was shown
    for none_shown in [false, true] {
        let ((_, vaults), _, _) = again();
        if none_shown {
            let mut store = Store::at(&data);
            let (mut s, _) = store.load();
            s.recent = vec![away.join("Far.md")];
            store.save(&s).unwrap();
        }
        block(&data);
        let (mut core, _) = started();
        assert_eq!(core.ws.recent.is_empty(), none_shown);
        core.run(Command::ClearRecent, docs);
        assert_eq!(core.shutdown(docs).0, Quit::Settings, "the recent files were cleared, and that is not saved ({none_shown})");
        unblock(&data);
        assert_eq!(core.shutdown(docs).0, Quit::Saved);
        let s = load();
        assert_eq!((s.recent, &s.vaults), (vec![], &vaults), "{none_shown}");
    }

    // another vault opened: it is the one open last, its tabs are saved
    let (_, _, _) = again();
    block(&data);
    let (mut core, _) = started();
    core.run(Command::SwitchVault(second.clone()), docs);
    *core.vault.watch_mut() = None;
    assert_eq!(core.shutdown(docs).0, Quit::Settings);
    unblock(&data);
    assert_eq!(core.shutdown(docs).0, Quit::Saved);
    let s = load();
    assert_eq!((s.vault.as_ref(), s.sessions.get(&second).map(String::as_str)), (Some(&second), Some("0\nlive\tS.md")));
    assert_eq!(s.sessions.get(&v).map(String::as_str), Some(back), "the tabs of the vault that was left");
}

/// A start on a vault named on the command line: where that is the one open last, it is a
/// start as any other, with nothing to save. Another one is the user's choice, and saved as
/// ever: it is the vault open last from then on, known, with its tabs.
#[test]
fn a_vault_named_at_the_start_is_saved_where_it_is_another() {
    let dir = Dir::new("start-named");
    let (v, data) = (dir.0.join("V"), dir.0.join("data"));
    let (second, new) = (dir.0.join("Second"), dir.0.join("New"));
    settings_with_more_than_is_there(&v, &data, Some("1\nlive\tA.md\nlive\tGone.md"));
    fs::create_dir_all(&new).unwrap();
    fs::write(new.join("N.md"), "n").unwrap();
    let file = data.join("settings.json");
    let before = fs::read(&file).unwrap();
    let docs = &mut ();
    let start_on = |named: &Path| {
        let mut core = Core::default();
        core.start_on(Some(named.to_path_buf()), &mut ());
        *core.vault.watch_mut() = None;
        assert_eq!(core.vault.root.as_deref(), Some(named));
        core
    };
    block(&data);
    let mut core = start_on(&v);
    assert_eq!(core.shutdown(docs).0, Quit::Saved, "the vault open last, named: nothing changed");
    assert_eq!(fs::read(&file).unwrap(), before);
    // a known one, and one that is new to the list
    for (named, first, vaults) in [(&second, "S.md", vec![v.clone(), second.clone()]), (&new, "N.md", vec![v.clone(), second.clone(), new.clone()])] {
        block(&data);
        let mut core = start_on(named);
        assert_eq!(core.shutdown(docs).0, Quit::Settings, "{named:?}");
        unblock(&data);
        assert_eq!(core.shutdown(docs).0, Quit::Saved);
        let (s, _) = Store::at(&data).load();
        assert_eq!((s.vault.as_ref(), s.sessions.get(named).cloned()), (Some(named), Some(format!("0\nlive\t{first}"))));
        assert_eq!(s.vaults, vaults, "{named:?}");
        assert_eq!(s.sessions.get(&v).map(String::as_str), Some("1\nlive\tA.md\nlive\tGone.md"));
    }
}

/// The first start of all, and the first one after an earlier version: the settings are
/// written as ever. With no settings yet, a quit writes them (and is held where it cannot);
/// those of an earlier version (`app.ron`) are taken over at once, and a start on what was
/// taken over has nothing more to save.
#[test]
fn a_first_start_and_one_after_an_earlier_version_write_the_settings() {
    let dir = Dir::new("start-first");
    let data = dir.0.join("data");
    let file = data.join("settings.json");
    let docs = &mut ();
    fs::create_dir_all(&data).unwrap();
    block(&data);
    let (mut core, _) = started();
    assert!(core.vault.root.is_none() && !file.exists());
    assert_eq!(core.shutdown(docs).0, Quit::Settings, "a first start leaves no settings where they cannot be written, and says so");
    unblock(&data);
    assert_eq!(core.shutdown(docs).0, Quit::Saved);
    assert_eq!(Store::at(&data).load(), (Settings::default(), settings::Origin::File));

    // an earlier version's: a vault with tabs, a recent file that is gone
    fs::remove_file(&file).unwrap();
    let v = dir.0.join("V");
    fs::create_dir_all(&v).unwrap();
    fs::write(v.join("A.md"), "a").unwrap();
    let text = |p: &Path| crate::paths::path_text(p);
    let legacy: HashMap<String, String> = [("vault".to_string(), text(&v)), ("vaults".to_string(), text(&v)), ("recent".to_string(), format!("{}\n{}", text(&v.join("Gone.md")), text(&v.join("A.md")))), ("smart_quotes".to_string(), "true".to_string())].into();
    fs::write(data.join("app.ron"), ron::to_string(&legacy).unwrap()).unwrap();
    let (mut core, _) = started();
    assert_eq!((core.vault.root.as_ref(), tabs(&core)), (Some(&v), vec![(note("A.md"), Mode::Live)]));
    let taken = fs::read(&file).expect("the settings of the earlier version were not taken over");
    let (s, origin) = Store::at(&data).load();
    assert_eq!((origin, s.smart_quotes, s.recent.len()), (settings::Origin::File, true, 2));
    block(&data);
    assert_eq!(core.shutdown(docs).0, Quit::Saved, "taken over, and nothing done since");
    let (mut core, _) = started();
    assert_eq!(core.shutdown(docs).0, Quit::Saved);
    assert_eq!(fs::read(&file).unwrap(), taken);
}

/// The recent files are the ones the user opened, the newest first. What the app shows by
/// itself is none of them: the note a vault shows first when it is opened, the tabs of a
/// vault that come back when it is opened again, the tabs of a layout.
#[test]
fn what_the_app_brings_back_is_no_recent_file() {
    let dir = Dir::new("recent-own");
    let (one, two) = (dir.0.join("One"), dir.0.join("Two"));
    for (v, files) in [(&one, ["Welcome.md", "A.md", "B.md"]), (&two, ["Welcome.md", "X.md", "Y.md"])] {
        fs::create_dir_all(v).unwrap();
        for f in files {
            fs::write(v.join(f), f).unwrap();
        }
    }
    let docs = &mut ();
    let mut core = Core::default();
    core.switch_vault(one.clone(), docs);
    *core.vault.watch_mut() = None;
    assert_eq!(core.ws.tab(), note("Welcome.md"));
    assert!(core.ws.recent.is_empty(), "the note shown first was not opened by the user: {:?}", core.ws.recent);
    core.run(Command::Open { rel: "A.md".into(), new_tab: true }, docs);
    core.run(Command::Open { rel: "B.md".into(), new_tab: true }, docs);
    core.run(Command::SaveLayout { name: "L".into(), left: true, right: false }, docs);
    let mut want = vec![one.join("B.md"), one.join("A.md")];
    assert_eq!(core.ws.recent, want);
    // another vault, and back: the tabs are back, the recent files as they were
    core.switch_vault(two.clone(), docs);
    *core.vault.watch_mut() = None;
    assert_eq!((core.ws.tab(), &core.ws.recent), (note("Welcome.md"), &want));
    core.run(Command::Open { rel: "X.md".into(), new_tab: true }, docs);
    want.insert(0, two.join("X.md"));
    core.switch_vault(one.clone(), docs);
    *core.vault.watch_mut() = None;
    assert_eq!(core.ws.tabs.len(), 3);
    assert_eq!(core.ws.recent, want);
    // a layout loaded
    core.run(Command::CloseTab(None), docs);
    core.run(Command::LoadLayout("L".into()), docs);
    assert_eq!((core.ws.tabs.len(), &core.ws.recent), (3, &want));
    // opened by the user, each of them: by a command, a link, back in the history
    core.run(Command::Open { rel: "A.md".into(), new_tab: false }, docs);
    assert_eq!(core.ws.recent, [one.join("A.md"), two.join("X.md"), one.join("B.md")]);
    core.run(Command::OpenLink("Welcome".into()), docs);
    assert_eq!(core.ws.recent.first(), Some(&one.join("Welcome.md")));
    core.run(Command::Back, docs);
    assert_eq!(core.ws.recent.first(), Some(&one.join("A.md")));
}

/// An app that ends without a choice (the terminal is gone, a signal to end) tries both for
/// themselves: the edits are saved or copied, and the tabs and the settings are written,
/// also where an edit could be kept nowhere. What failed is said, both where both did. A
/// quit the user is asked about writes no settings while an edit can be kept nowhere, as
/// ever: the app stays then, and gives up nothing.
#[test]
fn an_app_that_ends_tries_the_edits_and_the_settings_each_for_itself() {
    let dir = Dir::new("end");
    let docs = &mut ();
    let mut core = Core::default();
    core.start(docs);
    core.run(Command::CreateVault { parent: dir.0.clone(), name: "Notes".into() }, docs);
    *core.vault.watch_mut() = None;
    let (v, data) = (dir.0.join("Notes"), dir.0.join("data"));
    fs::create_dir(v.join("Sub")).unwrap();
    fs::write(v.join("Sub/N.md"), "n").unwrap();
    fs::write(v.join("Other.md"), "o").unwrap();
    core.rescan(docs);
    assert_eq!(core.shutdown(docs).0, Quit::Saved);
    let session = |data: &Path| Store::at(data).load().0.sessions.get(&v).cloned().unwrap_or_default();
    assert_eq!(session(&data), "0\nlive\tWelcome.md");
    // an edit that can be kept nowhere (its folder is gone, and a file stands where the
    // snapshots would go), and a tab opened since the settings were written
    core.run(Command::Open { rel: "Sub/N.md".into(), new_tab: true }, docs);
    core.run(Command::SetText { rel: "Sub/N.md".into(), text: "typed".into() }, docs);
    fs::remove_dir_all(v.join("Sub")).unwrap();
    fs::write(data.join("recovery"), "").unwrap();

    // asked about (the app stays): the settings are not written
    let (quit, _) = core.shutdown(docs);
    assert_eq!((quit, session(&data).as_str()), (Quit::Edits, "0\nlive\tWelcome.md"));
    // ended: the edit is lost and said so, the tabs are written all the same
    let (ended, fx) = core.end(Duration::ZERO, docs);
    assert!(!ended.kept && ended.settings.is_none(), "{ended:?}");
    assert!(matches!(&ended.lost[..], [.., last] if last.contains("“Sub/N.md” could not be saved anywhere")), "{ended:?}");
    // one try of the edits, and what is said is what came of that try: the save that
    // failed and the copy that could not be made, each once (the settings are written
    // without the edits being saved a second time, which would say the first again)
    let said: Vec<String> = fx.iter().filter_map(|e| if let Effect::Error { msg, .. } = e { Some(msg.clone()) } else { None }).collect();
    assert_eq!(ended.lost, said);
    assert_eq!(said.len(), 2, "{said:?}");
    assert!(said[0] != said[1] && said[0].contains("Sub/N.md"), "{said:?}");
    assert_eq!(session(&data), "1\nlive\tWelcome.md\nlive\tSub/N.md", "the tabs were not written because an edit could not be kept");
    assert_eq!(core.vault.note(Path::new("Sub/N.md")).unwrap().text, "typed", "(still held: nothing is given up before the frontend is gone)");

    // neither can be saved: both are said, and the settings are as they were
    core.run(Command::Open { rel: "Other.md".into(), new_tab: true }, docs);
    block(&data);
    let (ended, fx) = core.end(Duration::ZERO, docs);
    assert!(!ended.kept && ended.lost.iter().any(|l| l.contains("“Sub/N.md”")), "{ended:?}");
    assert!(ended.settings.as_ref().is_some_and(|e| e.contains("the lock file of the settings could not be opened")), "{ended:?}");
    assert_eq!(told(&fx), 1);
    unblock(&data);
    assert_eq!(session(&data), "1\nlive\tWelcome.md\nlive\tSub/N.md");

    // the settings alone
    fs::create_dir(v.join("Sub")).unwrap();
    block(&data);
    let (ended, _) = core.end(Duration::ZERO, docs);
    assert!(ended.kept && ended.lost.is_empty() && ended.settings.is_some(), "{ended:?}");
    assert_eq!(read(&v, "Sub/N.md"), "typed");
    // and all of it
    unblock(&data);
    let (ended, _) = core.end(Duration::ZERO, docs);
    assert_eq!(ended, Ended { kept: true, lost: vec![], settings: None, sessions: None });
    assert_eq!(session(&data), "2\nlive\tWelcome.md\nlive\tSub/N.md\nlive\tOther.md");

    // an edit whose save fails and whose copy is made: kept, nothing lost, and its failed
    // save told once (it is tried once)
    core.run(Command::SetText { rel: "Sub/N.md".into(), text: "more".into() }, docs);
    fs::remove_dir_all(v.join("Sub")).unwrap();
    fs::remove_file(data.join("recovery")).unwrap();
    let (ended, fx) = core.end(Duration::ZERO, docs);
    assert_eq!(ended, Ended { kept: true, lost: vec![], settings: None, sessions: None }, "{fx:?}");
    let said = fx.iter().filter(|e| matches!(e, Effect::Error { msg, .. } if msg.contains("Sub/N.md"))).count();
    assert_eq!(said, 1, "{fx:?}");
}

/// An end waits for a lock another program holds on the settings for as long as its caller
/// gives it, and no longer: who ends the program may itself have little time. Held for all
/// of that (a real lock, in another process), the settings are not written and that is
/// said as what it is, nothing is written without the lock, and nothing is left to look
/// again. Let go of within it, they are written, with what the other program saved.
#[test]
#[cfg_attr(not(feature = "timing-tests"), ignore = "depends on real time: cargo test --features timing-tests")]
fn an_end_waits_for_the_lock_as_long_as_it_is_given() {
    use crate::test_hooks::Peer;
    let dir = Dir::new("end-lock");
    let docs = &mut ();
    let mut core = Core::default();
    core.start(docs);
    let data = dir.0.join("data");
    let file = data.join("settings.json");
    assert!(core.run(Command::SetPref(settings::Pref::SmartQuotes(true)), docs).is_empty());
    let before = fs::read(&file).unwrap();
    let given = Duration::from_millis(300);

    let peer = Peer::hold(&data, PEER);
    // (a save by a frontend that takes input found it held, and waits to look again)
    assert_eq!(core.run(Command::SetPref(settings::Pref::SmartDashes(true)), docs), [Effect::WakeAfter(SETTINGS_RETRY)]);
    let from = Instant::now();
    let (ended, fx) = core.end(given, docs);
    let took = from.elapsed();
    assert!(took >= given && took < given + settings::LOCK_WAIT / 10, "{took:?}");
    assert_eq!((ended, told(&fx)), (Ended { kept: true, lost: vec![], settings: Some(settings::BUSY.to_string()), sessions: None }, 1), "{fx:?}");
    assert!(!core.settings_waiting() && core.settings_error() == Some(settings::BUSY) && !fx.iter().any(|e| matches!(e, Effect::WakeAfter(_))), "{fx:?}");
    assert_eq!(core.tick(Instant::now(), docs), []);
    assert_eq!(fs::read(&file).unwrap(), before, "written without the lock");

    // let go of while the end waits: written, and what the other program saved is kept
    let held_for = Duration::from_millis(150);
    let from = Instant::now();
    let (ended, fx) = std::thread::scope(|scope| {
        scope.spawn(move || {
            std::thread::sleep(held_for);
            peer.release(r#"{"text_replace": true}"#);
        });
        core.end(settings::LOCK_WAIT, &mut ())
    });
    assert!(from.elapsed() >= held_for && from.elapsed() < settings::LOCK_WAIT / 2, "{:?}", from.elapsed());
    assert_eq!(ended, Ended { kept: true, lost: vec![], settings: None, sessions: None }, "{fx:?}");
    assert!(fx.contains(&Effect::SettingsWritten), "{fx:?}");
    let (s, _) = Store::at(&data).load();
    assert!(s.smart_quotes && s.smart_dashes && s.text_replace, "{s:?}");
}

/// A failure to write the settings is told as what it is (`Effect::SettingsError`), in the
/// language of the interface as it is then; that it is over is told by an effect as well.
/// Neither is known by a text: the language may change between the two.
#[test]
fn a_settings_failure_and_its_end_are_told_whatever_the_language() {
    let dir = Dir::new("settings-language");
    let docs = &mut ();
    let mut core = Core::default();
    core.start(docs);
    let data = dir.0.join("data");
    block(&data);
    let fx = core.run(Command::SetPref(settings::Pref::Readable(false)), docs);
    assert!(matches!(&fx[..], [Effect::SettingsError(m)] if m.starts_with("The settings could not be saved. (")), "{fx:?}");
    // the language is changed while they cannot be written: said again, in that language
    let fx = core.run(Command::SetPref(settings::Pref::Language(1)), docs);
    assert!(matches!(&fx[..], [Effect::SettingsError(m)] if m.starts_with("Die Einstellungen konnten nicht gespeichert werden. (")), "{fx:?}");
    unblock(&data);
    let fx = core.run(Command::SetPref(settings::Pref::Readable(true)), docs);
    i18n::set_lang(0);
    assert_eq!(fx, [Effect::SettingsWritten]);
    assert_eq!(Store::at(&data).load().0.language, 1);
}

/// The other program of the tests of the settings' lock (`test_hooks::Peer`); as a test of
/// its own it does nothing.
#[test]
fn another_program_holds_the_settings() {
    crate::test_hooks::settings_peer();
}

const PEER: &str = "app::tests::another_program_holds_the_settings";

/// Another program holds the lock of the settings (a real lock on the lock file, held by
/// another process) while this one quits. No try to quit waits for it: each comes back at
/// once and says that the save waits (`Quit::Waiting`), however many are made, and a change
/// of a preference does not wait either. Nothing is written without the lock. The core looks
/// again by itself (`tick`); once the other program has let go, the save is made, into the
/// file as that program left it: what it wrote under its lock is kept, and so is ours.
#[test]
#[cfg_attr(not(feature = "timing-tests"), ignore = "depends on real time: cargo test --features timing-tests")]
fn a_quit_does_not_wait_for_a_lock_another_program_holds() {
    use crate::test_hooks::Peer;
    let dir = Dir::new("lock-held");
    let docs = &mut ();
    let mut core = Core::default();
    core.start(docs);
    core.run(Command::CreateVault { parent: dir.0.clone(), name: "Notes".into() }, docs);
    *core.vault.watch_mut() = None;
    let (v, data) = (dir.0.join("Notes"), dir.0.join("data"));
    assert_eq!(core.shutdown(docs).0, Quit::Saved);
    let file = data.join("settings.json");
    let before = fs::read(&file).unwrap();
    core.run(Command::NewNote(PathBuf::new()), docs);
    core.run(Command::SetText { rel: "Untitled.md".into(), text: "typed".into() }, docs);
    let soon = settings::LOCK_WAIT / 5;

    let peer = Peer::hold(&data, PEER);
    let from = Instant::now();
    let (quit, fx) = core.shutdown(docs);
    assert!(from.elapsed() < soon, "the quit waited for the lock: {:?}", from.elapsed());
    assert_eq!((quit, told(&fx), core.settings_error()), (Quit::Waiting, 0, None), "{fx:?}");
    assert!(fx.contains(&Effect::WakeAfter(SETTINGS_RETRY)) && core.settings_waiting() && core.quit_held(Quit::Waiting, docs));
    assert_eq!(read(&v, "Untitled.md"), "typed", "the edit is saved without the settings");
    // a burst of tries, as a key held down sends them, and a preference changed meanwhile
    let from = Instant::now();
    for _ in 0..40 {
        assert_eq!(core.shutdown(docs).0, Quit::Waiting);
    }
    let fx = core.run(Command::SetPref(settings::Pref::SmartQuotes(true)), docs);
    assert_eq!(fx, [Effect::WakeAfter(SETTINGS_RETRY)]);
    for _ in 0..5 {
        let fx = core.tick(Instant::now(), docs);
        assert!(fx.contains(&Effect::WakeAfter(SETTINGS_RETRY)) && core.settings_waiting(), "{fx:?}");
    }
    assert!(from.elapsed() < soon, "a try waited for the lock: {:?}", from.elapsed());
    assert_eq!(fs::read(&file).unwrap(), before, "written without the lock");

    // the other program saves (a layout, a preference) and lets go: the next look saves ours
    peer.release(r#"{"workspaces": {"Theirs": "true\tfalse\n0"}, "smart_dashes": true}"#);
    let fx = core.tick(Instant::now(), docs);
    assert!(!core.settings_waiting() && core.settings_error().is_none() && told(&fx) == 0, "{fx:?}");
    assert!(!core.quit_held(Quit::Waiting, docs));
    assert_eq!(core.shutdown(docs).0, Quit::Saved);
    let (s, _) = Store::at(&data).load();
    assert_eq!(s.sessions.get(&v).map(String::as_str), Some("1\nlive\tWelcome.md\nlive\tUntitled.md"));
    assert!(s.smart_quotes, "our preference");
    assert!(s.smart_dashes && s.workspaces.contains_key("Theirs"), "what the other program saved meanwhile is lost: {s:?}");
}

/// A lock another program never lets go of is not waited for for ever, and not at all by a
/// caller that takes input: after `settings::LOCK_WAIT` of looking again the save has
/// failed, is told so once and holds the quit as any failure does; the next try starts
/// anew, and writes once the lock is free. A frontend that cannot look again (it is being
/// stopped, or ends) does wait for the lock, and has it when the other program lets go.
#[test]
#[cfg_attr(not(feature = "timing-tests"), ignore = "depends on real time: cargo test --features timing-tests")]
fn a_lock_held_for_too_long_fails_the_save_and_a_stop_waits_for_it() {
    use crate::test_hooks::Peer;
    let dir = Dir::new("lock-long");
    let docs = &mut ();
    let mut core = Core::default();
    core.start(docs);
    let data = dir.0.join("data");
    let file = data.join("settings.json");
    assert!(core.run(Command::SetPref(settings::Pref::SmartQuotes(true)), docs).is_empty());
    let before = fs::read(&file).unwrap();

    let peer = Peer::hold(&data, PEER);
    let asked = Instant::now();
    assert_eq!(core.run(Command::SetPref(settings::Pref::SmartDashes(true)), docs), [Effect::WakeAfter(SETTINGS_RETRY)]);
    // looked at again for as long as a save would wait, and not told meanwhile
    let fx = core.tick(asked + settings::LOCK_WAIT / 2, docs);
    assert!(told(&fx) == 0 && core.settings_waiting() && core.settings_error().is_none(), "{fx:?}");
    let fx = core.tick(asked + settings::LOCK_WAIT + Duration::from_secs(1), docs);
    assert!(matches!(&fx[..], [Effect::SettingsError(m)] if m.contains(settings::BUSY)), "{fx:?}");
    assert!(!core.settings_waiting() && core.settings_error() == Some(settings::BUSY));
    assert_eq!(core.tick(Instant::now(), docs), [], "(nothing is tried again by itself after that)");
    // a quit is held for it as for any failure; the try it makes starts to wait anew
    assert!(core.quit_held(Quit::Settings, docs));
    let (quit, fx) = core.shutdown(docs);
    assert_eq!((quit, told(&fx)), (Quit::Waiting, 0), "{fx:?}");
    assert_eq!(fs::read(&file).unwrap(), before, "written without the lock");

    // a stop cannot look again: it waits here, until the other program lets go
    let held_for = Duration::from_millis(400);
    let from = Instant::now();
    let fx = std::thread::scope(|scope| {
        scope.spawn(move || {
            std::thread::sleep(held_for);
            peer.release("");
        });
        core.save_at_once(&mut ())
    });
    assert!(from.elapsed() >= held_for, "saved while the other program held the lock: {:?}", from.elapsed());
    assert!(fx.contains(&Effect::SettingsWritten) && !core.settings_waiting() && core.settings_error().is_none(), "{fx:?}");
    let (s, _) = Store::at(&data).load();
    assert!(s.smart_quotes && s.smart_dashes);
}

/// An edit that only the snapshots can take is kept there only where the file recovery will
/// find it at the next start. A folder can take files and not list them (write and search,
/// no read): a snapshot written into one, or into a folder under such a one, is there and
/// is never shown. So it is by every way the app is left or stopped (`shutdown`, `end`,
/// `keep_pending`, which all keep through `Vault::keep_copies`): the edit counts as kept
/// nowhere and stays held as it is, nothing is written where no one would see it, however
/// often it is tried; once the folder can be listed the edit is kept in one copy, which a
/// vault opened anew lists for its file and reads. A copy made before stops counting when
/// its folder can be listed no more, and stands for its text again once it can.
#[cfg(unix)]
#[test]
fn an_edit_is_kept_with_the_snapshots_only_where_the_file_recovery_can_list_it() {
    use crate::snapshots::read_snap;
    use std::os::unix::fs::PermissionsExt;
    for of_the_vault in [false, true] {
        let dir = Dir::new(if of_the_vault { "unlisted-root" } else { "unlisted-folder" });
        let docs = &mut ();
        let mut core = Core::default();
        core.start(docs);
        core.run(Command::CreateVault { parent: dir.0.clone(), name: "Notes".into() }, docs);
        *core.vault.watch_mut() = None;
        let v = dir.0.join("Notes");
        fs::create_dir(v.join("Sub")).unwrap();
        fs::write(v.join("Sub/N.md"), "n").unwrap();
        core.rescan(docs);
        let n = Path::new("Sub/N.md");
        // neither the file nor a draft next to it can be written: its folder is gone
        core.run(Command::SetText { rel: n.into(), text: "typed".into() }, docs);
        fs::remove_dir_all(v.join("Sub")).unwrap();
        let folder = core.vault.snap_dir(n).unwrap();
        fs::create_dir_all(&folder).unwrap();
        // the folder of the note's snapshots, or the one of all the vault's, takes files
        // and is passed through, and cannot be listed
        let closed = if of_the_vault { core.vault.recovery_dir().unwrap() } else { folder.clone() };
        let mode = |m: u32| fs::set_permissions(&closed, fs::Permissions::from_mode(m)).unwrap();
        mode(0o300);
        // (a user who may read every folder lists it all the same: what is asserted of each
        // try is what goes with what was seen here, never the one because of the other)
        let listed = fs::read_dir(&closed).is_ok();
        assert!(fs::write(folder.join("probe"), "").is_ok() && fs::remove_file(folder.join("probe")).is_ok(), "it takes files");
        type Leave = fn(&mut Core) -> (bool, Vec<Effect>);
        let ways: [(&str, Leave); 3] = [
            ("shutdown", |c| {
                let (quit, fx) = c.shutdown(&mut ());
                (quit == Quit::Saved, fx)
            }),
            ("end", |c| {
                let (ended, fx) = c.end(Duration::ZERO, &mut ());
                (ended.kept, fx)
            }),
            ("keep_pending", |c| c.keep_pending(&mut ())),
        ];
        let held = |core: &Core, why: &str| {
            assert!(core.vault.dirty().contains_key(n), "{why}");
            assert_eq!(core.vault.note(n).unwrap().text, "typed", "{why}");
        };
        if !listed {
            for round in 0..2 {
                for (way, leave) in &ways {
                    let why = format!("{way}, {round}, of the vault: {of_the_vault}");
                    let (kept, fx) = leave(&mut core);
                    assert!(!kept, "kept where the file recovery cannot find it ({why})");
                    assert!(fx.iter().any(|e| matches!(e, Effect::Error { msg, .. } if msg.contains("“Sub/N.md” could not be saved anywhere"))), "{why}: {fx:?}");
                    assert!(core.vault.spares().is_empty() && core.quit_held(Quit::Edits, docs), "{why}");
                    held(&core, &why);
                }
            }
            mode(0o755);
            assert_eq!(names(&folder), [""; 0], "written where no one would find it");
        }
        mode(0o755);
        // it can be listed: kept in one copy, by every way, and that copy stands for the text
        for (way, leave) in &ways {
            let (kept, fx) = leave(&mut core);
            assert!(kept, "{way}: {fx:?}");
            assert!(!core.quit_held(Quit::Edits, docs), "{way}");
            held(&core, way);
        }
        let [spare] = core.vault.spares() else { panic!("{:?}", core.vault.spares()) };
        let at = spare.at.clone();
        assert!(!spare.draft && at.parent() == Some(&folder) && names(&folder).len() == 1, "{spare:?}");
        // a new start: the file recovery lists that very file for the note, and reads it
        let again = Vault::open(v.clone());
        let files = again.snapshot_files();
        assert!(matches!(&files[..], [e] if e.dests == [n] && !e.legacy && e.dirs == [folder.clone()]), "{files:?}");
        let snaps = again.snapshots(n);
        assert_eq!((snaps.len(), snaps[0].path.clone(), read_snap(&snaps[0].path).unwrap()), (1, at.clone(), "typed".to_string()));
        // closed again: the copy made before is found no more, so it does not count, and no
        // other is written; open again, it stands for the text as before
        mode(0o300);
        if fs::read_dir(&closed).is_err() {
            for (way, leave) in &ways {
                let (kept, _) = leave(&mut core);
                assert!(!kept && core.vault.spares().is_empty() && core.quit_held(Quit::Edits, docs), "{way}");
                held(&core, way);
            }
            mode(0o755);
            assert_eq!(names(&folder).len(), 1, "another one written while it could not be listed");
        }
        mode(0o755);
        let (quit, fx) = core.shutdown(docs);
        assert_eq!(quit, Quit::Saved, "{fx:?}");
        assert!(matches!(core.vault.spares(), [s] if s.at == at), "{:?}", core.vault.spares());
        assert_eq!(names(&folder).len(), 1, "one copy of one text");
        held(&core, "kept in a copy, and still here");
    }
}

/// A vault "Notes" with `Top/Sub/N.md`, edited here and by another program: a conflict, which
/// no save writes, so that leaving keeps the edit in a copy. The vault, and the core.
#[cfg(unix)]
fn conflict_below(dir: &Dir) -> (PathBuf, Core) {
    let docs = &mut ();
    let mut core = Core::default();
    core.start(docs);
    core.run(Command::CreateVault { parent: dir.0.clone(), name: "Notes".into() }, docs);
    *core.vault.watch_mut() = None;
    let v = dir.0.join("Notes");
    fs::create_dir_all(v.join("Top/Sub")).unwrap();
    fs::write(v.join("Top/Sub/N.md"), "n").unwrap();
    core.rescan(docs);
    let n = Path::new("Top/Sub/N.md");
    core.run(Command::SetText { rel: n.into(), text: "typed".into() }, docs);
    fs::write(v.join(n), "theirs").unwrap();
    core.flush(docs);
    assert_eq!(core.vault.conflicts(), [n]);
    (v, core)
}

/// The ways a frontend leaves or is stopped, each as "every edit is kept" (`Core::shutdown`,
/// `Core::end`, and `Core::keep_pending`, which the window's `stash_draft` and the
/// terminal's stop come down to with `Vault::keep_copies`).
#[cfg(unix)]
type Leave = fn(&mut Core) -> (bool, Vec<Effect>);
#[cfg(unix)]
const LEAVES: [(&str, Leave); 3] = [
    ("shutdown", |c| {
        let (quit, fx) = c.shutdown(&mut ());
        (quit == Quit::Saved, fx)
    }),
    ("end", |c| {
        let (ended, fx) = c.end(Duration::ZERO, &mut ());
        (ended.kept, fx)
    }),
    ("keep_pending", |c| c.keep_pending(&mut ())),
];

/// A draft next to the file is a copy of an edit only where a user who looks for it in the
/// vault finds it: every folder from the vault down to it is listed, and the last one lists
/// the draft. A folder that takes files and cannot be listed (its own, or one above it)
/// would take the draft and never show it: none is written there, however often the app
/// is left, and the edit is kept with the snapshots, where the file recovery lists it for
/// the file and reads it byte for byte. Where that cannot be either, the edit is kept
/// nowhere: the quit is held, the stop refused, and it stays pending.
#[cfg(unix)]
#[test]
fn a_draft_is_written_only_where_the_vault_shows_it() {
    use crate::snapshots::read_snap;
    use std::os::unix::fs::PermissionsExt;
    for above in [false, true] {
        let dir = Dir::new(if above { "unshown-draft-above" } else { "unshown-draft" });
        let docs = &mut ();
        let (v, mut core) = conflict_below(&dir);
        let n = Path::new("Top/Sub/N.md");
        let closed = v.join(if above { "Top" } else { "Top/Sub" });
        let mode = |m: u32| fs::set_permissions(&closed, fs::Permissions::from_mode(m)).unwrap();
        let held = |core: &Core, why: &str| {
            assert!(core.vault.dirty().contains_key(n) && core.vault.conflicts() == [n], "{why}");
            assert_eq!(core.vault.note(n).unwrap().text, "typed", "{why}");
        };
        mode(0o300);
        // (a user who may read every folder lists it: then the draft is found and is the copy)
        let listed = fs::read_dir(&closed).is_ok();
        assert!(fs::write(v.join("Top/Sub/probe"), "").is_ok() && fs::remove_file(v.join("Top/Sub/probe")).is_ok(), "it takes files");
        if !listed {
            // the snapshots cannot take it either: kept nowhere, by every way, and said so
            let snaps = core.vault.recovery_dir().unwrap();
            let _ = fs::remove_dir_all(&snaps);
            fs::create_dir_all(snaps.parent().unwrap()).unwrap();
            fs::write(&snaps, "").unwrap();
            for round in 0..2 {
                for (way, leave) in &LEAVES {
                    let why = format!("{way}, {round}, above: {above}");
                    let (kept, fx) = leave(&mut core);
                    assert!(!kept, "kept where the vault does not show it ({why})");
                    assert!(fx.iter().any(|e| matches!(e, Effect::Error { msg, .. } if msg.contains("“Top/Sub/N.md” could not be saved anywhere") && msg.contains("would not be shown in the vault"))), "{why}: {fx:?}");
                    assert!(core.vault.spares().is_empty() && core.quit_held(Quit::Edits, docs), "{why}");
                    assert_eq!(core.at_stake(docs).edits, [n], "{why}");
                    held(&core, &why);
                }
            }
            fs::remove_file(&snaps).unwrap();
            // the snapshots take it: one copy there, found for the file, and no draft
            for (way, leave) in &LEAVES {
                let (kept, fx) = leave(&mut core);
                assert!(kept && !core.quit_held(Quit::Edits, docs), "{way}: {fx:?}");
                held(&core, way);
            }
            let [spare] = core.vault.spares() else { panic!("{:?}", core.vault.spares()) };
            assert!(!spare.draft && spare.rel == n, "{spare:?}");
            let files = core.vault.snapshot_files();
            assert!(matches!(&files[..], [e] if e.dests == [n] && !e.legacy), "{files:?}");
            let snaps = core.vault.snapshots(n);
            assert_eq!((snaps.len(), snaps[0].path.clone(), read_snap(&snaps[0].path).unwrap()), (1, spare.at.clone(), "typed".to_string()));
            mode(0o755);
            assert_eq!(names(&v.join("Top/Sub")), ["N.md"], "a draft written where no one would find it");
        }
        mode(0o755);
        // shown again: the copy made stands for the text, and no second one is made of it
        let before = core.vault.spares().to_vec();
        let (quit, fx) = core.shutdown(docs);
        assert_eq!(quit, Quit::Saved, "{fx:?}");
        if !listed {
            assert_eq!(core.vault.spares(), before);
            assert_eq!(names(&v.join("Top/Sub")), ["N.md"]);
        }
        held(&core, "kept in a copy, and still here");
    }
}

/// A draft that was a copy of an edit is one only while the vault still shows it and it is
/// read back as that text: once its folder (or one above it) cannot be listed any more, or
/// the draft cannot be read, it does not count, and the edit is kept anew, in the vault
/// where a draft is shown, else with the snapshots. Nothing is written into the folder
/// that hides it, and the draft that was there stays as it is.
#[cfg(unix)]
#[test]
fn a_draft_counts_only_while_the_vault_shows_it_and_it_can_be_read() {
    use crate::snapshots::read_snap;
    use std::os::unix::fs::PermissionsExt;
    for above in [false, true] {
        let dir = Dir::new(if above { "hidden-draft-above" } else { "hidden-draft" });
        let docs = &mut ();
        let (v, mut core) = conflict_below(&dir);
        let n = Path::new("Top/Sub/N.md");
        let (quit, fx) = core.shutdown(docs);
        assert_eq!(quit, Quit::Saved, "{fx:?}");
        let draft = v.join("Top/Sub/N (unsaved draft).md");
        assert!(matches!(core.vault.spares(), [s] if s.draft && s.at == draft && s.holds()), "{:?}", core.vault.spares());
        assert_eq!(fs::read(&draft).unwrap(), b"typed");
        // its folder, or the one above, is listed no more
        let closed = v.join(if above { "Top" } else { "Top/Sub" });
        let mode = |m: u32| fs::set_permissions(&closed, fs::Permissions::from_mode(m)).unwrap();
        mode(0o300);
        if fs::read_dir(&closed).is_err() {
            for (way, leave) in &LEAVES {
                let (kept, fx) = leave(&mut core);
                assert!(kept, "{way}: {fx:?}");
                let [spare] = core.vault.spares() else { panic!("{way}: {:?}", core.vault.spares()) };
                assert!(!spare.draft, "{way}: the draft no one finds stands for the edit: {spare:?}");
                assert_eq!(read_snap(&spare.at).unwrap(), "typed", "{way}");
                assert!(core.vault.snapshot_files().iter().any(|e| e.dests == [n] && !e.legacy), "{way}");
            }
            assert_eq!(core.vault.snapshots(n).len(), 1, "one copy of one text");
            mode(0o755);
            assert_eq!(names(&v.join("Top/Sub")), ["N (unsaved draft).md", "N.md"], "another draft written unseen");
            assert_eq!(fs::read(&draft).unwrap(), b"typed", "the draft stays as it is");
        }
        mode(0o755);
        // the draft is listed, but cannot be read: no copy; a second one is, and is the copy
        fs::set_permissions(&draft, fs::Permissions::from_mode(0o000)).unwrap();
        if fs::read(&draft).is_err() {
            let _ = fs::remove_dir_all(core.vault.recovery_dir().unwrap()); // (no snapshot stands for it)
            core.vault.spares_mut().retain(|s| s.draft);
            let (quit, fx) = core.shutdown(docs);
            assert_eq!(quit, Quit::Saved, "{fx:?}");
            let second = v.join("Top/Sub/N (unsaved draft) 1.md");
            assert!(matches!(core.vault.spares(), [s] if s.draft && s.at == second), "{:?}", core.vault.spares());
            assert_eq!(fs::read(&second).unwrap(), b"typed");
        }
        fs::set_permissions(&draft, fs::Permissions::from_mode(0o644)).unwrap();
        assert!(core.vault.dirty().contains_key(n) && core.vault.note(n).unwrap().text == "typed");
    }
}

/// A vault "Notes" of three notes with a folder `Sub`, and the settings of a last run in it:
/// two tabs (B the active one), B bookmarked, and a snapshot of B kept at second 100.
/// The vault and that snapshot.
fn vault_with_a_history(dir: &Dir) -> (PathBuf, PathBuf) {
    let docs = &mut ();
    let mut core = Core::default();
    core.start(docs);
    core.run(Command::CreateVault { parent: dir.0.clone(), name: "Notes".into() }, docs);
    *core.vault.watch_mut() = None;
    let v = dir.0.join("Notes");
    fs::create_dir(v.join("Sub")).unwrap();
    for f in ["A.md", "B.md"] {
        fs::write(v.join(f), f).unwrap();
    }
    core.rescan(docs);
    core.run(Command::Open { rel: "A.md".into(), new_tab: false }, docs);
    core.run(Command::Open { rel: "B.md".into(), new_tab: true }, docs);
    core.run(Command::ToggleBookmark(None), docs);
    crate::test_hooks::SNAP_SECOND.set(Some(100));
    let kept = core.vault.snap_new(Path::new("B.md"), b"B as it was").unwrap();
    crate::test_hooks::SNAP_SECOND.set(None);
    assert_eq!(core.shutdown(docs).0, Quit::Saved);
    (v, kept)
}

/// A snapshot of `rel` as a version before this one kept it for a vault opened as `spelled`:
/// in the folder named after that spelling. Where it is.
fn kept_under(spelled: &Path, rel: &str, second: i64, text: &str) -> PathBuf {
    let mut old = Vault::default();
    old.reset(spelled.to_path_buf());
    crate::test_hooks::SNAP_SECOND.set(Some(second));
    let at = old.snap_new(Path::new(rel), text.as_bytes()).unwrap();
    crate::test_hooks::SNAP_SECOND.set(None);
    at
}

/// Every file below `dir` with what it holds.
fn all_in(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut out = vec![];
    for name in names(dir) {
        let p = dir.join(name);
        if p.is_dir() { out.extend(all_in(&p)) } else { out.push((p.clone(), fs::read(&p).unwrap())) }
    }
    out
}

/// One folder is one vault, whatever it is spelled as: started on, switched to or opened by
/// a path through `..` or through a link, it is the vault the app knows, under the path it
/// knows it by, with its tabs, its bookmark and its snapshots. Nothing is known of it twice
/// afterwards, and a start that changes nothing writes nothing.
#[test]
fn a_vault_asked_for_by_another_spelling_is_the_vault_that_is_known() {
    let dir = Dir::new("alias");
    let docs = &mut ();
    let (v, kept) = vault_with_a_history(&dir);
    let settings = dir.0.join("data/settings.json");
    let saved = fs::read(&settings).unwrap();
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut spellings = vec![v.join("Sub/.."), v.join("Sub/../../Notes/Sub/..")];
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&v, dir.0.join("Link")).unwrap();
        spellings.extend([dir.0.join("Link"), dir.0.join("Link/Sub/..")]);
    }
    let is_the_vault = |core: &Core, why: &str| {
        assert_eq!((core.vault.root.clone(), core.vaults.clone()), (Some(v.clone()), vec![v.clone()]), "{why}");
        assert_eq!(tabs(core), [(note("A.md"), Mode::Live), (note("B.md"), Mode::Live)], "{why}");
        assert_eq!(core.ws.current().as_deref(), Some(Path::new("B.md")), "{why}");
        assert!(core.bookmarked(Path::new("B.md")), "{why}");
        let snaps: Vec<PathBuf> = core.vault.snapshots(Path::new("B.md")).into_iter().map(|s| s.path).collect();
        assert_eq!(snaps, std::slice::from_ref(&kept), "{why}");
        assert!(core.vault.snapshot_files().iter().any(|e| e.dests == [Path::new("B.md")]), "{why}");
    };
    for alias in &spellings {
        let why = alias.display().to_string();
        assert_ne!(*alias, v);
        // started on it (the terminal's `--vault`, a folder handed to the window)
        let mut core = Core::default();
        let (warning, fx) = core.start_on(Some(alias.clone()), docs);
        *core.vault.watch_mut() = None;
        assert!(warning.is_none() && !fx.iter().any(|e| matches!(e, Effect::Error { .. })), "{why}: {fx:?}");
        assert!(core.is_open(alias) && core.is_open(&v), "{why}");
        is_the_vault(&core, &why);
        // (nothing changed: nothing is written, and nothing is kept under the spelling)
        assert_eq!(core.shutdown(docs).0, Quit::Saved, "{why}");
        assert_eq!(fs::read(&settings).unwrap(), saved, "{why}");
        // switched to by it, from another vault, and opened by it
        core.run(Command::CreateVault { parent: dir.0.clone(), name: "Else".into() }, docs);
        assert_eq!(core.vault.root, Some(dir.0.join("Else")), "{why}");
        core.run(Command::SwitchVault(alias.clone()), docs);
        *core.vault.watch_mut() = None;
        assert_eq!(core.vaults, [dir.0.join("Else"), v.clone()], "{why}");
        core.vaults.retain(|known| *known == v);
        is_the_vault(&core, &why);
        let (opened, _) = core.open_vault(alias.clone(), docs);
        *core.vault.watch_mut() = None;
        assert!(opened && core.vault.root == Some(v.clone()) && core.vault.snapshots(Path::new("B.md")).len() == 1, "{why}");
        fs::remove_dir_all(dir.0.join("Else")).unwrap();
        fs::write(&settings, &saved).unwrap();
    }
}

/// What the system takes a spelling for decides, not how it reads: `..` after a link is the
/// folder above where the link leads, which is another folder than the vault the link
/// stands in, and gets nothing of that vault. A folder new to the app that is named
/// through a link keeps that name (the path the user chose), and is found by its real path
/// afterwards as the same vault; one named through `..` goes by its real path.
#[cfg(unix)]
#[test]
fn a_spelling_is_the_folder_the_system_takes_it_for() {
    use std::os::unix::fs::symlink;
    let dir = Dir::new("alias-links");
    let docs = &mut ();
    let (v, _) = vault_with_a_history(&dir);
    let real = |p: &Path| crate::vaults::real(p).unwrap();
    // Notes/Out leads to Other/Deep: Notes/Out/.. is Other, not Notes
    fs::create_dir_all(dir.0.join("Other/Deep")).unwrap();
    fs::write(dir.0.join("Other/B.md"), "another B").unwrap();
    symlink(dir.0.join("Other/Deep"), v.join("Out")).unwrap();
    let through = v.join("Out/..");
    let mut core = Core::default();
    core.start_on(Some(through.clone()), docs);
    *core.vault.watch_mut() = None;
    assert_eq!(core.vault.root, Some(real(&dir.0.join("Other"))));
    assert!(core.is_open(&through) && core.is_open(&dir.0.join("Other")) && !core.is_open(&v));
    assert_eq!(tabs(&core), [(note("B.md"), Mode::Live)], "the first note of that folder, not the tabs of the vault");
    assert!(core.vault.snapshots(Path::new("B.md")).is_empty() && core.vault.snapshot_files().is_empty(), "the history of another folder");
    assert!(!core.bookmarked(Path::new("B.md")));
    drop(core);

    // a new vault named through a link keeps the name; its real path is the same vault then
    fs::create_dir(dir.0.join("Real")).unwrap();
    fs::write(dir.0.join("Real/N.md"), "n").unwrap();
    symlink(dir.0.join("Real"), dir.0.join("Chosen")).unwrap();
    let chosen = dir.0.join("Chosen");
    let mut core = Core::default();
    core.start_on(Some(chosen.clone()), docs);
    *core.vault.watch_mut() = None;
    assert_eq!(core.vault.root, Some(chosen.clone()));
    let kept = core.vault.snap_new(Path::new("N.md"), b"earlier").unwrap();
    assert_eq!(core.shutdown(docs).0, Quit::Saved);
    for spelled in [dir.0.join("Real"), dir.0.join("Real/../Chosen"), chosen.clone()] {
        let mut core = Core::default();
        core.start_on(Some(spelled.clone()), docs);
        *core.vault.watch_mut() = None;
        assert_eq!(core.vault.root, Some(chosen.clone()), "{}", spelled.display());
        assert_eq!(core.vault.snapshots(Path::new("N.md")).into_iter().map(|s| s.path).collect::<Vec<_>>(), std::slice::from_ref(&kept), "{}", spelled.display());
    }
}

/// A version before this one kept the tabs and the snapshots of a vault under the spelling
/// it was opened by, so one folder can have two histories. Both are this vault's: the
/// snapshots of both are listed and restored from, the tabs of the vault's own path come
/// back, and neither is written over, moved or thinned out for the other. What is kept from
/// now on goes under the vault's own path.
#[test]
fn two_histories_of_one_vault_are_both_kept_as_they_are() {
    use crate::snapshots::read_snap;
    let dir = Dir::new("alias-both");
    let docs = &mut ();
    let (v, kept) = vault_with_a_history(&dir);
    let alias = v.join("Sub/..");
    let under_alias = kept_under(&alias, "B.md", 200, "B under the other spelling");
    let b = Path::new("B.md");
    // as that version left the settings: both spellings known, each with its tabs, the
    // other spelling the one open last
    let data = dir.0.join("data");
    let mut s = Store::at(&data).load().0;
    s.vaults = vec![v.clone(), alias.clone()];
    s.vault = Some(alias.clone());
    s.sessions.insert(alias.clone(), "0\nlive\tWelcome.md".into());
    let own_tabs = s.sessions[&v].clone();
    Store::at(&data).save(&s).unwrap();
    let alias_folder = under_alias.parent().unwrap().parent().unwrap().to_path_buf();
    assert_ne!(Some(alias_folder.clone()), kept.parent().and_then(Path::parent).map(Path::to_path_buf));
    let before = all_in(&alias_folder);

    for start in [None, Some(alias.clone()), Some(v.clone())] {
        let mut core = Core::default();
        core.start_on(start.clone(), docs);
        *core.vault.watch_mut() = None;
        assert_eq!(core.vault.root, Some(v.clone()), "{start:?}");
        assert_eq!(tabs(&core), [(note("A.md"), Mode::Live), (note("B.md"), Mode::Live)], "{start:?}");
        // one line for the note, with the snapshots of both, newest first
        let files = core.vault.snapshot_files();
        assert!(matches!(&files[..], [e] if e.dests == [b] && !e.legacy && e.dirs.len() == 2), "{start:?}: {files:?}");
        let snaps: Vec<(i64, String)> = core.vault.snapshots(b).iter().map(|s| (s.ts, read_snap(&s.path).unwrap())).collect();
        assert_eq!(snaps, [(200, "B under the other spelling".to_string()), (100, "B as it was".to_string())], "{start:?}");
        // left at once, as it was started last: nothing to save, the settings are as they were
        if start.is_none() {
            let saved = fs::read(data.join("settings.json")).unwrap();
            assert_eq!(core.shutdown(docs).0, Quit::Saved);
            assert_eq!(fs::read(data.join("settings.json")).unwrap(), saved);
        }
    }

    // worked in: a new snapshot goes to the vault's own folder, and the old ones of that
    // folder go when their days are over; what was kept under the other spelling stays
    let mut core = Core::default();
    core.start(docs);
    *core.vault.watch_mut() = None;
    crate::test_hooks::SNAP_SECOND.set(Some(100 + 400 * 86400));
    core.run(Command::SetText { rel: b.into(), text: "B now".into() }, docs);
    core.flush(docs);
    crate::test_hooks::SNAP_SECOND.set(None);
    let now: Vec<(PathBuf, String)> = core.vault.snapshots(b).iter().map(|s| (s.path.clone(), read_snap(&s.path).unwrap())).collect();
    assert_eq!(now.len(), 2, "{now:?}");
    assert!(now[0].1 == "B now" && now[0].0.parent() == kept.parent(), "{now:?}");
    assert_eq!(now[1], (under_alias.clone(), "B under the other spelling".to_string()));
    assert!(!kept.exists(), "the old one of its own folder went with its days");
    assert_eq!(all_in(&alias_folder), before, "the other history was changed");
    // restored from the other history, into the file
    let fx = core.run(Command::RestoreSnapshot { rel: b.into(), text: read_snap(&under_alias).unwrap() }, docs);
    assert!(!fx.iter().any(|e| matches!(e, Effect::Error { .. })), "{fx:?}");
    assert_eq!(read(&v, "B.md"), "B under the other spelling");
    core.run(Command::Open { rel: "Welcome.md".into(), new_tab: true }, docs);
    assert_eq!(core.shutdown(docs).0, Quit::Saved);
    // the settings: the tabs under the vault's own path are the new ones, those under the
    // other spelling are as they were, and the vault is the one open last
    let s = Store::at(&data).load().0;
    assert_eq!(s.vault, Some(v.clone()));
    assert_ne!(s.sessions[&v], own_tabs);
    assert!(s.sessions[&v].contains("Welcome.md"));
    assert_eq!(s.sessions[&alias], "0\nlive\tWelcome.md");
    assert_eq!(all_in(&alias_folder), before);
}

/// Where the tabs and the snapshots of a vault were only ever kept under another spelling
/// of its folder, they are the vault's: the tabs of a known spelling come back, its
/// snapshots are listed. A spelling the settings know nothing of any more is found first by
/// being used, since the folder of its snapshots is named by a number made of it: started
/// on that spelling, the vault is the known one, with those snapshots to restore from.
/// From then on they are found by every way of opening the vault (`vaults::bind`).
#[test]
fn what_was_kept_under_another_spelling_alone_is_found_by_that_spelling() {
    use crate::snapshots::read_snap;
    let dir = Dir::new("alias-only");
    let docs = &mut ();
    let (v, kept) = vault_with_a_history(&dir);
    let b = Path::new("B.md");
    let data = dir.0.join("data");
    let listed = |core: &Core| -> Vec<String> { core.vault.snapshots(b).iter().map(|s| read_snap(&s.path).unwrap()).collect() };

    // a spelling nothing names any more: only its use finds what it kept
    let unknown = v.join("Sub/../Sub/..");
    let under_unknown = kept_under(&unknown, "B.md", 300, "B under a spelling no one knows");
    let mut core = Core::default();
    core.start(docs);
    *core.vault.watch_mut() = None;
    assert_eq!(listed(&core), ["B as it was"]);
    drop(core);
    let mut core = Core::default();
    core.start_on(Some(unknown.clone()), docs);
    *core.vault.watch_mut() = None;
    assert_eq!((core.vault.root.clone(), core.vaults.clone()), (Some(v.clone()), vec![v.clone()]));
    assert_eq!(listed(&core), ["B under a spelling no one knows", "B as it was"]);
    let fx = core.run(Command::RestoreSnapshot { rel: b.into(), text: read_snap(&under_unknown).unwrap() }, docs);
    assert!(!fx.iter().any(|e| matches!(e, Effect::Error { .. })), "{fx:?}");
    assert_eq!(read(&v, "B.md"), "B under a spelling no one knows");
    assert!(under_unknown.exists() && kept.exists());
    drop(core);

    // a spelling the settings know, which alone has tabs: the vault's, and they stay there
    let alias = v.join("Sub/..");
    kept_under(&alias, "B.md", 200, "B under the other spelling");
    let mut s = Store::at(&data).load().0;
    s.vaults = vec![v.clone(), alias.clone()];
    s.sessions.remove(&v);
    s.sessions.insert(alias.clone(), "0\nlive\tA.md\nlive\tWelcome.md".into());
    Store::at(&data).save(&s).unwrap();
    let saved = fs::read(data.join("settings.json")).unwrap();
    let mut core = Core::default();
    core.start(docs);
    *core.vault.watch_mut() = None;
    assert_eq!(core.vault.root, Some(v.clone()));
    assert_eq!((tabs(&core), core.ws.active), (vec![(note("A.md"), Mode::Live), (note("Welcome.md"), Mode::Live)], 0));
    // (with what the spelling no one knows kept: found once, it is the vault's)
    assert_eq!(listed(&core), ["B under a spelling no one knows", "B under the other spelling", "B as it was"]);
    // (left at once: nothing to save, and the tabs under the spelling are as they were)
    assert_eq!(core.shutdown(docs).0, Quit::Saved);
    assert_eq!(fs::read(data.join("settings.json")).unwrap(), saved);
}

/// The snapshots of `rel` the file recovery lists, newest first: second, file and text.
fn listed(core: &Core, rel: &str) -> Vec<(i64, PathBuf, String)> {
    core.vault.snapshots(Path::new(rel)).into_iter().map(|s| (s.ts, s.path.clone(), crate::snapshots::read_snap(&s.path).unwrap())).collect()
}

/// What was found to be a vault's once stays found. A history kept under a spelling that
/// nothing names is the vault's from the moment the vault is opened by that spelling, and
/// that is written down with the snapshots (`vaults::bind`), not in the settings: the next
/// start finds it however the vault is asked for, also where the settings could not be
/// written, and a start that changes nothing still writes none. Two histories that each
/// hold a snapshot of the same second are both listed, each as the file it is, and each is
/// restored as its own text. Neither is changed by any of this.
#[test]
fn a_history_found_under_another_spelling_stays_found() {
    let dir = Dir::new("alias-stays");
    let docs = &mut ();
    let (v, kept) = vault_with_a_history(&dir);
    let alias = v.join("Sub/..");
    let other = kept_under(&alias, "B.md", 100, "the other B of that second");
    let alias_folder = other.parent().unwrap().parent().unwrap().to_path_buf();
    let before = all_in(&alias_folder);
    let data = dir.0.join("data");
    let saved = fs::read(data.join("settings.json")).unwrap();
    let own = vec![(100, kept.clone(), "B as it was".to_string())];
    let both = vec![own[0].clone(), (100, other.clone(), "the other B of that second".to_string())];
    let started = |on: Option<&Path>| {
        let mut core = Core::default();
        core.start_on(on.map(Path::to_path_buf), &mut ());
        *core.vault.watch_mut() = None;
        assert_eq!((core.vault.root.clone(), core.vaults.clone()), (Some(v.clone()), vec![v.clone()]), "{on:?}");
        core
    };

    // nothing names the spelling yet: the vault's own
    assert_eq!(listed(&started(None), "B.md"), own);
    assert_eq!(crate::vaults::bound(&alias), None);
    // asked for by it, while no save can write the settings: found, and written down
    block(&data);
    let mut core = started(Some(&alias));
    assert_eq!(listed(&core, "B.md"), both);
    assert_eq!(core.shutdown(docs).0, Quit::Saved, "nothing to save");
    drop(core);
    unblock(&data);
    assert_eq!(crate::vaults::bound(&alias), crate::vaults::real(&v));
    assert_eq!(crate::vaults::bound_to(&crate::vaults::real(&v).unwrap()), std::slice::from_ref(&alias));
    // every start from here on, however the vault is asked for
    for on in [None, Some(v.as_path()), Some(alias.as_path()), Some(v.join("Sub/../Sub/..").as_path())] {
        let mut core = started(on);
        assert_eq!(listed(&core, "B.md"), both, "{on:?}");
        // one line for the note in the picker, with the folders of both
        let files = core.vault.snapshot_files();
        assert!(matches!(&files[..], [e] if e.dests == [Path::new("B.md")] && e.dirs.len() == 2), "{on:?}: {files:?}");
        assert_eq!(core.shutdown(docs).0, Quit::Saved, "{on:?}");
        assert_eq!(fs::read(data.join("settings.json")).unwrap(), saved, "{on:?}: a start that changes nothing wrote the settings");
    }
    // each restores its own text
    let mut core = started(None);
    for (_, path, text) in both.iter().rev() {
        let fx = core.run(Command::RestoreSnapshot { rel: "B.md".into(), text: crate::snapshots::read_snap(path).unwrap() }, docs);
        assert!(!fx.iter().any(|e| matches!(e, Effect::Error { .. })), "{fx:?}");
        assert_eq!(read(&v, "B.md"), *text);
    }
    assert_eq!(all_in(&alias_folder), before, "the other history was changed");
    assert_eq!(fs::read_to_string(&kept).unwrap(), "B as it was");
}

/// Whose a path's data is, is written down once, and the first record stands: a second
/// program that takes the path for another folder at the same moment changes nothing, and
/// is told whose it is. A record that cannot be read, or that says another path, makes the
/// data no folder's: it is not shown as anyone's history, and is not written over. Where
/// the data folder takes no record, nothing is lost: the history is found while the vault is
/// asked for by that spelling, and written down the next time it can be.
#[test]
fn whose_a_spelling_s_history_is_is_written_down_once() {
    use crate::vaults::{bind, bound, bound_to, real};
    let dir = Dir::new("alias-record");
    let (v, kept) = vault_with_a_history(&dir);
    let folder = real(&v).unwrap();
    let elsewhere = real(&dir.0).unwrap();
    let alias = v.join("Sub/..");
    let records = dir.0.join("data/recovery");
    let record = |key: &Path| records.join(format!("{}.vault", crate::vaults::kept_name(key)));
    assert_eq!((bound(&alias), bound_to(&folder)), (None, vec![]));
    assert_eq!(bind(&alias, &folder), Some(folder.clone()));
    let written = fs::read(record(&alias)).unwrap();
    // (the second one, of another program that took the path for another folder)
    assert_eq!(bind(&alias, &elsewhere), Some(folder.clone()));
    assert_eq!((fs::read(record(&alias)).unwrap(), bound_to(&folder), bound_to(&elsewhere)), (written, vec![alias.clone()], vec![]));
    // a record that is cut off, and one that names another path under this path's name
    let (cut, other) = (v.join("Sub/../Sub/.."), v.join("Sub/../Sub/../Sub/.."));
    fs::write(record(&cut), b"/no end").unwrap();
    fs::copy(record(&alias), record(&other)).unwrap();
    for key in [&cut, &other] {
        let under = kept_under(key, "B.md", 300, "of no folder");
        assert_eq!(bound(key), Some(PathBuf::new()), "{}", key.display());
        assert_eq!(bind(key, &folder), Some(PathBuf::new()), "{}", key.display());
        let mut core = Core::default();
        core.start_on(Some((*key).clone()), &mut ());
        *core.vault.watch_mut() = None;
        assert_eq!(core.vault.root, Some(v.clone()));
        assert_eq!(listed(&core, "B.md").into_iter().map(|s| s.1).collect::<Vec<_>>(), std::slice::from_ref(&kept), "{}", key.display());
        assert_eq!(fs::read_to_string(&under).unwrap(), "of no folder");
    }
    assert_eq!(bound_to(&folder), std::slice::from_ref(&alias));

    // a data folder that takes no record
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let late = v.join("Sub/../Sub/../Sub/../Sub/..");
        let under = kept_under(&late, "B.md", 400, "found late");
        let mode = |m: u32| fs::set_permissions(&records, fs::Permissions::from_mode(m)).unwrap();
        let texts = |on: Option<&Path>| -> Vec<String> {
            let mut core = Core::default();
            core.start_on(on.map(Path::to_path_buf), &mut ());
            *core.vault.watch_mut() = None;
            listed(&core, "B.md").into_iter().map(|s| s.2).collect()
        };
        mode(0o555);
        if fs::write(records.join("probe"), "").is_err() {
            assert_eq!(texts(Some(&late)), ["found late", "B as it was"]);
            assert_eq!((bound(&late), texts(None)), (None, vec!["B as it was".to_string()]));
            assert_eq!(fs::read_to_string(&under).unwrap(), "found late");
        }
        mode(0o755);
        let _ = fs::remove_file(records.join("probe"));
        assert_eq!(texts(Some(&late)), ["found late", "B as it was"]);
        assert_eq!((bound(&late), texts(None)), (Some(folder.clone()), vec!["found late".to_string(), "B as it was".to_string()]));
    }
}

/// Two folders `One` and `Two`, each with `M.md` and `N.md` ("base"), and a link `Chosen`
/// that leads to `One`: the folders and the link.
#[cfg(unix)]
fn link_to_one_of_two(dir: &Dir) -> (PathBuf, PathBuf, PathBuf) {
    let (one, two, link) = (dir.0.join("One"), dir.0.join("Two"), dir.0.join("Chosen"));
    for folder in [&one, &two] {
        fs::create_dir(folder).unwrap();
        fs::write(folder.join("N.md"), "base").unwrap();
        fs::write(folder.join("M.md"), format!("M of {}", folder.file_name().unwrap().to_string_lossy())).unwrap();
    }
    std::os::unix::fs::symlink(&one, &link).unwrap();
    (one, two, link)
}

/// The link at `link` leads to `to` from now on.
#[cfg(unix)]
fn point(link: &Path, to: &Path) {
    fs::remove_file(link).unwrap();
    std::os::unix::fs::symlink(to, link).unwrap();
}

/// A vault is the folder it was opened in, not the path it was asked for by. Opened through
/// a link, it is shown and kept under that path, and read and written in the folder the
/// link led to then (`Vault::folder`): when the link is pointed at another folder while the
/// vault is open, every edit still goes into the first folder, also one whose file in the
/// other folder holds the very text this one held (nothing tells the two apart but the
/// folder), what is read again is read there, and a draft is put there. The other folder
/// is another vault: asked for by the link afterwards, it gets none of the first one's
/// tabs, bookmarks or snapshots, and the first one, asked for by its own path, has them all.
#[cfg(unix)]
#[test]
fn a_vault_opened_through_a_link_stays_in_the_folder_it_was_opened_in() {
    use crate::vaults::real;
    let dir = Dir::new("link-retarget");
    let docs = &mut ();
    let (one, two, link) = link_to_one_of_two(&dir);
    let n = Path::new("N.md");
    let errors = |fx: &[Effect]| fx.iter().filter(|e| matches!(e, Effect::Error { .. })).count();
    let mut core = Core::default();
    core.start_on(Some(link.clone()), docs);
    *core.vault.watch_mut() = None;
    assert_eq!((core.vault.root.clone(), core.vault.folder().map(Path::to_path_buf), core.vaults.clone()), (Some(link.clone()), real(&one), vec![link.clone()]));
    core.run(Command::Open { rel: n.into(), new_tab: false }, docs);
    core.run(Command::Open { rel: "M.md".into(), new_tab: true }, docs);
    core.run(Command::ToggleBookmark(None), docs);
    crate::test_hooks::SNAP_SECOND.set(Some(100));
    let kept = core.vault.snap_new(n, b"N of One, earlier").unwrap();
    crate::test_hooks::SNAP_SECOND.set(None);
    core.run(Command::SetText { rel: n.into(), text: "typed in One".into() }, docs);

    point(&link, &two);
    let fx = core.flush(docs);
    assert_eq!(errors(&fx), 0, "{fx:?}");
    assert_eq!((read(&one, "N.md"), read(&two, "N.md")), ("typed in One".to_string(), "base".to_string()));
    assert!(core.is_open(&one) && !core.is_open(&two) && !core.is_open(&link), "the folder the link leads to now is not the open vault");
    // read again, and what another program wrote: of the folder, not of where the link leads
    fs::write(one.join("M.md"), "M of One, changed").unwrap();
    core.reread(docs);
    assert_eq!(core.vault.note(Path::new("M.md")).unwrap().text, "M of One, changed");
    // an edit no save can write (a conflict) is kept in a draft next to its file, in the folder
    core.run(Command::SetText { rel: n.into(), text: "typed again".into() }, docs);
    fs::write(one.join("N.md"), "theirs").unwrap();
    core.flush(docs);
    assert_eq!(core.vault.conflicts(), [n]);
    let (quit, fx) = core.shutdown(docs);
    assert_eq!(quit, Quit::Saved, "{fx:?}");
    assert_eq!(read(&one, "N (unsaved draft).md"), "typed again");
    assert_eq!((names(&two), read(&two, "N.md"), read(&two, "M.md")), (vec!["M.md".to_string(), "N.md".to_string()], "base".to_string(), "M of Two".to_string()));
    assert_eq!(crate::vaults::bound(&link), real(&one));
    drop(core);

    // the next start, on what the settings name as open last: the link, which is Two by now
    for on in [None, Some(link.clone()), Some(two.clone())] {
        let mut core = Core::default();
        core.start_on(on.clone(), docs);
        *core.vault.watch_mut() = None;
        assert_eq!((core.vault.root.clone(), core.vault.folder().map(Path::to_path_buf)), (real(&two), real(&two)), "{on:?}");
        assert_eq!(tabs(&core), [(note("M.md"), Mode::Live)], "{on:?}: the tabs of One");
        // (nothing of One's history, at the first start none at all; what is kept of Two
        // from here on is kept apart from it)
        let of_one = |core: &Core| core.vault.recovery_dirs().iter().any(|d| kept.starts_with(d)) || listed(core, "N.md").iter().any(|s| s.2.contains("One"));
        assert!(!of_one(&core) && core.vault.aliases().is_empty() && (on.is_some() || core.vault.snapshot_files().is_empty()), "{on:?}: the history of One");
        assert!(!core.bookmarked(Path::new("M.md")), "{on:?}");
        core.run(Command::SetText { rel: n.into(), text: "typed in Two".into() }, docs);
        assert_eq!(core.shutdown(docs).0, Quit::Saved, "{on:?}");
        assert_eq!((read(&one, "N.md"), read(&two, "N.md")), ("theirs".to_string(), "typed in Two".to_string()), "{on:?}");
        assert!(!of_one(&core) && listed(&core, "N.md").len() == 1, "{on:?}: kept with the history of One");
    }

    // One, asked for by its own path: what was kept under the link is its own
    let mut core = Core::default();
    core.start_on(Some(one.clone()), docs);
    *core.vault.watch_mut() = None;
    assert_eq!((core.vault.root.clone(), core.vault.aliases().to_vec()), (Some(one.clone()), vec![link.clone()]));
    assert_eq!(tabs(&core), [(note("N.md"), Mode::Live), (note("M.md"), Mode::Live)]);
    // (the save of the first edit kept a snapshot there, and the one whose days were over went)
    let snaps = listed(&core, "N.md");
    assert!(matches!(&snaps[..], [(_, at, text)] if at.parent() == kept.parent() && text == "typed in One"), "{snaps:?}");
}

/// The same for a vault a version before this one knew by a link: its tabs, its bookmark
/// and its snapshots are kept under the link's path, and nothing is written down about
/// whose they are. The first start finds the vault as it was left, and saves nothing
/// (whose that history is, is written down with the snapshots, not in the settings). When
/// the link is pointed elsewhere afterwards, while the vault is open or not, the history
/// stays with the folder it was made in.
#[cfg(unix)]
#[test]
fn the_history_of_a_vault_known_by_a_link_stays_with_its_folder() {
    use crate::vaults::real;
    let dir = Dir::new("link-known");
    let docs = &mut ();
    let (one, two, link) = link_to_one_of_two(&dir);
    let n = Path::new("N.md");
    let data = dir.0.join("data");
    let mut s = Settings::default();
    (s.vaults, s.vault) = (vec![link.clone()], Some(link.clone()));
    s.sessions.insert(link.clone(), "0\nlive\tN.md\nlive\tM.md".into());
    s.bookmarks = vec![(link.clone(), n.to_path_buf())];
    Store::at(&data).save(&s).unwrap();
    let kept = kept_under(&link, "N.md", 100, "N of One, earlier");
    let saved = fs::read(data.join("settings.json")).unwrap();
    let archive = kept.parent().unwrap().to_path_buf();
    let is_one = |core: &Core, snapshot: &str, why: &str| {
        assert_eq!((core.vault.root.clone(), core.vault.folder().map(Path::to_path_buf)), (Some(link.clone()), real(&one)), "{why}");
        assert_eq!((tabs(core), core.ws.active), (vec![(note("N.md"), Mode::Live), (note("M.md"), Mode::Live)], 0), "{why}");
        assert!(core.bookmarked(n), "{why}");
        let snaps = listed(core, "N.md");
        assert!(matches!(&snaps[..], [(_, at, text)] if at.parent() == Some(&archive) && text == snapshot), "{why}: {snaps:?}");
    };

    // found as it was left, with nothing to save: twice
    for round in 0..2 {
        let mut core = Core::default();
        core.start(docs);
        *core.vault.watch_mut() = None;
        is_one(&core, "N of One, earlier", &format!("start {round}"));
        assert_eq!(core.vaults, std::slice::from_ref(&link));
        assert_eq!(core.shutdown(docs).0, Quit::Saved);
        assert_eq!(fs::read(data.join("settings.json")).unwrap(), saved, "start {round} wrote the settings");
        assert_eq!(crate::vaults::bound(&link), real(&one));
    }
    // edited while the link is pointed at Two, whose N.md holds what this one held
    let mut core = Core::default();
    core.start(docs);
    *core.vault.watch_mut() = None;
    core.run(Command::SetText { rel: n.into(), text: "typed in One".into() }, docs);
    point(&link, &two);
    assert_eq!(core.shutdown(docs).0, Quit::Saved);
    assert_eq!((read(&one, "N.md"), read(&two, "N.md")), ("typed in One".to_string(), "base".to_string()));
    drop(core);

    // the link is Two now: a vault with no history, under a path of its own
    let mut core = Core::default();
    core.start(docs);
    *core.vault.watch_mut() = None;
    assert_eq!((core.vault.root.clone(), core.vault.folder().map(Path::to_path_buf)), (real(&two), real(&two)));
    assert_eq!(tabs(&core), [(note("M.md"), Mode::Live)]);
    assert!(!core.bookmarked(n) && core.vault.snapshots(n).is_empty() && core.vault.snapshot_files().is_empty());
    assert_eq!(core.shutdown(docs).0, Quit::Saved);
    drop(core);
    // pointed back, the link is One again, as it was left
    point(&link, &one);
    let mut core = Core::default();
    core.start_on(Some(link.clone()), docs);
    *core.vault.watch_mut() = None;
    // (the save of that edit kept a snapshot, and the one whose days were over went)
    is_one(&core, "typed in One", "pointed back");
    assert_eq!(read(&one, "N.md"), "typed in One");
}

/// A path whose history is another folder's is not that folder any more: where a link
/// stood, a folder of its own stands now. The vault in it goes by that path (it has no
/// other), and keeps its snapshots, its bookmarks and its tabs apart from what was kept
/// under the path before; the folder the link led to has all of that still, asked for by
/// its own path: also its tabs, which the vault in its place did not save over.
#[cfg(unix)]
#[test]
fn a_folder_in_the_place_of_a_link_gets_nothing_of_the_folder_the_link_led_to() {
    use crate::vaults::real;
    let dir = Dir::new("link-replaced");
    let docs = &mut ();
    let (one, _, link) = link_to_one_of_two(&dir);
    let n = Path::new("N.md");
    let mut core = Core::default();
    core.start_on(Some(link.clone()), docs);
    *core.vault.watch_mut() = None;
    core.run(Command::Open { rel: n.into(), new_tab: false }, docs);
    core.run(Command::Open { rel: "M.md".into(), new_tab: true }, docs);
    core.run(Command::ToggleBookmark(None), docs);
    crate::test_hooks::SNAP_SECOND.set(Some(100));
    let kept = core.vault.snap_new(n, b"N of One, earlier").unwrap();
    assert_eq!(core.shutdown(docs).0, Quit::Saved);
    drop(core);
    fs::remove_file(&link).unwrap();
    fs::create_dir(&link).unwrap();
    fs::write(link.join("N.md"), "another N").unwrap();
    fs::write(link.join("M.md"), "another M").unwrap();

    let mut core = Core::default();
    core.start(docs);
    *core.vault.watch_mut() = None;
    assert_eq!((core.vault.root.clone(), core.vault.folder().map(Path::to_path_buf), core.vault.foreign()), (Some(link.clone()), real(&link), true));
    assert_eq!(tabs(&core), [(note("M.md"), Mode::Live)], "the tabs of One");
    assert!(core.vault.snapshots(n).is_empty() && core.vault.snapshot_files().is_empty());
    let own = core.vault.snap_new(n, b"another N, earlier").unwrap();
    crate::test_hooks::SNAP_SECOND.set(None);
    assert_ne!(own.parent().unwrap().parent(), kept.parent().unwrap().parent());
    assert_eq!(listed(&core, "N.md"), [(100, own.clone(), "another N, earlier".to_string())]);
    // the bookmark of One is not this folder's; its own is kept apart from it
    assert!(core.marks().is_empty() && !core.bookmarked(Path::new("M.md")), "the bookmark of One");
    core.run(Command::ToggleBookmark(Some(n.into())), docs);
    assert_eq!(core.marks(), [n]);
    core.run(Command::Open { rel: n.into(), new_tab: true }, docs);
    core.run(Command::SetMode(Mode::Source), docs);
    assert_eq!(core.shutdown(docs).0, Quit::Saved);
    drop(core);
    let mut core = Core::default();
    core.start(docs);
    *core.vault.watch_mut() = None;
    assert_eq!((core.vault.foreign(), core.marks()), (true, vec![n.to_path_buf()]), "its own bookmark after a start");
    assert_eq!((tabs(&core), core.ws.active), (vec![(note("M.md"), Mode::Live), (note("N.md"), Mode::Source)], 1), "its own tabs after a start");
    // (a start that changes nothing has nothing to save, here as in any vault)
    let saved = fs::read(dir.0.join("data/settings.json")).unwrap();
    assert_eq!(core.shutdown(docs).0, Quit::Saved);
    assert_eq!(fs::read(dir.0.join("data/settings.json")).unwrap(), saved, "a start in the folder wrote the settings");
    drop(core);

    let mut core = Core::default();
    core.start_on(Some(one.clone()), docs);
    *core.vault.watch_mut() = None;
    assert_eq!(core.marks(), [Path::new("M.md")], "its bookmark, and none of the folder's in the link's place");
    assert_eq!(listed(&core, "N.md"), [(100, kept.clone(), "N of One, earlier".to_string())]);
    assert_eq!((tabs(&core), core.ws.active), (vec![(note("N.md"), Mode::Live), (note("M.md"), Mode::Live)], 1), "its two tabs, as it left them");
    assert_eq!((read(&one, "N.md"), read(&link, "N.md")), ("base".to_string(), "another N".to_string()));
}

/// The folder a link led to and the folder that stands in the link's place are two vaults
/// under one path, and what is written down of each is its own: the recent files, the
/// links made in them, the tabs. The first one's are as they always were (under the path,
/// by the name); the second one's say that they mean the folder at the path itself
/// (`vaults::own_key`, `own=1`). Both have a note `N.md`: followed from a third vault,
/// from either of the two and in a new run that reads the settings anew, each recent file
/// and each link opens the note of its own folder, and each folder comes back with its
/// own tabs. The user who asks for the path itself gets the folder that stands there.
#[cfg(unix)]
#[test]
fn a_folder_in_the_place_of_a_link_and_the_folder_the_link_led_to_are_told_apart() {
    use crate::vaults::{Link, LinkVault, own_key, real};
    let dir = Dir::new("link-replaced-both");
    let docs = &mut ();
    let (one, _, link) = link_to_one_of_two(&dir);
    let (m, n, p) = (Path::new("M.md"), Path::new("N.md"), Path::new("P.md"));
    let third = dir.0.join("Third");
    fs::create_dir(&third).unwrap();
    fs::write(third.join("T.md"), "T of Third").unwrap();
    let shown = |core: &Core| {
        let rel = core.ws.current();
        let text = rel.as_ref().and_then(|r| core.vault.note(r)).map(|note| note.text.clone());
        (core.vault.folder().map(Path::to_path_buf), rel, text)
    };
    let n_of = |folder: &Path, text: &str| (real(folder), Some(n.to_path_buf()), Some(text.to_string()));
    let follow_recent = |core: &mut Core, path: &Path| {
        let (folder, rel) = core.recent_place(path).expect("no vault for the recent file");
        assert!(core.is_open(&folder) || core.switch_vault(folder, &mut ()).0);
        *core.vault.watch_mut() = None;
        core.run(Command::Open { rel, new_tab: false }, &mut ());
    };
    let follow_link = |core: &mut Core, uri: &str| {
        let link = Link::parse(uri).unwrap();
        let (LinkVault::Dir(folder), _) = core.link_vault(&link, None) else { panic!("{uri} names no vault that is there") };
        assert!(core.is_open(&folder) || core.switch_vault(folder, &mut ()).0);
        *core.vault.watch_mut() = None;
        let rel = core.vault.find_exact(&link.params["exact"], &mut ()).0.expect("the file the link names");
        core.run(Command::Open { rel, new_tab: false }, &mut ());
    };
    let started = |on: Option<&Path>| {
        let mut core = Core::default();
        core.start_on(on.map(Path::to_path_buf), &mut ());
        *core.vault.watch_mut() = None;
        core
    };

    // the vault of One, through the link: two tabs, N shown
    let mut core = started(Some(&link));
    core.run(Command::Open { rel: m.into(), new_tab: false }, docs);
    core.run(Command::Open { rel: n.into(), new_tab: true }, docs);
    let (old_recent, old_uri) = (core.ws.recent[0].clone(), core.uri_for(n));
    assert_eq!((old_recent.clone(), old_uri.as_str()), (link.join(n), "notesvault://open?vault=Chosen&file=N&exact=N.md"));
    let tabs_of_one = (vec![(note("M.md"), Mode::Live), (note("N.md"), Mode::Live)], 1);
    assert_eq!((tabs(&core), core.ws.active), tabs_of_one);
    assert_eq!(core.shutdown(docs).0, Quit::Saved);
    drop(core);

    // a folder of its own in the link's place, with a note of the same name
    fs::remove_file(&link).unwrap();
    fs::create_dir(&link).unwrap();
    fs::write(link.join(n), "N of the folder").unwrap();
    fs::write(link.join(p), "P of the folder").unwrap();
    let mut core = started(None);
    assert_eq!((core.vault.root.clone(), core.vault.folder().map(Path::to_path_buf), core.vault.foreign()), (Some(link.clone()), Some(link.clone()), true));
    assert_eq!(tabs(&core), [(note("N.md"), Mode::Live)], "the tabs of One in the folder");
    // (the recent files of One are listed still, and are One's)
    assert_eq!((core.ws.recent.clone(), core.recent_place(&old_recent)), (vec![old_recent.clone(), link.join(m)], Some((real(&one).unwrap(), n.to_path_buf()))));
    core.run(Command::Open { rel: p.into(), new_tab: true }, docs);
    core.run(Command::Open { rel: n.into(), new_tab: false }, docs);
    core.run(Command::SetMode(Mode::Source), docs);
    let (new_recent, new_uri) = (core.ws.recent[0].clone(), core.uri_for(n));
    assert_eq!((new_recent.clone(), new_uri.as_str()), (own_key(&link).join(n), "notesvault://open?vault=Chosen&file=N&exact=N.md&own=1"));
    assert_eq!(core.ws.recent, [new_recent.clone(), own_key(&link).join(p), old_recent.clone(), link.join(m)], "both notes N are recent files");
    let tabs_of_folder = (vec![(note("N.md"), Mode::Source), (note("P.md"), Mode::Live)], 0);
    assert_eq!((tabs(&core), core.ws.active), tabs_of_folder);
    // while the folder is open: its own stay here, One's lead to One
    for by_link in [false, true] {
        core.run(Command::Open { rel: p.into(), new_tab: true }, docs);
        if by_link { follow_link(&mut core, &new_uri) } else { follow_recent(&mut core, &new_recent) }
        assert_eq!((core.vault.foreign(), shown(&core)), (true, n_of(&link, "N of the folder")), "by link: {by_link}");
    }
    assert_eq!((tabs(&core), core.ws.active), tabs_of_folder);
    assert_eq!(core.shutdown(docs).0, Quit::Saved);
    drop(core);

    // the settings hold both: the tabs under the path and under the folder's own, the two
    // recent files, and nothing of the one where the other is
    let (held, _) = Store::at(dir.0.join("data")).load();
    assert_eq!(held.sessions.get(&link).map(String::as_str), Some("1\nlive\tM.md\nlive\tN.md"));
    assert!(held.sessions.get(&own_key(&link)).is_some_and(|tabs| tabs.contains("P.md")), "{:?}", held.sessions);
    assert!(held.recent.contains(&old_recent) && held.recent.contains(&new_recent), "{:?}", held.recent);

    // in a new run each, from a third vault, from the folder and from One: every recent
    // file and every link opens the note of its own folder, in either order
    let folder_n = n_of(&link, "N of the folder");
    let one_n = n_of(&one, "base");
    for from in [&third, &link, &one] {
        for by_link in [false, true] {
            for old_first in [false, true] {
                let why = format!("from {from:?}, by link: {by_link}, One first: {old_first}");
                let mut core = started(Some(from));
                assert_eq!(core.vault.folder().map(Path::to_path_buf), real(from), "{why}");
                for old in [old_first, !old_first, old_first] {
                    match (old, by_link) {
                        (true, true) => follow_link(&mut core, &old_uri),
                        (true, false) => follow_recent(&mut core, &old_recent),
                        (false, true) => follow_link(&mut core, &new_uri),
                        (false, false) => follow_recent(&mut core, &new_recent),
                    }
                    assert_eq!(shown(&core), if old { one_n.clone() } else { folder_n.clone() }, "{why}, of One: {old}");
                    // (and the link each makes now is the one it made before)
                    assert_eq!(core.uri_for(n), if old { "notesvault://open?vault=One&file=N&exact=N.md" } else { new_uri.as_str() }, "{why}");
                }
                drop(core); // (closed without a save: the next one starts as this one did)
            }
        }
    }

    // each comes back with its own tabs, also after the other was open and saved since
    for round in 0..2 {
        let mut core = started(Some(&link));
        assert_eq!((core.vault.foreign(), tabs(&core), core.ws.active), (true, tabs_of_folder.0.clone(), tabs_of_folder.1), "round {round}");
        assert!(core.switch_vault(third.clone(), docs).0);
        assert!(core.switch_vault(one.clone(), docs).0);
        *core.vault.watch_mut() = None;
        assert_eq!((core.vault.root.clone(), tabs(&core), core.ws.active), (Some(one.clone()), tabs_of_one.0.clone(), tabs_of_one.1), "round {round}");
        assert!(core.switch_vault(link.clone(), docs).0);
        *core.vault.watch_mut() = None;
        assert_eq!((core.vault.foreign(), tabs(&core), core.ws.active), (true, tabs_of_folder.0.clone(), tabs_of_folder.1), "round {round}");
        assert_eq!(core.shutdown(docs).0, Quit::Saved);
        drop(core);
        let mut core = started(Some(&one));
        assert_eq!((tabs(&core), core.ws.active), (tabs_of_one.0.clone(), tabs_of_one.1), "round {round}");
        assert_eq!(core.shutdown(docs).0, Quit::Saved);
    }
    assert_eq!((read(&one, "N.md"), read(&link, "N.md")), ("base".to_string(), "N of the folder".to_string()));

    // the folder is gone from the path again, a link in its place: what was written down
    // of the folder names nothing that is there, and One's is One's still
    fs::rename(&link, dir.0.join("Moved")).unwrap();
    std::os::unix::fs::symlink(&third, &link).unwrap();
    let mut core = started(Some(&third));
    assert_eq!(core.link_vault(&Link::parse(&new_uri).unwrap(), None).0, LinkVault::Missing("Chosen".into()));
    assert!(!core.recent_file(&new_recent).exists() && !core.ws.recent.contains(&new_recent));
    follow_link(&mut core, &old_uri);
    assert_eq!(shown(&core), one_n);
}

/// The settings are kept for a folder in the place of a link as for any vault: what they
/// hold that this version does not know stays, the tabs of the folder the link led to stay
/// as they are, and where the settings cannot be written the quit is held and the file is
/// as it was, until a save gets through and writes the folder's own tabs beside them.
#[cfg(unix)]
#[test]
fn the_settings_of_a_folder_in_the_place_of_a_link_are_saved_as_any_vault_s() {
    use crate::vaults::own_key;
    let dir = Dir::new("link-replaced-settings");
    let docs = &mut ();
    let (_, _, link) = link_to_one_of_two(&dir);
    let file = dir.0.join("data/settings.json");
    let mut core = Core::default();
    core.start_on(Some(link.clone()), docs);
    *core.vault.watch_mut() = None;
    core.run(Command::Open { rel: "N.md".into(), new_tab: true }, docs);
    assert_eq!(core.shutdown(docs).0, Quit::Saved);
    drop(core);
    // (a key of a later version, and one inside what this version reads)
    let mut held: serde_json::Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
    held["later"] = serde_json::json!({"left": 3});
    fs::write(&file, held.to_string()).unwrap();
    let of_one = held["sessions"][crate::paths::path_text(&link)].clone();
    assert!(of_one.as_str().is_some_and(|tabs| tabs.contains("N.md")), "{held}");
    fs::remove_file(&link).unwrap();
    fs::create_dir(&link).unwrap();
    fs::write(link.join("N.md"), "N of the folder").unwrap();
    fs::write(link.join("P.md"), "P of the folder").unwrap();

    let mut core = Core::default();
    core.start(docs);
    *core.vault.watch_mut() = None;
    assert!(core.vault.foreign());
    core.run(Command::Open { rel: "P.md".into(), new_tab: true }, docs);
    let before = fs::read(&file).unwrap();
    block(&dir.0.join("data"));
    let (quit, fx) = core.shutdown(docs);
    assert_eq!((quit, told(&fx)), (Quit::Settings, 1), "{fx:?}");
    assert_eq!(fs::read(&file).unwrap(), before, "settings that could not be written");
    unblock(&dir.0.join("data"));
    assert_eq!(core.shutdown(docs).0, Quit::Saved);
    let now: serde_json::Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!((&now["later"], &now["sessions"][crate::paths::path_text(&link)]), (&serde_json::json!({"left": 3}), &of_one), "{now}");
    assert!(now["sessions"][crate::paths::path_text(&own_key(&link))].as_str().is_some_and(|tabs| tabs.contains("P.md")), "{now}");
    assert_eq!(now["sessions"].as_object().map(|all| all.len()), Some(2), "{now}");
}

/// What the app wrote down of a vault opened through a link names the folder the vault was
/// in, wherever the link leads afterwards: a recent file, a link it made (in the form it
/// always had), its bookmarks. Followed while another vault is open, also the folder the
/// link leads to by now, and in a new run, each opens that folder and its file, never the
/// file of that name in the other folder. The user who asks for the link itself gets the
/// folder it leads to now, as ever, with none of the first one's bookmarks.
#[cfg(unix)]
#[test]
fn what_was_written_down_under_a_link_is_of_the_folder_it_was_opened_in() {
    use crate::vaults::{Link, LinkVault, real};
    let dir = Dir::new("link-identity");
    let docs = &mut ();
    let (one, two, link) = link_to_one_of_two(&dir);
    let (m, n) = (Path::new("M.md"), Path::new("N.md"));
    let third = dir.0.join("Third");
    fs::create_dir(&third).unwrap();
    fs::write(third.join("T.md"), "T of Third").unwrap();
    let shown = |core: &Core| {
        let rel = core.ws.current();
        let text = rel.as_ref().and_then(|r| core.vault.note(r)).map(|note| note.text.clone());
        (core.vault.folder().map(Path::to_path_buf), rel, text)
    };
    let in_one = |rel: &Path, text: &str| (real(&one), Some(rel.to_path_buf()), Some(text.to_string()));
    // a recent file and a link, followed as a frontend follows them
    let follow_recent = |core: &mut Core, path: &Path| {
        let (folder, rel) = core.recent_place(path).expect("no vault for the recent file");
        assert!(core.is_open(&folder) || core.switch_vault(folder, &mut ()).0);
        *core.vault.watch_mut() = None;
        core.run(Command::Open { rel, new_tab: false }, &mut ());
    };
    let follow_link = |core: &mut Core, uri: &str| {
        let link = Link::parse(uri).unwrap();
        let (LinkVault::Dir(folder), _) = core.link_vault(&link, None) else { panic!("{uri} names no vault that is there") };
        assert!(core.is_open(&folder) || core.switch_vault(folder, &mut ()).0);
        *core.vault.watch_mut() = None;
        let rel = core.vault.find_exact(&link.params["exact"], &mut ()).0.expect("the file the link names");
        core.run(Command::Open { rel, new_tab: false }, &mut ());
    };

    let mut core = Core::default();
    core.start_on(Some(link.clone()), docs);
    *core.vault.watch_mut() = None;
    core.run(Command::Open { rel: n.into(), new_tab: false }, docs);
    core.run(Command::Open { rel: m.into(), new_tab: true }, docs);
    core.run(Command::ToggleBookmark(None), docs);
    let (recent, uri) = (core.ws.recent[0].clone(), core.uri_for(m));
    // (as they were always written: under the path the vault is kept by, and by its name)
    assert_eq!((recent.clone(), uri.as_str()), (link.join(m), "notesvault://open?vault=Chosen&file=M&exact=M.md"));
    assert_eq!(core.marks(), [m]);
    // (where another known vault has its name, the link names it by its whole path, as ever)
    let namesake = dir.0.join("Other/Chosen");
    fs::create_dir_all(&namesake).unwrap();
    core.vaults.push(namesake.clone());
    let whole = core.uri_for(m);
    assert_eq!(whole, format!("notesvault://open?vault={}&file=M&exact=M.md", crate::paths::pct_encode(&crate::paths::path_text(&link))));
    let dir_of = |core: &Core, uri: &str| core.link_vault(&Link::parse(uri).unwrap(), None).0;
    assert_eq!(dir_of(&core, &uri), LinkVault::Ask(vec![link.clone(), namesake.clone()]), "which of the two is asked");

    point(&link, &two);
    assert_eq!((dir_of(&core, &whole), core.link_vault(&Link::parse(&uri).unwrap(), Some(link.clone())).0), (LinkVault::Dir(real(&one).unwrap()), LinkVault::Dir(real(&one).unwrap())));
    assert_eq!(core.link_vault(&Link::parse(&uri).unwrap(), Some(namesake.clone())).0, LinkVault::Dir(namesake.clone()));
    core.vaults.retain(|v| *v != namesake);
    // while the vault is open still, from another tab of it
    for by_link in [false, true] {
        core.run(Command::Open { rel: n.into(), new_tab: false }, docs);
        assert_eq!(shown(&core), in_one(n, "base"));
        if by_link { follow_link(&mut core, &uri) } else { follow_recent(&mut core, &recent) }
        assert_eq!((core.vault.root.clone(), shown(&core)), (Some(link.clone()), in_one(m, "M of One")), "by link: {by_link}");
    }
    // from another vault, and from the folder the link leads to now (asked for by the link)
    for (from, there) in [(&third, "T.md"), (&link, "M.md")] {
        for by_link in [false, true] {
            assert!(core.switch_vault(from.clone(), docs).0);
            *core.vault.watch_mut() = None;
            core.run(Command::Open { rel: there.into(), new_tab: false }, docs);
            let elsewhere = shown(&core);
            assert_eq!(elsewhere.0, real(from), "{from:?}");
            assert!(elsewhere.2.as_deref().is_some_and(|text| text == "T of Third" || text == "M of Two"), "{elsewhere:?}");
            assert!(core.marks().is_empty() && !core.bookmarked(m), "{from:?}: a bookmark of One");
            if by_link { follow_link(&mut core, &uri) } else { follow_recent(&mut core, &recent) }
            assert_eq!(shown(&core), in_one(m, "M of One"), "from {from:?}, by link: {by_link}");
            assert_eq!((core.marks(), core.bookmarked(m)), (vec![m.to_path_buf()], true), "from {from:?}");
        }
    }
    // One is open under its own path now: its file is in the recent files once
    assert_eq!(core.vault.root, Some(one.clone()));
    assert_eq!(core.ws.recent.iter().filter(|r| r.ends_with("M.md") && core.recent_file(r) == one.join(m)).collect::<Vec<_>>(), [&one.join(m)]);
    assert_eq!(core.shutdown(docs).0, Quit::Saved);
    drop(core);

    // a new run, in the folder the link leads to now
    for by_link in [false, true] {
        let mut core = Core::default();
        core.start_on(Some(link.clone()), docs);
        *core.vault.watch_mut() = None;
        core.run(Command::Open { rel: m.into(), new_tab: false }, docs);
        assert_eq!(shown(&core), (real(&two), Some(m.to_path_buf()), Some("M of Two".to_string())));
        assert!(core.marks().is_empty() && !core.bookmarked(m), "a bookmark of One in Two");
        if by_link { follow_link(&mut core, &uri) } else { follow_recent(&mut core, &recent) }
        assert_eq!(shown(&core), in_one(m, "M of One"), "after a start, by link: {by_link}");
        assert_eq!((core.marks(), core.bookmarked(m)), (vec![m.to_path_buf()], true));
        assert_eq!(core.shutdown(docs).0, Quit::Saved);
    }
    assert_eq!((read(&one, "M.md"), read(&two, "M.md")), ("M of One".to_string(), "M of Two".to_string()));
}

/// The bookmarks a vault got under a link it was opened through are its own when it is
/// open under another path: shown once each, also one that is kept under both paths; a
/// file that is renamed keeps its one bookmark, which is taken away as one and set again
/// under the vault's own path. The settings hold no second bookmark of a file afterwards.
#[cfg(unix)]
#[test]
fn the_bookmarks_kept_under_a_link_are_the_vault_s_under_its_own_path() {
    let dir = Dir::new("link-marks");
    let docs = &mut ();
    let (one, two, link) = link_to_one_of_two(&dir);
    let (m, n, p) = (Path::new("M.md"), Path::new("N.md"), Path::new("P.md"));
    let mut core = Core::default();
    core.start_on(Some(link.clone()), docs);
    *core.vault.watch_mut() = None;
    core.run(Command::ToggleBookmark(Some(m.into())), docs);
    core.run(Command::ToggleBookmark(Some(n.into())), docs);
    assert_eq!(core.ws.bookmarks, [(link.clone(), m.to_path_buf()), (link.clone(), n.to_path_buf())]);
    assert_eq!(core.shutdown(docs).0, Quit::Saved);
    drop(core);
    point(&link, &two);

    let of = |core: &Core, rel: &Path| core.ws.bookmarks.iter().filter(|(_, r)| r == rel).map(|(key, _)| key.clone()).collect::<Vec<_>>();
    let mut core = Core::default();
    core.start_on(Some(one.clone()), docs);
    *core.vault.watch_mut() = None;
    assert_eq!((core.vault.root.clone(), core.marks()), (Some(one.clone()), vec![m.to_path_buf(), n.to_path_buf()]));
    // one that an earlier run set again under the vault's own path, not seeing the first
    core.ws.bookmarks.push((one.clone(), n.to_path_buf()));
    assert_eq!(core.marks(), [m, n]);
    // renamed: one bookmark of the new name, none of the old one
    core.run(Command::Rename { rel: m.into(), name: "P".into() }, docs);
    assert_eq!((core.marks(), core.bookmarked(p), core.bookmarked(m)), (vec![p.to_path_buf(), n.to_path_buf()], true, false));
    assert_eq!((of(&core, p), of(&core, m), of(&core, n)), (vec![link.clone()], vec![], vec![link.clone()]), "{:?}", core.ws.bookmarks);
    // taken away: under every path; set again: under the vault's own
    for rel in [p, n] {
        core.run(Command::ToggleBookmark(Some(rel.into())), docs);
        assert!(!core.bookmarked(rel) && of(&core, rel).is_empty(), "{rel:?}: {:?}", core.ws.bookmarks);
        core.run(Command::ToggleBookmark(Some(rel.into())), docs);
        assert_eq!((core.bookmarked(rel), of(&core, rel)), (true, vec![one.clone()]), "{rel:?}");
    }
    assert_eq!(core.marks(), [p, n]);
    assert_eq!(core.shutdown(docs).0, Quit::Saved);
    drop(core);

    // the next run: as they were left; and Two, asked for by the link, has none of them
    let mut core = Core::default();
    core.start(docs);
    *core.vault.watch_mut() = None;
    assert_eq!((core.vault.root.clone(), core.marks()), (Some(one.clone()), vec![p.to_path_buf(), n.to_path_buf()]));
    assert!(core.switch_vault(link.clone(), docs).0);
    *core.vault.watch_mut() = None;
    assert_eq!(core.vault.folder().map(Path::to_path_buf), crate::vaults::real(&two));
    assert!(core.marks().is_empty() && !core.bookmarked(n) && !core.bookmarked(m));
    core.run(Command::ToggleBookmark(Some(n.into())), docs);
    assert_eq!((core.marks(), of(&core, n).len()), (vec![n.to_path_buf()], 2), "Two has its own, One keeps its one");
    assert!(core.switch_vault(one.clone(), docs).0);
    *core.vault.watch_mut() = None;
    assert_eq!(core.marks(), [p, n]);
}

/// A recent file names its vault by the innermost known one its path is under, as ever:
/// a vault inside another one is its own, and a path nothing is written down about (what
/// an earlier version kept under a link) is the folder it leads to now.
#[cfg(unix)]
#[test]
fn a_recent_file_of_a_path_nothing_is_written_down_about_is_where_the_path_leads() {
    let dir = Dir::new("link-legacy-recent");
    let docs = &mut ();
    let (one, two, link) = link_to_one_of_two(&dir);
    let inner = one.join("Inner");
    fs::create_dir(&inner).unwrap();
    fs::write(inner.join("X.md"), "X of Inner").unwrap();
    let mut s = Settings::default();
    (s.vaults, s.vault) = (vec![link.clone(), one.clone(), inner.clone()], Some(one.clone()));
    s.recent = vec![link.join("M.md"), inner.join("X.md"), one.join("N.md"), dir.0.join("Unknown/U.md")];
    Store::at(dir.0.join("data")).save(&s).unwrap();
    point(&link, &two);
    let mut core = Core::default();
    core.start(docs);
    *core.vault.watch_mut() = None;
    assert_eq!(crate::vaults::bound(&link), None);
    assert_eq!(core.recent_place(&link.join("M.md")), Some((link.clone(), "M.md".into())));
    assert_eq!(core.recent_place(&inner.join("X.md")), Some((inner.clone(), "X.md".into())));
    assert_eq!(core.recent_place(&one.join("N.md")), Some((one.clone(), "N.md".into())));
    assert_eq!(core.recent_place(&dir.0.join("Unknown/U.md")), None);
    assert_eq!(core.ws.recent, [link.join("M.md"), inner.join("X.md"), one.join("N.md")]);
}

// The two independent audit tests of the review, as they were handed over.
#[test]
fn audit_alias_history_after_reopening_normally() {
    let dir=Dir::new("supervisor-retain-alias");
    let (root,_) = vault_with_a_history(&dir);
    let alias=root.join("Sub/..");
    let path=kept_under(&alias,"B.md",100,"other text, same second");
    let mut core=Core::default();
    core.start_on(Some(alias), &mut ());
    assert!(core.vault.snapshots(Path::new("B.md")).iter().any(|s|s.path==path));
    assert_eq!(core.shutdown(&mut ()).0,Quit::Saved);
    drop(core);
    let mut core=Core::default();
    core.start_on(Some(root), &mut ());
    assert!(core.vault.snapshots(Path::new("B.md")).iter().any(|s|s.path==path),"just-discovered history disappeared on next normal start");
}

#[cfg(unix)]
#[test]
fn audit_open_link_stays_in_original_folder() {
    use std::os::unix::fs::symlink;
    let d=Dir::new("sup-switch-target");
    for name in ["One","Two"] {
        fs::create_dir(d.0.join(name)).unwrap();
        fs::write(d.0.join(name).join("N.md"),"base").unwrap();
    }
    let link=d.0.join("Chosen");
    symlink(d.0.join("One"),&link).unwrap();
    let mut c=Core::default();
    c.start_on(Some(link.clone()),&mut ());
    *c.vault.watch_mut()=None;
    c.run(Command::SetText{rel:"N.md".into(),text:"first vault edit".into()},&mut ());
    fs::remove_file(&link).unwrap();
    symlink(d.0.join("Two"),&link).unwrap();
    c.flush(&mut ());
    assert_eq!(fs::read_to_string(d.0.join("Two/N.md")).unwrap(),"base");
}

#[cfg(unix)]
#[test]
fn supervisor_replacement_keeps_each_navigation_owner() {
    let dir=Dir::new("sup-replaced-routing");
    let (one,two,link)=link_to_one_of_two(&dir);
    let mut c=Core::default();
    c.start_on(Some(link.clone()), &mut ());
    c.run(Command::Open{rel:"N.md".into(),new_tab:false},&mut ());
    let old_url=c.uri_for(Path::new("N.md"));
    assert_eq!(c.shutdown(&mut ()).0,Quit::Saved);
    drop(c);
    fs::remove_file(&link).unwrap();fs::create_dir(&link).unwrap();
    fs::write(link.join("N.md"),"replacement note").unwrap();
    let mut c=Core::default();c.start_on(Some(link.clone()),&mut ());
    c.run(Command::Open{rel:"N.md".into(),new_tab:false},&mut ());
    let new_recent=c.ws.recent[0].clone();
    let new_url=c.uri_for(Path::new("N.md"));
    c.switch_vault(two,&mut ());
    let actual=c.recent_place(&new_recent).unwrap().0;
    assert_eq!((actual,new_url==old_url),(link.clone(),false),"new navigation collides with old vault {}",one.display());
}
