//! The trash by commands alone: what is in it (`Core::trash`), putting an item back where it
//! came from (recorded in the app's folder for the vault, never in the vault), and removing
//! one or all for good. Nothing else of the vault changes, and no path leads out of `.trash`.
use super::*;
use crate::vault::Trashed;

/// A vault `name` in `dir` with these files, open in a core with no watcher.
fn opened(dir: &Dir, name: &str, files: &[(&str, &str)]) -> (Core, PathBuf) {
    let v = dir.0.join(name);
    fs::create_dir_all(&v).unwrap();
    for (rel, text) in files {
        fs::create_dir_all(v.join(rel).parent().unwrap()).unwrap();
        fs::write(v.join(rel), text).unwrap();
    }
    let mut core = Core::default();
    core.open_vault(v.clone(), &mut ());
    *core.vault.watch_mut() = None;
    (core, v)
}

/// What the trash shows, as name, folder, files, origin.
fn listed(core: &mut Core) -> Vec<(String, bool, usize, Option<String>)> {
    core.run(Command::ListTrash, &mut ());
    core.trash
        .iter()
        .map(|t: &Trashed| {
            (
                t.name.clone(),
                t.dir,
                t.files.len(),
                t.origin.as_deref().map(rel_str),
            )
        })
        .collect()
}

fn item(
    name: &str,
    dir: bool,
    files: usize,
    origin: Option<&str>,
) -> (String, bool, usize, Option<String>) {
    (name.into(), dir, files, origin.map(String::from))
}

fn errors(fx: &[Effect]) -> Vec<String> {
    fx.iter()
        .filter_map(|e| match e {
            Effect::Error { msg, .. } => Some(msg.clone()),
            _ => None,
        })
        .collect()
}

use crate::paths::rel_str;

/// No `.trash` yet, an empty one, files and a folder in it; the scan of the vault never
/// lists what is in it.
#[test]
fn the_trash_lists_files_and_folders() {
    let dir = Dir::new("trash-list");
    let (mut core, v) = opened(
        &dir,
        "V",
        &[
            ("Keep.md", "k"),
            ("Sub/A.md", "a"),
            ("Proj/x.md", "x"),
            ("Proj/In/y.png", "y"),
        ],
    );
    assert!(listed(&mut core).is_empty());
    fs::create_dir(v.join(".trash")).unwrap();
    assert!(listed(&mut core).is_empty());
    core.run(Command::Trash("Sub/A.md".into()), &mut ());
    core.run(Command::Trash("Proj".into()), &mut ());
    fs::write(v.join(".trash/Other.md"), "from Obsidian").unwrap();
    fs::write(v.join(".trash/.DS_Store"), "").unwrap();
    assert_eq!(
        listed(&mut core),
        [
            item("A.md", false, 0, Some("Sub/A.md")),
            item("Other.md", false, 0, None),
            item("Proj", true, 2, Some("Proj")),
        ]
    );
    let proj = core.trash.iter().find(|t| t.name == "Proj").unwrap();
    assert_eq!(proj.files, [PathBuf::from("In/y.png"), "x.md".into()]);
    assert_eq!(proj.size, 2);
    // (the vault's lists know nothing of it)
    assert!(
        core.vault
            .notes()
            .iter()
            .all(|n| !rel_str(&n.rel).contains("trash"))
    );
    assert!(core.vault.files.is_empty() && core.vault.folders == [PathBuf::from("Sub")]);
    // and no record lies in the vault
    let names: Vec<_> = fs::read_dir(v.join(".trash"))
        .unwrap()
        .flatten()
        .map(|e| e.file_name())
        .collect();
    assert_eq!(names.len(), 4, "{names:?}");
}

