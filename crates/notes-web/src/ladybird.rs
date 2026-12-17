//! The browser on Linux: Ladybird, or Obscura (`crate::obscura`), driven by the helper
//! `notes-vault-web` beside the app. Ladybird is used where both are found, unless the
//! settings pick Obscura (`Settings::web_browser`); the one found alone is used either way.
//! One helper for each request: started where the host needs a browser, told `Start` and
//! then each step of the request (`crate::proto`), and ended
//! where the host lets the browser go — its stdin closed, and killed where it is not gone a
//! second after. Its lines are read on a thread of their own, which wakes the frontend; the
//! helper is started and ended on another. Nothing here waits on the app's thread, and
//! the app links no HTTP client for it: that is the helper's.
//!
//! Why Ladybird and not an unseen Chrome (both were tried, 2026-12): the search engines
//! answer Ladybird (DuckDuckGo, Brave, Startpage, Bing, Wikipedia), and all but Wikipedia
//! refused Chrome's headless mode, which also calls Google at every start; Ladybird calls
//! nobody by itself.
//! What it cannot do: show or stop a request, so a redirect on the way and what a page
//! loads by itself are not held to the address rules (a proxy or PAC file as a fence was
//! tried and loads nothing in its version of 2026-12): only the address asked for and the
//! one the page ended at are checked (`notes_core::web::allowed_end`).
use crate::proto::{self, Driver, FromHelper, ToHelper};
use crate::{Browser, Event, Host, Start};
use notes_core::app::Core;
use notes_core::i18n::tr;
use notes_core::settings::Settings;
use notes_core::web::WebBrowser;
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

/// The browser chosen: which, and its program (Ladybird's driver, or `obscura`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chosen {
    pub driver: Driver,
    pub program: PathBuf,
}

impl Chosen {
    /// What it is, as the settings show the one in use: its name, the version it tells
    /// (Obscura), and where it is.
    pub fn describe(&self) -> String {
        let name = match self.driver {
            Driver::Ladybird => WebBrowser::Ladybird.name().to_string(),
            Driver::Obscura => match crate::obscura::version(&self.program) {
                Some(version) => format!("{} {version}", WebBrowser::Obscura.name()),
                None => WebBrowser::Obscura.name().to_string(),
            },
        };
        format!("{name} · {}", self.program.display())
    }
}

/// The browser by the settings `s`: the one they pick where it is found, else the other
/// where that one is; where neither is, why — where the settings name a place for one
/// that does not hold it, that (the one they pick first).
pub fn choose(s: &Settings) -> Result<Chosen, &'static str> {
    choose_on(s, &std::env::var_os("PATH").unwrap_or_default())
}

/// `choose`, with `path` for `PATH`.
fn choose_on(s: &Settings, path: &std::ffi::OsStr) -> Result<Chosen, &'static str> {
    let ladybird = find_on(&s.web_ladybird, path);
    let obscura = crate::obscura::find_on(&s.web_obscura, path);
    pick(s.web_browser, &ladybird, &obscura)
}

/// `choose`, of what was found of each: `first` where it was, else the other.
fn pick(
    first: WebBrowser,
    ladybird: &Result<PathBuf, &'static str>,
    obscura: &Result<PathBuf, &'static str>,
) -> Result<Chosen, &'static str> {
    let of = |browser: WebBrowser| match browser {
        WebBrowser::Ladybird => ladybird.clone().map(|program| Chosen {
            driver: Driver::Ladybird,
            program,
        }),
        WebBrowser::Obscura => obscura.clone().map(|program| Chosen {
            driver: Driver::Obscura,
            program,
        }),
    };
    // (a place named that holds none is said; neither found by itself: neither was found)
    let named = |why: &&str| {
        [
            notes_core::web::NO_LADYBIRD_AT,
            notes_core::web::NO_OBSCURA_AT,
        ]
        .contains(why)
    };
    of(first).or_else(|first_why| {
        of(first.other()).map_err(|other_why| {
            [first_why, other_why]
                .into_iter()
                .find(named)
                .unwrap_or(notes_core::web::NO_BROWSER)
        })
    })
}

