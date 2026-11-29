//! The terminal and the loop around the app: raw mode and the alternate screen (given back on
//! leaving, on an error and on a panic), one thread that reads input, and a loop that sleeps
//! until input comes, the watcher wakes it, or the core's next deadline is due.
//!
//! An edit is not lost with the connection: a hangup or a signal to end (SIGHUP, SIGTERM,
//! SIGINT, SIGQUIT on Unix; the console closed, a logoff or a shutdown on Windows) comes into
//! the same loop, which saves all (`App::hangup`) and ends; so does input that ends. Ctrl-z
//! (or SIGTSTP) saves, gives the terminal back and stops the program; `fg` takes it up again.
use crate::app::App;
use crate::draw;
use crate::theme::Theme;
use crossterm::event::{self, DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture, Event};
use crossterm::execute;
use crossterm::terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode};
use notes_core::app::Core;
use notes_core::command::Command;
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use std::io::{self, Stdout, Write};
use std::path::PathBuf;
use std::sync::Mutex;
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

fn wake() {
    if let Some(tx) = &*WAKE.lock().unwrap_or_else(|e| e.into_inner()) {
        let _ = tx.send(Ev::Wake);
    }
}

/// The terminal as the app draws on it; given back as it was when dropped.
struct Term(Terminal<CrosstermBackend<Stdout>>);

