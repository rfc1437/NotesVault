//! The terminal and the loop around the app: raw mode and the alternate screen (given back on
//! leaving, on an error and on a panic), one thread that reads input, and a loop that sleeps
//! until input comes, the watcher wakes it, or the core's next deadline is due.
//!
//! An edit is not lost with the connection: a hangup or a signal to end (SIGHUP, SIGTERM,
//! SIGINT, SIGQUIT on Unix; the console closed, a logoff or a shutdown on Windows) comes into
//! the same loop, which saves all (`App::hangup`) and ends; so does input that ends. Where
//! not all could be saved then, the program says what was left, on the screen of the shell,
//! and ends as one that failed (`outcome`). Ctrl-z
//! (or SIGTSTP) saves, keeps a copy of what cannot be saved, gives the terminal back and stops
//! the program; `fg` takes it up again.
//!
//! Nothing is read or opened before the terminal is the app's (`begin`).
//!
//! The signals are caught before the terminal is taken, so none finds it taken and the
//! program still ending as the system would end it. While the app starts (the settings and
//! the vault are read: `begin`, which can take long) there is no edit to save and no loop to
//! tell: a signal to end gives the terminal back and ends the program there and then, as the
//! signal ends one (`ends_now`).
use crate::app::App;
use crate::draw;
use crate::theme::Theme;
use crossterm::event::{self, DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture, Event};
use crossterm::execute;
use crossterm::terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode};
use notes_core::app::Core;
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use std::io::{self, Stdout, Write};
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::Instant;

/// What wakes the loop.
enum Ev {
    Term(Event),
    /// the vault changed on disk (`Core::wake`, called on the watcher thread)
    Wake,
    /// the terminal can no longer be read
    Lost(io::Error),
    /// a signal, or an event of the console
    Signal(Sig),
    /// the loop's own mark in the input: the frame that showed a question about a quit (an
    /// asking of it, `App::quit_shown`) was out on the terminal here. What stands before
    /// the mark was received without that frame, what stands behind it, with it.
    Shown(u64),
    /// the same mark for the question about a file changed on disk (`App::conflict_shown`)
    Asked(std::path::PathBuf),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Sig {
    /// the terminal is gone, or the program is to end
    End,
    /// stop for the shell (SIGTSTP; Unix only)
    #[cfg_attr(not(unix), allow(dead_code))]
    Stop,
}

static WAKE: Mutex<Option<Sender<Ev>>> = Mutex::new(None);

/// How far the program is, for a signal that comes meanwhile (`ends_now`). Held while the
/// terminal is taken or given back, and while a signal is acted on: a signal at the start
/// finds the terminal taken whole or not at all, and the start goes no further once a signal
/// ends the program.
struct Stage {
    /// the terminal is the app's (raw mode, the alternate screen), or is being taken
    taken: bool,
    /// the app has started: the loop takes the signals
    running: bool,
}

static STAGE: Mutex<Stage> = Mutex::new(Stage { taken: false, running: false });

fn stage() -> MutexGuard<'static, Stage> {
    STAGE.lock().unwrap_or_else(|e| e.into_inner())
}

/// Whether the signal `sig` ends the program at once, without the loop: while the app starts,
/// a signal to end does (a stop waits for the loop, which stops the program as soon as the
/// app has started). If so, whether the terminal has to be given back first.
fn ends_now(st: &Stage, sig: Sig) -> Option<bool> {
    (!st.running && sig == Sig::End).then_some(st.taken)
}

fn wake() {
    if let Some(tx) = &*WAKE.lock().unwrap_or_else(|e| e.into_inner()) {
        let _ = tx.send(Ev::Wake);
    }
}

/// The terminal as the app draws on it; given back as it was when dropped.
struct Term(Terminal<CrosstermBackend<Stdout>>);

impl Term {
    /// The terminal taken, and its size: raw mode, the alternate screen, the backend that
    /// draws, and the size asked of it. Whatever of that fails, the terminal is given back
    /// as it was.
    fn enter() -> io::Result<(Term, (u16, u16))> {
        let hook = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            // (not waiting for the stage: a panic of the thread that holds it would wait for ever)
            match STAGE.try_lock() {
                Ok(mut st) => st.taken = false,
                Err(std::sync::TryLockError::Poisoned(e)) => e.into_inner().taken = false,
                Err(std::sync::TryLockError::WouldBlock) => {}
            }
            give_back();
            hook(info);
        }));
        let made = (|| {
            take_terminal()?;
            let term = Terminal::new(CrosstermBackend::new(io::stdout()))?;
            let size = term.size()?;
            Ok((Term(term), (size.width, size.height)))
        })();
        // (an error after the terminal was made: it is dropped, which gives it back too)
        made.inspect_err(|_: &io::Error| restore())
    }

    /// Give the terminal back and stop the program until the shell continues it (`fg`), as
    /// `stopped` allows it. Then the terminal is the app's again, drawn anew.
    fn suspend(&mut self, app: &mut App) -> io::Result<()> {
        #[cfg(unix)]
        if !resumable() {
            app.note(notes_core::i18n::tr("Not suspended: no shell is there to continue the program.").to_string());
            app.dirty = true;
            return Ok(());
        }
        stopped(app, |app| {
            restore();
            #[cfg(unix)]
            signal_hook::low_level::emulate_default_handler(signal_hook::consts::SIGTSTP)?;
            take_terminal()?;
            // (it may have been resized meanwhile, unseen)
            let size = self.wipe()?;
            app.resize(size.width, size.height);
            Ok(())
        })
        .map(|_| ())
    }

    /// The screen cleared, and drawn whole the next time. Not `Terminal::clear`: that asks the
    /// terminal where its cursor is, an answer the input thread would take (it waits in
    /// crossterm's reader), so the question fails after two seconds.
    fn wipe(&mut self) -> io::Result<ratatui::layout::Size> {
        let size = self.0.size()?;
        self.0.resize(ratatui::layout::Rect::new(0, 0, size.width, size.height))?;
        Ok(size)
    }
}

/// Whether a shell with job control started this program, and so can continue it (`fg`). Such
/// a shell gives each job a process group of its own; in the group of the session's leader
/// (`ssh -t host notes-vault-tui`, the terminal's own command, a shell without job control)
/// nobody would, and a stopped program stays stopped.
#[cfg(unix)]
fn resumable() -> bool {
    // SAFETY: both only read ids of this process
    unsafe { libc::getpgrp() != libc::getsid(0) }
}

/// Stop the program for the shell with `stop` (which returns when it is continued), all saved
/// first and what cannot be saved kept in a copy: a stopped program may never be continued
/// (`App::before_stop`). Where an edit can be kept nowhere the program is not stopped
/// (false): the app stays, and says why. Once continued, the app takes up the vault as it
/// is then (`App::after_stop`).
fn stopped(app: &mut App, stop: impl FnOnce(&mut App) -> io::Result<()>) -> io::Result<bool> {
    if !app.before_stop() {
        return Ok(false);
    }
    stop(app)?;
    app.after_stop();
    Ok(true)
}

/// Raw mode, the alternate screen, the mouse, pastes told as pastes.
fn take_terminal() -> io::Result<()> {
    let mut st = stage();
    // (said first: a terminal taken in part is given back as well)
    st.taken = true;
    enable_raw_mode()?;
    execute!(io::stdout(), EnterAlternateScreen, EnableMouseCapture, EnableBracketedPaste)
}

impl Drop for Term {
    fn drop(&mut self) {
        restore();
    }
}

/// The terminal as it was: no raw mode, the screen of the shell, a cursor.
fn restore() {
    let mut st = stage();
    st.taken = false;
    give_back();
}

/// `restore`, by whoever holds the stage.
fn give_back() {
    let _ = disable_raw_mode();
    let _ = execute!(io::stdout(), DisableBracketedPaste, DisableMouseCapture, LeaveAlternateScreen, crossterm::cursor::Show);
}

/// Signals into the loop (Unix): from a thread of their own that waits for them (signal-hook's
/// self-pipe; nothing polls). Their default actions are off from here on: a hangup no longer
/// ends the program before it has saved. Until the app has started, a signal to end ends the
/// program as its default action would (the same status for whoever waits for it), the
/// terminal given back first (`ends_now`).
#[cfg(unix)]
fn signals(tx: Sender<Ev>) -> io::Result<()> {
    use signal_hook::consts::{SIGHUP, SIGINT, SIGQUIT, SIGTERM, SIGTSTP};
    let mut s = signal_hook::iterator::Signals::new([SIGHUP, SIGTERM, SIGINT, SIGQUIT, SIGTSTP])?;
    std::thread::spawn(move || {
        for sig in s.forever() {
            let kind = if sig == SIGTSTP { Sig::Stop } else { Sig::End };
            let st = stage();
            if let Some(taken) = ends_now(&st, kind) {
                if taken {
                    give_back();
                }
                // (the stage stays held: the start takes or draws nothing more)
                let _ = signal_hook::low_level::emulate_default_handler(sig);
                std::process::exit(128 + sig);
            }
            drop(st);
            if tx.send(Ev::Signal(kind)).is_err() {
                break;
            }
        }
    });
    Ok(())
}

