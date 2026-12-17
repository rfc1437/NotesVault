//! The web, as the core knows it: who loads a page for the agent (`Host`), the search
//! engines there are, and which addresses may be loaded at all.
//!
//! The core loads nothing. That is done by what a frontend installs as `Core::web`, where it
//! has a browser to give (the web view of the window, or a browser of the system started
//! unseen). The agent asks it for a page and takes the answer in a later frame, by a ticket.
use crate::paths::{pct_decode, pct_encode};
use serde::{Deserialize, Serialize};
use std::net::{Ipv4Addr, Ipv6Addr};

/// The browser of the agent's web tools on Linux that is used where both are found
/// (`Settings::web_browser`): the other is used where it alone is found. Ladybird by
/// default: a whole browser, whose pictures are true; Obscura's engine draws them
/// approximately.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum WebBrowser {
    /// Ladybird, a whole browser driven through its WebDriver
    #[default]
    Ladybird,
    /// Obscura, a headless engine run once for each page
    Obscura,
}

impl WebBrowser {
    /// Its name, as the user is shown it (the same in every language).
    pub fn name(self) -> &'static str {
        match self {
            WebBrowser::Ladybird => "Ladybird",
            WebBrowser::Obscura => "Obscura",
        }
    }

    /// The other one.
    pub fn other(self) -> WebBrowser {
        match self {
            WebBrowser::Ladybird => WebBrowser::Obscura,
            WebBrowser::Obscura => WebBrowser::Ladybird,
        }
    }
}

/// The picture wanted of a page.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Shot {
    #[default]
    None,
    /// what a window of the usual size shows of it
    View,
    /// all of it, down to a height limit
    Full,
}

/// A page to load: an address `allowed_url` took (or `allowed_search`, for `local`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub url: String,
    pub screenshot: Shot,
    /// a search with an engine of the user's own on this machine or its network
    /// (`allowed_search`): its host may be one of those, and so may the host the page ends
    /// at, where it is the same (`allowed_end`)
    pub local: bool,
    /// a search: the address of the results of the engine it ran on (`Engine::url`, with
    /// `{}`), by which the rules of that engine read its page; none:
    /// a page of `web_fetch`, read as any page is
    pub engine: Option<String>,
}

impl Request {
    /// A page of the web at `url`, without a picture.
    pub fn page(url: &str) -> Request {
        Request {
            url: url.to_string(),
            screenshot: Shot::None,
            local: false,
            engine: None,
        }
    }
}

/// A page that was loaded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page {
    /// where it ended, after redirects
    pub url: String,
    pub title: String,
    /// its text, as Markdown
    pub markdown: String,
    /// its picture, where one was asked for (`Request::screenshot`): the picture, or why
    /// there is none
    pub shot: Option<Result<Picture, String>>,
}

/// A picture of a page, as it goes to the model: within `SHOT_WIDTH` × `SHOT_HEIGHT` and
/// `SHOT_BYTES`, as PNG or JPEG.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    pub bytes: Vec<u8>,
    /// `image/png` or `image/jpeg`
    pub mime: &'static str,
    pub width: u32,
    pub height: u32,
    /// what the model is to know of it beside: that the page was taller than it shows
    pub note: Option<String>,
}

/// How wide a picture of a page is at most, in pixels: one that is wider is scaled down.
pub const SHOT_WIDTH: u32 = 1280;
/// How tall it is at most: a whole page that is taller is cut there.
pub const SHOT_HEIGHT: u32 = 8000;
/// How many bytes it has at most: PNG where that fits, else JPEG, made smaller until it
/// fits.
pub const SHOT_BYTES: usize = 1_000_000;

/// What loads pages for the core, installed by the frontend (`Core::web`). Nothing here
/// waits: a page is asked for, and taken once it is there, in a frame after the frontend
/// was woken.
pub trait Host: std::any::Any {
    /// Load this page. What comes back is the ticket its answer is taken with.
    fn ask(&mut self, request: Request) -> u64;
    /// The answer to what was asked under `ticket`, once it is there: the page, or why
    /// there is none. Given once; none: not yet (or no such ticket).
    fn take(&mut self, ticket: u64) -> Option<Result<Page, String>>;
    /// What was asked under `ticket` is wanted no more: it is loaded no further, and its
    /// answer is given to nobody.
    fn drop_ticket(&mut self, ticket: u64);
    /// Move what was asked on: take in what the browser did, start what waits. Once a
    /// frame, and where it was woken (`Core::tick`). When it wants to be called again at
    /// the latest (a time limit, a page given time to settle); none: not before it is woken.
    fn pump(&mut self, now: std::time::Instant) -> Option<std::time::Duration> {
        let _ = now;
        None
    }
}

/// A search engine: its name, and the address of its results with `{}` where the query goes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Engine {
    pub name: String,
    pub url: String,
}

/// The engines the app knows by itself, the default one first. DuckDuckGo's is its page
/// without scripts, which changes least.
pub const ENGINES: [(&str, &str); 6] = [
    ("DuckDuckGo", "https://html.duckduckgo.com/html/?q={}"),
    ("Brave", "https://search.brave.com/search?q={}"),
    ("Startpage", "https://www.startpage.com/do/search?q={}"),
    ("Bing", "https://www.bing.com/search?q={}"),
    ("Google", "https://www.google.com/search?q={}"),
    (
        "Wikipedia",
        "https://en.wikipedia.org/w/index.php?search={}",
    ),
];

