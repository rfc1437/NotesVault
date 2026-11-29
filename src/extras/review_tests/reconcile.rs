//! Audit 6, 7: links and cards never pass over a note or canvas that cannot be read just
//! now; a vault that cannot be read is not switched to; a folder that cannot be listed for a
//! moment keeps what was seen of it.
use super::stage_recovery::reopen;
use super::*;
use std::os::unix::fs::PermissionsExt;

const CARD: &[u8] = br#"{"nodes":[{"id":"card","type":"file","file":"Old.md","x":1,"y":1,"width":2,"height":2}]}"#;

fn mode(p: &Path, mode: u32) {
    fs::set_permissions(p, fs::Permissions::from_mode(mode)).unwrap();
}

fn told(app: &mut App, name: &str) -> bool {
    app.error.take().is_some_and(|(msg, _)| msg.contains(name))
}

#[test]
fn rename_waits_for_a_canvas_that_cannot_be_read() {
    let (v, mut app) = Vault::open("unread-card", &[("Old.md", b"note"), ("Board.canvas", CARD)]);
    let board = v.0.join("Board.canvas");
    mode(&board, 0o000);
    app.rename("Old.md".into(), "New".into());
    assert!(v.0.join("Old.md").is_file() && !v.0.join("New.md").exists());
    assert!(told(&mut app, "Board.canvas"));
    // asked again once it can be read: the card follows, also for the vault opened anew
    mode(&board, 0o600);
    app.rename("Old.md".into(), "New".into());
    assert!(v.0.join("New.md").is_file() && app.error.is_none(), "{:?}", app.error);
    assert!(fs::read_to_string(&board).unwrap().contains("\"New.md\""));
    assert!(reopen(&v.0).error.is_none());
}

#[test]
fn rename_waits_for_a_linking_note_that_cannot_be_read() {
    // read before it went bad, and never read at all
    for seen in [true, false] {
        let (v, mut app) = Vault::open(&format!("unread-link-{seen}"), &[("Old.md", b"note"), ("Ref.md", b"[[Old]]"), ("Bytes.md", b"\xff\xfe")]);
        let linking = v.0.join("Ref.md");
        mode(&linking, 0o000);
        if !seen {
            app = reopen(&v.0); // (a scan of the open vault takes a note at rest as it was read)
            assert!(app.core.vault.unreadable().contains(&PathBuf::from("Ref.md")));
        }
        app.rename("Old.md".into(), "New".into());
        assert!(v.0.join("Old.md").is_file() && !v.0.join("New.md").exists(), "seen {seen}");
        assert!(told(&mut app, "Ref.md"), "seen {seen}");
        // (a file that is no text holds no links: Bytes.md alone holds nothing back)
        mode(&linking, 0o600);
        app.rename("Old.md".into(), "New".into());
        assert!(v.0.join("New.md").is_file() && app.error.is_none(), "{:?}", app.error);
        assert_eq!(fs::read_to_string(&linking).unwrap(), "[[New]]", "seen {seen}");
        assert_eq!(reopen(&v.0).core.vault.resolve("New"), Some("New.md".into()));
        assert_eq!(fs::read(v.0.join("Bytes.md")).unwrap(), b"\xff\xfe");
    }
}

#[test]
fn merge_waits_for_a_canvas_that_cannot_be_read() {
    let (v, mut app) = Vault::open("unread-merge-card", &[("Old.md", b"source"), ("T.md", b"target"), ("Board.canvas", CARD)]);
    let board = v.0.join("Board.canvas");
    mode(&board, 0o000);
    app.open("Old.md".into(), false);
    app.merge_into("T.md".into());
    assert_eq!(fs::read(v.0.join("Old.md")).unwrap(), b"source");
    assert_eq!(fs::read(v.0.join("T.md")).unwrap(), b"target");
    assert!(told(&mut app, "Board.canvas"));
    assert!(!v.0.join(".T.md.saving").exists());
    mode(&board, 0o600);
    app.merge_into("T.md".into());
    assert!(!v.0.join("Old.md").exists() && app.error.is_none(), "{:?}", app.error);
    assert!(fs::read_to_string(&board).unwrap().contains("\"T.md\""));
}

#[test]
fn an_interrupted_merge_keeps_its_record_until_every_card_and_link_is_made() {
    for (file, old, new) in [("Board.canvas", "\"Old.md\"", "\"T.md\""), ("Ref.md", "[[Old]]", "[[T]]")] {
        let (v, mut app) = Vault::open(&format!("unread-merge-recovery-{file}"), &[("Old.md", b"source"), ("T.md", b"target"), ("Ref.md", b"[[Old]]"), ("Board.canvas", CARD)]);
        AFTER_PUBLICATION.set(Some(Box::new(|| std::panic::resume_unwind(Box::new(())))));
        app.open("Old.md".into(), false);
        assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| app.merge_into("T.md".into()))).is_err());
        let (unread, record) = (v.0.join(file), v.0.join(".T.md.saving"));
        mode(&unread, 0o000);
        // opened twice: what waits is not given up the second time either
        for _ in 0..2 {
            let mut app = reopen(&v.0);
            assert!(told(&mut app, ".T.md.saving"), "{file}");
            assert!(record.join("journal").is_file(), "{file}");
        }
        mode(&unread, 0o600);
        assert!(fs::read_to_string(&unread).unwrap().contains(old), "{file}");
        let app = reopen(&v.0);
        assert!(app.error.is_none() && !record.exists(), "{file}: {:?}", app.error);
        assert!(fs::read_to_string(&unread).unwrap().contains(new), "{file}");
        assert!(fs::read_to_string(v.0.join("Board.canvas")).unwrap().contains("\"T.md\""));
        assert_eq!(fs::read_to_string(v.0.join("Ref.md")).unwrap(), "[[T]]");
    }
}

