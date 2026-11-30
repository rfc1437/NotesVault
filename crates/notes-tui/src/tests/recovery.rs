//! The file recovery as it is used: a snapshot against what stands where it would be
//! restored to (a note with other line ends and with what was just typed, a base on disk, a
//! canvas with a change that waits, no file, one that cannot be read, none chosen yet), a
//! long snapshot scrolled to its end, and a snapshot copied to the terminal's clipboard.
//! Each test keeps real snapshots (`Vault::snap_new`), types the keys and reads the screen,
//! the files and what goes to the terminal.
use super::{app, screen, typ};
use crate::app::App;
use crate::editor::base64;
use edtui::clipboard::ClipboardTrait;
use notes_core::command::Command;
use notes_core::test_hooks::BEFORE_VAULT_WRITE;
use notes_core::vault::Docs;
use std::fs;
use std::path::{Path, PathBuf};

/// The file recovery opened on the snapshots of the one file that has any, and drawn: the
/// newest snapshot is on the screen, as it is once the terminal has taken the keys.
fn recover(app: &mut App) {
    typ(app, ":file recovery<Enter><Enter>");
    assert!(app.recovery.as_ref().is_some_and(|r| r.snaps.as_ref().is_some_and(|s| !s.is_empty())), "{}", screen(app));
    screen(app);
}

/// The rows of the screen that mark a line as only in the snapshot or only in the file.
fn marked(app: &App) -> Vec<String> {
    screen(app).lines().filter_map(|l| l.find(['−', '+']).map(|i| l[i..].to_string())).filter(|l| !l.contains("only in")).collect()
}

/// A note whose file has `\r\n` is held with `\n`, its snapshot has the bytes of the file:
/// the two are compared line by line whatever ends them, with what was typed and is not on
/// disk yet. The snapshot stays as it is, and is restored byte for byte.
#[test]
fn a_snapshot_is_compared_with_the_note_whatever_ends_its_lines() {
    let (d, mut app) = app("rec-crlf", &[("Welcome.md", "here\r\nagain\r\nlast\r\n")], 110, 24);
    let was = b"here\r\nagain\r\nlast\r\n";
    let snap = app.core.vault.snap_new(Path::new("Welcome.md"), was).unwrap();
    recover(&mut app);
    typ(&mut app, "D");
    assert_eq!(marked(&app), [""; 0], "the same text: {}", screen(&app));
    assert!(screen(&app).contains("  again"), "{}", screen(&app));
    // typed, not saved: the note as it is held is what a restore replaces
    typ(&mut app, "<Esc>ejAX<Esc>");
    assert_eq!(fs::read(d.vault().join("Welcome.md")).unwrap(), was, "not on disk yet");
    recover(&mut app);
    typ(&mut app, "D");
    assert_eq!(marked(&app), ["− again", "+ againX"], "{}", screen(&app));
    // a snapshot with `\n` against the same note: still only the one line
    fs::remove_file(&snap).unwrap();
    let snap = app.core.vault.snap_new(Path::new("Welcome.md"), b"here\nagain\nlast\n").unwrap();
    typ(&mut app, "<Esc>");
    recover(&mut app);
    typ(&mut app, "D");
    assert_eq!(marked(&app), ["− again", "+ againX"], "{}", screen(&app));
    // shown without its `\r`; kept and restored with every byte
    fs::remove_file(&snap).unwrap();
    let mixed = b"here\r\nagain\nlast\r\n";
    let snap = app.core.vault.snap_new(Path::new("Welcome.md"), mixed).unwrap();
    typ(&mut app, "<Esc>");
    recover(&mut app);
    typ(&mut app, "Dry");
    assert!(app.recovery.is_none(), "{:?}", app.msg.as_ref().map(|m| &m.text));
    assert_eq!(fs::read(d.vault().join("Welcome.md")).unwrap(), mixed);
    assert_eq!(fs::read(&snap).unwrap(), mixed);
}

/// A base is compared with its file, not with nothing; a file that is gone or cannot be
/// read is said to be so, and so is a snapshot of an earlier version before the user chose
/// where it goes.
#[test]
fn a_snapshot_is_compared_with_what_stands_at_its_place() {
    let now = "views:\n  - type: table\n    name: All\n";
    let (d, mut app) = app("rec-kinds", &[("Welcome.md", "w"), ("Library.base", now)], 110, 24);
    let snap = app.core.vault.snap_new(Path::new("Library.base"), b"views:\r\n  - type: table\r\n    name: Old\r\n").unwrap();
    recover(&mut app);
    typ(&mut app, "D");
    assert_eq!(marked(&app), ["−     name: Old", "+     name: All"], "{}", screen(&app));
    // gone: all of the snapshot is what a restore brings
    let file = d.vault().join("Library.base");
    fs::remove_file(&file).unwrap();
    let s = screen(&app);
    assert!(s.contains("“Library.base” is not there now"), "{s}");
    assert_eq!(marked(&app), ["− views:", "−   - type: table", "−     name: Old", "−"], "{s}");
    // no text: nothing is compared, and nothing is said to be only in the snapshot
    fs::write(&file, [b'v', 0xff, 0xfe, b'\n']).unwrap();
    let s = screen(&app);
    assert!(s.contains("“Library.base” cannot be read now") && s.contains("name: Old"), "{s}");
    assert_eq!(marked(&app), [""; 0], "{s}");
    fs::create_dir(d.vault().join("Folder.base")).unwrap();
    // kept by an earlier version under a name of two files: none is compared before one is chosen
    let dests: Vec<PathBuf> = vec!["Library.base".into(), "Welcome.md".into()];
    let entry = notes_core::snapshots::SnapEntry { id: "old".into(), label: "old".into(), dests, legacy: true, dirs: vec![snap.parent().unwrap().to_path_buf()] };
    app.recovery = Some(crate::views::Rec { files: vec![entry], ..Default::default() });
    typ(&mut app, "<Enter>D");
    let s = screen(&app);
    assert!(s.contains("Choose the file to restore to") && s.contains("name: Old"), "{s}");
    assert_eq!(marked(&app), [""; 0], "{s}");
    // chosen (and the question left): compared with that file
    typ(&mut app, "rwelcome<Enter>n");
    assert_eq!(marked(&app), ["− views:", "−   - type: table", "−     name: Old", "−", "+ w"], "{}", screen(&app));
}

