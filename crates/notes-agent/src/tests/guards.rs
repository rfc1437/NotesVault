//! What keeps the agent from doing harm where things change under it: an edit that was
//! proposed for another text than the file holds by now, a save that does not go through, a
//! session that cannot be kept or deleted. No model is needed for most of it: the tool is
//! called as a turn calls it (`Agent::call`), and answered as the user answers.
use super::*;
#[cfg(unix)]
use notes_core::command::Command;
use notes_core::test_hooks::{AT_PUBLICATION, BEFORE_VAULT_WRITE, DENY_STAGE};
use std::path::Path;

fn disk(app: &App, file: &str) -> String {
    std::fs::read_to_string(app.root.join("V").join(file)).unwrap_or_default()
}

fn held(app: &App, file: &str) -> String {
    app.core.vault.note(Path::new(file)).map(|n| n.text.clone()).unwrap_or_default()
}

/// The model asks for the edit `args`: the user is asked.
fn propose(app: &mut App, args: Value) {
    let mut fx = vec![];
    with_agent(&mut app.core, |agent, core| agent.call("edit".into(), args.as_object().unwrap().clone(), core, &mut (), &mut fx));
    assert!(app.agent().session.asking.is_some(), "{:?}", results(app.agent()));
}

/// The user allows what is asked, this once: what the model is told of it.
fn allow(app: &mut App) -> Result<String, String> {
    let mut fx = vec![];
    with_agent(&mut app.core, |agent, core| agent.decide(core, Answer::Allow, &mut (), &mut fx));
    results(app.agent()).last().cloned().expect("the tool was answered")
}

const BETTER: &str = r#"{"path": "Fruit.md", "old": "Pears are fine too.", "new": "Pears are better."}"#;

/// An edit the user allowed is made of the text they were shown it for, and of no other:
/// what was typed or written by another program since stays, and the model is told to ask
/// anew. A file that was to be made is never written over one that came since.
#[test]
fn an_allowed_edit_is_not_made_of_another_text_than_it_was_shown_for() {
    let better: Value = serde_json::from_str(BETTER).unwrap();
    let fruit = Path::new("Fruit.md");

    // typed meanwhile, and not saved: the paragraph stays, here and nothing on disk changes
    let mut app = App::new("stale-typed");
    propose(&mut app, better.clone());
    let typed = format!("{FRUIT}\nA new paragraph.\n");
    app.core.vault.set_text(fruit, typed.clone());
    let told = allow(&mut app).unwrap_err();
    assert!(told.contains("changed since this edit was proposed"), "{told}");
    assert_eq!((held(&app, "Fruit.md"), disk(&app, "Fruit.md")), (typed.clone(), FRUIT.to_string()));
    // asked anew for the text there is now: that one is made, with the paragraph
    propose(&mut app, better.clone());
    assert_eq!(allow(&mut app), Ok("Edited “Fruit.md”.\n".to_string()));
    assert_eq!(disk(&app, "Fruit.md"), typed.replace("fine too", "better"));

    // saved by another program meanwhile, and not reported yet: its version is taken, whole
    let mut app = App::new("stale-saved");
    propose(&mut app, better.clone());
    let theirs = format!("{FRUIT}\nFrom Obsidian.\n");
    std::fs::write(app.root.join("V/Fruit.md"), &theirs).unwrap();
    assert!(allow(&mut app).unwrap_err().contains("changed since this edit was proposed"));
    assert_eq!((held(&app, "Fruit.md"), disk(&app, "Fruit.md")), (theirs.clone(), theirs));
    assert!(app.core.vault.dirty().is_empty() && app.core.vault.conflicts().is_empty());

    // a file to make, whose name was taken meanwhile: that file stays
    let mut app = App::new("stale-made");
    propose(&mut app, json!({"path": "New.md", "old": "", "new": "# Mine\n"}));
    std::fs::write(app.root.join("V/New.md"), "# Theirs\n").unwrap();
    let told = allow(&mut app).unwrap_err();
    assert!(told.contains("nothing was written"), "{told}");
    assert_eq!((disk(&app, "New.md"), held(&app, "New.md")), ("# Theirs\n".to_string(), "# Theirs\n".to_string()));

    // nothing changed: made as shown
    let mut app = App::new("stale-none");
    propose(&mut app, better);
    assert_eq!(allow(&mut app), Ok("Edited “Fruit.md”.\n".to_string()));
    assert_eq!(disk(&app, "Fruit.md"), FRUIT.replace("fine too", "better"));
}

