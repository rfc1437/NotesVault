//! Scripts run for real: the core (`notes_core::app::Core`) with the scripts of
//! `notes_script` on it, on a vault in a folder of the test's own, the runner this crate builds (`notes-vault-script`) started by it, and the
//! script's calls answered between two ticks as a frontend's frames would.
use notes_core::app::Core;
use notes_core::command::Command;
use notes_core::script::Open;
use notes_core::test_hooks::DATA_DIR;
use notes_core::vault::{Docs, Effect};
use notes_core::workspace::Tab;
use notes_script::{State, scripts, scripts_mut};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// One test at a time: each starts a program of its own, which holds a copy of what the
/// others have open for a moment.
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
    core: Core,
    docs: Held,
    /// (after the app: gone once it is; made before anything was written into it)
    root: notes_core::test_hooks::TestDir,
    _serial: std::sync::MutexGuard<'static, ()>,
}

impl App {
    fn new(name: &str, files: &[(&str, &str)]) -> App {
        let serial = SERIAL
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let root = notes_core::test_hooks::TestDir::new(&format!("nv-script-{name}"));
        for (f, text) in files {
            let p = root.join("V").join(f);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, text).unwrap();
        }
        fs::create_dir_all(root.join("V")).unwrap();
        DATA_DIR.set(Some(root.join("data")));
        let mut core = Core::default();
        notes_script::install(&mut core);
        scripts_mut(&mut core).unwrap().worker =
            Some(PathBuf::from(env!("CARGO_BIN_EXE_notes-vault-script")));
        let mut docs = Held::default();
        core.open_vault(root.join("V"), &mut docs);
        *core.vault.watch_mut() = None; // (only the test and its scripts change the vault)
        App {
            root,
            core,
            docs,
            _serial: serial,
        }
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
            let run =
                notes_script::run_of(&self.core, Path::new(rel)).expect("a run of the script");
            if run.state != State::Running {
                return all;
            }
            assert!(
                Instant::now() < until,
                "the script did not end: {:?}",
                run.text()
            );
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
        assert!(
            !fx.iter().any(|e| matches!(e, Effect::Error { .. })),
            "{fx:?}"
        );
        let fx = self.run(Command::RunScript(Some(rel.into())));
        assert!(
            !fx.iter().any(|e| matches!(e, Effect::Error { .. })),
            "{fx:?}"
        );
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
    }
}

const NOTES: &[(&str, &str)] = &[
    (
        "Plan.md",
        "---\ntags: [work]\nstatus: open\naliases: [Roadmap]\n---\n# Plan\nSee [[Ideas]] and [[Missing]].\n- [ ] ship #todo\n",
    ),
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
    assert_eq!(
        out,
        "New/Fresh.md\nexists: 'Ideas.md' is there already\n'---\\nrank: 3\\n---\\non top\\nrewritten\\nappended'\n{'status': 'done', 'tags': ['work', 'shipped']}\n'made by write\\n'\n"
    );
    assert_eq!(app.disk("New/Fresh.md"), "first\n");
    assert_eq!(
        app.disk("Ideas.md"),
        "---\nrank: 3\n---\non top\nrewritten\nappended"
    );
    assert!(
        app.disk("Plan.md")
            .starts_with("---\ntags:\n  - work\n  - shipped\nstatus: done\n---\n# Plan\n"),
        "{}",
        app.disk("Plan.md")
    );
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
    assert_eq!(
        (out.as_str(), &state),
        (
            "renaming\n",
            &State::Asking("The script wants to rename “Ideas.md”.".into())
        )
    );
    assert_eq!(
        app.disk("Ideas.md"),
        "An idea about the plan.\n",
        "nothing is done before the answer"
    );
    // ticks alone do not answer
    app.core.tick(Instant::now(), &mut app.docs);
    assert!(matches!(app.shown(rel).1, State::Asking(_)));
    app.run(Command::AllowScript {
        rel: rel.into(),
        allow: true,
    });
    app.settle(rel);
    let (out, state) = app.shown(rel);
    assert_eq!(state, State::Done, "{out}");
    assert_eq!(
        out,
        "renaming\nThoughts.md\nDaily/Thoughts.md\n['Scripts/tidy.py']\n"
    );
    assert_eq!(app.disk("Daily/Thoughts.md"), "An idea about the plan.\n");
    assert!(
        app.disk("Plan.md")
            .contains("See [[Thoughts]] and [[Missing]]."),
        "{}",
        app.disk("Plan.md")
    );
    assert!(app.root.join("V/.trash/pic.png").is_file());

    // a run that is not allowed is stopped, and has changed nothing
    let (_, state) = app.script(
        "Scripts/away.py",
        "import vault\nvault.trash(\"Plan.md\")\nprint(\"gone\")\n",
    );
    assert!(matches!(state, State::Asking(_)));
    app.run(Command::AllowScript {
        rel: "Scripts/away.py".into(),
        allow: false,
    });
    assert_eq!(
        app.shown("Scripts/away.py"),
        (String::new(), State::Stopped)
    );
    assert!(app.root.join("V/Plan.md").is_file());
}