/// A canvas whose change waits to be written (its card follows a renamed note, the write
/// failed) is compared as it is held: that is what a restore replaces.
#[test]
fn a_snapshot_is_compared_with_the_canvas_as_it_is_held() {
    let board = r#"{"nodes":[{"type":"file","id":"1","file":"Old.md","x":0,"y":0,"width":70,"height":80}],"edges":[]}"#;
    let (d, mut app) = app("rec-held", &[("Welcome.md", "w"), ("Old.md", "o"), ("Board.canvas", board)], 110, 40);
    BEFORE_VAULT_WRITE.set(Some(|p| {
        if p.file_name().unwrap() == "Board.canvas" {
            BEFORE_VAULT_WRITE.set(None);
            fs::rename(p, p.with_extension("backup")).unwrap();
            fs::create_dir(p).unwrap();
        }
    }));
    app.run(Command::Rename { rel: "Old.md".into(), name: "New".into() });
    assert!(BEFORE_VAULT_WRITE.take().is_none(), "the canvas was not written");
    let file = d.vault().join("Board.canvas");
    fs::remove_dir(&file).unwrap();
    fs::rename(file.with_extension("backup"), &file).unwrap();
    let rel = Path::new("Board.canvas");
    assert!(app.docs.unsaved(rel) || app.core.vault.dirty().contains_key(rel), "the card waits");
    assert!(fs::read_to_string(&file).unwrap().contains("Old.md"), "the file has the old card");
    // a snapshot of the canvas as it was, written as the app writes a canvas
    let held = app.docs.text(rel).unwrap();
    assert!(held.contains("New.md"));
    app.core.vault.snap_new(rel, held.replace("New.md", "Old.md").as_bytes()).unwrap();
    recover(&mut app);
    typ(&mut app, "D");
    let rows = marked(&app);
    assert!(matches!(&rows[..], [gone, added] if gone.starts_with("− ") && gone.contains("Old.md") && added.starts_with("+ ") && added.contains("New.md")), "{rows:?}\n{}", screen(&app));
}

/// A snapshot that is one long paragraph is scrolled by the rows it is shown in, to its
/// end and not past it, as it is and against the note, in whatever size the terminal has.
#[test]
fn a_long_paragraph_is_scrolled_to_its_end() {
    let (_d, mut app) = app("rec-scroll", &[("Welcome.md", "hello")], 90, 22);
    let text = format!("START {}ENDMARK", "word ".repeat(500));
    app.core.vault.snap_new(Path::new("Welcome.md"), text.as_bytes()).unwrap();
    recover(&mut app);
    for diff in [false, true] {
        assert!(screen(&app).contains("START") && !screen(&app).contains("ENDMARK"), "{diff}: {}", screen(&app));
        typ(&mut app, &"<PgDn>".repeat(40));
        let s = screen(&app);
        assert!(s.contains("ENDMARK") && !s.contains("START"), "{diff}: {s}");
        // not scrolled past the end: one page back is one page back
        typ(&mut app, "<PgUp>");
        assert!(!screen(&app).contains("ENDMARK"), "{diff}: {}", screen(&app));
        typ(&mut app, &"<C-e>".repeat(40));
        assert!(screen(&app).contains("ENDMARK"), "{diff}");
        typ(&mut app, &"<C-b>".repeat(40));
        if !diff {
            typ(&mut app, "D");
        }
    }
    // (in the diff the paragraph is a line of the snapshot: every row of it is marked or indented)
    let s = screen(&app);
    assert!(s.contains("− START word"), "{s}");
    // a narrower terminal has more rows of it, a wider one fewer: the end is reached in each
    typ(&mut app, "D");
    app.size = (50, 12);
    typ(&mut app, &"<PgDn>".repeat(400));
    assert!(screen(&app).contains("ENDMARK"), "{}", screen(&app));
    let far = app.recovery.as_ref().unwrap().scroll;
    app.size = (90, 22);
    assert!(screen(&app).contains("ENDMARK"), "what is left is shown: {}", screen(&app));
    typ(&mut app, "<C-y>");
    assert!(app.recovery.as_ref().unwrap().scroll < far - 20 && !screen(&app).contains("ENDMARK"), "a row up from where it is shown: {}", screen(&app));
    // all of it fits: nothing scrolls
    app.size = (200, 60);
    typ(&mut app, "<PgDn><PgDn>");
    let s = screen(&app);
    assert!(s.contains("START") && s.contains("ENDMARK") && app.recovery.as_ref().unwrap().scroll == 0, "{s}");
}

/// A snapshot of more lines than a terminal's row number holds is scrolled to its last one.
#[test]
fn a_very_long_snapshot_is_scrolled_to_its_last_line() {
    let (_d, mut app) = app("rec-long", &[("Welcome.md", "hello")], 90, 42);
    let text: String = (0..70_000).map(|i| format!("L{i}\n")).collect();
    app.core.vault.snap_new(Path::new("Welcome.md"), text.as_bytes()).unwrap();
    recover(&mut app);
    for _ in 0..70_000 / 30 {
        typ(&mut app, "<C-f>");
    }
    let s = screen(&app);
    assert!(s.contains("L69999") && s.contains("L69990") && !s.contains("L4"), "{s}");
    typ(&mut app, "<C-y>");
    let s = screen(&app);
    assert!(s.contains("L69998") && !s.contains("L69999 "), "{s}");
}

/// `y` copies the snapshot as it is: the terminal gets its bytes, also where it begins with
/// a line break (which a yank of whole lines begins with in the register, and sends last)
/// and where its lines end with `\r\n`. The snapshot keeps them; what `p` would put into a
/// note has `\n` alone, and is characters. A yank of a line is whole lines, as it was.
#[test]
fn a_snapshot_is_copied_byte_for_byte() {
    let (_d, mut app) = app("rec-copy", &[("Welcome.md", "# Welcome\nbody\n")], 90, 22);
    let text = "\nTitle\r\n\ttext\n";
    let snap = app.core.vault.snap_new(Path::new("Welcome.md"), text.as_bytes()).unwrap();
    recover(&mut app);
    typ(&mut app, "y");
    assert_eq!(app.clip.take_out(), [format!("\x1b]52;c;{}\x07", base64(text.as_bytes()))]);
    assert!(app.msg.as_ref().is_some_and(|m| m.text.contains("Copied")));
    assert_eq!((app.clip.clone().get_text().as_str(), app.clip.clone().charwise()), ("\nTitle\n\ttext\n", true), "what a put takes of the register");
    assert_eq!(fs::read(&snap).unwrap(), text.as_bytes());
    // a yank of a line in the editor is as it was: the line break last
    typ(&mut app, "<Esc>eyy");
    assert_eq!(app.clip.take_out(), [format!("\x1b]52;c;{}\x07", base64(b"# Welcome\n"))]);
    assert_eq!((app.clip.clone().get_text().as_str(), app.clip.clone().charwise()), ("\n# Welcome", false));
}

/// The text the note of `rel` holds, and the buffer of the editor shown.
fn held(app: &App, rel: &str) -> (String, String) {
    let buffer = crate::editor::text_of(&app.editor().expect("an editor").state.borrow().lines);
    (app.core.vault.note(Path::new(rel)).unwrap().text.clone(), buffer)
}

