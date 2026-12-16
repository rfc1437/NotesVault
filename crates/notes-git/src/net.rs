//! What is asked of a remote: fetching what it has, and sending it a branch. Each runs on a
//! thread of its own (`crate::work::Worker::remote`), with a look of its own at the
//! repository: a transfer may take minutes, and the repository is read on meanwhile.
//!
//! Nothing here signs in: a remote that asks who is there ends what was asked
//! with `Problem::NeedsAuth`, at once. A certificate is checked as libgit2 checks it, and
//! one that does not hold is never taken. The proxy is the one git or the system is set up
//! with.
use crate::repo::{
    Pulled, account, address, between, follow, follows, host, merged_into, place, refused,
    signed_in_at, site, told, unlocked, unsigned, without_changes,
};
use git2::{ErrorClass, ErrorCode, Repository};
use notes_core::git::{Doing, Outcome, Problem, Progress};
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
    let set = unsafe {
        git2::opts::set_server_connect_timeout_in_milliseconds(CONNECT_MS)
            .and_then(|()| git2::opts::set_server_timeout_in_milliseconds(SILENT_MS))
    };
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
        let due = self
            .last
            .is_none_or(|last| now.saturating_duration_since(last) >= self.every);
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
    secrets: RefCell<Vec<Vec<u8>>>,
    /// what time it is (a test's own, in a test)
    clock: &'a dyn Fn() -> Instant,
    /// the host that asked who is there, and was told nothing (more) it takes
    asked: Cell<Option<String>>,
    /// what signs in, and what was offered of it (`Signs`)
    signs: RefCell<Signs>,
    /// another address than the remote's asked who is there (the remote sent on to it):
    /// its host, where that can be told (else empty)
    elsewhere: Cell<Option<String>>,
}

/// What signs in at the remote one thing that is asked speaks to, and what was offered of
/// it so far: a sign-in is offered to the remote's own host alone, once, and never again
/// where the remote refused it.
#[derive(Default)]
pub(crate) struct Signs {
    /// the password store (asked on this thread, which may wait for it); none: nobody
    /// signs in (a test of a transfer alone)
    store: Option<Box<dyn notes_core::secrets::Store + Send>>,
    /// what the settings hold in place of that store, where the system has none: by account
    in_settings: std::collections::BTreeMap<String, String>,
    /// the sign-in the vault has of its own: the host it is kept for, and its account. It
    /// is offered to that host alone, in place of the one kept for the host.
    own: Option<(String, String)>,
    /// what this was asked for before, where it is asked again after a sign-in: it is
    /// done only where it still goes to the same (`Wire::bound`)
    expect: Option<Expect>,
    /// nothing is asked of the remote: where it would go is told apart, and that is all
    /// (`plan`)
    planning: bool,
    /// where it goes, as it was told apart on this thread right before the remote was
    /// spoken to
    resolved: Option<Destination>,
    /// the remote that is spoken to, as its address is set up (`Wire::at`)
    origin: Option<Origin>,
    /// every name and secret the remote was sent already, by libgit2 (those of its address)
    /// or from here: none is sent a second time
    offered: Vec<(String, String)>,
    /// the kept sign-in is one of those, and the remote asked again
    refused: bool,
}

/// Where something that is asked of a remote goes: told apart on the thread that asks,
/// from the repository as it is set up at that moment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Destination {
    /// the branch that is checked out (empty: none)
    branch: String,
    /// the address that is spoken to — the one a push is sent to, for a push —, without
    /// who signs in there
    url: String,
    /// the branch of the remote that is pushed to, or pulled (empty: a fetch of all)
    theirs: String,
    /// the whole address by a number that tells it from any other, who signs in there
    /// included (another name in it may be another repository, where the remote goes by
    /// who signs in) — and that shows nothing of it
    whole: u64,
}

/// Where something goes that is asked again, or that was asked for and allowed: done only
/// where it still goes there (`Wire::bound`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Expect {
    /// where it goes: where the user was told it would when they allowed it (`plan`), or
    /// where it went when the remote asked who is there, before the user signed in
    pub(crate) goes: Destination,
    /// it was asked of the user and allowed (`plan`) — also once they signed in for it:
    /// signing in changes nothing of what was allowed. Then, of a push, the commit the
    /// branch stood at (that one is sent, and no other), and where the repository stood
    /// (`notes_core::git::Standing`): done only where it stands so still.
    pub(crate) approved: bool,
    pub(crate) tip: Option<git2::Oid>,
    pub(crate) stands: Option<notes_core::git::Standing>,
}

impl Destination {
    /// What the user is told of it before they allow `doing`: from where to where, with
    /// the address as it is shown (nothing of who signs in there, nothing after its path).
    fn said(&self, doing: Doing) -> String {
        // (each as it is, put in once; a name or an address is the repository's to choose:
        // what would not be seen for what it is in it — a line break, a character that
        // turns the writing around — is written out)
        let short = |branch: &str| {
            notes_core::i18n::visible(branch.strip_prefix("refs/heads/").unwrap_or(branch))
        };
        let (tr, fill) = (notes_core::i18n::tr, notes_core::i18n::fill);
        let (branch, url, theirs) = (
            short(&self.branch),
            notes_core::i18n::visible(&self.url),
            short(&self.theirs),
        );
        match doing {
            Doing::Push => fill(
                tr("Branch “{}” → {}, branch “{}”"),
                &[&branch, &url, &theirs],
            ),
            Doing::Pull => fill(
                tr("{}, branch “{}” → branch “{}”"),
                &[&url, &theirs, &branch],
            ),
            _ => fill(tr("All branches of {}"), &[&url]),
        }
    }
}

/// Where `doing` — a fetch, a pull, a push — would go from the vault in `folder`, as the
/// repository is set up right now, and what the user is told of that: told apart by the
/// very code that does it, up to where it would speak to the remote, which it does not.
/// Or why it cannot be done at all (no remote, changes that are not committed before a
/// pull, a way of pushing the app does not push).
pub(crate) fn plan(folder: &Path, doing: Doing) -> Result<(Expect, String), Problem> {
    let (cancel, clock) = (AtomicBool::new(false), Instant::now);
    let mut report = |_| {};
    let wire = Wire::new(folder, &cancel, &clock, &mut report).signing(Signs {
        planning: true,
        ..Signs::default()
    });
    let ended = match doing {
        Doing::Push => push(folder, &wire).map(|_| ()),
        Doing::Pull => pull(folder, &wire).map(|_| ()),
        _ => fetch(folder, &wire).map(|_| ()),
    };
    match (wire.went(), ended) {
        (Some(goes), _) => {
            // (a push sends what the branch has at this moment: that commit, by its name
            // — and there is no allowing a push of which that is not known)
            let tip = match doing {
                Doing::Push => Some(place(folder)?.0.refname_to_id(&goes.branch).map_err(told)?),
                _ => None,
            };
            let said = goes.said(doing);
            let stands = Some(crate::repo::standing(folder)?);
            Ok((
                Expect {
                    goes,
                    approved: true,
                    tip,
                    stands,
                },
                said,
            ))
        }
        (None, Err(problem)) => Err(problem),
        (None, Ok(())) => Err(refused("There is nothing to do.")),
    }
}

/// The remote that is spoken to, as its address says before anything of it is read anew.
struct Origin {
    /// its host as a sign-in is kept for it (`site`)
    site: String,
    /// how it is spoken to (`https`)
    how: String,
    /// its host as it may be written: as set up, as `site`, and with the usual port
    hosts: Vec<String>,
    /// the name that signs in there by the address, as it reads (`%41` read as `A`)
    name: Option<String>,
    /// who signs in by the address, as it may be written before the host: as set up, and
    /// as it reads
    signs: Vec<String>,
}

