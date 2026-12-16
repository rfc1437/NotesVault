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

const NOTES: &[(&str, &str)] = &[
    ("Welcome.md", "# Welcome\n\nfirst line\nsecond line\n"),
    ("Other.md", "# Other\n\n## Part\n\ntext\n"),
    ("Plan.md", "plan"),
];

fn text(app: &App, rel: &str) -> String {
    app.core.vault.note(Path::new(rel)).unwrap().text.clone()
}

fn buffer(app: &App) -> String {
    text_of(&app.editor().expect("an editor").state.borrow().lines)
}

fn cursor(app: &App) -> Index2 {
    app.editor().unwrap().state.borrow().cursor
}

/// `i` edits in insert mode: what is typed is the core's text at once, the buffer and the
/// note never differ, and the autosave of the core writes it; the status bar tells the mode
/// and whether it is saved.
#[test]
fn typing_goes_to_the_core_and_is_saved() {
    let (d, mut app) = app("ed-type", NOTES, 80, 12);
    typ(&mut app, "i");
    assert_eq!(
        (app.editor().map(|e| e.vim()), app.ctx()),
        (Some(Vim::Insert), Ctx::Editor(Vim::Insert))
    );
    typ(&mut app, "Hi ");
    assert_eq!(
        text(&app, "Welcome.md"),
        "Hi # Welcome\n\nfirst line\nsecond line\n"
    );
    assert_eq!(buffer(&app), text(&app, "Welcome.md"));
    let s = screen(&app);
    assert!(
        s.lines().last().unwrap().starts_with(" INSERT  ● unsaved"),
        "{s}"
    );
    assert!(s.contains("Hi # Welcome"), "the source is shown: {s}");
    app.tick(Instant::now() + AUTOSAVE * 3);
    assert_eq!(
        fs::read_to_string(d.vault().join("Welcome.md")).unwrap(),
        "Hi # Welcome\n\nfirst line\nsecond line\n"
    );
    typ(&mut app, "<Esc>");
    assert!(
        screen(&app)
            .lines()
            .last()
            .unwrap()
            .starts_with(" NORMAL  saved"),
        "{}",
        screen(&app)
    );
    // normal mode: vim's keys (dd deletes the line, u takes it back)
    typ(&mut app, "dd");
    assert_eq!(text(&app, "Welcome.md"), "\nfirst line\nsecond line\n");
    typ(&mut app, "u");
    assert_eq!(
        text(&app, "Welcome.md"),
        "Hi # Welcome\n\nfirst line\nsecond line\n"
    );
    // Ctrl-s saves now
    typ(&mut app, "x<C-s>");
    assert_eq!(
        fs::read_to_string(d.vault().join("Welcome.md")).unwrap(),
        text(&app, "Welcome.md")
    );
    assert!(app.core.vault.dirty().is_empty());
}

/// In insert mode no key of the app fires: they are typed. In normal mode vim's meaning wins
/// (`x` deletes a character, it does not close the tab; `q` does not quit).
#[test]
fn global_keys_do_not_fire_in_the_editor() {
    let (_d, mut app) = app("ed-global", NOTES, 80, 12);
    app.run(Command::Open {
        rel: "Plan.md".into(),
        new_tab: true,
    });
    typ(&mut app, "eA q?[]xHLFBO:/nN<Tab>");
    assert_eq!(text(&app, "Plan.md"), "plan q?[]xHLFBO:/nN\t");
    assert!(
        !app.quit
            && app.overlay.is_none()
            && app.core.ws.tabs.len() == 2
            && app.core.ws.active == 1
            && app.focus == Focus::Main
            && app.left
            && !app.right
    );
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
    typ(
        &mut app,
        "eA<Enter>two<Enter><Tab>deep<S-Tab><Enter><Enter>end",
    );
    assert_eq!(text(&app, "Welcome.md"), "- one\n- two\n- deep\nend");
    app.core.stored.smart_quotes = true;
    app.core.stored.smart_dashes = true;
    typ(&mut app, " \"q\" a--b");
    assert_eq!(
        text(&app, "Welcome.md"),
        "- one\n- two\n- deep\nend “q” a—b"
    );
    assert_eq!(
        ci_of(&app.editor().unwrap().state.borrow().lines, cursor(&app)),
        text(&app, "Welcome.md").chars().count()
    );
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
    assert!(
        text(&app, "Welcome.md").ends_with("see [[Other]]"),
        "{}",
        text(&app, "Welcome.md")
    );
    assert_eq!(app.ctx(), Ctx::Editor(Vim::Insert));
    typ(&mut app, " [[Other#");
    let o = app.offer().unwrap();
    assert!(
        o.items.len() == 2 && o.items.iter().all(|i| i.0.starts_with("Other#")),
        "the headings of Other"
    );
    let part = o.items.iter().position(|i| i.0 == "Other#Part").unwrap();
    typ(&mut app, if part == 1 { "<Down><Tab>" } else { "<Tab>" });
    assert!(text(&app, "Welcome.md").ends_with("[[Other#Part]]"));
    // closed for what is typed; open again once that changes
    typ(&mut app, " [[Pl<Esc>");
    assert_eq!(
        (app.ctx(), app.editor().unwrap().vim()),
        (Ctx::Editor(Vim::Insert), Vim::Insert),
        "Esc closes the list, not insert mode"
    );
    typ(&mut app, "a");
    assert_eq!(app.offer().unwrap().items[0].0, "Plan");
    typ(&mut app, "<Esc><Esc>");
    assert_eq!(app.editor().unwrap().vim(), Vim::Normal);
    // a slash command takes the place of what was typed
    typ(&mut app, "o/task<Enter>milk");
    assert!(
        text(&app, "Welcome.md").ends_with("\n- [ ] milk"),
        "{}",
        text(&app, "Welcome.md")
    );
}

/// The note changed on disk with no edit here: the editor shows the new text, its cursor on
/// the same line; the core's own changes (a task checked by a command) the same.
#[test]
fn an_outside_change_reloads_the_editor() {
    let (d, mut app) = app("ed-reload", NOTES, 80, 12);
    typ(&mut app, "ejjjw");
    let at = cursor(&app);
    assert_eq!((at.row, at.col), (3, 7));
    outside(
        &mut app,
        &d,
        "Welcome.md",
        "# Welcome\n\nfirst line\nsecond line changed\nthird\n",
    );
    assert_eq!(
        buffer(&app),
        "# Welcome\n\nfirst line\nsecond line changed\nthird\n"
    );
    assert_eq!(cursor(&app), at);
    typ(&mut app, "x");
    assert_eq!(
        text(&app, "Welcome.md"),
        "# Welcome\n\nfirst line\nsecond ine changed\nthird\n"
    );
    // a command of the core
    app.run(Command::InsertText {
        rel: "Welcome.md".into(),
        at: Some(0),
        text: "- [ ] task".into(),
    });
    assert!(
        buffer(&app).starts_with("- [ ] task\n# Welcome"),
        "{}",
        buffer(&app)
    );
    app.run(Command::ToggleTask {
        rel: "Welcome.md".into(),
        line: 0,
    });
    assert_eq!(buffer(&app), text(&app, "Welcome.md"));
    assert!(buffer(&app).starts_with("- [x] task"));
}

