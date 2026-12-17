//! The whole way of a page on Linux, with the real browsers and the real helper: the host
//! installed in a core as the window does it (`notes_web::install`, with the helper where
//! the build put it: `ladybird::setup_with`), the `ladybird` module,
//! `notes-vault-web`, Ladybird — and Obscura, the second browser (`obscura_…`, chosen in
//! the settings as the user does). Ignored: they need the browser installed (Obscura: on
//! `PATH`), the network, and `notes-vault-web` built beside the tests (`cargo build -p
//! notes-web-runner`; a run of the workspace builds it). One at a time: each also says
//! that nothing of the browser is left.
//!
//! `cargo test -p notes-web --test ladybird -- --ignored --nocapture`
#![cfg(target_os = "linux")]

use notes_core::app::Core;
use notes_core::web::{Page, Request, WebBrowser};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// (one at a time: what is left of Ladybird is looked for machine-wide)
static ONE: Mutex<()> = Mutex::new(());

/// Set where this test program is the app killed mid-request (`the_app_killed_…`): the
/// port of the page it asks for.
const STAND_IN: &str = "NV_TEST_APP_STAND_IN";
/// Set with it where that app uses Obscura.
const STAND_IN_OBSCURA: &str = "NV_TEST_APP_STAND_IN_OBSCURA";

fn nothing() {}

/// A core with the host installed as the window installs it.
fn core() -> Core {
    core_on(WebBrowser::Ladybird)
}

/// The same, on `browser` as the settings pick it: which must be the one found.
fn core_on(browser: WebBrowser) -> Core {
    let mut core = Core::default();
    core.wake = nothing;
    core.stored.web_browser = browser;
    let chosen = notes_web::ladybird::choose(&core.stored).expect("a browser installed");
    assert_eq!(
        chosen.driver,
        match browser {
            WebBrowser::Ladybird => notes_web::proto::Driver::Ladybird,
            WebBrowser::Obscura => notes_web::proto::Driver::Obscura,
        },
        "{} is not installed (Obscura: on PATH)",
        browser.name()
    );
    eprintln!("in use: {}", chosen.describe());
    // (as `notes_web::install`, with the helper where the build put it: the tests are
    // built below the programs, in a folder above this one)
    let helper = std::env::current_exe()
        .unwrap()
        .ancestors()
        .map(|dir| dir.join(notes_web::ladybird::HELPER))
        .find(|p| p.is_file())
        .expect("notes-vault-web built: cargo build -p notes-web-runner");
    notes_web::ladybird::setup_with(&mut core, helper);
    assert!(
        core.web.is_some(),
        "no host: {} (is notes-vault-web built? cargo build -p notes-web-runner)",
        core.web_why
    );
    core
}

/// The answer to `request`, pumped as a frontend pumps, within `limit`.
fn fetch(core: &mut Core, request: Request, limit: Duration) -> Result<Page, String> {
    let web = core.web.as_mut().unwrap();
    let ticket = web.ask(request);
    let started = Instant::now();
    loop {
        let again = web.pump(Instant::now());
        if let Some(answer) = web.take(ticket) {
            return answer;
        }
        assert!(started.elapsed() < limit, "no answer in {limit:?}");
        std::thread::sleep(
            again
                .unwrap_or(Duration::MAX)
                .min(Duration::from_millis(20)),
        );
    }
}

/// The processes of the user's that are of a helper's browser (they carry its token, an
/// entry `…/notes-vault/web-<pid>/token-…` of `XDG_DATA_DIRS`) or a helper itself.
fn ours() -> Vec<(i32, String)> {
    let Ok(dir) = std::fs::read_dir("/proc") else {
        return vec![];
    };
    dir.flatten()
        .filter_map(|e| e.file_name().to_str()?.parse::<i32>().ok())
        .filter_map(|pid| {
            let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
            let state = stat[stat.rfind(')')? + 1..].split_whitespace().next()?;
            if state == "Z" || state == "X" {
                return None;
            }
            let name = std::fs::read_to_string(format!("/proc/{pid}/comm")).ok()?;
            let environ = std::fs::read(format!("/proc/{pid}/environ")).unwrap_or_default();
            let marked = String::from_utf8_lossy(&environ).contains("/notes-vault/web-");
            (marked || name.trim() == "notes-vault-web").then(|| (pid, name.trim().to_string()))
        })
        .collect()
}

