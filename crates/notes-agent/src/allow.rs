//! What the agent may change without asking. Changes come in kinds, each
//! asked for and allowed on its own — never per file, and never per piece of code. An
//! `edit` is one kind for notes and other files, and one for scripts. What Python does
//! (`run_python`) is told apart by what it changes: notes, other files, scripts, where files
//! are, and whether they are there at all — so that allowing Python to write notes does not
//! allow it to trash them, or to write code.
//!
//! A kind is allowed for a session (until the next one starts), or always for a vault: that
//! is kept in the app's data folder, not in the vault, until the user takes it back.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// A kind of change the agent asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Change {
    /// the `edit` tool on a note or another file: a text replaced, or the file made
    Edit,
    /// the `edit` tool on a script (`.py`): code that is run later, with what a script may do
    EditScript,
    /// Python that makes or changes notes: their text, properties, tasks
    PythonNotes,
    /// Python that makes or changes other files: bases, canvases, folders, a PDF
    PythonFiles,
    /// Python that makes or changes scripts
    PythonScripts,
    /// Python that renames or moves files
    PythonMove,
    /// Python that trashes files, or merges notes
    PythonDelete,
    /// the tools of git that change the repository in the computer: a commit, a file marked
    /// as resolved. Not the giving up of a merge: that is asked for every
    /// time, and is of no kind.
    Git,
    /// the tools of git that talk to the remote: fetch, pull, push
    GitRemote,
    /// `web_search`: a query sent to a search engine
    WebSearch,
    /// `web_fetch`: a page of the web opened. Allowed, it holds for the addresses the user
    /// typed in the session or a result of the session held; any other one is asked for
    /// every time.
    WebFetch,
}

impl Change {
    /// All of them, in the order the settings list them.
    pub const ALL: [Change; 11] = [
        Change::Edit,
        Change::EditScript,
        Change::PythonNotes,
        Change::PythonFiles,
        Change::PythonScripts,
        Change::PythonMove,
        Change::PythonDelete,
        Change::Git,
        Change::GitRemote,
        Change::WebSearch,
        Change::WebFetch,
    ];

    /// Whether it can be allowed for good in a vault (`Answer::AllowAlways`). Not what
    /// talks to the remote: a push shows the user's commits to others and cannot be taken
    /// back, so it is allowed for a session at most — where "always" is answered, that is
    /// what it comes to. Nor what reaches the web: a page can tell the model to put text
    /// of the vault into an address, and an "always" would let that go unasked for good.
    pub fn lasting(&self) -> bool {
        !matches!(
            self,
            Change::GitRemote | Change::WebSearch | Change::WebFetch
        )
    }

    /// The kinds of what Python does, as the sandbox names them (`notes_script::Ask`).
    pub(crate) const PYTHON: [(notes_script::Ask, Change); 5] = [
        (notes_script::Ask::Notes, Change::PythonNotes),
        (notes_script::Ask::Files, Change::PythonFiles),
        (notes_script::Ask::Scripts, Change::PythonScripts),
        (notes_script::Ask::Move, Change::PythonMove),
        (notes_script::Ask::Delete, Change::PythonDelete),
    ];

    pub(crate) fn of(kind: notes_script::Ask) -> Change {
        Self::PYTHON
            .iter()
            .find(|(k, _)| *k == kind)
            .map_or(Change::PythonDelete, |(_, c)| *c)
    }

    /// What it is, as the user is asked for it and as the settings name it.
    pub fn label(&self) -> &'static str {
        notes_core::i18n::tr(match self {
            Change::Edit => "edit notes and files",
            Change::EditScript => "edit scripts",
            Change::PythonNotes => "create or change notes",
            Change::PythonFiles => "create or change other files (bases, canvases, folders)",
            Change::PythonScripts => "create or change scripts",
            Change::PythonMove => "rename or move files",
            Change::PythonDelete => "trash or merge files",
            Change::Git => "commit, and mark conflicts as resolved",
            Change::GitRemote => "fetch, pull and push",
            Change::WebSearch => "search the web",
            Change::WebFetch => "open web pages",
        })
    }
}

