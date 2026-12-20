//! Links between vaults of one name, links that arrive on the vault manager, and titles typed
//! while several notes are on screen.
use super::*;

pub(super) struct Window {
    pub(super) ctx: egui::Context,
    frame: eframe::Frame,
}

impl Window {
    pub(super) fn new() -> Self {
        Self {
            ctx: egui::Context::default(),
            frame: eframe::Frame::_new_kittest(),
        }
    }

    /// One frame of the whole app; the texts it painted, with their place and height.
    pub(super) fn run(&mut self, app: &mut App, events: Vec<egui::Event>) -> Vec<(String, Rect)> {
        self.run_out(app, events).0
    }

    /// `run`, and the texts the frame copied.
    pub(super) fn run_out(
        &mut self,
        app: &mut App,
        events: Vec<egui::Event>,
    ) -> (Vec<(String, Rect)>, Vec<String>) {
        let out = self.frame(app, events);
        let copied = (out.platform_output.commands.iter())
            .filter_map(|c| match c {
                egui::OutputCommand::CopyText(t) => Some(t.clone()),
                _ => None,
            })
            .collect();
        let texts = out
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => {
                    Some((t.galley.text().to_string(), t.visual_bounding_rect()))
                }
                _ => None,
            })
            .collect();
        (texts, copied)
    }

    /// One frame of the whole app: all it gave.
    pub(super) fn frame(&mut self, app: &mut App, events: Vec<egui::Event>) -> egui::FullOutput {
        let mut input = egui::RawInput {
            focused: true,
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1600.0, 900.0))),
            events,
            ..Default::default()
        };
        // (what the window's raw input hook does for Bases; its trackpad coasting is not wanted)
        app.base_keys_hook(&self.ctx, &mut input);
        let mut out = self
            .ctx
            .run_ui(input, |ui| eframe::App::ui(app, ui, &mut self.frame));
        out.textures_delta.clear();
        out
    }

    /// Where `needle` is painted (`md::painted`), the window standing still.
    pub(super) fn painted(&mut self, app: &mut App, needle: &str) -> Rect {
        self.run(app, vec![]);
        md::painted(&self.frame(app, vec![]).shapes, needle)
    }

    /// A point a little inside the first character of `needle` (`md::painted_at`).
    pub(super) fn at(&mut self, app: &mut App, needle: &str) -> Pos2 {
        self.run(app, vec![]);
        md::painted_at(&self.frame(app, vec![]).shapes, needle)
    }

    pub(super) fn click(&mut self, app: &mut App, pos: Pos2) {
        let button = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        self.run(app, vec![egui::Event::PointerMoved(pos)]);
        self.run(app, vec![button(true)]);
        self.run(app, vec![button(false)]);
        self.run(app, vec![]);
    }

    /// Click the largest painted text that reads `label`: a button, or a note's inline title
    /// (larger than the note's name on its tab, in the file list or on the spine of a stack).
    pub(super) fn click_text(&mut self, app: &mut App, label: &str) {
        self.run(app, vec![]);
        let found = self.run(app, vec![]);
        // the question about a link lies over the window: what it offers is what is clicked
        let over = self
            .ctx
            .memory(|m| m.area_rect(Id::unique("linkchoice")))
            .filter(|r| {
                found
                    .iter()
                    .any(|(t, at)| t == label && r.contains_rect(*at))
            });
        let largest = found
            .iter()
            .filter(|(t, at)| t == label && over.is_none_or(|r| r.contains_rect(*at)))
            .max_by(|a, b| a.1.area().total_cmp(&b.1.area()));
        // (or a piece of a text: a span of a paragraph)
        let pos = match largest {
            Some((_, at)) => at.center(),
            None => self.painted(app, label).center(),
        };
        self.click(app, pos);
    }

    /// Replace what the focused field holds, as select-all and typing does.
    pub(super) fn type_over(&mut self, app: &mut App, text: &str) {
        let all = egui::Event::Key {
            key: Key::A,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::COMMAND,
        };
        self.run(app, vec![all]);
        self.run(app, vec![egui::Event::Text(text.into())]);
        // the other notes are drawn again and again meanwhile
        for _ in 0..3 {
            self.run(app, vec![]);
        }
    }

    pub(super) fn enter(&mut self, app: &mut App) {
        self.run(
            app,
            vec![egui::Event::Key {
                key: Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
        );
        self.run(app, vec![]);
    }

    pub(super) fn shows(&self, area: &str) -> bool {
        self.ctx.memory(|m| m.area_rect(Id::unique(area))).is_some()
    }
}

pub(super) struct Dirs(PathBuf);

impl Dirs {
    pub(super) fn new(name: &str) -> Self {
        let base =
            notes_core::test_hooks::TestDir::new(&format!("nv-links-titles-{name}")).handed_over();
        // as the system names it, so a path in a link and the vault compare equal
        Self(base.canonicalize().unwrap())
    }

    pub(super) fn vault(&self, at: &str, notes: &[&str]) -> PathBuf {
        let dir = self.0.join(at);
        fs::create_dir_all(&dir).unwrap();
        for n in notes {
            fs::write(dir.join(format!("{n}.md")), format!("in {at}")).unwrap();
        }
        dir
    }
}

impl Drop for Dirs {
    fn drop(&mut self) {
        notes_core::test_hooks::removed(&self.0);
    }
}

pub(super) fn app_with(vaults: &[&PathBuf]) -> App {
    let mut app = App::new();
    app.core.vaults = vaults.iter().map(|v| (*v).clone()).collect();
    app.core.sessions.clear();
    app
}

fn path_link(action: &str, path: &Path) -> String {
    format!(
        "notesvault://{action}?path={}",
        sys::pct_encode(&path.to_string_lossy())
    )
}

/// “Copy NotesVault URL” in one of two vaults called alike leads back to that very vault.
#[test]
fn copied_link_returns_to_its_own_vault_among_vaults_of_one_name() {
    let dirs = Dirs::new("round-trip");
    let (one, two, lone) = (
        dirs.vault("One/Notes", &["A"]),
        dirs.vault("Two/Notes", &["A"]),
        dirs.vault("Lone", &["A"]),
    );
    let mut app = app_with(&[&one, &two, &lone]);
    let ctx = egui::Context::default();
    for (here, there) in [(&one, &two), (&two, &one)] {
        assert!(app.switch_vault(here.clone()));
        let link = app.uri_for(Path::new("A.md"));
        assert!(app.switch_vault(there.clone()));
        app.handle_uri(&link, &ctx);
        assert_eq!(
            (app.core.vault.root.as_ref(), app.current()),
            (Some(here), Some(PathBuf::from("A.md"))),
            "{link}"
        );
        assert!(app.link_choices.is_empty() && app.error.is_none(), "{link}");
    }
    // a name only one vault has stays the movable link it was: what an earlier version wrote,
    // and reads, is all there, and the exact path of the file follows it
    assert!(app.switch_vault(lone.clone()));
    let link = app.uri_for(Path::new("A.md"));
    assert_eq!(link, "notesvault://open?vault=Lone&file=A&exact=A.md");
    for followed in [link.as_str(), "notesvault://open?vault=Lone&file=A"] {
        assert!(app.switch_vault(one.clone()));
        app.handle_uri(followed, &ctx);
        assert_eq!(
            (
                app.core.vault.root.as_ref(),
                app.current(),
                app.error.is_none()
            ),
            (Some(&lone), Some(PathBuf::from("A.md")), true),
            "{followed}"
        );
    }
    // the open vault shares its name with a known one though it is in no list itself
    app.core.vaults.retain(|v| *v != two);
    assert!(app.open_vault(two.clone()));
    app.open("A.md".into(), false);
    let link = app.uri_for(Path::new("A.md"));
    app.handle_uri(&link, &ctx);
    assert_eq!(
        (
            app.core.vault.root.as_ref(),
            app.link_choices.len(),
            app.error.is_none()
        ),
        (Some(&two), 0, true),
        "{link}"
    );
}

/// An older link gives only the name two vaults have: the app asks which one, and until the
/// answer nothing is opened, made or left. “Cancel” leaves everything as it was.
#[test]
fn link_by_a_shared_vault_name_asks_first_and_cancel_does_nothing() {
    let dirs = Dirs::new("legacy");
    let (one, two) = (
        dirs.vault("One/Notes", &["A", "B"]),
        dirs.vault("Two/Notes", &["A", "B"]),
    );
    let mut app = app_with(&[&one, &two]);
    assert!(app.switch_vault(one.clone()));
    app.open("A.md".into(), false);
    let mut win = Window::new();
    let untouched = |app: &App, why: &str| {
        assert_eq!(
            (app.core.vault.root.as_ref(), app.current()),
            (Some(&one), Some(PathBuf::from("A.md"))),
            "{why}"
        );
        for v in [&one, &two] {
            assert_eq!(
                fs::read_dir(v)
                    .unwrap()
                    .filter(|e| e
                        .as_ref()
                        .unwrap()
                        .path()
                        .extension()
                        .is_some_and(|x| x == "md"))
                    .count(),
                2,
                "{why}"
            );
        }
    };
    for link in [
        "notesvault://new?vault=Notes&name=Made&content=x",
        "notesvault://open?vault=notes&file=B",
        "notesvault://search?vault=Notes&query=in",
        "notesvault://daily?vault=Notes",
    ] {
        app.links.push(link.into());
        win.run(&mut app, vec![]);
        win.run(&mut app, vec![]);
        assert_eq!(app.link_choices.len(), 1, "{link}");
        assert!(win.shows("linkchoice"), "{link}: the question is not shown");
        untouched(&app, link);
        win.click_text(&mut app, "Cancel");
        assert!(
            app.link_choices.is_empty(),
            "{link}: “Cancel” cannot be clicked"
        );
        untouched(&app, link);
        assert!(app.error.is_none(), "{link}");
    }

    // picking the other vault runs the link there, and only there
    app.links
        .push("notesvault://new?vault=Notes&name=Made&content=x".into());
    win.run(&mut app, vec![]);
    untouched(&app, "before the choice");
    win.click_text(&mut app, &two.display().to_string());
    assert_eq!(
        (app.core.vault.root.as_ref(), app.current()),
        (Some(&two), Some(PathBuf::from("Made.md")))
    );
    assert_eq!(fs::read_to_string(two.join("Made.md")).unwrap(), "x");
    assert!(!one.join("Made.md").exists() && app.link_choices.is_empty());

    // and picking the open one opens the note in it
    app.links
        .push("notesvault://open?vault=Notes&file=B".into());
    win.run(&mut app, vec![]);
    assert_eq!(app.current(), Some(PathBuf::from("Made.md")));
    win.click_text(&mut app, &two.display().to_string());
    assert_eq!(
        (app.core.vault.root.as_ref(), app.current()),
        (Some(&two), Some(PathBuf::from("B.md")))
    );

    // two such links at once are asked about one after the other
    app.links.extend([
        "notesvault://open?vault=Notes&file=A".to_string(),
        "notesvault://open?vault=Notes&file=B".to_string(),
    ]);
    win.run(&mut app, vec![]);
    assert_eq!(app.link_choices.len(), 2);
    win.click_text(&mut app, &one.display().to_string());
    assert_eq!(
        (
            app.core.vault.root.as_ref(),
            app.current(),
            app.link_choices.len()
        ),
        (Some(&one), Some(PathBuf::from("A.md")), 1)
    );
    win.click_text(&mut app, "Cancel");
    assert_eq!(
        (
            app.core.vault.root.as_ref(),
            app.current(),
            app.link_choices.len()
        ),
        (Some(&one), Some(PathBuf::from("A.md")), 0)
    );
}

/// What led somewhere before still does: a name only one vault has, a whole path as the
/// vault, and a file path inside a known vault that lies in another known vault.
#[test]
fn links_by_name_and_path_keep_their_vault() {
    let dirs = Dirs::new("routing");
    let (one, two) = (
        dirs.vault("One/Notes", &["A"]),
        dirs.vault("Two/Notes", &["A"]),
    );
    let (outer, inner) = (
        dirs.vault("Outer", &["O"]),
        dirs.vault("Outer/Inner", &["I"]),
    );
    fs::create_dir_all(outer.join("Sub")).unwrap();
    fs::write(outer.join("Sub/S.md"), "s").unwrap();
    let mut app = app_with(&[&one, &two, &outer, &inner]);
    assert!(app.switch_vault(one.clone()));
    let ctx = egui::Context::default();
    let at = |app: &App| {
        (
            app.core.vault.root.clone().unwrap(),
            app.current().unwrap(),
            app.link_choices.len(),
            app.error.is_none(),
        )
    };
    let note = |n: &str| PathBuf::from(n);

    app.handle_uri("notesvault://open?vault=outer&file=Sub/S", &ctx);
    assert_eq!(at(&app), (outer.clone(), note("Sub/S.md"), 0, true));
    // the inner vault is known by its name and by a file in it; the outer one keeps its own files
    app.handle_uri("notesvault://open?vault=Inner&file=I", &ctx);
    assert_eq!(at(&app), (inner.clone(), note("I.md"), 0, true));
    app.handle_uri(&path_link("open", &outer.join("O.md")), &ctx);
    assert_eq!(at(&app), (outer.clone(), note("O.md"), 0, true));
    app.handle_uri(&path_link("open", &inner.join("I.md")), &ctx);
    assert_eq!(at(&app), (inner.clone(), note("I.md"), 0, true));
    app.handle_uri(&path_link("open", &outer.join("Sub/S.md")), &ctx);
    assert_eq!(at(&app), (outer.clone(), note("Sub/S.md"), 0, true));
    // a file path says which of two vaults of one name it is in, and so does a whole vault path
    app.handle_uri(&path_link("open", &two.join("A.md")), &ctx);
    assert_eq!(at(&app), (two.clone(), note("A.md"), 0, true));
    app.handle_uri(
        &format!(
            "notesvault://new?vault={}&name=Made",
            sys::pct_encode(&one.to_string_lossy())
        ),
        &ctx,
    );
    assert_eq!(at(&app), (one.clone(), note("Made.md"), 0, true));
    assert!(!two.join("Made.md").exists());
}

/// Links given at launch (or by the system before a vault is picked) are followed on the
/// vault manager: into the vault they name, or with a question or a reason that stays in view.
#[test]
fn links_queued_at_the_vault_manager_are_followed_there() {
    let dirs = Dirs::new("manager");
    let (one, two, lone) = (
        dirs.vault("One/Notes", &["A"]),
        dirs.vault("Two/Notes", &["A"]),
        dirs.vault("Lone", &["A", "B"]),
    );
    let mut app = app_with(&[&one, &two, &lone]);
    assert!(app.core.vault.root.is_none());
    let mut win = Window::new();
    win.run(&mut app, vec![]);
    assert!(app.core.vault.root.is_none() && !win.shows("error"));

    // a link that names no vault cannot be followed yet, and says what to do
    app.links
        .push("notesvault://new?name=Made&content=x".into());
    win.run(&mut app, vec![]);
    win.run(&mut app, vec![]);
    assert!(app.links.is_empty() && app.core.vault.root.is_none());
    assert!(
        app.error
            .as_ref()
            .is_some_and(|(m, _)| m.contains("Open a vault"))
            && win.shows("error"),
        "the reason is not shown on the manager"
    );
    win.click_text(&mut app, "OK");
    assert!(app.error.is_none(), "the reason cannot be put away");

    // one that names a vault that is not there
    app.links
        .push("notesvault://open?vault=Nowhere&file=A".into());
    win.run(&mut app, vec![]);
    win.run(&mut app, vec![]);
    assert!(app.core.vault.root.is_none() && app.error.is_some() && win.shows("error"));
    app.error = None;

    // a name two vaults have: the question is asked on the manager, and can be cancelled
    app.links
        .push("notesvault://new?vault=Notes&name=Made&content=x".into());
    win.run(&mut app, vec![]);
    win.run(&mut app, vec![]);
    assert!(
        app.core.vault.root.is_none() && win.shows("linkchoice"),
        "the question is not shown on the manager"
    );
    win.click_text(&mut app, "Cancel");
    assert!(
        app.core.vault.root.is_none()
            && app.link_choices.is_empty()
            && !one.join("Made.md").exists()
            && !two.join("Made.md").exists()
    );
    app.links
        .push("notesvault://new?vault=Notes&name=Made&content=x".into());
    win.run(&mut app, vec![]);
    win.click_text(&mut app, &two.display().to_string());
    assert_eq!(
        (app.core.vault.root.as_ref(), app.current(), app.manage),
        (Some(&two), Some(PathBuf::from("Made.md")), false)
    );
    assert!(!one.join("Made.md").exists());

    // straight from the first screen into the vault the link names
    let mut app = app_with(&[&one, &two, &lone]);
    let mut win = Window::new();
    app.links.push("notesvault://open?vault=Lone&file=B".into());
    win.run(&mut app, vec![]);
    assert_eq!(
        (app.core.vault.root.as_ref(), app.current(), app.manage),
        (Some(&lone), Some(PathBuf::from("B.md")), false)
    );

    // with "Manage vaults" open over a vault, a link is followed and seen
    app.manage = true;
    app.links.push("notesvault://open?file=A".into());
    win.run(&mut app, vec![]);
    assert_eq!(
        (app.core.vault.root.as_ref(), app.current(), app.manage),
        (Some(&lone), Some(PathBuf::from("A.md")), false)
    );
    // one that fails leaves the manager where it is, with the reason
    app.manage = true;
    app.links
        .push("notesvault://open?vault=Nowhere&file=B".into());
    win.run(&mut app, vec![]);
    win.run(&mut app, vec![]);
    assert!(app.manage && win.shows("error"));
    assert_eq!(
        (app.core.vault.root.as_ref(), app.current()),
        (Some(&lone), Some(PathBuf::from("A.md")))
    );
}

/// Two notes on screen: the title typed in one stays what was typed while the other is drawn,
/// and leaving the field renames that note and no other.
fn titles_keep_their_own_text(name: &str, arrange: fn(&mut App), second_by_command: bool) {
    let dirs = Dirs::new(name);
    let dir = dirs.vault("Vault", &["Alpha", "Beta", "Gamma"]);
    let mut app = app_with(&[&dir]);
    assert!(app.open_vault(dir.clone()));
    *app.core.vault.watch_mut() = None;
    arrange(&mut app);
    let mut win = Window::new();
    let files = |dir: &Path| {
        let mut names: Vec<String> = fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(".md"))
            .collect();
        names.sort();
        names
    };

    win.click_text(&mut app, "Beta");
    win.type_over(&mut app, "Second");
    assert_eq!(
        files(&dir),
        ["Alpha.md", "Beta.md", "Gamma.md"],
        "{name}: nothing is renamed while typing"
    );
    let shown: Vec<String> = win
        .run(&mut app, vec![])
        .into_iter()
        .map(|(t, _)| t)
        .collect();
    assert!(
        shown.contains(&"Second".to_string()),
        "{name}: the typed title is gone"
    );
    assert!(
        shown.contains(&"Alpha".to_string()),
        "{name}: the other note lost its title"
    );

    // on to the other note's title: the first is renamed, the second takes the typing
    if second_by_command {
        win.enter(&mut app);
        assert_eq!(files(&dir), ["Alpha.md", "Gamma.md", "Second.md"], "{name}");
        let ctx = win.ctx.clone();
        app.apply(Act::RenameCurrent, &ctx);
        win.run(&mut app, vec![]);
        win.run(&mut app, vec![]);
    } else {
        win.click_text(&mut app, "Alpha");
        assert_eq!(
            files(&dir),
            ["Alpha.md", "Gamma.md", "Second.md"],
            "{name}: the click away renames the note that was edited"
        );
    }
    win.type_over(&mut app, "First");
    assert_eq!(files(&dir), ["Alpha.md", "Gamma.md", "Second.md"], "{name}");
    let shown: Vec<String> = win
        .run(&mut app, vec![])
        .into_iter()
        .map(|(t, _)| t)
        .collect();
    assert!(
        shown.contains(&"First".to_string()) && shown.contains(&"Second".to_string()),
        "{name}: {shown:?}"
    );
    win.enter(&mut app);
    assert_eq!(files(&dir), ["First.md", "Gamma.md", "Second.md"], "{name}");
    assert_eq!(
        fs::read_to_string(dir.join("First.md")).unwrap(),
        "in Vault"
    );
    assert!(app.error.is_none(), "{name}: {:?}", app.error);
}

