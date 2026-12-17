//! The agent's web in the terminal: the settings list has its rows as the window's page of
//! the agent has them (the switch, the browser and where Ladybird and Obscura are, the
//! default engine, the list of engines), and a request runs to its end in the terminal's loop. That the agent asks
//! before it opens a page is tested with its question (`tests::agent`).
use super::*;
use crate::app::Overlay;
use crate::pick::PKind;
use notes_core::command::Command;
use notes_core::web::{
    ENGINE_NO_HOST, ENGINE_NO_NAME, ENGINE_NO_QUERY, ENGINE_NO_SCHEME, ENGINE_QUERY_IN_HOST,
    ENGINE_TAKEN, ENGINE_USER, ENGINES, ENGINES_HINT, Engine, NO_BROWSER, engines,
};

const FILES: &[(&str, &str)] = &[("Welcome.md", "# Welcome\n\nHello there.\n")];

/// The line of the screen that holds `text`.
#[track_caller]
fn line_of(app: &App, text: &str) -> String {
    let s = screen(app);
    s.lines()
        .find(|l| l.contains(text))
        .unwrap_or_else(|| panic!("{text:?} is not on the screen:\n{s}"))
        .to_string()
}

/// `text` is on the screen, wrapped as it may be: each of its words, in its order.
#[track_caller]
fn shows(app: &App, text: &str) {
    let s = screen(app);
    let words: Vec<&str> = s
        .split(|c: char| c.is_whitespace() || c == '│')
        .filter(|w| !w.is_empty())
        .collect();
    let want: Vec<&str> = text.split_whitespace().collect();
    assert!(
        words.windows(want.len()).any(|w| w == want.as_slice()),
        "{text:?} is not on the screen:\n{s}"
    );
}

/// What the row of Ladybird says where the setting is `at`.
#[cfg(target_os = "linux")]
fn ladybird_says(at: &str) -> String {
    let mut s = notes_core::settings::Settings::default();
    s.web_ladybird = at.into();
    crate::web::place(at, &notes_web::ladybird::rows(&s).ladybird_text())
}

/// The same of Obscura.
#[cfg(target_os = "linux")]
fn obscura_says(at: &str) -> String {
    let mut s = notes_core::settings::Settings::default();
    s.web_obscura = at.into();
    crate::web::place(at, &notes_web::ladybird::rows(&s).obscura_text())
}

/// What the row of the browser says, by the settings of `app`.
#[cfg(target_os = "linux")]
fn browser_says(app: &App) -> String {
    let s = &app.core.stored;
    crate::web::browser(s, &notes_web::ladybird::rows(s))
}

/// The picker shown is `kind`.
#[track_caller]
fn picking(app: &App, kind: PKind) {
    match &app.overlay {
        Some(Overlay::Picker(p)) if p.kind == kind => {}
        _ => panic!("no picker {kind:?}:\n{}", screen(app)),
    }
}

/// Web access: where there is no browser, the row says why and taking it says so too; with
/// one, it is turned on and off there, the list staying open.
#[test]
fn web_access_is_switched_in_the_settings() {
    let (_d, mut app) = app("web-access", FILES, 200, 50);
    app.core.web = None;
    app.core.web_why = NO_BROWSER;
    typ(&mut app, ":open settings<Enter>agent: web access");
    // (cut in its row, whole under the list)
    line_of(&app, "Agent: Web access");
    shows(&app, notes_core::i18n::tr(NO_BROWSER));
    typ(&mut app, "<Enter>");
    assert!(!app.core.stored.agent_web);
    assert!(
        app.msg
            .as_ref()
            .is_some_and(|m| m.text == notes_core::i18n::tr(NO_BROWSER)),
        "{:?}",
        app.msg
    );
    app.overlay = None;

    app.core.web = Some(Box::new(notes_agent::stub::Web::new(vec![])));
    typ(&mut app, ":open settings<Enter>agent: web access");
    assert!(line_of(&app, "Agent: Web access").contains("off"));
    typ(&mut app, "<Enter>");
    assert!(app.core.stored.agent_web);
    picking(&app, PKind::Settings);
    assert!(line_of(&app, "Agent: Web access").contains("on"));
    typ(&mut app, "<Enter><Esc>");
    assert!(!app.core.stored.agent_web && app.overlay.is_none());
}

