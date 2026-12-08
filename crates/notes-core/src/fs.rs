//! Safe file operations: whole-or-nothing writes, moves that never replace, copies that keep
//! permissions, and the file identity questions they rest on.
use crate::i18n;
use std::fs;
use std::path::{Path, PathBuf};

/// Open what stands at `path` only if it is a regular file, and without ever waiting for it.
/// A named pipe, a socket or a device, also one a link leads to (links are followed unless
/// `follow` is off), lets an open or a read wait for another program: for ever, if none
/// comes. It is asked before the open, and once more of the open file: the name may be
/// another thing's by then.
pub(crate) fn open_regular(path: &Path, open: &mut fs::OpenOptions, follow: bool) -> std::io::Result<fs::File> {
    let no_file = || std::io::Error::other(i18n::tr("it is not a regular file"));
    if !(if follow { fs::metadata(path) } else { fs::symlink_metadata(path) })?.is_file() {
        return Err(no_file());
    }
    // (O_NONBLOCK, O_NOFOLLOW) of <fcntl.h>: for what took the name after the look above
    // ponytail: other systems have the look alone; give them their flags when they matter
    #[cfg(unix)]
    {
        let flags = if cfg!(target_os = "macos") {
            Some((0x4, 0x100))
        } else if cfg!(all(target_os = "linux", any(target_arch = "x86_64", target_arch = "x86"))) {
            Some((0x800, 0x20000))
        } else if cfg!(all(target_os = "linux", any(target_arch = "aarch64", target_arch = "arm"))) {
            Some((0x800, 0x8000))
        } else {
            None
        };
        if let Some((no_wait, no_follow)) = flags {
            std::os::unix::fs::OpenOptionsExt::custom_flags(open, no_wait | if follow { 0 } else { no_follow });
        }
    }
    let file = open.open(path)?;
    if !file.metadata()?.is_file() {
        return Err(no_file());
    }
    Ok(file)
}

/// The text of a file of the vault, as `fs::read_to_string` reads it, but only of a regular
/// file (`open_regular`): whatever else has the name by now is an error, at once.
pub fn read_text(path: &Path) -> std::io::Result<String> {
    use std::io::Read as _;
    let mut text = String::new();
    open_regular(path, fs::OpenOptions::new().read(true), true)?.read_to_string(&mut text)?;
    Ok(text)
}

/// A file of the vault opened to be read piece by piece, where not all of it is wanted: of
/// a regular file only, as `read_text`.
pub fn open_read(path: &Path) -> std::io::Result<fs::File> {
    open_regular(path, fs::OpenOptions::new().read(true), true)
}

/// The first `max` bytes of a file of the vault, and whether it has more: of a regular file
/// only, as `read_text`. For what is shown of a file that is no note (`crate::content`).
pub fn read_start(path: &Path, max: usize) -> std::io::Result<(Vec<u8>, bool)> {
    use std::io::Read as _;
    let mut bytes = vec![];
    // (one byte more than is kept tells whether there is more)
    open_regular(path, fs::OpenOptions::new().read(true), true)?.take((max as u64).saturating_add(1)).read_to_end(&mut bytes)?;
    let more = bytes.len() > max;
    bytes.truncate(max);
    Ok((bytes, more))
}

/// Move a file or folder to a place that must be free: what stands there by now is never
/// replaced, and nothing half-written ever stands there. An error of the kind
/// `AlreadyExists` where the place is taken.
///
/// Within one file system that is one step (`rename_new`). Where there is no such step,
/// `place_new` does the next best thing; across file systems the bytes are copied
/// (`copy_new`), which is a write and a removal with something that can fail in between.
pub fn move_new(from: &Path, to: &Path) -> std::io::Result<()> {
    #[cfg(any(test, feature = "test-hooks"))]
    if crate::test_hooks::DENY_DRAFT_MOVE.get() && from.parent().and_then(Path::parent) == to.parent() {
        return Err(std::io::ErrorKind::PermissionDenied.into());
    }
    #[cfg(any(test, feature = "test-hooks"))]
    if crate::test_hooks::SHORT_COPY.get().is_some() {
        return copy_new(from, to); // as on a file system that can only copy
    }
    match place_new(from, to) {
        Err(e) if e.kind() == std::io::ErrorKind::CrossesDevices => copy_new(from, to),
        done => done,
    }
}