#[test]
fn a_conflict_is_asked_and_both_answers_are_kept() {
    let (d, mut app) = app("ed-conflict", NOTES, 80, 16);
    let disk = |n: &str| fs::read_to_string(d.vault().join(n)).unwrap();
    typ(&mut app, "eGAmine<Esc>");
    app.run(Command::Open {
        rel: "Plan.md".into(),
        new_tab: true,
    });
    typ(&mut app, "eA mine<Esc>");
    outside(&mut app, &d, "Welcome.md", "theirs");
    outside(&mut app, &d, "Plan.md", "plan theirs");
    assert_eq!(app.ctx(), Ctx::Conflict);
    let s = screen(&app);
    assert!(
        s.contains("File changed on disk")
            && s.contains("“Welcome.md” was changed by another program")
            && s.contains("r Reload")
            && s.contains("o Overwrite"),
        "{s}"
    );
    app.tick(Instant::now() + AUTOSAVE * 10);
    assert_eq!(
        (disk("Welcome.md").as_str(), disk("Plan.md").as_str()),
        ("theirs", "plan theirs"),
        "nothing is saved before the answer"
    );
    typ(&mut app, "qx<Esc>i");
    assert!(
        !app.quit && app.core.vault.conflicts().len() == 2 && app.core.ws.tabs.len() == 2,
        "no other key is taken"
    );
    typ(&mut app, "o");
    assert_eq!(
        disk("Welcome.md"),
        "# Welcome\n\nfirst line\nsecond line\nmine"
    );
    assert!(
        screen(&app).contains("“Plan.md” was changed"),
        "then the next one"
    );
    typ(&mut app, "r");
    assert!(app.core.vault.conflicts().is_empty() && app.ctx() == Ctx::Editor(Vim::Normal));
    assert_eq!(
        (
            text(&app, "Plan.md").as_str(),
            buffer(&app).as_str(),
            disk("Plan.md").as_str()
        ),
        ("plan theirs", "plan theirs", "plan theirs")
    );
}

/// The note renamed while it is edited: the editor goes with it, and what is typed then goes
/// to the note in its new place.
#[test]
fn the_editor_follows_a_rename() {
    let (d, mut app) = app("ed-rename", NOTES, 80, 12);
    typ(&mut app, "ejjA!<Esc>");
    let at = cursor(&app);
    app.run(Command::Rename {
        rel: "Welcome.md".into(),
        name: "Hello".into(),
    });
    assert_eq!(app.core.ws.tab(), Tab::Note("Hello.md".into()));
    assert_eq!(
        (app.editor().unwrap().rel.as_path(), cursor(&app)),
        (Path::new("Hello.md"), at)
    );
    typ(&mut app, "A?<Esc><C-s>");
    assert_eq!(
        fs::read_to_string(d.vault().join("Hello.md")).unwrap(),
        "# Welcome\n\nfirst line!?\nsecond line\n"
    );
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
    app.run(Command::Open {
        rel: "Bad.md".into(),
        new_tab: false,
    });
    assert!(app.unreadable());
    for k in ["i", "e", "<C-e>"] {
        typ(&mut app, k);
        assert!(
            app.editor().is_none()
                && app
                    .msg
                    .as_ref()
                    .is_some_and(|m| m.text.contains("could not be read")),
            "{k}"
        );
    }
    let s = screen(&app);
    assert!(
        s.contains("“Bad.md” could not be read") && s.lines().last().unwrap().starts_with(" READ"),
        "{s}"
    );
    assert_eq!(
        fs::read(d.vault().join("Bad.md")).unwrap(),
        [0xff, 0xfe, b'x']
    );
}

/// A save that fails keeps the edit: the error is shown, the editor says unsaved until a
/// save goes through.
#[test]
fn a_failed_save_keeps_the_edit() {
    let (d, mut app) = app("ed-fail", NOTES, 80, 12);
    typ(&mut app, "eAx<Esc>");
    notes_core::test_hooks::DENY_SAVE.set(true);
    typ(&mut app, "<C-s>");
    notes_core::test_hooks::DENY_SAVE.set(false);
    let m = app.msg.clone().expect("the error");
    assert!(
        m.error && m.file.as_deref() == Some(Path::new("Welcome.md")),
        "{m:?}"
    );
    assert!(
        screen(&app)
            .lines()
            .last()
            .unwrap()
            .starts_with(" NORMAL  ● unsaved")
    );
    assert_eq!(
        text(&app, "Welcome.md"),
        "# Welcomex\n\nfirst line\nsecond line\n"
    );
    typ(&mut app, "<C-s>");
    assert!(
        app.msg
            .as_ref()
            .is_some_and(|m| !m.error && m.text == "All saved.")
            && app.core.vault.dirty().is_empty(),
        "the error is over"
    );
    assert!(
        screen(&app)
            .lines()
            .last()
            .unwrap()
            .starts_with(" NORMAL  saved")
    );
    assert_eq!(
        fs::read_to_string(d.vault().join("Welcome.md")).unwrap(),
        "# Welcomex\n\nfirst line\nsecond line\n"
    );
}

/// Esc in normal mode is the reading view, at the cursor's line; `e` comes back to the same
/// cursor (and `i` in insert mode). Ctrl-e makes the tab a reading view in the session, as
/// the window's toggle, and back.
#[test]
fn leaving_and_coming_back_keeps_the_cursor() {
    let (_d, mut app) = app("ed-leave", NOTES, 80, 12);
    typ(&mut app, "ejjjll");
    assert_eq!(
        (app.editor().map(|e| e.vim()), app.ctx()),
        (Some(Vim::Normal), Ctx::Editor(Vim::Normal))
    );
    typ(&mut app, "<Esc>");
    assert!(
        app.editor().is_none()
            && app.ctx() == Ctx::Main
            && screen(&app).lines().last().unwrap().starts_with(" READ")
    );
    assert_eq!(
        app.core.ws.mode(),
        Mode::Live,
        "the session keeps the tab as it was"
    );
    typ(&mut app, "e");
    assert_eq!(cursor(&app), Index2::new(3, 2));
    typ(&mut app, "<Esc>i");
    assert_eq!(
        (cursor(&app), app.editor().unwrap().vim()),
        (Index2::new(3, 2), Vim::Insert)
    );
    typ(&mut app, "<C-e>");
    assert!(app.editor().is_none() && app.core.ws.mode() == Mode::Reading);
    typ(&mut app, "<C-e>");
    // (leaving insert mode moved it one to the left, as Esc in vim)
    assert_eq!(
        (app.editor().is_some(), app.core.ws.mode(), cursor(&app)),
        (true, Mode::Live, Index2::new(3, 1))
    );
    // a half typed `d` is not carried over to the next visit
    typ(&mut app, "d<Esc>ed");
    assert_eq!(
        text(&app, "Welcome.md"),
        "# Welcome\n\nfirst line\nsecond line\n"
    );
}

/// Each tab keeps its editor (cursor, undo) while it lives; closing the tab saves it.
#[test]
fn tabs_keep_their_editors() {
    let (d, mut app) = app("ed-tabs", NOTES, 80, 12);
    typ(&mut app, "ejjA one<Esc>");
    app.run(Command::Open {
        rel: "Other.md".into(),
        new_tab: true,
    });
    typ(&mut app, "eGA two<Esc>");
    typ(&mut app, "<C-PgUp>");
    assert_eq!((app.core.ws.active, cursor(&app)), (0, Index2::new(2, 13)));
    typ(&mut app, "u");
    assert_eq!(
        text(&app, "Welcome.md"),
        "# Welcome\n\nfirst line\nsecond line\n",
        "its own undo"
    );
    typ(&mut app, "<C-PgDn>");
    assert_eq!(app.core.ws.active, 1);
    typ(&mut app, "<C-w>c");
    assert_eq!(app.core.ws.tabs.len(), 1);
    assert!(
        fs::read_to_string(d.vault().join("Other.md"))
            .unwrap()
            .ends_with("text two\n")
            || fs::read_to_string(d.vault().join("Other.md"))
                .unwrap()
                .ends_with(" two")
    );
    assert_eq!(app.editors.len(), 1);
}

