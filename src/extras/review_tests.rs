use super::*;
// the hooks of the core's file operations and parsers, where the tests set them
pub(crate) use notes_core::test_hooks::{
    AFTER_RENAME, AFTER_TRASH_MOVE, BEFORE_MERGE_REPLACE, BEFORE_RENAME, BEFORE_TRASH_MOVE,
};
pub(crate) use notes_core::test_hooks::{
    BASE_INDEX_ROWS, BEFORE_NEW_FILE, BEFORE_VAULT_WRITE, COPY_BYTES, DENY_SAVE, DENY_WATCH,
    MAX_COPY_READ, MOVE_BACKEND, NODE_VISITS, NOTE_VISITS, SANDBOX_DIR, SHORT_COPY, SNAP_SECOND,
    YAML_PARSES,
};
// (set by Unix tests alone: on Windows they would be imported for nothing)
#[cfg(unix)]
pub(crate) use notes_core::test_hooks::{COPY_ATTEMPT, DENY_COPY_MODE};

thread_local! {
    pub(crate) static AUTOSAVE_NOW: std::cell::Cell<Option<Instant>> = const { std::cell::Cell::new(None) };
    // The folder the save dialog of an export "answers" with; none: the dialog is cancelled.
    pub(crate) static EXPORT_DIR: std::cell::Cell<Option<PathBuf>> = const { std::cell::Cell::new(None) };
}

pub(crate) struct Vault(pub(crate) PathBuf);

impl Vault {
    pub(crate) fn open(name: &str, files: &[(&str, &[u8])]) -> (Self, App) {
        let vault =
            Self(notes_core::test_hooks::TestDir::new(&format!("nv-review-{name}")).handed_over());
        for (file, bytes) in files {
            fs::write(vault.0.join(file), bytes).unwrap();
        }
        let mut app = App::new();
        app.open_vault(vault.0.clone());
        *app.core.vault.watch_mut() = None;
        (vault, app)
    }
}

impl Drop for Vault {
    fn drop(&mut self) {
        notes_core::test_hooks::removed(&self.0);
    }
}

/// One Live Preview frame of a test: draws the note with `input`, then applies what it asked for.
pub(crate) fn live_frame(
    app: &mut App,
    ctx: &egui::Context,
    dir: &Path,
    rel: &Path,
    input: egui::RawInput,
) {
    let (palette, mut acts) = (pal(true), vec![]);
    ctx.run_ui(input, |ui| {
        let rx = Rx::new(&palette, 14.0, dir, &|_| None, &md::NoTexts);
        app.live_preview(ui, rel, &rx, &mut acts, &mut vec![]);
    })
    .textures_delta
    .clear();
    for act in acts {
        app.apply(act, ctx);
    }
}

#[test]
fn rename_rewrites_links_in_the_latest_disk_text() {
    let (vault, mut app) = Vault::open(
        "rename-external",
        &[("Links.md", b"See [[Old]]"), ("Old.md", b"note")],
    );
    let links = vault.0.join("Links.md");
    fs::write(&links, "See [[Old]]\nAdded elsewhere").unwrap();
    app.rename("Old.md".into(), "New".into());
    // in the vault at once; on disk, as it is there, once the frames after have written it
    let l = Path::new("Links.md");
    assert_eq!(
        app.core.vault.note(l).unwrap().text,
        "See [[New]]\nAdded elsewhere"
    );
    assert_eq!(
        fs::read_to_string(&links).unwrap(),
        "See [[Old]]\nAdded elsewhere"
    );
    app.relinks_written();
    assert_eq!(
        fs::read_to_string(&links).unwrap(),
        "See [[New]]\nAdded elsewhere"
    );

    // A sync write after the filesystem rename, before the backlink edits are saved.
    AFTER_RENAME.set(Some(|root| {
        fs::write(
            root.join("Links.md"),
            "Updated elsewhere: [[New]] and [[New#section]]",
        )
        .unwrap();
    }));
    app.rename("New.md".into(), "Final".into());
    assert_eq!(
        app.core.vault.note(l).unwrap().text,
        "Updated elsewhere: [[Final]] and [[Final#section]]"
    );
    app.relinks_written();
    assert_eq!(
        fs::read_to_string(links).unwrap(),
        "Updated elsewhere: [[Final]] and [[Final#section]]"
    );
}

