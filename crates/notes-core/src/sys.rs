//! What the system itself does for a vault: opening a file in its app, showing it in the
//! file manager, reading text aloud, and what a file that replaces another keeps of it.
use std::path::Path;

/// Where the project lives.
pub const HOMEPAGE: &str = "https://git.rfc1437.de/hugo/NotesVault";
/// The documentation (the `docs/` folder), as the project's site shows it: what the help of
/// both frontends leads to.
pub const DOCS_URL: &str = "https://git.rfc1437.de/hugo/NotesVault/src/branch/main/docs/README.md";

/// Open an attachment (PDF, audio, …) in the system's default app. Whether a program was
/// started for it: not on a system that starts none (iOS), where nothing is done and the
/// frontend opens the file its own way.
pub fn open_external(p: &Path) -> bool {
    #[cfg(not(target_os = "ios"))]
    return opener(p).spawn().is_ok();
    #[cfg(target_os = "ios")]
    {
        let _ = p;
        false
    }
}

/// Show a file selected in Finder / Explorer (its folder elsewhere). Whether a program was
/// started for it (`open_external`).
pub fn reveal(p: &Path) -> bool {
    #[cfg(not(target_os = "ios"))]
    return revealer(p).spawn().is_ok();
    #[cfg(target_os = "ios")]
    {
        let _ = p;
        false
    }
}

/// Read text aloud with the system voice; the returned process can be stopped. None: no
/// program was started for it (`open_external`).
pub fn speak(text: &str) -> Option<std::process::Child> {
    #[cfg(not(target_os = "ios"))]
    {
        use std::io::Write;
        use std::process::Stdio;
        let mut child = speaker()
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let mut stdin = child.stdin.take()?;
        let text = text.to_string();
        std::thread::spawn(move || {
            let _ = stdin.write_all(text.as_bytes());
        });
        Some(child)
    }
    #[cfg(target_os = "ios")]
    {
        let _ = text;
        None
    }
}

/// The program that opens `p` in the system's default app.
#[cfg(not(target_os = "ios"))]
fn opener(p: &Path) -> std::process::Command {
    #[cfg(target_os = "macos")]
    let mut cmd = std::process::Command::new("open");
    #[cfg(target_os = "windows")]
    let mut cmd = std::process::Command::new("explorer");
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let mut cmd = std::process::Command::new("xdg-open");
    cmd.arg(p);
    cmd
}

/// The program that shows `p` in the file manager.
#[cfg(not(target_os = "ios"))]
fn revealer(p: &Path) -> std::process::Command {
    #[cfg(target_os = "macos")]
    let cmd = {
        let mut c = std::process::Command::new("open");
        c.arg("-R").arg(p);
        c
    };
    #[cfg(target_os = "windows")]
    let cmd = {
        let mut c = std::process::Command::new("explorer");
        c.arg(format!("/select,{}", p.display()));
        c
    };
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let cmd = {
        let mut c = std::process::Command::new("xdg-open");
        c.arg(p.parent().unwrap_or(p));
        c
    };
    cmd
}

/// The program that reads aloud what it is given on its input.
#[cfg(not(target_os = "ios"))]
fn speaker() -> std::process::Command {
    use std::process::Command;
    #[cfg(target_os = "macos")]
    let cmd = Command::new("say");
    #[cfg(target_os = "windows")]
    let cmd = {
        let mut c = Command::new("powershell");
        c.args(["-NoProfile", "-Command", "Add-Type -AssemblyName System.Speech; (New-Object System.Speech.Synthesis.SpeechSynthesizer).Speak([Console]::In.ReadToEnd())"]);
        c
    };
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let cmd = {
        let mut c = Command::new("espeak");
        c.arg("--stdin");
        c
    };
    cmd
}

/// Give the file at `to` what the one at `from` has besides its bytes, as far as the system
/// lets a program do that: the creation time (macOS, Windows), extended attributes such as
/// Finder tags and the access list (macOS), and the permissions. A file that takes the place
/// of another stays the same note to the eye that way.
pub(crate) fn keep_meta(from: &Path, to: &Path) {
    let Ok(meta) = std::fs::metadata(from) else {
        return;
    };
    #[cfg(any(target_os = "macos", windows))]
    if let (Ok(created), Ok(file)) = (
        meta.created(),
        std::fs::OpenOptions::new().write(true).open(to),
    ) {
        #[cfg(target_os = "macos")]
        use std::os::macos::fs::FileTimesExt as _;
        #[cfg(windows)]
        use std::os::windows::fs::FileTimesExt as _;
        let _ = file.set_times(std::fs::FileTimes::new().set_created(created));
    }
    #[cfg(target_os = "macos")]
    {
        use std::os::unix::ffi::OsStrExt as _;
        // copyfile(3), <copyfile.h>: COPYFILE_ACL (1 << 0) | COPYFILE_XATTR (1 << 2), no data
        unsafe extern "C" {
            fn copyfile(
                from: *const std::ffi::c_char,
                to: *const std::ffi::c_char,
                state: *mut std::ffi::c_void,
                flags: u32,
            ) -> std::ffi::c_int;
        }
        let c = |p: &Path| std::ffi::CString::new(p.as_os_str().as_bytes());
        if let (Ok(from), Ok(to)) = (c(from), c(to)) {
            // SAFETY: both are NUL-terminated paths that live through the call; a null state is allowed
            unsafe { copyfile(from.as_ptr(), to.as_ptr(), std::ptr::null_mut(), 1 | 4) };
        }
    }
    let _ = std::fs::set_permissions(to, meta.permissions()); // last: it may take the right to write
}

/// What is started for a file, on a system that starts programs: nothing is started here.
#[cfg(all(test, not(target_os = "ios")))]
mod tests {
    use super::*;

    fn line(cmd: &std::process::Command) -> Vec<String> {
        std::iter::once(cmd.get_program())
            .chain(cmd.get_args())
            .map(|part| part.to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn the_programs_of_this_system() {
        let file = Path::new("vault").join("a b.pdf");
        let text = file.to_string_lossy().into_owned();
        let (open, reveal, speak) = (
            line(&opener(&file)),
            line(&revealer(&file)),
            line(&speaker()),
        );
        if cfg!(target_os = "macos") {
            assert_eq!(
                (open, reveal, speak),
                (
                    vec!["open".to_string(), text.clone()],
                    vec!["open".to_string(), "-R".to_string(), text],
                    vec!["say".to_string()]
                )
            );
        } else if cfg!(target_os = "windows") {
            assert_eq!(
                (open, reveal),
                (
                    vec!["explorer".to_string(), text.clone()],
                    vec!["explorer".to_string(), format!("/select,{text}")]
                )
            );
            assert_eq!(speak[..2], ["powershell", "-NoProfile"]);
        } else {
            assert_eq!(
                (open, reveal, speak),
                (
                    vec!["xdg-open".to_string(), text],
                    vec!["xdg-open".to_string(), "vault".to_string()],
                    vec!["espeak".to_string(), "--stdin".to_string()]
                )
            );
        }
    }
}