/// The caller is told that a note is written only when that note is on disk: not when its
/// save failed or met another program's version (the edit waits here, as any does), and
/// not otherwise because another note's save failed.
#[test]
fn a_note_that_is_not_on_disk_is_not_said_to_be_written() {
    let fruit = Path::new("Fruit.md");
    let write = |app: &mut App, text: &str, was: &str| {
        let mut out = vec![];
        let done = notes_script::write_file(&mut app.core, fruit, text, Some(was), &mut (), &mut out);
        (done, out)
    };

    // the file cannot be written: told, the text waits, and is saved once it can be
    let mut app = App::new("unsaved-failed");
    DENY_STAGE.set(true);
    let (done, out) = write(&mut app, "new\n", FRUIT);
    DENY_STAGE.set(false);
    assert!(done.unwrap_err().contains("not saved"));
    assert!(out.iter().any(|e| matches!(e, Effect::Error { file: Some(f), .. } if f == fruit)), "the frontend hears of it too: {out:?}");
    assert!(held(&app, "Fruit.md") == "new\n" && disk(&app, "Fruit.md") == FRUIT && app.core.vault.dirty().contains_key(fruit));
    app.core.flush(&mut ());
    assert_eq!(disk(&app, "Fruit.md"), "new\n");

    // another program writes at that very moment: a conflict, both versions kept, and told
    let mut app = App::new("unsaved-conflict");
    let at = app.root.join("V/Fruit.md");
    AT_PUBLICATION.set(Some(Box::new(move || std::fs::write(&at, "theirs\n").unwrap())));
    let (done, out) = write(&mut app, "ours\n", FRUIT);
    assert!(done.unwrap_err().contains("not saved"));
    assert!(out.contains(&Effect::Conflict(fruit.into())), "{out:?}");
    assert!(held(&app, "Fruit.md") == "ours\n" && disk(&app, "Fruit.md") == "theirs\n" && app.core.vault.conflicts() == [fruit.to_path_buf()]);
    // and while the user has not answered, nothing makes the version here another one
    let (done, _) = write(&mut app, "again\n", "ours\n");
    assert!(done.unwrap_err().contains("waits for the user's answer"));
    assert_eq!(held(&app, "Fruit.md"), "ours\n");

    // another note's save fails: this one is written, and said to be
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mut app = App::new("unsaved-other");
        let plan = Path::new("Projects/Plan.md");
        let locked = app.root.join("V").join(plan);
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o444)).unwrap();
        app.core.vault.set_text(plan, "# Plan\n\ntyped\n".into());
        let (done, out) = write(&mut app, "new\n", FRUIT);
        assert_eq!(done, Ok(()));
        assert!(out.iter().any(|e| matches!(e, Effect::Error { file: Some(f), .. } if f == plan)), "{out:?}");
        assert!(disk(&app, "Fruit.md") == "new\n" && app.core.vault.dirty().contains_key(plan) && !app.core.vault.dirty().contains_key(fruit));
    }
}

/// A file that is no note is written for the agent only while it holds what the edit was
/// made of, as a note is.
#[test]
fn a_file_that_is_no_note_is_written_only_over_what_was_read() {
    let mut app = App::new("stale-file");
    let csv = Path::new("Projects/data.csv");
    propose(&mut app, json!({"path": "Projects/data.csv", "old": "1,2", "new": "3,4"}));
    std::fs::write(app.root.join("V").join(csv), "a,b\n1,2\n5,6\n").unwrap();
    assert!(allow(&mut app).unwrap_err().contains("changed since this edit was proposed"));
    assert_eq!(disk(&app, "Projects/data.csv"), "a,b\n1,2\n5,6\n");
    propose(&mut app, json!({"path": "Projects/data.csv", "old": "1,2", "new": "3,4"}));
    assert_eq!(allow(&mut app), Ok("Edited “Projects/data.csv”.\n".to_string()));
    assert_eq!(disk(&app, "Projects/data.csv"), "a,b\n3,4\n5,6\n");
}

/// What another program adds to a file after the edit was found to fit it, and before it is
/// written, stays: the file is written over the text the user allowed the edit for, not
/// over whatever it is read as at the last moment. The model is told that the edit is stale.
#[test]
fn a_file_changed_after_the_edit_was_checked_is_not_written_over() {
    let mut app = App::new("stale-late");
    propose(&mut app, json!({"path": "Projects/data.csv", "old": "1,2", "new": "3,4"}));
    // (a sync tool adds a row, right before the vault writes)
    BEFORE_VAULT_WRITE.set(Some(|at| {
        let mut text = std::fs::read_to_string(at).unwrap();
        text.push_str("5,6\n");
        std::fs::write(at, text).unwrap();
    }));
    let told = allow(&mut app);
    BEFORE_VAULT_WRITE.set(None);
    let told = told.unwrap_err();
    assert!(told.contains("changed since this edit was proposed"), "{told}");
    assert_eq!(disk(&app, "Projects/data.csv"), "a,b\n1,2\n5,6\n", "the row is there, and the edit is not");
    // proposed anew, for the file as it is now: made, with the row
    propose(&mut app, json!({"path": "Projects/data.csv", "old": "1,2", "new": "3,4"}));
    assert_eq!(allow(&mut app), Ok("Edited “Projects/data.csv”.\n".to_string()));
    assert_eq!(disk(&app, "Projects/data.csv"), "a,b\n3,4\n5,6\n");
}

/// A file that was moved away after the edit was found to fit it is not made anew where it
/// was: it stays whole under its new name, and the model is told.
#[test]
fn a_file_moved_away_after_the_edit_was_checked_is_not_made_anew() {
    let mut app = App::new("stale-moved");
    propose(&mut app, json!({"path": "Projects/data.csv", "old": "1,2", "new": "3,4"}));
    BEFORE_VAULT_WRITE.set(Some(|at| std::fs::rename(at, at.with_file_name("moved.csv")).unwrap()));
    let told = allow(&mut app);
    BEFORE_VAULT_WRITE.set(None);
    let told = told.unwrap_err();
    assert!(told.contains("moved away or deleted") && told.contains("not written"), "{told}");
    assert_eq!((disk(&app, "Projects/moved.csv").as_str(), app.root.join("V/Projects/data.csv").exists()), ("a,b\n1,2\n", false));
    assert!(app.core.vault.files.iter().any(|f| f == Path::new("Projects/moved.csv")), "the vault was read again");
}

