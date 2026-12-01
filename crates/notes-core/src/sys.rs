//! What the system itself does for a vault: opening a file in its app, showing it in the
//! file manager, reading text aloud, and what a file that replaces another keeps of it.
use std::path::Path;

/// Where the project lives.
pub const HOMEPAGE: &str = "https://git.rfc1437.de/hugo/NotesVault";
/// The documentation (the `docs/` folder), as the project's site shows it: what the help of
/// both frontends leads to.
pub const DOCS_URL: &str = "https://git.rfc1437.de/hugo/NotesVault/src/branch/main/docs/README.md";

/// Open an attachment (PDF, audio, …) in the system's default app.
pub fn open_external(p: &Path) {
    #[cfg(target_os = "macos")]
    let r = std::process::Command::new("open").arg(p).spawn();
    #[cfg(target_os = "windows")]
    let r = std::process::Command::new("explorer").arg(p).spawn();
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let r = std::process::Command::new("xdg-open").arg(p).spawn();
    let _ = r;
}

/// Show a file selected in Finder / Explorer (its folder elsewhere).
pub fn reveal(p: &Path) {
    #[cfg(target_os = "macos")]
    let r = std::process::Command::new("open").arg("-R").arg(p).spawn();
    #[cfg(target_os = "windows")]
    let r = std::process::Command::new("explorer").arg(format!("/select,{}", p.display())).spawn();
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let r = std::process::Command::new("xdg-open").arg(p.parent().unwrap_or(p)).spawn();
    let _ = r;
}

/// Read text aloud with the system voice; the returned process can be stopped.
pub fn speak(text: &str) -> Option<std::process::Child> {
    use std::io::Write;
    use std::process::{Command, Stdio};
    #[cfg(target_os = "macos")]
    let mut cmd = Command::new("say");
    #[cfg(target_os = "windows")]
    let mut cmd = {
        let mut c = Command::new("powershell");
        c.args(["-NoProfile", "-Command", "Add-Type -AssemblyName System.Speech; (New-Object System.Speech.Synthesis.SpeechSynthesizer).Speak([Console]::In.ReadToEnd())"]);
        c
    };
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let mut cmd = {
        let mut c = Command::new("espeak");
        c.arg("--stdin");
        c
    };
    let mut child = cmd.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().ok()?;
    let mut stdin = child.stdin.take()?;
    let text = text.to_string();
    std::thread::spawn(move || {
        let _ = stdin.write_all(text.as_bytes());
    });
    Some(child)
}

/// Give the file at `to` what the one at `from` has besides its bytes, as far as the system
/// lets a program do that: the creation time (macOS, Windows), extended attributes such as
/// Finder tags and the access list (macOS), and the permissions. A file that takes the place
/// of another stays the same note to the eye that way.
pub(crate) fn keep_meta(from: &Path, to: &Path) {
    let Ok(meta) = std::fs::metadata(from) else { return };
    #[cfg(any(target_os = "macos", windows))]
    if let (Ok(created), Ok(file)) = (meta.created(), std::fs::OpenOptions::new().write(true).open(to)) {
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
            fn copyfile(from: *const std::ffi::c_char, to: *const std::ffi::c_char, state: *mut std::ffi::c_void, flags: u32) -> std::ffi::c_int;
        }
        let c = |p: &Path| std::ffi::CString::new(p.as_os_str().as_bytes());
        if let (Ok(from), Ok(to)) = (c(from), c(to)) {
            // SAFETY: both are NUL-terminated paths that live through the call; a null state is allowed
            unsafe { copyfile(from.as_ptr(), to.as_ptr(), std::ptr::null_mut(), 1 | 4) };
        }
    }
    let _ = std::fs::set_permissions(to, meta.permissions()); // last: it may take the right to write
}