/// A restore puts a note back where it was, also where its folder is gone by now, and under
/// a free name where its own is taken; one with no record goes to the top folder. Each is
/// in the vault's lists again, and the user is told where it went.
#[test]
fn restore_puts_items_back_where_they_came_from() {
    let dir = Dir::new("trash-restore");
    let (mut core, v) = opened(
        &dir,
        "V",
        &[
            ("Sub/A.md", "a"),
            ("Gone/B.md", "b"),
            ("C.md", "c"),
            ("Keep.md", "k"),
        ],
    );
    for rel in ["Sub/A.md", "Gone/B.md", "C.md"] {
        core.run(Command::Trash(rel.into()), &mut ());
    }
    fs::remove_dir(v.join("Gone")).unwrap();
    fs::write(v.join("C.md"), "a new C").unwrap();
    fs::write(v.join(".trash/Loose.md"), "loose").unwrap();
    core.run(Command::Reload, &mut ());

    // to its folder
    let fx = core.run(Command::RestoreTrashed("A.md".into()), &mut ());
    assert!(errors(&fx).is_empty(), "{fx:?}");
    assert_eq!(read(&v, "Sub/A.md"), "a");
    assert!(core.vault.note(Path::new("Sub/A.md")).is_some());
    assert_eq!(
        core.trash_said.as_deref(),
        Some("“A.md” is back as “Sub/A.md”.")
    );
    // its folder made again
    core.run(Command::RestoreTrashed("B.md".into()), &mut ());
    assert_eq!(read(&v, "Gone/B.md"), "b");
    // its name taken: the next free one, nothing replaced
    core.run(Command::RestoreTrashed("C.md".into()), &mut ());
    assert_eq!(
        (read(&v, "C.md"), read(&v, "C 1.md")),
        ("a new C".into(), "c".into())
    );
    assert_eq!(
        core.trash_said.as_deref(),
        Some("“C.md” is back as “C 1.md”.")
    );
    // no record: the top folder
    core.run(Command::RestoreTrashed("Loose.md".into()), &mut ());
    assert_eq!(read(&v, "Loose.md"), "loose");
    assert!(core.vault.note(Path::new("Loose.md")).is_some());
    assert!(listed(&mut core).is_empty());
    assert_eq!(read(&v, "Keep.md"), "k");
}

/// A name the trash gave (`1 A.md`, where `A.md` was taken there) is the item's own again
/// on its way back; a folder comes back whole.
#[test]
fn restore_gives_back_the_name_and_whole_folders() {
    let dir = Dir::new("trash-names");
    let (mut core, v) = opened(
        &dir,
        "V",
        &[
            ("A.md", "first"),
            ("Deep/A.md", "second"),
            ("Proj/x.md", "x"),
            ("Proj/In/y.md", "y"),
        ],
    );
    core.run(Command::Trash("A.md".into()), &mut ());
    core.run(Command::Trash("Deep/A.md".into()), &mut ());
    core.run(Command::Trash("Proj".into()), &mut ());
    assert_eq!(
        listed(&mut core),
        [
            item("1 A.md", false, 0, Some("Deep/A.md")),
            item("A.md", false, 0, Some("A.md")),
            item("Proj", true, 2, Some("Proj")),
        ]
    );
    core.run(Command::RestoreTrashed("1 A.md".into()), &mut ());
    assert_eq!(read(&v, "Deep/A.md"), "second");
    core.run(Command::RestoreTrashed("Proj".into()), &mut ());
    assert_eq!(
        (read(&v, "Proj/x.md"), read(&v, "Proj/In/y.md")),
        ("x".into(), "y".into())
    );
    assert!(core.vault.note(Path::new("Proj/In/y.md")).is_some());
    assert_eq!(listed(&mut core), [item("A.md", false, 0, Some("A.md"))]);
}

/// Delete for good takes one item and nothing else; empty takes all of them, and the vault
/// stays as it is. Both are in the palette's list.
#[test]
fn delete_and_empty_remove_for_good() {
    let dir = Dir::new("trash-delete");
    let (mut core, v) = opened(
        &dir,
        "V",
        &[
            ("A.md", "a"),
            ("B.md", "b"),
            ("Proj/x.md", "x"),
            ("Keep.md", "k"),
        ],
    );
    for rel in ["A.md", "B.md", "Proj"] {
        core.run(Command::Trash(rel.into()), &mut ());
    }
    let fx = core.run(Command::DeleteTrashed("A.md".into()), &mut ());
    assert!(errors(&fx).is_empty(), "{fx:?}");
    assert!(!v.join(".trash/A.md").exists() && v.join(".trash/B.md").exists());
    assert_eq!(
        core.trash
            .iter()
            .map(|t| t.name.as_str())
            .collect::<Vec<_>>(),
        ["B.md", "Proj"]
    );
    // the palette's commands: open the trash (it is read), and empty it
    let palette = catalogue();
    let run = |name: &str| {
        palette
            .iter()
            .find(|e| e.name == name)
            .unwrap()
            .command
            .clone()
    };
    core.trash.clear();
    core.run(run("Open trash"), &mut ());
    assert_eq!((core.ws.tab(), core.trash.len()), (Tab::Trash, 2));
    core.run(run("Empty trash"), &mut ());
    assert!(core.trash.is_empty());
    assert_eq!(fs::read_dir(v.join(".trash")).unwrap().count(), 0);
    assert_eq!(read(&v, "Keep.md"), "k");
    assert_eq!(core.vault.notes().len(), 1);
    // (the trash tab is no file and not kept with the tabs)
    assert_eq!(core.ws.current(), None);
    assert!(!core.ws.session().contains("trash"));
}

