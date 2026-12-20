//! A task's own box, the presentation of the vault that is open, the body below a removed
//! front matter, and what is typed into the property fields of several notes.
use super::links_and_titles::{Dirs, Window, app_with};
use super::*;

#[test]
fn a_task_click_changes_the_box_of_the_task_only() {
    for (was, now) in [
        ("- [ ] a", "- [x] a"),
        ("- [x] a", "- [ ] a"),
        (
            "- [x] write `[ ]` for an open box",
            "- [ ] write `[ ]` for an open box",
        ),
        (
            "- [ ] the [x] marks what is done, [ ] what is not",
            "- [x] the [x] marks what is done, [ ] what is not",
        ),
        ("  * [X] nested [x] [X]", "  * [ ] nested [x] [X]"),
        ("\t- [/] half [ ]\r", "\t- [ ] half [ ]\r"),
        ("- [ ]", "- [x]"),
    ] {
        assert_eq!(md::toggle_task(was).as_deref(), Some(now), "{was:?}");
    }
    for no_task in [
        "see [ ] and [x]",
        "- [] a",
        "- [ä] a",
        "- [",
        "",
        "> - [ ] quoted [x]x",
    ] {
        assert_eq!(md::toggle_task(no_task), None, "{no_task:?}");
    }

    // the click itself, down to the file
    let src = "# List\n- [x] explain `[ ]`\n- [ ] plain\ntext [ ] stays\n";
    let (vault, mut app) = Vault::open(
        "task-box",
        &[
            ("A.md", src.as_bytes()),
            ("Other.md", b"other\n- [x] untouched"),
        ],
    );
    app.open("A.md".into(), false);
    let ctx = egui::Context::default();
    app.open("Other.md".into(), true); // the action identifies the note whose checkbox was clicked
    let read = || fs::read_to_string(vault.0.join("A.md")).unwrap();
    app.apply(Act::ToggleTask("A.md".into(), 1), &ctx);
    assert_eq!(
        read(),
        "# List\n- [ ] explain `[ ]`\n- [ ] plain\ntext [ ] stays\n"
    );
    app.apply(Act::ToggleTask("A.md".into(), 1), &ctx);
    assert_eq!(read(), src);
    app.apply(Act::ToggleTask("A.md".into(), 2), &ctx);
    assert_eq!(
        read(),
        "# List\n- [x] explain `[ ]`\n- [x] plain\ntext [ ] stays\n"
    );
    assert_eq!(
        fs::read(vault.0.join("Other.md")).unwrap(),
        b"other\n- [x] untouched"
    );
    app.apply(Act::ToggleTask("A.md".into(), 3), &ctx); // no task: nothing to tick
    assert_eq!(
        read(),
        "# List\n- [x] explain `[ ]`\n- [x] plain\ntext [ ] stays\n"
    );
}

#[test]
fn a_presentation_ends_with_its_vault() {
    let dirs = Dirs::new("slides-switch");
    let one = dirs.vault("One", &["Plan"]);
    let two = dirs.vault("Two", &["Plan"]);
    let mut app = app_with(&[&one, &two]);
    assert!(app.switch_vault(one));
    *app.core.vault.watch_mut() = None;
    let mut win = Window::new();
    let ctx = win.ctx.clone();
    app.open("Plan.md".into(), false);
    app.apply(Act::Slides, &ctx);
    assert_eq!(app.slides, Some(("Plan.md".into(), 0)));
    let shown = win.run(&mut app, vec![]);
    assert!(
        win.shows("slides") && shown.iter().any(|(t, _)| t == "in One"),
        "the presentation shows the note"
    );

    assert!(app.switch_vault(two));
    *app.core.vault.watch_mut() = None;
    assert_eq!(
        app.slides, None,
        "the other vault's Plan.md is not what was presented"
    );
    // (that a vault that could not be left keeps its presentation: draft_that_cannot_be_written_keeps_the_edit)
}

