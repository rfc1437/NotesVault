# Notes Vault for iPhone and iPad: the plan

A native SwiftUI app for iPhone and iPad on top of the existing Rust crates. The Swift code
draws and takes input; what a vault is and what happens to it stays in Rust.

This document is written for whoever implements it, phase by phase. It holds the decisions
made, what was verified in the code, what has to change where, and what each phase is done
with. What the iOS app does not do, or does differently, is kept in
[IPHONEGAP.md](IPHONEGAP.md), as [TUIGAP.md](TUIGAP.md) does for the terminal.

The rules of [AGENTS.md](AGENTS.md) hold for all of it: Obsidian compatibility, separation
of core and UI through the command interface, the command palette for every command, the
clippy commit gate, README and `docs/` kept current.

## 1. Scope

### In

- Notes with all three modes of the desktop app: **Live Preview**, **Source mode**,
  **Reading view** (`notes_core::workspace::Mode`), with the editing aids of
  `notes_core::edit` (lists on Enter, indent, smart quotes, slash commands, `[[` completion),
  properties, folding, find and replace, templates, note composer (merge, extract).
- File tree, tabs, back/forward, bookmarks, quick switcher, command palette, search,
  backlinks, outgoing links, tags, outline, daily/unique/random notes.
- **Bases**, fully: all five layouts (table, cards, list, kanban, map), editing cells,
  filters, views, sorting, grouping, properties; embedded bases.
- **Canvas**, fully: showing and editing cards, groups and arrows.
- **Graph view.**
- Attachments: every picture format of the desktop (`notes_content::IMAGES`), **SVG**,
  **PDF**, audio; embeds of them in notes.
- **Git**, fully, over `https://` only: status colours, the Git panel, commit, identity,
  init, set remote, **clone** (new), fetch, pull, push with progress and cancel, sign-in
  (user name and password or token, kept in the Keychain), merge, resolve conflicts, abort,
  history of a file, diffs.
- File recovery (snapshots), settings, vault management, the languages of the core
  (`notes_core::i18n`).

### Out

| Out | Why | What the app does instead |
| --- | --- | --- |
| The agent (`notes-agent`) | decided | `Core::agent` stays `None`; every agent command, panel and button is absent, also the agent's help in git (`GitSuggest`, `GitChat`, `GitConflictChat`) |
| Python scripts (`notes-script`, `notes-script-runner`) | decided; iOS also starts no second program | `Core::scripts` stays `None`; a `.py` file is shown as text, never run |
| SSH remotes | decided for now | a remote that is no `https://` address is refused with a message that says so |
| Watching the vault for changes of other programs | decided: nothing else writes the vault; sync is git alone | the vault is read again after every git action that wrote files, and on **Reload** |
| Vaults outside the app's own folder (iCloud Drive, other file providers) | decided | vaults live in the app's Documents folder |
| Several windows on iPad | decided | one scene |
| Split panes, stacked tabs, pop-out windows, the web viewer, the menu bar | GUI-only on the desktop (`src/panes.rs`, `src/menu.rs`), not the core's | one content area; web links open in the system's browser |
| Export to PDF, slides, speech | not asked for; left for later | listed in IPHONEGAP.md |

## 2. Decisions

