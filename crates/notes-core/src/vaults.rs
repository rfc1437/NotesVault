//! The vaults the app knows (the folders shown in the vault switcher), making a new one, and
//! `notesvault://` links: the link that opens a file from anywhere, and the vault and file a
//! link names. Opening a vault is `Vault::open_folder`; what a link then does in it is the
//! frontend's to carry out.
use crate::paths::{path_text, pct_decode, pct_encode, rel_str, rel_text, text_path, vault_name};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// The known vaults (and the open one, `open`) that go by `name`, as a link's `vault=` means it.
pub fn named(known: &[PathBuf], open: Option<&Path>, name: &str) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = vec![];
    for v in known.iter().map(PathBuf::as_path).chain(open) {
        if v.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(name)) && !found.iter().any(|f| f == v) {
            found.push(v.to_path_buf());
        }
    }
    found
}

/// `dir` is a known vault from now on, in the order of their names.
pub fn remember(known: &mut Vec<PathBuf>, dir: &Path) {
    if !known.iter().any(|v| v == dir) {
        known.push(dir.to_path_buf());
        known.sort_by_key(|v| vault_name(v).to_lowercase());
    }
}

/// The folder `dir` is, whatever it is spelled as: links followed and `..` taken as the
/// system takes them (the folder above where a link leads, not the one above the link).
/// `None` where that cannot be asked (it is gone, or a folder on the way may not be entered).
/// What two spellings of one vault have in common, and nothing else: `Vault/Sub/..`, a link
/// to the vault and the vault itself are one folder, with one history.
pub fn real(dir: &Path) -> Option<PathBuf> {
    let real = std::fs::canonicalize(dir).ok()?;
    // (Windows answers with a `\\?\` path: the plain one where that names the same folder)
    #[cfg(windows)]
    {
        let plain = real.to_str().and_then(|t| t.strip_prefix(r"\\?\")).filter(|t| t.as_bytes().get(1) == Some(&b':')).map(PathBuf::from);
        if let Some(plain) = plain.filter(|plain| std::fs::canonicalize(plain).is_ok_and(|again| again == real)) {
            return Some(plain);
        }
    }
    Some(real)
}

/// The path the vault in the folder `dir` is opened and kept under (its tabs, its
/// bookmarks, its recent files, its snapshots), whatever spelling it was asked for by: one
/// folder is one vault. `real`: the folder `dir` was found to be (`real`, asked once by the
/// caller: what it opens is that folder, wherever `dir` leads a moment later).
///
/// Where the folder is known (`known`: the list of vaults), the spelling it is known by,
/// so that all that was kept under it is found as it is; the folder's real path first
/// where that is known as well, then the first in the list. A folder new to the app keeps
/// the spelling it was named by (the path the user chose, also through a link), but not
/// one with a `..` in it: that names the folder by another one, which need not stay, and
/// goes by its real path.
///
/// A spelling is the name of the folder only while what is kept under it is that folder's
/// (`bound`): a link that leads to another folder by now names that folder no more than
/// any other path does, and what was kept under it stays the first folder's. The folder it
/// leads to now goes by another spelling of its own, or by its real path.
pub fn spelled<'a>(known: impl Iterator<Item = &'a PathBuf> + Clone, dir: &Path, real: &Path) -> PathBuf {
    let its = |k: &Path| bound(k).is_none_or(|folder| folder == real);
    if known.clone().any(|k| k == real) {
        return real.to_path_buf();
    }
    if let Some(k) = known.clone().find(|k| self::real(k).as_deref() == Some(real) && its(k)) {
        return k.clone();
    }
    if dir.components().any(|c| c == std::path::Component::ParentDir) || !its(dir) { real.to_path_buf() } else { dir.to_path_buf() }
}

/// The name of what is kept, in the app's data folder, of the vault kept under the path
/// `key`: the folder of its snapshots (`Vault::recovery_dir`) and the record of whose they
/// are (`bound`). The same for every way of writing one path, and nothing else.
///
/// A hash of our own (FNV-1a over the parts of the path), so that the name is the same
/// whatever compiler built the app: the standard library promises that of none of its own.
pub fn kept_name(key: &Path) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for part in key.components() {
        for b in part.as_os_str().as_encoded_bytes().iter().chain(&[0xff]) {
            h = (h ^ u64::from(*b)).wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    format!("{h:016x}")
}

/// The name `kept_name` gave up to version 0.4.1 (the hash of the standard library, which
/// may change with a compiler): what stands under it is taken over (`kept_at`).
fn former_name(key: &Path) -> String {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    key.hash(&mut h);
    format!("{:016x}", h.finish())
}

/// Where what is kept of the path `key` stands in the data folder: `kept_name` with
/// `ending`. What an earlier version kept under its own name (`former_name`) gets the new
/// name first, where nothing stands under that yet; where it cannot be moved it is used
/// where it is.
fn kept_at(key: &Path, ending: &str) -> Option<PathBuf> {
    let dir = kept_dir()?;
    let at = dir.join(format!("{}{ending}", kept_name(key)));
    let former = dir.join(format!("{}{ending}", former_name(key)));
    if std::fs::symlink_metadata(&at).is_err() && std::fs::symlink_metadata(&former).is_ok() && std::fs::rename(&former, &at).is_err() {
        return Some(former);
    }
    Some(at)
}

/// Where the snapshots of the vaults and the records of `bound` are kept.
fn kept_dir() -> Option<PathBuf> {
    Some(crate::settings::data_dir()?.join("recovery"))
}

/// The folder of the snapshots of a vault kept under the path `key`.
pub fn kept_of(key: &Path) -> Option<PathBuf> {
    kept_at(key, "")
}

/// The ending of the record that says whose a path's kept data is (`bound`).
const BOUND: &str = "vault";

/// A path as a record of `bound` holds it: exactly, byte for byte where the system has
/// bytes for names. None for a name such a record cannot hold.
fn exact_bytes(p: &Path) -> Option<Vec<u8>> {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt as _;
        Some(p.as_os_str().as_bytes().to_vec())
    }
    #[cfg(not(unix))]
    {
        p.to_str().map(|t| t.as_bytes().to_vec())
    }
}

/// What the record at `at` says: the path that data is kept under, and the folder it is
/// the data of. Only of a file of its own, never waited for (`fs::open_regular`), and none
/// longer than two paths are. None where it says nothing that can be read.
fn read_bound(at: &Path) -> Option<(PathBuf, PathBuf)> {
    use std::io::Read as _;
    const MOST: u64 = 1 << 17;
    let file = crate::fs::open_regular(at, std::fs::OpenOptions::new().read(true), false).ok()?;
    let mut said = vec![];
    file.take(MOST + 1).read_to_end(&mut said).ok()?;
    let cut = said.iter().position(|b| *b == 0).filter(|_| said.len() as u64 <= MOST)?;
    use crate::paths::bytes_path;
    let (folder, key) = (bytes_path(&said[..cut])?, bytes_path(&said[cut + 1..])?);
    (folder.is_absolute() && !key.as_os_str().is_empty()).then_some((key, folder))
}

/// Whose the data kept under the path `key` is (the snapshots in the folder named after it,
/// the tabs the settings hold under it), where that was written down (`bind`): the folder
/// itself, with every link followed, as it was found when a vault was opened under that
/// path. `None` where nothing is written down: then it is the folder the path leads to.
///
/// A path names a folder only for as long as it leads there. A link can be pointed at
/// another folder, and a path can be moved away and a link left in its place: what was
/// kept under the path before is not the new folder's history, and is not shown, restored
/// from or written to as such. A record that cannot be read, or that says another path,
/// leaves that open: the data is no folder's then (an empty path), and stays as it is.
pub fn bound(key: &Path) -> Option<PathBuf> {
    let at = kept_at(key, &format!(".{BOUND}"))?;
    // (nothing stands there, or nothing can be asked there: no record)
    std::fs::symlink_metadata(&at).ok()?;
    Some(read_bound(&at).filter(|(said, _)| said == key).map(|(_, folder)| folder).unwrap_or_default())
}

/// Write down that what is kept under the path `key` is the folder `folder`'s (`bound`),
/// where nothing is written down of it yet: a record is never replaced, the first one
/// stands (also where two programs meet: `fs::write_new`). Whose it is after this; `None`
/// where it could not be written down (the data folder takes no file), which changes
/// nothing: the path is asked again the next time.
pub fn bind(key: &Path, folder: &Path) -> Option<PathBuf> {
    if bound(key).is_none()
        && let (Some(dir), Some(f), Some(k)) = (kept_dir(), exact_bytes(folder), exact_bytes(key))
        && folder.is_absolute()
        && std::fs::create_dir_all(&dir).is_ok()
        && let Some(at) = kept_at(key, &format!(".{BOUND}"))
    {
        let _ = crate::fs::write_new(&at, &[&f[..], &[0], &k[..]].concat());
    }
    bound(key)
}

/// Every path that is written down as one the folder `folder`'s data is kept under
/// (`bound`), in the order of the paths: found without anything else naming them, so what
/// was once found to be a vault's stays found, however the vault is opened afterwards.
pub fn bound_to(folder: &Path) -> Vec<PathBuf> {
    let mut keys: Vec<PathBuf> = kept_dir()
        .and_then(|dir| std::fs::read_dir(dir).ok())
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == BOUND))
        .filter_map(|e| read_bound(&e.path()).filter(|(key, of)| of == folder && [kept_name(key), former_name(key)].iter().any(|name| e.file_name().to_str() == Some(&format!("{name}.{BOUND}")))))
        .map(|(key, _)| key)
        .collect();
    keys.sort();
    keys
}