/// The engine searched with is chosen from the engines there are, and the settings list is
/// shown again at its row.
#[test]
fn the_default_engine_is_chosen() {
    let (_d, mut app) = app("web-engine", FILES, 200, 50);
    typ(&mut app, ":open settings<Enter>agent: search engine");
    assert!(line_of(&app, "Agent: Search engine ").contains("DuckDuckGo"));
    typ(&mut app, "<Enter>");
    picking(&app, PKind::WebEngine);
    assert!(line_of(&app, "DuckDuckGo").contains("current"));
    typ(&mut app, "brave<Enter>");
    assert_eq!(app.core.stored.web_engine, "Brave");
    picking(&app, PKind::Settings);
    assert!(line_of(&app, "Agent: Search engine ").contains("Brave"));
}

/// The list of engines: one added, one that cannot be used refused with why, the default
/// renamed (it stays the default), one removed, and the app's own list again.
#[test]
fn the_engines_are_added_edited_removed_and_reset() {
    let (_d, mut app) = app("web-engines", FILES, 200, 60);
    app.run(Command::SetPref(notes_core::settings::Pref::WebEngine(
        "Brave".into(),
    )));
    typ(
        &mut app,
        ":open settings<Enter>agent: search engines<Enter>",
    );
    picking(&app, PKind::WebEngines);
    assert!(line_of(&app, "Edit: DuckDuckGo").contains("html.duckduckgo.com"));
    assert!(screen(&app).contains("Remove: Google"));
    assert!(
        !screen(&app).contains("Reset"),
        "the app's own list: nothing to reset"
    );

    // added: a name, then the address; what cannot be used is refused, each with the rule
    // it breaks, whole, and typed again
    typ(&mut app, "add<Enter><Enter>");
    shows(&app, notes_core::i18n::tr(ENGINE_NO_NAME));
    typ(&mut app, "Searx<Enter>");
    assert!(screen(&app).contains("https://"), "{}", screen(&app));
    for (typed, why) in [
        ("searx.example/search?q={}", ENGINE_NO_SCHEME),
        ("https:///search?q={}", ENGINE_NO_HOST),
        ("https://me:secret@searx.example/search?q={}", ENGINE_USER),
        ("https://searx.example/search", ENGINE_NO_QUERY),
        ("https://{}.example/search", ENGINE_QUERY_IN_HOST),
    ] {
        typ(&mut app, &format!("<C-u>{typed}<Enter>"));
        shows(&app, notes_core::i18n::tr(why));
    }
    typ(&mut app, "<C-u>https://searx.example/search?q={}<Enter>");
    picking(&app, PKind::WebEngines);
    let mut own = engines();
    own.push(Engine {
        name: "Searx".into(),
        url: "https://searx.example/search?q={}".into(),
    });
    assert_eq!(app.core.stored.web_engines, own);
    // a name another one has is refused
    typ(&mut app, "edit: searx<Enter>bing<Enter><Enter>");
    shows(&app, notes_core::i18n::tr(ENGINE_TAKEN));
    typ(&mut app, "<Esc>");

    // the default renamed: it stays the default, under its new name
    typ(
        &mut app,
        ":open settings<Enter>agent: search engines<Enter>edit: brave<Enter>Brave Search<Enter><Enter>",
    );
    picking(&app, PKind::WebEngines);
    assert_eq!(app.core.stored.web_engine, "Brave Search");
    assert_eq!(app.core.stored.engine().name, "Brave Search");
    assert!(
        app.core
            .stored
            .web_engines
            .iter()
            .any(|e| e.name == "Brave Search" && e.url == "https://search.brave.com/search?q={}")
    );

    // one removed: the list stays open
    typ(
        &mut app,
        "<Esc>:open settings<Enter>agent: search engines<Enter>remove: google<Enter>",
    );
    picking(&app, PKind::WebEngines);
    assert!(
        !app.core
            .stored
            .web_engines
            .iter()
            .any(|e| e.name == "Google")
    );
    assert!(!screen(&app).contains("Edit: Google"));

    // the app's own list again (the default named stays named: Brave is not in it by that
    // name, so the first is searched with)
    typ(
        &mut app,
        "<Esc>:open settings<Enter>agent: search engines<Enter>reset<Enter>",
    );
    picking(&app, PKind::WebEngines);
    assert!(app.core.stored.web_engines.is_empty());
    assert_eq!(app.core.stored.engines().len(), ENGINES.len());

    // with the keys, the list changing under the selection: Enter takes the entry drawn
    // selected. Reset taken at the end of a longer list: the end of the shorter one is
    // selected, `Add`
    typ(
        &mut app,
        "<Esc>:open settings<Enter>agent: search engines<Enter>add<Enter>Searx<Enter>searx.example/search?q={}<Enter>",
    );
    assert_eq!(app.core.stored.web_engines.len(), ENGINES.len() + 1);
    typ(
        &mut app,
        "<Esc>:open settings<Enter>agent: search engines<Enter><PgDn><Enter>",
    );
    assert!(app.core.stored.web_engines.is_empty());
    picking(&app, PKind::WebEngines);
    typ(&mut app, "<Enter>");
    assert!(
        matches!(
            &app.overlay,
            Some(Overlay::Prompt(p)) if p.ask == crate::pick::Ask::EngineName(None)
        ),
        "{}",
        screen(&app)
    );
    // the last engine removed: the entry after it in its place is the one taken, `Reset`
    typ(
        &mut app,
        "<Esc>:open settings<Enter>agent: search engines<Enter><PgDn><Up><Enter>",
    );
    let last = ENGINES[ENGINES.len() - 1].0;
    assert!(!app.core.stored.engines().iter().any(|e| e.name == last));
    picking(&app, PKind::WebEngines);
    typ(&mut app, "<Enter>");
    assert!(app.core.stored.web_engines.is_empty());
}

