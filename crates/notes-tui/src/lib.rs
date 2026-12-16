//! Notes Vault in the terminal (`notes-vault-tui`, or `notes-vault --tui`), for a vault on a machine reached over
//! SSH as much as for one at hand: the same core as the window (`notes_core::app::Core`), the
//! same settings, vaults and open tabs, drawn with ratatui on crossterm. Like the window it is
//! a thin shell: keys become acts (`keys`), acts become commands of the core (`app`), and the
//! screen is drawn anew from the state each time (`draw`, `read` for the note).
// (the modules are the crate's own: the programs use the entry below, so what nothing in it
// uses is reported as dead code)
mod agent;
mod app;
mod base;
mod docs;
mod draw;
mod editor;
mod git;
mod keys;
mod pick;
mod read;
mod term;
#[cfg(test)]
mod tests;
mod theme;
mod views;
mod web;

use std::ffi::OsString;
use std::path::PathBuf;

/// What the command line asks of the terminal app.
#[derive(Debug, PartialEq, Eq)]
pub enum Cli {
    /// run it, on this vault (else the one open last)
    Run(Option<PathBuf>),
    Help,
    Version,
    /// the key table as Markdown (`keys::markdown`)
    Keys,
    /// what was given cannot be taken: why
    Wrong(String),
}

/// The arguments after the program's name (and after `--tui`): `[VAULT_DIR]`, `--keys`,
/// `--help`, `--version`. Both entry points read them here, so they take the same ones.
pub fn parse(args: &[OsString]) -> Cli {
    let mut dir = None;
    for a in args {
        match a.to_str() {
            Some("--help" | "-h") => return Cli::Help,
            Some("--version" | "-V") => return Cli::Version,
            Some("--keys") => return Cli::Keys,
            Some(s) if s.starts_with('-') && s.len() > 1 => {
                return Cli::Wrong(format!("unknown option “{s}”"));
            }
            _ if dir.is_some() => return Cli::Wrong("only one vault folder can be given".into()),
            _ => dir = Some(PathBuf::from(a)),
        }
    }
    Cli::Run(dir)
}

/// The help of `--help`; `prog` is how the program was started. (English: it is printed
/// before the settings, which hold the language, are read.)
pub fn usage(prog: &str) -> String {
    format!(
        "Notes Vault in the terminal: the vault, tabs and settings of the window, over SSH as well.

Usage: {prog} [VAULT_DIR]

  VAULT_DIR      the vault to open (default: the one open last)
  --keys         print the key table as Markdown and exit
  -h, --help     print this help and exit
  -V, --version  print the version and exit

The same app starts as `notes-vault-tui [VAULT_DIR]` and as `notes-vault --tui [VAULT_DIR]`.
In the app, ? (F1 in the editor) lists the keys; q quits, saving first.
"
    )
}

/// The terminal app as a program: the arguments read (`parse`), then the app run, or what was
/// asked for printed. `prog` names it in what it prints. The exit status: 0, 1 when the app
/// could not run, 2 for arguments it does not take.
pub fn main(args: &[OsString], prog: &str) -> u8 {
    match parse(args) {
        Cli::Help => print!("{}", usage(prog)),
        Cli::Version => println!("{prog} {}", env!("CARGO_PKG_VERSION")),
        Cli::Keys => print!("{}", keys::markdown()),
        Cli::Wrong(why) => {
            eprintln!("{prog}: {why}\n\n{}", usage(prog));
            return 2;
        }
        Cli::Run(dir) => {
            let ran = term::run(dir);
            if let Err(e) = &ran {
                eprintln!("{prog}: {e}");
            }
            // (only now: what could not be saved is said before the system may end the program)
            term::ended();
            if ran.is_err() {
                return 1;
            }
        }
    }
    0
}

