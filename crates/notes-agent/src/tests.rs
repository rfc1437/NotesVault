//! The agent run for real, without a network: the core (`notes_core::app::Core`) with an
//! `Agent` on it, on a vault in a folder of the test's own, talking to an endpoint on this
//! machine that answers what the test wrote (`crate::stub`), in both wire formats. Frames go
//! by as a frontend's would: `Core::tick`, which lets the agent take in what arrived.
use super::*;
use crate::stub::{Part, Reply, Stub, anthropic, openai};
use notes_core::test_hooks::DATA_DIR;
use serde_json::json;
use std::path::PathBuf;

mod guards;
#[cfg(feature = "live-tests")]
mod live;
mod web;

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
        let root = notes_core::test_hooks::temp_dir()
            .join(format!("nv-agent-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for (file, text) in [
            ("Fruit.md", FRUIT),
            ("Projects/Plan.md", "# Plan\n\n- [ ] buy apples\n"),
            ("Projects/data.csv", "a,b\n1,2\n"),
            (".obsidian/app.json", "{}"),
        ] {
            let path = root.join("V").join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        DATA_DIR.set(Some(root.join("data")));
        let mut core = Core::default();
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
        let base_url = if kind == Kind::OpenAi {
            format!("{}/v1", stub.url)
        } else {
            stub.url.clone()
        };
        self.agent_mut().configure(
            Endpoint {
                kind,
                base_url,
                model: "stub-model".into(),
                context_size: None,
                effort,
                compact_at: None,
            },
            "sk-test".into(),
        );
    }

    /// The user sends `text`: whether it was taken.
    fn send(&mut self, text: &str) -> bool {
        with_agent(&mut self.core, |agent, core| agent.send(text, core))
            .expect("the agent that was installed")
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
            assert!(
                Instant::now() < give_up,
                "it did not come to that: {:?}, {:?}, {:?}",
                self.agent().session.state,
                self.agent().session.items,
                self.agent().reach
            );
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// The user sends `text`, and frames go by until the turn is over.
    fn ask(&mut self, text: &str) {
        assert!(self.send(text), "the message was not taken");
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
            Reply::stream(
                openai::open()
                    + &openai::text("Let me ")
                    + &openai::text("look.")
                    + &openai::call(0, "call_1", "search", &search)
                    + &openai::close("tool_calls", 100, 10),
            ),
            Reply::stream(
                openai::open()
                    + &openai::call(0, "call_2", "read", &read)
                    + &openai::close("tool_calls", 150, 8),
            ),
            Reply::stream(
                openai::open()
                    + &openai::text("Apples are in ")
                    + &openai::text("[[Fruit]].")
                    + &openai::close("stop", 220, 7),
            ),
        ],
        Kind::Anthropic => vec![
            Reply::stream(
                anthropic::open(100)
                    + &anthropic::text(0, &["Let me ", "look."])
                    + &anthropic::call(1, "toolu_1", "search", &search)
                    + &anthropic::close("tool_use", 10),
            ),
            Reply::stream(
                anthropic::open(150)
                    + &anthropic::call(0, "toolu_2", "read", &read)
                    + &anthropic::close("tool_use", 8),
            ),
            Reply::stream(
                anthropic::open(220)
                    + &anthropic::text(0, &["Apples are in ", "[[Fruit]]."])
                    + &anthropic::close("end_turn", 7),
            ),
        ],
    }
}

/// A turn that answers `text` and calls nothing.
fn answer(kind: Kind, text: &str) -> Reply {
    match kind {
        Kind::OpenAi => {
            Reply::stream(openai::open() + &openai::text(text) + &openai::close("stop", 10, 2))
        }
        Kind::Anthropic => Reply::stream(
            anthropic::open(10) + &anthropic::text(0, &[text]) + &anthropic::close("end_turn", 2),
        ),
    }
}

/// A request in which the model calls the tool `name` with `args`, and nothing else.
fn calls(kind: Kind, name: &str, args: &Value) -> Reply {
    match kind {
        Kind::OpenAi => Reply::stream(
            openai::open()
                + &openai::call(0, "call_1", name, args)
                + &openai::close("tool_calls", 50, 5),
        ),
        Kind::Anthropic => Reply::stream(
            anthropic::open(50)
                + &anthropic::call(0, "toolu_1", name, args)
                + &anthropic::close("tool_use", 5),
        ),
    }
}

/// The tools of the session so far, each with what it gave.
fn results(agent: &Agent) -> Vec<Result<String, String>> {
    agent
        .session
        .items
        .iter()
        .filter_map(|i| {
            if let Item::Tool(t) = i {
                t.result.clone()
            } else {
                None
            }
        })
        .collect()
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
        let [
            Item::User(q),
            Item::Text(first),
            Item::Tool(search),
            Item::Tool(read),
            Item::Text(last),
        ] = session.items.as_slice()
        else {
            panic!("{kind:?}: {:?}", session.items)
        };
        assert_eq!(
            (q.as_str(), first.as_str(), last.as_str()),
            (
                "Where are the apples?",
                "Let me look.",
                "Apples are in [[Fruit]]."
            )
        );
        assert_eq!(
            (search.summary(), read.summary()),
            ("search apple".to_string(), "read Fruit.md".to_string())
        );
        let found = search.result.clone().unwrap().unwrap();
        assert!(
            found.contains("Fruit.md:3: An apple a day keeps the doctor away.")
                && found.contains("Projects/Plan.md:3: - [ ] buy apples"),
            "{found}"
        );
        assert!(
            read.result
                .clone()
                .unwrap()
                .unwrap()
                .contains("    3\tAn apple a day keeps the doctor away.\n")
        );
        assert_eq!(
            session.usage,
            Usage {
                input: Some(220),
                output: Some(7),
                context: Some(227)
            },
            "{kind:?}"
        );
        assert_eq!(app.agent().reach, Reach::Reachable);

        // what the endpoint was asked: where, with which key, and with what
        let asked = stub.asked();
        assert_eq!(asked.len(), 3, "{kind:?}");
        for a in &asked {
            assert_eq!(a.method, "POST");
            match kind {
                Kind::OpenAi => assert_eq!(
                    (a.path.as_str(), a.header("authorization")),
                    ("/v1/chat/completions", Some("Bearer sk-test"))
                ),
                Kind::Anthropic => assert_eq!(
                    (a.path.as_str(), a.header("x-api-key")),
                    ("/v1/messages", Some("sk-test"))
                ),
            }
            assert_eq!(a.body["model"], "stub-model");
            assert_eq!(a.body["stream"], true);
            // (the tools of git are offered in a repository only, which this vault is in none,
            // and those of the web where the app has a browser, which this one has not)
            assert_eq!(
                a.body["tools"].as_array().map(Vec::len),
                Some(
                    tools::TOOLS
                        .iter()
                        .filter(|tool| !tools::is_git(tool.name) && !tools::is_web(tool.name))
                        .count()
                ),
                "{kind:?}: {}",
                a.body
            );
            // (nothing is said about reasoning while the setting says nothing)
            for key in ["reasoning_effort", "reasoning", "thinking", "output_config"] {
                assert!(a.body.get(key).is_none(), "{kind:?}: {key} in {}", a.body);
            }
        }
        // the first request holds the instructions and the question; the last one what the tools gave
        let (first, last) = (asked[0].body.to_string(), asked[2].body.to_string());
        assert!(
            first.contains("You are the assistant built into Notes Vault")
                && first.contains("Where are the apples?"),
            "{first}"
        );
        assert!(
            last.contains("An apple a day keeps the doctor away.") && last.contains("Let me look."),
            "{last}"
        );
    }
}

/// The reasoning effort of the settings goes into the request in the form of its kind.
#[test]
fn the_reasoning_effort_is_sent_as_the_endpoint_takes_it() {
    for kind in [Kind::OpenAi, Kind::Anthropic] {
        for (effort, word) in [
            (Effort::Low, "low"),
            (Effort::Medium, "medium"),
            (Effort::High, "high"),
        ] {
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
            Kind::OpenAi => (
                openai::open() + &openai::text("Hel"),
                openai::text("lo.") + &openai::close("stop", 10, 2),
            ),
            Kind::Anthropic => {
                let whole = anthropic::text(0, &["Hel", "lo."]);
                let at = whole.find("event: content_block_delta").unwrap()
                    + whole[whole.find("event: content_block_delta").unwrap()..]
                        .find("\n\n")
                        .unwrap()
                    + 2;
                (
                    anthropic::open(10) + &whole[..at],
                    whole[at..].to_string() + &anthropic::close("end_turn", 2),
                )
            }
        };
        // first: held, and let go on
        let stub = Stub::start(vec![
            Reply::Stream(vec![Part::Send(head.clone()), Part::Hold, Part::Send(tail)]),
            Reply::Stream(vec![Part::Send(head), Part::Hold]),
            answer(kind, "Again."),
        ]);
        let mut app = App::new(&format!("stream-{kind:?}"));
        app.talk_to(&stub, kind, Effort::Default);
        assert!(app.send("Say hello."));
        app.until(Instant::now(), |a| {
            a.session.items.last() == Some(&Item::Text("Hel".into()))
        });
        assert!(app.agent().running() && app.agent().session.state == State::Running);
        stub.release();
        app.until(Instant::now(), |a| !a.running());
        assert_eq!(
            (app.agent().session.items.last(), &app.agent().session.state),
            (Some(&Item::Text("Hello.".into())), &State::Idle)
        );

        // then: held, and stopped
        assert!(app.send("Once more."));
        app.until(Instant::now(), |a| {
            a.session.items.last() == Some(&Item::Text("Hel".into()))
        });
        app.agent_mut().stop();
        assert_eq!(
            (app.agent().running(), &app.agent().session.state),
            (false, &State::Stopped)
        );
        assert!(
            stub.closed(PATIENCE),
            "{kind:?}: the connection of the stopped turn stayed open"
        );
        app.frame(Instant::now());
        assert_eq!(
            app.agent().session.items.last(),
            Some(&Item::Text("Hel".into())),
            "nothing arrives after the stop"
        );

        // the next turn is asked with what was seen of the stopped one
        app.ask("Go on.");
        assert_eq!(app.agent().session.state, State::Idle);
        let sent = stub.asked()[2].body["messages"].to_string();
        assert!(
            sent.contains("Once more.") && sent.contains("\"Hel\"") && sent.contains("Go on."),
            "{sent}"
        );
    }
}