/// Where Ladybird is: typed, it is the setting at once, and the row says where it was found
/// by it or why not, as the window's line does.
#[cfg(target_os = "linux")]
#[test]
fn where_ladybird_is_is_typed() {
    use std::os::unix::fs::PermissionsExt;
    let (d, mut app) = app("web-ladybird", FILES, 240, 50);
    let bin = d.0.join("lb");
    fs::create_dir_all(&bin).unwrap();
    let driver = bin.join("ladybird-driver");
    fs::write(&driver, "#!/bin/sh\n").unwrap();
    fs::set_permissions(&driver, fs::Permissions::from_mode(0o755)).unwrap();
    typ(&mut app, ":open settings<Enter>agent: ladybird");
    assert!(line_of(&app, "Agent: Ladybird for the web tools").contains("found by itself"));
    typ(&mut app, "<Enter>");
    typ(&mut app, &format!("{}<Enter>", bin.display()));
    assert_eq!(app.core.stored.web_ladybird, bin.display().to_string());
    picking(&app, PKind::Settings);
    line_of(&app, "Agent: Ladybird for the web tools");
    // (found where the helper is beside the tests, else that it is missing; whole under the
    // list)
    let says = ladybird_says(&bin.display().to_string());
    shows(&app, &says);
    assert!(
        says.contains(&driver.display().to_string())
            || says.contains("notes-vault-web beside the app"),
        "{says}"
    );
    // a place without it: said so
    typ(
        &mut app,
        "<Esc>:open settings<Enter>agent: ladybird<Enter>/nowhere<Enter>",
    );
    shows(&app, &ladybird_says("/nowhere"));
    assert!(
        ladybird_says("/nowhere").contains("There is no Ladybird where")
            || ladybird_says("/nowhere").contains("notes-vault-web beside the app")
    );
}

