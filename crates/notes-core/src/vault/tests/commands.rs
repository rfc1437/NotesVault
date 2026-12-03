//! The commands on the files of a vault, with no frontend: new notes and folders, renames and
//! moves with their links, the trash, merges, a selection moved into a note of its own, daily
//! and unique notes and templates, snapshots, recovery, attachments.
use super::*;
use crate::clock::TEST_NOW;
use crate::stage::Stage;
use crate::test_hooks::SNAP_SECOND;

fn disk(dir: &Dir, rel: &str) -> String {
    fs::read_to_string(dir.0.join(rel)).unwrap()
}

/// The vault in `dir`, opened, its snapshots in a folder of this test.
fn opened(dir: &Dir) -> Vault {
    let v = dir.open();
    let _ = fs::remove_dir_all(v.recovery_dir().unwrap());
    v
}

/// Its snapshots go with the test.
fn forget_snapshots(v: &Vault) {
    let _ = fs::remove_dir_all(v.recovery_dir().unwrap());
}

/// The time the commands take as "now".
fn at(time: &str) {
    TEST_NOW.with(|n| *n.borrow_mut() = Some(time.parse().unwrap()));
}

fn errors(fx: &[Effect]) -> Vec<&str> {
    fx.iter().filter_map(|e| if let Effect::Error { msg, .. } = e { Some(msg.as_str()) } else { None }).collect()
}

#[test]
fn new_notes_and_folders_take_a_free_name_and_are_shown() {
    let dir = Dir::new("c-create", &[("Untitled.md", "taken"), ("Sub/x.md", "")]);
    let mut v = opened(&dir);
    let fx = v.new_note(Path::new(""), &mut ());
    assert_eq!(fx.last(), Some(&Effect::Created("Untitled 1.md".into())));
    assert!(fx.contains(&Effect::Rescanned) && errors(&fx).is_empty());
    assert_eq!((disk(&dir, "Untitled.md"), disk(&dir, "Untitled 1.md")), ("taken".into(), String::new()));
    assert!(v.note(Path::new("Untitled 1.md")).is_some(), "it is listed at once");
    // in a folder, and a canvas and a base hold what an empty one does
    assert_eq!(v.new_note(Path::new("Sub"), &mut ()).last(), Some(&Effect::Created("Sub/Untitled.md".into())));
    assert_eq!(v.new_canvas(&mut ()).last(), Some(&Effect::Created("Untitled.canvas".into())));
    assert_eq!(disk(&dir, "Untitled.canvas"), "{\"nodes\":[],\"edges\":[]}");
    assert_eq!(v.new_base(Path::new("Sub"), &mut ()).last(), Some(&Effect::Created("Sub/Untitled.base".into())));
    assert_eq!(disk(&dir, "Sub/Untitled.base"), crate::bases::NEW_BASE);
    // folders, also where a file has the name
    fs::write(dir.0.join("Untitled folder"), "a file").unwrap();
    let (made, _) = v.new_folder(Path::new(""), &mut ());
    assert_eq!(made.as_deref(), Some(Path::new("Untitled folder 1")));
    assert!(dir.0.join("Untitled folder 1").is_dir() && v.folders.contains(&PathBuf::from("Untitled folder 1")));
    // a path that leaves the vault, or a file that is there, is never written
    for rel in ["../out.md", "Untitled.md"] {
        let fx = v.create(Path::new(rel), "x", &mut ());
        assert_eq!(errors(&fx).len(), 1, "{rel}");
        assert!(!fx.iter().any(|e| matches!(e, Effect::Created(_))), "{rel}");
    }
    assert_eq!(disk(&dir, "Untitled.md"), "taken");
    assert!(!dir.0.parent().unwrap().join("out.md").exists());
    // a link to a note that is not there makes it; one that is there shows it
    assert_eq!(v.open_link("Fresh", &mut ()).last(), Some(&Effect::Created("Fresh.md".into())));
    assert_eq!(v.open_link("fresh", &mut ()), [Effect::Open { rel: "Fresh.md".into(), new_tab: false }]);
    forget_snapshots(&v);
}

#[test]
fn a_rename_takes_links_embeds_aliases_and_folder_paths_along() {
    let dir = Dir::new(
        "c-rename",
        &[
            ("Plan.md", "---\naliases: [Roadmap]\n---\nplan"),
            ("Projects/Deep.md", "deep"),
            ("pic.png", "png"),
            ("A.md", "[[Plan]] [[Plan#Goals|the plan]] [[Roadmap]] ![[pic.png]] [[Projects/Deep]] ![[Projects/Deep#x]]"),
        ],
    );
    let mut v = opened(&dir);
    let fx = v.rename(Path::new("Plan.md"), "Strategy", &mut ());
    assert!(errors(&fx).is_empty(), "{fx:?}");
    assert!(fx.contains(&Effect::Moved { from: "Plan.md".into(), to: "Strategy.md".into() }));
    assert!(dir.0.join("Strategy.md").is_file() && !dir.0.join("Plan.md").exists());
    // a link by an alias stays as written: the alias went along
    assert_eq!(disk(&dir, "A.md"), "[[Strategy]] [[Strategy#Goals|the plan]] [[Roadmap]] ![[pic.png]] [[Projects/Deep]] ![[Projects/Deep#x]]");
    v.rename(Path::new("pic.png"), "photo", &mut ());
    assert!(dir.0.join("photo.png").is_file());
    // a folder: the links that name its path follow
    let fx = v.rename(Path::new("Projects"), "Archive", &mut ());
    assert!(fx.contains(&Effect::Moved { from: "Projects".into(), to: "Archive".into() }));
    assert_eq!(disk(&dir, "A.md"), "[[Strategy]] [[Strategy#Goals|the plan]] [[Roadmap]] ![[photo.png]] [[Archive/Deep]] ![[Archive/Deep#x]]");
    assert_eq!(v.resolve("Roadmap"), Some("Strategy.md".into()));
    assert_eq!(v.resolve("Archive/Deep"), Some("Archive/Deep.md".into()));
    // a blank name, or the same one, changes nothing
    assert!(v.rename(Path::new("Strategy.md"), " ", &mut ()).is_empty());
    assert!(v.rename(Path::new("Strategy.md"), "Strategy", &mut ()).is_empty());
    forget_snapshots(&v);
}