/// A script that renames goes on with the links rewritten on disk: what its own `open()`
/// reads of a note that links to the file is the new link, and what it writes back keeps it.
#[test]
fn a_script_reads_the_links_its_rename_rewrote() {
    let mut app = App::new("rename-reads", NOTES);
    let rel = "Scripts/rename.py";
    let (_, state) = app.script(
        rel,
        r#"import vault
vault.rename("Ideas.md", "Thoughts")
text = open("/vault/Plan.md").read()
print("[[Thoughts]]" in text)
vault.write("Plan.md", text + "more\n")
"#,
    );
    assert!(matches!(state, State::Asking(_)));
    app.run(Command::AllowScript {
        rel: rel.into(),
        allow: true,
    });
    app.settle(rel);
    let (out, state) = app.shown(rel);
    assert_eq!((out.as_str(), state), ("True\n", State::Done));
    assert!(
        app.disk("Plan.md")
            .ends_with("See [[Thoughts]] and [[Missing]].\n- [ ] ship #todo\nmore\n"),
        "{}",
        app.disk("Plan.md")
    );
}

/// A script that waits for the user's answer while links of a rename wait goes on with them
/// on disk: what its own `open()` reads after the answer is the new
/// link, and what it writes back does not take it away again. (The links are not due in any
/// frame here: only handing the answer over writes them.)
#[test]
fn a_script_answered_after_a_rename_reads_its_links() {
    let mut app = App::new("answer-relinks", NOTES);
    let rel = "Scripts/later.py";
    let (_, state) = app.script(
        rel,
        r#"import vault
vault.ask("Go on?", "yes")
text = open("/vault/Plan.md").read()
vault.write("Plan.md", text)
print("[[Thoughts]]" in text)
"#,
    );
    assert!(matches!(state, State::Input(_)), "{state:?}");
    // (renamed with the core told of no run: its links left waiting, as those of a rename
    // from before the run are — a rename while it runs writes them at once)
    let host = app.core.scripts.take();
    app.run(Command::Rename {
        rel: "Ideas.md".into(),
        name: "Thoughts".into(),
    });
    app.core.scripts = host;
    let later = Instant::now() + Duration::from_secs(3600);
    app.core
        .vault
        .dirty_mut()
        .values_mut()
        .for_each(|t| *t = later);
    assert_eq!(app.core.vault.relinks_waiting(), 1);
    app.run(Command::AnswerScript {
        rel: rel.into(),
        answer: "yes".into(),
    });
    app.settle(rel);
    assert_eq!(app.shown(rel), ("True\n".to_string(), State::Done));
    assert!(
        app.disk("Plan.md").contains("See [[Thoughts]]"),
        "{}",
        app.disk("Plan.md")
    );
}

/// `NOTES` with 20 notes `R00.md`… that link to Ideas.
fn linked() -> Vec<(&'static str, &'static str)> {
    let mut files = NOTES.to_vec();
    for i in 0..20 {
        let name: &'static str = Box::leak(format!("R{i:02}.md").into_boxed_str());
        files.push((name, "see [[Ideas]]\n"));
    }
    files
}

/// How many of the 20 notes of `linked` a script finds the new link in, by its own `open()`.
const COUNT: &str =
    "print(sum('[[Thoughts]]' in open('/vault/R%02d.md' % i).read() for i in range(20)))\n";

/// While a script runs or waits, a rename writes the links it rewrote at once, as its own
/// call (the script reads the files itself, whenever it likes): none is left for the frames.
/// Here the script waits for the user's answer.
#[test]
fn a_rename_while_a_script_waits_writes_its_links_at_once() {
    let mut app = App::new("waiting-relinks", &linked());
    let rel = "Scripts/wait.py";
    let (_, state) = app.script(
        rel,
        &format!("import vault\nvault.ask('Go on?', 'yes')\n{COUNT}"),
    );
    assert!(matches!(state, State::Input(_)), "{state:?}");
    app.run(Command::Rename {
        rel: "Ideas.md".into(),
        name: "Thoughts".into(),
    });
    assert_eq!(app.core.vault.relinks_waiting(), 0);
    app.run(Command::AnswerScript {
        rel: rel.into(),
        answer: "yes".into(),
    });
    app.settle(rel);
    assert_eq!(app.shown(rel), ("20\n".to_string(), State::Done));
}

/// The script runs on by itself while the user renames: what its own `open()` reads of a
/// note that links to the file after that is the new link, and what it writes back keeps it.
#[test]
fn a_rename_while_a_script_computes_keeps_its_links() {
    let mut app = App::new("computing-relinks", &linked());
    let rel = "Scripts/busy.py";
    let p = app.root.join("V").join(rel);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(
        p,
        "import vault, time\nprint('started', flush=True)\ntime.sleep(0.5)\ntext = open('/vault/R00.md').read()\nvault.write('R00.md', text + 'more\\n')\n",
    )
    .unwrap();
    app.core.rescan(&mut app.docs);
    app.run(Command::RunScript(Some(rel.into())));
    let until = Instant::now() + Duration::from_secs(60);
    while !app.shown(rel).0.contains("started") {
        app.core.tick(Instant::now(), &mut app.docs);
        assert!(Instant::now() < until, "the script did not start");
        std::thread::sleep(Duration::from_millis(2));
    }
    app.run(Command::Rename {
        rel: "Ideas.md".into(),
        name: "Thoughts".into(),
    });
    // (what is left of them is not due in the frames meanwhile)
    let later = Instant::now() + Duration::from_secs(3600);
    app.core
        .vault
        .dirty_mut()
        .values_mut()
        .for_each(|t| *t = later);
    app.settle(rel);
    assert_eq!(app.shown(rel).1, State::Done, "{:?}", app.shown(rel));
    app.core
        .tick(Instant::now() + Duration::from_secs(10), &mut app.docs);
    assert_eq!(app.disk("R00.md"), "see [[Thoughts]]\nmore\n");
}

