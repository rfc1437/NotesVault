//! What is asked of a remote: fetching what it has, and sending it a branch. Each runs on a
//! thread of its own (`crate::work::Worker::remote`), with a look of its own at the
//! repository: a transfer may take minutes, and the repository is read on meanwhile.
//!
//! Nothing here signs in (G11, G12): a remote that asks who is there ends what was asked
//! with `Problem::NeedsAuth`, at once. A certificate is checked as libgit2 checks it, and
//! one that does not hold is never taken. The proxy is the one git or the system is set up
//! with.
use crate::repo::{Pulled, address, between, follow, follows, host, merged_into, place, refused, told, unlocked, unsigned, without_changes};
use git2::{ErrorClass, ErrorCode, Repository};
use notes_core::git::{Outcome, Problem, Progress};
use std::cell::{Cell, RefCell};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// How long a remote may take to be reached, and how long it may say nothing while
/// something is sent or received, in milliseconds: after that, what was asked ends with an
/// error, in place of waiting for ever. (Git itself waits without end.)
const CONNECT_MS: i32 = 30_000;
const SILENT_MS: i32 = 120_000;

/// How often at most the app is told how far a transfer is: it draws a frame each time.
const TOLD_EVERY: Duration = Duration::from_millis(250);

/// The limits above are libgit2's from now on, for the whole program (it has them once, not
/// for each repository). Err: what it did not take.
///
/// Called once, before the program has a second thread (`crate::init`, first thing in
/// `main`): libgit2 asks that nothing else uses it meanwhile. Not in a test, where threads
/// are there from the start: a test's remotes are folders, and the one that is a server
/// answers at once.
///
/// # Safety
///
/// No other thread uses libgit2 while this runs (`crate::init`).
pub(crate) unsafe fn limits() -> Result<(), String> {
    // SAFETY: the caller's.
    let set = unsafe { git2::opts::set_server_connect_timeout_in_milliseconds(CONNECT_MS).and_then(|()| git2::opts::set_server_timeout_in_milliseconds(SILENT_MS)) };
    set.map_err(|e| e.message().to_string())
}

/// When the app is told of a transfer: not more often than every `every`.
pub(crate) struct Throttle {
    every: Duration,
    last: Option<Instant>,
}

impl Throttle {
    pub(crate) fn new(every: Duration) -> Throttle {
        Throttle { every, last: None }
    }

    /// Whether it is told at `now`: the first time, and then once `every` has passed since
    /// it was told last.
    pub(crate) fn due(&mut self, now: Instant) -> bool {
        let due = self.last.is_none_or(|last| now.saturating_duration_since(last) >= self.every);
        if due {
            self.last = Some(now);
        }
        due
    }
}

/// What a transfer is told through, and what it tells with.
pub(crate) struct Wire<'a> {
    folder: &'a Path,
    /// the user gave it up: looked at wherever libgit2 asks whether to go on
    cancel: &'a AtomicBool,
    told: RefCell<Told<'a>>,
    /// git was told to stop, at a question of its own: what it was at ended by that, and
    /// by nothing else
    stopped: Cell<bool>,
    /// a push has sent what it sends: only the remote's word on it is waited for
    sent: Cell<bool>,
    /// what signs in at the remote, where its address has that: taken out of all that is
    /// told on (`clean`)
    secrets: RefCell<Vec<String>>,
    /// what time it is (a test's own, in a test)
    clock: &'a dyn Fn() -> Instant,
    /// the host that asked who is there
    asked: Cell<Option<String>>,
}

struct Told<'a> {
    at: Progress,
    throttle: Throttle,
    report: &'a mut dyn FnMut(Progress),
}

