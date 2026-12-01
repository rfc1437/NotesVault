//! `notes-vault-tui` ended from outside while it runs (SIGTERM, SIGHUP, SIGINT), and left
//! with `q`, on a real pseudo-terminal, as a shell would run it: the edit not saved yet is
//! saved, the terminal is given back, and the program ends well. Where not all could be
//! saved (the settings cannot be written; an edit can be kept nowhere), it says what was
//! left on the screen of the shell, after the terminal was given back, and ends as a
//! program that failed. While another program holds the lock of the settings, `q` waits
//! for nothing: the program takes its keys, and leaves once the settings are written.
#![cfg(target_os = "linux")]
mod common;
use common::{ENTER, LEAVE, find, modes, pty, wait};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::os::fd::OwnedFd;
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::{Arc, Mutex};

/// The program running on a pseudo-terminal, on a vault of its own with the note `Welcome.md`.
struct Run {
    child: Child,
    master: OwnedFd,
    slave: OwnedFd,
    seen: Arc<Mutex<Vec<u8>>>,
    vault: PathBuf,
    /// where the program keeps its data: a test build's folder, and a release build's
    data: [PathBuf; 2],
}

impl Run {
    fn start(root: &Path, name: &str) -> Run {
        Run::start_on(root, name, Path::new("Welcome.md"))
    }

    /// The same on a vault whose only note is `note` (it is the one shown).
    fn start_on(root: &Path, name: &str, note: &Path) -> Run {
        let (vault, home) = (root.join(name).join("vault"), root.join(name).join("home"));
        fs::create_dir_all(vault.join(note).parent().unwrap()).unwrap();
        fs::create_dir_all(&home).unwrap();
        fs::write(vault.join(note), "hello").unwrap();
        let (master, slave) = pty();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let mut from = File::from(master.try_clone().unwrap());
        let into = seen.clone();
        std::thread::spawn(move || {
            let mut buf = [0; 4096];
            while let Ok(n @ 1..) = from.read(&mut buf) {
                into.lock().unwrap().extend_from_slice(&buf[..n]);
            }
        });
        let mut program = Command::new(env!("CARGO_BIN_EXE_notes-vault-tui"));
        // (the pseudo-terminal is the program's own, as a shell's is for what it starts: its
        // size is the one the program asks for, and it is told when that changes, whatever
        // terminal the tests run in)
        // SAFETY: two system calls between fork and exec, on the program's own input
        unsafe {
            use std::os::unix::process::CommandExt;
            program.pre_exec(|| if libc::setsid() < 0 || libc::ioctl(0, libc::TIOCSCTTY, 0) < 0 { Err(std::io::Error::last_os_error()) } else { Ok(()) });
        }
        let child = program
            .arg(&vault)
            .env("HOME", &home)
            .env("XDG_DATA_HOME", &home)
            .env("TMPDIR", &home)
            .env("TERM", "xterm-256color")
            .env_remove("LANG")
            .stdin(Stdio::from(slave.try_clone().unwrap()))
            .stdout(Stdio::from(slave.try_clone().unwrap()))
            .stderr(Stdio::from(slave.try_clone().unwrap()))
            .spawn()
            .unwrap();
        let data = [home.join(format!("notesvault-test-data-{}", child.id())), home.join("notesvault")];
        let run = Run { child, master, slave, seen, vault, data };
        run.shows("the note is shown", "hello");
        assert_eq!(modes(&run.slave), (false, false), "raw mode");
        run
    }

    /// What the program wrote to the terminal so far.
    fn out(&self) -> Vec<u8> {
        self.seen.lock().unwrap().clone()
    }

    /// Wait until the program has written `text` (after the terminal was taken).
    fn shows(&self, what: &str, text: &str) {
        wait(what, || {
            let out = self.out();
            find(&out, ENTER).is_some_and(|at| find(&out[at..], text.as_bytes()).is_some())
        });
    }

