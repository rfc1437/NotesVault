//! Closing the window, by every way that leads there (the system's close, Quit in the menu,
//! "Try again"), frame by frame as eframe runs them, with the buttons of the question clicked
//! where they are drawn: the question is asked only while something is unsaved, an answer is
//! final, and a window that stays holds every edit and conflict it held.
use super::merge_and_move::{BOARD, board};
use super::*;
use egui::ViewportCommand as Cmd;

/// The window as eframe runs it: frames with input, and what each asks of the system.
struct Win {
    ctx: egui::Context,
    frame: eframe::Frame,
    /// the texts the last frame painted, each with where it stands
    texts: Vec<(String, Rect)>,
}

/// The buttons of the question before quitting, from the left.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Choice {
    Stay,
    TryAgain,
    QuitAnyway,
}

impl Win {
    fn new() -> Win {
        Win { ctx: egui::Context::default(), frame: eframe::Frame::_new_kittest(), texts: vec![] }
    }

    /// One frame. `close`: the system asks the window to close (its close button, the menu's
    /// Quit or "Try again" a frame before). The commands the frame sent.
    fn run(&mut self, app: &mut App, events: Vec<egui::Event>, close: bool) -> Vec<Cmd> {
        let mut input = egui::RawInput { focused: true, screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 800.0))), events, ..Default::default() };
        if close {
            input.viewports.entry(egui::ViewportId::ROOT).or_default().events.push(egui::ViewportEvent::Close);
        }
        let frame = &mut self.frame;
        let mut out = self.ctx.run_ui(input, |ui| eframe::App::ui(app, ui, frame));
        out.textures_delta.clear(); // egui panics when a frame's textures are dropped unhandled
        self.texts = out.shapes.iter().filter_map(|s| if let egui::Shape::Text(t) = &s.shape { Some((t.galley.text().to_string(), t.visual_bounding_rect())) } else { None }).collect();
        out.viewport_output.values().flat_map(|v| v.commands.clone()).collect()
    }

    /// The last frame painted a text that holds `part`.
    fn says(&self, part: &str) -> bool {
        self.texts.iter().any(|(t, _)| t.contains(part))
    }

    /// The question before quitting, as the last frame painted it, names the file `rel` as
    /// one whose changes are lost (a line of its own, the name alone).
    fn names(&self, rel: &str) -> bool {
        self.texts.iter().any(|(t, _)| *t == format!("“{rel}”"))
    }

    /// Where the button `label` stands, as the last frame painted it.
    fn button(&self, label: &str) -> Pos2 {
        self.texts.iter().find(|(t, _)| t == label).unwrap_or_else(|| panic!("no button “{label}” is drawn: {:?}", self.texts.iter().map(|(t, _)| t).collect::<Vec<_>>())).1.center()
    }

    /// Click the button `label` where it is drawn: a frame that shows it, then the pointer
    /// on it, pressed, let go, a frame each (as eframe runs them). What those frames sent.
    fn press(&mut self, app: &mut App, label: &str) -> Vec<Cmd> {
        self.run(app, vec![], false);
        let at = self.button(label);
        self.click(app, at)
    }

    /// Frames as they come while nothing is done: none of them may ask the window to close
    /// or to stay.
    fn idle(&mut self, app: &mut App, frames: usize) {
        for _ in 0..frames {
            let cmds = self.run(app, vec![], false);
            assert!(!cmds.contains(&Cmd::Close) && !cmds.contains(&Cmd::CancelClose), "{cmds:?}");
        }
    }

    /// The system asks the window to close: whether it closes (no `CancelClose`).
    fn close(&mut self, app: &mut App) -> bool {
        !self.run(app, vec![], true).contains(&Cmd::CancelClose)
    }

    fn click(&mut self, app: &mut App, pos: Pos2) -> Vec<Cmd> {
        let button = |pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        let mut cmds = self.run(app, vec![egui::Event::PointerMoved(pos)], false);
        cmds.extend(self.run(app, vec![button(true)], false));
        cmds.extend(self.run(app, vec![button(false)], false));
        cmds
    }

    /// The row of buttons of the dialog `id`, as it is drawn now: points along it from the left.
    fn row(&self, id: &str) -> Vec<Pos2> {
        let area = self.ctx.memory(|m| m.area_rect(Id::new(id))).unwrap_or_else(|| panic!("the dialog “{id}” is not shown"));
        (0..40).map(|i| Pos2::new(area.left() + 8.0 + i as f32 * 8.0, area.bottom() - 20.0)).collect()
    }

    /// Where the buttons of the question before quitting are (the index into `row`), found
    /// by clicking along their row while the quit is held: a click that ends the question
    /// is followed by another close of the window, which asks again.
    fn quit_buttons(&mut self, app: &mut App) -> [usize; 3] {
        let mut found = [None; 3];
        assert!(app.quit_ask, "the question is not asked");
        self.run(app, vec![], false);
        for i in 0..40 {
            let cmds = self.click(app, self.row("quit")[i]);
            let hit = if app.quit_anyway {
                Some(Choice::QuitAnyway)
            } else if cmds.contains(&Cmd::Close) {
                Some(Choice::TryAgain)
            } else if !app.quit_ask {
                Some(Choice::Stay)
            } else {
                None
            };
            if let Some(c) = hit {
                // (a little way into the button, not at its edge)
                found[c as usize].get_or_insert(i + 1);
            }
            app.quit_anyway = false;
            if !app.quit_ask {
                assert!(!self.close(app), "the quit is no longer held");
                self.run(app, vec![], false);
            }
        }
        found.map(|f| f.expect("a button of the question cannot be clicked"))
    }

    /// Click the button `c` of the question (at `at`, from `quit_buttons`).
    fn choose(&mut self, app: &mut App, at: [usize; 3], c: Choice) -> Vec<Cmd> {
        self.run(app, vec![], false);
        let pos = self.row("quit")[at[c as usize]];
        self.click(app, pos)
    }

    /// Click "Overwrite" in the dialog about a file changed on disk: the button on the right.
    fn overwrite(&mut self, app: &mut App) {
        self.run(app, vec![], false);
        let open = app.core.vault.conflicts().len();
        for pos in self.row("conflict").into_iter().rev() {
            self.click(app, pos);
            if app.core.vault.conflicts().len() < open {
                return;
            }
        }
        panic!("“Overwrite” cannot be clicked");
    }
}

/// A vault with the note `N.md`, an edit of it typed, and the settings kept in a folder of
/// the test's own where they cannot be written (no lock: a folder has the lock file's name).
fn blocked_settings(name: &str) -> (Vault, PathBuf, App) {
    let (vault, mut app) = Vault::open(name, &[("N.md", b"n")]);
    let data = vault.0.join(".data");
    app.core.store = Some(settings::Store::at(&data));
    fs::create_dir_all(data.join("settings.json.lock")).unwrap();
    app.set_text(Path::new("N.md"), "typed".into());
    (vault, data, app)
}

fn unblock(data: &Path) {
    fs::remove_dir(data.join("settings.json.lock")).unwrap();
}

/// The question is asked when a close could not save, and only for as long as that holds:
/// frames that come by themselves neither bring it up nor bring it back after "Stay", also
/// while the saves the app makes by itself keep failing; and once such a save goes through
/// (the storage is back), the question goes by itself, the window stays, and the next close
/// closes.
#[test]
fn the_question_before_quitting_is_asked_only_while_something_is_unsaved() {
    let (vault, data, mut app) = blocked_settings("quit-outstanding");
    let mut win = Win::new();
    // nothing is asked before the window is closed, though the save fails all along
    app.core_call(|c, d| ((), c.save_in_background(d)), None);
    assert!(app.core.settings_error().is_some());
    win.idle(&mut app, 5);
    assert!(!app.quit_ask);
    // closed: it stays, and asks
    assert!(!win.close(&mut app));
    assert!(app.quit_ask && app.quit_settings.is_some() && !app.quit_anyway);
    assert_eq!(fs::read_to_string(vault.0.join("N.md")).unwrap(), "typed", "the edit is saved all the same");
    let at = win.quit_buttons(&mut app);
    win.idle(&mut app, 5);
    assert!(app.quit_ask, "the question went while the settings are still not saved");
    // "Stay": the question is over, and nothing but another close asks again
    let cmds = win.choose(&mut app, at, Choice::Stay);
    assert!(!app.quit_ask && !app.quit_anyway && !cmds.contains(&Cmd::Close), "{cmds:?}");
    for _ in 0..5 {
        win.idle(&mut app, 3);
        app.core_call(|c, d| ((), c.save_in_background(d)), None); // (eframe's own save, every so often)
        assert!(!app.quit_ask, "the question came back by itself");
    }
    app.dismiss_error();
    // closed again, and asked again; then the storage is back and a save of the app's own goes through
    assert!(!win.close(&mut app));
    assert!(app.quit_ask);
    win.idle(&mut app, 2);
    unblock(&data);
    app.core_call(|c, d| ((), c.save_in_background(d)), None);
    assert_eq!(app.core.settings_error(), None);
    win.idle(&mut app, 3);
    assert!(!app.quit_ask && app.quit_settings.is_none(), "the question stays though all is saved");
    assert_eq!(app.shown_error(), None, "the message of the failure stays though the settings are saved");
    // nothing is left to ask: the close closes
    assert!(win.close(&mut app));
    assert!(!app.quit_ask);
    assert!(fs::read_to_string(data.join("settings.json")).unwrap().contains("N.md"));
}

/// "Try again" closes the window as the system's close does: while the settings still
/// cannot be written it stays and asks again; once they can, it saves them and closes.
#[test]
fn try_again_closes_once_the_settings_can_be_saved() {
    let (_vault, data, mut app) = blocked_settings("quit-try-again");
    let mut win = Win::new();
    assert!(!win.close(&mut app));
    let at = win.quit_buttons(&mut app);
    for _ in 0..2 {
        let cmds = win.choose(&mut app, at, Choice::TryAgain);
        assert!(cmds.contains(&Cmd::Close) && !app.quit_anyway, "{cmds:?}");
        assert!(!win.close(&mut app), "closed with the settings not saved");
        assert!(app.quit_ask && app.quit_settings.is_some());
        assert!(!data.join("settings.json").exists());
    }
    unblock(&data);
    let cmds = win.choose(&mut app, at, Choice::TryAgain);
    assert!(cmds.contains(&Cmd::Close), "{cmds:?}");
    assert!(win.close(&mut app), "the window stays though the settings can be saved");
    assert!(!app.quit_ask && app.quit_settings.is_none());
    assert!(fs::read_to_string(data.join("settings.json")).unwrap().contains("N.md"));
    // (eframe's last save and the end of the app change nothing of that, and fail nowhere)
    app.error = None;
    app.core_call(|c, d| ((), c.save_in_background(d)), None);
    eframe::App::on_exit(&mut app);
    assert_eq!(app.error, None);
}

