//! The agent's `run_python` run for real: the core with the scripts of `notes_script` and
//! the agent of `notes_agent` on it, on a vault in a folder of the test's own, the runner
//! this crate builds (`notes-vault-script`) started for the code the model writes, and the
//! model itself an endpoint on this machine that answers what the test wrote
//! (`notes_agent::stub`). No test reaches the network.
use notes_agent::stub::{Reply, Stub, openai};
use notes_agent::{
    Agent, Answer, Change, Effort, Endpoint, Item, Kind, State, agent, agent_mut, with_agent,
};
use notes_core::app::Core;
use notes_core::test_hooks::{BEFORE_VAULT_WRITE, DATA_DIR};
use notes_core::vault::Effect;
use notes_script::scripts_mut;
use serde_json::json;
use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// One test at a time: each starts programs of its own (see `scripts.rs`).
static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// A bound for a test that would hang otherwise: no test depends on how long anything takes.
const PATIENCE: Duration = Duration::from_secs(120);

/// A vault for one test with the app, its scripts and its agent on it, gone again at its end.
struct App {
    core: Core,
    stub: Stub,
    /// (after the app: gone once it is; made before anything was written into it)
    root: notes_core::test_hooks::TestDir,
    _serial: std::sync::MutexGuard<'static, ()>,
}

