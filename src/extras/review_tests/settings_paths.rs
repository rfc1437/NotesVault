use super::*;

// (the tests that use it are Unix ones)
#[cfg_attr(not(unix), allow(dead_code))]
fn raw(bytes: &[u8]) -> PathBuf {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt as _;
        PathBuf::from(std::ffi::OsStr::from_bytes(bytes))
    }
    #[cfg(not(unix))]
    PathBuf::from(String::from_utf8_lossy(bytes).into_owned())
}

#[test]
fn ordinary_paths_are_written_to_the_settings_as_they_always_were() {
    for plain in [
        "A/B.md",
        "Ideas.md",
        "100%.md",
        "Größe/naïve note.md",
        "/Users/me/Vault",
    ] {
        assert_eq!(rel_text(Path::new(plain)), plain);
        assert_eq!(path_text(Path::new(plain)), plain);
        assert_eq!(text_path(plain), Some(PathBuf::from(plain)));
    }
    // what an earlier version wrote is read as that version read it
    assert_eq!(
        bookmarks_from("/v\tA/B.md\n/v\tIdeas.md\nno tab"),
        [
            ("/v".into(), "A/B.md".into()),
            ("/v".into(), "Ideas.md".into())
        ]
    );
    assert_eq!(
        bookmarks_text(&[
            ("/v".into(), "A/B.md".into()),
            ("/w".into(), "Ideas.md".into())
        ]),
        "/v\tA/B.md\n/w\tIdeas.md"
    );
    // and nothing is made of what is not whole
    for broken in [
        "\u{1}path:%",
        "\u{1}path:a%4",
        "\u{1}path:%zz",
        "\u{1}path:%+f",
    ] {
        assert_eq!(text_path(broken), None, "{broken:?}");
    }
}

#[cfg(unix)]
#[test]
fn every_unix_path_is_read_back_from_the_settings_as_itself() {
    let names: [&[u8]; 11] = [
        b"A\\B.md",
        b"A/B.md",
        b"x\xff.md",
        b"x\xfe.md",
        b"x\xef\xbf\xbd.md",
        b"line\nbreak.md",
        b"tab\there.md",
        b"cr\r.md",
        b"100%0A.md",
        b"\x01path:x.md",
        b"A\\\xff\n/\t%.md",
    ];
    let mut texts = std::collections::BTreeSet::new();
    for name in names {
        let path = raw(name);
        for text in [rel_text(&path), path_text(&path)] {
            assert!(!text.contains(['\n', '\r', '\t']), "{text:?}");
            assert_eq!(text_path(&text), Some(path.clone()), "{text:?}");
            texts.insert(text);
        }
    }
    assert!(texts.len() >= names.len()); // no two of them are one text
    // vaults and files together, a line each whatever is in the names
    let marks: Vec<(PathBuf, PathBuf)> = names
        .iter()
        .map(|n| (Path::new("/").join(raw(n)), raw(n)))
        .collect();
    let text = bookmarks_text(&marks);
    assert_eq!(text.lines().count(), marks.len());
    assert_eq!(bookmarks_from(&text), marks);
}

