//! The sandbox keeps what the user wrote, a screenshot run has a sample vault of its own, and
//! only what the snapshot writer made is a snapshot.
use super::{
    recovery_identity::{entry, restore_in_picker},
    *,
};

/// A folder for the sandbox of one test, in place of the developer's own.
fn sandbox(name: &str) -> Vault {
    let dir =
        Vault(notes_core::test_hooks::TestDir::named(&format!("nv-review-{name}")).handed_over());
    SANDBOX_DIR.set(Some(dir.0.clone()));
    dir
}

fn open_sandbox(app: &mut App) {
    app.menu_command("sandbox", &egui::Context::default(), &mut vec![]);
    *app.core.vault.watch_mut() = None;
}

fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[test]
fn sandbox_opened_again_keeps_what_the_user_wrote() {
    let dir = sandbox("sandbox-again");
    let outside = Vault(dir.0.with_extension("outside"));
    fs::create_dir(&outside.0).unwrap();
    fs::write(outside.0.join("kept.md"), "outside").unwrap();
    let mut app = App::new();
    open_sandbox(&mut app);
    assert_eq!(app.core.vault.root.as_deref(), Some(&*dir.0));
    assert_eq!(
        fs::read_to_string(dir.0.join("Welcome.md")).unwrap(),
        demo::WELCOME
    );
    let ideas = fs::read_to_string(dir.0.join("Ideas.md")).unwrap();
    let before = names(&dir.0);

    // the user works in it: an edit, a file of their own, a sample thrown away
    fs::write(dir.0.join("Welcome.md"), "mine").unwrap();
    fs::write(dir.0.join("Own.md"), "own").unwrap();
    fs::write(dir.0.join("Projects/Garden planner.md"), "").unwrap(); // emptied, not missing
    fs::remove_file(dir.0.join("Ideas.md")).unwrap();
    #[cfg(unix)]
    {
        // names that lead elsewhere: a folder, a file that is there, a file that is not
        fs::remove_dir_all(dir.0.join("Notes")).unwrap();
        std::os::unix::fs::symlink(&outside.0, dir.0.join("Notes")).unwrap();
        for (sample, target) in [("Goals.md", "kept.md"), ("Recipes.md", "absent.md")] {
            fs::remove_file(dir.0.join(sample)).unwrap();
            std::os::unix::fs::symlink(outside.0.join(target), dir.0.join(sample)).unwrap();
        }
    }
    for _ in 0..3 {
        open_sandbox(&mut app);
        assert_eq!(app.core.vault.root.as_deref(), Some(&*dir.0));
        assert_eq!(
            fs::read_to_string(dir.0.join("Welcome.md")).unwrap(),
            "mine"
        );
        assert_eq!(fs::read_to_string(dir.0.join("Own.md")).unwrap(), "own");
        assert_eq!(
            fs::read_to_string(dir.0.join("Projects/Garden planner.md")).unwrap(),
            ""
        );
        // what is missing is put back, as it was
        assert_eq!(fs::read_to_string(dir.0.join("Ideas.md")).unwrap(), ideas);
        assert_eq!(
            names(&outside.0),
            ["kept.md"],
            "nothing is written where a link leads"
        );
        assert_eq!(
            fs::read_to_string(outside.0.join("kept.md")).unwrap(),
            "outside"
        );
        #[cfg(unix)]
        for link in ["Notes", "Goals.md", "Recipes.md"] {
            assert!(
                fs::symlink_metadata(dir.0.join(link))
                    .unwrap()
                    .file_type()
                    .is_symlink(),
                "{link}"
            );
        }
        // and nothing else is left behind
        let mut expected = before.clone();
        expected.push("Own.md".into());
        expected.sort();
        assert_eq!(names(&dir.0), expected);
    }
    // a second window of the app opens the same sandbox, with all of it
    let mut other = App::new();
    open_sandbox(&mut other);
    assert_eq!(
        fs::read_to_string(dir.0.join("Welcome.md")).unwrap(),
        "mine"
    );
    SANDBOX_DIR.set(None);
}

