//! Starting and leaving, as far as the settings go: a start that changes nothing has nothing
//! to save, the message about settings that could not be written is over when they are
//! (whatever the language is by then), and a quit never waits for another program that is
//! writing the settings, while that program holds the real lock (`test_hooks::Peer`).
use super::*;
use notes_core::app::{Quit, SETTINGS_RETRY};
use notes_core::command::Command;
use notes_core::settings::{self, Pref, Settings, Store};
use notes_core::test_hooks::Peer;
use std::path::Path;
use std::time::{Duration, Instant};

/// No save can write the settings in `data`: a folder has the lock file's name.
fn block(data: &Path) {
    let lock = data.join("settings.json.lock");
    let _ = fs::remove_file(&lock);
    fs::create_dir_all(&lock).unwrap();
}

fn unblock(data: &Path) {
    fs::remove_dir(data.join("settings.json.lock")).unwrap();
}

/// The app started as the program starts it (`term::begin`: the settings of the last run,
/// the vault open last with its tabs), a terminal of 90×22 taken without fail.
fn start() -> App {
    let (_, mut app, warning) = crate::term::begin(None, || {}, || Ok(((), (90, 22)))).unwrap();
    assert_eq!(warning, None);
    *app.core.vault.watch_mut() = None;
    app.theme = Theme { color: false };
    app
}

/// A vault of four notes and the settings of a last run in it: two tabs (B the active one)
/// and three recent files. The recent files as saved.
fn last_run(name: &str) -> (Dir, Vec<PathBuf>) {
    let d = Dir::new(name);
    let v = d.vault();
    for f in ["Welcome.md", "A.md", "B.md", "C.md"] {
        fs::write(v.join(f), f).unwrap();
    }
    let recent = ["B.md", "C.md", "A.md"].map(|f| v.join(f)).to_vec();
    let mut s = Settings::default();
    s.vault = Some(v.clone());
    s.vaults = vec![v.clone()];
    s.sessions.insert(v, "1\nlive\tA.md\nlive\tB.md".into());
    s.recent = recent.clone();
    Store::at(d.0.join("data")).save(&s).unwrap();
    (d, recent)
}

/// Started and left at once, nothing done in between: the tabs of the last run are back,
/// the recent files are the ones of the last run in their order (no tab that came back and
/// no note the vault showed first was opened anew), and `q` leaves without a word. It has
/// nothing to save, and so asks for no lock: it leaves where no save could be made.
#[test]
fn a_start_left_at_once_saves_nothing_and_keeps_the_recent_files() {
    let (d, recent) = last_run("quit-no-op");
    let file = d.0.join("data/settings.json");
    let before = fs::read(&file).unwrap();
    block(&d.0.join("data"));
    for round in 0..2 {
        let mut app = start();
        let s = screen(&app);
        assert!(s.lines().next().is_some_and(|tabs| tabs.contains("A │ B") && !tabs.contains("Welcome")) && s.contains("B.md"), "{round}: {s}");
        assert_eq!(app.core.ws.recent, recent, "the start changed the recent files ({round})");
        typ(&mut app, "q");
        assert!(app.quit && app.quit_ask.is_none() && app.msg.is_none(), "{round}: held for {:?}, {:?}", app.quit_ask, app.msg);
        assert_eq!(fs::read(&file).unwrap(), before, "{round}");
    }
}

/// What the user does after the start is saved as ever: a note opened is the newest recent
/// file and a tab of the next start, a preference changed is in the settings. Where that
/// cannot be written, the quit is held for it and says why.
#[test]
fn what_is_done_after_the_start_is_saved_and_holds_the_quit() {
    let (d, recent) = last_run("quit-after-start");
    let (v, data) = (d.vault(), d.0.join("data"));
    let before = fs::read(data.join("settings.json")).unwrap();
    block(&data);
    // a note opened from the tree (Welcome, the last row)
    let mut app = start();
    typ(&mut app, "<Tab>G<Enter>");
    assert_eq!(app.core.ws.current().as_deref(), Some(Path::new("Welcome.md")));
    let opened: Vec<PathBuf> = std::iter::once(v.join("Welcome.md")).chain(recent.clone()).collect();
    assert_eq!(app.core.ws.recent, opened);
    typ(&mut app, "q");
    assert!(!app.quit && app.quit_ask == Some(Quit::Settings), "{:?}", app.quit_ask);
    assert!(screen(&app).contains("Not quit: not all could be saved") && screen(&app).contains("The settings could not be saved."), "{}", screen(&app));
    assert_eq!(fs::read(data.join("settings.json")).unwrap(), before);
    unblock(&data);
    typ(&mut app, "q");
    assert!(app.quit);
    let (s, _) = Store::at(&data).load();
    assert_eq!((s.recent, s.sessions.get(&v).map(String::as_str)), (opened.clone(), Some("1\nlive\tA.md\nlive\tWelcome.md")));
    // the next start has it, and has nothing to save again
    block(&data);
    let mut app = start();
    assert_eq!(app.core.ws.recent, opened);
    typ(&mut app, "q");
    assert!(app.quit);

    // a preference changed: told at once where it cannot be saved, and the quit is held
    let mut app = start();
    app.run(Command::SetPref(Pref::SmartQuotes(true)));
    assert!(app.msg.as_ref().is_some_and(|m| m.error && m.settings), "{:?}", app.msg);
    typ(&mut app, "q");
    assert!(!app.quit && app.quit_ask == Some(Quit::Settings));
    unblock(&data);
    typ(&mut app, "q");
    assert!(app.quit && Store::at(&data).load().0.smart_quotes);
}

/// `last_run`, with more in the settings than a start can show now: a known vault and a
/// recent file on a drive that is not plugged in, and `tabs` as the saved tabs of the
/// vault (none: settings an earlier version left, which saved no tabs for it).
fn last_run_with_more_than_is_there(name: &str, tabs: Option<&str>) -> (Dir, Vec<PathBuf>) {
    let (d, recent) = last_run(name);
    let (v, away) = (d.vault(), d.0.join("Unplugged"));
    let mut store = Store::at(d.0.join("data"));
    let (mut s, _) = store.load();
    s.vaults = vec![v.clone(), away.clone()];
    s.recent = vec![recent[0].clone(), away.join("Far.md"), recent[1].clone(), recent[2].clone(), v.join("Gone.md")];
    s.sessions.insert(away, "0\nlive\tFar.md".into());
    match tabs {
        Some(t) => s.sessions.insert(v, t.into()),
        None => s.sessions.remove(&v),
    };
    assert!(store.save(&s).unwrap());
    (d, recent)
}

