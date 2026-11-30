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
        let root = std::env::temp_dir().join(format!("nv-core-app-{name}-{}", std::process::id()));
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
    assert_eq!(next.ws.recent.first(), Some(&v.join("Untitled.md")));
    assert_eq!(next.vault.note(Path::new("Untitled.md")).map(|n| n.text.as_str()), Some("See [[Goal]]\nlast\n"));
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
    let found = crate::command::rank(entries, "daily");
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

/// A frontend that cannot hand a file to the system's app for it (the terminal) is told so,
/// and nothing is opened; pictures and media are shown in a tab all the same.
#[test]
fn a_file_is_not_handed_off_where_the_frontend_says_so() {
    let dir = Dir::new("handoff");
    let v = dir.0.join("V");
    fs::create_dir_all(&v).unwrap();
    for f in ["A.md", "data.zip", "Pic.png"] {
        fs::write(v.join(f), "x").unwrap();
    }
    let docs = &mut ();
    let mut core = Core { hand_off: false, ..Core::default() };
    core.open_vault(v, docs);
    *core.vault.watch_mut() = None;
    core.run(Command::Open { rel: "A.md".into(), new_tab: false }, docs);
    let fx = core.run(Command::Open { rel: "data.zip".into(), new_tab: false }, docs);
    assert!(matches!(&fx[..], [Effect::Error { msg, file: None }] if msg.contains("data.zip")), "{fx:?}");
    assert_eq!(core.ws.tab(), note("A.md"));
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
    let told = |fx: &[Effect]| fx.iter().filter(|e| matches!(e, Effect::Error { msg, .. } if msg.starts_with("The settings could not be saved."))).count();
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
    assert!(fx.contains(&Effect::SettingsWritten) && Core::is_settings_error(&format!("{} (x)", tr("The settings could not be saved."))), "{fx:?}");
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
