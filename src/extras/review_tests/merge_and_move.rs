use super::*;

fn merge_with_sync_change(hook: fn(&Path), source: &str, target: &str, name: &str) {
    let (vault, mut app) = Vault::open(name, &[("S.md", b"source"), ("T.md", b"target"), ("Refs.md", b"[[S]]")]);
    let read = |name: &str| fs::read_to_string(vault.0.join(name)).unwrap();
    app.open("S.md".into(), false);
    BEFORE_TRASH_MOVE.set(Some(hook));
    app.merge_into("T.md".into());
    assert_eq!(read("T.md"), target);
    assert_eq!(read("S.md"), source);
    assert_eq!(read("Refs.md"), "[[S]]");
    assert!(app.error.is_some(), "the interrupted merge must surface the conflict");

    app.rescan();
    app.open("S.md".into(), false);
    app.merge_into("T.md".into());
    assert_eq!(read("T.md"), format!("{target}\n\n{source}"));
    assert!(!vault.0.join("S.md").exists());
    assert_eq!(app.core.vault.resolve(&md::wikilinks(&read("Refs.md"))[0].0), Some("T.md".into()));
}

#[test]
fn merge_detects_target_edit_during_trash_move() {
    merge_with_sync_change(
        |bin| fs::write(bin.parent().unwrap().parent().unwrap().join("T.md"), "synced target").unwrap(),
        "source",
        "synced target",
        "merge-target-race",
    );
}

#[test]
fn merge_detects_source_edit_during_trash_move() {
    merge_with_sync_change(
        |bin| fs::write(bin.parent().unwrap().parent().unwrap().join("S.md"), "synced source").unwrap(),
        "synced source",
        "target",
        "merge-source-race",
    );
}

#[test]
fn failed_merge_rollback_preserves_a_recreated_source_and_recovery_copy() {
    let (vault, mut app) = Vault::open("merge-rollback", &[("S.md", b"source"), ("T.md", b"target"), ("Refs.md", b"[[S]]")]);
    app.open("S.md".into(), false);
    AFTER_TRASH_MOVE.set(Some(|bin| {
        let root = bin.parent().unwrap().parent().unwrap();
        fs::write(root.join("S.md"), "new source from sync").unwrap();
        fs::rename(root.join("T.md"), root.join("saved-target")).unwrap();
        fs::create_dir(root.join("T.md")).unwrap();
    }));
    app.merge_into("T.md".into());
    assert_eq!(fs::read(vault.0.join("S.md")).unwrap(), b"new source from sync");
    assert_eq!(fs::read(vault.0.join(".trash/S.md")).unwrap(), b"source");
    assert_eq!(fs::read(vault.0.join("saved-target")).unwrap(), b"target");
    assert_eq!(fs::read(vault.0.join("Refs.md")).unwrap(), b"[[S]]");
    let (message, path) = app.error.as_ref().expect("report the recoverable source");
    let recovery = Path::new(".trash").join("S.md");
    assert!(
        message.contains(&rel_str(&recovery)) || path.as_ref().is_some_and(|p| p.ends_with(&recovery)),
        "the error should identify the recovery copy: {message}"
    );
}

pub(super) const BOARD: &[u8] = br#"{
    "nodes":[
        {"type":"file","id":"1","file":"Old.md","x":2.4,"y":-4.25,"width":70.5,"height":83.3,"plugin":{"pin":true}},
        {"type":"file","id":"2","file":"Old.md","x":0,"y":8,"width":52,"height":12},
        {"type":"file","id":"3","file":"Other.md","x":123456.789123456,"y":3,"width":60,"height":24}
    ],
    "edges":[{"id":"e","fromNode":"1","toNode":"3","label":"Old.md"}],
    "extension":{"title":"Old.md"}
}"#;

pub(super) fn board(bytes: &[u8]) -> serde_json::Value {
    serde_json::from_slice(bytes).unwrap()
}

// JSON coordinates may be printed as 8 or 8.0. Compare the entire document while
// accepting those equivalent spellings for geometry only.
pub(super) fn assert_canvas_eq(actual: &serde_json::Value, expected: &serde_json::Value) {
    let mut normalized = actual.clone();
    if let Some(nodes) = normalized["nodes"].as_array_mut() {
        for (i, node) in nodes.iter_mut().enumerate() {
            for field in ["x", "y", "width", "height"] {
                let want = &expected["nodes"][i][field];
                if want.is_number() && node[field].as_f64() == want.as_f64() {
                    node[field] = want.clone();
                }
            }
        }
    }
    assert_eq!(&normalized, expected);
}

#[test]
fn renaming_a_file_changes_only_matching_canvas_card_paths() {
    let (vault, mut app) = Vault::open(
        "canvas-lossless",
        &[("Old.md", b"source"), ("Other.md", b"other"), ("Closed.canvas", BOARD), ("Open.canvas", BOARD)],
    );
    app.open("Open.canvas".into(), false);
    app.rename("Old.md".into(), "New".into());
    let mut expected = board(BOARD);
    for i in [0, 1] {
        expected["nodes"][i]["file"] = "New.md".into();
    }
    for name in ["Closed.canvas", "Open.canvas"] {
        assert_canvas_eq(&board(&fs::read(vault.0.join(name)).unwrap()), &expected);
    }
}