impl<'a> Wire<'a> {
    pub(crate) fn new(folder: &'a Path, cancel: &'a AtomicBool, clock: &'a dyn Fn() -> Instant, report: &'a mut dyn FnMut(Progress)) -> Wire<'a> {
        Wire { folder, cancel, clock, told: RefCell::new(Told { at: Progress::default(), throttle: Throttle::new(TOLD_EVERY), report }), stopped: Cell::new(false), sent: Cell::new(false), secrets: RefCell::new(vec![]), asked: Cell::new(None) }
    }

    /// `tell`, as the answer to git's question whether the transfer goes on: where it does
    /// not (the user gave it up), git stops for it, and that is what ended the transfer
    /// (`stopped`). Only for the callbacks whose answer git takes.
    fn go_on(&self, change: impl FnOnce(&mut Progress)) -> bool {
        let on = self.tell(change);
        if !on {
            self.stopped.set(true);
        }
        on
    }

    /// The transfer is at something else (`change`), which the app is told where it is
    /// time (`Throttle`). Whether the user still wants it.
    fn tell(&self, change: impl FnOnce(&mut Progress)) -> bool {
        {
            let mut told = self.told.borrow_mut();
            let told = &mut *told;
            change(&mut told.at);
            if told.throttle.due((self.clock)()) {
                (told.report)(told.at.clone());
            }
        }
        between(self.folder, "transfer");
        !self.cancel.load(Ordering::Relaxed)
    }

    /// `text`, which git or the remote said, without what signs in at the remote: an
    /// address in it is told without that (`unsigned`), and so is the name or the token
    /// of the remote's own address wherever it stands.
    fn clean(&self, text: &str) -> String {
        self.secrets.borrow().iter().fold(unsigned(text), |text, secret| text.replace(secret.as_str(), "…"))
    }

    /// The remote is at `url`: what signs in there is known from now on, and never told.
    fn at(&self, url: &str) {
        let signs = address(url).and_then(|(signs, _, _)| signs);
        // (the name, and the password after its first `:`; each also as it reads once what
        // is written with `%` is read. A password is kept out whatever it is; a short name
        // is left: one of two letters is in many a word)
        let (name, password) = signs.map_or((None, None), |signs| signs.split_once(':').map_or((Some(signs), None), |(name, password)| (Some(name), Some(password))));
        let both = |part: &str| [part.to_string(), unescaped(part)];
        let mut secrets: Vec<String> = password.into_iter().flat_map(both).filter(|part| !part.is_empty()).chain(name.into_iter().flat_map(both).filter(|part| part.len() >= 4)).collect();
        secrets.sort_by_key(|secret| std::cmp::Reverse(secret.len()));
        secrets.dedup();
        *self.secrets.borrow_mut() = secrets;
    }

    /// The remote said `said` of its own work, of which the last line stands. Whether the
    /// transfer goes on: git stops for a no — but not once a push has sent its objects.
    /// The remote's word on them is read to its end then: what it says meanwhile (a hook of
    /// its own, after it took the branch) is told, and stops nothing.
    fn said(&self, said: &[u8]) -> bool {
        let said = String::from_utf8_lossy(said);
        let last = said.split(['\r', '\n']).map(str::trim).rfind(|line| !line.is_empty()).map(|line| self.clean(line));
        let said = |at: &mut Progress| at.said = last.unwrap_or_else(|| std::mem::take(&mut at.said));
        if self.sent.get() {
            self.tell(said);
            return true;
        }
        self.go_on(said)
    }

    /// What libgit2 tells of a transfer, and asks: how far it is (told on), whether it
    /// goes on (not once it was given up), and who is there (nobody: `asked`).
    fn callbacks<'w>(&'w self) -> git2::RemoteCallbacks<'w> {
        let mut callbacks = git2::RemoteCallbacks::new();
        callbacks.transfer_progress(|now| self.go_on(|at| (at.objects, at.total, at.bytes) = (now.received_objects(), now.total_objects(), now.received_bytes())));
        // (what the remote says of its own work, of which the last line stands)
        callbacks.sideband_progress(|said| self.said(said));
        // Nobody signs in here yet: the first time the remote asks, what was asked of it
        // ends (an error from here ends it; libgit2 does not ask again).
        callbacks.credentials(|url, _, _| {
            self.asked.set(Some(host(url).to_string()));
            Err(git2::Error::from_str("the remote asks to sign in"))
        });
        callbacks
    }

    /// What a transfer that ended with `e` came to: given up — where git was really told
    /// to stop, and stopped for it —, a sign-in asked for, or what went wrong, in words
    /// that say what to do about it, with libgit2's own after them.
    fn failed(&self, e: git2::Error, url: &str) -> Result<Outcome, Problem> {
        if self.stopped.get() {
            return Ok(Outcome::Cancelled);
        }
        if let Some(host) = self.asked.take() {
            return Err(Problem::NeedsAuth { host });
        }
        let why = self.clean(e.message());
        let said = |text: &str| Err(Problem::Other(notes_core::i18n::tr(text).replace("{}", &why)));
        // A push whose objects were sent, and then the line broke before the remote said
        // whether it took the branch: it may have. Not told as given up (the user may have
        // asked for that too late), nor as not done.
        if self.sent.get() {
            return said("The connection ended before the remote said whether it took the branch ({}). It may have: fetch to see what the remote has.");
        }
        match (e.code(), e.class()) {
            (ErrorCode::Auth, _) => Err(Problem::NeedsAuth { host: host(url).to_string() }),
            (ErrorCode::Certificate, _) | (_, ErrorClass::Ssl) => said("The connection to the remote is not trusted: its certificate could not be verified ({}). Where your organisation signs its servers with a certificate authority of its own, that one has to be known to this computer."),
            // (also what the system says of a line that is not there: no route, nobody listening)
            (_, ErrorClass::Net | ErrorClass::Http | ErrorClass::Os) => said("The remote could not be reached, or stopped answering ({})."),
            _ => Err(match told(e) {
                Problem::Other(_) => Problem::Other(why),
                other => other,
            }),
        }
    }
}

