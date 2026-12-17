//! The web for the agent: a page loaded in a browser, and read as Markdown
//! (WEBSCRAPEPLAN §5.2). The core asks for pages by its `notes_core::web::Host`; the `Host`
//! here is one on a `Browser` — a `wry` view in the window on Windows and macOS, Ladybird
//! started for each request on Linux (LINUXWEBVIEWPLAN) — and keeps what is the same for
//! every browser: one request at a time, its time limits, the rules of the addresses, and
//! the script that reads a page (`EXTRACT`).
//!
//! Nothing here waits. A browser is told what to do and says what happened when it is
//! asked (`Browser::poll`); the frontend pumps the host (`Host::pump`) when it was woken,
//! and when the host said it wants to be pumped again.
use notes_core::web::{Page, Picture, Request, Shot, allowed_end, allowed_start, unwrap_redirect};
use std::collections::VecDeque;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant};

#[cfg(target_os = "linux")]
pub mod ladybird;
#[cfg(target_os = "linux")]
pub mod obscura;
pub mod picture;
pub mod proto;
mod rules;

#[cfg(test)]
mod tests;

/// The script that reads a page: a function, called as `(…)()`, that gives
/// `JSON.stringify({title, url, markdown})` — or `{error}` (WEBSCRAPEPLAN §5.3).
pub const EXTRACT: &str = include_str!("extract.js");

/// The script as a browser runs it: the function, called — every page read alike.
pub fn extract_call() -> String {
    format!("({})()", EXTRACT.trim())
}

/// The script as a browser runs it for the page of `request`: called with the rules of the
/// engine of a search, where that engine has any (`rules`); else `extract_call`.
pub fn extract_for(request: &Request) -> String {
    match rules::rule_for(request) {
        // (on lines of their own: a comment at the end of either would take what follows)
        Some(rule) => format!("({}\n)(\n{rule}\n)", EXTRACT.trim()),
        None => extract_call(),
    }
}

/// How long a page may take to say it has loaded.
pub const LOADING: Duration = Duration::from_secs(20);
/// How long a page that has loaded is given to draw what its scripts draw.
pub const SETTLING: Duration = Duration::from_millis(800);
/// How long the script that reads it may take.
pub const EXTRACTING: Duration = Duration::from_secs(5);
/// How long a picture of it may take.
pub const SHOOTING: Duration = Duration::from_secs(10);
/// How long the picture may take to be brought within its bounds (`picture::fit`).
pub const SCALING: Duration = Duration::from_secs(10);
/// How often the host wants to be pumped while it does that: its thread wakes nobody.
const SCALING_LOOK: Duration = Duration::from_millis(20);

/// How tall a picture of a whole page is at most, as the browser takes it, in pixels
/// (WEBSCRAPEPLAN §5.2): the height a picture is cut at (`picture::fit`).
pub const WHOLE_MAX: u32 = notes_core::web::SHOT_HEIGHT;

/// How much of the Markdown of a page is held at most, in characters, as the script cuts it.
pub const MARKDOWN_MAX: usize = 400_000;

/// Give the core the browser of this system for the agent's web tools, where there is one
/// to give (Linux: Ladybird or Obscura, `ladybird::setup`), by the settings as they stand and again
/// where they change. The window calls it once its settings are read, the terminal at its
/// start; each pumps the host through `Core::tick`. Elsewhere it gives nothing here (the
/// window of Windows and macOS has its own: WEBSCRAPEPLAN §5.2a).
pub fn install(core: &mut notes_core::app::Core) {
    #[cfg(target_os = "linux")]
    {
        core.web_setup = Some(ladybird::setup);
        ladybird::setup(core);
    }
    #[cfg(not(target_os = "linux"))]
    let _ = core;
}

/// What a browser tells of what it was asked to do (`Browser::poll`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// The page has loaded, and stands at this address (after its redirects).
    Loaded { url: String },
    /// What the script gave: its value as JSON text, or why there is none.
    Value(Result<String, String>),
    /// The picture, with the address of the page it shows; or why there is none.
    Shot(Result<Taken, String>),
    /// What it was doing went wrong as a whole: the page, or the browser itself.
    Failed(String),
}

