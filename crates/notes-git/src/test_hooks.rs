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
static WOKEN: [(Mutex<usize>, Condvar); 128] = [const { (Mutex::new(0), Condvar::new()) }; 128];
#[rustfmt::skip]
const WAKES: [fn(); 128] = [
    wake::<0>, wake::<1>, wake::<2>, wake::<3>, wake::<4>, wake::<5>, wake::<6>, wake::<7>,
    wake::<8>, wake::<9>, wake::<10>, wake::<11>, wake::<12>, wake::<13>, wake::<14>, wake::<15>,
    wake::<16>, wake::<17>, wake::<18>, wake::<19>, wake::<20>, wake::<21>, wake::<22>, wake::<23>,
    wake::<24>, wake::<25>, wake::<26>, wake::<27>, wake::<28>, wake::<29>, wake::<30>, wake::<31>,
    wake::<32>, wake::<33>, wake::<34>, wake::<35>, wake::<36>, wake::<37>, wake::<38>, wake::<39>,
    wake::<40>, wake::<41>, wake::<42>, wake::<43>, wake::<44>, wake::<45>, wake::<46>, wake::<47>,
    wake::<48>, wake::<49>, wake::<50>, wake::<51>, wake::<52>, wake::<53>, wake::<54>, wake::<55>,
    wake::<56>, wake::<57>, wake::<58>, wake::<59>, wake::<60>, wake::<61>, wake::<62>, wake::<63>,
    wake::<64>, wake::<65>, wake::<66>, wake::<67>, wake::<68>, wake::<69>, wake::<70>, wake::<71>,
    wake::<72>, wake::<73>, wake::<74>, wake::<75>, wake::<76>, wake::<77>, wake::<78>, wake::<79>,
    wake::<80>, wake::<81>, wake::<82>, wake::<83>, wake::<84>, wake::<85>, wake::<86>, wake::<87>,
    wake::<88>, wake::<89>, wake::<90>, wake::<91>, wake::<92>, wake::<93>, wake::<94>, wake::<95>,
    wake::<96>, wake::<97>, wake::<98>, wake::<99>, wake::<100>, wake::<101>, wake::<102>, wake::<103>,
    wake::<104>, wake::<105>, wake::<106>, wake::<107>, wake::<108>, wake::<109>, wake::<110>, wake::<111>,
    wake::<112>, wake::<113>, wake::<114>, wake::<115>, wake::<116>, wake::<117>, wake::<118>, wake::<119>,
    wake::<120>, wake::<121>, wake::<122>, wake::<123>, wake::<124>, wake::<125>, wake::<126>, wake::<127>,
];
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
    (*WAKES.get(slot).expect("one of `WAKES` for every test: add to them"), Woken(slot))
}

impl Woken {
    /// The worker wakes the app: it told the end of a job, which no frame has taken in yet.
    /// A test takes a frame after this, as the app does, and never by itself: a job whose
    /// end the worker did not tell fails the test here.
    pub fn wait(&self) {
        let (woken, told) = &WOKEN[self.0];
        let (mut woken, late) = told.wait_timeout_while(woken.lock().unwrap_or_else(PoisonError::into_inner), PATIENCE, |n| *n == 0).unwrap_or_else(PoisonError::into_inner);
        assert!(!late.timed_out(), "the worker did not wake the app");
        *woken -= 1;
    }
}

/// Nothing of how git is set up on the machine or for its user reaches a test (a list of
/// ignored files, a name to commit with): libgit2 looks for those settings in a folder that
/// holds none, for the whole run. In place before any worker reads a repository: whatever
/// gives an app its git does this first (`crate::install`), and waits here while another
/// thread is at it.
pub fn own_settings() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let none = notes_core::test_hooks::temp_dir().join(format!("nv-git-settings-{}", std::process::id()));
        std::fs::create_dir_all(&none).unwrap();
        for level in [git2::ConfigLevel::ProgramData, git2::ConfigLevel::System, git2::ConfigLevel::XDG, git2::ConfigLevel::Global] {
            // SAFETY: libgit2 asks that no other thread uses it meanwhile. Whatever uses
            // it in a test begins here (`crate::install`, and the helpers of this module),
            // and waits here until this is done.
            unsafe { git2::opts::set_search_path(level, &none) }.unwrap();
        }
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
    index.add_all(["*"], git2::IndexAddOption::DEFAULT, None).unwrap();
    index.update_all(["*"], None).unwrap();
    index.write().unwrap();
    let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
    let parent = repo.head().ok().and_then(|head| head.peel_to_commit().ok());
    repo.commit(Some("HEAD"), &at(time), &at(time), message, &tree, &parent.iter().collect::<Vec<_>>()).unwrap()
}