/// The browser used where both are found is switched in its row, which names the one in
/// use; where Obscura is is typed, the row saying where it was found and the version it
/// tells, or why not — as the window's lines do.
#[cfg(target_os = "linux")]
#[test]
fn the_browser_is_picked_and_where_obscura_is_typed() {
    use notes_core::web::WebBrowser;
    use std::os::unix::fs::PermissionsExt;
    let (d, mut app) = app("web-obscura", FILES, 240, 50);
    typ(&mut app, ":open settings<Enter>agent: browser");
    assert!(
        line_of(&app, "Agent: Browser for the web tools").contains("Ladybird where both are found")
    );
    shows(&app, &browser_says(&app));
    typ(&mut app, "<Enter>");
    assert_eq!(app.core.stored.web_browser, WebBrowser::Obscura);
    picking(&app, PKind::Settings);
    assert!(
        line_of(&app, "Agent: Browser for the web tools").contains("Obscura where both are found")
    );
    typ(&mut app, "<Enter>");
    assert_eq!(app.core.stored.web_browser, WebBrowser::Ladybird);

    let bin = d.0.join("ob");
    fs::create_dir_all(&bin).unwrap();
    let obscura = bin.join("obscura");
    fs::write(&obscura, "#!/bin/sh\necho obscura 0.2.9-test\n").unwrap();
    fs::set_permissions(&obscura, fs::Permissions::from_mode(0o755)).unwrap();
    typ(&mut app, "<Esc>:open settings<Enter>agent: obscura");
    assert!(line_of(&app, "Agent: Obscura for the web tools").contains("found by itself"));
    typ(&mut app, &format!("<Enter>{}<Enter>", bin.display()));
    assert_eq!(app.core.stored.web_obscura, bin.display().to_string());
    picking(&app, PKind::Settings);
    let says = obscura_says(&bin.display().to_string());
    assert!(
        says.contains(&format!("{} (0.2.9-test)", obscura.display())),
        "{says}"
    );
    shows(&app, &says);
    // a place without it: said so
    typ(
        &mut app,
        "<Esc>:open settings<Enter>agent: obscura<Enter>/nowhere<Enter>",
    );
    let says = obscura_says("/nowhere");
    assert!(says.contains("There is no Obscura where"), "{says}");
    shows(&app, &says);
}

