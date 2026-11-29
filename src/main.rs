// A fast, local-first Markdown notes app: a vault is a plain folder of .md files.
#![allow(deprecated)]
// A GUI program on Windows: no console window next to the app window. Debug builds keep the
// console so panics and prints stay visible while developing.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod base_glue;
mod bases;
mod canvas;
mod complete;
mod demo;
mod export;
mod extras;
mod i18n;
mod icons;
mod mathtext;
mod md;
mod media;
mod menu;
mod mermaid;
mod panes;
mod props;
mod sys;
mod vaults;
mod watch;

use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, FontId, Id, Key, KeyboardShortcut, Modifiers, Pos2, Rect, RichText, Sense, Stroke, TextFormat, Vec2,
    text::LayoutJob,
};
use md::{Click, Pal, Rx, bold, pal};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

// ---------- notes ----------

#[derive(Clone)]
struct Note {
    rel: PathBuf,
    name: String,
    text: String,
    links: Vec<String>,
    tags: Vec<String>,
    /// (level, text, line)
    headings: Vec<(usize, String, usize)>,
    aliases: Vec<String>,
    /// When its file was last changed and how long it was, when the note was read from it:
    /// a scan that finds both unchanged keeps the note as it is (see `scan`). `None` for
    /// what must be read again in any case.
    stamp: Option<(SystemTime, u64)>,
}

impl Note {
    fn new(rel: PathBuf, text: String) -> Self {
        let name = rel.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let mut n = Note { rel, name, text, links: vec![], tags: vec![], headings: vec![], aliases: vec![], stamp: None };
        n.reparse();
        n
    }
    /// Read links, tags, headings and aliases from the text. What of them is another one
    /// now: the aliases, the headings (their texts), the links. Most edits change none.
    fn reparse(&mut self) -> [bool; 3] {
        let was = (std::mem::take(&mut self.aliases), std::mem::take(&mut self.headings), std::mem::take(&mut self.links));
        self.read();
        let titles = |h: &[(usize, String, usize)]| h.iter().map(|(_, t, _)| t.clone()).collect::<Vec<_>>();
        [was.0 != self.aliases, titles(&was.1) != titles(&self.headings), was.2 != self.links]
    }
    fn read(&mut self) {
        self.links = md::wikilinks(&self.text).into_iter().map(|(t, _)| t).collect();
        self.headings.clear();
        // the properties are read once: the tags, the aliases and where the body starts are of that one reading
        let (properties, body_start) = props::parse(&self.text).unwrap_or_default();
        // tags from the properties first, then #tags in the body
        self.tags = props::tags_of(&properties);
        self.aliases = properties.iter().filter(|p| matches!(p.key.to_lowercase().as_str(), "aliases" | "alias")).flat_map(|p| props::items(&p.val)).filter(|a| !a.is_empty()).collect();
        let mut fence = false;
        for (ln, line) in self.text.split('\n').enumerate().skip(body_start) {
            if line.trim_start().starts_with("```") {
                fence = !fence;
                continue;
            } else if fence {
                continue;
            }
            // a heading is a heading and has its tags: "# Plan #work" is tagged as a line of text is
            let heading = md::heading(line);
            if let Some((lvl, h)) = heading {
                self.headings.push((lvl, h.to_string(), ln));
            }
            for t in md::tags_in(heading.map_or(line, |(_, h)| h)) {
                if !self.tags.contains(&t) {
                    self.tags.push(t);
                }
            }
        }
    }
}

