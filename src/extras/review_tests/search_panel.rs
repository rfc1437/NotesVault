//! The search panel keeps what it found for its query and brings it up to date with each
//! change (PERFPLAN.md, step 2.5): what it shows is what a search of the vault as it is now
//! finds, after every kind of change; a search of the vault on a thread says so meanwhile,
//! shows nothing of before, and leaves the field as it is. The counts are in `frame_counts`.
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

/// The texts the frame painted in the left sidebar, top to bottom.
fn panel(w: &mut Window, app: &mut App, events: Vec<egui::Event>) -> Vec<String> {
    let mut seen = w.run(app, events);
    seen.retain(|(_, r)| r.right() < app.left_w + 40.0);
    seen.sort_by(|a, b| a.1.top().total_cmp(&b.1.top()));
    seen.into_iter().map(|(t, _)| t).collect()
}

/// The panel once the searches begun are done (each frame lets the threads finish first).
fn settled(w: &mut Window, app: &mut App) -> Vec<String> {
    for _ in 0..3 {
        panel(w, app, vec![]);
        crate::loads::settle();
    }
    panel(w, app, vec![])
}

/// The names of the notes the panel shows as found (each result starts with its name).
fn found(shown: &[String]) -> Vec<String> {
    let mut names: Vec<String> = shown
        .iter()
        .filter(|t| t.starts_with("Note") || t.starts_with("Renamed") || t.starts_with("Other"))
        .cloned()
        .collect();
    names.sort();
    names
}

/// What a search of the vault as it is now finds for `query`: the names of the notes.
fn searched(app: &App, query: &str) -> Vec<String> {
    let mut names: Vec<String> = app
        .core
        .vault
        .search_hits(query)
        .iter()
        .map(|(i, _)| app.core.vault.notes()[*i].name.clone())
        .collect();
    names.sort();
    names
}

fn notes(n: usize) -> Vec<(String, Vec<u8>)> {
    (0..n)
        .map(|i| {
            let text = if i % 2 == 0 {
                format!("# Note {i}\n\nAn apple, a pear.\n")
            } else {
                format!("# Note {i}\n\nOnly a pear.\n")
            };
            (format!("Note {i}.md"), text.into_bytes())
        })
        .collect()
}

fn open(name: &str, n: usize) -> (Vault, App) {
    let notes = notes(n);
    let files: Vec<(&str, &[u8])> = notes
        .iter()
        .map(|(f, t)| (f.as_str(), t.as_slice()))
        .collect();
    let (vault, mut app) = Vault::open(name, &files);
    app.left = true;
    app.left_view = LeftView::Search;
    (vault, app)
}

/// A search of a vault that is not small runs on a thread: while it does, the panel says
/// *Searching…* below the field, shows nothing found before (also not the results of the
/// query before), and what is typed goes into the field in its order, which keeps the focus;
/// each letter begins the search of its query at once. Then it shows what the vault holds for
/// the query typed last.
#[test]
fn a_search_on_a_thread_says_so_and_leaves_the_field_as_it_is() {
    let _still = Still::new();
    let _thread = crate::search::in_frame_up_to(0);
    let (_vault, mut app) = open("search-thread", 12);
    let mut w = Window::new();
    let ctx = w.ctx.clone();
    app.apply(Act::Search(String::new()), &ctx);
    settled(&mut w, &mut app);
    let gate = crate::loads::hold();
    for c in ["a", "p", "p"] {
        let shown = panel(&mut w, &mut app, vec![egui::Event::Text(c.into())]);
        assert!(shown.iter().any(|t| t == "Searching…"), "{shown:?}");
        assert!(found(&shown).is_empty(), "{shown:?}");
    }
    assert_eq!(app.search, "app", "typed into the field, in order");
    drop(gate);
    let shown = settled(&mut w, &mut app);
    assert!(!shown.iter().any(|t| t == "Searching…"), "{shown:?}");
    assert_eq!(found(&shown), searched(&app, "app"));
    assert_eq!(found(&shown).len(), 6);
    // another query: nothing of the one before while it is searched for
    let gate = crate::loads::hold();
    let shown = panel(&mut w, &mut app, vec![egui::Event::Text("x".into())]);
    assert!(shown.iter().any(|t| t == "Searching…"), "{shown:?}");
    assert!(found(&shown).is_empty(), "{shown:?}");
    // back to the query before: searched for again (it was let go of)
    let shown = panel(
        &mut w,
        &mut app,
        vec![egui::Event::Key {
            key: egui::Key::Backspace,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }],
    );
    assert_eq!(app.search, "app");
    assert!(shown.iter().any(|t| t == "Searching…"), "{shown:?}");
    drop(gate);
    let shown = settled(&mut w, &mut app);
    assert_eq!(found(&shown), searched(&app, "app"));
    // the field had the focus all along
    let shown = panel(&mut w, &mut app, vec![egui::Event::Text("le".into())]);
    assert_eq!(app.search, "apple");
    assert!(shown.iter().any(|t| t == "apple"), "{shown:?}");
}