/// What a start leaves out of what it shows is not the user's doing, and nothing to save: a
/// recent file and a vault that are not there now, a saved tab whose note is gone, the
/// first note shown where no tabs were saved. The settings are a file that can be read, no
/// save can be made (the lock cannot be had), and `q` right after the start leaves without
/// a word, at each of two starts; the file holds the bytes it held. So does an app that is
/// ended from outside, and says nothing was left unsaved.
#[test]
fn a_start_that_shows_less_than_the_settings_hold_is_left_without_a_save() {
    // (the saved tabs, and the tab strip a start shows of them)
    for (i, (saved, strip)) in [(Some("2\nlive\tA.md\nlive\tGone.md\nlive\tB.md"), "A │ B"), (None, "Welcome")].into_iter().enumerate() {
        let (d, recent) = last_run_with_more_than_is_there(&format!("quit-shows-less-{i}"), saved);
        let data = d.0.join("data");
        let file = data.join("settings.json");
        let before = fs::read(&file).unwrap();
        block(&data);
        for round in 0..3 {
            let mut app = start();
            let s = screen(&app);
            assert!(s.lines().next().is_some_and(|tabs| tabs.contains(strip) && !tabs.contains("Gone")), "{i} {round}: {s}");
            // shown as ever: what is there
            assert_eq!((&app.core.ws.recent, &app.core.vaults), (&recent, &vec![d.vault()]), "{i} {round}");
            app.tick(Instant::now());
            if round < 2 {
                typ(&mut app, "q");
                assert!(app.quit && app.quit_ask.is_none() && app.msg.is_none(), "{i} {round}: held for {:?}, {:?}", app.quit_ask, app.msg);
            } else {
                app.hangup();
                assert!(app.quit && app.left_unsaved.is_none(), "{i}: {:?}", app.left_unsaved);
            }
            assert_eq!(fs::read(&file).unwrap(), before, "{i} {round}");
        }
    }
}

/// The control of the test above: after the same start, what the user does is a change to
/// save, and holds the quit where it cannot be saved. With it the settings are written as
/// they are shown, as they always were; the tabs saved for a vault that is not there stay.
#[test]
fn what_is_done_after_such_a_start_is_saved_and_holds_the_quit() {
    let saved = "2\nlive\tA.md\nlive\tGone.md\nlive\tB.md";
    let (d, recent) = last_run_with_more_than_is_there("quit-shows-less-changed", Some(saved));
    let (v, data) = (d.vault(), d.0.join("data"));
    let file = data.join("settings.json");
    let before = fs::read(&file).unwrap();
    let held = Store::at(&data).load().0;
    block(&data);
    // a note opened from the tree (Welcome, the last row)
    let mut app = start();
    typ(&mut app, "<Tab>G<Enter>");
    assert_eq!(app.core.ws.current().as_deref(), Some(Path::new("Welcome.md")));
    typ(&mut app, "q");
    assert!(!app.quit && app.quit_ask == Some(Quit::Settings), "{:?}", app.quit_ask);
    assert!(screen(&app).contains("The settings could not be saved."), "{}", screen(&app));
    assert_eq!(fs::read(&file).unwrap(), before);
    unblock(&data);
    typ(&mut app, "q");
    assert!(app.quit);
    let (s, _) = Store::at(&data).load();
    let opened: Vec<PathBuf> = std::iter::once(v.join("Welcome.md")).chain(recent).collect();
    assert_eq!((&s.recent, s.sessions.get(&v).map(String::as_str)), (&opened, Some("1\nlive\tA.md\nlive\tWelcome.md")));
    assert_eq!((&s.vaults, s.sessions.get(&d.0.join("Unplugged"))), (&vec![v.clone()], held.sessions.get(&d.0.join("Unplugged"))));
    // the next start has nothing to save again
    block(&data);
    let saved = fs::read(&file).unwrap();
    let mut app = start();
    typ(&mut app, "q");
    assert!(app.quit && fs::read(&file).unwrap() == saved);
}

/// “All saved.” is the answer to `Ctrl-s` only where all is: not while the settings could
/// not be written (the save tries them again, and says that they could not be, also after
/// that message was dismissed), not while their save waits for another program (said in
/// its place), and not while an edit waits for the answer to a conflict.
#[test]
#[cfg_attr(not(feature = "timing-tests"), ignore = "depends on real time: cargo test --features timing-tests")]
fn save_now_says_all_saved_only_where_all_is() {
    let said = |app: &App| app.msg.as_ref().map(|m| m.text.clone()).unwrap_or_default();
    // the settings could not be written
    let (d, mut app) = app("save-now-settings", &[("Welcome.md", "hello"), ("Sample.md", "sample")], 90, 22);
    let data = d.0.join("data");
    app.core.store = Some(Store::at(&data));
    block(&data);
    app.run(Command::SetPref(Pref::SmartQuotes(true)));
    assert!(app.msg.as_ref().is_some_and(|m| m.settings));
    typ(&mut app, "<Esc>");
    assert!(app.msg.is_none() && app.core.settings_error().is_some());
    typ(&mut app, "<C-s>");
    assert!(app.msg.as_ref().is_some_and(|m| m.error && m.settings) && said(&app).starts_with("The settings could not be saved."), "{:?}", app.msg);
    // with an edit: the edit is saved, and still not all is
    typ(&mut app, "<Esc>eAX<Esc><C-s>");
    assert_eq!(fs::read_to_string(d.vault().join("Welcome.md")).unwrap(), "helloX");
    assert!(app.msg.as_ref().is_some_and(|m| m.settings), "{:?}", app.msg);
    // once they can be written, the save writes them, and all is saved
    unblock(&data);
    typ(&mut app, "<C-s>");
    assert!(app.core.settings_error().is_none() && Store::at(&data).load().0.smart_quotes);
    assert_eq!(said(&app), "All saved.");

    // their save waits for another program: said, and saved by itself once that lets go
    let peer = Peer::hold(&data, PEER);
    app.run(Command::SetPref(Pref::SmartDashes(true)));
    assert!(app.core.settings_waiting());
    let from = Instant::now();
    typ(&mut app, "<C-s>");
    assert!(from.elapsed() < SOON, "the save waited for the lock: {:?}", from.elapsed());
    assert_eq!(said(&app), "Saving the settings");
    assert!(app.msg.as_ref().is_some_and(|m| !m.error) && app.core.settings_waiting());
    peer.release("");
    app.tick(Instant::now());
    typ(&mut app, "<C-s>");
    assert_eq!(said(&app), "All saved.");
    assert!(Store::at(&data).load().0.smart_dashes);

    // an edit that waits for the answer to a conflict
    typ(&mut app, "AY<Esc>");
    fs::write(d.vault().join("Welcome.md"), "theirs").unwrap();
    let (_, fx) = app.core.vault.outside_change(Path::new("Welcome.md"), &mut app.docs);
    let fx = app.core.settle(fx, &mut app.docs);
    app.take_in(fx);
    assert_eq!(app.core.vault.conflicts(), [Path::new("Welcome.md")]);
    app.msg = None;
    app.apply(crate::keys::Act::Save);
    assert_eq!(app.msg, None, "all is said to be saved while an edit waits for its answer");
    assert_eq!(fs::read_to_string(d.vault().join("Welcome.md")).unwrap(), "theirs");
    // (answered once the question is on the screen)
    screen(&app);
    typ(&mut app, "o");
    assert!(app.core.vault.conflicts().is_empty());
    app.msg = None;
    app.apply(crate::keys::Act::Save);
    assert_eq!(said(&app), "All saved.");
}

