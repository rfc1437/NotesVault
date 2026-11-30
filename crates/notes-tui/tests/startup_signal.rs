//! `notes-vault-tui` told to end (SIGTERM, SIGHUP, SIGINT) while it starts, the terminal
//! taken already and the settings still being read: the terminal is given back (no raw mode,
//! the screen of the shell), and the program ends as the signal ends one. On a real
//! pseudo-terminal, as a shell would run it.
#![cfg(target_os = "linux")]
use std::fs::{self, File};
use std::io::{Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::process::ExitStatusExt;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// A pseudo-terminal of 80×24: the side of the terminal emulator, and the side of the program.
fn pty() -> (OwnedFd, OwnedFd) {
    let (mut master, mut slave) = (0, 0);
    let size = libc::winsize { ws_row: 24, ws_col: 80, ws_xpixel: 0, ws_ypixel: 0 };
    // SAFETY: valid pointers for the two descriptors, which are ours from here on
    unsafe {
        assert_eq!(libc::openpty(&mut master, &mut slave, std::ptr::null_mut(), std::ptr::null(), &size), 0, "{}", std::io::Error::last_os_error());
        (OwnedFd::from_raw_fd(master), OwnedFd::from_raw_fd(slave))
    }
}

/// (canonical, echo) of the terminal.
fn modes(tty: &OwnedFd) -> (bool, bool) {
    // SAFETY: a zeroed termios is filled by the call
    let t = unsafe {
        let mut t: libc::termios = std::mem::zeroed();
        assert_eq!(libc::tcgetattr(tty.as_raw_fd(), &mut t), 0, "{}", std::io::Error::last_os_error());
        t
    };
    (t.c_lflag & libc::ICANON != 0, t.c_lflag & libc::ECHO != 0)
}

/// Wait until `done` says so, for five seconds at most.
fn wait(what: &str, mut done: impl FnMut() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(start.elapsed() < Duration::from_secs(5), "waited in vain: {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

const ENTER: &[u8] = b"\x1b[?1049h";
const LEAVE: &[u8] = b"\x1b[?1049l";

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

#[test]
fn a_signal_while_the_app_starts_gives_the_terminal_back() {
    let root = std::env::temp_dir().join(format!("nv-tui-startup-signal-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    for (n, sig) in [libc::SIGTERM, libc::SIGHUP, libc::SIGINT].into_iter().enumerate() {
        let (vault, home) = (root.join(format!("V{n}")), root.join(format!("home{n}")));
        fs::create_dir_all(&vault).unwrap();
        fs::create_dir_all(&home).unwrap();
        let (master, slave) = pty();
        assert_eq!(modes(&slave), (true, true), "a terminal as a shell has it");
        // what the program writes to the terminal
        let seen = Arc::new(Mutex::new(Vec::new()));
        let mut from = File::from(master.try_clone().unwrap());
        let into = seen.clone();
        std::thread::spawn(move || {
            let mut buf = [0; 4096];
            while let Ok(n @ 1..) = from.read(&mut buf) {
                into.lock().unwrap().extend_from_slice(&buf[..n]);
            }
        });
        // the shell waits for a line and becomes the program then (the same process): its
        // data folder, which has the number of the process in its name in a test build, can
        // be laid out before it starts
        let mut child = Command::new("sh")
            .args(["-c", "read _ && exec \"$0\" \"$@\""])
            .arg(env!("CARGO_BIN_EXE_notes-vault-tui"))
            .arg(&vault)
            .env("HOME", &home)
            .env("XDG_DATA_HOME", &home)
            .env("TMPDIR", &home)
            .env("TERM", "xterm-256color")
            .stdin(Stdio::from(slave.try_clone().unwrap()))
            .stdout(Stdio::from(slave.try_clone().unwrap()))
            .stderr(Stdio::from(slave.try_clone().unwrap()))
            .spawn()
            .unwrap();
        // Damaged settings, and their lock held by another program (this one): the start
        // waits for the lock to keep the damaged file aside, for ten seconds, the terminal
        // taken. (Both places a build looks for its data folder: a test build's, a release's.)
        let mut locks = vec![];
        for data in [home.join(format!("notesvault-test-data-{}", child.id())), home.join("notesvault")] {
            fs::create_dir_all(&data).unwrap();
            fs::write(data.join("settings.json"), "{ not json").unwrap();
            let lock = File::create(data.join("settings.json.lock")).unwrap();
            lock.lock().unwrap();
            locks.push((data, lock));
        }
        File::from(master.try_clone().unwrap()).write_all(b"\n").unwrap();
        wait("the terminal is taken", || find(&seen.lock().unwrap(), ENTER).is_some());
        assert_eq!(modes(&slave), (false, false), "raw mode");
        // the start goes no further: it waits for the lock
        std::thread::sleep(Duration::from_millis(300));
        assert!(child.try_wait().unwrap().is_none(), "the program ended by itself");
        assert!(find(&seen.lock().unwrap(), LEAVE).is_none());
        assert!(fs::read_dir(&vault).unwrap().next().is_none(), "the start is past the settings: the vault was opened");

        let sent = Instant::now();
        // SAFETY: a signal to our own child, which has not been waited for
        assert_eq!(unsafe { libc::kill(child.id() as i32, sig) }, 0);
        let mut status = None;
        wait("the program ends", || {
            status = child.try_wait().unwrap();
            status.is_some()
        });
        let status = status.unwrap();
        // (well before the wait for the lock is over: the signal ended it, not the start)
        assert!(sent.elapsed() < Duration::from_secs(3), "{:?}", sent.elapsed());
        assert_eq!(status.signal(), Some(sig), "ended as the signal ends a program: {status:?}");
        assert_eq!(modes(&slave), (true, true), "canonical mode and echo are back");
        let out = seen.lock().unwrap().clone();
        let (enter, leave) = (find(&out, ENTER).unwrap(), find(&out, LEAVE));
        assert!(leave.is_some_and(|l| l > enter), "the alternate screen was not left: {:?}", String::from_utf8_lossy(&out));
        // nothing of the start was done meanwhile
        assert!(fs::read_dir(&vault).unwrap().next().is_none(), "the vault was opened");
        for (data, _) in &locks {
            let mut names: Vec<_> = fs::read_dir(data).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
            names.sort();
            assert_eq!(names, ["settings.json", "settings.json.lock"]);
            assert_eq!(fs::read(data.join("settings.json")).unwrap(), b"{ not json");
        }
    }
    fs::remove_dir_all(&root).unwrap();
}
