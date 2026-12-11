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
| the one after | The window code uses egui's new names; `#![allow(deprecated)]` is gone |

## Simplifications that trade a guarantee for less code

### 1. Vault identity (audit no. 2)

About 450 lines of code and 2,000 of tests.

A vault is recognised as the same one across different spellings of its path: through
symbolic links, aliases, and records that "bind" data (snapshots, sessions, grants) to a
vault that was moved. Much of the test weight simulates a vault reached under two names at
once.

- Start in `crates/notes-core/src/vaults.rs`, `crates/notes-core/src/paths.rs` (`path_key`)
  and `src/vaults.rs`.
- Tests: `src/extras/review_tests/alias_identity.rs`, `recovery_identity.rs`,
  `restore_binding.rs`, `settings_paths.rs`.
- Question for the owner: is a vault opened through a symbolic link, or moved to another
  folder, allowed to look like a new vault (no recent-files list, no snapshots carried over)?

### 2. Git (audit no. 6)

About 1,300 lines of code and 3,500 of tests. The largest item, and the one with the most
behaviour the owner chose on purpose. Take it in parts, one commit each.

- **Approval guards for the agent's git tools:** what a fetch, pull or push would do is
  worked out first, shown to the user, and checked again when they answer.
  `crates/notes-agent/src/lib.rs` (`Pending::GitPlan`, `Pending::GitAsk`, `outdated`),
  `crates/notes-git/src/tests/agent.rs`.
- **Commit pipeline in memory:** a commit is built without touching the working tree or the
  index on disk. `crates/notes-git/src/repo.rs`, `work.rs`.
- **Suggested commit messages:** a state machine decides when to ask the model on its own.
  `crates/notes-git/src/suggest.rs`.
- **Stacked guards before a merge:** several independent checks refuse a pull or merge.
  `crates/notes-git/src/repo.rs`.
- **Redaction:** secrets are cut out of what git and the remote say before it is shown.
  `crates/notes-git/src/net.rs`.
- Shared state lives in `crates/notes-core/src/git.rs`; `crates/notes-git/src/test_hooks.rs`
  has 361 lines of hooks of its own.

### 3. Quit protocol (audit no. 7)

About 700 lines of code and 3,000 of tests.

Quitting saves everything first and holds the quit back, with a question, for each kind of
thing that could not be saved. Both frontends also accept an answer only to a question that
a drawn frame actually showed.

- Start in `crates/notes-core/src/app.rs` (`Quit`, `Loss`, `shutdown`, `at_stake`,
  `quit_held`, `leave`, `end`), then `src/watch.rs`, `src/main.rs`,
  `crates/notes-tui/src/app.rs`, `crates/notes-tui/src/draw.rs`.
- Tests: `src/extras/review_tests/quitting.rs`, `crates/notes-tui/src/tests/quitting.rs`,
  `crates/notes-core/src/app/tests.rs`, `crates/notes-tui/tests/shutdown_signal.rs`
  (Linux only).
- The settings commit already removed the state "waiting for another program that writes
  the settings".
- Question for the owner: may one question ("Some things could not be saved: …") replace
  the question per kind of loss, and may the frame check go?

## Structural costs

These do not trade a guarantee. They are larger refactorings.

- **Tests in the wrong place.** Many behaviours of the core are tested through a whole GUI
  `App` in `src/extras/review_tests/` (16 files). They belong in `crates/notes-core`, where
  they run without the window code. Quit scenarios are tested three times: core, GUI, TUI.
- **Test hooks that swap the code path.** `crates/notes-core/src/test_hooks.rs` still holds
  about 25 hooks. A hook that observes is fine. A hook that replaces what the code does
  (`MOVE_BACKEND`, `SHORT_COPY`, `DENY_SAVE`, `DENY_COPY_MODE`) means the test runs code
  that production never runs. Prefer a real fault where one can be made (a read-only
  folder, a file that is in the way).
- **Logic that exists twice,** once per frontend: the state machine of the git form, the
  list of the command palette, the dispatch of the agent's slash commands, and the parser
  for Markdown blocks. Move each into `notes-core` and have both frontends draw from it.
  Editing a base cell and undo exist in the GUI alone; `TUIGAP.md` lists that.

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