/// `part` of an address with what is written as `%41` read as the letter it stands for.
fn unescaped(part: &str) -> String {
    let (bytes, mut read, mut at) = (part.as_bytes(), vec![], 0);
    while at < bytes.len() {
        let hex = (bytes[at] == b'%').then(|| part.get(at + 1..at + 3).and_then(|hex| u8::from_str_radix(hex, 16).ok())).flatten();
        read.push(hex.unwrap_or(bytes[at]));
        at += if hex.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&read).into_owned()
}

#[cfg(test)]
/// A test talks to a server of its own on this machine, which has no certificate.
pub(crate) static PLAIN_HTTP: AtomicBool = AtomicBool::new(false);

/// Not where the remote at `url` is spoken to in a way the app does not speak: `https://`
/// alone, and a folder of this machine (a path, or `file://`). An SSH remote that was set
/// up by other means is not tried: it would ask for a key the app cannot give.
fn spoken(url: &str) -> Result<(), Problem> {
    #[cfg(test)]
    if PLAIN_HTTP.load(Ordering::Relaxed) && unsigned(url).starts_with("http://127.0.0.1:") {
        return Ok(());
    }
    let local = match url.split_once("://") {
        Some((scheme, _)) => scheme.eq_ignore_ascii_case("file"),
        // (`host:path`, as `git@example.org:notes.git`: SSH. A drive of Windows has one letter.)
        None => !url.split('/').next().is_some_and(|first| first.find(':').is_some_and(|colon| colon > 1)),
    };
    if local || url.get(..8).is_some_and(|scheme| scheme.eq_ignore_ascii_case("https://")) {
        return Ok(());
    }
    Err(refused("Only https:// addresses can be used as a remote in this version (SSH remotes are not supported yet)."))
}

/// The branch checked out in `repo`, by its whole name (`refs/heads/…`); none: there is none.
fn checked_out(repo: &Repository) -> Option<String> {
    repo.find_reference("HEAD").ok()?.symbolic_target_bytes().and_then(|name| std::str::from_utf8(name).ok().map(str::to_string))
}

/// The remote `name` of `repo`, where the app can speak to it, with the address that is
/// used for what is asked (`push`: the one it is sent to, where it has one of its own).
/// Not where that address cannot be read: none is used that was not looked at. And not
/// where the remote is set up so that what is asked could write a reference it is not
/// asked for (`guarded`).
///
/// The one place a remote is taken for fetching, pulling and pushing.
fn remote<'r>(repo: &'r Repository, name: &str, push: bool, wire: &Wire<'_>) -> Result<(git2::Remote<'r>, String), Problem> {
    let remote = match repo.find_remote(name) {
        Ok(remote) => remote,
        Err(e) if e.code() == ErrorCode::NotFound => return Err(refused("No remote is set: there is nothing to fetch from or push to. Set one with “Git: Set remote…”.")),
        Err(e) => return Err(told(e)),
    };
    let unread = || refused("The address of the remote cannot be read (it is no text git and the app agree on): set it anew with “Git: Set remote…”.");
    let own = if push { remote.pushurl().map_err(|_| unread())? } else { None };
    let url = match own {
        Some(url) => url,
        None => remote.url().map_err(|_| unread())?,
    }
    .to_string();
    if url.trim().is_empty() {
        return Err(unread());
    }
    spoken(&url)?;
    guarded(repo, &remote, name, push)?;
    wire.at(&url);
    Ok((remote, url))
}