/// A note that was moved away after the edit was found to fit it is not made anew where it
/// was, as a file that is no note is not: the note stays whole under its new name, the
/// model is told, and no later save brings the old name back — also where the edit waited
/// for a save that had failed. What the user typed into the note is theirs, and kept as ever.
#[test]
fn a_note_moved_away_after_the_edit_was_checked_is_not_made_anew() {
    let better: Value = serde_json::from_str(BETTER).unwrap();
    let (fruit, moved) = (Path::new("Fruit.md"), Path::new("Moved.md"));
    let gone = |app: &App| !app.root.join("V/Fruit.md").exists() && app.core.vault.note(fruit).is_none() && app.core.vault.dirty().is_empty();

    // moved between the check and the write
    let mut app = App::new("note-moved");
    propose(&mut app, better.clone());
    BEFORE_VAULT_WRITE.set(Some(|at| std::fs::rename(at, at.with_file_name("Moved.md")).unwrap()));
    let told = allow(&mut app);
    BEFORE_VAULT_WRITE.set(None);
    let told = told.unwrap_err();
    assert!(told.contains("moved away or deleted") && told.contains("nothing was written"), "{told}");
    assert_eq!(disk(&app, "Moved.md"), FRUIT, "the note as it was moved");
    assert!(gone(&app) && app.core.vault.note(moved).is_some(), "the vault was read again");
    // and no later save makes it anew
    app.core.flush(&mut ());
    app.frame(Instant::now() + Duration::from_secs(60));
    assert!(gone(&app) && disk(&app, "Moved.md") == FRUIT);

    // the save failed, the edit waits; the note is moved before the next try
    let mut app = App::new("note-moved-later");
    propose(&mut app, better.clone());
    DENY_STAGE.set(true);
    let told = allow(&mut app);
    DENY_STAGE.set(false);
    assert!(told.unwrap_err().contains("not saved") && app.core.vault.dirty().contains_key(fruit));
    std::fs::rename(app.root.join("V/Fruit.md"), app.root.join("V/Moved.md")).unwrap();
    let fx = app.core.flush(&mut ());
    assert!(fx.iter().any(|e| matches!(e, Effect::Error { msg, file: None } if msg.contains("moved away or deleted"))), "the user is told: {fx:?}");
    assert!(gone(&app) && disk(&app, "Moved.md") == FRUIT && held(&app, "Moved.md") == FRUIT);
    app.core.flush(&mut ());
    assert!(gone(&app));

    // the user typed into it meanwhile: their text is not given up, and saved as ever
    let mut app = App::new("note-moved-typed");
    propose(&mut app, better);
    DENY_STAGE.set(true);
    let _ = allow(&mut app);
    DENY_STAGE.set(false);
    let typed = format!("{}\nTyped.\n", FRUIT.replace("fine too", "better"));
    app.core.vault.set_text(fruit, typed.clone());
    std::fs::rename(app.root.join("V/Fruit.md"), app.root.join("V/Moved.md")).unwrap();
    app.core.flush(&mut ());
    assert_eq!((disk(&app, "Fruit.md"), disk(&app, "Moved.md")), (typed, FRUIT.to_string()));
}

/// The folder the sessions of the test's vault are kept in.
#[cfg(unix)]
fn sessions_dir(app: &App) -> PathBuf {
    std::fs::read_dir(app.root.join("data/agent-sessions")).unwrap().flatten().next().expect("a session was kept").path()
}

#[cfg(unix)]
fn writable(dir: &Path, on: bool) {
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::set_permissions(dir, std::fs::Permissions::from_mode(if on { 0o755 } else { 0o555 })).unwrap();
}

/// A session that is deleted ends as one that is left for a new one: what was allowed for it
/// is not allowed in the one that takes its place, and nothing keeps it again. One that
/// cannot be deleted stays as it is, which the user is told; and deleting another session
/// changes nothing of the one there is.
#[cfg(unix)]
#[test]
fn a_deleted_session_takes_what_was_allowed_for_it_along() {
    let stub = Stub::start((1..=3).map(|n| answer(Kind::OpenAi, &format!("Answer {n}."))).collect());
    let mut app = App::new("delete");
    app.talk_to(&stub, Kind::OpenAi, Effort::Default);
    app.ask("First");
    let first = app.agent().session.id.clone();
    app.agent_mut().new_session().unwrap();
    app.ask("Second");
    let second = app.agent().session.id.clone();
    app.agent_mut().allowed.allow_session(Change::Edit);
    with_agent(&mut app.core, |agent, core| agent.set_always(core, Change::PythonNotes, true)).unwrap().unwrap();
    notes_core::agent::Host::set_model(app.agent_mut(), "other-model".into());

    // another session is deleted: the one there is keeps what it was allowed
    let fx = app.core.run(Command::AgentDelete(first.clone()), &mut ());
    assert!(!fx.iter().any(|e| matches!(e, Effect::Error { .. })), "{fx:?}");
    assert!(app.agent().session.id == second && app.agent().allowed.has(Change::Edit) && app.agent().model() == "other-model");
    assert_eq!(app.agent().sessions(&app.core).iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), [second.as_str()]);

    // its file cannot be taken away: told through the command, and all of it stays
    let dir = sessions_dir(&app);
    writable(&dir, false);
    let fx = app.core.run(Command::AgentDelete(second.clone()), &mut ());
    writable(&dir, true);
    assert!(fx.iter().any(|e| matches!(e, Effect::Error { msg, .. } if msg.contains("could not be deleted"))), "{fx:?}");
    assert!(app.agent().session.id == second && app.agent().session.items.len() == 2 && app.agent().allowed.has(Change::Edit));
    assert_eq!(app.agent().sessions(&app.core).len(), 1);

    // deleted: a new one, with nothing of it but what is always allowed in the vault
    let fx = app.core.run(Command::AgentDelete(second), &mut ());
    assert!(!fx.iter().any(|e| matches!(e, Effect::Error { .. })), "{fx:?}");
    let agent = app.agent();
    assert!(agent.session.id.is_empty() && agent.session.items.is_empty() && agent.model() == "stub-model");
    assert!(!agent.allowed.has(Change::Edit) && agent.allowed.has(Change::PythonNotes));
    app.frame(Instant::now());
    assert!(app.agent().sessions(&app.core).is_empty(), "nothing keeps it again");
}

