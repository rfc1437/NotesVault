//! The app as Swift drives it, on the host: an `NotesApp` on a data folder and a Documents folder
//! of the test's own (never the developer's: `notes-core/test-hooks`), commands in, effects
//! through the listener and getters out.
use crate::*;
use notes_core::test_hooks::TestDir;
use std::fs;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, OnceLock, Weak};
use std::time::{Duration, Instant};

mod content;
mod docs;
mod git;

/// How long a test waits for what the core's thread does by itself (a save that is due):
/// far longer than it takes, so that a busy machine fails no test.
const PATIENCE: Duration = Duration::from_secs(60);

/// A listener that hands on what it hears.
struct Heard(Sender<Effect>);

impl Listener for Heard {
    fn effects(&self, effects: Vec<Effect>) {
        for e in effects {
            let _ = self.0.send(e);
        }
    }
}

/// An app of a test's own, and what its listener heard. Its folders go after it, when it is
/// dropped (also where the test failed).
struct Run {
    app: Arc<NotesApp>,
    heard: Receiver<Effect>,
    root: TestDir,
}

impl Run {
    /// The folders of the test `name`, made anew: Documents with a vault `Vault` of these
    /// files in it. No app yet. Gone when they are dropped.
    fn folders(name: &str, files: &[(&str, &str)]) -> TestDir {
        let root = TestDir::new(&format!("nv-ios-{name}"));
        for (file, text) in files {
            let at = root.join("Documents/Vault").join(file);
            fs::create_dir_all(at.parent().unwrap()).unwrap();
            fs::write(at, text).unwrap();
        }
        fs::create_dir_all(root.join("Documents/Vault")).unwrap();
        root
    }

    /// An app on the folders in `root` (`folders`), as the last run left them.
    fn on(root: TestDir) -> Run {
        let (tx, heard) = mpsc::channel();
        let text = |p: PathBuf| p.to_string_lossy().into_owned();
        let app = NotesApp::new(
            text(root.join("data")),
            text(root.join("Documents")),
            Box::new(Heard(tx)),
        );
        Run { app, heard, root }
    }

    /// An app with the vault `Vault` of these files open.
    fn start(name: &str, files: &[(&str, &str)]) -> Run {
        let run = Run::on(Run::folders(name, files));
        run.app.run(Command::SwitchVault {
            dir: "Vault".into(),
        });
        run
    }

    /// What the listener heard since it was last asked: what came of the commands. Not
    /// what git tells at a time of its own (the folder of the vault looked at, a moment
    /// after it was opened or written to): `tests::git` waits for those.
    fn heard(&self) -> Vec<Effect> {
        self.heard
            .try_iter()
            .filter(|e| !matches!(e, Effect::GitChanged | Effect::GitProgress))
            .collect()
    }

    /// Wait until the listener hears `wanted`.
    fn wait_for(&self, wanted: &Effect) {
        let until = Instant::now() + PATIENCE;
        loop {
            let left = until.saturating_duration_since(Instant::now());
            match self.heard.recv_timeout(left) {
                Ok(e) if e == *wanted => return,
                Ok(_) => {}
                Err(e) => panic!("never heard {wanted:?}: {e}"),
            }
        }
    }

    fn file(&self, rel: &str) -> String {
        fs::read_to_string(self.root.join("Documents/Vault").join(rel)).unwrap()
    }

    fn open(&self, rel: &str) {
        self.app.run(Command::Open {
            rel: rel.into(),
            new_tab: false,
        });
    }

    fn set_text(&self, rel: &str, text: &str) {
        self.app.run(Command::SetText {
            rel: rel.into(),
            text: text.into(),
        });
    }

    fn text(&self, rel: &str) -> String {
        self.app.note(rel.into()).unwrap().text
    }

    /// The app ended (what is pending saved, its thread through), and its folders removed
    /// after it (`Run`'s fields go in their order).
    fn end(self) {
        drop(self);
    }
}

#[test]
fn the_greeting_is_the_cores() {
    assert_eq!(tr("Welcome".into()), "Welcome");
    notes_core::i18n::set_lang(1);
    assert_eq!(
        (tr("Welcome".into()), tr("no word of the core's".into())),
        ("Willkommen".into(), "no word of the core's".into())
    );
    notes_core::i18n::set_lang(0);
}

#[test]
fn git_starts_and_says_the_same_again() {
    assert_eq!(start(), None);
    assert_eq!(start(), None);
}

// ---------- the thread ----------

/// A command goes in; what came of it is heard by the listener before the call returns,
/// and the getters show it.
#[test]
fn a_command_in_effects_and_getters_out() {
    let run = Run::start(
        "command",
        &[
            ("Alpha.md", "# Alpha\n"),
            ("Sub/Beta.md", "beta [[Alpha]]\n"),
            ("pic.png", "x"),
        ],
    );
    assert!(run.heard().contains(&Effect::Opened {
        first: Some("Alpha.md".into())
    }));
    let names = |run: &Run| {
        run.app
            .tree()
            .into_iter()
            .map(|r| (r.depth, r.name, r.folder))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        names(&run),
        [
            (0, "Sub".into(), true),
            (1, "Beta".into(), false),
            (0, "Alpha".into(), false),
            (0, "pic".into(), false)
        ]
    );
    assert_eq!(run.app.tree()[3].badge, "PNG");

    run.open("Sub/Beta.md");
    assert_eq!(run.heard(), [Effect::StopEditing]);
    let tabs = run.app.tabs();
    assert_eq!(
        (
            tabs.tabs.len(),
            tabs.active,
            tabs.can_back,
            tabs.can_forward
        ),
        (1, 0, true, false)
    );
    assert_eq!(
        (
            tabs.tabs[0].title.as_str(),
            tabs.tabs[0].kind,
            tabs.tabs[0].rel.as_deref(),
            tabs.tabs[0].mode
        ),
        ("Beta", TabKind::Note, Some("Sub/Beta.md"), Mode::Live)
    );

    // a new note is made on disk, shown in a tab of its own, and listed
    run.app.run(Command::NewNote {
        folder: "Sub".into(),
    });
    let tabs = run.app.tabs();
    assert_eq!(
        (tabs.tabs.len(), tabs.active, tabs.tabs[1].rel.as_deref()),
        (2, 1, Some("Sub/Untitled.md"))
    );
    assert!(run.root.join("Documents/Vault/Sub/Untitled.md").is_file());
    assert!(names(&run).contains(&(1, "Untitled".into(), false)));

    // what follows a rename is told, and the tab follows it
    run.heard();
    run.app.run(Command::Rename {
        rel: "Sub/Untitled.md".into(),
        name: "Gamma".into(),
    });
    assert!(run.heard().contains(&Effect::Moved {
        from: "Sub/Untitled.md".into(),
        to: "Sub/Gamma.md".into()
    }));
    assert_eq!(run.app.tabs().tabs[1].rel.as_deref(), Some("Sub/Gamma.md"));

    // a file that is no file of the vault is not opened, and the user is told
    run.app.run(Command::Open {
        rel: "../outside.md".into(),
        new_tab: false,
    });
    assert!(matches!(
        run.heard().as_slice(),
        [Effect::Error { file: None, .. }]
    ));
    run.end();
}

/// What is typed is saved by the thread itself, shortly after the last keystroke: no one
/// ticks, and no one asks.
#[test]
fn typing_is_saved_by_the_threads_own_timing() {
    let run = Run::start("autosave", &[("Note.md", "old\n")]);
    run.set_text("Note.md", "typed, größer 😀\n");
    assert_eq!(run.text("Note.md"), "typed, größer 😀\n");
    run.wait_for(&Effect::NoteSaved {
        rel: "Note.md".into(),
    });
    assert_eq!(run.file("Note.md"), "typed, größer 😀\n");
    run.end();
}

/// Leaving the foreground saves at once: the edits and the settings are on disk when the
/// call returns.
#[test]
fn background_leaves_nothing_unsaved() {
    let run = Run::start(
        "background",
        &[("Note.md", "old\n"), ("Other.md", "other\n")],
    );
    run.open("Other.md");
    run.set_text("Note.md", "one\n");
    run.set_text("Other.md", "two\n");
    run.app.background();
    assert_eq!(
        (run.file("Note.md"), run.file("Other.md")),
        ("one\n".into(), "two\n".into())
    );
    // (heard by now, whether this save wrote them or the thread's own did a moment before)
    let heard = run.heard();
    assert!(
        heard.contains(&Effect::NoteSaved {
            rel: "Note.md".into()
        }) && heard.contains(&Effect::NoteSaved {
            rel: "Other.md".into()
        }),
        "{heard:?}"
    );
    // the vault and its tabs are in the settings, below Documents wherever that is
    let settings = fs::read_to_string(run.root.join("data/settings.json")).unwrap();
    assert!(
        settings.contains("Other.md") && !settings.contains(&*run.root.to_string_lossy()),
        "{settings}"
    );
    run.app.foreground();
    assert_eq!(run.heard(), []);
    run.end();
}