/// Give the program the console of the shell it was started from, or a new one. On Windows
/// `notes-vault` is a GUI program (no console of its own, so the window comes without one):
/// `--tui` needs one to draw in, `--help` and `--version` one to print to.
///
/// Standard input, output and error stay what the program was started with wherever that is
/// something (a file, a pipe, `NUL`: `notes-vault --version > v.txt`, a script that reads the
/// output); only the ones that are nothing are pointed at the console (`wire_console`). So
/// `--tui` with its output in a file or a pipe is still told that this is no terminal
/// (`term::run`), and draws nothing into it.
///
/// The shell does not wait for a GUI program: started from `cmd` or PowerShell, the prompt
/// comes back at once and reads the same console. `notes-vault-tui.exe` is a console program,
/// which the shell waits for; for `notes-vault --tui`, `start /wait notes-vault --tui` (cmd) or
/// `Start-Process -Wait -NoNewWindow notes-vault -ArgumentList --tui` (PowerShell) waits.
#[cfg(target_os = "windows")]
pub fn attach_console() {
    use windows_sys::Win32::Foundation::{
        ERROR_ACCESS_DENIED, GENERIC_READ, GENERIC_WRITE, GetLastError, HANDLE,
        INVALID_HANDLE_VALUE,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, FILE_TYPE_CHAR, FILE_TYPE_DISK,
        FILE_TYPE_PIPE, GetFileType, OPEN_EXISTING,
    };
    use windows_sys::Win32::System::Console::{
        ATTACH_PARENT_PROCESS, AllocConsole, AttachConsole, GetStdHandle, STD_ERROR_HANDLE,
        STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, SetStdHandle,
    };

    struct Win;

    fn id(std: Std) -> u32 {
        match std {
            Std::In => STD_INPUT_HANDLE,
            Std::Out => STD_OUTPUT_HANDLE,
            Std::Err => STD_ERROR_HANDLE,
        }
    }

    // SAFETY (all of them): plain calls of the console and file API with valid arguments; a
    // handle that is none or stale is only asked for its type, which then says so. The
    // handles opened are the process's own from then on.
    impl ConsoleApi for Win {
        type Handle = HANDLE;

        fn std(&self, std: Std) -> Option<HANDLE> {
            let h = unsafe { GetStdHandle(id(std)) };
            // a file, a pipe, or a device (`NUL`, a console the program has already); what a
            // GUI program is left with of its parent's console is none of them
            let open = h != 0
                && h != INVALID_HANDLE_VALUE
                && matches!(
                    unsafe { GetFileType(h) },
                    FILE_TYPE_DISK | FILE_TYPE_PIPE | FILE_TYPE_CHAR
                );
            open.then_some(h)
        }

        fn attach(&mut self) -> Attach {
            unsafe {
                if AttachConsole(ATTACH_PARENT_PROCESS) != 0 {
                    Attach::Attached
                } else if GetLastError() == ERROR_ACCESS_DENIED {
                    Attach::HasOne
                } else {
                    Attach::NoParent
                }
            }
        }

        fn alloc(&mut self) -> bool {
            unsafe { AllocConsole() != 0 }
        }

        fn open(&mut self, input: bool) -> Option<HANDLE> {
            let w: Vec<u16> = if input { "CONIN$" } else { "CONOUT$" }
                .encode_utf16()
                .chain([0])
                .collect();
            let h = unsafe {
                CreateFileW(
                    w.as_ptr(),
                    GENERIC_READ | GENERIC_WRITE,
                    FILE_SHARE_READ | FILE_SHARE_WRITE,
                    std::ptr::null(),
                    OPEN_EXISTING,
                    0,
                    0,
                )
            };
            (h != INVALID_HANDLE_VALUE).then_some(h)
        }

        fn set(&mut self, std: Std, h: HANDLE) {
            unsafe { SetStdHandle(id(std), h) };
        }
    }

    wire_console(&mut Win);
}

/// One of the three standard handles of the program.
#[cfg(any(target_os = "windows", test))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Std {
    In,
    Out,
    Err,
}

/// What came of asking for the console of the parent.
#[cfg(any(target_os = "windows", test))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Attach {
    /// the program has it now
    Attached,
    /// the program has a console already (a debug build, a console program): it keeps it
    HasOne,
    /// the parent has none
    NoParent,
}

/// The console of Windows as `wire_console` needs it (and as a test plays it).
#[cfg(any(target_os = "windows", test))]
trait ConsoleApi {
    type Handle: Copy;
    /// The standard handle, where it is one that is open: a file, a pipe, a device.
    fn std(&self, std: Std) -> Option<Self::Handle>;
    fn attach(&mut self) -> Attach;
    /// A console of the program's own; whether there is one now.
    fn alloc(&mut self) -> bool;
    /// The console's input or output, opened anew.
    fn open(&mut self, input: bool) -> Option<Self::Handle>;
    fn set(&mut self, std: Std, h: Self::Handle);
}

/// `attach_console`, on any console: the standard handles that are open stay as they are,
/// the others are pointed at the console of the parent, or else at a new one.
///
/// The handles are looked at first: taking a console can put the console's in their place
/// (`AttachConsole` and `AllocConsole` do for some, depending on the version of Windows and
/// on how the program was started), so the ones that were open are set again afterwards.
/// With all three open nothing is missing, and no console is taken or made (no window comes
/// up for a `--version` whose output is read by a program). Without a console to be had the
/// handles stay as they are.
#[cfg(any(target_os = "windows", test))]
fn wire_console<C: ConsoleApi>(con: &mut C) {
    let all = [Std::In, Std::Out, Std::Err];
    let before = all.map(|s| con.std(s));
    if before.iter().all(|h| h.is_some()) {
        return;
    }
    let got = match con.attach() {
        Attach::Attached | Attach::HasOne => true,
        Attach::NoParent => con.alloc(),
    };
    // (also where no console could be had: a try may have changed them all the same)
    for (s, h) in all.into_iter().zip(before) {
        if let Some(h) = h {
            con.set(s, h);
        }
    }
    if !got {
        return;
    }
    // (output and error share one handle where both are missing, as they did before)
    let mut out = None;
    for (s, h) in all.into_iter().zip(before) {
        if h.is_some() {
            continue;
        }
        let opened = match s {
            Std::In => con.open(true),
            Std::Out | Std::Err => {
                out = out.or_else(|| con.open(false));
                out
            }
        };
        if let Some(h) = opened {
            con.set(s, h);
        }
    }
}

