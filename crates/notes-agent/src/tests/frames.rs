//! What the agent's tools cost a frame (PERFPLAN.md step 5, D5): a frame answers a limited
//! number of them and asks for the next at once; a search of the whole vault is not made on
//! the window's thread, and gives what it gave there.
use super::*;
use notes_core::test_hooks::{LINE_SEARCHES, TOOLS_PER_TICK, VAULT_SCANS};
use std::path::Path;

/// Tools the model calls at once, each with another result: a search of the vault first
/// (answered from its thread, in a later frame), then globs and reads.
fn many() -> Vec<(&'static str, Value)> {
    vec![
        ("search", json!({"query": "apple"})),
        ("glob", json!({"pattern": "Fruit*"})),
        ("glob", json!({"pattern": "Projects/*"})),
        ("read", json!({"path": "Fruit.md"})),
        ("read", json!({"path": "Projects/Plan.md"})),
        ("glob", json!({"pattern": "**/*.csv"})),
    ]
}

/// A request in which the model calls all of `calls` at once.
fn at_once(calls: &[(&str, Value)]) -> Reply {
    let mut events = openai::open();
    for (i, (name, args)) in calls.iter().enumerate() {
        events.push_str(&openai::call(i, &format!("call_{i}"), name, args));
    }
    Reply::stream(events + &openai::close("tool_calls", 50, 5))
}

/// The arguments of the searches the model makes in `searches`.
fn searches() -> Vec<Value> {
    vec![
        json!({"query": "APPLE"}),
        json!({"query": "apple", "path": "Projects"}),
        json!({"query": "apple", "path": "*.md"}),
        json!({"query": "apple", "limit": 1}),
        json!({"query": "plan"}),
        json!({"query": "quince"}),
        json!({"query": " "}),
        json!({}),
        // (the same query again, the vault unchanged)
        json!({"query": "plan"}),
    ]
}

/// The model calls `search` with each of `searches`, one request each: what each gave is what
/// the tool gives in the frame (`tools::run`, pinned in `the_tools_read_the_vault`), also
/// where it was searched on another thread.
#[test]
fn a_search_gives_what_it_gave_in_the_frame() {
    let asked = searches();
    let pinned = App::new("search-pinned");
    let before: Vec<Result<String, String>> = asked
        .iter()
        .map(|a| tools::run(&pinned.core, &(), "search", a.as_object().unwrap()))
        .collect();
    let mut replies: Vec<Reply> = asked
        .iter()
        .map(|a| calls(Kind::OpenAi, "search", a))
        .collect();
    replies.push(answer(Kind::OpenAi, "Done."));
    let stub = Stub::start(replies);
    let mut app = App::new("search-thread");
    app.talk_to(&stub, Kind::OpenAi, Effort::Default);
    app.ask("Look.");
    assert_eq!(app.agent().session.state, State::Idle);
    assert_eq!(results(app.agent()), before);
}

/// A search of the vault for a query it was not searched for in this state is made on
/// another thread, not on the window's; one it was searched for is answered from what was
/// kept, without searching the vault. An edit makes it one of another state.
#[test]
fn a_search_of_the_vault_is_not_made_in_the_frame() {
    let replies = vec![
        calls(Kind::OpenAi, "search", &json!({"query": "apple"})),
        calls(Kind::OpenAi, "search", &json!({"query": "apple"})),
        answer(Kind::OpenAi, "Done."),
    ];
    let stub = Stub::start(replies);
    let mut app = App::new("search-cold");
    app.talk_to(&stub, Kind::OpenAi, Effort::Default);
    let (scans, searched) = (VAULT_SCANS.get(), LINE_SEARCHES.get());
    app.ask("Look.");
    // (the first begun from here, on another thread; the second from what it found)
    assert_eq!(
        (VAULT_SCANS.get() - scans, LINE_SEARCHES.get() - searched),
        (1, 0)
    );
    let given = results(app.agent());
    let [Ok(first), Ok(second)] = given.as_slice() else {
        panic!("{:?}", results(app.agent()))
    };
    assert_eq!(first, second);
    assert!(first.starts_with("Fruit.md:3: An apple a day"), "{first}");

    // what the user typed meanwhile is in the next search, as it was in the frame
    app.core
        .vault
        .set_text(Path::new("Fruit.md"), format!("{FRUIT}One more apple.\n"));
    let stub = Stub::start(vec![
        calls(Kind::OpenAi, "search", &json!({"query": "apple"})),
        answer(Kind::OpenAi, "Done."),
    ]);
    app.talk_to(&stub, Kind::OpenAi, Effort::Default);
    let (scans, searched) = (VAULT_SCANS.get(), LINE_SEARCHES.get());
    app.ask("Again.");
    assert_eq!(
        (VAULT_SCANS.get() - scans, LINE_SEARCHES.get() - searched),
        (1, 0)
    );
    let found = results(app.agent()).pop().unwrap().unwrap();
    assert_eq!(
        Ok(found.clone()),
        tools::run(
            &app.core,
            &(),
            "search",
            json!({"query": "apple"}).as_object().unwrap()
        )
    );
    assert!(found.contains("Fruit.md:5: One more apple."), "{found}");

    // a note edited while it is searched: the answer is of the notes at the call, as in the
    // frame of the call, and what was found is not kept for the vault as it is now
    let pears = json!({"query": "pears"});
    let pears = pears.as_object().unwrap();
    let expected = tools::run(&app.core, &(), "search", pears);
    assert!(expected.as_ref().unwrap().starts_with("Fruit.md:4: Pears"));
    app.core
        .vault
        .set_text(Path::new("Projects/Plan.md"), "# Plan\n".into());
    let mut fx = vec![];
    with_agent(&mut app.core, |agent, core| {
        agent.call("search".into(), pears.clone(), core, &mut (), &mut fx)
    });
    assert!(app.agent().pending.is_some());
    app.core
        .vault
        .set_text(Path::new("Fruit.md"), "# Fruit\n".into());
    app.until(Instant::now(), |a| a.pending.is_none());
    assert_eq!(results(app.agent()).pop().unwrap(), expected);
    assert!(app.core.vault.lines_kept("pears").is_none());
}

