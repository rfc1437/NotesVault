use super::*;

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
    for plain in ["A/B.md", "Ideas.md", "100%.md", "Größe/naïve note.md", "/Users/me/Vault"] {
        assert_eq!(rel_text(Path::new(plain)), plain);
        assert_eq!(path_text(Path::new(plain)), plain);
        assert_eq!(text_path(plain), Some(PathBuf::from(plain)));
    }
    // what an earlier version wrote is read as that version read it
    assert_eq!(bookmarks_from("/v\tA/B.md\n/v\tIdeas.md\nno tab"), [("/v".into(), "A/B.md".into()), ("/v".into(), "Ideas.md".into())]);
    assert_eq!(bookmarks_text(&[("/v".into(), "A/B.md".into()), ("/w".into(), "Ideas.md".into())]), "/v\tA/B.md\n/w\tIdeas.md");
    // and nothing is made of what is not whole
    for broken in ["\u{1}path:%", "\u{1}path:a%4", "\u{1}path:%zz", "\u{1}path:%+f"] {
        assert_eq!(text_path(broken), None, "{broken:?}");
    }
}

#[cfg(unix)]
#[test]
fn every_unix_path_is_read_back_from_the_settings_as_itself() {
    let names: [&[u8]; 11] = [b"A\\B.md", b"A/B.md", b"x\xff.md", b"x\xfe.md", b"x\xef\xbf\xbd.md", b"line\nbreak.md", b"tab\there.md", b"cr\r.md", b"100%0A.md", b"\x01path:x.md", b"A\\\xff\n/\t%.md"];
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
    let marks: Vec<(PathBuf, PathBuf)> = names.iter().map(|n| (Path::new("/").join(raw(n)), raw(n))).collect();
    let text = bookmarks_text(&marks);
    assert_eq!(text.lines().count(), marks.len());
    assert_eq!(bookmarks_from(&text), marks);
}

#[cfg(unix)]
#[test]
fn tabs_bookmarks_and_workspaces_keep_a_backslash_name_apart_from_a_folder() {
    let (flat, nested, broken) = (PathBuf::from(r"A\B.md"), PathBuf::from("A/B.md"), PathBuf::from("line\nbreak.md"));
    let (v, mut app) = Vault::open("settings-paths", &[(r"A\B.md", b"flat"), ("line\nbreak.md", b"two lines"), ("Other.md", b"other")]);
    fs::create_dir(v.0.join("A")).unwrap();
    fs::write(v.0.join(&nested), "nested").unwrap();
    app.rescan();
    app.open(flat.clone(), false);
    app.open(broken.clone(), true);
    app.open("Other.md".into(), true);
    app.active = 0;
    let ctx = egui::Context::default();
    for rel in [&flat, &broken] {
        app.apply(Act::ToggleBookmark(rel.clone()), &ctx);
    }
    assert!(app.bookmarked(&flat) && !app.bookmarked(&nested));
    app.save_workspace("w");

    // as after a restart: the settings are text
    let files = |app: &App| -> Vec<PathBuf> { app.tabs.iter().filter_map(|t| if let Tab::Note(p) = &t.tab { Some(p.clone()) } else { None }).collect() };
    let (session, marks) = (app.session(), bookmarks_text(&app.bookmarks));
    assert_eq!(session.lines().count(), 4);
    let mut fresh = App::new();
    fresh.open_vault(v.0.clone());
    fresh.watch = None;
    fresh.restore_session(&session);
    fresh.bookmarks = bookmarks_from(&marks);
    assert_eq!(files(&fresh), [flat.clone(), broken.clone(), "Other.md".into()]);
    assert_eq!(fresh.current(), Some(flat.clone()));
    assert_eq!(fresh.bookmarks, app.bookmarks);
    assert!(fresh.bookmarked(&flat) && fresh.bookmarked(&broken) && !fresh.bookmarked(&nested));
    fresh.workspaces = serde_json::from_str(&serde_json::to_string(&app.workspaces).unwrap()).unwrap();
    fresh.open(nested.clone(), false);
    fresh.load_workspace("w");
    assert_eq!((files(&fresh), fresh.current()), (vec![flat.clone(), broken.clone(), "Other.md".into()], Some(flat.clone())));

    // a move of the folder takes the note in it along, and leaves the file that only looks like it
    fresh.apply(Act::ToggleBookmark(nested.clone()), &ctx);
    fresh.relocate(Path::new("A"), Path::new("Z"));
    assert!(fresh.bookmarked(Path::new("Z/B.md")) && fresh.bookmarked(&flat) && !fresh.bookmarked(&nested), "{:?}", fresh.error);
    // and a rename of that file is followed to its very name
    let (moved, moved_line) = (PathBuf::from(r"C\D.md"), PathBuf::from("new\nline.md"));
    fresh.relocate(&flat, &moved);
    fresh.relocate(&broken, &moved_line);
    assert_eq!(files(&fresh), [moved.clone(), moved_line.clone(), "Other.md".into()]);
    let again = bookmarks_from(&bookmarks_text(&fresh.bookmarks));
    assert_eq!(again, fresh.bookmarks);
    let vault = fresh.vault_key();
    assert_eq!(again, [(vault.clone(), moved), (vault.clone(), moved_line), (vault, "Z/B.md".into())]);
}

fn listing(dir: &Path) -> Vec<PathBuf> {
    let mut names: Vec<PathBuf> = fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().into()).collect();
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
    let settings = [other.0.to_str().unwrap().to_string(), new_abs.to_str().unwrap().to_string(), up.clone(), format!("{up}/made"), "Media/../../made".into(), "..".into(), "Media/..".into()];
    for setting in settings {
        app.attach_folder = setting.clone();
        for paste in [false, true] {
            app.error = None;
            let made = if paste { app.save_pasted(&picture) } else { app.import_file(&source) };
            assert_eq!(made, None, "{setting}");
            assert!(app.error.is_some(), "{setting}: the user is told");
            assert_eq!(listing(&v.0), [PathBuf::from("Plan.md")], "{setting}");
            assert_eq!(listing(&other.0), [PathBuf::from("Private.md")], "{setting}");
            assert!(!v.0.parent().unwrap().join("made").exists());
        }
    }
    // a file that cannot be copied is reported as well, once the folder is a good one
    app.attach_folder = "Media".into();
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
        app.attach_folder = setting.into();
        assert_eq!(app.import_file(&source), Some(Path::new(folder).join("asset.txt")));
        assert_eq!(app.import_file(&source), Some(Path::new(folder).join("asset 1.txt")));
        let (first, second) = (app.save_pasted(&picture).unwrap(), app.save_pasted(&picture).unwrap());
        assert!(first != second && first.parent() == Some(Path::new(folder)) && second.parent() == Some(Path::new(folder)));
        assert_eq!(listing(&v.0.join(folder)).len(), 4);
        assert!(app.error.is_none(), "{:?}", app.error);
    }
    // a folder the user linked into the vault is a folder of the vault, for both alike
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&other.0, v.0.join("Linked")).unwrap();
        app.attach_folder = "Linked".into();
        assert_eq!(app.import_file(&source), Some("Linked/asset 1.txt".into()));
        assert_eq!(app.save_pasted(&picture).and_then(|p| p.parent().map(Path::to_path_buf)), Some("Linked".into()));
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
        assert_eq!(native_bytes_path(&native_path_bytes(path)).as_ref(), Some(path));
        assert_eq!(text_path(&rel_text(path)).as_ref(), Some(path));
    }
    assert_ne!(path_bytes(&a), path_bytes(&b));
}
