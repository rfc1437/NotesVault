# Performance plan: desktop app

Scope: the desktop window program (root crate `src/`) and the shared crates it calls into.
The TUI, the iPhone/iPad app and `vendor/` are out of scope.

Sources: three read-only reviews by Gemini 4 Neon (a general performance review, a review
of the sidebar-resize lag, and a review of this plan against the goals below), each checked
against the code afterwards. Line numbers are as of commit `0324a5b` (0.4.4).

**Nothing here is profiled.** Every finding comes from reading the code. Step 0 of the plan
adds the measurements; until then severities are judgements.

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

#### A3. Width-dependent extras on the same path — slow, medium when present

- **SVG images** re-rasterise on every width change, visible or not. `picture()` asks for
  the available width (`src/md.rs:299-300`), and the SVG loader caches by requested size
  and rasterises on the UI thread (`egui_extras-0.37.0/src/loaders/svg_loader.rs:64-85`).
  Raster images are not affected.
- **Mermaid** is parsed and laid out every frame (`src/mermaid.rs:9-19`). A diagram wider
  than the column is rescaled each frame, which changes its font size and invalidates all
  its label layouts.
- **Tables** recompute the column width from the available width and lay out every cell
  (`src/md.rs:1138-1161`).

#### A4. Disk reads inside rendering — blocks, high when embeds are present

Every frame, on the UI thread:

- embedded `.base` files: `src/md.rs:998`
- embedded notes: `src/md.rs:1052` (the text is already in memory in the vault)
- link hover previews: `src/md.rs:433`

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

#### B2. The base index is built on the UI thread, also when no base is shown — blocks, medium

`note_view` calls `embed_base_fn` in reading and live mode (`src/view.rs:928`,
`src/view.rs:957`), which asks for `base_index()` right away (`src/base_glue.rs:99`). After
a vault open or rescan that builds the whole index on the UI thread, with one
`fs::metadata` per file (`crates/notes-core/src/vault/bases.rs:136-138`), in vaults that
have no bases too. Per keystroke it is one row and one file stat: small, but a disk call in
a frame (R1).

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

#### D3. Rename and move — blocks, medium

Renaming or moving a note or folder flushes, moves the file, rewrites every note and
canvas that links to it and rescans, all in the frame of the command
(`crates/notes-core/src/vault/files.rs:491`, `relocate` below it). A much-linked note or a
large folder freezes the window for the length of it.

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
  hitches is for step 0.

### E. Other views

#### E1. Large documents load on the UI thread — blocks, medium

Text, spreadsheet and Word/PowerPoint files are read and converted in the frame that first
shows them (`src/files.rs:433-439`, `src/files.rs:568-575`, `src/files.rs:677-697`; the
code has comments saying so). The window freezes once per large file. The PDF viewer
already uses a worker thread.

The text viewer also splits the whole file into lines every frame for the line count:
`src/files.rs:456-459`.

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

### 1. Take the disk out of drawing (A4, B2, E1)

1. Embedded notes and hover previews read the vault's memory, through a lookup on `Rx`.
2. Embedded `.base` text comes from a cache the file watcher drops, never from a read in
   the frame.
3. The base index is asked for only when a base is drawn, and takes file times from what
   the scan already has (no second `fs::metadata`).
4. Text, spreadsheet and document files load on a worker as PDFs do: the tab or embed
   shows that it is loading, at the height it will have, then the content. The text
   viewer's line count uses the cached lines.
5. The count "file system calls during a frame = 0" from step 0 guards all of it.

### 2. Compute once per change (A3, B1, C1)

No step here changes what is drawn; each replaces work per frame or per keystroke by work
per change (R2, R3).

1. **Bases:** `Results` and `known_props` kept per base, keyed by vault state, view,
   search and the base itself. The parsed embedded base kept by its YAML.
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
   and updated for the one note that was edited, instead of searching the vault again. If
   a first search of a large vault still exceeds the budget it runs on a worker and the
   panel shows that it is searching (R5); step 0 decides.
6. **Unlinked mentions:** recomputed only when a note other than the current one changes,
   without a lowercased copy of each note.
7. **Tags** (counts and names): kept in the vault, dropped when a note's tags change.
8. **Linking lines:** kept per target and source note revision.
9. **Tables in a note:** measured in step 0 before anything is changed.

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

### 5. The agent sidebar and the tick's other work (A5, D5)

- The transcript draws only what is visible, by the mechanism of step 3. Its scroll area
  sticks to the bottom (`src/agent.rs:554`): while it is at the end, the end is the
  anchor and no offset is corrected. A streaming answer is always drawn.
- Tool calls of the agent: a limit of work per frame, as the scripts have; vault-sized
  tools use the caches of step 2.
- Scripts: take only what has already arrived instead of waiting 2 ms in the frame, and be
  woken by the worker.
- Web view creation: measured in step 0; changed only if it shows.

### 6. Small ones

- Canvas (E2): keep the on-screen step at 20 px or more by doubling the world spacing as
  zoom falls; draw 1 px rectangles instead of circles.
- Source mode (A7): keep the highlighted job by text revision, size and theme; jump to the
  line's real position in the laid-out text.
- Quick switcher (E3): keep the ranked results by kind, query and vault state.

### Deferred

Caching the per-frame text clone and block parse (A1). Cheap next to layout and the disk
and base work; step 0 decides.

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

Only measurement (step 0) answers these:

1. Which case of A2 the reported lag is: is readable line length on, how wide is the note
   area, and does the note have SVGs, Mermaid, tables, embedded bases or notes?
2. Where the frame time goes on that note: text layout, SVG rasterising, bases, Mermaid or
   parsing. This decides how much steps 1 and 2 already give.
3. Whether a base's first run and the first base index over a large vault need a worker
   once the file stats are gone.
4. Whether web view creation, the agent's tools and pasting a picture hitch noticeably.
5. Whether the per-frame text clone and block parse matter on very long notes.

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
