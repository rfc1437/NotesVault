//! Git as the app drives it: repositories, remotes and a server of the test's own
//! (`notes_git::test_hooks`), in the folders of the test; no network, and no password store
//! but the one in memory (`notes_core::secrets::store` in a test).
use super::*;
use notes_core::command::Command as CoreCommand;
use notes_git::test_hooks as hooks;
use std::path::Path;

impl Run {
    fn vault(&self) -> PathBuf {
        self.root.join("Documents/Vault")
    }

    /// An app whose vault `Vault` of these files is a repository with one commit of them,
    /// read. `more`: what else is set up in the folders of the test (handed their root)
    /// before the app starts.
    fn repo(name: &str, files: &[(&str, &str)], more: impl FnOnce(&Path)) -> Run {
        let root = Run::folders(name, files);
        let vault = root.join("Documents/Vault");
        hooks::init(&vault);
        hooks::known(&vault);
        hooks::commit(&vault);
        more(&root);
        let run = Run::on(root);
        run.app.run(Command::SwitchVault {
            dir: "Vault".into(),
        });
        run.until("the repository is read", |run| {
            run.app.git().status == GitStatus::Repo
        });
        run
    }

    /// Wait until the listener heard what `done` waits for: all it heard up to then, of
    /// git's too (`Run::heard` leaves out what git tells of itself at its own time).
    fn gather(&self, what: &str, done: impl Fn(&[Effect]) -> bool) -> Vec<Effect> {
        let until = Instant::now() + PATIENCE;
        let mut all = vec![];
        while !done(&all) {
            match self
                .heard
                .recv_timeout(until.saturating_duration_since(Instant::now()))
            {
                Ok(e) => all.push(e),
                Err(e) => panic!("never heard {what}: {e}; heard {all:?}"),
            }
        }
        all
    }

    /// Wait until `done`, looked at whenever the listener hears something.
    pub(super) fn until(&self, what: &str, done: impl Fn(&Run) -> bool) {
        let until = Instant::now() + PATIENCE;
        while !done(self) {
            if let Err(e) = self
                .heard
                .recv_timeout(until.saturating_duration_since(Instant::now()))
            {
                panic!("never: {what} ({e})");
            }
        }
    }

    /// How the next thing git does ends, and what is said of it.
    fn outcome(&self) -> (GitOutcome, String) {
        let all = self.gather("how git ended", |all| {
            all.iter().any(|e| matches!(e, Effect::GitOutcome { .. }))
        });
        match all.into_iter().last() {
            Some(Effect::GitOutcome { outcome, text }) => (outcome, text),
            other => panic!("{other:?}"),
        }
    }

    /// The changed files the panel lists: (group, file, kind).
    fn changes(&self) -> Vec<(String, String, GitKind)> {
        self.app
            .git()
            .groups
            .into_iter()
            .flat_map(|g| {
                g.changes
                    .into_iter()
                    .map(move |c| (g.title.clone(), c.rel, c.kind))
            })
            .collect()
    }

    fn write(&self, rel: &str, text: &str) {
        self.set_text(rel, text);
        self.wait_for(&Effect::NoteSaved { rel: rel.into() });
    }
}

/// The R6 path through the app: nothing watches the vault, and nothing is asked of the
/// core after the save — the repository is read again by the thread's own timing, and the
/// app is told. The tree and the panel then show the change.
#[test]
fn the_changes_follow_a_save_without_anything_poking() {
    let run = Run::repo(
        "git-save",
        &[("Alpha.md", "# Alpha\n"), ("Sub/Beta.md", "beta\n")],
        |_| {},
    );
    let view = run.app.git();
    assert_eq!(
        (
            view.branch.as_deref(),
            view.remote,
            view.merging,
            view.can_push,
            view.groups.len()
        ),
        (Some("trunk"), None, false, false, 0)
    );
    assert_eq!(
        view.summary[0],
        GitLine {
            tone: GitTone::Title,
            text: "trunk".into()
        }
    );
    assert!(
        run.app
            .tree()
            .iter()
            .all(|row| row.change.is_none() && !row.changed)
    );

    run.open("Sub/Beta.md");
    run.set_text("Sub/Beta.md", "beta, changed\n");
    // the listener is told the repository was read again after the save: nothing else asks
    // the core for that. (A reading asked for before the save can be told after it: the
    // one waited for is the one that has the change, told as every other.)
    let saved = Effect::NoteSaved {
        rel: "Sub/Beta.md".into(),
    };
    let heard = run.gather("the save", |all| all.contains(&saved));
    let mut told = heard
        .iter()
        .skip_while(|e| **e != saved)
        .any(|e| *e == Effect::GitChanged);
    let modified = [(
        "Changes".to_string(),
        "Sub/Beta.md".to_string(),
        GitKind::Modified,
    )];
    loop {
        if !told {
            run.gather("the repository read again", |all| {
                all.contains(&Effect::GitChanged)
            });
        }
        if run.changes() == modified {
            break;
        }
        told = false;
    }
    assert_eq!(run.app.git().groups[0].changes[0].letter, "M");
    let tree = run.app.tree();
    let row = |rel: &str| tree.iter().find(|row| row.rel == rel).unwrap();
    assert_eq!(
        (
            row("Sub").changed,
            row("Sub/Beta.md").change,
            row("Alpha.md").change
        ),
        (true, Some(GitKind::Modified), None)
    );

    // a new note is a change of its own kind
    run.app.run(Command::NewNote {
        folder: String::new(),
    });
    run.until("the new note is told", |run| run.changes().len() == 2);
    assert_eq!(
        run.changes()[1],
        (
            "Added".to_string(),
            "Untitled.md".to_string(),
            GitKind::Added
        )
    );
    run.end();
}

