//! Snapshots stay with the very file they were made of, and new files replace nothing.
use super::*;

/// Click through the recovery page: the snapshot `ts` of the picker line `id`, and Restore.
pub(super) fn restore_in_picker(app: &mut App, id: &str, ts: i64) {
    app.recovery_sel = chosen(app, id, ts);
    let ctx = egui::Context::default();
    assert!(click_label(&ctx, i18n::tr("Restore"), |ui| app
        .recovery_ui(ui, &md::pal(false))));
}

pub(super) fn entry<'a>(files: &'a [SnapEntry], label: &str) -> &'a SnapEntry {
    files
        .iter()
        .find(|f| f.label == label)
        .unwrap_or_else(|| panic!("no picker line {label:?} in {files:?}"))
}

/// A vault with a file named `A\B.md` next to a folder `A` with `B.md` in it.
#[cfg(unix)]
fn twins(name: &str) -> (Vault, App, [PathBuf; 2]) {
    let (v, app) = Vault::open(name, &[("A\\B.md", b"name live")]);
    fs::create_dir(v.0.join("A")).unwrap();
    fs::write(v.0.join("A/B.md"), "nested live").unwrap();
    (v, app, [PathBuf::from("A\\B.md"), PathBuf::from("A/B.md")])
}

#[cfg(unix)]
#[test]
fn backslash_name_and_nested_path_have_their_own_snapshots() {
    let (v, app, [name, nested]) = twins("snap-twins");
    let _cleanup = Vault(app.core.vault.recovery_dir().unwrap());
    SNAP_SECOND.set(Some(100));
    app.core.vault.snap_new(&name, b"name saved").unwrap();
    app.core.vault.snap_new(&nested, b"nested saved").unwrap();
    SNAP_SECOND.set(None);
    assert_ne!(
        app.core.vault.snap_dir(&name),
        app.core.vault.snap_dir(&nested)
    );
    drop(app);

    // after a restart the picker tells them apart, by name and by where they restore
    let mut app = App::new();
    assert!(app.open_vault(v.0.clone()));
    *app.core.vault.watch_mut() = None;
    let files = app.snapshot_files();
    assert_eq!(files.len(), 2, "{files:?}");
    for (rel, label, saved) in [
        (&name, "A\\B.md", "name saved"),
        (&nested, "A/B.md", "nested saved"),
    ] {
        let line = entry(&files, label);
        assert!(!line.legacy);
        assert_eq!(line.dests, std::slice::from_ref(rel));
        let snaps = app.core.vault.snapshots(rel);
        assert_eq!(snaps.len(), 1);
        assert_eq!(fs::read_to_string(&snaps[0].path).unwrap(), saved);
    }

    // each Restore reaches its own file and leaves the other one alone
    restore_in_picker(&mut app, &entry(&files, "A\\B.md").id, 100);
    assert_eq!(fs::read_to_string(v.0.join(&name)).unwrap(), "name saved");
    assert_eq!(
        fs::read_to_string(v.0.join(&nested)).unwrap(),
        "nested live"
    );
    restore_in_picker(&mut app, &entry(&files, "A/B.md").id, 100);
    assert_eq!(
        fs::read_to_string(v.0.join(&nested)).unwrap(),
        "nested saved"
    );
    assert_eq!(fs::read_to_string(v.0.join(&name)).unwrap(), "name saved");
}