/// Not where `remote` (called `name`) is set up so that fetching from it, or pushing to it
/// (`push`), could write a reference nobody asked for:
/// - It fetches into anything but what the repository knows of that remote
///   (`refs/remotes/<name>/…`) and its tags — as a mirror does, into the repository's own
///   branches: a fetch would move the branch that is checked out under the files, and take
///   commits with it that were never pushed. A push is the same: libgit2 writes down what
///   the remote took by those same rules.
/// - It has a rule that leaves branches out (`^…`: the pinned libgit2 fetches those all the
///   same), or one without a destination (a push cannot be written down by it).
/// - For a push: it has rules of its own for what is pushed where (`remote.<name>.push`),
///   or pushes all there is (`remote.<name>.mirror`). The app pushes one branch to one
///   branch, and would not do what was set up.
fn guarded(repo: &Repository, remote: &git2::Remote<'_>, name: &str, push: bool) -> Result<(), Problem> {
    let own = format!("refs/remotes/{name}/");
    for spec in remote.refspecs().filter(|spec| spec.direction() == git2::Direction::Fetch) {
        // (by its letters: asked for the destination of a rule that has none, the pinned
        // git2 ends the program)
        let rule = spec.bytes();
        let rule = rule.strip_prefix(b"+").unwrap_or(rule);
        // A rule that leaves branches out, or names no destination: libgit2 fetches what
        // the first leaves out all the same, and cannot write down what a push did by
        // the second. Neither is fetched by, or pushed with.
        let named = || String::from_utf8_lossy(spec.bytes()).into_owned();
        let into = match rule.iter().position(|byte| *byte == b':') {
            Some(colon) if !rule.starts_with(b"^") => &rule[colon + 1..],
            _ => return Err(Problem::Other(notes_core::i18n::tr("The remote “{}” has a rule for fetching that the app does not follow ({}): one that leaves branches out, or names no place to fetch into. Fetch, pull and push with your git tool.").replacen("{}", name, 1).replacen("{}", &named(), 1))),
        };
        if !(into.is_empty() || into.starts_with(own.as_bytes()) || into.starts_with(b"refs/tags/")) {
            return Err(Problem::Other(notes_core::i18n::tr("The remote “{}” is set up to fetch into the repository's own branches ({}), which could move the branch that is checked out. The app does not fetch that way: fetch with your git tool.").replacen("{}", name, 1).replacen("{}", &named(), 1)));
        }
    }
    if push {
        let mirrors = repo.config().is_ok_and(|config| config.get_bool(&format!("remote.{name}.mirror")).unwrap_or(false));
        let rules = remote.push_refspecs().is_ok_and(|rules| !rules.is_empty());
        if mirrors || rules {
            return Err(Problem::Other(notes_core::i18n::tr("The remote “{}” has rules of its own for what is pushed to it (remote.{}.push or .mirror), which the app does not follow: push with your git tool.").replace("{}", name)));
        }
    }
    Ok(())
}

/// The name the repository knows the branch `theirs` (`refs/heads/…`) of `remote` by
/// (`refs/remotes/…`), as it is set up to fetch it; none: it does not fetch that branch.
fn known_as(remote: &git2::Remote<'_>, theirs: &str) -> Option<String> {
    remote.refspecs().filter(|spec| spec.direction() == git2::Direction::Fetch).find_map(|spec| {
        // (only a rule with a destination names one: see `guarded`)
        let rule = spec.bytes();
        let writes = !rule.starts_with(b"^") && rule.contains(&b':');
        (writes && spec.src_matches(theirs)).then(|| spec.transform(theirs).ok()?.as_str().ok().map(str::to_string)).flatten()
    })
}

fn proxy<'a>() -> git2::ProxyOptions<'a> {
    // (the one git is set up with, or the system)
    let mut proxy = git2::ProxyOptions::new();
    proxy.auto();
    proxy
}

/// Fetch what the remote of the branch checked out in the repository of the vault in
/// `folder` has (`origin` where the branch follows none, or none is checked out): its
/// branches as the repository is set up to fetch them, with the tags on what is fetched,
/// and without the branches the remote has no more where git is set up so (`fetch.prune`).
/// Only what the repository knows of the remote changes by it: no branch of its own, no file.
///
/// Given up (`Wire::cancel`), it leaves what was received so far as objects no branch
/// names, which harms nothing.
pub(crate) fn fetch(folder: &Path, wire: &Wire<'_>) -> Result<Outcome, Problem> {
    let (repo, _, _) = place(folder)?;
    let follows = checked_out(&repo).map(|branch| follows(&repo, &branch)).transpose()?.flatten();
    let from = follows.map_or_else(|| "origin".to_string(), |(remote, _)| remote);
    drop(repo);
    Ok(fetched(folder, wire, &from)?.err().unwrap_or(Outcome::Fetched))
}