#[test]
fn a_move_into_a_folder_keeps_what_waits_and_is_refused_over_a_pending_edit() {
    let dir = Dir::new("c-move", &[("N.md", "n"), ("B.md", "see [[N]]"), ("Box/keep.md", "")]);
    let mut v = opened(&dir);
    let fx = v.move_path(Path::new("N.md"), Path::new("Box"), &mut ());
    assert!(errors(&fx).is_empty(), "{fx:?}");
    assert!(dir.0.join("Box/N.md").is_file());
    assert_eq!(disk(&dir, "B.md"), "see [[N]]", "the bare name still means it");
    assert_eq!(v.resolve("N"), Some("Box/N.md".into()));
    // an edit that cannot be saved holds the note where it is
    v.set_text(Path::new("Box/N.md"), "typed".into());
    v.conflicts_mut().push("Box/N.md".into());
    let fx = v.move_path(Path::new("Box/N.md"), Path::new(""), &mut ());
    assert_eq!(errors(&fx).len(), 1);
    assert!(dir.0.join("Box/N.md").is_file() && !dir.0.join("N.md").exists());
    // a folder is not moved into itself
    assert!(v.move_path(Path::new("Box"), Path::new("Box"), &mut ()).is_empty());
    forget_snapshots(&v);
}

#[test]
fn trash_takes_a_free_name_there_and_waits_for_a_pending_edit() {
    let dir = Dir::new("c-trash", &[("N.md", "new"), (".trash/N.md", "older"), ("M.md", "m")]);
    let mut v = opened(&dir);
    let fx = v.trash(Path::new("N.md"), &mut ());
    assert!(fx.contains(&Effect::Trashed("N.md".into())) && fx.contains(&Effect::Rescanned), "{fx:?}");
    assert!(!dir.0.join("N.md").exists() && v.note(Path::new("N.md")).is_none());
    assert_eq!(disk(&dir, ".trash/N.md"), "older", "what was in the trash stays");
    let binned: Vec<String> = fs::read_dir(dir.0.join(".trash")).unwrap().map(|e| fs::read_to_string(e.unwrap().path()).unwrap()).collect();
    assert!(binned.contains(&"new".to_string()) && binned.len() == 2, "{binned:?}");
    // an edit that waits is not in the file: the file stays
    v.set_text(Path::new("M.md"), "typed".into());
    v.conflicts_mut().push("M.md".into());
    let (at, fx) = v.to_trash(Path::new("M.md"), None, &mut ());
    assert!(at.is_none() && errors(&fx).len() == 1);
    assert_eq!(disk(&dir, "M.md"), "m");
    forget_snapshots(&v);
}

#[test]
fn a_merge_keeps_the_source_when_the_target_fails() {
    let dir = Dir::new("c-merge-fail", &[("A.md", "a"), ("B.md", "b"), ("L.md", "[[A]]")]);
    let mut v = opened(&dir);
    // B cannot be written: a folder took its place
    fs::remove_file(dir.0.join("B.md")).unwrap();
    fs::create_dir(dir.0.join("B.md")).unwrap();
    let fx = v.merge_into(Path::new("A.md"), Path::new("B.md"), &mut ());
    assert_eq!(errors(&fx).len(), 1, "{fx:?}");
    assert!(!fx.iter().any(|e| matches!(e, Effect::Open { .. })));
    assert_eq!((disk(&dir, "A.md"), disk(&dir, "L.md")), ("a".into(), "[[A]]".into()));
    assert!(fs::read_dir(dir.0.join(".trash")).map_or(true, |mut r| r.next().is_none()), "nothing stays in the trash");
    forget_snapshots(&v);
}

#[test]
fn a_merge_appends_the_source_points_its_links_at_the_target_and_trashes_it() {
    let dir = Dir::new("c-merge", &[("A.md", "---\ntags: x\n---\nfrom a"), ("B.md", "b"), ("L.md", "[[A]] and [[B]]")]);
    let mut v = opened(&dir);
    let fx = v.merge_into(Path::new("A.md"), Path::new("B.md"), &mut ());
    assert!(errors(&fx).is_empty(), "{fx:?}");
    assert_eq!(fx.last(), Some(&Effect::Open { rel: "B.md".into(), new_tab: false }));
    assert_eq!(disk(&dir, "B.md"), "b\n\nfrom a");
    assert_eq!(disk(&dir, "L.md"), "[[B]] and [[B]]");
    assert!(!dir.0.join("A.md").exists() && dir.0.join(".trash/A.md").is_file());
    // nothing of the stage is left
    let mut left: Vec<String> = fs::read_dir(&dir.0).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    left.sort();
    assert_eq!(left, [".trash", "B.md", "L.md"]);
    assert!(v.dirty().is_empty());
    forget_snapshots(&v);
}

#[test]
fn a_selection_becomes_a_note_of_its_own_and_a_link_in_its_place() {
    let dir = Dir::new("c-extract", &[("Sub/N.md", "intro\n## .Ideas: more\nbody\nend"), ("Sub/Ideas more.md", "taken")]);
    let mut v = opened(&dir);
    let text = v.note(Path::new("Sub/N.md")).unwrap().text.clone();
    let (a, b) = (text.find("##").unwrap(), text.find("end").unwrap());
    let (link, fx) = v.extract(Path::new("Sub/N.md"), (a, b), &mut ());
    assert!(errors(&fx).is_empty(), "{fx:?}");
    assert_eq!(disk(&dir, "Sub/Ideas more 1.md"), "## .Ideas: more\nbody\n");
    let now = disk(&dir, "Sub/N.md");
    assert_eq!(now, "intro\n[[Ideas more 1]]end");
    assert_eq!(&now[link.unwrap()], "[[Ideas more 1]]");
    // a range that is no selection of the text changes nothing
    assert!(v.extract(Path::new("Sub/N.md"), (3, 3), &mut ()).0.is_none());
    assert!(v.extract(Path::new("Sub/N.md"), (0, 999), &mut ()).0.is_none());
    forget_snapshots(&v);
}