#[test]
fn titles_in_a_split_keep_their_own_text() {
    for down in [false, true] {
        let arrange: fn(&mut App) = if down {
            |app| split(app, true)
        } else {
            |app| split(app, false)
        };
        titles_keep_their_own_text(
            if down { "split-down" } else { "split-right" },
            arrange,
            false,
        );
    }
    fn split(app: &mut App, down: bool) {
        app.open("Alpha.md".into(), false);
        app.split(down);
        app.open("Beta.md".into(), false);
    }
}

#[test]
fn titles_in_stacked_tabs_keep_their_own_text() {
    titles_keep_their_own_text(
        "stacked",
        |app| {
            app.open("Alpha.md".into(), false);
            app.open("Beta.md".into(), true);
            app.stacked = true;
        },
        false,
    );
}

/// The note in its own window is typed in while the main window draws another; “Rename” in
/// the main window then goes to the note there.
#[test]
fn titles_in_a_popout_keep_their_own_text() {
    titles_keep_their_own_text(
        "popout",
        |app| {
            app.open("Beta.md".into(), false);
            app.pop_out();
            app.open("Alpha.md".into(), false);
        },
        true,
    );
}

/// “Rename” puts the keyboard into the title of the note where the keys go, not into the
/// first note that happens to be drawn.
#[test]
fn rename_command_focuses_the_title_of_the_focused_pane() {
    let dirs = Dirs::new("rename-focus");
    let dir = dirs.vault("Vault", &["Alpha", "Beta"]);
    let mut app = app_with(&[&dir]);
    assert!(app.open_vault(dir.clone()));
    *app.core.vault.watch_mut() = None;
    app.open("Alpha.md".into(), false);
    app.split(false);
    app.open("Beta.md".into(), false);
    let mut win = Window::new();
    win.run(&mut app, vec![]);
    let ctx = win.ctx.clone();
    app.apply(Act::RenameCurrent, &ctx);
    win.run(&mut app, vec![]);
    win.type_over(&mut app, "Second");
    win.enter(&mut app);
    assert!(
        dir.join("Alpha.md").is_file()
            && dir.join("Second.md").is_file()
            && !dir.join("Beta.md").exists()
    );
}

