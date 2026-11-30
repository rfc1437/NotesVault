//! Restore in the file recovery puts back what the user was shown, and nothing else: the
//! text a frame before drew of this snapshot, for this destination. Between the mouse
//! button going down and coming up, or between the last frame and a key, the snapshot's
//! file can be replaced (by a text as long, its time put back) or removed: then nothing is
//! written, the destination stays as it is, and the snapshot is shown anew, to be looked at
//! before it is restored. Each test draws the page as the window does, clicks or types, and
//! reads the files.
use super::*;

/// The recovery page of `app`, frame by frame, in a window of its own.
struct Page {
    ctx: egui::Context,
    /// the texts the last frame painted
    texts: Vec<String>,
}

impl Page {
    fn new() -> Page {
        Page { ctx: egui::Context::default(), texts: vec![] }
    }

    /// One frame with these events: where it painted the label of the Restore button.
    fn frame(&mut self, app: &mut App, events: Vec<egui::Event>) -> Option<Pos2> {
        let input = egui::RawInput { focused: true, screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 700.0))), events, ..Default::default() };
        let mut out = self.ctx.run_ui(input, |ui| app.recovery_ui(ui, &md::pal(false)));
        out.textures_delta.clear();
        let restore = i18n::tr("Restore");
        let texts = out.shapes.iter().filter_map(|s| if let egui::Shape::Text(t) = &s.shape { Some((t.galley.text().to_string(), t.visual_bounding_rect().center())) } else { None });
        let (mut at, mut painted) = (None, vec![]);
        for (text, center) in texts {
            if text == restore {
                at = Some(center);
            }
            painted.push(text);
        }
        self.texts = painted;
        at
    }

    /// The page as it stands, drawn and looked at: where Restore is.
    fn look(&mut self, app: &mut App) -> Pos2 {
        self.frame(app, vec![]);
        self.frame(app, vec![]).expect("the Restore button is shown")
    }

    fn shows(&self, text: &str) -> bool {
        self.texts.iter().any(|t| t == text)
    }

    /// The mouse button goes down on Restore (the pointer moved there first).
    fn press(&mut self, app: &mut App, pos: Pos2) {
        self.frame(app, vec![egui::Event::PointerMoved(pos)]);
        self.frame(app, vec![button(pos, true)]);
    }

    fn release(&mut self, app: &mut App, pos: Pos2) {
        self.frame(app, vec![button(pos, false)]);
    }

    /// A whole click on Restore, of the page as it was looked at.
    fn click(&mut self, app: &mut App) {
        let pos = self.look(app);
        self.press(app, pos);
        self.release(app, pos);
    }

    /// The keyboard focus put on Restore with Tab: true once it is there.
    fn focus_restore(&mut self, app: &mut App) -> bool {
        for _ in 0..40 {
            let pos = self.look(app);
            let focused = self.ctx.memory(|m| m.focused()).and_then(|id| self.ctx.read_response(id));
            if focused.is_some_and(|r| r.rect.contains(pos)) {
                return true;
            }
            self.frame(app, vec![key(Key::Tab)]);
        }
        false
    }
}

fn button(pos: Pos2, pressed: bool) -> egui::Event {
    egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE }
}

fn key(key: Key) -> egui::Event {
    egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }
}

/// A vault with `A.md` ("original") and one snapshot of it, "reviewed", selected in the
/// page. The vault, the app, the snapshot's file, and its folder to remove at the end.
fn one_snapshot(name: &str) -> (Vault, App, PathBuf, Vault) {
    let (v, mut app) = Vault::open(name, &[("A.md", b"original")]);
    let dir = app.core.vault.snap_dir(Path::new("A.md")).unwrap();
    fs::create_dir_all(&dir).unwrap();
    let cleanup = Vault(app.core.vault.recovery_dir().unwrap());
    let snap = dir.join("123.md");
    fs::write(&snap, "reviewed").unwrap();
    app.recovery_sel = chosen(&app, "A.md", 123);
    (v, app, snap, cleanup)
}

/// Other bytes of the same length in the snapshot's file, its time put back: nothing its
/// metadata tells has changed.
fn replace_unseen(snap: &Path, bytes: &[u8]) {
    let m = fs::metadata(snap).unwrap();
    assert_eq!(m.len(), bytes.len() as u64);
    fs::write(snap, bytes).unwrap();
    fs::File::options().write(true).open(snap).unwrap().set_modified(m.modified().unwrap()).unwrap();
    assert_eq!(fs::metadata(snap).unwrap().modified().unwrap(), m.modified().unwrap());
}