#[test]
fn merge_only_retargets_links_that_resolve_to_the_source() {
    let (vault, mut app) = Vault::open(
        "merge-links",
        &[
            ("Old.md", b"unrelated"),
            ("New.md", b"destination"),
            ("Links.md", b"[[Old]] and [[Sub/Old#intro|source]]"),
        ],
    );
    fs::create_dir(vault.0.join("Sub")).unwrap();
    fs::write(vault.0.join("Sub/Old.md"), "source body").unwrap();
    app.rescan();
    app.open("Sub/Old.md".into(), false);
    app.merge_into("New.md".into());
    assert_eq!(
        fs::read_to_string(vault.0.join("New.md")).unwrap(),
        "destination\n\nsource body"
    );
    let links = fs::read_to_string(vault.0.join("Links.md")).unwrap();
    assert_eq!(links, "[[Old]] and [[New#intro|source]]");
}

#[test]
fn merge_stops_when_the_destination_changed_on_disk() {
    let (vault, mut app) = Vault::open(
        "merge-external",
        &[("Source.md", b"source"), ("Target.md", b"original")],
    );
    app.open("Source.md".into(), false);
    let target = vault.0.join("Target.md");
    fs::write(&target, "edited elsewhere").unwrap();
    app.merge_into("Target.md".into());
    assert_eq!(fs::read(target).unwrap(), b"edited elsewhere");
    assert_eq!(fs::read(vault.0.join("Source.md")).unwrap(), b"source");
}

#[test]
fn autosave_detects_an_external_revert_after_rescan() {
    let rel = Path::new("A.md");
    let (vault, mut app) = Vault::open("rescan-revert", &[("A.md", b"original")]);
    let file = vault.0.join(rel);
    app.set_text(rel, "first".into());
    app.flush();
    fs::write(&file, "second").unwrap();
    app.rescan();
    assert_eq!(app.core.vault.note(rel).unwrap().text, "second");

    app.set_text(rel, "local edit".into());
    fs::write(&file, "first").unwrap();
    app.flush();
    assert_eq!(fs::read(file).unwrap(), b"first");
    assert_eq!(app.core.vault.note(rel).unwrap().text, "local edit");
    assert!(app.core.vault.conflicts().contains(&rel.to_path_buf()));
}

#[test]
fn blank_line_between_tags_keeps_both_items_in_the_property() {
    let source = "---\ntags:\n  - one\n\n  - two\nstatus: open\n---\nbody";
    let (mut properties, _) = props::parse(source).unwrap();
    assert_eq!(props::tags(source), ["#one", "#two"]);
    properties.retain(|p| p.key != "tags");
    assert_eq!(
        props::replace(source, &properties),
        "---\nstatus: open\n---\nbody"
    );
}

#[test]
fn closed_note_keeps_no_saved_copies() {
    let (vault, mut app) = Vault::open(
        "note-bodies",
        &[
            ("A.md", b"original"),
            ("B.md", b"second"),
            ("C.md", b"unopened"),
        ],
    );
    let a = Path::new("A.md");
    app.open(a.into(), false);
    app.open("B.md".into(), true);
    app.open(a.into(), true);
    app.set_text(a, "saved".into());
    app.close_tab(app.core.ws.active);
    assert_eq!(fs::read(vault.0.join(a)).unwrap(), b"saved");
    assert_eq!(app.current().as_deref(), Some(Path::new("B.md")));
    assert_eq!(
        app.core.vault.note(Path::new("B.md")).unwrap().text,
        "second"
    );
    // every note's text is held for search and links; the copies made for saving are not
    assert!(
        !app.core.vault.seen().contains_key(a) && !app.core.vault.written().contains_key(a),
        "closed note baseline: {}, saved copy: {}",
        app.core.vault.seen().contains_key(a),
        app.core.vault.written().contains_key(a)
    );
}

#[test]
fn switching_vaults_releases_saved_note_baselines() {
    let (vault, mut app) = Vault::open("old-baselines", &[("A.md", b"original")]);
    let (next, _) = Vault::open("new-baselines", &[("B.md", b"other vault")]);
    let a = Path::new("A.md");
    app.set_text(a, "saved".into());
    assert!(app.switch_vault(next.0.clone()));
    assert_eq!(fs::read(vault.0.join(a)).unwrap(), b"saved");
    assert!(
        app.core.vault.seen().is_empty(),
        "the new vault still holds the previous vault's note text"
    );
}

