//! The agent in the terminal: its session is a tab read as a page, a message is typed into
//! a prompt, what it asks is answered from a picker, and its endpoint is set in the settings
//! list. The model is an endpoint on this machine that answers what the test wrote
//! (`notes_agent::stub`); that a turn, its tools and its questions work is tested where the
//! agent is (`crates/notes-agent`).
use super::*;
use crate::agent::{AgentAct, AgentField};
use crate::app::Overlay;
use crate::keys::Act;
use crate::pick::PKind;
use notes_agent::stub::{Reply, Stub, openai};
use notes_agent::{Effort, Endpoint, Kind, agent, agent_mut};
use notes_core::command::Command;
use notes_core::workspace::Tab;
use serde_json::json;

const FILES: &[(&str, &str)] = &[("Welcome.md", "# Welcome\n\nHello there.\n")];

/// The agent's tab is shown.
fn show(app: &mut App) {
    app.run(Command::Show {
        tab: Tab::Agent,
        new_tab: false,
    });
    assert_eq!(app.core.ws.tab(), Tab::Agent);
}

/// The agent talks to `stub`.
fn talk_to(app: &mut App, stub: &Stub) {
    agent_mut(&mut app.core).unwrap().configure(
        Endpoint {
            base_url: format!("{}/v1", stub.url),
            model: "stub-model".into(),
            ..Endpoint::default()
        },
        "sk-test".into(),
    );
}

fn says(text: &str) -> Reply {
    Reply::stream(openai::open() + &openai::text(text) + &openai::close("stop", 40, 6))
}

/// Without an endpoint the tab says so, and nothing is typed; the settings list has the
/// agent's settings, and what is set there is the agent's at once.
#[test]
fn the_agent_is_set_up_in_the_settings_list() {
    let (_d, mut app) = app("agent-settings", FILES, 90, 16);
    show(&mut app);
    let s = screen(&app);
    assert!(
        s.contains("Agent") && s.contains("The agent is not set up"),
        "{s}"
    );
    typ(&mut app, "i");
    assert!(
        app.overlay.is_none(),
        "not set up: there is nothing to type into"
    );

    let names: Vec<&str> = crate::pick::settings(&app)
        .iter()
        .map(|(n, ..)| *n)
        .collect();
    for name in [
        "Agent: Import from opencode",
        "Agent: Endpoint",
        "Agent: Base URL",
        "Agent: API key",
        "Agent: Model",
        "Agent: List models",
        "Agent: Context size",
        "Agent: Summarise after",
        "Agent: Reasoning effort",
        "Agent: Test connection",
    ] {
        assert!(
            names.contains(&name),
            "{name} is not in the settings: {names:?}"
        );
    }
    // typed settings come back to the list, on their entry; a switch is turned over at once
    app.apply(Act::Agent(AgentAct::Ask(AgentField::BaseUrl)));
    typ(&mut app, "http://127.0.0.1:9/v1<Enter>");
    assert!(
        matches!(&app.overlay, Some(Overlay::Picker(p)) if p.kind == PKind::Settings),
        "{:?}",
        app.overlay
    );
    typ(&mut app, "<Esc>");
    app.apply(Act::Agent(AgentAct::Ask(AgentField::Model)));
    typ(&mut app, "a-model<Enter><Esc>");
    app.apply(Act::Agent(AgentAct::Ask(AgentField::Context)));
    typ(&mut app, "lots<Enter>");
    assert!(
        matches!(&app.overlay, Some(Overlay::Prompt(p)) if p.error.is_some()),
        "no number is not taken"
    );
    typ(&mut app, "<C-u>64000<Enter><Esc>");
    app.apply(Act::Agent(AgentAct::Kind));
    app.apply(Act::Agent(AgentAct::Effort));
    app.apply(Act::Agent(AgentAct::Vision));
    let want = Endpoint {
        kind: Kind::Anthropic,
        base_url: "http://127.0.0.1:9/v1".into(),
        model: "a-model".into(),
        context_size: Some(64000),
        effort: Effort::Low,
        compact_at: None,
        vision: true,
    };
    assert_eq!(agent(&app.core).unwrap().endpoint(), &want);
    assert_eq!(
        app.core.stored.agent,
        json!({"kind": "anthropic", "base_url": "http://127.0.0.1:9/v1", "model": "a-model", "context_size": 64000, "effort": "low", "vision": true})
    );
    // (the row says so, and turns it off again)
    typ(&mut app, ":open settings<Enter>agent: the model reads");
    let s = screen(&app);
    assert!(s.contains("Agent: The model reads pictures"), "{s}");
    typ(&mut app, "<Enter>");
    assert!(
        !agent(&app.core).unwrap().endpoint().vision,
        "{}",
        screen(&app)
    );
    typ(&mut app, "<Esc>");
    let s = screen(&app);
    assert!(!s.contains("The agent is not set up"), "{s}");
}