impl Origin {
    /// Whether libgit2 asks for a sign-in at this very remote: `url` is its address, as
    /// libgit2 writes it anew, and `name` the name libgit2 read out of that.
    ///
    /// libgit2 reads what is written with `%` in an address and writes the address anew
    /// without it: a `/` or an `@` in the name or the password then looks like the end of
    /// the host. So the host is not read out of `url`. It is the remote's where `url`
    /// begins as this remote's address does in one of the ways it may be written, with the
    /// same name read out of it; everything else is another address, and gets nothing.
    fn is(&self, url: &str, name: Option<&str>) -> bool {
        let Some(rest) = url
            .split_once("://")
            .filter(|(how, _)| how.eq_ignore_ascii_case(&self.how))
            .map(|(_, rest)| rest)
        else {
            return false;
        };
        let at_host = |rest: &str| {
            self.hosts.iter().any(|host| {
                rest.get(..host.len())
                    .is_some_and(|start| start.eq_ignore_ascii_case(host))
                    && rest[host.len()..]
                        .chars()
                        .next()
                        .is_none_or(|next| matches!(next, '/' | '?' | '#'))
            })
        };
        match (&self.name, name) {
            (None, None) => at_host(rest),
            (Some(own), Some(name)) if own == name => self.signs.iter().any(|signs| {
                rest.strip_prefix(signs.as_str())
                    .and_then(|rest| rest.strip_prefix('@'))
                    .is_some_and(at_host)
            }),
            _ => false,
        }
    }
}

/// How often at most a sign-in is offered for one thing that is asked: libgit2 asks again
/// whenever the remote refuses one.
const OFFERS: usize = 3;

impl Signs {
    pub(crate) fn new(
        store: Box<dyn notes_core::secrets::Store + Send>,
        in_settings: std::collections::BTreeMap<String, String>,
        expect: Option<Expect>,
    ) -> Signs {
        Signs {
            store: Some(store),
            in_settings,
            expect,
            ..Signs::default()
        }
    }

    /// The sign-in that is kept for the remote: (the name, the secret). What the settings
    /// hold in the store's place where there is something, else what the store keeps.
    /// Nothing is written here: a sign-in is moved from the settings into a store that
    /// answers by signing in again, not by a fetch — which may be an app that was started
    /// before another one kept a newer sign-in, and would put its old one over that.
    fn kept(&mut self) -> Option<(String, String)> {
        let site = self.origin.as_ref()?.site.clone();
        let account = match &self.own {
            Some((host, account)) if *host == site => account.clone(),
            _ => account(&site),
        };
        let kept = match self
            .in_settings
            .get(&account)
            .filter(|kept| !kept.is_empty())
        {
            Some(kept) => kept.clone(),
            None => self.store.as_ref()?.get(&account).ok()??,
        };
        kept.split_once('\n')
            .map(|(name, secret)| (name.to_string(), secret.to_string()))
    }

    /// The vault has a sign-in of its own: kept for the host `own.0`, under the account `own.1`.
    pub(crate) fn of_vault(self, own: Option<(String, String)>) -> Signs {
        Signs { own, ..self }
    }
}

/// What is kept of a sign-in under its account: the name and the secret as one text.
pub(crate) fn kept_as(user: &str, secret: &str) -> String {
    // (a token alone signs in under any name; this one is what GitHub names for it)
    format!(
        "{}\n{secret}",
        if user.trim().is_empty() {
            "x-access-token"
        } else {
            user.trim()
        }
    )
}

struct Told<'a> {
    at: Progress,
    throttle: Throttle,
    report: &'a mut dyn FnMut(Progress),
}

