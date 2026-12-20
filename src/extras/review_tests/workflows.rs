use super::*;

#[test]
fn live_editor_preserves_external_text_through_rescan_typing_and_save() {
    live_rescan("old paragraph", "outside paragraph", 0, 0);
}

#[test]
fn live_editor_follows_a_moved_block_through_rescan_typing_and_save() {
    live_rescan("first\n\nactive", "inserted\n\nfirst\n\nactive", 2, 4);
}

fn live_rescan(before: &str, after: &str, start: usize, edited_line: usize) {
    let (vault, mut app) = Vault::open(
        &format!("live-rescan-{start}"),
        &[("A.md", before.as_bytes())],
    );
    let rel = PathBuf::from("A.md");
    let ctx = egui::Context::default();
    app.apply(Act::StartEdit(rel.clone(), start, 1), &ctx);
    for frame in 0..6 {
        if frame == 3 {
            fs::write(vault.0.join(&rel), after).unwrap();
            fs::write(vault.0.join("sibling.md"), "new file").unwrap();
            app.rescan();
        }
        let mut input = egui::RawInput {
            focused: true,
            ..Default::default()
        };
        if frame == 4 {
            input.events.push(egui::Event::Text("!".into()));
        }
        live_frame(&mut app, &ctx, &vault.0, &rel, input);
    }
    app.flush();
    let disk = fs::read_to_string(vault.0.join(&rel)).unwrap();
    assert_eq!(disk.replace('!', ""), after);
    assert!(
        disk.lines().nth(edited_line).unwrap().contains('!'),
        "{disk}"
    );
    assert_eq!(disk.matches('!').count(), 1);
    assert_eq!(app.core.vault.note(&rel).unwrap().text, disk);
    assert!(app.core.vault.conflicts().is_empty());
}

#[test]
fn vault_scan_accepts_unicode_text_alongside_dates() {
    let source = "---\ncity: 日本語日本語\nemoji: 123456789😀 across the boundary\nwhen: 2026-11-27T12:34\n---\nbody";
    let (vault, mut app) = Vault::open(
        "unicode-scan",
        &[("A.md", b"first"), ("Z.md", source.as_bytes())],
    );
    app.rescan();
    let rel = Path::new("Z.md");
    app.open(rel.into(), false);
    let text = &app.core.vault.note(rel).unwrap().text;
    let (properties, _) = props::parse(text).unwrap();
    let kinds: Vec<_> = properties.iter().map(props::kind).collect();
    assert!(kinds == [props::Kind::Text, props::Kind::Text, props::Kind::DateTime]);
    assert_eq!(fs::read_to_string(vault.0.join(rel)).unwrap(), source);
}

fn base_edit(app: &mut App, value: &str) {
    app.base_outs(
        vec![bases::ui::Out::SetProp(
            "A.md".into(),
            "status".into(),
            Some(value.into()),
        )],
        None,
        &mut vec![],
    );
}

#[test]
fn base_edit_of_quoted_key_never_duplicates_the_key() {
    for key in ["\"status\"", "'status'"] {
        let source = format!("---\n{key}: open\nother: keep\n---\nbody");
        let (vault, mut app) = Vault::open("quoted-base-key", &[("A.md", source.as_bytes())]);
        base_edit(&mut app, "done");
        let disk = fs::read_to_string(vault.0.join("A.md")).unwrap();
        if disk == source {
            continue;
        } // A read-only key may also decline the edit.
        let yaml = disk
            .strip_prefix("---\n")
            .unwrap()
            .strip_suffix("\n---\nbody")
            .unwrap();
        let doc = yaml_rust2::YamlLoader::load_from_str(yaml).unwrap();
        assert_eq!(doc[0].as_hash().unwrap().len(), 2);
        assert_eq!(doc[0]["status"].as_str(), Some("done"));
        assert_eq!(doc[0]["other"].as_str(), Some("keep"));
    }
}

#[test]
fn base_edits_preserve_unsupported_front_matter_verbatim() {
    for front in ["[one, two]", "not a mapping", "broken: [unclosed"] {
        let source = format!("---\n{front}\n---\nbody\n");
        let (vault, mut app) = Vault::open("raw-base", &[("A.md", source.as_bytes())]);
        base_edit(&mut app, "done");
        app.rescan();
        assert_eq!(app.core.vault.note(Path::new("A.md")).unwrap().text, source);
        assert_eq!(fs::read(vault.0.join("A.md")).unwrap(), source.as_bytes());
    }
}