/// A snapshot copied is put into a note as the characters it is, also where it begins with
/// a line break: `p` after the cursor's char, `P` before it, with a count, again by `.`,
/// undone by `u`; no `\r` comes into the buffer with it, and the note is written with the
/// line ends of its own file. A line yanked afterwards is put as a line, whole lines the
/// terminal pastes go below the cursor's line (with the snapshot still copied before), and
/// the snapshot and what the terminal got of it keep every byte.
#[test]
fn a_copied_snapshot_is_put_as_characters_and_a_yanked_line_as_a_line() {
    let (d, mut app) = app("rec-put", &[("Welcome.md", "abcd\r\nsecond\r\n")], 90, 22);
    let (note, text) = (d.vault().join("Welcome.md"), "\nTitle\r\nmore");
    let snap = app.core.vault.snap_new(Path::new("Welcome.md"), text.as_bytes()).unwrap();
    recover(&mut app);
    typ(&mut app, "y<Esc>e");
    assert_eq!(app.clip.take_out(), [format!("\x1b]52;c;{}\x07", base64(text.as_bytes()))], "to the terminal byte for byte");
    let both = |text: &str| (text.to_string(), text.to_string());
    typ(&mut app, "p");
    assert_eq!(held(&app, "Welcome.md"), both("a\nTitle\nmorebcd\nsecond\n"), "after the cursor's char, the line break with it");
    typ(&mut app, "u");
    assert_eq!(held(&app, "Welcome.md"), both("abcd\nsecond\n"));
    typ(&mut app, "gg0.");
    assert_eq!(held(&app, "Welcome.md"), both("a\nTitle\nmorebcd\nsecond\n"), "`.` puts the same characters");
    typ(&mut app, "ugg0P");
    assert_eq!(held(&app, "Welcome.md"), both("\nTitle\nmoreabcd\nsecond\n"), "before the cursor");
    typ(&mut app, "ugg02p");
    assert_eq!(held(&app, "Welcome.md"), both("a\nTitle\nmore\nTitle\nmorebcd\nsecond\n"), "twice");
    typ(&mut app, "ugg0p<C-s>");
    assert_eq!(fs::read(&note).unwrap(), b"a\r\nTitle\r\nmorebcd\r\nsecond\r\n", "written with the line ends of the note");
    assert_eq!(fs::read(&snap).unwrap(), text.as_bytes(), "the snapshot is as it was");
    assert!(app.clip.take_out().is_empty(), "a put sends nothing");
    // a line yanked is whole lines to `p` and `P`, as ever
    typ(&mut app, "ggyyp");
    assert_eq!(held(&app, "Welcome.md"), both("a\na\nTitle\nmorebcd\nsecond\n"));
    typ(&mut app, "GP");
    assert_eq!(held(&app, "Welcome.md").0, "a\na\nTitle\nmorebcd\nsecond\na\n");
    assert_eq!(app.clip.take_out(), [format!("\x1b]52;c;{}\x07", base64(b"a\n"))]);
    // copied again, and then whole lines pasted by the terminal: below the cursor's line,
    // and what `p` puts from then on
    typ(&mut app, "uu<C-s><Esc>");
    recover(&mut app);
    typ(&mut app, "y<Esc>egg");
    app.paste("\nX\r\nY".into());
    assert_eq!(held(&app, "Welcome.md"), both("a\nX\nY\nTitle\nmorebcd\nsecond\n"));
    typ(&mut app, "Gp");
    assert_eq!(held(&app, "Welcome.md"), both("a\nX\nY\nTitle\nmorebcd\nsecond\n\nX\nY"));
    // a link copied is characters as well
    typ(&mut app, "uu<Esc>:copy notesvault url<Enter>");
    let uri = app.clip.clone().get_text();
    assert!(uri.starts_with("notesvault://") && app.clip.clone().charwise(), "{uri}");
    typ(&mut app, "egg0P");
    assert_eq!(held(&app, "Welcome.md").0, format!("{uri}a\nTitle\nmorebcd\nsecond\n"));
}

/// The snapshot as `fs::write` leaves it, same length, and with its file's time put back: a
/// change its metadata does not tell (a file system that keeps coarse times).
fn replace_unseen(snap: &Path, text: &[u8]) {
    let m = fs::metadata(snap).unwrap();
    fs::write(snap, text).unwrap();
    fs::File::options().write(true).open(snap).unwrap().set_modified(m.modified().unwrap()).unwrap();
}

/// What is restored is what the user saw when asked: a snapshot that holds other bytes by the
/// time of the yes (the same length, its time even put back), or that is gone, restores
/// nothing, says so and is shown again; once looked at again it is restored as it is now.
#[test]
fn a_snapshot_that_changed_while_asked_is_not_restored_unseen() {
    let (d, mut app) = app("rec-swap", &[("Welcome.md", "mine\n")], 90, 22);
    let note = d.vault().join("Welcome.md");
    let snap = app.core.vault.snap_new(Path::new("Welcome.md"), b"aaaa\n").unwrap();
    recover(&mut app);
    assert!(screen(&app).contains("aaaa"));
    typ(&mut app, "r");
    assert!(screen(&app).contains("Restore"), "asked: {}", screen(&app));
    replace_unseen(&snap, b"bbbb\n");
    typ(&mut app, "y");
    assert_eq!(fs::read(&note).unwrap(), b"mine\n", "nothing unseen is written");
    assert!(app.msg.as_ref().is_some_and(|m| m.text.contains("changed since it was shown")), "{:?}", app.msg);
    let s = screen(&app);
    assert!(s.contains("bbbb") && !s.contains("aaaa"), "shown again as it is: {s}");
    // looked at, asked again: restored as shown, and copied as shown
    typ(&mut app, "y");
    assert_eq!(app.clip.take_out(), [format!("\x1b]52;c;{}\x07", base64(b"bbbb\n"))]);
    typ(&mut app, "ry");
    assert_eq!(fs::read(&note).unwrap(), b"bbbb\n", "{:?}", app.msg);
    // asked about one that is gone by the yes: nothing written, and said why
    fs::write(&note, "mine\n").unwrap();
    recover(&mut app);
    screen(&app);
    typ(&mut app, "r");
    fs::remove_file(&snap).unwrap();
    typ(&mut app, "y");
    assert_eq!(fs::read(&note).unwrap(), b"mine\n");
    assert!(app.msg.as_ref().is_some_and(|m| m.text.contains("could not be read")), "{:?}", app.msg);
    assert!(screen(&app).contains("could not be read"), "{}", screen(&app));
    // there again with other bytes: shown, then restored as shown
    fs::write(&snap, b"cccc\n").unwrap();
    assert!(screen(&app).contains("cccc"), "{}", screen(&app));
    typ(&mut app, "ry");
    assert_eq!(fs::read(&note).unwrap(), b"cccc\n", "{:?}", app.msg);
    // replaced after it was drawn and before it is asked about: shown again, not asked
    fs::write(&note, "mine\n").unwrap();
    recover(&mut app);
    screen(&app);
    fs::write(&snap, b"dddd\n").unwrap();
    typ(&mut app, "r");
    assert!(app.overlay.is_none() && app.msg.as_ref().is_some_and(|m| m.text.contains("changed since")), "{:?}", app.msg);
    assert!(screen(&app).contains("dddd"));
    typ(&mut app, "ry");
    assert_eq!(fs::read(&note).unwrap(), b"dddd\n", "{:?}", app.msg);
}