impl<'a> Wire<'a> {
    pub(crate) fn new(
        folder: &'a Path,
        cancel: &'a AtomicBool,
        clock: &'a dyn Fn() -> Instant,
        report: &'a mut dyn FnMut(Progress),
    ) -> Wire<'a> {
        Wire {
            folder,
            cancel,
            clock,
            told: RefCell::new(Told {
                at: Progress::default(),
                throttle: Throttle::new(TOLD_EVERY),
                report,
            }),
            stopped: Cell::new(false),
            sent: Cell::new(false),
            secrets: RefCell::new(vec![]),
            asked: Cell::new(None),
            signs: RefCell::default(),
            elsewhere: Cell::new(None),
        }
    }

    /// What signs in at the remotes that are spoken to.
    pub(crate) fn signing(self, signs: Signs) -> Wire<'a> {
        Wire {
            signs: RefCell::new(signs),
            ..self
        }
    }

    /// Where what was asked went, known once all is done.
    pub(crate) fn went(&self) -> Option<Destination> {
        self.signs.borrow_mut().resolved.take()
    }

    /// What is asked goes from the branch `branch` to (or comes from) `theirs` at `url`,
    /// as the repository is set up right now. Where it is asked again after a sign-in
    /// (`Signs::expect`), that is where it went when the remote asked who is there — or
    /// nothing is sent: a push that waited for a sign-in is not sent to another address,
    /// or another branch, that was set up meanwhile.
    fn bound(&self, branch: &str, url: &str, theirs: &str) -> Result<(), Problem> {
        let whole = {
            use std::hash::{Hash, Hasher};
            let mut hash = std::collections::hash_map::DefaultHasher::new();
            url.hash(&mut hash);
            hash.finish()
        };
        let goes = Destination {
            branch: branch.to_string(),
            url: crate::repo::shown(url),
            theirs: theirs.to_string(),
            whole,
        };
        let mut signs = self.signs.borrow_mut();
        match &signs.expect {
            Some(expect) if expect.goes != goes && expect.approved => {
                return Err(refused(
                    "The remote or the branch is another than when this was asked for and allowed: nothing was fetched or sent. Ask again for what you want.",
                ));
            }
            Some(expect) if expect.goes != goes => {
                return Err(refused(
                    "The remote or the branch is another than when you were asked to sign in: nothing was sent. The sign-in is kept; ask again for what you want.",
                ));
            }
            // (and the repository stands as it stood when the user said yes: the branch,
            // the commit, the merge)
            // (of a push the commit that is sent is held to by itself — `push` —, and
            // says so more to the point where the branch moved on)
            Some(Expect {
                stands: Some(stands),
                tip,
                ..
            }) => {
                let mut now = crate::repo::standing(self.folder)?;
                if tip.is_some() {
                    now.head.clone_from(&stands.head);
                }
                if now != *stands {
                    crate::repo::stands(self.folder, Some(stands))?;
                }
            }
            _ => {}
        }
        signs.resolved = Some(goes);
        // (told apart, and no more: the remote is not spoken to)
        if signs.planning {
            Err(Problem::Other(String::new()))
        } else {
            Ok(())
        }
    }

    /// libgit2 asks who is there, for `url` (`name`: the name it read out of that address;
    /// `how`: what the remote takes). The sign-in that is kept for the remote is offered —
    /// to the remote itself alone (`Origin::is`: another address the remote sent on to
    /// gets nothing, nor does a line that is not signed in at), once, and not where the
    /// remote was sent that very name and secret already (libgit2 offers what the
    /// remote's own address holds before it asks here).
    ///
    /// Asked again after that, the remote refused it: that is told (`Signs::refused`), and
    /// what was asked of the remote ends (`asked`), as it does where nothing is kept.
    fn sign_in(
        &self,
        url: &str,
        name: Option<&str>,
        how: git2::CredentialType,
    ) -> Result<git2::Cred, git2::Error> {
        let nobody = || Err(git2::Error::from_str("the remote asks to sign in"));
        let mut signs = self.signs.borrow_mut();
        let Some(site) = signs
            .origin
            .as_ref()
            .filter(|origin| origin.is(url, name))
            .map(|origin| origin.site.clone())
        else {
            // (which address it is, where that can be read without a doubt)
            self.elsewhere.set(Some(
                site(url)
                    .filter(|_| name.is_none() && !url.contains('@'))
                    .unwrap_or_default(),
            ));
            return nobody();
        };
        self.asked.set(Some(site));
        if !how.contains(git2::CredentialType::USER_PASS_PLAINTEXT) || signs.offered.len() >= OFFERS
        {
            return nobody();
        }
        match signs.kept() {
            Some(kept) if !signs.offered.contains(&kept) => {
                signs.offered.push(kept.clone());
                // (and told to nobody, wherever it stands in what the remote says)
                let mut secrets = self.secrets.borrow_mut();
                secrets.extend(meant(&kept.1));
                secrets.sort_by_key(|secret| std::cmp::Reverse(secret.len()));
                secrets.dedup();
                git2::Cred::userpass_plaintext(&kept.0, &kept.1)
            }
            // (the remote had it, and asks again: it did not take it)
            Some(_) => {
                signs.refused = true;
                nobody()
            }
            None => nobody(),
        }
    }

    /// What ended for the want of a sign-in at `host`: with whether the one that is kept
    /// for it was offered and refused.
    fn unsigned_at(&self, host: String) -> Problem {
        Problem::NeedsAuth {
            host,
            rejected: self.signs.borrow().refused,
        }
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
        blanked(&unsigned(text), &self.secrets.borrow())
    }

    /// The remote is at `url`: what signs in there is known from now on, and never told.
    fn at(&self, url: &str) {
        let signs = address(url).and_then(|(signs, _, _)| signs);
        // (the name, and the password after its first `:`; each also as it reads once what
        // is written with `%` is read. A password is kept out whatever it is; a short name
        // is left: one of two letters is in many a word)
        let (name, password) = signs.map_or((None, None), |signs| {
            signs
                .split_once(':')
                .map_or((Some(signs), None), |(name, password)| {
                    (Some(name), Some(password))
                })
        });
        // (each by what it means: its bytes as an address is read, with what is written
        // with `%` read — `blanked` finds that however it is spelled in what is told. The
        // value as it is written is one of those spellings, and no other value.)
        let both = |part: &str| {
            let [_, read] = meant(part);
            [read]
        };
        // (and what follows the path of the address — after a `?` or a `#` — and each
        // value in it: a token may stand there as well)
        let after = address(url).map_or("", |(_, _, after)| after);
        let after = after.find(['?', '#']).map_or("", |at| &after[at + 1..]);
        // (each value, whatever its length: `?t=ab` holds a token of two characters. A
        // pair without `=` is a value all of it.)
        let values = after
            .split(['&', '#', '?'])
            .map(|pair| pair.split_once('=').map_or(pair, |(_, value)| value))
            .flat_map(both)
            .filter(|value| !value.is_empty());
        let mut secrets: Vec<Vec<u8>> = password
            .into_iter()
            .flat_map(both)
            .filter(|part| !part.is_empty())
            .chain(
                name.into_iter()
                    .flat_map(both)
                    .filter(|part| part.len() >= 4),
            )
            .chain(values)
            .collect();
        secrets.sort_by_key(|secret| std::cmp::Reverse(secret.len()));
        secrets.dedup();
        *self.secrets.borrow_mut() = secrets;
        // The remote, for who signs in there: its host is read here, out of the address as
        // it is set up, and nowhere else (`Origin::is`). What the address itself holds to
        // sign in is libgit2's to offer first, and counts as offered.
        let mut signs = self.signs.borrow_mut();
        (signs.origin, signs.offered) = (None, vec![]);
        let (Some(site), Some((by, host, _)), Some((how, _))) =
            (site(url), address(url), url.split_once("://"))
        else {
            return;
        };
        let usual = if how.eq_ignore_ascii_case("http") {
            "80"
        } else {
            "443"
        };
        let (name, password) = by.map_or((None, None), |by| {
            by.split_once(':')
                .map_or((Some(by), None), |(name, password)| {
                    (Some(name), Some(password))
                })
        });
        let read = by.map(|_| {
            format!(
                "{}{}",
                unescaped(name.unwrap_or_default()),
                password
                    .map(|password| format!(":{}", unescaped(password)))
                    .unwrap_or_default()
            )
        });
        if let (Some(name), Some(password)) = (name, password) {
            signs.offered.push((unescaped(name), unescaped(password)));
        }
        // (a host that is written in brackets, `[::1]`, is given back without them)
        let written = [host.to_string(), site.clone(), format!("{site}:{usual}")];
        let bare = written
            .iter()
            .filter(|host| host.starts_with('['))
            .map(|host| host.replacen('[', "", 1).replacen(']', "", 1))
            .collect::<Vec<_>>();
        let origin = Origin {
            hosts: written.into_iter().chain(bare).collect(),
            how: how.to_string(),
            name: name.map(unescaped),
            signs: by.map(str::to_string).into_iter().chain(read).collect(),
            site,
        };
        signs.origin = Some(origin);
    }

    /// The remote said `said` of its own work, of which the last line stands. Whether the
    /// transfer goes on: git stops for a no — but not once a push has sent its objects.
    /// The remote's word on them is read to its end then: what it says meanwhile (a hook of
    /// its own, after it took the branch) is told, and stops nothing.
    fn said(&self, said: &[u8]) -> bool {
        let said = String::from_utf8_lossy(said);
        let last = said
            .split(['\r', '\n'])
            .map(str::trim)
            .rfind(|line| !line.is_empty())
            .map(|line| self.clean(line));
        let said =
            |at: &mut Progress| at.said = last.unwrap_or_else(|| std::mem::take(&mut at.said));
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
        callbacks.transfer_progress(|now| {
            self.go_on(|at| {
                (at.objects, at.total, at.bytes) = (
                    now.received_objects(),
                    now.total_objects(),
                    now.received_bytes(),
                )
            })
        });
        // (what the remote says of its own work, of which the last line stands)
        callbacks.sideband_progress(|said| self.said(said));
        // (an error from here ends what was asked of the remote: libgit2 does not ask again)
        callbacks.credentials(|url, name, how| self.sign_in(url, name, how));
        callbacks
    }

    /// What a transfer that ended with `e` came to: given up — where git was really told
    /// to stop, and stopped for it —, a sign-in asked for, or what went wrong, in words
    /// that say what to do about it, with libgit2's own after them.
    fn failed(&self, e: git2::Error, url: &str) -> Result<Outcome, Problem> {
        if self.stopped.get() {
            return Ok(Outcome::Cancelled);
        }
        // (the remote sent the app on to another address, which asks who is there: no
        // sign-in goes there, and none is asked for it — it would not be offered either)
        if let Some(other) = self.elsewhere.take() {
            let named = if other.is_empty() {
                notes_core::i18n::tr("another address").to_string()
            } else {
                format!("“{other}”")
            };
            return Err(Problem::Other(notes_core::i18n::tr("The remote sends the app on to {}, which asks to sign in. A sign-in is given only to the host it is kept for: where that address is the right one, set it as the remote.").replace("{}", &named)));
        }
        if let Some(host) = self.asked.take() {
            return Err(self.unsigned_at(host));
        }
        let why = self.clean(e.message());
        let said = |text: &str| {
            Err(Problem::Other(
                notes_core::i18n::tr(text).replace("{}", &why),
            ))
        };
        // A push whose objects were sent, and then the line broke before the remote said
        // whether it took the branch: it may have. Not told as given up (the user may have
        // asked for that too late), nor as not done.
        if self.sent.get() {
            return said(
                "The connection ended before the remote said whether it took the branch ({}). It may have: fetch to see what the remote has.",
            );
        }
        match (e.code(), e.class()) {
            (ErrorCode::Auth, _) => {
                Err(self.unsigned_at(site(url).unwrap_or_else(|| host(url).to_string())))
            }
            (ErrorCode::Certificate, _) | (_, ErrorClass::Ssl) => said(
                "The connection to the remote is not trusted: its certificate could not be verified ({}). Where your organisation signs its servers with a certificate authority of its own, that one has to be known to this computer.",
            ),
            // (what `ssh` said of a line of its own)
            #[cfg(not(target_os = "ios"))]
            (_, ErrorClass::Net) if crate::ssh::place(url).is_some() => {
                Err(Problem::Other(crate::ssh::why(&why, url)))
            }
            // (also what the system says of a line that is not there: no route, nobody listening)
            (_, ErrorClass::Net | ErrorClass::Http | ErrorClass::Os) => {
                said("The remote could not be reached, or stopped answering ({}).")
            }
            _ => Err(match told(e) {
                Problem::Other(_) => Problem::Other(why),
                other => other,
            }),
        }
    }
}