#[test]
fn daily_and_unique_notes_and_templates_take_the_time() {
    let dir = Dir::new("c-daily", &[("Templates/Day.md", "# {{title}}\n{{date}} {{time}}"), ("Inbox/x.md", "")]);
    let mut v = opened(&dir);
    at("2026-03-04T05:06:07[UTC]");
    assert_eq!(v.daily_note(&mut ()).last(), Some(&Effect::Created("2026-03-04.md".into())));
    // there by now: shown, in a tab of its own
    assert_eq!(v.daily_note(&mut ()), [Effect::Open { rel: "2026-03-04.md".into(), new_tab: true }]);
    v.config.unique_folder = "Inbox".into();
    assert_eq!(v.unique_note(&mut ()).last(), Some(&Effect::Created("Inbox/202603040506.md".into())));
    assert_eq!(v.unique_note(&mut ()).last(), Some(&Effect::Created("Inbox/202603040506 1.md".into())));
    // the templates are the notes of the folder the settings name
    assert_eq!(v.templates().iter().map(|n| n.rel.clone()).collect::<Vec<_>>(), [PathBuf::from("Templates/Day.md")]);
    let day = Path::new("2026-03-04.md");
    v.set_text(day, "first\nlast".into());
    let fx = v.insert_template(day, Path::new("Templates/Day.md"), Some(1), &mut ());
    assert_eq!(fx.first(), Some(&Effect::StopEditing));
    assert_eq!(disk(&dir, "2026-03-04.md"), "first\n# 2026-03-04\n2026-03-04 05:06\nlast");
    // a task is ticked and cleared where its box is
    v.set_text(day, "- [ ] a [ ] b".into());
    v.toggle_task(day, 0, &mut ());
    assert_eq!(disk(&dir, "2026-03-04.md"), "- [x] a [ ] b");
    assert!(v.toggle_task(day, 3, &mut ()).is_empty());
    TEST_NOW.with(|n| *n.borrow_mut() = None);
    forget_snapshots(&v);
}

#[test]
fn a_saved_note_is_snapshotted_listed_and_restored() {
    let dir = Dir::new("c-snap", &[("N.md", "one")]);
    let mut v = opened(&dir);
    let n = Path::new("N.md");
    SNAP_SECOND.set(Some(1_000_000));
    v.set_text(n, "two".into());
    let _ = v.flush(&mut ());
    let made = v.snaps_made();
    assert!(made > 0);
    // the next save is too soon for another one
    SNAP_SECOND.set(Some(1_000_010));
    v.set_text(n, "three".into());
    let _ = v.flush(&mut ());
    assert_eq!(v.snaps_made(), made);
    SNAP_SECOND.set(Some(1_000_000 + 60 * 5 + 1));
    v.set_text(n, "four".into());
    let _ = v.flush(&mut ());
    let snaps = v.snapshots(n);
    assert_eq!(snaps.iter().map(|s| fs::read_to_string(&s.path).unwrap()).collect::<Vec<_>>(), ["four", "two"]);
    let files = v.snapshot_files();
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].dests, [PathBuf::from("N.md")]);
    // restored over what is being typed
    v.set_text(n, "typed".into());
    let fx = v.restore_snapshot(n, "two", &mut ());
    assert!(errors(&fx).is_empty() && fx.last() == Some(&Effect::StopEditing), "{fx:?}");
    assert_eq!(disk(&dir, "N.md"), "two");
    assert_eq!(v.note(n).unwrap().text, "two");
    assert!(v.dirty().is_empty());
    // no snapshots in a screenshot run
    v.config.snapshots = false;
    SNAP_SECOND.set(Some(2_000_000));
    v.set_text(n, "five".into());
    let _ = v.flush(&mut ());
    assert_eq!(v.snapshots(n).len(), 2);
    SNAP_SECOND.set(None);
    forget_snapshots(&v);
}

#[test]
fn a_save_cut_short_is_recovered_as_a_draft_when_the_vault_is_opened() {
    let dir = Dir::new("c-recover", &[("N.md", "on disk")]);
    let mut stage = Stage::new(&dir.0.join("N.md"), "staged").unwrap();
    drop(stage.lock_mut().take());
    let staged = stage.dir().to_path_buf();
    std::mem::forget(stage); // as a program that ended leaves it
    let mut v = Vault::default();
    let (opened, fx) = v.open_folder(dir.0.clone(), || {}, &mut ());
    assert!(opened && errors(&fx).is_empty(), "{fx:?}");
    assert!(matches!(fx.last(), Some(Effect::Opened { first: Some(_) })));
    assert!(!staged.exists());
    assert_eq!(disk(&dir, "N.md"), "on disk");
    assert_eq!(disk(&dir, "N (unsaved draft).md"), "staged");
    forget_snapshots(&v);
}

#[test]
fn an_empty_folder_opens_with_a_welcome_note_and_the_last_vault_keeps_nothing() {
    let (a, b) = (Dir::new("c-open-a", &[("A.md", "a")]), Dir::new("c-open-b", &[]));
    let mut v = Vault::default();
    let (opened, _) = v.open_folder(a.0.clone(), || {}, &mut ());
    assert!(opened && v.note(Path::new("A.md")).is_some());
    v.set_text(Path::new("A.md"), "typed".into());
    let (opened, fx) = v.open_folder(b.0.clone(), || {}, &mut ());
    assert!(opened);
    assert_eq!(disk(&a, "A.md"), "typed", "the edit was saved before the vault was left");
    assert_eq!(disk(&b, "Welcome.md"), crate::demo::WELCOME);
    assert_eq!(fx.last(), Some(&Effect::Opened { first: Some("Welcome.md".into()) }));
    assert!(v.note(Path::new("A.md")).is_none());
    // a folder that cannot be read is not opened, and the open vault stays
    let (opened, fx) = v.open_folder(b.0.join("missing"), || {}, &mut ());
    assert!(!opened && errors(&fx).len() == 1 && v.root.as_deref() == Some(b.0.as_path()));
    forget_snapshots(&v);
}

