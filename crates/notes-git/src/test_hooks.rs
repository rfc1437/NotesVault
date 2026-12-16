//! For tests, here and in the frontends: repositories a test makes in folders of its own,
//! and the wake of the worker to wait for. Compiled for the tests of this crate, and with the
//! feature `test-hooks` for the tests of a frontend; never part of a release build.
use git2::{Repository, RepositoryInitOptions, Signature, Time};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex, PoisonError};
use std::time::Duration;

/// How long a test waits to be woken before it fails, in place of waiting for ever. Far more
/// than a reading takes: no test fails because the machine was busy, and none passes or
/// fails by it otherwise.
const PATIENCE: Duration = Duration::from_secs(60);

/// How often each test's app was woken and has not taken a frame for it yet. `Core::wake`
/// is a plain function, called on the worker's thread: each test has one of its own
/// (`WAKES`), so that no test is woken by the worker of another.
static WOKEN: [(Mutex<usize>, Condvar); SLOTS] = [const { (Mutex::new(0), Condvar::new()) }; SLOTS];

/// How many apps of tests there can be in one run: each takes one of `WAKES` for good
/// (`waker`). Far more than there are (about 140 at the time of writing: every test of
/// this crate, and those of the frontends that have a repository): a table of this size
/// costs nothing, and the next test does not trip over its end.
const SLOTS: usize = ROW * ROW;
const ROW: usize = 32;

/// A row of `WAKES`: the wakes of the slots `$row * ROW` to `$row * ROW + ROW - 1`.
macro_rules! wakes {
    ($row:literal: $($at:literal)*) => { [$(wake::<{ $row * ROW + $at }>),*] };
    ($($row:literal)*) => { [$(wakes!($row: 0 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20 21 22 23 24 25 26 27 28 29 30 31)),*] };
}

/// A plain function for every slot, which wakes that slot's app and no other.
const WAKES: [[fn(); ROW]; ROW] =
    wakes!(0 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20 21 22 23 24 25 26 27 28 29 30 31);
/// The next of `WAKES` that no test has yet.
static NEXT: AtomicUsize = AtomicUsize::new(0);

fn wake<const N: usize>() {
    let (woken, told) = &WOKEN[N];
    *woken.lock().unwrap_or_else(PoisonError::into_inner) += 1;
    told.notify_all();
}

/// The wakes of one test's app (`waker`).
pub struct Woken(usize);

/// What a test sets as `Core::wake` before its app takes its first frame, and what it waits
/// with for the worker to have told the end of a job.
pub fn waker() -> (fn(), Woken) {
    let slot = NEXT.fetch_add(1, Ordering::Relaxed);
    assert!(
        slot < SLOTS,
        "more apps of tests than `SLOTS`: raise `ROW`, and give `wakes!` as many numbers"
    );
    (WAKES[slot / ROW][slot % ROW], Woken(slot))
}

impl Woken {
    /// The worker wakes the app: it told the end of a job, which no frame has taken in yet.
    /// A test takes a frame after this, as the app does, and never by itself: a job whose
    /// end the worker did not tell fails the test here.
    pub fn wait(&self) {
        let (woken, told) = &WOKEN[self.0];
        let (mut woken, late) = told
            .wait_timeout_while(
                woken.lock().unwrap_or_else(PoisonError::into_inner),
                PATIENCE,
                |n| *n == 0,
            )
            .unwrap_or_else(PoisonError::into_inner);
        assert!(!late.timed_out(), "the worker did not wake the app");
        *woken -= 1;
    }
}