#[cfg(unix)]
#[test]
fn legacy_snapshot_is_restored_only_where_the_user_chose() {
    let (v, mut app, [name, nested]) = twins("snap-legacy-choice");
    app.rescan();
    let root = app.core.vault.recovery_dir().unwrap();
    let _cleanup = Vault(root.clone());
    // as an earlier version kept it: one folder for both paths
    let old = root.join("A%2FB.md");
    fs::create_dir_all(&old).unwrap();
    fs::write(old.join("100.md"), "old text").unwrap();

    let files = app.snapshot_files();
    assert_eq!(files.len(), 1, "{files:?}");
    let line = files[0].clone();
    assert!(line.legacy && line.id == "A%2FB.md", "{line:?}");
    let mut dests = line.dests.clone();
    dests.sort();
    assert_eq!(dests, [nested.clone(), name.clone()]);
    // it is taken for neither note
    assert!(
        app.core.vault.snapshots(&name).is_empty() && app.core.vault.snapshots(&nested).is_empty()
    );

    // no destination, no restore
    restore_in_picker(&mut app, &line.id, 100);
    assert_eq!(fs::read_to_string(v.0.join(&name)).unwrap(), "name live");
    assert_eq!(
        fs::read_to_string(v.0.join(&nested)).unwrap(),
        "nested live"
    );

    // a destination chosen for another folder is none for this one
    app.recovery_dest = Some(("Other%2FB.md".into(), nested.clone()));
    restore_in_picker(&mut app, &line.id, 100);
    assert_eq!(
        fs::read_to_string(v.0.join(&nested)).unwrap(),
        "nested live"
    );

    // chosen in the page: the file with the `\` in its name
    let ctx = egui::Context::default();
    app.recovery_sel = chosen(&app, &line.id, 100);
    assert!(click_label(&ctx, i18n::tr("Choose a file…"), |ui| app
        .recovery_ui(ui, &md::pal(false))));
    assert!(click_label(&ctx, "A\\B.md", |ui| app.recovery_ui(ui, &md::pal(false))));
    assert_eq!(app.recovery_dest, Some((line.id.clone(), name.clone())));
    assert!(click_label(&ctx, i18n::tr("Restore"), |ui| app
        .recovery_ui(ui, &md::pal(false))));
    assert_eq!(fs::read_to_string(v.0.join(&name)).unwrap(), "old text");
    assert_eq!(
        fs::read_to_string(v.0.join(&nested)).unwrap(),
        "nested live"
    );

    // the old snapshot is still there, and new ones do not join it
    SNAP_SECOND.set(Some(200));
    app.core.vault.snap_new(&nested, b"nested saved").unwrap();
    SNAP_SECOND.set(None);
    assert_eq!(fs::read_dir(&old).unwrap().count(), 1);
    *app.snap_list.borrow_mut() = None;
    let files = app.snapshot_files();
    assert_eq!(files.len(), 2, "{files:?}");
    assert_eq!(entry(&files, "A/B.md").dests, [nested]);
    assert!(files.contains(&line), "{line:?} not in {files:?}");
}

#[test]
fn old_snapshots_of_a_plain_name_restore_as_before() {
    let (v, mut app) = Vault::open(
        "snap-legacy-plain",
        &[("N.md", b"live"), ("50%.md", b"live")],
    );
    let root = app.core.vault.recovery_dir().unwrap();
    let _cleanup = Vault(root.clone());
    for folder in ["N.md", "50%25.md"] {
        fs::create_dir_all(root.join(folder)).unwrap();
        fs::write(root.join(folder).join("100.md"), format!("old {folder}")).unwrap();
    }
    // a folder that names a way out of the vault is never restored there
    fs::create_dir_all(root.join("..%2Fout.md")).unwrap();
    fs::write(root.join("..%2Fout.md/100.md"), "out").unwrap();

    let files = app.snapshot_files();
    // (where `\` can stand in a name, it can still be a file of that name in the vault)
    let out: Vec<_> = files
        .iter()
        .filter(|f| f.legacy)
        .flat_map(|f| f.dests.clone())
        .collect();
    assert_eq!(
        out,
        if cfg!(unix) {
            vec![PathBuf::from("..\\out.md")]
        } else {
            vec![]
        }
    );
    assert_eq!(files.iter().filter(|f| !f.legacy).count(), 2, "{files:?}");
    for (rel, folder) in [("N.md", "N.md"), ("50%.md", "50%25.md")] {
        let line = entry(&files, rel);
        assert!(!line.legacy);
        assert_eq!(app.core.vault.snapshots(Path::new(rel)).len(), 1);
        restore_in_picker(&mut app, &line.id, 100);
        assert_eq!(
            fs::read_to_string(v.0.join(rel)).unwrap(),
            format!("old {folder}")
        );
    }
    assert!(!v.0.parent().unwrap().join("out.md").exists());
}