#[cfg(unix)]
#[test]
fn tabs_bookmarks_and_workspaces_keep_a_backslash_name_apart_from_a_folder() {
    let (flat, nested, broken) = (
        PathBuf::from(r"A\B.md"),
        PathBuf::from("A/B.md"),
        PathBuf::from("line\nbreak.md"),
    );
    let (v, mut app) = Vault::open(
        "settings-paths",
        &[
            (r"A\B.md", b"flat"),
            ("line\nbreak.md", b"two lines"),
            ("Other.md", b"other"),
        ],
    );
    fs::create_dir(v.0.join("A")).unwrap();
    fs::write(v.0.join(&nested), "nested").unwrap();
    app.rescan();
    app.open(flat.clone(), false);
    app.open(broken.clone(), true);
    app.open("Other.md".into(), true);
    app.core.ws.active = 0;
    let ctx = egui::Context::default();
    for rel in [&flat, &broken] {
        app.apply(Act::ToggleBookmark(rel.clone()), &ctx);
    }
    assert!(app.bookmarked(&flat) && !app.bookmarked(&nested));
    app.save_workspace("w");

    // as after a restart: the settings are text
    let files = |app: &App| -> Vec<PathBuf> {
        app.core
            .ws
            .tabs
            .iter()
            .filter_map(|t| {
                if let Tab::Note(p) = &t.tab {
                    Some(p.clone())
                } else {
                    None
                }
            })
            .collect()
    };
    let (session, marks) = (app.session(), bookmarks_text(&app.core.ws.bookmarks));
    assert_eq!(session.lines().count(), 4);
    let mut fresh = App::new();
    fresh.open_vault(v.0.clone());
    *fresh.core.vault.watch_mut() = None;
    fresh.restore_session(&session);
    fresh.core.ws.bookmarks = bookmarks_from(&marks);
    assert_eq!(
        files(&fresh),
        [flat.clone(), broken.clone(), "Other.md".into()]
    );
    assert_eq!(fresh.current(), Some(flat.clone()));
    assert_eq!(fresh.core.ws.bookmarks, app.core.ws.bookmarks);
    assert!(fresh.bookmarked(&flat) && fresh.bookmarked(&broken) && !fresh.bookmarked(&nested));
    fresh.core.workspaces =
        serde_json::from_str(&serde_json::to_string(&app.core.workspaces).unwrap()).unwrap();
    fresh.open(nested.clone(), false);
    fresh.load_workspace("w");
    assert_eq!(
        (files(&fresh), fresh.current()),
        (
            vec![flat.clone(), broken.clone(), "Other.md".into()],
            Some(flat.clone())
        )
    );

    // a move of the folder takes the note in it along, and leaves the file that only looks like it
    fresh.apply(Act::ToggleBookmark(nested.clone()), &ctx);
    fresh.relocate(Path::new("A"), Path::new("Z"));
    assert!(
        fresh.bookmarked(Path::new("Z/B.md"))
            && fresh.bookmarked(&flat)
            && !fresh.bookmarked(&nested),
        "{:?}",
        fresh.error
    );
    // and a rename of that file is followed to its very name
    let (moved, moved_line) = (PathBuf::from(r"C\D.md"), PathBuf::from("new\nline.md"));
    fresh.relocate(&flat, &moved);
    fresh.relocate(&broken, &moved_line);
    assert_eq!(
        files(&fresh),
        [moved.clone(), moved_line.clone(), "Other.md".into()]
    );
    let again = bookmarks_from(&bookmarks_text(&fresh.core.ws.bookmarks));
    assert_eq!(again, fresh.core.ws.bookmarks);
    let vault = fresh.core.vault.key();
    assert_eq!(
        again,
        [
            (vault.clone(), moved),
            (vault.clone(), moved_line),
            (vault, "Z/B.md".into())
        ]
    );
}

fn listing(dir: &Path) -> Vec<PathBuf> {
    let mut names: Vec<PathBuf> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into())
        .collect();
    names.sort();
    names
}

#[test]
fn an_attachment_folder_outside_the_vault_is_refused_before_anything_is_written() {
    let (v, mut app) = Vault::open("attach-inside", &[("Plan.md", b"plan")]);
    let (other, _) = Vault::open("attach-elsewhere", &[("Private.md", b"private")]);
    let source = other.0.join("Private.md");
    let picture = egui::ColorImage::from_rgba_unmultiplied([1, 1], &[255; 4]);
    let new_abs = other.0.join("made/deeper");
    let up = format!("../{}", other.0.file_name().unwrap().to_str().unwrap());
    let settings = [
        other.0.to_str().unwrap().to_string(),
        new_abs.to_str().unwrap().to_string(),
        up.clone(),
        format!("{up}/made"),
        "Media/../../made".into(),
        "..".into(),
        "Media/..".into(),
    ];
    for setting in settings {
        app.core.vault.config.attach_folder = setting.clone();
        for paste in [false, true] {
            app.error = None;
            let made = if paste {
                app.save_pasted(&picture)
            } else {
                app.import_file(&source)
            };
            assert_eq!(made, None, "{setting}");
            assert!(app.error.is_some(), "{setting}: the user is told");
            assert_eq!(listing(&v.0), [PathBuf::from("Plan.md")], "{setting}");
            assert_eq!(
                listing(&other.0),
                [PathBuf::from("Private.md")],
                "{setting}"
            );
            assert!(!v.0.parent().unwrap().join("made").exists());
        }
    }
    // a file that cannot be copied is reported as well, once the folder is a good one
    app.core.vault.config.attach_folder = "Media".into();
    app.error = None;
    assert_eq!(app.import_file(&other.0.join("gone.bin")), None);
    assert!(app.error.is_some());
    assert_eq!(listing(&v.0.join("Media")), Vec::<PathBuf>::new());
}