/// Fetch from the remote `from`, as it is set up (`fetch`). Err: how it ended otherwise
/// than by all being fetched (given up). Nothing of what the remote said it has is looked
/// at here: a name among it that is no text would be no reason to fail.
fn fetched(folder: &Path, wire: &Wire<'_>, from: &str) -> Result<Result<(), Outcome>, Problem> {
    let (repo, _, _) = place(folder)?;
    let (mut remote, url) = remote(&repo, from, false, wire)?;
    between(folder, "fetch");
    let mut options = git2::FetchOptions::new();
    options.remote_callbacks(wire.callbacks()).proxy_options(proxy());
    let done = remote.fetch(&[] as &[&str], Some(&mut options), None);
    drop(options);
    match done {
        // (given up when all was there already: nothing is left to give up)
        Ok(()) => Ok(Ok(())),
        Err(e) => wire.failed(e, &url).map(Err),
    }
}

/// The commit the last fetch in `repo` brought for the branch `theirs` (`refs/heads/…`) of
/// the remote, as git wrote it down (`FETCH_HEAD`: a line for each branch the remote had
/// and the repository is set up to fetch, whether it moved or not). Read as bytes, and
/// only for this one name: what else the remote has is not looked at.
fn brought(repo: &Repository, theirs: &str) -> Option<git2::Oid> {
    let listed = std::fs::read(repo.path().join("FETCH_HEAD")).ok()?;
    let wanted = [b"branch '", theirs.strip_prefix("refs/heads/")?.as_bytes(), b"' of "].concat();
    listed.split(|byte| *byte == b'\n').find_map(|line| {
        // (the commit, whether it is for merging, what it is and where from)
        let mut parts = line.splitn(3, |byte| *byte == b'\t');
        let (id, _, what) = (parts.next()?, parts.next()?, parts.next()?);
        what.starts_with(&wanted).then(|| git2::Oid::from_str(std::str::from_utf8(id).ok()?).ok()).flatten()
    })
}

/// `fetch`, for a pull: only where the merge that follows can be begun at all, as far as
/// that is told without the remote — a branch is checked out, nothing else is going on, no
/// file is in conflict, the vault has no change (`crate::repo::merge` looks at all of it
/// again, and at what the merge would write). So nothing is fetched for minutes and then
/// not merged for a change that was there all along.
///
/// What is pulled is said once, before the remote is spoken to, and held to: the remote
/// and the branch there that the branch is set up to follow, and the name the repository
/// fetches that one under — where it does not fetch it at all, nothing is pulled (another
/// branch is not taken in its place). Only a branch that is set up to follow nothing is
/// merged with its namesake at `origin`, and follows it once that merge was begun (nothing
/// is set up here).
///
/// What comes of it (`Pulled`) names the commit the remote had for that branch in this
/// very fetch: the one git wrote down for it (`brought`, of a list that is made anew by
/// this fetch: the old one is taken away first), which is also what the repository knows
/// the branch to stand at by now — both, so that neither a branch the remote has no more
/// (it is in no list) nor the list of another program's fetch (it fits no name here) is
/// merged. Or (Err) how the fetch ended otherwise: given up.
pub(crate) fn pull(folder: &Path, wire: &Wire<'_>) -> Result<Result<Pulled, Outcome>, Problem> {
    let (repo, root, prefix) = place(folder)?;
    let branch = merged_into(&repo)?;
    let follows = follows(&repo, &branch)?;
    unlocked(&repo)?;
    without_changes(&repo, &repo.index().map_err(told)?, &root, &prefix)?;
    let nothing = || refused("The branch follows no branch of a remote: there is nothing to merge.");
    let adopt = follows.is_none();
    let (from, theirs) = follows.unwrap_or_else(|| ("origin".to_string(), branch.clone()));
    let short = theirs.strip_prefix("refs/heads/").unwrap_or(&theirs).to_string();
    let upstream = match known_as(&remote(&repo, &from, false, wire)?.0, &theirs) {
        Some(upstream) => upstream,
        None if adopt => return Err(nothing()),
        None => return Err(Problem::Other(notes_core::i18n::tr("The branch follows “{}” of the remote “{}”, which this repository is not set up to fetch (remote.{}.fetch): there is nothing to pull it from. Pull with your git tool.").replacen("{}", &short, 1).replace("{}", &from))),
    };
    // (the list of the last fetch: this one writes its own)
    let _ = std::fs::remove_file(repo.path().join("FETCH_HEAD"));
    drop(repo);
    if let Err(ended) = fetched(folder, wire, &from)? {
        return Ok(Err(ended));
    }
    let (repo, _, _) = place(folder)?;
    match brought(&repo, &theirs) {
        Some(id) if repo.refname_to_id(&upstream).ok() == Some(id) => Ok(Ok(Pulled { branch, upstream, id, adopt })),
        Some(_) => Err(refused("The repository changed meanwhile (another program committed or checked out a branch). Nothing was merged; try again.")),
        None if adopt => Err(nothing()),
        None => Err(Problem::Other(notes_core::i18n::tr("The remote has no branch “{}” any more: there is nothing to pull. (What the repository remembers of it is not merged.)").replace("{}", &short))),
    }
}

