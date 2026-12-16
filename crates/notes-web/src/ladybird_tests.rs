//! The browser on Linux against a fake helper: a shell script that answers the lines as
//! `notes-vault-web` does and writes what it was told into a log. No Ladybird.
use super::*;
use notes_core::web::{Host as _, Request};
use std::os::unix::fs::PermissionsExt;
use std::sync::atomic::{AtomicUsize, Ordering};

/// How long a test waits for anything, before it fails.
const WAIT: Duration = Duration::from_secs(10);

static WOKEN: AtomicUsize = AtomicUsize::new(0);

fn wake() {
    WOKEN.fetch_add(1, Ordering::Relaxed);
}

/// A folder of the test's own, empty.
fn test_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("nv-web-lb-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A program at `dir/name` that runs `script` (sh).
fn program(dir: &Path, name: &str, script: &str) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, format!("#!/bin/sh\n{script}\n")).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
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
    *'"shoot"'*) echo '{{"shot":{{"png":"aGk="}}}}' ;;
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
            Ok(Ladybird::start(
                h.clone(),
                d.clone(),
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
    assert_eq!(
        (page.title.as_str(), page.markdown.as_str(), page.shot),
        ("T", "Hi.", Some(b"hi".to_vec()))
    );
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
            url: "https://example.org/x".into()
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
    let _ = std::fs::remove_dir_all(&dir);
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
    let mut browser = Ladybird::start(stays, PathBuf::from("/x/ladybird-driver"), vec![], wake);
    browser.load(&Request::page("https://example.org/"));
    let pid = pid(&dir);
    let dropped = Instant::now();
    drop(browser);
    assert!(until(|| !alive(pid)), "killed");
    let took = dropped.elapsed();
    assert!(took >= GONE_WAIT && took < GONE_WAIT * 3, "{took:?}");
    // ends without an answer
    let ends = program(&dir, "ends", "read -r line\nread -r line\nexit 3");
    let mut browser = Ladybird::start(ends, PathBuf::from("/x/ladybird-driver"), vec![], wake);
    browser.load(&Request::page("https://example.org/"));
    let event = next(&mut browser);
    assert_eq!(
        event,
        Event::Failed("The helper ended without an answer.".into())
    );
    // says what it should not
    let babbles = program(&dir, "babbles", "read -r line\nread -r line\necho hello");
    let mut browser = Ladybird::start(babbles, PathBuf::from("/x/ladybird-driver"), vec![], wake);
    browser.load(&Request::page("https://example.org/"));
    assert_eq!(
        next(&mut browser),
        Event::Failed("The helper said what it should not: hello".into())
    );
    // not there
    let mut browser = Ladybird::start(
        dir.join("none"),
        PathBuf::from("/x/ladybird-driver"),
        vec![],
        wake,
    );
    let Event::Failed(why) = next(&mut browser) else {
        panic!("no failure")
    };
    assert!(
        why.starts_with("The helper notes-vault-web could not be started:"),
        "{why}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// The next thing `browser` says, within `WAIT`.
fn next(browser: &mut Ladybird) -> Event {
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
        Err(notes_core::web::NO_BROWSER)
    );
    let _ = std::fs::remove_dir_all(&dir);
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
    put(
        &mut core,
        Ok((dir.join("gone"), PathBuf::from("/x/ladybird-driver"))),
    );
    let web = core.web.as_mut().expect("a host");
    let ticket = web.ask(Request::page("https://example.org/x"));
    // (the setting changes before the request is started: the new helper loads it)
    put(&mut core, Ok((helper, PathBuf::from("/y/ladybird-driver"))));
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
    let _ = std::fs::remove_dir_all(&dir);
}