#[test]
fn screenshot_runs_have_a_sample_vault_of_their_own() {
    let dir = sandbox("sandbox-shots");
    fs::create_dir(&dir.0).unwrap();
    fs::write(dir.0.join("Welcome.md"), "mine").unwrap();
    let ctx = egui::Context::default();
    let mut seen: Vec<Vault> = vec![];
    for view in [
        "", "vaults", "switcher", "complete", "edithead", "base", "canvas", "vaults",
    ] {
        let d = demo::fixture().unwrap();
        assert!(d != dir.0 && seen.iter().all(|s| s.0 != d), "{view}: {d:?}");
        seen.push(Vault(d.clone()));
        // what an earlier run did to its files is not in this one
        assert_eq!(
            fs::read_to_string(d.join("Welcome.md")).unwrap(),
            demo::WELCOME,
            "{view}"
        );
        let mut app = App::new();
        app.shot = Some((d.join("shot.png"), 0));
        app.core.vault.config.snapshots = false;
        app.shot_scene(d.clone(), view, &ctx);
        *app.core.vault.watch_mut() = None;
        assert_eq!(app.core.vault.root.as_deref(), Some(&*d), "{view}");
        assert!(!app.core.ws.tabs.is_empty(), "{view}");
        if matches!(view, "vaults" | "switcher") {
            assert_eq!(app.core.vaults[0], d, "{view}");
            assert!(
                app.core
                    .vaults
                    .iter()
                    .all(|v| *v != dir.0 && !v.ends_with("notes-demo-vault")),
                "{view}: {:?}",
                app.core.vaults
            );
        }
        // the run changes its vault, and stays beside the ones still there
        fs::write(d.join("Welcome.md"), format!("run {view}")).unwrap();
        fs::remove_file(d.join("Ideas.md")).unwrap();
        // the user's sandbox was not opened, seeded or written
        assert_eq!(names(&dir.0), ["Welcome.md"], "{view}");
        assert_eq!(
            fs::read_to_string(dir.0.join("Welcome.md")).unwrap(),
            "mine",
            "{view}"
        );
    }
    SANDBOX_DIR.set(None);
}

#[test]
fn only_files_the_writer_named_are_snapshots() {
    let (rel, nested) = (Path::new("50%.md"), Path::new("Dir/N.md"));
    let (v, mut app) = Vault::open(
        "snap-names",
        &[("50%.md", b"live"), ("Target.md", b"target")],
    );
    fs::create_dir(v.0.join("Dir")).unwrap();
    fs::write(v.0.join(nested), "nested live").unwrap();
    app.rescan();
    let root = app.core.vault.recovery_dir().unwrap();
    let _cleanup = Vault(root.clone());
    // the folder of a note: a snapshot the writer makes now, one an earlier version made
    SNAP_SECOND.set(Some(150));
    let own = app.core.vault.snap_new(rel, b"own 150").unwrap();
    SNAP_SECOND.set(None);
    assert_eq!(own.file_name().unwrap(), "150.md");
    let dir = app.core.vault.snap_dir(rel).unwrap();
    fs::write(dir.join("100.md"), "old 100").unwrap();
    // and a folder as an earlier version named it, with its snapshot
    let old = root.join("Dir%2FN.md");
    fs::create_dir_all(&old).unwrap();
    fs::write(old.join("100.md"), "nested 100").unwrap();
    // everything else that has a number in its name, in both
    let junk = [
        "0200.md",
        "+210.md",
        "-220.md",
        "230",
        "240.txt",
        "250.md.bak",
        "260.MD",
        " 270.md",
        "2e2.md",
        "99999999999999999999.md",
        ".md",
        "path",
    ];
    for folder in [&dir, &old] {
        for name in junk {
            fs::write(folder.join(name), "junk").unwrap();
        }
        fs::create_dir(folder.join("300.md")).unwrap();
        fs::write(folder.join("300.md/310.md"), "inside a folder").unwrap();
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(v.0.join("Target.md"), folder.join("400.md")).unwrap();
            std::os::unix::fs::symlink(folder.join("absent"), folder.join("410.md")).unwrap();
        }
    }
    let others = |folder: &Path, snaps: &[&str]| {
        names(folder)
            .into_iter()
            .filter(|n| !snaps.contains(&n.as_str()))
            .collect::<Vec<_>>()
    };
    let (junk_own, junk_old) = (
        others(&dir, &["100.md", "150.md"]),
        others(&old, &["100.md"]),
    );
    assert!(
        junk_own.len() > junk.len() && junk_own == junk_old,
        "{junk_own:?} {junk_old:?}"
    );

    // listed: the snapshots, newest first, and nothing else
    let times = |app: &App| {
        app.core
            .vault
            .snapshots(rel)
            .iter()
            .map(|s| s.ts)
            .collect::<Vec<_>>()
    };
    assert_eq!(times(&app), [150, 100]);
    let files = app.snapshot_files();
    let id = entry(&files, "50%.md").id.clone();
    let old_line = files
        .iter()
        .find(|f| f.dirs.contains(&old))
        .unwrap_or_else(|| panic!("{files:?}"))
        .clone();
    assert_eq!(
        snaps_in(&old_line.dirs)
            .iter()
            .map(|s| s.ts)
            .collect::<Vec<_>>(),
        [100]
    );
    // (where its name can mean two paths, the user says which)
    app.recovery_dest = Some((old_line.id.clone(), nested.to_path_buf()));
    let ctx = egui::Context::default();
    // restored: none of the others, whatever is chosen
    for line in [&id, &old_line.id] {
        for ts in [
            0, 200, 210, -220, 230, 240, 250, 260, 270, 300, 310, 400, 410,
        ] {
            app.recovery_sel = chosen(&app, line, ts);
            *app.snap_shown.borrow_mut() = None;
            assert!(
                !click_label(&ctx, i18n::tr("Restore"), |ui| app
                    .recovery_ui(ui, &md::pal(false))),
                "{line} {ts}"
            );
        }
    }
    assert_eq!(fs::read_to_string(v.0.join(rel)).unwrap(), "live");
    assert_eq!(fs::read_to_string(v.0.join(nested)).unwrap(), "nested live");
    // the snapshots are, also the ones of an earlier version
    for (line, ts, file, text) in [
        (&old_line.id, 100, nested, "nested 100"),
        (&id, 100, rel, "old 100"),
        (&id, 150, rel, "own 150"),
    ] {
        *app.snap_shown.borrow_mut() = None;
        restore_in_picker(&mut app, line, ts);
        assert_eq!(fs::read_to_string(v.0.join(file)).unwrap(), text);
    }

    // pruned: the snapshots past their days, and nothing else
    app.shot = None;
    (
        app.core.vault.config.snap_minutes,
        app.core.vault.config.snap_days,
    ) = (5, 7);
    app.core.vault.snapped_mut().clear();
    let later = 150 + 8 * 86400;
    SNAP_SECOND.set(Some(later));
    app.core.vault.snapshot(rel, "edited");
    SNAP_SECOND.set(None);
    assert_eq!(times(&app), [later]);
    let new = format!("{later}.md");
    assert_eq!(fs::read_to_string(dir.join(&new)).unwrap(), "edited");
    assert_eq!(
        (others(&dir, &[&new]), others(&old, &["100.md"])),
        (junk_own, junk_old)
    );
    assert_eq!(
        fs::read_to_string(dir.join("300.md/310.md")).unwrap(),
        "inside a folder"
    );
    assert_eq!(fs::read_to_string(v.0.join("Target.md")).unwrap(), "target");
}

