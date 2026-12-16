//! The proxy the system is set up with, for what the app itself sends over HTTP: asked of
//! the system, so that nobody has to set one up a second time for the app.
//!
//! On Windows that is, in the order Windows itself goes by: what the user's settings say
//! (found by itself or by a script, where they say so — both asked of Windows, which runs
//! the script —, else the proxy named there, unless the host is one of those that go
//! without), then the proxy of the machine (`netsh winhttp`). On the other systems
//! nothing is asked: there a proxy is set with `https_proxy`, which whoever sends reads.
//!
//! Only where to send is told. Signing in at a proxy is not done here.

/// The proxy this system sends a request to `url` (`http://…`, `https://…`) through, as
/// `http://host:port`; none: it goes there directly, or the system names none it could be
/// sent through (a SOCKS proxy). Of `url` the system is told the host alone.
///
/// May take a moment where the system looks for a proxy on the network: not for the thread
/// the app draws on.
#[cfg(not(any(test, feature = "test-hooks")))]
pub fn system(url: &str) -> Option<String> {
    lookup(url)
}

/// In a test nothing is asked of the system: the proxy of the developer's machine is no
/// part of what is tested, and the servers of tests are on this machine.
#[cfg(any(test, feature = "test-hooks"))]
pub fn system(_url: &str) -> Option<String> {
    None
}

/// What is asked about, of an address: whether it is `https`, its host, and the address
/// with nothing but the host (and port) in it — no name, no password, no path.
fn asked(url: &str) -> Option<(bool, String, String)> {
    let (how, rest) = url.split_once("://")?;
    let https = match how.to_ascii_lowercase().as_str() {
        "https" => true,
        "http" => false,
        _ => return None,
    };
    let at = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let place = rest[..at].rsplit('@').next().unwrap_or_default();
    // (`[::1]:8443`: the port follows the bracket; elsewhere the last colon)
    let host = match place
        .strip_prefix('[')
        .and_then(|rest| rest.split_once(']'))
    {
        Some((host, _)) => host,
        None => place.rsplit_once(':').map_or(place, |(host, _)| host),
    };
    (!host.is_empty()).then(|| {
        (
            https,
            host.to_string(),
            format!("{}://{place}/", if https { "https" } else { "http" }),
        )
    })
}

/// The proxy of `list` for a request over `https` or not, as Windows writes such a list:
/// `host:port` for all, or one for each kind (`http=a:80;https=b:443`), apart by `;` or
/// blanks. One that is named for the kind, else the one for all; a kind that has none of
/// its own in a list of kinds goes directly, as in Windows.
#[cfg(any(windows, test))]
fn chosen(list: &str, https: bool) -> Option<String> {
    let kind = if https { "https" } else { "http" };
    let (mut own, mut all) = (None, None);
    for entry in list
        .split(|c: char| c == ';' || c.is_whitespace())
        .filter(|entry| !entry.is_empty())
    {
        match entry.split_once('=') {
            Some((of, proxy)) if of.eq_ignore_ascii_case(kind) => own = own.or(Some(proxy)),
            Some(_) => {}
            None => all = all.or(Some(entry)),
        }
    }
    let proxy = own.or(all)?.trim_end_matches('/');
    match proxy.split_once("://") {
        // (how the proxy itself is spoken to: one that is no HTTP proxy cannot be used)
        Some((how, _)) if how.eq_ignore_ascii_case("http") || how.eq_ignore_ascii_case("https") => {
            Some(proxy.to_string())
        }
        Some(_) => None,
        None if proxy.is_empty() => None,
        None => Some(format!("http://{proxy}")),
    }
}