/// The links in the text cards of an open and a closed canvas follow a rename, a move and a
/// merge as the links of a note do, to the note that was meant where two have its name; what
/// stands in code is no link, and nothing else of the canvas is another than it was.
#[test]
fn text_card_links_follow_a_rename_a_move_and_a_merge() {
    let links = |to: &str, path: &str| format!("[[{to}]], [[{to}|the plan]], [[{to}#Heading]], ![[{to}]], [rel]({path}), `[[Plan]]`");
    let text_board = |file: &str, text: String| {
        serde_json::json!({
            "nodes": [
                {"type": "file", "id": "1", "file": file, "x": 0, "y": 0, "width": 70, "height": 80, "plugin": {"pin": true}},
                {"type": "text", "id": "2", "text": text, "x": 0, "y": 100, "width": 70, "height": 80, "styleAttributes": {"border": "[[Plan]]"}}
            ],
            "edges": [{"id": "e", "fromNode": "1", "toNode": "2", "label": "[[Plan]]", "toEnd": "arrow"}],
            "extension": {"title": "[[Plan]]"}
        })
    };
    let before = text_board("Plan.md", links("Plan", "Plan.md")).to_string();
    let (vault, mut app) = Vault::open(
        "canvas-text-links",
        &[("Plan.md", b"plan"), ("Other.md", b"other"), ("Closed.canvas", before.as_bytes()), ("Open.canvas", before.as_bytes())],
    );
    for file in ["Archive/Plan.md", "Work/W.md"] {
        fs::create_dir(vault.0.join(file).parent().unwrap()).unwrap();
        fs::write(vault.0.join(file), "another").unwrap();
    }
    app.rescan();
    app.open("Open.canvas".into(), false);
    let check = |app: &App, file: &str, to: &str| {
        for name in ["Closed.canvas", "Open.canvas"] {
            let now = board(&fs::read(vault.0.join(name)).unwrap());
            assert_canvas_eq(&now, &text_board(file, links(to, file)));
            assert_eq!(app.core.vault.resolve(&md::wikilinks(now["nodes"][1]["text"].as_str().unwrap())[0].0), Some(file.into()), "{name}");
        }
    };
    app.rename("Plan.md".into(), "Road".into());
    check(&app, "Road.md", "Road");
    app.rename("Road.md".into(), "Plan".into());
    check(&app, "Plan.md", "Plan");
    app.move_path("Plan.md".into(), "Work".into());
    check(&app, "Work/Plan.md", "Work/Plan");
    app.open("Work/Plan.md".into(), false);
    app.merge_into("Other.md".into());
    check(&app, "Other.md", "Other");
}

fn block_board_write(vault: &Vault, app: &mut App) {
    let path = vault.0.join("Closed.canvas");
    BEFORE_VAULT_WRITE.set(Some(|p| {
        if p.file_name().unwrap() == "Closed.canvas" {
            BEFORE_VAULT_WRITE.set(None);
            fs::rename(p, p.with_extension("backup")).unwrap();
            fs::create_dir(p).unwrap();
        }
    }));
    app.rename("Old.md".into(), "New".into());
    BEFORE_VAULT_WRITE.set(None);
    assert!(path.is_dir() && vault.0.join("New.md").is_file());
}

fn retry_board(external_edit: bool, name: &str) {
    let original = br#"{"nodes":[{"id":"n","type":"file","file":"Old.md","x":0,"y":0,"width":80,"height":80}],"edges":[]}"#;
    let (vault, mut app) = Vault::open(name, &[("Old.md", b"source"), ("Closed.canvas", original)]);
    let rel = Path::new("Closed.canvas");
    let path = vault.0.join(rel);
    // A directory at the destination makes the real filesystem write fail until we restore the file.
    block_board_write(&vault, &mut app);
    fs::remove_dir(&path).unwrap();
    fs::rename(path.with_extension("backup"), &path).unwrap();
    let mut expected = board(original);
    if external_edit {
        expected["sync"] = "keep this edit".into();
        fs::write(&path, serde_json::to_vec(&expected).unwrap()).unwrap();
    }
    app.flush();
    let actual = board(&fs::read(&path).unwrap());
    if external_edit && app.core.vault.conflicts().iter().any(|p| p == rel) {
        assert_eq!(actual, expected, "leave the external version intact during conflict resolution");
        let pending = app.pending_text(rel).expect("retain the pending card update");
        assert_eq!(board(pending.as_bytes())["nodes"][0]["file"], "New.md");
    } else {
        expected["nodes"][0]["file"] = "New.md".into();
        assert_eq!(actual, expected);
        app.flush();
        assert_eq!(board(&fs::read(&path).unwrap()), expected);
        assert!(
            !app.canvases.contains_key(rel) && !app.core.vault.known().contains_key(rel),
            "a closed board that finished its retry should release its view and baseline"
        );
    }
}