/// `ENGINES`, as the settings hold engines.
pub fn engines() -> Vec<Engine> {
    ENGINES
        .iter()
        .map(|(name, url)| Engine {
            name: name.to_string(),
            url: url.to_string(),
        })
        .collect()
}

impl Engine {
    /// The address of this engine's results for `query`.
    pub fn search_url(&self, query: &str) -> String {
        self.url
            .replacen("{}", &pct_encode(query.trim()).replace('/', "%2F"), 1)
    }

    /// Whether this can be searched with: it has a name, and its address is one of the web
    /// with a place for the query — after its host (`fixed_host`).
    pub fn usable(&self) -> bool {
        self.why_not().is_none()
    }

    /// Why this cannot be searched with, where it cannot: the first rule it breaks, as the
    /// user is told it (each a short sentence of its own, the rule first).
    pub fn why_not(&self) -> Option<&'static str> {
        let url = self.url.trim();
        let rest = url
            .strip_prefix("https://")
            .or_else(|| url.strip_prefix("http://"));
        // (what stands between `://` and the path; the name of the host in it, without a
        // user part before it and a port after it; an address of IPv6 in its brackets)
        let authority = rest.map(|rest| &rest[..rest.find(['/', '?', '#']).unwrap_or(rest.len())]);
        let host = authority.map(|authority| {
            let name = authority.rsplit('@').next().unwrap_or(authority);
            match name.find(']') {
                Some(end) if name.starts_with('[') => &name[..=end],
                _ => name.split(':').next().unwrap_or(name),
            }
        });
        if self.name.trim().is_empty() {
            Some(ENGINE_NO_NAME)
        } else if rest.is_none() {
            Some(ENGINE_NO_SCHEME)
        } else if host.is_some_and(str::is_empty) {
            Some(ENGINE_NO_HOST)
        } else if authority.is_some_and(|a| a.contains('@')) {
            // (a search would not load it: `allowed`)
            Some(ENGINE_USER)
        } else if !url.contains("{}") {
            Some(ENGINE_NO_QUERY)
        } else if !self.fixed_host() {
            Some(ENGINE_QUERY_IN_HOST)
        } else {
            None
        }
    }

    /// Whether the query goes into the path or the query of its address alone: its scheme
    /// is `http` or `https`, and what stands between `://` and the path (the host, the
    /// port, a user part) holds no `{}`. Else a query would choose where a search goes.
    pub fn fixed_host(&self) -> bool {
        let url = self.url.trim();
        let Some(rest) = url
            .strip_prefix("https://")
            .or_else(|| url.strip_prefix("http://"))
        else {
            return false;
        };
        let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
        !rest[..end].contains("{}") && !rest[..end].is_empty()
    }
}

impl crate::settings::Settings {
    /// The search engines there are: those of the settings that can be used, or the ones
    /// the app knows by itself where the settings name none.
    pub fn engines(&self) -> Vec<Engine> {
        let own: Vec<Engine> = self
            .web_engines
            .iter()
            .filter(|e| e.usable())
            .cloned()
            .collect();
        if own.is_empty() { engines() } else { own }
    }

    /// The engine searched with where none is named: the one the settings name
    /// (`web_engine`), or the first of the list.
    pub fn engine(&self) -> Engine {
        let mut all = self.engines();
        let i = all
            .iter()
            .position(|e| e.name == self.web_engine)
            .unwrap_or(0);
        all.swap_remove(i)
    }

    /// Whether `engine` is one the user added themselves (`web_engines`): not one of the
    /// app's own (`ENGINES`), also where the user's list holds a copy of it.
    pub fn own_engine(&self, engine: &Engine) -> bool {
        self.web_engines.contains(engine)
            && !ENGINES
                .iter()
                .any(|(name, url)| engine.name == *name && engine.url == *url)
    }

    /// The engine called `name` (as the letters are, large or small), where there is one.
    pub fn engine_named(&self, name: &str) -> Option<Engine> {
        self.engines()
            .into_iter()
            .find(|e| e.name.eq_ignore_ascii_case(name.trim()))
    }
}

/// The engines `list` holds with `engine` put in: at place `at` in place of the one there,
/// or at the end (none). Why not, where it cannot be used (`Engine::usable`) or another one
/// of the list has its name. An empty `list` is the app's own (`engines`), as the settings
/// have it: what the user changes of that becomes their own list. With it, the name of the
/// default engine (`Settings::web_engine`), `chosen` before: the new name where that is the
/// one put in place of.
/// Why an engine is not taken into the list (`Engine::why_not`, `with_engine`).
pub const ENGINE_NO_NAME: &str = "The engine needs a name.";
pub const ENGINE_NO_SCHEME: &str = "The address must start with https:// or http://.";
pub const ENGINE_NO_HOST: &str = "The address has no host.";
pub const ENGINE_USER: &str = "The address must not hold a user name or password.";
pub const ENGINE_NO_QUERY: &str = "The address needs {} where the query goes.";
pub const ENGINE_QUERY_IN_HOST: &str = "{} must come after the host.";
pub const ENGINE_TAKEN: &str = "Another engine has that name.";