/// Where an item came from outlasts the app: a core that opens the vault again knows it.
/// A record of an item that is gone from the trash is dropped.
#[test]
fn the_record_survives_reopening_and_drops_what_is_gone() {
    let dir = Dir::new("trash-reopen");
    let (mut core, v) = opened(&dir, "V", &[("Sub/A.md", "a"), ("Sub/B.md", "b")]);
    core.run(Command::Trash("Sub/A.md".into()), &mut ());
    core.run(Command::Trash("Sub/B.md".into()), &mut ());
    drop(core);
    let mut again = Core::default();
    again.open_vault(v.clone(), &mut ());
    fs::remove_file(v.join(".trash/B.md")).unwrap();
    assert_eq!(
        listed(&mut again),
        [item("A.md", false, 0, Some("Sub/A.md"))]
    );
    // B's record is gone with it: a B trashed from the top later is not sent to Sub
    fs::write(v.join(".trash/B.md"), "elsewhere").unwrap();
    assert_eq!(listed(&mut again)[1], item("B.md", false, 0, None));
    let record =
        fs::read_to_string(again.vault.recovery_dir().unwrap().join("trash.json")).unwrap();
    assert!(
        record.contains("Sub/A.md") && !record.contains("Sub/B.md"),
        "{record}"
    );
}

/// What fails is said, and changes nothing: a name that is not in the trash, one that
/// leads out of it, an item that cannot be removed.
#[test]
fn failures_are_told_and_change_nothing() {
    let dir = Dir::new("trash-fail");
    let (mut core, v) = opened(&dir, "V", &[("A.md", "a"), ("Keep.md", "k")]);
    core.run(Command::Trash("A.md".into()), &mut ());
    for name in ["Nope.md", "../Keep.md", "", ".", ".."] {
        for cmd in [
            Command::RestoreTrashed(name.into()),
            Command::DeleteTrashed(name.into()),
        ] {
            let fx = core.run(cmd.clone(), &mut ());
            assert_eq!(errors(&fx).len(), 1, "{cmd:?}: {fx:?}");
        }
    }
    assert_eq!(read(&v, "Keep.md"), "k");
    assert!(v.join(".trash/A.md").exists());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let bin = v.join(".trash");
        fs::set_permissions(&bin, fs::Permissions::from_mode(0o555)).unwrap();
        let one = core.run(Command::DeleteTrashed("A.md".into()), &mut ());
        let all = core.run(Command::EmptyTrash, &mut ());
        let back = core.run(Command::RestoreTrashed("A.md".into()), &mut ());
        fs::set_permissions(&bin, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(
            errors(&one)[0].contains("“A.md” could not be deleted."),
            "{one:?}"
        );
        assert!(
            errors(&all)[0].contains("“A.md” could not be deleted."),
            "{all:?}"
        );
        assert!(
            errors(&back)[0].contains("“A.md” could not be restored."),
            "{back:?}"
        );
        assert!(v.join(".trash/A.md").exists() && !v.join("A.md").exists());
        assert_eq!(core.trash.len(), 1);
    }
}

