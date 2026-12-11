# edtui, a fork kept in this repo

**This is a fork that is maintained here, not a patched copy that follows upstream.** It began
as the crate named below; the changes listed (a vim grammar of its own, a rewritten wrap, undo,
paste) are too many to carry from one upstream version to the next as a patch. Fixes are made
here. A new upstream version is taken only if something in it is needed, and then by hand.

This is [edtui](https://github.com/preiter93/edtui) **0.11.9** (crates.io), MIT licensed
(`LICENSE.md`, © Philipp Reiter), with patches. NotesVault's terminal editor
(`crates/notes-tui`) uses it through `[patch.crates-io]` in the workspace's `Cargo.toml`; the
dependency there stays `edtui = { version = "0.11.9", default-features = false }`. It is not a
workspace member (`exclude`): its own tests run with

```sh
cargo test --manifest-path vendor/edtui/Cargo.toml
```

Kept from the crate: `src/`, `LICENSE.md`, and `Cargo.toml` (written anew from upstream's
`Cargo.toml.orig`). Left out: the assets, examples, resources, CHANGELOG, cliff.toml, README
and CI files, none of which the build needs.

## What is changed, and where it comes from

1. **Word-boundary soft wrap** — from the `edtui-tnotes` fork (crates.io `edtui-tnotes` 0.11.7,
   "edtui 0.11.7 with word-boundary soft wrapping"): `src/view/line_wrapper.rs` (rows break
   after the last blank that fits, a longer word at the last char; one `break_points` for
   rendering, scrolling and the mouse), the row count in `src/state/view.rs`, the cursor on a
   hanging blank in `src/view/internal.rs`. Taken as the fork has it.
2. **Counts** (`3j`, `5x`, `2dd`) — upstream pull request
   [#72](https://github.com/preiter93/edtui/pull/72): `Execute::set_count`, the count prefix in
   `KeyEventHandler`, `set_count` on the counted actions.
3. **`r{char}`** — upstream pull request [#71](https://github.com/preiter93/edtui/pull/71):
   `ReplaceChar(Option<char>)` filled by the next key. (Its key `r` is bound to NotesVault's
   `Replace` now, which also takes a count and works in visual mode; `ReplaceChar` stays.)
4. **NotesVault's own changes** (each marked "NotesVault" in the code):
   - *Wrap*: all blanks at a break hang at the row's end (tabs too), and a line ending in
     hanging blanks gets an empty last row for the cursor after them; `LineWrapper::position`
     and `col_at` map chars to screen cells from the same break points. The cursor is placed
     with them (`src/view.rs`), and the view keeps the cursor's *screen row* in sight
     (`update_viewport_vertical_wrap`, which upstream did by text lines and could leave the
     cursor on a row cut off below); a line taller than the view is scrolled within
     (`ViewState::top_skip`, also in the mouse mapping).
   - *Vim's grammar* (`src/actions/vim.rs`, `src/actions/vim/`, keys in
     `src/events/key/grammar.rs`, laid over upstream's table): motions (`h j k l`, `gj gk`,
     `w W b B e E ge gE`, `0 ^ _ $ | g0 g$`, `gg G` with a count, `f F t T ; ,`, `%`, `{ }`,
     `H M L`), operators `d c y > < g~ gu gU` over any motion or text object (`iw aw iW aW ip ap`,
     brackets `( [ { <` and `b B`, the quotes `"`, `'` and backquote) with vim's rules (exclusive, inclusive,
     linewise, `cw` as `ce`, an exclusive motion ending in column 0), counts before and after the
     operator (`2d3w`), `dd cc yy >> << g~~ guu gUU`, `x X s S C D Y r ~ J gJ p P` with counts,
     visual mode operators (`d x c s y > < ~ u U J r`, `X D C S R Y` linewise), text objects in
     visual mode, `o`, `v`/`V` switching, `gv`, scrolling `Ctrl-d Ctrl-u Ctrl-f Ctrl-b
     PageDown PageUp zz zt zb` by screen rows.
   - *`.`*: the last change with its count (`3.` replaces it), and the insert session it began
     replayed as the actions done in it (`insert_recording: Vec<Action>`, not a string), so
     Backspace, arrows, pastes and the host's own edits (`EditorState::host_edit`) repeat too.
     A change that changed nothing is not recorded. A visual change repeats on as many lines
     (or chars of one line).
   - *Undo*: an insert session is one undo step (`insert_captured`; upstream took one per
     Backspace and per `o`), a new change drops the redo stack, and `u`/`Ctrl-r` skip steps
     that changed nothing.
   - *Host hooks*: `EditorState::host_edit` (an edit of the application, recorded as above)
     and `EditorState::set_line_shift` (how `>>`/`<<` shift a line; a tab by default);
     `KeyEventHandler::pending` and `reset` (the keys typed of a sequence not complete yet,
     dropped again: the host takes `gt`/`gT` after edtui's `g`).
   - *Lines taken out in one move* (`remove_rows` in `src/actions/vim.rs`): deleting, changing
     or joining many lines moves the lines after them once, not once per line.
   - *Bounds on counts* (`src/actions/vim.rs`): a count is at most `MAX_COUNT` (999 999; one
     typed, both counts of `2d3w` multiplied, or given to an action directly saturates there,
     as vim's does at its own limit), so the cursor arithmetic cannot overflow and nothing
     repeats without end. An edit whose count would add more than `MAX_GROWTH` (2^20) chars
     and line breaks (`p`/`P` with a count, the count of `.` on a put, upstream's
     `LineBreak`/`AppendNewline`/`InsertNewline`) or shift lines more than `MAX_SHIFT` (100)
     times (visual `>`/`<`) is not done at all: text, cursor and undo history stay. A put
     without a count is not limited. Lines put by count go in with one move of the lines
     after them (`insert_rows`).
   - *A paste in insert mode* (`events/paste.rs`, `InsertText`) is typed text: at the cursor,
     the cursor after it, part of the session's undo step and of what `.` replays. Upstream
     put it as `p` does (after the cursor's char, or as whole lines below). In normal mode
     it is put as `p` puts it (`Put`): upstream's `Paste` put whole lines above the last line
     where the cursor was on it. Visual mode is as upstream.
   - *The kind of what the clipboard holds* (`ClipboardTrait::charwise`, false unless the
     host's clipboard says otherwise): a text that begins with a line break is whole lines
     to `p`/`P` (as `yy` leaves it there) unless the clipboard says it is characters, which
     the host does for a text it copied itself; then it is put at the cursor, line break
     and all, also by `.` and with a count.
   - *Word chars* are Unicode letters and digits, in the new motions and in upstream's
     `CharacterClass` (insert mode's `Ctrl-w`, `Ctrl-←/→`), which took only ASCII and stopped
     at every other letter; `normalize_shift` takes Shift from the char (`$` with Shift, `G`
     without).
   - *Keys without a meaning* (`events/key/input.rs`): a key edtui does not know (an F key,
     Shift-Tab…) is `KeyCode::Other`, bound to nothing; upstream's conversion panicked on it
     (`unimplemented!`).
   - *Features removed*: `arboard`, `syntax-highlighting`, `system-editor` and `arbitrary`, with
     their code (`clipboard/arboard.rs`, `view/syntax_higlighting.rs`,
     `actions/system_editor.rs`): no system clipboard, no syntect. `mouse-support` stays (on in
     this crate's own build, off in NotesVault's).

Upstream's own tests are all kept and pass; the new code is tested in
`src/actions/vim/tests.rs` and `src/view/line_wrapper.rs`.

## If a new upstream version is ever needed

Not routine (see the top). What was changed is the difference between this folder and the crate as published:

```sh
diff -ruN ~/.cargo/registry/src/*/edtui-0.11.9/src vendor/edtui/src > edtui.patch
```

(`cargo fetch` with `edtui = "=0.11.9"` in any manifest puts 0.11.9 there.) For a new version:
copy its `src/` and `LICENSE.md` here, apply `edtui.patch` (`patch -p? -d vendor/edtui`), fix
what does not apply (where upstream merged #71 or #72, drop those hunks), carry
`Cargo.toml`'s version and dependencies over, then run this crate's tests and NotesVault's
(`cargo test --workspace`; `cargo tree -d` must show one `ratatui-core` and one `crossterm`).