/// A rename between running a script and its runner being started: the script starts with
/// the links that rename rewrote on disk.
#[test]
fn a_rename_as_a_script_starts_writes_its_links_first() {
    let mut app = App::new("starting-relinks", &linked());
    let rel = "Scripts/first.py";
    let p = app.root.join("V").join(rel);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, COUNT).unwrap();
    app.core.rescan(&mut app.docs);
    app.run(Command::RunScript(Some(rel.into())));
    app.run(Command::Rename {
        rel: "Ideas.md".into(),
        name: "Thoughts".into(),
    });
    app.settle(rel);
    assert_eq!(app.shown(rel), ("20\n".to_string(), State::Done));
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
    fs::create_dir_all(app.root.join("V/.git")).unwrap();
    fs::write(app.root.join("V/.git/config"), "secret").unwrap();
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
    lambda: Path("/vault/.git/config").read_text(),
    lambda: open(".git/config").read(),
    lambda: open("/vault/Daily/../.git/config").read(),
    lambda: os.listdir("/vault/.git"),
    lambda: Path("/vault/.git/config").exists() or 1 / 0,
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
    assert!(out.starts_with("An idea about the plan.\n/vault ['.git', 'Daily', 'Ideas.md', 'Plan.md', 'Scripts', 'pic.png']\n"), "{out}");
    assert!(!out.contains("LEAK") && !out.contains("secret"), "{out}");
    assert!(
        out.contains("ModuleNotFoundError: No module named 'socket'"),
        "{out}"
    );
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
    fs::write(
        app.root.join("V").join(rel),
        "print(\"started\")\nprint()\nwhile True:\n    pass\n",
    )
    .unwrap();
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
    let (out, state) = app.script(
        "Scripts/hungry.py",
        "print(\"eating\")\nx = []\nwhile True:\n    x.append(\"y\" * 10_000_000)\n",
    );
    assert!(out.starts_with("eating\n"), "{out}");
    assert!(
        matches!(&state, State::Failed(why) if why.is_empty() && out.contains("MemoryError") || why.contains("memory")),
        "{state:?} {out}"
    );
}

/// A script imports the modules that stand next to it, which use the `vault` module as it
/// does; and it runs as its tab shows it, also what is typed there and not saved yet.
#[test]
fn a_script_runs_as_shown_with_its_own_modules() {
    let mut app = App::new(
        "modules",
        &[
            ("A.md", "a"),
            (
                "Scripts/helper.py",
                "import vault\n\ndef count():\n    return len(vault.notes())\n",
            ),
            ("Scripts/main.py", "print(\"saved\")\n"),
        ],
    );
    let rel = Path::new("Scripts/main.py");
    app.run(Command::Open {
        rel: rel.into(),
        new_tab: true,
    });
    assert_eq!(app.core.ws.tab(), Tab::Script(rel.into()));
    assert_eq!(app.docs.0.text(rel), Some("print(\"saved\")\n"));
    // typed, and run before the autosave is due: the run saves first
    assert!(app.docs.0.edit(
        rel,
        "import helper\nprint(\"notes:\", helper.count())\n".into()
    ));
    app.core.vault.edit_doc(rel);
    app.run(Command::RunScript(None));
    assert_eq!(
        app.disk("Scripts/main.py"),
        "import helper\nprint(\"notes:\", helper.count())\n"
    );
    app.settle("Scripts/main.py");
    assert_eq!(
        app.shown("Scripts/main.py"),
        ("notes: 1\n".to_string(), State::Done)
    );
    // run again from its output tab: the new run takes the place of the last one
    assert_eq!(app.core.ws.tab(), Tab::Output(rel.into()));
    app.run(Command::RunScript(None));
    app.settle("Scripts/main.py");
    assert_eq!(
        (
            scripts(&app.core).unwrap().runs.iter().count(),
            app.shown("Scripts/main.py").0.as_str()
        ),
        (1, "notes: 1\n")
    );
    // the output is no file and no tab of the next session
    assert!(
        !app.core.ws.session().contains("main.py\n")
            || app.core.ws.session().contains("\u{1}output")
    );
    let (tabs, _) =
        notes_core::workspace::Workspace::read_session(&app.core.ws.session(), &app.root.join("V"))
            .unwrap();
    assert!(
        tabs.iter().all(|(t, _)| !matches!(t, Tab::Output(_)))
            && tabs.iter().any(|(t, _)| *t == Tab::Script(rel.into())),
        "{tabs:?}"
    );
}

/// A new script is made in the folder of the scripts, opened in its editor, and runs.
#[test]
fn a_new_script_runs() {
    let mut app = App::new("new", &[("One.md", "1"), ("Two.md", "2")]);
    let fx = app.run(Command::NewScript(None));
    assert!(
        fx.contains(&Effect::Created("Scripts/Untitled.py".into())),
        "{fx:?}"
    );
    assert_eq!(app.core.ws.tab(), Tab::Script("Scripts/Untitled.py".into()));
    app.run(Command::RunScript(None));
    app.settle("Scripts/Untitled.py");
    assert_eq!(
        app.shown("Scripts/Untitled.py"),
        ("# Notes\n\n- [[One]]\n- [[Two]]\n".to_string(), State::Done)
    );
    // a file that is no script is not run
    let fx = app.run(Command::RunScript(Some("One.md".into())));
    assert!(matches!(fx.as_slice(), [Effect::Error { .. }]), "{fx:?}");
}

