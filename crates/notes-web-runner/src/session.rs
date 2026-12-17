//! The session this program takes at `Start`, the folder it keeps the browser's home in
//! (and Ladybird's profile), what it starts there — Ladybird's driver, or each run of
//! Obscura — and their end; and the clearing of what a helper that was killed left behind.
//!
//! Ladybird's programs do not end by themselves when their parent does, and a death signal
//! reaches the driver alone (LINUXWEBVIEWPLAN §7). This program's own are found by the
//! session they are in (`/proc/<pid>/stat`): its own from `Start` on, which no process but
//! its descendants can be in. Those of a helper that was killed carry its **token**: a
//! random value written into its folder, and given to the driver as an entry of
//! `XDG_DATA_DIRS` (`<folder>/token-<token>`, a folder that is not there) — the one
//! variable among those Ladybird hands on to each of its programs that can carry it. A
//! process without that token is never signalled, whatever it names or whatever session it
//! is in: a Ladybird left behind is the lesser evil.
use std::fs;
use std::io::Read;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// What there is to end: the driver started, and the session opened on it. Its lock is
/// taken by the end for good, and by the start while it makes the folder and starts the
/// driver: what the start makes is ended, or not made at all.
struct State {
    /// the driver, once started
    driver: Option<i32>,
    /// the address of the WebDriver session, once there is one
    session: Option<String>,
}

static STATE: Mutex<State> = Mutex::new(State {
    driver: None,
    session: None,
});

/// All of the end, from its start to the exit: well within the second the app gives this
/// program before it kills it (LINUXWEBVIEWPLAN §4.2), which would leave Ladybird to the
/// next `Start`.
const END: Duration = Duration::from_millis(700);
/// Within the end: until when the driver may close its session (it answers in
/// milliseconds, where it is not busy with a page that loads) …
const CLOSE_BY: Duration = Duration::from_millis(200);
/// … the browser's programs may end by themselves once it did …
const GONE_BY: Duration = Duration::from_millis(330);
/// … and those still there have had `SIGTERM`, before `SIGKILL`.
const KILL_BY: Duration = Duration::from_millis(480);
/// How long the processes of a helper that was killed have after `SIGTERM`, before
/// `SIGKILL` (at `Start`, with no app waiting on a second).
const TERM_WAIT: Duration = Duration::from_millis(500);
/// The longest path of a socket (`sun_path`, its closing zero not counted).
const SOCKET_MAX: usize = 107;
/// What Ladybird's driver adds to the runtime folder for its socket, at most:
/// `/webdriver/session_<pid, 7 digits at most>_<session, a UUID>`.
const SOCKET_NAME: usize = "/webdriver/session_".len() + 7 + 1 + 36;

fn state() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Take a session of its own (`setsid`): every process the driver starts is in it, and
/// can be found again.
pub fn take() -> Result<(), String> {
    // SAFETY: `setsid` takes nothing and touches no memory of ours; it fails (−1) only for a
    // process group leader, which the app does not make of this program.
    if unsafe { libc::setsid() } == -1 {
        return Err("The helper could not take a session of its own.".into());
    }
    Ok(())
}

/// This program's folder, made by `make`: the browser's home in it, and the mark of its
/// token that each process started in it carries.
pub struct Folder {
    pub path: PathBuf,
    /// the home the browser is given (`HOME` and the `XDG_…` folders in it)
    pub home: PathBuf,
    mark: String,
}

impl Folder {
    /// `program`, to be started in this folder: with the home of the folder and its mark,
    /// without a terminal's input or output.
    pub fn command(&self, program: &str) -> Command {
        let dirs = std::env::var("XDG_DATA_DIRS")
            .ok()
            .filter(|dirs| !dirs.is_empty())
            .unwrap_or_else(|| "/usr/local/share:/usr/share".into());
        let mut command = Command::new(program);
        command
            .env("XDG_DATA_DIRS", format!("{dirs}:{}", self.mark))
            .env("HOME", &self.home)
            .env("XDG_CONFIG_HOME", self.home.join(".config"))
            .env("XDG_DATA_HOME", self.home.join(".local/share"))
            .env("XDG_CACHE_HOME", self.home.join(".cache"))
            .env("XDG_DOWNLOAD_DIR", self.home.join("Downloads"))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        command
    }
}

