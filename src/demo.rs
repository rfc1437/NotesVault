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
    for f in ["Archive", "Books", "Notes", "Projects", "Travel/Places", "Templates"] {
        let _ = fs::create_dir_all(d.join(f));
    }
    let files: &[(&str, &str)] = &[
        ("Welcome.md", WELCOME),
        ("Shopping list.md", "- [ ] Bread\n- [ ] Apples\n- [x] Coffee\n"),
        ("Ideas.md", "# Ideas\n\nLoose thoughts. See [[Welcome]] and [[Reading list]].\n\n- Garden planner #idea\n- Weekend at the lake #travel\n\n> [!tip] Remember\n> Write good ideas down right away.\n\n| Idea | Status |\n| --- | --- |\n| Garden | **in progress** |\n| Lake | planned |\n"),
        ("Goals.md", "# Goals for the year\n\n- Read more, see [[Reading list]]\n- Plan the [[Move 2027]]\n"),
        ("Recipes.md", "# Recipes\n\nFavorite dishes for the week. #cooking\n"),
        ("Study notes.md", "---\naliases:\n  - Physics\n---\n# Study notes\n\nEnergy and mass: $E = mc^2$, and the sum $\\sum_{i=1}^{n} i = \\frac{n(n+1)}{2}$.[^1]\n\n$$\n\\int_0^\\infty e^{-x} dx = 1\n$$\n\n## How a note grows\n\n```mermaid\ngraph LR\n  A[Idea] --> B{Worth it?}\n  B -->|yes| C(Draft)\n  B -.->|no| D[Archive]\n  C --> E((Done))\n```\n\n## Open questions\n\n- Light as a wave ^wave\n\t- double slit\n\t- interference\n\t\t- needs coherent light\n\t\t- shows bands on a screen\n- Light as a particle^[photons carry energy in quanta]\n\t- photoelectric effect\n\n> [!question]- Spoiler\n> Both, depending on the experiment.\n\nSee [[Ideas#Ideas]] and [[#How a note grows]].\n\n[^1]: Gauss found this as a schoolboy.\n"),
        ("Projects/Garden planner.md", "# Garden planner\n\nBeds, sowing times and a watering plan. Linked from [[Ideas]].\n"),
        ("Projects/Household budget.md", "# Household budget\n\nMonthly expenses at a glance. #finance\n"),
        ("Projects/Reading list.md", "# Reading list\n\nWhat I am reading right now:\n\n```base\nfilters:\n  and:\n    - file.hasTag(\"book\")\n    - status != \"done\"\nviews:\n  - type: table\n    name: Up next\n    order:\n      - file.name\n      - author\n      - status\n      - pages\n```\n\nRelated: [[Ideas]] and ![[Library.base#Gallery]] #books\n"),
        ("Projects/Move 2027.md", "# Move 2027\n\n- [x] Compare the offers of three moving companies, ask each for a written quote with insurance, and pick the one that can also take the piano up the narrow staircase in the new house\n- [ ] Get boxes, tape and blankets from the hardware store, and collect the spare boxes the neighbours offered last week\n- [ ] Change address\n"),
        ("Projects/Website relaunch.md", RELAUNCH),
        ("Projects/Weekly planning.md", "# Weekly planning\n\nDates and priorities of the week. See [[Website relaunch]].\n"),
        ("Templates/Daily note.md", "# {{title}}\n\nCreated on {{date}} at {{time}}\n\n## Tasks\n- [ ] \n"),
        ("Archive/2025 review.md", "# Review 2025\n"),
        ("Travel/Weekend at the lake.md", "---\ntitle: Weekend at the lake – October 2026\nstart: 2026-10-09\nend: 2026-10-11\ntags:\n  - travel\n  - hiking\n  - lake\nstatus: planned\nbooked: false\npeople: 2\n---\n# Weekend at the lake\n\nTwo quiet days by the water. #travel\n"),
        ("Notes/Meeting.md", "# Meeting\n\nTopics: [[Website relaunch]] and [[Welcome]]. #work\n"),
        ("Board.canvas", CANVAS),
        ("Travel/Places/Lake Constance.md", "---\ncoordinates:\n  - \"47.63\"\n  - \"9.37\"\ncolor: blue\nvisited: 2026-10-09\ntags:\n  - place\n---\nA weekend by the water.\n"),
        ("Travel/Places/Vienna.md", "---\ncoordinates: \"48.2082, 16.3738\"\ncolor: red\nvisited: 2025-05-02\ntags:\n  - place\n---\nCoffee houses and museums.\n"),
        ("Travel/Places/Lisbon.md", "---\ncoordinates: \"38.7223, -9.1393\"\ncolor: orange\ntags:\n  - place\n---\nOn the list for spring.\n"),
        ("Travel/Places/Copenhagen.md", "---\ncoordinates: \"55.6761, 12.5683\"\ncolor: green\nvisited: 2024-08-20\ntags:\n  - place\n---\nBikes everywhere.\n"),
        ("Places.base", "filters:\n  and:\n    - file.hasTag(\"place\")\nviews:\n  - type: map\n    name: Map\n    coordinates: note.coordinates\n    markerColor: note.color\n    order:\n      - file.name\n      - visited\n  - type: list\n    name: List\n    markers: number\n    indentProperties: true\n    order:\n      - file.name\n      - visited\n"),
        ("Books/Dune.md", "---\nauthor: Frank Herbert\nstatus: reading\nrating: 5\npages: 612\ncover: \"#c2410c\"\ntags:\n  - book\n---\n# Dune\n\nNotes on the book.\n"),
        ("Books/The Left Hand of Darkness.md", "---\nauthor: Ursula K. Le Guin\nstatus: done\nrating: 5\npages: 304\nfinished: 2026-08-14\ncover: \"#0f766e\"\ntags:\n  - book\n---\n# The Left Hand of Darkness\n\nNotes on the book.\n"),
        ("Books/Project Hail Mary.md", "---\nauthor: Andy Weir\nstatus: done\nrating: 4\npages: 476\nfinished: 2026-06-02\ncover: \"#1d4ed8\"\ntags:\n  - book\n---\n# Project Hail Mary\n\nNotes on the book.\n"),
        ("Books/Piranesi.md", "---\nauthor: Susanna Clarke\nstatus: to read\npages: 272\ncover: \"#7c3aed\"\ntags:\n  - book\n---\n# Piranesi\n\nNotes on the book.\n"),
        ("Books/The Overstory.md", "---\nauthor: Richard Powers\nstatus: to read\npages: 502\ncover: \"#15803d\"\ntags:\n  - book\n---\n# The Overstory\n\nNotes on the book.\n"),
        ("Books/Klara and the Sun.md", "---\nauthor: Kazuo Ishiguro\nstatus: done\nrating: 3\npages: 303\nfinished: 2026-03-21\ncover: \"#b45309\"\ntags:\n  - book\n---\n# Klara and the Sun\n\nNotes on the book.\n"),
        ("Library.base", "filters:\n  and:\n    - file.hasTag(\"book\")\nformulas:\n  pages_per_star: \"if(rating, (pages / rating).toFixed(0), \\\"\\\")\"\nproperties:\n  author:\n    displayName: Author\n  formula.pages_per_star:\n    displayName: Pages per star\nviews:\n  - type: table\n    name: All books\n    order:\n      - file.name\n      - author\n      - status\n      - rating\n      - pages\n      - finished\n    sort:\n      - property: rating\n        direction: DESC\n    summaries:\n      pages: Sum\n      rating: Average\n  - type: kanban\n    name: By status\n    groupBy:\n      property: note.status\n      direction: ASC\n    order:\n      - file.name\n      - author\n  - type: cards\n    name: Gallery\n    image: note.cover\n    imageAspectRatio: 0.6\n    order:\n      - file.name\n      - author\n      - rating\n"),
    ];
    for (f, t) in files {
        let _ = fs::write(d.join(f), t);
    }
    d
}
