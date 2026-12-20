//! The file cards of the canvases follow a file that is renamed, moved or merged, in the
//! terminal as in the window: the change is held (`crate::docs`) until it is on disk, through
//! a write that fails, a conflict and leaving the app. Each test
//! reads the card's target back from the canvas file.
use super::{Dir, app, screen, typ};
use crate::app::App;
use notes_core::command::Command;
use notes_core::test_hooks::BEFORE_VAULT_WRITE;
use notes_core::vault::Docs;
use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

/// Two cards of `Old.md`, one of another note, and what the app does not know of (kept).
const BOARD: &str = r#"{
    "nodes":[
        {"type":"file","id":"1","file":"Old.md","x":0,"y":0,"width":70,"height":80,"plugin":{"pin":true}},
        {"type":"file","id":"2","file":"Keep.md","x":0,"y":100,"width":70,"height":80},
        {"type":"text","id":"3","text":"Old.md","x":0,"y":200,"width":70,"height":80}
    ],
    "edges":[{"id":"e","fromNode":"1","toNode":"2","label":"Old.md"}]
}"#;

const FILES: &[(&str, &str)] = &[
    ("Welcome.md", "w"),
    ("Old.md", "source"),
    ("Keep.md", "keep"),
    ("Other.md", "other"),
    ("Refs.md", "[[Old]]"),
    ("Closed.canvas", BOARD),
];

fn board(dir: &Dir, name: &str) -> serde_json::Value {
    serde_json::from_slice(&fs::read(dir.vault().join(name)).unwrap()).unwrap()
}