/// A session that cannot be kept is not given up: it counts as unkept until it is in its
/// file, the user is told once and not with every frame, a new session or another one does
/// not take its place meanwhile, and where its vault is left it stays that vault's and is
/// kept as soon as it can be.
#[cfg(unix)]
#[test]
fn a_session_that_cannot_be_kept_is_kept_once_it_can_be() {
    let stub = Stub::start((1..=3).map(|n| answer(Kind::OpenAi, &format!("Answer {n}."))).collect());
    let mut app = App::new("unkept");
    app.talk_to(&stub, Kind::OpenAi, Effort::Default);
    app.ask("First");
    let first = app.agent().session.id.clone();
    app.agent_mut().new_session().unwrap();
    app.ask("Second");
    let second = app.agent().session.id.clone();
    let vault = app.root.join("V");
    let dir = sessions_dir(&app);

    // the folder cannot be written: the next turn is not kept, which is told once
    writable(&dir, false);
    assert!(app.send("Third"));
    let (now, mut told) = (Instant::now(), 0);
    while app.agent().running() {
        told += app.frame(now).iter().filter(|e| matches!(e, Effect::Error { .. })).count();
        std::thread::sleep(Duration::from_millis(1));
    }
    told += (0..20).flat_map(|_| app.frame(now)).filter(|e| matches!(e, Effect::Error { .. })).count();
    assert_eq!(told, 1, "told once, not with every frame");
    assert_eq!(store::load(&vault, &second).unwrap().items.len(), 2, "the file holds the turn before");

    // nothing takes its place meanwhile: a new session, another one, itself again
    let fx = app.core.run(Command::AgentNew, &mut ());
    assert!(fx.iter().any(|e| matches!(e, Effect::Error { msg, .. } if msg.contains("stays open"))), "{fx:?}");
    let fx = app.core.run(Command::AgentResume(first.clone()), &mut ());
    assert!(fx.iter().any(|e| matches!(e, Effect::Error { msg, .. } if msg.contains("stays open"))), "{fx:?}");
    assert!(app.core.run(Command::AgentResume(second.clone()), &mut ()).is_empty(), "the one there is, as it is");
    assert_eq!((app.agent().session.id.as_str(), app.agent().session.items.len()), (second.as_str(), 4));

    // its vault is left: it stays that vault's, and is kept there once that can be done
    let other = app.root.join("W");
    std::fs::create_dir_all(&other).unwrap();
    app.core.open_vault(other.clone(), &mut ());
    app.frame(now);
    assert!(app.agent().session.items.is_empty());
    writable(&dir, true);
    app.frame(now + RETRY * 2);
    let kept = store::load(&vault, &second).expect("kept under its own vault");
    assert_eq!(kept.items.iter().filter(|i| **i == Item::User("Third".into())).count(), 1);
    assert_eq!(kept.items.len(), 4);
    assert!(store::list(&other).is_empty() && app.agent().session.items.is_empty());

    // and it is the one its vault opens with again, once
    app.core.open_vault(vault.clone(), &mut ());
    app.frame(now + RETRY * 2);
    assert_eq!((app.agent().session.id.as_str(), app.agent().session.items.len()), (second.as_str(), 4));
    assert_eq!(store::list(&vault).iter().filter(|s| s.id == second).count(), 1);
}

/// A session that could not be kept when its vault was left is the one that vault opens with
/// when it is opened again before that could be made up for: nothing older is taken for it.
#[cfg(unix)]
#[test]
fn a_vault_opened_again_has_the_session_it_was_left_with() {
    let stub = Stub::start((1..=2).map(|n| answer(Kind::OpenAi, &format!("Answer {n}."))).collect());
    let mut app = App::new("unkept-back");
    app.talk_to(&stub, Kind::OpenAi, Effort::Default);
    app.ask("First");
    let (id, vault, dir) = (app.agent().session.id.clone(), app.root.join("V"), sessions_dir(&app));
    writable(&dir, false);
    app.ask("Second");
    let other = app.root.join("W");
    std::fs::create_dir_all(&other).unwrap();
    app.core.open_vault(other, &mut ());
    app.frame(Instant::now());
    app.core.open_vault(vault.clone(), &mut ());
    app.frame(Instant::now());
    assert_eq!((app.agent().session.id.as_str(), app.agent().session.items.len()), (id.as_str(), 4));
    writable(&dir, true);
    app.frame(Instant::now() + RETRY * 2);
    assert_eq!(store::load(&vault, &id).unwrap().items.len(), 4);
}

