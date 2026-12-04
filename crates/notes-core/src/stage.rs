//! Saving by staging: the complete new text of a file is written into a folder of its own
//! next to it first and only then takes the file's place, so that nothing half-written ever
//! stands under its name and no change another program made at that moment is lost. A stage
//! folder that a program left behind (it was ended, the system went down) says whose it is
//! and which file it is for; what a merge writes down before it moves anything is read back
//! from the same kind of record.
use crate::fs::{move_new, open_regular, read_text, stage_name, stage_number, trash_name};
use crate::paths::{bytes_path, native_bytes_path, native_path_bytes, path_bytes};
use crate::sys::keep_meta;
use std::fs;
use std::path::{Path, PathBuf};

/// What became of a publication (see `Stage::publish`).
pub enum Published {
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
pub struct Stage {
    dir: PathBuf,
    at: PathBuf,
    lock: Option<fs::File>,
}

/// The record that a stage folder is ours.
pub(crate) const OWNER: &str = "owner";
/// It names the file the folder is for exactly as the system has the name, byte for byte
/// where the system has bytes for names.
const STAGE_RECORD: &[u8] = b"notesvault stage 2\n";
/// The record of an earlier version: the name as text, U+FFFD for whatever was not UTF-8.
pub(crate) const STAGE_RECORD_TEXT: &[u8] = b"notesvault stage 1\n";

/// A field of a record as it is written: its length, then its bytes. No byte in it (a line
/// break in a file name, say) can be taken for its end.
pub fn put_field(out: &mut Vec<u8>, bytes: &[u8]) {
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

/// Whose a folder with the name of a stage folder is.
pub enum Claim {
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

/// Whether the folder `dir` is a stage folder of the app's: one it made beside a file while
/// saving it. By its name and by the record in it, as `claim` tells one, and without taking
/// its lock: for what only needs to know that the folder holds no file of the vault. A
/// folder or file a user gave such a name is none.
pub fn is_ours(dir: &Path) -> bool {
    use std::io::Read as _;
    let Some((dir_name, number)) = dir.file_name().and_then(|n| n.to_str()).and_then(|n| Some((n, stage_number(n)?))) else { return false };
    let owner = dir.join(OWNER);
    if !fs::symlink_metadata(&owner).is_ok_and(|m| m.is_file()) {
        return false;
    }
    let mut record = vec![];
    fs::File::open(&owner).is_ok_and(|file| file.take(4096).read_to_end(&mut record).is_ok()) && stage_record_target(&record, dir_name, number).is_some()
}

/// See `Claim`. Nothing is changed by asking.
pub fn claim(dir: &Path) -> Claim {
    use std::io::Read as _;
    let Some((dir_name, number)) = dir.file_name().and_then(|n| n.to_str()).and_then(|n| Some((n, stage_number(n)?))) else { return Claim::NotOurs };
    let owner = dir.join(OWNER);
    if !fs::symlink_metadata(&owner).is_ok_and(|m| m.is_file()) {
        return Claim::NotOurs;
    }
    let Ok(mut file) = fs::OpenOptions::new().read(true).write(true).open(&owner) else { return Claim::Unsure };
    // first the lock: where it is held, the record is not ours to read. (In tests no child of
    // a test lives meanwhile: until its exec is through it holds copies of this process's
    // files, and with them the locks a test let go, `test_hooks::FORKS`.)
    #[cfg(any(test, feature = "test-hooks"))]
    let _gate = crate::test_hooks::FORKS.read().unwrap_or_else(std::sync::PoisonError::into_inner);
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
    let name = native_bytes_path(of).filter(one_name).filter(|n| rest.is_empty() && stage_name(&n.to_string_lossy(), number) == dir_name)?;
    // Historical text records may have substituted U+FFFD. Exact wide names carry a distinct prefix.
    let unclear = (text || cfg!(not(unix))) && of.utf8_chunks().any(|c| c.valid().contains('\u{FFFD}'));
    Some((merge, (!unclear).then(|| name.into_os_string())))
}

/// Let go of a stage folder that is held: it goes when nothing but its record is left in it.
/// False when something is: then it stays, record and all.
pub fn release(dir: &Path, lock: Option<fs::File>) -> bool {
    drop(lock);
    if fs::read_dir(dir).is_ok_and(|entries| entries.count() == 1) {
        let _ = fs::remove_file(dir.join(OWNER));
    }
    fs::remove_dir(dir).is_ok()
}

impl Stage {
    /// Stage `text` to take the place of the file at `at` (a link: of the file it leads to).
    pub fn new(at: &Path, text: &str) -> std::io::Result<Stage> {
        Self::make(at, text, false)
    }

    /// The folder of this stage, next to the file it is for.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// The stage of a merge: what else belongs to it is put into the folder by the merge.
    pub fn for_merge(at: &Path, text: &str) -> std::io::Result<Stage> {
        Self::make(at, text, true)
    }

    fn make(at: &Path, text: &str, merge: bool) -> std::io::Result<Stage> {
        use std::io::Write as _;
        #[cfg(any(test, feature = "test-hooks"))]
        if crate::test_hooks::DENY_STAGE.get() {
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
        // (only Unix sets the mode of a folder made)
        #[cfg_attr(not(unix), allow(unused_mut))]
        let mut private = fs::DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut private, 0o700);
        let dir = (0..).map(|i| at.with_file_name(stage_name(&name, i))).map(|d| private.create(&d).map(|_| d)).find(|r| !taken(r)).unwrap()?;
        let mut stage = Stage { dir, at, lock: None }; // on a failure below the folder goes with it
        let mut record = STAGE_RECORD.to_vec();
        put_field(&mut record, if merge { b"merge" } else { b"save" });
        put_field(&mut record, &native_path_bytes(Path::new(&native)));
        let mut owner = fs::OpenOptions::new().read(true).write(true).create_new(true).open(stage.dir.join(OWNER))?;
        // (a file system without locks: the folder is then left alone and reported if it stays behind)
        let _ = owner.try_lock();
        owner.write_all(&record)?;
        stage.lock = Some(owner);
        fs::write(stage.dir.join("new"), text)?;
        Ok(stage)
    }

    /// `publish_with`, for a file that may be gone by now.
    pub fn publish(&self, expect: Option<&dyn Fn(&str) -> bool>) -> (Published, Option<PathBuf>) {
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
    pub fn publish_with(&self, expect: Option<&dyn Fn(&str) -> bool>, must_exist: bool) -> (Published, Option<PathBuf>) {
        use std::io::ErrorKind::{AlreadyExists, InvalidData, NotFound};
        let (new, old, at) = (self.dir.join("new"), self.dir.join("old"), &self.at);
        let at_publication = || {
            #[cfg(any(test, feature = "test-hooks"))]
            if let Some(action) = crate::test_hooks::AT_PUBLICATION.take() {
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
        keep_meta(&old, &new);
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
        #[cfg(any(test, feature = "test-hooks"))]
        if let Some(action) = crate::test_hooks::AFTER_PUBLICATION.take() { action(); }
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
pub fn put_back(old: &Path, at: &Path) -> Option<PathBuf> {
    move_new(old, at).is_err().then(|| old.to_path_buf())
}

#[cfg(any(test, feature = "test-hooks"))]
#[doc(hidden)]
impl Stage {
    /// For tests: the lock on the record, to let go of it as a program that ended does.
    pub fn lock_mut(&mut self) -> &mut Option<fs::File> {
        &mut self.lock
    }
}

const MERGE_RECORD: &[u8] = b"notesvault merge 1\n";

/// What a merge writes down before it moves anything: the note that is merged, the note it
/// is merged into, and where the first one goes in the trash, all relative to the vault.
/// Each path is written with its length, so no name can run into the next one.
pub fn merge_record(source: &Path, target: &Path, bin: &Path) -> Vec<u8> {
    let mut record = MERGE_RECORD.to_vec();
    for p in [source, target, bin] {
        put_field(&mut record, &path_bytes(p));
    }
    record
}

/// Read what `merge_record` wrote, for the stage of the note at `target`. `None` unless all
/// of it is there and all of it fits together: nothing is done on the strength of a record
/// that is cut off, or that names anything but two different notes of the vault, this very
/// target, and a trash entry with the name of the source. No file is touched to find out.
pub fn decode_merge_record(record: &[u8], target: &Path) -> Option<(PathBuf, PathBuf, PathBuf)> {
    use std::path::Component;
    let mut rest = record.strip_prefix(MERGE_RECORD)?;
    let mut field = || take_field(&mut rest).and_then(bytes_path);
    let (source, to, bin) = (field()?, field()?, field()?);
    if !rest.is_empty() {
        return None;
    }
    // inside the vault as it is written: no way up, no other root
    let within = |p: &Path| p.components().next().is_some() && p.components().all(|c| matches!(c, Component::Normal(_)));
    let note = |p: &Path| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("md"));
    if ![&source, &to, &bin].into_iter().all(|p| within(p)) || to != target || source == to || !note(&source) || !note(&to) {
        return None;
    }
    // the trash entry: `.trash/Name.md`, or `.trash/3 Name.md` where that name was taken
    // (as `trash_name` makes it, which shortens a very long name for the number)
    let (name, entry) = (source.file_name()?.to_str()?, bin.file_name()?.to_str()?);
    let number = if entry == name { 0 } else { entry.split_once(' ')?.0.parse::<usize>().ok().filter(|n| *n > 0)? };
    (bin.parent() == Some(Path::new(".trash")) && entry == trash_name(name, number)).then_some((source, to, bin))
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

#[cfg(test)]
mod merge_record_tests {
    use super::*;

    #[test]
    fn merge_journal_round_trips_legal_names_without_field_ambiguity() {
        for (src, dest, bin) in [
            ("sub/S.md", "T.md", ".trash/2 S.md"),
            ("sub/章\none.md", "else/章\ntwo.md", ".trash/章\none.md"),
        ] {
            let record = merge_record(src.as_ref(), dest.as_ref(), bin.as_ref());
            assert_eq!(
                decode_merge_record(&record, dest.as_ref()),
                Some((src.into(), dest.into(), bin.into()))
            );
        }
    }

    #[test]
    fn journal_decoder_checks_all_paths_and_their_transaction_roles_before_io() {
        // These are parser inputs only. No invalid path is passed to a filesystem operation.
        let valid = ["notes/S.md", "notes/T.md", ".trash/S.md"];
        let mut invalid = vec![];
        let absolute = std::env::temp_dir().join("journal-path-placeholder");
        for i in 0..3 {
            for path in [
                absolute.to_str().unwrap(),
                "../placeholder",
                "nested/../../placeholder",
                "",
            ] {
                let mut fields = valid;
                fields[i] = path;
                invalid.push(fields);
            }
        }
        invalid.extend([
            ["notes/S.md", "notes/Other.md", ".trash/S.md"],
            ["notes/S.md", "notes/T.md", "notes/S.md"],
            ["notes/S.md", "notes/T.md", ".trash/unrelated.md"],
            ["notes/T.md", "notes/T.md", ".trash/T.md"],
        ]);
        let accepted: Vec<_> = invalid
            .into_iter()
            .filter(|[s, t, b]| {
                let record = merge_record(s.as_ref(), t.as_ref(), b.as_ref());
                decode_merge_record(&record, valid[1].as_ref()).is_some()
            })
            .collect();
        assert!(
            accepted.is_empty(),
            "invalid records accepted by the decoder: {accepted:?}"
        );
    }
}