#[test]
fn closed_canvas_retries_a_failed_card_update() {
    retry_board(false, "canvas-retry");
}

#[test]
fn closed_canvas_retry_preserves_an_intervening_sync_edit() {
    retry_board(true, "canvas-retry-sync");
}

#[test]
fn folder_move_destination_checks_scale_with_notes_and_moved_paths() {
    let measure = |n| {
        let mut app = App::new();
        for i in 0..n {
            for folder in ["Old", "Other"] {
                let path = format!("{folder}/Item-{i}.md");
                app.core.vault.files.push(path.clone().into());
                app.core.vault.notes_mut().push(Note::new(path.into(), String::new()));
            }
        }
        let last = n - 1;
        app.core.vault.notes_mut()
            .push(Note::new("Refs.md".into(), format!("[[Old/Item-0]] [[Old/Item-{last}]] [[Other/Item-{last}]]")));
        let remap = |p: &Path| p.strip_prefix("Old").ok().map(|tail| Path::new("New").join(tail));
        let notes = app.core.vault.notes().len();
        NOTE_VISITS.set(0);
        let edits = app.core.vault.relinked(&remap);
        let visits = NOTE_VISITS.get();
        assert_eq!(
            edits,
            vec![("Refs.md".into(), format!("[[New/Item-0]] [[New/Item-{last}]] [[Other/Item-{last}]]"))]
        );
        (visits, 4 * (notes + n))
    };
    let results = [measure(32), measure(128)];
    assert!(
        results.iter().all(|(actual, budget)| actual <= budget),
        "(candidate visits, budget): {results:?}"
    );
}

fn check_staging_ownership(name: &str, abort: bool) {
    let draft = b"\x00unrelated draft\xff";
    let (vault, mut app) = Vault::open(
        name,
        &[("S.md", b"source"), ("T.md", b"target"), ("Refs.md", b"[[S]]"), (".T.md.merging", draft)],
    );
    app.open("S.md".into(), false);
    if abort {
        BEFORE_TRASH_MOVE.set(Some(|bin| fs::write(bin.parent().unwrap().parent().unwrap().join("T.md"), "sync").unwrap()));
    }
    app.merge_into("T.md".into());
    assert_eq!(fs::read(vault.0.join(".T.md.merging")).ok().as_deref(), Some(draft.as_slice()));
    if abort {
        assert_eq!(fs::read(vault.0.join("T.md")).unwrap(), b"sync");
        assert_eq!(fs::read(vault.0.join("S.md")).unwrap(), b"source");
        assert_eq!(fs::read(vault.0.join("Refs.md")).unwrap(), b"[[S]]");
    } else {
        assert_eq!(fs::read(vault.0.join("T.md")).unwrap(), b"target\n\nsource");
        assert_eq!(fs::read(vault.0.join(".trash/S.md")).unwrap(), b"source");
        let refs = fs::read_to_string(vault.0.join("Refs.md")).unwrap();
        assert_eq!(app.core.vault.resolve(&md::wikilinks(&refs)[0].0), Some("T.md".into()));
    }
}

#[test]
fn successful_merge_preserves_preexisting_staging_file() {
    check_staging_ownership("stage-success", false);
}

#[test]
fn aborted_merge_preserves_preexisting_staging_file() {
    check_staging_ownership("stage-abort", true);
}

#[test]
fn merge_preserves_target_replaced_after_staging() {
    let (vault, mut app) = Vault::open("stage-replace", &[("S.md", b"source"), ("T.md", b"before"), ("Refs.md", b"[[S]]")]);
    app.open("S.md".into(), false);
    BEFORE_MERGE_REPLACE.set(Some(|target| {
        // Same size as the previous contents. Model a sync client publishing a complete file.
        let incoming = target.with_extension("incoming");
        fs::write(&incoming, "latest").unwrap();
        fs::rename(incoming, target).unwrap();
    }));
    app.merge_into("T.md".into());
    assert!(BEFORE_MERGE_REPLACE.take().is_none(), "the replacement boundary must have been reached");
    check_concurrent_merge(&vault, &mut app);
}

#[test]
fn merge_preserves_write_through_an_already_open_target_handle() {
    use std::io::Write;
    let (vault, mut app) = Vault::open("held-target", &[("S.md", b"source"), ("T.md", b"before"), ("Refs.md", b"[[S]]")]);
    app.open("S.md".into(), false);
    let mut handle = fs::OpenOptions::new().write(true).open(vault.0.join("T.md")).unwrap();
    AT_PUBLICATION.set(Some(Box::new(move || handle.write_all(b"latest").unwrap())));
    app.merge_into("T.md".into());
    assert!(AT_PUBLICATION.take().is_none());
    check_concurrent_merge(&vault, &mut app);
}

