# BLOAT.md

What is left of the over-engineering audit of December 2026. Each item can be taken on by
itself. The line counts are the audit's estimates, not measurements: for the parts already
done they were off by up to a factor of two in both directions. The file pointers are where
to start reading, not a complete list.

## How to work on an item

- Read `AGENTS.md` first. Its rules hold here too: commit on `main`, run the clippy gate
  before a commit, no new `#[allow]` without the owner's consent, keep the docs current.
- Every item in "Simplifications" trades a guarantee for less code. Before removing
  anything, list the guarantees that would go and ask the owner which ones to give up. Keep
  what they do not name.
- Run the test suite once per change, not in a loop. It takes six to ten minutes. Timing
  tests are behind the `timing-tests` feature.
- Most of the deleted code will be tests that simulate a race or a fault through a hook in
  `test_hooks.rs`. Remove the hook with the last test that uses it.
- Tests marked `#[cfg(unix)]` do not compile on Windows. If you edit them on Windows, say so
  in your report: they need one run on Linux or macOS.
- Update the page under `docs/` that describes the behaviour, in the same commit.

## Already done

For orientation, so that nothing here is done twice. Each is one commit on `main`.

| Commit | What |
|---|---|
| `95c2d22` | Bugs the audit found, dead code |
| `7d63137` | Saving: one temporary file beside the target, renamed over it |
| `d5879ff` | Merging notes without a stage folder and journal |
| `e20d31f` | Settings file read and written with serde; one place that waits for its lock |
| `f27767e` | Agent: no extra model request to classify `run_python` code |
| `ac80335` | Agent: one automatic summary at a threshold that can be set; no session file versions |
| `5310670` | `fs.rs`: plain two-step fallbacks for move and copy |
| `2373cbd` | Unix-only tests compile and pass again; a damaged settings file is kept private |
| `cdd101b` | Small items: dead code in `opencode.rs`, the key table in `TUIGAP.md`, seven `#[allow]`, `edtui` named a fork |
| `080e5ff` | The window code uses egui's new names; `#![allow(deprecated)]` is gone |
| `439a298` | Quit: no kinds of hold, no second look on "Quit anyway", no frame check |
| `7f03221` | A draft or snapshot that was written counts as a copy; that it is found again is not asked |
| `5876af0` | Terminal: `r`/`o` answer the question about a file changed on disk without a frame check |
| `0237a11` | Terminal: file recovery restores and copies a snapshot without a frame check |
| `5900254` | Vault identity: no record of whose a path's data is, no own key for a folder in a link's place, nothing looked for under other spellings |
| `18cdc95` | Commit messages are suggested only when asked for (command, button, `s`); no setting, no staleness tracking |
| `ce69444` | Merge: files in the way are the safe checkout's to find (staged changes still checked here); files are not put back after a race |
| `8dc27a4` | A question of the agent's git tools is not taken back when the repository changes; a yes is refused then (the other approval guards stay, by the owner's word) |
| `29f1772` | A commit stages the vault in git's index on disk before it is made, as git does; a submodule is committed as it is staged |
| the one after | Quit tests: the frontends no longer repeat the core's test of a settings lock held by another program, nor the second "control" test of a start |

## Looked at and left, by the owner's word

- **Git redaction** (secrets cut out of what git and the remote say): stays.
- **Git approval guards:** a yes is for the state shown, a remote operation goes where the
  user was told, a commit is previewed by git: stay.
- **A vault in a larger repository commits its own folder alone:** stays.
- **Test hooks that inject a fault** (`MOVE_BACKEND`, `SHORT_COPY`, `DENY_SAVE`,
  `DENY_COPY_MODE`): stay. A move across devices and a short write cannot be made for real,
  and a read-only folder does not keep a file from being written on Windows.
- **The agent's slash commands and the command palette** are not there twice: the commands
  are parsed in `notes-agent` (`message::slash`), the palettes are built from the core's
  catalogue (`command::catalogue`), and what each frontend adds is its own dialogs.
- **Tests of the core that run through the window** (`src/extras/review_tests/`): left
  where they are. Moving them is a rewrite against the core's commands that removes no
  production code.
- **Quit tests:** what is left in the frontends is about their own start, question and
  keys; the core's logic is tested in `crates/notes-core/src/app/tests.rs`.

## Structural costs

- **One Markdown block model.** The window (`src/md.rs`) and the terminal's reader
  (`crates/notes-tui/src/read.rs`) each walk a note's blocks themselves, over the core's
  helpers (`md::blocks`, `md::fenced`, `md::table_rows`). A block tree in `notes-core` that
  both draw from. Editing a base cell and undo exist in the GUI alone; `TUIGAP.md` lists
  that.

## Smaller items

- **`#[allow]` attributes:** 12 are left, all `clippy::too_many_arguments`: nine drawing
  functions in `src/bases/ui.rs`, one in `src/bases/map.rs`, two in `src/complete.rs`, and
  `scan` in `crates/notes-core/src/note.rs`. `AGENTS.md` wants the owner's consent for each.
  A context struct brings most of the drawing functions under the limit but not `table`,
  `card` and `opt_combo`. Ask the owner: keep them, or refactor.
- **Vendored `libgit2-sys`** (`vendor/libgit2-sys`, 683 files): two one-line changes. Cargo
  cannot patch a crate by a diff, so the copy stays until `libgit2-sys` offers a switch for
  Schannel. Look for one at each version bump (`vendor/libgit2-sys/VENDORED.md`).
- **`tests/release_scripts.rs`:** 603 lines. The nine macOS cases pass on macOS (87 seconds).
  The nine Windows cases need a PowerShell and a 7-Zip and have not been run.
- **Legacy formats:** old snapshot names and the import of `app.ron` and of the folder
  "Notizen". Removing them drops data carried over from earlier versions, so this needs the
  owner's word and a note in the release notes.

## Not verified

- The Windows cases of `tests/release_scripts.rs`, and the tests behind the `timing-tests`
  feature, were not run on macOS.
- The tests of the `edtui` fork.