/// Nothing of Ladybird or a helper is left, within a few seconds; no folder of a helper,
/// no socket of a driver.
fn nothing_left() {
    let started = Instant::now();
    while !ours().is_empty() {
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "left: {:?}",
            ours()
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    let runtime = std::env::var_os("XDG_RUNTIME_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let listed = |dir: &str| -> Vec<String> {
        std::fs::read_dir(runtime.join(dir))
            .map(|d| {
                d.flatten()
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default()
    };
    let folders: Vec<String> = listed("notes-vault")
        .into_iter()
        .filter(|n| n.starts_with("web-"))
        .collect();
    assert!(folders.is_empty(), "folders left: {folders:?}");
    assert!(
        listed("webdriver").is_empty(),
        "sockets left: {:?}",
        listed("webdriver")
    );
}

/// A page of the web as Markdown, and a search with the default engine, through the host
/// the window installs.
#[test]
#[ignore = "needs Ladybird, the network and notes-vault-web built"]
fn a_page_and_a_search_through_the_installed_host() {
    page_and_search(WebBrowser::Ladybird);
}

/// The same in Obscura.
#[test]
#[ignore = "needs Obscura on PATH, the network and notes-vault-web built"]
fn obscura_a_page_and_a_search_through_the_installed_host() {
    page_and_search(WebBrowser::Obscura);
}

fn page_and_search(browser: WebBrowser) {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let mut core = core_on(browser);
    let started = Instant::now();
    let page = fetch(
        &mut core,
        Request::page("https://example.com/"),
        Duration::from_secs(30),
    )
    .unwrap();
    eprintln!(
        "example.com in {:?}: {:?}\n{}\n",
        started.elapsed(),
        page.title,
        page.markdown
    );
    assert_eq!(page.title, "Example Domain");
    assert!(
        page.markdown.contains("documentation examples"),
        "{}",
        page.markdown
    );
    let engine = core.stored.engine();
    let search = engine.search_url("rust programming language");
    let started = Instant::now();
    // (as the agent asks for a search: with its engine, whose rules read the page)
    let request = Request {
        engine: Some(engine.url.clone()),
        ..Request::page(&search)
    };
    let page = fetch(&mut core, request, Duration::from_secs(30)).unwrap();
    let shown: String = page.markdown.chars().take(1500).collect();
    eprintln!(
        "{} in {:?}: {} characters, ending at {}\n{shown}\n",
        engine.name,
        started.elapsed(),
        page.markdown.len(),
        page.url
    );
    assert!(page.markdown.contains("rust-lang.org"), "{shown}");
    // (the links of the engine are taken apart: no redirect of DuckDuckGo's is left)
    assert!(!page.markdown.contains("duckduckgo.com/l/?"), "{shown}");
    drop(core);
    nothing_left();
}

/// DuckDuckGo's ads are left out of its results by the rules of the engine
/// (LINUXWEBVIEWPLAN 2b): the same search read as any page has them (the first of a few
/// queries that do), read as a search with the engine has none, and its results.
#[test]
#[ignore = "needs Ladybird, the network and notes-vault-web built"]
fn the_ads_of_duckduckgo_are_left_out() {
    ads_left_out(WebBrowser::Ladybird);
}

/// The same in Obscura.
#[test]
#[ignore = "needs Obscura on PATH, the network and notes-vault-web built"]
fn obscura_the_ads_of_duckduckgo_are_left_out() {
    ads_left_out(WebBrowser::Obscura);
}

fn ads_left_out(browser: WebBrowser) {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let mut core = core_on(browser);
    let engine = notes_core::web::engines().remove(0);
    assert_eq!(engine.name, "DuckDuckGo");
    // (the titles of the results, each a heading with its link: an ad's leads through
    // DuckDuckGo's address of its ads, as the redirect around it is taken apart)
    let titles = |markdown: &str| -> Vec<String> {
        markdown
            .lines()
            .filter(|l| l.starts_with("## ["))
            .map(String::from)
            .collect()
    };
    let is_ad = |title: &String| title.contains("](https://duckduckgo.com/y.js?");
    for query in ["vpn", "car insurance", "buy running shoes"] {
        let search = engine.search_url(query);
        let plain = fetch(&mut core, Request::page(&search), Duration::from_secs(30)).unwrap();
        let ads = titles(&plain.markdown).iter().filter(|t| is_ad(t)).count();
        if ads == 0 {
            eprintln!("{query:?}: no ads this time");
            continue;
        }
        let started = Instant::now();
        let request = Request {
            engine: Some(engine.url.clone()),
            ..Request::page(&search)
        };
        let ruled = fetch(&mut core, request, Duration::from_secs(30)).unwrap();
        let results = titles(&ruled.markdown);
        eprintln!(
            "{} {query:?}: {ads} ads of {} results read as a page; as a search in {:?}: \
             {} results\n{}\n",
            browser.name(),
            titles(&plain.markdown).len(),
            started.elapsed(),
            results.len(),
            results.join("\n")
        );
        let md = &ruled.markdown;
        assert!(!md.contains("duckduckgo.com/y.js?"), "an ad left:\n{md}");
        assert!(!md.contains("Viewing ads"), "an ad left:\n{md}");
        assert!(results.len() >= 5, "too few results:\n{md}");
        // (the results that are no ads are there as they were, where the engine gave the
        // same twice)
        let first = titles(&plain.markdown).into_iter().find(|t| !is_ad(t));
        assert!(
            first.is_some_and(|first| results.contains(&first)),
            "the first result is gone:\n{md}"
        );
        drop(core);
        nothing_left();
        return;
    }
    panic!("no query gave ads in {}", browser.name());
}

/// A download address gives no page and keeps nothing. Where Ladybird would keep one is a
/// home of the helper's own (its `HOME` and its download folder, as each of its processes
/// has them while the request runs, the browser's own programs among them: exactly the one
/// in the helper's folder, never the user's, which no test looks into), and that is gone
/// with the helper.
#[test]
#[ignore = "needs Ladybird, the network and notes-vault-web built"]
fn a_download_gives_no_page_and_keeps_nothing() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let mut core = core();
    let web = core.web.as_mut().unwrap();
    let ticket = web.ask(Request::page(
        "https://httpbin.org/response-headers?Content-Disposition=attachment%3B%20filename%3Dnv-test-download.txt",
    ));
    // (the variables of each process of Ladybird's, once they are there)
    let var = |environ: &[u8], name: &str| -> Option<String> {
        environ
            .split(|b| *b == 0)
            .filter_map(|v| std::str::from_utf8(v).ok())
            .find_map(|v| v.strip_prefix(&format!("{name}=")).map(str::to_string))
    };
    // (every process of the helper's and of its browser seen while the request runs, each
    // once: the browser's own programs come up after its driver)
    let (started, mut helpers, mut seen) = (
        Instant::now(),
        std::collections::BTreeSet::new(),
        std::collections::BTreeMap::new(),
    );
    let answer = loop {
        web.pump(Instant::now());
        if let Some(answer) = web.take(ticket) {
            break answer;
        }
        for (pid, name) in ours() {
            if name == "notes-vault-web" {
                helpers.insert(pid);
            } else if let std::collections::btree_map::Entry::Vacant(at) = seen.entry(pid) {
                // (one that ended before it was read is not counted: its environment cannot
                // be read, or is empty; one without a `HOME` is, and is refused below)
                let environ = std::fs::read(format!("/proc/{pid}/environ")).unwrap_or_default();
                if !environ.is_empty() {
                    let home = var(&environ, "HOME");
                    let downloads = var(&environ, "XDG_DOWNLOAD_DIR");
                    at.insert((name, home, downloads));
                }
            }
        }
        assert!(started.elapsed() < Duration::from_secs(30), "no answer");
        std::thread::sleep(Duration::from_millis(20));
    };
    eprintln!("a download: {answer:?}\nthe helper: {helpers:?}\nLadybird's homes: {seen:?}");
    assert_eq!(
        answer.map(|p| p.markdown),
        Err("The browser could not load the page: The address gave no page to read (a download, or nothing to show); nothing of it is kept.".into())
    );
    // (the home is the one in the folder of this helper, exactly: `web-<its pid>/home`)
    let [helper] = helpers.into_iter().collect::<Vec<_>>()[..] else {
        panic!("not one helper ran the request");
    };
    let runtime = std::env::var("XDG_RUNTIME_DIR").expect("a runtime folder");
    let home = format!("{runtime}/notes-vault/web-{helper}/home");
    // (the browser itself, which keeps a download, has the download folder — a program of
    // its own, not its driver, whatever it calls itself by then: `ladybird`, `ladybird-hub`;
    // its other programs have the home alone)
    assert!(
        seen.values()
            .any(|(name, _, downloads)| name != "ladybird-driver" && downloads.is_some()),
        "the browser itself was not seen with its download folder: {seen:?}"
    );
    let downloads_at = format!("{home}/Downloads");
    for (name, his, downloads) in seen.values() {
        assert_eq!(his.as_deref(), Some(home.as_str()), "{name}");
        if let Some(downloads) = downloads {
            assert_eq!(*downloads, downloads_at, "{name}");
        }
    }
    drop(core);
    // (and that home is gone with the helper's folder)
    nothing_left();
}

/// A page that never finishes loading ends at the host's limit (20 s), with its helper and
/// its browser.
#[test]
#[ignore = "needs Ladybird and notes-vault-web built"]
fn a_page_that_never_loads_ends_at_the_limit() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let (answer, took) = never_loads(WebBrowser::Ladybird);
    assert_eq!(answer, Err("The page did not load in time.".into()));
    assert!(took >= notes_web::LOADING);
    nothing_left();
}

/// The same in Obscura: it is told a shorter limit for the load than the host's, and says
/// so itself before the host's is hit.
#[test]
#[ignore = "needs Obscura on PATH and notes-vault-web built"]
fn obscura_a_page_that_never_loads_ends_at_its_limit() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let (answer, took) = never_loads(WebBrowser::Obscura);
    let why = answer.expect_err("no page");
    assert!(
        why.starts_with("The browser could not load the page: The page could not be loaded:")
            && why.contains("12000ms"),
        "{why}"
    );
    assert!(
        took >= Duration::from_secs(12) && took < notes_web::LOADING,
        "{took:?}"
    );
    nothing_left();
}