/// The models of an endpoint are asked for now, in the form of its kind, with what the
/// caller holds of endpoint and key; a context size is told where the endpoint tells one.
#[test]
fn the_models_of_an_endpoint_are_listed() {
    let stub = Stub::start(vec![
        Reply::Json(
            200,
            openai::models(&[("small", Some(8192)), ("large", None)]),
        ),
        Reply::Json(
            200,
            anthropic::models(&[("claude-a", "Claude A"), ("claude-b", "claude-b")]),
        ),
        Reply::Json(
            401,
            json!({"error": {"message": "that key is not known here", "type": "invalid_request_error"}}),
        ),
    ]);
    let mut app = App::new("models");
    assert_eq!(app.agent().models, Models::None);
    let endpoint = |kind, base_url: String| Endpoint {
        kind,
        base_url,
        ..Endpoint::default()
    };

    app.agent_mut().list_models(
        endpoint(Kind::OpenAi, format!("{}/v1", stub.url)),
        Some("sk-typed".into()),
        || {},
    );
    assert_eq!(app.agent().models, Models::Asking);
    app.until(Instant::now(), |a| a.models != Models::Asking);
    let model = |id: &str, name: Option<&str>, context| ModelInfo {
        id: id.into(),
        name: name.map(str::to_string),
        context,
    };
    assert_eq!(
        app.agent().models,
        Models::Listed(vec![
            model("small", None, Some(8192)),
            model("large", None, None)
        ])
    );

    app.agent_mut().list_models(
        endpoint(Kind::Anthropic, stub.url.clone()),
        Some("sk-typed".into()),
        || {},
    );
    app.until(Instant::now(), |a| a.models != Models::Asking);
    assert_eq!(
        app.agent().models,
        Models::Listed(vec![
            model("claude-a", Some("Claude A"), None),
            model("claude-b", None, None)
        ])
    );

    // a key the endpoint refuses: told, in the list's place
    app.agent_mut().list_models(
        endpoint(Kind::OpenAi, format!("{}/v1", stub.url)),
        Some("sk-wrong".into()),
        || {},
    );
    app.until(Instant::now(), |a| a.models != Models::Asking);
    let Models::Failed(why) = &app.agent().models else {
        panic!("{:?}", app.agent().models)
    };
    assert!(why.contains("that key is not known here"), "{why}");
    app.agent_mut().close_models();
    assert_eq!(app.agent().models, Models::None);

    let asked = stub.asked();
    assert_eq!(
        asked
            .iter()
            .map(|a| (a.method.as_str(), a.path.as_str()))
            .collect::<Vec<_>>(),
        [
            ("GET", "/v1/models"),
            ("GET", "/v1/models"),
            ("GET", "/v1/models")
        ]
    );
    assert_eq!(
        (
            asked[0].header("authorization"),
            asked[1].header("x-api-key"),
            asked[2].header("authorization")
        ),
        (
            Some("Bearer sk-typed"),
            Some("sk-typed"),
            Some("Bearer sk-wrong")
        )
    );
    // (the agent itself has no endpoint all the while: it was never asked whether it is there)
    assert!(!app.agent().configured() && app.agent().reach == Reach::Unknown);
}

/// An endpoint that gives no answer makes the agent say so and take no message, without
/// anything waiting for it; it is looked for again by itself, and is usable once it answers.
#[test]
fn an_endpoint_out_of_reach_makes_the_agent_read_only_until_it_answers() {
    for kind in [Kind::OpenAi, Kind::Anthropic] {
        let models = if kind == Kind::OpenAi {
            openai::models(&[("stub-model", None)])
        } else {
            anthropic::models(&[("stub-model", "Stub")])
        };
        let stub = Stub::start(vec![
            Reply::Hangup,
            Reply::Hangup,
            Reply::Json(200, models),
            answer(kind, "Here again."),
        ]);
        let mut app = App::new(&format!("reach-{kind:?}"));
        app.talk_to(&stub, kind, Effort::Default);
        assert!(app.agent().available() && app.agent().notice().is_none());

        // the turn finds nobody there
        let start = Instant::now();
        assert!(app.send("Anyone there?"));
        app.until(start, |a| !a.running());
        let agent = app.agent_mut();
        assert!(
            matches!(agent.session.state, State::Failed(_))
                && matches!(agent.reach, Reach::Unreachable(_)),
            "{:?} {:?}",
            agent.session.state,
            agent.reach
        );
        assert!(
            !agent.available()
                && agent
                    .notice()
                    .is_some_and(|n| n.starts_with("The agent is not available"))
        );
        assert_eq!(
            agent.session.items,
            [Item::User("Anyone there?".into())],
            "and what was there stays to be read"
        );
        assert!(!app.send("Hello?"), "out of reach: no message is taken");

        // it is looked for again when that is due, not before: the frontend is told when
        let fx = app.frame(start);
        assert!(
            fx.iter()
                .any(|e| matches!(e, Effect::WakeAfter(d) if *d == RETRY)),
            "{fx:?}"
        );
        assert_eq!(stub.asked().len(), 1);
        app.frame(start + RETRY);
        app.until(start + RETRY, |a| a.probe.is_none());
        assert!(matches!(app.agent().reach, Reach::Unreachable(_)) && stub.asked().len() == 2);
        assert_eq!(
            stub.asked()[1].method,
            "GET",
            "it is asked for its models: nothing of the vault is sent"
        );

        // and once it answers, the agent is usable again
        app.frame(start + RETRY * 2);
        app.until(start + RETRY * 2, |a| a.probe.is_none());
        assert_eq!(
            (
                app.agent().reach.clone(),
                app.agent().available(),
                app.agent().notice()
            ),
            (Reach::Reachable, true, None)
        );
        let fx = app.frame(start + RETRY * 2);
        assert!(
            !fx.iter()
                .any(|e| matches!(e, Effect::WakeAfter(d) if *d == RETRY))
        );
        app.ask("And now?");
        assert_eq!(
            (app.agent().session.items.last(), &app.agent().session.state),
            (Some(&Item::Text("Here again.".into())), &State::Idle)
        );
    }
}

/// An endpoint that answers with an error is there: the error is told in the session, and
/// the agent stays usable. So is one that is asked whether it is there and refuses the key.
#[test]
fn an_error_the_endpoint_answers_with_is_told_and_leaves_the_agent_usable() {
    for kind in [Kind::OpenAi, Kind::Anthropic] {
        let refused = || {
            Reply::Json(
                401,
                json!({"type": "error", "error": {"type": "authentication_error", "message": "that key is not known here"}}),
            )
        };
        let stub = Stub::start(vec![refused(), refused(), answer(kind, "Fine.")]);
        let mut app = App::new(&format!("refused-{kind:?}"));
        app.talk_to(&stub, kind, Effort::Default);
        app.ask("Hello?");
        let State::Failed(why) = &app.agent().session.state else {
            panic!("{:?}", app.agent().session.state)
        };
        assert!(why.contains("that key is not known here"), "{why}");
        assert!(app.agent().available() && app.agent().reach != Reach::Reachable);

        app.agent_mut().check(|| {});
        assert_eq!(app.agent().reach, Reach::Checking);
        app.until(Instant::now(), |a| a.probe.is_none());
        assert_eq!(app.agent().reach, Reach::Reachable);

        app.ask("Again?");
        assert_eq!(
            (app.agent().session.items.last(), &app.agent().session.state),
            (Some(&Item::Text("Fine.".into())), &State::Idle)
        );
    }
}

