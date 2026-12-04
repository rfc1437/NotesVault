//! The terminal app without a terminal: vaults in folders of the test's own, the settings in a
//! data folder of its own (`test_hooks::DATA_DIR`), the screen drawn on ratatui's
//! `TestBackend` and read back as text, keys made up as crossterm would deliver them.
use crate::app::App;
use crate::theme::Theme;
use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use notes_core::app::Core;
use notes_core::test_hooks::DATA_DIR;
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use std::fs;
use std::path::PathBuf;

mod agent;
mod bases;
mod cards;
mod cli;
mod editor;
mod effects;
mod files;
mod i18n;
mod input;
mod moves;
mod panels;
mod pickers;
mod quitting;
mod reading;
mod recovery;
mod screens;
mod scripts;
mod views;
mod wraps;

/// A vault for one test, and the data folder of its settings; gone again at its end.
pub struct Dir(pub PathBuf);

impl Dir {
    pub fn new(name: &str) -> Self {
        let root = notes_core::test_hooks::temp_dir().join(format!("nv-tui-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("V")).unwrap();
        DATA_DIR.set(Some(root.join("data")));
        Dir(root)
    }
    pub fn vault(&self) -> PathBuf {
        self.0.join("V")
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        DATA_DIR.set(None);
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// The app on a vault of these files, the terminal `w`×`h`, without colours (the screen is
/// compared as text) and without a watcher (only the test changes the vault).
pub fn app(name: &str, files: &[(&str, &str)], w: u16, h: u16) -> (Dir, App) {
    let dir = Dir::new(name);
    for (f, text) in files {
        let p = dir.vault().join(f);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    }
    let app = reopen(&dir, w, h);
    (dir, app)
}

/// An app with the note `Sub/N.md` open and an edit of it that can be saved nowhere: its
/// folder is gone, and a file stands where the snapshots would go.
pub fn held_edit(name: &str) -> (Dir, App) {
    let (d, mut app) = app(name, &[("Welcome.md", "w"), ("Sub/N.md", "n")], 100, 20);
    app.run(notes_core::command::Command::Open { rel: "Sub/N.md".into(), new_tab: false });
    typ(&mut app, "eA typed<Esc>");
    fs::remove_dir_all(d.vault().join("Sub")).unwrap();
    fs::create_dir_all(d.0.join("data")).unwrap();
    fs::write(d.0.join("data").join("recovery"), "").unwrap();
    (d, app)
}

/// Another program writes the note: the vault is told as the watcher would tell it.
pub fn outside(app: &mut App, d: &Dir, rel: &str, new: &str) {
    fs::write(d.vault().join(rel), new).unwrap();
    let (_, fx) = app.core.vault.outside_change(rel.as_ref(), &mut app.docs);
    let fx = app.core.settle(fx, &mut app.docs);
    app.take_in(fx);
}

/// The app started on the vault of `dir` as it is now (again, after one that was dropped).
pub fn reopen(dir: &Dir, w: u16, h: u16) -> App {
    let core = Core::default();
    let mut app = App::new(core, Theme { color: false });
    // (without git, unless a test installs it: its worker would read the folder on a thread
    // of its own, and the screen is drawn again whenever that is done)
    app.core.git = None;
    app.size = (w, h);
    let (_, fx) = app.core.open_vault(dir.vault(), &mut app.docs);
    app.take_in(fx);
    *app.core.vault.watch_mut() = None;
    app
}

/// Turns of the loop go by until `done` says so of the app: what a thread of its own does
/// (a model that answers, a script that starts) is waited for by what it changes, for a
/// minute at most, never by a guess at how long it takes.
pub fn until(app: &mut App, done: impl Fn(&App) -> bool) {
    let give_up = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while !done(app) {
        app.tick(std::time::Instant::now());
        assert!(std::time::Instant::now() < give_up, "it did not come to that:\n{}", screen(app));
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

/// The screen as drawn now: its rows, blanks at their ends left out.
pub fn screen(app: &App) -> String {
    let mut t = Terminal::new(TestBackend::new(app.size.0, app.size.1)).unwrap();
    t.draw(|f| crate::draw::draw(f, app)).unwrap();
    let b = t.backend().buffer();
    (0..b.area.height)
        .map(|y| {
            let row: String = (0..b.area.width).map(|x| b[(x, y)].symbol()).collect();
            row.trim_end().to_string()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn key(code: KeyCode, mods: KeyModifiers) -> KeyEvent {
    KeyEvent { code, modifiers: mods, kind: KeyEventKind::Press, state: crossterm::event::KeyEventState::NONE }
}

/// Type the keys: each character a key, `<…>` a named one (`<Enter>`, `<Tab>`, `<Esc>`,
/// `<C-w>`, `<S-Tab>`, `<A-Left>`, `<F2>`, `<Del>`, `<BS>`).
///
/// Typed now, by a user who has the last drawing (`screen`) before them: a question about
/// a quit that it showed is one these keys answer, as the loop says of the keys it
/// receives once a frame is out (`crate::term`, `App::quit_shown`). Keys typed ahead of
/// what they lead to are those of one call.
pub fn typ(app: &mut App, keys: &str) {
    if let Some(no) = app.quit_shown() {
        app.quit_answerable(no);
    }
    if let Some(rel) = app.conflict_shown() {
        app.conflict_answerable(rel);
    }
    let mut rest = keys;
    while let Some(c) = rest.chars().next() {
        if c == '<' {
            let end = rest.find('>').expect("a closed key name");
            let name = &rest[1..end];
            rest = &rest[end + 1..];
            let (mods, name) = match name.split_once('-') {
                Some(("C", n)) => (KeyModifiers::CONTROL, n),
                Some(("A", n)) => (KeyModifiers::ALT, n),
                Some(("S", n)) => (KeyModifiers::SHIFT, n),
                _ => (KeyModifiers::NONE, name),
            };
            let code = match name {
                "Enter" => KeyCode::Enter,
                "Tab" if mods == KeyModifiers::SHIFT => KeyCode::BackTab,
                "Tab" => KeyCode::Tab,
                "Esc" => KeyCode::Esc,
                "Left" => KeyCode::Left,
                "Right" => KeyCode::Right,
                "Up" => KeyCode::Up,
                "Down" => KeyCode::Down,
                "PgDn" => KeyCode::PageDown,
                "PgUp" => KeyCode::PageUp,
                "Del" => KeyCode::Delete,
                "Home" => KeyCode::Home,
                "End" => KeyCode::End,
                "BS" => KeyCode::Backspace,
                n if n.len() > 1 && n.starts_with('F') => KeyCode::F(n[1..].parse().expect("an F key")),
                n if n.chars().count() == 1 => KeyCode::Char(n.chars().next().unwrap()),
                n => panic!("no key {n}"),
            };
            app.key(key(code, mods));
        } else {
            rest = &rest[c.len_utf8()..];
            // (as a terminal reports a capital: with Shift)
            let mods = if c.is_uppercase() { KeyModifiers::SHIFT } else { KeyModifiers::NONE };
            app.key(key(KeyCode::Char(c), mods));
        }
    }
}

/// The screen as drawn now, cell by cell (for how something is marked).
pub fn buffer(app: &App) -> ratatui::buffer::Buffer {
    let mut t = Terminal::new(TestBackend::new(app.size.0, app.size.1)).unwrap();
    t.draw(|f| crate::draw::draw(f, app)).unwrap();
    t.backend().buffer().clone()
}

/// Where `text` stands on the screen `b` (column, row) first.
pub fn find(b: &ratatui::buffer::Buffer, text: &str) -> Option<(u16, u16)> {
    for y in 0..b.area.height {
        let cells: Vec<(u16, String)> = (0..b.area.width).map(|x| (x, b[(x, y)].symbol().to_string())).collect();
        let row: String = cells.iter().map(|(_, s)| s.as_str()).collect();
        if let Some(i) = row.find(text) {
            // (a cell may hold more than one byte: count cells up to the byte found)
            let mut at = 0;
            for (x, s) in &cells {
                if at == i {
                    return Some((*x, y));
                }
                at += s.len();
            }
        }
    }
    None
}

/// What the question about a quit held back says on the screen as drawn now, its rows put
/// together with a blank between two (a sentence takes several on a narrow screen): what
/// stands in its box, or the whole screen where the question has that.
pub fn quit_text(app: &App) -> String {
    let s = screen(app);
    let rows: Vec<Vec<char>> = s.lines().map(|l| l.chars().collect()).collect();
    let title = notes_core::i18n::tr("Not quit: not all could be saved");
    let waits = notes_core::i18n::tr("Saving the settings");
    let top = s.lines().position(|l| l.contains('┌') && l.contains('┐') && (l.contains(&title[..12]) || l.contains(waits)));
    let Some(y) = top else { return s.lines().map(str::trim).collect::<Vec<_>>().join(" ") };
    let (a, b) = (rows[y].iter().position(|c| *c == '┌').unwrap(), rows[y].iter().rposition(|c| *c == '┐').unwrap());
    let inside = rows[y + 1..].iter().take_while(|r| r.get(a) == Some(&'│'));
    inside.map(|r| r[a + 1..b.min(r.len())].iter().collect::<String>().trim().to_string()).collect::<Vec<_>>().join(" ")
}