const BOOKS: &[(&str, &str)] = &[
    (
        "Books/Dune.md",
        "---\ntags: [book]\nstatus: read\npages: 600\n---\n# Dune\n## Notes\n- [ ] lend it\n",
    ),
    (
        "Books/Emma.md",
        "---\ntags: [book]\nstatus: open\npages: 450\n---\nSee [[Dune]].\n",
    ),
    (
        "Books/Ulysses.md",
        "---\ntags: [book]\nstatus: open\npages: 730\n---\n",
    ),
    ("Templates/Review.md", "## Review of {{title}}\n"),
    (
        "Library.base",
        "filters:\n  and:\n    - file.hasTag(\"book\")\nformulas:\n  long: pages > 500\nviews:\n  - type: table\n    name: All\n    order:\n      - file.name\n      - status\n      - pages\n      - formula.long\n    sort:\n      - property: pages\n        direction: DESC\n  - type: table\n    name: By status\n    order:\n      - file.name\n    groupBy:\n      property: status\n      direction: ASC\n",
    ),
    (
        "Board.canvas",
        "{\"nodes\":[{\"id\":\"a\",\"type\":\"text\",\"text\":\"first\",\"x\":10,\"y\":20,\"width\":250,\"height\":60,\"mine\":1}],\"edges\":[]}",
    ),
];

/// A script reads what the app knows besides the text of the notes: the folders, whether
/// something is there, what a file is, the headings, the templates and the bookmarks.
#[test]
fn a_script_reads_folders_files_and_headings() {
    let mut app = App::new("reads-more", BOOKS);
    let (out, state) = app.script(
        "Scripts/more.py",
        r#"import vault
print(vault.folders())
print(vault.exists("Books"), vault.exists("Books/Dune.md"), vault.exists("Library.base"), vault.exists("Nope.md"))
i = vault.info("Books/Emma.md")
print(i["path"], i["name"], i["folder"], i["ext"], i["size"], i["tags"], i["links"], len(i["modified"]))
print(vault.info("Board.canvas")["ext"])
print(vault.headings("Books/Dune.md"))
print(vault.templates())
vault.bookmark("Books/Dune.md")
vault.bookmark("Library.base")
vault.bookmark("Library.base", False)
vault.bookmark("Books/Dune.md")
print(vault.bookmarks())
try:
    vault.info("Books")
except ValueError as e:
    print("folder:", e)
"#,
    );
    assert_eq!(state, State::Done, "{out}");
    assert_eq!(
        out,
        "['Books', 'Scripts', 'Templates']\nTrue True True False\nBooks/Emma.md Emma Books md 59 ['#book'] ['Dune'] 19\ncanvas\n[{'level': 1, 'line': 5, 'text': 'Dune'}, {'level': 2, 'line': 6, 'text': 'Notes'}]\n['Templates/Review.md']\n['Books/Dune.md']\nfolder: 'Books' is a folder\n"
    );
}

/// The small changes a command makes are a script's to make: folders, today's note and a
/// note named by the time, a template, a task, and notes as one PDF, which replaces nothing.
#[test]
fn a_script_makes_folders_notes_and_a_pdf() {
    let mut app = App::new("makes", BOOKS);
    let tabs = app.core.ws.tabs.len();
    let (out, state) = app.script(
        "Scripts/make.py",
        r#"import vault
print(vault.create_folder("Out/Deep"), vault.create_folder("Out/Deep"), vault.exists("Out/Deep"))
try:
    vault.create_folder("Library.base")
except FileExistsError as e:
    print("no folder:", e)
today = vault.daily()
print(today == vault.daily(), vault.exists(today), today.endswith(".md"))
stamp = vault.unique_note()
print(vault.exists(stamp), stamp != today)
vault.insert_template("Books/Emma.md", "Templates/Review.md")
print(vault.read("Books/Emma.md").endswith('## Review of Emma\n'))
print(vault.toggle_task("Books/Dune.md", 7), vault.toggle_task("Books/Dune.md", 7), vault.toggle_task("Books/Dune.md", 7))
try:
    vault.toggle_task("Books/Dune.md", 5)
except ValueError as e:
    print("no task:", e)
print(vault.export_pdf("Books/Dune.md", "Out/Dune.pdf"))
print(vault.export_pdf(["Books/Dune.md", "Books/Emma.md"], "Out/Both.pdf"))
try:
    vault.export_pdf("Books/Dune.md", "Out/Dune.pdf")
except FileExistsError as e:
    print("kept:", e)
print(sorted(f for f in vault.files() if f.endswith(".pdf")))
"#,
    );
    assert_eq!(state, State::Done, "{out}");
    assert_eq!(
        out,
        "Out/Deep Out/Deep True\nno folder: 'Library.base' is there already, and is no folder\nTrue True True\nTrue True\nTrue\nTrue False True\nno task: line 5 of 'Books/Dune.md' is no task\nOut/Dune.pdf\nOut/Both.pdf\nkept: 'Out/Dune.pdf' is there already\n['Out/Both.pdf', 'Out/Dune.pdf']\n"
    );
    assert!(
        app.disk("Books/Dune.md").contains("- [x] lend it"),
        "{}",
        app.disk("Books/Dune.md")
    );
    let pdf = |name: &str| fs::read(app.root.join("V/Out").join(name)).unwrap();
    assert!(pdf("Dune.pdf").starts_with(b"%PDF-") && pdf("Both.pdf").len() > pdf("Dune.pdf").len());
    let pages = |bytes: Vec<u8>| {
        String::from_utf8_lossy(&bytes)
            .matches("/Type /Page ")
            .count()
    };
    assert_eq!(
        (pages(pdf("Dune.pdf")), pages(pdf("Both.pdf"))),
        (1, 2),
        "each note begins a page"
    );
    assert_eq!(
        app.core.ws.tabs.len(),
        tabs + 1,
        "nothing a script made is opened"
    );
}