/// Two snapshots of `Welcome.md` (`older`, then `newer`), the file recovery open on them
/// and drawn: the newer one is selected and on the screen.
fn two_snapshots(name: &str, w: u16, h: u16) -> (super::Dir, App, PathBuf, [PathBuf; 2]) {
    let (d, mut app) = app(name, &[("Welcome.md", "mine\n")], w, h);
    let rel = Path::new("Welcome.md");
    notes_core::test_hooks::SNAP_SECOND.set(Some(1_000));
    let older = app.core.vault.snap_new(rel, b"older text\n").unwrap();
    notes_core::test_hooks::SNAP_SECOND.set(Some(2_000));
    let newer = app.core.vault.snap_new(rel, b"newer text\n").unwrap();
    notes_core::test_hooks::SNAP_SECOND.set(None);
    recover(&mut app);
    let s = screen(&app);
    assert!(s.contains("newer text") && !s.contains("older text"), "{s}");
    let note = d.vault().join("Welcome.md");
    (d, app, note, [older, newer])
}

/// Nothing was restored or asked, the note is as it was, and the user is told to look first.
#[track_caller]
fn refused_unseen(app: &App, note: &Path) {
    assert_eq!(fs::read(note).unwrap(), b"mine\n", "{:?}", app.msg);
    assert!(app.overlay.is_none() && app.recovery.is_some(), "{:?}", app.msg);
    assert!(app.msg.as_ref().is_some_and(|m| m.text.contains("is not shown yet")), "{:?}", app.msg);
}

/// The keys of one turn come before the frame that would show what they select: a snapshot
/// selected and restored (or scrolled, or looked at against the note, and then restored)
/// without a frame in between was never on the screen, and is neither asked about nor
/// written, nor copied. Once it is drawn, it is restored as shown.
#[test]
fn a_snapshot_selected_and_confirmed_in_one_turn_is_not_restored_unseen() {
    for keys in ["jry", "j<PgDn>ry", "j<C-e><C-d>Dry", "jkjry", "G<PgDn><PgUp>ry", "hl<Enter>jry"] {
        let (_d, mut app, note, _) = two_snapshots("rec-queued", 90, 22);
        typ(&mut app, keys);
        refused_unseen(&app, &note);
        // (the `y` that followed was the copy's: nothing unseen went to the terminal either)
        assert!(app.clip.take_out().is_empty(), "{keys}");
        let s = screen(&app);
        assert!(s.contains("older text") && !s.contains("newer text"), "{keys}: {s}");
        typ(&mut app, "ry");
        assert_eq!(fs::read(&note).unwrap(), b"older text\n", "{keys}: {:?}", app.msg);
    }
    // back on the one that is on the screen: that one was seen, whatever was selected between
    let (_d, mut app, note, _) = two_snapshots("rec-queued-back", 90, 22);
    typ(&mut app, "jk<PgDn>Dry");
    assert_eq!(fs::read(&note).unwrap(), b"newer text\n", "{:?}", app.msg);
    // `y` alone: what is on the screen is copied, what is only selected is not
    let (_d, mut app, _, _) = two_snapshots("rec-queued-copy", 90, 22);
    typ(&mut app, "y");
    assert_eq!(app.clip.take_out(), [format!("\x1b]52;c;{}\x07", base64(b"newer text\n"))]);
    typ(&mut app, "jy");
    assert!(app.clip.take_out().is_empty() && app.msg.as_ref().is_some_and(|m| m.text.contains("nothing was copied")), "{:?}", app.msg);
    screen(&app);
    typ(&mut app, "y");
    assert_eq!(app.clip.take_out(), [format!("\x1b]52;c;{}\x07", base64(b"older text\n"))]);
}

/// A frame that shows nothing of the snapshot does not count as one that showed it: the
/// terminal too small for anything, a sidebar in the note's place (a narrow terminal, the
/// focus in the sidebar), the command palette or the help over it. What was selected
/// meanwhile is not restored before it is on the screen.
#[test]
fn a_frame_that_does_not_show_the_snapshot_is_not_a_look_at_it() {
    // too small: "Terminal too small" is all there is
    let (_d, mut app, note, _) = two_snapshots("rec-hidden", 90, 22);
    typ(&mut app, "j");
    app.size = (crate::draw::MIN_W - 1, 22);
    let s = screen(&app);
    assert!(s.contains("too small") && !s.contains("older text"), "{s}");
    typ(&mut app, "ry");
    refused_unseen(&app, &note);
    app.size = (90, 22);
    assert!(screen(&app).contains("older text"));
    typ(&mut app, "ry");
    assert_eq!(fs::read(&note).unwrap(), b"older text\n", "{:?}", app.msg);
    // opened and confirmed blind, on a terminal too small from the start
    let (_d, mut app) = super::app("rec-hidden-blind", &[("Welcome.md", "mine\n")], crate::draw::MIN_W - 1, 4);
    app.core.vault.snap_new(Path::new("Welcome.md"), b"blind\n").unwrap();
    typ(&mut app, ":file recovery<Enter><Enter>");
    screen(&app);
    typ(&mut app, "ry");
    refused_unseen(&app, &_d.vault().join("Welcome.md"));
    // a sidebar where the note would be: the files are drawn, the file recovery is not
    let (_d, mut app, note, _) = two_snapshots("rec-hidden-side", 50, 22);
    typ(&mut app, "j");
    app.focus = crate::app::Focus::Tree;
    let s = screen(&app);
    assert!(app.areas().is_some_and(|a| a.main_hidden) && !s.contains("older text") && !s.contains("File recovery"), "{s}");
    app.focus = crate::app::Focus::Main;
    typ(&mut app, "ry");
    refused_unseen(&app, &note);
    assert!(screen(&app).contains("older text"));
    typ(&mut app, "ry");
    assert_eq!(fs::read(&note).unwrap(), b"older text\n", "{:?}", app.msg);
    // the palette over it, then the help
    for over in [":", "?"] {
        let (_d, mut app, note, _) = two_snapshots("rec-hidden-over", 90, 22);
        typ(&mut app, &format!("j{over}"));
        assert!(app.overlay.is_some());
        screen(&app);
        typ(&mut app, "<Esc>ry");
        refused_unseen(&app, &note);
        assert!(screen(&app).contains("older text"));
        typ(&mut app, "ry");
        assert_eq!(fs::read(&note).unwrap(), b"older text\n", "{over}: {:?}", app.msg);
    }
}

