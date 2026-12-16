//! The program that keeps Ladybird for one request of the agent's web tools on Linux
//! (LINUXWEBVIEWPLAN §4.2): the app starts it, says `Start`, then one message at a time
//! (`notes_web::proto`, a JSON value a line on stdin and stdout), and ends it with `End` or
//! by closing its stdin. At `Start` it takes a session of its own, starts
//! `ladybird-driver` on a free port of 127.0.0.1 with a profile in a folder of its own, and
//! opens a WebDriver session; each message is a call or two to that driver. At its end —
//! `End`, a failure, its stdin closed, also while a call to the driver waits — the
//! WebDriver session is closed, every process of its session ended and the folder deleted.
//! It holds no rules: those are `notes_web::Host`'s.

#[cfg(target_os = "linux")]
mod driver;
#[cfg(target_os = "linux")]
mod session;

use std::process::ExitCode;

#[cfg(target_os = "linux")]
fn main() -> ExitCode {
    use notes_web::proto::{self, ToHelper};
    use std::io::BufRead;
    use std::sync::mpsc;

    let (lines, messages) = mpsc::channel::<String>();
    // (this thread does nothing but read: where the app closes the pipe — it ended, or gave
    // the request up — all ends, also while the other thread waits on the driver)
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines() {
            let Ok(line) = line else { break };
            if lines.send(line).is_err() {
                break;
            }
        }
        session::end(0)
    });
    let mut browser: Option<driver::Ladybird> = None;
    let mut first = true;
    while let Ok(line) = messages.recv() {
        let Some(message) = proto::parse::<ToHelper>(&line) else {
            if first {
                eprintln!(
                    "notes-vault-web drives a browser for Notes Vault, which starts it; it is not run by hand."
                );
            }
            fail("The helper was told something that is no message.".into());
        };
        first = false;
        let answer = match (message, browser.as_mut()) {
            (ToHelper::End, _) => session::end(0),
            (
                ToHelper::Start {
                    driver,
                    program,
                    width,
                    height,
                    languages,
                    ..
                },
                None,
            ) => match driver {
                proto::Driver::Ladybird => {
                    match driver::Ladybird::start(&program, width, height, &languages) {
                        Ok(started) => {
                            browser = Some(started);
                            continue;
                        }
                        Err(why) => fail(why),
                    }
                }
                // (LINUXWEBVIEWPLAN step 2a)
                proto::Driver::Obscura => {
                    fail("This helper cannot drive Obscura yet: choose Ladybird.".into())
                }
            },
            (ToHelper::Start { .. }, Some(_)) => fail("The browser was started already.".into()),
            (_, None) => fail("The browser was not started: `Start` comes first.".into()),
            (ToHelper::Load { url }, Some(browser)) => browser.load(&url),
            (ToHelper::Eval { script }, Some(browser)) => browser.eval(&script),
            (ToHelper::Shoot { whole }, Some(browser)) => browser.shoot(whole),
        };
        match answer {
            Ok(answer) => say(&answer),
            Err(why) => fail(why),
        }
    }
    session::end(0)
}

/// Say `answer` to the app; where it is not there to hear it, all ends.
#[cfg(target_os = "linux")]
fn say(answer: &notes_web::proto::FromHelper) {
    use std::io::Write;
    let mut out = std::io::stdout().lock();
    let said = writeln!(out, "{}", notes_web::proto::line(answer)).and_then(|()| out.flush());
    if said.is_err() {
        session::end(1);
    }
}

/// Say what went wrong, and end: the app starts a new helper for its next request.
#[cfg(target_os = "linux")]
fn fail(text: String) -> ! {
    say(&notes_web::proto::FromHelper::Failed { text });
    session::end(1)
}

#[cfg(not(target_os = "linux"))]
fn main() -> ExitCode {
    eprintln!(
        "notes-vault-web drives Ladybird for Notes Vault on Linux; on this system it does nothing."
    );
    ExitCode::FAILURE
}