/// The message that the settings could not be saved goes when they are, also where the
/// language was changed in between (it was told in the one, and is over in the other): it
/// is known as that message, not by its text.
#[test]
fn the_message_of_unsaved_settings_goes_when_they_are_saved_in_any_language() {
    for to in [0, 1] {
        let (d, mut app) = app(&format!("settings-msg-{to}"), &[("Welcome.md", "w")], 90, 22);
        let data = d.0.join("data");
        app.core.store = Some(Store::at(&data));
        block(&data);
        app.run(Command::SetPref(Pref::Readable(false)));
        let told = app.msg.clone().expect("the failure is told");
        assert!(told.error && told.settings && told.text.starts_with("The settings could not be saved."), "{told:?}");
        assert!(screen(&app).contains("The settings could not be saved."), "{}", screen(&app));
        unblock(&data);
        app.run(Command::SetPref(Pref::Language(to)));
        notes_core::i18n::set_lang(0);
        assert!(app.core.settings_error().is_none() && Store::at(&data).load().0.language == to);
        assert_eq!(app.msg, None, "the message stays though the settings are saved (language {to})");
    }
}

/// Only its own message: another one that took its place meanwhile (here: a file that is
/// not in the vault was asked for) stays when the settings are written, in either language;
/// and a message of the settings told anew (they failed again) stays while that lasts.
#[test]
fn settings_that_are_saved_end_no_other_message() {
    for to in [0, 1] {
        let (d, mut app) = app(&format!("settings-other-msg-{to}"), &[("Welcome.md", "w")], 90, 22);
        let data = d.0.join("data");
        app.core.store = Some(Store::at(&data));
        block(&data);
        app.run(Command::SetPref(Pref::Readable(false)));
        assert!(app.msg.as_ref().is_some_and(|m| m.settings));
        app.run(Command::Open { rel: "/etc/hosts".into(), new_tab: false });
        let other = app.msg.clone().expect("the other failure is told");
        assert!(other.error && !other.settings && other.text.contains("is not a file in the vault"), "{other:?}");
        unblock(&data);
        app.run(Command::SetPref(Pref::Language(to)));
        assert!(app.core.settings_error().is_none());
        assert_eq!(app.msg.as_ref(), Some(&other), "language {to}");
        // failed again, in the language of now: told, and not ended by anything but a save
        block(&data);
        app.run(Command::SetPref(Pref::Readable(true)));
        let again = app.msg.clone().expect("told again");
        notes_core::i18n::set_lang(0);
        assert!(again.settings && again.text.starts_with(if to == 1 { "Die Einstellungen konnten nicht gespeichert werden." } else { "The settings could not be saved." }), "{again:?}");
        app.tick(Instant::now());
        assert_eq!(app.msg.as_ref(), Some(&again));
    }
}

/// `y` to a quit held back for an edit that can be kept nowhere gives up that edit, and
/// nothing else: the tabs and the settings are saved as the app leaves. While it is only
/// asked (the app stays, and gives up nothing), no settings are written.
#[test]
fn y_gives_up_only_what_could_not_be_saved() {
    let (d, mut app) = app("quit-y-tabs", &[("Welcome.md", "w"), ("Sub/N.md", "n")], 100, 20);
    let data = d.0.join("data");
    app.core.store = Some(Store::at(&data));
    app.run(Command::Open { rel: "Sub/N.md".into(), new_tab: true });
    typ(&mut app, "eA typed<Esc>");
    fs::remove_dir_all(d.vault().join("Sub")).unwrap();
    fs::create_dir_all(&data).unwrap();
    fs::write(data.join("recovery"), "").unwrap();
    typ(&mut app, "<C-c>");
    assert!(!app.quit && app.quit_ask == Some(Quit::Edits) && !data.join("settings.json").exists());
    assert!(screen(&app).contains("Quitting now loses the changes to “Sub/N.md”."), "{}", screen(&app));
    typ(&mut app, "y");
    assert!(app.quit && app.left_unsaved.is_none());
    let (s, _) = Store::at(&data).load();
    assert_eq!(s.sessions.get(&d.vault()).map(String::as_str), Some("1\nlive\tWelcome.md\nlive\tSub/N.md"));
}

/// The other program of the tests below (`test_hooks::Peer`); as a test of its own it does nothing.
#[test]
fn another_program_holds_the_settings() {
    notes_core::test_hooks::settings_peer();
}

const PEER: &str = "tests::quitting::another_program_holds_the_settings";
/// What the other program saves before it lets go of the lock: a layout, and a preference.
const THEIRS: &str = r#"{"workspaces": {"Theirs": "true\tfalse\n0"}, "smart_dashes": true}"#;

/// The app on a vault with settings that were written once (a preference of ours) and a
/// tab opened since, which the next save has to write.
fn with_a_change_to_save(name: &str) -> (Dir, App, PathBuf) {
    let (d, mut app) = app(name, &[("Welcome.md", "hello"), ("Sample.md", "sample")], 90, 22);
    let data = d.0.join("data");
    app.core.store = Some(Store::at(&data));
    app.run(Command::SetPref(Pref::SmartQuotes(true)));
    assert!(app.msg.is_none() && data.join("settings.json").is_file());
    app.run(Command::Open { rel: "Sample.md".into(), new_tab: true });
    (d, app, data)
}

/// The settings in `data` hold what both programs saved: our tabs and our preference, and
/// what the other one wrote while it held the lock.
fn both_saved(d: &Dir, data: &Path) -> bool {
    let (s, _) = Store::at(data).load();
    s.sessions.get(&d.vault()).is_some_and(|t| t.contains("Sample.md")) && s.smart_quotes && s.smart_dashes && s.workspaces.contains_key("Theirs")
}

/// What a quit may take while another program holds the lock: far less than a save that
/// waits for the lock does (`settings::LOCK_WAIT`).
const SOON: Duration = Duration::from_secs(2);

