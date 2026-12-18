//! Snapshots of notes, kept outside the vault: one folder per note, named after its path so
//! that exactly this path is read back from it, with one file per saved version. Also the
//! names an earlier version gave those folders, which are still read.
use crate::fs::open_regular;
use crate::paths::{bytes_path, path_bytes, rel_str};
use std::fs;
use std::path::{Path, PathBuf};

/// One saved snapshot of a note.
pub struct Snap {
    pub ts: i64,
    pub path: PathBuf,
}

/// The snapshots in these folders, newest first. A snapshot is a file of its own under the
/// name its writer gives (`snap_new`, and every version before it): the second it was made,
/// as that number is written, and `.md`. Whatever else lies in such a folder, the record of
/// its path, a folder, a link, a file another program left there with a number in its name,
/// is not one: it is not listed, not restored and not removed when old snapshots go.
pub fn snaps_in(dirs: &[PathBuf]) -> Vec<Snap> {
    let mut v: Vec<Snap> = dirs
        .iter()
        .filter(|dir| own_dir(dir))
        .flat_map(|dir| {
            #[cfg(any(test, feature = "test-hooks"))]
            crate::test_hooks::bump(&crate::test_hooks::FILE_STATS); // (the listing)
            fs::read_dir(dir).into_iter().flatten().flatten()
        })
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let ts: i64 = name.strip_suffix(".md")?.parse().ok()?;
            // (the type of the entry itself: a link is a link, wherever it leads)
            (ts >= 0 && format!("{ts}.md") == name && e.file_type().is_ok_and(|t| t.is_file()))
                .then(|| Snap { ts, path: e.path() })
        })
        .collect();
    v.sort_by_key(|s| -s.ts);
    v
}

/// True for a folder that is one itself. A link in the place of a note's snapshot folder
/// leads to files that are not snapshots of ours, whatever their names: nothing is listed
/// there, written there or removed there.
// ponytail: asked just before the folder is used, by name; a folder swapped for a link
// between the two is not seen. Hold the folder open and work under it if that has to hold.
pub fn own_dir(dir: &Path) -> bool {
    #[cfg(any(test, feature = "test-hooks"))]
    crate::test_hooks::bump(&crate::test_hooks::FILE_STATS);
    fs::symlink_metadata(dir).is_ok_and(|m| m.is_dir())
}

/// The metadata of a snapshot file, if it is a file of its own in a snapshot folder of its own.
pub fn snapshot_meta(path: &Path) -> Option<fs::Metadata> {
    if !own_dir(path.parent()?) {
        return None;
    }
    #[cfg(any(test, feature = "test-hooks"))]
    crate::test_hooks::bump(&crate::test_hooks::FILE_STATS);
    fs::symlink_metadata(path).ok().filter(|m| m.is_file())
}

/// A snapshot opened to be read, if it is (still) a file of its own: what stands under its
/// name may have changed since the folder was listed. A link is not followed, and nothing
/// that is no file is opened (a pipe would never answer).
fn open_snap(path: &Path) -> std::io::Result<fs::File> {
    if snapshot_meta(path).is_none() {
        return Err(std::io::Error::other("not a snapshot file"));
    }
    open_regular(path, fs::OpenOptions::new().read(true), false)
}

/// The text of a snapshot, if it is (still) a file of its own (`open_snap`).
pub fn read_snap(path: &Path) -> std::io::Result<String> {
    #[cfg(any(test, feature = "test-hooks"))]
    crate::test_hooks::bump(&crate::test_hooks::FILE_READS);
    use std::io::Read as _;
    let mut text = String::new();
    open_snap(path)?.read_to_string(&mut text)?;
    Ok(text)
}

/// The snapshot at `path` holds exactly `text` now, read as the file recovery reads it
/// (`read_snap`: a file of its own in a folder of its own, a link not followed).
pub fn snap_holds(path: &Path, text: &[u8]) -> bool {
    #[cfg(any(test, feature = "test-hooks"))]
    crate::test_hooks::bump(&crate::test_hooks::FILE_READS);
    use std::io::Read as _;
    let mut bytes = vec![];
    open_snap(path)
        .and_then(|mut f| f.read_to_end(&mut bytes))
        .is_ok()
        && bytes == text
}

/// A snapshot's second as the local date and time, as the picker shows it.
pub fn fmt_ts(ts: i64) -> String {
    jiff::Timestamp::from_second(ts)
        .map(|t| {
            t.to_zoned(jiff::tz::TimeZone::system())
                .strftime("%Y-%m-%d %H:%M")
                .to_string()
        })
        .unwrap_or_default()
}