impl Term {
    fn enter() -> io::Result<Term> {
        let hook = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            restore();
            hook(info);
        }));
        let made = (|| {
            take_terminal()?;
            Terminal::new(CrosstermBackend::new(io::stdout()))
        })();
        made.map(Term).inspect_err(|_| restore())
    }

    /// Give the terminal back and stop the program until the shell continues it (`fg`),
    /// all saved first: a stopped program may never be continued. Then the terminal is the
    /// app's again, drawn anew.
    fn suspend(&mut self, app: &mut App) -> io::Result<()> {
        app.save_all();
        restore();
        #[cfg(unix)]
        signal_hook::low_level::emulate_default_handler(signal_hook::consts::SIGTSTP)?;
        take_terminal()?;
        // (it may have been resized meanwhile, unseen)
        let size = self.wipe()?;
        app.resize(size.width, size.height);
        Ok(())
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

/// Raw mode, the alternate screen, the mouse, pastes told as pastes.
fn take_terminal() -> io::Result<()> {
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
    let _ = disable_raw_mode();
    let _ = execute!(io::stdout(), DisableBracketedPaste, DisableMouseCapture, LeaveAlternateScreen, crossterm::cursor::Show);
}

/// Signals into the loop (Unix): from a thread of their own that waits for them (signal-hook's
/// self-pipe; nothing polls). Their default actions are off from here on: a hangup no longer
/// ends the program before it has saved.
#[cfg(unix)]
fn signals(tx: Sender<Ev>) -> io::Result<()> {
    use signal_hook::consts::{SIGHUP, SIGINT, SIGQUIT, SIGTERM, SIGTSTP};
    let mut s = signal_hook::iterator::Signals::new([SIGHUP, SIGTERM, SIGINT, SIGQUIT, SIGTSTP])?;
    std::thread::spawn(move || {
        for sig in s.forever() {
            if tx.send(Ev::Signal(if sig == SIGTSTP { Sig::Stop } else { Sig::End })).is_err() {
                break;
            }
        }
    });
    Ok(())
}

/// The events of the console into the loop (Windows): Ctrl-c or Ctrl-Break where they are
/// signals, the console window closed, a logoff, a shutdown. The system ends the program once
/// the handler returns (a close: after five seconds at most), so it waits until the loop has
/// saved (`ended`).
#[cfg(windows)]
fn signals(tx: Sender<Ev>) -> io::Result<()> {
    use windows_sys::Win32::System::Console::SetConsoleCtrlHandler;
    unsafe extern "system" fn on_event(_kind: u32) -> windows_sys::Win32::Foundation::BOOL {
        if let Some(tx) = &*CONSOLE.lock().unwrap_or_else(|e| e.into_inner()) {
            let _ = tx.send(Ev::Signal(Sig::End));
        }
        let (lock, cv) = &ENDED;
        let done = lock.lock().unwrap_or_else(|e| e.into_inner());
        let _ = cv.wait_timeout_while(done, std::time::Duration::from_millis(4500), |d| !*d);
        1
    }
    *CONSOLE.lock().unwrap_or_else(|e| e.into_inner()) = Some(tx);
    // SAFETY: a handler of the right signature, for the whole run of the program
    if unsafe { SetConsoleCtrlHandler(Some(on_event), 1) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(windows)]
static CONSOLE: Mutex<Option<Sender<Ev>>> = Mutex::new(None);
#[cfg(windows)]
static ENDED: (Mutex<bool>, std::sync::Condvar) = (Mutex::new(false), std::sync::Condvar::new());

/// All is saved: a console event waiting for it (Windows) lets the program end.
fn ended() {
    #[cfg(windows)]
    {
        let (lock, cv) = &ENDED;
        *lock.lock().unwrap_or_else(|e| e.into_inner()) = true;
        cv.notify_all();
    }
}

/// Run the app in the terminal: with the settings, vaults and session the window has, and the
/// vault in `vault` if one is named (else the one open last). Returns when the user quits,
/// all saved.
pub fn run(vault: Option<PathBuf>) -> io::Result<()> {
    let vault = match vault {
        Some(d) if !d.is_dir() => return Err(io::Error::new(io::ErrorKind::NotFound, format!("“{}” is no folder", d.display()))),
        Some(d) => Some(std::path::absolute(&d).unwrap_or(d)),
        None => None,
    };
    let (tx, rx) = mpsc::channel();
    *WAKE.lock().unwrap_or_else(|e| e.into_inner()) = Some(tx.clone());
    // a file the terminal cannot show is not handed to an app here: that may be on another
    // machine than the user, and would write over the screen
    let mut core = Core::default();
    (core.wake, core.hand_off) = (wake, false);
    let mut app = App::new(core, Theme::from_env());
    let fx = app.core.start(&mut ());
    app.take_in(fx);
    if let Some(d) = vault
        && app.core.vault.root.as_deref() != Some(d.as_path())
    {
        app.run(Command::SwitchVault(d));
    }
    let mut term = Term::enter()?;
    let size = term.0.size()?;
    app.size = (size.width, size.height);
    // (without them the app runs all the same, as before: a hangup ends it unsaved)
    if let Err(e) = signals(tx.clone()) {
        app.take_in(vec![notes_core::vault::Effect::Error { msg: format!("{} ({e})", notes_core::i18n::tr("Signals cannot be caught: a lost connection may lose the last edits.")), file: None }]);
    }
    std::thread::spawn(move || {
        loop {
            match event::read() {
                Ok(e) => {
                    if tx.send(Ev::Term(e)).is_err() {
                        break;
                    }
                }
                Err(e) => {
                    let _ = tx.send(Ev::Lost(e));
                    break;
                }
            }
        }
    });
    let ran = event_loop(&mut app, &mut term, &rx);
    // (an error ended the loop, the input ended: what can be saved is saved all the same)
    app.hangup();
    drop(term);
    ended();
    ran
}

fn event_loop(app: &mut App, term: &mut Term, rx: &Receiver<Ev>) -> io::Result<()> {
    loop {
        if app.repaint {
            term.wipe()?;
            (app.repaint, app.dirty) = (false, true);
        }
        if app.dirty {
            term.0.draw(|f| draw::draw(f, app))?;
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
        let first = match app.deadline() {
            Some(t) => rx.recv_timeout(t.saturating_duration_since(Instant::now())),
            None => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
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
    }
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
    use crate::tests::{app, typ};
    use std::fs;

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
        // a stop asks the loop to suspend (which saves first: `Term::suspend`)
        let (_d, mut app) = app("tstp", &[("Welcome.md", "hello")], 80, 12);
        take(&mut app, Ev::Signal(Sig::Stop)).unwrap();
        assert!(app.suspend && !app.quit);
    }
}
