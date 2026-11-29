//! The editor: vim keys into edtui, every change into the core at once and saved from there,
//! the core's own changes back into the editor, the conflict dialog, what cannot be edited.
use super::*;
use crate::app::Focus;
use crate::editor::{Vim, base64, ci_of, lines_of, pos_of, same, text_of};
use crate::keys::{Act, Ctx};
use edtui::Index2;
use notes_core::command::Command;
use notes_core::vault::{AUTOSAVE, Effect};
use notes_core::workspace::{Mode, Tab};
use std::path::Path;
use std::time::Instant;

const NOTES: &[(&str, &str)] = &[("Welcome.md", "# Welcome\n\nfirst line\nsecond line\n"), ("Other.md", "# Other\n\n## Part\n\ntext\n"), ("Plan.md", "plan")];

fn text(app: &App, rel: &str) -> String {
    app.core.vault.note(Path::new(rel)).unwrap().text.clone()
}

fn buffer(app: &App) -> String {
    text_of(&app.editor().expect("an editor").state.borrow().lines)
}

fn cursor(app: &App) -> Index2 {
    app.editor().unwrap().state.borrow().cursor
}

/// Another program writes the note: the vault is told as the watcher would tell it.
fn outside(app: &mut App, d: &Dir, rel: &str, new: &str) {
    fs::write(d.vault().join(rel), new).unwrap();
    let (_, fx) = app.core.vault.outside_change(Path::new(rel), &mut ());
    let fx = app.core.settle(fx, &mut ());
    app.take_in(fx);
}

/// `i` edits in insert mode: what is typed is the core's text at once, the buffer and the
/// note never differ, and the autosave of the core writes it; the status bar tells the mode
/// and whether it is saved.
#[test]
fn typing_goes_to_the_core_and_is_saved() {
    let (d, mut app) = app("ed-type", NOTES, 80, 12);
    typ(&mut app, "i");
    assert_eq!((app.editor().map(|e| e.vim()), app.ctx()), (Some(Vim::Insert), Ctx::Editor(Vim::Insert)));
    typ(&mut app, "Hi ");
    assert_eq!(text(&app, "Welcome.md"), "Hi # Welcome\n\nfirst line\nsecond line\n");
    assert_eq!(buffer(&app), text(&app, "Welcome.md"));
    let s = screen(&app);
    assert!(s.lines().last().unwrap().starts_with(" INSERT  ● unsaved"), "{s}");
    assert!(s.contains("Hi # Welcome"), "the source is shown: {s}");
    app.tick(Instant::now() + AUTOSAVE * 3);
    assert_eq!(fs::read_to_string(d.vault().join("Welcome.md")).unwrap(), "Hi # Welcome\n\nfirst line\nsecond line\n");
    typ(&mut app, "<Esc>");
    assert!(screen(&app).lines().last().unwrap().starts_with(" NORMAL  saved"), "{}", screen(&app));
    // normal mode: vim's keys (dd deletes the line, u takes it back)
    typ(&mut app, "dd");
    assert_eq!(text(&app, "Welcome.md"), "\nfirst line\nsecond line\n");
    typ(&mut app, "u");
    assert_eq!(text(&app, "Welcome.md"), "Hi # Welcome\n\nfirst line\nsecond line\n");
    // Ctrl-s saves now
    typ(&mut app, "x<C-s>");
    assert_eq!(fs::read_to_string(d.vault().join("Welcome.md")).unwrap(), text(&app, "Welcome.md"));
    assert!(app.core.vault.dirty().is_empty());
}