/// A merge takes a note away: it is asked for like a rename, and done as the command does it.
#[test]
fn a_script_asks_before_it_merges() {
    let mut app = App::new("merges", BOOKS);
    let rel = "Scripts/merge.py";
    let (_, state) = app.script(rel, "import vault\nprint(vault.merge(\"Books/Ulysses.md\", \"Books/Emma.md\"))\nprint(vault.exists(\"Books/Ulysses.md\"))\n");
    assert_eq!(
        state,
        State::Asking("The script wants to merge “Books/Ulysses.md” into another note.".into())
    );
    app.run(Command::AllowScript {
        rel: rel.into(),
        allow: true,
    });
    app.settle(rel);
    let (out, state) = app.shown(rel);
    assert_eq!(
        (out.as_str(), state),
        ("Books/Emma.md\nFalse\n", State::Done)
    );
}

/// The rows of a base are a script's as the app shows them: filtered, sorted and grouped by
/// the base, with its formulas, for a view by name or place, and for a base that is no file.
#[test]
fn a_script_reads_the_rows_of_a_base() {
    let mut app = App::new("base-rows", BOOKS);
    let (out, state) = app.script(
        "Scripts/rows.py",
        r#"import vault
b = vault.base("Library.base")
print(b["view"], b["columns"], b["total"], b["errors"])
for r in b["rows"]:
    print(r["file.path"], r["file.name"], r["status"], r["pages"], r["formula.long"])
g = vault.base("Library.base", "By status")
print([(x["label"], [r["file.name"] for r in x["rows"]]) for x in g["groups"]])
print(vault.base("Library.base", 1)["view"], len(b["groups"]), b["groups"][0]["label"])
q = vault.query("filters: pages < 500\nviews:\n  - type: table\n    name: Short\n    order: [file.name, pages]\n")
print(q["view"], [(r["file.name"], r["pages"]) for r in q["rows"]])
print(vault.base_csv("Library.base"))
print(vault.base_markdown("Library.base", "By status"))
print([(v["name"], v["type"], v.get("sort"), v.get("groupBy")) for v in vault.base_views("Library.base")])
for bad in [lambda: vault.base("Library.base", "Nope"), lambda: vault.base("Books/Dune.md"), lambda: vault.query("filters: pages <")]:
    try:
        bad()
    except ValueError as e:
        print("no:", e)
"#,
    );
    assert_eq!(state, State::Done, "{out}");
    // (`file.name` is the name with its extension, as a formula of a base sees it)
    assert!(out.starts_with("All ['file.name', 'status', 'pages', 'formula.long'] 3 []\nBooks/Ulysses.md Ulysses.md open 730 True\nBooks/Dune.md Dune.md read 600 True\nBooks/Emma.md Emma.md open 450 False\n[('open', ['Emma.md', 'Ulysses.md']), ('read', ['Dune.md'])]\nBy status 1 None\nShort [('Emma.md', 450)]\n"), "{out}");
    assert!(out.contains("file name,status,pages,long\nUlysses,open,730,true\nDune,read,600,true\nEmma,open,450,false\n"), "{out}");
    assert!(out.contains("| [[Emma]] |") && out.contains("[('All', 'table', [{'direction': 'DESC', 'property': 'pages'}], None), ('By status', 'table', None, {'direction': 'ASC', 'property': 'status'})]"), "{out}");
    assert!(
        out.contains(
            "no: base(): the base has no view 'Nope'\nno: 'Books/Dune.md' is no .base file\nno: "
        ),
        "{out}"
    );
}