impl App {
    /// The app on a vault with two notes and a script, its agent talking to a model that
    /// runs each of `codes` with `run_python` in a turn of its own and answers "Done."
    /// after each.
    fn new(name: &str, codes: &[&str]) -> App {
        let serial = SERIAL
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let root = notes_core::test_hooks::TestDir::new(&format!("nv-agent-python-{name}"));
        for (file, text) in [
            ("Plan.md", "# Plan\n- [ ] ship\n"),
            ("Ideas.md", "An idea.\n"),
            ("Scripts/tidy.py", "print('tidy')\n"),
        ] {
            let path = root.join("V").join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        DATA_DIR.set(Some(root.join("data")));
        let mut core = Core::default();
        notes_script::install(&mut core);
        scripts_mut(&mut core).unwrap().worker =
            Some(PathBuf::from(env!("CARGO_BIN_EXE_notes-vault-script")));
        notes_agent::install(&mut core);
        core.open_vault(root.join("V"), &mut ());
        *core.vault.watch_mut() = None; // (only the test and its code change the vault)

        let mut replies = vec![];
        for code in codes {
            replies.push(Reply::stream(
                openai::open()
                    + &openai::call(0, "call_1", "run_python", &json!({"code": code}))
                    + &openai::close("tool_calls", 50, 5),
            ));
            replies.push(Reply::stream(
                openai::open() + &openai::text("Done.") + &openai::close("stop", 60, 2),
            ));
        }
        let stub = Stub::start(replies);
        let endpoint = Endpoint {
            kind: Kind::OpenAi,
            base_url: format!("{}/v1", stub.url),
            model: "stub-model".into(),
            context_size: None,
            effort: Effort::Default,
            compact_at: None,
            vision: false,
        };
        agent_mut(&mut core)
            .unwrap()
            .configure(endpoint, "sk-test".into());
        App {
            root,
            core,
            stub,
            _serial: serial,
        }
    }

    fn agent(&self) -> &Agent {
        agent(&self.core).unwrap()
    }

    fn disk(&self, rel: &str) -> Option<String> {
        fs::read_to_string(self.root.join("V").join(rel))
            .ok()
            .map(|t| t.replace("\r\n", "\n"))
    }

    /// Frames go by until the turn is over, or waits for the user.
    fn settle(&mut self) {
        let give_up = Instant::now() + PATIENCE;
        loop {
            self.core.tick(Instant::now(), &mut ());
            let a = self.agent();
            if !a.running() || a.session.asking.is_some() || a.session.input.is_some() {
                return;
            }
            assert!(
                Instant::now() < give_up,
                "the turn did not end: {:?}",
                a.session.items
            );
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// The user sends a message: the model runs its next code.
    fn go(&mut self) {
        assert!(with_agent(&mut self.core, |agent, core| agent.send("Go on.", core)).unwrap());
        self.settle();
    }

    /// The kinds of change the user is asked for now; none where nothing is asked.
    fn asked_for(&self) -> Vec<Change> {
        self.agent()
            .session
            .asking
            .as_ref()
            .map(|a| a.kinds.clone())
            .unwrap_or_default()
    }

    /// The user's word on what is asked.
    fn decide(&mut self, answer: Answer) {
        let mut fx = vec![];
        with_agent(&mut self.core, |agent, core| {
            agent.decide(core, answer, &mut (), &mut fx)
        });
        assert!(
            !fx.iter().any(|e| matches!(e, Effect::Error { .. })),
            "{fx:?}"
        );
        self.settle();
    }

    /// What the last `run_python` of the session gave.
    fn last(&self) -> Result<String, String> {
        self.agent()
            .session
            .items
            .iter()
            .rev()
            .find_map(|i| {
                if let Item::Tool(t) = i {
                    t.result.clone()
                } else {
                    None
                }
            })
            .expect("a tool that was answered")
    }

    /// Nothing of the agent's code is left running, or kept.
    fn nothing_runs(&self) -> bool {
        notes_script::scripts(&self.core)
            .unwrap()
            .runs
            .iter()
            .next()
            .is_none()
    }
}

impl Drop for App {
    fn drop(&mut self) {
        agent_mut(&mut self.core).unwrap().new_session().unwrap();
        scripts_mut(&mut self.core).unwrap().runs.clear();
        DATA_DIR.set(None);
    }
}

/// Code that only reads runs without a question, and nothing but the turn itself is asked
/// of the model; code that fails gives its traceback, as an error the model goes on from.
/// The links a rename rewrote that are not on disk yet are written before the model's code
/// starts: what it reads of the files is what the app holds. (Here they are not due in any
/// frame: only the start of the code writes them.)
#[test]
fn python_reads_the_links_a_rename_rewrote() {
    let mut app = App::new(
        "relinks",
        &["print(open('/vault/Ref.md').read(), end='')\n"],
    );
    fs::write(app.root.join("V/Ref.md"), "see [[Ideas]]\n").unwrap();
    app.core.rescan(&mut ());
    app.core.run(
        notes_core::command::Command::Rename {
            rel: "Ideas.md".into(),
            name: "Thoughts".into(),
        },
        &mut (),
    );
    let later = Instant::now() + Duration::from_secs(3600);
    app.core
        .vault
        .dirty_mut()
        .values_mut()
        .for_each(|t| *t = later);
    assert_eq!(app.core.vault.relinks_waiting(), 1);
    assert_eq!(app.disk("Ref.md").as_deref(), Some("see [[Ideas]]\n"));
    app.go();
    assert_eq!(app.last(), Ok("see [[Thoughts]]\n".to_string()));
    assert_eq!(app.disk("Ref.md").as_deref(), Some("see [[Thoughts]]\n"));
}

/// The code waits for the user's word while the user renames a note many others link to:
/// refused or allowed, it goes on with every link that rename rewrote on disk (code can catch
/// the refusal and read on). The links are not due in any frame here: only the word handed
/// over writes them, before the code goes on: before Python is answered, refused or not.
#[test]
fn python_answered_after_a_rename_reads_its_links() {
    let code = "import vault\ntry:\n    vault.append('Ideas.md', 'x\\n')\nexcept PermissionError:\n    pass\nprint(sum('[[Later]]' in open('/vault/' + f).read() for f in ['R0.md', 'R1.md', 'R2.md']))\n";
    let mut app = App::new("answer-relinks", &[code, code]);
    for (k, answer) in [Answer::Reject, Answer::Allow].into_iter().enumerate() {
        let name = if k == 0 { "Plan.md" } else { "Later.md" };
        for i in 0..3 {
            fs::write(
                app.root.join(format!("V/R{i}.md")),
                format!("see [[{}]]\n", name.trim_end_matches(".md")),
            )
            .unwrap();
        }
        app.core.rescan(&mut ());
        app.go();
        assert_eq!(app.asked_for(), [Change::PythonNotes], "{answer:?}");
        // (renamed with the core told of no run: its links left waiting, as those of a rename
        // from before the run are — a rename while it runs writes them at once)
        let host = app.core.scripts.take();
        app.core.run(
            notes_core::command::Command::Rename {
                rel: name.into(),
                name: if k == 0 { "Later" } else { "Plan" }.into(),
            },
            &mut (),
        );
        app.core.scripts = host;
        let later = Instant::now() + Duration::from_secs(3600);
        app.core
            .vault
            .dirty_mut()
            .values_mut()
            .for_each(|t| *t = later);
        assert_eq!(app.core.vault.relinks_waiting(), 3, "{answer:?}");
        // (each link written slowly: what goes on before they are all written reads old ones)
        BEFORE_VAULT_WRITE.set(Some(|_| std::thread::sleep(Duration::from_millis(100))));
        app.decide(answer);
        BEFORE_VAULT_WRITE.set(None);
        let want = if k == 0 { "3\n" } else { "0\n" };
        assert_eq!(app.last(), Ok(want.to_string()), "{answer:?}");
    }
}

#[test]
fn python_runs_without_asking_where_it_only_reads() {
    let reads = "import vault\nprint(vault.notes())\nprint(len(vault.read('Plan.md')))\n";
    let mut app = App::new(
        "reads",
        &[
            reads,
            "import vault\nprint('before')\nprint(1 / 0)\n",
            "x = 1\n",
        ],
    );
    app.go();
    assert_eq!(app.last(), Ok("['Ideas.md', 'Plan.md']\n18\n".to_string()));
    assert_eq!(
        (
            app.agent().session.state.clone(),
            app.agent().session.items.last()
        ),
        (State::Idle, Some(&Item::Text("Done.".into())))
    );
    assert!(app.nothing_runs());
    assert_eq!(app.stub.asked().len(), 2, "the call, and what it gave");

    app.go();
    let failed = app.last().unwrap_err();
    assert!(
        failed.starts_with("before\n") && failed.contains("ZeroDivisionError"),
        "{failed}"
    );
    assert_eq!(
        app.agent().session.state,
        State::Idle,
        "the model heard of it, and answered"
    );

    app.go();
    assert_eq!(
        app.last(),
        Ok("(The code ran, and printed nothing.)\n".to_string())
    );
    assert!(app.nothing_runs());
}

/// Code is stopped by the sandbox at the first change of a kind that is not allowed, and
/// the user is asked for that kind, with the code shown. Rejected, the call fails; allowed,
/// the code runs on; and what is allowed for the session is allowed by kind, not for all
/// code.
#[test]
fn python_is_asked_for_by_the_kinds_of_change_it_makes() {
    let note = "import vault\nvault.append('Ideas.md', 'more\\n')\nprint(vault.read('Ideas.md'))\n";
    let both = "import vault\nvault.append('Ideas.md', 'again\\n')\nvault.trash('Plan.md')\nprint(vault.notes())\n";
    let mut app = App::new("kinds", &[note, note, note, both, both]);

    // asked at the call; rejected: the change is not made, and the model is told
    app.go();
    let asking = app
        .agent()
        .session
        .asking
        .clone()
        .expect("the change is asked for");
    assert_eq!(
        (asking.kinds.as_slice(), asking.detail.as_str()),
        ([Change::PythonNotes].as_slice(), note)
    );
    assert!(asking.what.contains("Ideas.md"), "{}", asking.what);
    assert!(app.agent().running() && !app.nothing_runs());
    app.decide(Answer::Reject);
    assert!(
        app.last().unwrap_err().contains("PermissionError"),
        "{:?}",
        app.last()
    );
    assert_eq!(app.disk("Ideas.md").as_deref(), Some("An idea.\n"));
    assert_eq!(app.agent().session.state, State::Idle);
    assert!(app.nothing_runs());

    // allowed once: it runs through, and the next code of the kind is asked for again
    app.go();
    app.decide(Answer::Allow);
    assert_eq!(app.last(), Ok("An idea.\nmore\n\n".to_string()));
    app.go();
    assert_eq!(app.asked_for(), [Change::PythonNotes]);
    app.decide(Answer::AllowSession);
    assert_eq!(
        app.disk("Ideas.md").as_deref(),
        Some("An idea.\nmore\nmore\n")
    );

    // notes are allowed for the session now: code that also trashes is asked for that alone
    app.go();
    assert_eq!(app.asked_for(), [Change::PythonDelete]);
    app.decide(Answer::Reject);
    assert!(
        app.last().unwrap_err().contains("PermissionError"),
        "{:?}",
        app.last()
    );
    assert!(
        app.disk("Plan.md").is_some()
            && app.disk("Ideas.md").as_deref() == Some("An idea.\nmore\nmore\nagain\n"),
        "the note was allowed, the trash was not"
    );
    app.go();
    app.decide(Answer::Allow);
    assert_eq!(app.last(), Ok("['Ideas.md']\n".to_string()));
    assert!(app.disk("Plan.md").is_none() && app.nothing_runs());
}

/// Code runs with what is allowed at the moment it starts: a kind that is always allowed is
/// not asked for, and one that was taken back since, in another running app, is asked for
/// like any other. Code that catches the refusal goes on without the change.
#[test]
fn python_runs_with_what_is_allowed_when_it_starts() {
    let code = "import vault\nvault.rename('Plan.md', 'Later')\nvault.append('Ideas.md', 'x\\n')\nprint('done')\n";
    let quiet = "import vault\ntry:\n    vault.trash('Ideas.md')\nexcept PermissionError as e:\n    print('refused:', e)\n";
    let mut app = App::new("still-allowed", &[code, code, quiet]);
    with_agent(&mut app.core, |agent, core| {
        agent.set_always(core, Change::PythonNotes, true)
    })
    .unwrap()
    .unwrap();

    // notes are always allowed: the question is about the move alone
    app.go();
    assert_eq!(app.asked_for(), [Change::PythonMove]);
    app.decide(Answer::Allow);
    assert_eq!(
        (app.last(), app.disk("Ideas.md").as_deref()),
        (Ok("done\n".to_string()), Some("An idea.\nx\n"))
    );

    // taken back elsewhere (the other app writes the file): the note is asked for too
    fs::rename(app.root.join("V/Later.md"), app.root.join("V/Plan.md")).unwrap();
    app.core.rescan(&mut ());
    fs::write(app.root.join("data/agent-allowed.json"), "{}\n").unwrap();
    app.go();
    assert_eq!(app.asked_for(), [Change::PythonMove]);
    app.decide(Answer::Allow);
    assert_eq!(
        app.asked_for(),
        [Change::PythonNotes],
        "the note is asked for on its own: {:?}",
        app.agent().session.items.last()
    );
    assert_eq!(
        (
            app.disk("Later.md").is_some(),
            app.disk("Ideas.md").as_deref()
        ),
        (true, Some("An idea.\nx\n")),
        "the move was allowed, the note waits"
    );
    app.decide(Answer::Reject);
    assert!(
        app.last().unwrap_err().contains("PermissionError"),
        "{:?}",
        app.last()
    );
    assert_eq!(app.disk("Ideas.md").as_deref(), Some("An idea.\nx\n"));

    // a refusal the code catches is no failure of the call
    app.go();
    assert_eq!(app.asked_for(), [Change::PythonDelete]);
    app.decide(Answer::Reject);
    assert_eq!(
        app.last(),
        Ok("refused: the user did not allow trash()\n".to_string())
    );
    assert!(app.disk("Ideas.md").is_some());
}

/// A script is a kind of its own: code that may change notes is asked before it writes one.
#[test]
fn python_is_asked_before_it_writes_a_script() {
    let script = "import vault\nvault.append('Ideas.md', 'x\\n')\nvault.write('Scripts/tidy.py', 'import vault\\nvault.trash(\"Plan.md\")\\n')\nprint('written')\n";
    let mut app = App::new("held", &[script]);
    app.go();
    assert_eq!(app.asked_for(), [Change::PythonNotes]);
    app.decide(Answer::AllowSession);
    let asking = app
        .agent()
        .session
        .asking
        .clone()
        .expect("the script is asked for");
    assert_eq!(asking.kinds, [Change::PythonScripts]);
    assert!(asking.what.contains("Scripts/tidy.py"), "{}", asking.what);
    assert_eq!(
        (
            app.disk("Ideas.md").as_deref(),
            app.disk("Scripts/tidy.py").as_deref()
        ),
        (Some("An idea.\nx\n"), Some("print('tidy')\n")),
        "the note was allowed, the script waits"
    );
    app.decide(Answer::Reject);
    assert!(
        app.last().unwrap_err().contains("PermissionError"),
        "{:?}",
        app.last()
    );
    assert_eq!(
        app.disk("Scripts/tidy.py").as_deref(),
        Some("print('tidy')\n")
    );
}

/// What the code asks the user is asked in the session, and answered there; and a turn that
/// is stopped ends the code it ran.
#[test]
fn python_asks_the_user_and_ends_with_its_turn() {
    let ask = "import vault\ncolour = vault.pick('Which colour?', ['Red', 'Blue'])\nvault.create('Colour.md', colour)\nprint('picked', colour)\n";
    let mut app = App::new("asks", &[ask, ask]);
    for kind in [
        Change::PythonNotes,
        Change::PythonFiles,
        Change::PythonScripts,
        Change::PythonMove,
        Change::PythonDelete,
    ] {
        with_agent(&mut app.core, |agent, core| {
            agent.set_always(core, kind, true)
        })
        .unwrap()
        .unwrap();
    }
    app.go();
    let question = app.agent().session.input.clone().expect("the code asks");
    assert_eq!(
        (question.text.as_str(), question.options.as_slice()),
        (
            "Which colour?",
            ["Red".to_string(), "Blue".to_string()].as_slice()
        )
    );
    let mut fx = vec![];
    with_agent(&mut app.core, |agent, core| {
        agent.answer(core, "Blue".into(), &mut (), &mut fx)
    });
    app.settle();
    assert_eq!(
        (app.last(), app.disk("Colour.md").as_deref()),
        (Ok("picked Blue\n".to_string()), Some("Blue"))
    );
    assert!(app.agent().session.input.is_none() && app.agent().session.asking.is_none());

    app.go();
    assert!(app.agent().session.input.is_some() && !app.nothing_runs());
    agent_mut(&mut app.core).unwrap().stop();
    assert_eq!(app.agent().session.state, State::Stopped);
    assert!(app.agent().session.input.is_none() && app.last().is_err());
    app.core.tick(Instant::now(), &mut ());
    assert!(app.nothing_runs(), "the code of a stopped turn is ended");
}