/// Dropping the app saves what is pending and ends the thread; the next start finds the
/// vault and its tabs again.
#[test]
fn dropping_the_app_saves_and_the_next_start_finds_it_all() {
    let run = Run::start("drop", &[("Note.md", "old\n"), ("Other.md", "other\n")]);
    run.open("Other.md");
    run.set_text("Other.md", "kept\n");
    let Run { app, heard, root } = run;
    drop(app);
    assert_eq!(
        fs::read_to_string(root.join("Documents/Vault/Other.md")).unwrap(),
        "kept\n"
    );
    // (the thread is through: its listener is gone)
    heard.try_iter().for_each(drop);
    assert_eq!(
        heard.recv_timeout(PATIENCE),
        Err(mpsc::RecvTimeoutError::Disconnected)
    );

    let run = Run::on(root);
    assert!(run.heard().contains(&Effect::Opened {
        first: Some("Note.md".into())
    }));
    assert_eq!(
        run.app.vaults(),
        [VaultRow {
            dir: "Vault".into(),
            name: "Vault".into(),
            open: true,
            known: true
        }]
    );
    assert_eq!(run.app.tabs().tabs[0].rel.as_deref(), Some("Other.md"));
    assert_eq!(run.text("Other.md"), "kept\n");
    run.end();
}

/// A listener that asks the app from inside its call (on the core's thread) is answered at
/// once: nothing waits for itself.
#[test]
fn a_listener_that_calls_back_is_answered() {
    struct Asking {
        app: Arc<OnceLock<Weak<NotesApp>>>,
        asked: std::sync::atomic::AtomicBool,
        told: Sender<(usize, Vec<String>)>,
    }
    impl Listener for Asking {
        fn effects(&self, effects: Vec<Effect>) {
            let Some(app) = self.app.get().and_then(Weak::upgrade) else {
                return;
            };
            // (once: a getter, and a command whose effects are heard inside this call)
            if effects.contains(&Effect::StopEditing)
                && !self.asked.swap(true, std::sync::atomic::Ordering::Relaxed)
            {
                let tabs = app.tabs().tabs.len();
                app.run(Command::Open {
                    rel: "Other.md".into(),
                    new_tab: true,
                });
                let shown = app.tabs().tabs.into_iter().filter_map(|t| t.rel).collect();
                let _ = self.told.send((tabs, shown));
            }
        }
    }
    let root = Run::folders("reentrant", &[("Note.md", "n\n"), ("Other.md", "o\n")]);
    let (told, tells) = mpsc::channel();
    let holder = Arc::new(OnceLock::new());
    let text = |p: PathBuf| p.to_string_lossy().into_owned();
    let app = NotesApp::new(
        text(root.join("data")),
        text(root.join("Documents")),
        Box::new(Asking {
            app: holder.clone(),
            asked: false.into(),
            told,
        }),
    );
    holder.set(Arc::downgrade(&app)).unwrap();
    // (on a thread of its own: a call that waited for itself fails the test, and does not hang it)
    let caller = app.clone();
    let (done, ended) = mpsc::channel();
    std::thread::spawn(move || {
        caller.run(Command::SwitchVault {
            dir: "Vault".into(),
        });
        let _ = done.send(());
    });
    ended.recv_timeout(PATIENCE).expect("the call returns");
    assert_eq!(
        tells.try_iter().collect::<Vec<_>>(),
        [(1, vec!["Note.md".to_string(), "Other.md".to_string()])]
    );
    assert_eq!(app.tabs().active, 1);
    drop((app, root));
}

/// A panic on the core's thread fails the call that caused it and every call after it, at
/// once: none hangs. The app can still be dropped.
#[test]
fn a_panic_on_the_cores_thread_fails_the_calls() {
    let run = Run::start("panic", &[("Note.md", "n\n")]);
    let app = run.app.clone();
    let failed = |f: &dyn Fn()| catch_unwind(AssertUnwindSafe(f)).is_err();
    assert!(failed(
        &|| app.call(|_| panic!("a panic a test makes on the core's thread"))
    ));
    assert!(failed(&|| drop(app.tabs())));
    assert!(failed(&|| app.run(Command::Reload)));
    drop(app);
    run.end();
}

/// A worker's wake (`Core::wake`) makes the thread take a turn of its own.
#[test]
fn a_wake_makes_the_thread_look() {
    let run = Run::start("wake", &[("Note.md", "n\n")]);
    // (git has looked at the folder: its worker wakes the thread no more)
    run.until("the folder is looked at", |run| {
        run.app.git().status == GitStatus::NoRepo
    });
    let turns = |run: &Run| run.app.call(|host| host.turns);
    // (asking is a turn itself; a wake wakes every core's thread of the program, so the
    // git workers of the tests that run beside this one may add turns of their own: no
    // fewer than these are taken. That a worker's wake alone brings what it has is what
    // every test of `tests::git` waits for.)
    let before = turns(&run);
    assert!(turns(&run) > before);
    let before = turns(&run);
    run.app.call(|host| (host.core.wake)());
    assert!(turns(&run) >= before + 3);
    run.end();
}

// ---------- vaults and settings ----------

/// Vaults are folders in Documents: made, listed, switched between and forgotten by their
/// folder there.
#[test]
fn vaults_are_made_listed_switched_and_forgotten() {
    let run = Run::start("vaults", &[("Note.md", "n\n")]);
    run.heard();
    run.app.run(Command::CreateVault {
        name: "Second".into(),
    });
    assert!(run.root.join("Documents/Second").is_dir());
    let heard = run.heard();
    // (a new vault greets with a note of its own)
    assert!(
        heard.contains(&Effect::Opened {
            first: Some("Welcome.md".into())
        }),
        "{heard:?}"
    );
    let listed = |run: &Run| {
        run.app
            .vaults()
            .into_iter()
            .filter(|v| v.known)
            .map(|v| (v.dir, v.open))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        listed(&run),
        [("Second".into(), true), ("Vault".into(), false)]
    );
    assert_eq!(
        run.app
            .tree()
            .into_iter()
            .map(|r| r.rel)
            .collect::<Vec<_>>(),
        ["Welcome.md"]
    );

    run.app.run(Command::SwitchVault {
        dir: "Vault".into(),
    });
    assert_eq!(
        listed(&run),
        [("Second".into(), false), ("Vault".into(), true)]
    );
    assert_eq!(run.app.tabs().tabs[0].rel.as_deref(), Some("Note.md"));

    run.app.run(Command::ForgetVault {
        dir: "Second".into(),
    });
    assert_eq!(listed(&run), [("Vault".into(), true)]);
    assert!(run.root.join("Documents/Second").is_dir());

    // a folder in Documents that is no vault yet (copied in with the Files app, or
    // forgotten) is listed after the vaults, not one of the system's; opened, it is one
    fs::create_dir_all(run.root.join("Documents/Copied in")).unwrap();
    fs::create_dir_all(run.root.join("Documents/.Trash")).unwrap();
    fs::write(run.root.join("Documents/a file.txt"), "no folder").unwrap();
    let folders = |run: &Run| {
        run.app
            .vaults()
            .into_iter()
            .filter(|v| !v.known)
            .map(|v| (v.dir, v.name, v.open))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        folders(&run),
        [
            ("Copied in".into(), "Copied in".into(), false),
            ("Second".into(), "Second".into(), false)
        ]
    );
    run.app.run(Command::SwitchVault {
        dir: "Copied in".into(),
    });
    assert_eq!(
        (listed(&run), folders(&run)),
        (
            vec![("Copied in".into(), true), ("Vault".into(), false)],
            vec![("Second".into(), "Second".into(), false)]
        )
    );
    run.app.run(Command::SwitchVault {
        dir: "Vault".into(),
    });
    run.app.run(Command::ForgetVault {
        dir: "Copied in".into(),
    });

    // no folder outside Documents is a vault, whatever is written
    run.app.run(Command::CreateVault {
        name: "../Out".into(),
    });
    assert!(!run.root.join("Out").exists() && run.root.join("Documents/..-Out").is_dir());
    run.app.run(Command::SwitchVault {
        dir: "../data".into(),
    });
    assert_eq!(
        listed(&run),
        [("..-Out".into(), true), ("Vault".into(), false)]
    );
    run.end();
}