/// A file read from disk is read as far as it is asked for, and no further: a long log
/// costs its first line, a line longer than a tool may give is given cut and not held, and
/// the lines keep their numbers.
#[test]
fn a_file_is_read_no_further_than_it_is_asked_for() {
    use std::io::{BufRead, Read};
    /// What is taken of a text, counted; and how far into it was looked at all (what a
    /// reader had to get from the disk for it).
    struct Counted<'a>(&'a [u8], usize, usize);
    impl Read for Counted<'_> {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            let n = self.0.read(buf)?;
            self.1 += n;
            Ok(n)
        }
    }
    impl BufRead for Counted<'_> {
        fn fill_buf(&mut self) -> std::io::Result<&[u8]> {
            // (in pieces, as a file comes)
            let piece = self.0.len().min(PIECE);
            self.2 = self.2.max(self.1 + piece);
            Ok(&self.0[..piece])
        }
        fn consume(&mut self, n: usize) {
            self.0 = &self.0[n..];
            self.1 += n;
        }
    }
    const PIECE: usize = 4096;
    let read = |text: &[u8], first: usize, count: usize| {
        let mut from = Counted(text, 0, 0);
        let given = tools::numbered("log", &mut from, first, count, None).unwrap();
        (given, from.1)
    };

    // a log of some megabytes: its first line, and a part from its middle
    let log: String = (1..=200_000).map(|n| format!("line {n} of the log\n")).collect();
    assert!(log.len() > 4_000_000);
    let (given, taken) = read(log.as_bytes(), 1, 1);
    assert_eq!(given.unwrap(), "    1\tline 1 of the log\n[Lines 1 to 1, and there are more: read on with offset 2.]\n");
    assert_eq!(taken, "line 1 of the log\n".len());
    let (given, taken) = read(log.as_bytes(), 1000, 2);
    assert_eq!(given.unwrap(), " 1000\tline 1000 of the log\n 1001\tline 1001 of the log\n[Lines 1000 to 1001, and there are more: read on with offset 1002.]\n");
    assert!(taken < 30_000, "{taken}");
    // its end, and past it
    let (given, _) = read(log.as_bytes(), 200_000, 5);
    assert_eq!(given.unwrap(), "200000\tline 200000 of the log\n");
    assert_eq!(read(log.as_bytes(), 200_001, 5).0.unwrap_err(), "“log” has 200000 lines: there is no line 200001.");
    assert_eq!(read(b"", 3, 5).0.unwrap(), "“log” is empty.\n");
    assert_eq!(read(b"a\r\nb", 1, 5).0.unwrap(), "    1\ta\n    2\tb\n");

    // more lines than a tool may give at once: whole lines, and where to read on
    let (given, taken) = read(log.as_bytes(), 1, usize::MAX);
    let given = given.unwrap();
    let last = given.lines().rev().nth(1).unwrap().trim_start().split('\t').next().unwrap().parse::<usize>().unwrap();
    assert!(given.len() <= tools::max_bytes() && given.ends_with(&format!("[Lines 1 to {last}, and there are more: read on with offset {}.]\n", last + 1)), "{}", &given[given.len() - 200..]);
    assert!(taken < tools::max_bytes() + 4096, "{taken}");
    assert_eq!(tools::bounded(given.clone()), given, "nothing is cut from it afterwards");

    // one line longer than a tool may give: its start, at a character, said to be that
    let long = "ä".repeat(3_000_000) + "\nnext\n";
    let looked = |text: &[u8], first: usize| {
        let mut from = Counted(text, 0, 0);
        let given = tools::numbered("log", &mut from, first, 10, None).unwrap().unwrap();
        (given, from.2)
    };
    let (given, seen) = looked(long.as_bytes(), 1);
    assert!(given.len() <= tools::max_bytes() && given.starts_with("    1\tää"), "{}", given.len());
    // (it is not said that lines follow: that was not looked for)
    assert!(given.ends_with("ä\n[Line 1 is longer than a tool may give: this is its start. Whether lines follow it was not looked for: read on with offset 2.]\n"), "{}", &given[given.len() - 200..]);
    // the line is read as far as it is given, and no further than a reader looks ahead
    assert!(seen <= tools::max_bytes() + PIECE, "{seen} of {}", long.len());
    // the same for a file that is one line and nothing else, as a JSON file is
    let (alone, seen) = looked(&long.as_bytes()[..3_000_000], 1);
    assert!(alone.ends_with("read on with offset 2.]\n") && seen <= tools::max_bytes() + PIECE, "{seen}");
    assert_eq!(read(&long.as_bytes()[..3_000_000], 2, 10).0.unwrap_err(), "“log” has 1 lines: there is no line 2.");
    assert_eq!(read(long.as_bytes(), 2, 10).0.unwrap(), "    2\tnext\n");
    // where the lines are counted already, that says what follows
    let known = |text: &[u8], total: usize| tools::numbered("log", &mut &text[..], 1, 10, Some(total)).unwrap().unwrap();
    assert!(known(long.as_bytes(), 2).ends_with("ä\n[Line 1 is longer than a tool may give: this is its start.]\n[Lines 1 to 1 of 2: read on with offset 2.]\n"));
    assert!(known(&long.as_bytes()[..3_000_000], 1).ends_with("ä\n[Line 1 is longer than a tool may give: this is its start.]\n"));
    // a line that is as long as a tool may give, to the byte, is whole
    let fits = "x".repeat(tools::max_bytes() - tools::READ_NOTES - 8);
    assert_eq!(read(format!("{fits}\r\nnext\n").as_bytes(), 1, 1).0.unwrap(), format!("    1\t{fits}\n[Lines 1 to 1, and there are more: read on with offset 2.]\n"));
    // and after other lines it begins the next part
    let after = format!("first\n{long}");
    assert_eq!(read(after.as_bytes(), 1, 10).0.unwrap(), "    1\tfirst\n[Lines 1 to 1, and there are more: read on with offset 2.]\n");
    // no limit in the settings: all of it
    use notes_core::content::{Limits, set_limits};
    set_limits(Limits { agent_kb: 0, ..Limits::DEFAULT });
    let whole = read(long.as_bytes(), 1, 10).0.unwrap();
    set_limits(Limits::DEFAULT);
    assert_eq!(whole.len(), "    1\t".len() + long.len() + "    2\t".len());
    // what is no text is none
    assert!(tools::numbered("bin", &mut &b"\xff\xfe\x00\n"[..], 1, 5, None).is_err());

    // the tool itself: a file on disk by parts, an edit of it seen, and what is typed into a note
    let app = App::new("read-disk");
    let run = |name: &str, args: Value| tools::run(&app.core, &(), name, args.as_object().unwrap());
    assert_eq!(run("read", json!({"path": "Projects/data.csv"})).unwrap(), "    1\ta,b\n    2\t1,2\n");
    assert_eq!(run("read", json!({"path": "Projects/data.csv", "limit": 1})).unwrap(), "    1\ta,b\n[Lines 1 to 1, and there are more: read on with offset 2.]\n");
    assert!(run("read", json!({"path": "Projects/data.csv", "offset": 9})).unwrap_err().contains("has 2 lines: there is no line 9"));
    std::fs::write(app.root.join("V/Projects/blob.txt"), b"\xff\xfe\x00").unwrap();
    let mut app = app;
    app.core.rescan(&mut ());
    app.core.vault.set_text(Path::new("Fruit.md"), "typed\n".into());
    let run = |name: &str, args: Value| tools::run(&app.core, &(), name, args.as_object().unwrap());
    assert!(run("read", json!({"path": "Projects/blob.txt"})).unwrap_err().contains("no text file"));
    assert_eq!(run("read", json!({"path": "Fruit.md"})).unwrap(), "    1\ttyped\n");
}

