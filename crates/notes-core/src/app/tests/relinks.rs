//! A rename or move rewrites the links of the notes that link to what moved at once, in the
//! vault, and writes them in the frames after (`Vault::save_relinks`, PERFPLAN step 4.3): a
//! few per frame, after what was typed, only over their files, and all of them before
//! anything reads or changes the files on disk otherwise.
use super::*;
use crate::test_hooks::{DENY_SAVE, FILE_WRITES, RELINKS_PER_TICK};

/// A vault `name` in `dir` with `Hub.md`, `Other.md` and `n` notes `R000.md`… that link to Hub,
/// open in a core with no watcher; Hub renamed to Center. The core, the vault's folder, and
/// the files written by the rename's own call.
fn renamed(dir: &Dir, name: &str, n: usize) -> (Core, PathBuf, usize) {
    let v = dir.0.join(name);
    fs::create_dir_all(&v).unwrap();
    fs::write(v.join("Hub.md"), "# Hub\n").unwrap();
    fs::write(v.join("Other.md"), "other\n").unwrap();
    for i in 0..n {
        fs::write(v.join(referrer(i)), "see [[Hub]]\n").unwrap();
    }
    let mut core = Core::default();
    core.open_vault(v.clone(), &mut ());
    *core.vault.watch_mut() = None;
    let before = FILE_WRITES.get();
    let fx = core.run(
        Command::Rename {
            rel: "Hub.md".into(),
            name: "Center".into(),
        },
        &mut (),
    );
    let writes = FILE_WRITES.get() - before;
    assert!(
        fx.contains(&Effect::Moved {
            from: "Hub.md".into(),
            to: "Center.md".into()
        }),
        "{fx:?}"
    );
    (core, v, writes)
}

fn referrer(i: usize) -> String {
    format!("R{i:03}.md")
}

/// The notes a call saved, in order.
fn saved(fx: &[Effect]) -> Vec<String> {
    fx.iter()
        .filter_map(|e| match e {
            Effect::NoteSaved(rel) => Some(crate::paths::rel_str(rel)),
            _ => None,
        })
        .collect()
}

/// How many referrers hold the new link on disk.
fn on_disk(v: &Path, n: usize) -> usize {
    (0..n)
        .filter(|i| read(v, &referrer(*i)) == "see [[Center]]\n")
        .count()
}

/// The frames after it, at `now`, until every link is written.
fn written(core: &mut Core, now: Instant) {
    for _ in 0..1000 {
        if core.vault.relinks_waiting() == 0 {
            return;
        }
        core.tick(now, &mut ());
    }
    panic!("the links are never written");
}

/// The rename returns with the file moved and every link right in the vault, but none of
/// them written; they are written over the frames after, four a frame here (the budget, as a
/// count in a test), after what was typed; the status says how many are left.
#[test]
fn a_rename_writes_its_links_in_the_frames_after_it() {
    let dir = Dir::new("relinks-frames");
    let (mut core, v, writes) = renamed(&dir, "V", 100);
    // the rename's own call: the move, no write per note that links to it
    assert!(writes < 10, "{writes} files written by the rename itself");
    assert!(v.join("Center.md").is_file() && !v.join("Hub.md").exists());
    for i in 0..100 {
        let rel = PathBuf::from(referrer(i));
        assert_eq!(core.vault.note(&rel).unwrap().text, "see [[Center]]\n");
        assert_eq!(read(&v, &referrer(i)), "see [[Hub]]\n");
    }
    assert_eq!(core.vault.relinks_waiting(), 100);
    assert!(!core.vault.saves_waiting(), "no typed edit waits");
    // typed into another note: saved at its own pace, before the links (the frames are at
    // the moment before it was typed: it is not due in them, however slow the machine)
    let at = Instant::now();
    core.run(
        Command::SetText {
            rel: "Other.md".into(),
            text: "typed\n".into(),
        },
        &mut (),
    );
    let fx = core.tick(at, &mut ());
    assert_eq!(saved(&fx), ["R000.md", "R001.md", "R002.md", "R003.md"]);
    assert!(fx.contains(&Effect::WakeAfter(Duration::ZERO)), "{fx:?}");
    assert_eq!(read(&v, "Other.md"), "other\n", "typed a moment ago");
    assert_eq!((core.vault.relinks_waiting(), on_disk(&v, 100)), (96, 4));
    let fx = core.tick(Instant::now() + AUTOSAVE * 2, &mut ());
    assert_eq!(
        saved(&fx),
        ["Other.md", "R004.md", "R005.md", "R006.md", "R007.md"]
    );
    // typed into a note whose link waits: it keeps what was typed and the link, and is the
    // user's edit from then on
    let at = Instant::now();
    core.run(
        Command::SetText {
            rel: "R050.md".into(),
            text: "see [[Center]]\ntyped\n".into(),
        },
        &mut (),
    );
    assert_eq!(core.vault.relinks_waiting(), 91);
    written(&mut core, at);
    assert_eq!(on_disk(&v, 100), 99);
    assert_eq!(read(&v, "R050.md"), "see [[Hub]]\n", "typed a moment ago");
    core.tick(Instant::now() + AUTOSAVE * 2, &mut ());
    assert_eq!(read(&v, "R050.md"), "see [[Center]]\ntyped\n");
    // nothing left to wake for
    let fx = core.tick(Instant::now(), &mut ());
    assert!(
        !fx.iter().any(|e| matches!(e, Effect::WakeAfter(_))),
        "{fx:?}"
    );
}