/// Another vault is opened: the session of the last one is gone, and its turn is ended.
#[test]
fn another_vault_starts_with_an_empty_session() {
    let stub = Stub::start(vec![Reply::Stream(vec![
        Part::Send(openai::open() + &openai::text("Hel")),
        Part::Hold,
    ])]);
    let mut app = App::new("vaults");
    app.talk_to(&stub, Kind::OpenAi, Effort::Default);
    assert!(app.send("Say hello."));
    app.until(Instant::now(), |a| a.session.items.len() == 2);
    let other = app.root.join("W");
    std::fs::create_dir_all(&other).unwrap();
    app.core.open_vault(other, &mut ());
    assert!(
        !app.agent().running()
            && app.agent().session.items.is_empty()
            && app.agent().session.state == State::Idle
    );
    assert!(stub.closed(PATIENCE));
    assert!(
        app.agent().configured(),
        "the endpoint is the app's, not the vault's"
    );
}

/// The tools read the vault as the app holds it, within their bounds, and refuse what is
/// not the vault's to give.
#[test]
fn the_tools_read_the_vault() {
    let app = App::new("read");
    let run = |name: &str, args: Value| tools::run(&app.core, &(), name, args.as_object().unwrap());
    assert_eq!(
        run("glob", json!({"pattern": "**/*.md"})).unwrap(),
        "Fruit.md\nProjects/Plan.md\n"
    );
    assert_eq!(
        run("glob", json!({"pattern": "projects/*"})).unwrap(),
        "Projects/Plan.md\nProjects/data.csv\n"
    );
    assert_eq!(
        run("glob", json!({"pattern": "*.txt"})).unwrap(),
        "Nothing matches “*.txt”.\n"
    );
    assert!(
        !run("glob", json!({"pattern": "**"}))
            .unwrap()
            .contains(".obsidian")
    );

    assert_eq!(
        run("search", json!({"query": "APPLE"})).unwrap(),
        "Fruit.md:3: An apple a day keeps the doctor away.\nProjects/Plan.md:3: - [ ] buy apples\n"
    );
    assert_eq!(
        run("search", json!({"query": "apple", "path": "Projects"})).unwrap(),
        "Projects/Plan.md:3: - [ ] buy apples\n"
    );
    assert_eq!(
        run("search", json!({"query": "apple", "path": "*.md"})).unwrap(),
        "Fruit.md:3: An apple a day keeps the doctor away.\n"
    );
    assert_eq!(
        run("search", json!({"query": "apple", "limit": 1})).unwrap(),
        "Fruit.md:3: An apple a day keeps the doctor away.\n[1 more lines: raise `limit`, or stay in a folder with `path`.]\n"
    );
    assert_eq!(
        run("search", json!({"query": "plan"})).unwrap(),
        "Projects/Plan.md:1: # Plan\n"
    );
    assert_eq!(
        run("search", json!({"query": "quince"})).unwrap(),
        "Nothing contains “quince”.\n"
    );
    assert!(run("search", json!({"query": " "})).is_err() && run("search", json!({})).is_err());

    assert_eq!(
        run("read", json!({"path": "Fruit.md"})).unwrap(),
        "    1\t# Fruit\n    2\t\n    3\tAn apple a day keeps the doctor away.\n    4\tPears are fine too.\n"
    );
    assert_eq!(
        run("read", json!({"path": "Fruit.md", "offset": 3, "limit": 1})).unwrap(),
        "    3\tAn apple a day keeps the doctor away.\n[Lines 3 to 3 of 4: read on with offset 4.]\n"
    );
    assert_eq!(
        run("read", json!({"path": "Projects\\data.csv"})).unwrap(),
        "    1\ta,b\n    2\t1,2\n"
    );
    for refused in [
        json!({"path": "Nope.md"}),
        json!({"path": ".obsidian/app.json"}),
        json!({"path": "../V/Fruit.md"}),
        json!({"path": "Fruit.md", "offset": 9}),
        json!({}),
    ] {
        assert!(run("read", refused.clone()).is_err(), "{refused}");
    }
    assert!(
        run("nope", json!({}))
            .unwrap_err()
            .contains("glob, search, read, edit, run_python")
    );
    // a skill is read like a file, under its own kind of path
    assert!(
        run("read", json!({"path": "skill:canvas", "limit": 1}))
            .unwrap()
            .starts_with("    1\t# Canvases\n[Lines 1 to 1 of ")
    );
    assert!(run("read", json!({"path": "skill:nope"})).is_err());
}

/// A workbook is read as Markdown made from it, and is no file text is written to: not by
/// `edit`, not by a script.
#[test]
fn a_workbook_is_read_and_never_written() {
    let mut app = App::new("workbook");
    let at = app.root.join("V/Projects/Stock.xlsx");
    let book = notes_core::content::sheets::fixture::xlsx(&[
        ("Stock", &[&["Fruit", "Count"], &["Apple", "3"]]),
        ("Empty", &[]),
    ]);
    std::fs::write(&at, &book).unwrap();
    std::fs::write(app.root.join("V/bad.xlsx"), "no workbook").unwrap();
    std::fs::write(
        app.root.join("V/Letter.docx"),
        notes_core::content::docx::fixture::sample(),
    )
    .unwrap();
    std::fs::write(
        app.root.join("V/Talk.pptx"),
        notes_core::content::pptx::fixture::sample(),
    )
    .unwrap();
    app.core.open_vault(app.root.join("V"), &mut ());
    *app.core.vault.watch_mut() = None;
    let run = |name: &str, args: Value| tools::run(&app.core, &(), name, args.as_object().unwrap());
    assert_eq!(
        run("read", json!({"path": "Projects/Stock.xlsx"})).unwrap(),
        "    1\t## Stock\n    2\t\n    3\t| Fruit | Count |\n    4\t| --- | --- |\n    5\t| Apple | 3 |\n    6\t\n    7\t## Empty\n    8\t\n    9\t(empty)\n"
    );
    assert!(
        run("read", json!({"path": "bad.xlsx"}))
            .unwrap_err()
            .contains("could not be read")
    );
    assert!(
        run("read", json!({"path": "Letter.docx"}))
            .unwrap()
            .starts_with("    1\t# Report\n    2\t\n    3\tFruit is **good**.\n")
    );
    assert!(
        tools::plan_edit(
            &app.core,
            &(),
            json!({"path": "Letter.docx", "old": "good", "new": "bad"})
                .as_object()
                .unwrap()
        )
        .unwrap_err()
        .contains("no text file")
    );
    assert!(
        run("read", json!({"path": "Talk.pptx"}))
            .unwrap()
            .starts_with(
                "    1\t## 1. Fruit report\n    2\t\n    3\tAutumn\n    4\t\n    5\t---\n"
            )
    );
    assert!(
        tools::plan_edit(
            &app.core,
            &(),
            json!({"path": "Talk.pptx", "old": "Stock", "new": "x"})
                .as_object()
                .unwrap()
        )
        .unwrap_err()
        .contains("no text file")
    );
    for args in [
        json!({"path": "Projects/Stock.xlsx", "old": "Apple", "new": "Pear"}),
        json!({"path": "New.xlsx", "old": "", "new": "| a |"}),
    ] {
        assert!(
            tools::plan_edit(&app.core, &(), args.as_object().unwrap())
                .unwrap_err()
                .contains("no text file"),
            "{args}"
        );
    }
    // a script reads the same, and cannot write it either
    let mut out = vec![];
    for rel in ["Projects/Stock.xlsx", "Other.ods"] {
        let why = notes_script::write_file(
            &mut app.core,
            std::path::Path::new(rel),
            "| a |",
            None,
            &mut (),
            &mut out,
        )
        .unwrap_err();
        assert!(why.contains("no text file"), "{why}");
    }
    assert_eq!(std::fs::read(&at).unwrap(), book);
    assert!(!app.root.join("V/Other.ods").exists());
}

