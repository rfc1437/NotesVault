//! Obscura: a headless engine that loads a page, runs a script on it and takes its picture
//! in one run of its own (`obscura fetch`). What each message of the
//! app is in runs of it: `Load` is the run, told at `Start` what to read and whether to take
//! a picture; `Eval` and `Shoot` give what that run gave. A picture of a whole page taller
//! than the window is a second run, the window made as tall as the page (`OBSCURA_SHOT_H`,
//! capped at `notes_web::WHOLE_MAX`).
//!
//! Each run is started in this program's folder (`session::make`): with the home there, in
//! an empty folder of its own, without a place to keep anything (no `--storage-dir`), with
//! our own user agent and never `--stealth`, none of the user's `OBSCURA_…` variables, and
//! private addresses refused (Obscura's own guard) but for a search with the user's own
//! engine. It ends by itself; at the end of this program it is ended with its session.
use crate::session::{self, Folder};
use notes_web::proto::FromHelper;
use serde_json::Value;
use std::io::Read;
use std::process::{ExitStatus, Stdio};
use std::time::{Duration, Instant};

/// How long the page may take to load, as Obscura is told it (`--timeout`): the app's
/// limit (`notes_web::LOADING`) less what comes after the load in the same run — its
/// settling (5 s at most) and the script — so that a page too slow is said to be so.
const LOADING: Duration = Duration::from_secs(12);
/// The same for the second run, of a picture of the whole page (`notes_web::SHOOTING`).
const LOADING_AGAIN: Duration = Duration::from_secs(4);
/// How long a run may take at most. The app's limits are shorter and end this program
/// before; this one ends a run that hangs where nobody does.
const RUN: Duration = Duration::from_secs(60);
/// How long it has to tell its version.
const VERSION: Duration = Duration::from_secs(5);
/// The most of what a run prints that is read: the text of a page, or a picture's state.
const OUT_MAX: u64 = 64 << 20;
/// The most of what it says of itself (its log, many lines of warnings) that is kept.
const LOG_MAX: usize = 64 << 10;
/// The picture's file, in the folder of the runs.
const PICTURE: &str = "picture.png";
/// The kinds of documents that are pages to read; anything else is a download.
const PAGES: [&str; 3] = ["text/", "html", "xml"];

/// The started browser: what it was told at `Start`, and the page the last run gave.
pub struct Obscura {
    program: String,
    folder: Folder,
    /// the empty folder each run is started in
    runs: std::path::PathBuf,
    user_agent: String,
    width: u32,
    height: u32,
    script: Option<String>,
    shot: Option<bool>,
    page: Option<Page>,
}

/// What a run gave of the page.
struct Page {
    /// the address it ended at (`location.href`)
    url: String,
    /// it was a search with the user's own engine: a second run of it may load a private
    /// address as the first did
    local: bool,
    /// what the script gave (JSON), or how it failed
    value: Result<Value, String>,
    /// how tall the page is, in pixels
    height: u32,
    /// the picture of the window, where one was taken
    png: Option<Vec<u8>>,
}

/// What a run printed and said.
struct Ran {
    status: ExitStatus,
    out: Vec<u8>,
    log: String,
}

impl Obscura {
    /// Take the session, clear what killed helpers left, make the folder and ask Obscura
    /// at `program` its version, for the name it gives the sites. `script`: what `Load` is
    /// to read; `shot`: the picture it is to take (of the whole page or not), none: none.
    pub fn start(
        program: &str,
        width: u32,
        height: u32,
        script: Option<String>,
        shot: Option<bool>,
    ) -> Result<Obscura, String> {
        session::take()?;
        session::clear_dead()?;
        let folder = session::make()?;
        let runs = folder.path.join("runs");
        std::os::unix::fs::DirBuilderExt::mode(&mut std::fs::DirBuilder::new(), 0o700)
            .create(&runs)
            .map_err(|e| format!("The helper could not make its folder: {e}"))?;
        let mut obscura = Obscura {
            program: program.to_string(),
            folder,
            runs,
            user_agent: String::new(),
            width,
            height,
            script,
            shot,
            page: None,
        };
        let ran = obscura.run(&["--version".into()], &[], VERSION)?;
        let version = String::from_utf8_lossy(&ran.out);
        let version = notes_web::obscura::version_of(&version)
            .filter(|_| ran.status.success())
            .ok_or_else(|| format!("Obscura did not tell its version ({program})."))?;
        obscura.user_agent = notes_web::obscura::user_agent(&version);
        Ok(obscura)
    }

    /// Load `url` (`local`: a search with the user's own engine, which may be on a private
    /// address), read it with the script and take its picture, as told at `Start`; the
    /// address the page ended at.
    pub fn load(&mut self, url: &str, local: bool) -> Result<FromHelper, String> {
        self.page = None;
        let script = self.script.clone().unwrap_or_else(|| "null".into());
        let picture = self.shot.map(|_| self.height);
        let page = self.fetch(url, local, &script, picture, LOADING)?;
        let at = page.url.clone();
        self.page = Some(page);
        Ok(FromHelper::Loaded { url: at })
    }

