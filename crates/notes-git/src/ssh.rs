//! SSH remotes (`ssh://…`, `user@host:path`): spoken to by the `ssh` program of the machine,
//! which libgit2 reads from and writes to (a transport of the app's own, `register`). The
//! keys, the agent, `~/.ssh/config` and the hosts that are known are all that program's:
//! the app asks nothing and keeps nothing. It is never asked a question either
//! (`BatchMode`): what it would ask ends the transfer, and is told (`why`).
//!
//! ponytail: the `ssh` of `PATH` alone (no `core.sshCommand`, no `GIT_SSH_COMMAND`: a
//! repository does not choose the program that is run); those where somebody needs them.
use git2::transport::{Service, SmartSubtransport, SmartSubtransportStream, Transport};
use notes_core::i18n::{fill, tr};
use std::io::{self, Read, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::mpsc::Receiver;
use std::time::Duration;

/// Where an SSH address goes, each part as `ssh` is told it.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Place {
    user: Option<String>,
    host: String,
    port: Option<String>,
    path: String,
}

impl Place {
    /// What `ssh` is told to reach it, as one would type it (`-p 2222 git@example.org`).
    fn typed(&self) -> String {
        let port = self
            .port
            .as_ref()
            .map(|port| format!("-p {port} "))
            .unwrap_or_default();
        let user = self
            .user
            .as_ref()
            .map(|user| format!("{user}@"))
            .unwrap_or_default();
        format!("{port}{user}{}", self.host)
    }
}

/// The SSH address `url` in its parts: `ssh://[user@]host[:port]/path`, or
/// `[user@]host:path` (no `/` before its colon, and more than one letter: `C:/notes` is a
/// folder). None: it is no SSH address, or one that is not spoken to — a part that begins
/// with `-` would be read by `ssh` as an option of its own (as git refuses it).
///
/// The one place an SSH address is read: for which remotes are spoken to, and for what
/// `ssh` is started with.
pub(crate) fn place(url: &str) -> Option<Place> {
    let (user, at, path, ported) = match url.split_once("://") {
        Some((how, _)) if how.eq_ignore_ascii_case("ssh") => {
            let (signs, at, path) = crate::repo::address(url)?;
            // (`ssh://host/~user/notes.git` is a path in that user's home, as git reads it)
            let path = path
                .strip_prefix('/')
                .filter(|path| path.starts_with('~'))
                .unwrap_or(path);
            // (a password in the address is not ssh's to take: left out)
            (
                signs.map(|signs| {
                    crate::net::unescaped(signs.split(':').next().unwrap_or_default())
                }),
                at,
                crate::net::unescaped(path),
                true,
            )
        }
        Some(_) => return None,
        None => {
            let colon = url.find(':')?;
            // (a host in brackets, `[::1]:path`, has colons of its own)
            let colon = if url[..colon]
                .rsplit('@')
                .next()
                .is_some_and(|host| host.starts_with('['))
            {
                url.find("]:")? + 1
            } else {
                colon
            };
            let (at, path) = (&url[..colon], &url[colon + 1..]);
            if colon < 2 || at.contains('/') {
                return None;
            }
            let (user, at) = at
                .rsplit_once('@')
                .map_or((None, at), |(user, at)| (Some(user.to_string()), at));
            (user, at, path.to_string(), false)
        }
    };
    let (host, port) = match at.strip_prefix('[') {
        Some(rest) => rest
            .split_once(']')
            .map(|(host, after)| (host, after.strip_prefix(':')))?,
        None if ported => at
            .split_once(':')
            .map_or((at, None), |(host, port)| (host, Some(port))),
        None => (at, None),
    };
    let optional = |part: &str| part.starts_with('-');
    let odd = host.is_empty()
        || path.is_empty()
        || optional(host)
        || optional(&path)
        || user
            .as_deref()
            .is_some_and(|user| user.is_empty() || optional(user))
        || port.is_some_and(|port| {
            port.is_empty() || !port.bytes().all(|digit| digit.is_ascii_digit())
        });
    (!odd).then(|| Place {
        user,
        host: host.to_string(),
        port: port.map(str::to_string),
        path,
    })
}

/// What `ssh` is started with to run `service` (`git-upload-pack`, `git-receive-pack`) at
/// `place`. It asks nothing (`BatchMode`), and gives up a line that does not come about or
/// went silent about as soon as libgit2 does one of its own (`crate::net::limits`).
fn asked(place: &Place, service: &str) -> Vec<String> {
    let mut asked: Vec<String> = [
        "-o",
        "BatchMode=yes",
        "-o",
        "ConnectTimeout=30",
        "-o",
        "ServerAliveInterval=30",
        "-o",
        "ServerAliveCountMax=4",
    ]
    .map(str::to_string)
    .into();
    if let Some(port) = &place.port {
        asked.extend(["-p".to_string(), port.clone()]);
    }
    asked.push(format!(
        "{}{}",
        place
            .user
            .as_ref()
            .map(|user| format!("{user}@"))
            .unwrap_or_default(),
        place.host
    ));
    // (the path as one word of the shell at the other end, whatever is in it: as git quotes it)
    asked.push(format!(
        "{service} '{}'",
        place.path.replace('\'', "'\\''").replace('!', "'\\!'")
    ));
    asked
}