pub use notes_core::agent::Answer;

/// The file in the app's data folder that keeps what is always allowed, by vault.
const FILE: &str = "agent-allowed.json";

/// What is allowed now.
#[derive(Default)]
pub struct Allowed {
    /// the vault `always` was read for
    vault: Option<PathBuf>,
    session: Vec<Change>,
    /// what the file held for the vault when it was last read (`seen`): another running
    /// app changes the file too, so this is read again when the file is another one
    always: Vec<Change>,
    /// the very bytes of the file `always` was read from (none: no file that can be read).
    /// What the file is told apart by is what was read of it, never something asked of the
    /// file system at another moment than the reading: no write of another app falls between.
    seen: Option<Vec<u8>>,
    /// `always` was read for `vault` (not yet: a vault that was just opened)
    always_read: bool,
    /// `always` was asked for since this was last looked at: something shows it (the
    /// settings), and it is kept current while that is so (`shown`)
    shown: std::cell::Cell<bool>,
}

// How often the file was read, on this thread: for tests.
#[cfg(any(test, feature = "test-hooks"))]
thread_local! {
    pub static READS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

// Called once where `set_always` has written the file and not yet taken in what it wrote:
// for a test, which lets another running app write at that moment.
#[cfg(test)]
thread_local! {
    static WRITTEN: std::cell::Cell<Option<Box<dyn FnOnce()>>> = const { std::cell::Cell::new(None) };
}

impl Allowed {
    /// Changes of this kind are made without asking.
    pub fn has(&self, kind: Change) -> bool {
        self.session.contains(&kind) || self.always.contains(&kind)
    }

    /// The kinds that are always allowed in the open vault: what the settings list.
    pub fn always(&self) -> &[Change] {
        self.shown.set(true);
        &self.always
    }

    /// `always` was asked for since this was last asked: what shows it wants it current.
    pub(crate) fn shown(&self) -> bool {
        self.shown.take()
    }

    /// The open vault is `vault`, as `follow` takes it, but the file is read only where the
    /// vault is another one than before: what is asked with every frame, which reads no
    /// file while nothing changes. What another running app wrote meanwhile is taken in by
    /// `follow`, before anything is done on the strength of `has`.
    pub(crate) fn at(&mut self, vault: Option<&Path>) {
        if self.vault.as_deref() != vault || !self.always_read {
            self.follow(vault);
        }
    }

    /// The open vault is `vault`: what is always allowed in it is read, where it is another
    /// one than before (and nothing allowed for the session in the last one holds in it), or
    /// the file was written since — by this app or by another one that runs: what was taken
    /// back there is not allowed here either. Asked before anything is done on the strength
    /// of `has`, and while what is always allowed is shown; not with every frame (`at`): it
    /// reads the file. A file that cannot be read allows nothing: the user is asked.
    pub(crate) fn follow(&mut self, vault: Option<&Path>) {
        if self.vault.as_deref() != vault {
            *self = Allowed {
                vault: vault.map(Path::to_path_buf),
                ..Allowed::default()
            };
        } else if self.vault.is_none() {
            return;
        }
        #[cfg(any(test, feature = "test-hooks"))]
        READS.set(READS.get() + 1);
        let now = path().ok().and_then(|p| std::fs::read(p).ok());
        if self.always_read && now == self.seen {
            return;
        }
        self.always = vault
            .zip(now.as_deref())
            .and_then(|(v, bytes)| parsed(bytes).ok()?.remove(&key(v)))
            .unwrap_or_default();
        // (a kind that is never allowed for good allows nothing, whatever the file says:
        // it is not written by the app, and one written by hand is not gone by)
        self.always.retain(Change::lasting);
        (self.seen, self.always_read) = (now, true);
    }

    /// A new session: nothing is allowed for the session any more.
    pub(crate) fn new_session(&mut self) {
        self.session.clear();
    }

    pub(crate) fn allow_session(&mut self, kind: Change) {
        if !self.session.contains(&kind) {
            self.session.push(kind);
        }
    }

    /// `kind` is always allowed in the open vault from now on (`on`), or no longer: this one
    /// kind is changed in what the file holds at this moment, which no other running app
    /// writes meanwhile (`notes_core::settings::lock_held`) — what another one allowed or
    /// took back since the file was read here stays as that one left it, for this vault and
    /// for every other. Why it could not be kept, where it could not (also a file that is
    /// there and cannot be read: it is not replaced by a guess; and a file system that
    /// gives no locks: nothing is written there, since what another app took back could be
    /// written again): it holds here all the same, until the app ends or the file is
    /// written again.
    pub(crate) fn set_always(&mut self, kind: Change, on: bool) -> std::io::Result<()> {
        // (what is never allowed for good: for this session, and nothing is written)
        if on && !kind.lasting() {
            self.allow_session(kind);
            return Ok(());
        }
        let Some(vault) = &self.vault else {
            return Ok(());
        };
        match update(&key(vault), kind, on) {
            Ok((now, written)) => {
                #[cfg(test)]
                if let Some(then) = WRITTEN.take() {
                    then();
                }
                // what was written, not what the file holds by now: a file another app wrote
                // since is another one than `seen`, and read at the next `follow`
                (self.always, self.seen) = (now, Some(written));
                Ok(())
            }
            Err(e) => {
                self.always.retain(|k| *k != kind);
                if on {
                    self.always.push(kind);
                    self.always.sort();
                }
                Err(e)
            }
        }
    }
}

/// How a vault is named in the file: by its path, as text that is of this path alone.
fn key(vault: &Path) -> String {
    notes_core::paths::path_key(vault)
}

fn path() -> std::io::Result<PathBuf> {
    Ok(notes_core::settings::data_dir()
        .ok_or_else(|| std::io::Error::other("the app has no data folder"))?
        .join(FILE))
}

/// What the file holds, by vault; nothing where there is no file. An error for a file that
/// is there and cannot be read, or holds something else: that is not “nothing is allowed”
/// to whoever would write the file anew.
fn stored() -> std::io::Result<BTreeMap<String, Vec<Change>>> {
    match std::fs::read(path()?) {
        Ok(bytes) => parsed(&bytes),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(BTreeMap::new()),
        Err(e) => Err(e),
    }
}

fn parsed(bytes: &[u8]) -> std::io::Result<BTreeMap<String, Vec<Change>>> {
    serde_json::from_slice(bytes).map_err(|e| {
        std::io::Error::other(format!(
            "{FILE} could not be read ({e}); it is left as it is"
        ))
    })
}

/// Read the file, allow `kind` for the vault named `key` or take that back, and write it:
/// all of it while no other running app does the same. What is always allowed there now,
/// and the file as it was written.
fn update(key: &str, kind: Change, on: bool) -> std::io::Result<(Vec<Change>, Vec<u8>)> {
    let path = path()?;
    let dir = path.parent().unwrap_or(Path::new(""));
    std::fs::create_dir_all(dir)?;
    // ponytail: waits on the thread of the app while another one writes, which takes a moment
    // (a lock that is really held, or nothing is written: read and written back without
    // one, a kind another app took back meanwhile would be allowed again)
    let _lock = notes_core::settings::lock_held(dir)?;
    let mut all = stored()?;
    // what an earlier version kept under a name that more than one vault has is of no one
    // of them (`notes_core::paths::path_key`): each is asked anew, and the record goes
    all.retain(|k, _| !notes_core::paths::ambiguous_key(k));
    let mut now = all.remove(key).unwrap_or_default();
    now.retain(|k| *k != kind && k.lasting());
    if on {
        now.push(kind);
        now.sort();
    }
    if !now.is_empty() {
        all.insert(key.to_string(), now.clone());
    }
    let text = serde_json::to_string_pretty(&all).map_err(std::io::Error::other)? + "\n";
    notes_core::fs::write_replacing(&path, text.as_bytes())?;
    Ok((now, text.into_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use notes_core::test_hooks::DATA_DIR;

    /// What is allowed for a session ends with it; what is always allowed is kept by vault,
    /// outside the vault, and can be taken back.
    #[test]
    fn what_is_allowed_is_kept_by_kind_session_and_vault() {
        let dir = notes_core::test_hooks::temp_dir()
            .join(format!("nv-agent-allow-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        DATA_DIR.set(Some(dir.clone()));
        let (a, b) = (dir.join("A"), dir.join("B"));

        let mut allowed = Allowed::default();
        allowed.follow(Some(&a));
        assert!(Change::ALL.iter().all(|k| !allowed.has(*k)));
        allowed.allow_session(Change::Edit);
        allowed.set_always(Change::PythonNotes, true).unwrap();
        assert!(
            allowed.has(Change::Edit)
                && allowed.has(Change::PythonNotes)
                && !allowed.has(Change::PythonDelete)
        );
        allowed.new_session();
        assert!(!allowed.has(Change::Edit) && allowed.has(Change::PythonNotes));

        // another vault: nothing of it; and the first one again, as another run of the app finds it
        allowed.allow_session(Change::PythonDelete);
        allowed.follow(Some(&b));
        assert!(Change::ALL.iter().all(|k| !allowed.has(*k)));
        let mut later = Allowed::default();
        later.follow(Some(&a));
        assert_eq!(later.always(), [Change::PythonNotes]);
        assert!(!later.has(Change::PythonDelete));
        assert_eq!(
            std::fs::read_to_string(dir.join(FILE))
                .unwrap()
                .matches("python_notes")
                .count(),
            1
        );

        // what talks to the remote is never allowed for good: for the session, and
        // nothing of it is written
        let file = std::fs::read_to_string(dir.join(FILE)).unwrap();
        later.set_always(Change::GitRemote, true).unwrap();
        later.set_always(Change::Git, true).unwrap();
        assert!(
            later.has(Change::GitRemote) && later.always() == [Change::PythonNotes, Change::Git]
        );
        assert!(
            !std::fs::read_to_string(dir.join(FILE))
                .unwrap()
                .contains("git_remote")
                && file != std::fs::read_to_string(dir.join(FILE)).unwrap()
        );
        later.new_session();
        assert!(!later.has(Change::GitRemote) && later.has(Change::Git));
        later.set_always(Change::Git, false).unwrap();

        // (nor is it gone by where a file says so that was written by hand: it allows
        // nothing, and goes with the next thing that is written)
        let by_hand = serde_json::json!({key(&a): ["python_notes", "git_remote"]}).to_string();
        std::fs::write(dir.join(FILE), &by_hand).unwrap();
        let mut read = Allowed::default();
        read.follow(Some(&a));
        assert!(read.always() == [Change::PythonNotes] && !read.has(Change::GitRemote));
        read.set_always(Change::Edit, true).unwrap();
        assert!(
            !std::fs::read_to_string(dir.join(FILE))
                .unwrap()
                .contains("git_remote")
        );
        read.set_always(Change::Edit, false).unwrap();
        later.follow(Some(&a));

        // taken back
        later.set_always(Change::PythonNotes, false).unwrap();
        let mut last = Allowed::default();
        last.follow(Some(&a));
        assert!(
            last.always().is_empty()
                && !std::fs::read_to_string(dir.join(FILE))
                    .unwrap()
                    .contains("python")
        );
        DATA_DIR.set(None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A data folder of the test's own, gone again at its end.
    struct Data(PathBuf);

    impl Data {
        fn new(name: &str) -> Data {
            let dir = notes_core::test_hooks::temp_dir()
                .join(format!("nv-agent-allow-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            DATA_DIR.set(Some(dir.clone()));
            Data(dir)
        }

        fn file(&self) -> String {
            std::fs::read_to_string(self.0.join(FILE)).unwrap_or_default()
        }
    }

    impl Drop for Data {
        fn drop(&mut self) {
            DATA_DIR.set(None);
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn following(vault: &Path) -> Allowed {
        let mut allowed = Allowed::default();
        allowed.follow(Some(vault));
        allowed
    }

    /// Two apps that run on the same data folder (the GUI and the TUI): what one takes back
    /// is not written again by the other from what it read before, and is not allowed there
    /// any more once it looks; what each changes for another vault stays too.
    #[test]
    fn two_running_apps_change_what_is_allowed_one_after_the_other() {
        let data = Data::new("two");
        let (a, b) = (data.0.join("A"), data.0.join("B"));
        let (mut gui, mut tui) = (following(&a), following(&a));
        gui.set_always(Change::Edit, true).unwrap();
        tui.follow(Some(&a));
        assert!(tui.has(Change::Edit), "allowed in one: seen by the other");

        // taken back in one, and something else allowed in the other, which did not look since
        gui.set_always(Change::Edit, false).unwrap();
        tui.set_always(Change::PythonNotes, true).unwrap();
        assert_eq!(
            tui.always(),
            [Change::PythonNotes],
            "what was taken back is not written again"
        );
        assert!(!data.file().contains("\"edit\""), "{}", data.file());
        gui.follow(Some(&a));
        assert_eq!(gui.always(), [Change::PythonNotes]);
        assert_eq!(
            following(&a).always(),
            [Change::PythonNotes],
            "as another run finds it"
        );

        // taken back while the other still holds it: not allowed there once it looks, which
        // it does before it does anything on the strength of it (`Agent::take_in`)
        gui.set_always(Change::PythonNotes, false).unwrap();
        assert!(tui.has(Change::PythonNotes));
        tui.follow(Some(&a));
        assert!(
            !tui.has(Change::PythonNotes)
                && !data.0.join(FILE).metadata().is_ok_and(|m| m.len() > 4)
        );

        // each in a vault of its own: both stay
        tui.follow(Some(&b));
        gui.set_always(Change::Edit, true).unwrap();
        tui.set_always(Change::PythonMove, true).unwrap();
        gui.set_always(Change::EditScript, true).unwrap();
        assert_eq!(
            (following(&a).always(), following(&b).always()),
            (
                [Change::Edit, Change::EditScript].as_slice(),
                [Change::PythonMove].as_slice()
            )
        );
    }

    /// What one app takes back at the very moment another has written the file, and not yet
    /// taken in what it wrote, is not allowed in that one either once it looks: the file it
    /// holds is the one it wrote, not whatever stands there afterwards.
    #[test]
    fn what_is_taken_back_right_after_a_write_is_seen_at_the_next_look() {
        let data = Data::new("gap");
        let a = data.0.join("A");
        let mut gui = following(&a);
        gui.set_always(Change::PythonNotes, true).unwrap();
        let other = a.clone();
        // (the other app's write is as long as this one's, and falls within the same instant)
        WRITTEN.set(Some(Box::new(move || {
            let mut tui = following(&other);
            tui.set_always(Change::PythonNotes, false).unwrap();
            tui.set_always(Change::PythonFiles, true).unwrap();
        })));
        gui.set_always(Change::Edit, true).unwrap();
        gui.follow(Some(&a));
        assert_eq!(
            gui.always(),
            [Change::Edit, Change::PythonFiles],
            "{}",
            data.file()
        );
        assert!(
            !gui.has(Change::PythonNotes),
            "what was taken back allows nothing"
        );
    }

    /// What an earlier version kept for a vault whose path is text is found, whatever
    /// characters that text has: it was kept by that very text.
    #[test]
    fn a_vault_with_an_odd_name_keeps_what_was_kept_for_it() {
        use crate::store;
        let data = Data::new("legacy");
        let vault = data.0.join("My\tvault\n%1 ünï");
        let text = vault.to_str().unwrap();
        assert_eq!(key(&vault), text);
        let hash = text.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| {
            (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3)
        });
        let dir = data.0.join("agent-sessions").join(format!("{hash:016x}"));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("20260101-000000-1.json"),
            r#"{"id":"20260101-000000-1","title":"Old","updated":1}"#,
        )
        .unwrap();
        std::fs::write(
            data.0.join(FILE),
            serde_json::json!({text: ["edit"]}).to_string(),
        )
        .unwrap();

        let mut allowed = following(&vault);
        assert_eq!(allowed.always(), [Change::Edit]);
        assert_eq!(
            store::list(&vault)
                .iter()
                .map(|s| s.title.as_str())
                .collect::<Vec<_>>(),
            ["Old"]
        );
        assert!(store::load(&vault, "20260101-000000-1").is_some());
        // and it stays under that name when it is changed
        allowed.set_always(Change::PythonMove, true).unwrap();
        let now: BTreeMap<String, Vec<Change>> = serde_json::from_str(&data.file()).unwrap();
        assert_eq!(
            now.get(text).map(Vec::as_slice),
            Some([Change::Edit, Change::PythonMove].as_slice()),
            "{now:?}"
        );
    }

    /// On a file system that gives no locks nothing is written: two apps that read the file
    /// and write it back at once would bring back what one of them took away. The user is
    /// told why, the file keeps its bytes, and the change holds here until the app ends.
    #[test]
    fn without_a_lock_what_is_always_allowed_is_not_written() {
        let data = Data::new("lockless");
        let a = data.0.join("A");
        let mut allowed = following(&a);
        allowed.set_always(Change::Edit, true).unwrap();
        let before = data.file();
        assert!(before.contains("\"edit\""));

        notes_core::test_hooks::NO_LOCKS.set(true);
        let granted = allowed.set_always(Change::PythonNotes, true);
        let taken_back = allowed.set_always(Change::Edit, false);
        notes_core::test_hooks::NO_LOCKS.set(false);
        for failed in [granted, taken_back] {
            let why = failed.unwrap_err();
            assert!(
                why.kind() == std::io::ErrorKind::Unsupported
                    && why.to_string().contains("no locks"),
                "{why}"
            );
        }
        assert_eq!(data.file(), before, "not a byte of it is written");
        assert!(
            allowed.has(Change::PythonNotes) && !allowed.has(Change::Edit),
            "it holds here all the same"
        );
        assert_eq!(following(&a).always(), [Change::Edit], "and nowhere else");
        // with locks again it is written as ever
        allowed.set_always(Change::PythonNotes, true).unwrap();
        assert_eq!(following(&a).always(), [Change::Edit, Change::PythonNotes]);
    }

    /// A file that cannot be read is not an empty one: it allows nothing, and is not written
    /// over by what one app holds.
    #[test]
    fn a_file_that_cannot_be_read_allows_nothing_and_is_left_as_it_is() {
        let data = Data::new("damaged");
        let a = data.0.join("A");
        let mut allowed = following(&a);
        assert!(allowed.always().is_empty(), "no file: nothing is allowed");
        allowed.set_always(Change::Edit, true).unwrap();
        std::fs::write(data.0.join(FILE), "{ damaged").unwrap();
        allowed.follow(Some(&a));
        assert!(!allowed.has(Change::Edit), "the user is asked");
        let why = allowed
            .set_always(Change::PythonNotes, true)
            .unwrap_err()
            .to_string();
        assert!(why.contains(FILE), "{why}");
        assert_eq!(data.file(), "{ damaged");
        assert!(
            allowed.has(Change::PythonNotes),
            "it holds here all the same"
        );
    }

    /// Two folders whose names differ in bytes that are no text only are two vaults: neither
    /// has what is always allowed in the other, nor its sessions. What an earlier version
    /// kept for such a folder, by a text that both have, is no one's: asked anew, not listed.
    /// A vault with an ordinary path finds what was kept for it.
    #[cfg(unix)]
    #[test]
    fn vaults_are_told_apart_by_their_paths_not_by_how_those_read() {
        use crate::store::{self, Saved};
        use std::os::unix::ffi::OsStrExt as _;
        let data = Data::new("native");
        let native = |name: &[u8]| data.0.join(std::ffi::OsStr::from_bytes(name));
        // (two that read the same, the folder that is really called so, and an ordinary one)
        let (a, b, literal, plain) = (
            native(b"v\xff"),
            native(b"v\xfe"),
            data.0.join("v\u{FFFD}"),
            data.0.join("plain"),
        );
        assert_eq!(a.to_string_lossy(), b.to_string_lossy());
        assert_eq!(a.to_string_lossy(), literal.to_string_lossy());

        // what an earlier version kept: by the text of the path
        let old_dir = |vault: &Path| {
            let hash = vault
                .to_string_lossy()
                .bytes()
                .fold(0xcbf2_9ce4_8422_2325u64, |h, b| {
                    (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3)
                });
            data.0.join("agent-sessions").join(format!("{hash:016x}"))
        };
        for vault in [&a, &plain] {
            std::fs::create_dir_all(old_dir(vault)).unwrap();
            std::fs::write(
                old_dir(vault).join("20260101-000000-1.json"),
                r#"{"id":"20260101-000000-1","title":"Old","updated":1}"#,
            )
            .unwrap();
        }
        let old = serde_json::json!({a.to_string_lossy(): ["edit"], plain.to_string_lossy(): ["python_notes"]});
        std::fs::write(data.0.join(FILE), old.to_string()).unwrap();

        // the ordinary vault has its own; none of the three has what could be another's
        assert_eq!(following(&plain).always(), [Change::PythonNotes]);
        assert_eq!(
            store::list(&plain)
                .iter()
                .map(|s| s.title.as_str())
                .collect::<Vec<_>>(),
            ["Old"]
        );
        for vault in [&a, &b, &literal] {
            assert!(following(vault).always().is_empty(), "asked anew");
            assert!(
                store::list(vault).is_empty() && store::load(vault, "20260101-000000-1").is_none(),
                "nothing opens by itself"
            );
        }

        // each from now on its own, also after the app is started again
        following(&a).set_always(Change::Edit, true).unwrap();
        following(&literal)
            .set_always(Change::PythonMove, true)
            .unwrap();
        store::save(
            &a,
            &Saved {
                id: "20260202-000000-1".into(),
                title: "Of a".into(),
                ..Saved::default()
            },
        )
        .unwrap();
        store::save(
            &literal,
            &Saved {
                id: "20260202-000000-2".into(),
                title: "Of the literal one".into(),
                ..Saved::default()
            },
        )
        .unwrap();
        assert_eq!(
            (
                following(&a).always(),
                following(&b).always(),
                following(&literal).always()
            ),
            (
                [Change::Edit].as_slice(),
                [].as_slice(),
                [Change::PythonMove].as_slice()
            )
        );
        let titles = |vault: &Path| {
            store::list(vault)
                .into_iter()
                .map(|s| s.title)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            (titles(&a), titles(&b), titles(&literal)),
            (
                vec!["Of a".to_string()],
                vec![],
                vec!["Of the literal one".to_string()]
            )
        );
        assert_eq!(following(&plain).always(), [Change::PythonNotes]);
        // the record that was no one's is gone with the first change
        let now: BTreeMap<String, Vec<Change>> = serde_json::from_str(&data.file()).unwrap();
        assert_eq!(now.len(), 3, "{now:?}");
        assert!(!now.contains_key(a.to_string_lossy().as_ref()));
    }
}