#[test]
fn failed_merge_can_be_retried_exactly_once() {
    let (vault, mut app) = Vault::open(
        "merge-retry",
        &[
            ("Source.md", b"unique body"),
            ("Target.md", b"original"),
            ("Links.md", b"see [[Source]]"),
            (".trash", b"obstruction"),
        ],
    );
    let read = |name: &str| fs::read_to_string(vault.0.join(name)).unwrap();
    let merge = |app: &mut App| {
        app.open("Source.md".into(), false);
        app.merge_into("Target.md".into());
    };
    merge(&mut app);
    let after_failure = (read("Target.md"), read("Links.md"));
    assert_eq!(read("Source.md"), "unique body");
    assert!(app.error.is_some());
    fs::remove_file(vault.0.join(".trash")).unwrap();
    merge(&mut app);
    assert_eq!(read("Target.md"), "original\n\nunique body");
    assert_eq!(read(".trash/Source.md"), "unique body");
    assert!(!vault.0.join("Source.md").exists());
    assert_eq!(
        app.core
            .vault
            .resolve(&md::wikilinks(&read("Links.md"))[0].0),
        Some("Target.md".into())
    );
    assert_eq!(after_failure, ("original".into(), "see [[Source]]".into()));
}

#[test]
fn source_alias_links_follow_a_merge_after_reopen() {
    let (vault, mut app) = Vault::open(
        "alias-merge",
        &[
            ("Source.md", b"---\naliases: [Former]\n---\n# Heading"),
            ("Target.md", b"---\naliases: [Current]\n---\ndestination"),
            (
                "Links.md",
                b"[[Former#Heading|shown]] and [[Current]] and [[Other]]",
            ),
            ("Other.md", b"unrelated"),
        ],
    );
    app.open("Source.md".into(), false);
    app.merge_into("Target.md".into());
    let mut fresh = App::new();
    assert!(fresh.open_vault(vault.0.clone()));
    let text = &fresh.core.vault.note(Path::new("Links.md")).unwrap().text;
    assert!(text.contains("#Heading|shown]]"));
    let targets: Vec<_> = md::wikilinks(text)
        .iter()
        .map(|(t, _)| fresh.core.vault.resolve(t))
        .collect();
    assert_eq!(
        targets,
        [
            Some("Target.md".into()),
            Some("Target.md".into()),
            Some("Other.md".into())
        ]
    );
    assert!(
        fresh
            .core
            .vault
            .note(Path::new("Target.md"))
            .unwrap()
            .text
            .contains("# Heading")
    );
}

#[test]
fn extracted_selection_links_to_the_new_file_even_with_a_name_collision() {
    use egui::text::{CCursor, CCursorRange};
    let (vault, mut app) = Vault::open("extract-path", &[("Heading.md", b"unrelated")]);
    fs::create_dir(vault.0.join("Sub")).unwrap();
    let rel = PathBuf::from("Sub/Source.md");
    fs::write(vault.0.join(&rel), "before Heading after").unwrap();
    app.rescan();
    app.open(rel.clone(), false);
    app.core.ws.tabs[app.core.ws.active].mode = Mode::Source;
    let ctx = egui::Context::default();
    let mut state = egui::text_edit::TextEditState::default();
    state
        .cursor
        .set_char_range(Some(CCursorRange::two(CCursor::new(7), CCursor::new(14))));
    let id = app.editor_id(&ctx, "src", &rel);
    state.store(&ctx, id);
    app.extract_selection(&ctx);
    let source = fs::read_to_string(vault.0.join(rel)).unwrap();
    assert!(source.starts_with("before [[") && source.ends_with("]] after"));
    assert_eq!(
        fs::read_to_string(vault.0.join("Sub/Heading.md")).unwrap(),
        "Heading"
    );
    assert_eq!(
        fs::read_to_string(vault.0.join("Heading.md")).unwrap(),
        "unrelated"
    );
    assert_eq!(
        app.core.vault.resolve(&md::wikilinks(&source)[0].0),
        Some("Sub/Heading.md".into())
    );
}