/// The settings, opened, look for the browsers again and give the core the host on what
/// was found: a browser installed while the app runs is in the rows and in the host
/// together; a setting of the browser changed looks again too.
#[cfg(target_os = "linux")]
#[test]
fn opening_the_settings_looks_for_the_browsers_again() {
    use std::os::unix::fs::PermissionsExt;
    let (d, mut app) = app("web-look", FILES, 240, 50);
    app.core.web_setup = Some(notes_web::ladybird::setup);
    let (lb, ob) = (d.0.join("lb"), d.0.join("ob"));
    fs::create_dir_all(&lb).unwrap();
    fs::create_dir_all(&ob).unwrap();
    app.core.stored.web_ladybird = lb.display().to_string();
    app.core.stored.web_obscura = ob.display().to_string();
    // (what the rows say is what the host was given)
    let agree = |app: &App| {
        let rows = app.web_rows.as_ref().expect("looked for");
        assert_eq!(rows.in_use.is_ok(), app.core.web.is_some(), "{rows:?}");
        if let Err(why) = rows.in_use {
            assert_eq!(why, app.core.web_why);
        }
    };
    typ(&mut app, ":open settings<Enter>agent: obscura");
    agree(&app);
    assert_eq!(
        app.web_rows.as_ref().unwrap().obscura,
        Err(notes_core::web::NO_OBSCURA_AT)
    );
    shows(
        &app,
        &crate::web::place(
            &app.core.stored.web_obscura,
            &app.web_rows.as_ref().unwrap().obscura_text(),
        ),
    );
    // installed while the app runs: seen at the next opening
    let obscura = ob.join("obscura");
    fs::write(&obscura, "#!/bin/sh\necho obscura 0.2.9-test\n").unwrap();
    fs::set_permissions(&obscura, fs::Permissions::from_mode(0o755)).unwrap();
    typ(&mut app, "<Esc>:open settings<Enter>agent: obscura");
    agree(&app);
    assert_eq!(
        app.web_rows.as_ref().unwrap().obscura,
        Ok((obscura.clone(), Some("0.2.9-test".into())))
    );
    let says = app.web_rows.as_ref().unwrap().obscura_text();
    assert!(says.contains("(0.2.9-test)"), "{says}");
    shows(
        &app,
        &crate::web::place(&app.core.stored.web_obscura, &says),
    );
    // a setting of the browser changed: looked for again (Ladybird installed meanwhile)
    let driver = lb.join("ladybird-driver");
    fs::write(&driver, "#!/bin/sh\n").unwrap();
    fs::set_permissions(&driver, fs::Permissions::from_mode(0o755)).unwrap();
    typ(&mut app, "<Esc>:open settings<Enter>agent: browser<Enter>");
    assert_eq!(
        app.core.stored.web_browser,
        notes_core::web::WebBrowser::Obscura
    );
    agree(&app);
    // (found; or, where the helper is not built beside the tests, that it is missing)
    let ladybird = &app.web_rows.as_ref().unwrap().ladybird;
    assert!(
        *ladybird == Ok(driver.clone()) || *ladybird == Err(notes_core::web::NO_HELPER),
        "{ladybird:?}"
    );
    // a place typed in its prompt: looked for again at once, the list open again with
    // what was found — a place without Obscura, then the one with it, then Ladybird's
    // emptied (looked for by itself)
    let none = d.0.join("none");
    fs::create_dir_all(&none).unwrap();
    for (row, at, found) in [
        (
            "agent: obscura",
            none.display().to_string(),
            Err(notes_core::web::NO_OBSCURA_AT),
        ),
        (
            "agent: obscura",
            ob.display().to_string(),
            Ok((obscura.clone(), Some("0.2.9-test".into()))),
        ),
    ] {
        typ(&mut app, &format!("<Esc>:open settings<Enter>{row}"));
        // (the prompt's own text is replaced by what is typed: the list is not opened again
        // before the rows are checked)
        typ(&mut app, &format!("<Enter>{at}<Enter>"));
        picking(&app, PKind::Settings);
        assert_eq!(app.core.stored.web_obscura, at);
        agree(&app);
        assert_eq!(app.web_rows.as_ref().unwrap().obscura, found);
        shows(
            &app,
            &crate::web::place(&at, &app.web_rows.as_ref().unwrap().obscura_text()),
        );
    }
    typ(
        &mut app,
        "<Esc>:open settings<Enter>agent: ladybird<Enter><BS><Enter>",
    );
    picking(&app, PKind::Settings);
    assert_eq!(app.core.stored.web_ladybird, "");
    agree(&app);
    assert_eq!(
        app.web_rows.as_ref().unwrap(),
        &notes_web::ladybird::rows(&app.core.stored)
    );
}

/// What a prompt says under its line stays in its box, whatever its length: where it is
/// longer than the two rows there, the box shows the scroll bar, and PgDn PgUp scroll it to
/// its end and back. (The address of an engine: its name, then what an engine is.)
#[test]
fn a_long_text_of_a_prompt_is_scrolled() {
    let (_d, mut app) = app("web-prompt-scroll", FILES, 80, 24);
    typ(
        &mut app,
        ":open settings<Enter>agent: search engines<Enter>add<Enter>Searx<Enter>",
    );
    // (the address's hint: the engine's name, then what an engine is, over four rows)
    let hint = format!("Searx · {}", notes_core::i18n::tr(ENGINES_HINT));
    assert!(hint.ends_with("nothing else there is opened."));
    let first = |app: &App| line_of(app, "Searx · A name, and the address");
    // its start in sight, with the bar's thumb beside it; the end not
    assert!(first(&app).trim_end().ends_with("█ │"), "{}", screen(&app));
    assert!(!screen(&app).contains("there is opened."));
    typ(&mut app, "<PgDn><PgDn><PgDn>");
    // its end in sight, the thumb beside it; its start not
    shows(
        &app,
        "network (a SearXNG) is searched with there; nothing else there is opened.",
    );
    assert!(!screen(&app).contains("Searx · A name"));
    assert!(
        line_of(&app, "there is opened.")
            .trim_end()
            .ends_with("█ │")
    );
    typ(&mut app, "<PgUp><PgUp>");
    first(&app);
    // typing is typing still, and the address is taken
    typ(&mut app, "searx.example/search?q={}<Enter>");
    picking(&app, PKind::WebEngines);
    assert!(
        app.core
            .stored
            .web_engines
            .iter()
            .any(|e| e.name == "Searx")
    );
}