/// The branch `trunk` of `repo` follows `origin/trunk` from now on, of which the commit
/// `at` was fetched (written down as a fetch does it: no remote is asked).
pub(crate) fn fetched(repo: &Repository, at: git2::Oid) {
    if repo.find_remote("origin").is_err() {
        repo.remote("origin", "https://example.invalid/notes.git").unwrap();
    }
    repo.reference("refs/remotes/origin/trunk", at, true, "fetched").unwrap();
    let mut config = repo.config().unwrap().open_level(git2::ConfigLevel::Local).unwrap();
    config.set_str("branch.trunk.remote", "origin").unwrap();
    config.set_str("branch.trunk.merge", "refs/heads/trunk").unwrap();
}

/// The branch `trunk` of the repository in `dir` has an upstream from now on, of which a
/// commit was fetched that the branch does not have: the commit checked out, with the file
/// at `rel` holding `text`.
pub fn upstream_with(dir: &Path, rel: &str, text: &str) {
    own_settings();
    let repo = Repository::open(dir).unwrap();
    let parent = repo.head().unwrap().peel_to_commit().unwrap();
    let mut tree = git2::build::TreeUpdateBuilder::new();
    tree.upsert(rel, repo.blob(text.as_bytes()).unwrap(), git2::FileMode::Blob);
    let tree = repo.find_tree(tree.create_updated(&repo, &parent.tree().unwrap()).unwrap()).unwrap();
    fetched(&repo, repo.commit(None, &at(0), &at(0), "theirs", &tree, &[&parent]).unwrap());
}

/// Who makes the commits is written down for the repository in `dir`.
pub fn known(dir: &Path) {
    own_settings();
    let mut config = Repository::open(dir).unwrap().config().unwrap().open_level(git2::ConfigLevel::Local).unwrap();
    config.set_str("user.name", "Test").unwrap();
    config.set_str("user.email", "test@example.invalid").unwrap();
}

/// A remote of a test's own for the repository in `dir`: a repository without files in the
/// folder `at`, known to the one in `dir` as `origin`, by its path.
pub fn remote_at(dir: &Path, at: &Path) {
    own_settings();
    Repository::init_bare(at).unwrap();
    Repository::open(dir).unwrap().remote("origin", at.to_str().unwrap()).unwrap();
}

/// Somebody else pushes to the remote in `at`: a commit on its `trunk`, with the file at
/// `rel` holding `text`.
pub fn pushed_by_another(at: &Path, rel: &str, text: &str) {
    own_settings();
    let bare = Repository::open_bare(at).unwrap();
    let parent = bare.find_commit(bare.refname_to_id("refs/heads/trunk").unwrap()).unwrap();
    let mut tree = git2::build::TreeUpdateBuilder::new();
    tree.upsert(rel, bare.blob(text.as_bytes()).unwrap(), git2::FileMode::Blob);
    let tree = bare.find_tree(tree.create_updated(&bare, &parent.tree().unwrap()).unwrap()).unwrap();
    bare.commit(Some("refs/heads/trunk"), &self::at(0), &self::at(0), "theirs", &tree, &[&parent]).unwrap();
}

