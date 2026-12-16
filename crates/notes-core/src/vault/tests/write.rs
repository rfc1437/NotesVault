//! The vault written with no frontend: edits saved when due, outside changes taken or asked
//! about, and what is told of it (`Effect`).
use super::*;
use crate::watch::SETTLE;
use std::sync::atomic::Ordering;

/// Open canvases and bases as a frontend shows them: the text each is saved as, and whether
/// it has changes not handed over yet.
#[derive(Default)]
struct Shown(HashMap<PathBuf, (String, bool)>);

impl Docs for Shown {
    fn open(&self, rel: &Path) -> bool {
        self.0.contains_key(rel)
    }
    fn text(&self, rel: &Path) -> Option<String> {
        self.0.get(rel).map(|(t, _)| t.clone())
    }
    fn unsaved(&self, rel: &Path) -> bool {
        self.0.get(rel).is_some_and(|(_, u)| *u)
    }
}

impl Shown {
    /// Open the document at `rel` as a frontend does.
    fn open_in(&mut self, v: &mut Vault, rel: &Path) {
        let text = v.read_open(rel);
        v.known.insert(rel.to_path_buf(), text.clone());
        self.0.insert(rel.to_path_buf(), (text, false));
    }
}

fn disk(dir: &Dir, rel: &Path) -> String {
    fs::read_to_string(dir.0.join(rel)).unwrap()
}

fn card(text: &str) -> String {
    format!(
        r#"{{"nodes":[{{"id":"a","type":"text","x":0,"y":0,"width":1,"height":1,"text":"{text}"}}],"edges":[]}}"#
    )
}

/// Reports for the vault, fed by hand: the watch is on a folder where nothing happens.
pub(super) fn hand_fed(v: &mut Vault, idle: &Dir) {
    *v.watch_mut() = Some(Watch::new(&idle.0, || {}).unwrap());
}

/// The system reports `rels`, and (`settled`) a moment has passed since.
pub(super) fn report(v: &mut Vault, rels: &[&str]) {
    let root = v.root.clone().unwrap();
    let w = v.watch_mut().as_mut().unwrap();
    w.queue()
        .lock()
        .unwrap()
        .extend(rels.iter().map(|r| root.join(r)));
}

pub(super) fn settled(v: &mut Vault) {
    v.watch_mut()
        .as_mut()
        .unwrap()
        .pending_mut()
        .values_mut()
        .for_each(|at| *at -= SETTLE);
}

#[test]
fn an_edit_waits_until_its_save_is_due_and_is_then_written() {
    let dir = Dir::new("w-autosave", &[("A.md", "old")]);
    let mut v = dir.open();
    let a = Path::new("A.md");
    v.set_text(a, "new".into());
    v.set_text(a, "newer".into());
    let typed = v.dirty()[a];
    // what the file holds until the edit is saved: what it held before the first keystroke
    assert_eq!(v.seen()[a], "old");
    assert!(v.saves_waiting() && v.pending_saves() == [a]);
    assert!(!v.save_due(typed) && !v.save_due(typed + AUTOSAVE));
    assert!(v.save_due(typed + AUTOSAVE + Duration::from_millis(1)));
    assert_eq!(disk(&dir, a), "old");
    assert_eq!(
        v.flush(&mut ()),
        [Effect::Written(a.into()), Effect::NoteSaved(a.into())]
    );
    assert_eq!(disk(&dir, a), "newer");
    assert!(v.dirty().is_empty() && v.seen().is_empty() && !v.saves_waiting());
    assert_eq!(v.written[a].0, "newer");
}