fn note(v: &Vault) -> String {
    fs::read_to_string(v.0.join("A.md")).unwrap()
}

fn told(app: &App, part: &str) -> bool {
    app.error.as_ref().is_some_and(|(msg, _)| msg.contains(part))
}

/// The snapshot is replaced while the mouse button is down on Restore: the frame the click
/// ends in draws the new text, and restores nothing. The note is as it was, the page says
/// why and shows the new text; looked at, a click of its own restores it into the file.
#[test]
fn a_snapshot_replaced_under_the_mouse_button_is_not_restored() {
    let (v, mut app, snap, _cleanup) = one_snapshot("restore-press-release");
    let mut page = Page::new();
    let pos = page.look(&mut app);
    assert!(page.shows("reviewed"));
    page.press(&mut app, pos);
    fs::write(&snap, "new unseen").unwrap();
    page.release(&mut app, pos);
    assert_eq!(note(&v), "original", "restored what no frame showed before the click");
    assert!(told(&app, "changed since it was shown"), "{:?}", app.error);
    assert!(app.core.vault.dirty().is_empty() && app.core.vault.note(Path::new("A.md")).unwrap().text == "original");
    // shown as it is now, and restored by a click that begins on that
    app.error = None;
    page.look(&mut app);
    assert!(page.shows("new unseen") && !page.shows("reviewed"), "{:?}", page.texts);
    page.click(&mut app);
    assert_eq!(note(&v), "new unseen", "{:?}", app.error);
    assert!(app.error.is_none());
}

/// A click that began while the page showed one text does not restore another that was
/// drawn while the button was down, however many frames showed it since.
#[test]
fn a_click_restores_only_what_it_began_on() {
    let (v, mut app, snap, _cleanup) = one_snapshot("restore-held-button");
    let mut page = Page::new();
    let pos = page.look(&mut app);
    page.press(&mut app, pos);
    fs::write(&snap, "new unseen").unwrap();
    for _ in 0..3 {
        page.frame(&mut app, vec![]);
    }
    assert!(page.shows("new unseen"));
    page.release(&mut app, pos);
    assert_eq!(note(&v), "original");
    assert!(told(&app, "changed since it was shown"), "{:?}", app.error);
    page.click(&mut app);
    assert_eq!(note(&v), "new unseen");
}

/// The file is read again when the click is taken, whatever its time and length say: other
/// bytes of the same length, the time put back, are not what was shown. Replaced before the
/// click or under the button, nothing is written; the text is shown anew and restored then.
#[test]
fn a_snapshot_replaced_with_the_same_time_and_length_is_not_restored() {
    for under_the_button in [false, true] {
        let (v, mut app, snap, _cleanup) = one_snapshot(if under_the_button { "restore-same-stamp-held" } else { "restore-same-stamp" });
        let mut page = Page::new();
        let pos = page.look(&mut app);
        if under_the_button {
            page.press(&mut app, pos);
            replace_unseen(&snap, b"REVIEWED");
        } else {
            replace_unseen(&snap, b"REVIEWED");
            page.press(&mut app, pos);
        }
        assert!(page.shows("reviewed"), "the page had no reason to read it again: {:?}", page.texts);
        page.release(&mut app, pos);
        assert_eq!(note(&v), "original", "{under_the_button}");
        assert!(told(&app, "changed since it was shown"), "{under_the_button}: {:?}", app.error);
        app.error = None;
        page.look(&mut app);
        assert!(page.shows("REVIEWED") && !page.shows("reviewed"), "{under_the_button}: {:?}", page.texts);
        page.click(&mut app);
        assert_eq!(note(&v), "REVIEWED", "{under_the_button}: {:?}", app.error);
    }
}