/// What an engine is, as the place where one is added says it: what to type first, then
/// what holds for one on the user's own computer or network.
pub const ENGINES_HINT: &str = "A name, and the address of its results with {} where the query goes. An engine on your computer or network (a SearXNG) is searched with there; nothing else there is opened.";

pub fn with_engine(
    list: &[Engine],
    chosen: &str,
    at: Option<usize>,
    engine: Engine,
) -> Result<(Vec<Engine>, String), &'static str> {
    let mut list = if list.is_empty() {
        engines()
    } else {
        list.to_vec()
    };
    let engine = Engine {
        name: engine.name.trim().to_string(),
        url: engine.url.trim().to_string(),
    };
    if let Some(why) = engine.why_not() {
        return Err(why);
    }
    let taken = list
        .iter()
        .enumerate()
        .any(|(i, e)| Some(i) != at && e.name.eq_ignore_ascii_case(&engine.name));
    if taken {
        return Err(ENGINE_TAKEN);
    }
    // (the default one keeps being the default under its new name)
    let mut chosen = chosen.to_string();
    match at.and_then(|i| list.get_mut(i)) {
        Some(there) => {
            if there.name == chosen {
                chosen = engine.name.clone();
            }
            *there = engine;
        }
        None => list.push(engine),
    }
    Ok((own(list), chosen))
}

/// The engines `list` holds without the one at place `at`. An empty `list` is the app's own,
/// and so is what is left where nothing is. (Both give the app's own list as an empty one.)
pub fn without_engine(list: &[Engine], at: usize) -> Vec<Engine> {
    let mut list = if list.is_empty() {
        engines()
    } else {
        list.to_vec()
    };
    if at < list.len() {
        list.remove(at);
    }
    own(list)
}

/// `list` as the settings keep it: empty where it is the app's own.
fn own(list: Vec<Engine>) -> Vec<Engine> {
    if list == engines() { vec![] } else { list }
}

/// Why the agent has no web tools where no frontend gave it a browser (`Core::web_why`), as
/// the user is told: on Linux, that neither Ladybird nor Obscura was found; elsewhere, that
/// the window gives it (with the system's web view: the window of Windows and macOS installs
/// it always, so this is said where no window is, as `NO_WINDOW` in the terminal).
pub const NO_BROWSER: &str = if cfg!(target_os = "linux") {
    "Web access for the agent needs a browser, Ladybird or Obscura, and neither was found on this computer: install one (on Arch and Omarchy the package ladybird-bin, or obscura-browser-bin from the AUR), or set where it is in the agent's settings."
} else {
    "Web access for the agent needs the window of the app, which opens pages in the web view of the system."
};

/// On Linux: the agent's settings name a place where Ladybird is not.
pub const NO_LADYBIRD_AT: &str = "There is no Ladybird where the agent's settings say it is: no ladybird-driver, nor a folder or a program ladybird with one beside it.";

/// Why Ladybird alone was not found (on Linux: the line of its own setting), where the
/// settings name no place for it.
pub const NO_LADYBIRD: &str = "Ladybird was not found on this computer: install it (on Arch and Omarchy the package ladybird-bin), or set where it is.";

/// The same of Obscura.
pub const NO_OBSCURA: &str = "Obscura was not found on this computer: install it (on Arch and Omarchy the package obscura-browser-bin from the AUR), or set where it is.";

/// On Linux: the agent's settings name a place where Obscura is not.
pub const NO_OBSCURA_AT: &str = "There is no Obscura where the agent's settings say it is: no program obscura, nor a folder with one in it.";

/// The same on Linux, where the program that drives Ladybird is not beside the app.
pub const NO_HELPER: &str = "Web access for the agent needs the program notes-vault-web beside the app, which was not found: install the app again with all of its programs.";

/// The same, in a terminal on a system where only the window has a browser to give.
pub const NO_WINDOW: &str = "Web access for the agent is in the window of the app on this system: the terminal has no browser to give it.";

/// What typed text is as an address: "example.org" -> "https://example.org"; an address
/// stays what it is; other text becomes a search with `engine`.
pub fn address(typed: &str, engine: &Engine) -> String {
    let s = typed.trim();
    if s.starts_with("http://")
        || s.starts_with("https://")
        || s.starts_with("file://")
        || s.is_empty()
    {
        s.to_string()
    } else if s.contains('.') && !s.contains(' ') {
        format!("https://{s}")
    } else {
        engine.search_url(s)
    }
}

/// The longest address that is loaded.
pub const URL_MAX: usize = 2000;

/// The address as it is loaded for the agent, or why it is not: `http` and `https` alone,
/// no name and password in it, and no host of this machine or of the network it is in —
/// the agent must not reach the router, the model server or the files of the vault.
///
/// What a browser would read in another way than it is written is refused as well (a
/// backslash, a host with `%`, numbers that are no plain IPv4 address, letters outside
/// ASCII), so that what is checked here is what gets loaded. A public name that leads to a
/// private address is not caught: names are not looked up here.
pub fn allowed_url(url: &str) -> Result<String, String> {
    checked(url, false)
}