#[test]
fn a_failed_save_stays_pending_and_is_tried_again_later() {
    let dir = Dir::new("w-retry", &[("A.md", "old")]);
    let mut v = dir.open();
    let a = Path::new("A.md");
    v.set_text(a, "typed".into());
    // the file cannot be written: a folder took its place
    fs::remove_file(dir.0.join(a)).unwrap();
    fs::create_dir(dir.0.join(a)).unwrap();
    let now = Instant::now();
    let fx = v.flush(&mut ());
    assert!(
        matches!(&fx[..], [Effect::Error { file: Some(f), .. }] if f == a),
        "{fx:?}"
    );
    assert!(
        v.dirty()[a] > now + Duration::from_secs(4)
            && !v.save_due(now)
            && v.save_due(now + Duration::from_secs(6))
    );
    fs::remove_dir(dir.0.join(a)).unwrap();
    assert_eq!(
        v.flush(&mut ()),
        [Effect::Written(a.into()), Effect::NoteSaved(a.into())]
    );
    assert_eq!(disk(&dir, a), "typed");
    assert!(v.dirty().is_empty());
}

#[test]
fn own_write_is_ignored() {
    let dir = Dir::new("w-own", &[("A.md", "one\ntwo\nthree")]);
    let mut v = dir.open();
    let a = Path::new("A.md");
    v.set_text(a, "one\ntwo\nthree\nfour".into());
    let _ = v.flush(&mut ());
    assert_eq!(v.outside_change(a, &mut ()), (false, vec![]));
    assert!(v.conflicts().is_empty());
    assert_eq!(v.note(a).unwrap().text, "one\ntwo\nthree\nfour");
}

/// Reports wait until a burst has settled; the report of our own save then is nothing new.
#[test]
fn reports_settle_and_the_report_of_an_own_save_is_nothing_new() {
    let (dir, idle) = (
        Dir::new("w-settle", &[("A.md", "one")]),
        Dir::new("w-settle-idle", &[]),
    );
    let mut v = dir.open();
    hand_fed(&mut v, &idle);
    let a = Path::new("A.md");
    v.set_text(a, "two".into());
    let _ = v.flush(&mut ());
    report(&mut v, &["A.md"]);
    assert_eq!(v.take_changes(&mut ()), [Effect::WakeAfter(SETTLE)]);
    settled(&mut v);
    assert_eq!(v.take_changes(&mut ()), []);
    assert!(v.conflicts().is_empty() && v.dirty().is_empty() && v.note(a).unwrap().text == "two");
}

#[test]
fn an_outside_change_without_an_edit_here_is_taken() {
    let (dir, idle) = (
        Dir::new("w-take", &[("A.md", "one"), ("B.md", "[[A]]")]),
        Dir::new("w-take-idle", &[]),
    );
    let mut v = dir.open();
    hand_fed(&mut v, &idle);
    let a = Path::new("A.md");
    dir.write("A.md", "theirs");
    report(&mut v, &["A.md"]);
    let _ = v.take_changes(&mut ());
    settled(&mut v);
    assert_eq!(v.take_changes(&mut ()), [Effect::NoteReloaded(a.into())]);
    assert_eq!(v.note(a).unwrap().text, "theirs");
    assert!(v.dirty().is_empty() && v.conflicts().is_empty() && v.search_hits("theirs").len() == 1);
}

/// Local save A, outside B, outside A again: both outside changes are taken.
#[test]
fn outside_revert_is_seen() {
    let dir = Dir::new("w-revert", &[("A.md", "one\ntwo\nthree")]);
    let mut v = dir.open();
    let rel = Path::new("A.md");
    v.set_text(rel, "A".into());
    let _ = v.flush(&mut ());
    v.written.get_mut(rel).unwrap().1 -= JUST_SAVED; // not "just saved" any more
    dir.write("A.md", "B");
    let _ = v.outside_change(rel, &mut ());
    assert_eq!(v.note(rel).unwrap().text, "B");
    dir.write("A.md", "A");
    let _ = v.outside_change(rel, &mut ());
    assert_eq!(v.note(rel).unwrap().text, "A");
}

