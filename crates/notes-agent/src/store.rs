//! The sessions of the agent, kept: one JSON file each, in the app's data folder, by vault.
//! Not in the vault: a vault that is synced or shared carries no
//! conversations unasked. A session goes into the vault only when the user saves it as a
//! note. The key of the endpoint is no part of a session.
use crate::{Item, Usage};
use rig_core::completion::Message;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// The folder of the data folder the sessions are in, a folder for each vault.
const FOLDER: &str = "agent-sessions";

/// A session as its file holds it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Saved {
    pub id: String,
    pub title: String,
    /// when it was last added to, in milliseconds since 1970: the newest is the one a vault
    /// opens with
    pub updated: u64,
    /// the model it asks, where that is another than the endpoint's
    pub model: Option<String>,
    pub items: Vec<Item>,
    pub history: Vec<Message>,
    /// where each message of the user begins: its place in `items`, and how long `history`
    /// was before it
    pub marks: Vec<(usize, usize)>,
    pub usage: Usage,
    /// what was said before the turns that are kept, where older ones were summarised
    pub summary: Option<String>,
    /// about how many tokens of the model's context it fills
    pub context: u64,
}

/// A session as a list of them names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    pub id: String,
    pub title: String,
    pub updated: u64,
}

/// The folder the sessions of the vault at `vault` are in: named by the vault's path, as a
/// number that is the same for the same path on every run (FNV-1a). The path is taken as the
/// text that is of it alone (`notes_core::paths::path_key`, as the grants of a vault are
/// kept by: `crate::allow`), which is its own text for nearly every path: what an earlier
/// version kept is found. That version named the folder by the lossy text of the path, the
/// same one for every path that differs in bytes that are no text only: what it kept for
/// such a path may be another vault's, and is neither listed nor opened for any (it stays
/// where it is).
fn dir(vault: &Path) -> Option<PathBuf> {
    let hash = notes_core::paths::path_key(vault)
        .bytes()
        .fold(0xcbf2_9ce4_8422_2325u64, |h, b| {
            (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3)
        });
    Some(
        notes_core::settings::data_dir()?
            .join(FOLDER)
            .join(format!("{hash:016x}")),
    )
}

/// The file of the session `id`: none where the id is no name of ours (it is a file name).
fn file(vault: &Path, id: &str) -> Option<PathBuf> {
    let plain = !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    plain
        .then(|| dir(vault).map(|d| d.join(format!("{id}.json"))))
        .flatten()
}

/// The folder of the pictures of web pages the session `id` gave its model, beside its
/// file (`<id>-shots`): gone with it.
fn shots(vault: &Path, id: &str) -> Option<PathBuf> {
    let file = file(vault, id)?;
    Some(file.with_file_name(format!("{id}-shots")))
}

/// Keep `picture`, which a tool of the session `id` gave, to be shown: the name it is kept
/// by (`shot`). A name is never given twice in a session — a frontend may hold a picture by
/// its file in a cache: the folder notes the last number given (`given`).
pub(crate) fn keep_shot(
    vault: &Path,
    id: &str,
    picture: &notes_core::web::Picture,
) -> std::io::Result<String> {
    let dir = shots(vault, id)
        .ok_or_else(|| std::io::Error::other("the session has no name to keep it by"))?;
    std::fs::create_dir_all(&dir)?;
    let ext = if picture.mime == "image/jpeg" {
        "jpg"
    } else {
        "png"
    };
    let given = dir.join("given");
    let last = std::fs::read_to_string(&given)
        .ok()
        .and_then(|n| n.trim().parse::<u64>().ok())
        .unwrap_or(0);
    let n = last + 1;
    notes_core::fs::write_replacing(&given, n.to_string().as_bytes())?;
    let name = format!("{n}.{ext}");
    notes_core::fs::write_replacing(&dir.join(&name), &picture.bytes)?;
    Ok(name)
}