/// `part` of an address with what is written as `%41` read as the letter it stands for.
/// What a value that is to be told nowhere may mean, as bytes: the value as it is
/// written, and as it reads once what is written with `%` in it is read (the same, where
/// it has none). A part of an address means the second. What signs in from the password
/// store was typed, and is not known to be either: both are kept out.
fn meant(value: &str) -> [Vec<u8>; 2] {
    let (bytes, mut read, mut at) = (value.as_bytes(), vec![], 0);
    while at < bytes.len() {
        let hex = (bytes[at] == b'%')
            .then(|| {
                value
                    .get(at + 1..at + 3)
                    .and_then(|hex| u8::from_str_radix(hex, 16).ok())
            })
            .flatten();
        read.push(hex.unwrap_or(bytes[at]));
        at += if hex.is_some() { 3 } else { 1 };
    }
    [bytes.to_vec(), read]
}

/// Where `secret` ends in `text` if it stands there from `at` on, however it is spelled:
/// each of its bytes as it is, or written with `%` and its two digits in large or small
/// letters (`%2F`, `%2f`). By what it means, not by how it is written: `ABC%2fDEF` is
/// `ABC/DEF`. The letters of the secret itself are told apart, large from small. (A `%`
/// of the secret may stand as itself or as `%25`: both are tried.)
fn spelled(text: &[u8], at: usize, secret: &[u8]) -> Option<usize> {
    let Some((byte, rest)) = secret.split_first() else {
        return Some(at);
    };
    let digit = |d: &u8| (*d as char).to_digit(16);
    let escaped = (text.get(at) == Some(&b'%'))
        .then(|| Some(digit(text.get(at + 1)?)? * 16 + digit(text.get(at + 2)?)?))
        .flatten();
    if escaped == Some(u32::from(*byte))
        && let Some(end) = spelled(text, at + 3, rest)
    {
        return Some(end);
    }
    if text.get(at) == Some(byte) {
        spelled(text, at + 1, rest)
    } else {
        None
    }
}

/// `text` with every place blanked where one of `secrets` stands (the longest first),
/// however it is spelled there (`spelled`).
fn blanked(text: &str, secrets: &[Vec<u8>]) -> String {
    let bytes = text.as_bytes();
    let (mut clean, mut at) = (Vec::with_capacity(bytes.len()), 0);
    'text: while at < bytes.len() {
        for secret in secrets.iter().filter(|secret| !secret.is_empty()) {
            if let Some(end) = spelled(bytes, at, secret) {
                clean.extend("…".as_bytes());
                at = end;
                continue 'text;
            }
        }
        clean.push(bytes[at]);
        at += 1;
    }
    String::from_utf8_lossy(&clean).into_owned()
}

pub(crate) fn unescaped(part: &str) -> String {
    let (bytes, mut read, mut at) = (part.as_bytes(), vec![], 0);
    while at < bytes.len() {
        let hex = (bytes[at] == b'%')
            .then(|| {
                part.get(at + 1..at + 3)
                    .and_then(|hex| u8::from_str_radix(hex, 16).ok())
            })
            .flatten();
        read.push(hex.unwrap_or(bytes[at]));
        at += if hex.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&read).into_owned()
}

/// Whether SSH remotes are spoken to at all: not on a system where the app can start no
/// program for them (`crate::ssh` is not there).
pub(crate) const SSH: bool = cfg!(not(target_os = "ios"));

/// Whether `url` is an SSH address the app speaks to (`crate::ssh::place`). `ssh`: whether
/// it speaks SSH at all (`SSH`).
pub(crate) fn by_ssh(url: &str, ssh: bool) -> bool {
    #[cfg(not(target_os = "ios"))]
    let found = crate::ssh::place(url).is_some();
    #[cfg(target_os = "ios")]
    let found = {
        let _ = url;
        false
    };
    ssh && found
}

/// What is said of an address that is not spoken to; `ssh`: as `by_ssh`.
pub(crate) fn unspoken(ssh: bool) -> Problem {
    refused(if ssh {
        "Only https:// and SSH addresses (ssh://…, user@host:path) can be used as a remote."
    } else {
        "Only https:// addresses can be used as a remote here: SSH remotes are not available on this system."
    })
}

/// Not where the remote at `url` is spoken to in a way the app does not speak: `https://`,
/// SSH (`crate::ssh`, where the system has that), and a folder of this machine (a path, or
/// `file://`).
fn spoken(url: &str) -> Result<(), Problem> {
    spoken_with(url, SSH)
}

/// `spoken`, on a system that speaks SSH (`ssh`) or does not.
fn spoken_with(url: &str, ssh: bool) -> Result<(), Problem> {
    if signed_in_at(url) || by_ssh(url, ssh) {
        return Ok(());
    }
    let local = match url.split_once("://") {
        Some((scheme, _)) => scheme.eq_ignore_ascii_case("file"),
        // (`host:path` that is no SSH address the app speaks to. A drive of Windows has one letter.)
        None => !url
            .split('/')
            .next()
            .is_some_and(|first| first.find(':').is_some_and(|colon| colon > 1)),
    };
    if local {
        return Ok(());
    }
    Err(unspoken(ssh))
}

/// The branch checked out in `repo`, by its whole name (`refs/heads/…`); none: there is none.
fn checked_out(repo: &Repository) -> Option<String> {
    repo.find_reference("HEAD")
        .ok()?
        .symbolic_target_bytes()
        .and_then(|name| std::str::from_utf8(name).ok().map(str::to_string))
}

