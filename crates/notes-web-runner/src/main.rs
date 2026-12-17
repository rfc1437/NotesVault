//! The program that keeps the browser for one request of the agent's web tools on Linux
//! (LINUXWEBVIEWPLAN §4.2, §9): the app starts it, says `Start`, then one message at a time
//! (`notes_web::proto`, a JSON value a line on stdin and stdout), and ends it with `End` or
//! by closing its stdin. At `Start` it takes a session of its own and makes a folder of its
//! own. Ladybird: it starts `ladybird-driver` on a free port of 127.0.0.1 with a profile in
//! that folder, and opens a WebDriver session; each message is a call or two to that
//! driver. Obscura: each page is one run of `obscura fetch` (`obscura`). At its end —
//! `End`, a failure, its stdin closed, also while a call to the driver waits — the
//! WebDriver session is closed, every process of its session ended and the folder deleted.
//! It holds no rules: those are `notes_web::Host`'s.

#[cfg(target_os = "linux")]
mod driver;
#[cfg(target_os = "linux")]
mod obscura;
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
    let mut browser: Option<Browser> = None;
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
                    script,
                    shot,
                    languages,
                },
                None,
            ) => {
                let started = match driver {
                    proto::Driver::Ladybird => {
                        driver::Ladybird::start(&program, width, height, &languages)
                            .map(Browser::Ladybird)
                    }
                    // (it asks pages in its own languages: it has no setting for them)
                    proto::Driver::Obscura => {
                        obscura::Obscura::start(&program, width, height, script, shot)
                            .map(Browser::Obscura)
                    }
                };
                match started {
                    Ok(started) => {
                        browser = Some(started);
                        continue;
                    }
                    Err(why) => fail(why),
                }
            }
            (ToHelper::Start { .. }, Some(_)) => fail("The browser was started already.".into()),
            (_, None) => fail("The browser was not started: `Start` comes first.".into()),
            // (Ladybird has no guard of private addresses: the app's rules are all there is)
            (ToHelper::Load { url, .. }, Some(Browser::Ladybird(b))) => b.load(&url),
            (ToHelper::Load { url, local }, Some(Browser::Obscura(b))) => b.load(&url, local),
            (ToHelper::Eval { script }, Some(Browser::Ladybird(b))) => b.eval(&script),
            (ToHelper::Eval { script }, Some(Browser::Obscura(b))) => b.eval(&script),
            (ToHelper::Shoot { whole }, Some(Browser::Ladybird(b))) => b.shoot(whole),
            (ToHelper::Shoot { whole }, Some(Browser::Obscura(b))) => b.shoot(whole),
        };
        match answer {
            Ok(answer) => say(&answer),
            Err(why) => fail(why),
        }
    }
    session::end(0)
}

/// The browser started at `Start`.
#[cfg(target_os = "linux")]
enum Browser {
    Ladybird(driver::Ladybird),
    Obscura(obscura::Obscura),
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
