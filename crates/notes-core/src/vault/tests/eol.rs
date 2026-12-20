//! Line ends: a note is held with `\n` alone and written with the style its file was read
//! with (the one most of its line breaks have), whatever line ends an editor or a command
//! hands in. Mixed line ends are made one style by the next save of an edit; a note that is
//! not edited is never written.
use super::write::{hand_fed, report, settled};
use super::*;
use crate::md::{Eol, line_ending, unify};
use crate::test_hooks::SNAP_SECOND;

fn disk(dir: &Dir, rel: &str) -> String {
    fs::read_to_string(dir.0.join(rel)).unwrap()
}

/// The vault in `dir`, opened, the reports of the system fed by hand (`idle`), no snapshots
/// unless a test asks for them.
fn opened(dir: &Dir, idle: &Dir) -> Vault {
    let mut v = dir.open();
    hand_fed(&mut v, idle);
    v.config.snapshots = false;
    v
}

/// Every line break of `text` is a `eol` one.
fn uniform(text: &str, eol: Eol) -> bool {
    line_ending(text).is_none_or(|e| e == eol) && unify(text, eol) == text
}

/// What waits is saved, and all is as after any save of our own: the system's report of the
/// write is nothing new (no reload, no conflict), nothing waits, and the note as held is the
/// file as it is, with no `\r` at a line's end in what the frontends see.
fn saved(v: &mut Vault, dir: &Dir, rels: &[&str]) {
    let fx = v.flush(&mut ());
    for rel in rels {
        assert!(fx.contains(&Effect::Written(rel.into())), "{rel}: {fx:?}");
    }
    for rel in rels {
        assert_eq!(
            v.outside_change(Path::new(rel), &mut ()),
            (false, vec![]),
            "{rel}"
        );
    }
    report(v, rels);
    let _ = v.take_changes(&mut ());
    settled(v);
    assert_eq!(v.take_changes(&mut ()), [], "{rels:?}");
    assert!(v.dirty().is_empty() && v.conflicts().is_empty() && v.seen().is_empty());
    for rel in rels {
        let n = v.note(Path::new(rel)).unwrap();
        assert!(
            !n.text.contains("\r\n") && n.raw.is_none(),
            "{rel}: {:?}",
            n.text
        );
        assert_eq!(*n.file_text(), disk(dir, rel), "{rel}");
        assert_eq!(v.written()[Path::new(rel)].0, disk(dir, rel), "{rel}");
    }
}

/// An LF note is written with LF; a CRLF note with CRLF, also the lines the editor made with
/// a bare `\n`, and also where it handed in `\r\n` itself. Edited again, it stays CRLF.
#[test]
fn an_edit_is_written_in_the_style_of_its_file() {
    let (dir, idle) = (
        Dir::new(
            "e-style",
            &[("L.md", "one\ntwo\n"), ("C.md", "one\r\ntwo\r\n")],
        ),
        Dir::new("e-style-idle", &[]),
    );
    let mut v = opened(&dir, &idle);
    let (l, c) = (Path::new("L.md"), Path::new("C.md"));
    assert_eq!(
        (v.note(c).unwrap().text.as_str(), v.note(c).unwrap().eol),
        ("one\ntwo\n", Eol::Crlf)
    );
    assert_eq!(v.note(l).unwrap().eol, Eol::Lf);
    v.set_text(l, "one\ntwo\nthree\n".into());
    v.set_text(c, "one\nnew\ntwo\n".into());
    // what the file held before the edit, as it holds it
    assert_eq!(v.seen()[c], "one\r\ntwo\r\n");
    saved(&mut v, &dir, &["C.md", "L.md"]);
    assert_eq!(
        (disk(&dir, "L.md"), disk(&dir, "C.md")),
        ("one\ntwo\nthree\n".into(), "one\r\nnew\r\ntwo\r\n".into())
    );
    v.set_text(c, "one\r\nnew\nmore\r\ntwo\n".into());
    assert_eq!(v.note(c).unwrap().text, "one\nnew\nmore\ntwo\n");
    saved(&mut v, &dir, &["C.md"]);
    assert_eq!(disk(&dir, "C.md"), "one\r\nnew\r\nmore\r\ntwo\r\n");
    // the search sees no `\r`
    assert_eq!(v.search_lines("more")[0].1, [(2, "more".to_string())]);
}