/// The browser for one request: the helper that drives it.
pub struct Helper {
    /// what the helper is told; dropped, the helper is ended
    to: Sender<ToHelper>,
    from: Receiver<Event>,
    /// what it is told at its start, with the first request (none once told)
    start: Option<ToHelper>,
}

impl Helper {
    /// Start the helper at `helper` with the browser `chosen`, which asks pages in
    /// `languages` (where it can be told them: Ladybird). It is started on a thread of its
    /// own: what goes wrong there comes as `Event::Failed`. `wake` wakes the frontend where
    /// the helper said something. It is told `Start` with the first request: Obscura does
    /// all of a request in one go, and is told what it is to do (`ToHelper::Start`).
    pub fn start(helper: PathBuf, chosen: Chosen, languages: Vec<String>, wake: fn()) -> Helper {
        let (to, told) = channel();
        let (said, from) = channel();
        let start = ToHelper::Start {
            driver: chosen.driver,
            program: chosen.program.to_string_lossy().into_owned(),
            width: WIDTH,
            height: HEIGHT,
            script: None,
            shot: None,
            languages,
        };
        let failed = said.clone();
        let kept = std::thread::Builder::new()
            .name("notes-web-helper".into())
            .spawn(move || keep(&helper, told, said, wake));
        if let Err(e) = kept {
            let _ = failed.send(Event::Failed(format!(
                "The helper {HELPER} could not be started: {e}"
            )));
        }
        Helper {
            to,
            from,
            start: Some(start),
        }
    }
}