/// "Quit anyway" is the user's word: the window closes with the next frame, without another
/// try that could hold it and without asking again, though the settings are still not saved.
#[test]
fn quit_anyway_closes_without_asking_again() {
    let (vault, data, mut app) = blocked_settings("quit-anyway");
    let mut win = Win::new();
    assert!(!win.close(&mut app));
    let at = win.quit_buttons(&mut app);
    let cmds = win.choose(&mut app, at, Choice::QuitAnyway);
    assert!(cmds.contains(&Cmd::Close) && app.quit_anyway, "{cmds:?}");
    assert!(win.close(&mut app), "the window stays after “Quit anyway”");
    // (eframe's last save and the end of the app)
    app.core_call(|c, d| ((), c.save_in_background(d)), None);
    eframe::App::on_exit(&mut app);
    assert!(!data.join("settings.json").exists());
    assert_eq!(fs::read_to_string(vault.0.join("N.md")).unwrap(), "typed");
}

/// Quit in the menu closes the window as its close button does: with all saved it closes,
/// and nothing is asked.
#[test]
fn quit_in_the_menu_closes_a_window_that_saved_all() {
    let (vault, mut app) = Vault::open("quit-menu", &[("N.md", b"n")]);
    let data = vault.0.join(".data");
    app.core.store = Some(settings::Store::at(&data));
    app.set_text(Path::new("N.md"), "typed".into());
    let mut win = Win::new();
    win.idle(&mut app, 2);
    app.menu_q.lock().unwrap().push("quit".into());
    let cmds = win.run(&mut app, vec![], false);
    assert!(cmds.contains(&Cmd::Close), "{cmds:?}");
    assert!(win.close(&mut app));
    assert!(!app.quit_ask && !app.quit_anyway);
    assert_eq!(fs::read_to_string(vault.0.join("N.md")).unwrap(), "typed");
    assert!(fs::read_to_string(data.join("settings.json")).unwrap().contains("N.md"));
}

/// A window that stays open holds what it held, as the terminal app does: a canvas no tab
/// shows, whose card followed a rename, whose write failed and whose file another program
/// changed meanwhile (a conflict), while the close is held because the settings cannot be
/// written. The canvas is still held then, its edit pending and its question open; "Stay",
/// then "Overwrite" writes the card that followed the rename.
#[test]
fn a_window_that_stays_keeps_the_card_of_a_closed_canvas_for_overwrite() {
    let (vault, mut app) = Vault::open("quit-canvas", &[("Old.md", b"source"), ("Other.md", b"other"), ("Theirs.md", b"theirs"), ("Closed.canvas", BOARD)]);
    let _cleanup = Vault(app.core.vault.recovery_dir().unwrap());
    let rel = Path::new("Closed.canvas");
    let path = vault.0.join(rel);
    // the write of the canvas fails: a folder stands in its place
    BEFORE_VAULT_WRITE.set(Some(|p| {
        if p.file_name().unwrap() == "Closed.canvas" {
            BEFORE_VAULT_WRITE.set(None);
            fs::rename(p, p.with_extension("backup")).unwrap();
            fs::create_dir(p).unwrap();
        }
    }));
    app.rename("Old.md".into(), "New".into());
    assert!(BEFORE_VAULT_WRITE.take().is_none() && path.is_dir());
    // the file is back, as another program wrote it meanwhile
    let mut theirs = board(BOARD);
    theirs["nodes"][2]["file"] = "Theirs.md".into();
    fs::remove_dir(&path).unwrap();
    fs::remove_file(path.with_extension("backup")).unwrap();
    fs::write(&path, serde_json::to_vec(&theirs).unwrap()).unwrap();
    app.flush();
    assert_eq!(app.core.vault.conflicts(), [rel]);
    app.error = None;
    let data = vault.0.join(".data");
    app.core.store = Some(settings::Store::at(&data));
    fs::create_dir_all(data.join("settings.json.lock")).unwrap();

    let mut win = Win::new();
    assert!(!win.close(&mut app));
    assert!(app.quit_ask && app.quit_settings.is_some());
    assert!(app.canvases.contains_key(rel) && app.core.vault.dirty().contains_key(rel), "the canvas was let go by a close that did not happen");
    assert_eq!(app.core.vault.conflicts(), [rel]);
    assert_eq!(board(&fs::read(&path).unwrap()), theirs, "theirs is as they wrote it");
    let draft = board(&fs::read(vault.0.join("Closed (unsaved draft).canvas")).unwrap());
    assert_eq!((&draft["nodes"][0]["file"], &draft["nodes"][2]["file"]), (&"New.md".into(), &"Other.md".into()));
    let at = win.quit_buttons(&mut app);
    win.choose(&mut app, at, Choice::Stay);
    assert!(!app.quit_ask);
    win.overwrite(&mut app);
    let disk = board(&fs::read(&path).unwrap());
    let mut want = board(BOARD);
    for i in [0, 1] {
        want["nodes"][i]["file"] = "New.md".into();
    }
    assert_eq!(disk, want, "“Overwrite” did not write the card that followed the rename");
    assert!(app.core.vault.conflicts().is_empty() && app.core.vault.dirty().is_empty());
    // once the settings can be written, the window closes; no second draft was made on the way
    unblock(&data);
    assert!(win.close(&mut app));
    let drafts = fs::read_dir(&vault.0).unwrap().filter(|e| e.as_ref().unwrap().file_name().to_string_lossy().contains("unsaved draft")).count();
    assert_eq!(drafts, 1);
}

/// eframe's own save, as it makes it every so often and once more when the window closes
/// (`eframe::App::save`: the window's settings, then the core's).
fn eframe_saves(app: &mut App) {
    struct NoStorage;
    impl eframe::Storage for NoStorage {
        fn get_string(&self, _key: &str) -> Option<String> {
            None
        }
        fn set_string(&mut self, _key: &str, _value: String) {}
        fn remove_string(&mut self, _key: &str) {}
        fn flush(&mut self) {}
    }
    eframe::App::save(app, &mut NoStorage);
}

/// The message that the settings could not be saved goes once they are, also where the
/// language of the interface was changed in between (it was told in the one, and is over in
/// the other): it is known as that message, not by its text.
#[test]
fn the_message_of_unsaved_settings_goes_when_they_are_saved_in_any_language() {
    for to in [0, 1] {
        let (_vault, data, mut app) = blocked_settings(&format!("quit-settings-msg-{to}"));
        eframe_saves(&mut app);
        assert!(app.shown_error().is_some_and(|e| e.starts_with("The settings could not be saved.")), "{:?}", app.shown_error());
        crate::i18n::set_lang(to); // (as the settings of the window set it)
        unblock(&data);
        eframe_saves(&mut app);
        crate::i18n::set_lang(0);
        assert!(app.core.settings_error().is_none() && settings::Store::at(&data).load().0.language == to);
        assert_eq!(app.shown_error(), None, "the message stays though the settings are saved (language {to})");
    }
}

/// Only its own message: another one that took its place meanwhile (a file that is not in
/// the vault was asked for) stays when the settings are written, in either language; and
/// what is told when they fail anew is in the language of then, and stays while that lasts.
#[test]
fn the_settings_written_end_only_their_own_message() {
    for to in [0, 1] {
        let (_vault, data, mut app) = blocked_settings(&format!("quit-other-error-{to}"));
        eframe_saves(&mut app);
        assert!(app.shown_error().is_some_and(|e| e.starts_with("The settings could not be saved.")));
        app.open("/etc/hosts".into(), false);
        let other = app.shown_error().expect("the other failure is told");
        assert!(other.contains("is not a file in the vault"), "{other}");
        crate::i18n::set_lang(to);
        unblock(&data);
        eframe_saves(&mut app);
        assert!(app.core.settings_error().is_none());
        assert_eq!(app.shown_error().as_ref(), Some(&other), "language {to}");
        // failed anew: told in the language of now, and over only when they are written
        fs::remove_file(data.join("settings.json.lock")).unwrap();
        fs::create_dir(data.join("settings.json.lock")).unwrap();
        app.dark = !app.dark;
        eframe_saves(&mut app);
        let again = app.shown_error().expect("told again");
        crate::i18n::set_lang(0);
        assert!(again.starts_with(if to == 1 { "Die Einstellungen konnten nicht gespeichert werden." } else { "The settings could not be saved." }), "{again}");
        Win::new().idle(&mut app, 2);
        assert_eq!(app.shown_error(), Some(again));
    }
}

