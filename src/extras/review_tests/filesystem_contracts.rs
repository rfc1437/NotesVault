use super::*;

#[test]
fn snapshot_picker_round_trips_original_paths_after_restart_and_deletion() {
    let (v, app) = Vault::open("snapshot-picker-identity", &[]);
    let _cleanup = Vault(app.recovery_dir().unwrap());
    let folder = "長".repeat(45);
    fs::create_dir(v.0.join(&folder)).unwrap();
    let common = "p".repeat(160);
    let paths = [
        format!("{folder}/{common}-a.md"),
        format!("{folder}/{common}-b.md"),
        format!("{folder}/literal%2F.md"),
    ];
    for (i, rel) in paths.iter().enumerate() {
        fs::write(v.0.join(rel), format!("live {i}")).unwrap();
        app.snap_new(rel.as_ref(), format!("saved {i}").as_bytes())
            .unwrap();
    }
    drop(app);
    fs::remove_file(v.0.join(&paths[1])).unwrap();
    let mut app = App::new();
    assert!(app.open_vault(v.0.clone()));
    let mut choices: Vec<String> = app.snapshot_files().into_iter().map(|f| f.label).collect();
    choices.sort();
    let mut expected = paths.to_vec();
    expected.sort();
    assert_eq!(
        choices, expected,
        "picker must identify both long paths, including the deleted note"
    );
    for selected in choices {
        let i = paths.iter().position(|p| p == &selected).unwrap();
        let snapshots = app.snapshots(selected.as_ref());
        assert_eq!(snapshots.len(), 1);
        let text = fs::read_to_string(&snapshots[0].path).unwrap();
        assert_eq!(text, format!("saved {i}"));
        app.restore_snapshot(selected.as_ref(), &text);
        assert_eq!(fs::read_to_string(v.0.join(&selected)).unwrap(), text);
    }
    assert_eq!(fs::read_dir(v.0.join(folder)).unwrap().count(), paths.len());
}

#[cfg(unix)]
#[test]
fn import_advances_over_dangling_links_and_a_late_file_without_recopying_forever() {
    thread_local! { static COPIES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) }; }
    let (v, mut app) = Vault::open("import-collisions", &[("attachment.bin", b"attachment")]);
    app.attach_folder = "assets".into();
    let assets = v.0.join("assets");
    fs::create_dir(&assets).unwrap();
    for name in ["attachment.bin", "attachment 1.bin"] {
        std::os::unix::fs::symlink("missing", assets.join(name)).unwrap();
    }
    COPY_ATTEMPT.set(Some(|to| {
        let n = COPIES.get() + 1;
        COPIES.set(n);
        assert!(
            n <= 2,
            "only the late collision can require a second copy; attempted {to:?} {n} times"
        );
        if n == 1 && !to.is_symlink() {
            fs::write(to, b"late occupant").unwrap();
        }
    }));
    let imported = app.import_file(&v.0.join("attachment.bin")).unwrap();
    COPY_ATTEMPT.set(None);
    assert!((1..=2).contains(&COPIES.get()));
    assert_eq!(fs::read(v.0.join(imported)).unwrap(), b"attachment");
    assert_eq!(
        fs::read(assets.join("attachment 2.bin")).unwrap(),
        b"late occupant"
    );
    assert_eq!(fs::read_dir(&assets).unwrap().count(), 4);
    for name in ["attachment.bin", "attachment 1.bin"] {
        assert_eq!(
            fs::read_link(assets.join(name)).unwrap(),
            Path::new("missing")
        );
    }
}