/// The snapshot on the screen is written over by another program, or removed, and then keys
/// come in one turn that read it again before `r` (a scroll, the changes against the note):
/// the text read for them was never drawn. Nothing is asked and nothing written, whatever
/// the file's metadata says (another length; the same length and time); it is shown as it
/// is now, and restored as shown then. What `y` copies meanwhile is what the screen shows.
#[test]
fn a_snapshot_read_again_for_a_key_is_not_restored_before_it_is_drawn() {
    for (keys, same_stamp) in [("<PgDn>r", false), ("Dr", false), ("<C-e>D<C-y>r", true), ("r", true), ("r", false)] {
        let (_d, mut app, note, [_, newer]) = two_snapshots("rec-reread", 90, 22);
        if same_stamp { replace_unseen(&newer, b"other text\n") } else { fs::write(&newer, b"unseen replacement\n").unwrap() }
        typ(&mut app, keys);
        assert!(app.overlay.is_none() && app.msg.as_ref().is_some_and(|m| m.text.contains("changed since it was shown")), "{keys}: {:?}", app.msg);
        // (the `y` that came with it is the copy's: what was on the screen is no more, and
        // what is there now was not on it yet)
        typ(&mut app, "y");
        assert_eq!(fs::read(&note).unwrap(), b"mine\n", "{keys}");
        assert!(app.clip.take_out().is_empty(), "{keys}");
        let now = if same_stamp { "other text" } else { "unseen replacement" };
        assert!(screen(&app).contains(now), "{keys}: {}", screen(&app));
        typ(&mut app, "ry");
        assert_eq!(fs::read_to_string(&note).unwrap(), format!("{now}\n"), "{keys}: {:?}", app.msg);
    }
    // copied while the screen still shows what it was: that, not what was read for the scroll
    let (_d, mut app, _, [_, newer]) = two_snapshots("rec-reread-copy", 90, 22);
    fs::write(&newer, b"unseen replacement\n").unwrap();
    typ(&mut app, "<PgDn>y");
    assert_eq!(app.clip.take_out(), [format!("\x1b]52;c;{}\x07", base64(b"newer text\n"))]);
    // removed, and scrolled: said, nothing asked; the question left open is answered by nothing
    let (_d, mut app, note, [_, newer]) = two_snapshots("rec-reread-gone", 90, 22);
    fs::remove_file(&newer).unwrap();
    typ(&mut app, "<PgDn>r");
    assert!(app.overlay.is_none() && app.msg.as_ref().is_some_and(|m| m.text.contains("could not be read")), "{:?}", app.msg);
    assert!(screen(&app).contains("could not be read"));
    typ(&mut app, "ry");
    assert_eq!(fs::read(&note).unwrap(), b"mine\n", "one that cannot be read restores nothing");
    assert!(app.overlay.is_none() && app.clip.take_out().is_empty(), "nor is anything of it copied: {:?}", app.msg);
}

/// Snapshots an earlier version kept under a name of two files: the one on the screen is
/// restored where the user says (the picker, then the question that names the file), also
/// to the other file afterwards; one selected and not drawn yet is not offered a place.
#[test]
fn an_earlier_versions_snapshot_goes_where_the_user_says_once_it_was_shown() {
    let (d, mut app, note, [older, _]) = two_snapshots("rec-legacy", 100, 22);
    fs::write(d.vault().join("Other.md"), "theirs\n").unwrap();
    let dests: Vec<PathBuf> = vec!["Welcome.md".into(), "Other.md".into()];
    let entry = notes_core::snapshots::SnapEntry { id: "old".into(), label: "old".into(), dests, legacy: true, dirs: vec![older.parent().unwrap().to_path_buf()] };
    let legacy = |app: &mut App| {
        app.recovery = Some(crate::views::Rec { files: vec![entry.clone()], ..Default::default() });
        typ(app, "<Enter>");
    };
    // not drawn under this entry yet: no place is asked for, and none after a selection
    legacy(&mut app);
    for keys in ["r", "jr"] {
        typ(&mut app, keys);
        refused_unseen(&app, &note);
    }
    // drawn: the picker, the file chosen, the question, yes
    let s = screen(&app);
    assert!(s.contains("older text") && s.contains("Choose a file"), "{s}");
    typ(&mut app, "rother<Enter>");
    assert!(matches!(&app.overlay, Some(crate::app::Overlay::Ask(crate::app::Question::Restore { rel, .. })) if rel == Path::new("Other.md")), "{:?}", app.msg);
    screen(&app);
    typ(&mut app, "y");
    assert_eq!((fs::read(d.vault().join("Other.md")).unwrap(), fs::read(&note).unwrap()), (b"older text\n".to_vec(), b"mine\n".to_vec()), "{:?}", app.msg);
    // the other file, chosen after the first was (the question left once): by the picker again
    legacy(&mut app);
    assert!(screen(&app).contains("newer text"));
    typ(&mut app, "rother<Enter>n");
    assert!(app.overlay.is_none() && app.recovery.as_ref().unwrap().dest.as_deref() == Some(Path::new("Other.md")));
    assert!(screen(&app).contains("Restore to Other.md"), "{}", screen(&app));
    // (with a place chosen `r` asks at once; another one is not taken without the picker)
    typ(&mut app, "ry");
    assert_eq!(fs::read(d.vault().join("Other.md")).unwrap(), b"newer text\n", "{:?}", app.msg);
    // written over unseen between the picker and the yes: nothing goes to the file chosen
    fs::write(&note, "mine\n").unwrap();
    legacy(&mut app);
    assert!(screen(&app).contains("newer text"));
    typ(&mut app, "rwelcome<Enter>");
    assert!(app.overlay.is_some());
    let newer = older.with_file_name("2000.md");
    replace_unseen(&newer, b"other text\n");
    typ(&mut app, "y");
    assert_eq!(fs::read(&note).unwrap(), b"mine\n");
    assert!(app.msg.as_ref().is_some_and(|m| m.text.contains("changed since it was shown")), "{:?}", app.msg);
}

/// Scrolling what changed against a long base reads neither the base nor the snapshot
/// again; a change of the base on disk, of the note held, of the width is shown.
#[test]
fn scrolling_the_changes_reads_nothing_again() {
    let lines = |tag: &str| -> String { (0..5000).map(|i| format!("  - row{i}{tag}\n")).collect() };
    let base = format!("views:\n{}", lines(""));
    let (d, mut app) = app("rec-cache", &[("Welcome.md", "hello\n"), ("Library.base", &base)], 110, 24);
    app.core.vault.snap_new(Path::new("Library.base"), format!("views:\n{}", lines("x")).as_bytes()).unwrap();
    recover(&mut app);
    typ(&mut app, "D");
    assert!(screen(&app).contains("+ only in the file now"), "{}", screen(&app));
    let reads = || crate::views::READS.with(|r| r.replace(0));
    reads();
    for _ in 0..5 {
        typ(&mut app, "<PgDn><C-e><C-d>");
        screen(&app);
    }
    assert_eq!(reads(), 0, "scrolled from what was read");
    // changed on disk (another length): read once again, and shown
    fs::write(d.vault().join("Library.base"), "views:\n  - changed\n").unwrap();
    for _ in 0..5 {
        typ(&mut app, &"<PgDn>".repeat(100));
        screen(&app);
    }
    assert!(screen(&app).contains("+   - changed"), "{}", screen(&app));
    assert_eq!(reads(), 1);
    app.size = (100, 24);
    screen(&app);
    screen(&app);
    assert_eq!(reads(), 1, "another width: made once more");
    // a note: what was just typed is shown, read once for it
    typ(&mut app, "<Esc>");
    app.core.vault.snap_new(Path::new("Welcome.md"), b"hello\n").unwrap();
    typ(&mut app, "<Esc>eAX<Esc>");
    typ(&mut app, ":file recovery<Enter>");
    let at = app.recovery.as_ref().unwrap().files.iter().position(|e| e.dests == [PathBuf::from("Welcome.md")]).unwrap();
    app.recovery.as_mut().unwrap().file = at;
    typ(&mut app, "<Enter>D");
    assert_eq!(marked(&app), ["− hello", "+ helloX"], "{}", screen(&app));
    reads();
    typ(&mut app, "<C-e><C-y>");
    screen(&app);
    assert_eq!(reads(), 0);
}