/// The last part of the path a vault is kept under where the path itself is taken: what was
/// kept under it before is another folder's (`Vault::foreign`: a link stood there, and a
/// folder of its own stands there now). No file has this name, so no path of a vault or of
/// a file in one is mistaken for such a key.
const OWN: &str = "\0";

/// What a link carries (`own=1`) where the vault it names is the folder that stands at
/// the named path itself (`own_key`), not the one that path was the vault of before.
pub const OWN_PARAM: &str = "own";

/// The path the vault in the folder `path` is kept under where what is kept under `path`
/// is another folder's (`Vault::key`): its tabs, its recent files, its bookmarks, its
/// snapshots, apart from that folder's, which stay where they are.
pub fn own_key(path: &Path) -> PathBuf {
    path.join(OWN)
}

/// The path `own_key` was made of; `None` for any other path.
pub fn own_of(key: &Path) -> Option<&Path> {
    key.file_name().filter(|n| *n == OWN).and_then(|_| key.parent())
}

/// The file of a vault as the recent files have it (the path its vault is kept under, then
/// the file in it), taken apart for the vault kept under `path` or under `own_key(path)`:
/// the path its vault is kept under, and the file in it. `None` for a file of neither.
pub fn kept_file(path: &Path, file: &Path) -> Option<(PathBuf, PathBuf)> {
    let rel = file.strip_prefix(path).ok()?;
    Some(match rel.strip_prefix(OWN) {
        Ok(own) => (own_key(path), own.to_path_buf()),
        Err(_) => (path.to_path_buf(), rel.to_path_buf()),
    })
}

