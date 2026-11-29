//! Changes made to the vault by other programs show up at once.
//!
//! A watcher thread (the `notify` crate: ReadDirectoryChangesW on Windows, FSEvents on macOS,
//! inotify on Linux) queues the paths that changed; `App::poll_watch` picks them up each frame,
//! lets a burst of events settle, and then reloads what changed. The app's own writes are told
//! apart by content: a file holding what we show, or what we just wrote, is nothing new.
//!
//! A file that is changed on disk while it has unsaved edits here, or right after we saved it,
//! is a conflict: a dialog asks whether to reload it (dropping the edits made here) or to
//! overwrite it (dropping the outside changes). Several files can wait for that answer at
//! once; each is held back from every save until it has its own. A clean note is reloaded in
//! place: the cursor, selection and scroll position of its editor stay where they are.
use super::*;
use notify::Watcher as _;

/// Outside changes within this time of our own save are concurrent edits, not a plain update.
const JUST_SAVED: Duration = Duration::from_secs(2);
/// Wait for a burst of events (truncate + write, copy in chunks) to settle before reading.
const SETTLE: Duration = Duration::from_millis(300);

pub struct Watch {
    _watcher: notify::RecommendedWatcher,
    /// absolute paths reported by the watcher thread
    queue: Arc<Mutex<Vec<PathBuf>>>,
    /// vault-relative paths waiting for their burst of events to settle
    pending: HashMap<PathBuf, Instant>,
    /// The notifications no longer tell what the vault holds: some were dropped, the system
    /// asked for a new look (with or without a path), or the watcher reported an error.
    rescan: Arc<std::sync::atomic::AtomicBool>,
}

/// What the watcher thread does with one report of the system: the paths are queued; a
/// report that names none, asks for a new look or is an error means the whole vault.
fn report(res: notify::Result<notify::Event>, queue: &Mutex<Vec<PathBuf>>, rescan: &std::sync::atomic::AtomicBool) {
    match res {
        Ok(ev) if matches!(ev.kind, notify::EventKind::Access(_)) && !ev.need_rescan() => return,
        Ok(ev) if !ev.need_rescan() && !ev.paths.is_empty() => queue.lock().unwrap().extend(ev.paths),
        _ => rescan.store(true, std::sync::atomic::Ordering::SeqCst),
    }
    sys::wake();
}

impl Watch {
    /// Watch the vault folder recursively; the system's reason when it refuses.
    pub fn new(root: &Path) -> notify::Result<Self> {
        #[cfg(test)]
        if crate::extras::review_tests::DENY_WATCH.get() {
            return Err(notify::Error::generic("no watches left"));
        }
        let queue: Arc<Mutex<Vec<PathBuf>>> = Arc::default();
        let rescan: Arc<std::sync::atomic::AtomicBool> = Arc::default();
        let (q, r) = (queue.clone(), rescan.clone());
        let mut watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| report(res, &q, &r))?;
        watcher.watch(root, notify::RecursiveMode::Recursive)?;
        Ok(Watch { _watcher: watcher, queue, pending: HashMap::new(), rescan })
    }
}

/// What became of a publication (see `Stage::publish`).
pub(crate) enum Published {
    /// the new text is in place
    Done,
    /// nothing was published: the file held something else than expected, or another program
    /// put a file in its place at that moment. What is there is left as it was found.
    Changed,
    /// it could not be done; the file is as it was
    Failed(String),
}

/// One file about to take the place of another: the complete new text, written into a folder
/// of its own next to the target. The folder is made here, under a name no one else has, so
/// nothing that is already there is touched; it goes again with the `Stage`, unless a file
/// that must be kept is still in it.
///
/// A record in the folder says that it is ours and which file it is for, and is locked for as
/// long as this process works with it. A folder that merely has such a name is someone
/// else's; one whose record is locked belongs to a program that is still running; only one
/// whose record can be locked anew was left behind (see `claim`, and `App::recover`).
pub(crate) struct Stage {
    pub(crate) dir: PathBuf,
    at: PathBuf,
    lock: Option<fs::File>,
}

/// The record that a stage folder is ours.
const OWNER: &str = "owner";
/// It names the file the folder is for exactly as the system has the name, byte for byte
/// where the system has bytes for names.
const STAGE_RECORD: &[u8] = b"notesvault stage 2\n";
/// The record of an earlier version: the name as text, U+FFFD for whatever was not UTF-8.
const STAGE_RECORD_TEXT: &[u8] = b"notesvault stage 1\n";

/// A field of a record as it is written: its length, then its bytes. No byte in it (a line
/// break in a file name, say) can be taken for its end.
pub(crate) fn put_field(out: &mut Vec<u8>, bytes: &[u8]) {
    out.extend_from_slice(format!("{}:", bytes.len()).as_bytes());
    out.extend_from_slice(bytes);
    out.push(b'\n');
}

/// The next field of a record, and `rest` behind it. `None` where no whole field stands.
pub(crate) fn take_field<'a>(rest: &mut &'a [u8]) -> Option<&'a [u8]> {
    let colon = rest.iter().take(20).position(|b| *b == b':')?;
    let len: usize = std::str::from_utf8(&rest[..colon]).ok().filter(|d| d.bytes().all(|b| b.is_ascii_digit()))?.parse().ok()?;
    let end = (colon + 1).checked_add(len)?;
    let body = rest.get(colon + 1..end)?;
    if rest.get(end) != Some(&b'\n') {
        return None;
    }
    *rest = &rest[end + 1..];
    Some(body)
}

/// The stage folder of the file `name`: `.name.saving`, or `.name.saving-1` and so on. Only
/// the beginning of a long name goes into it, so that it is a name the file system takes
/// whatever the file is called; which file a folder is for stands in its record.
pub(crate) fn stage_name(name: &str, i: usize) -> String {
    let mut end = name.len().min(200);
    while !name.is_char_boundary(end) {
        end -= 1;
    }
    if i == 0 { format!(".{}.saving", &name[..end]) } else { format!(".{}.saving-{i}", &name[..end]) }
}

/// The number of a stage folder of that name, when it has the name of one.
pub(crate) fn stage_number(dir_name: &str) -> Option<usize> {
    let (name, n) = dir_name.strip_prefix('.')?.rsplit_once(".saving")?;
    if name.is_empty() {
        return None;
    }
    if n.is_empty() { Some(0) } else { n.strip_prefix('-').filter(|d| !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit()))?.parse().ok().filter(|i| *i > 0) }
}

/// Whose a folder with the name of a stage folder is.
pub(crate) enum Claim {
    /// not ours, as far as it says: left alone, whatever is in it
    NotOurs,
    /// ours, and the program that made it is still at work
    Live,
    /// it says it is ours, but whether it was left behind cannot be told (no locks here)
    Unsure,
    /// ours and left behind; it is held through this lock from now on. `true`: of a merge.
    /// The name is the file it is for, in the folder it stands in, as the system has it.
    Ours(fs::File, bool, std::ffi::OsString),
}

/// See `Claim`. Nothing is changed by asking.
pub(crate) fn claim(dir: &Path) -> Claim {
    use std::io::Read as _;
    let Some((dir_name, number)) = dir.file_name().and_then(|n| n.to_str()).and_then(|n| Some((n, stage_number(n)?))) else { return Claim::NotOurs };
    let owner = dir.join(OWNER);
    if !fs::symlink_metadata(&owner).is_ok_and(|m| m.is_file()) {
        return Claim::NotOurs;
    }
    let Ok(mut file) = fs::OpenOptions::new().read(true).write(true).open(&owner) else { return Claim::Unsure };
    // first the lock: where it is held, the record is not ours to read
    let locked = match file.try_lock() {
        Ok(()) => true,
        Err(fs::TryLockError::WouldBlock) => return Claim::Live,
        Err(fs::TryLockError::Error(_)) => false,
    };
    let mut record = vec![];
    if (&mut file).take(4096).read_to_end(&mut record).is_err() {
        return Claim::Unsure;
    }
    match stage_record_target(&record, dir_name, number) {
        None => Claim::NotOurs,
        Some((merge, Some(name))) if locked => Claim::Ours(file, merge, name),
        Some(_) => Claim::Unsure,
    }
}

/// What the record of a stage folder says: whether it is of a merge, and the file it is for.
/// `None` for a record that is not ours or not of this folder. No name where the record is
/// ours but does not say which file it means: one of an earlier version whose name has
/// U+FFFD in it, which that version wrote for every byte that is no text as well as for the
/// character itself. More than one file can have that name; none of them is touched for it.
fn stage_record_target(record: &[u8], dir_name: &str, number: usize) -> Option<(bool, Option<std::ffi::OsString>)> {
    let (mut rest, text) = match record.strip_prefix(STAGE_RECORD) {
        Some(rest) => (rest, false),
        None => (record.strip_prefix(STAGE_RECORD_TEXT)?, true),
    };
    let (kind, of) = (take_field(&mut rest), take_field(&mut rest));
    let merge = match kind {
        Some(b"save") => false,
        Some(b"merge") => true,
        _ => return None,
    };
    // the file it is for, and this folder must be a stage folder of that file: a record that
    // was moved or copied to another folder says nothing about that one
    // And the file is named whole, as one name: not a path, nothing that leads elsewhere.
    // Only the beginning of a long name is in the folder's name, so the rest of it is
    // looked at here.
    let one_name = |n: &PathBuf| {
        let mut parts = n.components();
        matches!((parts.next(), parts.next()), (Some(std::path::Component::Normal(part)), None) if part == n.as_os_str())
    };
    // (the name of an earlier version is text; a new one is whatever the system takes, but
    // no NUL: no file has that in its name)
    let of = of.filter(|n| !n.contains(&0) && (!text || std::str::from_utf8(n).is_ok()))?;
    let name = crate::extras::native_bytes_path(of).filter(one_name).filter(|n| rest.is_empty() && stage_name(&n.to_string_lossy(), number) == dir_name)?;
    // Historical text records may have substituted U+FFFD. Exact wide names carry a distinct prefix.
    let unclear = (text || cfg!(not(unix))) && of.utf8_chunks().any(|c| c.valid().contains('\u{FFFD}'));
    Some((merge, (!unclear).then(|| name.into_os_string())))
}

/// Let go of a stage folder that is held: it goes when nothing but its record is left in it.
/// False when something is: then it stays, record and all.
pub(crate) fn release(dir: &Path, lock: Option<fs::File>) -> bool {
    drop(lock);
    if fs::read_dir(dir).is_ok_and(|entries| entries.count() == 1) {
        let _ = fs::remove_file(dir.join(OWNER));
    }
    fs::remove_dir(dir).is_ok()
}

impl Stage {
    pub(crate) fn new(at: &Path, text: &str) -> std::io::Result<Stage> {
        Self::make(at, text, false)
    }

    /// The stage of a merge: what else belongs to it is put into the folder by the merge.
    pub(crate) fn for_merge(at: &Path, text: &str) -> std::io::Result<Stage> {
        Self::make(at, text, true)
    }