/// Open what stands at `path` only if it is a regular file, and without ever waiting for it.
/// A named pipe, a socket or a device, also one a link leads to (links are followed unless
/// `follow` is off), lets an open or a read wait for another program: for ever, if none
/// comes. It is asked before the open, and once more of the open file: the name may be
/// another thing's by then.
fn open_regular(path: &Path, open: &mut fs::OpenOptions, follow: bool) -> std::io::Result<fs::File> {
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
fn read_text(path: &Path) -> std::io::Result<String> {
    use std::io::Read as _;
    let mut text = String::new();
    open_regular(path, fs::OpenOptions::new().read(true), true)?.read_to_string(&mut text)?;
    Ok(text)
}

/// Move a file or folder to a place that must be free: what stands there by now is never
/// replaced, and nothing half-written ever stands there. An error of the kind
/// `AlreadyExists` where the place is taken.
///
/// Within one file system that is one step (`sys::rename_new`). Where there is no such step,
/// `place_new` does the next best thing; across file systems the bytes are copied
/// (`copy_new`), which is a write and a removal with something that can fail in between.
fn move_new(from: &Path, to: &Path) -> std::io::Result<()> {
    #[cfg(test)]
    if extras::review_tests::DENY_DRAFT_MOVE.get() && from.parent().and_then(Path::parent) == to.parent() {
        return Err(std::io::ErrorKind::PermissionDenied.into());
    }
    #[cfg(test)]
    if extras::review_tests::SHORT_COPY.get().is_some() {
        return copy_new(from, to); // as on a file system that can only copy
    }
    match place_new(from, to) {
        Err(e) if e.kind() == std::io::ErrorKind::CrossesDevices => copy_new(from, to),
        done => done,
    }
}

#[cfg(not(test))]
use std::fs::remove_file as remove_move_source;
#[cfg(test)]
use extras::review_tests::remove_move_source;

/// `move_new` within one file system.
fn place_new(from: &Path, to: &Path) -> std::io::Result<()> {
    use std::io::ErrorKind::{AlreadyExists, CrossesDevices};
    #[cfg(test)]
    let rename = extras::review_tests::MOVE_BACKEND.take().map_or_else(|| sys::rename_new(from, to), |error| Err(error.into()));
    #[cfg(not(test))]
    let rename = sys::rename_new(from, to);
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
    let is = |p: &Path| pin.as_ref().and_then(|file| sys::is_open_file(file, p));
    match fs::hard_link(from, to) {
        Ok(()) => {
            #[cfg(test)]
            if let Some(sync) = extras::review_tests::BEFORE_MOVE_UNLINK.take() {
                sync(from);
            }
            // (the file is out of its place, and the new name is not a name of it: another
            // program put a file of its own there)
            let displaced = std::cell::Cell::new(false);
            let retired = retire(from, |held| {
                let moved = sys::same_file(held, to);
                displaced.set(!moved && is(held) == Some(true));
                Ok(moved)
            });
            #[cfg(test)]
            if let Some(sync) = extras::review_tests::AFTER_MOVE_UNLINK.take() {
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
                    let _ = withdraw(to, |held| Ok(sys::same_file(held, from) && is(held) != Some(false)), |held| fs::remove_file(held));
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
fn retire(from: &Path, ours: impl FnOnce(&Path) -> std::io::Result<bool>) -> std::io::Result<bool> {
    withdraw(from, ours, |held| remove_move_source(held))
}

/// `retire`, with the step that removes the file once it is known to be ours. Also for a
/// move that is undone: the name it gave is taken back the same way, so that what is removed
/// is the file that was put there, and never one that another program put there since.
fn withdraw(from: &Path, ours: impl FnOnce(&Path) -> std::io::Result<bool>, remove: impl FnOnce(&Path) -> std::io::Result<()>) -> std::io::Result<bool> {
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
fn temp_beside(beside: &Path, private: bool) -> std::io::Result<(PathBuf, fs::File)> {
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
fn write_new(to: &Path, bytes: &[u8]) -> std::io::Result<()> {
    write_whole(to, bytes, None, place_new)
}

/// Write a file the user chose to replace (an export), whole: as `write_new`, but the
/// finished file takes the name over from what stands there. Whatever fails, what stood
/// there stays as it was. As a plain write would: a link is written through (it stays, the
/// file it leads to is replaced), a file that may not be written is not, and the new file
/// has the permissions of the old one from before the first byte is in it.
// ponytail: owner, ACLs, extended attributes and other hard links of the old file do not
// carry over; that would take writing in place, which cannot be whole-or-nothing
fn write_replacing(to: &Path, bytes: &[u8]) -> std::io::Result<()> {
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
    write_whole(&to, bytes, old, |tmp, to| fs::rename(tmp, to))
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
    let written = (|| {
        #[cfg(test)]
        if let Some(count) = extras::review_tests::SHORT_COPY.take() {
            file.write_all(&bytes[..count.min(bytes.len())])?;
            return Err(std::io::ErrorKind::StorageFull.into());
        }
        file.write_all(bytes)
    })();
    drop(file);
    #[cfg(test)]
    if let Some(hook) = extras::review_tests::BEFORE_NEW_FILE.get() {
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
    #[cfg(test)]
    {
        use std::io::Read as _;
        let mut from = extras::review_tests::MeasuredRead(from.try_clone()?);
        if let Some(count) = extras::review_tests::SHORT_COPY.take() {
            std::io::copy(&mut from.take(count as u64), to)?;
            return Err(std::io::ErrorKind::StorageFull.into());
        }
        std::io::copy(&mut from, to)
    }
    #[cfg(not(test))]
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
fn copy_to_free(source: &fs::File, names: impl Iterator<Item = PathBuf>) -> std::io::Result<PathBuf> {
    copy_held(source, names).map(|(to, _)| to)
}

/// Give the open file `to` the permissions of the open file `from`: a copy lets no one read
/// or write whom the file it is a copy of does not. An error where that cannot be had.
fn keep_permissions(from: &fs::File, to: &fs::File) -> std::io::Result<()> {
    let want = from.metadata()?.permissions();
    #[cfg(test)]
    let set = if extras::review_tests::DENY_COPY_MODE.get() {
        // as where every file is open to everyone, whatever it was made with
        #[cfg(unix)]
        to.set_permissions(std::os::unix::fs::PermissionsExt::from_mode(0o666))?;
        Err(std::io::ErrorKind::PermissionDenied.into())
    } else {
        to.set_permissions(want.clone())
    };
    #[cfg(not(test))]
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
    #[cfg(test)]
    if let Some(observe) = extras::review_tests::COPY_ATTEMPT.get() {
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
fn copy_in(src: &Path, to: &Path) -> std::io::Result<()> {
    copy_to_free(&fs::File::open(src)?, std::iter::once(to.to_path_buf())).map(|_| ())
}

/// True when two files hold the same bytes, read a piece at a time. The first one is the
/// source of a copy, as in `stream`.
fn same_bytes(source: &Path, copy: &Path) -> std::io::Result<bool> {
    let (a, mut b) = (fs::File::open(source)?, fs::File::open(copy)?);
    #[cfg(test)]
    let mut a = extras::review_tests::MeasuredRead(a);
    #[cfg(not(test))]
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
    #[cfg(test)]
    if let Some(sync) = extras::review_tests::AFTER_COPY_PLACED.take() {
        sync(to);
    }
    let another = std::cell::Cell::new(false);
    let retired = retire(from, |held| {
        another.set(sys::is_open_file(&source, held) == Some(false));
        Ok(!another.get() && sys::is_open_file(&copy, to) != Some(false) && same_bytes(held, to)?)
    });
    match retired {
        Ok(true) => Ok(()),
        Ok(false) if another.get() => Ok(()),
        gone => {
            let _ = withdraw(to, |held| Ok(sys::is_open_file(&copy, held) == Some(true)), |held| fs::remove_file(held));
            gone.and(Err(std::io::Error::other(i18n::tr("it was changed while it was being moved"))))
        }
    }
}

/// The name a file gets in the trash: its own, or with a number in front where that is
/// taken. A name that is as long as a name may be is shortened for the number, keeping its
/// ending.
fn trash_name(name: &str, i: usize) -> String {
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

/// A saved version that differs from the rescan is no longer on disk.
fn reconcile_saved_notes<'a>(written: &mut HashMap<PathBuf, (String, Instant)>, notes: impl Iterator<Item = &'a Note>) {
    for n in notes {
        if written.get(&n.rel).is_some_and(|(w, _)| *w != n.text) {
            written.remove(&n.rel);
        }
    }
}

fn rel_str(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/")
}

/// What stands before a path that is written out byte for byte (`coded`).
const CODED: &str = "\u{1}path:";

/// A path as one line of text for the settings, read back as exactly that path by
/// `text_path`. Where the text of the path already is that (nearly every path), it is
/// written as it always was, and an earlier version reads it as well. A path that its text
/// does not give back, or whose text would not stay one field of one line (a `\` in a name
/// where `/` parts the folders, bytes that are not UTF-8, a tab, a line break), is written
/// byte for byte behind `CODED`: `%XX` for `%`, for every control character and for every
/// byte that is no text.
fn coded(p: &Path, plain: String) -> String {
    if !plain.contains(char::is_control) && Path::new(&plain) == p {
        return plain;
    }
    let hex = |out: &mut String, bytes: &[u8]| bytes.iter().for_each(|b| out.push_str(&format!("%{b:02X}")));
    let mut out = CODED.to_string();
    for chunk in extras::native_path_bytes(p).utf8_chunks() {
        for c in chunk.valid().chars() {
            if c == '%' || c.is_control() {
                hex(&mut out, c.encode_utf8(&mut [0; 4]).as_bytes());
            } else {
                out.push(c);
            }
        }
        hex(&mut out, chunk.invalid());
    }
    out
}

/// `coded` for a vault or another place on the disk.
fn path_text(p: &Path) -> String {
    coded(p, p.to_string_lossy().into_owned())
}

/// `coded` for a file of the vault: with `/` between the folders on every system.
fn rel_text(p: &Path) -> String {
    coded(p, rel_str(p))
}

/// Whether `c` stands for itself in the target of a wiki link wherever the link is written:
/// it ends no target (`|`, `#`, `]`), opens no code or formula, and is no escape.
fn link_plain(c: char) -> bool {
    c.is_alphanumeric() || " -_.,/()'&=@~!;".contains(c)
}

/// The exact target of a link to the file `rel` of the vault: `/` and its path as it is on
/// disk (`rel_text`), with `%XX` for whatever a link would read as something else. It means
/// that file and no other (`LinkIndex::resolve`), whatever names, aliases and other files
/// there are: `[[/pic.png]]` is the picture at the top of the vault, `[[/a%23b.png]]` is
/// `a#b.png`. Written where the name or the path alone would lead elsewhere (`App::link_to`).
fn exact_link(rel: &Path) -> String {
    let text = rel_text(rel);
    let last = text.len() - text.chars().next_back().map_or(0, char::len_utf8);
    let mut out = String::from("/");
    for (i, c) in text.char_indices() {
        // (a space at the end would be trimmed away)
        if link_plain(c) && !(c == ' ' && i == last) {
            out.push(c);
        } else {
            c.encode_utf8(&mut [0; 4]).bytes().for_each(|b| out.push_str(&format!("%{b:02X}")));
        }
    }
    out
}

/// The file an exact target names (`exact_link`), `None` for a target that is not exact.
fn exact_target(target: &str) -> Option<PathBuf> {
    text_path(&sys::pct_decode(target.trim().strip_prefix('/')?))
}

/// The path that `path_text` or `rel_text` wrote, or an earlier version wrote as plain
/// text. `None` for what stands behind `CODED` and is not what `coded` writes.
fn text_path(text: &str) -> Option<PathBuf> {
    let Some(mut rest) = text.strip_prefix(CODED).map(str::as_bytes) else { return Some(PathBuf::from(text)) };
    let mut bytes = Vec::new();
    while let Some((&b, tail)) = rest.split_first() {
        if b != b'%' {
            bytes.push(b);
            rest = tail;
            continue;
        }
        let digits = tail.get(..2).filter(|d| d.iter().all(u8::is_ascii_hexdigit))?;
        bytes.push(u8::from_str_radix(std::str::from_utf8(digits).ok()?, 16).ok()?);
        rest = &tail[2..];
    }
    extras::native_bytes_path(&bytes)
}

/// The bookmarks as the settings hold them: a line each, the vault, a tab, the file.
fn bookmarks_text(marks: &[(PathBuf, PathBuf)]) -> String {
    marks.iter().map(|(v, r)| format!("{}\t{}", path_text(v), rel_text(r))).collect::<Vec<_>>().join("\n")
}

fn bookmarks_from(text: &str) -> Vec<(PathBuf, PathBuf)> {
    text.lines().filter_map(|l| l.split_once('\t')).filter_map(|(v, r)| Some((text_path(v)?, text_path(r)?))).collect()
}

#[cfg(test)]
thread_local!(pub(crate) static TEST_NOW: std::cell::RefCell<Option<jiff::Zoned>> = const { std::cell::RefCell::new(None) });

/// The local time of one operation. Read it once per operation, so its date and time agree;
/// the zone offset is the one in force at that instant (never a cached one).
pub(crate) fn now() -> jiff::Zoned {
    #[cfg(test)]
    if let Some(z) = TEST_NOW.with(|n| n.borrow().clone()) {
        return z;
    }
    jiff::Zoned::now()
}

/// (YYYY-MM-DD, HH:MM) of one local "now".
pub(crate) fn date_time() -> (String, String) {
    let z = now();
    (z.strftime("%Y-%m-%d").to_string(), z.strftime("%H:%M").to_string())
}

/// 2568 -> "2,568"
fn thousands(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// Read the folder `dir` of the vault at `root` into the lists. `had` holds the notes as they
/// were read before: one whose file has the same time and length as then is taken from
/// there, not read and worked through again. That is most of a large vault on most scans.
///
/// `above` holds where `dir` and the folders above it really are, the vault first: a linked
/// folder that leads back to one of them is left out, or the scan would never end. Only a
/// link is asked where it leads; an ordinary folder is its parent's place and its name.
///
/// A folder that cannot be listed whole at this moment (no permission, a disk that does not
/// answer) is not an empty one: it is put into `blind`, and nothing of it into the lists. One
/// that is gone is gone.
fn scan(root: &Path, dir: &Path, above: &mut Vec<PathBuf>, notes: &mut Vec<Note>, files: &mut Vec<PathBuf>, folders: &mut Vec<PathBuf>, unreadable: &mut Vec<PathBuf>, stages: &mut Vec<PathBuf>, blind: &mut Vec<PathBuf>, had: &mut HashMap<PathBuf, Note>) {
    let entries: Vec<fs::DirEntry> = match fs::read_dir(dir).and_then(|rd| rd.collect()) {
        Ok(entries) => entries,
        Err(e) => {
            if dir == root || e.kind() != std::io::ErrorKind::NotFound {
                blind.push(dir.strip_prefix(root).unwrap().to_path_buf());
            }
            return;
        }
    };
    for e in entries {
        let p = e.path();
        let name = e.file_name();
        let name = name.to_string_lossy();
        // what kind of entry it is comes with the listing; only a link must be followed, and
        // where it leads is asked without opening anything
        let linked = e.file_type().is_ok_and(|t| t.is_symlink());
        let kind = if linked { fs::metadata(&p).map(|m| m.file_type()) } else { e.file_type() };
        let is_dir = kind.as_ref().is_ok_and(|t| t.is_dir());
        if name.starts_with('.') {
            // .trash, .git, app settings; and what a save left behind that was cut short
            if is_dir && watch::stage_number(&name).is_some() {
                stages.push(p);
            }
            continue;
        }
        let rel = p.strip_prefix(root).unwrap().to_path_buf();
        if is_dir {
            let real = if linked { fs::canonicalize(&p).ok() } else { above.last().map(|a| a.join(e.file_name())) };
            // ponytail: a folder linked into a loop is not shown at all; list it empty if it should be seen
            let Some(real) = real.filter(|r| !above.contains(r)) else { continue };
            folders.push(rel);
            above.push(real);
            scan(root, &p, above, notes, files, folders, unreadable, stages, blind, had);
            above.pop();
        } else if kind.is_ok_and(|t| !t.is_file()) {
            // A named pipe, a socket, a device, also at the end of a link: no note and no
            // attachment, whatever its name. Reading one waits for another program, for
            // ever if none comes. (A link that leads nowhere, or an entry that does not say
            // what it is, is listed as before: a note of that name is one that cannot be read.)
        } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("md")) {
            let stamp = if linked { fs::metadata(&p) } else { e.metadata() }.ok().and_then(|m| Some((m.modified().ok()?, m.len())));
            match had.remove(&rel) {
                Some(n) if n.stamp.is_some() && n.stamp == stamp => notes.push(n),
                _ => {
                    // a note that cannot be read (not UTF-8, no permission) is listed, but never written
                    let text = read_text(&p);
                    let readable = text.is_ok();
                    if !readable {
                        unreadable.push(rel.clone());
                    }
                    let mut n = Note::new(rel, text.unwrap_or_default());
                    // Remembered only for a file that had been at rest for a while: one
                    // written this very moment can be written again without its time
                    // changing, where the file system keeps time in whole seconds.
                    n.stamp = stamp.filter(|(at, _)| readable && at.elapsed().is_ok_and(|age| age > Duration::from_secs(2)));
                    notes.push(n);
                }
            }
        } else {
            files.push(rel);
        }
    }
}

/// What a folder holds, as the file tree shows it: its folders, and its notes and files with
/// the name and the badge they are shown with, each in the order they are shown in.
#[derive(Default)]
struct Folder {
    folders: Vec<PathBuf>,
    items: Vec<(String, PathBuf, String)>,
}

/// The graph view: one dot per note, where it stands, and the links between them. Made once
/// for a state of the notes and their links, then only moved: nothing is looked up by path
/// or searched for while it is drawn.
struct Graph {
    made: Made,
    /// the notes, in the order of the list: so a dot keeps its place when the list changes
    rels: Vec<PathBuf>,
    pos: Vec<Vec2>,
    vel: Vec<Vec2>,
    /// one per link, by the positions of its two notes
    edges: Vec<(u32, u32)>,
    /// how many links each note has
    deg: Vec<f32>,
    /// nothing moves any more: no forces are worked out until the graph is made anew
    settled: bool,
}

/// How strongly the dot at `p` is pushed away by `mass` dots at `from`.
fn push(p: Vec2, from: Vec2, mass: f32) -> Vec2 {
    let d = p - from;
    let dist2 = d.length_sq().max(25.0);
    d / dist2.sqrt() * (2500.0 / dist2) * mass
}

/// The force that pushes each dot away from all the others. Up to a good thousand dots
/// every pair is worked out. Beyond that the plane is divided into squares within squares
/// (Barnes and Hut): a square that is far away, for its size, pushes as one dot of its
/// weight, which makes n·log n of n².
fn repulsion(pos: &[Vec2]) -> Vec<Vec2> {
    let mut force = vec![Vec2::ZERO; pos.len()];
    if pos.len() <= 1200 {
        for i in 0..pos.len() {
            for j in i + 1..pos.len() {
                let f = push(pos[i], pos[j], 1.0);
                force[i] += f;
                force[j] -= f;
            }
        }
        return force;
    }
    // a square: its middle and half its side, the dots in it (their sum, their number), its
    // four quarters once it is divided (0: not there), and the dot that is alone in it
    struct Cell {
        mid: Vec2,
        half: f32,
        sum: Vec2,
        mass: f32,
        kids: [u32; 4],
        dot: u32,
    }
    const NONE: u32 = u32::MAX;
    fn cell(mid: Vec2, half: f32) -> Cell {
        Cell { mid, half, sum: Vec2::ZERO, mass: 0.0, kids: [0; 4], dot: NONE }
    }
    /// The quarter of the square `at` that `q` lies in, made if it is not there yet.
    fn quarter(cells: &mut Vec<Cell>, at: usize, q: Vec2) -> usize {
        let (mid, half) = (cells[at].mid, cells[at].half / 2.0);
        let (right, low) = (q.x > mid.x, q.y > mid.y);
        let k = right as usize + 2 * low as usize;
        if cells[at].kids[k] == 0 {
            cells.push(cell(mid + Vec2::new(if right { half } else { -half }, if low { half } else { -half }), half));
            cells[at].kids[k] = (cells.len() - 1) as u32;
        }
        cells[at].kids[k] as usize
    }
    let (lo, hi) = pos.iter().fold((Vec2::splat(f32::MAX), Vec2::splat(f32::MIN)), |(lo, hi), p| (lo.min(*p), hi.max(*p)));
    let mut cells = vec![cell((lo + hi) / 2.0, ((hi - lo).max_elem() / 2.0).max(1.0))];
    for (i, p) in pos.iter().enumerate() {
        let mut at = 0;
        loop {
            cells[at].sum += *p;
            cells[at].mass += 1.0;
            if cells[at].mass == 1.0 {
                cells[at].dot = i as u32; // alone in this square
                break;
            }
            if cells[at].half < 0.01 {
                break; // dots on one spot: they stay one weight
            }
            // the square is divided: the dot that was alone in it goes one step down first
            let alone = std::mem::replace(&mut cells[at].dot, NONE);
            if alone != NONE {
                let q = pos[alone as usize];
                let k = quarter(&mut cells, at, q);
                cells[k].sum += q;
                cells[k].mass += 1.0;
                cells[k].dot = alone;
            }
            at = quarter(&mut cells, at, *p);
        }
    }
    let mut todo = vec![];
    for (i, p) in pos.iter().enumerate() {
        todo.push(0u32);
        while let Some(at) = todo.pop() {
            let c = &cells[at as usize];
            let weight = c.sum / c.mass;
            if c.dot == i as u32 {
                // the dot itself
            } else if c.dot != NONE || c.half * 2.0 < 0.8 * (*p - weight).length() {
                force[i] += push(*p, weight, c.mass); // one other dot, or a square far away
            } else if c.kids == [0; 4] {
                // dots on one spot; this one may be among them
                let among = (c.mid - *p).abs().max_elem() <= c.half;
                force[i] += push(*p, weight, c.mass - among as u8 as f32);
            } else {
                todo.extend(c.kids.iter().filter(|k| **k != 0));
            }
        }
    }
    force
}

/// For `App::made_of`.
const ALIASES: usize = 0;
const NAMES: usize = 1;
const LINKS: usize = 2;

/// What a cache made from the notes and files was made from (see `App::made_from`).
type Made = (u64, usize, usize);

/// Where each note stands in a list of notes, and how long that list was when this was read
/// (`usize::MAX`: to be read again).
type NoteIndex = std::cell::RefCell<(usize, HashMap<PathBuf, usize>)>;

/// Where the note at `rel` stands in `notes`. That is looked up, not searched for: the
/// positions are read once, and again only when the list has another length or another
/// order by now. (Whatever fills the list anew says so: see `rescan`.) The tests count every
/// note that is looked at here.
fn find_note(notes: &[Note], index: &NoteIndex, rel: &Path) -> Option<usize> {
    let visit = || {
        #[cfg(test)]
        extras::review_tests::NOTE_VISITS.with(|visits| visits.set(visits.get() + 1));
    };
    let mut ix = index.borrow_mut();
    let read = |ix: &mut (usize, HashMap<PathBuf, usize>)| {
        ix.1.clear();
        for (i, n) in notes.iter().enumerate() {
            visit();
            ix.1.entry(n.rel.clone()).or_insert(i); // the first one, as a search finds it
        }
        ix.0 = notes.len();
    };
    if ix.0 != notes.len() {
        read(&mut ix);
    }
    let i = *ix.1.get(rel)?;
    visit();
    if notes[i].rel == rel {
        return Some(i);
    }
    read(&mut ix); // the list was put into another order
    ix.1.get(rel).copied()
}

/// The link targets of the vault without the note texts: resolves many links cheaply
/// (every link drawn on every frame, rewriting links when files move). A link means the note
/// of that path, else of that name, else of that alias, else the attachment of that path or
/// name; of several, the first one in the list.
#[derive(Default)]
struct LinkIndex {
    path: HashMap<String, PathBuf>,
    name: HashMap<String, PathBuf>,
    alias: HashMap<String, PathBuf>,
    /// attachments by path and by file name
    file: HashMap<String, PathBuf>,
    /// how many notes share a name
    names: HashMap<String, usize>,
    /// every note and file, for a link that names one by its exact path (`exact_link`)
    all: HashSet<PathBuf>,
}

impl LinkIndex {
    fn new(notes: &[Note], files: &[PathBuf]) -> Self {
        Self::build(notes.iter().map(|n| (&n.rel, &n.aliases)), files)
    }
    /// From the paths and aliases of the notes, in the order of the note list. This also
    /// answers what links will mean in a vault that is not on disk yet (after a move).
    fn build<'a>(notes: impl Iterator<Item = (&'a PathBuf, &'a Vec<String>)>, files: &[PathBuf]) -> Self {
        let mut ix = LinkIndex::default();
        // the first one in the list wins
        for (rel, aliases) in notes {
            ix.all.insert(rel.clone());
            ix.path.entry(rel_str(&rel.with_extension("")).to_lowercase()).or_insert_with(|| rel.clone());
            let name = rel.file_stem().unwrap_or_default().to_string_lossy().to_lowercase();
            *ix.names.entry(name.clone()).or_default() += 1;
            ix.name.entry(name).or_insert_with(|| rel.clone());
            for a in aliases {
                ix.alias.entry(a.to_lowercase()).or_insert_with(|| rel.clone());
            }
        }
        for f in files {
            ix.all.insert(f.clone());
            ix.file.entry(rel_str(f).to_lowercase()).or_insert_with(|| f.clone());
            if let Some(n) = f.file_name() {
                ix.file.entry(n.to_string_lossy().to_lowercase()).or_insert_with(|| f.clone());
            }
        }
        ix
    }
    fn resolve(&self, target: &str) -> Option<PathBuf> {
        if target.trim().starts_with('/') {
            // that very file, or none: nothing else answers to an exact path
            return exact_target(target).filter(|rel| self.all.contains(rel));
        }
        let t = target.trim().to_lowercase();
        let t_md = t.trim_end_matches(".md");
        self.path.get(t_md).or_else(|| self.name.get(t_md)).or_else(|| self.alias.get(t_md)).or_else(|| self.file.get(&t)).cloned()
    }
}

/// Rank a file for the switcher by its name, then by its path.
fn fuzzy_rank(q: &str, name: &str, rel: &Path) -> Option<usize> {
    md::fuzzy(q, name).or_else(|| md::fuzzy(q, &rel_str(rel)).map(|s| s + 50))
}

/// The document of a canvas file: an empty file is a new canvas, `None` is one that does not parse.
fn canvas_doc(text: &str) -> Option<canvas::Doc> {
    if text.trim().is_empty() { Some(Default::default()) } else { canvas::Doc::parse(text) }
}

/// Whether `text` is a canvas or a base the app can show and write back. What is not is left
/// alone: saving the empty stand-in would replace it.
fn file_reads(rel: &Path, text: &str) -> bool {
    if rel.extension().is_some_and(|x| x.eq_ignore_ascii_case("canvas")) { canvas_doc(text).is_some() } else { bases::Base::parse(text).error.is_none() }
}

// ---------- app state ----------

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Live,
    Source,
    Reading,
}

#[derive(Clone, PartialEq, Debug)]
enum Tab {
    Empty,
    Note(PathBuf),
    Canvas(PathBuf),
    Base(PathBuf),
    File(PathBuf),
    Graph,
    /// web viewer with its address
    Web(String),
}

struct TabS {
    tab: Tab,
    mode: Mode,
    /// Which tab this is, whatever it shows and wherever it stands: what belongs to the tab
    /// itself (the address being typed, the web page) is kept by it. No two tabs share one.
    id: u64,
}

impl TabS {
    fn new(tab: Tab, mode: Mode) -> Self {
        static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        TabS { tab, mode, id: N.fetch_add(1, std::sync::atomic::Ordering::Relaxed) }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum LeftView {
    Files,
    Search,
    Bookmarks,
}
#[derive(Clone, Copy, PartialEq)]
enum RightView {
    Backlinks,
    Outgoing,
    Outline,
    Tags,
}
#[derive(Clone, Copy, PartialEq)]
enum PKind {
    Switcher,
    Commands,
    Templates,
    CanvasNote,
    Merge,
    MoveTo,
    SaveWorkspace,
    Workspaces,
}

#[derive(Clone)]
enum Act {
    Open(PathBuf, bool),
    OpenLink(String),
    NewNote(PathBuf),
    NewCanvas,
    NewFolder(PathBuf),
    NewTab,
    Rename(PathBuf, String),
    AskDelete(PathBuf),
    ToggleTask(PathBuf, usize),
    Search(String),
    Graph,
    Daily,
    Palette(PKind),
    InsertTemplate(PathBuf),
    CanvasAddNote(PathBuf),
    ToggleReading,
    ToggleLiveSource,
    SetMode(Mode),
    ToggleLeft,
    ToggleRight,
    CloseTab(usize),
    Settings,
    ToggleTheme,
    OpenVault,
    ScrollTo(usize),
    RenameCurrent,
    DeleteCurrent,
    Back,
    Forward,
    StartEdit(PathBuf, usize, usize),
    StopEdit(usize),
    CollapseAll,
    // UI helpers
    ToggleFolder(PathBuf),
    SelectTab(usize),
    /// put the tab at .0 into slot .1 of the strip (before the tab now at that index)
    MoveTab(usize, usize),
    StartRename(PathBuf),
    RenameBuf(String),
    AppendLine,
    ToggleBookmark(PathBuf),
    NewBase(PathBuf),
    InsertBase,
    AddProperty,
    SwitchVault(PathBuf),
    ManageVaults(bool),
    ForgetVault(PathBuf),
    CreateVault,
    Fold(usize),
    FoldAll(bool),
    Find(bool),
    Slides,
    RandomNote,
    UniqueNote,
    MergeInto(PathBuf),
    Extract,
    SaveWorkspace(String),
    LoadWorkspace(String),
    Move(PathBuf, PathBuf),
    CopyUri,
    Recovery,
    Split(bool),
    PopOut,
    /// fold one more level (true) or one less
    FoldStep(bool),
    /// run a menu bar command by id
    Menu(&'static str),
    DocBacklinks,
    RightView(RightView),
    /// show a file in the file list (open its folders, scroll to it)
    Reveal(PathBuf),
    ToggleStacked,
    OpenWeb(String),
}

fn key_hint(k: &str) -> String {
    if cfg!(target_os = "macos") { format!("⌘{k}") } else { format!("Ctrl+{k}") }
}

fn commands() -> Vec<(&'static str, String, Act)> {
    vec![
        ("Create new note", key_hint("N"), Act::NewNote(PathBuf::new())),
        ("Create new canvas", String::new(), Act::NewCanvas),
        ("Open quick switcher", key_hint("O"), Act::Palette(PKind::Switcher)),
        ("Toggle reading view", key_hint("E"), Act::ToggleReading),
        ("Toggle Live Preview/Source mode", String::new(), Act::ToggleLiveSource),
        ("Open graph view", key_hint("G"), Act::Graph),
        ("Open today's daily note", String::new(), Act::Daily),
        ("Insert template", String::new(), Act::Palette(PKind::Templates)),
        ("Search in all files", key_hint("⇧F"), Act::Search(String::new())),
        ("Toggle left sidebar", String::new(), Act::ToggleLeft),
        ("Toggle right sidebar", String::new(), Act::ToggleRight),
        ("New tab", key_hint("T"), Act::NewTab),
        ("Close current tab", key_hint("W"), Act::CloseTab(usize::MAX)),
        ("Navigate back", String::new(), Act::Back),
        ("Navigate forward", String::new(), Act::Forward),
        ("Rename file", String::new(), Act::RenameCurrent),
        ("Delete current file", String::new(), Act::DeleteCurrent),
        ("Bookmark/unbookmark current file", String::new(), Act::ToggleBookmark(PathBuf::new())),
        ("Add file property", String::new(), Act::AddProperty),
        ("Bases: Create new base", String::new(), Act::NewBase(PathBuf::from("\u{1}here"))),
        ("Bases: Insert new base", String::new(), Act::InsertBase),
        ("Search current file", key_hint("F"), Act::Find(false)),
        ("Search and replace in current file", if cfg!(target_os = "macos") { "⌥⌘F".into() } else { "Ctrl+H".into() }, Act::Find(true)),
        ("Fold all headings and lists", String::new(), Act::FoldAll(true)),
        ("Unfold all headings and lists", String::new(), Act::FoldAll(false)),
        ("Slides: Start presentation", String::new(), Act::Slides),
        ("Open random note", String::new(), Act::RandomNote),
        ("Create new unique note", String::new(), Act::UniqueNote),
        ("Note composer: Merge current file with another file…", String::new(), Act::Palette(PKind::Merge)),
        ("Note composer: Extract current selection", String::new(), Act::Extract),
        ("Workspaces: Save layout…", String::new(), Act::Palette(PKind::SaveWorkspace)),
        ("Workspaces: Load layout…", String::new(), Act::Palette(PKind::Workspaces)),
        ("Copy NotesVault URL", String::new(), Act::CopyUri),
        ("Split right", String::new(), Act::Split(false)),
        ("Split down", String::new(), Act::Split(true)),
        ("Toggle stacked tabs", String::new(), Act::ToggleStacked),
        ("Open current tab in new window", String::new(), Act::PopOut),
        ("Open web viewer", String::new(), Act::OpenWeb(String::new())),
        ("File recovery: Open saved snapshots", String::new(), Act::Recovery),
        ("Open another vault", String::new(), Act::OpenVault),
        ("Manage vaults", String::new(), Act::ManageVaults(true)),
        ("Open settings", key_hint(","), Act::Settings),
        ("Toggle light/dark mode", String::new(), Act::ToggleTheme),
    ]
}

struct App {
    vault: Option<PathBuf>,
    notes: Vec<Note>,
    files: Vec<PathBuf>,
    folders: Vec<PathBuf>,
    collapsed: HashSet<PathBuf>,
    tabs: Vec<TabS>,
    active: usize,
    hist: Vec<Tab>,
    hist_pos: usize,
    /// notes, canvases and bases whose text is not on disk yet, each with the time its save is
    /// due. An entry leaves only when the text is written, put into a draft, or given up by
    /// the user (Reload in a conflict, a restored snapshot).
    dirty: HashMap<PathBuf, Instant>,
    /// the changes could be saved nowhere: quitting asks first
    quit_ask: bool,
    quit_anyway: bool,
    /// The title being typed, per title field (window and place in it): two notes side by
    /// side, or one note shown twice, each keep their own text until the field is left.
    titles: HashMap<(egui::ViewportId, Id), String>,
    /// `notesvault://` links taken from the system that are still to be followed.
    pub(crate) links: Vec<String>,
    /// Links that name a vault several known vaults are called: each waits for a choice.
    pub(crate) link_choices: Vec<(String, Vec<PathBuf>)>,
    left: bool,
    right: bool,
    left_w: f32,
    left_view: LeftView,
    right_view: RightView,
    search: String,
    focus_search: bool,
    palette: Option<(PKind, String, usize)>,
    canvas_pos: Vec2,
    confirm_delete: Option<PathBuf>,
    renaming: Option<(PathBuf, String)>,
    settings: bool,
    settings_page: usize,
    dark: bool,
    font_size: f32,
    readable: bool,
    default_mode: Mode,
    default_reading: bool,
    template_folder: String,
    attach_folder: String,
    scroll_to: Option<usize>,
    /// The note whose title field takes the keyboard next (where the keys go).
    focus_title: Option<PathBuf>,
    live_edit: Option<(PathBuf, usize, usize)>,
    /// the pane or window the block is edited in (`view_key`): the same note shown in
    /// another one stays rendered there
    live_view: (usize, egui::ViewportId),
    /// What tells the editors of a note from those of every other one: a number the note
    /// keeps when it is renamed or moved, and that no other note ever gets, neither one
    /// made at its path later nor the note of that path in another vault. The undo history
    /// and the selection of its editors are kept under it (`editor_id`).
    // ponytail: egui keeps the state of an editor that is gone (a few texts for undo); drop
    // it from the context's data when a note goes if that adds up
    doc_ids: HashMap<PathBuf, u64>,
    doc_n: u64,
    /// the panes of the main window are being drawn: `pane_key` says which one
    in_panes: bool,
    edit_buf: String,
    edit_focus: bool,
    canvases: HashMap<PathBuf, canvas::View>,
    /// the graph as it is laid out, for the notes and links it was made from
    graph: Option<Graph>,
    graph_pan: Vec2,
    graph_zoom: f32,
    shot: Option<(PathBuf, usize)>,
    shot_done: Arc<Mutex<bool>>,
    ac: complete::Ac,
    edit_click: Option<Pos2>,
    /// (vault path, file inside the vault)
    /// (vault, file in it)
    bookmarks: Vec<(PathBuf, PathBuf)>,
    menu_q: menu::Queue,
    edit_op: Option<complete::EditOp>,
    help: bool,
    /// known vaults (shown in the vault switcher and manager)
    vaults: Vec<PathBuf>,
    /// saved tabs per vault path
    /// the open tabs of each vault (`session`)
    sessions: HashMap<PathBuf, String>,
    manage: bool,
    /// "create vault" form: name and parent folder
    new_vault: Option<(String, Option<PathBuf>)>,
    /// open the vault dropdown once (test pictures only)
    show_switcher: bool,
    props: props::PropUi,
    /// open .base files with their view state
    bases: HashMap<PathBuf, (bases::Base, bases::ui::BaseUi)>,
    /// bumped whenever note contents or the file list change
    data_gen: u64,
    index_cache: Option<(Made, std::rc::Rc<bases::expr::Index>)>,
    /// the notes edited since `index_cache` was made, while nothing else changed (`None`:
    /// something else did, and the index is read anew): see `base_index`
    index_touched: Option<Vec<PathBuf>>,
    /// counts the changes of the notes' aliases, of their headings or aliases, and of their
    /// links or aliases (see `reshaped`)
    shape_gen: [u64; 3],
    /// counts the scans of the vault: what is made from the lists of files alone depends on it
    lists_gen: u64,
    /// what each folder holds, as the file tree shows it
    tree_cache: std::cell::RefCell<Option<((u64, usize, usize, usize), std::rc::Rc<HashMap<PathBuf, Folder>>)>>,
    /// the names `[[` completes to
    names_cache: std::cell::RefCell<Option<(Made, std::rc::Rc<Vec<String>>)>>,
    /// view state of bases embedded in notes
    embed_states: std::rc::Rc<std::cell::RefCell<HashMap<String, bases::ui::BaseUi>>>,
    /// folded lines per note
    // ponytail: folds are kept by line number; edits above a fold can shift it.
    folds: HashMap<PathBuf, Vec<usize>>,
    find: Option<extras::FindBar>,
    /// presentation: note and slide number
    slides: Option<(PathBuf, usize)>,
    snap_minutes: u32,
    snap_days: u32,
    recovery_sel: Option<(String, Option<i64>)>,
    /// where the snapshots of an earlier version's folder go, as chosen for that folder (see `SnapEntry`)
    recovery_dest: Option<(String, PathBuf)>,
    /// custom hotkeys: command name, keys
    hotkeys: Vec<(String, Modifiers, Key)>,
    recording: Option<String>,
    hotkey_filter: String,
    unique_folder: String,
    /// saved layouts by name
    workspaces: BTreeMap<String, String>,
    workspace: String,
    theme: usize,
    accent: Option<Color32>,
    /// all panes; the focused one's tabs are in `tabs` (see panes.rs)
    panes: Vec<panes::Pane>,
    focus: usize,
    split_down: bool,
    stacked: bool,
    popouts: Vec<panes::PopOut>,
    popout_n: u64,
    /// pane being drawn (POPOUT_PANE in a separate window)
    pane_key: usize,
    /// the tab being drawn is the one the keyboard works on: the active tab of the focused
    /// pane (or of a window of its own). A base shown elsewhere leaves the keys alone.
    keys_here: bool,
    /// the address being typed in each web tab (by `TabS::id`), with the address of the tab
    /// it was typed over: a tab that went on to another page shows that page's address
    web_bufs: HashMap<u64, (String, String)>,
    /// the web pages drawn this frame: tab, address, place
    web_want: Vec<(u64, String, Rect)>,
    /// The web tabs whose native view is to be seen after this frame (`sync_webviews`).
    web_shown: HashSet<u64>,
    /// open http links in the web viewer instead of the browser
    web_links: bool,
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    /// the native view of each web tab (by `TabS::id`) with the address it shows
    webviews: HashMap<u64, (wry::WebView, String, u16)>,
    /// Edit ▸ Substitutions
    smart_quotes: bool,
    smart_dashes: bool,
    text_replace: bool,
    on_top: bool,
    ribbon: bool,
    devtools: bool,
    release_notes: bool,
    debug_info: bool,
    speech: Option<std::process::Child>,
    /// "Backlinks in document": linked mentions below the note
    doc_backlinks: bool,
    /// file to scroll to in the file list
    reveal: Option<PathBuf>,
    /// recently opened files (absolute paths), newest first
    recent: Vec<PathBuf>,
    /// system change notifications for the vault folder (see watch.rs)
    watch: Option<watch::Watch>,
    /// why the open vault is not watched, until the user has seen it (`watch_vault`)
    watch_error: Option<String>,
    /// the text last written per file, and when: our own changes are not outside changes
    written: HashMap<PathBuf, (String, Instant)>,
    /// open canvases and bases as last read from or written to disk
    known: HashMap<PathBuf, String>,
    /// notes with a pending edit: the text their file held before it (see `is_ours`)
    seen: HashMap<PathBuf, String>,
    /// files changed on disk and here at the same time, in the order they were noticed: the
    /// user is asked about one after the other, and none is written before its answer
    conflicts: Vec<PathBuf>,
    /// files that could not be read (not UTF-8, a broken canvas): shown as such and never written
    unreadable: Vec<PathBuf>,
    /// folders that could not be listed when the vault was last read (see `scan`): what was
    /// seen of them before stays, and they are read again at `blind_due`
    blind: Vec<PathBuf>,
    blind_due: Instant,
    /// something failed that the user must know about: the message, and the file whose save failed
    error: Option<(String, Option<PathBuf>)>,
    link_cache: std::cell::RefCell<Option<(Made, std::rc::Rc<LinkIndex>)>>,
    back_cache: std::cell::RefCell<Option<(Made, std::rc::Rc<HashMap<PathBuf, Vec<usize>>>)>>,
    /// the notes that name the given note without linking to it (where they stand in `notes`)
    mention_cache: std::cell::RefCell<Option<(Made, PathBuf, std::rc::Rc<Vec<usize>>)>>,
    /// the notes a search finds, each with its first matching lines
    search_cache: std::cell::RefCell<Option<(Made, String, std::rc::Rc<Vec<(usize, Vec<String>)>>)>>,
    /// where each note stands in `notes`, and how long that list was when this was read
    /// (`usize::MAX`: to be read again; see `note_at`)
    note_ix: NoteIndex,
    /// the snapshot page as last drawn: the note, when its snapshots were listed, the list
    /// (time and file), and the snapshot that is shown with the time and length of its file
    #[allow(clippy::type_complexity)]
    snap_shown: std::cell::RefCell<Option<(String, Instant, Vec<(i64, PathBuf)>, Option<((PathBuf, SystemTime, u64), Result<String, String>)>)>>,
    /// the notes that have snapshots, as last listed (see `snapshot_files`)
    snap_list: std::cell::RefCell<Option<(Instant, Vec<extras::SnapEntry>)>>,
    /// when the last snapshot of a note was made, as far as that was asked (see `snapshot`)
    snapped: std::cell::RefCell<HashMap<PathBuf, i64>>,
    /// stage folders the last scan found: of a save or merge that was cut short (see `recover`)
    stages: Vec<PathBuf>,
    /// canvases held without a tab, for an edit made from outside them (their cards followed
    /// a move): they go again once that edit is on disk
    held: HashSet<PathBuf>,
}

impl App {
    fn new() -> Self {
        App {
            vault: None,
            notes: vec![],
            files: vec![],
            folders: vec![],
            collapsed: HashSet::new(),
            tabs: vec![],
            active: 0,
            hist: vec![],
            hist_pos: 0,
            dirty: HashMap::new(),
            quit_ask: false,
            quit_anyway: false,
            titles: HashMap::new(),
            links: vec![],
            link_choices: vec![],
            left: true,
            right: false,
            left_w: 290.0,
            left_view: LeftView::Files,
            right_view: RightView::Backlinks,
            search: String::new(),
            focus_search: false,
            palette: None,
            canvas_pos: Vec2::ZERO,
            confirm_delete: None,
            renaming: None,
            settings: false,
            settings_page: 0,
            dark: true,
            font_size: 16.0,
            readable: true,
            default_mode: Mode::Live,
            default_reading: false,
            template_folder: "Templates".into(),
            attach_folder: String::new(),
            scroll_to: None,
            focus_title: None,
            live_edit: None,
            live_view: (0, egui::ViewportId::ROOT),
            doc_ids: HashMap::new(),
            doc_n: 0,
            in_panes: false,
            edit_buf: String::new(),
            edit_focus: false,
            canvases: HashMap::new(),
            graph: None,
            graph_pan: Vec2::ZERO,
            graph_zoom: 1.0,
            shot: None,
            shot_done: Arc::new(Mutex::new(false)),
            ac: complete::Ac::default(),
            edit_click: None,
            bookmarks: vec![],
            menu_q: menu::Queue::default(),
            edit_op: None,
            help: false,
            vaults: vec![],
            sessions: HashMap::new(),
            manage: false,
            new_vault: None,
            show_switcher: false,
            props: props::PropUi::default(),
            bases: HashMap::new(),
            data_gen: 0,
            index_cache: None,
            index_touched: None,
            shape_gen: [0; 3],
            lists_gen: 0,
            tree_cache: Default::default(),
            names_cache: Default::default(),
            embed_states: Default::default(),
            folds: HashMap::new(),
            find: None,
            slides: None,
            snap_minutes: 5,
            snap_days: 7,
            recovery_sel: None,
            recovery_dest: None,
            hotkeys: vec![],
            recording: None,
            hotkey_filter: String::new(),
            unique_folder: String::new(),
            workspaces: BTreeMap::new(),
            workspace: String::new(),
            theme: 0,
            accent: None,
            panes: vec![panes::Pane::default()],
            focus: 0,
            split_down: false,
            stacked: false,
            popouts: vec![],
            popout_n: 0,
            pane_key: 0,
            keys_here: true,
            web_bufs: HashMap::new(),
            web_want: vec![],
            web_shown: HashSet::new(),
            web_links: false,
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            webviews: HashMap::new(),
            smart_quotes: false,
            smart_dashes: false,
            text_replace: false,
            on_top: false,
            ribbon: true,
            devtools: false,
            release_notes: false,
            debug_info: false,
            speech: None,
            doc_backlinks: false,
            reveal: None,
            recent: vec![],
            watch: None,
            watch_error: None,
            written: HashMap::new(),
            known: HashMap::new(),
            seen: HashMap::new(),
            conflicts: vec![],
            unreadable: vec![],
            blind: vec![],
            blind_due: Instant::now(),
            error: None,
            link_cache: Default::default(),
            back_cache: Default::default(),
            mention_cache: Default::default(),
            search_cache: Default::default(),
            note_ix: std::cell::RefCell::new((usize::MAX, HashMap::new())),
            snap_shown: Default::default(),
            snap_list: Default::default(),
            snapped: Default::default(),
            stages: vec![],
            held: HashSet::new(),
        }
    }

    fn note_at(&self, rel: &Path) -> Option<usize> {
        find_note(&self.notes, &self.note_ix, rel)
    }
    fn note(&self, rel: &Path) -> Option<&Note> {
        self.note_at(rel).map(|i| &self.notes[i])
    }
    fn note_mut(&mut self, rel: &Path) -> Option<&mut Note> {
        self.note_at(rel).map(|i| &mut self.notes[i])
    }
    fn resolve(&self, target: &str) -> Option<PathBuf> {
        self.link_index().resolve(target)
    }
    /// What a link or an embed is given to mean the file `rel` and no other, as the lists
    /// stand: its name, where no other file has that name; else its path in the vault; and
    /// where neither is read back as this file (a note or an alias answers to it first,
    /// another file of the name is listed first, a sign in it ends a link's target, it is
    /// no text), its exact target (`exact_link`). A file at the top of the vault whose name
    /// others have gets that as well: its path is its name.
    // ponytail: a path with a folder can be taken later by a note or an alias of that very
    // spelling; write the exact target always if that should never be
    fn link_to(&self, rel: &Path) -> String {
        let name = rel.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let shared = self.files_named().get(&name.to_lowercase()).is_some_and(|n| *n > 1);
        let path = rel_str(rel);
        [Some(name).filter(|_| !shared), Some(path).filter(|p| p.contains('/'))].into_iter().flatten().find(|t| self.reads_as(t, rel)).unwrap_or_else(|| exact_link(rel))
    }
    /// As `link_to`, for a note, whose name and path stand in a link without the `.md`: a
    /// name that ends in `.md` itself, or that a note listed first answers to, or a folder
    /// with a `#` in its name, leaves the exact target.
    fn note_link(&self, rel: &Path) -> String {
        let name = rel.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let path = rel_str(&rel.with_extension(""));
        [Some(name), Some(path).filter(|p| p.contains('/'))].into_iter().flatten().find(|t| self.reads_as(t, rel)).unwrap_or_else(|| exact_link(rel))
    }
    /// Whether the target `t`, written into a link as it is, is read back as the file `rel`.
    fn reads_as(&self, t: &str, rel: &Path) -> bool {
        t.chars().all(link_plain) && t.trim() == t && !t.starts_with('/') && self.resolve(t).as_deref() == Some(rel)
    }
    /// How many files of the vault (notes aside) have each name, as links read names.
    fn files_named(&self) -> HashMap<String, usize> {
        let mut names = HashMap::new();
        for n in self.files.iter().filter_map(|f| f.file_name()) {
            *names.entry(n.to_string_lossy().to_lowercase()).or_default() += 1;
        }
        names
    }
    /// What the caches made from the notes and files depend on: any edit, and the lists.
    fn made_from(&self) -> Made {
        (self.data_gen, self.notes.len(), self.files.len())
    }
    /// Link targets of the vault (rebuilt only after notes or files changed). Every link is
    /// resolved through this: one lookup, where a search would go through all notes.
    fn link_index(&self) -> std::rc::Rc<LinkIndex> {
        let mut cache = self.link_cache.borrow_mut();
        match &*cache {
            Some((made, ix)) if *made == self.made_of(ALIASES) => ix.clone(),
            _ => {
                let ix = std::rc::Rc::new(LinkIndex::new(&self.notes, &self.files));
                *cache = Some((self.made_of(ALIASES), ix.clone()));
                ix
            }
        }
    }
    /// For each file the notes that link to it (where they stand in `notes`, in that order),
    /// read from all links once after a change.
    fn back_index(&self) -> std::rc::Rc<HashMap<PathBuf, Vec<usize>>> {
        let mut cache = self.back_cache.borrow_mut();
        if let Some((made, back)) = &*cache {
            if *made == self.made_of(LINKS) {
                return back.clone();
            }
        }
        let ix = self.link_index();
        let mut back: HashMap<PathBuf, Vec<usize>> = HashMap::new();
        for (i, n) in self.notes.iter().enumerate() {
            for to in n.links.iter().filter_map(|l| ix.resolve(l)).filter(|to| *to != n.rel) {
                let from = back.entry(to).or_default();
                if from.last() != Some(&i) {
                    from.push(i);
                }
            }
        }
        let back = std::rc::Rc::new(back);
        *cache = Some((self.made_of(LINKS), back.clone()));
        back
    }
    /// Tell the user that something failed: `msg` with “{}” for the file, and the system's reason.
    fn fail(&mut self, msg: &str, rel: &Path, why: impl std::fmt::Display) {
        self.error = Some((format!("{} ({why})", i18n::tr(msg).replace("{}", &rel_str(rel))), None));
    }
    /// Write an export where the user asked for it: whole, or what stood there stays and the
    /// user is told.
    fn export(&mut self, out: &Path, bytes: &[u8]) {
        if let Err(e) = write_replacing(out, bytes) {
            self.fail("“{}” could not be written, so nothing was changed.", out, e);
        }
    }
    /// Text of a canvas or base being opened. One that cannot be read is marked, so nothing overwrites it.
    fn read_open(&mut self, rel: &Path) -> String {
        self.unreadable.retain(|p| p != rel);
        match self.vault.as_ref().map(|v| read_text(&v.join(rel))) {
            Some(Ok(t)) => t,
            _ => {
                self.unreadable.push(rel.to_path_buf());
                String::new()
            }
        }
    }
    /// Names offered by `[[` completion: notes by name, attachments by file name.
    /// The names `[[` completes to. Collected once after a change: the editor asks on every frame.
    fn link_names(&self) -> std::rc::Rc<Vec<String>> {
        let mut cache = self.names_cache.borrow_mut();
        if let Some((made, names)) = &*cache {
            if *made == self.made_of(NAMES) {
                return names.clone();
            }
        }
        let names: Vec<String> = self
            .notes
            .iter()
            .flat_map(|n| std::iter::once(n.name.clone()).chain(n.aliases.iter().cloned()).chain(n.headings.iter().map(move |(_, h, _)| format!("{}#{h}", n.name))))
            .chain(self.files.iter().map(|f| f.file_name().unwrap_or_default().to_string_lossy().into_owned()))
            .collect();
        let names = std::rc::Rc::new(names);
        *cache = Some((self.made_of(NAMES), names.clone()));
        names
    }
    fn vault_key(&self) -> PathBuf {
        self.vault.clone().unwrap_or_default()
    }
    fn bookmarked(&self, rel: &Path) -> bool {
        let v = self.vault_key();
        self.bookmarks.iter().any(|(bv, br)| *bv == v && br == rel)
    }
    /// The folder for new attachments as the settings name it, relative to the vault, and
    /// there by now. It is looked at before anything is made or written: a setting that
    /// names another root or a way up (`/tmp`, `../elsewhere`, `C:\\`) is an error, and nothing
    /// is made for it anywhere. The vault itself (nothing set) and folders inside folders are
    /// fine.
    // ponytail: a folder the user symlinked into the vault counts as inside, as it does for
    // the file list and for new notes (`create`)
    fn attach_dir(&self) -> std::io::Result<PathBuf> {
        use std::path::Component::{CurDir, Normal};
        let v = self.vault.clone().ok_or(std::io::ErrorKind::NotFound)?;
        let set = Path::new(&self.attach_folder);
        if !set.components().all(|c| matches!(c, Normal(_) | CurDir)) {
            return Err(std::io::Error::other(i18n::tr("the attachment folder “{}” is not a folder inside the vault").replace("{}", &self.attach_folder)));
        }
        let folder: PathBuf = set.components().filter(|c| matches!(c, Normal(_))).collect();
        fs::create_dir_all(v.join(&folder))?;
        Ok(folder)
    }
    /// Save a pasted picture as an attachment: the whole file, under the first name that is
    /// free at the moment it gets the name and that no other file of the vault is known to
    /// have: the name is made up here, so it need not make an embed of that name in a note
    /// mean another picture. Nothing that is there is replaced, also not a
    /// file that appeared meanwhile; the picture gets the next name then. When it cannot be
    /// saved the user is told, and no file of it is left.
    fn save_pasted(&mut self, img: &egui::ColorImage) -> Option<PathBuf> {
        let v = self.vault.clone()?;
        let (d, t) = date_time();
        let base = format!("Pasted image {d} {}", t.replace(':', "."));
        let taken = self.files_named();
        let saved = self.attach_dir().and_then(|folder| Ok((folder, sys::png_bytes(img)?))).and_then(|(folder, png)| {
            let mut names = (0..).map(|i| if i == 0 { format!("{base}.png") } else { format!("{base} {i}.png") }).filter(|n| !taken.contains_key(&n.to_lowercase())).map(|n| folder.join(n));
            loop {
                let rel = names.next().unwrap_or_default();
                match write_new(&v.join(&rel), &png) {
                    Ok(()) => return Ok(rel),
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                    Err(e) => return Err(e),
                }
            }
        });
        match saved {
            Ok(rel) => Some(rel),
            Err(e) => {
                self.error = Some((format!("{} ({e})", i18n::tr("The pasted picture could not be saved.")), None));
                None
            }
        }
    }
    /// Insert ▸ Attachment, once the file is picked: a copy of it in the vault, and its embed
    /// at the cursor (or at the end of the note, `ui`).
    fn insert_attachment(&mut self, picked: &Path) {
        if let Some(rel) = self.import_file(picked) {
            self.rescan();
            self.edit_op = Some(complete::EditOp::Insert(format!("![[{}]]\u{0}", self.link_to(&rel))));
        }
    }
    /// Run a menu bar item (see menu.rs for the ids).
    fn menu_command(&mut self, id: &str, ctx: &egui::Context, acts: &mut Vec<Act>) {
        use complete::{EditOp, LineOp};
        let key = |k: Key, m: Modifiers| egui::Event::Key { key: k, physical_key: None, pressed: true, repeat: false, modifiers: m };
        let push = |e: egui::Event| ctx.input_mut(|i| i.events.push(e));
        let (d, t) = date_time();
        let op = |o: EditOp| Some(o);
        self.edit_op = match id {
            "bold" => op(EditOp::Wrap("**", "**")),
            "italic" => op(EditOp::Wrap("*", "*")),
            "strike" => op(EditOp::Wrap("~~", "~~")),
            "highlight" => op(EditOp::Wrap("==", "==")),
            "code" => op(EditOp::Wrap("`", "`")),
            "h0" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => op(EditOp::Line(LineOp::Heading(id[1..].parse().unwrap_or(0)))),
            "bullet" => op(EditOp::Line(LineOp::Bullet)),
            "number" => op(EditOp::Line(LineOp::Number)),
            "task" | "ins_task" => op(EditOp::Line(LineOp::Task)),
            "quote" => op(EditOp::Line(LineOp::Quote)),
            "clear" => op(EditOp::Clear),
            "ins_wikilink" => op(EditOp::Insert("[[\u{0}]]".into())),
            "ins_link" => op(EditOp::Wrap("[", "]()")),
            "ctx_link" => op(EditOp::Wrap("[[", "]]")),
            "ins_table" => op(EditOp::Insert("| Column 1 | Column 2 |\n| --- | --- |\n| \u{0} |  |".into())),
            "ins_callout" => op(EditOp::Insert("> [!note] \u{0}\n> ".into())),
            "ins_code" => op(EditOp::Insert("```\n\u{0}\n```".into())),
            "ins_hr" => op(EditOp::Insert("---\n\u{0}".into())),
            "ins_math" => op(EditOp::Insert("$$\n\u{0}\n$$".into())),
            "math" => op(EditOp::Wrap("$", "$")),
            "comment" => op(EditOp::Wrap("%%", "%%")),
            "ins_date" => op(EditOp::Insert(d)),
            "ins_time" => op(EditOp::Insert(t)),
            _ => self.edit_op.take(),
        };
        match id {
            "settings" => acts.push(Act::Settings),
            "new_tab" => acts.push(Act::NewTab),
            "new_note" => acts.push(Act::NewNote(PathBuf::new())),
            "new_canvas" => acts.push(Act::NewCanvas),
            "new_folder" => acts.push(Act::NewFolder(PathBuf::new())),
            "new_base" => acts.push(Act::NewBase(PathBuf::from("\u{1}here"))),
            "ins_base" => acts.push(Act::InsertBase),
            "daily" => acts.push(Act::Daily),
            "switcher" => acts.push(Act::Palette(PKind::Switcher)),
            "open_vault" => acts.push(Act::OpenVault),
            "manage_vaults" => acts.push(Act::ManageVaults(true)),
            "bookmark" => acts.push(Act::ToggleBookmark(PathBuf::new())),
            "rename" => acts.push(Act::RenameCurrent),
            "delete" => acts.push(Act::DeleteCurrent),
            "close_tab" => acts.push(Act::CloseTab(usize::MAX)),
            "quit" => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            "undo" => push(key(Key::Z, Modifiers::COMMAND)),
            "redo" => push(key(Key::Z, Modifiers::COMMAND | Modifiers::SHIFT)),
            "select_all" => push(key(Key::A, Modifiers::COMMAND)),
            "cut" => push(egui::Event::Cut),
            "copy" => push(egui::Event::Copy),
            "paste" => {
                // the menu takes ⌘V before the window sees it, so read the clipboard here
                #[cfg(target_os = "macos")]
                if let Ok(mut cb) = arboard::Clipboard::new() {
                    if let Ok(t) = cb.get_text().map(|t| t.replace("\r\n", "\n")).and_then(|t| if t.is_empty() { Err(arboard::Error::ContentNotAvailable) } else { Ok(t) }) {
                        push(egui::Event::Paste(t));
                    } else if let Ok(img) = cb.get_image() {
                        let ci = egui::ColorImage::from_rgba_unmultiplied([img.width, img.height], &img.bytes);
                        push(egui::Event::PasteImage(Arc::new(ci)));
                    }
                }
                #[cfg(not(target_os = "macos"))]
                ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaste);
            }
            "search" => acts.push(Act::Search(String::new())),
            "palette" => acts.push(Act::Palette(PKind::Commands)),
            "ins_attachment" => {
                if let Some(f) = rfd::FileDialog::new().set_title("Insert attachment").pick_file() {
                    self.insert_attachment(&f);
                }
            }
            "ins_template" => acts.push(Act::Palette(PKind::Templates)),
            "reading" => acts.push(Act::ToggleReading),
            "live_source" => acts.push(Act::ToggleLiveSource),
            "left" => acts.push(Act::ToggleLeft),
            "right" => acts.push(Act::ToggleRight),
            "graph" => acts.push(Act::Graph),
            "back" => acts.push(Act::Back),
            "forward" => acts.push(Act::Forward),
            "zoom_in" => egui::gui_zoom::zoom_in(ctx),
            "zoom_out" => egui::gui_zoom::zoom_out(ctx),
            "zoom_reset" => ctx.set_zoom_factor(1.0),
            "theme" => acts.push(Act::ToggleTheme),
            "next_tab" | "prev_tab" => {
                let n = self.tabs.len().max(1);
                let i = if id == "next_tab" { (self.active + 1) % n } else { (self.active + n - 1) % n };
                acts.push(Act::SelectTab(i));
            }
            "find" => acts.push(Act::Find(false)),
            "replace" => acts.push(Act::Find(true)),
            "unique_note" => acts.push(Act::UniqueNote),
            "random_note" => acts.push(Act::RandomNote),
            "copy_uri" => acts.push(Act::CopyUri),
            "merge" => acts.push(Act::Palette(PKind::Merge)),
            "extract" => acts.push(Act::Extract),
            "recovery" => acts.push(Act::Recovery),
            "slides" => acts.push(Act::Slides),
            "fold_all" => acts.push(Act::FoldAll(true)),
            "unfold_all" => acts.push(Act::FoldAll(false)),
            "save_ws" => acts.push(Act::Palette(PKind::SaveWorkspace)),
            "load_ws" => acts.push(Act::Palette(PKind::Workspaces)),
            "help" => self.help = true,
            "new_note_right" => {
                acts.push(Act::Split(false));
                acts.push(Act::NewNote(PathBuf::new()));
            }
            "new_window" => self.new_window(),
            "open_file" => {
                let start = self.vault.clone().unwrap_or_default();
                if let Some(f) = rfd::FileDialog::new().set_title("Open file").set_directory(&start).pick_file() {
                    match f.strip_prefix(&start) {
                        Ok(rel) if !start.as_os_str().is_empty() => {
                            self.rescan();
                            acts.push(Act::Open(rel.to_path_buf(), true));
                        }
                        _ => {
                            if let Some(rel) = self.import_file(&f) {
                                self.rescan();
                                acts.push(Act::Open(rel, true));
                            }
                        }
                    }
                }
            }
            "clear_recent" => {
                self.recent.clear();
                self.update_recent_menu();
            }
            r if r.starts_with("recent:") => {
                // the path as it is on disk, in the vault that holds it most closely: an inner
                // vault before the one around it
                let path = text_path(&r["recent:".len()..]).unwrap_or_default();
                let vault = self.vaults.iter().chain(self.vault.iter()).filter(|v| path.starts_with(v)).max_by_key(|v| v.components().count()).cloned();
                if let Some(v) = vault {
                    if self.vault.as_ref() == Some(&v) || self.switch_vault(v.clone()) {
                        if let Ok(rel) = path.strip_prefix(&v) {
                            acts.push(Act::Open(rel.to_path_buf(), false));
                        }
                    }
                }
            }
            "close_window" => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            s if s.starts_with("share:") => {
                if let (Some(v), Some(c)) = (self.vault.clone(), self.current()) {
                    self.flush();
                    let i: usize = s[6..].parse().unwrap_or(usize::MAX);
                    if let Some(t) = sys::share_services().get(i) {
                        sys::share(t, &v.join(c));
                    }
                }
            }
            "export_pdf" => {
                if let (Tab::Note(rel), Some(v)) = (self.tab(), self.vault.clone()) {
                    self.flush();
                    let name = rel.file_stem().unwrap_or_default().to_string_lossy().into_owned();
                    let text = self.note(&rel).map(|n| n.text.clone()).unwrap_or_default();
                    let dir = v.join(&rel).parent().map(Path::to_path_buf).unwrap_or(v);
                    if let Some(out) = rfd::FileDialog::new().set_title("Export To PDF").set_directory(dir).set_file_name(format!("{name}.pdf")).add_filter("PDF", &["pdf"]).save_file() {
                        self.export(&out, &export::pdf(&name, &text));
                        self.rescan();
                    }
                }
            }
            "paste_plain" => self.menu_command("paste", ctx, acts),
            "delete_sel" => push(key(Key::Delete, Modifiers::NONE)),
            "show_subst" => {
                self.settings = true;
                self.settings_page = 0;
            }
            "smart_quotes" => self.smart_quotes = !self.smart_quotes,
            "smart_dashes" => self.smart_dashes = !self.smart_dashes,
            "text_replace" => self.text_replace = !self.text_replace,
            "speak" => {
                if let Some(mut c) = self.speech.take() {
                    let _ = c.kill();
                }
                let text = match (self.selected_range(ctx), self.tab()) {
                    (Some((a, b)), Tab::Note(rel)) => self.note(&rel).map(|n| n.text[a..b].to_string()),
                    (None, Tab::Note(rel)) => self.note(&rel).map(|n| {
                        let body = props::parse(&n.text).map_or(0, |(_, s)| s);
                        n.text.split('\n').skip(body).collect::<Vec<_>>().join("\n")
                    }),
                    _ => None,
                };
                if let Some(t) = text.filter(|t| !t.trim().is_empty()) {
                    self.speech = sys::speak(&t);
                }
            }
            "stop_speak" => {
                if let Some(mut c) = self.speech.take() {
                    let _ = c.kill();
                }
            }
            "ins_footnote" => {
                if let Tab::Note(rel) = self.tab() {
                    let text = self.note(&rel).map(|n| n.text.clone()).unwrap_or_default();
                    let n = (1..).find(|i| !text.contains(&format!("[^{i}]"))).unwrap_or(1);
                    let sep = if text.ends_with('\n') { "\n" } else { "\n\n" };
                    self.set_text(&rel, format!("{text}{sep}[^{n}]: "));
                    self.edit_op = Some(EditOp::Insert(format!("[^{n}]\u{0}")));
                }
            }
            "fold_more" => acts.push(Act::FoldStep(true)),
            "fold_less" => acts.push(Act::FoldStep(false)),
            "ribbon" => self.ribbon = !self.ribbon,
            "split_right" => acts.push(Act::Split(false)),
            "split_down" => acts.push(Act::Split(true)),
            "reload" => {
                // a vault that could not be watched gets its watcher now, if the system allows
                if let (None, Some(v)) = (&self.watch, self.vault.clone()) {
                    self.watch_vault(&v);
                }
                // Rescan checks every cached base and canvas against disk, preserving its editor.
                self.reread();
                let t = self.tab();
                self.show_tab(t, false, false);
            }
            "devtools" => self.devtools = !self.devtools,
            "pop_out" => acts.push(Act::PopOut),
            "on_top" => {
                self.on_top = !self.on_top;
                ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(if self.on_top { egui::WindowLevel::AlwaysOnTop } else { egui::WindowLevel::Normal }));
            }
            "release_notes" => self.release_notes = true,
            "homepage" => ctx.open_url(egui::OpenUrl::new_tab(HOMEPAGE)),
            "community" => ctx.open_url(egui::OpenUrl::new_tab(format!("{HOMEPAGE}/issues"))),
            "help_center" => ctx.open_url(egui::OpenUrl::new_tab(format!("{HOMEPAGE}/src/branch/main/README.md"))),
            "debug_info" => self.debug_info = true,
            "open_default" | "reveal_os" => {
                if let (Some(v), Some(c)) = (self.vault.clone(), self.current()) {
                    self.flush();
                    if id == "reveal_os" {
                        sys::reveal(&v.join(c));
                    } else {
                        sys::open_external(&v.join(c));
                    }
                }
            }
            "sandbox" => {
                self.switch_vault(demo::vault());
            }
            "welcome" => acts.push(Act::OpenLink("Welcome".into())),
            _ => {}
        }
    }

    /// What a `--screenshot` run shows: the sample vault in `d`, the fixture of this run
    /// (`demo::fixture`), and the `--view` that was asked for. Nothing here opens or names
    /// another folder with sample files, the sandbox least of all.
    fn shot_scene(&mut self, d: PathBuf, view: &str, ctx: &egui::Context) {
        self.open_vault(d.clone());
        self.collapsed = ["Archive", "Books", "Notes", "Travel", "Templates"].iter().map(PathBuf::from).collect();
        self.tabs.clear();
        self.open(PathBuf::from("Projects/Website relaunch.md"), true);
        match view {
            "canvas" => self.open(PathBuf::from("Board.canvas"), false),
            "graph" => self.show_tab(Tab::Graph, false, true),
            "reading" => self.tabs[0].mode = Mode::Reading,
            "source" => self.tabs[0].mode = Mode::Source,
            "right" => self.right = true,
            "ideen" => self.open(PathBuf::from("Ideas.md"), false),
            "study" => self.open(PathBuf::from("Study notes.md"), false),
            "study-read" => {
                self.open(PathBuf::from("Study notes.md"), false);
                self.tabs[0].mode = Mode::Reading;
            }
            "split" => {
                self.split(false);
                self.open(PathBuf::from("Study notes.md"), false);
                self.left = false;
            }
            "stacked" => {
                self.open(PathBuf::from("Ideas.md"), true);
                self.open(PathBuf::from("Goals.md"), true);
                self.stacked = true;
                self.left = false;
            }
            "find" => {
                self.find = Some(extras::FindBar { q: "launch".into(), replace: true, ..Default::default() });
            }
            "german" => {
                i18n::set_lang(1);
                self.palette = Some((PKind::Commands, String::new(), 0));
            }
            "tasks" => self.open(PathBuf::from("Projects/Move 2027.md"), false),
            "docback" => self.doc_backlinks = true,
            "hotkeys" => {
                self.settings = true;
                self.settings_page = 5;
            }
            "base" | "base-kanban" | "base-cards" => {
                self.open(PathBuf::from("Library.base"), false);
                if let Some((_, st)) = self.bases.get_mut(&PathBuf::from("Library.base")) {
                    st.view = match view { "base-kanban" => 1, "base-cards" => 2, _ => 0 };
                }
            }
            "base-map" | "base-list" => {
                self.open(PathBuf::from("Places.base"), false);
                if let Some((_, st)) = self.bases.get_mut(&PathBuf::from("Places.base")) {
                    st.view = if view == "base-list" { 1 } else { 0 };
                }
            }
            "base-embed" => {
                self.open(PathBuf::from("Projects/Reading list.md"), false);
                self.tabs[0].mode = Mode::Reading;
            }
            "props" => self.open(PathBuf::from("Travel/Weekend at the lake.md"), false),
            "settings" => self.settings = true,
            "palette" => self.palette = Some((PKind::Commands, String::new(), 6)),
            "vaults" => {
                self.vaults = vec![d.clone(), d.parent().unwrap_or(&d).join("Project archive")];
                self.manage = true;
            }
            "switcher" => {
                self.vaults = vec![d.clone(), d.parent().unwrap_or(&d).join("Project archive")];
                self.show_switcher = true;
            }
            "complete" => {
                self.open(PathBuf::from("Welcome.md"), false);
                self.apply(Act::StartEdit(PathBuf::from("Welcome.md"), 2, 1), ctx);
                self.edit_buf = "This folder is now your vault, see [[We".into();
            }
            "bookmarks" => {
                let vk = self.vault_key();
                self.bookmarks = vec![(vk.clone(), "Projects/Website relaunch.md".into()), (vk, "Ideas.md".into())];
                self.left_view = LeftView::Bookmarks;
            }
            "edithead" => {
                self.open(PathBuf::from("Welcome.md"), false);
                self.apply(Act::StartEdit(PathBuf::from("Welcome.md"), 0, 1), ctx);
            }
            _ => {}
        }
    }

    /// Open tabs as text: first line the active index, then "mode<TAB>file" per tab.
    fn session(&self) -> String {
        let mut out = vec![self.active.to_string()];
        for t in &self.tabs {
            let mode = match t.mode {
                Mode::Live => "live",
                Mode::Source => "source",
                Mode::Reading => "reading",
            };
            let what = match &t.tab {
                Tab::Note(p) | Tab::Canvas(p) | Tab::Base(p) | Tab::File(p) => rel_text(p),
                Tab::Graph => "\u{1}graph".into(),
                Tab::Web(u) => format!("\u{1}web:{u}"),
                Tab::Empty => "\u{1}empty".into(),
            };
            out.push(format!("{mode}\t{what}"));
        }
        out.join("\n")
    }

    /// Reopen the tabs saved by `session`; files that no longer exist are skipped.
    fn restore_session(&mut self, s: &str) {
        let Some(v) = self.vault.clone() else { return };
        let mut lines = s.lines();
        // the active index counts the saved lines: tabs before it may be gone by now
        let saved: usize = lines.next().and_then(|l| l.parse().ok()).unwrap_or(0);
        let (mut active, mut tabs) = (0, vec![]);
        for (i, l) in lines.enumerate() {
            let Some((mode, what)) = l.split_once('\t') else { continue };
            let mode = match mode {
                "source" => Mode::Source,
                "reading" => Mode::Reading,
                _ => Mode::Live,
            };
            let tab = match what {
                "\u{1}graph" => Tab::Graph,
                w if w.starts_with("\u{1}web:") => Tab::Web(w["\u{1}web:".len()..].to_string()),
                "\u{1}empty" => Tab::Empty,
                // (a line that names a file outside the vault is no tab of the vault)
                f => match text_path(f).filter(|f| extras::inside(f) && v.join(f).is_file()) {
                    Some(f) => self.tab_for(f),
                    None => continue,
                },
            };
            if i <= saved {
                active = tabs.len(); // the saved tab itself, or the nearest one before it that is left
            }
            tabs.push((tab, mode));
        }
        if tabs.is_empty() {
            return;
        }
        self.tabs.clear();
        self.hist.clear();
        for (tab, mode) in tabs {
            self.tabs.push(TabS::new(tab.clone(), mode));
            self.active = self.tabs.len() - 1;
            // what the tabs before held stays for those that come back: view, undo, typed text
            self.place_tab(tab, false, true);
        }
        self.active = active;
        let t = self.tab();
        self.show_tab(t, false, true);
    }

    fn tab(&self) -> Tab {
        self.tabs.get(self.active).map(|t| t.tab.clone()).unwrap_or(Tab::Empty)
    }
    fn mode(&self) -> Mode {
        self.tabs.get(self.active).map(|t| t.mode).unwrap_or(self.default_mode)
    }
    fn current(&self) -> Option<PathBuf> {
        match self.tab() {
            Tab::Note(p) | Tab::Canvas(p) | Tab::Base(p) | Tab::File(p) => Some(p),
            _ => None,
        }
    }
    fn backlinks(&self, rel: &Path) -> Vec<&Note> {
        self.back_index().get(rel).map(|from| from.iter().map(|i| &self.notes[*i]).collect()).unwrap_or_default()
    }

    /// False when the open vault still holds changes that could be saved nowhere: it stays open.
    /// Also when `dir` cannot be read (it is gone, or may not be listed): nothing is left for
    /// a vault that cannot be shown.
    fn open_vault(&mut self, dir: PathBuf) -> bool {
        if let Err(e) = fs::read_dir(&dir) {
            self.error = Some((format!("{} ({e})", i18n::tr("“{}” could not be opened as a vault.").replace("{}", &dir.display().to_string())), None));
            return false;
        }
        if !self.stash_draft() {
            return false;
        }
        if fs::read_dir(&dir).map(|mut r| r.next().is_none()).unwrap_or(false) {
            // whole, and only while the name is free: a file that got there since the look
            // at the folder stays as it is, and is the note that opens
            let _ = write_new(&dir.join("Welcome.md"), demo::WELCOME.as_bytes());
        }
        self.watch_vault(&dir);
        self.written.clear();
        self.known.clear();
        self.held.clear();
        self.conflicts.clear();
        self.titles.clear();
        self.focus_title = None;
        // asked of the vault that is left: the same relative path is another file in the next one
        self.confirm_delete = None;
        self.renaming = None;
        // the presentation and the property drafts are of a note of the vault that is left
        self.slides = None;
        self.props = Default::default();
        self.vault = Some(dir);
        self.snapped.borrow_mut().clear();
        *self.snap_list.borrow_mut() = None;
        *self.snap_shown.borrow_mut() = None;
        self.notes.clear(); // another vault's notes: none of them is this vault's, whatever its path
        // nothing of the old vault's layout stays: a relative path means another file here
        // ponytail: the session brings back the focused pane's tabs only; save the panes and windows with it if they should return
        self.tabs.clear();
        self.hist.clear();
        (self.active, self.hist_pos, self.focus) = (0, 0, 0);
        self.panes = vec![panes::Pane::default()];
        self.popouts.clear();
        self.canvases.clear();
        self.bases.clear(); // by relative path: another vault's "List.base" is another file
        self.unreadable.clear();
        self.blind.clear();
        self.files.clear(); // (a folder of this vault that cannot be listed keeps nothing of the last one)
        self.folders.clear();
        self.graph = None;
        self.live_edit = None;
        // what is folded and what the editors hold is of the notes of the vault that is left
        self.folds.clear();
        self.doc_ids.clear();
        self.rescan();
        self.recover();
        let first = self.resolve("Welcome").or_else(|| self.notes.first().map(|n| n.rel.clone()));
        match first {
            Some(rel) => self.open(rel, false),
            None => self.tabs.push(TabS::new(Tab::Empty, self.default_mode)),
        }
        true
    }

    /// `rescan`, trusting nothing that is remembered of the files: every note is read again,
    /// also one whose file has the time and length it had when it was read. Another program
    /// can have replaced it with a text as long and put its time back.
    fn reread(&mut self) {
        self.notes.iter_mut().for_each(|n| n.stamp = None);
        self.rescan();
    }

    fn rescan(&mut self) {
        let Some(v) = self.vault.clone() else { return };
        // an edit that is not on disk yet (typed just now, or held back by a failed save or an
        // unanswered conflict) must survive reading the vault again
        self.flush();
        let keep: Vec<(PathBuf, String)> = self.dirty.keys().filter_map(|d| self.note(d)).map(|n| (n.rel.clone(), n.text.clone())).collect();
        let mut had: HashMap<PathBuf, Note> = std::mem::take(&mut self.notes).into_iter().map(|n| (n.rel.clone(), n)).collect();
        let (old_files, old_folders) = (std::mem::take(&mut self.files), std::mem::take(&mut self.folders));
        let (old_unread, other): (Vec<PathBuf>, Vec<PathBuf>) = std::mem::take(&mut self.unreadable).into_iter().partition(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("md")));
        self.unreadable = other;
        self.stages.clear();
        let mut blind = vec![];
        scan(&v, &v, &mut vec![fs::canonicalize(&v).unwrap_or_else(|_| v.clone())], &mut self.notes, &mut self.files, &mut self.folders, &mut self.unreadable, &mut self.stages, &mut blind, &mut had);
        // What could not be listed this time stays as it was last seen: its notes with their
        // text, its files and folders, and so (below) their tabs and what is held of them.
        // The user is told once, and the folder is read again shortly (`retry_blind`).
        if !blind.is_empty() {
            let under = |p: &Path| blind.iter().any(|b| p.starts_with(b));
            self.notes.extend(had.drain().map(|(_, n)| n).filter(|n| under(&n.rel)));
            self.files.extend(old_files.into_iter().filter(|f| under(f)));
            self.folders.extend(old_folders.into_iter().filter(|f| under(f) && !blind.contains(f)));
            self.unreadable.extend(old_unread.into_iter().filter(|p| under(p)));
            if let Some(new) = blind.iter().find(|b| !self.blind.contains(b)) {
                let shown = if new.as_os_str().is_empty() { v.display().to_string() } else { rel_str(new) };
                self.error = Some((i18n::tr("The folder “{}” could not be read. What was last seen of it stays, and reading is tried again.").replace("{}", &shown), None));
            }
            self.blind_due = Instant::now() + Duration::from_secs(5);
        }
        self.blind = blind;
        let under_blind = |blind: &[PathBuf], p: &Path| blind.iter().any(|b| p.starts_with(b));
        drop(had); // the notes whose files are gone
        self.lists_gen += 1;
        self.changed_all();
        self.notes.sort_by_cached_key(|n| rel_str(&n.rel).to_lowercase());
        self.note_ix.get_mut().0 = usize::MAX; // other notes now, whatever their number
        reconcile_saved_notes(&mut self.written, self.notes.iter());
        let mut added = false;
        for (rel, text) in keep {
            match self.note_mut(&rel) {
                Some(n) if n.text != text => {
                    n.text = text;
                    n.reparse();
                }
                Some(_) => {}
                // the file is gone (its folder was removed, say) and the edit could not be
                // written: the note stays, with its text, until that is saved or put into a draft
                None => {
                    self.notes.push(Note::new(rel, text));
                    added = true;
                }
            }
        }
        if added {
            self.notes.sort_by_cached_key(|n| rel_str(&n.rel).to_lowercase());
        }
        // a note that is gone takes along what the bases held of it (undo, an open cell, the
        // selection): a note made at its path later is another one. So with what is folded
        // in it and with its editors (their undo history, their selection).
        let (mut folds, mut doc_ids) = (std::mem::take(&mut self.folds), std::mem::take(&mut self.doc_ids));
        folds.retain(|rel, _| self.note(rel).is_some());
        doc_ids.retain(|rel, _| self.note(rel).is_some());
        (self.folds, self.doc_ids) = (folds, doc_ids);
        self.files.sort();
        let (notes, note_ix, files) = (&self.notes, &self.note_ix, &self.files);
        self.bases.values_mut().for_each(|(_, st)| st.gone(&|p| find_note(notes, note_ix, p).is_none() && files.binary_search_by(|f| f.as_path().cmp(p)).is_err()));
        // the block being edited follows what the note holds now
        if let Some(text) = self.live_edit.as_ref().and_then(|(r, ..)| self.note(r)).map(|n| n.text.clone()) {
            let rel = self.live_edit.as_ref().unwrap().0.clone();
            self.follow_edit(&rel, &text);
        }
        self.folders.sort();
        // open canvases and bases: what is held of them must still be what is on disk
        let mut open: Vec<PathBuf> = self.known.keys().cloned().collect();
        open.sort();
        for rel in open {
            if v.join(&rel).is_file() {
                self.check_open_file(&rel);
            } else if !self.dirty.contains_key(&rel) && !under_blind(&self.blind, &rel) {
                self.forget_under(&rel); // a file put there later is read anew
            }
        }
        // a file that is gone leaves its tab, in every pane and window; it keeps it while an
        // edit of it waits to be saved
        // (so does one in a folder that could not be listed: whether it is gone is not known.
        // A folder, a pipe or a device that took the place of a file is no file to show.)
        let (dirty, blind) = (std::mem::take(&mut self.dirty), std::mem::take(&mut self.blind));
        self.each_shown_tab(&mut |tab| {
            if let Tab::Note(p) | Tab::Canvas(p) | Tab::Base(p) | Tab::File(p) = tab {
                let abs = v.join(&*p);
                if !dirty.contains_key(p) && !under_blind(&blind, p) && !abs.is_file() {
                    *tab = Tab::Empty;
                }
            }
        });
        (self.dirty, self.blind) = (dirty, blind);
    }

    /// Read the vault again once a folder that could not be listed is due for it.
    fn retry_blind(&mut self, ctx: &egui::Context) {
        if self.blind.is_empty() {
            return;
        }
        if Instant::now() >= self.blind_due {
            self.rescan();
        }
        if !self.blind.is_empty() {
            ctx.request_repaint_after(Duration::from_secs(5));
        }
    }

    /// Drop what is held in memory of the open canvases and bases at `rel` or inside it.
    fn forget_under(&mut self, rel: &Path) {
        self.canvases.retain(|k, _| !k.starts_with(rel));
        self.held.retain(|k| !k.starts_with(rel));
        self.bases.retain(|k, _| !k.starts_with(rel));
        self.known.retain(|k, _| !k.starts_with(rel));
        self.written.retain(|k, _| !k.starts_with(rel));
        self.unreadable.retain(|k| !k.starts_with(rel));
    }

    fn tab_for(&self, rel: PathBuf) -> Tab {
        let s = rel_str(&rel).to_lowercase();
        if s.ends_with(".md") {
            Tab::Note(rel)
        } else if s.ends_with(".canvas") {
            Tab::Canvas(rel)
        } else if s.ends_with(".base") {
            Tab::Base(rel)
        } else {
            Tab::File(rel)
        }
    }

    /// Open a file in the current tab (or a new one).
    fn open(&mut self, rel: PathBuf, new_tab: bool) {
        if !extras::inside(&rel) {
            // a file card, a menu entry or a link that leads out of the vault (`/etc/hosts`,
            // `../other/app`): nothing is read, shown or handed to the system
            self.error = Some((i18n::tr("“{}” is not a file in the vault. It was not opened.").replace("{}", &rel.display().to_string()), None));
            return;
        }
        let tab = self.tab_for(rel.clone());
        if let Tab::File(_) = tab {
            if !md::is_image(&rel_str(&rel)) && !md::is_media(&rel_str(&rel)) {
                if let Some(v) = &self.vault {
                    sys::open_external(&v.join(&rel));
                }
                return;
            }
        }
        self.show_tab(tab, new_tab, true);
    }

    fn show_tab(&mut self, tab: Tab, new_tab: bool, record: bool) {
        self.place_tab(tab, new_tab, record);
        self.release_closed(); // of the tab this one took the place of
    }

    /// Read the canvas or base of `tab`, unless it is held already.
    fn load_doc(&mut self, tab: &Tab) {
        if let Tab::Base(p) = tab {
            if !self.bases.contains_key(p) {
                let txt = self.read_open(p);
                let base = bases::Base::parse(&txt);
                if base.error.is_some() {
                    self.mark_unreadable(p); // not YAML: editing the empty stand-in would replace it
                }
                self.bases.insert(p.clone(), (base, bases::ui::BaseUi::default()));
                self.known.insert(p.clone(), txt);
            }
        }
        if let Tab::Canvas(p) = tab {
            self.held.remove(p); // shown in a tab from now on
            if !self.canvases.contains_key(p) {
                let txt = self.read_open(p);
                // an empty file is a new canvas; anything else that does not parse is left alone
                let doc = canvas_doc(&txt);
                if doc.is_none() {
                    self.mark_unreadable(p);
                }
                self.canvases.insert(p.clone(), canvas::View::new(doc.unwrap_or_default()));
                self.known.insert(p.clone(), txt);
            }
        }
    }

    /// `show_tab`, keeping what the tabs that are gone held: for the caller to let go.
    fn place_tab(&mut self, tab: Tab, new_tab: bool, record: bool) {
        self.flush();
        if let (Tab::Note(p) | Tab::Canvas(p) | Tab::Base(p) | Tab::File(p), Some(v)) = (&tab, &self.vault) {
            let abs = v.join(p);
            if self.recent.first() != Some(&abs) {
                self.recent.retain(|r| *r != abs);
                self.recent.insert(0, abs);
                self.recent.truncate(10);
                self.update_recent_menu();
            }
        }
        self.live_edit = None;
        self.load_doc(&tab);
        let existing = self.tabs.get(self.active).filter(|t| t.tab == tab).map(|_| self.active)
            .or_else(|| self.tabs.iter().position(|t| t.tab == tab));
        if let Some(i) = existing {
            self.active = i;
        } else if new_tab || self.tabs.is_empty() {
            let mode = if self.default_reading { Mode::Reading } else { self.default_mode };
            self.tabs.push(TabS::new(tab.clone(), mode));
            self.active = self.tabs.len() - 1;
        } else {
            self.tabs[self.active].tab = tab.clone();
        }
        if record {
            self.hist.truncate(self.hist_pos + 1);
            if self.hist.last() != Some(&tab) {
                self.hist.push(tab);
            }
            self.hist_pos = self.hist.len() - 1;
        }
    }

    /// Scroll to a heading or block of a note (unfolding what hides it).
    fn goto_section(&mut self, rel: &Path, frag: &str) {
        let Some(text) = self.note(rel).map(|n| n.text.clone()) else { return };
        let lines: Vec<&str> = text.split('\n').collect();
        if let Some((s, _)) = md::section(&lines, frag) {
            if let Some(f) = self.folds.get_mut(rel) {
                f.retain(|l| !(*l < s && s < md::fold_end(&lines, *l)));
            }
            self.scroll_to = Some(s);
            if let Some(t) = self.tabs.get_mut(self.active) {
                if t.mode == Mode::Source {
                    t.mode = Mode::Live;
                }
            }
        }
    }

    /// What the check-mark menu items show: (id, checked, enabled).
    fn menu_states(&self) -> Vec<(&'static str, bool, bool)> {
        let note = matches!(self.tab(), Tab::Note(_));
        let mode = self.mode();
        vec![
            ("reading", note && mode == Mode::Reading, note),
            ("live_source", note && mode == Mode::Source, note),
            ("left", self.left, true),
            ("right", self.right, true),
            ("ribbon", self.ribbon, true),
            ("smart_quotes", self.smart_quotes, true),
            ("smart_dashes", self.smart_dashes, true),
            ("text_replace", self.text_replace, true),
            ("on_top", self.on_top, true),
        ]
    }

    /// File ▸ Open Recent shows the files of `recent`.
    fn update_recent_menu(&self) {
        menu::set_recent(self.recent_items());
    }
    /// The entries of that menu: what `menu_command` is given for one (the path as it is on
    /// disk, `path_text`), and the name it is shown with.
    fn recent_items(&self) -> Vec<(String, String)> {
        self.recent.iter().filter(|p| p.exists()).map(|p| (format!("recent:{}", path_text(p)), p.file_stem().unwrap_or_default().to_string_lossy().into_owned())).collect()
    }

    /// The pane or window that is drawn now, or, between frames, the one commands go to.
    fn view_key(&self, ctx: &egui::Context) -> (usize, egui::ViewportId) {
        (if self.in_panes || self.pane_key == panes::POPOUT_PANE { self.pane_key } else { self.focus }, ctx.viewport_id())
    }

    /// Where egui keeps the undo history and the selection of an editor (`kind`: "src" or
    /// "live") of the note `rel` in this pane or window. Of this very note: the id goes
    /// along when the note is renamed, and a note that stands at its path later, or in
    /// another vault, has another one. And of this view of it: the same note in a second
    /// pane has its own selection there.
    // ponytail: panes are told apart by their place; after one is closed, the next takes over
    // its selection (never its undo history: see `complete::editor`)
    pub(crate) fn editor_id(&mut self, ctx: &egui::Context, kind: &str, rel: &Path) -> Id {
        let doc = match self.doc_ids.get(rel) {
            Some(d) => *d,
            None => {
                self.doc_n += 1;
                self.doc_ids.insert(rel.to_path_buf(), self.doc_n);
                self.doc_n
            }
        };
        Id::new((kind, doc, self.view_key(ctx)))
    }

    /// The selected text of the open editor, as a byte range of the note.
    pub(crate) fn selected_range(&self, ctx: &egui::Context) -> Option<(usize, usize)> {
        let rel = self.current()?;
        // (a note without a number had no editor yet)
        let doc = *self.doc_ids.get(&rel)?;
        let id = |kind: &str| Id::new((kind, doc, self.view_key(ctx)));
        let text = &self.note(&rel)?.text;
        let byte = |s: &str, ci: usize| s.char_indices().nth(ci).map_or(s.len(), |(b, _)| b);
        let range = |id: Id| egui::TextEdit::load_state(ctx, id).and_then(|s| s.cursor.char_range()).map(|r| (r.primary.index.0.min(r.secondary.index.0), r.primary.index.0.max(r.secondary.index.0)));
        let sel = match (&self.live_edit, self.mode()) {
            // the block that is edited is this view's: the editor another pane or window had
            // open earlier holds a selection of another block
            (Some((r, s, _)), Mode::Live) if *r == rel && self.live_view == self.view_key(ctx) => range(id("live")).map(|(a, b)| {
                let off: usize = text.split('\n').take(*s).map(|l| l.len() + 1).sum();
                (off + byte(&self.edit_buf, a), off + byte(&self.edit_buf, b))
            }),
            (_, Mode::Source) => range(id("src")).map(|(a, b)| (byte(text, a), byte(text, b))),
            _ => None,
        };
        sel.filter(|(a, b)| b > a && *b <= text.len())
    }

    /// The text a file with a pending edit is saved as: a note's text, or an open canvas or
    /// base written out.
    pub(crate) fn pending_text(&self, rel: &Path) -> Option<String> {
        if let Some(n) = self.note(rel) {
            return Some(n.text.clone());
        }
        if let Some(view) = self.canvases.get(rel) {
            return serde_json::to_string_pretty(&view.doc).ok();
        }
        self.bases.get(rel).map(|(b, _)| b.to_text())
    }

    /// Write one pending edit to disk. When the write fails it stays pending (the user is
    /// told, and the autosave tries again in a few seconds).
    /// `guard`: not over a version another program wrote in the meantime (see `write_checked`).
    pub(crate) fn save(&mut self, rel: &Path, guard: bool) -> bool {
        let Some(t) = self.pending_text(rel) else {
            self.dirty.remove(rel); // nothing is held of it any more
            return true;
        };
        if self.write_checked(rel, &t, guard) {
            self.dirty.remove(rel);
            if self.note(rel).is_some() {
                self.snapshot(rel, &t);
            }
            true
        } else {
            self.dirty.insert(rel.to_path_buf(), Instant::now() + Duration::from_secs(5));
            false
        }
    }

    /// Write the pending edits to disk: notes, canvases and bases alike. One stays pending
    /// while a conflict about its file waits for an answer, and when the write fails. A file
    /// that another program changed in the meantime is not written over: that is a conflict.
    fn flush(&mut self) {
        // a canvas marks its own changes; from here on they are pending edits like any other
        for (rel, view) in &mut self.canvases {
            if std::mem::take(&mut view.dirty) {
                self.dirty.entry(rel.clone()).or_insert_with(Instant::now);
            }
        }
        let mut rels: Vec<PathBuf> = self.dirty.keys().filter(|r| !self.conflicts.contains(r)).cloned().collect();
        rels.sort(); // a fixed order: the message of the last failure stays the same one
        for rel in rels {
            // ponytail: one read of the file per save; compare mtime and size first if that ever shows
            self.save(&rel, true);
        }
        // the text a file held before an edit is kept only while that edit is pending
        self.seen.retain(|rel, _| self.dirty.contains_key(rel));
        // a canvas held only for such an edit goes with it; one that still waits (a failed
        // save, a conflict without an answer) stays
        if !self.held.is_empty() {
            let done: Vec<PathBuf> = self.held.iter().filter(|rel| !self.dirty.contains_key(*rel)).cloned().collect();
            for rel in done {
                self.held.remove(&rel);
                self.canvases.remove(&rel);
                self.known.remove(&rel);
                self.written.remove(&rel);
            }
        }
    }

    /// A free name next to the file at `rel` for another file of it: "Note (label).md". A
    /// name that is long already is shortened for it, so that the label still fits what a
    /// file system takes as a name.
    fn spare(&self, rel: &Path, label: &str) -> PathBuf {
        let ext = rel.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
        let stem = rel.file_stem().unwrap_or_default().to_string_lossy();
        // 255 bytes for a name, with room for the number `unique` may add
        let room = 255usize.saturating_sub(ext.len() + label.len() + " ()".len() + " 9999".len());
        let mut end = stem.len().min(room);
        while !stem.is_char_boundary(end) {
            end -= 1;
        }
        self.unique(rel.parent().unwrap_or(Path::new("")), &format!("{} ({label})", &stem[..end]), &ext)
    }

    fn unique(&self, folder: &Path, base: &str, ext: &str) -> PathBuf {
        let v = self.vault.clone().unwrap_or_default();
        (0..).map(|i| folder.join(if i == 0 { format!("{base}{ext}") } else { format!("{base} {i}{ext}") })).find(|p| fs::symlink_metadata(v.join(p)).is_err()).unwrap()
    }

    fn create(&mut self, rel: PathBuf, body: &str) {
        let Some(v) = self.vault.clone() else { return };
        // The path can come from a link or a notesvault:// address: it stays inside the vault,
        // and a file that is already there (a hidden one, say) is never replaced.
        // ponytail: a folder the user symlinked into the vault counts as inside, as it does for the file list
        let made = if rel.components().all(|c| matches!(c, std::path::Component::Normal(_))) {
            if let Some(parent) = v.join(&rel).parent() {
                let _ = fs::create_dir_all(parent);
            }
            write_new(&v.join(&rel), body.as_bytes()).map_err(|e| e.to_string())
        } else {
            Err(i18n::tr("the path leaves the vault").to_string())
        };
        if let Err(e) = made {
            self.fail("“{}” could not be created.", &rel, e);
            return;
        }
        self.rescan();
        let new_tab = !matches!(self.tab(), Tab::Empty);
        self.open(rel, new_tab);
    }

    /// Everything may be another thing now (the vault was read again): all that is made from
    /// the notes and files is made anew.
    fn changed_all(&mut self) {
        self.data_gen += 1;
        self.shape_gen.iter_mut().for_each(|g| *g += 1);
        self.index_touched = None;
    }

    /// An edit changed the aliases, headings or links of a note (see `Note::reparse`): what
    /// is made from those is made anew. An edit that changed none of them, as most do,
    /// leaves the link index, the names for completion and the backlinks as they are.
    fn reshaped(&mut self, [aliases, headings, links]: [bool; 3]) {
        for (g, changed) in self.shape_gen.iter_mut().zip([aliases, aliases || headings, aliases || links]) {
            *g += changed as u64;
        }
    }

    /// What a cache was made from that reads only the aliases (`ALIASES`), also the headings
    /// (`NAMES`), or the links (`LINKS`) of the notes.
    fn made_of(&self, what: usize) -> Made {
        (self.shape_gen[what], self.notes.len(), self.files.len())
    }

    /// The text of this one note changed, and nothing else: what is made from the notes is
    /// made anew, and the index for Bases only as far as this note goes.
    fn edited(&mut self, rel: &Path) {
        self.data_gen += 1;
        if let Some(touched) = &mut self.index_touched {
            touched.push(rel.to_path_buf());
        }
    }

    fn set_text(&mut self, rel: &Path, text: String) {
        if self.unreadable.iter().any(|p| p == rel) {
            return; // what is on disk was never seen: no edit may replace it
        }
        self.edited(rel);
        if let Some(n) = self.note_mut(rel) {
            let old = std::mem::replace(&mut n.text, text);
            let shape = n.reparse();
            self.reshaped(shape);
            if !self.dirty.contains_key(rel) {
                self.seen.insert(rel.to_path_buf(), old); // what the file holds, until this is saved
            }
            self.dirty.insert(rel.to_path_buf(), Instant::now());
        }
    }

    /// Insert text after the block being edited, or at the end of the note.
    fn insert_text(&mut self, rel: &Path, ins: &str) {
        let Some(n) = self.note(rel) else { return };
        let mut lines: Vec<String> = n.text.split('\n').map(String::from).collect();
        let at = match &self.live_edit {
            Some((r, s, c)) if r == rel => s + c,
            _ => lines.len(),
        };
        let at = at.min(lines.len());
        lines.splice(at..at, ins.split('\n').map(String::from));
        self.live_edit = None;
        self.set_text(rel, lines.join("\n"));
        self.flush();
    }

    fn rename(&mut self, rel: PathBuf, new_name: String) {
        let new_name = new_name.trim().replace(['/', '\\', ':'], "-");
        let ext = rel.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
        let old = rel.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        if new_name.is_empty() || new_name == old {
            return;
        }
        self.relocate(&rel, &rel.with_file_name(format!("{new_name}{ext}")));
    }

    /// Move a file into the vault's own `.trash` folder (recoverable).
    fn trash(&mut self, rel: PathBuf) {
        if self.to_trash(&rel, None).is_some() {
            self.live_edit = None;
            // the rescan also drops what was held of an open canvas or base that went along
            self.rescan();
        }
    }

    /// The move itself: where the file is now, or `None` when it stays (the user is told).
    /// What is held of it in memory is still here; a rescan drops that. `note` is told where
    /// the file goes before it goes there, and can still stop the move; it is told again when
    /// that name was taken at the last moment and another one is tried.
    fn to_trash(&mut self, rel: &Path, note: Option<&dyn Fn(&Path) -> std::io::Result<()>>) -> Option<PathBuf> {
        let rel = rel.to_path_buf();
        let v = self.vault.clone()?;
        self.flush();
        // an edit still waiting for this file (failed save, open conflict) is not in the file:
        // it would go to the trash as the older text. It stays where it is, like for a rename.
        if let Some(d) = self.dirty.keys().filter(|d| d.starts_with(&rel)).min().cloned() {
            self.fail("“{}” could not be moved to the trash.", &rel, i18n::tr("“{}” has changes that are not saved yet").replace("{}", &rel_str(&d)));
            return None;
        }
        let bin = v.join(".trash");
        let _ = fs::create_dir_all(&bin);
        let name = rel.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let from = v.join(&rel);
        // A free name is looked for, and the file is moved there in one step that cannot
        // replace what another program put there in between: then the next name is tried.
        // What is moved is the file that stood at the source at that instant. A file that
        // stands there afterwards is another one, made since, and none of our business.
        let mut i = 0;
        let dest = loop {
            let dest = bin.join(trash_name(&name, i));
            i += 1;
            if fs::symlink_metadata(&dest).is_ok() {
                continue;
            }
            if let Some(Err(e)) = note.map(|note| note(&dest)) {
                self.fail("“{}” could not be moved to the trash.", &rel, e);
                return None;
            }
            // a file that stays where it is keeps its unsaved edit and its conflict
            #[cfg(test)]
            if let Some(interrupt) = extras::review_tests::BEFORE_TRASH_MOVE.take() {
                interrupt(&dest);
            }
            match move_new(&from, &dest) {
                Ok(()) => break dest,
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => {
                    self.fail("“{}” could not be moved to the trash.", &rel, e);
                    return None;
                }
            }
        };
        // Undo in a base must not reach a file that stands at this path from now on, and be
        // it there before the vault is read again: that is another note.
        self.bases.values_mut().for_each(|(_, st)| st.gone(&|p| p.starts_with(&rel)));
        #[cfg(test)]
        if let Some(interrupt) = extras::review_tests::AFTER_TRASH_MOVE.take() {
            interrupt(&dest);
        }
        Some(dest)
    }

    /// Copy a file into the attachment folder (`attach_dir`), under the first name that is
    /// free there. When it cannot be done the user is told, and nothing of it is left.
    fn import_file(&mut self, src: &Path) -> Option<PathBuf> {
        let v = self.vault.clone()?;
        let name = src.file_name()?.to_string_lossy().into_owned();
        let (stem, ext) = match name.rsplit_once('.') {
            Some((s, e)) => (s.to_string(), format!(".{e}")),
            None => (name.clone(), String::new()),
        };
        let copied = self.attach_dir().and_then(|folder| {
            // one copy, under the first name that is free when the copy is done
            let names = (0..).map(|i| v.join(&folder).join(if i == 0 { format!("{stem}{ext}") } else { format!("{stem} {i}{ext}") }));
            copy_to_free(&fs::File::open(src)?, names)
        });
        match copied {
            Ok(at) => at.strip_prefix(&v).ok().map(Path::to_path_buf),
            Err(e) => {
                self.fail("“{}” could not be added as an attachment.", src, e);
                None
            }
        }
    }

    fn apply(&mut self, act: Act, ctx: &egui::Context) {
        match act {
            Act::Open(p, new_tab) => self.open(p, new_tab),
            Act::OpenLink(t) if t.contains('#') => {
                // [[Note#Heading]], [[Note#^block]], [[#Heading]]
                let (file, frag) = t.split_once('#').unwrap_or((&t, ""));
                let rel = if file.trim().is_empty() { self.current() } else { self.resolve(file) };
                match rel {
                    Some(rel) => {
                        self.open(rel.clone(), false);
                        self.goto_section(&rel, frag);
                    }
                    None => self.apply(Act::OpenLink(file.to_string()), ctx),
                }
            }
            Act::OpenLink(t) => match self.resolve(&t) {
                Some(p) => self.open(p, false),
                None => {
                    let name = t.trim().trim_start_matches('/').replace(['\\', ':'], "-");
                    let rel = if name.to_lowercase().ends_with(".md") { PathBuf::from(name) } else { PathBuf::from(format!("{name}.md")) };
                    self.create(rel, "");
                }
            },
            Act::NewNote(folder) => {
                let rel = self.unique(&folder, "Untitled", ".md");
                self.create(rel, "");
                let dm = self.default_mode;
                if let Some(t) = self.tabs.get_mut(self.active) {
                    if t.mode == Mode::Reading {
                        t.mode = dm;
                    }
                }
                self.focus_title = self.current();
            }
            Act::NewCanvas => {
                let rel = self.unique(Path::new(""), "Untitled", ".canvas");
                self.create(rel, "{\"nodes\":[],\"edges\":[]}");
            }
            Act::NewFolder(parent) => {
                if let Some(v) = self.vault.clone() {
                    let rel = self.unique(&parent, "Untitled folder", "");
                    let _ = fs::create_dir_all(v.join(&rel));
                    self.rescan();
                    let name = rel.file_name().unwrap_or_default().to_string_lossy().into_owned();
                    self.renaming = Some((rel, name));
                }
            }
            Act::NewTab => {
                self.flush();
                self.tabs.push(TabS::new(Tab::Empty, self.default_mode));
                self.active = self.tabs.len() - 1;
            }
            Act::Rename(p, n) => {
                self.renaming = None;
                if self.folders.contains(&p) {
                    let n = n.trim().replace(['/', '\\', ':'], "-");
                    if !n.is_empty() {
                        self.relocate(&p, &p.with_file_name(n));
                    }
                } else {
                    self.rename(p, n)
                }
            }
            Act::StartRename(rel) => {
                let name = if self.folders.contains(&rel) { rel.file_name() } else { rel.file_stem() }.unwrap_or_default().to_string_lossy().into_owned();
                self.renaming = Some((rel, name));
                self.left = true;
                self.left_view = LeftView::Files;
            }
            Act::RenameBuf(b) => {
                if let Some((_, buf)) = &mut self.renaming {
                    *buf = b;
                }
            }
            Act::ToggleFolder(f) => {
                if !self.collapsed.remove(&f) {
                    self.collapsed.insert(f);
                }
            }
            Act::SelectTab(i) => {
                self.flush();
                self.live_edit = None;
                self.active = i.min(self.tabs.len().saturating_sub(1));
            }
            Act::MoveTab(from, to) => self.move_tab(from, to),
            Act::AppendLine => {
                if let Tab::Note(rel) = self.tab() {
                    let mut t = self.note(&rel).map(|n| n.text.clone()).unwrap_or_default();
                    if !t.is_empty() {
                        t.push('\n');
                    }
                    let n = t.split('\n').count();
                    self.set_text(&rel, t);
                    self.apply(Act::StartEdit(rel, n - 1, 1), ctx);
                }
            }
            Act::AskDelete(p) => self.confirm_delete = Some(p),
            Act::ToggleBookmark(p) => {
                let p = if p.as_os_str().is_empty() { self.current().unwrap_or_default() } else { p };
                if p.as_os_str().is_empty() {
                    return;
                }
                let v = self.vault_key();
                if self.bookmarked(&p) {
                    self.bookmarks.retain(|(bv, br)| !(*bv == v && *br == p));
                } else {
                    self.bookmarks.push((v, p));
                }
            }
            Act::ToggleTask(rel, line) => {
                if let Some(note) = self.note(&rel) {
                    let mut lines: Vec<&str> = note.text.split('\n').collect();
                    if let Some(updated) = lines.get(line).and_then(|l| md::toggle_task(l)) {
                        lines[line] = &updated;
                        self.set_text(&rel, lines.join("\n"));
                        self.flush();
                    }
                }
            }
            Act::Search(q) => {
                self.left = true;
                self.left_view = LeftView::Search;
                if !q.is_empty() {
                    self.search = q;
                }
                self.focus_search = true;
            }
            Act::Graph => self.show_tab(Tab::Graph, true, true),
            Act::Daily => {
                let (d, _) = date_time();
                match self.resolve(&d) {
                    Some(p) => self.open(p, true),
                    None => self.create(PathBuf::from(format!("{d}.md")), ""),
                }
            }
            Act::Palette(k) => {
                if k == PKind::Templates && !matches!(self.tab(), Tab::Note(_)) {
                    return;
                }
                self.palette = Some((k, String::new(), 0));
            }
            Act::InsertTemplate(t) => {
                if let (Some(rel), Some(tpl)) = (self.current(), self.note(&t).map(|n| n.text.clone())) {
                    let (d, time) = date_time();
                    let title = rel.file_stem().unwrap_or_default().to_string_lossy().into_owned();
                    let body = tpl.replace("{{title}}", &title).replace("{{date}}", &d).replace("{{time}}", &time);
                    self.insert_text(&rel, &body);
                }
            }
            Act::CanvasAddNote(note) => {
                if let Tab::Canvas(c) = self.tab() {
                    if self.unreadable.contains(&c) {
                        return; // not shown, and never written
                    }
                    if let Some(view) = self.canvases.get_mut(&c) {
                        let n = canvas::Node { file: Some(rel_str(&note)), ..canvas::Node::new("file", self.canvas_pos - Vec2::new(200.0, 200.0), Vec2::new(400.0, 400.0)) };
                        view.sel = Some(n.id.clone());
                        view.doc.nodes.push(n);
                        view.dirty = true;
                    }
                }
            }
            Act::ToggleReading => {
                let dm = self.default_mode;
                if let Some(t) = self.tabs.get_mut(self.active) {
                    t.mode = if t.mode == Mode::Reading { dm } else { Mode::Reading };
                }
                self.live_edit = None;
            }
            Act::ToggleLiveSource => {
                if let Some(t) = self.tabs.get_mut(self.active) {
                    t.mode = if t.mode == Mode::Live { Mode::Source } else { Mode::Live };
                }
                self.live_edit = None;
            }
            Act::SetMode(m) => {
                if let Some(t) = self.tabs.get_mut(self.active) {
                    t.mode = m;
                }
                self.live_edit = None;
            }
            Act::ToggleLeft => self.left = !self.left,
            Act::ToggleRight => self.right = !self.right,
            Act::CloseTab(i) => self.close_tab(i),
            Act::Settings => self.settings = true,
            Act::ToggleTheme => {
                self.dark = !self.dark;
                apply_theme(ctx, self.dark);
            }
            Act::OpenVault => {
                if let Some(d) = rfd::FileDialog::new().set_title("Choose a folder for the vault").pick_folder() {
                    self.switch_vault(d);
                }
            }
            Act::SwitchVault(d) => {
                if d.is_dir() {
                    self.switch_vault(d);
                }
            }
            Act::ManageVaults(on) => {
                self.manage = on;
                self.new_vault = None;
            }
            Act::ForgetVault(d) => {
                self.vaults.retain(|v| *v != d);
                self.sessions.remove(&d);
            }
            Act::CreateVault => self.create_vault(),
            Act::NewBase(folder) => {
                let folder = if folder.as_os_str() == "\u{1}here" { self.current().and_then(|c| c.parent().map(Path::to_path_buf)).unwrap_or_default() } else { folder };
                let rel = self.unique(&folder, "Untitled", ".base");
                self.create(rel, bases::NEW_BASE);
            }
            Act::InsertBase => {
                if let Tab::Note(rel) = self.tab() {
                    let body = format!("```base\n{}```", bases::NEW_BASE);
                    self.insert_text(&rel, &body);
                }
            }
            Act::AddProperty => {
                if let Tab::Note(rel) = self.tab() {
                    self.props.new_key = Some(props::NewKey::new(rel, None));
                    if let Some(t) = self.tabs.get_mut(self.active) {
                        if t.mode == Mode::Source {
                            t.mode = Mode::Live;
                        }
                    }
                }
            }
            Act::Fold(line) => {
                if let Some(rel) = self.current() {
                    let f = self.folds.entry(rel).or_default();
                    match f.iter().position(|l| *l == line) {
                        Some(i) => {
                            f.remove(i);
                        }
                        None => f.push(line),
                    }
                }
            }
            Act::FoldAll(on) => {
                if let Some(rel) = self.current() {
                    let text = self.note(&rel).map(|n| n.text.clone()).unwrap_or_default();
                    let lines: Vec<&str> = text.split('\n').collect();
                    let all: Vec<usize> = if on { (0..lines.len()).filter(|&i| md::fold_end(&lines, i) > i + 1).collect() } else { vec![] };
                    self.folds.insert(rel, all);
                }
            }
            Act::Find(replace) => {
                if matches!(self.tab(), Tab::Note(_)) {
                    let fb = self.find.get_or_insert_with(Default::default);
                    fb.focus = true;
                    fb.replace |= replace;
                }
            }
            Act::Slides => {
                if let Tab::Note(rel) = self.tab() {
                    self.flush();
                    self.slides = Some((rel, 0));
                }
            }
            Act::RandomNote => self.random_note(),
            Act::UniqueNote => self.unique_note(),
            Act::MergeInto(t) => self.merge_into(t),
            Act::Extract => self.extract_selection(ctx),
            Act::SaveWorkspace(n) => self.save_workspace(&n),
            Act::LoadWorkspace(n) => self.load_workspace(&n),
            Act::Move(from, to) => self.move_path(from, to),
            Act::CopyUri => {
                if let Some(c) = self.current() {
                    ctx.copy_text(self.uri_for(&c));
                }
            }
            Act::Split(down) => self.split(down),
            Act::Menu(id) => {
                let mut more = vec![];
                self.menu_command(id, ctx, &mut more);
                for a in more {
                    self.apply(a, ctx);
                }
            }
            Act::DocBacklinks => self.doc_backlinks = !self.doc_backlinks,
            Act::RightView(v) => {
                self.right = true;
                self.right_view = v;
            }
            Act::Reveal(rel) => {
                for a in rel.ancestors().skip(1) {
                    self.collapsed.remove(a);
                }
                self.left = true;
                self.left_view = LeftView::Files;
                self.reveal = Some(rel);
            }
            Act::FoldStep(more) => {
                if let Some(rel) = self.current() {
                    let text = self.note(&rel).map(|n| n.text.clone()).unwrap_or_default();
                    let lines: Vec<&str> = text.split('\n').collect();
                    // level: headings 1–6, list items 7 + indent
                    let level = |i: usize| md::heading(lines[i]).map_or(7 + lines[i].len() - lines[i].trim_start().len(), |(l, _)| l);
                    let foldable: Vec<usize> = (0..lines.len()).filter(|&i| md::fold_end(&lines, i) > i + 1).collect();
                    let f = self.folds.entry(rel).or_default();
                    if more {
                        // fold the deepest level that is still open
                        if let Some(lv) = foldable.iter().filter(|i| !f.contains(i)).map(|&i| level(i)).max() {
                            let add: Vec<usize> = foldable.iter().copied().filter(|i| level(*i) == lv && !f.contains(i)).collect();
                            f.extend(add);
                        }
                    } else if let Some(lv) = f.iter().filter(|&&i| i < lines.len()).map(|&i| level(i)).min() {
                        f.retain(|&i| i >= lines.len() || level(i) != lv);
                    }
                }
            }
            Act::PopOut => self.pop_out(),
            Act::ToggleStacked => self.stacked = !self.stacked,
            Act::OpenWeb(u) => self.show_tab(Tab::Web(panes::web_address(&u)), true, true),
            Act::Recovery => {
                self.settings = true;
                self.settings_page = 6;
                self.recovery_sel = None;
                self.recovery_dest = None;
            }
            Act::ScrollTo(i) => {
                self.scroll_to = Some(i);
                if let Some(t) = self.tabs.get_mut(self.active) {
                    if t.mode == Mode::Source {
                        t.mode = Mode::Live;
                    }
                }
            }
            Act::RenameCurrent => self.focus_title = self.current(),
            Act::DeleteCurrent => self.confirm_delete = self.current(),
            Act::Back | Act::Forward => {
                let to = if matches!(act, Act::Back) { self.hist_pos.checked_sub(1) } else { Some(self.hist_pos + 1).filter(|i| *i < self.hist.len()) };
                if let Some(i) = to {
                    self.hist_pos = i;
                    let t = self.hist[i].clone();
                    self.show_tab(t, false, false);
                }
            }
            Act::StartEdit(rel, s, c) => {
                if let Some(n) = self.note(&rel) {
                    let lines: Vec<&str> = n.text.split('\n').collect();
                    self.edit_buf = lines[s.min(lines.len())..(s + c).min(lines.len())].join("\n");
                    // the undo history of the block edited before must not be replayed into this one
                    let id = self.editor_id(ctx, "live", &rel);
                    if let Some(mut st) = egui::TextEdit::load_state(ctx, id) {
                        st.clear_undoer();
                        st.store(ctx, id);
                    }
                    self.live_view = self.view_key(ctx);
                    self.live_edit = Some((rel, s, c));
                    self.edit_focus = true;
                }
            }
            Act::StopEdit(s) => {
                if self.live_edit.as_ref().is_some_and(|(_, es, _)| *es == s) {
                    self.live_edit = None;
                }
            }
            Act::CollapseAll => {
                if self.collapsed.is_empty() {
                    self.collapsed = self.folders.iter().cloned().collect();
                } else {
                    self.collapsed.clear();
                }
            }
        }
    }
}

// ---------- theme & fonts ----------

fn apply_theme(ctx: &egui::Context, dark: bool) {
    let p = pal(dark);
    let mut v = if dark { egui::Visuals::dark() } else { egui::Visuals::light() };
    v.panel_fill = p.side;
    v.window_fill = p.side;
    v.extreme_bg_color = p.bg;
    v.faint_bg_color = p.code_bg;
    v.hyperlink_color = p.accent;
    v.selection.bg_fill = p.accent.gamma_multiply(0.4);
    v.selection.stroke = Stroke::new(1.0, p.accent);
    v.override_text_color = Some(p.text);
    v.window_stroke = Stroke::new(1.0, p.border);
    v.window_corner_radius = CornerRadius::same(10);
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, p.border);
    v.widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
    v.widgets.inactive.bg_fill = p.border;
    v.widgets.inactive.bg_stroke = Stroke::NONE;
    v.widgets.hovered.weak_bg_fill = p.hover;
    v.widgets.hovered.bg_stroke = Stroke::NONE;
    v.widgets.active.weak_bg_fill = p.hover;
    for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active] {
        w.corner_radius = CornerRadius::same(5);
    }
    ctx.set_visuals(v);
}

fn install_fonts(ctx: &egui::Context) {
    let read = |c: &[&str]| c.iter().find_map(|p| fs::read(p).ok());
    let mut defs = egui::FontDefinitions::default();
    // system UI font first (variable on macOS/Windows 11, so bold works); egui's fonts stay as fallback for symbols
    if let Some(b) = read(&[
        "/System/Library/Fonts/SFNS.ttf",
        "C:\\Windows\\Fonts\\SegUIVar.ttf",
        "C:\\Windows\\Fonts\\segoeui.ttf",
        "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
        "/usr/share/fonts/noto/NotoSans-Regular.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "/usr/share/fonts/TTF/DejaVuSans.ttf",
    ]) {
        defs.font_data.insert("sys".into(), Arc::new(egui::FontData::from_owned(b)));
        defs.families.entry(egui::FontFamily::Proportional).or_default().insert(0, "sys".into());
    }
    if let Some(b) = read(&["/System/Library/Fonts/SFNSMono.ttf", "C:\\Windows\\Fonts\\consola.ttf", "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf", "/usr/share/fonts/TTF/DejaVuSansMono.ttf"]) {
        defs.font_data.insert("sysmono".into(), Arc::new(egui::FontData::from_owned(b)));
        defs.families.entry(egui::FontFamily::Monospace).or_default().insert(0, "sysmono".into());
    }
    ctx.set_fonts(defs);
    ctx.global_style_mut(|s| {
        use egui::TextStyle::*;
        s.text_styles.insert(Body, FontId::proportional(14.0));
        s.text_styles.insert(Button, FontId::proportional(14.0));
        s.text_styles.insert(Small, FontId::proportional(12.0));
        s.text_styles.insert(Heading, FontId::proportional(20.0));
        s.text_styles.insert(Monospace, FontId::monospace(13.0));
        s.spacing.button_padding = Vec2::new(8.0, 4.0);
    });
}

// ---------- small widgets ----------

fn icon_btn(ui: &mut egui::Ui, icon: &str, tip: &str, on: bool, p: &Pal) -> bool {
    icon_resp(ui, icon, tip, on, p).clicked()
}

/// A drawn line icon that reacts to hover; all icon buttons use this, never a font glyph.
fn icon_resp(ui: &mut egui::Ui, icon: &str, tip: &str, on: bool, p: &Pal) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(Vec2::splat(28.0), Sense::click());
    if resp.hovered() || on {
        ui.painter().rect_filled(r, 5.0, p.hover);
    }
    let c = if on || resp.hovered() { p.text } else { p.muted };
    icons::draw(ui.painter(), r, icon, c);
    resp.on_hover_text(tip)
}

/// Icon button that opens a menu.
fn icon_menu(ui: &mut egui::Ui, icon: &str, tip: &str, p: &Pal, add: impl FnOnce(&mut egui::Ui)) {
    let resp = icon_resp(ui, icon, tip, false, p);
    egui::Popup::menu(&resp).show(add);
}

/// One row of the file tree.
fn tree_row(ui: &mut egui::Ui, depth: usize, label: &str, badge: &str, folder: Option<bool>, selected: bool, p: &Pal) -> egui::Response {
    let w = ui.available_width();
    let (r, resp) = ui.allocate_exact_size(Vec2::new(w, 27.0), Sense::click_and_drag());
    let painter = ui.painter();
    if resp.dnd_hover_payload::<PathBuf>().is_some() && folder.is_some() {
        painter.rect(r, 6.0, p.accent.gamma_multiply(0.15), Stroke::new(1.0, p.accent), egui::StrokeKind::Inside);
    } else if selected {
        painter.rect_filled(r, 6.0, p.hover);
    } else if resp.hovered() {
        painter.rect_filled(r, 6.0, p.hover.gamma_multiply(0.6));
    }
    for d in 1..=depth {
        let x = r.left() + 18.0 * d as f32 - 4.0;
        painter.vline(x, r.y_range(), Stroke::new(1.0, p.border));
    }
    let x0 = r.left() + 18.0 * depth as f32 + 12.0;
    if let Some(open) = folder {
        icons::draw(painter, Rect::from_center_size(Pos2::new(x0 + 4.0, r.center().y), Vec2::splat(16.0)), if open { "chev-down" } else { "chev-right" }, p.faint);
    }
    let tx = x0 + 18.0;
    let color = if selected { p.text } else { p.text.gamma_multiply(0.88) };
    let galley = painter.layout_no_wrap(label.to_string(), FontId::proportional(14.5), color);
    let gw = galley.size().x;
    painter.with_clip_rect(r).galley(Pos2::new(tx, r.center().y - galley.size().y / 2.0), galley, color);
    if !badge.is_empty() {
        let br = Rect::from_min_size(Pos2::new(tx + gw + 6.0, r.center().y - 8.0), Vec2::new(badge.len() as f32 * 6.5 + 8.0, 16.0));
        painter.rect_filled(br, 3.0, p.border);
        painter.text(br.center(), Align2::CENTER_CENTER, badge, FontId::proportional(10.0), p.muted);
    }
    resp
}

// ---------- app UI parts ----------

impl App {
    /// What every folder holds (see `Folder`), sorted out once after a scan of the vault: the
    /// file tree is drawn on every frame, folder by folder.
    fn tree(&self) -> std::rc::Rc<HashMap<PathBuf, Folder>> {
        let made = (self.lists_gen, self.notes.len(), self.files.len(), self.folders.len());
        let mut cache = self.tree_cache.borrow_mut();
        if let Some((m, tree)) = &*cache {
            if *m == made {
                return tree.clone();
            }
        }
        let mut tree: HashMap<PathBuf, Folder> = HashMap::new();
        let parent = |p: &Path| p.parent().unwrap_or(Path::new("")).to_path_buf();
        for f in &self.folders {
            tree.entry(parent(f)).or_default().folders.push(f.clone());
        }
        for n in &self.notes {
            tree.entry(parent(&n.rel)).or_default().items.push((n.name.clone(), n.rel.clone(), String::new()));
        }
        for f in &self.files {
            let stem = f.file_stem().unwrap_or_default().to_string_lossy().into_owned();
            let ext = f.extension().map(|e| e.to_string_lossy().to_uppercase()).unwrap_or_default();
            tree.entry(parent(f)).or_default().items.push((stem, f.clone(), ext));
        }
        for held in tree.values_mut() {
            held.folders.sort_by_cached_key(|f| rel_str(f).to_lowercase());
            held.items.sort_by_cached_key(|(name, _, _)| name.to_lowercase());
        }
        let tree = std::rc::Rc::new(tree);
        *cache = Some((made, tree.clone()));
        tree
    }

    fn file_tree(&self, ui: &mut egui::Ui, folder: &Path, depth: usize, acts: &mut Vec<Act>, p: &Pal) {
        let cur = self.current();
        let tree = self.tree();
        let Some(held) = tree.get(folder) else { return };
        for f in &held.folders {
            let name = f.file_name().unwrap_or_default().to_string_lossy().into_owned();
            if let Some((rel, buf)) = &self.renaming {
                if rel == f {
                    rename_field(ui, depth, rel, buf, acts);
                    continue;
                }
            }
            let open = !self.collapsed.contains(f);
            let r = tree_row(ui, depth, &name, "", Some(open), false, p);
            if r.clicked() {
                acts.push(Act::ToggleFolder(f.clone()));
            }
            // drag files and folders onto a folder to move them
            r.dnd_set_drag_payload(f.clone());
            if let Some(src) = r.dnd_release_payload::<PathBuf>() {
                acts.push(Act::Move((*src).clone(), f.clone()));
            }
            r.context_menu(|ui| {
                if ui.button(crate::i18n::tr("New note")).clicked() {
                    acts.push(Act::NewNote(f.clone()));
                    ui.close();
                }
                if ui.button(crate::i18n::tr("New folder")).clicked() {
                    acts.push(Act::NewFolder(f.clone()));
                    ui.close();
                }
                if ui.button(crate::i18n::tr("New base")).clicked() {
                    acts.push(Act::NewBase(f.clone()));
                    ui.close();
                }
                if ui.button(crate::i18n::tr("Rename…")).clicked() {
                    acts.push(Act::StartRename(f.clone()));
                    ui.close();
                }
            });
            if open {
                self.file_tree(ui, f, depth + 1, acts, p);
            }
        }
        // The rows all have one height: those above and below what is in sight are passed
        // over in one step each. (Not where a row of this folder is being renamed, or is
        // to be scrolled to: then all of them are laid out.)
        const ROW: f32 = 27.0;
        let here = |p: &Option<PathBuf>| p.as_ref().is_some_and(|p| p.parent() == Some(folder));
        let (first, last) = if here(&self.reveal) || here(&self.renaming.as_ref().map(|(r, _)| r.clone())) {
            (0, held.items.len())
        } else {
            let (top, sight) = (ui.cursor().top(), ui.clip_rect());
            let row = |y: f32| (((y - top) / ROW).max(0.0) as usize).min(held.items.len());
            (row(sight.top()), row(sight.bottom() + ROW))
        };
        if first > 0 {
            ui.allocate_space(Vec2::new(ui.available_width(), first as f32 * ROW));
        }
        let below = (held.items.len() - last.max(first)) as f32 * ROW;
        for (name, rel, badge) in &held.items[first..last.max(first)] {
            if let Some((r, buf)) = &self.renaming {
                if r == rel {
                    rename_field(ui, depth, r, buf, acts);
                    continue;
                }
            }
            let sel = cur.as_ref() == Some(&rel);
            let r = tree_row(ui, depth, &name, &badge, None, sel, p);
            if self.reveal.as_ref() == Some(&rel) {
                r.scroll_to_me(Some(Align::Center));
            }
            r.dnd_set_drag_payload(rel.clone());
            if let Some(src) = r.dnd_release_payload::<PathBuf>() {
                acts.push(Act::Move((*src).clone(), folder.to_path_buf()));
            }
            if r.clicked() {
                let new_tab = ui.input(|i| i.modifiers.command);
                acts.push(Act::Open(rel.clone(), new_tab));
            }
            r.context_menu(|ui| {
                if ui.button(crate::i18n::tr("Open in new tab")).clicked() {
                    acts.push(Act::Open(rel.clone(), true));
                    ui.close();
                }
                if ui.button(crate::i18n::tr("Rename…")).clicked() {
                    acts.push(Act::StartRename(rel.clone()));
                    ui.close();
                }
                if ui.button(crate::i18n::tr("Copy NotesVault URL")).clicked() {
                    ui.ctx().copy_text(self.uri_for(&rel));
                    ui.close();
                }
                if ui.button(crate::i18n::tr("Delete")).clicked() {
                    acts.push(Act::AskDelete(rel.clone()));
                    ui.close();
                }
            });
        }
        if below > 0.0 {
            ui.allocate_space(Vec2::new(ui.available_width(), below));
        }
    }

    fn graph(&mut self, ui: &mut egui::Ui, acts: &mut Vec<Act>, p: &Pal) {
        let (rect, resp) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
        // made anew when the notes or their links changed; the dots stay where they stood
        let made = self.made_of(LINKS);
        if self.graph.as_ref().is_none_or(|g| g.made != made) {
            let stood: HashMap<PathBuf, Vec2> = self.graph.take().map(|g| g.rels.into_iter().zip(g.pos).collect()).unwrap_or_default();
            let n = self.notes.len().max(1);
            let pos: Vec<Vec2> = self.notes.iter().enumerate().map(|(i, note)| stood.get(&note.rel).copied().unwrap_or_else(|| Vec2::angled(i as f32 / n as f32 * std::f32::consts::TAU) * (60.0 + 8.0 * i as f32))).collect();
            let ix = self.link_index();
            let (mut edges, mut deg) = (vec![], vec![0.0; pos.len()]);
            for (i, note) in self.notes.iter().enumerate() {
                for j in note.links.iter().filter_map(|l| ix.resolve(l)).filter_map(|to| self.note_at(&to)).filter(|j| *j != i) {
                    edges.push((i as u32, j as u32));
                    deg[i] += 1.0;
                    deg[j] += 1.0;
                }
            }
            self.graph = Some(Graph { made, rels: self.notes.iter().map(|n| n.rel.clone()).collect(), vel: vec![Vec2::ZERO; pos.len()], pos, edges, deg, settled: false });
        }
        let cur = self.current().and_then(|c| self.note_at(&c));
        let g = self.graph.as_mut().unwrap();
        if !g.settled {
            let mut force = repulsion(&g.pos);
            for (f, pos) in force.iter_mut().zip(&g.pos) {
                *f -= *pos * 0.01; // towards the middle
            }
            for &(a, b) in &g.edges {
                let d = g.pos[b as usize] - g.pos[a as usize];
                let f = d * 0.02 * (1.0 - 70.0 / d.length().max(1.0));
                force[a as usize] += f;
                force[b as usize] -= f;
            }
            let mut moving = false;
            for ((v, pos), f) in g.vel.iter_mut().zip(&mut g.pos).zip(force) {
                *v = (*v + f) * 0.6;
                moving |= v.length() > 0.05;
                *pos += *v;
            }
            g.settled = !moving;
            if moving {
                ui.ctx().request_repaint();
            }
        }
        if resp.dragged() {
            self.graph_pan += resp.drag_delta();
        }
        if resp.hovered() {
            let z = ui.input(|i| i.zoom_delta() * (1.0 + i.smooth_scroll_delta.y * 0.002));
            self.graph_zoom = (self.graph_zoom * z).clamp(0.2, 5.0);
        }
        let center = rect.center().to_vec2() + self.graph_pan;
        let zoom = self.graph_zoom;
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0.0, p.bg);
        // where each dot is on the screen, worked out once; only what is in sight is drawn
        let at: Vec<Pos2> = g.pos.iter().map(|v| (center + *v * zoom).to_pos2()).collect();
        let sight = rect.expand(60.0);
        let hover = resp.hover_pos().and_then(|m| at.iter().position(|pt| (*pt - m).length() < 8.0 * zoom.max(0.7)));
        // the dots linked with the one under the pointer: marked in one pass over the links
        let mut near = vec![hover.is_none(); at.len()];
        if let Some(h) = hover {
            near[h] = true;
            for &(a, b) in &g.edges {
                if a as usize == h {
                    near[b as usize] = true;
                } else if b as usize == h {
                    near[a as usize] = true;
                }
            }
        }
        for &(a, b) in &g.edges {
            let (from, to) = (at[a as usize], at[b as usize]);
            if !Rect::from_two_pos(from, to).intersects(rect) {
                continue;
            }
            let hl = hover.is_some_and(|h| h == a as usize || h == b as usize);
            let c = if hl { p.accent } else { p.muted.gamma_multiply(if hover.is_some() { 0.15 } else { 0.4 }) };
            painter.line_segment([from, to], Stroke::new(1.0, c));
        }
        for (i, note) in self.notes.iter().enumerate() {
            let pt = at[i];
            if !sight.contains(pt) {
                continue;
            }
            let r = (4.0 + g.deg[i].sqrt() * 1.5) * zoom.sqrt();
            let fade = if near[i] { 1.0 } else { 0.25 };
            let c = if hover == Some(i) || cur == Some(i) { p.accent } else { p.muted };
            painter.circle_filled(pt, r, c.gamma_multiply(fade));
            if zoom > 0.6 || hover == Some(i) {
                painter.text(pt + Vec2::new(0.0, r + 3.0), Align2::CENTER_TOP, &note.name, FontId::proportional(12.0), p.text.gamma_multiply(fade * 0.85));
            }
        }
        if let Some(h) = hover {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            if resp.clicked() {
                acts.push(Act::Open(self.notes[h].rel.clone(), false));
            }
        }
    }

    /// Note body in Live Preview: rendered blocks; the clicked block turns into raw Markdown.
    fn live_preview(&mut self, ui: &mut egui::Ui, rel: &Path, rx: &Rx, acts: &mut Vec<Act>, clicks: &mut Vec<Click>, scroll_to: Option<usize>) {
        let text = self.note(rel).map(|n| n.text.clone()).unwrap_or_default();
        let lines: Vec<&str> = text.split('\n').collect();
        let folded = self.folds.get(rel).cloned().unwrap_or_default();
        let rx = &Rx { lines: &lines, folded: &folded, scroll_line: scroll_to, ..*rx };
        let hidden = |s: usize| folded.iter().any(|&f| s > f && s < md::fold_end(&lines, f));
        // the block is edited in the pane or window that opened it only
        let here = self.live_view == self.view_key(ui.ctx());
        let editing = self.live_edit.as_ref().filter(|(r, _, _)| r == rel && here).map(|(_, s, c)| (*s, *c));
        let mut buf = std::mem::take(&mut self.edit_buf);
        let mut changed = false;
        let mut placed = false;
        let size = rx.size;
        let p = rx.p;
        // (what waits for the editor is its own: another note or pane drawn first leaves it)
        let focus = editing.is_some() && std::mem::take(&mut self.edit_focus);
        let click = ui.input(|i| i.pointer.primary_clicked());
        let names = self.link_names();
        let edit_click = self.edit_click.take_if(|_| editing.is_some());
        let mut ac = std::mem::take(&mut self.ac);
        let mut op = self.edit_op.take();
        let live_id = self.editor_id(ui.ctx(), "live", rel);
        // rendered text is not selectable here: dragging over a block opens it and selects in the editor
        ui.style_mut().interaction.selectable_labels = false;
        let drag_from = ui
            .input(|i| if i.pointer.primary_down() && i.pointer.is_decidedly_dragging() { i.pointer.press_origin() } else { None })
            .filter(|o| !focus && ui.ctx().dragged_id() != Some(live_id) && ui.ctx().layer_id_at(*o) == Some(ui.layer_id()) && ui.clip_rect().contains(*o));
        // the selection runs on into the neighbouring blocks: the editor grows over them,
        // so the selected text is always one continuous piece of Markdown
        use egui::text::{CCursor, CCursorRange};
        let chars = |n: usize| CCursorRange::two(CCursor::new(0), CCursor::new(n));
        let cursor = egui::TextEdit::load_state(ui.ctx(), live_id).and_then(|s| s.cursor.char_range()).map(|r| r.primary.index.0);
        let drag_y = ui.input(|i| i.pointer.latest_pos()).filter(|_| ui.ctx().dragged_id() == Some(live_id)).map(|p| p.y);
        let (mut grow_up, mut grow_down, mut grow_all) = (false, false, false);
        if let Some(c) = cursor.filter(|_| ui.memory(|m| m.has_focus(live_id))) {
            let (top, end) = (!buf.chars().take(c).any(|ch| ch == '\n'), buf.chars().count());
            let bottom = !buf.chars().skip(c).any(|ch| ch == '\n');
            ui.input(|i| {
                // the modifiers of the event itself: a menu command sends the key without holding them
                let hit = |k: Key, shift: bool, cmd: bool| i.events.iter().any(|e| matches!(e, egui::Event::Key { key, pressed: true, modifiers, .. } if *key == k && modifiers.shift == shift && modifiers.command == cmd));
                grow_up = (top && hit(Key::ArrowUp, true, false)) || (c == 0 && hit(Key::ArrowLeft, true, false));
                grow_down = (bottom && hit(Key::ArrowDown, true, false)) || (c == end && hit(Key::ArrowRight, true, false));
                grow_all = hit(Key::A, false, true);
            });
        }
        let mut grow = editing.map(|(s, c)| (s, s + c));
        // Page Up / Down left the editor: the block at that position opens
        let page_to = ac.page_to.take();
        let mut page_blk = None;
        let (mut prev_blk, mut next_blk) = (None, None);
        let mut editor = |ui: &mut egui::Ui, buf: &mut String, acts: &mut Vec<Act>, s: usize, ac: &mut complete::Ac| {
            let (r, ch) = complete::editor(ui, live_id, buf, 1, size, p, &names, ac, focus, edit_click, &mut op);
            // opened by a drag: the editor takes the drag over, so it goes on selecting
            if focus && ui.input(|i| i.pointer.primary_down()) {
                ui.ctx().set_dragged_id(live_id);
            }
            if r.lost_focus() {
                acts.push(Act::StopEdit(s));
            }
            ch
        };
        let mut prev_end = 0;
        // the properties above the text are drawn by properties_ui
        let body_start = props::parse(&text).map_or(0, |(_, s)| s);
        let blocks = md::blocks(&lines);
        // cursor keys leave the editor at its edges: the neighbouring line opens for editing
        // (as in Obsidian, where the whole note is one text the cursor walks through)
        if let (Some((es, ec)), Some(c), false) = (editing, cursor.filter(|_| ui.memory(|m| m.has_focus(live_id))), ac.active) {
            let visible = |l: &usize| !hidden(*l);
            let above = (body_start..es.min(lines.len())).rev().find(visible);
            let below = (es + ec..lines.len()).find(visible);
            let (first, last) = ((body_start..lines.len()).find(visible), (body_start..lines.len()).rev().find(visible));
            let (inf, end) = (f32::INFINITY, buf.chars().count());
            let nav = ui.input(|i| {
                let key = |k: Key, cmd: bool| i.events.iter().any(|e| matches!(e, egui::Event::Key { key, pressed: true, modifiers, .. } if *key == k && modifiers.command == cmd && !modifiers.shift && !modifiers.alt));
                if key(Key::ArrowUp, true) || key(Key::Home, true) {
                    first.map(|l| (l, Pos2::new(-inf, -inf)))
                } else if key(Key::ArrowDown, true) || key(Key::End, true) {
                    last.map(|l| (l, Pos2::new(inf, inf)))
                } else if key(Key::ArrowUp, false) && ac.top_row {
                    above.map(|l| (l, Pos2::new(ac.cursor_x, inf)))
                } else if key(Key::ArrowDown, false) && ac.bottom_row {
                    below.map(|l| (l, Pos2::new(ac.cursor_x, -inf)))
                } else if key(Key::ArrowLeft, false) && c == 0 {
                    above.map(|l| (l, Pos2::new(inf, inf)))
                } else if key(Key::ArrowRight, false) && c == end {
                    below.map(|l| (l, Pos2::new(-inf, -inf)))
                } else {
                    None
                }
            });
            if let Some((l, at)) = nav.filter(|(l, _)| *l < es || *l >= es + ec) {
                // a blank line between blocks is a line of its own
                let (s, e) = blocks.iter().copied().find(|(s, e)| l >= *s && l < *e).unwrap_or((l, l + 1));
                acts.push(Act::StartEdit(rel.to_path_buf(), s, e - s));
                self.edit_click = Some(at);
            }
        }
        for (s, e) in blocks.into_iter().filter(|(s, _)| *s >= body_start && !hidden(*s)) {
            if let Some((es, ec)) = editing {
                if s < es + ec && e > es {
                    if !placed {
                        changed |= editor(ui, &mut buf, acts, es, &mut ac);
                        placed = true;
                    }
                    prev_end = e;
                    continue;
                }
                if s >= es + ec && !placed {
                    changed |= editor(ui, &mut buf, acts, es, &mut ac);
                    placed = true;
                }
            }
            if s > prev_end && prev_end > 0 {
                ui.add_space(size * 0.55);
            }
            let before = clicks.len();
            let r = ui.scope(|ui| md::render(ui, &lines[s..e], s, rx, clicks)).response;
            if let (Some(g), Some((es, ec))) = (&mut grow, editing) {
                if let Some(pg) = page_to {
                    if e <= es && page_blk.is_none() && pg.y <= r.rect.bottom() {
                        page_blk = Some((s, e));
                    } else if s >= es + ec && pg.y >= r.rect.top() {
                        page_blk = Some((s, e));
                    }
                }
                if e <= es {
                    prev_blk = Some(s);
                    if drag_y.is_some_and(|y| y < r.rect.bottom()) {
                        g.0 = g.0.min(s);
                    }
                } else if s >= es + ec {
                    next_blk = next_blk.or(Some(e));
                    if drag_y.is_some_and(|y| y > r.rect.top()) {
                        g.1 = g.1.max(e);
                    }
                }
            }
            // an embedded base is interactive: its source opens on double-click only
            let is_base = lines[s].trim_start().starts_with("```base") || (lines[s].contains("![[") && lines[s].to_lowercase().contains(".base"));
            let hit = if is_base { ui.input(|i| i.pointer.button_double_clicked(egui::PointerButton::Primary)) } else { click };
            let right = ui.input(|i| i.pointer.secondary_clicked());
            if right && !is_base && ui.rect_contains_pointer(r.rect.expand2(Vec2::new(0.0, 3.0))) {
                acts.push(Act::StartEdit(rel.to_path_buf(), s, e - s));
                self.edit_click = ui.input(|i| i.pointer.interact_pos());
                complete::open_menu_next();
            }
            if hit && clicks.len() == before && ui.rect_contains_pointer(r.rect.expand2(Vec2::new(0.0, 3.0))) {
                acts.push(Act::StartEdit(rel.to_path_buf(), s, e - s));
                self.edit_click = ui.input(|i| i.pointer.interact_pos());
            }
            if let Some(o) = drag_from.filter(|o| !is_base && r.rect.expand2(Vec2::new(0.0, 3.0)).contains(*o)) {
                acts.push(Act::StartEdit(rel.to_path_buf(), s, e - s));
                self.edit_click = Some(o);
            }
            prev_end = e;
        }
        if let Some((es, _)) = editing {
            if !placed {
                changed |= editor(ui, &mut buf, acts, es, &mut ac);
            }
        }
        // click below the text: continue writing at the end of the note
        // (shorter when the backlinks follow the note)
        let rest_h = if self.doc_backlinks { 60.0 } else { ui.available_height().max(160.0) };
        let rest = ui.allocate_response(Vec2::new(ui.available_width(), rest_h), Sense::click());
        if rest.clicked() {
            if lines.last().is_some_and(|l| l.trim().is_empty()) {
                acts.push(Act::StartEdit(rel.to_path_buf(), lines.len() - 1, 1));
            } else {
                acts.push(Act::AppendLine);
            }
        }
        if let (Some((s, e)), Some(pg)) = (page_blk, page_to) {
            acts.push(Act::StartEdit(rel.to_path_buf(), s, e - s));
            self.edit_click = Some(pg);
        }
        if changed {
            if let Some((es, ec)) = editing {
                let mut all: Vec<&str> = lines.clone();
                // delete line / cut line took the whole editor: its lines go, the next line opens
                let gone = ac.gone && all.len() > ec;
                let new: Vec<&str> = if gone { vec![] } else { buf.split('\n').collect() };
                let nc = new.len();
                all.splice(es.min(all.len())..(es + ec).min(all.len()), new);
                self.set_text(rel, all.join("\n"));
                self.live_edit = Some((rel.to_path_buf(), es, nc));
                if gone {
                    acts.push(Act::StartEdit(rel.to_path_buf(), es.min(all.len() - 1), 1));
                    self.edit_click = Some(Pos2::new(f32::NEG_INFINITY, f32::NEG_INFINITY));
                }
            }
        }
        if let (Some((mut ns, mut ne)), Some((es, ec)), false) = (grow, editing, changed) {
            if grow_up {
                ns = prev_blk.unwrap_or(ns).min(ns);
            }
            if grow_down {
                ne = next_blk.unwrap_or(ne).max(ne);
            }
            if grow_all {
                (ns, ne) = (body_start.min(ns), lines.len());
            }
            let (es, ne) = (es.min(lines.len()), ne.min(lines.len()));
            if ns < es || ne > es + ec {
                let shift: usize = lines[ns..es].iter().map(|l| l.chars().count() + 1).sum();
                buf = lines[ns..ne].join("\n");
                self.live_edit = Some((rel.to_path_buf(), ns, ne - ns));
                let mut st = egui::TextEdit::load_state(ui.ctx(), live_id).unwrap_or_default();
                let range = if grow_all {
                    Some(chars(buf.chars().count()))
                } else {
                    st.cursor.char_range().map(|r| CCursorRange { primary: CCursor::new(r.primary.index.0 + shift), secondary: CCursor::new(r.secondary.index.0 + shift), ..r })
                };
                st.cursor.set_char_range(range);
                // the undo history belongs to the old, shorter text
                st.clear_undoer();
                st.store(ui.ctx(), live_id);
                ui.ctx().request_repaint();
            }
        }
        self.edit_buf = buf;
        self.ac = ac;
        self.edit_op = op;
    }

    fn settings_ui(&mut self, ctx: &egui::Context, p: &Pal, acts: &mut Vec<Act>) {
        const PAGES: [&str; 7] = ["Editor", "Appearance", "Files & links", "Templates", "Vault", "Hotkeys", "File recovery"];
        let m = egui::Modal::new(Id::new("settings")).show(ctx, |ui| {
            ui.set_width(720.0);
            ui.set_height(440.0);
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(170.0);
                    ui.label(RichText::new(crate::i18n::tr("Options")).size(12.0).color(p.faint));
                    for (i, n) in PAGES.iter().enumerate() {
                        if ui.add_sized([160.0, 28.0], egui::Button::selectable(self.settings_page == i, crate::i18n::tr(n))).clicked() {
                            self.settings_page = i;
                        }
                    }
                });
                ui.separator();
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(bold(RichText::new(crate::i18n::tr(PAGES[self.settings_page])).size(18.0)));
                        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                            if icon_btn(ui, "close", crate::i18n::tr("Close"), false, p) {
                                self.settings = false;
                            }
                        });
                    });
                    ui.add_space(10.0);
                    let row = |ui: &mut egui::Ui, title: &str, desc: &str, add: &mut dyn FnMut(&mut egui::Ui)| {
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.set_width(330.0);
                                ui.label(RichText::new(title).size(14.5));
                                if !desc.is_empty() {
                                    ui.label(RichText::new(desc).size(12.5).color(p.muted));
                                }
                            });
                            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| add(ui));
                        });
                        ui.add_space(6.0);
                        ui.separator();
                        ui.add_space(6.0);
                    };
                    match self.settings_page {
                        0 => {
                            let mut lang = i18n::lang();
                            row(ui, crate::i18n::tr("Language"), crate::i18n::tr("Language of the app. The menu bar changes after a restart."), &mut |ui| {
                                egui::ComboBox::from_id_salt("lang").selected_text(i18n::LANGUAGES[lang]).show_ui(ui, |ui| {
                                    for (i, l) in i18n::LANGUAGES.iter().enumerate() {
                                        ui.selectable_value(&mut lang, i, *l);
                                    }
                                });
                            });
                            i18n::set_lang(lang);
                            row(ui, crate::i18n::tr("Default view for new tabs"), "New tabs open in editing or reading view.", &mut |ui| {
                                egui::ComboBox::from_id_salt("dv").selected_text(if self.default_reading { "Reading view" } else { "Editing view" }).show_ui(ui, |ui| {
                                    ui.selectable_value(&mut self.default_reading, false, "Editing view");
                                    ui.selectable_value(&mut self.default_reading, true, "Reading view");
                                });
                            });
                            row(ui, crate::i18n::tr("Smart quotes and dashes"), crate::i18n::tr("Typing \" or ' gives curly quotes; -- gives an em dash."), &mut |ui| {
                                ui.checkbox(&mut self.smart_dashes, crate::i18n::tr("Dashes"));
                                ui.checkbox(&mut self.smart_quotes, crate::i18n::tr("Quotes"));
                            });
                            row(ui, crate::i18n::tr("Text Replacement"), crate::i18n::tr("(c) → ©, (r) → ®, (tm) → ™, -> → →, <- → ←, ... → …"), &mut |ui| {
                                ui.checkbox(&mut self.text_replace, "");
                            });
                            row(ui, crate::i18n::tr("Default editing mode"), "Live Preview shows formatted text; Source mode shows plain Markdown.", &mut |ui| {
                                egui::ComboBox::from_id_salt("dm").selected_text(if self.default_mode == Mode::Source { "Source mode" } else { "Live Preview" }).show_ui(ui, |ui| {
                                    ui.selectable_value(&mut self.default_mode, Mode::Live, "Live Preview");
                                    ui.selectable_value(&mut self.default_mode, Mode::Source, "Source mode");
                                });
                            });
                            row(ui, crate::i18n::tr("Readable line length"), "Limit the line length for easier reading.", &mut |ui| {
                                ui.checkbox(&mut self.readable, "");
                            });
                        }
                        1 => {
                            let dark = self.dark;
                            row(ui, crate::i18n::tr("Base color scheme"), "Choose a dark or light look.", &mut |ui| {
                                if ui.selectable_label(!dark, crate::i18n::tr("Light")).clicked() && dark {
                                    acts.push(Act::ToggleTheme);
                                }
                                if ui.selectable_label(dark, crate::i18n::tr("Dark")).clicked() && !dark {
                                    acts.push(Act::ToggleTheme);
                                }
                            });
                            row(ui, crate::i18n::tr("Font size"), "Font size of the note text.", &mut |ui| {
                                ui.add(egui::Slider::new(&mut self.font_size, 12.0..=26.0).step_by(1.0));
                            });
                            let mut theme = self.theme;
                            let mut accent = self.accent;
                            row(ui, crate::i18n::tr("Theme"), "Color theme of the whole app.", &mut |ui| {
                                egui::ComboBox::from_id_salt("theme").selected_text(md::THEMES[theme]).show_ui(ui, |ui| {
                                    for (i, t) in md::THEMES.iter().enumerate() {
                                        ui.selectable_value(&mut theme, i, *t);
                                    }
                                });
                            });
                            row(ui, crate::i18n::tr("Accent color"), "Color of links, selections and highlights.", &mut |ui| {
                                if accent.is_some() && ui.button(crate::i18n::tr("Reset")).clicked() {
                                    accent = None;
                                }
                                let mut c = accent.unwrap_or(p.accent);
                                if ui.color_edit_button_srgba(&mut c).changed() {
                                    accent = Some(c);
                                }
                            });
                            if theme != self.theme || accent != self.accent {
                                self.theme = theme;
                                self.accent = accent;
                                md::set_theme(theme, accent);
                                apply_theme(ctx, self.dark);
                            }
                        }
                        2 => {
                            row(ui, crate::i18n::tr("Default location for new attachments"), "Files dropped or pasted into a note are copied here. Empty = vault root folder.", &mut |ui| {
                                ui.add(egui::TextEdit::singleline(&mut self.attach_folder).desired_width(160.0));
                            });
                            row(ui, crate::i18n::tr("Automatically update internal links"), "Renaming a file updates [[links]] to it in all notes.", &mut |ui| {
                                ui.label(RichText::new(crate::i18n::tr("always on")).color(p.muted));
                            });
                            row(ui, crate::i18n::tr("Open web links in the app"), "Links to web pages open in a web viewer tab instead of your browser.", &mut |ui| {
                                ui.checkbox(&mut self.web_links, "");
                            });
                            row(ui, crate::i18n::tr("Folder for unique notes"), "“Create new unique note” puts notes named by date and time here. Empty = vault root folder.", &mut |ui| {
                                ui.add(egui::TextEdit::singleline(&mut self.unique_folder).desired_width(160.0));
                            });
                        }
                        3 => {
                            row(ui, crate::i18n::tr("Template folder location"), "Notes in this folder are offered by “Insert template”. Placeholders: {{title}}, {{date}}, {{time}}.", &mut |ui| {
                                ui.add(egui::TextEdit::singleline(&mut self.template_folder).desired_width(160.0));
                            });
                        }
                        5 => self.hotkeys_ui(ui, p),
                        6 => self.recovery_ui(ui, p),
                        _ => {
                            let v = self.vault.as_ref().map(|v| v.display().to_string()).unwrap_or_default();
                            row(ui, crate::i18n::tr("Current vault"), &v, &mut |ui| {
                                if ui.button(crate::i18n::tr("Open another vault…")).clicked() {
                                    acts.push(Act::OpenVault);
                                }
                            });
                        }
                    }
                });
            });
        });
        if m.should_close() {
            self.settings = false;
        }
    }
}

