//! A rescan makes anew what is made from the notes and files as far as they changed, and
//! nothing where nothing did (PERFPLAN.md, step 4.1a): it compares the files' bytes, and what
//! it ends with is what opening the folder anew reads (R7).
use super::*;
use crate::md::Eol;
use crate::test_hooks::FILE_READS;
use std::sync::Arc;
use std::time::SystemTime;

/// The file at `rel` was last changed `secs` seconds ago (its bytes as they are).
fn aged(dir: &Dir, rel: &str, secs: u64) {
    let f = fs::File::options()
        .write(true)
        .open(dir.0.join(rel))
        .unwrap();
    f.set_modified(SystemTime::now() - Duration::from_secs(secs))
        .unwrap();
}

/// A vault of notes and a file at rest for an hour, with aliases, links and tags.
fn at_rest(name: &str) -> Dir {
    let files = [
        ("A.md", "---\naliases: [Alpha]\n---\n# A\n#tag [[B]]\n"),
        ("B.md", "b\n"),
        ("Sub/C.md", "[[A]] and #other\n"),
        ("pic.png", "12345"),
    ];
    let dir = Dir::new(name, &files);
    for (rel, _) in files {
        aged(&dir, rel, 3600);
    }
    dir
}

/// What every cache of the vault is made from: the notes' texts, their aliases, names,
/// links and tags, and the lists.
fn made(v: &Vault) -> (Made, [Made; 4], u64) {
    (
        v.made_from(),
        [ALIASES, NAMES, LINKS, TAGS].map(|w| v.made_of(w)),
        v.lists_gen,
    )
}

/// Which of the aliases, names, links and tags moved from `was` to `now`.
fn moved(was: [Made; 4], now: [Made; 4]) -> [bool; 4] {
    [0, 1, 2, 3].map(|w| was[w] != now[w])
}

/// The caches made from the vault, made now.
fn warm(v: &Vault) {
    v.link_names();
    v.tags();
    v.tree();
    v.base_index();
}

/// How many files `f` read.
fn reads(f: impl FnOnce()) -> usize {
    let before = FILE_READS.get();
    f();
    FILE_READS.get() - before
}

fn rev(v: &Vault, rel: &str) -> u64 {
    v.note(Path::new(rel)).unwrap().rev
}

