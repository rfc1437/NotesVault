# Frame times and performance checks

The window redraws itself whenever something happens: a key, a move of the pointer, a
scroll. How long each of these frames takes decides whether typing, scrolling and resizing
feel smooth. Notes Vault can show that time, and its sources come with checks and a benchmark
for it ([PERFPLAN.md](../../PERFPLAN.md) is the plan they serve).

## Show the frame times

Run **Toggle frame times** from the [command palette](../user-interface/command-palette.md).
A small box at the lower left of the note area shows:

- the time of the last frame, the median (`p50`) and the longest of the last 120 frames, and
  how many of them took more than 16 ms (a frame of a 60 Hz screen);
- a bar for each of those frames: green up to 8 ms, orange up to 16 ms, red above, with lines
  at 8 and 16 ms.

A frame's time is the program's time for it: drawing the window and handing it to the
graphics card, without the wait for the screen. Showing the times asks for no frames of its
own: a window that is left alone stays at rest, and the time of the last frame shows with the
next one. Run the command again to hide the box. It is not kept when the app is closed.

The terminal app has no such box (see [TUIGAP.md](../../TUIGAP.md)).

## For developers: counts and the benchmark

Two kinds of checks, kept apart:

- **Counts**, in the ordinary `cargo test` run: the tests in
  `src/extras/review_tests/frame_counts.rs` count the work a frame of the window does (files
  read, looked at and written, passes over the whole vault, bases computed, blocks of a note
  laid out, Mermaid charts laid out, SVG pictures rasterised, notes searched again, search
  results drawn) through the counters of `notes_core::test_hooks` (`Work`). They do not time
  anything, so a busy machine cannot fail them. Where the app does not meet its target yet, a
  test asserts today's number and names the step of the plan that changes it.
- **Milliseconds**, on request: a benchmark over a generated reference vault (4000 notes,
  pictures, SVG drawings, a base) and a long, complex reference note. Run it in a release
  build:

  ```sh
  cargo test --release --features timing-tests --bin notes-vault perf_bench -- --ignored --nocapture
  ```

  `NV_BENCH_NOTES=8000` sets another number of notes, `NV_BENCH_SECTIONS` the length of the
  complex note (30 sections). It prints a table: for each scenario
  (typing, scrolling, dragging a sidebar, opening the note, a heading jump, the panels, a base,
  opening the vault, a rescan, a reread, a save, a rename, a canvas zoomed out, source mode,
  the quick switcher) the median, 95th percentile and
  longest frame, and the work counted per frame. The vault is made in a temporary folder and
  removed afterwards. A run takes some 10 minutes; the numbers of one machine are in
  PERFPLAN.md, under "Measured".