/// A vault becomes a repository; the first commit asks who makes it, and is made once
/// that is said. A commit needs a message.
#[test]
fn a_vault_is_initialised_and_committed() {
    let run = Run::start("git-init", &[("Grüße.md", "eins 😀\n")]);
    run.until("the folder is looked at", |run| {
        run.app.git().status == GitStatus::NoRepo
    });
    assert_eq!(
        run.app.git().summary[0].text,
        "This vault is not a git repository."
    );
    run.heard();
    run.app.run(Command::GitCommit {
        message: "too early".into(),
    });
    assert!(
        matches!(&run.heard()[..], [Effect::Error { message, .. }] if message.contains("not a git repository"))
    );

    run.app.run(Command::GitInit);
    assert_eq!(
        run.outcome(),
        (
            GitOutcome::Initialised,
            "The vault is a git repository now.".into()
        )
    );
    run.until("the repository is read", |run| run.changes().len() == 1);
    assert_eq!(
        run.changes()[0],
        ("Added".to_string(), "Grüße.md".to_string(), GitKind::Added)
    );

    run.heard();
    run.app.run(Command::GitCommit {
        message: "  ".into(),
    });
    assert!(
        matches!(&run.heard()[..], [Effect::Error { message, .. }] if message.contains("needs a message"))
    );
    run.app.run(Command::GitCommit {
        message: "Erste Fassung ✓".into(),
    });
    assert_eq!(
        run.outcome(),
        (
            GitOutcome::NeedsIdentity {
                name: String::new(),
                email: String::new()
            },
            "Git does not know your name and e-mail address yet: a commit says who made it.".into()
        )
    );
    run.app.run(Command::GitIdentity {
        name: "Änne".into(),
        email: "aenne@example.invalid".into(),
    });
    let (GitOutcome::Committed { id, short }, said) = run.outcome() else {
        panic!("not committed")
    };
    assert!(id.len() == 40 && id.starts_with(&short) && said == format!("Committed {short}."));
    run.until("nothing is changed any more", |run| {
        run.app.git().status == GitStatus::Repo && run.changes().is_empty()
    });
    assert_eq!(hooks::tip(&run.vault()), id);
    run.end();
}

/// Push, fetch and pull against a remote that is a folder: each tells that it is being
/// done and how it ended. A pull that wrote files is followed by the vault read again,
/// and the note that is open holds what was pulled.
#[test]
fn a_remote_is_pushed_to_fetched_and_pulled_from() {
    let run = Run::repo("git-remote", &[("Alpha.md", "one\n")], |root| {
        hooks::remote_at(&root.join("Documents/Vault"), &root.join("remote.git"))
    });
    let remote = run.root.join("remote.git");
    let view = run.app.git();
    assert!(
        view.remote.is_some()
            && view.can_push
            && view.upstream.is_none()
            && view.remote_host.is_none(),
        "{view:?}"
    );
    assert_eq!(
        view.hints,
        ["This branch follows no branch of the remote yet: the first push sets that up."]
    );

    run.heard.try_iter().for_each(drop);
    run.app.run(Command::GitPush);
    // (that it is being done is told where it is seen being done: a push to a folder may
    // be over before the thread looks — `a_transfer_is_told_and_cancelled` holds one)
    let heard = run.gather("the push ended", |all| {
        all.iter().any(|e| matches!(e, Effect::GitOutcome { .. }))
    });
    assert_eq!(
        heard.last(),
        Some(&Effect::GitOutcome {
            outcome: GitOutcome::Pushed,
            text: "Pushed to origin/trunk, which this branch follows from now on.".into()
        })
    );
    run.until("the upstream is told", |run| {
        run.app.git().upstream
            == Some(GitUpstream {
                name: "origin/trunk".into(),
                ahead: 0,
                behind: 0,
            })
    });
    assert!(run.app.git_progress().is_none() && !run.app.git().can_push);

    run.app.run(Command::GitPush);
    assert_eq!(run.outcome().0, GitOutcome::NothingToPush);

    // somebody else pushes; a fetch tells how far behind the branch is
    hooks::pushed_by_another(&remote, "Alpha.md", "theirs 😀\n");
    run.app.run(Command::GitFetch);
    assert_eq!(run.outcome(), (GitOutcome::Fetched, "Fetched.".into()));
    run.until("the branch is behind", |run| {
        run.app
            .git()
            .upstream
            .is_some_and(|up| (up.ahead, up.behind) == (0, 1))
    });

    // the pull writes the file: the vault is read again, the open note follows
    run.open("Alpha.md");
    assert_eq!(run.text("Alpha.md"), "one\n");
    run.heard.try_iter().for_each(drop);
    run.app.run(Command::GitPull);
    let heard = run.gather("the pull ended and the vault was read again", |all| {
        all.iter().any(|e| matches!(e, Effect::GitOutcome { .. }))
            && all.contains(&Effect::Rescanned)
    });
    assert!(heard.iter().any(|e| matches!(e, Effect::GitOutcome { outcome: GitOutcome::FastForwarded, text } if text.starts_with("Updated to "))), "{heard:?}");
    assert_eq!(
        (run.text("Alpha.md"), run.file("Alpha.md")),
        ("theirs 😀\n".to_string(), "theirs 😀\n".to_string())
    );
    run.until("the branch has caught up", |run| {
        run.app.git().upstream.is_some_and(|up| up.behind == 0) && run.changes().is_empty()
    });
    run.end();
}