/// A picture as the browser took it (PNG, or any form `image` reads), and the address the
/// page stood at while it was taken: the same before and after (the browser says why there
/// is none where it went on meanwhile).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Taken {
    pub url: String,
    pub bytes: Vec<u8>,
}

/// A browser a page is loaded in, for one request at a time. Its calls never wait: each
/// starts what it says, and what came of it is handed out by `poll`, in later calls. It is
/// dropped where the host has no more use for it: after a request that went wrong, after
/// a time without requests (`Host::new`'s `keep`) — or after every request, where it
/// costs nothing to start (Linux).
pub trait Browser {
    /// Load the page of `request` (its address was checked: `allowed_start`). What it
    /// wants of the page beside its text (`Request::screenshot`) is told with it, for a
    /// browser that does all of it in one go.
    fn load(&mut self, request: &Request);
    /// Run `script` on the page, a function called (`extract_for`): its value comes as
    /// `Event::Value`.
    fn eval(&mut self, script: &str);
    /// Take a picture of the page: what a window shows of it, or all of it (`whole`).
    fn shoot(&mut self, whole: bool);
    /// What happened since the last call, one at a time; none: nothing.
    fn poll(&mut self) -> Option<Event>;
}

/// Where a request stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Loading,
    Settling,
    Extracting,
    Shooting,
    /// the picture is brought within its bounds, on a thread of its own (`Job::scaling`)
    Scaling,
}

impl Step {
    /// How long it may last.
    fn limit(self) -> Duration {
        match self {
            Step::Loading => LOADING,
            Step::Settling => SETTLING,
            Step::Extracting => EXTRACTING,
            Step::Shooting => SHOOTING,
            Step::Scaling => SCALING,
        }
    }
}

/// The request that runs.
struct Job {
    ticket: u64,
    request: Request,
    step: Step,
    /// since when it is at `step`
    since: Instant,
    /// the page as far as it was read
    page: Option<Page>,
    /// what the thread that brings its picture within the bounds gives (`Step::Scaling`)
    scaling: Option<Receiver<Result<Picture, String>>>,
}

/// What makes a browser where one is needed, or why there is none.
pub type Start<B> = Box<dyn FnMut() -> Result<B, String>>;

/// The host of the web on a browser (`notes_core::web::Host`): the pages asked for are
/// loaded one after the other, each through its steps and their time limits.
pub struct Host<B: Browser> {
    start: Start<B>,
    /// how long a browser is kept without a request; zero: it is dropped after each one
    keep: Duration,
    browser: Option<B>,
    /// since when it has had nothing to do
    idle: Option<Instant>,
    queue: VecDeque<(u64, Request)>,
    job: Option<Job>,
    /// the answers there are, not yet taken
    ready: Vec<(u64, Result<Page, String>)>,
    tickets: u64,
    /// the address the last page of the browser there is was asked by, and the one it
    /// ended at: a page that is still that one where another was asked for is none of the
    /// next request's (a browser that is kept once went on showing the page before:
    /// LINUXWEBVIEWPLAN §7)
    last: Option<(String, String)>,
}

impl<B: Browser> Host<B> {
    /// A host whose browsers `start` makes, each kept `keep` after its last request.
    pub fn new(start: Start<B>, keep: Duration) -> Host<B> {
        Host {
            start,
            keep,
            browser: None,
            idle: None,
            queue: VecDeque::new(),
            job: None,
            ready: vec![],
            tickets: 0,
            last: None,
        }
    }

    /// The browsers from now on are made by `start`; the request that runs keeps its own.
    pub fn restart_with(&mut self, start: Start<B>) {
        self.start = start;
    }

    /// Whether a browser is there now.
    pub fn has_browser(&self) -> bool {
        self.browser.is_some()
    }

