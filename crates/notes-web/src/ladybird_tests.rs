//! The browser on Linux against a fake helper: a shell script that answers the lines as
//! `notes-vault-web` does and writes what it was told into a log. No Ladybird.
use super::*;
use notes_core::web::{Host as _, Request};
use std::sync::atomic::{AtomicUsize, Ordering};

/// How long a test waits for anything, before it fails.
const WAIT: Duration = Duration::from_secs(10);

static WOKEN: AtomicUsize = AtomicUsize::new(0);

fn wake() {
    WOKEN.fetch_add(1, Ordering::Relaxed);
}

/// A folder of the test's own, empty; gone again at its end.
fn test_dir(name: &str) -> notes_core::test_hooks::TestDir {
    notes_core::test_hooks::TestDir::new(&format!("nv-web-lb-{name}"))
}

/// Ladybird's driver at `at`, chosen.
fn lb(at: &str) -> Chosen {
    Chosen {
        driver: Driver::Ladybird,
        program: PathBuf::from(at),
    }
}

/// A program at `dir/name` that runs `script` (sh).
fn program(dir: &Path, name: &str, script: &str) -> PathBuf {
    notes_core::test_hooks::program(&dir.join(name), script)
}

/// A fake helper that answers each message as the real one does, logs each line it is
/// told and its own end, and then does `after` (nothing: it ends).
fn helper(dir: &Path, after: &str) -> PathBuf {
    let log = dir.join("log");
    program(
        dir,
        "notes-vault-web",
        &format!(
            r#"echo "pid $$" >> '{log}'
while IFS= read -r line; do
  printf '%s\n' "$line" >> '{log}'
  case "$line" in
    *'"load"'*) echo '{{"loaded":{{"url":"https://example.org/x"}}}}' ;;
    *'"eval"'*) echo '{{"value":{{"json":"{{\"title\":\"T\",\"url\":\"https://example.org/x\",\"markdown\":\"Hi.\"}}"}}}}' ;;
    *'"shoot"'*) echo '{{"shot":{{"png":"iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGP4z8AAAAMBAQDJ/pLvAAAAAElFTkSuQmCC","url":"https://example.org/x"}}}}' ;;
  esac
done
echo ended >> '{log}'
{after}"#,
            log = log.display()
        ),
    )
}

/// The answer to `ticket` of `host`, pumped as a frontend does (when woken, and when it
/// said), within `WAIT`.
fn answer(
    host: &mut dyn notes_core::web::Host,
    ticket: u64,
) -> Result<notes_core::web::Page, String> {
    let started = Instant::now();
    loop {
        let again = host.pump(Instant::now());
        if let Some(answer) = host.take(ticket) {
            return answer;
        }
        assert!(started.elapsed() < WAIT, "no answer in time");
        std::thread::sleep(
            again
                .unwrap_or(Duration::from_millis(10))
                .min(Duration::from_millis(10)),
        );
    }
}

fn log(dir: &Path) -> String {
    std::fs::read_to_string(dir.join("log")).unwrap_or_default()
}

/// Whether `pid` is a process that is not over.
fn alive(pid: i32) -> bool {
    std::fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|stat| {
        stat.rfind(')')
            .and_then(|at| stat[at + 1..].split_whitespace().next())
            .is_some_and(|state| state != "Z" && state != "X")
    })
}

