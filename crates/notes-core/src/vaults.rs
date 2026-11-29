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
            match (whole.or(chosen), same.len()) {
                (Some(dir), _) => Some(dir),
                (None, 0 | 1) => same.pop(),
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