/// The value of the selected setting, too long for its row, stands under the list: whole
/// where half of the picker's rows hold it, else as much as they do, ending in `…`.
#[cfg(target_os = "linux")]
#[test]
fn a_long_value_stands_under_the_list() {
    let at = format!("/{}", "a-rather-long-folder/".repeat(12));
    let says = ladybird_says(&at);
    for (h, whole) in [(40, true), (14, false)] {
        let (_d, mut app) = app("web-long-value", FILES, 80, h);
        app.core.stored.web_ladybird = at.clone();
        typ(&mut app, ":open settings<Enter>agent: ladybird");
        let s = screen(&app);
        let under: Vec<&str> = s
            .lines()
            .skip_while(|l| !l.contains("Agent: Ladybird for the web tools"))
            .skip(2)
            .take_while(|l| !l.contains("Enter take"))
            .collect();
        // (what stands there, the rows put together again, without blanks: a path is
        // wrapped inside its words)
        let joined: String = under
            .iter()
            .map(|l| l.trim().trim_start_matches('│').trim_end_matches('│'))
            .collect::<String>()
            .split_whitespace()
            .collect();
        if whole {
            assert_eq!(joined, says.split_whitespace().collect::<String>(), "{s}");
            assert!(!under.iter().any(|l| l.contains('…')), "{s}");
        } else {
            // (half of the 6 rows a picker has here)
            assert_eq!(under.len(), 3, "{s}");
            assert!(
                under[2]
                    .trim_end()
                    .trim_end_matches('│')
                    .trim_end()
                    .ends_with('…'),
                "{s}"
            );
        }
    }
}

/// A text of a prompt of three rows, two in sight: the bar's thumb is beside the first of
/// them, then beside the last; the place scrolled to is the open prompt's — the prompt
/// given up and opened again starts at its top.
#[cfg(target_os = "linux")]
#[test]
fn a_prompt_scrolled_and_opened_again_starts_at_its_top() {
    let (_d, mut app) = app("web-prompt-again", FILES, 80, 24);
    let open = ":open settings<Enter>agent: ladybird<Enter>";
    typ(&mut app, open);
    let start = "Where Ladybird's ladybird-driver is";
    let end = "itself.";
    let thumb = |app: &App, text: &str| line_of(app, text).trim_end().ends_with("█ │");
    assert!(thumb(&app, start), "{}", screen(&app));
    assert!(!screen(&app).contains(end));
    typ(&mut app, "<PgDn>");
    assert!(thumb(&app, end), "{}", screen(&app));
    assert!(!screen(&app).contains(start));
    // (the row above it, in sight still, has the track beside it, not the thumb)
    let s = screen(&app);
    let lines: Vec<&str> = s.lines().collect();
    let k = lines.iter().position(|l| l.contains(end)).unwrap();
    assert!(!lines[k - 1].trim_end().ends_with("█ │"), "{s}");
    typ(&mut app, "<Esc>");
    assert!(app.overlay.is_none());
    typ(&mut app, open);
    assert!(thumb(&app, start), "{}", screen(&app));
    assert!(!screen(&app).contains(end));
}