    fn make(at: &Path, text: &str, merge: bool) -> std::io::Result<Stage> {
        use std::io::Write as _;
        #[cfg(test)]
        if crate::extras::review_tests::DENY_STAGE.get() {
            return Err(std::io::ErrorKind::PermissionDenied.into());
        }
        // a link is followed: the file it points at is the one that is replaced
        let at = if fs::symlink_metadata(at).is_ok_and(|m| m.is_symlink()) { fs::canonicalize(at)? } else { at.to_path_buf() };
        // the folder is named after the name as text; the record holds the name itself
        let native = at.file_name().unwrap_or_default().to_os_string();
        let name = native.to_string_lossy().into_owned();
        let taken = |r: &std::io::Result<PathBuf>| matches!(r, Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists);
        // The folder is its owner's alone from the step that makes it: what is staged in it
        // (the new text, of a merge also both notes) may be of a file no one else may read,
        // and takes that file's permissions only when it is published (`sys::keep_meta`).
        let mut private = fs::DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut private, 0o700);
        let dir = (0..).map(|i| at.with_file_name(stage_name(&name, i))).map(|d| private.create(&d).map(|_| d)).find(|r| !taken(r)).unwrap()?;
        let mut stage = Stage { dir, at, lock: None }; // on a failure below the folder goes with it
        let mut record = STAGE_RECORD.to_vec();
        put_field(&mut record, if merge { b"merge" } else { b"save" });
        put_field(&mut record, &crate::extras::native_path_bytes(Path::new(&native)));
        let mut owner = fs::OpenOptions::new().read(true).write(true).create_new(true).open(stage.dir.join(OWNER))?;
        // (a file system without locks: the folder is then left alone and reported if it stays behind)
        let _ = owner.try_lock();
        owner.write_all(&record)?;
        stage.lock = Some(owner);
        fs::write(stage.dir.join("new"), text)?;
        Ok(stage)
    }

    /// `publish_with`, for a file that may be gone by now.
    pub(crate) fn publish(&self, expect: Option<&dyn Fn(&str) -> bool>) -> (Published, Option<PathBuf>) {
        self.publish_with(expect, false)
    }

    /// Put the staged text in the place of the file, which must hold a text that `expect`
    /// accepts (`None`: whatever it holds, as the user decided). A file that is not there is
    /// written anew, unless it `must_exist`: then another program moved it away, and putting
    /// a file there would undo that.
    ///
    /// Another program can write at any moment, also between a comparison and the write
    /// after it. So nothing is compared in place: the file is first moved into the stage
    /// folder, which captures exactly what stood there, and is looked at where no one else
    /// writes by path. Only then the new file takes the free place, and only while that is
    /// still free. A program that held the old file open can still write into it: it is
    /// looked at once more afterwards, and kept when it changed.
    ///
    /// The second value is a version that must not be lost and is still in the stage folder:
    /// one that was written to at that moment, or one that could not go back to its place.
    // ponytail: the path is empty for an instant, and the note becomes a new file (see
    // `sys::keep_meta` for what is carried over). An atomic exchange would do without both:
    // renamex_np(RENAME_SWAP) on macOS, renameat2(RENAME_EXCHANGE) on Linux, ReplaceFileW on Windows.
    pub(crate) fn publish_with(&self, expect: Option<&dyn Fn(&str) -> bool>, must_exist: bool) -> (Published, Option<PathBuf>) {
        use std::io::ErrorKind::{AlreadyExists, InvalidData, NotFound};
        let (new, old, at) = (self.dir.join("new"), self.dir.join("old"), &self.at);
        let at_publication = || {
            #[cfg(test)]
            if let Some(action) = crate::extras::review_tests::AT_PUBLICATION.take() {
                action();
            }
        };
        let place = || {
            at_publication();
            move_new(&new, at)
        };
        // Only a file that could be written where it is gets replaced: not one that is
        // read-only or locked by another program, and not a folder.
        // (Nor a pipe or a device: opening one waits for another program, and so would
        // reading what was displaced.)
        match open_regular(at, fs::OpenOptions::new().write(true), true) {
            Ok(_) => {}
            Err(e) if e.kind() == NotFound && must_exist => return (Published::Changed, None),
            Err(e) if e.kind() == NotFound => {
                return match place() {
                    Ok(()) => (Published::Done, None),
                    Err(e) if e.kind() == AlreadyExists => (Published::Changed, None),
                    Err(e) => (Published::Failed(e.to_string()), None),
                };
            }
            Err(e) => return (Published::Failed(e.to_string()), None),
        }
        match fs::rename(at, &old) {
            Ok(()) => {}
            Err(e) if e.kind() == NotFound && must_exist => return (Published::Changed, None),
            Err(e) => return (Published::Failed(e.to_string()), None),
        }
        // what was displaced: a text that is accepted; without `expect`, any file
        let fits = || match (read_text(&old), expect) {
            (Ok(text), Some(accepts)) => accepts(&text),
            (Ok(_), None) => true,
            (Err(e), None) => e.kind() == InvalidData,
            (Err(_), Some(_)) => false,
        };
        if !fits() {
            return (Published::Changed, put_back(&old, at));
        }
        sys::keep_meta(&old, &new);
        match place() {
            Ok(()) => {}
            // another program put a file there at this very moment: that one stays, and what
            // was displaced is the version it replaced
            Err(e) if e.kind() == AlreadyExists => {
                let late = expect.is_some() && !fits();
                if !late {
                    let _ = fs::remove_file(&old);
                }
                return (Published::Changed, late.then_some(old));
            }
            Err(e) => return (Published::Failed(e.to_string()), put_back(&old, at)),
        }
        #[cfg(test)]
        if let Some(action) = crate::extras::review_tests::AFTER_PUBLICATION.take() { action(); }
        if expect.is_some() && !fits() {
            return (Published::Done, Some(old)); // written to through an open file meanwhile
        }
        let _ = fs::remove_file(&old);
        (Published::Done, None)
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        // Only what was made here is cleared away. A folder that still holds something (a
        // version to keep, what a merge wrote down) stays ours: its record stays with it.
        let _ = fs::remove_file(self.dir.join("new"));
        release(&self.dir, self.lock.take());
    }
}

/// Put a displaced file or folder back in its place, but never over what stands there by
/// now. `None` when it is back; else where it still is.
pub(crate) fn put_back(old: &Path, at: &Path) -> Option<PathBuf> {
    move_new(old, at).is_err().then(|| old.to_path_buf())
}

fn hidden(rel: &Path) -> bool {
    rel.components().any(|c| c.as_os_str().to_string_lossy().starts_with('.'))
}

impl App {
    /// Watch the vault at `dir`, which is being opened or read again. Where the system
    /// refuses, the vault is shown and edited all the same: the user is told why changes
    /// made by other programs do not show up, and how they are read (`error_ui`).
    pub(crate) fn watch_vault(&mut self, dir: &Path) {
        (self.watch, self.watch_error) = match Watch::new(dir) {
            Ok(w) => (Some(w), None),
            Err(e) => (None, Some(crate::i18n::tr("Changes made by other programs do not show up in this vault: the folder could not be watched ({}). View > Force Reload reads the vault again.").replace("{}", &e.to_string()))),
        };
    }

    /// `write_checked` whatever the file holds now, as the tests ask for it.
    #[cfg(test)]
    pub(crate) fn write_vault(&mut self, rel: &Path, text: &str) -> bool {
        self.write_checked(rel, text, false)
    }

    /// Write a file of the vault, remembering the text so the watcher knows the change was ours.
    /// False when it could not be written: the user is told, and nothing counts as saved.
    /// With `guard` only where the file still holds what was last seen of it; a file changed
    /// by another program is a conflict then, and not written. Without it the user has
    /// decided that this text replaces what is there. See `Stage::publish` for how.
    pub(crate) fn write_checked(&mut self, rel: &Path, text: &str, guard: bool) -> bool {
        self.write_over(rel, text, guard, false)
    }

    /// `write_checked`; with `unread` also over a file that could not be read. That is for a
    /// version the user picked to put in its place: the way out when a file went bad.
    pub(crate) fn write_over(&mut self, rel: &Path, text: &str, guard: bool, unread: bool) -> bool {
        let Some(v) = self.vault.clone() else { return false };
        #[cfg(test)]
        if let Some(hook) = crate::extras::review_tests::BEFORE_VAULT_WRITE.get() {
            hook(&v.join(rel));
        }
        let (published, kept) = if !unread && self.unreadable.iter().any(|p| p == rel) {
            (Published::Failed(crate::i18n::tr("it could not be read, so it is left untouched").to_string()), None)
        } else {
            match Stage::new(&v.join(rel), text) {
                Ok(stage) => {
                    let ours = |disk: &str| disk == text || self.is_ours(rel, disk);
                    let (published, kept) = stage.publish(guard.then_some(&ours as &dyn Fn(&str) -> bool));
                    (published, kept.map(|k| self.keep_version(rel, &k))) // before the stage folder goes
                }
                // No stage folder can be made (the directory does not let us): then nothing
                // can be moved out of the way either, and writing over the file where it
                // stands could not keep what another program writes at that moment. The
                // edit stays pending, and the save is tried again.
                Err(e) => (Published::Failed(e.to_string()), None),
            }
        };
        let tr = crate::i18n::tr;
        let changed = || tr("“{}” was changed by another program").replace("{}", &rel_str(rel));
        let kept = kept.map(|k| tr("a version is kept in “{}”").replace("{}", &rel_str(&k)));
        match published {
            Published::Done => {}
            Published::Changed => {
                self.add_conflict(rel); // both versions stay, and the user is asked
                if let Some(kept) = kept {
                    self.error = Some((format!("{}; {kept}", changed()), None));
                }
                return false;
            }
            Published::Failed(e) => {
                let msg = tr("“{}” could not be saved. The changes are kept here and saving is tried again.").replace("{}", &rel_str(rel));
                let why = kept.map_or(e.clone(), |k| format!("{e}; {k}"));
                self.error = Some((format!("{msg} ({why})"), Some(rel.to_path_buf())));
                return false;
            }
        }
        if let Some(kept) = kept {
            // saved, and the version that was written at the same moment is not lost
            self.error = Some((format!("{}; {kept}", changed()), None));
        } else if self.error.as_ref().is_some_and(|(_, p)| p.as_deref() == Some(rel)) {
            self.error = None; // the save that failed went through now
        }
        if let Some(k) = self.known.get_mut(rel) {
            *k = text.to_string();
        }
        self.written.insert(rel.to_path_buf(), (text.to_string(), Instant::now()));
        if self.note(rel).is_some() {
            // the file has another size and time now: the row Bases made of this note before
            // the write (the edit came first, the autosave later) is read anew
            // (a saved .base or canvas gets its row anew when the watcher reports the write:
            // see `outside_change`)
            self.edited(rel);
        }
        true
    }

    /// Give a version that must not be lost a place where it is seen: next to the file at
    /// `rel`, under a name of its own. Where it is now, relative to the vault.
    pub(crate) fn keep_version(&self, rel: &Path, kept: &Path) -> PathBuf {
        let v = self.vault.clone().unwrap_or_default();
        let folder = rel.parent().unwrap_or(Path::new(""));
        let dest = self.spare(rel, "other version");
        if put_back(kept, &v.join(&dest)).is_none() {
            return dest;
        }
        // it stays in the stage folder
        let inside = |p: &Path| p.file_name().map(PathBuf::from).unwrap_or_default();
        folder.join(kept.parent().map(inside).unwrap_or_default()).join(inside(kept))
    }

    /// Whatever failed (a save, a move, creating a note), until the user has seen it. Then,
    /// in its turn, that the vault is not watched: no other message takes its place.
    pub(crate) fn error_ui(&mut self, ctx: &egui::Context, p: &Pal) {
        let Some(msg) = self.shown_error() else { return };
        egui::Area::new(Id::new("error")).anchor(Align2::RIGHT_BOTTOM, [-16.0, -40.0]).order(egui::Order::Foreground).show(ctx, |ui| {
            egui::Frame::new().fill(p.side).stroke(Stroke::new(1.0, p.accent)).corner_radius(8.0).inner_margin(10.0).show(ui, |ui| {
                ui.set_max_width(380.0);
                ui.label(msg);
                ui.add_space(6.0);
                if ui.button("OK").clicked() {
                    self.dismiss_error();
                }
            });
        });
    }

    /// The message `error_ui` shows now.
    pub(crate) fn shown_error(&self) -> Option<String> {
        self.error.as_ref().map(|(msg, _)| msg.clone()).or_else(|| self.watch_error.clone())
    }

    /// The user has seen the message that is shown.
    pub(crate) fn dismiss_error(&mut self) {
        if self.error.take().is_none() {
            self.watch_error = None;
        }
    }

    /// Act on the change notifications the system delivered (once a burst has settled).
    /// The watcher thread wakes the window for each one; nothing here scans the disk.
    pub(crate) fn take_fs_events(&mut self, ctx: &egui::Context) {
        let (Some(w), Some(v)) = (&mut self.watch, self.vault.clone()) else { return };
        let now = Instant::now();
        let mut all = w.rescan.swap(false, std::sync::atomic::Ordering::SeqCst);
        for p in std::mem::take(&mut *w.queue.lock().unwrap()) {
            match p.strip_prefix(&v) {
                // the vault folder itself: which of its files is meant is not told
                Ok(rel) if rel.as_os_str().is_empty() => all = true,
                Ok(rel) if !hidden(rel) => drop(w.pending.insert(rel.to_path_buf(), now)),
                _ => {}
            }
        }
        if all {
            // Every file is looked at again, as when the vault is opened: the single paths
            // that still wait are among them. And every note is read, whatever time and
            // length its file has: what was missed may be a file put in its place with both.
            w.pending.clear();
            // A file saved here a moment ago is asked first, as if its own report had come:
            // another version of it is a conflict, here as there, and not taken silently.
            let just_saved: Vec<PathBuf> = self.written.iter().filter(|(_, (_, at))| at.elapsed() < JUST_SAVED).map(|(rel, _)| rel.clone()).collect();
            for rel in just_saved {
                self.outside_change(&rel, ctx);
            }
            self.reread();
            // ponytail: every attachment is shown anew, changed or not; compare time and
            // length per file if a large vault shows it
            for abs in self.files.iter().map(|f| v.join(f)) {
                media::forget(&abs);
                ctx.forget_image(&format!("file://{}", abs.display()));
            }
            ctx.request_repaint();
            return;
        }
        if w.pending.is_empty() {
            return;
        }
        let due: Vec<PathBuf> = w.pending.iter().filter(|(_, t)| t.elapsed() >= SETTLE).map(|(p, _)| p.clone()).collect();
        for p in &due {
            w.pending.remove(p);
        }
        if !w.pending.is_empty() {
            ctx.request_repaint_after(SETTLE);
        }
        let mut rescan = false;
        for rel in due {
            rescan |= self.outside_change(&rel, ctx);
        }
        if rescan {
            self.rescan();
        }
    }