/// The model calls many tools at once: a frame answers as many as its limit allows (a
/// search answered from its thread counted among them), and asks for the next frame at once
/// while the turn goes on; all are answered, in their order, each with its own result.
#[test]
fn a_frame_answers_a_limited_number_of_tools() {
    TOOLS_PER_TICK.set(Some(1));
    let calls = many();
    let pinned = App::new("tools-per-tick-pinned");
    let expected: Vec<Result<String, String>> = (calls.iter())
        .map(|(name, args)| tools::run(&pinned.core, &(), name, args.as_object().unwrap()))
        .collect();
    let distinct: std::collections::HashSet<_> = expected.iter().collect();
    assert_eq!(distinct.len(), calls.len(), "{expected:?}");
    let stub = Stub::start(vec![at_once(&calls), answer(Kind::OpenAi, "Done.")]);
    let mut app = App::new("tools-per-tick");
    app.talk_to(&stub, Kind::OpenAi, Effort::Default);
    assert!(app.send("Many."));
    let give_up = Instant::now() + PATIENCE;
    let (mut answered, mut woken) = (0, 0);
    while app.agent().running() {
        assert!(Instant::now() < give_up, "{:?}", app.agent().session.items);
        let fx = app.frame(Instant::now());
        let now = results(app.agent()).len();
        assert!(now - answered <= 1, "{} tools in one frame", now - answered);
        if now > answered && app.agent().running() {
            assert!(
                fx.iter()
                    .any(|e| matches!(e, Effect::WakeAfter(d) if d.is_zero())),
                "{fx:?}"
            );
            woken += 1;
        }
        answered = now;
        // (the turn's thread has the next call ready by the next frame)
        std::thread::sleep(Duration::from_millis(2));
    }
    TOOLS_PER_TICK.set(Some(4));
    assert_eq!(results(app.agent()), expected);
    assert_eq!(woken, calls.len());
}

/// What a search gives is cut where the settings say a tool's answer is (`Limits::agent_kb`),
/// searched on its thread or answered from what was kept alike: with the limit raised past
/// the default, the first search gives all the second does.
#[test]
fn a_search_is_cut_where_the_settings_say() {
    let mut app = App::new("search-limit");
    let long = format!("{}\n", "apple and more words of the orchard ".repeat(6));
    app.core
        .vault
        .set_text(Path::new("Fruit.md"), long.repeat(500));
    let raised = notes_core::content::Limits {
        agent_kb: 0,
        ..notes_core::content::Limits::DEFAULT
    };
    notes_core::content::set_limits(raised);
    let search = json!({"query": "apple", "limit": 500});
    let stub = Stub::start(vec![
        calls(Kind::OpenAi, "search", &search),
        calls(Kind::OpenAi, "search", &search),
        answer(Kind::OpenAi, "Done."),
    ]);
    app.talk_to(&stub, Kind::OpenAi, Effort::Default);
    app.ask("Look.");
    let given = results(app.agent());
    notes_core::content::set_limits(notes_core::content::Limits::DEFAULT);
    let [Ok(first), Ok(second)] = given.as_slice() else {
        panic!("{given:?}")
    };
    assert!(second.len() > 48 << 10, "{}", second.len());
    assert_eq!(first, second);
}
