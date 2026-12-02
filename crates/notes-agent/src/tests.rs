//! The agent run for real, without a network: the core (`notes_core::app::Core`) with an
//! `Agent` on it, on a vault in a folder of the test's own, talking to an endpoint on this
//! machine that answers what the test wrote (`crate::stub`), in both wire formats. Frames go
//! by as a frontend's would: `Core::tick`, which lets the agent take in what arrived.
use super::*;
use crate::stub::{Part, Reply, Stub, anthropic, openai};
use notes_core::test_hooks::DATA_DIR;
use serde_json::json;
use std::path::PathBuf;

/// A bound for a test that would hang otherwise: no test depends on how long anything takes.
const PATIENCE: Duration = Duration::from_secs(60);

const FRUIT: &str = "# Fruit\n\nAn apple a day keeps the doctor away.\nPears are fine too.\n";

/// A vault for one test with the app and its agent on it, gone again at its end.
struct App {
    root: PathBuf,
    core: Core,
}

impl App {
    fn new(name: &str) -> App {
        let root = notes_core::test_hooks::temp_dir().join(format!("nv-agent-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for (file, text) in [("Fruit.md", FRUIT), ("Projects/Plan.md", "# Plan\n\n- [ ] buy apples\n"), ("Projects/data.csv", "a,b\n1,2\n"), (".obsidian/app.json", "{}")] {
            let path = root.join("V").join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        DATA_DIR.set(Some(root.join("data")));
        let mut core = Core::default();
        core.hand_off = false;
        install(&mut core);
        core.open_vault(root.join("V"), &mut ());
        *core.vault.watch_mut() = None; // (only the test changes the vault)
        App { root, core }
    }

    fn agent(&self) -> &Agent {
        agent(&self.core).expect("the agent that was installed")
    }

    fn agent_mut(&mut self) -> &mut Agent {
        agent_mut(&mut self.core).expect("the agent that was installed")
    }

    /// The agent talks to `stub` as an endpoint of `kind` from now on.
    fn talk_to(&mut self, stub: &Stub, kind: Kind, effort: Effort) {
        // (an OpenAI-compatible address names its version, an Anthropic one does not)
        let base_url = if kind == Kind::OpenAi { format!("{}/v1", stub.url) } else { stub.url.clone() };
        self.agent_mut().configure(Endpoint { kind, base_url, model: "stub-model".into(), context_size: None, effort }, "sk-test".into());
    }

    /// One frame at `now`.
    fn frame(&mut self, now: Instant) -> Vec<Effect> {
        self.core.tick(now, &mut ())
    }

    /// Frames at `now` go by until `done` says so of the agent.
    fn until(&mut self, now: Instant, done: impl Fn(&Agent) -> bool) {
        let give_up = Instant::now() + PATIENCE;
        loop {
            self.frame(now);
            if done(self.agent()) {
                return;
            }
            assert!(Instant::now() < give_up, "it did not come to that: {:?}, {:?}, {:?}", self.agent().session.state, self.agent().session.items, self.agent().reach);
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// The user sends `text`, and frames go by until the turn is over.
    fn ask(&mut self, text: &str) {
        assert!(self.agent_mut().send(text, || {}), "the message was not taken");
        self.until(Instant::now(), |a| !a.running());
    }
}

impl Drop for App {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// The three requests of a turn in which the model searches, reads, and answers.
fn search_read_answer(kind: Kind) -> Vec<Reply> {
    let (search, read) = (json!({"query": "apple"}), json!({"path": "Fruit.md"}));
    match kind {
        Kind::OpenAi => vec![
            Reply::stream(openai::open() + &openai::text("Let me ") + &openai::text("look.") + &openai::call(0, "call_1", "search", &search) + &openai::close("tool_calls", 100, 10)),
            Reply::stream(openai::open() + &openai::call(0, "call_2", "read", &read) + &openai::close("tool_calls", 150, 8)),
            Reply::stream(openai::open() + &openai::text("Apples are in ") + &openai::text("[[Fruit]].") + &openai::close("stop", 220, 7)),
        ],
        Kind::Anthropic => vec![
            Reply::stream(anthropic::open(100) + &anthropic::text(0, &["Let me ", "look."]) + &anthropic::call(1, "toolu_1", "search", &search) + &anthropic::close("tool_use", 10)),
            Reply::stream(anthropic::open(150) + &anthropic::call(0, "toolu_2", "read", &read) + &anthropic::close("tool_use", 8)),
            Reply::stream(anthropic::open(220) + &anthropic::text(0, &["Apples are in ", "[[Fruit]]."]) + &anthropic::close("end_turn", 7)),
        ],
    }
}

/// A turn that answers `text` and calls nothing.
fn answer(kind: Kind, text: &str) -> Reply {
    match kind {
        Kind::OpenAi => Reply::stream(openai::open() + &openai::text(text) + &openai::close("stop", 10, 2)),
        Kind::Anthropic => Reply::stream(anthropic::open(10) + &anthropic::text(0, &[text]) + &anthropic::close("end_turn", 2)),
    }
}

/// A question about the vault: the model calls `search` and `read`, which are answered from
/// the vault, and its streamed answer arrives — for both kinds of endpoint.
#[test]
fn a_question_is_answered_with_the_tools_of_the_vault() {
    for kind in [Kind::OpenAi, Kind::Anthropic] {
        let stub = Stub::start(search_read_answer(kind));
        let mut app = App::new(&format!("tools-{kind:?}"));
        app.talk_to(&stub, kind, Effort::Default);
        app.ask("Where are the apples?");

        let session = &app.agent().session;
        assert_eq!(session.state, State::Idle, "{kind:?}: {:?}", session.items);
        let [Item::User(q), Item::Text(first), Item::Tool(search), Item::Tool(read), Item::Text(last)] = session.items.as_slice() else { panic!("{kind:?}: {:?}", session.items) };
        assert_eq!((q.as_str(), first.as_str(), last.as_str()), ("Where are the apples?", "Let me look.", "Apples are in [[Fruit]]."));
        assert_eq!((search.summary(), read.summary()), ("search apple".to_string(), "read Fruit.md".to_string()));
        let found = search.result.clone().unwrap().unwrap();
        assert!(found.contains("Fruit.md:3: An apple a day keeps the doctor away.") && found.contains("Projects/Plan.md:3: - [ ] buy apples"), "{found}");
        assert!(read.result.clone().unwrap().unwrap().contains("    3\tAn apple a day keeps the doctor away.\n"));
        assert_eq!(session.usage, Usage { input: Some(220), output: Some(7), context: Some(227) }, "{kind:?}");
        assert_eq!(app.agent().reach, Reach::Reachable);

        // what the endpoint was asked: where, with which key, and with what
        let asked = stub.asked();
        assert_eq!(asked.len(), 3, "{kind:?}");
        for a in &asked {
            assert_eq!(a.method, "POST");
            match kind {
                Kind::OpenAi => assert_eq!((a.path.as_str(), a.header("authorization")), ("/v1/chat/completions", Some("Bearer sk-test"))),
                Kind::Anthropic => assert_eq!((a.path.as_str(), a.header("x-api-key")), ("/v1/messages", Some("sk-test"))),
            }
            assert_eq!(a.body["model"], "stub-model");
            assert_eq!(a.body["stream"], true);
            assert_eq!(a.body["tools"].as_array().map(Vec::len), Some(tools::TOOLS.len()), "{kind:?}: {}", a.body);
            // (nothing is said about reasoning while the setting says nothing)
            for key in ["reasoning_effort", "reasoning", "thinking", "output_config"] {
                assert!(a.body.get(key).is_none(), "{kind:?}: {key} in {}", a.body);
            }
        }
        // the first request holds the instructions and the question; the last one what the tools gave
        let (first, last) = (asked[0].body.to_string(), asked[2].body.to_string());
        assert!(first.contains("You are the assistant built into Notes Vault") && first.contains("Where are the apples?"), "{first}");
        assert!(last.contains("An apple a day keeps the doctor away.") && last.contains("Let me look."), "{last}");
    }
}

/// The reasoning effort of the settings goes into the request in the form of its kind.
#[test]
fn the_reasoning_effort_is_sent_as_the_endpoint_takes_it() {
    for kind in [Kind::OpenAi, Kind::Anthropic] {
        for (effort, word) in [(Effort::Low, "low"), (Effort::Medium, "medium"), (Effort::High, "high")] {
            let stub = Stub::start(vec![answer(kind, "Done.")]);
            let mut app = App::new(&format!("effort-{kind:?}-{word}"));
            app.talk_to(&stub, kind, effort);
            app.ask("Think about it.");
            assert_eq!(app.agent().session.state, State::Idle, "{kind:?} {word}");
            let body = &stub.asked()[0].body;
            match kind {
                Kind::OpenAi => assert_eq!(body["reasoning_effort"], word, "{body}"),
                Kind::Anthropic => assert_eq!(body["output_config"]["effort"], word, "{body}"),
            }
        }
    }
}

/// An answer is shown as it is streamed, not when it is whole; and a turn that is stopped
/// ends at once, closes its connection, and leaves what was seen of it in the conversation.
#[test]
fn an_answer_arrives_as_it_is_streamed_and_a_stop_ends_it_at_once() {
    for kind in [Kind::OpenAi, Kind::Anthropic] {
        let (head, tail) = match kind {
            Kind::OpenAi => (openai::open() + &openai::text("Hel"), openai::text("lo.") + &openai::close("stop", 10, 2)),
            Kind::Anthropic => {
                let whole = anthropic::text(0, &["Hel", "lo."]);
                let at = whole.find("event: content_block_delta").unwrap() + whole[whole.find("event: content_block_delta").unwrap()..].find("\n\n").unwrap() + 2;
                (anthropic::open(10) + &whole[..at], whole[at..].to_string() + &anthropic::close("end_turn", 2))
            }
        };
        // first: held, and let go on
        let stub = Stub::start(vec![Reply::Stream(vec![Part::Send(head.clone()), Part::Hold, Part::Send(tail)]), Reply::Stream(vec![Part::Send(head), Part::Hold]), answer(kind, "Again.")]);
        let mut app = App::new(&format!("stream-{kind:?}"));
        app.talk_to(&stub, kind, Effort::Default);
        assert!(app.agent_mut().send("Say hello.", || {}));
        app.until(Instant::now(), |a| a.session.items.last() == Some(&Item::Text("Hel".into())));
        assert!(app.agent().running() && app.agent().session.state == State::Running);
        assert!(!app.agent_mut().send("And more.", || {}), "a turn runs: nothing else is sent");
        stub.release();
        app.until(Instant::now(), |a| !a.running());
        assert_eq!((app.agent().session.items.last(), &app.agent().session.state), (Some(&Item::Text("Hello.".into())), &State::Idle));

        // then: held, and stopped
        assert!(app.agent_mut().send("Once more.", || {}));
        app.until(Instant::now(), |a| a.session.items.last() == Some(&Item::Text("Hel".into())));
        app.agent_mut().stop();
        assert_eq!((app.agent().running(), &app.agent().session.state), (false, &State::Stopped));
        assert!(stub.closed(PATIENCE), "{kind:?}: the connection of the stopped turn stayed open");
        app.frame(Instant::now());
        assert_eq!(app.agent().session.items.last(), Some(&Item::Text("Hel".into())), "nothing arrives after the stop");

        // the next turn is asked with what was seen of the stopped one
        app.ask("Go on.");
        assert_eq!(app.agent().session.state, State::Idle);
        let sent = stub.asked()[2].body["messages"].to_string();
        assert!(sent.contains("Once more.") && sent.contains("\"Hel\"") && sent.contains("Go on."), "{sent}");
    }
}

/// The models of an endpoint are asked for now, in the form of its kind, with what the
/// caller holds of endpoint and key; a context size is told where the endpoint tells one.
#[test]
fn the_models_of_an_endpoint_are_listed() {
    let stub = Stub::start(vec![
        Reply::Json(200, openai::models(&[("small", Some(8192)), ("large", None)])),
        Reply::Json(200, anthropic::models(&[("claude-a", "Claude A"), ("claude-b", "claude-b")])),
        Reply::Json(401, json!({"error": {"message": "that key is not known here", "type": "invalid_request_error"}})),
    ]);
    let mut app = App::new("models");
    assert_eq!(app.agent().models, Models::None);
    let endpoint = |kind, base_url: String| Endpoint { kind, base_url, ..Endpoint::default() };

    app.agent_mut().list_models(endpoint(Kind::OpenAi, format!("{}/v1", stub.url)), "sk-typed".into(), || {});
    assert_eq!(app.agent().models, Models::Asking);
    app.until(Instant::now(), |a| a.models != Models::Asking);
    let model = |id: &str, name: Option<&str>, context| ModelInfo { id: id.into(), name: name.map(str::to_string), context };
    assert_eq!(app.agent().models, Models::Listed(vec![model("small", None, Some(8192)), model("large", None, None)]));

    app.agent_mut().list_models(endpoint(Kind::Anthropic, stub.url.clone()), "sk-typed".into(), || {});
    app.until(Instant::now(), |a| a.models != Models::Asking);
    assert_eq!(app.agent().models, Models::Listed(vec![model("claude-a", Some("Claude A"), None), model("claude-b", None, None)]));

    // a key the endpoint refuses: told, in the list's place
    app.agent_mut().list_models(endpoint(Kind::OpenAi, format!("{}/v1", stub.url)), "sk-wrong".into(), || {});
    app.until(Instant::now(), |a| a.models != Models::Asking);
    let Models::Failed(why) = &app.agent().models else { panic!("{:?}", app.agent().models) };
    assert!(why.contains("that key is not known here"), "{why}");
    app.agent_mut().close_models();
    assert_eq!(app.agent().models, Models::None);

    let asked = stub.asked();
    assert_eq!(asked.iter().map(|a| (a.method.as_str(), a.path.as_str())).collect::<Vec<_>>(), [("GET", "/v1/models"), ("GET", "/v1/models"), ("GET", "/v1/models")]);
    assert_eq!((asked[0].header("authorization"), asked[1].header("x-api-key"), asked[2].header("authorization")), (Some("Bearer sk-typed"), Some("sk-typed"), Some("Bearer sk-wrong")));
    // (the agent itself has no endpoint all the while: it was never asked whether it is there)
    assert!(!app.agent().configured() && app.agent().reach == Reach::Unknown);
}

/// An endpoint that gives no answer makes the agent say so and take no message, without
/// anything waiting for it; it is looked for again by itself, and is usable once it answers.
#[test]
fn an_endpoint_out_of_reach_makes_the_agent_read_only_until_it_answers() {
    for kind in [Kind::OpenAi, Kind::Anthropic] {
        let models = if kind == Kind::OpenAi { openai::models(&[("stub-model", None)]) } else { anthropic::models(&[("stub-model", "Stub")]) };
        let stub = Stub::start(vec![Reply::Hangup, Reply::Hangup, Reply::Json(200, models), answer(kind, "Here again.")]);
        let mut app = App::new(&format!("reach-{kind:?}"));
        app.talk_to(&stub, kind, Effort::Default);
        assert!(app.agent().available() && app.agent().notice().is_none());

        // the turn finds nobody there
        let start = Instant::now();
        assert!(app.agent_mut().send("Anyone there?", || {}));
        app.until(start, |a| !a.running());
        let agent = app.agent_mut();
        assert!(matches!(agent.session.state, State::Failed(_)) && matches!(agent.reach, Reach::Unreachable(_)), "{:?} {:?}", agent.session.state, agent.reach);
        assert!(!agent.available() && agent.notice().is_some_and(|n| n.starts_with("The agent is not available")));
        assert!(!agent.send("Hello?", || {}), "out of reach: no message is taken");
        assert_eq!(agent.session.items, [Item::User("Anyone there?".into())], "and what was there stays to be read");

        // it is looked for again when that is due, not before: the frontend is told when
        let fx = app.frame(start);
        assert!(fx.iter().any(|e| matches!(e, Effect::WakeAfter(d) if *d == RETRY)), "{fx:?}");
        assert_eq!(stub.asked().len(), 1);
        app.frame(start + RETRY);
        app.until(start + RETRY, |a| a.probe.is_none());
        assert!(matches!(app.agent().reach, Reach::Unreachable(_)) && stub.asked().len() == 2);
        assert_eq!(stub.asked()[1].method, "GET", "it is asked for its models: nothing of the vault is sent");

        // and once it answers, the agent is usable again
        app.frame(start + RETRY * 2);
        app.until(start + RETRY * 2, |a| a.probe.is_none());
        assert_eq!((app.agent().reach.clone(), app.agent().available(), app.agent().notice()), (Reach::Reachable, true, None));
        let fx = app.frame(start + RETRY * 2);
        assert!(!fx.iter().any(|e| matches!(e, Effect::WakeAfter(d) if *d == RETRY)));
        app.ask("And now?");
        assert_eq!((app.agent().session.items.last(), &app.agent().session.state), (Some(&Item::Text("Here again.".into())), &State::Idle));
    }
}

/// An endpoint that answers with an error is there: the error is told in the session, and
/// the agent stays usable. So is one that is asked whether it is there and refuses the key.
#[test]
fn an_error_the_endpoint_answers_with_is_told_and_leaves_the_agent_usable() {
    for kind in [Kind::OpenAi, Kind::Anthropic] {
        let refused = || Reply::Json(401, json!({"type": "error", "error": {"type": "authentication_error", "message": "that key is not known here"}}));
        let stub = Stub::start(vec![refused(), refused(), answer(kind, "Fine.")]);
        let mut app = App::new(&format!("refused-{kind:?}"));
        app.talk_to(&stub, kind, Effort::Default);
        app.ask("Hello?");
        let State::Failed(why) = &app.agent().session.state else { panic!("{:?}", app.agent().session.state) };
        assert!(why.contains("that key is not known here"), "{why}");
        assert!(app.agent().available() && app.agent().reach != Reach::Reachable);

        app.agent_mut().check(|| {});
        assert_eq!(app.agent().reach, Reach::Checking);
        app.until(Instant::now(), |a| a.probe.is_none());
        assert_eq!(app.agent().reach, Reach::Reachable);

        app.ask("Again?");
        assert_eq!((app.agent().session.items.last(), &app.agent().session.state), (Some(&Item::Text("Fine.".into())), &State::Idle));
    }
}

/// Another vault is opened: the session of the last one is gone, and its turn is ended.
#[test]
fn another_vault_starts_with_an_empty_session() {
    let stub = Stub::start(vec![Reply::Stream(vec![Part::Send(openai::open() + &openai::text("Hel")), Part::Hold])]);
    let mut app = App::new("vaults");
    app.talk_to(&stub, Kind::OpenAi, Effort::Default);
    assert!(app.agent_mut().send("Say hello.", || {}));
    app.until(Instant::now(), |a| a.session.items.len() == 2);
    let other = app.root.join("W");
    std::fs::create_dir_all(&other).unwrap();
    app.core.open_vault(other, &mut ());
    assert!(!app.agent().running() && app.agent().session.items.is_empty() && app.agent().session.state == State::Idle);
    assert!(stub.closed(PATIENCE));
    assert!(app.agent().configured(), "the endpoint is the app's, not the vault's");
}

/// The tools read the vault as the app holds it, within their bounds, and refuse what is
/// not the vault's to give.
#[test]
fn the_tools_read_the_vault() {
    let app = App::new("read");
    let run = |name: &str, args: Value| tools::run(&app.core, &(), name, args.as_object().unwrap());
    assert_eq!(run("glob", json!({"pattern": "**/*.md"})).unwrap(), "Fruit.md\nProjects/Plan.md\n");
    assert_eq!(run("glob", json!({"pattern": "projects/*"})).unwrap(), "Projects/Plan.md\nProjects/data.csv\n");
    assert_eq!(run("glob", json!({"pattern": "*.txt"})).unwrap(), "Nothing matches “*.txt”.\n");
    assert!(!run("glob", json!({"pattern": "**"})).unwrap().contains(".obsidian"));

    assert_eq!(run("search", json!({"query": "APPLE"})).unwrap(), "Fruit.md:3: An apple a day keeps the doctor away.\nProjects/Plan.md:3: - [ ] buy apples\n");
    assert_eq!(run("search", json!({"query": "apple", "path": "Projects"})).unwrap(), "Projects/Plan.md:3: - [ ] buy apples\n");
    assert_eq!(run("search", json!({"query": "apple", "path": "*.md"})).unwrap(), "Fruit.md:3: An apple a day keeps the doctor away.\n");
    assert_eq!(run("search", json!({"query": "apple", "limit": 1})).unwrap(), "Fruit.md:3: An apple a day keeps the doctor away.\n[1 more lines: raise `limit`, or stay in a folder with `path`.]\n");
    assert_eq!(run("search", json!({"query": "plan"})).unwrap(), "Projects/Plan.md:1: # Plan\n");
    assert_eq!(run("search", json!({"query": "quince"})).unwrap(), "Nothing contains “quince”.\n");
    assert!(run("search", json!({"query": " "})).is_err() && run("search", json!({})).is_err());

    assert_eq!(run("read", json!({"path": "Fruit.md"})).unwrap(), "    1\t# Fruit\n    2\t\n    3\tAn apple a day keeps the doctor away.\n    4\tPears are fine too.\n");
    assert_eq!(run("read", json!({"path": "Fruit.md", "offset": 3, "limit": 1})).unwrap(), "    3\tAn apple a day keeps the doctor away.\n[Lines 3 to 3 of 4: read on with offset 4.]\n");
    assert_eq!(run("read", json!({"path": "Projects\\data.csv"})).unwrap(), "    1\ta,b\n    2\t1,2\n");
    for refused in [json!({"path": "Nope.md"}), json!({"path": ".obsidian/app.json"}), json!({"path": "../V/Fruit.md"}), json!({"path": "Fruit.md", "offset": 9}), json!({})] {
        assert!(run("read", refused.clone()).is_err(), "{refused}");
    }
    assert!(run("edit", json!({})).unwrap_err().contains("glob, search, read"));
}