/// A frame writes one link at least, and no more than its budget allows.
#[test]
fn a_frame_writes_one_link_at_least_and_no_more_than_its_budget() {
    let dir = Dir::new("relinks-budget");
    let (mut core, v, _) = renamed(&dir, "V", 6);
    RELINKS_PER_TICK.set(Some(0));
    let fx = core.tick(Instant::now(), &mut ());
    RELINKS_PER_TICK.set(Some(2));
    let more = core.tick(Instant::now(), &mut ());
    RELINKS_PER_TICK.set(Some(4));
    assert_eq!((saved(&fx).len(), saved(&more).len()), (1, 2));
    assert_eq!(on_disk(&v, 6), 3);
}

/// Typing on while many links wait, all overdue: what is typed is saved at the autosave's
/// pace, not at every keystroke, also while one link failed to be written and one is in a
/// conflict; the links are written one a frame meanwhile. The failed one is tried again only
/// once its time has come, and then goes through. Time is the test's: every frame is "now",
/// just after the rename.
#[test]
fn typing_during_a_backlog_keeps_its_window() {
    let dir = Dir::new("relinks-typing");
    let (mut core, v, _) = renamed(&dir, "V", 30);
    RELINKS_PER_TICK.set(Some(1));
    // (overdue: the rename was two seconds ago, well past the autosave's time)
    let ago = Instant::now().checked_sub(Duration::from_secs(2)).unwrap();
    core.vault.dirty_mut().values_mut().for_each(|t| *t = ago);
    // R000 fails, R001 was changed by another program meanwhile
    DENY_SAVE.set(true);
    let failed = core.tick(Instant::now(), &mut ());
    DENY_SAVE.set(false);
    assert!(
        failed.iter().any(
            |e| matches!(e, Effect::Error { file: Some(f), .. } if *f == Path::new("R000.md"))
        ),
        "{failed:?}"
    );
    fs::write(v.join("R001.md"), "see [[Hub]] and more\n").unwrap();
    let now = Instant::now();
    let fx = core.tick(now, &mut ());
    assert!(fx.contains(&Effect::Conflict("R001.md".into())), "{fx:?}");
    assert_eq!(core.vault.conflicts(), [PathBuf::from("R001.md")]);
    assert_eq!(
        core.vault.relinks_waiting(),
        29,
        "the one in conflict is asked about"
    );
    for k in 0..20 {
        core.run(
            Command::SetText {
                rel: "Other.md".into(),
                text: format!("typed {k}\n"),
            },
            &mut (),
        );
        let fx = core.tick(now, &mut ());
        assert_eq!(saved(&fx), [referrer(k + 2)], "frame {k}");
        assert!(!core.vault.save_due(now));
    }
    assert_eq!(read(&v, "Other.md"), "other\n");
    assert_eq!(
        read(&v, "R000.md"),
        "see [[Hub]]\n",
        "not tried again before its time"
    );
    assert_eq!(read(&v, "R001.md"), "see [[Hub]] and more\n");
    // typing stops: saved once its time is up; the failed link once its own is
    let fx = core.tick(Instant::now() + AUTOSAVE * 2, &mut ());
    assert_eq!(saved(&fx)[0], "Other.md");
    assert_eq!(read(&v, "Other.md"), "typed 19\n");
    RELINKS_PER_TICK.set(Some(100));
    let fx = core.tick(Instant::now() + Duration::from_secs(10), &mut ());
    RELINKS_PER_TICK.set(Some(4));
    assert!(saved(&fx).contains(&"R000.md".to_string()), "{fx:?}");
    assert_eq!(read(&v, "R000.md"), "see [[Center]]\n");
    assert_eq!(on_disk(&v, 30), 29);
    assert_eq!(core.vault.relinks_waiting(), 0);
    // (the conflict waits for its answer, with the link in it)
    assert_eq!(
        core.vault.note(Path::new("R001.md")).unwrap().text,
        "see [[Center]]\n"
    );
}