    /// What the script gave: the one told at `Start` alone, which the load ran.
    pub fn eval(&mut self, script: &str) -> Result<FromHelper, String> {
        let page = self.page.as_ref().ok_or("No page was loaded.")?;
        if self.script.as_deref() != Some(script) {
            return Err("Obscura runs the script it was told at the start, and no other.".into());
        }
        match &page.value {
            Ok(value) => Ok(FromHelper::Value {
                json: value.to_string(),
            }),
            Err(why) => Err(format!("The script failed on the page: {why}")),
        }
    }

    /// The picture of the window the load took, or one of the whole page: that one where
    /// the page is no taller, else a second run, its window as tall as the page (at most
    /// `WHOLE_MAX`), which must end at the same address.
    pub fn shoot(&mut self, whole: bool) -> Result<FromHelper, String> {
        let page = self.page.as_ref().ok_or("No page was loaded.")?;
        let tall = page.height.min(notes_web::WHOLE_MAX).max(self.height);
        if let Some(png) = &page.png
            && (!whole || tall <= self.height)
        {
            return Ok(FromHelper::shot(png, &page.url));
        }
        let (url, height) = (page.url.clone(), if whole { tall } else { self.height });
        let again = self.fetch(&url, page.local, "null", Some(height), LOADING_AGAIN)?;
        if again.url != url {
            return Err("The page was at another address when its picture was taken.".into());
        }
        let png = again.png.ok_or("Obscura took no picture.")?;
        Ok(FromHelper::shot(&png, &again.url))
    }

    /// One run of `obscura fetch` on `url`, `script` read on the page, a picture of a window
    /// `picture` pixels tall where one is asked for; what it gave.
    fn fetch(
        &self,
        url: &str,
        local: bool,
        script: &str,
        picture: Option<u32>,
        loading: Duration,
    ) -> Result<Page, String> {
        let file = self.runs.join(PICTURE);
        let _ = std::fs::remove_file(&file);
        let mut args: Vec<std::ffi::OsString> = vec![
            "--user-agent".into(),
            self.user_agent.clone().into(),
            "fetch".into(),
            "--timeout".into(),
            loading.as_secs().to_string().into(),
            "--eval".into(),
            wrap(script).into(),
        ];
        if local {
            args.push("--allow-private-network".into());
        }
        let height = picture.unwrap_or(self.height).to_string();
        if picture.is_some() {
            args.push("--screenshot".into());
            args.push(file.clone().into());
        }
        // (the address last, after `--`: never taken for a flag)
        args.extend(["--".into(), url.into()]);
        let size = [
            ("OBSCURA_SHOT_W", self.width.to_string()),
            ("OBSCURA_SHOT_H", height),
        ];
        let ran = self.run(&args, &size, RUN)?;
        if !ran.status.success() {
            return Err(match said(&ran.log) {
                Some(why) => format!("The page could not be loaded: {why}"),
                None => format!("Obscura ended without a page ({}).", ran.status),
            });
        }
        let read =
            read(&ran.out, picture.is_some()).ok_or("Obscura gave nothing to read of the page.")?;
        if !PAGES.iter().any(|kind| read.kind.contains(kind)) {
            return Err(
                "The address gave no page to read (a download, or nothing to show); nothing of it is kept."
                    .into(),
            );
        }
        let png = match picture {
            Some(_) => Some(std::fs::read(&file).map_err(|_| "Obscura took no picture.")?),
            None => None,
        };
        let _ = std::fs::remove_file(&file);
        Ok(Page {
            url: read.url,
            local,
            value: read.value,
            height: read.height,
            png,
        })
    }

    /// Run Obscura with `args` and the variables `vars`, in the folder of the runs: what it
    /// printed once it ended; killed where it has not within `limit`.
    fn run(
        &self,
        args: &[std::ffi::OsString],
        vars: &[(&str, String)],
        limit: Duration,
    ) -> Result<Ran, String> {
        let mut command = self.folder.command(&self.program);
        notes_web::obscura::clean(&mut command);
        command
            .args(args)
            .envs(vars.iter().map(|(name, value)| (name, value)))
            .current_dir(&self.runs)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = session::spawn(&mut command, false)
            .map_err(|e| format!("Obscura could not be started ({}): {e}", self.program))?;
        let out = child.stdout.take().map(|out| {
            std::thread::spawn(move || {
                let mut bytes = Vec::new();
                let _ = out.take(OUT_MAX).read_to_end(&mut bytes);
                bytes
            })
        });
        let log = child.stderr.take().map(|mut log| {
            std::thread::spawn(move || {
                // (read to its end, so that it never waits on a full pipe; the start kept)
                let (mut kept, mut chunk) = (Vec::new(), [0u8; 8192]);
                while let Ok(n @ 1..) = log.read(&mut chunk) {
                    let room = LOG_MAX.saturating_sub(kept.len()).min(n);
                    kept.extend_from_slice(&chunk[..room]);
                }
                String::from_utf8_lossy(&kept).into_owned()
            })
        });
        let started = Instant::now();
        let status = loop {
            if let Some(status) = child
                .try_wait()
                .map_err(|e| format!("Obscura could not be waited for: {e}"))?
            {
                break status;
            }
            if started.elapsed() >= limit {
                let _ = child.kill();
                let _ = child.wait();
                return Err("Obscura did not end in time.".into());
            }
            std::thread::sleep(Duration::from_millis(5));
        };
        Ok(Ran {
            status,
            out: out.and_then(|t| t.join().ok()).unwrap_or_default(),
            log: log.and_then(|t| t.join().ok()).unwrap_or_default(),
        })
    }
}