/// The address of a search for `query` with `engine`, as it is loaded for the agent, or why
/// it is not: as `allowed_url` has it, but for an engine the user added themselves
/// (`Settings::own_engine`) on this machine or its network — a SearXNG of their own at
/// `http://192.168.…` or `localhost` —, whose searches are let through. Only its searches:
/// what the agent opens otherwise, and the app's own engines, keep every rule; the scheme,
/// the length and the rule against a name and password hold for it too.
pub fn allowed_search(engine: &Engine, query: &str, own: bool) -> Result<String, String> {
    // (a settings file may hold what the settings page refuses: a host the query chooses
    // is never let through)
    checked(&engine.search_url(query), own && engine.fixed_host())
}

/// The address `request` is loaded at, as a browser is given it, or why it is not: as
/// `allowed_url` takes it, or — a search with the user's own engine (`Request::local`) —
/// with a host of this machine or its network let through.
pub fn allowed_start(request: &Request) -> Result<String, String> {
    checked(&request.url, request.local)
}

/// The address the page of `request` ended at (`ended`), where it may be read there, or
/// why not: as `allowed_url` takes it — or, for a search with the user's own engine
/// (`Request::local`), an address on the same host and port as the one asked for.
pub fn allowed_end(request: &Request, ended: &str) -> Result<String, String> {
    let why = match allowed_url(ended) {
        Ok(url) => return Ok(url),
        Err(why) => why,
    };
    match (checked(ended, true), checked(&request.url, true)) {
        (Ok(url), Ok(asked)) if request.local && origin(&url) == origin(&asked) => Ok(url),
        _ => Err(why),
    }
}

/// Where an address `checked` took goes: its scheme, its host (an IPv6 address as one,
/// however it is written; a name without a dot at its end) and its port (the scheme's own
/// where none is written).
fn origin(url: &str) -> (String, String, u16) {
    let (scheme, rest) = url.split_once("://").unwrap_or(("", url));
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (host, port) = split_port(&rest[..end]).unwrap_or((&rest[..end], ""));
    let host = match host.strip_prefix('[').and_then(|h| h.strip_suffix(']')) {
        Some(v6) => v6
            .parse::<Ipv6Addr>()
            .map_or(host.to_string(), |ip| ip.to_string()),
        None => host.trim_end_matches('.').to_ascii_lowercase(),
    };
    let port = port
        .strip_prefix(':')
        .and_then(|p| p.parse().ok())
        .unwrap_or(if scheme == "https" { 443 } else { 80 });
    (scheme.to_ascii_lowercase(), host, port)
}

/// `allowed_url`; `local`: a host of this machine or its network is let through.
fn checked(url: &str, local: bool) -> Result<String, String> {
    let url = url.trim();
    if url.chars().count() > URL_MAX {
        return Err(format!("The address is longer than {URL_MAX} characters."));
    }
    if url
        .chars()
        .any(|c| c.is_control() || c.is_whitespace() || c == '\\')
    {
        return Err("The address has a space, a backslash or a control character in it.".into());
    }
    let (scheme, rest) = url
        .split_once("://")
        .ok_or("The address must start with http:// or https://.")?;
    let scheme = scheme.to_ascii_lowercase();
    if scheme != "http" && scheme != "https" {
        return Err("Only http and https addresses are loaded.".into());
    }
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (authority, tail) = rest.split_at(end);
    if authority.contains('@') {
        return Err("An address with a user name or password in it is not loaded.".into());
    }
    let (host, port) = split_port(authority).ok_or("The address has no host that can be read.")?;
    let host = host.to_ascii_lowercase();
    let refused = || {
        format!("“{host}” is this machine or one of its network: such addresses are not loaded.")
    };
    let private = || if local { Ok(()) } else { Err(refused()) };
    if let Some(v6) = host.strip_prefix('[').and_then(|h| h.strip_suffix(']')) {
        let ip: Ipv6Addr = v6
            .parse()
            .map_err(|_| "The address has no host that can be read.")?;
        if private_v6(ip) {
            private()?;
        }
    } else {
        if host.is_empty()
            || !host
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-._".contains(&b))
        {
            return Err("The host of the address has a character that is none of a host name (write a name with other letters in its xn-- form).".into());
        }
        let name = host.trim_end_matches('.');
        let last = name.rsplit('.').next().unwrap_or("");
        // (a browser reads a host whose last part is a number as an IPv4 address, in forms
        // `Ipv4Addr` does not take: 127.1, 2130706433, 0x7f.0.0.1)
        let numeric = !last.is_empty()
            && (last.bytes().all(|b| b.is_ascii_digit()) || last.starts_with("0x"));
        if numeric {
            let ip: Ipv4Addr = name.parse().map_err(
                |_| "The host of the address is a number that is no plain IPv4 address.",
            )?;
            if private_v4(ip) {
                private()?;
            }
        } else if name.is_empty() {
            return Err(refused());
        } else if name == "localhost" || name.ends_with(".localhost") || name.ends_with(".local") {
            private()?;
        }
    }
    Ok(format!("{scheme}://{host}{port}{tail}"))
}

/// The host and the port (with its colon, or empty) of what stands between `://` and the
/// path. None: no host, or a port that is no number of a port.
fn split_port(authority: &str) -> Option<(&str, &str)> {
    let at = if authority.starts_with('[') {
        authority.find(']')? + 1
    } else {
        authority.find(':').unwrap_or(authority.len())
    };
    let (host, port) = authority.split_at(at);
    let digits = port.strip_prefix(':').unwrap_or("");
    // (a port is a number of 16 bits: 65535 at most)
    let fine = port.is_empty()
        || (digits.bytes().all(|b| b.is_ascii_digit()) && digits.parse::<u16>().is_ok());
    (!host.is_empty() && fine).then_some((host, port))
}