/// A message is typed into a prompt and answered on the tab, as Markdown; `/` commands are
/// those of the window; and the sessions of the vault are in a picker.
#[test]
fn a_message_is_typed_and_answered_on_the_tab() {
    let (_d, mut app) = app("agent-turn", FILES, 90, 20);
    let stub = Stub::start(vec![
        says("See the *welcome* note for that."),
        says("Again."),
    ]);
    talk_to(&mut app, &stub);
    show(&mut app);
    assert!(screen(&app).contains("i writes a message"));
    typ(&mut app, "i");
    assert!(matches!(&app.overlay, Some(Overlay::Prompt(_))));
    assert!(screen(&app).contains("Agent: Send message"));
    typ(&mut app, "Where is it?<Enter>");
    until(&mut app, |a| !agent(&a.core).unwrap().running());
    let s = screen(&app);
    assert!(
        s.contains("You")
            && s.contains("Where is it?")
            && s.contains("See the welcome note for that."),
        "{s}"
    );
    assert!(
        s.contains("stub-model") && s.contains("r asks again for the last answer"),
        "{s}"
    );

    // `r` asks again; a command of the field does what it does in the window
    typ(&mut app, "r");
    until(&mut app, |a| !agent(&a.core).unwrap().running());
    assert!(screen(&app).contains("Again.") && stub.asked().len() == 2);
    typ(&mut app, "i/help<Enter>");
    assert!(screen(&app).contains("/save"), "{}", screen(&app));

    // the sessions of the vault: this one, and a new one started from the field
    app.apply(Act::Palette(PKind::AgentSessions));
    assert!(screen(&app).contains("Where is it?"), "{}", screen(&app));
    typ(&mut app, "<Esc>i/new<Enter>");
    assert!(agent(&app.core).unwrap().session.items.is_empty());
    assert!(screen(&app).contains("i writes a message"));
}

/// What the agent asks before a change is shown on the tab with the change, and answered
/// with `y` from a picker; `s` stops a turn.
#[test]
fn what_the_agent_asks_is_answered_with_y() {
    let (d, mut app) = app("agent-asks", FILES, 90, 24);
    let edit = json!({"path": "Welcome.md", "old": "Hello there.", "new": "Hello again."});
    let calls = |args: &serde_json::Value| {
        Reply::stream(
            openai::open()
                + &openai::call(0, "call_1", "edit", args)
                + &openai::close("tool_calls", 50, 5),
        )
    };
    let stub = Stub::start(vec![
        calls(&edit),
        says("Done."),
        calls(&json!({"path": "Welcome.md", "old": "Hello again.", "new": "Bye."})),
    ]);
    talk_to(&mut app, &stub);
    show(&mut app);
    typ(&mut app, "iChange it<Enter>");
    until(&mut app, |a| {
        agent(&a.core).unwrap().session.asking.is_some()
    });
    let s = screen(&app);
    assert!(
        s.contains("Edit “Welcome.md”")
            && s.contains("- Hello there.")
            && s.contains("+ Hello again.")
            && s.contains("y answers it"),
        "{s}"
    );
    typ(&mut app, "y");
    let s = screen(&app);
    assert!(
        s.contains("Answer the agent")
            && s.contains("Reject")
            && s.contains("Allow for session")
            && s.contains("Always allow"),
        "{s}"
    );
    typ(&mut app, "<Down><Enter>");
    until(&mut app, |a| !agent(&a.core).unwrap().running());
    assert_eq!(
        std::fs::read_to_string(d.vault().join("Welcome.md"))
            .unwrap()
            .replace("\r\n", "\n"),
        "# Welcome\n\nHello again.\n"
    );
    assert!(screen(&app).contains("Done."));

    // asked again (it was allowed once), and stopped
    typ(&mut app, "iOnce more<Enter>");
    until(&mut app, |a| {
        agent(&a.core).unwrap().session.asking.is_some()
    });
    typ(&mut app, "s");
    assert!(!agent(&app.core).unwrap().running());
    assert!(screen(&app).contains("Stopped."), "{}", screen(&app));
    typ(&mut app, "y");
    assert!(app.overlay.is_none(), "nothing is asked any more");
}

/// What the agent asks before it opens a page of the web is shown on the tab with the
/// whole address, also a long one, and offers no more than the session.
#[test]
fn a_page_of_the_web_is_asked_for_with_its_whole_address() {
    let (_d, mut app) = app("agent-web-asks", FILES, 80, 30);
    let url = "https://example.org/a/rather/long/path/that/goes/on/and/on/past/the/edge/of/the/screen?with=a&query=that-is-long-as-well&end=here";
    let web = notes_agent::stub::Web::new(vec![notes_agent::stub::Web::page(
        url,
        "A page",
        "The text of the page.",
    )]);
    app.core.web = Some(Box::new(web.clone()));
    app.run(Command::AgentWeb(Some(true)));
    let stub = Stub::start(vec![
        Reply::stream(
            openai::open()
                + &openai::call(0, "call_1", "web_fetch", &json!({ "url": url }))
                + &openai::close("tool_calls", 50, 5),
        ),
        says("Read it."),
    ]);
    talk_to(&mut app, &stub);
    show(&mut app);
    typ(&mut app, "iRead a page<Enter>");
    until(&mut app, |a| {
        agent(&a.core).unwrap().session.asking.is_some()
    });
    // (the address, wrapped: all of it on the screen, its start and its end)
    let s = screen(&app);
    assert!(
        s.contains("Open the web page")
            && s.contains("https://example.org/a/rather/long/path")
            && s.contains("-as-well&end=here")
            && s.contains("Neither you nor a result of this session gave this add")
            && s.contains("y answers it"),
        "{s}"
    );
    typ(&mut app, "y");
    let s = screen(&app);
    assert!(
        s.contains("Answer the agent")
            && s.contains("Reject")
            && s.contains("Allow for session")
            && !s.contains("Always allow"),
        "{s}"
    );
    typ(&mut app, "<Down><Down><Enter>");
    until(&mut app, |a| !agent(&a.core).unwrap().running());
    assert_eq!(web.asked(), [url]);
    let s = screen(&app);
    assert!(s.contains("▸ web_fetch") && s.contains("Read it."), "{s}");
}
