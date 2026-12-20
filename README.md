# Notes Vault

A fast, local-first notes app for Markdown, written in Rust.

Your notes are plain `.md` files in a folder on your disk: the **vault**. Notes Vault reads and
writes those files directly. There is no database, no account and no cloud, so your notes stay
readable with any text editor and work with whatever backup or sync tool you already use.
Notes link to each other with `[[wiki links]]`, so the vault grows into a personal knowledge
base you can browse, search and see as a graph.

![Notes Vault showing a note with the file list](docs/images/main.png)

## Documentation

The **[documentation](docs/README.md)** explains every feature step by step, with pictures:
[getting started](docs/getting-started/create-a-vault.md), the
[window](docs/user-interface/window.md), [writing Markdown](docs/editing/basic-formatting-syntax.md),
[links](docs/linking/internal-links.md), [Bases](docs/bases/introduction.md), the
[canvas](docs/features/canvas.md) and more. In the app, **Help → Online Documentation** (or the
command *Open online documentation*) opens it. The lists below are the overview; each group
names the pages with the details.

## Features

**Writing** ([views](docs/editing/views-and-editing-mode.md), [formatting](docs/editing/basic-formatting-syntax.md), [editing aids](docs/editing/editing-aids.md), [properties](docs/editing/properties.md), [attachments](docs/editing/attachments.md), [saving](docs/files/saving.md))
- Three views per tab: **Live Preview** (formatted text; the line you click turns into raw
  Markdown), **Source mode** (plain Markdown with syntax highlighting) and **Reading view**.
  Switch with ⌘E / Ctrl+E or the button in the note header.
- Markdown with headings, bold/italic/strikethrough/highlight, lists, task checkboxes,
  quotes, callouts, code blocks, tables, links and `#tags`.
- `[[` opens link suggestions for notes and attachments; `[[Note#` suggests its headings.
  Links and embeds can point at a heading (`[[Note#Heading]]`) or a block (`[[Note#^id]]`).