/// The events of the console into the loop (Windows): Ctrl-c or Ctrl-Break where they are
/// signals, the console window closed, a logoff, a shutdown. The system ends the program once
/// the handler returns (a close: after five seconds at most), so it waits until the loop has
/// saved, the terminal is given back and what could not be saved is said (`ended`), for
/// `CONSOLE_WAIT` at most. Until the app has started there is nothing to save: the terminal
/// is given back and the program exits with the Windows console interrupt status.
#[cfg(windows)]
fn signals(tx: Sender<Ev>) -> io::Result<()> {
    use windows_sys::Win32::System::Console::SetConsoleCtrlHandler;
    unsafe extern "system" fn on_event(_kind: u32) -> windows_sys::Win32::Foundation::BOOL {
        let st = stage();
        if let Some(taken) = ends_now(&st, Sig::End) {
            if taken {
                give_back();
            }
            // End while holding the stage so startup cannot retake the terminal.
            std::process::exit(0xC000013A_u32 as i32); // STATUS_CONTROL_C_EXIT
        }
        drop(st);
        if let Some(tx) = &*CONSOLE.lock().unwrap_or_else(|e| e.into_inner()) {
            let _ = tx.send(Ev::Signal(Sig::End));
        }
        let (lock, cv) = &ENDED;
        let done = lock.lock().unwrap_or_else(|e| e.into_inner());
        let _ = cv.wait_timeout_while(done, CONSOLE_WAIT, |d| !*d);
        1
    }
    *CONSOLE.lock().unwrap_or_else(|e| e.into_inner()) = Some(tx);
    // SAFETY: a handler of the right signature, for the whole run of the program
    if unsafe { SetConsoleCtrlHandler(Some(on_event), 1) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// How long a console event (Windows, `signals`) waits for the program to have ended by
/// itself: the system gives a program five seconds after its console was closed, and ends
/// it then whatever it does. All an app that is ended waits for has to be over well within
/// this (`END_LOCK_WAIT`, the one wait in it that another program decides): the rest of it
/// is for the edits, the terminal and what is said at the end.
#[cfg_attr(not(windows), allow(dead_code))]
const CONSOLE_WAIT: std::time::Duration = std::time::Duration::from_millis(4500);
const _: () = assert!(crate::app::END_LOCK_WAIT.as_millis() * 2 <= CONSOLE_WAIT.as_millis());

#[cfg(windows)]
static CONSOLE: Mutex<Option<Sender<Ev>>> = Mutex::new(None);
#[cfg(windows)]
static ENDED: (Mutex<bool>, std::sync::Condvar) = (Mutex::new(false), std::sync::Condvar::new());

/// All is saved, the terminal is the shell's again and what could not be saved is said: a
/// console event waiting for that (Windows) lets the program end. Called by who prints what
/// `run` returned (`crate::main`), after it: the system may end the program as soon as the
/// event's handler returns.
pub(crate) fn ended() {
    #[cfg(windows)]
    {
        let (lock, cv) = &ENDED;
        *lock.lock().unwrap_or_else(|e| e.into_inner()) = true;
        cv.notify_all();
    }
}

/// A first look, before the terminal is taken (`Term::enter`): the output is one. Into a
/// pipe or a file (a script, a job, `ssh` without `-t`) nothing is drawn, not the sequences
/// that take a terminal either.
fn check_terminal() -> io::Result<()> {
    use std::io::IsTerminal;
    if !io::stdout().is_terminal() {
        return Err(io::Error::other("the output is no terminal: start it in one (over SSH: ssh -t)"));
    }
    Ok(())
}

/// The app as it starts: the terminal first (`enter`: taken whole, its size known), and only
/// with it the settings, vaults and session the window has, and one vault opened with its
/// tabs: the one in `vault` if one is named, else the one open last. Until the terminal is
/// the app's, nothing is read, taken over from an earlier version, recovered or written:
/// started where it cannot run, the app leaves all as it was.
///
/// A named vault is opened in place of the last one, which is not opened first. An error
/// where it is no folder (said before the terminal is taken) or cannot be opened: the
/// terminal is given back first, so that the error and a warning about damaged settings are
/// read on the screen of the shell. Where the last vault cannot be opened, the app starts
/// without one and says why.
///
/// With the app comes the warning about damaged settings, if there is one: shown in the
/// status bar (until another message takes its place), and for the caller to print once the
/// terminal is the shell's again.
pub(crate) fn begin<T>(vault: Option<PathBuf>, wake: fn(), enter: impl FnOnce() -> io::Result<(T, (u16, u16))>) -> io::Result<(T, App, Option<String>)> {
    use notes_core::vault::Effect;
    let vault = match vault {
        Some(d) if !d.is_dir() => return Err(io::Error::new(io::ErrorKind::NotFound, format!("“{}” is no folder", d.display()))),
        // (a whole path as it is spelled: Windows would take a `..` out of it by the text alone,
        // and what was kept under that spelling is found by it, `Core::aliases_of`)
        Some(d) if cfg!(windows) && d.is_absolute() => Some(d),
        Some(d) => Some(std::path::absolute(&d).unwrap_or(d)),
        None => None,
    };
    let (term, size) = enter()?;
    // a file the terminal cannot show is not handed to an app here: that may be on another
    // machine than the user, and would write over the screen
    let mut core = Core::default();
    (core.wake, core.hand_off) = (wake, false);
    let mut app = App::new(core, Theme::from_env());
    app.size = size;
    let (warning, fx) = app.core.start_on(vault.clone(), &mut app.docs);
    // (the agent takes its endpoint from the settings, and reads its key off this thread)
    notes_agent::setup(&mut app.core);
    // (the folder named is the open vault, under the path it is kept by: `Core::vault_at`)
    if let Some(d) = vault
        && !app.core.is_open(&d)
    {
        let why = fx.into_iter().rev().find_map(|e| if let Effect::Error { msg, .. } = e { Some(msg) } else { None });
        drop(term);
        if let Some(w) = warning {
            eprintln!("{w}");
        }
        return Err(io::Error::other(why.unwrap_or_else(|| format!("“{}” could not be opened as a vault", d.display()))));
    }
    app.take_in(warning.iter().map(|w| Effect::Error { msg: w.clone(), file: None }).collect());
    app.take_in(fx);
    Ok((term, app, warning))
}

/// Run the app in the terminal (`begin`: on the vault in `vault` if one is named, else the
/// one open last). Returns when the user quits, all saved or left by the user's word. An
/// error, and nothing opened or changed, where there is no terminal to run in; an error as
/// well where the app was ended from outside (a signal, a hangup, input that ended) and not
/// all could be saved, or the terminal failed (`outcome`): said once the terminal is the
/// shell's again, by the caller, who then lets a console event that waits for the end go on
/// (`ended`).
pub fn run(vault: Option<PathBuf>) -> io::Result<()> {
    check_terminal()?;
    let (tx, rx) = mpsc::channel();
    *WAKE.lock().unwrap_or_else(|e| e.into_inner()) = Some(tx.clone());
    // before the terminal is taken: a signal while the app starts gives it back (`ends_now`).
    // Nothing is read or written for it.
    signals(tx.clone()).map_err(|e| io::Error::new(e.kind(), format!("could not register terminal signal handlers: {e}")))?;
    let (mut term, mut app, warning) = begin(vault, wake, Term::enter)?;
    // (waits where a signal is ending the program just now)
    stage().running = true;
    // (each thing read is put into the queue at once: where it stands there is when it came)
    let input = tx.clone();
    std::thread::spawn(move || {
        loop {
            match event::read() {
                Ok(e) => {
                    if input.send(Ev::Term(e)).is_err() {
                        break;
                    }
                }
                Err(e) => {
                    let _ = input.send(Ev::Lost(e));
                    break;
                }
            }
        }
    });
    let ran = event_loop(&mut app, &mut term, &rx, &tx);
    // (an error ended the loop, the input ended: what can be saved is saved all the same)
    app.hangup();
    drop(term);
    // (on the screen of the shell now, where it can be read)
    if let Some(w) = warning {
        eprintln!("{w}");
    }
    outcome(ran, app.left_unsaved.take())
}

/// What `run` tells whoever started the program: how the loop ended (`ran`: an error where
/// the terminal or its input failed), and what the app could not save when it was ended
/// without the user's word (`App::left_unsaved`). Either is an error, and neither hides the
/// other; an app that saved all after a signal ended well.
fn outcome(ran: io::Result<()>, left_unsaved: Option<String>) -> io::Result<()> {
    match (ran, left_unsaved) {
        (ran, None) => ran,
        (Ok(()), Some(left)) => Err(io::Error::other(left)),
        (Err(e), Some(left)) => Err(io::Error::new(e.kind(), format!("{e}; {left}"))),
    }
}

/// What the loop does with the terminal it draws on (`Term`; the tests have one of their own).
trait Screen {
    /// the screen cleared, to be drawn whole by the next frame
    fn wipe(&mut self) -> io::Result<()>;
    /// a frame: the app as it is now
    fn frame(&mut self, app: &App) -> io::Result<()>;
    /// the program stopped for the shell, until that continues it
    fn suspend(&mut self, app: &mut App) -> io::Result<()>;
}

impl Screen for Term {
    fn wipe(&mut self) -> io::Result<()> {
        Term::wipe(self).map(|_| ())
    }
    fn frame(&mut self, app: &App) -> io::Result<()> {
        self.0.draw(|f| draw::draw(f, app)).map(|_| ())
    }
    fn suspend(&mut self, app: &mut App) -> io::Result<()> {
        Term::suspend(self, app)
    }
}

/// The loop: a frame where something changed, then a turn (`turn`: all the input that
/// came, taken in at once), until the app is done.
///
/// A question the app asks (a quit held back) is answered only by a key received after
/// the frame that shows it was out on the terminal (`App::quit_key`). Input is received
/// all the time, also while a frame is drawn and written, and waits in the queue `rx` in
/// the order it came. So the loop puts a mark into that queue (`queue`, its sending end)
/// once such a frame is out: the keys before the mark were typed without the question on
/// the screen, whenever they are taken in, and those behind it with it (`Ev::Shown`).
/// Nothing waits for that and no input is dropped; a key that was no answer is taken as
/// the question takes any key, and the question stays.
fn event_loop(app: &mut App, term: &mut impl Screen, rx: &Receiver<Ev>, queue: &Sender<Ev>) -> io::Result<()> {
    loop {
        if app.repaint {
            term.wipe()?;
            (app.repaint, app.dirty) = (false, true);
        }
        if app.dirty {
            term.frame(app)?;
            app.dirty = false;
            if let Some(no) = app.quit_shown() {
                // (never fails: `rx` is here)
                let _ = queue.send(Ev::Shown(no));
            }
            if let Some(rel) = app.conflict_shown() {
                let _ = queue.send(Ev::Asked(rel));
            }
        }
        // what was yanked, to the system clipboard (OSC 52)
        let out = app.clip.take_out();
        if !out.is_empty() {
            let mut o = io::stdout();
            out.iter().try_for_each(|s| o.write_all(s.as_bytes()))?;
            o.flush()?;
        }
        if std::mem::take(&mut app.suspend) {
            term.suspend(app)?;
            continue;
        }
        if app.quit {
            return Ok(());
        }
        turn(app, rx)?;
    }
}

// Called once a turn has waited, before it takes anything in: a test moves its clock on.
#[cfg(test)]
thread_local!(static WAITED: std::cell::Cell<Option<fn()>> = const { std::cell::Cell::new(None) });

// Called when a turn is about to wait, all drawn and written: a test types what a user
// types on seeing that.
#[cfg(test)]
thread_local!(static WAITS: std::cell::RefCell<Option<Box<dyn FnMut()>>> = const { std::cell::RefCell::new(None) });

/// One turn of the loop, after the drawing: wait for what wakes it (input, or the time the
/// app wants to look again: `App::deadline`), take in all that came, and look (`App::tick`).
fn turn(app: &mut App, rx: &Receiver<Ev>) -> io::Result<()> {
    #[cfg(test)]
    WAITS.with_borrow_mut(|f| f.iter_mut().for_each(|f| f()));
    let first = match app.deadline() {
        Some(t) => rx.recv_timeout(t.saturating_duration_since(Instant::now())),
        None => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
    };
    #[cfg(test)]
    if let Some(f) = WAITED.take() {
        f();
    }
    let first = match first {
        Ok(e) => Some(e),
        Err(RecvTimeoutError::Timeout) => None,
        Err(RecvTimeoutError::Disconnected) => return Err(io::Error::other("the input thread is gone")),
    };
    // all that came meanwhile, then one drawing
    for e in first.into_iter().chain(rx.try_iter()) {
        take(app, e)?;
        if app.quit || app.suspend {
            break;
        }
    }
    app.tick(Instant::now());
    Ok(())
}

/// One thing that woke the loop, taken in. An error: the terminal is gone.
fn take(app: &mut App, e: Ev) -> io::Result<()> {
    match e {
        Ev::Term(Event::Key(k)) => app.key(k),
        Ev::Term(Event::Mouse(m)) => app.mouse(m),
        Ev::Term(Event::Resize(w, h)) => app.resize(w, h),
        Ev::Term(Event::Paste(text)) => app.paste(text),
        Ev::Term(_) => {}
        Ev::Wake => {}
        Ev::Shown(no) => app.quit_answerable(no),
        Ev::Asked(rel) => app.conflict_answerable(rel),
        Ev::Signal(Sig::End) => app.hangup(),
        Ev::Signal(Sig::Stop) => app.suspend = true,
        Ev::Lost(e) => return Err(e),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{Dir, app, screen, typ};
    use notes_core::command::Command;
    use notes_core::workspace::Tab;
    use std::fs;
    use std::path::Path;

    /// A view of today in a base's tab, nothing typed and nothing changed in the vault: the
    /// turn of the loop waits until midnight and no longer, and has the view of the new day
    /// drawn. For a view that reads no clock the loop has nothing to wake for.
    #[test]
    #[cfg_attr(not(feature = "timing-tests"), ignore = "depends on real time: cargo test --features timing-tests")]
    fn the_loop_wakes_at_midnight_for_a_view_of_today() {
        use notes_core::clock::TEST_NOW;
        let clock = |at: &str| TEST_NOW.with(|n| *n.borrow_mut() = Some(at.parse().unwrap()));
        clock("2026-12-02T23:59:59.85[UTC]");
        let base = "views:\n  - type: table\n    name: Due\n    filters:\n      and:\n        - due <= today()\n    order: [file.name, due]\n  - type: table\n    name: All\n    order: [file.name, due]\n";
        let (_d, mut app) = app("loop-midnight", &[("A.md", "---\ndue: 2026-12-03\n---\n"), ("T.base", base)], 60, 12);
        app.run(Command::Open { rel: "T.base".into(), new_tab: false });
        let s = screen(&app);
        assert!(s.contains("0 results") && s.contains("No results"), "{s}");
        (app.dirty, app.wake_at) = (false, None);
        let (tx, rx) = std::sync::mpsc::channel();
        // (a loop that does not wake of itself is woken late, and found out below)
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_secs(3));
            let _ = tx.send(Ev::Wake);
        });
        WAITED.set(Some(|| TEST_NOW.with(|n| *n.borrow_mut() = Some("2026-12-03T00:00:00.01[UTC]".parse().unwrap()))));
        let from = Instant::now();
        turn(&mut app, &rx).unwrap();
        let waited = from.elapsed();
        assert!(waited >= std::time::Duration::from_millis(140) && waited < std::time::Duration::from_secs(2), "until midnight: {waited:?}");
        assert!(app.dirty, "the view of the new day is drawn");
        let s = screen(&app);
        assert!(s.contains("1 result") && s.contains("Dec 3, 2026"), "{s}");
        // the other view reads no clock: a key is all that ends the wait
        typ(&mut app, ">");
        screen(&app);
        (app.dirty, app.wake_at) = (false, None);
        assert!(app.deadline().is_none());
        TEST_NOW.with(|n| *n.borrow_mut() = None);
    }

    /// A view of the time, drawn in one second; the next second comes before the loop waits:
    /// the turn does not wait for the one after it (or a key), it draws the second it is.
    #[test]
    #[cfg_attr(not(feature = "timing-tests"), ignore = "depends on real time: cargo test --features timing-tests")]
    fn the_loop_does_not_wait_for_a_second_that_went_by() {
        use notes_core::clock::TEST_NOW;
        let clock = |at: &str| TEST_NOW.with(|n| *n.borrow_mut() = Some(at.parse().unwrap()));
        clock("2026-12-04T08:00:00.5[UTC]");
        let base = "formulas:\n  ss: 'now().format(\"ss\")'\nviews:\n  - type: table\n    order: [file.name, formula.ss]\n";
        let (_d, mut app) = app("loop-second", &[("A.md", "a\n"), ("T.base", base)], 60, 12);
        app.run(Command::Open { rel: "T.base".into(), new_tab: false });
        assert!(screen(&app).contains("│ 00"));
        (app.dirty, app.wake_at) = (false, None);
        clock("2026-12-04T08:00:01.2[UTC]");
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_secs(3));
            let _ = tx.send(Ev::Wake);
        });
        let from = Instant::now();
        turn(&mut app, &rx).unwrap();
        assert!(from.elapsed() < std::time::Duration::from_millis(200), "{:?}", from.elapsed());
        assert!(app.dirty && screen(&app).contains("│ 01"));
        TEST_NOW.with(|n| *n.borrow_mut() = None);
    }

    /// A hangup (or a signal to end) saves the edit not saved yet and ends the app; so does
    /// input that ends (`run` ends the app after the loop as after a hangup).
    #[test]
    fn a_hangup_or_the_end_of_input_saves_the_pending_edit() {
        for lost in [false, true] {
            let (d, mut app) = app(if lost { "eof" } else { "hup" }, &[("Welcome.md", "hello")], 80, 12);
            typ(&mut app, "eA world");
            assert!(app.core.vault.dirty().contains_key(std::path::Path::new("Welcome.md")));
            let e = if lost { Ev::Lost(io::ErrorKind::UnexpectedEof.into()) } else { Ev::Signal(Sig::End) };
            let r = take(&mut app, e);
            if lost {
                assert!(r.is_err() && !app.quit);
                app.hangup(); // as `run` does after the loop
            }
            assert!(app.quit);
            assert_eq!(fs::read_to_string(d.vault().join("Welcome.md")).unwrap(), "hello world");
        }
        // a stop asks the loop to suspend (which saves first: `stopped`)
        let (_d, mut app) = app("tstp", &[("Welcome.md", "hello")], 80, 12);
        take(&mut app, Ev::Signal(Sig::Stop)).unwrap();
        assert!(app.suspend && !app.quit);
    }

    /// An app with an edit that can be saved nowhere: the folder of its note is gone, and a
    /// file stands where the snapshots would go.
    fn nowhere(name: &str) -> (Dir, App) {
        let (d, mut app) = app(name, &[("Welcome.md", "w"), ("Sub/N.md", "n")], 100, 20);
        app.run(Command::Open { rel: "Sub/N.md".into(), new_tab: false });
        typ(&mut app, "eA typed<Esc>");
        fs::remove_dir_all(d.vault().join("Sub")).unwrap();
        fs::create_dir_all(d.0.join("data")).unwrap();
        fs::write(d.0.join("data").join("recovery"), "").unwrap();
        (d, app)
    }

    /// A signal to end, a hangup or input that ends cannot ask: the app ends in any case.
    /// Where not all could be saved then, it does not end as one that saved all: `run` says
    /// what was left (which file, and why; or that the settings were not written), and
    /// returns that as its error. An error of the terminal or its input is kept beside it.
    /// An app that saved all ends well, and so does one the user left by their own word.
    #[test]
    fn an_app_ended_from_outside_says_what_it_could_not_save() {
        // an edit that could be kept nowhere
        let (_d, mut app) = nowhere("hup-nowhere");
        take(&mut app, Ev::Signal(Sig::End)).unwrap();
        assert!(app.quit);
        let left = app.left_unsaved.clone().expect("the edit was lost, and nothing said so");
        assert!(left.contains("could be saved nowhere") && left.contains("“Sub/N.md”") && left.contains("lost"), "{left}");
        let e = outcome(Ok(()), app.left_unsaved.take()).expect_err("ended as if all were saved");
        assert_eq!(e.to_string(), left);
        // (told once: `run` ends the app once more after the loop, which changes nothing)
        app.hangup();
        assert_eq!(app.left_unsaved, None);

        // the input ended (the loop's error), and the edit could not be saved either: both are said
        let (_d, mut app) = nowhere("eof-nowhere");
        let ran = take(&mut app, Ev::Lost(io::Error::new(io::ErrorKind::UnexpectedEof, "the terminal is gone")));
        assert!(ran.is_err() && !app.quit && app.left_unsaved.is_none());
        app.hangup(); // as `run` does after the loop
        let e = outcome(ran, app.left_unsaved.take()).expect_err("an error");
        assert_eq!(e.kind(), io::ErrorKind::UnexpectedEof);
        assert!(e.to_string().starts_with("the terminal is gone; ") && e.to_string().contains("“Sub/N.md”"), "{e}");

        // the settings and the tabs cannot be written: the edit is saved, and that is said
        let (d, mut app) = crate::tests::app("hup-settings", &[("Welcome.md", "hello")], 80, 12);
        app.core.store = Some(notes_core::settings::Store::at(d.0.join("data")));
        fs::create_dir_all(d.0.join("data/settings.json.lock")).unwrap();
        typ(&mut app, "eA world");
        take(&mut app, Ev::Signal(Sig::End)).unwrap();
        assert!(app.quit);
        assert_eq!(fs::read_to_string(d.vault().join("Welcome.md")).unwrap(), "hello world");
        let left = app.left_unsaved.clone().expect("the settings were not written, and nothing said so");
        assert!(left.contains("without saving the settings") && left.contains("the lock file of the settings could not be opened") && left.contains("the notes are saved"), "{left}");
        assert!(outcome(Ok(()), app.left_unsaved.take()).is_err());

        // an edit that could be kept nowhere, and settings that can be written: the tabs and
        // the settings are written all the same (the two are tried each for itself), and
        // only the edit is said to be lost
        let (d, mut app) = nowhere("hup-nowhere-settings");
        let data = d.0.join("data");
        app.core.store = Some(notes_core::settings::Store::at(&data));
        take(&mut app, Ev::Signal(Sig::End)).unwrap();
        let left = app.left_unsaved.clone().expect("the edit was lost, and nothing said so");
        assert!(app.quit && left.contains("could be saved nowhere") && left.contains("“Sub/N.md”") && !left.contains("settings"), "{left}");
        let (s, _) = notes_core::settings::Store::at(&data).load();
        assert_eq!(s.sessions.get(&d.vault()).map(String::as_str), Some("0\nlive\tSub/N.md"), "the tabs were not saved because an edit could not be");

        // neither can be saved: both are said, each with its reason
        let (d, mut app) = nowhere("hup-nowhere-both");
        let data = d.0.join("data");
        app.core.store = Some(notes_core::settings::Store::at(&data));
        fs::create_dir_all(data.join("settings.json.lock")).unwrap();
        take(&mut app, Ev::Signal(Sig::End)).unwrap();
        let left = app.left_unsaved.clone().expect("nothing was saved, and nothing said so");
        assert!(left.contains("could be saved nowhere, and they are lost") && left.contains("“Sub/N.md”"), "{left}");
        assert!(left.contains("the settings and the open tabs could not be saved either") && left.contains("the lock file of the settings could not be opened") && !left.contains("the notes are saved"), "{left}");
        assert!(outcome(Ok(()), app.left_unsaved.take()).is_err() && !data.join("settings.json").exists());

        // all saved: the app ends well; an error of the loop alone is that error
        let (d, mut app) = crate::tests::app("hup-saved", &[("Welcome.md", "hello")], 80, 12);
        app.core.store = Some(notes_core::settings::Store::at(d.0.join("data")));
        typ(&mut app, "eA world");
        take(&mut app, Ev::Signal(Sig::End)).unwrap();
        assert!(app.quit && app.left_unsaved.is_none());
        assert!(outcome(Ok(()), app.left_unsaved.take()).is_ok());
        assert!(d.0.join("data/settings.json").is_file());
        let e = outcome(Err(io::Error::other("the input thread is gone")), None).expect_err("the loop's error");
        assert_eq!(e.to_string(), "the input thread is gone");

        // left by the user's word (y to the question): no failure of the app's
        let (_d, mut app) = nowhere("quit-anyway");
        typ(&mut app, "<C-c>");
        assert!(!app.quit && app.quit_ask.is_some());
        assert!(screen(&app).contains("y Quit anyway"), "{}", screen(&app));
        typ(&mut app, "y");
        assert!(app.quit);
        app.hangup(); // as `run` does after the loop
        assert!(outcome(Ok(()), app.left_unsaved.take()).is_ok());
    }

    /// A terminal for the loop itself (`event_loop`), in place of the real one, and a user
    /// before it. Each frame is drawn as the real one draws it (the same drawing, on a
    /// screen of the app's size) and kept as text. The user's input goes into the queue as
    /// the thread that reads the terminal puts it there, at the moment it is received:
    ///
    /// - a step of `script` after each frame, once that frame is out and the loop waits
    ///   for input (`WAITS`): what a user types on seeing it, all of the step at once, with
    ///   what they type ahead of the next frame. When the script is over the input ends,
    ///   which ends the loop with an error (`Ev::Lost`);
    /// - what is in `racing` for a frame (counted from 0) while that frame is made: before
    ///   anything of it is drawn (false), or when it is drawn and not yet out (true). Typed
    ///   by a user who has the frame before it on their screen.
    struct Played {
        frames: Vec<String>,
        racing: Vec<(usize, bool, Vec<Ev>)>,
        tx: Sender<Ev>,
        /// a frame is out, and the step that follows it not typed yet
        out: std::rc::Rc<std::cell::Cell<bool>>,
    }

    impl Screen for Played {
        fn wipe(&mut self) -> io::Result<()> {
            Ok(())
        }
        fn frame(&mut self, app: &App) -> io::Result<()> {
            let n = self.frames.len();
            for drawn in [false, true] {
                if drawn {
                    self.frames.push(screen(app));
                }
                for (_, _, evs) in self.racing.iter_mut().filter(|(at, when, _)| (*at, *when) == (n, drawn)) {
                    evs.drain(..).for_each(|e| self.tx.send(e).unwrap());
                }
            }
            self.out.set(true);
            Ok(())
        }
        fn suspend(&mut self, _: &mut App) -> io::Result<()> {
            Ok(())
        }
    }

    /// The loop run on `app` with `script` (a step of keys after each frame, `Played`): how
    /// it ended, and the frames it drew.
    fn play(app: &mut App, script: Vec<Vec<Ev>>) -> (io::Result<()>, Vec<String>) {
        play_racing(app, script, vec![])
    }

    /// `play`, with input that comes while a frame is made (`Played::racing`).
    fn play_racing(app: &mut App, script: Vec<Vec<Ev>>, racing: Vec<(usize, bool, Vec<Ev>)>) -> (io::Result<()>, Vec<String>) {
        let (tx, rx) = mpsc::channel();
        let out = std::rc::Rc::new(std::cell::Cell::new(false));
        let mut term = Played { frames: vec![], racing, tx: tx.clone(), out: out.clone() };
        let (mut script, user) = (std::collections::VecDeque::from(script), tx.clone());
        WAITS.set(Some(Box::new(move || {
            if out.replace(false) {
                let next = script.pop_front().unwrap_or_else(|| vec![Ev::Lost(io::Error::new(io::ErrorKind::UnexpectedEof, "the script is over"))]);
                next.into_iter().for_each(|e| user.send(e).unwrap());
            }
        })));
        app.dirty = true;
        let ran = event_loop(app, &mut term, &rx, &tx);
        WAITS.set(None);
        (ran, term.frames)
    }

    /// The keys of `keys` as the terminal sends them: `^` the key to quit (Ctrl-c), `!` Esc,
    /// any other character itself.
    fn keys(keys: &str) -> Vec<Ev> {
        use crate::tests::key;
        use crossterm::event::{KeyCode, KeyModifiers};
        keys.chars()
            .map(|c| match c {
                '^' => key(KeyCode::Char('c'), KeyModifiers::CONTROL),
                '!' => key(KeyCode::Esc, KeyModifiers::NONE),
                c => key(KeyCode::Char(c), KeyModifiers::NONE),
            })
            .map(|k| Ev::Term(Event::Key(k)))
            .collect()
    }

    /// The question of a quit held back is on the frame `s`, with what is lost and its keys.
    fn asks(s: &str) -> bool {
        s.contains("Quitting now loses the changes to “Sub/N.md”.") && s.contains("y Quit anyway") && s.contains("Esc Stay")
    }

    /// The loop takes all the keys that wait in one turn, and draws once after them: Ctrl-c
    /// and a `y` typed right after it (ahead of the screen, as a user who expects the app to
    /// leave, or one whose keys come in one burst over a slow line) arrive together, before
    /// any frame showed that an edit can be kept nowhere. That `y` gives nothing up: the
    /// next frame asks, the edit is held, and only a `y` typed on seeing that frame leaves.
    /// With nothing to lose the same Ctrl-c leaves at once, and no question is ever drawn.
    #[test]
    fn a_y_typed_ahead_of_the_question_answers_nothing_in_the_loop() {
        // typed ahead, and then nothing more: the app is still there, asking, with the edit
        let (_d, mut app) = nowhere("loop-typed-ahead");
        let (ran, frames) = play(&mut app, vec![keys("^y")]);
        assert!(ran.is_err() && !app.quit, "left on a y that came before the question was drawn: {frames:#?}");
        assert!(!asks(&frames[0]) && asks(&frames[1]), "{frames:#?}");
        assert_eq!(frames.len(), 2);
        assert_eq!(app.core.vault.note(Path::new("Sub/N.md")).unwrap().text, "n typed");
        assert!(app.clip.take_out().is_empty(), "the y was the editor's");

        // the same, and then the answer to the frame that asked: the app leaves by that word
        let (_d, mut app) = nowhere("loop-answered");
        let (ran, frames) = play(&mut app, vec![keys("^y"), keys("y")]);
        assert!(ran.is_ok() && app.quit && app.left_unsaved.is_none(), "{ran:?} {frames:#?}");
        assert!(asks(&frames[1]), "{frames:#?}");

        // a burst of them, some sent as a key held down: none answers before its frame
        let (_d, mut app) = nowhere("loop-burst");
        let mut burst = keys("^yyy^yy");
        if let Ev::Term(Event::Key(k)) = &mut burst[2] {
            k.kind = crossterm::event::KeyEventKind::Repeat;
        }
        let held = || {
            let mut y = keys("y");
            if let Ev::Term(Event::Key(k)) = &mut y[0] {
                k.kind = crossterm::event::KeyEventKind::Repeat;
            }
            y
        };
        // (then, on the question: a y held down, a try again with a y typed ahead of its
        // outcome, Esc, which stays; quit asked anew and answered)
        let (ran, frames) = play(&mut app, vec![burst, held(), keys("qy"), keys("!"), keys("^"), keys("y")]);
        assert!(ran.is_ok() && app.quit, "{ran:?} {frames:#?}");
        assert!(asks(&frames[1]) && asks(&frames[2]) && asks(&frames[3]), "the question went, or the app, before it was answered: {frames:#?}");
        assert!(!asks(&frames[4]) && frames[4].contains("n typed"), "Esc stays, with the edit: {frames:#?}");
        assert!(asks(&frames[5]) && frames.len() == 7, "{frames:#?}");

        // nothing to lose: Ctrl-c saves and leaves, and y is never asked for
        let (d, mut app) = crate::tests::app("loop-healthy", &[("Welcome.md", "hello")], 80, 12);
        typ(&mut app, "eA world<Esc>");
        let (ran, frames) = play(&mut app, vec![keys("^")]);
        assert!(ran.is_ok() && app.quit && app.left_unsaved.is_none());
        assert!(frames.iter().all(|f| !f.contains("Quit anyway")), "{frames:#?}");
        assert_eq!(fs::read_to_string(d.vault().join("Welcome.md")).unwrap(), "hello world");
    }

    /// A terminal too small to draw anything on shows no question, and so takes no answer:
    /// `y` there gives nothing up, however often it comes. The frame says that the app has
    /// not quit; made large enough, the terminal shows the question, and `y` answers it.
    #[test]
    fn a_question_the_terminal_is_too_small_for_is_not_answered() {
        let (_d, mut app) = nowhere("loop-too-small");
        app.size = (28, 5);
        let wider = || vec![Ev::Term(Event::Resize(100, 20))];
        let (ran, frames) = play(&mut app, vec![keys("^"), keys("y"), keys("y"), wider(), keys("y")]);
        assert!(ran.is_ok() && app.quit, "{ran:?} {frames:#?}");
        for f in &frames[..4] {
            assert!(f.contains("Terminal too small") && !f.contains("Quit anyway"), "{frames:#?}");
        }
        assert!(frames[1].replace('\n', " ").contains("Not quit"), "{frames:#?}");
        assert!(asks(&frames[4]) && frames.len() == 6, "left before the question could be read: {frames:#?}");

        // shown, then made too small: the question is on the screen no more, and y waits
        let (_d, mut app) = nowhere("loop-shrunk");
        let small = || vec![Ev::Term(Event::Resize(28, 5))];
        let (ran, frames) = play(&mut app, vec![keys("^"), small(), keys("y")]);
        assert!(ran.is_err() && !app.quit, "{frames:#?}");
        assert!(asks(&frames[1]) && !frames[2].contains("Quit anyway") && !frames[3].contains("Quit anyway"), "{frames:#?}");
    }

    /// What was received before the frame that asks was out on the terminal was typed
    /// without the question, whenever the loop takes it in. A `y` that stood in the queue
    /// before anything of that frame was drawn (the turn that asked was over: the key is
    /// taken in only after the drawing), or came while the frame was drawn and written,
    /// gives nothing up: the app stays, with the edit and the question. A `y` typed on
    /// seeing the frame is the answer, in the same turn as the ones before it: nothing
    /// waits, and nothing of the input is dropped.
    #[test]
    fn a_y_received_before_the_question_was_out_answers_nothing() {
        let note = |app: &App| app.core.vault.note(Path::new("Sub/N.md")).unwrap().text.clone();
        for drawn in [false, true] {
            let (_d, mut app) = nowhere("loop-early-y");
            let (ran, frames) = play_racing(&mut app, vec![keys("^")], vec![(1, drawn, keys("y"))]);
            assert!(ran.is_err() && !app.quit, "left on a y received before the question was out ({drawn}): {frames:#?}");
            assert!(!asks(&frames[0]) && asks(&frames[1]) && frames.len() == 2, "{frames:#?}");
            assert!(app.quit_ask.is_some() && note(&app) == "n typed");

            // the same, and the answer behind it
            let (_d, mut app) = nowhere("loop-early-y-answered");
            let (ran, frames) = play_racing(&mut app, vec![keys("^"), keys("y")], vec![(1, drawn, keys("y"))]);
            assert!(ran.is_ok() && app.quit && app.left_unsaved.is_none(), "{ran:?} {frames:#?}");
            assert!(asks(&frames[1]), "{frames:#?}");
        }

        // nothing before it: the y on seeing the question leaves
        let (_d, mut app) = nowhere("loop-fresh-y");
        let (ran, frames) = play(&mut app, vec![keys("^"), keys("y")]);
        assert!(ran.is_ok() && app.quit && asks(&frames[1]), "{ran:?} {frames:#?}");

        // more of it waiting when the question is drawn: a y, a try again, a y. The try asks
        // anew, of which nothing is drawn yet: the y behind it is no answer, and neither is
        // one typed on seeing the question before it. The frame of the new one is.
        let (_d, mut app) = nowhere("loop-early-retry");
        let (ran, frames) = play_racing(&mut app, vec![keys("^"), keys("y"), keys("y")], vec![(1, false, keys("yqy"))]);
        assert!(ran.is_ok() && app.quit, "{ran:?} {frames:#?}");
        assert!(asks(&frames[1]) && asks(&frames[2]), "left before the question asked anew was drawn: {frames:#?}");

        // Esc and the key to quit waiting: the question drawn is over, and the one asked
        // then is another, not drawn yet
        let (_d, mut app) = nowhere("loop-early-esc");
        let (ran, frames) = play_racing(&mut app, vec![keys("^"), keys("y"), keys("y")], vec![(1, true, keys("!^"))]);
        assert!(ran.is_ok() && app.quit, "{ran:?} {frames:#?}");
        assert!(asks(&frames[1]) && asks(&frames[2]), "{frames:#?}");

        // ordinary keys waiting: the question is over with the first, and they are the
        // editor's, as is the y typed behind them: none is dropped
        let (_d, mut app) = nowhere("loop-early-key");
        let (ran, frames) = play_racing(&mut app, vec![keys("^"), keys("y")], vec![(1, false, keys("ix"))]);
        assert!(ran.is_err() && !app.quit && app.quit_ask.is_none(), "{frames:#?}");
        assert!(asks(&frames[1]) && !asks(&frames[2]) && note(&app) == "n typexyd", "{frames:#?}");
    }

    /// A question that was out is answered by what comes from then on, also while the
    /// screen is drawn again as it is: a `y` received during such a frame has had the
    /// question before it.
    #[test]
    fn a_question_drawn_again_as_it_is_stays_answerable() {
        let (_d, mut app) = nowhere("loop-drawn-again");
        let (ran, frames) = play(&mut app, vec![keys("^")]);
        assert!(ran.is_err() && !app.quit && asks(&frames[1]), "{frames:#?}");
        for drawn in [false, true] {
            let (_d, mut app) = nowhere("loop-drawn-again-y");
            play(&mut app, vec![keys("^")]).0.unwrap_err();
            let (ran, frames) = play_racing(&mut app, vec![], vec![(0, drawn, keys("y"))]);
            assert!(ran.is_ok() && app.quit && asks(&frames[0]), "{ran:?} {frames:#?}");
        }
    }

    /// A terminal resized shows the question no more as it was, from the moment that is
    /// known: a `y` that comes in the same turn as the new size, behind it, is no answer,
    /// to a terminal now too small to show the question as little as to one that will show
    /// it again. The frame for the new size is what a `y` answers.
    #[test]
    fn a_y_behind_a_resize_waits_for_the_question_to_be_drawn_again() {
        let with_y = |w, h| {
            let mut batch = vec![Ev::Term(Event::Resize(w, h))];
            batch.extend(keys("y"));
            batch
        };
        // shown, then too small and y in one turn
        let (_d, mut app) = nowhere("loop-resize-y");
        let (ran, frames) = play(&mut app, vec![keys("^"), with_y(28, 5)]);
        assert!(ran.is_err() && !app.quit, "left with the question off the screen: {frames:#?}");
        assert!(asks(&frames[1]) && frames[2].contains("Terminal too small") && frames.len() == 3, "{frames:#?}");
        assert_eq!(app.core.vault.note(Path::new("Sub/N.md")).unwrap().text, "n typed");

        // large again and y in one turn: not yet; the y on seeing it leaves
        let (_d, mut app) = nowhere("loop-resize-back");
        let (ran, frames) = play(&mut app, vec![keys("^"), with_y(28, 5), with_y(100, 20), keys("y")]);
        assert!(ran.is_ok() && app.quit, "{ran:?} {frames:#?}");
        assert!(frames[2].contains("Terminal too small") && asks(&frames[3]), "{frames:#?}");

        // another size that shows the question
        let (_d, mut app) = nowhere("loop-resize-other");
        let (ran, frames) = play(&mut app, vec![keys("^"), with_y(90, 18)]);
        assert!(ran.is_err() && !app.quit && asks(&frames[1]) && asks(&frames[2]), "{frames:#?}");
        let (_d, mut app) = nowhere("loop-resize-other-y");
        let (ran, frames) = play(&mut app, vec![keys("^"), with_y(90, 18), keys("y")]);
        assert!(ran.is_ok() && app.quit && asks(&frames[2]), "{ran:?} {frames:#?}");
    }

    /// The other program of the test below (`test_hooks::Peer`); as a test of its own it
    /// does nothing.
    #[test]
    fn another_program_holds_the_settings() {
        notes_core::test_hooks::settings_peer();
    }

    /// The loop itself while another program holds the lock of the settings (a real lock,
    /// in another process): a held `q` that the terminal sent as forty keys, then Esc and
    /// more keys, all waiting in the queue, are taken in one turn that waits for no lock.
    /// The quit was given up by the Esc, and the keys after it were typed. A `q` after
    /// that leaves the loop turning by itself (it is woken to look again, with no input),
    /// and it ends once the other program has saved and let go, nothing of either lost.
    /// A signal to end meanwhile cannot look again: it waits for the lock, and saves.
    #[test]
    #[cfg_attr(not(feature = "timing-tests"), ignore = "depends on real time: cargo test --features timing-tests")]
    fn the_loop_takes_input_while_another_program_holds_the_settings() {
        use crate::tests::key;
        use crossterm::event::{KeyCode, KeyModifiers};
        use notes_core::settings::{LOCK_WAIT, Pref, Store};
        use notes_core::test_hooks::Peer;
        const PEER: &str = "term::tests::another_program_holds_the_settings";
        let (d, mut app) = app("loop-lock", &[("Welcome.md", "hello")], 80, 12);
        let data = d.0.join("data");
        app.core.store = Some(Store::at(&data));
        app.run(Command::SetPref(Pref::SmartQuotes(true)));
        typ(&mut app, "e");
        let (tx, rx) = std::sync::mpsc::channel();
        let keys = |keys: &str| {
            for c in keys.chars() {
                let code = if c == '\x1b' { KeyCode::Esc } else { KeyCode::Char(c) };
                tx.send(Ev::Term(Event::Key(key(code, if c.is_uppercase() { KeyModifiers::SHIFT } else { KeyModifiers::NONE })))).unwrap();
            }
        };
        let peer = Peer::hold(&data, PEER);
        // (Esc: out of the editor, where q is typed; then the burst, the Esc that gives the
        // quit up, and an edit)
        keys(&format!("\x1b{}\x1beA world", "q".repeat(40)));
        let from = Instant::now();
        turn(&mut app, &rx).unwrap();
        assert!(from.elapsed() < LOCK_WAIT / 5, "the turn waited for the lock: {:?}", from.elapsed());
        assert!(!app.quit && app.quit_ask.is_none());
        assert_eq!(app.core.vault.note(Path::new("Welcome.md")).unwrap().text, "hello world", "the keys after the Esc were not taken");
        // q: the loop turns by itself until the settings are written, and then ends
        keys("\x1b\x1bq");
        turn(&mut app, &rx).unwrap();
        assert!(!app.quit && app.quit_ask == Some(notes_core::app::Quit::Waiting) && screen(&app).contains("Saving the settings"), "{}", screen(&app));
        let from = Instant::now();
        for _ in 0..3 {
            turn(&mut app, &rx).unwrap();
        }
        assert!(!app.quit && from.elapsed() < LOCK_WAIT / 5, "the loop is not woken to look again: {:?}", from.elapsed());
        let letting_go = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(200));
            peer.release(r#"{"smart_dashes": true}"#);
        });
        while !app.quit {
            assert!(from.elapsed() < LOCK_WAIT, "the loop did not end when the lock was free");
            turn(&mut app, &rx).unwrap();
        }
        letting_go.join().unwrap();
        assert_eq!(fs::read_to_string(d.vault().join("Welcome.md")).unwrap(), "hello world");
        let (s, _) = Store::at(&data).load();
        assert!(s.smart_quotes && s.smart_dashes && s.sessions.get(&d.vault()).is_some_and(|t| t.contains("Welcome.md")), "{s:?}");

        // a signal to end while the lock is held: the app waits for it (there is no later
        // try), and ends as one that saved all
        let mut app = crate::tests::reopen(&d, 80, 12);
        app.core.store = Some(Store::at(&data));
        app.run(Command::SetPref(Pref::SmartQuotes(false)));
        app.run(Command::SetPref(Pref::TextReplace(true)));
        assert!(app.msg.is_none());
        let peer = Peer::hold(&data, PEER);
        app.run(Command::SetPref(Pref::SmartQuotes(true)));
        assert!(app.core.settings_waiting());
        let held_for = std::time::Duration::from_millis(300);
        let letting_go = std::thread::spawn(move || {
            std::thread::sleep(held_for);
            peer.release("");
        });
        let from = Instant::now();
        take(&mut app, Ev::Signal(Sig::End)).unwrap();
        assert!(from.elapsed() >= held_for && app.quit && app.left_unsaved.is_none(), "{:?} {:?}", from.elapsed(), app.left_unsaved);
        letting_go.join().unwrap();
        let (s, _) = Store::at(&data).load();
        assert!(s.smart_quotes && s.text_replace);

        // a lock that is not let go of: the app that is ended waits for it no longer than
        // it may (`END_LOCK_WAIT`), well within what a console event waits for the end
        // (`CONSOLE_WAIT`: the terminal is given back and the outcome said in what is
        // left). The edit is saved, the settings are not, nothing was written without the
        // lock, and the app ends as one that did not save all, saying which.
        let mut app = crate::tests::reopen(&d, 80, 12);
        app.core.store = Some(Store::at(&data));
        let before = fs::read(data.join("settings.json")).unwrap();
        let mut peer = Peer::hold(&data, PEER);
        app.run(Command::SetPref(Pref::SmartQuotes(false)));
        typ(&mut app, "eA!<Esc>");
        let from = Instant::now();
        take(&mut app, Ev::Signal(Sig::End)).unwrap();
        let took = from.elapsed();
        assert!(took >= crate::app::END_LOCK_WAIT, "ended without waiting for the other program's save: {took:?}");
        assert!(took < CONSOLE_WAIT - std::time::Duration::from_secs(1), "no time is left to give the terminal back: {took:?}");
        assert!(app.quit && peer.holds());
        assert_eq!(fs::read_to_string(d.vault().join("Welcome.md")).unwrap(), "hello world!");
        assert_eq!(fs::read(data.join("settings.json")).unwrap(), before, "written without the lock");
        let left = app.left_unsaved.clone().expect("the settings were not saved, and nothing said so");
        assert!(left.contains("without saving the settings") && left.contains(notes_core::settings::BUSY) && left.contains("the notes are saved"), "{left}");
        assert!(outcome(Ok(()), app.left_unsaved.take()).is_err());
        peer.release("");
    }

    /// While the app starts, a signal to end ends the program at once, the terminal given
    /// back if it was taken (in part, even); a stop, and every signal once the app runs, is
    /// the loop's.
    #[test]
    fn a_signal_at_the_start_ends_the_program_and_later_is_the_loops() {
        for (taken, running) in [(false, false), (true, false), (true, true), (false, true)] {
            let st = Stage { taken, running };
            assert_eq!(ends_now(&st, Sig::End), (!running).then_some(taken), "{taken} {running}");
            assert_eq!(ends_now(&st, Sig::Stop), None);
        }
    }

    /// The names in the folder `dir`, sorted.
    fn names(dir: &Path) -> Vec<String> {
        let mut v: Vec<String> = fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        v.sort();
        v
    }

    /// The notes the tabs show.
    fn tabs(app: &App) -> Vec<String> {
        app.core.ws.tabs.iter().filter_map(|t| if let Tab::Note(p) = &t.tab { Some(p.display().to_string()) } else { None }).collect()
    }

    /// What the loop does with a stop that was asked for (Ctrl-z or SIGTSTP), `while_stopped`
    /// in place of the time the program is stopped. Whether it was stopped. Unix: nowhere else
    /// is a stop asked for (`Act::Suspend`), so the tests of a stop are Unix ones.
    #[cfg(unix)]
    fn stop(app: &mut App, while_stopped: impl FnOnce(&mut App)) -> bool {
        assert!(std::mem::take(&mut app.suspend), "a stop was asked for");
        stopped(app, |app| {
            while_stopped(app);
            Ok(())
        })
        .unwrap()
    }

    /// The app started as `run` starts it, a terminal of 80×24 taken without fail.
    fn start(vault: Option<PathBuf>, wake: fn()) -> io::Result<App> {
        begin(vault, wake, || Ok(((), (80, 24)))).map(|(_, app, _)| app)
    }

    /// Says when it is dropped: a terminal given back.
    struct Flag<'a>(&'a std::cell::Cell<bool>);

    impl Drop for Flag<'_> {
        fn drop(&mut self) {
            self.0.set(true);
        }
    }

    /// The terminal is taken, whole and with its size, before anything is read or opened:
    /// where that fails (no terminal, no alternate screen, no size), the vault named, the
    /// vault open last and the settings are as they were. Settings of an earlier version
    /// are not taken over, an empty folder gets no note.
    #[test]
    fn a_terminal_that_cannot_be_taken_leaves_vaults_and_settings_untouched() {
        let d = Dir::new("start-no-term");
        let (data, v) = (d.0.join("data"), d.vault());
        fs::create_dir_all(&data).unwrap();
        // (settings an earlier version kept: a start writes `settings.json` from them)
        fs::write(data.join("app.ron"), format!("{{\"vault\": {:?}, \"dark\": \"true\"}}", v.display().to_string())).unwrap();
        let untouched = || names(&v).is_empty() && names(&data) == ["app.ron"];
        for vault in [None, Some(v.clone())] {
            let e = begin::<()>(vault, || {}, || Err(io::Error::other("no size"))).err().expect("no terminal");
            assert_eq!(e.to_string(), "no size");
            assert!(untouched(), "{:?} {:?}", names(&v), names(&data));
        }
        // with a terminal: taken first, then the settings and the vault open last
        let given_back = std::cell::Cell::new(false);
        let (term, mut app, warning) = begin(
            None,
            || {},
            || {
                assert!(untouched(), "something was read or opened before the terminal was taken");
                Ok((Flag(&given_back), (100, 30)))
            },
        )
        .unwrap();
        assert_eq!((app.size, warning, app.core.vault.root.as_deref()), ((100, 30), None, Some(v.as_path())));
        assert!(names(&v) == ["Welcome.md"] && names(&data).contains(&"settings.json".to_string()) && !given_back.get());
        app.hangup();
        drop(term);
        assert!(given_back.get());
    }

    /// Damaged settings are told where they can be read: in the status bar while the app
    /// runs, and handed to `run` to print when the terminal is the shell's again. A start
    /// that fails gives the terminal back before it says why.
    #[test]
    fn a_warning_of_the_start_is_shown_and_kept_for_the_shell() {
        let d = Dir::new("start-warning");
        let data = d.0.join("data");
        fs::create_dir_all(&data).unwrap();
        fs::write(data.join("settings.json"), "{ not json").unwrap();
        let (_, mut app, warning) = begin(Some(d.vault()), || {}, || Ok(((), (160, 24)))).unwrap();
        let w = warning.expect("the warning");
        assert!(w.contains("settings.json could not be read") && w.contains("settings.json.damaged"), "{w}");
        assert!(app.msg.as_ref().is_some_and(|m| m.error && m.text == w), "{:?}", app.msg);
        assert!(screen(&app).contains("settings.json could not be read"), "{}", screen(&app));
        app.hangup();
        // a vault that cannot be opened: the terminal is given back, then the error
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(d.vault(), fs::Permissions::from_mode(0o000)).unwrap();
            if fs::read_dir(d.vault()).is_err() {
                let given_back = std::cell::Cell::new(false);
                let e = begin(Some(d.vault()), || {}, || Ok((Flag(&given_back), (80, 24)))).err().expect("not opened");
                assert!(given_back.get() && e.to_string().contains("could not be opened as a vault"), "{e}");
            }
            fs::set_permissions(d.vault(), fs::Permissions::from_mode(0o755)).unwrap();
        }
    }

    /// Two vaults with a tab of their own each, opened one after the other (B last).
    fn two_vaults(name: &str) -> (Dir, PathBuf, PathBuf) {
        let d = Dir::new(name);
        let (a, b) = (d.0.join("A"), d.0.join("B"));
        for (v, n) in [(&a, "Alpha"), (&b, "Beta")] {
            fs::create_dir_all(v).unwrap();
            fs::write(v.join("Welcome.md"), "welcome").unwrap();
            fs::write(v.join(format!("{n}.md")), n).unwrap();
            let mut app = start(Some(v.clone()), || {}).unwrap();
            assert_eq!(app.core.vault.root.as_deref(), Some(v.as_path()));
            app.run(Command::Open { rel: format!("{n}.md").into(), new_tab: true });
            app.hangup();
        }
        (d, a, b)
    }

    /// Started without a vault, the app opens the one open last with its tabs; started with
    /// one, that one with its own tabs, and the one open last is not opened first: nothing
    /// is written into it, and its tabs are not the ones shown.
    #[test]
    fn the_vault_named_or_else_the_last_one_is_the_only_one_opened() {
        let (_d, a, b) = two_vaults("start");
        let mut app = start(None, || {}).unwrap();
        assert_eq!((app.core.vault.root.as_deref(), tabs(&app)), (Some(b.as_path()), vec!["Welcome.md".to_string(), "Beta.md".to_string()]));
        app.hangup();
        // (an empty folder gets a note when it is opened as a vault: none is put there)
        for n in names(&b) {
            fs::remove_file(b.join(n)).unwrap();
        }
        let mut app = start(Some(a.clone()), || {}).unwrap();
        assert_eq!((app.core.vault.root.as_deref(), tabs(&app)), (Some(a.as_path()), vec!["Welcome.md".to_string(), "Alpha.md".to_string()]));
        assert!(names(&b).is_empty(), "the vault open last was opened: {:?}", names(&b));
        assert!(app.msg.is_none(), "{:?}", app.msg);
        app.hangup();
        // the one named is the one open last from then on
        let app = start(None, || {}).unwrap();
        assert_eq!((app.core.vault.root.as_deref(), tabs(&app)), (Some(a.as_path()), vec!["Welcome.md".to_string(), "Alpha.md".to_string()]));
        assert!(names(&b).is_empty());
    }

    /// A vault named that cannot be opened is an error of the start: the app does not run
    /// on the vault open last instead, opens nothing and changes no settings. A last vault
    /// that cannot be opened leaves the app without one, and says why.
    #[test]
    fn a_vault_that_cannot_be_opened_is_said_and_no_other_is_opened() {
        let (d, a, b) = two_vaults("start-fail");
        let settings = d.0.join("data").join("settings.json");
        let before = fs::read(&settings).unwrap();
        for n in names(&b) {
            fs::remove_file(b.join(n)).unwrap();
        }
        let e = start(Some(d.0.join("Nowhere")), || {}).err().expect("no folder");
        assert!(e.kind() == io::ErrorKind::NotFound && e.to_string().contains("is no folder"), "{e}");
        let e = start(Some(a.join("Welcome.md")), || {}).err().expect("a file");
        assert!(e.to_string().contains("is no folder"), "{e}");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let shut = |dir: &Path, mode| fs::set_permissions(dir, fs::Permissions::from_mode(mode)).unwrap();
            shut(&a, 0o000);
            // (not for a user who may read every folder)
            if fs::read_dir(&a).is_err() {
                let e = start(Some(a.clone()), || {}).err().expect("a folder that may not be read");
                assert!(e.to_string().contains("could not be opened as a vault"), "{e}");
                shut(&a, 0o755);
                assert!(names(&b).is_empty(), "the vault open last was opened instead");
                // the last one (B) may not be read: the app starts, without a vault
                shut(&b, 0o000);
                let app = start(None, || {}).unwrap();
                shut(&b, 0o755);
                assert!(app.core.vault.root.is_none());
                assert!(app.msg.as_ref().is_some_and(|m| m.error && m.text.contains("could not be opened as a vault")), "{:?}", app.msg);
            }
            shut(&a, 0o755);
        }
        assert!(names(&b).is_empty());
        assert_eq!(fs::read(&settings).unwrap(), before, "a start that failed changed the settings");
    }

    /// Ctrl-z with an edit that can be saved: it is on disk before the program stops, no
    /// copy is made, and what another program wrote meanwhile is shown when it goes on.
    #[cfg(unix)]
    #[test]
    fn a_stop_saves_first_and_the_vault_is_read_when_the_program_goes_on() {
        let (d, mut app) = app("stop-saved", &[("Welcome.md", "hello"), ("Other.md", "other")], 80, 12);
        typ(&mut app, "eA world<Esc><C-z>");
        let v = d.vault();
        assert!(stop(&mut app, |app| {
            assert_eq!(fs::read_to_string(v.join("Welcome.md")).unwrap(), "hello world", "saved before the stop");
            assert!(app.core.vault.dirty().is_empty() && app.core.vault.spares().is_empty());
            assert_eq!(names(&v), ["Other.md", "Welcome.md"]);
            fs::write(v.join("Other.md"), "changed meanwhile").unwrap();
            fs::write(v.join("Welcome.md"), "hello there").unwrap();
        }));
        assert!(!app.quit && app.msg.as_ref().is_none_or(|m| !m.error), "{:?}", app.msg);
        assert_eq!(app.core.vault.note(Path::new("Other.md")).unwrap().text, "changed meanwhile");
        // the note in the editor too: what is typed next is typed into what is on disk
        assert!(app.core.vault.conflicts().is_empty() && app.core.vault.dirty().is_empty());
        typ(&mut app, "A!<Esc><C-s>");
        assert_eq!(fs::read_to_string(v.join("Welcome.md")).unwrap(), "hello there!");
    }

    /// A stop with an edit whose file another program changed: the save is a conflict, so
    /// the edit goes into a draft next to the file before the program stops (it may never
    /// go on). When it goes on, the edit is still the one here and the question is still
    /// asked; the draft stays (nothing is removed), and stands for the same text at the
    /// next stop: no second one is made. Either answer does what it says.
    #[cfg(unix)]
    #[test]
    fn a_stop_with_a_conflict_keeps_the_edit_in_a_draft_and_the_question_open() {
        for answer in ["o", "r"] {
            let (d, mut app) = app(&format!("stop-conflict-{answer}"), &[("Welcome.md", "hello")], 80, 16);
            let v = d.vault();
            typ(&mut app, "eA world<Esc><C-z>");
            fs::write(v.join("Welcome.md"), "theirs").unwrap();
            let draft = v.join("Welcome (unsaved draft).md");
            for round in 0..3 {
                assert!(stop(&mut app, |app| {
                    // as it stands if the program is never continued
                    assert_eq!(fs::read_to_string(v.join("Welcome.md")).unwrap(), "theirs", "{round}");
                    assert_eq!(fs::read_to_string(&draft).unwrap(), "hello world", "{round}");
                    assert_eq!(names(&v), ["Welcome (unsaved draft).md", "Welcome.md"], "one copy of one text ({round})");
                    assert_eq!(app.core.vault.conflicts(), [Path::new("Welcome.md")]);
                    assert!(matches!(app.core.vault.spares(), [s] if s.draft && s.at == draft && s.vault == v), "{:?}", app.core.vault.spares());
                }));
                assert_eq!(names(&v), ["Welcome (unsaved draft).md", "Welcome.md"], "the draft stays ({round})");
                assert_eq!(app.core.vault.conflicts(), [Path::new("Welcome.md")], "{round}");
                assert!(app.core.vault.dirty().contains_key(Path::new("Welcome.md")), "{round}");
                assert_eq!(app.core.vault.note(Path::new("Welcome.md")).unwrap().text, "hello world", "{round}");
                // the draft is a note of the vault like any other, read when the program went on
                assert_eq!(app.core.vault.note(Path::new("Welcome (unsaved draft).md")).map(|n| n.text.as_str()), Some("hello world"), "{round}");
                assert_eq!(fs::read_to_string(v.join("Welcome.md")).unwrap(), "theirs", "{round}");
                let s = screen(&app);
                assert!(s.contains("File changed on disk") && s.contains("● held"), "{s}");
                // (the dialog takes no Ctrl-z; a signal stops the program all the same)
                take(&mut app, Ev::Signal(Sig::Stop)).unwrap();
            }
            app.suspend = false;
            typ(&mut app, answer);
            let want = if answer == "o" { "hello world" } else { "theirs" };
            assert!(app.core.vault.conflicts().is_empty() && app.core.vault.dirty().is_empty(), "{answer}");
            assert_eq!(app.core.vault.note(Path::new("Welcome.md")).unwrap().text, want);
            assert_eq!(fs::read_to_string(v.join("Welcome.md")).unwrap(), want);
            assert_eq!(fs::read_to_string(&draft).unwrap(), "hello world", "the draft is the user's to remove");
        }
    }

    /// What stands under the name of a draft when the program goes on is not the app's to
    /// remove or to write over: a file another program put there while it was stopped
    /// stays as it is, also where it holds the very text of the draft, and so does what a
    /// link put there leads to. Where the copy no longer keeps the pending text, the next
    /// stop writes a new one under a free name.
    #[cfg(unix)]
    #[test]
    fn what_took_the_place_of_a_draft_survives_and_a_new_copy_is_made() {
        let (d, mut app) = app("stop-replaced", &[("Welcome.md", "hello")], 80, 16);
        let v = d.vault();
        typ(&mut app, "eA world<Esc><C-z>");
        fs::write(v.join("Welcome.md"), "theirs").unwrap();
        let (draft, second) = (v.join("Welcome (unsaved draft).md"), v.join("Welcome (unsaved draft) 1.md"));
        // replaced by a file with the same bytes: it stays, and keeps the text all the same
        assert!(stop(&mut app, |_| {
            fs::remove_file(&draft).unwrap();
            fs::write(&draft, "hello world").unwrap();
        }));
        assert_eq!(fs::read_to_string(&draft).unwrap(), "hello world");
        take(&mut app, Ev::Signal(Sig::Stop)).unwrap();
        // replaced by another text: theirs, kept; ours is written anew beside it
        assert!(stop(&mut app, |_| {
            assert_eq!(names(&v), ["Welcome (unsaved draft).md", "Welcome.md"]);
            fs::write(&draft, "their own notes").unwrap();
        }));
        assert_eq!(fs::read_to_string(&draft).unwrap(), "their own notes", "the file of another program was removed or changed");
        take(&mut app, Ev::Signal(Sig::Stop)).unwrap();
        assert!(stop(&mut app, |app| {
            assert_eq!((fs::read_to_string(&draft).unwrap().as_str(), fs::read_to_string(&second).unwrap().as_str()), ("their own notes", "hello world"));
            assert!(matches!(app.core.vault.spares(), [s] if s.at == second), "{:?}", app.core.vault.spares());
            // a link where the copy was: not read through, and what it leads to stays
            #[cfg(unix)]
            {
                fs::remove_file(&second).unwrap();
                fs::write(d.0.join("outside.md"), "hello world").unwrap();
                std::os::unix::fs::symlink(d.0.join("outside.md"), &second).unwrap();
            }
        }));
        take(&mut app, Ev::Signal(Sig::Stop)).unwrap();
        assert!(stop(&mut app, |app| {
            #[cfg(unix)]
            {
                assert!(fs::symlink_metadata(&second).unwrap().file_type().is_symlink());
                assert_eq!(fs::read_to_string(d.0.join("outside.md")).unwrap(), "hello world");
                let third = v.join("Welcome (unsaved draft) 2.md");
                assert_eq!(fs::read_to_string(&third).unwrap(), "hello world", "a link does not keep the edit");
                assert!(matches!(app.core.vault.spares(), [s] if s.at == third), "{:?}", app.core.vault.spares());
            }
            #[cfg(not(unix))]
            assert!(matches!(app.core.vault.spares(), [s] if s.at == second), "{:?}", app.core.vault.spares());
        }));
        assert_eq!(fs::read_to_string(&draft).unwrap(), "their own notes");
        assert_eq!(app.core.vault.conflicts(), [Path::new("Welcome.md")]);
        assert_eq!(app.core.vault.note(Path::new("Welcome.md")).unwrap().text, "hello world");
    }

    /// A copy stands for an edit of the vault it was made in only: the same path with the
    /// same text in a vault inside that one, or around it, gets a copy of its own.
    #[cfg(unix)]
    #[test]
    fn a_copy_of_another_vault_does_not_stand_for_an_edit_here() {
        let (d, mut app) = app("stop-nested", &[("Welcome.md", "hello"), ("Sub/Welcome.md", "hello")], 80, 16);
        let (v, sub) = (d.vault(), d.vault().join("Sub"));
        let conflict = |app: &mut App, dir: &Path| {
            typ(app, "eA world<Esc><C-z>");
            fs::write(dir.join("Welcome.md"), "theirs").unwrap();
            assert!(stop(app, |_| {}));
            app.core.vault.conflicts().to_vec()
        };
        assert_eq!(conflict(&mut app, &v), [Path::new("Welcome.md")]);
        let outer = app.core.vault.spares().to_vec();
        assert!(matches!(outer.as_slice(), [s] if s.vault == v && s.at == v.join("Welcome (unsaved draft).md") && s.holds()), "{outer:?}");
        // the vault inside: its own "Welcome.md", the same text pending
        typ(&mut app, "r");
        app.run(Command::SwitchVault(sub.clone()));
        *app.core.vault.watch_mut() = None;
        assert_eq!(app.core.vault.root.as_deref(), Some(sub.as_path()));
        *app.core.vault.spares_mut() = outer.clone();
        assert_eq!(conflict(&mut app, &sub), [Path::new("Welcome.md")]);
        assert!(matches!(app.core.vault.spares(), [s] if s.vault == sub && s.at == sub.join("Welcome (unsaved draft).md")), "{:?}", app.core.vault.spares());
        assert_eq!(fs::read_to_string(sub.join("Welcome (unsaved draft).md")).unwrap(), "hello world");
        // and the vault around it again, with the copy of the one inside at hand
        let inner = app.core.vault.spares().to_vec();
        typ(&mut app, "r");
        fs::write(v.join("Welcome.md"), "hello").unwrap();
        fs::remove_file(v.join("Welcome (unsaved draft).md")).unwrap();
        app.run(Command::SwitchVault(v.clone()));
        *app.core.vault.watch_mut() = None;
        app.run(Command::Open { rel: "Welcome.md".into(), new_tab: false });
        *app.core.vault.spares_mut() = inner;
        assert_eq!(conflict(&mut app, &v), [Path::new("Welcome.md")]);
        assert!(matches!(app.core.vault.spares(), [s] if s.vault == v && s.at == v.join("Welcome (unsaved draft).md")), "{:?}", app.core.vault.spares());
    }

    /// The folder `dir` moved aside to `moved` and a plain file put where it was, for as long
    /// as this lives: nothing can be written into the folder by its path, whoever runs the
    /// tests (root too, whom no mode keeps out), and what was in it stays as it was at
    /// `moved`. Dropped, the folder is put back.
    #[cfg(unix)]
    struct Blocked {
        dir: PathBuf,
        moved: PathBuf,
    }

    #[cfg(unix)]
    impl Blocked {
        fn new(dir: &Path) -> Blocked {
            let moved = dir.with_file_name(format!("{} (moved aside)", dir.file_name().unwrap().to_string_lossy()));
            fs::rename(dir, &moved).unwrap();
            fs::write(dir, "a file where the folder was").unwrap();
            assert!(fs::write(dir.join("probe"), "").is_err(), "a file stands where the folder was");
            Blocked { dir: dir.to_path_buf(), moved }
        }
    }

    #[cfg(unix)]
    impl Drop for Blocked {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.dir);
            let _ = fs::rename(&self.moved, &self.dir);
        }
    }

    /// A stop with an edit that can be written nowhere, not to its file, not as a draft
    /// next to it and not with the snapshots: the program is not stopped, and says so. The
    /// edit stays here, and once it can be saved the stop goes through.
    #[cfg(unix)]
    #[test]
    fn a_stop_is_refused_while_an_edit_can_be_kept_nowhere() {
        let (d, mut app) = app("stop-nowhere", &[("Sub/Welcome.md", "hello")], 80, 12);
        let (v, sub) = (d.vault(), d.vault().join("Sub"));
        app.run(Command::Open { rel: "Sub/Welcome.md".into(), new_tab: false });
        // the folder of the snapshots cannot be made: a file stands where it would be
        fs::create_dir_all(d.0.join("data")).unwrap();
        fs::write(d.0.join("data").join("recovery"), "").unwrap();
        typ(&mut app, "eA world<Esc>");
        let blocked = Blocked::new(&sub);
        typ(&mut app, "<C-z>");
        assert!(!stop(&mut app, |_| panic!("stopped with an edit kept nowhere")));
        assert!(!app.suspend && !app.quit);
        let m = app.msg.clone().expect("why");
        assert!(m.error && m.text.starts_with("Not stopped: an edit could be kept nowhere.") && m.text.contains("“Sub/Welcome.md” could not be saved anywhere"), "{m:?}");
        assert!(screen(&app).contains("Not stopped: an edit could be kept nowhere."), "{}", screen(&app));
        assert!(app.core.vault.dirty().contains_key(Path::new("Sub/Welcome.md")) && app.core.vault.spares().is_empty());
        assert_eq!(app.core.vault.note(Path::new("Sub/Welcome.md")).unwrap().text, "hello world");
        // nothing written anywhere: the note as it was, in its folder moved aside
        assert_eq!(names(&v), ["Sub", "Sub (moved aside)"]);
        assert_eq!(names(&blocked.moved), ["Welcome.md"]);
        assert_eq!(fs::read_to_string(blocked.moved.join("Welcome.md")).unwrap(), "hello");
        assert_eq!(fs::read_to_string(&sub).unwrap(), "a file where the folder was");
        // a signal is refused as the key is
        take(&mut app, Ev::Signal(Sig::Stop)).unwrap();
        assert!(!stop(&mut app, |_| panic!("stopped with an edit kept nowhere")));
        assert_eq!(fs::read_to_string(blocked.moved.join("Welcome.md")).unwrap(), "hello");
        drop(blocked);
        typ(&mut app, "A!<Esc><C-z>");
        assert!(stop(&mut app, |_| assert_eq!(fs::read_to_string(sub.join("Welcome.md")).unwrap(), "hello world!")));
        assert!(app.core.vault.dirty().is_empty() && app.core.vault.spares().is_empty());
        assert_eq!((names(&v), names(&sub)), (vec!["Sub".to_string()], vec!["Welcome.md".to_string()]));
    }

    /// A stop with an edit whose save fails and that takes no draft next to its file: it is
    /// kept with the snapshots, once for the same text, and stays pending here; the save
    /// goes through when it can.
    #[cfg(unix)]
    #[test]
    fn a_stop_with_a_failed_save_keeps_the_edit_with_the_snapshots() {
        let (d, mut app) = app("stop-snapshot", &[("Sub/Welcome.md", "hello")], 80, 12);
        let (v, sub) = (d.vault(), d.vault().join("Sub"));
        app.run(Command::Open { rel: "Sub/Welcome.md".into(), new_tab: false });
        typ(&mut app, "eA world<Esc>");
        let blocked = Blocked::new(&sub);
        let mut kept = vec![];
        for round in 0..2 {
            typ(&mut app, "<C-z>");
            assert!(stop(&mut app, |app| {
                let [s] = app.core.vault.spares() else { panic!("{:?}", app.core.vault.spares()) };
                assert!(!s.draft && s.at.starts_with(d.0.join("data").join("recovery")) && fs::read_to_string(&s.at).unwrap() == "hello world", "{s:?}");
                kept.push(s.at.clone());
            }));
            assert!(app.core.vault.dirty().contains_key(Path::new("Sub/Welcome.md")), "{round}");
            assert_eq!(app.core.vault.note(Path::new("Sub/Welcome.md")).unwrap().text, "hello world");
            assert_eq!(names(&v), ["Sub", "Sub (moved aside)"], "{round}");
            assert_eq!(names(&blocked.moved), ["Welcome.md"], "{round}");
            assert_eq!(fs::read_to_string(blocked.moved.join("Welcome.md")).unwrap(), "hello", "{round}");
        }
        assert_eq!(kept[0], kept[1], "one copy of one text");
        assert_eq!(names(kept[0].parent().unwrap()).len(), 1);
        drop(blocked);
        typ(&mut app, "<C-s>");
        assert!(app.core.vault.dirty().is_empty());
        assert_eq!(fs::read_to_string(sub.join("Welcome.md")).unwrap(), "hello world");
        assert_eq!((names(&v), names(&sub)), (vec!["Sub".to_string()], vec!["Welcome.md".to_string()]));
    }

    /// A note whose path is too long for the name of its snapshot folder: an edit of it that
    /// can be saved nowhere else is kept with the snapshots, in a folder that says which
    /// note it is for, and counts as kept only while the file recovery finds it for that
    /// file. The same copy stands for the same text at the next stop while the folder says
    /// so; once it says another note, the copy is nobody's (a restart would list it for no
    /// file): the stop is refused and the quit held back, and what the folder says stays as
    /// it is. With that gone it is said anew, the edit is kept, and after a quit and a new
    /// start the file recovery lists the copy for the file and puts it back.
    #[cfg(unix)]
    #[test]
    fn a_copy_with_the_snapshots_counts_only_while_the_file_recovery_finds_it_for_the_file() {
        use notes_core::app::Quit;
        use notes_core::paths::path_bytes;
        let (folder_name, file_name) = ("a".repeat(160), format!("{}.md", "b".repeat(120)));
        let rel = PathBuf::from(&folder_name).join(&file_name);
        let (d, mut app) = app("stop-long", &[("Welcome.md", "w"), (rel.to_str().unwrap(), "hello")], 80, 12);
        let (v, sub) = (d.vault(), d.vault().join(&folder_name));
        app.run(Command::Open { rel: rel.clone(), new_tab: false });
        typ(&mut app, "eA world<Esc>");
        let blocked = Blocked::new(&sub);
        let snaps = app.core.vault.snap_dir(&rel).unwrap();
        let said = snaps.join(notes_core::snapshots::SNAP_PATH);
        let kept = |app: &App| -> PathBuf {
            let [s] = app.core.vault.spares() else { panic!("{:?}", app.core.vault.spares()) };
            assert!(!s.draft && s.at.parent() == Some(&snaps) && fs::read_to_string(&s.at).unwrap() == "hello world", "{s:?}");
            s.at.clone()
        };
        // kept with the snapshots, the folder says the note; the same copy the next time
        let mut copies = vec![];
        for _ in 0..2 {
            typ(&mut app, "<C-z>");
            assert!(stop(&mut app, |app| copies.push(kept(app))));
            assert_eq!(fs::read(&said).unwrap(), path_bytes(&rel));
        }
        assert_eq!((copies[0].clone(), names(&snaps).len()), (copies[1].clone(), 2), "one copy of one text, and the path");
        // the folder says another note: the copy in it is found for no edit of this file
        let other = path_bytes(&PathBuf::from(&folder_name).join(format!("{}.md", "c".repeat(120))));
        fs::remove_file(&said).unwrap();
        fs::write(&said, &other).unwrap();
        let before = names(&snaps);
        typ(&mut app, "<C-z>");
        assert!(!stop(&mut app, |_| panic!("stopped with a copy the file recovery cannot find")));
        let m = app.msg.clone().expect("why");
        assert!(m.error && m.text.starts_with("Not stopped: an edit could be kept nowhere.") && m.text.contains("could not be saved anywhere"), "{m:?}");
        assert!(app.core.vault.spares().is_empty() && app.core.vault.dirty().contains_key(&rel));
        typ(&mut app, "<C-c>");
        assert!(!app.quit && app.quit_ask == Some(Quit::Edits), "{:?}", app.quit_ask);
        typ(&mut app, "<Esc>");
        assert!(!app.quit && app.quit_ask.is_none());
        assert_eq!((names(&snaps), fs::read(&said).unwrap()), (before, other), "what the folder says, and holds, stays");
        assert_eq!(app.core.vault.note(&rel).unwrap().text, "hello world");
        // nothing says whose folder it is: said anew, and the edit kept in a copy of its own
        fs::remove_file(&said).unwrap();
        typ(&mut app, "<C-z>");
        assert!(stop(&mut app, |app| copies.push(kept(app))));
        assert_eq!(fs::read(&said).unwrap(), path_bytes(&rel));
        // the quit goes through on that copy; the file is as it was, the edit not on disk
        typ(&mut app, "<C-c>");
        assert!(app.quit && app.quit_ask.is_none());
        assert_eq!(kept(&app), copies[2]);
        assert_eq!(fs::read_to_string(blocked.moved.join(&file_name)).unwrap(), "hello");
        drop(blocked);
        drop(app);
        // a new start: the file recovery lists the copy for the file, and puts it back
        let mut app = crate::tests::reopen(&d, 100, 20);
        typ(&mut app, ":file recovery<Enter>");
        let rec = app.recovery.as_ref().unwrap();
        assert!(matches!(&rec.files[..], [e] if e.dests == [rel.clone()] && !e.legacy), "{:?}", rec.files);
        typ(&mut app, "<Enter>");
        assert!(screen(&app).contains("hello world"), "{}", screen(&app));
        typ(&mut app, "ry");
        assert!(app.recovery.is_none(), "{:?}", app.msg);
        assert_eq!(fs::read_to_string(v.join(&rel)).unwrap(), "hello world");
    }

    /// A stop and a quit with an edit that only the snapshots can take, while the folder of
    /// its snapshots (or the one of all the vault's) takes files and cannot be listed: a
    /// copy written there would be found by no file recovery after a new start. The program
    /// is neither stopped nor left, says why, holds the edit as it was and writes nothing
    /// there, however often it is asked. Once the folder can be listed the edit is kept in
    /// one copy; the stop and the quit go through on it, and after a new start the file
    /// recovery lists it for the file and puts it back.
    #[cfg(unix)]
    #[test]
    fn a_stop_and_a_quit_are_held_while_the_file_recovery_could_not_list_the_copy() {
        use notes_core::app::Quit;
        use std::os::unix::fs::PermissionsExt;
        for of_the_vault in [false, true] {
            let rel = Path::new("Sub/Welcome.md");
            let (d, mut app) = app(if of_the_vault { "stop-unlisted-root" } else { "stop-unlisted" }, &[("Sub/Welcome.md", "hello")], 80, 12);
            let (v, sub) = (d.vault(), d.vault().join("Sub"));
            app.run(Command::Open { rel: rel.into(), new_tab: false });
            typ(&mut app, "eA world<Esc>");
            let blocked = Blocked::new(&sub);
            let snaps = app.core.vault.snap_dir(rel).unwrap();
            fs::create_dir_all(&snaps).unwrap();
            let closed = if of_the_vault { app.core.vault.recovery_dir().unwrap() } else { snaps.clone() };
            let mode = |m: u32| fs::set_permissions(&closed, fs::Permissions::from_mode(m)).unwrap();
            mode(0o300);
            // (not so for a user who may read every folder: then it is listed, and the copy
            // is kept and found as below)
            if fs::read_dir(&closed).is_err() {
                for round in 0..2 {
                    typ(&mut app, "<C-z>");
                    assert!(!stop(&mut app, |_| panic!("stopped with a copy the file recovery cannot find")), "{round}");
                    let m = app.msg.clone().expect("why");
                    assert!(m.error && m.text.starts_with("Not stopped: an edit could be kept nowhere.") && m.text.contains("“Sub/Welcome.md” could not be saved anywhere"), "{m:?}");
                    // a signal to stop is refused as the key is
                    take(&mut app, Ev::Signal(Sig::Stop)).unwrap();
                    assert!(!stop(&mut app, |_| panic!("stopped with a copy the file recovery cannot find")), "{round}");
                    typ(&mut app, "<C-c>");
                    assert!(!app.quit && app.quit_ask == Some(Quit::Edits), "{round}: {:?}", app.quit_ask);
                    assert!(screen(&app).contains("Not quit: not all could be saved"), "{}", screen(&app));
                    typ(&mut app, "<Esc>");
                    assert!(!app.quit && app.quit_ask.is_none(), "{round}");
                    // the edit is held as it was, and the note on disk is as it was
                    assert!(app.core.vault.spares().is_empty() && app.core.vault.dirty().contains_key(rel), "{round}");
                    assert_eq!(app.core.vault.note(rel).unwrap().text, "hello world", "{round}");
                    assert_eq!(fs::read_to_string(blocked.moved.join("Welcome.md")).unwrap(), "hello", "{round}");
                }
                mode(0o755);
                assert_eq!(names(&snaps), [""; 0], "written where no one would find it");
            }
            mode(0o755);
            // it can be listed: stopped with the edit in one copy there, and left on that copy
            let mut kept = vec![];
            for _ in 0..2 {
                typ(&mut app, "<C-z>");
                assert!(stop(&mut app, |app| {
                    let [s] = app.core.vault.spares() else { panic!("{:?}", app.core.vault.spares()) };
                    assert!(!s.draft && s.at.parent() == Some(&snaps) && fs::read_to_string(&s.at).unwrap() == "hello world", "{s:?}");
                    kept.push(s.at.clone());
                }));
            }
            assert_eq!((kept[0].clone(), names(&snaps).len()), (kept[1].clone(), 1), "one copy of one text");
            typ(&mut app, "<C-c>");
            assert!(app.quit && app.quit_ask.is_none(), "{:?}", app.msg);
            assert_eq!(names(&v), ["Sub", "Sub (moved aside)"]);
            assert_eq!(fs::read_to_string(blocked.moved.join("Welcome.md")).unwrap(), "hello", "the edit is not on disk");
            drop(blocked);
            drop(app);
            // a new start: the file recovery lists the copy for the file, and puts it back
            let mut app = crate::tests::reopen(&d, 100, 20);
            typ(&mut app, ":file recovery<Enter>");
            let rec = app.recovery.as_ref().unwrap();
            assert!(matches!(&rec.files[..], [e] if e.dests == [rel] && !e.legacy), "{:?}", rec.files);
            typ(&mut app, "<Enter>");
            assert!(screen(&app).contains("hello world"), "{}", screen(&app));
            typ(&mut app, "ry");
            assert!(app.recovery.is_none(), "{:?}", app.msg);
            assert_eq!(fs::read_to_string(v.join(rel)).unwrap(), "hello world");
        }
    }
}