    /// A path changed on disk. Returns true when the file list must be read again
    /// (something appeared, vanished or was renamed).
    fn outside_change(&mut self, rel: &Path, ctx: &egui::Context) -> bool {
        let Some(v) = self.vault.clone() else { return false };
        let abs = v.join(rel);
        // looked up: the notes by their index, files and folders in their sorted lists
        let listed = |paths: &[PathBuf]| paths.binary_search_by(|p| p.as_path().cmp(rel)).is_ok();
        let folder = listed(&self.folders);
        let known = self.note(rel).is_some() || listed(&self.files) || folder;
        // a folder where a file was listed, or a file where a folder was, is another entry
        if abs.is_dir() {
            return !folder;
        }
        if !abs.is_file() {
            return known;
        }
        if !known || folder {
            return true;
        }
        let s = rel_str(rel).to_lowercase();
        if s.ends_with(".md") {
            let Ok(text) = read_text(&abs) else {
                self.mark_unreadable(rel); // what is there now was never seen: no edit may replace it
                return false;
            };
            self.unreadable.retain(|p| p != rel);
            let Some(n) = self.note(rel) else { return true };
            if n.text == text || self.written.get(rel).is_some_and(|(w, _)| *w == text) || self.seen.get(rel) == Some(&text) {
                self.edited(rel); // the row Bases has of it: its time may be another one
                return false; // our own write, or only the metadata changed: also under a pending edit
            }
            let editing_here = self.dirty.contains_key(rel) || self.written.get(rel).is_some_and(|(_, t)| t.elapsed() < JUST_SAVED);
            if editing_here {
                self.add_conflict(rel);
            } else {
                self.reload_note(rel, text);
            }
        } else {
            if s.ends_with(".canvas") || s.ends_with(".base") {
                self.check_open_file(rel);
            } else {
                // a picture or other attachment: show the new one next time
                media::forget(&abs);
                ctx.forget_image(&format!("file://{}", abs.display()));
                ctx.request_repaint();
            }
            // Bases list it with its size and times, which are other ones now.
            // ponytail: the whole index is read anew for one file that is no note; patch its
            // row in `base_index` if attachments change often
            self.data_gen += 1;
            self.index_touched = None;
        }
        false
    }

    /// Take the new text of a note, keeping the editor as it is. The block being edited in
    /// Live Preview follows its text when that moved.
    pub(crate) fn reload_note(&mut self, rel: &Path, text: String) {
        self.follow_edit(rel, &text);
        if let Some(n) = self.note_mut(rel) {
            n.text = text;
            let shape = n.reparse();
            self.reshaped(shape);
        }
        // what we wrote before is no longer on disk: seeing that text again is an outside change
        self.written.remove(rel);
        self.edited(rel);
        self.dirty.remove(rel);
    }

    /// The block being edited in Live Preview follows its text into `text`, the new text of
    /// the note at `rel`: to the lines it moved to, else it shows what stands in its place.
    pub(crate) fn follow_edit(&mut self, rel: &Path, text: &str) {
        let Some((r, s, c)) = self.live_edit.clone().filter(|(r, ..)| r == rel) else { return };
        let new: Vec<&str> = text.split('\n').collect();
        let block: Vec<&str> = self.edit_buf.split('\n').collect();
        let at = if new.get(s..s + c) == Some(&block[..]) { Some(s) } else { (0..new.len()).find(|&i| new.get(i..i + c) == Some(&block[..])) };
        match at {
            Some(i) => self.live_edit = Some((r, i, c)),
            None if s < new.len() => self.edit_buf = new[s..(s + c).min(new.len())].join("\n"),
            None => self.live_edit = None,
        }
    }

    pub(crate) fn mark_unreadable(&mut self, rel: &Path) {
        if !self.unreadable.iter().any(|p| p == rel) {
            self.unreadable.push(rel.to_path_buf());
        }
    }

    /// True when `disk`, the text a file holds, is what was last seen of it or what the app
    /// last wrote to it: no other program changed it since. (So it is when nothing was seen
    /// of the file yet: there is nothing to compare.)
    pub(crate) fn is_ours(&self, rel: &Path, disk: &str) -> bool {
        let Some(seen) = self.known.get(rel).or_else(|| self.seen.get(rel)) else { return true };
        disk == seen || self.written.get(rel).is_some_and(|(w, _)| w == disk)
    }

    /// The version here and the one on disk differ, and the user has not chosen yet. The one
    /// here counts as unsaved until then: no save writes it, it survives a rescan, and it
    /// becomes a draft when the app is left without an answer.
    pub(crate) fn add_conflict(&mut self, rel: &Path) {
        self.dirty.entry(rel.to_path_buf()).or_insert_with(Instant::now);
        if !self.conflicts.iter().any(|c| c == rel) {
            self.conflicts.push(rel.to_path_buf());
        }
    }

    /// An open canvas or base (only open ones are held in memory) may have changed on disk:
    /// take the new version, or ask when there are changes here as well.
    pub(crate) fn check_open_file(&mut self, rel: &Path) {
        let Some(v) = self.vault.clone() else { return };
        if !self.known.contains_key(rel) {
            return;
        }
        let Ok(text) = read_text(&v.join(rel)) else {
            self.mark_unreadable(rel); // what is there now was never seen: no edit may replace it
            return;
        };
        if self.unreadable.iter().any(|p| p == rel) {
            // It can be read (again). Whether it can be shown and edited is for the text to
            // say, and that is asked before anything else: also of the very text held from
            // before the file went bad, which ends the lock, and of the text that was bad
            // when the file was opened, which does not.
            if !file_reads(rel, &text) {
                return;
            }
            self.unreadable.retain(|p| p != rel);
        }
        if self.known.get(rel) == Some(&text) || self.written.get(rel).is_some_and(|(w, _)| *w == text) {
            return; // our own write, or only the metadata changed
        }
        let editing_here = self.dirty.contains_key(rel) || self.canvases.get(rel).is_some_and(|c| c.dirty) || self.written.get(rel).is_some_and(|(_, t)| t.elapsed() < JUST_SAVED);
        if editing_here {
            self.add_conflict(rel);
        } else {
            self.reload_file(rel, text);
        }
    }

    /// Take the new text of an open canvas or base, keeping its view (pan, zoom, selection).
    /// The changes made here are dropped. Text that is no canvas or base leaves the old one
    /// in memory, marked: it is not shown, and nothing saves it over the new bytes.
    pub(crate) fn reload_file(&mut self, rel: &Path, text: String) {
        let mut readable = true;
        if let Some(view) = self.canvases.get_mut(rel) {
            match canvas_doc(&text) {
                Some(doc) => view.doc = doc,
                None => readable = false,
            }
            view.dirty = false;
        }
        if let Some((b, _)) = self.bases.get_mut(rel) {
            let new = bases::Base::parse(&text);
            if new.error.is_some() {
                readable = false;
            } else {
                *b = new;
            }
        }
        self.unreadable.retain(|p| p != rel);
        if !readable {
            self.unreadable.push(rel.to_path_buf());
        }
        self.written.remove(rel);
        self.dirty.remove(rel);
        self.known.insert(rel.to_path_buf(), text);
    }

    /// Write what is shown here over the version on disk. When that fails the edit stays
    /// pending and is tried again, like any save.
    fn keep_mine(&mut self, rel: &Path) {
        if let Some(view) = self.canvases.get_mut(rel) {
            view.dirty = false;
        }
        self.dirty.entry(rel.to_path_buf()).or_insert_with(Instant::now);
        self.save(rel, false);
    }

    /// Take the version on disk, dropping the changes made here.
    fn take_disk(&mut self, rel: &Path) {
        let Some(v) = self.vault.clone() else { return };
        match read_text(&v.join(rel)) {
            Ok(text) if self.note(rel).is_some() => {
                self.unreadable.retain(|p| p != rel);
                self.reload_note(rel, text);
            }
            Ok(text) => self.reload_file(rel, text),
            Err(e) => {
                // nothing to take: the version here stays, held back, and the question stays open
                self.fail("“{}” could not be read, so nothing was changed.", rel, e);
                self.add_conflict(rel);
            }
        }
    }

