//! The Tags panel and the lines of the Backlinks panel are kept in the vault and brought up to
//! date with each change (PERFPLAN.md, steps 2.7 and 2.8): what they show is what counting the
//! tags of all notes, and finding the lines in each linking note, as they are now gives, after
//! every kind of change. The counts are in `frame_counts`.
use super::links_and_titles::Window;
use super::*;

/// The clock of the core's tick held still: no autosave in the middle of a test.
struct Still;

impl Still {
    fn new() -> Still {
        AUTOSAVE_NOW.set(Some(Instant::now()));
        Still
    }
}

impl Drop for Still {
    fn drop(&mut self) {
        AUTOSAVE_NOW.set(None);
    }
}

/// The texts the frame painted in the right sidebar, top to bottom (left to right in a row).
fn sidebar(w: &mut Window, app: &mut App) -> Vec<String> {
    w.run(app, vec![]);
    let mut seen = w.run(app, vec![]);
    seen.retain(|(_, r)| r.left() > 1600.0 - 300.0);
    seen.sort_by(|a, b| {
        (a.1.top().round(), a.1.left())
            .partial_cmp(&(b.1.top().round(), b.1.left()))
            .unwrap()
    });
    seen.into_iter().map(|(t, _)| t).collect()
}

/// What the Tags panel shows when the tags of all notes as they are now are counted: each tag
/// (lower case) and how many carry it.
fn counted(app: &App) -> Vec<String> {
    let mut counts: std::collections::BTreeMap<String, usize> = Default::default();
    for t in app.core.vault.notes().iter().flat_map(|n| &n.tags) {
        *counts.entry(t.to_lowercase()).or_default() += 1;
    }
    counts
        .into_iter()
        .flat_map(|(t, n)| [t, n.to_string()])
        .collect()
}

/// The tags as the first note that has each writes it, as all notes are now.
fn named(app: &App) -> Vec<String> {
    let mut seen: std::collections::BTreeMap<String, String> = Default::default();
    for t in app.core.vault.notes().iter().flat_map(|n| &n.tags) {
        seen.entry(t.to_lowercase()).or_insert(t.clone());
    }
    seen.into_values().collect()
}

/// What the Tags panel shows, and the names a tag completes to, follow every change of the
/// tags: an edit that adds a tag, one that takes one away, tags of the properties, a save, a
/// rename, a move and a trash of a note, files made and changed outside the app (read by a
/// rescan), the vault read again, another vault.
#[test]
fn the_tags_follow_every_change() {
    let _still = Still::new();
    let (vault, mut app) = Vault::open(
        "tags-changes",
        &[
            ("A.md", b"#Work #home"),
            ("B.md", b"---\ntags: [work]\n---\n#work again"),
            ("C.md", b"no tags"),
        ],
    );
    let (other, _) = Vault::open("tags-changes-other", &[("Z.md", b"#zeta")]);
    fs::create_dir(vault.0.join("Sub")).unwrap();
    app.rescan();
    app.open(PathBuf::from("C.md"), false);
    app.right = true;
    app.right_view = RightView::Tags;
    let mut w = Window::new();
    let check = |w: &mut Window, app: &mut App, what: &str| {
        assert_eq!(sidebar(w, app), counted(app), "{what}");
        assert_eq!(app.core.vault.tag_names(), named(app), "{what}");
    };
    check(&mut w, &mut app, "counted");
    app.set_text(Path::new("C.md"), "now #new".into());
    check(&mut w, &mut app, "a tag added");
    app.set_text(Path::new("A.md"), "#home alone".into());
    check(&mut w, &mut app, "a tag taken away");
    app.set_text(Path::new("A.md"), "#Home alone".into());
    assert_eq!(app.core.vault.tag_names()[0], "#Home");
    check(&mut w, &mut app, "a tag written in another case");
    app.set_text(
        Path::new("B.md"),
        "---\ntags: [work, Read]\n---\n#work again".into(),
    );
    check(&mut w, &mut app, "a tag of the properties");
    app.flush();
    check(&mut w, &mut app, "a save");
    app.rename(PathBuf::from("A.md"), "Renamed".into());
    assert!(app.core.vault.note(Path::new("Renamed.md")).is_some());
    check(&mut w, &mut app, "a rename");
    app.move_path(PathBuf::from("B.md"), PathBuf::from("Sub"));
    assert!(app.core.vault.note(Path::new("Sub/B.md")).is_some());
    check(&mut w, &mut app, "a move");
    app.trash(PathBuf::from("C.md"));
    assert!(!app.core.vault.tags().contains_key("#new"));
    check(&mut w, &mut app, "a note in the trash");
    fs::write(vault.0.join("Made.md"), "#outside").unwrap();
    fs::write(vault.0.join("Renamed.md"), "#changed outside").unwrap();
    app.rescan();
    assert!(app.core.vault.tags().contains_key("#outside"));
    check(&mut w, &mut app, "files made and changed outside");
    let scans = notes_core::test_hooks::VAULT_SCANS.get();
    app.rescan();
    check(&mut w, &mut app, "a rescan that finds nothing");
    assert_eq!(
        notes_core::test_hooks::VAULT_SCANS.get(),
        scans,
        "counted anew"
    );
    fs::write(vault.0.join("Made.md"), "#again").unwrap();
    app.core_call(|c, d| ((), c.reread(d)), None);
    assert!(app.core.vault.tags().contains_key("#again"));
    check(&mut w, &mut app, "the vault read again");
    app.open_vault(other.0.clone());
    *app.core.vault.watch_mut() = None;
    app.right_view = RightView::Tags;
    check(&mut w, &mut app, "another vault");
    assert_eq!(counted(&app), ["#zeta", "1"]);
}