#[test]
fn switching_vaults_while_typing_a_title_keeps_the_other_note_named() {
    let dirs = Dirs::new("switch-title");
    let one = dirs.vault("One", &["Plan"]);
    let two = dirs.vault("Two", &["Plan"]);
    let mut app = app_with(&[&one, &two]);
    app.switch_vault(one);
    let mut win = Window::new();
    win.click_text(&mut app, "Plan");
    win.type_over(&mut app, "Draft");
    assert!(app.titles.values().any(|s| s == "Draft"));
    app.switch_vault(two.clone());
    win.run(&mut app, vec![]);
    win.enter(&mut app);
    assert!(two.join("Plan.md").is_file());
    assert!(!two.join("Draft.md").exists());
}

fn undo_key() -> egui::Event {
    egui::Event::Key {
        key: Key::Z,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::COMMAND,
    }
}

fn text(app: &App, rel: &str) -> String {
    app.core.vault.note(Path::new(rel)).unwrap().text.clone()
}

/// What an editor holds of a note (its undo history, its selection) and what is folded in the
/// note stay in the vault: the note of the same path in the next one starts with none of it.
#[test]
fn editor_state_does_not_pass_to_the_same_path_in_another_vault() {
    for (i, mode) in [Mode::Source, Mode::Live].into_iter().enumerate() {
        let (one, mut app) = Vault::open(
            &format!("editor-vault-one-{i}"),
            &[("Plan.md", b"first body")],
        );
        let (two, _) = Vault::open(
            &format!("editor-vault-two-{i}"),
            &[("Plan.md", b"second and longer body")],
        );
        let p = Path::new("Plan.md");
        app.open(p.into(), false);
        app.core.ws.tabs[app.core.ws.active].mode = mode;
        let mut win = Window::new();
        let ctx = win.ctx.clone();
        win.click_text(&mut app, "first body");
        win.run(
            &mut app,
            vec![egui::Event::Key {
                key: Key::A,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::COMMAND,
            }],
        );
        win.run(&mut app, vec![]);
        assert_eq!(app.selected_range(&ctx), Some((0, 10)), "mode {i}");
        win.type_over(&mut app, "edited body");
        assert_eq!(text(&app, "Plan.md"), "edited body", "mode {i}");
        win.run(
            &mut app,
            vec![egui::Event::Key {
                key: Key::A,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::COMMAND,
            }],
        );
        win.run(&mut app, vec![]);
        assert_eq!(app.selected_range(&ctx), Some((0, 11)), "mode {i}");
        app.apply(Act::Fold(0), &ctx);
        assert!(!app.folds.is_empty());

        assert!(app.switch_vault(two.0.clone()));
        *app.core.vault.watch_mut() = None;
        app.open(p.into(), false);
        app.core.ws.tabs[app.core.ws.active].mode = mode;
        assert!(
            app.folds.is_empty(),
            "nothing is folded in the other vault's note"
        );
        win.run(&mut app, vec![]);
        win.run(&mut app, vec![]);
        assert_eq!(
            app.selected_range(&ctx),
            None,
            "mode {i}: the selection was the other note's"
        );
        win.click_text(&mut app, "second and longer body");
        for _ in 0..3 {
            win.run(&mut app, vec![undo_key()]);
        }
        assert_eq!(
            text(&app, "Plan.md"),
            "second and longer body",
            "mode {i}: undo has nothing of the other vault to put here"
        );
        drop(one);
    }
}