    /// The dialog for a file changed on disk and in the app at the same time. With several
    /// such files it asks about one after the other.
    pub(crate) fn conflict_ui(&mut self, ctx: &egui::Context, p: &Pal) {
        let Some(rel) = self.conflicts.first().cloned() else { return };
        let tr = crate::i18n::tr;
        let mut choice = None;
        egui::Modal::new(Id::new("conflict")).show(ctx, |ui| {
            ui.set_width(420.0);
            ui.label(bold(RichText::new(tr("File changed on disk")).size(17.0)));
            ui.add_space(8.0);
            ui.label(tr("“{}” was changed by another program while it was being edited here.").replace("{}", &rel_str(&rel)));
            ui.add_space(6.0);
            ui.label(RichText::new(tr("Reload takes the version on disk and drops the changes made here. Overwrite keeps the version shown here and drops the outside changes.")).color(p.muted));
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if ui.add(egui::Button::new(RichText::new(tr("Reload")).color(Color32::WHITE)).fill(p.accent)).clicked() {
                    choice = Some(true);
                }
                if ui.button(tr("Overwrite")).clicked() {
                    choice = Some(false);
                }
            });
        });
        // Esc keeps the dialog open: the file stays held back until there is a choice
        if let Some(reload) = choice {
            self.answer_conflict(&rel, reload);
        }
    }

    /// The user's choice for one conflict; the others keep waiting for theirs.
    fn answer_conflict(&mut self, rel: &Path, reload: bool) {
        self.conflicts.retain(|c| c != rel);
        if reload {
            self.take_disk(rel);
        } else {
            self.keep_mine(rel);
        }
    }

    /// Quitting was held back because changes could be saved nowhere (the reason is shown by
    /// `error_ui`): stay, or quit and lose them.
    pub(crate) fn quit_ui(&mut self, ctx: &egui::Context, p: &Pal) {
        if !self.quit_ask {
            return;
        }
        let tr = crate::i18n::tr;
        egui::Modal::new(Id::new("quit")).show(ctx, |ui| {
            ui.set_width(420.0);
            ui.label(bold(RichText::new(tr("Unsaved changes")).size(17.0)));
            ui.add_space(8.0);
            ui.label(tr("Some changes could not be saved, neither in the vault nor as a draft. Quitting now loses them."));
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if ui.add(egui::Button::new(RichText::new(tr("Stay")).color(Color32::WHITE)).fill(p.accent)).clicked() {
                    self.quit_ask = false;
                }
                if ui.button(tr("Quit anyway")).clicked() {
                    self.quit_anyway = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The system watcher itself: a write inside a subfolder reaches the queue.
    #[test]
    fn system_reports_changes() {
        let dir = std::env::temp_dir().join(format!("nv-watch-sys-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("Sub")).unwrap();
        let w = Watch::new(&dir).expect("watcher");
        std::thread::sleep(Duration::from_millis(200)); // the watch is being set up
        fs::write(dir.join("Sub/B.md"), "hello").unwrap();
        let start = Instant::now();
        let seen = loop {
            let q = w.queue.lock().unwrap();
            if q.iter().any(|p| p.ends_with("B.md")) {
                break true;
            }
            drop(q);
            if start.elapsed() > Duration::from_secs(5) {
                break false;
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        let _ = fs::remove_dir_all(&dir);
        assert!(seen, "the system did not report the write");
    }

    fn vault(name: &str) -> (PathBuf, App) {
        let dir = std::env::temp_dir().join(format!("nv-watch-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("A.md"), "one\ntwo\nthree").unwrap();
        let mut app = App::new();
        app.open_vault(dir.clone());
        app.watch = None; // the tests feed changes by hand
        (dir, app)
    }

    #[test]
    fn own_write_is_ignored() {
        let (dir, mut app) = vault("own");
        app.set_text(Path::new("A.md"), "one\ntwo\nthree\nfour".into());
        app.flush();
        let ctx = egui::Context::default();
        assert!(!app.outside_change(Path::new("A.md"), &ctx));
        assert!(app.conflicts.is_empty());
        assert_eq!(app.note(Path::new("A.md")).unwrap().text, "one\ntwo\nthree\nfour");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn clean_note_is_reloaded_and_edit_block_follows() {
        let (dir, mut app) = vault("reload");
        app.written.clear();
        // editing the second line in Live Preview, nothing unsaved
        app.live_edit = Some((PathBuf::from("A.md"), 1, 1));
        app.edit_buf = "two".into();
        fs::write(dir.join("A.md"), "zero\none\ntwo\nthree").unwrap();
        let ctx = egui::Context::default();
        assert!(!app.outside_change(Path::new("A.md"), &ctx));
        assert!(app.conflicts.is_empty());
        assert_eq!(app.note(Path::new("A.md")).unwrap().text, "zero\none\ntwo\nthree");
        assert_eq!(app.live_edit, Some((PathBuf::from("A.md"), 2, 1)));
        assert_eq!(app.edit_buf, "two");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn unsaved_edit_is_a_conflict() {
        let (dir, mut app) = vault("conflict");
        app.written.clear();
        app.set_text(Path::new("A.md"), "one\ntwo\nthree\nmine".into());
        fs::write(dir.join("A.md"), "one\ntwo\nthree\ntheirs").unwrap();
        let ctx = egui::Context::default();
        assert!(!app.outside_change(Path::new("A.md"), &ctx));
        assert_eq!(app.conflicts, [Path::new("A.md")]);
        // overwrite: ours lands on disk
        app.keep_mine(Path::new("A.md"));
        assert_eq!(fs::read_to_string(dir.join("A.md")).unwrap(), "one\ntwo\nthree\nmine");
        assert!(app.dirty.is_empty());
        // and the other way round
        fs::write(dir.join("A.md"), "theirs again").unwrap();
        app.set_text(Path::new("A.md"), "mine again".into());
        app.take_disk(Path::new("A.md"));
        assert_eq!(app.note(Path::new("A.md")).unwrap().text, "theirs again");
        assert!(app.dirty.is_empty());
        let _ = fs::remove_dir_all(dir);
    }

    /// The version here outlives a rescan while the conflict is open: Overwrite writes it,
    /// and leaving without an answer makes it a draft next to the outside version.
    #[test]
    fn just_saved_then_changed_outside_is_a_conflict() {
        for overwrite in [true, false] {
            let (dir, mut app) = vault(if overwrite { "race-mine" } else { "race-quit" });
            let rel = Path::new("A.md");
            for name in ["Other.md", "Closing.md"] {
                fs::write(dir.join(name), name).unwrap();
            }
            app.rescan();
            app.open(rel.into(), false);
            app.split(false);
            app.open("Other.md".into(), false);
            app.open("Closing.md".into(), true);
            app.focus_pane(0);
            app.set_text(rel, "saved here".into());
            app.flush();
            app.focus_pane(1);
            app.close_tab(app.active);
            assert_eq!(app.tab(), Tab::Note("Other.md".into()));
            app.focus_pane(0);
            assert_eq!(app.tab(), Tab::Note(rel.into()));
            fs::write(dir.join(rel), "saved elsewhere").unwrap();
            let ctx = egui::Context::default();
            app.outside_change(rel, &ctx);
            assert_eq!(app.conflicts, [rel]);
            fs::write(dir.join("B.md"), "new").unwrap();
            assert!(app.outside_change(Path::new("B.md"), &ctx));
            app.rescan();
            assert_eq!(app.note(rel).unwrap().text, "saved here");
            assert_eq!(fs::read_to_string(dir.join(rel)).unwrap(), "saved elsewhere");
            if overwrite {
                app.conflicts.clear();
                app.keep_mine(rel);
                assert_eq!(fs::read_to_string(dir.join(rel)).unwrap(), "saved here");
                assert!(app.dirty.is_empty());
            } else {
                assert!(app.stash_draft());
                assert_eq!(fs::read_to_string(dir.join(rel)).unwrap(), "saved elsewhere");
                assert_eq!(fs::read_to_string(dir.join("A (unsaved draft).md")).unwrap(), "saved here");
            }
            let _ = fs::remove_dir_all(dir);
        }
    }

    /// A file that can be read and renamed, but not written.
    fn read_only(p: &Path, on: bool) {
        let mut perm = fs::metadata(p).unwrap().permissions();
        perm.set_readonly(on);
        fs::set_permissions(p, perm).unwrap();
    }

    /// An edit whose save failed stays pending while another note is edited.
    #[test]
    fn failed_save_survives_editing_another_note() {
        let (dir, mut app) = vault("two");
        let (a, b) = (Path::new("A.md"), Path::new("B.md"));
        fs::write(dir.join(b), "b").unwrap();
        app.rescan();
        read_only(&dir.join(a), true);
        app.set_text(a, "edit a".into());
        app.open(b.to_path_buf(), false);
        app.set_text(b, "edit b".into());
        app.rescan();
        assert_eq!(app.note(a).unwrap().text, "edit a");
        assert_eq!(fs::read_to_string(dir.join(b)).unwrap(), "edit b");
        assert_eq!(fs::read_to_string(dir.join(a)).unwrap(), "one\ntwo\nthree");
        read_only(&dir.join(a), false);
        app.flush();
        assert_eq!(fs::read_to_string(dir.join(a)).unwrap(), "edit a");
        assert!(app.dirty.is_empty());
        let _ = fs::remove_dir_all(dir);
    }

    /// A rename, a trip to the trash or a restored snapshot that would lose an unsaved edit
    /// does not happen: the note stays, and its text is saved once that is possible.
    #[test]
    fn unsaved_edit_survives_rename_trash_and_restore() {
        let (dir, mut app) = vault("held");
        let rel = Path::new("A.md");
        read_only(&dir.join(rel), true);
        fs::write(dir.join(".trash"), "in the way").unwrap(); // nothing can be moved to the trash
        app.set_text(rel, "typed".into());

        app.rename(rel.to_path_buf(), "Renamed".into());
        assert!(app.error.take().is_some() && !dir.join("Renamed.md").exists());
        app.trash(rel.to_path_buf());
        assert!(app.error.take().is_some());
        app.restore_snapshot(rel, "old");
        assert!(app.error.take().is_some());

        assert_eq!(app.note(rel).unwrap().text, "typed");
        assert_eq!(fs::read_to_string(dir.join(rel)).unwrap(), "one\ntwo\nthree");
        read_only(&dir.join(rel), false);
        app.flush();
        assert_eq!(fs::read_to_string(dir.join(rel)).unwrap(), "typed");
        // and a snapshot that can be written does replace what is typed
        app.set_text(rel, "typed more".into());
        app.conflicts.push(rel.to_path_buf()); // holds the edit back
        app.restore_snapshot(rel, "old");
        assert_eq!(app.note(rel).unwrap().text, "old");
        assert_eq!(fs::read_to_string(dir.join(rel)).unwrap(), "old");
        assert!(app.dirty.is_empty());
        let _ = fs::remove_dir_all(dir);
    }

    /// An open note or canvas that turns into something unreadable is not written over;
    /// editing goes on once it can be read again.
    #[test]
    fn open_file_that_becomes_unreadable_is_left_untouched() {
        let (dir, mut app) = vault("turns-bad");
        let (note, canvas, ctx) = (Path::new("A.md"), Path::new("C.canvas"), egui::Context::default());
        fs::write(dir.join(canvas), "{}").unwrap();
        app.rescan();
        app.show_tab(Tab::Canvas(canvas.to_path_buf()), true, true);

        fs::write(dir.join(note), [0xff, 0xfe, b'x']).unwrap();
        fs::write(dir.join(canvas), "{ not json").unwrap();
        app.outside_change(note, &ctx);
        app.outside_change(canvas, &ctx);
        app.set_text(note, "new".into());
        app.flush();
        assert!(!app.write_vault(canvas, "{}"));
        assert_eq!(fs::read(dir.join(note)).unwrap(), [0xff, 0xfe, b'x']);
        assert_eq!(fs::read_to_string(dir.join(canvas)).unwrap(), "{ not json");

        fs::write(dir.join(note), "text again").unwrap();
        fs::write(dir.join(canvas), "{\"nodes\": []}").unwrap();
        app.outside_change(note, &ctx);
        app.outside_change(canvas, &ctx);
        assert_eq!(app.note(note).unwrap().text, "text again");
        app.set_text(note, "new".into());
        app.flush();
        assert!(app.write_vault(canvas, "{}"));
        assert_eq!(fs::read_to_string(dir.join(note)).unwrap(), "new");
        let _ = fs::remove_dir_all(dir);
    }

    /// FIXES 5: local save A, outside B, outside A again: both outside changes are taken.
    #[test]
    fn outside_revert_is_seen() {
        let (dir, mut app) = vault("revert");
        let (rel, ctx) = (Path::new("A.md"), egui::Context::default());
        app.set_text(rel, "A".into());
        app.flush();
        app.written.get_mut(rel).unwrap().1 -= JUST_SAVED; // not "just saved" any more
        fs::write(dir.join(rel), "B").unwrap();
        app.outside_change(rel, &ctx);
        assert_eq!(app.note(rel).unwrap().text, "B");
        fs::write(dir.join(rel), "A").unwrap();
        app.outside_change(rel, &ctx);
        assert_eq!(app.note(rel).unwrap().text, "A");
        let _ = fs::remove_dir_all(dir);
    }

    /// FIXES 3: while the conflict waits for an answer, nothing writes over the outside version;
    /// leaving without an answer keeps the edit in a file of its own.
    #[test]
    fn open_conflict_holds_back_every_save() {
        let (dir, mut app) = vault("hold");
        let rel = Path::new("A.md");
        app.written.clear();
        app.set_text(rel, "mine".into());
        fs::write(dir.join(rel), "theirs").unwrap();
        app.outside_change(rel, &egui::Context::default());
        app.flush();
        app.rescan();
        assert_eq!(fs::read_to_string(dir.join(rel)).unwrap(), "theirs");
        assert_eq!(app.note(rel).unwrap().text, "mine");
        app.stash_draft();
        assert_eq!(fs::read_to_string(dir.join(rel)).unwrap(), "theirs");
        assert_eq!(fs::read_to_string(dir.join("A (unsaved draft).md")).unwrap(), "mine");
        let _ = fs::remove_dir_all(dir);
    }

    /// FIXES 1 and 2: an edit survives a rescan, and a save that fails is not taken for done.
    #[test]
    fn edits_survive_rescans_and_failed_saves() {
        let (dir, mut app) = vault("keep");
        let rel = Path::new("A.md");
        app.set_text(rel, "typed".into());
        app.apply(Act::NewNote(PathBuf::new()), &egui::Context::default());
        assert_eq!(fs::read_to_string(dir.join(rel)).unwrap(), "typed");
        // the file cannot be written: a folder took its place
        fs::remove_file(dir.join(rel)).unwrap();
        fs::create_dir(dir.join(rel)).unwrap();
        app.set_text(rel, "typed more".into());
        app.flush();
        assert!(!app.dirty.is_empty() && app.error.is_some());
        fs::remove_dir(dir.join(rel)).unwrap();
        app.flush();
        assert!(app.dirty.is_empty() && app.error.is_none());
        assert_eq!(fs::read_to_string(dir.join(rel)).unwrap(), "typed more");
        let _ = fs::remove_dir_all(dir);
    }

    /// FIXES 8: a note that is not text is listed, and nothing overwrites its bytes.
    #[test]
    fn unreadable_note_is_left_untouched() {
        let (dir, mut app) = vault("bad");
        let rel = Path::new("Bad.md");
        fs::write(dir.join(rel), [0xff, 0xfe, b'x']).unwrap();
        fs::write(dir.join("C.canvas"), "{ not json").unwrap();
        app.rescan();
        app.set_text(rel, "new".into());
        app.flush();
        app.show_tab(Tab::Canvas("C.canvas".into()), true, true);
        assert!(!app.write_vault(Path::new("C.canvas"), "{}"));
        assert_eq!(fs::read(dir.join(rel)).unwrap(), [0xff, 0xfe, b'x']);
        assert_eq!(fs::read_to_string(dir.join("C.canvas")).unwrap(), "{ not json");
        let _ = fs::remove_dir_all(dir);
    }

    /// FIXES 7: a link cannot create a file outside the vault or replace one that exists.
    #[test]
    fn create_stays_inside_and_replaces_nothing() {
        let (dir, mut app) = vault("inside");
        let out = dir.with_extension("out.md");
        let _ = fs::remove_file(&out);
        let up = format!("../{}", out.file_stem().unwrap().to_string_lossy());
        app.apply(Act::OpenLink(up), &egui::Context::default());
        assert!(!out.exists() && app.error.take().is_some());
        fs::create_dir(dir.join(".trash")).unwrap();
        fs::write(dir.join(".trash/Old.md"), "kept").unwrap();
        app.apply(Act::OpenLink(".trash/Old".into()), &egui::Context::default());
        assert_eq!(fs::read_to_string(dir.join(".trash/Old.md")).unwrap(), "kept");
        app.apply(Act::OpenLink("Sub/New".into()), &egui::Context::default());
        assert!(dir.join("Sub/New.md").exists());
        let _ = fs::remove_dir_all(dir);
    }

    /// FIXES 4: a base of the same name in another vault is another file.
    #[test]
    fn bases_do_not_cross_vaults() {
        let (a, mut app) = vault("base-a");
        let b = a.with_extension("b");
        let _ = fs::remove_dir_all(&b);
        fs::create_dir_all(&b).unwrap();
        fs::write(a.join("List.base"), "views:\n  - type: table\n    name: FromA\n").unwrap();
        fs::write(b.join("List.base"), "views:\n  - type: table\n    name: FromB\n").unwrap();
        app.show_tab(Tab::Base("List.base".into()), true, true);
        app.open_vault(b.clone());
        app.watch = None;
        app.show_tab(Tab::Base("List.base".into()), true, true);
        assert_eq!(app.bases[Path::new("List.base")].0.views[0].name, "FromB");
        let _ = fs::remove_dir_all(a);
        let _ = fs::remove_dir_all(b);
    }

    /// Two notes changed elsewhere while both have edits here: each waits for its own answer,
    /// and neither is written before it has one.
    #[test]
    fn every_conflict_waits_for_its_own_answer() {
        let (dir, mut app) = vault("two-conflicts");
        let (a, b, ctx) = (Path::new("A.md"), Path::new("B.md"), egui::Context::default());
        fs::write(dir.join(b), "b").unwrap();
        app.rescan();
        app.set_text(a, "mine a".into());
        app.flush(); // just saved
        app.set_text(b, "mine b".into()); // not saved yet
        fs::write(dir.join(a), "theirs a").unwrap();
        fs::write(dir.join(b), "theirs b").unwrap();
        app.outside_change(a, &ctx);
        app.outside_change(b, &ctx);
        assert_eq!(app.conflicts, [a, b]);
        app.flush();
        app.rescan();
        let disk = |f: &Path| fs::read_to_string(dir.join(f)).unwrap();
        assert_eq!((disk(a).as_str(), disk(b).as_str()), ("theirs a", "theirs b"));
        assert_eq!((app.note(a).unwrap().text.as_str(), app.note(b).unwrap().text.as_str()), ("mine a", "mine b"));

        app.answer_conflict(a, false); // Overwrite
        assert_eq!(app.conflicts, [b]);
        app.flush();
        assert_eq!((disk(a).as_str(), disk(b).as_str()), ("mine a", "theirs b"));
        assert_eq!(app.note(b).unwrap().text, "mine b");
        app.answer_conflict(b, true); // Reload
        assert_eq!(app.note(b).unwrap().text, "theirs b");
        assert!(app.conflicts.is_empty() && app.dirty.is_empty());
        let _ = fs::remove_dir_all(dir);
    }

    /// Renaming a note rewrites the links to it, but not on disk in a note whose conflict is
    /// still open: the outside version stays until the user has chosen.
    #[test]
    fn link_rewrites_respect_an_open_conflict() {
        let (dir, mut app) = vault("relink-conflict");
        let (a, ctx) = (Path::new("A.md"), egui::Context::default());
        fs::write(dir.join("B.md"), "b").unwrap();
        fs::write(dir.join(a), "see [[B]]").unwrap();
        app.rescan();
        app.written.clear();
        app.set_text(a, "see [[B]], mine".into());
        fs::write(dir.join(a), "see [[B]], theirs").unwrap();
        app.outside_change(a, &ctx);
        app.rename(PathBuf::from("B.md"), "C".into());
        assert!(dir.join("C.md").is_file());
        assert_eq!(fs::read_to_string(dir.join(a)).unwrap(), "see [[B]], theirs");
        assert_eq!(app.note(a).unwrap().text, "see [[C]], mine");
        assert_eq!(app.conflicts, [a]);
        app.answer_conflict(a, false);
        assert_eq!(fs::read_to_string(dir.join(a)).unwrap(), "see [[C]], mine");
        let _ = fs::remove_dir_all(dir);
    }

    /// A canvas and a base whose save failed stay pending: quitting saves them once that is
    /// possible, and leaving the vault while it is not keeps them as drafts.
    #[test]
    fn failed_canvas_and_base_saves_stay_pending() {
        for access_returns in [true, false] {
            let (dir, mut app) = vault(if access_returns { "cb-retry" } else { "cb-draft" });
            let (c, b) = (Path::new("C.canvas"), Path::new("L.base"));
            fs::write(dir.join(c), "{\"nodes\":[],\"edges\":[]}").unwrap();
            fs::write(dir.join(b), "views:\n  - type: table\n    name: T\n").unwrap();
            app.rescan();
            app.open(c.to_path_buf(), true);
            app.open(b.to_path_buf(), true);
            let disk = |f: &Path| fs::read_to_string(dir.join(f)).unwrap();
            let before = (disk(c), disk(b));
            read_only(&dir.join(c), true);
            read_only(&dir.join(b), true);

            let view = app.canvases.get_mut(c).unwrap();
            view.doc.nodes.push(canvas::Node { text: Some("mine".into()), ..canvas::Node::new("text", Vec2::ZERO, Vec2::splat(50.0)) });
            view.dirty = true;
            app.flush(); // what the canvas does when the pointer lets go
            app.bases.get_mut(b).unwrap().0.edit(|h| {
                h.insert(yaml_rust2::Yaml::String("mine".into()), yaml_rust2::Yaml::Boolean(true));
            });
            app.base_outs(vec![bases::ui::Out::Save], Some(b), &mut vec![]);
            assert!(app.error.take().is_some());
            assert!(app.dirty.contains_key(c) && app.dirty.contains_key(b));
            assert_eq!((disk(c), disk(b)), before);
            // reading the files again does not drop what is only here
            app.menu_command("reload", &egui::Context::default(), &mut vec![]);
            assert!(app.dirty.contains_key(c) && app.dirty.contains_key(b));

            if access_returns {
                read_only(&dir.join(c), false);
                read_only(&dir.join(b), false);
                assert!(app.stash_draft()); // quitting, without another edit
                assert!(disk(c).contains("mine") && disk(b).contains("mine"));
                assert!(!dir.join("C (unsaved draft).canvas").exists() && !dir.join("L (unsaved draft).base").exists());
            } else {
                let other = dir.with_extension("other");
                let _ = fs::remove_dir_all(&other);
                fs::create_dir_all(&other).unwrap();
                assert!(app.switch_vault(other.clone()));
                assert_eq!((disk(c), disk(b)), before);
                assert!(disk(Path::new("C (unsaved draft).canvas")).contains("mine"));
                assert!(disk(Path::new("L (unsaved draft).base")).contains("mine"));
                let _ = fs::remove_dir_all(other);
            }
            let _ = fs::remove_dir_all(dir);
        }
    }

    /// A canvas that could not be read is as unreadable under its new name and in its moved
    /// folder: it is not shown, takes no edit, and keeps its bytes.
    #[test]
    fn unreadable_canvas_stays_locked_where_it_is_moved() {
        let (dir, mut app) = vault("bad-moved");
        fs::create_dir(dir.join("Sub")).unwrap();
        for f in ["C.canvas", "Sub/D.canvas"] {
            fs::write(dir.join(f), "{ not json").unwrap();
        }
        app.rescan();
        app.open(PathBuf::from("C.canvas"), true);
        app.open(PathBuf::from("Sub/D.canvas"), true);
        app.rename(PathBuf::from("C.canvas"), "E".into());
        app.relocate(Path::new("Sub"), Path::new("Moved"));
        for f in ["E.canvas", "Moved/D.canvas"] {
            let rel = PathBuf::from(f);
            assert!(app.unreadable.contains(&rel), "{f}");
            app.open(rel.clone(), false);
            assert_eq!(app.tab(), Tab::Canvas(rel.clone()));
            app.apply(Act::CanvasAddNote(PathBuf::from("A.md")), &egui::Context::default());
            app.flush();
            assert!(!app.write_vault(&rel, "{}"));
            assert_eq!(fs::read_to_string(dir.join(f)).unwrap(), "{ not json");
        }
        assert!(app.dirty.is_empty());
        let _ = fs::remove_dir_all(dir);
    }

    /// A note whose save failed is not moved to the trash with the older text: it stays, and
    /// goes there with the edit once that could be saved.
    #[test]
    fn trash_waits_for_a_failed_save() {
        let (dir, mut app) = vault("trash-held");
        let rel = Path::new("A.md");
        fs::create_dir(dir.join("Sub")).unwrap();
        fs::write(dir.join("Sub/N.md"), "n").unwrap();
        app.rescan();
        read_only(&dir.join(rel), true);
        app.set_text(rel, "typed".into());
        app.trash(rel.to_path_buf());
        assert!(app.error.take().is_some());
        assert!(!dir.join(".trash/A.md").exists());
        assert_eq!(fs::read_to_string(dir.join(rel)).unwrap(), "one\ntwo\nthree");
        assert_eq!(app.note(rel).unwrap().text, "typed");
        assert!(app.dirty.contains_key(rel));
        read_only(&dir.join(rel), false);
        app.flush();
        assert_eq!(fs::read_to_string(dir.join(rel)).unwrap(), "typed");
        app.trash(rel.to_path_buf());
        assert_eq!(fs::read_to_string(dir.join(".trash/A.md")).unwrap(), "typed");
        assert!(app.note(rel).is_none());

        // the same for a folder with such a note inside
        let n = Path::new("Sub/N.md");
        read_only(&dir.join(n), true);
        app.set_text(n, "typed".into());
        app.trash(PathBuf::from("Sub"));
        assert!(app.error.take().is_some() && dir.join(n).is_file() && !dir.join(".trash/Sub").exists());
        assert_eq!(app.note(n).unwrap().text, "typed");
        read_only(&dir.join(n), false);
        let _ = fs::remove_dir_all(dir);
    }

    /// What is held of an open canvas goes with it: a file put in its place later (by the
    /// app or by another program) is read anew, never shown or saved from the old one.
    #[test]
    fn open_canvas_is_not_kept_past_its_file() {
        let (dir, mut app) = vault("stale");
        let (rel, ctx) = (Path::new("C.canvas"), egui::Context::default());
        let card = |t: &str| format!("{{\"nodes\":[{{\"id\":\"1\",\"type\":\"text\",\"text\":\"{t}\",\"x\":0,\"y\":0,\"width\":10,\"height\":10}}],\"edges\":[]}}");
        let shown = |app: &App| app.canvases[rel].doc.nodes.iter().filter_map(|n| n.text.clone()).collect::<Vec<_>>();
        fs::write(dir.join(rel), card("old")).unwrap();
        app.rescan();
        app.open(rel.to_path_buf(), true);
        assert_eq!(shown(&app), ["old"]);
        app.trash(rel.to_path_buf());
        app.create(rel.to_path_buf(), "{\"nodes\":[],\"edges\":[]}");
        assert!(shown(&app).is_empty());
        // removed and put back by another program, with one rescan for both
        fs::remove_file(dir.join(rel)).unwrap();
        assert!(app.outside_change(rel, &ctx));
        fs::write(dir.join(rel), card("new")).unwrap();
        app.rescan();
        app.open(rel.to_path_buf(), false);
        assert_eq!(shown(&app), ["new"]);
        // removed for good: nothing of it is held, so nothing can be edited or saved back
        fs::remove_file(dir.join(rel)).unwrap();
        app.rescan();
        assert!(!app.canvases.contains_key(rel) && !app.known.contains_key(rel));
        assert_eq!(app.tab(), Tab::Empty);
        let _ = fs::remove_dir_all(dir);
    }

    /// A canvas or base that became unreadable is edited again once its bytes are back, also
    /// the very bytes it had before; one that was no canvas when it was opened stays locked
    /// while it is the same text.
    #[test]
    fn restored_bytes_end_the_lock() {
        let (dir, mut app) = vault("restored");
        let ctx = egui::Context::default();
        let files = [("C.canvas", "{\"nodes\":[],\"edges\":[]}"), ("L.base", "views:\n  - type: table\n    name: T\n")];
        for (f, text) in files {
            fs::write(dir.join(f), text).unwrap();
        }
        app.rescan();
        for (f, _) in files {
            app.open(PathBuf::from(f), true);
        }
        for by_event in [true, false] {
            for (f, text) in files {
                let rel = Path::new(f);
                let seen = |app: &mut App| if by_event { app.outside_change(rel, &ctx); } else { app.rescan() };
                fs::write(dir.join(f), [0xff, 0xfe, b'x']).unwrap();
                seen(&mut app);
                assert!(app.unreadable.iter().any(|p| p == rel) && !app.write_vault(rel, text), "{f}");
                assert_eq!(fs::read(dir.join(f)).unwrap(), [0xff, 0xfe, b'x']);
                fs::write(dir.join(f), text).unwrap();
                seen(&mut app);
                assert!(!app.unreadable.iter().any(|p| p == rel), "{f} stays locked (event: {by_event})");
                assert!(app.write_vault(rel, text));
            }
        }
        app.error = None;

        for (f, bad, good) in [("Bad.canvas", "{ not json", "{\"nodes\":[],\"edges\":[]}"), ("Bad.base", "views: [a, \"b", "views:\n  - type: table\n    name: T\n")] {
            let rel = Path::new(f);
            fs::write(dir.join(f), bad).unwrap();
            app.rescan();
            app.open(rel.to_path_buf(), true);
            app.outside_change(rel, &ctx);
            app.rescan();
            assert!(app.unreadable.iter().any(|p| p == rel) && !app.write_vault(rel, good), "{f}");
            assert_eq!(fs::read_to_string(dir.join(f)).unwrap(), bad);
            fs::write(dir.join(f), good).unwrap();
            app.outside_change(rel, &ctx);
            assert!(!app.unreadable.iter().any(|p| p == rel) && app.write_vault(rel, good), "{f}");
        }
        assert_eq!(app.bases[Path::new("Bad.base")].0.views[0].name, "T");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn new_and_removed_files_need_a_rescan() {
        let (dir, mut app) = vault("scan");
        let ctx = egui::Context::default();
        fs::write(dir.join("B.md"), "new").unwrap();
        assert!(app.outside_change(Path::new("B.md"), &ctx));
        app.rescan();
        assert!(app.note(Path::new("B.md")).is_some());
        fs::remove_file(dir.join("B.md")).unwrap();
        assert!(app.outside_change(Path::new("B.md"), &ctx));
        assert!(!app.outside_change(Path::new("C.tmp"), &ctx));
        let _ = fs::remove_dir_all(dir);
    }
}

#[cfg(test)]
mod recovery_regressions {
    use super::*;
    use crate::extras::review_tests::Vault;

    #[test]
    fn identical_disk_event_while_typing_allows_save_and_real_changes_still_conflict() {
        let (vault, mut app) = Vault::open("edit-events", &[("A.md", b"first")]);
        let rel = Path::new("A.md");
        let ctx = egui::Context::default();
        app.set_text(rel, "second".into());
        fs::write(vault.0.join(rel), "first").unwrap();
        app.outside_change(rel, &ctx);
        app.flush();
        assert_eq!(fs::read_to_string(vault.0.join(rel)).unwrap(), "second");
        assert!(app.conflicts.is_empty());

        app.set_text(rel, "third".into());
        fs::write(vault.0.join(rel), "outside").unwrap();
        app.outside_change(rel, &ctx);
        app.flush();
        assert_eq!(app.conflicts, [rel]);
        assert_eq!(app.note(rel).unwrap().text, "third");
        assert_eq!(fs::read_to_string(vault.0.join(rel)).unwrap(), "outside");
    }

    #[test]
    fn canvas_restore_updates_open_doc_and_next_edit_saves_the_restored_version() {
        let (vault, mut app) = Vault::open("canvas-restore", &[("C.canvas", b"{}")]);
        let rel = Path::new("C.canvas");
        app.open(rel.into(), false);
        let view = app.canvases.get_mut(rel).unwrap();
        view.doc.extra.insert("version".into(), "recent".into());
        view.dirty = true;
        app.flush();
        app.restore_snapshot(rel, r#"{"version":"restored"}"#);
        app.outside_change(rel, &egui::Context::default());
        let view = app.canvases.get_mut(rel).unwrap();
        assert_eq!(view.doc.extra["version"], "restored");
        view.doc.extra.insert("next".into(), true.into());
        view.dirty = true;
        app.flush();
        assert!(app.conflicts.is_empty() && !app.dirty.contains_key(rel));
        let saved: serde_json::Value = serde_json::from_slice(&fs::read(vault.0.join(rel)).unwrap()).unwrap();
        assert_eq!(saved["version"], "restored");
        assert_eq!(saved["next"], true);
    }

    #[test]
    fn base_restore_survives_the_watch_event_and_next_base_save() {
        use yaml_rust2::Yaml;
        let (vault, mut app) = Vault::open("base-restore", &[("List.base", b"views: []")]);
        let rel = Path::new("List.base");
        app.open(rel.into(), false);
        let edit = |app: &mut App, name: &str| {
            app.bases.get_mut(rel).unwrap().0.edit(|h| { h.insert(Yaml::String(name.into()), Yaml::Boolean(true)); });
            app.base_outs(vec![bases::ui::Out::Save], Some(rel), &mut vec![]);
        };
        edit(&mut app, "recent");
        app.restore_snapshot(rel, "restored: true\nviews: []\n");
        app.outside_change(rel, &egui::Context::default());
        edit(&mut app, "next");
        assert!(app.conflicts.is_empty() && !app.dirty.contains_key(rel));
        let saved = yaml_rust2::YamlLoader::load_from_str(&fs::read_to_string(vault.0.join(rel)).unwrap()).unwrap();
        assert_eq!(saved[0]["restored"].as_bool(), Some(true));
        assert_eq!(saved[0]["next"].as_bool(), Some(true));
        assert!(saved[0]["recent"].is_badvalue());
    }
}

#[cfg(test)]
mod stage_owner_tests {
    use super::*;

    #[test]
    fn ownership_record_requires_one_complete_filename_even_after_truncation() {
        // Decoder only. None of these fields is ever used to access the filesystem.
        let prefix = "p".repeat(200);
        for kind in [b"merge".as_slice(), b"save"] {
            for number in [0, 3] {
                for (name, valid) in [
                    ("章.md".to_owned(), true),
                    (format!("{prefix}章.md"), true),
                    (format!("{prefix}/child.md"), false),
                    (format!("{prefix}/"), false),
                    (".".to_owned(), false),
                    ("..".to_owned(), false),
                    ("a\0b.md".to_owned(), false),
                ] {
                    for version in [STAGE_RECORD, STAGE_RECORD_TEXT] {
                        let mut record = version.to_vec();
                        put_field(&mut record, kind);
                        put_field(&mut record, name.as_bytes());
                        let dir = stage_name(&name, number);
                        let got = stage_record_target(&record, &dir, number);
                        assert_eq!(got, valid.then_some((kind == b"merge", Some(name.clone().into()))), "kind={kind:?}, sibling={number}, name={name}");
                    }
                }
            }
        }
    }

    /// Decoder only: the name of a record is the name of the file, not the text of it.
    #[cfg(unix)]
    #[test]
    fn a_name_that_is_no_text_is_read_from_a_new_record_only() {
        use std::os::unix::ffi::OsStrExt as _;
        let record = |version: &[u8], name: &[u8]| {
            let mut record = version.to_vec();
            put_field(&mut record, b"save");
            put_field(&mut record, name);
            record
        };
        let dir = ".note-\u{FFFD}.md.saving";
        let native = |bytes: &'static [u8]| Some((false, Some(std::ffi::OsStr::from_bytes(bytes).to_os_string())));
        // each of the files that folder name can stand for is told by its own record
        for name in [b"note-\xff.md".as_slice(), b"note-\xfe.md", "note-\u{FFFD}.md".as_bytes()] {
            assert_eq!(stage_record_target(&record(STAGE_RECORD, name), dir, 0), native(name));
        }
        // an earlier version wrote text: bytes are not its record, and U+FFFD names no one file
        assert_eq!(stage_record_target(&record(STAGE_RECORD_TEXT, b"note-\xff.md"), dir, 0), None);
        assert_eq!(stage_record_target(&record(STAGE_RECORD_TEXT, "note-\u{FFFD}.md".as_bytes()), dir, 0), Some((false, None)));
        // the folder must still be the one of that file, and the name one name
        assert_eq!(stage_record_target(&record(STAGE_RECORD, b"other-\xff.md"), dir, 0), None);
        assert_eq!(stage_record_target(&record(STAGE_RECORD, b"\xff/note.md"), ".\u{FFFD}/note.md.saving", 0), None);
        assert_eq!(stage_record_target(&record(STAGE_RECORD, b"..\xff/.."), dir, 0), None);
    }
}

#[cfg(all(test, unix))]
mod native_stage_name_tests {
    use super::*;
    use crate::extras::review_tests::Vault;
    use std::os::unix::ffi::OsStrExt as _;

    fn abandon(mut stage: Stage) -> PathBuf {
        drop(stage.lock.take());
        let dir = stage.dir.clone();
        std::mem::forget(stage);
        dir
    }

    #[test]
    fn an_interrupted_save_of_a_name_that_is_no_text_recovers_beside_that_very_file() {
        let (v, mut app) = Vault::open("native-stage", &[]);
        // two files whose names are the same text, and a third that has that text as its name
        let (raw, other, text) = (std::ffi::OsStr::from_bytes(b"note-\xff.md"), std::ffi::OsStr::from_bytes(b"note-\xfe.md"), "note-\u{FFFD}.md");
        if fs::write(v.0.join(raw), "one").is_err() {
            return; // a file system that takes only UTF-8 names
        }
        fs::write(v.0.join(other), "two").unwrap();
        fs::write(v.0.join(text), "three").unwrap();
        let dir = abandon(Stage::new(&v.0.join(raw), "draft").unwrap());
        let Claim::Ours(lock, false, name) = claim(&dir) else { panic!("no claim") };
        assert_eq!(name, raw);
        drop(lock);
        app.rescan();
        app.recover();
        assert!(!dir.exists(), "{:?}", app.error);
        assert_eq!(fs::read(v.0.join(raw)).unwrap(), b"one");
        assert_eq!(fs::read(v.0.join(other)).unwrap(), b"two");
        assert_eq!(fs::read(v.0.join(text)).unwrap(), b"three");
        assert_eq!(fs::read(v.0.join("note-\u{FFFD} (unsaved draft).md")).unwrap(), b"draft");
    }

    #[test]
    fn a_record_of_an_earlier_version_is_recovered_unless_its_name_is_unclear() {
        let (v, mut app) = Vault::open("legacy-stage", &[("Plan.md", b"old"), ("note-\u{FFFD}.md", b"kept")]);
        let legacy = |name: &str, draft: &str| {
            let dir = v.0.join(stage_name(name, 0));
            fs::create_dir(&dir).unwrap();
            let mut record = STAGE_RECORD_TEXT.to_vec();
            put_field(&mut record, b"save");
            put_field(&mut record, name.as_bytes());
            fs::write(dir.join(OWNER), record).unwrap();
            fs::write(dir.join("new"), draft).unwrap();
            dir
        };
        let (clear, unclear) = (legacy("Plan.md", "draft"), legacy("note-\u{FFFD}.md", "whose?"));
        assert!(matches!(claim(&unclear), Claim::Unsure));
        app.rescan();
        app.recover();
        assert!(!clear.exists());
        assert_eq!(fs::read(v.0.join("Plan (unsaved draft).md")).unwrap(), b"draft");
        // the unclear one: nothing moved, nothing made, and the user is told where it is
        assert_eq!(fs::read(unclear.join("new")).unwrap(), b"whose?");
        assert!(unclear.join(OWNER).exists());
        assert_eq!(fs::read(v.0.join("note-\u{FFFD}.md")).unwrap(), b"kept");
        assert!(!v.0.join("note-\u{FFFD} (unsaved draft).md").exists());
        assert!(app.error.as_ref().is_some_and(|(e, _)| e.contains(".note-\u{FFFD}.md.saving")), "{:?}", app.error);
    }

    #[test]
    fn unreadable_staged_text_and_target_stay_until_they_can_be_read() {
        use std::os::unix::fs::PermissionsExt as _;
        let (v, mut app) = Vault::open("unread-stage", &[("Plan.md", b"original")]);
        let at = v.0.join("Plan.md");
        let dir = abandon(Stage::new(&at, "unpublished draft").unwrap());
        let new = dir.join("new");
        let mode = |p: &Path, m| fs::set_permissions(p, fs::Permissions::from_mode(m)).unwrap();
        let draft = v.0.join("Plan (unsaved draft).md");
        // neither can be read, then only the staged text, then only the file: never is the
        // staged text taken for what the file holds
        for (deny_new, deny_at) in [(true, true), (true, false), (false, true)] {
            mode(&new, if deny_new { 0 } else { 0o600 });
            mode(&at, if deny_at { 0 } else { 0o600 });
            if deny_new && fs::read(&new).is_ok() {
                return; // (run by a user no permission stops)
            }
            app.rescan();
            app.recover();
            assert!(new.exists() && dir.join(OWNER).exists() && !draft.exists(), "new={deny_new} at={deny_at}");
            assert!(app.error.as_ref().is_some_and(|(e, _)| e.contains(".Plan.md.saving")), "{:?}", app.error);
        }
        // readable again: the next time the vault is looked at the draft gets its place
        mode(&new, 0o600);
        mode(&at, 0o600);
        app.error = None;
        app.rescan();
        app.recover();
        assert_eq!(fs::read(&draft).unwrap(), b"unpublished draft");
        assert_eq!(fs::read(&at).unwrap(), b"original");
        assert!(!dir.exists() && app.error.is_none(), "{:?}", app.error);
    }

    #[test]
    fn a_merge_whose_files_cannot_be_read_is_neither_finished_nor_undone() {
        use crate::extras::review_tests::DENY_READ;
        let (v, mut app) = Vault::open("unread-merge", &[("Source.md", b"source"), ("Target.md", b"target"), ("Links.md", b"[[Source]]")]);
        // a merge that was cut short after its result arrived
        crate::extras::review_tests::AFTER_PUBLICATION.set(Some(Box::new(|| std::panic::resume_unwind(Box::new(())))));
        app.open("Source.md".into(), false);
        let cut = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| app.merge_into("Target.md".into())));
        assert!(cut.is_err());
        let dir = v.0.join(".Target.md.saving");
        let before = |p: &Path| fs::read_dir(p).unwrap().count();
        let held = before(&dir);
        // (opening the vault is the first time it is looked at)
        DENY_READ.set(vec![dir.join("result")]);
        let mut app = App::new();
        app.open_vault(v.0.clone());
        app.watch = None;
        for unread in ["result", "base", "old"] {
            DENY_READ.set(vec![dir.join(unread)]);
            app.rescan();
            app.recover();
            assert_eq!(before(&dir), held, "{unread}");
            assert_eq!(fs::read(v.0.join("Links.md")).unwrap(), b"[[Source]]");
            assert!(app.error.as_ref().is_some_and(|(e, _)| e.contains(".Target.md.saving")), "{:?}", app.error);
        }
        DENY_READ.set(vec![]);
        app.error = None;
        app.rescan();
        app.recover();
        assert!(!dir.exists(), "{:?}", app.error);
        assert_eq!(fs::read(v.0.join("Target.md")).unwrap(), b"target\n\nsource");
        assert_eq!(fs::read(v.0.join("Links.md")).unwrap(), b"[[Target]]");
        assert!(!v.0.join("Source.md").exists() && v.0.join(".trash/Source.md").exists());
    }
}

/// Audit 12: what the watcher reports is brought in line with the disk, whatever it reports.
#[cfg(test)]
mod reconcile_tests {
    use super::*;
    use crate::extras::review_tests::Vault;
    use std::sync::atomic::{AtomicBool, Ordering};

    fn changed(app: &mut App, rel: &str) {
        if app.outside_change(Path::new(rel), &egui::Context::default()) {
            app.rescan();
        }
    }

    #[test]
    fn a_changed_attachment_is_listed_by_bases_with_its_new_size() {
        let (v, mut app) = Vault::open("attachment-row", &[("asset.png", b"1"), ("Board.canvas", b"{}"), ("Note.md", b"n")]);
        let size = |app: &mut App, rel: &str| app.base_index().rows.iter().find(|r| r.rel == Path::new(rel)).unwrap().size;
        for rel in ["asset.png", "Board.canvas"] {
            assert!(size(&mut app, rel) <= 2.0);
            fs::write(v.0.join(rel), b"{\n\n\n}").unwrap();
            changed(&mut app, rel);
            assert_eq!(size(&mut app, rel), 5.0, "{rel}");
        }
        // a note whose text is the same and whose time is not
        let mtime = |app: &mut App| app.base_index().rows.iter().find(|r| r.rel == Path::new("Note.md")).unwrap().mtime.clone();
        let before = mtime(&mut app);
        let later = SystemTime::now() + Duration::from_secs(3600);
        fs::File::options().write(true).open(v.0.join("Note.md")).unwrap().set_modified(later).unwrap();
        changed(&mut app, "Note.md");
        assert_ne!(mtime(&mut app), before);
    }

    #[test]
    fn a_file_replaced_by_a_folder_and_a_folder_replaced_by_a_file_are_read_anew() {
        let (v, mut app) = Vault::open("type-replaced", &[("T.md", b"note"), ("pic.png", b"png")]);
        fs::create_dir(v.0.join("Dir.md")).unwrap();
        fs::write(v.0.join("Dir.md/Inner.md"), "inner").unwrap();
        app.rescan();
        app.open("T.md".into(), false);
        for file in ["T.md", "pic.png"] {
            fs::remove_file(v.0.join(file)).unwrap();
            fs::create_dir(v.0.join(file)).unwrap();
            changed(&mut app, file);
            assert!(app.note(Path::new(file)).is_none() && !app.files.contains(&file.into()), "{file}");
            assert!(app.folders.contains(&file.into()), "{file}");
        }
        assert_eq!(app.current(), None); // a folder is no note to show
        fs::remove_dir_all(v.0.join("Dir.md")).unwrap();
        fs::write(v.0.join("Dir.md"), "now a note").unwrap();
        changed(&mut app, "Dir.md");
        assert_eq!(app.note(Path::new("Dir.md")).unwrap().text, "now a note");
        assert!(!app.folders.contains(&"Dir.md".into()) && app.note(Path::new("Dir.md/Inner.md")).is_none());
    }

    #[test]
    fn errors_and_reports_without_a_path_ask_for_the_whole_vault() {
        use notify::event::{AccessKind, Event, EventKind, Flag};
        let told = |res: notify::Result<Event>| {
            let (queue, rescan) = (Mutex::new(vec![]), AtomicBool::new(false));
            report(res, &queue, &rescan);
            (queue.into_inner().unwrap(), rescan.into_inner())
        };
        let path = PathBuf::from("/vault/A.md");
        assert_eq!(told(Ok(Event::new(EventKind::Any).add_path(path.clone()))), (vec![path.clone()], false));
        assert_eq!(told(Ok(Event::new(EventKind::Access(AccessKind::Any)).add_path(path.clone()))), (vec![], false));
        assert_eq!(told(Err(notify::Error::generic("the queue ran over"))), (vec![], true));
        assert_eq!(told(Ok(Event::new(EventKind::Other).set_flag(Flag::Rescan))), (vec![], true));
        assert_eq!(told(Ok(Event::new(EventKind::Other).set_flag(Flag::Rescan).add_path(path.clone()))), (vec![], true));
        assert_eq!(told(Ok(Event::new(EventKind::Access(AccessKind::Any)).set_flag(Flag::Rescan))), (vec![], true));
        assert_eq!(told(Ok(Event::new(EventKind::Any))), (vec![], true));
    }

    #[test]
    fn a_lapse_in_the_reports_reads_the_vault_again() {
        let (v, mut app) = Vault::open("lapse", &[("A.md", b"a"), ("Gone.md", b"gone")]);
        let ctx = egui::Context::default();
        let size = |app: &mut App| app.base_index().rows.iter().find(|r| r.rel == Path::new("pic.png")).map(|r| r.size);
        // by the flag (an error, a report without a path), and by a report of the vault folder itself
        for (round, by_root) in [false, true].into_iter().enumerate() {
            app.watch = Some(Watch::new(&v.0).expect("the system watches a folder"));
            assert_eq!(size(&mut app), (round > 0).then_some(1.0));
            fs::write(v.0.join("A.md"), format!("changed {round}")).unwrap();
            fs::write(v.0.join("pic.png"), "p".repeat(round + 1)).unwrap();
            let _ = fs::remove_file(v.0.join("Gone.md"));
            let w = app.watch.as_mut().unwrap();
            w.queue.lock().unwrap().clear(); // none of the single reports arrives
            w.pending.clear();
            if by_root {
                w.queue.lock().unwrap().push(v.0.clone());
            } else {
                w.rescan.store(true, Ordering::SeqCst);
            }
            app.take_fs_events(&ctx);
            assert_eq!(app.note(Path::new("A.md")).unwrap().text, format!("changed {round}"));
            assert!(app.note(Path::new("Gone.md")).is_none());
            assert_eq!(size(&mut app), Some(round as f64 + 1.0));
            assert!(!app.watch.as_ref().unwrap().rescan.load(Ordering::SeqCst));
        }
    }
}

/// What is no regular file is never read; a lapse in the reports trusts no remembered file;
/// a vault that cannot be watched says so.
#[cfg(test)]
mod special_files_and_lapses {
    use super::*;
    use crate::extras::review_tests::{DENY_WATCH, Vault};
    use std::sync::atomic::Ordering;

    /// `work` on a thread of its own: a read that waits for a pipe fails the test, and does
    /// not hold it for ever.
    #[cfg(unix)]
    fn within_seconds(work: impl FnOnce() + Send + 'static) {
        let (done, wait) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            work();
            let _ = done.send(());
        });
        wait.recv_timeout(Duration::from_secs(20)).expect("it failed (see above), or it waits for a pipe that no one writes to");
    }

    #[cfg(unix)]
    fn pipe(at: &Path) {
        assert!(std::process::Command::new("mkfifo").arg(at).status().unwrap().success());
        assert!(std::os::unix::fs::FileTypeExt::is_fifo(&fs::metadata(at).unwrap().file_type()));
    }

    /// The reports for `rels` arrive and settle, as from the watcher thread.
    fn reported(app: &mut App, rels: &[&str]) {
        let ctx = egui::Context::default();
        let root = app.vault.clone().unwrap();
        app.watch.as_ref().unwrap().queue.lock().unwrap().extend(rels.iter().map(|r| root.join(r)));
        app.take_fs_events(&ctx);
        app.watch.as_mut().unwrap().pending.values_mut().for_each(|at| *at -= SETTLE);
        app.take_fs_events(&ctx);
    }

    /// Put `text` into the file with the time `at`, as a sync tool that keeps times does.
    fn replace(file: &Path, text: &str, at: SystemTime) {
        fs::write(file, text).unwrap();
        fs::File::options().write(true).open(file).unwrap().set_modified(at).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_vault_with_pipes_and_devices_opens_and_lists_none_of_them() {
        within_seconds(|| {
            use std::os::unix::fs::{PermissionsExt as _, symlink};
            let all = Vault(std::env::temp_dir().join(format!("nv-special-scan-{}", std::process::id())));
            let (v, out) = (all.0.join("vault"), all.0.join("outside"));
            fs::create_dir_all(out.join("Folder")).unwrap();
            fs::create_dir_all(v.join("Sub")).unwrap();
            // what is no file to read: by its own name, in a folder, and at the end of a link
            pipe(&v.join("events.md"));
            pipe(&v.join("Sub/queue.md"));
            pipe(&v.join("pipe.png"));
            pipe(&out.join("fifo"));
            symlink(out.join("fifo"), v.join("linked pipe.md")).unwrap();
            symlink("/dev/zero", v.join("zero.md")).unwrap();
            symlink("/dev/null", v.join("null.canvas")).unwrap();
            // and what stays as it was: files, links to a file and to a folder, a link that
            // leads nowhere, and notes that cannot be read
            fs::write(v.join("A.md"), "a [[linked]]").unwrap();
            fs::write(v.join("pic.png"), "png").unwrap();
            fs::write(out.join("target.md"), "behind a link").unwrap();
            fs::write(out.join("target.png"), "png").unwrap();
            fs::write(out.join("Folder/Inner.md"), "inner").unwrap();
            symlink(out.join("target.md"), v.join("linked.md")).unwrap();
            symlink(out.join("target.png"), v.join("linked.png")).unwrap();
            symlink(out.join("Folder"), v.join("Linked folder")).unwrap();
            symlink(out.join("nothing"), v.join("dangling.md")).unwrap();
            fs::write(v.join("bytes.md"), [0xff, 0xfe, b'x']).unwrap();
            fs::write(v.join("closed.md"), "secret").unwrap();
            fs::set_permissions(v.join("closed.md"), fs::Permissions::from_mode(0o000)).unwrap();
            let closed = fs::read(v.join("closed.md")).is_err(); // (not for root)

            let mut app = App::new();
            assert!(app.open_vault(v.clone()));
            let notes: Vec<String> = app.notes.iter().map(|n| rel_str(&n.rel)).collect();
            assert_eq!(notes, ["A.md", "bytes.md", "closed.md", "dangling.md", "Linked folder/Inner.md", "linked.md"]);
            assert_eq!(app.files, [PathBuf::from("linked.png"), "pic.png".into()]);
            assert_eq!(app.folders, [PathBuf::from("Linked folder"), "Sub".into()]);
            assert_eq!(app.note(Path::new("linked.md")).unwrap().text, "behind a link");
            assert_eq!(app.note(Path::new("Linked folder/Inner.md")).unwrap().text, "inner");
            let mut unreadable = app.unreadable.clone();
            unreadable.sort();
            let expected: Vec<PathBuf> = ["bytes.md", "closed.md", "dangling.md"].iter().filter(|n| closed || **n != "closed.md").map(PathBuf::from).collect();
            assert_eq!(unreadable, expected);
            assert_eq!(app.shown_error(), None);
            // read again, by the menu and after a lapse of the watcher: the same
            app.menu_command("reload", &egui::Context::default(), &mut vec![]);
            app.watch.as_ref().unwrap().rescan.store(true, Ordering::SeqCst);
            app.take_fs_events(&egui::Context::default());
            assert_eq!(app.notes.iter().map(|n| rel_str(&n.rel)).collect::<Vec<_>>(), notes);
            // a note behind a link is written through the link, as before
            app.set_text(Path::new("linked.md"), "edited".into());
            app.flush();
            assert_eq!(fs::read_to_string(out.join("target.md")).unwrap(), "edited");
            assert!(fs::symlink_metadata(v.join("linked.md")).unwrap().is_symlink() && app.dirty.is_empty());
            fs::set_permissions(v.join("closed.md"), fs::Permissions::from_mode(0o600)).unwrap();
        });
    }

    #[cfg(unix)]
    #[test]
    fn a_note_replaced_by_a_pipe_keeps_its_edit_and_is_never_read_or_written() {
        within_seconds(|| {
            let (v, mut app) = Vault::open("special-swap", &[("A.md", b"a"), ("B.md", b"b"), ("C.canvas", b"{}")]);
            let (a, b, c) = (Path::new("A.md"), Path::new("B.md"), Path::new("C.canvas"));
            app.watch = Some(Watch::new(&v.0).expect("the system watches a folder"));
            app.open(a.into(), false);
            app.open(b.into(), true);
            app.open(c.into(), true);
            app.set_text(a, "typed".into()); // not saved yet
            let is_pipe = |name: &Path| std::os::unix::fs::FileTypeExt::is_fifo(&fs::metadata(v.0.join(name)).unwrap().file_type());
            for name in [a, b, c] {
                fs::remove_file(v.0.join(name)).unwrap();
                pipe(&v.0.join(name));
            }
            // the reports of the three files; then a lapse; then the menu: each reads the vault
            reported(&mut app, &["A.md", "B.md", "C.canvas"]);
            for round in 0..3 {
                // the edit is held, with its tab, and the user is told why it is not saved
                assert_eq!(app.note(a).unwrap().text, "typed", "{round}");
                assert!(app.dirty.contains_key(a) && is_pipe(a) && app.tabs.iter().any(|t| t.tab == Tab::Note(a.into())));
                assert!(app.error.take().is_some_and(|(msg, at)| msg.contains("it is not a regular file") && at.as_deref() == Some(a)));
                // the clean note and the canvas are no files of the vault any more
                assert!(app.note(b).is_none() && app.files.is_empty() && is_pipe(b) && is_pipe(c));
                assert!(!app.tabs.iter().any(|t| matches!(&t.tab, Tab::Note(p) | Tab::Canvas(p) if p == b || p == c)));
                assert!(!app.canvases.contains_key(c) && !app.known.contains_key(c));
                if round == 0 {
                    app.watch.as_ref().unwrap().rescan.store(true, Ordering::SeqCst);
                    app.take_fs_events(&egui::Context::default());
                } else {
                    app.menu_command("reload", &egui::Context::default(), &mut vec![]);
                }
            }
            app.error = None;
            // a save, and either answer to a conflict that was open: the pipe is not opened
            app.flush();
            assert!(app.dirty.contains_key(a) && app.error.take().is_some());
            app.add_conflict(a);
            app.answer_conflict(a, true); // Reload: nothing to take
            assert!(app.error.take().is_some() && app.conflicts == [a] && app.note(a).unwrap().text == "typed");
            app.answer_conflict(a, false); // Overwrite: not over a pipe
            assert!(app.error.take().is_some() && app.dirty.contains_key(a) && is_pipe(a));
            assert_eq!(app.note(a).unwrap().text, "typed");
            // once the pipe is gone the edit is saved; had the app been left, it was a draft
            fs::remove_file(v.0.join(a)).unwrap();
            app.flush();
            assert_eq!(fs::read_to_string(v.0.join(a)).unwrap(), "typed");
            assert!(app.dirty.is_empty() && app.error.is_none());
            app.set_text(a, "typed more".into());
            fs::remove_file(v.0.join(a)).unwrap();
            pipe(&v.0.join(a));
            assert!(app.stash_draft());
            assert_eq!(fs::read_to_string(v.0.join("A (unsaved draft).md")).unwrap(), "typed more");
            assert!(is_pipe(a));
        });
    }

    /// The watcher lost reports (an error, a request to look again, a report of the vault
    /// folder itself) while a note was replaced by a text as long, with the time it had.
    #[test]
    fn a_lapse_reads_a_note_again_whose_file_kept_its_time_and_length() {
        use notify::event::{Event, EventKind, Flag};
        let (v, mut app) = Vault::open("lapse-stamp", &[("B.md", b"b"), ("C.md", b"c")]);
        let (a, ctx) = (Path::new("A.md"), egui::Context::default());
        let at = SystemTime::now() - Duration::from_secs(3600);
        replace(&v.0.join(a), "see [[B]] #one", at);
        app.rescan();
        assert_eq!(app.note(a).unwrap().stamp, Some((at, 14)), "the note is remembered by time and length");
        let linked = |app: &App, to: &str| app.backlinks(Path::new(to)).iter().any(|n| n.rel == a);
        assert!(linked(&app, "B.md") && !linked(&app, "C.md"));
        app.watch = Some(Watch::new(&v.0).expect("the system watches a folder"));
        let lapses: [&dyn Fn() -> notify::Result<Event>; 3] = [
            &|| Err(notify::Error::generic("the queue ran over")),
            &|| Ok(Event::new(EventKind::Other).set_flag(Flag::Rescan)),
            &|| Ok(Event::new(EventKind::Any).add_path(v.0.clone())),
        ];
        for (round, lapse) in lapses.into_iter().enumerate() {
            let (to, other, tag) = if round % 2 == 0 { ("C.md", "B.md", "#two") } else { ("B.md", "C.md", "#one") };
            let text = format!("see [[{}]] {tag}", &to[..1]);
            replace(&v.0.join(a), &text, at);
            assert_eq!(fs::metadata(v.0.join(a)).map(|m| (m.modified().unwrap(), m.len())).unwrap(), (at, 14));
            // (this is what a scan that trusts its memory makes of it)
            app.rescan();
            assert_ne!(app.note(a).unwrap().text, text, "{round}");
            let w = app.watch.as_mut().unwrap();
            w.queue.lock().unwrap().clear(); // none of the single reports arrived
            w.pending.clear();
            report(lapse(), &w.queue, &w.rescan);
            app.take_fs_events(&ctx);
            let n = app.note(a).unwrap();
            assert_eq!((n.text.as_str(), n.links.as_slice(), n.tags.as_slice()), (text.as_str(), &[to[..1].to_string()][..], &[tag.to_string()][..]), "{round}");
            assert!(linked(&app, to) && !linked(&app, other), "{round}");
            assert!(app.search_hits(&tag[1..]).len() == 1 && app.conflicts.is_empty() && app.dirty.is_empty(), "{round}");
        }
    }

    /// The same replacement under an edit that is not saved, and right after a save: the
    /// lapse takes neither version away. The user is asked.
    #[test]
    fn a_lapse_over_an_edit_is_a_conflict() {
        for saved in [false, true] {
            let (v, mut app) = Vault::open(if saved { "lapse-saved" } else { "lapse-edit" }, &[("B.md", b"b")]);
            let (a, ctx) = (Path::new("A.md"), egui::Context::default());
            let at = SystemTime::now() - Duration::from_secs(3600);
            replace(&v.0.join(a), "first", at);
            app.rescan();
            app.set_text(a, "mine!".into());
            if saved {
                app.flush();
                assert!(app.dirty.is_empty());
            } else {
                assert!(app.note(a).unwrap().stamp.is_some());
            }
            let at = fs::metadata(v.0.join(a)).unwrap().modified().unwrap();
            replace(&v.0.join(a), "other", at);
            app.watch = Some(Watch::new(&v.0).expect("the system watches a folder"));
            let w = app.watch.as_mut().unwrap();
            w.queue.lock().unwrap().clear();
            w.rescan.store(true, Ordering::SeqCst);
            if saved {
                // Watcher registration can outlast the just-saved interval on a busy machine.
                app.written.get_mut(a).unwrap().1 = Instant::now();
            }
            app.take_fs_events(&ctx);
            assert_eq!(app.conflicts, [a], "{saved}");
            assert_eq!(app.note(a).unwrap().text, "mine!", "{saved}");
            assert_eq!(fs::read_to_string(v.0.join(a)).unwrap(), "other", "{saved}");
            // and it stays so over the next lapse, until there is an answer
            app.watch.as_ref().unwrap().rescan.store(true, Ordering::SeqCst);
            app.take_fs_events(&ctx);
            assert_eq!((app.note(a).unwrap().text.as_str(), fs::read_to_string(v.0.join(a)).unwrap().as_str()), ("mine!", "other"));
            app.answer_conflict(a, true);
            assert_eq!(app.note(a).unwrap().text, "other");
            assert!(app.dirty.is_empty() && app.conflicts.is_empty());
        }
    }

    #[test]
    fn a_vault_that_cannot_be_watched_is_open_and_says_why() {
        // the reason is the system's own
        let missing = std::env::temp_dir().join(format!("nv-no-such-folder-{}", std::process::id()));
        assert!(Watch::new(&missing).is_err_and(|e| !e.to_string().is_empty()));

        let (v, mut app) = Vault::open("unwatched", &[("A.md", b"a")]);
        let other = Vault(v.0.with_extension("other"));
        fs::create_dir(&other.0).unwrap();
        fs::write(other.0.join("O.md"), "o").unwrap();
        let (a, ctx) = (Path::new("A.md"), egui::Context::default());
        let told = |app: &App| app.shown_error().is_some_and(|msg| msg.contains("could not be watched (no watches left)") && msg.contains("View > Force Reload"));
        DENY_WATCH.set(true);
        // at the start and on a switch (both `switch_vault`), and on opening a vault
        for dir in [&other.0, &v.0, &other.0] {
            assert!(app.switch_vault(dir.clone()));
            assert!(app.watch.is_none() && told(&app) && !app.notes.is_empty());
        }
        assert!(app.open_vault(v.0.clone()));
        assert!(app.watch.is_none() && told(&app));
        // the vault works: a note is edited and saved
        app.set_text(a, "typed".into());
        app.flush();
        assert_eq!(fs::read_to_string(v.0.join(a)).unwrap(), "typed");
        assert!(app.dirty.is_empty() && told(&app));
        // another failure is shown first, and the notice after it, until it has been seen
        app.error = Some(("something else".into(), None));
        assert_eq!(app.shown_error().as_deref(), Some("something else"));
        app.dismiss_error();
        assert!(told(&app));
        app.dismiss_error();
        assert_eq!(app.shown_error(), None);
        // nothing arrives of an outside change, and nothing waits for it
        fs::write(v.0.join(a), "outside").unwrap();
        fs::write(v.0.join("New.md"), "new").unwrap();
        app.take_fs_events(&ctx);
        assert_eq!(app.note(a).unwrap().text, "typed");
        // Force Reload reads it, and says again that the vault is still not watched
        app.written.clear(); // (the save above was a while ago)
        app.menu_command("reload", &ctx, &mut vec![]);
        assert_eq!(app.note(a).unwrap().text, "outside");
        assert!(app.note(Path::new("New.md")).is_some() && app.watch.is_none() && told(&app));
        // once the system allows it, Force Reload watches the vault, and the notice goes
        DENY_WATCH.set(false);
        app.menu_command("reload", &ctx, &mut vec![]);
        assert!(app.watch.is_some() && app.shown_error().is_none());
        // a notice that was not looked at does not follow into a vault that is watched
        DENY_WATCH.set(true);
        assert!(app.switch_vault(other.0.clone()) && told(&app));
        DENY_WATCH.set(false);
        assert!(app.switch_vault(v.0.clone()));
        assert!(app.watch.is_some() && app.shown_error().is_none());
    }
}
