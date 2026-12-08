use super::*;
pub(super) fn reopen(root: &Path) -> App {
    let mut app = App::new();
    assert!(app.open_vault(root.into()));
    *app.core.vault.watch_mut() = None;
    app
}

// Compare actual bytes recursively, including hidden files. Do not follow directory links.
fn files(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    fn walk(root: &Path, dir: &Path, out: &mut BTreeMap<PathBuf, Vec<u8>>) {
        for entry in fs::read_dir(dir).unwrap() {
            let entry = entry.unwrap();
            let path = entry.path();
            let kind = entry.file_type().unwrap();
            if kind.is_dir() {
                walk(root, &path, out);
            } else if kind.is_file() {
                out.insert(
                    path.strip_prefix(root).unwrap().into(),
                    fs::read(path).unwrap(),
                );
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(root, root, &mut out);
    out
}

#[test]
fn merge_does_not_recreate_a_target_moved_during_publication() {
    let (v, mut app) = Vault::open(
        "missing-merge-target",
        &[
            ("S.md", b"source"),
            ("T.md", b"target"),
            ("Refs.md", b"[[S]]"),
        ],
    );
    app.open("S.md".into(), false);
    BEFORE_MERGE_REPLACE.set(Some(|p| fs::rename(p, p.with_extension("moved")).unwrap()));
    app.merge_into("T.md".into());
    assert!(BEFORE_MERGE_REPLACE.take().is_none());
    assert!(!v.0.join("T.md").exists());
    assert_eq!(fs::read(v.0.join("T.moved")).unwrap(), b"target");
    assert_eq!(fs::read(v.0.join("S.md")).unwrap(), b"source");
    assert_eq!(fs::read(v.0.join("Refs.md")).unwrap(), b"[[S]]");
    assert!(app.error.is_some());
    drop(app);
    let mut app = reopen(&v.0);
    fs::rename(v.0.join("T.moved"), v.0.join("T.md")).unwrap();
    app.rescan();
    app.open("S.md".into(), false);
    app.merge_into("T.md".into());
    assert_eq!(fs::read(v.0.join("T.md")).unwrap(), b"target\n\nsource");
    let refs = fs::read_to_string(v.0.join("Refs.md")).unwrap();
    assert_eq!(app.core.vault.resolve(&md::wikilinks(&refs)[0].0), Some("T.md".into()));
}

#[test]
fn ordinary_trash_preserves_a_file_created_at_its_selected_destination() {
    let (v, mut app) = Vault::open("ordinary-trash-collision", &[("S.md", b"source")]);
    BEFORE_TRASH_MOVE.set(Some(|p| fs::write(p, b"other deletion").unwrap()));
    let source = Path::new("S.md");
    let first = app.to_trash(source);
    assert!(BEFORE_TRASH_MOVE.take().is_none());
    assert_eq!(
        fs::read(v.0.join(".trash/S.md")).unwrap(),
        b"other deletion"
    );
    let dest = first.unwrap_or_else(|| {
        assert!(app.error.is_some());
        assert_eq!(fs::read(v.0.join(source)).unwrap(), b"source");
        app.to_trash(source).unwrap()
    });
    assert_eq!(fs::read(dest).unwrap(), b"source");
    assert_eq!(
        fs::read(v.0.join(".trash/S.md")).unwrap(),
        b"other deletion"
    );
    assert!(!v.0.join(source).exists());
}

fn replace_source(path: &Path) {
    let incoming = path.with_extension("incoming");
    fs::write(&incoming, b"new generation").unwrap();
    fs::rename(incoming, path).unwrap();
}

fn trash_source_race(name: &str, before: bool, merge: bool) {
    let (v, mut app) = Vault::open(
        name,
        &[
            ("S.md", b"original generation"),
            ("T.md", b"target"),
            ("R.md", b"[[S|source]]"),
        ],
    );
    let hook = if before {
        &BEFORE_MOVE_UNLINK
    } else {
        &AFTER_MOVE_UNLINK
    };
    app.open("S.md".into(), false);
    hook.set(Some(replace_source));
    let result = if merge {
        app.merge_into("T.md".into());
        None
    } else {
        app.to_trash(Path::new("S.md"))
    };
    let source = v.0.join("S.md");
    // An atomic move has no intermediate unlink. The next possible writer runs after it.
    if let Some(sync) = hook.take() {
        sync(&source);
    }
    for _ in 0..2 {
        assert_eq!(
            fs::read(&source).ok().as_deref(),
            Some(b"new generation".as_slice())
        );
        let trash = files(&v.0.join(".trash"));
        assert_eq!(
            trash
                .values()
                .filter(|b| b.as_slice() == b"original generation")
                .count(),
            1
        );
        if merge {
            let target = fs::read(v.0.join("T.md")).unwrap();
            let refs = fs::read_to_string(v.0.join("R.md")).unwrap();
            if target == b"target" {
                assert_eq!(refs, "[[S|source]]");
            } else {
                assert_eq!(target, b"target\n\noriginal generation");
                assert!(refs.ends_with("|source]]"));
            }
        }
        if let Some(ref path) = result {
            assert_eq!(fs::read(path).unwrap(), b"original generation");
        }
        drop(app);
        app = reopen(&v.0);
    }
}

#[test]
fn trash_preserves_source_replaced_before_unlink() {
    trash_source_race("source-replaced-before", true, false);
}

#[test]
fn trash_preserves_both_generations_when_source_reappears_after_unlink() {
    trash_source_race("source-recreated-after", false, false);
}

#[test]
fn merge_preserves_source_replaced_before_trash_unlink() {
    trash_source_race("merge-source-before", true, true);
}

#[test]
fn merge_preserves_source_recreated_after_trash_unlink() {
    trash_source_race("merge-source-after", false, true);
}

#[test]
fn short_copy_during_save_preserves_original_and_retryable_edit() {
    for prefix in [0, 1, 9] {
        let (v, mut app) = Vault::open(
            &format!("short-copy-{prefix}"),
            &[("N.md", b"complete original")],
        );
        let rel = Path::new("N.md");
        app.open(rel.into(), false);
        let pending = "complete local revision";
        app.set_text(rel, pending.into());
        SHORT_COPY.set(Some(prefix));
        app.flush();
        SHORT_COPY.set(None);
        let disk = fs::read(v.0.join(rel)).unwrap();
        if disk != pending.as_bytes() {
            assert_eq!(disk, b"complete original", "partial copy became visible");
            assert_eq!(app.pending_text(rel).as_deref(), Some(pending));
            assert!(app.error.is_some());
            app.flush();
        }
        drop(app);
        drop(reopen(&v.0));
        assert_eq!(fs::read(v.0.join(rel)).unwrap(), pending.as_bytes());
    }
}

#[test]
fn legal_long_note_names_support_save_and_merge() {
    for (i, len) in [247, 248, 250, 255].into_iter().enumerate() {
        let names: Vec<_> = ['a', 'b']
            .into_iter()
            .map(|last| format!("{}{last}.md", "n".repeat(len - 4)))
            .collect();
        let (v, mut app) = Vault::open(
            &format!("component-limit-{i}"),
            &[
                (&names[0], b"first"),
                (&names[1], b"second"),
                ("S.md", b"source"),
            ],
        );
        for (name, edit) in names.iter().zip(["first edited", "second edited"]) {
            app.open(name.into(), false);
            app.set_text(Path::new(name), edit.into());
            app.flush();
            assert_eq!(
                fs::read(v.0.join(name)).unwrap(),
                edit.as_bytes(),
                "save with {len}-byte name"
            );
        }
        app.open("S.md".into(), false);
        app.merge_into((&names[0]).into());
        drop(app);
        drop(reopen(&v.0));
        assert_eq!(
            fs::read(v.0.join(&names[0])).unwrap(),
            b"first edited\n\nsource"
        );
        assert_eq!(fs::read(v.0.join(&names[1])).unwrap(), b"second edited");
        assert!(!v.0.join("S.md").exists());
    }
}

// Audit 4: a merge whose target stands outside the vault, reached through a folder that is
// a link, is not begun.
#[cfg(unix)]
#[test]
fn merge_through_a_linked_folder_out_of_the_vault_is_not_begun() {
    let outside = |root: &Path| root.with_file_name(format!("{}-outside", root.file_name().unwrap().to_string_lossy()));
    let (v, app) = Vault::open("merge_through_a_linked_folder_out_of_the_vault_is_not_begun", &[("S.md", b"source"), ("Ref.md", b"[[S]]")]);
    drop(app);
    let external = Vault(outside(&v.0));
    fs::create_dir(&external.0).unwrap();
    fs::write(external.0.join("T.md"), "target").unwrap();
    std::os::unix::fs::symlink(&external.0, v.0.join("Linked")).unwrap();
    let before = (files(&v.0), files(&external.0));
    let mut app = reopen(&v.0);
    assert!(app.core.vault.note(Path::new("Linked/T.md")).is_some(), "the fixture's target is no note");
    app.open("S.md".into(), false);
    app.merge_into("Linked/T.md".into());
    assert!(app.error.is_some(), "a declined merge must be explained");
    drop(app);
    for _ in 0..2 {
        let app = reopen(&v.0);
        assert!(app.error.is_none(), "{:?}", app.error);
        assert_eq!((files(&v.0), files(&external.0)), before);
        assert_eq!(app.core.vault.resolve("S"), Some("S.md".into()));
    }
}

// Audit 4: the same is asked of the source and of the trash, before anything is written;
// with the link gone the merge is done when it is asked for again.
#[cfg(unix)]
#[test]
fn merge_asks_where_source_target_and_trash_really_stand() {
    use std::os::unix::fs::symlink;
    let (v, app) = Vault::open("merge-admission", &[("S.md", b"source"), ("T.md", b"target"), ("Ref.md", b"[[S]]")]);
    drop(app);
    let (external, _) = Vault::open("merge-admission-outside", &[("Far.md", b"far")]);
    fs::create_dir(external.0.join("bin")).unwrap();
    fs::create_dir(v.0.join("sub")).unwrap();
    fs::write(v.0.join("sub/Near.md"), "near").unwrap();
    symlink(&external.0, v.0.join("Linked")).unwrap();
    symlink(external.0.join("bin"), v.0.join(".trash")).unwrap();
    let before = (files(&v.0), files(&external.0));
    let mut app = reopen(&v.0);
    // (source, target): the source outside; the target outside; both inside, the trash outside
    for (source, target) in [("Linked/Far.md", "T.md"), ("S.md", "Linked/Far.md"), ("S.md", "T.md")] {
        assert!(app.core.vault.note(Path::new(source)).is_some() && app.core.vault.note(Path::new(target)).is_some(), "{source} -> {target}");
        app.open(source.into(), false);
        app.merge_into(target.into());
        assert!(app.error.take().is_some(), "{source} -> {target} was not declined");
        assert_eq!((files(&v.0), files(&external.0)), before, "{source} -> {target}");
    }
    // a trash folder that is a link to a folder of the vault is in the vault
    fs::remove_file(v.0.join(".trash")).unwrap();
    symlink("sub", v.0.join(".trash")).unwrap();
    app.open("S.md".into(), false);
    app.merge_into("T.md".into());
    assert!(app.error.is_none(), "{:?}", app.error);
    assert_eq!(fs::read(v.0.join("T.md")).unwrap(), b"target\n\nsource");
    assert_eq!(fs::read(v.0.join("sub/S.md")).unwrap(), b"source");
    assert_eq!(fs::read(v.0.join("Ref.md")).unwrap(), b"[[T]]");
    assert_eq!(files(&external.0), before.1);
    drop(app);
    assert!(reopen(&v.0).error.is_none());
}
