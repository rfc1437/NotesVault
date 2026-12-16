//! What the tests on a real pseudo-terminal share: the terminal, its modes, and the waiting.
#![allow(dead_code)]
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::time::{Duration, Instant};

/// A pseudo-terminal of 80×24: the side of the terminal emulator, and the side of the program.
pub fn pty() -> (OwnedFd, OwnedFd) {
    let (mut master, mut slave) = (0, 0);
    let size = libc::winsize {
        ws_row: 24,
        ws_col: 80,
        ws_xpixel: 0,
        ws_ypixel: 0,
    };
    // SAFETY: valid pointers for the two descriptors, which are ours from here on
    unsafe {
        assert_eq!(
            libc::openpty(
                &mut master,
                &mut slave,
                std::ptr::null_mut(),
                std::ptr::null(),
                &size
            ),
            0,
            "{}",
            std::io::Error::last_os_error()
        );
        (OwnedFd::from_raw_fd(master), OwnedFd::from_raw_fd(slave))
    }
}

/// (canonical, echo) of the terminal.
pub fn modes(tty: &OwnedFd) -> (bool, bool) {
    // SAFETY: a zeroed termios is filled by the call
    let t = unsafe {
        let mut t: libc::termios = std::mem::zeroed();
        assert_eq!(
            libc::tcgetattr(tty.as_raw_fd(), &mut t),
            0,
            "{}",
            std::io::Error::last_os_error()
        );
        t
    };
    (t.c_lflag & libc::ICANON != 0, t.c_lflag & libc::ECHO != 0)
}

/// Wait until `done` says so, for five seconds at most.
pub fn wait(what: &str, mut done: impl FnMut() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "waited in vain: {what}"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

pub const ENTER: &[u8] = b"\x1b[?1049h";
pub const LEAVE: &[u8] = b"\x1b[?1049l";

pub fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

/// The program a test started, ended with the test: where the test failed before it ended
/// it, it is killed (and waited for), not left running.
pub struct Ends(pub std::process::Child);

impl std::ops::Deref for Ends {
    type Target = std::process::Child;
    fn deref(&self) -> &std::process::Child {
        &self.0
    }
}

impl std::ops::DerefMut for Ends {
    fn deref_mut(&mut self) -> &mut std::process::Child {
        &mut self.0
    }
}

impl Drop for Ends {
    fn drop(&mut self) {
        if self.0.try_wait().ok().flatten().is_none() {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}