#[cfg(unix)]
#[test]
fn names_that_are_no_text_keep_their_bytes() {
    use std::os::unix::ffi::OsStrExt as _;
    let raw = |bytes: &[u8]| PathBuf::from(std::ffi::OsStr::from_bytes(bytes));
    let rels = [
        raw(b"x\xff.md"),
        raw(b"x\xfe.md"),
        raw("x\u{FFFD}.md".as_bytes()),
        raw(b"D/x\xff.md"),
        raw(b"D\\x\xff.md"),
    ];
    let (_v, app) = Vault::open("snap-bytes", &[]);
    let root = app.core.vault.recovery_dir().unwrap();
    let _cleanup = Vault(root.clone());
    for (i, rel) in rels.iter().enumerate() {
        let name = snap_name(rel);
        assert!(name.is_ascii(), "{name}");
        assert_eq!(snap_rel(&name).as_ref(), Some(rel));
        app.core
            .vault
            .snap_new(rel, format!("saved {i}").as_bytes())
            .unwrap();
    }
    // what an earlier version made of all three `x` names
    fs::create_dir_all(root.join("x\u{FFFD}.md")).unwrap();
    fs::write(root.join("x\u{FFFD}.md/100.md"), "old").unwrap();

    let files = app.snapshot_files();
    assert_eq!(files.len(), rels.len() + 1, "{files:?}");
    for (i, rel) in rels.iter().enumerate() {
        let line = files
            .iter()
            .find(|f| f.dests == [rel.clone()] && !f.legacy)
            .unwrap();
        assert_eq!(line.id, snap_name(rel));
        let snaps = app.core.vault.snapshots(rel);
        assert_eq!(snaps.len(), 1);
        assert_eq!(
            fs::read_to_string(&snaps[0].path).unwrap(),
            format!("saved {i}")
        );
    }
    let old = files.iter().find(|f| f.legacy).unwrap();
    assert_eq!(
        (old.id.as_str(), &old.dests),
        ("x\u{FFFD}.md", &vec![rels[2].clone()])
    );
}

/// Unsaved edits of both files lose their folder; quitting keeps each with the snapshots of
/// its own file, and the picker gives each back to that file.
#[cfg(unix)]
#[test]
fn drafts_of_twin_paths_are_kept_and_restored_apart() {
    let (v, mut app) = Vault::open("snap-draft-twins", &[]);
    let _cleanup = Vault(app.core.vault.recovery_dir().unwrap());
    let (name, nested) = (PathBuf::from("Dir/A\\B.md"), PathBuf::from("Dir/A/B.md"));
    let make = |text: [&str; 2]| {
        fs::create_dir_all(v.0.join("Dir/A")).unwrap();
        fs::write(v.0.join(&name), text[0]).unwrap();
        fs::write(v.0.join(&nested), text[1]).unwrap();
    };
    make(["name live", "nested live"]);
    app.rescan();
    app.open(name.clone(), false);
    app.open(nested.clone(), true);
    app.set_text(&name, "name typed".into());
    app.set_text(&nested, "nested typed".into());
    fs::remove_dir_all(v.0.join("Dir")).unwrap();
    app.rescan();
    app.flush();
    assert!(
        app.core.vault.dirty().contains_key(&name) && app.core.vault.dirty().contains_key(&nested)
    );
    SNAP_SECOND.set(Some(100));
    assert!(app.stash_draft());
    SNAP_SECOND.set(None);
    app.error = None;

    let files = app.snapshot_files();
    assert_eq!(files.len(), 2, "{files:?}");
    make(["name later", "nested later"]);
    app.rescan();
    for (rel, label, typed, other) in [
        (&name, "Dir/A\\B.md", "name typed", "nested later"),
        (&nested, "Dir/A/B.md", "nested typed", "name typed"),
    ] {
        let line = entry(&files, label);
        assert_eq!((line.legacy, &line.dests), (false, &vec![rel.clone()]));
        restore_in_picker(&mut app, &line.id, 100);
        assert_eq!(fs::read_to_string(v.0.join(rel)).unwrap(), typed);
        let twin = if rel == &name { &nested } else { &name };
        assert_eq!(fs::read_to_string(v.0.join(twin)).unwrap(), other);
    }
}

fn picture() -> egui::ColorImage {
    egui::ColorImage::filled([2, 2], egui::Color32::RED)
}

fn at_half_past_ten() {
    TEST_NOW.with(|n| *n.borrow_mut() = Some("2026-11-28T10:30:00[UTC]".parse().unwrap()));
}