/// A transfer tells how far it is, nothing is begun beside it, and it is given up when
/// the user says so.
#[test]
fn a_transfer_is_told_and_cancelled() {
    let run = Run::repo("git-cancel", &[("Alpha.md", "one\n")], |root| {
        hooks::remote_at(&root.join("Documents/Vault"), &root.join("remote.git"))
    });
    // (the remote has something to fetch: git asks on, and is told to stop when it does)
    run.app.run(Command::GitPush);
    assert_eq!(run.outcome().0, GitOutcome::Pushed);
    hooks::pushed_by_another(&run.root.join("remote.git"), "Alpha.md", "theirs\n");
    let (reached, go) = hooks::held_at(&run.vault(), "fetch");
    run.heard.try_iter().for_each(drop);
    run.app.run(Command::GitFetch);
    reached.recv().unwrap();
    let at = run.app.git_progress().expect("a fetch is going on");
    assert!(
        at.doing == GitDoing::Fetch
            && at.remote
            && !at.cancelling
            && at.text.starts_with("Fetching"),
        "{at:?}"
    );
    assert!(run.heard.try_iter().any(|e| e == Effect::GitProgress));

    run.app.run(Command::GitPush);
    assert!(run.heard().iter().any(|e| matches!(e, Effect::Error { message, .. } if message.contains("Something else is being done"))));

    run.app.run(Command::GitCancel);
    let at = run.app.git_progress().unwrap();
    assert!(at.cancelling && at.text.starts_with("Cancelling"), "{at:?}");
    go.send(()).unwrap();
    assert_eq!(run.outcome(), (GitOutcome::Cancelled, "Cancelled.".into()));
    run.until("nothing is being done", |run| {
        run.app.git_progress().is_none()
    });
    run.end();
}

/// A remote that asks who is there: the app is told to ask, the sign-in is kept (in the
/// store of the test) and what failed is done again; signed out, it asks again.
#[test]
fn a_remote_asks_for_a_sign_in() {
    let server = std::cell::OnceCell::new();
    let run = Run::repo("git-sign-in", &[("Alpha.md", "one\n")], |root| {
        let vault = root.join("Documents/Vault");
        let at = hooks::server(
            Some(("ann", "s3cret-t0ken")),
            Some(&hooks::tip(&vault)),
            None,
        );
        hooks::remote_url(&vault, &at.url("notes.git"));
        let _ = server.set(at);
    });
    let server = server.into_inner().unwrap();
    let host = format!("127.0.0.1:{}", server.port);
    assert_eq!(run.app.git().remote_host.as_deref(), Some(host.as_str()));
    assert_eq!(run.app.git_signins(), []);

    run.app.run(Command::GitFetch);
    let (asked, said) = run.outcome();
    let GitOutcome::NeedsSignIn {
        doing: GitDoing::Fetch,
        host: at,
        rejected: false,
        hint,
    } = asked
    else {
        panic!("{asked:?}")
    };
    assert!(
        at == host
            && hint.contains("access token")
            && said == format!("Nothing was fetched. “{host}” asks you to sign in."),
        "{said}"
    );

    // a wrong one is kept, offered, and not taken
    let sign_in = |secret: &str| Command::GitSignIn {
        host: None,
        user: "ann".into(),
        secret: Password(notes_core::secrets::Secret::new(secret)),
    };
    assert!(!format!("{:?}", sign_in("s3cret-t0ken")).contains("s3cret"));
    run.app.run(sign_in("wr0ng"));
    run.gather("the sign-in was not taken", |all| {
        all.iter().any(|e| {
            matches!(
                e,
                Effect::GitOutcome {
                    outcome: GitOutcome::NeedsSignIn { rejected: true, .. },
                    ..
                }
            )
        })
    });

    run.app.run(sign_in("s3cret-t0ken"));
    run.gather("the fetch was done again", |all| {
        all.iter().any(|e| {
            matches!(
                e,
                Effect::GitOutcome {
                    outcome: GitOutcome::Fetched,
                    ..
                }
            )
        })
    });
    assert_eq!(
        run.app.git_signins(),
        [GitSignIn {
            host: host.clone(),
            refused: false,
            vault: None
        }]
    );
    assert!(
        server
            .asked()
            .1
            .contains(&Some(hooks::basic("ann", "s3cret-t0ken")))
    );

    run.app.run(Command::GitSignOut { host: None });
    assert_eq!(
        run.outcome(),
        (
            GitOutcome::SignedOut { host: host.clone() },
            format!("The sign-in for “{host}” is forgotten.")
        )
    );
    assert_eq!(run.app.git_signins(), []);
    run.app.run(Command::GitFetch);
    assert!(matches!(
        run.outcome().0,
        GitOutcome::NeedsSignIn {
            rejected: false,
            ..
        }
    ));

    // the vault signs in for itself alone, and forgets it
    run.app.run(Command::VaultSignIn {
        dir: "Vault".into(),
        user: "ann".into(),
        secret: Password(notes_core::secrets::Secret::new("s3cret-t0ken")),
    });
    run.gather("the fetch was done again", |all| {
        all.iter().any(|e| {
            matches!(
                e,
                Effect::GitOutcome {
                    outcome: GitOutcome::Fetched,
                    ..
                }
            )
        })
    });
    assert_eq!(
        run.app.git_signins(),
        [GitSignIn {
            host: host.clone(),
            refused: false,
            vault: Some("Vault".into())
        }]
    );
    run.app.run(Command::VaultSignOut {
        dir: "Vault".into(),
    });
    assert_eq!(run.outcome().0, GitOutcome::SignedOut { host });
    assert_eq!(run.app.git_signins(), []);
    run.end();
}