/// Mixed line ends: the style most breaks have wins, the one of the first break on a tie,
/// and the whole note is written in it once it is edited.
#[test]
fn mixed_line_ends_take_the_majority_on_the_next_save() {
    let cases = [
        ("a\r\nb\r\nc\nd", Eol::Crlf),
        ("a\nb\nc\r\nd", Eol::Lf),
        ("a\r\nb\nc", Eol::Crlf),
        ("a\nb\r\nc", Eol::Lf),
    ];
    let files: Vec<(String, &str)> = cases
        .iter()
        .enumerate()
        .map(|(i, (t, _))| (format!("M{i}.md"), *t))
        .collect();
    let files: Vec<(&str, &str)> = files.iter().map(|(r, t)| (r.as_str(), *t)).collect();
    let (dir, idle) = (Dir::new("e-mixed", &files), Dir::new("e-mixed-idle", &[]));
    let mut v = opened(&dir, &idle);
    for ((rel, file), (_, eol)) in files.iter().zip(cases) {
        let n = v.note(Path::new(rel)).unwrap();
        assert_eq!((n.eol, n.raw.as_deref()), (eol, Some(*file)), "{rel}");
        let text = format!("{}\nend", n.text);
        v.set_text(Path::new(rel), text.clone());
        let rels = [*rel];
        saved(&mut v, &dir, &rels);
        assert_eq!(disk(&dir, rel), unify(&text, eol), "{rel}");
        assert!(uniform(&disk(&dir, rel), eol), "{rel}");
    }
}

/// A note with mixed line ends, or with `\r\r\n` (a file converted twice), that is only read
/// is never written: not by a flush, a read of the vault, a report of its file or a move of
/// another note. Its text is held without the `\r`s all the same.
#[test]
fn a_note_that_is_not_edited_is_not_written() {
    let files = [
        ("M.md", "a\r\nb\nc\r\n"),
        ("D.md", "x\r\r\ny\r\r\n"),
        ("Other.md", "o"),
        ("T.md", "old\rmac"),
    ];
    let (dir, idle) = (
        Dir::new("e-untouched", &files),
        Dir::new("e-untouched-idle", &[]),
    );
    let mut v = opened(&dir, &idle);
    assert_eq!(v.note(Path::new("M.md")).unwrap().text, "a\nb\nc\n");
    assert_eq!(v.note(Path::new("D.md")).unwrap().text, "x\ny\n");
    // a `\r` that ends no line is no line break, and stays
    assert_eq!(v.note(Path::new("T.md")).unwrap().text, "old\rmac");
    assert_eq!(v.flush(&mut ()), []);
    let _ = v.refresh(&mut ());
    v.forget_stamps();
    let _ = v.refresh(&mut ());
    for (rel, _) in files {
        // touched (the same bytes again): nothing new
        dir.write(rel, &disk(&dir, rel));
        assert_eq!(
            v.outside_change(Path::new(rel), &mut ()),
            (false, vec![]),
            "{rel}"
        );
    }
    report(&mut v, &["M.md", "D.md"]);
    let _ = v.take_changes(&mut ());
    settled(&mut v);
    assert_eq!(v.take_changes(&mut ()), []);
    let fx = v.rename(Path::new("Other.md"), "Moved", &mut ());
    assert!(
        !fx.iter().any(|e| matches!(e, Effect::Written(_))),
        "{fx:?}"
    );
    assert!(v.dirty().is_empty() && v.conflicts().is_empty());
    for (rel, file) in files.iter().filter(|(r, _)| *r != "Other.md") {
        assert_eq!(disk(&dir, rel), *file, "{rel}");
        assert_eq!(
            *v.note(Path::new(rel)).unwrap().file_text(),
            **file,
            "{rel}"
        );
    }
    // edited, the twice converted note is written with one `\r` per line break
    v.set_text(Path::new("D.md"), "x\ny\nz\n".into());
    saved(&mut v, &dir, &["D.md"]);
    assert_eq!(disk(&dir, "D.md"), "x\r\ny\r\nz\r\n");
}

