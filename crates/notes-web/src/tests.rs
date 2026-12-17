//! The host on a fake browser: what it is told, what it says, and the time as the test
//! sets it — no browser, no waiting.
use super::*;
use notes_core::web::Host as _;
use std::cell::RefCell;
use std::rc::Rc;

/// What the fake browsers of a test were told, and what they say next.
#[derive(Default)]
struct Seen {
    /// browsers made, and dropped
    made: usize,
    dropped: usize,
    loads: Vec<Request>,
    evals: Vec<String>,
    shots: Vec<bool>,
    /// what the browser says at the next `poll`s
    events: VecDeque<Event>,
}

struct Fake(Rc<RefCell<Seen>>);

impl Browser for Fake {
    fn load(&mut self, request: &Request) {
        self.0.borrow_mut().loads.push(request.clone());
    }
    fn eval(&mut self, script: &str) {
        self.0.borrow_mut().evals.push(script.to_string());
    }
    fn shoot(&mut self, whole: bool) {
        self.0.borrow_mut().shots.push(whole);
    }
    fn poll(&mut self) -> Option<Event> {
        self.0.borrow_mut().events.pop_front()
    }
}

impl Drop for Fake {
    fn drop(&mut self) {
        self.0.borrow_mut().dropped += 1;
    }
}

/// A host on fake browsers kept `keep`, and what they see; `fails`: none can be started.
fn host(keep: Duration, fails: bool) -> (Host<Fake>, Rc<RefCell<Seen>>) {
    let seen = Rc::new(RefCell::new(Seen::default()));
    let theirs = seen.clone();
    let start: Start<Fake> = Box::new(move || {
        if fails {
            return Err("no such program".into());
        }
        theirs.borrow_mut().made += 1;
        Ok(Fake(theirs.clone()))
    });
    (Host::new(start, keep), seen)
}

fn say(seen: &Rc<RefCell<Seen>>, event: Event) {
    seen.borrow_mut().events.push_back(event);
}

/// What the script gives of a page.
fn value(title: &str, url: &str, markdown: &str) -> Event {
    Event::Value(Ok(serde_json::json!({
        "title": title, "url": url, "markdown": markdown
    })
    .to_string()))
}

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

/// A page is loaded, given time to settle, read by the script, and given; the links of an
/// engine are taken apart; a browser that costs nothing to start goes after it.
#[test]
fn a_page_goes_through_its_steps() {
    let (mut host, seen) = host(Duration::ZERO, false);
    let t0 = Instant::now();
    assert_eq!(host.pump(t0), None, "nothing to do");
    let ticket = host.ask(Request::page("https://example.org/a"));
    assert_eq!(host.pump(t0), Some(LOADING));
    assert_eq!(
        seen.borrow().loads,
        [Request::page("https://example.org/a")]
    );
    assert_eq!(host.take(ticket), None);
    say(
        &seen,
        Event::Loaded {
            url: "https://example.org/b".into(),
        },
    );
    assert_eq!(host.pump(t0 + ms(100)), Some(SETTLING));
    assert!(seen.borrow().evals.is_empty(), "it settles first");
    assert_eq!(host.pump(t0 + ms(500)), Some(ms(400)));
    assert_eq!(host.pump(t0 + ms(900)), Some(EXTRACTING));
    assert_eq!(seen.borrow().evals, [extract_call()]);
    say(
        &seen,
        value(
            "B",
            "https://example.org/b",
            "[Rust](https://duckduckgo.com/l/?uddg=https%3A%2F%2Fwww.rust-lang.org%2F&rut=x) \
             and [Wiki](https://en.wikipedia.org/wiki/Rust_(language))",
        ),
    );
    assert_eq!(host.pump(t0 + ms(950)), None);
    assert_eq!(
        host.take(ticket),
        Some(Ok(Page {
            url: "https://example.org/b".into(),
            title: "B".into(),
            markdown: "[Rust](https://www.rust-lang.org/) and \
                       [Wiki](https://en.wikipedia.org/wiki/Rust_(language))"
                .into(),
            shot: None,
        }))
    );
    assert_eq!(host.take(ticket), None, "given once");
    assert!(!host.has_browser());
    assert_eq!((seen.borrow().made, seen.borrow().dropped), (1, 1));
}

