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
use crossterm::event::{
    self, DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture,
    Event,
};
use crossterm::execute;
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use notes_core::app::Core;
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use std::io::{self, Stdout, Write};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Mutex, MutexGuard};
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

static STAGE: Mutex<Stage> = Mutex::new(Stage {
    taken: false,
    running: false,
});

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
            app.note(
                notes_core::i18n::tr("Not suspended: no shell is there to continue the program.")
                    .to_string(),
            );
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
        self.0
            .resize(ratatui::layout::Rect::new(0, 0, size.width, size.height))?;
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
    execute!(
        io::stdout(),
        EnterAlternateScreen,
        EnableMouseCapture,
        EnableBracketedPaste
    )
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
    let _ = execute!(
        io::stdout(),
        DisableBracketedPaste,
        DisableMouseCapture,
        LeaveAlternateScreen,
        crossterm::cursor::Show
    );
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
        return Err(io::Error::other(
            "the output is no terminal: start it in one (over SSH: ssh -t)",
        ));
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
pub(crate) fn begin<T>(
    vault: Option<PathBuf>,
    wake: fn(),
    enter: impl FnOnce() -> io::Result<(T, (u16, u16))>,
) -> io::Result<(T, App, Option<String>)> {
    use notes_core::vault::Effect;
    let vault = match vault {
        Some(d) if !d.is_dir() => {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!("“{}” is no folder", d.display()),
            ));
        }
        // (a whole path as it is spelled: Windows would take a `..` out of it by the text alone)
        Some(d) if cfg!(windows) && d.is_absolute() => Some(d),
        Some(d) => Some(std::path::absolute(&d).unwrap_or(d)),
        None => None,
    };
    let (term, size) = enter()?;
    // a file the terminal cannot show is not handed to an app here: that may be on another
    // machine than the user, and would write over the screen
    let mut core = Core::default();
    core.wake = wake;
    let mut app = App::new(core, Theme::from_env());
    app.size = size;
    let (warning, fx) = app.core.start_on(vault.clone(), &mut app.docs);
    // (the agent takes its endpoint from the settings, and reads its key off this thread)
    notes_agent::setup(&mut app.core);
    // (and its browser, on Linux: the helper's lines wake the loop through `Core::wake`,
    // and `Core::tick` asks for the next turn while a request runs)
    notes_web::install(&mut app.core);
    // (the folder named is the open vault, under the path it is kept by: `Core::vault_at`)
    if let Some(d) = vault
        && !app.core.is_open(&d)
    {
        let why = fx.into_iter().rev().find_map(|e| {
            if let Effect::Error { msg, .. } = e {
                Some(msg)
            } else {
                None
            }
        });
        drop(term);
        if let Some(w) = warning {
            eprintln!("{w}");
        }
        return Err(io::Error::other(why.unwrap_or_else(|| {
            format!("“{}” could not be opened as a vault", d.display())
        })));
    }
    app.take_in(
        warning
            .iter()
            .map(|w| Effect::Error {
                msg: w.clone(),
                file: None,
            })
            .collect(),
    );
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
    signals(tx.clone()).map_err(|e| {
        io::Error::new(
            e.kind(),
            format!("could not register terminal signal handlers: {e}"),
        )
    })?;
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
    let ran = event_loop(&mut app, &mut term, &rx);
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
fn event_loop(app: &mut App, term: &mut impl Screen, rx: &Receiver<Ev>) -> io::Result<()> {
    loop {
        if app.repaint {
            term.wipe()?;
            (app.repaint, app.dirty) = (false, true);
        }
        if app.dirty {
            term.frame(app)?;
            app.dirty = false;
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
        Err(RecvTimeoutError::Disconnected) => {
            return Err(io::Error::other("the input thread is gone"));
        }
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
        Ev::Signal(Sig::End) => app.hangup(),
        Ev::Signal(Sig::Stop) => app.suspend = true,
        Ev::Lost(e) => return Err(e),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{Dir, app, held_edit as nowhere, screen, typ};
    use notes_core::command::Command;
    use notes_core::workspace::Tab;
    use std::fs;
    use std::path::Path;

    /// A view of today in a base's tab, nothing typed and nothing changed in the vault: the
    /// turn of the loop waits until midnight and no longer, and has the view of the new day
    /// drawn. For a view that reads no clock the loop has nothing to wake for.
    #[test]
    #[cfg_attr(
        not(feature = "timing-tests"),
        ignore = "depends on real time: cargo test --features timing-tests"
    )]
    fn the_loop_wakes_at_midnight_for_a_view_of_today() {
        use notes_core::clock::TEST_NOW;
        let clock = |at: &str| TEST_NOW.with(|n| *n.borrow_mut() = Some(at.parse().unwrap()));
        clock("2026-12-02T23:59:59.85[UTC]");
        let base = "views:\n  - type: table\n    name: Due\n    filters:\n      and:\n        - due <= today()\n    order: [file.name, due]\n  - type: table\n    name: All\n    order: [file.name, due]\n";
        let (_d, mut app) = app(
            "loop-midnight",
            &[("A.md", "---\ndue: 2026-12-03\n---\n"), ("T.base", base)],
            60,
            12,
        );
        app.run(Command::Open {
            rel: "T.base".into(),
            new_tab: false,
        });
        let s = screen(&app);
        assert!(s.contains("0 results") && s.contains("No results"), "{s}");
        (app.dirty, app.wake_at) = (false, None);
        let (tx, rx) = std::sync::mpsc::channel();
        // (a loop that does not wake of itself is woken late, and found out below)
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_secs(3));
            let _ = tx.send(Ev::Wake);
        });
        WAITED.set(Some(|| {
            TEST_NOW
                .with(|n| *n.borrow_mut() = Some("2026-12-03T00:00:00.01[UTC]".parse().unwrap()))
        }));
        let from = Instant::now();
        turn(&mut app, &rx).unwrap();
        let waited = from.elapsed();
        assert!(
            waited >= std::time::Duration::from_millis(140)
                && waited < std::time::Duration::from_secs(2),
            "until midnight: {waited:?}"
        );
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
    #[cfg_attr(
        not(feature = "timing-tests"),
        ignore = "depends on real time: cargo test --features timing-tests"
    )]
    fn the_loop_does_not_wait_for_a_second_that_went_by() {
        use notes_core::clock::TEST_NOW;
        let clock = |at: &str| TEST_NOW.with(|n| *n.borrow_mut() = Some(at.parse().unwrap()));
        clock("2026-12-04T08:00:00.5[UTC]");
        let base = "formulas:\n  ss: 'now().format(\"ss\")'\nviews:\n  - type: table\n    order: [file.name, formula.ss]\n";
        let (_d, mut app) = app("loop-second", &[("A.md", "a\n"), ("T.base", base)], 60, 12);
        app.run(Command::Open {
            rel: "T.base".into(),
            new_tab: false,
        });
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
        assert!(
            from.elapsed() < std::time::Duration::from_millis(200),
            "{:?}",
            from.elapsed()
        );
        assert!(app.dirty && screen(&app).contains("│ 01"));
        TEST_NOW.with(|n| *n.borrow_mut() = None);
    }

    /// A hangup (or a signal to end) saves the edit not saved yet and ends the app; so does
    /// input that ends (`run` ends the app after the loop as after a hangup).
    #[test]
    fn a_hangup_or_the_end_of_input_saves_the_pending_edit() {
        for lost in [false, true] {
            let (d, mut app) = app(
                if lost { "eof" } else { "hup" },
                &[("Welcome.md", "hello")],
                80,
                12,
            );
            typ(&mut app, "eA world");
            assert!(
                app.core
                    .vault
                    .dirty()
                    .contains_key(std::path::Path::new("Welcome.md"))
            );
            let e = if lost {
                Ev::Lost(io::ErrorKind::UnexpectedEof.into())
            } else {
                Ev::Signal(Sig::End)
            };
            let r = take(&mut app, e);
            if lost {
                assert!(r.is_err() && !app.quit);
                app.hangup(); // as `run` does after the loop
            }
            assert!(app.quit);
            assert_eq!(
                fs::read_to_string(d.vault().join("Welcome.md")).unwrap(),
                "hello world"
            );
        }
        // a stop asks the loop to suspend (which saves first: `stopped`)
        let (_d, mut app) = app("tstp", &[("Welcome.md", "hello")], 80, 12);
        take(&mut app, Ev::Signal(Sig::Stop)).unwrap();
        assert!(app.suspend && !app.quit);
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
        let left = app
            .left_unsaved
            .clone()
            .expect("the edit was lost, and nothing said so");
        assert!(
            left.contains("could be saved nowhere")
                && left.contains("“Sub/N.md”")
                && left.contains("lost"),
            "{left}"
        );
        let e = outcome(Ok(()), app.left_unsaved.take()).expect_err("ended as if all were saved");
        assert_eq!(e.to_string(), left);
        // (told once: `run` ends the app once more after the loop, which changes nothing)
        app.hangup();
        assert_eq!(app.left_unsaved, None);

        // the input ended (the loop's error), and the edit could not be saved either: both are said
        let (_d, mut app) = nowhere("eof-nowhere");
        let ran = take(
            &mut app,
            Ev::Lost(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "the terminal is gone",
            )),
        );
        assert!(ran.is_err() && !app.quit && app.left_unsaved.is_none());
        app.hangup(); // as `run` does after the loop
        let e = outcome(ran, app.left_unsaved.take()).expect_err("an error");
        assert_eq!(e.kind(), io::ErrorKind::UnexpectedEof);
        assert!(
            e.to_string().starts_with("the terminal is gone; ")
                && e.to_string().contains("“Sub/N.md”"),
            "{e}"
        );

        // the settings and the tabs cannot be written: the edit is saved, and that is said
        let (d, mut app) = crate::tests::app("hup-settings", &[("Welcome.md", "hello")], 80, 12);
        app.core.store = Some(notes_core::settings::Store::at(d.0.join("data")));
        fs::create_dir_all(d.0.join("data/settings.json.lock")).unwrap();
        typ(&mut app, "eA world");
        take(&mut app, Ev::Signal(Sig::End)).unwrap();
        assert!(app.quit);
        assert_eq!(
            fs::read_to_string(d.vault().join("Welcome.md")).unwrap(),
            "hello world"
        );
        let left = app
            .left_unsaved
            .clone()
            .expect("the settings were not written, and nothing said so");
        assert!(
            left.contains("without saving the settings")
                && left.contains("the lock file of the settings could not be opened")
                && left.contains("the notes are saved"),
            "{left}"
        );
        assert!(outcome(Ok(()), app.left_unsaved.take()).is_err());

        // an edit that could be kept nowhere, and settings that can be written: the tabs and
        // the settings are written all the same (the two are tried each for itself), and
        // only the edit is said to be lost
        let (d, mut app) = nowhere("hup-nowhere-settings");
        let data = d.0.join("data");
        app.core.store = Some(notes_core::settings::Store::at(&data));
        take(&mut app, Ev::Signal(Sig::End)).unwrap();
        let left = app
            .left_unsaved
            .clone()
            .expect("the edit was lost, and nothing said so");
        assert!(
            app.quit
                && left.contains("could be saved nowhere")
                && left.contains("“Sub/N.md”")
                && !left.contains("settings"),
            "{left}"
        );
        let (s, _) = notes_core::settings::Store::at(&data).load();
        assert_eq!(
            s.sessions.get(&d.vault()).map(String::as_str),
            Some("0\nlive\tSub/N.md"),
            "the tabs were not saved because an edit could not be"
        );

        // neither can be saved: both are said, each with its reason
        let (d, mut app) = nowhere("hup-nowhere-both");
        let data = d.0.join("data");
        app.core.store = Some(notes_core::settings::Store::at(&data));
        fs::create_dir_all(data.join("settings.json.lock")).unwrap();
        take(&mut app, Ev::Signal(Sig::End)).unwrap();
        let left = app
            .left_unsaved
            .clone()
            .expect("nothing was saved, and nothing said so");
        assert!(
            left.contains("could be saved nowhere, and they are lost")
                && left.contains("“Sub/N.md”"),
            "{left}"
        );
        assert!(
            left.contains("the settings and the open tabs could not be saved either")
                && left.contains("the lock file of the settings could not be opened")
                && !left.contains("the notes are saved"),
            "{left}"
        );
        assert!(
            outcome(Ok(()), app.left_unsaved.take()).is_err()
                && !data.join("settings.json").exists()
        );

        // all saved: the app ends well; an error of the loop alone is that error
        let (d, mut app) = crate::tests::app("hup-saved", &[("Welcome.md", "hello")], 80, 12);
        app.core.store = Some(notes_core::settings::Store::at(d.0.join("data")));
        typ(&mut app, "eA world");
        take(&mut app, Ev::Signal(Sig::End)).unwrap();
        assert!(app.quit && app.left_unsaved.is_none());
        assert!(outcome(Ok(()), app.left_unsaved.take()).is_ok());
        assert!(d.0.join("data/settings.json").is_file());
        let e = outcome(Err(io::Error::other("the input thread is gone")), None)
            .expect_err("the loop's error");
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
                for (_, _, evs) in self
                    .racing
                    .iter_mut()
                    .filter(|(at, when, _)| (*at, *when) == (n, drawn))
                {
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
    fn play_racing(
        app: &mut App,
        script: Vec<Vec<Ev>>,
        racing: Vec<(usize, bool, Vec<Ev>)>,
    ) -> (io::Result<()>, Vec<String>) {
        let (tx, rx) = mpsc::channel();
        let out = std::rc::Rc::new(std::cell::Cell::new(false));
        let mut term = Played {
            frames: vec![],
            racing,
            tx: tx.clone(),
            out: out.clone(),
        };
        let (mut script, user) = (std::collections::VecDeque::from(script), tx.clone());
        WAITS.set(Some(Box::new(move || {
            if out.replace(false) {
                let next = script.pop_front().unwrap_or_else(|| {
                    vec![Ev::Lost(io::Error::new(
                        io::ErrorKind::UnexpectedEof,
                        "the script is over",
                    ))]
                });
                next.into_iter().for_each(|e| user.send(e).unwrap());
            }
        })));
        app.dirty = true;
        let ran = event_loop(app, &mut term, &rx);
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
        s.contains("Quitting now loses the changes to “Sub/N.md”.")
            && s.contains("y Quit anyway")
            && s.contains("Esc Stay")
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
            assert!(
                ran.is_ok() && app.quit && asks(&frames[0]),
                "{ran:?} {frames:#?}"
            );
        }
    }

    /// The other program of the test below (`test_hooks::Peer`); as a test of its own it
    /// does nothing.
    #[test]
    fn another_program_holds_the_settings() {
        notes_core::test_hooks::settings_peer();
    }

    /// The loop itself while another program holds the lock of the settings (a real lock,
    /// in another process): `q`, an Esc and more keys, all waiting in the queue, are taken
    /// in one turn that waits for the lock for a moment only. The quit was held back and
    /// given up by the Esc, and the keys after it were typed. A `q` once the other program
    /// has saved and let go ends the loop, nothing of either lost.
    /// A signal to end meanwhile waits for the lock, and saves.
    #[test]
    #[cfg_attr(
        not(feature = "timing-tests"),
        ignore = "depends on real time: cargo test --features timing-tests"
    )]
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
                let code = if c == '\x1b' {
                    KeyCode::Esc
                } else {
                    KeyCode::Char(c)
                };
                tx.send(Ev::Term(Event::Key(key(
                    code,
                    if c.is_uppercase() {
                        KeyModifiers::SHIFT
                    } else {
                        KeyModifiers::NONE
                    },
                ))))
                .unwrap();
            }
        };
        let peer = Peer::hold(&data, PEER);
        // (Esc: out of the editor, where q is typed; then the q, the Esc that gives the
        // quit up, and an edit)
        keys("\x1bq\x1beA world");
        let from = Instant::now();
        turn(&mut app, &rx).unwrap();
        assert!(
            from.elapsed() < LOCK_WAIT / 5,
            "the turn waited for the lock: {:?}",
            from.elapsed()
        );
        assert!(!app.quit && app.quit_ask.is_none());
        assert_eq!(
            app.core.vault.note(Path::new("Welcome.md")).unwrap().text,
            "hello world",
            "the keys after the Esc were not taken"
        );
        // q: held back for the settings, and asked about
        keys("\x1b\x1bq");
        turn(&mut app, &rx).unwrap();
        assert!(
            !app.quit
                && app
                    .quit_ask
                    .as_ref()
                    .is_some_and(|l| l.edits.is_empty() && l.settings)
                && screen(&app).contains("Not quit"),
            "{}",
            screen(&app)
        );
        // the other program saves and lets go: q tries again, and the loop ends
        peer.release(r#"{"smart_dashes": true}"#);
        keys("q");
        turn(&mut app, &rx).unwrap();
        assert!(app.quit);
        assert_eq!(
            fs::read_to_string(d.vault().join("Welcome.md")).unwrap(),
            "hello world"
        );
        let (s, _) = Store::at(&data).load();
        assert!(
            s.smart_quotes
                && s.smart_dashes
                && s.sessions
                    .get(&d.vault())
                    .is_some_and(|t| t.contains("Welcome.md")),
            "{s:?}"
        );

        // a signal to end while the lock is held: the app waits for it (there is no later
        // try), and ends as one that saved all
        let mut app = crate::tests::reopen(&d, 80, 12);
        app.core.store = Some(Store::at(&data));
        app.run(Command::SetPref(Pref::SmartQuotes(false)));
        app.run(Command::SetPref(Pref::TextReplace(true)));
        assert!(app.msg.is_none());
        let peer = Peer::hold(&data, PEER);
        app.run(Command::SetPref(Pref::SmartQuotes(true)));
        assert!(app.core.settings_error().is_some());
        let held_for = std::time::Duration::from_millis(300);
        let letting_go = std::thread::spawn(move || {
            std::thread::sleep(held_for);
            peer.release("");
        });
        let from = Instant::now();
        take(&mut app, Ev::Signal(Sig::End)).unwrap();
        assert!(
            from.elapsed() >= held_for && app.quit && app.left_unsaved.is_none(),
            "{:?} {:?}",
            from.elapsed(),
            app.left_unsaved
        );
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
        assert!(
            took >= crate::app::END_LOCK_WAIT,
            "ended without waiting for the other program's save: {took:?}"
        );
        assert!(
            took < CONSOLE_WAIT - std::time::Duration::from_secs(1),
            "no time is left to give the terminal back: {took:?}"
        );
        assert!(app.quit && peer.holds());
        assert_eq!(
            fs::read_to_string(d.vault().join("Welcome.md")).unwrap(),
            "hello world!"
        );
        assert_eq!(
            fs::read(data.join("settings.json")).unwrap(),
            before,
            "written without the lock"
        );
        let left = app
            .left_unsaved
            .clone()
            .expect("the settings were not saved, and nothing said so");
        assert!(
            left.contains("without saving the settings")
                && left.contains(notes_core::settings::BUSY)
                && left.contains("the notes are saved"),
            "{left}"
        );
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
            assert_eq!(
                ends_now(&st, Sig::End),
                (!running).then_some(taken),
                "{taken} {running}"
            );
            assert_eq!(ends_now(&st, Sig::Stop), None);
        }
    }

    /// The names in the folder `dir`, sorted.
    fn names(dir: &Path) -> Vec<String> {
        let mut v: Vec<String> = fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        v.sort();
        v
    }

    /// The notes the tabs show.
    fn tabs(app: &App) -> Vec<String> {
        app.core
            .ws
            .tabs
            .iter()
            .filter_map(|t| {
                if let Tab::Note(p) = &t.tab {
                    Some(p.display().to_string())
                } else {
                    None
                }
            })
            .collect()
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
        fs::write(
            data.join("app.ron"),
            format!(
                "{{\"vault\": {:?}, \"dark\": \"true\"}}",
                v.display().to_string()
            ),
        )
        .unwrap();
        let untouched = || names(&v).is_empty() && names(&data) == ["app.ron"];
        for vault in [None, Some(v.clone())] {
            let e = begin::<()>(vault, || {}, || Err(io::Error::other("no size")))
                .err()
                .expect("no terminal");
            assert_eq!(e.to_string(), "no size");
            assert!(untouched(), "{:?} {:?}", names(&v), names(&data));
        }
        // with a terminal: taken first, then the settings and the vault open last
        let given_back = std::cell::Cell::new(false);
        let (term, mut app, warning) = begin(
            None,
            || {},
            || {
                assert!(
                    untouched(),
                    "something was read or opened before the terminal was taken"
                );
                Ok((Flag(&given_back), (100, 30)))
            },
        )
        .unwrap();
        assert_eq!(
            (app.size, warning, app.core.vault.root.as_deref()),
            ((100, 30), None, Some(v.as_path()))
        );
        assert!(
            names(&v) == ["Welcome.md"]
                && names(&data).contains(&"settings.json".to_string())
                && !given_back.get()
        );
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
        assert!(
            w.contains("settings.json could not be read") && w.contains("settings.json.damaged"),
            "{w}"
        );
        assert!(
            app.msg.as_ref().is_some_and(|m| m.error && m.text == w),
            "{:?}",
            app.msg
        );
        assert!(
            screen(&app).contains("settings.json could not be read"),
            "{}",
            screen(&app)
        );
        app.hangup();
        // a vault that cannot be opened: the terminal is given back, then the error
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(d.vault(), fs::Permissions::from_mode(0o000)).unwrap();
            if fs::read_dir(d.vault()).is_err() {
                let given_back = std::cell::Cell::new(false);
                let e = begin(Some(d.vault()), || {}, || Ok((Flag(&given_back), (80, 24))))
                    .err()
                    .expect("not opened");
                assert!(
                    given_back.get() && e.to_string().contains("could not be opened as a vault"),
                    "{e}"
                );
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
            app.run(Command::Open {
                rel: format!("{n}.md").into(),
                new_tab: true,
            });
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
        assert_eq!(
            (app.core.vault.root.as_deref(), tabs(&app)),
            (
                Some(b.as_path()),
                vec!["Welcome.md".to_string(), "Beta.md".to_string()]
            )
        );
        app.hangup();
        // (an empty folder gets a note when it is opened as a vault: none is put there)
        for n in names(&b) {
            fs::remove_file(b.join(n)).unwrap();
        }
        let mut app = start(Some(a.clone()), || {}).unwrap();
        assert_eq!(
            (app.core.vault.root.as_deref(), tabs(&app)),
            (
                Some(a.as_path()),
                vec!["Welcome.md".to_string(), "Alpha.md".to_string()]
            )
        );
        assert!(
            names(&b).is_empty(),
            "the vault open last was opened: {:?}",
            names(&b)
        );
        assert!(app.msg.is_none(), "{:?}", app.msg);
        app.hangup();
        // the one named is the one open last from then on
        let app = start(None, || {}).unwrap();
        assert_eq!(
            (app.core.vault.root.as_deref(), tabs(&app)),
            (
                Some(a.as_path()),
                vec!["Welcome.md".to_string(), "Alpha.md".to_string()]
            )
        );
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
        let e = start(Some(d.0.join("Nowhere")), || {})
            .err()
            .expect("no folder");
        assert!(
            e.kind() == io::ErrorKind::NotFound && e.to_string().contains("is no folder"),
            "{e}"
        );
        let e = start(Some(a.join("Welcome.md")), || {})
            .err()
            .expect("a file");
        assert!(e.to_string().contains("is no folder"), "{e}");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let shut = |dir: &Path, mode| {
                fs::set_permissions(dir, fs::Permissions::from_mode(mode)).unwrap()
            };
            shut(&a, 0o000);
            // (not for a user who may read every folder)
            if fs::read_dir(&a).is_err() {
                let e = start(Some(a.clone()), || {})
                    .err()
                    .expect("a folder that may not be read");
                assert!(
                    e.to_string().contains("could not be opened as a vault"),
                    "{e}"
                );
                shut(&a, 0o755);
                assert!(
                    names(&b).is_empty(),
                    "the vault open last was opened instead"
                );
                // the last one (B) may not be read: the app starts, without a vault
                shut(&b, 0o000);
                let app = start(None, || {}).unwrap();
                shut(&b, 0o755);
                assert!(app.core.vault.root.is_none());
                assert!(
                    app.msg.as_ref().is_some_and(
                        |m| m.error && m.text.contains("could not be opened as a vault")
                    ),
                    "{:?}",
                    app.msg
                );
            }
            shut(&a, 0o755);
        }
        assert!(names(&b).is_empty());
        assert_eq!(
            fs::read(&settings).unwrap(),
            before,
            "a start that failed changed the settings"
        );
    }

    /// Ctrl-z with an edit that can be saved: it is on disk before the program stops, no
    /// copy is made, and what another program wrote meanwhile is shown when it goes on.
    #[cfg(unix)]
    #[test]
    fn a_stop_saves_first_and_the_vault_is_read_when_the_program_goes_on() {
        let (d, mut app) = app(
            "stop-saved",
            &[("Welcome.md", "hello"), ("Other.md", "other")],
            80,
            12,
        );
        typ(&mut app, "eA world<Esc><C-z>");
        let v = d.vault();
        assert!(stop(&mut app, |app| {
            assert_eq!(
                fs::read_to_string(v.join("Welcome.md")).unwrap(),
                "hello world",
                "saved before the stop"
            );
            assert!(app.core.vault.dirty().is_empty() && app.core.vault.spares().is_empty());
            assert_eq!(names(&v), ["Other.md", "Welcome.md"]);
            fs::write(v.join("Other.md"), "changed meanwhile").unwrap();
            fs::write(v.join("Welcome.md"), "hello there").unwrap();
        }));
        assert!(
            !app.quit && app.msg.as_ref().is_none_or(|m| !m.error),
            "{:?}",
            app.msg
        );
        assert_eq!(
            app.core.vault.note(Path::new("Other.md")).unwrap().text,
            "changed meanwhile"
        );
        // the note in the editor too: what is typed next is typed into what is on disk
        assert!(app.core.vault.conflicts().is_empty() && app.core.vault.dirty().is_empty());
        typ(&mut app, "A!<Esc><C-s>");
        assert_eq!(
            fs::read_to_string(v.join("Welcome.md")).unwrap(),
            "hello there!"
        );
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
            let (d, mut app) = app(
                &format!("stop-conflict-{answer}"),
                &[("Welcome.md", "hello")],
                80,
                16,
            );
            let v = d.vault();
            typ(&mut app, "eA world<Esc><C-z>");
            fs::write(v.join("Welcome.md"), "theirs").unwrap();
            let draft = v.join("Welcome (unsaved draft).md");
            for round in 0..3 {
                assert!(stop(&mut app, |app| {
                    // as it stands if the program is never continued
                    assert_eq!(
                        fs::read_to_string(v.join("Welcome.md")).unwrap(),
                        "theirs",
                        "{round}"
                    );
                    assert_eq!(
                        fs::read_to_string(&draft).unwrap(),
                        "hello world",
                        "{round}"
                    );
                    assert_eq!(
                        names(&v),
                        ["Welcome (unsaved draft).md", "Welcome.md"],
                        "one copy of one text ({round})"
                    );
                    assert_eq!(app.core.vault.conflicts(), [Path::new("Welcome.md")]);
                    assert!(
                        matches!(app.core.vault.spares(), [s] if s.draft && s.at == draft && s.vault == v),
                        "{:?}",
                        app.core.vault.spares()
                    );
                }));
                assert_eq!(
                    names(&v),
                    ["Welcome (unsaved draft).md", "Welcome.md"],
                    "the draft stays ({round})"
                );
                assert_eq!(
                    app.core.vault.conflicts(),
                    [Path::new("Welcome.md")],
                    "{round}"
                );
                assert!(
                    app.core.vault.dirty().contains_key(Path::new("Welcome.md")),
                    "{round}"
                );
                assert_eq!(
                    app.core.vault.note(Path::new("Welcome.md")).unwrap().text,
                    "hello world",
                    "{round}"
                );
                // the draft is a note of the vault like any other, read when the program went on
                assert_eq!(
                    app.core
                        .vault
                        .note(Path::new("Welcome (unsaved draft).md"))
                        .map(|n| n.text.as_str()),
                    Some("hello world"),
                    "{round}"
                );
                assert_eq!(
                    fs::read_to_string(v.join("Welcome.md")).unwrap(),
                    "theirs",
                    "{round}"
                );
                let s = screen(&app);
                assert!(
                    s.contains("File changed on disk") && s.contains("● held"),
                    "{s}"
                );
                // (the dialog takes no Ctrl-z; a signal stops the program all the same)
                take(&mut app, Ev::Signal(Sig::Stop)).unwrap();
            }
            app.suspend = false;
            typ(&mut app, answer);
            let want = if answer == "o" {
                "hello world"
            } else {
                "theirs"
            };
            assert!(
                app.core.vault.conflicts().is_empty() && app.core.vault.dirty().is_empty(),
                "{answer}"
            );
            assert_eq!(
                app.core.vault.note(Path::new("Welcome.md")).unwrap().text,
                want
            );
            assert_eq!(fs::read_to_string(v.join("Welcome.md")).unwrap(), want);
            assert_eq!(
                fs::read_to_string(&draft).unwrap(),
                "hello world",
                "the draft is the user's to remove"
            );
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
        let (draft, second) = (
            v.join("Welcome (unsaved draft).md"),
            v.join("Welcome (unsaved draft) 1.md"),
        );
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
        assert_eq!(
            fs::read_to_string(&draft).unwrap(),
            "their own notes",
            "the file of another program was removed or changed"
        );
        take(&mut app, Ev::Signal(Sig::Stop)).unwrap();
        assert!(stop(&mut app, |app| {
            assert_eq!(
                (
                    fs::read_to_string(&draft).unwrap().as_str(),
                    fs::read_to_string(&second).unwrap().as_str()
                ),
                ("their own notes", "hello world")
            );
            assert!(
                matches!(app.core.vault.spares(), [s] if s.at == second),
                "{:?}",
                app.core.vault.spares()
            );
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
                assert!(
                    fs::symlink_metadata(&second)
                        .unwrap()
                        .file_type()
                        .is_symlink()
                );
                assert_eq!(
                    fs::read_to_string(d.0.join("outside.md")).unwrap(),
                    "hello world"
                );
                let third = v.join("Welcome (unsaved draft) 2.md");
                assert_eq!(
                    fs::read_to_string(&third).unwrap(),
                    "hello world",
                    "a link does not keep the edit"
                );
                assert!(
                    matches!(app.core.vault.spares(), [s] if s.at == third),
                    "{:?}",
                    app.core.vault.spares()
                );
            }
            #[cfg(not(unix))]
            assert!(
                matches!(app.core.vault.spares(), [s] if s.at == second),
                "{:?}",
                app.core.vault.spares()
            );
        }));
        assert_eq!(fs::read_to_string(&draft).unwrap(), "their own notes");
        assert_eq!(app.core.vault.conflicts(), [Path::new("Welcome.md")]);
        assert_eq!(
            app.core.vault.note(Path::new("Welcome.md")).unwrap().text,
            "hello world"
        );
    }

    /// A copy stands for an edit of the vault it was made in only: the same path with the
    /// same text in a vault inside that one, or around it, gets a copy of its own.
    #[cfg(unix)]
    #[test]
    fn a_copy_of_another_vault_does_not_stand_for_an_edit_here() {
        let (d, mut app) = app(
            "stop-nested",
            &[("Welcome.md", "hello"), ("Sub/Welcome.md", "hello")],
            80,
            16,
        );
        let (v, sub) = (d.vault(), d.vault().join("Sub"));
        let conflict = |app: &mut App, dir: &Path| {
            typ(app, "eA world<Esc><C-z>");
            fs::write(dir.join("Welcome.md"), "theirs").unwrap();
            assert!(stop(app, |_| {}));
            app.core.vault.conflicts().to_vec()
        };
        assert_eq!(conflict(&mut app, &v), [Path::new("Welcome.md")]);
        let outer = app.core.vault.spares().to_vec();
        assert!(
            matches!(outer.as_slice(), [s] if s.vault == v && s.at == v.join("Welcome (unsaved draft).md") && s.holds()),
            "{outer:?}"
        );
        // the vault inside: its own "Welcome.md", the same text pending
        typ(&mut app, "r");
        app.run(Command::SwitchVault(sub.clone()));
        *app.core.vault.watch_mut() = None;
        assert_eq!(app.core.vault.root.as_deref(), Some(sub.as_path()));
        *app.core.vault.spares_mut() = outer.clone();
        assert_eq!(conflict(&mut app, &sub), [Path::new("Welcome.md")]);
        assert!(
            matches!(app.core.vault.spares(), [s] if s.vault == sub && s.at == sub.join("Welcome (unsaved draft).md")),
            "{:?}",
            app.core.vault.spares()
        );
        assert_eq!(
            fs::read_to_string(sub.join("Welcome (unsaved draft).md")).unwrap(),
            "hello world"
        );
        // and the vault around it again, with the copy of the one inside at hand
        let inner = app.core.vault.spares().to_vec();
        typ(&mut app, "r");
        fs::write(v.join("Welcome.md"), "hello").unwrap();
        fs::remove_file(v.join("Welcome (unsaved draft).md")).unwrap();
        app.run(Command::SwitchVault(v.clone()));
        *app.core.vault.watch_mut() = None;
        app.run(Command::Open {
            rel: "Welcome.md".into(),
            new_tab: false,
        });
        *app.core.vault.spares_mut() = inner;
        assert_eq!(conflict(&mut app, &v), [Path::new("Welcome.md")]);
        assert!(
            matches!(app.core.vault.spares(), [s] if s.vault == v && s.at == v.join("Welcome (unsaved draft).md")),
            "{:?}",
            app.core.vault.spares()
        );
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
            let moved = dir.with_file_name(format!(
                "{} (moved aside)",
                dir.file_name().unwrap().to_string_lossy()
            ));
            fs::rename(dir, &moved).unwrap();
            fs::write(dir, "a file where the folder was").unwrap();
            assert!(
                fs::write(dir.join("probe"), "").is_err(),
                "a file stands where the folder was"
            );
            Blocked {
                dir: dir.to_path_buf(),
                moved,
            }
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
        app.run(Command::Open {
            rel: "Sub/Welcome.md".into(),
            new_tab: false,
        });
        // the folder of the snapshots cannot be made: a file stands where it would be
        fs::create_dir_all(d.0.join("data")).unwrap();
        fs::write(d.0.join("data").join("recovery"), "").unwrap();
        typ(&mut app, "eA world<Esc>");
        let blocked = Blocked::new(&sub);
        typ(&mut app, "<C-z>");
        assert!(!stop(&mut app, |_| panic!(
            "stopped with an edit kept nowhere"
        )));
        assert!(!app.suspend && !app.quit);
        let m = app.msg.clone().expect("why");
        assert!(
            m.error
                && m.text
                    .starts_with("Not stopped: an edit could be kept nowhere.")
                && m.text
                    .contains("“Sub/Welcome.md” could not be saved anywhere"),
            "{m:?}"
        );
        assert!(
            screen(&app).contains("Not stopped: an edit could be kept nowhere."),
            "{}",
            screen(&app)
        );
        assert!(
            app.core
                .vault
                .dirty()
                .contains_key(Path::new("Sub/Welcome.md"))
                && app.core.vault.spares().is_empty()
        );
        assert_eq!(
            app.core
                .vault
                .note(Path::new("Sub/Welcome.md"))
                .unwrap()
                .text,
            "hello world"
        );
        // nothing written anywhere: the note as it was, in its folder moved aside
        assert_eq!(names(&v), ["Sub", "Sub (moved aside)"]);
        assert_eq!(names(&blocked.moved), ["Welcome.md"]);
        assert_eq!(
            fs::read_to_string(blocked.moved.join("Welcome.md")).unwrap(),
            "hello"
        );
        assert_eq!(
            fs::read_to_string(&sub).unwrap(),
            "a file where the folder was"
        );
        // a signal is refused as the key is
        take(&mut app, Ev::Signal(Sig::Stop)).unwrap();
        assert!(!stop(&mut app, |_| panic!(
            "stopped with an edit kept nowhere"
        )));
        assert_eq!(
            fs::read_to_string(blocked.moved.join("Welcome.md")).unwrap(),
            "hello"
        );
        drop(blocked);
        typ(&mut app, "A!<Esc><C-z>");
        assert!(stop(&mut app, |_| assert_eq!(
            fs::read_to_string(sub.join("Welcome.md")).unwrap(),
            "hello world!"
        )));
        assert!(app.core.vault.dirty().is_empty() && app.core.vault.spares().is_empty());
        assert_eq!(
            (names(&v), names(&sub)),
            (vec!["Sub".to_string()], vec!["Welcome.md".to_string()])
        );
    }

    /// A stop with an edit whose save fails and that takes no draft next to its file: it is
    /// kept with the snapshots, once for the same text, and stays pending here; the save
    /// goes through when it can.
    #[cfg(unix)]
    #[test]
    fn a_stop_with_a_failed_save_keeps_the_edit_with_the_snapshots() {
        let (d, mut app) = app("stop-snapshot", &[("Sub/Welcome.md", "hello")], 80, 12);
        let (v, sub) = (d.vault(), d.vault().join("Sub"));
        app.run(Command::Open {
            rel: "Sub/Welcome.md".into(),
            new_tab: false,
        });
        typ(&mut app, "eA world<Esc>");
        let blocked = Blocked::new(&sub);
        let mut kept = vec![];
        for round in 0..2 {
            typ(&mut app, "<C-z>");
            assert!(stop(&mut app, |app| {
                let [s] = app.core.vault.spares() else {
                    panic!("{:?}", app.core.vault.spares())
                };
                assert!(
                    !s.draft
                        && s.at.starts_with(d.0.join("data").join("recovery"))
                        && fs::read_to_string(&s.at).unwrap() == "hello world",
                    "{s:?}"
                );
                kept.push(s.at.clone());
            }));
            assert!(
                app.core
                    .vault
                    .dirty()
                    .contains_key(Path::new("Sub/Welcome.md")),
                "{round}"
            );
            assert_eq!(
                app.core
                    .vault
                    .note(Path::new("Sub/Welcome.md"))
                    .unwrap()
                    .text,
                "hello world"
            );
            assert_eq!(names(&v), ["Sub", "Sub (moved aside)"], "{round}");
            assert_eq!(names(&blocked.moved), ["Welcome.md"], "{round}");
            assert_eq!(
                fs::read_to_string(blocked.moved.join("Welcome.md")).unwrap(),
                "hello",
                "{round}"
            );
        }
        assert_eq!(kept[0], kept[1], "one copy of one text");
        assert_eq!(names(kept[0].parent().unwrap()).len(), 1);
        drop(blocked);
        typ(&mut app, "<C-s>");
        assert!(app.core.vault.dirty().is_empty());
        assert_eq!(
            fs::read_to_string(sub.join("Welcome.md")).unwrap(),
            "hello world"
        );
        assert_eq!(
            (names(&v), names(&sub)),
            (vec!["Sub".to_string()], vec!["Welcome.md".to_string()])
        );
    }

    /// The wakes of the loops of the tests that turn one (`Core::wake`: the threads of the
    /// agent, of the web's helper call it), each loop's its own: a test counts the turns of
    /// its loop, and another test's wakes are not among them. (`Core::wake` is a function
    /// without data: one for each place in `LOOPS`.)
    const LOOPS: usize = 8;
    static LOOP_WAKES: Mutex<[Option<Sender<Ev>>; LOOPS]> = Mutex::new([const { None }; LOOPS]);

    fn loop_wake<const N: usize>() {
        if let Some(tx) = &LOOP_WAKES.lock().unwrap_or_else(|e| e.into_inner())[N] {
            let _ = tx.send(Ev::Wake);
        }
    }

    /// The queue of a loop of `app`'s, which `Core::wake` wakes, and nothing else does.
    fn loop_queue(app: &mut App) -> (Sender<Ev>, Receiver<Ev>) {
        const WAKES: [fn(); LOOPS] = [
            loop_wake::<0>,
            loop_wake::<1>,
            loop_wake::<2>,
            loop_wake::<3>,
            loop_wake::<4>,
            loop_wake::<5>,
            loop_wake::<6>,
            loop_wake::<7>,
        ];
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let (tx, rx) = mpsc::channel();
        let at = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        assert!(
            at < LOOPS,
            "more loops of tests than places for their wakes ({LOOPS})"
        );
        LOOP_WAKES.lock().unwrap_or_else(|e| e.into_inner())[at] = Some(tx.clone());
        app.core.wake = WAKES[at];
        (tx, rx)
    }

    /// The page at `url`, asked of the host of Linux with the helper at `helper` (the driver
    /// as the settings say) and the loop turned until it is there, nothing typed: with how
    /// long that took, and how many turns.
    #[cfg(target_os = "linux")]
    fn in_the_loop(
        app: &mut App,
        helper: PathBuf,
        url: &str,
    ) -> (
        Result<notes_core::web::Page, String>,
        std::time::Duration,
        usize,
    ) {
        let (tx, rx) = loop_queue(app);
        notes_web::ladybird::setup_with(&mut app.core, helper);
        // (a loop that is never woken is ended late, and found out by the caller)
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_secs(25));
            let _ = tx.send(Ev::Wake);
        });
        let ticket = app
            .core
            .web
            .as_mut()
            .expect("the host")
            .ask(notes_core::web::Request::page(url));
        app.tick(Instant::now());
        let (from, mut turns) = (Instant::now(), 0);
        loop {
            turn(app, &rx).unwrap();
            turns += 1;
            if let Some(page) = app.core.web.as_mut().unwrap().take(ticket) {
                return (page, from.elapsed(), turns);
            }
        }
    }

    /// A page through the real Ladybird in the terminal's loop: `notes-vault-web` built
    /// (`cargo build -p notes-web-runner`), Ladybird found as the app finds it, the network.
    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "needs Ladybird, the network and notes-vault-web built"]
    fn a_page_through_ladybird_in_the_loop() {
        let (_d, mut app) = app("loop-ladybird", &[("A.md", "a\n")], 80, 24);
        // (the tests are built below the programs, some folders down)
        let helper = std::env::current_exe()
            .unwrap()
            .ancestors()
            .map(|dir| dir.join("notes-vault-web"))
            .find(|p| p.is_file())
            .expect("notes-vault-web built");
        let (page, took, turns) = in_the_loop(&mut app, helper, "https://example.com/");
        let page = page.unwrap();
        eprintln!(
            "example.com in the loop: {took:?}, {turns} turns: {:?}",
            page.title
        );
        assert_eq!(page.title, "Example Domain");
        assert!(took < std::time::Duration::from_secs(20), "{took:?}");
    }

    /// A request of the web runs to its end in the loop, nothing typed: the helper's lines
    /// wake it (`Core::wake`), and the time the host waits for (a page settling) is a
    /// deadline of the loop; ended, the loop has nothing to wake for. The helper is a fake
    /// one (a shell script that answers as `notes-vault-web` does, a page loading 300 ms),
    /// started by the host of Linux as the app starts it.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_request_of_the_web_runs_to_its_end_in_the_loop() {
        use std::os::unix::fs::PermissionsExt;
        use std::time::Duration;
        let (d, mut app) = app("loop-web", &[("A.md", "a\n")], 80, 24);
        let program = |name: &str, script: &str| {
            let path = d.0.join(name);
            fs::write(&path, format!("#!/bin/sh\n{script}\n")).unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
            path
        };
        let log = d.0.join("helper.log");
        let helper = program(
            "notes-vault-web",
            &format!(
                r#"while IFS= read -r line; do
  case "$line" in
    *'"load"'*) sleep 0.3; echo '{{"loaded":{{"url":"https://example.org/x"}}}}' ;;
    *'"eval"'*) echo '{{"value":{{"json":"{{\"title\":\"T\",\"url\":\"https://example.org/x\",\"markdown\":\"Hi.\"}}"}}}}' ;;
  esac
