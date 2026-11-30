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
fn y_leaves_at_once_while_another_program_holds_the_settings() {
    let (_d, mut app, data) = with_a_change_to_save("quit-lock-y");
    let before = fs::read(data.join("settings.json")).unwrap();
    let mut peer = Peer::hold(&data, PEER);
    typ(&mut app, "q");
    assert!(!app.quit && app.quit_ask == Some(Quit::Waiting));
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