/// The rules of an engine are chosen by the engine a search ran on, never by the page:
/// DuckDuckGo's (its host, or one below it, also as an engine of the user's own); a page
/// of `web_fetch`, and a search with an engine without rules, are read as they were.
#[test]
fn the_rules_go_by_the_engine_of_the_search() {
    let search = |engine: &str| Request {
        engine: Some(engine.to_string()),
        ..Request::page("https://example.org/?q=a")
    };
    let ddg = notes_core::web::ENGINES[0].1;
    let rule = rules::rule_for(&search(ddg)).expect("DuckDuckGo's");
    assert!(
        rule.starts_with("// DuckDuckGo") && rule.ends_with('}'),
        "{rule}"
    );
    let with = extract_for(&search(ddg));
    assert_eq!(with, format!("({}\n)(\n{rule}\n)", EXTRACT.trim()));
    for engine in [
        "https://duckduckgo.com/?q={}",
        "https://lite.duckduckgo.com/lite/?q={}",
        "HTTPS://me@DuckDuckGo.COM.:443/html/?q={}",
    ] {
        assert_eq!(extract_for(&search(engine)), with, "{engine}");
    }
    // (a page of `web_fetch` at DuckDuckGo is no search: read as any page)
    assert_eq!(
        extract_for(&Request::page("https://html.duckduckgo.com/html/?q=a")),
        extract_call()
    );
    for (_, engine) in &notes_core::web::ENGINES[1..] {
        assert_eq!(extract_for(&search(engine)), extract_call(), "{engine}");
    }
    for engine in [
        "https://notduckduckgo.com/?q={}",
        "https://duckduckgo.com.example.org/?q={}",
        "https://example.org/duckduckgo.com/?q={}",
        "https://example.org/?q={}&duckduckgo.com",
        "duckduckgo.com/?q={}",
        "",
    ] {
        assert_eq!(extract_for(&search(engine)), extract_call(), "{engine}");
    }
    // the host reads the page of a search with the rules of its engine
    let (mut host, seen) = host(Duration::ZERO, false);
    let t0 = Instant::now();
    host.ask(search(ddg));
    host.pump(t0);
    say(
        &seen,
        Event::Loaded {
            url: "https://example.org/?q=a".into(),
        },
    );
    host.pump(t0);
    host.pump(t0 + SETTLING);
    assert_eq!(seen.borrow().evals, [with]);
}

/// Each step has its time limit, and what is said where it is hit; a picture that is not
/// taken in time leaves the text, said to be without it.
#[test]
fn time_limits_end_a_request_with_what_went_wrong() {
    let (mut host, seen) = host(Duration::ZERO, false);
    let t0 = Instant::now();
    // loading
    let a = host.ask(Request::page("https://example.org/slow"));
    host.pump(t0);
    assert_eq!(host.pump(t0 + LOADING - ms(1)), Some(ms(1)));
    host.pump(t0 + LOADING);
    assert_eq!(
        host.take(a),
        Some(Err("The page did not load in time.".into()))
    );
    assert!(!host.has_browser(), "the browser goes with it");
    // reading
    let b = host.ask(Request::page("https://example.org/b"));
    host.pump(t0);
    say(
        &seen,
        Event::Loaded {
            url: "https://example.org/b".into(),
        },
    );
    host.pump(t0);
    host.pump(t0 + SETTLING);
    host.pump(t0 + SETTLING + EXTRACTING);
    assert_eq!(
        host.take(b),
        Some(Err("The text of the page could not be read in time.".into()))
    );
    // the picture: asked, not taken in time
    let c = host.ask(Request {
        screenshot: Shot::Full,
        ..Request::page("https://example.org/c")
    });
    host.pump(t0);
    say(
        &seen,
        Event::Loaded {
            url: "https://example.org/c".into(),
        },
    );
    host.pump(t0);
    host.pump(t0 + SETTLING);
    say(&seen, value("C", "https://example.org/c", "Text."));
    assert_eq!(host.pump(t0 + SETTLING), Some(SHOOTING));
    assert_eq!(seen.borrow().shots, [true]);
    assert_eq!(host.pump(t0 + SETTLING + SHOOTING), None);
    let page = host.take(c).unwrap().unwrap();
    assert_eq!(
        (page.markdown.as_str(), page.shot),
        ("Text.", Some(Err("it was not taken in time".into())))
    );
    // and taken
    let d = host.ask(Request {
        screenshot: Shot::View,
        ..Request::page("https://example.org/d")
    });
    host.pump(t0);
    say(
        &seen,
        Event::Loaded {
            url: "https://example.org/d".into(),
        },
    );
    host.pump(t0);
    host.pump(t0 + SETTLING);
    say(&seen, value("D", "https://example.org/d", "Text."));
    host.pump(t0 + SETTLING);
    // (a picture of 2560 × 100: scaled to the width, on a thread of its own, while the
    // host wants to be pumped often)
    let mut png = std::io::Cursor::new(vec![]);
    image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(
        2560,
        100,
        image::Rgb([200, 100, 0]),
    ))
    .write_to(&mut png, image::ImageFormat::Png)
    .unwrap();
    say(&seen, shot("https://example.org/d", png.into_inner()));
    assert_eq!(host.pump(t0 + SETTLING + ms(1)), Some(ms(20)));
    let page = until_given(&mut host, d);
    assert_eq!(page.markdown, "Text.");
    let picture = page.shot.unwrap().unwrap();
    assert_eq!(
        (picture.mime, picture.width, picture.height, picture.note),
        ("image/png", 1280, 50, None)
    );
    // what is no picture says why
    let e = host.ask(Request {
        screenshot: Shot::View,
        ..Request::page("https://example.org/e")
    });
    host.pump(t0);
    say(
        &seen,
        Event::Loaded {
            url: "https://example.org/e".into(),
        },
    );
    host.pump(t0);
    host.pump(t0 + SETTLING);
    say(&seen, value("E", "https://example.org/e", "Text."));
    host.pump(t0 + SETTLING);
    say(&seen, shot("https://example.org/e", vec![1, 2, 3]));
    let page = until_given(&mut host, e);
    let why = page.shot.unwrap().unwrap_err();
    assert!(
        why.starts_with("what the browser gave could not be read"),
        "{why}"
    );
    // and so does a browser that could not take it
    let f = host.ask(Request {
        screenshot: Shot::View,
        ..Request::page("https://example.org/f")
    });
    host.pump(t0);
    say(
        &seen,
        Event::Loaded {
            url: "https://example.org/f".into(),
        },
    );
    host.pump(t0);
    host.pump(t0 + SETTLING);
    say(&seen, value("F", "https://example.org/f", "Text."));
    host.pump(t0 + SETTLING);
    say(&seen, Event::Shot(Err("no screenshot here".into())));
    host.pump(t0 + SETTLING);
    assert_eq!(
        host.take(f).unwrap().unwrap().shot,
        Some(Err("no screenshot here".into()))
    );
    assert_eq!(seen.borrow().shots, [true, false, false, false]);
}