/// A row is broken between characters as they are seen: an emoji of several joined is
/// never cut, wherever the row ends, as the rest of the app wraps.
#[test]
fn a_narrow_pane_keeps_joined_emoji_whole() {
    let family = "👨\u{200d}👩\u{200d}👧\u{200d}👦";
    let text: String = (0..40).map(|i| format!("{}{family}", "x".repeat(i % 7))).collect();
    let (_d, mut app) = app("rec-emoji", &[("Welcome.md", "hello")], 60, 30);
    app.core.vault.snap_new(Path::new("Welcome.md"), text.as_bytes()).unwrap();
    recover(&mut app);
    for w in 40..60 {
        app.size = (w, 30);
        let s = screen(&app);
        let whole = s.matches(family).count();
        assert!(whole > 3 && s.matches('👨').count() == whole && s.matches('👦').count() == whole, "{w}: {s}");
    }
}

#[test]
fn independent_review_literal_copy_into_open_note() {
    let (d, mut app) = app("audit-literal", &[("Welcome.md", "abcd")], 90, 22);
    app.core
        .vault
        .snap_new(Path::new("Welcome.md"), b"\nTitle")
        .unwrap();
    recover(&mut app);
    typ(&mut app, "y<Esc>ep<C-s>");
    assert_eq!(
        fs::read_to_string(d.vault().join("Welcome.md")).unwrap(),
        "a\nTitlebcd"
    );
}

#[test]
fn independent_review_scroll_before_restore_in_same_turn() {
    let (d, mut app) = app("audit-restore", &[("Welcome.md", "original")], 90, 22);
    let snap = app
        .core
        .vault
        .snap_new(Path::new("Welcome.md"), b"shown")
        .unwrap();
    recover(&mut app);
    assert!(screen(&app).contains("shown"));
    fs::write(snap, b"unseen replacement").unwrap();
    typ(&mut app, "<PgDn>ry");
    assert_eq!(
        fs::read_to_string(d.vault().join("Welcome.md")).unwrap(),
        "original"
    );
}

#[test]
fn independent_review_long_path_recovery_remains_discoverable() {
    let rel = PathBuf::from("a".repeat(160)).join(format!("{}.md", "b".repeat(120)));
    let rels = rel.to_str().unwrap();
    let (_d, app) = app("audit-manifest", &[(rels, "my note")], 90, 22);
    let vault = &app.core.vault;
    let dir = vault.snap_dir(&rel).unwrap();
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("path"), b"wrong-path").unwrap();
    let made = vault.snap_new(&rel, b"only recovery copy");
    let listed = vault.snapshot_files();
    assert!(
        made.is_none() || listed.iter().any(|e| e.dests.contains(&rel)),
        "reported a good copy at {made:?}, picker entries {listed:?}"
    );
}

#[test]
fn supervisor_a_legend_alone_does_not_authorize_restore() {
    let (d, mut app) = app("rec-legend-only", &[("Welcome.md", "original")], 46, 7);
    app.left = false;
    app.right = false;
    app.core.vault.snap_new(Path::new("Welcome.md"), b"UNSEENSNAPSHOT").unwrap();
    typ(&mut app, ":file recovery<Enter><Enter>D");
    let display = screen(&app);
    assert!(!display.contains("UNSEENSNAPSHOT"), "{display}");
    assert!(display.contains("only in"), "{display}");
    typ(&mut app, "ry");
    assert_eq!(fs::read_to_string(d.vault().join("Welcome.md")).unwrap(), "original", "{display}");
}

#[cfg(unix)]
#[test]
fn supervisor_backup_folder_that_recovery_cannot_list() {
    use std::os::unix::fs::PermissionsExt;
    let rel = Path::new("Sub/Welcome.md");
    let (d, mut app) = app("rec-no-list", &[("Sub/Welcome.md", "original")], 90, 22);
    app.run(Command::Open { rel: rel.into(), new_tab: false });
    typ(&mut app, "eA edit<Esc>");
    let sub = d.vault().join("Sub");
    fs::rename(&sub, d.vault().join("moved")).unwrap();
    fs::write(&sub, "busy").unwrap();
    let folder = app.core.vault.snap_dir(rel).unwrap();
    fs::create_dir_all(&folder).unwrap();
    let mode = fs::metadata(&folder).unwrap().permissions();
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o300)).unwrap();
    let can_list = fs::read_dir(&folder).is_ok();
    let (kept, copies, _) = app.core.vault.copy_pending(&app.docs, &[]);
    let shown = app.core.vault.snapshots(rel);
    fs::set_permissions(&folder, mode).unwrap();
    assert!(!kept || (can_list && copies.iter().all(|c| shown.iter().any(|s| s.path == c.at))), "kept={kept}, listed={}, copies={copies:?}", shown.len());
}

/// The file recovery in a terminal of 46×7 with no sidebar: its pane for the snapshot has
/// two rows. `text` is the newest snapshot of `Welcome.md` (which holds `now`); opened by
/// keys that came in one turn, nothing drawn yet.
fn short_pane(name: &str, now: &str, text: &[u8]) -> (super::Dir, App, PathBuf, PathBuf) {
    let (d, mut app) = app(name, &[("Welcome.md", now)], 46, 7);
    (app.left, app.right) = (false, false);
    let snap = app.core.vault.snap_new(Path::new("Welcome.md"), text).unwrap();
    typ(&mut app, ":file recovery<Enter><Enter>");
    assert_eq!(crate::draw::recovery_panes(app.areas().unwrap().main).1.height, 2, "a pane of two rows");
    let note = d.vault().join("Welcome.md");
    (d, app, note, snap)
}

/// Neither asked nor written nor copied: the note holds `was`, and the user is told to look.
#[track_caller]
fn refused_in_a_short_pane(app: &mut App, note: &Path, was: &str) {
    let s = screen(app);
    typ(app, "ry");
    assert_eq!(fs::read_to_string(note).unwrap(), was, "{s}");
    assert!(app.overlay.is_none() && app.recovery.is_some(), "{s}");
    assert!(app.msg.as_ref().is_some_and(|m| m.text.contains("nothing was copied")), "{:?}\n{s}", app.msg);
    assert!(app.clip.take_out().is_empty(), "{s}");
    typ(app, "r");
    assert!(app.overlay.is_none() && app.msg.as_ref().is_some_and(|m| m.text.contains("is not shown yet, so nothing was changed")), "{:?}\n{s}", app.msg);
}