#[test]
fn pasted_picture_takes_the_next_name_when_one_is_taken_at_the_last_moment() {
    let (v, mut app) = Vault::open("paste-collision", &[("N.md", b"n")]);
    app.core.vault.config.attach_folder = "assets".into();
    let assets = v.0.join("assets");
    fs::create_dir(&assets).unwrap();
    let base = "Pasted image 2026-11-28 10.30";
    fs::write(assets.join(format!("{base}.png")), "there before").unwrap();
    at_half_past_ten();
    // another program takes the next name while the picture is on its way there
    BEFORE_NEW_FILE.set(Some(|to| {
        if to
            .file_name()
            .is_some_and(|n| n.to_string_lossy().ends_with("10.30 1.png"))
        {
            fs::write(to, "there first").unwrap();
        }
    }));
    let rel = app.save_pasted(&picture());
    BEFORE_NEW_FILE.set(None);
    TEST_NOW.with(|n| *n.borrow_mut() = None);

    assert_eq!(rel, Some(PathBuf::from(format!("assets/{base} 2.png"))));
    assert!(app.error.is_none());
    assert_eq!(
        fs::read(assets.join(format!("{base}.png"))).unwrap(),
        b"there before"
    );
    assert_eq!(
        fs::read(assets.join(format!("{base} 1.png"))).unwrap(),
        b"there first"
    );
    let png = fs::read(assets.join(format!("{base} 2.png"))).unwrap();
    assert_eq!(png, sys::png_bytes(&picture()).unwrap());
    assert!(png.starts_with(b"\x89PNG"));
    assert_eq!(
        fs::read_dir(&assets).unwrap().count(),
        3,
        "nothing else is left in the folder"
    );
}

#[test]
fn pasted_picture_that_cannot_be_saved_is_reported_and_leaves_no_file() {
    let (v, mut app) = Vault::open(
        "paste-failure",
        &[("N.md", b"n"), ("taken", b"a file, not a folder")],
    );
    at_half_past_ten();

    // the disk is full after three bytes
    SHORT_COPY.set(Some(3));
    assert_eq!(app.save_pasted(&picture()), None);
    let told = app.error.take().expect("the user is told");
    assert!(
        told.0
            .starts_with(i18n::tr("The pasted picture could not be saved.")),
        "{}",
        told.0
    );
    assert_eq!(
        fs::read_dir(&v.0).unwrap().count(),
        2,
        "no part of a picture is left"
    );

    // the attachment folder cannot be made
    app.core.vault.config.attach_folder = "taken".into();
    assert_eq!(app.save_pasted(&picture()), None);
    assert!(app.error.take().is_some());
    assert_eq!(
        fs::read(v.0.join("taken")).unwrap(),
        b"a file, not a folder"
    );
    assert_eq!(fs::read_dir(&v.0).unwrap().count(), 2);

    // and the next one is saved again
    app.core.vault.config.attach_folder = String::new();
    let rel = app.save_pasted(&picture()).unwrap();
    TEST_NOW.with(|n| *n.borrow_mut() = None);
    assert_eq!(
        fs::read(v.0.join(rel)).unwrap(),
        sys::png_bytes(&picture()).unwrap()
    );
    assert!(app.error.is_none());
}

#[test]
fn welcome_note_leaves_a_file_that_got_there_first() {
    let (v, app) = Vault::open("welcome-race", &[]);
    // an empty vault gets the whole note
    assert_eq!(
        fs::read_to_string(v.0.join("Welcome.md")).unwrap(),
        demo::WELCOME
    );
    assert_eq!(fs::read_dir(&v.0).unwrap().count(), 1);
    assert_eq!(app.current(), Some(PathBuf::from("Welcome.md")));
    drop(app);

    // empty when looked at, but a sync program writes its own Welcome.md before ours is there
    fs::remove_file(v.0.join("Welcome.md")).unwrap();
    BEFORE_NEW_FILE.set(Some(|to| fs::write(to, "synced from elsewhere").unwrap()));
    let mut app = App::new();
    assert!(app.open_vault(v.0.clone()));
    assert!(BEFORE_NEW_FILE.take().is_some());
    assert_eq!(
        fs::read_to_string(v.0.join("Welcome.md")).unwrap(),
        "synced from elsewhere"
    );
    assert_eq!(
        fs::read_dir(&v.0).unwrap().count(),
        1,
        "nothing of ours is left next to it"
    );
    // that file is the note that opens
    assert_eq!(app.current(), Some(PathBuf::from("Welcome.md")));
    assert_eq!(
        app.core.vault.note(Path::new("Welcome.md")).unwrap().text,
        "synced from elsewhere"
    );
    drop(app);

    // a vault that holds anything gets no welcome note
    fs::rename(v.0.join("Welcome.md"), v.0.join("Other.md")).unwrap();
    let mut app = App::new();
    assert!(app.open_vault(v.0.clone()));
    assert!(!v.0.join("Welcome.md").exists());
}