#[test]
fn attachments_go_to_the_vault_or_a_folder_in_it_and_replace_nothing() {
    let (v, mut app) = Vault::open("attach-valid", &[("asset.txt", b"already here")]);
    let (other, _) = Vault::open("attach-source", &[("asset.txt", b"imported")]);
    let source = other.0.join("asset.txt");
    let picture = egui::ColorImage::from_rgba_unmultiplied([1, 1], &[255; 4]);
    // nothing set: the vault itself, next to what is there
    assert_eq!(app.import_file(&source), Some("asset 1.txt".into()));
    assert_eq!(fs::read(v.0.join("asset.txt")).unwrap(), b"already here");
    assert_eq!(fs::read(v.0.join("asset 1.txt")).unwrap(), b"imported");
    for (setting, folder) in [("Media/Images", "Media/Images"), ("./Files/", "Files")] {
        app.core.vault.config.attach_folder = setting.into();
        assert_eq!(
            app.import_file(&source),
            Some(Path::new(folder).join("asset.txt"))
        );
        assert_eq!(
            app.import_file(&source),
            Some(Path::new(folder).join("asset 1.txt"))
        );
        let (first, second) = (
            app.save_pasted(&picture).unwrap(),
            app.save_pasted(&picture).unwrap(),
        );
        assert!(
            first != second
                && first.parent() == Some(Path::new(folder))
                && second.parent() == Some(Path::new(folder))
        );
        assert_eq!(listing(&v.0.join(folder)).len(), 4);
        assert!(app.error.is_none(), "{:?}", app.error);
    }
    // a folder the user linked into the vault is a folder of the vault, for both alike
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&other.0, v.0.join("Linked")).unwrap();
        app.core.vault.config.attach_folder = "Linked".into();
        assert_eq!(app.import_file(&source), Some("Linked/asset 1.txt".into()));
        assert_eq!(
            app.save_pasted(&picture)
                .and_then(|p| p.parent().map(Path::to_path_buf)),
            Some("Linked".into())
        );
        assert_eq!(fs::read(other.0.join("asset.txt")).unwrap(), b"imported");
        assert_eq!(listing(&other.0).len(), 3);
    }
}

#[cfg(windows)]
#[test]
fn unpaired_windows_surrogates_and_the_replacement_character_remain_distinct() {
    use std::os::windows::ffi::OsStringExt as _;
    let a = PathBuf::from(std::ffi::OsString::from_wide(&[0xd800]));
    let b = PathBuf::from("�");
    for path in [&a, &b] {
        assert_eq!(
            native_bytes_path(&native_path_bytes(path)).as_ref(),
            Some(path)
        );
        assert_eq!(text_path(&rel_text(path)).as_ref(), Some(path));
    }
    // (as the records of the stages and the settings hold them; `path_bytes` is the text of a
    // path on Windows, the same for both)
    assert_ne!(native_path_bytes(&a), native_path_bytes(&b));
}

/// Where eframe keeps the window's state, the settings and the snapshots are, without eframe.
#[test]
fn the_data_folder_is_the_one_eframe_has() {
    for id in [APP_ID, settings::OLD_APP_ID, "Notes Vault"] {
        assert_eq!(settings::storage_dir(id), eframe::storage_dir(id), "{id}");
    }
}

/// The snapshots stay in the app's data folder; in a test, that is the test's own.
#[test]
fn snapshots_are_kept_in_the_data_folder() {
    let data = Vault(std::env::temp_dir().join(format!("nv-review-data-{}", std::process::id())));
    notes_core::test_hooks::DATA_DIR.set(Some(data.0.clone()));
    let (_v, app) = Vault::open("snapshots-data", &[("A.md", b"a")]);
    let root = app.core.vault.recovery_dir().unwrap();
    notes_core::test_hooks::DATA_DIR.set(None);
    assert!(root.starts_with(data.0.join("recovery")), "{root:?}");
    assert_ne!(settings::data_dir(), settings::storage_dir(APP_ID));
}

struct NoStorage;

impl eframe::Storage for NoStorage {
    fn get_string(&self, _: &str) -> Option<String> {
        None
    }
    fn set_string(&mut self, key: &str, _: String) {
        panic!("{key} belongs to the shared settings, not to eframe's storage");
    }
    fn remove_string(&mut self, _: &str) {}
    fn flush(&mut self) {}
}