    fn keys(&self, keys: &[u8]) {
        File::from(self.master.try_clone().unwrap()).write_all(keys).unwrap();
    }

    /// The terminal has this size from now on; the program is told (SIGWINCH).
    fn resize(&self, cols: u16, rows: u16) {
        use std::os::fd::AsRawFd;
        let size = libc::winsize { ws_row: rows, ws_col: cols, ws_xpixel: 0, ws_ypixel: 0 };
        // SAFETY: a valid size for a descriptor of ours
        assert_eq!(unsafe { libc::ioctl(self.master.as_raw_fd(), libc::TIOCSWINSZ, &size) }, 0, "{}", std::io::Error::last_os_error());
    }

    /// The note is edited (" world" typed at its end) and the edit not saved yet: the
    /// program is told to end before the autosave is due. (Esc alone is taken for a key
    /// only after a moment; the text is on the screen before.)
    fn type_world(&self) {
        self.keys(b"eA world");
        self.shows("the typed text is shown", "world");
    }

    fn signal(&self, sig: i32) {
        // SAFETY: a signal to our own child, which has not been waited for
        assert_eq!(unsafe { libc::kill(self.child.id() as i32, sig) }, 0);
    }

    /// The program has ended: how, and what it wrote after it gave the terminal back.
    fn ended(&mut self) -> (ExitStatus, String) {
        let mut status = None;
        wait("the program ends", || {
            status = self.child.try_wait().unwrap();
            status.is_some()
        });
        assert_eq!(modes(&self.slave), (true, true), "canonical mode and echo are back");
        // (what it wrote last may still be on its way)
        std::thread::sleep(std::time::Duration::from_millis(100));
        let out = self.out();
        let (enter, leave) = (find(&out, ENTER).unwrap(), find(&out, LEAVE));
        let leave = leave.filter(|l| *l > enter).unwrap_or_else(|| panic!("the alternate screen was not left: {:?}", String::from_utf8_lossy(&out)));
        (status.unwrap(), String::from_utf8_lossy(&out[leave..]).into_owned())
    }

    fn note(&self) -> String {
        fs::read_to_string(self.vault.join("Welcome.md")).unwrap()
    }

    /// The program is stopped (as after Ctrl-z: the state `T` of the process).
    fn is_stopped(&self) -> bool {
        let stat = fs::read_to_string(format!("/proc/{}/stat", self.child.id())).unwrap();
        stat.rsplit_once(") ").is_some_and(|(_, rest)| rest.starts_with('T'))
    }

    /// Continue the stopped program (`fg`), and wait until it runs and has taken the
    /// terminal again: a key sent before that would be the terminal's own (canonical mode
    /// takes a Ctrl-z for itself), and never reach the program.
    fn go_on(&self) {
        self.signal(libc::SIGCONT);
        wait("the program runs again", || !self.is_stopped() && modes(&self.slave) == (false, false));
    }
}

