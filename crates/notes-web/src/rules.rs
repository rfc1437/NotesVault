//! The rules of single search engines for the script that reads a page (`EXTRACT`,
//! LINUXWEBVIEWPLAN 2b): what of a page of an engine's results is left out. Each engine
//! with rules has a script of its own beside the others (`rules/<engine>.js`), so that one
//! is added or changed without touching the others or the common reading.
//!
//! The rules are chosen by the engine a search ran on (`Request::engine`), never by the
//! page: a page of `web_fetch`, and the results of an engine without rules, are read as
//! any page is.
use notes_core::web::Request;

/// An engine with rules: the host of its results (and the hosts below it), and the
/// function that is true for an element of its page to be left out.
struct Rules {
    host: &'static str,
    drop: &'static str,
}

/// The engines with rules: DuckDuckGo, its ads left out.
const RULES: [Rules; 1] = [Rules {
    host: "duckduckgo.com",
    drop: include_str!("rules/duckduckgo.js"),
}];

/// The rules for the page of `request`, as the script is called with them (a function),
/// where its engine has rules.
pub fn rule_for(request: &Request) -> Option<&'static str> {
    let host = host(request.engine.as_deref()?)?;
    let rules = RULES.iter().find(|r| {
        host == r.host
            || host
                .strip_suffix(r.host)
                .is_some_and(|below| below.ends_with('.'))
    })?;
    Some(rules.drop.trim())
}

/// The name of the host of `url` (an engine's address, `{}` and all): without scheme, user,
/// port and a dot at its end, in small letters.
fn host(url: &str) -> Option<String> {
    let rest = url.trim().split_once("://")?.1;
    let authority = &rest[..rest.find(['/', '?', '#']).unwrap_or(rest.len())];
    let at = authority.rsplit_once('@').map_or(authority, |(_, at)| at);
    let name = if at.starts_with('[') {
        at
    } else {
        at.split_once(':').map_or(at, |(name, _)| name)
    };
    Some(name.trim_end_matches('.').to_ascii_lowercase())
}