/// Undo and the folds go along with a note that is renamed, and end with a note that goes:
/// one made at a path that was used before has neither.
#[test]
fn editor_state_follows_a_renamed_note_and_ends_with_a_removed_one() {
    let (vault, mut app) = Vault::open("editor-rename", &[("Plan.md", b"# Head\nfirst body")]);
    app.open("Plan.md".into(), false);
    app.core.ws.tabs[app.core.ws.active].mode = Mode::Source;
    let mut win = Window::new();
    let ctx = win.ctx.clone();
    win.click_text(&mut app, "# Head\nfirst body");
    win.type_over(&mut app, "# Head\nedited body");
    app.apply(Act::Fold(0), &ctx);
    app.rename("Plan.md".into(), "Draft".into());
    assert!(
        vault.0.join("Draft.md").is_file() && app.error.is_none(),
        "{:?}",
        app.error
    );
    assert_eq!(
        app.folds
            .iter()
            .map(|(k, v)| (k.as_path(), v.as_slice()))
            .collect::<Vec<_>>(),
        [(Path::new("Draft.md"), &[0][..])]
    );
    win.run(&mut app, vec![]);
    win.run(&mut app, vec![undo_key()]);
    win.run(&mut app, vec![]);
    assert_eq!(
        text(&app, "Draft.md"),
        "# Head\nfirst body",
        "the history is the renamed note's still"
    );

    // another note at the first name; then the renamed one goes, and one is made in its place
    let undo_changes_nothing = |app: &mut App, win: &mut Window, rel: &str, body: &str| {
        fs::write(vault.0.join(rel), body).unwrap();
        app.rescan();
        app.open(rel.into(), false);
        app.core.ws.tabs[app.core.ws.active].mode = Mode::Source;
        assert!(!app.folds.contains_key(Path::new(rel)), "{rel}");
        win.click_text(app, body);
        for _ in 0..3 {
            win.run(app, vec![undo_key()]);
        }
        assert_eq!(text(app, rel), body, "{rel}");
    };
    undo_changes_nothing(&mut app, &mut win, "Plan.md", "# Head\nanother note");
    app.open("Draft.md".into(), false);
    win.click_text(&mut app, "# Head\nfirst body");
    win.type_over(&mut app, "# Head\nsoon gone");
    app.flush();
    app.trash("Draft.md".into());
    assert!(!vault.0.join("Draft.md").exists() && app.folds.is_empty());
    undo_changes_nothing(&mut app, &mut win, "Draft.md", "# Head\nmade anew");
}