thread_local! {
    /// The checks of the remote that come by themselves (`crate::Git::pump`: the startup
    /// check of a visit and its announcement, the periodic checks) are left out where a
    /// test does not ask for them: they would fetch beside what it does, and tell what it
    /// does not wait for. A check the user asks for (`Command::GitCheck`) is not.
    pub static CHECKS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Nothing of how git is set up on the machine or for its user reaches a test (a list of
/// ignored files, a name to commit with): libgit2 looks for those settings in a folder that
/// holds none, for the whole run. In place before any worker reads a repository: whatever
/// gives an app its git does this first (`crate::install`), and waits here while another
/// thread is at it.
pub fn own_settings() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let none = notes_core::test_hooks::temp_dir()
            .join(format!("nv-git-settings-{}", std::process::id()));
        std::fs::create_dir_all(&none).unwrap();
        for level in [
            git2::ConfigLevel::ProgramData,
            git2::ConfigLevel::System,
            git2::ConfigLevel::XDG,
            git2::ConfigLevel::Global,
        ] {
            // SAFETY: libgit2 asks that no other thread uses it meanwhile. Whatever uses
            // it in a test begins here (`crate::install`, and the helpers of this module),
            // and waits here until this is done.
            unsafe { git2::opts::set_search_path(level, &none) }.unwrap();
        }
        // SAFETY: as above.
        #[cfg(not(target_os = "ios"))]
        unsafe { crate::ssh::register() }.unwrap();
    });
}

/// A new repository in the folder `dir`, on the branch `trunk` (whatever the machine's git
/// is set up to call a first branch).
pub fn init(dir: &Path) {
    init_in(dir);
}

pub(crate) fn init_in(dir: &Path) -> Repository {
    own_settings();
    Repository::init_opts(dir, RepositoryInitOptions::new().initial_head("trunk")).unwrap()
}

/// A commit of the files in the worktree of the repository in `dir` as they are.
pub fn commit(dir: &Path) {
    own_settings();
    commit_in(&Repository::open(dir).unwrap());
}

/// As `commit`, with the first line of its message, and made at the second `time`.
pub fn commit_as(dir: &Path, message: &str, time: i64) {
    own_settings();
    commit_with(&Repository::open(dir).unwrap(), message, time);
}

#[cfg(test)]
pub(crate) fn who() -> Signature<'static> {
    at(0)
}

/// Who makes the commits of a test, at the second `time`.
pub(crate) fn at(time: i64) -> Signature<'static> {
    Signature::new("Test", "test@example.invalid", &Time::new(time, 0)).unwrap()
}

/// A commit of the files in the worktree of `repo` as they are (new ones, changed ones, and
/// without those that are gone), on the branch checked out.
pub(crate) fn commit_in(repo: &Repository) -> git2::Oid {
    commit_with(repo, "a commit", 0)
}

pub(crate) fn commit_with(repo: &Repository, message: &str, time: i64) -> git2::Oid {
    let mut index = repo.index().unwrap();
    index
        .add_all(["*"], git2::IndexAddOption::DEFAULT, None)
        .unwrap();
    index.update_all(["*"], None).unwrap();
    index.write().unwrap();
    let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
    let parent = repo.head().ok().and_then(|head| head.peel_to_commit().ok());
    repo.commit(
        Some("HEAD"),
        &at(time),
        &at(time),
        message,
        &tree,
        &parent.iter().collect::<Vec<_>>(),
    )
    .unwrap()
}

/// The branch `trunk` of `repo` follows `origin/trunk` from now on, of which the commit
/// `at` was fetched (written down as a fetch does it: no remote is asked).
pub(crate) fn fetched(repo: &Repository, at: git2::Oid) {
    if repo.find_remote("origin").is_err() {
        repo.remote("origin", "https://example.invalid/notes.git")
            .unwrap();
    }
    repo.reference("refs/remotes/origin/trunk", at, true, "fetched")
        .unwrap();
    let mut config = repo
        .config()
        .unwrap()
        .open_level(git2::ConfigLevel::Local)
        .unwrap();
    config.set_str("branch.trunk.remote", "origin").unwrap();
    config
        .set_str("branch.trunk.merge", "refs/heads/trunk")
        .unwrap();
}

/// The branch `trunk` of the repository in `dir` has an upstream from now on, of which a
/// commit was fetched that the branch does not have: the commit checked out, with the file
/// at `rel` holding `text`.
pub fn upstream_with(dir: &Path, rel: &str, text: &str) {
    upstream_of(dir, &[(rel, Some(text))]);
}