/// The remote `name` of `repo`, where the app can speak to it, with the address that is
/// used for what is asked (`push`: the one it is sent to, where it has one of its own).
/// Not where that address cannot be read: none is used that was not looked at. And not
/// where the remote is set up so that what is asked could write a reference it is not
/// asked for (`guarded`).
///
/// The one place a remote is taken for fetching, pulling and pushing.
fn remote<'r>(
    repo: &'r Repository,
    name: &str,
    push: bool,
    wire: &Wire<'_>,
) -> Result<(git2::Remote<'r>, String), Problem> {
    let remote = match repo.find_remote(name) {
        Ok(remote) => remote,
        Err(e) if e.code() == ErrorCode::NotFound => {
            return Err(refused(
                "No remote is set: there is nothing to fetch from or push to. Set one with “Git: Set remote…”.",
            ));
        }
        Err(e) => return Err(told(e)),
    };
    let unread = || {
        refused(
            "The address of the remote cannot be read (it is no text git and the app agree on): set it anew with “Git: Set remote…”.",
        )
    };
    let own = if push {
        remote.pushurl().map_err(|_| unread())?
    } else {
        None
    };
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
fn guarded(
    repo: &Repository,
    remote: &git2::Remote<'_>,
    name: &str,
    push: bool,
) -> Result<(), Problem> {
    let own = format!("refs/remotes/{name}/");
    for spec in remote
        .refspecs()
        .filter(|spec| spec.direction() == git2::Direction::Fetch)
    {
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
            _ => {
                return Err(Problem::Other(notes_core::i18n::fill(
                    notes_core::i18n::tr(
                        "The remote “{}” has a rule for fetching that the app does not follow ({}): one that leaves branches out, or names no place to fetch into. Fetch, pull and push with your git tool.",
                    ),
                    &[name, &named()],
                )));
            }
        };
        if !(into.is_empty() || into.starts_with(own.as_bytes()) || into.starts_with(b"refs/tags/"))
        {
            return Err(Problem::Other(notes_core::i18n::fill(
                notes_core::i18n::tr(
                    "The remote “{}” is set up to fetch into the repository's own branches ({}), which could move the branch that is checked out. The app does not fetch that way: fetch with your git tool.",
                ),
                &[name, &named()],
            )));
        }
    }
    if push {
        let mirrors = repo.config().is_ok_and(|config| {
            config
                .get_bool(&format!("remote.{name}.mirror"))
                .unwrap_or(false)
        });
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
    remote
        .refspecs()
        .filter(|spec| spec.direction() == git2::Direction::Fetch)
        .find_map(|spec| {
            // (only a rule with a destination names one: see `guarded`)
            let rule = spec.bytes();
            let writes = !rule.starts_with(b"^") && rule.contains(&b':');
            (writes && spec.src_matches(theirs))
                .then(|| {
                    spec.transform(theirs)
                        .ok()?
                        .as_str()
                        .ok()
                        .map(str::to_string)
                })
                .flatten()
        })
}

/// The proxy what is asked of the remote `name` at `url` goes through: the one git or the
/// environment is set up with (`http.proxy`, `remote.<name>.proxy`, `https_proxy`), which
/// libgit2 reads itself — and where neither names one, the one the system is set up with
/// (`notes_core::proxy::system`), so that it need not be set up again for git. Asked on
/// the thread that speaks to the remote: the system may look for a proxy on the network.
///
/// `config`: git's settings as they hold for the remote — the repository's, or the user's
/// where there is no repository yet (a clone).
fn proxy<'a>(
    config: Result<git2::Config, git2::Error>,
    name: &str,
    url: &str,
) -> git2::ProxyOptions<'a> {
    let mut proxy = git2::ProxyOptions::new();
    // (git's own word, also an empty one — which says "none" —, comes first)
    let by_git = config.is_ok_and(|config| {
        let named = config.get_entry(&format!("remote.{name}.proxy")).is_ok();
        named
            || config
                .entries(Some(r"^http\.(.*\.)?proxy$"))
                .is_ok_and(|mut entries| entries.next().is_some())
    });
    let by_environment = ["https_proxy", "HTTPS_PROXY", "http_proxy", "HTTP_PROXY"]
        .iter()
        .any(|name| std::env::var_os(name).is_some_and(|proxy| !proxy.is_empty()));
    let system = if by_git || by_environment {
        None
    } else {
        notes_core::proxy::system(url)
    };
    match system {
        Some(system) => proxy.url(&system),
        None => proxy.auto(),
    };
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
    let branch = checked_out(&repo);
    let follows = branch
        .as_ref()
        .map(|branch| follows(&repo, branch))
        .transpose()?
        .flatten();
    let from = follows.map_or_else(|| "origin".to_string(), |(remote, _)| remote);
    drop(repo);
    Ok(fetched(
        folder,
        wire,
        &from,
        branch.as_deref().unwrap_or_default(),
        "",
    )?
    .err()
    .unwrap_or(Outcome::Fetched))
}

/// Fetch from the remote `from`, as it is set up (`fetch`). Err: how it ended otherwise
/// than by all being fetched (given up). Nothing of what the remote said it has is looked
/// at here: a name among it that is no text would be no reason to fail.
fn fetched(
    folder: &Path,
    wire: &Wire<'_>,
    from: &str,
    branch: &str,
    theirs: &str,
) -> Result<Result<(), Outcome>, Problem> {
    let (repo, _, _) = place(folder)?;
    let (mut remote, url) = remote(&repo, from, false, wire)?;
    wire.bound(branch, &url, theirs)?;
    between(folder, "fetch");
    let mut options = git2::FetchOptions::new();
    options
        .remote_callbacks(wire.callbacks())
        .proxy_options(proxy(repo.config(), from, &url));
    let done = remote.fetch(&[] as &[&str], Some(&mut options), None);
    drop(options);
    match done {
        // (given up when all was there already: nothing is left to give up)
        Ok(()) => Ok(Ok(())),
        Err(e) => wire.failed(e, &url).map(Err),
    }
}

/// Clone the repository at `url` into the folder `dir`, which is made for it, with the
/// folders above it that are not there yet: all its branches as a remote `origin`, and the
/// branch the remote names as its first checked out. Spoken to as every remote is
/// (`spoken`), told how far it is and given up as a fetch is, and signed in at with what is
/// kept for its host.
///
/// Never into what is there: a folder that holds something, or a file, is refused before
/// anything is asked of the remote, and is not touched. Where it fails or is given up,
/// nothing of it is left: what was made for it is taken away again — a folder that was
/// there before (an empty one) stays, empty as it was.
pub(crate) fn clone(url: &str, dir: &Path, wire: &Wire<'_>) -> Result<Outcome, Problem> {
    spoken(url)?;
    // (looked at again by libgit2 at the moment it begins, which makes nothing in a
    // folder that holds something either)
    if dir.symlink_metadata().is_ok()
        && !dir
            .read_dir()
            .is_ok_and(|mut entries| entries.next().is_none())
    {
        return Err(Problem::Other(notes_core::i18n::tr("“{}” is there already, and is not an empty folder: nothing was cloned. Choose another name or another place.").replace("{}", &dir.display().to_string())));
    }
    // (the folders above it that are made with it, the nearest first: they go with it)
    let made: Vec<&Path> = dir
        .ancestors()
        .skip(1)
        .take_while(|above| !above.as_os_str().is_empty() && !above.exists())
        .collect();
    wire.at(url);
    between(dir.parent().unwrap_or(dir), "clone");
    let mut options = git2::FetchOptions::new();
    options
        .remote_callbacks(wire.callbacks())
        .proxy_options(proxy(git2::Config::open_default(), "origin", url));
    // (a folder of this machine is fetched from as every remote is, by git's own way of
    // speaking: told how far it is, given up where the user says so — and no file of the
    // clone is one of the remote's own)
    let done = git2::build::RepoBuilder::new()
        .clone_local(git2::build::CloneLocal::None)
        .fetch_options(options)
        .clone(url, dir)
        .map(drop);
    match done {
        Ok(()) => Ok(Outcome::Cloned {
            dir: dir.to_path_buf(),
        }),
        Err(e) => {
            // (libgit2 has taken away what it made of `dir`; a folder above it is taken
            // away only while it is empty: nothing that is not the clone's goes with it)
            for above in made {
                if std::fs::remove_dir(above).is_err() {
                    break;
                }
            }
            wire.failed(e, url)
        }
    }
}