    /// Take in what the browser did, move the request that runs on where it is due, and
    /// start the next one. When it wants to be pumped again at the latest (a time limit,
    /// the end of settling, a browser to drop); none: not before it is woken.
    pub fn pump(&mut self, now: Instant) -> Option<Duration> {
        // (a browser whose idle time is over is not used for what was asked since)
        self.drop_idle(now);
        loop {
            if self.job.is_none() && !self.begin(now) {
                break;
            }
            let before = self.job.as_ref().map(|j| (j.ticket, j.step));
            self.step(now);
            // (on with the next request, and with what the browser said since)
            if self.job.as_ref().map(|j| (j.ticket, j.step)) == before {
                break;
            }
        }
        self.drop_idle(now);
        match (&self.job, self.idle) {
            (Some(job), _) => {
                let left = (job.since + job.step.limit()).saturating_duration_since(now);
                Some(match job.step {
                    Step::Scaling => left.min(SCALING_LOOK),
                    _ => left,
                })
            }
            (None, Some(since)) if self.browser.is_some() => {
                Some((since + self.keep).saturating_duration_since(now))
            }
            _ => None,
        }
    }

    /// The browser goes where it has had nothing to do for `keep`; where it has nothing to
    /// do, that time starts now.
    fn drop_idle(&mut self, now: Instant) {
        if self.job.is_none() && self.browser.is_some() {
            let since = *self.idle.get_or_insert(now);
            if now.saturating_duration_since(since) >= self.keep {
                (self.browser, self.idle) = (None, None);
            }
        }
    }

    /// Start the next request there is. False: there is none.
    fn begin(&mut self, now: Instant) -> bool {
        while let Some((ticket, request)) = self.queue.pop_front() {
            let checked = allowed_start(&request);
            let url = match checked {
                Ok(url) => url,
                Err(why) => {
                    self.ready
                        .push((ticket, Err(format!("This address is not opened: {why}"))));
                    continue;
                }
            };
            if self.browser.is_none() {
                match (self.start)() {
                    // (a browser just made shows no page before)
                    Ok(browser) => (self.browser, self.last) = (Some(browser), None),
                    Err(why) => {
                        self.ready.push((
                            ticket,
                            Err(format!("The browser could not be started: {why}")),
                        ));
                        continue;
                    }
                }
            }
            let browser = self.browser.as_mut().expect("a browser, made above");
            // (what it still had to say of the request before is of nobody's)
            while browser.poll().is_some() {}
            let request = Request { url, ..request };
            browser.load(&request);
            self.idle = None;
            self.job = Some(Job {
                ticket,
                request,
                step: Step::Loading,
                since: now,
                page: None,
                scaling: None,
            });
            return true;
        }
        false
    }