#[cfg(test)]
mod console_tests {
    use super::*;

    /// A console that does what Windows can do to a GUI program: taking one (the parent's or
    /// a new one) puts handles of the console in place of all three standard handles.
    struct Fake {
        /// (the handle, whether it is open); handles are numbers: 1–3 what the program was
        /// started with, 10–19 put there by taking a console, 20 and up opened by name
        std: [(u32, bool); 3],
        parent: Attach,
        can_alloc: bool,
        can_open: bool,
        calls: Vec<&'static str>,
        opened: u32,
    }

    impl Fake {
        fn new(open: [bool; 3], parent: Attach) -> Fake {
            Fake {
                std: [(1, open[0]), (2, open[1]), (3, open[2])],
                parent,
                can_alloc: true,
                can_open: true,
                calls: vec![],
                opened: 20,
            }
        }

        fn clobber(&mut self) {
            self.std = [(10, true), (11, true), (12, true)];
        }

        fn handles(&self) -> [u32; 3] {
            self.std.map(|(h, _)| h)
        }
    }

    impl ConsoleApi for Fake {
        type Handle = u32;

        fn std(&self, std: Std) -> Option<u32> {
            let (h, open) = self.std[std as usize];
            open.then_some(h)
        }

        fn attach(&mut self) -> Attach {
            self.calls.push("attach");
            if self.parent == Attach::Attached {
                self.clobber();
            }
            self.parent
        }

        fn alloc(&mut self) -> bool {
            self.calls.push("alloc");
            if self.can_alloc {
                self.clobber();
            }
            self.can_alloc
        }

        fn open(&mut self, input: bool) -> Option<u32> {
            self.calls.push(if input { "open in" } else { "open out" });
            self.opened += 1;
            self.can_open.then_some(self.opened)
        }

        fn set(&mut self, std: Std, h: u32) {
            self.std[std as usize] = (h, true);
        }
    }

    /// Started from a shell with nothing redirected (a GUI program has no open standard
    /// handle then): all three are the console's, opened by name; output and error are one.
    #[test]
    fn missing_handles_are_pointed_at_the_console() {
        let mut c = Fake::new([false; 3], Attach::Attached);
        wire_console(&mut c);
        assert_eq!(
            (c.handles(), &c.calls[..]),
            ([21, 22, 22], &["attach", "open in", "open out"][..])
        );
        // no console of a parent (started from the desktop): a new one
        let mut c = Fake::new([false; 3], Attach::NoParent);
        wire_console(&mut c);
        assert_eq!(
            (c.handles(), &c.calls[..]),
            (
                [21, 22, 22],
                &["attach", "alloc", "open in", "open out"][..]
            )
        );
    }

    /// What was redirected stays, although taking the console put the console's handles in
    /// its place: `--version > file` writes the file, `--tui > file` finds no terminal.
    #[test]
    fn redirected_handles_are_kept_when_a_console_is_taken() {
        for parent in [Attach::Attached, Attach::NoParent, Attach::HasOne] {
            // the output in a file or pipe
            let mut c = Fake::new([false, true, false], parent);
            wire_console(&mut c);
            assert_eq!(c.handles(), [21, 2, 22], "{parent:?}");
            // the error stream alone (`2> log`), the input alone (`< file`)
            let mut c = Fake::new([false, false, true], parent);
            wire_console(&mut c);
            assert_eq!(c.handles(), [21, 22, 3], "{parent:?}");
            let mut c = Fake::new([true, false, false], parent);
            wire_console(&mut c);
            assert_eq!(
                (c.handles(), c.calls.contains(&"open in")),
                ([1, 21, 21], false),
                "{parent:?}"
            );
            // output and error (`> out 2>&1`): only the input is the console's
            let mut c = Fake::new([false, true, true], parent);
            wire_console(&mut c);
            assert_eq!(
                (c.handles(), c.calls.contains(&"open out")),
                ([21, 2, 3], false),
                "{parent:?}"
            );
        }
    }

    /// All three redirected (run by a program that reads the output): no console is taken,
    /// none made.
    #[test]
    fn with_nothing_missing_no_console_is_taken() {
        let mut c = Fake::new([true; 3], Attach::NoParent);
        wire_console(&mut c);
        assert!(
            c.calls.is_empty() && c.handles() == [1, 2, 3],
            "{:?}",
            c.calls
        );
    }

    /// No console to be had, or one whose input and output cannot be opened: the handles
    /// that were open are the ones the program was started with all the same.
    #[test]
    fn without_a_console_the_open_handles_stay() {
        let mut c = Fake::new([false, true, false], Attach::NoParent);
        c.can_alloc = false;
        wire_console(&mut c);
        assert_eq!(
            (c.handles(), &c.calls[..]),
            ([1, 2, 3], &["attach", "alloc"][..])
        );
        assert_eq!(c.std.map(|(_, open)| open), [false, true, false]);
        let mut c = Fake::new([false, true, false], Attach::Attached);
        c.can_open = false;
        wire_console(&mut c);
        assert_eq!(c.handles(), [10, 2, 12]);
    }
}