impl Browser for Helper {
    fn load(&mut self, request: &notes_core::web::Request) {
        if let Some(mut start) = self.start.take() {
            if let ToHelper::Start {
                driver: Driver::Obscura,
                script,
                shot,
                ..
            } = &mut start
            {
                *script = Some(crate::extract_for(request));
                *shot = match request.screenshot {
                    notes_core::web::Shot::None => None,
                    notes_core::web::Shot::View => Some(false),
                    notes_core::web::Shot::Full => Some(true),
                };
            }
            let _ = self.to.send(start);
        }
        let _ = self.to.send(ToHelper::Load {
            url: request.url.clone(),
            local: request.local,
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
/// `/usr/bin/ladybird` → `/opt/ladybird/bin/`). Where there is none, why, as the line of
/// its setting tells it (of both browsers, `choose` tells it for `Core::web_why`).
pub fn find_driver(at: &str) -> Result<PathBuf, &'static str> {
    find_on(at, &std::env::var_os("PATH").unwrap_or_default())
}

/// `find_driver`, with `path` for `PATH`. The driver is named by an absolute path: what
/// was checked is what is started (a bare `ladybird-driver`, or a folder of `PATH` such
/// as `.`, would be looked for again on `PATH` by the start).
fn find_on(at: &str, path: &std::ffi::OsStr) -> Result<PathBuf, &'static str> {
    let found = find_relative(at, path)?;
    std::path::absolute(&found).map_err(|_| notes_core::web::NO_LADYBIRD)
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
        .ok_or(notes_core::web::NO_LADYBIRD)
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
pub(crate) fn runnable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

/// What one look for the browsers found, as the settings show it: the browser in use (the
/// one the host was given by the same look: `look_again`), where Ladybird was found, and
/// where Obscura was with the version it tells — each, or why not.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rows {
    pub in_use: Result<String, &'static str>,
    pub ladybird: Result<PathBuf, &'static str>,
    pub obscura: Result<(PathBuf, Option<String>), &'static str>,
}

impl Rows {
    /// The line of the browser in use, in the language of the app.
    pub fn in_use_text(&self) -> String {
        match &self.in_use {
            Ok(in_use) => notes_core::i18n::fill(tr("In use: {}"), &[in_use]),
            Err(why) => tr(why).to_string(),
        }
    }

    /// The line of where Ladybird was found.
    pub fn ladybird_text(&self) -> String {
        match &self.ladybird {
            Ok(driver) => notes_core::i18n::fill(tr("Found: {}"), &[&driver.display().to_string()]),
            Err(why) => tr(why).to_string(),
        }
    }

    /// The line of where Obscura was found, with the version it tells.
    pub fn obscura_text(&self) -> String {
        match &self.obscura {
            Ok((program, version)) => {
                let version = version
                    .clone()
                    .unwrap_or_else(|| tr("no version told").to_string());
                let found = format!("{} ({version})", program.display());
                notes_core::i18n::fill(tr("Found: {}"), &[&found])
            }
            Err(why) => tr(why).to_string(),
        }
    }
}

/// What one look found: each browser, and the helper with the one chosen (for the host).
struct Look {
    ladybird: Result<PathBuf, &'static str>,
    obscura: Result<PathBuf, &'static str>,
    found: Result<(PathBuf, Chosen), &'static str>,
}

/// Look for the helper and both browsers now, by the settings `s`.
fn look(s: &Settings) -> Look {
    look_with(s, helper_path())
}

/// `look`, with the helper `helper` (none: there is none).
fn look_with(s: &Settings, helper: Option<PathBuf>) -> Look {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let ladybird = find_on(&s.web_ladybird, &path);
    let obscura = crate::obscura::find_on(&s.web_obscura, &path);
    let found = helper
        .ok_or(notes_core::web::NO_HELPER)
        .and_then(|helper| Ok((helper, pick(s.web_browser, &ladybird, &obscura)?)));
    Look {
        ladybird,
        obscura,
        found,
    }
}

impl Look {
    /// What the settings show of it (Obscura asked its version, where that is not known).
    fn rows(self) -> Rows {
        let helper = self.found.as_ref().err().copied();
        Rows {
            in_use: self.found.map(|(_, chosen)| chosen.describe()),
            ladybird: match helper {
                Some(notes_core::web::NO_HELPER) => Err(notes_core::web::NO_HELPER),
                _ => self.ladybird,
            },
            obscura: self.obscura.map(|program| {
                let version = crate::obscura::version(&program);
                (program, version)
            }),
        }
    }
}

/// What the settings show, looked for now by `s` (nothing installed): a test's, or a
/// frontend's that cannot install.
pub fn rows(s: &Settings) -> Rows {
    look(s).rows()
}

/// Look for the helper and the browsers again, give the core the host on what was found
/// (as `setup`), and say what was found: what the settings show is what the requests use.
/// The frontends call it where their settings are opened, and where a setting of the
/// browser changed.
pub fn look_again(core: &mut Core) -> Rows {
    look_again_with(core, helper_path())
}

/// `look_again`, with the helper `helper`.
fn look_again_with(core: &mut Core, helper: Option<PathBuf>) -> Rows {
    let look = look_with(&core.stored, helper);
    put(core, look.found.clone());
    look.rows()
}

/// Give the core the web by the settings as they stand, and again where they change
/// (`Core::web_setup`): the host on the browser chosen (`choose`) where it and the helper
/// are found, else none and why. A host there is is kept, with what it runs: the browsers
/// it starts from now on are those of the new settings. (No program is run for it: the
/// version of Obscura is asked where the settings are shown, `look_again`.)
pub fn setup(core: &mut Core) {
    let found = look(&core.stored).found;
    put(core, found);
}

/// `setup`, with the helper at `helper` in place of the one beside the app (a test of the
/// whole way, whose programs are not beside each other).
pub fn setup_with(core: &mut Core, helper: PathBuf) {
    let chosen = choose(&core.stored);
    put(core, chosen.map(|chosen| (helper, chosen)));
}

/// `setup`, with what was found.
fn put(core: &mut Core, found: Result<(PathBuf, Chosen), &'static str>) {
    let (helper, chosen) = match found {
        Ok(found) => found,
        Err(why) => {
            (core.web, core.web_why) = (None, why);
            return;
        }
    };
    let wake = core.wake;
    // (in the language of the app as it is when the browser starts: a change holds from
    // the next request on)
    let start: Start<Helper> = Box::new(move || {
        Ok(Helper::start(
            helper.clone(),
            chosen.clone(),
            notes_core::i18n::web_languages(),
            wake,
        ))
    });
    let kept = core.web.as_mut().and_then(|web| {
        let any: &mut dyn std::any::Any = &mut **web;
        any.downcast_mut::<Host<Helper>>()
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