/// Whether `host` is one of those `list` sends directly, as Windows writes that list:
/// names with `*` for any run of characters (`*.example.org`, `10.*`), apart by `;` or
/// blanks, and `<local>` for every name without a dot. Large and small letters are one.
#[cfg(any(windows, test))]
fn direct(list: &str, host: &str) -> bool {
    fn fits(pattern: &[u8], name: &[u8]) -> bool {
        match pattern.split_first() {
            None => name.is_empty(),
            Some((b'*', rest)) => (0..=name.len()).any(|at| fits(rest, &name[at..])),
            Some((c, rest)) => name
                .split_first()
                .is_some_and(|(n, name)| n == c && fits(rest, name)),
        }
    }
    let host = host.to_ascii_lowercase();
    list.split(|c: char| c == ';' || c.is_whitespace())
        .filter(|entry| !entry.is_empty())
        .any(|entry| {
            if entry.eq_ignore_ascii_case("<local>") {
                return !host.contains(['.', ':']);
            }
            // (an entry may say how the host is spoken to, and at which port: the host counts)
            let name = entry.split_once("://").map_or(entry, |(_, name)| name);
            let name = match name.rsplit_once(':') {
                Some((name, port))
                    if !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()) =>
                {
                    name
                }
                _ => name,
            };
            fits(name.to_ascii_lowercase().as_bytes(), host.as_bytes())
        })
}

/// The proxy of `list` for `host`, unless `host` is one of those `without` sends directly.
#[cfg(any(windows, test))]
fn through(
    list: Option<String>,
    without: Option<String>,
    host: &str,
    https: bool,
) -> Option<String> {
    let list = list?;
    if without.is_some_and(|without| direct(&without, host)) {
        return None;
    }
    chosen(&list, https)
}

#[cfg(not(windows))]
#[cfg_attr(any(test, feature = "test-hooks"), allow(dead_code))]
fn lookup(url: &str) -> Option<String> {
    // (nothing to ask: `https_proxy` is how a proxy is set here, and is read by who sends)
    let _ = asked(url)?;
    None
}

#[cfg(windows)]
#[cfg_attr(feature = "test-hooks", allow(dead_code))]
fn lookup(url: &str) -> Option<String> {
    use windows_sys::Win32::Networking::WinHttp::{
        WINHTTP_ACCESS_TYPE_NAMED_PROXY, WINHTTP_CURRENT_USER_IE_PROXY_CONFIG, WINHTTP_PROXY_INFO,
        WinHttpGetDefaultProxyConfiguration, WinHttpGetIEProxyConfigForCurrentUser,
    };
    let (https, host, origin) = asked(url)?;
    // What the user's settings say.
    let mut user = WINHTTP_CURRENT_USER_IE_PROXY_CONFIG::default();
    // SAFETY: `user` is a struct of this call's own for Windows to fill in.
    if unsafe { WinHttpGetIEProxyConfigForCurrentUser(&raw mut user) } != 0 {
        // SAFETY: on success each is null or a text Windows allocated for the caller.
        let (script, fixed, without) = unsafe {
            (
                win::taken(user.lpszAutoConfigUrl),
                win::taken(user.lpszProxy),
                win::taken(user.lpszProxyBypass),
            )
        };
        // (found by itself or by a script, where the settings say so: what that comes to
        // stands, also where it is "directly" — only where it comes to nothing, because
        // no script is found, the proxy named in the settings is next)
        if (user.fAutoDetect != 0 || script.is_some())
            && let Some((list, direct)) =
                win::found(&origin, user.fAutoDetect != 0, script.as_deref())
        {
            return through(list, direct, &host, https);
        }
        if fixed.is_some() {
            return through(fixed, without, &host, https);
        }
    }
    // The proxy of the machine.
    let mut machine = WINHTTP_PROXY_INFO::default();
    // SAFETY: `machine` is a struct of this call's own for Windows to fill in.
    if unsafe { WinHttpGetDefaultProxyConfiguration(&raw mut machine) } == 0 {
        return None;
    }
    // SAFETY: on success each is null or a text Windows allocated for the caller.
    let (list, without) = unsafe {
        (
            win::taken(machine.lpszProxy),
            win::taken(machine.lpszProxyBypass),
        )
    };
    through(
        list.filter(|_| machine.dwAccessType == WINHTTP_ACCESS_TYPE_NAMED_PROXY),
        without,
        &host,
        https,
    )
}