/// The files the cards of the canvas `name` show, as its file says now; nothing else of it
/// is another than it was.
fn targets(dir: &Dir, name: &str) -> Vec<String> {
    let b = board(dir, name);
    assert!(
        b["nodes"][0]["plugin"]["pin"] == true
            && b["nodes"][2]["text"] == "Old.md"
            && b["edges"][0]["label"] == "Old.md",
        "{b}"
    );
    b["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|n| n["file"].as_str().map(String::from))
        .collect()
}

fn held(app: &App, name: &str) -> bool {
    app.docs.open(Path::new(name))
}

/// The write of `Closed.canvas` fails from the next one on: a folder stands in its place.
fn block() {
    BEFORE_VAULT_WRITE.set(Some(|p| {
        if p.file_name().unwrap() == "Closed.canvas" {
            BEFORE_VAULT_WRITE.set(None);
            fs::rename(p, p.with_extension("backup")).unwrap();
            fs::create_dir(p).unwrap();
        }
    }));
}

/// The file is back, as it was or as another program wrote it meanwhile (`outside`).
fn unblock(dir: &Dir, outside: Option<&str>) {
    assert!(
        BEFORE_VAULT_WRITE.take().is_none(),
        "the canvas was not written"
    );
    let p = dir.vault().join("Closed.canvas");
    assert!(p.is_dir());
    fs::remove_dir(&p).unwrap();
    fs::rename(p.with_extension("backup"), &p).unwrap();
    if let Some(text) = outside {
        fs::write(&p, text).unwrap();
    }
}

/// The saves that wait are tried again.
fn later(app: &mut App) {
    app.tick(Instant::now() + Duration::from_secs(60));
}

#[test]
fn a_rename_and_a_move_are_followed_by_the_cards_of_open_and_closed_canvases() {
    let mut files = FILES.to_vec();
    files.extend([("Open.canvas", BOARD), ("Archive/A.md", "a")]);
    let (d, mut app) = app("cards-rename", &files, 100, 30);
    app.run(Command::Open {
        rel: "Open.canvas".into(),
        new_tab: false,
    });
    assert!(screen(&app).contains("▤ Old.md"), "{}", screen(&app));
    app.run(Command::Rename {
        rel: "Old.md".into(),
        name: "New".into(),
    });
    for name in ["Open.canvas", "Closed.canvas"] {
        assert_eq!(targets(&d, name), ["New.md", "Keep.md"], "{name}");
    }
    assert!(
        screen(&app).contains("▤ New.md") && !screen(&app).contains("▤ Old.md"),
        "{}",
        screen(&app)
    );
    // the one a tab shows stays held; the other went once its cards were on disk
    assert!(held(&app, "Open.canvas") && !held(&app, "Closed.canvas"));
    // (the links rewrote in the notes are written in the frame after)
    app.tick(Instant::now());
    assert!(
        app.core.vault.dirty().is_empty() && app.msg.is_none(),
        "{:?}",
        app.msg.as_ref().map(|m| &m.text)
    );
    // moved into a folder (the picker of `m` runs this command)
    app.run(Command::Move {
        from: "New.md".into(),
        to_folder: "Archive".into(),
    });
    for name in ["Open.canvas", "Closed.canvas"] {
        assert_eq!(targets(&d, name), ["Archive/New.md", "Keep.md"], "{name}");
    }
    assert!(
        screen(&app).contains("▤ Archive/New.md"),
        "{}",
        screen(&app)
    );
}

#[test]
fn a_card_whose_write_failed_is_kept_and_written_on_the_next_try() {
    let (d, mut app) = app("cards-retry", FILES, 100, 30);
    block();
    app.run(Command::Rename {
        rel: "Old.md".into(),
        name: "New".into(),
    });
    assert!(d.vault().join("New.md").is_file() && app.msg.as_ref().is_some_and(|m| m.error));
    assert!(
        held(&app, "Closed.canvas")
            && app
                .core
                .vault
                .dirty()
                .contains_key(Path::new("Closed.canvas"))
    );
    // shown with its change meanwhile, though the file has the old card
    app.run(Command::Open {
        rel: "Closed.canvas".into(),
        new_tab: false,
    });
    assert!(screen(&app).contains("▤ New.md"), "{}", screen(&app));
    app.run(Command::Open {
        rel: "Welcome.md".into(),
        new_tab: false,
    });
    unblock(&d, None);
    assert_eq!(targets(&d, "Closed.canvas"), ["Old.md", "Keep.md"]);
    later(&mut app);
    assert_eq!(targets(&d, "Closed.canvas"), ["New.md", "Keep.md"]);
    later(&mut app);
    assert!(
        !held(&app, "Closed.canvas")
            && app.core.vault.dirty().is_empty()
            && !app
                .core
                .vault
                .known()
                .contains_key(Path::new("Closed.canvas"))
    );
}

/// Another program changed the canvas before the card could be written: the question is
/// asked, and either answer is kept to.
#[test]
fn a_card_that_meets_an_outside_change_waits_for_the_answer() {
    let outside = BOARD.replace("Keep.md", "Theirs.md");
    for (key, want) in [("o", ["New.md", "Keep.md"]), ("r", ["Old.md", "Theirs.md"])] {
        let (d, mut app) = app(&format!("cards-conflict-{key}"), FILES, 100, 30);
        block();
        app.run(Command::Rename {
            rel: "Old.md".into(),
            name: "New".into(),
        });
        unblock(&d, Some(&outside));
        later(&mut app);
        assert_eq!(app.core.vault.conflicts(), [Path::new("Closed.canvas")]);
        // neither version is gone while the question is open, also over more tries
        later(&mut app);
        assert_eq!(targets(&d, "Closed.canvas"), ["Old.md", "Theirs.md"]);
        assert!(
            held(&app, "Closed.canvas") && screen(&app).contains("File changed on disk"),
            "{}",
            screen(&app)
        );
        // a note edited just now is not saved by the answer: its own save is not due yet
        app.run(Command::SetText {
            rel: "Keep.md".into(),
            text: "keep, typed".into(),
        });
        typ(&mut app, key);
        assert_eq!(targets(&d, "Closed.canvas"), want, "{key}");
        assert!(
            app.core.vault.conflicts().is_empty()
                && !held(&app, "Closed.canvas")
                && !app
                    .core
                    .vault
                    .known()
                    .contains_key(Path::new("Closed.canvas")),
            "{key}"
        );
        assert_eq!(
            app.core.vault.dirty().keys().collect::<Vec<_>>(),
            [Path::new("Keep.md")],
            "{key}"
        );
        assert_eq!(
            app.core.vault.note(Path::new("Keep.md")).unwrap().text,
            "keep, typed"
        );
        assert_eq!(
            fs::read_to_string(d.vault().join("Keep.md")).unwrap(),
            "keep",
            "{key}"
        );
        later(&mut app);
        assert_eq!(
            fs::read_to_string(d.vault().join("Keep.md")).unwrap(),
            "keep, typed",
            "{key}"
        );
        assert_eq!(targets(&d, "Closed.canvas"), want, "{key}");
        assert!(
            app.core.vault.conflicts().is_empty()
                && app.core.vault.dirty().is_empty()
                && !held(&app, "Closed.canvas"),
            "{key}"
        );
    }
}

/// The app is left while the card cannot be written: it is a draft beside the canvas.
#[test]
fn a_card_that_cannot_be_written_is_a_draft_when_the_app_is_left() {
    let (d, mut app) = app("cards-draft", FILES, 100, 30);
    block();
    app.run(Command::Rename {
        rel: "Old.md".into(),
        name: "New".into(),
    });
    typ(&mut app, "q");
    assert!(app.quit, "{:?}", app.msg.as_ref().map(|m| &m.text));
    let drafts: Vec<String> = fs::read_dir(d.vault())
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.contains("unsaved draft"))
        .collect();
    assert_eq!(drafts.len(), 1, "{drafts:?}");
    assert_eq!(targets(&d, &drafts[0]), ["New.md", "Keep.md"]);
}

