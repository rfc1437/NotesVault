//! Scripts run for real: the core (`notes_core::app::Core`) with the scripts of
//! `notes_script` on it, on a vault in a folder of the test's own, the runner this crate builds (`notes-vault-script`) started by it, and the
//! script's calls answered between two ticks as a frontend's frames would.
use notes_core::app::Core;
use notes_core::command::Command;
use notes_core::script::Open;
use notes_script::{State, scripts, scripts_mut};
use notes_core::test_hooks::DATA_DIR;
use notes_core::vault::{Docs, Effect};
use notes_core::workspace::Tab;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// One test at a time: each starts a program of its own, which holds a copy of what the
/// others have open for a moment (`notes_core::test_hooks::FORKS`).
static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// What a frontend holds of the open scripts, and nothing else.
#[derive(Default)]
struct Held(Open);

impl Docs for Held {
    fn open(&self, rel: &Path) -> bool {
        self.0.is_open(rel)
    }
    fn text(&self, rel: &Path) -> Option<String> {
        self.0.text(rel).map(str::to_string)
    }
    fn unsaved(&self, _: &Path) -> bool {
        false
    }
    fn paths(&self) -> Vec<PathBuf> {
        self.0.paths().cloned().collect()
    }
    fn reload(&mut self, rel: &Path, text: &str) {
        self.0.reload(rel, text);
    }
    fn forget(&mut self, rel: &Path) {
        self.0.forget(rel);
    }
    fn release(&mut self, rel: &Path) {
        self.0.release(rel);
    }
    fn clear(&mut self) {
        self.0.clear();
    }
    fn moved(&mut self, remap: &dyn Fn(&Path) -> Option<PathBuf>) {
        self.0.moved(remap);
    }
    fn show_script(&mut self, rel: &Path, text: &str) {
        self.0.show(rel, text);
    }
}

/// A vault for one test with the app on it, gone again at its end.
struct App {
    root: PathBuf,
    core: Core,
    docs: Held,
    _serial: std::sync::MutexGuard<'static, ()>,
}

impl App {
    fn new(name: &str, files: &[(&str, &str)]) -> App {
        let serial = SERIAL.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let root = notes_core::test_hooks::temp_dir().join(format!("nv-script-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        for (f, text) in files {
            let p = root.join("V").join(f);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, text).unwrap();
        }
        fs::create_dir_all(root.join("V")).unwrap();
        DATA_DIR.set(Some(root.join("data")));
        let mut core = Core::default();
        core.hand_off = false;
        notes_script::install(&mut core);
        scripts_mut(&mut core).unwrap().worker = Some(PathBuf::from(env!("CARGO_BIN_EXE_notes-vault-script")));
        let mut docs = Held::default();
        core.open_vault(root.join("V"), &mut docs);
        *core.vault.watch_mut() = None; // (only the test and its scripts change the vault)
        App { root, core, docs, _serial: serial }
    }

    fn disk(&self, rel: &str) -> String {
        fs::read_to_string(self.root.join("V").join(rel)).unwrap_or_else(|e| format!("<{e}>"))
    }

    fn run(&mut self, c: Command) -> Vec<Effect> {
        self.core.run(c, &mut self.docs)
    }