/// A repository whose branch and upstream both changed `Alpha.md`, the note open, and the
/// merge begun: (the app, what it tells of the conflicts).
fn conflicting(name: &str) -> (Run, GitConflicts) {
    let run = Run::repo(
        name,
        &[("Alpha.md", "one\n"), ("Beta.md", "beta\n")],
        |root| hooks::upstream_with(&root.join("Documents/Vault"), "Alpha.md", "theirs\n"),
    );
    run.open("Alpha.md");
    run.write("Alpha.md", "mine\n");
    run.app.run(Command::GitCommit {
        message: "mine".into(),
    });
    assert!(matches!(run.outcome().0, GitOutcome::Committed { .. }));
    run.until("the commit is read", |run| {
        run.changes().is_empty()
            && run
                .app
                .git()
                .upstream
                .is_some_and(|up| (up.ahead, up.behind) == (1, 1))
    });

    run.heard.try_iter().for_each(drop);
    run.app.run(Command::GitMerge);
    let heard = run.gather("the merge stopped", |all| {
        all.contains(&Effect::GitConflicts)
    });
    assert!(heard.iter().any(|e| matches!(e, Effect::GitOutcome { outcome: GitOutcome::Conflicts { files: 1 }, text } if text.starts_with("The merge stopped: 1 files conflict."))), "{heard:?}");
    // (the merge wrote the file with both sides in it: the vault was read again)
    assert!(heard.contains(&Effect::Rescanned), "{heard:?}");
    let told = run.app.git_conflicts().expect("a merge is going on");
    (run, told)
}

/// A merge that stops at a conflict is told with its files; the file is settled by
/// editing it and marked as resolved, and a commit concludes the merge.
#[test]
fn a_conflict_is_told_and_resolved() {
    let (run, told) = conflicting("git-conflict");
    assert_eq!(
        (
            told.branch.as_deref(),
            told.incoming.as_str(),
            &told.files[..],
            told.yours.len(),
            told.outside
        ),
        (
            Some("trunk"),
            "origin/trunk",
            &["Alpha.md".to_string()][..],
            0,
            0
        )
    );
    assert!(
        told.said
            .starts_with("The merge brought changes that conflict with yours in 1 files.")
            && told.said.contains("mark it as resolved")
            && !told.said.to_lowercase().contains("agent"),
        "{}",
        told.said
    );
    let view = run.app.git();
    assert!(
        view.merging
            && !view.can_pull
            && view
                .summary
                .iter()
                .any(|line| line.tone == GitTone::Warn && line.text == "A merge is in progress."),
        "{view:?}"
    );
    assert_eq!(
        run.changes(),
        [(
            "Conflicts".to_string(),
            "Alpha.md".to_string(),
            GitKind::Conflicted
        )]
    );
    assert_eq!(
        run.app
            .tree()
            .iter()
            .find(|row| row.rel == "Alpha.md")
            .unwrap()
            .change,
        Some(GitKind::Conflicted)
    );
    let text = run.text("Alpha.md");
    assert!(
        text.contains("<<<<<<<") && text.contains("mine") && text.contains("theirs"),
        "{text}"
    );

    // with the marks of both sides still in it, it is not settled
    run.heard.try_iter().for_each(drop);
    run.app.run(Command::GitResolve {
        rel: Some("Alpha.md".into()),
        anyway: false,
    });
    let heard = run.gather("the file was not marked", |all| {
        all.iter().any(|e| matches!(e, Effect::GitOutcome { .. }))
    });
    assert!(heard.iter().any(|e| matches!(e, Effect::GitProblem { title, .. } if title == "The file was not marked as resolved.")), "{heard:?}");
    assert_eq!(
        heard.last(),
        Some(&Effect::GitOutcome {
            outcome: GitOutcome::Failed {
                doing: GitDoing::Resolve
            },
            text: String::new()
        })
    );

    run.write("Alpha.md", "mine and theirs\n");
    run.app.run(Command::GitResolve {
        rel: None,
        anyway: false,
    });
    assert_eq!(
        run.outcome(),
        (
            GitOutcome::Resolved {
                rel: "Alpha.md".into()
            },
            "“Alpha.md” is marked as resolved.".into()
        )
    );
    run.until("no file is in conflict", |run| {
        run.app
            .git_conflicts()
            .is_some_and(|told| told.files.is_empty())
    });
    assert!(run.app.git().merging);

    // concluded by a commit, which has git's own message
    run.app.run(Command::GitCommit {
        message: String::new(),
    });
    assert!(matches!(run.outcome().0, GitOutcome::Committed { .. }));
    run.until("the merge is over", |run| {
        !run.app.git().merging && run.app.git_conflicts().is_none() && run.changes().is_empty()
    });
    assert_eq!(run.file("Alpha.md"), "mine and theirs\n");
    run.end();
}