#[test]
fn a_merge_is_followed_by_the_cards_of_open_and_closed_canvases() {
    let mut files = FILES.to_vec();
    files.push(("Open.canvas", BOARD));
    let (d, mut app) = app("cards-merge", &files, 100, 30);
    app.run(Command::Open {
        rel: "Open.canvas".into(),
        new_tab: false,
    });
    app.run(Command::Open {
        rel: "Old.md".into(),
        new_tab: true,
    });
    app.run(Command::MergeInto("Other.md".into()));
    assert_eq!(
        fs::read_to_string(d.vault().join("Other.md")).unwrap(),
        "other\n\nsource"
    );
    for name in ["Open.canvas", "Closed.canvas"] {
        assert_eq!(targets(&d, name), ["Other.md", "Keep.md"], "{name}");
    }
    assert!(held(&app, "Open.canvas") && !held(&app, "Closed.canvas"));
}

/// A canvas whose card waits for its write (the write failed) is one document wherever it is
/// shown: embedded in a note it has the card as its own tab has it, not as the file still does.
#[test]
fn a_card_that_waits_for_its_write_is_the_same_embedded_as_in_its_tab() {
    let mut files = FILES.to_vec();
    files.push(("Embeds.md", "![[Closed.canvas]]\n"));
    let (d, mut app) = app("cards-embed", &files, 100, 30);
    app.left = false;
    app.run(Command::Open {
        rel: "Embeds.md".into(),
        new_tab: false,
    });
    assert!(screen(&app).contains("┃ ▤ Old.md"), "{}", screen(&app));
    block();
    app.run(Command::Rename {
        rel: "Old.md".into(),
        name: "New".into(),
    });
    assert!(
        held(&app, "Closed.canvas")
            && app
                .core
                .vault
                .dirty()
                .contains_key(Path::new("Closed.canvas"))
    );
    assert_eq!(
        targets_blocked(&d),
        ["Old.md", "Keep.md"],
        "the file has the old card"
    );
    let s = screen(&app);
    assert!(
        s.contains("┃ ▦ Closed.canvas") && s.contains("┃ ▤ New.md") && !s.contains("▤ Old.md"),
        "embedded: {s}"
    );
    app.run(Command::Open {
        rel: "Closed.canvas".into(),
        new_tab: true,
    });
    let s = screen(&app);
    assert!(
        s.contains("▤ New.md") && !s.contains("▤ Old.md"),
        "in its tab: {s}"
    );
    app.run(Command::SelectTab(0));
    // written at last, it is the same still
    unblock(&d, None);
    later(&mut app);
    assert_eq!(targets(&d, "Closed.canvas"), ["New.md", "Keep.md"]);
    let s = screen(&app);
    assert!(s.contains("┃ ▤ New.md") && !s.contains("▤ Old.md"), "{s}");
}