#[test]
fn an_attachment_is_copied_under_a_free_name_into_its_folder() {
    let (dir, outside) = (Dir::new("c-attach", &[("assets/photo.png", "old")]), Dir::new("c-attach-src", &[("photo.png", "new")]));
    let mut v = opened(&dir);
    v.config.attach_folder = "assets".into();
    let (embed, fx) = v.attach(&outside.0.join("photo.png"), &mut ());
    assert!(errors(&fx).is_empty(), "{fx:?}");
    assert_eq!(embed.as_deref(), Some("![[photo 1.png]]"));
    assert_eq!((disk(&dir, "assets/photo.png"), disk(&dir, "assets/photo 1.png")), ("old".into(), "new".into()));
    assert!(v.files.contains(&PathBuf::from("assets/photo 1.png")));
    // a folder outside the vault is refused, and nothing is made for it
    v.config.attach_folder = "../elsewhere".into();
    let (at, fx) = v.import_file(&outside.0.join("photo.png"));
    assert!(at.is_none() && errors(&fx).len() == 1);
    assert!(!dir.0.parent().unwrap().join("elsewhere").exists());
    // a pasted picture
    v.config.attach_folder = String::new();
    at_noon();
    let (rel, fx) = v.save_pasted(|| Ok(b"png".to_vec()));
    assert!(errors(&fx).is_empty());
    assert_eq!(rel.as_deref(), Some(Path::new("Pasted image 2026-01-02 12.00.png")));
    TEST_NOW.with(|n| *n.borrow_mut() = None);
    forget_snapshots(&v);
}

fn at_noon() {
    at("2026-01-02T12:00:00[UTC]");
}

#[test]
fn a_legacy_recovery_path_offers_its_nested_destination() {
    let path = format!("{}Note.md", "sub/".repeat(40));
    assert_eq!(Vault::default().legacy_readings(&path), [PathBuf::from(path)]);
}

#[test]
fn bookmarks_follow_a_move_of_their_vault_only() {
    use crate::bookmarks::{marked, moved, toggle};
    let (a, b) = (Path::new("/v/a"), Path::new("/v/b"));
    let mut marks = vec![];
    toggle(&mut marks, a, Path::new("Old/N.md"));
    toggle(&mut marks, b, Path::new("Old/N.md"));
    moved(&mut marks, a, &|p| crate::paths::moved(p, Path::new("Old"), Path::new("New")));
    assert!(marked(&marks, a, Path::new("New/N.md")) && marked(&marks, b, Path::new("Old/N.md")));
    toggle(&mut marks, a, Path::new("New/N.md"));
    assert!(!marked(&marks, a, Path::new("New/N.md")) && marks.len() == 1);
}

#[test]
fn a_link_names_its_vault_and_file() {
    use crate::vaults::{Link, LinkVault, uri_for};
    let base = Dir::new("c-links", &[("One/A.md", ""), ("Two/One/B.md", "")]);
    let (one, other) = (base.0.join("One"), base.0.join("Two/One"));
    let known = vec![one.clone(), other.clone()];
    // two vaults of one name: the link gives the whole path
    let uri = uri_for(Some(&one), &known, Path::new("A.md"));
    assert!(uri.ends_with("&file=A&exact=A.md") && !uri.contains("vault=One&"), "{uri}");
    let link = Link::parse(&uri).unwrap();
    assert_eq!(link.action, "open");
    assert_eq!(link.vault(&known, None, None), (LinkVault::Dir(one.clone()), Some("A".into())));
    // by the name alone: asked, unless the user chose
    let link = Link::parse("notesvault://open?vault=one&file=B").unwrap();
    assert_eq!(link.vault(&known, None, None).0, LinkVault::Ask(known.clone()));
    assert_eq!(link.vault(&known, None, Some(other.clone())).0, LinkVault::Dir(other.clone()));
    assert_eq!(Link::parse("notesvault://open?vault=Gone").unwrap().vault(&known, None, None).0, LinkVault::Missing("Gone".into()));
    assert_eq!(Link::parse("notesvault://search?query=x").unwrap().vault(&known, None, None).0, LinkVault::Open);
    assert!(Link::parse("https://example.org").is_none());
    // a path picks the innermost known vault that holds it
    let path = crate::paths::pct_encode(&other.join("B.md").to_string_lossy());
    assert_eq!(Link::parse(&format!("notesvault://open?path={path}")).unwrap().vault(&known, None, None), (LinkVault::Dir(other.clone()), Some("B.md".into())));
    let mut list = vec![other.clone()];
    crate::vaults::remember(&mut list, &one);
    crate::vaults::remember(&mut list, &one);
    assert_eq!(list.len(), 2);
    assert_eq!(crate::vaults::make(&base.0, " New/Vault "), Some(base.0.join("New-Vault")));
    assert_eq!(crate::vaults::make(&base.0, "  "), None);
}

#[test]
fn a_move_tells_of_one_read_of_the_vault_after_it() {
    let dir = Dir::new("c-move-read", &[("N.md", "n")]);
    fs::write(dir.0.join("Bad.md"), [0xff, 0xfe]).unwrap(); // no text: read again before the move
    let mut v = opened(&dir);
    assert!(v.unreadable().contains(&PathBuf::from("Bad.md")));
    let fx = v.rename(Path::new("N.md"), "M", &mut ());
    let moved = fx.iter().position(|e| matches!(e, Effect::Moved { .. })).unwrap();
    let read: Vec<usize> = fx.iter().enumerate().filter(|(_, e)| **e == Effect::Rescanned).map(|(i, _)| i).collect();
    assert!(read.len() == 1 && read[0] > moved, "{fx:?}");
    forget_snapshots(&v);
}

