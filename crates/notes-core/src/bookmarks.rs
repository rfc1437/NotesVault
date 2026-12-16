//! Bookmarks: files of the vaults the user marked, each kept with its vault's path
//! (`Vault::key`), as the settings keep them.
use std::path::{Path, PathBuf};

/// The bookmarks of all vaults: the vault's path, and the file in it.
pub type Bookmarks = Vec<(PathBuf, PathBuf)>;

/// The file `rel` of the vault `vault` is marked.
pub fn marked(marks: &[(PathBuf, PathBuf)], vault: &Path, rel: &Path) -> bool {
    marks.iter().any(|m| m.0 == vault && m.1 == rel)
}

/// The marked files of the vault `vault`, in the order they were marked.
pub fn files(marks: &[(PathBuf, PathBuf)], vault: &Path) -> Vec<PathBuf> {
    marks
        .iter()
        .filter(|m| m.0 == vault)
        .map(|m| m.1.clone())
        .collect()
}

/// Mark the file `rel` of the vault `vault`, or take the mark away.
pub fn toggle(marks: &mut Bookmarks, vault: &Path, rel: &Path) {
    if marked(marks, vault, rel) {
        marks.retain(|m| !(m.0 == vault && m.1 == rel));
    } else {
        marks.push((vault.to_path_buf(), rel.to_path_buf()));
    }
}

/// Files of the vault `vault` moved (`remap`: old path -> new path): their marks follow.
/// Where two marks are of one file afterwards (a note was merged into a marked one), the
/// first stays and the others go.
pub fn moved(marks: &mut Bookmarks, vault: &Path, remap: &dyn Fn(&Path) -> Option<PathBuf>) {
    for m in marks.iter_mut().filter(|m| m.0 == vault) {
        if let Some(n) = remap(&m.1) {
            m.1 = n;
        }
    }
    let mut seen: Vec<(PathBuf, PathBuf)> = vec![];
    marks.retain(|m| {
        !seen.contains(m) && {
            seen.push(m.clone());
            true
        }
    });
}
