//! The web, as the core knows it: who loads a page for the agent (`Host`), the search
//! engines there are, and which addresses may be loaded at all.
//!
//! The core loads nothing. That is done by what a frontend installs as `Core::web`, where it
//! has a browser to give (the web view of the window, or a browser of the system started
//! unseen). The agent asks it for a page and takes the answer in a later frame, by a ticket.
use crate::paths::{pct_decode, pct_encode};
use serde::{Deserialize, Serialize};
use std::net::{Ipv4Addr, Ipv6Addr};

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

/// A page to load: an address `allowed_url` took.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub url: String,
    pub screenshot: Shot,
}

/// A page that was loaded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page {
    /// where it ended, after redirects
    pub url: String,
    pub title: String,
    /// its text, as Markdown
    pub markdown: String,
    /// its picture as PNG or JPEG, where one was asked for and could be taken
    pub shot: Option<Vec<u8>>,
}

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
    /// with a place for the query.
    pub fn usable(&self) -> bool {
        let scheme = self.url.starts_with("https://") || self.url.starts_with("http://");
        !self.name.trim().is_empty() && scheme && self.url.contains("{}")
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

    /// The engine called `name` (as the letters are, large or small), where there is one.
    pub fn engine_named(&self, name: &str) -> Option<Engine> {
        self.engines()
            .into_iter()
            .find(|e| e.name.eq_ignore_ascii_case(name.trim()))
    }
}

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
    let private = || {
        format!("“{host}” is this machine or one of its network: such addresses are not loaded.")
    };
    if let Some(v6) = host.strip_prefix('[').and_then(|h| h.strip_suffix(']')) {
        let ip: Ipv6Addr = v6
            .parse()
            .map_err(|_| "The address has no host that can be read.")?;
        if private_v6(ip) {
            return Err(private());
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
                return Err(private());
            }
        } else if name.is_empty()
            || name == "localhost"
            || name.ends_with(".localhost")
            || name.ends_with(".local")
        {
            return Err(private());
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
}