/// A preference is set by a command and read back; the edit functions follow it.
#[test]
fn preferences_are_set_and_read() {
    let run = Run::start("prefs", &[("Note.md", "n\n")]);
    let s = run.app.prefs();
    assert_eq!(
        (
            s.smart_quotes,
            s.reading,
            s.language,
            s.languages.len(),
            s.snapshot_minutes
        ),
        (false, false, 0, 2, 5)
    );
    assert_eq!(run.app.typed("\"".into(), 1), None);
    run.app.run(Command::SetPref {
        pref: Pref::SmartQuotes { on: true },
    });
    run.app.run(Command::SetPref {
        pref: Pref::Reading { on: true },
    });
    run.app.run(Command::SetPref {
        pref: Pref::SnapshotMinutes { minutes: 500 },
    });
    let s = run.app.prefs();
    assert_eq!(
        (s.smart_quotes, s.reading, s.snapshot_minutes),
        (true, true, 120)
    );
    assert_eq!(
        run.app.typed("\"".into(), 1),
        Some(Edited {
            text: "“".into(),
            start: 1,
            end: 1
        })
    );
    // the palette speaks the language of the interface
    assert!(run.app.palette("daily".into()).iter().any(|row| row.name
        == "Open today's daily note"
        && row.act
            == PaletteAct::Run {
                command: Command::Daily
            }));
    run.app.run(Command::SetPref {
        pref: Pref::Language { index: 1 },
    });
    assert!(
        run.app
            .palette("tägliche notiz".into())
            .iter()
            .any(|row| row.act
                == PaletteAct::Run {
                    command: Command::Daily
                })
    );
    run.end();
}

/// The palette offers what the app can say, and no command of the agent or the scripts:
/// the exported `Command` has no such variant (`Command::listed` names what is left out,
/// by the catalogue's own names). Those of git are listed, but for the agent's help in it.
#[test]
fn the_palette_has_no_agent_and_no_script_commands() {
    let left_out: Vec<&str> = notes_core::command::catalogue()
        .into_iter()
        .filter(|e| Command::listed(&e.command).is_none())
        .map(|e| e.name)
        .collect();
    let (never, later): (Vec<&str>, Vec<&str>) = left_out.into_iter().partition(|name| {
        name.starts_with("Scripts: ")
            || name.starts_with("Agent: ")
            || name.contains("agent")
            || *name == "Git: Suggest commit message"
    });
    assert_eq!(never.len(), 13, "{never:?}");
    // (the trash has no view here yet: IPHONEGAP.md, Trash)
    assert_eq!(later, ["Open trash", "Empty trash"]);
    let run = Run::start("palette", &[("Note.md", "n\n")]);
    let names: Vec<String> = run
        .app
        .palette(String::new())
        .into_iter()
        .map(|row| row.name)
        .collect();
    // (with those of the app's own: the switcher, a new folder, reading the vault again,
    // the vaults, the settings, and for the file shown a tab of its own, a new name, a
    // folder, the trash)
    // (and, for a note, a property to add; while it is edited, the commands of its editor)
    let editor = edit_commands();
    // (and the search; for a note the inspector, a template, the merge and the snapshots,
    // and while it is edited the selection made a note of its own)
    // (and what asks first in git: the panel, a commit, the remote, giving a merge up,
    // signing in, a clone, and the history of the file shown)
    // (and the share sheet and Quick Look for the file shown, and for a note
    // an attachment and a photo to insert)
    // (and the link of the file shown, to copy)
    assert_eq!(names.len(), 54 + editor.len());
    assert!(
        names.is_sorted_by_key(|n| n.to_lowercase())
            && names.iter().all(|n| !n.to_lowercase().contains("agent")
                && !n.contains("Script")
                && !n.contains("Suggest")),
        "{names:?}"
    );
    // those of the documents are there, and run as they are listed
    for (name, command) in [
        ("Create new canvas", Command::NewCanvas),
        ("Open graph view", Command::ShowGraph { new_tab: true }),
        ("Bases: Create new base", Command::NewBase { folder: None }),
        ("Bases: Insert new base", Command::InsertBase { at: None }),
    ] {
        assert!(
            run.app
                .palette(name.into())
                .iter()
                .any(|row| row.name == name
                    && row.act
                        == PaletteAct::Run {
                            command: command.clone()
                        }),
            "{name}"
        );
    }
    // what the app does itself is listed under the window's names; what needs a file,
    // while one is shown
    let own = |run: &Run, name: &str| {
        run.app
            .palette(name.into())
            .into_iter()
            .find(|row| row.name == name)
            .map(|row| row.act)
    };
    assert_eq!(
        own(&run, "Open quick switcher"),
        Some(PaletteAct::Ask { ask: Ask::Switcher })
    );
    assert_eq!(
        own(&run, "Open settings"),
        Some(PaletteAct::Ask { ask: Ask::Settings })
    );
    assert_eq!(
        own(&run, "Manage vaults"),
        Some(PaletteAct::Ask { ask: Ask::Vaults })
    );
    assert_eq!(
        own(&run, "Create new folder"),
        Some(PaletteAct::Run {
            command: Command::NewFolder {
                parent: String::new()
            }
        })
    );
    assert_eq!(
        own(&run, "Read the vault again"),
        Some(PaletteAct::Run {
            command: Command::Reload
        })
    );
    assert_eq!(
        (
            own(&run, "Rename file"),
            own(&run, "Move file to…"),
            own(&run, "Delete current file")
        ),
        (
            Some(PaletteAct::Ask { ask: Ask::Rename }),
            Some(PaletteAct::Ask { ask: Ask::Move }),
            Some(PaletteAct::Ask { ask: Ask::Trash })
        )
    );
    // a note that is edited: the commands of its editor, each as the bar has it; one that
    // is read: its outline and its folds
    assert_eq!(
        (
            own(&run, "Outline"),
            own(&run, "Fold all headings and lists")
        ),
        (None, None)
    );
    assert_eq!(
        own(&run, "Format: Bold"),
        Some(PaletteAct::Edit {
            act: EditAct::Op { op: EditOp::Bold }
        })
    );
    assert_eq!(
        own(&run, "Insert: Footnote"),
        Some(PaletteAct::Edit {
            act: EditAct::Op {
                op: EditOp::Footnote
            }
        })
    );
    assert_eq!(
        own(&run, "Edit: Outdent the list item"),
        Some(PaletteAct::Edit {
            act: EditAct::Key { key: Key::BackTab }
        })
    );
    assert_eq!(
        (
            own(&run, "Search current file"),
            own(&run, "Search and replace in current file")
        ),
        (
            Some(PaletteAct::Edit { act: EditAct::Find }),
            Some(PaletteAct::Edit {
                act: EditAct::Replace
            })
        )
    );
    assert_eq!(
        own(&run, "Add file property"),
        Some(PaletteAct::Ask {
            ask: Ask::AddProperty
        })
    );
    // the search, and for a note what is beside it and what is done with it
    assert_eq!(
        own(&run, "Search in all files"),
        Some(PaletteAct::Ask { ask: Ask::Search })
    );
    assert_eq!(
        (
            own(&run, "Toggle right sidebar"),
            own(&run, "Insert template")
        ),
        (
            Some(PaletteAct::Ask {
                ask: Ask::Inspector
            }),
            Some(PaletteAct::Ask { ask: Ask::Template })
        )
    );
    assert_eq!(
        (
            own(&run, "Note composer: Merge current file with another file…"),
            own(&run, "Note composer: Extract current selection")
        ),
        (
            Some(PaletteAct::Ask { ask: Ask::Merge }),
            Some(PaletteAct::Ask { ask: Ask::Extract })
        )
    );
    assert_eq!(
        own(&run, "File recovery: Open saved snapshots"),
        Some(PaletteAct::Ask { ask: Ask::Recovery })
    );
    // git: its panel, and what is asked before git is told
    assert_eq!(
        (
            own(&run, "Git: Show changes"),
            own(&run, "Git: Commit…"),
            own(&run, "Git: Show file history")
        ),
        (
            Some(PaletteAct::Ask { ask: Ask::Git }),
            Some(PaletteAct::Ask { ask: Ask::Git }),
            Some(PaletteAct::Ask {
                ask: Ask::GitHistory
            })
        )
    );
    assert_eq!(
        (
            own(&run, "Git: Set remote…"),
            own(&run, "Git: Abort merge"),
            own(&run, "Git: Sign in…"),
            own(&run, "Git: Clone repository…")
        ),
        (
            Some(PaletteAct::Ask {
                ask: Ask::GitRemote
            }),
            Some(PaletteAct::Ask { ask: Ask::GitAbort }),
            Some(PaletteAct::Ask {
                ask: Ask::GitSignIn
            }),
            Some(PaletteAct::Ask { ask: Ask::GitClone })
        )
    );
    // files: a file is shared and previewed, a note gets attachments
    assert_eq!(
        (own(&run, "Share"), own(&run, "Quick Look")),
        (
            Some(PaletteAct::Ask { ask: Ask::Share }),
            Some(PaletteAct::Ask {
                ask: Ask::QuickLook
            })
        )
    );
    assert_eq!(
        (
            own(&run, "Insert Attachment…"),
            own(&run, "Insert Photo…"),
            own(&run, "Load the whole file")
        ),
        (
            Some(PaletteAct::Ask { ask: Ask::Attach }),
            Some(PaletteAct::Ask { ask: Ask::Photo }),
            None
        )
    );
    assert_eq!(
        git_mark(GitKind::Renamed),
        GitMark {
            letter: "R".into(),
            name: "Changes".into()
        }
    );
    assert_eq!(
        git_mark(GitKind::Conflicted),
        GitMark {
            letter: "!".into(),
            name: "Conflicts".into()
        }
    );
    assert!(
        editor.iter().all(|c| names
            .iter()
            .filter(|n| n.ends_with(&format!(": {}", c.name)))
            .count()
            == 1
            || matches!(c.act, EditAct::Find | EditAct::Replace)),
        "{names:?}"
    );
    run.app.run(Command::SetMode {
        mode: Mode::Reading,
    });
    assert_eq!(
        own(&run, "Outline"),
        Some(PaletteAct::Ask { ask: Ask::Outline })
    );
    assert_eq!(
        (
            own(&run, "Fold all headings and lists"),
            own(&run, "Unfold all headings and lists")
        ),
        (
            Some(PaletteAct::Ask { ask: Ask::FoldAll }),
            Some(PaletteAct::Ask {
                ask: Ask::UnfoldAll
            })
        )
    );
    assert_eq!(
        (
            own(&run, "Format: Bold"),
            own(&run, "Search current file"),
            own(&run, "Note composer: Extract current selection")
        ),
        (None, None, None)
    );
    run.app.run(Command::SetMode { mode: Mode::Live });
    assert_eq!(
        own(&run, "Open in new tab"),
        Some(PaletteAct::Run {
            command: Command::Open {
                rel: "Note.md".into(),
                new_tab: true
            }
        })
    );
    run.app.run(Command::NewTab);
    assert_eq!(own(&run, "Open in new tab"), None);
    assert_eq!(
        (
            own(&run, "Rename file"),
            own(&run, "Move file to…"),
            own(&run, "Delete current file"),
            own(&run, "Add file property")
        ),
        (None, None, None, None)
    );
    assert_eq!(
        (
            own(&run, "Share"),
            own(&run, "Quick Look"),
            own(&run, "Insert Attachment…"),
            own(&run, "Insert Photo…")
        ),
        (None, None, None, None)
    );
    assert_eq!(
        (
            own(&run, "Insert template"),
            own(&run, "Toggle right sidebar"),
            own(&run, "File recovery: Open saved snapshots")
        ),
        (None, None, None)
    );
    assert_eq!(
        (
            own(&run, "Git: Show file history"),
            own(&run, "Git: Show changes")
        ),
        (None, Some(PaletteAct::Ask { ask: Ask::Git }))
    );
    run.app.run(Command::CloseTab { index: None });
    // each runs as it is listed
    for row in run.app.palette("toggle reading".into()).into_iter().take(1) {
        let PaletteAct::Run { command } = row.act else {
            panic!("{row:?}")
        };
        run.app.run(command);
    }
    assert_eq!(run.app.tabs().tabs[0].mode, Mode::Reading);
    run.end();
}

