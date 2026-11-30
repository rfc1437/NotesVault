//! Bookmarks: files of the vaults the user marked, each kept with its vault's folder
//! (`Vault::key`), as the settings keep them.
//!
//! One vault can have marks under more than one path: those an earlier run kept under
//! another path of its folder (a link it was opened through, `Core::mark_keys`). They are
//! all the vault's: shown once each, taken away together, and moved together (`*_in`).
use std::path::{Path, PathBuf};

/// The bookmarks of all vaults: the vault's folder, and the file in it.
pub type Bookmarks = Vec<(PathBuf, PathBuf)>;

/// The file `rel` of the vault `vault` is marked.
pub fn marked(marks: &[(PathBuf, PathBuf)], vault: &Path, rel: &Path) -> bool {
    marked_in(marks, &[vault], rel)
}

/// Mark the file `rel` of the vault `vault`, or take the mark away.
pub fn toggle(marks: &mut Bookmarks, vault: &Path, rel: &Path) {
    toggle_in(marks, &[vault], rel)
}

/// Files of the vault `vault` moved (`remap`: old path -> new path): their marks follow.
pub fn moved(marks: &mut Bookmarks, vault: &Path, remap: &dyn Fn(&Path) -> Option<PathBuf>) {
    moved_in(marks, &[vault], remap)
}

/// The mark `m` is one of the vault whose marks are kept under `keys`.
fn its<K: AsRef<Path>>(keys: &[K], m: &(PathBuf, PathBuf)) -> bool {
    keys.iter().any(|k| k.as_ref() == m.0)
}

/// The file `rel` of the vault whose marks are kept under `keys` is marked.
pub fn marked_in<K: AsRef<Path>>(marks: &[(PathBuf, PathBuf)], keys: &[K], rel: &Path) -> bool {
    marks.iter().any(|m| its(keys, m) && m.1 == rel)
}

/// The marked files of the vault whose marks are kept under `keys`, in the order they
/// were marked: each once, under however many of the paths it is marked.
pub fn files_in<K: AsRef<Path>>(marks: &[(PathBuf, PathBuf)], keys: &[K]) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = vec![];
    for m in marks.iter().filter(|m| its(keys, m)) {
        if !files.contains(&m.1) {
            files.push(m.1.clone());
        }
    }
    files
}

/// Mark the file `rel` of the vault whose marks are kept under `keys` (under the first of
/// them: the vault's own), or take its mark away: under every one of the paths, so that
/// none of them shows it again.
pub fn toggle_in<K: AsRef<Path>>(marks: &mut Bookmarks, keys: &[K], rel: &Path) {
    if marked_in(marks, keys, rel) {
        marks.retain(|m| !(its(keys, m) && m.1 == rel));
    } else if let Some(own) = keys.first() {
        marks.push((own.as_ref().to_path_buf(), rel.to_path_buf()));
    }
}

/// Files of the vault whose marks are kept under `keys` moved (`remap`: old path -> new
/// path): their marks follow, under whichever of the paths they are. Where two marks are
/// of one file afterwards (it was marked under two of the paths, or a note was merged into
/// a marked one), the first stays and the others go.
pub fn moved_in<K: AsRef<Path>>(marks: &mut Bookmarks, keys: &[K], remap: &dyn Fn(&Path) -> Option<PathBuf>) {
    let mut changed = false;
    for m in marks.iter_mut().filter(|m| its(keys, m)) {
        if let Some(n) = remap(&m.1) {
            m.1 = n;
            changed = true;
        }
    }
    if changed {
        let mut seen: Vec<PathBuf> = vec![];
        marks.retain(|m| {
            if !its(keys, m) {
                return true;
            }
            let first = !seen.contains(&m.1);
            if first {
                seen.push(m.1.clone());
            }
            first
        });
    }
}
