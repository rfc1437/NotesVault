use super::merge_and_move::{BOARD, assert_canvas_eq, board};
use super::*;

/// A note as people write them: real links of every kind, and the same links spelled out as
/// examples in code. `name` is what the real ones point at; the examples always say "Old".
fn guide(name: &str) -> String {
    format!(
        "---\naliases: [Handbook]\n---\n# Guide\n\n\
         Real: [[{name}]], ![[{name}#Intro]] and [[{name}#^blk|alias]].\n\n\
         | link | note |\n|---|---|\n| [[{name}\\|in a table]] | x |\n\n\
         Type `[[Old]]` or ``[[Old|a ` tick]]`` to link; then [[{name}|after]].\n\
         A lone ` tick and [[{name}]].\n\n\
         Escaped \\`[[{name}]]\\` stays a link.\n\n\
         ```md\n[[Old]] and ![[Old#Intro]]\n```\n\n\
         - list\n  ```\n  [[Old|nested]]\n  ```\n\n\
         After the fences [[{name}]].\n"
    )
}

const EXAMPLES: &str = "Write `[[Old]]`.\n\n```\n[[Old]]\n```\n";
const SOURCE: &str = "source `[[Old]]` self [[Old#Intro]]";

fn read(vault: &Vault, file: &str) -> String {
    fs::read_to_string(vault.0.join(file)).unwrap()
}

fn assert_links(app: &App, file: &str, to: &str, count: usize) {
    let links = &app.core.vault.note(Path::new(file)).unwrap().links;
    assert_eq!(links.len(), count, "{file}: {links:?}");
    for link in links {
        assert_eq!(app.core.vault.resolve(link).as_deref(), Some(Path::new(to)), "{file}: {link}");
    }
}

#[test]
fn code_examples_are_neither_counted_nor_renamed() {
    let (vault, mut app) = Vault::open("code-rename", &[("Old.md", SOURCE.as_bytes()), ("Guide.md", guide("Old").as_bytes()), ("Examples.md", EXAMPLES.as_bytes())]);
    assert_links(&app, "Guide.md", "Old.md", 8);
    assert_links(&app, "Examples.md", "Old.md", 0);
    let back: Vec<_> = app.core.vault.backlinks(Path::new("Old.md")).iter().map(|n| rel_str(&n.rel)).collect();
    assert_eq!(back, ["Guide.md"], "a note that only shows how to link does not link");

    app.rename("Old.md".into(), "New".into());
    assert_eq!(read(&vault, "Guide.md"), guide("New"));
    assert_eq!(read(&vault, "Examples.md"), EXAMPLES);
    assert_eq!(read(&vault, "New.md"), SOURCE.replace("self [[Old#", "self [[New#"));
    assert_links(&app, "Guide.md", "New.md", 8);
}

/// A note about Markdown itself: a longer fence around a shorter one, a tilde fence, and a
/// code span that runs over a line break. `name` is what the real links point at.
fn nested(name: &str) -> String {
    format!(
        "How to write a code block with a link:\n\n         ````md\n```\n[[Old]]\n```\nstill the example: [[Old|x]]\n````\n\n         Real after the fence: [[{name}]].\n\n         ~~~\n[[Old]]\n```\n![[Old#Intro]]\n~~~\n\n         Real again [[{name}#Intro|alias]], then `a span that\nwraps [[Old]] here` and [[{name}]].\n\n         ~~~~text\n~~~\n[[Old]]\n~~~~\n![[{name}]]\n"
    )
}

#[test]
fn nested_and_tilde_fences_and_wrapped_code_spans_keep_their_literals() {
    for merge in [false, true] {
        let (vault, mut app) = Vault::open(if merge { "fence-merge" } else { "fence-rename" }, &[("Old.md", b"source"), ("Other.md", b"other"), ("Syntax.md", nested("Old").as_bytes())]);
        assert_links(&app, "Syntax.md", "Old.md", 4);
        let to = if merge {
            app.open("Old.md".into(), false);
            app.merge_into("Other.md".into());
            "Other"
        } else {
            app.rename("Old.md".into(), "New".into());
            "New"
        };
        assert_eq!(read(&vault, "Syntax.md"), nested(to));
        assert_links(&app, "Syntax.md", &format!("{to}.md"), 4);
    }
}