/// `q` while another program holds the lock of the settings: the app does not wait for it.
/// It says that the settings are being saved and stays as it was, a burst of `q` (a key
/// held down) is over as fast as it came, and Esc gives the quit up: the app is used as
/// before, with the edit made then saved. The settings are saved by themselves once the
/// other program lets go (nothing of either program is lost), and the app has not quit:
/// that was given up. The next `q` leaves.
#[test]
#[cfg_attr(not(feature = "timing-tests"), ignore = "depends on real time: cargo test --features timing-tests")]
fn a_quit_does_not_wait_for_another_program_and_can_be_given_up() {
    let (d, mut app, data) = with_a_change_to_save("quit-lock-esc");
    let before = fs::read(data.join("settings.json")).unwrap();
    let mut peer = Peer::hold(&data, PEER);
    let from = Instant::now();
    typ(&mut app, "q");
    assert!(from.elapsed() < SOON, "q waited for the lock: {:?}", from.elapsed());
    assert!(!app.quit && app.quit_ask == Some(Quit::Waiting) && app.msg.is_none(), "{:?} {:?}", app.quit_ask, app.msg);
    let s = screen(&app);
    assert!(s.contains("Saving the settings") && s.contains("Another program is writing the settings just now.") && s.contains("y Quit anyway") && s.contains("Esc Stay"), "{s}");
    assert!(!s.contains("Not quit") && !s.contains("could not be saved"), "nothing has failed: {s}");
    // the loop is woken to look again, and looking again waits for nothing either
    assert!(app.deadline().is_some_and(|at| at <= Instant::now() + SETTINGS_RETRY));
    let from = Instant::now();
    typ(&mut app, &"q".repeat(40));
    for _ in 0..40 {
        app.key(KeyEvent { kind: KeyEventKind::Repeat, ..key(KeyCode::Char('q'), KeyModifiers::NONE) });
        app.tick(Instant::now());
    }
    assert!(from.elapsed() < SOON, "a burst of q waited for the lock: {:?}", from.elapsed());
    assert!(!app.quit && app.quit_ask == Some(Quit::Waiting) && peer.holds());
    assert_eq!(fs::read(data.join("settings.json")).unwrap(), before, "written without the lock");
    // given up: the app is as before, and takes an edit
    typ(&mut app, "<Esc>");
    assert!(app.quit_ask.is_none() && !app.quit && !screen(&app).contains("Saving the settings"));
    app.run(Command::SelectTab(0));
    typ(&mut app, "eA world<Esc><C-s>");
    assert_eq!(fs::read_to_string(d.vault().join("Welcome.md")).unwrap(), "hello world");
    app.tick(Instant::now());
    assert!(app.core.settings_waiting() && !app.quit);
    // the other program saves and lets go: ours is saved at the next look, and nothing quits
    peer.release(THEIRS);
    app.tick(Instant::now());
    assert!(!app.core.settings_waiting() && !app.quit && app.quit_ask.is_none() && app.msg.as_ref().is_none_or(|m| !m.error), "{:?}", app.msg);
    assert!(both_saved(&d, &data), "{}", fs::read_to_string(data.join("settings.json")).unwrap());
    typ(&mut app, "<Esc>q");
    assert!(app.quit && app.left_unsaved.is_none());
}

/// A quit that waits for another program leaves by itself once the settings are written:
/// with what that program saved meanwhile kept, and ours with it.
#[test]
#[cfg_attr(not(feature = "timing-tests"), ignore = "depends on real time: cargo test --features timing-tests")]
fn a_quit_that_waited_leaves_once_the_other_program_is_done() {
    let (d, mut app, data) = with_a_change_to_save("quit-lock-through");
    let peer = Peer::hold(&data, PEER);
    typ(&mut app, "q");
    assert!(!app.quit && app.quit_ask == Some(Quit::Waiting));
    for _ in 0..3 {
        app.tick(Instant::now());
        assert!(!app.quit && app.quit_ask == Some(Quit::Waiting));
    }
    peer.release(THEIRS);
    app.tick(Instant::now());
    assert!(app.quit && app.quit_ask.is_none() && app.left_unsaved.is_none() && app.msg.as_ref().is_none_or(|m| !m.error), "{:?}", app.msg);
    assert!(both_saved(&d, &data), "{}", fs::read_to_string(data.join("settings.json")).unwrap());
}

/// `y` while the quit waits is the user's word: the app leaves at once, without the
/// settings, and writes nothing over the lock the other program holds.
#[test]
#[cfg_attr(not(feature = "timing-tests"), ignore = "depends on real time: cargo test --features timing-tests")]
fn y_leaves_at_once_while_another_program_holds_the_settings() {
    let (_d, mut app, data) = with_a_change_to_save("quit-lock-y");
    let before = fs::read(data.join("settings.json")).unwrap();
    let mut peer = Peer::hold(&data, PEER);
    typ(&mut app, "q");
    assert!(!app.quit && app.quit_ask == Some(Quit::Waiting));
    assert!(screen(&app).contains("y Quit anyway") && screen(&app).contains("the notes are saved."), "{}", screen(&app));
    let from = Instant::now();
    typ(&mut app, "y");
    assert!(from.elapsed() < SOON, "y waited for the lock: {:?}", from.elapsed());
    assert!(app.quit && app.left_unsaved.is_none() && peer.holds());
    // (as `run` does after the loop: an app left by the user's word is not ended again)
    app.hangup();
    assert_eq!(app.left_unsaved, None);
    assert_eq!(fs::read(data.join("settings.json")).unwrap(), before, "written without the lock");
    peer.release("");
}

/// A lock that is not let go of: after the time a save waits for one, the quit is asked
/// about as any save that failed (with why), and `q` tries again, which waits anew and goes
/// through once the lock is free.
#[test]
#[cfg_attr(not(feature = "timing-tests"), ignore = "depends on real time: cargo test --features timing-tests")]
fn a_lock_never_let_go_is_asked_about_and_q_tries_again() {
    let (d, mut app, data) = with_a_change_to_save("quit-lock-long");
    let peer = Peer::hold(&data, PEER);
    let asked = Instant::now();
    typ(&mut app, "q");
    app.tick(asked + settings::LOCK_WAIT / 2);
    assert!(!app.quit && app.quit_ask == Some(Quit::Waiting));
    app.tick(asked + settings::LOCK_WAIT + Duration::from_secs(1));
    assert!(!app.quit && app.quit_ask == Some(Quit::Settings), "{:?}", app.quit_ask);
    assert!(app.quit_why.iter().any(|w| w.contains(settings::BUSY)), "{:?}", app.quit_why);
    let s = screen(&app);
    assert!(s.contains("Not quit: not all could be saved") && s.contains(settings::BUSY) && s.contains("q Try again"), "{s}");
    assert!(app.msg.as_ref().is_some_and(|m| m.error && m.settings), "{:?}", app.msg);
    typ(&mut app, "q");
    assert!(!app.quit && app.quit_ask == Some(Quit::Waiting));
    peer.release(THEIRS);
    app.tick(Instant::now());
    assert!(app.quit && app.msg.is_none(), "{:?}", app.msg);
    assert!(both_saved(&d, &data));
}

/// The folder at `dir` moved aside and a plain file put where it was: nothing can be written
/// into it by its path, whoever runs the tests. `back` puts it back as it was.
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

/// The note `rel` of `app`, edited here (" LOCAL" at the end of its line) and changed by
/// another program meanwhile: a conflict that waits for its answer. A quit keeps such an
/// edit in a draft next to the file.
fn conflict_on(app: &mut App, d: &Dir, rel: &str) {
    app.run(Command::Open { rel: rel.into(), new_tab: true });
    typ(app, "eA LOCAL<Esc>");
    fs::write(d.vault().join(rel), "theirs").unwrap();
    let (_, fx) = app.core.vault.outside_change(Path::new(rel), &mut app.docs);
    let fx = app.core.settle(fx, &mut app.docs);
    app.take_in(fx);
    assert!(app.core.vault.conflicts().contains(&PathBuf::from(rel)));
}