/// Whether `done` comes true within `WAIT`.
fn until(done: impl Fn() -> bool) -> bool {
    let started = Instant::now();
    while !done() {
        if started.elapsed() >= WAIT {
            return false;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    true
}

/// The pid the fake helper logged.
fn pid(dir: &Path) -> i32 {
    assert!(until(|| log(dir).contains("pid ")));
    log(dir)
        .lines()
        .find_map(|l| l.strip_prefix("pid "))
        .and_then(|p| p.trim().parse().ok())
        .unwrap()
}

/// A request through the host on the helper: `Start` with the driver, then the steps of
/// the request, each answered; the frontend woken for each answer; the helper's stdin
/// closed once the page is given, and the helper gone.
#[test]
fn a_request_is_one_helper_told_each_step() {
    let dir = test_dir("steps");
    let helper = helper(&dir, "");
    let driver = PathBuf::from("/opt/x/ladybird-driver");
    let (h, d) = (helper.clone(), driver.clone());
    let mut host = Host::new(
        Box::new(move || {
            Ok(Helper::start(
                h.clone(),
                Chosen {
                    driver: Driver::Ladybird,
                    program: d.clone(),
                },
                vec!["de-DE".into(), "de".into(), "en".into()],
                wake,
            ))
        }),
        Duration::ZERO,
    );
    let woken = WOKEN.load(Ordering::Relaxed);
    let ticket = host.ask(Request {
        screenshot: notes_core::web::Shot::View,
        ..Request::page("https://example.org/x")
    });
    let page = answer(&mut host, ticket).unwrap();
    assert_eq!((page.title.as_str(), page.markdown.as_str()), ("T", "Hi."));
    // (a green pixel, the size it came in)
    let shot = page.shot.unwrap().unwrap();
    assert_eq!((shot.mime, shot.width, shot.height), ("image/png", 1, 1));
    assert!(WOKEN.load(Ordering::Relaxed) > woken);
    let pid = pid(&dir);
    assert!(until(|| log(&dir).contains("ended")), "{}", log(&dir));
    assert!(until(|| !alive(pid)), "the helper is gone");
    let told: Vec<String> = log(&dir)
        .lines()
        .filter(|l| l.starts_with('{'))
        .map(String::from)
        .collect();
    assert_eq!(told.len(), 4, "{told:?}");
    assert_eq!(
        proto::parse::<ToHelper>(&told[0]),
        Some(ToHelper::Start {
            driver: Driver::Ladybird,
            program: driver.display().to_string(),
            width: WIDTH,
            height: HEIGHT,
            script: None,
            shot: None,
            languages: vec!["de-DE".into(), "de".into(), "en".into()],
        })
    );
    assert_eq!(
        proto::parse::<ToHelper>(&told[1]),
        Some(ToHelper::Load {
            url: "https://example.org/x".into(),
            local: false
        })
    );
    assert_eq!(
        proto::parse::<ToHelper>(&told[2]),
        Some(ToHelper::Eval {
            script: crate::extract_call()
        })
    );
    assert_eq!(
        proto::parse::<ToHelper>(&told[3]),
        Some(ToHelper::Shoot { whole: false })
    );
}

/// A helper that does not end when its stdin is closed is killed a second after; one that
/// ends without an answer, or is not there, costs the request, said in a sentence.
#[test]
fn a_helper_that_stays_is_killed_and_one_that_fails_is_said() {
    // stays: let go while it loads (the request given up)
    let dir = test_dir("stays");
    let stays = program(
        &dir,
        "notes-vault-web",
        &format!(
            "echo \"pid $$\" >> '{}'\nwhile IFS= read -r line; do :; done\nexec sleep 30",
            dir.join("log").display()
        ),
    );
    let mut browser = Helper::start(stays, lb("/x/ladybird-driver"), vec![], wake);
    browser.load(&Request::page("https://example.org/"));
    let pid = pid(&dir);
    let dropped = Instant::now();
    drop(browser);
    assert!(until(|| !alive(pid)), "killed");
    let took = dropped.elapsed();
    assert!(took >= GONE_WAIT && took < GONE_WAIT * 3, "{took:?}");
    // ends without an answer
    let ends = program(&dir, "ends", "read -r line\nread -r line\nexit 3");
    let mut browser = Helper::start(ends, lb("/x/ladybird-driver"), vec![], wake);
    browser.load(&Request::page("https://example.org/"));
    let event = next(&mut browser);
    assert_eq!(
        event,
        Event::Failed("The helper ended without an answer.".into())
    );
    // says what it should not
    let babbles = program(&dir, "babbles", "read -r line\nread -r line\necho hello");
    let mut browser = Helper::start(babbles, lb("/x/ladybird-driver"), vec![], wake);
    browser.load(&Request::page("https://example.org/"));
    assert_eq!(
        next(&mut browser),
        Event::Failed("The helper said what it should not: hello".into())
    );
    // not there
    let mut browser = Helper::start(dir.join("none"), lb("/x/ladybird-driver"), vec![], wake);
    let Event::Failed(why) = next(&mut browser) else {
        panic!("no failure")
    };
    assert!(
        why.starts_with("The helper notes-vault-web could not be started:"),
        "{why}"
    );
}

/// The next thing `browser` says, within `WAIT`.
fn next(browser: &mut Helper) -> Event {
    let started = Instant::now();
    loop {
        if let Some(event) = browser.poll() {
            return event;
        }
        assert!(started.elapsed() < WAIT, "nothing said");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// The driver is found where the setting names it — itself, its folder, or a program
/// beside it through a link — else on `PATH`, else beside the `ladybird` on `PATH`; where
/// it is not, why.
#[test]
fn the_driver_is_found_as_the_setting_and_path_say() {
    let dir = test_dir("find");
    let bin = dir.join("opt/ladybird/bin");
    std::fs::create_dir_all(&bin).unwrap();
    let driver = program(&bin, DRIVER, "");
    let ladybird = program(&bin, "ladybird", "");
    let usr = dir.join("usr/bin");
    std::fs::create_dir_all(&usr).unwrap();
    std::os::unix::fs::symlink(&ladybird, usr.join("ladybird")).unwrap();
    let empty = dir.join("empty");
    std::fs::create_dir_all(&empty).unwrap();
    let not_runnable = dir.join("plain");
    std::fs::create_dir_all(&not_runnable).unwrap();
    std::fs::write(not_runnable.join(DRIVER), "").unwrap();
    let path = |dirs: &[&Path]| std::env::join_paths(dirs).unwrap();
    let none = path(&[&empty]);
    // the setting
    for at in [&driver, &bin, &ladybird, &usr.join("ladybird")] {
        assert_eq!(
            find_on(&format!(" {} ", at.display()), &none),
            Ok(driver.clone()),
            "{at:?}"
        );
    }
    for at in [&empty, &dir.join("gone"), &not_runnable] {
        assert_eq!(
            find_on(&at.display().to_string(), &path(&[&bin])),
            Err(notes_core::web::NO_LADYBIRD_AT),
            "{at:?}"
        );
    }
    // a path that is not absolute is made one: what is started is what was checked
    let cwd = std::env::current_dir().unwrap();
    let up = "../".repeat(cwd.components().count() - 1);
    let relative = format!("{up}{}", driver.strip_prefix("/").unwrap().display());
    for (at, dirs) in [
        (relative.clone(), none.clone()),
        (
            String::new(),
            path(&[Path::new(&relative).parent().unwrap()]),
        ),
    ] {
        let found = find_on(&at, &dirs).unwrap();
        assert!(found.is_absolute(), "{found:?}");
        assert_eq!(
            std::fs::canonicalize(&found).unwrap(),
            std::fs::canonicalize(&driver).unwrap()
        );
    }
    // by itself: on PATH, beside `ladybird` on PATH (through its link), else none
    assert_eq!(find_on("", &path(&[&empty, &bin])), Ok(driver.clone()));
    assert_eq!(find_on("", &path(&[&empty, &usr])), Ok(driver.clone()));
    assert_eq!(
        find_on("", &path(&[&empty, &not_runnable])),
        Err(notes_core::web::NO_LADYBIRD)
    );
}

/// The core is given the host where all is found, none and why where not; a host there is
/// is kept where the setting changes — with what waits in it, which the next browser
/// loads — and its browsers are those of the new setting.
#[test]
fn the_host_is_put_in_place_and_kept() {
    let dir = test_dir("put");
    let helper = helper(&dir, "");
    let mut core = Core::default();
    core.wake = wake;
    put(&mut core, Err(notes_core::web::NO_HELPER));
    assert!(core.web.is_none());
    assert_eq!(core.web_why, notes_core::web::NO_HELPER);
    put(&mut core, Ok((dir.join("gone"), lb("/x/ladybird-driver"))));
    let web = core.web.as_mut().expect("a host");
    let ticket = web.ask(Request::page("https://example.org/x"));
    // (the setting changes before the request is started: the new helper loads it)
    put(&mut core, Ok((helper, lb("/y/ladybird-driver"))));
    let web = core.web.as_mut().expect("the host, kept");
    assert_eq!(answer(&mut **web, ticket).unwrap().markdown, "Hi.");
    assert!(log(&dir).contains("/y/ladybird-driver"), "{}", log(&dir));
    // (in the app's language as it is at the start: German now)
    notes_core::i18n::set_lang(1);
    let ticket = core
        .web
        .as_mut()
        .unwrap()
        .ask(Request::page("https://example.org/x"));
    assert_eq!(
        answer(&mut **core.web.as_mut().unwrap(), ticket)
            .unwrap()
            .markdown,
        "Hi."
    );
    let starts: Vec<_> = log(&dir)
        .lines()
        .filter_map(proto::parse::<ToHelper>)
        .filter_map(|told| match told {
            ToHelper::Start { languages, .. } => Some(languages),
            _ => None,
        })
        .collect();
    assert_eq!(
        starts,
        [
            notes_core::i18n::WEB_LANGUAGES[0],
            notes_core::i18n::WEB_LANGUAGES[1]
        ]
        .map(|tags| tags.iter().map(|t| t.to_string()).collect::<Vec<_>>())
    );
    notes_core::i18n::set_lang(0);
    put(&mut core, Err(notes_core::web::NO_LADYBIRD_AT));
    assert!(core.web.is_none());
    assert_eq!(core.web_why, notes_core::web::NO_LADYBIRD_AT);
}

/// Obscura is told at its start what the request will read (the script, with the rules of
/// its engine where it has any) and the picture it wants, as the first request has them;
/// a search with the user's own engine is said to be one.
#[test]
fn obscura_is_told_what_to_read_at_its_start() {
    let ddg = Some(notes_core::web::ENGINES[0].1.to_string());
    for (shot, wanted, engine) in [
        (notes_core::web::Shot::None, None, None),
        (notes_core::web::Shot::View, Some(false), None),
        (notes_core::web::Shot::Full, Some(true), ddg),
    ] {
        let dir = test_dir("obscura-start");
        let helper = helper(&dir, "");
        let mut host = Host::new(
            Box::new(move || {
                Ok(Helper::start(
                    helper.clone(),
                    Chosen {
                        driver: Driver::Obscura,
                        program: PathBuf::from("/x/obscura"),
                    },
                    vec!["en-US".into()],
                    wake,
                ))
            }),
            Duration::ZERO,
        );
        let request = Request {
            screenshot: shot,
            local: true,
            engine,
            ..Request::page("http://192.168.1.2/search?q=x")
        };
        let script = crate::extract_for(&request);
        assert_eq!(
            script == crate::extract_call(),
            request.engine.is_none(),
            "{shot:?}"
        );
        let ticket = host.ask(request);
        // (the fake helper's page is at another host: refused for a local search, which is
        // all the same here)
        let _ = answer(&mut host, ticket);
        let told: Vec<ToHelper> = log(&dir)
            .lines()
            .filter_map(proto::parse::<ToHelper>)
            .collect();
        assert_eq!(
            told.first(),
            Some(&ToHelper::Start {
                driver: Driver::Obscura,
                program: "/x/obscura".into(),
                width: WIDTH,
                height: HEIGHT,
                script: Some(script),
                shot: wanted,
                languages: vec!["en-US".into()],
            }),
            "{shot:?}"
        );
        assert_eq!(
            told.get(1),
            Some(&ToHelper::Load {
                url: "http://192.168.1.2/search?q=x".into(),
                local: true
            })
        );
    }
}

/// Ladybird where both are found, Obscura where the settings pick it; the one found alone
/// either way; where neither is, why — the place the settings name that holds none, the
/// one they pick first.
#[test]
fn the_browser_is_chosen_by_the_settings_and_what_is_found() {
    let dir = test_dir("choose");
    let bin = dir.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let driver = program(&bin, DRIVER, "");
    let obscura = program(&bin, crate::obscura::PROGRAM, "");
    let empty = dir.join("empty");
    std::fs::create_dir_all(&empty).unwrap();
    let gone = dir.join("gone").display().to_string();
    let on_path = std::env::join_paths([&bin]).unwrap();
    let none = std::env::join_paths([&empty]).unwrap();
    let lb = Chosen {
        driver: Driver::Ladybird,
        program: driver.clone(),
    };
    let ob = Chosen {
        driver: Driver::Obscura,
        program: obscura.clone(),
    };
    let settings = |ladybird: &str, obscura: &str, first: WebBrowser| {
        let mut s = Settings::default();
        (s.web_ladybird, s.web_obscura, s.web_browser) = (ladybird.into(), obscura.into(), first);
        s
    };
    use WebBrowser::{Ladybird as L, Obscura as O};
    let lb_at = driver.display().to_string();
    let ob_at = obscura.display().to_string();
    for (s, path, chosen) in [
        // both found
        (settings("", "", L), &on_path, Ok(lb.clone())),
        (settings("", "", O), &on_path, Ok(ob.clone())),
        (settings(&lb_at, &ob_at, L), &none, Ok(lb.clone())),
        (settings(&lb_at, &ob_at, O), &none, Ok(ob.clone())),
        // one alone
        (settings(&lb_at, "", O), &none, Ok(lb.clone())),
        (settings(&gone, &ob_at, L), &none, Ok(ob.clone())),
        (settings("", &gone, O), &on_path, Ok(lb.clone())),
        // neither
        (settings("", "", L), &none, Err(notes_core::web::NO_BROWSER)),
        (
            settings(&gone, &gone, L),
            &none,
            Err(notes_core::web::NO_LADYBIRD_AT),
        ),
        (
            settings(&gone, &gone, O),
            &none,
            Err(notes_core::web::NO_OBSCURA_AT),
        ),
        (
            settings("", &gone, L),
            &none,
            Err(notes_core::web::NO_OBSCURA_AT),
        ),
    ] {
        let named = (&s.web_ladybird, &s.web_obscura, s.web_browser);
        assert_eq!(choose_on(&s, path), chosen, "{named:?}");
    }
    // where one alone is installed, the line of the other's setting says that one is not
    // found, not that neither is
    let only = |name: &str| {
        let dir = dir.join(format!("only-{name}"));
        std::fs::create_dir_all(&dir).unwrap();
        program(&dir, name, "");
        std::env::join_paths([&dir]).unwrap()
    };
    let only_ladybird = only(DRIVER);
    let only_obscura = only(crate::obscura::PROGRAM);
    assert_eq!(
        crate::obscura::find_on("", &only_ladybird),
        Err(notes_core::web::NO_OBSCURA)
    );
    assert_eq!(
        find_on("", &only_obscura),
        Err(notes_core::web::NO_LADYBIRD)
    );
    // the line of the one in use names it, where it is, and Obscura's version
    let obscura = program(&dir, "obscura-v", "echo obscura 0.2.9");
    let described = Chosen {
        driver: Driver::Obscura,
        program: obscura.clone(),
    }
    .describe();
    assert_eq!(described, format!("Obscura 0.2.9 · {}", obscura.display()));
    assert_eq!(lb.describe(), format!("Ladybird · {}", driver.display()));
}

/// What the settings show and what the requests use come of one look: a browser installed
/// while the app runs, or a setting changed, is in both after the next look, and the row
/// of each browser says what was found of it.
#[test]
fn a_look_gives_the_host_and_what_the_settings_show_together() {
    let dir = test_dir("look");
    let helper = helper(&dir, "");
    let (lb_dir, ob_dir) = (dir.join("lb"), dir.join("ob"));
    std::fs::create_dir_all(&lb_dir).unwrap();
    std::fs::create_dir_all(&ob_dir).unwrap();
    let mut core = Core::default();
    core.wake = wake;
    core.stored.web_ladybird = lb_dir.display().to_string();
    core.stored.web_obscura = ob_dir.display().to_string();
    // neither there
    let rows = look_again_with(&mut core, Some(helper.clone()));
    assert!(core.web.is_none());
    assert_eq!(core.web_why, notes_core::web::NO_LADYBIRD_AT);
    assert_eq!(rows.in_use, Err(notes_core::web::NO_LADYBIRD_AT));
    assert_eq!(rows.ladybird, Err(notes_core::web::NO_LADYBIRD_AT));
    assert_eq!(rows.obscura, Err(notes_core::web::NO_OBSCURA_AT));
    // Obscura installed while the app runs: the next look has it, in the host and the rows
    let obscura = program(&ob_dir, crate::obscura::PROGRAM, "echo obscura 0.2.9");
    let rows = look_again_with(&mut core, Some(helper.clone()));
    assert_eq!(
        rows.in_use,
        Ok(format!("Obscura 0.2.9 · {}", obscura.display()))
    );
    assert_eq!(rows.obscura, Ok((obscura.clone(), Some("0.2.9".into()))));
    assert_eq!(rows.ladybird, Err(notes_core::web::NO_LADYBIRD_AT));
    let driver_of = |core: &mut Core| {
        let web = core.web.as_mut().expect("a host");
        let ticket = web.ask(Request::page("https://example.org/x"));
        let _ = answer(&mut **web, ticket);
        log(&dir)
            .lines()
            .rev()
            .filter_map(proto::parse::<ToHelper>)
            .find_map(|told| match told {
                ToHelper::Start { driver, .. } => Some(driver),
                _ => None,
            })
    };
    assert_eq!(driver_of(&mut core), Some(Driver::Obscura));
    // then Ladybird: used first, as the settings pick it
    let driver = program(&lb_dir, DRIVER, "");
    let rows = look_again_with(&mut core, Some(helper.clone()));
    assert_eq!(rows.in_use, Ok(format!("Ladybird · {}", driver.display())));
    assert_eq!(rows.ladybird, Ok(driver.clone()));
    assert_eq!(driver_of(&mut core), Some(Driver::Ladybird));
    // Obscura picked
    core.stored.web_browser = WebBrowser::Obscura;
    let rows = look_again_with(&mut core, Some(helper.clone()));
    assert!(
        rows.in_use.as_ref().is_ok_and(|u| u.starts_with("Obscura")),
        "{rows:?}"
    );
    assert_eq!(driver_of(&mut core), Some(Driver::Obscura));
    // without the helper: no host, and the rows say why
    let rows = look_again_with(&mut core, None);
    assert!(core.web.is_none());
    assert_eq!(core.web_why, notes_core::web::NO_HELPER);
    assert_eq!(
        (rows.in_use, rows.ladybird),
        (
            Err(notes_core::web::NO_HELPER),
            Err(notes_core::web::NO_HELPER)
        )
    );
}
