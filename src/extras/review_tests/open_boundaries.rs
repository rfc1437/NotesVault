//! What is opened, shown and linked is the very file that was meant, and a file of the vault.
use super::*;

/// One frame of the whole app with `input`.
fn frame(app: &mut App, ctx: &egui::Context, input: egui::RawInput) {
    let mut frame = eframe::Frame::_new_kittest();
    let input = egui::RawInput {
        focused: true,
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1600.0, 900.0))),
        ..input
    };
    ctx.run_ui(input, |ui| eframe::App::ui(app, ui, &mut frame))
        .textures_delta
        .clear();
}

#[derive(Debug)]
struct Dropped(PathBuf);

impl egui::DroppedFile for Dropped {
    fn path(&self) -> &Path {
        &self.0
    }
    fn bytes(&self) -> Result<Vec<u8>, String> {
        fs::read(&self.0).map_err(|e| e.to_string())
    }
}

fn follow(app: &mut App, id: &str) {
    let (ctx, mut acts) = (egui::Context::default(), vec![]);
    app.menu_command(id, &ctx, &mut acts);
    for act in acts {
        app.apply(act, &ctx);
    }
}

#[test]
fn a_card_a_saved_tab_and_a_workspace_open_nothing_outside_the_vault() {
    let (out, _) = Vault::open(
        "boundary-out",
        &[("secret.png", b"png"), ("Secret.md", b"private")],
    );
    let abs = out.0.join("secret.png");
    let up = Path::new("..").join(out.0.file_name().unwrap());
    let card = |id: &str, file: &str| {
        format!(
            r#"{{"id":"{id}","type":"file","file":{},"x":0,"y":0,"width":300,"height":200}}"#,
            serde_json::to_string(file).unwrap()
        )
    };
    let board = format!(
        r#"{{"nodes":[{},{},{}],"edges":[]}}"#,
        card("a", &abs.to_string_lossy()),
        card("b", &rel_str(&up.join("secret.png"))),
        card("c", "In.md")
    );
    let (v, mut app) = Vault::open(
        "boundary",
        &[("In.md", b"inside"), ("Board.canvas", board.as_bytes())],
    );
    app.open("Board.canvas".into(), false);
    let ctx = egui::Context::default();

    // drawn: the two cards that lead out show nothing of their files, the third its note
    let mut w = links_and_titles::Window::new();
    w.run(&mut app, vec![]);
    let texts = w.run(&mut app, vec![]);
    assert_eq!(
        texts.iter().filter(|(t, _)| t == "File not found").count(),
        2,
        "{texts:?}"
    );
    assert!(texts.iter().any(|(t, _)| t.contains("inside")));

    // opened, as a double click on the card does (`canvas::Out::OpenFile`): nothing, and it is said.
    // The last one does not exist: were it handed to the system, nothing would start.
    for outside in [
        abs.clone(),
        up.join("secret.png"),
        up.join("Secret.md"),
        up.join("none.command"),
        PathBuf::from("/"),
        PathBuf::new(),
    ] {
        app.error = None;
        app.apply(Act::Open(outside.clone(), true), &ctx);
        assert_eq!(
            (app.core.ws.tabs.len(), app.current(), app.error.is_some()),
            (1, Some("Board.canvas".into()), true),
            "{outside:?}"
        );
        assert!(app.core.ws.recent.iter().all(|r| r.starts_with(&v.0)
            && !r.components().any(|c| c == std::path::Component::ParentDir)));
    }
    app.apply(Act::Open("In.md".into(), true), &ctx);
    assert_eq!(app.current(), Some("In.md".into()));

    // restored: a session or a workspace that names such a file brings back the tabs of the vault only
    let saved = format!(
        "2\nlive\t{}\nlive\t{}\nlive\tIn.md\nlive\t{}",
        path_text(&abs),
        rel_text(&up.join("Secret.md")),
        rel_text(&up.join("secret.png"))
    );
    app.core
        .workspaces
        .insert("w".into(), format!("true\tfalse\n{saved}"));
    app.load_workspace("w");
    assert_eq!(
        app.core
            .ws
            .tabs
            .iter()
            .map(|t| t.tab.clone())
            .collect::<Vec<_>>(),
        [Tab::Note("In.md".into())]
    );

    // the Recent menu: a path under the vault that leads out of it again
    app.error = None;
    follow(
        &mut app,
        &format!("recent:{}", path_text(&v.0.join(&up).join("secret.png"))),
    );
    assert_eq!(
        (app.current(), app.error.is_some()),
        (Some("In.md".into()), true)
    );
}