// ---------- the workspace ----------

/// The pickers, the search, the folders of the tree and the bookmarks.
#[test]
fn pickers_search_folders_and_bookmarks() {
    let run = Run::start(
        "lists",
        &[
            (
                "Plan.md",
                "---\naliases: [Roadmap]\n---\nthe plan\nGrüße from the plan\n",
            ),
            ("Sub/Other.md", "other\n"),
            ("Templates/Daily.md", "tpl\n"),
            ("pic.png", "x"),
        ],
    );
    assert_eq!(
        run.app.candidates(Pool::Switcher, "roadm".into()),
        [Candidate {
            name: "Roadmap → Plan".into(),
            rel: "Plan.md".into()
        }]
    );
    assert_eq!(run.app.candidates(Pool::Notes, "roadm".into()), []);
    assert_eq!(
        run.app.candidates(Pool::Templates, String::new()),
        [Candidate {
            name: "Daily".into(),
            rel: "Templates/Daily.md".into()
        }]
    );
    // where a file can be moved: not where it is
    assert_eq!(
        run.app.move_targets("Sub/Other.md".into(), String::new()),
        [
            Candidate {
                name: "/".into(),
                rel: String::new()
            },
            Candidate {
                name: "Templates".into(),
                rel: "Templates".into()
            }
        ]
    );
    assert_eq!(
        run.app.move_targets("Plan.md".into(), "sub".into()),
        [Candidate {
            name: "Sub".into(),
            rel: "Sub".into()
        }]
    );
    assert!(
        run.app
            .candidates(Pool::Files, "pic".into())
            .iter()
            .any(|c| c.rel == "pic.png")
    );

    assert_eq!(run.app.search("GRÜSSE".into()), []);
    assert_eq!(
        run.app.search("grüße".into()),
        [SearchHit {
            rel: "Plan.md".into(),
            name: "Plan".into(),
            lines: vec![SearchLine {
                line: 4,
                text: "Grüße from the plan".into()
            }]
        }]
    );
    assert_eq!(run.app.search(String::new()), []);
    // a result is opened at its line
    run.heard();
    run.app.run(Command::OpenAt {
        rel: "Plan.md".into(),
        line: 4,
        new_tab: false,
    });
    assert!(run.heard().contains(&Effect::ShowLine {
        rel: "Plan.md".into(),
        line: 4
    }));

    let rows = |run: &Run| {
        run.app
            .tree()
            .into_iter()
            .map(|r| (r.rel, r.open))
            .collect::<Vec<_>>()
    };
    assert!(rows(&run).contains(&("Sub/Other.md".into(), false)));
    run.app.toggle_folder("Sub".into());
    assert!(
        rows(&run).contains(&("Sub".into(), false))
            && !rows(&run).iter().any(|(rel, _)| rel == "Sub/Other.md")
    );
    run.app.toggle_folder("Sub".into());
    run.app.toggle_folder("No such folder".into());
    assert!(
        rows(&run).contains(&("Sub".into(), true))
            && rows(&run).contains(&("Sub/Other.md".into(), false))
    );

    run.app.run(Command::ToggleBookmark {
        rel: Some("Sub/Other.md".into()),
    });
    run.app.run(Command::ToggleBookmark { rel: None });
    assert_eq!(
        run.app.bookmarks(),
        [
            Candidate {
                name: "Other".into(),
                rel: "Sub/Other.md".into()
            },
            Candidate {
                name: "Plan".into(),
                rel: "Plan.md".into()
            }
        ]
    );
    run.app.run(Command::ToggleBookmark {
        rel: Some("Sub/Other.md".into()),
    });
    assert_eq!(
        run.app
            .bookmarks()
            .into_iter()
            .map(|b| b.rel)
            .collect::<Vec<_>>(),
        ["Plan.md"]
    );
    run.end();
}

// ---------- a note ----------

const NOTE: &str = "---\ntags: [idea, größe]\ndone: true\ndue: 2026-12-11\n---\n# Überschrift 😀\n\nText with **bold**, *italic*, `code`, ==mark==, ~~gone~~, a [[Other|link]], [[Missing]], [[#Überschrift 😀]], [web](https://example.org), #tag, $x^2$ and a note[^1].\n\n- [ ] open task\n- [x] done task\n  - nested\n1. first\n\n> quoted\n\n> [!tip]- Hint\n> body *line*\n\n| A | B |\n| --- | --- |\n| 1 | [[Other]] |\n\n```rust\nfn main() {}\n```\n\n$$\ny = x\n$$\n\n![[pic.png|300]]\n![[nothing.png]]\n\n---\n\n## Second\n[^1]: The footnote.\n";