/// As `upstream_with`, with the commit changing all of `files`: each the path of a file,
/// and what it holds then (none: it is deleted).
pub fn upstream_of(dir: &Path, files: &[(&str, Option<&str>)]) {
    own_settings();
    let repo = Repository::open(dir).unwrap();
    let parent = repo.head().unwrap().peel_to_commit().unwrap();
    let mut tree = git2::build::TreeUpdateBuilder::new();
    for (rel, text) in files {
        match text {
            Some(text) => tree.upsert(
                *rel,
                repo.blob(text.as_bytes()).unwrap(),
                git2::FileMode::Blob,
            ),
            None => tree.remove(*rel),
        };
    }
    let tree = repo
        .find_tree(tree.create_updated(&repo, &parent.tree().unwrap()).unwrap())
        .unwrap();
    fetched(
        &repo,
        repo.commit(None, &at(0), &at(0), "theirs", &tree, &[&parent])
            .unwrap(),
    );
}

/// Who makes the commits is written down for the repository in `dir`.
pub fn known(dir: &Path) {
    own_settings();
    let mut config = Repository::open(dir)
        .unwrap()
        .config()
        .unwrap()
        .open_level(git2::ConfigLevel::Local)
        .unwrap();
    config.set_str("user.name", "Test").unwrap();
    config
        .set_str("user.email", "test@example.invalid")
        .unwrap();
}

/// A remote of a test's own for the repository in `dir`: a repository without files in the
/// folder `at`, known to the one in `dir` as `origin`, by its path.
pub fn remote_at(dir: &Path, at: &Path) {
    own_settings();
    Repository::init_bare(at).unwrap();
    Repository::open(dir)
        .unwrap()
        .remote("origin", &local_address(at))
        .unwrap();
}

/// The readings of the repository the git of `core` asked for, and which of them was taken
/// in last, by their numbers (`Git::statuses`, `Git::read_serial`): all that were asked for
/// are in where the two are the same. (0, 0) where `core` has no git of this crate.
pub fn readings(core: &notes_core::app::Core) -> (u64, u64) {
    core.git
        .as_deref()
        .and_then(|host| (host as &dyn std::any::Any).downcast_ref::<crate::Git>())
        .map_or((0, 0), |git| (git.statuses, git.read_serial))
}

/// Whether nothing the git of `core` asked for is on its way (`Git::settled`): a test that
/// takes frames, each when the app was woken, until this is so has all of it taken in —
/// whichever frame took what in. True where `core` has no git of this crate.
pub fn settled(core: &notes_core::app::Core) -> bool {
    core.git
        .as_deref()
        .and_then(|host| (host as &dyn std::any::Any).downcast_ref::<crate::Git>())
        .is_none_or(crate::Git::settled)
}

/// From now on, for the whole run, a program of the test's stands in the place of `ssh`:
/// never the real one, which would read the keys of whoever runs the tests. The host
/// `denied.invalid` takes no key and `unknown.invalid` has a key nobody knows, each in the
/// words of `ssh`; at any other host, what `ssh` would run there is run on this machine
/// (git's own `git-upload-pack` and `git-receive-pack`, where git is installed: `has_git`),
/// with none of the user's git settings.
#[cfg(all(unix, not(target_os = "ios")))]
pub fn ssh_stand_in() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let home = notes_core::test_hooks::temp_dir().join(format!("nv-ssh-stand-in-{}", std::process::id()));
        std::fs::create_dir_all(&home).unwrap();
        let script = home.join("ssh.sh");
        // (the last word is what runs at the other end, the one before it is where)
        let text = "for word; do at=$run; run=$word; done\ncase \"$at\" in\n*denied.invalid) echo \"$at: Permission denied (publickey).\" >&2; exit 255;;\n*unknown.invalid) echo 'Host key verification failed.' >&2; exit 255;;\nesac\nHOME=$(dirname \"$0\") GIT_CONFIG_NOSYSTEM=1 GIT_CONFIG_GLOBAL=/dev/null exec sh -c \"$run\"\n";
        std::fs::write(&script, text).unwrap();
        *crate::ssh::STAND_IN.lock().unwrap_or_else(PoisonError::into_inner) = vec!["sh".to_string(), script.to_str().unwrap().to_string()];
    });
}