/// The same note in two panes: what is typed goes into the note once, each pane has its own
/// selection, and undo in one pane does not take back what was typed in the other since.
#[test]
fn panes_on_one_note_have_their_own_selection_and_undo_leaves_the_other_panes_edits() {
    let (_vault, mut app) = Vault::open("editor-panes", &[("Plan.md", b"body")]);
    app.open("Plan.md".into(), false);
    app.core.ws.tabs[app.core.ws.active].mode = Mode::Source;
    app.split(false);
    let mut win = Window::new();
    let ctx = win.ctx.clone();
    // where the note's text stands in the left and in the right pane
    let editors = |win: &mut Window, app: &mut App, body: &str| {
        win.run(app, vec![]);
        let mut at: Vec<Pos2> = win
            .run(app, vec![])
            .iter()
            .filter(|(t, _)| t == body)
            .map(|(_, r)| r.center())
            .collect();
        at.sort_by(|a, b| a.x.total_cmp(&b.x));
        assert_eq!(at.len(), 2, "{body:?} in both panes");
        (at[0], at[1])
    };
    let (_, right) = editors(&mut win, &mut app, "body");
    win.click(&mut app, right);
    assert_eq!(app.focus, 1);
    win.type_over(&mut app, "right");
    assert_eq!(
        text(&app, "Plan.md"),
        "right",
        "typed once, into the pane that has the keys"
    );
    win.run(
        &mut app,
        vec![egui::Event::Key {
            key: Key::A,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::COMMAND,
        }],
    );
    win.run(&mut app, vec![]);
    assert_eq!(app.selected_range(&ctx), Some((0, 5)));

    let (left, right) = editors(&mut win, &mut app, "right");
    win.click(&mut app, left);
    assert_eq!(app.focus, 0);
    assert_eq!(
        app.selected_range(&ctx),
        None,
        "the selection of the right pane is not the left one's"
    );
    win.run(
        &mut app,
        vec![egui::Event::Key {
            key: Key::End,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::COMMAND,
        }],
    );
    win.run(&mut app, vec![egui::Event::Text(" and left".into())]);
    win.run(&mut app, vec![]);
    assert_eq!(text(&app, "Plan.md"), "right and left");

    win.click(&mut app, right);
    assert_eq!(app.focus, 1);
    for _ in 0..3 {
        win.run(&mut app, vec![undo_key()]);
    }
    assert_eq!(
        text(&app, "Plan.md"),
        "right and left",
        "the right pane's history ended where the left one typed"
    );
}

/// The same note in two panes in Live Preview, a block edited in each, one after the other:
/// the selection asked for is the one of the pane the keys go to, in the block edited there.
/// The pane that edited before keeps what its editor selected, and that is no selection of
/// the block the other pane edits now. Clicks, keys and commands go to the pane clicked last.
#[test]
fn live_panes_on_one_note_each_select_and_type_in_their_own_block() {
    let (vault, mut app) = Vault::open("live-panes", &[("Plan.md", b"alpha line\n\nbeta line")]);
    app.open("Plan.md".into(), false);
    app.core.ws.tabs[app.core.ws.active].mode = Mode::Live;
    app.split(false);
    let mut win = Window::new();
    let ctx = win.ctx.clone();
    let key = |key: Key, modifiers: Modifiers| egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    };
    // where a line stands in the left and in the right pane
    let at = |win: &mut Window, app: &mut App, line: &str| {
        win.run(app, vec![]);
        let mut at: Vec<Pos2> = win
            .run(app, vec![])
            .iter()
            .filter(|(t, _)| t == line)
            .map(|(_, r)| r.center())
            .collect();
        at.sort_by(|a, b| a.x.total_cmp(&b.x));
        assert_eq!(at.len(), 2, "{line:?} in both panes");
        (at[0], at[1])
    };
    // the first `n` characters of the block that is edited
    let select = |win: &mut Window, app: &mut App, n: usize| {
        win.run(app, vec![key(Key::Home, Modifiers::NONE)]);
        for _ in 0..n {
            win.run(app, vec![key(Key::ArrowRight, Modifiers::SHIFT)]);
        }
        win.run(app, vec![]);
    };

    let (left, _) = at(&mut win, &mut app, "alpha line");
    win.click(&mut app, left);
    assert_eq!(
        (app.focus, app.live_edit.clone()),
        (0, Some(("Plan.md".into(), 0, 1)))
    );
    select(&mut win, &mut app, 5);
    assert_eq!(app.selected_range(&ctx), Some((0, 5)));

    let (_, right) = at(&mut win, &mut app, "beta line");
    win.click(&mut app, right);
    assert_eq!(
        (app.focus, app.live_edit.clone()),
        (1, Some(("Plan.md".into(), 2, 1)))
    );
    assert_eq!(
        app.selected_range(&ctx),
        None,
        "nothing is selected in the right pane yet"
    );
    select(&mut win, &mut app, 9);
    assert_eq!(app.selected_range(&ctx), Some((12, 21)));
    // asked of the left pane, as while it is drawn: its editor's selection is of "alpha line"
    (app.in_panes, app.pane_key) = (true, 0);
    assert_eq!(
        app.selected_range(&ctx),
        None,
        "five characters of the other pane's block are not selected"
    );
    (app.in_panes, app.pane_key) = (false, 0);
    // a command works on the selection of the pane that has the keys
    app.extract_selection(&ctx);
    assert_eq!(text(&app, "Plan.md"), "alpha line\n\n[[beta line]]");
    assert_eq!(
        fs::read_to_string(vault.0.join("beta line.md")).unwrap(),
        "beta line"
    );

    // back in the left pane: keys and text go to its block, and to nothing else
    let (left, _) = at(&mut win, &mut app, "alpha line");
    win.click(&mut app, left);
    assert_eq!(
        (app.focus, app.live_edit.clone()),
        (0, Some(("Plan.md".into(), 0, 1)))
    );
    win.run(&mut app, vec![key(Key::End, Modifiers::NONE)]);
    win.run(&mut app, vec![egui::Event::Text("!".into())]);
    win.run(&mut app, vec![]);
    assert_eq!(text(&app, "Plan.md"), "alpha line!\n\n[[beta line]]");
    assert_eq!(app.selected_range(&ctx), None);
    select(&mut win, &mut app, 5);
    assert_eq!(app.selected_range(&ctx), Some((0, 5)));
}