fn restore_short_write(name: &str, original: &str, snapshot: &str, prefix: usize) {
    let (v, mut app) = Vault::open(
        &format!("restore-short-{name}-{prefix}"),
        &[(name, original.as_bytes())],
    );
    let rel = Path::new(name);
    app.open(rel.into(), false);
    match rel.extension().unwrap().to_str().unwrap() {
        "md" => app.set_text(rel, "my local revision".into()),
        "canvas" => {
            let view = app.canvases.get_mut(rel).unwrap();
            view.doc.extra.insert("local".into(), true.into());
            view.dirty = true;
        }
        "base" => {
            app.bases.get_mut(rel).unwrap().0.edit(|h| {
                h.insert(
                    yaml_rust2::Yaml::String("local".into()),
                    yaml_rust2::Yaml::Boolean(true),
                );
            });
            app.dirty.insert(rel.into(), Instant::now());
        }
        _ => unreachable!(),
    }
    app.add_conflict(rel);
    let pending = app.pending_text(rel).unwrap();
    SHORT_COPY.set(Some(prefix));
    app.restore_snapshot(rel, snapshot);
    assert!(
        SHORT_COPY.take().is_none(),
        "short-write fault never reached restore's writer"
    );
    assert_eq!(
        fs::read_to_string(v.0.join(rel)).unwrap(),
        original,
        "visible document truncated"
    );
    assert_eq!(app.pending_text(rel).as_deref(), Some(pending.as_str()));
    assert!(app.conflicts.contains(&rel.to_path_buf()) && app.error.is_some());
    app.restore_snapshot(rel, snapshot);
    app.flush();
    assert!(app.conflicts.is_empty() && !app.dirty.contains_key(rel));
    drop(app);
    let mut app = App::new();
    assert!(app.open_vault(v.0.clone()));
    assert_eq!(fs::read_to_string(v.0.join(rel)).unwrap(), snapshot);
}