/// A snapshot that is gone when the click ends restores nothing: no empty text takes the
/// note's place, and the page says that it cannot be read.
#[test]
fn a_snapshot_removed_under_the_mouse_button_restores_nothing() {
    let (v, mut app, snap, _cleanup) = one_snapshot("restore-removed");
    let mut page = Page::new();
    let pos = page.look(&mut app);
    page.press(&mut app, pos);
    fs::remove_file(&snap).unwrap();
    page.release(&mut app, pos);
    assert_eq!(note(&v), "original");
    assert!(page.texts.iter().any(|t| t.contains("could not be read")) || told(&app, "could not be read"), "{:?}, {:?}", page.texts, app.error);
    page.frame(&mut app, vec![]);
    assert_eq!(note(&v), "original");
    // back, with another text: shown first, then restored
    fs::write(&snap, "written again").unwrap();
    page.click(&mut app);
    assert_eq!(note(&v), "written again", "{:?}", app.error);
}

/// By the keyboard as by the mouse: Enter on Restore puts back what the frame before
/// showed. A snapshot replaced since then (noticed by the frame of the key, or not told by
/// its metadata at all) is not restored; shown again, the next Enter restores it.
#[test]
fn a_key_restores_only_what_the_frame_before_showed() {
    for same_stamp in [false, true] {
        let (v, mut app, snap, _cleanup) = one_snapshot(if same_stamp { "restore-key-same-stamp" } else { "restore-key" });
        let mut page = Page::new();
        assert!(page.focus_restore(&mut app), "Restore takes the keyboard focus");
        let unseen = if same_stamp { "REVIEWED" } else { "new unseen" };
        if same_stamp { replace_unseen(&snap, unseen.as_bytes()) } else { fs::write(&snap, unseen).unwrap() }
        page.frame(&mut app, vec![key(Key::Enter)]);
        assert_eq!(note(&v), "original", "{same_stamp}");
        assert!(told(&app, "changed since it was shown"), "{same_stamp}: {:?}", app.error);
        app.error = None;
        page.look(&mut app);
        assert!(page.shows(unseen), "{same_stamp}: {:?}", page.texts);
        page.frame(&mut app, vec![key(Key::Enter)]);
        assert_eq!(note(&v), unseen, "{same_stamp}: {:?}", app.error);
        // and the key alone, of a snapshot as it was shown, restores it
        fs::write(v.0.join("A.md"), "original").unwrap();
        app.rescan();
        page.look(&mut app);
        page.frame(&mut app, vec![key(Key::Enter)]);
        assert_eq!(note(&v), unseen, "{same_stamp}: {:?}", app.error);
    }
}

/// The snapshots of an earlier version's folder go where the user chose, as the page showed
/// it: a click that began while it showed one destination restores to no other, and a
/// snapshot replaced under the button reaches neither file. Looked at with the destination
/// that stands there, a click restores into that file alone.
#[cfg(unix)]
#[test]
fn a_restore_to_a_chosen_file_is_of_the_destination_and_the_text_that_were_shown() {
    let (v, mut app) = Vault::open("restore-legacy-dest", &[("A\\B.md", b"name live")]);
    fs::create_dir(v.0.join("A")).unwrap();
    fs::write(v.0.join("A/B.md"), "nested live").unwrap();
    app.rescan();
    let (name, nested) = (PathBuf::from("A\\B.md"), PathBuf::from("A/B.md"));
    let root = app.core.vault.recovery_dir().unwrap();
    let _cleanup = Vault(root.clone());
    // as an earlier version kept it: one folder for both paths
    let old = root.join("A%2FB.md");
    fs::create_dir_all(&old).unwrap();
    let snap = old.join("100.md");
    fs::write(&snap, "old text").unwrap();
    let id = "A%2FB.md".to_string();
    let live = |v: &Vault| (fs::read_to_string(v.0.join(&name)).unwrap(), fs::read_to_string(v.0.join(&nested)).unwrap());
    let untouched = ("name live".to_string(), "nested live".to_string());
    app.recovery_sel = chosen(&app, &id, 100);
    app.recovery_dest = Some((id.clone(), nested.clone()));
    let mut page = Page::new();
    // the destination is another one when the click ends
    let pos = page.look(&mut app);
    page.press(&mut app, pos);
    app.recovery_dest = Some((id.clone(), name.clone()));
    page.release(&mut app, pos);
    assert_eq!(live(&v), untouched, "restored to a file the click did not begin on");
    assert!(app.error.is_some());
    // the text is another one when the click ends
    app.error = None;
    let pos = page.look(&mut app);
    page.press(&mut app, pos);
    fs::write(&snap, "new unseen").unwrap();
    page.release(&mut app, pos);
    assert_eq!(live(&v), untouched);
    assert!(told(&app, "changed since it was shown"), "{:?}", app.error);
    // and of the same time and length
    app.error = None;
    let pos = page.look(&mut app);
    page.press(&mut app, pos);
    replace_unseen(&snap, b"NEW UNSEEN");
    page.release(&mut app, pos);
    assert_eq!(live(&v), untouched);
    assert!(told(&app, "changed since it was shown"), "{:?}", app.error);
    // as it stands now, looked at: into the file chosen, and into no other
    app.error = None;
    page.click(&mut app);
    assert_eq!(live(&v), ("NEW UNSEEN".to_string(), "nested live".to_string()), "{:?}", app.error);
    // no destination chosen: nothing to click
    app.recovery_dest = None;
    fs::write(&snap, "third").unwrap();
    page.click(&mut app);
    assert_eq!(live(&v), ("NEW UNSEEN".to_string(), "nested live".to_string()));
}

