//! What is in the vault's trash (`.trash`, which the scan of the vault leaves out): listing it,
//! putting an item back where it came from, removing one or all of them for good. Where an
//! item came from is recorded when it is trashed (`Vault::trash_into`), in the app's folder
//! for this vault (`Vault::recovery_dir`, beside the snapshots): never in the vault, where
//! Obsidian would show it. An item trashed by another program, or before this was recorded,
//! has no record: it goes back to the vault's top folder.
use super::files::failed;
use super::write::numbered;
use super::*;
use crate::fs::move_new;
use crate::i18n::tr;
use crate::paths::{inside, rel_text, text_path};
use std::collections::BTreeMap;

/// The trash folder of a vault, inside it.
pub const TRASH: &str = ".trash";

/// The record of where the items of the trash came from, in `Vault::recovery_dir`.
const ORIGINS: &str = "trash.json";

/// An item of the trash: a file, or a folder with all inside it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Trashed {
    /// its name in the trash
    pub name: String,
    /// a folder (a link is no folder, wherever it leads)
    pub dir: bool,
    /// of a folder: the files in it, by their paths inside it (links are not followed)
    pub files: Vec<PathBuf>,
    /// bytes, of a folder all its files together
    pub size: u64,
    /// where it was in the vault when it was trashed, where that was recorded
    pub origin: Option<PathBuf>,
}

impl Trashed {
    /// Where a restore puts it, unless that is taken: its place as recorded, else the top
    /// folder under its name in the trash.
    pub fn back_to(&self) -> PathBuf {
        self.origin
            .clone()
            .unwrap_or_else(|| PathBuf::from(&self.name))
    }
}

/// The files below `dir` (paths inside it, in order) and their bytes; no link is followed.
fn walk(dir: &Path, below: &Path, files: &mut Vec<PathBuf>) -> u64 {
    let mut size = 0;
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    let mut entries: Vec<_> = entries.flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let rel = below.join(e.file_name());
        match e.file_type() {
            Ok(t) if t.is_dir() => size += walk(&e.path(), &rel, files),
            _ => {
                size += e.metadata().map_or(0, |m| m.len());
                files.push(rel);
            }
        }
    }
    size
}

impl Vault {
    /// The trash folder, where it is a folder of its own in the vault: not a link that leads
    /// elsewhere, where nothing is listed, restored or removed.
    fn bin(&self) -> Option<PathBuf> {
        let bin = self.dir()?.join(TRASH);
        #[cfg(any(test, feature = "test-hooks"))]
        crate::test_hooks::bump(&crate::test_hooks::FILE_STATS);
        fs::symlink_metadata(&bin)
            .is_ok_and(|m| m.is_dir())
            .then_some(bin)
    }

    /// The item `name` of the trash: its path, where the name is one of the trash's own (no
    /// folder in it, no way up, no hidden name) and something stands there.
    fn trashed_at(&self, name: &str) -> Result<PathBuf, String> {
        let one = Path::new(name);
        let plain = !name.starts_with('.')
            && one.components().count() == 1
            && one.file_name().is_some_and(|n| n == name);
        let at = self.bin().filter(|_| plain).map(|bin| bin.join(name));
        match at {
            Some(at) if fs::symlink_metadata(&at).is_ok() => Ok(at),
            _ => Err(tr("it is no longer in the trash").to_string()),
        }
    }

    /// Where the items of the trash came from, by their names there (`ORIGINS`).
    fn origins(&self) -> BTreeMap<String, PathBuf> {
        let Some(file) = self.recovery_dir().map(|d| d.join(ORIGINS)) else {
            return BTreeMap::new();
        };
        #[cfg(any(test, feature = "test-hooks"))]
        crate::test_hooks::bump(&crate::test_hooks::FILE_READS);
        let read: BTreeMap<String, String> = fs::read(file)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        read.into_iter()
            .filter_map(|(k, v)| Some((k, text_path(&v).filter(|p| inside(p))?)))
            .collect()
    }

    /// Keep `origins` as the record (`origins`).
    fn keep_origins(&self, origins: &BTreeMap<String, PathBuf>) {
        let Some(dir) = self.recovery_dir() else {
            return;
        };
        let text: BTreeMap<&String, String> =
            origins.iter().map(|(k, v)| (k, rel_text(v))).collect();
        // ponytail: a record that cannot be written only loses where the item came from
        let _ = fs::create_dir_all(&dir).and_then(|()| {
            crate::fs::write_replacing(
                &dir.join(ORIGINS),
                &serde_json::to_vec_pretty(&text).unwrap_or_default(),
            )
        });
    }

    /// The item now named `name` in the trash came from `origin` (`trash_into`).
    pub(super) fn record_trashed(&self, name: &str, origin: &Path) {
        let mut origins = self.origins();
        origins.insert(name.to_string(), origin.to_path_buf());
        self.keep_origins(&origins);
    }

    /// The record no longer names `name`.
    fn forget_trashed(&self, name: &str) {
        let mut origins = self.origins();
        if origins.remove(name).is_some() {
            self.keep_origins(&origins);
        }
    }

    /// The file of the vault a link written in a note of the trash opens: only one that is
    /// there. Such a link makes no note, and one to a section of its own note (`[[#Heading]]`)
    /// or into the trash leads nowhere.
    pub fn trash_link(&self, link: &str) -> Option<PathBuf> {
        let file = link.split('#').next().unwrap_or("");
        (!file.trim().is_empty())
            .then(|| self.resolve(file))
            .flatten()
    }