#[test]
fn snapshot_short_write_keeps_markdown_and_conflict() {
    restore_short_write("N.md", "disk version", "snapshot version", 3);
}
#[test]
fn snapshot_short_write_keeps_canvas_and_conflict() {
    restore_short_write("B.canvas", "{}", r#"{"nodes":[],"edges":[]}"#, 5);
}
#[test]
fn snapshot_short_write_keeps_base_and_conflict() {
    restore_short_write("B.base", "views: []", "views: []\nversion: snapshot\n", 7);
}

#[test]
fn snapshot_zero_write_keeps_markdown_and_conflict() {
    restore_short_write("N.md", "disk version", "snapshot version", 0);
}
#[test]
fn snapshot_zero_write_keeps_canvas_and_conflict() {
    restore_short_write("B.canvas", "{}", r#"{"nodes":[],"edges":[]}"#, 0);
}
#[test]
fn snapshot_zero_write_keeps_base_and_conflict() {
    restore_short_write("B.base", "views: []", "views: []\nversion: snapshot\n", 0);
}

type Kind = std::io::ErrorKind;
thread_local! {
    static PUBLIC_SOURCE: std::cell::RefCell<PathBuf> = const { std::cell::RefCell::new(PathBuf::new()) };
}

fn replace_at_unlink(unlink_path: &Path) -> std::io::Result<()> {
    PUBLIC_SOURCE
        .with_borrow(|public| fs::rename(public.with_extension("incoming"), public))
        .unwrap();
    fs::remove_file(unlink_path)
}

fn fallback_move(name: &str, backend: Kind, denied: bool, merge: bool, identical: bool) {
    let original = b"original";
    let latest = if identical {
        original.as_slice()
    } else {
        b"new generation"
    };
    let (v, mut app) = Vault::open(
        name,
        &[("S.md", original), ("T.md", b"target"), ("R.md", b"[[S]]")],
    );
    let source = v.0.join("S.md");
    let incoming = source.with_extension("incoming");
    fs::write(&incoming, latest).unwrap();
    // A second name gives the fixture a stable identity even when both contents are identical.
    let witness = v.0.join("witness");
    fs::hard_link(&incoming, &witness).unwrap();
    PUBLIC_SOURCE.with_borrow_mut(|p| *p = source.clone());
    app.open("S.md".into(), false);
    MOVE_BACKEND.set(Some(backend));
    UNLINK_ACTION.set(Some(if denied {
        |_| Err(Kind::PermissionDenied.into())
    } else {
        replace_at_unlink
    }));
    let moved = if merge {
        app.merge_into("T.md".into());
        fs::read(v.0.join("T.md")).unwrap() == b"target\n\noriginal"
    } else {
        app.to_trash(Path::new("S.md"), None).is_some()
    };
    if !moved {
        assert!(app.error.is_some(), "an incomplete move must be reported");
    }
    let reached_unlink = UNLINK_ACTION.take().is_none();
    assert!(
        MOVE_BACKEND.take().is_none(),
        "test never exercised the requested filesystem fallback"
    );
    if !reached_unlink && !denied && moved && !source.exists() {
        fs::rename(&incoming, &source).unwrap(); // after an indivisible source retirement
    }
    for _ in 0..2 {
        if !denied && (reached_unlink || moved) {
            assert_eq!(
                fs::read(&source).ok().as_deref(),
                Some(latest),
                "later source generation was removed"
            );
            // Observe identity independently of the identity predicate used by production.
            fs::write(&witness, b"subsequent edit through the incoming file").unwrap();
            assert_eq!(
                fs::read(&source).unwrap(),
                b"subsequent edit through the incoming file"
            );
            fs::write(&witness, latest).unwrap();
        } else if source.exists() {
            assert_eq!(fs::read(&source).unwrap(), original);
            assert!(
                !moved,
                "reported completion with original source still in place"
            );
        }
        if moved || (!denied && reached_unlink) {
            assert!(
                fs::read_dir(v.0.join(".trash"))
                    .unwrap()
                    .flatten()
                    .any(|e| fs::read(e.path()).is_ok_and(|b| b == original))
            );
        } else {
            assert_eq!(fs::read(&source).unwrap(), original);
        }
        if merge {
            let (target, reference) = if moved {
                ("target\n\noriginal", "[[T]]")
            } else {
                ("target", "[[S]]")
            };
            assert_eq!(fs::read_to_string(v.0.join("T.md")).unwrap(), target);
            assert_eq!(fs::read_to_string(v.0.join("R.md")).unwrap(), reference);
        }
        drop(app);
        app = App::new();
        assert!(app.open_vault(v.0.clone()));
    }
    if denied && !moved {
        if merge {
            app.open("S.md".into(), false);
            app.merge_into("T.md".into());
            assert_eq!(fs::read(v.0.join("T.md")).unwrap(), b"target\n\noriginal");
            assert_eq!(fs::read(v.0.join("R.md")).unwrap(), b"[[T]]");
        } else {
            let bin = app
                .to_trash(Path::new("S.md"), None)
                .expect("retry after lifting the failure");
            assert_eq!(fs::read(bin).unwrap(), original);
        }
        assert!(!source.exists());
    }
}

macro_rules! fallback_case {
    ($test:ident, $backend:ident, $denied:expr, $merge:expr, $identical:expr) => {
        #[test]
        fn $test() {
            fallback_move(
                stringify!($test),
                Kind::$backend,
                $denied,
                $merge,
                $identical,
            );
        }
    };
}

fallback_case!(
    hard_link_trash_unlink_denied,
    Unsupported,
    true,
    false,
    false
);
fallback_case!(
    hard_link_trash_identical_replacement,
    Unsupported,
    false,
    false,
    true
);
fallback_case!(
    hard_link_trash_different_replacement,
    Unsupported,
    false,
    false,
    false
);
fallback_case!(
    hard_link_merge_unlink_denied,
    Unsupported,
    true,
    true,
    false
);
fallback_case!(
    hard_link_merge_identical_replacement,
    Unsupported,
    false,
    true,
    true
);
fallback_case!(
    hard_link_merge_different_replacement,
    Unsupported,
    false,
    true,
    false
);
fallback_case!(
    cross_volume_trash_unlink_denied,
    CrossesDevices,
    true,
    false,
    false
);
fallback_case!(
    cross_volume_trash_identical_replacement,
    CrossesDevices,
    false,
    false,
    true
);
fallback_case!(
    cross_volume_trash_different_replacement,
    CrossesDevices,
    false,
    false,
    false
);
fallback_case!(
    cross_volume_merge_unlink_denied,
    CrossesDevices,
    true,
    true,
    false
);
fallback_case!(
    cross_volume_merge_identical_replacement,
    CrossesDevices,
    false,
    true,
    true
);
fallback_case!(
    cross_volume_merge_different_replacement,
    CrossesDevices,
    false,
    true,
    false
);

#[test]
fn cross_volume_attachment_copy_has_bounded_heap_and_source_passes() {
    let (v, _) = Vault::open("streaming-copy-budget", &[]);
    let from = v.0.join("attachment.bin");
    let to = v.0.join("published.bin");
    let mut measurements = vec![];
    for size in [2 * 1024 * 1024 + 37, 16 * 1024 * 1024 + 19] {
        let payload: Vec<u8> = (0..size).map(|i| (i % 251) as u8).collect();
        fs::write(&from, &payload).unwrap();
        COPY_BYTES.set(0);
        MAX_COPY_READ.set(0);
        let (control, control_peak) =
            crate::bases::ui::list_regressions::peak_heap_during(|| copy_in(&from, &to));
        control.unwrap();
        assert_eq!(COPY_BYTES.get(), size);
        assert!(MAX_COPY_READ.get() <= 1024 * 1024 && control_peak <= 1024 * 1024);
        assert_eq!(fs::read(&to).unwrap(), payload);
        fs::remove_file(&to).unwrap();

        MOVE_BACKEND.set(Some(Kind::CrossesDevices));
        COPY_BYTES.set(0);
        MAX_COPY_READ.set(0);
        let (result, peak) =
            crate::bases::ui::list_regressions::peak_heap_during(|| move_new(&from, &to));
        result.unwrap();
        assert!(MOVE_BACKEND.take().is_none());
        measurements.push((size, peak, MAX_COPY_READ.get(), COPY_BYTES.get()));
        assert!(!from.exists());
        assert_eq!(fs::read(&to).unwrap(), payload);
        fs::remove_file(&to).unwrap();
    }
    // One copy, with at most one verification pass. A 1 MiB working budget allows large streaming buffers.
    assert!(
        measurements
            .iter()
            .all(|&(size, peak, largest, read)| peak <= 1024 * 1024
                && largest <= 1024 * 1024
                && (size..=2 * size).contains(&read)),
        "(attachment bytes, peak heap growth, largest read, total source bytes read): {measurements:?}"
    );
}

#[test]
fn rename_refuses_a_destination_taken_after_the_check() {
    let (v, mut app) = Vault::open("rename-race", &[("Old.md", b"mine"), ("Dir.md", b"x")]);
    fs::create_dir(v.0.join("Folder")).unwrap();
    fs::write(v.0.join("Folder/In.md"), "inside").unwrap();
    app.rescan();
    BEFORE_RENAME.set(Some(|root| fs::write(root.join("New.md"), "theirs").unwrap()));
    app.rename("Old.md".into(), "New".into());
    assert_eq!(fs::read(v.0.join("New.md")).unwrap(), b"theirs");
    assert_eq!(fs::read(v.0.join("Old.md")).unwrap(), b"mine");
    assert!(app.error.take().is_some());
    // a folder, moved onto a place that a folder took meanwhile
    BEFORE_RENAME.set(Some(|root| fs::create_dir(root.join("Taken")).unwrap()));
    app.relocate(Path::new("Folder"), Path::new("Taken"));
    assert_eq!(fs::read(v.0.join("Folder/In.md")).unwrap(), b"inside");
    assert_eq!(fs::read_dir(v.0.join("Taken")).unwrap().count(), 0);
    assert!(app.error.is_some());
}

#[test]
fn failed_snapshot_prunes_nothing() {
    let (_v, mut app) = Vault::open("snapshot-prune", &[("N.md", b"note")]);
    let _cleanup = Vault(app.recovery_dir().unwrap());
    app.shot = None;
    let old = app.snap_dir(Path::new("N.md")).unwrap().join("1.md");
    fs::create_dir_all(old.parent().unwrap()).unwrap();
    fs::write(&old, "old").unwrap();
    SHORT_COPY.set(Some(0));
    app.snapshot(Path::new("N.md"), "new");
    assert!(SHORT_COPY.take().is_none(), "the fault never reached the snapshot's writer");
    assert_eq!(fs::read(&old).unwrap(), b"old");
    assert_eq!(app.snapshots(Path::new("N.md")).len(), 1);
    app.snapshot(Path::new("N.md"), "new"); // kept this time: now the old one may go
    assert!(!old.exists());
    assert_eq!(app.snapshots(Path::new("N.md")).len(), 1);
}

#[test]
fn create_leaves_no_file_when_the_write_is_cut_short() {
    let (v, mut app) = Vault::open("create-short", &[]);
    SHORT_COPY.set(Some(2));
    app.create("Sub/N.md".into(), "whole body");
    assert!(app.error.take().is_some());
    assert_eq!(fs::read_dir(v.0.join("Sub")).unwrap().count(), 0);
    app.create("Sub/N.md".into(), "whole body");
    assert!(app.error.is_none());
    assert_eq!(fs::read(v.0.join("Sub/N.md")).unwrap(), b"whole body");
    app.create("Sub/N.md".into(), "another");
    assert!(app.error.is_some());
    assert_eq!(fs::read(v.0.join("Sub/N.md")).unwrap(), b"whole body");
}

#[test]
fn failed_export_keeps_the_file_that_was_there() {
    let (v, mut app) = Vault::open("export-short", &[]);
    let out = v.0.join("out.csv");
    fs::write(&out, "previous export").unwrap();
    SHORT_COPY.set(Some(3));
    app.export(&out, b"a,b\n1,2\n");
    assert_eq!(fs::read(&out).unwrap(), b"previous export");
    assert!(app.error.take().is_some());
    let left: Vec<_> = fs::read_dir(&v.0).unwrap().flatten().map(|e| e.file_name()).collect();
    assert!(!left.iter().any(|n| n.to_string_lossy().ends_with(".tmp")), "{left:?}");
    app.export(&out, b"a,b\n1,2\n");
    assert_eq!(fs::read(&out).unwrap(), b"a,b\n1,2\n");
    assert!(app.error.is_none());
}

#[cfg(unix)]
#[test]
fn export_writes_through_links_and_keeps_permissions_and_read_only_files() {
    use std::os::unix::fs::{symlink, PermissionsExt as _};
    let (v, mut app) = Vault::open("export-existing", &[]);
    let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
    let (private, link, locked, dangling) = (v.0.join("private.csv"), v.0.join("link.csv"), v.0.join("locked.csv"), v.0.join("dangling.csv"));
    fs::create_dir(v.0.join("real")).unwrap();
    fs::write(&private, "old").unwrap();
    fs::set_permissions(&private, fs::Permissions::from_mode(0o600)).unwrap();
    symlink("private.csv", v.0.join("inner.csv")).unwrap();
    symlink("inner.csv", &link).unwrap(); // a link to a link, both relative

    app.export(&link, b"new");
    assert!(app.error.is_none(), "{:?}", app.error);
    assert!(fs::symlink_metadata(&link).unwrap().file_type().is_symlink());
    assert!(fs::symlink_metadata(v.0.join("inner.csv")).unwrap().file_type().is_symlink());
    assert_eq!(fs::read(&private).unwrap(), b"new");
    assert_eq!(mode(&private), 0o600);

    // cut short: the private file is as it was, and no copy of the bytes is left behind
    SHORT_COPY.set(Some(2));
    app.export(&link, b"secret");
    assert!(app.error.take().is_some());
    assert_eq!((fs::read(&private).unwrap(), mode(&private)), (b"new".to_vec(), 0o600));
    assert!(!fs::read_dir(&v.0).unwrap().flatten().any(|e| e.file_name().to_string_lossy().ends_with(".tmp")));

    fs::write(&locked, "kept").unwrap();
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o444)).unwrap();
    app.export(&locked, b"new");
    assert!(app.error.take().is_some());
    assert_eq!((fs::read(&locked).unwrap(), mode(&locked)), (b"kept".to_vec(), 0o444));

    // a link that leads nowhere yet: the file appears where it points
    symlink("real/made.csv", &dangling).unwrap();
    app.export(&dangling, b"made");
    assert!(app.error.is_none(), "{:?}", app.error);
    assert!(fs::symlink_metadata(&dangling).unwrap().file_type().is_symlink());
    assert_eq!(fs::read(v.0.join("real/made.csv")).unwrap(), b"made");

    symlink("loop.csv", v.0.join("loop.csv")).unwrap();
    app.export(&v.0.join("loop.csv"), b"x");
    assert!(app.error.is_some());
}

#[cfg(unix)]
#[test]
fn rename_moves_a_link_as_a_link() {
    let (v, mut app) = Vault::open("rename-link", &[("Target.md", b"target")]);
    std::os::unix::fs::symlink("Target.md", v.0.join("Link.md")).unwrap();
    app.rescan();
    app.rename("Link.md".into(), "Moved".into());
    assert!(app.error.is_none(), "{:?}", app.error);
    assert_eq!(fs::read_link(v.0.join("Moved.md")).unwrap(), Path::new("Target.md"));
    assert!(fs::symlink_metadata(v.0.join("Link.md")).is_err());
    assert_eq!(fs::read(v.0.join("Target.md")).unwrap(), b"target");
}