fn check_concurrent_merge(vault: &Vault, app: &mut App) {
    let read = |name: &str| fs::read_to_string(vault.0.join(name)).unwrap();
    let committed = read("T.md");
    if committed == "before\n\nsource" {
        // Atomic replacement may detect the conflict by inspecting the displaced file.
        // A completed merge is safe only if that exact version is recoverable by the user.
        assert_reported_copy(vault, app, Path::new("T.md"), b"latest");
    } else if committed != "latest\n\nsource" {
        assert_eq!(read("T.md"), "latest", "preserve the concurrent edit on conflict");
        assert_eq!(read("S.md"), "source");
        assert_eq!(read("Refs.md"), "[[S]]");
        assert!(app.error.is_some());
        app.rescan();
        app.open("S.md".into(), false);
        app.merge_into("T.md".into());
        assert_eq!(read("T.md"), "latest\n\nsource");
    }
    assert!(!vault.0.join("S.md").exists());
    assert_eq!(app.core.vault.resolve(&md::wikilinks(&read("Refs.md"))[0].0), Some("T.md".into()));
}

#[test]
fn closed_board_preserves_sync_update_at_the_card_write_boundary() {
    let (vault, mut app) = Vault::open("board-write-race", &[("Old.md", b"source"), ("Other.md", b"other"), ("Board.canvas", BOARD)]);
    fn sync(doc: &mut serde_json::Value) {
        doc["extension"]["from_sync"] = "keep".into();
        doc["nodes"][1]["file"] = "Other.md".into();
        doc["edges"][0]["label"] = "sync label".into();
    }
    BEFORE_VAULT_WRITE.set(Some(|p| {
        if p.file_name().unwrap() == "Board.canvas" {
            BEFORE_VAULT_WRITE.set(None);
            let mut doc = board(&fs::read(p).unwrap());
            sync(&mut doc);
            fs::write(p, serde_json::to_vec(&doc).unwrap()).unwrap();
        }
    }));
    app.rename("Old.md".into(), "New".into());
    assert!(BEFORE_VAULT_WRITE.take().is_none());
    let rel = Path::new("Board.canvas");
    let mut expected = board(BOARD);
    sync(&mut expected);
    app.flush();
    let actual = board(&fs::read(vault.0.join(rel)).unwrap());
    if app.core.vault.conflicts().iter().any(|p| p == rel) {
        assert_eq!(actual, expected);
        let pending = app.pending_text(rel).expect("the local rename is still recoverable");
        assert_eq!(board(pending.as_bytes())["nodes"][0]["file"], "New.md");
    } else {
        expected["nodes"][0]["file"] = "New.md".into();
        assert_eq!(actual, expected);
    }
}