/// The files of a vault, by name.
fn files_of(vault: &Vault) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(&vault.0)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

/// The note of `text` drawn in the window in `mode`, beside a note `Book`: the texts painted.
fn drawn_with_book(
    name: &str,
    text: &str,
    mode: Mode,
) -> (Vault, App, Window, Vec<(String, Rect)>) {
    let (vault, mut app) = Vault::open(
        name,
        &[
            ("Welcome.md", text.as_bytes()),
            ("Book.md", b"the text of the book\n"),
        ],
    );
    app.open("Welcome.md".into(), false);
    app.core.ws.tabs[app.core.ws.active].mode = mode;
    let mut win = Window::new();
    win.run(&mut app, vec![]);
    let shown = win.run(&mut app, vec![]);
    (vault, app, win, shown)
}

/// Whether two texts stand in one column of a table (their left edges, as the glyphs allow).
fn one_column(a: Rect, b: Rect) -> bool {
    (a.left() - b.left()).abs() < 6.0
}

/// A link with a label in a table, its pipe escaped as a table asks (`[[Book\|Read this]]`),
/// is drawn as one cell that shows the label, below the header of its column, and a click on
/// it opens the note it names: the one that is there, and no note is made. (It was drawn as
/// two columns, `[[Book\` and `Read this]]`, with nothing to click.) In the reading view and
/// in the live preview.
#[test]
fn a_link_with_a_label_in_a_table_is_one_cell_and_a_click_opens_its_note() {
    for mode in [Mode::Reading, Mode::Live] {
        let (vault, mut app, mut win, shown) = drawn_with_book(
            "alias-table",
            "| Title | Value |\n| --- | --- |\n| one | [[Book\\|Read this]] |\n",
            mode,
        );
        let (title, value, one, link) = (
            win.painted(&mut app, "Title"),
            win.painted(&mut app, "Value"),
            win.painted(&mut app, "one"),
            win.painted(&mut app, "Read this"),
        );
        assert!(
            one_column(title, one) && one_column(value, link) && !one_column(one, link),
            "{mode:?}: {title:?} {value:?} {one:?} {link:?}"
        );
        assert!(
            (one.center().y - link.center().y).abs() < 6.0 && link.left() > one.right(),
            "{mode:?}: {one:?} {link:?}"
        );
        // nothing of the source is left over as text, and no third column
        assert!(
            !shown
                .iter()
                .any(|(t, _)| t.contains("[[") || t.contains("]]") || t.contains('\\')),
            "{mode:?}: {:?}",
            shown.iter().map(|(t, _)| t).collect::<Vec<_>>()
        );
        assert_eq!(
            app.core
                .vault
                .backlinks(Path::new("Book.md"))
                .iter()
                .map(|n| rel_str(&n.rel))
                .collect::<Vec<_>>(),
            ["Welcome.md"]
        );

        win.click_text(&mut app, "Read this");
        assert_eq!(
            (app.current(), app.error.is_none()),
            (Some(PathBuf::from("Book.md")), true),
            "{mode:?}"
        );
        let shown = win.run(&mut app, vec![]);
        assert!(
            shown.iter().any(|(t, _)| t == "the text of the book"),
            "{mode:?}: {:?}",
            shown.iter().map(|(t, _)| t).collect::<Vec<_>>()
        );
        app.flush();
        assert_eq!(
            (
                files_of(&vault),
                fs::read_to_string(vault.0.join("Book.md")).unwrap()
            ),
            (
                vec!["Book.md".to_string(), "Welcome.md".to_string()],
                "the text of the book\n".to_string()
            ),
            "{mode:?}"
        );
    }
}