/// Extract the bytes `sel` of the note `rel` (made here, with what stands in `files` already),
/// and say where the selection went: the link written into the source, and the note it means
/// in the app that did it and in one that opens the vault anew.
fn extract(
    name: &str,
    files: &[(&str, &[u8])],
    rel: &str,
    source: &str,
    sel: std::ops::Range<usize>,
) -> (Vault, App, String, PathBuf) {
    use egui::text::{CCursor, CCursorRange};
    let (vault, mut app) = Vault::open(name, files);
    let rel = PathBuf::from(rel);
    fs::create_dir_all(vault.0.join(&rel).parent().unwrap()).unwrap();
    fs::write(vault.0.join(&rel), source).unwrap();
    app.rescan();
    app.open(rel.clone(), false);
    app.core.ws.tabs[app.core.ws.active].mode = Mode::Source;
    let ctx = egui::Context::default();
    let mut state = egui::text_edit::TextEditState::default();
    state.cursor.set_char_range(Some(CCursorRange::two(
        CCursor::new(source[..sel.start].chars().count()),
        CCursor::new(source[..sel.end].chars().count()),
    )));
    state.store(&ctx, app.editor_id(&ctx, "src", &rel));
    app.extract_selection(&ctx);
    let after = fs::read_to_string(vault.0.join(&rel)).unwrap();
    assert_eq!(after, app.core.vault.note(&rel).unwrap().text);
    let links = md::wikilinks(&after);
    assert_eq!(links.len(), 1, "{after:?}");
    assert_eq!(
        after,
        format!(
            "{}[[{}]]{}",
            &source[..sel.start],
            links[0].0,
            &source[sel.end..]
        )
    );
    let made = app
        .core
        .vault
        .resolve(&links[0].0)
        .expect("the link leads to a note");
    assert!(
        app.core.vault.note(&made).is_some(),
        "the new note is listed"
    );
    assert_eq!(
        fs::read_to_string(vault.0.join(&made)).unwrap(),
        &source[sel]
    );
    let mut fresh = App::new();
    assert!(fresh.open_vault(vault.0.clone()));
    assert_eq!(
        fresh.core.vault.resolve(&links[0].0),
        Some(made.clone()),
        "after the vault is opened again"
    );
    assert!(fresh.core.vault.note(&made).is_some());
    (vault, app, links[0].0.clone(), made)
}

#[test]
fn extracted_selection_named_like_a_hidden_file_stays_visible() {
    let (_vault, _app, link, made) = extract(
        "extract-dot",
        &[],
        "Source.md",
        "keep\n.env settings\nA=1\nend",
        5..22,
    );
    assert_eq!(
        (link.as_str(), made),
        ("env settings", PathBuf::from("env settings.md"))
    );
    let text = "pré\n.env settings\nA=1\nfin";
    let (_, _, _, made) = extract(
        "extract-newlines",
        &[],
        "Source.md",
        text,
        text.find('\n').unwrap()..text.find("fin").unwrap(),
    );
    assert_eq!(made, PathBuf::from("env settings.md"));
    // nothing but dots and blanks is no name
    let (_vault, _app, link, made) = extract("extract-dots", &[], "Source.md", "a ... b", 2..5);
    assert_eq!(
        (link.as_str(), made),
        ("Untitled", PathBuf::from("Untitled.md"))
    );
}

#[test]
fn extracted_selection_link_reads_back_as_the_new_note_where_its_name_does_not() {
    // the name ends in ".md": a link of that name means the note "notes" at the top
    let (vault, _app, link, made) = extract(
        "extract-md",
        &[("notes.md", b"other")],
        "Source.md",
        "see notes.md here",
        4..12,
    );
    assert_eq!(
        (link.as_str(), made),
        ("/notes.md.md", PathBuf::from("notes.md.md"))
    );
    assert_eq!(fs::read(vault.0.join("notes.md")).unwrap(), b"other");
    // a note of the name at the top, the new one in a folder whose name ends a link's target
    let (vault, _app, link, made) = extract(
        "extract-hash",
        &[("Heading.md", b"unrelated")],
        "a#b/Source.md",
        "before Heading after",
        7..14,
    );
    assert_eq!(
        (link.as_str(), made),
        ("/a%23b/Heading.md", PathBuf::from("a#b/Heading.md"))
    );
    assert_eq!(fs::read(vault.0.join("Heading.md")).unwrap(), b"unrelated");
    // the name is taken in the folder itself: the next free one, and no other note's
    let (vault, _app, link, made) = extract(
        "extract-taken",
        &[("Heading.md", b"unrelated")],
        "Source.md",
        "before Heading after",
        7..14,
    );
    assert_eq!(
        (link.as_str(), made),
        ("Heading 1", PathBuf::from("Heading 1.md"))
    );
    assert_eq!(fs::read(vault.0.join("Heading.md")).unwrap(), b"unrelated");
}