/// A snapshot that is shown and chosen in the picker is replaced by a link, or by a pipe,
/// before Restore: within the second the list is kept for. Nothing is read through it.
#[cfg(unix)]
#[test]
fn snapshot_swapped_while_listed_is_not_followed() {
    let rel = Path::new("N.md");
    let (v, mut app) = Vault::open(
        "snap-swapped",
        &[("N.md", b"live"), ("Secret.md", b"secret")],
    );
    let _cleanup = Vault(app.core.vault.recovery_dir().unwrap());
    SNAP_SECOND.set(Some(100));
    let snap = app.core.vault.snap_new(rel, b"saved").unwrap();
    SNAP_SECOND.set(None);
    let ctx = egui::Context::default();
    let draw = |app: &mut App, label: &str| {
        frame(&ctx, vec![], label, &mut |ui| {
            app.recovery_ui(ui, &md::pal(false))
        })
        .is_some()
    };
    app.recovery_sel = chosen(&app, "N.md", 100);
    // listed, read and shown: both are kept from here on
    assert!(draw(&mut app, "saved") && draw(&mut app, i18n::tr("Restore")));
    assert!(matches!(&*app.snap_shown.borrow(), Some((_, _, snaps, Some(_))) if snaps.len() == 1));

    let folder = snap.parent().unwrap();
    let held = folder.with_file_name("original");
    fs::rename(folder, &held).unwrap();
    std::os::unix::fs::symlink(&held, folder).unwrap();
    assert!(!draw(&mut app, "saved") && !draw(&mut app, i18n::tr("Restore")));
    fs::remove_file(folder).unwrap();
    fs::rename(&held, folder).unwrap();

    fs::remove_file(&snap).unwrap();
    std::os::unix::fs::symlink(v.0.join("Secret.md"), &snap).unwrap();
    assert!(!draw(&mut app, "secret") && !draw(&mut app, "saved"));
    assert!(!click_label(&ctx, i18n::tr("Restore"), |ui| app
        .recovery_ui(ui, &md::pal(false))));
    assert_eq!(fs::read_to_string(v.0.join(rel)).unwrap(), "live");

    // a pipe no one writes to: the page is drawn, not waited for
    fs::remove_file(&snap).unwrap();
    assert!(
        std::process::Command::new("mkfifo")
            .arg(&snap)
            .output()
            .unwrap()
            .status
            .success()
    );
    assert!(!click_label(&ctx, i18n::tr("Restore"), |ui| app
        .recovery_ui(ui, &md::pal(false))));
    assert!(read_snap(&snap).is_err());
    // nor is it what the next snapshot is compared with, or a snapshot to remove
    app.shot = None;
    SNAP_SECOND.set(Some(100 + 30 * 86400));
    app.core.vault.snapshot(rel, "edited");
    SNAP_SECOND.set(None);
    assert!(fs::symlink_metadata(&snap).is_ok_and(|m| !m.is_file()));
    assert_eq!(app.core.vault.snapshots(rel).len(), 1);

    // the file back as it was: read and restored again
    fs::remove_file(&snap).unwrap();
    fs::write(&snap, "saved").unwrap();
    *app.snap_shown.borrow_mut() = None;
    restore_in_picker(&mut app, "N.md", 100);
    assert_eq!(fs::read_to_string(v.0.join(rel)).unwrap(), "saved");
    assert_eq!(fs::read_to_string(v.0.join("Secret.md")).unwrap(), "secret");
}