/// One note can have two snapshots of one second: the vault has two histories (an earlier
/// version kept one under another spelling of its folder), and each holds `123.md` with a
/// text of its own. The list has a row for each, told apart by what it reads; a click on a
/// row chooses that very file, its text is the one shown, and Restore puts back that text.
/// Chosen by its second alone, the second row could never be shown or restored.
#[test]
fn two_snapshots_of_one_second_are_two_rows_and_each_restores_its_own_text() {
    let root = Vault(notes_core::test_hooks::temp_dir().join(format!("nv-review-two-of-a-second-{}", std::process::id())));
    let _ = fs::remove_dir_all(&root.0);
    let v = root.0.join("V");
    fs::create_dir_all(v.join("Sub")).unwrap();
    fs::write(v.join("A.md"), "original").unwrap();
    let _data = DataIn::new(&root.0.join("data"));
    let a = Path::new("A.md");
    let alias = v.join("Sub/..");
    // the two histories, as they stand on disk
    let mut histories = vec![];
    for (spelled, text) in [(&v, "first history"), (&alias, "second history")] {
        let mut kept = notes_core::vault::Vault::default();
        kept.reset(spelled.clone());
        let dir = kept.snap_dir(a).unwrap();
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("123.md"), text).unwrap();
        histories.push((dir.join("123.md"), text));
    }
    assert_ne!(histories[0].0, histories[1].0);
    let mut app = App::new();
    assert!(app.open_vault(alias.clone()));
    *app.core.vault.watch_mut() = None;
    app.open(a.to_path_buf(), false);
    assert_eq!(app.core.vault.snapshots(a).into_iter().map(|s| (s.ts, s.path)).collect::<Vec<_>>(), [(123, histories[0].0.clone()), (123, histories[1].0.clone())]);

    let ctx = egui::Context::default();
    let label = fmt_ts(123);
    let rows = [label.clone(), format!("{label} (2)")];
    let draw = |app: &mut App, label: &str| frame(&ctx, vec![], label, &mut |ui| app.recovery_ui(ui, &md::pal(false))).is_some();
    assert!(draw(&mut app, &rows[0]) && draw(&mut app, &rows[1]), "a row for each of the two");
    assert!(!draw(&mut app, "first history") && !draw(&mut app, "second history"), "none is chosen yet");
    // the second row, then the first, then the second again
    for i in [1, 0, 1] {
        let (path, text) = &histories[i];
        assert!(click_label(&ctx, &rows[i], |ui| app.recovery_ui(ui, &md::pal(false))), "row {i}");
        assert_eq!(app.recovery_sel, Some(("A.md".to_string(), Some(path.clone()))), "row {i}");
        assert!(draw(&mut app, text) && !draw(&mut app, histories[1 - i].1), "row {i} shows the other one's text");
        assert!(click_label(&ctx, i18n::tr("Restore"), |ui| app.recovery_ui(ui, &md::pal(false))), "row {i}");
        assert_eq!(fs::read_to_string(v.join(a)).unwrap(), *text, "row {i}: {:?}", app.error);
        assert_eq!(app.core.vault.note(a).unwrap().text, *text, "row {i}");
    }
    for (path, text) in &histories {
        assert_eq!(fs::read_to_string(path).unwrap(), *text);
    }
}