/// In insert mode no key of the app fires: they are typed. In normal mode vim's meaning wins
/// (`x` deletes a character, it does not close the tab; `q` does not quit).
#[test]
fn global_keys_do_not_fire_in_the_editor() {
    let (_d, mut app) = app("ed-global", NOTES, 80, 12);
    app.run(Command::Open { rel: "Plan.md".into(), new_tab: true });
    typ(&mut app, "eA q?[]xHLFBO:/nN<Tab>");
    assert_eq!(text(&app, "Plan.md"), "plan q?[]xHLFBO:/nN\t");
    assert!(!app.quit && app.overlay.is_none() && app.core.ws.tabs.len() == 2 && app.core.ws.active == 1 && app.focus == Focus::Main && app.left && !app.right);
    typ(&mut app, "<Esc>0xq");
    assert_eq!(text(&app, "Plan.md"), "lan q?[]xHLFBO:/nN\t");
    assert!(!app.quit && app.core.ws.tabs.len() == 2);
}

/// Enter continues a list, a task, a quote (`edit::on_enter`); Tab and Shift-Tab indent and
/// outdent a list item; elsewhere Tab is a tab. With the settings on, quotes and dashes are
/// replaced as typed (`edit::smart_fix`).
#[test]
fn markdown_keys_of_the_core() {
    let (_d, mut app) = app("ed-md", &[("Welcome.md", "- one")], 80, 12);
    typ(&mut app, "eA<Enter>two<Enter><Tab>deep<S-Tab><Enter><Enter>end");
    assert_eq!(text(&app, "Welcome.md"), "- one\n- two\n- deep\nend");
    app.core.stored.smart_quotes = true;
    app.core.stored.smart_dashes = true;
    typ(&mut app, " \"q\" a--b");
    assert_eq!(text(&app, "Welcome.md"), "- one\n- two\n- deep\nend “q” a—b");
    assert_eq!(ci_of(&app.editor().unwrap().state.borrow().lines, cursor(&app)), text(&app, "Welcome.md").chars().count());
}

/// `[[` offers the notes (and after `#` their headings), filtered as typed; Enter takes one,
/// Esc closes the list for what is typed. `/` offers the slash commands the same way.
#[test]
fn link_and_slash_completion() {
    let (_d, mut app) = app("ed-complete", NOTES, 80, 14);
    typ(&mut app, "eGA see [[Oth");
    assert_eq!(app.ctx(), Ctx::Complete);
    assert_eq!(app.offer().unwrap().items[0].0, "Other");
    let s = screen(&app);
    assert!(s.contains("│ Other"), "the list is shown: {s}");
    typ(&mut app, "<Enter>");
    assert!(text(&app, "Welcome.md").ends_with("see [[Other]]"), "{}", text(&app, "Welcome.md"));
    assert_eq!(app.ctx(), Ctx::Editor(Vim::Insert));
    typ(&mut app, " [[Other#");
    let o = app.offer().unwrap();
    assert!(o.items.len() == 2 && o.items.iter().all(|i| i.0.starts_with("Other#")), "the headings of Other");
    let part = o.items.iter().position(|i| i.0 == "Other#Part").unwrap();
    typ(&mut app, if part == 1 { "<Down><Tab>" } else { "<Tab>" });
    assert!(text(&app, "Welcome.md").ends_with("[[Other#Part]]"));
    // closed for what is typed; open again once that changes
    typ(&mut app, " [[Pl<Esc>");
    assert_eq!((app.ctx(), app.editor().unwrap().vim()), (Ctx::Editor(Vim::Insert), Vim::Insert), "Esc closes the list, not insert mode");
    typ(&mut app, "a");
    assert_eq!(app.offer().unwrap().items[0].0, "Plan");
    typ(&mut app, "<Esc><Esc>");
    assert_eq!(app.editor().unwrap().vim(), Vim::Normal);
    // a slash command takes the place of what was typed
    typ(&mut app, "o/task<Enter>milk");
    assert!(text(&app, "Welcome.md").ends_with("\n- [ ] milk"), "{}", text(&app, "Welcome.md"));
}