/// A step of what git does in the vault's folder `folder` that waits for the test, once
/// (`crate::repo::between`: `fetch` and `push` are the steps before a remote is spoken to,
/// `status` is the reading of the repository, `describe` the changes said for a suggestion):
/// (the step is reached, the test lets it go on).
pub fn held_at(folder: &Path, step: &'static str) -> (std::sync::mpsc::Receiver<()>, std::sync::mpsc::Sender<()>) {
    let (reached, at) = std::sync::mpsc::channel();
    let (go, on) = std::sync::mpsc::channel::<()>();
    let mut waits = true;
    // (the folder as the app has it: by its real path)
    crate::repo::hooks(step).lock().unwrap().push((
        notes_core::vaults::real(folder).unwrap(),
        Box::new(move |at| {
            if at == step && std::mem::take(&mut waits) {
                reached.send(()).unwrap();
                let _ = on.recv();
            }
        }),
    ));
    (at, go)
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
    Repository::open(dir).unwrap().head().unwrap().target().unwrap().to_string()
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
        let n = three.iter().fold(0u32, |n, byte| n << 8 | u32::from(*byte)) << (8 * (3 - three.len()));
        for k in 0..4 {
            coded.push(if k <= three.len() { LETTERS[(n >> (18 - 6 * k) & 63) as usize] as char } else { '=' });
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
pub fn server_at(at: &str, signs: Option<(&str, &str)>, tip: Option<&str>, sent_on: Option<String>) -> Option<Server> {
    use std::io::{Read, Write};
    crate::repo::PLAIN_HTTP.store(true, Ordering::Relaxed);
    let listener = std::net::TcpListener::bind(format!("{at}:0")).ok()?;
    let port = listener.local_addr().unwrap().port();
    let seen = std::sync::Arc::new(Mutex::new(vec![]));
    let (told, wanted, tip) = (seen.clone(), signs.map(|(user, secret)| basic(user, secret)), tip.map(str::to_string));
    let packet = |line: &str| format!("{:04x}{line}", line.len() + 4);
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            // the request: its first line, its headers, and what it sends along
            let (mut head, mut byte) = (vec![], [0]);
            while !head.ends_with(b"\r\n\r\n") && stream.read(&mut byte).is_ok_and(|n| n == 1) {
                head.push(byte[0]);
            }
            let head = String::from_utf8_lossy(&head).into_owned();
            let header = |name: &str| head.lines().find_map(|line| line.split_once(':').filter(|(key, _)| key.eq_ignore_ascii_case(name)).map(|(_, value)| value.trim().to_string()));
            let asked = head.lines().next().unwrap_or_default().to_string();
            let mut body = vec![0; header("Content-Length").and_then(|n| n.parse().ok()).unwrap_or(0)];
            let _ = stream.read_exact(&mut body);
            if header("Transfer-Encoding").is_some_and(|how| how.eq_ignore_ascii_case("chunked")) {
                loop {
                    let mut size = vec![];
                    while !size.ends_with(b"\r\n") && stream.read(&mut byte).is_ok_and(|n| n == 1) {
                        size.push(byte[0]);
                    }
                    let size = usize::from_str_radix(String::from_utf8_lossy(&size).trim(), 16).unwrap_or(0);
                    let mut chunk = vec![0; size + 2];
                    let _ = stream.read_exact(&mut chunk);
                    body.extend(&chunk[..size]);
                    if size == 0 {
                        break;
                    }
                }
            }
            told.lock().unwrap_or_else(PoisonError::into_inner).push((asked.clone(), header("Authorization")));
            let path = asked.split(' ').nth(1).unwrap_or_default();
            let answer = |status: &str, more: &str, body: &[u8]| [format!("HTTP/1.1 {status}\r\n{more}Content-Length: {}\r\nConnection: close\r\n\r\n", body.len()).as_bytes(), body].concat();
            let reply = if let Some(on) = &sent_on {
                answer("301 Moved Permanently", &format!("Location: {on}{}\r\n", path.split_once('/').map_or("", |(_, rest)| rest).split_once('/').map_or("", |(_, rest)| rest)), b"")
            } else if header("Authorization") != wanted {
                answer("401 Unauthorized", "WWW-Authenticate: Basic realm=\"notes\"\r\n", b"")
            } else if let Some(service) = path.split_once("/info/refs?service=").map(|(_, service)| service) {
                // what the repository has: its one branch, or none
                let can = "report-status delete-refs ofs-delta agent=notes-test";
                let has = match &tip {
                    Some(tip) => packet(&format!("{tip} refs/heads/trunk\0{can}\n")),
                    None => packet(&format!("{} capabilities^{{}}\0{can}\n", "0".repeat(40))),
                };
                answer("200 OK", &format!("Content-Type: application/x-{service}-advertisement\r\nCache-Control: no-cache\r\n"), format!("{}0000{has}0000", packet(&format!("# service={service}\n"))).as_bytes())
            } else if path.ends_with("/git-receive-pack") {
                // (taken, whatever it is: each branch that was sent is told as that)
                let sent = String::from_utf8_lossy(&body).into_owned();
                let named: Vec<String> = sent.split("refs/heads/").skip(1).map(|rest| rest.split(['\0', '\n', ' ']).next().unwrap_or_default().to_string()).collect();
                let taken: String = named.iter().take(1).map(|name| packet(&format!("ok refs/heads/{name}\n"))).collect();
                answer("200 OK", "Content-Type: application/x-git-receive-pack-result\r\n", format!("{}{taken}0000", packet("unpack ok\n")).as_bytes())
            } else {
                // (nothing new is asked of it in these tests: nothing is sent)
                answer("200 OK", "Content-Type: application/x-git-upload-pack-result\r\n", packet("NAK\n").as_bytes())
            };
            let _ = stream.write_all(&reply);
        }
    });
    Some(Server { at: at.to_string(), port, seen })
}