#[test]
fn unsaved_edit_is_a_conflict() {
    let dir = Dir::new("w-conflict", &[("A.md", "one\ntwo\nthree")]);
    let mut v = dir.open();
    let a = Path::new("A.md");
    v.set_text(a, "one\ntwo\nthree\nmine".into());
    dir.write("A.md", "one\ntwo\nthree\ntheirs");
    assert_eq!(
        v.outside_change(a, &mut ()),
        (false, vec![Effect::Conflict(a.into())])
    );
    assert_eq!(v.conflicts(), [a]);
    // overwrite: ours lands on disk
    let _ = v.keep_mine(a, &mut ());
    assert_eq!(disk(&dir, a), "one\ntwo\nthree\nmine");
    assert!(v.dirty().is_empty());
    // and the other way round
    dir.write("A.md", "theirs again");
    v.set_text(a, "mine again".into());
    let _ = v.take_disk(a, &mut ());
    assert_eq!(v.note(a).unwrap().text, "theirs again");
    assert!(v.dirty().is_empty());
}

/// Nothing writes over the outside version before the answer, also not a rescan; the other
/// edits are saved meanwhile. Then each answer does what it says.
#[test]
fn a_conflict_holds_back_its_save_until_it_is_answered() {
    for reload in [false, true] {
        let dir = Dir::new(
            if reload {
                "w-answer-reload"
            } else {
                "w-answer-keep"
            },
            &[("A.md", "one"), ("B.md", "b")],
        );
        let mut v = dir.open();
        let (a, b) = (Path::new("A.md"), Path::new("B.md"));
        v.set_text(a, "mine".into());
        v.set_text(b, "b mine".into());
        dir.write("A.md", "theirs");
        assert_eq!(v.outside_change(a, &mut ()).1, [Effect::Conflict(a.into())]);
        assert_eq!(v.pending_saves(), [b]);
        assert_eq!(
            v.flush(&mut ()),
            [Effect::Written(b.into()), Effect::NoteSaved(b.into())]
        );
        assert!(!v.saves_waiting() && !v.save_due(Instant::now() + Duration::from_secs(60)));
        assert_eq!(v.rescan(), None);
        assert_eq!(v.flush(&mut ()), []);
        assert_eq!(
            (
                disk(&dir, a).as_str(),
                v.note(a).unwrap().text.as_str(),
                v.conflicts()
            ),
            ("theirs", "mine", &[a.to_path_buf()][..])
        );
        assert!(v.dirty().contains_key(a));
        let fx = v.answer_conflict(a, reload, &mut ());
        assert!(v.conflicts().is_empty() && v.dirty().is_empty());
        if reload {
            assert_eq!(fx, [Effect::NoteReloaded(a.into())]);
            assert_eq!(
                (v.note(a).unwrap().text.as_str(), disk(&dir, a).as_str()),
                ("theirs", "theirs")
            );
        } else {
            assert_eq!(fx, [Effect::Written(a.into()), Effect::NoteSaved(a.into())]);
            assert_eq!(
                (v.note(a).unwrap().text.as_str(), disk(&dir, a).as_str()),
                ("mine", "mine")
            );
        }
    }
}

/// Where the reports lapsed, a file saved a moment ago is asked about first; then every
/// file is read again.
#[test]
fn a_lapse_in_the_reports_asks_about_what_was_just_saved_and_reads_everything_again() {
    let (dir, idle) = (
        Dir::new("w-lapse", &[("A.md", "one")]),
        Dir::new("w-lapse-idle", &[]),
    );
    let mut v = dir.open();
    hand_fed(&mut v, &idle);
    let a = Path::new("A.md");
    v.set_text(a, "mine".into());
    let _ = v.flush(&mut ());
    dir.write("A.md", "theirs");
    report(&mut v, &["A.md"]);
    v.watch_mut()
        .as_ref()
        .unwrap()
        .rescan()
        .store(true, Ordering::SeqCst);
    assert_eq!(
        v.take_changes(&mut ()),
        [Effect::Conflict(a.into()), Effect::Reread]
    );
    assert_eq!(v.take_changes(&mut ()), []); // the path that waited is among what is read again
}