/// `y` to a question that said “the notes are saved” gives up the settings and the tabs,
/// and no note. Here the note was safe when the question was drawn (its edit, which waits
/// for the answer to a conflict, had its draft), and is not when `y` comes: the draft is
/// gone, and neither the folder of the note nor the one of the snapshots takes a new one.
/// The app does not leave on that `y`: it asks about the note by its name, with all it
/// holds, and that question is read before it is answered (a second `y` right after the
/// first is no answer). Once the folder is back, trying again keeps the edit in a new
/// draft, and `y` then leaves without the settings alone: the draft is on disk.
#[test]
fn y_to_the_loss_of_the_settings_gives_up_no_note_that_lost_its_copy_since() {
    let (d, mut app) = app("quit-consent-settings", &[("Welcome.md", "w"), ("Sub/N.md", "original")], 100, 24);
    let (v, data) = (d.vault(), d.0.join("data"));
    app.core.store = Some(Store::at(&data));
    block(&data);
    fs::write(data.join("recovery"), "no folder for the snapshots").unwrap();
    conflict_on(&mut app, &d, "Sub/N.md");
    typ(&mut app, "o"); // (the conflict's own question comes first: asked again at the quit)
    conflict_on(&mut app, &d, "Sub/N.md");
    let held = app.core.vault.note(Path::new("Sub/N.md")).unwrap().text.clone();
    typ(&mut app, "<C-c>");
    assert_eq!(app.quit_ask, Some(Quit::Settings));
    let s = quit_text(&app);
    assert!(s.contains("the notes are saved") && !s.contains("Quitting now loses the changes to “Sub/N.md”"), "{s}");
    let [draft] = app.core.vault.spares() else { panic!("{:?}", app.core.vault.spares()) };
    let draft = draft.at.clone();
    assert_eq!(fs::read_to_string(&draft).unwrap(), held);
    // the copy goes, and no other can be made
    fs::remove_file(&draft).unwrap();
    let moved = away(&v.join("Sub"));
    typ(&mut app, "y");
    assert!(!app.quit, "left without the edit of a note the question said was saved");
    assert_eq!((app.quit_ask, app.left_unsaved.as_ref()), (Some(Quit::Edits), None));
    assert_eq!(app.core.vault.note(Path::new("Sub/N.md")).unwrap().text, held);
    // asked anew, and not answered by a key that comes before it is read
    typ(&mut app, "y");
    assert!(!app.quit, "the new question was answered before it was drawn");
    let s = quit_text(&app);
    assert!(s.contains("Quitting now loses the changes to “Sub/N.md”, and those to the settings and the open tabs.") && s.contains("y Quit anyway"), "{s}");
    assert!(s.contains("“Sub/N.md” could not be saved anywhere"), "{s}");
    // the folder is back: tried again, the edit has a draft, and only the settings are left
    back(&v.join("Sub"), &moved);
    typ(&mut app, "q");
    assert!(!app.quit && app.quit_ask == Some(Quit::Settings));
    typ(&mut app, "y");
    assert!(!app.quit, "the outcome of the new try was not on the screen yet");
    assert!(quit_text(&app).contains("the notes are saved"), "{}", quit_text(&app));
    typ(&mut app, "y");
    assert!(app.quit && app.left_unsaved.is_none());
    let [kept] = app.core.vault.spares() else { panic!("{:?}", app.core.vault.spares()) };
    assert_eq!((fs::read_to_string(&kept.at).unwrap(), fs::read_to_string(v.join("Sub/N.md")).unwrap()), (held, "theirs".to_string()));
    assert!(!data.join("settings.json").exists());
}

/// `y` gives up the files the question named, and no other, though the loss is of the same
/// kind: asked about `One/A.md` (kept nowhere), with `Two/B.md` safe in its draft. By the
/// time `y` comes A can be saved and B has lost its copy. The app saves A, stays, and asks
/// about B; the answer to that question, once it was drawn, is the user's word for B.
#[test]
fn y_gives_up_only_the_files_the_question_named() {
    let (d, mut app) = app("quit-consent-files", &[("Welcome.md", "w"), ("One/A.md", "a"), ("Two/B.md", "b")], 100, 24);
    let (v, data) = (d.vault(), d.0.join("data"));
    fs::create_dir_all(&data).unwrap();
    fs::write(data.join("recovery"), "no folder for the snapshots").unwrap();
    conflict_on(&mut app, &d, "Two/B.md");
    typ(&mut app, "o");
    conflict_on(&mut app, &d, "Two/B.md");
    let b = app.core.vault.note(Path::new("Two/B.md")).unwrap().text.clone();
    // (A is edited while the conflict about B waits: by the core, as a key would not be taken)
    app.run(Command::SetText { rel: "One/A.md".into(), text: "a typed".into() });
    let one = away(&v.join("One"));
    typ(&mut app, "<C-c>");
    assert_eq!(app.quit_ask, Some(Quit::Edits));
    let s = quit_text(&app);
    assert!(s.contains("Quitting now loses the changes to “One/A.md”.") && !s.contains("Two/B.md”."), "{s}");
    let draft = app.core.vault.spares().iter().find(|s| s.rel == Path::new("Two/B.md")).expect("B has its draft").at.clone();
    // A can be saved now; B's copy is gone, and no other can be made
    back(&v.join("One"), &one);
    fs::remove_file(&draft).unwrap();
    let two = away(&v.join("Two"));
    typ(&mut app, "y");
    assert!(!app.quit, "left without the edit of a file the question did not name");
    assert_eq!(fs::read_to_string(v.join("One/A.md")).unwrap(), "a typed", "what could be saved by now was not");
    assert_eq!((app.quit_ask, app.core.vault.note(Path::new("Two/B.md")).unwrap().text.clone()), (Some(Quit::Edits), b.clone()));
    let s = quit_text(&app);
    assert!(s.contains("Quitting now loses the changes to “Two/B.md”.") && !s.contains("One/A.md”."), "{s}");
    typ(&mut app, "y");
    assert!(app.quit && app.left_unsaved.is_none());
    back(&v.join("Two"), &two);
    assert_eq!(fs::read_to_string(v.join("Two/B.md")).unwrap(), "theirs");
}