/// What the commands write into a CRLF note takes its style: the links of a rename, a task
/// ticked, a property set, a template inserted (an LF one into a CRLF note, a CRLF one into
/// an LF note: the target's style).
#[test]
fn commands_that_change_a_note_keep_its_style() {
    let note = "---\r\ntags: x\r\n---\r\n- [ ] task\r\nsee [[Old]]\r\n";
    let files = [
        ("N.md", note),
        ("Old.md", "old\r\n"),
        ("L.md", "lf\n"),
        ("Templates/T.md", "# {{title}}\nline\n"),
        ("Templates/W.md", "w1\r\nw2\r\n"),
    ];
    let (dir, idle) = (
        Dir::new("e-commands", &files),
        Dir::new("e-commands-idle", &[]),
    );
    let mut v = opened(&dir, &idle);
    let n = Path::new("N.md");
    let _ = v.rename(Path::new("Old.md"), "New", &mut ());
    // the link in the vault at once, and on disk, in the note's style, once the frames after
    // the rename have written it
    assert_eq!(disk(&dir, "N.md"), note);
    assert_eq!(
        v.note(n).unwrap().text,
        note.replace("\r\n", "\n").replace("[[Old]]", "[[New]]")
    );
    while v.relinks_waiting() > 0 {
        let _ = v.save_relinks(Instant::now(), &mut ());
    }
    assert_eq!(disk(&dir, "N.md"), note.replace("[[Old]]", "[[New]]"));
    assert_eq!(disk(&dir, "New.md"), "old\r\n");
    saved(&mut v, &dir, &[]);
    let _ = v.toggle_task(n, 3, &mut ());
    assert_eq!(
        disk(&dir, "N.md"),
        "---\r\ntags: x\r\n---\r\n- [x] task\r\nsee [[New]]\r\n"
    );
    let (changed, _) = v.set_prop(n, "status", Some("open".into()), &mut ());
    assert!(changed);
    assert!(
        disk(&dir, "N.md").contains("status: open\r\n") && uniform(&disk(&dir, "N.md"), Eol::Crlf),
        "{:?}",
        disk(&dir, "N.md")
    );
    let _ = v.insert_template(n, Path::new("Templates/T.md"), None, &mut ());
    assert!(
        disk(&dir, "N.md").ends_with("see [[New]]\r\n\r\n# N\r\nline\r\n")
            && uniform(&disk(&dir, "N.md"), Eol::Crlf),
        "{:?}",
        disk(&dir, "N.md")
    );
    let _ = v.insert_text(n, Some(0), "top\nmore", &mut ());
    assert!(
        disk(&dir, "N.md").starts_with("top\r\nmore\r\n---\r\n")
            && uniform(&disk(&dir, "N.md"), Eol::Crlf)
    );
    let _ = v.insert_template(
        Path::new("L.md"),
        Path::new("Templates/W.md"),
        None,
        &mut (),
    );
    assert_eq!(disk(&dir, "L.md"), "lf\n\nw1\nw2\n");
    saved(&mut v, &dir, &[]);
    // the template itself is left as it is
    assert_eq!(disk(&dir, "Templates/W.md"), "w1\r\nw2\r\n");
}

/// A selection moved into a note of its own: the new note has the style of the note it came
/// from (also a selection of one line, once lines are added to it), and the note keeps its own.
#[test]
fn an_extracted_selection_takes_the_style_of_its_note() {
    let (dir, idle) = (
        Dir::new(
            "e-extract",
            &[("S.md", "intro\r\n## Part\r\nbody\r\nend\r\nlast word\r\n")],
        ),
        Dir::new("e-extract-idle", &[]),
    );
    let mut v = opened(&dir, &idle);
    let s = Path::new("S.md");
    let text = v.note(s).unwrap().text.clone();
    let (a, b) = (text.find("##").unwrap(), text.find("end").unwrap());
    let (link, fx) = v.extract(s, (a, b), &mut ());
    assert!(link.is_some(), "{fx:?}");
    assert_eq!(disk(&dir, "Part.md"), "## Part\r\nbody\r\n");
    assert_eq!(disk(&dir, "S.md"), "intro\r\n[[Part]]end\r\nlast word\r\n");
    let text = v.note(s).unwrap().text.clone();
    let a = text.find("word").unwrap();
    let (link, _) = v.extract(s, (a, a + 4), &mut ());
    assert!(link.is_some());
    assert_eq!(
        (
            disk(&dir, "word.md"),
            v.note(Path::new("word.md")).unwrap().eol
        ),
        ("word".into(), Eol::Crlf)
    );
    v.set_text(Path::new("word.md"), "word\nmore".into());
    saved(&mut v, &dir, &["word.md"]);
    assert_eq!(disk(&dir, "word.md"), "word\r\nmore");
}