/// A session that cannot be kept is not left for another, and nothing of it is ended for
/// the try: its turn runs on, and the message that waits for the turn's end is sent when it
/// ends. Once it can be kept, it is left as asked.
#[cfg(unix)]
#[test]
fn a_switch_that_fails_ends_nothing_of_the_session() {
    let held = Reply::Stream(vec![Part::Send(openai::open() + &openai::text("Three.")), Part::Hold, Part::Send(openai::close("stop", 10, 2))]);
    let stub = Stub::start(vec![answer(Kind::OpenAi, "One."), answer(Kind::OpenAi, "Two."), held, answer(Kind::OpenAi, "Four.")]);
    let mut app = App::new("switch");
    app.talk_to(&stub, Kind::OpenAi, Effort::Default);
    app.ask("First");
    let first = app.agent().session.id.clone();
    app.agent_mut().new_session().unwrap();
    app.ask("Second");
    let (second, vault, dir) = (app.agent().session.id.clone(), app.root.join("V"), sessions_dir(&app));
    assert!(app.send("Third"));
    app.until(Instant::now(), |a| a.session.items.len() == 4);
    assert!(app.send("Fourth"), "taken while the turn runs");

    writable(&dir, false);
    for leave in [Command::AgentNew, Command::AgentResume(first.clone())] {
        let fx = app.core.run(leave.clone(), &mut ());
        assert!(fx.iter().any(|e| matches!(e, Effect::Error { msg, .. } if msg.contains("stays open"))), "{leave:?}: {fx:?}");
        let agent = app.agent();
        assert!(agent.running() && agent.session.id == second, "{leave:?}: the turn runs on");
        assert_eq!(agent.session.queued, ["Fourth".to_string()], "{leave:?}: and the message still waits");
    }
    // the turn ends: what waited is sent, once
    stub.release();
    app.until(Instant::now(), |a| !a.running() && a.session.queued.is_empty() && a.session.items.len() == 6);
    let said: Vec<String> = app.agent().session.items.iter().map(|i| match i { Item::User(t) | Item::Text(t) => t.clone(), other => format!("{other:?}") }).collect();
    assert_eq!(said, ["Second", "Two.", "Third", "Three.", "Fourth", "Four."]);
    assert_eq!(stub.asked().len(), 4);

    // it can be kept again: left as asked, with all that was said in it kept
    writable(&dir, true);
    let fx = app.core.run(Command::AgentResume(first.clone()), &mut ());
    assert!(!fx.iter().any(|e| matches!(e, Effect::Error { .. })), "{fx:?}");
    assert_eq!(app.agent().session.id, first);
    assert_eq!(store::load(&vault, &second).unwrap().items.len(), 6);
}