/// `v` holds what opening its folder anew reads, and makes the same of it (R7).
fn as_fresh(v: &Vault, dir: &Dir) {
    let f = dir.open();
    let notes = |v: &Vault| {
        v.notes()
            .iter()
            .map(|n| {
                (
                    rel_str(&n.rel),
                    n.text.clone(),
                    n.eol,
                    n.raw.clone(),
                    (n.links.clone(), n.urls.clone(), n.tags.clone()),
                    (n.headings.clone(), n.aliases.clone()),
                    n.facts,
                )
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(notes(v), notes(&f));
    assert_eq!(
        (&v.files, &v.folders, &v.facts, &v.unreadable, &v.blind),
        (&f.files, &f.folders, &f.facts, &f.unreadable, &f.blind)
    );
    assert_eq!(v.link_names(), f.link_names());
    assert_eq!(v.tags(), f.tags());
    let (ix, fx) = (v.base_index(), f.base_index());
    assert_eq!(ix.rows.len(), fx.rows.len());
    for (a, b) in ix.rows.iter().zip(&fx.rows) {
        assert!(a.same(b), "{}", a.rel.display());
    }
}

/// Nothing changed: no note is read, and every cache stands (also the index of Bases and the
/// file tree, the same ones). A note written a moment ago is read again, and changes nothing.
#[test]
fn a_rescan_that_finds_nothing_changed_changes_nothing() {
    let dir = at_rest("rescan-nothing");
    let mut v = dir.open();
    warm(&v);
    let (was, ix, tree) = (made(&v), v.base_index(), v.tree());
    assert_eq!(reads(|| assert_eq!(v.rescan(), None)), 0);
    assert_eq!(made(&v), was);
    assert!(Arc::ptr_eq(&v.base_index_ready().unwrap(), &ix));
    assert!(Rc::ptr_eq(&v.tree(), &tree));

    dir.write("Young.md", "young [[A]]");
    v.rescan();
    warm(&v);
    let (was, ix, young) = (made(&v), v.base_index(), rev(&v, "Young.md"));
    assert_eq!(reads(|| drop(v.rescan())), 1, "a young note is read again");
    assert_eq!(made(&v), was);
    assert!(Arc::ptr_eq(&v.base_index_ready().unwrap(), &ix));
    assert_eq!(rev(&v, "Young.md"), young);
    as_fresh(&v, &dir);
}

/// A note changed outside: made anew as far as it changed. An edit of the body moves what is
/// made of the texts and nothing made of their aliases, names, links or tags; one of its
/// links moves what is made of the links alone, one of its aliases all but the tags.
#[test]
fn a_note_changed_outside_moves_what_it_changed() {
    let dir = at_rest("rescan-changed");
    let mut v = dir.open();
    warm(&v);
    let (was, b) = (made(&v), rev(&v, "B.md"));
    dir.write("B.md", "b, longer\n");
    assert_eq!(reads(|| drop(v.rescan())), 1);
    let now = made(&v);
    assert!(now.0 != was.0 && now.2 == was.2);
    assert_eq!(moved(was.1, now.1), [false; 4]);
    assert_ne!(rev(&v, "B.md"), b);
    as_fresh(&v, &dir);

    for (text, shape) in [
        ("b, longer [[Sub/C]]\n", [false, false, true, false]),
        ("b #new [[Sub/C]]\n", [false, false, false, true]),
        ("# Head\nb #new [[Sub/C]]\n", [false, true, false, false]),
        (
            "---\naliases: [Bee]\n---\n# Head\nb #new [[Sub/C]]\n",
            [true, true, true, false],
        ),
    ] {
        let was = made(&v);
        dir.write("B.md", text);
        v.rescan();
        assert_eq!(moved(was.1, made(&v).1), shape, "{text}");
        as_fresh(&v, &dir);
    }
}

/// A note made, removed or renamed outside: another list, all is made anew, as opening the
/// folder reads it.
#[test]
fn a_note_made_removed_or_renamed_outside_makes_all_anew() {
    let dir = at_rest("rescan-lists");
    let mut v = dir.open();
    let change: [&dyn Fn(); 3] = [
        &|| dir.write("New.md", "[[A]]"),
        &|| fs::remove_file(dir.0.join("B.md")).unwrap(),
        &|| fs::rename(dir.0.join("Sub/C.md"), dir.0.join("Sub/D.md")).unwrap(),
    ];
    for (i, change) in change.iter().enumerate() {
        warm(&v);
        let was = made(&v);
        change();
        v.rescan();
        let now = made(&v);
        assert!(now.0 != was.0 && now.2 != was.2, "{i}");
        assert_eq!(moved(was.1, now.1), [true; 4], "{i}");
        as_fresh(&v, &dir);
    }
}

/// LF → CRLF outside, the text the same: the note keeps its `rev` and all read from it, takes
/// the line ends (an edit saved next is CRLF), and its row of Bases (the size is another).
#[test]
fn line_ends_changed_outside_keep_the_note() {
    let dir = at_rest("rescan-eol");
    let mut v = dir.open();
    v.config.snapshots = false;
    warm(&v);
    let (was, b) = (made(&v), rev(&v, "B.md"));
    dir.write("B.md", "b\r\n");
    v.rescan();
    let now = made(&v);
    assert_eq!(rev(&v, "B.md"), b);
    assert_eq!(v.note(Path::new("B.md")).unwrap().eol, Eol::Crlf);
    assert!(now.0 != was.0 && now.2 == was.2);
    assert_eq!(moved(was.1, now.1), [false; 4]);
    as_fresh(&v, &dir);
    v.set_text(Path::new("B.md"), "b\nmore\n".into());
    v.flush(&mut ());
    assert_eq!(
        fs::read_to_string(dir.0.join("B.md")).unwrap(),
        "b\r\nmore\r\n"
    );
}

/// A file touched outside, its bytes the same: what Bases show of it (its times) follows,
/// nothing else moves; the note keeps its `rev`.
#[test]
fn a_touch_moves_the_facts_bases_show_and_nothing_else() {
    let dir = at_rest("rescan-touch");
    let mut v = dir.open();
    warm(&v);
    let (was, a) = (made(&v), rev(&v, "A.md"));
    aged(&dir, "A.md", 60);
    aged(&dir, "pic.png", 60);
    assert_eq!(reads(|| drop(v.rescan())), 1);
    let now = made(&v);
    assert_eq!(rev(&v, "A.md"), a);
    assert!(now.0 != was.0 && now.2 == was.2);
    assert_eq!(moved(was.1, now.1), [false; 4]);
    let ix = v
        .base_index_ready()
        .expect("the rows patched, not read anew");
    let fresh = dir.open().base_index();
    for rel in ["A.md", "pic.png"] {
        let row = |ix: &crate::bases::expr::Index| {
            ix.rows
                .iter()
                .find(|r| r.rel == Path::new(rel))
                .unwrap()
                .mtime
        };
        assert_eq!(row(&ix), row(&fresh), "{rel}");
    }
    as_fresh(&v, &dir);
}

/// A note read while it was young is read again by each scan until it is two seconds old;
/// read then with the same bytes, it is remembered and not read at the next scan.
#[test]
fn a_young_note_read_again_once_at_rest_is_not_read_again() {
    let dir = at_rest("rescan-young");
    dir.write("Young.md", "young");
    let mut v = dir.open();
    assert!(v.note(Path::new("Young.md")).unwrap().stamp.is_none());
    let young = rev(&v, "Young.md");
    aged(&dir, "Young.md", 3);
    assert_eq!(reads(|| drop(v.rescan())), 1);
    assert_eq!(rev(&v, "Young.md"), young);
    assert!(v.note(Path::new("Young.md")).unwrap().stamp.is_some());
    assert_eq!(reads(|| drop(v.rescan())), 0);
}

/// A folder that cannot be listed, scanned again and again, keeps its notes and moves
/// nothing; listed again, it is read in by one scan, as opening the folder reads it.
#[cfg(unix)]
#[test]
fn a_folder_that_cannot_be_listed_moves_nothing_until_it_can() {
    use std::os::unix::fs::PermissionsExt;
    let dir = at_rest("rescan-blind");
    let mut v = dir.open();
    let sub = dir.0.join("Sub");
    fs::set_permissions(&sub, fs::Permissions::from_mode(0o000)).unwrap();
    if fs::read_dir(&sub).is_ok() {
        // (run as root: every folder can be listed)
        fs::set_permissions(&sub, fs::Permissions::from_mode(0o700)).unwrap();
        return;
    }
    assert_eq!(v.rescan(), Some(PathBuf::from("Sub")));
    warm(&v);
    let was = made(&v);
    for _ in 0..3 {
        assert_eq!(reads(|| assert_eq!(v.rescan(), None)), 0);
        assert_eq!(made(&v), was);
        assert!(v.note(Path::new("Sub/C.md")).is_some());
    }
    fs::set_permissions(&sub, fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(reads(|| assert_eq!(v.rescan(), None)), 0);
    assert!(v.blind.is_empty() && made(&v).2 != was.2);
    as_fresh(&v, &dir);
}