/// Make the folder of a new vault named `name` in `parent`: signs that would make the name
/// a path become dashes. Where it is; `None` for a blank name, or where it cannot be made.
pub fn make(parent: &Path, name: &str) -> Option<PathBuf> {
    let name = name.trim().replace(['/', '\\', ':'], "-");
    if name.is_empty() {
        return None;
    }
    let dir = parent.join(name);
    std::fs::create_dir_all(&dir).is_ok().then_some(dir)
}

/// Link that opens the file `rel` of the vault `root` from anywhere. The vault goes by its
/// name; where several known vaults (`known`) have that name, or the name is no text, by its
/// whole path as it is on disk (`path_text`), so the link means this one.
///
/// The file is named twice. `exact=` is its path in the vault as it is on disk
/// (`rel_text`): this version opens that file and no other, also once the file is gone
/// and another note answers to its name. `file=` is what links always carried, the path
/// as a wiki link has it: a version that knows no `exact=` follows that, as does this
/// one for a link without `exact=`.
pub fn uri_for(root: Option<&Path>, known: &[PathBuf], rel: &Path) -> String {
    let name = root.and_then(|v| v.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let vault = match root {
        Some(v) if named(known, root, &name).len() > 1 || v.file_name().is_some_and(|n| n.to_str().is_none()) => path_text(v),
        _ => name,
    };
    let file = if rel.extension().is_some_and(|e| e == "md") { rel_str(&rel.with_extension("")) } else { rel_str(rel) };
    format!("notesvault://open?vault={}&file={}&exact={}", pct_encode(&vault), pct_encode(&file), pct_encode(&rel_text(rel)))
}

/// A `notesvault://open|new|search|daily?vault=…&file=…&path=…&name=…&content=…&query=…`
/// link, read: what it asks for (lower case), and its parameters (names in lower case,
/// values decoded).
pub struct Link {
    pub action: String,
    pub params: HashMap<String, String>,
}

impl Link {
    /// The link `uri`; `None` for one of another kind.
    pub fn parse(uri: &str) -> Option<Link> {
        let rest = uri.strip_prefix("notesvault://").or_else(|| uri.strip_prefix("notesvault:"))?;
        let (action, query) = rest.split_once('?').unwrap_or((rest, ""));
        let action = action.trim_matches('/').to_lowercase();
        let params = query.split('&').filter_map(|kv| kv.split_once('=')).map(|(k, v)| (k.to_lowercase(), pct_decode(v))).collect();
        Some(Link { action, params })
    }

    /// The vault the link means, and the file in it it names (`file=`, or what is left of
    /// `path=` inside the vault). `known`: the known vaults, `open`: the open one, `chosen`:
    /// the vault the user picked for a link whose name several vaults have.
    pub fn vault(&self, known: &[PathBuf], open: Option<&Path>, chosen: Option<PathBuf>) -> (LinkVault, Option<String>) {
        self.vault_kept(known, open, chosen, &|key| own_of(key).unwrap_or(key).to_path_buf())
    }

    /// `vault`, where a vault named by `vault=` is the folder `kept` says the path it is
    /// known by is the vault of (`Core::folder_kept`): the link names the vault as the app
    /// keeps it, and that path may be a link that leads to another folder by now. With
    /// `own=1` (`OWN_PARAM`) it is the vault kept under `own_key` of that path: the folder
    /// that stands there itself, where a link stood before. A file named by its whole path
    /// (`path=`) is the file at that path, as it is.
    pub fn vault_kept(&self, known: &[PathBuf], open: Option<&Path>, chosen: Option<PathBuf>, kept: &dyn Fn(&Path) -> PathBuf) -> (LinkVault, Option<String>) {
        let mut file = self.params.get("file").cloned();
        // A link that names a vault means that vault and no other: when it is not known or not
        // there, nothing is done in the open one.
        let named_as = self.params.get("path").or(self.params.get("vault"));
        let all = || known.iter().map(PathBuf::as_path).chain(open);
        let dir = if let Some(path) = self.params.get("path").map(PathBuf::from) {
            // an absolute path picks the vault that contains it (the innermost, where one known
            // vault lies in another), or the folder it is in
            let inner = all().filter(|v| path.starts_with(v)).max_by_key(|v| v.components().count()).map(Path::to_path_buf);
            let dir = path.is_absolute().then(|| inner.or_else(|| path.parent().map(Path::to_path_buf))).flatten();
            file = dir.as_ref().and_then(|d| path.strip_prefix(d).ok()).map(rel_str);
            dir
        } else if let Some(name) = self.params.get("vault") {
            // by its whole path (as `uri_for` writes it where names are shared), else by its name
            // (as `path_text` has it; an earlier version wrote the text of the path)
            let whole = all().find(|v| text_path(name).as_deref() == Some(*v) || v.to_string_lossy() == *name).map(Path::to_path_buf);
            let mut same = named(known, open, name);
            // (`own=1`: the folder that stands at that path itself, `own_key`)
            let own = self.params.get(OWN_PARAM).is_some_and(|v| v == "1");
            let kept = |dir: &Path| if own { kept(&own_key(dir)) } else { kept(dir) };
            match (whole.or(chosen), same.len()) {
                (Some(dir), _) => Some(kept(&dir)),
                (None, 0 | 1) => same.pop().map(|dir| kept(&dir)),
                // An older link, or one written by hand: which vault it means is asked first,
                // and nothing is opened, made or left before the answer.
                (None, _) => return (LinkVault::Ask(same), file),
            }
        } else {
            None
        };
        let Some(named_as) = named_as else { return (LinkVault::Open, file) };
        match dir.filter(|d| d.is_dir()) {
            Some(dir) => (LinkVault::Dir(dir), file),
            None => (LinkVault::Missing(named_as.clone()), file),
        }
    }
}

/// The vault a link means (`Link::vault`).
#[derive(Debug, PartialEq)]
pub enum LinkVault {
    /// It names none: the open one.
    Open,
    /// This folder.
    Dir(PathBuf),
    /// The vault it names (as given) is not known or not there: nothing is done.
    Missing(String),
    /// Several known vaults have the name it gives: the user picks one first.
    Ask(Vec<PathBuf>),
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The name of what is kept of a path does not depend on the compiler, and what version
    /// 0.4.1 kept under its own name is found again: the snapshots and the record of whose
    /// they are take the new name the first time they are asked for.
    #[test]
    fn what_an_earlier_version_kept_takes_the_new_name() {
        let root = crate::test_hooks::temp_dir().join(format!("nv-core-kept-name-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        crate::test_hooks::DATA_DIR.set(Some(root.join("data")));
        let key = root.join("Vault");
        assert_eq!(kept_name(Path::new("a").join("b").as_path()), "d2b371819297f98a");
        let dir = kept_dir().unwrap();
        let former = dir.join(former_name(&key));
        std::fs::create_dir_all(&former).unwrap();
        std::fs::write(former.join("snapshot"), "kept").unwrap();
        std::fs::write(dir.join(format!("{}.{BOUND}", former_name(&key))), [&exact_bytes(&key).unwrap()[..], &[0], &exact_bytes(&key).unwrap()[..]].concat()).unwrap();
        assert_eq!(bound_to(&key), std::slice::from_ref(&key));
        let now = kept_of(&key).unwrap();
        assert_eq!((now.file_name().unwrap().to_str(), std::fs::read_to_string(now.join("snapshot")).ok().as_deref()), (Some(kept_name(&key).as_str()), Some("kept")));
        assert!(!former.exists());
        assert_eq!((bound(&key), bound_to(&key)), (Some(key.clone()), vec![key.clone()]));
        // (what stands under the new name already is never replaced by the former one)
        std::fs::create_dir_all(&former).unwrap();
        assert_eq!(kept_of(&key), Some(now));
        assert!(former.exists());
        crate::test_hooks::DATA_DIR.set(None);
        let _ = std::fs::remove_dir_all(&root);
    }
}