/// What stands in the folder `dir`, by name: a file with its bytes, a link with where it
/// leads, anything else by its kind.
fn held_in(dir: &Path) -> Vec<(String, String)> {
    let mut all: Vec<(String, String)> = fs::read_dir(dir)
        .unwrap()
        .map(|e| {
            let e = e.unwrap();
            let kind = e.file_type().unwrap();
            let what = if kind.is_file() {
                format!("file {:?}", fs::read(e.path()).unwrap())
            } else if kind.is_symlink() {
                format!("link {:?}", fs::read_link(e.path()).unwrap())
            } else if kind.is_dir() {
                "folder".into()
            } else {
                "other".into()
            };
            (e.file_name().into_string().unwrap(), what)
        })
        .collect();
    all.sort();
    all
}

/// The snapshots of a note whose path is too long for a folder's name are kept in a folder
/// that says which note it is for (`SNAP_PATH`), and only there: made where there is none,
/// used again where it says this note. Where it says another note, or nothing that can be
/// read without waiting (cut off, empty, larger than any path, a folder, a link, a pipe),
/// no snapshot is written (the file recovery would list it for no file, or for the wrong
/// one), none of that note is listed, compared or removed as this note's, and what stands
/// there stays byte for byte.
#[test]
fn a_long_path_is_snapshotted_only_into_a_folder_that_says_it_is_its_own() {
    use crate::paths::path_bytes;
    use crate::snapshots::SNAP_PATH;
    let long = PathBuf::from("a".repeat(160)).join(format!("{}.md", "b".repeat(120)));
    let dir = Dir::new("c-long-snap", &[(long.to_str().unwrap(), "note")]);
    let mut v = opened(&dir);
    (v.config.snapshots, v.config.snap_minutes, v.config.snap_days) = (true, 5, 7);
    let folder = v.snap_dir(&long).unwrap();
    let said = folder.join(SNAP_PATH);
    let listed = |v: &Vault| v.snapshot_files().iter().filter(|e| e.dests == [long.clone()] && !e.legacy).count();
    // none yet: made, and it says so; the next one finds that and leaves it
    SNAP_SECOND.set(Some(100));
    let first = v.snap_new(&long, b"one").unwrap();
    assert_eq!((fs::read(&said).unwrap(), listed(&v)), (path_bytes(&long), 1));
    let second = v.snap_new(&long, b"two").unwrap();
    assert!(first.parent() == Some(&folder) && second.parent() == Some(&folder) && first != second);
    assert_eq!((fs::read(&said).unwrap(), v.snapshots(&long).len(), listed(&v)), (path_bytes(&long), 2, 1));
    // whatever else stands there: nothing is written, listed or removed, and it stays
    let other = PathBuf::from("a".repeat(160)).join(format!("{}.md", "c".repeat(120)));
    let beside = folder.with_file_name("its-path");
    fs::write(&beside, path_bytes(&long)).unwrap();
    #[allow(clippy::type_complexity)]
    let states: Vec<(&str, Box<dyn Fn()>)> = vec![
        ("another note", Box::new(|| fs::write(&said, path_bytes(&other)).unwrap())),
        ("cut off", Box::new(|| fs::write(&said, &path_bytes(&long)[..40]).unwrap())),
        ("empty", Box::new(|| fs::write(&said, b"").unwrap())),
        ("this note and more", Box::new(|| fs::write(&said, [path_bytes(&long), b"\n".to_vec()].concat()).unwrap())),
        ("larger than a path", Box::new(|| fs::write(&said, vec![b'a'; (1 << 16) + 1]).unwrap())),
        ("a folder", Box::new(|| fs::create_dir(&said).unwrap())),
        #[cfg(unix)]
        ("a link to nowhere", Box::new(|| std::os::unix::fs::symlink("nowhere", &said).unwrap())),
        #[cfg(unix)]
        ("a link to a file that says it", Box::new(|| std::os::unix::fs::symlink(&beside, &said).unwrap())),
        #[cfg(unix)]
        ("a pipe no one writes to", Box::new(|| assert!(std::process::Command::new("mkfifo").arg(&said).status().unwrap().success()))),
    ];
    for (what, put) in &states {
        let _ = fs::remove_file(&said).or_else(|_| fs::remove_dir(&said));
        put();
        let before = held_in(&folder);
        assert!(v.snap_new(&long, b"three").is_none(), "{what}");
        // a save long after the days are over: nothing kept, nothing of the folder removed
        SNAP_SECOND.set(Some(100 + 30 * 86400));
        v.snapped_mut().clear();
        v.snapshot(&long, "four");
        SNAP_SECOND.set(Some(100));
        assert_eq!(held_in(&folder), before, "{what}");
        assert_eq!((v.snapshots(&long).len(), listed(&v)), (0, 0), "{what}");
    }
    // gone: said anew, and the snapshots are this note's again
    let _ = fs::remove_file(&said).or_else(|_| fs::remove_dir(&said));
    let third = v.snap_new(&long, b"three").unwrap();
    assert_eq!((fs::read(&said).unwrap(), listed(&v)), (path_bytes(&long), 1));
    assert_eq!(v.snapshots(&long).iter().map(|s| fs::read_to_string(&s.path).unwrap()).collect::<Vec<_>>(), ["three", "two", "one"]);
    assert!(third.parent() == Some(&folder));
    SNAP_SECOND.set(None);
    let _ = fs::remove_file(&beside);
    forget_snapshots(&v);
}