/// A merge is given up: the one the user was asked about and no other, and the files are
/// as the last commit has them again, also in the note that is open.
#[test]
fn a_merge_is_aborted() {
    let (run, told) = conflicting("git-abort");
    run.heard.try_iter().for_each(drop);
    // the user was asked while the repository stood otherwise (another merge, say): their
    // yes gives up nothing
    assert_eq!(
        told.standing,
        GitStanding {
            branch: Some("trunk".into()),
            head: Some(hooks::tip(&run.vault())),
            merge: Some(told.merge.clone())
        }
    );
    run.app.run(Command::GitAbortMerge {
        expect: Some(GitStanding {
            merge: Some("0".repeat(40)),
            ..told.standing.clone()
        }),
    });
    let heard = run.gather("another merge is not given up", |all| {
        all.iter().any(|e| matches!(e, Effect::GitOutcome { .. }))
    });
    assert!(heard.iter().any(|e| matches!(e, Effect::GitProblem { title, detail } if title == "The merge could not be aborted." && detail.contains("not as it was when this was asked for"))), "{heard:?}");
    assert!(run.app.git().merging);

    run.app.run(Command::GitAbortMerge {
        expect: Some(GitStanding {
            head: Some("0".repeat(40)),
            ..told.standing.clone()
        }),
    });
    let heard = run.gather("a merge into another commit is not given up", |all| {
        all.iter().any(|e| matches!(e, Effect::GitOutcome { .. }))
    });
    assert!(heard.iter().any(|e| matches!(e, Effect::GitProblem { detail, .. } if detail.contains("not as it was when this was asked for"))) && run.app.git().merging, "{heard:?}");

    run.app.run(Command::GitAbortMerge {
        expect: Some(told.standing),
    });
    let heard = run.gather("the merge is given up and the vault read again", |all| {
        all.iter().any(|e| matches!(e, Effect::GitOutcome { .. }))
            && all.contains(&Effect::Rescanned)
    });
    assert!(
        heard.contains(&Effect::GitOutcome {
            outcome: GitOutcome::Aborted,
            text: "The merge was aborted.".into()
        }),
        "{heard:?}"
    );
    run.until("no merge is going on", |run| {
        !run.app.git().merging && run.app.git_conflicts().is_none()
    });
    assert_eq!(
        (run.text("Alpha.md"), run.file("Alpha.md")),
        ("mine\n".to_string(), "mine\n".to_string())
    );
    run.end();
}

/// A clone goes into Documents, whatever is named, and ends in the vault opened.
#[test]
fn a_clone_ends_in_the_opened_vault() {
    let root = Run::folders("git-clone", &[]);
    let source = root.join("source");
    fs::create_dir_all(&source).unwrap();
    hooks::init(&source);
    fs::write(source.join("Grüße 😀.md"), "geklont\n").unwrap();
    hooks::commit(&source);
    let url = hooks::local_address(&source);
    let run = Run::on(root);
    // (the folder every test has in its Documents is no vault before it is opened)
    assert_eq!(
        run.app.vaults(),
        [VaultRow {
            dir: "Vault".into(),
            name: "Vault".into(),
            open: false,
            known: false
        }]
    );

    // a name is a name: no path out of Documents
    run.heard();
    run.app.run(Command::GitClone {
        url: url.clone(),
        name: "../out".into(),
    });
    assert!(
        matches!(&run.heard()[..], [Effect::Error { message, .. }] if message.starts_with("Nothing was cloned.")),
        "a path is no name"
    );
    run.app.run(Command::GitClone {
        url: String::new(),
        name: "Copy".into(),
    });
    assert!(
        matches!(&run.heard()[..], [Effect::Error { message, .. }] if message.contains("Type the address"))
    );

    // while it is made, the folder of the clone is no folder to open as a vault
    fs::create_dir(run.root.join("Documents/Geklont ✓")).unwrap();
    assert!(
        run.app
            .vaults()
            .iter()
            .any(|row| row.dir == "Geklont ✓" && !row.known)
    );
    let (reached, go) = hooks::held_at(&run.root.join("Documents"), "clone");
    run.app.run(Command::GitClone {
        url,
        name: "Geklont ✓".into(),
    });
    reached.recv().unwrap();
    assert_eq!(
        run.app
            .vaults()
            .iter()
            .map(|row| row.dir.as_str())
            .collect::<Vec<_>>(),
        ["Vault"]
    );
    go.send(()).unwrap();
    let heard = run.gather("the clone ended", |all| {
        all.iter().any(|e| matches!(e, Effect::GitOutcome { .. }))
    });
    assert!(
        heard.contains(&Effect::Opened {
            first: Some("Grüße 😀.md".into())
        }),
        "{heard:?}"
    );
    assert_eq!(
        heard.last(),
        Some(&Effect::GitOutcome {
            outcome: GitOutcome::Cloned {
                dir: "Geklont ✓".into(),
                opened: true
            },
            text: "Cloned into “Geklont ✓”.".into()
        })
    );
    assert_eq!(
        run.app.vaults()[0],
        VaultRow {
            dir: "Geklont ✓".into(),
            name: "Geklont ✓".into(),
            open: true,
            known: true
        }
    );
    assert_eq!(
        fs::read_to_string(run.root.join("Documents/Geklont ✓/Grüße 😀.md")).unwrap(),
        "geklont\n"
    );
    assert!(!run.root.join("out").exists() && !run.root.join("Documents/out").exists());
    run.until("the clone is read", |run| {
        run.app.git().upstream
            == Some(GitUpstream {
                name: "origin/trunk".into(),
                ahead: 0,
                behind: 0,
            })
    });
    assert_eq!(run.text("Grüße 😀.md"), "geklont\n");
    run.end();
}