fn leave_with_blocked_board(name: &str, switch: bool) {
    let (vault, mut app) = Vault::open(name, &[("Old.md", b"source"), ("Closed.canvas", BOARD)]);
    let (other, _) = Vault::open(&format!("{name}-other"), &[("Closed.canvas", BOARD)]);
    let rel = Path::new("Closed.canvas");
    let snapshots = app.core.vault.snap_dir(rel).unwrap();
    let _cleanup = Vault(app.core.vault.recovery_dir().unwrap());
    block_board_write(&vault, &mut app);
    let left = if switch {
        let switched = app.switch_vault(other.0.clone());
        if switched {
            assert_eq!(app.core.vault.root.as_ref(), Some(&other.0));
            app.flush();
            assert_eq!(fs::read(other.0.join(rel)).unwrap(), BOARD);
        }
        switched
    } else {
        app.manage = true;
        let ctx = egui::Context::default();
        let mut frame = eframe::Frame::_new_kittest();
        let mut input = egui::RawInput::default();
        input
            .viewports
            .entry(egui::ViewportId::ROOT)
            .or_default()
            .events
            .push(egui::ViewportEvent::Close);
        let mut out = ctx.run_ui(input, |ui| eframe::App::ui(&mut app, ui, &mut frame));
        out.textures_delta.clear(); // egui panics when a frame's textures are dropped unhandled
        let allowed = !out.viewport_output.values().any(|v| v.commands.contains(&egui::ViewportCommand::CancelClose));
        if allowed {
            eframe::App::on_exit(&mut app);
        }
        allowed
    };
    let path = vault.0.join(rel);
    fs::remove_dir(&path).unwrap();
    fs::rename(path.with_extension("backup"), &path).unwrap();
    if left {
        // Drop all process-local state. A repair journal must replay when the original vault reopens.
        drop(app);
        app = App::new();
        assert!(app.open_vault(vault.0.clone()));
    }
    assert_eq!(app.core.vault.root.as_ref(), Some(&vault.0));
    app.flush();
    let mut expected = board(BOARD);
    for i in [0, 1] {
        expected["nodes"][i]["file"] = "New.md".into();
    }
    let disk = board(&fs::read(&path).unwrap());
    if disk != expected {
        // A saved recovery draft is also a safe outcome when leaving was permitted.
        assert!(
            left,
            "leaving was blocked, but the retained repair did not succeed after the obstruction cleared"
        );
        let recovered = [vault.0.as_path(), snapshots.as_path()]
            .iter()
            .filter_map(|dir| fs::read_dir(dir).ok())
            .flatten()
            .flatten()
            .filter_map(|e| fs::read(e.path()).ok())
            .filter_map(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
            .any(|doc| doc == expected);
        assert!(recovered, "leaving lost the pending rename: no repaired board or recovery draft survived");
    }
    assert_eq!(fs::read(other.0.join(rel)).unwrap(), BOARD, "repairs belong to their original vault");
}

#[test]
fn quitting_with_a_blocked_canvas_repair_retains_a_recoverable_board() {
    leave_with_blocked_board("canvas-quit", false);
}

#[test]
fn switching_vaults_with_a_blocked_canvas_repair_retains_a_recoverable_board() {
    leave_with_blocked_board("canvas-switch", true);
}

#[test]
fn idle_autosave_retries_card_repair_without_an_unrelated_dirty_note() {
    let (vault, mut app) = Vault::open("idle-card-retry", &[("Old.md", b"source"), ("Closed.canvas", BOARD)]);
    block_board_write(&vault, &mut app);
    let path = vault.0.join("Closed.canvas");
    fs::remove_dir(&path).unwrap();
    fs::rename(path.with_extension("backup"), &path).unwrap();

    app.manage = true;
    let ctx = egui::Context::default();
    let mut frame = eframe::Frame::_new_kittest();
    let start = Instant::now();
    for minutes in [1, 2] {
        AUTOSAVE_NOW.set(Some(start + Duration::from_secs(60 * minutes)));
        ctx.run_ui(Default::default(), |ui| eframe::App::ui(&mut app, ui, &mut frame))
            .textures_delta
            .clear();
    }
    AUTOSAVE_NOW.set(None);
    let mut expected = board(BOARD);
    for i in [0, 1] {
        expected["nodes"][i]["file"] = "New.md".into();
    }
    assert_canvas_eq(&board(&fs::read(path).unwrap()), &expected);
}

fn assert_reported_copy(vault: &Vault, app: &App, rel: &Path, bytes: &[u8]) {
    let (message, reported) = app.error.as_ref().expect("the save silently displaced a concurrent version");
    let mut dirs = vec![vault.0.clone()];
    if let Some(dir) = app.core.vault.snap_dir(rel) {
        dirs.push(dir);
    }
    let mut found = false;
    while let Some(dir) = dirs.pop() {
        for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if entry.file_type().unwrap().is_dir() {
                dirs.push(path);
            } else if fs::read(&path).ok().as_deref() == Some(bytes) {
                let relative = path.strip_prefix(&vault.0).unwrap_or(&path);
                found |= message.contains(&rel_str(relative)) || reported.as_ref().is_some_and(|p| p == &path || p == relative);
            }
        }
    }
    assert!(found, "the reported recovery file must contain the exact displaced edit");
}

#[derive(Clone, Copy, Debug)]
enum ExternalWrite {
    ReplacePath,
    ThroughOpenHandle,
}

fn guarded_save_race(name: &str, write: ExternalWrite) {
    for deny_stage in [false, true] {
        guarded_save_with_stage_access(name, write, deny_stage);
    }
}