/// An edit is asked for before it is made, with the change shown, and made as the user
/// answers: not at all (which the model is told, and goes on from), this once, for the
/// session, or always in this vault. An edit that cannot be made is refused without asking.
#[test]
fn an_edit_is_asked_for_and_made_as_the_user_answers() {
    for kind in [Kind::OpenAi, Kind::Anthropic] {
        let edit = |old: &str, new: &str| json!({"path": "Fruit.md", "old": old, "new": new});
        let steps = [
            edit("Pears are fine too.", "Pears are better."), // rejected
            edit("Pears are fine too.", "Pears are better."), // allowed once
            edit("Pears are better.", "Pears are best."), // asked again: allowed for the session
            edit("Pears are best.", "Pears."),            // not asked
            edit("Pears are fine too.", "Plums."), // not in the file any more: refused, not asked
            json!({"path": "Notes/New.md", "old": "", "new": "# New\n"}), // a new session: asked again, always allowed
            edit("Pears.", "Quinces."), // not asked, also in a new session
            edit("Quinces.", "Figs."),  // taken back: asked again
        ];
        let stub = Stub::start(
            steps
                .iter()
                .flat_map(|args| [calls(kind, "edit", args), answer(kind, "Done.")])
                .collect(),
        );
        let mut app = App::new(&format!("edit-{kind:?}"));
        app.talk_to(&stub, kind, Effort::Default);
        let disk = |app: &App, file: &str| {
            std::fs::read_to_string(app.root.join("V").join(file))
                .unwrap_or_default()
                .replace("\r\n", "\n")
        };
        // the turn runs until it is over, or asks
        let go = |app: &mut App, text: &str| {
            assert!(app.send(text));
            app.until(Instant::now(), |a| {
                !a.running() || a.session.asking.is_some()
            });
        };
        let decide = |app: &mut App, answer: Answer| {
            let mut fx = vec![];
            with_agent(&mut app.core, |agent, core| {
                agent.decide(core, answer, &mut (), &mut fx)
            });
            assert!(
                !fx.iter().any(|e| matches!(e, Effect::Error { .. })),
                "{fx:?}"
            );
            app.until(Instant::now(), |a| !a.running());
        };

        // asked, with the change shown and nothing changed yet; rejected: the model is told, and the turn goes on
        go(&mut app, "Make the pears better.");
        let asking = app
            .agent()
            .session
            .asking
            .clone()
            .expect("the edit is asked for");
        assert_eq!(
            (
                asking.kinds.as_slice(),
                asking.what.as_str(),
                asking.detail.as_str()
            ),
            (
                [Change::Edit].as_slice(),
                "Edit “Fruit.md”",
                "- Pears are fine too.\n+ Pears are better.\n"
            )
        );
        assert!(app.agent().running() && disk(&app, "Fruit.md") == FRUIT);
        decide(&mut app, Answer::Reject);
        assert!(
            results(app.agent())[0]
                .as_ref()
                .unwrap_err()
                .contains("did not allow")
        );
        assert_eq!(
            (
                app.agent().session.state.clone(),
                app.agent().session.items.last()
            ),
            (State::Idle, Some(&Item::Text("Done.".into())))
        );
        assert_eq!(disk(&app, "Fruit.md"), FRUIT);
        assert!(
            stub.asked()[1].body.to_string().contains("did not allow"),
            "the model hears of it"
        );

        // allowed once: made, saved at once, and the next one is asked again
        go(&mut app, "Do it.");
        decide(&mut app, Answer::Allow);
        assert_eq!(
            results(app.agent())[1],
            Ok("Edited “Fruit.md”.\n".to_string())
        );
        assert_eq!(disk(&app, "Fruit.md"), FRUIT.replace("fine too", "better"));
        go(&mut app, "Even better.");
        assert!(app.agent().session.asking.is_some());
        decide(&mut app, Answer::AllowSession);
        assert!(disk(&app, "Fruit.md").contains("Pears are best."));

        // allowed for the session: made without a question; one that cannot be made is refused
        go(&mut app, "Shorter.");
        assert!(!app.agent().running() && disk(&app, "Fruit.md").contains("\nPears.\n"));
        go(&mut app, "Plums.");
        assert!(
            !app.agent().running()
                && results(app.agent())[4]
                    .as_ref()
                    .unwrap_err()
                    .contains("`old` is not in “Fruit.md”")
        );

        // a new session: asked again; always allowed: also in the session after it
        app.agent_mut().new_session().unwrap();
        go(&mut app, "A new note.");
        let asking = app
            .agent()
            .session
            .asking
            .clone()
            .expect("a new session asks again");
        assert_eq!(
            (asking.what.as_str(), asking.detail.as_str()),
            ("Create “Notes/New.md”", "+ # New\n")
        );
        decide(&mut app, Answer::AllowAlways);
        assert_eq!(
            (
                disk(&app, "Notes/New.md").as_str(),
                results(app.agent())[0].clone()
            ),
            ("# New\n", Ok("Created “Notes/New.md”.\n".to_string()))
        );
        assert_eq!(app.agent().allowed.always(), [Change::Edit]);
        app.agent_mut().new_session().unwrap();
        go(&mut app, "Quinces.");
        assert!(!app.agent().running() && disk(&app, "Fruit.md").contains("Quinces."));

        // taken back in the settings: asked again
        with_agent(&mut app.core, |agent, core| {
            agent.set_always(core, Change::Edit, false)
        })
        .unwrap()
        .unwrap();
        go(&mut app, "Figs.");
        assert!(
            app.agent().session.asking.is_some() && disk(&app, "Fruit.md").contains("Quinces.")
        );
        app.agent_mut().stop();
        assert!(
            app.agent().session.asking.is_none() && results(app.agent())[1].is_err(),
            "a stop leaves nothing asked"
        );
    }
}

/// What `edit` would do is worked out before anything is asked or changed.
#[test]
fn an_edit_is_planned_before_it_is_made() {
    let app = App::new("plan");
    let plan = |args: Value| tools::plan_edit(&app.core, &(), args.as_object().unwrap());
    let made = plan(
        json!({"path": "Projects/Plan.md", "old": "- [ ] buy apples", "new": "- [x] buy apples"}),
    )
    .unwrap();
    assert_eq!(
        (made.text.as_str(), made.places, made.creates()),
        ("# Plan\n\n- [x] buy apples\n", 1, false)
    );
    // (line ends as the model happens to write them are the same text)
    assert!(plan(json!({"path": "Projects/Plan.md", "old": "# Plan\r\n\r\n- [ ]", "new": "# Plan\n- [ ]"})).is_ok());
    // more than one place: all of them, or none
    assert!(
        plan(json!({"path": "Fruit.md", "old": "a", "new": "o"}))
            .unwrap_err()
            .contains("times")
    );
    let all = plan(json!({"path": "Fruit.md", "old": "ar", "new": "AR", "all": true})).unwrap();
    assert_eq!(
        (
            all.places,
            all.text.matches("AR").count(),
            all.done().as_str()
        ),
        (2, 2, "Edited “Fruit.md” in 2 places.\n")
    );
    assert!(all.change().ends_with("(2 places)\n"));
    // a new file, and what is none
    let new = plan(json!({"path": "New.md", "old": "", "new": "Hello\n"})).unwrap();
    assert!(
        new.creates()
            && new.text == "Hello\n"
            && new.what() == "Create “New.md”"
            && new.kind() == Change::Edit
    );
    // (a script is a kind of its own: what is allowed for notes does not let code be written)
    assert_eq!(
        plan(json!({"path": "Scripts/tidy.py", "old": "", "new": "import vault\n"}))
            .unwrap()
            .kind(),
        Change::EditScript
    );
    for (refused, why) in [
        (
            json!({"path": "Fruit.md", "old": "", "new": "x"}),
            "is there already",
        ),
        (
            json!({"path": "Nope.md", "old": "x", "new": "y"}),
            "There is no",
        ),
        (
            json!({"path": "Projects", "old": "", "new": "y"}),
            "is a folder",
        ),
        (
            json!({"path": "Fruit.md", "old": "Pears", "new": "Pears"}),
            "the same",
        ),
        (
            json!({"path": "Fruit.md", "old": "Quince", "new": "x"}),
            "is not in",
        ),
        (
            json!({"path": ".obsidian/app.json", "old": "{}", "new": "x"}),
            "no path of the vault",
        ),
        (
            json!({"path": "Fruit.md", "old": "Pears"}),
            "“new” is missing",
        ),
        (
            json!({"path": "Fruit.md", "old": "Pears", "new": "x", "all": "yes"}),
            "true or false",
        ),
    ] {
        let said = plan(refused.clone()).unwrap_err();
        assert!(said.contains(why), "{refused}: {said}");
    }
}

/// A turn that goes on for too long is ended; the time it waits for the user is not counted.
#[test]
fn a_turn_that_takes_too_long_is_ended() {
    let held = || {
        Reply::Stream(vec![
            Part::Send(openai::open() + &openai::text("Hm")),
            Part::Hold,
        ])
    };
    let stub = Stub::start(vec![
        held(),
        calls(
            Kind::OpenAi,
            "edit",
            &json!({"path": "New.md", "old": "", "new": "x"}),
        ),
    ]);
    let mut app = App::new("long");
    app.talk_to(&stub, Kind::OpenAi, Effort::Default);
    let start = Instant::now();
    assert!(app.send("Think."));
    app.until(start, |a| a.session.items.len() == 2);
    app.frame(start + MAX_TURN - Duration::from_secs(1));
    assert!(app.agent().running());
    app.frame(start + MAX_TURN);
    assert_eq!(
        app.agent().session.state,
        State::Failed("Stopped: the turn took longer than 30 minutes.".into())
    );
    assert!(!app.agent().running() && stub.closed(PATIENCE));

    // while the user is asked, the clock stands
    assert!(app.send("Make a note."));
    app.until(start, |a| a.session.asking.is_some());
    app.frame(start + MAX_TURN * 3);
    assert!(app.agent().running() && app.agent().session.asking.is_some());
}