    /// Frames go by until the run of `rel` is over, or waits for the user's word.
    fn settle(&mut self, rel: &str) -> Vec<Effect> {
        let (until, mut all) = (Instant::now() + Duration::from_secs(60), vec![]);
        loop {
            all.extend(self.core.tick(Instant::now(), &mut self.docs));
            let run = notes_script::run_of(&self.core, Path::new(rel)).expect("a run of the script");
            if run.state != State::Running {
                return all;
            }
            assert!(Instant::now() < until, "the script did not end: {:?}", run.text());
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// The script `source` written to `rel`, run to its end (or to its question): what it
    /// printed, and how the run stands.
    fn script(&mut self, rel: &str, source: &str) -> (String, State) {
        let p = self.root.join("V").join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, source).unwrap();
        let fx = self.core.rescan(&mut self.docs);
        assert!(!fx.iter().any(|e| matches!(e, Effect::Error { .. })), "{fx:?}");
        let fx = self.run(Command::RunScript(Some(rel.into())));
        assert!(!fx.iter().any(|e| matches!(e, Effect::Error { .. })), "{fx:?}");
        self.settle(rel);
        self.shown(rel)
    }

    fn shown(&self, rel: &str) -> (String, State) {
        let run = notes_script::run_of(&self.core, Path::new(rel)).unwrap();
        (run.text().to_string(), run.state.clone())
    }
}

impl Drop for App {
    fn drop(&mut self) {
        scripts_mut(&mut self.core).unwrap().runs.clear();
        DATA_DIR.set(None);
        let _ = fs::remove_dir_all(&self.root);
    }
}

const NOTES: &[(&str, &str)] = &[
    ("Plan.md", "---\ntags: [work]\nstatus: open\naliases: [Roadmap]\n---\n# Plan\nSee [[Ideas]] and [[Missing]].\n- [ ] ship #todo\n"),
    ("Ideas.md", "An idea about the plan.\n"),
    ("Daily/2026-12-01.md", "Met about [[Plan]].\n"),
    ("pic.png", "x"),
];

/// A script reads the vault through its `vault` module as the app holds it: the notes and
/// files, their text, the search, the links and what they lead to, tags and properties.
#[test]
fn a_script_reads_the_vault() {
    let mut app = App::new("reads", NOTES);
    let (out, state) = app.script(
        "Scripts/read.py",
        r#"import vault
print(vault.notes())
print(vault.files())
print(vault.glob("**/*.md"))
print(vault.glob("Daily/*"))
print(repr(vault.read("Ideas.md")))
print(vault.search("PLAN"))
print(vault.resolve("Roadmap"), vault.resolve("[[Ideas|an idea]]"), vault.resolve("Nowhere"))
print(vault.link("Daily/2026-12-01.md"), vault.link("pic.png"))
print(vault.backlinks("Plan.md"))
print(vault.links("Plan.md"))
print(vault.tags())
print(vault.properties("Plan.md"))
"#,
    );
    assert_eq!(state, State::Done, "{out}");
    let want = r#"['Daily/2026-12-01.md', 'Ideas.md', 'Plan.md']
['Scripts/read.py', 'pic.png']
['Daily/2026-12-01.md', 'Ideas.md', 'Plan.md']
['Daily/2026-12-01.md']
'An idea about the plan.\n'
[{'line': 0, 'path': 'Daily/2026-12-01.md', 'text': 'Met about [[Plan]].'}, {'line': 0, 'path': 'Ideas.md', 'text': 'An idea about the plan.'}, {'line': 5, 'path': 'Plan.md', 'text': '# Plan'}]
Plan.md Ideas.md None
[[2026-12-01]] [[pic.png]]
['Daily/2026-12-01.md']
[{'path': 'Ideas.md', 'target': 'Ideas'}, {'path': None, 'target': 'Missing'}]
{'#todo': 1, '#work': 1}
{'aliases': ['Roadmap'], 'status': 'open', 'tags': ['work']}
"#;
    assert_eq!(out, want);
    // the output is a tab of its own, which names no file
    assert_eq!(app.core.ws.tab(), Tab::Output("Scripts/read.py".into()));
    assert_eq!(app.core.ws.current(), None);
}

/// What a script changes, it changes as a command does: the files are written, the notes
/// the app holds are the new ones, and none of what it made is opened in a tab.
#[test]
fn a_script_changes_notes_by_commands() {
    let mut app = App::new("writes", NOTES);
    let tabs = app.core.ws.tabs.len();
    let (out, state) = app.script(
        "Scripts/write.py",
        r#"import vault
print(vault.create("New/Fresh.md", "first\n"))
try:
    vault.create("Ideas.md")
except FileExistsError as e:
    print("exists:", e)
vault.write("Ideas.md", "rewritten\n")
vault.write("Made.md", "made by write\n")
vault.append("Ideas.md", "appended")
vault.insert("Ideas.md", 0, "on top")
vault.set_property("Plan.md", "status", "done")
vault.set_property("Plan.md", "tags", ["work", "shipped"])
vault.set_property("Plan.md", "aliases", None)
vault.set_property("Ideas.md", "rank", 3)
print(repr(vault.read("Ideas.md")))
print(vault.properties("Plan.md"))
# what the script's own open() reads is on disk by now
print(repr(open("/vault/Made.md").read()))
"#,
    );
    assert_eq!(state, State::Done, "{out}");
    assert_eq!(out, "New/Fresh.md\nexists: 'Ideas.md' is there already\n'---\\nrank: 3\\n---\\non top\\nrewritten\\nappended'\n{'status': 'done', 'tags': ['work', 'shipped']}\n'made by write\\n'\n");
    assert_eq!(app.disk("New/Fresh.md"), "first\n");
    assert_eq!(app.disk("Ideas.md"), "---\nrank: 3\n---\non top\nrewritten\nappended");
    assert!(app.disk("Plan.md").starts_with("---\ntags:\n  - work\n  - shipped\nstatus: done\n---\n# Plan\n"), "{}", app.disk("Plan.md"));
    // only the output tab came to the ones that were open
    assert_eq!(app.core.ws.tabs.len(), tabs + 1);
    assert!(app.core.vault.note(Path::new("New/Fresh.md")).is_some());
}

/// Before a script renames, moves or trashes, the user is asked, once for the run: the call
/// waits meanwhile, and is done as the user's own would be (the links follow a rename).
#[test]
fn a_script_asks_before_it_takes_files_away() {
    let mut app = App::new("asks", NOTES);
    let rel = "Scripts/tidy.py";
    let (out, state) = app.script(
        rel,
        r#"import vault
print("renaming")
print(vault.rename("Ideas.md", "Thoughts"))
print(vault.move("Thoughts.md", "Daily"))
vault.trash("pic.png")
print(vault.files())
"#,
    );
    assert_eq!((out.as_str(), &state), ("renaming\n", &State::Asking("The script wants to rename “Ideas.md”.".into())));
    assert_eq!(app.disk("Ideas.md"), "An idea about the plan.\n", "nothing is done before the answer");
    // ticks alone do not answer
    app.core.tick(Instant::now(), &mut app.docs);
    assert!(matches!(app.shown(rel).1, State::Asking(_)));
    app.run(Command::AllowScript { rel: rel.into(), allow: true });
    app.settle(rel);
    let (out, state) = app.shown(rel);
    assert_eq!(state, State::Done, "{out}");
    assert_eq!(out, "renaming\nThoughts.md\nDaily/Thoughts.md\n['Scripts/tidy.py']\n");
    assert_eq!(app.disk("Daily/Thoughts.md"), "An idea about the plan.\n");
    assert!(app.disk("Plan.md").contains("See [[Thoughts]] and [[Missing]]."), "{}", app.disk("Plan.md"));
    assert!(app.root.join("V/.trash/pic.png").is_file());

    // a run that is not allowed is stopped, and has changed nothing
    let (_, state) = app.script("Scripts/away.py", "import vault\nvault.trash(\"Plan.md\")\nprint(\"gone\")\n");
    assert!(matches!(state, State::Asking(_)));
    app.run(Command::AllowScript { rel: "Scripts/away.py".into(), allow: false });
    assert_eq!(app.shown("Scripts/away.py"), (String::new(), State::Stopped));
    assert!(app.root.join("V/Plan.md").is_file());
}

/// What goes wrong in a script is shown under what it printed, as Python tells it; what the
/// app refuses is an exception the script can handle.
#[test]
fn errors_are_the_scripts_to_see() {
    let mut app = App::new("errors", NOTES);
    let (out, state) = app.script(
        "Scripts/bad.py",
        r#"import vault
for call in [lambda: vault.read("Nope.md"), lambda: vault.read("../outside.md"), lambda: vault.read(".obsidian/app.json"), lambda: vault.append("pic.png", "x"), lambda: vault.read("pic.png", "more"), lambda: vault.glob(pattern=1), lambda: vault.nothing()]:
    try:
        call()
    except Exception as e:
        print(type(e).__name__ + ":", e)
print("before")
1 / 0
"#,
    );
    assert_eq!(state, State::Failed(String::new()));
    let want = "FileNotFoundError: no such file in the vault: 'Nope.md'\nValueError: '../outside.md' is no path in the vault\nValueError: '.obsidian/app.json' is no path in the vault\nValueError: 'pic.png' is no note\nTypeError: read() takes 1 arguments but 2 were given\nTypeError: glob(): 'pattern' must be a str\nAttributeError: module 'vault' has no attribute 'nothing'\nbefore\n\n```\nTraceback (most recent call last):\n  File \"Scripts/bad.py\", line 8, in <module>\n    1 / 0\n    ~~~~~\nZeroDivisionError: division by zero\n```\n";
    assert_eq!(out, want);
}

/// A script sees the vault folder and nothing else of the machine, and writes no file by
/// itself: only the app does, where it is asked.
#[test]
fn a_script_is_confined_to_the_vault() {
    let mut app = App::new("sandbox", NOTES);
    fs::write(app.root.join("outside.txt"), "secret").unwrap();
    let (out, state) = app.script(
        "Scripts/escape.py",
        r#"from pathlib import Path
import os
print(Path("/vault/Ideas.md").read_text(), end="")
print(os.getcwd(), sorted(os.listdir("/vault")))
tries = [
    lambda: Path("/vault/../outside.txt").read_text(),
    lambda: Path("../outside.txt").read_text(),
    lambda: open("/etc/passwd").read(),
    lambda: open("C:/Windows/win.ini").read(),
    lambda: Path("/vault/Ideas.md").write_text("mine now"),
    lambda: Path("/vault/Ideas.md").unlink(),
    lambda: os.environ["PATH"],
    lambda: __import__("subprocess"),
]
for t in tries:
    try:
        print("LEAK", t())
    except BaseException as e:
        print(type(e).__name__)
import socket
"#,
    );
    assert!(out.starts_with("An idea about the plan.\n/vault ['Daily', 'Ideas.md', 'Plan.md', 'Scripts', 'pic.png']\n"), "{out}");
    assert!(!out.contains("LEAK") && !out.contains("secret"), "{out}");
    assert!(out.contains("ModuleNotFoundError: No module named 'socket'"), "{out}");
    assert_eq!(state, State::Failed(String::new()));
    assert_eq!(app.disk("Ideas.md"), "An idea about the plan.\n");
}

/// A script that does not end is stopped by the user, and one that takes more memory than a
/// run may is ended; the app goes on either way.
#[test]
fn a_run_is_stopped_or_ended() {
    let mut app = App::new("stop", NOTES);
    let rel = "Scripts/loop.py";
    fs::create_dir_all(app.root.join("V/Scripts")).unwrap();
    fs::write(app.root.join("V").join(rel), "print(\"started\")\nprint()\nwhile True:\n    pass\n").unwrap();
    app.core.rescan(&mut app.docs);
    app.run(Command::RunScript(Some(rel.into())));
    let until = Instant::now() + Duration::from_secs(30);
    while app.shown(rel).0.is_empty() {
        assert!(Instant::now() < until, "the script printed nothing");
        app.core.tick(Instant::now(), &mut app.docs);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(app.shown(rel), ("started\n\n".to_string(), State::Running));
    // (none named: the script whose output the active tab shows)
    app.run(Command::StopScript(None));
    assert_eq!(app.shown(rel), ("started\n\n".to_string(), State::Stopped));
    assert!(!scripts(&app.core).unwrap().runs.any_active());

    scripts_mut(&mut app.core).unwrap().limits.memory = 64 << 20;
    let (out, state) = app.script("Scripts/hungry.py", "print(\"eating\")\nx = []\nwhile True:\n    x.append(\"y\" * 10_000_000)\n");
    assert!(out.starts_with("eating\n"), "{out}");
    assert!(matches!(&state, State::Failed(why) if why.is_empty() && out.contains("MemoryError") || why.contains("memory")), "{state:?} {out}");
}

/// A script imports the modules that stand next to it, which use the `vault` module as it
/// does; and it runs as its tab shows it, also what is typed there and not saved yet.
#[test]
fn a_script_runs_as_shown_with_its_own_modules() {
    let mut app = App::new("modules", &[("A.md", "a"), ("Scripts/helper.py", "import vault\n\ndef count():\n    return len(vault.notes())\n"), ("Scripts/main.py", "print(\"saved\")\n")]);
    let rel = Path::new("Scripts/main.py");
    app.run(Command::Open { rel: rel.into(), new_tab: true });
    assert_eq!(app.core.ws.tab(), Tab::Script(rel.into()));
    assert_eq!(app.docs.0.text(rel), Some("print(\"saved\")\n"));
    // typed, and run before the autosave is due: the run saves first
    assert!(app.docs.0.edit(rel, "import helper\nprint(\"notes:\", helper.count())\n".into()));
    app.core.vault.edit_doc(rel);
    app.run(Command::RunScript(None));
    assert_eq!(app.disk("Scripts/main.py"), "import helper\nprint(\"notes:\", helper.count())\n");
    app.settle("Scripts/main.py");
    assert_eq!(app.shown("Scripts/main.py"), ("notes: 1\n".to_string(), State::Done));
    // run again from its output tab: the new run takes the place of the last one
    assert_eq!(app.core.ws.tab(), Tab::Output(rel.into()));
    app.run(Command::RunScript(None));
    app.settle("Scripts/main.py");
    assert_eq!((scripts(&app.core).unwrap().runs.iter().count(), app.shown("Scripts/main.py").0.as_str()), (1, "notes: 1\n"));
    // the output is no file and no tab of the next session
    assert!(!app.core.ws.session().contains("main.py\n") || app.core.ws.session().contains("\u{1}output"));
    let (tabs, _) = notes_core::workspace::Workspace::read_session(&app.core.ws.session(), &app.root.join("V")).unwrap();
    assert!(tabs.iter().all(|(t, _)| !matches!(t, Tab::Output(_))) && tabs.iter().any(|(t, _)| *t == Tab::Script(rel.into())), "{tabs:?}");
}

/// A new script is made in the folder of the scripts, opened in its editor, and runs.
#[test]
fn a_new_script_runs() {
    let mut app = App::new("new", &[("One.md", "1"), ("Two.md", "2")]);
    let fx = app.run(Command::NewScript(None));
    assert!(fx.contains(&Effect::Created("Scripts/Untitled.py".into())), "{fx:?}");
    assert_eq!(app.core.ws.tab(), Tab::Script("Scripts/Untitled.py".into()));
    app.run(Command::RunScript(None));
    app.settle("Scripts/Untitled.py");
    assert_eq!(app.shown("Scripts/Untitled.py"), ("# Notes\n\n- [[One]]\n- [[Two]]\n".to_string(), State::Done));
    // a file that is no script is not run
    let fx = app.run(Command::RunScript(Some("One.md".into())));
    assert!(matches!(fx.as_slice(), [Effect::Error { .. }]), "{fx:?}");
}