/// What is edited while the vault is searched on a thread is in what the search shows from the
/// frame it is back in: the notes edited meanwhile are searched again then.
#[test]
fn edits_made_while_the_vault_is_searched_are_in_its_result() {
    let _still = Still::new();
    let _thread = crate::search::in_frame_up_to(0);
    let (_vault, mut app) = open("search-meanwhile", 12);
    let mut w = Window::new();
    settled(&mut w, &mut app);
    let gate = crate::loads::hold();
    app.search = "apple".into();
    panel(&mut w, &mut app, vec![]);
    app.set_text(Path::new("Note 1.md"), "now an apple".into());
    app.set_text(Path::new("Note 2.md"), "no more".into());
    panel(&mut w, &mut app, vec![]);
    drop(gate);
    // (the frame the search is back in, which its thread asks for)
    crate::loads::settle();
    let shown = panel(&mut w, &mut app, vec![]);
    assert!(found(&shown).contains(&"Note 1".to_string()), "{shown:?}");
    assert!(!found(&shown).contains(&"Note 2".to_string()), "{shown:?}");
    assert_eq!(found(&shown), searched(&app, "apple"));
}

/// What the panel shows follows every change that makes it wrong, and is what a search of the
/// vault as it is then finds: an edit, a save, a rename, a note moved to the trash, a note made,
/// a file changed outside the app (read by a rescan), the vault read again, another vault
/// opened, another query. In a small vault (searched in the frame) and in one searched on a
/// thread.
#[test]
fn the_results_follow_every_change() {
    let _still = Still::new();
    for thread in [false, true] {
        let _thread = thread.then(|| crate::search::in_frame_up_to(0));
        let (vault, mut app) = open("search-changes", 10);
        let (other, _) = open("search-changes-other", 3);
        let mut w = Window::new();
        app.search = "apple".into();
        let check = |w: &mut Window, app: &mut App, what: &str| {
            let shown = settled(w, app);
            let query = app.search.clone();
            assert_eq!(found(&shown), searched(app, &query), "{what} ({thread})");
        };
        check(&mut w, &mut app, "searched");
        app.set_text(Path::new("Note 1.md"), "an apple now".into());
        check(&mut w, &mut app, "an edit");
        app.flush();
        check(&mut w, &mut app, "a save");
        app.rename(PathBuf::from("Note 2.md"), "Renamed".into());
        assert!(searched(&app, "apple").contains(&"Renamed".to_string()));
        check(&mut w, &mut app, "a rename");
        app.trash(PathBuf::from("Note 4.md"));
        check(&mut w, &mut app, "a note in the trash");
        fs::write(vault.0.join("Other note.md"), "an apple").unwrap();
        fs::write(vault.0.join("Note 6.md"), "no fruit").unwrap();
        app.rescan();
        assert!(searched(&app, "apple").contains(&"Other note".to_string()));
        check(&mut w, &mut app, "files made and changed outside");
        let scans = notes_core::test_hooks::VAULT_SCANS.get();
        app.rescan();
        check(&mut w, &mut app, "a rescan that finds nothing");
        assert_eq!(
            notes_core::test_hooks::VAULT_SCANS.get(),
            scans,
            "searched anew ({thread})"
        );
        fs::write(vault.0.join("Note 8.md"), "neither").unwrap();
        app.core_call(|c, d| ((), c.reread(d)), None);
        check(&mut w, &mut app, "the vault read again");
        app.search = "pear".into();
        check(&mut w, &mut app, "another query");
        app.search = "apple".into();
        app.open_vault(other.0.clone());
        *app.core.vault.watch_mut() = None;
        app.left_view = LeftView::Search;
        check(&mut w, &mut app, "another vault");
        assert_eq!(searched(&app, "apple").len(), 2);
    }
}