/// A vault of four notes in a folder of the test's own, and the settings of a last run in
/// it (`.data`): two tabs (B the active one), three recent files, and settings of the
/// window that are not the defaults. The recent files as saved.
fn last_run(name: &str) -> (Vault, PathBuf, PathBuf, Vec<PathBuf>) {
    let root = notes_core::test_hooks::temp_dir().join(format!("nv-review-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let (v, data) = (root.join("V"), root.join(".data"));
    fs::create_dir_all(&v).unwrap();
    for f in ["Welcome.md", "A.md", "B.md", "C.md"] {
        fs::write(v.join(f), f).unwrap();
    }
    let recent = ["B.md", "C.md", "A.md"].map(|f| v.join(f)).to_vec();
    let mut s = settings::Settings::default();
    s.vault = Some(v.clone());
    s.vaults = vec![v.clone()];
    s.sessions.insert(v.clone(), "1\nlive\tA.md\nlive\tB.md".into());
    s.recent = recent.clone();
    (s.dark, s.font_size, s.readable, s.ribbon, s.theme, s.accent) = (false, 18.5, false, false, 1, Some([10, 120, 200, 255]));
    (s.web_links, s.doc_backlinks, s.smart_quotes) = (true, true, true);
    s.hotkeys = extras::hotkeys_to_text(&[("Graph view".to_string(), Modifiers::COMMAND | Modifiers::SHIFT, Key::G)]);
    s.bookmarks = vec![(v.clone(), "A.md".into())];
    settings::Store::at(&data).save(&s).unwrap();
    (Vault(root), v, data, recent)
}

/// The window as the program starts it: the settings of the last run loaded, the window's
/// taken from them and the core's, which opens the vault open last with its tabs.
fn started(data: &Path) -> App {
    let mut store = settings::Store::at(data);
    let (stored, origin) = store.load();
    assert_eq!(origin, settings::Origin::File);
    let mut app = App::new();
    app.core.store = Some(store);
    app.restore_settings(stored);
    *app.core.vault.watch_mut() = None;
    app
}

/// Opened and closed at once, nothing done in between: the tabs of the last run are back,
/// File ▸ Open Recent lists the files of the last run in their order (no tab that came back
/// and no note the vault showed first was opened anew), and the window closes without a
/// question. Neither the close nor a save eframe makes by itself has anything to write, so
/// none asks for the lock: it closes where no save could be made.
#[test]
fn a_window_closed_right_after_the_start_saves_nothing_and_keeps_the_recent_files() {
    let (_root, _v, data, recent) = last_run("quit-no-op");
    let file = data.join("settings.json");
    let before = fs::read(&file).unwrap();
    fs::remove_file(data.join("settings.json.lock")).unwrap();
    fs::create_dir(data.join("settings.json.lock")).unwrap();
    for round in 0..2 {
        let mut app = started(&data);
        let mut win = Win::new();
        win.idle(&mut app, 3);
        assert_eq!(app.core.ws.tabs.iter().map(|t| t.tab.clone()).collect::<Vec<_>>(), [Tab::Note("A.md".into()), Tab::Note("B.md".into())]);
        assert_eq!(app.core.ws.recent, recent, "the start changed the recent files ({round})");
        assert_eq!(app.recent_items().into_iter().map(|(_, name)| name).collect::<Vec<_>>(), ["B", "C", "A"]);
        eframe_saves(&mut app);
        assert_eq!((app.core.settings_error(), app.shown_error()), (None, None), "a save with nothing changed had something to write ({round})");
        assert!(win.close(&mut app), "held back with nothing changed ({round}): {:?}", app.quit_settings);
        assert!(!app.quit_ask && app.shown_error().is_none());
        eframe_saves(&mut app);
        eframe::App::on_exit(&mut app);
        assert_eq!(app.shown_error(), None);
        assert_eq!(fs::read(&file).unwrap(), before, "{round}");
    }
}

/// What is done after the start is saved as ever, and holds the close where it cannot be: a
/// note opened is the newest recent file and a tab of the next start, a setting of the
/// window changed is in the file.
#[test]
fn what_is_done_after_the_start_is_saved_and_holds_the_close() {
    let (_root, v, data, recent) = last_run("quit-after-start");
    let file = data.join("settings.json");
    let before = fs::read(&file).unwrap();
    let block = || {
        fs::remove_file(data.join("settings.json.lock")).unwrap();
        fs::create_dir(data.join("settings.json.lock")).unwrap();
    };
    block();
    let mut app = started(&data);
    let mut win = Win::new();
    win.idle(&mut app, 2);
    app.open("C.md".into(), false);
    let opened = ["C.md", "B.md", "A.md"].map(|f| v.join(f));
    assert_eq!(app.core.ws.recent, opened);
    assert!(!win.close(&mut app), "closed with the tabs and the recent files not saved");
    assert!(app.quit_ask && app.quit_settings.is_some());
    assert_eq!(fs::read(&file).unwrap(), before);
    unblock(&data);
    assert!(win.close(&mut app));
    let (s, _) = settings::Store::at(&data).load();
    assert_eq!((s.recent.as_slice(), s.sessions.get(&v).map(String::as_str)), (&opened[..], Some("1\nlive\tA.md\nlive\tC.md")));
    assert_ne!(s.recent, recent);

    // the next start has it, and nothing to save; a setting of the window changed is one
    block();
    let mut app = started(&data);
    let mut win = Win::new();
    assert_eq!(app.core.ws.recent, opened);
    assert!(win.close(&mut app));
    let mut app = started(&data);
    app.dark = !app.dark;
    assert!(!win.close(&mut app) && app.quit_settings.is_some());
    unblock(&data);
    assert!(win.close(&mut app));
    assert!(settings::Store::at(&data).load().0.dark);
}

/// `last_run`, with more in the settings than a start can show now, of the core's and of
/// the window's: a known vault and a recent file on a drive that is not plugged in, `tabs`
/// as the saved tabs of the vault (none: settings an earlier version left, which saved no
/// tabs for it), a theme this version does not have, an accent the screen shows as another
/// colour than the one written (it is not opaque), and a hotkey line that cannot be read.
fn last_run_with_more_than_is_there(name: &str, tabs: Option<&str>) -> (Vault, PathBuf, PathBuf, Vec<PathBuf>) {
    let (root, v, data, recent) = last_run(name);
    let away = root.0.join("Unplugged");
    let mut store = settings::Store::at(&data);
    let (mut s, _) = store.load();
    s.vaults = vec![v.clone(), away.clone()];
    s.recent = vec![recent[0].clone(), away.join("Far.md"), recent[1].clone(), recent[2].clone(), v.join("Gone.md")];
    s.sessions.insert(away, "0\nlive\tFar.md".into());
    match tabs {
        Some(t) => s.sessions.insert(v.clone(), t.into()),
        None => s.sessions.remove(&v),
    };
    (s.theme, s.accent) = (99, Some([10, 120, 200, 77]));
    s.hotkeys = format!("{}\nGraph view\tno key at all", s.hotkeys);
    assert!(store.save(&s).unwrap());
    (root, v, data, recent)
}

/// What a start leaves out of what it shows is not the user's doing, and nothing to save:
/// a recent file and a vault that are not there now, a saved tab whose note is gone, the
/// first note shown where no tabs were saved, and what the window makes of its own
/// settings by reading them. The settings are a file that can be read, no save can be made
/// (the lock cannot be had), and the window closes without a question at each of two
/// starts; neither the close nor the saves eframe makes by itself write anything, and the
/// file holds the bytes it held.
#[test]
fn a_window_that_shows_less_than_the_settings_hold_closes_without_a_save() {
    // (the saved tabs, and the tabs a start shows of them)
    let cases = [(Some("2\nlive\tA.md\nlive\tGone.md\nlive\tB.md"), vec![Tab::Note("A.md".into()), Tab::Note("B.md".into())]), (None, vec![Tab::Note("Welcome.md".into())])];
    for (i, (saved, shown)) in cases.into_iter().enumerate() {
        let (_root, v, data, recent) = last_run_with_more_than_is_there(&format!("quit-shows-less-{i}"), saved);
        let file = data.join("settings.json");
        let before = fs::read(&file).unwrap();
        fs::remove_file(data.join("settings.json.lock")).unwrap();
        fs::create_dir(data.join("settings.json.lock")).unwrap();
        for round in 0..2 {
            let mut app = started(&data);
            let mut win = Win::new();
            win.idle(&mut app, 3);
            // shown as ever: what is there, and what the window can show of its settings
            assert_eq!(app.core.ws.tabs.iter().map(|t| t.tab.clone()).collect::<Vec<_>>(), shown, "{i} {round}");
            assert_eq!((&app.core.ws.recent, &app.core.vaults), (&recent, &vec![v.clone()]), "{i} {round}");
            assert_eq!(app.recent_items().into_iter().map(|(_, name)| name).collect::<Vec<_>>(), ["B", "C", "A"]);
            assert_eq!((app.theme, app.hotkeys.len()), (md::THEMES.len() - 1, 1));
            eframe_saves(&mut app);
            assert_eq!((app.core.settings_error(), app.shown_error()), (None, None), "a save with nothing changed had something to write ({i} {round})");
            assert!(win.close(&mut app), "held back with nothing changed ({i} {round}): {:?}", app.quit_settings);
            assert!(!app.quit_ask && app.shown_error().is_none());
            eframe_saves(&mut app);
            eframe::App::on_exit(&mut app);
            assert_eq!(app.shown_error(), None);
            assert_eq!(fs::read(&file).unwrap(), before, "{i} {round}");
        }
    }
}

/// The control of the test above: after the same start, what the user does is a change to
/// save, and holds the close where it cannot be saved. With it the core's lists and tabs
/// are written as they are shown, as they always were; a setting of the window that it
/// holds in another form stays as the settings held it until the user sets it.
#[test]
fn what_is_done_in_such_a_window_is_saved_and_holds_the_close() {
    let saved = "2\nlive\tA.md\nlive\tGone.md\nlive\tB.md";
    let (_root, v, data, recent) = last_run_with_more_than_is_there("quit-shows-less-changed", Some(saved));
    let file = data.join("settings.json");
    let before = fs::read(&file).unwrap();
    let held = settings::Store::at(&data).load().0;
    let block = || {
        let _ = fs::remove_file(data.join("settings.json.lock"));
        fs::create_dir(data.join("settings.json.lock")).unwrap();
    };
    // a note opened
    block();
    let mut app = started(&data);
    let mut win = Win::new();
    win.idle(&mut app, 2);
    app.open("C.md".into(), false);
    assert!(!win.close(&mut app), "closed with the tabs and the recent files not saved");
    assert!(app.quit_ask && app.quit_settings.is_some());
    assert_eq!(fs::read(&file).unwrap(), before);
    unblock(&data);
    assert!(win.close(&mut app));
    let (s, _) = settings::Store::at(&data).load();
    assert_eq!(s.recent, ["C.md", "B.md", "A.md"].map(|f| v.join(f)));
    assert_eq!(s.sessions.get(&v).map(String::as_str), Some("1\nlive\tA.md\nlive\tC.md"));
    assert_ne!(s.recent, recent);
    assert_eq!(s.vaults, std::slice::from_ref(&v));
    assert_eq!((s.theme, s.accent, &s.hotkeys), (held.theme, held.accent, &held.hotkeys), "a setting of the window that was not touched is not as the settings held it");

    // a setting of the window: the theme chosen, the accent taken off
    block();
    let saved = fs::read(&file).unwrap();
    let mut app = started(&data);
    let mut win = Win::new();
    assert!(win.close(&mut app), "(nothing changed again)");
    let mut app = started(&data);
    (app.theme, app.accent) = (0, None);
    assert!(!win.close(&mut app) && app.quit_settings.is_some());
    assert_eq!(fs::read(&file).unwrap(), saved);
    unblock(&data);
    assert!(win.close(&mut app));
    let (s, _) = settings::Store::at(&data).load();
    assert_eq!((s.theme, s.accent, &s.hotkeys), (0, None, &held.hotkeys));
}

/// The other program of the tests below (`notes_core::test_hooks::Peer`); as a test of its
/// own it does nothing.
#[test]
fn another_program_holds_the_settings() {
    notes_core::test_hooks::settings_peer();
}

const PEER: &str = "extras::review_tests::quitting::another_program_holds_the_settings";
/// What the other program saves before it lets go of the lock: a layout, and a preference.
const THEIRS: &str = r#"{"workspaces": {"Theirs": "true\tfalse\n0"}, "smart_dashes": true}"#;
/// What a close may take while another program holds the lock: far less than a save that
/// waits for the lock does (`settings::LOCK_WAIT`).
const SOON: std::time::Duration = std::time::Duration::from_secs(3);

/// A window on a vault with settings that were written once (a setting of the window's) and
/// a tab opened since, which the next save has to write.
fn with_a_change_to_save(name: &str) -> (Vault, PathBuf, App) {
    let (vault, mut app) = Vault::open(name, &[("N.md", b"n"), ("Other.md", b"o")]);
    let data = vault.0.join(".data");
    app.core.store = Some(settings::Store::at(&data));
    app.font_size = 21.0;
    eframe_saves(&mut app);
    assert!(app.shown_error().is_none() && data.join("settings.json").is_file());
    app.open("Other.md".into(), true);
    (vault, data, app)
}

/// The settings in `data` hold what both programs saved: our tabs and our setting, and what
/// the other one wrote while it held the lock.
fn both_saved(vault: &Vault, data: &Path) -> bool {
    let (s, _) = settings::Store::at(data).load();
    s.sessions.get(&vault.0).is_some_and(|t| t.contains("Other.md")) && s.font_size == 21.0 && s.smart_dashes && s.workspaces.contains_key("Theirs")
}

/// The buttons of the notice shown while a close waits for another program, from the left:
/// "Stay" and "Quit anyway". Click the one asked for (found by clicking along their row).
fn choose_while_waiting(win: &mut Win, app: &mut App, anyway: bool) -> Vec<Cmd> {
    assert!(app.quit_ask && app.quit_wait, "the window does not wait");
    win.run(app, vec![], false);
    let row = win.row("quit");
    for pos in if anyway { row.into_iter().rev().collect::<Vec<_>>() } else { row } {
        let cmds = win.click(app, pos);
        let (stays, quits) = (!app.quit_ask, app.quit_anyway);
        assert!(!(stays && anyway) && !(quits && !anyway), "the other button was clicked first");
        if stays || quits {
            return cmds;
        }
    }
    panic!("the button cannot be clicked");
}

/// The window is closed while another program holds the lock of the settings (a real lock,
/// in another process): the close does not wait for it. The window stays and says that the
/// settings are being saved; frames come and go, further closes and the saves eframe makes
/// by itself wait for nothing either, and nothing is written without the lock. "Stay" gives
/// the close up: the window is used as before. The settings are saved by themselves once
/// the other program lets go, nothing of either program lost, and the window is still
/// open; the next close closes it.
#[test]
#[cfg_attr(not(feature = "timing-tests"), ignore = "depends on real time: cargo test --features timing-tests")]
fn a_close_does_not_wait_for_another_program_and_can_be_given_up() {
    let (vault, data, mut app) = with_a_change_to_save("quit-lock-stay");
    let before = fs::read(data.join("settings.json")).unwrap();
    let mut win = Win::new();
    let mut peer = notes_core::test_hooks::Peer::hold(&data, PEER);
    let from = Instant::now();
    assert!(!win.close(&mut app), "closed with the settings not saved");
    assert!(from.elapsed() < SOON, "the close waited for the lock: {:?}", from.elapsed());
    assert!(app.quit_ask && app.quit_wait && app.quit_settings.is_none() && app.shown_error().is_none(), "{:?}", app.shown_error());
    let from = Instant::now();
    for _ in 0..20 {
        win.idle(&mut app, 1);
        assert!(!win.close(&mut app));
        eframe_saves(&mut app);
        assert!(app.quit_wait && app.core.settings_waiting() && app.shown_error().is_none());
    }
    assert!(from.elapsed() < SOON, "a frame, a close or a save waited for the lock: {:?}", from.elapsed());
    assert!(peer.holds());
    assert_eq!(fs::read(data.join("settings.json")).unwrap(), before, "written without the lock");
    // the notice is the one that is shown: no question, nothing failed
    win.run(&mut app, vec![], false);
    assert!(win.ctx.memory(|m| m.area_rect(Id::new("quit"))).is_some(), "the notice is not shown");
    // "Stay": the window is used as before
    let cmds = choose_while_waiting(&mut win, &mut app, false);
    assert!(!app.quit_ask && !app.quit_wait && !app.quit_anyway && !cmds.contains(&Cmd::Close), "{cmds:?}");
    app.set_text(Path::new("N.md"), "typed".into());
    app.flush();
    assert_eq!(fs::read_to_string(vault.0.join("N.md")).unwrap(), "typed");
    win.idle(&mut app, 3);
    assert!(app.core.settings_waiting() && !app.quit_ask);
    // the other program saves and lets go: ours is saved with the next frame, nothing closes
    peer.release(THEIRS);
    win.idle(&mut app, 3);
    assert!(!app.core.settings_waiting() && !app.quit_ask && app.shown_error().is_none(), "{:?}", app.shown_error());
    assert!(both_saved(&vault, &data), "{}", fs::read_to_string(data.join("settings.json")).unwrap());
    assert!(win.close(&mut app));
}

/// eframe's own save in a window nobody touches, while another program holds the lock of
/// the settings (a real lock, in another process). eframe makes that save after a frame,
/// and draws the next one only when it is asked to: here the frames are drawn as its loop
/// draws them, one for each the window asked for (`Context::request_repaint…`, recorded),
/// after the time it asked for, with no input at all. The save finds the lock held and
/// asks for the frame that tries again; each such frame asks for the next while the lock
/// is held; once the other program has saved and let go, the settings are written (ours,
/// and theirs kept), and the window asks for nothing more. A window at rest asks for no
/// frame, nor does a save that has nothing to wait for.
#[test]
#[cfg_attr(not(feature = "timing-tests"), ignore = "depends on real time: cargo test --features timing-tests")]
fn eframes_save_wakes_the_window_until_the_settings_another_program_holds_are_written() {
    use std::sync::{Arc, Mutex};
    let (vault, data, mut app) = with_a_change_to_save("save-lock-wake");
    let before = fs::read(data.join("settings.json")).unwrap();
    let mut win = Win::new();
    let asked: Arc<Mutex<Vec<std::time::Duration>>> = Arc::default();
    win.ctx.set_request_repaint_callback({
        let asked = asked.clone();
        move |info| asked.lock().unwrap().push(info.delay)
    });
    // (the soonest frame asked for since the last look, if any was)
    let next = || std::mem::take(&mut *asked.lock().unwrap()).into_iter().min();
    // the window comes to rest: frames while it asks for them, then none
    let mut frames = 0;
    win.idle(&mut app, 1);
    while next().is_some() {
        frames += 1;
        assert!(frames < 50, "the window asks for a frame after every frame");
        win.idle(&mut app, 1);
    }
    // a save with the lock free: written, and no frame asked for
    eframe_saves(&mut app);
    assert!(!app.core.settings_waiting() && fs::read(data.join("settings.json")).unwrap() != before);
    assert_eq!(next(), None, "a save that waits for nothing asked for a frame");
    app.font_size = 22.0;
    let before = fs::read(data.join("settings.json")).unwrap();

    let peer = notes_core::test_hooks::Peer::hold(&data, PEER);
    assert_eq!(next(), None);
    let from = Instant::now();
    eframe_saves(&mut app);
    assert!(from.elapsed() < SOON, "the save waited for the lock: {:?}", from.elapsed());
    assert!(app.core.settings_waiting() && app.shown_error().is_none());
    let mut wake = next().expect("the save found the settings locked, and no frame was asked for to try again");
    assert!(wake <= notes_core::app::SETTINGS_RETRY, "{wake:?}");
    // the loop: a frame when one was asked for, and only then
    let (mut frames, mut peer_holds) = (0, Some(peer));
    loop {
        std::thread::sleep(wake);
        win.idle(&mut app, 1);
        frames += 1;
        if frames == 5 {
            let mut peer = peer_holds.take().unwrap();
            assert!(peer.holds() && app.core.settings_waiting());
            assert_eq!(fs::read(data.join("settings.json")).unwrap(), before, "written without the lock");
            peer.release(THEIRS);
        }
        match next() {
            Some(after) => wake = after,
            None => break,
        }
        assert!(frames < 10 || !app.core.settings_waiting(), "the settings are not written though the lock is free");
        assert!(frames < 60, "the window asks for frames for ever");
    }
    assert!(frames >= 5, "no frame was asked for while the settings waited (after {frames})");
    assert!(!app.core.settings_waiting() && app.core.settings_error().is_none() && app.shown_error().is_none(), "{:?}", app.shown_error());
    let (s, _) = settings::Store::at(&data).load();
    assert!(s.font_size == 22.0 && s.sessions.get(&vault.0).is_some_and(|t| t.contains("Other.md")) && s.smart_dashes && s.workspaces.contains_key("Theirs"), "{s:?}");
    assert!(!app.quit_ask);
}

/// A close that waits for another program closes the window by itself once the settings
/// are written: with what that program saved meanwhile kept, and ours with it.
#[test]
#[cfg_attr(not(feature = "timing-tests"), ignore = "depends on real time: cargo test --features timing-tests")]
fn a_close_that_waited_closes_once_the_other_program_is_done() {
    let (vault, data, mut app) = with_a_change_to_save("quit-lock-through");
    let mut win = Win::new();
    let peer = notes_core::test_hooks::Peer::hold(&data, PEER);
    assert!(!win.close(&mut app));
    win.idle(&mut app, 3);
    assert!(app.quit_ask && app.quit_wait);
    peer.release(THEIRS);
    // the frame that finds them written asks the window to close; that close closes
    let cmds = win.run(&mut app, vec![], false);
    assert!(cmds.contains(&Cmd::Close) && !cmds.contains(&Cmd::CancelClose), "{cmds:?}");
    assert!(!app.quit_ask && !app.quit_wait && !app.quit_anyway);
    assert!(win.close(&mut app));
    assert_eq!(app.shown_error(), None);
    assert!(both_saved(&vault, &data), "{}", fs::read_to_string(data.join("settings.json")).unwrap());
}

/// "Quit anyway" while the close waits is the user's word: the window closes with the next
/// frame, and eframe's last save does not wait for the lock either; nothing is written over
/// the lock the other program holds.
#[test]
#[cfg_attr(not(feature = "timing-tests"), ignore = "depends on real time: cargo test --features timing-tests")]
fn quit_anyway_closes_at_once_while_another_program_holds_the_settings() {
    let (_vault, data, mut app) = with_a_change_to_save("quit-lock-anyway");
    let before = fs::read(data.join("settings.json")).unwrap();
    let mut win = Win::new();
    let mut peer = notes_core::test_hooks::Peer::hold(&data, PEER);
    assert!(!win.close(&mut app));
    let from = Instant::now();
    let cmds = choose_while_waiting(&mut win, &mut app, true);
    assert!(cmds.contains(&Cmd::Close) && app.quit_anyway, "{cmds:?}");
    assert!(win.close(&mut app), "the window stays after “Quit anyway”");
    eframe_saves(&mut app);
    eframe::App::on_exit(&mut app);
    assert!(from.elapsed() < SOON, "the end waited for the lock: {:?}", from.elapsed());
    assert!(peer.holds());
    assert_eq!(fs::read(data.join("settings.json")).unwrap(), before, "written without the lock");
    peer.release("");
}

/// While a close waits for another program, "Quit anyway" is the word for all that quitting
/// then loses, so all of it is said: also what was said to the agent and could not be kept.
#[cfg(unix)]
#[test]
#[cfg_attr(not(feature = "timing-tests"), ignore = "depends on real time: cargo test --features timing-tests")]
fn a_close_that_waits_says_what_else_quitting_loses() {
    use notes_agent::stub::{Reply, Stub, openai};
    use std::os::unix::fs::PermissionsExt as _;
    let (_vault, data, mut app) = with_a_change_to_save("quit-lock-session");
    let _data = DataIn::new(&data);
    let answer = |text: &str| Reply::stream(openai::open() + &openai::text(text) + &openai::close("stop", 40, 6));
    let stub = Stub::start(vec![answer("One."), answer("Two.")]);
    notes_agent::agent_mut(&mut app.core).unwrap().configure(notes_agent::Endpoint { base_url: format!("{}/v1", stub.url), model: "stub-model".into(), ..notes_agent::Endpoint::default() }, "sk-test".into());
    let ask = |app: &mut App, text: &str| {
        app.run_cmd(Command::AgentSend { text: text.into(), note: None, line: None, selection: String::new() });
        let give_up = Instant::now() + std::time::Duration::from_secs(60);
        while notes_agent::agent(&app.core).unwrap().running() {
            app.core_call(|c, d| ((), c.tick(Instant::now(), d)), None);
            assert!(Instant::now() < give_up, "the turn did not end");
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        app.core_call(|c, d| ((), c.tick(Instant::now(), d)), None);
    };
    ask(&mut app, "First");
    // the session is kept; its next turn cannot be
    let sessions = fs::read_dir(data.join("agent-sessions")).unwrap().flatten().next().expect("the session was kept").path();
    fs::set_permissions(&sessions, fs::Permissions::from_mode(0o555)).unwrap();
    ask(&mut app, "Second");

    let mut win = Win::new();
    let peer = notes_core::test_hooks::Peer::hold(&data, PEER);
    assert!(!win.close(&mut app));
    assert!(app.quit_ask && app.quit_wait && app.quit_loss.sessions && app.quit_loss.settings, "{:?}", app.quit_loss);
    win.run(&mut app, vec![], false);
    assert!(win.says("Another program is writing the settings just now."), "{:?}", win.texts);
    assert!(win.says("What was said to the agent since its session was last kept could not be saved. Quitting now loses it."), "the notice does not say what its button loses: {:?}", win.texts);
    // said, and so agreed to: the window closes
    let cmds = choose_while_waiting(&mut win, &mut app, true);
    assert!(cmds.contains(&Cmd::Close) && app.quit_anyway, "{cmds:?}");
    fs::set_permissions(&sessions, fs::Permissions::from_mode(0o755)).unwrap();
    peer.release("");
}

/// A lock that is not let go of: after the time a save waits for one, the close is asked
/// about as any save that failed, with why; "Try again" waits anew, and closes once the
/// lock is free.
#[test]
#[cfg_attr(not(feature = "timing-tests"), ignore = "depends on real time: cargo test --features timing-tests")]
fn a_lock_never_let_go_is_asked_about_and_try_again_waits_anew() {
    let (vault, data, mut app) = with_a_change_to_save("quit-lock-long");
    let mut win = Win::new();
    let peer = notes_core::test_hooks::Peer::hold(&data, PEER);
    assert!(!win.close(&mut app));
    assert!(app.quit_wait);
    // (the clock of the frames, as the autosave reads it: past the time a save waits)
    AUTOSAVE_NOW.set(Some(Instant::now() + settings::LOCK_WAIT + std::time::Duration::from_secs(1)));
    win.idle(&mut app, 2);
    AUTOSAVE_NOW.set(None);
    assert!(app.quit_ask && !app.quit_wait, "the window waits for ever");
    assert_eq!(app.quit_settings.as_deref(), Some(settings::BUSY));
    assert!(app.shown_error().is_some_and(|e| e.starts_with("The settings could not be saved.") && e.contains(settings::BUSY)), "{:?}", app.shown_error());
    // (where the buttons of the question are: found on another window that asks the same,
    // since every close of this one waits anew)
    let at = {
        let (_vault, _data, mut other) = blocked_settings("quit-lock-long-buttons");
        let mut win = Win::new();
        assert!(!win.close(&mut other));
        win.quit_buttons(&mut other)
    };
    let cmds = win.choose(&mut app, at, Choice::TryAgain);
    assert!(cmds.contains(&Cmd::Close), "{cmds:?}");
    assert!(!win.close(&mut app));
    assert!(app.quit_ask && app.quit_wait && app.quit_settings.is_none());
    peer.release(THEIRS);
    let cmds = win.run(&mut app, vec![], false);
    assert!(cmds.contains(&Cmd::Close), "{cmds:?}");
    assert!(win.close(&mut app));
    assert_eq!(app.shown_error(), None, "the message of the failure stays though the settings are saved");
    assert!(both_saved(&vault, &data));
}

/// A vault with `A.md` changed here and by another program (a conflict: it gets a draft at
/// a close) and `Sub/N.md` changed here where it can be kept nowhere (its folder is gone,
/// and a file stands where its snapshots would go).
fn kept_nowhere(name: &str) -> (Vault, Vault, App) {
    let (vault, mut app) = Vault::open(name, &[("A.md", b"a")]);
    fs::create_dir(vault.0.join("Sub")).unwrap();
    fs::write(vault.0.join("Sub/N.md"), "n").unwrap();
    app.rescan();
    app.set_text(Path::new("A.md"), "mine".into());
    fs::write(vault.0.join("A.md"), "theirs").unwrap();
    app.flush();
    assert_eq!(app.core.vault.conflicts(), [Path::new("A.md")]);
    app.set_text(Path::new("Sub/N.md"), "typed".into());
    fs::remove_dir_all(vault.0.join("Sub")).unwrap();
    let snaps = app.core.vault.recovery_dir().unwrap();
    let _ = fs::remove_dir_all(&snaps);
    fs::create_dir_all(snaps.parent().unwrap()).unwrap();
    fs::write(&snaps, "").unwrap();
    app.error = None;
    (vault, Vault(snaps), app)
}

/// A close held back because an edit could be kept nowhere is asked about for as long as
/// that edit has no copy, not for as long as anything is pending: once the autosave writes
/// it (its folder is back), the question goes by itself, with its message, though the other
/// edit still waits for the answer to its conflict (it has its draft). The window then
/// closes with the next close, and the answer to the conflict is still the user's.
#[test]
fn a_close_held_for_an_edit_kept_nowhere_is_over_once_it_is_written() {
    let (vault, _snaps, mut app) = kept_nowhere("quit-nowhere");
    let mut win = Win::new();
    assert!(!win.close(&mut app));
    assert!(app.quit_ask && app.quit_settings.is_none());
    assert!(app.shown_error().is_some_and(|e| e.contains("“Sub/N.md” could not be saved anywhere")), "{:?}", app.shown_error());
    assert_eq!(fs::read_to_string(vault.0.join("A (unsaved draft).md")).unwrap(), "mine");
    win.idle(&mut app, 3);
    assert!(app.quit_ask, "the question went while the edit is kept nowhere");
    // the folder is back: the autosave writes the edit
    fs::create_dir(vault.0.join("Sub")).unwrap();
    crate::extras::review_tests::AUTOSAVE_NOW.set(Some(Instant::now() + std::time::Duration::from_secs(60)));
    win.idle(&mut app, 2);
    crate::extras::review_tests::AUTOSAVE_NOW.set(None);
    assert_eq!(fs::read_to_string(vault.0.join("Sub/N.md")).unwrap(), "typed");
    assert!(app.core.vault.dirty().contains_key(Path::new("A.md")), "the conflict was answered by itself");
    assert!(!app.quit_ask, "the question stays though every edit is kept");
    assert_eq!(app.shown_error(), None);
    win.overwrite(&mut app);
    assert_eq!(fs::read_to_string(vault.0.join("A.md")).unwrap(), "mine");
    assert!(win.close(&mut app));
}

/// A screenshot run writes no settings when its window closes (they are the user's, and it
/// changed them for its pictures), but an edit made in it is kept as always: where it
/// cannot be saved, in a copy; where it can be kept nowhere, the window stays and asks.
#[test]
fn a_screenshot_run_keeps_its_edits_and_writes_no_settings() {
    let (vault, snaps, mut app) = kept_nowhere("quit-shot");
    let data = vault.0.join(".data");
    app.core.store = Some(settings::Store::at(&data));
    app.shot = Some((vault.0.join("shot.png"), 0));
    assert_eq!(app.try_quit(), notes_core::app::Quit::Edits);
    assert!(app.quit_ask && app.core.vault.dirty().contains_key(Path::new("Sub/N.md")));
    assert_eq!(fs::read_to_string(vault.0.join("A (unsaved draft).md")).unwrap(), "mine");
    // the snapshots can be written: N goes into one, and the window closes
    fs::remove_file(&snaps.0).unwrap();
    assert_eq!(app.try_quit(), notes_core::app::Quit::Saved);
    assert!(!app.quit_ask);
    let kept = app.core.vault.spares().iter().find(|s| s.rel == Path::new("Sub/N.md")).expect("no copy of the edit").at.clone();
    assert_eq!(fs::read_to_string(kept).unwrap(), "typed");
    assert!(!data.join("settings.json").exists(), "a screenshot run wrote the settings");
}

/// The window's close with an edit that only the snapshots can take, while the folder of
/// its snapshots takes files and cannot be listed: a copy written there would be found by
/// no file recovery after a new start. The window stays and asks, the edit is held as it
/// was, and nothing is written there. Once the folder can be listed the window closes with
/// the edit in one copy, which a vault opened anew lists for the file and reads. (The same
/// keeping as the terminal's quit and stop: `Vault::keep_copies`.)
#[cfg(unix)]
#[test]
fn a_close_is_held_while_the_file_recovery_could_not_list_the_copy_of_an_edit() {
    use std::os::unix::fs::PermissionsExt;
    let (vault, mut app) = Vault::open("quit-unlisted", &[("A.md", b"a")]);
    fs::create_dir(vault.0.join("Sub")).unwrap();
    fs::write(vault.0.join("Sub/N.md"), "n").unwrap();
    app.rescan();
    let rel = Path::new("Sub/N.md");
    app.set_text(rel, "typed".into());
    fs::remove_dir_all(vault.0.join("Sub")).unwrap();
    let _ = fs::remove_dir_all(app.core.vault.recovery_dir().unwrap());
    let folder = app.core.vault.snap_dir(rel).unwrap();
    fs::create_dir_all(&folder).unwrap();
    let mode = |m: u32| fs::set_permissions(&folder, fs::Permissions::from_mode(m)).unwrap();
    let held = |dir: &Path| fs::read_dir(dir).unwrap().count();
    app.error = None;
    let mut win = Win::new();
    mode(0o300);
    // (not so for a user who may read every folder: then the copy is kept and found, as below)
    if fs::read_dir(&folder).is_err() {
        for round in 0..2 {
            assert!(!win.close(&mut app), "{round}");
            assert!(app.quit_ask && app.quit_settings.is_none(), "{round}");
            assert!(app.shown_error().is_some_and(|e| e.contains("“Sub/N.md” could not be saved anywhere")), "{:?}", app.shown_error());
            assert!(app.core.vault.spares().is_empty() && app.core.vault.dirty().contains_key(rel), "{round}");
            assert_eq!(app.core.vault.note(rel).unwrap().text, "typed", "{round}");
            // (as on leaving the vault or the screenshot run: `stash_draft`)
            assert!(!app.stash_draft(), "{round}");
        }
        mode(0o755);
        assert_eq!(held(&folder), 0, "written where no one would find it");
    }
    mode(0o755);
    assert!(win.close(&mut app), "{:?}", app.shown_error());
    let [spare] = app.core.vault.spares() else { panic!("{:?}", app.core.vault.spares()) };
    assert!(!spare.draft && spare.at.parent() == Some(&folder) && held(&folder) == 1, "{spare:?}");
    assert_eq!(app.core.vault.note(rel).unwrap().text, "typed");
    // a new start: listed for the file, and read
    let again = notes_core::vault::Vault::open(vault.0.clone());
    let files = again.snapshot_files();
    assert!(matches!(&files[..], [e] if e.dests == [rel] && !e.legacy), "{files:?}");
    let snaps = again.snapshots(rel);
    assert_eq!((snaps[0].path.clone(), notes_core::snapshots::read_snap(&snaps[0].path).unwrap()), (spare.at.clone(), "typed".to_string()));
    let _ = fs::remove_dir_all(app.core.vault.recovery_dir().unwrap());
}

/// A vault with the notes `files` (each in a folder of its own), where neither the settings
/// (a folder has their lock file's name) nor a snapshot (a file stands where the vault's
/// would go) can be written: an edit a save cannot write has a draft next to its file to
/// go to, and nothing else.
fn drafts_only(name: &str, files: &[&str]) -> (Vault, Vault, PathBuf, App) {
    let (vault, mut app) = Vault::open(name, &[]);
    for f in files {
        fs::create_dir_all(vault.0.join(f).parent().unwrap()).unwrap();
        fs::write(vault.0.join(f), "original").unwrap();
    }
    app.rescan();
    let data = vault.0.join(".data");
    app.core.store = Some(settings::Store::at(&data));
    fs::create_dir_all(data.join("settings.json.lock")).unwrap();
    let snaps = app.core.vault.recovery_dir().unwrap();
    let _ = fs::remove_dir_all(&snaps);
    fs::create_dir_all(snaps.parent().unwrap()).unwrap();
    fs::write(&snaps, "").unwrap();
    (vault, Vault(snaps), data, app)
}

/// The note `rel` changed here (to `mine`) and by another program: a conflict that waits
/// for its answer. A close keeps such an edit in a draft next to the file.
fn conflict_on(app: &mut App, vault: &Vault, rel: &str, mine: &str) {
    app.set_text(Path::new(rel), mine.into());
    fs::write(vault.0.join(rel), "theirs").unwrap();
    app.flush();
    assert!(app.core.vault.conflicts().contains(&PathBuf::from(rel)));
    app.error = None;
}

/// The folder `dir` moved aside, and a file put where it was: nothing can be written into
/// it by its path. Where it is now.
fn away(dir: &Path) -> PathBuf {
    let moved = dir.with_file_name(format!("{} (moved aside)", dir.file_name().unwrap().to_string_lossy()));
    fs::rename(dir, &moved).unwrap();
    fs::write(dir, "a file where the folder was").unwrap();
    moved
}

fn back(dir: &Path, moved: &Path) {
    fs::remove_file(dir).unwrap();
    fs::rename(moved, dir).unwrap();
}

const KEPT_NOWHERE: &str = "Some changes could not be saved, neither in the vault nor as a draft.";
const NO_SETTINGS: &str = "The settings and the open tabs could not be saved.";

/// "Quit anyway" on a question that is about the settings gives up the settings and the
/// tabs, and no note. Here the edit of `Sub/N.md` (it waits for the answer to a conflict)
/// had its draft when the question was drawn; by the click the draft is gone, and no other
/// can be written. The click, on the button where it is drawn, closes nothing: the window
/// stays, holds the edit, and asks about the note by its name. With the
/// folder back, "Try again" keeps the edit in a new draft, the question is about the
/// settings alone again, and "Quit anyway" closes: the draft is on disk.
#[test]
fn quit_anyway_for_the_settings_gives_up_no_note_that_lost_its_copy_since() {
    let (vault, _snaps, data, mut app) = drafts_only("quit-consent-settings", &["Sub/N.md"]);
    conflict_on(&mut app, &vault, "Sub/N.md", "mine");
    let mut win = Win::new();
    assert!(!win.close(&mut app));
    win.idle(&mut app, 2);
    assert!(app.quit_ask && app.quit_settings.is_some());
    assert!(win.says(NO_SETTINGS) && !win.says(KEPT_NOWHERE) && !win.names("Sub/N.md"), "{:?}", win.texts);
    let draft = vault.0.join("Sub/N (unsaved draft).md");
    assert_eq!(fs::read_to_string(&draft).unwrap(), "mine");
    // the copy goes, and no other can be made
    fs::remove_file(&draft).unwrap();
    let moved = away(&vault.0.join("Sub"));
    let cmds = win.press(&mut app, "Quit anyway");
    assert!(!cmds.contains(&Cmd::Close) && !app.quit_anyway, "closed without the edit of a note the question did not name: {cmds:?}");
    assert!(app.quit_ask && app.core.vault.note(Path::new("Sub/N.md")).unwrap().text == "mine");
    win.idle(&mut app, 2);
    assert!(win.says(KEPT_NOWHERE) && win.names("Sub/N.md") && win.says(NO_SETTINGS), "{:?}", win.texts);
    // the folder is back: tried again, the edit has its draft, and the settings alone are asked about
    back(&vault.0.join("Sub"), &moved);
    let cmds = win.press(&mut app, "Try again");
    assert!(cmds.contains(&Cmd::Close), "{cmds:?}");
    assert!(!win.close(&mut app));
    win.idle(&mut app, 2);
    assert!(win.says(NO_SETTINGS) && !win.says(KEPT_NOWHERE) && !win.names("Sub/N.md"), "{:?}", win.texts);
    let cmds = win.press(&mut app, "Quit anyway");
    assert!(cmds.contains(&Cmd::Close) && app.quit_anyway, "{cmds:?}");
    assert!(win.close(&mut app), "the window stays after “Quit anyway”");
    // (eframe's last save and the end of the app)
    app.core_call(|c, d| ((), c.save_in_background(d)), None);
    eframe::App::on_exit(&mut app);
    assert_eq!((fs::read_to_string(&draft).unwrap(), fs::read_to_string(vault.0.join("Sub/N.md")).unwrap()), ("mine".to_string(), "theirs".to_string()));
    assert!(!data.join("settings.json").exists());
}

/// "Quit anyway" gives up the files the question named, and no other, though the loss is
/// of the same kind: asked about `One/A.md` (kept nowhere) while `Two/B.md` was safe in
/// its draft, and by the click A can be saved and B has lost its copy. The click saves A
/// and closes nothing; the question then names B. A click whose button went down before
/// that was drawn (the second of a double click) is no answer to it; one made on the
/// question as it stands is the user's word.
#[test]
fn quit_anyway_gives_up_only_the_files_the_question_named() {
    let (vault, _snaps, data, mut app) = drafts_only("quit-consent-files", &["One/A.md", "Two/B.md"]);
    fs::remove_dir(data.join("settings.json.lock")).unwrap();
    conflict_on(&mut app, &vault, "Two/B.md", "b mine");
    app.set_text(Path::new("One/A.md"), "a mine".into());
    let one = away(&vault.0.join("One"));
    let mut win = Win::new();
    assert!(!win.close(&mut app));
    win.idle(&mut app, 2);
    assert!(app.quit_ask && app.quit_settings.is_none());
    assert!(win.says(KEPT_NOWHERE) && win.names("One/A.md") && !win.names("Two/B.md") && !win.says(NO_SETTINGS), "{:?}", win.texts);
    let draft = vault.0.join("Two/B (unsaved draft).md");
    assert_eq!(fs::read_to_string(&draft).unwrap(), "b mine");
    back(&vault.0.join("One"), &one);
    fs::remove_file(&draft).unwrap();
    let two = away(&vault.0.join("Two"));
    let cmds = win.press(&mut app, "Quit anyway");
    assert!(!cmds.contains(&Cmd::Close) && !app.quit_anyway && app.quit_ask, "closed without the edit of a file the question did not name: {cmds:?}");
    assert_eq!(fs::read_to_string(vault.0.join("One/A.md")).unwrap(), "a mine", "what could be saved by now was not");
    assert_eq!(app.core.vault.note(Path::new("Two/B.md")).unwrap().text, "b mine");
    // a second click right behind the first (a double click): its button goes down before
    // any frame drew the question as it stands now, on the same button in the same place.
    // It answers nothing.
    let at = win.button("Quit anyway");
    let button = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    let mut cmds = win.run(&mut app, vec![button(true)], false);
    assert!(win.names("Two/B.md") && win.button("Quit anyway") == at, "{:?}", win.texts);
    cmds.extend(win.run(&mut app, vec![button(false)], false));
    assert!(!cmds.contains(&Cmd::Close) && !app.quit_anyway && app.quit_ask, "answered by a click that began before the question was drawn: {cmds:?}");
    win.idle(&mut app, 2);
    assert!(win.says(KEPT_NOWHERE) && win.names("Two/B.md") && !win.names("One/A.md"), "{:?}", win.texts);
    // the answer to that question is the user's word for B; the tabs are saved as the window closes
    let cmds = win.press(&mut app, "Quit anyway");
    assert!(cmds.contains(&Cmd::Close) && app.quit_anyway, "{cmds:?}");
    assert!(win.close(&mut app));
    back(&vault.0.join("Two"), &two);
    assert_eq!(fs::read_to_string(vault.0.join("Two/B.md")).unwrap(), "theirs");
    assert!(fs::read_to_string(data.join("settings.json")).unwrap().contains("Welcome.md"), "the tabs were not saved because an edit could not be");
}

/// Forty files whose changes can be kept nowhere: the question names them (the list
/// scrolls), and its buttons stay in the window, where they can be clicked. "Quit anyway"
/// on that question is the user's word for all of them.
#[test]
fn the_question_keeps_its_buttons_in_the_window_however_many_files_are_lost() {
    let files: Vec<String> = (0..40).map(|i| format!("Sub/N{i:02}.md")).collect();
    let (vault, _snaps, data, mut app) = drafts_only("quit-many-files", &files.iter().map(String::as_str).collect::<Vec<_>>());
    fs::remove_dir(data.join("settings.json.lock")).unwrap();
    for f in &files {
        app.set_text(Path::new(f), "mine".into());
    }
    let moved = away(&vault.0.join("Sub"));
    let mut win = Win::new();
    assert!(!win.close(&mut app));
    win.idle(&mut app, 2);
    assert_eq!(app.quit_loss.edits.len(), 40);
    assert!(win.says(KEPT_NOWHERE) && win.names("Sub/N00.md"), "{:?}", win.texts);
    for label in ["Stay", "Try again", "Quit anyway"] {
        let at = win.button(label);
        assert!(at.y > 0.0 && at.y < 780.0, "“{label}” is not in the window: {at:?}");
    }
    let cmds = win.press(&mut app, "Quit anyway");
    assert!(cmds.contains(&Cmd::Close) && app.quit_anyway, "{cmds:?}");
    assert!(win.close(&mut app));
    back(&vault.0.join("Sub"), &moved);
    assert_eq!(fs::read_to_string(vault.0.join("Sub/N00.md")).unwrap(), "original");
}

/// A close keeps an edit that cannot be saved where the user finds it again, as the
/// terminal's quit does (`Vault::keep_copies`). A folder that takes files and cannot be
/// listed would take a draft and never show it in the file tree: none is written there,
/// and the edit goes to the snapshots, where a window opened anew lists it for the file
/// and Restore puts it into the note. Where the snapshots take nothing either, the close is
/// held and the edit stays.
#[cfg(unix)]
#[test]
fn a_close_writes_no_draft_into_a_folder_that_hides_it() {
    use std::os::unix::fs::PermissionsExt;
    let (vault, mut app) = Vault::open("quit-unshown-draft", &[("A.md", b"a")]);
    let sub = vault.0.join("Sub");
    fs::create_dir(&sub).unwrap();
    fs::write(sub.join("N.md"), "n").unwrap();
    app.rescan();
    let rel = Path::new("Sub/N.md");
    app.set_text(rel, "mine".into());
    fs::write(sub.join("N.md"), "theirs").unwrap();
    app.flush();
    assert_eq!(app.core.vault.conflicts(), [rel]);
    let snaps = app.core.vault.recovery_dir().unwrap();
    let _ = fs::remove_dir_all(&snaps);
    let _cleanup = Vault(snaps.clone());
    let mode = |m: u32| fs::set_permissions(&sub, fs::Permissions::from_mode(m)).unwrap();
    let names = |dir: &Path| -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        names.sort();
        names
    };
    app.error = None;
    let mut win = Win::new();
    mode(0o300);
    // (not so for a user who may read every folder: then the draft is found, and is the copy)
    if fs::read_dir(&sub).is_err() {
        // neither a draft that is shown nor a snapshot: held, and said
        fs::create_dir_all(snaps.parent().unwrap()).unwrap();
        fs::write(&snaps, "").unwrap();
        assert!(!win.close(&mut app));
        assert!(app.quit_ask && app.shown_error().is_some_and(|e| e.contains("“Sub/N.md” could not be saved anywhere")), "{:?}", app.shown_error());
        assert!(app.core.vault.spares().is_empty() && app.core.vault.dirty().contains_key(rel));
        assert!(!app.stash_draft());
        fs::remove_file(&snaps).unwrap();
        // the snapshots take it: the window closes
        app.quit_ask = false;
        assert!(win.close(&mut app), "{:?}", app.shown_error());
        assert!(matches!(app.core.vault.spares(), [s] if !s.draft && s.rel == rel && s.text == "mine"), "{:?}", app.core.vault.spares());
        mode(0o755);
        assert_eq!(names(&sub), ["N.md"], "a draft written where no one would find it");
        // a window opened anew: listed for the file, and put back by Restore
        drop(app);
        let mut app = App::new();
        assert!(app.open_vault(vault.0.clone()));
        *app.core.vault.watch_mut() = None;
        let files = app.snapshot_files();
        let line = super::recovery_identity::entry(&files, "Sub/N.md").clone();
        let kept = app.core.vault.snapshots(rel);
        assert_eq!((kept.len(), fs::read_to_string(&kept[0].path).unwrap().as_str()), (1, "mine"));
        super::recovery_identity::restore_in_picker(&mut app, &line.id, kept[0].ts);
        assert_eq!(fs::read_to_string(sub.join("N.md")).unwrap(), "mine");
    }
    mode(0o755);
}

/// One folder is one vault in the window as in the terminal: a folder chosen, followed by
/// a link or started on under another spelling (`Vault/Sub/..`, a link to it) is the vault
/// the window knows, under the path it knows it by, with its tabs and its snapshots, one of
/// which Restore puts into the note. No second vault is known afterwards, and what was
/// kept under the spelling by an earlier version is listed with the vault's own.
#[test]
fn a_vault_opened_by_another_spelling_is_the_vault_the_window_knows() {
    let (root, v, data, _) = last_run("alias-window");
    let _data = DataIn::new(&data);
    fs::create_dir(v.join("Sub")).unwrap();
    let other = root.0.join("Else");
    fs::create_dir(&other).unwrap();
    fs::write(other.join("E.md"), "e").unwrap();
    let app = started(&data);
    let _cleanup = Vault(app.core.vault.recovery_dir().unwrap());
    SNAP_SECOND.set(Some(100));
    let kept = app.core.vault.snap_new(Path::new("B.md"), b"B as it was").unwrap();
    SNAP_SECOND.set(None);
    drop(app);
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut spellings = vec![v.join("Sub/..")];
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&v, root.0.join("Link")).unwrap();
        spellings.push(root.0.join("Link"));
    }
    // what an earlier version kept when it was opened by the first spelling
    let mut earlier = notes_core::vault::Vault::default();
    earlier.reset(spellings[0].clone());
    let _cleanup_alias = Vault(earlier.recovery_dir().unwrap());
    SNAP_SECOND.set(Some(200));
    let under_alias = earlier.snap_new(Path::new("B.md"), b"B under the other spelling").unwrap();
    SNAP_SECOND.set(None);
    assert_ne!(under_alias.parent(), kept.parent());

    for alias in &spellings {
        let why = alias.display().to_string();
        fs::write(v.join("B.md"), "B.md").unwrap();
        let mut app = started(&data);
        assert!(app.core.is_open(alias), "{why}");
        // chosen while another vault is open (the folder dialog, the switcher, a link)
        assert!(app.switch_vault(other.clone()), "{why}");
        assert!(app.switch_vault(alias.clone()), "{why}");
        *app.core.vault.watch_mut() = None;
        assert_eq!(app.core.vault.root, Some(v.clone()), "{why}");
        assert_eq!(app.core.vaults.iter().filter(|known| **known != other).collect::<Vec<_>>(), [&v], "{why}");
        let shown: Vec<Tab> = app.core.ws.tabs.iter().map(|t| t.tab.clone()).collect();
        assert_eq!((shown, app.current()), (vec![Tab::Note("A.md".into()), Tab::Note("B.md".into())], Some("B.md".into())), "{why}");
        // its snapshots: its own, and (by the spelling it was asked for) the earlier version's
        let files = app.snapshot_files();
        let line = super::recovery_identity::entry(&files, "B.md").clone();
        let snaps: Vec<i64> = app.core.vault.snapshots(Path::new("B.md")).iter().map(|s| s.ts).collect();
        // (found by the first spelling, it is the vault's from then on, however it is asked for)
        assert_eq!(snaps, [200, 100], "{why}");
        super::recovery_identity::restore_in_picker(&mut app, &line.id, 100);
        assert_eq!(fs::read_to_string(v.join("B.md")).unwrap(), "B as it was", "{why}: {:?}", app.error);
        super::recovery_identity::restore_in_picker(&mut app, &line.id, 200);
        assert_eq!(fs::read_to_string(v.join("B.md")).unwrap(), "B under the other spelling", "{why}: {:?}", app.error);
        assert!(kept.exists() && under_alias.exists(), "{why}");
        assert_eq!(fs::read_to_string(&under_alias).unwrap(), "B under the other spelling", "{why}");
    }
}