/// `script` (a function, called) in the script each run reads the page with: what it gave
/// (or how it failed), and the page's address, kind and height — one JSON text. (Obscura
/// gives `null` for a script that throws and waits for no promise, and where it takes a
/// picture it prints JSON of its own in place of the value: so all of it is in one text
/// that the script makes itself.)
fn wrap(script: &str) -> String {
    // (on lines of their own: a comment at the script's end would take the parenthesis)
    format!(
        "(function () {{
  var value = null, error = null;
  try {{ value = (
{script}
); }} catch (e) {{ error = String(e && e.message || e); }}
  var root = document.documentElement;
  return JSON.stringify({{
    url: String(location.href),
    kind: String(document.contentType || ''),
    height: root ? root.scrollHeight : 0,
    value: value === undefined ? null : value,
    error: error,
  }});
}})()"
    )
}

/// What the wrapped script gave.
struct Given {
    url: String,
    kind: String,
    height: u32,
    value: Result<Value, String>,
}

/// What a run printed, read: the wrapped script's text — as Obscura prints a text, or as
/// the `evaluation` of the JSON it prints where it took a picture.
fn read(out: &[u8], picture: bool) -> Option<Given> {
    let out = std::str::from_utf8(out).ok()?.trim();
    let text = if picture {
        let printed: Value = serde_json::from_str(out).ok()?;
        printed.get("evaluation")?.as_str()?.to_string()
    } else {
        out.to_string()
    };
    let read: Value = serde_json::from_str(&text).ok()?;
    let url = read.get("url")?.as_str()?.to_string();
    let value = match read.get("error").and_then(Value::as_str) {
        Some(error) => Err(error.to_string()),
        None => Ok(read.get("value").cloned().unwrap_or(Value::Null)),
    };
    Some(Given {
        url,
        kind: read.get("kind")?.as_str()?.to_ascii_lowercase(),
        height: read
            .get("height")
            .and_then(Value::as_f64)
            .map_or(0, |h| h.clamp(0.0, u32::MAX as f64) as u32),
        value,
    })
}

/// Why Obscura failed, as it said it (`Error: …`, or a flag it does not know:
/// `error: …`): the first such line.
fn said(log: &str) -> Option<String> {
    log.lines().find_map(|line| {
        let line = line.trim();
        let why = line
            .strip_prefix("Error: ")
            .or_else(|| line.strip_prefix("error: "))?;
        let why = why.trim().trim_end_matches('.');
        (!why.is_empty()).then(|| format!("{why}."))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_run_printed_is_read() {
        let inner = r#"{"url":"https://example.org/","kind":"text/html","height":1200.5,"value":"{\"title\":\"T\"}","error":null}"#;
        let read = super::read(inner.as_bytes(), false).unwrap();
        assert_eq!(
            (read.url.as_str(), read.kind.as_str(), read.height),
            ("https://example.org/", "text/html", 1200)
        );
        assert_eq!(read.value, Ok(Value::String("{\"title\":\"T\"}".into())));
        // with a picture: the text is the `evaluation` of what it printed
        let printed = serde_json::json!({"evaluation": inner, "captureState": {}}).to_string();
        assert_eq!(super::read(printed.as_bytes(), true).unwrap().height, 1200);
        assert!(super::read(inner.as_bytes(), true).is_none());
        let failed = r#"{"url":"https://example.org/","kind":"text/html","height":0,"value":null,"error":"boom"}"#;
        assert_eq!(
            super::read(failed.as_bytes(), false).unwrap().value,
            Err("boom".into())
        );
        for none in ["", "null", "{}", "{\"url\":1}"] {
            assert!(super::read(none.as_bytes(), false).is_none(), "{none}");
        }
    }

    #[test]
    fn why_it_failed_is_its_first_error() {
        let log = "Fetching https://x.test...\n\u{1b}[33m WARN\u{1b}[0m noise\nError: Failed to navigate to https://x.test: dns error\nLocal/private network access is blocked.\n";
        assert_eq!(
            said(log).as_deref(),
            Some("Failed to navigate to https://x.test: dns error.")
        );
        assert_eq!(
            said("error: unexpected argument '--eval' found\n").as_deref(),
            Some("unexpected argument '--eval' found.")
        );
        assert_eq!(said("Fetching…\n"), None);
    }
}
