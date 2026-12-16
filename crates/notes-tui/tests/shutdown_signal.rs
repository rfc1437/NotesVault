//! `notes-vault-tui` ended from outside while it runs (SIGTERM, SIGHUP, SIGINT), and left
//! with `q`, on a real pseudo-terminal, as a shell would run it: the edit not saved yet is
//! saved, the terminal is given back, and the program ends well. Where not all could be
//! saved (the settings cannot be written; an edit can be kept nowhere), it says what was
//! left on the screen of the shell, after the terminal was given back, and ends as a
//! program that failed. While another program holds the lock of the settings, `q` does
//! not hang: the quit is asked about, and goes through once the settings can be written.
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
            program.pre_exec(|| {
                if libc::setsid() < 0 || libc::ioctl(0, libc::TIOCSCTTY, 0) < 0 {
                    Err(std::io::Error::last_os_error())
                } else {
                    Ok(())
                }
            });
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
        let data = [
            home.join(format!("notesvault-test-data-{}", child.id())),
            home.join("notesvault"),
        ];
        let run = Run {
            child,
            master,
            slave,
            seen,
            vault,
            data,
        };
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
        File::from(self.master.try_clone().unwrap())
            .write_all(keys)
            .unwrap();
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
        assert_eq!(
            modes(&self.slave),
            (true, true),
            "canonical mode and echo are back"
        );
        // (what it wrote last may still be on its way)
        std::thread::sleep(std::time::Duration::from_millis(100));
        let out = self.out();
        let (enter, leave) = (find(&out, ENTER).unwrap(), find(&out, LEAVE));
        let leave = leave.filter(|l| *l > enter).unwrap_or_else(|| {
            panic!(
                "the alternate screen was not left: {:?}",
                String::from_utf8_lossy(&out)
            )
        });
        (
            status.unwrap(),
            String::from_utf8_lossy(&out[leave..]).into_owned(),
        )
    }

    fn note(&self) -> String {
        fs::read_to_string(self.vault.join("Welcome.md")).unwrap()
    }
}

fn root(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("nv-tui-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    root
}

/// All can be saved: a signal to end saves the edit and ends the program well, and so does `q`.
#[test]
#[cfg_attr(
    not(feature = "timing-tests"),
    ignore = "depends on real time: cargo test --features timing-tests"
)]
fn a_signal_to_a_running_app_saves_and_ends_well() {
    let root = root("shutdown-well");
    for (n, sig) in [
        Some(libc::SIGTERM),
        Some(libc::SIGHUP),
        Some(libc::SIGINT),
        None,
    ]
    .into_iter()
    .enumerate()
    {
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
        assert_eq!(
            (status.code(), status.signal()),
            (Some(0), None),
            "{sig:?}: {status:?} {after:?}"
        );
        assert_eq!(run.note(), "hello world", "{sig:?}");
        assert!(!after.contains("notes-vault-tui:"), "{sig:?}: {after:?}");
        // the settings and the tabs are written
        assert!(
            run.data
                .iter()
                .any(|d| fs::read_to_string(d.join("settings.json"))
                    .is_ok_and(|s| s.contains("Welcome.md"))),
            "{sig:?}"
        );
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
        assert_eq!(
            (status.code(), status.signal()),
            (Some(1), None),
            "{status:?} {after:?}"
        );
        assert!(
            after.contains(
                "notes-vault-tui: the program ended without saving the settings and the open tabs"
            ) && after.contains("the lock file of the settings could not be opened")
                && after.contains("the notes are saved"),
            "{after:?}"
        );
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
        assert_eq!(
            (status.code(), status.signal()),
            (Some(1), None),
            "{status:?} {after:?}"
        );
        assert!(after.contains("notes-vault-tui: the program ended with changes that could be saved nowhere, and they are lost:") && after.contains("“Welcome.md”"), "{after:?}");
        assert_eq!(
            fs::read_to_string(moved.join("Welcome.md")).unwrap(),
            "hello"
        );
        assert_eq!(fs::read_to_string(&run.vault).unwrap(), "blocked");
        let written = run.data.iter().any(|d| {
            fs::read_to_string(d.join("settings.json")).is_ok_and(|s| s.contains("Welcome.md"))
        });
        if settings_blocked {
            assert!(
                after.contains("the settings and the open tabs could not be saved either")
                    && after.contains("the lock file of the settings could not be opened"),
                "{after:?}"
            );
            assert!(!written);
        } else {
            assert!(
                written,
                "the tabs were not saved because an edit could not be: {after:?}"
            );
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
#[cfg_attr(
    not(feature = "timing-tests"),
    ignore = "depends on real time: cargo test --features timing-tests"
)]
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
        assert!(
            run.child.try_wait().unwrap().is_none(),
            "a burst of q ended the program"
        );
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
        assert_eq!(
            (status.code(), status.signal()),
            (Some(0), None),
            "{unblock}: {status:?} {after:?}"
        );
        assert!(!after.contains("notes-vault-tui:"), "{unblock}: {after:?}");
        assert_eq!(run.note(), "hello world");
        let written = run.data.iter().any(|d| {
            fs::read_to_string(d.join("settings.json")).is_ok_and(|s| s.contains("Welcome.md"))
        });
        assert_eq!(written, unblock);
    }
    fs::remove_dir_all(&root).unwrap();
}