#[test]
fn code_examples_stay_when_a_note_moves_to_another_folder() {
    let (vault, mut app) = Vault::open("code-move", &[("Refs.md", b"[[Dir/Old#h|label]] and `[[Dir/Old]]`\n```\n![[Dir/Old]]\n```\n| [[Dir/Old\\|cell]] |")]);
    fs::create_dir(vault.0.join("Dir")).unwrap();
    fs::create_dir(vault.0.join("Archive")).unwrap();
    fs::write(vault.0.join("Dir/Old.md"), "note").unwrap();
    app.rescan();
    app.move_path("Dir/Old.md".into(), "Archive".into());
    assert!(vault.0.join("Archive/Old.md").is_file());
    assert_eq!(read(&vault, "Refs.md"), "[[Archive/Old#h|label]] and `[[Dir/Old]]`\n```\n![[Dir/Old]]\n```\n| [[Archive/Old\\|cell]] |");
    assert_links(&app, "Refs.md", "Archive/Old.md", 2);
}

#[test]
fn merge_leaves_code_examples_and_retargets_cards_in_open_and_closed_canvases() {
    let (vault, mut app) = Vault::open(
        "code-merge",
        &[("Old.md", SOURCE.as_bytes()), ("Other.md", b"other `[[Old]]`"), ("Guide.md", guide("Old").as_bytes()), ("Examples.md", EXAMPLES.as_bytes()), ("Closed.canvas", BOARD), ("Open.canvas", BOARD)],
    );
    app.open("Open.canvas".into(), false);
    app.open("Old.md".into(), true);
    app.merge_into("Other.md".into());
    assert!(!vault.0.join("Old.md").exists());
    assert_eq!(read(&vault, "Other.md"), "other `[[Old]]`\n\nsource `[[Old]]` self [[Other#Intro]]");
    assert_eq!(read(&vault, "Guide.md"), guide("Other"));
    assert_eq!(read(&vault, "Examples.md"), EXAMPLES);
    assert_links(&app, "Guide.md", "Other.md", 8);
    // the cards of the merged note, and nothing else of the boards
    let mut expected = board(BOARD);
    for i in [0, 1] {
        expected["nodes"][i]["file"] = "Other.md".into();
    }
    for name in ["Closed.canvas", "Open.canvas"] {
        assert_canvas_eq(&board(&fs::read(vault.0.join(name)).unwrap()), &expected);
    }
    assert_canvas_eq(&serde_json::to_value(&app.canvases[Path::new("Open.canvas")].doc).unwrap(), &expected);
    assert!(!app.canvases.contains_key(Path::new("Closed.canvas")), "a board without a tab is let go once its cards are saved");
    assert!(app.core.vault.dirty().is_empty() && !vault.0.join(".Other.md.saving").exists(), "a whole merge leaves nothing behind");
}

fn reopen(root: &Path) -> App {
    let mut app = App::new();
    assert!(app.open_vault(root.into()));
    *app.core.vault.watch_mut() = None;
    app
}

/// Whatever cut the merge short, opening the vault again finishes it, once.
fn assert_finished(vault: &Vault, mut expected: serde_json::Value) {
    for i in [0, 1] {
        expected["nodes"][i]["file"] = "Other.md".into();
    }
    for _ in 0..2 {
        let app = reopen(&vault.0);
        assert_canvas_eq(&board(&fs::read(vault.0.join("Closed.canvas")).unwrap()), &expected);
        assert_eq!(read(vault, "Other.md"), "other\n\nsource");
        assert_eq!(read(vault, "Refs.md"), "[[Other]] `[[Old]]`");
        assert!(!vault.0.join("Old.md").exists() && vault.0.join(".trash/Old.md").is_file());
        assert!(!vault.0.join(".Other.md.saving").exists(), "the record goes once links and cards are on disk");
        assert!(app.core.vault.dirty().is_empty() && app.core.vault.conflicts().is_empty() && app.error.is_none(), "{:?}", app.error);
    }
}