/// (a function of its own: `fs::remove_file` itself, handed on as it is, is one for the
/// one lifetime of its path, and `withdraw` takes what removes a path of any)
#[cfg(not(any(test, feature = "test-hooks")))]
fn remove_move_source(path: &Path) -> std::io::Result<()> {
    fs::remove_file(path)
}
#[cfg(any(test, feature = "test-hooks"))]
use crate::test_hooks::remove_move_source;

/// `move_new` within one file system.
pub fn place_new(from: &Path, to: &Path) -> std::io::Result<()> {
    use std::io::ErrorKind::{AlreadyExists, CrossesDevices};
    #[cfg(any(test, feature = "test-hooks"))]
    let rename = crate::test_hooks::MOVE_BACKEND.take().map_or_else(|| rename_new(from, to), |error| Err(error.into()));
    #[cfg(not(any(test, feature = "test-hooks")))]
    let rename = rename_new(from, to);
    match rename {
        Ok(()) => return Ok(()),
        Err(e) if matches!(e.kind(), AlreadyExists | CrossesDevices) => return Err(e),
        Err(_) => {} // no such step here; or a failure the next try will report as well
    }
    // A second name for the same file, which fails where that name is taken. Then the first
    // name goes: taken out of its place first (`retire`), so that what is removed is this
    // file, and not one that another program put under the name meanwhile.
    //
    // Both names can become another program's while this goes on. A regular file is
    // therefore held open from before it gets its second name: whatever the names lead to
    // later, the open file is the one that was asked for, and each name is asked whether it
    // still is that file (`is`: `None` where there is nothing to ask, as for a link, which is
    // moved as it always was).
    let pin = fs::symlink_metadata(from).is_ok_and(|m| m.is_file()).then(|| fs::File::open(from).ok()).flatten();
    let is = |p: &Path| pin.as_ref().and_then(|file| is_open_file(file, p));
    match fs::hard_link(from, to) {
        Ok(()) => {
            #[cfg(any(test, feature = "test-hooks"))]
            if let Some(sync) = crate::test_hooks::BEFORE_MOVE_UNLINK.take() {
                sync(from);
            }
            // (the file is out of its place, and the new name is not a name of it: another
            // program put a file of its own there)
            let displaced = std::cell::Cell::new(false);
            let retired = retire(from, |held| {
                let moved = same_file(held, to);
                displaced.set(!moved && is(held) == Some(true));
                Ok(moved)
            });
            #[cfg(any(test, feature = "test-hooks"))]
            if let Some(sync) = crate::test_hooks::AFTER_MOVE_UNLINK.take() {
                sync(from);
            }
            match retired {
                // The file is back where it stood, and the new name is another program's:
                // nothing moved, and that name is taken.
                Ok(false) if displaced.get() => Err(AlreadyExists.into()),
                // gone from its place; or another file stood there by then, which is back:
                // the one that was asked for is at its new place either way
                Ok(_) => Ok(()),
                // It could not be taken out of its place. Where another file stands there by
                // now and the new name is the one that was asked for, that is its only name:
                // it stays, moved.
                Err(_) if is(from) == Some(false) && is(to) == Some(true) => Ok(()),
                // Else the second name is given up, nothing moved. Given up as the first
                // name would be (`withdraw`): what goes is a second name of the file that
                // still stands at the first, and is the one held open; a file another
                // program put under the new name meanwhile stays.
                Err(e) => {
                    let _ = withdraw(to, |held| Ok(same_file(held, from) && is(held) != Some(false)), |held| fs::remove_file(held));
                    Err(e)
                }
            }
        }
        Err(e) if matches!(e.kind(), AlreadyExists | CrossesDevices) => Err(e),
        // ponytail: no second names either (or a folder): a look and a plain move, which are
        // two steps; a file put there between them would be replaced
        Err(_) if fs::symlink_metadata(to).is_ok() => Err(AlreadyExists.into()),
        Err(_) => fs::rename(from, to),
    }
}