/// The other program of the test below (`notes_core::test_hooks::Peer`): this test binary run
/// again; as a test of its own it does nothing.
#[test]
fn another_program_holds_the_settings() {
    notes_core::test_hooks::settings_peer();
}

/// `q` on a real terminal while another program (another process) holds the lock of the
/// settings: the program does not hang on it. It says that not all could be saved, an Esc
/// later it is back where it was, and takes what is typed. Once the other program has saved
/// and let go, `q` ends the program well: the edit saved, and the settings holding what
/// both wrote.
#[test]
#[cfg_attr(
    not(feature = "timing-tests"),
    ignore = "depends on real time: cargo test --features timing-tests"
)]
fn a_quit_takes_keys_while_another_program_holds_the_settings() {
    use notes_core::test_hooks::Peer;
    let root = root("quit-lock");
    let mut run = Run::start(&root, "0");
    // (whichever folder the program keeps its data in)
    let peers = run
        .data
        .each_ref()
        .map(|data| Peer::hold(data, "another_program_holds_the_settings"));
    run.type_world();
    for key in [b"\x1b", b"\x1b", b"q"] {
        run.keys(key);
        std::thread::sleep(std::time::Duration::from_millis(300));
    }
    run.shows("that the quit is held back", "Not quit");
    run.keys(b"\x1b");
    std::thread::sleep(std::time::Duration::from_millis(300));
    run.keys(b"eA again");
    run.shows("what is typed after the quit was given up", "again");
    assert!(
        run.child.try_wait().unwrap().is_none(),
        "the program ended while the settings were not saved"
    );
    assert!(
        !run.data.iter().any(|d| d.join("settings.json").exists()),
        "written without the lock"
    );
    // the other program saves a layout of its own, and lets go
    for peer in peers {
        peer.release(r#"{"workspaces": {"Theirs": "true\tfalse\n0"}}"#);
    }
    for key in [b"\x1b", b"\x1b", b"q"] {
        run.keys(key);
        std::thread::sleep(std::time::Duration::from_millis(300));
    }
    let (status, after) = run.ended();
    assert_eq!(
        (status.code(), status.signal()),
        (Some(0), None),
        "{status:?} {after:?}"
    );
    assert!(!after.contains("notes-vault-tui:"), "{after:?}");
    assert_eq!(run.note(), "hello world again");
    let both = |d: &PathBuf| {
        fs::read_to_string(d.join("settings.json"))
            .is_ok_and(|s| s.contains("Welcome.md") && s.contains("Theirs"))
    };
    assert!(
        run.data.iter().any(both),
        "{:?}",
        run.data
            .each_ref()
            .map(|d| fs::read_to_string(d.join("settings.json")))
    );
    fs::remove_dir_all(&root).unwrap();
}