- `/` at the start of a word opens slash commands (headings, lists, callouts, tables, math,
  diagrams, footnotes, a base, today's date …).
- Footnotes (`[^1]` and inline `^[…]`), math (`$…$`, `$$…$$`, shown as readable symbols),
  Mermaid flowcharts, and folding of headings, lists and callouts.
- Find and replace in the open note (⌘F, ⌥⌘F / Ctrl+H) with highlighted matches.
- Hovering a link shows a preview of the note.
- **Format** and **Insert** menus: headings, lists, checkboxes, links, tables, callouts,
  code blocks, the current date and time, templates, attachments.
- **Properties**: YAML front matter is shown as a typed editor (text, list, tags, number,
  checkbox, date with a calendar, date-time). You can add, retype or remove properties one
  at a time. Parts the editor doesn't understand are kept as they are.
- Pictures and files dragged into the window or pasted from the clipboard are copied into
  the vault and embedded with `![[…]]`. Embedded notes are shown inline.
- PDFs open in a page viewer and audio files in a player, as tabs or embedded in notes.
- Pictures (SVG among them) open in a viewer with zoom. Text and data files open in the app
  too: `txt` and `log` as their lines, JSON and XML formatted and in colours, YAML in
  colours, CSV as a table ([text and data files](docs/features/text-and-data-files.md)).
- Workbooks (`xlsx`, `xls`, `ods`) open as the tables of their sheets, documents (`docx`)
  as their text with their pictures, presentations (`pptx`) as an outline of their slides.
  The agent and scripts read all three as Markdown. How much of a long file is shown, and
  how much the agent reads, are settings (0 = no limit); a file that is cut offers **Load
  the whole file**.
- A file of any other kind (`doc`, `zip`…) opens as a tab with its name, type, size and
  date and the button **Open in default app**: no other program starts on a click.
- HTML files open as pages (Windows, macOS): without scripts, and with nothing loaded from
  the web. Their source is a click away.
- Notes save automatically as you type, with the line endings their file has (`\r\n` or `\n`;
  mixed ones become the kind most lines have, once the note is edited). File recovery keeps
  snapshots of edited notes (every few minutes, kept for a week by default) that you can look
  at and restore.
- Changes that other programs (an editor, a sync tool) make to the vault show up at once: the
  system reports them, and open notes are reloaded in place with the cursor, selection and
  scroll position kept. If a note was edited here at the same time, a dialog asks whether to
  reload it or to overwrite the outside changes.
- Note composer: merge a note into another one, or move the selected text into a new note.
- Slides: a note split at `---` lines becomes a full-window presentation.

**Organizing and finding** ([files](docs/files/manage-notes.md), [tabs](docs/user-interface/tabs.md), [search](docs/features/search.md), [backlinks](docs/linking/backlinks.md), [graph](docs/features/graph-view.md), [canvas](docs/features/canvas.md), [daily notes](docs/features/daily-notes.md), [templates](docs/features/templates.md))
- A file list with folders; create, rename, delete (into the vault's `.trash` folder) and
  bookmark files. Renaming or moving a note updates the links that point to it, wiki and Markdown links alike.
- A trash view (the bin at the bottom of the ribbon): look at what was deleted without editing
  it, restore it to the folder it came from, delete it for good, or empty the trash.
- Tabs with back/forward history; drag a tab along the strip to reorder it. The open tabs of each vault come back on the next start.
- Full-text search, a quick switcher (⌘O / Ctrl+O) and a command palette (⌘P / Ctrl+P).
- Right sidebar with backlinks (linked and unlinked mentions), outgoing links, all tags and
  the outline of the current note.
- **Graph view** of how notes link to each other.
- **Canvas**: an infinite board with text cards, note cards, pictures and arrows, stored in the
  open [JSON Canvas](https://jsoncanvas.org) format (`.canvas`).
- Daily notes (one note per day), unique notes named by date and time, a random note, and
  templates with `{{title}}`, `{{date}}` and `{{time}}`.
- Aliases from the `aliases` property work in links and the quick switcher.
- Drag files and folders in the file list to move them; links with folder paths follow.

**Bases** ([introduction](docs/bases/introduction.md), [views](docs/bases/views.md), [filters](docs/bases/filters.md), [syntax](docs/bases/bases-syntax.md), [functions](docs/bases/functions.md))
- `.base` files (and ```` ```base ```` blocks in notes) show notes as a **table**, **cards**,
  **list**, **kanban** board or **map**, with filters, formulas, sorting, grouping and summaries,
  in the same YAML format as the original app.
- Filters are built by pointing and clicking (property, operator, value), in nested
  all / any / none groups, or written as formulas.
- Tables: click and Shift-click to select cells; arrows, Tab, Enter, Esc, Backspace, ⌘A,
  ⌘C/⌘V (as tab-separated text) and ⌘Z for property changes. Row height, column summaries
  and your own summary formulas.
- Cards with size, image fit and aspect ratio; lists with bullets or numbers; a manual group
  order; maps with coloured pins from a coordinates property (map tiles are loaded from the web).
- A view is computed once per change, in the background in a large vault (it says
  *Computing…* meanwhile; [when a base is computed](docs/bases/introduction.md#when-a-base-is-computed)).

**Agent** ([agent](docs/features/agent.md))
- An AI assistant in the right sidebar that works on the vault, with a model at an endpoint
  you name: OpenAI-compatible (Ollama, llama.cpp, OpenAI, OpenRouter…) or
  Anthropic-compatible. Without an endpoint there is no agent, and nothing is sent anywhere.
- It finds and reads notes, edits them, and runs Python in the scripts' sandbox for the rest.
  Before it changes anything it asks, by the kind of change: editing notes, writing scripts,
  moving and trashing files are each allowed on their own, once, for a session or for good.
- It can search the web and read pages, with web access switched on: in the window on
  macOS with the system's web view (on Windows written so, never built or run), on Linux with
  [Ladybird or Obscura installed](docs/features/agent.md#the-web) (on Arch and Omarchy
  `ladybird-bin`, or `obscura-browser-bin` from the AUR; without one everything else works).
  It asks first in every session. For a model that reads pictures it can also take a
  [picture of a page](docs/features/agent.md#the-web), with **The model reads pictures**
  switched on. Not in a terminal on Windows and macOS.
- The vault brings its own instructions (`AGENTS.md`) and skills (`Skills/`). `@` mentions a
  note, `/` lists commands; a session can be saved as a note. The API key is kept in the
  system's password store. In the terminal it is a tab with a prompt (see `TUIGAP.md`).

![The agent in the sidebar, after it searched the web and read a page](docs/images/agent-web.png)

**Git** ([git](docs/features/git.md))
- A vault in a git repository shows what changed since the last commit: new, changed and
  conflicting files are coloured in the file list and the bookmarks, and so is a folder with
  changes inside. Git is built in; no `git` program is needed.
- Commit all changes of the vault from the Git panel, with a message; start a repository in
  a vault that has none.
- Clone a repository into a new folder and open it as a vault (**Git: Clone repository…**,
  or **Clone** on the vault screen), with progress, cancel and sign-in.
- Fetch, pull and push over `https://` or SSH from the Git panel, with progress and cancel; a push
  the remote does not take offers the pull that comes first.
- The remote is checked in the background, at the opening of a vault and every few minutes
  (a setting, which also switches it off): files a pull would change are blue, those changed
  here too red, `↓n` in the vault bar says how many commits wait, a notice offers the pull
  when you open the vault, and the Git panel shows what a pull would bring to each file
  ([remote changes](docs/features/git.md#remote-changes)).
- Let the agent suggest the commit message from the changes, when you ask for one (a
  button in the Git panel, or the command); it stays yours to edit.
- When git cannot do something, a dialog says what and why, and **Start chat** asks the
  agent about it in a new session. The agent has git tools of its own: it reads status,
  diffs, history and the sides of a conflict without asking, and asks before it commits,
  resolves, aborts a merge, fetches, pulls or pushes. It never signs in for you.
- Sign in at a remote with a user name and password or a token (a personal access token
  for GitHub): asked for when the remote wants it, kept in the system's password store, and
  what failed is done again. (Git's credential helpers are not used: enter the token once.)
  A vault can have a sign-in of its own, used before the one kept for the host.
- Merge the branch your branch follows (**Git: Merge upstream**): a fast-forward or a merge
  commit where the changes fit together; where they conflict, settle the files, mark them
  resolved and conclude the merge from the panel, or abort it.
- When a pull or merge stops at conflicts, the app asks: let the agent help, settle them
  yourself, or abort. With the agent, a new session goes through the files one by one —
  it shows what each side changed and what it proposes, and asks before every edit, every
  "resolved" and the concluding commit.
- The Git panel of the right sidebar (**Git: Show changes** in the palette) lists them in
  groups, deleted files included, under the branch and how far it is from its remote.
- The History panel (**Git: Show file history**) lists the commits that changed the file
  shown, with date and author.
- A diff tab shows what changed in a file, against the last commit, in one commit, or what
  a pull would bring, line by line in one column or side by side.
- Every git action is in the command palette (**Git: …**), and the settings have a page
  **Git**: the diff layout, the background check and its interval, and the stored sign-ins
  with **Forget**.

![The Git panel beside the changes of a note](docs/images/git-diff.png)

![What waits on the remote: blue and red names, the indicator and the Git panel](docs/images/git-incoming.png)

**Scripts** ([scripts](docs/features/scripts.md))
- Python files (`.py`) in the vault are scripts: they open in an editor tab with syntax
  colours and run with one click. A script lists, reads and searches the notes through its
  `vault` module, and creates and changes notes the way a command does. It reads the rows of
  a base, makes bases and canvases and changes their views, cards and arrows, and exports
  notes as PDF.
- Every script is a command of the command palette, and knows the note it was run on; it
  can ask for a text or a choice while it runs.
- What a script prints is shown in an output tab as Markdown, block by block while it runs:
  links in it can be clicked. The output is not saved.
- Scripts run in a sandbox (the [Monty](https://github.com/pydantic/monty) interpreter, in a
  program of its own): they see the vault folder read-only and nothing else of the machine, and
  are never handed to the Python installed on the system. Renaming, moving and trashing files
  is asked about once per run.

**App** ([vaults](docs/files/manage-vaults.md), [settings](docs/user-interface/settings.md), [hotkeys](docs/user-interface/hotkeys.md), [workspaces](docs/user-interface/workspaces.md), [web viewer](docs/features/web-viewer.md), [NotesVault URL](docs/advanced/notesvault-url.md))
- Several vaults: switch from the button at the bottom left, or manage, create and open vaults
  on the vault screen. **⋯ → Preferences…** there sets what is a vault's own: its folders
  for templates, attachments and unique notes, and a git sign-in for that vault alone.
- Split panes (right or down), stacked tabs, and tabs in their own window.
- A native macOS menu bar (File, Edit, Insert, Format, View, Window, Help); on other systems
  the same menus are in the window.
- Settings: dark and light mode, theme presets and accent colour, font size, readable line
  length, default views, English or German, your own keyboard shortcuts for every command.
- On Linux (Wayland) a trackpad scrolls as on macOS: the scroll coasts on after the fingers
  lift, at a [speed you set](docs/user-interface/settings.md#trackpad-scrolling-on-linux).
- Saved layouts (workspaces) with sidebars and tabs.
- A web viewer tab (macOS and Windows) that can also open links from notes.
- `notesvault://` links open notes from other apps, for example
  `notesvault://open?vault=My%20Notes&file=Projects/Plan`. Also `new` (with `name` and
  `content`), `search` (`query`) and `daily`; `path=` takes an absolute file path, and
  `exact=` the path of one file in the vault (`Projects/Plan.md`), which is opened and no
  other. The macOS app registers the scheme; on Windows and Linux pass the link to the
  program as an argument.
  “Copy NotesVault URL” puts the link of the current file on the clipboard: with `file=`,
  which earlier versions follow, and with `exact=`, so that it goes on meaning that file.
- An attachment that is dropped, pasted or inserted is embedded by its name, by its path
  where the name is shared, and by its exact path (`![[/pic.png]]`, from the top of the
  vault, `%XX` for signs a link reads otherwise) where neither would lead to that file.

![Typed properties editor](docs/images/properties.png)

## Platforms

Notes Vault is built with [eframe/egui](https://github.com/emilk/egui) and runs on macOS,
Windows and Linux. Development and testing happen on macOS; the Windows and Linux builds
are expected to work but are less tested.

## Terminal (TUI)

The same app also runs in a terminal, for a vault on a machine you reach over SSH (or when a
window is not wanted). It works on the vault in place, with the same core as the window, and
shares the settings, the list of vaults, the open tabs and the saved layouts with it.

```sh
notes-vault-tui [VAULT_DIR]      # the terminal program (needs none of the window's libraries)
notes-vault --tui [VAULT_DIR]    # the same, from the window's program
```

Without a folder it opens the vault that was open last. `notes-vault-tui --keys` prints all
keys; `?` shows them in the app. A note opens in the reading view; `i` or `e` edits it in a
vim-style editor (lines wrap at words; vim's operators, motions, text objects and counts).

```text
 Ideas
 ‹ ›  Ideas
 ▤ Files  / ★           │ Ideas                                            │ ← Backlinks  → # ≡
 ▾ Archive              │                                                  │ Linked mentions  5
     2025 review        │ Ideas                                            │ Garden planner
 ▾ Books                │                                                  │   Beds, sowing times …
     Dune               │ Loose thoughts. See Welcome and Reading list.    │ Reading list
     Klara and the Sun  │                                                  │   Related: [[Ideas]] …
     Piranesi           │ • Garden planner #idea                           │ Website relaunch
     Project Hail Mary  │ • Weekend at the lake #travel                    │   After the launch we…
     The Left Hand of D │                                                  │ Study notes
     The Overstory      │ ▌ ▾ Remember                                     │   See [[Ideas#Ideas]]…
 ▾ Notes                │ ▌ Write good ideas down right away.              │ Welcome
     Meeting            │                                                  │   - Link notes by typ…
 ▾ Projects             │ Idea   │ Status                                  │
     Garden planner     │ ───────┼────────────                             │ Unlinked mentions  0
     Household budget   │ Garden │ in progress                             │
     Move 2027          │ Lake   │ planned                                 │
     Reading list       │                                                  │
     Website relaunch   │                                                  │
     Weekly planning    │                                                  │
 ▾ Templates            │                                                  │
     Daily note         │                                                  │
 READ   ? keys                                         5 backlinks  50 words  253 characters  vault
```

| Key | What it does |
| --- | --- |
| `?` / `F1` | all keys for where you are |
| `q` | quit (saves first; where something cannot be saved it asks: `y` quit anyway, `q` try again, `Esc` stay) |
| `Tab` / `Shift-Tab`, `Ctrl-w` `h` / `l` | next / previous panel (file tree, note, right sidebar), the panel to the left / right |
| `Ctrl-o` | quick switcher: open or create a note |
| `:` / `Ctrl-p` | command palette |
| `S` | search in all files (`/` too, but in the note `/` finds in the note) |
| `j` `k` `h` `l` `gg` `G` `Ctrl-d` `Ctrl-u` `Ctrl-f` `Ctrl-b` | move, the same in every list and view (the arrows and `PgDn` `PgUp` `Home` `End` too); in a line typed into `Ctrl-j` `Ctrl-k` |
| `n` / `N`, `Enter` | next / previous link, task or property; follow, check or edit it |
| `i` / `e` | edit in insert / normal mode; `Esc` back to the reading view |
| `Ctrl-s` | save now: edits, open tabs and settings (edits are also saved as you type) |
| `gt` / `gT`, `]` / `[`, `x` | next / previous tab, close the tab |
| `B` / `O` | right sidebar: backlinks / outline |
| `Ctrl-z` | suspend (`fg` comes back) |

Over SSH it needs nothing but the terminal. A yank goes to the clipboard of the machine
you sit at as OSC 52, where the terminal allows it; inside tmux, set `set -g
set-clipboard on`. A hangup (the connection lost, the terminal closed) saves pending edits
before the program ends; where something could not be saved then, the program says what
and ends with status 1.

What the terminal does not do (the graph, pictures, PDFs, the canvas board, editing bases,
split panes…) and how it differs from the window is listed in [TUIGAP.md](TUIGAP.md); the
documentation has an introduction: [The terminal app](docs/advanced/terminal.md).

## Build and run

You need a recent Rust toolchain (edition 2024; the script runner's interpreter needs Rust
1.98). The project is a Cargo workspace of eleven crates:

- `notes-vault` (the top folder, `src/`): the window (eframe/egui) and the `notes-vault` program.
- `crates/notes-core`: everything that is not drawing: vault, notes, links, search, Bases,
  canvas files, snapshots, settings, commands.
- `crates/notes-content`: the files of a vault that are no notes: their kinds, their text,
  and the pages of a PDF.
- `crates/notes-tui`: the terminal frontend (ratatui, crossterm, edtui) and the
  `notes-vault-tui` program.
- `crates/notes-script`: the [scripts](docs/features/scripts.md) of a vault for both
  frontends: their runs, the `vault` module they import, and what is told between the app
  and the program that runs them. It works on the public interface of `notes-core` alone;
  the core hands the script commands to it (`notes_core::script::Host`).
- `crates/notes-git`: [git](docs/features/git.md) for a vault, in-process with libgit2
  (`git2`), on a thread of its own. On the public interface of `notes-core`
  (`notes_core::git::Host`).
- `crates/notes-agent`: the [agent](docs/features/agent.md) of a vault: its sessions, its
  tools, and the endpoint it talks to (through `rig-core`, over the HTTP client the build
  has). On the public interface of `notes-core`, like the scripts
  (`notes_core::agent::Host`).
  Its tests talk to a stub endpoint on the machine. Tests against a real model are built
  only with the feature `live-tests` and run by name; they read the endpoint from the
  settings of opencode on the machine.
- `crates/notes-script-runner`: the `notes-vault-script` program, which runs one script in
  the sandbox (Monty is linked into this program alone). The frontends start it from the
  folder their own program is in, so the programs are shipped together.
- `crates/notes-web`: the agent's [web tools](docs/features/agent.md#the-web) on a browser:
  one request after the other with their time limits and address rules, the script that
  reads a page as Markdown (`extract.js`, with rules per search engine in `rules/`), and on
  Linux the finding of Ladybird and Obscura. On the public interface of `notes-core`
  (`notes_core::web::Host`).
- `crates/notes-web-runner`: the `notes-vault-web` program (Linux; elsewhere it does
  nothing), which starts Ladybird or Obscura unseen for one request and ends all of it
  after, also when the app is killed. Shipped beside the others.
- `crates/notes-ios`: what the app for iPhone and iPad calls (UniFFI), and `apple/`, that
  app. Built, tested in the simulator and tried on a device, not yet released; see
  [below](#iphone-and-ipad).
  A workspace member that `cargo build` does not make.

The terminal's editor is a fork of the `edtui` crate in `vendor/edtui` (word wrap, more
of vim), used through `[patch.crates-io]`; it is not a workspace member, its own tests run with
`cargo test --manifest-path vendor/edtui/Cargo.toml`. `vendor/edtui/VENDORED.md` says what was
changed.

libgit2 is built from `vendor/libgit2-sys`, a copy of the `libgit2-sys` crate with one change:
on Windows it uses libgit2's own HTTP client with Schannel in place of WinHTTP, which cannot
sign in at a GitHub enterprise. `vendor/libgit2-sys/VENDORED.md` says why and how to update.

```sh
cargo run --release        # start the app
cargo build --release      # all four programs: target/release/notes-vault, notes-vault-tui, notes-vault-script and notes-vault-web
cargo test                 # the tests of every crate but notes-ios; cargo test --workspace: all of them
cargo test --workspace --features timing-tests   # also the tests that depend on real time (waits, locks held by another process)
cargo test --release --features timing-tests --bin notes-vault perf_bench -- --ignored --nocapture   # the benchmark of PERFPLAN.md (docs/advanced/performance.md)
cargo run -- --screenshot shots/now.png   # render the sample vault, save a PNG, exit
cargo run -- --screenshot shots/graph.png --view graph   # one scene of it (`shot_scene` in src/main.rs)
cargo run -- --screenshot shots/git.png --view git       # git scenes (git, git-diff, git-diff-split, git-history, settings-git): the sample vault is made a repository first
cargo run -- --screenshot shots/incoming.png --view git-incoming   # what waits on the remote (git-incoming: tree, chip and Git panel; git-incoming-diff: the same with what a pull would bring to a note in a tab; git-notice: the notice): with a local remote that is ahead, and a clash
cargo run -- --screenshot shots/prefs.png --view vault-prefs   # the preferences of a vault, on the vault screen
cargo run -- --screenshot shots/agent.png --view agent-web   # the agent in the sidebar, with a session that searched the web (no endpoint is asked)
cargo run --release -p notes-tui -- [VAULT_DIR]   # the terminal program
```

`cargo run` builds only the program it starts. Scripts need `notes-vault-script` next to it:
run `cargo build` (with the same profile) once, and again after changing
`crates/notes-script-runner` or `crates/notes-script`.

To install what you built on your own machine, as an app the system knows, each system has a
script that builds the release and puts it in place (run it again to update):

| System | Script | Installs into |
| --- | --- | --- |
| macOS | [`packaging/install-macos.sh`](#release-macos) | `~/Applications/NotesVault.app`, with an ad-hoc signature (no Apple developer account needed) |
| Windows | [`packaging\install-windows.ps1`](#release-windows) | `%LOCALAPPDATA%\Programs\NotesVault`, with a Start menu shortcut |
| Linux | [`packaging/install-linux.sh`](#release-linux) | `~/.local`, with an entry in the app launcher |

### iPhone and iPad

A native app for iPhone and iPad over the same core. It is built, passes its tests in the
iPhone and iPad simulator and was tried by hand on a device; it is not released. It has vaults in the app's own folder (shown
in the Files app), the file tree, tabs, the command palette with the window's keys, the
quick switcher and settings; a note in the reading view, Live Preview with the properties
editor and Source mode, with the editing aids of the window; the search in all files, the
inspector, file recovery, templates, daily, unique and random notes and the note composer;
git over `https://` (commit, clone, fetch, pull, push, merge with its conflicts, history and
diffs); pictures, PDFs, sounds, text and data files in their tabs, Quick Look and the share
sheet for the rest, and attachments; bases in their five layouts; the canvas; the graph
view; and `notesvault://` links. No agent and no scripts.
[The iPhone and iPad app](docs/advanced/iphone.md) describes it for users,
[IPHONEGAP.md](IPHONEGAP.md) what differs from the window.

![The iPad app: the file tree beside a note](docs/images/ios-ipad-main.png)

It needs Xcode with an iOS simulator, [XcodeGen](https://github.com/yonaskolb/XcodeGen)
(`brew install xcodegen`) and the Rust targets (`rustup target add`): `aarch64-apple-ios`
for a device, and for the simulator `aarch64-apple-ios-sim` on a Mac with Apple silicon,
`x86_64-apple-ios` on one with an Intel processor.

```sh
apple/sim.bash                  # generate the project, build, run the tests in an iPhone and an iPad simulator
TEST_RUNNER_NOTESVAULT_SHOTS="$PWD/docs/images" apple/sim.bash    # the same, and take the pictures of the documentation
apple/generate_bindings.bash    # after a change to the interface of crates/notes-ios: write apple/Generated again (committed)
cd apple && xcodegen generate && xcodebuild build -project NotesVault.xcodeproj -scheme NotesVault \
    -configuration Release -destination generic/platform=iOS -derivedDataPath build CODE_SIGNING_ALLOWED=NO   # the build for a device, unsigned
```

`apple/project.yml` is the project (the `.xcodeproj` is written from it and not kept);
`apple/build_rust_core.bash` builds `crates/notes-ios` as a static library before Xcode
compiles the Swift code. The first build takes minutes: OpenSSL is built from source for the
crates that ask for it on iOS.

On Linux the window needs a C toolchain and a few libraries to build; on Ubuntu 24.04:
`sudo apt install build-essential pkg-config libssl-dev libasound2-dev libwayland-dev
libxkbcommon-dev libfontconfig1-dev`. The terminal program alone (`cargo build --release -p
notes-tui`) needs only the first three of them: git is built in (libgit2, a C library) and
speaks HTTPS through the system's OpenSSL. At run time `notes-vault-tui` needs the C runtime
(`libc`, `libm`, `libgcc_s`) and OpenSSL (`libssl.so.3`, `libcrypto.so.3`);
`notes-vault` needs ALSA's `libasound.so.2` as well, even for `--tui` (display and GPU
libraries are loaded only when a window opens).

On Windows `notes-vault.exe` is a GUI program, so the shell does not wait for
`notes-vault --tui`: use `notes-vault-tui.exe`, a console program, or `start /wait notes-vault
--tui` (cmd) or `Start-Process -Wait -NoNewWindow notes-vault -ArgumentList --tui` (PowerShell).

On Windows the web viewer uses WebView2. With the GNU toolchain (`x86_64-pc-windows-gnu`)
the build script copies `WebView2Loader.dll` next to the executable; ship that DLL together
with `notes-vault.exe`. The MSVC toolchain links the loader statically and needs no DLL.

## Release (macOS)

```sh
packaging/release-macos.sh
```

This produces in `dist/`:

| Artifact | What it is |
| --- | --- |
| `NotesVault.app` | app bundle (`de.rfc1437.notesvault`), icon, version from `Cargo.toml`; the terminal program is `Contents/MacOS/notes-vault-tui`, the script runner `Contents/MacOS/notes-vault-script` |
| `NotesVault-<version>.dmg` | compressed disk image with the app and an Applications shortcut |

The terminal program sits inside the bundle (where macOS bundles keep their helper tools, and
signed with the app), so the app and its terminal program are always the same version. Put
it on the PATH with `ln -s /Applications/NotesVault.app/Contents/MacOS/notes-vault-tui
/usr/local/bin/`.

Options (environment variables):

- `SIGN_IDENTITY="Developer ID Application: … (TEAMID)"`: sign for distribution. The
  default is an ad-hoc signature, which runs on the Mac it was built on.
- `NOTARY_PROFILE=<profile>`: notarize and staple the DMG (run `xcrun notarytool store-credentials` first).
- `UNIVERSAL=1`: build for Apple silicon and Intel and merge them (needs
  `rustup target add x86_64-apple-darwin aarch64-apple-darwin`).
- These may stand in a file `.env` in the project's folder (`NAME=value`, a line each; not in
  the repository), so they need not be typed. What the command line gives comes first:
  `SIGN_IDENTITY=- packaging/release-macos.sh` makes an ad-hoc build all the same.

To install or update the app on the Mac it is built on, without the disk image:

```sh
packaging/install-macos.sh
```

See [Install and run](docs/getting-started/install-and-run.md#install-from-the-project-folder-macos).

## Release (Windows)

```powershell
.\packaging\release-windows.ps1
```

Run in the project folder, this makes the release build and packs it with [7-Zip](https://www.7-zip.org) into
`dist/NotesVault-<version>-windows-<arch>.7z`. The archive holds one folder with
`notes-vault.exe`, `notes-vault-tui.exe` (the terminal program), `notes-vault-script.exe` (runs
the scripts of a vault for both; keep it in the same folder), `WebView2Loader.dll` (GNU
toolchain only), `LICENSE` and `README.md`: unpack it anywhere on the other machine and start
`notes-vault.exe`. Options:

- `-Target <triple>`: build for another toolchain, e.g. `x86_64-pc-windows-msvc`.
- `-KeepSymbols`: leave the debug symbols in the executable (they are stripped by default).
- `-SevenZip <path>`: `7z.exe` when it is neither on the PATH nor in the usual folder.

To install or update the app on the machine it is built on, without the archive:

```powershell
.\packaging\install-windows.ps1
```

See [Install and run](docs/getting-started/install-and-run.md#install-from-the-project-folder-windows).

## Release (Linux)

```sh
packaging/release-linux.sh
```

This makes the release build and packs it into `dist/NotesVault-<version>-linux-<arch>.tar.gz`
(`<arch>` as `uname -m` names it: `x86_64`, `aarch64`). The archive holds one folder with
`notes-vault`, `notes-vault-tui` (the terminal program), `notes-vault-script` (runs the scripts
of a vault for both; keep it in the same folder), `notes-vault-web` (drives Ladybird or Obscura
for the agent's web tools; the same), `NotesVault.desktop` (the entry of the app
launcher), `notes-vault.png` (the icon), `install.sh`, `LICENSE` and `README.md`. On the other
machine, unpack it and run `./install.sh` in the folder: it puts the programs into
`~/.local/bin`, the entry into `~/.local/share/applications` and the icon into
`~/.local/share/icons`, without root. The programs need the glibc of the machine they were
built on or a newer one, so build on the oldest system you want to support. Options
(environment variables):

- `TARGET=<triple>`: build for another target, e.g. `x86_64-unknown-linux-gnu`.
- `KEEP_SYMBOLS=1`: leave the debug symbols in the executables (they are stripped by default).

To install or update the app on the machine it is built on, without the archive:

```sh
packaging/install-linux.sh
```

See [Install and run](docs/getting-started/install-and-run.md#install-from-the-project-folder-linux).

The icon artwork is `packaging/icon-source.png`. `python3 packaging/make_icon.py` (needs Pillow)
makes from it:

- `packaging/AppIcon.icon`, an Icon Composer document: the diamond as a glass layer on a dark
  fill. The release script compiles it with `xcrun actool` (Xcode 26), so macOS 26 draws it as a
  Liquid Glass icon with the same shape, rim, lighting and tinting as other apps. The app bundle
  leaves its Dock icon to the system.
- `packaging/AppIcon.png`, the flat rounded icon used when Xcode is missing, and
  `AppIcon-512.png`, the window icon when running outside the bundle (`cargo run`, Windows, Linux).

## Project layout

| File | Purpose |
| --- | --- |
| `src/main.rs` | app state, actions, settings, start-up |
| `src/view.rs` | window layout: title bar, tabs, sidebars, note area, pickers |
| `src/md.rs` | Markdown parsing, highlighting and rendering |
| `src/complete.rs` | Markdown editor, `[[` and slash completion, Format/Insert actions |
| `src/mermaid.rs` | flowchart diagrams, laid out once per text |
| `src/svg.rs` | SVG pictures, rasterised in the background in steps of size |
| `src/seen.rs` | what a window (main or popped out) drew in its last passes, for what is kept |
| `src/extras.rs` | find & replace, slides, file recovery, hotkeys, note composer, workspaces, links |
| `src/panes.rs` | split panes, stacked tabs, pop-out windows, web viewer |
| `src/media.rs` | PDF viewer and audio player |
| `src/files.rs` | picture viewer, text and data files as code or as a table, workbooks, documents and presentations |
| `crates/notes-content/` | the files that are no notes: their kinds, text formats (formatters, colours, CSV), workbooks as tables and as Markdown, documents (docx) and presentations (pptx) as Markdown, the pages of a PDF as pixels |
| `src/bases/` | Bases: file format, formulas, views, filter editor, map, what a view computed kept per change |
| `src/props.rs` | properties (front matter) parsing, writing and editor |
| `src/canvas.rs` | JSON Canvas board |
| `src/vaults.rs` | vault switcher and vault manager |
| `src/menu.rs` | menu bar |
| `src/icons.rs` | line icons drawn in code |
| `crates/notes-core/` | the core of both frontends; `i18n.rs` the interface language, `mathtext.rs` math as Unicode text, `demo.rs` the sample vault |
| `crates/notes-tui/` | the terminal frontend and `notes-vault-tui` |
| `crates/notes-script/` | the runs of scripts and their `vault` module (`api.rs`), on the core's public interface; `proto.rs` what app and runner tell each other; `highlight.rs` the colours of Python in the editors |
| `crates/notes-script-runner/` | `notes-vault-script`: runs a script in the Monty sandbox and talks to the app (`notes_script::proto`) |
| `src/scripts.rs` | the script editor and the output tab of the window |
| `crates/notes-agent/` | the agent: `turn.rs` a turn on its thread, `tools.rs` what the model can ask of the vault, `allow.rs` what it may change, `skills.rs` and `skills/` its skills, `http.rs` how its requests travel, `stub.rs` an endpoint for tests |
| `src/agent.rs` | the agent's panel and its settings page in the window |
| `crates/notes-ios/` | the interface of the iPhone and iPad app to the Rust crates (UniFFI) |
| `apple/` | the iPhone and iPad app: `project.yml` (XcodeGen), `Sources/` (Swift), `Generated/` (written by UniFFI), `Tests/`, `sim.bash` |
| `vendor/edtui/` | the terminal's editor: a fork of edtui 0.11.9 kept here (MIT) |
| `vendor/libgit2-sys/` | libgit2 and its Rust binding: libgit2-sys 0.18.8 with libgit2 1.9.7, one build change for Windows (third-party) |
| `packaging/` | icon and the macOS, Windows and Linux release scripts |
| `TUIGAP.md` | what the terminal frontend supports |
| `docs/` | the user documentation (start at `docs/README.md`); its pictures in `docs/images/` are `--screenshot` runs |

## License

[MIT](LICENSE)

`vendor/edtui` is third-party code: edtui by Philipp Reiter, MIT licensed
([vendor/edtui/LICENSE.md](vendor/edtui/LICENSE.md)), with patches of its forks and of this
project. `vendor/libgit2-sys` is third-party code as well: libgit2-sys (MIT or Apache-2.0) with
libgit2 (GPL-2.0 with linking exception, [vendor/libgit2-sys/libgit2/COPYING](vendor/libgit2-sys/libgit2/COPYING)).