/// Take the file at `from` out of its place for good, after it got its new place by other
/// means. It is moved into a folder of our own first, in one step: from then on its old name
/// is free, and whatever appears under that name is another file. Only then `ours` looks at
/// what was taken out. If it is the file that was moved, it is removed (`true`). If it is
/// another one, which a program put there in the meantime, it goes back to its place and
/// stays (`false`). Looking first and removing by name afterwards could remove the wrong
/// file, however short the time between the two.
// ponytail: a crash between the two steps leaves the file in the hidden folder next to its
// place; give that folder an ownership record like a stage's if this ever has to be recovered
pub fn retire(from: &Path, ours: impl FnOnce(&Path) -> std::io::Result<bool>) -> std::io::Result<bool> {
    withdraw(from, ours, remove_move_source)
}

/// `retire`, with the step that removes the file once it is known to be ours. Also for a
/// move that is undone: the name it gave is taken back the same way, so that what is removed
/// is the file that was put there, and never one that another program put there since.
pub fn withdraw(from: &Path, ours: impl FnOnce(&Path) -> std::io::Result<bool>, remove: impl FnOnce(&Path) -> std::io::Result<()>) -> std::io::Result<bool> {
    let (dir, held) = loop {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = from.with_file_name(format!(".nv-{}-{n}.out", std::process::id()));
        match fs::create_dir(&dir) {
            Ok(()) => break (dir.clone(), dir.join("retired")),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    };
    let out = fs::rename(from, &held).and_then(|_| match ours(&held) {
        Ok(true) => {
            // It has left its place and stands at its new one. If this last name of it
            // cannot be removed, that is a spare name left in a hidden folder, not a move
            // that failed.
            let _ = remove(&held);
            Ok(true)
        }
        // another file, or one that could not be looked at: back where it stood
        other => place_new(&held, from).and(other),
    });
    let _ = fs::remove_dir(&dir);
    out
}

/// A new, empty file of our own next to `beside`, under a name no one else has. A `private`
/// one is made for its owner alone, in the one step that makes it: there is no moment at
/// which another user could open it. (It gets the permissions it is meant to have later.)
pub fn temp_beside(beside: &Path, private: bool) -> std::io::Result<(PathBuf, fs::File)> {
    let mut new = fs::OpenOptions::new();
    new.write(true).create_new(true);
    #[cfg(unix)]
    if private {
        std::os::unix::fs::OpenOptionsExt::mode(&mut new, 0o600);
    }
    let _ = private;
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    loop {
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let path = beside.with_file_name(format!(".nv-{}-{n}.tmp", std::process::id()));
        match new.open(&path) {
            Ok(file) => return Ok((path, file)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
}

/// Write a new file, whole: the bytes go into a file of our own next to it, which takes the
/// name only when all of them are written, and only if the name is still free. Whatever
/// fails, nothing half-written stands under the name, and nothing was replaced.
pub fn write_new(to: &Path, bytes: &[u8]) -> std::io::Result<()> {
    write_whole(to, bytes, None, place_new)
}

/// `write_new`, for a file that is its owner's alone to read, from before the first byte is
/// in it (where the system has such a thing).
pub fn write_new_private(to: &Path, bytes: &[u8]) -> std::io::Result<()> {
    #[cfg(unix)]
    return write_whole(to, bytes, Some(std::os::unix::fs::PermissionsExt::from_mode(0o600)), place_new);
    #[cfg(not(unix))]
    write_new(to, bytes)
}

/// Write a file the user chose to replace (an export), whole: as `write_new`, but the
/// finished file takes the name over from what stands there. Whatever fails, what stood
/// there stays as it was. As a plain write would: a link is written through (it stays, the
/// file it leads to is replaced), a file that may not be written is not, and the new file
/// has the permissions of the old one from before the first byte is in it.
// ponytail: owner, ACLs, extended attributes and other hard links of the old file do not
// carry over; that would take writing in place, which cannot be whole-or-nothing
pub fn write_replacing(to: &Path, bytes: &[u8]) -> std::io::Result<()> {
    replacing(to, bytes, false)
}

/// `write_replacing`, for a save of a file of the vault: the new file also takes over what
/// the old one has besides its bytes (`sys::keep_meta`: when it was made, its tags), so that
/// it stays the same note to the eye.
pub fn write_over(to: &Path, bytes: &[u8]) -> std::io::Result<()> {
    replacing(to, bytes, true)
}

fn replacing(to: &Path, bytes: &[u8], meta: bool) -> std::io::Result<()> {
    let mut to = to.to_path_buf();
    for hops in 0.. {
        let Ok(target) = fs::read_link(&to) else { break };
        if hops == 40 {
            return Err(std::io::Error::other("too many levels of symbolic links"));
        }
        to = to.parent().unwrap_or(Path::new("")).join(target);
    }
    let old = match fs::metadata(&to) {
        Ok(meta) => {
            fs::OpenOptions::new().write(true).open(&to)?; // may it be written at all?
            Some(meta.permissions())
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(e),
    };
    write_whole(&to, bytes, old, |tmp, to| {
        if meta {
            crate::sys::keep_meta(to, tmp);
        }
        fs::rename(tmp, to)
    })
}

/// The bytes go into a file of our own next to `to`, which gets `permissions` while it is
/// still empty; `place` gives it the name once all of the bytes are written.
fn write_whole(to: &Path, bytes: &[u8], permissions: Option<fs::Permissions>, place: impl FnOnce(&Path, &Path) -> std::io::Result<()>) -> std::io::Result<()> {
    use std::io::Write as _;
    let (tmp, mut file) = temp_beside(to, permissions.is_some())?;
    if let Some(Err(e)) = permissions.map(|p| file.set_permissions(p)) {
        drop(file);
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    fn all(file: &mut fs::File, bytes: &[u8]) -> std::io::Result<()> {
        #[cfg(any(test, feature = "test-hooks"))]
        if let Some(count) = crate::test_hooks::SHORT_COPY.take() {
            file.write_all(&bytes[..count.min(bytes.len())])?;
            return Err(std::io::ErrorKind::StorageFull.into());
        }
        file.write_all(bytes)
    }
    // (on the disk before it gets the name: after a power cut the name holds all of it or
    // what stood there before, never an empty file)
    let written = all(&mut file, bytes).and_then(|_| file.sync_all());
    drop(file);
    #[cfg(any(test, feature = "test-hooks"))]
    if let Some(hook) = crate::test_hooks::BEFORE_NEW_FILE.get() {
        hook(to);
    }
    let placed = written.and_then(|_| place(&tmp, to));
    if placed.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    placed
}

/// Pass the bytes of one open file on to another: a piece at a time, however large the file
/// is. (The tests count what is read from the source, and can cut the copy short.)
fn stream(from: &fs::File, to: &mut fs::File) -> std::io::Result<u64> {
    #[cfg(any(test, feature = "test-hooks"))]
    {
        use std::io::Read as _;
        let mut from = crate::test_hooks::MeasuredRead(from.try_clone()?);
        if let Some(count) = crate::test_hooks::SHORT_COPY.take() {
            std::io::copy(&mut from.take(count as u64), to)?;
            return Err(std::io::ErrorKind::StorageFull.into());
        }
        std::io::copy(&mut from, to)
    }
    #[cfg(not(any(test, feature = "test-hooks")))]
    {
        let mut from = from;
        std::io::copy(&mut from, to)
    }
}

/// Copy the open file `source` to the first of the places `names` gives that is free: whole
/// and without replacing anything, as `write_new` writes a file. The copy is made once, out
/// of sight; where a name is taken at the moment the copy is to get it, the same copy gets
/// the next one. A name counts as taken whatever stands under it, also a link that leads
/// nowhere. Where the copy is; `AlreadyExists` when no name was free.
pub fn copy_to_free(source: &fs::File, names: impl Iterator<Item = PathBuf>) -> std::io::Result<PathBuf> {
    copy_held(source, names).map(|(to, _)| to)
}

/// Give the open file `to` the permissions of the open file `from`: a copy lets no one read
/// or write whom the file it is a copy of does not. An error where that cannot be had.
fn keep_permissions(from: &fs::File, to: &fs::File) -> std::io::Result<()> {
    let want = from.metadata()?.permissions();
    #[cfg(any(test, feature = "test-hooks"))]
    let set = if crate::test_hooks::DENY_COPY_MODE.get() {
        // as where every file is open to everyone, whatever it was made with
        #[cfg(unix)]
        to.set_permissions(std::os::unix::fs::PermissionsExt::from_mode(0o666))?;
        Err(std::io::ErrorKind::PermissionDenied.into())
    } else {
        to.set_permissions(want.clone())
    };
    #[cfg(not(any(test, feature = "test-hooks")))]
    let set = to.set_permissions(want.clone());
    // A file system that keeps no permissions of its own refuses: that is no failure while
    // what the copy has there opens it to no one the source is closed to.
    #[cfg(unix)]
    if set.is_err() {
        use std::os::unix::fs::PermissionsExt as _;
        if to.metadata()?.permissions().mode() & !want.mode() & 0o066 == 0 {
            return Ok(());
        }
    }
    set
}

/// `copy_to_free`; also the copy itself, still open: by that it is told later whether the
/// file under the name is still this one (`copy_new`).
///
/// The copy is made for its owner alone (`temp_beside`), has the permissions of the source
/// from before the first byte is in it, and gets them once more when all bytes are there (the source may have been closed to others
/// meanwhile). Where it cannot have them nothing is copied, or the copy is given up: what
/// only its owner may read never stands anywhere for others to read.
fn copy_held(source: &fs::File, names: impl Iterator<Item = PathBuf>) -> std::io::Result<(PathBuf, fs::File)> {
    let mut names = names.filter(|to| fs::symlink_metadata(to).is_err());
    let Some(first) = names.next() else { return Err(std::io::ErrorKind::AlreadyExists.into()) };
    let (tmp, mut file) = temp_beside(&first, true)?;
    if let Err(e) = keep_permissions(source, &file) {
        drop(file);
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    #[cfg(any(test, feature = "test-hooks"))]
    if let Some(observe) = crate::test_hooks::COPY_ATTEMPT.get() {
        observe(&first);
    }
    let copied = stream(source, &mut file).and_then(|_| keep_permissions(source, &file));
    let placed = copied.and_then(|_| {
        for to in std::iter::once(first).chain(names) {
            match place_new(&tmp, &to) {
                Ok(()) => return Ok((to, file)),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        }
        Err(std::io::ErrorKind::AlreadyExists.into())
    });
    if placed.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    placed
}

/// Copy a file to a new place, whole and without replacing anything (see `copy_to_free`).
pub fn copy_in(src: &Path, to: &Path) -> std::io::Result<()> {
    copy_to_free(&fs::File::open(src)?, std::iter::once(to.to_path_buf())).map(|_| ())
}

/// True when two files hold the same bytes, read a piece at a time. The first one is the
/// source of a copy, as in `stream`.
fn same_bytes(source: &Path, copy: &Path) -> std::io::Result<bool> {
    let (a, mut b) = (fs::File::open(source)?, fs::File::open(copy)?);
    #[cfg(any(test, feature = "test-hooks"))]
    let mut a = crate::test_hooks::MeasuredRead(a);
    #[cfg(not(any(test, feature = "test-hooks")))]
    let mut a = a;
    // one piece of each: filled as far as the file goes, then compared
    fn fill(from: &mut impl std::io::Read, piece: &mut [u8]) -> std::io::Result<usize> {
        let mut got = 0;
        while got < piece.len() {
            match from.read(&mut piece[got..])? {
                0 => break,
                n => got += n,
            }
        }
        Ok(got)
    }
    let (mut pa, mut pb) = (vec![0u8; 64 * 1024], vec![0u8; 64 * 1024]);
    loop {
        let (na, nb) = (fill(&mut a, &mut pa)?, fill(&mut b, &mut pb)?);
        if na != nb || pa[..na] != pb[..nb] {
            return Ok(false);
        }
        if na == 0 {
            return Ok(true);
        }
    }
}

/// `move_new` where the bytes must be copied (another file system). The copy is finished
/// out of sight before it takes the name. Then the source is taken out of its place
/// (`retire`) and goes if it is, byte for byte, what was copied. A file that another program
/// put there meanwhile goes back and stays: the one that was asked for has been moved. A
/// source that was written to while it was copied goes back as well, and the copy, which is
/// not what the file holds any more, is given up: that move did not happen.
///
/// The new name may be another program's by then as well (it moved the copy away, or
/// replaced it). Then the source stays, too: it is not removed for a file that is not its
/// copy. And giving the copy up never removes by name: the file under the name is taken out
/// of its place and goes only if it is the very file that was written here (`withdraw`);
/// any other one is back in its place and stays. Where that cannot be told, it stays.
fn copy_new(from: &Path, to: &Path) -> std::io::Result<()> {
    let source = fs::File::open(from)?;
    let (_, copy) = copy_held(&source, std::iter::once(to.to_path_buf()))?;
    #[cfg(any(test, feature = "test-hooks"))]
    if let Some(sync) = crate::test_hooks::AFTER_COPY_PLACED.take() {
        sync(to);
    }
    let another = std::cell::Cell::new(false);
    let retired = retire(from, |held| {
        another.set(is_open_file(&source, held) == Some(false));
        Ok(!another.get() && is_open_file(&copy, to) != Some(false) && same_bytes(held, to)?)
    });
    match retired {
        Ok(true) => Ok(()),
        Ok(false) if another.get() => Ok(()),
        gone => {
            let _ = withdraw(to, |held| Ok(is_open_file(&copy, held) == Some(true)), |held| fs::remove_file(held));
            gone.and(Err(std::io::Error::other(i18n::tr("it was changed while it was being moved"))))
        }
    }
}

/// The name a file gets in the trash: its own, or with a number in front where that is
/// taken. A name that is as long as a name may be is shortened for the number, keeping its
/// ending.
pub fn trash_name(name: &str, i: usize) -> String {
    if i == 0 {
        return name.to_string();
    }
    let front = format!("{i} ");
    let (stem, ext) = name.rfind('.').filter(|at| *at > 0).map_or((name, ""), |at| name.split_at(at));
    let mut end = stem.len().min(255usize.saturating_sub(front.len() + ext.len()));
    while !stem.is_char_boundary(end) {
        end -= 1;
    }
    format!("{front}{}{ext}", &stem[..end])
}

/// The stage folder of the file `name`: `.name.saving`, or `.name.saving-1` and so on. Only
/// the beginning of a long name goes into it, so that it is a name the file system takes
/// whatever the file is called; which file a folder is for stands in its record.
pub fn stage_name(name: &str, i: usize) -> String {
    let mut end = name.len().min(200);
    while !name.is_char_boundary(end) {
        end -= 1;
    }
    if i == 0 { format!(".{}.saving", &name[..end]) } else { format!(".{}.saving-{i}", &name[..end]) }
}

/// Whether `dir_name` is the name of a stage folder: one the app makes beside a file while
/// it saves it, and takes away again. What is in one is no file of the vault.
pub fn is_stage_name(dir_name: &str) -> bool {
    stage_number(dir_name).is_some()
}

/// The number of a stage folder of that name, when it has the name of one.
pub(crate) fn stage_number(dir_name: &str) -> Option<usize> {
    let (name, n) = dir_name.strip_prefix('.')?.rsplit_once(".saving")?;
    if name.is_empty() {
        return None;
    }
    if n.is_empty() { Some(0) } else { n.strip_prefix('-').filter(|d| !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit()))?.parse().ok().filter(|i| *i > 0) }
}

/// What the system says an open file is: its volume and its file index.
#[cfg(windows)]
fn file_id(file: &std::fs::File) -> Option<(u32, u32, u32)> {
    use std::os::windows::io::AsRawHandle as _;
    // BY_HANDLE_FILE_INFORMATION, <fileapi.h>: thirteen DWORDs, of which the eighth is
    // dwVolumeSerialNumber and the last two are nFileIndexHigh and nFileIndexLow
    unsafe extern "system" {
        fn GetFileInformationByHandle(file: *mut std::ffi::c_void, info: *mut [u32; 13]) -> i32;
    }
    let mut info = [0u32; 13];
    // SAFETY: the handle is open for the call, and `info` has the size of the structure
    (unsafe { GetFileInformationByHandle(file.as_raw_handle() as *mut _, &mut info) } != 0).then_some((info[7], info[11], info[12]))
}

/// True when both paths name the same file: one file under two names (a hard link), not two
/// files with the same bytes. Told by what the file system says the file is (device and file
/// number; on Windows volume and file index), never by comparing contents: two files that
/// were made independently can hold the same bytes. False where that cannot be asked, so a
/// file whose identity is unknown is never taken for ours.
pub fn same_file(a: &Path, b: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt as _;
        let (Ok(ma), Ok(mb)) = (std::fs::symlink_metadata(a), std::fs::symlink_metadata(b)) else { return false };
        ma.dev() == mb.dev() && ma.ino() == mb.ino()
    }
    #[cfg(windows)]
    {
        let id = |p: &Path| file_id(&std::fs::File::open(p).ok()?);
        matches!((id(a), id(b)), (Some(x), Some(y)) if x == y)
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = (a, b);
        false
    }
}

/// Whether `path` names the file that is open as `file`: the very file, as `same_file` tells
/// it. `None` where that cannot be asked.
pub fn is_open_file(file: &std::fs::File, path: &Path) -> Option<bool> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt as _;
        let (open, there) = (file.metadata().ok()?, std::fs::symlink_metadata(path).ok()?);
        Some(open.dev() == there.dev() && open.ino() == there.ino())
    }
    #[cfg(windows)]
    {
        // (a link is not followed: it is another file than the one it leads to)
        if std::fs::symlink_metadata(path).ok()?.is_symlink() {
            return Some(false);
        }
        Some(file_id(file)? == file_id(&std::fs::File::open(path).ok()?)?)
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = (file, path);
        None
    }
}

/// Move a file or folder to a place that must be free, in one step of the file system: there
/// is no moment with two names or with none, the thing moved is the one that stood at
/// `from` (not a later one of that name), and what stands at `to` is never replaced. An
/// error of the kind `AlreadyExists` where the place is taken; another error where the
/// system or the file system has no such step, or the move fails for a reason of its own.
pub fn rename_new(from: &Path, to: &Path) -> std::io::Result<()> {
    #[cfg(any(target_os = "macos", all(target_os = "linux", target_env = "gnu")))]
    {
        use std::os::unix::ffi::OsStrExt as _;
        let c = |p: &Path| std::ffi::CString::new(p.as_os_str().as_bytes()).map_err(|_| std::io::Error::from(std::io::ErrorKind::InvalidInput));
        let (from, to) = (c(from)?, c(to)?);
        #[cfg(target_os = "macos")]
        let done = {
            // renamex_np(2), <sys/stdio.h>: RENAME_EXCL is 0x4
            unsafe extern "C" {
                fn renamex_np(from: *const std::ffi::c_char, to: *const std::ffi::c_char, flags: std::ffi::c_uint) -> std::ffi::c_int;
            }
            // SAFETY: both are NUL-terminated paths that live through the call
            unsafe { renamex_np(from.as_ptr(), to.as_ptr(), 0x4) }
        };
        #[cfg(target_os = "linux")]
        let done = {
            // renameat2(2): AT_FDCWD is -100, RENAME_NOREPLACE is 1
            unsafe extern "C" {
                fn renameat2(from_dir: std::ffi::c_int, from: *const std::ffi::c_char, to_dir: std::ffi::c_int, to: *const std::ffi::c_char, flags: std::ffi::c_uint) -> std::ffi::c_int;
            }
            // SAFETY: both are NUL-terminated paths that live through the call
            unsafe { renameat2(-100, from.as_ptr(), -100, to.as_ptr(), 1) }
        };
        if done == 0 { Ok(()) } else { Err(std::io::Error::last_os_error()) }
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt as _;
        // MoveFileExW without MOVEFILE_REPLACE_EXISTING and without MOVEFILE_COPY_ALLOWED
        unsafe extern "system" {
            fn MoveFileExW(from: *const u16, to: *const u16, flags: u32) -> i32;
        }
        let w = |p: &Path| p.as_os_str().encode_wide().chain(Some(0)).collect::<Vec<u16>>();
        let (from, to) = (w(from), w(to));
        // SAFETY: both are NUL-terminated wide strings that live through the call
        if unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), 0) } != 0 { Ok(()) } else { Err(std::io::Error::last_os_error()) }
    }
    #[cfg(not(any(target_os = "macos", all(target_os = "linux", target_env = "gnu"), windows)))]
    {
        let _ = (from, to);
        Err(std::io::ErrorKind::Unsupported.into())
    }
}