/// The note changed on disk with no edit here: the editor shows the new text, its cursor on
/// the same line; the core's own changes (a task checked by a command) the same.
#[test]
fn an_outside_change_reloads_the_editor() {
    let (d, mut app) = app("ed-reload", NOTES, 80, 12);
    typ(&mut app, "ejjjw");
    let at = cursor(&app);
    assert_eq!((at.row, at.col), (3, 7));
    outside(&mut app, &d, "Welcome.md", "# Welcome\n\nfirst line\nsecond line changed\nthird\n");
    assert_eq!(buffer(&app), "# Welcome\n\nfirst line\nsecond line changed\nthird\n");
    assert_eq!(cursor(&app), at);
    typ(&mut app, "x");
    assert_eq!(text(&app, "Welcome.md"), "# Welcome\n\nfirst line\nsecond ine changed\nthird\n");
    // a command of the core
    app.run(Command::InsertText { rel: "Welcome.md".into(), at: Some(0), text: "- [ ] task".into() });
    assert!(buffer(&app).starts_with("- [ ] task\n# Welcome"), "{}", buffer(&app));
    app.run(Command::ToggleTask { rel: "Welcome.md".into(), line: 0 });
    assert_eq!(buffer(&app), text(&app, "Welcome.md"));
    assert!(buffer(&app).starts_with("- [x] task"));
}

/// The note changed on disk and here: the dialog asks, nothing saves the file meanwhile and
/// no other key is taken; `o` writes this version, `r` takes the one on disk (the editor
/// shows it). Two such files are asked about one after the other.
#[test]
fn a_conflict_is_asked_and_both_answers_are_kept() {
    let (d, mut app) = app("ed-conflict", NOTES, 80, 16);
    let disk = |n: &str| fs::read_to_string(d.vault().join(n)).unwrap();
    typ(&mut app, "eGAmine<Esc>");
    app.run(Command::Open { rel: "Plan.md".into(), new_tab: true });
    typ(&mut app, "eA mine<Esc>");
    outside(&mut app, &d, "Welcome.md", "theirs");
    outside(&mut app, &d, "Plan.md", "plan theirs");
    assert_eq!(app.ctx(), Ctx::Conflict);
    let s = screen(&app);
    assert!(s.contains("File changed on disk") && s.contains("“Welcome.md” was changed by another program") && s.contains("r Reload") && s.contains("o Overwrite"), "{s}");
    app.tick(Instant::now() + AUTOSAVE * 10);
    assert_eq!((disk("Welcome.md").as_str(), disk("Plan.md").as_str()), ("theirs", "plan theirs"), "nothing is saved before the answer");
    typ(&mut app, "qx<Esc>i");
    assert!(!app.quit && app.core.vault.conflicts().len() == 2 && app.core.ws.tabs.len() == 2, "no other key is taken");
    typ(&mut app, "o");
    assert_eq!(disk("Welcome.md"), "# Welcome\n\nfirst line\nsecond line\nmine");
    assert!(screen(&app).contains("“Plan.md” was changed"), "then the next one");
    typ(&mut app, "r");
    assert!(app.core.vault.conflicts().is_empty() && app.ctx() == Ctx::Editor(Vim::Normal));
    assert_eq!((text(&app, "Plan.md").as_str(), buffer(&app).as_str(), disk("Plan.md").as_str()), ("plan theirs", "plan theirs", "plan theirs"));
}

/// The note renamed while it is edited: the editor goes with it, and what is typed then goes
/// to the note in its new place.
#[test]
fn the_editor_follows_a_rename() {
    let (d, mut app) = app("ed-rename", NOTES, 80, 12);
    typ(&mut app, "ejjA!<Esc>");
    let at = cursor(&app);
    app.run(Command::Rename { rel: "Welcome.md".into(), name: "Hello".into() });
    assert_eq!(app.core.ws.tab(), Tab::Note("Hello.md".into()));
    assert_eq!((app.editor().unwrap().rel.as_path(), cursor(&app)), (Path::new("Hello.md"), at));
    typ(&mut app, "A?<Esc><C-s>");
    assert_eq!(fs::read_to_string(d.vault().join("Hello.md")).unwrap(), "# Welcome\n\nfirst line!?\nsecond line\n");
    assert!(!d.vault().join("Welcome.md").exists());
    // trashed: the editor goes, the tab with it
    app.run(Command::Trash("Hello.md".into()));
    assert!(app.editor().is_none() && app.editors.is_empty());
}