/// Make this program's folder anew, with its token and a home of its own in it. Not where
/// the end has begun.
pub fn make() -> Result<Folder, String> {
    let _state = state();
    let path = folder()?;
    let made = |e: std::io::Error| format!("The helper could not make its folder: {e}");
    // (anew: one of a helper before with this pid was cleared by `clear_dead`)
    fs::DirBuilder::new()
        .mode(0o700)
        .create(&path)
        .map_err(made)?;
    let token = token()?;
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path.join("token"))
        .and_then(|mut file| std::io::Write::write_all(&mut file, token.as_bytes()))
        .map_err(made)?;
    // (a home of its own in the folder: what a browser keeps of the user's — a download
    // above all, which Ladybird saves to the user's downloads folder — goes there, and with
    // the folder; these are of the variables Ladybird hands on to each of its programs)
    let home = path.join("home");
    fs::DirBuilder::new()
        .mode(0o700)
        .create(&home)
        .map_err(made)?;
    Ok(Folder {
        mark: mark(&path, &token),
        path,
        home,
    })
}

/// Start `command`, made by `Folder::command`; `driver`: it is the driver, whose session is
/// closed at the end and whose socket is looked for (Ladybird's). Not where the end has
/// begun: what is started is ended.
pub fn spawn(command: &mut Command, driver: bool) -> std::io::Result<Child> {
    let mut state = state();
    let child = command.spawn()?;
    if driver {
        state.driver = Some(child.id() as i32);
        if let Ok(folder) = folder() {
            let _ = fs::write(folder.join("driver"), child.id().to_string());
        }
    }
    Ok(child)
}

/// Make this program's folder anew, with its token, and start Ladybird's driver `program`
/// in it, listening on `port`, asking pages in `languages`. Not where the end has begun.
pub fn launch(program: &str, port: u16, languages: &[String]) -> Result<Child, String> {
    let folder = make()?;
    let profile = profile(&folder.path, languages)
        .map_err(|e| format!("The helper could not make its folder: {e}"))?;
    let mut command = folder.command(program);
    command
        .args(["--headless", "--listen-address", "127.0.0.1", "--port"])
        .arg(port.to_string())
        .arg("--profile-path")
        .arg(&profile);
    spawn(&mut command, true).map_err(|e| format!("Ladybird could not be started ({program}): {e}"))
}