/// The history of a file and what a commit changed in it, with text that is not ASCII in
/// the name, the message and the lines; and the changes that are not committed, in a tab.
#[test]
fn the_history_and_the_changes_of_a_file() {
    const REL: &str = "Grüße 😀.md";
    let run = Run::repo("git-history", &[(REL, "eins\n")], |root| {
        let vault = root.join("Documents/Vault");
        fs::write(vault.join(REL), "eins\nzwei 😀 ü\n").unwrap();
        hooks::commit_as(&vault, "zweite Fassung ✓", 2000);
    });
    // asked for, it is read (at once, or a moment later): the app is told when it is there
    assert!(
        run.app
            .git_log(REL.into())
            .is_some_and(|log| log.rel == REL)
    );
    run.until("the history is read", |run| {
        run.app.git_log(REL.into()).is_some_and(|log| !log.reading)
    });
    let log = run.app.git_log(REL.into()).unwrap();
    assert_eq!(
        log.commits
            .iter()
            .map(|c| (c.summary.as_str(), c.author.as_str()))
            .collect::<Vec<_>>(),
        [("zweite Fassung ✓", "Test"), ("a commit", "Test")]
    );
    assert!(
        !log.more
            && log.problem.is_none()
            && log.uncommitted.is_none()
            && log.commits[0].id.starts_with(&log.commits[0].short)
            && !log.commits[0].date.is_empty()
    );
    assert!(
        run.app
            .git_log("Nowhere.md".into())
            .is_some_and(|log| log.rel == "Nowhere.md")
    );

    // what the newest commit changed, in a tab
    let newest = log.commits[0].id.clone();
    run.app.run(Command::ShowDiff {
        rel: REL.into(),
        rev: Some(newest.clone()),
        new_tab: true,
    });
    let tabs = run.app.tabs();
    let tab = &tabs.tabs[tabs.active as usize];
    assert_eq!(
        (tab.kind, tab.rel.as_deref(), tab.rev.as_ref()),
        (TabKind::Diff, Some(REL), Some(&newest))
    );
    let read = |rev: Option<String>| {
        run.until("the changes are read", |run| {
            run.app
                .git_diff(REL.into(), rev.clone())
                .is_some_and(|diff| {
                    !diff.reading
                        && diff.problem.is_none()
                        && (!diff.lines.is_empty() || diff.note.is_some())
                })
        });
        run.app.git_diff(REL.into(), rev.clone()).unwrap()
    };
    let diff = read(Some(newest.clone()));
    let line = |side, old, new, text: &str| GitDiffLine {
        side,
        old,
        new,
        text: text.into(),
    };
    assert_eq!(
        diff.lines,
        [
            line(GitSide::Context, Some(1), Some(1), "eins"),
            line(GitSide::Added, None, Some(2), "zwei 😀 ü")
        ]
    );
    assert_eq!(
        diff.unified,
        [
            GitDiffRow::Hunk { header: 0 },
            GitDiffRow::Line { line: 0 },
            GitDiffRow::Line { line: 1 }
        ]
    );
    assert_eq!(
        diff.split,
        [
            GitDiffPair::Hunk { header: 0 },
            GitDiffPair::Lines {
                was: Some(0),
                is: Some(0)
            },
            GitDiffPair::Lines {
                was: None,
                is: Some(1)
            }
        ]
    );
    assert!(
        diff.headers.len() == 1
            && diff.headers[0].starts_with("@@ -1 +1,2 @@")
            && diff.numbers == 2
            && diff.longest == 8
            && diff.note.is_none(),
        "{diff:?}"
    );
    assert_eq!(
        (diff.rev, diff.kind, diff.no_newline.as_str()),
        (
            Some(newest),
            Some(GitKind::Modified),
            "No newline at end of file"
        )
    );

    // while a diff tab is shown, the palette has what its buttons do
    let names: Vec<String> = run
        .app
        .palette("Git:".into())
        .into_iter()
        .map(|row| row.name)
        .collect();
    assert!(
        names.contains(&"Git: Toggle changes side by side".to_string())
            && names.contains(&"Git: Open the file of these changes".to_string()),
        "{names:?}"
    );
    // (and the history of the file whose changes are shown)
    assert!(
        names.contains(&"Git: Show file history".to_string()),
        "{names:?}"
    );
    assert!(!run.app.prefs().diff_split);
    for row in run
        .app
        .palette("Git: Toggle changes side by side".into())
        .into_iter()
        .take(1)
    {
        let PaletteAct::Run { command } = row.act else {
            panic!("{row:?}")
        };
        run.app.run(command);
    }
    assert!(run.app.prefs().diff_split);

    // what is typed and not committed: saved first, then compared with the last commit
    run.app.run(Command::GitChanges {
        rel: Some(REL.into()),
    });
    assert!(
        matches!(&run.heard()[..], [.., Effect::Error { message, .. }] if message.contains("has no changes since the last commit"))
    );
    run.app.run(Command::SetText {
        rel: REL.into(),
        text: "eins\ndrei ✓".into(),
    });
    run.app.run(Command::GitChanges {
        rel: Some(REL.into()),
    });
    assert_eq!(run.file(REL), "eins\ndrei ✓");
    let tabs = run.app.tabs();
    assert_eq!(
        (
            tabs.tabs[tabs.active as usize].kind,
            tabs.tabs[tabs.active as usize].rev.clone()
        ),
        (TabKind::Diff, None)
    );
    run.until("the change is among the changed files", |run| {
        run.changes().len() == 1
    });
    let diff = read(None);
    assert_eq!(
        diff.lines,
        [
            line(GitSide::Context, Some(1), Some(1), "eins"),
            line(GitSide::Removed, Some(2), None, "zwei 😀 ü"),
            line(GitSide::Added, None, Some(2), "drei ✓")
        ]
    );
    assert_eq!(diff.unified.last(), Some(&GitDiffRow::NoNewline));
    assert_eq!(
        &diff.split[2..],
        [
            GitDiffPair::Lines {
                was: Some(1),
                is: Some(2)
            },
            GitDiffPair::NoNewline {
                was: false,
                is: true
            }
        ]
    );
    assert_eq!(
        run.app.git_log(REL.into()).unwrap().uncommitted,
        Some(GitKind::Modified)
    );
    run.end();
}