/// A note that could not be read is shown with a notice and never edited.
#[test]
fn an_unreadable_note_cannot_be_edited() {
    let (d, mut app) = app("ed-unreadable", NOTES, 80, 12);
    fs::write(d.vault().join("Bad.md"), [0xff, 0xfe, b'x']).unwrap();
    app.run(Command::Reload);
    app.run(Command::Open { rel: "Bad.md".into(), new_tab: false });
    assert!(app.unreadable());
    for k in ["i", "e", "<C-e>"] {
        typ(&mut app, k);
        assert!(app.editor().is_none() && app.msg.as_ref().is_some_and(|m| m.text.contains("could not be read")), "{k}");
    }
    let s = screen(&app);
    assert!(s.contains("“Bad.md” could not be read") && s.lines().last().unwrap().starts_with(" READ"), "{s}");
    assert_eq!(fs::read(d.vault().join("Bad.md")).unwrap(), [0xff, 0xfe, b'x']);
}

/// A save that fails keeps the edit: the error is shown, the editor says unsaved until a
/// save goes through.
#[test]
fn a_failed_save_keeps_the_edit() {
    let (d, mut app) = app("ed-fail", NOTES, 80, 12);
    typ(&mut app, "eAx<Esc>");
    notes_core::test_hooks::DENY_STAGE.set(true);
    typ(&mut app, "<C-s>");
    notes_core::test_hooks::DENY_STAGE.set(false);
    let m = app.msg.clone().expect("the error");
    assert!(m.error && m.file.as_deref() == Some(Path::new("Welcome.md")), "{m:?}");
    assert!(screen(&app).lines().last().unwrap().starts_with(" NORMAL  ● unsaved"));
    assert_eq!(text(&app, "Welcome.md"), "# Welcomex\n\nfirst line\nsecond line\n");
    typ(&mut app, "<C-s>");
    assert!(app.msg.as_ref().is_some_and(|m| !m.error && m.text == "All saved.") && app.core.vault.dirty().is_empty(), "the error is over");
    assert!(screen(&app).lines().last().unwrap().starts_with(" NORMAL  saved"));
    assert_eq!(fs::read_to_string(d.vault().join("Welcome.md")).unwrap(), "# Welcomex\n\nfirst line\nsecond line\n");
}

/// Esc in normal mode is the reading view, at the cursor's line; `e` comes back to the same
/// cursor (and `i` in insert mode). Ctrl-e makes the tab a reading view in the session, as
/// the window's toggle, and back.
#[test]
fn leaving_and_coming_back_keeps_the_cursor() {
    let (_d, mut app) = app("ed-leave", NOTES, 80, 12);
    typ(&mut app, "ejjjll");
    assert_eq!((app.editor().map(|e| e.vim()), app.ctx()), (Some(Vim::Normal), Ctx::Editor(Vim::Normal)));
    typ(&mut app, "<Esc>");
    assert!(app.editor().is_none() && app.ctx() == Ctx::Main && screen(&app).lines().last().unwrap().starts_with(" READ"));
    assert_eq!(app.core.ws.mode(), Mode::Live, "the session keeps the tab as it was");
    typ(&mut app, "e");
    assert_eq!(cursor(&app), Index2::new(3, 2));
    typ(&mut app, "<Esc>i");
    assert_eq!((cursor(&app), app.editor().unwrap().vim()), (Index2::new(3, 2), Vim::Insert));
    typ(&mut app, "<C-e>");
    assert!(app.editor().is_none() && app.core.ws.mode() == Mode::Reading);
    typ(&mut app, "<C-e>");
    // (leaving insert mode moved it one to the left, as Esc in vim)
    assert_eq!((app.editor().is_some(), app.core.ws.mode(), cursor(&app)), (true, Mode::Live, Index2::new(3, 1)));
    // a half typed `d` is not carried over to the next visit
    typ(&mut app, "d<Esc>ed");
    assert_eq!(text(&app, "Welcome.md"), "# Welcome\n\nfirst line\nsecond line\n");
}