fn rename_field(ui: &mut egui::Ui, depth: usize, rel: &Path, buf: &str, acts: &mut Vec<Act>) {
    let mut b = buf.to_string();
    let r = ui
        .horizontal(|ui| {
            ui.add_space(18.0 * depth as f32 + 28.0);
            ui.add(egui::TextEdit::singleline(&mut b).desired_width(f32::INFINITY))
        })
        .inner;
    if r.lost_focus() {
        acts.push(Act::Rename(rel.to_path_buf(), b));
    } else {
        r.request_focus();
        acts.push(Act::RenameBuf(b));
    }
}

mod view;

/// Where the project lives (Help ▸ Homepage, Community, Help Center).
const HOMEPAGE: &str = "https://git.rfc1437.de/hugo/NotesVault";

const RELEASE_NOTES: &str = "Version 0.1\n\n\
• Notes with Live Preview, Source mode and Reading view; properties, callouts, tables, footnotes, math and diagrams.\n\
• Bases with table, cards, list, kanban and map views, filters, formulas and summaries.\n\
• Canvas, graph view, daily notes, templates, bookmarks and search.\n\
• Split panes, stacked tabs, extra windows, PDF viewer, audio player and web viewer.\n\
• File recovery, note composer, slides, saved layouts, custom hotkeys, themes, German interface.\n\
• notesvault:// links and a menu bar like the original app.";

