//! Ladybird through its WebDriver (`ladybird-driver`, W3C WebDriver over HTTP on
//! 127.0.0.1): what each message of the app is in calls to it (LINUXWEBVIEWPLAN §4.3).
use crate::session;
use notes_web::proto::FromHelper;
use serde_json::{Value, json};
use std::process::Child;
use std::time::{Duration, Instant};

/// How long the driver has to listen after it was started.
const LISTENING: Duration = Duration::from_secs(5);
/// How long a call may take at most. The app's time limits are shorter and end this
/// program before (`notes_web::LOADING`); this one ends a driver that stopped answering
/// where nobody does.
const CALL: Duration = Duration::from_secs(60);
/// The most an answer may hold: a picture of a whole page, in base64.
const ANSWER_MAX: u64 = 256 << 20;

/// The started browser: its driver, and the session opened on it.
pub struct Ladybird {
    agent: ureq::Agent,
    /// `http://127.0.0.1:<port>/session/<id>`
    session: String,
    /// the size of its window
    width: u32,
    height: u32,
    /// (kept, so that it is a child of this program until the end)
    _driver: Child,
}

/// A client for the driver: no proxy (it is on this machine), its answers read whatever
/// their status (WebDriver's errors are JSON too), and a connection of its own for each
/// call (Ladybird's driver closes one after its answer, without saying so).
pub fn agent(limit: Duration) -> ureq::Agent {
    ureq::Agent::config_builder()
        .proxy(None)
        .http_status_as_error(false)
        .max_idle_connections(0)
        .timeout_global(Some(limit))
        .build()
        .into()
}