fn root(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("nv-tui-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    root
}

/// All can be saved: a signal to end saves the edit and ends the program well, and so does `q`.
#[test]
#[cfg_attr(not(feature = "timing-tests"), ignore = "depends on real time: cargo test --features timing-tests")]
fn a_signal_to_a_running_app_saves_and_ends_well() {
    let root = root("shutdown-well");
    for (n, sig) in [Some(libc::SIGTERM), Some(libc::SIGHUP), Some(libc::SIGINT), None].into_iter().enumerate() {
        let mut run = Run::start(&root, &format!("{n}"));
        run.type_world();
        match sig {
            Some(sig) => run.signal(sig),
            None => {
                // (out of insert mode, then out of the editor, which takes `q` as its own;
                // an Esc alone is taken for the key only after a moment)
                for key in [b"\x1b", b"\x1b", b"q"] {
                    run.keys(key);
                    std::thread::sleep(std::time::Duration::from_millis(300));
                }
            }
        }
        let (status, after) = run.ended();
        assert_eq!((status.code(), status.signal()), (Some(0), None), "{sig:?}: {status:?} {after:?}");
        assert_eq!(run.note(), "hello world", "{sig:?}");
        assert!(!after.contains("notes-vault-tui:"), "{sig:?}: {after:?}");
        // the settings and the tabs are written
        assert!(run.data.iter().any(|d| fs::read_to_string(d.join("settings.json")).is_ok_and(|s| s.contains("Welcome.md"))), "{sig:?}");
    }
    fs::remove_dir_all(&root).unwrap();
}

/// The settings cannot be written when the signal comes (no lock: a folder has the lock
/// file's name): the edit is saved, the terminal given back, and then the program says
/// that the settings were not saved and why, and ends as one that failed.
#[test]
fn a_signal_with_settings_that_cannot_be_written_ends_as_a_failure() {
    let root = root("shutdown-settings");
    for (n, sig) in [libc::SIGTERM, libc::SIGHUP].into_iter().enumerate() {
        let mut run = Run::start(&root, &format!("{n}"));
        for data in &run.data {
            fs::create_dir_all(data).unwrap();
            let _ = fs::remove_file(data.join("settings.json.lock"));
            fs::create_dir(data.join("settings.json.lock")).unwrap();
        }
        run.type_world();
        run.signal(sig);
        let (status, after) = run.ended();
        assert_eq!((status.code(), status.signal()), (Some(1), None), "{status:?} {after:?}");
        assert!(after.contains("notes-vault-tui: the program ended without saving the settings and the open tabs") && after.contains("the lock file of the settings could not be opened") && after.contains("the notes are saved"), "{after:?}");
        assert_eq!(run.note(), "hello world");
        assert!(!run.data.iter().any(|d| d.join("settings.json").exists()));
    }
    fs::remove_dir_all(&root).unwrap();
}

/// An edit that can be written nowhere when the signal comes (its folder takes no writes,
/// and a file stands where the snapshots would go): the program cannot stay, so it says
/// which file's changes are lost and why, once the terminal is given back, and ends as one
/// that failed. The file is as it was. The tabs and the settings are tried for themselves:
/// they are written where they can be (and nothing is said of them), and where they cannot
/// be either, both failures are said.
#[test]
fn a_signal_with_an_edit_that_can_be_kept_nowhere_ends_as_a_failure() {
    let root = root("shutdown-nowhere");
    for (n, settings_blocked) in [false, true].into_iter().enumerate() {
        let mut run = Run::start(&root, &format!("{n}"));
        for data in &run.data {
            fs::create_dir_all(data).unwrap();
            let _ = fs::remove_dir_all(data.join("recovery"));
            fs::write(data.join("recovery"), "").unwrap();
            if settings_blocked {
                let _ = fs::remove_file(data.join("settings.json.lock"));
                fs::create_dir(data.join("settings.json.lock")).unwrap();
            }
        }
        run.type_world();
        // A regular file in place of the vault prevents both the save and a sibling draft,
        // including when the test runner has permission to bypass directory mode bits.
        let moved = run.vault.with_extension("original");
        fs::rename(&run.vault, &moved).unwrap();
        fs::write(&run.vault, "blocked").unwrap();
        run.signal(libc::SIGTERM);
        let (status, after) = run.ended();
        assert_eq!((status.code(), status.signal()), (Some(1), None), "{status:?} {after:?}");
        assert!(after.contains("notes-vault-tui: the program ended with changes that could be saved nowhere, and they are lost:") && after.contains("“Welcome.md”"), "{after:?}");
        assert_eq!(fs::read_to_string(moved.join("Welcome.md")).unwrap(), "hello");
        assert_eq!(fs::read_to_string(&run.vault).unwrap(), "blocked");
        let written = run.data.iter().any(|d| fs::read_to_string(d.join("settings.json")).is_ok_and(|s| s.contains("Welcome.md")));
        if settings_blocked {
            assert!(after.contains("the settings and the open tabs could not be saved either") && after.contains("the lock file of the settings could not be opened"), "{after:?}");
            assert!(!written);
        } else {
            assert!(written, "the tabs were not saved because an edit could not be: {after:?}");
            assert!(!after.contains("settings"), "{after:?}");
        }
    }
    fs::remove_dir_all(&root).unwrap();
}

/// `q` when the settings cannot be written, on a real terminal: the program stays and asks,
/// with why. A burst of `q` (as a terminal sends a key held down: pressed again and again)
/// only tries again; `Esc` stays; `y` is the user's word, and the program ends well (it
/// failed nothing it was not told to give up), the edit saved, the settings not written.
/// With the obstacle gone, `q` in the question saves them and ends.
#[test]
#[cfg_attr(not(feature = "timing-tests"), ignore = "depends on real time: cargo test --features timing-tests")]
fn a_quit_held_back_ends_by_y_only_or_once_all_is_saved() {
    let root = root("quit-held");
    for (n, unblock) in [false, true].into_iter().enumerate() {
        let mut run = Run::start(&root, &format!("{n}"));
        for data in &run.data {
            fs::create_dir_all(data).unwrap();
            let _ = fs::remove_file(data.join("settings.json.lock"));
            fs::create_dir(data.join("settings.json.lock")).unwrap();
        }
        run.type_world();
        for key in [b"\x1b", b"\x1b", b"q"] {
            run.keys(key);
            std::thread::sleep(std::time::Duration::from_millis(300));
        }
        run.shows("the question", "Not quit: not all could be saved");
        run.shows("why", "The settings could not be saved.");
        run.keys(&[b'q'; 40]);
        run.keys(b"\x1b");
        std::thread::sleep(std::time::Duration::from_millis(500));
        assert!(run.child.try_wait().unwrap().is_none(), "a burst of q ended the program");
        assert_eq!(run.note(), "hello world");
        run.keys(b"q");
        std::thread::sleep(std::time::Duration::from_millis(300));
        assert!(run.child.try_wait().unwrap().is_none());
        if unblock {
            for data in &run.data {
                fs::remove_dir(data.join("settings.json.lock")).unwrap();
            }
            run.keys(b"q");
        } else {
            run.keys(b"y");
        }
        let (status, after) = run.ended();
        assert_eq!((status.code(), status.signal()), (Some(0), None), "{unblock}: {status:?} {after:?}");
        assert!(!after.contains("notes-vault-tui:"), "{unblock}: {after:?}");
        assert_eq!(run.note(), "hello world");
        let written = run.data.iter().any(|d| fs::read_to_string(d.join("settings.json")).is_ok_and(|s| s.contains("Welcome.md")));
        assert_eq!(written, unblock);
    }
    fs::remove_dir_all(&root).unwrap();
}

/// Ctrl-c and a `y` right behind it, sent to a real terminal in one go (typed ahead of the
/// screen: the two reach the program together, before it has drawn anything of what the
/// quit found), with an edit that can be kept nowhere: the `y` gives nothing up. The
/// program stays, and draws the question with the file by its name; a `y` typed on seeing
/// that is the user's word, and the program ends well, the file as it was.
///
/// Before that word, the terminal is made too small to show anything: the question is on
/// it no more, and a `y` there gives nothing up either. Made large again, it shows the
/// question anew, and that is what the `y` answers.
#[test]
#[cfg_attr(not(feature = "timing-tests"), ignore = "depends on real time: cargo test --features timing-tests")]
fn a_y_typed_ahead_of_the_question_ends_nothing_on_a_real_terminal() {
    let root = root("quit-typed-ahead");
    let mut run = Run::start(&root, "0");
    for data in &run.data {
        fs::create_dir_all(data).unwrap();
        let _ = fs::remove_dir_all(data.join("recovery"));
        fs::write(data.join("recovery"), "").unwrap();
    }
    run.type_world();
    // (a file in place of the vault, before the autosave is due: neither the note nor a
    // draft next to it can be written)
    let moved = run.vault.with_extension("original");
    fs::rename(&run.vault, &moved).unwrap();
    fs::write(&run.vault, "blocked").unwrap();
    // (out of insert mode, where Ctrl-c quits: Esc alone is a key only after a moment)
    run.keys(b"\x1b");
    std::thread::sleep(std::time::Duration::from_millis(300));
    run.keys(b"\x03y");
    run.shows("the question", "Not quit: not all could be saved");
    // (the words as they stand on the screen: the terminal is sent each with its place)
    let words_from = |run: &Run, from: usize| {
        let out = String::from_utf8_lossy(&run.out()[from..]).into_owned();
        let mut text = String::new();
        let mut rest = out.chars();
        while let Some(c) = rest.next() {
            match c {
                // (an escape sequence, up to the letter that ends it)
                '\x1b' => drop(rest.by_ref().skip(1).find(|c| c.is_ascii_alphabetic())),
                c if !c.is_whitespace() => text.push(c),
                _ => {}
            }
        }
        text
    };
    let words = |run: &Run| words_from(run, 0);
    wait("what is lost, and the keys", || words(&run).contains("Quittingnowlosesthechangesto“Welcome.md”.") && words(&run).contains("yQuitanyway"));
    std::thread::sleep(std::time::Duration::from_millis(300));
    assert!(run.child.try_wait().unwrap().is_none(), "the program ended on a y typed before it asked");
    // too small for the question, then as large as it was
    let before = run.out().len();
    run.resize(28, 5);
    wait("the terminal is said to be too small", || words_from(&run, before).contains("Terminaltoosmall"));
    assert!(!words_from(&run, before).contains("Quitanyway"), "{:?}", words_from(&run, before));
    run.keys(b"y");
    std::thread::sleep(std::time::Duration::from_millis(300));
    assert!(run.child.try_wait().unwrap().is_none(), "the program ended on a y typed with the question off the screen");
    let before = run.out().len();
    run.resize(80, 24);
    wait("the question again", || words_from(&run, before).contains("Quittingnowlosesthechangesto“Welcome.md”.") && words_from(&run, before).contains("yQuitanyway"));
    run.keys(b"y");
    let (status, after) = run.ended();
    assert_eq!((status.code(), status.signal()), (Some(0), None), "{status:?} {after:?}");
    assert!(!after.contains("notes-vault-tui:"), "{after:?}");
    assert_eq!(fs::read_to_string(moved.join("Welcome.md")).unwrap(), "hello");
    assert_eq!(fs::read_to_string(&run.vault).unwrap(), "blocked");
    fs::remove_dir_all(&root).unwrap();
}

/// The other program of the test below (`notes_core::test_hooks::Peer`): this test binary run
/// again; as a test of its own it does nothing.
#[test]
fn another_program_holds_the_settings() {
    notes_core::test_hooks::settings_peer();
}

/// `q` on a real terminal while another program (another process) holds the lock of the
/// settings: the program does not hang on it. It says that the settings are being saved, a
/// burst of `q` (a key held down) and an Esc later it is back where it was, and takes what
/// is typed. `q` again waits again, and when the other program has saved and let go, the
/// program ends well by itself: the edit saved, and the settings holding what both wrote.
#[test]
#[cfg_attr(not(feature = "timing-tests"), ignore = "depends on real time: cargo test --features timing-tests")]
fn a_quit_takes_keys_while_another_program_holds_the_settings() {
    use notes_core::test_hooks::Peer;
    let root = root("quit-lock");
    let mut run = Run::start(&root, "0");
    // (whichever folder the program keeps its data in)
    let peers = run.data.each_ref().map(|data| Peer::hold(data, "another_program_holds_the_settings"));
    run.type_world();
    for key in [b"\x1b", b"\x1b", b"q"] {
        run.keys(key);
        std::thread::sleep(std::time::Duration::from_millis(300));
    }
    // (the title, which is drawn in one piece: of plain text only what changed on the
    // screen is sent, word by word)
    run.shows("that it waits for the other program", "Saving the settings");
    run.shows("why", "Another");
    assert!(find(&run.out(), b"Not quit").is_none(), "nothing has failed");
    // forty more, then Esc: each would wait ten seconds for the lock if any did
    run.keys(&[b'q'; 40]);
    run.keys(b"\x1b");
    std::thread::sleep(std::time::Duration::from_millis(300));
    run.keys(b"eA again");
    run.shows("what is typed after the quit was given up", "again");
    assert!(run.child.try_wait().unwrap().is_none(), "the program ended while the settings were not saved");
    assert!(!run.data.iter().any(|d| d.join("settings.json").exists()), "written without the lock");
    for key in [b"\x1b", b"\x1b", b"q"] {
        run.keys(key);
        std::thread::sleep(std::time::Duration::from_millis(300));
    }
    assert!(run.child.try_wait().unwrap().is_none(), "the program ended while the settings were not saved");
    // the other program saves a layout of its own, and lets go
    for peer in peers {
        peer.release(r#"{"workspaces": {"Theirs": "true\tfalse\n0"}}"#);
    }
    let (status, after) = run.ended();
    assert_eq!((status.code(), status.signal()), (Some(0), None), "{status:?} {after:?}");
    assert!(!after.contains("notes-vault-tui:"), "{after:?}");
    assert_eq!(run.note(), "hello world again");
    let both = |d: &PathBuf| fs::read_to_string(d.join("settings.json")).is_ok_and(|s| s.contains("Welcome.md") && s.contains("Theirs"));
    assert!(run.data.iter().any(both), "{:?}", run.data.each_ref().map(|d| fs::read_to_string(d.join("settings.json"))));
    fs::remove_dir_all(&root).unwrap();
}

/// A real stop (Ctrl-z) and a real quit with an edit that only the snapshots can take, of a
/// note whose path is too long for the name of its snapshot folder: the copy is kept in a
/// folder that says which note it is for, once for the same text; while that folder says
/// another note the program is neither stopped nor left (the copy would be found for no
/// file after a new start), and what the folder says stays; with that gone the program
/// leaves well, and the vault opened anew lists the copy for the file in its file recovery.
#[test]
#[cfg_attr(not(feature = "timing-tests"), ignore = "depends on real time: cargo test --features timing-tests")]
fn a_stop_and_a_quit_keep_a_long_paths_edit_only_where_the_file_recovery_finds_it() {
    use notes_core::paths::path_bytes;
    use notes_core::snapshots::{SNAP_PATH, snap_key};
    let root = root("shutdown-long");
    let (folder, file) = ("a".repeat(160), format!("{}.md", "b".repeat(120)));
    let rel = PathBuf::from(&folder).join(&file);
    let mut run = Run::start_on(&root, "0", &rel);
    run.type_world();
    run.keys(b"\x1b");
    std::thread::sleep(std::time::Duration::from_millis(300));
    // neither the file nor a draft next to it can be written: a file stands where its folder was
    let (sub, moved) = (run.vault.join(&folder), run.vault.join("moved aside"));
    fs::rename(&sub, &moved).unwrap();
    fs::write(&sub, "blocked").unwrap();
    // the snapshot folder of the note, wherever the program keeps its data
    let (key, shortened) = snap_key(&rel);
    assert!(shortened);
    let snaps = || -> Option<PathBuf> {
        run.data.iter().flat_map(|d| fs::read_dir(d.join("recovery")).into_iter().flatten().flatten()).map(|vault| vault.path().join(&key)).find(|dir| dir.is_dir())
    };
    let copies = |dir: &Path| -> Vec<String> {
        let mut all: Vec<String> = fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).filter(|n| n != SNAP_PATH).collect();
        all.sort();
        all
    };
    // stopped: the edit is in one copy there, and the folder says the note
    run.keys(b"\x1a");
    wait("the program is stopped", || run.is_stopped());
    let dir = snaps().expect("a snapshot folder of the note");
    let said = dir.join(SNAP_PATH);
    let first = copies(&dir);
    assert_eq!((first.len(), fs::read(&said).unwrap()), (1, path_bytes(&rel)));
    assert_eq!(fs::read_to_string(dir.join(&first[0])).unwrap(), "hello world");
    // continued and stopped again: the same copy stands for the same text
    run.go_on();
    run.keys(b"\x1a");
    wait("the program is stopped again", || run.is_stopped());
    assert_eq!((copies(&dir), fs::read(&said).unwrap()), (first.clone(), path_bytes(&rel)));
    // the folder says another note now: not stopped, not left, and nothing of it changed
    let other = path_bytes(&PathBuf::from(&folder).join(format!("{}.md", "c".repeat(120))));
    fs::write(&said, &other).unwrap();
    run.go_on();
    run.keys(b"\x1a");
    run.shows("that it was not stopped", "stopped:");
    std::thread::sleep(std::time::Duration::from_millis(300));
    assert!(!run.is_stopped() && run.child.try_wait().unwrap().is_none());
    for key in [b"\x1b", b"q"] {
        run.keys(key);
        std::thread::sleep(std::time::Duration::from_millis(300));
    }
    run.shows("the question", "Not quit: not all could be saved");
    assert!(run.child.try_wait().unwrap().is_none(), "left with a copy the file recovery cannot find");
    assert_eq!((copies(&dir), fs::read(&said).unwrap()), (first.clone(), other));
    // nothing says whose folder it is: said anew, the edit kept there, and `q` leaves well
    fs::remove_file(&said).unwrap();
    run.keys(b"q");
    let (status, after) = run.ended();
    assert_eq!((status.code(), status.signal()), (Some(0), None), "{status:?} {after:?}");
    assert!(find(&run.out(), b"notes-vault-tui:").is_none(), "{after:?}");
    assert_eq!(fs::read(&said).unwrap(), path_bytes(&rel));
    assert_eq!(fs::read_to_string(moved.join(&file)).unwrap(), "hello", "the edit is not on disk");
    // a new start on the data the program left: the file recovery finds the copy for the file
    fs::remove_file(&sub).unwrap();
    fs::rename(&moved, &sub).unwrap();
    let data = run.data.iter().find(|d| dir.starts_with(d)).unwrap().clone();
    notes_core::test_hooks::DATA_DIR.set(Some(data));
    let vault = notes_core::vault::Vault::open(run.vault.clone());
    let listed = vault.snapshot_files();
    assert!(matches!(&listed[..], [e] if e.dests == [rel.clone()] && !e.legacy && e.dirs == [dir.clone()]), "{listed:?}");
    let newest = vault.snapshots(&rel);
    assert_eq!(notes_core::snapshots::read_snap(&newest[0].path).unwrap(), "hello world");
    notes_core::test_hooks::DATA_DIR.set(None);
    fs::remove_dir_all(&root).unwrap();
}

/// A real stop (Ctrl-z) and a real quit with an edit that only the snapshots can take,
/// while the folder of the note's snapshots takes files and cannot be listed: a copy
/// written there would be found by no file recovery after a new start. The program is
/// neither stopped nor left and writes nothing there; once the folder can be listed, `q`
/// leaves well with the edit in one copy, which the vault opened anew lists for the file.
#[test]
#[cfg_attr(not(feature = "timing-tests"), ignore = "depends on real time: cargo test --features timing-tests")]
fn a_stop_and_a_quit_are_held_while_the_snapshots_of_the_note_cannot_be_listed() {
    use notes_core::snapshots::snap_key;
    use notes_core::test_hooks::DATA_DIR;
    use std::os::unix::fs::PermissionsExt;
    let root = root("shutdown-unlisted");
    let rel = Path::new("Sub/Welcome.md");
    let mut run = Run::start_on(&root, "0", rel);
    run.type_world();
    run.keys(b"\x1b");
    std::thread::sleep(std::time::Duration::from_millis(300));
    // neither the file nor a draft next to it can be written: a file stands where its folder was
    let (sub, moved) = (run.vault.join("Sub"), run.vault.join("moved aside"));
    fs::rename(&sub, &moved).unwrap();
    fs::write(&sub, "blocked").unwrap();
    // the snapshot folder of the note, wherever the program keeps its data: there, and closed
    let folders = run.data.clone().map(|data| {
        DATA_DIR.set(Some(data));
        let folder = notes_core::vault::Vault::open(run.vault.clone()).recovery_dir().unwrap().join(snap_key(rel).0);
        DATA_DIR.set(None);
        fs::create_dir_all(&folder).unwrap();
        folder
    });
    let mode = |m: u32| folders.iter().for_each(|f| fs::set_permissions(f, fs::Permissions::from_mode(m)).unwrap());
    let copies = || -> Vec<PathBuf> { folders.iter().flat_map(|f| fs::read_dir(f).unwrap().map(|e| e.unwrap().path())).collect() };
    mode(0o300);
    run.keys(b"\x1a");
    if fs::read_dir(&folders[0]).is_err() {
        run.shows("that it was not stopped", "stopped:");
        std::thread::sleep(std::time::Duration::from_millis(300));
        assert!(!run.is_stopped() && run.child.try_wait().unwrap().is_none());
        for key in [b"\x1b", b"q"] {
            run.keys(key);
            std::thread::sleep(std::time::Duration::from_millis(300));
        }
        run.shows("the question", "Not quit: not all could be saved");
        assert!(run.child.try_wait().unwrap().is_none(), "left with a copy the file recovery cannot find");
        mode(0o755);
        assert_eq!(copies(), Vec::<PathBuf>::new(), "written where no one would find it");
    } else {
        // (a user who may read every folder lists it: stopped with the copy, as below)
        wait("the program is stopped", || run.is_stopped());
        mode(0o755);
        run.go_on();
        run.keys(b"\x1b");
        std::thread::sleep(std::time::Duration::from_millis(300));
    }
    // it can be listed: `q` tries again, keeps the edit there and leaves well
    run.keys(b"q");
    let (status, after) = run.ended();
    assert_eq!((status.code(), status.signal()), (Some(0), None), "{status:?} {after:?}");
    assert!(find(&run.out(), b"notes-vault-tui:").is_none(), "{after:?}");
    let kept = copies();
    assert_eq!((kept.len(), fs::read_to_string(&kept[0]).unwrap().as_str()), (1, "hello world"), "{kept:?}");
    assert_eq!(fs::read_to_string(moved.join("Welcome.md")).unwrap(), "hello", "the edit is not on disk");
    // a new start on the data the program left: the file recovery finds the copy for the file
    fs::remove_file(&sub).unwrap();
    fs::rename(&moved, &sub).unwrap();
    let data = run.data.iter().find(|d| kept[0].starts_with(d)).unwrap().clone();
    DATA_DIR.set(Some(data));
    let vault = notes_core::vault::Vault::open(run.vault.clone());
    let listed = vault.snapshot_files();
    assert!(matches!(&listed[..], [e] if e.dests == [rel] && !e.legacy), "{listed:?}");
    let newest = vault.snapshots(rel);
    assert_eq!((newest[0].path.clone(), notes_core::snapshots::read_snap(&newest[0].path).unwrap()), (kept[0].clone(), "hello world".to_string()));
    DATA_DIR.set(None);
    fs::remove_dir_all(&root).unwrap();
}
