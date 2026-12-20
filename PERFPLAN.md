# Performance plan: desktop app

Scope: the desktop window program (root crate `src/`) and the shared crates it calls into.
The TUI, the iPhone/iPad app and `vendor/` are out of scope.

Sources: three read-only reviews by Gemini 4 Neon (a general performance review, a review
of the sidebar-resize lag, and a review of this plan against the goals below), each checked
against the code afterwards. Line numbers are as of commit `0324a5b` (0.4.4).

Every finding comes from reading the code. Step 0 added the measurements (see
[Measured](#measured)); the severities of A3, B2 and D3 were raised by them, the others
stand.

## Where it stands

As of 2026-12-20, after step 6 (see `git log`). Read this first when the work is taken up again, on
this machine or another.

| Step | State | Commit |
|---|---|---|
| 0. Measure first | done | `e4ad2c0` |
| 1. Disk out of drawing | done | `e6a8d93` |
| 2.1, 2.2 Bases once per change, rows in sight | done | `dc36de4` |
| 2.3, 2.4 Mermaid kept, SVG on a worker | done | `e060aed` |
| 2.5, 2.6 Search on a worker, unlinked mentions | done | `1300b5a` |
| 2.7 Tags, 2.8 Linking lines | done (on macOS) | see `git log` |
| 2.9 Tables in a note | nothing of its own (see 3.1, 3.3) | |
| 3.1 One layout per paragraph | done (on macOS) | see `git log` |
| 3.2 Heights without drawing | done (on macOS) | see `git log` |
| 3.3 Only what is visible | done (on macOS) | see `git log` |
| 4. Disk out of the tick | 4.1a, 4.4, 4.3 done (on macOS); 4.1b not built (rescan measured 15.5 ms) | see `git log` |
| 5. Agent sidebar, tick's other work | done (on macOS); web view creation not measured | see `git log` |
| 6. Small ones | done (on macOS) | see `git log` |

Each done step has its "Built" note under the step, with what is left of it.

**Numbers now** (Linux machine of "Measured again", median ms; baseline after step 1 → now):

| Scenario | Baseline | Now | Budget |
|---|---:|---:|---|
| complex note, Live, at rest / typing | 11.5 / 12.8 | 5.9 / 7.6 | 8: met |
| reading view, at rest | 13.1 | 6.7 | met |
| sidebar drag, width follows | 100 | 35 (text alone 29) | over: step 3.1, 3.3 |
| opening the note, first frame | 138 | 66 | over 16: step 3.3 |
| note with six SVGs: drag / first frame | 88 / 56 | 30 / 26 | as the text alone |
| base tab, at rest | 5.5 | 0.45 | met |
| Search: a letter of the query | 204 | 11 (8 in a run alone) | at the edge |
| Search open, at rest / typing in the note | 36 / 46 | 6.8 / 9.0 | met / at the edge |
| Tags open, at rest, more than without | +2.7 | +2.7 | step 2.7 |
| Hub, Backlinks open, typing | 8.1 | 7.2 | 1,000 link lines a frame: step 2.8 |
| first frame after a rescan | 81 | 46 | over 16 |
| opening the vault / rescan / reread | 112 / 99 / 99 | 121 / 100 / 100 | in the frame: step 4 |
| rename of Hub | 1,206–1,615 | 1,170 | in the frame: step 4 |

On macOS (M5 Max) the baseline for 2.7 and later is under
[Measured on a third machine](#measured-on-a-third-machine-macos-after-step-26); two tests
of the Search list failed there by a pixel and were set right in `c78ba68`.

**To take it up on another machine:**

1. `cargo test --workspace --locked` must pass before anything else.
2. Take a baseline of that machine before the next step, as the numbers of one machine do
   not compare with another's:
   `cargo test --release --locked --features timing-tests --bin notes-vault perf_bench -- --ignored --nocapture`
   (about a minute once built; never while the test suite runs). Put it into this file
   beside the others if the work goes on there.
3. Go on with 2.7 and 2.8, then step 3 in its order (3.1, 3.2, 3.3).

**How the steps so far were made**, and what it taught:

- One step, or two small ones that belong together, at a time: implemented, then reviewed by
  another model on the uncommitted change, the realistic findings handed back, in rounds
  until the review approved; then `cargo fmt`, clippy with `-D warnings`, the whole test
  run, and the commit. 2.1/2.2 took seven rounds, 2.3/2.4 six, 2.5/2.6 seven.
- Nearly all rounds went into what was invented on the way, not into the step itself: the
  queue of keys that wait while a base computes; the SVG raster made ahead and when it is let
  go; the results list of Search with rows of unknown height. Step 3.3 is that last problem
  again at the size of the note view: take over what `src/search.rs` (`List`) ended with —
  rooms in whole physical pixels, one decision a frame of what is in sight, all of it
  measured before the offset is handed to egui, hands off while egui itself aims the view
  at a place, and one event for everything that makes the rooms wrong.
- A test must be shown to fail without what it guards; counters of `test_hooks` are
  thread-local, so work on a worker is counted where it is started; a test that forces
  frames or settles the workers hides a missing repaint: where it matters only the frames
  egui asks for are run.

**Open beside the steps:**

- A rescan counts 8,069 file calls on Linux, 4,048 on Windows before step 1 (two calls a
  note for one): settled in step 4's design — the bench opens the vault within 2 s of
  making it, so its first rescan reads every note again (the Windows count by inference);
  fixed in 4.1a.
- `notes-git`, `tests::agent::the_agent_reads_the_repository_with_its_tools`, fails about
  once in 25 runs (its stub answers 500 after the tool calls); once twelve tests of that
  binary failed together under load. Not from this plan, not looked into.
- `src/search.rs` reads egui 0.37's private scroll state by serialising it (`motion()`,
  `stop()`): to be looked at with every update of egui; its tests fail if the names change.
- The user's own note that lags (open question 1) has still not been looked at with
  "Toggle frame times"; it needs a screen.
- The first character typed right after a double-click on a cell of a base is lost, on the
  code before this plan too.
- A file deleted and made again at the same path keeps what was cached of it (SVG rasters,
  embedded text) until a reread: a rescan does not report a path it finds anew as changed.

## Goals

The app should feel efficient to use. Three goals, in this order when they conflict:

1. **The UI never blocks.** No frame waits on the disk, on a scan of the vault, or on any
   work that grows with the size of the vault or of a file.
2. **The UI answers at once.** Typing, scrolling, dragging and resizing are smooth on a
   realistic large vault and a long, complex note.
3. **No surprises.** What is on screen is always true, and nothing moves or changes after
   the fact without the user having caused it.

### Rules that follow

These decide between ways of fixing a finding. A fix that breaks one is not taken, however
much time it saves.

- **R1. No I/O in a frame.** Nothing a frame does — drawing, taking input, or the core's
  tick — reads, stats or writes a file, or waits for a lock on one. Content comes from
  memory, or from a worker that hands it over. The exception is quitting, which waits for
  its saves.
- **R2. Vault-sized work is done once per change, not per frame or per keystroke.** Caches
  are dropped by the change that makes them wrong, and by nothing else.
- **R3. Exact invalidation, not timers.** No debounce, throttle or "recompute after a
  pause" for anything the user sees: the result would be stale for a moment and then jump.
  A slow computation is made incremental, or goes to a worker (R5). Layout of what is *off
  screen* may be brought up to date over several frames, as long as R6 holds.
- **R4. Live layout stays live.** While a sidebar or window is resized, the visible content
  reflows on every frame at the real width. No frozen or stepped width that catches up on
  release.
- **R5. Deferred work is visible as deferred.** Where a worker is needed (a large file,
  a first index, a search of the vault), the place shows that it is working, and reserves
  its room: the real size where it is known, a fixed height where it is not. Old content
  is never shown as if current and then replaced.
- **R6. What the user looks at does not move by itself.** Content that arrives or is
  re-measured later must not shift the text under the eye or the pointer, and must not
  change what a click hits.
- **R7. Same result as before.** A cache or a culled block changes how fast something is
  drawn, never what is drawn, what is focused, or what a key or click does.

### Budgets

Targets for a release build on the reference vault (several thousand notes) with a long,
complex note open; step 0 confirms or corrects them.

- a frame of typing, scrolling or resizing: 8 ms or less on the UI thread;
- no single frame over 16 ms from an ordinary action (open a note, switch tab, open a
  sidebar view, jump to a heading);
- nothing on the UI thread that waits on the disk, at any vault size.

## The common pattern

The app is immediate-mode (eframe/egui 0.37): everything visible is rebuilt on every frame,
and the core's `tick` runs in the frame too (`crates/notes-core/src/app.rs:546`). Most
findings are one of two mistakes:

- work that depends only on the note or the vault is redone per frame, or per keystroke,
  instead of once per change;
- the disk is touched from the UI thread, in drawing and in the tick.

The parts that already do this right (file tree, PDF viewer, graph, vault link caches, git
on its worker) are listed under [Found fine](#found-fine) and are the patterns to copy.

## Findings

Each finding names the goal it breaks: **blocks** (goal 1), **slow** (goal 2),
**surprise** (goal 3).

### A. Note rendering

#### A1. The whole note is drawn every frame, no culling — slow, high

- Reading mode renders the whole body in one call: `src/view.rs:951` → loop at `src/md.rs:870`.
- Live preview renders every shown block: `src/main.rs:2434`.
- Each inline span is its own wrapped label inside a wrapped row: `src/md.rs:564`. A
  paragraph with links, bold and code is 5–20 widgets, each with its own layout call.
- Per frame the note text is also cloned, split into lines and parsed into blocks:
  `src/view.rs:929-951`, `src/main.rs:2280-2394`.

Cost scales with the note's total length and span count, not with what is on screen. At
rest egui's galley cache hides most of it; any repaint of a long, complex note still pays
for building every widget.

#### A2. Sidebar resize lag (reported by the user) — slow, high

Dragging a sidebar edge lags with a complex Markdown note open. Two cases, depending on
the "readable line length" setting (default on, `src/main.rs:601`):

- **Width changes during the drag** — readable line length off, or the note area narrower
  than 748 px (both sidebars open, split panes, small window). The note width follows the
  available width (`src/view.rs:857-862`). egui keys cached text layout by wrap width
  (rounded to whole points) and drops entries unused in a frame, so every span of the whole
  note is reshaped on every frame of the drag.
- **Width fixed at 700 px** — readable line length on and at least 748 px available. Text
  layout is reused; the drag only pays the ordinary per-frame cost of A1, A3 and A4.

#### A3. Width-dependent extras on the same path — slow, high when SVGs are present

- **SVG images** re-rasterise on every width change, visible or not. `picture()` asks for
  the available width (`src/md.rs:299-300`), and the SVG loader caches by requested size
  and rasterises on the UI thread (`egui_extras-0.37.0/src/loaders/svg_loader.rs:64-85`).
  Raster images are not affected.
- **Mermaid** is parsed and laid out every frame (`src/mermaid.rs:9-19`). A diagram wider
  than the column is rescaled each frame, which changes its font size and invalidates all
  its label layouts.
- **Tables** recompute the column width from the available width and lay out every cell
  (`src/md.rs:1138-1161`).

Measured: the SVGs are nearly all of the reported lag where a note has them (3 s a frame of
the drag for six drawings, against 0.2 s for the same text without them); tables add some
25 ms, Mermaid some 30 ms, raster pictures nothing. The first frame that shows the drawings
takes 2.6 s more for them.

#### A4. Disk reads inside rendering — blocks, high when embeds are present

Every frame, on the UI thread:

- embedded `.base` files: `src/md.rs:998`
- embedded notes: `src/md.rs:1052` (the text is already in memory in the vault)
- link hover previews: `src/md.rs:433`
- an HTML page in a tab: its file is stat'ed every frame that shows it, for its address
  (`src/panes.rs`, `page_address`; found by step 0)

A slow or sleeping disk, a network share or a synced folder turns each of these into a
freeze.

#### A5. The agent sidebar has the same problem as A1/A2 — slow, medium

Every message of the transcript goes through the same unculled renderer at the sidebar's
width (`src/agent.rs:565-588`), so dragging the right edge reshapes the whole chat.
Embedded documents re-render the same way (`src/files.rs:818`).

#### A6. Pictures pop in and push the text down — surprise, medium

A picture that is still being decoded takes 24 px (`egui-0.37.0/src/widgets/image.rs:293`),
then its real height once loaded, moving everything below it. Seen on opening any note
with pictures and on scrolling to ones not yet loaded (`src/md.rs:299-300`). Breaks R5 and
R6 today, with no change of ours.

#### A7. Source mode — slow and surprise, low

- The whole note is tokenised into a layout job on every repaint
  (`src/complete.rs:295-300`; the code has a comment saying so). The shaping is cached by
  egui, so only the tokenising repeats; it matters for very large notes. `src/view.rs:969`
  also clones the text.
- A jump from the outline or from find lands at `line × line height`, ignoring wrapped
  lines, so in a note with long paragraphs it lands well above the target
  (`src/view.rs:982-991`; the code has a comment saying so).

### B. Bases

#### B1. A base recomputes everything every frame — slow, high

- `run(...)` filters, evaluates formulas, sorts and groups over every vault row per frame:
  `src/bases/ui.rs:242`.
- `known_props` scans and sorts the property keys of all rows per frame: `src/bases/ui.rs:394`.
- The table turns off its own scrolling and draws all matching rows:
  `src/bases/ui.rs:775`, `src/bases/ui.rs:854`.
- Embedded bases parse their YAML again every frame: `src/base_glue.rs:106`.

#### B2. The base index is built on the UI thread, also when no base is shown — blocks, high

`note_view` calls `embed_base_fn` in reading and live mode (`src/view.rs:928`,
`src/view.rs:957`), which asks for `base_index()` right away (`src/base_glue.rs:99`). After
a vault open or rescan that builds the whole index on the UI thread, with one
`fs::metadata` per file (`crates/notes-core/src/vault/bases.rs:136-138`), in vaults that
have no bases too. Per keystroke it is one row and one file stat: small, but a disk call in
a frame (R1).

Measured: the first frame after a rescan or reread of the reference vault takes 0.8–2 s,
nearly all of it this index (some 4,000 file stats in that frame).

### C. Sidebars

#### C1. Backlinks, tags and search rescan the vault — slow, medium to high

- **Search:** every character typed in the search field lowercases every line of every
  note, on the UI thread (`crates/notes-core/src/vault/read.rs:254-275`, called from
  `src/view.rs:1595`). The cache is keyed by the vault's state, so with the search panel
  open every keystroke *in a note* runs the whole search again too.
- **Unlinked mentions** are cached the same way: each keystroke with the Backlinks tab
  open lowercases the text of every note (`crates/notes-core/src/vault/read.rs:222-247`).
  Editing the current note cannot change which other notes mention it.
- **Tags** are recounted over all notes every frame while the Tags tab is shown:
  `src/view.rs:543`, `crates/notes-core/src/vault/read.rs:305`.
- **Linking lines** are re-extracted from every backlinking note every frame:
  `src/view.rs:472`, and `src/view.rs:1058` for "Backlinks in document".
- **Search results** (found by step 0): every result of the search panel is drawn every
  frame, with its three lines (`src/view.rs:1591-1626`); a common word in a large vault is
  thousands of rows, 120–170 ms a frame at rest. Not virtualised as the file tree is.

### D. The core's tick and commands: disk work on the UI thread

`Core::tick` and every command run in the frame. All of these block it.

#### D1. Scanning the vault — blocks, high

- Opening a vault reads every note (`crates/notes-core/src/app.rs:1188`).
- A file made, removed or renamed outside the app leads to `Effect::Rescan`, which walks
  the whole folder tree and stats every file (`crates/notes-core/src/app.rs:1496`,
  `crates/notes-core/src/vault/mod.rs:445`). Unchanged notes are not read again.
- A watcher overflow, a git checkout or a sync leads to `Effect::Reread`, which reads
  every note again (`crates/notes-core/src/vault/write.rs:831-843`,
  `crates/notes-core/src/app.rs:1508`).
- A folder that could not be listed is retried every 5 s with a full rescan
  (`crates/notes-core/src/app.rs:587-597`).

On several thousand notes this is a freeze of some hundred milliseconds up to seconds,
longer on a slow or synced disk; a checkout or pull triggers the worst case.

#### D2. Saving — blocks, medium

- Autosave runs in the tick: one read of the file (the conflict guard) and one write per
  changed note (`crates/notes-core/src/app.rs:551-553`,
  `crates/notes-core/src/vault/write.rs:546-556`; the code has a comment about the read).
- eframe's periodic save writes the edits, the tabs and the settings from the UI thread,
  despite the name `save_in_background` (`src/view.rs:725-734`,
  `crates/notes-core/src/app.rs:371`). If another program holds the settings lock (the TUI
  open on the same settings), it waits up to 100 ms
  (`crates/notes-core/src/settings.rs:37`).
- The agent's session is written as JSON from the tick whenever it changed, and read on
  opening a vault (`crates/notes-agent/src/lib.rs:848-856`, `:882-894`, `:2139-2146`).

Small on a fast local disk; a freeze of any length on a slow one.

#### D3. Rename and move — blocks, high

Renaming or moving a note or folder flushes, moves the file, rewrites every note and
canvas that links to it and rescans, all in the frame of the command
(`crates/notes-core/src/vault/files.rs:491`, `relocate` below it). A much-linked note or a
large folder freezes the window for the length of it: 11–22 s for a note linked from 1,000
notes, measured.

#### D4. Pasting, attaching, playing — blocks, low to medium

- A pasted picture is PNG-encoded and written in the frame (`src/main.rs:687-691`); a
  high-DPI screenshot takes a noticeable moment.
- An attachment is copied into the vault in the frame (`src/main.rs:694-696`); a large
  file freezes the window while it copies.
- The first Play of an audio embed opens the output device and the file in the frame
  (`src/media.rs:254-264`).
- The recent-files menu stats every recent path when it is rebuilt (`src/main.rs:1275-1280`);
  a path on a drive that is not connected can hang there.

#### D5. The agent's tools and the scripts — slow, to be measured

- The agent's tool calls are run in the tick, one after the other without a limit per
  frame (`crates/notes-agent/src/lib.rs:2161-2165`); a tool that searches the vault is
  vault-sized work in a frame.
- A script's calls of the vault wait up to 2 ms each for the next one, inside the frame,
  until a budget is used up (`crates/notes-script/src/api.rs:323-325`).
- On Windows and macOS each web request of the agent builds a web view on the UI thread
  (`src/webscrape.rs:109-150`). The system requires that thread, and that the view is not
  kept between requests is deliberate, for privacy (`src/webscrape.rs:22-26`). Whether it
  hitches is still open: step 0 could not drive it without a window (see step 0, Built).

### E. Other views

#### E1. Large documents load on the UI thread — blocks, medium

Text, spreadsheet and Word/PowerPoint files are read and converted in the frame that first
shows them (`src/files.rs:433-439`, `src/files.rs:568-575`, `src/files.rs:677-697`; the
code has comments saying so). The window freezes once per large file. The PDF viewer
already uses a worker thread.

The text viewer also splits the whole file into lines every frame for the line count:
`src/files.rs:456-459`.

Found by step 0: the view of a file the app shows nothing of, and the message of a workbook
or document that could not be read or is too large, look at the file's size in every frame
(`notes_core::content::facts`, from `files::other_view` and through `content::too_large`
from `files::unread`): one stat a frame.

#### E2. Canvas dot grid — slow, medium, cheap to fix

One circle per grid point per frame: `src/canvas.rs:172-183`. At 50 % zoom the dots are
10 px apart: about 20,000 circles on a 1080p window, 37,000 at 1440p.

#### E3. Quick switcher re-ranks all candidates every frame — slow, low

`src/view.rs:1155` clones, scores and sorts every note and file name while the palette is
open. Frames only come with input there.

## Plan

Step 0 makes the rest measurable. Steps 1 and 2 are small, contained and safe, and may
already remove much of the reported lag. Steps 3 and 4 are the two large pieces; they do
not depend on each other. Step 3 is listed first because it is the problem the user
reported; step 4 serves goal 1 and goes first if freezes at vault open, sync or save hurt
more in practice.

### 0. Measure first

Two kinds of checks, kept apart:

- **Counts, in the ordinary test run.** Wall-clock bounds fail on a busy machine
  (`Cargo.toml:13-19` says why they are kept out), so the guards that must always hold
  count work instead of timing it, through `notes_core::test_hooks` as `MENTION_SCANS`
  does today: file reads, stats and writes during a frame (must be 0), vault-wide scans per
  keystroke (0), base runs per frame at rest (0), blocks laid out per frame (bounded by
  what is visible).
- **Milliseconds, on request.** A reference vault and a reference complex note (long, with
  tables, SVG, Mermaid, pictures, embedded notes and an embedded base), generated, not
  checked in as bulk. A release-build benchmark over: typing, scrolling, a sidebar drag
  (both cases of A2), opening the note, jumping to a heading, the Backlinks, Tags and
  Search panels, a base tab, opening the vault, a watcher rescan and a full reread,
  autosave, a rename of a much-linked note. Behind the `timing-tests` feature or a bench
  of its own, never in the default run.
- **In the running app:** a frame-time overlay or log, to confirm what the user feels.

A step is done when its counts hold and its timings meet the budget, not when the code
looks right.

#### Built

- **Counters** in `notes_core::test_hooks` (`Work` reads them all): `FILE_READS`,
  `FILE_STATS`, `FILE_WRITES` (each read or write of `notes_core::fs`, the stats of the scan
  and of the index of Bases, the folders and files of the snapshots a save keeps,
  `content::facts`, and the window's own places that a frame reaches),
  `VAULT_SCANS` (search, unlinked mentions, tags, tag names, the properties a base offers),
  `LINK_LINES`, `BASE_RUNS`, `BASE_PARSES`, `BLOCKS_DRAWN` (top-level blocks in
  `md::render`); later `NOTES_SEARCHED` (a note searched again for a kept result) and
  `SEARCH_ROWS` (results drawn), step 2.5. Compiled only for tests, as the others.
- **Guards** in `src/extras/review_tests/frame_counts.rs`, in the default run. Each asserts
  today's number and names the step that turns it into its target; that step changes the
  number in the test:

  | Guard | Today | Target | Step |
  |---|---|---|---|
  | file reads in a frame at rest (embedded note and `.base`) | 2 a frame | 0 | 1.1, 1.2 |
  | file stats per keystroke (index of Bases) | 1 | 0 | 1.3 |
  | file stats per frame, view of an unknown file or of a broken workbook | 1 a frame | 0 | 1.4 |
  | base runs and parses per frame at rest, note with two bases | 0 (was 2 and 2) | 0 | 2.1 |
  | scans of all properties per frame (each base shown) | 0 (was 1 a base) | 0 | 2.1 |
  | Mermaid charts parsed and laid out per frame, at rest and in a drag of the width | 0 (was 1 a chart) | 0 | 2.3 |
  | SVG rasters per frame, at rest and in a drag of the width | 0 in a frame; on the pool once per picture and step reached, never drawn from a smaller raster when the pool keeps up (was every picture at each width, in the frame) | 0 / per step | 2.4 |
  | vault scans per keystroke, Search and Backlinks open | 0 (was 2; the edited note searched again, once) | 0 | 2.5, 2.6 |
  | searches per change of the query, Search open | 1, begun on a thread from 256 KiB of notes (was 1 in each frame of the change) | 1 | 2.5 |
  | search results drawn per frame, 300 found | those in sight (was all) | in sight | 2.5 |
  | vault scans per frame, Tags open | 0 (was 1) | 0 | 2.7 |
  | link lines per frame, Backlinks open | 0 (was one per linking note) | 0 | 2.8 |
  | top-level blocks laid out per frame, 400 paragraphs | all (400; 801 in reading) | visible | 3.3 |
  | file calls of the autosave in a frame (first save, with its snapshot) | 1 read, 8 stats, 3 writes | 0 | 4.2 |

- **Benchmark** `perf_bench` (`src/extras/review_tests/perf_bench.rs`, the vault and notes
  made by `perf_bench/reference.rs`), behind `timing-tests` and `#[ignore]`:
  `cargo test --release --features timing-tests --bin notes-vault perf_bench -- --ignored
  --nocapture`. Besides the reference note it has "Plain" (the same text without extras)
  and one note each with only tables, pictures, SVG drawings or Mermaid charts.
- **Frame times in the app:** the palette's "Toggle frame times" shows eframe's time of
  each frame over the notes (`src/frametime.rs`, `docs/advanced/performance.md`); not in
  the terminal app (TUIGAP.md).

Not driven headlessly: the agent's tools, the web view, pasting a picture and playing audio
(open question 4), and painting on the GPU.

#### Measured

Release build, Windows 11, one laptop; window 1600 × 1000 points at scale 1; reference vault
of 4,000 notes with properties and links (1,000 of them link "Hub"), reference note 743 lines,
99 KB (311 top-level blocks in Live Preview, 503 in the reading view: 30 sections with
tables, six PNGs, six SVGs, four Mermaid charts, embedded notes and an embedded base). A
frame is the window's drawing plus egui's tessellation. Two runs: the machine was about
twice as slow in the second, and in both stalled at random for minutes with the CPU idle
(also in a reread, which draws nothing), so the medians count, not the maxima.

| Scenario | Run 1, median ms | Run 2, median ms | Counted per frame |
|---|---:|---:|---|
| Live Preview, at rest (any repaint) | 67 | 136 | 4 file reads, 1 base run, 1 property scan, 311 blocks |
| typing in Live Preview | 60 | 144 | as at rest, 1 stat more |
| scrolling in Live Preview | 50 | 136 | as at rest |
| sidebar drag, width follows (A2 case 1) | 1,528 | 3,134 | as at rest |
| sidebar drag, width fixed at 700 (A2 case 2) | 44 | 103 | as at rest |
| reading view, at rest / scrolling | 43 / 44 | 132 / 117 | 503 blocks |
| reading view, sidebar drag, width follows | 2,019 | 2,720 | |
| opening the note, first frame | 2,269 | 3,172 | |
| jump to a heading, first frame | 38 | 99 | |
| "Plain", Live, at rest / drag, width follows | 29 / 179 | 32 / 179 | 271 blocks |
| same text with only tables / pictures / SVGs / Mermaid: drag | | 204 / 180 / 3,049 / 210 | |
| same text with only SVGs: first frame | | 2,783 (Plain: 173) | |
| Hub, Backlinks open (1,000 backlinks), at rest | 48 | 47 | 1,000 link lines |
| Search panel, each letter of a query (first: "g") | 294 (1,196) | 311 (1,218) | 1 search |
| Search panel open, at rest / typing in the note | 233 / 283 | 257 / 363 | 0 / 1 search |
| Tags open, at rest, more than Outline open | | +20 | 1 tag count |
| one run of a base view, 200 of 4,000 rows | 38 | 54 | |
| base tab, at rest | 81 | 105 | 1 run, 1 property scan |
| opening the vault | 2,861 | 3,355 | 8,048 file calls |
| watcher rescan | 75 | 90 | 4,048 file calls |
| full reread | 2,724 | (stalled) | 8,048 file calls |
| first frame after a rescan / reread | 1,115 / 1,028 | 1,954 / 813 | 4,020 file stats |
| base index from scratch, with the rescan before it | 908 | 1,148 | 8,062 file calls |
| autosave of the 99 KB note | 10 | 6 | 2 file calls (the snapshot's were not counted yet) |
| rename of Hub (1,000 linking notes) | 21,986 | 10,920 | 8,047 file calls |
| copy, split and parse of the 99 KB note | 1.3 | 1.3 | |

What follows from it:

- **The budgets stand, and nothing that draws the complex note meets them.** Its frame at
  rest is 45–135 ms; the same text alone is 30 ms. The largest part of the difference is
  the embedded base, run every frame (40–55 ms a run).
- **A2: what makes a drag case 1 is the width that changes**, not what the note holds; with
  SVGs that case costs 1.5–3 s a frame, nearly all of it rasterising the drawings again at
  each width (A3, raised to high). Without SVGs case 1 costs 180–210 ms a frame, the
  reshaping of the text (A1). Case 2, with the same SVGs, costs only what the note costs at
  rest.
- **B2, D3 raised to high**: 1–2 s for the first frame after a rescan or reread; 11–22 s
  for a rename. D1 confirmed: 2.9–3.4 s to open the vault, 2.7 s to read it again.
- **C1**: the scans are as found; also the results list itself (added to C1).
- **D2** is small on this disk (6–10 ms), around the 8 ms of a frame of typing: over it
  as often as not.

#### Measured again, after step 1, on another machine

The baseline for steps 2 and later, at commit `e6a8d93`. Release build, Linux on aarch64 (ten
Cortex-X925 and ten Cortex-A725 cores, NVMe, ext4), the machine idle; the same window, vault
and note as above. Two runs, which agree within 2 % but for the rename; no stalls. The
numbers above are of another machine and of the code before step 1: they compare with these
in their proportions only.

| Scenario | Run 1, median ms | Run 2, median ms | Counted per frame |
|---|---:|---:|---|
| Live Preview, at rest (any repaint) | 11.5 | 11.5 | 0 file calls, 1 base run, 1 property scan, 311 blocks |
| typing in Live Preview | 12.8 | 12.8 | as at rest |
| scrolling in Live Preview | 11.9 | 11.6 | as at rest |
| sidebar drag, width follows (A2 case 1) | 100 | 99 | as at rest |
| sidebar drag, width fixed at 700 (A2 case 2) | 12.8 | 12.9 | as at rest |
| reading view, at rest / scrolling | 13.1 / 13.2 | 13.4 / 13.3 | 503 blocks |
| reading view, sidebar drag, width follows | 101 | 100 | |
| opening the note, first frame | 138 | 136 | |
| the frames after it, while pictures load | 15.0 | 15.0 | |
| jump to a heading, first frame | 12.6 | 12.8 | |
| "Plain", Live, at rest / drag, width follows | 3.9 / 28.8 | 3.9 / 28.9 | 271 blocks |
| same text with only tables / pictures / SVGs / Mermaid: at rest | 5.8 / 4.0 / 3.9 / 4.1 | 5.8 / 3.9 / 3.9 / 4.0 | |
| the same: drag, width follows | 32.5 / 29.2 / 88.0 / 29.6 | 32.5 / 29.1 / 88.3 / 29.6 | |
| the same: first frame (Plain: 26) | 16.6 / 25.3 / 55.7 / 26.6 | 16.4 / 25.3 / 54.4 / 26.7 | |
| Hub, Backlinks open (1,000 backlinks), at rest / typing | 6.8 / 8.1 | 6.7 / 8.0 | 1,000 link lines; typing 1 scan more |
| Tags open, at rest, more than Outline open | +2.7 | +2.7 | 1 tag count |
| Search panel, each letter of a query (slowest) | 204 (263) | 203 (263) | 1 search |
| Search panel open, at rest / typing in the note | 36 / 46 | 36 / 47 | 0 / 1 search |
| one run of a base view, 200 of 4,000 rows | 2.1 | 2.1 | |
| base tab, first frame / at rest | 8.1 / 5.5 | 9.2 / 5.6 | 1 run, 1 property scan |
| opening the vault | 112 | 109 | 8,070 file calls |
| watcher rescan | 99 | 99 | 8,069 file calls |
| full reread | 99 | 99 | 8,069 file calls |
| first frame after a rescan / reread | 81 / 24 | 81 / 24 | 0 file calls |
| base index from scratch | 49 | 48 | 0 file calls |
| autosave of the 99 KB note | 2.6 | 1.8 | 3 file calls |
| rename of Hub (1,000 linking notes) | 1,206 | 1,615 | 15,065 file calls |
| copy, split and parse of the 99 KB note | 0.15 | 0.14 | |

What follows from it:

- **Step 1 holds here**: no file call in any frame that draws, also in the first frame after
  a rescan or reread.
- **Over the budget of 8 ms**: every frame of the complex note (11.5–13 ms; the same text
  alone 3.9 ms), every drag where the width follows (29 ms for the text alone, 100 ms with
  the SVGs), the Search panel (36 ms at rest, 200 ms a letter). Over 16 ms once: opening the
  note (137 ms), the first frame after a rescan (81 ms, of which the index of Bases 48 ms).
- **In the frame, far over it**: opening the vault, a rescan and a reread (100–110 ms each),
  the rename (1.2–1.6 s).
- **Other proportions than on the first machine.** The SVGs are 60 % of a drag here, not
  95 %: the text's reshaping (29 ms) counts as much as 2.4 does, which speaks for step 3.1.
  One run of a base is 2 ms, not 40–55 ms: whether 2.1 needs its worker is open again on
  this machine (the index, 48 ms, does). The complex note costs 7.6 ms a frame more than its
  text at rest: tables 1.9 ms, the base's run 2 ms, the rest the property scan and the
  embeds.
- **To look at**: a rescan counts 8,069 file calls here and counted 4,048 on Windows before
  step 1; open and reread are unchanged at some 8,050. That is two calls a note where it was
  one: either this system's scan, or what the scan takes or the counters count since step 1
  (the file facts of 1.3). Not yet found which. The rename counts 15,065 against 8,047, by
  the same change or by the snapshots now counted.

#### Measured on a third machine, macOS, after step 2.6

The baseline for steps 2.7 and later where the work goes on on this machine, at commit
`c78ba68`. Release build, macOS on an Apple M5 Max (arm64, APFS), the machine not idle (load
4–5 of its cores); the same window, vault and note. Two runs, which agree within 3 % but for
the rescan. The text is laid out in the system's font (SF), not Noto as on Linux.

| Scenario | Run 1, median ms | Run 2, median ms |
|---|---:|---:|
| Live Preview, at rest / typing / scrolling | 4.8 / 6.2 / 4.8 | 4.8 / 6.2 / 4.7 |
| sidebar drag, width follows / fixed at 700 | 31.8 / 5.8 | 31.0 / 5.7 |
| reading view, at rest / drag, width follows | 5.9 / 31.7 | 6.0 / 31.6 |
| opening the note, first frame / frames while pictures load | 76.0 / 5.2 | 75.0 / 5.1 |
| jump to a heading, first frame | 5.6 | 5.4 |
| "Plain", Live: first frame / at rest / drag | 25.0 / 3.6 / 26.4 | 25.3 / 3.6 / 26.6 |
| only tables / pictures / SVGs / Mermaid: at rest | 5.1 / 3.7 / 3.5 / 3.6 | 5.3 / 3.5 / 3.5 / 3.6 |
| the same: drag, width follows | 29.2 / 26.6 / 26.6 / 26.4 | 28.9 / 26.1 / 26.4 / 26.4 |
| the note at rest: no panel / Outline / Backlinks / Tags | 5.7 / 5.7 / 5.8 / 8.3 | 5.5 / 5.5 / 5.9 / 8.3 |
| Hub, Backlinks open (1,000 link lines), at rest / typing | 6.9 / 6.8 | 6.6 / 6.7 |
| Search: a letter of the query / the frame the result comes in / after | 6.8 / 15.2 / 7.7 | 7.0 / 15.3 / 7.5 |
| Search open, at rest / typing in the note | 5.3 / 6.8 | 5.4 / 6.9 |
| Search on its thread: texts copied / searched | 1.0 / 5.8 | 1.0 / 5.7 |
| one run of a base view / base tab first frame / at rest | 2.7 / 1.7 / 0.22 | 2.7 / 1.6 / 0.22 |
| base index: copied in the frame / read on its thread | 3.0 / 41.4 | 2.7 / 40.6 |
| opening the vault / rescan / reread | 143 / 140 / 139 | 142 / 162 / 138 |
| first frame after a rescan / reread | 28.4 / 15.2 | 25.5 / 15.2 |
| autosave of the 99 KB note | 5.9 | 6.2 |
| rename of Hub (1,000 linking notes) | 10,002 | 9,971 |

What follows from it:

- **The same scenarios are over the budgets as on Linux**: the drag where the width follows
  (26 ms for the text alone), opening the note (75 ms), the first frame after a rescan, and
  everything of step 4. Tags open cost 2.6–2.8 ms a frame (step 2.7).
- **The rename takes 10 s here**, against 1.2–1.6 s on Linux, with the same 15,065 file
  calls: the disk's work in the frame costs most on this system, which speaks for step 4.3.
  Autosave is 6 ms (Linux 2–3).
- **A rescan counts 8,069 file calls here too**: the two calls a note are not the Linux
  system's; left are the file facts of 1.3 or the counters.

### 1. Take the disk out of drawing (A4, B2, E1)

1. Embedded notes and hover previews read the vault's memory, through a lookup on `Rx`.
2. Embedded `.base` text comes from a cache the file watcher drops, never from a read in
   the frame.
3. The base index is asked for only when a base is drawn, and takes file times from what
   the scan already has (no second `fs::metadata`).
4. Text, spreadsheet and document files load on a worker as PDFs do: the tab or embed
   shows that it is loading, at the height it will have, then the content. The text
   viewer's line count uses the cached lines. What is known of a file (its size, for the
   view of a file the app does not show and for the "too large" message) is taken once
   with the load, not asked of the disk every frame.
5. The count "file system calls during a frame = 0" from step 0 guards all of it.

#### Built

- **1.1** `md::Rx` has a lookup of the texts the vault holds (`md::Texts`, implemented by
  `Vault`: a note as it is now, an open canvas or base as read). Embedded notes and hover
  previews use it; Live Preview adds it in `live_preview`, which draws while it changes the
  app. A hover preview of a file that is no note shows its text as Markdown as before, read
  on a worker (`files::embedded_text`, *Loading…* meanwhile); a file that is not text or
  cannot be read shows its name only.
- **1.2** An embedded `.base` file is the vault's text where a tab holds it, else read on a
  worker (`files::embedded_text`) and kept until `Effect::FileChanged` (now also told for a
  canvas or base no tab holds, for a file whose facts a rescan finds changed — Reload, git
  pull, merge, abort — and for a file taken back from disk in a conflict), `DocReloaded`,
  `Written`, a reread, or a rescan that no longer lists it; while read, the base says
  *Loading…* in 120 px, or in the height it was last drawn at.
- **1.3** The index of Bases is made in the base-drawing closure, on first use
  (`embed_base_fn`, no longer a method of the app). File sizes and times come from
  `Vault::file_facts` (`note::FileFacts`): taken by the scan (for files that are no notes
  one look each, which the listing carries on Windows), by a save here, and by the watcher's
  report (one `metadata` in place of the two `is_dir`/`is_file`). An HTML page's address
  uses them too, so the web view no longer stats its file per frame (A4).
- **1.4** Text, workbook and document views and embeds read on a worker (`loads::Load`: a
  pool of three threads; a job whose load was dropped is skipped; a job that panics repaints
  and shows an error. Awaited in tests by `loads::settle`, held by `loads::hold`, never by
  sleeping): *Loading…* in the pane, or in an embed's room. The size for "too large" is
  found with the read, the facts of a file the app shows nothing of on a worker of their
  own; `Shown` (the coloured lines) is built on the worker, on load and on a switch of view.
- **Room of an embed:** an embed while read takes the height it was last drawn at (kept per
  path across a reload, so the text below stays where it was); one never drawn takes the
  room it may take (360 px for a text or document, what it takes when loaded).
- **Guards** (`frame_counts.rs`): file calls of a note with an embedded note and `.base`, from
  its first frame and at rest, 0 (was 2 reads a frame); per keystroke 0 (was 1 stat); file
  views (unknown, broken workbook, JSON, document, HTML page) from the first frame 0 (was 1
  stat a frame), also a valid workbook and a CSV file; a hover preview of a note and of a CSV
  file 0. Autosave stays at 1 read, 8 stats, 3 writes: the look at the saved file
  moved from the next frame's index row into the save (step 4.2). Behaviour:
  `review_tests/disk_out_of_drawing.rs`, `md::tests::embeds_and_previews_…`, core
  `vault::tests::the_index_takes_file_times_…`.

Left: the index of Bases is still built in the frame that first draws a base (B2's time
without its stats is not measured; step 2.1); an embed read for the first time has the room
it may take, not the room it will have, as its size is not known before it is read: the text
below it moves once when it arrives. Above the view this is covered by the scroll anchor of
step 3.3.

### 2. Compute once per change (A3, B1, C1)

No step here changes what is drawn; each replaces work per frame or per keystroke by work
per change (R2, R3).

1. **Bases:** `Results` and `known_props` kept per base, keyed by vault state, view,
   search and the base itself. The parsed embedded base kept by its YAML. Step 0 measured
   a run over 4,000 rows at 40–55 ms: more than a frame, so once per change is not enough
   for the frame of the change. The run goes to a worker (or is made incremental), and the
   base shows that it is computing while it does (R5).
2. **Base tables draw visible rows only.** A base in its own tab, ungrouped, uses the
   table's row virtualisation. A grouped base and a base embedded in a note keep their
   present layout (no scroll box of their own, which would change how they behave) and
   skip rows outside the visible area by the clip rectangle, as the file tree does.
3. **Mermaid:** parse and graph layout kept by source text, at scale 1. When a diagram
   wider than the column is scaled, only its labels are laid out at the new size; egui
   cannot scale laid-out text crisply.
4. **SVG:** rasterised on a worker, at a resolution rounded *up* to coarse steps and
   scaled down to the exact displayed size, so a resize neither rasterises per frame nor
   shows a blurred or late-sharpening picture. The picture's room is reserved from the
   SVG's own size (step 3.3).
5. **Search:** matching without a lowercased copy of each line; the result kept by query
   and updated for the one note that was edited, instead of searching the vault again.
   Step 0 decided the worker: each letter of a query costs some 300 ms on 4,000 notes,
   the first 1.2 s, so a search runs on a worker and the panel shows that it is searching
   (R5). The results list draws only the rows in sight, as the file tree does (C1).
6. **Unlinked mentions:** recomputed only when a note other than the current one changes,
   without a lowercased copy of each note.
7. **Tags** (counts and names): kept in the vault, dropped when a note's tags change.
8. **Linking lines:** kept per target and source note revision.
9. **Tables in a note:** step 0 measured ten tables at some 12 ms a frame at rest and 25 ms
   more a frame of a drag; nothing of their own is done for them: their cells are inline
   text and gain from 3.1 and 3.3.

#### Built (2.1, 2.2)

- **2.1, the index.** `Index::stamp` names an index; one whose rows change takes another.
  An edit that changes nothing of its note's row (`Row::same`: text typed into the body; the
  size is the file's until a save) keeps the index and its stamp (`Vault::base_index_ready`).
  A note edited or another file changed (a `.base` saved, an attachment the watcher reports:
  `Vault::file_changed`) has its row read anew, nothing else; an alias given or taken reads
  the whole index again (other notes' Markdown links can name it). The rows are shared
  (`Arc<Row>`, the lookups one `Arc` too): patching an index a view or a thread still holds
  copies pointers (0.02 ms on 4,000 notes; copying the rows was 7.4 ms).
  Read from the whole vault, the index is read on a thread of the pool
  (`bases::work::IndexWork`, one for all bases of the window): `Vault::index_job` copies what
  it needs of the notes in the frame (6.5 ms here, 14 ms the first time after a rescan),
  `IndexJob::run` reads it (50 ms), `Vault::take_index` keeps it with the edits made
  meanwhile (their rows read by the next `base_index_ready`), and only the reading begun
  last (`IndexTicket`; a whole index made in the frame also ends those begun before); it
  lets it go where a file came or went or an index was made meanwhile (then it is read
  again). The index is an `Arc` now (TUI, iOS, scripts unchanged but for the type). A thread is used from 500 rows (notes
  and files) on (`THREAD_FROM`); below, everything is computed in the frame as before, so a
  small vault never shows *Computing…*. Copying the tags and links (6 ms more in the frame)
  was preferred to reading them again on the thread (`Note::new` there: 120 ms instead of
  50).
- **2.1, the views.** `bases::work::Kept`, per base in a tab (`App::base_kept`) and per base
  embedded (`base_glue::BaseStates`, with the base parsed once by its YAML): the results by
  the index's stamp, the base's YAML (`Base::doc`, or its error), the view, `this` and the
  search; the properties of the menus by the stamp and the names of the formulas; with the
  results the covers of cards and kanban cards and the pins of a map (`work::Extra`: each a
  property, maybe a formula, of every row; they were found per card and per frame). On a
  thread from 500 rows on (the runs, scans begun there are counted in the frame that begins
  them, for the guards). A view that read the clock (`clock::seen`, as the terminal does)
  is computed again in the first frame drawn on another day or second (`Seen::stale`, no
  wait: the terminal's `Seen::due` rests what took over 50 ms as long as it took; here the
  run is on a thread from 500 rows, one at a time); while that runs its results of the
  second before stay shown, marked not current: the count says *Computing…*, Copy and Export
  wait for the new ones, and so do the keys (a copy of a selected cell copies the new value;
  embedded, where nothing waits, the keys are not taken meanwhile).
  **The one exception to R2's "computed again on the changes that make it wrong":**
  `random()` is drawn once per computation and holds until something else makes the view be
  computed again (before, it was drawn anew every frame).
- **Shown while computing (R5, R6):** the toolbar stays, drawn and with its focus, also while
  the index is read (its count says *Computing…*, Copy and Export wait); below it
  *Computing…* in the room the results took when last drawn (120 px never drawn); nothing of
  the results before. An embedded base whose index is read: the same in the room the whole
  base took (it has no field to type into). An open cell editor stays where it was, with
  what it had and the focus (`work::Live`). The keyboard of a base in its tab (where no
  other field has the focus) waits while its results are not current, and, where they are
  computed on a thread (from 500 rows), for one frame after a frame that changed something
  (an edit, an undo; in a smaller vault nothing ever waits): one ordered queue
  (`work::Waiting`), of one base (its tab's file, `("base-keys", path)`), taken out of the
  frame's raw input before egui reads it (`raw_input_hook`) and given back the same way, one
  key per frame once the table can take it. So egui and the table handle a key that waited
  as one that comes now (Escape and Tab move the focus, undo keeps its place among the keys,
  an editor opened has the focus before the text after it comes), and each key's change is
  computed before the next key is given. A key given back in a frame that turns out to wait
  goes back to the front. Each decision is taken in the frame it acts in, from that frame's
  state: a key is given only in a frame that starts with its base the active tab of the
  focused pane (asked of the app in the hook, after all the frame before did) and nothing but
  its cell editor with the focus, and whose input holds nothing that may take the keys
  elsewhere (a press of the pointer, an app's shortcut); the base takes its keys
  after its toolbar is drawn (a field that took the focus in this frame has them); a key given
  counts as still waiting until its frame has handled it (what comes after it in that frame
  waits behind it, a paste waits on a copy given in it). What waits: every event of the keyboard — keys, text, what an input
  method gives, copy, cut, paste — but the app's shortcuts, which act at once (the custom
  ones, the palette, closing and switching tabs, back and forward, find, egui's zoom keys, the
  shortcuts of the menu drawn in the window: one list, `view::app_shortcuts` and `window_menu_shortcuts`), so
  whatever the table or a text field understands waits by construction; the same commands
  from the menu (also the native one) or the editor's menu, which come after the hook, take
  their place at the end. A paste behind a copy or cut that still waits is dropped (its text
  is the clipboard's from before them). While keys wait (in the queue, or one given in this
  frame), presses of the pointer on the results (or the editor held there) are dropped, as on
  results being computed: the pointer would act before the keys that came before it; presses
  elsewhere act at once. A release is dropped exactly when its press was (by button): the
  release of a press given is always given, or egui would hold on to a drag or a resize. When
  the base is no longer the one in front with the keys (another tab, closed, another pane or
  field has the focus, another view or the base changed in its toolbar), the keys that
  waited for it are dropped, never given to another. Only the main window has the hook
  (eframe calls it for the root viewport alone): in a window of its own, the keys of a base
  that is computed are dropped. Chosen over holding the keys inside the frame and replaying
  some of them, which let undo overtake, lost keys after an editor left meanwhile, and
  missed egui's handling of Escape: here no key is handled by another path while it waits.
- **2.2** Every base table draws the rows in the clip rectangle (of the tab's scroll area,
  or of the note's; no scroll box of its own), found by arithmetic (one row height), and the
  row of an open cell editor wherever it is; the rows between are passed over as one empty
  row each as high as they are (`heterogeneous_rows` left a table wholly above the clip
  rectangle one row high: what followed jumped up). Everything in a cell (the target of a
  click, checkboxes, links, names) has ids of the table, the row of the index and the
  column (`UiBuilder::scope_id`), not of the row count egui keeps: a press while the table
  scrolls on is the pressed row's, not the row's that comes under the pointer. A grouped table view passes over a group out
  of sight at the height it had when last drawn for these results and this width
  (`work::Heights`), unless it holds the selection or the open editor.
- **Embedded bases kept:** at most 32 (`KEPT_EMBEDS`), or as many as were drawn in this pass
  and the one before; those not drawn in these two passes lose their results first, but not
  the room they took (shown again, they keep it while computed again).
- **Guards** (`frame_counts.rs`): a note with two bases at rest 0 runs, 0 parses, 0 scans
  (was 6, 6, 6 in three frames); a keystroke in its body 0 runs, 0 parses; a base tab at rest
  0 runs, 0 scans (was 3, 3); the same on threads (a changed row: 1 run, 1 scan; then 0).
  Behaviour: `review_tests/bases_once.rs` (runs again once each on a changed row, another
  view, a search, its file changed, a rescan, a reread, another day; not on text typed into
  a body; on a thread: once, *Computing…* in its room, nothing of before; rows built in sight
  only (counted), in a tab and embedded, in both modes, a click after scrolling opens its
  row; a table scrolled past, grouped or not, keeps its height and builds no row; a selected
  group out of sight keeps its height; keys and an open editor kept while computed, undo in
  its place among the keys, keys after an editor left meanwhile, a waited Escape as one at
  once; keys for a base not given to another (switched, closed), undo from the menu in its
  place, an input method's text in its place, a paste behind a waiting copy dropped, keys in
  a window of its own kept there; a click on the table or in the held editor while keys
  wait dropped, every key of a text field (Ctrl+U) in its place, a key after an edit taken at
  once in a small vault; the release of a press given given, zoom keys at once; what is typed into a field that took the focus its own,
  keys not given to a tab made active as the results come, undo from the menu as the last key
  is given after it, a paste in the frame a copy is given dropped (`bases::work`); a press while the table scrolls is its row's; an embedded
  base shown again keeps its room; results of the day before not copied; covers and pins found once), `bases::work` (a clock view computed again is not current
  meanwhile), `base_glue` (embedded bases bounded), core
  `vault::tests::an_edit_that_changes_no_row_keeps_the_index`,
  `an_index_read_on_a_thread_takes_the_edits_made_meanwhile` (files patched, only the last
  reading taken), `an_alias_given_reaches_the_links_of_other_notes`.
- **Measured** (the machine of "Measured again, after step 1"; medians of a run before the
  change on the same day, then of two runs after): Live at rest 12.7 → 6.1–6.7 ms, typing
  14.3 → 7.7–8.6 ms; reading view at rest 14.9 → 6.8–7.7 ms; base tab first frame 8.9 →
  1.4–1.6 ms, at rest 6.0 → 0.4 ms; first frame after a rescan 84 → 51–52 ms (the index is
  no longer in it; the copy for its thread is). After the reviews' fixes (eight runs): Live
  at rest 6.0–6.7 ms, typing 7.6–8.5, reading view 6.7–8.0, base tab first frame 1.4–1.8
  and at rest 0.4–0.5, first frame after a rescan 41–58 ms (one frame a run: it varies by
  as much between runs of the same code).

Left: the first frame after a rescan is still 41–58 ms, the index's copy some 13 ms of it
(the rest is not Bases'). A base whose results are computed on a thread for the first time
takes 120 px meanwhile, not the height it will have: the text below moves once when they
arrive (as step 1's embeds). While a view is computed on a thread the table is not drawn:
clicks on it are dropped (keys wait, and an open editor stays), and so are clicks on it while
keys wait to be given, one a frame. The terminal computes in its loop (TUIGAP.md).

Found, not from this step: the first character typed right after a double-click on a cell
of a base table is lost (so before step 2 as well).

#### Built (2.3, 2.4)

- **2.3** `mermaid::kept`: a chart parsed and laid out once per source text and scale of the
  screen (its labels measured at 14 points, wrap 180, as before), kept for all windows of the
  app (`Context::data`; a chart in the main window and in a popped-out tab's window on a
  screen of another scale: two layouts, kept side by side). Let go of, when another is laid
  out, once no window drew it in its last two passes (`seen::Seen`: egui counts each window's
  passes apart). Scaled to a narrow column it is drawn from that layout; only its labels are
  laid out at the scaled size (egui's galley cache, as before).
- **2.4** `svg::Svgs`, a texture loader of egui tried before egui's own (`svg::install`), so
  every `egui::Image` of an `.svg` takes it: notes (embeds `![[x.svg]]`, `|300`, Markdown
  pictures, callouts, both modes), hover previews, the agent, embedded documents, a picture's
  own tab, canvas cards, covers. Size and place are egui's, from the picture's own size, as
  before (an embed in a table cell is a link, no picture). Per picture (address, texture
  options) it keeps the bytes, its size and rasters by pixels. The size is `Known`,
  `Reading` (a `loads::Load`) or `Unreadable`; a raster `Coming` (a `Load`), `Ready` (a
  texture) or `Failed`:
  - the bytes come from egui's loaders (the file loader's thread). In the frame they arrive
    in, the size is read from the root element alone where that settles it (`certain_size`:
    a valid `viewBox` with each of `width` and `height` absent or in an absolute unit, or
    without one both in an absolute unit — none, px, pt, pc, mm, cm, in; an `em`, `ex`, `%`,
    `auto` or anything else depends on what follows the root, e.g. a `<style>` setting the
    font size, and goes to the pool; the XML
    declaration, comments, DOCTYPE and `<svg …/>` without content, read by usvg, so its rules
    and units; only the first 64 KiB looked at, no file it names opened); else it is read
    from the whole picture on the pool (`whole_size`, with the fonts: usvg takes it from what
    is drawn), and meanwhile the picture is one whose bytes still come (egui's room for a
    picture loading);
  - the pixels asked for (egui's size hint, as `egui_extras` sized it): the width the step at
    or above it, `⌈2^(k/4)⌉` (a quarter octave, ≤ 19 % larger), the height from the
    picture's proportions (a stretched size, `paint_at`: its own step), so a step is one
    raster; no side over the window's longest texture. The raster of that step is begun on
    the pool when not held (`raster`: usvg with the system's fonts, read once on the pool, as
    `svg_text`; resvg as `egui_extras`); egui draws the texture scaled into its rect. For the
    size a resize changed to — a window asked for the picture at a size it did not ask in
    its pass before, while it asked another then (`Picture::sizes`, per window by
    `seen::Seen`, no timer; other sizes of the picture shown meanwhile are not resized) —
    the raster of the step above is begun too, ahead, and kept while each pass of the window
    changes that size (`Seen::now`); in the first pass that does not, it goes if it was not
    drawn. A picture at rest, a note opened and read, has one raster. Chosen over always drawing from one step above: a raster
    at most 19 % larger than shown, not 41 %, the same number made per step crossed. A
    continuous resize is drawn from a raster at least as large as shown whenever the worker
    keeps up, and otherwise from one a few percent smaller (the step below) for the frames it
    is behind, never from a blurred placeholder;
  - while the raster of the step is coming, the picture draws the held raster of its nearest
    width (at least as wide where there is one): a size that grows past a step at once (a
    sidebar opened, the window maximised) is drawn from a smaller raster, a frame or two; with none held, egui's spinner in the room of its size (R5, R6);
  - kept: what a window drew in its last two passes (`seen::Seen`, per window; a window
    closed counts none). Of the others — rasters drawn before and rasters made ahead — up to
    64 MiB of pixels in all (`KEEP_HIDDEN`; what is drawn is not counted), the ones ahead of
    a resize going on first and kept while it goes on (else they would be made again in the
    next frame: at most one per picture being resized), then the latest drawn (a tab shown
    again, a drag back: no new raster); a raster made ahead and never drawn goes in the
    first pass after the resize; a size or raster not made yet, or failed, not (one coming
    ahead of a resize going on, yes). Kept outside the bound is only what a mark of a recent
    pass of its window keeps (drawn in the last two, made ahead in the last), never what a
    raster was before; a pass that leaves a mark to lapse at the end of the next (made ahead
    in this pass, or drawn in the one before and not in this) asks egui for that next pass,
    once, so it lapses also when the window is idle after a resize or after a picture is no
    longer shown: at rest, held is what is drawn and at most `KEEP_HIDDEN` more. A window of
    its own (an immediate viewport, run within a pass of the main window) that did not run in
    a pass of the main window is closed: that pass asks for one more of the main window, in
    which egui no longer counts it and what it drew comes under the bound (`State::windows`;
    egui runs two passes for one request).
    `Context::forget_image` (the watcher's `FileChanged`, a reread) drops the picture.
- **Guards** (`frame_counts.rs`): a note with two SVGs, first frames 2 rasters begun (one
  per picture), 2 textures, 0 rasterised on the window's thread; at rest 0 rasters, 0
  textures; a drag of the sidebar (width 993–1093, never at rest, steps 1024 and 1218): 0 in
  a frame, never drawn from a raster narrower than shown, 4 begun (ahead, the step above each
  step reached, per picture), a texture per raster; the file changed: drawn anew at its new
  size. The guard settles the workers each frame: it pins the count of jobs, not how soon a
  raster comes.
  A chart at rest and in a drag (scaled): 0 layouts. Counters `CHART_LAYOUTS`, `SVG_RASTERS`
  (on the thread that rasterises: 0 on the window's), `SVG_JOBS` (counted where begun).
  Behaviour: `svg::tests` (room before pixels; a width made larger pixel by pixel from 260 to
  700 never drawn from a smaller raster, a raster per step; a jump drawn from the raster
  there is; one step one raster, bound by width or height; a size the root does not settle
  read on a thread, meanwhile as bytes still coming; drawn in the windows of two popped-out
  tabs opened after the main window's passes; size and place as with egui's loader for five
  ways of sizing and `paint_at`; a changed picture read anew; rasters not shown bounded; a
  picture at rest has one raster; a raster made ahead goes when the resize stops, in the
  passes egui is asked for; after a resize downwards across steps and one to and fro, in
  the passes asked for, what is held is what is drawn (no bytes kept of others); a picture
  no longer drawn held only within the bound; what a closed window of its own drew under
  the bound in the passes asked for; only the size resized is made ahead; rasters made ahead count
  toward the bound; a raster pixel for pixel what `egui_extras` made, text
  in a system font; the root element gives the size where it settles it — absolute units,
  `viewBox` — not otherwise: `em` with a `<style>`, `ex`, `%`, `auto`, unknown units),
  `seen::tests` (a window's own passes; a window closed; a window closed after its first
  pass), `mermaid::tests` (kept by text and scale, drawn as laid out anew, let go
  of; in two windows at two scales laid out once for each).
- **Measured** (the machine of "Measured again"; one run before, two after the review's fixes;
  the machine was some 8 % slower in the runs after: "Plain" drag 29.4 → 31.6–32.0 ms):
  "With drawings" first frame 55 → 28–29 ms, at rest 4.3 → 4.2, drag 92 → 33–34 (Plain
  32); "With charts" first frame 28.5 → 28.0–28.4, at rest 4.4 → 4.3, drag 33.5 → 33.7–34.1
  (4.1 over Plain before, 2.1 after); the reference note's drag 96 → 38 (reading view 96 →
  38), its first frame 108 → 67–70; the frames while its pictures load 7.9 → 9.2–9.4 (the
  textures arrive in them). Two runs after the second review (one raster a picture at rest,
  the step above only while resized): the same within noise — drawings 27.4–27.5 / 4.2 /
  33.2, charts 28.0–28.2 / 4.2–4.3 / 33.4–33.6, the reference note's drag 37.5–37.6 (reading
  38.1), its first frame 67–70.5, the frames while its pictures load 9.2, Plain drag 31.6. One run
  after the third (the raster ahead kept one pass, per size), the machine faster (Plain drag
  29.2): drawings 25.8 / 3.9 / 29.7, charts 26.1 / 3.9 / 29.8, the reference note's drag
  35.3 (reading 35.6), its first frame 65.5, the frames while its pictures load 9.0. One
  after the fourth (marks about to lapse ask for one pass), Plain drag 31.9: drawings 27.6 /
  4.3 / 33.4, charts 28.3 / 4.3 / 34.1, the reference note's drag 35.7 (reading 36.0), its
  first frame 72.8, the frames while its pictures load 7.0. One after the fifth (a closed window's
  rasters), Plain drag 29.3: drawings 25.9 / 3.9 / 29.8, charts 26.3 / 4.0 / 29.9, the
  reference note's drag 35.4 (reading 35.9), its first frame 65.7, loading frames 9.1.

Left: a picture seen for the first time takes the room of its size only once its bytes are
read (egui's file loader), and where the root element does not settle its size, once that is
read on the pool; before, egui's room for a picture loading (A6, step 3.2). A picture with a
valid root element and content usvg cannot read takes the room of its size, then egui's room
for an error. A size that grows past a step at once, or a resize faster than the worker, is
drawn from a smaller raster until its own comes (a resize begins with no raster ahead: its
first step crossed, if within a frame or two of the start, too). A resize that pauses for a
pass (the pointer held still, a sidebar at its smallest width) lets go of the raster made
ahead and makes it again when it goes on. The system's fonts are read twice (once by `egui_extras`' SVG loader at
start, unused now for `.svg`, once on the pool). Pictures in a note are rasterised whether
visible or not (on the pool), until step 3.3 culls them. A file deleted and made again at the
same path outside the app keeps what was held of it (its bytes in egui's file loader, its
rasters): the rescan does not report a path it finds again as changed (so at HEAD before).

#### Built (2.5, 2.6)

- **Matching** (`notes_core::vault::Needle`): the query lowered once; a text is matched as
  `text.to_lowercase().contains(query)` was, without the copy: ASCII bytes compared
  case-blind where text and query allow it, else over the text's characters each lowered by
  `char::to_lowercase`, which is `str::to_lowercase` for all of Unicode but `Σ` (final
  sigma); a text with `Σ` is lowered whole, as before. Both ways are one pass (KMP with the
  query's failure table): linear in the text, whatever repeats. The panel, the terminal
  (`search_hits`, `search_lines`) and unlinked mentions use it.
- **2.5 Result kept by query** (`vault::Found`): per note found its path, revision
  (`Note::rev`, one per text a note takes), name and lines. `Found::update` against the
  vault: nothing changed (`made_from`, which no other vault has, also not one of the same
  folder: `data_gen` from a counter of the process), `Same`; else each note whose revision
  changed is searched again (`Notes`), a note added, renamed, moved or removed reorders the
  list (`List`). Notes are searched in the frame up to 256 KiB of their text (`IN_FRAME`);
  the rest that changed (a large note edited, a reread) wait (`Seen::waiting`) and are
  searched on the pool (`Found::job`, the texts of those notes alone; `Found::take` takes
  what it found for each note that still waits with the text it searched): each note with
  each of its texts once — a search going on is kept for the others when one of its notes is
  edited, and that note alone is searched again (the panel keeps which text of which note a
  search has); a search none of whose notes still waits is let go of. Meanwhile such a note
  says *Searching…* where its lines go, never its lines of before (R5); the other results
  stay. Every change thus reaches it: an edit, a save (nothing), a rename or move, a
  trash, a file made or changed outside (watcher, rescan), a reread; another query or vault
  drops it.
- **2.5 On a thread** (`src/search.rs`, `vault::SearchJob`): a query whose notes hold at
  most 256 KiB is searched in the frame; else the notes' texts are shared with a job
  (`Vault::texts`, `Arc`s kept by path and revision between searches, so only notes changed
  since are copied, held while the panel is drawn) and searched on the pool
  (`loads::Load`). Meanwhile the panel says *Searching…* in 120 px of its own, nothing of an
  earlier result. Each change of the query begins its search in that frame (no timer); the
  one before is dropped and stops at its next note (`Wanted`). A result is taken only for
  the query it was begun for, and in the frame it comes in it is brought up to date with the
  edits made meanwhile (`Found::update`, by revision) before it is drawn. The field is not
  touched: what is typed goes in as before.
- **2.5 Rows in sight** (`search::List`): the results in the clip rectangle are drawn, the
  ones between passed over in their room. That room is a function of the result, the width
  and the scale alone, never read back from where drawing ended: its texts laid out as the
  label lays them out (`galleys`), or, not measured yet, one row a text (`Guess`), taken up
  to a whole number of the screen's pixels (`pixels`; a 1,024th of a pixel over counts as
  none, what `f32` sums leave). Places in the list and the offset are counted in whole
  pixels below the pixel egui puts the top of its content on (as egui rounds an offset), so
  every result begins on a pixel, sums are exact at any length, and a result that does not
  move in the list is painted on the same pixels. Allowed difference from before: a result
  takes up to one pixel more than it did (its room rounded up), which nobody sees. The width
  is the one the scroll area will give its content (`inner_width`: egui's rounding of its
  edges to whole pixels), reckoned before it is entered. In every frame, before the scroll
  area is entered: (i) the result at the top of the view (`Anchor`: its note, how many
  pixels into it the view begins) and every result down to the bottom of the view are
  measured at this frame's width and scale (where the list ends above the bottom of the
  view, the results up from its end too); (ii) where the view begins (the offset handed to
  egui) follows from them: the anchor where it was, unless the end of the list is above the
  bottom of the view (then the end at the bottom), never past an end of the list handed in
  the same frame (an offset asked for too); where egui's view is at the end of the list, it
  stays at the end (also while the thumb of the scroll bar is held there). Nothing but the
  anchor is carried to the next frame. Where the offset handed lies beyond the bounds egui
  keeps from the frame before (the list grew above the view), egui's springs past the ends
  are off for that frame (`KineticScrollStyle::rubber_band`, set on the same `Ui` and set
  back after), else egui would take it for a pull past the end and spring back; egui
  clamps it at the end of the frame to this frame's length. (iii) The length changes only
  by results measured, and while a button is held only below the view (the results below
  it take their places from the end the list had when it was pressed, never up into the
  view, to the frame of the release; other results lift that).
  Which results are in sight is decided once a frame, by one function (`in_sight`), in the
  screen's pixels: the clip rectangle's edges taken outward to whole pixels, below the pixel
  egui puts the top of the content on, widened by how far egui's own motion can take the
  view in the frame (`Motion::reach`); those are measured before the offset is handed (again
  until none is left unmeasured), and the same list is handed to the drawing, not reckoned
  there anew, so a result drawn that was not measured before the offset is impossible (a
  debug assertion).
  egui moving the view by itself (`Motion`, read from egui's stored scroll state, its target
  and bounds through `serde` as they are not public) comes in two kinds. Toward an offset
  (`Motion::aimed`): it springs back from past an end, or heads for an offset it was given
  (as when a click on a result's text puts the text's cursor in view: egui's label
  selection, before step 2.5 too); meanwhile the list hands no offset and measures nothing
  above the view, so that offset keeps its meaning, and a click while results are measured
  lands where it lands once all are. By a velocity only (coasting after a flick): the list
  keeps the anchor as at rest, a result above it measured moves the offset by its change,
  the velocity left alone. Anything that makes the rooms others — other results, another
  width, another zoom — is one event (`stop`, where `show` finds the rooms invalid): egui's
  motion ends (target and velocity cleared in the stored state) and the view is brought
  onto the anchor within the new list in the same frame, never blank. After each frame the anchor is taken from where egui left the view, with
  the rooms the frame was drawn with, so it is kept across other results by its note, and
  where its note is not among them taken from the offset. Results are measured 32 a frame
  besides, nearest the view first, in frames asked of egui until all are, not while a
  button is held. The first and last results and those next to the one with the keyboard's
  focus are measured before and drawn, so Tab and Shift+Tab reach what they reached; a
  result's ids come from its path (`UiBuilder::scope_id`), so a click while results move is
  its row's.
- **2.6 Unlinked mentions** (`read::Mentions`): kept per note and name; another note whose
  revision changed is searched again (only it), the note shown never (its own text does not
  count); which of them already link to it is filtered anew only when the links change
  (`made_of(LINKS)`: an alias, a link typed).
- **Guards** (`frame_counts.rs`): a keystroke with Search and Backlinks open 0 vault scans,
  1 note searched (was 2 scans); queries `a`, `ap`, `app`, `ap`, `pear` on the thread: 1
  search each, begun in its frame, 0 at rest; 300 results at rest: 15–36 drawn a frame (was
  300). Behaviour: `review_tests/search_panel.rs` (*Searching…* on a thread, the field and
  focus kept; edits made while searching are in the result; the result follows an edit, a
  save, a rename, a trash, files made and changed outside with a rescan, a reread, another
  query and another vault, in the frame and on a thread; a click on a result scrolled to
  opens it; what a thread found drawn in the frames egui is asked for, no other run; a note
  of 256 KiB and more edited three times: 0 vault scans, the others as they were, the note
  *Searching…*, then its lines; six such notes waiting after a reread, one edited three
  times: one note searched for each edit, the search of the others kept),
  `search::tests` (texts compared where the painter puts them, on whole pixels; every frame
  of every list test has a result, or that there is none, in sight; results in sight drawn
  where drawing all draws them (`whole_from`: each found by drawing it as before 2.5, in
  its room up to whole pixels), at four widths and zooms and six offsets; Tab, Shift+Tab and Enter open what
  they opened; 3,400 results at 120 % and 150 % come to rest in the frames asked for, also
  at the end; the width changed at offset 300,000: at most 32 + 30 results laid out a frame,
  the text at the top of the view where it was, also once all are measured; a thumb dragged
  and held still: what is in sight and the length do not change, nor after the release; at
  100, 120 and 150 %, the top of the list unmoved while measured, the thumb dragged to the
  bottom before all are measured and let go of: the last result in sight, nothing moves in
  the frames asked for after; another query far down with the same results: the same text
  at the same place from the first frame, one without the anchor's note never blank; the
  edge of the panel dragged by 0.7 points a frame with a button held, then a zoom: the result
  at the top stays, no result laid out at a width other than reckoned; at 120 % with 400
  notes: `note 22` to `note 2`, `Note 22` in its place in every frame; far down, a button
  held and a query finding one note done meanwhile: the note in sight from its frame on; 15
  trackpad deltas past the end and let go of: the end where a list drawn whole puts it in
  every frame, held past the end, sprung back to the bottom; a click on the title at the
  top far down while measuring (as before 2.5, egui moves it a few points to put the text's
  cursor in view): in sight in every frame, landing where the click at rest lands; other
  results three frames into a spring back at the bottom (`appl`, `note 2`): in sight in
  every frame; other results while egui heads for the click's offset: the title stays where
  it is from that frame on; the panel's edge dragged inward while springing back at 100 and
  120 %: a result in sight in every frame, at rest where a list drawn whole puts it; a
  touch flick upward through results not measured (`appl` → `apple` far down in 800 notes,
  the frame after): a text mid-view moves no more from frame to frame than in the one
  before, beyond a pixel (the pointer drags no list: egui's `DragScroll::OnTouch`); the
  top of the view on the same pixels in every frame at 100,
  120 and 150 % after `appl` → `apple` and 260 → 256 points far down; a result's beginning
  exactly at the top of the view at 100, 120, 125 and 150 %, the panel's edge dragged
  inward 8 points at a time: the title at the top on the same pixel row in every frame
  asked for (at 125 % it was a result lower for a frame); and after each of
  these scenarios at rest, the top and the end painted where a list drawn whole puts them —
  at the end of 4,000 notes against the last 40 drawn whole, since a list of all drawn
  whole there is off by what egui's `f32` sums lose, points),
  core `vault::search::tests` (a needle finds what the lowered text contains, with K,
  Kelvin, İ, Σ/σ/ς, ß, ﬃ, Å; an ASCII query in steps of at most three times the text's
  bytes), `vault::tests::a_kept_search_is_brought_up_to_date_note_by_note` (a note over the
  limit waits; a result for a text edited since not taken),
  `a_search_is_not_taken_for_another_vault_of_the_same_folder`,
  `unlinked_mentions_are_searched_again_only_in_other_notes_that_changed`.
- **Measured** (the machine of "Measured again"; one run before, one after; the machine some
  12 % slower in the run after: Live at rest 6.0 → 6.8 ms): a letter of the query 203 (263)
  → 10.2 (12.5) ms, the frame the result comes in 10.6, the frames after 9.6; Search open at
  rest 27.2 → 7.0 (the note alone 7.3), typing in the note with it 38.4 → 8.9 (Live typing
  8.6); Hub with Backlinks typing 8.2 → 7.3, at rest 6.8 → 7.2. Off the window's thread: the
  copy of the texts 1.7 ms, the search 8.3 ms. After the review's fixes (one run, Live at
  rest 6.6): a letter 9.1 (12.6), the frame the result comes in 12.7, the frames after 9.1,
  Search at rest 6.8, typing in the note with it 8.8; the search on the thread 8.4 ms. After
  the second review's fixes (one run, the machine as before the change: Live at rest 6.0): a
  letter 8.5 (11.6), the frame the result comes in 10.1, the frames after 8.0, Search at
  rest 6.0 (the note alone 6.3), typing in the note with it 7.7 (Live typing 7.6); Hub with
  Backlinks typing 6.7; the search on the thread 8.1 ms. After the third (one run, the
  machine slower: Live at rest 6.6, the note alone 7.2): a letter 9.9 (12.0), the frame the
  result comes in 13.1, the frames after 9.4, Search at rest 6.8, typing in the note with it
  9.0 (Live typing 8.5); Hub with Backlinks typing 7.2; the search on the thread 8.6 ms.
  After the fourth (one run, Live at rest 6.7, the note alone 7.3): a letter 11.5 (12.9),
  the frame the result comes in 13.2, the frames after 9.5, Search at rest 7.0, typing in
  the note with it 9.1 (Live typing 8.5); Hub with Backlinks typing 7.2; the search on the
  thread 8.5 ms. After the fifth (one run, the machine as before the change: Live at rest
  6.0, the note alone 6.3): a letter 7.8 (11.5), the frame the result comes in 12.2, the
  frames after 8.1, Search at rest 6.0, typing in the note with it 7.7 (Live typing 7.6);
  Hub with Backlinks typing 6.8; the search on the thread 8.2 ms. After the sixth (one run,
  Live at rest 6.0): a letter 8.0 (11.6), the frame the result comes in 12.1, the frames
  after 8.0, Search at rest 6.0, typing in the note with it 7.7 (Live typing 7.6); Hub with
  Backlinks typing 6.8; the search on the thread 8.2 ms.

Left: the first search of a large vault copies its texts in the frame (1.7 ms here), a
reread the texts of the notes searched on the thread. Results not measured yet take a guess,
which only the scroll bar shows, until they are (32 a frame: some 100 frames for 3,400
results); a change of the width or zoom measures them all anew so. A frame sums the rooms
of all results (additions, no layout). Where the list ends above the bottom of the view, the
view follows the end, not the anchor (as egui would). What a held button keeps out of the
list's length below the view is given back when it is let go of. While egui springs back
or heads for an offset, a result not measured that comes into sight at the top is measured
as it comes (what is below it in sight moves by its change then); coasting is corrected as
at rest. A note that waits to be searched takes the room
of one line, and its lines when they come (the results below it move then, as on any edit
of a note found). Switching notes with Backlinks open still searches the vault for the new
note's mentions in the frame (once). The terminal searches anew in its loop after each
change (TUIGAP.md).

#### Built (2.7, 2.8)

- **2.7 Tags** (`Vault::tags`, `tag_names`): counted once, with the names they complete to,
  in one pass, kept in the vault (`tags_cache`) by `made_of(TAGS)`. `Note::reparse` says
  whether a note's tags changed (as written, in their order; `[bool; 4]`). An edit or reload
  that changes them bumps `TAGS` (`reshaped`), and so does every scan (`changed_all`: a
  rename, move, trash, rescan, reread). Typing in a body counts nothing. `tags()` returns
  `Rc<BTreeMap>`; the GUI, the terminal, the scripts and the iPhone app read it as before;
  `tag_names()` stays `Vec<String>` (cloned from what is kept, asked only where a tag is
  typed); no exported signature of the iPhone app changed.
- **2.8 Linking lines** (`Vault::link_lines`, `read::Kept`): for each of the 8 notes last
  asked for (`KEEP_TARGETS`, the one asked for last first: the sidebar and "Backlinks in
  document" in each pane), per linking note, the text it was found in (`Note::rev`) and the
  places of its lines in that text; a note asked for with the same text gets its lines
  sliced from those places, with no search. Found again: a linking note whose text changed
  (that note alone); all of them where a link may mean another file now
  (`made_of(ALIASES)`: an alias, any scan); a ninth note asked for lets go of the oldest.
  Same signature; the terminal and the iPhone app gain the same.
- **Guards** (`frame_counts.rs`): Tags open at rest 0 vault scans (was 1 a frame); a
  keystroke in a body 0, one that writes a tag 1; Backlinks open at rest 0 link lines (was
  one per linking note a frame); an edit of one linking note 1. Behaviour:
  `review_tests/tags_and_link_lines.rs` (the Tags panel and the tag names, and the lines of
  the Backlinks panel with "Backlinks in document" on, as counted or found anew after every
  change: a tag added, taken away, written in another case, one of the properties, a save, a
  rename, a move, a trash, files made and changed outside with a rescan, a reread, another
  vault; for the lines also an edit of a linking note and of the note shown, an alias by
  which an unchanged note links); core
  `vault::tests::link_lines_are_kept_per_text_for_the_notes_last_asked_for` (found once per
  text, again for the note edited alone, for all after an alias, let go of past 8 notes).
- **Measured** (macOS, M5 Max; one run before, one after): the reference note with Tags at
  rest 8.3 → 5.9 ms (5.7 without the panel); Hub (1,000 backlinks) with Backlinks at rest
  6.7 → 1.0, typing 6.9 → 1.15.

Left: the first frame after the tags of a note changed counts the tags over all notes in
the frame. More than 8 notes shown with their backlinks at once find their lines every
frame, as before. A note that no longer links keeps its kept lines until the next alias
change or scan (bounded by the notes). Every scan drops both, as it drops all the vault
keeps (`changed_all`), also one that finds nothing changed — a folder that cannot be listed
is scanned again every 5 s: 3–6 ms after a scan of 100 ms and more in the frame; to be set
right with the scan itself (step 4.1).

### 3. The note view: one layout per paragraph, then draw only what is visible (A1, A2, A6)

The riskiest piece. The review of the first design found that blocks cannot be measured
by rendering them invisibly: that still shapes all text, starts picture and embed loads,
runs bases, and egui's sizing pass changes alignment and so the heights. Measuring must be
a function of its own that gives exactly the height drawing will use. For text that is
only possible if both use the same single layout. Hence three parts, in this order.

#### 3.1 One layout job per paragraph

`inline_styled` (`src/md.rs:552-770`) builds one `LayoutJob` for the whole paragraph, with
a section per span, and paints one galley.

- Bold, italic, code, highlight, tag and find marks are text formats of the sections.
- Clicks and hover go by the position in the galley: wiki links, URLs, tags and footnotes
  are found by the section under the pointer; hover underline, hover preview and the
  pointing-hand cursor follow from the same lookup.
- The live preview's mapping from a click to the Markdown source (`HITS`, `hit_at`) reads
  the section's place in the source directly, which replaces the per-label bookkeeping.
- Behaviour must be identical (R7): the existing tests on clicks and wrapping
  (`a_click_is_where_its_text_is_written`, `long_lines_wrap`, the review tests on links
  and titles) pin it, and are extended before the change where they have gaps.

This alone makes drawing and reshaping a paragraph several times cheaper, visible or not.

##### Built (3.1)

- **One layout job per paragraph** (`md::para`, `inline_styled`): the inline Markdown of a
  paragraph is one `LayoutJob`, a section of its own per span and per find match (the
  `RichText` each label had, `append_to`), laid out as a label in a wrapping row lays it out
  (`first_row_min_height = interact_size.y`, the wrap width), and painted as one galley
  (selectable in the reading view). Text with no span lays out nothing, as no label was
  there. `para` takes no `Ui`: 3.2 measures with it. Links, tags and footnote marks are each
  a widget on the rows of the galley they are on (`rows_of`), with an id of the part and its
  row within the part, so clicks, the hand, hover line, previews, tooltips, Tab focus (kept
  across a reflow) and Enter are as they were; a web link for the browser is done as
  `egui::Hyperlink` does. Where each part is among the glyphs (`glyphs_of`): as its
  characters, but where egui 0.37 lays out more glyphs than characters (a right-to-left run
  gets a glyph of no width for each character but one), counted by laying out each section
  alone. Live's `Hit` holds the glyphs of its part; a web link for the browser is no place
  in the Markdown, as before.
- **Drawn differently:** glyphs up to 1 px sideways (label rects were rounded); inline code
  or a footnote mark at the start of a row centred in it (2–4 px lower); a `%%comment%%` in
  a paragraph, or two find matches touching, no longer draw the rest of the row over its
  start (an empty label sent the row back to its left); a word with a format boundary inside
  it (`pre**processing**`) is no longer broken at the boundary when it wraps: the whole word
  goes to the next row; copy gives the paragraph as shown (no space or line break between
  labels); in the reading view a double-click selects the whole word across a format
  boundary, a triple-click the whole paragraph, not the span; an empty numbered item at size
  13 is a quarter of a point higher.
- **Guards:** `md::tests` `a_click_on_a_span_does_what_its_kind_does`,
  `pointing_at_a_span_shows_where_it_leads`,
  `links_are_reached_with_tab_and_followed_with_enter`,
  `a_focused_link_keeps_the_focus_when_it_wraps_to_another_row`,
  `links_after_text_from_right_to_left_are_where_they_are_drawn`,
  `inline_text_without_spans_takes_no_row`,
  `a_paragraph_is_selected_and_copied_as_it_is_shown`, `the_matches_of_find_are_marked`,
  `a_click_is_where_its_text_is_written` (extended);
  `agent::tests::the_links_of_an_answer_are_followed`;
  `links_and_titles::a_link_and_the_text_on_the_wrapped_row_of_a_list_item_answer_a_click`.
  Tests find a span in a paragraph with `md::painted` (by glyphs).
- **Measured** (macOS, M5 Max; one run before, one after, the machine faster than at its
  baseline): reference note, Live at rest 3.3 → 2.9 ms, typing 4.4 → 3.8, drag with the
  width following 27.5 → 22.6, first frame 69 → 65; reading view at rest 3.5 → 2.8; plain
  note, Live first frame 24 → 20, drag 22.4 → 19.2.

Left: during a drag every glyph is still reshaped at the new width: 15–30 %, not the several
times expected; step 3.3 culls. In Live a click on a web link for the browser also opens the
editor before it, as before. Right-to-left text is drawn and selected as egui 0.37 lays it
out (reversed, with its extra glyphs): a selection after such a run in the same galley
copies text some characters off (egui takes glyphs for characters) — before only within one
span, now within the paragraph. For 3.2: text with no span has no job to measure; its room
is that of an empty wrapping row.

#### 3.2 A height for every block without drawing it

- **Text blocks** (paragraph, heading, list item, quote, callout, code, footnote, table
  cells): the height of the same layout job drawing uses, plus the block's fixed spacing.
  No `Ui`, no widgets, no side effects.
- **Blocks with content of their own** (pictures, SVG, Mermaid, embedded notes, bases,
  documents, media): a size known without loading — picture dimensions read from the file
  header by the worker that lists them, the cached Mermaid layout, the fixed height an
  embed already has — and nothing is loaded while the block is off screen.
- A test draws each kind of block and compares the drawn height with the measured one, so
  the two cannot drift apart.

##### Built (3.2)

- **A room for every block, without drawing it** (`md::measure`). `Gauge::blocks` (reading
  view) and `Gauge::live` (a Live block in its scope) give each top-level block a `Room`: a
  property of the block, the column's width, the style and the scale alone, never of where
  the block lies or where drawing ended. The measure uses the layout jobs, frames, gaps and
  widths drawing uses (`para`, the labels, `frame`, `gaps`, `item_indent`, `mark_room`,
  `column_width`, `picture_room`, `files::embed_frame`, `media::audio_frame`/`pdf_frame`,
  `mermaid::room`, `LIVE_GAP`) and egui 0.37's rules for placing widgets (`Col`, `Row`, the
  Grid: a table's rows as the grid places them, each row's cells centred in the height down
  to the lowest cell drawn so far). No `Ui`; nothing is loaded or started.
- **What a Room promises:** drawn from the top of a column (0, on egui's 1/32-point grid),
  the block moves the column's cursor by exactly `points`; `px` is `points` taken up to
  whole physical pixels at the scale measured (`search::pixels`). Drawn anywhere else (far
  down, scrolled above the top, off the grid), it may take up to `bound() = (places + 1)/32`
  point more or less: `places` counts the places in the block where egui rounds a size that
  is off the grid (there `f32` can round the sum otherwise than at 0, ties go away from
  zero, and the block may begin off the grid). The bounds at a scale of 2.2: a paragraph of
  25 rows 0.6 points, a callout of 60 lines or a list of 60 items as one Live block 1.9, a
  table of 60 rows 9.4; the largest difference seen anywhere is 1/32 point. A measure that
  followed egui's rounding at the block's own place was built and taken out again: a room
  that changes with the place changes with every frame of scrolling.
- **For 3.3:** a block is drawn from the top of its room and may end up to its bound short
  of its room's end or past it, into the gap that follows: do not clip a block to its room,
  do not read back where drawing ended, place each next block at the sum of the rooms before
  it. `own_content` numbers an embed by looking at every line above it (quadratic in a note
  of many embeds; in debug builds only today): to be counted once per note before release
  builds measure. Kept rooms are recorded in debug builds only so far.
- **Widths:** a block is measured at the width of the room it is drawn in (`md::block_room`,
  whose edges egui takes to its grid). A table's columns are an even share floored to the
  grid (`column_width`). Each line or cell is drawn at the width its container gives,
  whatever an earlier one drew wider by: each top-level block, each callout line and title,
  each property row and the properties' title, a code block's language label and an embedded
  note's title in a `Ui` of its own (`unwidened`); each table cell held to its column's
  width (`set_max_width`). What overflows is drawn as before, not clipped. Quotes, list
  items, footnotes, headings, math, rules and charts are one item each and inherit nothing.
- **Where each kind's room comes from:** pictures from their file's header
  (`files::picture_size`, read on the pool, EXIF turned; one value per pass); charts from
  their kept or freshly made layout; embedded notes measured through. `sure = false` for
  bases, PDFs, sounds, workbooks, documents, text files, and pictures whose header is not
  read yet: the room they last took (`ROOMS`, by scroll area — `place_of` —, note, embed,
  and which of the note's identical embed lines it is; bounded at 64 besides those drawn in
  the last two passes of their own window, `seen::Seen`), else the room they take while they
  wait.
- **Drawn differently:** a block wider than the column (a sound's player, a PDF's controls,
  a long name) no longer widens the column for what follows, which wraps at the pane's
  width; it answers clicks over all it drew (`render` returns that rect, Live's hit tests
  use it; not so inside an embedded note). Table cells wrap at their column's width in the
  frame of a resize (not at the width of the frame before), and cells and callout lines
  below one that overflowed no longer wrap wider. A picture whose header is known takes that
  room while egui loads it (A6, once the header is read), its height floored to the grid,
  its texture painted in its own proportions, never stretched; one that cannot be loaded
  shows ⚠ with the message on hover. A picture changed on disk is let go of with each
  frame's texture too (`files::forget_picture`: an animated picture replaced was shown
  stale).
- **Guards** (`md::measure::tests`): `every_kind_of_block_keeps_to_its_room` (every kind;
  both modes; widths 700/260/150; zoom 1/1.1/1.25; text sizes 14, 13.7, 31.89; light and
  dark; folded and unfolded; a find marked: exact at the top, within the bound at 40,000,
  40,000.12, −40,000 and across 32,768, after blocks of uncertain height),
  `a_long_block_keeps_to_its_room_anywhere`, `a_slide_off_the_grid_keeps_to_its_rooms`,
  `a_table_cell_wraps_as_it_is_measured`,
  `a_table_row_below_a_tall_one_is_measured_as_the_grid_places_it`,
  `a_line_drawn_wider_does_not_widen_the_lines_after_it`,
  `a_picture_shown_twice_has_one_size_in_a_pass`,
  `a_block_wider_than_the_column_does_not_widen_it`,
  `a_block_drawn_wider_than_the_column_answers_there`,
  `the_same_embed_twice_keeps_a_room_for_each`, `the_room_of_a_base_is_kept_for_its_note`,
  `the_rooms_kept_are_bounded` (two windows),
  `a_replaced_picture_is_shown_anew_in_its_own_proportions`,
  `a_block_with_content_of_its_own_is_measured_as_it_waits_for_it`. In debug builds every
  note drawn checks each block against its room (`measure::check`, `drawn_live`); release
  builds compile all of it out.
- **Measured** (macOS, M5 Max; the machine varies by some 10 % between runs; the commit
  before and the change back to back, two runs each): reference note, Live at rest 3.5–3.6 →
  3.6–3.7 ms, typing 4.9–5.2 → 5.1, drag with the width following 26–29 → 27–28, first frame
  72–74 → 72–73; reading view at rest 3.6–3.7 → 3.7–3.8: no change. Measuring every block of
  the reference note at 700 points: 63 ms with nothing laid out before, 1.4 ms with egui's
  galleys kept.

Left: on the first frame a picture whose header is not read yet takes egui's room for a
picture loading (reading headers ahead is 3.3's). The rooms of a sound and a PDF while they
wait are not tested, nor a base's in a vault large enough to compute it on the pool. In a
table a later tall cell begins half-way down its row and pushes the next row lower (egui's
grid centres; so before this plan too): cells aligned to the top of their row would look
better there but change every table whose cells differ in height; not done. The bound of a
long table is loose (9 points for 60 rows at a fractional scale).

#### 3.3 Draw only what is visible

Each top-level block takes its measured height; one outside the visible area (plus a
margin) is not drawn. During a resize the visible blocks reflow live at the real width
(R4); only they are laid out.

- **Live preview:** cull in the per-block loop (`src/main.rs:2434`). The loop needs each
  block's rectangle for paging, drag-selection growth and press tracking; the reserved
  room supplies it.
- **Reading mode:** cull inside `md::render` at `rx.depth == 0` only.
- **Heights:** kept per scroll area (pane or window), not per note, keyed by block
  content, fold state, width, font size and theme.
- **Bringing heights up to date** (R3, R6):
  - Opening a note: what is visible is measured and drawn in the first frame; the rest is
    measured in the following frames within a few milliseconds each, nearest first. The
    view is at the top, so nothing above it can shift; the scrollbar thumb settles within
    those frames. A note is never measured whole in one frame.
  - A width, font-size or theme change: the visible blocks are measured in that frame.
    The others follow once the width has stood still for a frame (re-measuring during a
    continuous drag would be work thrown away), again within a budget per frame.
  - Not while the user drags the scrollbar thumb: the content height must not change under
    the pointer.
- **Keeping the text still:** the first visible block is the anchor. When heights above it
  change, the scroll offset is corrected *before* the scroll area is entered in that
  frame — egui fixes the content position from the stored offset on entry
  (`egui-0.37.0/src/containers/scroll_area.rs`, `begin`), and a scroll request made inside
  is applied a frame late and animated, which would show as a jump.
- **Pictures** (A6): with the size known from 3.2, a picture has its room from the first
  frame, so nothing below it moves when it arrives.
- **Embeds read on a worker** (step 1): one that arrives above the anchor with a height other
  than its room is a height change above it, corrected the same way.

Guards (R7):

| Risk | Guard |
|---|---|
| Folds break when the folded heading is culled | Apply the fold (`hidden_to`) before the cull check (`src/md.rs:884-886`) |
| Outline or find jumps to a block whose surroundings are not measured yet | The target is drawn at its place in the view and becomes the anchor; blocks above settle behind it without moving it |
| The block being edited scrolls off-screen and loses focus | Never cull the block the editor covers (`src/main.rs:2436`) |
| Typing changes the height of the edited block | It is drawn every frame, so its height is always the real one |
| Unfolding a large section | What becomes visible is measured in that frame; the rest lies below the view and settles there |
| Checkboxes and embeds lose state as blocks above are culled | A stable id for every top-level block (`ui.push_id` by line) |
| Split panes on one note | Heights per scroll area; pinned by `live_panes_on_one_note_each_select_and_type_in_their_own_block` |
| Keyboard paging and selection across culled blocks | The reserved rectangles stand in for the drawn ones; covered by tests before the change |

##### Built (3.3, reading view)

- **One engine for long lists** (`src/sight.rs`), shared by the search results (`search::List`) and the reading view (`md::rows`):
  - Rows take rooms in whole pixels.
  - An anchor (row, pixels into it) is kept from frame to frame.
  - What is in sight is decided before the scroll area is entered (`Sight::begin`), and the offset is handed to egui in that frame, never scrolled to a frame late.
  - egui's own motion is read from its stored state and ended (`stop`) where the rooms change under it.
  - The length is held while a button is held, so the thumb stays under the pointer.
  - The rubber band is off while the length lags.
- **What is drawn:**
  - The rows in sight, each from the top of its room and never clipped to it; the others are passed over in their room.
  - Besides those, rows drawn out of sight: the block with the keyboard focus (found by the band of the view its room covers); on Tab or an arrow key, the first and last that may take focus and those either side of the focused one.
  - After the rows, the column skips the ids the blocks not drawn would have used, so everything below keeps the ids it had when every block was drawn.
  - A block with content still to come (a PDF, a base) is drawn as tall as the column allows; where it takes another room, the frame is drawn again with that room before it is shown.
- **What is above and below the rows** (title and properties; backlinks and the bottom margin) is counted as the frame before drew it.
  - Where it is drawn at another height (the first frame, properties edited, backlinks arriving), the frame is drawn again at once with the new heights, and a jump target is asked for again.
  - In the first frame, an anchor taken from egui's offset is placed again once the real head is known.
  - egui is allowed three passes a frame (`sight::PASSES`, set where the context is made): one for a wrong head or foot, one for a block that took another room in that pass.
- **The end:**
  - The view follows the end of the content only where the user put it there (scrolled, the End key, the thumb at the bottom).
  - A jump the end holds back keeps its anchor and comes to its block once there is room (a picture arriving below a heading jumped to). A jump is an event, not a state. It ends when the user moves the view, or once the view has come to rest for it: drawn with nothing in sight still to come (no picture's header, file, base or PDF waited for, `loads::wait`) and no room other than it took. From then on the anchor is what is at the top of the view (in the head, the offset), whether or not the end held the jump back. So a note growing above or below afterwards does not carry the view to the old target, and a list narrowed to fit and broadened again shows what was at the top.
- **Rooms** (`md::rows::Kept`, per scroll area, the last 32 kept):
  - Kept by what a block is: its lines, whether it is folded, the text of an embedded note; for blocks with content of their own, also which of the identical lines above it it is.
  - Rooms also depend on the width, zoom, text size, theme and find's query.
  - A room also depends on the files its block looked up while measured, those inside embedded notes too (`measure::Dep`: the name, the file it found or none, how many times that file had changed; each kept once). Where a file changed on disk (`files::forget`, per file) or the vault was read again (a file may have come or gone), only the rooms whose files are no longer as recorded are dropped. Saving an unrelated note drops nothing.
  - Rooms that are not sure are measured again each frame. An embedded note keeps what each of its blocks took, and its files, so only blocks not sure are measured again while those files stay as they were (`measure::NOTES`, at most 256 notes kept).
  - Measuring ahead also keeps the viewers of embedded files alive while the note is shown, those inside embedded notes too.
  - While a button is held (the thumb, a sidebar drag), the rule is `search::List`'s:
    - The length stays frozen.
    - Rooms are not dropped or measured again for reasons outside the view's geometry (a file changed, a room not sure); that happens once the button is released.
    - A new width, zoom, text size or theme applies at once: the blocks in sight are measured at the frame's width.
  - When another vault opens, the reading view's rooms and the embedded notes' measures are dropped, since they are kept by relative paths. Picture sizes are kept by absolute path. The rooms of blocks with content of their own (`ROOMS`) stay: each is only a guess, not sure, until its block is drawn.
- **Measuring:**
  - The anchor first.
  - Then the rows in sight, one at a time from the top, since one measured may push the rest out of sight.
  - Then the rows nearest the anchor, for 3 ms a frame across all of egui's passes (30 ms in a debug build, which lays out about ten times slower), at least one row a frame however slow the machine is, in frames asked of egui until all are measured; not while a button is held or egui is moving the view.
  - In tests the budget is a count of rows instead (`sight::ROWS`, 100 a frame, a test may set it), so how many frames a test takes does not depend on the machine's load.
  - A note is never measured whole in one frame.
- **The place across modes and edits:**
  - Where the view begins in the title or properties (at the top, as a note opens), a mode switch keeps the offset, as does a change of the rows below (text typed at the top in another pane); both modes draw the head alike.
  - Where it begins in the blocks, the other mode opens on the top of the block it began in (the modes draw blocks at different heights, so no place inside one is the same in both). Live records it, the block being edited included; blank lines are passed over.
  - Live, coming from the reading view, is drawn again in the switch's frame with the scroll not animated, so it is on the block from frame 0.
  - Across edits, the view stays on its block.
  - Each block has an identity carried over all blocks of the note, those a fold hides included (`rows::carried`):
    - blocks before and after what changed keep theirs;
    - in what changed, the n-th block with given lines takes the n-th such identity (two identical blocks that swap places keep their state in order of position);
    - another block takes the identity of the one that stood where it stands (the block edited), if no other took it;
    - otherwise it gets a new one.
  - egui's ids of a block's widgets (folds, checkboxes, an embed's scroll, a PDF's place) hang on that identity, so they survive lines inserted above and a section folded and opened again.
- **Jumps:**
  - A jump (outline, link, find) puts the block at the top of the view from the first frame, below the properties, without animation. Near the end it stops where the content ends, as HEAD's `scroll_to_rect` did.
  - The jump's target is kept only until the view has come to rest for it (see "The end").
  - A target in the properties (a find match there) brings the head into view at offset 0. HEAD did not scroll for it at all.
- **Guards** (`extras::review_tests::reading_view`, plus the 3.3 guards in `frame_counts`):
  - places as with every block drawn; still while measured; jumps far down, near the end and into a note never drawn, all from frame 0;
  - `a_note_opens_at_its_title`, `a_jump_to_the_last_heading_counts_what_is_below`, `a_match_in_the_properties_shows_the_head`;
  - `a_mode_switch_keeps_the_head_and_the_end` (both directions; top, properties, blocks, end; from frame 0), `another_mode_opens_on_the_block_at_the_top`, `the_block_edited_gives_its_place`, `text_typed_above_keeps_a_view_in_the_head`;
  - `a_picture_coming_below_a_jump_keeps_the_heading`, `a_picture_coming_at_the_end_keeps_the_view_at_the_end`;
  - `a_jump_at_rest_ends`, `a_jump_at_rest_ends_below_a_pdf_or_a_base`, `a_jump_held_back_by_the_end_stays_when_the_note_grows` (two panes, the note grown by typing in the other);
  - `a_picture_replaced_or_made_later_takes_its_room`, `a_picture_made_later_in_an_embedded_note_takes_its_room`, `a_file_changed_under_a_held_thumb_moves_nothing`, `another_vault_measures_its_own_files`;
  - `a_width_dragged_with_a_button_held_reflows_what_is_in_sight` (frame by frame against a full draw);
  - `an_embed_keeps_its_state_when_lines_come_above` (and across fold and unfold), `an_embed_out_of_sight_keeps_what_was_set`;
  - width and zoom, fold and change, picture above, identical blocks, a base that arrives, a PDF at its height;
  - the fold arrow keeping focus, Tab through backlinks, selection, split panes, a note opened again;
  - nothing measured at rest (`a_note_of_many_embeds_at_rest_measures_nothing`, and `an_embed_with_content_to_come_measures_nothing_at_rest`, whose files looked up after 500 frames equal those after 5);
  - `no_frame_measures_the_whole_note` (with a budget of one row: a frame measures what is in sight and one more, across its passes);
  - in `search::tests`: fewer than 400 of 4000 results laid out a frame after a width change; `a_query_narrowed_to_fit_then_broadened_keeps_the_result_at_the_top`.
  - Debug builds check every sure room against what drawing took.
- **Measured** (macOS, M5 Max, release, one run, median ms; HEAD → now):
  - Reading view at rest 3.74 → 0.60.
  - Scrolling 3.68 → 0.66.
  - Sidebar drag 28.96 → 2.22; far down 29.36 → 2.19 (the blocks in sight are measured at each width during the drag).
  - Fast scroll at an unmeasured width 3.86 → 0.56.
  - Opening the reference note again (its rooms kept): first frame 28.66 → 1.58, then 0.76, 0.64, 0.60, 0.60, 0.57, 0.59, 0.58, 0.55, 0.58.
  - Search, the 10 frames after the result: 6.00 → 6.57 (the time budget).
  - Live: unchanged.

Left:
- The head and foot are counted from the frame before, at the cost of a pass drawn again where they change, not measured ahead.
- While a button is held, a block whose file changed is drawn over what follows it until release.
- A mode switch inside a block lands on that block's top.
- The time budget depends on the build (3 ms release, 30 ms debug).
- Only the reading-view test harness and the benchmark set three passes; the other test harnesses keep egui's two.

##### Built (3.3, Live Preview)

- **One engine, no copy.** Live Preview draws only the blocks in sight, on the engine of the reading view (`sight`, `md::rows`, `measure`): `md::rows::Note` is `Reading(&[Block])` or `Live(&Live)`.
- **Rows.** A row is one block of `notes_core::md::blocks` with the gap above it; its room is measured by `Gauge::live_row` and kept by content. Its widget ids hang on `rows::carried`, so the state of an embed survives lines coming above. Each pane keeps its own rooms (`App.live`, by viewport and pane), dropped when another vault opens.
- **Content of its own** is any row with a line containing `![`, or a base as the parser reads it, in both modes; pictures inside a paragraph count too. Two identical such rows each keep their room.
- **The block being edited** is always a near row and never culled. Its room is the height it was last drawn at; a change of that height (over `EDIT_SLACK`, 0.25 px) draws the frame again, so it always takes its real height. While a button holds the length, it is still drawn (in a child `Ui`, past the kept length), so it keeps the focus.
- **The editor opened out of sight:** more than two views away (Cmd+Up/Down) it is put at the top of the view at once, as a jump is, and the rows between are measured by the budget; closer, the rows between are measured first and it scrolls into view as before.
- **Jumps** land below the block's gap from frame 0 (`Ask.within`). Page Up/Down and a drag past the view use `Plan::room`, the room of any row, drawn or not. Folds are applied before the cull.
- **A property written in a frame** (a tag committed by the click into the body) moves what the blocks asked for in that frame (`StartEdit`, `ToggleTask`, `Fold`) by the lines the front matter grew by, in both modes.
- `Rx.scroll_line` and `Rx.top` are gone.
- **Guards:** `review_tests::live_view` (17 tests: the culled view and a draw-all view in lockstep through scrolling, jumps, typing, keys, an editor opened far down with limits on what a frame measures and draws, a drag with its selected text, folds, another width, split panes, embeds out of sight; a click that writes a tag; identical Markdown embeds and identical bases, both modes; the keys kept through a drag of the thumb; nothing measured at rest; no frame measures the whole note) and the Live case of `frame_counts::a_frame_lays_out_the_visible_blocks_only`.
- **Measured** (macOS, M5 Max, release, one run, median ms; HEAD → now): Live at rest 3.5 → 0.9; sidebar drag 27 → 2.8; typing 5.1 → 2.6; first frame of a plain note 22–24 → 17.8; a jump to a heading 14.2 in its first frame, then 0.9; the reference note opening in Live, first frame 63.8. Reading view unchanged.
- **Differences to before:** rooms are whole pixels, so a long note drifts up to 1 px a block; jumps, mode switches and the editor opened far away land at once, without the animation; a frame in which the editor changes height is drawn twice; in the frame a property is written the blocks are drawn from the text before.

Left:
- The first frame of opening a note is still over 16 ms (17.8 plain, 63.8 the reference note).
- Page Up/Down past a PDF never drawn pages by its loading room.
- In the frame the width changes, an editor opening within two views lands on guesses and is set right in later frames.
- The head and foot are counted from the frame before, as in the reading view.

### 4. Take the disk out of the tick (D1–D4)

The core is single-threaded and its vault is not shared with any thread, so this is a
design of its own, to be written before it is built. Its shape:

1. **Scanning on a worker** (D1). The worker walks, stats and reads; the UI thread takes
   over the finished result in one step and continues with it. Opening a vault shows that
   it is loading (R5). A rescan or reread from outside changes leaves the current state
   usable and replaces it when done; edits made meanwhile are kept, as the rescan keeps
   pending edits today.
2. **Writing on a worker** (D2): one writer with a queue, for notes, the tabs and
   settings, and the agent's session. The conflict guard (was the file changed by another
   program?) moves with the write; a conflict or an error comes back and is shown as it is
   now. Quitting waits for the queue. The settings lock is waited for on the worker.
3. **Rename and move on a worker** (D3), with the affected operation shown as running,
   and the notes it rewrites not editable until it is done.
4. **Pasted pictures, attachments, audio** (D4): encoded, copied and opened on a worker;
   the embed is inserted at once and shows that its file is being written. The recent
   menu does not stat paths on the UI thread.

What must not change (R7): the order in which edits reach the disk, that a file changed
elsewhere is never written over, that nothing is lost on quit or crash beyond what is lost
today, and that the TUI and iOS frontends of the same core keep working. The existing
tests on recovery, conflicts, quitting and git sync pin this.

#### Design

Written at commit `a018e28`, from the code; line numbers are of that commit. Revised after
two reviews. **Decided by the user:** opening a vault stays synchronous; pasting, attaching
and playing stay as they are; variant A below is built (no writer thread); the longer crash
window of the link rewrites is accepted; 4.1b is built only if 4.1a measures a real rescan
over 16 ms on macOS.

**Facts first.**

- *What runs on the UI thread.* `Core::tick` (`app.rs:546-578`) takes the watcher's reports
  (`write.rs:822-861`: one stat and one read per reported file), settles `Effect::Rescan` and
  `Effect::Reread` by a whole `Vault::refresh` (`app.rs:628-629`, `files.rs:136-163`: a flush,
  the walk `note.rs:262-373`, then a stat per tab, `lost`, and a stat and a read per open
  canvas or base, `check_open_docs` / `check_doc`, `write.rs:940-954`, `:1023-1030`),
  retries a folder that could not be listed every 5 s the same way (`app.rs:586-596`), and
  autosaves (`app.rs:551-553`). A save (`write.rs:581-662`) reads the file for the guard,
  writes it whole with `sync_all` (`fs.rs:248`; `F_FULLFSYNC` on macOS), stats it, and keeps
  a snapshot when one is due (`recover.rs:175`, its folder found by `vaults::kept_of`, which
  stats and may migrate, `vaults.rs:122-137`). Many commands flush everything synchronously:
  new, select and close tab (`app.rs:753-755`, `:826-836`), showing a tab (`place`, `:1384`),
  ticking a task (`files.rs:417-424`), a canvas let go after a drag (`src/panes.rs:1005-1007`).
  A rename (`files.rs:532-629`) flushes, moves, rescans, reads every closed canvas, and writes
  every relinked note in the same call (`:627`). Git's pull, merge and abort rescan from the
  tick (`notes-git/src/lib.rs:1733-1735`). Measured: open / rescan / reread 143 / 140–162 /
  139 ms on macOS (112 / 99 / 99 Linux; open 2.9–3.4 s on the Windows laptop); autosave 6 ms
  macOS, 1.8–2.6 Linux, 6–10 Windows; rename of Hub 10 s macOS, 1.2–1.6 s Linux, 11–22 s
  Windows; typing frame on macOS 2.6 ms after 3.3.
- *The 8,069 file calls of a rescan: the benchmark, not the scan.* The scan stats a note once
  (`note.rs:320-327`) and takes it unread when time and length are as before (`:330-334`),
  but remembers them only for a file older than 2 s when it was read (`:347-352`). The bench
  makes the vault and opens it within those 2 s (`perf_bench.rs:198`, `:227`), so its first
  rescan (`:481`) reads all 4,000 notes again: rescan and reread cost the same because they
  are the same there. That the Windows laptop counted 4,048 because it took longer than 2 s
  to make the vault is an inference, not checked. A true rescan is one stat a note, one a
  folder and one a file that is no note; it does not halve without a listing that carries the
  times (`getattrlistbulk`), not worth its platform code.
- *`changed_all` on a rescan that changed nothing* (`mod.rs:556`, `:671-675`) drops every
  cache made from the notes and reads the index of Bases from scratch: the 28–81 ms of the
  first frame after a rescan.
- *The rename's 10 s on macOS* is 1,000 saves of about 10 ms; that it is the `F_FULLFSYNC`
  of the note and of its snapshot is plausible and not profiled. Profiling it is the first
  act of 4.3.

**Two ways to take the saves out; A decided.**

- *A. No writer (built).* Saves stay synchronous, as now. The one change is that a rename's
  or move's rewrites of Markdown links are not written in the command's frame but become
  pending edits, written a few per tick under a time budget after the user's own edits, and
  shown as running (4.3). Risk low: nothing runs off the UI thread. Gain: the rename's freeze
  (10 s macOS / 1.2–1.6 s Linux / 11–22 s Windows) becomes the frame of the move plus, while
  the links are written, frames that carry one save each (about 10 ms on macOS, so 12–13 ms
  frames for some 10–20 s; 1–2 ms on Linux). Cost against R1: autosave stays in a frame (6 ms
  on macOS; 9 ms with the frame, which comes 400 ms after the last key, under 16 ms), and so
  do the settings write and every save a command makes; on a slow or synced disk a save
  freezes for as long as the disk takes, as today.
- *B. A writer thread (not built).* Would keep every save out of the frame, at the price of
  an edit generation per path, a disk baseline advanced on publication, conflict answers and
  overflows ordered against outstanding writes, a two-class queue, and every data-safety
  suite run again with a real writer on each frontend's core thread. Revisit only if a vault
  on a slow or synced disk shows saves freezing.

**Exceptions to R1 after step 4** (each stays in the frame, by decision or by its price):

1. Opening a vault (user's decision): 143 ms macOS, 112 ms Linux; **2.9–3.4 s on the
   Windows laptop is outstanding**, to be measured again there after 4.1a.
2. Pasting a picture, attaching a file (with its rescan), the first Play of audio (user's
   decision): not measured (open question 4).
3. Every save (autosave, a command's, eframe's periodic save of edits and settings,
   the settings lock waited for up to 100 ms while the terminal app writes them).
4. Git's rescan after pull, merge and abort: the TUI, the iPhone app (no watcher) and the
   agent act on the operation's end at once (`notes-ios/src/git.rs:867-875`,
   `notes-agent/src/lib.rs:1991`); a pending state until a scan is taken over would have to
   be carried through all three. A pull is asked for and expected to take a moment.
5. The commands that read the lists right after changing them (new note, folder, canvas or
   base, extract, move, merge, trash, attach) keep their synchronous rescan.
6. The watcher's single reports: one stat and one read per reported file.

The agent's session (D2) goes to step 5, as the agent's own tick work.

**4.1a Scanning, no worker.**

- The bench: `reference::make` sets every file's time an hour back (`File::set_modified`);
  rows for a rescan that finds nothing and one that finds one note changed.
- A rescan that finds nothing changed bumps nothing: no note read anew, the same notes,
  files, folders, facts, unreadable and blind lists leave `data_gen`, `shape_gen`,
  `lists_gen` and `index_touched` as they were.
- A rescan whose lists are the same but which read notes anew goes per note. The comparison
  is of the file's bytes, not of the normalized text (`Note::take_file`, `note.rs:95-105`,
  `:117-145`): a note whose text, line ends and raw bytes are the same keeps its `Note`, its
  `rev` and its parse; one whose bytes differ only in line ends (LF → CRLF outside) keeps
  `rev` and parse and takes `raw`, `eol`, `stamp`, `facts` and readability from the new read;
  a metadata-only change takes `stamp` and `facts`; in both the row of Bases is `edited`
  (size and times are in it, `bases.rs:207-234`). Another text is `edited` and `reshaped` by
  what changed (the comparison of `Note::reparse`, factored out). A changed file that is no
  note is `file_changed`. Another list calls `changed_all` as now.
- A note kept by these rules still takes the stamp of the new read where that stamp may now
  be remembered (the file has passed its two seconds, `note.rs:347-352`), so a note read
  again because it was young is not read again at every later scan.
- Tests (core): nothing changed leaves `made_from` and every `made_of`; one body edited
  outside moves `made_from` and no `made_of`; LF → CRLF outside keeps `rev`, saves CRLF next;
  a touch moves the facts Bases show and nothing else; `tags_and_link_lines.rs` and
  `search_panel.rs` gain a rescan that finds nothing (0 scans, 0 link lines after); a young
  note read again with the same bytes after its two seconds is not read at the next scan; a
  folder that cannot be listed, scanned again several times, keeps its notes and bumps
  nothing, and its recovery reads it in once. Must stay
  green: `vault/tests.rs`, `vault/tests/eol.rs`, `src/watch.rs`, `bases_once.rs`.

Risk low. Gain: the first frame after a no-change rescan, or after a pull of a few notes, is
a frame at rest; the blind retry costs its stats alone; the real rescan is measured, which
decides 4.1b.

**4.3 Rename and move.** First, profile the rename of Hub on macOS (`samply` or Instruments
over the bench row): the share of `sync_all`, of the snapshots, of the rescan and of
relinking in memory. If the snapshots are most of it, say so before building: whether a
relink keeps a snapshot is the user's question, not this step's.

- `relocate` sets the relinked Markdown texts as now, puts their paths into `relinks` (a set;
  a path no longer in `dirty` counts for nothing), and ends with `save_typed_into` in place of
  its flush (`files.rs:627`): the canvases `recard` changed (`files.rs:606`) are handed over
  and written, and held canvases released, in the command as now; only the Markdown relinks
  wait.
- *A pure relink only replaces its file.* Saving a path in `relinks` uses `must_exist`, as an
  edit made by a command does (`write.rs:455-483`): where a sync client deleted or moved the
  note meanwhile, the relink is given up (the note goes back to what its file held, a rescan
  is asked) instead of making the file anew. A keystroke into the note (any `set_text` but
  `relocate`'s) takes it out of `relinks`: from then on it is the user's edit, with the
  recovery of a user's edit.
- *Two flushes.* `flush_into` (on disk now, relinks included, unchanged) stays everywhere it is
  and is the rule; `save_typed_into` (the same, leaving `relinks` to the budget) is used only
  at: the tick's autosave, `save_in_background`, `place`, new, select and close tab, the task,
  insert and template commands, the end of `relocate`, `refresh_into`'s first flush. Added
  full barriers (each a `flush_into` first), for everything that reads or changes the working
  tree on disk: `run_script_into` (`script.rs:111`) and the start of the agent's Python
  (`notes-agent/src/lib.rs:1902`); a script's rename or move, which writes its relinks before
  it returns (`notes-script/src/api.rs:1147-1177`); every git command and the agent's git
  tools, also those that only read (`git_status`, `git_diff`, `notes-agent/src/lib.rs:1511-1524`,
  `Command::GitDiff`'s refresh of open diff tabs, `app.rs:998`) and Abort Merge
  (`git.rs:2155-2168`). The GUI's canvas let go after a drag and the terminal's equivalent
  keep `Core::flush` (correct, only slower while links wait).
- *Eligibility.* `save_due` and `saves_waiting` (`write.rs:392-416`) count typed edits alone,
  so an overdue relink never makes every keystroke a save. Relinks are due by their own time
  in `dirty` (a failed one again in 5 s, one in a conflict never, as now). The tick, after the
  typed autosave: due relinks in path order, at least one, then while under 4 ms went on them
  in this tick; `WakeAfter(0)` while one is due, else `WakeAfter` its time.
- R5: `Core::relinks_waiting() -> usize`; the GUI's status bar and the terminal's status
  line say "Updating links… (n left)"; the iPhone app may show it.

Safety. Every relink is written by today's `save_into`, guard and all: another program
changing a relinked note meanwhile is a conflict, one removing or moving it gives the relink
up. Typed edits keep their window (400 ms, saved first). Relinks reach the disk within the
time they take (estimate 10–20 s macOS, about 2 s Linux) after the move: a crash then leaves
some notes relinked and some not, as a crash during today's freeze does, in a window 1.5–2×
as long (accepted). Quit, another vault, a commit, a script, any git command write all that
waits first.

Tests. In the same commit the synchronous assertions on relinked bytes
(`vault/tests/commands.rs:117-139`, `vault/tests/eol.rs:201-204`, `src/extras/review_tests.rs:71-89`)
become "in memory at once, the exact bytes on disk after the relinks are written"; the canvas
assertions (`review_tests/merge_and_move.rs:457`, `notes-tui/src/tests/cards.rs:91`) stay as
they are. New, with time controlled: a rename of a note linked from 100 notes returns with the
move done and the links right in the vault, on disk over the next ticks, a typed edit of
another note saved before them; continuous typing during an overdue backlog saves only at the
autosave's pace, also with a failed relink and one in a conflict; typing into a relinked note
keeps typing and link; another program changing one is a conflict; one deleted, or moved
away, by another program — before and after the watcher's rescan — is not made anew, while a
user's edit of such a note keeps today's recovery; a second rename, a trash, a merge, a commit,
`git_status` and a diff refresh, a script that `open()`s a referrer and `vault.write`s it in one
run, quit, another vault and reopening each find every relink on disk first; a failed relink
recovers on its retry. Must stay green: `merge_and_trash.rs`, `quitting.rs`, `git_sync.rs`,
the script and agent tests. Bench: rename of Hub, its frame and the frames while links are
written.

Not built unless measured: remapping the lists in memory in place of `relocate`'s rescan.

**4.1b The walk on a worker** — built only if 4.1a measures a true rescan over 16 ms on
macOS (decided); otherwise the tick's rescans and an overflow's reread stay in the frame, a
seventh exception. For the tick's `Rescan` and `Reread`
(the watcher, an overflow, the blind retry, a save that found its file moved away); git and
the commands keep theirs synchronous (exceptions 4, 5).

- The request (`Vault::scan_soon`): saves typed edits, clears the stamps for a reread, and
  starts a thread with a `ScanJob`: the folder, per note its stamp and `eol`, the open
  canvases and bases (`known` keys) and the tabs' files. The worker walks, reads the notes
  whose stamps differ, reads the open documents and asks `is_file` of them and of the tabs
  (so the take-over asks the disk for nothing; list membership is not `is_file`: a dangling
  link is listed, `note.rs:314-319`). Result over a channel, then `Core::wake`.
- One walk at a time; a request while one is out is remembered (`scan_again`, a reread
  winning) and begun after the take-over. A result is dropped where another scan began since
  (`scans`, counting the scans begun as `index_jobs` counts the readings of the index; a
  synchronous rescan or another vault increments it).
- The take-over (`Vault::take_scan`, first in the tick) begins as `refresh_into` begins:
  the frontend's open documents are handed over, so that an edit it still holds is pending
  before anything is judged gone; a document `busy` or `dirty` is never forgotten. Then the
  second half of today's `rescan` (`mod.rs:515-588`) and of `refresh_into`, with: a note the
  vault saved, reloaded or restatted while the walk ran (`touched`) keeps the vault's note and
  facts, and so does an open canvas, base or script saved or reloaded meanwhile (its
  `known` text, readability, facts and whether it is gone, `write.rs:1023-1057`,
  `:1069-1080`); a document or tab opened meanwhile is not judged by this walk; 4.1a's
  per-note rules. Both `lost` checks of `Effect::Rescanned` (`app.rs:630-637`,
  `src/watch.rs:379-392`) take the worker's answer of whether the file is there in place of a
  stat, and look at `dirty` and `Docs::busy` again before a tab goes.
- R5: `Core::scanning()`; GUI and terminal show "Reading the vault…" in the status line while
  it is true. Until the take-over the lists are those of the last scan.
- Worker failure: the walk does not catch a panic; the take-over finds the channel closed and
  panics on the UI thread, so the app ends as a panic of today's scan in the frame ends it
  (the terminal's process-wide hook gives the terminal back, `term.rs:103-113`). Quit,
  suspend, hangup: nothing waits for a walk, which writes nothing; its result is dropped.
- Tests: the switch is a field of `Core` (`scan_inline`), not thread-local, so it reaches
  the iPhone app's core thread; true in test builds by default. Run with it false as well:
  `src/watch.rs`, the rescan and blind-folder tests of `vault/tests.rs`, the terminal's
  `files` and `effects` tests, the `notes-ios` lifecycle tests, each waiting with
  `Core::wait_scan`. New: the frame that asks makes no stat or read of the walk; a note typed
  into, saved, or reloaded from outside during the walk keeps its state; a canvas being
  dragged whose file vanished during the walk is kept; a command's rescan during the walk
  drops it; another vault during it takes nothing of the old one; rescan then reread asked
  during one walk is one more walk, a reread.

Risk medium. Gain: rescans from outside and an overflow's reread leave the frame (100–150 ms
on the reference machines, more on a slow disk).

**4.4 The recent menu** (`main.rs:1298-1310`): no stat. A recent file of the open vault is
shown where the vault lists it (`Vault::holds`), one of another vault as the start found it
(`restore_into`). One removed during the run stays in the menu; picking it is a command,
which looks then (`src/main.rs:902-910`, `app.rs:1320-1339`) and shows the missing-file
message, for a file of the open vault, of another and of a nested one. Test: rebuilding the
menu counts no file stat, and picking a recent file deleted meanwhile shows the message. The incremental listing of an
attachment proposed before is dropped: a Markdown attachment, a new nested folder and an
older walk removing the entry each needed a rule; the rescan stays (exception 2).

**Order of building, and risk.** One commit each, the app working after each.

1. **4.1a** — low risk. Measures the real rescan; decides 4.1b.
2. **4.4** — low risk, small.
3. **4.3**, profiled first — low to medium risk (the barriers and eligibility above);
   the largest gain (the 10 s freeze).
4. **4.1b**, only if 4.1a measures a true rescan over 16 ms on macOS — medium risk.

**Not verifiable on a headless macOS machine:** that a status line and a result arriving while
idle repaint the real window (tests count `wake` calls, as `git_sync.rs` does); the feel of
frames while links are written; paste, attach and audio; slow or synced disks; the iPhone app
itself (the `notes-ios` crate's tests run on the host); the Windows open.

**Decisions for the user:** none left open; those taken are at the head of this section.

#### Built (4.1a)

The bench's vault is set an hour back (`reference::make`), and its rescan rows are split:
nothing changed, one note changed. A rescan compares bytes: a note with the same bytes, or
the same text with other line ends, keeps its `Note`, `rev` and parse, and takes `raw`,
`eol`, `stamp`, `facts` and readability from the new read. If the five lists (notes, files,
folders, unreadable, blind) are unchanged, only what changed is bumped: `edited` per note
whose bytes or facts changed, `reshaped` by `reparse`'s comparison, `file_changed` per file
whose facts changed. If a list changed, `changed_all` runs as before. A note kept this way
still takes the stamp it may now be remembered by. `reset_in` bumps all, so another vault
never shares the lists.

Guards: `vault/tests/rescan.rs` (nothing changed: 0 reads, 0 bumps, the same index and tree;
body, link, tag, heading and alias edits move exactly their counters; LF→CRLF keeps `rev`
and saves CRLF; a touch patches the Bases row only; a young note, then at rest; a folder
that cannot be listed, three times, then recovered (Unix only); made, removed and renamed
notes, each against a fresh open). Also a rescan that finds nothing in
`tags_and_link_lines.rs` and `search_panel.rs` (0 scans, 0 link lines). `eol.rs` now expects
0 parses where it expected 1.

Measured (macOS, release, 4,000 notes, one run): watcher rescan 99 ms / 8,069 file calls →
15.5 ms / 4,064 with nothing changed, 15.2 ms with one note changed; first frame after a
rescan 28–81 → 1.1 ms (nothing) / 9.2 ms (one note); full reread 99 → 63 ms.

Left: the real rescan is under the 16 ms line on macOS, but only just and from one run, so
4.1b is not built by the rule decided. The Windows open is still to be measured, and the
change was not compiled on Windows. A Base row of a note that cannot be read (not UTF-8),
written again outside with other such bytes, stays as it was after Force Reload.

#### Built (4.4)

The recent menu asks the disk nothing when it is rebuilt (`recent_items`): a file of the
open vault is listed where the vault lists it (`Vault::holds`), one of another or a nested
vault as the start found it (`restore_into`). One removed during the run stays listed;
picking it looks then (`menu_command`, `recent:`), before any switch of vault, and says
"File not found" without opening or switching anything — for the open vault, another one
and a nested one. No message for a missing file existed on this path (opening one gave an
empty tab, after switching to its vault), so the canvas card's "File not found" is reused;
it does not name the file. The check is in the window's menu command, not in `open_into`,
because it must come before the switch of vault, and other ways of opening a file that is
not there keep their behaviour. The terminal and the iPhone app have no recent files.

Guards: `open_boundaries.rs` — rebuilding counts 0 file calls (6 before for three entries);
a recent file removed meanwhile, in the open, another and a nested vault, shows the message
and opens nothing; an existing one opens as before.

Left: on a volume that ignores case, a file imported into an attachment folder whose
setting is spelled in another case than the folder is not listed (`holds` compares the
spelling).

#### Built (4.3)

Profile (macOS, `sample`, 1,000 referrers, 9.4 s): the final flush is 98.8 %. Note writes
are 50.9 % (their `F_FULLFSYNC` 37.2 %, metadata copy 7.7 %), snapshots 47.8 % (their
`F_FULLFSYNC` 42.0 %), rescan plus relinking in memory about 1.2 %. As assumed; the
snapshots are half, not most.

A rename or move sets the relinked Markdown texts in the vault and marks notes with no edit
pending as `relinks` (a `BTreeSet`, written in path order), then ends with `save_typed`:
canvases are still written and let go in the command. The tick saves typed edits first,
then due relinks: one at least, then up to about 4 ms (a count in tests,
`test_hooks::RELINKS_PER_TICK`). It wakes at once while one is due. `save_due` and
`saves_waiting` count typed edits only. A relink is saved with `must_exist`: one deleted or
moved away outside is given up, never re-created. A keystroke makes it the user's edit
again. A failed relink is retried after 5 s; one in conflict waits for its answer. Status:
"Updating links… (n left)" in the window's note status bar and in the terminal's status
line.

`save_typed` is used at: autosave, `save_in_background`, `place`, new/select/close tab,
task, insert and template, the end of `relocate`, the first flush of `refresh_into`, and in
the window and iPhone app for a canvas let go, a base saved, another pane focused, the last
tab of a pane closed. Full flushes as before everywhere else (move and a second rename,
merge, trash, quit, another vault, `Core::flush`, `run_script_into`, commit, share, export,
reveal, slides).

What reads the files finds every link written:
- **Git:** the git commands the user asks for that read the files write the links first,
  where any wait (`Core::relinks_first`): commit, merge, resolve, abort merge, fetch, push,
  pull, check, init, suggest, the chats, identity, sign in; the agent's git tools too.
  "Show changes of the current file" saves the note itself. Those a frontend issues while
  drawing (`GitLog`, `GitDiff`, `GitDiffKeep`) and those that read no file of the vault do
  not; an open diff or log is read again by itself only once no links wait.
- **Scripts and the agent's Python:** while a run exists (requested, starting, running or
  waiting: `script::Host::running`), a rename or move writes the links it rewrote at once,
  as before 4.3, because the run reads the files itself at any moment
  (`Core::relinks_now_into`). Links still waiting from before the run are written at the
  start of the runner (`Event::Spawned`), with every reply to it (`go_on`: answers to
  calls, a refused permission, errors sent back) and with the `ask` answer.

Guards: `app/tests/relinks.rs` (100 referrers, no write per referrer in the rename's call;
budget min 1 and max the count; typing during an overdue backlog with a failed and a
conflicting relink; deleted or moved outside before and after a rescan; save-only commands;
barriers: rename, trash, merge, commit, abort merge, quit, another vault, reopen; a
conflict answered both ways; a failed link alone wakes at its time), the agent's
`git_status` and a commit (`notes-git`), `git_tree.rs` (the changes of a typed note while
links wait; a diff tab waits for the links; a diff tab that follows a rename), the script
runner (a script's rename then `open()` and `vault.write`; answered after a rename; a
rename while a script waits, computes, starts; the agent's Python start and a permission
answered after a rename), the status in the window and the terminal. The earlier
assertions on a rename's files now read "in memory at once, exact bytes on disk after the
links are written".

Measured (macOS, release, one run): rename of Hub 9,036 ms in one frame (15,065 file calls)
→ 133.8 ms (5,065), then 1,000 frames with one link each (median 11.4, p95 12.7, max
28.0 ms), all on disk after 11.5 s.

Differences to before: links reach the disk over about 11 s instead of during a 9 s
freeze; a crash in that window leaves more links unrewritten (accepted). Typed edits keep
their 400 ms window.

Left:
- The frames that write a link are over the 8 ms budget (one save is about 10 ms); a relink
  without its snapshot would halve them — the user's decision, snapshots kept.
- The rename's own 134 ms (its rescan).
- The window shows the status only on a note tab; the iPhone app shows nothing.
- The iPhone app's Share and Quick Look (`Workspace.share`/`quickLook`) hand over the
  note's file path without saving first, so the file can lack waiting link rewrites; to be
  fixed in Swift (a save before the handover).
- A referrer whose save keeps failing through a second rename loses its `must_exist`.
- A waiting referrer copied back into the vault as an attachment keeps its old links.
- While a link keeps failing, an open diff is not read again by itself, and every reply to
  a running script tries the link again. Where the watcher could not be installed, a diff
  shown while links wait is not read again.
- A commit suggestion asked for while links wait can be made from a partial status.
- Windows and Linux not measured.

### 5. The agent sidebar and the tick's other work (A5, D5)

- The transcript draws only what is visible, by the mechanism of step 3. Its scroll area
  sticks to the bottom (`src/agent.rs:554`): while it is at the end, the end is the
  anchor and no offset is corrected. A streaming answer is always drawn.
- Tool calls of the agent: a limit of work per frame, as the scripts have; vault-sized
  tools use the caches of step 2.
- Scripts: take only what has already arrived instead of waiting 2 ms in the frame, and be
  woken by the worker.
- Web view creation: not measured by step 0 (it needs a window); to be looked at with the
  frame times shown, and changed only if it shows.

#### Built (5)

**A5, the transcript.** The agent's transcript runs on the engine of step 3
(`src/agent/transcript.rs` on `sight`). `Ask.stick` makes the end the anchor: it sticks to
the bottom with no offset corrected, scrolling up while an answer streams stays put, and
coming back to the end sticks again. User, answer and note rows are measured by
`Gauge::chat`; tool, thinking and button rows take the height they last had when drawn.
The row being streamed and the focused row are always drawn at their real height. A row's
room also hangs on the files it looks up and on which text each note it embeds holds
(`measure::Dep`, `Note::rev` through `Texts::rev`), as the reading view's: an embedded note
edited (an edit not saved yet too), or a file changed, measures that row again. Only rows
that are there keep their dependencies, and a row that embeds loses its room with them, so
an answer streamed drops its earlier versions at once and a session left is measured again
where it embeds; at rest a frame does one comparison per embedded note of the rows there
are. Tab and the arrow keys reach rows out of sight: the first and last rows that take the
focus and those around the focused one are drawn (as `md::rows`).

Guards (`agent_view.rs`, `frame_counts.rs`): in sight equals draw-all frame by frame
through scrolling, streaming, scrolling up while streaming, a width dragged and a long
transcript; nothing measured at rest and no frame measures the whole (`sight::ROWS`); a
frame lays out only the visible messages; what is clicked works after scrolling out and
back; an embedded note that grows, also while another session is shown; a streamed answer
with an embed looks at no more embeds a frame as it grows; Tab goes through the transcript
as where all are drawn.

Measured (macOS, release, 400 messages, one run, median ms): first frame 45.7 → 27.8; at
rest 1.97 → 0.83 (889 → 22 blocks); drag of the sidebar's edge 8.1 → 1.3 (max 15.5 → 2.2);
an answer streamed 2.05 → 0.88.

**D5, tools.** A frame answers at most 4 tool calls and within about 4 ms, in the app too
(`test_hooks::TOOLS_PER_TICK` changes only the number); a tool answered from a thread
counts among them, and the frame's budget starts before it is answered. Then the next
frame is asked for. A search that is not kept copies the vault's texts once a turn
(`Vault::texts`) and runs on a thread, answered a frame later with the same result, cut on
the core's thread by the configured limit. Search in the frame: 7.7 → 1.2 ms at the first
copy, 0.2 ms after an edit. Glob, read, plan_edit and the sidebar's calls are left as they
were (1.5 ms or less). Guards (`notes-agent` `tests/frames.rs`): a search gives what it
gave in the frame and is not made in the frame; six different calls keep their order and
pairing across the limit; a search is cut where the settings say.

**D5, scripts.** The pump takes only what has arrived (`try_recv`); the runner's thread
wakes the frame (`Core::wake`); the 2 ms wait in the frame is gone. Guards: 200 calls,
output in order, frames only from wakes; `Run::next` gives nothing at once when nothing has
come.

Differences to before: an open tool or thinking row out of sight keeps its last drawn
height until drawn again; rooms are whole pixels; a selection across rows that scroll away
is dropped, as in the reading view; a search not kept is answered a frame later.

Left:
- The first frame of a long transcript is over 16 ms (27.8).
- Read and plan_edit of large files read the disk in the frame (a 5 MB CSV about 3.5 ms;
  R1); converted files and the writing of edits are not measured.
- Sending while scrolled up, or resuming a session, does not jump to the end (as before).
- A broad search that is kept formats every matching line before it is cut (as before).
- An embed that only resolves through an alias added without saving keeps its old height
  until the save. Tab stops at an answer out of sight whose only embed is missing or a base.
- Web view creation is not measured (it needs a window).

### 6. Small ones

- Canvas (E2): keep the on-screen step at 20 px or more by doubling the world spacing as
  zoom falls; draw 1 px rectangles instead of circles.
- Source mode (A7): keep the highlighted job by text revision, size and theme; jump to the
  line's real position in the laid-out text.
- Quick switcher (E3): keep the ranked results by kind, query and vault state.

#### Built (6)

**E2, canvas.** The grid starts at 20 world units and doubles until the dots are 20 points
apart or more on screen. They stay anchored to the world, and are the 2-point circles they
were (`src/canvas.rs`); 1 × 1 rectangles were tried, measured slower at 100 % and 25 %
(0.55 → 0.68, 0.34 → 0.46 ms) and looked fainter, so they were not kept. Guards
(`canvas.rs` tests, circles counted): a frame draws at most as many dots as at 100 % at ten
zooms down to 10 % (it drew 2,145 at 90 % and about 11,000 at 10 %). Every dot lies on the
world's grid at six zooms and three pans, and at 100 % they are 20 points apart.

**A7, source mode.** Each editor keeps its highlighted text, made again only when its text,
size, theme or find query changes (`complete::edit`). It is kept for all windows of the app
and let go of once no window drew it in its last two passes (`seen::Seen`,
`complete::forget_hidden`, run every frame, on the screen of the vaults too). Width and
zoom only lay it out, in egui's cache. A jump goes to the character it is for, in the
middle of the view (`Ac::jump`): a line's first character, or the match of find (at the
start of a wrapped row, that row). Guards (`source_mode.rs`, `test_hooks::HIGHLIGHTS`,
`complete::tests`): none at rest, one per key, none for another width or zoom. Find opened,
changed and closed marks what a fresh highlighting marks. An editor in the main window and
one in a popped-out window highlight nothing at rest, and are let go of when no longer
drawn. A jump puts the line in the middle of the view, within a point, below wrapped
paragraphs, at two widths and two zooms (it landed some 2,500 points off); a match about
150 rows down one wrapped line too.

**E3, quick switcher.** The pickers of files keep their ranked list by kind, query,
`made_of(ALIASES)` (which a change of the lists bumps too) and the folder of templates
(`App::ranked`). Guards (`quick_switcher.rs`, `test_hooks::RANKINGS`): none at rest, one
per key. The list painted equals a fresh ranking after each key and after a note is made,
renamed, deleted or given an alias while it is open.

Measured (macOS, release, one run each, median ms): canvas at rest at 100 % 0.55 → 0.47, at
25 % 0.34 → 0.30 (the same dots: noise), at 10 % 0.88 → 0.19. Source at rest 1.03 → 0.68,
typing 2.16 → 2.06, jump first frame 0.58 → 0.43. Switcher at rest with no query
1.57 → 0.73, with "garden" 1.57 → 0.56, typing 1.95 → 1.64 (the note behind draws 3 blocks
a frame instead of 11, as the jump before it now lands elsewhere).

Differences to before: below 100 % the dots are further apart (40 world units from 50 % to
100 %); at 100 % and above they are as before. A jump of find in source mode lands on the
match, also inside a long line. The outline's jump still switches to Live Preview.

A test that failed once under load was set right with this step
(`reading_view::another_vault_measures_its_own_files` asserted on a frame that raced the
worker reading a picture's header): it holds the pool for its first frame, and `settle`
stops only when nothing drawn still waits, waiting for the worker's own request of a frame
and failing if none comes.

Left:
- Source mode still copies the highlighted text into each layout and the note's text each
  frame.
- The switcher still works out its "Create" row in each frame.
- Typing a query in find does not jump until Enter (as before).
- The `settled` helpers of `disk_out_of_drawing.rs` and `bases_once.rs`, which run a fixed
  number of frames, were not looked at for the same race.

### Deferred

Caching the per-frame text clone and block parse (A1). Step 0 measured 1.3 ms a frame for
a 99 KB note, against 30 ms and more for its layout: it stays deferred.

## Alternatives rejected

- **Freeze or step the wrap width while a sidebar is dragged, and lay out on release.**
  Breaks R4: the text clips or leaves a margin during the drag and snaps afterwards.
- **Debounce the slow computations** (search, mentions, tags, bases). Breaks R3: stale
  results that jump after a pause.
- **Heights as estimates until a block scrolls into view.** Breaks R6: the scrollbar is
  wrong at rest and content shifts on scrolling.
- **Measure off-screen blocks by rendering them invisibly.** Costs nearly a full draw,
  starts picture and embed loads and runs bases for blocks nobody sees, and egui's sizing
  pass gives other heights than drawing does.
- **Measure the whole note in the frame it opens.** Exceeds the frame budget on a long
  note, which is the freeze the plan is meant to remove.
- **Culling without the single layout per paragraph.** A separate measuring function would
  have to imitate egui's wrapped rows of labels; any difference shows as text that shifts.
- **A scroll box of its own for every base table.** Would virtualise rows cheaply, but
  nests scrolling inside a note and changes how grouped and embedded bases behave (R7).
- **`ScrollArea::show_viewport` alone.** It only reports the visible rectangle; blocks of
  varying height still need the heights. Usable as the source of the rectangle in step 3.

## Review claims not carried over

- "O(N²) fold scans per frame": each `fold_end` scan stops at the next heading or the end
  of the list, so this is not a realistic cost.
- "Source mode reshapes all glyphs every frame": the shaping is cached; see A7.
- "The settings save waits 100 ms on the UI thread": only while another program holds the
  lock; the write itself is the finding (D2).
- "Reuse the web view between the agent's requests": the view is dropped on purpose, so
  that no cookies or storage carry over (`src/webscrape.rs:22-26`).

## Open questions

Only measurement (step 0) answers these. What it answered is said under each:

1. Which case of A2 the reported lag is: is readable line length on, how wide is the note
   area, and does the note have SVGs, Mermaid, tables, embedded bases or notes?
   *The user's note is still to be looked at with the frame times shown. On the reference
   note: a lag of seconds a frame is case 1 with SVGs; case 1 without them is some 200 ms a
   frame, case 2 what the note costs at rest (45–135 ms).*
2. Where the frame time goes on that note: text layout, SVG rasterising, bases, Mermaid or
   parsing. This decides how much steps 1 and 2 already give.
   *During a drag of case 1: SVG rasterising (about 95 %), then the text's layout; tables
   and Mermaid add 15–20 % to the text's cost, pictures nothing. At rest: the text's layout
   (about 30 ms for 270 blocks) and the embedded base (40–55 ms). Steps 2.1 and 2.4 remove
   most of it; step 3 the rest.*
3. Whether a base's first run and the first base index over a large vault need a worker
   once the file stats are gone.
   *A run over 4,000 rows takes 40–55 ms, more than a frame: once per change only (2.1) is
   not enough for the frame of the change; the run needs a worker (R5) or incremental
   results. The index from scratch took 0.8–1.1 s with its stats: the row measured 0.9 and
   1.15 s with the rescan before it timed along, the rescan alone 75 and 90 ms. How much of
   it is left without the stats was not separated.*
4. Whether web view creation, the agent's tools and pasting a picture hitch noticeably.
   *Not measured: these cannot be driven without a window and a network (see Built).*
5. Whether the per-frame text clone and block parse matter on very long notes.
   *No: 1.3 ms a frame for the 99 KB note, against 30 ms and more for its layout. Stays
   deferred.*

## Found fine

- PDF viewer (`src/media.rs`): worker thread, loads pages near the view, evicts textures.
- File tree (`src/main.rs:2029`): rows culled by the clip rectangle.
- Graph view: Barnes–Hut above 1,200 nodes, stops repainting once settled, culls off-screen.
- Vault link, backlink, name and tree caches; the scan does not re-read unchanged notes.
- File watcher: bursts are settled before they are acted on, and the app wakes on demand.
- Git: on its own worker.
- Text, CSV and workbook views: virtualised rows, reads cached after the first.
- Live preview's click recording (`HITS`): off during a sidebar drag.

## Not covered

- `crates/notes-git` on very large histories.
- `crates/notes-agent` HTTP streaming beyond what D2 and D5 name.
- Startup before the first frame, and the first frame's font and texture setup.