fn guarded_save_with_stage_access(name: &str, write: ExternalWrite, deny_stage: bool) {
    let (initial, external) = match name {
        "N.md" => (b"title\noriginal body".as_slice(), "title\nsync body"),
        "B.canvas" => (br#"{"nodes":[],"edges":[]}"#.as_slice(), r#"{"nodes":[],"edges":[],"sync":"external"}"#),
        "B.base" => (b"views:\n  - type: table\n".as_slice(), "views:\n  - type: table\nsync: external\n"),
        _ => unreachable!(),
    };
    let rel = Path::new(name);
    let (vault, mut app) = Vault::open(&format!("guarded-{name}-{write:?}-{deny_stage}"), &[(name, initial)]);
    app.open(rel.into(), false);
    match rel.extension().unwrap().to_str().unwrap() {
        "md" => app.set_text(rel, "my changed title\noriginal body".into()),
        "canvas" => {
            let view = app.canvases.get_mut(rel).unwrap();
            view.doc.extra.insert("local".into(), "my edit".into());
            view.dirty = true;
        }
        "base" => {
            app.bases.get_mut(rel).unwrap().0.edit(|h| {
                h.insert(yaml_rust2::Yaml::String("local".into()), yaml_rust2::Yaml::String("my edit".into()));
            });
            app.core.vault.dirty_mut().insert(rel.into(), Instant::now());
        }
        _ => unreachable!(),
    }
    let local = app.pending_text(rel).unwrap();
    let path = vault.0.join(rel);
    let action: Box<dyn FnOnce()> = match write {
        ExternalWrite::ReplacePath => {
            let dest = path.clone();
            Box::new(move || {
                let incoming = dest.with_extension("incoming");
                fs::write(&incoming, external).unwrap();
                fs::rename(incoming, dest).unwrap();
            })
        }
        ExternalWrite::ThroughOpenHandle => {
            use std::io::Write;
            let mut handle = fs::OpenOptions::new().write(true).open(&path).unwrap();
            Box::new(move || {
                handle.set_len(0).unwrap();
                handle.write_all(external.as_bytes()).unwrap();
            })
        }
    };
    AT_PUBLICATION.set(Some(action));
    DENY_STAGE.set(deny_stage);
    app.flush();
    DENY_STAGE.set(false);
    if AT_PUBLICATION.take().is_some() {
        assert!(deny_stage, "the normal publication boundary was never reached");
        assert_eq!(fs::read(&path).unwrap(), initial);
        assert_eq!(app.pending_text(rel).as_deref(), Some(local.as_str()));
        assert!(app.error.is_some());
        app.flush();
        assert_eq!(fs::read_to_string(path).unwrap(), local);
        return;
    }
    app.rescan();
    app.flush();
    let disk = fs::read_to_string(path).unwrap();
    if disk == external {
        assert!(app.core.vault.conflicts().iter().any(|r| r == rel));
        assert_eq!(app.pending_text(rel).as_deref(), Some(local.as_str()));
    } else if disk == local {
        assert_reported_copy(&vault, &app, rel, external.as_bytes());
    } else {
        // A clean rebase is also safe. Check the complete resulting document.
        match rel.extension().unwrap().to_str().unwrap() {
            "md" => assert_eq!(disk, "my changed title\nsync body"),
            "canvas" => {
                let mut expected = board(external.as_bytes());
                expected["local"] = "my edit".into();
                assert_canvas_eq(&board(disk.as_bytes()), &expected);
            }
            "base" => {
                let mut expected = yaml_rust2::YamlLoader::load_from_str(external).unwrap();
                expected[0]
                    .as_mut_hash()
                    .unwrap()
                    .insert(yaml_rust2::Yaml::String("local".into()), yaml_rust2::Yaml::String("my edit".into()));
                assert_eq!(yaml_rust2::YamlLoader::load_from_str(&disk).unwrap(), expected);
            }
            _ => unreachable!(),
        }
    }
}

#[test]
fn guarded_note_save_preserves_both_edits_at_publication() {
    guarded_save_race("N.md", ExternalWrite::ReplacePath);
}

#[test]
fn guarded_note_save_preserves_edits_through_an_open_handle() {
    guarded_save_race("N.md", ExternalWrite::ThroughOpenHandle);
}

#[test]
fn guarded_canvas_save_preserves_both_edits_at_publication() {
    guarded_save_race("B.canvas", ExternalWrite::ReplacePath);
}

#[test]
fn guarded_canvas_save_preserves_edits_through_an_open_handle() {
    guarded_save_race("B.canvas", ExternalWrite::ThroughOpenHandle);
}

#[test]
fn guarded_base_save_preserves_both_edits_at_publication() {
    guarded_save_race("B.base", ExternalWrite::ReplacePath);
}

#[test]
fn guarded_base_save_preserves_edits_through_an_open_handle() {
    guarded_save_race("B.base", ExternalWrite::ThroughOpenHandle);
}

#[test]
fn directory_replacing_merge_target_keeps_its_path_and_children() {
    let (vault, mut app) = Vault::open("merge-directory", &[("S.md", b"source"), ("T.md", b"target"), ("Refs.md", b"[[S]]")]);
    app.open("S.md".into(), false);
    BEFORE_MERGE_REPLACE.set(Some(|path| {
        fs::rename(path, path.with_extension("prior")).unwrap();
        fs::create_dir_all(path.join("nested")).unwrap();
        fs::write(path.join("nested/child"), b"\x00sync\xff").unwrap();
    }));
    app.merge_into("T.md".into());
    assert!(BEFORE_MERGE_REPLACE.take().is_none());
    assert_eq!(fs::read(vault.0.join("T.md/nested/child")).ok().as_deref(), Some(b"\x00sync\xff".as_slice()));
    assert_eq!(fs::read(vault.0.join("T.prior")).unwrap(), b"target");
    assert_eq!(fs::read(vault.0.join("S.md")).unwrap(), b"source");
    assert_eq!(fs::read(vault.0.join("Refs.md")).unwrap(), b"[[S]]");
    assert!(app.error.is_some());
}

const REF_FILES: [&str; 2] = ["Refs-A.md", "Refs-B.md"];
const ORIGINAL_REFS: &str = "prefix [[S#section|source label]] / [[Other|keep]] suffix";

fn assert_merge_state(root: &Path, app: &App, committed: bool) {
    let read = |file: &str| fs::read_to_string(root.join(file)).unwrap();
    let target = if committed { "T.md" } else { "S.md" };
    if committed {
        assert_eq!(read("T.md"), "target\n\nsource", "the merge appends exactly once");
        assert!(
            matches!(fs::symlink_metadata(root.join("S.md")), Err(e) if e.kind() == std::io::ErrorKind::NotFound),
            "a committed merge retires the source"
        );
    } else {
        assert_eq!(read("T.md"), "target");
        assert_eq!(read("S.md"), "source");
    }
    assert_eq!(read("Other.md"), "unrelated");
    for file in REF_FILES {
        let text = read(file);
        if !committed {
            assert_eq!(text, ORIGINAL_REFS, "rollback must preserve the original {file}");
        }
        let links = md::wikilinks(&text);
        assert_eq!(links.len(), 2, "{file}: {text}");
        assert_eq!(app.core.vault.resolve(&links[0].0).as_deref(), Some(Path::new(target)), "{file}: {text}");
        assert_eq!(app.core.vault.resolve(&links[1].0).as_deref(), Some(Path::new("Other.md")), "{file}: {text}");
        assert_eq!(text, ORIGINAL_REFS.replacen("[[S#", &format!("[[{}#", links[0].0), 1));
    }
}

#[test]
fn interrupted_merge_reopens_with_a_complete_target_and_recoverable_source() {
    interrupt_merge("interrupted_merge_reopens_with_a_complete_target_and_recoverable_source", false);
}

#[test]
fn interruption_during_backlink_writes_recovers_the_entire_merge() {
    interrupt_merge("interruption_during_backlink_writes_recovers_the_entire_merge", true);
}

fn interrupt_merge(test: &str, during_backlinks: bool) {
    const PARENT_PID: &str = "NOTESVAULT_INTERRUPTED_MERGE_TEST_PARENT_PID";
    if let Ok(pid) = std::env::var(PARENT_PID) {
        let pid: u32 = pid.parse().unwrap();
        let root = std::env::temp_dir().join(format!("nv-review-{test}-{pid}"));
        let mut app = App::new();
        assert!(app.open_vault(root.clone()));
        assert_merge_state(&root, &app, false);
        app.open("S.md".into(), false);
        if during_backlinks {
            // Let one reference save and interrupt the next, regardless of their write order.
            BEFORE_VAULT_WRITE.set(Some(|path| {
                if REF_FILES.iter().any(|name| path.ends_with(name)) {
                    BEFORE_VAULT_WRITE.set(Some(|next| {
                        if REF_FILES.iter().any(|name| next.ends_with(name)) {
                            std::process::exit(73);
                        }
                    }));
                }
            }));
        } else {
            AT_PUBLICATION.set(Some(Box::new(|| std::process::exit(73))));
        }
        app.merge_into("T.md".into());
        panic!("child did not reach the requested interruption point");
    }
    let (vault, app) = Vault::open(
        test,
        &[
            ("S.md", b"source"),
            ("T.md", b"target"),
            ("Other.md", b"unrelated"),
            (REF_FILES[0], ORIGINAL_REFS.as_bytes()),
            (REF_FILES[1], ORIGINAL_REFS.as_bytes()),
        ],
    );
    drop(app);
    let name = format!("{}::{test}", module_path!().split_once("::").unwrap().1);
    // (under the gate of the claims: `notes_core::test_hooks::FORKS`)
    let output = notes_core::test_hooks::output(
        std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", &name])
            .env(PARENT_PID, std::process::id().to_string()),
    )
    .unwrap();
    assert_eq!(output.status.code(), Some(73), "child output: {output:?}");

    for restart in 0..2 {
        let mut app = App::new();
        assert!(app.open_vault(vault.0.clone()));
        let dest = fs::read_to_string(vault.0.join("T.md")).expect("recovery must restore the destination path");
        let committed = dest == "target\n\nsource";
        assert_merge_state(&vault.0, &app, committed);
        if !committed {
            assert_eq!(restart, 0, "the second restart must preserve the successful retry");
            app.open("S.md".into(), false);
            app.merge_into("T.md".into());
            assert_merge_state(&vault.0, &app, true);
        }
    }
}

#[test]
fn repair_only_boards_are_released_after_each_rename_while_visible_boards_stay_open() {
    let names: Vec<_> = (0..40).map(|i| format!("Board-{i:02}.canvas")).collect();
    let mut files: Vec<_> = names.iter().map(|name| (name.as_str(), BOARD)).collect();
    files.extend([("Old.md", b"source".as_slice()), ("Other.md", b"other".as_slice())]);
    let (vault, mut app) = Vault::open("resident-boards", &files);
    app.open(names[0].clone().into(), false);
    app.pop_out();
    app.open(names[1].clone().into(), false);
    app.split(false);
    app.open(names[2].clone().into(), false);
    let mut retained = Vec::new();
    for (from, to) in [("Old.md", "New"), ("New.md", "Final")] {
        app.rename(from.into(), to.into());
        let mut expected = board(BOARD);
        for i in [0, 1] {
            expected["nodes"][i]["file"] = format!("{to}.md").into();
        }
        for name in &names {
            assert_canvas_eq(&board(&fs::read(vault.0.join(name)).unwrap()), &expected);
        }
        assert!(app.core.vault.dirty().is_empty() && app.core.vault.conflicts().is_empty());
        for open in &names[..3] {
            let rel = Path::new(open);
            assert_canvas_eq(&serde_json::to_value(&app.canvases[rel].doc).unwrap(), &expected);
            assert_canvas_eq(&board(app.core.vault.known()[rel].as_bytes()), &expected);
        }
        retained.push((app.canvases.len(), app.core.vault.known().len()));
    }
    assert_eq!(retained, [(3, 3); 2], "only boards open in a pane or pop-out need views and save baselines");
}

fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).filter(|n| !n.starts_with('.')).collect();
    names.sort();
    names
}