/// A save that was cut short, whose text can get no draft next to its file (the folder
/// takes no new file): it goes to the snapshots of the file, and leaves the folder of the
/// save only for a copy there that the file recovery finds for the file and reads. Where
/// the folder of the snapshots takes files and cannot be listed, nothing is written into it
/// and the text stays where it is, however often the vault is looked at; where it can be
/// listed there is one snapshot of the text, also after the vault was looked at again
/// while the text could still not leave.
#[cfg(unix)]
#[test]
fn a_save_cut_short_goes_to_the_snapshots_only_where_the_file_recovery_finds_it() {
    use crate::snapshots::read_snap;
    use std::os::unix::fs::PermissionsExt;
    let dir = Dir::new("c-recover-snap", &[("Sub/N.md", "on disk")]);
    let n = Path::new("Sub/N.md");
    let mut stage = Stage::new(&dir.0.join(n), "staged").unwrap();
    drop(stage.lock_mut().take());
    let staged = stage.dir().join("new");
    std::mem::forget(stage); // as a program that ended leaves it
    let mut v = opened(&dir);
    let (sub, folder) = (dir.0.join("Sub"), v.snap_dir(n).unwrap());
    fs::create_dir_all(&folder).unwrap();
    let mode = |p: &Path, m: u32| fs::set_permissions(p, fs::Permissions::from_mode(m)).unwrap();
    mode(&sub, 0o555);
    mode(&folder, 0o300);
    // (a user no permission stops writes the draft and lists the folder: what is asserted
    // is what goes with what such a user can do, seen here)
    let (drafts, listed) = (fs::write(sub.join("probe"), "").is_ok(), fs::read_dir(&folder).is_ok());
    let _ = fs::remove_file(sub.join("probe"));
    let snaps = |folder: &Path| -> Vec<String> { held_in(folder).into_iter().map(|(name, _)| name).collect() };
    for round in 0..2 {
        v.rescan();
        v.recover(&mut ());
        mode(&folder, 0o755);
        if drafts {
            assert_eq!((disk(&dir, "Sub/N (unsaved draft).md").as_str(), staged.exists()), ("staged", false), "{round}");
        } else if listed {
            assert_eq!(snaps(&folder).len(), 1, "{round}");
        } else {
            assert_eq!((snaps(&folder), fs::read_to_string(&staged).unwrap().as_str()), (vec![], "staged"), "written where no one would find it ({round})");
        }
        mode(&folder, 0o300);
    }
    mode(&folder, 0o755);
    if !drafts {
        // it can be listed: one snapshot, found for the file and read, however often asked
        for round in 0..2 {
            v.rescan();
            v.recover(&mut ());
            let files = v.snapshot_files();
            assert!(matches!(&files[..], [e] if e.dests == [n] && !e.legacy && e.dirs == [folder.clone()]), "{round}: {files:?}");
            let kept = v.snapshots(n);
            assert_eq!((kept.len(), read_snap(&kept[0].path).unwrap().as_str()), (1, "staged"), "{round}");
        }
    }
    mode(&sub, 0o755);
    assert_eq!(disk(&dir, "Sub/N.md"), "on disk");
    forget_snapshots(&v);
}

/// The one who writes a snapshot and the one who lists them need not agree whose folder it
/// is: an edit's only copy is kept (`snap_kept`) under the names the list reads back as its
/// file, and nowhere else. A name of the usual kind and a shortened one that says its note
/// are read back; a name that is no shortened one and looks like one to the list (it asks
/// such a folder which note it is for, and this one says nothing), and a path that leads
/// out of the vault, are not. There nothing is written, though a snapshot could be
/// (`snap_new` writes one, which no list shows).
#[test]
fn a_copy_is_kept_with_the_snapshots_only_under_a_name_the_file_recovery_reads_back() {
    use crate::snapshots::{read_snap, snap_key};
    let dir = Dir::new("c-kept-names", &[("N.md", "n")]);
    let v = opened(&dir);
    let listed = |rel: &Path| v.snapshot_files().iter().filter(|e| e.dests == [rel] && !e.legacy).count();
    let long = PathBuf::from("a".repeat(160)).join(format!("{}.md", "b".repeat(120)));
    for rel in [Path::new("N.md"), Path::new("Sub/N.md"), &long] {
        let at = v.snap_kept(rel, b"typed").expect("kept");
        assert_eq!((listed(rel), v.snapshots(rel).len(), read_snap(&at).unwrap().as_str()), (1, 1, "typed"), "{rel:?}");
        assert_eq!(v.snapshots(rel)[0].path, at, "{rel:?}");
        // the same text again: that copy stands for it
        assert_eq!((v.snap_kept(rel, b"typed"), v.snapshots(rel).len()), (Some(at), 1), "{rel:?}");
        assert!(v.snap_kept(rel, b"typed more").is_some() && v.snapshots(rel).len() == 2, "{rel:?}");
    }
    // not shortened, and taken for a shortened one by the list; out of the vault
    let alike = PathBuf::from(format!("{}~0123456789abcdef", "a".repeat(210)));
    assert_eq!((snap_key(&alike).1, snap_key(&long).1), (false, true));
    for rel in [&alike, Path::new("../Out.md")] {
        let folder = v.snap_dir(rel).unwrap();
        for round in 0..2 {
            assert_eq!(v.snap_kept(rel, b"typed"), None, "{rel:?} ({round})");
            assert_eq!((held_in(&folder), listed(rel)), (vec![], 0), "{rel:?} ({round})");
        }
        // (written all the same by the one who only writes, and shown by no list)
        assert!(v.snap_new(rel, b"typed").is_some() && listed(rel) == 0 && held_in(&folder).len() == 1, "{rel:?}");
        assert_eq!(v.snap_kept(rel, b"typed"), None, "{rel:?}");
        assert_eq!(held_in(&folder).len(), 1, "{rel:?}");
    }
    forget_snapshots(&v);
}