/// Each tab keeps its editor (cursor, undo) while it lives; closing the tab saves it.
#[test]
fn tabs_keep_their_editors() {
    let (d, mut app) = app("ed-tabs", NOTES, 80, 12);
    typ(&mut app, "ejjA one<Esc>");
    app.run(Command::Open { rel: "Other.md".into(), new_tab: true });
    typ(&mut app, "eGA two<Esc>");
    typ(&mut app, "<C-PgUp>");
    assert_eq!((app.core.ws.active, cursor(&app)), (0, Index2::new(2, 13)));
    typ(&mut app, "u");
    assert_eq!(text(&app, "Welcome.md"), "# Welcome\n\nfirst line\nsecond line\n", "its own undo");
    typ(&mut app, "<C-PgDn>");
    assert_eq!(app.core.ws.active, 1);
    typ(&mut app, "<C-w>c");
    assert_eq!(app.core.ws.tabs.len(), 1);
    assert!(fs::read_to_string(d.vault().join("Other.md")).unwrap().ends_with("text two\n") || fs::read_to_string(d.vault().join("Other.md")).unwrap().ends_with(" two"));
    assert_eq!(app.editors.len(), 1);
}

/// `Ctrl-w` and a direction go to another panel, the editor staying as it is; Tab too.
#[test]
fn window_keys_move_the_focus() {
    let (_d, mut app) = app("ed-window", NOTES, 100, 12);
    typ(&mut app, "i<Esc>");
    typ(&mut app, "<C-w>");
    assert_eq!(app.ctx(), Ctx::Window);
    assert!(screen(&app).contains("Ctrl-w: h tree"));
    typ(&mut app, "h");
    assert_eq!((app.focus, app.editor().is_some()), (Focus::Tree, true));
    assert!(screen(&app).lines().last().unwrap().starts_with(" NORMAL"));
    typ(&mut app, "<Tab>");
    assert_eq!(app.ctx(), Ctx::Editor(Vim::Normal));
    typ(&mut app, "<C-w>z"); // anything else: nothing
    assert_eq!((app.ctx(), app.focus), (Ctx::Editor(Vim::Normal), Focus::Main));
    typ(&mut app, "<Tab>");
    assert_eq!(app.focus, Focus::Tree);
}

/// A note in the status bar goes with the next key that does something; an error stays.
#[test]
fn a_note_goes_with_the_next_key() {
    let (_d, mut app) = app("ed-note", &[("Welcome.md", "no links"), ("Long.md", "x\n")], 80, 12);
    typ(&mut app, "<Enter>");
    assert!(app.msg.as_ref().is_some_and(|m| m.text.contains("Move to a link or a task first")));
    typ(&mut app, "j");
    assert!(app.msg.is_none());
    typ(&mut app, "n");
    assert!(app.msg.is_some());
    typ(&mut app, "e");
    assert!(app.msg.is_none(), "editing is doing something");
    app.take_in(vec![Effect::Error { msg: "bad".into(), file: None }]);
    typ(&mut app, "j");
    assert!(app.msg.as_ref().is_some_and(|m| m.error), "an error stays");
}