/// The model is told of all five tools and of the skills it can read.
#[test]
fn the_model_is_told_of_its_tools_and_skills() {
    let stub = Stub::start(vec![answer(Kind::OpenAi, "Hello.")]);
    let mut app = App::new("told");
    app.talk_to(&stub, Kind::OpenAi, Effort::Default);
    app.ask("Hello?");
    let body = &stub.asked()[0].body;
    let names: Vec<&str> = body["tools"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|t| t["function"]["name"].as_str())
        .collect();
    assert_eq!(names, ["glob", "search", "read", "edit", "run_python"]);
    let told = body["messages"][0]["content"].to_string();
    for skill in &skills::BUILTIN {
        assert!(told.contains(&format!("`skill:{}`", skill.name)), "{told}");
    }
}

/// The vault tells the model what it wants of it: its `AGENTS.md` is read into what every
/// turn starts with, as it is at that moment; and its skills are listed with the app's,
/// read like them, and stand in for one of the same name.
#[test]
fn the_vault_brings_its_own_instructions_and_skills() {
    let stub = Stub::start(vec![
        answer(Kind::OpenAi, "One."),
        answer(Kind::OpenAi, "Two."),
    ]);
    let mut app = App::new("own");
    app.talk_to(&stub, Kind::OpenAi, Effort::Default);
    let write = |app: &mut App, file: &str, text: &str| {
        let path = app.root.join("V").join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
        app.core.rescan(&mut ());
    };
    assert!(!app.agent().loaded(&app.core).agents_md);
    app.ask("Hello?");
    write(&mut app, "AGENTS.md", "Call me Captain.\n");
    write(
        &mut app,
        "Skills/weekly/SKILL.md",
        "---\nname: weekly-review\ndescription: \"How the weekly review is written.\"\n---\n# Weekly review\n\nList what was done.\n",
    );
    write(
        &mut app,
        "Skills/canvas/SKILL.md",
        "Our own way with canvases.\n",
    );
    app.ask("And now?");

    let told = |i: usize| stub.asked()[i].body["messages"][0]["content"].to_string();
    assert!(
        !told(0).contains("Captain") && told(1).contains("Call me Captain."),
        "{}",
        told(1)
    );
    assert!(
        told(1).contains("`skill:weekly-review`: How the weekly review is written.")
            && told(1).contains("`skill:vault-python`")
    );

    let loaded = app.agent().loaded(&app.core);
    assert!(loaded.agents_md);
    let names: Vec<(&str, bool)> = loaded
        .skills
        .iter()
        .map(|s| (s.name.as_str(), s.note.is_some()))
        .collect();
    assert_eq!(
        names,
        [
            ("canvas", true),
            ("weekly-review", true),
            ("vault-python", false),
            ("vault-markdown", false),
            ("bases", false)
        ]
    );
    let read = |path: &str| {
        tools::run(
            &app.core,
            &(),
            "read",
            json!({"path": path}).as_object().unwrap(),
        )
    };
    assert_eq!(
        read("skill:weekly-review").unwrap(),
        "    1\t# Weekly review\n    2\t\n    3\tList what was done.\n"
    );
    assert_eq!(
        read("skill:canvas").unwrap(),
        "    1\tOur own way with canvases.\n",
        "the vault's stands in for the app's"
    );
    assert!(
        read("skill:bases").unwrap().contains("# Bases")
            && read("skill:nope").unwrap_err().contains("weekly-review")
    );
}

/// What is typed is sent with what it mentions and what the user looks at, each under it
/// for the model; the session shows what was typed. A line that starts with `/` is a command.
#[test]
fn a_message_carries_its_mentions_and_context_and_a_slash_is_a_command() {
    use crate::message::{Slash, compose, mentions, slash, slash_names};
    let stub = Stub::start(vec![answer(Kind::OpenAi, "Yes.")]);
    let mut app = App::new("message");
    app.talk_to(&stub, Kind::OpenAi, Effort::Default);
    let core = &app.core;
    assert_eq!(
        mentions(
            core,
            "See @[[Fruit]] and @[[Plan|the plan]], @[[Fruit]] again, @[[Nowhere]] and mail@example.com"
        ),
        [
            PathBuf::from("Fruit.md"),
            PathBuf::from("Projects").join("Plan.md")
        ]
    );
    assert_eq!(compose(core, " Just this. ", None, None, ""), "Just this.");
    let sent = compose(
        core,
        "Sum up @[[Fruit]]",
        Some(std::path::Path::new("Projects/Plan.md")),
        Some(2),
        "- [ ] buy apples",
    );
    assert!(sent.starts_with("Sum up @[[Fruit]]\n\n[The user has the note `Projects/Plan.md` open.]\n[Their cursor is in line 3 of it: `- [ ] buy apples`]\n[They selected this in it:]\n````\n- [ ] buy apples\n````\n"), "{sent}");
    assert!(sent.ends_with("[The user attached `Fruit.md`:]\n````\n# Fruit\n\nAn apple a day keeps the doctor away.\nPears are fine too.\n````\n"), "{sent}");

    assert_eq!(slash(core, "What is /new?"), Slash::Message);
    assert_eq!(
        (
            slash(core, "/new"),
            slash(core, " /clear "),
            slash(core, "/save")
        ),
        (Slash::New, Slash::New, Slash::Save)
    );
    assert_eq!(
        (slash(core, "/model"), slash(core, "/model  gpt-x ")),
        (Slash::Model(String::new()), Slash::Model("gpt-x".into()))
    );
    let Slash::Send(skill) = slash(core, "/canvas a board of my projects") else {
        panic!("a skill is a command")
    };
    assert!(skill.starts_with("# Canvases") && skill.ends_with("\n\na board of my projects"));
    let Slash::Say(list) = slash(core, "/skills") else {
        panic!()
    };
    assert!(list.contains("- `/vault-python`: ") && list.lines().count() == 4);
    assert!(matches!(slash(core, "/nope"), Slash::Say(said) if said.contains("/nope")));
    assert_eq!(
        slash_names(core, "s")
            .into_iter()
            .map(|(name, _)| name)
            .collect::<Vec<_>>(),
        ["save", "skills"]
    );
    assert_eq!(slash_names(core, "va").len(), 2);

    // sent: the session shows what was typed, the model gets all of it
    assert!(
        with_agent(&mut app.core, |agent, core| agent.send_with(
            "Sum up @[[Fruit]]",
            Some(std::path::Path::new("Projects/Plan.md")),
            None,
            "",
            core
        ))
        .unwrap()
    );
    app.until(Instant::now(), |a| !a.running());
    assert_eq!(
        app.agent().session.items[0],
        Item::User("Sum up @[[Fruit]]".into())
    );
    let body = stub.asked()[0].body.to_string();
    assert!(
        body.contains("An apple a day keeps the doctor away.")
            && body.contains("has the note `Projects/Plan.md` open"),
        "{body}"
    );
    // what the app says in the session is not the model's, and is not saved with it
    app.agent_mut().say("- `/new`".into());
    assert_eq!(
        app.agent().session.items.last(),
        Some(&Item::Note("- `/new`".into()))
    );
    assert_eq!(
        app.agent().markdown().unwrap(),
        "## You\n\nSum up @[[Fruit]]\n\n## Agent\n\nYes.\n\n"
    );
}

/// A session is asked another model than the endpoint's, until the next one starts; and the
/// connection is tested by asking the model to call a tool, with what stands in the fields.
#[test]
fn a_session_asks_its_own_model_and_the_connection_is_tested() {
    use notes_core::agent::Host;
    let called = Reply::Json(
        200,
        json!({"id": "c", "object": "chat.completion", "created": 1, "model": "stub", "choices": [{"index": 0, "message": {"role": "assistant", "content": null, "tool_calls": [{"id": "call_1", "type": "function", "function": {"name": "ping", "arguments": "{\"word\":\"ok\"}"}}]}, "finish_reason": "tool_calls"}], "usage": {"prompt_tokens": 9, "completion_tokens": 3, "total_tokens": 12}}),
    );
    let stub = Stub::start(vec![
        answer(Kind::OpenAi, "One."),
        answer(Kind::OpenAi, "Two."),
        called,
        Reply::Json(200, openai::whole("Pong.")),
    ]);
    let mut app = App::new("model");
    app.talk_to(&stub, Kind::OpenAi, Effort::Default);
    app.agent_mut().set_model(" other-model ".into());
    assert_eq!(app.agent().model(), "other-model");
    app.ask("Hello?");
    app.agent_mut().new_session().unwrap();
    assert_eq!(app.agent().model(), "stub-model");
    app.ask("Hello?");
    assert_eq!(
        (
            stub.asked()[0].body["model"].as_str(),
            stub.asked()[1].body["model"].as_str()
        ),
        (Some("other-model"), Some("stub-model"))
    );

    // the test: a model that calls the tool, and one that only talks
    let endpoint = Endpoint {
        effort: Effort::High,
        ..app.agent().endpoint().clone()
    };
    assert_eq!(app.agent().tested, Tested::None);
    app.agent_mut()
        .test(endpoint.clone(), Some("sk-typed".into()), || {});
    assert_eq!(app.agent().tested, Tested::Asking);
    app.until(Instant::now(), |a| a.tested != Tested::Asking);
    assert!(
        matches!(&app.agent().tested, Tested::Works(found) if found.contains("calls tools")),
        "{:?}",
        app.agent().tested
    );
    let asked = &stub.asked()[2];
    assert_eq!(
        (
            asked.header("authorization"),
            asked.body["reasoning_effort"].as_str(),
            asked.body["tools"][0]["function"]["name"].as_str()
        ),
        (Some("Bearer sk-typed"), Some("high"), Some("ping"))
    );
    app.agent_mut().test(endpoint, None, || {});
    app.until(Instant::now(), |a| a.tested != Tested::Asking);
    assert!(
        matches!(&app.agent().tested, Tested::Failed(why) if why.contains("did not call the tool")),
        "{:?}",
        app.agent().tested
    );
    assert_eq!(
        stub.asked()[3].header("authorization"),
        Some("Bearer sk-test"),
        "no key typed: the agent's own"
    );
    app.agent_mut().close_test();
    assert_eq!(app.agent().tested, Tested::None);
}