/// A name that differs in case only is a rename like any other, also where the volume takes
/// both names for one file: the file, its tab, the session and the links follow.
#[test]
fn case_only_rename_gives_the_file_its_new_name() {
    let (vault, mut app) = Vault::open("case-rename", &[("plan.md", b"body"), ("Links.md", b"See [[plan]] and [[sub/inner]]")]);
    fs::create_dir(vault.0.join("sub")).unwrap();
    fs::write(vault.0.join("sub/inner.md"), "inner").unwrap();
    app.rescan();
    app.open("sub/inner.md".into(), false);
    app.open("plan.md".into(), true);

    app.rename("plan.md".into(), "Plan".into());
    assert!(app.error.is_none());
    assert_eq!(names(&vault.0), ["Links.md", "Plan.md", "sub"]);
    assert_eq!(fs::read_to_string(vault.0.join("Plan.md")).unwrap(), "body");
    assert_eq!(app.current().as_deref(), Some(Path::new("Plan.md")));
    assert!(app.core.vault.note(Path::new("Plan.md")).is_some() && app.core.vault.note(Path::new("plan.md")).is_none());
    assert!(app.session().ends_with("\tPlan.md"), "{}", app.session());
    assert_eq!(app.core.vault.resolve("plan").as_deref(), Some(Path::new("Plan.md")));

    // a folder, with an open note inside
    app.relocate(Path::new("sub"), Path::new("Sub"));
    assert!(app.error.is_none());
    assert_eq!(names(&vault.0), ["Links.md", "Plan.md", "Sub"]);
    assert!(app.session().contains("\tSub/inner.md\n"), "{}", app.session());
    assert_eq!(fs::read_to_string(vault.0.join("Sub/inner.md")).unwrap(), "inner");
    let links = fs::read_to_string(vault.0.join("Links.md")).unwrap();
    assert_eq!(app.core.vault.resolve("Sub/inner").as_deref(), Some(Path::new("Sub/inner.md")));
    for link in links.split("[[").skip(1).map(|l| l.split_once("]]").unwrap().0) {
        assert!(app.core.vault.resolve(link).is_some(), "{links}");
    }
}