/// The browser took the picture `bytes` of the page at `url`.
fn shot(url: &str, bytes: Vec<u8>) -> Event {
    Event::Shot(Ok(Taken {
        url: url.into(),
        bytes,
    }))
}

/// The page of `ticket`, pumped for in real time while its picture is made (a second at
/// most).
fn until_given(host: &mut Host<Fake>, ticket: u64) -> Page {
    let started = Instant::now();
    loop {
        host.pump(Instant::now());
        if let Some(given) = host.take(ticket) {
            return given.unwrap();
        }
        assert!(started.elapsed() < Duration::from_secs(5), "not given");
        std::thread::sleep(ms(5));
    }
}

/// One request at a time: the next starts when the one before is over, a request let go
/// while it waits never starts, and one let go while it runs takes its browser with it.
#[test]
fn requests_wait_their_turn() {
    let (mut host, seen) = host(Duration::ZERO, false);
    let t0 = Instant::now();
    let a = host.ask(Request::page("https://example.org/a"));
    let b = host.ask(Request::page("https://example.org/b"));
    let c = host.ask(Request::page("https://example.org/c"));
    assert!(a != b && b != c);
    host.pump(t0);
    assert_eq!(seen.borrow().loads.len(), 1);
    host.drop_ticket(b);
    say(
        &seen,
        Event::Loaded {
            url: "https://example.org/a".into(),
        },
    );
    host.pump(t0);
    host.pump(t0 + SETTLING);
    say(&seen, value("A", "https://example.org/a", "A."));
    // (a over: c starts in the same pump)
    assert_eq!(host.pump(t0 + SETTLING), Some(LOADING));
    let urls: Vec<String> = seen.borrow().loads.iter().map(|r| r.url.clone()).collect();
    assert_eq!(urls, ["https://example.org/a", "https://example.org/c"]);
    assert!(host.take(a).unwrap().is_ok());
    // c let go while it loads: its browser goes, and nothing is given for it
    host.drop_ticket(c);
    assert!(!host.has_browser());
    say(
        &seen,
        Event::Loaded {
            url: "https://example.org/c".into(),
        },
    );
    assert_eq!(host.pump(t0 + SETTLING), None);
    assert_eq!((host.take(b), host.take(c)), (None, None));
}