/// A pane of two rows that the legend of the changes fills shows nothing of the snapshot:
/// `r` and `y` take nothing of it, though rows were drawn where it would be. Once a row of
/// the snapshot is on the screen (scrolled to, or in a terminal with more room), it is
/// copied and restored as shown.
#[test]
fn a_short_pane_that_shows_only_the_legend_is_no_look_at_the_snapshot() {
    for recover_by in ["<C-e>", "<PgDn>", "resize", "D"] {
        let (_d, mut app, note, _) = short_pane("rec-short-legend", "original", b"UNSEENSNAPSHOT");
        typ(&mut app, "D");
        let s = screen(&app);
        assert!(s.contains("only in the snapshot") && s.contains("only in the note now") && !s.contains("UNSEENSNAPSHOT") && !s.contains("original"), "{s}");
        refused_in_a_short_pane(&mut app, &note, "original");
        // (a frame more of the same changes nothing)
        refused_in_a_short_pane(&mut app, &note, "original");
        match recover_by {
            "resize" => app.size = (90, 22),
            keys => typ(&mut app, keys),
        }
        let s = screen(&app);
        assert!(s.contains("UNSEENSNAPSHOT"), "{recover_by}: {s}");
        typ(&mut app, "y");
        assert_eq!(app.clip.take_out(), [format!("\x1b]52;c;{}\x07", base64(b"UNSEENSNAPSHOT"))], "{recover_by}");
        typ(&mut app, "ry");
        assert_eq!(fs::read_to_string(&note).unwrap(), "UNSEENSNAPSHOT", "{recover_by}: {:?}\n{s}", app.msg);
    }
}

/// Lines only the file has are not the snapshot's, nor is what is said about the place it
/// would go to: a pane full of either is no look at it. A line both have, or one only the
/// snapshot has, is.
#[test]
fn rows_that_are_not_the_snapshots_do_not_stand_for_it() {
    let (_d, mut app, note, _) = short_pane("rec-short-markers", "original", b"\n\nSECRET");
    typ(&mut app, "D<C-e><C-e>");
    let s = screen(&app);
    assert!(s.contains('−') && !s.contains("SECRET") && !s.contains("only in"), "{s}");
    refused_in_a_short_pane(&mut app, &note, "original");
    // only in the note: the first rows of the changes below the legend
    let (_d, mut app, note, _) = short_pane("rec-short-added", "n1\nn2\nn3\nn4\nSNAPLINE", b"SNAPLINE");
    typ(&mut app, "D<C-e><C-e>");
    let s = screen(&app);
    assert!(s.contains("+ n1") && s.contains("+ n2") && !s.contains("SNAPLINE") && !s.contains("only in"), "{s}");
    refused_in_a_short_pane(&mut app, &note, "n1\nn2\nn3\nn4\nSNAPLINE");
    typ(&mut app, "<C-e><C-e>");
    let s = screen(&app);
    assert!(s.contains("+ n3") && s.contains("+ n4") && !s.contains("SNAPLINE"), "{s}");
    refused_in_a_short_pane(&mut app, &note, "n1\nn2\nn3\nn4\nSNAPLINE");
    // the line both have comes into sight: that is the snapshot's
    typ(&mut app, "<C-e>");
    let s = screen(&app);
    assert!(s.contains("+ n4") && s.contains("  SNAPLINE"), "{s}");
    typ(&mut app, "ry");
    assert_eq!(fs::read_to_string(&note).unwrap(), "SNAPLINE", "{:?}\n{s}", app.msg);
    // the file is gone (a base: nothing of it is held): what is said of that fills the pane,
    // then the snapshot's lines do
    let (d, mut app) = super::app("rec-short-missing", &[("Welcome.md", "w"), ("Library.base", "views: []\n")], 46, 7);
    (app.left, app.right) = (false, false);
    app.core.vault.snap_new(Path::new("Library.base"), b"UNSEENSNAPSHOT").unwrap();
    let note = d.vault().join("Library.base");
    fs::remove_file(&note).unwrap();
    typ(&mut app, ":file recovery<Enter><Enter>D");
    let s = screen(&app);
    assert!(s.contains("“Library.base” is not") && !s.contains("UNSEENSNAPSHOT"), "{s}");
    typ(&mut app, "ry");
    assert!(!note.exists() && app.overlay.is_none() && app.clip.take_out().is_empty(), "{:?}\n{s}", app.msg);
    assert!(app.msg.as_ref().is_some_and(|m| m.text.contains("nothing was copied")), "{:?}", app.msg);
    typ(&mut app, &"<C-e>".repeat(9));
    let s = screen(&app);
    assert!(s.contains("− UNSEENSNAPSHOT"), "{s}");
    typ(&mut app, "ry");
    assert_eq!(fs::read_to_string(&note).unwrap(), "UNSEENSNAPSHOT", "{:?}\n{s}", app.msg);
    // an earlier version's entry: the words about it fill the pane before the snapshot does
    let (d, mut app, note, snap) = short_pane("rec-short-legacy", "original", b"UNSEENSNAPSHOT");
    fs::write(d.vault().join("Other.md"), "theirs").unwrap();
    let dests: Vec<PathBuf> = vec!["Welcome.md".into(), "Other.md".into()];
    let entry = notes_core::snapshots::SnapEntry { id: "old".into(), label: "old".into(), dests, legacy: true, dirs: vec![snap.parent().unwrap().to_path_buf()] };
    app.recovery = Some(crate::views::Rec { files: vec![entry], ..Default::default() });
    typ(&mut app, "<Enter>");
    let s = screen(&app);
    assert!(s.contains("An earlier version") && !s.contains("UNSEENSNAPSHOT"), "{s}");
    refused_in_a_short_pane(&mut app, &note, "original");
    typ(&mut app, &"<C-e>".repeat(40));
    let s = screen(&app);
    assert!(s.contains("UNSEENSNAPSHOT"), "{s}");
    typ(&mut app, "rother<Enter>");
    assert!(matches!(&app.overlay, Some(crate::app::Overlay::Ask(crate::app::Question::Restore { rel, .. })) if rel == Path::new("Other.md")), "{:?}\n{s}", app.msg);
    typ(&mut app, "y");
    assert_eq!((fs::read_to_string(d.vault().join("Other.md")).unwrap(), fs::read_to_string(&note).unwrap()), ("UNSEENSNAPSHOT".into(), "original".into()), "{:?}", app.msg);
}