/// The browser's profile in `folder`, made anew (`profile`; ended with the folder), which
/// asks pages in `languages`: Ladybird's own settings file of a profile
/// (`config/Settings.json`), with them alone; what it leaves out is Ladybird's default.
/// (Ladybird has no switch for its languages, and a profile it makes for itself asks in
/// `en-US, en` whatever the system's language; an absolute path is its condition.) A tag
/// that is not one of letters, digits and `-` is left out.
fn profile(folder: &Path, languages: &[String]) -> std::io::Result<PathBuf> {
    let profile = folder.join("profile");
    let config = profile.join("config");
    fs::DirBuilder::new()
        .mode(0o700)
        .recursive(true)
        .create(&config)?;
    let tags: Vec<&str> = languages
        .iter()
        .map(String::as_str)
        .filter(|tag| {
            (1..=35).contains(&tag.len())
                && tag.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
        .collect();
    if !tags.is_empty() {
        let settings = serde_json::json!({ "languages": tags });
        fs::write(config.join("Settings.json"), settings.to_string())?;
    }
    Ok(profile)
}

/// The WebDriver session at `url` is the one to close at the end.
pub fn opened(url: String) {
    state().session = Some(url);
}

/// End: the WebDriver session closed, every other process of this program's session ended,
/// the folder deleted, all within `END`; then this program exits with `code`. Whoever comes
/// first — the thread that reads stdin, or the one that answers — ends it; the other waits
/// for the exit, and nothing is started any more.
pub fn end(code: i32) -> ! {
    let begun = Instant::now();
    let state = state();
    let closed = state.session.as_deref().is_some_and(|url| {
        crate::driver::agent(CLOSE_BY)
            .delete(url)
            .call()
            .is_ok_and(|answer| answer.status().is_success())
    });
    let me = std::process::id() as i32;
    // (only a session of its own: before `Start` it is the app's, or a terminal's)
    if read(me).is_some_and(|p| p.session == me) {
        if closed {
            // (the browser's programs end by themselves once their session is closed: they
            // are given a moment for it before any signal, the driver alone stays)
            while begun.elapsed() < GONE_BY
                && processes()
                    .iter()
                    .any(|p| p.session == me && p.pid != me && Some(p.pid) != state.driver)
            {
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        stop(
            |p| p.session == me && p.pid != me,
            begun + KILL_BY,
            begun + END,
        );
    }
    if let Ok(folder) = folder() {
        socket(&folder);
        let _ = fs::remove_dir_all(folder);
    }
    std::process::exit(code)
}

/// The folder of this program: `<base>/web-<pid>`.
fn folder() -> Result<PathBuf, String> {
    Ok(base()?.join(format!("web-{}", std::process::id())))
}

/// `<runtime dir>/notes-vault`, or `<temp>/notes-vault-<uid>` where there is no runtime
/// dir: made where it is not there, and the user's alone (theirs, no one else may enter,
/// no link) — else nothing is kept there.
fn base() -> Result<PathBuf, String> {
    let uid = fs::metadata("/proc/self")
        .map_err(|e| format!("The helper could not tell its user: {e}"))?
        .uid();
    let base = match runtime() {
        Some(runtime) => runtime.join("notes-vault"),
        None => std::env::temp_dir().join(format!("notes-vault-{uid}")),
    };
    if let Err(e) = fs::DirBuilder::new().mode(0o700).create(&base)
        && e.kind() != std::io::ErrorKind::AlreadyExists
    {
        return Err(format!("The helper could not make {}: {e}", base.display()));
    }
    let meta = fs::symlink_metadata(&base)
        .map_err(|e| format!("The helper could not make {}: {e}", base.display()))?;
    if !meta.is_dir() || meta.uid() != uid || meta.mode() & 0o077 != 0 {
        return Err(format!(
            "The helper's folder {} is not the user's alone.",
            base.display()
        ));
    }
    Ok(base)
}

/// `XDG_RUNTIME_DIR` (the user's own, emptied at logout), where it is set.
fn runtime() -> Option<PathBuf> {
    std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|dir| dir.is_absolute())
}

/// Whether Ladybird's driver can make its socket in the runtime folder. Where its path
/// would be too long, the driver does not fail with an error but ends on an assertion of
/// its own (SIGTRAP, a core dump and a crash notice on the desktop: seen with a runtime
/// folder of 46 bytes): it is not started then.
pub fn room_for_sockets() -> Result<(), String> {
    let runtime = runtime().unwrap_or_else(std::env::temp_dir);
    if runtime.as_os_str().len() + SOCKET_NAME > SOCKET_MAX {
        return Err(format!(
            "Ladybird cannot be started: the path of the runtime folder ({}) is too long for its sockets.",
            runtime.display()
        ));
    }
    Ok(())
}

/// A new token: 128 random bits, in hex.
fn token() -> Result<String, String> {
    let mut bytes = [0u8; 16];
    fs::File::open("/dev/urandom")
        .and_then(|mut random| random.read_exact(&mut bytes))
        .map_err(|e| format!("The helper could not make its token: {e}"))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

/// The entry of `XDG_DATA_DIRS` that marks the processes of the folder with `token`.
fn mark(folder: &Path, token: &str) -> String {
    format!("{}/token-{token}", folder.display())
}

/// Whether the process `pid` carries `mark` (an entry of its `XDG_DATA_DIRS`). One whose
/// environment cannot be read (another user's) does not.
fn carries(pid: i32, mark: &str) -> bool {
    let Ok(environ) = fs::read(format!("/proc/{pid}/environ")) else {
        return false;
    };
    environ.split(|b| *b == 0).any(|var| {
        var.strip_prefix(b"XDG_DATA_DIRS=")
            .is_some_and(|dirs| dirs.split(|b| *b == b':').any(|dir| dir == mark.as_bytes()))
    })
}

/// Delete the sockets the driver of `folder` left (`<runtime dir>/webdriver/session_<pid
/// of the driver>_<session>`): it deletes them itself where its session is closed, not
/// where it is killed or dies before it opened one. Its pid is noted in the folder from its
/// start on; a socket of that pid is its own where the driver lives no more — while it was
/// there (or a zombie of this program) no other process had that pid — and the socket is
/// no older than the folder's token, made before the driver.
fn socket(folder: &Path) {
    let Some(pid) = fs::read_to_string(folder.join("driver"))
        .ok()
        .and_then(|text| text.trim().parse::<i32>().ok())
    else {
        return;
    };
    let Ok(made) = fs::metadata(folder.join("token")).and_then(|m| m.modified()) else {
        return;
    };
    if read(pid).is_some() {
        return;
    }
    let runtime = runtime().unwrap_or_else(std::env::temp_dir);
    let Ok(sockets) = fs::read_dir(runtime.join("webdriver")) else {
        return;
    };
    let prefix = format!("session_{pid}_");
    for socket in sockets.flatten() {
        let newer = socket
            .metadata()
            .and_then(|m| m.modified())
            .is_ok_and(|at| at >= made);
        if newer && socket.file_name().to_string_lossy().starts_with(&prefix) {
            let _ = fs::remove_file(socket.path());
        }
    }
}

/// Clear what helpers that were killed left: for each `web-<pid>` folder whose helper lives
/// no more, every process that carries its token, its socket, and the folder. That of a
/// helper that lives is left alone; this program's own pid has no folder yet, and one there
/// is of a helper before.
pub fn clear_dead() -> Result<(), String> {
    let base = base()?;
    let Ok(folders) = fs::read_dir(&base) else {
        return Ok(());
    };
    let me = std::process::id() as i32;
    let mine = name(me);
    for folder in folders.flatten() {
        let Some(pid) = folder
            .file_name()
            .to_str()
            .and_then(|n| n.strip_prefix("web-"))
            .and_then(|n| n.parse::<i32>().ok())
        else {
            continue;
        };
        if pid != me && mine.is_some() && name(pid) == mine {
            continue;
        }
        let path = folder.path();
        if let Ok(token) = fs::read_to_string(path.join("token")) {
            let mark = mark(&path, token.trim());
            let now = Instant::now();
            stop(
                |p| p.pid != me && carries(p.pid, &mark),
                now + TERM_WAIT,
                now + TERM_WAIT * 3,
            );
        }
        socket(&path);
        let _ = fs::remove_dir_all(&path);
    }
    Ok(())
}

/// A process, as `/proc/<pid>/stat` tells it.
struct Process {
    pid: i32,
    session: i32,
}

/// Each process there is that is not over (a zombie is), as far as it can be read.
fn processes() -> Vec<Process> {
    let Ok(dir) = fs::read_dir("/proc") else {
        return Vec::new();
    };
    dir.flatten()
        .filter_map(|e| e.file_name().to_str()?.parse::<i32>().ok())
        .filter_map(read)
        .collect()
}

/// The process `pid`; none where there is none, or it is over.
fn read(pid: i32) -> Option<Process> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    // (`pid (name) state ppid pgrp session …`: the name may hold spaces and parentheses)
    let mut fields = stat.get(stat.rfind(')')? + 1..)?.split_whitespace();
    let state = fields.next()?;
    let session = fields.nth(2)?.parse().ok()?;
    (state != "Z" && state != "X").then_some(Process { pid, session })
}

/// The name of the program of `pid` (`/proc/<pid>/comm`).
fn name(pid: i32) -> Option<String> {
    fs::read_to_string(format!("/proc/{pid}/comm"))
        .ok()
        .map(|n| n.trim_end().to_string())
}

/// End the processes `which` picks: `SIGTERM`, and `SIGKILL` for those still there at
/// `kill_at`; waited for until they are gone, or `until`. Looked for anew each time, so
/// that one started meanwhile is ended too.
fn stop(which: impl Fn(&Process) -> bool, kill_at: Instant, until: Instant) {
    let mut termed: Vec<i32> = Vec::new();
    loop {
        let left: Vec<Process> = processes()
            .into_iter()
            .filter(|p| p.pid > 1 && which(p))
            .collect();
        if left.is_empty() {
            return;
        }
        let late = Instant::now() >= kill_at;
        for p in &left {
            if late {
                signal(p.pid, libc::SIGKILL);
            } else if !termed.contains(&p.pid) {
                signal(p.pid, libc::SIGTERM);
                termed.push(p.pid);
            }
        }
        if Instant::now() >= until {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn signal(pid: i32, signal: i32) {
    // SAFETY: `kill` takes two integers and touches no memory of ours. `pid` is one process
    // (above 1, never 0 or −1, which would mean groups or all), and one that ended since is
    // at worst no process (`ESRCH`).
    unsafe {
        libc::kill(pid, signal);
    }
}