    /// Move the request that runs on by what the browser said, and by the time.
    // (what the browser said is taken in before the time is looked at: a page that did
    // load is given, also where the frontend pumps late)
    fn step(&mut self, now: Instant) {
        while let Some(event) = self.browser.as_mut().and_then(Browser::poll) {
            let Some(job) = self.job.as_mut() else {
                return;
            };
            match (job.step, event) {
                // (a picture that could not be taken leaves the text that was read)
                (Step::Shooting, Event::Failed(why)) => {
                    no_picture(job, &why);
                    self.browser = None;
                    return self.done();
                }
                (_, Event::Failed(why)) => {
                    return self.fail(format!("The browser could not load the page: {why}"));
                }
                (Step::Loading, Event::Loaded { url }) => {
                    if still(&self.last, &job.request.url, &url) {
                        return self
                            .fail("The browser still showed the page before. Try again.".into());
                    }
                    match allowed_end(&job.request, &url) {
                        Ok(url) => {
                            job.page = Some(Page {
                                url,
                                title: String::new(),
                                markdown: String::new(),
                                shot: None,
                            });
                            (job.step, job.since) = (Step::Settling, now);
                        }
                        Err(why) => return self.refused(&why),
                    }
                }
                // (the page went elsewhere after it loaded: nothing of the request is given
                // where that is an address that is not opened)
                (_, Event::Loaded { url }) => {
                    if let Err(why) = allowed_end(&job.request, &url) {
                        return self.refused(&why);
                    }
                }
                (Step::Extracting, Event::Value(value)) => {
                    let read = value.ok().and_then(|json| read(&json));
                    let Some(read) = read else {
                        return self.fail("The text of the page could not be read.".into());
                    };
                    if still(&self.last, &job.request.url, &read.url) {
                        return self
                            .fail("The browser still showed the page before. Try again.".into());
                    }
                    // (a page that went elsewhere by itself since it loaded is checked again)
                    let url = match allowed_end(&job.request, &read.url) {
                        Ok(url) => url,
                        Err(why) => return self.refused(&why),
                    };
                    let page = job.page.get_or_insert_with(|| Page {
                        url: String::new(),
                        title: String::new(),
                        markdown: String::new(),
                        shot: None,
                    });
                    (page.url, page.title, page.markdown) = (url, read.title, read.markdown);
                    match job.request.screenshot {
                        Shot::None => return self.done(),
                        shot => {
                            if let Some(browser) = self.browser.as_mut() {
                                browser.shoot(shot == Shot::Full);
                            }
                            (job.step, job.since) = (Step::Shooting, now);
                        }
                    }
                }
                (Step::Shooting, Event::Shot(shot)) => match shot {
                    Ok(Taken { url, bytes: raw }) => {
                        // (what the picture shows is held to the rules as the text is; and
                        // it is of the page the text was read of, or there is none)
                        let url = match allowed_end(&job.request, &url) {
                            Ok(url) => url,
                            Err(why) => return self.refused(&why),
                        };
                        if job.page.as_ref().is_none_or(|page| page.url != url) {
                            no_picture(
                                job,
                                "the page went on to another address before its picture was taken",
                            );
                            return self.done();
                        }
                        let whole = job.request.screenshot == Shot::Full;
                        let (tx, rx) = std::sync::mpsc::channel();
                        let started = std::thread::Builder::new()
                            .name("notes-web-picture".into())
                            .spawn(move || {
                                let _ = tx.send(picture::fit(&raw, whole));
                            });
                        if let Err(e) = started {
                            no_picture(job, &e.to_string());
                            return self.done();
                        }
                        (job.step, job.since, job.scaling) = (Step::Scaling, now, Some(rx));
                    }
                    Err(why) => {
                        no_picture(job, &why);
                        return self.done();
                    }
                },
                // (what comes out of turn — a value nobody asked for — is nothing to go by)
                _ => {}
            }
        }
        let Some(job) = self.job.as_mut() else {
            return;
        };
        if let Some(rx) = &job.scaling {
            let fitted = match rx.try_recv() {
                Ok(fitted) => Some(fitted),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => {
                    Some(Err("the picture could not be made smaller".into()))
                }
            };
            if let Some(fitted) = fitted {
                if let Some(page) = job.page.as_mut() {
                    page.shot = Some(fitted);
                }
                return self.done();
            }
        }
        if now < job.since + job.step.limit() {
            return;
        }
        match job.step {
            Step::Loading => self.fail("The page did not load in time.".into()),
            Step::Settling => {
                if let Some(browser) = self.browser.as_mut() {
                    browser.eval(&extract_for(&job.request));
                }
                (job.step, job.since) = (Step::Extracting, now);
            }
            Step::Extracting => self.fail("The text of the page could not be read in time.".into()),
            // (the text is given all the same, and said to be without its picture)
            Step::Shooting => {
                no_picture(job, "it was not taken in time");
                // (the browser may still be taking it: it is not asked anything more)
                self.browser = None;
                self.done();
            }
            // (its thread is let go: it ends by itself, and nobody hears it)
            Step::Scaling => {
                no_picture(job, "it was not made small enough in time");
                self.done();
            }
        }
    }

    /// The request that runs is over with its page.
    fn done(&mut self) {
        let Some(job) = self.job.take() else { return };
        let page = job.page.unwrap_or(Page {
            url: job.request.url.clone(),
            title: String::new(),
            markdown: String::new(),
            shot: None,
        });
        self.last = Some((job.request.url.clone(), page.url.clone()));
        self.ready.push((job.ticket, Ok(page)));
        if self.keep.is_zero() {
            self.browser = None;
        }
    }

    /// The request that runs is over without a page, for `why`: its browser goes with it,
    /// and whatever it was still doing.
    fn fail(&mut self, why: String) {
        let Some(job) = self.job.take() else { return };
        self.ready.push((job.ticket, Err(why)));
        (self.browser, self.last) = (None, None);
    }

    /// The page ended at an address that is not opened: nothing of it is given.
    fn refused(&mut self, why: &str) {
        self.fail(format!(
            "The page ended at an address that is not opened, and none of it is given: {why}"
        ));
    }
}