/// The picture kept as `name` for the session `id` is kept no longer (the tool that gave
/// it was taken out of the session).
pub(crate) fn drop_shot(vault: &Path, id: &str, name: &str) {
    if let Some(file) = shot(vault, id, name) {
        let _ = std::fs::remove_file(file);
    }
}

/// The file of the picture kept as `name` for the session `id`: none where the name is no
/// name `keep_shot` gives.
pub(crate) fn shot(vault: &Path, id: &str, name: &str) -> Option<PathBuf> {
    let (at, ext) = name.split_once('.')?;
    let ours =
        !at.is_empty() && at.bytes().all(|b| b.is_ascii_digit()) && ["png", "jpg"].contains(&ext);
    ours.then(|| shots(vault, id).map(|d| d.join(name)))
        .flatten()
}

/// A name for a new session: the time it starts at, which also sorts them.
pub(crate) fn new_id() -> String {
    notes_core::clock::now()
        .strftime("%Y%m%d-%H%M%S-%f")
        .to_string()
}

/// What a list of the sessions reads of each file: the text of a session is not built for it.
#[derive(Default, Deserialize)]
#[serde(default)]
struct Head {
    title: String,
    updated: u64,
}

// How often the sessions of a vault were listed, on this thread: for tests.
#[cfg(any(test, feature = "test-hooks"))]
thread_local! {
    pub static LISTED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

pub(crate) fn load(vault: &Path, id: &str) -> Option<Saved> {
    serde_json::from_str(&std::fs::read_to_string(file(vault, id)?).ok()?).ok()
}

/// Keep `session` in its file, whole. Two apps that run on the same data folder (the window
/// and the terminal) and hold the same session write over each other: the last one wins.
pub(crate) fn save(vault: &Path, session: &Saved) -> std::io::Result<()> {
    let path = file(vault, &session.id)
        .ok_or_else(|| std::io::Error::other("the session has no name to keep it by"))?;
    std::fs::create_dir_all(path.parent().unwrap_or(Path::new("")))?;
    let text = serde_json::to_string(session).map_err(std::io::Error::other)?;
    notes_core::fs::write_replacing(&path, text.as_bytes())
}

/// The session `id` is kept no longer, nor the pictures it gave its model.
pub fn delete(vault: &Path, id: &str) -> std::io::Result<()> {
    // (one that was never kept is not kept either)
    let gone = |done: std::io::Result<()>| match done {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    };
    if let Some(dir) = shots(vault, id) {
        gone(std::fs::remove_dir_all(dir))?;
    }
    file(vault, id).map_or(Ok(()), |f| gone(std::fs::remove_file(f)))
}

/// The session `id` is called `title` from now on.
pub fn rename(vault: &Path, id: &str, title: &str) -> std::io::Result<()> {
    let Some(mut session) = load(vault, id) else {
        return Ok(());
    };
    session.title = title.trim().to_string();
    save(vault, &session)
}

/// The sessions kept for the vault at `vault`, the one added to last first.
pub fn list(vault: &Path) -> Vec<Listed> {
    #[cfg(any(test, feature = "test-hooks"))]
    LISTED.with(|n| n.set(n.get() + 1));
    let Some(entries) = dir(vault).and_then(|d| std::fs::read_dir(d).ok()) else {
        return vec![];
    };
    // ponytail: each file is still read whole for its two fields; an index file if lists get slow
    let mut found: Vec<Listed> = entries
        .flatten()
        .filter_map(|e| {
            let id = e
                .path()
                .extension()
                .is_some_and(|x| x == "json")
                .then(|| {
                    e.path()
                        .file_stem()
                        .map(|s| s.to_string_lossy().into_owned())
                })??;
            let s: Head = serde_json::from_reader(std::io::BufReader::new(
                std::fs::File::open(file(vault, &id)?).ok()?,
            ))
            .ok()?;
            Some(Listed {
                id,
                title: s.title,
                updated: s.updated,
            })
        })
        .collect();
    found.sort_by(|a, b| b.updated.cmp(&a.updated).then_with(|| b.id.cmp(&a.id)));
    found
}