/// Quitting keeps what was said and is not in a file yet, without waiting for the next try:
/// the session there is, and one of a vault that was left. Where that cannot be done the
/// quit is held back for it, the user is told what is lost, and only their word for that
/// loss ends the app.
#[cfg(unix)]
#[test]
fn quitting_keeps_what_was_said_or_says_that_it_cannot() {
    use notes_core::app::{Loss, Quit};
    let stub = Stub::start((1..=4).map(|n| answer(Kind::OpenAi, &format!("Answer {n}."))).collect());
    let mut app = App::new("quit");
    app.talk_to(&stub, Kind::OpenAi, Effort::Default);
    app.ask("First");
    let (id, vault, dir) = (app.agent().session.id.clone(), app.root.join("V"), sessions_dir(&app));
    let kept = |n: usize| assert_eq!(store::load(&vault, &id).unwrap().items.len(), n);

    // the session there is: its turn was not kept, the folder is back, and the app is quit
    // at once — before the next try of its own is due
    writable(&dir, false);
    app.ask("Second");
    app.frame(Instant::now());
    kept(2);
    writable(&dir, true);
    let (quit, fx) = app.core.shutdown(&mut ());
    assert_eq!(quit, Quit::Saved, "{fx:?}");
    kept(4);
    assert!(app.core.at_stake(&()).is_empty());

    // it still cannot be kept: the quit is held back for it, and says so
    writable(&dir, false);
    app.ask("Third");
    let (quit, fx) = app.core.shutdown(&mut ());
    assert_eq!(quit, Quit::Sessions, "{fx:?}");
    assert!(fx.iter().any(|e| matches!(e, Effect::Error { msg, .. } if msg.contains("could not be kept") && msg.contains("Quitting now loses"))), "{fx:?}");
    let loss = app.core.at_stake(&());
    assert_eq!((loss.clone(), loss.held_as()), (Loss { sessions: true, ..Loss::default() }, Quit::Sessions));
    assert!(app.core.quit_held(Quit::Sessions, &()));
    // (no one to ask: said for whoever started the program)
    assert!(app.core.end(Duration::ZERO, &mut ()).0.sessions.is_some());
    // quit all the same: only by the word for this loss
    assert_eq!(app.core.leave(&Loss::default(), &mut ()).0, Err(loss.clone()));
    assert_eq!(app.core.leave(&loss, &mut ()).0, Ok(()));
    kept(4);

    // its vault is left with it unkept, the folder comes back, and the app is quit at once:
    // it is kept as that vault's, and is what the vault opens with again
    let other = app.root.join("W");
    std::fs::create_dir_all(&other).unwrap();
    app.core.open_vault(other.clone(), &mut ());
    app.frame(Instant::now());
    assert!(app.core.at_stake(&()).sessions, "still held here");
    writable(&dir, true);
    let (quit, fx) = app.core.shutdown(&mut ());
    assert_eq!(quit, Quit::Saved, "{fx:?}");
    kept(6);
    assert!(!app.core.quit_held(Quit::Sessions, &()) && store::list(&other).is_empty());
    app.core.open_vault(vault.clone(), &mut ());
    app.frame(Instant::now());
    assert_eq!((app.agent().session.id.as_str(), app.agent().session.items.len()), (id.as_str(), 6));
}

/// What is shown of an answer that is still coming is kept when the app is quit, though no
/// step of the turn has ended: once in what is shown, and once in the conversation the
/// model is sent when the session is gone on with.
#[cfg(unix)]
#[test]
fn quitting_while_an_answer_comes_keeps_what_was_shown_of_it() {
    use notes_core::app::Quit;
    let stream = Reply::Stream(vec![Part::Send(openai::open()), Part::Hold, Part::Send(openai::text("Half an ")), Part::Hold, Part::Send(openai::text("answer.") + &openai::close("stop", 10, 2))]);
    let stub = Stub::start(vec![stream]);
    let mut app = App::new("quit-stream");
    app.talk_to(&stub, Kind::OpenAi, Effort::Default);
    assert!(app.send("First"));
    app.until(Instant::now(), |a| !a.unsaved && !a.session.id.is_empty());
    let (id, vault) = (app.agent().session.id.clone(), app.root.join("V"));
    assert_eq!(store::load(&vault, &id).unwrap().items, [Item::User("First".into())], "the message is kept");

    // a part of the answer comes, and is shown; nothing has kept it
    stub.release();
    app.until(Instant::now(), |a| a.session.items.len() == 2);
    assert!(!app.agent().unsaved && store::load(&vault, &id).unwrap().items.len() == 1);
    let (quit, fx) = app.core.shutdown(&mut ());
    assert_eq!(quit, Quit::Saved, "{fx:?}");
    let kept = store::load(&vault, &id).unwrap();
    assert_eq!(kept.items, [Item::User("First".into()), Item::Text("Half an ".into())]);
    let said = |history: &[Message]| serde_json::to_string(history).unwrap().matches("Half an ").count();
    assert_eq!((said(&kept.history), kept.history.len()), (1, 2), "{:?}", kept.history);

    // the app stays after all, and the answer comes whole: nothing of it is there twice
    stub.release();
    app.until(Instant::now(), |a| !a.running() && !a.unsaved);
    let kept = store::load(&vault, &id).unwrap();
    assert_eq!(kept.items, [Item::User("First".into()), Item::Text("Half an answer.".into())]);
    assert_eq!((said(&kept.history), kept.history.len()), (1, 2), "{:?}", kept.history);
    // and it is the session that is gone on with
    app.agent_mut().new_session().unwrap();
    assert!(with_agent(&mut app.core, |agent, core| agent.resume(&id, core)).unwrap().unwrap());
    assert_eq!((app.agent().session.items.len(), said(&app.agent().session.history)), (2, 1));
}