/// A note whose link waits and that another program deleted or moved away meanwhile is not
/// made anew under its old name, whether the vault was read again before (`V`) or not (`W`);
/// a note the user typed into is saved as ever: made anew (`X`).
#[test]
fn a_link_whose_note_went_is_given_up() {
    let dir = Dir::new("relinks-gone");
    for (name, read_again) in [("V", false), ("W", true)] {
        let (mut core, v, _) = renamed(&dir, name, 4);
        fs::create_dir_all(v.join("Away")).unwrap();
        fs::remove_file(v.join("R000.md")).unwrap();
        fs::rename(v.join("R001.md"), v.join("Away/R001.md")).unwrap();
        if read_again {
            core.rescan(&mut ());
            assert_eq!(core.vault.relinks_waiting(), 4, "a rescan writes no link");
        }
        written(&mut core, Instant::now());
        for gone in ["R000.md", "R001.md"] {
            assert!(!v.join(gone).exists(), "{name}: {gone} made anew");
        }
        core.rescan(&mut ());
        assert!(core.vault.note(Path::new("R000.md")).is_none(), "{name}");
        assert_eq!(read(&v, "Away/R001.md"), "see [[Hub]]\n", "{name}");
        assert_eq!(read(&v, "R002.md"), "see [[Center]]\n", "{name}");
    }
    let (mut core, v, _) = renamed(&dir, "X", 1);
    core.run(
        Command::SetText {
            rel: "R000.md".into(),
            text: "see [[Center]]\ntyped\n".into(),
        },
        &mut (),
    );
    fs::remove_file(v.join("R000.md")).unwrap();
    core.tick(Instant::now() + AUTOSAVE * 2, &mut ());
    assert_eq!(read(&v, "R000.md"), "see [[Center]]\ntyped\n");
}

/// What only wants what was typed on disk leaves the links to the frames: another tab, a
/// tab closed, a task ticked, the frontend's periodic save, a canvas let go.
#[test]
fn what_only_saves_the_typed_leaves_the_links_waiting() {
    let dir = Dir::new("relinks-typed-only");
    let (mut core, v, _) = renamed(&dir, "V", 3);
    fs::write(v.join("Tasks.md"), "- [ ] one\n").unwrap();
    core.rescan(&mut ());
    let docs = &mut ();
    core.run(
        Command::Open {
            rel: "Other.md".into(),
            new_tab: true,
        },
        docs,
    );
    core.run(Command::NewTab, docs);
    core.run(Command::SelectTab(0), docs);
    core.run(Command::CloseTab(None), docs);
    core.run(
        Command::ToggleTask {
            rel: "Tasks.md".into(),
            line: 0,
        },
        docs,
    );
    assert_eq!(read(&v, "Tasks.md"), "- [x] one\n");
    core.save_in_background(docs);
    core.save_typed(docs);
    assert_eq!((core.vault.relinks_waiting(), on_disk(&v, 3)), (3, 0));
}

/// What a test does to the core and the vault's folder.
type Barrier = Box<dyn Fn(&mut Core, &Path)>;