/// A save that was cut short leaves its text as a draft only where the file tree shows the
/// draft: into a folder that takes files and cannot be listed none is moved (it would stand
/// there unseen, and the staged text would be gone from where it is found again). The text
/// goes to the snapshots, which the file recovery lists for the file; where those cannot be
/// listed either, it stays where it is, however often the vault is looked at.
#[cfg(unix)]
#[test]
fn a_save_cut_short_leaves_no_draft_in_a_folder_that_is_not_listed() {
    use crate::snapshots::read_snap;
    use std::os::unix::fs::PermissionsExt;
    let dir = Dir::new("c-recover-unlisted", &[("Sub/N.md", "on disk")]);
    let n = Path::new("Sub/N.md");
    let mut stage = Stage::new(&dir.0.join(n), "staged").unwrap();
    drop(stage.lock_mut().take());
    let staged = stage.dir().join("new");
    std::mem::forget(stage); // as a program that ended leaves it
    let mut v = opened(&dir); // (the scan found the stage: the folder could be listed then)
    let (sub, folder) = (dir.0.join("Sub"), v.snap_dir(n).unwrap());
    fs::create_dir_all(&folder).unwrap();
    let mode = |p: &Path, m: u32| fs::set_permissions(p, fs::Permissions::from_mode(m)).unwrap();
    let names = |p: &Path| -> Vec<String> { held_in(p).into_iter().map(|(name, _)| name).filter(|name| !name.starts_with('.')).collect() };
    mode(&sub, 0o300);
    mode(&folder, 0o300);
    // (a user who may read every folder lists both: then the draft is found, and is kept)
    if fs::read_dir(&sub).is_err() && fs::read_dir(&folder).is_err() {
        for round in 0..2 {
            v.recover(&mut ());
            mode(&sub, 0o755);
            mode(&folder, 0o755);
            assert_eq!(names(&sub), ["N.md"], "a draft where no one would find it ({round})");
            assert_eq!((names(&folder), fs::read_to_string(&staged).unwrap().as_str()), (vec![], "staged"), "{round}");
            v.rescan();
            mode(&sub, 0o300);
            mode(&folder, 0o300);
        }
        // the snapshots can be listed: the text is kept there, found for the file and read
        mode(&folder, 0o755);
        v.recover(&mut ());
        mode(&sub, 0o755);
        assert_eq!(names(&sub), ["N.md"]);
        assert!(!staged.exists());
        let files = v.snapshot_files();
        assert!(matches!(&files[..], [e] if e.dests == [n] && !e.legacy && e.dirs == [folder.clone()]), "{files:?}");
        let kept = v.snapshots(n);
        assert_eq!((kept.len(), read_snap(&kept[0].path).unwrap().as_str()), (1, "staged"));
    }
    mode(&sub, 0o755);
    mode(&folder, 0o755);
    assert_eq!(disk(&dir, "Sub/N.md"), "on disk");
    forget_snapshots(&v);
}

/// The staged text of a save that was cut short is the only copy there is of it, and stays
/// where it is until a copy of it stands where it is found: it is not moved out to become
/// the draft. A draft can be written and then be one no one finds (its folder is listed
/// when the draft is asked for, and not any more once the draft stands in it), and the
/// snapshots may take no copy that is found either: then nothing has a place yet, the
/// staged text is still there, and the next look at the vault starts from it. The draft
/// written before stands for the text once it is found, and no second one is made.
#[cfg(unix)]
#[test]
fn a_save_cut_short_keeps_its_staged_text_until_a_copy_of_it_is_found() {
    use std::os::unix::fs::PermissionsExt;
    let dir = Dir::new("c-recover-retry", &[("Sub/N.md", "on disk")]);
    let n = Path::new("Sub/N.md");
    let mut stage = Stage::new(&dir.0.join(n), "staged").unwrap();
    drop(stage.lock_mut().take());
    let staged = stage.dir().join("new");
    std::mem::forget(stage); // as a program that ended leaves it
    let mut v = opened(&dir);
    let (sub, folder) = (dir.0.join("Sub"), v.snap_dir(n).unwrap());
    fs::create_dir_all(&folder).unwrap();
    let mode = |p: &Path, m: u32| fs::set_permissions(p, fs::Permissions::from_mode(m)).unwrap();
    let names = |p: &Path| -> Vec<String> { held_in(p).into_iter().map(|(name, _)| name).filter(|name| !name.starts_with('.')).collect() };
    mode(&folder, 0o300);
    // (a user who may read every folder lists both whatever their mode: nothing to see here)
    if fs::read_dir(&folder).is_err() {
        // the folder of the file stops being listed at the moment the draft gets its name
        crate::test_hooks::BEFORE_NEW_FILE.set(Some(|to: &Path| {
            if to.to_string_lossy().contains("unsaved draft") {
                fs::set_permissions(to.parent().unwrap(), fs::Permissions::from_mode(0o300)).unwrap();
            }
        }));
        let fx = v.recover(&mut ());
        crate::test_hooks::BEFORE_NEW_FILE.set(None);
        assert!(fs::read_dir(&sub).is_err(), "the draft was not written as a copy");
        mode(&sub, 0o755);
        assert_eq!(fs::read_to_string(&staged).unwrap(), "staged", "the staged text left for a draft that did not count");
        assert!(fx.iter().any(|e| matches!(e, Effect::Error { msg, .. } if msg.contains("An interrupted save was left as it is"))), "{fx:?}");
        mode(&folder, 0o755);
        assert_eq!((names(&sub), names(&folder)), (vec!["N (unsaved draft).md".to_string(), "N.md".to_string()], vec![]));
        mode(&folder, 0o300);
        // looked at again: the draft is found by now, stands for the text, and the staged text goes
        v.rescan();
        let fx = v.recover(&mut ());
        assert!(errors(&fx).is_empty(), "{fx:?}");
        assert!(!staged.exists());
        assert_eq!((names(&sub), disk(&dir, "Sub/N (unsaved draft).md").as_str()), (vec!["N (unsaved draft).md".to_string(), "N.md".to_string()], "staged"));
    }
    mode(&folder, 0o755);
    assert_eq!(disk(&dir, "Sub/N.md"), "on disk");
    forget_snapshots(&v);
}