/// An address that is not spoken to is refused with its message. On the host SSH is
/// there (the `ssh` program of the machine), so an SSH address is taken here; where it is
/// absent (iOS) it is refused with a message of its own, which the app's test in the
/// simulator reads (`apple/Tests`), and `notes-git` tests on the host.
#[test]
fn a_remote_that_is_not_spoken_to_is_refused() {
    let run = Run::repo("git-refused", &[("Alpha.md", "one\n")], |_| {});
    run.heard.try_iter().for_each(drop);
    run.app.run(Command::GitSetRemote {
        url: "git://example.invalid/notes.git".into(),
    });
    let heard = run.gather("the remote was refused", |all| {
        all.iter().any(|e| matches!(e, Effect::GitOutcome { .. }))
    });
    assert!(heard.iter().any(|e| matches!(e, Effect::GitProblem { title, detail } if title == "The remote could not be set." && detail.starts_with("Only https://"))), "{heard:?}");
    assert_eq!(
        heard.last(),
        Some(&Effect::GitOutcome {
            outcome: GitOutcome::Failed {
                doing: GitDoing::Remote
            },
            text: String::new()
        })
    );
    assert_eq!(run.app.git().remote, None);

    run.app.run(Command::GitSetRemote {
        url: "git@example.invalid:notes.git".into(),
    });
    assert_eq!(
        run.outcome(),
        (GitOutcome::RemoteSet, "The remote is set.".into())
    );
    run.until("the remote is told", |run| {
        run.app.git().remote.as_deref() == Some("git@example.invalid:notes.git")
    });
    run.end();
}