const MERGE_FILES: [(&str, &[u8]); 4] = [("Old.md", b"source"), ("Other.md", b"other"), ("Refs.md", b"[[Old]] `[[Old]]`"), ("Closed.canvas", BOARD)];

/// The card update of a closed board cannot be written during the merge. With `sync`, another
/// program also changes the board before the app gets to it again.
fn merge_with_blocked_board(name: &str, sync: bool) {
    let (vault, mut app) = Vault::open(name, &MERGE_FILES);
    let path = vault.0.join("Closed.canvas");
    app.open("Old.md".into(), false);
    // A directory in its place makes the real write fail until the file is put back.
    BEFORE_VAULT_WRITE.set(Some(|p| {
        if p.file_name().unwrap() == "Closed.canvas" {
            BEFORE_VAULT_WRITE.set(None);
            fs::rename(p, p.with_extension("backup")).unwrap();
            fs::create_dir(p).unwrap();
        }
    }));
    app.merge_into("Other.md".into());
    BEFORE_VAULT_WRITE.set(None);
    assert!(path.is_dir(), "the board write was not reached");
    assert_eq!(read(&vault, "Other.md"), "other\n\nsource");
    assert_eq!(read(&vault, "Refs.md"), "[[Other]] `[[Old]]`");
    assert!(vault.0.join(".Other.md.saving/journal").is_file(), "the record stays while a card is not on disk");
    fs::remove_dir(&path).unwrap();
    fs::rename(path.with_extension("backup"), &path).unwrap();
    let mut expected = board(BOARD);
    if sync {
        expected["sync"] = "keep this edit".into();
        expected["nodes"].as_array_mut().unwrap().push(serde_json::json!({"id":"9","type":"text","text":"added elsewhere","x":1,"y":1,"width":10,"height":10}));
        fs::write(&path, serde_json::to_vec(&expected).unwrap()).unwrap();
        // the retry meets the other version: that one is not written over
        app.flush();
        if app.core.vault.conflicts().iter().any(|p| p == Path::new("Closed.canvas")) {
            assert_eq!(board(&fs::read(&path).unwrap()), expected);
            assert!(vault.0.join(".Other.md.saving/journal").is_file(), "the record stays while the conflict is open");
        }
    }
    // the app goes down with the card still pending
    drop(app);
    assert_finished(&vault, expected);
}

#[test]
fn merge_finishes_a_card_update_that_failed_after_a_restart() {
    merge_with_blocked_board("merge-card-retry", false);
}

#[test]
fn merge_finishes_a_conflicted_card_update_and_keeps_the_outside_edit() {
    merge_with_blocked_board("merge-card-sync", true);
}

#[test]
fn merge_interrupted_at_the_card_write_is_finished_on_restart() {
    const PARENT: &str = "NOTESVAULT_CARD_MERGE_TEST_PARENT_PID";
    let test = "merge_interrupted_at_the_card_write_is_finished_on_restart";
    if let Ok(pid) = std::env::var(PARENT) {
        let mut app = reopen(&std::env::temp_dir().join(format!("nv-review-{test}-{pid}")));
        app.open("Old.md".into(), false);
        BEFORE_VAULT_WRITE.set(Some(|p| {
            if p.ends_with("Closed.canvas") {
                std::process::exit(73);
            }
        }));
        app.merge_into("Other.md".into());
        panic!("child did not reach the card write");
    }
    let (vault, app) = Vault::open(test, &MERGE_FILES);
    drop(app);
    let name = format!("{}::{test}", module_path!().split_once("::").unwrap().1);
    // (under the gate of the claims: `notes_core::test_hooks::FORKS`)
    let output = notes_core::test_hooks::output(std::process::Command::new(std::env::current_exe().unwrap()).args(["--exact", &name]).env(PARENT, std::process::id().to_string())).unwrap();
    assert_eq!(output.status.code(), Some(73), "child output: {output:?}");
    assert_canvas_eq(&board(&fs::read(vault.0.join("Closed.canvas")).unwrap()), &board(BOARD));
    assert_finished(&vault, board(BOARD));
}