/// An LF note merged into a CRLF note: the target is written in its own style throughout.
#[test]
fn a_merge_writes_the_target_in_its_style() {
    let (dir, idle) = (
        Dir::new(
            "e-merge",
            &[
                ("A.md", "from a\nmore\n"),
                ("B.md", "b\r\nb2\r\n"),
                ("L.md", "[[A]]\r\n"),
            ],
        ),
        Dir::new("e-merge-idle", &[]),
    );
    let mut v = opened(&dir, &idle);
    let fx = v.merge_into(Path::new("A.md"), Path::new("B.md"), &mut ());
    assert_eq!(
        fx.last(),
        Some(&Effect::Open {
            rel: "B.md".into(),
            new_tab: false
        }),
        "{fx:?}"
    );
    assert_eq!(disk(&dir, "B.md"), "b\r\nb2\r\n\r\nfrom a\r\nmore\r\n");
    assert_eq!(disk(&dir, "L.md"), "[[B]]\r\n");
    let b = v.note(Path::new("B.md")).unwrap();
    assert_eq!(
        (b.text.as_str(), b.eol, *b.file_text() == disk(&dir, "B.md")),
        ("b\nb2\n\nfrom a\nmore\n", Eol::Crlf, true)
    );
    assert!(v.dirty().is_empty() && v.conflicts().is_empty());
    assert_eq!(
        v.outside_change(Path::new("B.md"), &mut ()),
        (false, vec![])
    );
}

/// Rewritten by another program in another style (also with nothing else changed), the note
/// takes it, and its edits are written in that style from then on.
#[test]
fn a_file_rewritten_outside_in_another_style_gives_the_note_that_style() {
    let (dir, idle) = (
        Dir::new(
            "e-outside",
            &[
                ("C.md", "one\r\ntwo\r\n"),
                ("E.md", "one\r\ntwo\r\n"),
                ("F.md", "one\ntwo\n"),
            ],
        ),
        Dir::new("e-outside-idle", &[]),
    );
    let mut v = opened(&dir, &idle);
    dir.write("C.md", "one\ntwo\nthree\n");
    dir.write("E.md", "one\ntwo\n");
    dir.write("F.md", "one\r\ntwo\r\n");
    report(&mut v, &["C.md", "E.md", "F.md"]);
    let _ = v.take_changes(&mut ());
    settled(&mut v);
    let mut fx = v.take_changes(&mut ());
    fx.sort_by_key(|e| format!("{e:?}"));
    assert_eq!(
        fx,
        ["C.md", "E.md", "F.md"].map(|r| Effect::NoteReloaded(r.into()))
    );
    for (rel, eol) in [("C.md", Eol::Lf), ("E.md", Eol::Lf), ("F.md", Eol::Crlf)] {
        assert_eq!(v.note(Path::new(rel)).unwrap().eol, eol, "{rel}");
        let text = v.note(Path::new(rel)).unwrap().text.clone() + "typed\n";
        v.set_text(Path::new(rel), text);
    }
    saved(&mut v, &dir, &["C.md", "E.md", "F.md"]);
    assert_eq!(
        (disk(&dir, "C.md"), disk(&dir, "E.md"), disk(&dir, "F.md")),
        (
            "one\ntwo\nthree\ntyped\n".into(),
            "one\ntwo\ntyped\n".into(),
            "one\r\ntwo\r\ntyped\r\n".into()
        )
    );
}