/// Send the branch checked out in the repository of the vault in `folder` to the branch it
/// follows; where it follows none, to the branch of its name at `origin`, which it follows
/// from then on. What is not committed is no part of it, and does not stand in its way.
///
/// Which branch that is, is git's to say where it is set up to (`push.default`): to the
/// branch that is followed only where that has the same name (`simple`, as git does
/// unasked), whatever it is called (`upstream`), or to the namesake at the remote
/// (`current`). Not at all where git is set up to push nothing unasked, or all branches at
/// once (`nothing`, `matching`), or to another remote than the one the branch follows
/// (`branch.<name>.pushRemote`, `remote.pushDefault`): the app pushes one branch to the
/// remote it pulls from.
///
/// Never by force: where the remote's branch has commits this one has not, nothing is
/// sent, and that is its own outcome (`Outcome::PushRejected`: they are to be pulled
/// first). Sent is only what the remote says it took: libgit2 tells a branch the remote
/// refused as sent all the same, with the refusal beside it, which is looked at.
///
/// Given up, nothing is sent where that was said before the sending began; once the objects
/// are on their way, the push ends as the remote ends it, and is told as that.
pub(crate) fn push(folder: &Path, wire: &Wire<'_>) -> Result<Outcome, Problem> {
    let (repo, _, _) = place(folder)?;
    let Some(branch) = checked_out(&repo) else { return Err(refused("No branch is checked out (a detached HEAD): there is no branch to push. Check out a branch with your git tool first.")) };
    let tip = match repo.refname_to_id(&branch) {
        Ok(tip) => tip,
        Err(e) if e.code() == ErrorCode::NotFound => return Err(refused("The branch has no commit yet: there is nothing to push.")),
        Err(e) => return Err(told(e)),
    };
    let follows = follows(&repo, &branch)?;
    let first = follows.is_none();
    let (to, followed) = follows.unwrap_or_else(|| ("origin".to_string(), branch.clone()));
    let name = branch.strip_prefix("refs/heads/").unwrap_or(&branch);
    let config = repo.config().and_then(|mut config| config.snapshot()).map_err(told)?;
    let set = |key: &str| config.get_string(key).ok().filter(|set| !set.is_empty());
    if let Some(other) = set(&format!("branch.{name}.pushRemote")).or_else(|| set("remote.pushDefault")).filter(|other| *other != to) {
        return Err(Problem::Other(notes_core::i18n::tr("This branch is set up to be pushed to the remote “{}”, another than the one it follows (“{}”). The app pushes to the remote it pulls from: push with your git tool.").replacen("{}", &other, 1).replacen("{}", &to, 1)));
    }
    let theirs = match set("push.default").as_deref().unwrap_or("simple") {
        how @ ("nothing" | "matching") => return Err(Problem::Other(notes_core::i18n::tr("Git is set up to push in a way the app does not push (push.default = {}): push with your git tool.").replace("{}", how))),
        "current" => branch.clone(),
        "upstream" | "tracking" => followed,
        _ if followed != branch => return Err(Problem::Other(notes_core::i18n::tr("This branch follows “{}”, a branch of another name. Git pushes to such a branch only where it is told to (push.default = upstream), and so does the app: push with your git tool, or set that.").replace("{}", followed.strip_prefix("refs/heads/").unwrap_or(&followed)))),
        _ => followed,
    };
    let (mut remote, url) = remote(&repo, &to, true, wire)?;
    between(folder, "push");
    // (what the remote has of the branch, as it says itself when the push begins: not
    // what the repository last knew of it, which may be a branch the remote has no more)
    let has = Cell::new(None);
    let refusal = RefCell::new(None);
    let mut callbacks = wire.callbacks();
    callbacks.push_update_reference(|_, refused| {
        if let Some(why) = refused {
            *refusal.borrow_mut() = Some(wire.clean(why));
        }
        Ok(())
    });
    callbacks.push_transfer_progress(|sent, total, bytes| {
        wire.tell(|at| (at.objects, at.total, at.bytes) = (sent, total, bytes));
    });
    // (the one moment libgit2 asks whether a push goes on: before the objects are sent)
    callbacks.push_negotiation(|updates| {
        has.set(updates.first().map(|update| update.src()));
        if !wire.go_on(|_| {}) {
            return Err(git2::Error::from_str("given up"));
        }
        wire.sent.set(true);
        Ok(())
    });
    let mut options = git2::PushOptions::new();
    options.remote_callbacks(callbacks).proxy_options(proxy());
    let sent = remote.push(&[format!("{branch}:{theirs}")], Some(&mut options));
    drop(options);
    match sent {
        Ok(()) => {}
        Err(e) if e.code() == ErrorCode::NotFastForward && !wire.stopped.get() => return Ok(Outcome::PushRejected),
        Err(e) => return wire.failed(e, &url),
    }
    if let Some(why) = refusal.take() {
        // (as git's servers word a branch that is not ahead of theirs)
        if ["non-fast-forward", "fetch first", "not fast-forward"].iter().any(|ahead| why.contains(ahead)) {
            return Ok(Outcome::PushRejected);
        }
        return Err(Problem::Other(notes_core::i18n::tr("The remote did not take the branch ({}).").replace("{}", &why)));
    }
    let first = first && follow(&repo, &branch, &to, &theirs)?;
    if has.get() == Some(tip) {
        return Ok(Outcome::NothingToPush);
    }
    Ok(Outcome::Pushed { to: format!("{to}/{}", theirs.strip_prefix("refs/heads/").unwrap_or(&theirs)), upstream_set: first })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The app is told of a transfer at its first step, and then not before the time
    /// between two tellings has passed, however many steps there are in between.
    #[test]
    fn a_transfer_is_told_now_and_then() {
        let start = Instant::now();
        let mut throttle = Throttle::new(Duration::from_millis(250));
        let told: Vec<u64> = (0..=1000).step_by(10).filter(|ms| throttle.due(start + Duration::from_millis(*ms))).collect();
        assert_eq!(told, [0, 250, 500, 750, 1000]);
    }

    /// What is told of a transfer through a wire reaches the app no more often than that,
    /// with the last of what there was to tell; and it says whether the transfer goes on.
    #[test]
    fn steps_of_a_transfer_are_not_all_told() {
        let cancel = AtomicBool::new(false);
        let mut told = vec![];
        let mut report = |at: Progress| told.push(at.objects);
        // (a clock of the test's: every step takes a hundredth of a second)
        let (start, steps) = (Instant::now(), Cell::new(0));
        let clock = || {
            steps.set(steps.get() + 1);
            start + Duration::from_millis(10 * steps.get())
        };
        let wire = Wire::new(Path::new("nowhere"), &cancel, &clock, &mut report);
        assert!((1..=100).all(|n| wire.tell(|at| at.objects = n)));
        cancel.store(true, Ordering::Relaxed);
        // (told as given up only where that is the answer to a question of git's)
        assert!(!wire.tell(|at| at.objects = 101) && !wire.stopped.get());
        assert!(!wire.go_on(|at| at.objects = 102) && wire.stopped.get());
        drop(wire);
        assert_eq!(told, [1, 26, 51, 76, 101], "four times a second");
    }

    /// How a transfer that ended with an error is told: as given up only where git was
    /// told to stop and did — not where that was asked too late, and the line broke while
    /// the remote's word on a push was waited for: then nobody knows whether it was taken.
    /// And nothing that signs in at the remote is in what is told.
    #[test]
    fn an_end_is_told_as_what_it_was() {
        let broke = || git2::Error::new(ErrorCode::GenericError, ErrorClass::Net, "the line to https://ann:s3cr3t-token@example.org/notes.git broke (s3cr3t-token)");
        let url = "https://ann:s3cr3t-token@example.org/notes.git";
        let ended = |stopped: bool, sent: bool, cancel: bool| {
            let cancel = AtomicBool::new(cancel);
            let mut report = |_| {};
            let wire = Wire::new(Path::new("nowhere"), &cancel, &Instant::now, &mut report);
            wire.at(url);
            wire.stopped.set(stopped);
            wire.sent.set(sent);
            wire.failed(broke(), url)
        };
        assert_eq!(ended(true, false, true), Ok(Outcome::Cancelled));
        // asked to be given up when all was sent: not given up, and not known to be done
        let Err(Problem::Other(said)) = ended(false, true, true) else { panic!() };
        assert!(said.contains("before the remote said whether it took the branch") && said.contains("fetch to see") && !said.contains("s3cr3t"), "{said}");
        let Err(Problem::Other(said)) = ended(false, false, true) else { panic!() };
        assert!(said.contains("could not be reached") && said.contains("https://example.org/notes.git broke (…)") && !said.contains("s3cr3t"), "{said}");
        assert_eq!(unsigned("fatal: 'https://x:y@h.example/a b' and ssh://git@h/p, also file:///srv/x"), "fatal: 'https://h.example/a b' and ssh://h/p, also file:///srv/x");
        // who signs in is all up to the last `@` before the path, whatever it is written with
        for (url, shown) in [
            ("https://o'brien:DEMO_TOKEN@example.invalid/vault", "https://example.invalid/vault"),
            ("https://ann:p@ss@w0rd@example.invalid:8443/vault?x=a@b", "https://example.invalid:8443/vault?x=a@b"),
            ("https://ann:p%40ss%2Fw0rd@[::1]/vault", "https://[::1]/vault"),
            ("https://example.invalid/path@with/at", "https://example.invalid/path@with/at"),
        ] {
            assert_eq!(unsigned(url), shown);
            assert_eq!(unsigned(&format!("unable to access '{url}': refused")), format!("unable to access '{shown}': refused"));
        }
        assert_eq!((host("https://o'brien:DEMO_TOKEN@example.invalid:8443/vault"), host("https://ann:p%40ss@[::1]:1/v"), host("/srv/notes.git")), ("example.invalid", "::1", ""));
        // and what signed in is told nowhere else either, as it is written or as it reads
        let cancel = AtomicBool::new(false);
        let mut report = |_| {};
        let wire = Wire::new(Path::new("nowhere"), &cancel, &Instant::now, &mut report);
        wire.at("https://o'brien:p%40ss%2Fw0rd@example.invalid/vault");
        assert_eq!(wire.clean("o'brien may not push with p@ss/w0rd (p%40ss%2Fw0rd)"), "… may not push with … (…)");
        // a password is kept out however short it is; a short name is a word like others
        wire.at("https://al:pw@example.invalid/vault");
        assert_eq!(wire.clean("al: pw is no password for 'https://al:pw@example.invalid/vault'"), "al: … is no password for 'https://example.invalid/vault'");
        // an address as it is shown is made of its parts, whatever is written before the host
        for (url, shown) in [("https://a b:DEMO_TOKEN@example.invalid/vault x", "https://example.invalid/vault x"), ("https://a\tb:DEMO@TOKEN@example.invalid", "https://example.invalid"), ("/srv/notes.git", "/srv/notes.git")] {
            assert_eq!(crate::repo::shown(url), shown);
        }

        // what the remote says while a transfer runs stops it where the user gave it up —
        // but not a push whose objects are sent: its end is read, and told as what it was
        let cancel = AtomicBool::new(true);
        let mut report = |_| {};
        let wire = Wire::new(Path::new("nowhere"), &cancel, &Instant::now, &mut report);
        wire.sent.set(true);
        assert!(wire.said(b"remote: a hook says hello\n") && !wire.stopped.get());
        wire.sent.set(false);
        assert!(!wire.said(b"remote: counting objects\n") && wire.stopped.get());
    }

    /// Which addresses of a remote are spoken to, and the host of one.
    #[test]
    fn only_https_and_folders_are_spoken_to() {
        for url in ["https://example.org/notes.git", "HTTPS://example.org/n", "file:///srv/notes.git", "/srv/notes.git", "../notes.git", "C:/notes.git", "notes.git"] {
            assert!(spoken(url).is_ok(), "{url}");
        }
        for url in ["ssh://git@example.org/notes.git", "git@example.org:notes.git", "example.org:notes.git", "git://example.org/notes.git", "http://example.org/notes.git"] {
            assert!(spoken(url).is_err(), "{url}");
        }
        assert_eq!(host("https://ann:secret@example.org:8443/notes.git"), "example.org");
        assert_eq!(host("https://[::1]:8443/notes.git"), "::1");
        assert_eq!(unescaped("p%40ss%2Fw0rd%zz%4"), "p@ss/w0rd%zz%4");
    }
}