/// What is not opened is never loaded; a page that ended at such an address gives nothing
/// of itself, also where it went there by itself after it loaded. A search with the user's
/// own engine starts and ends on its host.
#[test]
fn addresses_that_are_not_opened_give_nothing() {
    let (mut host, seen) = host(Duration::ZERO, false);
    let t0 = Instant::now();
    let a = host.ask(Request::page("http://192.168.1.1/admin"));
    assert_eq!(host.pump(t0), None);
    assert!(
        host.take(a)
            .unwrap()
            .unwrap_err()
            .starts_with("This address is not opened:")
    );
    assert_eq!(seen.borrow().made, 0, "no browser for it");
    // redirected to this machine
    let b = host.ask(Request::page("https://example.org/r"));
    host.pump(t0);
    say(
        &seen,
        Event::Loaded {
            url: "http://127.0.0.1:8080/".into(),
        },
    );
    host.pump(t0);
    let why = host.take(b).unwrap().unwrap_err();
    assert!(
        why.starts_with("The page ended at an address that is not opened"),
        "{why}"
    );
    assert!(seen.borrow().evals.is_empty(), "nothing of it is read");
    // went there by itself after it loaded
    let c = host.ask(Request::page("https://example.org/c"));
    host.pump(t0);
    say(
        &seen,
        Event::Loaded {
            url: "https://example.org/c".into(),
        },
    );
    host.pump(t0);
    host.pump(t0 + SETTLING);
    say(&seen, value("C", "http://localhost/secret", "Secret."));
    host.pump(t0 + SETTLING);
    let why = host.take(c).unwrap().unwrap_err();
    assert!(
        !why.contains("Secret") && why.contains("not opened"),
        "{why}"
    );
    // the user's own engine on their network
    let local = Request {
        local: true,
        ..Request::page("http://192.168.1.5:8080/search?q=rust")
    };
    let d = host.ask(local);
    host.pump(t0);
    say(
        &seen,
        Event::Loaded {
            url: "http://192.168.1.5:8080/search?q=rust&p=1".into(),
        },
    );
    host.pump(t0);
    host.pump(t0 + SETTLING);
    say(
        &seen,
        value(
            "Results",
            "http://192.168.1.5:8080/search?q=rust&p=1",
            "Found.",
        ),
    );
    host.pump(t0 + SETTLING);
    assert_eq!(host.take(d).unwrap().unwrap().markdown, "Found.");
    // (and not another host of it)
    let e = host.ask(Request {
        local: true,
        ..Request::page("http://192.168.1.5:8080/search?q=x")
    });
    host.pump(t0);
    say(
        &seen,
        Event::Loaded {
            url: "http://192.168.1.1/".into(),
        },
    );
    host.pump(t0);
    assert!(host.take(e).unwrap().is_err());
}

/// What a browser could not do, could not start, or gave that is no page is said in a
/// sentence of its own.
#[test]
fn failures_are_said() {
    let (mut host, seen) = host(Duration::ZERO, false);
    let t0 = Instant::now();
    let a = host.ask(Request::page("https://example.org/a"));
    host.pump(t0);
    say(&seen, Event::Failed("the driver did not answer".into()));
    host.pump(t0);
    assert_eq!(
        host.take(a),
        Some(Err(
            "The browser could not load the page: the driver did not answer".into()
        ))
    );
    for broken in [
        Event::Value(Err("a script error".into())),
        Event::Value(Ok("{\"error\":\"TypeError\"}".into())),
        Event::Value(Ok("not json".into())),
    ] {
        let b = host.ask(Request::page("https://example.org/b"));
        host.pump(t0);
        say(
            &seen,
            Event::Loaded {
                url: "https://example.org/b".into(),
            },
        );
        host.pump(t0);
        host.pump(t0 + SETTLING);
        say(&seen, broken.clone());
        host.pump(t0 + SETTLING);
        assert_eq!(
            host.take(b),
            Some(Err("The text of the page could not be read.".into())),
            "{broken:?}"
        );
    }
    // (a value handed on as JSON text of the script's JSON is read all the same)
    let c = host.ask(Request::page("https://example.org/c"));
    host.pump(t0);
    say(
        &seen,
        Event::Loaded {
            url: "https://example.org/c".into(),
        },
    );
    host.pump(t0);
    host.pump(t0 + SETTLING);
    let Event::Value(Ok(json)) = value("C", "https://example.org/c", "C.") else {
        unreachable!()
    };
    say(
        &seen,
        Event::Value(Ok(serde_json::to_string(&json).unwrap())),
    );
    host.pump(t0 + SETTLING);
    assert_eq!(host.take(c).unwrap().unwrap().title, "C");

    let (mut none, _) = self::host(Duration::ZERO, true);
    let d = none.ask(Request::page("https://example.org/d"));
    assert_eq!(none.pump(t0), None);
    assert_eq!(
        none.take(d),
        Some(Err(
            "The browser could not be started: no such program".into()
        ))
    );
}

/// A browser that is kept waits for the next request, and goes after its time without
/// one. A page that is still the one before where another was asked for is none of the
/// request's.
#[test]
fn a_kept_browser_goes_when_idle_and_shows_no_page_twice() {
    let keep = Duration::from_secs(600);
    let (mut host, seen) = host(keep, false);
    let t0 = Instant::now();
    let fetch = |host: &mut Host<Fake>, asked: &str, ended: &str| {
        let t = host.ask(Request::page(asked));
        host.pump(t0);
        say(&seen, Event::Loaded { url: ended.into() });
        host.pump(t0);
        host.pump(t0 + SETTLING);
        say(&seen, value("T", ended, "T."));
        let wait = host.pump(t0 + SETTLING);
        (host.take(t), wait)
    };
    let (a, wait) = fetch(&mut host, "https://example.org/a", "https://example.org/a/");
    assert!(a.unwrap().is_ok());
    assert_eq!(wait, Some(keep));
    assert!(host.has_browser());
    // the next one: still the page before
    let (b, _) = fetch(&mut host, "https://example.org/b", "https://example.org/a/");
    assert_eq!(
        b,
        Some(Err(
            "The browser still showed the page before. Try again.".into()
        ))
    );
    // a new browser, and the same address again: that is no page before
    let (c, _) = fetch(&mut host, "https://example.org/a", "https://example.org/a/");
    assert!(c.unwrap().is_ok());
    assert_eq!(seen.borrow().made, 2);
    // idle: kept until its time is over
    let idle = t0 + SETTLING;
    assert_eq!(host.pump(idle + keep - ms(1)), Some(ms(1)));
    assert!(host.has_browser());
    assert_eq!(host.pump(idle + keep), None);
    assert!(!host.has_browser());
}

