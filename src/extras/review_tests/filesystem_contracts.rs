use super::*;

#[test]
fn snapshot_picker_round_trips_original_paths_after_restart_and_deletion() {
    let (v, app) = Vault::open("snapshot-picker-identity", &[]);
    let _cleanup = Vault(app.core.vault.recovery_dir().unwrap());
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
        app.core
            .vault
            .snap_new(rel.as_ref(), format!("saved {i}").as_bytes())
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
        let snapshots = app.core.vault.snapshots(selected.as_ref());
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
    app.core.vault.config.attach_folder = "assets".into();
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
            app.core
                .vault
                .dirty_mut()
                .insert(rel.into(), Instant::now());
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
    assert!(app.core.vault.conflicts().contains(&rel.to_path_buf()) && app.error.is_some());
    app.restore_snapshot(rel, snapshot);
    app.flush();
    assert!(app.core.vault.conflicts().is_empty() && !app.core.vault.dirty().contains_key(rel));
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
/// Where a move is two steps (no step that moves without replacing, or another file
/// system), a note still goes to the trash whole.
#[test]
fn trash_works_where_a_move_is_two_steps() {
    for backend in [Kind::Unsupported, Kind::CrossesDevices] {
        let (v, mut app) = Vault::open(&format!("two-step-{backend:?}"), &[("S.md", b"original")]);
        MOVE_BACKEND.set(Some(backend));
        let bin = app.trash_at(Path::new("S.md")).expect("trashed");
        assert!(
            MOVE_BACKEND.take().is_none(),
            "{backend:?}: the move was never tried"
        );
        assert!(!v.0.join("S.md").exists(), "{backend:?}");
        assert_eq!(fs::read(bin).unwrap(), b"original", "{backend:?}");
    }
}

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
    BEFORE_RENAME.set(Some(|root| {
        fs::write(root.join("New.md"), "theirs").unwrap()
    }));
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
    let _cleanup = Vault(app.core.vault.recovery_dir().unwrap());
    app.shot = None;
    let old = app
        .core
        .vault
        .snap_dir(Path::new("N.md"))
        .unwrap()
        .join("1.md");
    fs::create_dir_all(old.parent().unwrap()).unwrap();
    fs::write(&old, "old").unwrap();
    SHORT_COPY.set(Some(0));
    app.core.vault.snapshot(Path::new("N.md"), "new");
    assert!(
        SHORT_COPY.take().is_none(),
        "the fault never reached the snapshot's writer"
    );
    assert_eq!(fs::read(&old).unwrap(), b"old");
    assert_eq!(app.core.vault.snapshots(Path::new("N.md")).len(), 1);
    app.core.vault.snapshot(Path::new("N.md"), "new"); // kept this time: now the old one may go
    assert!(!old.exists());
    assert_eq!(app.core.vault.snapshots(Path::new("N.md")).len(), 1);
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
    let left: Vec<_> = fs::read_dir(&v.0)
        .unwrap()
        .flatten()
        .map(|e| e.file_name())
        .collect();
    assert!(
        !left.iter().any(|n| n.to_string_lossy().ends_with(".tmp")),
        "{left:?}"
    );
    app.export(&out, b"a,b\n1,2\n");
    assert_eq!(fs::read(&out).unwrap(), b"a,b\n1,2\n");
    assert!(app.error.is_none());
}