/// (Where the app can start no program there is no `ssh` to stand in for: the tests are
/// only built there, to see that they link.)
#[cfg(target_os = "ios")]
pub fn ssh_stand_in() {}

/// Whether git's own programs for the other end of a line are on this machine.
#[cfg(unix)]
pub fn has_git() -> bool {
    std::env::var_os("PATH").is_some_and(|path| {
        std::env::split_paths(&path).any(|dir| {
            dir.join("git-upload-pack").is_file() && dir.join("git-receive-pack").is_file()
        })
    })
}

/// The folder `at` as the address of a remote, written with `/` on every system — as git
/// itself tells a folder on Windows, and as libgit2 can rename a remote of: renaming one
/// whose address has a `\` in it, libgit2 writes the address into git's settings without
/// the second `\` such a file needs, and the settings cannot be read any more.
pub fn local_address(at: &Path) -> String {
    at.to_str().unwrap().replace('\\', "/")
}

/// Somebody else pushes to the remote in `at`: a commit on its `trunk`, with the file at
/// `rel` holding `text`.
pub fn pushed_by_another(at: &Path, rel: &str, text: &str) {
    own_settings();
    let bare = Repository::open_bare(at).unwrap();
    let parent = bare
        .find_commit(bare.refname_to_id("refs/heads/trunk").unwrap())
        .unwrap();
    let mut tree = git2::build::TreeUpdateBuilder::new();
    tree.upsert(
        rel,
        bare.blob(text.as_bytes()).unwrap(),
        git2::FileMode::Blob,
    );
    let tree = bare
        .find_tree(tree.create_updated(&bare, &parent.tree().unwrap()).unwrap())
        .unwrap();
    bare.commit(
        Some("refs/heads/trunk"),
        &self::at(0),
        &self::at(0),
        "theirs",
        &tree,
        &[&parent],
    )
    .unwrap();
}

/// A step of what git does in the vault's folder `folder` that waits for the test, once
/// (`crate::repo::between`: `fetch` and `push` are the steps before a remote is spoken to,
/// `status` is the reading of the repository, `describe` the changes said for a suggestion):
/// (the step is reached, the test lets it go on).
pub fn held_at(folder: &Path, step: &'static str) -> (Reached, std::sync::mpsc::Sender<()>) {
    let (reached, at) = std::sync::mpsc::channel();
    let (go, on) = std::sync::mpsc::channel::<()>();
    let mut waits = true;
    // (the folder as the app has it: by its real path)
    crate::repo::hooked(
        step,
        notes_core::vaults::real(folder).unwrap(),
        Box::new(move |at| {
            if at == step && std::mem::take(&mut waits) {
                // (a test that is over waits for nothing: the step goes on)
                if reached.send(()).is_ok() {
                    let _ = on.recv();
                }
            }
        }),
    );
    (Reached(at), go)
}

/// That a step held for a test (`held_at`) is reached.
pub struct Reached(std::sync::mpsc::Receiver<()>);

impl Reached {
    /// Waits until the step is reached; Err where it is not, as long as a test waits for
    /// a wake (`PATIENCE`): no test hangs on a step that never comes.
    pub fn recv(&self) -> Result<(), String> {
        self.0
            .recv_timeout(PATIENCE)
            .map_err(|e| format!("the step held for the test was not reached: {e}"))
    }

    /// Whether the step was reached by now, without waiting.
    pub fn try_recv(&self) -> Result<(), std::sync::mpsc::TryRecvError> {
        self.0.try_recv()
    }
}

/// The remote `origin` of the repository in `dir` is at `url` from now on, whatever that is.
pub fn remote_url(dir: &Path, url: &str) {
    own_settings();
    let repo = Repository::open(dir).unwrap();
    match repo.find_remote("origin") {
        Ok(_) => repo.remote_set_url("origin", url).unwrap(),
        Err(_) => drop(repo.remote("origin", url).unwrap()),
    }
}