/// What a transfer that did not start says first: `ssh` is not there to be run.
const NOT_STARTED: &str = "ssh could not be started";

/// Why a transfer over SSH to `url` ended, of which libgit2 or `ssh` said `said`: in words
/// that say what to do about it.
pub(crate) fn why(said: &str, url: &str) -> String {
    let (host, typed) = place(url)
        .map(|place| (place.host.clone(), place.typed()))
        .unwrap_or_default();
    if said.starts_with(NOT_STARTED) {
        fill(
            tr(
                "The ssh program could not be started ({}). An SSH remote is spoken to with the OpenSSH of this computer: install it, or use an https:// address.",
            ),
            &[said],
        )
    } else if said.contains("Permission denied") {
        fill(
            tr(
                "“{}” took none of your SSH keys ({}). The app signs in with what your ssh program offers by itself: a key of your SSH agent, or one without a passphrase. Try “ssh -T {}” in a terminal.",
            ),
            &[&host, said, &typed],
        )
    } else if said.contains("Host key verification failed") {
        fill(
            tr(
                "The SSH key of “{}” is not known to this computer, or is another than before ({}). Connect once in a terminal (“ssh -T {}”) and answer what it asks; then try again.",
            ),
            &[&host, said, &typed],
        )
    } else {
        fill(
            tr("The remote could not be reached over SSH, or did not answer as a git remote ({})."),
            &[said],
        )
    }
}

#[cfg(any(test, feature = "test-hooks"))]
/// The program a test has in the place of `ssh`, with what it is started with before all
/// else: no test runs the real one, which would read the keys of whoever runs the tests.
pub(crate) static STAND_IN: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// `ssh`, not yet started.
fn program() -> Command {
    #[cfg(any(test, feature = "test-hooks"))]
    {
        let stand_in = STAND_IN
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        // (none set up: a program that is nowhere, never the real one)
        let mut command = Command::new(stand_in.first().map_or("no-ssh-in-a-test", String::as_str));
        command.args(stand_in.iter().skip(1));
        command
    }
    #[cfg(not(any(test, feature = "test-hooks")))]
    Command::new("ssh")
}

/// The line to a remote: an `ssh` that runs git's program at the other end, written to and
/// read from as that program is. Let go of, it is ended.
struct Line {
    child: Child,
    to: Option<ChildStdin>,
    from: ChildStdout,
    /// what `ssh` says beside it (its errors), as it comes
    said: Receiver<Vec<u8>>,
}

impl Line {
    /// The line is over. Err: `ssh` ended saying that it failed — with the last line it
    /// said, which is why.
    fn over(&mut self) -> io::Result<()> {
        self.to = None;
        if self.child.wait()?.success() {
            return Ok(());
        }
        // (not waited for to its end: an `ssh` that is set up to keep its connection for
        // the next one leaves a program behind that holds on to this)
        let mut said = vec![];
        while let Ok(more) = self.said.recv_timeout(Duration::from_millis(200)) {
            said.extend(more);
        }
        let said = String::from_utf8_lossy(&said);
        Err(io::Error::other(
            said.lines()
                .map(str::trim)
                .rfind(|line| !line.is_empty())
                .unwrap_or("ssh ended without a word")
                .to_string(),
        ))
    }
}

impl Read for Line {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        match self.from.read(buffer)? {
            0 => self.over().map(|()| 0),
            read => Ok(read),
        }
    }
}

impl Write for Line {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        let Some(to) = self.to.as_mut() else {
            return Err(io::ErrorKind::BrokenPipe.into());
        };
        match to.write(buffer) {
            // (nobody reads any more: why is what ssh said)
            Err(e) if e.kind() == io::ErrorKind::BrokenPipe => self.over().and(Err(e)),
            written => written,
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        self.to.as_mut().map_or(Ok(()), Write::flush)
    }
}