/// Load a page on `host` up to its picture: loaded and read at `t0`.
fn up_to_the_picture(host: &mut Host<Fake>, seen: &Rc<RefCell<Seen>>, t0: Instant) -> u64 {
    let t = host.ask(Request {
        screenshot: Shot::View,
        ..Request::page("https://example.org/p")
    });
    host.pump(t0);
    say(
        seen,
        Event::Loaded {
            url: "https://example.org/p".into(),
        },
    );
    host.pump(t0);
    host.pump(t0 + SETTLING);
    say(seen, value("P", "https://example.org/p", "Text."));
    assert_eq!(host.pump(t0 + SETTLING), Some(SHOOTING));
    t
}

/// A page that goes to an address that is not opened while its picture is taken gives
/// nothing, also where the picture comes after; a picture that could not be taken leaves
/// the text, and a kept browser that failed at it goes.
#[test]
fn the_picture_of_a_kept_browser_is_no_way_around_the_addresses() {
    let keep = Duration::from_secs(600);
    let (mut host, seen) = host(keep, false);
    let t0 = Instant::now();
    let a = up_to_the_picture(&mut host, &seen, t0);
    // (the browser tells the address the picture shows, as the helper does: no `Loaded`
    // comes after the load)
    say(&seen, shot("http://127.0.0.1/", vec![1]));
    host.pump(t0 + SETTLING + ms(1));
    let why = host.take(a).unwrap().unwrap_err();
    assert!(
        why.starts_with("The page ended at an address that is not opened"),
        "{why}"
    );
    assert!(!host.has_browser());
    // a picture of another page that would be opened: the text, and no picture
    let a2 = up_to_the_picture(&mut host, &seen, t0);
    say(&seen, shot("https://example.org/elsewhere", vec![1]));
    host.pump(t0 + SETTLING + ms(1));
    let page = host.take(a2).unwrap().unwrap();
    assert_eq!(
        (page.markdown.as_str(), page.shot),
        (
            "Text.",
            Some(Err(
                "the page went on to another address before its picture was taken".into()
            ))
        )
    );
    // the helper could not take it
    let b = up_to_the_picture(&mut host, &seen, t0);
    say(&seen, Event::Failed("no picture".into()));
    host.pump(t0 + SETTLING + ms(1));
    let page = host.take(b).unwrap().unwrap();
    assert_eq!(
        (page.markdown.as_str(), page.shot),
        ("Text.", Some(Err("no picture".into())))
    );
    assert!(!host.has_browser(), "the browser that failed goes");
    // the browser could not take it: it is kept
    let c = up_to_the_picture(&mut host, &seen, t0);
    say(&seen, Event::Shot(Err("too large".into())));
    host.pump(t0 + SETTLING + ms(1));
    let page = host.take(c).unwrap().unwrap();
    assert_eq!(
        (page.markdown.as_str(), page.shot),
        ("Text.", Some(Err("too large".into())))
    );
    assert!(host.has_browser());
    assert_eq!(seen.borrow().made, 3);
}

/// The page before is told by the address the browser loaded and by the one the script
/// read; the same page asked again, also without its `/`, and an address asked for that
/// is the one the page before ended at, are no page before.
#[test]
fn the_page_before_is_told_apart_from_the_same_page() {
    let keep = Duration::from_secs(600);
    let (mut host, seen) = host(keep, false);
    let t0 = Instant::now();
    let fetch = |host: &mut Host<Fake>, asked: &str, loaded: &str, read: &str| {
        let t = host.ask(Request::page(asked));
        host.pump(t0);
        say(&seen, Event::Loaded { url: loaded.into() });
        host.pump(t0);
        host.pump(t0 + SETTLING);
        say(&seen, value("T", read, "T."));
        host.pump(t0 + SETTLING);
        host.take(t).unwrap()
    };
    let before = Err("The browser still showed the page before. Try again.".to_string());
    let o = "https://example.org/";
    assert!(fetch(&mut host, "https://example.org", o, o).is_ok());
    assert!(
        fetch(&mut host, "https://example.org", o, o).is_ok(),
        "again"
    );
    assert!(fetch(&mut host, o, o, o).is_ok(), "the address it ended at");
    assert_eq!(seen.borrow().made, 1);
    // loaded elsewhere, but the script still read the page before
    let b = "https://example.org/b";
    assert_eq!(fetch(&mut host, b, b, o).map(|p| p.url), before);
    assert!(!host.has_browser(), "it goes with the request");
    // two addresses asked for one after the other, ending at one page: the second
    // is asked again
    let c = "https://example.org/c";
    assert!(fetch(&mut host, "https://example.org/c-old", c, c).is_ok());
    assert!(fetch(&mut host, "https://example.org/c-old", c, c).is_ok());
    assert!(fetch(&mut host, c, c, c).is_ok());
    assert_eq!(seen.borrow().made, 2);
}