/// A template brings its properties along: they go to the top of the note with the note's
/// own, which keep their values; its text goes where it was asked for.
#[test]
fn a_template_brings_its_properties_into_the_note() {
    use crate::vault::files::with_template;
    let tpl = "---\ntags: [meeting, work]\nstatus: open\nowner:\n---\n# Agenda\n- [ ] first\n";
    // a note without properties gets the template's, and the text at its end, or at a line
    assert_eq!(with_template("Hello\nworld", None, tpl), "---\ntags:\n  - meeting\n  - work\nstatus: open\nowner:\n---\nHello\nworld\n# Agenda\n- [ ] first\n");
    assert_eq!(with_template("Hello\nworld", Some(1), tpl), "---\ntags:\n  - meeting\n  - work\nstatus: open\nowner:\n---\nHello\n# Agenda\n- [ ] first\n\nworld");
    // a note with properties keeps its values, takes what it lacks, and adds to its lists
    let note = "---\ntags: [work, draft]\nstatus: done\nowner:\n---\nBody\nEnd";
    let merged = with_template(note, Some(6), "---\ntags: [meeting, work]\nstatus: open\nowner: me\ndue: 2027-01-31\n---\nInserted");
    assert_eq!(merged, "---\ntags:\n  - work\n  - draft\n  - meeting\nstatus: done\nowner: me\ndue: 2027-01-31\n---\nBody\nInserted\nEnd");
    // (a line among the properties is no place for text: it goes under them)
    assert!(with_template(note, Some(1), "---\nx: 1\n---\nInserted").contains("---\nInserted\nBody\nEnd"));
    // a template of properties alone adds no line; one without properties is text as before
    assert_eq!(with_template("Body", None, "---\nstatus: open\n---\n"), "---\nstatus: open\n---\nBody");
    assert_eq!(with_template("first\nlast", Some(1), "# Day"), "first\n# Day\nlast");
}

/// Inserted into a note of the vault, as the command does it: saved, with the properties.
#[test]
fn inserting_a_template_takes_its_properties() {
    let dir = Dir::new("c-template-props", &[("Note.md", "---\nstatus: draft\n---\nBody\n"), ("Templates/Meeting.md", "---\ntags: [meeting]\nstatus: open\n---\n## {{title}}\n")]);
    let mut v = dir.open();
    let fx = v.insert_template(Path::new("Note.md"), Path::new("Templates/Meeting.md"), None, &mut ());
    assert_eq!(fx.first(), Some(&Effect::StopEditing));
    assert_eq!(disk(&dir, "Note.md"), "---\nstatus: draft\ntags:\n  - meeting\n---\nBody\n\n## Note\n");
    assert_eq!(v.note(Path::new("Note.md")).map(|n| n.tags.clone()), Some(vec!["#meeting".to_string()]));
}

/// Markdown links follow a rename and a move as wiki links do, also in a note that has no
/// wiki link: the path is read from the note's folder and written from where the note is
/// afterwards. The label, the `#section`, a title, `%20` for a blank and `<>` stay as they
/// are written; web addresses and what stands in code are not touched.
#[test]
fn markdown_links_follow_renames_and_moves() {
    let keep = "[web](https://example.com/Plan.md) [mail](mailto:plan@example.com) [top](#Goals) `[code](Plan.md)`\n~~~\n[fenced](Plan.md)\n~~~\n";
    let index = format!("[project plan](Plan.md#Goals) ![pic](../Pics/my%20pic.png \"title\") [angled](<My Notes.md>) [far](../Other/Far.md) [name](Lone)\n{keep}");
    let dir = Dir::new(
        "c-md-links",
        &[("Projects/Plan.md", "# Goals"), ("Projects/My Notes.md", "n"), ("Projects/Index.md", &index), ("Pics/my pic.png", "png"), ("Other/Far.md", "[back](../Projects/Plan.md)"), ("Deep/Lone.md", "l")],
    );
    let mut v = opened(&dir);
    assert!(v.note(Path::new("Projects/Index.md")).unwrap().links.is_empty(), "a referrer with Markdown links only");
    // a rename: the path changes, everything around it stays
    assert_eq!(errors(&v.rename(Path::new("Projects/Plan.md"), "Road map", &mut ())), [""; 0]);
    assert_eq!(disk(&dir, "Projects/Index.md"), index.replacen("Plan.md#Goals", "Road%20map.md#Goals", 1));
    assert_eq!(disk(&dir, "Other/Far.md"), "[back](../Projects/Road%20map.md)");
    v.rename(Path::new("Projects/My Notes.md"), "Mine", &mut ());
    v.rename(Path::new("Pics/my pic.png"), "a (1)", &mut ());
    v.rename(Path::new("Deep/Lone.md"), "Solo", &mut ());
    let renamed = format!("[project plan](Road%20map.md#Goals) ![pic](../Pics/a%20%281%29.png \"title\") [angled](<Mine.md>) [far](../Other/Far.md) [name](Solo)\n{keep}");
    assert_eq!(disk(&dir, "Projects/Index.md"), renamed);
    // the referrer moves to another folder: its paths are written from there, a bare name stays
    v.move_path(Path::new("Projects/Index.md"), Path::new("Other"), &mut ());
    let moved = format!("[project plan](../Projects/Road%20map.md#Goals) ![pic](../Pics/a%20%281%29.png \"title\") [angled](<../Projects/Mine.md>) [far](Far.md) [name](Solo)\n{keep}");
    assert_eq!(disk(&dir, "Other/Index.md"), moved);
    // a folder moves with the referrer and a target in it: the path between them stays
    v.rename(Path::new("Other"), "Else", &mut ());
    assert_eq!(disk(&dir, "Else/Index.md"), moved);
    assert_eq!(disk(&dir, "Else/Far.md"), "[back](../Projects/Road%20map.md)");
    // the target moves across folders
    v.move_path(Path::new("Projects/Road map.md"), Path::new("Else"), &mut ());
    assert_eq!(disk(&dir, "Else/Far.md"), "[back](Road%20map.md)");
    assert!(disk(&dir, "Else/Index.md").starts_with("[project plan](Road%20map.md#Goals) "));
    forget_snapshots(&v);
}

/// A merge into a note of another folder: the Markdown links the source brings are written
/// from the target's folder, and the ones that named the source name the target.
#[test]
fn a_merge_takes_markdown_links_along() {
    let dir = Dir::new("c-md-merge", &[("A/Src.md", "[near](Near.md)"), ("A/Near.md", "n"), ("B/Dst.md", "d"), ("L.md", "[src](A/Src.md)")]);
    let mut v = opened(&dir);
    assert_eq!(errors(&v.merge_into(Path::new("A/Src.md"), Path::new("B/Dst.md"), &mut ())), [""; 0]);
    assert_eq!(disk(&dir, "B/Dst.md"), "d\n\n[near](../A/Near.md)");
    assert_eq!(disk(&dir, "L.md"), "[src](B/Dst.md)");
    forget_snapshots(&v);
}