/// The commit that is checked out in the repository in `dir`, by its name.
pub fn tip(dir: &Path) -> String {
    own_settings();
    Repository::open(dir)
        .unwrap()
        .head()
        .unwrap()
        .target()
        .unwrap()
        .to_string()
}

/// A remote of a test's own that asks who is there: a server on this machine that speaks
/// as much of git over HTTP as a fetch and a push of what is there already need, to
/// whoever signs in as it wants — and tells what it was sent.
pub struct Server {
    /// the address it listens at, as it is written in an address (`127.0.0.1`, `[::1]`)
    pub at: String,
    pub port: u16,
    /// every request it got: (what was asked for, what it was signed with — as sent)
    pub seen: std::sync::Arc<Mutex<Seen>>,
    /// what it turns every push down with, where it does (none: it takes them)
    pub refuses: std::sync::Arc<Mutex<Option<String>>>,
}

/// The requests a `Server` got.
pub type Seen = Vec<(String, Option<String>)>;

impl Server {
    /// Its address, for the repository `name` there.
    pub fn url(&self, name: &str) -> String {
        format!("http://{}:{}/{name}", self.at, self.port)
    }

    /// How often it was asked, and what the requests were signed with (each once, in the
    /// order they first came; none: not signed).
    pub fn asked(&self) -> (usize, Vec<Option<String>>) {
        let seen = self.seen.lock().unwrap_or_else(PoisonError::into_inner);
        let mut signed: Vec<Option<String>> = vec![];
        for (_, with) in seen.iter() {
            if !signed.contains(with) {
                signed.push(with.clone());
            }
        }
        (seen.len(), signed)
    }
}

/// What a request is signed with for `user` and `secret` (`Authorization: Basic …`).
pub fn basic(user: &str, secret: &str) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let plain = format!("{user}:{secret}").into_bytes();
    let mut coded = String::from("Basic ");
    for three in plain.chunks(3) {
        let n =
            three.iter().fold(0u32, |n, byte| n << 8 | u32::from(*byte)) << (8 * (3 - three.len()));
        for k in 0..4 {
            coded.push(if k <= three.len() {
                LETTERS[(n >> (18 - 6 * k) & 63) as usize] as char
            } else {
                '='
            });
        }
    }
    coded
}

/// A server (`Server`) that takes who signs in as `user` with `secret` (none: it sends
/// everybody on to `sent_on`, another address), and says its repositories have the branch
/// `trunk` at the commit `tip` (none: no branch). From now on `http://` to this machine is
/// spoken by the app as `https://` is, for the whole run.
pub fn server(signs: Option<(&str, &str)>, tip: Option<&str>, sent_on: Option<String>) -> Server {
    server_at("127.0.0.1", signs, tip, sent_on).expect("a server on this machine")
}

