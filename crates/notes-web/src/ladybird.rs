//! The browser on Linux: Ladybird, driven by the helper `notes-vault-web` beside the app
//! (LINUXWEBVIEWPLAN §4). One helper for each request: started where the host needs a
//! browser, told `Start` and then each step of the request (`crate::proto`), and ended
//! where the host lets the browser go — its stdin closed, and killed where it is not gone a
//! second after. Its lines are read on a thread of their own, which wakes the frontend; the
//! helper is started and ended on another. Nothing here waits on the app's thread, and
//! the app links no HTTP client for it: that is the helper's.
use crate::proto::{self, Driver, FromHelper, ToHelper};
use crate::{Browser, Event, Host, Start};
use notes_core::app::Core;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

/// The name of the helper, beside the app's own program.
pub const HELPER: &str = "notes-vault-web";
/// The name of Ladybird's WebDriver.
pub const DRIVER: &str = "ladybird-driver";
/// The size of the window the page is laid out in.
const WIDTH: u32 = 1280;
const HEIGHT: u32 = 800;
/// How long a helper whose stdin was closed has to end by itself, before it is killed
/// (it ends all of Ladybird well within it: its own end has 700 ms).
const GONE_WAIT: Duration = Duration::from_secs(1);

/// Ladybird, for one request: the helper that drives it.
pub struct Ladybird {
    /// what the helper is told; dropped, the helper is ended
    to: Sender<ToHelper>,
    from: Receiver<Event>,
}

impl Ladybird {
    /// Start the helper at `helper` with Ladybird's driver at `driver`, which asks pages in
    /// `languages`. It is started on a thread of its own: what goes wrong there comes as
    /// `Event::Failed`. `wake` wakes the frontend where the helper said something.
    pub fn start(helper: PathBuf, driver: PathBuf, languages: Vec<String>, wake: fn()) -> Ladybird {
        let (to, told) = channel();
        let (said, from) = channel();
        let _ = to.send(ToHelper::Start {
            driver: Driver::Ladybird,
            program: driver.to_string_lossy().into_owned(),
            width: WIDTH,
            height: HEIGHT,
            script: None,
            shot: None,
            languages,
        });
        let failed = said.clone();
        let kept = std::thread::Builder::new()
            .name("notes-web-helper".into())
            .spawn(move || keep(&helper, told, said, wake));
        if let Err(e) = kept {
            let _ = failed.send(Event::Failed(format!(
                "The helper {HELPER} could not be started: {e}"
            )));
        }
        Ladybird { to, from }
    }
}

impl Browser for Ladybird {
    fn load(&mut self, request: &notes_core::web::Request) {
        let _ = self.to.send(ToHelper::Load {
            url: request.url.clone(),
        });
    }

    fn eval(&mut self, script: &str) {
        let _ = self.to.send(ToHelper::Eval {
            script: script.to_string(),
        });
    }

    fn shoot(&mut self, whole: bool) {
        let _ = self.to.send(ToHelper::Shoot { whole });
    }

    fn poll(&mut self) -> Option<Event> {
        self.from.try_recv().ok()
    }
}

/// The helper's life, on its own thread: started, told what comes over `told` until that
/// is let go (the browser was dropped), then ended. What it says goes to `said`, read on
/// another thread.
fn keep(helper: &Path, told: Receiver<ToHelper>, said: Sender<Event>, wake: fn()) {
    let spawned = Command::new(helper)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn();
    let mut child = match spawned {
        Ok(child) => child,
        Err(e) => {
            let _ = said.send(Event::Failed(format!(
                "The helper {HELPER} could not be started: {e}"
            )));
            return wake();
        }
    };
    if let Some(out) = child.stdout.take() {
        let tell = said.clone();
        let read = std::thread::Builder::new()
            .name("notes-web-lines".into())
            .spawn(move || {
                for line in BufReader::new(out).lines() {
                    let Ok(line) = line else { break };
                    let event = match proto::parse::<FromHelper>(&line) {
                        Some(answer) => answer.event(),
                        None => {
                            Event::Failed(format!("The helper said what it should not: {line}"))
                        }
                    };
                    if tell.send(event).is_err() {
                        return;
                    }
                    wake();
                }
                // (it ended without an answer: crashed, or killed. Where its answer was
                // given or the browser let go, this is nobody's)
                let _ = tell.send(Event::Failed("The helper ended without an answer.".into()));
                wake();
            });
        if read.is_err() {
            let _ = said.send(Event::Failed(
                "The helper's answers could not be read.".into(),
            ));
            wake();
        }
    }
    if let Some(mut stdin) = child.stdin.take() {
        for message in told {
            let line = proto::line(&message);
            if writeln!(stdin, "{line}")
                .and_then(|()| stdin.flush())
                .is_err()
            {
                break;
            }
        }
        // (closed: the helper ends Ladybird, and itself)
    }
    let closed = Instant::now();
    while closed.elapsed() < GONE_WAIT {
        if child.try_wait().ok().flatten().is_some() {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// The helper beside the app's own program; none where it is not there. (A build for
/// development also takes the one in the folder above, where a test or an example is built
/// one folder below the programs; a program as it is shipped does not: an install that
/// lacks the helper is told so, and starts no old one from a folder above it.)
pub fn helper_path() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    let above = cfg!(debug_assertions).then(|| dir.parent()).flatten();
    std::iter::once(dir)
        .chain(above)
        .map(|dir| dir.join(HELPER))
        .find(|p| runnable(p))
}

/// Where Ladybird's driver is, by the setting `at` (`Settings::web_ladybird`): where it
/// names one — the driver itself, the folder it is in, or a program beside it (`ladybird`,
/// through the link it may be) — that one; where it is empty, `ladybird-driver` on `PATH`,
/// else the one beside the program `ladybird` on `PATH` leads to (Omarchy:
/// `/usr/bin/ladybird` → `/opt/ladybird/bin/`). Where there is none, why, as the user is
/// told (`Core::web_why`).
pub fn find_driver(at: &str) -> Result<PathBuf, &'static str> {
    find_on(at, &std::env::var_os("PATH").unwrap_or_default())
}

/// `find_driver`, with `path` for `PATH`. The driver is named by an absolute path: what
/// was checked is what is started (a bare `ladybird-driver`, or a folder of `PATH` such
/// as `.`, would be looked for again on `PATH` by the start).
fn find_on(at: &str, path: &std::ffi::OsStr) -> Result<PathBuf, &'static str> {
    let found = find_relative(at, path)?;
    std::path::absolute(&found).map_err(|_| notes_core::web::NO_BROWSER)
}