#[test]
fn a_vanished_file_is_read_again_and_what_is_open_of_it_is_gone() {
    let dir = Dir::new(
        "w-gone",
        &[
            ("A.md", "a"),
            ("B.md", "b"),
            ("C.canvas", ""),
            ("D.canvas", ""),
            ("pic.png", "x"),
        ],
    );
    let mut v = dir.open();
    let (a, b, c, d, pic) = (
        Path::new("A.md"),
        Path::new("B.md"),
        Path::new("C.canvas"),
        Path::new("D.canvas"),
        Path::new("pic.png"),
    );
    let mut shown = Shown::default();
    shown.open_in(&mut v, c);
    shown.open_in(&mut v, d);
    // edits that are not on disk: they keep their files' places
    v.set_text(b, "typed".into());
    v.keep_pending(d);
    for rel in [a, b, c, d, pic] {
        fs::remove_file(dir.0.join(rel)).unwrap();
        assert_eq!(
            v.outside_change(rel, &mut shown),
            (true, vec![]),
            "{}",
            rel.display()
        );
    }
    assert_eq!(v.rescan(), None);
    assert!(v.note(a).is_none() && v.note(b).is_some_and(|n| n.text == "typed"));
    assert_eq!(
        [a, b, c, d, pic].map(|rel| v.lost(rel)),
        [true, false, true, false, true]
    );
    assert_eq!(v.check_open_docs(&mut shown), [Effect::Gone(c.into())]);
    assert!(!v.known.contains_key(c) && v.known.contains_key(d));
}

#[test]
fn an_unreadable_file_takes_no_edit_and_is_never_written() {
    let bytes = [0xff, 0xfe, b'x'];
    let dir = Dir::new("w-unread", &[("A.md", "a")]);
    fs::write(dir.0.join("Bad.md"), bytes).unwrap();
    let mut v = dir.open();
    let (a, bad) = (Path::new("A.md"), Path::new("Bad.md"));
    assert!(v.unreadable.iter().any(|p| p == bad));
    v.set_text(bad, "new".into());
    assert!(v.dirty().is_empty());
    let (written, fx) = v.write_checked(bad, "new", false);
    assert!(
        !written && matches!(&fx[..], [Effect::Error { file: Some(f), .. }] if f == bad),
        "{fx:?}"
    );
    // a note that goes bad under an edit: what is there now was never seen, so the edit stays here
    v.set_text(a, "mine".into());
    fs::write(dir.0.join(a), bytes).unwrap();
    assert_eq!(v.outside_change(a, &mut ()), (false, vec![]));
    assert!(v.unreadable.iter().any(|p| p == a));
    let fx = v.flush(&mut ());
    assert!(
        matches!(&fx[..], [Effect::Error { file: Some(f), .. }] if f == a),
        "{fx:?}"
    );
    assert!(v.dirty().contains_key(a) && v.note(a).unwrap().text == "mine");
    assert_eq!(
        [
            fs::read(dir.0.join(bad)).unwrap(),
            fs::read(dir.0.join(a)).unwrap()
        ],
        [bytes, bytes]
    );
}