/// `server`, listening at the address `at` of this machine; none: the machine has no such
/// address (`[::1]` where it speaks no IPv6).
pub fn server_at(
    at: &str,
    signs: Option<(&str, &str)>,
    tip: Option<&str>,
    sent_on: Option<String>,
) -> Option<Server> {
    use std::io::{Read, Write};
    crate::repo::PLAIN_HTTP.store(true, Ordering::Relaxed);
    let listener = std::net::TcpListener::bind(format!("{at}:0")).ok()?;
    let port = listener.local_addr().unwrap().port();
    let seen = std::sync::Arc::new(Mutex::new(vec![]));
    let refuses = std::sync::Arc::new(Mutex::new(None::<String>));
    let turned_down = refuses.clone();
    let (told, wanted, tip) = (
        seen.clone(),
        signs.map(|(user, secret)| basic(user, secret)),
        tip.map(str::to_string),
    );
    let packet = |line: &str| format!("{:04x}{line}", line.len() + 4);
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            // the request: its first line, its headers, and what it sends along
            let (mut head, mut byte) = (vec![], [0]);
            while !head.ends_with(b"\r\n\r\n") && stream.read(&mut byte).is_ok_and(|n| n == 1) {
                head.push(byte[0]);
            }
            let head = String::from_utf8_lossy(&head).into_owned();
            let header = |name: &str| {
                head.lines().find_map(|line| {
                    line.split_once(':')
                        .filter(|(key, _)| key.eq_ignore_ascii_case(name))
                        .map(|(_, value)| value.trim().to_string())
                })
            };
            let asked = head.lines().next().unwrap_or_default().to_string();
            let mut body = vec![
                0;
                header("Content-Length")
                    .and_then(|n| n.parse().ok())
                    .unwrap_or(0)
            ];
            let _ = stream.read_exact(&mut body);
            if header("Transfer-Encoding").is_some_and(|how| how.eq_ignore_ascii_case("chunked")) {
                loop {
                    let mut size = vec![];
                    while !size.ends_with(b"\r\n") && stream.read(&mut byte).is_ok_and(|n| n == 1) {
                        size.push(byte[0]);
                    }
                    let size = usize::from_str_radix(String::from_utf8_lossy(&size).trim(), 16)
                        .unwrap_or(0);
                    let mut chunk = vec![0; size + 2];
                    let _ = stream.read_exact(&mut chunk);
                    body.extend(&chunk[..size]);
                    if size == 0 {
                        break;
                    }
                }
            }
            told.lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push((asked.clone(), header("Authorization")));
            let path = asked.split(' ').nth(1).unwrap_or_default();
            let answer = |status: &str, more: &str, body: &[u8]| {
                [format!("HTTP/1.1 {status}\r\n{more}Content-Length: {}\r\nConnection: close\r\n\r\n", body.len()).as_bytes(), body].concat()
            };
            let reply = if let Some(on) = &sent_on {
                answer(
                    "301 Moved Permanently",
                    &format!(
                        "Location: {on}{}\r\n",
                        path.split_once('/')
                            .map_or("", |(_, rest)| rest)
                            .split_once('/')
                            .map_or("", |(_, rest)| rest)
                    ),
                    b"",
                )
            } else if header("Authorization") != wanted {
                answer(
                    "401 Unauthorized",
                    "WWW-Authenticate: Basic realm=\"notes\"\r\n",
                    b"",
                )
            } else if let Some(service) = path
                .split_once("/info/refs?service=")
                .map(|(_, service)| service)
            {
                // what the repository has: its one branch, or none
                let can = "report-status delete-refs ofs-delta agent=notes-test";
                let has = match &tip {
                    Some(tip) => packet(&format!("{tip} refs/heads/trunk\0{can}\n")),
                    None => packet(&format!("{} capabilities^{{}}\0{can}\n", "0".repeat(40))),
                };
                answer(
                    "200 OK",
                    &format!(
                        "Content-Type: application/x-{service}-advertisement\r\nCache-Control: no-cache\r\n"
                    ),
                    format!("{}0000{has}0000", packet(&format!("# service={service}\n")))
                        .as_bytes(),
                )
            } else if path.ends_with("/git-receive-pack") {
                // (taken, whatever it is: each branch that was sent is told as that)
                let sent = String::from_utf8_lossy(&body).into_owned();
                let named: Vec<String> = sent
                    .split("refs/heads/")
                    .skip(1)
                    .map(|rest| {
                        rest.split(['\0', '\n', ' '])
                            .next()
                            .unwrap_or_default()
                            .to_string()
                    })
                    .collect();
                let refused = turned_down
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .clone();
                let taken: String = named
                    .iter()
                    .take(1)
                    .map(|name| {
                        packet(&refused.as_ref().map_or_else(
                            || format!("ok refs/heads/{name}\n"),
                            |why| format!("ng refs/heads/{name} {why}\n"),
                        ))
                    })
                    .collect();
                answer(
                    "200 OK",
                    "Content-Type: application/x-git-receive-pack-result\r\n",
                    format!("{}{taken}0000", packet("unpack ok\n")).as_bytes(),
                )
            } else {
                // (nothing new is asked of it in these tests: nothing is sent)
                answer(
                    "200 OK",
                    "Content-Type: application/x-git-upload-pack-result\r\n",
                    packet("NAK\n").as_bytes(),
                )
            };
            let _ = stream.write_all(&reply);
        }
    });
    Some(Server {
        at: at.to_string(),
        port,
        seen,
        refuses,
    })
}
