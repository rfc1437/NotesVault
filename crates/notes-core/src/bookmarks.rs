//! Bookmarks: files of the vaults the user marked, each kept with its vault's folder
//! (`Vault::key`), as the settings keep them.
use std::path::{Path, PathBuf};

/// The bookmarks of all vaults: the vault's folder, and the file in it.
pub type Bookmarks = Vec<(PathBuf, PathBuf)>;

/// The file `rel` of the vault `vault` is marked.
pub fn marked(marks: &[(PathBuf, PathBuf)], vault: &Path, rel: &Path) -> bool {
    marks.iter().any(|(bv, br)| bv == vault && br == rel)
}

/// Mark the file `rel` of the vault `vault`, or take the mark away.
pub fn toggle(marks: &mut Bookmarks, vault: &Path, rel: &Path) {
    if marked(marks, vault, rel) {
        marks.retain(|(bv, br)| !(bv == vault && br == rel));
    } else {
        marks.push((vault.to_path_buf(), rel.to_path_buf()));
    }
}

/// Files of the vault `vault` moved (`remap`: old path -> new path): their marks follow.
pub fn moved(marks: &mut Bookmarks, vault: &Path, remap: &dyn Fn(&Path) -> Option<PathBuf>) {
    for b in marks.iter_mut() {
        if b.0 == vault {
            if let Some(n) = remap(&b.1) {
                b.1 = n;
            }
        }
    }
}