/// The cells of a table as the window draws them: an escaped pipe is a pipe of its cell (in
/// text, in code, in the label of a link), backslashes beside a pipe are counted in pairs,
/// an empty cell stands where it is written. A pipe that is not escaped splits as it did,
/// in code and in a link too: that link is two cells of text.
#[test]
fn the_cells_of_a_table_are_drawn_split_at_the_pipes_that_are_not_escaped() {
    let text = "| Title | Value | More |\n|:--|--:|:-:|\n| a \\| b | `x\\|y` | [[Book#Part\\|p \\| q]] |\n| C:\\\\| end\\\\\\| | C:\\dir\\ |\n|| mid ||\n| **bold** | [[Book#Part]] | [web](https://example.com)\n\ntext between\n\n| `u|v` | [[Book|Split]] |\n";
    let (vault, mut app, mut win, shown) = drawn_with_book("table-cells", text, Mode::Reading);
    let heads = [
        win.painted(&mut app, "Title"),
        win.painted(&mut app, "Value"),
        win.painted(&mut app, "More"),
    ];
    assert!(
        heads[0].right() < heads[1].left() && heads[1].right() < heads[2].left(),
        "{heads:?}"
    );
    let rows: [[&str; 3]; 4] = [
        ["a | b", "x|y", "p | q"],
        ["C:\\\\", "end\\\\|", "C:\\dir\\"],
        ["", "mid", ""],
        ["bold", "Book > Part", "web"],
    ];
    let mut below = heads[0].bottom();
    for row in rows {
        let cells: Vec<(usize, Rect)> = row
            .iter()
            .enumerate()
            .filter(|(_, t)| !t.is_empty())
            .map(|(c, t)| (c, win.painted(&mut app, t)))
            .collect();
        for (c, at) in &cells {
            assert!(
                one_column(heads[*c], *at),
                "{:?} is not in column {c}: {at:?}, {heads:?}",
                row[*c]
            );
            assert!(
                at.top() > below - 6.0 && (at.center().y - cells[0].1.center().y).abs() < 6.0,
                "{row:?}: {at:?}"
            );
        }
        below = cells[0].1.bottom();
    }
    // the rule below the header is no row, and none of its dashes is text
    assert!(
        !shown
            .iter()
            .any(|(t, _)| t.contains("--") || t.contains(":-")),
        "{:?}",
        shown.iter().map(|(t, _)| t).collect::<Vec<_>>()
    );
    // not escaped: the code and the link are cut in two, four cells of text in one row
    let halves = ["`u", "v`", "[[Book", "Split]]"].map(|t| win.painted(&mut app, t));
    assert!(
        halves
            .windows(2)
            .all(|w| w[0].right() < w[1].left() && (w[0].center().y - w[1].center().y).abs() < 6.0),
        "{halves:?}"
    );
    // the link of a cell leads into the section it names, of the note that is there
    win.click_text(&mut app, "p | q");
    assert_eq!(
        (app.current(), app.error.is_none()),
        (Some(PathBuf::from("Book.md")), true)
    );
    assert_eq!(files_of(&vault), ["Book.md", "Welcome.md"]);
    // what is left of the link that was cut in two opens nothing and makes nothing
    app.open("Welcome.md".into(), false);
    app.core.ws.tabs[app.core.ws.active].mode = Mode::Reading;
    for half in ["[[Book", "Split]]"] {
        win.click_text(&mut app, half);
        assert_eq!(
            (app.current(), files_of(&vault)),
            (
                Some(PathBuf::from("Welcome.md")),
                vec!["Book.md".to_string(), "Welcome.md".to_string()]
            ),
            "{half}"
        );
    }
}

