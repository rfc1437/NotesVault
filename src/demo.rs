//! Sample vault used for the `--screenshot` check (written to the temp folder).
use std::fs;
use std::path::PathBuf;

pub const WELCOME: &str = "# Welcome to your vault

This folder is now your **vault**. Every note is a plain Markdown file, so your notes stay yours.

## Getting started
- Create a note with ⌘N (Ctrl+N on Windows and Linux)
- Link notes by typing [[Ideas]] — click a link to open or create the note
- Switch between editing and reading with ⌘E (Ctrl+E)
- Find any file with ⌘O, run any command with ⌘P
- Drag pictures and files into the window, or paste them
- Tags like #getting-started show up in the right sidebar

## Tasks
- [x] Open a vault
- [ ] Write your first note
- [ ] Look at the graph view

> Tip: right-click a file in the list to rename or delete it.
";

const RELAUNCH: &str = "The old website is being rebuilt. The goal is a fast, easy-to-read site that works on a phone just as well as on a computer. All content is reviewed first and only what is needed moves over.

Order of the work packages:
- first review the content and drop outdated pages
- then define structure and navigation anew
- then the design, with clear typography and calm colors
- after that rework the texts and shrink the images
- finally test everything on phones and tablets

Every change is tried in a test environment first. Only when all pages load without errors and the links are right does the new version go live. Pages should load in under a second.

After the launch we watch for a week which pages are visited often and where visitors leave. That becomes the list for the next round. Open questions go into the [[Ideas]].

**Important:** before switching over, make a full backup of the old site and keep it in a second place so nothing gets lost.

Related: [[Household budget]] for the budget and [[Weekly planning]] for the dates. #project
";

const CANVAS: &str = r#"{"nodes":[{"id":"a1","type":"text","x":-300,"y":-120,"width":260,"height":120,"text":"Collect ideas\n\nEverything that should go into the relaunch."},{"id":"b2","type":"file","x":40,"y":-160,"width":360,"height":260,"file":"Projects/Website relaunch.md","color":"6"}],"edges":[{"id":"e1","fromNode":"a1","fromSide":"right","toNode":"b2","toSide":"left"}]}"#;

/// Write the sample vault (files are simply overwritten on each run).
pub fn vault() -> PathBuf {
    let d = std::env::temp_dir().join("notes-demo-vault");
    for f in ["Archive", "Notes", "Projects", "Travel", "Templates"] {
        let _ = fs::create_dir_all(d.join(f));
    }
    let files: &[(&str, &str)] = &[
        ("Welcome.md", WELCOME),
        ("Shopping list.md", "- [ ] Bread\n- [ ] Apples\n- [x] Coffee\n"),
        ("Ideas.md", "# Ideas\n\nLoose thoughts. See [[Welcome]] and [[Reading list]].\n\n- Garden planner #idea\n- Weekend at the lake #travel\n\n> [!tip] Remember\n> Write good ideas down right away.\n\n| Idea | Status |\n| --- | --- |\n| Garden | **in progress** |\n| Lake | planned |\n"),
        ("Goals.md", "# Goals for the year\n\n- Read more, see [[Reading list]]\n- Plan the [[Move 2027]]\n"),
        ("Recipes.md", "# Recipes\n\nFavorite dishes for the week. #cooking\n"),
        ("Projects/Garden planner.md", "# Garden planner\n\nBeds, sowing times and a watering plan. Linked from [[Ideas]].\n"),
        ("Projects/Household budget.md", "# Household budget\n\nMonthly expenses at a glance. #finance\n"),
        ("Projects/Reading list.md", "# Reading list\n\n1. A book about habits\n2. Notes on writing\n\nRelated: [[Ideas]] #books\n"),
        ("Projects/Move 2027.md", "# Move 2027\n\n- [ ] Get boxes\n- [ ] Change address\n"),
        ("Projects/Website relaunch.md", RELAUNCH),
        ("Projects/Weekly planning.md", "# Weekly planning\n\nDates and priorities of the week. See [[Website relaunch]].\n"),
        ("Templates/Daily note.md", "# {{title}}\n\nCreated on {{date}} at {{time}}\n\n## Tasks\n- [ ] \n"),
        ("Archive/2025 review.md", "# Review 2025\n"),
        ("Travel/Weekend at the lake.md", "---\ntitle: Weekend at the lake – October 2026\nstart: 2026-10-09\nend: 2026-10-11\ntags:\n  - travel\n  - hiking\n  - lake\nstatus: planned\nbooked: false\npeople: 2\n---\n# Weekend at the lake\n\nTwo quiet days by the water. #travel\n"),
        ("Notes/Meeting.md", "# Meeting\n\nTopics: [[Website relaunch]] and [[Welcome]]. #work\n"),
        ("Board.canvas", CANVAS),
    ];
    for (f, t) in files {
        let _ = fs::write(d.join(f), t);
    }
    d
}