/// A note as blocks and spans, with its properties, outline, tags and backlinks.
#[test]
fn a_note_as_blocks_and_spans() {
    let run = Run::start(
        "note",
        &[
            ("Note.md", NOTE),
            (
                "Other.md",
                "see [[Note]] here\nand [[Note#Second]]\n#Idea\n",
            ),
            ("Third.md", "a note is named here\n"),
            ("pic.png", "x"),
        ],
    );
    let note = run.app.note("Note.md".into()).unwrap();
    assert_eq!(
        (
            note.rel.as_str(),
            note.name.as_str(),
            note.text.as_str(),
            note.mode
        ),
        ("Note.md", "Note", NOTE, Mode::Live)
    );
    assert_eq!(run.app.note("Nothing.md".into()), None);

    let text = |s: &str| Span::Text { text: s.into() };
    let kinds: Vec<(u32, &BlockKind)> = note
        .blocks
        .iter()
        .map(|b| (b.line, &b.kind))
        .filter(|(_, k)| **k != BlockKind::Blank)
        .collect();
    let row = |key: &str, value: &str| FrontRow {
        key: key.into(),
        value: value.into(),
    };
    assert_eq!(
        kinds[0],
        (
            0,
            &BlockKind::FrontMatter {
                rows: vec![
                    row("tags", "[idea, größe]"),
                    row("done", "true"),
                    row("due", "2026-12-11")
                ]
            }
        )
    );
    assert_eq!(
        kinds[1],
        (
            5,
            &BlockKind::Heading {
                level: 1,
                spans: vec![text("Überschrift 😀")]
            }
        )
    );
    let BlockKind::Text { spans } = kinds[2].1 else {
        panic!("{:?}", kinds[2])
    };
    assert_eq!(
        spans
            .iter()
            .filter(|s| !matches!(s, Span::Text { .. }))
            .cloned()
            .collect::<Vec<_>>(),
        [
            Span::Bold {
                text: "bold".into()
            },
            Span::Italic {
                text: "italic".into()
            },
            Span::Code {
                text: "code".into()
            },
            Span::Highlight {
                text: "mark".into()
            },
            Span::Strike {
                text: "gone".into()
            },
            Span::Wiki {
                target: "Other".into(),
                label: "link".into(),
                rel: Some("Other.md".into())
            },
            Span::Wiki {
                target: "Missing".into(),
                label: "Missing".into(),
                rel: None
            },
            Span::Wiki {
                target: "#Überschrift 😀".into(),
                label: "Überschrift 😀".into(),
                rel: Some("Note.md".into())
            },
            Span::Url {
                label: "web".into(),
                url: "https://example.org".into(),
                link: None
            },
            Span::Tag { tag: "#tag".into() },
            Span::Math {
                source: "x^2".into(),
                text: "x²".into()
            },
            Span::Footnote {
                id: "1".into(),
                number: 1,
                text: Some("The footnote.".into())
            },
        ]
    );
    assert_eq!(spans[0], text("Text with "));
    assert_eq!(
        kinds[3],
        (
            9,
            &BlockKind::Item {
                level: 0,
                marker: ListMarker::Task { done: false },
                spans: vec![text("open task")]
            }
        )
    );
    assert_eq!(
        kinds[4],
        (
            10,
            &BlockKind::Item {
                level: 0,
                marker: ListMarker::Task { done: true },
                spans: vec![text("done task")]
            }
        )
    );
    assert_eq!(
        kinds[5],
        (
            11,
            &BlockKind::Item {
                level: 1,
                marker: ListMarker::Bullet,
                spans: vec![text("nested")]
            }
        )
    );
    assert_eq!(
        kinds[6],
        (
            12,
            &BlockKind::Item {
                level: 0,
                marker: ListMarker::Ordered { label: "1.".into() },
                spans: vec![text("first")]
            }
        )
    );
    assert_eq!(
        kinds[7],
        (
            14,
            &BlockKind::Quote {
                spans: vec![text("quoted")]
            }
        )
    );
    assert_eq!(
        kinds[8],
        (
            16,
            &BlockKind::Callout {
                kind: "tip".into(),
                title: vec![text("Hint")],
                folded: true,
                body: vec![vec![
                    text("body "),
                    Span::Italic {
                        text: "line".into()
                    }
                ]]
            }
        )
    );
    let other = Span::Wiki {
        target: "Other".into(),
        label: "Other".into(),
        rel: Some("Other.md".into()),
    };
    assert_eq!(
        kinds[9],
        (
            19,
            &BlockKind::Table {
                rows: vec![
                    vec![vec![text("A")], vec![text("B")]],
                    vec![vec![text("1")], vec![other]]
                ]
            }
        )
    );
    assert_eq!(
        kinds[10],
        (
            23,
            &BlockKind::Code {
                lang: "rust".into(),
                text: "fn main() {}".into()
            }
        )
    );
    assert_eq!(
        kinds[11],
        (
            27,
            &BlockKind::Math {
                source: " y = x ".into(),
                text: " y = x ".into()
            }
        )
    );
    assert_eq!(
        kinds[12],
        (
            31,
            &BlockKind::Embed {
                target: "pic.png".into(),
                shows: Embedded::Image,
                rel: Some("pic.png".into()),
                kind: Some(FileKind::Picture),
                fragment: None,
                width: Some(300.0)
            }
        )
    );
    assert_eq!(
        kinds[13],
        (
            32,
            &BlockKind::Embed {
                target: "nothing.png".into(),
                shows: Embedded::Missing,
                rel: None,
                kind: None,
                fragment: None,
                width: None
            }
        )
    );
    assert_eq!(kinds[14], (34, &BlockKind::Rule));
    assert_eq!(
        kinds[15],
        (
            36,
            &BlockKind::Heading {
                level: 2,
                spans: vec![text("Second")]
            }
        )
    );
    assert_eq!(
        kinds[16],
        (
            37,
            &BlockKind::Footnote {
                id: "1".into(),
                number: 1,
                spans: vec![text("The footnote.")]
            }
        )
    );
    assert_eq!(kinds.len(), 17);

    let prop = |key: &str, kind, text: &str, items: &[&str]| Property {
        key: key.into(),
        kind,
        text: Some(text.into()),
        items: items.iter().map(|i| i.to_string()).collect(),
    };
    assert_eq!(
        note.properties,
        [
            prop(
                "tags",
                PropertyKind::Tags,
                "idea, größe",
                &["idea", "größe"]
            ),
            prop("done", PropertyKind::Checkbox, "true", &[]),
            prop("due", PropertyKind::Date, "2026-12-11", &[])
        ]
    );
    assert_eq!(
        note.outline,
        [
            Heading {
                level: 1,
                text: "Überschrift 😀".into(),
                line: 5
            },
            Heading {
                level: 2,
                text: "Second".into(),
                line: 36
            }
        ]
    );
    assert_eq!(note.tags, ["#idea", "#größe", "#tag"]);
    assert_eq!(
        note.backlinks,
        [Backlink {
            rel: "Other.md".into(),
            name: "Other".into(),
            lines: vec!["see [[Note]] here".into(), "and [[Note#Second]]".into()]
        }]
    );
    // the notes that name it and do not link to it; its own links, each once, with what
    // they lead to; the tags of the vault with the notes that carry them
    assert_eq!(
        run.app.mentions("Note.md".into()),
        [Candidate {
            name: "Third".into(),
            rel: "Third.md".into()
        }]
    );
    let out = |link: &str, to| Outgoing {
        link: link.into(),
        to,
    };
    assert_eq!(
        note.outgoing,
        [
            out(
                "Other",
                LinkTo::File {
                    rel: "Other.md".into()
                }
            ),
            out("Missing", LinkTo::Missing),
            out(
                "pic.png",
                LinkTo::File {
                    rel: "pic.png".into()
                }
            ),
            out("nothing.png", LinkTo::Missing)
        ]
    );
    let tag = |tag: &str, count| TagCount {
        tag: tag.into(),
        count,
    };
    assert_eq!(
        run.app.tags(),
        [tag("#größe", 1), tag("#idea", 2), tag("#tag", 1)]
    );
    // the notes of a tag: by the property (no line writes it) and by the text; a tag that
    // only begins alike is another one
    let hit = |rel: &str, name: &str, lines: &[(u32, &str)]| SearchHit {
        rel: rel.into(),
        name: name.into(),
        lines: lines
            .iter()
            .map(|(line, text)| SearchLine {
                line: *line,
                text: text.to_string(),
            })
            .collect(),
    };
    assert_eq!(
        run.app.tagged("#IDEA".into()),
        [
            hit("Note.md", "Note", &[]),
            hit("Other.md", "Other", &[(2, "#Idea")])
        ]
    );
    assert_eq!(
        (
            run.app.tagged("#ide".into()),
            run.app.mentions("Nothing.md".into())
        ),
        (vec![], vec![])
    );
    // where lines begin that an editor holds, behind an astral character
    assert_eq!(
        live_at(NOTE.into(), LiveEdit { start: 7, count: 1 }),
        NOTE.split('\n')
            .take(7)
            .map(|l| l.encode_utf16().count() as u32 + 1)
            .sum::<u32>()
    );
    // as it is typed into: the same note, the notes that link to it not looked for
    assert_eq!(
        run.app.note_typed("Note.md".into()),
        Some(Note {
            backlinks: vec![],
            ..note
        })
    );
    run.end();
}