/// Every git command of the app is the core's command of that name, with its files and
/// folders as the core names them; and the palette lists those of the core's catalogue.
#[test]
fn every_git_command_is_the_cores() {
    let run = Run::repo("git-walk", &[("Alpha.md", "one\n")], |_| {});
    let documents = notes_core::vaults::real(&run.root.join("Documents")).unwrap();
    let secret = || notes_core::secrets::Secret::new("s3cret");
    let p = |rel: &str| PathBuf::from(rel);
    let walk: Vec<(Command, CoreCommand)> = vec![
        (Command::GitInit, CoreCommand::GitInit),
        (
            Command::GitCommit {
                message: "m".into(),
            },
            CoreCommand::GitCommit {
                message: "m".into(),
            },
        ),
        (
            Command::GitIdentity {
                name: "n".into(),
                email: "e".into(),
            },
            CoreCommand::GitIdentity {
                name: "n".into(),
                email: "e".into(),
            },
        ),
        (
            Command::GitSetRemote { url: "u".into() },
            CoreCommand::GitSetRemote { url: "u".into() },
        ),
        (
            Command::GitClone {
                url: "u".into(),
                name: "n".into(),
            },
            CoreCommand::GitClone {
                url: "u".into(),
                parent: documents.clone(),
                name: "n".into(),
            },
        ),
        (Command::GitFetch, CoreCommand::GitFetch),
        (Command::GitCheck, CoreCommand::GitCheck),
        (Command::GitPull, CoreCommand::GitPull),
        (Command::GitPush, CoreCommand::GitPush),
        (Command::GitCancel, CoreCommand::GitCancel),
        (Command::GitMerge, CoreCommand::GitMerge),
        (
            Command::GitResolve {
                rel: Some("Sub/A.md".into()),
                anyway: true,
            },
            CoreCommand::GitResolve {
                rel: Some(p("Sub/A.md")),
                anyway: true,
            },
        ),
        (
            Command::GitResolve {
                rel: None,
                anyway: false,
            },
            CoreCommand::GitResolve {
                rel: None,
                anyway: false,
            },
        ),
        (
            Command::GitAbortMerge { expect: None },
            CoreCommand::GitAbortMerge { expect: None },
        ),
        (
            Command::GitAbortMerge {
                expect: Some(GitStanding {
                    branch: Some("b".into()),
                    head: None,
                    merge: Some("abc".into()),
                }),
            },
            CoreCommand::GitAbortMerge {
                expect: Some(notes_core::git::Standing {
                    branch: Some("b".into()),
                    head: None,
                    merge: Some("abc".into()),
                }),
            },
        ),
        (
            Command::GitSignIn {
                host: Some("h".into()),
                user: "ann".into(),
                secret: Password(secret()),
            },
            CoreCommand::GitSignIn {
                host: Some("h".into()),
                user: "ann".into(),
                secret: secret(),
            },
        ),
        (
            Command::GitSignOut { host: None },
            CoreCommand::GitSignOut { host: None },
        ),
        (
            Command::VaultSignIn {
                dir: "../Other".into(),
                user: "ann".into(),
                secret: Password(secret()),
            },
            CoreCommand::VaultSignIn {
                vault: documents.join("Other"),
                user: "ann".into(),
                secret: secret(),
            },
        ),
        (
            Command::VaultSignOut {
                dir: "Vault".into(),
            },
            CoreCommand::VaultSignOut {
                vault: documents.join("Vault"),
            },
        ),
        (Command::GitLogMore, CoreCommand::GitLogMore),
        (
            Command::GitChanges {
                rel: Some("A.md".into()),
            },
            CoreCommand::GitChanges(Some(p("A.md"))),
        ),
        (
            Command::ShowDiff {
                rel: "A.md".into(),
                rev: Some("abc".into()),
                new_tab: true,
            },
            CoreCommand::Show {
                tab: notes_core::workspace::Tab::Diff {
                    rel: p("A.md"),
                    rev: Some("abc".into()),
                },
                new_tab: true,
            },
        ),
        (
            Command::SetPref {
                pref: Pref::DiffSplit { on: true },
            },
            CoreCommand::SetPref(notes_core::settings::Pref::DiffSplit(true)),
        ),
    ];
    let (ours, theirs): (Vec<Command>, Vec<CoreCommand>) = walk.into_iter().unzip();
    let made = run.app.call(move |host| {
        ours.into_iter()
            .map(|cmd| cmd.into_core(host))
            .collect::<Vec<_>>()
    });
    for (made, core) in made.into_iter().zip(theirs) {
        assert_eq!(made, Ok(core));
    }

    let rows = run.app.palette("Git:".into());
    let listed = |name: &str| {
        rows.iter()
            .find(|row| row.name == name)
            .and_then(|row| match &row.act {
                PaletteAct::Run { command } => Some(command.clone()),
                PaletteAct::Ask { .. }
                | PaletteAct::Edit { .. }
                | PaletteAct::Base { .. }
                | PaletteAct::Canvas { .. } => None,
            })
    };
    assert_eq!(listed("Git: Fetch"), Some(Command::GitFetch));
    assert_eq!(
        listed("Git: Check for remote changes"),
        Some(Command::GitCheck)
    );
    assert_eq!(
        listed("Git: Mark file resolved (keep conflict markers)"),
        Some(Command::GitResolve {
            rel: None,
            anyway: true
        })
    );
    assert_eq!(
        listed("Git: Sign out"),
        Some(Command::GitSignOut { host: None })
    );
    assert_eq!(
        listed("Git: Show changes of current file"),
        Some(Command::GitChanges { rel: None })
    );
    // (with what asks first, under the window's names: the panel twice, the remote, the
    // abort, the sign-in, the clone, and the history of the file shown)
    assert_eq!(
        rows.iter()
            .filter(|row| matches!(row.act, PaletteAct::Ask { .. }))
            .count(),
        7
    );
    assert_eq!(
        rows.len(),
        18,
        "{:?}",
        rows.iter().map(|row| &row.name).collect::<Vec<_>>()
    );
    run.end();
}

/// The Keychain is asked on iOS alone: on the host the check asks no store, and says so.
#[test]
fn the_keychain_is_not_asked_on_the_host() {
    assert_eq!(
        keychain_check("anything".into(), "s3cret".into()).as_deref(),
        Some("The Keychain is asked on iOS alone.")
    );
}