#[test]
fn merge_preserves_attachment_and_source_note() {
    let pdf = b"%PDF-1.7\n\xff\n%%EOF";
    let (vault, mut app) = Vault::open("merge", &[("A.md", b"source"), ("Scan.pdf", pdf)]);
    app.open("A.md".into(), false);
    app.merge_into("Scan.pdf".into());
    assert_eq!(fs::read(vault.0.join("Scan.pdf")).unwrap(), pdf);
    assert_eq!(fs::read(vault.0.join("A.md")).unwrap(), b"source");
}

#[test]
fn rescan_before_watcher_keeps_both_canvas_edits() {
    let rel = Path::new("Board.canvas");
    let (vault, mut app) =
        Vault::open("rescan", &[("Board.canvas", br#"{"nodes":[],"edges":[]}"#)]);
    app.open(rel.into(), false);
    let view = app.canvases.get_mut(rel).unwrap();
    let mut node = canvas::Node::new("text", Vec2::ZERO, Vec2::splat(50.0));
    node.text = Some("local card".into());
    view.doc.nodes.push(node);
    view.dirty = true;

    let outside = r#"{"nodes":[],"edges":[],"version":"external"}"#;
    fs::write(vault.0.join(rel), outside).unwrap();
    app.rescan();
    assert_eq!(fs::read_to_string(vault.0.join(rel)).unwrap(), outside);
    assert_eq!(
        app.canvases[rel].doc.nodes[0].text.as_deref(),
        Some("local card")
    );
    assert!(app.core.vault.conflicts().contains(&rel.to_path_buf()));
}

// Locate the actual painted label so a layout or font change does not move the click.
fn frame(
    ctx: &egui::Context,
    events: Vec<egui::Event>,
    label: &str,
    draw: &mut impl FnMut(&mut egui::Ui),
) -> Option<Pos2> {
    frame_on(ctx, events, label, Vec2::new(1000.0, 700.0), draw)
}

/// `frame` on a screen of `size`.
fn frame_on(
    ctx: &egui::Context,
    events: Vec<egui::Event>,
    label: &str,
    size: Vec2,
    draw: &mut impl FnMut(&mut egui::Ui),
) -> Option<Pos2> {
    let input = egui::RawInput {
        focused: true,
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
        events,
        ..Default::default()
    };
    let mut out = ctx.run_ui(input, draw);
    out.textures_delta.clear();
    out.shapes.iter().find_map(|s| match &s.shape {
        egui::Shape::Text(t) if t.galley.text() == label => Some(t.visual_bounding_rect().center()),
        _ => None,
    })
}

/// The selection of the file recovery as a click on a row of its list leaves it: the entry
/// `id`, and the file of its snapshot of second `ts` (the first one listed where two
/// histories of the vault hold one of that second). Where the list has no such snapshot,
/// the file it would be: no row is that one, and nothing is shown or restored.
fn chosen(app: &App, id: &str, ts: i64) -> Option<(String, Option<PathBuf>)> {
    let name = format!("{ts}.md");
    let dirs = app
        .core
        .vault
        .snapshot_files()
        .into_iter()
        .find(|f| f.id == id)
        .map(|f| f.dirs)
        .unwrap_or_default();
    let listed = snaps_in(&dirs)
        .into_iter()
        .find(|s| s.ts == ts)
        .map(|s| s.path);
    let path = listed
        .or_else(|| dirs.first().map(|d| d.join(&name)))
        .unwrap_or_else(|| PathBuf::from(&name));
    Some((id.to_string(), Some(path)))
}

pub(crate) fn click_label(
    ctx: &egui::Context,
    label: &str,
    draw: impl FnMut(&mut egui::Ui),
) -> bool {
    click_label_on(ctx, label, Vec2::new(1000.0, 700.0), draw)
}

/// `click_label` on a screen of `size`: one that shows all of a long page.
pub(crate) fn click_label_on(
    ctx: &egui::Context,
    label: &str,
    size: Vec2,
    mut draw: impl FnMut(&mut egui::Ui),
) -> bool {
    frame_on(ctx, vec![], label, size, &mut draw);
    let Some(pos) = frame_on(ctx, vec![], label, size, &mut draw) else {
        return false;
    };
    frame_on(
        ctx,
        vec![egui::Event::PointerMoved(pos)],
        label,
        size,
        &mut draw,
    );
    for pressed in [true, false] {
        let event = egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        frame_on(ctx, vec![event], label, size, &mut draw);
    }
    true
}

#[test]
fn unreadable_snapshot_cannot_empty_note() {
    let rel = Path::new("A.md");
    let (vault, mut app) = Vault::open("restore", &[("A.md", b"original")]);
    let dir = app.core.vault.snap_dir(rel).unwrap();
    fs::create_dir_all(&dir).unwrap();
    let _recovery_cleanup = Vault(app.core.vault.recovery_dir().unwrap());
    let snapshot = dir.join("123.md");
    let ctx = egui::Context::default();
    let restore = |app: &mut App| {
        app.recovery_sel = chosen(app, "A.md", 123);
        click_label(&ctx, i18n::tr("Restore"), |ui| {
            app.recovery_ui(ui, &md::pal(false))
        })
    };

    fs::write(&snapshot, "recovered").unwrap();
    assert!(restore(&mut app));
    assert_eq!(fs::read(vault.0.join(rel)).unwrap(), b"recovered");

    fs::write(snapshot, [0xff]).unwrap();
    restore(&mut app);
    assert_eq!(
        fs::read(vault.0.join(rel)).unwrap(),
        b"recovered",
        "a snapshot read error must preserve the note"
    );
}

#[test]
fn editing_property_keeps_quoted_scalar_alias() {
    let rel = Path::new("A.md");
    let source = "---\nstatus: open\naliases: \"New York\"\n---\nbody";
    let mut app = App::new();
    app.core
        .vault
        .notes_mut()
        .push(Note::new(rel.into(), source.into()));
    let ctx = egui::Context::default();
    let mut draw = |ui: &mut egui::Ui| {
        app.properties_ui(ui, rel, true, &md::pal(false), &mut vec![]);
    };
    assert!(click_label(&ctx, "open", &mut draw));
    frame(&ctx, vec![egui::Event::Text("x".into())], "", &mut draw);
    let text = &app.core.vault.note(rel).unwrap().text;
    assert_ne!(
        text.lines().nth(1),
        Some("status: open"),
        "the status edit must have happened"
    );
    assert!(
        text.lines().any(|line| line == r#"aliases: "New York""#),
        "{text}"
    );
}

#[test]
fn editing_empty_quoted_key_preserves_its_yaml_name() {
    for suffix in ["", " # label"] {
        let src = format!("---\n\"display name\":{suffix}\n---\nbody");
        let (mut ps, _) = props::parse(&src).unwrap();
        assert_eq!(ps.len(), 1);
        // Keeping the key read-only is also safe.
        if matches!(ps[0].val, props::Val::Raw(_)) {
            assert_eq!(props::replace(&src, &ps), src);
            continue;
        }
        ps[0].val = props::Val::Text("Ada".into(), false);
        let out = props::replace(&src, &ps);
        let yaml = out
            .strip_prefix("---\n")
            .unwrap()
            .split_once("\n---")
            .unwrap()
            .0;
        let doc = yaml_rust2::YamlLoader::load_from_str(yaml).unwrap();
        assert_eq!(doc[0]["display name"].as_str(), Some("Ada"), "{out}");
    }
}

#[test]
#[cfg_attr(
    not(feature = "timing-tests"),
    ignore = "depends on real time: cargo test --features timing-tests"
)]
fn rename_cost_is_independent_of_attachment_position() {
    let measure = |index: usize| {
        let mut app = App::new();
        app.core.vault.files = (0..4096)
            .map(|i| PathBuf::from(format!("media/{i:04}.png")))
            .collect();
        let text = format!("![[{index:04}.png]]\n").repeat(1024) + "[[Old]]";
        app.core
            .vault
            .notes_mut()
            .push(Note::new("Links.md".into(), text));
        app.core
            .vault
            .notes_mut()
            .push(Note::new("Old.md".into(), String::new()));
        let remap = |p: &Path| (p == Path::new("Old.md")).then(|| PathBuf::from("New.md"));
        app.core.vault.link_index();
        (0..3)
            .map(|_| {
                let start = Instant::now();
                let edits = app.core.vault.relinked(&remap);
                let elapsed = start.elapsed();
                assert_eq!(edits.len(), 1);
                assert!(edits[0].1.ends_with("[[New]]"));
                elapsed
            })
            .min()
            .unwrap()
    };
    let first = measure(0);
    let last = measure(4095);
    assert!(
        last <= first * 8,
        "same rename, first attachment {first:?}, last attachment {last:?}"
    );
}

mod workflows;

mod merge_and_move;

mod merge_and_trash;

mod settings_paths;

mod open_boundaries;

mod filesystem_contracts;

mod recovery_identity;
mod sandbox_and_snapshot_names;

mod code_and_cards;

mod links_and_titles;

mod tasks_and_drafts;

#[cfg(unix)]
mod reconcile;
// closing the window: the question before quitting, its buttons, and what a window that stays holds
mod quitting;
// the file recovery restores only what it showed: the snapshot, the destination and the bytes
mod restore_binding;
// what was written down of a vault opened through a link is of the folder it was opened in
#[cfg(unix)]
// what git tells of the vault, in the file tree
mod git_tree;
// what waits on the remote: the colours of the file tree, the sync chip, the notice (not
// Unix alone, unlike `git_tree`)
mod git_sync;
// the left sidebar in a window of half the screen: closed, and shown from the ribbon
mod narrow_window;
// the work a frame does, counted (PERFPLAN.md, step 0)
mod frame_counts;
// what a frame shows of files comes from memory, or from a thread that reads them (PERFPLAN.md, step 1)
mod disk_out_of_drawing;
// a base computed once per change, its rows in sight drawn (PERFPLAN.md, step 2.1, 2.2)
mod bases_once;
// the search panel kept per query and brought up to date per change, on a thread where the
// vault is not small (PERFPLAN.md, step 2.5)
mod search_panel;
// the tags and the lines that link kept in the vault and brought up to date per change
// (PERFPLAN.md, steps 2.7, 2.8)
mod tags_and_link_lines;
// the reading view draws the blocks in sight only, the text at the top of the view still while
// the others are measured (PERFPLAN.md, step 3.3)
mod reading_view;
// Live Preview draws the blocks in sight only too, and its editor wherever it is (PERFPLAN.md,
// step 3.3)
mod live_view;
// the agent's transcript draws the rows in sight only, and sticks to its end (PERFPLAN.md, step 5)
mod agent_view;
// source mode highlighted once per change, a jump where the line is laid out (PERFPLAN.md, step 6)
mod source_mode;
// the quick switcher ranked once per query and change of the vault (PERFPLAN.md, step 6)
mod quick_switcher;
// the milliseconds of PERFPLAN.md, step 0: a benchmark, run on request (`perf_bench`)
#[cfg(feature = "timing-tests")]
mod perf_bench;
#[test]
fn audit_desktop_restore_press_release() {
    let (v, mut app) = Vault::open("audit-swap-on-click", &[("A.md", b"original")]);
    let dir = app.core.vault.snap_dir(Path::new("A.md")).unwrap();
    fs::create_dir_all(&dir).unwrap();
    let _cleanup = Vault(app.core.vault.recovery_dir().unwrap());
    let path = dir.join("123.md");
    fs::write(&path, "reviewed").unwrap();
    app.recovery_sel = chosen(&app, "A.md", 123);
    let ctx = egui::Context::default();
    let mut draw = |ui: &mut egui::Ui| app.recovery_ui(ui, &md::pal(false));
    frame(&ctx, vec![], "Restore", &mut draw);
    let pos = frame(&ctx, vec![], "Restore", &mut draw).unwrap();
    let button = |pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    frame(
        &ctx,
        vec![egui::Event::PointerMoved(pos), button(true)],
        "Restore",
        &mut draw,
    );
    fs::write(&path, "new unseen").unwrap();
    frame(&ctx, vec![button(false)], "Restore", &mut draw);
    assert_eq!(fs::read_to_string(v.0.join("A.md")).unwrap(), "original");
}