/// A page that never loads, asked for in `browser`: the answer, and when it came.
fn never_loads(browser: WebBrowser) -> (Result<Page, String>, Duration) {
    let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = server.local_addr().unwrap().port();
    // (it takes the connection, and never answers)
    std::thread::spawn(move || {
        let mut held = vec![];
        for stream in server.incoming() {
            held.push(stream);
        }
    });
    let mut core = core_on(browser);
    let started = Instant::now();
    let answer = fetch(
        &mut core,
        Request {
            local: true,
            ..Request::page(&format!("http://127.0.0.1:{port}/"))
        },
        Duration::from_secs(30),
    );
    let took = started.elapsed();
    eprintln!("never loads: {answer:?} after {took:?}");
    drop(core);
    (answer, took)
}

/// The app killed with `SIGKILL` in the middle of a request (this test program, started
/// again as the app: `app_stand_in`): its helper ends Ladybird and itself.
#[test]
#[ignore = "needs Ladybird and notes-vault-web built"]
fn the_app_killed_mid_request_leaves_nothing() {
    killed_mid_request(WebBrowser::Ladybird, "ladybird");
}

/// The same in Obscura.
#[test]
#[ignore = "needs Obscura on PATH and notes-vault-web built"]
fn obscura_the_app_killed_mid_request_leaves_nothing() {
    killed_mid_request(WebBrowser::Obscura, "obscura");
}

