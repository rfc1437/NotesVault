# Git integration: implementation plan

Git inside the app, in-process with `git2` (libgit2): status, commit, fetch, push, pull with
merge, history and diffs, in the GUI and the TUI, with the agent as helper where git gets hard.

Tasks are numbered (`G1`…) so code comments can point at them, as with the agent plan before.

## Rules that hold for every task

- **Nothing is lost on a mutation.**
  - Every checkout uses the safe strategy; force is used in one place only (abort of a merge
    that started from a clean worktree, G9).
  - Before commit, pull or merge the app saves every open edit; if one cannot be saved, the
    operation does not start.
  - Pull only starts from a clean worktree (the panel offers "commit first"), so an aborted
    merge always has a state to go back to.
  - A push is only reported done when every ref was accepted (`push_update_reference`), not
    when the call returned.
- **Nothing blocks the UI.** Every git call runs on a worker thread; results come back over a
  channel and `core.wake`, taken in once a frame (the pattern of `notes-script` and
  `notes-agent`). Network work reports progress and can be cancelled.
- **Core and UI stay apart.** Frontends send `Command::Git*` and draw plain data; only
  `notes-git` knows `git2`.
- **Tests never touch real storage**: temp repos with a local bare remote, the in-memory secret
  store.
- Every action the user can take gets a palette entry in GUI and TUI; gaps go to `TUIGAP.md`;
  docs in `docs/features/git.md`, linked from the README, with new screenshots.

## Architecture

| Piece | Where | What |
|---|---|---|
| Contract | `crates/notes-core/src/git.rs` | `git::Host` trait (as `agent::Host`), plain data: `State`, `FileChange { rel, kind }`, `Kind { Added, Modified, Deleted, Renamed, Conflicted }`, `Commit`, `FileDiff { hunks, binary }`, `Problem`. `Core.git: Option<Box<dyn git::Host>>`, pumped in `Core::tick`. |
| Engine | new crate `crates/notes-git` | `git2` (`default-features = false, features = ["https"]`, version pinned). Worker thread, auth, all repository work. `notes_git::install(core)` in both frontends. |
| Secrets | `crates/notes-core/src/secrets.rs` | The store of `notes-agent/src/key.rs` moved here and keyed by account (`agent-api-key`, `git:<host>`); the test store becomes a keyed map. |
| Agent | `notes-agent` | Git tools that call `core.git` (no dependency on `notes-git`), two new permission kinds, a one-shot completion on `agent::Host`. |
| Frontends | `src/git.rs`, `crates/notes-tui/src/git.rs` | Panels, diff tab, dialogs. |

The repository is found with `Repository::discover` from the vault folder. Where the vault is
a subfolder of a larger repository, status, commit and log are limited to the vault's path.

## Tasks

### Phase 1: read-only (no mutation, no network)

- **G1 Crate and contract.** `notes-git` with `git2`; the `git::Host` trait and data types in
  the core; worker thread with a job queue (newer status requests replace older ones).
  Check the build on macOS, Windows and Linux (Linux links the system OpenSSL).
- **G2 Status.** Status of the vault (untracked files included, `.gitignore` respected), plus
  branch name, upstream, ahead/behind and "merge in progress". Refreshed after file changes,
  after changes below `.git` (the watcher sees them today and drops them: let those through
  as "git changed"), and after every own operation; debounced.
- **G3 Colours.** `added`, `modified`, `deleted`, `conflict` in the GUI's `Pal` and the TUI's
  theme, for both light and dark. One mapping `Kind → colour` per frontend, used by the tree
  and the panel alike.
- **G4 File tree marks.** `tree_row` (GUI) and `tree` (TUI) colour a changed file's name; a
  folder with changes inside takes the colour of `modified`.
- **G5 Git panel, read side.** `RightView::Git` in both frontends: branch and ahead/behind on
  top, then the changed files grouped as conflicted / changed / added / deleted, each with its
  letter (`M`, `A`, `D`, `R`, `!`) in its colour. A click opens the diff (G7). In a folder
  that is no repository: "Initialise repository" (G8).
- **G6 Log panel.** `RightView::History` for the file shown: commits that touched it (date,
  author, first line), newest first, loaded in pages off-thread (libgit2 has no fast
  path-limited log: each commit is compared with its parent). Renames are not followed in
  this version. A click opens that commit's diff of the file (G7).
- **G7 Diff tab.** `Tab::Diff { rel, rev }` (`rev` none: worktree against HEAD; else a commit
  against its parent), not kept across sessions (as `Tab::Output`). Hunks with line numbers,
  added/removed lines in the G3 colours, a toggle between one column and side by side (the
  choice is a `Pref`). Side-by-side rows are paired in the core so both frontends share it.
  TUI: side by side from a width where two columns are readable, else one column. Binary
  files: a line saying so.

### Phase 2: local mutation

- **G8 Commit.** `Command::GitCommit { message }`: save all, stage everything of the vault
  (adds, changes, deletions), commit. Name and e-mail come from git's config; where they are
  missing, the panel asks once and writes them to the repository's config. Also
  `GitInit` (init only: the panel then lists every file as added, and the first commit is an
  ordinary one) and `GitSetRemote { url }` so a vault can start from nothing.
  The panel gets the message field and the Commit button; TUI: a prompt.
