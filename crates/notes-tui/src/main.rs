//! `notes-vault-tui`: the terminal app alone, without the window's libraries (no display,
//! sound or GPU stack is needed to start it) and, on Windows, a console program the shell
//! waits for. The same entry as `notes-vault --tui` (`notes_tui::main`).
fn main() -> std::process::ExitCode {
    let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    std::process::ExitCode::from(notes_tui::main(&args, "notes-vault-tui"))
}