/// The app killed mid-request, on `browser`, whose processes are named so (`name`…).
fn killed_mid_request(browser: WebBrowser, name: &str) {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = server.local_addr().unwrap().port();
    let mut app = std::process::Command::new(std::env::current_exe().unwrap());
    app.args(["--exact", "app_stand_in", "--ignored", "--nocapture"])
        .env(STAND_IN, port.to_string())
        .stdout(std::process::Stdio::null());
    if browser == WebBrowser::Obscura {
        app.env(STAND_IN_OBSCURA, "1");
    }
    let mut app = app.spawn().unwrap();
    // (the page is asked for: Ladybird is there, loading it)
    server.set_nonblocking(true).unwrap();
    let started = Instant::now();
    let _held = loop {
        if let Ok((held, _)) = server.accept() {
            break held;
        }
        assert!(
            started.elapsed() < Duration::from_secs(20),
            "the page was never asked for"
        );
        std::thread::sleep(Duration::from_millis(20));
    };
    let before = ours();
    eprintln!("mid-request: {before:?}");
    assert!(
        before.iter().any(|(_, n)| n.starts_with(name)),
        "{before:?}"
    );
    app.kill().unwrap();
    app.wait().unwrap();
    let killed = Instant::now();
    nothing_left();
    eprintln!("all gone {:?} after the app was killed", killed.elapsed());
}

/// The app of `the_app_killed_mid_request_leaves_nothing`: asks for a page that never
/// loads, and pumps until it is killed. Nothing where it is not started as that app.
#[test]
#[ignore = "started by the_app_killed_mid_request_leaves_nothing"]
fn app_stand_in() {
    let Ok(port) = std::env::var(STAND_IN) else {
        return;
    };
    let mut core = core_on(if std::env::var_os(STAND_IN_OBSCURA).is_some() {
        WebBrowser::Obscura
    } else {
        WebBrowser::Ladybird
    });
    let _ = fetch(
        &mut core,
        Request {
            local: true,
            ..Request::page(&format!("http://127.0.0.1:{port}/"))
        },
        Duration::from_secs(600),
    );
}