impl Ladybird {
    /// Start the driver at `program`, open a session with a window of `width` × `height`,
    /// whose browser asks pages in `languages` (none: in its own).
    pub fn start(
        program: &str,
        width: u32,
        height: u32,
        languages: &[String],
    ) -> Result<Ladybird, String> {
        session::take()?;
        session::clear_dead()?;
        session::room_for_sockets()?;
        let port = std::net::TcpListener::bind("127.0.0.1:0")
            .and_then(|l| l.local_addr())
            .map_err(|e| format!("The helper found no free port: {e}"))?
            .port();
        let mut driver = session::launch(program, port, languages)?;
        let base = format!("http://127.0.0.1:{port}");
        let asking = agent(CALL);
        let started = Instant::now();
        loop {
            let ready = call(
                &agent(Duration::from_millis(500)),
                "GET",
                &format!("{base}/status"),
                None,
            )
            .ok()
            .and_then(|v| v.get("ready").and_then(Value::as_bool));
            if ready == Some(true) {
                break;
            }
            if let Ok(Some(status)) = driver.try_wait() {
                return Err(format!("Ladybird's driver ended as it started ({status})."));
            }
            if started.elapsed() >= LISTENING {
                return Err("Ladybird's driver did not answer after it was started.".into());
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let timeouts = json!({
            "pageLoad": notes_web::LOADING.as_millis() as u64,
            "script": notes_web::EXTRACTING.as_millis() as u64,
        });
        let opened = call(
            &asking,
            "POST",
            &format!("{base}/session"),
            Some(json!({"capabilities": {"alwaysMatch": {
                "unhandledPromptBehavior": "dismiss",
                "timeouts": timeouts,
            }}})),
        )?;
        let id = opened
            .get("sessionId")
            .and_then(Value::as_str)
            .ok_or("Ladybird's driver opened no session.")?;
        let session = format!("{base}/session/{id}");
        session::opened(session.clone());
        call(
            &asking,
            "POST",
            &format!("{session}/window/rect"),
            Some(json!({"width": width, "height": height})),
        )?;
        Ok(Ladybird {
            agent: asking,
            session,
            width,
            height,
            _driver: driver,
        })
    }

    /// Load `url`; the address the page ended at. A page that could not be reached is
    /// Ladybird's page of the error (`about:error`), whose title says why.
    pub fn load(&mut self, url: &str) -> Result<FromHelper, String> {
        self.call("POST", "/url", Some(json!({ "url": url })))?;
        let at = self.call("GET", "/url", None)?;
        let at = at.as_str().ok_or("Ladybird gave no address of the page.")?;
        if at.starts_with("about:error") {
            let why = self.run("return document.title").unwrap_or_default();
            let why = why.as_str().unwrap_or("").trim();
            return Err(if why.is_empty() {
                "The page could not be loaded.".into()
            } else {
                format!("The page could not be loaded: {why}.")
            });
        }
        // (a download leaves the window on the page before it, a blank one: Ladybird
        // saves the file — into the helper's folder, deleted with it — and shows nothing)
        if at == "about:blank" && url != "about:blank" {
            return Err(
                "The address gave no page to read (a download, or nothing to show); nothing of it is kept."
                    .into(),
            );
        }
        Ok(FromHelper::Loaded { url: at.into() })
    }

    /// Run `script` (a function, called) on the page; what it gave, as JSON text.
    pub fn eval(&mut self, script: &str) -> Result<FromHelper, String> {
        // (in parentheses, and on lines of their own: a line break after `return` would
        // end the statement, a comment at its end would take the parenthesis)
        let value = self.run(&format!("return (\n{script}\n);"))?;
        Ok(FromHelper::Value {
            json: value.to_string(),
        })
    }

    /// A picture of what the window shows, or of the whole page, down to
    /// `notes_web::WHOLE_MAX`: the window is made as tall as the page for it, and given its
    /// size back after. (The picture of the `html` element is cut to the window: it is
    /// what WebDriver takes of an element, in Ladybird as in the others.)
    ///
    /// The address the page stands at is read before and after: a page that went on to
    /// another meanwhile (by itself, or as the window grew) gives no picture, and one that
    /// stayed gives its address with it, for the app to hold to its rules.
    pub fn shoot(&mut self, whole: bool) -> Result<FromHelper, String> {
        let before = self.address()?;
        let png = self.take(whole)?;
        if self.address()? != before {
            return Err("The page went on to another address while its picture was taken.".into());
        }
        Ok(FromHelper::Shot { png, url: before })
    }

    /// The address the page stands at now.
    fn address(&self) -> Result<String, String> {
        match self.call("GET", "/url", None)? {
            Value::String(url) => Ok(url),
            _ => Err("Ladybird gave no address of the page.".into()),
        }
    }

    /// The picture (PNG in base64) of the window, or of the whole page.
    fn take(&mut self, whole: bool) -> Result<String, String> {
        let tall = if whole {
            let page = self.run(
                "return Math.max(document.documentElement.scrollHeight, document.body ? document.body.scrollHeight : 0)",
            )?;
            let page = page
                .as_u64()
                .map_or(0, |h| h.min(u64::from(u32::MAX)) as u32);
            page.min(notes_web::WHOLE_MAX).max(self.height)
        } else {
            self.height
        };
        if tall == self.height {
            return self.picture();
        }
        let size = |height: u32| Some(json!({"width": self.width, "height": height}));
        self.call("POST", "/window/rect", size(tall))?;
        let taken = self.picture();
        // (the next picture of this page is of the window again)
        let back = self.call("POST", "/window/rect", size(self.height));
        let taken = taken?;
        back?;
        Ok(taken)
    }

    /// The picture of what the window shows, PNG in base64.
    fn picture(&self) -> Result<String, String> {
        match self.call("GET", "/screenshot", None)? {
            Value::String(png) => Ok(png),
            _ => Err("Ladybird gave no picture.".into()),
        }
    }

    fn run(&self, script: &str) -> Result<Value, String> {
        self.call(
            "POST",
            "/execute/sync",
            Some(json!({ "script": script, "args": [] })),
        )
        .map_err(|why| format!("The script failed on the page: {why}"))
    }

    fn call(&self, method: &str, path: &str, body: Option<Value>) -> Result<Value, String> {
        call(
            &self.agent,
            method,
            &format!("{}{path}", self.session),
            body,
        )
    }
}

/// A call to the driver; the `value` of its answer, or what went wrong, in a sentence.
fn call(
    agent: &ureq::Agent,
    method: &str,
    url: &str,
    body: Option<Value>,
) -> Result<Value, String> {
    let answer = match (method, body) {
        ("POST", body) => agent
            .post(url)
            .header("Content-Type", "application/json; charset=utf-8")
            .send(body.unwrap_or_else(|| json!({})).to_string()),
        _ => agent.get(url).call(),
    };
    let mut answer = answer.map_err(|e| match e {
        ureq::Error::Timeout(_) => "Ladybird's driver did not answer in time.".to_string(),
        e => format!("Ladybird's driver could not be reached: {e}."),
    })?;
    let ok = answer.status().is_success();
    let text = answer
        .body_mut()
        .with_config()
        .limit(ANSWER_MAX)
        .read_to_string()
        .map_err(|e| format!("Ladybird's driver broke off its answer: {e}."))?;
    let value = serde_json::from_str::<Value>(&text)
        .ok()
        .and_then(|mut v| v.get_mut("value").map(Value::take))
        .ok_or("Ladybird's driver gave an answer that is none of WebDriver.")?;
    match value.get("error").and_then(Value::as_str) {
        Some(error) => {
            let message = value.get("message").and_then(Value::as_str).unwrap_or("");
            Err(format!("{error}: {message}")
                .trim_end_matches([':', ' '])
                .to_string())
        }
        None if !ok => Err(format!("Ladybird's driver answered {}.", answer.status())),
        None => Ok(value),
    }
}