done
echo ended >> '{}'"#,
                log.display()
            ),
        );
        let driver = program("ladybird-driver", "");
        app.core.stored.web_ladybird = driver.display().to_string();
        let (page, took, turns) = in_the_loop(&mut app, helper, "https://example.org/x");
        assert_eq!(page.unwrap().markdown, "Hi.");
        // (300 ms loading, 800 ms settling, and no more: a turn for each thing that came)
        assert!(
            took >= notes_web::SETTLING && took < Duration::from_secs(5),
            "{took:?}"
        );
        assert!(turns <= 10, "{turns} turns");
        // nothing runs: what is left is a limit asked for while it ran (the script's), and
        // the turn at it asks for no other; the helper ended
        let now = Instant::now();
        app.tick(now);
        let left = app.wake_at.map(|t| t.saturating_duration_since(now));
        assert!(
            left.is_none_or(|left| left <= notes_web::EXTRACTING),
            "{left:?}"
        );
        if let Some(at) = app.wake_at {
            app.tick(at);
            assert!(app.wake_at.is_none(), "{:?}", app.wake_at);
        }
        let ended = Instant::now();
        while !fs::read_to_string(&log)
            .unwrap_or_default()
            .contains("ended")
        {
            assert!(ended.elapsed() < Duration::from_secs(5), "the helper ended");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// The frames the loop draws (as `event_loop` does: one where something changed) from
    /// what wakes it alone, nothing typed, until one holds `text` — within 10 s.
    fn frames_until(app: &mut App, rx: &Receiver<Ev>, text: &str) -> Vec<String> {
        let (from, mut frames) = (Instant::now(), vec![]);
        loop {
            if app.dirty {
                app.dirty = false;
                frames.push(screen(app));
                if frames.last().is_some_and(|f| f.contains(text)) {
                    return frames;
                }
            }
            assert!(
                from.elapsed() < std::time::Duration::from_secs(10),
                "no frame shows {text:?}; the last one:\n{}",
                frames.last().map_or("(none)", String::as_str)
            );
            turn(app, rx).unwrap();
        }
    }

    /// What the agent comes to on its own is drawn without a key: the model's answer, its
    /// question before it opens a page of the web, and — once that is answered — the page's
    /// tool line and the answer after it. (The model is a stub on this machine, the web a
    /// stub host.)
    #[test]
    fn what_the_agent_comes_to_is_drawn_without_a_key() {
        use notes_agent::stub::{Reply, Stub, Web, openai};
        let (_d, mut app) = app("loop-agent", &[("A.md", "a\n")], 90, 30);
        let (tx, rx) = loop_queue(&mut app);
        // (wakes for nothing as well: they draw nothing)
        std::thread::spawn(move || {
            for _ in 0..100 {
                std::thread::sleep(std::time::Duration::from_millis(100));
                if tx.send(Ev::Wake).is_err() {
                    break;
                }
            }
        });
        let url = "https://example.org/page";
        app.core.web = Some(Box::new(Web::new(vec![Web::page(
            url,
            "A page",
            "Its text.",
        )])));
        app.run(Command::AgentWeb(Some(true)));
        let stub = Stub::start(vec![
            Reply::stream(
                openai::open() + &openai::text("Hello back.") + &openai::close("stop", 40, 6),
            ),
            Reply::stream(
                openai::open()
                    + &openai::call(0, "call_1", "web_fetch", &serde_json::json!({ "url": url }))
                    + &openai::close("tool_calls", 50, 5),
            ),
            Reply::stream(
                openai::open() + &openai::text("Read it.") + &openai::close("stop", 40, 6),
            ),
        ]);
        notes_agent::agent_mut(&mut app.core).unwrap().configure(
            notes_agent::Endpoint {
                base_url: format!("{}/v1", stub.url),
                model: "stub-model".into(),
                ..notes_agent::Endpoint::default()
            },
            "sk-test".into(),
        );
        app.run(Command::Show {
            tab: Tab::Agent,
            new_tab: false,
        });
        typ(&mut app, "iHello<Enter>");
        frames_until(&mut app, &rx, "Hello back.");
        typ(&mut app, "iRead the page<Enter>");
        frames_until(&mut app, &rx, "Open the web page");
        typ(&mut app, "y<Down><Down><Enter>");
        let frames = frames_until(&mut app, &rx, "Read it.");
        assert!(
            frames.last().unwrap().contains("▸ web_fetch"),
            "{}",
            frames.last().unwrap()
        );
    }
}
