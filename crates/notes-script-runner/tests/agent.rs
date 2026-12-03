//! The agent's `run_python` run for real: the core with the scripts of `notes_script` and
//! the agent of `notes_agent` on it, on a vault in a folder of the test's own, the runner
//! this crate builds (`notes-vault-script`) started for the code the model writes, and the
//! model itself an endpoint on this machine that answers what the test wrote
//! (`notes_agent::stub`). No test reaches the network.
use notes_agent::stub::{Reply, Stub, openai};
use notes_agent::{Agent, Answer, Change, Effort, Endpoint, Item, Kind, State, agent, agent_mut, with_agent};
use notes_core::app::Core;
use notes_core::test_hooks::DATA_DIR;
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

/// What the model that classifies answers for a piece of code.
enum Class {
    /// these kinds of change
    Is(&'static [&'static str]),
    /// something that is no classification
    Unreadable,
    /// it is not asked: every kind is allowed already
    NotAsked,
}

/// A vault for one test with the app, its scripts and its agent on it, gone again at its end.
struct App {
    root: PathBuf,
    core: Core,
    stub: Stub,
    _serial: std::sync::MutexGuard<'static, ()>,
}

impl App {
    /// The app on a vault with two notes and a script, its agent talking to a model that
    /// runs each of `codes` with `run_python` in a turn of its own and answers "Done."
    /// after each; asked what a code changes, it answers the class given with it.
    fn new(name: &str, codes: &[(&str, Class)]) -> App {
        let serial = SERIAL.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let root = notes_core::test_hooks::temp_dir().join(format!("nv-agent-python-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        for (file, text) in [("Plan.md", "# Plan\n- [ ] ship\n"), ("Ideas.md", "An idea.\n"), ("Scripts/tidy.py", "print('tidy')\n")] {
            let path = root.join("V").join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        DATA_DIR.set(Some(root.join("data")));
        let mut core = Core::default();
        notes_script::install(&mut core);
        scripts_mut(&mut core).unwrap().worker = Some(PathBuf::from(env!("CARGO_BIN_EXE_notes-vault-script")));
        notes_agent::install(&mut core);
        core.open_vault(root.join("V"), &mut ());
        *core.vault.watch_mut() = None; // (only the test and its code change the vault)

        let mut replies = vec![];
        for (code, class) in codes {
            replies.push(Reply::stream(openai::open() + &openai::call(0, "call_1", "run_python", &json!({"code": code})) + &openai::close("tool_calls", 50, 5)));
            match class {
                Class::Is(kinds) => replies.push(Reply::Json(200, openai::whole(&json!({"changes": kinds}).to_string()))),
                Class::Unreadable => replies.push(Reply::Json(200, openai::whole("I would rather not say."))),
                Class::NotAsked => {}
            }
            replies.push(Reply::stream(openai::open() + &openai::text("Done.") + &openai::close("stop", 60, 2)));
        }
        let stub = Stub::start(replies);
        let endpoint = Endpoint { kind: Kind::OpenAi, base_url: format!("{}/v1", stub.url), model: "stub-model".into(), context_size: None, effort: Effort::Default };
        agent_mut(&mut core).unwrap().configure(endpoint, "sk-test".into());
        App { root, core, stub, _serial: serial }
    }

    fn agent(&self) -> &Agent {
        agent(&self.core).unwrap()
    }

    fn disk(&self, rel: &str) -> Option<String> {
        fs::read_to_string(self.root.join("V").join(rel)).ok().map(|t| t.replace("\r\n", "\n"))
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
            assert!(Instant::now() < give_up, "the turn did not end: {:?}", a.session.items);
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
        self.agent().session.asking.as_ref().map(|a| a.kinds.clone()).unwrap_or_default()
    }

    /// The user's word on what is asked.
    fn decide(&mut self, answer: Answer) {
        let mut fx = vec![];
        with_agent(&mut self.core, |agent, core| agent.decide(core, answer, &mut (), &mut fx));
        assert!(!fx.iter().any(|e| matches!(e, Effect::Error { .. })), "{fx:?}");
        self.settle();
    }

    /// What the last `run_python` of the session gave.
    fn last(&self) -> Result<String, String> {
        self.agent().session.items.iter().rev().find_map(|i| if let Item::Tool(t) = i { t.result.clone() } else { None }).expect("a tool that was answered")
    }

    /// Nothing of the agent's code is left running, or kept.
    fn nothing_runs(&self) -> bool {
        notes_script::scripts(&self.core).unwrap().runs.iter().next().is_none()
    }
}

impl Drop for App {
    fn drop(&mut self) {
        agent_mut(&mut self.core).unwrap().new_session().unwrap();
        scripts_mut(&mut self.core).unwrap().runs.clear();
        DATA_DIR.set(None);
        let _ = fs::remove_dir_all(&self.root);
    }
}

/// Before code runs, the model is asked in a request of its own what the code changes: it
/// is sent the code and nothing of the conversation. Code found to only read runs without
/// a question; code that fails gives its traceback, as an error the model goes on from.
#[test]
fn python_is_classified_and_runs_without_asking_where_it_only_reads() {
    let reads = "import vault\nprint(vault.notes())\nprint(len(vault.read('Plan.md')))\n";
    let mut app = App::new("reads", &[(reads, Class::Is(&[])), ("import vault\nprint('before')\nprint(1 / 0)\n", Class::Is(&[])), ("x = 1\n", Class::Is(&[]))]);
    app.go();
    assert_eq!(app.last(), Ok("['Ideas.md', 'Plan.md']\n18\n".to_string()));
    assert_eq!((app.agent().session.state.clone(), app.agent().session.items.last()), (State::Idle, Some(&Item::Text("Done.".into()))));
    assert!(app.nothing_runs());

    // the classification was asked for between the two requests of the turn, on its own
    let asked = app.stub.asked();
    assert_eq!(asked.len(), 3);
    let classify = &asked[1].body;
    assert!(classify.get("tools").is_none() && classify.get("stream").is_none_or(|s| s == false), "{classify}");
    let sent = classify["messages"].to_string();
    assert!(sent.contains("You classify Python code") && sent.contains("print(vault.notes())"), "{sent}");
    assert!(!sent.contains("Go on.") && !sent.contains("You are the assistant"), "nothing of the conversation is sent with it: {sent}");

    app.go();
    let failed = app.last().unwrap_err();
    assert!(failed.starts_with("before\n") && failed.contains("ZeroDivisionError"), "{failed}");
    assert_eq!(app.agent().session.state, State::Idle, "the model heard of it, and answered");

    app.go();
    assert_eq!(app.last(), Ok("(The code ran, and printed nothing.)\n".to_string()));
    assert!(app.nothing_runs());
}

/// Code found to change the vault is asked for before it runs, by the kinds of change it
/// makes, with the code shown. Rejected, it does not run; allowed, it runs without another
/// question; and what is allowed for the session is allowed by kind, not for all code.
#[test]
fn python_is_asked_for_by_the_kinds_of_change_it_makes() {
    let note = "import vault\nvault.append('Ideas.md', 'more\\n')\nprint(vault.read('Ideas.md'))\n";
    let both = "import vault\nvault.append('Ideas.md', 'again\\n')\nvault.trash('Plan.md')\nprint(vault.notes())\n";
    let mut app = App::new("kinds", &[(note, Class::Is(&["notes"])), (note, Class::Is(&["notes"])), (note, Class::Is(&["notes"])), (both, Class::Is(&["notes", "delete"])), (both, Class::Is(&["delete", "notes"]))]);

    // asked before anything runs; rejected: it never runs, and the model is told
    app.go();
    let asking = app.agent().session.asking.clone().expect("the change is asked for");
    assert_eq!((asking.kinds.as_slice(), asking.what.as_str(), asking.detail.as_str()), ([Change::PythonNotes].as_slice(), "Run Python that will: create or change notes", note));
    assert!(app.agent().running() && app.nothing_runs());
    app.decide(Answer::Reject);
    assert!(app.last().unwrap_err().contains("did not allow"));
    assert_eq!(app.disk("Ideas.md").as_deref(), Some("An idea.\n"));
    assert_eq!(app.agent().session.state, State::Idle);

    // allowed once: it runs through, and the next code of the kind is asked for again
    app.go();
    app.decide(Answer::Allow);
    assert_eq!(app.last(), Ok("An idea.\nmore\n\n".to_string()));
    app.go();
    assert_eq!(app.asked_for(), [Change::PythonNotes]);
    app.decide(Answer::AllowSession);
    assert_eq!(app.disk("Ideas.md").as_deref(), Some("An idea.\nmore\nmore\n"));

    // notes are allowed for the session now: code that also trashes is asked for that alone
    app.go();
    let asking = app.agent().session.asking.clone().expect("the trash is asked for");
    assert_eq!((asking.kinds.as_slice(), asking.what.as_str()), ([Change::PythonDelete].as_slice(), "Run Python that will: trash or merge files"));
    app.decide(Answer::Reject);
    assert!(app.disk("Plan.md").is_some() && app.disk("Ideas.md").as_deref() == Some("An idea.\nmore\nmore\n"), "rejected: nothing of it ran");
    app.go();
    app.decide(Answer::Allow);
    assert_eq!(app.last(), Ok("['Ideas.md']\n".to_string()));
    assert!(app.disk("Plan.md").is_none() && app.nothing_runs());
}

/// Code runs with the kinds of change the user was asked about for it and said yes to, and
/// with what is allowed at the moment it starts: a kind that was allowed when they were
/// asked (so the question did not name it) and was taken back since, in another running
/// app, is asked for at the call like any other.
#[test]
fn python_runs_with_what_was_said_yes_to_and_what_is_still_allowed() {
    let code = "import vault\nvault.rename('Plan.md', 'Later')\nvault.append('Ideas.md', 'x\\n')\nprint('done')\n";
    let mut app = App::new("still-allowed", &[(code, Class::Is(&["notes", "move"])), (code, Class::Is(&["notes", "move"]))]);
    with_agent(&mut app.core, |agent, core| agent.set_always(core, Change::PythonNotes, true)).unwrap().unwrap();

    // notes are always allowed: the question is about the move alone
    app.go();
    assert_eq!(app.asked_for(), [Change::PythonMove]);
    // taken back elsewhere while the question stands (the other app writes the file)
    fs::write(app.root.join("data/agent-allowed.json"), "{}\n").unwrap();
    app.decide(Answer::Allow);
    assert_eq!(app.asked_for(), [Change::PythonNotes], "the note is asked for on its own: {:?}", app.agent().session.items.last());
    assert_eq!((app.disk("Later.md").is_some(), app.disk("Ideas.md").as_deref()), (true, Some("An idea.\n")), "the move was allowed, the note waits");
    app.decide(Answer::Reject);
    assert!(app.last().unwrap_err().contains("PermissionError"), "{:?}", app.last());
    assert_eq!(app.disk("Ideas.md").as_deref(), Some("An idea.\n"));

    // and where nothing was taken back, the yes to the move is all it needs
    fs::rename(app.root.join("V/Later.md"), app.root.join("V/Plan.md")).unwrap();
    app.core.rescan(&mut ());
    with_agent(&mut app.core, |agent, core| agent.set_always(core, Change::PythonNotes, true)).unwrap().unwrap();
    app.go();
    assert_eq!(app.asked_for(), [Change::PythonMove]);
    app.decide(Answer::Allow);
    assert_eq!((app.last(), app.disk("Ideas.md").as_deref()), (Ok("done\n".to_string()), Some("An idea.\nx\n")));
}

/// The classification is a help to ask well, not what the vault's safety rests on: code
/// that changes what it was not found to change is stopped at that call by the sandbox, and
/// the user is asked for that kind of change. So is code whose classification failed.
#[test]
fn python_is_held_to_what_it_was_found_to_change() {
    let script = "import vault\nvault.append('Ideas.md', 'x\\n')\nvault.write('Scripts/tidy.py', 'import vault\\nvault.trash(\"Plan.md\")\\n')\nprint('written')\n";
    let quiet = "import vault\ntry:\n    vault.trash('Ideas.md')\nexcept PermissionError as e:\n    print('refused:', e)\n";
    let mut app = App::new("held", &[(script, Class::Is(&["notes"])), (quiet, Class::Is(&[])), (quiet, Class::Unreadable)]);

    // found to change notes; it also writes a script: asked for at that call, as that kind
    app.go();
    assert_eq!(app.asked_for(), [Change::PythonNotes]);
    app.decide(Answer::AllowSession);
    let asking = app.agent().session.asking.clone().expect("the script is asked for");
    assert_eq!(asking.kinds, [Change::PythonScripts]);
    assert!(asking.what.contains("Scripts/tidy.py"), "{}", asking.what);
    assert_eq!((app.disk("Ideas.md").as_deref(), app.disk("Scripts/tidy.py").as_deref()), (Some("An idea.\nx\n"), Some("print('tidy')\n")), "the note was allowed, the script waits");
    app.decide(Answer::Reject);
    assert!(app.last().unwrap_err().contains("PermissionError"), "{:?}", app.last());
    assert_eq!(app.disk("Scripts/tidy.py").as_deref(), Some("print('tidy')\n"));

    // found to only read, and it trashes: asked at the call, and refused there
    app.go();
    assert_eq!(app.asked_for(), [Change::PythonDelete]);
    assert!(app.disk("Ideas.md").is_some());
    app.decide(Answer::Reject);
    assert_eq!(app.last(), Ok("refused: the user did not allow trash()\n".to_string()));

    // no classification to be had: nothing is assumed of the code, and it is asked at the call
    app.go();
    assert_eq!(app.asked_for(), [Change::PythonDelete]);
    app.decide(Answer::Allow);
    assert!(app.disk("Ideas.md").is_none());
    assert_eq!(app.last(), Ok("(The code ran, and printed nothing.)\n".to_string()));
}

/// Where every kind of change is allowed already, nothing is classified; what the code asks
/// the user is asked in the session, and answered there; and a turn that is stopped ends
/// the code it ran.
#[test]
fn python_asks_the_user_and_ends_with_its_turn() {
    let ask = "import vault\ncolour = vault.pick('Which colour?', ['Red', 'Blue'])\nvault.create('Colour.md', colour)\nprint('picked', colour)\n";
    let mut app = App::new("asks", &[(ask, Class::NotAsked), (ask, Class::NotAsked)]);
    for kind in [Change::PythonNotes, Change::PythonFiles, Change::PythonScripts, Change::PythonMove, Change::PythonDelete] {
        with_agent(&mut app.core, |agent, core| agent.set_always(core, kind, true)).unwrap().unwrap();
    }
    app.go();
    let question = app.agent().session.input.clone().expect("the code asks");
    assert_eq!((question.text.as_str(), question.options.as_slice()), ("Which colour?", ["Red".to_string(), "Blue".to_string()].as_slice()));
    let mut fx = vec![];
    with_agent(&mut app.core, |agent, core| agent.answer(core, "Blue".into(), &mut (), &mut fx));
    app.settle();
    assert_eq!((app.last(), app.disk("Colour.md").as_deref()), (Ok("picked Blue\n".to_string()), Some("Blue")));
    assert!(app.agent().session.input.is_none() && app.agent().session.asking.is_none());
    assert_eq!(app.stub.asked().len(), 2, "nothing was classified");

    app.go();
    assert!(app.agent().session.input.is_some() && !app.nothing_runs());
    agent_mut(&mut app.core).unwrap().stop();
    assert_eq!(app.agent().session.state, State::Stopped);
    assert!(app.agent().session.input.is_none() && app.last().is_err());
    app.core.tick(Instant::now(), &mut ());
    assert!(app.nothing_runs(), "the code of a stopped turn is ended");
}
