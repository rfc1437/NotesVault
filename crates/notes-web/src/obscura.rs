//! Obscura, the second browser on Linux (LINUXWEBVIEWPLAN §9): a headless engine the user
//! installs, run by the helper once for each page (`obscura fetch`). Here: where it is
//! found, the version it gives, and the name it gives the sites — ours, never one it
//! takes on (`--stealth`, or its default, which says it is Chrome on Windows).
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};

/// The name of its program.
pub const PROGRAM: &str = "obscura";
/// How long it has to tell its version.
const VERSION_WAIT: Duration = Duration::from_secs(2);

/// Where Obscura is by the setting `at` (`Settings::web_obscura`): where it names one — the
/// program itself, or the folder it is in — that one; where it is empty, `obscura` on
/// `PATH`. Where there is none, why, as the line of its setting tells it. Named by an
/// absolute path: what was checked is what is started.
pub fn find(at: &str) -> Result<PathBuf, &'static str> {
    find_on(at, &std::env::var_os("PATH").unwrap_or_default())
}

/// `find`, with `path` for `PATH`.
pub(crate) fn find_on(at: &str, path: &std::ffi::OsStr) -> Result<PathBuf, &'static str> {
    let at = at.trim();
    let found = if at.is_empty() {
        std::env::split_paths(path)
            .map(|dir| dir.join(PROGRAM))
            .find(|p| crate::ladybird::runnable(p))
            .ok_or(notes_core::web::NO_OBSCURA)?
    } else {
        let at = Path::new(at);
        let program = if at.is_dir() {
            at.join(PROGRAM)
        } else {
            at.to_path_buf()
        };
        if !crate::ladybird::runnable(&program) {
            return Err(notes_core::web::NO_OBSCURA_AT);
        }
        program
    };
    std::path::absolute(&found).map_err(|_| notes_core::web::NO_OBSCURA)
}

/// The version `program` tells (`obscura --version`), as it tells it: shown, never
/// compared (a build from the sources of v0.2.9 says `0.1.0-dev+96b4956`). Asked once for
/// each program as it is on disk, and kept; none where it tells none within 2 s.
pub fn version(program: &Path) -> Option<String> {
    type Known = Vec<(PathBuf, Option<SystemTime>, Option<String>)>;
    static KNOWN: Mutex<Known> = Mutex::new(Vec::new());
    let changed = std::fs::metadata(program).and_then(|m| m.modified()).ok();
    let mut known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, _, version)) = known
        .iter()
        .find(|(p, at, _)| p == program && *at == changed)
    {
        return version.clone();
    }
    let version = ask_version(program);
    known.retain(|(p, _, _)| p != program);
    known.push((program.to_path_buf(), changed, version.clone()));
    version
}

/// `obscura --version`, asked now: killed where it does not end within `VERSION_WAIT`.
fn ask_version(program: &Path) -> Option<String> {
    let mut command = Command::new(program);
    command.arg("--version");
    clean(&mut command);
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let asked = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if asked.elapsed() < VERSION_WAIT => {
                std::thread::sleep(Duration::from_millis(5))
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
    let mut out = String::new();
    std::io::Read::read_to_string(&mut child.stdout.take()?, &mut out).ok()?;
    version_of(&out)
}

/// The version in what `obscura --version` printed (`obscura 0.2.9`): its last word, where
/// that is one a name of a program may carry.
pub fn version_of(printed: &str) -> Option<String> {
    let word = printed.lines().next()?.split_whitespace().last()?;
    let fine = word.len() <= 64
        && word.chars().any(|c| c.is_ascii_digit())
        && word
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || ".-+_".contains(c));
    fine.then(|| word.to_string())
}

/// The name Obscura gives the sites it is sent to: what it is, on which system, and for
/// whom (`Mozilla/5.0 (X11; Linux aarch64) Obscura/0.2.9 NotesVault`).
pub fn user_agent(version: &str) -> String {
    format!(
        "Mozilla/5.0 (X11; Linux {}) Obscura/{version} NotesVault",
        std::env::consts::ARCH
    )
}