/// A link in the trash that leads out of it is an item of its own: removing it removes the
/// link, never what it leads to; restoring it puts the link back into the vault and moves
/// nothing it leads to. A trash folder that is itself a link is not listed or touched.
#[cfg(unix)]
#[test]
fn links_in_the_trash_are_never_followed() {
    use std::os::unix::fs::symlink;
    let dir = Dir::new("trash-links");
    let (mut core, v) = opened(&dir, "V", &[("Keep.md", "k")]);
    let out = dir.0.join("Outside");
    fs::create_dir_all(&out).unwrap();
    fs::write(out.join("secret.md"), "s").unwrap();
    fs::create_dir(v.join(".trash")).unwrap();
    symlink(&out, v.join(".trash/Dir")).unwrap();
    symlink(out.join("secret.md"), v.join(".trash/File.md")).unwrap();
    assert_eq!(
        listed(&mut core),
        [item("Dir", false, 0, None), item("File.md", false, 0, None)]
    );
    core.run(Command::DeleteTrashed("Dir".into()), &mut ());
    assert!(fs::symlink_metadata(v.join(".trash/Dir")).is_err());
    assert_eq!(read(&out, "secret.md"), "s");
    core.run(Command::RestoreTrashed("File.md".into()), &mut ());
    assert!(
        fs::symlink_metadata(v.join("File.md"))
            .unwrap()
            .file_type()
            .is_symlink()
    );
    assert_eq!(read(&out, "secret.md"), "s");
    core.run(Command::EmptyTrash, &mut ());
    assert_eq!(read(&out, "secret.md"), "s");

    // the trash folder a link to elsewhere: nothing there is listed, restored or removed
    fs::remove_dir(v.join(".trash")).unwrap();
    symlink(&out, v.join(".trash")).unwrap();
    assert!(listed(&mut core).is_empty());
    let fx = core.run(Command::DeleteTrashed("secret.md".into()), &mut ());
    assert_eq!(errors(&fx).len(), 1);
    core.run(Command::EmptyTrash, &mut ());
    assert_eq!(read(&out, "secret.md"), "s");
}

/// A link written in a note of the trash leads only to a file of the vault that is there:
/// never to one it would make, a section of its own note, or into the trash.
#[test]
fn a_link_from_the_trash_makes_nothing() {
    let dir = Dir::new("trash-link");
    let (mut core, _v) = opened(&dir, "V", &[("Keep.md", "# Top"), ("A.md", "a")]);
    core.run(Command::Trash("A.md".into()), &mut ());
    let to = |t: &str| core.vault.trash_link(t);
    assert_eq!(to("Keep"), Some(PathBuf::from("Keep.md")));
    assert_eq!(to("Keep#Top"), Some(PathBuf::from("Keep.md")));
    for t in ["Missing", "#Top", " #Top", ".trash/New", ".trash/A", "A"] {
        assert_eq!(to(t), None, "{t}");
    }
}

/// What goes to the trash by any way (a delete, a merge) leaves the list to be read again
/// (`trash_stale`): at once where the trash is the tab shown, else where a view of it is
/// drawn (`fresh_trash`).
#[test]
fn what_goes_to_the_trash_is_listed_where_it_is_shown() {
    let dir = Dir::new("trash-stale");
    let (mut core, _v) = opened(&dir, "V", &[("A.md", "a"), ("M.md", "m"), ("T.md", "t")]);
    core.run(
        Command::Show {
            tab: Tab::Trash,
            new_tab: true,
        },
        &mut (),
    );
    core.run(
        Command::Open {
            rel: "A.md".into(),
            new_tab: true,
        },
        &mut (),
    );
    core.run(Command::Trash("A.md".into()), &mut ());
    assert!(core.trash_stale && core.trash.is_empty());
    core.fresh_trash();
    assert!(!core.trash_stale && core.trash.len() == 1);
    core.run(
        Command::Open {
            rel: "M.md".into(),
            new_tab: false,
        },
        &mut (),
    );
    core.run(Command::MergeInto("T.md".into()), &mut ());
    assert!(core.trash_stale && core.trash.len() == 1);
    let at = core
        .ws
        .tabs
        .iter()
        .position(|t| t.tab == Tab::Trash)
        .unwrap();
    core.run(Command::SelectTab(at), &mut ());
    assert_eq!(core.ws.tab(), Tab::Trash);
    assert!(!core.trash_stale && core.trash.len() == 2);
}

/// Emptying the trash writes the record of where items came from once, not once an item.
#[test]
fn emptying_writes_the_record_once() {
    let dir = Dir::new("trash-empty-once");
    let files: Vec<(String, &str)> = (0..5).map(|i| (format!("N{i}.md"), "n")).collect();
    let files: Vec<(&str, &str)> = files.iter().map(|(f, t)| (f.as_str(), *t)).collect();
    let (mut core, v) = opened(&dir, "V", &files);
    for (rel, _) in &files {
        core.run(Command::Trash(rel.into()), &mut ());
    }
    let before = crate::test_hooks::FILE_WRITES.get();
    core.run(Command::EmptyTrash, &mut ());
    assert_eq!(crate::test_hooks::FILE_WRITES.get() - before, 1);
    assert!(core.trash.is_empty());
    assert_eq!(fs::read_dir(v.join(".trash")).unwrap().count(), 0);
    let record = fs::read_to_string(core.vault.recovery_dir().unwrap().join("trash.json")).unwrap();
    assert_eq!(record.trim(), "{}");
}