#[cfg(windows)]
#[cfg_attr(feature = "test-hooks", allow(dead_code))]
mod win {
    use windows_sys::Win32::Foundation::{GetLastError, GlobalFree};
    use windows_sys::Win32::Networking::WinHttp::{
        WINHTTP_ACCESS_TYPE_NAMED_PROXY, WINHTTP_ACCESS_TYPE_NO_PROXY,
        WINHTTP_AUTO_DETECT_TYPE_DHCP, WINHTTP_AUTO_DETECT_TYPE_DNS_A,
        WINHTTP_AUTOPROXY_AUTO_DETECT, WINHTTP_AUTOPROXY_CONFIG_URL, WINHTTP_AUTOPROXY_OPTIONS,
        WINHTTP_PROXY_INFO, WinHttpCloseHandle, WinHttpGetProxyForUrl, WinHttpOpen,
    };

    /// `ERROR_WINHTTP_LOGIN_FAILURE`: the script is kept where one has to sign in.
    const LOGIN_FAILURE: u32 = 12015;

    /// A text Windows allocated for the caller, as a `String`; the allocation is given
    /// back. None for null.
    ///
    /// # Safety
    /// `text` is null, or points to 16-bit units that end with a zero, in memory that is
    /// the caller's to free with `GlobalFree` and is used no more after this.
    pub(super) unsafe fn taken(text: *mut u16) -> Option<String> {
        if text.is_null() {
            return None;
        }
        // SAFETY: as the caller says: a text that ends with a zero, freed once, here.
        unsafe {
            let len = (0..).take_while(|&at| *text.add(at) != 0).count();
            let read = String::from_utf16_lossy(std::slice::from_raw_parts(text, len));
            GlobalFree(text.cast());
            Some(read).filter(|read| !read.trim().is_empty())
        }
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain([0]).collect()
    }