#[test]
fn extracted_selection_stays_in_a_source_that_changed_on_disk() {
    BEFORE_NEW_FILE.set(Some(|new| {
        fs::write(
            new.with_file_name("Source.md"),
            "changed elsewhere, and longer",
        )
        .unwrap()
    }));
    use egui::text::{CCursor, CCursorRange};
    let (vault, mut app) =
        Vault::open("extract-changed", &[("Source.md", b"before Heading after")]);
    let rel = PathBuf::from("Source.md");
    app.open(rel.clone(), false);
    app.core.ws.tabs[app.core.ws.active].mode = Mode::Source;
    let ctx = egui::Context::default();
    let mut state = egui::text_edit::TextEditState::default();
    state
        .cursor
        .set_char_range(Some(CCursorRange::two(CCursor::new(7), CCursor::new(14))));
    state.store(&ctx, app.editor_id(&ctx, "src", &rel));
    app.extract_selection(&ctx);
    BEFORE_NEW_FILE.set(None);
    assert_eq!(
        fs::read_to_string(vault.0.join("Source.md")).unwrap(),
        "changed elsewhere, and longer"
    );
    assert_eq!(
        fs::read_to_string(vault.0.join("Heading.md")).unwrap(),
        "Heading"
    );
    assert!(app.error.is_some());
}

#[test]
fn extracting_keeps_the_source_when_the_new_file_changes_during_rescan() {
    use egui::text::{CCursor, CCursorRange};
    let (v, mut app) = Vault::open("extract-swapped", &[("Source.md", b"original")]);
    let rel = Path::new("Source.md");
    let ctx = egui::Context::default();
    app.open(rel.into(), false);
    app.core.ws.tabs[app.core.ws.active].mode = Mode::Source;
    app.set_text(rel, "hello world".into());
    let mut state = egui::text_edit::TextEditState::default();
    state
        .cursor
        .set_char_range(Some(CCursorRange::two(CCursor::new(0), CCursor::new(5))));
    state.store(&ctx, app.editor_id(&ctx, "src", rel));
    BEFORE_VAULT_WRITE.set(Some(|at| {
        fs::write(at.with_file_name("hello.md"), "outside edit").unwrap()
    }));
    app.extract_selection(&ctx);
    BEFORE_VAULT_WRITE.set(None);
    assert_eq!(fs::read_to_string(v.0.join(rel)).unwrap(), "hello world");
    assert_eq!(
        fs::read_to_string(v.0.join("hello.md")).unwrap(),
        "outside edit"
    );
    assert!(app.error.is_some());
}

#[test]
fn tags_in_headings_are_indexed_and_the_front_matter_is_read_once() {
    let text = "---\ntags: [yaml]\naliases: [Other]\n---\n# Plan #work\n\ntext #body\n\n```\n# code #not\n```\n## Next #work #sub/tag";
    let (_vault, mut app) = Vault::open(
        "heading-tags",
        &[("Note.md", text.as_bytes()), ("B.md", b"# Plain #only")],
    );
    let rel = Path::new("Note.md");
    let n = app.core.vault.note(rel).unwrap().clone();
    assert_eq!(n.tags, ["#yaml", "#work", "#body", "#sub/tag"]);
    assert_eq!(
        n.headings,
        [
            (1, "Plan #work".to_string(), 4),
            (2, "Next #work #sub/tag".to_string(), 11)
        ]
    );
    assert_eq!(n.aliases, ["Other"]);
    assert_eq!(
        app.core.vault.note(Path::new("B.md")).unwrap().tags,
        ["#only"]
    );
    // the row a base shows has them
    assert_eq!(
        app.core
            .vault
            .base_index()
            .rows
            .iter()
            .find(|r| r.rel == rel)
            .unwrap()
            .tags,
        n.tags
    );

    // one reading of the front matter for each reading of a note: made, opened with the vault, edited
    let parses = |f: &mut dyn FnMut()| {
        let before = YAML_PARSES.get();
        f();
        YAML_PARSES.get() - before
    };
    assert_eq!(parses(&mut || drop(Note::new(rel.into(), text.into()))), 1);
    let mut again = n.clone();
    assert_eq!(parses(&mut || _ = again.reparse()), 1);
    let mut fresh = App::new();
    assert_eq!(
        parses(&mut || assert!(fresh.open_vault(app.core.vault.root.clone().unwrap()))),
        2,
        "two notes"
    );
    assert_eq!(
        parses(&mut || app.set_text(rel, text.replace("#body", "#edited"))),
        1
    );
    assert_eq!(
        app.core.vault.note(rel).unwrap().tags,
        ["#yaml", "#work", "#edited", "#sub/tag"]
    );
}