/// This machine, a network of its own, or no address of a machine at all.
fn private_v4(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    // (0.0.0.0/8 is "this network", 100.64.0.0/10 the provider's side of a shared address)
    ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local()
        || ip.is_broadcast()
        || ip.is_multicast()
        || o[0] == 0
        || (o[0] == 100 && (64..128).contains(&o[1]))
}

fn private_v6(ip: Ipv6Addr) -> bool {
    let s = ip.segments();
    // an IPv4 address written as an IPv6 one (::ffff:a.b.c.d, ::a.b.c.d, 64:ff9b::a.b.c.d)
    let inner = match s {
        [0, 0, 0, 0, 0, 0xffff, a, b]
        | [0, 0, 0, 0, 0, 0, a, b]
        | [0x64, 0xff9b, 0, 0, 0, 0, a, b] => Some(Ipv4Addr::new(
            (a >> 8) as u8,
            a as u8,
            (b >> 8) as u8,
            b as u8,
        )),
        _ => None,
    };
    // (fc00::/7 are the addresses of a network of its own, fe80::/10 those of one link)
    ip.is_loopback()
        || ip.is_unspecified()
        || ip.is_multicast()
        || (s[0] & 0xfe00) == 0xfc00
        || (s[0] & 0xffc0) == 0xfe80
        || inner.is_some_and(private_v4)
}