/// The lines a picker shows for the snapshots of these seconds, in their order: each its
/// date and time (`fmt_ts`), and where that reads the same for more than one (several kept
/// within a minute; two histories of one vault that each hold one of the same second,
/// `Vault::recovery_dirs`), all but the first with their number among those behind it. So
/// every line is one of its own that the user can tell from the others, and each stands
/// for one snapshot file.
pub fn snap_labels(seconds: &[i64]) -> Vec<String> {
    let mut seen: std::collections::HashMap<String, usize> = Default::default();
    seconds
        .iter()
        .map(|ts| {
            let label = fmt_ts(*ts);
            let n = seen.entry(label.clone()).or_default();
            *n += 1;
            if *n == 1 {
                label
            } else {
                format!("{label} ({n})")
            }
        })
        .collect()
}

/// The name of the folder that holds the snapshots of the note at `rel`: its whole path as
/// one name, written so that exactly this path is read back from it (`snap_rel`). Byte for
/// byte where the system has bytes for names: the `/` between two parts is `%00`, and `%`,
/// a `\` inside a name, U+FFFD and every byte that is not UTF-8 are written as `%XX`. So
/// `A/B.md` and a file named `A\B.md` have folders of their own, as have two names that
/// differ only in bytes that are no text.
// ponytail: a Windows name that is not Unicode is written as U+FFFD and is not read back as
// itself; write its UTF-16 units out if such names ever have to be told apart
pub fn snap_name(rel: &Path) -> String {
    let hex = |name: &mut String, bytes: &[u8]| {
        bytes
            .iter()
            .for_each(|b| name.push_str(&format!("%{b:02X}")))
    };
    let mut name = String::new();
    for chunk in path_bytes(rel).utf8_chunks() {
        for c in chunk.valid().chars() {
            match c {
                '/' => name.push_str("%00"),
                '%' | '\\' | '\u{FFFD}' => hex(&mut name, c.encode_utf8(&mut [0; 4]).as_bytes()),
                c => name.push(c),
            }
        }
        hex(&mut name, chunk.invalid());
    }
    name
}

/// The path that `snap_name` wrote as `name`. `None` for every other name: one of an
/// earlier version (`legacy_name`), or one that is nobody's.
pub fn snap_rel(name: &str) -> Option<PathBuf> {
    let (mut bytes, mut rest) = (Vec::new(), name.as_bytes());
    while let Some((&b, tail)) = rest.split_first() {
        if b != b'%' {
            bytes.push(b);
            rest = tail;
            continue;
        }
        let byte = u8::from_str_radix(std::str::from_utf8(tail.get(..2)?).ok()?, 16).ok()?;
        bytes.push(if byte == 0 { b'/' } else { byte });
        rest = &tail[2..];
    }
    bytes_path(&bytes).filter(|rel| snap_name(rel) == name)
}

/// The folder name an earlier version gave the snapshots of `rel`: the path as text, `/` as
/// `%2F`, `%` as `%25`. That text has `/` for a `\` inside a name as well, and U+FFFD for
/// whatever is not UTF-8: more than one path has the same name (`legacy_reading`).
pub fn legacy_name(rel: &Path) -> String {
    rel_str(rel).replace('%', "%25").replace('/', "%2F")
}

/// True when the text an earlier version made of a path (`legacy_name`) is the text of more
/// than one path here, or of one that cannot be known: its snapshots are restored only
/// where the user says.
pub fn legacy_unclear(text: &str) -> bool {
    cfg!(unix) && text.contains('/') || text.contains('\u{FFFD}')
}

/// A folder name of at most 255 bytes for `name`. A longer one (which never had a folder)
/// keeps its beginning and gets a number made from all of it; `true` then: the path cannot
/// be read back from that name, and is written into the folder (`SNAP_PATH`).
pub fn short_key(name: String) -> (String, bool) {
    if name.len() <= 255 {
        return (name, false);
    }
    // FNV-1a: the same number for the same path in every version of the app
    let number = name.bytes().fold(0xcbf29ce484222325u64, |h, b| {
        (h ^ b as u64).wrapping_mul(0x100000001b3)
    });
    let mut end = 230;
    while !name.is_char_boundary(end) {
        end -= 1;
    }
    (format!("{}~{number:016x}", &name[..end]), true)
}

/// The folder name for the snapshots of the note at `rel` (`snap_name`, cut by `short_key`).
pub fn snap_key(rel: &Path) -> (String, bool) {
    short_key(snap_name(rel))
}

/// kept under a name that does not say which note they are of.
#[derive(Clone, Debug, PartialEq)]
pub struct SnapEntry {
    /// what the picker remembers it by: the folder name of the note, or of the old folder
    pub id: String,
    pub label: String,
    /// where a snapshot may be restored: the note, or every path the old name can stand for
    pub dests: Vec<PathBuf>,
    /// kept by an earlier version, and not known to be of one note: restored only where the user chose
    pub legacy: bool,
    /// the snapshot folders it lists
    pub dirs: Vec<PathBuf>,
}

