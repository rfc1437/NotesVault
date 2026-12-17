//! `notes-vault-web` as the app starts it, against a fake driver: this test program itself,
//! started by the helper as its `ladybird-driver` (`FAKE` names what it does), or as its
//! `obscura` (`FAKE_OBSCURA`: a run that prints what the real one prints, from the address). It answers
//! WebDriver as the plan's calls want it, writes what it was asked into a log, and starts
//! two children of its own in process groups of their own (one that does not end at
//! `SIGTERM`), as Ladybird's programs are. The real Ladybird in the ignored tests
//! (`cargo test -p notes-web-runner -- --ignored`).
//!
//! Its own `main` (no test harness), so that it can be that driver: it runs the tests each
//! on a thread of its own, takes names to filter by, and `--ignored`.

#[cfg(target_os = "linux")]
fn main() -> std::process::ExitCode {
    linux::main()
}

#[cfg(not(target_os = "linux"))]
fn main() {}

#[cfg(target_os = "linux")]
mod linux {
    use notes_web::proto::{Driver, FromHelper, ToHelper, line, parse};
    use std::io::{BufRead, BufReader, Read, Write};
    use std::path::{Path, PathBuf};
    use std::process::{Child, ChildStdin, Command, ExitCode, ExitStatus, Stdio};
    use std::sync::mpsc::{self, Receiver};
    use std::time::{Duration, Instant};

    /// What the fake driver does (its value), where it is set: the program is that driver.
    const FAKE: &str = "NV_TEST_FAKE_DRIVER";
    /// What the fake Obscura does (its value), where it is set: the program is that Obscura.
    const FAKE_OBSCURA: &str = "NV_TEST_FAKE_OBSCURA";
    /// The script the tests tell Obscura at its start.
    const SCRIPT: &str = "(function () { return 1; })() // the end";
    /// Where the fake driver writes what it was asked.
    const LOG: &str = "NV_TEST_FAKE_LOG";
    /// The program is a process that waits to be ended, and nothing else.
    const SLEEPER: &str = "NV_TEST_SLEEPER";
    /// How long a test waits for anything, before it fails.
    const WAIT: Duration = Duration::from_secs(10);