/// The address a link of a results page leads to, where the engine wraps it in one of its
/// own (`duckduckgo.com/l/?uddg=…`, `google.com/url?q=…`). Any other link is itself.
pub fn unwrap_redirect(link: &str) -> String {
    let rest = link
        .strip_prefix("https://")
        .or_else(|| link.strip_prefix("http://"))
        .or_else(|| link.strip_prefix("//"))
        .unwrap_or("");
    let (place, query) = rest.split_once('?').unwrap_or((rest, ""));
    let place = place.strip_prefix("www.").unwrap_or(place);
    let key = match place {
        "duckduckgo.com/l/" | "html.duckduckgo.com/l/" => "uddg",
        "google.com/url" => "q",
        _ => return link.to_string(),
    };
    let query = query.split('#').next().unwrap_or("");
    let target = query
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .filter(|(k, _)| *k == key || (key == "q" && *k == "url"))
        .map(|(_, v)| pct_decode(v))
        .find(|t| t.starts_with("https://") || t.starts_with("http://"));
    target.unwrap_or_else(|| link.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Settings;

    #[test]
    fn addresses_of_the_web_are_taken() {
        for (given, taken) in [
            ("https://example.org", "https://example.org"),
            (
                "  HTTPS://Example.ORG/Path?q=A  ",
                "https://example.org/Path?q=A",
            ),
            ("http://example.org:8080/a#b", "http://example.org:8080/a#b"),
            ("https://example.org:65535/", "https://example.org:65535/"),
            ("https://example.org.", "https://example.org."),
            ("https://xn--mnchen-3ya.de/", "https://xn--mnchen-3ya.de/"),
            ("https://8.8.8.8/", "https://8.8.8.8/"),
            (
                "https://[2606:4700:4700::1111]/dns",
                "https://[2606:4700:4700::1111]/dns",
            ),
            (
                "https://my_host.example.com?x=1",
                "https://my_host.example.com?x=1",
            ),
            // (only the host decides: a private address in the path or the query is text)
            (
                "https://example.org/?to=http://127.0.0.1/",
                "https://example.org/?to=http://127.0.0.1/",
            ),
            ("https://local.example.org/", "https://local.example.org/"),
            ("https://172.32.0.1/", "https://172.32.0.1/"),
        ] {
            assert_eq!(allowed_url(given), Ok(taken.to_string()), "{given}");
        }
    }

    #[test]
    fn addresses_that_are_not_of_the_web_are_refused() {
        let long = format!("https://example.org/{}", "a".repeat(URL_MAX));
        for given in [
            "",
            "example.org",
            "file:///etc/passwd",
            "nvfile://vault/a.html",
            "ftp://example.org/",
            "javascript:alert(1)",
            "data:text/html,hi",
            "https://",
            "https:///path",
            "https://user:secret@example.org/",
            "https://example.org@127.0.0.1/",
            "https://example.org\\@127.0.0.1/",
            "https://exa mple.org/",
            "https://example.org/a\nb",
            "https://example.org:port/",
            "https://example.org:/",
            "https://example.org:123456/",
            "https://example.org:65536/",
            "https://example.org:80808/",
            "https://example.org:+80/",
            // this machine
            "http://localhost/",
            "http://LOCALHOST:11434/api",
            "http://localhost./",
            "http://app.localhost/",
            "http://printer.local/",
            "http://127.0.0.1/",
            "http://127.8.9.10:8080/",
            "http://0.0.0.0/",
            "http://0.1.2.3/",
            "http://[::1]/",
            "http://[::]/",
            // its network
            "http://10.0.0.1/",
            "http://172.16.0.1/",
            "http://172.31.255.255/",
            "http://192.168.1.1/",
            "http://169.254.169.254/latest/meta-data/",
            "http://100.64.0.1/",
            "http://255.255.255.255/",
            "http://224.0.0.1/",
            "http://[fc00::1]/",
            "http://[fd12:3456::1]/",
            "http://[fe80::1]/",
            "http://[ff02::1]/",
            // an IPv4 address written as an IPv6 one
            "http://[::ffff:127.0.0.1]/",
            "http://[::ffff:c0a8:101]/",
            "http://[::127.0.0.1]/",
            "http://[64:ff9b::a00:1]/",
            // what a browser reads as one of those, written another way
            "http://127.1/",
            "http://2130706433/",
            "http://0x7f.0.0.1/",
            "http://0x7f000001/",
            "http://0177.0.0.1/",
            "http://127.0.0.1./",
            "http://%6c%6fcalhost/",
            "http://ｌｏｃａｌｈｏｓｔ/",
            "http://[::1/",
            "http://[not-an-address]/",
            long.as_str(),
        ] {
            assert!(
                allowed_url(given).is_err(),
                "{given} was taken as {:?}",
                allowed_url(given)
            );
        }
        assert!(
            allowed_url("http://192.168.1.1/")
                .unwrap_err()
                .contains("192.168.1.1")
        );
    }

    #[test]
    fn an_engine_makes_the_address_of_a_search() {
        let all = engines();
        assert_eq!(all.len(), ENGINES.len());
        assert!(
            all.iter()
                .all(|e| e.usable() && allowed_url(&e.search_url("a")).is_ok()),
            "{all:?}"
        );
        assert_eq!(
            all[0].search_url(" rust egui "),
            "https://html.duckduckgo.com/html/?q=rust%20egui"
        );
        assert_eq!(
            all[5].search_url("a&b=c/d #é+"),
            "https://en.wikipedia.org/w/index.php?search=a%26b%3Dc%2Fd%20%23%C3%A9%2B"
        );
        // (a query with `{}` in it is put in once, as it is)
        assert_eq!(
            Engine {
                name: "X".into(),
                url: "https://x.example/?q={}&again={}".into()
            }
            .search_url("{}"),
            "https://x.example/?q=%7B%7D&again={}"
        );
        for (name, url) in [
            ("", "https://x.example/?q={}"),
            ("X", "https://x.example/"),
            ("X", "ftp://x.example/?q={}"),
            ("X", "x.example/?q={}"),
        ] {
            assert!(
                !Engine {
                    name: name.into(),
                    url: url.into()
                }
                .usable(),
                "{name} {url}"
            );
        }
    }

    #[test]
    fn the_settings_name_the_engines_and_the_default_one() {
        let mut s = Settings::default();
        assert_eq!(
            (s.engines(), s.engine().name.as_str()),
            (engines(), "DuckDuckGo")
        );
        s.web_engine = "Brave".into();
        assert_eq!(s.engine().url, "https://search.brave.com/search?q={}");
        s.web_engine = "Gone".into();
        assert_eq!(s.engine().name, "DuckDuckGo");
        assert_eq!(
            s.engine_named(" wikipedia ").map(|e| e.name),
            Some("Wikipedia".to_string())
        );
        assert_eq!(s.engine_named("Gone"), None);
        // engines of the user's own stand in place of the list, but for those that cannot be used
        let own = Engine {
            name: "SearXNG".into(),
            url: "https://searx.example/search?q={}".into(),
        };
        s.web_engines = vec![
            Engine {
                name: "Broken".into(),
                url: "https://broken.example/".into(),
            },
            own.clone(),
        ];
        assert_eq!((s.engines(), s.engine()), (vec![own.clone()], own));
        s.web_engines.truncate(1);
        assert_eq!(s.engines(), engines());
    }

    #[test]
    fn typed_text_is_an_address_or_a_search() {
        let engine = Settings::default().engine();
        assert_eq!(address("example.org", &engine), "https://example.org");
        assert_eq!(
            address(" https://example.org/a b ", &engine),
            "https://example.org/a b"
        );
        assert_eq!(address("file:///tmp/a.html", &engine), "file:///tmp/a.html");
        assert_eq!(address("  ", &engine), "");
        assert_eq!(
            address("rust egui", &engine),
            "https://html.duckduckgo.com/html/?q=rust%20egui"
        );
        assert_eq!(
            address("what is 1.5 times 2", &engine),
            "https://html.duckduckgo.com/html/?q=what%20is%201.5%20times%202"
        );
        let wiki = Settings::default().engine_named("Wikipedia").unwrap();
        assert_eq!(
            address("egui", &wiki),
            "https://en.wikipedia.org/w/index.php?search=egui"
        );
    }

    #[test]
    fn a_link_an_engine_wraps_is_its_target() {
        for (link, target) in [
            (
                "https://duckduckgo.com/l/?uddg=https%3A%2F%2Fexample.org%2Fa%3Fb%3D1%26c%3D2&rut=abc",
                "https://example.org/a?b=1&c=2",
            ),
            (
                "//duckduckgo.com/l/?uddg=https%3A%2F%2Fexample.org%2F&rut=abc",
                "https://example.org/",
            ),
            (
                "https://html.duckduckgo.com/l/?rut=abc&uddg=http%3A%2F%2Fexample.org",
                "http://example.org",
            ),
            (
                "https://www.google.com/url?sa=t&q=https%3A%2F%2Fexample.org%2Fx&usg=1",
                "https://example.org/x",
            ),
            (
                "https://www.google.com/url?url=https://example.org/y&sa=U#frag",
                "https://example.org/y",
            ),
            // no target of the web in it: the link stays
            (
                "https://duckduckgo.com/l/?uddg=javascript%3Aalert(1)",
                "https://duckduckgo.com/l/?uddg=javascript%3Aalert(1)",
            ),
            (
                "https://duckduckgo.com/l/?rut=abc",
                "https://duckduckgo.com/l/?rut=abc",
            ),
            // other links are themselves
            (
                "https://www.bing.com/ck/a?u=a1aHR0cHM6Ly9leGFtcGxlLm9yZw",
                "https://www.bing.com/ck/a?u=a1aHR0cHM6Ly9leGFtcGxlLm9yZw",
            ),
            (
                "https://example.org/l/?uddg=https%3A%2F%2Fevil.example",
                "https://example.org/l/?uddg=https%3A%2F%2Fevil.example",
            ),
            (
                "https://example.org/?q=https://other.example",
                "https://example.org/?q=https://other.example",
            ),
            ("mailto:me@example.org", "mailto:me@example.org"),
            ("", ""),
        ] {
            assert_eq!(unwrap_redirect(link), target, "{link}");
        }
    }

    #[test]
    fn an_engine_of_the_users_own_may_search_on_their_network() {
        let mut s = Settings::default();
        let searx = Engine {
            name: "SearXNG".into(),
            url: "http://192.168.1.5:8080/search?q={}".into(),
        };
        let home = Engine {
            name: "Home".into(),
            url: "http://localhost/search?q={}".into(),
        };
        let duck = engines().remove(0);
        // (an engine that is not on the user's list is none of theirs)
        assert!(!s.own_engine(&searx));
        s.web_engines = vec![searx.clone(), home.clone(), duck.clone()];
        assert!(s.own_engine(&searx) && s.own_engine(&home) && !s.own_engine(&duck));
        assert_eq!(
            allowed_search(&searx, "rust egui", true).as_deref(),
            Ok("http://192.168.1.5:8080/search?q=rust%20egui")
        );
        assert_eq!(
            allowed_search(&home, "a/b", true).as_deref(),
            Ok("http://localhost/search?q=a%2Fb")
        );
        // the same address as anything else, or of an engine of the app's: refused
        assert!(allowed_search(&searx, "x", false).is_err());
        assert!(allowed_url(&searx.search_url("x")).is_err());
        assert!(allowed_url("http://localhost/search?q=x").is_err());
        // the other rules hold for it too
        for url in [
            "ftp://192.168.1.5/?q={}",
            "http://me:pw@192.168.1.5/?q={}",
            "http://192.168.1.5:99999/?q={}",
            "http://[fe80::1/?q={}",
        ] {
            let engine = Engine {
                name: "Bad".into(),
                url: url.into(),
            };
            assert!(allowed_search(&engine, "x", true).is_err(), "{url}");
        }
        let long = Engine {
            name: "Long".into(),
            url: format!("http://10.0.0.1/?q={{}}&pad={}", "a".repeat(URL_MAX)),
        };
        assert!(allowed_search(&long, "x", true).is_err());
        // a query never chooses where a search goes: not its host, nor its port, nor a
        // user part — whatever the settings file holds
        for url in [
            "http://{}/search",
            "http://{}.example/search",
            "http://192.168.1.5:{}/search",
            "http://{}@example.org/search",
            "https://{}",
        ] {
            let engine = Engine {
                name: "Chooser".into(),
                url: url.into(),
            };
            assert!(!engine.usable() && !engine.fixed_host(), "{url}");
            for query in ["192.168.1.1", "localhost", "8080", "10.0.0.1", "[::1]"] {
                // (the exception is not granted: what it gives is what any address gets)
                assert_eq!(
                    allowed_search(&engine, query, true),
                    allowed_search(&engine, query, false),
                    "{url} {query}"
                );
                // and no host of this machine or its network is reached by it
                if let Ok(to) = allowed_search(&engine, query, true) {
                    assert!(to.contains(".example"), "{url} {query}: {to}");
                }
            }
        }
        // (the settings do not list it, so nothing searches with it)
        s.web_engines = vec![Engine {
            name: "Chooser".into(),
            url: "http://{}/search".into(),
        }];
        assert_eq!(s.engines(), engines());
    }

    #[test]
    fn the_list_of_engines_is_changed_entry_by_entry() {
        let own = Engine {
            name: "SearXNG".into(),
            url: " http://192.168.1.5/search?q={} ".into(),
        };
        // (the app's list is where the changes start, and becomes the user's own)
        let (added, chosen) = with_engine(&[], "", None, own.clone()).unwrap();
        assert_eq!(chosen, "");
        assert_eq!(added.len(), ENGINES.len() + 1);
        assert_eq!(added[ENGINES.len()].url, "http://192.168.1.5/search?q={}");
        let renamed = Engine {
            name: "Searx".into(),
            ..own.clone()
        };
        // (renamed while it is the default one: it stays the default one)
        let (edited, chosen) =
            with_engine(&added, "SearXNG", Some(ENGINES.len()), renamed.clone()).unwrap();
        assert_eq!(
            (edited[ENGINES.len()].name.as_str(), chosen.as_str()),
            ("Searx", "Searx")
        );
        let (_, chosen) = with_engine(&added, "Brave", Some(ENGINES.len()), renamed).unwrap();
        assert_eq!(chosen, "Brave");
        assert_eq!(
            with_engine(&added, "", None, own.clone()),
            Err(ENGINE_TAKEN)
        );
        // (its own name stays its own when it is edited)
        assert!(with_engine(&added, "", Some(ENGINES.len()), own.clone()).is_ok());
        // (a host with a port, or of IPv6, is a host)
        for url in [
            "http://192.168.1.5:8080/search?q={}",
            "http://[::1]:8888/?q={}",
        ] {
            let engine = Engine {
                name: "A".into(),
                url: url.into(),
            };
            assert_eq!(engine.why_not(), None, "{url}");
        }
        // (each refused with the first rule it breaks)
        for (name, url, why) in [
            ("", "https://a.example/?q={}", ENGINE_NO_NAME),
            (" ", "nothing", ENGINE_NO_NAME),
            ("A", "a.example/?q={}", ENGINE_NO_SCHEME),
            ("A", "file:///{}", ENGINE_NO_SCHEME),
            ("A", "https:///?q={}", ENGINE_NO_HOST),
            ("A", "https://:8080/search?q={}", ENGINE_NO_HOST),
            ("A", "https://user@:8080/?q={}", ENGINE_NO_HOST),
            ("A", "https://:{}/", ENGINE_NO_HOST),
            ("A", "https://user:pw@a.example/?q={}", ENGINE_USER),
            ("A", "https://user@a.example/?q={}", ENGINE_USER),
            ("A", "https://@a.example/?q={}", ENGINE_USER),
            ("A", "https://a.example/", ENGINE_NO_QUERY),
            ("A", "http://{}/search", ENGINE_QUERY_IN_HOST),
            ("A", "http://a.example:{}/", ENGINE_QUERY_IN_HOST),
            ("A", "https://{}", ENGINE_QUERY_IN_HOST),
        ] {
            let engine = Engine {
                name: name.into(),
                url: url.into(),
            };
            assert_eq!(engine.why_not(), Some(why), "{name:?} {url:?}");
            assert_eq!(
                with_engine(&added, "", None, engine),
                Err(why),
                "{name:?} {url:?}"
            );
        }
        let fewer = without_engine(&added, 0);
        assert_eq!(fewer.len(), ENGINES.len());
        assert_eq!(fewer[0].name, "Brave");
        assert_eq!(without_engine(&[], 99), []);
        assert_eq!(without_engine(&fewer[..1], 0), []);
        // (what comes back to the app's list is kept as none of the user's own)
        assert_eq!(without_engine(&added, ENGINES.len()), []);
    }

    #[test]
    fn a_search_of_the_users_own_engine_may_start_and_end_on_its_host() {
        let local = Request {
            local: true,
            ..Request::page("http://192.168.1.5:8080/search?q=rust")
        };
        let other = Request::page("http://192.168.1.5:8080/search?q=rust");
        assert_eq!(
            allowed_start(&local).as_deref(),
            Ok("http://192.168.1.5:8080/search?q=rust")
        );
        assert!(allowed_start(&other).is_err());
        // where it ends: on the same host and port, or anywhere `allowed_url` takes
        for (ended, fine) in [
            ("http://192.168.1.5:8080/search?q=rust&page=1", true),
            ("https://example.org/", true),
            ("http://192.168.1.5:8081/search", false),
            ("https://192.168.1.5:8080/search", false),
            ("http://192.168.1.6:8080/search", false),
            ("http://localhost:8080/search", false),
            ("http://me:pw@192.168.1.5:8080/", false),
        ] {
            assert_eq!(allowed_end(&local, ended).is_ok(), fine, "{ended}");
        }
        assert!(allowed_end(&other, "http://192.168.1.5:8080/search?q=rust").is_err());
        // the same place however it is written: the port of the scheme, IPv6, a dot at the end
        for (asked, ended, fine) in [
            (
                "http://localhost:80/search?q=a",
                "http://localhost/search?q=a",
                true,
            ),
            (
                "http://localhost/search?q=a",
                "http://LOCALHOST.:80/?q=a",
                true,
            ),
            (
                "https://192.168.1.5/s?q=a",
                "https://192.168.1.5:443/s",
                true,
            ),
            (
                "http://[fe80:0:0:0:0:0:0:1]:8080/?q=a",
                "http://[fe80::1]:8080/r",
                true,
            ),
            ("http://[::1]/?q=a", "http://[0:0:0:0:0:0:0:1]:80/", true),
            ("https://localhost/?q=a", "http://localhost:443/", false),
            ("http://localhost/?q=a", "http://localhost:8080/", false),
            ("http://[fe80::1]/?q=a", "http://[fe80::2]/", false),
        ] {
            let request = Request {
                local: true,
                ..Request::page(asked)
            };
            assert_eq!(
                allowed_end(&request, ended).is_ok(),
                fine,
                "{asked} -> {ended}"
            );
        }
        assert!(allowed_end(&other, "https://example.org/").is_ok());
    }
}