/// Ctrl-s saves all there is to save, the tabs and the settings with the edits: a note
/// opened since the start is a tab of the next start once the save says “All saved.”, read
/// from the file by a store of its own. A start with nothing done has nothing to save, and
/// asks for no lock; settings that cannot be written are said, in place of “All saved.”,
/// and written by the next save that can; a lock another program holds is not waited for.
#[test]
#[cfg_attr(not(feature = "timing-tests"), ignore = "depends on real time: cargo test --features timing-tests")]
fn save_now_writes_the_tabs_and_the_settings() {
    let said = |app: &App| app.msg.as_ref().map(|m| m.text.clone()).unwrap_or_default();
    let tabs = |d: &Dir| Store::at(d.0.join("data")).load().0.sessions.get(&d.vault()).cloned().unwrap_or_default();
    let (d, _) = last_run("save-now-tabs");
    let data = d.0.join("data");
    let file = data.join("settings.json");
    let before = fs::read(&file).unwrap();
    // nothing done: nothing written, also where nothing could be
    block(&data);
    let mut app = start();
    typ(&mut app, "<C-s>");
    assert_eq!((said(&app).as_str(), fs::read(&file).unwrap()), ("All saved.", before.clone()));
    // a note opened in a new tab, the settings still cannot be written: that is said
    app.run(Command::Open { rel: "C.md".into(), new_tab: true });
    app.msg = None;
    typ(&mut app, "<C-s>");
    assert!(app.msg.as_ref().is_some_and(|m| m.error && m.settings), "all is said to be saved, and the tab is not: {:?}", app.msg);
    assert_eq!(fs::read(&file).unwrap(), before);
    // they can be: the save writes them, and says so
    unblock(&data);
    typ(&mut app, "<C-s>");
    assert_eq!(said(&app), "All saved.");
    assert_eq!(tabs(&d), "2\nlive\tA.md\nlive\tB.md\nlive\tC.md");
    // saved again with nothing new: the file is not touched
    let written = fs::metadata(&file).unwrap().modified().unwrap();
    block(&data);
    typ(&mut app, "<C-s>");
    assert_eq!((said(&app).as_str(), fs::metadata(&file).unwrap().modified().unwrap()), ("All saved.", written));
    unblock(&data);
    // another program holds the lock: the save does not wait, and goes through by itself
    let peer = Peer::hold(&data, PEER);
    app.run(Command::Open { rel: "Welcome.md".into(), new_tab: true });
    let from = Instant::now();
    typ(&mut app, "<C-s>");
    assert!(from.elapsed() < SOON, "the save waited for the lock: {:?}", from.elapsed());
    assert_eq!(said(&app), "Saving the settings");
    assert_eq!(tabs(&d), "2\nlive\tA.md\nlive\tB.md\nlive\tC.md", "written without the lock");
    peer.release(THEIRS);
    app.tick(Instant::now());
    assert_eq!(tabs(&d), "3\nlive\tA.md\nlive\tB.md\nlive\tC.md\nlive\tWelcome.md");
    assert!(Store::at(&data).load().0.workspaces.contains_key("Theirs"), "what the other program saved is gone");
    // the next start shows them, and has nothing to save
    let mut app = start();
    assert!(screen(&app).lines().next().is_some_and(|t| t.contains("A │ B │ C │ Welcome")), "{}", screen(&app));
    typ(&mut app, "q");
    assert!(app.quit);
}

/// `Sub/N.md` changed here and by another program: a conflict, which no save writes, so
/// that quitting or stopping keeps the edit in a copy.
#[cfg(unix)]
fn conflict_in_a_folder(name: &str) -> (Dir, App) {
    let (d, mut app) = app(name, &[("Welcome.md", "w"), ("Sub/N.md", "base")], 90, 22);
    let rel = Path::new("Sub/N.md");
    app.run(Command::Open { rel: rel.into(), new_tab: false });
    typ(&mut app, "eA LOCAL<Esc>");
    fs::write(d.vault().join(rel), "EXTERNAL").unwrap();
    let (_, fx) = app.core.vault.outside_change(rel, &mut app.docs);
    app.take_in(fx);
    assert!(app.core.vault.conflicts().contains(&rel.to_path_buf()));
    app.msg = None;
    (d, app)
}

/// A quit and a stop keep an edit that cannot be saved where the user finds it again. A
/// folder that takes files and cannot be listed would take a draft and never show it in
/// the file tree: none is written there. The edit goes to the snapshots, and the next
/// start lists it in the file recovery for the file, byte for byte.
#[cfg(unix)]
#[test]
fn a_quit_and_a_stop_write_no_draft_into_a_folder_that_hides_it() {
    use std::os::unix::fs::PermissionsExt;
    let (d, mut app) = conflict_in_a_folder("unlisted-draft");
    let (rel, sub) = (Path::new("Sub/N.md"), d.vault().join("Sub"));
    let mode = |m: u32| fs::set_permissions(&sub, fs::Permissions::from_mode(m)).unwrap();
    let names = |dir: &Path| -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        names.sort();
        names
    };
    mode(0o300);
    // (a user who may read every folder lists it: then the draft is found, and is the copy)
    let listed = fs::read_dir(&sub).is_ok();
    assert!(app.before_stop(), "{:?}", app.msg);
    typ(&mut app, "<C-c>");
    assert!(app.quit && app.quit_ask.is_none(), "{:?}, {:?}", app.quit_ask, app.msg);
    let copies = app.core.vault.spares().to_vec();
    mode(0o755);
    assert!(matches!(&copies[..], [s] if s.rel == rel && s.text == "base LOCAL"), "{copies:?}");
    if !listed {
        assert!(!copies[0].draft, "a draft no one finds stands for the edit: {copies:?}");
        assert_eq!(names(&sub), ["N.md"], "written where no one would find it");
        // the next start: the file recovery has it for the file, and shows it
        drop(app);
        let mut app = reopen(&d, 90, 22);
        typ(&mut app, ":file recovery<Enter>");
        assert!(screen(&app).contains("Sub/N.md"), "{}", screen(&app));
        typ(&mut app, "<Enter>");
        assert!(screen(&app).contains("base LOCAL"), "{}", screen(&app));
        typ(&mut app, "r");
        typ(&mut app, "y");
        assert_eq!(fs::read_to_string(d.vault().join(rel)).unwrap(), "base LOCAL", "{:?}", app.msg);
    }
}

/// Where neither is possible (the folder hides a draft, and the snapshots take nothing),
/// the edit is kept nowhere: the quit is held and says why, the stop is refused, and the
/// edit stays pending with its conflict. A draft that was a copy stops being one when its
/// folder is listed no more.
#[cfg(unix)]
#[test]
fn a_quit_and_a_stop_are_held_while_a_draft_would_not_be_shown_and_nothing_else_keeps_the_edit() {
    use std::os::unix::fs::PermissionsExt;
    let (d, mut app) = conflict_in_a_folder("unlisted-nowhere");
    let (rel, sub) = (Path::new("Sub/N.md"), d.vault().join("Sub"));
    let mode = |m: u32| fs::set_permissions(&sub, fs::Permissions::from_mode(m)).unwrap();
    // a draft, while its folder is listed
    assert!(app.before_stop());
    let draft = sub.join("N (unsaved draft).md");
    assert!(matches!(app.core.vault.spares(), [s] if s.draft && s.at == draft), "{:?}", app.core.vault.spares());
    // the snapshots take nothing: a file stands where their folder would be
    fs::create_dir_all(d.0.join("data")).unwrap();
    fs::write(d.0.join("data/recovery"), "unavailable").unwrap();
    mode(0o300);
    if fs::read_dir(&sub).is_err() {
        assert!(!app.before_stop());
        let m = app.msg.clone().unwrap();
        assert!(m.error && m.text.starts_with("Not stopped: an edit could be kept nowhere.") && m.text.contains("“Sub/N.md” could not be saved anywhere"), "{m:?}");
        typ(&mut app, "<C-c>");
        assert!(!app.quit && app.quit_ask == Some(Quit::Edits), "{:?}", app.quit_ask);
        assert!(screen(&app).contains("Quitting now loses the changes to “Sub/N.md”."), "{}", screen(&app));
        assert!(app.core.vault.spares().is_empty() && app.core.vault.dirty().contains_key(rel));
        typ(&mut app, "<Esc>");
        mode(0o755);
        let drafts = fs::read_dir(&sub).unwrap().filter(|e| e.as_ref().unwrap().file_name().to_string_lossy().contains("unsaved draft")).count();
        assert_eq!(drafts, 1, "another draft written unseen");
    }
    mode(0o755);
    // shown again: the draft stands for the edit, and the quit goes through
    typ(&mut app, "<C-c>");
    assert!(app.quit, "{:?}, {:?}", app.quit_ask, app.msg);
    assert!(matches!(app.core.vault.spares(), [s] if s.draft && s.at == draft), "{:?}", app.core.vault.spares());
    assert!(app.core.vault.conflicts().contains(&rel.to_path_buf()));
}