/// `find_on`, the path as it was found.
fn find_relative(at: &str, path: &std::ffi::OsStr) -> Result<PathBuf, &'static str> {
    let at = at.trim();
    if !at.is_empty() {
        return driver_at(Path::new(at)).ok_or(notes_core::web::NO_LADYBIRD_AT);
    }
    let dirs: Vec<PathBuf> = std::env::split_paths(path).collect();
    dirs.iter()
        .map(|dir| dir.join(DRIVER))
        .find(|p| runnable(p))
        .or_else(|| {
            dirs.iter()
                .map(|dir| dir.join("ladybird"))
                .filter(|p| runnable(p))
                .find_map(|p| beside(&p))
        })
        .ok_or(notes_core::web::NO_BROWSER)
}

/// The driver `at` names: itself, the one in that folder, or the one beside that program.
fn driver_at(at: &Path) -> Option<PathBuf> {
    if at.is_dir() {
        let driver = at.join(DRIVER);
        return runnable(&driver).then_some(driver);
    }
    if !runnable(at) {
        return None;
    }
    if at.file_name().is_some_and(|name| name == DRIVER) {
        return Some(at.to_path_buf());
    }
    beside(at)
}

/// The driver beside the program `program` leads to (through its links).
fn beside(program: &Path) -> Option<PathBuf> {
    let real = std::fs::canonicalize(program).ok()?;
    let driver = real.parent()?.join(DRIVER);
    runnable(&driver).then_some(driver)
}

/// A file that may be run.
fn runnable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

/// Where Ladybird was found by the setting `at`, with the helper beside the app; else why
/// not, as the user is told.
pub fn found(at: &str) -> Result<(PathBuf, PathBuf), &'static str> {
    let helper = helper_path().ok_or(notes_core::web::NO_HELPER)?;
    Ok((helper, find_driver(at)?))
}

/// Give the core the web by the settings as they stand, and again where they change
/// (`Core::web_setup`): the host on Ladybird where it and the helper are found, else none
/// and why. A host there is is kept, with what it runs: the browsers it starts from now on
/// are those of the new setting.
pub fn setup(core: &mut Core) {
    let found = found(&core.stored.web_ladybird);
    put(core, found);
}

/// `setup`, with the helper at `helper` in place of the one beside the app (a test of the
/// whole way, whose programs are not beside each other).
pub fn setup_with(core: &mut Core, helper: PathBuf) {
    let driver = find_driver(&core.stored.web_ladybird);
    put(core, driver.map(|driver| (helper, driver)));
}

/// `setup`, with what was found.
fn put(core: &mut Core, found: Result<(PathBuf, PathBuf), &'static str>) {
    let (helper, driver) = match found {
        Ok(found) => found,
        Err(why) => {
            (core.web, core.web_why) = (None, why);
            return;
        }
    };
    let wake = core.wake;
    // (in the language of the app as it is when the browser starts: a change holds from
    // the next request on)
    let start: Start<Ladybird> = Box::new(move || {
        Ok(Ladybird::start(
            helper.clone(),
            driver.clone(),
            notes_core::i18n::web_languages(),
            wake,
        ))
    });
    let kept = core.web.as_mut().and_then(|web| {
        let any: &mut dyn std::any::Any = &mut **web;
        any.downcast_mut::<Host<Ladybird>>()
    });
    match kept {
        Some(host) => host.restart_with(start),
        // (each request a browser of its own: it starts in under 100 ms, and holds nothing
        // between two)
        None => core.web = Some(Box::new(Host::new(start, Duration::ZERO))),
    }
}

#[cfg(test)]
#[path = "ladybird_tests.rs"]
mod tests;