/// The cards of `Closed.canvas` as its file says while a folder stands in its place (`block`).
fn targets_blocked(dir: &Dir) -> Vec<String> {
    let b: serde_json::Value =
        serde_json::from_slice(&fs::read(dir.vault().join("Closed.backup")).unwrap()).unwrap();
    b["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|n| n["file"].as_str().map(String::from))
        .collect()
}

/// The names in the vault that end with `ext`, sorted.
fn named(dir: &Dir, ext: &str) -> Vec<String> {
    let mut v: Vec<String> = fs::read_dir(dir.vault())
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .filter(|n| n.ends_with(ext))
        .collect();
    v.sort();
    v
}

/// A quit that is held back gives up nothing of a canvas no tab shows: its card followed a
/// rename, the write failed, another program changed the file meanwhile (a conflict), and
/// the quit is held because the settings cannot be written. The canvas is still held then,
/// its edit pending and its question open, so that "overwrite" writes the card that
/// followed the rename, and "reload" takes the other program's file. Before, the quit put
/// the edit into a draft and let go of the canvas, and the answer wrote nothing.
#[test]
fn a_held_quit_keeps_the_card_of_a_closed_canvas_for_the_answer_to_its_conflict() {
    let theirs = BOARD.replace("Keep.md", "Theirs.md");
    for (answer, want) in [("o", ["New.md", "Keep.md"]), ("r", ["Old.md", "Theirs.md"])] {
        let (d, mut app) = app(&format!("cards-quit-held-{answer}"), FILES, 100, 30);
        let rel = Path::new("Closed.canvas");
        block();
        app.run(Command::Rename {
            rel: "Old.md".into(),
            name: "New".into(),
        });
        unblock(&d, Some(&theirs));
        later(&mut app);
        assert_eq!(app.core.vault.conflicts(), [rel]);
        // the settings cannot be written: no lock (a folder has the lock file's name)
        app.core.store = Some(notes_core::settings::Store::at(d.0.join("data")));
        fs::create_dir_all(d.0.join("data/settings.json.lock")).unwrap();
        for round in 0..2 {
            typ(&mut app, "<C-c>");
            assert!(
                !app.quit
                    && app
                        .quit_ask
                        .as_ref()
                        .is_some_and(|l| l.edits.is_empty() && l.settings),
                "{round}"
            );
            // the question is asked over the conflict's, and takes its keys first
            let s = screen(&app);
            assert!(
                s.contains("Not quit: not all could be saved") && s.contains("y Quit anyway"),
                "{s}"
            );
            assert!(
                app.msg.as_ref().is_some_and(
                    |m| m.error && m.text.starts_with("The settings could not be saved.")
                ),
                "{:?}",
                app.msg
            );
            // all of it is still here
            assert!(
                held(&app, "Closed.canvas") && app.core.vault.dirty().contains_key(rel),
                "the canvas was let go by a quit that did not happen ({round})"
            );
            assert_eq!(app.core.vault.conflicts(), [rel], "{round}");
            // and on disk: theirs as they wrote it, ours in one draft
            assert_eq!(
                targets(&d, "Closed.canvas"),
                ["Old.md", "Theirs.md"],
                "{round}"
            );
            assert_eq!(
                named(&d, ".canvas"),
                ["Closed (unsaved draft).canvas", "Closed.canvas"],
                "{round}"
            );
            assert_eq!(
                targets(&d, "Closed (unsaved draft).canvas"),
                ["New.md", "Keep.md"],
                "{round}"
            );
            // stay (Esc), or another key, which neither question takes: the next quit
            // saves and asks anew, and the conflict still waits for its answer
            typ(&mut app, if round == 0 { "<Esc>" } else { "x" });
            assert_eq!(app.quit_ask, None);
            assert_eq!(app.core.vault.conflicts(), [rel], "{round}");
        }
        assert!(
            screen(&app).contains("File changed on disk"),
            "{}",
            screen(&app)
        );
        // asked once more: the answer to the conflict ends the question, and is taken
        typ(&mut app, "<C-c>");
        assert!(app.quit_ask.is_some());
        typ(&mut app, answer);
        assert!(app.quit_ask.is_none() && !app.quit);
        assert_eq!(targets(&d, "Closed.canvas"), want, "{answer}");
        assert!(
            app.core.vault.conflicts().is_empty() && app.core.vault.dirty().is_empty(),
            "{answer}"
        );
        later(&mut app);
        assert!(!held(&app, "Closed.canvas"), "{answer}");
        // the settings can be written again: the quit goes through, and nothing more is written of the canvas
        fs::remove_dir(d.0.join("data/settings.json.lock")).unwrap();
        typ(&mut app, "q");
        assert!(app.quit && app.left_unsaved.is_none());
        assert_eq!(targets(&d, "Closed.canvas"), want, "{answer}");
        assert_eq!(
            named(&d, ".canvas"),
            ["Closed (unsaved draft).canvas", "Closed.canvas"]
        );
    }
}

/// The Markdown of a text card that links to a note every way a note can (`to` in a wiki
/// link, `path` in a Markdown one), and names `Plan` where no link is (a code span, a fence).
fn links(to: &str, path: &str) -> String {
    format!(
        "See [[{to}]], [[{to}|the plan]], [[{to}#Heading]], [[{to}#^block]] and ![[{to}]]; [rel]({path}), not `[[Plan]]` or\n```\n[[Plan]]\n```\n"
    )
}

/// A board with a file card of `Plan.md`, a text card of `links` to it, and what the app does not know of.
fn links_board() -> String {
    serde_json::json!({
        "nodes": [
            {"type": "file", "id": "1", "file": "Plan.md", "x": 0, "y": 0, "width": 70, "height": 80, "plugin": {"pin": true}},
            {"type": "text", "id": "2", "text": links("Plan", "Plan.md"), "x": 0, "y": 100, "width": 70, "height": 80, "styleAttributes": {"border": "[[Plan]]"}},
            {"type": "widget", "id": "3", "text": "[[Plan]]", "x": 0, "y": 200, "width": 70, "height": 80}
        ],
        "edges": [{"id": "e", "fromNode": "1", "toNode": "2", "label": "[[Plan]]", "toEnd": "arrow"}],
        "extension": {"title": "[[Plan]]"}
    })
    .to_string()
}

/// The canvas `name` is `links_board` with its file card showing `file` and its text card
/// saying `text`, and nothing else of it another than it was.
fn assert_links(dir: &Dir, name: &str, file: &str, text: &str) {
    let mut want: serde_json::Value = serde_json::from_str(&links_board()).unwrap();
    want["nodes"][0]["file"] = file.into();
    want["nodes"][1]["text"] = text.into();
    assert_eq!(board(dir, name), want, "{name}");
}

/// Two notes are named `Plan`, and both boards link to the one at the top.
fn links_files(boards: &[&'static str]) -> Vec<(&'static str, String)> {
    let mut files: Vec<(&str, String)> = [
        ("Welcome.md", "w"),
        ("Plan.md", "# Heading\nplan ^block"),
        ("Archive/Plan.md", "another plan"),
        ("Other.md", "other"),
        ("Work/W.md", "w"),
    ]
    .map(|(f, t)| (f, t.to_string()))
    .into();
    files.extend(boards.iter().map(|b| (*b, links_board())));
    files
}

fn links_app(name: &str, boards: &[&'static str]) -> (Dir, App) {
    let files = links_files(boards);
    let (d, mut app) = app(
        name,
        &files
            .iter()
            .map(|(f, t)| (*f, t.as_str()))
            .collect::<Vec<_>>(),
        100,
        30,
    );
    assert_eq!(app.core.vault.resolve("Plan"), Some("Plan.md".into()));
    if boards.contains(&"Open.canvas") {
        app.run(Command::Open {
            rel: "Open.canvas".into(),
            new_tab: false,
        });
    }
    (d, app)
}

/// What the first link of the text card of the canvas `name` opens, by the vault's own reading.
fn opens(dir: &Dir, app: &App, name: &str) -> Option<std::path::PathBuf> {
    let text = board(dir, name)["nodes"][1]["text"]
        .as_str()
        .unwrap()
        .to_string();
    app.core
        .vault
        .resolve(&notes_core::md::wikilinks(&text)[0].0)
}

/// The links in a text card follow a rename as the links of a note do, in an open canvas and
/// in a closed one: an alias, a heading, a block and an embed stay what they are, a Markdown
/// link follows, and what stands in code is no link. Before, the card kept `[[Plan]]`, which
/// then meant the other note of that name.
#[test]
fn a_rename_is_followed_by_the_links_of_text_cards() {
    let (d, mut app) = links_app("cards-links-rename", &["Open.canvas", "Closed.canvas"]);
    app.run(Command::Rename {
        rel: "Plan.md".into(),
        name: "Road".into(),
    });
    assert_eq!(
        app.core.vault.resolve("Plan"),
        Some("Archive/Plan.md".into())
    );
    for name in ["Open.canvas", "Closed.canvas"] {
        assert_links(&d, name, "Road.md", &links("Road", "Road.md"));
        assert_eq!(opens(&d, &app, name), Some("Road.md".into()), "{name}");
    }
    assert!(held(&app, "Open.canvas") && !held(&app, "Closed.canvas"));
    assert!(
        app.core.vault.dirty().is_empty() && app.msg.is_none(),
        "{:?}",
        app.msg.as_ref().map(|m| &m.text)
    );
}

/// A note moved into a folder, with another note of its name elsewhere: the links of the text
/// cards are written so that they still open it.
#[test]
fn a_move_is_followed_by_the_links_of_text_cards_to_the_note_that_was_meant() {
    let (d, mut app) = links_app("cards-links-move", &["Open.canvas", "Closed.canvas"]);
    app.run(Command::Move {
        from: "Plan.md".into(),
        to_folder: "Work".into(),
    });
    for name in ["Open.canvas", "Closed.canvas"] {
        assert_links(
            &d,
            name,
            "Work/Plan.md",
            &links("Work/Plan", "Work/Plan.md"),
        );
        assert_eq!(opens(&d, &app, name), Some("Work/Plan.md".into()), "{name}");
    }
    assert!(
        app.core.vault.dirty().is_empty() && app.msg.is_none(),
        "{:?}",
        app.msg.as_ref().map(|m| &m.text)
    );
}

/// A folder moved with its canvases in it: a Markdown link of a text card is read from where
/// the canvas was and written from where it is now, as that of a note that moved along.
#[test]
fn a_folder_move_is_followed_by_the_relative_links_of_the_text_cards_in_it() {
    let card = |text: &str, file: &str| serde_json::json!({"nodes": [{"type": "text", "id": "1", "text": text, "x": 0, "y": 0, "width": 70, "height": 80}, {"type": "file", "id": "2", "file": file, "x": 0, "y": 100, "width": 70, "height": 80}], "edges": []});
    let text =
        "[up](../Plan.md), [near](Near.md), [[Near]], [[Boards/Near|n]] and `[up](../Plan.md)`";
    let b = card(text, "Boards/Near.md").to_string();
    let files = [
        ("Welcome.md", "w"),
        ("Plan.md", "plan"),
        ("Boards/Near.md", "near"),
        ("Deep/D.md", "d"),
        ("Boards/Open.canvas", &b),
        ("Boards/Closed.canvas", &b),
    ];
    let (d, mut app) = app("cards-links-folder", &files, 100, 30);
    app.run(Command::Open {
        rel: "Boards/Open.canvas".into(),
        new_tab: false,
    });
    app.run(Command::Move {
        from: "Boards".into(),
        to_folder: "Deep".into(),
    });
    let want = card(
        "[up](../../Plan.md), [near](Near.md), [[Near]], [[Deep/Boards/Near|n]] and `[up](../Plan.md)`",
        "Deep/Boards/Near.md",
    );
    for name in ["Deep/Boards/Open.canvas", "Deep/Boards/Closed.canvas"] {
        assert_eq!(board(&d, name), want, "{name}");
    }
    assert!(
        d.vault().join("Deep/Boards/../../Plan.md").is_file()
            && app.core.vault.resolve("Deep/Boards/Near") == Some("Deep/Boards/Near.md".into())
    );
    assert!(
        app.core.vault.dirty().is_empty() && app.msg.is_none(),
        "{:?}",
        app.msg.as_ref().map(|m| &m.text)
    );
}

/// The links of the text cards that opened the source of a merge open its target from then on.
#[test]
fn a_merge_is_followed_by_the_links_of_text_cards() {
    let (d, mut app) = links_app("cards-links-merge", &["Open.canvas", "Closed.canvas"]);
    app.run(Command::Open {
        rel: "Plan.md".into(),
        new_tab: true,
    });
    app.run(Command::MergeInto("Other.md".into()));
    for name in ["Open.canvas", "Closed.canvas"] {
        assert_links(&d, name, "Other.md", &links("Other", "Other.md"));
        assert_eq!(opens(&d, &app, name), Some("Other.md".into()), "{name}");
    }
}
