use super::*;

thread_local! {
    pub(crate) static MOVE_BACKEND: std::cell::Cell<Option<std::io::ErrorKind>> = const { std::cell::Cell::new(None) };
    pub(crate) static UNLINK_ACTION: std::cell::Cell<Option<fn(&Path) -> std::io::Result<()>>> = const { std::cell::Cell::new(None) };
    pub(crate) static COPY_ATTEMPT: std::cell::Cell<Option<fn(&Path)>> = const { std::cell::Cell::new(None) };
    pub(crate) static MAX_COPY_READ: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    pub(crate) static COPY_BYTES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    pub(crate) static BEFORE_MOVE_UNLINK: std::cell::Cell<Option<fn(&Path)>> = const { std::cell::Cell::new(None) };
    pub(crate) static AFTER_MOVE_UNLINK: std::cell::Cell<Option<fn(&Path)>> = const { std::cell::Cell::new(None) };
    // Called with the new name once the copy of a copied move stands there, before the source goes.
    pub(crate) static AFTER_COPY_PLACED: std::cell::Cell<Option<fn(&Path)>> = const { std::cell::Cell::new(None) };
    // A file system that refuses to set the permissions of a copy.
    pub(crate) static DENY_COPY_MODE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    pub(crate) static SHORT_COPY: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
    pub(crate) static DENY_DRAFT_MOVE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    pub(crate) static SNAP_SECOND: std::cell::Cell<Option<i64>> = const { std::cell::Cell::new(None) };
    pub(crate) static OBSERVE_CLAIM: std::cell::Cell<Option<fn(&Path, &watch::Claim)>> = const { std::cell::Cell::new(None) };
    // Files that recovery cannot read, as with a disk that does not answer.
    pub(crate) static DENY_READ: std::cell::RefCell<Vec<PathBuf>> = const { std::cell::RefCell::new(Vec::new()) };
    // A system that refuses to watch a folder.
    pub(crate) static DENY_WATCH: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    pub(crate) static DENY_STAGE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    // One-shot external action after the last comparison, at the save or merge publication boundary.
    pub(crate) static AFTER_PUBLICATION: std::cell::Cell<Option<Box<dyn FnOnce()>>> = const { std::cell::Cell::new(None) };
    pub(crate) static AT_PUBLICATION: std::cell::Cell<Option<Box<dyn FnOnce()>>> = const { std::cell::Cell::new(None) };
    pub(crate) static AUTOSAVE_NOW: std::cell::Cell<Option<Instant>> = const { std::cell::Cell::new(None) };
    pub(crate) static BASE_INDEX_ROWS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    pub(crate) static BEFORE_MERGE_REPLACE: std::cell::Cell<Option<fn(&Path)>> = const { std::cell::Cell::new(None) };
    // How often the front matter of a text was read (`props::parse`).
    pub(crate) static YAML_PARSES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    pub(crate) static NOTE_VISITS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    pub(crate) static AFTER_TRASH_MOVE: std::cell::Cell<Option<fn(&Path)>> = const { std::cell::Cell::new(None) };
    pub(crate) static BEFORE_VAULT_WRITE: std::cell::Cell<Option<fn(&Path)>> = const { std::cell::Cell::new(None) };
    pub(crate) static BEFORE_TRASH_MOVE: std::cell::Cell<Option<fn(&Path)>> = const { std::cell::Cell::new(None) };
    // Called with the final name once a new file's bytes are written, before it gets that name.
    pub(crate) static BEFORE_NEW_FILE: std::cell::Cell<Option<fn(&Path)>> = const { std::cell::Cell::new(None) };
    // The folder the save dialog of an export "answers" with; none: the dialog is cancelled.
    pub(crate) static EXPORT_DIR: std::cell::Cell<Option<PathBuf>> = const { std::cell::Cell::new(None) };
    // The folder "Open Sandbox Vault" uses in a test, in place of the developer's own sandbox.
    pub(crate) static SANDBOX_DIR: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
    pub(super) static BEFORE_RENAME: std::cell::Cell<Option<fn(&Path)>> = const { std::cell::Cell::new(None) };
    pub(super) static AFTER_RENAME: std::cell::Cell<Option<fn(&Path)>> = const { std::cell::Cell::new(None) };
}

pub(crate) fn remove_move_source(path: &Path) -> std::io::Result<()> {
    UNLINK_ACTION.take().unwrap_or(|p| fs::remove_file(p))(path)
}

pub(crate) fn observe_copy_read(bytes: usize) {
    COPY_BYTES.set(COPY_BYTES.get() + bytes);
    MAX_COPY_READ.set(MAX_COPY_READ.get().max(bytes));
}

pub(crate) struct MeasuredRead(pub(crate) fs::File);

impl std::io::Read for MeasuredRead {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        let bytes = self.0.read(buffer)?;
        observe_copy_read(bytes);
        Ok(bytes)
    }
}

pub(crate) struct Vault(pub(crate) PathBuf);

