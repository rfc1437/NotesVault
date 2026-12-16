//! Scripts in the terminal: a `.py` file is shown as a listing and edited in the editor
//! (saved by the core like a note), run with `r`, and what it printed is a page of Markdown
//! in a tab of its own. (That a script really runs is tested where its runner is built:
//! `crates/notes-script`.)
use super::*;
use crate::editor::Vim;
use crate::keys::Ctx;
use notes_core::command::Command;
use notes_core::vault::AUTOSAVE;
use notes_core::workspace::Tab;
use notes_script::{Run, State, scripts_mut};
use std::path::Path;
use std::time::Instant;

const FILES: &[(&str, &str)] = &[
    ("Welcome.md", "# Welcome\n"),
    (
        "Scripts/hello.py",
        "import vault\nprint(len(vault.notes()))\n",
    ),
];
const HELLO: &str = "Scripts/hello.py";

fn open(app: &mut App, rel: &str) {
    app.run(Command::Open {
        rel: rel.into(),
        new_tab: false,
    });
}

fn held(app: &App) -> String {
    app.docs.scripts.text(Path::new(HELLO)).unwrap().to_string()
}

/// A script opens in a tab as a listing of its lines, with the keys that edit and run it.
#[test]
fn a_script_is_shown_as_a_listing() {
    let (_d, mut app) = app("script-list", FILES, 70, 12);
    open(&mut app, HELLO);
    assert_eq!(app.core.ws.tab(), Tab::Script(HELLO.into()));
    let s = screen(&app);
    assert!(
        s.contains("hello.py") && s.contains("Script — r runs it; i, e edit"),
        "{s}"
    );
    assert!(
        s.contains("╭─ python")
            && s.contains("│ import vault")
            && s.contains("│ print(len(vault.notes()))"),
        "{s}"
    );
    assert!(!s.contains("cannot show this"), "{s}");
}

/// The Python of a script is coloured by what each part is, in the listing and in the
/// editor alike; without colours (`NO_COLOR`) the attributes stay.
#[test]
fn a_script_is_coloured() {
    use ratatui::style::{Color, Modifier};
    let files = &[(
        "Scripts/hello.py",
        "import vault  # notes\ndef count():\n\treturn \"n\" * 2\n",
    )];
    let (_d, mut app) = app("script-colour", files, 70, 12);
    app.theme = Theme { color: true };
    open(&mut app, HELLO);
    for editing in [false, true] {
        let b = buffer(&app);
        let fg = |text: &str| {
            b[find(&b, text).unwrap_or_else(|| panic!("no {text:?} on the screen"))].fg
        };
        assert_eq!(
            (fg("import"), fg("def"), fg("return"), fg("\"n\""), fg("2")),
            (
                Color::Magenta,
                Color::Magenta,
                Color::Magenta,
                Color::Green,
                Color::Yellow
            ),
            "editing: {editing}"
        );
        assert_eq!(fg("count"), Color::Cyan, "editing: {editing}");
        assert!(
            b[find(&b, "# notes").unwrap()]
                .modifier
                .contains(Modifier::DIM),
            "editing: {editing}"
        );
        assert_ne!(
            fg("vault"),
            Color::Magenta,
            "a name is plain (editing: {editing})"
        );
        if !editing {
            typ(&mut app, "i");
        }
    }
    typ(&mut app, "<Esc><C-e>");
    app.theme = Theme { color: false };
    let b = buffer(&app);
    assert_eq!(b[find(&b, "import").unwrap()].fg, Color::Reset);
    assert!(
        b[find(&b, "count").unwrap()]
            .modifier
            .contains(Modifier::BOLD)
    );
}

