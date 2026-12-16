//! Paths and other values as text: for the settings, for exact wiki links, for records.
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

/// A path as text with `/` between its parts on every system (lossy: for showing and matching).
pub fn rel_str(p: &Path) -> String {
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
    spelled(p)
}

/// A path byte for byte behind `CODED`, whatever its text is (`coded`).
fn spelled(p: &Path) -> String {
    let hex = |out: &mut String, bytes: &[u8]| {
        bytes
            .iter()
            .for_each(|b| out.push_str(&format!("%{b:02X}")))
    };
    let mut out = CODED.to_string();
    for chunk in native_path_bytes(p).utf8_chunks() {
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
pub fn path_text(p: &Path) -> String {
    coded(p, p.to_string_lossy().into_owned())
}

/// The name a place on the disk is known by where things are kept for it outside it (what
/// the agent holds of a vault). An earlier version kept every path under its lossy text, so
/// a path that is text, whatever characters it has (a tab, a line break), is known by that
/// text still: what was kept for it is found. Only where the lossy text is not of this path
/// alone is the path written out byte for byte instead (`spelled`): where it has bytes that
/// are no text, which read as U+FFFD, and where it has that very character in its name, so
/// that no name given here is one a record of the other kind could be under
/// (`ambiguous_key`).
pub fn path_key(p: &Path) -> String {
    match p.to_str() {
        Some(text) if !text.contains(char::REPLACEMENT_CHARACTER) => text.to_string(),
        _ => spelled(p),
    }
}

/// `key` is the lossy text of a path as an earlier version kept things under, and may be of
/// more than one place (`path_key`): what is kept under it is no one's.
pub fn ambiguous_key(key: &str) -> bool {
    key.contains(char::REPLACEMENT_CHARACTER) && !key.starts_with(CODED)
}

/// `coded` for a file of the vault: with `/` between the folders on every system.
pub fn rel_text(p: &Path) -> String {
    coded(p, rel_str(p))
}

/// Whether `c` stands for itself in the target of a wiki link wherever the link is written:
/// it ends no target (`|`, `#`, `]`), opens no code or formula, and is no escape.
pub fn link_plain(c: char) -> bool {
    c.is_alphanumeric() || " -_.,/()'&=@~!;".contains(c)
}

/// The exact target of a link to the file `rel` of the vault: `/` and its path as it is on
/// disk (`rel_text`), with `%XX` for whatever a link would read as something else. It means
/// that file and no other (`LinkIndex::resolve`), whatever names, aliases and other files
/// there are: `[[/pic.png]]` is the picture at the top of the vault, `[[/a%23b.png]]` is
/// `a#b.png`. Written where the name or the path alone would lead elsewhere (`App::link_to`).
pub fn exact_link(rel: &Path) -> String {
    let text = rel_text(rel);
    let last = text.len() - text.chars().next_back().map_or(0, char::len_utf8);
    let mut out = String::from("/");
    for (i, c) in text.char_indices() {
        // (a space at the end would be trimmed away)
        if link_plain(c) && !(c == ' ' && i == last) {
            out.push(c);
        } else {
            c.encode_utf8(&mut [0; 4])
                .bytes()
                .for_each(|b| out.push_str(&format!("%{b:02X}")));
        }
    }
    out
}

/// The file an exact target names (`exact_link`), `None` for a target that is not exact.
pub fn exact_target(target: &str) -> Option<PathBuf> {
    text_path(&pct_decode(target.trim().strip_prefix('/')?))
}

/// The path that `path_text` or `rel_text` wrote, or an earlier version wrote as plain
/// text. `None` for what stands behind `CODED` and is not what `coded` writes.
pub fn text_path(text: &str) -> Option<PathBuf> {
    let Some(mut rest) = text.strip_prefix(CODED).map(str::as_bytes) else {
        return Some(PathBuf::from(text));
    };
    let mut bytes = Vec::new();
    while let Some((&b, tail)) = rest.split_first() {
        if b != b'%' {
            bytes.push(b);
            rest = tail;
            continue;
        }
        let digits = tail
            .get(..2)
            .filter(|d| d.iter().all(u8::is_ascii_hexdigit))?;
        bytes.push(u8::from_str_radix(std::str::from_utf8(digits).ok()?, 16).ok()?);
        rest = &tail[2..];
    }
    native_bytes_path(&bytes)
}

/// The bookmarks as the settings hold them: a line each, the vault, a tab, the file.
pub fn bookmarks_text(marks: &[(PathBuf, PathBuf)]) -> String {
    marks
        .iter()
        .map(|(v, r)| format!("{}\t{}", path_text(v), rel_text(r)))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The bookmarks that `bookmarks_text` wrote.
pub fn bookmarks_from(text: &str) -> Vec<(PathBuf, PathBuf)> {
    text.lines()
        .filter_map(|l| l.split_once('\t'))
        .filter_map(|(v, r)| Some((text_path(v)?, text_path(r)?)))
        .collect()
}

/// 2568 -> "2,568"
pub fn thousands(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// Give the entries of moved files their new paths.
/// A path as a record holds it: with `/` between its parts, byte for byte where the system
/// has bytes for names.
pub fn path_bytes(p: &Path) -> Vec<u8> {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt as _;
        p.as_os_str().as_bytes().to_vec()
    }
    #[cfg(not(unix))]
    {
        rel_str(p).into_bytes()
    }
}

/// The path that `path_bytes` wrote.
pub fn bytes_path(b: &[u8]) -> Option<PathBuf> {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt as _;
        Some(PathBuf::from(std::ffi::OsStr::from_bytes(b)))
    }
    #[cfg(not(unix))]
    {
        std::str::from_utf8(b).ok().map(PathBuf::from)
    }
}

/// `path_bytes`, but a Windows name that is no Unicode (or holds U+FFFD) is written as its
/// UTF-16 units in hex, behind a byte that no UTF-8 holds. Read back by `native_bytes_path`.
pub fn native_path_bytes(p: &Path) -> Vec<u8> {
    #[cfg(windows)]
    if p.to_str()
        .is_none_or(|s| s.contains(char::REPLACEMENT_CHARACTER))
    {
        use std::os::windows::ffi::OsStrExt as _;
        // Older Windows records contain UTF-8. An invalid first byte distinguishes exact wide names.
        let mut bytes = vec![0xff];
        for unit in p.as_os_str().encode_wide() {
            bytes.extend(format!("{unit:04X}").bytes());
        }
        return bytes;
    }
    path_bytes(p)
}

/// The path that `native_path_bytes` wrote.
pub fn native_bytes_path(b: &[u8]) -> Option<PathBuf> {
    #[cfg(windows)]
    if let Some(hex) = b.strip_prefix(&[0xff]) {
        use std::os::windows::ffi::OsStringExt as _;
        if !hex.len().is_multiple_of(4) || !hex.iter().all(u8::is_ascii_hexdigit) {
            return None;
        }
        let units = hex
            .as_chunks::<4>()
            .0
            .iter()
            .map(|unit| {
                u16::from_str_radix(std::str::from_utf8(unit).ok()?, 16)
                    .ok()
                    .filter(|&u| u != 0)
            })
            .collect::<Option<Vec<_>>>()?;
        return Some(PathBuf::from(std::ffi::OsString::from_wide(&units)));
    }
    bytes_path(b)
}

/// Percent-encode a URL query value.
pub fn pct_encode(s: &str) -> String {
    s.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"-_.~/".contains(&b) {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

/// Undo `pct_encode`. An escape that is not `%` and two hex digits stays as it is written.
pub fn pct_decode(s: &str) -> String {
    pct_decoded(s, true)
}

/// The path a link names, of how it is written: each `%XX` the byte it stands for, and
/// nothing else changed (a `+` is a `+` of the name).
pub fn pct_decode_path(s: &str) -> String {
    pct_decoded(s, false)
}

fn pct_decoded(s: &str, plus: bool) -> String {
    let b = s.as_bytes();
    // by bytes: an escape can stand right before a character of several bytes
    let hex = |c: u8| (c as char).to_digit(16).map(|d| d as u8);
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && i + 2 < b.len()
            && let (Some(h), Some(l)) = (hex(b[i + 1]), hex(b[i + 2]))
        {
            out.push(h << 4 | l);
            i += 3;
            continue;
        }
        out.push(if plus && b[i] == b'+' { b' ' } else { b[i] });
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Whether a file of the vault stands in the vault for the file system as well: the folder
/// it is in, with every link on the way followed, is the vault or a folder in it. Asked by
/// a merge before it changes anything.
pub fn within(v: &Path, rel: &Path) -> bool {
    fs::canonicalize(v).is_ok_and(|real| {
        fs::canonicalize(v.join(rel).parent().unwrap_or(v)).is_ok_and(|p| p.starts_with(real))
    })
}

/// A path that stays inside the vault as it is written: no way up, no other root. What a
/// file card, a saved tab or a link names is opened, shown or handed to the system only when
/// it is that. A folder the user linked into the vault is a folder of the vault, as it is in
/// the file list: where such a path really leads is not asked here.
pub fn inside(rel: &Path) -> bool {
    rel.components().next().is_some()
        && rel
            .components()
            .all(|c| matches!(c, std::path::Component::Normal(_)))
}

/// How a path is shown where the very name matters: as the system has it.
pub fn shown(rel: &Path) -> String {
    if cfg!(unix) {
        rel.to_string_lossy().into_owned()
    } else {
        rel_str(rel)
    }
}

/// The path `written` names from the folder `dir` of the vault: `.` and `..` followed, as
/// in the place of a Markdown link. `None` for one that leads out of the vault.
pub fn joined(dir: &Path, written: &str) -> Option<PathBuf> {
    let mut out: Vec<&std::ffi::OsStr> = dir.iter().collect();
    for part in written.split('/') {
        match part {
            "" | "." => {}
            ".." => drop(out.pop()?),
            name => out.push(name.as_ref()),
        }
    }
    Some(out.into_iter().collect())
}

/// How the file `to` of the vault is written from the folder `dir` of it: with `../` for
/// each folder to leave, and `/` between the others.
pub fn relative(dir: &Path, to: &Path) -> String {
    let same = dir
        .iter()
        .zip(to.iter())
        .take_while(|(a, b)| a == b)
        .count();
    let up = "../".repeat(dir.iter().count() - same);
    up + &rel_str(&to.iter().skip(same).collect::<PathBuf>())
}

/// Where `p` is once the file or folder `from` is at `to`: `None` for a path outside it.
pub fn moved(p: &Path, from: &Path, to: &Path) -> Option<PathBuf> {
    p.strip_prefix(from).ok().map(|r| {
        if r.as_os_str().is_empty() {
            to.to_path_buf()
        } else {
            to.join(r)
        }
    })
}

/// Move the entries of `m` to the paths `remap` gives their keys (a rename, a move); the rest stay.
pub fn rekey<V>(m: &mut HashMap<PathBuf, V>, remap: &dyn Fn(&Path) -> Option<PathBuf>) {
    let moved: Vec<(PathBuf, PathBuf)> = m
        .keys()
        .filter_map(|k| Some((k.clone(), remap(k)?)))
        .collect();
    for (old, new) in moved {
        if let Some(x) = m.remove(&old) {
            m.insert(new, x);
        }
    }
}

/// The name a vault is shown by: its folder's name (the whole path where it has none).
pub fn vault_name(v: &Path) -> String {
    v.file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| v.display().to_string())
}

/// The user's home folder, as the system names it. In a test build (`test-hooks`) a folder
/// of the test run's own (`test_hooks::run_folder`) in its place: nothing a test does, or
/// looks at, there is in the user's home.
pub fn home_dir() -> Option<PathBuf> {
    #[cfg(any(test, feature = "test-hooks"))]
    return Some(crate::test_hooks::run_folder("home"));
    #[cfg(not(any(test, feature = "test-hooks")))]
    std::env::home_dir()
}

/// The home folder as the variable `HOME` names it, and none where it is not set (the
/// window's places offered for a new vault and a clone: without it, the user chooses one).
/// In a test build (`test-hooks`) the test run's own, as `home_dir` has it.
pub fn home_var() -> Option<PathBuf> {
    #[cfg(any(test, feature = "test-hooks"))]
    return home_dir();
    #[cfg(not(any(test, feature = "test-hooks")))]
    std::env::var_os("HOME").map(PathBuf::from)
}

/// A folder as the user typed it: blanks around it dropped, `~` (alone or before a `/`, also
/// a `\\` on Windows) the home folder, a relative path taken from the folder the program runs
/// in. Whether it is a vault is for opening it to tell (`Core::switch_vault`).
pub fn typed_dir(typed: &str) -> PathBuf {
    let t = typed.trim();
    let home = home_dir();
    let rest = t
        .strip_prefix('~')
        .filter(|r| r.is_empty() || r.starts_with('/') || (cfg!(windows) && r.starts_with('\\')));
    let p = match (rest, home) {
        (Some(r), Some(h)) => h.join(r.trim_start_matches(['/', '\\'])),
        _ => PathBuf::from(t),
    };
    std::path::absolute(&p).unwrap_or(p)
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_typed_folder_has_the_home_for_its_tilde() {
        // (in a test, the run's own: never the user's)
        let home = super::home_dir().unwrap();
        assert_ne!(Some(&home), std::env::home_dir().as_ref());
        assert_eq!(super::typed_dir("  ~/notes/v "), home.join("notes/v"));
        assert_eq!(super::typed_dir("~"), home);
        assert_eq!(
            super::typed_dir("~other/x"),
            std::env::current_dir().unwrap().join("~other/x")
        );
        assert_eq!(
            super::typed_dir("rel"),
            std::env::current_dir().unwrap().join("rel")
        );
        let abs = std::env::temp_dir().join("v");
        assert_eq!(super::typed_dir(&abs.to_string_lossy()), abs);
    }

    #[test]
    fn percent() {
        let s = "Notes/Café plan & more.md";
        assert_eq!(super::pct_decode(&super::pct_encode(s)), s);
        assert_eq!(super::pct_decode("a%20b+c"), "a b c");
        // an escape cut short by a character of several bytes is no escape, and no panic
        assert_eq!(super::pct_decode("%aé%é%"), "%aé%é%");
        assert_eq!(super::pct_decode("%C3%A9%2x%+f"), "é%2x% f");
        assert_eq!(super::pct_decode("%ff"), "\u{fffd}");
    }
}