/// `Ctrl-w` and a direction go to another panel, the editor staying as it is; Tab too.
#[test]
fn window_keys_move_the_focus() {
    let (_d, mut app) = app("ed-window", NOTES, 100, 12);
    typ(&mut app, "i<Esc>");
    typ(&mut app, "<C-w>");
    assert_eq!(app.ctx(), Ctx::Window);
    assert!(screen(&app).contains("Ctrl-w: h left, l right"));
    typ(&mut app, "h");
    assert_eq!((app.focus, app.editor().is_some()), (Focus::Tree, true));
    assert!(screen(&app).lines().last().unwrap().starts_with(" NORMAL"));
    typ(&mut app, "<Tab>");
    assert_eq!(app.ctx(), Ctx::Editor(Vim::Normal));
    typ(&mut app, "<C-w>z"); // anything else: nothing
    assert_eq!(
        (app.ctx(), app.focus),
        (Ctx::Editor(Vim::Normal), Focus::Main)
    );
    typ(&mut app, "<Tab>");
    assert_eq!(app.focus, Focus::Tree);
}

/// A note in the status bar goes with the next key that does something; an error stays.
#[test]
fn a_note_goes_with_the_next_key() {
    let (_d, mut app) = app(
        "ed-note",
        &[("Welcome.md", "no links"), ("Long.md", "x\n")],
        80,
        12,
    );
    typ(&mut app, "<Enter>");
    assert!(
        app.msg
            .as_ref()
            .is_some_and(|m| m.text.contains("Move to a link or a task first"))
    );
    typ(&mut app, "j");
    assert!(app.msg.is_none());
    typ(&mut app, "n");
    assert!(app.msg.is_some());
    typ(&mut app, "e");
    assert!(app.msg.is_none(), "editing is doing something");
    app.take_in(vec![Effect::Error {
        msg: "bad".into(),
        file: None,
    }]);
    typ(&mut app, "j");
    assert!(app.msg.as_ref().is_some_and(|m| m.error), "an error stays");
}