impl Vault {
    pub(crate) fn open(name: &str, files: &[(&str, &[u8])]) -> (Self, App) {
        let root = std::env::temp_dir().join(format!("nv-review-{name}-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let vault = Self(root);
        for (file, bytes) in files {
            fs::write(vault.0.join(file), bytes).unwrap();
        }
        let mut app = App::new();
        app.open_vault(vault.0.clone());
        app.watch = None;
        (vault, app)
    }
}

impl Drop for Vault {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn rename_rewrites_links_in_the_latest_disk_text() {
    let (vault, mut app) = Vault::open("rename-external", &[("Links.md", b"See [[Old]]"), ("Old.md", b"note")]);
    let links = vault.0.join("Links.md");
    fs::write(&links, "See [[Old]]\nAdded elsewhere").unwrap();
    app.rename("Old.md".into(), "New".into());
    assert_eq!(fs::read_to_string(&links).unwrap(), "See [[New]]\nAdded elsewhere");

    // A sync write after the filesystem rename, before the backlink edits are saved.
    AFTER_RENAME.set(Some(|root| {
        fs::write(root.join("Links.md"), "Updated elsewhere: [[New]] and [[New#section]]").unwrap();
    }));
    app.rename("New.md".into(), "Final".into());
    assert_eq!(fs::read_to_string(links).unwrap(), "Updated elsewhere: [[Final]] and [[Final#section]]");
}

#[test]
fn merge_only_retargets_links_that_resolve_to_the_source() {
    let (vault, mut app) = Vault::open("merge-links", &[("Old.md", b"unrelated"), ("New.md", b"destination"), ("Links.md", b"[[Old]] and [[Sub/Old#intro|source]]")]);
    fs::create_dir(vault.0.join("Sub")).unwrap();
    fs::write(vault.0.join("Sub/Old.md"), "source body").unwrap();
    app.rescan();
    app.open("Sub/Old.md".into(), false);
    app.merge_into("New.md".into());
    assert_eq!(fs::read_to_string(vault.0.join("New.md")).unwrap(), "destination\n\nsource body");
    let links = fs::read_to_string(vault.0.join("Links.md")).unwrap();
    assert_eq!(links, "[[Old]] and [[New#intro|source]]");
}

#[test]
fn merge_stops_when_the_destination_changed_on_disk() {
    let (vault, mut app) = Vault::open("merge-external", &[("Source.md", b"source"), ("Target.md", b"original")]);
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
    assert_eq!(app.note(rel).unwrap().text, "second");

    app.set_text(rel, "local edit".into());
    fs::write(&file, "first").unwrap();
    app.flush();
    assert_eq!(fs::read(file).unwrap(), b"first");
    assert_eq!(app.note(rel).unwrap().text, "local edit");
    assert!(app.conflicts.contains(&rel.to_path_buf()));
}

#[test]
fn blank_line_between_tags_keeps_both_items_in_the_property() {
    let source = "---\ntags:\n  - one\n\n  - two\nstatus: open\n---\nbody";
    let (mut properties, _) = props::parse(source).unwrap();
    assert_eq!(props::tags(source), ["#one", "#two"]);
    properties.retain(|p| p.key != "tags");
    assert_eq!(props::replace(source, &properties), "---\nstatus: open\n---\nbody");
}

#[test]
fn closed_note_keeps_no_saved_copies() {
    let (vault, mut app) = Vault::open("note-bodies", &[("A.md", b"original"), ("B.md", b"second"), ("C.md", b"unopened")]);
    let a = Path::new("A.md");
    app.open(a.into(), false);
    app.open("B.md".into(), true);
    app.open(a.into(), true);
    app.set_text(a, "saved".into());
    app.close_tab(app.active);
    assert_eq!(fs::read(vault.0.join(a)).unwrap(), b"saved");
    assert_eq!(app.current().as_deref(), Some(Path::new("B.md")));
    assert_eq!(app.note(Path::new("B.md")).unwrap().text, "second");
    // every note's text is held for search and links; the copies made for saving are not
    assert!(!app.seen.contains_key(a) && !app.written.contains_key(a),
        "closed note baseline: {}, saved copy: {}", app.seen.contains_key(a), app.written.contains_key(a));
}

#[test]
fn switching_vaults_releases_saved_note_baselines() {
    let (vault, mut app) = Vault::open("old-baselines", &[("A.md", b"original")]);
    let (next, _) = Vault::open("new-baselines", &[("B.md", b"other vault")]);
    let a = Path::new("A.md");
    app.set_text(a, "saved".into());
    assert!(app.switch_vault(next.0.clone()));
    assert_eq!(fs::read(vault.0.join(a)).unwrap(), b"saved");
    assert!(app.seen.is_empty(), "the new vault still holds the previous vault's note text");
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
    let (vault, mut app) = Vault::open("rescan", &[("Board.canvas", br#"{"nodes":[],"edges":[]}"#)]);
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
    assert_eq!(app.canvases[rel].doc.nodes[0].text.as_deref(), Some("local card"));
    assert!(app.conflicts.contains(&rel.to_path_buf()));
}

// Locate the actual painted label so a layout or font change does not move the click.
fn frame(ctx: &egui::Context, events: Vec<egui::Event>, label: &str, draw: &mut impl FnMut(&mut egui::Ui)) -> Option<Pos2> {
    let input = egui::RawInput {
        focused: true,
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 700.0))),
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

fn click_label(ctx: &egui::Context, label: &str, mut draw: impl FnMut(&mut egui::Ui)) -> bool {
    frame(ctx, vec![], label, &mut draw);
    let Some(pos) = frame(ctx, vec![], label, &mut draw) else { return false };
    frame(ctx, vec![egui::Event::PointerMoved(pos)], label, &mut draw);
    for pressed in [true, false] {
        let event = egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        frame(ctx, vec![event], label, &mut draw);
    }
    true
}

#[test]
fn unreadable_snapshot_cannot_empty_note() {
    let rel = Path::new("A.md");
    let (vault, mut app) = Vault::open("restore", &[("A.md", b"original")]);
    let dir = app.snap_dir(rel).unwrap();
    fs::create_dir_all(&dir).unwrap();
    let _recovery_cleanup = Vault(app.recovery_dir().unwrap());
    let snapshot = dir.join("123.md");
    let ctx = egui::Context::default();
    let restore = |app: &mut App| {
        app.recovery_sel = Some(("A.md".into(), Some(123)));
        click_label(&ctx, i18n::tr("Restore").as_ref(), |ui| app.recovery_ui(ui, &md::pal(false)))
    };

    fs::write(&snapshot, "recovered").unwrap();
    assert!(restore(&mut app));
    assert_eq!(fs::read(vault.0.join(rel)).unwrap(), b"recovered");

    fs::write(snapshot, [0xff]).unwrap();
    restore(&mut app);
    assert_eq!(fs::read(vault.0.join(rel)).unwrap(), b"recovered", "a snapshot read error must preserve the note");
}

#[test]
fn editing_property_keeps_quoted_scalar_alias() {
    let rel = Path::new("A.md");
    let source = "---\nstatus: open\naliases: \"New York\"\n---\nbody";
    let mut app = App::new();
    app.notes.push(Note::new(rel.into(), source.into()));
    let ctx = egui::Context::default();
    let mut draw = |ui: &mut egui::Ui| app.properties_ui(ui, rel, true, &md::pal(false), &mut vec![]);
    assert!(click_label(&ctx, "open", &mut draw));
    frame(&ctx, vec![egui::Event::Text("x".into())], "", &mut draw);
    let text = &app.note(rel).unwrap().text;
    assert_ne!(text.lines().nth(1), Some("status: open"), "the status edit must have happened");
    assert!(text.lines().any(|line| line == r#"aliases: "New York""#), "{text}");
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
        let yaml = out.strip_prefix("---\n").unwrap().split_once("\n---").unwrap().0;
        let doc = yaml_rust2::YamlLoader::load_from_str(yaml).unwrap();
        assert_eq!(doc[0]["display name"].as_str(), Some("Ada"), "{out}");
    }
}

#[test]
fn rescan_checks_each_note_at_most_once_against_saved_baselines() {
    let mut notes: Vec<_> = (0..64).map(|i| Note::new(format!("Note-{i}.md").into(), "saved".into())).collect();
    let mut written: HashMap<_, _> = notes.iter().step_by(4).map(|n| (n.rel.clone(), (n.text.clone(), Instant::now()))).collect();
    notes[0].text = "external edit".into();

    let visits = std::cell::Cell::new(0);
    reconcile_saved_notes(&mut written, notes.iter().inspect(|_| visits.set(visits.get() + 1)));

    for (i, n) in notes.iter().enumerate() {
        assert_eq!(written.contains_key(&n.rel), i != 0 && i % 4 == 0, "{}", n.rel.display());
    }
    assert!(visits.get() <= notes.len(), "examined {} notes for {} scanned notes", visits.get(), notes.len());
}

#[test]
fn rename_cost_is_independent_of_attachment_position() {
    let measure = |index: usize| {
        let mut app = App::new();
        app.files = (0..4096).map(|i| PathBuf::from(format!("media/{i:04}.png"))).collect();
        let text = format!("![[{index:04}.png]]\n").repeat(1024) + "[[Old]]";
        app.notes.push(Note::new("Links.md".into(), text));
        app.notes.push(Note::new("Old.md".into(), String::new()));
        let remap = |p: &Path| (p == Path::new("Old.md")).then(|| PathBuf::from("New.md"));
        app.link_index();
        (0..3)
            .map(|_| {
                let start = Instant::now();
                let edits = app.relinked(&remap);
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
    assert!(last <= first * 8, "same rename, first attachment {first:?}, last attachment {last:?}");
}

mod workflows;

mod merge_and_move;

mod stage_recovery;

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