/// Quitting saves what was typed; a yank goes to the system clipboard as OSC 52.
#[test]
fn quitting_saves_and_yanks_reach_the_clipboard() {
    let (d, mut app) = app("ed-quit", NOTES, 80, 12);
    typ(&mut app, "eyy");
    assert_eq!(app.clip.take_out(), [format!("\x1b]52;c;{}\x07", base64(b"# Welcome\n"))], "a line as vim yanks it");
    typ(&mut app, "pAnew<Esc>");
    assert!(text(&app, "Welcome.md").starts_with("# Welcome\n# Welcomenew\n"), "{}", text(&app, "Welcome.md"));
    app.paste("pasted".into());
    assert!(app.clip.take_out().is_empty(), "a paste is not sent back");
    typ(&mut app, "<C-c>");
    assert!(app.quit);
    assert!(fs::read_to_string(d.vault().join("Welcome.md")).unwrap().contains("Welcomenewpasted"));
}

/// The buffer as the core's text: byte for byte, also `\r` and the last line break.
#[test]
fn the_buffer_and_the_text_convert_both_ways() {
    for t in ["", "a", "a\n", "a\r\nb\r\n", "\n\n", "ä😀\tx"] {
        let l = lines_of(t);
        assert!(same(&l, t) && text_of(&l) == t, "{t:?}");
        let n = t.chars().count();
        assert_eq!(ci_of(&l, pos_of(&l, n)), n);
    }
    assert!(!same(&lines_of("a\nb"), "a\nb\n") && !same(&lines_of("ab"), "a"));
    assert_eq!(pos_of(&lines_of("ab\ncd"), 3), Index2::new(1, 0));
    assert_eq!(base64(b"Man"), "TWFu");
    assert_eq!(base64(b"Ma"), "TWE=");
    assert_eq!(base64(b"M"), "TQ==");
    let _ = Act::Save;
}

/// The screen of the editor: the source of the note in the middle, the vim mode and whether
/// it is saved in the status bar, the completion under what is typed, the conflict dialog
/// over everything.
#[test]
fn the_editor_on_the_screen() {
    let (d, mut app) = app("ed-screen", NOTES, 72, 10);
    typ(&mut app, "e");
    super::screens::same(
        &screen(&app),
        "
 Welcome
 ‹ ›  Welcome
 ▤ Files  / ★        │ # Welcome
   Other             │
   Plan              │ first line
   Welcome           │ second line
                     │
                     │
                     │
 NORMAL  saved   F1 keys, Esc reading view                            V",
    );
    // the Markdown marked as core finds it (`md::source_marks`): the heading bold
    let mut t = Terminal::new(TestBackend::new(72, 10)).unwrap();
    t.draw(|f| crate::draw::draw(f, &app)).unwrap();
    let b = t.backend().buffer();
    assert!(b[(23, 2)].symbol() == "#" && b[(23, 2)].modifier.contains(ratatui::style::Modifier::BOLD) && !b[(23, 4)].modifier.contains(ratatui::style::Modifier::BOLD));
    typ(&mut app, "jjA [[Pl");
    super::screens::same(
        &screen(&app),
        "
 Welcome ●
 ‹ ›  Welcome
 ▤ Files  / ★        │ # Welcome
   Other             │
   Plan              │ first line [[Pl
   Welcome           │ second line┌──────────┐
                     │            │ Plan     │
                     │            └──────────┘
                     │
 INSERT  ● unsaved   F1 keys, Esc reading view                        V",
    );
    typ(&mut app, "<Esc><Esc>");
    outside(&mut app, &d, "Welcome.md", "theirs");
    super::screens::same(
        &screen(&app),
        "
 Wel┌ File changed on disk ────────────────────────────────────────┐
 ‹ ›│ “Welcome.md” was changed by another program while it was     │
 ▤ F│ being edited here.                                           │
   O│                                                              │
   P│ Reload takes the version on disk and drops the changes made  │
   W│ here. Overwrite keeps the version shown here and drops the   │
    │ outside changes.                                             │
    │                                                              │
    │ r Reload    o Overwrite                                      │
 NOR└──────────────────────────────────────────────────────────────┘  V",
    );
}