/// The lines of `from` that link to `to`, found anew: what `Vault::link_lines` found before
/// step 2.8.
fn found<'a>(app: &App, from: &'a notes_core::note::Note, to: &Path) -> Vec<&'a str> {
    let ix = app.core.vault.link_index();
    notes_core::md::link_lines(&from.text, &|t, url| {
        if url {
            ix.resolve_url(&from.rel, t)
        } else {
            ix.resolve(t)
        }
        .as_deref()
            == Some(to)
    })
}

/// What the Backlinks panel shows of the linked mentions when the lines of each linking note
/// are found anew: the panel's texts from its heading to the unlinked mentions.
fn linked(app: &App) -> Vec<String> {
    let v = &app.core.vault;
    let Tab::Note(to) = app.tab() else {
        panic!("no note shown")
    };
    let back = v.backlinks(&to);
    let mut shown = vec![format!("Linked mentions  {}", back.len())];
    for n in back {
        shown.push(n.name.clone());
        for l in found(app, n, &to).into_iter().take(2) {
            shown.push(l.trim().chars().take(140).collect());
        }
    }
    shown
}

/// The texts of the Backlinks panel from its heading to the unlinked mentions.
fn lines_shown(w: &mut Window, app: &mut App) -> Vec<String> {
    let mut shown = sidebar(w, app);
    let from = shown.iter().position(|t| t.starts_with("Linked mentions"));
    shown.drain(..from.expect("the linked mentions are shown"));
    let to = shown
        .iter()
        .position(|t| t.starts_with("Unlinked mentions"));
    shown.truncate(to.expect("the unlinked mentions are shown"));
    shown
}

/// The lines that link, in the Backlinks panel, follow every change that makes them other ones:
/// an edit of a linking note, an edit of the note shown, an alias of it given (a note that
/// links to it by that name, unchanged itself, links to it now), a save, the note shown
/// renamed, a linking note renamed and moved to the trash, files made and changed outside the
/// app (read by a rescan), the vault read again, another vault. "Backlinks in document" is on
/// meanwhile: both ask for the lines of the note shown.
#[test]
fn the_lines_that_link_follow_every_change() {
    let _still = Still::new();
    let (vault, mut app) = Vault::open(
        "lines-changes",
        &[
            ("Hub.md", b"# Hub\n"),
            ("A.md", b"first line\nto [[Hub]] here\n"),
            ("B.md", b"[[Hub]] from b\n"),
            ("C.md", b"[[Hub]] by name\nand [[Nick]] by alias\n"),
        ],
    );
    let (other, _) = Vault::open(
        "lines-changes-other",
        &[("Hub.md", b"other"), ("Y.md", b"why [[Hub]]")],
    );
    app.open(PathBuf::from("Hub.md"), false);
    app.doc_backlinks = true;
    app.right = true;
    app.right_view = RightView::Backlinks;
    let mut w = Window::new();
    let check = |w: &mut Window, app: &mut App, what: &str| {
        assert_eq!(lines_shown(w, app), linked(app), "{what}");
    };
    check(&mut w, &mut app, "found");
    app.set_text(Path::new("A.md"), "first line\nto [[Hub]] changed\n".into());
    check(&mut w, &mut app, "a linking note edited");
    app.set_text(Path::new("B.md"), "nothing\n[[Hub]] from b\n".into());
    check(
        &mut w,
        &mut app,
        "a linking note edited, its line elsewhere",
    );
    app.set_text(Path::new("Hub.md"), "# Hub\nbody\n".into());
    check(&mut w, &mut app, "the note shown edited");
    app.set_text(
        Path::new("Hub.md"),
        "---\naliases: [Nick]\n---\n# Hub\n".into(),
    );
    assert!(lines_shown(&mut w, &mut app).contains(&"and [[Nick]] by alias".to_string()));
    check(&mut w, &mut app, "an alias");
    app.flush();
    check(&mut w, &mut app, "a save");
    app.rename(PathBuf::from("Hub.md"), "Center".into());
    assert!(matches!(app.tab(), Tab::Note(rel) if rel == Path::new("Center.md")));
    assert!(lines_shown(&mut w, &mut app).contains(&"to [[Center]] changed".to_string()));
    check(&mut w, &mut app, "the note shown renamed");
    app.rename(PathBuf::from("A.md"), "Alpha".into());
    check(&mut w, &mut app, "a linking note renamed");
    app.trash(PathBuf::from("B.md"));
    check(&mut w, &mut app, "a linking note in the trash");
    fs::write(vault.0.join("C.md"), "[[Nick]] outside\n").unwrap();
    fs::write(vault.0.join("Made.md"), "[[Center]] made\n").unwrap();
    app.rescan();
    assert!(lines_shown(&mut w, &mut app).contains(&"[[Nick]] outside".to_string()));
    check(&mut w, &mut app, "files made and changed outside");
    let lines = notes_core::test_hooks::LINK_LINES.get();
    app.rescan();
    check(&mut w, &mut app, "a rescan that finds nothing");
    assert_eq!(
        notes_core::test_hooks::LINK_LINES.get(),
        lines,
        "found anew"
    );
    fs::write(vault.0.join("Made.md"), "[[Center]] again\n").unwrap();
    app.core_call(|c, d| ((), c.reread(d)), None);
    assert!(lines_shown(&mut w, &mut app).contains(&"[[Center]] again".to_string()));
    check(&mut w, &mut app, "the vault read again");
    app.open_vault(other.0.clone());
    *app.core.vault.watch_mut() = None;
    app.open(PathBuf::from("Hub.md"), false);
    app.right = true;
    app.right_view = RightView::Backlinks;
    assert!(lines_shown(&mut w, &mut app).contains(&"why [[Hub]]".to_string()));
    check(&mut w, &mut app, "another vault");
}