/// Started on another spelling of the folder of the vault open last (`notes-vault-tui
/// Vault/Sub/..`, or through a link), the app is in that vault: under the path it is known
/// by, with its tabs and its snapshots, one of which is restored into the note by the keys.
/// The spelling is no second vault afterwards.
#[test]
fn a_vault_named_by_another_spelling_comes_back_with_its_tabs_and_its_snapshots() {
    let (d, _) = last_run("alias-start");
    let v = d.vault();
    fs::create_dir(v.join("Sub")).unwrap();
    let a = start();
    notes_core::test_hooks::SNAP_SECOND.set(Some(100));
    let kept = a.core.vault.snap_new(Path::new("B.md"), b"B as it was").unwrap();
    notes_core::test_hooks::SNAP_SECOND.set(None);
    drop(a);
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut spellings = vec![v.join("Sub/..")];
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&v, d.0.join("Link")).unwrap();
        spellings.push(d.0.join("Link"));
    }
    for alias in spellings {
        fs::write(v.join("B.md"), "B.md").unwrap();
        let (_, mut app, warning) = crate::term::begin(Some(alias.clone()), || {}, || Ok(((), (90, 22)))).unwrap();
        assert_eq!(warning, None);
        *app.core.vault.watch_mut() = None;
        app.theme = Theme { color: false };
        let why = alias.display().to_string();
        assert_eq!((app.core.vault.root.clone(), app.core.vaults.clone()), (Some(v.clone()), vec![v.clone()]), "{why}");
        let s = screen(&app);
        assert!(s.lines().next().is_some_and(|tabs| tabs.contains("A │ B") && !tabs.contains("Welcome")) && s.contains("B.md"), "{why}: {s}");
        assert!(app.core.vault.snapshot_files().iter().any(|e| e.dests == [Path::new("B.md")] && e.dirs == [kept.parent().unwrap().to_path_buf()]), "{why}");
        // restored by the keys, from what the recovery shows
        typ(&mut app, ":file recovery<Enter><Enter>");
        assert!(screen(&app).contains("B as it was"), "{why}: {}", screen(&app));
        typ(&mut app, "r");
        typ(&mut app, "y");
        assert_eq!(fs::read_to_string(v.join("B.md")).unwrap(), "B as it was", "{why}: {:?}", app.msg);
        typ(&mut app, "<Esc>q");
        assert!(app.quit, "{why}: {:?}", app.quit_ask);
        let s = Store::at(d.0.join("data")).load().0;
        assert_eq!((s.vault.clone(), s.vaults.clone(), s.sessions.keys().cloned().collect::<Vec<_>>()), (Some(v.clone()), vec![v.clone()], vec![v.clone()]), "{why}");
    }
}

/// `..` after a link is the folder above where the link leads: a spelling that reads like
/// the vault's and is another folder gets nothing of the vault.
#[cfg(unix)]
#[test]
fn a_spelling_that_is_another_folder_gets_nothing_of_the_vault() {
    let (d, _) = last_run("alias-elsewhere");
    let v = d.vault();
    let a = start();
    a.core.vault.snap_new(Path::new("B.md"), b"B as it was").unwrap();
    drop(a);
    fs::create_dir_all(d.0.join("Other/Deep")).unwrap();
    fs::write(d.0.join("Other/B.md"), "another B").unwrap();
    std::os::unix::fs::symlink(d.0.join("Other/Deep"), v.join("Out")).unwrap();
    let (_, mut app, _) = crate::term::begin(Some(v.join("Out/..")), || {}, || Ok(((), (90, 22)))).unwrap();
    *app.core.vault.watch_mut() = None;
    app.theme = Theme { color: false };
    assert_eq!(app.core.vault.root, Some(fs::canonicalize(d.0.join("Other")).unwrap()));
    assert!(app.core.vault.snapshot_files().is_empty() && app.core.ws.tabs.len() == 1, "{}", screen(&app));
    assert!(screen(&app).contains("another B"), "{}", screen(&app));
}
#[cfg(unix)]
#[test]
fn audit_protected_draft_is_findable() {
    use std::os::unix::fs::PermissionsExt;
    let (d,mut app)=app("audit-unlisted-draft",&[("Welcome.md","w"),("Sub/N.md","base")],90,22);
    let rel=Path::new("Sub/N.md"); let dir=d.vault().join("Sub");
    app.run(Command::Open { rel:rel.into(),new_tab:false });
    typ(&mut app,"eA LOCAL<Esc>");
    fs::write(d.vault().join(rel),"EXTERNAL").unwrap();
    let (_,fx)=app.core.vault.outside_change(rel,&mut app.docs);app.take_in(fx);
    assert!(app.core.vault.conflicts().contains(&rel.to_path_buf()));
    fs::set_permissions(&dir,fs::Permissions::from_mode(0o300)).unwrap();
    let listed=fs::read_dir(&dir).is_ok();
    let (quit,_)=app.core.shutdown(&mut app.docs);
    let copies=app.core.vault.spares().to_vec();
    fs::set_permissions(&dir,fs::Permissions::from_mode(0o700)).unwrap();
    assert!(listed || quit!=Quit::Saved || copies.iter().any(|s| !s.draft),"quit={quit:?}, {copies:?}");
}
#[test]
fn audit_vault_alias_reopens_history() {
    let (d,_) = last_run("audit-path");
    let sub=d.vault().join("Sub");
    fs::create_dir(&sub).unwrap();
    let a=start();
    let saved=a.core.vault.snap_new(Path::new("B.md"),b"recovery only").unwrap();
    drop(a);
    let (_,b,_)=crate::term::begin(Some(sub.join("..")),||{},||Ok(((),(90,22)))).unwrap();
    assert!(b.core.vault.snapshot_files().iter().any(|e| e.dests==[Path::new("B.md")]),
       "same folder, saved={}, active={:?}, recovery={:?}", saved.display(), b.core.ws.tab(), b.core.vault.recovery_dir());
}

/// A snapshot of `rel` as a version before this one kept it for a vault opened as `spelled`:
/// in the folder named after that spelling. Where it is.
fn kept_under(spelled: &Path, rel: &str, second: i64, text: &str) -> PathBuf {
    let mut old = notes_core::vault::Vault::default();
    old.reset(spelled.to_path_buf());
    notes_core::test_hooks::SNAP_SECOND.set(Some(second));
    let at = old.snap_new(Path::new(rel), text.as_bytes()).unwrap();
    notes_core::test_hooks::SNAP_SECOND.set(None);
    at
}

/// The app started on `vault` as `notes-vault-tui VAULT_DIR` starts it.
fn start_on(vault: &Path) -> App {
    let (_, mut app, warning) = crate::term::begin(Some(vault.to_path_buf()), || {}, || Ok(((), (90, 22)))).unwrap();
    assert_eq!(warning, None);
    *app.core.vault.watch_mut() = None;
    app.theme = Theme { color: false };
    app
}