#[test]
fn canvas_file_cards_follow_moves_in_open_and_closed_boards() {
    let board = br#"{"extra":"keep","nodes":[{"id":"n","type":"file","file":"Old/Note.md","x":0,"y":0,"width":80,"height":80},{"id":"u","type":"file","file":"Note.md","x":0,"y":0,"width":80,"height":80}]}"#;
    let (vault, mut app) = Vault::open(
        "canvas-cards",
        &[
            ("Open.canvas", board),
            ("Closed.canvas", board),
            ("Note.md", b"unrelated"),
        ],
    );
    fs::create_dir(vault.0.join("Old")).unwrap();
    fs::write(vault.0.join("Old/Note.md"), "moved").unwrap();
    app.rescan();
    app.open("Open.canvas".into(), false);
    app.relocate(Path::new("Old"), Path::new("New"));
    app.rename("New/Note.md".into(), "Final".into());
    let check = |doc: &canvas::Doc| {
        assert_eq!(
            doc.nodes
                .iter()
                .map(|n| n.file.as_deref())
                .collect::<Vec<_>>(),
            [Some("New/Final.md"), Some("Note.md")]
        );
        assert_eq!(doc.extra["extra"], "keep");
    };
    assert_eq!(
        fs::read_to_string(vault.0.join("New/Final.md")).unwrap(),
        "moved"
    );
    for file in ["Open.canvas", "Closed.canvas"] {
        check(&serde_json::from_slice(&fs::read(vault.0.join(file)).unwrap()).unwrap());
    }
    check(&app.canvases[Path::new("Open.canvas")].doc);
}

#[test]
fn switching_vaults_isolates_panes_windows_and_navigation() {
    let (first, mut app) = Vault::open(
        "layout-first",
        &[("Shared.md", b"old vault"), ("Private.md", b"private")],
    );
    let (next, _) = Vault::open(
        "layout-next",
        &[
            ("Dashboard.md", b"start here"),
            ("Shared.md", b"other vault"),
        ],
    );
    app.open("Private.md".into(), false);
    app.open("Shared.md".into(), true);
    app.pop_out();
    app.open("Shared.md".into(), false);
    app.split(false);
    assert!(app.switch_vault(next.0.clone()));
    app.focus_pane(0);
    if let Some(rel) = app.current() {
        app.set_text(&rel, "typed after switching".into());
        app.flush();
    }
    assert_eq!(fs::read(next.0.join("Shared.md")).unwrap(), b"other vault");
    assert_eq!(fs::read(first.0.join("Shared.md")).unwrap(), b"old vault");
    let mut inherited = vec![];
    app.each_tab(&mut |tab| {
        if let Tab::Note(p) = tab
            && (p == Path::new("Private.md") || p == Path::new("Shared.md"))
        {
            inherited.push(p.clone());
        }
    });
    assert!(
        inherited.is_empty(),
        "old vault tabs or history in the new session: {inherited:?}"
    );
}