/// The snapshot folder of a note is a link to a folder of someone else's, with a `100.md`
/// in it: not listed, not restored, not written to, and not removed as an old snapshot.
#[cfg(unix)]
#[test]
fn linked_snapshot_folder_is_nobodys() {
    let rel = Path::new("N.md");
    let (v, mut app) = Vault::open(
        "snap-linked-dir",
        &[("N.md", b"live"), ("Kept.md", b"kept")],
    );
    let root = app.core.vault.recovery_dir().unwrap();
    let _cleanup = Vault(root.clone());
    let foreign = Vault(v.0.with_extension("foreign"));
    fs::create_dir(&foreign.0).unwrap();
    fs::write(foreign.0.join("100.md"), "theirs").unwrap();
    fs::create_dir_all(&root).unwrap();
    std::os::unix::fs::symlink(&foreign.0, app.core.vault.snap_dir(rel).unwrap()).unwrap();
    // beside it, a note with a folder of its own: as ever
    SNAP_SECOND.set(Some(100));
    app.core
        .vault
        .snap_new(Path::new("Kept.md"), b"kept saved")
        .unwrap();

    assert!(app.core.vault.snapshots(rel).is_empty());
    let ctx = egui::Context::default();
    app.recovery_sel = chosen(&app, "N.md", 100);
    assert!(!click_label(&ctx, i18n::tr("Restore"), |ui| app
        .recovery_ui(ui, &md::pal(false))));
    assert_eq!(fs::read_to_string(v.0.join(rel)).unwrap(), "live");
    // the writer, asked directly and after a save, long after the days are over
    assert!(app.core.vault.snap_new(rel, b"mine").is_none());
    app.shot = None;
    (
        app.core.vault.config.snap_minutes,
        app.core.vault.config.snap_days,
    ) = (5, 7);
    for day in [30, 60] {
        SNAP_SECOND.set(Some(100 + day * 86400));
        app.core.vault.snapped_mut().clear();
        app.core.vault.snapshot(rel, "edited");
        app.core
            .vault
            .snapshot(Path::new("Kept.md"), &format!("kept day {day}"));
    }
    SNAP_SECOND.set(None);
    assert_eq!(names(&foreign.0), ["100.md"]);
    assert_eq!(
        fs::read_to_string(foreign.0.join("100.md")).unwrap(),
        "theirs"
    );
    // retention goes on where the folder is the note's own
    let kept: Vec<i64> = app
        .core
        .vault
        .snapshots(Path::new("Kept.md"))
        .iter()
        .map(|s| s.ts)
        .collect();
    assert_eq!(kept, [100 + 60 * 86400]);
    *app.snap_shown.borrow_mut() = None;
    restore_in_picker(&mut app, "Kept.md", kept[0]);
    assert_eq!(
        fs::read_to_string(v.0.join("Kept.md")).unwrap(),
        "kept day 60"
    );
}