/// `command` without the variables Obscura takes its settings from (`OBSCURA_…`: a user
/// agent, stealth, a proxy, private addresses, a storage folder): what it does is what the
/// helper tells it, whatever the user's environment holds.
pub fn clean(command: &mut Command) {
    for (name, _) in std::env::vars_os() {
        if name.to_string_lossy().starts_with("OBSCURA_") {
            command.env_remove(name);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use notes_core::test_hooks::TestDir;
    use std::os::unix::fs::PermissionsExt;

    fn program(dir: &Path, name: &str, script: &str) -> PathBuf {
        let path = dir.join(name);
        std::fs::write(&path, format!("#!/bin/sh\n{script}\n")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    /// Found by the setting (the program, or its folder), else on `PATH`; where the setting
    /// names a place without it, that is said, and `PATH` is not looked at.
    #[test]
    fn obscura_is_found_by_the_setting_else_on_the_path() {
        let dir = TestDir::new("obscura-find");
        let bin = dir.join("bin");
        std::fs::create_dir(&bin).unwrap();
        let obscura = program(&bin, PROGRAM, "echo obscura 0.2.9");
        let path = std::env::join_paths([dir.join("none"), bin.clone()]).unwrap();
        assert_eq!(find_on("", &path), Ok(obscura.clone()));
        assert_eq!(
            find_on(&bin.display().to_string(), "".as_ref()),
            Ok(obscura.clone())
        );
        assert_eq!(
            find_on(&format!(" {} ", obscura.display()), "".as_ref()),
            Ok(obscura.clone())
        );
        // (a program of another name, where the setting names it, is taken)
        let other = program(&dir, "obscura-0.2.9", "echo obscura 0.2.9");
        assert_eq!(
            find_on(&other.display().to_string(), "".as_ref()),
            Ok(other)
        );
        assert_eq!(
            find_on(&dir.join("none").display().to_string(), &path),
            Err(notes_core::web::NO_OBSCURA_AT)
        );
        // (a file that may not be run is none)
        std::fs::write(dir.join("plain"), "").unwrap();
        assert_eq!(
            find_on(&dir.join("plain").display().to_string(), &path),
            Err(notes_core::web::NO_OBSCURA_AT)
        );
        assert_eq!(find_on("", "".as_ref()), Err(notes_core::web::NO_OBSCURA));
    }

    /// The version as the program tells it, kept until the program changes; none where it
    /// tells none, or does not end.
    #[test]
    fn the_version_is_what_obscura_tells() {
        assert_eq!(
            version_of("obscura 0.1.0-dev+96b4956\n").as_deref(),
            Some("0.1.0-dev+96b4956")
        );
        assert_eq!(version_of("obscura 0.2.9").as_deref(), Some("0.2.9"));
        for none in ["", "obscura", "obscura 1.0 (a/b)", "obscura \u{1b}[1m"] {
            assert_eq!(version_of(none), None, "{none:?}");
        }
        let dir = TestDir::new("obscura-version");
        let obscura = program(&dir, PROGRAM, "echo obscura 0.2.9");
        assert_eq!(version(&obscura).as_deref(), Some("0.2.9"));
        // (kept: not asked again)
        std::fs::write(dir.join("asked"), "").unwrap();
        let counts = program(
            &dir,
            "counts",
            &format!(
                "echo x >> '{}'\necho obscura 1.0",
                dir.join("asked").display()
            ),
        );
        assert_eq!(version(&counts).as_deref(), Some("1.0"));
        assert_eq!(version(&counts).as_deref(), Some("1.0"));
        assert_eq!(std::fs::read_to_string(dir.join("asked")).unwrap(), "x\n");
        let hangs = program(&dir, "hangs", "exec sleep 30");
        let asked = Instant::now();
        assert_eq!(version(&hangs), None);
        assert!(asked.elapsed() < VERSION_WAIT * 2);
        assert_eq!(version(&dir.join("none")), None);
    }

    /// Our own name, never Chrome's.
    #[test]
    fn the_user_agent_is_ours() {
        let agent = user_agent("0.2.9");
        assert!(agent.starts_with("Mozilla/5.0 (X11; Linux "), "{agent}");
        assert!(agent.ends_with(") Obscura/0.2.9 NotesVault"), "{agent}");
        assert!(!agent.contains("Chrome"), "{agent}");
    }
}
