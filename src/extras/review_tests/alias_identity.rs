//! What the window wrote down of a vault opened through a link (File ▸ Open Recent, "Copy
//! NotesVault URL", "Copy absolute path", its bookmarks) is of the folder the vault was in,
//! wherever the link leads afterwards. Each test opens the vault through a link `Chosen`,
//! points the link at another folder that holds a note of the same name, and goes by the
//! window's own ways (the menu entry, the link handler) from another tab, from another
//! vault and in a window started anew: the note that is shown is read, with its text.
use super::*;
use notes_core::app::Loss;

/// `One`, `Two` (each `A.md` and `C.md`, with texts of their own) and `Third` (`T.md`), a
/// link `Chosen` to `One`, and the settings of a last run in the vault known as `Chosen`.
struct World {
    root: Vault,
    one: PathBuf,
    two: PathBuf,
    third: PathBuf,
    link: PathBuf,
    data: PathBuf,
    _data: DataIn,
}

impl World {
    fn new(name: &str) -> World {
        let root = notes_core::test_hooks::temp_dir().join(format!("nv-review-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let [one, two, third, link, data] = ["One", "Two", "Third", "Chosen", ".data"].map(|n| root.join(n));
        for (dir, files) in [(&one, &["A.md", "C.md"][..]), (&two, &["A.md", "C.md"][..]), (&third, &["T.md"][..])] {
            fs::create_dir_all(dir).unwrap();
            for f in files {
                fs::write(dir.join(f), format!("{f} of {}", dir.file_name().unwrap().to_string_lossy())).unwrap();
            }
        }
        std::os::unix::fs::symlink(&one, &link).unwrap();
        let mut s = settings::Settings::default();
        (s.vault, s.vaults) = (Some(link.clone()), vec![link.clone(), third.clone()]);
        settings::Store::at(&data).save(&s).unwrap();
        let _data = DataIn::new(&data);
        World { root: Vault(root), one, two, third, link, data, _data }
    }

    /// The link leads to `to` from now on.
    fn point(&self, to: &Path) {
        fs::remove_file(&self.link).unwrap();
        std::os::unix::fs::symlink(to, &self.link).unwrap();
    }

    /// The window as the program starts it on the settings of the last run.
    fn start(&self) -> App {
        let mut store = settings::Store::at(&self.data);
        let (stored, origin) = store.load();
        assert_eq!(origin, settings::Origin::File);
        let mut app = App::new();
        app.core.store = Some(store);
        app.restore_settings(stored);
        *app.core.vault.watch_mut() = None;
        app
    }
}

/// The folder the window is in, the note it shows, and the text of that note.
fn shown(app: &App) -> (Option<PathBuf>, Option<PathBuf>, Option<String>) {
    let rel = app.current();
    let text = rel.as_ref().and_then(|r| app.core.vault.note(r)).map(|n| n.text.clone());
    (app.core.vault.folder().map(Path::to_path_buf), rel, text)
}

fn note_of(folder: &Path, rel: &str) -> (Option<PathBuf>, Option<PathBuf>, Option<String>) {
    (Some(folder.to_path_buf()), Some(rel.into()), Some(format!("{rel} of {}", folder.file_name().unwrap().to_string_lossy())))
}

/// The other vault `dir` chosen, and its note `rel` opened: the window shows that.
fn go_to(app: &mut App, dir: &Path, folder: &Path, rel: &str) {
    assert!(app.switch_vault(dir.to_path_buf()));
    *app.core.vault.watch_mut() = None;
    app.open(rel.into(), false);
    assert_eq!(shown(app), note_of(folder, rel));
}

/// File ▸ Open Recent, the entry that stands for the recent file `path` (written down as
/// `path`, or under the vault's own path since: one entry either way), as the menu sends it.
fn open_recent(app: &mut App, path: &Path) {
    let file = app.core.recent_file(path);
    let entries: Vec<String> = app.recent_items().into_iter().map(|(id, _)| id).filter(|id| app.core.recent_file(&text_path(&id["recent:".len()..]).unwrap()) == file).collect();
    assert_eq!(entries.len(), 1, "File ▸ Open Recent, the entries for {path:?}: {:?}", app.recent_items());
    let ctx = egui::Context::default();
    let mut acts = vec![];
    app.menu_command(&entries[0], &ctx, &mut acts);
    for act in acts {
        app.apply(act, &ctx);
    }
    *app.core.vault.watch_mut() = None;
}

/// The link `uri`, as the system hands it to the window.
fn follow(app: &mut App, uri: &str) {
    app.handle_uri(uri, &egui::Context::default());
    *app.core.vault.watch_mut() = None;
}

fn absolute(app: &App, rel: &str) -> String {
    app.copy_paths(Path::new(rel)).into_iter().find(|(label, _)| *label == "Copy absolute path").unwrap().1
}

/// While the window is open: the link is pointed at `Two`. The recent file and the link
/// copied before open the note of `One`, from another tab, from another vault, and from
/// `Two` itself, which the user gets by choosing the link in the switcher. The whole path
/// that is copied is the file's in `One`. `Two` is never read as `One`, nor written to.
#[test]
fn a_recent_file_and_a_copied_link_open_the_folder_they_were_made_in() {
    let w = World::new("alias-identity");
    let mut app = w.start();
    assert_eq!((app.core.vault.root.clone(), app.core.vault.folder().map(Path::to_path_buf)), (Some(w.link.clone()), Some(w.one.clone())));
    app.open("C.md".into(), true);
    let (recent, uri) = (app.core.ws.recent[0].clone(), app.uri_for(Path::new("C.md")));
    // (both as they always were: under the path the vault is shown as, and by its name)
    assert_eq!((recent.clone(), uri.as_str()), (w.link.join("C.md"), "notesvault://open?vault=Chosen&file=C&exact=C.md"));
    assert_eq!(absolute(&app, "C.md"), w.one.join("C.md").display().to_string());

    w.point(&w.two);
    assert_eq!(absolute(&app, "C.md"), w.one.join("C.md").display().to_string(), "the file of Two under the link");
    // from another tab of the vault
    for by_link in [false, true] {
        app.open("A.md".into(), false);
        assert_eq!(shown(&app), note_of(&w.one, "A.md"));
        if by_link { follow(&mut app, &uri) } else { open_recent(&mut app, &recent) }
        assert_eq!((app.core.vault.root.clone(), shown(&app)), (Some(w.link.clone()), note_of(&w.one, "C.md")), "by link: {by_link}, {:?}", app.error);
    }
    // from another vault; and from Two, chosen by the link: an explicit choice is the
    // folder the link leads to now
    for (dir, folder, rel) in [(&w.third, &w.third, "T.md"), (&w.link, &w.two, "C.md")] {
        for by_link in [false, true] {
            go_to(&mut app, dir, folder, rel);
            if by_link { follow(&mut app, &uri) } else { open_recent(&mut app, &recent) }
            assert_eq!(shown(&app), note_of(&w.one, "C.md"), "from {folder:?}, by link: {by_link}, {:?}", app.error);
            assert_eq!(absolute(&app, "C.md"), w.one.join("C.md").display().to_string());
        }
    }
    // One under its own path now: listed once in File ▸ Open Recent
    assert_eq!(app.core.vault.root, Some(w.one.clone()));
    assert_eq!(app.recent_items().iter().filter(|(_, name)| name == "C").count(), 2, "C of One, C of Two: {:?}", app.recent_items());
    assert_eq!(app.try_quit(), Loss::default(), "{:?}", app.shown_error());
    for (dir, rel) in [(&w.one, "C.md"), (&w.two, "C.md"), (&w.one, "A.md"), (&w.two, "A.md")] {
        assert_eq!(Some(fs::read_to_string(dir.join(rel)).unwrap()), note_of(dir, rel).2);
    }
    drop(w.root);
}

/// The same in a window started anew, after the link was pointed elsewhere while none was
/// open: it starts in the folder the link leads to now (`Two`, which the settings name by
/// the link), and its recent file and the copied link open the note of `One` all the same,
/// also where `Two` has no note of that name (the entry is in the menu still). A bookmark
/// set under the link is `One`'s there, once, through a rename; `Two` has none of it.
#[test]
fn a_window_started_anew_opens_what_was_written_down_in_the_folder_it_was_of() {
    for (name, same_name) in [("alias-restart-same", true), ("alias-restart-none", false)] {
        let w = World::new(name);
        let mut app = w.start();
        app.open("C.md".into(), true);
        app.apply(Act::ToggleBookmark("C.md".into()), &egui::Context::default());
        let (recent, uri) = (app.core.ws.recent[0].clone(), app.uri_for(Path::new("C.md")));
        assert_eq!(app.core.marks(), [Path::new("C.md")]);
        assert_eq!(app.try_quit(), Loss::default(), "{:?}", app.shown_error());
        drop(app);
        w.point(&w.two);
        if !same_name {
            fs::remove_file(w.two.join("C.md")).unwrap();
        }

        for by_link in [false, true] {
            let why = format!("{name}, by link: {by_link}");
            let mut app = w.start();
            app.open("A.md".into(), false);
            assert_eq!((app.core.vault.root.clone(), shown(&app)), (Some(w.two.clone()), note_of(&w.two, "A.md")), "{why}");
            assert!(app.core.marks().is_empty() && !app.bookmarked(Path::new("C.md")), "{why}: the bookmark of One in Two");
            if by_link { follow(&mut app, &uri) } else { open_recent(&mut app, &recent) }
            assert_eq!(shown(&app), note_of(&w.one, "C.md"), "{why}: {:?}", app.error);
            assert_eq!((app.core.marks(), app.bookmarked(Path::new("C.md"))), (vec![PathBuf::from("C.md")], true), "{why}");
            assert_eq!(absolute(&app, "C.md"), w.one.join("C.md").display().to_string(), "{why}");
            if by_link {
                // renamed: the one bookmark follows; taken away and set again, it is one
                app.rename("C.md".into(), "D".into());
                assert_eq!((app.core.marks(), app.bookmarked(Path::new("C.md"))), (vec![PathBuf::from("D.md")], false), "{why}");
                for marked in [false, true] {
                    app.apply(Act::ToggleBookmark("D.md".into()), &egui::Context::default());
                    let kept: Vec<&PathBuf> = app.core.ws.bookmarks.iter().filter(|(_, r)| r == Path::new("D.md")).map(|(key, _)| key).collect();
                    assert_eq!((app.bookmarked(Path::new("D.md")), kept), (marked, if marked { vec![&w.one] } else { vec![] }), "{why}");
                }
                go_to(&mut app, &w.link, &w.two, "A.md");
                assert!(app.core.marks().is_empty(), "{why}: {:?}", app.core.ws.bookmarks);
            }
            drop(app); // (closed without a save: the next one starts as this one did)
        }
        assert_eq!(fs::read_to_string(w.two.join("A.md")).unwrap(), "A.md of Two");
        assert_eq!((w.two.join("C.md").exists(), w.two.join("D.md").exists()), (same_name, false), "{name}");
        drop(w.root);
    }
}

/// The tabs of the window's vault (their files, in order) and the one that is shown.
fn tabs_of(app: &App) -> (Vec<PathBuf>, usize) {
    (app.core.ws.tabs.iter().filter_map(|t| t.tab.file().cloned()).collect(), app.core.ws.active)
}

/// A folder of its own takes the link's place: `Chosen` is a vault with notes `A.md` and
/// `C.md` of its own, where the vault of `One` was kept under that path before. They are
/// two vaults, and the window keeps what it writes down of each apart: File ▸ Open Recent
/// has the note `C` of both, "Copy NotesVault URL" makes a link for each that the other
/// does not answer to (the folder's says `own=1`; One's is as it always was), and each has
/// its own tabs. By the menu entry and by the link handler, from a third vault, from the
/// folder and from One, in the window that wrote them and in windows started anew on the
/// settings as saved: each opens the note of its own folder, read by its text, and each
/// vault comes back with the tabs it was left with. Choosing `Chosen` in the switcher is
/// the folder that stands there.
#[test]
fn a_folder_in_the_place_of_the_link_and_the_vault_the_link_led_to_are_two_vaults() {
    let w = World::new("alias-replaced");
    let ctx = egui::Context::default();
    let c = Path::new("C.md");
    let mut app = w.start();
    app.open("C.md".into(), true);
    let (old_recent, old_uri) = (app.core.ws.recent[0].clone(), app.uri_for(c));
    assert_eq!((old_recent.clone(), old_uri.as_str()), (w.link.join(c), "notesvault://open?vault=Chosen&file=C&exact=C.md"));
    let tabs_of_one = tabs_of(&app);
    assert_eq!(tabs_of_one, (vec![PathBuf::from("A.md"), PathBuf::from("C.md")], 1));
    assert_eq!(app.try_quit(), Loss::default(), "{:?}", app.shown_error());
    drop(app);

    fs::remove_file(&w.link).unwrap();
    fs::create_dir(&w.link).unwrap();
    for f in ["A.md", "C.md", "P.md"] {
        fs::write(w.link.join(f), format!("{f} of Chosen")).unwrap();
    }
    // the window started anew: in the folder, with none of One's tabs
    let mut app = w.start();
    assert_eq!((app.core.vault.root.clone(), app.core.vault.folder().map(Path::to_path_buf), app.core.vault.foreign()), (Some(w.link.clone()), Some(w.link.clone()), true));
    assert_eq!((tabs_of(&app), shown(&app)), ((vec![PathBuf::from("A.md")], 0), note_of(&w.link, "A.md")));
    app.open("P.md".into(), true);
    app.open("C.md".into(), true);
    app.apply(Act::ToggleReading, &ctx);
    let (new_recent, new_uri) = (app.core.ws.recent[0].clone(), app.uri_for(c));
    assert_eq!((new_recent.clone(), new_uri.as_str()), (notes_core::vaults::own_key(&w.link).join(c), "notesvault://open?vault=Chosen&file=C&exact=C.md&own=1"));
    assert_eq!(absolute(&app, "C.md"), w.link.join(c).display().to_string());
    let tabs_of_folder = tabs_of(&app);
    assert_eq!(tabs_of_folder, (vec![PathBuf::from("A.md"), PathBuf::from("P.md"), PathBuf::from("C.md")], 2));
    assert_eq!(app.recent_items().iter().filter(|(_, name)| name == "C").count(), 2, "C of One, C of the folder: {:?}", app.recent_items());

    let of_folder = note_of(&w.link, "C.md");
    let of_one = note_of(&w.one, "C.md");
    let go = |app: &mut App, old: bool, by_link: bool, why: &str| {
        match (old, by_link) {
            (true, true) => follow(app, &old_uri),
            (true, false) => open_recent(app, &old_recent),
            (false, true) => follow(app, &new_uri),
            (false, false) => open_recent(app, &new_recent),
        }
        assert_eq!(shown(app), if old { of_one.clone() } else { of_folder.clone() }, "{why}, of One: {old}, by link: {by_link}: {:?}", app.error);
        let whole = if old { w.one.join(c) } else { w.link.join(c) };
        assert_eq!((absolute(app, "C.md"), app.core.vault.foreign()), (whole.display().to_string(), !old), "{why}");
        // (the link each makes is the one it made: One's by its own name where it is open under its own path)
        let uri = app.uri_for(c);
        assert!(if old { uri == old_uri || uri == "notesvault://open?vault=One&file=C&exact=C.md" } else { uri == new_uri }, "{why}: {uri}");
    };
    // in the window that wrote them, from the folder itself: its own stay, One's lead to
    // One with its two tabs, and back again
    for by_link in [false, true] {
        app.open("A.md".into(), false);
        go(&mut app, false, by_link, "from another tab of the folder");
        assert_eq!(tabs_of(&app), tabs_of_folder);
        go(&mut app, true, by_link, "from the folder");
        assert_eq!((app.core.vault.root.clone(), tabs_of(&app)), (Some(w.one.clone()), tabs_of_one.clone()), "the tabs of One, by link: {by_link}");
        go(&mut app, false, by_link, "from One");
        assert_eq!(tabs_of(&app), tabs_of_folder, "the tabs of the folder, by link: {by_link}");
        go_to(&mut app, &w.third, &w.third, "T.md");
        go(&mut app, false, by_link, "from Third");
        go_to(&mut app, &w.third, &w.third, "T.md");
        go(&mut app, true, by_link, "from Third");
        go(&mut app, false, by_link, "from One again");
    }
    assert_eq!(tabs_of(&app), tabs_of_folder);
    assert_eq!(app.try_quit(), Loss::default(), "{:?}", app.shown_error());
    drop(app);

    // the settings as saved hold the tabs of both, each under its own path
    let (held, _) = settings::Store::at(&w.data).load();
    let own = notes_core::vaults::own_key(&w.link);
    assert!(held.sessions.contains_key(&own) && held.sessions.contains_key(&w.one), "{:?}", held.sessions);
    assert_ne!(held.sessions.get(&own), held.sessions.get(&w.one));
    assert!(held.recent.contains(&new_recent), "{:?}", held.recent);

    // windows started anew, on the settings read from the file: the folder comes back with
    // its tabs, and from it, from a third vault and from One each note is its own folder's
    for (from, folder) in [(&w.link, &w.link), (&w.third, &w.third), (&w.one, &w.one)] {
        for by_link in [false, true] {
            for old_first in [false, true] {
                let why = format!("anew, from {from:?}, One first: {old_first}");
                let mut app = w.start();
                assert_eq!((app.core.vault.foreign(), tabs_of(&app), shown(&app)), (true, tabs_of_folder.clone(), of_folder.clone()), "{why}");
                if from != &w.link {
                    assert!(app.switch_vault(from.clone()));
                    *app.core.vault.watch_mut() = None;
                }
                assert_eq!(app.core.vault.folder(), Some(folder.as_path()), "{why}");
                if from == &w.one {
                    assert_eq!(tabs_of(&app), tabs_of_one, "{why}: the tabs of One");
                }
                for old in [old_first, !old_first, old_first] {
                    go(&mut app, old, by_link, &why);
                    assert_eq!(tabs_of(&app), if old { tabs_of_one.clone() } else { tabs_of_folder.clone() }, "{why}, of One: {old}");
                }
                drop(app); // (closed without a save: the next one starts as this one did)
            }
        }
    }
    // chosen in the switcher, the path is the folder that stands there; One by its own path
    let mut app = w.start();
    go_to(&mut app, &w.third, &w.third, "T.md");
    assert!(app.switch_vault(w.link.clone()));
    *app.core.vault.watch_mut() = None;
    assert_eq!((tabs_of(&app), shown(&app)), (tabs_of_folder.clone(), of_folder.clone()));
    assert!(app.switch_vault(w.one.clone()));
    *app.core.vault.watch_mut() = None;
    assert_eq!((tabs_of(&app), shown(&app)), (tabs_of_one.clone(), of_one.clone()));
    assert_eq!(app.try_quit(), Loss::default(), "{:?}", app.shown_error());
    drop(app);
    let mut app = w.start();
    assert_eq!((app.core.vault.root.clone(), tabs_of(&app), shown(&app)), (Some(w.one.clone()), tabs_of_one.clone(), of_one.clone()));
    go(&mut app, false, false, "after a quit in One");
    assert_eq!(tabs_of(&app), tabs_of_folder);
    for (dir, name) in [(&w.one, "One"), (&w.link, "Chosen")] {
        for f in ["A.md", "C.md"] {
            assert_eq!(fs::read_to_string(dir.join(f)).unwrap(), format!("{f} of {name}"));
        }
    }
    drop(w.root);
}