    type Test = (&'static str, bool, fn());

    const TESTS: &[Test] = &[
        (
            "each_message_has_its_answer",
            false,
            each_message_has_its_answer,
        ),
        (
            "what_cannot_be_done_is_said_and_ends_it",
            false,
            what_cannot_be_done_is_said_and_ends_it,
        ),
        (
            "the_driver_dies_mid_answer",
            false,
            the_driver_dies_mid_answer,
        ),
        (
            "a_page_that_moves_as_it_is_shot_gives_no_picture",
            false,
            a_page_that_moves_as_it_is_shot_gives_no_picture,
        ),
        (
            "a_driver_that_never_answers_ends_with_stdin",
            false,
            a_driver_that_never_answers_ends_with_stdin,
        ),
        (
            "stdin_closed_leaves_no_process",
            false,
            stdin_closed_leaves_no_process,
        ),
        (
            "the_folders_of_dead_helpers_are_cleared",
            false,
            the_folders_of_dead_helpers_are_cleared,
        ),
        (
            "stdin_closed_during_the_start_leaves_nothing",
            false,
            stdin_closed_during_the_start_leaves_nothing,
        ),
        (
            "obscura_runs_once_for_each_page",
            false,
            obscura_runs_once_for_each_page,
        ),
        (
            "obscura_failures_are_said_and_end_it",
            false,
            obscura_failures_are_said_and_end_it,
        ),
        (
            "obscura_ends_with_stdin_mid_run",
            false,
            obscura_ends_with_stdin_mid_run,
        ),
        (
            "ladybird_loads_reads_and_shoots",
            true,
            ladybird_loads_reads_and_shoots,
        ),
        (
            "obscura_loads_reads_and_shoots",
            true,
            obscura_loads_reads_and_shoots,
        ),
    ];

    pub fn main() -> ExitCode {
        if let Ok(what) = std::env::var(FAKE_OBSCURA) {
            return fake_obscura(&what);
        }
        if let Ok(what) = std::env::var(FAKE) {
            fake_driver(&what);
            return ExitCode::SUCCESS;
        }
        if std::env::var_os(SLEEPER).is_some() {
            loop {
                std::thread::sleep(Duration::from_secs(60));
            }
        }
        let args: Vec<String> = std::env::args().skip(1).collect();
        let ignored = args.iter().any(|a| a == "--ignored");
        let all = args.iter().any(|a| a == "--include-ignored");
        let mut filters = Vec::new();
        let mut it = args.iter();
        while let Some(arg) = it.next() {
            if matches!(
                arg.as_str(),
                "--test-threads" | "--skip" | "--color" | "--format" | "-Z"
            ) {
                it.next();
            } else if !arg.starts_with('-') {
                filters.push(arg.as_str());
            }
        }
        if args.iter().any(|a| a == "--list") {
            for (name, _, _) in TESTS {
                println!("{name}: test");
            }
            return ExitCode::SUCCESS;
        }
        let started = Instant::now();
        let picked: Vec<&Test> = TESTS
            .iter()
            .filter(|(name, _, _)| filters.is_empty() || filters.iter().any(|f| name.contains(f)))
            .collect();
        let (run, skipped): (Vec<&Test>, Vec<&Test>) = picked
            .iter()
            .partition(|(_, slow, _)| all || *slow == ignored);
        println!("\nrunning {} tests", run.len());
        let threads: Vec<_> = run
            .iter()
            .map(|&&(name, _, test)| (name, std::thread::spawn(test)))
            .collect();
        let mut failed = Vec::new();
        for (name, thread) in threads {
            let ok = thread.join().is_ok();
            println!("test {name} ... {}", if ok { "ok" } else { "FAILED" });
            if !ok {
                failed.push(name);
            }
        }
        for (name, _, _) in &skipped {
            println!("test {name} ... ignored");
        }
        println!(
            "\ntest result: {}. {} passed; {} failed; {} ignored; 0 measured; {} filtered out; finished in {:.2}s\n",
            if failed.is_empty() { "ok" } else { "FAILED" },
            run.len() - failed.len(),
            failed.len(),
            skipped.len(),
            TESTS.len() - picked.len(),
            started.elapsed().as_secs_f64()
        );
        if failed.is_empty() {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        }
    }

    // ---- the tests ----

    /// Start, then each message and its answer: the address after the redirect, the
    /// script's value, the two pictures; at `End` the session is closed, no process of it is
    /// left and the folder is gone.
    fn each_message_has_its_answer() {
        let mut helper = Helper::new("each", "");
        helper.start();
        helper.say(&ToHelper::Load {
            url: "https://example.org/a".into(),
            local: false,
        });
        assert_eq!(
            helper.answer(),
            FromHelper::Loaded {
                url: "https://example.org/a#after".into()
            }
        );
        // the folder, with the driver noted in it, while it runs
        let driver = std::fs::read_to_string(helper.folder().join("driver")).unwrap();
        assert!(
            helper.log().contains(&format!("driver {driver}\n")),
            "{driver}"
        );
        helper.say(&ToHelper::Eval {
            script: "(function () { return 1; })() // the end".into(),
        });
        assert_eq!(
            helper.answer(),
            FromHelper::Value {
                json: "\"{\\\"title\\\":\\\"T\\\"}\"".into()
            }
        );
        // (a whole page: the window made as tall as the page, down to the cap, and given its
        // size back after)
        helper.say(&ToHelper::Shoot { whole: false });
        let shot = helper.answer();
        assert_eq!(shot.png(), Some(b"view 800".to_vec()));
        // (with the address the page stood at)
        assert!(
            matches!(&shot, FromHelper::Shot { url, .. } if url == "https://example.org/a#after"),
            "{shot:?}"
        );
        helper.say(&ToHelper::Shoot { whole: true });
        assert_eq!(helper.answer().png(), Some(b"view 8000".to_vec()));
        helper.say(&ToHelper::Shoot { whole: false });
        assert_eq!(helper.answer().png(), Some(b"view 800".to_vec()));
        helper.say(&ToHelper::End);
        assert!(helper.ended().success());
        helper.nothing_left();
        let log = helper.log();
        for asked in [
            "\"unhandledPromptBehavior\":\"dismiss\"",
            "\"pageLoad\":20000",
            "\"script\":5000",
            "POST /session/s1/window/rect {\"height\":800,\"width\":1280}",
            "POST /session/s1/url {\"url\":\"https://example.org/a\"}",
            "GET /session/s1/url",
            "return (\\n(function () { return 1; })() // the end\\n);",
            "GET /session/s1/screenshot",
            "POST /session/s1/window/rect {\"height\":8000,\"width\":1280}\nGET /session/s1/screenshot\nPOST /session/s1/window/rect {\"height\":800,\"width\":1280}",
            "DELETE /session/s1",
            "flags ok",
            "home ok",
            "languages ok",
        ] {
            assert!(log.contains(asked), "{asked:?} not in:\n{log}");
        }
        assert_eq!(log.matches("child ").count(), 2, "{log}");
    }

    /// What cannot be done is said in a sentence, and the helper ends with it, leaving
    /// nothing: a message before `Start`, a driver that is not there, a page that could not
    /// be reached, a script that failed.
    fn what_cannot_be_done_is_said_and_ends_it() {
        let failed = |helper: &mut Helper| -> String {
            let FromHelper::Failed { text } = helper.answer() else {
                panic!("no failure")
            };
            assert!(!helper.ended().success());
            helper.nothing_left();
            text
        };
        let mut helper = Helper::new("first", "");
        helper.say(&ToHelper::Shoot { whole: false });
        assert!(failed(&mut helper).contains("`Start` comes first"));

        let mut helper = Helper::new("missing", "");
        helper.say(&ToHelper::Start {
            driver: Driver::Ladybird,
            program: "/nonexistent/ladybird-driver".into(),
            width: 1280,
            height: 800,
            script: None,
            shot: None,
            languages: vec![],
        });
        let why = failed(&mut helper);
        assert!(why.starts_with("Ladybird could not be started"), "{why}");

        let mut helper = Helper::new("unreachable", "");
        helper.start();
        helper.say(&ToHelper::Load {
            url: "https://unreachable.test/".into(),
            local: false,
        });
        assert_eq!(
            failed(&mut helper),
            "The page could not be loaded: Can’t reach unreachable.test."
        );
        assert!(helper.log().contains("DELETE /session/s1"));

        // a runtime folder whose path is too long for Ladybird's sockets: it is not started
        let long_dir = test_dir("long");
        let long = long_dir.join("x".repeat(40));
        std::fs::create_dir_all(&long).unwrap();
        let mut helper = Helper::in_dir("long", "", &long);
        helper.start();
        let why = failed(&mut helper);
        assert!(why.contains("too long for its sockets"), "{why}");
        assert!(!helper.log().contains("flags"), "the driver was started");
        drop((helper, long_dir));

        // a download: the page stays blank, and nothing of it is read
        let mut helper = Helper::new("download", "");
        helper.start();
        helper.say(&ToHelper::Load {
            url: "https://example.org/download.zip".into(),
            local: false,
        });
        assert_eq!(
            failed(&mut helper),
            "The address gave no page to read (a download, or nothing to show); nothing of it is kept."
        );

        let mut helper = Helper::new("script", "");
        helper.start();
        helper.say(&ToHelper::Eval {
            script: "(function () { throw 1; })()".into(),
        });
        assert_eq!(
            failed(&mut helper),
            "The script failed on the page: javascript error: boom"
        );
    }

    /// A page that goes on to another address by itself while its picture is taken gives
    /// none, and says so: the helper reads the address before and after. It ends with it,
    /// as with anything it could not do (the app keeps the text it read).
    fn a_page_that_moves_as_it_is_shot_gives_no_picture() {
        let mut helper = Helper::new("moves", "moves-at-shot");
        helper.start();
        helper.say(&ToHelper::Load {
            url: "https://example.org/a".into(),
            local: false,
        });
        assert!(matches!(helper.answer(), FromHelper::Loaded { .. }));
        helper.say(&ToHelper::Shoot { whole: true });
        assert_eq!(
            helper.answer(),
            FromHelper::Failed {
                text: "The page went on to another address while its picture was taken.".into()
            }
        );
        assert!(!helper.ended().success());
        helper.nothing_left();
        assert!(helper.log().contains("DELETE /session/s1"));
    }

    /// The driver dies in the middle of its answer: said, and all of it ends.
    fn the_driver_dies_mid_answer() {
        let mut helper = Helper::new("dies", "die-at-url");
        helper.start();
        helper.say(&ToHelper::Load {
            url: "https://example.org/".into(),
            local: false,
        });
        let FromHelper::Failed { text } = helper.answer() else {
            panic!("no failure")
        };
        assert!(text.starts_with("Ladybird's driver"), "{text}");
        assert!(!helper.ended().success());
        helper.nothing_left();
    }

    /// The driver never answers: the helper waits on it, and the app closes its stdin (as
    /// it does where its time limit is hit); all ends within the second the app gives it,
    /// the children that do not end at `SIGTERM` too.
    fn a_driver_that_never_answers_ends_with_stdin() {
        let mut helper = Helper::new("hangs", "hang-at-url");
        helper.start();
        helper.say(&ToHelper::Load {
            url: "https://example.org/".into(),
            local: false,
        });
        assert!(
            helper
                .lines
                .recv_timeout(Duration::from_millis(500))
                .is_err(),
            "no answer"
        );
        // (as the app does: it kills a helper that is not gone a second after)
        helper.close();
        helper.ended_within(Duration::from_secs(1));
        helper.nothing_left();
    }

    /// The app ends without `End` (it was killed, the kernel closed the pipe): nothing of
    /// the session is left, the session of the driver is closed.
    fn stdin_closed_leaves_no_process() {
        let mut helper = Helper::new("closed", "");
        helper.start();
        helper.say(&ToHelper::Load {
            url: "https://example.org/".into(),
            local: false,
        });
        assert!(matches!(helper.answer(), FromHelper::Loaded { .. }));
        helper.close();
        assert!(helper.ended().success());
        helper.nothing_left();
        assert!(helper.log().contains("DELETE /session/s1"));
    }

    /// At `Start`, the folders of helpers that live no more are cleared with the processes
    /// that carry their token — also one in a session whose leader is gone (Ladybird's
    /// renderer names no folder) — and with their socket. Nothing else is signalled: not a
    /// process that names such a folder, not one of a session whose id is a dead helper's
    /// pid, not one of a helper that lives. A folder with the pid of the new helper is that
    /// of one before: it is made anew.
    fn the_folders_of_dead_helpers_are_cleared() {
        let mut keep = Keep::default();
        let dir = test_dir("clear");
        let base = dir.join("notes-vault");
        private(&base);
        // a folder of a helper, with its token: what carries it
        let folder = |pid: u32, token: &str| -> (PathBuf, String) {
            let folder = base.join(format!("web-{pid}"));
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(folder.join("token"), token).unwrap();
            let dirs = format!("/usr/share:{}/token-{token}", folder.display());
            (folder, dirs)
        };
        // a dead helper
        let dead = {
            let mut gone = Command::new("true").spawn().unwrap();
            gone.wait().unwrap();
            gone.id()
        };
        let (dead_folder, dead_dirs) = folder(dead, "0123456789abcdef0123456789abcdef");
        let owned = keep.sleeper(&[], Some(&dead_dirs));
        let naming = keep.sleeper(&[dead_folder.join("profile").as_os_str()], None);
        // (a token in another place of the variable is none)
        let elsewhere = keep.sleeper(&[], Some(&format!("{dead_dirs}/x")));
        // its driver was killed: its socket is left, and goes; one of that pid older than
        // the token (of a driver before) and another driver's stay
        std::fs::write(dead_folder.join("driver"), "4194000").unwrap();
        std::fs::create_dir_all(dir.join("webdriver")).unwrap();
        std::fs::write(dir.join("webdriver/session_4194000_abc-1"), "").unwrap();
        std::fs::File::create(dir.join("webdriver/session_4194000_abc-2"))
            .unwrap()
            .set_modified(std::time::SystemTime::now() - Duration::from_secs(3600))
            .unwrap();
        std::fs::write(dir.join("webdriver/session_4194002_abc-3"), "").unwrap();
        // two sessions whose leader is gone, each with a helper's folder of its id: the
        // process of one carries the token (a renderer), the other's does not (another
        // program's)
        let (session, in_session) = keep.orphan();
        let (_, session_dirs) = folder(session, "11111111111111111111111111111111");
        let session_folder = base.join(format!("web-{session}"));
        let (other, in_other) = keep.orphan();
        let (other_folder, _) = folder(other, "22222222222222222222222222222222");
        let renderer = keep.sleeper(&[], Some(&session_dirs));
        // a helper that lives, not started: its folder and a process with its token
        let living = Helper::in_dir("clear-living", "", &dir);
        let (living_folder, living_dirs) =
            folder(living.pid as u32, "33333333333333333333333333333333");
        let of_living = keep.sleeper(&[], Some(&living_dirs));
        // the new helper's pid had a folder before: with its token's process and a profile
        let mut helper = Helper::in_dir("clear", "", &dir);
        let (own_before, own_dirs) = folder(helper.pid as u32, "44444444444444444444444444444444");
        std::fs::write(own_before.join("old-profile"), "").unwrap();
        let of_before = keep.sleeper(&[], Some(&own_dirs));

        helper.start();
        helper.say(&ToHelper::Load {
            url: "https://example.org/".into(),
            local: false,
        });
        assert!(matches!(helper.answer(), FromHelper::Loaded { .. }));
        let ended = |pid: i32| until(|| !alive(pid));
        assert!(ended(owned), "the process with a dead helper's token");
        assert!(
            ended(renderer),
            "the process of a gone session with a token"
        );
        assert!(
            ended(of_before),
            "the process of the helper before with this pid"
        );
        assert!(!dead_folder.exists() && !session_folder.exists() && !other_folder.exists());
        assert!(!dir.join("webdriver/session_4194000_abc-1").exists());
        std::fs::remove_file(dir.join("webdriver/session_4194002_abc-3"))
            .expect("another driver's socket kept");
        std::fs::remove_file(dir.join("webdriver/session_4194000_abc-2"))
            .expect("another driver's socket kept");
        // made anew
        assert!(helper.folder().join("token").is_file());
        assert!(!helper.folder().join("old-profile").exists());
        // not signalled
        for (pid, what) in [
            (naming, "a process that names a dead helper's folder"),
            (
                elsewhere,
                "a process with the token elsewhere in its variable",
            ),
            (in_session, "a process of a gone session without a token"),
            (in_other, "a process of another gone session"),
            (of_living, "a process of a helper that lives"),
        ] {
            assert!(alive(pid), "{what}");
        }
        assert!(
            living_folder.join("token").is_file(),
            "a living helper's folder"
        );
        helper.say(&ToHelper::End);
        assert!(helper.ended().success());
        helper.nothing_left();
        drop((living, keep));
    }

    /// The app gives up a request (closes stdin) while the helper starts: whenever that
    /// comes, nothing is started after, and nothing is left.
    fn stdin_closed_during_the_start_leaves_nothing() {
        // (the driver listens 50 ms after it was started: points between its start and
        // its session are there to be met, also on a busy machine — the points move on
        // until one was)
        let mut cut_before_session = 0;
        for point in 0..40 {
            let wait = point * 5;
            let dir = test_dir(&format!("starting-{point}"));
            // (a folder of a dead helper to clear makes the start longer)
            let base = dir.join("notes-vault");
            private(&base);
            std::fs::create_dir_all(base.join("web-4194001")).unwrap();
            let mut helper = Helper::in_dir("starting", "slow-listen", &dir);
            helper.start();
            std::thread::sleep(Duration::from_millis(wait));
            helper.close();
            helper.ended_within(Duration::from_secs(1));
            // (no socket left either, also of a driver ended before it opened a session)
            helper.nothing_left();
            let log = helper.log();
            if log.contains("flags ok") && !log.contains("POST /session ") {
                cut_before_session += 1;
            }
            drop(helper);
            if cut_before_session > 0 && point >= 5 {
                break;
            }
        }
        // (it was the start that was cut short: at one point at least, the driver was
        // started and had opened no session yet — its socket there, its id not known)
        assert!(cut_before_session > 0, "no point met the driver's start");
    }

    /// Obscura: `Start` asks its version (for the name it gives the sites), `Load` is one
    /// run that loads, reads and takes the window's picture, `Eval` and the window's picture
    /// give what it gave, a whole page taller than the window is a second run (capped). Each
    /// run as §9 wants it: our user agent, no stealth, no storage, none of the user's
    /// `OBSCURA_…`, the address after `--`, private addresses refused but for a search with
    /// the user's own engine; in an empty folder, with the helper's home and its token.
    fn obscura_runs_once_for_each_page() {
        let mut helper = Helper::obscura("ob", "");
        helper.start_obscura(Some(true));
        helper.say(&ToHelper::Load {
            url: "https://example.org/tall".into(),
            local: false,
        });
        assert_eq!(
            helper.answer(),
            FromHelper::Loaded {
                url: "https://example.org/tall#after".into()
            }
        );
        helper.say(&ToHelper::Eval {
            script: SCRIPT.into(),
        });
        assert_eq!(
            helper.answer(),
            FromHelper::Value {
                json: "\"{\\\"title\\\":\\\"T\\\"}\"".into()
            }
        );
        helper.say(&ToHelper::Shoot { whole: false });
        assert_eq!(helper.answer().png(), Some(b"png 1280x800".to_vec()));
        helper.say(&ToHelper::Shoot { whole: true });
        assert_eq!(helper.answer().png(), Some(b"png 1280x8000".to_vec()));
        helper.say(&ToHelper::End);
        assert!(helper.ended().success());
        helper.nothing_left();
        let log = helper.log();
        let both = runs(&log);
        assert_eq!(log.matches("version\n").count(), 1, "{log}");
        assert_eq!(both.len(), 2, "{log}");
        for ok in ["clean ok", "home ok", "runs ok", "mark ok"] {
            assert_eq!(log.matches(ok).count(), 3, "{ok}: {log}");
        }
        let agent = format!(
            "Mozilla/5.0 (X11; Linux {}) Obscura/0.2.9-test NotesVault",
            std::env::consts::ARCH
        );
        let first = &both[0];
        assert_eq!(
            &first[..5],
            ["--user-agent", &agent, "fetch", "--timeout", "12"]
        );
        assert_eq!(first[5], "--eval");
        assert!(first[6].contains(&format!("\n{SCRIPT}\n")), "{}", first[6]);
        assert_eq!(first[7], "--screenshot");
        assert!(first[8].ends_with("/runs/picture.png"), "{first:?}");
        assert_eq!(first[9..], ["--", "https://example.org/tall"]);
        let second = &both[1];
        assert_eq!(second[3..5], ["--timeout", "4"]);
        assert_eq!(
            second[second.len() - 2..],
            ["--", "https://example.org/tall#after"]
        );
        for run in &both {
            for never in ["--stealth", "--storage-dir", "--allow-private-network"] {
                assert!(!run.iter().any(|a| a == never), "{never}: {run:?}");
            }
        }

        // a search with the user's own engine, on a page no taller than the window: its
        // whole picture is the one the load took
        let mut helper = Helper::obscura("ob-local", "");
        helper.start_obscura(Some(true));
        helper.say(&ToHelper::Load {
            url: "http://192.168.1.2/search?q=short".into(),
            local: true,
        });
        assert!(matches!(helper.answer(), FromHelper::Loaded { .. }));
        helper.say(&ToHelper::Shoot { whole: true });
        assert_eq!(helper.answer().png(), Some(b"png 1280x800".to_vec()));
        helper.say(&ToHelper::End);
        assert!(helper.ended().success());
        helper.nothing_left();
        let one = runs(&helper.log());
        assert_eq!(one.len(), 1);
        assert!(
            one[0].iter().any(|a| a == "--allow-private-network"),
            "{one:?}"
        );
        // a tall one: the second run, for the whole picture, may load it as the first did
        let mut helper = Helper::obscura("ob-local-tall", "");
        helper.start_obscura(Some(true));
        helper.say(&ToHelper::Load {
            url: "http://192.168.1.2/search?q=tall".into(),
            local: true,
        });
        assert!(matches!(helper.answer(), FromHelper::Loaded { .. }));
        helper.say(&ToHelper::Shoot { whole: true });
        assert_eq!(helper.answer().png(), Some(b"png 1280x8000".to_vec()));
        helper.say(&ToHelper::End);
        assert!(helper.ended().success());
        helper.nothing_left();
        let both = runs(&helper.log());
        assert_eq!(both.len(), 2);
        for run in &both {
            assert!(
                run.iter().any(|a| a == "--allow-private-network"),
                "{both:?}"
            );
        }
        // (and a private address that is no such search is refused, by Obscura)
        let mut helper = Helper::obscura("ob-private", "");
        helper.start_obscura(None);
        helper.say(&ToHelper::Load {
            url: "http://192.168.1.2/".into(),
            local: false,
        });
        let FromHelper::Failed { text } = helper.answer() else {
            panic!("not refused")
        };
        assert!(text.contains("private/internal IP address"), "{text}");
        assert!(!helper.ended().success());
        helper.nothing_left();
        // (no picture asked: none taken)
        let mut helper = Helper::obscura("ob-text", "");
        helper.start_obscura(None);
        helper.say(&ToHelper::Load {
            url: "https://example.org/".into(),
            local: false,
        });
        assert!(matches!(helper.answer(), FromHelper::Loaded { .. }));
        helper.say(&ToHelper::End);
        assert!(helper.ended().success());
        helper.nothing_left();
        assert!(!runs(&helper.log())[0].iter().any(|a| a == "--screenshot"));
    }

    /// The runs of the fake Obscura in `log`, each its arguments.
    fn runs(log: &str) -> Vec<Vec<String>> {
        log.lines()
            .filter_map(|l| l.strip_prefix("fetch "))
            .map(|args| serde_json::from_str(args).unwrap())
            .collect()
    }

    /// What Obscura cannot do is said in a sentence, and the helper ends with it, leaving
    /// nothing: no version, no program, a page not reached (as Obscura says why), a download,
    /// a script that failed or that it was not told, a page that went elsewhere for its
    /// picture.
    fn obscura_failures_are_said_and_end_it() {
        let failed = |helper: &mut Helper| -> String {
            let FromHelper::Failed { text } = helper.answer() else {
                panic!("no failure")
            };
            assert!(!helper.ended().success());
            helper.nothing_left();
            text
        };
        let load = |helper: &mut Helper, url: &str| {
            helper.say(&ToHelper::Load {
                url: url.into(),
                local: false,
            })
        };
        let mut helper = Helper::obscura("ob-no-version", "no-version");
        helper.start_obscura(None);
        let why = failed(&mut helper);
        assert!(why.starts_with("Obscura did not tell its version"), "{why}");

        let mut helper = Helper::obscura("ob-missing", "");
        helper.say(&ToHelper::Start {
            driver: Driver::Obscura,
            program: "/nonexistent/obscura".into(),
            width: 1280,
            height: 800,
            script: Some(SCRIPT.into()),
            shot: None,
            languages: vec![],
        });
        let why = failed(&mut helper);
        assert!(
            why.starts_with("Obscura could not be started (/nonexistent/obscura)"),
            "{why}"
        );

        let mut helper = Helper::obscura("ob-unreachable", "");
        helper.start_obscura(None);
        load(&mut helper, "https://unreachable.test/");
        assert_eq!(
            failed(&mut helper),
            "The page could not be loaded: Failed to navigate to https://unreachable.test/: dns error."
        );

        let mut helper = Helper::obscura("ob-download", "");
        helper.start_obscura(None);
        load(&mut helper, "https://example.org/download.zip");
        assert_eq!(
            failed(&mut helper),
            "The address gave no page to read (a download, or nothing to show); nothing of it is kept."
        );

        let mut helper = Helper::obscura("ob-throws", "");
        helper.start_obscura(None);
        load(&mut helper, "https://example.org/throws");
        assert!(matches!(helper.answer(), FromHelper::Loaded { .. }));
        helper.say(&ToHelper::Eval {
            script: SCRIPT.into(),
        });
        assert_eq!(failed(&mut helper), "The script failed on the page: boom");

        let mut helper = Helper::obscura("ob-other", "");
        helper.start_obscura(None);
        load(&mut helper, "https://example.org/");
        assert!(matches!(helper.answer(), FromHelper::Loaded { .. }));
        helper.say(&ToHelper::Eval {
            script: "document.cookie".into(),
        });
        assert_eq!(
            failed(&mut helper),
            "Obscura runs the script it was told at the start, and no other."
        );

        let mut helper = Helper::obscura("ob-elsewhere", "");
        helper.start_obscura(None);
        load(&mut helper, "https://example.org/elsewhere");
        assert!(matches!(helper.answer(), FromHelper::Loaded { .. }));
        helper.say(&ToHelper::Shoot { whole: true });
        assert_eq!(
            failed(&mut helper),
            "The page was at another address when its picture was taken."
        );
    }

    /// A run that never ends (and starts children of its own, one that does not end at
    /// `SIGTERM`): the app closes the helper's stdin, as where its time limit is hit or it
    /// was killed; all ends within the second the app gives it.
    fn obscura_ends_with_stdin_mid_run() {
        let mut helper = Helper::obscura("ob-hangs", "");
        helper.start_obscura(Some(false));
        helper.say(&ToHelper::Load {
            url: "https://example.org/hang".into(),
            local: false,
        });
        assert!(until(|| helper.log().matches("child ").count() == 2));
        assert!(
            helper
                .lines
                .recv_timeout(Duration::from_millis(300))
                .is_err(),
            "no answer"
        );
        helper.close();
        helper.ended_within(Duration::from_secs(1));
        helper.nothing_left();
    }

    /// The folder `base`, the user's alone, as the helper wants it.
    fn private(base: &Path) {
        std::os::unix::fs::DirBuilderExt::mode(&mut std::fs::DirBuilder::new(), 0o700)
            .create(base)
            .unwrap();
    }

    /// The real Ladybird (`/opt/ladybird/bin/ladybird-driver`, else `ladybird-driver` on
    /// `PATH`): a page of the fixtures loaded, read by the script, shot as the view and as a
    /// whole; an address that cannot be reached; stdin closed leaves no process of it.
    fn ladybird_loads_reads_and_shoots() {
        let program = ["/opt/ladybird/bin/ladybird-driver"]
            .into_iter()
            .map(PathBuf::from)
            .find(|p| p.exists())
            .unwrap_or_else(|| PathBuf::from("ladybird-driver"));
        let program = program.to_string_lossy().into_owned();
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../notes-web/tests/fixtures/article.html")
            .canonicalize()
            .unwrap();
        let url = format!("file://{}", fixture.display());
        let t = Instant::now();
        let mut helper = Helper::new("lb", "");
        helper.say(&ToHelper::Start {
            driver: Driver::Ladybird,
            program: program.clone(),
            width: 1280,
            height: 800,
            script: None,
            shot: None,
            languages: ["de-DE", "de", "en"].map(String::from).to_vec(),
        });
        helper.say(&ToHelper::Load {
            url: url.clone(),
            local: false,
        });
        let loaded = helper.answer();
        eprintln!("ladybird: started and loaded in {:?}", t.elapsed());
        assert_eq!(loaded, FromHelper::Loaded { url: url.clone() });
        let t = Instant::now();
        helper.say(&ToHelper::Eval {
            script: notes_web::extract_call(),
        });
        let FromHelper::Value { json } = helper.answer() else {
            panic!("no value")
        };
        eprintln!("ladybird: read in {:?}, {} bytes", t.elapsed(), json.len());
        let read: serde_json::Value = serde_json::from_str(&json).unwrap();
        let read: serde_json::Value = match read {
            serde_json::Value::String(inner) => serde_json::from_str(&inner).unwrap(),
            read => read,
        };
        let markdown = read["markdown"].as_str().unwrap_or_default();
        assert!(markdown.contains("# The heading"), "{read}");
        // (in the languages it was told)
        helper.say(&ToHelper::Eval {
            script: "navigator.languages.join(',')".into(),
        });
        assert_eq!(
            helper.answer(),
            FromHelper::Value {
                json: "\"de-DE,de,en\"".into()
            }
        );
        assert!(!markdown.contains("HIDDEN"), "{markdown}");
        for whole in [false, true] {
            let t = Instant::now();
            helper.say(&ToHelper::Shoot { whole });
            let png = helper.answer().png().expect("a picture");
            assert!(png.starts_with(b"\x89PNG"), "whole: {whole}");
            let (w, h) = (
                u32::from_be_bytes(png[16..20].try_into().unwrap()),
                u32::from_be_bytes(png[20..24].try_into().unwrap()),
            );
            eprintln!(
                "ladybird: picture (whole: {whole}) {w}×{h}, {} bytes in {:?}",
                png.len(),
                t.elapsed()
            );
        }
        let t = Instant::now();
        helper.say(&ToHelper::End);
        assert!(helper.ended().success());
        eprintln!("ladybird: ended at `End` in {:?}", t.elapsed());
        helper.nothing_left();

        let start = |name: &str| {
            let mut helper = Helper::new(name, "");
            helper.say(&ToHelper::Start {
                driver: Driver::Ladybird,
                program: program.clone(),
                width: 1280,
                height: 800,
                script: None,
                shot: None,
                languages: vec![],
            });
            helper
        };
        // an address that cannot be reached
        let mut helper = start("lb-unreachable");
        helper.say(&ToHelper::Load {
            url: "http://127.0.0.1:1/".into(),
            local: false,
        });
        let answer = helper.answer();
        eprintln!("ladybird: unreachable: {answer:?}");
        assert!(matches!(answer, FromHelper::Failed { .. }), "{answer:?}");
        helper.ended();
        helper.nothing_left();

        // the app's time limit, hit while the page loads (a server that never answers):
        // stdin closed in the middle of the call
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = server.local_addr().unwrap().port();
        let mut helper = start("lb-hangs");
        helper.say(&ToHelper::Load {
            url: format!("http://127.0.0.1:{port}/"),
            local: false,
        });
        let _held = {
            server.set_nonblocking(true).unwrap();
            let asked = Instant::now();
            loop {
                if let Ok((held, _)) = server.accept() {
                    break held;
                }
                if let Ok(line) = helper.lines.try_recv() {
                    panic!("the helper answered before the page was asked for: {line}");
                }
                assert!(asked.elapsed() < WAIT, "Ladybird did not ask for the page");
                std::thread::sleep(Duration::from_millis(10));
            }
        };
        assert!(
            helper
                .lines
                .recv_timeout(Duration::from_millis(500))
                .is_err()
        );
        let t = Instant::now();
        helper.close();
        helper.ended();
        eprintln!("ladybird: ended mid-load in {:?}", t.elapsed());
        helper.nothing_left();

        // stdin closed between two messages (the app was killed)
        let mut helper = start("lb-closed");
        helper.say(&ToHelper::Load { url, local: false });
        assert!(matches!(helper.answer(), FromHelper::Loaded { .. }));
        let t = Instant::now();
        helper.close();
        assert!(helper.ended().success());
        eprintln!("ladybird: ended at stdin closed in {:?}", t.elapsed());
        helper.nothing_left();
    }

    /// The real Obscura (`obscura` on `PATH`, as the app finds it): a page of the fixtures
    /// loaded, read by the script, shot as the window and as a whole; the address of a server
    /// that never answers, the helper's stdin closed while it loads: nothing of it is left.
    fn obscura_loads_reads_and_shoots() {
        let program = notes_web::obscura::find("").expect("obscura on PATH");
        let program = program.to_string_lossy().into_owned();
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../notes-web/tests/fixtures/article.html")
            .canonicalize()
            .unwrap();
        let url = format!("file://{}", fixture.display());
        let script = notes_web::extract_call();
        let start = |name: &str, shot: Option<bool>| {
            let mut helper = Helper::new(name, "");
            helper.say(&ToHelper::Start {
                driver: Driver::Obscura,
                program: program.clone(),
                width: 1280,
                height: 800,
                script: Some(script.clone()),
                shot,
                languages: vec![],
            });
            helper
        };
        let t = Instant::now();
        let mut helper = start("ob-real", Some(true));
        helper.say(&ToHelper::Load {
            url: url.clone(),
            local: false,
        });
        let loaded = helper.answer();
        eprintln!(
            "obscura: started, loaded, read and shot in {:?}",
            t.elapsed()
        );
        assert_eq!(loaded, FromHelper::Loaded { url: url.clone() });
        helper.say(&ToHelper::Eval {
            script: script.clone(),
        });
        let FromHelper::Value { json } = helper.answer() else {
            panic!("no value")
        };
        let read: serde_json::Value = serde_json::from_str(&json).unwrap();
        let read: serde_json::Value = match read {
            serde_json::Value::String(inner) => serde_json::from_str(&inner).unwrap(),
            read => read,
        };
        let markdown = read["markdown"].as_str().unwrap_or_default();
        assert!(markdown.contains("# The heading"), "{read}");
        assert!(!markdown.contains("HIDDEN"), "{markdown}");
        for whole in [false, true] {
            let t = Instant::now();
            helper.say(&ToHelper::Shoot { whole });
            let png = helper.answer().png().expect("a picture");
            assert!(png.starts_with(b"\x89PNG"), "whole: {whole}");
            let (w, h) = (
                u32::from_be_bytes(png[16..20].try_into().unwrap()),
                u32::from_be_bytes(png[20..24].try_into().unwrap()),
            );
            eprintln!(
                "obscura: picture (whole: {whole}) {w}×{h}, {} bytes in {:?}",
                png.len(),
                t.elapsed()
            );
            assert_eq!(w, 1280);
        }
        helper.say(&ToHelper::End);
        assert!(helper.ended().success());
        helper.nothing_left();

        // a page on this machine, 2 400 px tall (a server that answers each request with it)
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let local = format!("http://127.0.0.1:{}/", server.local_addr().unwrap().port());
        let asked = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counted = asked.clone();
        std::thread::spawn(move || {
            let page = "<!doctype html><title>Tall</title><body style=\"margin:0\"><div style=\"height:2400px\">Tall page</div></body>";
            for stream in server.incoming() {
                let Ok(mut stream) = stream else { continue };
                counted.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut line = String::new();
                while reader.read_line(&mut line).is_ok_and(|n| n > 2) {
                    line.clear();
                }
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{page}",
                    page.len()
                );
            }
        });
        // not a search with the user's own engine: Obscura refuses the address itself, and
        // the server is never asked
        let mut helper = start("ob-private", None);
        helper.say(&ToHelper::Load {
            url: local.clone(),
            local: false,
        });
        let answer = helper.answer();
        eprintln!("obscura: private: {answer:?}");
        let FromHelper::Failed { text } = answer else {
            panic!("not refused")
        };
        assert!(text.contains("private/internal IP address"), "{text}");
        assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), 0);
        helper.ended();
        helper.nothing_left();

        // a search with the user's own engine: loaded, and its whole picture taken in a
        // second run that may load it too
        let mut helper = start("ob-local-tall", Some(true));
        helper.say(&ToHelper::Load {
            url: local.clone(),
            local: true,
        });
        assert_eq!(helper.answer(), FromHelper::Loaded { url: local.clone() });
        helper.say(&ToHelper::Shoot { whole: true });
        let png = helper.answer().png().expect("the whole picture");
        let h = u32::from_be_bytes(png[20..24].try_into().unwrap());
        eprintln!("obscura: local page, whole picture 1280×{h}");
        assert!(h >= 2400, "{h}");
        assert!(asked.load(std::sync::atomic::Ordering::SeqCst) >= 2);
        helper.say(&ToHelper::End);
        assert!(helper.ended().success());
        helper.nothing_left();

        // a server that never answers (the user's own engine, on this machine): stdin
        // closed while Obscura waits on it
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = server.local_addr().unwrap().port();
        let mut helper = start("ob-hangs", None);
        helper.say(&ToHelper::Load {
            url: format!("http://127.0.0.1:{port}/"),
            local: true,
        });
        let _held = {
            server.set_nonblocking(true).unwrap();
            let asked = Instant::now();
            loop {
                if let Ok((held, _)) = server.accept() {
                    break held;
                }
                if let Ok(line) = helper.lines.try_recv() {
                    panic!("the helper answered before the page was asked for: {line}");
                }
                assert!(asked.elapsed() < WAIT, "Obscura did not ask for the page");
                std::thread::sleep(Duration::from_millis(10));
            }
        };
        let t = Instant::now();
        helper.close();
        helper.ended_within(Duration::from_secs(1));
        eprintln!("obscura: ended mid-load in {:?}", t.elapsed());
        helper.nothing_left();
    }

    // ---- the helper, as the app starts it ----

    struct Helper {
        child: Child,
        pid: i32,
        stdin: Option<ChildStdin>,
        lines: Receiver<String>,
        dir: PathBuf,
        log: PathBuf,
        /// its folder, where it is the test's own (not shared with another test): gone
        /// after the helper
        own_dir: Option<TestDir>,
    }

    /// A folder of the test's own, empty: made by it alone (never one that was there); gone
    /// again when it is dropped, whether the test passed or failed — a removal that fails
    /// fails a test that did not fail already. Read as the path it is.
    struct TestDir(PathBuf);

    impl std::ops::Deref for TestDir {
        type Target = PathBuf;
        fn deref(&self) -> &PathBuf {
            &self.0
        }
    }

    impl Drop for TestDir {
        fn drop(&mut self) {
            if let Err(e) = std::fs::remove_dir_all(&self.0)
                && e.kind() != std::io::ErrorKind::NotFound
            {
                if std::thread::panicking() {
                    eprintln!("{} could not be removed: {e}", self.0.display());
                } else {
                    panic!("{} could not be removed: {e}", self.0.display());
                }
            }
        }
    }

    // (short: the sockets of the driver are made in it)
    fn test_dir(name: &str) -> TestDir {
        let temp = std::env::temp_dir();
        (0..1000)
            .map(|i| temp.join(format!("nvw-{}-{name}-{i}", std::process::id())))
            .find(|d| std::fs::create_dir(d).is_ok())
            .map(TestDir)
            .expect("no folder of the test's own could be made")
    }

    impl Helper {
        /// A helper in a runtime folder of its own, its fake driver doing `what`.
        fn new(name: &str, what: &str) -> Helper {
            let dir = test_dir(name);
            let mut helper = Helper::in_dir(name, what, &dir);
            helper.own_dir = Some(dir);
            helper
        }

        /// A helper in a runtime folder of its own, this program its fake Obscura doing
        /// `what` (`no-version`: it tells none); the user's environment holds settings of
        /// Obscura's own, which it must not be given.
        fn obscura(name: &str, what: &str) -> Helper {
            let dir = test_dir(name);
            let mut helper = Helper::with(
                name,
                &dir,
                &[
                    (FAKE_OBSCURA, what),
                    ("OBSCURA_STEALTH", "1"),
                    ("OBSCURA_USER_AGENT", "Chrome"),
                    ("OBSCURA_ALLOW_PRIVATE_NETWORK", "1"),
                ],
            );
            helper.own_dir = Some(dir);
            helper
        }

        /// Start the fake Obscura (this program), told `SCRIPT` and the picture `shot`.
        fn start_obscura(&mut self, shot: Option<bool>) {
            self.say(&ToHelper::Start {
                driver: Driver::Obscura,
                program: std::env::current_exe().unwrap().to_string_lossy().into(),
                width: 1280,
                height: 800,
                script: Some(SCRIPT.into()),
                shot,
                languages: vec!["de-DE".into()],
            });
        }

        fn in_dir(name: &str, what: &str, dir: &Path) -> Helper {
            Helper::with(name, dir, &[(FAKE, what)])
        }

        /// A helper in the runtime folder `dir`, with the variables `vars`.
        fn with(name: &str, dir: &Path, vars: &[(&str, &str)]) -> Helper {
            let log = dir.join(format!("{name}.log"));
            let mut child = Command::new(env!("CARGO_BIN_EXE_notes-vault-web"))
                .env("XDG_RUNTIME_DIR", dir)
                .envs(vars.iter().copied())
                .env(LOG, &log)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .unwrap();
            let stdout = child.stdout.take().unwrap();
            let (send, lines) = mpsc::channel();
            std::thread::spawn(move || {
                for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                    if send.send(line).is_err() {
                        break;
                    }
                }
            });
            Helper {
                pid: child.id() as i32,
                stdin: child.stdin.take(),
                child,
                lines,
                dir: dir.to_path_buf(),
                log,
                own_dir: None,
            }
        }

        /// Start the fake driver (this program).
        fn start(&mut self) {
            self.say(&ToHelper::Start {
                driver: Driver::Ladybird,
                program: std::env::current_exe().unwrap().to_string_lossy().into(),
                width: 1280,
                height: 800,
                script: None,
                shot: None,
                // (the last is no tag: left out)
                languages: ["de-DE", "de", "en", "x\"}"].map(String::from).to_vec(),
            });
        }

        fn say(&mut self, message: &ToHelper) {
            let stdin = self.stdin.as_mut().expect("stdin open");
            writeln!(stdin, "{}", line(message)).unwrap();
            stdin.flush().unwrap();
        }

        fn answer(&self) -> FromHelper {
            let text = self.lines.recv_timeout(WAIT).expect("an answer in time");
            parse(&text).unwrap_or_else(|| panic!("no answer: {text}"))
        }

        fn close(&mut self) {
            self.stdin = None;
        }

        /// It ended by itself within `limit`, as the app wants it: else it is killed, as
        /// the app does then, and the test fails.
        fn ended_within(&mut self, limit: Duration) {
            let started = Instant::now();
            while self.child.try_wait().unwrap().is_none() {
                if started.elapsed() >= limit {
                    let _ = self.child.kill();
                    let _ = self.child.wait();
                    let left = session(self.pid);
                    panic!("the helper was not gone after {limit:?}; left: {left:?}");
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        }

        /// It ended by itself, in time.
        fn ended(&mut self) -> ExitStatus {
            let started = Instant::now();
            loop {
                if let Some(status) = self.child.try_wait().unwrap() {
                    return status;
                }
                assert!(started.elapsed() < WAIT, "the helper did not end");
                std::thread::sleep(Duration::from_millis(10));
            }
        }

        fn folder(&self) -> PathBuf {
            self.dir
                .join("notes-vault")
                .join(format!("web-{}", self.pid))
        }

        /// No process of its session is left, and its folder is gone.
        fn nothing_left(&self) {
            let left = session(self.pid);
            assert!(left.is_empty(), "left of the session: {left:?}");
            assert!(!self.folder().exists(), "{:?}", self.folder());
            let sockets: Vec<_> = std::fs::read_dir(self.dir.join("webdriver"))
                .map(|d| d.flatten().map(|e| e.file_name()).collect())
                .unwrap_or_default();
            assert!(sockets.is_empty(), "sockets left: {sockets:?}");
        }

        fn log(&self) -> String {
            std::fs::read_to_string(&self.log).unwrap_or_default()
        }
    }

    impl Drop for Helper {
        /// (where the test failed: nothing of it is left all the same)
        fn drop(&mut self) {
            self.stdin = None;
            let started = Instant::now();
            while self.child.try_wait().ok().flatten().is_none()
                && started.elapsed() < Duration::from_secs(3)
            {
                std::thread::sleep(Duration::from_millis(10));
            }
            let _ = self.child.kill();
            let _ = self.child.wait();
            for (pid, _) in session(self.pid) {
                kill(pid);
            }
        }
    }

    /// The processes of a test that are not the helper's: ended at the end of the test.
    #[derive(Default)]
    struct Keep {
        pids: Vec<i32>,
    }

    impl Keep {
        /// A process that waits, with `args` on its command line, and `XDG_DATA_DIRS` set
        /// to `dirs` where given.
        fn sleeper(&mut self, args: &[&std::ffi::OsStr], dirs: Option<&str>) -> i32 {
            let mut command = Command::new(std::env::current_exe().unwrap());
            if let Some(dirs) = dirs {
                command.env("XDG_DATA_DIRS", dirs);
            }
            let child = command
                .args(args)
                .env(SLEEPER, "1")
                .stdin(Stdio::null())
                .spawn()
                .unwrap();
            let pid = child.id() as i32;
            self.pids.push(pid);
            // (reaped once it ends, so that it is not left a zombie)
            std::thread::spawn(move || {
                let mut child = child;
                let _ = child.wait();
            });
            pid
        }
    }

    impl Keep {
        /// A process in a session whose leader is gone: the session's id, and the process.
        fn orphan(&mut self) -> (u32, i32) {
            let leader = Command::new("setsid")
                .args(["sh", "-c", "\"$0\" </dev/null >/dev/null 2>&1 & echo $!"])
                .arg(std::env::current_exe().unwrap())
                .env(SLEEPER, "1")
                .stdout(Stdio::piped())
                .spawn()
                .unwrap();
            let session = leader.id();
            let out = leader.wait_with_output().unwrap();
            let pid: i32 = String::from_utf8_lossy(&out.stdout).trim().parse().unwrap();
            self.pids.push(pid);
            (session, pid)
        }
    }

    impl Drop for Keep {
        fn drop(&mut self) {
            for &pid in &self.pids {
                if alive(pid) {
                    kill(pid);
                }
            }
        }
    }

    // ---- processes ----

    /// The processes of the session `id`, not over.
    fn session(id: i32) -> Vec<(i32, String)> {
        let Ok(dir) = std::fs::read_dir("/proc") else {
            return Vec::new();
        };
        dir.flatten()
            .filter_map(|e| e.file_name().to_str()?.parse::<i32>().ok())
            .filter_map(|pid| {
                let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
                let rest = &stat[stat.rfind(')')? + 1..];
                let mut fields = rest.split_whitespace();
                let state = fields.next()?;
                let sid: i32 = fields.nth(2)?.parse().ok()?;
                (sid == id && state != "Z" && state != "X").then_some((pid, stat))
            })
            .collect()
    }

    /// Whether `pid` is a process that is not over.
    fn alive(pid: i32) -> bool {
        std::fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|stat| {
            stat.rfind(')')
                .and_then(|at| stat[at + 1..].split_whitespace().next())
                .is_some_and(|state| state != "Z" && state != "X")
        })
    }

    fn kill(pid: i32) {
        let _ = Command::new("kill")
            .args(["-KILL", &pid.to_string()])
            .stderr(Stdio::null())
            .status();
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

    // ---- the fake Obscura ----

    /// Be `obscura`: `--version` tells one (`no-version`: none), `fetch` prints what the
    /// real one prints for the wrapped script, from the address: `unreachable` is not
    /// reached, `download` is no page, `throws` fails the script, `tall` is 20 000 pixels
    /// tall and `short` 500, `elsewhere` ends at another address in a second run, `hang`
    /// never ends (and starts two children, one that does not end at `SIGTERM`). It notes
    /// what it was given: its arguments, and whether its environment is the one wanted.
    fn fake_obscura(what: &str) -> ExitCode {
        let args: Vec<String> = std::env::args().skip(1).collect();
        let mut log = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(std::env::var_os(LOG).expect("a log"))
            .unwrap();
        let mut note = |text: &str| {
            let _ = writeln!(log, "{text}");
        };
        // (none of the user's settings of Obscura: the size of the picture alone, the helper's)
        if std::env::vars().all(|(k, _)| {
            !k.starts_with("OBSCURA_") || k == "OBSCURA_SHOT_W" || k == "OBSCURA_SHOT_H"
        }) {
            note("clean ok");
        }
        // (started in an empty folder of the helper's folder, with its home and its token)
        let runs = std::env::current_dir().unwrap();
        let folder = runs.parent().unwrap().to_path_buf();
        if runs.file_name().is_some_and(|n| n == "runs")
            && std::fs::read_dir(&runs).unwrap().next().is_none()
        {
            note("runs ok");
        }
        if std::env::var_os("HOME").is_some_and(|h| Path::new(&h) == folder.join("home")) {
            note("home ok");
        }
        let token = std::fs::read_to_string(folder.join("token")).unwrap_or_default();
        let mark = format!("{}/token-{token}", folder.display());
        if !token.is_empty()
            && std::env::var("XDG_DATA_DIRS").is_ok_and(|d| d.split(':').any(|d| d == mark))
        {
            note("mark ok");
        }
        if args == ["--version"] {
            note("version");
            if what == "no-version" {
                return ExitCode::FAILURE;
            }
            println!("obscura 0.2.9-test");
            return ExitCode::SUCCESS;
        }
        note(&format!("fetch {}", serde_json::to_string(&args).unwrap()));
        let after = |flag: &str| {
            args.iter()
                .position(|a| a == flag)
                .and_then(|at| args.get(at + 1))
                .cloned()
        };
        let url = after("--").expect("the address after --");
        if url.contains("://192.168.") && !args.iter().any(|a| a == "--allow-private-network") {
            eprintln!(
                "Error: Failed to navigate to {url}: Network error: Request blocked: Access to private/internal IP address 192.168.1.2 is not allowed"
            );
            return ExitCode::FAILURE;
        }
        if url.contains("unreachable") {
            eprintln!("Fetching {url}...\n\u{1b}[33m WARN\u{1b}[0m noise");
            eprintln!("Error: Failed to navigate to {url}: dns error");
            eprintln!("Local/private network access is blocked.");
            return ExitCode::FAILURE;
        }
        if url.contains("hang") {
            for script in ["exec sleep 600", "trap '' TERM; exec sleep 600"] {
                let child = std::os::unix::process::CommandExt::process_group(
                    Command::new("sh").args(["-c", script]).stdin(Stdio::null()),
                    0,
                )
                .spawn()
                .unwrap();
                note(&format!("child {}", child.id()));
                std::thread::spawn(move || {
                    let mut child = child;
                    let _ = child.wait();
                });
            }
            loop {
                std::thread::sleep(Duration::from_secs(60));
            }
        }
        let var = |name: &str| std::env::var(name).unwrap_or_default();
        let (width, height) = (var("OBSCURA_SHOT_W"), var("OBSCURA_SHOT_H"));
        let at = if url.contains("elsewhere") && height != "800" {
            "https://elsewhere.test/".to_string()
        } else if url.ends_with("#after") {
            url.clone()
        } else {
            format!("{url}#after")
        };
        let tall = if url.contains("tall") {
            20000
        } else if url.contains("short") {
            500
        } else {
            2000
        };
        let inner = serde_json::json!({
            "url": at,
            "kind": if url.contains("download") { "application/zip" } else { "text/html" },
            "height": tall,
            "value": "{\"title\":\"T\"}",
            "error": if url.contains("throws") { Some("boom") } else { None },
        })
        .to_string();
        match after("--screenshot") {
            Some(file) => {
                std::fs::write(file, format!("png {width}x{height}")).unwrap();
                println!(
                    "{}",
                    serde_json::json!({"evaluation": inner, "captureState": {}})
                );
            }
            None => println!("{inner}"),
        }
        ExitCode::SUCCESS
    }

    // ---- the fake driver ----

    /// Be `ladybird-driver`: on the port it is given, answer WebDriver one call at a time.
    /// `what`: `die-at-url` ends it in the middle of its answer to loading a page,
    /// `hang-at-url` never answers that, `slow-listen` listens 50 ms after its start.
    fn fake_driver(what: &str) {
        let args: Vec<String> = std::env::args().collect();
        let after = |flag: &str| {
            args.iter()
                .position(|a| a == flag)
                .and_then(|at| args.get(at + 1))
                .cloned()
        };
        let mut log = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(std::env::var_os(LOG).expect("a log"))
            .unwrap();
        let mut note = |text: &str| {
            let _ = writeln!(log, "{text}");
        };
        if args.iter().any(|a| a == "--headless")
            && after("--listen-address").as_deref() == Some("127.0.0.1")
            && after("--profile-path").is_some_and(|p| Path::new(&p).is_absolute())
        {
            note("flags ok");
        }
        // (its profile, and the home it is given: in the helper's folder; the profile asks
        // in the languages it was told)
        let profile = PathBuf::from(after("--profile-path").unwrap_or_default());
        let settings = std::fs::read_to_string(profile.join("config/Settings.json"));
        if settings.ok().as_deref() == Some(r#"{"languages":["de-DE","de","en"]}"#) {
            note("languages ok");
        }
        let profiles = profile.parent().unwrap_or(&profile).display().to_string();
        let home = std::env::var("HOME").unwrap_or_default();
        let homes = [
            ("XDG_CONFIG_HOME", "/.config"),
            ("XDG_DATA_HOME", "/.local/share"),
            ("XDG_CACHE_HOME", "/.cache"),
            ("XDG_DOWNLOAD_DIR", "/Downloads"),
        ];
        if home == format!("{profiles}/home")
            && homes
                .iter()
                .all(|(var, end)| std::env::var(var).ok() == Some(format!("{home}{end}")))
        {
            note("home ok");
        }
        let port: u16 = after("--port")
            .and_then(|p| p.parse().ok())
            .expect("a port");
        // two children in groups of their own, as Ladybird's are; one does not end at SIGTERM
        for script in ["exec sleep 600", "trap '' TERM; exec sleep 600"] {
            let child = std::os::unix::process::CommandExt::process_group(
                Command::new("sh").args(["-c", script]).stdin(Stdio::null()),
                0,
            )
            .spawn()
            .unwrap();
            note(&format!("child {}", child.id()));
            // (reaped where it ends while this one runs)
            std::thread::spawn(move || {
                let mut child = child;
                let _ = child.wait();
            });
        }
        // its socket, as Ladybird's driver makes it (and deletes it where its session is
        // closed, not where it is killed)
        note(&format!("driver {}", std::process::id()));
        let runtime = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR").expect("a runtime folder"));
        let socket = runtime
            .join("webdriver")
            .join(format!("session_{}_s1", std::process::id()));
        std::fs::create_dir_all(socket.parent().unwrap()).unwrap();
        std::fs::write(&socket, "").unwrap();
        if what == "slow-listen" {
            std::thread::sleep(Duration::from_millis(50));
        }
        let server = std::net::TcpListener::bind(("127.0.0.1", port)).unwrap();
        let (mut at, mut height) = (String::new(), 800);
        for stream in server.incoming() {
            let Ok(mut stream) = stream else { continue };
            let Some((method, path, body)) = request(&mut stream) else {
                continue;
            };
            note(format!("{method} {path} {body}").trim_end());
            let ok = |value: serde_json::Value| (200, serde_json::json!({ "value": value }));
            let (status, answer) = match (method.as_str(), path.as_str()) {
                ("GET", "/status") => ok(serde_json::json!({"ready": true})),
                ("POST", "/session") => {
                    ok(serde_json::json!({"sessionId": "s1", "capabilities": {}}))
                }
                ("POST", "/session/s1/window/rect") => {
                    let rect: serde_json::Value = serde_json::from_str(&body).unwrap();
                    height = rect["height"].as_u64().unwrap();
                    ok(serde_json::json!({"width": 1280, "height": height}))
                }
                ("POST", "/session/s1/url") => {
                    if what == "die-at-url" {
                        let _ = stream
                            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\n{\"va");
                        let _ = stream.flush();
                        std::process::exit(3);
                    }
                    if what == "hang-at-url" {
                        loop {
                            std::thread::sleep(Duration::from_secs(60));
                        }
                    }
                    let url: serde_json::Value = serde_json::from_str(&body).unwrap();
                    at = url["url"].as_str().unwrap().to_string();
                    ok(serde_json::Value::Null)
                }
                ("GET", "/session/s1/url") => {
                    if at.contains("unreachable") {
                        ok("about:error".into())
                    } else if at.contains("download") {
                        ok("about:blank".into())
                    } else {
                        ok(format!("{at}#after").into())
                    }
                }
                ("POST", "/session/s1/execute/sync") => {
                    if body.contains("throw") {
                        (
                            500,
                            serde_json::json!({"value": {"error": "javascript error", "message": "boom", "stacktrace": ""}}),
                        )
                    } else if body.contains("scrollHeight") {
                        // (a page taller than the picture of a whole page may be)
                        ok(20_000.into())
                    } else if body.contains("document.title") {
                        ok("Can’t reach unreachable.test".into())
                    } else {
                        ok("{\"title\":\"T\"}".into())
                    }
                }
                // (what the window shows, as tall as it is; a page that goes on to
                // another address by itself as its picture is taken)
                ("GET", "/session/s1/screenshot") => {
                    if what == "moves-at-shot" {
                        at = "https://example.org/elsewhere".into();
                    }
                    ok(b64(format!("view {height}").as_bytes()).into())
                }
                ("DELETE", "/session/s1") => {
                    let _ = std::fs::remove_file(&socket);
                    ok(serde_json::Value::Null)
                }
                _ => (
                    404,
                    serde_json::json!({"value": {"error": "unknown command", "message": path}}),
                ),
            };
            let answer = answer.to_string();
            let _ = write!(
                stream,
                "HTTP/1.1 {status} X\r\nContent-Type: application/json; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{answer}",
                answer.len()
            );
        }
    }

    /// An HTTP request: its method, path and body.
    fn request(stream: &mut std::net::TcpStream) -> Option<(String, String, String)> {
        let mut reader = BufReader::new(stream.try_clone().ok()?);
        let mut first = String::new();
        reader.read_line(&mut first).ok()?;
        let mut parts = first.split_whitespace();
        let (method, path) = (parts.next()?.to_string(), parts.next()?.to_string());
        let mut length = 0;
        loop {
            let mut header = String::new();
            reader.read_line(&mut header).ok()?;
            let header = header.trim_end();
            if header.is_empty() {
                break;
            }
            if let Some((name, value)) = header.split_once(':')
                && name.eq_ignore_ascii_case("content-length")
            {
                length = value.trim().parse().ok()?;
            }
        }
        let mut body = vec![0; length];
        reader.read_exact(&mut body).ok()?;
        Some((method, path, String::from_utf8(body).ok()?))
    }

    fn b64(bytes: &[u8]) -> String {
        match FromHelper::shot(bytes, "") {
            FromHelper::Shot { png, .. } => png,
            _ => unreachable!(),
        }
    }
}