/// What was found to be the vault's by opening it under another spelling is the vault's
/// when the window starts again as ever: the history an earlier version kept under that
/// spelling is listed with the vault's own, also a snapshot of the very second one of the
/// vault's own has. Each has its row in the list, and the row clicked is the one shown and
/// restored. Neither history is changed.
#[test]
fn a_history_found_by_another_spelling_is_there_when_the_window_starts_again() {
    let (_root, v, data, _) = last_run("alias-restart");
    let _data = DataIn::new(&data);
    fs::create_dir(v.join("Sub")).unwrap();
    let alias = v.join("Sub/..");
    let b = Path::new("B.md");
    let app = started(&data);
    SNAP_SECOND.set(Some(100));
    let own = app.core.vault.snap_new(b, b"B of the vault's own history").unwrap();
    drop(app);
    let mut earlier = notes_core::vault::Vault::default();
    earlier.reset(alias.clone());
    let other = earlier.snap_new(b, b"B of the other history").unwrap();
    SNAP_SECOND.set(None);
    assert_ne!(own.parent(), other.parent());
    let listed = |app: &App| -> Vec<PathBuf> { app.core.vault.snapshots(b).into_iter().map(|s| s.path).collect() };

    // the window as ever: the vault's own
    let app = started(&data);
    assert_eq!(listed(&app), std::slice::from_ref(&own));
    drop(app);
    // the vault chosen by the other spelling (the folder dialog, a link), and the window closed
    let mut app = started(&data);
    assert!(app.switch_vault(alias.clone()));
    *app.core.vault.watch_mut() = None;
    assert_eq!((app.core.vault.root.clone(), listed(&app)), (Some(v.clone()), vec![own.clone(), other.clone()]));
    let mut win = Win::new();
    win.idle(&mut app, 2);
    assert!(win.close(&mut app), "{:?}", app.shown_error());
    eframe::App::on_exit(&mut app);
    drop(app);

    // started again as ever, twice: both rows, each its own file with its own text
    let label = fmt_ts(100);
    for round in 0..2 {
        let mut app = started(&data);
        assert_eq!((app.core.vault.root.clone(), app.core.vaults.clone(), listed(&app)), (Some(v.clone()), vec![v.clone()], vec![own.clone(), other.clone()]), "{round}");
        let ctx = egui::Context::default();
        for (row, path, text) in [(format!("{label} (2)"), &other, "B of the other history"), (label.clone(), &own, "B of the vault's own history")] {
            assert!(click_label(&ctx, &row, |ui| app.recovery_ui(ui, &md::pal(false))), "{round}: no row “{row}”");
            assert_eq!(app.recovery_sel.as_ref().and_then(|(_, snap)| snap.as_ref()), Some(path), "{round}: {row}");
            assert!(frame(&ctx, vec![], text, &mut |ui| app.recovery_ui(ui, &md::pal(false))).is_some(), "{round}: the text of “{row}” is not shown");
            assert!(click_label(&ctx, i18n::tr("Restore"), |ui| app.recovery_ui(ui, &md::pal(false))), "{round}: {row}");
            assert_eq!(fs::read_to_string(v.join(b)).unwrap(), text, "{round}: {row}: {:?}", app.error);
        }
        let mut win = Win::new();
        assert!(win.close(&mut app), "{round}: {:?}", app.shown_error());
        eframe::App::on_exit(&mut app);
    }
    assert_eq!((fs::read_to_string(&own).unwrap().as_str(), fs::read_to_string(&other).unwrap().as_str()), ("B of the vault's own history", "B of the other history"));
}