/// A script makes a base and gives it views, a filter and a formula: in the YAML of its
/// file, with what the file holds besides kept, and without being asked for (nothing is
/// taken away that a view of the app could not take away). What is no filter is refused.
#[test]
fn a_script_makes_and_changes_a_base() {
    let mut app = App::new("base-edit", BOOKS);
    let (out, state) = app.script(
        "Scripts/base.py",
        r#"import vault
print(vault.create_base("Out/Reading.base"))
vault.set_base_filter("Out/Reading.base", {"and": ["file.hasTag(\"book\")", "status == \"open\""]})
vault.set_formula("Out/Reading.base", "hours", "pages / 40")
vault.add_view("Out/Reading.base", "Long first", options={"order": ["file.name", "pages", "formula.hours"], "sort": [{"property": "pages", "direction": "DESC"}], "limit": 1})
vault.set_view("Out/Reading.base", "Table", {"order": ["file.name", "status"], "groupBy": {"property": "status", "direction": "ASC"}})
print([v["name"] for v in vault.base_views("Out/Reading.base")])
print([(r["file.name"], r["pages"], r["formula.hours"]) for r in vault.base("Out/Reading.base", "Long first")["rows"]])
print([r["file.name"] for r in vault.base("Out/Reading.base")["rows"]])
vault.set_view("Out/Reading.base", "Long first", {"limit": None})
vault.remove_view("Out/Reading.base", "Table")
vault.set_formula("Out/Reading.base", "hours", None)
print([(v["name"], v.get("limit")) for v in vault.base_views("Out/Reading.base")])
for bad in [lambda: vault.set_base_filter("Out/Reading.base", "pages <"), lambda: vault.add_view("Out/Reading.base", "Long first"), lambda: vault.set_formula("Out/Reading.base", "x", "(")]:
    try:
        bad()
    except ValueError as e:
        print("no:", e)
vault.set_view("Library.base", "All", {"limit": 2})
print(len(vault.base("Library.base")["rows"]))
"#,
    );
    assert_eq!(state, State::Done, "{out}");
    assert!(out.starts_with("Out/Reading.base\n['Table', 'Long first']\n[('Ulysses.md', 730, 18.25)]\n['Emma.md', 'Ulysses.md']\n[('Long first', None)]\nno: "), "{out}");
    assert_eq!(out.matches("no: ").count(), 3, "{out}");
    assert!(out.ends_with("\n2\n"), "{out}");
    let text = app.disk("Out/Reading.base");
    assert!(
        text.contains("filters:\n  and:")
            && text.contains("name: Long first")
            && !text.contains("formulas:")
            && !text.contains("limit")
            && !text.contains("name: Table"),
        "{text}"
    );
    // the base that was there keeps what the script did not name
    let library = app.disk("Library.base");
    assert!(
        library.contains("limit: 2")
            && library.contains("long: pages > 500")
            && library.contains("name: By status"),
        "{library}"
    );
}

/// A script makes a canvas, puts cards on it and connects them; a canvas that is there
/// keeps what the app does not know of it.
#[test]
fn a_script_draws_on_a_canvas() {
    let mut app = App::new("canvas", BOOKS);
    let (out, state) = app.script(
        "Scripts/canvas.py",
        r#"import vault
print(vault.create_canvas("Out/Map.canvas"))
a = vault.canvas_add("Out/Map.canvas", text="Start")
b = vault.canvas_add("Out/Map.canvas", file="Books/Dune.md", x=400, y=0, color="2")
g = vault.canvas_add("Out/Map.canvas", label="Group", width=900)
e = vault.canvas_connect("Out/Map.canvas", a, b, label="reads")
c = vault.canvas("Out/Map.canvas")
print([(n["type"], n["x"], n["y"], n["width"], n["height"]) for n in c["nodes"]])
print([(x["fromNode"] == a, x["toNode"] == b, x["label"], x["id"] == e) for x in c["edges"]])
print(c["nodes"][1]["file"], c["nodes"][1]["color"], c["nodes"][2]["label"])
vault.canvas_add("Board.canvas", url="https://example.org")
print([(n["type"], n["y"]) for n in vault.canvas("Board.canvas")["nodes"]], vault.canvas("Board.canvas")["nodes"][0]["mine"])
for bad in [lambda: vault.canvas_add("Out/Map.canvas"), lambda: vault.canvas_add("Out/Map.canvas", file="Nope.md"), lambda: vault.canvas_connect("Out/Map.canvas", a, "nope"), lambda: vault.canvas("Library.base")]:
    try:
        bad()
    except (ValueError, FileNotFoundError) as e:
        print("no:", type(e).__name__)
"#,
    );
    assert_eq!(state, State::Done, "{out}");
    assert_eq!(
        out,
        "Out/Map.canvas\n[('text', 0, 0, 250, 60), ('file', 400, 0, 400, 400), ('group', 0, 440, 900, 300)]\n[(True, True, 'reads', True)]\nBooks/Dune.md 2 Group\n[('text', 20), ('link', 120)] 1\nno: ValueError\nno: FileNotFoundError\nno: ValueError\nno: ValueError\n"
    );
    assert!(
        app.disk("Board.canvas").contains("\"mine\": 1"),
        "{}",
        app.disk("Board.canvas")
    );
}