/// What the reading view asks beyond the blocks of the note shown: a Markdown link that
/// means a file of the vault is followed as a wiki link is, footnotes are numbered as the
/// window numbers them (those written in place among the others), and a note embedded in
/// another is its body, or the section the embed names.
#[test]
fn links_footnotes_and_a_note_inside_another() {
    let part = "---\nkind: part\n---\nintro\n\n## Section\n- [ ] inside\n\n## Other\nlast ^mark\n";
    let run = Run::start(
        "reading",
        &[
            (
                "Note.md",
                "[doc](sub/Part.md), [out](https://example.org)\nfirst[^a], second^[in place], third[^none]\n\n[^a]: The *text*.\n",
            ),
            ("sub/Part.md", part),
        ],
    );
    let note = run.app.note("Note.md".into()).unwrap();
    let spans = |i: usize| match &note.blocks[i].kind {
        BlockKind::Text { spans } => spans
            .iter()
            .filter(|s| !matches!(s, Span::Text { .. }))
            .cloned()
            .collect::<Vec<_>>(),
        other => panic!("{other:?}"),
    };
    let [
        Span::Url {
            link: Some(link), ..
        },
        Span::Url { link: None, .. },
    ] = &spans(0)[..]
    else {
        panic!("{:?}", spans(0))
    };
    run.app.run(Command::OpenLink {
        target: link.clone(),
    });
    assert_eq!(
        run.app.tabs().tabs[run.app.tabs().active as usize]
            .rel
            .as_deref(),
        Some("sub/Part.md")
    );
    assert_eq!(
        spans(1),
        [
            Span::Footnote {
                id: "a".into(),
                number: 1,
                text: Some("The *text*.".into())
            },
            Span::InlineNote {
                text: "in place".into(),
                number: 2
            },
            Span::Footnote {
                id: "none".into(),
                number: 3,
                text: None
            }
        ]
    );

    let whole = run.app.note_embed("sub/Part.md".into(), None).unwrap();
    assert_eq!(whole.title, "Part");
    assert_eq!(
        whole.blocks.first().map(|b| (b.line, &b.kind)),
        Some((
            3,
            &BlockKind::Text {
                spans: vec![Span::Text {
                    text: "intro".into()
                }]
            }
        ))
    );
    assert_eq!(whole.blocks.len(), 8);
    let section = run
        .app
        .note_embed("sub/Part.md".into(), Some("Section".into()))
        .unwrap();
    assert_eq!(section.title, "Part > Section");
    assert_eq!(
        section.blocks.iter().map(|b| b.line).collect::<Vec<_>>(),
        [5, 6, 7]
    );
    assert_eq!(
        section.blocks[1].kind,
        BlockKind::Item {
            level: 0,
            marker: ListMarker::Task { done: false },
            spans: vec![Span::Text {
                text: "inside".into()
            }]
        }
    );
    // (a tap on what is drawn of it finds its place in the embedded note's own text)
    assert_eq!(
        section.blocks[1].places,
        [Some(part.find("inside").unwrap() as u32)]
    );
    let block = run
        .app
        .note_embed("sub/Part.md".into(), Some("^mark".into()))
        .unwrap();
    assert_eq!(
        (
            block.title.as_str(),
            block.blocks.len(),
            block.blocks[0].line
        ),
        ("Part > mark", 1, 9)
    );
    // (a section it has not: all of it, as the window shows it)
    assert_eq!(
        run.app
            .note_embed("sub/Part.md".into(), Some("Nowhere".into()))
            .unwrap()
            .blocks,
        whole.blocks
    );
    assert_eq!(run.app.note_embed("Nothing.md".into(), None), None);
    run.end();
}

/// A link and an embed that name a section of the note they stand in: followed in that
/// note, also where the note is shown inside another; the embed shows the section.
#[test]
fn a_section_of_the_note_itself_is_linked_and_embedded() {
    let part = "[[#Sec Two]] and [down](#Sec%20Two)\n\n## Sec Two\nbody ^mark\n";
    let run = Run::start(
        "own",
        &[
            (
                "Note.md",
                "[down](#Summary), [[#Summary]]\n![[#Summary]]\n![[#^mark]]\n![[]]\n\n## Summary\nshort ^mark\n",
            ),
            ("sub/Part.md", part),
        ],
    );
    let links = |blocks: &[Block]| match &blocks[0].kind {
        BlockKind::Text { spans } => spans
            .iter()
            .filter_map(|s| match s {
                Span::Url { link, .. } => link.clone(),
                Span::Wiki { target, .. } => Some(target.clone()),
                _ => None,
            })
            .collect::<Vec<_>>(),
        other => panic!("{other:?}"),
    };
    let note = run.app.note("Note.md".into()).unwrap();
    assert_eq!(links(&note.blocks), ["#Summary", "#Summary"]);
    let embed = |i: usize| match &note.blocks[i].kind {
        BlockKind::Embed {
            shows,
            rel,
            fragment,
            ..
        } => (*shows, rel.clone(), fragment.clone()),
        other => panic!("{other:?}"),
    };
    assert_eq!(
        embed(1),
        (
            Embedded::Note,
            Some("Note.md".into()),
            Some("Summary".into())
        )
    );
    assert_eq!(
        embed(2),
        (Embedded::Note, Some("Note.md".into()), Some("^mark".into()))
    );
    assert_eq!(embed(3).0, Embedded::Missing);
    let shown = run
        .app
        .note_embed("Note.md".into(), Some("Summary".into()))
        .unwrap();
    assert_eq!(
        shown.blocks.iter().map(|b| b.line).collect::<Vec<_>>(),
        [5, 6, 7]
    );

    // inside another note the links name their own note: followed, they lead there
    let inner = run.app.note_embed("sub/Part.md".into(), None).unwrap();
    let targets = links(&inner.blocks);
    assert_eq!(targets.len(), 2);
    for target in targets {
        run.app.run(Command::Open {
            rel: "Note.md".into(),
            new_tab: false,
        });
        run.app.run(Command::OpenLink { target });
        assert_eq!(
            run.app.tabs().tabs[run.app.tabs().active as usize]
                .rel
                .as_deref(),
            Some("sub/Part.md")
        );
    }
    run.end();
}

/// What is folded is kept with the app's Rust half: toggled by line, opened by a link that
/// leads into it, and a callout turned the other way.
#[test]
fn folds_are_kept_and_follow_the_note() {
    let run = Run::start("folds", &[("Note.md", NOTE), ("Other.md", "o\n")]);
    let note = |run: &Run| run.app.note("Note.md".into()).unwrap();
    assert_eq!(note(&run).foldable, [5, 10, 36]);
    assert_eq!(note(&run).folds, []);
    run.app.toggle_fold("Note.md".into(), 5);
    run.app.toggle_fold("Note.md".into(), 7);
    assert_eq!(note(&run).folds, [Fold { line: 5, end: 39 }]);
    // a link to a heading inside what is folded opens it
    run.app.run(Command::OpenLink {
        target: "Note#Second".into(),
    });
    assert!(run.heard().contains(&Effect::ShowLine {
        rel: "Note.md".into(),
        line: 36
    }));
    assert_eq!(note(&run).folds, []);

    run.app.fold_all("Note.md".into(), true);
    assert_eq!(
        note(&run).folds,
        [
            Fold { line: 5, end: 39 },
            Fold { line: 10, end: 12 },
            Fold { line: 36, end: 39 }
        ]
    );
    run.app.fold_all("Note.md".into(), false);
    // the callout is written closed: a fold on its line opens it
    let callout = |run: &Run| {
        note(run).blocks.into_iter().find_map(|b| {
            if let BlockKind::Callout { folded, .. } = b.kind {
                Some(folded)
            } else {
                None
            }
        })
    };
    assert_eq!(callout(&run), Some(true));
    run.app.toggle_fold("Note.md".into(), 16);
    assert_eq!(callout(&run), Some(false));

    // the folds go with the note where it moves, and with it when it is gone
    run.app.toggle_fold("Note.md".into(), 36);
    run.app.run(Command::Rename {
        rel: "Note.md".into(),
        name: "Moved".into(),
    });
    assert_eq!(
        run.app.note("Moved.md".into()).unwrap().folds,
        [Fold { line: 16, end: 17 }, Fold { line: 36, end: 39 }]
    );
    run.app.run(Command::Trash {
        rel: "Moved.md".into(),
    });
    assert_eq!(run.app.call(|host| host.folds.len()), 0);
    run.end();
}

/// The marks of a source editor are ranges in UTF-16 units, also behind characters that
/// are two of them.
#[test]
fn source_marks_are_in_utf16_units() {
    let run = Run::start("marks", &[]);
    let text = "# 😀 Titel\nä 😀 [[Link]] and #tag\n`code` 😀 `more`";
    let utf16: Vec<u16> = text.encode_utf16().collect();
    let marked: Vec<(String, MarkKind)> = run
        .app
        .source_marks(text.into())
        .into_iter()
        .map(|m| {
            (
                String::from_utf16(&utf16[m.start as usize..m.end as usize]).unwrap(),
                m.kind,
            )
        })
        .collect();
    assert_eq!(
        marked,
        [
            ("# 😀 Titel".into(), MarkKind::Heading { level: 1 }),
            ("[[Link]]".into(), MarkKind::Link),
            ("#tag".into(), MarkKind::Tag),
            ("`code`".into(), MarkKind::Code),
            ("`more`".into(), MarkKind::Code)
        ]
    );
    run.end();
}