/// In the snapshot folder of a note with a long path: that path.
pub const SNAP_PATH: &str = "path";

/// What a snapshot folder says of the note it is for (`SNAP_PATH`), read as everyone reads
/// it who asks which note a folder with a shortened name belongs to: the one that writes a
/// snapshot there (`Vault::snap_new`), the one that counts a copy kept there as kept, and
/// the list of the file recovery. Only of a file of its own, and without ever waiting for
/// it (`open_regular`): a link is not followed, and a pipe, a folder or nothing under that
/// name says nothing. Nor does a file larger than any path is: it is not read to its end.
pub fn snap_said(dir: &Path) -> Option<Vec<u8>> {
    #[cfg(any(test, feature = "test-hooks"))]
    crate::test_hooks::bump(&crate::test_hooks::FILE_READS);
    use std::io::Read as _;
    const MOST: u64 = 1 << 16;
    let file = open_regular(
        &dir.join(SNAP_PATH),
        fs::OpenOptions::new().read(true),
        false,
    )
    .ok()?;
    let mut said = vec![];
    file.take(MOST + 1).read_to_end(&mut said).ok()?;
    (said.len() as u64 <= MOST).then_some(said)
}

/// What a line of `line_diff` is: in both texts, only in the old one, only in the new one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Diff {
    Same,
    Gone,
    Added,
}

/// The lines of `old` and `new` as a diff: the longest run of lines both have in common kept,
/// what only `old` has marked gone, what only `new` has marked added, in the order of the
/// texts. Past a size where that takes long (more than four million pairs of lines, after
/// the lines both begin and end with are set aside) the rest is all gone, then all added.
pub fn line_diff<'a>(old: &'a str, new: &'a str) -> Vec<(Diff, &'a str)> {
    let (a, b): (Vec<&str>, Vec<&str>) = (old.split('\n').collect(), new.split('\n').collect());
    let pre = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let suf = a[pre..]
        .iter()
        .rev()
        .zip(b[pre..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    let (ma, mb) = (&a[pre..a.len() - suf], &b[pre..b.len() - suf]);
    let mut out: Vec<(Diff, &str)> = a[..pre].iter().map(|l| (Diff::Same, *l)).collect();
    if ma.len().saturating_mul(mb.len()) > 4_000_000 {
        out.extend(ma.iter().map(|l| (Diff::Gone, *l)));
        out.extend(mb.iter().map(|l| (Diff::Added, *l)));
    } else {
        // the length of the longest common run from each pair of places on
        let w = mb.len() + 1;
        let mut lcs = vec![0u32; (ma.len() + 1) * w];
        for i in (0..ma.len()).rev() {
            for j in (0..mb.len()).rev() {
                lcs[i * w + j] = if ma[i] == mb[j] {
                    lcs[(i + 1) * w + j + 1] + 1
                } else {
                    lcs[(i + 1) * w + j].max(lcs[i * w + j + 1])
                };
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < ma.len() || j < mb.len() {
            if i < ma.len() && j < mb.len() && ma[i] == mb[j] {
                out.push((Diff::Same, ma[i]));
                (i, j) = (i + 1, j + 1);
            } else if i < ma.len() && (j == mb.len() || lcs[(i + 1) * w + j] >= lcs[i * w + j + 1])
            {
                out.push((Diff::Gone, ma[i]));
                i += 1;
            } else {
                out.push((Diff::Added, mb[j]));
                j += 1;
            }
        }
    }
    out.extend(a[a.len() - suf..].iter().map(|l| (Diff::Same, *l)));
    out
}

#[cfg(test)]
mod diff_tests {
    use super::*;

    /// A line changed, one gone, one added: each where it stands; the same text is all same.
    #[test]
    fn a_line_diff_marks_what_changed() {
        let got = line_diff("# T\none\ntwo\nthree\nend", "# T\none\n2\nthree\nnew\nend");
        assert_eq!(
            got,
            [
                (Diff::Same, "# T"),
                (Diff::Same, "one"),
                (Diff::Gone, "two"),
                (Diff::Added, "2"),
                (Diff::Same, "three"),
                (Diff::Added, "new"),
                (Diff::Same, "end")
            ]
        );
        assert!(
            line_diff("a\nb", "a\nb")
                .iter()
                .all(|(d, _)| *d == Diff::Same)
        );
        assert_eq!(line_diff("", "x"), [(Diff::Gone, ""), (Diff::Added, "x")]);
        assert_eq!(
            line_diff("a\nb", "b"),
            [(Diff::Gone, "a"), (Diff::Same, "b")]
        );
    }
}