/// A name that is taken stays taken: by another file whose name differs in case only, by
/// another name of the same file (a hard link), and by a link to it.
#[cfg(unix)]
#[test]
fn case_only_rename_replaces_nothing() {
    let (vault, mut app) = Vault::open("case-collision", &[("plan.md", b"body"), ("other.md", b"other")]);
    let at = |name: &str| vault.0.join(name);
    fs::hard_link(at("plan.md"), at("hard.md")).unwrap();
    std::os::unix::fs::symlink("plan.md", at("alias.md")).unwrap();
    app.rescan();
    let before = names(&vault.0);
    let folds = at("PLAN.MD").exists(); // the volume ignores case

    let mut taken = vec!["other", "hard", "alias"];
    if folds {
        taken.extend(["Other", "HARD", "Alias"]);
    }
    for name in taken {
        app.rename("plan.md".into(), name.into());
        app.error = None; // told or not: nothing moved
        assert_eq!(names(&vault.0), before, "{name}");
        assert_eq!(fs::read_to_string(at("other.md")).unwrap(), "other");
        assert_eq!(fs::read_to_string(at("plan.md")).unwrap(), "body");
        assert!(fs::symlink_metadata(at("alias.md")).unwrap().is_symlink() && sys::same_file(&at("plan.md"), &at("hard.md")));
        assert!(app.core.vault.note(Path::new("plan.md")).is_some());
    }
    // and the hard link's own name still changes in case
    app.rename("hard.md".into(), "Hard".into());
    assert!(names(&vault.0).contains(&"Hard.md".to_string()) && at("plan.md").is_file());
}

/// What was asked about one vault's file is not asked of the next vault's file of that name.
#[test]
fn switching_vaults_drops_the_pending_delete_and_tree_rename() {
    let (_vault, mut app) = Vault::open("pending-from", &[("Plan.md", b"mine")]);
    let (next, _) = Vault::open("pending-to", &[("Plan.md", b"theirs")]);
    app.confirm_delete = Some("Plan.md".into());
    app.renaming = Some(("Plan.md".into(), "Draft".into()));
    assert!(app.switch_vault(next.0.clone()));
    assert!(app.confirm_delete.is_none() && app.renaming.is_none());
    assert_eq!(names(&next.0), ["Plan.md"]);
}