/// The properties of a note are edited as text, by their type.
#[test]
fn properties_are_edited_as_text() {
    let run = Run::start(
        "props",
        &[("Note.md", "---\ntags: [a]\ndue: 2026-01-01\n---\nbody\n")],
    );
    let set = |key: &str, text: Option<&str>| {
        run.app.run(Command::SetProperty {
            rel: "Note.md".into(),
            key: key.into(),
            text: text.map(str::to_string),
        })
    };
    set("tags", Some("a, #größe"));
    set("title", Some("Ein Titel"));
    assert_eq!(
        run.text("Note.md"),
        "---\ntags:\n  - a\n  - größe\ndue: 2026-01-01\ntitle: Ein Titel\n---\nbody\n"
    );
    // what is no date is not taken for one, and the user is told why
    run.heard();
    set("due", Some("tomorrow"));
    assert!(run.heard().contains(&Effect::Error {
        message: "Type a date as YYYY-MM-DD.".into(),
        file: None
    }));
    set("due", None);
    run.app.run(Command::AddProperty {
        rel: "Note.md".into(),
        key: "count".into(),
    });
    run.app.run(Command::RetypeProperty {
        rel: "Note.md".into(),
        key: "count".into(),
        to: PropertyKind::Number,
    });
    // (the types to choose from, by the names the window gives them)
    let kinds = property_kinds();
    assert_eq!(kinds.len(), 7);
    assert_eq!(
        (kinds[0].clone(), kinds[4].clone()),
        (
            PropertyType {
                kind: PropertyKind::Text,
                name: "Text".into()
            },
            PropertyType {
                kind: PropertyKind::Checkbox,
                name: "Checkbox".into()
            }
        )
    );
    assert_eq!(
        run.text("Note.md"),
        "---\ntags:\n  - a\n  - größe\ntitle: Ein Titel\ncount: 0\n---\nbody\n"
    );
    run.end();
}

/// A save keeps a snapshot; it is listed, read and put back.
#[test]
fn a_snapshot_is_listed_read_and_restored() {
    let run = Run::start("snapshots", &[("Note.md", "old\n")]);
    assert_eq!(run.app.snapshots("Note.md".into()), []);
    run.set_text("Note.md", "first 😀\n");
    run.app.background();
    run.set_text("Note.md", "second\n");
    run.app.background();
    let snaps = run.app.snapshots("Note.md".into());
    assert_eq!(snaps.len(), 1, "{snaps:?}");
    assert!(!snaps[0].label.is_empty());
    let text = run
        .app
        .snapshot_text("Note.md".into(), snaps[0].id.clone())
        .unwrap();
    assert_eq!(text, "first 😀\n");
    assert_eq!(run.app.snapshot_text("Note.md".into(), "0".into()), None);
    run.app.run(Command::RestoreSnapshot {
        rel: "Note.md".into(),
        text,
    });
    assert_eq!(
        (run.text("Note.md"), run.file("Note.md")),
        ("first 😀\n".into(), "first 😀\n".into())
    );
    run.end();
}

/// A file that changed on disk and here at once waits for the user's answer, which the
/// app gives.
#[test]
fn a_conflict_is_told_and_answered() {
    let run = Run::start("conflict", &[("Note.md", "old\n")]);
    // (typed and written in one turn of the thread: no save of its own comes between them)
    let file = run.root.join("Documents/Vault/Note.md");
    run.app.call(move |host| {
        host.run(Command::SetText {
            rel: "Note.md".into(),
            text: "typed here\n".into(),
        });
        fs::write(file, "written elsewhere\n").unwrap();
    });
    run.app.background();
    assert!(run.heard().contains(&Effect::Conflict {
        rel: "Note.md".into()
    }));
    assert_eq!(
        (run.app.conflicts(), run.file("Note.md")),
        (vec!["Note.md".to_string()], "written elsewhere\n".into())
    );
    run.app.answer_conflict("Note.md".into(), true);
    assert!(run.heard().contains(&Effect::NoteReloaded {
        rel: "Note.md".into()
    }));
    assert_eq!(
        (run.app.conflicts(), run.text("Note.md")),
        (vec![], "written elsewhere\n".into())
    );
    run.end();
}

// ---------- editing ----------

/// The edit functions take and give cursors in UTF-16 units: behind an emoji a cursor is
/// two further than the core counts it.
#[test]
fn editing_goes_through_utf16_offsets() {
    let run = Run::start("edit", &[("Größe.md", "# Maße 😀\n"), ("Other.md", "o\n")]);
    let app = &run.app;
    let edited = |text: &str, start: u32, end: u32| {
        Some(Edited {
            text: text.into(),
            start,
            end,
        })
    };
    let units = |s: &str| s.encode_utf16().count() as u32;
    for on in [
        Pref::SmartQuotes { on: true },
        Pref::SmartDashes { on: true },
        Pref::TextReplace { on: true },
    ] {
        app.run(Command::SetPref { pref: on });
    }

    // typing fixes
    assert_eq!(app.typed("😀 \"".into(), 4), edited("😀 “", 4, 4));
    assert_eq!(
        app.typed("😀 “größe\" x".into(), 10),
        edited("😀 “größe” x", 10, 10)
    );
    assert_eq!(app.typed("ä😀 a--".into(), 7), edited("ä😀 a—", 6, 6));
    assert_eq!(app.typed("😀 (c) 😀".into(), 6), edited("😀 © 😀", 4, 4));
    assert_eq!(app.typed("😀 `\"".into(), 5), None);

    // Enter continues a list behind what is typed, and counts on
    let item = "- [x] größer 😀";
    assert_eq!(
        app.key(item.into(), units(item), Key::Enter),
        edited("- [x] größer 😀\n- [ ] ", units(item) + 7, units(item) + 7)
    );
    assert_eq!(
        app.key("😀\n1. ä😀".into(), 9, Key::Enter),
        edited("😀\n1. ä😀\n2. ", 13, 13)
    );
    // in the middle of a line, behind an emoji: a line break there
    assert_eq!(
        app.key("a😀b".into(), 3, Key::Enter),
        edited("a😀\nb", 4, 4)
    );
    // an empty item ends the list
    assert_eq!(
        app.key("😀\n- ".into(), 5, Key::Enter),
        edited("😀\n", 3, 3)
    );
    // CRLF: the `\r` is a char of its line on both sides
    assert_eq!(
        app.key("one\r\n- two".into(), 10, Key::Enter),
        edited("one\r\n- two\n- ", 13, 13)
    );

    // Tab moves a list item in and out, and is the text view's own elsewhere
    assert_eq!(
        app.key("😀\n- ä".into(), 6, Key::Tab),
        edited("😀\n\t- ä", 7, 7)
    );
    assert_eq!(
        app.key("😀\n\t- ä".into(), 7, Key::BackTab),
        edited("😀\n- ä", 6, 6)
    );
    assert_eq!(app.key("😀 plain".into(), 4, Key::Tab), None);

    // completion of a link, behind an emoji
    let typed = "😀 see [[grö";
    let offer = app.offer(typed.into(), units(typed)).unwrap();
    assert_eq!(
        (offer.start, offer.query.as_str(), offer.items.as_slice()),
        (9, "grö", ["Größe".to_string()].as_slice())
    );
    assert_eq!(
        app.take(typed.into(), units(typed), 0),
        edited("😀 see [[Größe]]", 16, 16)
    );
    assert_eq!(app.take(typed.into(), units(typed), 5), None);
    // a heading of a note, by the note's name
    let typed = "[[Größe#ma";
    assert_eq!(
        app.offer(typed.into(), units(typed)).unwrap().items,
        ["Größe#Maße 😀"]
    );
    assert_eq!(
        app.take(typed.into(), units(typed), 0),
        edited("[[Größe#Maße 😀]]", 17, 17)
    );
    // a slash command takes the place of what was typed
    let typed = "😀\n/quo";
    assert_eq!(
        app.offer(typed.into(), units(typed))
            .map(|o| (o.start, o.items)),
        Some((4, vec!["Quote".to_string()]))
    );
    assert_eq!(
        app.take(typed.into(), units(typed), 0),
        edited("😀\n> ", 5, 5)
    );
    assert_eq!(app.offer("😀 nothing here".into(), 5), None);
    // a tag of the vault, behind an emoji: as the note that has it writes it
    run.set_text("Other.md", "o #Maßband #other\n");
    let typed = "😀 #ma";
    assert_eq!(
        app.offer(typed.into(), units(typed))
            .map(|o| (o.start, o.query, o.items)),
        Some((4, "ma".to_string(), vec!["#Maßband".to_string()]))
    );
    assert_eq!(
        app.take(typed.into(), units(typed), 0),
        edited("😀 #Maßband", 11, 11)
    );
    // (a heading of a note after `[[` is no tag)
    assert_eq!(app.offer("[[Other#ma".into(), 10), None);

    // Format and Insert on a selection
    let format = |text: &str, start: u32, end: u32, op: EditOp| {
        Some(app.format(text.into(), start, end, op))
    };
    assert_eq!(
        format("😀 größe 😀", 3, 8, EditOp::Bold),
        edited("😀 **größe** 😀", 5, 10)
    );
    assert_eq!(
        format("😀 größe", 8, 8, EditOp::Italic),
        edited("😀 größe**", 9, 9)
    );
    assert_eq!(
        format("😀 größe", 3, 8, EditOp::WikiLink),
        edited("😀 [[größe]]", 5, 10)
    );
    // (a selection handed in backwards is the same selection)
    assert_eq!(
        format("😀 größe", 8, 3, EditOp::Highlight),
        edited("😀 ==größe==", 5, 10)
    );
    assert_eq!(
        format("😀 **größe**", 3, 12, EditOp::Clear),
        edited("😀 größe", 3, 8)
    );
    assert_eq!(
        format(
            "😀 Titel",
            4,
            4,
            EditOp::Line {
                op: LineOp::Heading { level: 2 }
            }
        ),
        edited("## 😀 Titel", 11, 11)
    );
    assert_eq!(
        format("😀 a\nä b", 0, 8, EditOp::Line { op: LineOp::Task }),
        edited("- [ ] 😀 a\n- [ ] ä b", 20, 20)
    );
    assert_eq!(
        format(
            "😀 xx",
            3,
            5,
            EditOp::Insert {
                text: "[[\u{0}]]".into()
            }
        ),
        edited("😀 [[]]", 5, 5)
    );
    assert_eq!(
        format("😀 x", 4, 4, EditOp::Footnote),
        edited("😀 x[^1]\n\n[^1]: ", 8, 8)
    );

    // the commands of the editor are the core's, every one of them, with the keys of a
    // keyboard as the text view takes them
    let commands = edit_commands();
    assert_eq!(commands.len(), notes_core::edit::commands().len());
    let keyed = |name: &str| {
        commands
            .iter()
            .find(|c| c.name == name)
            .map(|c| (c.menu, c.act.clone(), c.key.as_str(), c.alt, c.shift))
    };
    assert_eq!(
        keyed("Bold"),
        Some((
            EditMenu::Format,
            EditAct::Op { op: EditOp::Bold },
            "b",
            false,
            false
        ))
    );
    assert_eq!(
        keyed("Replace"),
        Some((EditMenu::Edit, EditAct::Replace, "f", true, false))
    );
    assert_eq!(
        keyed("Outdent the list item"),
        Some((
            EditMenu::Edit,
            EditAct::Key { key: Key::BackTab },
            "\t",
            false,
            true
        ))
    );
    assert_eq!(keyed("Table").map(|c| c.0), Some(EditMenu::Insert));
    // each does to a text what it is named for, as the core's own does
    for (ours, theirs) in commands.iter().zip(notes_core::edit::commands()) {
        let (EditAct::Op { op }, notes_core::edit::Act::Op(core)) = (&ours.act, &theirs.act) else {
            continue;
        };
        let mut text = "a 😀 line".to_string();
        let selection = notes_core::edit::apply(&mut text, 2, 3, core);
        let ours = app.format("a 😀 line".into(), 2, 4, op.clone());
        assert_eq!(
            (
                ours.text.as_str(),
                crate::offsets::char_of(&ours.text, ours.start),
                crate::offsets::char_of(&ours.text, ours.end)
            ),
            (text.as_str(), selection.0, selection.1),
            "{}",
            theirs.name
        );
    }
    run.end();
}