/// What a frame showed of the snapshot stays seen while frames after it show only what is
/// said about that same snapshot (the legend of its changes, in a pane of two rows): it is
/// restored as it was shown. Not so once the file holds other bytes: that is said, and the
/// other text is restored only after a row of it was on the screen.
#[test]
fn a_look_at_the_snapshot_holds_while_only_its_legend_is_shown_after_it() {
    let (_d, mut app, note, _) = short_pane("rec-short-prior", "original", b"SHOWNSNAPSHOT");
    assert!(screen(&app).contains("SHOWNSNAPSHOT"));
    typ(&mut app, "D");
    let s = screen(&app);
    assert!(s.contains("only in the snapshot") && !s.contains("SHOWNSNAPSHOT"), "{s}");
    typ(&mut app, "y");
    assert_eq!(app.clip.take_out(), [format!("\x1b]52;c;{}\x07", base64(b"SHOWNSNAPSHOT"))]);
    typ(&mut app, "ry");
    assert_eq!(fs::read_to_string(&note).unwrap(), "SHOWNSNAPSHOT", "{:?}\n{s}", app.msg);
    // shown, then only its legend, then written over by another program (its time put back)
    let (_d, mut app, note, snap) = short_pane("rec-short-prior-swap", "original", b"SHOWNSNAPSHOT");
    assert!(screen(&app).contains("SHOWNSNAPSHOT"));
    typ(&mut app, "D");
    screen(&app);
    replace_unseen(&snap, b"OTHERSNAPSHOT");
    typ(&mut app, "ry");
    assert_eq!(fs::read_to_string(&note).unwrap(), "original");
    assert!(app.overlay.is_none() && app.clip.take_out().is_empty(), "{:?}", app.msg);
    // (the legend again, now of the other text: no look at it)
    let s = screen(&app);
    assert!(s.contains("only in the snapshot") && !s.contains("SNAPSHOT\n") && !s.contains("OTHERSNAPSHOT"), "{s}");
    refused_in_a_short_pane(&mut app, &note, "original");
    typ(&mut app, "<C-e>");
    assert!(screen(&app).contains("− OTHERSNAPSHOT"), "{}", screen(&app));
    typ(&mut app, "ry");
    assert_eq!(fs::read_to_string(&note).unwrap(), "OTHERSNAPSHOT", "{:?}", app.msg);
    // written over with another length while only the legend shows: the frame after it is
    // made of the other text and shows no row of it, so what was seen is on the screen no more
    let (_d, mut app, note, snap) = short_pane("rec-short-prior-len", "original", b"SHOWNSNAPSHOT");
    assert!(screen(&app).contains("SHOWNSNAPSHOT"));
    typ(&mut app, "D");
    screen(&app);
    fs::write(&snap, b"A LONGER OTHER SNAPSHOT").unwrap();
    screen(&app);
    refused_in_a_short_pane(&mut app, &note, "original");
    // another snapshot selected, only its legend drawn, and back by keys of one turn
    let (_d, mut app, note, _) = two_snapshots("rec-short-between", 90, 22);
    (app.size, app.left, app.right) = ((46, 7), false, false);
    typ(&mut app, "Dj");
    let s = screen(&app);
    assert!(s.contains("only in the snapshot") && !s.contains("older text") && !s.contains("newer text"), "{s}");
    typ(&mut app, "k");
    typ(&mut app, "ry");
    refused_unseen(&app, &note);
}

/// A snapshot that holds nothing is said to be empty, in a row that stands for it: seen,
/// it is restored (the note is empty then) and copied. So is one of blanks and line breaks
/// alone; and rows with nothing in them are no look at a snapshot that has text further on.
#[test]
fn an_empty_snapshot_is_said_to_be_so_and_blank_rows_show_nothing() {
    // empty, as it is and against the note; in a pane of two rows below the legend
    let (_d, mut app, note, _) = short_pane("rec-short-empty", "original", b"");
    let s = screen(&app);
    assert!(s.contains("The snapshot is empty."), "{s}");
    typ(&mut app, "y");
    assert_eq!(app.clip.take_out(), ["\x1b]52;c;\x07"]);
    typ(&mut app, "D");
    let s = screen(&app);
    assert!(s.contains("only in the snapshot") && !s.contains("is empty"), "{s}");
    typ(&mut app, "<C-e>");
    let s = screen(&app);
    assert!(s.contains("The snapshot is empty."), "{s}");
    typ(&mut app, "ry");
    assert_eq!(fs::read_to_string(&note).unwrap(), "", "{:?}\n{s}", app.msg);
    // opened and confirmed against the note in one turn: the legend alone was drawn
    let (_d, mut app, note, _) = short_pane("rec-short-empty-blind", "original", b"");
    typ(&mut app, "D");
    refused_in_a_short_pane(&mut app, &note, "original");
    typ(&mut app, &"<C-e>".repeat(3));
    let s = screen(&app);
    assert_eq!(marked(&app), ["−", "+ original"], "the line only the snapshot has, and the note's: {s}");
    refused_in_a_short_pane(&mut app, &note, "original");
    typ(&mut app, "<C-y>");
    assert!(screen(&app).contains("The snapshot is empty."));
    typ(&mut app, "ry");
    assert_eq!(fs::read_to_string(&note).unwrap(), "", "{:?}\n{s}", app.msg);
    // blanks and line breaks alone: said, and restored byte for byte
    let (_d, mut app, note, _) = short_pane("rec-short-blank", "original", b"\n \r\n\t\n");
    let s = screen(&app);
    assert!(s.contains("The snapshot has no text"), "{s}");
    typ(&mut app, "ry");
    assert_eq!(fs::read(&note).unwrap(), b"\n \r\n\t\n", "{:?}\n{s}", app.msg);
    // scrolled past what says so: its rows show nothing
    let (_d, mut app, note, _) = short_pane("rec-short-blank-far", "original", b"\n\n\n\n\n\n");
    typ(&mut app, "<C-e><C-e>");
    assert!(!screen(&app).contains("The snapshot"), "{}", screen(&app));
    refused_in_a_short_pane(&mut app, &note, "original");
    // text below empty lines: the empty rows above it are no look at it
    let (_d, mut app, note, _) = short_pane("rec-short-below", "original", b"\n\n\nUNSEENSNAPSHOT");
    let s = screen(&app);
    assert!(!s.contains("UNSEENSNAPSHOT") && !s.contains("The snapshot"), "{s}");
    refused_in_a_short_pane(&mut app, &note, "original");
    typ(&mut app, "<C-e><C-e>");
    assert!(screen(&app).contains("UNSEENSNAPSHOT"));
    typ(&mut app, "ry");
    assert_eq!(fs::read_to_string(&note).unwrap(), "\n\n\nUNSEENSNAPSHOT", "{:?}", app.msg);
}

/// A snapshot that cannot be read says so in the pane, also in one of two rows, and to `r`
/// and `y`: nothing of it is restored or copied, and why is said in words that can be read.
#[test]
fn a_snapshot_that_cannot_be_read_says_so_in_a_short_pane() {
    let (_d, mut app, note, snap) = short_pane("rec-short-unread", "original", b"SHOWNSNAPSHOT");
    fs::write(&snap, [b'x', 0xff, 0xfe, b'\n']).unwrap();
    for diff in [false, true] {
        let s = screen(&app);
        assert!(s.contains("not be read, so nothing") && !s.contains("only in"), "{diff}: {s}");
        for key in ["r", "y"] {
            typ(&mut app, key);
            assert!(app.overlay.is_none() && app.msg.as_ref().is_some_and(|m| m.text.contains("could not be read, so nothing was changed")), "{diff} {key}: {:?}", app.msg);
        }
        assert!(app.clip.take_out().is_empty());
        assert_eq!(fs::read_to_string(&note).unwrap(), "original");
        typ(&mut app, "D");
    }
    // readable again: shown, then restored as shown
    fs::write(&snap, b"BACKAGAIN").unwrap();
    assert!(screen(&app).contains("BACKAGAIN"), "{}", screen(&app));
    typ(&mut app, "ry");
    assert_eq!(fs::read_to_string(&note).unwrap(), "BACKAGAIN", "{:?}", app.msg);
}