/// A vault the settings know by a link (an earlier version left them so: its tabs and its
/// snapshots under the link's path) is the folder the link led to when the window opened
/// it. An edit that waits while the link is pointed at another folder, whose file holds the
/// very text this one held, is saved into the first folder when the window closes; the
/// other folder is not written to. Started again, the window is in the other folder, which
/// has none of the first one's tabs and snapshots; the first one has them, opened by its
/// own path.
#[cfg(unix)]
#[test]
fn a_window_on_a_vault_known_by_a_link_saves_into_the_folder_it_opened() {
    use notes_core::vaults::real;
    let (root, v, data, _) = last_run("link-window");
    let _data = DataIn::new(&data);
    let (two, link) = (root.0.join("Two"), root.0.join("Chosen"));
    fs::create_dir(&two).unwrap();
    for f in ["Welcome.md", "A.md", "B.md", "C.md"] {
        fs::write(two.join(f), f).unwrap();
    }
    let point = |to: &Path| {
        let _ = fs::remove_file(&link);
        std::os::unix::fs::symlink(to, &link).unwrap();
    };
    point(&v);
    let mut store = settings::Store::at(&data);
    let (mut s, _) = store.load();
    (s.vault, s.vaults, s.recent) = (Some(link.clone()), vec![link.clone()], vec![]);
    s.sessions = [(link.clone(), "1\nlive\tA.md\nlive\tB.md".to_string())].into();
    assert!(store.save(&s).unwrap());
    let b = Path::new("B.md");
    let mut earlier = notes_core::vault::Vault::default();
    earlier.reset(link.clone());
    SNAP_SECOND.set(Some(100));
    let kept = earlier.snap_new(b, b"B as it was").unwrap();
    SNAP_SECOND.set(None);
    let tabs = |app: &App| -> Vec<Tab> { app.core.ws.tabs.iter().map(|t| t.tab.clone()).collect() };
    let both = vec![Tab::Note("A.md".into()), Tab::Note("B.md".into())];

    let mut app = started(&data);
    assert_eq!((app.core.vault.root.clone(), app.core.vault.folder().map(Path::to_path_buf)), (Some(link.clone()), real(&v)));
    assert_eq!((tabs(&app), app.core.vault.snapshots(b).into_iter().map(|s| s.path).collect::<Vec<_>>()), (both.clone(), vec![kept.clone()]));
    app.set_text(b, "typed in the first folder".into());
    point(&two);
    let mut win = Win::new();
    win.idle(&mut app, 2);
    assert!(win.close(&mut app), "{:?}", app.shown_error());
    eframe::App::on_exit(&mut app);
    assert_eq!((fs::read_to_string(v.join(b)).unwrap().as_str(), fs::read_to_string(two.join(b)).unwrap().as_str()), ("typed in the first folder", "B.md"));
    drop(app);

    // started again: the link is the other folder, a vault of its own
    let mut app = started(&data);
    assert_eq!((app.core.vault.root.clone(), app.core.vault.folder().map(Path::to_path_buf)), (real(&two), real(&two)));
    assert_eq!(tabs(&app), [Tab::Note("Welcome.md".into())], "the tabs of the first folder");
    assert!(app.core.vault.snapshots(b).is_empty() && app.snapshot_files().is_empty(), "the history of the first folder");
    // the first folder, chosen by its own path: its tabs, and its history
    assert!(app.switch_vault(v.clone()));
    *app.core.vault.watch_mut() = None;
    assert_eq!((app.core.vault.root.clone(), tabs(&app)), (Some(v.clone()), both));
    let snaps = app.core.vault.snapshots(b);
    assert!(!snaps.is_empty() && snaps.iter().all(|s| s.path.parent() == kept.parent()), "{:?}", snaps.iter().map(|s| &s.path).collect::<Vec<_>>());
    assert_eq!(fs::read_to_string(two.join(b)).unwrap(), "B.md");
}