/// A script is told when what it changed is not on disk, and of which file: it does not go
/// on as if it were. A note keeps the change as an edit that waits, as one typed does; a
/// file that is no note is left as it is, also where another program wrote it meanwhile.
#[test]
fn a_script_is_told_what_was_not_saved() {
    use notes_core::test_hooks::DENY_SAVE;
    const CHANGES: &str = r#"import vault
for change in [lambda: vault.write("Books/Dune.md", "new\n"), lambda: vault.append("Books/Emma.md", "more"), lambda: vault.set_property("Books/Ulysses.md", "status", "read"), lambda: vault.insert("Books/Emma.md", 0, "top"), lambda: vault.canvas_add("Board.canvas", text="second"), lambda: vault.add_view("Library.base", "Mine")]:
    try:
        change()
        print("saved")
    except (OSError, ValueError) as e:
        print("no:", e)
"#;
    // nothing can be written
    let mut app = App::new("unsaved", BOOKS);
    let before: Vec<String> = [
        "Books/Dune.md",
        "Books/Emma.md",
        "Books/Ulysses.md",
        "Board.canvas",
        "Library.base",
    ]
    .map(|f| app.disk(f))
    .into();
    DENY_SAVE.set(true);
    let (out, state) = app.script("Scripts/changes.py", CHANGES);
    assert_eq!(state, State::Done, "{out}");
    let told: Vec<&str> = out.lines().collect();
    for (line, file) in told.iter().zip([
        "Books/Dune.md",
        "Books/Emma.md",
        "Books/Ulysses.md",
        "Books/Emma.md",
        "Board.canvas",
        "Library.base",
    ]) {
        assert!(
            line.starts_with("no: ") && line.contains(file),
            "{file}: {out}"
        );
    }
    assert_eq!(told.len(), 6, "{out}");
    assert_eq!(
        Vec::from(
            [
                "Books/Dune.md",
                "Books/Emma.md",
                "Books/Ulysses.md",
                "Board.canvas",
                "Library.base"
            ]
            .map(|f| app.disk(f))
        ),
        before
    );
    // what was changed in the notes waits, and is saved once it can be; the other files are as they were
    DENY_SAVE.set(false);
    let fx = app.core.flush(&mut app.docs);
    assert!(
        !fx.iter().any(|e| matches!(e, Effect::Error { .. })),
        "{fx:?}"
    );
    assert!(
        app.disk("Books/Dune.md") == "new\n"
            && app.disk("Books/Emma.md").ends_with("more")
            && app.disk("Books/Ulysses.md").contains("status: read")
    );
    assert_eq!(
        (app.disk("Board.canvas"), app.disk("Library.base")),
        (before[3].clone(), before[4].clone())
    );

    // another program writes the canvas right before the script's card is to be written
    notes_core::test_hooks::BEFORE_VAULT_WRITE.set(Some(|at| {
        fs::write(at, "{\"nodes\":[],\"edges\":[],\"theirs\":1}").unwrap()
    }));
    let (out, _) = app.script("Scripts/card.py", "import vault\ntry:\n    vault.canvas_add(\"Board.canvas\", text=\"second\")\nexcept OSError as e:\n    print(\"no:\", e)\n");
    notes_core::test_hooks::BEFORE_VAULT_WRITE.set(None);
    assert!(
        out.starts_with("no: ") && out.contains("Board.canvas"),
        "{out}"
    );
    assert!(
        app.disk("Board.canvas").contains("theirs") && !app.disk("Board.canvas").contains("second")
    );
    assert!(
        app.core.vault.conflicts().is_empty(),
        "nothing is held of it to ask about"
    );

    // another program moves a note away right before the script's change of it is written:
    // the note is not made anew where it was, by no call that changes notes, and no later
    // save brings it back
    drop(app); // (one app at a time: `SERIAL`)
    let mut app = App::new("unsaved-moved", BOOKS);
    let books = app.root.join("V/Books");
    let before =
        ["Dune.md", "Emma.md", "Ulysses.md"].map(|f| fs::read_to_string(books.join(f)).unwrap());
    notes_core::test_hooks::BEFORE_VAULT_WRITE.set(Some(|at| {
        if at.is_file() && at.extension().is_some_and(|x| x == "md") {
            fs::rename(
                at,
                at.with_file_name(format!(
                    "Moved {}",
                    at.file_name().unwrap().to_string_lossy()
                )),
            )
            .unwrap();
        }
    }));
    let (out, state) = app.script("Scripts/changes.py", &CHANGES.replace(", lambda: vault.insert(\"Books/Emma.md\", 0, \"top\"), lambda: vault.canvas_add(\"Board.canvas\", text=\"second\"), lambda: vault.add_view(\"Library.base\", \"Mine\")", ""));
    notes_core::test_hooks::BEFORE_VAULT_WRITE.set(None);
    assert_eq!(state, State::Done, "{out}");
    assert_eq!(
        out.lines()
            .filter(|l| l.starts_with("no: ") && l.contains("moved away or deleted"))
            .count(),
        3,
        "{out}"
    );
    app.core.flush(&mut app.docs);
    for (file, was) in ["Dune.md", "Emma.md", "Ulysses.md"].iter().zip(before) {
        assert!(!books.join(file).exists(), "{file} is made anew");
        assert_eq!(
            fs::read_to_string(books.join(format!("Moved {file}"))).unwrap(),
            was,
            "{file}"
        );
    }
    assert!(app.core.vault.dirty().is_empty());
}

/// A script is told the file the user was on when they ran it: the one shown where the
/// script was run from the palette, else the one shown before the script and its output.
#[test]
fn a_script_knows_the_file_it_was_run_on() {
    let mut app = App::new("active", NOTES);
    let source = "import vault\nprint(vault.active())\n";
    app.run(Command::Open {
        rel: "Ideas.md".into(),
        new_tab: false,
    });
    assert_eq!(
        app.script("Scripts/on.py", source),
        ("Ideas.md\n".to_string(), State::Done),
        "run on the note shown"
    );
    // from the output tab, and from the script's own tab: still the note before them
    app.run(Command::RunScript(None));
    app.settle("Scripts/on.py");
    assert_eq!(app.shown("Scripts/on.py").0, "Ideas.md\n");
    app.run(Command::Open {
        rel: "Scripts/on.py".into(),
        new_tab: true,
    });
    app.run(Command::RunScript(None));
    app.settle("Scripts/on.py");
    assert_eq!(app.shown("Scripts/on.py").0, "Ideas.md\n");
    // a file that is no note counts; another script does not
    app.run(Command::Open {
        rel: "pic.png".into(),
        new_tab: true,
    });
    assert_eq!(app.script("Scripts/on.py", source).0, "pic.png\n");
}