/// Everything that reads or changes the files on disk itself finds every link written
/// first: another rename, the trash, a merge, what the user asks of git that reads the files
/// (a commit, giving up a merge — refused here, with no repository, after the links are
/// written), quitting, another vault, the same vault opened again.
#[test]
fn what_reads_the_disk_finds_every_link_written() {
    let docs = &mut ();
    let barriers: Vec<(&str, Barrier)> = vec![
        (
            "a second rename",
            Box::new(|core, _| {
                core.run(
                    Command::Rename {
                        rel: "Other.md".into(),
                        name: "Else".into(),
                    },
                    &mut (),
                );
            }),
        ),
        (
            "the trash",
            Box::new(|core, _| {
                core.run(Command::Trash("Other.md".into()), &mut ());
            }),
        ),
        (
            "a merge",
            Box::new(|core, _| {
                core.run(
                    Command::Open {
                        rel: "Other.md".into(),
                        new_tab: false,
                    },
                    &mut (),
                );
                core.run(Command::MergeInto("Center.md".into()), &mut ());
            }),
        ),
        (
            "a commit",
            Box::new(|core, _| {
                core.run(
                    Command::GitCommit {
                        message: "m".into(),
                    },
                    &mut (),
                );
            }),
        ),
        (
            "giving up a merge",
            Box::new(|core, _| {
                core.run(Command::GitAbortMerge { expect: None }, &mut ());
            }),
        ),
        (
            "quitting",
            Box::new(|core, _| {
                core.shutdown(&mut ());
            }),
        ),
        (
            "another vault",
            Box::new(|core, v| {
                let other = v.with_file_name("W");
                fs::create_dir_all(&other).unwrap();
                fs::write(other.join("W.md"), "w").unwrap();
                assert!(core.open_vault(other, &mut ()).0);
            }),
        ),
        (
            "the vault opened again",
            Box::new(|core, v| {
                assert!(core.open_vault(v.to_path_buf(), &mut ()).0);
            }),
        ),
    ];
    for (name, barrier) in barriers {
        let dir = Dir::new(&format!("relinks-barrier-{}", name.replace(' ', "-")));
        let (mut core, v, _) = renamed(&dir, "V", 6);
        assert_eq!(on_disk(&v, 6), 0, "{name}");
        barrier(&mut core, &v);
        assert_eq!(on_disk(&v, 6), 6, "{name}");
        core.tick(Instant::now(), docs);
    }
}

/// A link whose note another program changed meanwhile is a conflict like any edit: Reload
/// takes the other program's version and the link is not written after; Overwrite writes the
/// version here, with the link.
#[test]
fn a_conflict_on_a_link_is_answered_like_any() {
    let dir = Dir::new("relinks-conflict");
    let (mut core, v, _) = renamed(&dir, "V", 2);
    fs::write(v.join("R000.md"), "theirs [[Hub]]\n").unwrap();
    fs::write(v.join("R001.md"), "theirs too [[Hub]]\n").unwrap();
    let fx = core.tick(Instant::now(), &mut ());
    for rel in ["R000.md", "R001.md"] {
        assert!(fx.contains(&Effect::Conflict(rel.into())), "{fx:?}");
    }
    assert_eq!(core.vault.relinks_waiting(), 0);
    core.vault
        .answer_conflict(Path::new("R000.md"), true, &mut ());
    core.vault
        .answer_conflict(Path::new("R001.md"), false, &mut ());
    let fx = core.tick(Instant::now() + Duration::from_secs(10), &mut ());
    assert!(saved(&fx).is_empty(), "{fx:?}");
    assert_eq!(read(&v, "R000.md"), "theirs [[Hub]]\n");
    assert_eq!(
        core.vault.note(Path::new("R000.md")).unwrap().text,
        "theirs [[Hub]]\n"
    );
    assert_eq!(read(&v, "R001.md"), "see [[Center]]\n");
    assert!(core.vault.conflicts().is_empty() && core.vault.dirty().is_empty());
}

/// Only a link that failed to be written is left: the frame wakes when it is to be tried
/// again, not at once over and over.
#[test]
fn a_failed_link_alone_wakes_at_its_time() {
    let dir = Dir::new("relinks-wake");
    let (mut core, v, _) = renamed(&dir, "V", 1);
    DENY_SAVE.set(true);
    let now = Instant::now();
    let failed = core.tick(now, &mut ());
    DENY_SAVE.set(false);
    assert!(
        failed.iter().any(|e| matches!(e, Effect::Error { .. })),
        "{failed:?}"
    );
    let fx = core.tick(now, &mut ());
    assert!(saved(&fx).is_empty(), "{fx:?}");
    let wake = fx.iter().find_map(|e| match e {
        Effect::WakeAfter(d) => Some(*d),
        _ => None,
    });
    assert!(wake.is_some_and(|d| d >= Duration::from_secs(1)), "{fx:?}");
    assert_eq!(read(&v, "R000.md"), "see [[Hub]]\n");
    written(&mut core, Instant::now() + Duration::from_secs(10));
    assert_eq!(read(&v, "R000.md"), "see [[Center]]\n");
}