/// Whether the browser, asked for `asked`, still shows the page of the request before:
/// it is at the address that one ended at (`at`), and neither the same page was asked
/// for again nor is `at` the very address asked for. Addresses count the same without
/// their scheme and a `/` at their end. (Where two other addresses lead to one page, the
/// second is taken for the page before: a kept browser alone, which no system has — each
/// request has a browser of its own, Linux's and the `wry` view of the window alike.)
fn still(last: &Option<(String, String)>, asked: &str, at: &str) -> bool {
    let same = |a: &str, b: &str| {
        let plain = |u: &str| {
            let u = u.split_once("://").map_or(u, |(_, rest)| rest);
            u.trim_end_matches('/').to_ascii_lowercase()
        };
        plain(a) == plain(b)
    };
    last.as_ref().is_some_and(|(asked_before, ended)| {
        same(at, ended) && !same(asked, asked_before) && !same(asked, at)
    })
}

/// The page is given without its picture, and why (the end of a sentence).
fn no_picture(job: &mut Job, why: &str) {
    if let Some(page) = job.page.as_mut() {
        page.shot = Some(Err(why.to_string()));
    }
}

/// What the script read of a page.
struct Read {
    title: String,
    url: String,
    markdown: String,
}

/// What the script gave (`EXTRACT`), with the links of an engine taken apart; none where it
/// is not what the script gives, or says what went wrong.
fn read(json: &str) -> Option<Read> {
    // (a browser may hand the value on as a JSON text of the text the script made)
    let mut value: serde_json::Value = serde_json::from_str(json).ok()?;
    if let Some(inner) = value.as_str() {
        value = serde_json::from_str(inner).ok()?;
    }
    let text = |key: &str| value.get(key)?.as_str().map(str::to_string);
    let markdown: String = text("markdown")?.chars().take(MARKDOWN_MAX).collect();
    Some(Read {
        title: text("title").unwrap_or_default(),
        url: text("url")?,
        markdown: unwrap_links(&markdown),
    })
}

/// `markdown` with the destination of every link (`](…)`, and `<…>` where the link had no
/// text) that leads through a search engine put as the address it leads to
/// (`unwrap_redirect`).
pub fn unwrap_links(markdown: &str) -> String {
    let mut out = String::with_capacity(markdown.len());
    let mut rest = markdown;
    // (one pass: from where the last link ended, `seen` bytes of `rest` hold none)
    let mut seen = 0;
    while let Some(at) = rest[seen..].find([']', '<']).map(|i| seen + i) {
        let open = if rest[at..].starts_with("](") {
            2
        } else if rest[at..].starts_with("<http") {
            1
        } else {
            seen = at + 1;
            continue;
        };
        seen = 0;
        let (before, from) = rest.split_at(at + open);
        out.push_str(before);
        // (to the parenthesis that closes it, those inside it counted; or to `>`)
        let mut depth = 0usize;
        let end = from.char_indices().find(|(_, c)| match c {
            '>' if open == 1 => true,
            _ if open == 1 => c.is_whitespace(),
            '(' => {
                depth += 1;
                false
            }
            ')' if depth > 0 => {
                depth -= 1;
                false
            }
            ')' => true,
            c => c.is_whitespace(),
        });
        let end = end.map_or(from.len(), |(i, _)| i);
        out.push_str(&unwrap_redirect(&from[..end]));
        rest = &from[end..];
    }
    out.push_str(rest);
    out
}

impl<B: Browser + 'static> notes_core::web::Host for Host<B> {
    fn ask(&mut self, request: Request) -> u64 {
        self.tickets += 1;
        self.queue.push_back((self.tickets, request));
        self.tickets
    }

    fn take(&mut self, ticket: u64) -> Option<Result<Page, String>> {
        let at = self.ready.iter().position(|(t, _)| *t == ticket)?;
        Some(self.ready.remove(at).1)
    }

    fn pump(&mut self, now: Instant) -> Option<Duration> {
        Host::pump(self, now)
    }

    fn drop_ticket(&mut self, ticket: u64) {
        self.queue.retain(|(t, _)| *t != ticket);
        self.ready.retain(|(t, _)| *t != ticket);
        // (the page that loads for it is not waited for: its browser goes, and with it
        // whatever it was doing)
        if self.job.as_ref().is_some_and(|j| j.ticket == ticket) {
            (self.job, self.browser, self.last) = (None, None, None);
        }
    }
}