impl Drop for Line {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

struct Ssh;

impl SmartSubtransport for Ssh {
    fn action(
        &self,
        url: &str,
        action: Service,
    ) -> Result<Box<dyn SmartSubtransportStream>, git2::Error> {
        let failed = |why: String| {
            git2::Error::new(git2::ErrorCode::GenericError, git2::ErrorClass::Net, why)
        };
        let service = match action {
            Service::UploadPackLs => "git-upload-pack",
            Service::ReceivePackLs => "git-receive-pack",
            // (libgit2 goes on with the line it has: `Transport::smart`, not stateless)
            Service::UploadPack | Service::ReceivePack => {
                return Err(failed("no line to the remote".to_string()));
            }
        };
        let place =
            place(url).ok_or_else(|| failed("no SSH address the app speaks to".to_string()))?;
        let mut command = program();
        command
            .args(asked(&place, service))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        {
            // (no console window of its own beside the app's: CREATE_NO_WINDOW)
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x0800_0000);
        }
        let mut child = command
            .spawn()
            .map_err(|e| failed(format!("{NOT_STARTED}: {e}")))?;
        let (to, from, mut err) = (child.stdin.take(), child.stdout.take(), child.stderr.take());
        let (tell, said) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut chunk = [0; 1024];
            while let Some(read) = err
                .as_mut()
                .and_then(|err| err.read(&mut chunk).ok())
                .filter(|read| *read > 0)
            {
                if tell.send(chunk[..read].to_vec()).is_err() {
                    break;
                }
            }
        });
        let line = Line {
            child,
            to,
            said,
            from: from.ok_or_else(|| failed(format!("{NOT_STARTED}: no line to it")))?,
        };
        Ok(Box::new(line))
    }

    fn close(&self) -> Result<(), git2::Error> {
        Ok(())
    }
}

/// SSH addresses are spoken to by `Ssh` from now on, for the whole program. Err: what
/// libgit2 said to that. Registered once for the whole program, whoever asks first
/// (`crate::init`, or the settings of a test): asked again, it tells how that went (libgit2
/// would refuse a second transport for `ssh`).
///
/// # Safety
///
/// No other thread uses libgit2 while this runs (`crate::init`).
pub(crate) unsafe fn register() -> Result<(), String> {
    static REGISTERED: std::sync::OnceLock<Result<(), String>> = std::sync::OnceLock::new();
    REGISTERED
        .get_or_init(|| {
            // SAFETY: the caller's.
            unsafe {
                git2::transport::register("ssh", |remote| Transport::smart(remote, false, Ssh))
            }
            .map_err(|e| e.message().to_string())
        })
        .clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Which addresses are SSH's, and what `ssh` is started with for one: nothing of an
    /// address is an option of `ssh`'s.
    #[test]
    fn an_ssh_address_is_read_into_what_ssh_is_told() {
        let told =
            |url: &str| place(url).map(|place| asked(&place, "git-upload-pack")[8..].join(" "));
        for (url, with) in [
            (
                "ssh://git@example.org/notes.git",
                "git@example.org git-upload-pack '/notes.git'",
            ),
            (
                "SSH://example.org:2222/srv/my%20notes.git",
                "-p 2222 example.org git-upload-pack '/srv/my notes.git'",
            ),
            (
                "ssh://ann:pw@[::1]:22/~ann/n",
                "-p 22 ann@::1 git-upload-pack '~ann/n'",
            ),
            (
                "git@example.org:ann/notes.git",
                "git@example.org git-upload-pack 'ann/notes.git'",
            ),
            (
                "example.org:/srv/it's!.git",
                "example.org git-upload-pack '/srv/it'\\''s'\\!'.git'",
            ),
            ("git@[::1]:notes.git", "git@::1 git-upload-pack 'notes.git'"),
        ] {
            assert_eq!(told(url).as_deref(), Some(with), "{url}");
        }
        for url in [
            "https://example.org/n",
            "git://example.org/n",
            "git+ssh://example.org/n",
            "/srv/notes.git",
            "../notes.git",
            "C:/notes.git",
            "notes.git",
            "a/b:c",
            "ssh://example.org",
            "ssh:///n",
            "ssh://-oProxyCommand=x/n",
            "ssh://-u@example.org/n",
            "-oProxyCommand=x:n",
            "example.org:-n",
            "ssh://example.org:x/n",
            "ssh://@example.org/n",
            "example.org:",
        ] {
            assert_eq!(place(url), None, "{url}");
        }
        assert_eq!(
            place("ssh://git@example.org:2222/n").unwrap().typed(),
            "-p 2222 git@example.org"
        );
    }

    /// What `ssh` says of a line that ended is told as what to do about it.
    #[test]
    fn what_ssh_says_is_told_as_what_to_do() {
        let url = "git@example.org:notes.git";
        assert!(
            why("git@example.org: Permission denied (publickey).", url)
                .contains("took none of your SSH keys")
                && why("x: Permission denied (publickey).", url).contains("ssh -T git@example.org")
        );
        assert!(
            why("Host key verification failed.", url).contains("is not known to this computer")
        );
        assert!(
            why(&format!("{NOT_STARTED}: No such file or directory"), url)
                .contains("could not be started")
        );
        assert!(
            why(
                "ssh: connect to host example.org port 22: Operation timed out",
                url
            )
            .contains("could not be reached over SSH")
        );
    }
}
