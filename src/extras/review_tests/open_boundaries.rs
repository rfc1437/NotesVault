//! What is opened, shown and linked is the very file that was meant, and a file of the vault.
use super::*;

/// One frame of the whole app with `input`.
fn frame(app: &mut App, ctx: &egui::Context, input: egui::RawInput) {
    let mut frame = eframe::Frame::_new_kittest();
    let input = egui::RawInput { focused: true, screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1600.0, 900.0))), ..input };
    ctx.run_ui(input, |ui| eframe::App::ui(app, ui, &mut frame)).textures_delta.clear();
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
    let (out, _) = Vault::open("boundary-out", &[("secret.png", b"png"), ("Secret.md", b"private")]);
    let abs = out.0.join("secret.png");
    let up = Path::new("..").join(out.0.file_name().unwrap());
    let card = |id: &str, file: &str| format!(r#"{{"id":"{id}","type":"file","file":{},"x":0,"y":0,"width":300,"height":200}}"#, serde_json::to_string(file).unwrap());
    let board = format!(r#"{{"nodes":[{},{},{}],"edges":[]}}"#, card("a", &abs.to_string_lossy()), card("b", &rel_str(&up.join("secret.png"))), card("c", "In.md"));
    let (v, mut app) = Vault::open("boundary", &[("In.md", b"inside"), ("Board.canvas", board.as_bytes())]);
    app.open("Board.canvas".into(), false);
    let ctx = egui::Context::default();

    // drawn: the two cards that lead out show nothing of their files, the third its note
    let mut w = links_and_titles::Window::new();
    w.run(&mut app, vec![]);
    let texts = w.run(&mut app, vec![]);
    assert_eq!(texts.iter().filter(|(t, _)| t == "File not found").count(), 2, "{texts:?}");
    assert!(texts.iter().any(|(t, _)| t.contains("inside")));

    // opened, as a double click on the card does (`canvas::Out::OpenFile`): nothing, and it is said.
    // The last one does not exist: were it handed to the system, nothing would start.
    for outside in [abs.clone(), up.join("secret.png"), up.join("Secret.md"), up.join("none.command"), PathBuf::from("/"), PathBuf::new()] {
        app.error = None;
        app.apply(Act::Open(outside.clone(), true), &ctx);
        assert_eq!((app.tabs.len(), app.current(), app.error.is_some()), (1, Some("Board.canvas".into()), true), "{outside:?}");
        assert!(app.recent.iter().all(|r| r.starts_with(&v.0) && !r.components().any(|c| c == std::path::Component::ParentDir)));
    }
    app.apply(Act::Open("In.md".into(), true), &ctx);
    assert_eq!(app.current(), Some("In.md".into()));

    // restored: a session or a workspace that names such a file brings back the tabs of the vault only
    let saved = format!("2\nlive\t{}\nlive\t{}\nlive\tIn.md\nlive\t{}", path_text(&abs), rel_text(&up.join("Secret.md")), rel_text(&up.join("secret.png")));
    app.workspaces.insert("w".into(), format!("true\tfalse\n{saved}"));
    app.load_workspace("w");
    assert_eq!(app.tabs.iter().map(|t| t.tab.clone()).collect::<Vec<_>>(), [Tab::Note("In.md".into())]);

    // the Recent menu: a path under the vault that leads out of it again
    app.error = None;
    follow(&mut app, &format!("recent:{}", path_text(&v.0.join(&up).join("secret.png"))));
    assert_eq!((app.current(), app.error.is_some()), (Some("In.md".into()), true));
}

/// A folder linked into the vault is a folder of the vault, here as in the file list.
#[cfg(unix)]
#[test]
fn a_folder_linked_into_the_vault_is_still_opened_from() {
    let (out, _) = Vault::open("boundary-linked-out", &[("N.md", b"linked note"), ("p.png", b"png")]);
    let (v, mut app) = Vault::open("boundary-linked", &[("A.md", b"a"), ("Board.canvas", br#"{"nodes":[{"id":"a","type":"file","file":"Linked/N.md","x":0,"y":0,"width":300,"height":200}],"edges":[]}"#)]);
    std::os::unix::fs::symlink(&out.0, v.0.join("Linked")).unwrap();
    app.rescan();
    let ctx = egui::Context::default();
    app.apply(Act::Open("Linked/N.md".into(), false), &ctx);
    assert_eq!((app.current(), app.error.is_none()), (Some("Linked/N.md".into()), true));
    app.apply(Act::Open("Linked/p.png".into(), true), &ctx);
    assert_eq!((app.tab(), app.error.is_none()), (Tab::File("Linked/p.png".into()), true));
    let saved = app.session();
    app.restore_session(&saved);
    assert_eq!(app.tabs.len(), 2);
    // and the card of the linked note shows its text
    app.open("Board.canvas".into(), false);
    let mut w = links_and_titles::Window::new();
    w.run(&mut app, vec![]);
    assert!(w.run(&mut app, vec![]).iter().any(|(t, _)| t.contains("linked note")));
}

/// The embed that a drop, a paste or the menu writes leads to the file that was just saved.
#[test]
fn an_embed_names_the_attachment_that_was_saved() {
    let (v, mut app) = Vault::open("embed-exact", &[("Plan.md", b"![[pic.png]]")]);
    let (src, _) = Vault::open("embed-exact-src", &[("pic.png", b"second"), ("only.png", b"only")]);
    let (upper, _) = Vault::open("embed-exact-upper", &[("PIC.PNG", b"third")]);
    fs::create_dir(v.0.join("M")).unwrap();
    fs::write(v.0.join("M/pic.png"), b"first").unwrap();
    app.rescan();
    app.open("Plan.md".into(), false);
    let ctx = egui::Context::default();
    let embeds = |app: &App| md::embeds(&app.note(Path::new("Plan.md")).unwrap().text);
    let read = |app: &App, embed: &str| fs::read(v.0.join(app.resolve(embed).expect(embed))).unwrap();
    let drop = |app: &mut App, name: &str| {
        frame(app, &ctx, egui::RawInput { dropped_files: vec![Arc::new(Dropped(src.0.join(name)))], ..Default::default() });
    };

    // dropped: another pic.png is in the vault already, in a folder before and in one after the new one
    for (folder, bytes) in [("Z", &b"second"[..]), ("A", b"second")] {
        app.attach_folder = folder.into();
        drop(&mut app, "pic.png");
        let all = embeds(&app);
        assert_eq!(read(&app, all.last().unwrap()), bytes, "{all:?}");
        assert!(app.resolve(all.last().unwrap()).unwrap().starts_with(folder), "{all:?}");
    }
    // a name that differs in upper and lower case only is the same name to a link
    frame(&mut app, &ctx, egui::RawInput { dropped_files: vec![Arc::new(Dropped(upper.0.join("PIC.PNG")))], ..Default::default() });
    assert_eq!(read(&app, embeds(&app).last().unwrap()), b"third");
    // a name no other file has stays a name
    drop(&mut app, "only.png");
    assert_eq!(embeds(&app).last().unwrap(), "only.png");

    // pasted: two pictures of one moment, saved to two folders; each embed is of its own file
    let before = embeds(&app).len();
    for folder in ["Z", "Y"] {
        app.attach_folder = folder.into();
        let pixel = Arc::new(egui::ColorImage::filled([1, 1], Color32::WHITE));
        frame(&mut app, &ctx, egui::RawInput { events: vec![egui::Event::PasteImage(pixel)], ..Default::default() });
    }
    let all = embeds(&app);
    assert_eq!(all.len(), before + 2);
    let (z, y) = (app.resolve(&all[before]).unwrap(), app.resolve(&all[before + 1]).unwrap());
    assert!(z.starts_with("Z") && y.starts_with("Y") && v.0.join(&z).is_file() && v.0.join(&y).is_file(), "{all:?}");

    // files that share a name already (made elsewhere): the menu (Insert attachment), like the
    // drop and the paste, writes the path of the one it means
    fs::create_dir(v.0.join("B")).unwrap();
    fs::write(v.0.join("B/pic.png"), b"elsewhere").unwrap();
    app.rescan();
    assert_eq!((app.link_to(Path::new("B/pic.png")), app.link_to(Path::new("M/pic.png")), app.link_to(Path::new("A/only.png"))), ("B/pic.png".into(), "M/pic.png".into(), "only.png".into()));
    assert_eq!(app.resolve("B/pic.png"), Some("B/pic.png".into()));
}

/// "Copy NotesVault URL" gives a link that opens that file, whatever its name means in a link.
#[test]
fn a_generated_link_opens_the_file_it_was_made_for() {
    let files: &[(&str, &[u8])] = &[("Plan.md", b"other"), ("Plan#2.md", b"heading?"), ("Plan.md.md", b"twice"), ("100%41 + b&c=d.md", b"signs"), ("Plan.canvas", b""), ("pic.png", b"png")];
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
    let count = fs::read_dir(&v.0).unwrap().count();
    for rel in files.iter().map(|(f, _)| PathBuf::from(f)).chain(["Sub/Plan.md".into()]).chain(raw) {
        app.open("Plan.md".into(), false);
        let uri = app.uri_for(&rel);
        assert!(uri.is_ascii() && !uri.contains([' ', '#', '+']), "{uri}");
        // short where the name says it all, exact where it does not
        assert_eq!(uri.contains("&exact="), !["Plan.md", "Plan.canvas", "pic.png", "Sub/Plan.md", "100%41 + b&c=d.md"].contains(&&*rel.to_string_lossy()), "{uri}");
        app.handle_uri(&uri, &ctx);
        assert_eq!((app.current(), app.error.is_none()), (Some(rel), true), "{uri}");
    }
    assert_eq!(fs::read_dir(&v.0).unwrap().count(), count, "a link made a file");

    // a link as it always was, and as another program writes it, is followed as it always was
    let name = v.0.file_name().unwrap().to_string_lossy().into_owned();
    for (old, opens) in [("file=Plan", "Plan.md"), ("file=Sub%2FPlan", "Sub/Plan.md"), ("file=Sub/Plan.md", "Sub/Plan.md"), ("file=Plan.canvas", "Plan.canvas"), ("file=Plan%232", "Plan.md")] {
        app.handle_uri(&format!("notesvault://open?vault={}&{old}", sys::pct_encode(&name)), &ctx);
        assert_eq!((app.current(), app.error.is_none()), (Some(opens.into()), true), "{old}");
    }
    // the vault by its whole path, as a link has it where several vaults share the name
    app.vaults = vec![v.0.clone(), v.0.with_extension("x").join(&name)];
    let uri = app.uri_for(Path::new("Plan#2.md"));
    assert!(uri.contains(&sys::pct_encode(&path_text(&v.0))), "{uri}");
    app.handle_uri(&uri, &ctx);
    assert_eq!((app.current(), app.error.is_none()), (Some("Plan#2.md".into()), true));

    // an exact path that is no file of the vault opens nothing, makes nothing and says so
    let outside = Path::new("..").join(v.0.file_name().unwrap()).join("Plan.md");
    for exact in ["Gone.md".to_string(), rel_text(&outside), path_text(&v.0.join("Plan.md")), "\u{1}path:%".into(), String::new()] {
        app.open("pic.png".into(), false);
        app.error = None;
        app.handle_uri(&format!("notesvault://open?file=Plan&exact={}", sys::pct_encode(&exact)), &ctx);
        assert_eq!((app.current(), app.error.is_some()), (Some("pic.png".into()), true), "{exact:?}");
        assert!(!v.0.join("Gone.md").exists());
    }
}

/// File ▸ Open Recent opens the file of the entry, in the vault that holds it.
#[test]
fn a_recent_entry_opens_its_file_in_its_own_vault() {
    let (v, mut app) = Vault::open("recent-exact", &[("A.md", b"a"), (r"B\C.md", b"flat"), ("tab\there.md", b"tab")]);
    let inner = v.0.join("sub");
    fs::create_dir(&inner).unwrap();
    fs::write(inner.join("N.md"), "n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt as _;
        let _ = fs::write(v.0.join(std::ffi::OsStr::from_bytes(b"x\xff.md")), "no text"); // (a file system may refuse the name)
    }
    app.rescan();
    let names: Vec<PathBuf> = app.notes.iter().map(|n| n.rel.clone()).filter(|r| !r.starts_with("sub")).collect();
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
    app.vaults = vec![v.0.clone(), inner.clone()];
    assert!(app.switch_vault(inner.clone()));
    app.open("N.md".into(), false);
    let entry = app.recent_items().remove(0).0;
    for from in [inner.clone(), v.0.clone()] {
        assert!(app.switch_vault(from));
        follow(&mut app, &entry);
        assert_eq!((app.vault.clone(), app.current()), (Some(inner.clone()), Some("N.md".into())));
    }
    // as an earlier version wrote the entry: the text of the path
    follow(&mut app, &format!("recent:{}", v.0.join("A.md").display()));
    assert_eq!((app.vault.clone(), app.current()), (Some(v.0.clone()), Some("A.md".into())));
}