/// The commit the last fetch in `repo` brought for the branch `theirs` (`refs/heads/…`) of
/// the remote, as git wrote it down (`FETCH_HEAD`: a line for each branch the remote had
/// and the repository is set up to fetch, whether it moved or not). Read as bytes, and
/// only for this one name: what else the remote has is not looked at.
fn brought(repo: &Repository, theirs: &str) -> Option<git2::Oid> {
    let listed = std::fs::read(repo.path().join("FETCH_HEAD")).ok()?;
    let wanted = [
        b"branch '",
        theirs.strip_prefix("refs/heads/")?.as_bytes(),
        b"' of ",
    ]
    .concat();
    listed.split(|byte| *byte == b'\n').find_map(|line| {
        // (the commit, whether it is for merging, what it is and where from)
        let mut parts = line.splitn(3, |byte| *byte == b'\t');
        let (id, _, what) = (parts.next()?, parts.next()?, parts.next()?);
        what.starts_with(&wanted)
            .then(|| git2::Oid::from_str(std::str::from_utf8(id).ok()?).ok())
            .flatten()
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
    // (where the branch stands now, before anything is asked of the remote: what is
    // fetched is merged into this commit alone, `Pulled::head`)
    let head = repo.refname_to_id(&branch).ok();
    let follows = follows(&repo, &branch)?;
    unlocked(&repo)?;
    without_changes(&repo, &repo.index().map_err(told)?, &root, &prefix)?;
    let nothing =
        || refused("The branch follows no branch of a remote: there is nothing to merge.");
    let adopt = follows.is_none();
    let (from, theirs) = follows.unwrap_or_else(|| ("origin".to_string(), branch.clone()));
    let short = theirs
        .strip_prefix("refs/heads/")
        .unwrap_or(&theirs)
        .to_string();
    let upstream = match known_as(&remote(&repo, &from, false, wire)?.0, &theirs) {
        Some(upstream) => upstream,
        None if adopt => return Err(nothing()),
        None => {
            return Err(Problem::Other(notes_core::i18n::fill(
                notes_core::i18n::tr(
                    "The branch follows “{}” of the remote “{}”, which this repository is not set up to fetch (remote.{}.fetch): there is nothing to pull it from. Pull with your git tool.",
                ),
                &[&short, &from, &from],
            )));
        }
    };
    // (the list of the last fetch: this one writes its own — where it fetches at all)
    if !wire.signs.borrow().planning {
        let _ = std::fs::remove_file(repo.path().join("FETCH_HEAD"));
    }
    drop(repo);
    if let Err(ended) = fetched(folder, wire, &from, &branch, &theirs)? {
        return Ok(Err(ended));
    }
    let (repo, _, _) = place(folder)?;
    match brought(&repo, &theirs) {
        Some(id) if repo.refname_to_id(&upstream).ok() == Some(id) => Ok(Ok(Pulled { branch, upstream, id, head, adopt, plain: false })),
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
    let Some(branch) = checked_out(&repo) else {
        return Err(refused(
            "No branch is checked out (a detached HEAD): there is no branch to push. Check out a branch with your git tool first.",
        ));
    };
    let tip = match repo.refname_to_id(&branch) {
        Ok(tip) => tip,
        Err(e) if e.code() == ErrorCode::NotFound => {
            return Err(refused(
                "The branch has no commit yet: there is nothing to push.",
            ));
        }
        Err(e) => return Err(told(e)),
    };
    let follows = follows(&repo, &branch)?;
    let first = follows.is_none();
    let (to, followed) = follows.unwrap_or_else(|| ("origin".to_string(), branch.clone()));
    let name = branch.strip_prefix("refs/heads/").unwrap_or(&branch);
    let config = repo
        .config()
        .and_then(|mut config| config.snapshot())
        .map_err(told)?;
    let set = |key: &str| config.get_string(key).ok().filter(|set| !set.is_empty());
    if let Some(other) = set(&format!("branch.{name}.pushRemote"))
        .or_else(|| set("remote.pushDefault"))
        .filter(|other| *other != to)
    {
        return Err(Problem::Other(notes_core::i18n::fill(
            notes_core::i18n::tr(
                "This branch is set up to be pushed to the remote “{}”, another than the one it follows (“{}”). The app pushes to the remote it pulls from: push with your git tool.",
            ),
            &[&other, &to],
        )));
    }
    let theirs = match set("push.default").as_deref().unwrap_or("simple") {
        how @ ("nothing" | "matching") => return Err(Problem::Other(notes_core::i18n::tr("Git is set up to push in a way the app does not push (push.default = {}): push with your git tool.").replace("{}", how))),
        "current" => branch.clone(),
        "upstream" | "tracking" => followed,
        _ if followed != branch => return Err(Problem::Other(notes_core::i18n::tr("This branch follows “{}”, a branch of another name. Git pushes to such a branch only where it is told to (push.default = upstream), and so does the app: push with your git tool, or set that.").replace("{}", followed.strip_prefix("refs/heads/").unwrap_or(&followed)))),
        _ => followed,
    };
    let (mut remote, url) = remote(&repo, &to, true, wire)?;
    wire.bound(&branch, &url, &theirs)?;
    // What was asked for and allowed is the sending of the commits the user was told of:
    // where the branch stands at another by now (another program committed meanwhile),
    // nothing is sent. Looked at here, and again at the last moment before the sending.
    let moved = || {
        refused(
            "The branch has other commits than when this push was asked for and allowed: nothing was sent. Ask again for what you want.",
        )
    };
    let approved = wire
        .signs
        .borrow()
        .expect
        .as_ref()
        .and_then(|expect| expect.tip);
    if approved.is_some_and(|approved| approved != tip) {
        return Err(moved());
    }
    let other = Cell::new(false);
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
        if approved.is_some_and(|approved| updates.iter().any(|update| update.dst() != approved)) {
            other.set(true);
            return Err(git2::Error::from_str("another commit"));
        }
        if !wire.go_on(|_| {}) {
            return Err(git2::Error::from_str("given up"));
        }
        wire.sent.set(true);
        Ok(())
    });
    let mut options = git2::PushOptions::new();
    options
        .remote_callbacks(callbacks)
        .proxy_options(proxy(repo.config(), &to, &url));
    let sent = remote.push(&[format!("{branch}:{theirs}")], Some(&mut options));
    drop(options);
    if other.get() {
        return Err(moved());
    }
    match sent {
        Ok(()) => {}
        Err(e) if e.code() == ErrorCode::NotFastForward && !wire.stopped.get() => {
            return Ok(Outcome::PushRejected);
        }
        Err(e) => return wire.failed(e, &url),
    }
    if let Some(why) = refusal.take() {
        // (as git's servers word a branch that is not ahead of theirs)
        if ["non-fast-forward", "fetch first", "not fast-forward"]
            .iter()
            .any(|ahead| why.contains(ahead))
        {
            return Ok(Outcome::PushRejected);
        }
        return Err(Problem::Other(
            notes_core::i18n::tr("The remote did not take the branch ({}).").replace("{}", &why),
        ));
    }
    let first = first && follow(&repo, &branch, &to, &theirs)?;
    if has.get() == Some(tip) {
        return Ok(Outcome::NothingToPush);
    }
    Ok(Outcome::Pushed {
        to: format!(
            "{to}/{}",
            theirs.strip_prefix("refs/heads/").unwrap_or(&theirs)
        ),
        upstream_set: first,
    })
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
        let told: Vec<u64> = (0..=1000)
            .step_by(10)
            .filter(|ms| throttle.due(start + Duration::from_millis(*ms)))
            .collect();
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
        let broke = || {
            git2::Error::new(
                ErrorCode::GenericError,
                ErrorClass::Net,
                "the line to https://ann:s3cr3t-token@example.org/notes.git broke (s3cr3t-token)",
            )
        };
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
        let Err(Problem::Other(said)) = ended(false, true, true) else {
            panic!()
        };
        assert!(
            said.contains("before the remote said whether it took the branch")
                && said.contains("fetch to see")
                && !said.contains("s3cr3t"),
            "{said}"
        );
        let Err(Problem::Other(said)) = ended(false, false, true) else {
            panic!()
        };
        assert!(
            said.contains("could not be reached")
                && said.contains("https://example.org/notes.git broke (…)")
                && !said.contains("s3cr3t"),
            "{said}"
        );
        assert_eq!(
            unsigned("fatal: 'https://x:y@h.example/a b' and ssh://git@h/p, also file:///srv/x"),
            "fatal: 'https://h.example/a b' and ssh://h/p, also file:///srv/x"
        );
        // what follows the path of an address is no more told than who signs in there
        assert_eq!(
            unsigned("see https://h.example/repo?access_token=secret&x=1#frag for more"),
            "see https://h.example/repo for more"
        );
        assert_eq!(
            unsigned("denied ('https://u:p@h.example/r.git?token=secret'), sorry."),
            "denied ('https://h.example/r.git'), sorry."
        );
        assert_eq!(unsigned("https://h.example/#secret"), "https://h.example/");
        // each address by itself, wherever it stands and however it is written
        assert_eq!(
            unsigned("<https://a/repo>,<HTTPS://bot:ABC%2FDEF@b/r>"),
            "<https://a/repo>,<HTTPS://b/r>"
        );
        assert_eq!(unsigned("a://b://u:p@c/d e"), "a://b://c/d e");
        assert_eq!(
            unsigned("<https://u:p@[::1]:8443/r?t=x>, https://[::1]/r#x."),
            "<https://[::1]:8443/r>, https://[::1]/r"
        );
        assert_eq!(
            unsigned("https://h/go?to=https://u:p@c/d?k=v&next=ssh://x@y/z end"),
            "https://h/gohttps://c/dssh://y/z end"
        );
        // with nothing that says how the host is spoken to: who signs in goes all the same
        assert_eq!(
            unsigned("no scheme ://u:p@h/x, 1://u:p@h/x"),
            "no scheme ://h/x, 1://h/x"
        );
        assert_eq!(
            unsigned(
                "redirect //bot:tok@mirror.invalid/r, or deploy:tok@mirror.invalid:r.git; 'a:b@[::1]/x'"
            ),
            "redirect //mirror.invalid/r, or mirror.invalid:r.git; '[::1]/x'"
        );
        // (an address without a way to speak is one: what follows `?` and `#` goes, and a
        // password may hold what ends an address in running text)
        assert_eq!(
            unsigned("redirect //mirror.invalid/r?token=EXAMPLE#PRIVATE, then"),
            "redirect //mirror.invalid/r, then"
        );
        assert_eq!(
            unsigned("to //bot:one,two;three@mirror.invalid/r (moved)"),
            "to //mirror.invalid/r (moved)"
        );
        assert_eq!(
            unsigned("a//b stays, // a remark stays, x = //h/p?k=v"),
            "a//b stays, // a remark stays, x = //h/p"
        );
        assert_eq!(unsigned("u:p@ss@h u:p@https://x:y@h/z"), "h https://h/z");
        // (a name alone is no secret: an e-mail address, the address git is cloned from by SSH)
        assert_eq!(
            unsigned("ask ann@example.invalid, or clone git@github.com:org/repo.git (at 12:30)"),
            "ask ann@example.invalid, or clone git@github.com:org/repo.git (at 12:30)"
        );

        // Texts made of addresses with a token in every place one can stand, joined by
        // everything that can stand between addresses, in brackets and quotes, with
        // schemes written large and small: no token is left in any of them.
        let (token, coded) = ("T0K3N-s3ntinel", "T0K3N%2Ds3ntinel");
        let mut urls = vec![];
        for scheme in ["https", "HTTPS", "Http", "ssh", "git+ssh", "x-y.z"] {
            for secret in [token, coded] {
                urls.extend([
                    format!("{scheme}://bot:{secret}@h.example/r.git"),
                    format!("{scheme}://{secret}@h.example/r.git"),
                    format!("{scheme}://h.example/r.git?access_token={secret}&n=1"),
                    format!("{scheme}://h.example/r.git#{secret}"),
                    format!("{scheme}://u:{secret}@h.example:8443/r?t={secret}#{secret}"),
                    format!("{scheme}://u:p@ss:{secret}@[::1]/r"),
                    format!("//bot:{secret}@h.example/r.git"),
                    format!("bot:{secret}@h.example:r.git"),
                    format!("//{secret}:x@[::1]/r"),
                    format!("{scheme}://[::1]:8443/r?token={secret}#{secret}"),
                    format!("{scheme}://{secret}@[fe80::1%25en0]/r.git?k={secret}"),
                ]);
            }
        }
        let between = [
            " ", "\n", "\t", ",", ";", ">,<", "\",\"", "','", "`", ")(", "][", "}{", ", ", "\r\n",
            "\u{0}", "> <",
        ];
        let around = [
            ("", ""),
            ("<", ">"),
            ("'", "'"),
            ("\"", "\""),
            ("(", ")"),
            ("[", "]"),
            ("{", "}"),
            ("`", "`"),
            ("see ", "."),
            ("see ", ", or"),
            ("=", ";"),
        ];
        let mut texts = 0;
        for (at, first) in urls.iter().enumerate() {
            for (k, joint) in between.iter().enumerate() {
                let (open, close) = around[(at + k) % around.len()];
                let second = &urls[(at * 7 + k * 3 + 1) % urls.len()];
                let third = &urls[(at * 5 + k + 2) % urls.len()];
                let text = format!(
                    "remote: {open}{first}{close}{joint}{open}{second}{close}{joint}{third} end"
                );
                let told = unsigned(&text);
                assert!(
                    !told.contains("T0K3N") && !told.contains("s3ntinel"),
                    "{text:?} -> {told:?}"
                );
                assert!(
                    told.starts_with("remote: ")
                        && (told.contains("h.example") || told.contains("[::1]")),
                    "{told:?}"
                );
                texts += 1;
            }
        }
        assert!(texts > 1000);
        // And what the operation knows to sign in with, or to stand after the path of
        // its remote's address, is told nowhere — whatever its length, written as it is
        // or with `%`; a name from four characters on.
        let (cancel, clock) = (AtomicBool::new(false), Instant::now);
        let mut report = |_| {};
        let wire = Wire::new(Path::new(""), &cancel, &clock, &mut report);
        wire.at("https://anna:p%2Fw@example.invalid/vault?t=ab&key=x%20y#f1");
        assert_eq!(
            wire.clean("anna said p%2Fw or p/w, t ab, key x%20y or x y, and f1; an was here"),
            "… said … or …, t …, key … or …, and …; an was here"
        );
        // By what it means, however it is spelled: a `%` and its digits in large or
        // small letters, some of it written out and some not.
        let known = |values: &[&str]| {
            let mut secrets: Vec<Vec<u8>> = values
                .iter()
                .map(|value| {
                    let [_, read] = meant(value);
                    read
                })
                .collect();
            secrets.sort_by_key(|secret| std::cmp::Reverse(secret.len()));
            secrets.dedup();
            secrets
        };
        let secrets = known(&["ABC%2FDEF"]);
        assert_eq!(
            blanked(
                "ABC%2FDEF ABC%2fDEF ABC/DEF %41BC/D%45F %41%42%43%2f%44%45%46 abc/def ABC%252FDEF ABC%2 ABC/DE",
                &secrets
            ),
            "… … … … … abc/def ABC%252FDEF ABC%2 ABC/DE"
        );
        // (what is written twice over is another value — unless that is the secret)
        assert_eq!(
            blanked("ABC%252FDEF and ABC%2FDEF", &known(&["ABC%252FDEF"])),
            "… and …"
        );
        assert_eq!(
            blanked("50%off 50%25off 50%2525off", &known(&["50%off"])),
            "… … 50%2525off"
        );
        // next to each other, one in another, and one of a single byte
        assert_eq!(
            blanked("abab abcab xabx", &known(&["ab", "abc"])),
            "…… …… x…x"
        );
        assert_eq!(blanked("a%61A/x", &known(&["a"])), "……A/x");
        assert_eq!(
            blanked("käse k%C3%a4se K%c3%A4se", &known(&["käse"])),
            "… … K%c3%A4se"
        );
        // (a long text, with much that begins like a secret: in a time that grows with it)
        let long = "ABC%2FDE ABC/DE %41BC ".repeat(40_000) + "ABC%2fDEF";
        let started = Instant::now();
        let told = blanked(&long, &secrets);
        assert!(
            told.ends_with("ABC/DE %41BC …")
                && told.matches('…').count() == 1
                && started.elapsed() < Duration::from_secs(5),
            "{:?}",
            started.elapsed()
        );
        // where something goes, as the user is asked for it: each part once and as it is,
        // and what would not be seen in a name or an address written out
        let goes = Destination {
            branch: "refs/heads/topic{}".into(),
            url: "/srv/{}/a\nSend it to evil.example instead".into(),
            theirs: "refs/heads/ma\u{202e}in".into(),
            whole: 0,
        };
        assert_eq!(
            goes.said(Doing::Push),
            "Branch “topic{}” → /srv/{}/a\\u{a}Send it to evil.example instead, branch “ma\\u{202e}in”"
        );
        assert_eq!(
            goes.said(Doing::Pull),
            "/srv/{}/a\\u{a}Send it to evil.example instead, branch “ma\\u{202e}in” → branch “topic{}”"
        );
        // who signs in is all up to the last `@` before the path, whatever it is written with
        for (url, shown) in [
            (
                "https://o'brien:DEMO_TOKEN@example.invalid/vault",
                "https://example.invalid/vault",
            ),
            (
                "https://ann:p@ss@w0rd@example.invalid:8443/vault?x=a@b",
                "https://example.invalid:8443/vault",
            ),
            (
                "https://ann:p%40ss%2Fw0rd@[::1]/vault",
                "https://[::1]/vault",
            ),
            (
                "https://example.invalid/path@with/at",
                "https://example.invalid/path@with/at",
            ),
        ] {
            assert_eq!(unsigned(url), shown);
            assert_eq!(
                unsigned(&format!("unable to access '{url}': refused")),
                format!("unable to access '{shown}': refused")
            );
        }
        assert_eq!(
            (
                host("https://o'brien:DEMO_TOKEN@example.invalid:8443/vault"),
                host("https://ann:p%40ss@[::1]:1/v"),
                host("/srv/notes.git")
            ),
            ("example.invalid", "::1", "")
        );
        // and what signed in is told nowhere else either, as it is written or as it reads
        let cancel = AtomicBool::new(false);
        let mut report = |_| {};
        let wire = Wire::new(Path::new("nowhere"), &cancel, &Instant::now, &mut report);
        wire.at("https://o'brien:p%40ss%2Fw0rd@example.invalid/vault");
        assert_eq!(
            wire.clean("o'brien may not push with p@ss/w0rd (p%40ss%2Fw0rd)"),
            "… may not push with … (…)"
        );
        // a password is kept out however short it is; a short name is a word like others
        wire.at("https://al:pw@example.invalid/vault");
        assert_eq!(
            wire.clean("al: pw is no password for 'https://al:pw@example.invalid/vault'"),
            "al: … is no password for 'https://example.invalid/vault'"
        );
        // an address as it is shown is made of its parts, whatever is written before the host
        for (url, shown) in [
            (
                "https://a b:DEMO_TOKEN@example.invalid/vault x",
                "https://example.invalid/vault x",
            ),
            (
                "https://a\tb:DEMO@TOKEN@example.invalid",
                "https://example.invalid",
            ),
            ("/srv/notes.git", "/srv/notes.git"),
        ] {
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

    /// libgit2 asks who is there with the remote's address written anew: the host of a
    /// remote that is written in brackets comes back without them, with the usual port or
    /// another — and is the remote's. Another host is not.
    #[test]
    fn a_host_in_brackets_is_the_remotes_without_them() {
        let cancel = AtomicBool::new(false);
        let mut report = |_| {};
        let wire = Wire::new(Path::new("nowhere"), &cancel, &Instant::now, &mut report);
        let is = |set_up: &str, asked: &str, name: Option<&str>| {
            wire.at(set_up);
            wire.signs
                .borrow()
                .origin
                .as_ref()
                .is_some_and(|origin| origin.is(asked, name))
        };
        for (set_up, asked) in [
            ("https://[::1]/notes.git", "https://::1/notes.git"),
            ("https://[::1]:443/notes.git", "https://::1/notes.git"),
            ("https://[::1]/notes.git", "https://[::1]/notes.git"),
            ("https://[2001:db8::7]:8443/n", "https://2001:db8::7:8443/n"),
            (
                "https://[2001:db8::7]:8443/n",
                "https://[2001:db8::7]:8443/n",
            ),
        ] {
            assert!(is(set_up, asked, None), "{set_up} {asked}");
        }
        assert!(is(
            "https://ann:pw@[::1]/n",
            "https://ann:pw@::1/n",
            Some("ann")
        ));
        for (set_up, asked) in [
            ("https://[::1]/n", "https://::2/n"),
            ("https://[::1]/n", "https://::1.evil.example/n"),
            ("https://[::1]:8443/n", "https://::1/n"),
            ("https://[::1]/n", "http://::1/n"),
        ] {
            assert!(!is(set_up, asked, None), "{set_up} {asked}");
        }
    }

    /// Which addresses of a remote are spoken to, and the host of one.
    #[test]
    fn only_https_ssh_and_folders_are_spoken_to() {
        for url in [
            "https://example.org/notes.git",
            "HTTPS://example.org/n",
            "file:///srv/notes.git",
            "/srv/notes.git",
            "../notes.git",
            "C:/notes.git",
            "notes.git",
            "ssh://git@example.org/notes.git",
            "git@example.org:notes.git",
            "example.org:notes.git",
        ] {
            assert!(spoken(url).is_ok(), "{url}");
        }
        for url in [
            "ssh://-oProxyCommand=x/notes.git",
            "-oProxyCommand=x:notes.git",
            "git+ssh://example.org/notes.git",
            "git://example.org/notes.git",
            "http://example.org/notes.git",
        ] {
            assert!(spoken(url).is_err(), "{url}");
        }
        // on a system without SSH, an SSH address is refused in words of its own; https
        // and folders are spoken to as everywhere
        for url in [
            "ssh://git@example.org/notes.git",
            "git@example.org:notes.git",
            "example.org:notes.git",
        ] {
            let Err(Problem::Other(said)) = spoken_with(url, false) else {
                panic!("{url}")
            };
            assert!(
                said.contains("SSH remotes are not available on this system")
                    && !by_ssh(url, false)
                    && by_ssh(url, true),
                "{url}: {said}"
            );
        }
        for url in [
            "https://example.org/notes.git",
            "file:///srv/notes.git",
            "/srv/notes.git",
            "C:/notes.git",
        ] {
            assert!(spoken_with(url, false).is_ok(), "{url}");
        }
        assert_ne!(unspoken(false), unspoken(true));
        assert_eq!(
            host("https://ann:secret@example.org:8443/notes.git"),
            "example.org"
        );
        assert_eq!(host("https://[::1]:8443/notes.git"), "::1");
        assert_eq!(unescaped("p%40ss%2Fw0rd%zz%4"), "p@ss/w0rd%zz%4");
    }
}