/// A canvas is saved as its view writes it out, and follows its file as a note does: its
/// own save is nothing new, a change with changes in the view is asked about, and text that
/// is no canvas is taken in as known but locks the file.
#[test]
fn an_open_canvas_is_saved_from_its_view_and_follows_its_file() {
    let dir = Dir::new("w-doc", &[("C.canvas", "")]);
    let mut v = dir.open();
    let c = Path::new("C.canvas");
    let mut shown = Shown::default();
    shown.open_in(&mut v, c);
    shown.0.get_mut(c).unwrap().0 = card("mine");
    v.edit_doc(c);
    assert_eq!(v.flush(&mut shown), [Effect::Written(c.into())]);
    assert_eq!(
        (disk(&dir, c), v.known[c].clone()),
        (card("mine"), card("mine"))
    );
    assert_eq!(v.outside_change(c, &mut shown), (false, vec![]));
    // changed elsewhere, long after that save, while the view has changes not handed over
    v.written.get_mut(c).unwrap().1 -= JUST_SAVED;
    dir.write("C.canvas", &card("theirs"));
    shown.0.get_mut(c).unwrap().1 = true;
    assert_eq!(
        v.outside_change(c, &mut shown),
        (false, vec![Effect::Conflict(c.into())])
    );
    assert_eq!(v.flush(&mut shown), []);
    assert_eq!(
        v.answer_conflict(c, true, &mut shown),
        [Effect::DocReloaded(c.into())]
    );
    assert!(v.known[c] == card("theirs") && v.dirty().is_empty() && v.conflicts().is_empty());
    shown.0.insert(c.into(), (card("theirs"), false));
    // no canvas: known as it is, and never written over
    dir.write("C.canvas", "{ not json");
    assert_eq!(
        v.outside_change(c, &mut shown),
        (false, vec![Effect::DocReloaded(c.into())])
    );
    assert!(v.known[c] == "{ not json" && v.unreadable.iter().any(|p| p == c));
    v.edit_doc(c);
    let fx = v.flush(&mut shown);
    assert!(
        matches!(&fx[..], [Effect::Error { file: Some(f), .. }] if f == c),
        "{fx:?}"
    );
    assert_eq!(disk(&dir, c), "{ not json");
    // a version the user picks (a snapshot) is written all the same, and the view shows it
    let (restored, fx) = v.restore(c, &card("picked"), &mut shown);
    assert!(
        restored && fx == [Effect::Written(c.into()), Effect::DocReloaded(c.into())],
        "{fx:?}"
    );
    assert!(
        disk(&dir, c) == card("picked")
            && v.dirty().is_empty()
            && !v.unreadable.iter().any(|p| p == c)
    );
}

/// A canvas held without a tab for an edit made from outside it goes once that is on disk.
#[test]
fn a_held_canvas_is_released_once_its_edit_is_on_disk() {
    let dir = Dir::new("w-held", &[("C.canvas", "")]);
    let mut v = dir.open();
    let c = Path::new("C.canvas");
    let mut shown = Shown::default();
    shown.open_in(&mut v, c);
    v.held.insert(c.into());
    shown.0.get_mut(c).unwrap().0 = card("moved");
    v.keep_pending(c);
    assert_eq!(
        v.flush(&mut shown),
        [Effect::Written(c.into()), Effect::Released(c.into())]
    );
    assert!(v.held.is_empty() && !v.known.contains_key(c) && !v.written.contains_key(c));
}

#[test]
fn a_vault_that_cannot_be_watched_says_why_until_that_is_seen() {
    let dir = Dir::new("w-unwatched", &[("A.md", "a")]);
    let mut v = dir.open();
    crate::test_hooks::DENY_WATCH.set(true);
    v.watch_folder(&dir.0, || {});
    crate::test_hooks::DENY_WATCH.set(false);
    assert!(
        !v.is_watched()
            && v.watch_error()
                .is_some_and(|e| e.contains("no watches left"))
    );
    assert_eq!(v.take_changes(&mut ()), []);
    v.dismiss_watch_error();
    assert!(v.watch_error().is_none());
    v.watch_folder(&dir.0, || {});
    assert!(v.is_watched() && v.watch_error().is_none());
}

