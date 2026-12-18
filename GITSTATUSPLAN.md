# Git status: remote changes that wait to be pulled — the plan

**Status (2026-12-18):** steps 1–5 and §8 are done (window and terminal, with their docs);
§2–§8 below are kept as the record of what was built. **Only step 6 (iPhone and iPad) is
open**, and it needs the Apple tools. What is still to do is the list of boxes in §9
**Still to do**: one decision, then the bridge, the Swift app, and the docs.

Today a remote is only asked when the user runs Fetch, Pull or Push. Nothing fetches by
itself, and besides `↓n` in the Git panel nothing shows that commits wait. This plan adds a
background fetch, a notice with a direct pull, a permanent indicator, and file colours for
what waits.

Written for whoever implements it, step by step. [AGENTS.md](AGENTS.md) holds for all of
it: core/UI split through commands, a palette entry per command, TUI parity (gaps into
[TUIGAP.md](TUIGAP.md)), README and `docs/` current, the clippy gate.

Steps 1–5 are desktop and terminal, and done. Step 6 (iPhone and iPad) is last and
separate: it needs the Apple tools. Steps 1–5 had to keep `notes-ios` compiling (the clippy gate
is `--workspace`): new `Command`/`Effect` variants get the smallest mapping there, nothing more.

## 0. How steps 1–5 were run (done)

Agents own every task of steps 1–5 and §8, on Windows; no task waits for a person. The
person comes in once, at the end, to try the finished Windows build.

- Order: step 1, 2, 3, 4, then §8 (the incoming diff), then step 5 (docs, which cover §8 too).
  Step 6 is not part of this run.
- Per step: an implementing agent writes code and tests; a reviewing agent reads the open
  changes for realistic defects; the implementer fixes; repeat until the reviewer has
  nothing left. Then the clippy gate, then one commit on `main`. No push.
- Proof is by what an agent can run: the tests of what the step changed (never the whole
  suite in a loop; nothing timing-dependent in the default run), remotes as local
  `file://` repositories, and `cargo run -- --screenshot … --view …` for what the window draws.
- Screenshots for the docs are `--screenshot` runs. Step 3 adds the scenes they need
  (`shot_scene` in `src/main.rs`): the sample vault made a repository with a local remote
  that is ahead, so that blue and red names, the chip and the notice are on the picture.
- Whatever a step changes in `notes-ios` or leaves for the Apple side (a new variant in a
  bridged enum, bindings to regenerate, a mapping left empty) is written into §9 under
  **Left open by steps 1–5** in the same step, so that step 6 finds it.
- Where the plan leaves a detail open, the implementing agent decides in the manner of the
  code around it and says so in its report. Nothing is put off as a question.

## 1. Terms

| Term | Meaning |
| --- | --- |
| **check** | a fetch nobody asked for: no dialog, no progress bar, no sign-in question |
| **incoming** | a file of the vault that differs between `merge-base(HEAD, upstream)` and the upstream's tip: what a pull would bring |
| **clash** | an incoming file that is also changed here: uncommitted (`Repo::changes`) or in commits not pushed (`merge-base..HEAD`). It *may* conflict; same file, not necessarily same lines |

## 2. How it looks

### Colours of a file name (file tree, bookmarks)

| State | Window | Terminal | Letter (`NO_COLOR`, Git panel) |
| --- | --- | --- | --- |
| incoming | **blue** (new `Pal::incoming`: dark `#6cb6ff`, light `#0a5fb4`) | Cyan | `↓` |
| clash | **red** (`Pal::deleted`; red is unused in the tree, deleted files are not listed there) | Red | `↕` |

Which one wins, for a file: merge conflict (pink) > clash > local change (green/yellow) >
incoming. For a folder, by what is below it: clash > local change (yellow) > incoming.
A file the remote added is not in the tree yet: it is listed in the Git panel only. A
file the remote deleted is still in the tree, in blue.

### The indicator (always there while commits wait)

Obsidian keeps such state in small, quiet status items; nothing pops up for a background check.

- **Window.** A sync chip in the vault bar at the foot of the left sidebar, left of the
  version: `↓3` in blue, `↓3` in red when a file clashes, a dim `⟳` while a check runs, a
  dim `!` when the last check failed (hover: why, and when it last worked). Hidden when
  there is nothing to say. Click: a small menu — **Pull**, **Show changes**, **Check now**.
  The same `↓3` is the first item of the floating status bar of a note, and the Git icon
  of the right sidebar carries a blue (red) dot.
- **Terminal.** `↓3` (cyan, red with a clash; `⟳`/`!` likewise) in the status line before
  the vault's name. It gives way with the counts where the row is too narrow.