/// The settings hold the endpoint; the agent takes it at the start, and what the settings
/// page saves is in the settings and with the agent at once.
#[test]
fn the_endpoint_is_kept_in_the_settings() {
    let mut app = App::new("settings");
    assert!(app.core.stored.agent.is_null() && !app.agent().configured());
    app.core.stored.agent = json!({"kind": "anthropic", "base_url": "https://example.invalid", "model": "m", "context_size": 64000, "effort": "low"});
    let endpoint = Endpoint {
        kind: Kind::Anthropic,
        base_url: "https://example.invalid".into(),
        model: "m".into(),
        context_size: Some(64000),
        effort: Effort::Low,
        compact_at: None,
    };
    // (taken without its key, which is the password store's to give: no test asks that)
    let taken: Endpoint = serde_json::from_value(app.core.stored.agent.clone()).unwrap();
    assert_eq!(taken, endpoint);
    let changed = Endpoint {
        model: "other".into(),
        ..endpoint
    };
    crate::save_settings(&mut app.core, changed.clone(), None).unwrap();
    assert_eq!(
        (
            app.agent().endpoint(),
            app.core.stored.agent["model"].as_str()
        ),
        (&changed, Some("other"))
    );
    // the settings file keeps it, with what else it holds
    let text = app.core.stored.to_json();
    assert!(
        text.contains("\"agent\": {")
            && text.contains("\"base_url\": \"https://example.invalid\"")
            && text.contains("\"agent_key\": \"\""),
        "{text}"
    );
}

/// A session is kept from its first message on, by vault, outside the vault: listed by how
/// it began, gone on with, renamed and deleted; and the one added to last is there again
/// when its vault is opened.
#[test]
fn sessions_are_kept_listed_resumed_renamed_and_deleted() {
    use notes_core::agent::Host;
    let stub = Stub::start(
        (1..=4)
            .map(|n| answer(Kind::OpenAi, &format!("Answer {n}.")))
            .collect(),
    );
    let mut app = App::new("kept");
    app.talk_to(&stub, Kind::OpenAi, Effort::Default);
    assert!(app.agent().sessions(&app.core).is_empty() && app.agent().session.id.is_empty());
    app.ask("What is in the fruit note? And a good deal more to make this first line longer than a title is.");
    let first = app.agent().session.id.clone();
    app.agent_mut().new_session().unwrap();
    assert!(app.agent().session.items.is_empty());
    app.ask("Second question");
    let second = app.agent().session.id.clone();

    // listed, the one added to last first, each by how it began
    let listed = app.agent().sessions(&app.core);
    assert_eq!(
        listed.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(),
        [second.as_str(), first.as_str()]
    );
    assert_eq!(listed[0].title, "Second question");
    assert!(
        listed[1].title.ends_with('…') && listed[1].title.chars().count() == 60,
        "{}",
        listed[1].title
    );
    assert!(
        !app.root
            .join("V")
            .join(".obsidian")
            .join("agent-sessions")
            .exists()
            && app.root.join("data").join("agent-sessions").is_dir(),
        "kept in the data folder, not in the vault"
    );

    // gone on with: what was said is there, and the model is sent it again
    assert!(
        with_agent(&mut app.core, |agent, core| agent.resume(&first, core))
            .unwrap()
            .unwrap()
    );
    assert_eq!(app.agent().session.items.len(), 2);
    assert_eq!(app.agent().session.items[1], Item::Text("Answer 1.".into()));
    app.ask("And the pears?");
    let sent = stub.asked()[2].body["messages"].to_string();
    assert!(
        sent.contains("What is in the fruit note?")
            && sent.contains("Answer 1.")
            && !sent.contains("Second question"),
        "{sent}"
    );
    assert_eq!(
        app.agent().sessions(&app.core)[0].id,
        first,
        "added to last: first again"
    );

    // renamed, where it is the one there is and where it is another
    with_agent(&mut app.core, |agent, core| {
        agent
            .rename(&first, " Fruit ", core)
            .and_then(|()| agent.rename(&second, "Other", core))
    })
    .unwrap()
    .unwrap();
    assert_eq!(app.agent().session.title, "Fruit");
    assert_eq!(
        app.agent()
            .sessions(&app.core)
            .iter()
            .map(|s| s.title.as_str())
            .collect::<Vec<_>>(),
        ["Fruit", "Other"]
    );

    // the vault is opened anew (another one, and this one again): its last session is there
    let other = app.root.join("W");
    std::fs::create_dir_all(&other).unwrap();
    app.core.open_vault(other, &mut ());
    app.frame(Instant::now());
    assert!(
        app.agent().session.items.is_empty() && app.agent().sessions(&app.core).is_empty(),
        "another vault has its own"
    );
    app.core.open_vault(app.root.join("V"), &mut ());
    app.frame(Instant::now());
    assert_eq!(
        (
            app.agent().session.id.as_str(),
            app.agent().session.items.len(),
            &app.agent().session.state
        ),
        (first.as_str(), 4, &State::Idle)
    );

    // deleted: the one there is makes room for a new one
    with_agent(&mut app.core, |agent, core| agent.delete(&first, core))
        .unwrap()
        .unwrap();
    assert!(app.agent().session.items.is_empty());
    assert_eq!(
        app.agent()
            .sessions(&app.core)
            .iter()
            .map(|s| s.id.as_str())
            .collect::<Vec<_>>(),
        [second.as_str()]
    );
    app.agent_mut().clear();
    app.frame(Instant::now());
    assert_eq!(
        app.agent().session.id,
        second,
        "and the one that is left is the vault's last"
    );
    app.ask("Once more");
    assert!(
        stub.asked()[3].body["messages"]
            .to_string()
            .contains("Second question")
    );
}