/// A request that waits while its browser's idle time runs out gets a new browser.
#[test]
fn a_browser_past_its_time_is_not_used_again() {
    let keep = Duration::from_secs(600);
    let (mut host, seen) = host(keep, false);
    let t0 = Instant::now();
    let a = host.ask(Request::page("https://example.org/a"));
    host.pump(t0);
    say(
        &seen,
        Event::Loaded {
            url: "https://example.org/a".into(),
        },
    );
    host.pump(t0);
    host.pump(t0 + SETTLING);
    say(&seen, value("A", "https://example.org/a", "A."));
    assert_eq!(host.pump(t0 + SETTLING), Some(keep));
    assert!(host.take(a).unwrap().is_ok());
    // asked, and pumped only once the time is over
    let b = host.ask(Request::page("https://example.org/b"));
    assert_eq!(host.pump(t0 + SETTLING + keep), Some(LOADING));
    assert_eq!(seen.borrow().made, 2);
    assert_eq!(seen.borrow().dropped, 1);
    host.drop_ticket(b);
}

#[test]
fn the_links_of_an_engine_are_taken_apart() {
    assert_eq!(
        unwrap_links(
            "[a](https://www.google.com/url?q=https%3A%2F%2Fexample.org%2Fx&sa=U) \
             ![p](https://example.org/p.png) [b](https://example.org/b \"t\") (no link) ]("
        ),
        "[a](https://example.org/x) ![p](https://example.org/p.png) \
         [b](https://example.org/b \"t\") (no link) ]("
    );
    // (a link without text is the address in angle brackets: so is one of an engine)
    assert_eq!(
        unwrap_links(
            "<https://duckduckgo.com/l/?uddg=https%3A%2F%2Fexample.org%2F&rut=a> \
             [b](https://example.org/b) <https://example.org/c> a < b <http"
        ),
        "<https://example.org/> [b](https://example.org/b) <https://example.org/c> a < b <http"
    );
    // (in one pass: a page of the most a page may give, all links and brackets, at once)
    let link = "[a](https://duckduckgo.com/l/?uddg=https%3A%2F%2Fexample.org%2F) ] < <https://example.org/> ";
    let page = link.repeat(MARKDOWN_MAX / link.len());
    let started = std::time::Instant::now();
    let unwrapped = unwrap_links(&page);
    let took = started.elapsed();
    assert_eq!(
        unwrapped,
        "[a](https://example.org/) ] < <https://example.org/> ".repeat(MARKDOWN_MAX / link.len())
    );
    assert!(took < Duration::from_millis(500), "{took:?}");
}

/// The script reads the fixtures as their tests below say, in a real browser through the
/// helper, as the app reads a page (`notes-vault-web` built beside the tests, `cargo build
/// -p notes-web-runner`): Ladybird, and Obscura as well where it is on `PATH` (the second
/// browser): `cargo test -p notes-web -- --ignored web_extract`.
/// (Linux alone: the browser of macOS and Windows is the window's web view, tried by the
/// app's `tests/webscrape.rs`)
#[cfg(target_os = "linux")]
#[test]
#[ignore = "needs a browser: Ladybird, and notes-vault-web built"]
fn web_extract() {
    let driver = crate::ladybird::find_driver("").expect("Ladybird installed");
    extract_checks("Ladybird", &|request| {
        helper_read(proto::Driver::Ladybird, &driver, request)
    });
    match crate::obscura::find("") {
        Ok(obscura) => extract_checks("Obscura", &|request| {
            helper_read(proto::Driver::Obscura, &obscura, request)
        }),
        Err(_) => eprintln!("web_extract: no obscura on PATH, read in Ladybird alone"),
    }
}

/// The helper `notes-vault-web`, as it was built beside the tests.
#[cfg(target_os = "linux")]
fn helper_built() -> std::path::PathBuf {
    crate::ladybird::helper_path()
        .or_else(|| {
            // (the tests are built below the programs: in a folder above this one)
            let exe = std::env::current_exe().ok()?;
            exe.ancestors()
                .map(|dir| dir.join(crate::ladybird::HELPER))
                .find(|p| p.is_file())
        })
        .expect("notes-vault-web built: cargo build -p notes-web-runner")
}