#[cfg(unix)]
#[test]
fn export_writes_through_links_and_keeps_permissions_and_read_only_files() {
    use std::os::unix::fs::{PermissionsExt as _, symlink};
    let (v, mut app) = Vault::open("export-existing", &[]);
    let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
    let (private, link, locked, dangling) = (
        v.0.join("private.csv"),
        v.0.join("link.csv"),
        v.0.join("locked.csv"),
        v.0.join("dangling.csv"),
    );
    fs::create_dir(v.0.join("real")).unwrap();
    fs::write(&private, "old").unwrap();
    fs::set_permissions(&private, fs::Permissions::from_mode(0o600)).unwrap();
    symlink("private.csv", v.0.join("inner.csv")).unwrap();
    symlink("inner.csv", &link).unwrap(); // a link to a link, both relative

    app.export(&link, b"new");
    assert!(app.error.is_none(), "{:?}", app.error);
    assert!(
        fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink()
    );
    assert!(
        fs::symlink_metadata(v.0.join("inner.csv"))
            .unwrap()
            .file_type()
            .is_symlink()
    );
    assert_eq!(fs::read(&private).unwrap(), b"new");
    assert_eq!(mode(&private), 0o600);

    // cut short: the private file is as it was, and no copy of the bytes is left behind
    SHORT_COPY.set(Some(2));
    app.export(&link, b"secret");
    assert!(app.error.take().is_some());
    assert_eq!(
        (fs::read(&private).unwrap(), mode(&private)),
        (b"new".to_vec(), 0o600)
    );
    assert!(
        !fs::read_dir(&v.0)
            .unwrap()
            .flatten()
            .any(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
    );

    fs::write(&locked, "kept").unwrap();
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o444)).unwrap();
    app.export(&locked, b"new");
    assert!(app.error.take().is_some());
    assert_eq!(
        (fs::read(&locked).unwrap(), mode(&locked)),
        (b"kept".to_vec(), 0o444)
    );

    // a link that leads nowhere yet: the file appears where it points
    symlink("real/made.csv", &dangling).unwrap();
    app.export(&dangling, b"made");
    assert!(app.error.is_none(), "{:?}", app.error);
    assert!(
        fs::symlink_metadata(&dangling)
            .unwrap()
            .file_type()
            .is_symlink()
    );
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
    assert_eq!(
        fs::read_link(v.0.join("Moved.md")).unwrap(),
        Path::new("Target.md")
    );
    assert!(fs::symlink_metadata(v.0.join("Link.md")).is_err());
    assert_eq!(fs::read(v.0.join("Target.md")).unwrap(), b"target");
}

#[cfg(unix)]
fn mode(path: &Path) -> u32 {
    use std::os::unix::fs::PermissionsExt as _;
    fs::metadata(path).unwrap().permissions().mode() & 0o7777
}

#[cfg(unix)]
fn chmod(path: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt as _;
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

// Our own temporary files and retirement folders: none may outlive a move, done or undone.
#[cfg(unix)]
fn leftovers(dir: &Path) -> Vec<PathBuf> {
    fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.file_name().unwrap().to_string_lossy().starts_with(".nv-"))
        .collect()
}

