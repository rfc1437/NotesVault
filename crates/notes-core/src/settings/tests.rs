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
    let mut s = Settings {
        vaults: vec![PathBuf::from("/home/me/Notes"), PathBuf::from("/srv/team wiki")],
        vault: Some(PathBuf::from("/srv/team wiki")),
        ..Default::default()
    };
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
    let mut odd = Settings { vaults: vec![PathBuf::from("/a\tb"), PathBuf::from("C:\\x")], ..Default::default() };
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
    // nor is a file that is no text; it is kept beside the one kept before, not in its place
    fs::write(d.0.join(FILE), b"\xff\xfe{}").unwrap();
    let Origin::Damaged { kept: Some(kept), .. } = Store::at(&d.0).load().1 else { panic!() };
    assert_eq!(fs::read(kept).unwrap(), b"\xff\xfe{}");
    assert_eq!(fs::read_to_string(d.0.join(DAMAGED)).unwrap(), torn);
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
    assert_eq!(names.len(), 2, "{names:?}");
    assert!(names.contains(&FILE.into()) && names.contains(&LOCK.into()), "{names:?}");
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

/// On Windows the folder is the shell's roaming application data folder, as eframe has it:
/// `%APPDATA%` is not asked, so a value of its own for this program (or none) does not move
/// the settings away from the ones the window left.
#[cfg(windows)]
#[test]
fn the_data_folder_is_the_shells_roaming_folder_whatever_appdata_says() {
    let roaming = roaming_appdata().expect("the shell names the folder");
    assert!(roaming.is_absolute(), "{roaming:?}");
    assert_eq!(storage_dir(APP_ID), Some(roaming.join(APP_ID).join("data")));
    assert_eq!(storage_dir(OLD_APP_ID), Some(roaming.join(OLD_APP_ID).join("data")));
    // a child with another `%APPDATA%` (and one with none) finds the same folder: this very
    // test, run again, compares its folder with the one handed down
    const WANT: &str = "NV_TEST_ROAMING_WANTED";
    if let Some(want) = std::env::var_os(WANT) {
        assert_eq!(roaming.as_os_str(), want, "APPDATA={:?}", std::env::var_os("APPDATA"));
        return;
    }
    let elsewhere = std::env::temp_dir().join("nv-settings-not-the-roaming-folder");
    assert_ne!(elsewhere, roaming);
    for appdata in [Some(&elsewhere), None] {
        let mut cmd = std::process::Command::new(std::env::current_exe().unwrap());
        cmd.args(["--exact", "settings::tests::the_data_folder_is_the_shells_roaming_folder_whatever_appdata_says", "--test-threads=1"]).env(WANT, &roaming);
        match appdata {
            Some(dir) => cmd.env("APPDATA", dir),
            None => cmd.env_remove("APPDATA"),
        };
        let out = crate::test_hooks::output(&mut cmd).unwrap();
        assert!(out.status.success(), "{appdata:?}: {}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        assert!(String::from_utf8_lossy(&out.stdout).contains("1 passed"), "{}", String::from_utf8_lossy(&out.stdout));
    }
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

/// Two programs that loaded the same settings: what each changes stays when the other saves.
#[test]
fn a_save_keeps_what_another_program_saved_meanwhile() {
    let d = Dir::new("merge");
    let mut first = sample();
    first.unknown.insert("tui_keys".into(), serde_json::json!({"quit": "q"}));
    Store::at(&d.0).save(&first).unwrap();
    let (mut a, mut b) = (Store::at(&d.0), Store::at(&d.0));
    let (mut sa, mut sb) = (a.load().0, b.load().0);
    assert_eq!((&sa, &sb), (&first, &first));
    // A adds a layout, a session, a bookmark and a vault, and drops a session
    sa.workspaces.insert("Review".into(), "{\"panes\":3}".into());
    sa.sessions.insert(PathBuf::from("/a/vault"), "0\nlive\ta.md".into());
    sa.sessions.remove(&PathBuf::from("/gone/vault"));
    sa.bookmarks.push((PathBuf::from("/a/vault"), PathBuf::from("a.md")));
    sa.vaults.push(PathBuf::from("/a/vault"));
    assert!(a.save(&sa).unwrap());
    // B, which saw none of it, switches smart quotes off and has tabs and a bookmark of its own
    sb.smart_quotes = false;
    sb.sessions.insert(PathBuf::from("/b/vault"), "0\nsource\tb.md".into());
    sb.bookmarks.remove(0);
    sb.bookmarks.push((PathBuf::from("/b/vault"), PathBuf::from("b.md")));
    sb.vaults.insert(0, PathBuf::from("/b/vault"));
    assert!(b.save(&sb).unwrap());
    let mut both = first.clone();
    both.workspaces.insert("Review".into(), "{\"panes\":3}".into());
    both.sessions.insert(PathBuf::from("/a/vault"), "0\nlive\ta.md".into());
    both.sessions.insert(PathBuf::from("/b/vault"), "0\nsource\tb.md".into());
    both.sessions.remove(&PathBuf::from("/gone/vault"));
    both.bookmarks = vec![(PathBuf::from("/b/vault"), PathBuf::from("b.md")), (PathBuf::from("/a/vault"), PathBuf::from("a.md"))];
    both.vaults = vec![PathBuf::from("/b/vault"), PathBuf::from("/home/me/Notes"), PathBuf::from("/srv/team wiki"), PathBuf::from("/a/vault")];
    both.smart_quotes = false;
    assert_eq!(Store::at(&d.0).load(), (both.clone(), Origin::File));
    // both run on, each with its own picture: a later save of A undoes nothing of B's,
    // and one of B's nothing of A's, though neither read the file again
    sa.font_size = 19.0;
    sa.workspaces.remove("Writing");
    assert!(a.save(&sa).unwrap());
    sb.dark = true;
    assert!(b.save(&sb).unwrap());
    // (the same settings again write nothing, whatever the file holds by now)
    assert!(!a.save(&sa).unwrap());
    assert!(!b.save(&sb).unwrap());
    both.font_size = 19.0;
    both.workspaces.remove("Writing");
    both.dark = true;
    let (s, origin) = Store::at(&d.0).load();
    assert_eq!((&s, origin), (&both, Origin::File));
    assert_eq!(s.unknown["tui_keys"]["quit"], "q");
    // where both changed one value, the later save stands
    sa.language = 0;
    sb.language = 2;
    a.save(&sa).unwrap();
    b.save(&sb).unwrap();
    assert_eq!(Store::at(&d.0).load().0.language, 2);
}

/// Keys a later version wrote after this program's load are kept by its save, and settings
/// another program wrote where there were none are not replaced by a first save.
#[test]
fn a_save_keeps_keys_and_files_that_came_after_the_load() {
    let d = Dir::new("merge-late");
    let mut fresh = Store::at(&d.0);
    let (mut s, origin) = fresh.load();
    assert_eq!(origin, Origin::Fresh);
    fs::write(d.0.join(FILE), r#"{"vaults": ["/v"], "smart_dashes": true, "later": {"a": 1}}"#).unwrap();
    s.dark = false;
    assert!(fresh.save(&s).unwrap());
    let (back, origin) = Store::at(&d.0).load();
    assert_eq!(origin, Origin::File);
    assert_eq!((back.vaults.clone(), back.smart_dashes, back.dark), (vec![PathBuf::from("/v")], true, false));
    assert_eq!(back.unknown["later"]["a"], 1);
    // a settings.json another program made while this one took over app.ron stays
    let d = Dir::new("merge-legacy");
    fs::write(d.0.join(LEGACY), LEGACY_RON).unwrap();
    let mut store = Store::at(&d.0);
    store.view = Some(sample().to_json()); // (as `load` leaves it before its save)
    let mut other = sample();
    other.workspaces.insert("Other".into(), "{}".into());
    Store::at(&d.0).save(&other).unwrap();
    assert!(!store.save(&sample()).unwrap());
    assert_eq!(Store::at(&d.0).load().0, other);
}

/// A save waits for the lock another program holds, and is whole once it has it.
#[test]
#[cfg_attr(not(feature = "timing-tests"), ignore = "depends on real time: cargo test --features timing-tests")]
fn a_save_waits_for_the_lock() {
    let d = Dir::new("lock");
    Store::at(&d.0).save(&sample()).unwrap();
    let before = fs::read(d.0.join(FILE)).unwrap();
    let held = lock(&d.0).unwrap();
    let (dir, done) = (d.0.clone(), std::sync::atomic::AtomicBool::new(false));
    std::thread::scope(|scope| {
        scope.spawn(|| {
            let mut store = Store::at(&dir);
            let (mut s, _) = store.load();
            s.smart_quotes = false;
            assert!(store.save(&s).unwrap());
            done.store(true, std::sync::atomic::Ordering::SeqCst);
        });
        std::thread::sleep(std::time::Duration::from_millis(150));
        assert!(!done.load(std::sync::atomic::Ordering::SeqCst), "the save went on without the lock");
        assert_eq!(fs::read(d.0.join(FILE)).unwrap(), before);
        drop(held);
    });
    assert!(!Store::at(&d.0).load().0.smart_quotes);
}

/// A save that does not wait for the lock (`save_within`), while another program holds it (a
/// real lock, held by another process): it comes back at once, and has done nothing. The
/// file is as it was, also one that program left damaged meanwhile, which is not kept aside
/// either. Once the lock is free the same save keeps the damaged file aside and writes.
#[test]
#[cfg_attr(not(feature = "timing-tests"), ignore = "depends on real time: cargo test --features timing-tests")]
fn a_save_that_does_not_wait_does_nothing_without_the_lock() {
    use crate::test_hooks::Peer;
    let d = Dir::new("lock-no-wait");
    Store::at(&d.0).save(&sample()).unwrap();
    let mut store = Store::at(&d.0);
    let (mut s, origin) = store.load();
    assert_eq!(origin, Origin::File);
    let peer = Peer::hold(&d.0, "app::tests::another_program_holds_the_settings");
    fs::write(d.0.join(FILE), "{ not json").unwrap();
    s.smart_quotes = !s.smart_quotes;
    let from = std::time::Instant::now();
    for wait in [std::time::Duration::ZERO, LOCK_MOMENT] {
        assert_eq!(store.save_within(&s, wait).unwrap(), None);
    }
    assert!(from.elapsed() < LOCK_WAIT / 5, "{:?}", from.elapsed());
    assert!(!d.0.join(DAMAGED).exists(), "kept aside without the lock");
    assert_eq!(fs::read_to_string(d.0.join(FILE)).unwrap(), "{ not json", "written without the lock");
    peer.release("");
    assert_eq!(store.save_within(&s, std::time::Duration::ZERO).unwrap(), Some(true));
    assert_eq!(fs::read_to_string(d.0.join(DAMAGED)).unwrap(), "{ not json");
    assert_eq!(Store::at(&d.0).load(), (s, Origin::File));
}

const CHILD: &str = "NV_SETTINGS_CHILD";
const ROUNDS: usize = 25;

/// One program of `programs_at_the_same_time_lose_no_change`: it loads once, and saves
/// `ROUNDS` times, each time with one more layout, tab list and bookmark of its own.
fn run_program(dir: &Path, name: &str, mut each: impl FnMut(&mut Settings, usize)) {
    let mut store = Store::at(dir);
    let (mut s, origin) = store.load();
    assert_eq!(origin, Origin::File);
    for k in 0..ROUNDS {
        s.workspaces.insert(format!("{name}-{k}"), format!("{{\"n\":{k}}}"));
        s.sessions.insert(PathBuf::from(format!("/{name}/vault{k}")), format!("{k}"));
        s.bookmarks.push((PathBuf::from(format!("/{name}")), PathBuf::from(format!("{k}.md"))));
        each(&mut s, k);
        assert!(store.save(&s).unwrap());
    }
}

/// The other process of `programs_at_the_same_time_lose_no_change` (this test binary, run
/// again with `CHILD` naming the folder); as a test of its own it does nothing.
#[test]
fn a_second_process_saves() {
    let Some(dir) = std::env::var_os(CHILD).map(PathBuf::from) else { return };
    fs::write(dir.join("ready"), "").unwrap();
    // (the first save waits for the lock the test holds until all are at the start)
    run_program(&dir, "child", |s, _| s.smart_quotes = false);
}

/// A second process and two more stores in this one, each loaded once and saving again and
/// again against the others: at the end every change of every one of them is in the file.
#[test]
#[cfg_attr(not(feature = "timing-tests"), ignore = "depends on real time: cargo test --features timing-tests")]
fn programs_at_the_same_time_lose_no_change() {
    let d = Dir::new("processes");
    let mut first = sample();
    first.unknown.insert("later".into(), 3.into());
    Store::at(&d.0).save(&first).unwrap();
    let held = lock(&d.0).unwrap();
    let mut cmd = std::process::Command::new(std::env::current_exe().unwrap());
    cmd.args(["--exact", "settings::tests::a_second_process_saves", "--test-threads=1"]).env(CHILD, &d.0).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    let mut child = crate::test_hooks::spawn(&mut cmd).unwrap();
    let start = std::time::Instant::now();
    while !d.0.join("ready").exists() {
        assert!(start.elapsed() < std::time::Duration::from_secs(60) && child.try_wait().unwrap().is_none(), "the other process did not start");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    fs::remove_file(d.0.join("ready")).unwrap();
    let dir = &d.0;
    std::thread::scope(|scope| {
        scope.spawn(move || run_program(dir, "gui", |s, k| s.font_size = 10.0 + k as f32));
        scope.spawn(move || run_program(dir, "tui", |s, k| s.snapshot_days = 100 + k as u32));
        std::thread::sleep(std::time::Duration::from_millis(50));
        drop(held);
    });
    assert!(child.wait().unwrap().success(), "the other process failed");
    drop(child);
    let (s, origin) = Store::at(&d.0).load();
    assert_eq!(origin, Origin::File);
    for name in ["child", "gui", "tui"] {
        for k in 0..ROUNDS {
            assert_eq!(s.workspaces.get(&format!("{name}-{k}")), Some(&format!("{{\"n\":{k}}}")), "{name} {k}");
            assert_eq!(s.sessions.get(&PathBuf::from(format!("/{name}/vault{k}"))), Some(&format!("{k}")), "{name} {k}");
            assert!(s.bookmarks.contains(&(PathBuf::from(format!("/{name}")), PathBuf::from(format!("{k}.md")))), "{name} {k}");
        }
    }
    assert_eq!((s.workspaces.len(), s.sessions.len(), s.bookmarks.len()), (first.workspaces.len() + 3 * ROUNDS, first.sessions.len() + 3 * ROUNDS, first.bookmarks.len() + 3 * ROUNDS));
    assert_eq!((s.smart_quotes, s.font_size, s.snapshot_days), (false, 10.0 + (ROUNDS - 1) as f32, 100 + (ROUNDS - 1) as u32));
    // what none of them touched is as it was
    assert_eq!((s.vaults, s.hotkeys, s.unknown), (first.vaults, first.hotkeys, first.unknown));
}

/// Every name a damaged file could be kept under is taken by something that is no file.
fn block_kept_names(dir: &Path) {
    for name in kept_names(dir) {
        fs::create_dir(name).unwrap();
    }
}

#[test]
fn a_damaged_file_that_cannot_be_kept_is_not_replaced() {
    for text in [r#"{"vaults": ["/a", 7], "dark": "yes", "later": 1}"#, "{\"vaults\": [\"/a\""] {
        let d = Dir::new("unkept");
        fs::write(d.0.join(FILE), text).unwrap();
        block_kept_names(&d.0);
        let mut store = Store::at(&d.0);
        let (mut s, origin) = store.load();
        let Origin::Damaged { kept: None, .. } = &origin else { panic!("{origin:?}") };
        assert!(origin.warning().unwrap().contains("could not be kept aside"));
        // no save replaces it, changed settings or not, however often it is tried
        for _ in 0..2 {
            let e = store.save(&s).unwrap_err();
            assert!(e.to_string().contains("not replaced"), "{e}");
            s.dark = !s.dark;
        }
        assert_eq!(fs::read_to_string(d.0.join(FILE)).unwrap(), text);
        let names: Vec<_> = fs::read_dir(&d.0).unwrap().map(|e| e.unwrap().file_name()).filter(|n| n.to_string_lossy().ends_with(".tmp")).collect();
        assert_eq!(names, [] as [std::ffi::OsString; 0]);
        // once there is room for it, it is kept as it was and the save goes through
        fs::remove_dir(d.0.join(DAMAGED)).unwrap();
        assert!(store.save(&s).unwrap());
        assert_eq!(fs::read_to_string(d.0.join(DAMAGED)).unwrap(), text);
        let (back, origin) = Store::at(&d.0).load();
        assert_eq!((back, origin), (s, Origin::File));
    }
}

#[test]
fn a_file_damaged_after_the_load_is_kept_or_not_replaced() {
    let d = Dir::new("late-damage");
    Store::at(&d.0).save(&sample()).unwrap();
    let mut store = Store::at(&d.0);
    let (mut s, origin) = store.load();
    assert_eq!(origin, Origin::File);
    // another program leaves half a file, and it cannot be kept: the save refuses
    let torn = "{\"vaults\": [\"/x\"], \"dark\": tr";
    fs::write(d.0.join(FILE), torn).unwrap();
    block_kept_names(&d.0);
    s.font_size = 21.0;
    assert!(store.save(&s).is_err());
    assert_eq!(fs::read_to_string(d.0.join(FILE)).unwrap(), torn);
    // it can be kept: it is, and then replaced
    fs::remove_dir(d.0.join(DAMAGED)).unwrap();
    assert!(store.save(&s).unwrap());
    assert_eq!(fs::read_to_string(d.0.join(DAMAGED)).unwrap(), torn);
    assert_eq!(Store::at(&d.0).load(), (s.clone(), Origin::File));
    // a file damaged at the load and damaged otherwise by the save: both are kept
    let d = Dir::new("late-damage-twice");
    let (one, two) = ("{\"dark\": 1}", "{\"dark\": 2, \"later\": true}");
    fs::write(d.0.join(FILE), one).unwrap();
    let mut store = Store::at(&d.0);
    let (mut s, origin) = store.load();
    assert_eq!(origin, Origin::Damaged { kept: Some(d.0.join(DAMAGED)), keys: vec!["dark".into()] });
    fs::write(d.0.join(FILE), two).unwrap();
    s.reading = true;
    assert!(store.save(&s).unwrap());
    assert_eq!(fs::read_to_string(d.0.join(DAMAGED)).unwrap(), one);
    assert_eq!(fs::read_to_string(d.0.join(format!("{DAMAGED}.1"))).unwrap(), two);
    // what could be read of the second is in the file that replaced it
    let (back, origin) = Store::at(&d.0).load();
    assert_eq!(origin, Origin::File);
    assert_eq!((back.reading, back.dark, &back.unknown["later"]), (true, true, &Value::Bool(true)));
}

/// Without the lock no file is replaced: the save fails, and goes through once it can be had.
#[test]
fn a_save_without_the_lock_replaces_nothing() {
    let d = Dir::new("no-lock");
    Store::at(&d.0).save(&sample()).unwrap();
    let before = fs::read(d.0.join(FILE)).unwrap();
    // (a lock file that cannot be opened: a folder has its name)
    fs::remove_file(d.0.join(LOCK)).unwrap();
    fs::create_dir(d.0.join(LOCK)).unwrap();
    let mut store = Store::at(&d.0);
    let (mut s, origin) = store.load();
    assert_eq!(origin, Origin::File);
    s.smart_quotes = false;
    for _ in 0..2 {
        assert!(store.save(&s).is_err());
        assert_eq!(fs::read(d.0.join(FILE)).unwrap(), before);
    }
    // nor by a store that never loaded, nor is a damaged file kept or replaced
    assert!(Store::at(&d.0).save(&Settings::default()).is_err());
    assert_eq!(fs::read(d.0.join(FILE)).unwrap(), before);
    let names: Vec<_> = fs::read_dir(&d.0).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert_eq!(names.len(), 2, "{names:?}");
    fs::remove_dir(d.0.join(LOCK)).unwrap();
    assert!(store.save(&s).unwrap());
    assert_eq!(Store::at(&d.0).load(), (s, Origin::File));
}

/// A named pipe under the lock file's name is not waited for: opening it for the lock would
/// wait for a reader for ever, before the wait for the lock itself (which ends) begins. The
/// save fails at once, replaces nothing, and goes through once a regular file can be there.
#[cfg(unix)]
#[test]
#[cfg_attr(not(feature = "timing-tests"), ignore = "depends on real time: cargo test --features timing-tests")]
fn a_pipe_as_the_lock_file_is_not_waited_for() {
    let d = Dir::new("lock-pipe");
    // a lock file that is not there yet is made, as a regular file
    assert!(!d.0.join(LOCK).exists());
    Store::at(&d.0).save(&sample()).unwrap();
    assert!(fs::symlink_metadata(d.0.join(LOCK)).unwrap().is_file());
    let before = fs::read(d.0.join(FILE)).unwrap();
    fs::remove_file(d.0.join(LOCK)).unwrap();
    assert!(std::process::Command::new("mkfifo").arg(d.0.join(LOCK)).status().unwrap().success());
    // (another thread: a regression waits for ever, and the test says so in place of hanging)
    let (dir, (tx, rx)) = (d.0.clone(), std::sync::mpsc::channel());
    std::thread::spawn(move || {
        let start = std::time::Instant::now();
        let mut store = Store::at(&dir);
        let (mut s, origin) = store.load();
        s.smart_quotes = false;
        let _ = tx.send((origin, store.save(&s).map_err(|e| e.to_string()), lock(&dir).is_err(), start.elapsed()));
    });
    let (origin, saved, no_lock, took) = rx.recv_timeout(std::time::Duration::from_secs(20)).expect("the lock waits for a reader of the pipe");
    assert_eq!(origin, Origin::File);
    assert!(saved.as_ref().is_err_and(|e| e.contains("lock file")) && no_lock, "{saved:?}");
    assert!(took < LOCK_WAIT, "{took:?}: not even the wait for a held lock is due");
    assert_eq!(fs::read(d.0.join(FILE)).unwrap(), before);
    // a link to the pipe is no way around it
    let pipe = d.0.join("pipe");
    fs::rename(d.0.join(LOCK), &pipe).unwrap();
    std::os::unix::fs::symlink(&pipe, d.0.join(LOCK)).unwrap();
    assert!(lock(&d.0).is_err());
    fs::remove_file(d.0.join(LOCK)).unwrap();
    // an existing regular lock file is opened as before, and held against the others
    let mut store = Store::at(&d.0);
    let (mut s, _) = store.load();
    s.smart_quotes = false;
    assert!(store.save(&s).unwrap());
    let held = lock(&d.0).unwrap();
    let other = fs::OpenOptions::new().write(true).open(d.0.join(LOCK)).unwrap();
    assert!(matches!(other.try_lock(), Err(fs::TryLockError::WouldBlock)));
    drop(held);
    other.try_lock().unwrap();
}

/// A link under the name of the kept file is no copy: it may lead to `settings.json` itself.
#[cfg(unix)]
#[test]
fn a_link_is_not_taken_for_the_kept_file() {
    let d = Dir::new("kept-link");
    let text = r#"{"vaults": ["/a", 7], "dark": "yes"}"#;
    fs::write(d.0.join(FILE), text).unwrap();
    std::os::unix::fs::symlink(d.0.join(FILE), d.0.join(DAMAGED)).unwrap();
    let mut store = Store::at(&d.0);
    let (s, origin) = store.load();
    let next = d.0.join(format!("{DAMAGED}.1"));
    assert_eq!(origin, Origin::Damaged { kept: Some(next.clone()), keys: vec!["dark".into(), "vaults".into()] });
    assert!(store.save(&s).unwrap());
    assert!(fs::symlink_metadata(&next).unwrap().is_file());
    assert_eq!(fs::read_to_string(&next).unwrap(), text);
    assert!(fs::symlink_metadata(d.0.join(DAMAGED)).unwrap().is_symlink());
    // with a link under every name there is no copy, and the file is not replaced: also
    // links in a chain, a relative one and one that leads nowhere
    let d = Dir::new("kept-links");
    fs::write(d.0.join(FILE), text).unwrap();
    for (i, name) in kept_names(&d.0).enumerate() {
        let to = match i {
            0 => d.0.join(FILE),
            1 => PathBuf::from(FILE),
            2 => d.0.join("nowhere"),
            _ => d.0.join(DAMAGED),
        };
        std::os::unix::fs::symlink(to, name).unwrap();
    }
    let mut store = Store::at(&d.0);
    let (mut s, origin) = store.load();
    assert!(matches!(origin, Origin::Damaged { kept: None, .. }), "{origin:?}");
    s.dark = false;
    assert!(store.save(&s).is_err());
    assert_eq!(fs::read_to_string(d.0.join(FILE)).unwrap(), text);
    assert!(!d.0.join("nowhere").exists());
}

#[test]
fn recent_files_of_two_programs_are_the_newest_of_both() {
    let d = Dir::new("recent");
    let file = |n: &str| PathBuf::from(format!("/v/{n}.md"));
    let files = |names: &[&str]| names.iter().map(|n| file(n)).collect::<Vec<_>>();
    let open = |s: &mut Settings, n: &str| {
        s.recent.retain(|p| *p != file(n));
        s.recent.insert(0, file(n));
        s.recent.truncate(RECENT_MAX);
    };
    let mut first = sample();
    first.recent = files(&["0", "1", "2", "3", "4", "5", "6", "7", "8", "9"]);
    Store::at(&d.0).save(&first).unwrap();
    let (mut a, mut b) = (Store::at(&d.0), Store::at(&d.0));
    let (mut sa, mut sb) = (a.load().0, b.load().0);
    open(&mut sa, "X");
    open(&mut sb, "Y");
    a.save(&sa).unwrap();
    b.save(&sb).unwrap();
    assert_eq!(Store::at(&d.0).load().0.recent, files(&["Y", "X", "0", "1", "2", "3", "4", "5", "6", "7"]));
    // A opens one of its list again and a new one: both go to the front, B's Y stays
    open(&mut sa, "5");
    open(&mut sa, "Z");
    a.save(&sa).unwrap();
    assert_eq!(Store::at(&d.0).load().0.recent, files(&["Z", "5", "Y", "X", "0", "1", "2", "3", "4", "6"]));
    // B opens the file its full list had dropped: it is back, in front
    open(&mut sb, "W");
    b.save(&sb).unwrap();
    open(&mut sb, "9");
    b.save(&sb).unwrap();
    assert_eq!(Store::at(&d.0).load().0.recent, files(&["9", "W", "Z", "5", "Y", "X", "0", "1", "2", "3"]));
    // a list one of them cleared has what the other opened since, and nothing of before
    let d = Dir::new("recent-clear");
    Store::at(&d.0).save(&first).unwrap();
    let (mut a, mut b) = (Store::at(&d.0), Store::at(&d.0));
    let (mut sa, mut sb) = (a.load().0, b.load().0);
    open(&mut sa, "X");
    a.save(&sa).unwrap();
    sb.recent.clear();
    b.save(&sb).unwrap();
    assert_eq!(Store::at(&d.0).load().0.recent, files(&["X"]));
}

/// The names in the folder `dir`, sorted.
fn names(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
    v.sort();
    v
}

/// Settings that could not be read at the start are not written over, and what was changed
/// since is not told as saved: a save says why until the file can be read. Then it puts the
/// changes into what the file holds, and nothing of the file is lost for the defaults this
/// run started from.
#[test]
fn settings_unreadable_at_the_start_are_kept_and_changes_told_as_unsaved() {
    let d = Dir::new("unreadable-changed");
    let file = d.0.join(FILE);
    // (no file to read: a folder has its name, with something in it that must stay)
    fs::create_dir(&file).unwrap();
    fs::write(file.join("theirs"), "kept").unwrap();
    let mut store = Store::at(&d.0);
    let (mut s, origin) = store.load();
    assert!(matches!(origin, Origin::Unreadable(_)) && origin.warning().is_some(), "{origin:?}");
    assert_eq!(s, Settings::default());
    // nothing changed: nothing to save, and nothing to say
    assert!(!store.save(&s).unwrap());
    // a change is not saved, and said so, each time
    s.dark = !s.dark;
    s.vaults.push(PathBuf::from("/home/me/New"));
    for _ in 0..2 {
        let e = store.save(&s).expect_err("settings that were not written were told as saved");
        assert!(e.to_string().contains("settings.json could not be read") && e.to_string().contains("left as it is"), "{e}");
        assert_eq!(fs::read_to_string(file.join("theirs")).unwrap(), "kept");
    }
    assert_eq!(names(&d.0), [FILE, LOCK], "nothing was kept aside or written");
    // the file can be read again: it holds what another program has there
    fs::remove_file(file.join("theirs")).unwrap();
    fs::remove_dir(&file).unwrap();
    fs::write(&file, sample().to_json()).unwrap();
    assert!(store.save(&s).unwrap());
    let (now, origin) = Store::at(&d.0).load();
    assert_eq!(origin, Origin::File);
    let mut want = sample();
    want.dark = s.dark;
    want.vaults.insert(0, PathBuf::from("/home/me/New"));
    assert_eq!(now, want, "the file took what was changed here, and kept the rest");
    // saved now: the same settings again are nothing new
    assert!(!store.save(&s).unwrap());
}

/// A file that could be read at the start and cannot be read at a save is left as it is, and
/// the save says so.
#[test]
fn a_file_that_cannot_be_read_at_a_save_is_left_and_said() {
    let d = Dir::new("unreadable-later");
    let file = d.0.join(FILE);
    let mut store = Store::at(&d.0);
    store.save(&sample()).unwrap();
    let (mut s, _) = store.load();
    fs::remove_file(&file).unwrap();
    fs::create_dir(&file).unwrap();
    s.theme = 1;
    let e = store.save(&s).expect_err("not written");
    assert!(e.to_string().contains("could not be read"), "{e}");
    assert!(file.is_dir());
    fs::remove_dir(&file).unwrap();
    assert!(store.save(&s).unwrap());
    assert_eq!(Store::at(&d.0).load().0.theme, 1);
}

/// A `settings.json` of a later format is another version's file: read as far as it can be,
/// with nothing of it called damaged or kept aside, and never written by this version. Its
/// bytes stay as they are, its format number with them, and a change made here is told as
/// not saved.
#[test]
fn settings_of_a_later_format_are_read_and_never_written() {
    let d = Dir::new("newer");
    let file = d.0.join(FILE);
    // (a value this version cannot read is no damage in a later format)
    let theirs = r#"{"version": 2, "future": {"kept": true}, "dark": false, "theme": "solarized", "vaults": ["/home/me/Notes"]}"#;
    fs::write(&file, theirs).unwrap();
    let mut store = Store::at(&d.0);
    let (mut s, origin) = store.load();
    assert_eq!(origin, Origin::Newer(2));
    let w = origin.warning().expect("told at the start");
    assert!(w.contains("newer version") && w.contains("format 2"), "{w}");
    assert!(!s.dark && s.vaults == [PathBuf::from("/home/me/Notes")] && s.theme == 0, "{s:?}");
    assert_eq!(names(&d.0), [FILE], "nothing is kept aside or locked for a file that is only read");
    // nothing changed: nothing to say
    assert!(!store.save(&s).unwrap());
    s.dark = true;
    for _ in 0..2 {
        let e = store.save(&s).expect_err("a later format was written by this version");
        assert!(e.to_string().contains("newer version of Notes Vault (format 2") && e.to_string().contains("left as it is"), "{e}");
        assert_eq!(fs::read_to_string(&file).unwrap(), theirs);
    }
    assert_eq!(names(&d.0), [FILE, LOCK]);
    // a store that knows nothing of the file (no load) does not replace it either
    assert!(Store::at(&d.0).save(&sample()).is_err());
    assert_eq!(fs::read_to_string(&file).unwrap(), theirs);
}

/// Another program, of a later version, writes its format into the file while this one
/// runs: the next save here leaves that file as it is, and says so. Once the file is of
/// this format again, the save goes through, into what the file holds then.
#[test]
fn a_later_format_written_meanwhile_is_not_replaced() {
    let d = Dir::new("newer-meanwhile");
    let file = d.0.join(FILE);
    let mut store = Store::at(&d.0);
    store.save(&sample()).unwrap();
    let (mut s, origin) = store.load();
    assert_eq!(origin, Origin::File);
    let mut theirs = object(&fs::read(&file).unwrap()).unwrap();
    theirs.insert("version".into(), 7.into());
    theirs.insert("layout".into(), serde_json::json!({"panes": [1, 2]}));
    let theirs = serde_json::to_string(&Value::Object(theirs)).unwrap();
    fs::write(&file, &theirs).unwrap();
    s.font_size = 20.0;
    let e = store.save(&s).expect_err("a later format was written over");
    assert!(e.to_string().contains("format 7"), "{e}");
    assert_eq!(fs::read_to_string(&file).unwrap(), theirs);
    assert_eq!(names(&d.0), [FILE, LOCK], "nothing was kept aside");
    // the same settings again are still not saved
    assert!(store.save(&s).is_err());
    // back in this format (the other program is of this version again)
    let mut back = sample();
    back.theme = 2;
    fs::write(&file, back.to_json()).unwrap();
    assert!(store.save(&s).unwrap());
    let (now, _) = Store::at(&d.0).load();
    assert_eq!((now.font_size, now.theme), (20.0, 2));
    let m = object(&fs::read(&file).unwrap()).unwrap();
    assert_eq!(m["version"], 1);
}

/// A file system without locks is one the settings are saved on all the same; any other
/// failure to lock is an error.
#[test]
fn a_file_system_without_locks_is_told_from_a_lock_that_failed() {
    assert!(lockless(&std::io::ErrorKind::Unsupported.into()));
    assert!(!lockless(&std::io::ErrorKind::PermissionDenied.into()));
}

/// Settings that hold the agent's key (a system without a password store) are their owner's
/// alone to read: the file is made that way, or made so before the key is written into it,
/// and stays so when it is written again.
#[cfg(unix)]
#[test]
fn settings_that_hold_the_agents_key_are_their_owners_alone() {
    use std::os::unix::fs::PermissionsExt as _;
    let mode = |dir: &Dir| fs::metadata(dir.0.join(FILE)).unwrap().permissions().mode() & 0o777;
    // a file that is there, readable by others
    let dir = Dir::new("key-there");
    let mut store = Store::at(&dir.0);
    let mut s = Settings::default();
    store.save(&s).unwrap();
    fs::set_permissions(dir.0.join(FILE), fs::Permissions::from_mode(0o644)).unwrap();
    s.dark = false;
    store.save(&s).unwrap();
    assert_eq!(mode(&dir), 0o644, "without a key the file is as it was");
    s.agent_key = "sk-secret".into();
    store.save(&s).unwrap();
    assert_eq!(mode(&dir), 0o600);
    s.dark = true;
    store.save(&s).unwrap();
    assert_eq!(mode(&dir), 0o600, "and stays so");
    assert!(fs::read_to_string(dir.0.join(FILE)).unwrap().contains("sk-secret"));
    // no file yet: made for its owner alone
    let fresh = Dir::new("key-fresh");
    Store::at(&fresh.0).save(&s).unwrap();
    assert_eq!(mode(&fresh), 0o600);
}

/// A settings file that is kept aside (it could not be read whole) may hold a secret, as
/// the file itself may on a system without a password store: the copy is its owner's alone
/// to read, whatever the file was. And the settings do not print what they hold of secrets.
#[cfg(unix)]
#[test]
fn secrets_in_the_settings_are_read_by_nobody_else() {
    use std::os::unix::fs::PermissionsExt as _;
    let d = Dir::new("aside-private");
    let mut s = Settings { agent_key: "sk-s3ntinel".into(), ..Settings::default() };
    s.git_secrets.insert("git:example.invalid".into(), "ann\ns3ntinel-t0ken".into());
    s.git_signins.insert("example.invalid".into(), false);
    let shown = format!("{s:?}");
    assert!(shown.contains("example.invalid") && !shown.contains("s3ntinel"), "{shown}");
    // a file with those secrets and a field that cannot be read, readable by others
    let torn = s.to_json().replacen("\"theme\":", "\"theme\": \"no number\", \"was\":", 1);
    assert!(torn.contains("s3ntinel-t0ken") && torn.contains("no number"));
    fs::write(d.0.join(FILE), &torn).unwrap();
    fs::set_permissions(d.0.join(FILE), fs::Permissions::from_mode(0o644)).unwrap();
    let Origin::Damaged { kept: Some(kept), .. } = Store::at(&d.0).load().1 else { panic!() };
    assert_eq!(fs::read_to_string(&kept).unwrap(), torn);
    assert_eq!(fs::metadata(&kept).unwrap().permissions().mode() & 0o777, 0o600);
    // a copy that was kept aside before, readable by others, with the same in it: taken
    // for the one, and its owner's alone from then on
    fs::set_permissions(&kept, fs::Permissions::from_mode(0o644)).unwrap();
    let Origin::Damaged { kept: Some(again), .. } = Store::at(&d.0).load().1 else { panic!() };
    assert_eq!((again.clone(), fs::metadata(&again).unwrap().permissions().mode() & 0o777), (kept, 0o600));

    // written and read back: both secrets are as they were, and the store that read them
    // prints neither
    let d = Dir::new("secrets-kept");
    let mut store = Store::at(&d.0);
    store.save(&s).unwrap();
    assert!(!format!("{store:?}").contains("s3ntinel"), "{store:?}");
    let mut store = Store::at(&d.0);
    let (read, origin) = store.load();
    assert_eq!((read.agent_key.expose(), read.git_secrets.get("git:example.invalid").map(|kept| kept.expose()), read.git_signins.get("example.invalid")), ("sk-s3ntinel", Some("ann\ns3ntinel-t0ken"), Some(&false)), "{origin:?}");
    assert!(read == s && !format!("{store:?} {read:?}").contains("s3ntinel"), "{store:?}");
}