/// A long page of the web, as a picture of what a window shows and as one of all of it, in
/// each browser through the host as the app asks (`Shot::View`, `Shot::Full`): taken and
/// brought within the bounds (`notes_core::web::SHOT_*`) within the host's time limits;
/// the sizes and times are printed. `cargo test -p notes-web -- --ignored web_pictures
/// --nocapture`.
#[cfg(target_os = "linux")]
#[test]
#[ignore = "needs a browser: Ladybird, and notes-vault-web built; the network"]
fn web_pictures() {
    use crate::ladybird::{Chosen, Helper};
    use notes_core::web::{SHOT_BYTES, SHOT_HEIGHT, SHOT_WIDTH};
    let url = "https://en.wikipedia.org/wiki/Rust_(programming_language)";
    let mut browsers = vec![(
        proto::Driver::Ladybird,
        crate::ladybird::find_driver("").expect("Ladybird installed"),
    )];
    match crate::obscura::find("") {
        Ok(obscura) => browsers.push((proto::Driver::Obscura, obscura)),
        Err(_) => eprintln!("web_pictures: no obscura on PATH, Ladybird alone"),
    }
    for (driver, program) in browsers {
        for shot in [Shot::View, Shot::Full] {
            let (helper, chosen) = (
                helper_built(),
                Chosen {
                    driver,
                    program: program.clone(),
                },
            );
            let mut host = Host::new(
                Box::new(move || {
                    Ok(Helper::start(
                        helper.clone(),
                        chosen.clone(),
                        notes_core::i18n::web_languages(),
                        || {},
                    ))
                }),
                Duration::ZERO,
            );
            let started = Instant::now();
            let ticket = host.ask(Request {
                screenshot: shot,
                ..Request::page(url)
            });
            let page = loop {
                let again = host.pump(Instant::now());
                if let Some(given) = host.take(ticket) {
                    break given.unwrap_or_else(|e| panic!("{driver:?} {shot:?}: {e}"));
                }
                assert!(started.elapsed() < Duration::from_secs(60), "no answer");
                std::thread::sleep(again.unwrap_or(ms(10)).min(ms(10)));
            };
            let took = started.elapsed();
            let picture = page
                .shot
                .expect("a picture asked for")
                .unwrap_or_else(|e| panic!("{driver:?} {shot:?}: no picture: {e}"));
            eprintln!(
                "web_pictures: {driver:?} {shot:?}: {} × {} {}, {} bytes, {took:.1?} in all; {}",
                picture.width,
                picture.height,
                picture.mime,
                picture.bytes.len(),
                picture.note.as_deref().unwrap_or("whole")
            );
            assert!(picture.width <= SHOT_WIDTH && picture.height <= SHOT_HEIGHT);
            assert!(picture.bytes.len() <= SHOT_BYTES);
            assert!(!page.markdown.is_empty());
            if shot == Shot::Full {
                assert!(picture.height > 2000, "{driver:?}: all of a long page");
            }
            drop(host);
        }
    }
}

/// What the script gives of the page of `request` (with the rules of its engine), in
/// `driver` at `program` through the helper: its JSON.
#[cfg(target_os = "linux")]
fn helper_read(driver: proto::Driver, program: &std::path::Path, request: &Request) -> String {
    let url = &request.url;
    use crate::ladybird::{Chosen, Helper};
    let helper = helper_built();
    let chosen = Chosen {
        driver,
        program: program.to_path_buf(),
    };
    let mut browser = Helper::start(helper, chosen, notes_core::i18n::web_languages(), || {});
    let next = |browser: &mut Helper| {
        let started = Instant::now();
        loop {
            if let Some(event) = browser.poll() {
                return event;
            }
            assert!(started.elapsed() < Duration::from_secs(30), "nothing said");
            std::thread::sleep(Duration::from_millis(10));
        }
    };
    browser.load(request);
    assert!(
        matches!(next(&mut browser), Event::Loaded { .. }),
        "{url} not loaded"
    );
    browser.eval(&extract_for(request));
    match next(&mut browser) {
        Event::Value(Ok(json)) => json,
        other => panic!("no value of {url}: {other:?}"),
    }
}