/// A click on a result opens its note, also on one scrolled to (the list draws what is in
/// sight only).
#[test]
fn a_click_on_a_result_scrolled_to_opens_it() {
    let _still = Still::new();
    let (_vault, mut app) = open("search-click", 120);
    let mut w = Window::new();
    app.search = "apple".into();
    settled(&mut w, &mut app);
    let wheel = egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: Vec2::new(0.0, -2000.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
        modifiers: Modifiers::NONE,
    };
    let at = Pos2::new(100.0, 400.0);
    w.run(&mut app, vec![egui::Event::PointerMoved(at)]);
    w.run(&mut app, vec![wheel]);
    // (until the list stands still: a wheel scrolls on for a while)
    let mut shown = w.run(&mut app, vec![]);
    for _ in 0..300 {
        let now = w.run(&mut app, vec![]);
        if now == shown {
            break;
        }
        shown = now;
    }
    let left = app.left_w;
    assert!(
        !shown.iter().any(|(t, r)| t == "Note 0" && r.right() < left),
        "scrolled away: {shown:?}"
    );
    let (name, rect) = shown
        .iter()
        .filter(|(t, r)| t.starts_with("Note ") && r.right() < app.left_w && r.top() > 300.0)
        .min_by(|a, b| a.1.top().total_cmp(&b.1.top()))
        .cloned()
        .expect("a result in sight");
    w.click(&mut app, rect.center());
    assert_eq!(app.current(), Some(PathBuf::from(format!("{name}.md"))));
}

/// Frames as egui is asked for them (by the app, or by a thread done: `asked`), until it is
/// asked for none: the texts of the left sidebar in the last one, if one was run.
fn asked_for(
    w: &mut Window,
    app: &mut App,
    asked: &std::sync::atomic::AtomicBool,
) -> Option<Vec<String>> {
    let mut shown = None;
    for _ in 0..30 {
        if !asked.swap(false, std::sync::atomic::Ordering::SeqCst) {
            return shown;
        }
        shown = Some(panel(w, app, vec![]));
    }
    panic!("frames asked for without end");
}

/// A window whose requests for a frame now (not after a while) set the flag it gives.
fn asking(w: &Window) -> std::sync::Arc<std::sync::atomic::AtomicBool> {
    let asked = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let flag = asked.clone();
    w.ctx.set_request_repaint_callback(move |info| {
        if info.delay.is_zero() {
            flag.store(true, std::sync::atomic::Ordering::SeqCst);
        }
    });
    asked
}

/// What a search on a thread finds is drawn in a frame egui is asked for once it is back:
/// no frame runs here but those asked for.
#[test]
fn what_a_thread_found_is_drawn_in_the_frames_asked_for() {
    let _still = Still::new();
    let _thread = crate::search::in_frame_up_to(0);
    let (_vault, mut app) = open("search-asked", 12);
    let mut w = Window::new();
    let asked = asking(&w);
    settled(&mut w, &mut app);
    let gate = crate::loads::hold();
    app.search = "apple".into();
    let shown = panel(&mut w, &mut app, vec![]);
    assert!(shown.iter().any(|t| t == "Searching…"), "{shown:?}");
    if let Some(shown) = asked_for(&mut w, &mut app, &asked) {
        assert!(shown.iter().any(|t| t == "Searching…"), "{shown:?}");
    }
    drop(gate);
    crate::loads::settle();
    let shown = asked_for(&mut w, &mut app, &asked).expect("a frame asked for by the thread");
    assert!(!shown.iter().any(|t| t == "Searching…"), "{shown:?}");
    assert_eq!(found(&shown), searched(&app, "apple"));
}

