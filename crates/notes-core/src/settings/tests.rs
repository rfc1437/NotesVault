use super::*;
use std::fs;

/// A folder of the test's own, gone again at its end.
struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Dir {
        let d = std::env::temp_dir().join(format!("nv-settings-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        Dir(d)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn sample() -> Settings {
    let mut s = Settings::default();
    s.vaults = vec![PathBuf::from("/home/me/Notes"), PathBuf::from("/srv/team wiki")];
    s.vault = Some(PathBuf::from("/srv/team wiki"));
    s.sessions.insert(PathBuf::from("/home/me/Notes"), "1\nlive\ta.md\nreading\tsub/b.md".into());
    s.sessions.insert(PathBuf::from("/gone/vault"), "0\nsource\tx.md".into());
    s.recent = vec![PathBuf::from("/srv/team wiki"), PathBuf::from("/home/me/Notes")];
    s.bookmarks = vec![(PathBuf::from("/home/me/Notes"), PathBuf::from("sub/b.md"))];
    s.workspaces.insert("Writing".into(), "{\"panes\":2}".into());
    s.dark = false;
    s.theme = 3;
    s.accent = Some([0x12, 0xab, 0xff, 0x80]);
    s.font_size = 14.3;
    s.readable = false;
    s.source_mode = true;
    s.reading = true;
    s.ribbon = false;
    s.template_folder = "Meta/Templates".into();
    s.attachment_folder = "Assets".into();
    s.unique_folder = "Inbox".into();
    s.snapshot_minutes = 2;
    s.snapshot_days = 30;
    s.smart_quotes = true;
    s.smart_dashes = true;
    s.text_replace = true;
    s.web_links = true;
    s.doc_backlinks = true;
    s.language = 1;
    s.hotkeys = "Open today's daily note\tCmd+Shift\tD".into();
    s
}

#[test]
fn round_trip() {
    let d = Dir::new("round");
    let s = sample();
    assert!(Store::at(&d.0).save(&s).unwrap());
    let (back, origin) = Store::at(&d.0).load();
    assert_eq!(origin, Origin::File);
    assert_eq!(back, s);
    // a path that is no text of its own (a tab in it) comes back exactly as well
    let mut odd = Settings::default();
    odd.vaults = vec![PathBuf::from("/a\tb"), PathBuf::from("C:\\x")];
    odd.sessions.insert(PathBuf::from("/a\tb"), "0".into());
    Store::at(&d.0).save(&odd).unwrap();
    assert_eq!(Store::at(&d.0).load().0, odd);
}

#[test]
fn the_same_settings_are_not_written_again() {
    let d = Dir::new("same");
    let mut store = Store::at(&d.0);
    assert!(store.save(&sample()).unwrap());
    assert!(!store.save(&sample()).unwrap());
    // nor after a load of what is there
    let mut other = Store::at(&d.0);
    let (s, _) = other.load();
    assert!(!other.save(&s).unwrap());
    let mut changed = s.clone();
    changed.font_size = 20.0;
    assert!(other.save(&changed).unwrap());
}

#[test]
fn no_file_gives_the_defaults_of_before() {
    let d = Dir::new("none");
    let (s, origin) = Store::at(&d.0).load();
    assert_eq!(origin, Origin::Fresh);
    assert_eq!(s, Settings::default());
    // the defaults are what the app took where its storage had none of the keys
    assert_eq!(Settings::from_legacy(&HashMap::new()), Settings::default());
    // and nothing was written
    assert!(!d.0.join(FILE).exists());
}

#[test]
fn unknown_keys_are_kept_and_missing_ones_are_defaults() {
    let d = Dir::new("unknown");
    fs::write(d.0.join(FILE), r#"{"vaults": ["/v"], "tui_keys": {"quit": "q"}, "later": 3}"#).unwrap();
    let mut store = Store::at(&d.0);
    let (mut s, origin) = store.load();
    assert_eq!(origin, Origin::File);
    assert_eq!(s.vaults, vec![PathBuf::from("/v")]);
    assert_eq!(Settings { vaults: vec![], ..s.clone() }, Settings { unknown: s.unknown.clone(), ..Settings::default() });
    s.dark = false;
    store.save(&s).unwrap();
    let text = fs::read_to_string(d.0.join(FILE)).unwrap();
    let v: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(v["tui_keys"]["quit"], "q");
    assert_eq!(v["later"], 3);
    assert_eq!(v["dark"], false);
}

#[test]
fn a_value_that_cannot_be_read_keeps_the_rest_and_the_file() {
    let d = Dir::new("badkey");
    let text = r#"{"vaults": ["/a", 7, "/b"], "dark": "yes", "font_size": 18, "bookmarks": [["/a", "n.md"], ["/a"]]}"#;
    fs::write(d.0.join(FILE), text).unwrap();
    let (s, origin) = Store::at(&d.0).load();
    // what can be read is used: no vault of the list is lost
    assert_eq!(s.vaults, vec![PathBuf::from("/a"), PathBuf::from("/b")]);
    assert_eq!(s.bookmarks, vec![(PathBuf::from("/a"), PathBuf::from("n.md"))]);
    assert_eq!(s.font_size, 18.0);
    assert!(s.dark);
    let Origin::Damaged { kept: Some(kept), mut keys } = origin else { panic!("{origin:?}") };
    keys.sort();
    assert_eq!(keys, ["bookmarks", "dark", "vaults"]);
    // the file as it was stays, beside the one the next save writes
    assert_eq!(fs::read_to_string(kept).unwrap(), text);
}

#[test]
fn a_damaged_file_is_kept_and_the_old_settings_are_taken() {
    let d = Dir::new("torn");
    let good = sample().to_json();
    let torn = &good[..good.len() / 2];
    fs::write(d.0.join(FILE), torn).unwrap();
    // without app.ron: the defaults, and the file is kept aside
    let (s, origin) = Store::at(&d.0).load();
    assert_eq!(s, Settings::default());
    assert_eq!(origin, Origin::Damaged { kept: Some(d.0.join(DAMAGED)), keys: vec![] });
    assert_eq!(fs::read_to_string(d.0.join(DAMAGED)).unwrap(), torn);
    // with the app.ron of an earlier version: its settings, better than none
    fs::write(d.0.join(LEGACY), "{\n    \"vaults\": \"/old\",\n}").unwrap();
    let (s, _) = Store::at(&d.0).load();
    assert_eq!(s.vaults, vec![PathBuf::from("/old")]);
    // the damaged file is not replaced until a save
    assert_eq!(fs::read_to_string(d.0.join(FILE)).unwrap(), torn);
    // nor is a file that is no text
    fs::write(d.0.join(FILE), b"\xff\xfe{}").unwrap();
    assert!(matches!(Store::at(&d.0).load().1, Origin::Damaged { kept: Some(_), .. }));
}

#[cfg(unix)]
#[test]
fn a_file_that_cannot_be_read_is_never_written() {
    use std::os::unix::fs::PermissionsExt as _;
    let d = Dir::new("unreadable");
    fs::write(d.0.join(FILE), sample().to_json()).unwrap();
    fs::set_permissions(d.0.join(FILE), fs::Permissions::from_mode(0o200)).unwrap();
    if fs::read(d.0.join(FILE)).is_ok() {
        return; // (run as root: everything can be read)
    }
    let mut store = Store::at(&d.0);
    let (s, origin) = store.load();
    assert!(matches!(origin, Origin::Unreadable(_)), "{origin:?}");
    assert_eq!(s, Settings::default());
    assert!(!store.save(&s).unwrap());
    fs::set_permissions(d.0.join(FILE), fs::Permissions::from_mode(0o600)).unwrap();
    assert_eq!(Store::at(&d.0).load().0, sample());
}

/// What eframe 0.37 writes as its `app.ron` (`ron::ser::to_writer_pretty` of the map),
/// with the escapes it writes.
const LEGACY_RON: &str = r##"{
    "vault": "/srv/team wiki",
    "vaults": "/home/me/Notes\n/srv/team wiki",
    "session:/home/me/Notes": "1\nlive\ta.md\nreading\tsub/b.md",
    "session:/gone/vault": "0\nsource\tx.md",
    "recent": "/srv/team wiki\n/home/me/Notes",
    "bookmarks": "/home/me/Notes\tsub/b.md",
    "workspaces": "{\"Writing\":\"{\\\"panes\\\":2}\"}",
    "dark": "false",
    "theme": "3",
    "accent": "#12abff80",
    "font": "14.3",
    "readable": "false",
    "source": "true",
    "reading": "true",
    "ribbon": "false",
    "templates": "Meta/Templates",
    "attach": "Assets",
    "unique": "Inbox",
    "snap_minutes": "2",
    "snap_days": "30",
    "smart_quotes": "true",
    "smart_dashes": "true",
    "text_replace": "true",
    "web_links": "true",
    "doc_backlinks": "true",
    "lang": "1",
    "hotkeys": "Open today's daily note\tCmd+Shift\tD",
    "egui": "(memory: ())",
    "window": "(inner_size: (1280.0, 820.0))",
}"##;

#[test]
fn the_settings_of_app_ron_are_taken_over_once() {
    let d = Dir::new("legacy");
    fs::write(d.0.join(LEGACY), LEGACY_RON).unwrap();
    let (s, origin) = Store::at(&d.0).load();
    assert_eq!(origin, Origin::Legacy);
    assert_eq!(s, sample());
    // settings.json is written at once; app.ron stays as it was, for the window's own state
    assert_eq!(Store::at(&d.0).load(), (sample(), Origin::File));
    assert_eq!(fs::read_to_string(d.0.join(LEGACY)).unwrap(), LEGACY_RON);
    // from then on settings.json counts, whatever app.ron says
    let mut changed = sample();
    changed.vaults.push(PathBuf::from("/third"));
    Store::at(&d.0).save(&changed).unwrap();
    assert_eq!(Store::at(&d.0).load().0, changed);
}

#[test]
fn app_ron_as_eframe_writes_it() {
    // eframe's own writer, as `FileStorage` calls it, with text that needs escapes
    let mut map = HashMap::new();
    map.insert("vaults".to_string(), "/a \"quoted\" \\ vault\n/ü/日本".to_string());
    map.insert("session:/ü/日本".to_string(), "0\nlive\tnote\u{1}.md".to_string());
    map.insert("templates".to_string(), "T\r\n".to_string());
    let d = Dir::new("ron");
    let text = ron::Options::default().to_string_pretty(&map, Default::default()).unwrap();
    fs::write(d.0.join(LEGACY), text).unwrap();
    let (s, _) = Store::at(&d.0).load();
    assert_eq!(s.vaults, vec![PathBuf::from("/a \"quoted\" \\ vault"), PathBuf::from("/ü/日本")]);
    assert_eq!(s.sessions[&PathBuf::from("/ü/日本")], "0\nlive\tnote\u{1}.md");
    assert_eq!(s.template_folder, "T\r\n");
    // an app.ron that does not parse is no settings: the defaults
    let d = Dir::new("ron-bad");
    fs::write(d.0.join(LEGACY), "{ \"vaults\": ").unwrap();
    assert_eq!(Store::at(&d.0).load(), (Settings::default(), Origin::Fresh));
}

#[test]
fn values_that_did_not_parse_before_are_read_as_before() {
    let map: HashMap<String, String> = [("dark", "yes"), ("font", "big"), ("theme", "-1"), ("snap_minutes", ""), ("accent", "red"), ("ribbon", "1"), ("source", "TRUE")].into_iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
    let s = Settings::from_legacy(&map);
    assert!(!s.dark && !s.ribbon && !s.source_mode);
    assert_eq!((s.font_size, s.theme, s.snapshot_minutes, s.accent), (16.0, 0, 5, None));
}

#[test]
fn colours_as_egui_reads_them() {
    assert_eq!(hex_color("#12abff80"), Some([0x12, 0xab, 0xff, 0x80]));
    assert_eq!(hex_color("#12abff"), Some([0x12, 0xab, 0xff, 255]));
    assert_eq!(hex_color("#1af"), Some([0x11, 0xaa, 0xff, 255]));
    assert_eq!(hex_color("#1af8"), Some([0x11, 0xaa, 0xff, 0x88]));
    for bad in ["", "#", "12abff", "#12abf", "#12abfg", "#+2abff80"] {
        assert_eq!(hex_color(bad), None, "{bad}");
    }
    assert_eq!(hex_text([0x12, 0xab, 0xff, 0x80]), "#12abff80");
}

#[test]
fn writers_at_the_same_time_leave_one_whole_file() {
    let d = Dir::new("race");
    let writers: Vec<Settings> = (0..4)
        .map(|i| {
            let mut s = sample();
            s.vaults = (0..200).map(|k| PathBuf::from(format!("/writer{i}/vault{k}"))).collect();
            s.language = i;
            s
        })
        .collect();
    std::thread::scope(|scope| {
        for s in &writers {
            let dir = d.0.clone();
            scope.spawn(move || {
                for k in 0..40 {
                    let mut s = s.clone();
                    s.snapshot_days = k;
                    Store::at(&dir).save(&s).unwrap();
                }
            });
        }
        // a reader meanwhile sees one writer's file, whole
        for _ in 0..100 {
            if let (s, Origin::File) = Store::at(&d.0).load() {
                assert!(writers.iter().any(|w| w.vaults == s.vaults && w.language == s.language));
            }
        }
    });
    let (s, origin) = Store::at(&d.0).load();
    assert_eq!(origin, Origin::File);
    assert!(writers.iter().any(|w| Settings { snapshot_days: w.snapshot_days, ..s.clone() } == *w));
    assert_eq!(s.snapshot_days, 39);
    // no file of a writer is left behind
    let names: Vec<_> = fs::read_dir(&d.0).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert_eq!(names, [FILE]);
}

#[test]
fn the_old_name_is_taken_over_once() {
    let (old, new) = (Dir::new("old-name"), Dir::new("new-name"));
    let _ = fs::remove_dir(&new.0);
    fs::write(old.0.join(LEGACY), LEGACY_RON).unwrap();
    adopt_old_name(&old.0, &new.0);
    assert_eq!(fs::read_to_string(new.0.join(LEGACY)).unwrap(), LEGACY_RON);
    // never over what the new name has
    fs::write(old.0.join(LEGACY), "{}").unwrap();
    adopt_old_name(&old.0, &new.0);
    assert_eq!(fs::read_to_string(new.0.join(LEGACY)).unwrap(), LEGACY_RON);
    assert_eq!(Store::at(&new.0).load(), (sample(), Origin::Legacy));
}

#[test]
fn the_data_folder_of_a_test_is_its_own() {
    let named = std::env::temp_dir().join("nv-settings-named");
    crate::test_hooks::DATA_DIR.set(Some(named.clone()));
    assert_eq!(data_dir(), Some(named));
    crate::test_hooks::DATA_DIR.set(None);
    assert_ne!(data_dir(), storage_dir(APP_ID));
    assert!(data_dir().unwrap().starts_with(std::env::temp_dir()));
}

#[test]
fn the_data_folder_is_where_eframe_keeps_it() {
    // (the GUI's tests compare it with eframe's own function)
    let d = storage_dir(APP_ID);
    if cfg!(any(target_os = "linux", target_os = "macos", target_os = "windows")) && std::env::home_dir().is_some() {
        let d = d.unwrap();
        assert!(d.is_absolute());
        let last = d.iter().next_back().unwrap().to_string_lossy().into_owned();
        assert!(["notesvault", "NotesVault", "data"].contains(&last.as_str()), "{d:?}");
    }
}