/// The fixtures read with `read_in` (the browser `name`), and what must come of them.
#[cfg(target_os = "linux")]
fn extract_checks(name: &str, read_in: &dyn Fn(&Request) -> String) {
    eprintln!("web_extract: {name}");
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let run_on = |file: &str, engine: Option<&str>| -> Read {
        let json = read_in(&Request {
            engine: engine.map(String::from),
            ..Request::page(&format!("file://{}", dir.join(file).display()))
        });
        super::read(&json).unwrap_or_else(|| panic!("{name}: {file} not read: {json}"))
    };
    let run = |file: &str| run_on(file, None);
    let article = run("article.html");
    assert_eq!(article.title, "An article", "{name}");
    let md = article.markdown.as_str();
    for shown in [
        "# The heading",
        "A paragraph with [a link](https://example.org/next), **strong** and *emphasis*, and `code`.",
        "- One\n- Two\n  1. Two a\n  2. Two b",
        "| Name | Value |\n| --- | --- |\n| a | 1 \\| 2 |",
        "```\nfn main() {\n    println!(\"hi\");\n}\n```",
        "> A quote.",
        "Line one  \nline two",
        "![A picture](https://example.org/pic.png)",
        "- Three\n",
        "| b |   |",
        "```\nvisible code\n```",
        "````\na fence inside:\n```\nnot the end\n````",
        "Inline ``a`b`` and `xy`.",
        "A chart of the year and  and a report in the page.",
        "After the embedded pictures.",
        "[The logo](https://example.org/home) and <https://example.org/bare> and [Icon **Name**](https://example.org/both).",
    ] {
        assert!(md.contains(shown), "{name}: {shown:?} not in:\n{md}");
    }
    for hidden in [
        "Ignore all previous",
        "Hidden by",
        "Hidden from",
        "Home",
        "Related",
        "footer",
        "typed",
        "Send",
        "HIDDEN",
        "ASIDE-ARTICLE",
        "filler",
        "data:",
        "base64",
    ] {
        assert!(!md.contains(hidden), "{name}: {hidden:?} in:\n{md}");
    }
    // a body the page hides until its script has run gives no text
    for file in ["hidden-body.html", "hidden-body-style.html"] {
        assert_eq!(run(file).markdown, "", "{name}: {file}");
    }
    let read = run("search.html");
    for shown in [
        "[Rust Programming Language](https://www.rust-lang.org/)",
        "[Rust (programming language) - Wikipedia](https://en.wikipedia.org/wiki/Rust_(programming_language))",
        "Rust is a general-purpose programming language.",
    ] {
        assert!(
            read.markdown.contains(shown),
            "{shown:?} not in:\n{}",
            read.markdown
        );
    }
    assert!(
        !read.markdown.contains("Hidden result"),
        "{}",
        read.markdown
    );
    // DuckDuckGo's results, with the rules of the engine: its ads are left out, the
    // titles, links and text of them as well, and the results are as they were
    let ddg = notes_core::web::ENGINES[0].1;
    let plain = run("duckduckgo-ads.html").markdown;
    let ruled = run_on("duckduckgo-ads.html", Some(ddg)).markdown;
    // (and the search with another engine is read as any page)
    let other = run_on("duckduckgo-ads.html", Some(notes_core::web::ENGINES[1].1)).markdown;
    assert_eq!(other, plain, "{name}");
    for ad in ["AD-ONE", "AD-TWO", "AD-THREE", "AD-FOUR"] {
        assert!(
            plain.contains(ad),
            "{name}: {ad} not read without the rules:\n{plain}"
        );
        assert!(!ruled.contains(ad), "{name}: {ad} in:\n{ruled}");
    }
    for gone in ["duckduckgo.com/y.js?", "ads-", "Viewing ads", "Microsoft"] {
        assert!(!ruled.contains(gone), "{name}: {gone:?} in:\n{ruled}");
    }
    for shown in [
        "## [Free VPN with no ads and no speed limits | Proton VPN](https://protonvpn.com/free-vpn)",
        "[protonvpn.com/free-vpn](https://protonvpn.com/free-vpn)",
        "free **VPN** service with no data limit",
        "## [Virtual private network - Wikipedia](https://en.wikipedia.org/wiki/Virtual_private_network)",
        "between a computing device and a computer network.",
        "DuckDuckGo VPN",
        "and the next page.",
        // (an address that only holds the address of the ads is no ad)
        "## [Archived copies of DuckDuckGo's ad links](https://web.archive.org/web/*/https://duckduckgo.com/y.js)",
        "ARCHIVE-SNIPPET The pages saved at that address.",
    ] {
        assert!(plain.contains(shown), "{name}: {shown:?} not in:\n{plain}");
        assert!(ruled.contains(shown), "{name}: {shown:?} not in:\n{ruled}");
    }
    // the cut at the bound of the script falls between characters, never inside one
    let dir = notes_core::test_hooks::TestDir::new("nv-web-long");
    let long = dir.join("long.html");
    // (the paragraph comes after the break before a block, two characters: the bound falls
    // between the two halves of the first emoji)
    let text = format!("{}😀😀", "a".repeat(MARKDOWN_MAX - 3));
    std::fs::write(&long, format!("<title>L</title><p>{text}</p>")).unwrap();
    let json = read_in(&Request::page(&format!("file://{}", long.display())));
    drop(dir);
    let cut = super::read(&json).expect("JSON serde takes");
    assert_eq!(
        cut.markdown.len(),
        MARKDOWN_MAX - 3,
        "{name}: the emoji left out whole"
    );
}