/// A link in a list item, on a row the item wraps to, opens its note in the reading view and
/// in the live preview. A click on the text beside it does nothing in the reading view; in
/// the live preview it opens the item in the editor with the cursor before the character
/// clicked.
#[test]
fn a_link_and_the_text_on_the_wrapped_row_of_a_list_item_answer_a_click() {
    let note = format!(
        "- an item with {}marker [[Book|the book]] at its end\n",
        "many words ".repeat(20)
    );
    for mode in [Mode::Reading, Mode::Live] {
        let (vault, mut app, mut win, _) = drawn_with_book("item-rows", &note, mode);
        let (item, marker) = (win.at(&mut app, "an item"), win.at(&mut app, "marker"));
        assert!(marker.y > item.y + 10.0, "{mode:?}: the item wraps");
        win.click(&mut app, marker);
        win.run(&mut app, vec![egui::Event::Text("|".into())]);
        win.run(&mut app, vec![]);
        let typed = note.replace("marker", "|marker");
        assert_eq!(
            (app.current(), text(&app, "Welcome.md")),
            (
                Some(PathBuf::from("Welcome.md")),
                if mode == Mode::Live {
                    typed
                } else {
                    note.clone()
                }
            ),
            "{mode:?}"
        );
        // (out of the editor again)
        win.run(
            &mut app,
            vec![egui::Event::Key {
                key: Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
        );
        let book = win.at(&mut app, "the book");
        win.click(&mut app, book);
        assert_eq!(
            (app.current(), app.error.is_none()),
            (Some(PathBuf::from("Book.md")), true),
            "{mode:?}"
        );
        assert_eq!(files_of(&vault), ["Book.md", "Welcome.md"], "{mode:?}");
    }
}

/// Outside a table a link with a label is what it was, and the spelling of a table means the
/// same there: a click on either opens the note, and none called `Book\` is made.
#[test]
fn a_link_with_a_label_outside_a_table_opens_its_note_in_either_spelling() {
    let text = "Plain [[Book|Read this]], escaped [[Book\\|As in a table]], bare [[Book]].\n\n- item [[Book|In a list]]\n";
    for label in ["Read this", "As in a table", "In a list"] {
        let (vault, mut app, mut win, _) = drawn_with_book("alias-outside", text, Mode::Reading);
        for l in [
            "Plain ",
            "Read this",
            ", escaped ",
            "As in a table",
            ", bare ",
            "In a list",
        ] {
            win.painted(&mut app, l);
        }
        win.click_text(&mut app, label);
        assert_eq!(
            (app.current(), app.error.is_none()),
            (Some(PathBuf::from("Book.md")), true),
            "{label}"
        );
        assert_eq!(files_of(&vault), ["Book.md", "Welcome.md"], "{label}");
        assert_eq!(
            app.core.vault.note(Path::new("Welcome.md")).unwrap().links,
            ["Book"; 4]
        );
    }
}

/// A link is of the cell it is drawn in. Backticks in the cells beside it are no code around
/// it: it is drawn as a link, counted as one to its note, opened by a click and renamed with
/// the note (it was left behind: a link to a note that is no more). What a `|` cuts in two
/// is text in two cells, which a rename leaves as it is written (it wrote the new name into
/// it). The row in a fenced block is code, the line below a row a paragraph of its own. In
/// the reading view and in the live preview.
#[test]
fn a_link_of_a_table_is_counted_and_renamed_in_the_cell_it_is_drawn_in() {
    let text = concat!(
        "| Title | Value | More |\n",
        "| --- | --- | --- |\n",
        "| a ` | [[Book\\|Read this]] | ` z |\n",
        "| é \\| ü | [[Book\\|p \\| q \\| r]] | `[[Book\\|code]]` |\n",
        "| cut | [[Book|Halved]] | open ` |\n",
        "below [[Book|the row]] ` tick\n",
        "\n",
        "```\n",
        "| in | [[Book\\|a fence]] |\n",
        "```\n",
    );
    let renamed = concat!(
        "| Title | Value | More |\n",
        "| --- | --- | --- |\n",
        "| a ` | [[Novel\\|Read this]] | ` z |\n",
        "| é \\| ü | [[Novel\\|p \\| q \\| r]] | `[[Book\\|code]]` |\n",
        "| cut | [[Book|Halved]] | open ` |\n",
        "below [[Novel|the row]] ` tick\n",
        "\n",
        "```\n",
        "| in | [[Book\\|a fence]] |\n",
        "```\n",
    );
    for mode in [Mode::Reading, Mode::Live] {
        for label in ["Read this", "p | q | r", "the row"] {
            let (vault, mut app, mut win, _) = drawn_with_book("cell-links", text, mode);
            // one row: the link between the two cells that have a backtick each
            let (left, link, right) = (
                win.painted(&mut app, "a `"),
                win.painted(&mut app, "Read this"),
                win.painted(&mut app, "` z"),
            );
            assert!(
                one_column(win.painted(&mut app, "Value"), link)
                    && left.right() < link.left()
                    && link.right() < right.left(),
                "{mode:?}: {left:?} {link:?} {right:?}"
            );
            for t in ["[[Book", "Halved]]", "[[Book|code]]"] {
                win.painted(&mut app, t);
            }
            assert_eq!(
                app.core.vault.note(Path::new("Welcome.md")).unwrap().links,
                ["Book"; 3],
                "{mode:?}"
            );
            assert_eq!(
                app.core
                    .vault
                    .backlinks(Path::new("Book.md"))
                    .iter()
                    .map(|n| rel_str(&n.rel))
                    .collect::<Vec<_>>(),
                ["Welcome.md"]
            );
            // the halves of what the pipe cut open nothing (in the live preview a click on
            // text is the cursor in the source of its block: not asked here)
            if mode == Mode::Reading {
                win.click_text(&mut app, "Halved]]");
                assert_eq!(
                    (app.current(), files_of(&vault)),
                    (
                        Some(PathBuf::from("Welcome.md")),
                        vec!["Book.md".to_string(), "Welcome.md".to_string()]
                    )
                );
            }

            app.rename("Book.md".into(), "Novel".into());
            app.flush();
            assert_eq!(
                fs::read_to_string(vault.0.join("Welcome.md")).unwrap(),
                renamed,
                "{mode:?}"
            );
            assert_eq!(
                app.core.vault.note(Path::new("Welcome.md")).unwrap().links,
                ["Novel"; 3],
                "{mode:?}"
            );
            // each link leads to the note under its new name, and none is made
            win.click_text(&mut app, label);
            assert_eq!(
                (app.current(), app.error.is_none()),
                (Some(PathBuf::from("Novel.md")), true),
                "{mode:?} {label}"
            );
            app.flush();
            assert_eq!(
                (
                    files_of(&vault),
                    fs::read_to_string(vault.0.join("Novel.md")).unwrap()
                ),
                (
                    vec!["Novel.md".to_string(), "Welcome.md".to_string()],
                    "the text of the book\n".to_string()
                ),
                "{mode:?} {label}"
            );
        }
    }
}

/// “⋯” beside a vault of the vault screen opens its menu: the click is the button's, not
/// the row's, which would open the vault. Beside the button the row opens the vault as ever.
#[test]
fn the_options_of_a_vault_open_a_menu_and_not_the_vault() {
    let dirs = Dirs::new("vault-menu");
    let lone = dirs.vault("Lone", &["A"]);
    let mut app = app_with(&[&lone]);
    let (ctx, p) = (egui::Context::default(), pal(true));
    let mut acts = vec![];
    let mut draw = |ui: &mut egui::Ui| app.vault_manager(ui, &p, &mut acts);
    frame(&ctx, vec![], "Lone", &mut draw);
    let name = frame(&ctx, vec![], "Lone", &mut draw).expect("the vault is listed");
    // (the button is the last 28 points of the row, in a list 340 wide with 12 + 4 around it)
    let click = |ctx: &egui::Context, pos: Pos2, draw: &mut dyn FnMut(&mut egui::Ui)| {
        let mut draw = |ui: &mut egui::Ui| draw(ui);
        frame(ctx, vec![egui::Event::PointerMoved(pos)], "", &mut draw);
        for pressed in [true, false] {
            frame(
                ctx,
                vec![egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                }],
                "",
                &mut draw,
            );
        }
    };
    click(&ctx, Pos2::new(310.0, name.y), &mut draw);
    assert!(
        frame(&ctx, vec![], "Remove from list", &mut draw).is_some(),
        "the menu is not shown"
    );
    drop(draw);
    assert!(
        acts.is_empty(),
        "the click on the button did more than open its menu"
    );
    let mut draw = |ui: &mut egui::Ui| app.vault_manager(ui, &p, &mut acts);
    click(&ctx, Pos2::new(700.0, 650.0), &mut draw);
    click(&ctx, name, &mut draw);
    drop(draw);
    assert!(
        matches!(&acts[..], [Act::SwitchVault(v)] if *v == lone),
        "the row opens its vault"
    );
}

/// The menu of a vault of the vault screen offers its preferences: a panel with the
/// folders of that vault and its own git sign-in, which stands before all else while it
/// is open. Closed with nothing changed, it sets nothing.
#[test]
fn the_preferences_of_a_vault_are_reached_from_its_menu() {
    let dirs = Dirs::new("vault-prefs");
    let lone = dirs.vault("Lone", &["A"]);
    let mut app = app_with(&[&lone]);
    let (ctx, p) = (egui::Context::default(), pal(true));
    let mut acts = vec![];
    let click = |ctx: &egui::Context, pos: Pos2, draw: &mut dyn FnMut(&mut egui::Ui)| {
        let mut draw = |ui: &mut egui::Ui| draw(ui);
        frame(ctx, vec![egui::Event::PointerMoved(pos)], "", &mut draw);
        for pressed in [true, false] {
            frame(
                ctx,
                vec![egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                }],
                "",
                &mut draw,
            );
        }
    };
    let mut draw = |ui: &mut egui::Ui| app.vault_manager(ui, &p, &mut acts);
    frame(&ctx, vec![], "Lone", &mut draw);
    let name = frame(&ctx, vec![], "Lone", &mut draw).expect("the vault is listed");
    click(&ctx, Pos2::new(310.0, name.y), &mut draw);
    let entry =
        frame(&ctx, vec![], "Preferences…", &mut draw).expect("the menu offers the preferences");
    click(&ctx, entry, &mut draw);
    drop(draw);
    assert!(
        matches!(&acts[..], [Act::VaultPrefs(Some(v))] if *v == lone),
        "the entry asks for the preferences of its vault"
    );
    app.apply(acts.remove(0), &ctx);
    assert!(
        app.vault_prefs
            .as_ref()
            .is_some_and(|form| form.vault == lone)
            && app.modal_open()
    );
    let mut draw = |ui: &mut egui::Ui| app.vault_prefs_ui(ui.ctx(), &p, &mut acts);
    frame(&ctx, vec![], "Folders", &mut draw);
    for shown in [
        "Template folder location",
        "Default location for new attachments",
        "Folder for unique notes",
        "Git sign-in",
    ] {
        assert!(
            frame(&ctx, vec![], shown, &mut draw).is_some(),
            "{shown} is not shown"
        );
    }
    let close = frame(&ctx, vec![], "Close", &mut draw).expect("the panel is closed with a button");
    click(&ctx, close, &mut draw);
    drop(draw);
    assert!(
        app.vault_prefs.is_none() && acts.is_empty(),
        "closed with nothing typed: {}",
        acts.len()
    );
}