    /// What is in the trash, by name (hidden names left out). A record of an item that is no
    /// longer there is dropped.
    pub fn trash_items(&self) -> Vec<Trashed> {
        let Some(bin) = self.bin() else {
            return vec![];
        };
        let mut origins = self.origins();
        #[cfg(any(test, feature = "test-hooks"))]
        crate::test_hooks::bump(&crate::test_hooks::FILE_STATS);
        let mut items: Vec<Trashed> = fs::read_dir(&bin)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| {
                let name = e.file_name().into_string().ok()?;
                if name.starts_with('.') {
                    return None;
                }
                let dir = e.file_type().is_ok_and(|t| t.is_dir());
                let mut files = vec![];
                let size = if dir {
                    walk(&e.path(), Path::new(""), &mut files)
                } else {
                    e.metadata().map_or(0, |m| m.len())
                };
                Some(Trashed {
                    origin: origins.get(&name).cloned(),
                    name,
                    dir,
                    files,
                    size,
                })
            })
            .collect();
        items.sort_by(|a, b| {
            (a.name.to_lowercase(), &a.name).cmp(&(b.name.to_lowercase(), &b.name))
        });
        let before = origins.len();
        origins.retain(|k, _| items.iter().any(|i| i.name == *k));
        if origins.len() != before {
            self.keep_origins(&origins);
        }
        items
    }

    /// Put the item `name` of the trash back into the vault (`Trashed::back_to`): into the
    /// folder it came from, made again where it is gone, under its own name, or the next
    /// free one ("Note 1.md"); nothing is replaced. Where it went; `None` where it stays in
    /// the trash (the user is told why). Links are not rewritten: the rescan finds it again.
    pub fn restore_trashed(
        &mut self,
        name: &str,
        docs: &mut dyn Docs,
    ) -> (Option<PathBuf>, Vec<Effect>) {
        let mut fx = vec![];
        let shown = Path::new(name);
        let msg = "“{}” could not be restored.";
        let (from, v) = match (self.trashed_at(name), self.dir()) {
            (Ok(from), Some(v)) => (from, v),
            (Err(why), _) => {
                fx.push(failed(msg, shown, why));
                return (None, fx);
            }
            (_, None) => return (None, fx),
        };
        let dir = fs::symlink_metadata(&from).is_ok_and(|m| m.is_dir());
        let back = self.origins().get(name).cloned();
        let back = back.unwrap_or_else(|| PathBuf::from(name));
        let folder = back.parent().map(Path::to_path_buf).unwrap_or_default();
        let own = back
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        // a folder keeps its whole name; a file gets the number before its extension
        let (base, ext) = match own.rfind('.').filter(|at| *at > 0 && !dir) {
            Some(at) => own.split_at(at),
            None => (own.as_str(), ""),
        };
        if let Err(e) = fs::create_dir_all(v.join(&folder)) {
            fx.push(failed(msg, shown, e));
            return (None, fx);
        }
        let mut to = None;
        for rel in numbered(&folder, base, ext) {
            if fs::symlink_metadata(v.join(&rel)).is_ok() {
                continue;
            }
            match move_new(&from, &v.join(&rel)) {
                Ok(()) => {
                    to = Some(rel);
                    break;
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => {
                    fx.push(failed(msg, shown, e));
                    return (None, fx);
                }
            }
        }
        self.forget_trashed(name);
        self.wrote();
        self.refresh_into(docs, &mut fx);
        (to, fx)
    }

    /// Remove the item `name` of the trash for good: a folder with all in it. A link is
    /// removed itself; where it leads is never touched.
    pub fn delete_trashed(&mut self, name: &str) -> Vec<Effect> {
        match self.remove_trashed(name) {
            Ok(()) => {
                self.forget_trashed(name);
                vec![]
            }
            Err(e) => vec![e],
        }
    }

    /// `delete_trashed`, the record left as it is.
    fn remove_trashed(&self, name: &str) -> Result<(), Effect> {
        self.trashed_at(name)
            .and_then(|at| {
                let dir = fs::symlink_metadata(&at).is_ok_and(|m| m.is_dir());
                // (`remove_dir_all` follows no link inside the folder either)
                if dir {
                    fs::remove_dir_all(&at)
                } else {
                    fs::remove_file(&at)
                }
                .map_err(|e| e.to_string())
            })
            .map_err(|why| failed("“{}” could not be deleted.", Path::new(name), why))
    }

    /// Remove everything the trash lists for good (`delete_trashed`), the record written
    /// once. What could not be removed is said in one message, each item with its reason.
    pub fn empty_trash(&mut self) -> Vec<Effect> {
        let mut origins = self.origins();
        let before = origins.len();
        let mut failed = vec![];
        for i in self.trash_items() {
            match self.remove_trashed(&i.name) {
                Ok(()) => {
                    origins.remove(&i.name);
                }
                Err(Effect::Error { msg, .. }) => failed.push(msg),
                Err(_) => {}
            }
        }
        if origins.len() != before {
            self.keep_origins(&origins);
        }
        if failed.is_empty() {
            vec![]
        } else {
            vec![Effect::Error {
                msg: failed.join("\n"),
                file: None,
            }]
        }
    }
}