| # | Decision |
| --- | --- |
| D1 | The app is SwiftUI, with UIKit where SwiftUI has no fit (the text editors: `UITextView`). No web views for content. |
| D2 | One codebase and one target for iPhone and iPad. The iPad is the same single scene with more room: the sidebars that are sheets or pushed views on the iPhone are folded out beside the content. |
| D3 | Vaults are folders in the app's **Documents** folder, shown in the Files app (`UIFileSharingEnabled`, `LSSupportsOpeningDocumentsInPlace`). A vault gets there by **Clone**, **Create vault**, or by copying a folder in with the Files app. |
| D4 | No file watcher on iOS. What is on disk changes only through the app itself and through its git. |
| D5 | Git speaks `https://` only on iOS. `notes-git/src/ssh.rs` is not compiled for iOS. |
| D6 | Rust reaches Swift through one new crate, `crates/notes-ios`, with **UniFFI**. No other crate knows of Swift. Swift calls no crate but this one. |
| D7 | What is toolkit-free in the desktop's `src/` and needed by the iOS app moves to `notes-core` **first**, in phases of its own (R1–R7), with the desktop (and the terminal, where it gains) switched over. These phases ship on their own and never mention iOS. |
| D8 | Where iOS has a native implementation it replaces the Rust one: PDFKit for PDFs (not `hayro`), ImageIO for the pictures it reads, AVFoundation for audio, MapKit for the map layout of a base, Quick Look for office documents. Each difference that follows is written to IPHONEGAP.md. |
| D9 | SVG is rasterised in Rust with `resvg` (in the build already, through `egui_extras`): iOS has no public SVG renderer, and this keeps the desktop's rule that scripts and animations in an SVG are not run. |
| D10 | Strings come from `notes_core::i18n::tr`, also the ones only the iOS app shows (added to the core's tables). No `Localizable.strings`. One source of words for all frontends. |
| D11 | Minimum system: **iOS / iPadOS 17.0**, as the sibling project IronStorage ships with on the App Store. It has all the plan needs (`NavigationSplitView`, `.inspector`, Observation, TextKit 2). Newer systems would add conveniences, none of them needed: iOS 18 a scroll position API and text selection bindings in SwiftUI; iOS 26 a SwiftUI `TextEditor` for attributed text and the iPad menu bar. The look of the current system comes with the SDK the app is built with, whatever the floor. Use a newer API behind `if #available` where it pays. |
| D13 | The Apple build is set up as IronStorage's (`../IronStorage/apple`), which is known to work with the App Store tools: **XcodeGen** (`project.yml` committed, the `.xcodeproj` ignored), a pre-build script that builds the Rust static library for each of `$ARCHS` into `$DERIVED_FILE_DIR` and joins them with `lipo`, a bridging header for the generated FFI header, the generated Swift file committed under `Generated/`, **UniFFI 0.32** with `uniffi_bindgen` pinned exactly. No XCFramework, no Swift package. |
| D12 | The app's gaps and differences are kept in `IPHONEGAP.md`, updated in the phase that creates or closes each. |
| D14 | **No device until everything is built.** Every N and A phase is proven in the **simulator**, and automatically: nobody is asked to tap through anything by hand. `apple/sim.bash` generates the project (XcodeGen), builds, boots a simulator if none runs (`xcrun simctl`), and runs the tests with `xcodebuild test` against it (an iPhone and an iPad destination); it exits non-zero when one fails, and whoever implements a phase runs it as part of the phase's check. What a phase adds to the app it also adds as a test: XCTest for what needs no screen, XCUITest for what a user does, screenshots for `docs/` taken by the tests (`XCTAttachment` / `simctl io screenshot`). Tests in the simulator use vaults and a data folder of their own, never the user's, and no network beyond a server the test starts itself. What only a device can show (A12) is collected in A12's list as phases come upon it, not asked for along the way. |

## 3. What was verified

Checked on 2026-12-11, at version 0.4.2 (`ffc1007`), with `cargo check --target
aarch64-apple-ios`. Type-checked only: nothing was linked or run on a device or simulator.

| Crate | Result |
| --- | --- |
| `notes-content` (with `render`), `notes-core` | compile for iOS unchanged |
| `notes-core` with `system-secrets` | **fails**: `keyring` 4.2 enables `apple-native-keyring-store` with `keychain` only, and that crate demands its `protected` feature on iOS (`compile_error!`). With `apple-native-keyring-store = { version = "1", features = ["protected"] }` added for `cfg(target_os = "ios")` it compiles. |
| `notes-git` | **fails**: `git2` (`cfg(all(unix, not(target_os = "macos")))`) and the vendored `libgit2-sys` (`cfg(unix)`) depend on `openssl-sys` for iOS, whose build script finds no OpenSSL. libgit2 itself needs none there: `vendor/libgit2-sys/build.rs` picks `GIT_SECURE_TRANSPORT` and CommonCrypto for every `apple` target. With OpenSSL headers handed in (`OPENSSL_DIR`), the crate and libgit2's C code compile against the iOS SDK. |

Read in the code:

- `Core::agent`, `Core::scripts`, `Core::git` are `Option<Box<dyn Host>>` installed by the
  frontend (`crates/notes-core/src/app.rs`). Not installing the first two is all it takes to
  leave them out; `notes-agent`, `notes-script` and the runner are not linked.
- `Core::run(Command, &mut dyn Docs) -> Vec<Effect>` is plain data in and out
  (`command.rs`, `vault/write.rs`).
- `Core::tick` expects to be called "once a frame": it takes in changes, saves what is due
  (autosave) and pumps the hosts; `Effect::WakeAfter` says when to call again. `Core::wake`
  is a plain `fn()` called from worker threads.
- A vault that is not watched is a state the core knows (`Vault::is_watched`,
  `Command::Reload`). After git wrote files, `notes-git` asks for `Core::rescan` itself
  ("a folder that nothing watches tells of no change", `crates/notes-git/src/lib.rs`).
- **But** `notes-git` reads the repository again only when `Vault::stirred()` changed, and
  that number is raised by the watcher alone (`vault/write.rs`, `take_changes`). Without a
  watcher the Git panel and the colours would not follow the app's own saves. See R6.
- `notes-git` has no clone: every job works on the repository the open vault is in.
- `settings::storage_dir` has no branch for iOS and returns `None`.
- `settings.json` keeps vaults, recent files and sessions by absolute path
  (`Settings::vaults`, `recent`, `sessions`). The path of an app's container on iOS is
  another after a restore, and may be after an update.
- `notes_core::sys` (`open`, `reveal`, `speak`) starts programs: none of that runs on iOS.
- `notify` 9 would use kqueue on iOS (one open file per watched file). Not used: D4.
- Toolkit-free logic that lives in the desktop's `src/` today, tied into egui code:
  canvas editing (`src/canvas.rs`), bases editing and its history (`src/bases/ui.rs`,
  `src/bases/filter_ui.rs`, `src/base_glue.rs`), map coordinates (`src/bases/map.rs`), the
  layered layout of Mermaid flowcharts (`src/mermaid.rs`), the graph and its forces
  (`src/main.rs`, `struct Graph`, `repulsion`, `fn graph`), the block that Live Preview
  edits (`live_edit` in `src/main.rs`), find hits (`src/md.rs`).

## 4. Architecture

```
┌──────────────────────────────────────────────┐
│ apple/ (Swift, SwiftUI + UIKit)              │  draws, takes input, native viewers
├──────────────────────────────────────────────┤
│ libnotes_ios.a + generated Swift (UniFFI)    │  built from crates/notes-ios
├──────────────────────────────────────────────┤
│ crates/notes-ios                             │  owns Core, implements Docs, flat data
├───────────────┬───────────────┬──────────────┤
│ notes-core    │ notes-content │ notes-git    │  unchanged in what they are for
└───────────────┴───────────────┴──────────────┘
```

### `crates/notes-ios`

A workspace member, `crate-type = ["staticlib", "lib"]`, depending on `notes-core`
(`system-secrets`), `notes-content` (without `render`; reached through the core, which
hands it on as `notes_core::content`), `notes-git`, `resvg` (shapes and text, with the
system's fonts; no pictures inside an SVG, as in the window), `image` (only the formats
ImageIO does not read: `qoi`, `pnm`), `uniffi`. It is **not** a default
member (a desktop `cargo build` does not make it), but it builds and is tested on the host:
`cargo clippy --workspace` and `cargo test -p notes-ios` cover it on macOS and Linux. Only
what cannot exist elsewhere is behind `cfg(target_os = "ios")`.

What it holds:

1. **The core's thread.** `Core` is not `Send` (its hosts are plain boxes) and wants a tick.
   The crate starts one thread that owns `Core`, the git host and the documents, and loops
   on a channel: a request from Swift, a wake from a worker (`Core::wake` sends into the
   same channel), or the timeout of the last `WakeAfter`. After each it calls `Core::tick`
   and hands the effects on. This replaces the frame loop of the desktop; Swift never ticks.
2. **The exported object** (`App`, a UniFFI object, `Send + Sync`): it holds the sender of
   that channel. Each exported method sends a closure and waits for its answer. Calls are
   short (the desktop makes the same calls on its UI thread); what takes long (git) is a
   worker's already. The exception is what asks nothing of the core and is a plain
   function of what it is handed (`source_marks`, `key`, `format`): these run on the
   caller's thread, with no tick. `typed`, `offer` and `take` read the preferences or the
   vault's link names and go through the thread.
3. **`Docs`**, implemented here in Rust: the open canvases (`canvas::Doc` with the state of
   R1) and bases (`bases::Base` with the state of R2). Swift holds none of it.
4. **Flat data** for Swift (`uniffi::Record` / `Enum`): owned copies of what the core lends
   (`md::doc::Block<'a>`, `md::Span<'a>`, `git::State`, `bases::Results`, tree rows, tabs).
   Paths cross as vault-relative strings with `/` (`paths::rel_str`).
5. **Offsets.** The core counts bytes (and lines); UIKit counts UTF-16 units. Every cursor,
   selection and range is converted here, in one module with its own tests (astral
   characters, CRLF, combining marks). Swift never sees a byte offset.
6. **One listener** (UniFFI callback interface) that Swift installs: `effects(Vec<Effect>)`
   as they come from `run` and `tick`, called on the core's thread; Swift hops to the main
   actor. What Swift shows it pulls afterwards with getters (tree, tabs, the blocks of a
   note, git state, results of a base): no state is mirrored by hand.
7. **iOS specifics of the crates:** the data folder, the Keychain store, pictures as pixels
   (SVG, `qoi`, `pnm`), and what `notes_core::sys` does elsewhere, handed to Swift as an
   effect (`OpenUrl`, `Share`).

The shape of the API (settled in N2 and N3 as far as they go; the lines of later phases are
the cut still):

```
NotesApp(data_dir, documents_dir, listener) -> NotesApp   // `App` is SwiftUI's own name
app.run(Command)                            // Command and Effect as UniFFI enums, minus agent and scripts;
                                            // what came of it goes to the listener, before `run` returns
tr(text)                                    // A1: every word the app shows, by its English text (D10)
app.vaults() / app.tree() / app.toggle_folder(rel) / app.tabs() / app.bookmarks()
                                            // A1: `vaults` also lists the folders of Documents that are no vault yet
                                            // (`VaultRow.known`); a bookmark is a name and a file
app.palette(query) / app.candidates(pool, query) / app.search(query) / app.tags() / app.tagged(tag)
                                            // A1: a row of the palette runs a command (`PaletteAct::Run`) or is the
                                            // app's own to show (`PaletteAct::Ask`: switcher, settings, vaults, rename,
                                            // move, trash, under the window's names)
app.move_targets(from, query)               // A1: the folders a file can go into (`command::move_targets`)
app.note(rel) -> Note { text, mode, blocks, properties, foldable, folds, outline, tags, backlinks, outgoing }
app.note_typed(rel) -> Note                          // A4: the same without backlinks, asked after each keystroke
app.mentions(rel) -> [Candidate]                     // A5: the notes that name it unlinked; reads every note, so asked
                                                     // by the inspector alone, off the main actor
app.note_embed(rel, fragment?) -> NoteEmbed { title, blocks }?    // A2: a note shown inside another, or its section
app.source_marks(text) / app.toggle_fold(rel, line) / app.fold_all(rel, folded)
app.conflicts() / app.answer_conflict(rel, reload) / app.snapshots(rel) / app.snapshot_text(rel, id)
app.prefs() -> Prefs                        // with `diff_split` (`Pref::DiffSplit`)
app.typed(text, cursor) / app.key(text, cursor, Key) -> Edited { text, start, end }?        // notes_core::edit;
app.offer(text, cursor) -> Offer? / app.take(text, cursor, index) / app.format(text, start, end, EditOp)
                                            // on the text the text view holds (a note or a block's lines), UTF-16;
                                            // offered: links after `[[`, slash commands, tags after `#` (A3)
edit_commands() -> [EditCommand { name, menu, act, key, alt, shift }]   // A3: the Edit, Insert and Format commands
                                            // of the window's menus (`notes_core::edit::commands`), for the bar,
                                            // the keys and the palette (`PaletteAct::Edit`)
start() -> problem?                         // `notes_git::init`, once; `NotesApp` calls it before its thread starts
app.git() -> GitView { status, summary, branch, upstream, remote, remote_host, merging,     // N4: asked again after
                       can_push, can_pull, hints, push_rejected, groups of changes }        // `Effect::GitChanged`
app.tree() rows carry `change` (a file) and `changed` (a folder); a diff tab is `TabKind::Diff` with `rel`, `rev`
app.git_progress() -> GitProgress?          // after `Effect::GitProgress`: what is being done, how far, cancelling
app.git_conflicts() -> GitConflicts?        // after `Effect::GitConflicts`: the files, what to say, the standing
app.git_log(rel) -> GitLog?                 // read where it is due, a page at a time (`Command::GitLogMore`)
app.git_diff(rel, rev?) -> GitDiff?         // of a diff tab, read where it is due: lines, and their rows in one
                                            // column (`unified`) and side by side (`split`)
app.git_signins()                           // hosts, and vaults with a sign-in of their own; never what signs in
Command::GitInit / GitCommit / GitIdentity / GitSetRemote / GitClone { url, name } / GitFetch / GitPull / GitPush /
         GitCancel / GitMerge / GitResolve / GitAbortMerge { expect? } / GitSignIn / GitSignOut / VaultSignIn /
         VaultSignOut / GitLogMore / GitChanges / ShowDiff { rel, rev?, new_tab }
Effect::GitChanged / GitProgress / GitOutcome { outcome, text } / GitProblem { title, detail } / GitConflicts
                                            // `GitAbortMerge` takes back `GitConflicts.standing` as it was when
                                            // the user was asked: the core refuses a yes that went stale
keychain_check(name, secret) -> problem?    // D14, R7d: on iOS alone, an entry of a test's own name
app.canvas(rel, zoom) -> CanvasView? ; app.canvas_do(rel, CanvasOp) -> id?                  // R1; `Canvas` is SwiftUI's
app.canvas_card_at(rel, at) / app.canvas_arrow_at(rel, at, zoom, within)                    // own name; the zoom bends the arrows
app.base(rel) -> BaseView? ; app.base_do(rel, BaseOp) -> copied?                            // R2; the view and the search are
app.base_export(rel, markdown) / app.embedded_base(note, source, view, search) -> BaseView  // state of the base (`BaseOp`)
base_filter_ops()                           // the filter of a base crosses as rows with a depth, not as a tree
app.doc_text(rel)                           // a canvas or a base as it would be written
app.graph_step(steps) -> Graph              // R3; kept from call to call while a vault is open
mermaid_chart(source) -> MermaidChart? ; mermaid_layout(source, sizes) -> MermaidLayout?    // R4: Swift measures the
                                            // labels of the chart, in the order of its nodes, and hands the sizes back
live_block(text, line) / live_typed(text, edit, buf, gone) / live_follow(edit, buf, old, text)   // R5, on the note's text,
live_step(text, edit, to, folds) / live_grow(text, edit, up, down, all, folds)              // lines by number, UTF-16
live_at(text, edit) -> where the editor's lines begin in the note (A5: a selection in them, for `Extract`)
live_below(text) / live_append(text) / live_edge(buf, cursor) ; find(text, query) / find_step / find_replace
live_tap(places, lens, span, into, start, end) -> cursor    // A4: a tap becomes a cursor through `Block.places`
                                            // (where in the note's text each span of a drawn block is written): the
                                            // app says which span was hit and how far into what it shows
property_kinds() -> [PropertyType { kind, name }]           // A4: the types the property editor offers
file_kind(rel) -> FileKind                  // N5: by the name alone; which view shows the file: Note, Canvas, Base,
                                            // Picture (ImageIO), Pixels (qoi, pnm…), Svg, Pdf, Audio, Text (data
                                            // files, the source of a web page, a script), Office, Other (Quick Look)
BlockKind::Embed { …, rel, kind, width }    // an embed tells the file it means and its `FileKind`
app.file_path(rel) -> path?                 // for PDFKit, ImageIO, AVFoundation, Quick Look, the share sheet: only a
                                            // file in the folder of the open vault, every link on the way followed
app.text_file(rel, formatted, whole) -> TextFile?   // Text { summary, views, text, marks (UTF-16), lines, table
                                            // { cols, head, rows: ragged }, notices, more } or Unreadable { why };
                                            // cut at `Pref::ViewTextMb`
app.picture(rel, max_px) -> Picture?        // only what ImageIO cannot read (Pixels, Svg): Pixels { width, height,
                                            // natural_width, natural_height, rgba (premultiplied) } or Unreadable
                                            // { why }; 4096 px at most; read and drawn on the caller's thread
app.background() / app.foreground()         // save at once; nothing to take in
app.shortcuts() -> [Shortcut { name, key, shift, act }]     // A11: the keys of `command::catalogue` and the app's own
app.uri_for(rel) ; app.follow_link(uri) -> search?          // A11: `notesvault://` links, as the window follows them
```

### The Swift app (`apple/`)

- Laid out as `../IronStorage/apple` is (D13): `apple/project.yml` for XcodeGen with one
  app target for iPhone and iPad (`TARGETED_DEVICE_FAMILY: "1,2"`, deployment target 17.0),
  `apple/Sources`, `apple/Generated` (the Swift file and FFI header UniFFI writes,
  committed), a bridging header, `apple/Info.plist`.
- `apple/build_rust_core.bash`, run as a pre-build script: `cargo build --locked -p
  notes-ios --lib` for the target of each of `$ARCHS` (`aarch64-apple-ios`,
  `aarch64-apple-ios-sim`, `x86_64-apple-ios`), debug or release by `$CONFIGURATION`, into
  `$DERIVED_FILE_DIR/cargo`, then `lipo` into `$DERIVED_FILE_DIR/rust/libnotes_ios.a`,
  linked with `OTHER_LDFLAGS`. Copy IronStorage's script and take out its watch branches.
- One `@Observable` store per area (workspace, note, git, base, canvas) that holds what the
  getters returned and asks again when an effect says so. Views read stores and call
  `app.run`. No logic about notes, links, paths or git in Swift: if Swift needs to decide
  something about a vault, that is a missing function of `notes-ios` or the core.

### How the desktop's parts map

| Desktop | iOS |
| --- | --- |
| Window with ribbon and two sidebars | `NavigationSplitView`: file tree (sidebar), content (detail), and an `.inspector` for backlinks, outline, tags, properties, Git. iPhone: the tree is the root of the stack, the inspector a sheet. iPad: both fold out beside the content. |
| Tabs (`Workspace::tabs`) | iPad: a tab strip above the content. iPhone: a tab switcher sheet (a count button, as Safari has), and the core's Back/Forward. Same core state on both. |
| Command palette, quick switcher | a searchable sheet over `command::catalogue`, `rank`, `candidates`; on a hardware keyboard `⌘P` / `⌘O`, and every command with a key gets `.keyboardShortcut`. |
| Source mode | one `UITextView` (TextKit 2) over the whole text, coloured from `md::source_marks`. |
| Reading view | a lazy list of blocks from `md::doc::parse`, each drawn with native text (`AttributedString` from `md::spans`), `Grid` for tables, native images. |
| Live Preview | the same list; the block that was tapped is a `UITextView` on its lines (R5). |
| Canvas | a custom pan-and-zoom view: cards as views, arrows as `Path`s, gestures become `CanvasOp`s. |
| Bases | table: a grid in a two-way scroll view (`Table` collapses to one column on iPhone); cards: `LazyVGrid`; list: `List`; kanban: columns with drag and drop; map: MapKit. Toolbar menus become `BaseOp`s. |
| Graph | SwiftUI `Canvas`, positions from `graph_step`, pinch and drag. |
| PDF | `PDFView` (PDFKit). |
| Pictures | `UIImage` / ImageIO; SVG, `qoi`, `pnm` as pixels from `notes-ios`. |
| Audio | `AVPlayer`. |
| docx, xlsx, pptx, unknown files | Quick Look (`QLPreviewController`), and the share sheet in place of **Open in default app**. |
| txt, json, xml, yaml, csv | the core's own views (`notes_content::text::Doc`), drawn natively. |
| File dialogs (`rfd`) | none needed: vaults are in Documents. Import of attachments: the photo picker, the document picker, paste, drag and drop on iPad. |
| Quit with unsaved work (`Core::shutdown`, `at_stake`) | the app is never asked: on `scenePhase` leaving `.active`, `app.background()` saves at once inside a background task. |

## 5. Phases

Three groups, in this order: **R** (refactorings in the existing crates, no iOS anywhere),
**N** (`notes-ios` and the build), **A** (the app). Each phase ends in a state that can be
committed and released on its own. Every R phase leaves the desktop and the terminal
behaving as before, proven by the existing tests plus new ones for what moved.

### R: refactorings (benefit every frontend)

For each: the logic moves to `notes-core` with tests there; the desktop's file keeps the
drawing and calls the core; no behaviour changes; clippy passes; where the terminal gains
something cheaply, TUIGAP.md is updated.

**R1. Canvas editing in the core.** From `src/canvas.rs` (`View`, `show`) into
`notes_core::canvas`: the state of an open canvas that is not drawing (selection, the card
being edited, the arrow being drawn, dirty) and its operations as data: add card (text,
file, link, group), move, resize, edit text, set colour, delete, connect (with the sides,
`auto_sides`), delete arrow, plus `bounds`, hit testing of cards and arrows in board
coordinates, and the colour a card names (`named_color`, as RGB). `show` becomes: turn
pointer input into those operations, draw. Done when the canvas tests of the desktop pass
unchanged and each operation has a core test that round-trips through JSON Canvas untouched
where nothing was changed.

**R2. Bases editing in the core.** From `src/bases/ui.rs`, `filter_ui.rs`, `base_glue.rs`,
`map.rs`: the state of a shown base (`BaseUi` without its egui parts: view index, search,
selection, the undo history of property changes, `Change`), the operations of the toolbar
as data (add, rename, delete, reorder a view; layout; sort; group; filter with `compose` and
`split`; property order, labels and widths; row height; limit; summaries), the cell edit
(`edit_text`, `list_item`, `bases::typed`), the history step (`history_note_prop`), CSV and
Markdown export, the coordinates of a row (`coords`, `zooms`). `bases::table` already gives
the cells as text; extend it to what cards, list and kanban need (cover image, the column a
card is in, the move between columns as a property change). Done when `src/bases` only
draws, `list_regressions.rs` passes, and the terminal can edit a cell through the same
operations (optional there; if not done, say so in TUIGAP.md).

**R3. Graph in the core.** From `src/main.rs` (`struct Graph`, `repulsion`, the body of
`fn graph`): nodes and edges from the vault (`Vault::notes`, `targets`, `made_of(LINKS)`),
positions kept across rebuilds, one step of the forces, settled or not. Plain `[f32; 2]`,
no egui types. The desktop draws and pans. Done when the layout of a fixed vault after N
steps is the same before and after the move (a test with the old numbers).

**R4. Mermaid layout in the core.** From `src/mermaid.rs`: the layered layout of a parsed
flowchart (`notes_core::mermaid`) as boxes with positions and edges with points, in units
of text size the frontend supplies through a measure callback or as cell counts. The
desktop draws. The terminal may draw it too later.

**R5. Live Preview's model in the core.** What a frontend needs to know to edit one block
of a rendered note, without drawing: which lines a block is (`md::blocks` has it), which
block a line belongs to, how the edited range follows edits and a reload
(`live_edit: (rel, start, count)` and its handling in `src/main.rs`), moving into the
neighbouring block at its edge, extending over the next block, where the cursor lands for
a tap at an offset of the rendered text (source offset of a rendered position: `lbl_at`,
`hit_at` in `src/md.rs`). Also the find hits over a note (`record_hits`, `rebase_hits`) as
ranges of the source. Done when the desktop's Live Preview and find run on it with their
tests unchanged.

**R6. A vault without a watcher.** (a) Whether a vault is watched becomes a choice of the
frontend when it opens one (`Core` field or argument through to `Vault::watch_folder`);
the desktop and terminal keep watching. (b) `Vault::stirred` is raised by the vault's own
writes as well (every save, rename, move, trash, create) when nothing watches, so that
`notes-git` reads the repository again after them; today only the watcher raises it
(`stir` exists for tests only). (c) A test in `notes-git` (`test-hooks`): an unwatched
vault, a save, the changed file is in `git::State` without anything else poking it; a pull
that wrote files is followed by `Rescanned`. Done when those pass and the watched path is
untouched.

**R7. The core on a system that is none of the three.** (a) `settings::storage_dir` and
`data_dir`: a data folder the frontend names at start takes precedence (iOS:
`Application Support` of the container), in place of `None`. (b) **Paths that survive a
moved home.** Settings write a path below a base folder the frontend names (iOS:
Documents) relative to it, and read it back against the base as it is now; with no base
named (desktop, terminal) nothing changes and the file is byte for byte what it was.
Covers `vaults`, `recent`, `sessions`, the per-vault settings, bookmarks if absolute. (c)
`notes_core::sys::open`, `reveal`, `speak`: on a system that starts no programs they report
that they did nothing, so a frontend can do it its own way; no `Command::new` is compiled
for iOS. (d) `secrets`: the iOS branch of the dependency (`protected`). Done, R7. Whether
`keyring::Entry` reads back what it wrote is checked automatically in the simulator in N4
(D14), and on a device in A12; if it does not, a `Store` on `security-framework` directly,
in `notes-core`, for iOS only. Checked in N4: `keyring::Entry::new` cannot be made on iOS at
all (`keyring` 4.2 sets up a store for macOS, Windows and the Secret Service alone; the
simulator answered "No default store has been set, so cannot search or create entries").
`secrets::System` builds its entry there through the store R7d added
(`apple_native_keyring_store::protected`, by `keyring-core`), which is keyring's entry from
then on: no `Store` of our own was needed. With that a secret is written, read back and
removed in the iPhone and the iPad simulator (`keychain_check`, `apple/Tests`).

**R8. Git: clone, and https alone where there is no ssh.** (a) `Command::GitClone { url,
parent, name }` in the core, `Doing::Clone` with the progress and cancel of a fetch, the
sign-in question of a fetch (`Problem::NeedsAuth`, then `GitSignIn` and again), and on
success the folder is a known vault and is opened. In the palette of the desktop and the
terminal too (AGENTS.md), with the dialogs they need, and in `docs/features/git.md`. (b)
`ssh.rs` behind `cfg(not(target_os = "ios"))`; where it is absent, `net.rs` refuses an SSH
address with a message of its own (`i18n`), and `init` registers nothing. (c) The build:
no `openssl-sys` for Apple targets that are not macOS. Preferred: the condition in
`vendor/libgit2-sys/Cargo.toml` becomes `cfg(all(unix, not(target_vendor = "apple")))`
with its uses in `lib.rs`, recorded in `VENDORED.md`; `git2` asks for `openssl-sys` and
`openssl-probe` itself on iOS, so either vendor `git2` the same way or, simpler, enable
`git2/vendored-openssl` for iOS alone in `notes-git` and accept the longer build. Decide
by trying the second first. Done when `cargo build --target aarch64-apple-ios -p
notes-git` links into a test binary's static library without OpenSSL on the machine.

### N: the layer

**N1. The crate and the build.** `crates/notes-ios` with UniFFI 0.32 (proc-macro mode, no
UDL), the build of D13 (`apple/project.yml`, `apple/build_rust_core.bash`, bridging
header), an app that shows one string that came from Rust (`i18n::tr`) in the simulator,
and `apple/sim.bash` (D14) with a first UI test that reads that string off the screen. This
is where linking is proven (libgit2, SecureTransport, iconv, Security, CoreFoundation; for
the simulator's targets here, for the device's by building `aarch64-apple-ios` without
running it) and the size of the binary first seen. `.gitignore` for the build products.

**N2. The core's thread and the notes.** The thread, the channel, wake and `WakeAfter`,
the listener; `Command` and `Effect` as UniFFI enums (without agent and script variants:
they cannot be said from Swift at all); tree, tabs, palette, candidates, search; a note as
blocks and spans; the offset module; `edit` (Enter, Tab, typing fixes, slash commands,
completion, `EditOp`, `LineOp`); properties; folds; snapshots; settings (`Pref`). Tests on
the host against vaults of a test's own (`notes-core/test-hooks`, never a real data
folder or keychain): a command in, effects and getters out; typing saved by autosave
through the thread's own timing; `background()` leaves nothing unsaved.

**N3. Documents.** `Docs` in Rust; canvas (R1), base (R2), graph (R3), Mermaid (R4), the
Live Preview model (R5) exported as operations and flat data. Tests: an operation, the
file on disk after the save is what the desktop would have written.

**N4. Git.** The git host installed on the core's thread (`notes_git::init` first thing,
before any thread that uses libgit2: `NotesApp::new` sees to it before it starts the core's
thread, since the app has threads of the system's from its start), state, changes, log, diff, progress, problems and conflicts as
flat data; clone; sign-in through `secrets` to the Keychain. Tests with repositories of a
test's own (`notes-git/test-hooks`). In the simulator (D14), a test of the app writes a
secret of a test's own name to the Keychain, reads it back and removes it (R7d).

**N5. Content.** Kinds (`notes_content::Kind`), text and data files as the core formats
them, pictures as pixels for what ImageIO does not read, SVG through `resvg` at a size
asked for. Done. What it settled:

- *Which view.* `file_kind` answers from the name as the core chooses a tab
  (`Tab::of_file`) and reads content (`content::kind`); Swift picks the view from it and
  decides nothing else. A script is `Text`; so is the source of a web page (D1).
- *A file for the native views.* `file_path` gives an absolute path, asked for each time a
  file is shown. Only for a path that stays in the vault as written (`paths::inside`) and
  whose file, with every link followed, stands in the vault's folder: a cloned vault may
  hold links to anywhere, and nothing outside it is read, shown or shared. The path given
  is the one that was checked, links followed. `text_file` and `picture` find their file
  the same way and read that path.
- *Bounds.* A text file is read to `Pref::ViewTextMb` megabytes (4 unless set), and to 64
  at most, also where all of it is asked for. A picture's file to 128 MB (an SVG's to
  32 MB) and 2²⁵ pixels, checked from its header before anything is decoded; what comes
  out has 4096 pixels on its longer side at most. An SVG that is gzip-compressed is not
  unpacked, nor is one inside an SVG. A table is handed over as far as 200,000 cells
  go, its rows as the file has them (not filled up to the widest). What is beyond a
  bound is answered with a reason or a notice, in the core's words.
- *SVG.* `resvg` 0.45 with `text`, `system-fonts`, `memmap-fonts`, as the window has it
  through `egui_extras` (no `raster-images`: a picture inside an SVG is not drawn there
  either). No picture of an SVG is taken in: both resolvers answer nothing. usvg's own
  read a file an SVG names, also by an absolute path, and unpack an SVG held in a
  `data:` address, compressed or not, without a bound.
  **Fonts:** `fontdb` knows no iOS, so the layer reads the system's font folder itself
  (`/System/Library/Fonts`, in the simulator below `SIMULATOR_ROOT`), once, the files
  mapped and not loaded. Text was seen drawn in the iPhone and the iPad simulator
  (`apple/Tests`); that a device lets the app read that folder is A12's to see.
- *Size* (section 6): no feature was needed. Nothing of `notes-core` calls the readers of
  workbooks and documents (`read_book`, `read_document`, `read_markdown`: the frontends,
  the agent and the scripts do), `notes-ios` does not either, and the linker of a release
  build drops what nothing calls: none of the code of `calamine`, `zip` or `quick-xml` is
  in the app (`nm` finds no function of theirs, before N5 and after). A feature would
  shorten the build and the static library, not the app. If A7 shows the sheet embedded
  in a note with the core's table, that code comes back with the call; Quick Look needs
  none of it. Measured, a release build for a device (arm64, not stripped further, not
  thinned by the App Store): the app's binary 13.0 MB before N5 and 15.6 MB after
  (its code 9.0 and 11.0 MB), the static library 53.7 and 64.5 MB. The 2.6 MB are
  `resvg` with its text shaping (`rustybuzz`), `tiny-skia` and the two picture decoders.

### A: the app

Each phase updates IPHONEGAP.md, and `docs/` and README where a user would look (a page
`docs/advanced/iphone.md`, as `terminal.md` is for the terminal; screenshots from the
simulator). Each phase is done when `apple/sim.bash` passes with UI tests for what the phase
added, on the iPhone and the iPad simulator (D14); none waits for a device or for a person
to try it.

**A1. Shell.** The split view and its three columns, vault list (create, clone comes in
A6, forget, switch), file tree with new, rename, move, trash, bookmarks; tabs and
back/forward; command palette and quick switcher; settings; errors and conflicts
(`Effect::Error`, `Conflict`) as alerts; saving on background. Dynamic Type, dark and
light, VoiceOver labels from the start. Done. What it settled:

- *The columns.* A `NavigationSplitView` of two: the file tree with the bookmarks, and
  what the tab shows. The third, the inspector, is added by the phase that has something
  to put in it (A5, A6): an empty one was not built. The vault list is a sheet over both,
  as are the settings, the palette, the quick switcher, the folders to move into and, on
  an iPhone, the tabs. On an iPhone the split view is a stack with the tree at its root
  (`preferredCompactColumn`).
- *One store.* `Workspace` (`apple/Sources/App/Workspace.swift`) asks the core again for
  all it shows after each command and after each batch of effects that is more than a
  save of what was typed; `Rescanned`, `NoteReloaded` and `DocReloaded` are among those.
  The stores per area of section 4 come when an area has state of its own.
- *A note* was its plain text in a `TextEditor`, told to the core as it is typed
  (`SetText`); in the reading view a `Text`. A2 to A4 replace `NoteText`
  (`NotesVaultApp.swift`); every other kind of tab is a page with its name there
  (`Detail.content`).
- *Words* (D10): Swift calls `tr("English text")` as the window does; one word was missing
  in the core's table ("Tabs").
- *The palette* is the core's list with the app's own rows added in Rust
  (`notes-ios/src/data.rs`, `palette`), not in Swift. Commands whose views come later are
  listed and run (IPHONEGAP.md says what they show until then).
- *One presentation at a time.* A sheet and an alert cannot be shown over each other from
  one view: what follows a sheet (a question, another sheet, the command of a palette
  row) is done once the sheet is gone (`Workspace.leave`).
- *Saving on background* is `scenePhase == .background` → `NotesApp.background()` inside
  `beginBackgroundTask`. The test types, leaves the app, ends it and starts it again: the
  tab that was shown and its text are there (the tabs are saved at no other time).
- *Found on the way:* the core could not rename or move anything on iOS. The move that
  must not replace a file (`notes_core::fs::rename_new`, `renamex_np`) was compiled for
  macOS alone and answered "unsupported" elsewhere; iOS has the same call. Its open of a
  regular file (`open_regular`) got the flags of macOS there too.
- *Tests* (`apple/Tests/UI`): `ShellTests` for what a user does, `CoreTests` as before
  with their hooks moved to a panel of their own (`TestHooks.swift`, a debug build under
  `NOTESVAULT_TEST_FOLDERS` and `NOTESVAULT_TEST_HOOKS` alone), `Support.swift` for both.
  The pictures of `docs/advanced/iphone.md` are taken by a test when
  `TEST_RUNNER_NOTESVAULT_SHOTS` names a folder.

**A2. Reading view.** Every block kind of `md::doc::Kind`: headings, emphasis, lists,
tasks (tappable), quotes, callouts, code, tables, rules, links, tags, footnotes, math
(`mathtext`), Mermaid (R4), embeds of notes, pictures, PDFs, audio and bases (a base embed
waits for A8 and shows its name until then), folding, backlinks in document, outline and
`ShowLine` scrolling. Done. What it settled:

- *The blocks* are `Note.blocks`, one view each (`BlockView`, `apple/Sources/App/Reading.swift`)
  in a lazy stack (`Blocks`; a plain one where an assistive technology is on: see A3),
  found by the line they start on. What a fold hides is left out by
  `Note.folds`. A4 puts a text view in the place of one of them.
- *Inline text* is one `Text` of an `AttributedString` made from the spans. A link in it
  carries what a tap does as an address of the app's own (`Tap`), read back by the
  `openURL` of the view: the core follows a link (`Command.openLink`), the app shows a
  footnote; any other address is the system's to open. XCUITest finds such a link as a
  link, by its label.
- *Added to the layer:* a Markdown link that means a file of the vault says so
  (`Span::Url.link`, `Vault::url_link`), a footnote reference carries its text, a footnote
  written in place is numbered with the others as the window numbers it (it was counted
  among its own kind alone), and a note inside another is asked for by itself
  (`NotesApp::note_embed`: its body or the section, with the title the window gives it).
  A link to a section of the note itself (`[[#Heading]]`, `[label](#Heading)`) is told as
  one to follow, and names its note where that is shown inside another; an embed of such a
  section (`![[#Heading]]`) shows it, which the window does not. The palette has
  **Outline** while a note is read (`Ask::Outline`).
  Words the core had not: "Fold", "Unfold", "Play", "Pause".
- *Math* is the core's text for it (`mathtext::to_text`, in `Span::Math.text` and
  `BlockKind::Math.text`), as the window draws it: no layout of its own.
- *Mermaid:* `mermaid_chart`, the labels measured with the system's font for the text
  style (`UIFont.preferredFont`), `mermaid_layout`, drawn in a `Canvas`.
- *Pictures* are decoded off the main actor (ImageIO, or `NotesApp.picture` for what the
  core draws) and kept while memory allows (`NSCache`), so that one that comes in sight
  again takes its room at once; dropped when the vault is read again.
- *A PDF inside a note is its first page as a picture, not a `PDFView`.* A `PDFView` in
  the lazy stack hung the app at the first scroll in the simulator (the main thread never
  left the stack's layout; without the PDF embed it did not happen). Why was found
  later (A3, "the cause of these hangs"). A7 shows a PDF in its tab, where nothing scrolls around it.
- *`ShowLine`* is kept by the store until the reading view of that note has scrolled to
  the block of the line (`ScrollViewReader`); the outline menu says `Command.openAt`, so
  the outline, a link to a heading and later the search go one way.
- *Tests* put a vault into the app's Documents before it starts
  (`NOTESVAULT_TEST_FILES`, a debug build under `NOTESVAULT_TEST_FOLDERS` alone), as the
  Files app would, and open the folder as a vault: `ReadingTests`. The pictures of the
  documentation are taken of such a vault too.

**A3. Source mode.** The text view with marks, the edit functions wired to the delegate
(`shouldChangeTextIn` → `app.key` / `app.typed`), completion popup for `[[`, `#` and `/`,
a keyboard accessory bar for the Format and Insert commands, undo and redo of the text
view, find and replace, hardware keyboard shortcuts. Done. What it settled:

- *The text view* is `EditorText` (`apple/Sources/App/Editor.swift`): a `UITextView`
  (TextKit 2) that is handed a text and tells what was typed, and an `Editor` that owns all
  between: the delegate, the marks, what is offered, the commands, the find. A4 puts the
  same two on the lines of one block. The note's tab shows it for Source mode.
- *No echo.* The editor remembers the text it was last handed or told (`known`). A text
  that comes in is shown only where it is another one: what the view typed itself comes
  back as that text and changes nothing, `NoteReloaded`, `Rescanned` and `StopEditing` end
  in another text (the store asks the core again) and are shown, by the part that differs,
  with the cursor where it was in what stayed.
- *Keys.* `shouldChangeTextIn` asks `NotesApp.key` for Return (and takes what is offered),
  `textViewDidChange` asks `typed` after one typed character; a text that is being composed
  (`markedTextRange`) is left to the system. A plain line break is the text view's own. The
  system's smart quotes and dashes are off in the editor: the core's preferences decide.
- *One undo step.* What the core made of the text is put in with `UITextInput.replace` on
  the range that differs, which the text view's undo manager takes back as one change.
- *Marks* are attributes on the text storage, never a new text. The marks set are kept and
  moved with every change (`NSTextStorageDelegate`); marked anew, only those that are
  others now, and the range that changed, are touched (all of it where more than 64
  differ, as below a code block that was opened). A note of more than 50,000 UTF-16 units
  is marked a third of a second after the last keystroke. Not measured on a device: A12.
- *The bar* is no `inputAccessoryView` but a SwiftUI view below the text view, inside the
  keyboard's safe area: it stands on the keyboard, and at the foot of the note with a
  keyboard attached, so the tests reach it either way. With it the list of what is offered
  and the find. A SwiftUI keyboard toolbar is not shown for a `UITextView` of one's own.
- *Commands.* The Format and Insert commands were the window's menus (`src/menu.rs`),
  not the core's. `notes_core::edit::commands` lists them now (with Undo, Redo, Find,
  Replace, indent and outdent, and their keys), `edit::footnote` is the window's footnote,
  `edit::offer_tag` and `Vault::tag_names` complete a tag. A slash command is offered by
  its name in the language of the interface, also behind a link that is closed, in the
  window and the terminal too. The window and the terminal are
  not switched over to them: left for a phase of their own.
- *Keys of a keyboard* are `UIKeyCommand`s of the text view, made from that list; they act
  while the cursor is in the text.
- *Find* is a bar of the app's over `find`, `find_step` and `find_replace`, not the
  system's `UIFindInteraction`, whose matching is its own. Not in the reading view.
- *Found on the way:* after **Fold all** and **Unfold all** the reading view never came
  out of laying out its blocks at the next scroll on an iPhone (the main thread stayed in
  the lazy stack of SwiftUI, as with the PDF of A2); the scroll view is made anew when all
  is folded or unfolded. The panel of the test hooks lay over what stands on the keyboard:
  it is below the app now, not an inset of it, and the app padded by its height.
- *The cause of these hangs,* found after A4 with a debugger in an app that hung: where an
  assistive technology is on (`accessibilityEnabled`; a UI test is one), SwiftUI (iOS 26.5)
  keeps the blocks of a lazy stack that are out of sight drawn, and below the screen as
  far as the content goes on beyond where it is scrolled to. How long the content is, is
  the stack's guess from the blocks that are drawn. Where the last blocks of a note are
  small beside the others, the guess is longer without them than with them: they were
  drawn, dropped and drawn again inside one update, without end (the test note: 1884 and
  2084 points in turn). Without an assistive technology the stack keeps what is in sight
  alone, and its guess does not move what it keeps. So the blocks are in a plain stack
  where one is on, and in the lazy one else (`Blocks`); a long note is then drawn whole
  for VoiceOver and for the UI tests, which no longer run the lazy stack. The scroll view
  made anew and the picture of the PDF stay: not shown to be unneeded without them.
- *Tests:* `EditingTests`. Keys with a modifier (`typeKey`) now and then arrive in the
  simulator without it; the tests ask again where nothing came of one.

**A4. Live Preview.** The block list of A2 with one block as a text view (R5): tap to
edit at the tapped place, leave on tap elsewhere, arrow keys across block edges on a
hardware keyboard, selection across blocks, the properties editor above the text, typing
at the end. This is the phase with the most risk: plan a spike at its start for keyboard
avoidance and scroll position while a block changes height. Done. What it settled:

- *The spike* (iPhone simulator, its screen keyboard up): the block list of A2 with one row
  a `UITextView` that does not scroll and is as tall as its text
  (`UIViewRepresentable.sizeThatFits`, `invalidateIntrinsicContentSize` after a change).
  The blocks above it stay where they are when it opens, when the keyboard comes and while
  it grows row by row; what is below it moves down. SwiftUI takes the keyboard's room from
  the scroll view, and UIKit itself scrolls the scroll view around the text view so that
  the cursor stays in sight, by no more than that takes. Nothing of the app's own was
  needed for either. A text view that scrolls its own text was not tried further.
- *The view* is `Live` (`apple/Sources/App/Live.swift`): the rows of `Reading`, the editor
  (`EditorText`, `grows`) in the place of the blocks its lines are, the properties
  (`Properties`) in the place of the front matter. A block below the editor is known by
  how far below it stands, so that it stays the view it was while lines come and go above
  it. The bar of the editor is an inset at the foot of the scroll view, there while a block
  is open: no stack around the lazy stack.
- *One editor.* The `Editor` of A3 holds the lines of the block: marks, keys, completion,
  commands, find and undo are the same code. What was added to it: the cursor placed when
  a text is opened (`Place`), the keys it has no use for handed on (`key`), and a call
  before the delete key at its start and before Select All (`reach`).
- *The state* is the store's: the lines that are open (`Workspace.live`, a `LiveEdit`) and
  the text the editor holds. Typing: `liveTyped` makes the note, `Command.setText` tells
  it, and the note alone is asked for again (`reread`: no tree, no tabs). A text of the
  note that is another one by anything else (a reload, a task ticked, a property set) is
  followed (`liveFollow`); `Effect.stopEditing`, another tab, another mode leave the block.
- *A tap* on a text of a block: SwiftUI does not tell which character of a `Text` is at a
  point. The text is laid out once more for the tap by TextKit, in the fonts of the system
  that `drawn` uses and in the width it has (`TapText`), which gives the span and the
  units into it; `live_tap` makes the cursor of it. A link, a task and a fold arrow take
  their taps themselves. A tap on anything else of a block opens it with the cursor at its
  end; a tap below the text opens the last line or adds one (`live_append`, in the core as
  `md::live::Edit::append`, which the window uses now too); a tap on nothing of the note
  leaves the block, as does **Done** in the bar (on an iPad a tap in the margin beside a
  block was seen to go to that block; why was not found out). The block stays open when the keyboard is put away: the find, the
  palette and an alert take the keyboard too, and none of them is to close it.
- *Keys* (`Workspace.blockKey`, from `EditorView.pressesBegan`): an arrow where `live_edge`
  says the cursor is at an edge, and for ↑ ↓ where it is in the first or last row as the
  text view lays it out, opens what `live_step` says; with ⇧ the editor grows by
  `live_grow` first and the text view then selects into what came. ⌘↑ ⌘↓ the first and
  last line, Escape leaves (a `UIKeyCommand`; XCUITest's Escape reached neither it nor
  `pressesBegan`, so it is not proven: A12). The delete key at the start of the editor's text grows it
  upwards first, so the line break before it can be deleted (the window does not do that).
- *A selection over blocks* is made with ⇧ and the arrows, or with Select All (the whole
  note, `live_grow` with `all`). Not by dragging a finger: IPHONEGAP.md.
- *Undo* is the text view's, of the lines that are open: opening another block, growing
  and a reload forget it.
- *The properties:* a line of text for each (`Property.text`; a list as its items between
  commas), a switch for a checkbox, the type and the removal in a menu behind the name,
  **Add property** below them and in the palette (`Ask::AddProperty`, "Add file property").
- *The modes:* a button above the note says `Command.toggleLiveSource`, beside the one for
  the reading view.
- *Tests:* `LiveTests`. The tests that type into the whole note switch to Source mode
  first (`source`, `Support.swift`). With the panel of the test hooks and the bars of the
  shell above the screen keyboard an iPhone shows little of a note: the tests tap what is
  near its top.

**A5. Search and the inspector.** Full-text search (`OpenAt`), backlinks, unlinked
mentions, outgoing links, tags, outline, properties; file recovery; templates; daily,
unique and random notes; note composer. Done. What it settled:

- *The search* is a sheet (`Search`, `apple/Sources/App/Inspect.swift`) with the system's
  search field over a `List`. `NotesApp.search` waits for the core's thread, so it is
  called in a detached task, a moment after the last keystroke, and what it found is
  shown on the main actor; a search that was overtaken is dropped. What is searched for
  is the store's (`Workspace.query`).
- *A tag* in drawn text is a link of the app's own (`Tap.tag`), as a wiki link is: it
  works in the reading view and in Live Preview alike. It lists the notes that carry the
  tag (`NotesApp::tagged`, in the sheet of the search without its field), as a tag of the
  inspector does: the core's search knows no tags, and a search for the text `#tag`, which
  the window makes, misses a tag in the properties and finds `#tagging`.
- *The inspector* (`Inspector`) is one `List`: linked and unlinked mentions, outgoing
  links, outline, properties, the tags of the vault. On an iPad it is the system's
  `.inspector` column of the detail; on an iPhone a sheet of the shell's
  (`Sheet.inspector`), not the sheet `.inspector` makes of itself there: a sheet over a
  sheet of another view was not to be had (A1, "one presentation at a time"). A row that
  leads somewhere goes through `Workspace.leave`, which closes the sheet first where
  there is one. In portrait, with the file tree in sight, the system lays the column over
  the file and dims it.
  What it lists of the note is asked again when it is opened and, while it is in sight,
  after each save of what was typed (`Effect.noteSaved`): typing into the source asks the
  core for nothing. The unlinked mentions are asked for by the inspector itself, in a
  detached task (`NotesApp::mentions`): the core reads every note for them.
- *Added to the layer:* `NotesApp::mentions` (`Vault::unlinked_mentions`), `Note.outgoing`
  (`Vault::outgoing`, with what each link leads to), `NotesApp::tags` (`Vault::tags`),
  `NotesApp::tagged`, `live_at`,
  and the rows of the palette under the window's names: **Search in all files**,
  **Toggle right sidebar**, **Insert template**, the two of the note composer, **File
  recovery: Open saved snapshots** (`Ask`). The core needed nothing new; it has no
  "link it" for an unlinked mention, so there is none.
- *`ShowLine` in the editors:* Live Preview leaves the open block and scrolls to the
  block of the line (the properties, for a line of the front matter). Source mode has
  nothing to do: the core shows a line in Live Preview where the tab was in Source mode
  (`Core::line_into`), in the window as here.
- *File recovery* lists the snapshots of the note shown, shows one and puts it back
  (`Recovery`). The list of all notes with snapshots, deleted ones among them, is not
  exported by the layer: IPHONEGAP.md.
- *Templates, merge:* the picker of A1 (`Pick`) over `Pool::Templates` and `Pool::Notes`.
  A template goes in at the line of the cursor (`Workspace.cursorLine`), else at the end.
- *Extract* takes the selection of the editor; in Live Preview that is counted from
  where the first of the open lines begins in the note (`live_at`), not from the block
  that line is read as by now.
- *Tests:* `InspectTests`. A key with ⌘ that arrives without it is typed over a
  selection: the test takes that back and selects again. The file tree is a lazy list:
  a row far down is not there for a test while the keyboard is up.

**A6. Git.** Colours in the tree, the Git panel, commit and identity, init, remote, clone
(with the sign-in sheet), fetch, pull, push with progress and cancel (inside a background
task, so that a transfer survives the app being left for a moment), merge, conflicts and
resolve, abort, history, diff tabs (unified on iPhone, side by side on iPad from a width
on), the git settings. Done. What it settled:

- *The panel* is a sheet (`GitPanel`, `apple/Sources/App/Git.swift`), on an iPhone and on
  an iPad: one `List` of what `NotesApp::git` tells, with what git is doing and how it
  ended above it (`GitDoingRow`). It was built into the inspector's column of an iPad
  first; there its rows lay under the keyboard and below the foot of the column, and the
  tests could not reach them. A sheet is laid out by the system around the keyboard.
- *The store* asks `git`, `git_progress` and `git_conflicts` again with everything else
  (`Workspace.refresh`): `GitChanged` and `GitProgress` are effects like any other. What
  an outcome says is kept (`gitSaid`); `NeedsIdentity` and `NeedsSignIn` become
  questions, `GitConflicts` opens the panel.
- *Questions over a sheet.* The alert of the shell became a modifier (`Asks`) that the
  shell has and each sheet that asks while it is shown (the panel, the vault list, the
  settings) has for itself: who commits, what signs in, the remote, the clone and the
  abort are alerts with their fields, shown over the sheet that asked. What signs in is
  typed into a `SecureField`, handed to the core with the answer and forgotten.
- *A transfer* is held in a background task from the `GitProgress` that tells it to the
  one that tells its end (`Workspace.hold`); where the system's time ends, `GitCancel`.
- *Colours* are never alone: a row of the tree and of the panel has the letter of its
  change, and says its kind (`git_mark`, added to the layer); a line of a diff has its
  sign and says "Added" or "Deleted".
- *A diff* is one `List` of the core's rows (`GitDiff.unified`, `.split`), asked for
  again with every `Workspace.stamp`; side by side on an iPad where the tab is 600 points
  wide and `Prefs.diff_split` says so.
- *Added to the layer:* the rows of the palette that ask first (`Ask::Git`, `GitRemote`,
  `GitAbort`, `GitSignIn`, `GitClone`, `GitHistory`, under the window's names),
  `git_mark`, and the words of `NeedsIdentity`. One word for the core's table: "Remote
  address (https://…)".
- *Not there:* a history of the vault (the core has the history of a file), and taking
  one side of a conflict as a whole (the core settles a file by its text).
- *Tests:* `GitTests`. The remote is a repository without files in the test's folder,
  cloned by its path; `Command::GitSetRemote` takes `https://` alone, so no test sets
  such a remote. Somebody else is a second `NotesApp` on folders of its own
  (`Hooks.otherSide`), driven through commands and effects as the app is. A transfer
  between two folders is over before a test could see **Cancel**: that it is offered
  while one runs is proven in the layer's tests (`a_transfer_is_told_and_cancelled`),
  not in the simulator. A sign-in is not asked for by a folder: the question is not
  reached in the simulator either (the layer's tests have a server for it).

**A7. Attachments.** Picture, SVG, PDF, audio tabs and embeds; Quick Look and share for
the rest; text and data files; adding attachments (photo picker, document picker, paste,
drop) by the vault's attachment rules (`docs/editing/attachments.md`). Done. What it
settled:

- *The tab of a file* is `FileTab` (`apple/Sources/App/Files.swift`), chosen by
  `file_kind` alone. Where the file is, is asked with everything else
  (`Workspace.path`, `file_path`).
- *A picture* (also `qoi`, `pnm`, SVG) is decoded off the main actor by the code of the
  embed (`PictureView.decode`), with 4096 pixels on its longer side at most, and shown in
  a `UIScrollView` that zooms and pans. An animated GIF stands still.
- *A PDF* is a `PDFView` that is the whole tab: no stack of SwiftUI around it. Its
  document is opened off the main actor. In a note it stays its first page.
- *A sound* has a player of the app's own over `AVPlayer` (play, pause, a slider):
  `VideoPlayer` of AVKit was not tried, its controls are not the app's to name for a test.
- *A text or data file* is `text_file`, asked in a detached task: its text with the marks
  as colours in a `UITextView` that is not edited (TextKit lays out what is in sight), its
  table in a `List` inside a sideways scroll view; **Formatted**/**Table** and **As in
  file** as the window names them; the notices and **Load the whole file** above it.
- *Every other file* (a workbook, a document, anything) is a page with its name, **Quick
  Look** (`quickLookPreview` of the system, over the app) and **Share**. No table of a
  workbook from the core: none of `calamine`, `zip`, `quick-xml` is called (section 6).
  An embed of such a file, and of a text or data file, stays its name, which opens the tab.
- *Share* is a `UIActivityViewController` in a sheet of the shell (`Sheet.share`), for the
  button above every file and for the palette: `ShareLink` cannot be taken from the palette.
- *Adding an attachment* is `NotesApp::attach(path, pasted)`: `Vault::attach` (the
  window's Insert ▸ Attachment) for a file, `Vault::save_pasted` for a PNG from the
  pasteboard, each with the embed to insert. Only a path crosses: the photo picker hands
  a file (`Transferable`, `FileRepresentation`), a drop too (`loadFileRepresentation`),
  copied to a temporary folder under its name while it is there; a pasted picture is
  written there as a PNG; a file of the document picker is read in place, inside its
  security scope. The copy runs in a detached task. The embed goes in at the cursor
  (`EditOp::Insert`), or at the end of the note where nothing is edited.
  The note it is meant for is the one shown when the user began (`Workspace.Target`): where
  another is shown once the file has arrived, the embed goes to the end of that note by
  the core (`Command::InsertText`); where another vault is open, nothing is copied and
  the user is told, as for a file that could not be loaded. A drop that offers an address
  is a link and no file. The temporary copy is removed on every path.
- *Load the whole file* holds for the file in its tab of its vault (`Workspace.shownIn`).
- *Added to the layer:* `NotesApp::attach`, and the rows of the palette **Insert
  Attachment…**, **Insert Photo…** (a note), **Share**, **Quick Look** (any file), **Load
  the whole file** (a text file): `Ask::Attach`, `Photo`, `Share`, `QuickLook`,
  `LoadWhole`. Words the core had not: "Insert Photo…", "Quick Look".
- *No permission is asked for:* `PhotosPicker` and the document picker run outside the
  app; the pasteboard is read where the user said Paste.
- *Tests:* `FileTests`, with hooks of their own (`NOTESVAULT_TEST_HOOKS=files`): the
  folder for attachments and a megabyte shown are set, a long CSV is written, a picture
  is handed to `Workspace.attach` as a picker or a drop hands one, and one is put on the
  pasteboard and pasted by the text view's own `paste`. Seen in the simulator: the share
  sheet (`ActivityListView`), Quick Look over the app (its **Done**), the document picker
  come up for **Insert Attachment…** (its **Cancel**). Not driven: the photo picker,
  choosing a file in the document picker, a drop, Paste from the menu of the text view, a
  pinch (two taps zoom).

**A8. Bases.** The five layouts, the toolbar as menus and sheets, cell editing, undo,
embedded bases, new base, insert base. Done. What it settled:

- *One view draws a base* (`BaseRows`, `apple/Sources/App/Bases.swift`): in its tab
  (`BasePage`, with the bar) and inside a note (`BaseInNote`, without). It draws
  `BaseView` and says `BaseOp`; nothing of a base is decided in Swift.
- *Every layout is a `List`*, not a lazy stack or grid in a scroll view (the hang of A2):
  a table is one list as wide as all its columns inside a sideways scroll view, under its
  headings; cards are list rows of as many cards as fit; a kanban is a list for each
  column in a sideways scroll view; the map is MapKit. The cost: a table row in sight
  makes all its cells, also those out of sight sideways, and all columns are equally wide.
- *The core is asked off the main actor* (`NotesApp.base` in a detached task, again with
  every `Workspace.stamp`; the task of a tab that is gone is cancelled and what it brings
  dropped). What is done goes one after the other through `Workspace.base`, then
  everything is asked again.
- *A cell* is edited by the core's editor: `Edit` opens it and says the text, a form shows
  it, **Save** says `EditText` and `Commit`, anything else `Cancel`, which changes
  nothing. In a table only: the core closes an editor of any other layout
  (`Shown::settle`), so cards, a list and a kanban offer none.
- *Inside a note* a base has a height of its own (a table of a few rows of one line: all of them, not
  scrolling, so a swipe moves the note; else 360 points with its own scrolling; a map as high as the
  view says, 400 at most). `![[x.base#View]]` names the view.
- *Added to the layer:* the rows of the palette while a readable base is shown
  (`PaletteAct::Base` with the `BaseOp` to do; `Ask::BaseFilter`, `BaseSort`,
  `BaseProperties`, `BaseSettings`, `BaseExport`, `BaseExportMarkdown`), and `BaseOp::Cancel`. Words the core
  had not: "Add view", "All views", "This view", "Dismiss", "Export Markdown", "Filter",
  "Sort", "Group", "Move to".
- *A picker in a form of the bar* is a menu: as a list of its own (`.navigationLink`) it
  closed the whole form, on an iPhone when a property of a filter was chosen, on an iPad
  when the list was opened.
- *Not there:* IPHONEGAP.md, Bases (A8).
- *Tests:* `BaseTests`. The map is drawn by the system and loads Apple's tiles where the
  simulator has a network; the test asks only that it is there.

**A9. Canvas.** Pan, zoom, select, drag, resize, edit, connect, colours, groups, file and
link cards, new canvas; Pencil and pointer on iPad. Done. What it settled:

- *The tab of a canvas* is `CanvasPage` (`apple/Sources/App/Canvas.swift`): a bar, and the
  board as a stack of the cards that are in sight over one `Canvas` that draws the dots
  and the arrows. A card is laid out in the units of the board and scaled as a whole, so
  its text grows with the zoom. Where the board is looked at (pan, zoom, zoom to fit) is
  the view's own state, as in the window.
- *A touch is the board's*, not a card's: one tap, two taps and a drag are gestures of the
  board, and what they hit is asked of the core (`canvas_card_at`, `canvas_arrow_at`), a
  drag once as it begins. While a finger moves nothing is asked: the card or the board is
  moved in the view, and the change is one `CanvasOp` when the finger lets go. The view
  shown after it is the core's.
- *One thing after the other, off the main actor* (`CanvasPage.next`): each change and
  each question waits for the one before, and is dropped where its tab is no longer the
  one shown. The canvas is asked for again with every `Workspace.stamp` (`DocReloaded`).
- *The text of a card* does not go that way: it is told to the core at once as it is
  typed (`CanvasPage.type`, as `Workspace.typed` tells a note's), so none of it waits for
  the board to be asked for, and none is left in Swift when the page or the app is left.
  The layer takes it for the card that is edited alone: a file read again ends the edit
  (`Docs::reload`), and what the editor still types is dropped.
- *What a card shows* comes with the card (`CanvasCard.blocks`, `shows`, `name`): the
  Markdown of a text card and the note of a file card as the blocks of the reading view
  (`BlockView`), the kind of the file that is there. Read for every card each time the
  canvas is asked for; a file card shows thirty blocks at most.
- *Undo is the layer's* (`CanvasOp::Undo`, `docs::Canvas`): the window has none, so the
  core has none. The document before each of the last hundred changes is kept with the
  open canvas; what is typed into one card in one go is one step. The steps are dropped
  when the document is another one by no change made here: read again, or a card that
  followed a renamed note.
- *Connecting* is **Connect** and a tap on the other card (`CanvasOp::Connect`, the sides
  the core chooses). The handles on the sides of a card (`StartLink`, `EndLink`) were not
  built: four more targets on a card of a finger's width.
- *Added to the layer:* `CanvasCard.name`, `blocks`, `shows`; `CanvasView.can_undo`,
  `can_redo`; `CanvasOp::Undo`; `CanvasArrow.from_end`, `to_end`; `canvas_colors`,
  `canvas_min_size` (`canvas::MIN_SIZE`); the rows of the palette while a readable
  canvas is shown (`PaletteAct::Canvas` with a `CanvasAct`). Words the core had not: "Add
  card", "Add note", "Add group", "Card", "Color", "Connect", "Tap twice to add a card",
  "Tap the card to connect to", "Web address".
- *Not there:* IPHONEGAP.md, Canvas (A9): no drop onto the board, no scrolling with a
  wheel or trackpad, no hover, no choice of the side of an arrow; a card's arrows follow
  it when it is let go, not while it moves.
- *Tests:* `CanvasTests`. A pinch is not driven (the buttons zoom). A drag of some thirty
  points made by the test did not move the card, a longer one does: why was not found (A12).

**A10. Graph.** Done. What it settled:

- *The graph of the window, and no more.* The core has one graph: every note a dot, every
  link a line, the note looked at marked (`notes_core::graph`, `graph_step`). It has no
  local graph, no filters (search, tags, attachments, orphans, existing files), no groups
  and no settings of display or forces, and the window has none either
  (docs/features/graph-view.md says so). None was made in Swift (D6); none was added to
  the core: that is a feature of all three frontends, not of this phase. So there is no
  sheet with a form, nothing to keep, and no tab or inspector page for a local graph.
- *One `Canvas`* (`GraphPage`, `apple/Sources/App/Graph.swift`): links, dots and, from a
  zoom of 0.6 on, names, of what is in sight. Where the graph is looked at (moved, zoomed)
  is kept by the store, as the window keeps it, so that Back from a note shows it as it was.
- *The steps:* a task of the view asks for one step (`graph_step(1)`) off the main actor,
  shows what came and sleeps a sixtieth of a second, until the core says `settled`. It
  ends when the view is gone (another tab, the tree over it on an iPhone) and when the
  app is not in front (`scenePhase`), and begins again with every `Workspace.stamp`
  (`Rescanned` among them) and when the app comes back. No `CADisplayLink`: a task that
  sleeps does the same with less.
- *A tap* opens the note of the nearest dot within its radius, 22 points at least. Worked
  out in Swift from the places the core gave: the core has no hit test for the graph (the
  window works it out as it draws, too).
- *No drag of a dot:* the core cannot hold one.
- *VoiceOver and the tests* find the notes in sight as elements over their dots
  (`graph-node-<path>`, named by the note, the note looked at selected), once the graph
  rests and no finger moves it; the page is `graph-moving` until then and `graph-settled`
  after.
- *Added to the layer:* `GraphNode.radius` (`Graph::radius` of the core, which the window
  draws by now, too). No button was added, so no row of the palette: **Open graph view**
  was there.
- *Not there:* IPHONEGAP.md, Graph (A10): nothing under a finger that rests (the window
  fades what is not linked to the dot under the pointer), no buttons to zoom.
- *Tests:* `GraphTests`. A pinch and a drag are not driven.

**A11. iPad and finish.** Sidebars folded out, keyboard shortcuts overlay, pointer hover,
drag and drop between tree, tabs and other apps, `notesvault://` links (`Core::uri_for`,
a URL scheme), app icon, launch, a pass over IPHONEGAP.md against the app as it runs in
the simulator. Done, but for drag and drop. What it settled:

- *The iPad's sidebars.* The file tree was beside the file already (`NavigationSplitView`,
  `.balanced`); whether it is put away, and whether the inspector is open, is kept by the
  app in the system's defaults (`Workspace.kept`: `treeHidden`, `inspecting`) and is so
  again at the next start. Not in the vault and not in the core's settings: it is how this
  device is laid out. A test has defaults of its own, named as its folders. In a narrow
  window the iPad is the iPhone's stack, and that it is narrow is not kept as a choice.
- *Keys.* The core's list has them (`command::catalogue`, `Entry::keys`; `key_hint` says ⌘
  on iOS as on macOS now). The layer hands them on twice: beside the name of a row of the
  palette (`PaletteRow.keys`, also for the app's own rows and the editor's commands), and
  as `NotesApp::shortcuts` (name, letter, Shift, what it does), from which the shell makes
  a button for each that is not seen and has the key (`.keyboardShortcut`). SwiftUI's
  `.commands` (a menu of the scene) was tried first: none of its keys arrived in the
  simulator, with or without the system's own items on the same keys replaced. The keys
  of the editor stay `UIKeyCommand`s of the text view (A3). No table of keys in Swift.
- *Pointer:* `.hoverEffect()` on the rows of the tree, the bookmarks, the tabs and the
  rows of the pickers; the bars' buttons have the system's. A secondary click opens what
  `.contextMenu` has. Not tried: the simulator's tests have no pointer.
- *Drag and drop: not built.* A row of the tree with `.onDrag` (on the button of the row,
  and on its label) was never lifted by a test (`press(forDuration:thenDragTo:)`: the
  menu of the row opened, or nothing happened), and with it the app did not come to rest
  after a row's menu was used: each such step of the existing tests waited a minute. It
  was taken out again, with what hung on it (the row's path as a type of its own, the
  drop on a folder, on the tabs and on the file shown, a file of another app added in a
  folder, the link text for an editor). A file dropped on a note is A7's and stays.
  IPHONEGAP.md says so; if it is wanted, it wants a device to try it on.
- *Links.* The scheme is in the Info.plist (`CFBundleURLTypes`, from `project.yml`);
  `.onOpenURL` hands the address to `NotesApp::follow_link`, which does what the window's
  `follow_uri` does (`src/extras.rs`) with the core's parts (`vaults::Link`,
  `Core::link_vault`, `switch_vault`, `Vault::find_exact`, `new_named`): `open`, `new`,
  `daily`, and for `search` hands the words back for the app's search sheet. Only a vault
  the app knows is opened (a `path=` anywhere names its folder: refused); no question
  which vault, since no two folders of Documents have one name. **Copy NotesVault URL**
  (`NotesApp::uri_for`, `Ask::CopyLink`) is in the menu of a file and in the palette.
- *Icon and launch.* `apple/Assets.xcassets`: the artwork of the window
  (`packaging/icon-source.png`) at 1024 pixels without alpha as the one icon Xcode takes
  (the command is in `project.yml`), and the colour of the launch screen (`Launch`, the
  system's background, light and dark). Seen in the built app: `Assets.car` and the
  icons Xcode makes of it (`AppIcon60x60@2x.png`, `AppIcon76x76@2x~ipad.png`).
- *Added to the layer:* `PaletteRow.keys`, `Shortcut`, `NotesApp::shortcuts`, `uri_for`,
  `follow_link`, `Ask::CopyLink`, `Ask::Palette`; test `keys_and_links`.
- *Size*, a release build for a device (arm64, unsigned, not thinned by the App Store):
  the app 24 MB, of it the binary 22.1 MB and the icon and colours (`Assets.car`) 2.5 MB.
- *Tests:* `FinishTests`. A link is opened as the system opens one
  (`XCUIDevice.shared.system.open`); what is on the pasteboard is read by a hook of the
  app (its own, so nobody is asked). The pictures of the documentation were taken again.

**A12. On a device.** The first and only phase that needs one, after all others: the app
installed on an iPhone and an iPad, and one pass by hand over what the simulator cannot
show. Each item: what to do, and what to expect. What it finds is fixed and, where the
simulator can show it, pinned with a test there.

*1. Install and signing*

1. The team is in `apple/team.local` (one line, `DEVELOPMENT_TEAM=<team id>`; each
   builder's own, not in the repository). `apple/release.bash` reads it, archives the app
   and uploads the build to App Store Connect; `apple/release.bash archive` stops after
   the archive. Signing is automatic (`CODE_SIGN_STYLE`); the bundle identifier is
   `de.rfc1437.notesvault`. Expect: Xcode makes a profile and the build shows up in
   TestFlight. What the record in App Store Connect holds is in `apple/AppStore.md`.
2. `rustup target add aarch64-apple-ios`, then run the app from Xcode on an iPhone and on
   an iPad. Expect: the icon on the home screen (the gem), the name "Notes Vault", a
   launch screen in the system's background colour, then the greeting **No vault is
   open**. The first build takes minutes (OpenSSL).
3. Start it once in dark appearance. Expect: a dark launch screen, no white flash.

*2. Storage and the Files app*

4. **Create new vault**. Expect: the welcome note; in the Files app under *On My iPhone ›
   Notes Vault* the folder of the vault with `Welcome.md`.
5. Copy a folder of notes in with the Files app. Expect: it is listed under **Open folder
   as vault**, opens, and is a vault from then on.
6. Change a note in the Files app (or delete one), go back. Expect: nothing changes by
   itself; **Read the vault again** shows it.
7. Type into a note, press Home, kill the app from the switcher, start it. Expect: the
   text, the tab and (iPad) the sidebars as they were.
8. Update the app from Xcode over an installed one with vaults. Expect: the vaults and
   their tabs are still there (paths are kept relative to Documents, R7b).

*3. Editing and keyboard*

9. Source mode with the screen keyboard, both orientations, on the iPad also the floating
   and the split keyboard. Expect: the bar, the offered completions and the find stand on
   the keyboard; the cursor stays in sight while typing at the foot of a long note.
10. Live Preview: tap into a paragraph of several rows, a heading, a list item, at the
    normal and the largest text size. Expect: the cursor where the tap was (a character
    beside is known); the block's neighbours do not jump.
11. Return in a list, autocorrection, dictation, a keyboard that composes (Japanese,
    Chinese). Expect: lists continue, marks and typing fixes do not break what is composed.
12. A note of a megabyte in Source mode and in Live Preview. Expect: typing stays usable;
    say how it feels (the note is read again after each keystroke in Live Preview; marks
    are set a third of a second late in Source mode).
13. A hardware keyboard: hold `⌘`. Expect: the app's keys listed by their names (New
    note ⌘N, Toggle reading view ⌘E, Open graph view ⌘G, New tab ⌘T, Close current tab ⌘W,
    Command palette ⌘P, Quick switcher ⌘O, Search ⇧⌘F), with the cursor in a note also the
    editor's. Press each. Expect: each does what its name says; note any the system keeps
    for itself (`⌘W`, `⌘N`, `⌘T` are candidates on iPadOS 26 with its menu bar).
14. In Live Preview with the keyboard: arrows across block edges, ⇧ with them, ⌘↑ ⌘↓,
    Escape. Expect: as IPHONEGAP.md says (Escape leaves the block: never proven in the
    simulator).
15. The command palette with a keyboard. Expect: the keys beside the names of the
    commands that have one; Return takes the first row.
16. Tap a `notesvault://` link in another app (make one with **Copy NotesVault URL**,
    paste it into Notes or Reminders). Expect: Notes Vault comes to the front with the
    file; with the app not running too; a link to a vault that is not in the list says so.

*4. Git over a real host*

17. **Clone a repository** from an `https://` host with a token, over Wi-Fi and over
    mobile data. Expect: progress with **Cancel**; the sign-in question; a wrong token is
    asked for again; the clone opens.
18. Quit and start the app, then pull. Expect: no sign-in question (the Keychain read
    back what it kept).
19. Commit, push, pull a change made elsewhere, make a conflict and resolve it, abort a
    merge. Expect: as the Git panel says; the note shown follows what was pulled.
20. Start a large fetch, leave the app for a few seconds, come back; again and stay away
    a minute. Expect: the first goes on; the second ends as cancelled and says so.
21. A transfer with the device locked meanwhile. Expect: note whether the sign-in could
    be read (the Keychain items are "when unlocked").
22. **Sign in for this vault**, **Forget** in the settings. Expect: the next transfer
    asks again.
23. A network that reaches the host only through an HTTP proxy. Expect: git fails (no
    proxy support, IPHONEGAP.md); note the message.
24. An `ssh://` remote. Expect: refused with the core's message.

*5. Attachments and pickers*

25. **Insert Photo…**: a HEIC, a Live Photo, one that is in iCloud alone, one that takes
    long while another note is opened. Expect: each embedded in the note it was meant
    for, in the attachment folder; no permission question.
26. **Insert Attachment…**: a file of another app, one in iCloud Drive not loaded yet.
    Expect: each copied into the attachment folder and embedded at the cursor; the one in
    iCloud after the system loaded it (the picker waits for it), or the message "… could
    not be added as an attachment." with nothing left in the vault. Note which.
27. Paste a picture from the menu of the editor. Expect: embedded; no paste banner.
28. On the iPad, drop a file from the Files app on a note; drop text, a link, a picture
    of a web page. Expect: the file is embedded; the others are not taken for files.
29. **Share** (AirDrop, Mail, Save to Files), **Quick Look** of a workbook and a document.
    Expect: the file arrives under its name; the system's preview shows the sheets and
    the pages, and **Done** leads back to the tab.
30. A large picture and a long PDF zoomed and scrolled. Expect: smooth, sharp once it
    rests (a picture up to 4096 pixels), the PDF's text can be selected. A sound: it is
    heard, the slider follows and seeks, it stops when its tab is left. With the silent
    switch on, expect silence: the app sets no audio session, so the system's default
    holds, which the switch mutes; say if that is not wanted. An SVG with text: the text
    is drawn (the app must be let read `/System/Library/Fonts`).

*6. Canvas, Pencil, pointer*

31. A canvas: pinch, move, a short drag of a card (some thirty points did not move it in
    a test), resize, edit a card above the screen keyboard, connect two cards. Expect:
    the board follows the fingers, the card follows also a short drag, the arrows follow
    when it is let go; the edited card may lie under the keyboard (the board is moved by
    hand); the file is written as the window writes it.
32. A Pencil. Expect: it does what a finger does.
33. A trackpad or mouse on the iPad. Expect: rows of the tree, tabs and picker rows
    light up under the pointer; a secondary click opens the menu of a row; the canvas and
    the graph are moved by a drag (no scrolling with the wheel: IPHONEGAP.md).
34. The iPad in portrait, in landscape, in Split View and Slide Over, with the tree and
    the inspector open and closed. Expect: both beside the file where there is room, the
    iPhone's form where there is not, and after a restart what was left. Note whether
    turning the device changes what is remembered.
35. The graph: move, pinch, tap among dots that lie close. Expect: it follows the
    fingers, the zoom stays about where they are, the tap opens the nearest dot's note
    and **Back** shows the graph as it was.

*7. Performance with a large vault*

36. A vault of some thousand notes: opening it, the tree scrolled, the quick switcher and
    the search while typing, the inspector's unlinked mentions. Expect: the vault opens
    in a few seconds, scrolling and typing do not stall (search and mentions are asked
    off the main thread); note what is slow.
37. Its graph while it comes to rest. Expect: note the time and whether the device gets
    warm.
38. A base of some thousand notes in each layout, with many columns; a canvas of some
    thousand cards. Expect: they scroll and move without stalls; note which layout does
    not (a table row makes all its cells, also those out of sight sideways).
39. Memory in Xcode's gauge after all of that; the size of the installed app (Settings ›
    General › iPhone Storage). Expect: no warning of the system and no end of the app
    for memory; an app of some 25 MB before its vaults. Note both numbers.

*8. Accessibility*

40. VoiceOver through: the shell (every control has a name; none was heard), a note in
    the reading view (links and footnotes inside a line by the rotor), Live Preview and
    the properties, the editor's bar and completions, the search results and the
    inspector, the Git panel, a table (`csv`) and the sound player, a base's cells, cards
    and forms, the canvas (cards named by their text), the graph (dots named, once it
    rests). Expect: every control is said by a name that tells what it does, in the
    language of the interface; everything can be reached and done by swipes and double
    taps, but a drag on the canvas and its corner (no other way: IPHONEGAP.md); a long
    note does not hang (its blocks are in a plain stack then). Note what is unnamed.
41. The largest text sizes of Dynamic Type through the same. Expect: nothing is cut off that
    cannot be scrolled to; a table and a flowchart in a note; the bars of a base and of
    the canvas; the Git panel; a long diff.
42. Dark appearance through the same. Expect: no light patch or unreadable text; the git letters and the diff's colours can be read.

*9. The App Store build*

43. *Product › Archive* in Xcode with the team set (or `xcodebuild archive`). Expect: an
    archive of the Release build for arm64; note its size.
44. *Validate App*. Expect: note every finding (the icon without alpha is there; the
    encryption question is answered in the Info.plist; SecureTransport is deprecated and
    may be remarked on: section 6).
45. Upload to TestFlight, install from there on both devices, and repeat items 4, 7, 17
    and 18 with that build. Expect: the same results as with the build from Xcode (the
    Keychain and the Files app are what a distribution build may change).

## 6. Things to watch

- **Never block the main actor on git.** Exported calls return at once; what git does
  arrives as effects.
- **Autosave and the keyboard.** Text goes to the core as it is typed (`SetText`, as the
  desktop does), not when editing ends: the app may be gone a second after it was left.
- **A file changed under an editor.** Without a watcher this happens only after a pull or
  a restore of a snapshot: `NoteReloaded`, `DocReloaded` and `StopEditing` must reach an
  open text view (cursor kept where it can be). After git wrote files the core reads the
  whole vault again and tells `Rescanned` alone for the notes (no `NoteReloaded` each):
  an open text view asks for its note again on `Rescanned` as well (N4).
- **SecureTransport** is deprecated by Apple and still shipped. libgit2 has no other Apple
  backend. If a build ever refuses it, the fallback is libgit2 with OpenSSL
  (`vendored-openssl`); note it in `VENDORED.md` then.
- **Certificates** are the system's through SecureTransport. **A proxy is not**: libgit2
  speaks HTTP itself over a SecureTransport stream, not through the system's URL loading,
  so a proxy set for the network in the system's settings is not used; `notes_core::proxy`
  hands libgit2 nothing on iOS, and nobody can set `http.proxy` or `https_proxy` there.
  Git goes to the remote directly (IPHONEGAP.md says so). If a proxy is asked for, the
  system's is to be read (`CFNetworkCopySystemProxySettings`) in `notes_core::proxy` for
  iOS and handed on as on Windows. Read in the code in N4, not tried: A12.
- **Tests never touch real storage** (project rule): `notes-ios` tests use the test hooks
  of the core and git. The Keychain is exercised only in the simulator, with entries of a
  test's own name that the test removes (N4), and by hand on a device in A12.
- **Size.** `calamine`, `zip`, `quick-xml` come with `notes-content`. If Quick Look shows
  workbooks and documents (D8), look at whether those parsers can be left out of the iOS
  build behind a feature; they are still what an embed of a sheet in a note would use.
  Looked at in N5: the linker leaves them out already, as long as nothing calls them.
- **Parity rule.** A command added for iOS (clone) goes into the palette of all three
  frontends in the phase that adds it.

## 7. Order and dependencies

```
R1 ─┐
R2 ─┤
R3 ─┼──────────────► N3 ──► A8, A9, A10, A2 (Mermaid), A4
R4 ─┤
R5 ─┘
R6, R7 ─► N1 ─► N2 ─► A1 ─► A2 ─► A3 ─► A4 ─► A5
R8 ───────────► N4 ─► A6
                N5 ─► A7
                              all ─► A11 ─► A12 (device)
```

R1–R5 are independent of each other and of R6–R8. The shortest path to something that
runs (in the simulator) is R6, R7, N1, N2, A1, A2.

**Where it stands:** R1–R8, N1–N5 and A1–A11 are done (A11 without drag and drop, see
there). What remains is A12: the pass by hand on a device, its list above.