/// A part of a note is moved into a note of its own: the selection is in UTF-16 units.
#[test]
fn a_selection_is_extracted_by_utf16_units() {
    let run = Run::start("extract", &[("Note.md", "😀 keep\nmove ä\nstay\n")]);
    // "move ä": from unit 8 (after "😀 keep\n", which is 8 units) to unit 14
    run.app.run(Command::Extract {
        rel: "Note.md".into(),
        start: 8,
        end: 14,
    });
    assert_eq!(run.text("Note.md"), "😀 keep\n[[move ä]]\nstay\n");
    assert_eq!(run.text("move ä.md"), "move ä");
    run.end();
}

/// The keys of the core's list, shown in the palette and listed for a keyboard; the
/// link of a file, and what following a link does, as the window does it.
#[test]
fn keys_and_links() {
    let run = Run::start("links", &[("Note.md", "n\n"), ("Sub/Other.md", "o\n")]);
    fs::create_dir_all(run.root.join("Documents/Second")).unwrap();
    fs::write(run.root.join("Documents/Second/There.md"), "t\n").unwrap();
    // the keys: those of the catalogue and the app's own, each under the palette's name
    let keys = run.app.shortcuts();
    let on = |name: &str| {
        keys.iter()
            .find(|k| k.name == name)
            .map(|k| (k.key.as_str(), k.shift, k.act.clone()))
    };
    assert_eq!(
        on("Create new note"),
        Some((
            "n",
            false,
            PaletteAct::Run {
                command: Command::NewNote {
                    folder: String::new()
                }
            }
        ))
    );
    assert_eq!(
        on("Search in all files"),
        Some(("f", true, PaletteAct::Ask { ask: Ask::Search }))
    );
    assert_eq!(
        on("Open command palette"),
        Some(("p", false, PaletteAct::Ask { ask: Ask::Palette }))
    );
    assert_eq!(keys.len(), 8, "{keys:?}");
    run.open("Note.md");
    let shown = |name: &str| {
        run.app
            .palette(name.into())
            .into_iter()
            .find(|row| row.name == name)
            .map(|row| row.keys)
    };
    let hint = notes_core::command::key_hint;
    assert_eq!(shown("Create new note"), Some(hint("N")));
    assert_eq!(shown("Open quick switcher"), Some(hint("O")));
    assert_eq!(shown("Format: Bold"), Some(hint("B")));
    assert_eq!(shown("Open today's daily note"), Some(String::new()));
    assert!(shown("Search in all files").is_some_and(|k| k.contains('⇧') || k.contains("Shift+")));
    assert_eq!(
        run.app.palette("Copy NotesVault URL".into())[0].act,
        PaletteAct::Ask { ask: Ask::CopyLink }
    );
    // the link of a file leads back to it, from another file and from another vault
    let link = run.app.uri_for("Sub/Other.md".into());
    assert_eq!(
        link,
        "notesvault://open?vault=Vault&file=Sub/Other&exact=Sub/Other.md"
    );
    assert_eq!(
        (
            run.app.follow_link(link.clone()),
            run.app.tabs().tabs[0].rel.clone()
        ),
        (None, Some("Sub/Other.md".into()))
    );
    run.app.run(Command::SwitchVault {
        dir: "Second".into(),
    });
    run.heard();
    assert_eq!(run.app.follow_link(link), None);
    assert!(run.app.vaults().iter().any(|v| v.open && v.name == "Vault"));
    assert_eq!(
        run.app.tabs().tabs[run.app.tabs().active as usize]
            .rel
            .as_deref(),
        Some("Sub/Other.md")
    );
    // by its name alone, a new note, a search
    assert_eq!(
        run.app
            .follow_link("notesvault://open?vault=Second&file=There".into()),
        None
    );
    assert!(
        run.app
            .vaults()
            .iter()
            .any(|v| v.open && v.name == "Second")
    );
    assert_eq!(
        run.app.tabs().tabs[run.app.tabs().active as usize]
            .rel
            .as_deref(),
        Some("There.md")
    );
    assert_eq!(
        run.app
            .follow_link("notesvault://new?name=Made&content=x".into()),
        None
    );
    assert_eq!(
        fs::read_to_string(run.root.join("Documents/Second/Made.md")).unwrap(),
        "x"
    );
    assert_eq!(
        run.app.tabs().tabs[run.app.tabs().active as usize]
            .rel
            .as_deref(),
        Some("Made.md")
    );
    assert_eq!(
        run.app
            .follow_link("notesvault://search?query=needle".into()),
        Some("needle".into())
    );
    assert_eq!(run.app.follow_link("https://example.com".into()), None);
    // a vault the app does not know, a folder anywhere, a file that is gone: said, and
    // nothing is opened or made
    run.heard();
    let outside = run.root.join("Outside");
    fs::create_dir_all(&outside).unwrap();
    fs::write(outside.join("X.md"), "x\n").unwrap();
    for link in [
        "notesvault://open?vault=Nowhere&file=B".to_string(),
        format!(
            "notesvault://open?path={}",
            outside.join("X.md").to_string_lossy()
        ),
        "notesvault://open?vault=Second&file=Gone&exact=Gone.md".to_string(),
    ] {
        assert_eq!(run.app.follow_link(link.clone()), None);
        assert!(
            run.heard()
                .iter()
                .any(|e| matches!(e, Effect::Error { .. })),
            "{link}"
        );
        assert!(
            run.app
                .vaults()
                .iter()
                .any(|v| v.open && v.name == "Second")
        );
    }
    run.end();
}
