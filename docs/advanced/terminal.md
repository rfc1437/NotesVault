# The terminal app

Notes Vault also runs in a terminal. It is meant for a vault on a machine you reach over SSH,
and for everyone who would rather stay in the terminal.

```sh
notes-vault-tui [VAULT_DIR]      # the terminal program
notes-vault --tui [VAULT_DIR]    # the same, from the window's program
```

Without a folder it opens the vault that was open last.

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
 ▾ Notes                │                                                  │ Study notes
     Meeting            │ ▌ ▾ Remember                                     │   See [[Ideas#Ideas]]…
 ▾ Projects             │ ▌ Write good ideas down right away.              │ Welcome
     Garden planner     │                                                  │   - Link notes by typ…
     Household budget   │ Idea   │ Status                                  │
     Move 2027          │ ───────┼────────────                             │ Unlinked mentions  0
 READ   ? keys                                         5 backlinks  50 words  253 characters  vault
```

## One app, two faces

The terminal app and the window are the same app underneath. They work on the same files in
the same way and share the settings, the list of vaults, the open tabs, the bookmarks and the
[workspaces](../user-interface/workspaces.md). You can use the window at your desk and the
terminal over SSH on the same vault.

## Getting around

A note opens in the reading view. `i` or `e` edits it in a vim-style editor; `Esc` returns to
reading.

| Key | Does |
| --- | --- |
| `?` / `F1` | Shows all keys for where you are |
| `q` | Quits, saving first |
| `Tab` / `Shift-Tab` | Next / previous panel: file tree, note, right sidebar |
| `Ctrl-o` | Quick switcher |
| `:` / `Ctrl-p` | Command palette |
| `S` | Search in all files |
| `j` `k` `h` `l`, `gg` `G`, `Ctrl-d` `Ctrl-u` | Move, in every list and view |
| `n` / `N`, `Enter` | Next / previous link, task or property; follow, tick or edit it |
| `i` / `e` | Edit the note |
| `gt` / `gT`, `x` | Next / previous tab, close the tab |
| `B` / `O` | Backlinks / outline in the right sidebar |
| `u` / `d` | In the trash tab (**Open trash**, `Enter` on an item): restore it / delete it for good |

`notes-vault-tui --keys` prints the complete table.

## What is different

The terminal shows text. Compared with the window:

- **Editing** is the vim-style editor on the Markdown text; there is no Live Preview.
- **Bases** are shown as tables and are not edited. **Canvases** are shown as an outline.
- **The graph view, pictures, PDFs and audio** are not shown.
- **The trash** is a picker (**Open trash**); `Enter` shows an item read-only in a tab of its
  own, a note as in the reading view, a folder as its files, another file as its size and date.
- **Text and data files** (`txt`, `json`, `xml`, `yaml`, `csv` and the like) are shown: their
  lines in colours, a CSV file as a table, an HTML file as its source, a workbook (`xlsx`,
  `ods`) as the tables of its sheets, a document (`docx`) as its text, a
  presentation (`pptx`) as an outline of its slides. `v` switches between the formatted view and the
  file as it is written. A file cut by a limit of the settings is shown whole by the command
  **Load the whole file**. See [Text and data files](../features/text-and-data-files.md).
- **A file of any other kind** opens as a box with its name, size and date. It is not handed
  to another program: that might run on another machine than you.
- **What waits on the git remote** ([remote changes](../features/git.md#remote-changes)) is an
  item of the status line before the vault's name (`↓3`), and the notice is a question
  (`y` pull, `s` show changes, `n` later), where the window has a chip and a notice card.
- **Split panes, extra windows, the web viewer, slides and export to PDF** are not there.
- **Web links** are not opened, because the browser may be on another machine; the status bar
  shows the address instead. The same goes for **Open online documentation**.

The full list, area by area: [TUIGAP.md](../../TUIGAP.md). `notes-vault-tui --keys` prints all keys.

## Over SSH

The terminal program needs nothing but the terminal. Copied text goes to the clipboard of the
machine you sit at, where the terminal allows it (OSC 52; inside tmux, `set -g set-clipboard
on`). If the connection is lost, pending changes are saved before the program ends.

On Windows, start `notes-vault-tui.exe` rather than `notes-vault --tui`, so the shell waits for
it.