/// A session held here is written only over the version of its file that was last seen
/// here. Where another running app has gone on with the session meanwhile, or deleted it,
/// its file is not written over and not brought back: what was said here is kept as a
/// session of its own, and the user is told — for a session that waits to be kept
/// (its vault was left), and for the one there is.
#[cfg(unix)]
#[test]
fn a_session_is_not_written_over_what_another_app_made_of_it() {
    let apart = |fx: &[Effect]| fx.iter().filter(|e| matches!(e, Effect::Error { msg, .. } if msg.contains("kept as a session of its own"))).count();
    for deleted in [false, true] {
        let stub = Stub::start((1..=2).map(|n| answer(Kind::OpenAi, &format!("Answer {n}."))).collect());
        let mut app = App::new(if deleted { "apart-deleted" } else { "apart-newer" });
        app.talk_to(&stub, Kind::OpenAi, Effort::Default);
        app.ask("First");
        let (id, vault, dir) = (app.agent().session.id.clone(), app.root.join("V"), sessions_dir(&app));
        // not kept, and its vault is left: it waits here
        writable(&dir, false);
        app.ask("Second");
        let other = app.root.join("W");
        std::fs::create_dir_all(&other).unwrap();
        app.core.open_vault(other, &mut ());
        app.frame(Instant::now());
        writable(&dir, true);
        // the other app, on the same data folder: it goes on with the session, or deletes it
        if deleted {
            store::delete(&vault, &id).unwrap();
        } else {
            let mut theirs = store::load(&vault, &id).unwrap();
            let seen = theirs.version();
            theirs.items.push(Item::User("Theirs".into()));
            assert!(store::save(&vault, &mut theirs, Some(seen)).unwrap().is_some());
        }
        // the next try here
        let later = Instant::now() + RETRY * 2;
        assert_eq!(apart(&app.frame(later)), 1, "{deleted}: told");
        let theirs = store::load(&vault, &id);
        if deleted {
            assert!(theirs.is_none(), "what was deleted is not brought back");
        } else {
            assert_eq!(theirs.unwrap().items.last(), Some(&Item::User("Theirs".into())), "their turn is not written over");
        }
        let listed = store::list(&vault);
        let copy = listed.iter().find(|s| s.id != id).expect("kept apart");
        assert_eq!((listed.len(), copy.title.as_str()), (if deleted { 1 } else { 2 }, "First (copy)"));
        assert_eq!(store::load(&vault, &copy.id).unwrap().items.len(), 4, "with all that was said here");
        // once: nothing is kept apart again, or told again
        assert_eq!((0..5).map(|_| apart(&app.frame(later + RETRY * 2))).sum::<usize>(), 0);
        assert_eq!(store::list(&vault).len(), listed.len());
    }

    // the session there is, deleted in the other app while it is gone on with here
    let stub = Stub::start((1..=2).map(|n| answer(Kind::OpenAi, &format!("Answer {n}."))).collect());
    let mut app = App::new("apart-active");
    app.talk_to(&stub, Kind::OpenAi, Effort::Default);
    app.ask("First");
    let (id, vault) = (app.agent().session.id.clone(), app.root.join("V"));
    store::delete(&vault, &id).unwrap();
    assert!(app.send("Second"));
    let mut told = 0;
    while app.agent().running() || app.agent().unsaved {
        told += apart(&app.frame(Instant::now()));
        std::thread::sleep(Duration::from_millis(1));
    }
    let now = app.agent().session.id.clone();
    assert!(told == 1 && now != id && app.agent().session.title == "First (copy)", "{told} {now}");
    assert!(store::load(&vault, &id).is_none());
    assert_eq!((store::list(&vault).len(), store::load(&vault, &now).unwrap().items.len()), (1, 4));
}

/// What is always allowed is not read from its file with every frame: only where the vault
/// is another one, before something is decided by it, and now and then while the settings
/// show it. What another running app took back is seen at the next decision all the same.
#[test]
fn frames_read_no_permission_file_and_a_decision_sees_what_was_taken_back() {
    use crate::allow::READS;
    let mut app = App::new("idle-reads");
    let now = Instant::now();
    app.frame(now);
    with_agent(&mut app.core, |agent, core| agent.set_always(core, Change::Edit, true)).unwrap().unwrap();
    let before = READS.get();
    for _ in 0..50 {
        app.frame(now + Duration::from_secs(120));
    }
    assert_eq!(READS.get(), before, "idle frames read nothing");

    // taken back in the other app; frames go by, and the next edit is asked for
    std::fs::write(app.root.join("data/agent-allowed.json"), "{}\n").unwrap();
    app.frame(now);
    assert_eq!(READS.get(), before);
    propose(&mut app, serde_json::from_str(BETTER).unwrap());
    assert!(READS.get() > before && disk(&app, "Fruit.md") == FRUIT, "asked, not made");

    // while the settings show it, it is looked at again, but not with every frame
    let before = READS.get();
    for _ in 0..20 {
        let _ = app.agent().allowed.always();
        app.frame(now);
    }
    assert_eq!(READS.get(), before + 1);
    let _ = app.agent().allowed.always();
    app.frame(now + Duration::from_secs(5));
    assert_eq!(READS.get(), before + 2);
}