#[test]
fn merge_retry_after_final_trash_move_fails_preserves_preexisting_identical_text() {
    let (vault, mut app) = Vault::open(
        "merge-late-retry",
        &[
            ("S.md", b"same"),
            ("T.md", b"same"),
            ("Refs.md", b"[[S|source]]"),
        ],
    );
    fs::create_dir(vault.0.join(".trash")).unwrap();
    app.open("S.md".into(), false);
    // Occupy the selected destination after its availability check. The real rename now fails.
    BEFORE_TRASH_MOVE.set(Some(|dest| fs::create_dir(dest).unwrap()));
    app.merge_into("T.md".into());
    assert!(vault.0.join(".trash/S.md").is_dir());
    if vault.0.join("S.md").is_file() {
        assert!(app.error.is_some());
        assert_eq!(fs::read(vault.0.join("T.md")).unwrap(), b"same");
        app.open("S.md".into(), false);
        app.merge_into("T.md".into());
    }
    assert_eq!(
        fs::read_to_string(vault.0.join("T.md")).unwrap(),
        "same\n\nsame"
    );
    assert!(vault.0.join(".trash/S.md").is_dir());
    assert_eq!(fs::read(vault.0.join(".trash/1 S.md")).unwrap(), b"same");
    let refs = fs::read_to_string(vault.0.join("Refs.md")).unwrap();
    assert!(refs.ends_with("|source]]"));
    assert_eq!(
        app.core.vault.resolve(&md::wikilinks(&refs)[0].0),
        Some("T.md".into())
    );
}

/// Run `f` with the clock at `local` (an RFC 9557 time), the way every "now" in the app reads it.
fn at_time(local: &str, f: impl FnOnce()) {
    TEST_NOW.with(|n| *n.borrow_mut() = Some(local.parse().unwrap()));
    f();
    TEST_NOW.with(|n| *n.borrow_mut() = None);
}

#[test]
fn current_time_is_the_local_one_on_both_sides_of_the_utc_day() {
    // (local now, its date, time and unique id): UTC is a day behind in the first, a day ahead in the second
    let cases = [
        (
            "2026-03-01T00:30:00+02:00[+02:00]",
            "2026-03-01",
            "00:30",
            "202603010030",
        ),
        (
            "2026-12-31T23:45:00-05:00[-05:00]",
            "2026-12-31",
            "23:45",
            "202612312345",
        ),
    ];
    for (i, (local, date, time, id)) in cases.into_iter().enumerate() {
        let template = b"{{title}} {{date}} {{time}}";
        let (vault, mut app) = Vault::open(&format!("local-day-{i}"), &[("T.md", template)]);
        let ctx = egui::Context::default();
        at_time(local, || {
            assert_eq!(date_time(), (date.to_string(), time.to_string()));

            app.apply(Act::Daily, &ctx);
            assert!(
                vault.0.join(format!("{date}.md")).exists(),
                "daily note of the local day, {local}"
            );
            assert_eq!(app.current(), Some(PathBuf::from(format!("{date}.md"))));

            app.apply(Act::InsertTemplate("T.md".into()), &ctx);
            assert_eq!(
                app.core
                    .vault
                    .note(Path::new(&format!("{date}.md")))
                    .unwrap()
                    .text,
                format!("\n{date} {date} {time}"),
                "template in the new, empty daily note"
            );

            app.unique_note();
            assert!(
                vault.0.join(format!("{id}.md")).exists(),
                "unique note, {local}"
            );

            let slash = |name: &str| match complete::slash_commands()
                .into_iter()
                .find(|(n, _)| *n == name)
            {
                Some((_, complete::EditOp::Insert(s))) => s,
                other => panic!("{other:?}"),
            };
            assert_eq!(
                (slash("Today's date"), slash("Current time")),
                (date.to_string(), time.to_string())
            );

            for (menu, want) in [("ins_date", date), ("ins_time", time)] {
                app.menu_command(menu, &ctx, &mut vec![]);
                assert!(
                    matches!(&app.edit_op, Some(complete::EditOp::Insert(s)) if s == want),
                    "{menu}: {:?}",
                    app.edit_op
                );
            }

            // the type menu's defaults, as they are written to the note
            let out = props::replace(
                "---\nd: x\nt: x\n---\n",
                &props::retyped(
                    "---\nd: x\nt: x\n---\n",
                    &[props::Kind::Date, props::Kind::DateTime],
                ),
            );
            assert_eq!(out, format!("---\nd: {date}\nt: {date}T{time}\n---\n"));
        });
    }
}

