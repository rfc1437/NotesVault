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
    // the recent files are the ones opened, in the order they were opened in (those that
    // are gone left out): the tabs that came back were not opened anew
    assert_eq!(core.ws.recent, ["Goal.md", "Untitled.md", "Welcome.md", "Target.md"].map(|f| v.join(f)));
    assert_eq!(next.ws.recent, ["Goal.md", "Untitled.md"].map(|f| v.join(f)));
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
            assert_eq!((ended, told(&fx)), (Ended { kept: true, lost: vec![], settings: None }, 0), "{i}");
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
    assert_eq!(ended, Ended { kept: true, lost: vec![], settings: None });
    assert_eq!(session(&data), "2\nlive\tWelcome.md\nlive\tSub/N.md\nlive\tOther.md");

    // an edit whose save fails and whose copy is made: kept, nothing lost, and its failed
    // save told once (it is tried once)
    core.run(Command::SetText { rel: "Sub/N.md".into(), text: "more".into() }, docs);
    fs::remove_dir_all(v.join("Sub")).unwrap();
    fs::remove_file(data.join("recovery")).unwrap();
    let (ended, fx) = core.end(Duration::ZERO, docs);
    assert_eq!(ended, Ended { kept: true, lost: vec![], settings: None }, "{fx:?}");
    let said = fx.iter().filter(|e| matches!(e, Effect::Error { msg, .. } if msg.contains("Sub/N.md"))).count();
    assert_eq!(said, 1, "{fx:?}");
}

/// An end waits for a lock another program holds on the settings for as long as its caller
/// gives it, and no longer: who ends the program may itself have little time. Held for all
/// of that (a real lock, in another process), the settings are not written and that is
/// said as what it is, nothing is written without the lock, and nothing is left to look
/// again. Let go of within it, they are written, with what the other program saved.
#[test]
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
    assert_eq!((ended, told(&fx)), (Ended { kept: true, lost: vec![], settings: Some(settings::BUSY.to_string()) }, 1), "{fx:?}");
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
    assert_eq!(ended, Ended { kept: true, lost: vec![], settings: None }, "{fx:?}");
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