/// Program name (settings folder) and the title people see.
const APP_ID: &str = "NotesVault";
const APP_TITLE: &str = "Notes Vault";

/// Settings used to live under the old name "Notizen"; copy them over once.
fn migrate_settings() {
    if let (Some(new), Some(old)) = (eframe::storage_dir(APP_ID), eframe::storage_dir("Notizen")) {
        let (from, to) = (old.join("app.ron"), new.join("app.ron"));
        if from.is_file() && !to.exists() && fs::create_dir_all(&new).is_ok() {
            let _ = copy_in(&from, &to);
        }
    }
}

fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().collect();
    let shot = args.iter().position(|a| a == "--screenshot").and_then(|i| args.get(i + 1)).map(PathBuf::from);
    // optional for checks: --view canvas|graph|reading|source
    let view = args.iter().position(|a| a == "--view").and_then(|i| args.get(i + 1)).cloned().unwrap_or_default();
    for a in args.iter().filter(|a| a.starts_with("notesvault:")) {
        sys::URLS.lock().unwrap().push(a.clone());
    }
    if shot.is_none() {
        sys::install_url_handler();
    }

    let size = if shot.is_some() { [1500.0, 943.0] } else { [1280.0, 820.0] };
    let mut viewport = egui::ViewportBuilder::default().with_inner_size(size).with_min_inner_size([700.0, 420.0]).with_title(APP_TITLE).with_drag_and_drop(true);
    // Inside the macOS app bundle the Dock shows the bundle's icon, which the system styles like
    // every other app (Liquid Glass). An empty icon keeps eframe from replacing it with a picture.
    // Elsewhere (cargo run, Windows, Linux) the window gets our icon instead of eframe's logo.
    // Windows icons fill their square, so the taskbar gets the picture without the Dock margin
    // (packaging/make_icon.py), the same one build.rs embeds in the executable.
    const WINDOW_ICON: &[u8] = if cfg!(target_os = "windows") { include_bytes!("../packaging/AppIcon-windows.png") } else { include_bytes!("../packaging/AppIcon-512.png") };
    let in_bundle = cfg!(target_os = "macos") && std::env::current_exe().is_ok_and(|p| p.to_string_lossy().contains(".app/Contents/MacOS/"));
    if in_bundle {
        viewport = viewport.with_icon(Arc::new(egui::IconData::default()));
    } else if let Ok(icon) = eframe::icon_data::from_png_bytes(WINDOW_ICON) {
        viewport = viewport.with_icon(Arc::new(icon));
    }
    #[cfg(target_os = "macos")]
    {
        // content under the title bar; the window buttons stay
        viewport = viewport.with_fullsize_content_view(true).with_titlebar_shown(false).with_title_shown(false);
    }
    let mut options = eframe::NativeOptions::default();
    let quiet = shot.is_some();
    #[cfg(target_os = "macos")]
    {
        // our own menu bar replaces winit's default one
        options.event_loop_builder = Some(Box::new(move |b| {
            use winit::platform::macos::EventLoopBuilderExtMacOS;
            b.with_default_menu(false);
            if quiet {
                b.with_activate_ignoring_other_apps(false);
            }
        }));
    }
    let _ = quiet;
    #[cfg(target_os = "windows")]
    {
        // wgpu picks Vulkan first, whose swapchain flickers under the Windows compositor on some
        // drivers (Intel graphics among them) whenever the window repaints continuously, such as
        // while the mouse moves. DirectX 12 is the native path. WGPU_BACKEND still overrides.
        use eframe::{egui_wgpu::WgpuSetup, wgpu::Backends};
        if let WgpuSetup::CreateNew(setup) = &mut options.wgpu_options.wgpu_setup {
            setup.instance_descriptor.backends = Backends::from_env().unwrap_or(Backends::DX12 | Backends::GL);
        }
    }
    if shot.is_some() {
        viewport = viewport.with_active(false);
        #[cfg(target_os = "windows")]
        {
            viewport = viewport.with_window_level(egui::WindowLevel::AlwaysOnBottom);
        }
        options.persist_window = false;
    }
    options.viewport = viewport;

    migrate_settings();
    // the sample vault of this run alone, gone again when the run is over
    let fixture = match shot.as_ref().map(|_| demo::fixture()).transpose() {
        Ok(fixture) => fixture,
        Err(e) => {
            eprintln!("--screenshot: no folder for the sample vault ({e})");
            std::process::exit(1);
        }
    };
    let made = fixture.clone();
    let ran = eframe::run_native(
        APP_ID,
        options,
        Box::new(move |cc| {
            egui_extras::install_image_loaders(&cc.egui_ctx);
            #[cfg(target_os = "macos")]
            if shot.is_none() {
                // the menu bar is built once, so the language must be known first
                i18n::set_lang(cc.storage.and_then(|s| s.get_string("lang")).and_then(|v| v.parse().ok()).unwrap_or(0));
            }
            let flag = |k: &str| shot.is_none() && cc.storage.and_then(|s| s.get_string(k)).is_some_and(|v| v == "true");
            // sidebars and ribbon start shown; the first frame's sync corrects everything
            let checks = |id: &str| matches!(id, "left" | "ribbon") || flag(id);
            #[cfg(target_os = "macos")]
            let menu_q = menu::install(cc.egui_ctx.clone(), &checks);
            // elsewhere the menu is drawn inside the window (`menu::egui_menu`)
            #[cfg(not(target_os = "macos"))]
            let menu_q = {
                let _ = &checks;
                menu::Queue::default()
            };
            install_fonts(&cc.egui_ctx);
            sys::set_wake(cc.egui_ctx.clone());
            if shot.is_none() {
                // again, in case the app framework replaced the handler while starting up
                sys::install_url_handler();
            }
            let get = |k: &str| cc.storage.and_then(|s| s.get_string(k));
            let mut app = App::new();
            app.menu_q = menu_q;
            app.shot = shot.clone().map(|p| (p, 0));
            if shot.is_none() {
                app.dark = get("dark").is_none_or(|v| v == "true");
                app.font_size = get("font").and_then(|v| v.parse().ok()).unwrap_or(16.0);
                app.readable = get("readable").is_none_or(|v| v == "true");
                app.default_mode = if get("source").is_some_and(|v| v == "true") { Mode::Source } else { Mode::Live };
                app.default_reading = get("reading").is_some_and(|v| v == "true");
                app.template_folder = get("templates").unwrap_or_else(|| "Templates".into());
                app.attach_folder = get("attach").unwrap_or_default();
                app.hotkeys = extras::hotkeys_from_text(&get("hotkeys").unwrap_or_default());
                app.unique_folder = get("unique").unwrap_or_default();
                app.snap_minutes = get("snap_minutes").and_then(|v| v.parse().ok()).unwrap_or(5);
                app.snap_days = get("snap_days").and_then(|v| v.parse().ok()).unwrap_or(7);
                app.workspaces = get("workspaces").and_then(|v| serde_json::from_str(&v).ok()).unwrap_or_default();
                app.web_links = get("web_links").is_some_and(|v| v == "true");
                app.doc_backlinks = get("doc_backlinks").is_some_and(|v| v == "true");
                app.smart_quotes = get("smart_quotes").is_some_and(|v| v == "true");
                app.smart_dashes = get("smart_dashes").is_some_and(|v| v == "true");
                app.text_replace = get("text_replace").is_some_and(|v| v == "true");
                app.ribbon = get("ribbon").is_none_or(|v| v == "true");
                let paths = |k: &str| -> Vec<PathBuf> { get(k).unwrap_or_default().lines().filter_map(text_path).collect() };
                app.recent = paths("recent").into_iter().filter(|p| p.exists()).collect();
                app.update_recent_menu();
                app.theme = get("theme").and_then(|v| v.parse().ok()).unwrap_or(0).min(md::THEMES.len() - 1);
                app.accent = get("accent").and_then(|v| Color32::from_hex(&v).ok());
                md::set_theme(app.theme, app.accent);
                app.bookmarks = bookmarks_from(&get("bookmarks").unwrap_or_default());
                app.vaults = paths("vaults").into_iter().filter(|v| v.is_dir()).collect();
                let last = get("vault").and_then(|v| text_path(&v)).filter(|v| v.is_dir());
                if let Some(v) = &last {
                    if !app.vaults.contains(v) {
                        app.vaults.push(v.clone());
                    }
                }
                for v in &app.vaults {
                    // (an earlier version kept them under the text of the path, whatever the path)
                    if let Some(s) = get(&format!("session:{}", path_text(v))).or_else(|| get(&format!("session:{}", v.to_string_lossy()))) {
                        app.sessions.insert(v.clone(), s);
                    }
                }
                if let Some(v) = last {
                    app.switch_vault(v);
                }
            } else {
                app.shot_scene(fixture.clone().expect("made before the window"), &view, &cc.egui_ctx);
            }
            apply_theme(&cc.egui_ctx, app.dark);
            Ok(Box::new(app))
        }),
    );
    if let Some(d) = made {
        let _ = fs::remove_dir_all(d);
    }
    ran
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn session_roundtrip() {
        let dir = std::env::temp_dir().join("notizen-session-test");
        let _ = fs::create_dir_all(dir.join("sub"));
        for f in ["a.md", "sub/b.md"] {
            fs::write(dir.join(f), "x").unwrap();
        }
        let mut app = App::new();
        app.open_vault(dir.clone());
        app.open(PathBuf::from("sub/b.md"), true);
        app.tabs[app.active].mode = Mode::Reading;
        app.show_tab(Tab::Graph, true, true);
        app.active = 1;
        let s = app.session();
        let mut fresh = App::new();
        fresh.open_vault(dir);
        fresh.restore_session(&(s + "\nlive\tgone.md"));
        assert_eq!(fresh.tabs.len(), 3);
        assert!(fresh.tab() == Tab::Note(PathBuf::from("sub/b.md")) && fresh.mode() == Mode::Reading);
        // tabs before the active one are gone: it is still the active one
        fresh.restore_session("2\nlive\tgone.md\nlive\ta.md\nreading\tsub/b.md\nlive\t\u{1}graph");
        assert_eq!(fresh.tabs.len(), 3);
        assert!(fresh.tab() == Tab::Note(PathBuf::from("sub/b.md")) && fresh.mode() == Mode::Reading);
        // the active one itself is gone: the nearest one before it
        fresh.restore_session("1\nlive\ta.md\nlive\tgone.md\nreading\tsub/b.md");
        assert!(fresh.tab() == Tab::Note(PathBuf::from("a.md")));
        // an index past the end, as an older session may hold: the last tab
        fresh.restore_session("9\nlive\ta.md\nreading\tsub/b.md");
        assert!(fresh.tab() == Tab::Note(PathBuf::from("sub/b.md")));
    }

    /// Live Preview: dragging over a rendered block selects in its editor, Backspace deletes that.
    #[test]
    fn drag_selects_and_deletes() {
        let first = drag_delete("hello world\n\nsecond", egui::pos2(75.0, 12.0));
        assert!(first.len() < "hello world\n\nsecond".len() - 1 && first.ends_with("\n\nsecond"), "{first:?}");
        // from the middle of one paragraph into the middle of a later one
        let text = "hello world\n\n- one\n- two\n\nlast paragraph here";
        let ys: Vec<String> = (2..12).map(|k| drag_delete(text, egui::pos2(75.0, k as f32 * 12.0))).collect();
        assert!(ys.iter().any(|t| !t.contains('\n') && t.starts_with("hel") && t.ends_with("here") && t.len() < 30), "{ys:?}");
    }
    /// Shift+Up grows the editor over the block above, Select All takes the whole note.
    #[test]
    fn keys_select_across_blocks() {
        let dir = std::env::temp_dir().join("notizen-keysel-test");
        let _ = fs::create_dir_all(&dir);
        fs::write(dir.join("a.md"), "first\n\nsecond").unwrap();
        let mut app = App::new();
        app.open_vault(dir.clone());
        let rel = PathBuf::from("a.md");
        app.open(rel.clone(), false);
        let ctx = egui::Context::default();
        let p = pal(true);
        app.apply(Act::StartEdit(rel.clone(), 2, 1), &ctx);
        let key = |key, modifiers| egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers };
        for frame in 0..10 {
            let mut input = egui::RawInput { focused: true, ..Default::default() };
            match frame {
                3 => {
                    input.events.push(key(Key::ArrowUp, Modifiers::SHIFT));
                }
                5 => assert_eq!(app.live_edit, Some((rel.clone(), 0, 3))),
                6 => {
                    input.events.push(key(Key::A, Modifiers::COMMAND));
                }
                8 => input.events.push(key(Key::Backspace, Modifiers::NONE)),
                _ => {}
            }
            let mut acts = vec![];
            let mut out = ctx.run_ui(input, |ui| {
                let resolve = |_: &str| None;
                let rx = Rx::new(&p, 14.0, &dir, &resolve);
                app.live_preview(ui, &rel, &rx, &mut acts, &mut vec![], None);
            });
            out.textures_delta.clear();
            for a in acts {
                app.apply(a, &ctx);
            }
        }
        assert_eq!(app.note(&rel).unwrap().text, "");
    }
    /// Cursor keys walk out of the editor into the lines above and below it.
    #[test]
    fn arrows_move_between_blocks() {
        let dir = std::env::temp_dir().join("notizen-arrows-test");
        let _ = fs::create_dir_all(&dir);
        fs::write(dir.join("a.md"), "first\n\nsecond\nline\n\nthird").unwrap();
        let mut app = App::new();
        app.open_vault(dir.clone());
        let rel = PathBuf::from("a.md");
        app.open(rel.clone(), false);
        let ctx = egui::Context::default();
        let p = pal(true);
        app.apply(Act::StartEdit(rel.clone(), 2, 2), &ctx);
        let key = |key, modifiers| egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers };
        let at = |app: &App| app.live_edit.as_ref().map(|(_, s, c)| (*s, *c));
        for frame in 0..52 {
            let mut input = egui::RawInput { focused: true, ..Default::default() };
            match frame {
                // the cursor starts at the end of "second\nline": down leaves into the blank line, then "third"
                3 => input.events.push(key(Key::ArrowDown, Modifiers::NONE)),
                6 => assert_eq!(at(&app), Some((4, 1))),
                7 => input.events.push(key(Key::ArrowDown, Modifiers::NONE)),
                10 => assert_eq!(at(&app), Some((5, 1))),
                // the last line: nowhere to go
                11 => input.events.push(key(Key::ArrowDown, Modifiers::NONE)),
                14 => assert_eq!(at(&app), Some((5, 1))),
                // back up, line by line: the blank line, "line", "second", the blank line
                15 | 18 | 21 | 24 => input.events.push(key(Key::ArrowUp, Modifiers::NONE)),
                17 => assert_eq!(at(&app), Some((4, 1))),
                20 => assert_eq!(at(&app), Some((3, 1))),
                23 => assert_eq!(at(&app), Some((2, 1))),
                27 => assert_eq!(at(&app), Some((1, 1))),
                // left at the start of a line goes to the end of the one before; typing lands there
                28 => input.events.push(key(Key::ArrowLeft, Modifiers::NONE)),
                31 => assert_eq!(at(&app), Some((0, 1))),
                32 => input.events.push(egui::Event::Text("!".into())),
                // end of the note
                34 => input.events.push(key(Key::ArrowDown, Modifiers::COMMAND)),
                37 => assert_eq!(at(&app), Some((5, 1))),
                38 => input.events.push(egui::Event::Text("?".into())),
                // Page Up from the last line: the page is taller than the note, so the first line
                40 => input.events.push(key(Key::PageUp, Modifiers::NONE)),
                44 => assert_eq!(at(&app), Some((0, 1))),
                // delete that line: it is gone from the note and the next one is open
                45 => input.events.push(key(Key::K, Modifiers::COMMAND | Modifiers::SHIFT)),
                48 => assert_eq!(at(&app), Some((0, 1))),
                49 => input.events.push(egui::Event::Text("+".into())),
                _ => {}
            }
            let mut acts = vec![];
            let mut out = ctx.run_ui(input, |ui| {
                let resolve = |_: &str| None;
                let rx = Rx::new(&p, 14.0, &dir, &resolve);
                app.live_preview(ui, &rel, &rx, &mut acts, &mut vec![], None);
            });
            out.textures_delta.clear();
            for a in acts {
                app.apply(a, &ctx);
            }
        }
        assert_eq!(app.note(&rel).unwrap().text, "+\nsecond\nline\n\nthird?");
    }
    #[cfg(test)]
    fn drag_delete(start: &str, to: egui::Pos2) -> String {
        let dir = std::env::temp_dir().join(format!("notizen-drag-test-{}-{}", start.len(), to.y));
        let _ = fs::create_dir_all(&dir);
        fs::write(dir.join("a.md"), start).unwrap();
        let mut app = App::new();
        app.open_vault(dir.clone());
        let rel = PathBuf::from("a.md");
        app.open(rel.clone(), false);
        let ctx = egui::Context::default();
        let p = pal(true);
        let from = egui::pos2(30.0, 12.0);
        for frame in 0..12 {
            let mut input = egui::RawInput { focused: true, ..Default::default() };
            let ev = &mut input.events;
            match frame {
                2 => {
                    ev.push(egui::Event::PointerMoved(from));
                    ev.push(egui::Event::PointerButton { pos: from, button: egui::PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
                }
                3..=7 => ev.push(egui::Event::PointerMoved(to)),
                8 => ev.push(egui::Event::PointerButton { pos: to, button: egui::PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE }),
                10 => ev.push(egui::Event::Key { key: Key::Backspace, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }),
                _ => {}
            }
            let mut acts = vec![];
            let mut out = ctx.run_ui(input, |ui| {
                let resolve = |_: &str| None;
                let rx = Rx::new(&p, 14.0, &dir, &resolve);
                app.live_preview(ui, &rel, &rx, &mut acts, &mut vec![], None);
            });
            out.textures_delta.clear();
            for a in acts {
                app.apply(a, &ctx);
            }
        }
        app.note(&rel).unwrap().text.clone()
    }

    #[test]
    fn helpers() {
        assert_eq!(thousands(2568), "2,568");
        assert_eq!(thousands(454), "454");
        assert_eq!(thousands(1234567), "1,234,567");
    }
}