/// Quitting saves what was typed; a yank goes to the system clipboard as OSC 52.
#[test]
fn quitting_saves_and_yanks_reach_the_clipboard() {
    let (d, mut app) = app("ed-quit", NOTES, 80, 12);
    typ(&mut app, "eyy");
    assert_eq!(
        app.clip.take_out(),
        [format!("\x1b]52;c;{}\x07", base64(b"# Welcome\n"))],
        "a line as vim yanks it"
    );
    typ(&mut app, "pAnew<Esc>");
    assert!(
        text(&app, "Welcome.md").starts_with("# Welcome\n# Welcomenew\n"),
        "{}",
        text(&app, "Welcome.md")
    );
    app.paste("pasted".into());
    assert!(app.clip.take_out().is_empty(), "a paste is not sent back");
    typ(&mut app, "<C-c>");
    assert!(app.quit);
    assert!(
        fs::read_to_string(d.vault().join("Welcome.md"))
            .unwrap()
            .contains("Welcomenewpasted")
    );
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
    assert!(
        b[(23, 2)].symbol() == "#"
            && b[(23, 2)].modifier.contains(ratatui::style::Modifier::BOLD)
            && !b[(23, 4)].modifier.contains(ratatui::style::Modifier::BOLD)
    );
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

const PROSE: &str = "Notes are prose: a paragraph is one long line, and the editor wraps it at the blanks between words, never inside a word, so that it reads as the reading view does.";

/// The cursor on the screen as last drawn (column, row).
fn on_screen(app: &App) -> (u16, u16) {
    let _ = screen(app);
    let p = app
        .editor()
        .unwrap()
        .state
        .borrow()
        .cursor_screen_position()
        .expect("drawn");
    (p.x, p.y)
}

/// A long line of prose wraps at the blanks between words, in the column of the note; the
/// text stays one line (nothing is written for it). `$`, `gj`, `gk` move over the rows as
/// shown, `j` to the next line of the text, and the wheel three rows.
#[test]
fn a_long_line_wraps_at_words() {
    let note = format!("# Wrap\n\n{PROSE}\n\n- one\n");
    let (d, mut app) = app("ed-wrap", &[("Welcome.md", &note)], 60, 12);
    typ(&mut app, "e");
    let s = screen(&app);
    let rows: Vec<&str> = s
        .lines()
        .skip(4)
        .take(5)
        .map(|l| l.split_once('│').map_or("", |(_, r)| r.trim()))
        .collect();
    assert_eq!(
        rows,
        [
            "Notes are prose: a paragraph is one",
            "long line, and the editor wraps it",
            "at the blanks between words, never",
            "inside a word, so that it reads as",
            "the reading view does."
        ],
        "{s}"
    );
    assert_eq!(text(&app, "Welcome.md"), note, "the text is not changed");
    app.tick(Instant::now() + AUTOSAVE * 3);
    assert_eq!(
        fs::read_to_string(d.vault().join("Welcome.md")).unwrap(),
        note
    );
    // `$`: the last char of the line, on the last row
    typ(&mut app, "jj$");
    assert_eq!(cursor(&app), Index2::new(2, PROSE.chars().count() - 1));
    let b = super::buffer(&app);
    let (x, y) = find(&b, "the reading view does.").unwrap();
    assert_eq!(on_screen(&app), (x + 21, y));
    // screen rows: the same column a row up and down; `j` the next line of the text
    typ(&mut app, "0gj");
    assert_eq!(cursor(&app), Index2::new(2, PROSE.find("long").unwrap()));
    typ(&mut app, "3lgjgj");
    assert_eq!(
        cursor(&app),
        Index2::new(2, PROSE.find("ide a word").unwrap())
    );
    typ(&mut app, "gk");
    assert_eq!(
        cursor(&app),
        Index2::new(2, PROSE.find("the blanks").unwrap())
    );
    typ(&mut app, "g0");
    assert_eq!(
        cursor(&app),
        Index2::new(2, PROSE.find("at the blanks").unwrap())
    );
    typ(&mut app, "j");
    assert_eq!(cursor(&app).row, 3);
    // the wheel: three screen rows of the wrapped line
    typ(&mut app, "k0");
    let (_, y) = on_screen(&app);
    app.apply(Act::Wheel {
        x: 30,
        y,
        down: true,
    });
    assert_eq!(
        cursor(&app),
        Index2::new(2, PROSE.find("inside a word").unwrap())
    );
}

/// The completion opens under what is typed also on a wrapped row of a long line.
#[test]
fn the_completion_goes_with_a_wrapped_row() {
    let (_d, mut app) = app(
        "ed-wrap-complete",
        &[("Welcome.md", PROSE), ("Plan.md", "plan")],
        60,
        16,
    );
    typ(&mut app, "eA [[Pl");
    assert_eq!(app.ctx(), Ctx::Complete);
    let (cx, cy) = on_screen(&app);
    let b = super::buffer(&app);
    assert_eq!(
        find(&b, "the reading view does. [[Pl").map(|(_, y)| y),
        Some(cy),
        "the cursor on the line's last row"
    );
    let (bx, by) = find(&b, "┌").expect("the list");
    assert_eq!(by, cy + 1, "under the cursor's row");
    assert!(bx <= cx && cx - bx <= 6, "under what is typed: {bx} {cx}");
    assert_eq!(find(&b, "│ Plan").map(|(_, y)| y), Some(cy + 2));
    // taken: the link is marked where it is, on the wrapped row (`md::source_marks`)
    typ(&mut app, "<Enter> and #tag<Esc>");
    let b = super::buffer(&app);
    let (lx, ly) = find(&b, "[[Plan]]").unwrap();
    assert_eq!(ly, cy, "{}", screen(&app));
    let underlined = |x: u16| {
        b[(x, ly)]
            .modifier
            .contains(ratatui::style::Modifier::UNDERLINED)
    };
    assert!((lx..lx + 8).all(underlined) && !underlined(lx - 2) && !underlined(lx + 9));
    // (and the selection of visual mode, over rows)
    typ(&mut app, "0vgj");
    let b = super::buffer(&app);
    let (sx, sy) = find(&b, "Notes are prose").unwrap();
    let marked = |x: u16, y: u16| {
        b[(x, y)]
            .modifier
            .contains(ratatui::style::Modifier::REVERSED)
    };
    assert!(
        marked(sx, sy) && marked(sx + 20, sy) && marked(sx + 34, sy),
        "the first row whole"
    );
}

/// Counts, operators and text objects through the app's keys: what they do is the core's text
/// at once, and `u` takes it back.
#[test]
fn vim_changes_with_counts() {
    let (_d, mut app) = app(
        "ed-vim",
        &[(
            "Welcome.md",
            "abcdef ghi\none\ntwo\nthree\n- item\nfirst\n   second",
        )],
        80,
        12,
    );
    typ(&mut app, "e3x");
    assert!(text(&app, "Welcome.md").starts_with("def ghi\n"));
    typ(&mut app, "j2dd");
    assert_eq!(
        text(&app, "Welcome.md"),
        "def ghi\nthree\n- item\nfirst\n   second"
    );
    typ(&mut app, "u");
    assert_eq!(
        text(&app, "Welcome.md"),
        "def ghi\none\ntwo\nthree\n- item\nfirst\n   second"
    );
    typ(&mut app, "ggwciwxyz<Esc>");
    assert!(
        text(&app, "Welcome.md").starts_with("def xyz\n"),
        "{}",
        text(&app, "Welcome.md")
    );
    // `>>` shifts a list item as Tab does (`edit::indent_line`), `<<` back
    typ(&mut app, "4j>>");
    assert!(
        text(&app, "Welcome.md").contains("\n\t- item\n"),
        "{}",
        text(&app, "Welcome.md")
    );
    typ(&mut app, "<<><<>");
    assert!(text(&app, "Welcome.md").contains("\n- item\n"));
    // J joins with one space, the next line's indent gone
    typ(&mut app, "jJ");
    assert!(
        text(&app, "Welcome.md").ends_with("\nfirst second"),
        "{}",
        text(&app, "Welcome.md")
    );
    // (the cursor is on the space J put in)
    typ(&mut app, "d3w");
    assert!(
        text(&app, "Welcome.md").ends_with("\nfirst"),
        "d3w past the end: to the line's end"
    );
}

/// `.` repeats an insert with what the app did in it (Enter continuing the list, Tab
/// indenting the item, a completion taken), and `u` takes such an insert back in one step.
#[test]
fn dot_and_undo_take_the_apps_own_edits() {
    let (_d, mut app) = app(
        "ed-dot",
        &[("Welcome.md", "- one\n- two"), ("Plan.md", "plan")],
        80,
        12,
    );
    typ(&mut app, "eA<Enter>new<Esc>");
    assert_eq!(text(&app, "Welcome.md"), "- one\n- new\n- two");
    typ(&mut app, "j.");
    assert_eq!(text(&app, "Welcome.md"), "- one\n- new\n- two\n- new");
    typ(&mut app, "u");
    assert_eq!(
        text(&app, "Welcome.md"),
        "- one\n- new\n- two",
        "the insert in one step"
    );
    typ(&mut app, "u");
    assert_eq!(text(&app, "Welcome.md"), "- one\n- two");
    typ(&mut app, "ggA<Enter><Tab>x<Esc>");
    assert_eq!(text(&app, "Welcome.md"), "- one\n\t- x\n- two");
    typ(&mut app, "G.");
    assert_eq!(text(&app, "Welcome.md"), "- one\n\t- x\n- two\n\t- x");
    // a completion taken
    typ(&mut app, "ggA see [[Pl<Enter><Esc>");
    assert_eq!(
        text(&app, "Welcome.md"),
        "- one see [[Plan]]\n\t- x\n- two\n\t- x"
    );
    typ(&mut app, "j.");
    assert_eq!(
        text(&app, "Welcome.md"),
        "- one see [[Plan]]\n\t- x see [[Plan]]\n- two\n\t- x"
    );
    typ(&mut app, "u");
    assert_eq!(
        text(&app, "Welcome.md"),
        "- one see [[Plan]]\n\t- x\n- two\n\t- x"
    );
}

/// In a short view the cursor's row stays in sight, over lines that wrap to more rows than
/// the view has.
#[test]
fn a_short_view_follows_the_cursor() {
    let note = format!("# Top\n\n{PROSE}\n\n{PROSE}\n\nend");
    let (_d, mut app) = app("ed-scroll", &[("Welcome.md", &note)], 60, 7);
    typ(&mut app, "e");
    let row_of_cursor = |app: &App| {
        let (_, y) = on_screen(app);
        screen(app)
            .lines()
            .nth(y as usize)
            .unwrap()
            .split_once('│')
            .map_or(String::new(), |(_, r)| r.trim().to_string())
    };
    typ(&mut app, "G");
    assert_eq!(row_of_cursor(&app), "end");
    typ(&mut app, "kk$");
    assert_eq!(row_of_cursor(&app), "the reading view does.");
    typ(&mut app, "0");
    assert_eq!(row_of_cursor(&app), "Notes are prose: a paragraph is one");
    typ(&mut app, "gg");
    assert_eq!(row_of_cursor(&app), "# Top");
    for _ in 0..12 {
        typ(&mut app, "gj");
        let (_, y) = on_screen(&app);
        assert!((2..6).contains(&y), "in the view: {y}\n{}", screen(&app));
    }
    typ(&mut app, "<C-d><C-u><C-f><C-b>");
    let (_, y) = on_screen(&app);
    assert!((2..6).contains(&y));
}

/// A paste of the terminal in insert mode is typed text: it goes in where the cursor is and
/// the cursor comes after it, so what is typed next follows it; it is the core's text at
/// once and saved. One undo step with its insert session, and `.` types it again.
#[test]
fn a_paste_in_insert_mode_goes_in_at_the_cursor() {
    let (d, mut app) = app(
        "ed-paste",
        &[("A.md", "abcd\nsecond"), ("B.md", "ab")],
        80,
        12,
    );
    app.run(Command::Open {
        rel: "A.md".into(),
        new_tab: false,
    });
    typ(&mut app, "ei");
    app.paste("XY".into());
    assert_eq!(
        (buffer(&app).as_str(), cursor(&app), app.ctx()),
        (
            "XYabcd\nsecond",
            Index2::new(0, 2),
            Ctx::Editor(Vim::Insert)
        )
    );
    assert!(app.clip.take_out().is_empty(), "a paste is not sent back");
    typ(&mut app, "Z");
    assert_eq!(text(&app, "A.md"), "XYZabcd\nsecond");
    typ(&mut app, "<Esc><C-s>");
    assert_eq!(
        fs::read_to_string(d.vault().join("A.md")).unwrap(),
        "XYZabcd\nsecond"
    );
    typ(&mut app, "j0.");
    assert_eq!(text(&app, "A.md"), "XYZabcd\nXYZsecond");
    typ(&mut app, "uu");
    assert_eq!(
        (text(&app, "A.md").as_str(), buffer(&app).as_str()),
        ("abcd\nsecond", "abcd\nsecond")
    );

    // inside a line: several lines, chars of any width, the line breaks a terminal sends
    typ(&mut app, "ggllli");
    app.paste("ä😀\r\nzwei\rdrei\n".into());
    assert_eq!(
        (buffer(&app).as_str(), cursor(&app)),
        ("abcä😀\nzwei\ndrei\nd\nsecond", Index2::new(3, 0))
    );
    typ(&mut app, "!<Esc>");
    assert_eq!(text(&app, "A.md"), "abcä😀\nzwei\ndrei\n!d\nsecond");
    typ(&mut app, "u");
    assert_eq!(text(&app, "A.md"), "abcd\nsecond");

    // normal mode: put as `p` does, after the cursor's char; visual mode: over the selection
    typ(&mut app, "gg0");
    app.paste("XY".into());
    assert_eq!(
        (text(&app, "A.md").as_str(), cursor(&app)),
        ("aXYbcd\nsecond", Index2::new(0, 2))
    );
    typ(&mut app, "0vl");
    app.paste("ö\r\n".into());
    assert_eq!(text(&app, "A.md"), "ö\nYbcd\nsecond");
    assert!(!buffer(&app).contains('\r'));
}

/// A note with `\r\n` line ends keeps them through a paste, whatever line breaks the pasted
/// text has: the buffer holds `\n` alone, the file is written in its style.
#[test]
fn a_paste_keeps_the_line_ends_of_the_note() {
    let (d, mut app) = app("ed-paste-crlf", &[("A.md", "one\r\ntwo\r\n")], 80, 12);
    app.run(Command::Open {
        rel: "A.md".into(),
        new_tab: false,
    });
    typ(&mut app, "eA");
    app.paste("X\r\nY\rZ\nÄ".into());
    assert_eq!(
        (buffer(&app).as_str(), cursor(&app)),
        ("oneX\nY\nZ\nÄ\ntwo\n", Index2::new(3, 1))
    );
    typ(&mut app, "!<Esc><C-s>");
    assert_eq!(
        fs::read_to_string(d.vault().join("A.md")).unwrap(),
        "oneX\r\nY\r\nZ\r\nÄ!\r\ntwo\r\n"
    );
    typ(&mut app, "u<C-s>");
    assert_eq!(
        fs::read_to_string(d.vault().join("A.md")).unwrap(),
        "one\r\ntwo\r\n"
    );
}

/// A count of any size typed in the editor: a motion ends in the text, and a put that would
/// make the note enormous is not done (edtui's `MAX_COUNT`, `MAX_GROWTH`); the note stays.
#[test]
fn huge_counts_leave_the_note_alone() {
    let (_d, mut app) = app("ed-counts", NOTES, 80, 12);
    typ(&mut app, "e99999999999999999999999999j");
    assert_eq!(cursor(&app).row, 4);
    typ(&mut app, "99999999999999999999999999k2j");
    assert_eq!(cursor(&app).row, 2);
    typ(&mut app, "yy99999999999999999999999999p");
    assert_eq!(
        (text(&app, "Welcome.md").as_str(), cursor(&app).row),
        ("# Welcome\n\nfirst line\nsecond line\n", 2)
    );
    assert!(app.core.vault.dirty().is_empty(), "nothing was changed");
    typ(&mut app, "3p");
    assert_eq!(
        text(&app, "Welcome.md"),
        "# Welcome\n\nfirst line\nfirst line\nfirst line\nfirst line\nsecond line\n"
    );
}

/// What was half typed of a command when another program replaced the note (an operator
/// that waits for its motion, a count, a `g`, an `f` that waits for its char) is dropped
/// with the text it was typed at: the next key is a command of its own, and changes nothing
/// of the text taken over unless it would by itself.
#[test]
fn a_reload_drops_what_was_half_typed_of_a_command() {
    let (d, mut app) = app(
        "ed-reload-keys",
        &[("A.md", "one two three\nsecond line\nthird\n")],
        80,
        12,
    );
    app.run(Command::Open {
        rel: "A.md".into(),
        new_tab: false,
    });
    typ(&mut app, "e");
    let mut n = 0;
    let mut replaced = |app: &mut App| {
        n += 1;
        let new = format!("new{n} words here\nline two\nline three\nline four\n");
        outside(app, &d, "A.md", &new);
        assert_eq!(buffer(app), new, "taken over");
        new
    };
    // `d`, then `w`: a move of one word, nothing deleted
    typ(&mut app, "d");
    let new = replaced(&mut app);
    typ(&mut app, "w");
    assert_eq!(
        (buffer(&app), text(&app, "A.md"), cursor(&app)),
        (new.clone(), new, Index2::new(0, 5))
    );
    assert!(app.core.vault.dirty().is_empty(), "nothing was changed");
    // a count, then `j`: one line down, not three; a count after an operator (`d2`), then
    // `j`: one more, nothing deleted
    typ(&mut app, "3");
    let new = replaced(&mut app);
    typ(&mut app, "j");
    assert_eq!((text(&app, "A.md"), cursor(&app).row), (new, 1));
    typ(&mut app, "d2");
    let new = replaced(&mut app);
    typ(&mut app, "j");
    assert_eq!((text(&app, "A.md"), cursor(&app).row), (new, 2));
    // `g` (of `gg`), then `g`: the first of a new `gg`, which the second ends
    typ(&mut app, "g");
    let new = replaced(&mut app);
    typ(&mut app, "g");
    assert_eq!(cursor(&app).row, 2);
    typ(&mut app, "g");
    assert_eq!((text(&app, "A.md"), cursor(&app).row), (new, 0));
    // `df`, then `w`: not "delete up to the next w", a move
    typ(&mut app, "df");
    let new = replaced(&mut app);
    typ(&mut app, "w");
    assert_eq!((text(&app, "A.md"), cursor(&app)), (new, Index2::new(0, 5)));
    // a command typed whole after it works as ever
    typ(&mut app, "dw");
    assert_eq!(
        text(&app, "A.md"),
        "new5 here\nline two\nline three\nline four\n"
    );
}

/// Whole lines the terminal pastes in normal mode go below the cursor's line as `p` puts
/// them, also below the last line; the cursor on the first of them. One undo step, `.` puts
/// them again, the register holds them for `p`, and nothing is sent back to the terminal.
#[test]
fn a_paste_of_whole_lines_in_normal_mode_goes_below_the_line_also_the_last() {
    let (_d, mut app) = app("ed-paste-lines", &[("A.md", "one\ntwo")], 80, 12);
    app.run(Command::Open {
        rel: "A.md".into(),
        new_tab: false,
    });
    typ(&mut app, "eGl");
    app.paste("\n  new\r\nlines".into());
    assert_eq!(
        (text(&app, "A.md").as_str(), cursor(&app), app.ctx()),
        (
            "one\ntwo\n  new\nlines",
            Index2::new(2, 2),
            Ctx::Editor(Vim::Normal)
        )
    );
    assert_eq!(buffer(&app), text(&app, "A.md"));
    assert!(app.clip.take_out().is_empty(), "a paste is not sent back");
    typ(&mut app, "u");
    assert_eq!(text(&app, "A.md"), "one\ntwo");
    // below a line in the middle, and again with `.`; `p` and `P` put the same lines
    typ(&mut app, "gg");
    app.paste("\nX".into());
    assert_eq!(
        (text(&app, "A.md").as_str(), cursor(&app)),
        ("one\nX\ntwo", Index2::new(1, 0))
    );
    typ(&mut app, "G.");
    assert_eq!(
        (text(&app, "A.md").as_str(), cursor(&app)),
        ("one\nX\ntwo\nX", Index2::new(3, 0))
    );
    typ(&mut app, "p");
    assert_eq!(
        (text(&app, "A.md").as_str(), cursor(&app)),
        ("one\nX\ntwo\nX\nX", Index2::new(4, 0))
    );
    typ(&mut app, "ggP");
    assert_eq!(text(&app, "A.md"), "X\none\nX\ntwo\nX\nX");
    typ(&mut app, "uuuu");
    assert_eq!(
        (text(&app, "A.md").as_str(), buffer(&app).as_str()),
        ("one\ntwo", "one\ntwo")
    );
    assert!(app.clip.take_out().is_empty());
    // chars, as before: after the cursor's char, the cursor on the last of them; into an
    // empty note; several lines of chars leave the cursor at their start, as `p` does
    typ(&mut app, "gg0");
    app.paste("AB".into());
    assert_eq!(
        (text(&app, "A.md").as_str(), cursor(&app)),
        ("oABne\ntwo", Index2::new(0, 2))
    );
    typ(&mut app, "u");
    app.paste("A\nB".into());
    assert_eq!(
        (text(&app, "A.md").as_str(), cursor(&app)),
        ("oA\nBne\ntwo", Index2::new(0, 1))
    );
    typ(&mut app, "uggdGdd");
    assert_eq!(text(&app, "A.md"), "");
    app.paste("\nonly".into());
    assert_eq!(text(&app, "A.md"), "\nonly");
}

/// The editors of other notes are not looked at with every key: a buffer is compared with
/// its note's text only when that note holds another text (`Note::rev`), though every edit
/// makes the vault another one (`Vault::made_from`). Two tabs of the same note follow each
/// other, and what changes a note otherwise (another program, a read of the vault, a move,
/// a command) reaches its editor.
#[test]
fn an_edit_compares_no_buffer_of_another_note() {
    let files: &[(&str, &str)] = &[
        ("A.md", "a\n"),
        ("B.md", "b\n"),
        ("C.md", "c\n"),
        ("Sub/keep.md", "k"),
    ];
    let (d, mut app) = app("ed-pull", files, 80, 12);
    app.run(Command::Open {
        rel: "A.md".into(),
        new_tab: false,
    });
    typ(&mut app, "e");
    for rel in ["B.md", "C.md"] {
        app.run(Command::Open {
            rel: rel.into(),
            new_tab: true,
        });
        typ(&mut app, "e");
    }
    // (a second tab of A, as a session can hold one: opening a note goes to the tab it has)
    let mode = app.core.ws.tabs[0].mode;
    app.core.ws.tabs.push(notes_core::workspace::TabS::new(
        Tab::Note("A.md".into()),
        mode,
    ));
    app.core.ws.active = 3;
    typ(&mut app, "e");
    assert_eq!(app.editors.len(), 4);
    let buffers = |app: &App| -> Vec<(String, String)> {
        let mut all: Vec<(String, String)> = app
            .editors
            .values()
            .map(|e| (e.rel.to_string_lossy().into_owned(), e.text()))
            .collect();
        all.sort();
        all
    };
    let in_step = |app: &App| {
        for e in app.editors.values() {
            assert_eq!(
                e.text(),
                text(app, &e.rel.to_string_lossy()),
                "{}",
                e.rel.display()
            );
        }
    };

    // typing in C (one tab of it): 40 keys, each an edit of the vault, and no buffer compared
    app.run(Command::Open {
        rel: "C.md".into(),
        new_tab: false,
    });
    assert!(app.editor().is_some_and(|e| e.rel == Path::new("C.md")));
    let (was, made) = (app.compared, app.core.vault.made_from());
    typ(&mut app, "i");
    for _ in 0..10 {
        typ(&mut app, "word");
    }
    typ(&mut app, "<Esc>");
    assert_ne!(app.core.vault.made_from(), made);
    assert_eq!(app.compared - was, 0, "no other note's buffer was compared");
    assert_eq!(text(&app, "C.md"), format!("{}c\n", "word".repeat(10)));
    in_step(&app);
    // moves, undo, a put and a paste there as well
    typ(&mut app, "yyp");
    app.paste("x".into());
    typ(&mut app, "uuggjk");
    assert_eq!(app.compared - was, 0);
    in_step(&app);

    // typing in A: its other tab takes each change (one buffer compared per edit), B and C none
    app.run(Command::Open {
        rel: "A.md".into(),
        new_tab: false,
    });
    let was = app.compared;
    typ(&mut app, "ixyz<Esc>");
    assert_eq!(
        app.compared - was,
        3,
        "the other tab of the same note, once per char typed"
    );
    assert_eq!(
        buffers(&app),
        [
            ("A.md".into(), "xyza\n".into()),
            ("A.md".into(), "xyza\n".into()),
            ("B.md".into(), "b\n".into()),
            ("C.md".into(), format!("{}c\n", "word".repeat(10)))
        ]
    );
    typ(&mut app, "<C-s>");
    assert!(app.core.vault.dirty().is_empty());

    // another program writes B: its editor takes it, and only it is compared
    let was = app.compared;
    outside(&mut app, &d, "B.md", "b outside\n");
    assert_eq!(app.compared - was, 1);
    in_step(&app);
    assert!(buffers(&app).contains(&("B.md".into(), "b outside\n".into())));

    // the vault read again, with every file read anew and one changed meanwhile
    fs::write(d.vault().join("C.md"), "c outside\n").unwrap();
    app.core.vault.forget_stamps();
    let fx = app.core.rescan(&mut app.docs);
    app.take_in(fx);
    in_step(&app);
    assert!(buffers(&app).contains(&("C.md".into(), "c outside\n".into())));
    let was = app.compared;
    typ(&mut app, "ia<Esc>");
    assert_eq!(
        app.compared - was,
        1,
        "the other tab of A alone, after the read as before it"
    );

    // a note moved and renamed: its editors go with it and still follow it
    app.run(Command::Move {
        from: "A.md".into(),
        to_folder: "Sub".into(),
    });
    app.run(Command::Rename {
        rel: "Sub/A.md".into(),
        name: "Z".into(),
    });
    assert_eq!(
        app.editors
            .values()
            .filter(|e| e.rel == Path::new("Sub/Z.md"))
            .count(),
        2
    );
    in_step(&app);
    let was = app.compared;
    typ(&mut app, "ib<Esc>");
    assert_eq!(app.compared - was, 1);
    in_step(&app);
    assert_eq!(text(&app, "Sub/Z.md"), "xybaza\n");

    // a command that changes the text of a note from outside its editor
    app.run(Command::SetText {
        rel: "B.md".into(),
        text: "b by command\n".into(),
    });
    in_step(&app);
    assert!(buffers(&app).contains(&("B.md".into(), "b by command\n".into())));
}

// ---------- the list of a completion, wherever it has to go ----------

/// The frame of the completion list on the screen `b`, if one is drawn: the corners of its
/// border (the notes of these tests draw no other).
fn offered(b: &ratatui::buffer::Buffer) -> Option<ratatui::layout::Rect> {
    let at = |sym: &str| {
        (0..b.area.height)
            .flat_map(|y| (0..b.area.width).map(move |x| (x, y)))
            .find(|p| b[*p].symbol() == sym)
    };
    let ((x, y), (right, _), (_, bottom)) = (at("┌")?, at("┐")?, at("└")?);
    Some(ratatui::layout::Rect {
        x,
        y,
        width: right - x + 1,
        height: bottom - y + 1,
    })
}

/// The rows of the list in the frame `r`: what stands between its sides, and whether it is
/// shown as the entry moved to. Each row is closed by the border where the frame says it is.
fn entries(b: &ratatui::buffer::Buffer, r: ratatui::layout::Rect) -> Vec<(String, bool)> {
    (r.y + 1..r.bottom() - 1)
        .map(|y| {
            assert_eq!(
                (b[(r.x, y)].symbol(), b[(r.right() - 1, y)].symbol()),
                ("│", "│"),
                "the sides of row {y}"
            );
            let cells = (r.x + 1..r.right() - 1).map(|x| &b[(x, y)]);
            let text: String = cells.clone().map(|c| c.symbol()).collect();
            let moved_to = cells
                .filter(|c| c.symbol() != " ")
                .all(|c| c.modifier.contains(ratatui::style::Modifier::REVERSED));
            (text.trim().to_string(), moved_to && !text.trim().is_empty())
        })
        .collect()
}

/// The list is inside the note's place, frame and all.
fn inside(app: &App, r: ratatui::layout::Rect) {
    let main = app.areas().unwrap().main;
    assert!(
        main.x <= r.x && r.right() <= main.right() && main.y <= r.y && r.bottom() <= main.bottom(),
        "{r:?} in {main:?}:\n{}",
        screen(app)
    );
}

/// A heading as long as a `u16` counts, and longer, is offered in a list as wide as the
/// note's place and no wider, cut with an ellipsis: nothing of its width is counted in a
/// `u16` before it is known to fit (it was: `65530 + 4 + 4` columns did not, and the app
/// ended there; a little longer, the width counted began at 0 again and the list was 12
/// columns wide). Its shorter neighbour is moved to and taken, then the long one, whole.
#[test]
fn a_heading_longer_than_a_u16_is_offered_in_a_list_that_fits() {
    // (the length the audit found first, then those around the end of a `u16`, and twice it)
    for len in [
        65530, 65527, 65528, 65531, 65532, 65535, 65536, 65540, 131_070,
    ] {
        let heading = "h".repeat(len);
        let (_d, mut app) = app(
            "complete-long",
            &[
                ("Welcome.md", "body"),
                ("B.md", &format!("# {heading}\n\n## hx\n")),
            ],
            90,
            22,
        );
        typ(&mut app, "eA [[B#h");
        let o = app.offer().expect("the headings of B");
        assert_eq!(
            o.items.iter().map(|(n, _)| n.len()).collect::<Vec<_>>(),
            [4, len + 2],
            "{len}"
        );
        let b = super::buffer(&app);
        let (main, r) = (
            app.areas().unwrap().main,
            offered(&b).unwrap_or_else(|| panic!("a list for {len}:\n{}", screen(&app))),
        );
        inside(&app, r);
        assert_eq!(
            (r.x, r.width, r.height),
            (main.x, main.width, 4),
            "{len}: as wide as the place, both entries in it"
        );
        let rows = entries(&b, r);
        assert_eq!(rows[0], ("B › hx".to_string(), true), "{len}");
        let long = format!("B › {}…", "h".repeat(main.width as usize - 4 - 5));
        assert_eq!(rows[1], (long, false), "{len}: cut to the list");
        // the long one is moved to and taken: the link is all of it
        typ(&mut app, "<Down>");
        assert_eq!(
            entries(&super::buffer(&app), r)
                .iter()
                .map(|e| e.1)
                .collect::<Vec<_>>(),
            [false, true],
            "{len}"
        );
        typ(&mut app, "<Enter>");
        assert_eq!(
            text(&app, "Welcome.md"),
            format!("body [[B#{heading}]]"),
            "{len}"
        );
        assert!(app.offer().is_none() && offered(&super::buffer(&app)).is_none());
    }
}

/// What is typed after `[[` may be longer than a `u16` counts too (a link pasted, a line
/// read from the file): the list starts at the left of the place, where what is typed
/// began long before the row of the cursor, and not at a column counted past the end of a
/// `u16` (`65534 + 2`: the app ended there). The heading it is the start of is longer still,
/// by so much that its own width, counted the old way, came out small and harmless.
#[test]
fn a_query_longer_than_a_u16_is_offered_a_list_that_fits() {
    // (the width that did not fit with the two columns before it first, then those around it)
    for typed in [65534, 65533, 65535, 65536, 65542] {
        // (the query is `B#` and what is typed of the heading)
        let heading = "h".repeat(typed + 20);
        let (_d, mut app) = app(
            "complete-long-query",
            &[
                ("Welcome.md", &format!("[[B#{}", &heading[..typed - 2])),
                ("B.md", &format!("# {heading}")),
            ],
            90,
            22,
        );
        typ(&mut app, "eA");
        assert_eq!(app.offer().expect("the heading typed").query.len(), typed);
        let b = super::buffer(&app);
        let (main, r) = (
            app.areas().unwrap().main,
            offered(&b).unwrap_or_else(|| panic!("a list for {typed}")),
        );
        inside(&app, r);
        assert_eq!((r.x, r.width, r.height), (main.x, main.width, 3), "{typed}");
        assert!(
            entries(&b, r)[0].0.starts_with("B › hhhh") && entries(&b, r)[0].1,
            "{typed}"
        );
        typ(&mut app, "<Enter>");
        assert_eq!(
            text(&app, "Welcome.md"),
            format!("[[B#{heading}]]"),
            "{typed}"
        );
    }
}

/// Headings of signs two columns wide, of letters with their accents and of emoji joined
/// of several, each wider than a `u16` counts: the list is cut between two signs as they are
/// seen (never inside one), its sides stand where its frame says, and Enter takes the
/// heading whole.
#[test]
fn a_long_heading_of_wide_and_joined_signs_is_cut_between_two_of_them() {
    let family = "👨\u{200d}👩\u{200d}👧";
    for (sign, n, cols) in [
        ("界", 32_770, 2),
        ("e\u{301}", 65_540, 1),
        (family, 32_770, 2),
    ] {
        let heading = sign.repeat(n);
        let (_d, mut app) = app(
            "complete-wide",
            &[("Welcome.md", "body"), ("B.md", &format!("# {heading}"))],
            91,
            22,
        );
        typ(&mut app, "eA [[B#");
        assert!(app.offer().is_some());
        let b = super::buffer(&app);
        let (main, r) = (app.areas().unwrap().main, offered(&b).expect("a list"));
        inside(&app, r);
        assert_eq!((r.x, r.width, r.height), (main.x, main.width, 3), "{sign}");
        // `B › `, then as many whole signs as leave a column for the ellipsis
        let room = main.width as usize - 4;
        let whole = (room - 4 - 1) / cols;
        // (a sign two columns wide is one cell, the cell after it is its other half)
        let mut skip = 0;
        let row: String = (r.x + 1..r.right() - 1)
            .filter_map(|x| {
                let s = b[(x, r.y + 1)].symbol();
                let half = std::mem::replace(&mut skip, crate::read::cols(s).saturating_sub(1)) > 0;
                (!half).then_some(s)
            })
            .collect();
        assert_eq!(
            row.trim_end(),
            format!(" B › {}…", sign.repeat(whole)),
            "{sign}"
        );
        typ(&mut app, "<Enter>");
        assert_eq!(
            text(&app, "Welcome.md"),
            format!("body [[B#{heading}]]"),
            "{sign}"
        );
    }
}

/// Ten notes `Plan 0`… to complete to, a note of `lines` lines, the cursor at the end of its
/// line `at` (from 1) in a terminal `w`×`h`, `[[Pl` typed there.
fn offered_at(test: &str, lines: usize, at: usize, w: u16, h: u16, lead: &str) -> (Dir, App) {
    let mut files: Vec<(String, String)> = (0..10)
        .map(|i| (format!("Plan {i}.md"), "p".to_string()))
        .collect();
    files.push(("Welcome.md".into(), vec!["line"; lines].join("\n")));
    let files: Vec<(&str, &str)> = files
        .iter()
        .map(|(f, t)| (f.as_str(), t.as_str()))
        .collect();
    let (d, mut app) = app(test, &files, w, h);
    app.left = false;
    typ(&mut app, &format!("e{at}GA{lead}[[Pl"));
    (d, app)
}

/// At the edges of the note's place the list stays inside it and off the row typed in:
/// under the cursor where it has room, over it at the bottom, against the right side for a
/// cursor there. In the middle of a place too low for all of it on either side it takes the
/// side with more rows, as high as that side (it was drawn from the top over the row typed
/// in), and its entries scroll: each entry moved to is in sight, and Enter takes that one.
#[test]
fn the_list_of_a_completion_stays_inside_the_note_and_off_the_row_typed_in() {
    // the row of the screen the cursor is on, as the frame drawn last left it
    let cursor = |app: &App| {
        app.editor()
            .unwrap()
            .state
            .borrow()
            .cursor_screen_position()
            .expect("drawn")
            .y
    };
    // room below: under the cursor, all eight entries
    let (_d, app) = offered_at("complete-top", 3, 1, 90, 30, " ");
    let (b, main) = (super::buffer(&app), app.areas().unwrap().main);
    let r = offered(&b).unwrap();
    inside(&app, r);
    assert_eq!(
        (cursor(&app), find(&b, "[[Pl").map(|p| p.1), r.y, r.height),
        (main.y, Some(main.y), main.y + 1, 10)
    );
    // the last row of the place: over the cursor, all of it
    let (_d, app) = offered_at("complete-bottom", 27, 27, 90, 30, " ");
    let (b, main) = (super::buffer(&app), app.areas().unwrap().main);
    let r = offered(&b).unwrap();
    inside(&app, r);
    assert_eq!(
        (cursor(&app), r.bottom(), r.height),
        (main.bottom() - 1, main.bottom() - 1, 10)
    );
    // the right side: a line that ends there (one word, as wide as the text of the note
    // goes), the list against the side of the place
    let (_d, app) = offered_at(
        "complete-right",
        3,
        1,
        90,
        30,
        &"_".repeat(crate::views::READABLE - 10),
    );
    let (b, main) = (super::buffer(&app), app.areas().unwrap().main);
    let r = offered(&b).unwrap();
    inside(&app, r);
    assert!(
        find(&b, "_[[Pl").is_some_and(|(x, _)| x + 5 + 12 > main.right() + 4),
        "the cursor is nearer the side than the list is wide:\n{}",
        screen(&app)
    );
    assert_eq!(
        (r.right(), r.width, r.y),
        (main.right(), 12, cursor(&app) + 1),
        "{}",
        screen(&app)
    );

    // the middle of a low place: ten rows of list have room on neither side
    for (h, at, below) in [
        (16, 7, true),
        (16, 5, true),
        (16, 9, false),
        (9, 1, true),
        (9, 6, false),
        (6, 2, false),
        (6, 1, false),
    ] {
        let (_d, mut app) = offered_at("complete-middle", 40.min(h as usize - 3), at, 90, h, " ");
        let main = app.areas().unwrap().main;
        let b = super::buffer(&app);
        let (row, r) = (
            cursor(&app),
            offered(&b).unwrap_or_else(|| panic!("a list in {h} rows:\n{}", screen(&app))),
        );
        inside(&app, r);
        let (over, under) = (row - main.y, main.bottom() - row - 1);
        assert_eq!(row, main.y + at as u16 - 1, "the cursor is on its line");
        if over.max(under) >= 3 {
            // off the row typed in, on the side with more rows, as high as it
            assert_eq!(
                (r.y, r.height),
                if below {
                    (row + 1, under)
                } else {
                    (main.y, over)
                },
                "{h} rows, line {at}:\n{}",
                screen(&app)
            );
            assert!(
                screen(&app).contains("line [[Pl"),
                "what is typed is in sight"
            );
        } else {
            // (no side has room for an entry in its frame: one entry, over the place)
            assert_eq!(
                (r.y, r.height, main.height),
                (main.y, 3, 3),
                "{h} rows, line {at}"
            );
        }
        // every entry moved to is the one in sight as moved to, and the one Enter takes
        let names: Vec<String> = app
            .offer()
            .unwrap()
            .items
            .iter()
            .map(|(n, _)| n.clone())
            .collect();
        assert_eq!(names.len(), 8);
        for (k, name) in names.iter().enumerate() {
            let b = super::buffer(&app);
            let r2 = offered(&b).unwrap();
            assert_eq!(r2, r, "the list stays where it is");
            let rows = entries(&b, r);
            assert_eq!(
                rows.iter()
                    .filter(|e| e.1)
                    .map(|e| e.0.as_str())
                    .collect::<Vec<_>>(),
                [name.as_str()],
                "{h} rows, entry {k}: {rows:?}"
            );
            typ(&mut app, if k + 1 < names.len() { "<Down>" } else { "" });
        }
        // around to the first, back up to the last but one, and that one is taken
        typ(&mut app, "<Down><Up><Up>");
        let rows = entries(&super::buffer(&app), r);
        assert_eq!(
            rows.iter()
                .filter(|e| e.1)
                .map(|e| e.0.clone())
                .collect::<Vec<_>>(),
            [names[6].clone()]
        );
        typ(&mut app, "<Enter>");
        assert_eq!(
            text(&app, "Welcome.md").split('\n').nth(at - 1),
            Some(format!("line [[{}]]", names[6]).as_str())
        );
    }
}