/// A note with more text than is searched in a frame is searched on a thread when it is
/// edited, alone: the other results stay as they are, the note says *Searching…* where its
/// lines go meanwhile (not its lines of before), and its lines come in the frames asked for.
#[test]
fn a_large_note_edited_is_searched_alone_on_a_thread() {
    let _still = Still::new();
    let mut files = notes(10);
    let big = |s: &str| format!("# Big\n\n{s}\n{}\n", "x".repeat(256 * 1024));
    files.push(("Big.md".into(), big("an apple").into_bytes()));
    let files: Vec<(&str, &[u8])> = files
        .iter()
        .map(|(f, t)| (f.as_str(), t.as_slice()))
        .collect();
    let (_vault, mut app) = Vault::open("search-big", &files);
    app.left = true;
    app.left_view = LeftView::Search;
    let mut w = Window::new();
    let asked = asking(&w);
    app.search = "apple".into();
    let shown = settled(&mut w, &mut app);
    assert!(shown.iter().any(|t| t == "an apple"), "{shown:?}");
    let others = found(&shown);
    assert_eq!(others.len(), 5);
    let mut before = "an apple";
    for (k, line) in ["one apple", "two apples", "three apples"]
        .into_iter()
        .enumerate()
    {
        let gate = crate::loads::hold();
        let scans = notes_core::test_hooks::VAULT_SCANS.get();
        app.set_text(Path::new("Big.md"), big(line));
        let shown = panel(&mut w, &mut app, vec![]);
        assert_eq!(notes_core::test_hooks::VAULT_SCANS.get(), scans, "edit {k}");
        assert_eq!(found(&shown), others, "edit {k}: the others stay");
        assert!(shown.iter().any(|t| t == "Big"), "{shown:?}");
        assert!(shown.iter().any(|t| t == "Searching…"), "{shown:?}");
        assert!(
            !shown.iter().any(|t| t == before),
            "not as it was: {shown:?}"
        );
        drop(gate);
        crate::loads::settle();
        let shown = asked_for(&mut w, &mut app, &asked).expect("a frame asked for");
        assert!(shown.iter().any(|t| t == line), "{shown:?}");
        assert!(!shown.iter().any(|t| t == "Searching…"), "{shown:?}");
        assert_eq!(found(&shown), others);
        before = line;
    }
}

/// While many notes wait to be searched on a thread (the vault read again, each note larger
/// than a frame searches), an edit of one of them searches that note alone: the search of
/// the others goes on, and each note comes with its text of now.
#[test]
fn an_edit_while_many_notes_wait_searches_that_note_alone() {
    let _still = Still::new();
    let big = |i: usize, s: &str| format!("# Big {i}\n\n{s}\n{}\n", "x".repeat(256 * 1024));
    let notes: Vec<(String, Vec<u8>)> = (0..6)
        .map(|i| (format!("Note {i}.md"), big(i, "an apple").into_bytes()))
        .collect();
    let files: Vec<(&str, &[u8])> = notes
        .iter()
        .map(|(f, t)| (f.as_str(), t.as_slice()))
        .collect();
    let (vault, mut app) = Vault::open("search-many-wait", &files);
    app.left = true;
    app.left_view = LeftView::Search;
    let mut w = Window::new();
    let asked = asking(&w);
    app.search = "apple".into();
    settled(&mut w, &mut app);
    let gate = crate::loads::hold();
    // (each changed outside: a note read again with the same bytes is the same note)
    for (f, text) in &notes {
        fs::write(vault.0.join(f), [text.as_slice(), b"\n"].concat()).unwrap();
    }
    app.core_call(|c, d| ((), c.reread(d)), None);
    let searched_ = notes_core::test_hooks::NOTES_SEARCHED.get();
    let shown = panel(&mut w, &mut app, vec![]);
    assert_eq!(
        notes_core::test_hooks::NOTES_SEARCHED.get() - searched_,
        6,
        "all wait: one search of them"
    );
    assert_eq!(shown.iter().filter(|t| *t == "Searching…").count(), 6);
    for (k, line) in ["one apple", "two apples", "three apples"]
        .into_iter()
        .enumerate()
    {
        let searched_ = notes_core::test_hooks::NOTES_SEARCHED.get();
        app.set_text(Path::new("Note 2.md"), big(2, line));
        panel(&mut w, &mut app, vec![]);
        assert_eq!(
            notes_core::test_hooks::NOTES_SEARCHED.get() - searched_,
            1,
            "edit {k}: that note alone"
        );
    }
    drop(gate);
    crate::loads::settle();
    let shown = asked_for(&mut w, &mut app, &asked).expect("frames asked for");
    assert!(!shown.iter().any(|t| t == "Searching…"), "{shown:?}");
    assert!(shown.iter().any(|t| t == "three apples"), "{shown:?}");
    assert_eq!(shown.iter().filter(|t| *t == "an apple").count(), 5);
    assert_eq!(found(&shown), searched(&app, "apple"));
}