/// The first row of each text painted that reads `needle`, the larger first.
fn first_rows(shapes: &[egui::epaint::ClippedShape], needle: &str) -> Vec<Rect> {
    let mut rows: Vec<Rect> = (shapes.iter())
        .filter_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == needle => {
                Some(t.galley.rows[0].rect().translate(t.pos.to_vec2()))
            }
            _ => None,
        })
        .collect();
    rows.sort_by(|a, b| b.height().total_cmp(&a.height()));
    assert!(!rows.is_empty(), "{needle:?} is not painted");
    rows
}

/// The bullet painted left of `line`, nearest to its middle.
fn bullet_of(shapes: &[egui::epaint::ClippedShape], line: Rect) -> egui::epaint::CircleShape {
    (shapes.iter())
        .filter_map(|s| match &s.shape {
            egui::Shape::Circle(c) if (line.left() - 50.0..line.left()).contains(&c.center.x) => {
                Some(*c)
            }
            _ => None,
        })
        .min_by(|a, b| {
            let off = |c: &egui::epaint::CircleShape| (c.center.y - line.center().y).abs();
            off(a).total_cmp(&off(b))
        })
        .unwrap_or_else(|| panic!("a bullet left of {line:?}"))
}

#[test]
fn a_slide_keeps_the_cells_of_a_row_and_a_bullet_on_their_line() {
    let src = b"- Weekend at the lake\n- `git status`\n\n| Idea | Status |\n| --- | --- |\n\
        | Lake | `planned` |\n\nRun `git status --short --branch --untracked-files=all` and then \
        `git log --oneline`.\n";
    let (_vault, mut app) = Vault::open("slide-rows", &[("S.md", src)]);
    app.open("S.md".into(), false);
    let mut win = Window::new();
    let ctx = win.ctx.clone();
    app.apply(Act::Slides, &ctx);
    win.run(&mut app, vec![]);
    win.run(&mut app, vec![]);
    let shapes = win.frame(&mut app, vec![]).shapes;
    // (the note is drawn below the slide too, at its size: the larger text is the slide's)
    let at = |needle: &str| first_rows(&shapes, needle)[0];
    assert!(at("Idea").height() > 40.0, "drawn large on the slide");
    // (also where a cell is code, in a smaller font)
    for (a, b) in [("Idea", "Status"), ("Lake", "planned")] {
        assert_eq!(at(a).top(), at(b).top(), "{a} and {b} share their row");
        let (a, b) = (at(a).center().y, at(b).center().y);
        assert!(
            (a - b).abs() < 0.5,
            "{a} and {b}: in the middle of their row"
        );
    }
    // a bullet: as large as the text, in the middle of its first row, also where it is code;
    // so in the note below the slide
    for item in ["Weekend at the lake", "git status"] {
        let rows = first_rows(&shapes, item);
        assert_eq!(rows.len(), 2, "{item:?} on the slide and in the note");
        for (line, radius) in [(rows[0], 5.0), (rows[1], 2.0)] {
            let bullet = bullet_of(&shapes, line);
            assert!(
                (bullet.center.y - line.center().y).abs() < 1.5,
                "{item:?}: {bullet:?} in the middle of {line:?}"
            );
            assert!(bullet.radius > radius, "{bullet:?} as large as the text");
        }
    }
    // the box of code within the row it is on, where it wraps too
    let para = "Run git status --short --branch --untracked-files=all and then git log --oneline.";
    for text in ["git status", "planned", para] {
        let galleys: Vec<_> = (shapes.iter())
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == text => Some(t.galley.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(galleys.len(), 2, "{text:?} on the slide and in the note");
        for (k, row) in galleys.iter().flat_map(|g| g.rows.iter()).enumerate() {
            let visuals = &row.row.visuals;
            let bg = &visuals.mesh.vertices[..visuals.glyph_vertex_range.start];
            assert!(!bg.is_empty() || k > 0, "{text:?}: its code has a box");
            for v in bg {
                assert!(
                    (-0.5..=row.row.size.y + 0.5).contains(&v.pos.y),
                    "{text:?} row {k}: its box at {} out of its row, {} high",
                    v.pos.y,
                    row.row.size.y
                );
            }
        }
    }
}

#[test]
fn removing_the_last_property_leaves_the_body_as_it_is() {
    for (src, body) in [
        ("---\na: 1\n---\nbody", "body"),
        (
            "---\na: 1\n---\n\n\n# Body\n\ntext\n",
            "\n\n# Body\n\ntext\n",
        ),
        ("---\r\na: 1\r\n---\r\n\r\nbody\r\n", "\r\nbody\r\n"),
        ("---\na: 1\n---\n \n\tbody", " \n\tbody"),
        ("---\na: 1\n---\n", ""),
        ("---\na: 1\n---", ""),
        (
            "---\ntags:\n  - x\n\n---\n\n---\nrule above",
            "\n---\nrule above",
        ),
        // a comment keeps the block it stands in, and the body below it is not touched either
        ("---\n# keep\na: 1\n---\n\nbody", "---\n# keep\n---\n\nbody"),
        (
            "---\r\n# keep\r\na: 1\r\n---\r\n\r\nbody\r\n",
            "---\r\n# keep\r\n---\r\n\r\nbody\r\n",
        ),
    ] {
        let (ps, _) = props::parse(src).unwrap();
        assert_eq!(
            ps.iter().filter(|p| !p.key.is_empty()).count(),
            1,
            "{src:?}"
        );
        assert_eq!(props::replace(src, &[]), body, "{src:?}");
    }
    // one of two: the other stays, and so does the body
    let src = "---\na: 1\nb: 2\n---\n\n\nbody";
    let (mut ps, _) = props::parse(src).unwrap();
    ps.remove(0);
    assert_eq!(props::replace(src, &ps), "---\nb: 2\n---\n\n\nbody");
}

const TAGGED: &str = "---\ntags:\n  - one\n---\nbody";

fn tagged_vault(dirs: &Dirs, at: &str, notes: &[&str]) -> PathBuf {
    let dir = dirs.vault(at, notes);
    for n in notes {
        fs::write(dir.join(format!("{n}.md")), TAGGED).unwrap();
    }
    dir
}

fn open_app(dir: &PathBuf) -> App {
    let mut app = app_with(&[dir]);
    assert!(app.open_vault(dir.clone()));
    *app.core.vault.watch_mut() = None;
    app
}

fn count(shown: &[(String, Rect)], text: &str) -> usize {
    shown.iter().filter(|(t, _)| t == text).count()
}

fn text_of(app: &App, rel: &str) -> String {
    app.core.vault.note(Path::new(rel)).unwrap().text.clone()
}

/// “Add property”, clicked in one of two panes that show the same note, opens one name field,
/// there; the name typed adds the property once.
#[test]
fn a_new_property_is_named_in_the_pane_that_asked() {
    let dirs = Dirs::new("prop-pane");
    let dir = tagged_vault(&dirs, "Vault", &["Alpha"]);
    let mut app = open_app(&dir);
    app.open("Alpha.md".into(), false);
    app.split(false);
    let mut win = Window::new();
    let name = i18n::tr("Property name");
    let add = i18n::tr("+  Add property");
    assert_eq!(count(&win.run(&mut app, vec![]), add), 2);

    win.click_text(&mut app, add.as_ref());
    let shown = win.run(&mut app, vec![]);
    assert_eq!(
        (count(&shown, name), count(&shown, add)),
        (1, 1),
        "one pane names a property, the other still offers to"
    );
    win.type_over(&mut app, "status");
    assert_eq!(
        text_of(&app, "Alpha.md"),
        TAGGED,
        "nothing is added while the name is typed"
    );
    win.enter(&mut app);
    assert_eq!(
        text_of(&app, "Alpha.md"),
        "---\ntags:\n  - one\nstatus:\n---\nbody"
    );
    let shown = win.run(&mut app, vec![]);
    assert_eq!((count(&shown, name), count(&shown, add)), (0, 2));
    assert!(app.props.new_key.is_none());
}

/// The command goes to the note where the keys go, and puts the keyboard into its field.
#[test]
fn add_property_command_names_it_in_the_focused_pane() {
    let dirs = Dirs::new("prop-command");
    let dir = tagged_vault(&dirs, "Vault", &["Alpha", "Beta"]);
    for same_note in [false, true] {
        let mut app = open_app(&dir);
        app.open("Alpha.md".into(), false);
        app.split(false);
        let target = if same_note { "Alpha.md" } else { "Beta.md" };
        app.open(target.into(), false);
        let mut win = Window::new();
        win.run(&mut app, vec![]);
        let ctx = win.ctx.clone();
        app.apply(Act::AddProperty, &ctx);
        win.run(&mut app, vec![]);
        let shown = win.run(&mut app, vec![]);
        assert_eq!(
            count(&shown, i18n::tr("Property name")),
            1,
            "same note: {same_note}"
        );
        win.type_over(&mut app, "kind");
        win.enter(&mut app);
        assert_eq!(
            text_of(&app, target),
            "---\ntags:\n  - one\nkind:\n---\nbody",
            "same note: {same_note}"
        );
        if !same_note {
            assert_eq!(text_of(&app, "Alpha.md"), TAGGED);
        }
        app.set_text(Path::new(target), TAGGED.into());
        app.flush();
    }
}

/// What is typed into “Add tag” of one note is not in the field of another note's tags, and
/// the keyboard does not follow to it; it is there again when the note is.
#[test]
fn a_tag_draft_stays_with_its_note() {
    let dirs = Dirs::new("prop-tag-draft");
    let dir = tagged_vault(&dirs, "Vault", &["Alpha", "Beta"]);
    let mut app = open_app(&dir);
    app.open("Alpha.md".into(), false);
    app.open("Beta.md".into(), true);
    let ctx = egui::Context::default();
    app.apply(Act::SelectTab(0), &ctx);
    assert_eq!(app.current().as_deref(), Some(Path::new("Alpha.md")));
    let mut win = Window::new();

    // the normal entry first
    win.click_text(&mut app, "Add tag");
    win.type_over(&mut app, "two");
    win.enter(&mut app);
    assert_eq!(
        text_of(&app, "Alpha.md"),
        "---\ntags:\n  - one\n  - two\n---\nbody"
    );
    assert!(
        app.props.adding.is_empty(),
        "an entered tag leaves no draft"
    );

    win.click_text(&mut app, "Add tag");
    win.type_over(&mut app, "draft");
    app.apply(Act::SelectTab(1), &ctx);
    let shown = win.run(&mut app, vec![]);
    assert_eq!(
        (count(&shown, "draft"), count(&shown, "Add tag")),
        (0, 1),
        "Beta's field is empty"
    );
    win.run(&mut app, vec![egui::Event::Text("zzz".into())]);
    win.enter(&mut app);
    assert_eq!(text_of(&app, "Beta.md"), TAGGED);
    assert_eq!(
        text_of(&app, "Alpha.md"),
        "---\ntags:\n  - one\n  - two\n---\nbody"
    );

    app.apply(Act::SelectTab(0), &ctx);
    assert_eq!(
        count(&win.run(&mut app, vec![]), "draft"),
        1,
        "the draft waits in its own field"
    );
}

/// The name field of a new property belongs to the note it was opened in.
#[test]
fn a_property_name_draft_stays_with_its_note() {
    let dirs = Dirs::new("prop-name-draft");
    let dir = tagged_vault(&dirs, "Vault", &["Alpha", "Beta"]);
    let mut app = open_app(&dir);
    app.open("Alpha.md".into(), false);
    app.open("Beta.md".into(), true);
    let ctx = egui::Context::default();
    let name = i18n::tr("Property name");
    let add = i18n::tr("+  Add property");
    let mut win = Window::new();
    for typed in ["sta", ""] {
        app.apply(Act::SelectTab(0), &ctx);
        win.click_text(&mut app, add.as_ref());
        if !typed.is_empty() {
            win.type_over(&mut app, typed);
        }
        app.apply(Act::SelectTab(1), &ctx);
        let shown = win.run(&mut app, vec![]);
        let draft = if typed.is_empty() {
            0
        } else {
            count(&shown, typed)
        };
        assert_eq!(
            (count(&shown, name), draft, count(&shown, add)),
            (0, 0, 1),
            "Beta only offers to add one ({typed:?})"
        );
        win.run(&mut app, vec![egui::Event::Text("zzz".into())]);
        win.enter(&mut app);
        assert_eq!(
            (text_of(&app, "Alpha.md"), text_of(&app, "Beta.md")),
            (TAGGED.to_string(), TAGGED.to_string()),
            "{typed:?}"
        );

        app.apply(Act::SelectTab(0), &ctx);
        win.run(&mut app, vec![]);
        let shown = win.run(&mut app, vec![]);
        if typed.is_empty() {
            // nothing was typed: the field is gone with the visit
            assert_eq!((count(&shown, name), count(&shown, add)), (0, 1));
            assert!(app.props.new_key.is_none());
        } else {
            // the name waits where it was typed, without taking the keyboard back
            assert_eq!(count(&shown, typed), 1);
            win.run(&mut app, vec![egui::Event::Text("zzz".into())]);
            assert_eq!(
                app.props.new_key.as_ref().map(|nk| nk.name.as_str()),
                Some(typed)
            );
            // and is entered as any other
            win.click_text(&mut app, typed);
            win.enter(&mut app);
            assert_eq!(
                text_of(&app, "Alpha.md"),
                "---\ntags:\n  - one\nsta:\n---\nbody"
            );
            app.set_text(Path::new("Alpha.md"), TAGGED.into());
            app.flush();
        }
    }
}

/// A vault that is left takes its property drafts along: the note of the same name in the
/// next vault has none.
#[test]
fn property_drafts_end_with_their_vault() {
    let dirs = Dirs::new("prop-vault");
    let one = tagged_vault(&dirs, "One", &["Plan"]);
    let two = tagged_vault(&dirs, "Two", &["Plan"]);
    for new_property in [false, true] {
        let mut app = app_with(&[&one, &two]);
        assert!(app.switch_vault(one.clone()));
        *app.core.vault.watch_mut() = None;
        let mut win = Window::new();
        let field = if new_property {
            i18n::tr("+  Add property")
        } else {
            "Add tag"
        };
        win.click_text(&mut app, field.as_ref());
        win.type_over(&mut app, "draft");
        assert_eq!(count(&win.run(&mut app, vec![]), "draft"), 1);

        assert!(app.switch_vault(two.clone()));
        *app.core.vault.watch_mut() = None;
        assert!(app.props.adding.is_empty() && app.props.new_key.is_none());
        let shown = win.run(&mut app, vec![]);
        assert_eq!(
            (
                count(&shown, "draft"),
                count(&shown, i18n::tr("Property name"))
            ),
            (0, 0),
            "new property: {new_property}"
        );
        win.run(&mut app, vec![egui::Event::Text("zzz".into())]);
        win.enter(&mut app);
        for v in [&one, &two] {
            assert_eq!(
                fs::read_to_string(v.join("Plan.md")).unwrap(),
                TAGGED,
                "new property: {new_property}"
            );
        }
    }
}

/// A property named with a colon is written under a quoted key and read under that name
/// again: it is shown, edited and removed like any other, also once the vault was opened
/// anew, and a key the note spells in single quotes keeps them through all of it.
#[test]
fn a_property_named_with_a_colon_is_added_edited_reopened_and_removed() {
    let dirs = Dirs::new("prop-colon");
    let dir = dirs.vault("Vault", &[]);
    fs::write(
        dir.join("Alpha.md"),
        "---\n'it''s: here': 1 # kept\n---\nbody",
    )
    .unwrap();
    let p = Path::new("Alpha.md");
    let disk = || fs::read_to_string(dir.join(p)).unwrap();
    let mut app = open_app(&dir);
    app.open(p.into(), false);
    let mut win = Window::new();
    win.click_text(&mut app, i18n::tr("+  Add property").as_ref());
    win.type_over(&mut app, "order:status");
    win.enter(&mut app);
    app.flush();
    assert_eq!(
        disk(),
        "---\n'it''s: here': 1 # kept\n\"order:status\":\n---\nbody"
    );
    let shown = win.run(&mut app, vec![]);
    assert_eq!(
        (count(&shown, "order:status"), count(&shown, "it's: here")),
        (1, 1),
        "each is shown by its name"
    );
    // edited by name, as a cell of a base does
    app.set_note_prop(p, "order:status", Some("next".into()));
    app.set_note_prop(p, "it's: here", Some("2".into()));
    assert_eq!(
        disk(),
        "---\n'it''s: here': 2 # kept\n\"order:status\": next\n---\nbody"
    );

    let mut app = open_app(&dir);
    app.open(p.into(), false);
    let mut win = Window::new();
    win.run(&mut app, vec![]);
    let shown = win.run(&mut app, vec![]);
    assert_eq!(
        (count(&shown, "order:status"), count(&shown, "it's: here")),
        (1, 1),
        "and again in the vault opened anew"
    );
    let read = props::parse(&text_of(&app, "Alpha.md")).unwrap().0;
    assert_eq!(
        read,
        [("it's: here", "2"), ("order:status", "next")].map(|(k, v)| props::Prop {
            key: k.into(),
            val: props::Val::Text(v.into(), false)
        })
    );
    app.set_note_prop(p, "order:status", Some("done".into()));
    assert_eq!(
        disk(),
        "---\n'it''s: here': 2 # kept\n\"order:status\": done\n---\nbody"
    );
    app.set_note_prop(p, "order:status", None);
    assert_eq!(disk(), "---\n'it''s: here': 2 # kept\n---\nbody");
    app.set_note_prop(p, "it's: here", None);
    assert_eq!(
        disk(),
        "---\n# kept\n---\nbody".replace("---\n# kept\n---\n", ""),
        "the last one takes the block along"
    );
}

/// What a task is, is read in one place: the lines that are drawn with a box are the ones
/// a click ticks, Enter continues with an open box, and the PDF prints as tasks, for every
/// list marker and every mark in the box.
#[test]
fn tasks_are_the_same_lines_to_the_box_the_click_enter_and_the_pdf() {
    let tasks = [
        ("- [ ] dash", false),
        ("* [X] star", true),
        ("+ [x] plus", true),
        ("  + [-] nested", true),
        ("\t* [ ] tabbed", false),
    ];
    let others = [
        "- [a](url) link",
        "- [[Note]] wiki",
        "- [x]close",
        "+ plain",
        "1. [ ] numbered",
        "[ ] bare",
    ];
    for (line, done) in tasks {
        let task = notes_core::md::task(line).unwrap_or_else(|| panic!("{line:?}"));
        let body = line.rsplit(' ').next().unwrap();
        assert_eq!((task.done, task.body), (done, body), "{line:?}");
        let ticked = md::toggle_task(line).unwrap();
        assert_eq!(
            (notes_core::md::task(&ticked).unwrap().done, ticked.len()),
            (!done, line.len()),
            "{line:?}"
        );
        // Enter at the end of the item: the next one begins with an open box of the same marker
        let mut text = line.to_string();
        complete::on_enter(&mut text, line.chars().count());
        let marker = &line[..task.at - 1];
        assert_eq!(text, format!("{line}\n{marker}[ ] "), "{line:?}");
        // Enter in the item that is still empty ends the list there (or its level)
        let mut text = format!("{marker}[ ] ");
        let (end, len) = (text.chars().count(), text.len());
        complete::on_enter(&mut text, end);
        assert!(
            !text.contains('\n') && text.len() < len,
            "{line:?}: {text:?}"
        );
        let pdf = String::from_utf8_lossy(&export::pdf("T", line)).into_owned();
        assert!(
            pdf.contains(&format!(
                "({} {body}) Tj",
                if done { "[x]" } else { "[  ]" }
            )),
            "{line:?}"
        );
    }
    for line in others {
        assert!(
            notes_core::md::task(line).is_none() && md::toggle_task(line).is_none(),
            "{line:?}"
        );
        let mut text = line.to_string();
        complete::on_enter(&mut text, line.chars().count());
        assert!(!text.ends_with("[ ] "), "{line:?}: {text:?}");
        let pdf = String::from_utf8_lossy(&export::pdf("T", line)).into_owned();
        assert!(
            !pdf.contains("([x] ") && !pdf.contains("([  ] "),
            "{line:?}"
        );
    }

    // drawn: a task shows its text behind a box, never the box as text; the box is clicked
    let note: String = tasks
        .iter()
        .map(|(l, _)| *l)
        .chain(others)
        .collect::<Vec<_>>()
        .join("\n");
    let (vault, mut app) = Vault::open("task-variants", &[("A.md", note.as_bytes())]);
    app.open("A.md".into(), false);
    app.core.ws.tabs[app.core.ws.active].mode = Mode::Reading;
    let mut win = Window::new();
    win.run(&mut app, vec![]);
    let shown = win.run(&mut app, vec![]);
    for body in ["dash", "star", "plus", "nested", "tabbed"] {
        assert_eq!(
            count(&shown, body),
            1,
            "{body}: {:?}",
            shown.iter().map(|(t, _)| t).collect::<Vec<_>>()
        );
    }
    assert_eq!(
        (
            count(&shown, "[x]close"),
            count(&shown, "plain"),
            count(&shown, "[ ] bare")
        ),
        (1, 1, 1)
    );
    let plus = shown.iter().find(|(t, _)| t == "plus").unwrap().1;
    let button = |pressed| egui::Event::PointerButton {
        pos: Pos2::new(plus.left() - 14.0, plus.center().y),
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    for events in [
        vec![egui::Event::PointerMoved(Pos2::new(
            plus.left() - 14.0,
            plus.center().y,
        ))],
        vec![button(true)],
        vec![button(false)],
        vec![],
    ] {
        win.run(&mut app, events);
    }
    assert_eq!(
        fs::read_to_string(vault.0.join("A.md")).unwrap(),
        note.replace("+ [x] plus", "+ [ ] plus")
    );
}

/// A line break typed into a note whose lines end in CRLF (egui types a bare `\n`) is saved
/// as CRLF, like every other line of it; the editor is handed no `\r`.
#[test]
fn a_newline_typed_into_a_crlf_note_is_saved_as_crlf() {
    let (vault, mut app) = Vault::open("crlf-typed", &[("C.md", b"one\r\ntwo\r\n")]);
    app.open("C.md".into(), false);
    let mut win = Window::new();
    let ctx = win.ctx.clone();
    app.apply(Act::StartEdit("C.md".into(), 0, 1), &ctx);
    win.run(&mut app, vec![]);
    win.run(&mut app, vec![]);
    assert_eq!(app.edit_buf, "one");
    let key = |key| egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    };
    win.run(&mut app, vec![key(egui::Key::End)]);
    win.run(&mut app, vec![key(egui::Key::Enter)]);
    win.run(&mut app, vec![egui::Event::Text("new".into())]);
    win.run(&mut app, vec![]);
    assert_eq!(text_of(&app, "C.md"), "one\nnew\ntwo\n");
    app.flush();
    assert_eq!(
        fs::read_to_string(vault.0.join("C.md")).unwrap(),
        "one\r\nnew\r\ntwo\r\n"
    );
    assert!(app.core.vault.dirty().is_empty() && app.core.vault.conflicts().is_empty());
}
