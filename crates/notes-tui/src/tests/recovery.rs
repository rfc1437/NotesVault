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

/// The file recovery opened on the snapshots of the one file that has any.
fn recover(app: &mut App) {
    typ(app, ":file recovery<Enter><Enter>");
    assert!(app.recovery.as_ref().is_some_and(|r| r.snaps.as_ref().is_some_and(|s| !s.is_empty())), "{}", screen(app));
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
/// a line break (which a yank of whole lines begins with in the register, and sends last).
#[test]
fn a_snapshot_is_copied_byte_for_byte() {
    let (_d, mut app) = app("rec-copy", &[("Welcome.md", "# Welcome\nbody\n")], 90, 22);
    let text = "\nTitle\r\n\ttext\n";
    app.core.vault.snap_new(Path::new("Welcome.md"), text.as_bytes()).unwrap();
    recover(&mut app);
    typ(&mut app, "y");
    assert_eq!(app.clip.take_out(), [format!("\x1b]52;c;{}\x07", base64(text.as_bytes()))]);
    assert!(app.msg.as_ref().is_some_and(|m| m.text.contains("Copied")));
    assert_eq!(app.clip.clone().get_text(), text, "and the register has it");
    // a yank of a line in the editor is as it was: the line break last
    typ(&mut app, "<Esc>eyy");
    assert_eq!(app.clip.take_out(), [format!("\x1b]52;c;{}\x07", base64(b"# Welcome\n"))]);
    assert_eq!(app.clip.clone().get_text(), "\n# Welcome");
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
