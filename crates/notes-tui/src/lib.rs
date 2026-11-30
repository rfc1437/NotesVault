//! Notes Vault in the terminal (`notes-vault-tui`, or `notes-vault --tui`), for a vault on a machine reached over
//! SSH as much as for one at hand: the same core as the window (`notes_core::app::Core`), the
//! same settings, vaults and open tabs, drawn with ratatui on crossterm. Like the window it is
//! a thin shell: keys become acts (`keys`), acts become commands of the core (`app`), and the
//! screen is drawn anew from the state each time (`draw`, `read` for the note).
// (the modules are the crate's own: the programs use the entry below, so what nothing in it
// uses is reported as dead code)
mod app;
mod base;
mod docs;
mod draw;
mod editor;
mod pick;
mod keys;
mod read;
mod term;
#[cfg(test)]
mod tests;
mod theme;
mod views;

pub use term::run;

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
            Some(s) if s.starts_with('-') && s.len() > 1 => return Cli::Wrong(format!("unknown option “{s}”")),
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
            if let Err(e) = run(dir) {
                eprintln!("{prog}: {e}");
                return 1;
            }
        }
    }
    0
}

/// Give the program the console of the shell it was started from, or a new one. On Windows
/// `notes-vault` is a GUI program (no console of its own, so the window comes without one):
/// `--tui` needs one to draw in. Standard input, output and error are pointed at it.
///
/// The shell does not wait for a GUI program: started from `cmd` or PowerShell, the prompt
/// comes back at once and reads the same console. `notes-vault-tui.exe` is a console program,
/// which the shell waits for; for `notes-vault --tui`, `start /wait notes-vault --tui` (cmd) or
/// `Start-Process -Wait -NoNewWindow notes-vault -ArgumentList --tui` (PowerShell) waits.
#[cfg(target_os = "windows")]
pub fn attach_console() {
    use windows_sys::Win32::Foundation::{ERROR_ACCESS_DENIED, GENERIC_READ, GENERIC_WRITE, GetLastError, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING};
    use windows_sys::Win32::System::Console::{ATTACH_PARENT_PROCESS, AllocConsole, AttachConsole, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, SetStdHandle};
    // SAFETY: plain calls of the console API with valid arguments; the handles opened are the
    // process's own from now on.
    unsafe {
        // (denied: the program has a console already, a debug build; it stays as it is)
        let got = AttachConsole(ATTACH_PARENT_PROCESS) != 0 || (GetLastError() != ERROR_ACCESS_DENIED && AllocConsole() != 0);
        if !got {
            return;
        }
        let open = |name: &str| {
            let w: Vec<u16> = name.encode_utf16().chain([0]).collect();
            CreateFileW(w.as_ptr(), GENERIC_READ | GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE, std::ptr::null(), OPEN_EXISTING, 0, 0)
        };
        let out = open("CONOUT$");
        if out != INVALID_HANDLE_VALUE {
            SetStdHandle(STD_OUTPUT_HANDLE, out);
            SetStdHandle(STD_ERROR_HANDLE, out);
        }
        let inp = open("CONIN$");
        if inp != INVALID_HANDLE_VALUE {
            SetStdHandle(STD_INPUT_HANDLE, inp);
        }
    }
}