// The two independent audit tests of the review of this package, as they were handed over.
#[cfg(unix)]
fn supervisor_alias_navigation(id:&str, via_url:bool) {
    let (root, one, data, _) = last_run(id);
    let _data = DataIn::new(&data);
    let two=root.0.join("Second");
    fs::create_dir(&two).unwrap();
    fs::write(two.join("C.md"),"different note in other vault").unwrap();
    let link=root.0.join("Chosen");
    std::os::unix::fs::symlink(&one,&link).unwrap();
    let mut store=settings::Store::at(&data);
    let (mut s,_)=store.load();
    s.vault=Some(link.clone()); s.vaults=vec![link.clone()]; s.sessions.clear(); s.recent.clear();
    store.save(&s).unwrap();
    let mut app=started(&data);
    app.run_cmd(notes_core::command::Command::Open{rel:"C.md".into(),new_tab:true});
    let recent=app.core.ws.recent[0].clone();
    let ctx=egui::Context::default();
    let url=app.uri_for(Path::new("C.md"));
    fs::remove_file(&link).unwrap();
    std::os::unix::fs::symlink(&two,&link).unwrap();
    if via_url {app.handle_uri(&url,&ctx)} else {
        let mut acts=vec![];
        app.menu_command(&format!("recent:{}",notes_core::paths::path_text(&recent)),&ctx,&mut acts);
        for act in acts {app.apply(act,&ctx);}
    }
    assert_eq!(app.core.vault.folder(),Some(one.as_path()),"navigation switched to other vault");
}
#[test]
#[cfg(unix)]
fn audit_recent_after_alias_moves(){supervisor_alias_navigation("sup-recent-alias",false);}
#[test]
#[cfg(unix)]
fn audit_uri_after_alias_moves(){supervisor_alias_navigation("sup-url-alias",true);}
