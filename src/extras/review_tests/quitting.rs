//! Closing the window, by every way that leads there (the system's close, Quit in the menu,
//! "Try again"), frame by frame as eframe runs them, with the buttons of the question clicked
//! where they are drawn: the question is asked only while something is unsaved, an answer is
//! final, and a window that stays holds every edit and conflict it held.
use super::merge_and_move::{BOARD, board};
use super::*;
use egui::ViewportCommand as Cmd;
use notes_core::vault::Effect;

/// The window as eframe runs it: frames with input, and what each asks of the system.
struct Win {
    ctx: egui::Context,
    frame: eframe::Frame,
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
        Win { ctx: egui::Context::default(), frame: eframe::Frame::_new_kittest() }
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
        out.viewport_output.values().flat_map(|v| v.commands.clone()).collect()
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

/// The message that the settings could not be saved goes once they are; a message about
/// something else stays.
#[test]
fn the_settings_written_end_only_their_own_message() {
    let (_vault, mut app) = Vault::open("quit-other-error", &[("N.md", b"n")]);
    app.take_in(vec![Effect::Error { msg: format!("{} (x)", crate::i18n::tr("The settings could not be saved.")), file: None }], None);
    app.take_in(vec![Effect::SettingsWritten], None);
    assert_eq!(app.shown_error(), None);
    app.take_in(vec![Effect::Error { msg: "Something else failed.".into(), file: None }, Effect::SettingsWritten], None);
    assert_eq!(app.shown_error().as_deref(), Some("Something else failed."));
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