#[test]
fn a_vault_that_cannot_be_read_is_not_switched_to() {
    let (v, mut app) = Vault::open("stay", &[("Plan.md", b"old")]);
    let plan = Path::new("Plan.md");
    app.open(plan.into(), false);
    let closed = v.0.join("closed");
    fs::create_dir(&closed).unwrap();
    mode(&closed, 0o000);
    for other in [v.0.join("missing"), closed.clone()] {
        assert!(!app.switch_vault(other.clone()));
        assert!(told(&mut app, &other.display().to_string()));
        assert_eq!(app.core.vault.root.as_ref(), Some(&v.0));
        assert_eq!(app.current().as_deref(), Some(plan));
        assert_eq!(app.core.vault.note(plan).unwrap().text, "old");
    }
    mode(&closed, 0o700);
    assert!(app.switch_vault(closed.clone()));
    assert_eq!(app.core.vault.root, Some(closed));
}

#[test]
fn a_folder_that_cannot_be_listed_keeps_its_notes_tabs_and_edits() {
    let (v, mut app) = Vault::open("blind", &[("A.md", b"a")]);
    let sub = v.0.join("Sub");
    fs::create_dir(&sub).unwrap();
    fs::write(sub.join("Plan.md"), "work").unwrap();
    fs::write(sub.join("pic.png"), "png").unwrap();
    fs::create_dir(sub.join("Deep")).unwrap();
    app.rescan();
    let (plan, ctx) = (Path::new("Sub/Plan.md"), egui::Context::default());
    app.open(plan.into(), false);
    let lists = |app: &App| (app.core.vault.notes().iter().map(|n| n.rel.clone()).collect::<Vec<_>>(), app.core.vault.files.clone(), app.core.vault.folders.clone());
    let before = lists(&app);

    mode(&sub, 0o000);
    app.rescan();
    assert!(told(&mut app, "Sub"));
    assert_eq!(lists(&app), before);
    assert_eq!(app.current().as_deref(), Some(plan));
    app.rescan();
    assert!(app.error.is_none(), "told once: {:?}", app.error);
    // an edit made meanwhile cannot be written, and waits
    app.set_text(plan, "work, edited".into());
    app.rescan();
    assert!(app.core.vault.dirty().contains_key(plan) && app.error.take().is_some());
    assert_eq!(app.core.vault.note(plan).unwrap().text, "work, edited");
    assert_eq!((lists(&app), app.current().as_deref()), (before.clone(), Some(plan)));
    // not read again before it is due
    *app.core.vault.blind_due_mut() = Instant::now() + Duration::from_secs(60);
    mode(&sub, 0o700);
    app.retry_blind(&ctx);
    assert_eq!(app.core.vault.blind(), [PathBuf::from("Sub")]);

    *app.core.vault.blind_due_mut() = Instant::now();
    app.retry_blind(&ctx);
    assert!(app.core.vault.blind().is_empty() && app.core.vault.dirty().is_empty(), "{:?}", app.error);
    assert_eq!(fs::read_to_string(sub.join("Plan.md")).unwrap(), "work, edited");
    assert_eq!((lists(&app), app.current().as_deref()), (before.clone(), Some(plan)));

    // A vault opened while the folder is closed shows the folder, says so, and reads it later.
    mode(&sub, 0o000);
    let mut again = App::new();
    assert!(again.open_vault(v.0.clone()));
    *again.core.vault.watch_mut() = None;
    assert!(told(&mut again, "Sub"));
    assert!(again.core.vault.folders.contains(&PathBuf::from("Sub")) && again.core.vault.note(plan).is_none());
    mode(&sub, 0o700);
    *again.core.vault.blind_due_mut() = Instant::now();
    again.retry_blind(&ctx);
    assert_eq!(lists(&again), before);
    // what is really gone goes, as before
    fs::remove_dir_all(&sub).unwrap();
    app.rescan();
    assert!(app.core.vault.note(plan).is_none() && app.current().is_none());
}

#[test]
fn rename_waits_for_referrers_in_an_unlisted_folder() {
    let (v, _) = Vault::open("unlisted-referrers", &[("Old.md", b"note")]);
    let sub = v.0.join("Sub");
    fs::create_dir(&sub).unwrap();
    fs::write(sub.join("Ref.md"), "[[Old]]").unwrap();
    fs::write(sub.join("Board.canvas"), CARD).unwrap();
    mode(&sub, 0o000);
    let mut app = reopen(&v.0);
    app.rename("Old.md".into(), "New".into());
    mode(&sub, 0o700);
    assert!(v.0.join("Old.md").is_file());
    assert!(told(&mut app, "Sub"));
    app.rename("Old.md".into(), "New".into());
    assert!(v.0.join("New.md").is_file());
    assert_eq!(fs::read_to_string(sub.join("Ref.md")).unwrap(), "[[New]]");
    assert!(fs::read_to_string(sub.join("Board.canvas")).unwrap().contains("\"New.md\""));
}

#[test]
fn an_unavailable_vault_root_keeps_the_current_note_until_it_returns() {
    let (v, mut app) = Vault::open("missing-root", &[("Old.md", b"body")]);
    let away = v.0.with_extension("offline");
    fs::rename(&v.0, &away).unwrap();
    app.rescan();
    fs::rename(&away, &v.0).unwrap();
    assert_eq!(app.current().as_deref(), Some(Path::new("Old.md")));
    assert_eq!(app.core.vault.note(Path::new("Old.md")).unwrap().text, "body");
    assert!(!app.core.vault.blind().is_empty());
    app.rescan();
    assert!(app.core.vault.blind().is_empty());
    assert_eq!(app.current().as_deref(), Some(Path::new("Old.md")));
}