/// `i` edits the script in the editor: what is typed is held with the open scripts, pending
/// in the vault like any edit, and written by the autosave. A new line keeps the indentation
/// (deeper after a `:`), and the tab key types blanks.
#[test]
fn a_script_is_edited_and_saved() {
    let (d, mut app) = app("script-edit", FILES, 70, 14);
    open(&mut app, HELLO);
    typ(&mut app, "i");
    assert_eq!(
        (app.editor().map(|e| e.vim()), app.ctx()),
        (Some(Vim::Insert), Ctx::Editor(Vim::Insert))
    );
    typ(&mut app, "if True:<Enter>pass<Enter><Tab>x = 1<Enter>");
    assert_eq!(
        held(&app),
        "if True:\n    pass\n        x = 1\n        import vault\nprint(len(vault.notes()))\n"
    );
    assert!(app.core.vault.dirty().contains_key(Path::new(HELLO)));
    assert!(
        screen(&app).lines().last().unwrap().contains("unsaved"),
        "{}",
        screen(&app)
    );
    app.tick(Instant::now() + AUTOSAVE * 3);
    assert_eq!(
        fs::read_to_string(d.vault().join(HELLO)).unwrap(),
        held(&app)
    );
    assert!(!app.core.vault.dirty().contains_key(Path::new(HELLO)));
    // back in the listing, the page shows what was typed
    typ(&mut app, "<Esc><C-e>");
    assert!(app.editor().is_none());
    assert!(screen(&app).contains("│ if True:"), "{}", screen(&app));
    // no note was touched, and the script is none
    assert!(app.core.vault.note(Path::new(HELLO)).is_none());
}

/// What a script printed is shown as Markdown under how the run stands; a link in it is
/// followed as in a note.
#[test]
fn output_is_a_page_of_markdown() {
    let (_d, mut app) = app("script-out", FILES, 70, 14);
    scripts_mut(&mut app.core).unwrap().runs.put(Run::stand_in(
        HELLO.into(),
        "# Result\n\n- one: [[Welcome]]\n\n| a | b |\n| - | - |\n| 1 | 2 |\n",
        State::Done,
    ));
    app.run(Command::Show {
        tab: Tab::Output(HELLO.into()),
        new_tab: true,
    });
    let s = screen(&app);
    assert!(
        s.contains("▶ hello.py") && s.contains("Finished in") && s.contains("r runs it again"),
        "{s}"
    );
    assert!(
        s.contains("Result") && s.contains("• one: Welcome") && !s.contains("[[Welcome]]"),
        "{s}"
    );
    assert!(
        s.contains("a") && s.contains("│") && !s.contains("| - |"),
        "the table is laid out: {s}"
    );
    typ(&mut app, "n<Enter>");
    assert_eq!(app.core.ws.tab(), Tab::Note("Welcome.md".into()));
}

/// A run that asks before it takes files away shows its question and the keys for it; `s`
/// stops it.
#[test]
fn a_run_that_asks_is_answered_by_keys() {
    let (_d, mut app) = app("script-ask", FILES, 76, 12);
    scripts_mut(&mut app.core).unwrap().runs.put(Run::stand_in(
        HELLO.into(),
        "about to tidy\n",
        State::Asking("The script wants to rename “Welcome.md”.".into()),
    ));
    app.run(Command::Show {
        tab: Tab::Output(HELLO.into()),
        new_tab: true,
    });
    let s = screen(&app);
    assert!(
        s.contains("The script wants to rename “Welcome.md”.")
            && s.contains("y allows it; s stops the script")
            && s.contains("about to tidy"),
        "{s}"
    );
    typ(&mut app, "s");
    assert_eq!(
        notes_script::run_of(&app.core, Path::new(HELLO)).map(|r| r.state.clone()),
        Some(State::Stopped)
    );
    let s = screen(&app);
    assert!(
        s.contains("Stopped after") && s.contains("r runs it again"),
        "{s}"
    );
    // nothing asks any more
    typ(&mut app, "y");
    assert!(
        screen(&app).contains("No script asks for anything here."),
        "{}",
        screen(&app)
    );
}

/// `r` runs the script shown; where the program that runs scripts is missing, the output
/// tab says so, and the app goes on.
#[test]
fn a_script_without_its_runner_says_so() {
    let (_d, mut app) = app("script-norunner", FILES, 100, 12);
    scripts_mut(&mut app.core).unwrap().worker = Some("no-such-runner-here".into());
    open(&mut app, HELLO);
    typ(&mut app, "r");
    assert_eq!(app.core.ws.tab(), Tab::Output(HELLO.into()));
    // (the runner is started on a thread of its own: the run says so once that has failed)
    until(&mut app, |app| {
        notes_script::run_of(&app.core, Path::new(HELLO))
            .is_some_and(|r| matches!(r.state, State::Failed(_)))
    });
    let s = screen(&app);
    assert!(
        s.contains("▶ hello.py") && s.contains("could not be started"),
        "{s}"
    );
    // on a note, the key says what it is for
    open(&mut app, "Welcome.md");
    typ(&mut app, "r");
    assert!(
        screen(&app).contains("Open a script first"),
        "{}",
        screen(&app)
    );
}