/// The snapshot of a CRLF note and the draft of its edit are what its file holds or would
/// hold, CRLF; an edit that waits keeps its style through a read of the vault; a snapshot
/// put back replaces the note with its own line ends.
#[test]
fn snapshots_drafts_and_rescans_keep_the_line_ends() {
    let (dir, idle) = (
        Dir::new("e-snap", &[("C.md", "one\r\ntwo\r\n"), ("D.md", "d\r\n")]),
        Dir::new("e-snap-idle", &[]),
    );
    let mut v = opened(&dir, &idle);
    let _ = fs::remove_dir_all(v.recovery_dir().unwrap());
    v.config.snapshots = true;
    let c = Path::new("C.md");
    SNAP_SECOND.set(Some(3_000_000));
    v.set_text(c, "one\ntwo\nthree\n".into());
    saved(&mut v, &dir, &["C.md"]);
    let snaps = v.snapshots(c);
    assert_eq!(
        fs::read_to_string(&snaps[0].path).unwrap(),
        "one\r\ntwo\r\nthree\r\n"
    );
    SNAP_SECOND.set(None);
    // read again with the edit waiting: still written CRLF
    v.set_text(c, "one\nfour\n".into());
    v.forget_stamps();
    let _ = v.rescan();
    assert_eq!(v.note(c).unwrap().text, "one\nfour\n");
    saved(&mut v, &dir, &["C.md"]);
    assert_eq!(disk(&dir, "C.md"), "one\r\nfour\r\n");
    // an LF version put back: the note is LF from then on
    let fx = v.restore_snapshot(c, "lf\nonly\n", &mut ());
    assert_eq!(fx.last(), Some(&Effect::StopEditing), "{fx:?}");
    assert_eq!(
        (disk(&dir, "C.md"), v.note(c).unwrap().eol),
        ("lf\nonly\n".into(), Eol::Lf)
    );
    // an edit that cannot be saved becomes a draft, in the style of its note
    let d = Path::new("D.md");
    v.set_text(d, "d\ne\n".into());
    fs::remove_file(dir.0.join(d)).unwrap();
    fs::create_dir(dir.0.join(d)).unwrap();
    let (stashed, _) = v.stash_draft(&mut ());
    assert!(stashed);
    assert_eq!(disk(&dir, "D (unsaved draft).md"), "d\r\ne\r\n");
    let _ = fs::remove_dir_all(v.recovery_dir().unwrap());
}

/// An open canvas whose file has CRLF is saved with CRLF, though its view writes `\n`; its own
/// save is nothing new.
#[test]
fn an_open_canvas_keeps_the_line_ends_of_its_file() {
    struct One(String);
    impl Docs for One {
        fn open(&self, rel: &Path) -> bool {
            rel == Path::new("C.canvas")
        }
        fn text(&self, rel: &Path) -> Option<String> {
            self.open(rel).then(|| self.0.clone())
        }
        fn unsaved(&self, _: &Path) -> bool {
            false
        }
    }
    let file = "{\r\n  \"nodes\": [],\r\n  \"edges\": []\r\n}\r\n";
    let (dir, idle) = (
        Dir::new("e-canvas", &[("C.canvas", file)]),
        Dir::new("e-canvas-idle", &[]),
    );
    let mut v = opened(&dir, &idle);
    let c = Path::new("C.canvas");
    let read = v.read_open(c);
    v.known.insert(c.into(), read);
    let mut shown = One("{\n  \"nodes\": [{\"id\":\"a\",\"type\":\"text\",\"x\":0,\"y\":0,\"width\":1,\"height\":1,\"text\":\"x\"}],\n  \"edges\": []\n}\n".into());
    v.edit_doc(c);
    assert_eq!(v.flush(&mut shown), [Effect::Written(c.into())]);
    assert_eq!(disk(&dir, "C.canvas"), unify(&shown.0, Eol::Crlf));
    assert_eq!(v.known[c], disk(&dir, "C.canvas"));
    assert_eq!(v.outside_change(c, &mut shown), (false, vec![]));
    shown.0.clear();
}