/// An earlier message is changed and sent again, and what came after it is gone; an answer
/// is asked for again.
#[test]
fn a_message_is_sent_again_and_an_answer_asked_for_again() {
    let stub = Stub::start(
        (1..=4)
            .map(|n| answer(Kind::OpenAi, &format!("Answer {n}.")))
            .collect(),
    );
    let mut app = App::new("again");
    app.talk_to(&stub, Kind::OpenAi, Effort::Default);
    assert!(
        !with_agent(&mut app.core, |agent, core| agent.retry(core)).unwrap(),
        "nothing was asked yet"
    );
    app.ask("First");
    app.ask("Second");
    assert!(
        app.agent().can_resend(0)
            && app.agent().can_resend(2)
            && !app.agent().can_resend(1)
            && !app.agent().can_resend(9)
    );

    assert!(
        with_agent(&mut app.core, |agent, core| agent.resend(
            2,
            "Second, changed",
            core
        ))
        .unwrap()
    );
    app.until(Instant::now(), |a| !a.running());
    let said = |app: &App| {
        app.agent()
            .session
            .items
            .iter()
            .map(|i| match i {
                Item::User(t) | Item::Text(t) => t.clone(),
                other => format!("{other:?}"),
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(
        said(&app),
        ["First", "Answer 1.", "Second, changed", "Answer 3."]
    );
    let sent = stub.asked()[2].body["messages"].to_string();
    assert!(
        sent.contains("Answer 1.")
            && sent.contains("Second, changed")
            && !sent.contains("Answer 2.")
            && !sent.contains("\"Second\""),
        "{sent}"
    );

    assert!(with_agent(&mut app.core, |agent, core| agent.retry(core)).unwrap());
    app.until(Instant::now(), |a| !a.running());
    assert_eq!(
        said(&app),
        ["First", "Answer 1.", "Second, changed", "Answer 4."]
    );
    assert!(
        !stub.asked()[3].body["messages"]
            .to_string()
            .contains("Answer 3.")
    );
    // sent again from the first: all after it goes
    assert!(
        !with_agent(&mut app.core, |agent, core| agent.resend(
            1,
            "No message of the user",
            core
        ))
        .unwrap()
    );
    assert_eq!(
        app.agent().sessions(&app.core).len(),
        1,
        "one session all the while"
    );
}

/// A conversation that nearly fills the model's context is summarised before the next
/// message: the model goes on from the summary, the session shows all that was said. The
/// same on request; and where no summary is to be had, the message is sent all the same.
#[test]
fn a_full_context_is_summarised_before_the_next_message() {
    let says = |text: &str, input: u64| {
        Reply::stream(openai::open() + &openai::text(text) + &openai::close("stop", input, 10))
    };
    let stub = Stub::start(vec![
        says("The fruit note is about apples.", 850),
        Reply::Json(200, openai::whole("SUMMARY ONE")),
        says("Pears too.", 60),
        Reply::Json(200, openai::whole("SUMMARY TWO")),
        says("Plums are not there.", 990),
        Reply::Json(500, json!({"error": {"message": "the summariser is down"}})),
        says("Still here.", 40),
    ]);
    let mut app = App::new("compact");
    app.talk_to(&stub, Kind::OpenAi, Effort::Default);
    let endpoint = Endpoint {
        context_size: Some(1000),
        ..app.agent().endpoint().clone()
    };
    app.agent_mut().configure(endpoint, "sk-test".into());
    assert!(!app.agent().full());
    app.ask("What is the fruit note about?");
    assert!(app.agent().full(), "860 of 1000 tokens");

    // the next message waits for the summary, and is sent after it
    app.ask("And pears?");
    let items = &app.agent().session.items;
    assert!(
        matches!(&items[2], Item::Note(said) if said.starts_with("The older turns were summarised")),
        "{items:?}"
    );
    assert_eq!(
        (&items[3], &items[4]),
        (
            &Item::User("And pears?".into()),
            &Item::Text("Pears too.".into())
        )
    );
    let asked = stub.asked();
    let summarise = asked[1].body["messages"].to_string();
    assert!(
        summarise.contains("It has grown too long")
            && summarise.contains("What is the fruit note about?")
            && summarise.contains("The fruit note is about apples.")
            && !summarise.contains("And pears?"),
        "{summarise}"
    );
    let next = asked[2].body["messages"].to_string();
    assert!(
        next.contains("SUMMARY ONE")
            && next.contains("And pears?")
            && !next.contains("The fruit note is about apples."),
        "{next}"
    );
    assert!(
        !app.agent().full() && !app.agent().can_resend(0) && app.agent().can_resend(3),
        "only what the model still holds is sent again"
    );

    // on request: what was said since the last summary, with that summary
    assert!(with_agent(&mut app.core, |agent, core| agent.compact(core)).unwrap());
    assert!(app.agent().running());
    app.until(Instant::now(), |a| !a.running());
    assert_eq!(app.agent().session.state, State::Idle);
    let again = stub.asked()[3].body["messages"].to_string();
    assert!(
        again.contains("SUMMARY ONE")
            && again.contains("Pears too.")
            && !again.contains("The fruit note is about apples."),
        "{again}"
    );
    app.ask("And plums?");
    assert!(
        stub.asked()[4].body["messages"]
            .to_string()
            .contains("SUMMARY TWO")
    );

    // no summary to be had: said in the session, and the message goes out as it is
    assert!(app.agent().full());
    app.ask("Anyone?");
    let items = &app.agent().session.items;
    assert!(items.iter().any(|i| matches!(i, Item::Note(said) if said.contains("could not be summarised") && said.contains("the summariser is down"))), "{items:?}");
    assert_eq!(items.last(), Some(&Item::Text("Still here.".into())));
    assert!(
        stub.asked()[6].body["messages"]
            .to_string()
            .contains("And plums?"),
        "nothing was dropped"
    );
    // (the note of a session saved shows what was said, not what the app said of it)
    assert!(!app.agent().markdown().unwrap().contains("summarised"));
}

/// A message sent while a turn runs waits for its end, and is sent then; a stop sends none
/// of what waited.
#[test]
fn a_message_sent_while_a_turn_runs_waits_for_its_end() {
    let held = |text: &str| {
        Reply::Stream(vec![
            Part::Send(openai::open() + &openai::text(text)),
            Part::Hold,
            Part::Send(openai::close("stop", 10, 2)),
        ])
    };
    let stub = Stub::start(vec![
        held("One."),
        answer(Kind::OpenAi, "Two."),
        answer(Kind::OpenAi, "Three."),
        held("Four."),
        answer(Kind::OpenAi, "Five."),
    ]);
    let mut app = App::new("queue");
    app.talk_to(&stub, Kind::OpenAi, Effort::Default);
    assert!(app.send("First"));
    app.until(Instant::now(), |a| a.session.items.len() == 2);
    assert!(
        app.send("Second") && app.send("Third"),
        "taken while the turn runs"
    );
    assert_eq!(
        (
            app.agent().session.queued.as_slice(),
            app.agent().session.items.len(),
            stub.asked().len()
        ),
        (["Second".to_string(), "Third".to_string()].as_slice(), 2, 1),
        "waiting, not sent"
    );
    stub.release();
    app.until(Instant::now(), |a| {
        !a.running() && a.session.queued.is_empty() && a.session.items.len() == 6
    });
    let said: Vec<String> = app
        .agent()
        .session
        .items
        .iter()
        .map(|i| match i {
            Item::User(t) | Item::Text(t) => t.clone(),
            other => format!("{other:?}"),
        })
        .collect();
    assert_eq!(said, ["First", "One.", "Second", "Two.", "Third", "Three."]);
    assert_eq!(stub.asked().len(), 3);
    assert!(
        stub.asked()[2].body["messages"]
            .to_string()
            .contains("Two."),
        "each is sent with what came before it"
    );

    // stopped: what waited is not sent
    assert!(app.send("Fourth"));
    app.until(Instant::now(), |a| a.session.items.len() == 8);
    assert!(app.send("Never"));
    app.agent_mut().stop();
    assert!(app.agent().session.queued.is_empty() && !app.agent().running());
    app.frame(Instant::now());
    assert_eq!(stub.asked().len(), 4);
    app.ask("Fifth");
    assert_eq!(
        app.agent().session.items.last(),
        Some(&Item::Text("Five.".into()))
    );
}

/// An endpoint that is too busy is asked again after a wait, which the session says; one
/// that stays busy is told as the error it is.
#[test]
fn a_busy_endpoint_is_asked_again() {
    let busy = || {
        Reply::Json(
            429,
            json!({"error": {"message": "Rate limit reached for requests", "type": "rate_limit_error"}}),
        )
    };
    let stub = Stub::start(vec![
        busy(),
        busy(),
        answer(Kind::OpenAi, "Here now."),
        busy(),
        busy(),
        busy(),
        busy(),
        busy(),
    ]);
    let mut app = App::new("busy");
    app.talk_to(&stub, Kind::OpenAi, Effort::Default);
    app.ask("Hello?");
    assert_eq!(
        (
            app.agent().session.items.last(),
            &app.agent().session.state,
            stub.asked().len()
        ),
        (Some(&Item::Text("Here now.".into())), &State::Idle, 3)
    );
    assert!(
        app.agent().session.waiting.is_none(),
        "over once it answered"
    );
    // busy for good: asked a few times, then told
    app.ask("And again?");
    let State::Failed(why) = &app.agent().session.state else {
        panic!("{:?}", app.agent().session.state)
    };
    assert!(
        why.contains("429") && why.contains("Rate limit reached"),
        "{why}"
    );
    assert_eq!(stub.asked().len(), 8, "the first try and four more");
    assert!(app.agent().available(), "busy is not out of reach");
}

/// Where the endpoint counts nothing, the conversation is counted here. The number of tokens
/// that is set (`Endpoint::compact_at`) is where it is summarised, in place of four fifths
/// of the context. And a request the endpoint refuses as too long fails with what it said.
#[test]
fn a_context_is_summarised_at_what_is_set() {
    let says = |text: &str, input: u64| {
        Reply::stream(openai::open() + &openai::text(text) + &openai::close("stop", input, 10))
    };
    let uncounted = |text: &str| {
        Reply::stream(
            openai::open()
                + &openai::text(text)
                + &format!(
                    "data: {}\n\ndata: [DONE]\n\n",
                    json!({"id": "c", "object": "chat.completion.chunk", "created": 1, "model": "stub", "choices": [{"index": 0, "delta": {}, "finish_reason": "stop"}]})
                ),
        )
    };
    let stub = Stub::start(vec![
        // an endpoint that counts nothing: the conversation is counted here
        uncounted(&"word ".repeat(520)),
        Reply::Json(200, openai::whole("SUMMARY A")),
        says("Short.", 30),
        Reply::Json(200, openai::whole("SUMMARY B")),
        says("Brief.", 30),
        Reply::Json(
            400,
            json!({"error": {"message": "This model's maximum context length is 1000 tokens.", "code": "context_length_exceeded"}}),
        ),
    ]);
    let mut app = App::new("room");
    app.talk_to(&stub, Kind::OpenAi, Effort::Default);
    let endpoint = Endpoint {
        context_size: Some(1000),
        ..app.agent().endpoint().clone()
    };
    app.agent_mut()
        .configure(endpoint.clone(), "sk-test".into());

    app.ask("Say a lot.");
    assert_eq!(
        app.agent().session.usage.context,
        None,
        "the endpoint told nothing"
    );
    assert!(
        app.agent().context_used() > 800 && app.agent().full(),
        "counted here: {}",
        app.agent().context_used()
    );
    app.ask("And briefly?");
    assert!(
        stub.asked()[2].body["messages"]
            .to_string()
            .contains("SUMMARY A")
    );
    assert_eq!(app.agent().context_used(), 40, "what the endpoint counted");
    assert!(!app.agent().full(), "40 of 800 tokens");

    // a number of tokens is set: summarised from there on
    app.agent_mut().configure(
        Endpoint {
            compact_at: Some(30),
            ..endpoint.clone()
        },
        "sk-test".into(),
    );
    assert!(app.agent().full());
    app.ask("Again?");
    assert!(
        stub.asked()[4].body["messages"]
            .to_string()
            .contains("SUMMARY B")
    );

    // refused as too long: told in the endpoint's words, and nothing is sent again
    app.agent_mut().configure(endpoint, "sk-test".into());
    app.ask("And another.");
    let State::Failed(why) = &app.agent().session.state else {
        panic!("{:?}", app.agent().session.state)
    };
    assert!(why.contains("maximum context length"), "{why}");
    assert_eq!(stub.asked().len(), 6);
}

/// A mention is completed from the notes, by their name, and from the scripts, by their
/// path; what is put into the field is a link the vault leads back to the file.
#[test]
fn a_mention_completes_notes_and_scripts() {
    use crate::message::{mention_names, mentions};
    let mut app = App::new("mention");
    let script = app.root.join("V").join("Scripts").join("tidy.py");
    std::fs::create_dir_all(script.parent().unwrap()).unwrap();
    std::fs::write(script, "import vault\n").unwrap();
    app.core.rescan(&mut ());
    let core = &app.core;
    assert_eq!(
        mention_names(core, "fru", 8),
        [("@[[Fruit]] ".to_string(), "Fruit".to_string())]
    );
    assert_eq!(
        mention_names(core, "[[pl", 8),
        [("@[[Plan]] ".to_string(), "Plan".to_string())]
    );
    let tidy = mention_names(core, "tid", 8);
    assert_eq!(
        tidy.iter()
            .map(|(_, shown)| shown.as_str())
            .collect::<Vec<_>>(),
        ["Scripts/tidy.py"]
    );
    assert_eq!(
        mentions(core, &format!("Look at {}", tidy[0].0)),
        [PathBuf::from("Scripts").join("tidy.py")],
        "the link leads back to the script: {}",
        tidy[0].0
    );
    // (other files are not offered: a table of numbers is nothing to mention by name)
    assert!(mention_names(core, "data", 8).is_empty());
    assert_eq!(
        mention_names(core, "", 2).len(),
        2,
        "no more than there is room for"
    );
    // a mentioned script is sent along as text
    let sent = crate::message::compose(core, &format!("Explain {}", tidy[0].0), None, None, "");
    assert!(
        sent.contains("[The user attached `Scripts/tidy.py`:]") && sent.contains("import vault"),
        "{sent}"
    );
}

/// The key that is kept in the password store is the agent's after a start: read from the
/// store of the app's secrets, under the account it was always kept under (a key that was
/// kept before that store kept other secrets too is found).
#[test]
fn the_key_that_was_kept_is_found_after_a_start() {
    let mut app = App::new("key-kept");
    key::store().set("agent-api-key", "sk-kept-before").unwrap();
    key::store()
        .set("git:example.invalid", "ann\nno-key-of-the-agent's")
        .unwrap();
    setup(&mut app.core);
    app.until(Instant::now(), |agent| {
        !matches!(agent.key_state, Some(KeyState::Reading))
    });
    assert!(matches!(
        app.agent().key_state,
        Some(KeyState::Read {
            set: true,
            place: key::Place::System
        })
    ));
    assert_eq!(
        (app.agent().key.as_str(), key::SERVICE, key::AGENT_KEY),
        ("sk-kept-before", "Notes Vault", "agent-api-key")
    );
}

/// The model is asked one thing beside the session (`Host::ask_once`): what it is told
/// and given is sent to the endpoint with nothing of the session, and its answer — or why
/// there is none — is taken once by who asked, under the ticket they got. The session is
/// as it was: no message, no title, nothing counted. What is wanted no more is ended, and
/// where there is no endpoint nothing is asked.
#[test]
fn the_model_is_asked_once_beside_the_session() {
    use notes_core::agent::Host as _;
    let stub = Stub::start(vec![
        answer(Kind::OpenAi, "Apples are in the fruit note."),
        Reply::Json(200, openai::whole("  Add the plan for apples \n")),
        Reply::Json(500, json!({"error": {"message": "the model is down"}})),
        Reply::Stream(vec![Part::Hold]),
        Reply::Json(200, openai::whole("While a turn runs")),
        Reply::Stream(vec![
            Part::Send(openai::open() + &openai::text("Hm")),
            Part::Hold,
        ]),
    ]);
    let mut app = App::new("once");
    app.talk_to(&stub, Kind::OpenAi, Effort::Default);
    app.ask("Where are apples?");
    let session = |app: &App| {
        let s = &app.agent().session;
        (
            s.items.clone(),
            s.title.clone(),
            s.context,
            s.usage,
            app.agent().context_used(),
        )
    };
    let before = session(&app);
    let ask = |app: &mut App, system: &str, prompt: &str| {
        with_agent(&mut app.core, |agent, core| {
            agent.ask_once(core, system.into(), prompt.into())
        })
        .unwrap()
    };
    // (frames go by until the answer under `ticket` is there)
    let taken = |app: &mut App, ticket: u64| {
        let give_up = Instant::now() + PATIENCE;
        loop {
            app.frame(Instant::now());
            if let Some(answer) = app.agent_mut().take_once(ticket) {
                return answer;
            }
            assert!(Instant::now() < give_up, "no answer came");
            std::thread::sleep(Duration::from_millis(1));
        }
    };

    let ask = |app: &mut App, system: &str, prompt: &str| ask(app, system, prompt).ok();
    let ticket =
        ask(&mut app, "SYSTEM: one line.", "PROMPT: the changes.").expect("an endpoint to ask");
    assert_eq!(
        taken(&mut app, ticket),
        Ok("Add the plan for apples".to_string())
    );
    assert_eq!(app.agent_mut().take_once(ticket), None, "given once");
    let sent = stub.asked()[1].body.to_string();
    assert!(
        sent.contains("SYSTEM: one line.")
            && sent.contains("PROMPT: the changes.")
            && !sent.contains("Where are apples?")
            && !sent.contains("fruit note")
            && !sent.contains("\"tools\""),
        "{sent}"
    );
    assert_eq!(session(&app), before, "the session is as it was");

    // why there is no answer
    let ticket = ask(&mut app, "s", "p").unwrap();
    let Err(why) = taken(&mut app, ticket) else {
        panic!()
    };
    assert!(why.contains("the model is down"), "{why}");
    // wanted no more: its request is ended, and nobody gets an answer
    let first = ask(&mut app, "s", "held").unwrap();
    app.until(Instant::now(), |_| stub_asked(&stub) >= 4);
    app.agent_mut().drop_once(first);
    assert!(stub.closed(PATIENCE) && app.agent_mut().take_once(first).is_none());
    let second = ask(&mut app, "s", "p").unwrap();
    assert_ne!(first, second);
    assert_eq!(taken(&mut app, second), Ok("While a turn runs".to_string()));
    assert_eq!(session(&app), before);

    // while a turn runs it is asked all the same, beside it (it does not wait for the turn)
    assert!(app.send("And pears?"));
    app.until(Instant::now(), |a| a.running() && stub_asked(&stub) >= 6);
    // (nothing is left to answer it with: the stub hangs up, which is an answer too)
    let ticket = ask(&mut app, "s", "beside the turn").unwrap();
    assert!(taken(&mut app, ticket).is_err() && app.agent().running());
    with_agent(&mut app.core, |agent, _| agent.stop());

    // its key is being read: not yet — and with the key there, it is asked
    use notes_core::agent::Unasked;
    let asked = stub.asked().len();
    let key = crate::hold_key(&mut app.core);
    assert_eq!(
        with_agent(&mut app.core, |agent, core| agent.ask_once(
            core,
            "s".into(),
            "p".into()
        )),
        Some(Err(Unasked::NotYet))
    );
    key.send(Ok(key::Loaded {
        key: Some("sk-test".into()),
        place: key::Place::System,
        moved: false,
    }))
    .unwrap();
    app.frame(Instant::now());
    assert!(ask(&mut app, "s", "p").is_some());
    // no endpoint: nobody to ask, and nothing is sent
    app.until(Instant::now(), |_| stub_asked(&stub) > asked);
    let asked = stub.asked().len();
    app.agent_mut()
        .configure(Endpoint::default(), String::new());
    assert_eq!(
        with_agent(&mut app.core, |agent, core| agent.ask_once(
            core,
            "s".into(),
            "p".into()
        )),
        Some(Err(Unasked::Nobody))
    );
    assert_eq!(stub.asked().len(), asked);
}

fn stub_asked(stub: &Stub) -> usize {
    stub.asked().len()
}