/// The file recovery opened on the snapshots of `B.md`, the row of the snapshot at `path`
/// chosen with the keys, and restored: its text is on the screen before it is asked for.
fn restore_row(app: &mut App, path: &Path, text: &str) {
    typ(app, ":file recovery<Enter><Enter>");
    let rows: Vec<PathBuf> = app.recovery.as_ref().and_then(|r| r.snaps.clone()).unwrap_or_default().into_iter().map(|(_, at)| at).collect();
    let row = rows.iter().position(|at| at == path).unwrap_or_else(|| panic!("no row for {}: {rows:?}", path.display()));
    typ(app, &"j".repeat(row));
    assert!(screen(app).contains(text), "row {row}: {}", screen(app));
    typ(app, "r");
    typ(app, "y");
    typ(app, "<Esc>");
}

/// What was found to be the vault's when the program was started on another spelling of its
/// folder is the vault's at the next start as ever: the history an earlier version kept
/// under that spelling is listed with the vault's own, also a snapshot of the very second
/// one of the vault's own has. The two have a row each, told apart on the screen, and the
/// row chosen is the one shown and restored. A start that changes nothing writes no settings.
#[test]
fn a_history_found_by_another_spelling_is_there_at_the_next_start_as_ever() {
    use notes_core::snapshots::fmt_ts;
    let (d, _) = last_run("alias-restart");
    let v = d.vault();
    let settings = d.0.join("data/settings.json");
    let saved = fs::read(&settings).unwrap();
    fs::create_dir(v.join("Sub")).unwrap();
    let b = Path::new("B.md");
    let a = start();
    notes_core::test_hooks::SNAP_SECOND.set(Some(100));
    let own = a.core.vault.snap_new(b, b"own B of that second").unwrap();
    notes_core::test_hooks::SNAP_SECOND.set(None);
    drop(a);
    let alias = v.join("Sub/..");
    let other = kept_under(&alias, "B.md", 100, "other B of that second");
    let listed = |app: &App| -> Vec<PathBuf> { app.core.vault.snapshots(b).into_iter().map(|s| s.path).collect() };

    // as ever: the vault's own
    assert_eq!(listed(&start()), std::slice::from_ref(&own));
    // started on the spelling, and left with the key
    let mut app = start_on(&alias);
    assert_eq!((app.core.vault.root.clone(), listed(&app)), (Some(v.clone()), vec![own.clone(), other.clone()]));
    typ(&mut app, "q");
    assert!(app.quit, "{:?}", app.quit_ask);
    drop(app);
    assert_eq!(fs::read(&settings).unwrap(), saved, "a start that changed nothing wrote the settings");

    // started as ever: both, a row each
    let mut app = start();
    assert_eq!((app.core.vault.root.clone(), app.core.vaults.clone(), listed(&app)), (Some(v.clone()), vec![v.clone()], vec![own.clone(), other.clone()]));
    typ(&mut app, ":file recovery<Enter><Enter>");
    let (s, label) = (screen(&app), fmt_ts(100));
    assert!(s.lines().any(|l| l.contains(&label) && !l.contains("(2)")) && s.contains(&format!("{label} (2)")), "{s}");
    typ(&mut app, "<Esc>");
    restore_row(&mut app, &other, "other B of that second");
    assert_eq!(fs::read_to_string(v.join(b)).unwrap(), "other B of that second", "{:?}", app.msg);
    restore_row(&mut app, &own, "own B of that second");
    assert_eq!(fs::read_to_string(v.join(b)).unwrap(), "own B of that second", "{:?}", app.msg);
    typ(&mut app, "q");
    assert!(app.quit, "{:?}", app.quit_ask);
    assert_eq!((fs::read_to_string(&own).unwrap().as_str(), fs::read_to_string(&other).unwrap().as_str()), ("own B of that second", "other B of that second"));
}

/// A vault opened through a link is the folder the link led to then. What is typed while
/// the link is pointed at another folder, whose note holds the very text this one held, is
/// saved into the first folder when the program is left; the other folder is not written
/// to. Started again as ever, the program is in the other folder (the link the settings
/// name leads there now), which has nothing of the first one's: no bookmark either. The
/// first folder, started on by its own path, lists the bookmark it got under the link.
#[cfg(unix)]
#[test]
fn what_is_typed_in_a_vault_opened_through_a_link_is_saved_into_its_folder() {
    use notes_core::vaults::real;
    let d = Dir::new("link-retarget");
    let (one, two, link) = (d.0.join("One"), d.0.join("Two"), d.0.join("Chosen"));
    for folder in [&one, &two] {
        fs::create_dir(folder).unwrap();
        fs::write(folder.join("Welcome.md"), "base").unwrap();
    }
    std::os::unix::fs::symlink(&one, &link).unwrap();
    let w = Path::new("Welcome.md");
    let mut app = start_on(&link);
    assert_eq!((app.core.vault.root.clone(), app.core.vault.folder().map(Path::to_path_buf)), (Some(link.clone()), real(&one)));
    notes_core::test_hooks::SNAP_SECOND.set(Some(100));
    let kept = app.core.vault.snap_new(w, b"Welcome of One, earlier").unwrap();
    notes_core::test_hooks::SNAP_SECOND.set(None);
    app.run(Command::ToggleBookmark(None));
    assert_eq!(app.bookmarks(), [w]);
    typ(&mut app, "eA typed");
    fs::remove_file(&link).unwrap();
    std::os::unix::fs::symlink(&two, &link).unwrap();
    assert_eq!(fs::read_to_string(one.join(w)).unwrap(), "base", "not saved yet");
    typ(&mut app, "<Esc><Esc>q");
    assert!(app.quit, "{:?}, {:?}", app.quit_ask, app.msg);
    assert_eq!((fs::read_to_string(one.join(w)).unwrap().as_str(), fs::read_to_string(two.join(w)).unwrap().as_str()), ("base typed", "base"));
    drop(app);

    let app = start();
    assert_eq!((app.core.vault.root.clone(), app.core.vault.folder().map(Path::to_path_buf)), (real(&two), real(&two)));
    assert!(app.core.vault.snapshots(w).is_empty() && app.core.vault.snapshot_files().is_empty(), "the history of One");
    let s = screen(&app);
    assert!(s.contains("base") && !s.contains("typed"), "{s}");
    assert!(app.bookmarks().is_empty() && !app.core.bookmarked(w), "the bookmark of One");
    drop(app);
    // One, by its own path: what was kept under the link is its own
    let app = start_on(&one);
    assert_eq!((app.bookmarks(), app.core.bookmarked(w), app.mark_rows().len()), (vec![w.to_path_buf()], true, 1));
    let snaps = app.core.vault.snapshots(w);
    assert!(!snaps.is_empty() && snaps.iter().all(|s| s.path.parent() == kept.parent()), "{:?}", snaps.iter().map(|s| &s.path).collect::<Vec<_>>());
    assert!(screen(&app).contains("base typed"), "{}", screen(&app));
}