    /// What Windows finds for `origin` by looking for a proxy on the network (`detect`)
    /// and by the script at `script`: the proxies and the hosts that go without, or
    /// neither where it is to be sent directly. None: nothing was found out (no script
    /// on the network, one that cannot be fetched).
    pub(super) fn found(
        origin: &str,
        detect: bool,
        script: Option<&str>,
    ) -> Option<(Option<String>, Option<String>)> {
        let (agent, url, script) = (wide("Notes Vault"), wide(origin), script.map(wide));
        // SAFETY: the name is a text that ends with a zero and outlives the call; the
        // session speaks to nobody by itself (no proxy, nothing else named).
        let session = unsafe {
            WinHttpOpen(
                agent.as_ptr(),
                WINHTTP_ACCESS_TYPE_NO_PROXY,
                std::ptr::null(),
                std::ptr::null(),
                0,
            )
        };
        if session.is_null() {
            return None;
        }
        let mut options = WINHTTP_AUTOPROXY_OPTIONS {
            dwFlags: if detect {
                WINHTTP_AUTOPROXY_AUTO_DETECT
            } else {
                0
            } | if script.is_some() {
                WINHTTP_AUTOPROXY_CONFIG_URL
            } else {
                0
            },
            dwAutoDetectFlags: if detect {
                WINHTTP_AUTO_DETECT_TYPE_DHCP | WINHTTP_AUTO_DETECT_TYPE_DNS_A
            } else {
                0
            },
            lpszAutoConfigUrl: script
                .as_ref()
                .map_or(std::ptr::null(), |script| script.as_ptr()),
            ..Default::default()
        };
        let mut info = WINHTTP_PROXY_INFO::default();
        // (without signing in first, as Windows asks to be asked; with the user's own
        // sign-in only where the script is kept behind one)
        let mut ask = |sign_in: bool| {
            options.fAutoLogonIfChallenged = i32::from(sign_in);
            // SAFETY: the session is open; the address and the script's are texts that
            // end with a zero and outlive the call; the two structs are this call's own.
            unsafe {
                WinHttpGetProxyForUrl(session, url.as_ptr(), &raw mut options, &raw mut info) != 0
            }
        };
        // SAFETY: the error of the call just made, on this thread.
        let answered = ask(false) || (unsafe { GetLastError() } == LOGIN_FAILURE && ask(true));
        // SAFETY: the session was opened above and is used no more.
        unsafe { WinHttpCloseHandle(session) };
        if !answered {
            return None;
        }
        // SAFETY: on success each is null or a text Windows allocated for the caller.
        let (list, without) = unsafe { (taken(info.lpszProxy), taken(info.lpszProxyBypass)) };
        Some((
            list.filter(|_| info.dwAccessType == WINHTTP_ACCESS_TYPE_NAMED_PROXY),
            without,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Of an address the system is told the host alone: no name, no token, no path.
    #[test]
    fn the_system_is_asked_about_the_host_alone() {
        assert_eq!(
            asked("https://ann:s3cret@Example.org:8443/team/notes.git?t=1"),
            Some((
                true,
                "Example.org".into(),
                "https://Example.org:8443/".into()
            ))
        );
        assert_eq!(
            asked("HTTP://example.org"),
            Some((false, "example.org".into(), "http://example.org/".into()))
        );
        assert_eq!(
            asked("https://[::1]:8443/n"),
            Some((true, "::1".into(), "https://[::1]:8443/".into()))
        );
        for other in [
            "/srv/notes.git",
            "file:///srv/notes.git",
            "ssh://git@example.org/n",
            "git@example.org:n.git",
            "https://",
            "https:///n",
        ] {
            assert_eq!(asked(other), None, "{other}");
        }
    }

    /// A list of proxies as Windows writes it: the one for the kind of request, else the
    /// one for all; a kind without one of its own in a list of kinds goes directly.
    #[test]
    fn the_proxy_for_the_kind_of_request_is_chosen() {
        assert_eq!(
            chosen("proxy.example:8080", true).as_deref(),
            Some("http://proxy.example:8080")
        );
        assert_eq!(
            chosen("http=a.example:80;https=b.example:443", true).as_deref(),
            Some("http://b.example:443")
        );
        assert_eq!(
            chosen("http=a.example:80 HTTPS=b.example:443", false).as_deref(),
            Some("http://a.example:80")
        );
        assert_eq!(chosen("http=a.example:80;ftp=c.example:21", true), None);
        assert_eq!(
            chosen("https=https://b.example:443/", true).as_deref(),
            Some("https://b.example:443")
        );
        assert_eq!(
            chosen("http://a.example:3128", true).as_deref(),
            Some("http://a.example:3128")
        );
        // (no HTTP proxy: not one a request can be sent through)
        assert_eq!(
            (
                chosen("socks=s.example:1080", true),
                chosen("socks5://s.example:1080", true),
                chosen("", true),
                chosen(" ; ", false)
            ),
            (None, None, None, None)
        );
    }

    /// The hosts that go without a proxy, as Windows writes them.
    #[test]
    fn hosts_that_go_without_a_proxy_are_told() {
        let list = "*.corp.example; 10.*;<local>;intra.example:8443 https://git.example";
        for (host, without) in [
            ("git.corp.example", true),
            ("GIT.Corp.Example", true),
            ("corp.example", false),
            ("10.1.2.3", true),
            ("110.1.2.3", false),
            ("buildbox", true),
            ("intra.example", true),
            ("git.example", true),
            ("github.com", false),
            ("::1", false),
        ] {
            assert_eq!(direct(list, host), without, "{host}");
        }
        assert!(!direct("", "github.com") && direct("*", "github.com"));
        assert_eq!(
            through(
                Some("p.example:8080".into()),
                Some(list.into()),
                "github.com",
                true
            )
            .as_deref(),
            Some("http://p.example:8080")
        );
        assert_eq!(
            through(
                Some("p.example:8080".into()),
                Some(list.into()),
                "git.corp.example",
                true
            ),
            None
        );
        assert_eq!(through(None, None, "github.com", true), None);
    }

    /// The system itself answers, whatever it is set up with (a proxy or none): what it
    /// says is an HTTP proxy's address or nothing, and no address but a web one is asked.
    #[test]
    fn the_system_answers() {
        let found = lookup("https://github.com/owner/notes.git");
        assert!(
            found
                .as_ref()
                .is_none_or(|proxy| proxy.starts_with("http://") || proxy.starts_with("https://")),
            "{found:?}"
        );
        assert_eq!(lookup("/srv/notes.git"), None);
        // (and a test of anything else asks nothing)
        assert_eq!(system("https://github.com/owner/notes.git"), None);
    }
}
