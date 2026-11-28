use super::*;
use std::io::{BufRead, Write};
use std::process::{Command, Stdio};

const CHILD_PID: &str = "NOTESVAULT_STAGE_TEST_PARENT_PID";

fn child_root(name: &str) -> Option<PathBuf> {
    let pid: u32 = std::env::var(CHILD_PID).ok()?.parse().unwrap();
    Some(std::env::temp_dir().join(format!("nv-review-{name}-{pid}")))
}

fn child(test: &str) -> Command {
    let mut cmd = Command::new(std::env::current_exe().unwrap());
    let module = module_path!().split_once("::").unwrap().1;
    cmd.args(["--exact", &format!("{module}::{test}"), "--nocapture"])
        .env(CHILD_PID, std::process::id().to_string());
    cmd
}

fn crash(test: &str) {
    let output = child(test).output().unwrap();
    assert_eq!(
        output.status.code(),
        Some(73),
        "child missed its interruption point: {output:?}"
    );
}

pub(super) fn reopen(root: &Path) -> App {
    let mut app = App::new();
    assert!(app.open_vault(root.into()));
    app.watch = None;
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
fn reopening_leaves_unowned_stage_lookalikes_untouched() {
    let (v, app) = Vault::open("unowned-stages", &[("A.md", b"original")]);
    drop(app);
    for name in [".A.md.saving", ".A.md.saving-1", "sub/.B.canvas.saving-23"] {
        let dir = v.0.join(name);
        fs::create_dir_all(&dir).unwrap();
        for key in ["old", "new", "user-data"] {
            fs::write(dir.join(key), format!("{name}/{key}")).unwrap();
        }
    }
    // Even an exact match for the writer's payload layout is insufficient proof of ownership.
    for (name, payloads) in [
        (".only-new.md.saving", &["new"][..]),
        (".exact.md.saving", &["new", "old"][..]),
    ] {
        let dir = v.0.join(name);
        fs::create_dir(&dir).unwrap();
        for key in payloads {
            fs::write(dir.join(key), format!("{name}/{key}")).unwrap();
        }
    }
    let empty = v.0.join(".empty.md.saving");
    fs::create_dir(&empty).unwrap();
    let before = files(&v.0);
    for _ in 0..2 {
        drop(reopen(&v.0));
        assert_eq!(files(&v.0), before, "recovery changed a user-owned path");
        assert!(empty.is_dir());
    }
}

#[test]
fn merge_journal_round_trips_legal_names_without_field_ambiguity() {
    for (src, dest, bin) in [
        ("sub/S.md", "T.md", ".trash/2 S.md"),
        ("sub/章\none.md", "else/章\ntwo.md", ".trash/章\none.md"),
    ] {
        let record = merge_record(src.as_ref(), dest.as_ref(), bin.as_ref());
        assert_eq!(
            decode_merge_record(&record, dest.as_ref()),
            Some((src.into(), dest.into(), bin.into()))
        );
    }
}

#[test]
fn journal_decoder_checks_all_paths_and_their_transaction_roles_before_io() {
    // These are parser inputs only. No invalid path is passed to a filesystem operation.
    let valid = ["notes/S.md", "notes/T.md", ".trash/S.md"];
    let mut invalid = vec![];
    let absolute = std::env::temp_dir().join("journal-path-placeholder");
    for i in 0..3 {
        for path in [
            absolute.to_str().unwrap(),
            "../placeholder",
            "nested/../../placeholder",
            "",
        ] {
            let mut fields = valid;
            fields[i] = path;
            invalid.push(fields);
        }
    }
    invalid.extend([
        ["notes/S.md", "notes/Other.md", ".trash/S.md"],
        ["notes/S.md", "notes/T.md", "notes/S.md"],
        ["notes/S.md", "notes/T.md", ".trash/unrelated.md"],
        ["notes/T.md", "notes/T.md", ".trash/T.md"],
    ]);
    let accepted: Vec<_> = invalid
        .into_iter()
        .filter(|[s, t, b]| {
            let record = merge_record(s.as_ref(), t.as_ref(), b.as_ref());
            decode_merge_record(&record, valid[1].as_ref()).is_some()
        })
        .collect();
    assert!(
        accepted.is_empty(),
        "invalid records accepted by the decoder: {accepted:?}"
    );
}

#[test]
fn failed_recovery_keeps_the_only_staged_edit_across_reopens() {
    let test = "failed_recovery_keeps_the_only_staged_edit_across_reopens";
    let name = format!("{}.md", "n".repeat(238));
    if let Some(root) = child_root(test) {
        // Both transactions are created by the actual writer. Process exit releases any locks.
        let _short = watch::Stage::new(&root.join("Short.md"), "short pending").unwrap();
        let _long = watch::Stage::new(&root.join(&name), "long pending").unwrap();
        std::process::exit(73);
    }
    let (v, app) = Vault::open(
        test,
        &[("Short.md", b"short original"), (&name, b"long original")],
    );
    drop(app);
    crash(test);
    for _ in 0..2 {
        let app = reopen(&v.0);
        let mut saved = files(&v.0);
        if let Some(recovery) = app.recovery_dir().filter(|p| p.is_dir()) {
            saved.extend(
                files(&recovery)
                    .into_iter()
                    .map(|(p, b)| (recovery.join(p), b)),
            );
        }
        for (path, original, pending) in [
            ("Short.md", "short original", "short pending"),
            (name.as_str(), "long original", "long pending"),
        ] {
            assert_eq!(fs::read(v.0.join(path)).unwrap(), original.as_bytes());
            let copies: Vec<_> = saved
                .iter()
                .filter(|(_, b)| b.as_slice() == pending.as_bytes())
                .collect();
            assert!(!copies.is_empty(), "lost pending text for {path}");
            let discoverable = copies.iter().any(|(p, _)| {
                p.is_absolute()
                    || !p
                        .components()
                        .any(|c| c.as_os_str().to_string_lossy().starts_with('.'))
            });
            assert!(
                discoverable || app.error.is_some(),
                "a staged copy still needs a recovery notice"
            );
        }
    }
}

#[test]
fn restart_preserves_a_shortened_displaced_target_after_publication() {
    let test = "restart_preserves_a_shortened_displaced_target_after_publication";
    if let Some(root) = child_root(test) {
        let mut app = reopen(&root);
        app.open("S.md".into(), false);
        let handle = fs::OpenOptions::new()
            .write(true)
            .open(root.join("T.md"))
            .unwrap();
        AFTER_PUBLICATION.set(Some(Box::new(move || {
            handle.set_len(3).unwrap(); // "target" -> "tar" through the displaced file's handle
            handle.sync_all().unwrap();
            std::process::exit(73);
        })));
        app.merge_into("T.md".into());
        panic!("did not interrupt after publishing the merged text");
    }
    let (v, app) = Vault::open(
        test,
        &[
            ("S.md", b"source"),
            ("T.md", b"target"),
            ("Refs.md", b"[[S]]"),
        ],
    );
    drop(app);
    crash(test);
    for _ in 0..2 {
        let app = reopen(&v.0);
        let mut saved = files(&v.0);
        if let Some(dir) = app.recovery_dir().filter(|p| p.is_dir()) {
            saved.extend(files(&dir).into_iter().map(|(p, b)| (dir.join(p), b)));
        }
        assert!(
            saved.values().any(|b| b == b"tar"),
            "the sync client's exact shortened version disappeared"
        );
        let expected = if v.0.join("S.md").exists() {
            assert_eq!(fs::read(v.0.join("S.md")).unwrap(), b"source");
            assert_eq!(fs::read(v.0.join("T.md")).unwrap(), b"tar");
            "S.md"
        } else {
            assert_eq!(fs::read(v.0.join("T.md")).unwrap(), b"target\n\nsource");
            "T.md"
        };
        let refs = fs::read_to_string(v.0.join("Refs.md")).unwrap();
        assert_eq!(
            app.resolve(&md::wikilinks(&refs)[0].0),
            Some(expected.into())
        );
    }
}

#[test]
fn opening_a_vault_does_not_take_an_active_writers_stage() {
    let test = "opening_a_vault_does_not_take_an_active_writers_stage";
    if let Some(root) = child_root(test) {
        OBSERVE_CLAIM.set(Some(|_, claim| {
            assert!(
                matches!(claim, watch::Claim::Live),
                "reader claimed a live stage"
            );
            println!("LIVE STAGE OBSERVED");
            std::io::stdout().flush().unwrap();
        }));
        let _ = App::new().open_vault(root);
        assert!(
            OBSERVE_CLAIM.take().is_none(),
            "reader skipped the claim boundary"
        );
        return;
    }
    let (v, app) = Vault::open(test, &[("A.md", b"initial")]);
    let at = v.0.join("A.md");
    let stage = watch::Stage::new(&at, "writer's edit").unwrap();
    let mut reader = child(test).stdout(Stdio::piped()).spawn().unwrap();
    let mut stdout = std::io::BufReader::new(reader.stdout.take().unwrap());
    let mut line = String::new();
    loop {
        assert!(
            stdout.read_line(&mut line).unwrap() > 0,
            "reader never observed a live transaction"
        );
        if line.contains("LIVE STAGE OBSERVED") {
            break;
        }
        line.clear();
    }
    let published = stage.publish(Some(&|text| text == "initial")).0;
    drop(stage);
    drop(app);
    assert!(reader.wait().unwrap().success());
    assert!(
        matches!(published, watch::Published::Done),
        "the other opener interfered with the active writer"
    );
    assert_eq!(fs::read(&at).unwrap(), b"writer's edit");
    assert_eq!(
        files(&v.0)
            .values()
            .filter(|b| b.as_slice() == b"writer's edit")
            .count(),
        1,
        "a live save was also recovered as an abandoned draft"
    );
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
    assert_eq!(app.resolve(&md::wikilinks(&refs)[0].0), Some("T.md".into()));
}

#[test]
fn trash_collision_survives_crash_recovery_and_merge_retry() {
    let test = "trash_collision_survives_crash_recovery_and_merge_retry";
    if let Some(root) = child_root(test) {
        let mut app = reopen(&root);
        app.open("S.md".into(), false);
        BEFORE_TRASH_MOVE.set(Some(|candidate| {
            fs::write(candidate, b"racing entry").unwrap()
        }));
        AFTER_TRASH_MOVE.set(Some(|_| std::process::exit(73)));
        app.merge_into("T.md".into());
        // A no-replace operation can safely report the collision and allow a fresh attempt.
        assert!(app.error.is_some());
        app.merge_into("T.md".into());
        panic!("never moved the source");
    }
    let (v, app) = Vault::open(
        test,
        &[
            ("S.md", b"source"),
            ("T.md", b"target"),
            ("Refs.md", b"[[S]]"),
        ],
    );
    fs::create_dir(v.0.join(".trash")).unwrap();
    fs::write(v.0.join(".trash/S.md"), b"prior entry").unwrap();
    drop(app);
    crash(test);
    for _ in 0..2 {
        let app = reopen(&v.0);
        assert_eq!(fs::read(v.0.join(".trash/S.md")).unwrap(), b"prior entry");
        assert_eq!(
            fs::read(v.0.join(".trash/1 S.md")).ok().as_deref(),
            Some(b"racing entry".as_slice()),
            "recovery must preserve the file that occupied the selected trash name"
        );
        assert_eq!(fs::read(v.0.join("S.md")).unwrap(), b"source");
        assert_eq!(fs::read(v.0.join("T.md")).unwrap(), b"target");
        assert_eq!(app.resolve("S"), Some("S.md".into()));
        assert_eq!(fs::read(v.0.join("Refs.md")).unwrap(), b"[[S]]");
    }
    let mut app = reopen(&v.0);
    app.open("S.md".into(), false);
    app.merge_into("T.md".into());
    assert_eq!(fs::read(v.0.join("T.md")).unwrap(), b"target\n\nsource");
    let trash = files(&v.0.join(".trash"));
    assert_eq!(trash[Path::new("S.md")], b"prior entry");
    assert_eq!(trash[Path::new("1 S.md")], b"racing entry");
    assert_eq!(
        trash.values().filter(|b| b.as_slice() == b"source").count(),
        1
    );
    assert!(!v.0.join("S.md").exists());
    let refs = fs::read_to_string(v.0.join("Refs.md")).unwrap();
    assert_eq!(app.resolve(&md::wikilinks(&refs)[0].0), Some("T.md".into()));
}

#[test]
fn incomplete_merge_record_does_not_trigger_ordinary_save_recovery() {
    let test = "incomplete_merge_record_does_not_trigger_ordinary_save_recovery";
    if let Some(root) = child_root(test) {
        let stage = watch::Stage::new(&root.join("T.md"), "pending merge").unwrap();
        fs::write(stage.dir.join("journal"), b"incomplete").unwrap();
        std::process::exit(73);
    }
    let (v, app) = Vault::open(test, &[("T.md", b"target"), ("S.md", b"source")]);
    drop(app);
    crash(test);
    for _ in 0..2 {
        let app = reopen(&v.0);
        assert_eq!(fs::read(v.0.join("T.md")).unwrap(), b"target");
        assert_eq!(fs::read(v.0.join("S.md")).unwrap(), b"source");
        assert!(
            app.error.is_some(),
            "unreadable transaction needs a recovery notice"
        );
        let mut saved = files(&v.0);
        if let Some(dir) = app.recovery_dir().filter(|p| p.is_dir()) {
            saved.extend(files(&dir).into_iter().map(|(p, b)| (dir.join(p), b)));
        }
        for payload in [b"incomplete".as_slice(), b"pending merge"] {
            assert!(
                saved.values().any(|b| b == payload),
                "lost transaction data"
            );
        }
    }
}

#[test]
fn ordinary_trash_preserves_a_file_created_at_its_selected_destination() {
    let (v, mut app) = Vault::open("ordinary-trash-collision", &[("S.md", b"source")]);
    BEFORE_TRASH_MOVE.set(Some(|p| fs::write(p, b"other deletion").unwrap()));
    let source = Path::new("S.md");
    let first = app.to_trash(source, None);
    assert!(BEFORE_TRASH_MOVE.take().is_none());
    assert_eq!(
        fs::read(v.0.join(".trash/S.md")).unwrap(),
        b"other deletion"
    );
    let dest = first.unwrap_or_else(|| {
        assert!(app.error.is_some());
        assert_eq!(fs::read(v.0.join(source)).unwrap(), b"source");
        app.to_trash(source, None).unwrap()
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
        app.to_trash(Path::new("S.md"), None)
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
fn short_copy_during_merge_leaves_a_whole_transaction() {
    let (v, mut app) = Vault::open(
        "short-merge-copy",
        &[("S.md", b"source"), ("T.md", b"target"), ("R.md", b"[[S]]")],
    );
    app.open("S.md".into(), false);
    AT_PUBLICATION.set(Some(Box::new(|| SHORT_COPY.set(Some(3)))));
    app.merge_into("T.md".into());
    SHORT_COPY.set(None);
    if v.0.join("S.md").exists() {
        assert_eq!(fs::read(v.0.join("S.md")).unwrap(), b"source");
        assert_eq!(fs::read(v.0.join("T.md")).unwrap(), b"target");
        assert_eq!(fs::read(v.0.join("R.md")).unwrap(), b"[[S]]");
        drop(app);
        app = reopen(&v.0);
        app.open("S.md".into(), false);
        app.merge_into("T.md".into());
    }
    drop(app);
    let app = reopen(&v.0);
    assert_eq!(fs::read(v.0.join("T.md")).unwrap(), b"target\n\nsource");
    assert!(!v.0.join("S.md").exists());
    let refs = fs::read_to_string(v.0.join("R.md")).unwrap();
    assert_eq!(app.resolve(&md::wikilinks(&refs)[0].0), Some("T.md".into()));
}

fn changed_merge_target(test: &str, replacement: &[u8]) {
    if let Some(root) = child_root(test) {
        let mut app = reopen(&root);
        app.open("S.md".into(), false);
        AFTER_PUBLICATION.set(Some(Box::new(|| std::process::exit(73))));
        app.merge_into("T.md".into());
        panic!("merge never published");
    }
    let (v, app) = Vault::open(
        test,
        &[
            ("S.md", b"source"),
            ("T.md", b"target"),
            ("R.md", b"[[S|label]]"),
        ],
    );
    drop(app);
    crash(test);
    fs::write(v.0.join("incoming"), replacement).unwrap();
    fs::rename(v.0.join("incoming"), v.0.join("T.md")).unwrap();
    for _ in 0..2 {
        let app = reopen(&v.0);
        let target = fs::read(v.0.join("T.md")).unwrap();
        let merged = [replacement, b"\n\nsource"].concat();
        if target == merged {
            assert!(!v.0.join("S.md").exists());
            let refs = fs::read_to_string(v.0.join("R.md")).unwrap();
            assert!(refs.ends_with("|label]]"));
            assert_eq!(app.resolve(&md::wikilinks(&refs)[0].0), Some("T.md".into()));
            continue;
        }
        assert_eq!(target, replacement);
        assert_eq!(
            fs::read(v.0.join("R.md")).unwrap(),
            b"[[S|label]]",
            "links committed to unrelated bytes"
        );
        if v.0.join("S.md").exists() {
            assert_eq!(fs::read(v.0.join("S.md")).unwrap(), b"source");
        } else {
            assert!(
                app.error.is_some(),
                "interrupted merge requires a recovery notice"
            );
            assert!(files(&v.0).values().any(|bytes| bytes == b"source"));
        }
    }
}

#[test]
fn recovery_checks_the_visible_target_when_sync_restores_the_base() {
    changed_merge_target(
        "recovery_checks_the_visible_target_when_sync_restores_the_base",
        b"target",
    );
}

#[test]
fn recovery_checks_the_entire_result_after_equal_length_replacement() {
    changed_merge_target(
        "recovery_checks_the_entire_result_after_equal_length_replacement",
        b"target\n\nother!",
    );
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

#[cfg(unix)]
#[test]
fn merge_through_a_vault_symlink_recovers_the_logical_target() {
    symlink_merge_restart(
        "merge_through_a_vault_symlink_recovers_the_logical_target",
        false,
    );
}

#[cfg(unix)]
#[test]
fn symlink_merge_recovers_while_physical_target_is_displaced() {
    symlink_merge_restart(
        "symlink_merge_recovers_while_physical_target_is_displaced",
        true,
    );
}

#[cfg(unix)]
fn symlink_merge_restart(test: &str, before_publication: bool) {
    if let Some(root) = child_root(test) {
        let mut app = reopen(&root);
        app.open("S.md".into(), false);
        if before_publication {
            AT_PUBLICATION.set(Some(Box::new(move || {
                assert!(root.join("Alias.md").is_symlink());
                std::process::exit(73);
            })));
        } else {
            AFTER_PUBLICATION.set(Some(Box::new(|| std::process::exit(73))));
        }
        app.merge_into("Alias.md".into());
        assert!(
            app.error.is_some(),
            "a declined symlink merge must be explained"
        );
        std::process::exit(74);
    }
    let (v, app) = Vault::open(
        test,
        &[
            ("S.md", b"source"),
            ("Real.md", b"unrelated namesake"),
            ("R.md", b"[[S|label]]"),
        ],
    );
    drop(app);
    fs::create_dir(v.0.join("folder")).unwrap();
    fs::write(v.0.join("folder/Real.md"), b"target").unwrap();
    std::os::unix::fs::symlink("folder/Real.md", v.0.join("Alias.md")).unwrap();
    let status = child(test).output().unwrap().status.code();
    assert!(matches!(status, Some(73 | 74)));
    for _ in 0..2 {
        let app = reopen(&v.0);
        assert_eq!(
            fs::read_link(v.0.join("Alias.md")).unwrap(),
            Path::new("folder/Real.md")
        );
        assert_eq!(
            fs::read(v.0.join("Real.md")).unwrap(),
            b"unrelated namesake"
        );
        let refs = fs::read_to_string(v.0.join("R.md")).unwrap();
        if v.0.join("S.md").exists() {
            assert_eq!(fs::read(v.0.join("S.md")).unwrap(), b"source");
            assert_eq!(fs::read(v.0.join("folder/Real.md")).unwrap(), b"target");
            assert_eq!(refs, "[[S|label]]");
        } else {
            assert_eq!(status, Some(73));
            assert_eq!(fs::read(v.0.join("Alias.md")).unwrap(), b"target\n\nsource");
            let link = app
                .resolve(&md::wikilinks(&refs)[0].0)
                .expect("source backlink was never repaired");
            assert_eq!(
                fs::canonicalize(v.0.join(link)).unwrap(),
                fs::canonicalize(v.0.join("folder/Real.md")).unwrap()
            );
            assert!(refs.ends_with("|label]]"));
        }
    }
}

#[test]
fn rollback_keeps_an_independent_trash_entry_even_with_identical_bytes() {
    let test = "rollback_keeps_an_independent_trash_entry_even_with_identical_bytes";
    if let Some(root) = child_root(test) {
        let mut app = reopen(&root);
        app.open("S.md".into(), false);
        BEFORE_TRASH_MOVE.set(Some(|bin| {
            fs::write(bin, b"same bytes").unwrap();
            std::process::exit(73);
        }));
        app.merge_into("T.md".into());
        panic!("merge did not reach trash reservation");
    }
    let (v, app) = Vault::open(
        test,
        &[
            ("S.md", b"same bytes"),
            ("T.md", b"target"),
            ("R.md", b"[[S]]"),
        ],
    );
    drop(app);
    crash(test);
    for _ in 0..2 {
        let _app = reopen(&v.0);
        assert_eq!(
            fs::read(v.0.join(".trash/S.md")).ok().as_deref(),
            Some(b"same bytes".as_slice()),
            "unrelated deletion removed"
        );
        assert_eq!(fs::read(v.0.join("S.md")).unwrap(), b"same bytes");
        assert_eq!(fs::read(v.0.join("T.md")).unwrap(), b"target");
        assert_eq!(fs::read(v.0.join("R.md")).unwrap(), b"[[S]]");
    }
}

#[test]
fn same_second_draft_recovery_preserves_each_edit_and_the_prior_snapshot() {
    let test = "same_second_draft_recovery_preserves_each_edit_and_the_prior_snapshot";
    let rel = Path::new("N.md");
    if let Some(root) = child_root(test) {
        let _a = watch::Stage::new(&root.join(rel), "pending A").unwrap();
        let _b = watch::Stage::new(&root.join(rel), "pending B").unwrap();
        std::process::exit(73);
    }
    let (v, app) = Vault::open(test, &[("N.md", b"original")]);
    let _cleanup = Vault(app.recovery_dir().unwrap());
    const SECOND: i64 = 1700000000;
    SNAP_SECOND.set(Some(SECOND));
    app.snapshot(rel, "prior snapshot");
    assert_eq!(app.snapshots(rel).len(), 1);
    drop(app);
    crash(test);
    DENY_DRAFT_MOVE.set(true);
    for _ in 0..2 {
        let app = reopen(&v.0);
        let versions: Vec<_> = app
            .snapshots(rel)
            .iter()
            .map(|s| fs::read(&s.path).unwrap())
            .collect();
        for payload in [b"prior snapshot".as_slice(), b"pending A", b"pending B"] {
            assert_eq!(
                versions.iter().filter(|b| b.as_slice() == payload).count(),
                1,
                "missing or duplicated snapshot {:?}",
                String::from_utf8_lossy(payload)
            );
        }
        assert_eq!(fs::read(v.0.join(rel)).unwrap(), b"original");
    }
    DENY_DRAFT_MOVE.set(false);
    SNAP_SECOND.set(None);
}

#[test]
fn interrupted_long_name_saves_recover_distinct_drafts_with_a_shared_prefix() {
    let test = "interrupted_long_name_saves_recover_distinct_drafts_with_a_shared_prefix";
    let names = ["a", "b"].map(|tail| format!("{}{tail}.md", "x".repeat(251)));
    if let Some(root) = child_root(test) {
        let _a =
            watch::Stage::new(&root.join(&names[0]), "draft A").expect("stage first 255-byte name");
        let _b = watch::Stage::new(&root.join(&names[1]), "draft B")
            .expect("stage second 255-byte name");
        std::process::exit(73);
    }
    let (v, app) = Vault::open(
        test,
        &[(&names[0], b"original A"), (&names[1], b"original B")],
    );
    drop(app);
    crash(test);
    for _ in 0..2 {
        let app = reopen(&v.0);
        let visible: Vec<_> = files(&v.0)
            .into_iter()
            .filter(|(path, _)| {
                path.components()
                    .all(|c| !c.as_os_str().to_string_lossy().starts_with('.'))
            })
            .collect();
        for ((name, original), pending) in names
            .iter()
            .zip([b"original A", b"original B"])
            .zip([b"draft A", b"draft B"])
        {
            assert_eq!(fs::read(v.0.join(name)).unwrap(), original);
            let beside = visible
                .iter()
                .filter(|(_, bytes)| bytes.as_slice() == pending)
                .count();
            let snapshots = app
                .snapshots(Path::new(name))
                .iter()
                .filter(|s| fs::read(&s.path).unwrap().as_slice() == pending)
                .count();
            assert_eq!(
                beside + snapshots,
                1,
                "each pending edit needs a discoverable copy"
            );
        }
    }
}

#[test]
fn merge_restart_after_target_and_first_backlink_were_rewritten() {
    let test = "merge_restart_after_target_and_first_backlink_were_rewritten";
    if let Some(root) = child_root(test) {
        let mut app = reopen(&root);
        app.open("S.md".into(), false);
        BEFORE_VAULT_WRITE.set(Some(|at| {
            if at.ends_with("Z.md") {
                std::process::exit(73);
            }
        }));
        app.merge_into("A.md".into());
        panic!("never reached the last backlink");
    }
    let (v, app) = Vault::open(
        test,
        &[
            ("A.md", b"before [[S|target label]]"),
            ("S.md", b"source [[S|own label]]"),
            ("B.md", b"[[S]]"),
            ("Z.md", b"[[S|last]]"),
            ("Other.md", b"unrelated"),
        ],
    );
    drop(app);
    crash(test);
    assert_eq!(fs::read(v.0.join("B.md")).unwrap(), b"[[A]]");
    assert_eq!(fs::read(v.0.join("Z.md")).unwrap(), b"[[S|last]]");
    for _ in 0..2 {
        let mut app = reopen(&v.0);
        if v.0.join("S.md").exists() {
            assert_eq!(
                fs::read(v.0.join("A.md")).unwrap(),
                b"before [[S|target label]]",
                "rollback must also undo the merged target"
            );
            assert_eq!(
                fs::read(v.0.join("S.md")).unwrap(),
                b"source [[S|own label]]"
            );
            assert_eq!(fs::read(v.0.join("B.md")).unwrap(), b"[[S]]");
            assert_eq!(fs::read(v.0.join("Z.md")).unwrap(), b"[[S|last]]");
            app.open("S.md".into(), false);
            app.merge_into("A.md".into());
        }
        assert_eq!(
            fs::read(v.0.join("A.md")).unwrap(),
            b"before [[A|target label]]\n\nsource [[A|own label]]"
        );
        assert!(
            !v.0.join("S.md").exists(),
            "source restored after its content and backlinks had committed"
        );
        assert_eq!(
            fs::read(v.0.join(".trash/S.md")).unwrap(),
            b"source [[S|own label]]"
        );
        for (name, want) in [("B.md", "[[A]]"), ("Z.md", "[[A|last]]")] {
            let text = fs::read_to_string(v.0.join(name)).unwrap();
            assert_eq!(text, want);
            assert_eq!(app.resolve(&md::wikilinks(&text)[0].0), Some("A.md".into()));
        }
        assert_eq!(fs::read(v.0.join("Other.md")).unwrap(), b"unrelated");
    }
}

// Audit 4: a merge whose target stands outside the vault, reached through a folder that is
// a link, is not begun: recovery would not finish it after an interruption.
#[cfg(unix)]
#[test]
fn merge_through_a_linked_folder_out_of_the_vault_is_not_begun() {
    let test = "merge_through_a_linked_folder_out_of_the_vault_is_not_begun";
    let outside = |root: &Path| root.with_file_name(format!("{}-outside", root.file_name().unwrap().to_string_lossy()));
    if let Some(root) = child_root(test) {
        let mut app = reopen(&root);
        assert!(app.note(Path::new("Linked/T.md")).is_some(), "the fixture's target is no note");
        app.open("S.md".into(), false);
        AT_PUBLICATION.set(Some(Box::new(|| std::process::exit(73))));
        app.merge_into("Linked/T.md".into());
        assert!(app.error.is_some(), "a declined merge must be explained");
        std::process::exit(74);
    }
    let (v, app) = Vault::open(test, &[("S.md", b"source"), ("Ref.md", b"[[S]]")]);
    drop(app);
    let external = Vault(outside(&v.0));
    fs::create_dir(&external.0).unwrap();
    fs::write(external.0.join("T.md"), "target").unwrap();
    std::os::unix::fs::symlink(&external.0, v.0.join("Linked")).unwrap();
    let before = (files(&v.0), files(&external.0));
    let output = child(test).output().unwrap();
    assert_eq!(output.status.code(), Some(74), "the merge was begun: {output:?}");
    for _ in 0..2 {
        let app = reopen(&v.0);
        assert!(app.error.is_none(), "{:?}", app.error);
        assert_eq!((files(&v.0), files(&external.0)), before);
        assert_eq!(app.resolve("S"), Some("S.md".into()));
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
        assert!(app.note(Path::new(source)).is_some() && app.note(Path::new(target)).is_some(), "{source} -> {target}");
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