/// A script asks the user for a text or a choice and waits for it: the answer is what the
/// call returns. A choice that is none of the options is not taken, and what is no
/// question at all is the script's error.
#[test]
fn a_script_asks_the_user_and_waits_for_the_answer() {
    let mut app = App::new("asks-user", NOTES);
    let rel = "Scripts/ask.py";
    let (out, state) = app.script(
        rel,
        r#"import vault
print("first")
name = vault.ask("Name of the report?", "Report")
print("name:", repr(name))
kind = vault.pick("Which notes?", ["all", "open"])
print("kind:", kind)
try:
    vault.pick("None to pick", [])
except TypeError as e:
    print("no:", e)
"#,
    );
    let asked = |text: &str, options: &[&str], default: &str| {
        State::Input(notes_script::Question {
            text: text.into(),
            options: options.iter().map(|o| o.to_string()).collect(),
            default: default.into(),
        })
    };
    assert_eq!(
        (out.as_str(), state),
        ("first\n", asked("Name of the report?", &[], "Report"))
    );
    // nothing answers by itself, and the wrong answer command does nothing
    app.core.tick(Instant::now(), &mut app.docs);
    app.run(Command::AllowScript {
        rel: rel.into(),
        allow: true,
    });
    assert!(matches!(app.shown(rel).1, State::Input(_)));
    app.run(Command::AnswerScript {
        rel: rel.into(),
        answer: "Weekly".into(),
    });
    app.settle(rel);
    assert_eq!(
        app.shown(rel),
        (
            "first\nname: 'Weekly'\n".to_string(),
            asked("Which notes?", &["all", "open"], "")
        )
    );
    app.run(Command::AnswerScript {
        rel: rel.into(),
        answer: "none of them".into(),
    });
    assert!(
        matches!(app.shown(rel).1, State::Input(_)),
        "no option of the question"
    );
    app.run(Command::AnswerScript {
        rel: rel.into(),
        answer: "open".into(),
    });
    app.settle(rel);
    assert_eq!(app.shown(rel), ("first\nname: 'Weekly'\nkind: open\nno: pick(): 'options' must be a list of at least one str\n".to_string(), State::Done));
    // a script that waits for an answer is stopped like one that runs
    let (_, state) = app.script(rel, "import vault\nvault.ask(\"?\")\nprint(\"never\")\n");
    assert!(matches!(state, State::Input(_)));
    app.run(Command::StopScript(Some(rel.into())));
    assert_eq!(app.shown(rel), (String::new(), State::Stopped));
}

/// The frame takes only what the runner told already, never waits for more (PERFPLAN step 5,
/// D5: `Run::next` cannot wait), and is woken by the runner's thread for everything it tells:
/// a script of many calls, its frames driven by those wakes alone (and by the frames the pump
/// asks for, `Effect::WakeAfter`), ends with its output in order, and its end wakes the frame.
#[test]
fn a_script_wakes_the_frame_and_is_never_waited_for() {
    use std::sync::{Condvar, Mutex};
    static WOKEN: (Mutex<u64>, Condvar) = (Mutex::new(0), Condvar::new());
    fn wake() {
        *WOKEN.0.lock().unwrap() += 1;
        WOKEN.1.notify_all();
    }
    let mut app = App::new("wakes", NOTES);
    app.core.wake = wake;
    let rel = "Scripts/many.py";
    let p = app.root.join("V").join(rel);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(
        p,
        "import vault\nfor i in range(200):\n    print(i, vault.read(\"Ideas.md\")[:2])\nprint(\"end\")\n",
    )
    .unwrap();
    app.core.rescan(&mut app.docs);
    app.run(Command::RunScript(Some(rel.into())));
    let until = Instant::now() + Duration::from_secs(60);
    let mut frames = 0;
    loop {
        let seen = *WOKEN.0.lock().unwrap();
        let fx = app.core.tick(Instant::now(), &mut app.docs);
        frames += 1;
        if app.shown(rel).1 != State::Running {
            break;
        }
        // (the next frame: when the runner wakes it, or when the pump asked for one)
        let after = (fx.iter())
            .filter_map(|e| match e {
                Effect::WakeAfter(d) => Some(*d),
                _ => None,
            })
            .min();
        let patience = until.saturating_duration_since(Instant::now());
        let woken = WOKEN.0.lock().unwrap();
        let (_woken, waited) = WOKEN
            .1
            .wait_timeout_while(woken, after.unwrap_or(patience).min(patience), |n| {
                *n == seen
            })
            .unwrap();
        assert!(
            after.is_some() || !waited.timed_out(),
            "the frame was not woken: {:?}",
            app.shown(rel)
        );
    }
    let want: String = (0..200).map(|i| format!("{i} An\n")).collect::<String>() + "end\n";
    assert_eq!(app.shown(rel), (want, State::Done));
    assert!(frames > 1);
}