/// A folder linked into the vault is a folder of the vault, here as in the file list.
#[cfg(unix)]
#[test]
fn a_folder_linked_into_the_vault_is_still_opened_from() {
    let (out, _) = Vault::open(
        "boundary-linked-out",
        &[("N.md", b"linked note"), ("p.png", b"png")],
    );
    let (v, mut app) = Vault::open("boundary-linked", &[("A.md", b"a"), ("Board.canvas", br#"{"nodes":[{"id":"a","type":"file","file":"Linked/N.md","x":0,"y":0,"width":300,"height":200}],"edges":[]}"#)]);
    std::os::unix::fs::symlink(&out.0, v.0.join("Linked")).unwrap();
    app.rescan();
    let ctx = egui::Context::default();
    app.apply(Act::Open("Linked/N.md".into(), false), &ctx);
    assert_eq!(
        (app.current(), app.error.is_none()),
        (Some("Linked/N.md".into()), true)
    );
    app.apply(Act::Open("Linked/p.png".into(), true), &ctx);
    assert_eq!(
        (app.tab(), app.error.is_none()),
        (Tab::File("Linked/p.png".into()), true)
    );
    let saved = app.session();
    app.restore_session(&saved);
    assert_eq!(app.core.ws.tabs.len(), 2);
    // and the card of the linked note shows its text
    app.open("Board.canvas".into(), false);
    let mut w = links_and_titles::Window::new();
    w.run(&mut app, vec![]);
    assert!(
        w.run(&mut app, vec![])
            .iter()
            .any(|(t, _)| t.contains("linked note"))
    );
}

/// Takes down which pictures a frame asks for, and loads none.
#[derive(Default)]
struct Asked(std::sync::Mutex<Vec<String>>);

impl egui::load::ImageLoader for Asked {
    fn id(&self) -> &str {
        "asked"
    }
    fn load(&self, _: &egui::Context, uri: &str, _: egui::SizeHint) -> egui::load::ImageLoadResult {
        self.0.lock().unwrap().push(uri.to_string());
        Err(egui::load::LoadError::NotSupported)
    }
    fn forget(&self, _: &str) {}
    fn forget_all(&self) {}
    fn byte_size(&self) -> usize {
        0
    }
}

/// The embed that a drop, a paste or the menu writes is read back, drawn and opened as the
/// file that was just saved, whatever else answers to its name or its path.
#[test]
fn an_embed_names_the_attachment_that_was_saved() {
    let shadows = "---\naliases: [Z/alias.png, taken.png]\n---\nnote";
    let (v, mut app) = Vault::open(
        "embed-exact",
        &[
            ("Plan.md", b"first line"),
            ("Shadow.md", shadows.as_bytes()),
            ("stem.png.md", b"a note"),
        ],
    );
    let mut sources: Vec<(&str, &[u8])> = vec![
        ("pic.png", b"new pic"),
        ("only.png", b"only"),
        ("alias.png", b"alias"),
        ("taken.png", b"taken"),
        ("stem.png", b"stem"),
        ("100%.png", b"percent"),
        ("a b (1).png", b"plain"),
    ];
    if cfg!(unix) {
        sources.extend([
            ("a#b.png", &b"hash"[..]),
            ("a|b.png", b"bar"),
            ("a]]b.png", b"close"),
            ("a[b.png", b"open"),
            ("a`b$c^d.png", b"code"),
            ("end .png", b"space"),
            (r"back\slash.png", b"back"),
        ]);
    }
    let (src, _) = Vault::open("embed-exact-src", &sources);
    let (upper, _) = Vault::open("embed-exact-upper", &[("PIC.PNG", b"upper")]);
    for folder in ["A", "M", "Z"] {
        fs::create_dir(v.0.join(folder)).unwrap();
    }
    fs::write(v.0.join("A/pic.png"), b"old A").unwrap();
    fs::write(v.0.join("M/pic.png"), b"old M").unwrap();
    fs::create_dir(v.0.join("Z/stem.png.md")).ok();
    fs::remove_dir(v.0.join("Z/stem.png.md")).unwrap();
    fs::write(
        v.0.join("Z/stem.png.md"),
        b"a note that answers to Z/stem.png",
    )
    .unwrap();
    app.rescan();
    app.open("Plan.md".into(), false);
    let ctx = egui::Context::default();
    let asked = Arc::new(Asked::default());
    ctx.add_image_loader(asked.clone());
    let text = |app: &App| {
        app.core
            .vault
            .note(Path::new("Plan.md"))
            .unwrap()
            .text
            .clone()
    };
    let mut count = 0;
    // the last line of the note is the embed of `bytes`: as links are read, as the line is
    // drawn, and as a click on it opens
    let mut check = |app: &mut App, bytes: &[u8], what: &str| {
        count += 1;
        let note = text(app);
        let line = note.lines().last().unwrap().to_string();
        let (embeds, links) = (md::embeds(&note), md::wikilinks(&note));
        assert_eq!(
            (embeds.len(), links.len()),
            (count, count),
            "{what}: {line:?} is not read as one embed"
        );
        assert_eq!(line, format!("![[{}]]", embeds[count - 1]), "{what}");
        let rel = app
            .core
            .vault
            .resolve(&embeds[count - 1])
            .unwrap_or_else(|| panic!("{what}: {line:?} leads nowhere"));
        assert_eq!(
            (
                fs::read(v.0.join(&rel)).unwrap(),
                app.core.vault.resolve(&links[count - 1].0)
            ),
            (bytes.to_vec(), Some(rel.clone())),
            "{what}: {line:?} leads to {rel:?}"
        );
        // drawn in the reading view (scrolled to it: only what is in sight is drawn): the
        // picture that is asked for is that file
        app.core.ws.tabs[app.core.ws.active].mode = Mode::Reading;
        app.apply(Act::ScrollTo(note.lines().count() - 1), &ctx);
        asked.0.lock().unwrap().clear();
        frame(app, &ctx, Default::default());
        let uri = crate::md::file_uri(&v.0.join(&rel));
        let drawn = asked.0.lock().unwrap().clone();
        assert!(
            drawn.contains(&uri),
            "{what}: {line:?} draws {drawn:?}, not {uri}"
        );
        app.core.ws.tabs[app.core.ws.active].mode = Mode::Live;
        // opened as a click on a link of that target does
        app.apply(Act::OpenLink(embeds[count - 1].clone()), &ctx);
        assert_eq!(
            (app.tab(), app.error.is_none()),
            (Tab::File(rel), true),
            "{what}: {line:?}"
        );
        app.open("Plan.md".into(), false);
        // and nothing that was there is another file now
        assert_eq!(
            (
                fs::read(v.0.join("A/pic.png")).unwrap(),
                fs::read(v.0.join("M/pic.png")).unwrap()
            ),
            (b"old A".to_vec(), b"old M".to_vec())
        );
    };
    let drop = |app: &mut App, from: &Path| {
        frame(
            app,
            &ctx,
            egui::RawInput {
                dropped_files: vec![Arc::new(Dropped(from.to_path_buf()))],
                ..Default::default()
            },
        );
    };
    // Insert ▸ Attachment once its dialog answered, the embed taken up by the frame that follows
    let insert = |app: &mut App, from: &Path| {
        app.insert_attachment(from);
        frame(app, &ctx, Default::default());
    };

    // other files of the name, in folders listed before and after the new one; then the vault itself
    for (folder, by_menu) in [("Z", false), ("B", true), ("", false), ("", true)] {
        app.core.vault.config.attach_folder = folder.into();
        if by_menu {
            insert(&mut app, &src.0.join("pic.png"))
        } else {
            drop(&mut app, &src.0.join("pic.png"))
        }
        check(&mut app, b"new pic", &format!("pic.png into {folder:?}"));
    }
    assert!(
        text(&app).contains("![[/pic.png]]") && text(&app).contains("![[Z/pic.png]]"),
        "{}",
        text(&app)
    );
    // a name that differs in upper and lower case only is the same name to a link
    drop(&mut app, &upper.0.join("PIC.PNG"));
    check(&mut app, b"upper", "PIC.PNG");
    // a name no other file has stays a name
    drop(&mut app, &src.0.join("only.png"));
    check(&mut app, b"only", "only.png");
    assert!(text(&app).ends_with("![[only.png]]"));

    // a note answers to the name or to the path: by an alias, by its own name
    for (folder, name) in [
        ("Z", "alias.png"),
        ("", "taken.png"),
        ("", "stem.png"),
        ("Z", "stem.png"),
    ] {
        app.core.vault.config.attach_folder = folder.into();
        insert(&mut app, &src.0.join(name));
        check(
            &mut app,
            sources.iter().find(|(n, _)| *n == name).unwrap().1,
            &format!("{name} into {folder:?}"),
        );
    }
    // signs that a link reads as something else, alone and in a folder
    for folder in ["", "Z"] {
        app.core.vault.config.attach_folder = folder.into();
        for (i, (name, bytes)) in sources.iter().enumerate().skip(5) {
            if i % 2 == 0 {
                insert(&mut app, &src.0.join(name))
            } else {
                drop(&mut app, &src.0.join(name))
            }
            check(&mut app, bytes, &format!("{name} into {folder:?}"));
        }
    }
    assert!(
        text(&app).contains("![[a b (1).png]]") && text(&app).contains("![[/100%25.png]]"),
        "{}",
        text(&app)
    );
    // a name that is no text, where the file system has such names
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt as _;
        let raw = src.0.join(std::ffi::OsStr::from_bytes(b"x\xff.png"));
        if fs::write(&raw, b"raw").is_ok() {
            app.core.vault.config.attach_folder = "Z".into();
            app.insert_attachment(&raw);
            frame(&mut app, &ctx, Default::default());
            let note = text(&app);
            let target = md::embeds(&note).pop().unwrap();
            assert_eq!(
                app.core
                    .vault
                    .resolve(&target)
                    .map(|rel| fs::read(v.0.join(rel)).unwrap()),
                Some(b"raw".to_vec()),
                "{target}"
            );
        }
    }

    // pasted: two pictures of one moment, saved to two folders; each embed is of its own file
    let before = md::embeds(&text(&app)).len();
    for folder in ["Z", "Y"] {
        app.core.vault.config.attach_folder = folder.into();
        let pixel = Arc::new(egui::ColorImage::filled([1, 1], Color32::WHITE));
        frame(
            &mut app,
            &ctx,
            egui::RawInput {
                events: vec![egui::Event::PasteImage(pixel)],
                ..Default::default()
            },
        );
    }
    let all = md::embeds(&text(&app));
    assert_eq!(all.len(), before + 2);
    let (z, y) = (
        app.core.vault.resolve(&all[before]).unwrap(),
        app.core.vault.resolve(&all[before + 1]).unwrap(),
    );
    assert!(
        z.starts_with("Z")
            && y.starts_with("Y")
            && v.0.join(&z).is_file()
            && v.0.join(&y).is_file(),
        "{all:?}"
    );

    // an exact embed follows its file when that is moved, and still means it
    let was = text(&app);
    assert!(was.contains("![[/pic.png]]"));
    app.move_path("pic.png".into(), "M2".into());
    assert!(
        !v.0.join("M2").exists() || text(&app).contains("![[/M2/pic.png]]"),
        "{}",
        text(&app)
    );
    fs::create_dir(v.0.join("Moved")).unwrap();
    app.rescan();
    app.move_path("pic.png".into(), "Moved".into());
    assert!(
        text(&app).contains("![[/Moved/pic.png]]") && !text(&app).contains("![[/pic.png]]"),
        "{}",
        text(&app)
    );
    assert_eq!(
        fs::read(v.0.join(app.core.vault.resolve("/Moved/pic.png").unwrap())).unwrap(),
        b"new pic"
    );
    // an exact path names its file or none: no other spelling, no file that is like it
    for none in [
        "/Pic.png",
        "/moved/pic.png",
        "/Moved/pic",
        "/A",
        "/../x",
        "/",
        "/%",
        "/Plan",
        "/Shadow",
    ] {
        assert_eq!(app.core.vault.resolve(none), None, "{none}");
    }
    assert_eq!(
        (
            app.core.vault.resolve("/Plan.md"),
            app.core.vault.resolve("/Z/stem.png.md")
        ),
        (Some("Plan.md".into()), Some("Z/stem.png.md".into()))
    );
}

/// "Copy NotesVault URL" gives a link that opens that file, whatever its name means in a
/// link and whatever becomes of the vault afterwards.
#[test]
fn a_generated_link_opens_the_file_it_was_made_for() {
    let files: &[(&str, &[u8])] = &[
        ("Plan.md", b"other"),
        ("Plan#2.md", b"heading?"),
        ("Plan.md.md", b"twice"),
        ("100%41 + b&c=d.md", b"signs"),
        ("Plan.canvas", b""),
        ("pic.png", b"png"),
        ("Größe naïve.md", b"letters"),
    ];
    let (v, mut app) = Vault::open("uri-exact", files);
    fs::create_dir(v.0.join("Sub")).unwrap();
    fs::write(v.0.join("Sub/Plan.md"), "same name").unwrap();
    #[cfg(unix)]
    let raw = {
        use std::os::unix::ffi::OsStrExt as _;
        PathBuf::from(std::ffi::OsStr::from_bytes(b"x\xff.md"))
    };
    #[cfg(unix)]
    let raw = fs::write(v.0.join(&raw), "no text").is_ok().then_some(raw); // (a file system may refuse the name)
    #[cfg(not(unix))]
    let raw: Option<PathBuf> = None;
    app.rescan();
    let ctx = egui::Context::default();
    let name = sys::pct_encode(&v.0.file_name().unwrap().to_string_lossy());
    let count = fs::read_dir(&v.0).unwrap().count();
    let all: Vec<PathBuf> = files
        .iter()
        .map(|(f, _)| PathBuf::from(f))
        .chain(["Sub/Plan.md".into()])
        .chain(raw)
        .collect();
    let mut links = vec![];
    for rel in &all {
        app.open("Plan.md".into(), false);
        let uri = app.uri_for(rel);
        // every link carries the exact path, after all that a link always carried
        assert!(uri.is_ascii() && !uri.contains([' ', '#', '+']), "{uri}");
        let (old, exact) = uri.split_once("&exact=").expect("the exact path");
        assert_eq!(
            text_path(&sys::pct_decode(exact)).as_ref(),
            Some(rel),
            "{uri}"
        );
        assert!(
            old.starts_with(&format!("notesvault://open?vault={name}&file="))
                && !old[old.find("&file=").unwrap() + 1..].contains('&'),
            "{uri}"
        );
        app.handle_uri(&uri, &ctx);
        assert_eq!(
            (app.current().as_ref(), app.error.is_none()),
            (Some(rel), true),
            "{uri}"
        );
        links.push((uri.clone(), old.to_string()));
    }
    assert_eq!(
        fs::read_dir(&v.0).unwrap().count(),
        count,
        "a link made a file"
    );
    // what an earlier version reads of such a link is what it always read: the same file,
    // wherever the name as a link has it leads there
    for ((_, old), rel) in links.iter().zip(&all) {
        if [
            "Plan.md",
            "Plan.canvas",
            "pic.png",
            "Sub/Plan.md",
            "100%41 + b&c=d.md",
            "Größe naïve.md",
        ]
        .contains(&&*rel.to_string_lossy())
        {
            app.open("pic.png".into(), false);
            app.handle_uri(old, &ctx);
            assert_eq!(
                (app.current().as_ref(), app.error.is_none()),
                (Some(rel), true),
                "{old}"
            );
        }
    }

    // a link as it always was, and as another program writes it, is followed as it always was
    for (old, opens) in [
        ("file=Plan", "Plan.md"),
        ("file=Sub%2FPlan", "Sub/Plan.md"),
        ("file=Sub/Plan.md", "Sub/Plan.md"),
        ("file=Plan.canvas", "Plan.canvas"),
        ("file=Plan%232", "Plan.md"),
        ("file=plan", "Plan.md"),
    ] {
        app.handle_uri(&format!("notesvault://open?vault={name}&{old}"), &ctx);
        assert_eq!(
            (app.current(), app.error.is_none()),
            (Some(opens.into()), true),
            "{old}"
        );
    }
    // the vault by its whole path, as a link has it where several vaults share the name
    app.core.vaults = vec![
        v.0.clone(),
        v.0.with_extension("x").join(v.0.file_name().unwrap()),
    ];
    let uri = app.uri_for(Path::new("Plan#2.md"));
    assert!(uri.contains(&sys::pct_encode(&path_text(&v.0))), "{uri}");
    app.handle_uri(&uri, &ctx);
    assert_eq!(
        (app.current(), app.error.is_none()),
        (Some("Plan#2.md".into()), true)
    );
    app.core.vaults = vec![v.0.clone()];

    // an exact path that is no file of the vault opens nothing, makes nothing and says so:
    // also one that differs in upper and lower case only, or is escaped once too often
    let outside = Path::new("..")
        .join(v.0.file_name().unwrap())
        .join("Plan.md");
    for exact in [
        "Gone.md".to_string(),
        "plan.md".into(),
        "PLAN.MD".into(),
        "Plan".into(),
        "Plan%232.md".into(),
        "sub/Plan.md".into(),
        rel_text(&outside),
        path_text(&v.0.join("Plan.md")),
        "\u{1}path:%".into(),
        String::new(),
    ] {
        app.open("pic.png".into(), false);
        app.error = None;
        app.handle_uri(
            &format!(
                "notesvault://open?vault={name}&file=Plan&exact={}",
                sys::pct_encode(&exact)
            ),
            &ctx,
        );
        assert_eq!(
            (app.current(), app.error.is_some()),
            (Some("pic.png".into()), true),
            "{exact:?}"
        );
        assert_eq!(fs::read_dir(&v.0).unwrap().count(), count, "{exact:?}");
    }

    // the file of a copied link is removed, and another note has its name: the link opens
    // neither that note nor a new one
    let copied = app.uri_for(Path::new("Plan.md"));
    fs::remove_file(v.0.join("Plan.md")).unwrap();
    for rescanned in [false, true] {
        if rescanned {
            app.rescan();
        }
        app.open("pic.png".into(), false);
        app.error = None;
        app.handle_uri(&copied, &ctx);
        assert_eq!(
            (app.current(), app.error.is_some()),
            (Some("pic.png".into()), true),
            "rescanned: {rescanned}"
        );
        assert!(!v.0.join("Plan.md").exists());
    }
    // (the same link without its exact path, as an earlier version reads it, goes to that other note)
    app.handle_uri(copied.split_once("&exact=").unwrap().0, &ctx);
    assert_eq!(app.current(), Some("Sub/Plan.md".into()));
    // the file is there again, made by another program since the vault was last read: found
    app.open("pic.png".into(), false);
    app.error = None;
    fs::write(v.0.join("Plan.md"), "back").unwrap();
    app.handle_uri(&copied, &ctx);
    assert_eq!(
        (app.current(), app.error.is_none()),
        (Some("Plan.md".into()), true)
    );
}

/// A vault whose name is no text goes into a link by its whole path, and is found by it.
#[cfg(unix)]
#[test]
fn a_link_names_a_vault_whose_name_is_no_text_by_its_path() {
    use std::os::unix::ffi::OsStrExt as _;
    let (base, mut app) = Vault::open("uri-raw-vault", &[("Here.md", b"here")]);
    let raw = base.0.join(std::ffi::OsStr::from_bytes(b"v\xff"));
    if fs::create_dir(&raw).is_err() {
        return; // (this file system has no such names)
    }
    fs::write(raw.join("A.md"), "a").unwrap();
    app.core.vaults = vec![base.0.clone(), raw.clone()];
    assert!(app.switch_vault(raw.clone()));
    let uri = app.uri_for(Path::new("A.md"));
    assert!(
        uri.is_ascii() && uri.contains(&sys::pct_encode(&path_text(&raw))),
        "{uri}"
    );
    assert!(app.switch_vault(base.0.clone()));
    app.handle_uri(&uri, &egui::Context::default());
    assert_eq!(
        (
            app.core.vault.root.clone(),
            app.current(),
            app.error.is_none()
        ),
        (Some(raw), Some("A.md".into()), true)
    );
}

/// File ▸ Open Recent opens the file of the entry, in the vault that holds it.
#[test]
fn a_recent_entry_opens_its_file_in_its_own_vault() {
    // (names with a `\` and a tab in them where the system has such names)
    #[cfg(unix)]
    let odd: [(&str, &[u8]); 2] = [(r"B\C.md", b"flat"), ("tab\there.md", b"tab")];
    #[cfg(not(unix))]
    let odd: [(&str, &[u8]); 2] = [("B C.md", b"flat"), ("100%.md", b"tab")];
    let (v, mut app) = Vault::open("recent-exact", &[("A.md", b"a"), odd[0], odd[1]]);
    let inner = v.0.join("sub");
    fs::create_dir(&inner).unwrap();
    fs::write(inner.join("N.md"), "n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt as _;
        let _ = fs::write(
            v.0.join(std::ffi::OsStr::from_bytes(b"x\xff.md")),
            "no text",
        ); // (a file system may refuse the name)
    }
    app.rescan();
    let names: Vec<PathBuf> = app
        .core
        .vault
        .notes()
        .iter()
        .map(|n| n.rel.clone())
        .filter(|r| !r.starts_with("sub"))
        .collect();
    assert!(names.len() >= 3);
    for rel in &names {
        app.open(rel.clone(), false);
    }
    // every entry of the menu, as the menu has it, leads back to its file
    let items = app.recent_items();
    assert_eq!(items.len(), names.len());
    for ((id, _), rel) in items.iter().zip(names.iter().rev()) {
        app.open(names[0].clone(), false);
        follow(&mut app, id);
        assert_eq!(app.current().as_ref(), Some(rel), "{id:?}");
    }

    // a vault inside the vault: its file is opened in it, also when the outer one is known first or is open
    app.core.vaults = vec![v.0.clone(), inner.clone()];
    assert!(app.switch_vault(inner.clone()));
    app.open("N.md".into(), false);
    let entry = app.recent_items().remove(0).0;
    for from in [inner.clone(), v.0.clone()] {
        assert!(app.switch_vault(from));
        follow(&mut app, &entry);
        assert_eq!(
            (app.core.vault.root.clone(), app.current()),
            (Some(inner.clone()), Some("N.md".into()))
        );
    }
    // as an earlier version wrote the entry: the text of the path
    follow(&mut app, &format!("recent:{}", v.0.join("A.md").display()));
    assert_eq!(
        (app.core.vault.root.clone(), app.current()),
        (Some(v.0.clone()), Some("A.md".into()))
    );
}

/// File ▸ Open Recent is rebuilt without asking the disk anything (PERFPLAN.md, step 4.4): a
/// file of the open vault is listed where the vault lists it, one of another vault as the
/// start found it.
#[test]
fn rebuilding_the_recent_menu_asks_the_disk_nothing() {
    let (other, _) = Vault::open("recent-menu-other", &[("O.md", b"o")]);
    let (v, mut app) = Vault::open("recent-menu", &[("A.md", b"a"), ("B.md", b"b")]);
    app.core.vaults = vec![v.0.clone(), other.0.clone()];
    assert!(app.switch_vault(other.0.clone()));
    app.open("O.md".into(), false);
    assert!(app.switch_vault(v.0.clone()));
    app.open("A.md".into(), false);
    app.open("B.md".into(), false);
    fs::remove_file(other.0.join("O.md")).unwrap();
    fs::remove_file(v.0.join("A.md")).unwrap();
    let names = |app: &App| {
        let before = notes_core::test_hooks::Work::now();
        app.update_recent_menu();
        let items = app.recent_items();
        let work = before.since();
        assert_eq!(work.file_calls(), 0, "{work:?}");
        items.into_iter().map(|(_, n)| n).collect::<Vec<_>>()
    };
    // removed meanwhile: still listed, as nothing was asked
    assert_eq!(names(&app), ["B", "A", "O"]);
    // the open vault read again no longer lists its file
    app.rescan();
    assert_eq!(names(&app), ["B", "O"]);
}

/// A recent file removed since the menu was made is found missing when it is picked: it is
/// said, and nothing is opened, in the open vault, another one and one inside it. A file that
/// is there opens as before.
#[test]
fn a_recent_file_removed_meanwhile_says_so_and_opens_nothing() {
    let (other, _) = Vault::open("recent-gone-other", &[("O.md", b"o")]);
    let (v, mut app) = Vault::open(
        "recent-gone",
        &[("A.md", b"a"), ("B.md", b"b"), ("C.md", b"c")],
    );
    let inner = v.0.join("sub");
    fs::create_dir(&inner).unwrap();
    fs::write(inner.join("N.md"), "n").unwrap();
    app.core.vaults = vec![v.0.clone(), inner.clone(), other.0.clone()];
    for (vault, rel) in [(&other.0, "O.md"), (&inner, "N.md"), (&v.0, "A.md")] {
        assert!(app.switch_vault(vault.clone()));
        app.open(rel.into(), false);
    }
    app.open("B.md".into(), false);
    app.open("C.md".into(), false);
    let entry = |path: PathBuf| format!("recent:{}", path_text(&path));
    let items: Vec<String> = app.recent_items().into_iter().map(|(id, _)| id).collect();
    let gone = [other.0.join("O.md"), inner.join("N.md"), v.0.join("A.md")];
    for path in &gone {
        assert!(items.contains(&entry(path.clone())), "{path:?}: {items:?}");
        fs::remove_file(path).unwrap();
    }
    let shown = |app: &App| {
        (
            app.core.vault.root.clone(),
            app.core.ws.tabs.len(),
            app.current(),
        )
    };
    let before = shown(&app);
    for path in gone {
        app.error = None;
        follow(&mut app, &entry(path.clone()));
        assert_eq!(
            (shown(&app), app.error.as_ref().map(|e| e.0.as_str())),
            (before.clone(), Some("File not found")),
            "{path:?}"
        );
    }
    app.error = None;
    follow(&mut app, &entry(v.0.join("B.md")));
    assert_eq!(
        (app.current(), app.error.clone()),
        (Some("B.md".into()), None)
    );
}