/// A canvas or base another program moves away between a command's look at it and its
/// write (Obsidian renames it) is not made anew where it was: the board stays whole under
/// its new name, nothing stands at the old one, no question is asked about a file that is
/// not there, and the caller is told — for one in no tab and for one that is open.
#[test]
fn a_command_does_not_bring_back_a_file_that_was_moved_away() {
    use crate::test_hooks::BEFORE_VAULT_WRITE;
    let dir = Dir::new(
        "w-replace-moved",
        &[("C.canvas", ""), ("B.base", "views: []\n"), ("N.md", "n")],
    );
    fs::write(dir.0.join("C.canvas"), card("board")).unwrap();
    let mut v = dir.open();
    let mut shown = Shown::default();
    shown.open_in(&mut v, Path::new("C.canvas"));
    let moved = |at: &Path| {
        at.with_file_name(format!(
            "Moved {}",
            at.file_name().unwrap().to_string_lossy()
        ))
    };
    for (name, was, new) in [
        (
            "B.base",
            "views: []\n".to_string(),
            "views: [mine]\n".to_string(),
        ),
        ("C.canvas", card("board"), card("board and a card")),
    ] {
        let rel = Path::new(name);
        BEFORE_VAULT_WRITE.set(Some(|at| {
            fs::rename(
                at,
                at.with_file_name(format!(
                    "Moved {}",
                    at.file_name().unwrap().to_string_lossy()
                )),
            )
            .unwrap()
        }));
        let (written, fx) = v.replace(rel, &new, &was, &mut shown);
        BEFORE_VAULT_WRITE.set(None);
        assert!(
            !written
                && fx
                    .iter()
                    .any(|e| matches!(e, Effect::Error { file: None, .. }))
                && fx.contains(&Effect::Rescan),
            "{name}: {fx:?}"
        );
        assert!(
            !fx.iter()
                .any(|e| matches!(e, Effect::Conflict(_) | Effect::Written(_)))
                && v.conflicts().is_empty(),
            "{name}: {fx:?}"
        );
        assert!(
            !dir.0.join(rel).exists(),
            "{name}: nothing is made where it was"
        );
        assert_eq!(
            fs::read_to_string(moved(&dir.0.join(rel))).unwrap(),
            was,
            "{name}: as it was moved"
        );
    }
    // and nothing of the write is left in the folder
    let left: Vec<String> = fs::read_dir(&dir.0)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| !n.starts_with("Moved ") && n != "N.md")
        .collect();
    assert!(left.iter().all(|n| n.starts_with('.')), "{left:?}");
}