// Audit 3: a copy is as closed as its source before its first byte is written and when it
// takes its name; where it cannot be, nothing is left of it and the source stays.
#[cfg(unix)]
#[test]
fn copied_moves_keep_restrictive_permissions() {
    use std::io::ErrorKind as Kind;
    let (v, mut app) = Vault::open(
        "copy-permissions",
        &[
            ("Private.md", b"private"),
            ("Locked.md", b"locked"),
            ("Secret.md", b"secret"),
            ("Open.md", b"open"),
        ],
    );
    let at = |name: &str| v.0.join(name);
    chmod(&at("Private.md"), 0o640);
    chmod(&at("Locked.md"), 0o440); // read-only
    COPY_ATTEMPT.set(Some(|to| {
        let source = to
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join(to.file_name().unwrap());
        let staged = leftovers(to.parent().unwrap());
        assert_eq!(staged.len(), 1, "{staged:?}");
        // staged, still empty, and already no more open than the source
        assert_eq!(
            (fs::metadata(&staged[0]).unwrap().len(), mode(&staged[0])),
            (0, mode(&source))
        );
        // closed further while the bytes are copied
        chmod(&source, mode(&source) & 0o700);
    }));
    for (name, closed) in [("Private.md", 0o600), ("Locked.md", 0o400)] {
        MOVE_BACKEND.set(Some(Kind::CrossesDevices));
        app.trash(name.into());
        assert!(
            MOVE_BACKEND.take().is_none() && app.error.is_none(),
            "{name}: {:?}",
            app.error
        );
        let binned = at(".trash").join(name);
        assert_eq!(mode(&binned), closed, "{name}");
        assert_eq!(
            fs::read(&binned).unwrap(),
            name.strip_suffix(".md").unwrap().to_lowercase().as_bytes()
        );
        assert!(!at(name).exists());
    }
    COPY_ATTEMPT.set(None);
    // a plain copy as well
    copy_in(&at(".trash/Private.md"), &at("copy")).unwrap();
    assert_eq!(mode(&at("copy")), 0o600);

    // a file system that sets no permissions: the private note is not copied there
    chmod(&at("Secret.md"), 0o600);
    DENY_COPY_MODE.set(true);
    MOVE_BACKEND.set(Some(Kind::CrossesDevices));
    app.trash("Secret.md".into());
    assert!(MOVE_BACKEND.take().is_none() && app.error.take().is_some());
    assert_eq!(
        (fs::read(at("Secret.md")).unwrap(), mode(&at("Secret.md"))),
        (b"secret".to_vec(), 0o600)
    );
    assert!(!at(".trash/Secret.md").exists() && leftovers(&at(".trash")).is_empty());
    // one that everyone may read and write anyway loses nothing there
    chmod(&at("Open.md"), 0o666);
    MOVE_BACKEND.set(Some(Kind::CrossesDevices));
    app.trash("Open.md".into());
    DENY_COPY_MODE.set(false);
    assert!(
        app.error.is_none() && !at("Open.md").exists(),
        "{:?}",
        app.error
    );
    assert_eq!(fs::read(at(".trash/Open.md")).unwrap(), b"open");

    // What is staged is its owner's alone from the step that makes it, before any
    // permissions are given to it: the file of a copy or a save.
    // What is published has the permissions it is meant to have.
    let (staged, file) = temp_beside(&at("staged"), true).unwrap();
    assert_eq!(mode(&staged) & 0o077, 0);
    drop(file);
    fs::remove_file(staged).unwrap();
    fs::write(at("Diary.md"), "diary").unwrap();
    fs::write(at("Plain.md"), "plain").unwrap();
    fs::write(at("Into.md"), "into").unwrap();
    chmod(&at("Diary.md"), 0o600);
    chmod(&at("Into.md"), 0o640);
    let usual = mode(&at("Plain.md"));
    app.rescan();
    for (name, kept) in [("Diary.md", 0o600), ("Plain.md", usual)] {
        assert!(
            app.write_vault(Path::new(name), "edited"),
            "{:?}",
            app.error
        );
        assert_eq!(
            (fs::read(at(name)).unwrap(), mode(&at(name))),
            (b"edited".to_vec(), kept),
            "{name}"
        );
    }
    app.rescan();
    app.open("Diary.md".into(), false);
    app.merge_into("Into.md".into());
    assert!(app.error.is_none(), "{:?}", app.error);
    assert_eq!(
        (fs::read(at("Into.md")).unwrap(), mode(&at("Into.md"))),
        (b"into\n\nedited".to_vec(), 0o640)
    );
    assert_eq!(mode(&at(".trash/Diary.md")), 0o600);

    // after a restart, and asked again where permissions can be set
    drop(app);
    let mut app = super::merge_and_trash::reopen(&v.0);
    assert!(app.error.is_none(), "{:?}", app.error);
    MOVE_BACKEND.set(Some(Kind::CrossesDevices));
    app.trash("Secret.md".into());
    assert!(
        app.error.is_none() && !at("Secret.md").exists(),
        "{:?}",
        app.error
    );
    assert_eq!(
        (
            fs::read(at(".trash/Secret.md")).unwrap(),
            mode(&at(".trash/Secret.md"))
        ),
        (b"secret".to_vec(), 0o600)
    );
}