/// Each script of the vault is a command of the palette: found by its name, it is run, and
/// its output shown.
#[test]
fn the_palette_runs_a_script_of_the_vault() {
    let (_d, mut app) = app("script-palette", FILES, 90, 14);
    scripts_mut(&mut app.core).unwrap().worker = Some("no-such-runner-here".into());
    typ(&mut app, ":hello");
    let s = screen(&app);
    assert!(s.contains("Scripts: Run “Scripts/hello”"), "{s}");
    typ(&mut app, "<Enter>");
    assert_eq!(app.core.ws.tab(), Tab::Output(HELLO.into()));
    assert!(notes_script::run_of(&app.core, Path::new(HELLO)).is_some());
}

/// What a script asks the user is answered with `y`: a text in a prompt that shows the
/// question and starts with its default, a choice in a picker of its options.
#[test]
fn what_a_script_asks_the_user_is_answered() {
    use notes_script::Question;
    let (_d, mut app) = app("script-input", FILES, 80, 16);
    let ask = |app: &mut App, options: &[&str], default: &str| {
        let q = Question {
            text: "Name of the report?".into(),
            options: options.iter().map(|o| o.to_string()).collect(),
            default: default.into(),
        };
        scripts_mut(&mut app.core).unwrap().runs.put(Run::stand_in(
            HELLO.into(),
            "so far\n",
            State::Input(q),
        ));
    };
    let state = |app: &App| {
        notes_script::run_of(&app.core, Path::new(HELLO))
            .map(|r| r.state.clone())
            .unwrap()
    };
    ask(&mut app, &[], "Weekly");
    app.run(Command::Show {
        tab: Tab::Output(HELLO.into()),
        new_tab: true,
    });
    let s = screen(&app);
    assert!(
        s.contains("Name of the report?")
            && s.contains("y answers it; s stops the script")
            && s.contains("so far"),
        "{s}"
    );
    typ(&mut app, "y");
    let s = screen(&app);
    assert!(
        s.contains("Answer the script") && s.contains("Weekly"),
        "{s}"
    );
    // leaving the prompt answers nothing
    typ(&mut app, "<Esc>");
    assert!(matches!(state(&app), State::Input(_)));
    typ(&mut app, "yMonthly<Enter>");
    assert!(
        app.overlay.is_none() && !matches!(state(&app), State::Input(_)),
        "{:?}",
        state(&app)
    );
    // a choice
    ask(&mut app, &["all notes", "open ones"], "");
    typ(&mut app, "y");
    let s = screen(&app);
    assert!(s.contains("all notes") && s.contains("open ones"), "{s}");
    typ(&mut app, "open<Enter>");
    assert!(
        app.overlay.is_none() && !matches!(state(&app), State::Input(_)),
        "{:?}",
        state(&app)
    );
}

/// A script that runs is seen from every tab: the status line names it (and says where it
/// waits for the user), and the tab of its output is marked. Where its output is shown,
/// that says it; a run that is over is named nowhere.
#[test]
fn a_running_script_is_seen_from_every_tab() {
    let (_d, mut app) = app("script-running", FILES, 90, 12);
    let put = |app: &mut App, state: State| {
        scripts_mut(&mut app.core)
            .unwrap()
            .runs
            .put(Run::stand_in(HELLO.into(), "so far\n", state))
    };
    put(&mut app, State::Running);
    app.run(Command::Show {
        tab: Tab::Output(HELLO.into()),
        new_tab: true,
    });
    let s = screen(&app);
    assert!(
        s.contains("▶ hello …") && !s.contains("Script running"),
        "the output tab says it itself: {s}"
    );
    open(&mut app, "Welcome.md");
    let s = screen(&app);
    assert!(
        s.lines()
            .last()
            .unwrap()
            .contains("▶ Script running: hello.py")
            && s.contains("▶ hello …"),
        "{s}"
    );
    put(
        &mut app,
        State::Asking("The script wants to rename “Welcome.md”.".into()),
    );
    assert!(
        screen(&app)
            .lines()
            .last()
            .unwrap()
            .contains("▶ Script waits for you: hello.py"),
        "{}",
        screen(&app)
    );
    // stopped from where the user is, by the command of the palette
    app.run(Command::StopScript(None));
    let s = screen(&app);
    assert!(
        !s.contains("Script running")
            && !s.contains("Script waits")
            && !s.contains("▶ hello …")
            && s.contains("▶ hello"),
        "{s}"
    );
}