/// A change a command makes to a canvas or base (a script's, the agent's) is written only
/// over what it was made from: an open one with changes here that another program changed
/// too is in conflict and keeps both versions, one no tab shows that changed since it was
/// read stays as it is, and either way the caller is told. A version the user picks is
/// written all the same (`restore`).
#[test]
fn a_command_writes_a_canvas_or_base_only_over_what_it_read() {
    let dir = Dir::new(
        "w-replace",
        &[("C.canvas", ""), ("B.base", "views: []\n"), ("N.md", "n")],
    );
    fs::write(dir.0.join("C.canvas"), card("first")).unwrap();
    let mut v = dir.open();
    let (c, b) = (Path::new("C.canvas"), Path::new("B.base"));
    let told = |fx: &[Effect]| {
        fx.iter()
            .any(|e| matches!(e, Effect::Error { file: None, .. }))
    };

    // open, with changes here, and changed by another program: nothing is written, both stay
    let mut shown = Shown::default();
    shown.open_in(&mut v, c);
    *shown.0.get_mut(c).unwrap() = (card("mine"), true);
    dir.write("C.canvas", &card("theirs"));
    let (written, fx) = v.replace(c, &card("mine and a card"), &card("mine"), &mut shown);
    assert!(
        !written && fx.contains(&Effect::Conflict(c.into())) && told(&fx),
        "{fx:?}"
    );
    assert!(
        disk(&dir, c) == card("theirs")
            && shown.0[c] == (card("mine"), true)
            && v.conflicts() == [c.to_path_buf()]
            && v.dirty().contains_key(c)
    );
    // and not while the conflict waits for its answer either
    let (written, fx) = v.replace(c, &card("again"), &card("mine"), &mut shown);
    assert!(
        !written
            && told(&fx)
            && disk(&dir, c) == card("theirs")
            && v.conflicts() == [c.to_path_buf()],
        "{fx:?}"
    );
    // the user picks a version: written over all of it, and the question is answered
    let (restored, _) = v.restore(c, &card("picked"), &mut shown);
    assert!(
        restored
            && disk(&dir, c) == card("picked")
            && v.conflicts().is_empty()
            && v.dirty().is_empty()
    );
    shown.0.insert(c.into(), (card("picked"), false));

    // open, with changes here only: written with them, and the view shows it
    *shown.0.get_mut(c).unwrap() = (card("typed"), true);
    v.edit_doc(c);
    let (written, fx) = v.replace(c, &card("typed and a card"), &card("typed"), &mut shown);
    assert!(
        written && fx == [Effect::Written(c.into()), Effect::DocReloaded(c.into())],
        "{fx:?}"
    );
    assert!(
        disk(&dir, c) == card("typed and a card")
            && v.known[c] == card("typed and a card")
            && v.dirty().is_empty()
    );
    shown.0.insert(c.into(), (card("typed and a card"), false));

    // open and unchanged here, changed by another program: its version is shown, not written over
    dir.write("C.canvas", &card("theirs again"));
    let (written, fx) = v.replace(c, &card("stale"), &card("typed and a card"), &mut shown);
    assert!(
        !written && fx.contains(&Effect::DocReloaded(c.into())) && told(&fx),
        "{fx:?}"
    );
    assert!(
        disk(&dir, c) == card("theirs again")
            && v.known[c] == card("theirs again")
            && v.conflicts().is_empty()
    );

    // in no tab, and changed between the read and the write: left as it is, with nothing to ask
    let read = disk(&dir, b);
    dir.write("B.base", "views: [theirs]\n");
    let (written, fx) = v.replace(b, "views: [mine]\n", &read, &mut ());
    assert!(
        !written
            && told(&fx)
            && disk(&dir, b) == "views: [theirs]\n"
            && v.conflicts().is_empty()
            && v.dirty().is_empty(),
        "{fx:?}"
    );
    // as it was read: written
    let read = disk(&dir, b);
    let (written, fx) = v.replace(b, "views: [mine]\n", &read, &mut ());
    assert!(
        written && fx.contains(&Effect::Written(b.into())) && disk(&dir, b) == "views: [mine]\n",
        "{fx:?}"
    );
}

/// A canvas saved in a vault that nothing watches is listed by Bases with the size it has
/// now: no report comes that would have its row read again, so the save does it. The same
/// for an attachment made there: it is listed at once.
#[test]
fn an_unwatched_vault_knows_what_its_own_writes_changed() {
    let dir = Dir::new("w-unwatched-rows", &[("C.canvas", ""), ("N.md", "n")]);
    let outside = Dir::new("w-unwatched-src", &[("photo.png", "p")]);
    let mut v = dir.open();
    v.leave_unwatched();
    let c = Path::new("C.canvas");
    let mut shown = Shown::default();
    shown.open_in(&mut v, c);
    let size = |v: &Vault, rel: &str| {
        v.base_index()
            .rows
            .iter()
            .find(|r| r.rel == Path::new(rel))
            .map(|r| r.size)
    };
    assert_eq!(size(&v, "C.canvas"), Some(0.0), "the index is made");
    shown.0.get_mut(c).unwrap().0 = card("typed");
    v.edit_doc(c);
    assert_eq!(v.flush(&mut shown), [Effect::Written(c.into())]);
    assert_eq!(size(&v, "C.canvas"), Some(card("typed").len() as f64));

    let (at, fx) = v.import_file(&outside.0.join("photo.png"));
    assert!(
        fx.is_empty() && at.as_deref() == Some(Path::new("photo.png")),
        "{fx:?}"
    );
    assert!(v.files.contains(&"photo.png".into()) && size(&v, "photo.png") == Some(1.0));
    let (at, fx) = v.save_pasted(|| Ok(b"png".to_vec()));
    assert!(
        fx.is_empty() && at.as_ref().is_some_and(|at| v.files.contains(at)),
        "{fx:?}"
    );
}