- **Git panel (both).** Under the branch line: `Checked 2 min ago` (muted) or `The remote
  could not be checked: …`. Below the local groups a group **Incoming (n)** with `↓` rows
  and, above it, **Changed here and on the remote (n)** with `↕` rows.

### The notice (at startup, and when asked)

Shown once per opened vault after its first check, and after **Git: Check for remote
changes** — only when commits wait. Never for a periodic check. Switching to another vault
counts as opening it: the check runs and the notice shows as if the vault had been opened directly.

```
 ↓ 3 new commits on origin/main
   5 files · 1 also changed here
   [ Pull ]  [ Show changes ]                ✕
```

- **Window.** A notice card (Obsidian's `Notice`): top right of the note area, not modal,
  stays until answered or `✕`. It waits like git's other dialogs (`git_may_ask`).
- **Terminal.** A question (`Overlay::Ask`): `y` pull, `s` show changes, `n` later.
- Where a pull cannot begin (`!Repo::to_pull()`: uncommitted changes, a merge going on),
  the pull button is replaced by the hint **Commit your changes before you pull.** and
  **Show changes** is the first choice.
- **Pull** is `Command::GitPull`, unchanged: all its checks, dialogs and conflict help apply.
- The notice closes by itself when nothing waits any more (pulled elsewhere) or the vault changes.

## 3. Step 1 — core data (`notes-core/src/git.rs`)

- `Upstream.tip: String` (the upstream's commit) — tells one announcement from the next.
- `Repo.incoming: Incoming`. `IncomingFile { rel, kind: Coming, clash: bool }`,
  `enum Coming { Added, Modified, Deleted }`. `Incoming` is sorted by `rel` and built like
  `Changes` (binary search, no allocation per row): `kind(rel)`, `clash(rel)`,
  `within(folder)`, `clash_within(folder)`, `files()`, `clashes() -> usize`.
- `enum Mark { Local(Kind), Incoming, Clash }` with `Repo::mark(rel)` and
  `Repo::mark_within(folder)` implementing the precedence of §2; `Core::git_mark(rel)`,
  `Core::git_mark_within(folder)`. The frontends colour by `Mark` only (replaces their
  direct use of `git_changes().kind/within` in trees and bookmarks).
- `struct Sync { checking: bool, checked: Option<SystemTime>, failed: Option<Problem> }`,
  `Host::sync(&self) -> &Sync`, `Core::git_sync()`.
- `Host::check(&mut self, core, announce: bool)`; `Command::GitCheck` → `check(announce: true)`;
  palette entry **Git: Check for remote changes**.
- `Effect::GitIncoming { commits: usize, files: usize, clashes: usize, upstream: String }`.
- `State::summary`: the checked/failed line. `told_to_agent`: name incoming and clashing files (bounded as the others).
- Settings: `git_auto_fetch: bool` (default on), `git_fetch_minutes: u32` (default 5, at
  least 1); `Pref::GitAutoFetch`, `Pref::GitFetchMinutes`. i18n keys for every new string.
- Tests: `Incoming` lookups, `Mark` precedence for files and folders, the summary lines.

## 4. Step 2 — reading and checking (`notes-git`)

**Incoming (`repo.rs`, in `read`).** Only where `upstream.behind > 0`: `base =
merge_base(HEAD, upstream)`; tree diff `base → upstream tip`, path-limited to `prefix`, no
rename detection, no content read; paths mapped as `changes` maps them (`held`, `prefix`).
Clash = also in `changes`, or (where `ahead > 0`) in the tree diff `base → HEAD`. Memoise
both diffs on the worker's thread by `(base, tip, head)`: the status is read after every save.

**Check (`lib.rs`).** A check is `Doing::Fetch` through `Git::remote` with `Change::background = true`:

- `Host::doing()`, `progress()` and `outcome()` tell nothing of it: no `end()`, no
  `change.tell`, no `Outcome`. So no problem dialog and no sign-in dialog can open.
- It ends in `Sync`: `checked = now` or `failed = problem`; `checking` follows it; `rev += 1`.
  Then the status is read (`ask`), as after any fetch.
- `NeedsAuth` is kept as `Change::unsigned` (signing in fetches again) and stops further
  checks until a sign-in or a remote operation of the user's succeeded.
- A user command while a check runs: **Fetch** adopts it (`background = false`, told as a
  normal fetch from there). Anything else that changes the repository sets `cancel` and is
  held in `Change::deferred`, begun by `pump` once the check's thread has reported. `git_can`
  must not say "busy" for a check.
- Never begun while `Change` holds anything: `doing`, `waits`, `pulled`, `resume`, `again`, `opens`.

**When (`pump`).** With `git_auto_fetch` on, a repository read, a remote and no merge going on:

- once per visit, right after the first status reading (the startup check, `announce = true`).
  A visit begins whenever a vault becomes the open one: at the app's start, when a vault is
  opened from the vault screen, and when the user switches to another vault (also back to
  one seen before in this run). A switch is handled exactly as an open: the state of the
  vault left is dropped (a running check cancelled, its notice closed), the startup check
  runs for the new one, and its notice may show again;
- then every `git_fetch_minutes` after the last end of any fetch (`announce = false`);
  `pump` pushes `Effect::WakeAfter` for it;
- after a failure the wait doubles, up to 60 min; a success resets it.

**Announce.** When the status reading that follows an announcing check arrives (also where
that check failed, or auto fetch is off at startup): if `behind > 0`, push
`Effect::GitIncoming`. Once per `Upstream.tip` within a visit for the startup check (a new
visit, so also a switch back to the vault, announces again); always for `GitCheck`.

**Tests (`tests.rs`, local `file://` remotes as the existing ones):** incoming and clash
sets (uncommitted, unpushed commit, vault as subfolder, remote add/delete); a check leaves
`doing`/`outcome` alone; a failing and an unsigned check open nothing and back off; fetch
adopts, commit defers; the startup announcement comes once per visit, and again after a
switch to another vault and back; a waiting merge
(`Waits::Merge`) still merges what it was asked for.

## 5. Step 3 — window (`src/`)

- `md.rs`: `Pal::incoming`; `Pal::mark(Mark)`. Extend `the_git_colours_are_readable` to the new colour.
- `main.rs` `file_tree`, `view.rs` bookmarks: colour by `git_mark` / `git_mark_within`.
- `view.rs`: the sync chip in `vaultbar` with its menu; the `↓n` item in the floating
  status bar; the dot on the Git icon. `icons.rs`: a `sync` icon.
- `git.rs`: `Effect::GitIncoming` → the notice card (`GitUi::incoming`), with the rules of
  §2; the two incoming groups in `git_view` (a click opens the file; an added one does nothing).
- Settings page **Git**: **Check the remote in the background** (switch) and **Minutes between checks**.
- Tests in `src/extras/review_tests/git_tree.rs`: row colours by precedence, chip states,
  the notice with and without a possible pull.
- `shot_scene`: scenes `git-incoming` (tree with blue and red names, the chip, the Git panel
  with its incoming groups) and `git-notice` (the notice card), on the sample vault with a
  local remote that is ahead.

## 6. Step 4 — terminal (`crates/notes-tui`)

- `theme.rs`: `git_mark(Mark)` (Cyan / Red) and letters `↓` / `↕` for `NO_COLOR`.
- `draw.rs`: tree and bookmark rows by `Mark`; the status-line item.
- `git.rs`: the checked line and the two groups in the panel.
- `app.rs`: `Effect::GitIncoming` → `Question::GitIncoming` (`y`/`s`/`n`), queued like
  `git_problem_due`; settings-list entries for the two settings.
- Tests in `tests/views.rs` and `tests/panels.rs`. `TUIGAP.md`: the notice is a question, not a card.

## 7. Step 5 — docs

- `docs/features/git.md`: colour table, a section **Remote changes** (check, indicator,
  notice, clash), the settings table, the palette table, the terminal section.
- `docs/user-interface/settings.md`, `docs/advanced/terminal.md`, `README.md` with new
  screenshots (tree with blue and red names, the notice, the chip).
- `PRIVACY.md`: the app now contacts the vault's git remote by itself, how often, and how to switch it off.
- `docs/features/agent.md` if `told_to_agent` changed.

## 8. What an incoming file changes (after step 4, before step 5)

A click on an incoming row (Enter in the terminal) opens a diff tab of `base..tip` for that
file: `repo::compare` takes a rev of the form `a..b`, the tab is titled `Note.md (incoming)`.
An added file shows as all added, a deleted one as all removed. Tests beside those of the
existing diff tab, window and terminal.

## 9. Step 6 — iPhone and iPad (open; needs the Apple tools)

The core of steps 1–2 does the work; this step bridges and draws it. Nothing of it is
begun but the bindings (see **Done** below): `notes-ios` knows `Command::GitCheck` and
nothing else of the remote changes, and `apple/Sources` has nothing of them.

### Still to do

In this order. The notes under **Left open by steps 1–5** and the lists under **Bridge**
and **Swift** say how; tick a box here when its part is committed.

**Decide first**

- [ ] Periodic checks on iOS. Today the core checks every `git_fetch_minutes` while the app
  is in the foreground (see the third note below), though this plan says "No timer". Either
  keep it and say so in `IPHONEGAP.md`, or leave the periodic checks out on iOS
  (`cfg(target_os = "ios")` in `Git::schedule`, or a flag the bridge sets).

**Bridge (`crates/notes-ios`)**

- [ ] `Effect::GitIncoming { commits, files, clashes, upstream }` gets its mapping (today
  `command.rs` drops it with `return None`).
- [ ] `NotesApp::foreground()` runs `check(announce: true)` where `git_auto_fetch` is on.
- [ ] The rows and the Git view carry what waits: the `Mark` on `TreeRow`, and
  `GitView.incoming`, `.clashes`, `.checking`, `.checked`, `.check_failed`.
- [ ] `notes_core::git::incoming_said` and `Sync::said` are bridged, so that Swift writes
  no text of its own.
- [ ] `Pref::GitAutoFetch` in the bridge's own `Pref` enum, and in its mapping back.
- [ ] A tap on an incoming row opens `Tab::Diff { rel, rev: Some(Repo::incoming_rev()) }`,
  only where the file is in the vault.
- [ ] Tests in `src/tests/git.rs`: foreground checks and announces; rows carry the marks.
- [ ] `apple/generate_bindings.bash` once more, after all of the above.

**Swift (`apple/Sources/App`)**

- [ ] The alert for what waits: **Pull**, **Show changes**, **Later**; the commit-first
  message in place of **Pull** where `!git.canPull`.
- [ ] Pull to refresh on the file list (`.gitCheck`).
- [ ] `↓` in blue and `↕` in red on the rows of the tree, the folder's dot in the colour
  of its mark.
- [ ] The Git panel: the checked line, the two groups, the tap that opens the incoming diff.
- [ ] `↓n` on the branch button that opens the Git sheet.
- [ ] Settings: the switch **Check the remote in the background** (no interval).
- [ ] UI tests in `apple/Tests/UI/GitTests.swift`: the alert at start and on foreground,
  the gesture, pull from the alert, row marks.

**Docs**

- [ ] `IPHONEGAP.md`: the alert in place of the card, and what was decided on periodic checks.
- [ ] `docs/advanced/iphone.md`: remote changes on the iPhone and iPad, with screenshots
  (`apple/sim.bash`).
- [ ] `docs/features/git.md`: say that the iPhone and iPad show them too.
- [ ] `PRIVACY.md`: the iPhone and iPad section names the switch once it exists.
- [ ] Then set the **Status** at the top to done, or remove this plan.

**Done**

- [x] `apple/Generated` written again for `Command::GitCheck` (commit `6ff6d0c`). Until
  then every git command after it in the enum was sent under its neighbour's number.

### Left open by steps 1–5 (the notes the tasks above rest on)

- `Command::GitCheck` was added to the uniffi command enum of `notes-ios` in step 1 (its
  palette test demands every catalogue command; the counts there went 53 → 54 and
  17 → 18). The bindings are written again for it (see **Done**); a `switch` over the
  commands in Swift may still want the new case where it is to do something.
- `notes-ios` drops `Effect::GitIncoming` for now, and `Host::check` is not called from
  it. Both get their real mapping below.
- Since step 2 the core checks the remote by itself in `notes-ios` too, as it does
  everywhere (`git_auto_fetch` is on by default): the startup check of every visit, and
  a periodic one every `git_fetch_minutes`, for which `notes-git` pushes
  `Effect::WakeAfter` — which the core thread of `notes-ios` (`thread.rs`) honours. So
  while the app is in the foreground it does check periodically, unlike "No timer" below.
  Decide: keep that (and say so in `IPHONEGAP.md`), or have `notes-git` leave the periodic
  checks out on iOS (`cfg(target_os = "ios")` in `Git::schedule`, or a flag the bridge
  sets). Nothing in `notes-ios` was changed by step 2; its tests see no check (the
  checks that come by themselves are off in every test that does not turn them on,
  `notes_git::test_hooks::CHECKS`).
- Step 3 changed nothing in `notes-ios`. What the window says is made in the core where the
  Swift side can say the same: `notes_core::git::incoming_said` (the notice's headline and
  the line under it, with their German) and `Sync::said` (why the last check failed, when
  one last went well: the hover of the window's `!`). Bridge these two rather than writing
  the texts again in Swift; `Pal::incoming` (`#6cb6ff` dark, `#0a5fb4` light) is the blue.
- Step 4 changed nothing in `notes-ios` either. The terminal's question is the nearest
  model for the iOS alert: it reads the counts from the repository when it is shown (not
  from the effect), offers no **Pull** where `!Repo::to_pull()` but says **Commit your
  changes before you pull.**, is never raised over another dialog, and is dropped once
  `behind` is 0 or the vault changes. Its third answer is **Later** (German **Später**,
  in the core's table now). A row of an incoming file opens it only where it is in the
  vault (not one the remote added, nor one deleted here): do the same on the Git sheet.
- §8 (what an incoming file changes) changed nothing in `notes-ios` either. A diff of what
  a pull would bring is `Tab::Diff { rel, rev: Some(Repo::incoming_rev()) }` (the rev is
  `notes_core::git::INCOMING`: notes-git reads `merge-base..tip` when it compares, again
  with every reading of the repository, and nothing once nothing waits; `tab_title`
  says `Note.md (incoming)`, `diff_about` the line under the title, `diff_file_opens`
  whether the file can be opened from it — not where it is not in the vault). Where the
  bridge copies the incoming rows, a tap on one should open that diff as the Git sheet
  opens other diffs.
- The two settings of step 1 (`Pref::GitAutoFetch`, `Pref::GitFetchMinutes` in the core)
  have no counterpart in the bridge's own `Pref` enum (`notes-ios/src/command.rs`), which
  lists its prefs one by one: the switch of the settings page below needs
  `Pref::GitAutoFetch` added there (and in its mapping back from the core). The interval
  stays the desktop's.
- Step 5 changed nothing in `notes-ios`. The docs say what holds on iOS today:
  `PRIVACY.md` says the iPhone and iPad app checks the remote by itself and has no switch
  for it yet; `docs/features/git.md` describes the window and the terminal only, and
  `docs/advanced/iphone.md` and `IPHONEGAP.md` say nothing of remote changes yet. Bring
  these up to date with step 6.
- Whatever later steps add to `notes-ios` in the same smallest way (new `Command`, `Effect`
  or `Pref` variants, new fields the bridge copies) is listed here by the step that adds it.

### How it is to be built

**Bridge (`crates/notes-ios`, then `apple/generate_bindings.bash`).**

- `TreeRow.mark: Option<GitMark>`-style value for `Mark` (replacing `change`/`changed`
  where they colour), `GitView.incoming`, `GitView.clashes`, `GitView.checking`,
  `GitView.checked`, `GitView.check_failed`.
- `Command::GitCheck`; `Effect::GitIncoming { commits, files, clashes, upstream }`.
- `NotesApp::foreground()` runs `check(announce: true)` (with `git_auto_fetch` on). The
  startup check comes from the core. No timer: a check runs at start, on foreground and on
  the gesture only (the system stops git about 30 s after the app is left).
- Tests in `src/tests/git.rs`: foreground checks and announces; rows carry the marks.

**Swift (`apple/Sources/App`).**

- `Workspace`: `Asked.question(.incoming(commits, files, clashes))`, raised by
  `Effect::GitIncoming`; one alert for start, foreground and the gesture (`Asks` in
  `Git.swift`): **Pull** (`.gitPull`), **Show changes** (opens the Git sheet), **Later**.
  Without a possible pull (`!git.canPull`): the commit-first message, and no **Pull**.
- `Sidebar` (`NotesVaultApp.swift`): `.refreshable { await store.check() }` on the file
  `List`; `check()` runs `.gitCheck` and returns when `git.checking` is false again. When
  nothing waits, it ends silently.
- `TreeLine`: `↓` in blue, `↕` in red (`GitLetter`), the folder's dot in the colour of
  its mark. `GitPanel`: the checked line and the two groups. The branch button that
  opens the Git sheet carries `↓n`.
- Settings page: the switch **Check the remote in the background** (no interval).
- UI tests in `apple/Tests/UI/GitTests.swift` (with `TestHooks`): the alert at start and
  on foreground, the gesture, pull from the alert, row marks.
- `IPHONEGAP.md` (no periodic check; the alert in place of the card),
  `docs/advanced/iphone.md`, screenshots (`apple/sim.bash`).

## 10. Decisions (confirmed)

1. Red means a conflict to expect: the file is incoming and changed here, in commits not pushed or uncommitted.
2. Periodic checks never open the notice; only start, the command (and on iPhone: foreground, the gesture) do.
3. On by default, every 5 minutes, the interval configurable, one setting for all vaults.
4. Red for a clash in the tree, although red is `D` (deleted) in the Git panel.