- **G9 Merge machinery.** `merge_analysis` after a fetch: up to date / fast-forward (safe
  checkout, then move the ref) / merge. A merge is first tried in memory
  (`merge_commits`): without conflicts it is done for real and committed; with conflicts it
  is written to the worktree (markers, `MERGE_HEAD`) and reported as `State::Merging`.
  `GitResolve { rel }` stages a resolved file, `GitCommit` concludes the merge once none is
  left, `GitAbortMerge` goes back to the commit before (after a confirm).
  Tests: every branch above, an interrupted merge re-opened, abort.

### Phase 3: network and authentication

- **G10 Fetch, push, pull.** `GitFetch`, `GitPush` (sets the upstream on the first push),
  `GitPull` (fetch + G9). Progress in the panel, cancel, timeouts. A rejected push
  (remote is ahead) offers a pull. Proxy from git config/system (`ProxyOptions::auto`).
  Panel buttons: Fetch, Pull, Push, with the ahead/behind counts.
- **G11 Credentials.** The credentials callback offers, once: what the remote's address
  carries, then the sign-in stored for the host. When that fails
  the operation ends with `Problem::NeedsAuth { host }`, the frontend shows the sign-in
  dialog (G12), and the operation is run again. A credential that was rejected is never
  offered twice (no loop), and a stored one that fails is flagged, not silently deleted.
  Git's credential helpers are not run (see "Not in this version").
- **G12 Token and user/password.** Dialog (GUI modal, TUI prompts): user name + password, or
  a token alone. Kept in the system's password store under `git:<host>`; on Linux without a
  Secret Service the same fallback as the agent's key, with the same warning.
  For GitHub (github.com and GitHub Enterprise) the dialog says that a personal access
  token is what is asked for, and that it may need authorising for SSO.

### Phase 4: the agent

- **G13 One-shot completion.** `agent::Host::ask_once(system, prompt)` → text, off-thread
  (the path `summarise` uses today), delivered through `pump`.
- **G14 Commit message suggestion.** When the panel is shown with changes and an empty
  message field, the agent is asked for one line from the diff summary (file list and a
  bounded diff). The field shows it as pre-filled text the user can edit; no endpoint or an
  error: the field stays empty, silently. Never re-asked while the user types; asked again
  only when the set of changes differs.
- **G15 Git tools for the agent.**
  - reading (no permission): `git_status`, `git_diff` (file, optional revision),
    `git_log` (optional file), `git_show` (a file at a revision, or a conflicted file's
    ours/theirs/base);
  - changing (new kinds in `allow::Change`): `Change::Git` for `git_resolve`, `git_commit`,
    `git_abort_merge`; `Change::GitRemote` for `git_fetch`, `git_pull`, `git_push`.
  - Conflicted files are edited with the existing `edit` tool. Outputs bounded as the other
    tools'. A short section in the preamble says when to use them.
- **G16 Problem dialog with "Start chat".** Every git failure becomes `Effect::GitProblem
  { title, detail }` instead of the error toast: GUI modal, TUI question overlay, both with
  *Start chat* and *Close*. `Command::GitChat`: a new agent session (the running one stays
  kept), a first message with the operation, the error text and the status, shown as
  `Tab::Agent` in the main area.
- **G17 Merge conflicts with the agent.** A pull that ends in conflicts tells the user
  ("3 files conflict. The agent will propose a resolution; nothing is committed without your
  yes.") and starts a session as in G16 with the list of conflicted files. The agent reads
  both sides (`git_show`), edits, marks resolved and commits, each step asked for through
  the existing allow/deny flow, so the user sees and steers it. The panel keeps *Abort merge*
  available the whole time. Without an endpoint the conflicted files are listed for manual
  resolution, with *Mark resolved* per file.

### Phase 5: finish

- **G18** Palette entries (Git: Commit, Fetch, Pull, Push, Show changes, Show file history,
  Abort merge, Sign in), settings page "Git" (stored sign-ins with *Forget*,
  diff layout), German strings, `docs/features/git.md`, README, screenshots,
  `TUIGAP.md`.

## Order and size

Phases are in dependency order and each ends in something usable: 1 gives colours, panel,
history and diffs; 2 local commits; 3 sync; 4 the agent. G1–G7 and G9 carry most of the work.

## Not in this version

Branch switching and creation, staging single files or hunks, discarding changes, stash,
rebase, clone from inside the app, SSH remotes, git's credential helpers (running one safely
needs a deadline, a way to stop it, no prompt of its own and no trust in the repository's
config: the app's own stored sign-in is used instead), GitHub sign-in in the browser (OAuth), submodules, following renames in the log,
word-level diff highlights. Git LFS is not supported by libgit2 out of the box: a repository
whose `.gitattributes` uses it gets a warning in the panel.

## Decided

- GitHub remotes sign in with a token, as every other remote; no browser sign-in for now.
- Linux links the system OpenSSL (needs `libssl` on the machine).