/// What one run saves (`eframe::App::save`) is what the next one starts with, through the
/// settings both frontends share; the session of a vault that is not there at the start is
/// kept, as eframe's storage kept it.
#[test]
fn the_settings_of_one_run_are_those_of_the_next() {
    let (v, _) = Vault::open("settings-store", &[("A.md", b"a"), ("B.md", b"b")]);
    let data =
        Vault(std::env::temp_dir().join(format!("nv-review-settings-data-{}", std::process::id())));
    let gone = v.0.join("gone vault");
    let mut first = settings::Settings::default();
    first.vaults = vec![gone.clone(), v.0.clone()];
    first.vault = Some(v.0.clone());
    first.sessions.insert(gone.clone(), "0\nlive\tX.md".into());
    settings::Store::at(&data.0).save(&first).unwrap();

    let start = |app: &mut App| {
        let mut store = settings::Store::at(&data.0);
        let (s, origin) = store.load();
        assert_eq!(origin, settings::Origin::File);
        app.core.store = Some(store);
        app.restore_settings(s);
        *app.core.vault.watch_mut() = None;
    };
    let mut app = App::new();
    start(&mut app);
    assert_eq!(
        (app.core.vaults.clone(), app.core.vault.root.clone()),
        (vec![v.0.clone()], Some(v.0.clone()))
    );
    let ctx = egui::Context::default();
    app.open("A.md".into(), false);
    app.open("B.md".into(), true);
    app.apply(Act::ToggleBookmark("B.md".into()), &ctx);
    app.save_workspace("w");
    app.dark = false;
    app.font_size = 13.7;
    app.readable = false;
    app.core.ws.default_mode = Mode::Source;
    app.core.ws.default_reading = true;
    app.core.vault.config.template_folder = "T".into();
    app.core.vault.config.attach_folder = "Media".into();
    app.core.vault.config.unique_folder = "Inbox".into();
    app.core.vault.config.snap_minutes = 1;
    app.core.vault.config.snap_days = 3;
    app.theme = 1;
    app.accent = Some(Color32::from_rgb(10, 20, 30));
    app.hotkeys = vec![(
        "Graph view".into(),
        Modifiers::COMMAND | Modifiers::SHIFT,
        Key::G,
    )];
    (
        app.web_links,
        app.doc_backlinks,
        app.smart_quotes,
        app.smart_dashes,
        app.text_replace,
        app.ribbon,
    ) = (true, true, true, true, true, false);
    eframe::App::save(&mut app, &mut NoStorage);

    let mut next = App::new();
    start(&mut next);
    assert_eq!(
        next.core.stored.sessions.get(&gone).map(String::as_str),
        Some("0\nlive\tX.md")
    );
    // (the list keeps the vaults that were there, as it did)
    assert_eq!(next.core.stored.vaults, std::slice::from_ref(&v.0));
    assert_eq!(next.session(), app.session());
    assert_eq!(next.core.ws.bookmarks, app.core.ws.bookmarks);
    assert_eq!(next.core.workspaces, app.core.workspaces);
    assert_eq!(
        extras::hotkeys_to_text(&next.hotkeys),
        extras::hotkeys_to_text(&app.hotkeys)
    );
    assert_eq!(
        (
            next.dark,
            next.font_size,
            next.readable,
            next.core.ws.default_mode == Mode::Source,
            next.core.ws.default_reading
        ),
        (false, 13.7, false, true, true)
    );
    assert_eq!(
        (
            next.core.vault.config.template_folder.as_str(),
            next.core.vault.config.attach_folder.as_str(),
            next.core.vault.config.unique_folder.as_str()
        ),
        ("T", "Media", "Inbox")
    );
    assert_eq!(
        (
            next.core.vault.config.snap_minutes,
            next.core.vault.config.snap_days,
            next.theme,
            next.accent
        ),
        (1, 3, 1, app.accent)
    );
    assert_eq!(
        (
            next.web_links,
            next.doc_backlinks,
            next.smart_quotes,
            next.smart_dashes,
            next.text_replace,
            next.ribbon
        ),
        (true, true, true, true, true, false)
    );
    // a save of what was loaded writes nothing
    assert!(
        !next
            .core
            .store
            .as_mut()
            .unwrap()
            .save(&next.core.stored.clone())
            .unwrap()
    );
}

/// The accent colour an earlier version kept as text is read as egui read it.
#[test]
fn the_accent_of_before_is_read_as_egui_read_it() {
    for hex in [
        "#12abff80",
        "#12abff",
        "#1af",
        "#1af8",
        "#ffffff00",
        "#00000000",
        "",
        "red",
        "#12abfg",
        "12abff80",
    ] {
        let map = HashMap::from([("accent".to_string(), hex.to_string())]);
        let ours = settings::Settings::from_legacy(&map)
            .accent
            .map(|[r, g, b, a]| Color32::from_rgba_unmultiplied(r, g, b, a));
        assert_eq!(ours, Color32::from_hex(hex).ok(), "{hex}");
    }
}