/// The offset is the one of the instant asked about: no value from before a DST change survives it.
#[test]
fn local_time_follows_a_dst_change_while_running() {
    let Ok(tz) = jiff::tz::TimeZone::get("Europe/Berlin") else {
        return;
    }; // no time zone database here
    let before: jiff::Timestamp = "2026-03-29T00:59:00Z".parse().unwrap();
    for (minutes, want) in [(0, "01:59"), (2, "03:01")] {
        let z = (before + jiff::Span::new().minutes(minutes)).to_zoned(tz.clone());
        TEST_NOW.with(|n| *n.borrow_mut() = Some(z));
        assert_eq!(date_time(), ("2026-03-29".to_string(), want.to_string()));
    }
    TEST_NOW.with(|n| *n.borrow_mut() = None);
}

#[test]
fn type_changes_survive_writing_and_reading_back() {
    use props::Kind;
    // short and long non-ASCII text: byte 10 is inside a character in the long ones
    for text in [
        "ä",
        "ääääääää",
        "2026-01-0é 12:00x",
        "日本語のテキスト、日付ではない",
        "\"quoted ünïcode text\"",
    ] {
        let src = format!("---\nk: {text}\n---\n");
        at_time("2026-03-01T00:30:00+02:00[+02:00]", || {
            let out = props::replace(&src, &props::retyped(&src, &[Kind::DateTime]));
            assert_eq!(out, "---\nk: 2026-03-01T00:30\n---\n", "{text}");
        });
    }
    // a date and time stays the one it is
    let src = "---\nk: 2024-05-06T07:08\n---\n";
    assert_eq!(
        props::replace(src, &props::retyped(src, &[Kind::DateTime])),
        src
    );

    // to Text: the value keeps its characters and is text when read back, by us and by YAML
    for (value, from) in [
        ("5", Kind::Number),
        ("-4.5", Kind::Number),
        ("true", Kind::Bool),
        ("2024-05-06", Kind::Date),
        ("2024-05-06T07:08", Kind::DateTime),
    ] {
        let src = format!("---\nk: {value}\n---\n");
        let (ps, _) = props::parse(&src).unwrap();
        assert!(props::kind(&ps[0]) == from, "{value}");
        let out = props::replace(&src, &props::retyped(&src, &[Kind::Text]));
        let (ps, _) = props::parse(&out).unwrap();
        assert!(props::kind(&ps[0]) == Kind::Text, "{out}");
        assert_eq!(ps[0].val, props::Val::Text(value.into(), true), "{out}");
        let yaml = yaml_rust2::YamlLoader::load_from_str(
            out.strip_prefix("---\n")
                .unwrap()
                .split_once("\n---")
                .unwrap()
                .0,
        )
        .unwrap();
        assert_eq!(yaml[0]["k"].as_str(), Some(value), "{out}");
        // and back again
        let back = props::replace(&out, &props::retyped(&out, &[from]));
        assert_eq!(back, src);
    }
    // text that is text anyway gets no quotes it does not need
    let src = "---\nk: [a, b]\n---\n";
    assert_eq!(
        props::replace(src, &props::retyped(src, &[Kind::Text])),
        "---\nk: a, b\n---\n"
    );
}

/// Typing into a value the user made Text does not turn it back into a number.
#[test]
fn editing_a_value_converted_to_text_keeps_it_text() {
    let rel = Path::new("A.md");
    let src = "---\nn: 5\n---\nbody";
    let mut app = App::new();
    app.core.vault.notes_mut().push(Note::new(
        rel.into(),
        props::replace(src, &props::retyped(src, &[props::Kind::Text])),
    ));
    assert_eq!(
        app.core.vault.note(rel).unwrap().text,
        "---\nn: \"5\"\n---\nbody"
    );
    let ctx = egui::Context::default();
    let mut draw = |ui: &mut egui::Ui| {
        app.properties_ui(ui, rel, true, &md::pal(false), &mut vec![]);
    };
    assert!(click_label(&ctx, "5", &mut draw));
    frame(&ctx, vec![egui::Event::Text("7".into())], "", &mut draw);
    let text = app.core.vault.note(rel).unwrap().text.clone();
    let (ps, _) = props::parse(&text).unwrap();
    assert!(
        matches!(&ps[0].val, props::Val::Text(s, true) if s.len() == 2 && s.contains('7')),
        "the edit happened and kept the quotes: {text}"
    );
    assert!(props::kind(&ps[0]) == props::Kind::Text, "{text}");
}