/// An edit of a CRLF note waits, another program writes the same text with other line ends
/// (LF, or mixed), and the vault is read again: the edit still waits as it was, CRLF. What
/// is written over the other version, once the user says so, is the version here, not the
/// file's own bytes; and the note, which reads the same, is not read through a second time.
#[test]
fn an_edit_that_waits_keeps_its_line_ends_over_the_same_text_in_another_style() {
    use crate::test_hooks::YAML_PARSES;
    for (name, theirs) in [
        ("e-same-lf", "one\ntwo\nthree\n"),
        ("e-same-mixed", "one\r\ntwo\nthree\n"),
    ] {
        let (dir, idle) = (
            Dir::new(name, &[("C.md", "one\r\ntwo\r\n")]),
            Dir::new(&format!("{name}-idle"), &[]),
        );
        let mut v = opened(&dir, &idle);
        let c = Path::new("C.md");
        v.set_text(c, "one\ntwo\nthree\n".into());
        dir.write("C.md", theirs);
        v.forget_stamps();
        let parses = YAML_PARSES.get();
        assert_eq!(v.rescan(), None);
        assert_eq!(
            YAML_PARSES.get() - parses,
            0,
            "{name}: the same text, not read through again"
        );
        let n = v.note(c).unwrap();
        assert_eq!(
            (n.text.as_str(), n.eol, n.raw.as_deref(), n.stamp),
            ("one\ntwo\nthree\n", Eol::Crlf, None, None),
            "{name}"
        );
        assert_eq!(
            v.pending_text(c, &()).as_deref(),
            Some("one\r\ntwo\r\nthree\r\n"),
            "{name}"
        );
        // the file is another program's version: asked about, not written over
        assert_eq!(
            v.outside_change(c, &mut ()),
            (false, vec![Effect::Conflict(c.into())]),
            "{name}"
        );
        assert_eq!(v.flush(&mut ()), [], "{name}");
        assert_eq!(disk(&dir, "C.md"), theirs, "{name}");
        // read once more while the question is open: still the edit as it waited
        assert_eq!(v.rescan(), None);
        assert_eq!(
            v.pending_text(c, &()).as_deref(),
            Some("one\r\ntwo\r\nthree\r\n"),
            "{name}"
        );
        assert_eq!(
            v.answer_conflict(c, false, &mut ()),
            [Effect::Written(c.into()), Effect::NoteSaved(c.into())],
            "{name}"
        );
        assert_eq!(disk(&dir, "C.md"), "one\r\ntwo\r\nthree\r\n", "{name}");
        assert_eq!(v.note(c).unwrap().eol, Eol::Crlf, "{name}");
    }
}

/// A note with mixed line ends that waits without an edit (a conflict about a file that was
/// only read here) is the file as it was, byte for byte, through a read of the vault: also
/// when the file holds the same text in one style by now. An edit whose file is gone keeps
/// its style as well.
#[test]
fn what_waits_unedited_keeps_its_mixed_line_ends_through_a_rescan() {
    let mixed = "a\r\nb\nc\r\n";
    let (dir, idle) = (
        Dir::new("e-raw-waits", &[("M.md", mixed), ("G.md", "g\r\nh\r\n")]),
        Dir::new("e-raw-waits-idle", &[]),
    );
    let mut v = opened(&dir, &idle);
    let (m, g) = (Path::new("M.md"), Path::new("G.md"));
    v.keep_pending(m);
    let _ = v.add_conflict(m);
    dir.write("M.md", "a\nb\nc\n");
    v.set_text(g, "g\nh\ni\n".into());
    fs::remove_file(dir.0.join(g)).unwrap();
    v.forget_stamps();
    assert_eq!(v.rescan(), None);
    let n = v.note(m).unwrap();
    assert_eq!(
        (n.text.as_str(), n.eol, n.raw.as_deref()),
        ("a\nb\nc\n", Eol::Crlf, Some(mixed))
    );
    assert_eq!(v.pending_text(m, &()).as_deref(), Some(mixed));
    assert_eq!(v.pending_text(g, &()).as_deref(), Some("g\r\nh\r\ni\r\n"));
    let _ = v.answer_conflict(m, false, &mut ());
    assert_eq!(disk(&dir, "M.md"), mixed);
    // the file's version taken: the note is what the file holds, in its style
    v.keep_pending(m);
    dir.write("M.md", "a\nb\nc\n");
    let _ = v.answer_conflict(m, true, &mut ());
    let n = v.note(m).unwrap();
    assert_eq!(
        (n.eol, n.raw.as_deref(), &*n.file_text()),
        (Eol::Lf, None, "a\nb\nc\n")
    );
}
