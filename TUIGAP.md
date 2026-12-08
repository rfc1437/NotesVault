# Notes Vault in the terminal: what it does and what it does not

The terminal frontend (TUI) runs Notes Vault in a terminal, for a vault on a machine you reach
over SSH as much as for one at hand. Start it with either of

```sh
notes-vault-tui [VAULT_DIR]      # the terminal program alone (no window libraries needed)
notes-vault --tui [VAULT_DIR]    # the same app, from the window's program
```

Without `VAULT_DIR` it opens the vault that was open last. `--keys` prints the key table
below, `--help` and `--version` what they say. In the app, `?` (`F1` in the editor) shows the
keys and `q` quits, saving first.

Both frontends are thin shells over the same core (`crates/notes-core`: `app::Core`,
`command::Command`, `vault::Vault`). Opening, saving, renaming, linking, searching, Bases
formulas, snapshots and the settings are the core's in both, so the files they write are the
same. The two share the settings, the list of vaults, the open tabs and the saved layouts
(`settings.json` in the app's data folder). What differs is only what each can show and how
it is driven.

This document lists, area by area, what the terminal supports. It was written from the code
(`crates/notes-tui`) and checked by running the terminal program on the sample vault; where a
row says what the screen shows, the words are quoted from the code. The key reference at the
end is generated from the key table (`notes-vault-tui --keys`).

**Supported** works as in the window. **Partial / different** works, but differently or in
part: the row says how. **Not supported** is not there: the row says what is shown instead and
whether that is a limit of a terminal or something not built yet.

## Summary

| Area | Supported | Partial / different | Not supported |
| --- | --- | --- | --- |
| Writing | Markdown in the reading view (headings, emphasis, lists, tasks, quotes, callouts, code, tables, links, tags, footnotes, math as text); autosave; reloading changes made outside, with the conflict question; templates; note composer (merge, extract) | Editing is a vim-style editor on the Markdown source (no Live Preview); link and slash completion; find but no replace; folding in the reading view only; properties edited as one line of text each | Mermaid diagrams (a line names them); hover previews; Format/Insert menus; dropping or pasting files; slides; speech |
| Organizing and finding | File tree with new, rename, delete to `.trash`, bookmarks; tabs with back/forward and the session restored; full-text search; quick switcher; command palette; backlinks, unlinked mentions, outgoing links, tags, outline; daily, unique and random notes; aliases | Moving a file is a picker (`m`), not a drag | Reordering tabs |
| Bases | Every view computed by the core: filters, formulas, sorting, grouping, limits, summaries; new base, insert base | Read-only text tables: cards, list and kanban views are shown as tables, a map view as the table of its rows; embedded bases show one view, narrowed to the width | Editing cells, filters, views or properties of a base; selecting and copying cells; the map itself |
| Canvas | New canvas; file and link cards followed | A canvas is shown as a read-only outline of its cards and arrows | Its layout, and any editing of cards or arrows |
| Graph | | | The graph view: a placeholder box |
| Media / PDF | Text and data files (`txt`, `log`, `json`, `xml`, `yaml`, `yml`, `csv`, `tsv`): lines in colours, JSON and XML formatted, CSV as a table; the other view with `v`. Workbooks (`xlsx`, `xls`, `ods`): every sheet as a table. Documents (`docx`) and presentations (`pptx`): their text | Embedded pictures, PDFs, audio and other files are a line that names them; an embedded text file shows its first lines or rows; long files are listed up to a limit | Showing pictures (SVG too) and PDFs, playing audio: a placeholder box |
| Vaults & settings | Switching, opening, creating vaults and taking them off the list; the preferences of a vault (its folders, its own git sign-in); saved layouts; the language | The settings a terminal can use, as a picker; the vault preferences are a picker too (**Vault preferences…**, or **Preferences…: name** in **Manage vaults**), with a prompt for each folder and two for a sign-in | Colours, themes, fonts, zoom, the ribbon, custom hotkeys, the web viewer setting |
| Git | Coloured changes, the Git panel, commit, init, remote, fetch, pull, push with progress and cancel, sign-in, merge, resolve, abort, the agent's help, the history of a file, diff tabs, every **Git: …** command of the palette, the git settings | Keys in the panel where the window has buttons; the commit message is one line; a diff wraps long lines and is side by side from 100 columns on; sign-in and identity are two prompts each; the settings are entries of the settings list | |
| Scripts | Running a script in the sandbox, stopping it, the output tab as Markdown with links, the question before renaming, moving and trashing | Editing is the vim-style editor on the plain text (indentation kept, no syntax colours) | |
| Recovery | File recovery: browse, show, restore, copy snapshots; snapshot settings | | |
| Platform | Linux (run here); hangup and terminal loss save pending edits; Ctrl-z suspends (Unix); mouse clicks and the wheel; `NO_COLOR` | Windows and macOS: compiled for Windows only, run on neither (see Platform); the clipboard is OSC 52, write-only | `notesvault://` links; split panes, stacked tabs, extra windows, the menu bar, the web viewer |

## Writing

- **Supported — reading view.** A note opens in the reading view: headings, bold, italic,
  strikethrough, highlight, inline code, bullet, numbered and task lists, quotes, callouts
  (folded or not), code blocks in a frame (without syntax colours), tables (columns narrowed
  and wrapped to fit), horizontal rules, wiki and Markdown links, `#tags`, footnotes
  (`[^1]` numbered, inline `^[…]` shown in parentheses after the mark), math (`$…$`, `$$…$$`)
  as Unicode text, as the window does. A note that could not be read is shown as far as it
  was read, under `"“{}” could not be read. It is shown as far as it was read, and stays untouched: it cannot be edited."`
- **Supported — links and tasks.** `n` and `N` move from link to link (and task box and
  property), `Enter` follows a wiki link (making the note where there is none), checks or
  unchecks a task, or edits a property. A web link is not opened (the browser could be on
  another machine than you): the status bar shows `"Web link:"` and the address.
- **Supported — embedded notes** (`![[Note]]`, `![[Note#Heading]]`, `![[Note#^block]]`) are
  shown in place, one level deep as in the window; deeper ones are a line that names them.
  An embedded canvas is its outline, an embedded base its view (see Bases).
- **Partial — editing.** `i` (insert mode) or `e` (normal mode) edits the note in a vim-style
  editor (edtui, a patched copy in `vendor/edtui`), on its Markdown source with headings, links,
  code and tags coloured. Long lines wrap at words (a word wider than the column at its
  characters); the text itself is not changed. There is
  no Live Preview and no Source mode of its own: the window's two editing modes are both this
  editor here, and the setting "Default editing mode" only affects the window. `Esc` in normal
  mode goes back to the reading view. In insert mode `Enter` continues a list, task or quote and
  `Tab`/`Shift-Tab` indent and outdent a list item, as in the window (and `>>`/`<<` in normal
  mode shift a line the same way). Smart quotes, smart dashes and text replacement apply as
  set. The vim keys are listed with the editor's keys below; what they lack is under Known
  limitations.
- **Partial — completion.** `[[` offers notes, aliases, files and, after `[[Note#`, the
  note's headings; `/` at the start of a word offers the core's slash commands (headings,
  lists, task, quote, callout, code block, table, divider, math block, Mermaid diagram,
  footnote, internal link, embed, bold, italic, highlight, base, today's date, current time).
  It is a list under the cursor (over it where there is no room below), taken with `Enter` or
  `Tab`; in a low terminal it shows the entries around the one moved to. An entry wider than
  the note is cut with `…`.
- **Partial — find.** `/` in the reading view finds in the note shown (as vim's and less's
  `/`), with the matches marked and counted; in the editor vim's `/`, `n`, `N` search the
  buffer. There is no replace (the window's
  "Search and replace in current file" is not in the palette).
- **Partial — folding.** `za` folds or unfolds the heading, list item or callout at the top of
  what is shown (vim's key), `Z` folds or unfolds all, `zM` folds all, `zR` unfolds all (also
  "Fold all headings and lists" and "Unfold all headings and lists" in the palette); `zz`,
  `zt`, `zb` put the link selected in the middle, at the top, at the bottom. Folds apply to the reading view; the editor shows all
  lines. Fold more / fold less by level is not there.
- **Partial — properties.** The front matter is shown typed (lists, tags, dates as the window
  writes them, checkboxes). `n`/`N` move to a property; `Enter` ticks a checkbox at once and
  asks for anything else as one line of text: a list or tags as their items between commas, a
  date as `YYYY-MM-DD` (no calendar), a date-time and a number as plain text (a number is not
  checked). `P` adds a property (its value asked next), `T` gives the property selected another
  type, `d` removes it (asked first). Refused, with the reason in the prompt or the status bar:
  a value the editor does not understand (`"This property cannot be edited here."`, as the
  window leaves such parts as they are), a date that is not `YYYY-MM-DD`, any property of a
  note that could not be read. Properties of an embedded note are shown but cannot be moved to.
- **Supported — saving.** Edits go to the core at once and are saved shortly after typing
  (`Ctrl-s` saves now). In the editor the status bar says `saved`, `● unsaved` or `● held` (the
  note changed on disk too, and its save waits for the answer below). Line endings are the
  core's rule, as in the window: a note is saved with the line endings its file has (`\r\n` or
  `\n`; where they are mixed, the kind most of its lines have), and the editor shows no `\r`.
  A note that is not edited is never written.
- **Supported — changes made outside.** The vault is watched as in the window; open notes are
  reloaded in place (the editor keeps its line and column, drops a visual selection, and starts
  its undo history anew). Where a note changed on disk while it was edited here, the dialog
  "File changed on disk" asks: `r` reloads, `o` overwrites; no other key is taken meanwhile.
- **Supported — templates and the note composer.** "Insert template" (inserted after the
  editor's cursor line, or at the end in the reading view); "Note composer: Merge current file
  with another file…"; "Note composer: Extract current selection" (select in the editor with
  `v` or `V`, then `:` for the palette; elsewhere it says `"Select text in the editor first (v, V)."`).
- **Not supported — Mermaid diagrams** (terminal limit; a text rendering is not built). A line
  stands for the diagram, e.g. `▢ diagram: mermaid flowchart (2 boxes, 1 arrow)`.
- **Not supported — hover previews** (a terminal has no hover).
- **Not supported — the Format and Insert menus** (not built). The slash commands cover
  headings, lists, callouts, code, tables, math, footnotes, links and the date and time; bold
  and the rest are typed as Markdown. Inserting an attachment from a file dialog is not there.
- **Not supported — dropping or pasting files** (terminal limit: a terminal pastes text only).
  A paste is inserted as text into the editor or the line typed into.
- **Not supported — slides** (not built; a full-screen text presentation would be possible)
  and **speech** (the window's Edit ▸ Speech).

## Organizing and finding

- **Supported — the file tree.** Folders open and close (`h`, `l`, `Enter`, `Z` for all; `l`
  on a file opens it and goes to the note, `h` there comes back);
  `a` makes a note and `A` a folder in the folder selected, named at once; `r` (or `F2` for
  the file shown) renames, and links to a renamed note are updated by the core; `d` moves to
  the vault's `.trash` after asking; `b` bookmarks; `f` reveals the file shown in the tree.
  Files that are not notes carry their extension as a badge (`CANVAS`, `BASE`, `PDF`…).
- **Partial — moving files.** `m` opens a picker of the folders to move the file or folder
  into (links with folder paths follow, as in the window). Dragging is not there.
- **Supported — tabs and history.** `Ctrl-t` new tab, `gt`/`gT`, `]`/`[` or
  `Ctrl-PgDn`/`Ctrl-PgUp` next/previous (`gt`/`gT` in the editor's normal mode too), `x` or
  `Ctrl-w c` close, `H`/`L` or `Alt-←`/`Alt-→` back and forward. The open
  tabs are the window's: what one frontend leaves open the other opens next time.
- **Not supported — reordering tabs** (not built: the core has the command, no key calls it).
- **Supported — search, quick switcher, command palette.** `S` (and `/` anywhere but the
  note, where `/` finds in it) searches all files (results
  with their lines, `#tag` finds a tag), `Ctrl-o` is the quick switcher (aliases included; a
  name that is no note offers to create it), `:` or `Ctrl-p` the command palette, which lists
  the core's commands under the window's names with their terminal keys.
- **Supported — the right sidebar** (`B`, `O` for the outline): backlinks with the line they
  are in and unlinked mentions, outgoing links (missing ones and folders marked), all tags with their
  counts (a tag opens the search), the outline (a heading scrolls to it), git (the branch
  and the changed files of a vault in a repository; **Git: Show changes** in the palette
  shows it, `Enter` shows the changes of a file, `c` asks for a message and commits all
  changes, `f` fetches, `p` pulls and `P` pushes (with a line that says how far a transfer is, and `X`
  to cancel it), a remote that asks who is there is answered in two prompts (the user name, then the
  password or token, typed unseen; **Git: Sign in…** and **Git: Sign out** in the palette),
  **Git: Merge upstream** merges the upstream, and while a merge is in progress `r`
  marks the selected file as resolved, `c` concludes it and `A` aborts it after a question, `Enter` in a vault without a repository makes it one), the history of the file shown (its commits
  with date and author; **Git: Show file history**, `Enter` on a commit shows what it
  changed, on **Show more** it reads on). The changes of a file are a tab of their own, read
  as a page: `v` switches between one column and side by side (from 100 columns on; narrower,
  one column whatever is set), `o` opens the file. Long lines are wrapped, where the window
  scrolls sideways. `h`/`l` switch views;
  `l` in the note goes there (`Ctrl-w l`), `Ctrl-w h` or `Esc` back.
- **Supported — bookmarks** in the left sidebar (`M`): open, rename, move, remove. `F`, `S`
  and `M` show the left sidebar on its views and hide it again (`Ctrl-b` is vim's page up
  here; "Toggle left sidebar" is in the palette).
- **Supported — daily notes, unique notes, random note, templates with `{{title}}`,
  `{{date}}`, `{{time}}`**, from the palette (the core makes them).
- **Supported — aliases** in links and the quick switcher.

## Bases

- **Supported — computing.** A `.base` file opens in its tab as the view the core computes:
  filtered, sorted, grouped, limited, with formulas and the summary row. `>`/`<` switch views,
  `h`/`l` scroll the columns sideways, `Enter` opens a row's note. "Bases: Create new base" and
  "Bases: Insert new base" are in the palette. A view that asks for `today()` is computed
  again when the day changes, one that asks for `now()` or `relative()` each second, in its
  tab and embedded, without a key (the window computes a view whenever it draws it). Finer
  than a second (`now().millisecond`) shows the value of when that second was first drawn;
  a view that takes long to compute waits as long again before it is computed anew. A view
  out of sight (under a sidebar, the file recovery, a terminal too small) is computed only
  when it comes into sight.
- **Partial — views.** All views are text tables. A cards view says `"Cards view, shown as a table."`,
  a list view `"List view, shown as a table."`, a kanban view `"Kanban view, shown as a table by its groups."`
  (a heading row per group), a map view `"▢ Map view: the map is not shown in the terminal. Its rows:"`
  over its rows (the map is a terminal limit; its tiles come from the web).
- **Partial — embedded bases** (```` ```base ```` blocks and `![[x.base#View]]`) show the view
  named, else the first, with its columns made narrower until all fit; they do not scroll
  sideways and their views cannot be switched in place (open the `.base` file for that). Their
  rows are links (`n`, `Enter`); the row moved to is shown selected.
- **Not supported — editing a base** (not built): cells, the filter editor, sorting and
  grouping controls, new views, column widths, row selection and copying cells. The tab says
  `"Read-only. j k g G PgUp PgDn Ctrl-d Ctrl-u move as in the note."` in the help.

## Canvas

- **Partial — reading.** A `.canvas` opens as an outline: `"Outline of a canvas — its layout is not shown."`,
  then its groups as headings, text cards as Markdown, file cards and web cards as links (`n`,
  `Enter`), and the arrows as `from → to (label)`. "Create new canvas" makes one (empty).
- **Not supported — the board** (terminal limit for the free layout; editing cards or arrows
  in the outline is not built).

## Agent

- **Supported — the session, as a tab.** The [agent](docs/features/agent.md) is a tab in the
  terminal (**Agent: Toggle agent**, or **Agent: Open session in tab** for a new one), read
  like what a script printed: Markdown with its links followed with `n` and `Enter`, under a
  line that names the model and how full its context is, and the keys. On that tab `i` (or
  `e`) opens a prompt for a message, `s` stops the turn, `r` asks again for the last answer.
  Each tool the agent used is one line (`▸ read Projects/Plan.md`, `✕` where it failed).
- **Supported — its questions.** Before the agent changes the vault, the tab shows what it
  wants to do and the change (the lines of an edit, the code of a Python run); `y` opens the
  answers **Reject**, **Allow**, **Allow for session**, **Always allow**, the last two with
  the kinds of change they allow. What its code asks (`vault.ask`, `vault.pick`) is answered
  with `y` as well: a text in a prompt, a choice in a picker.
- **Supported — commands and sessions.** The field's commands (`/new`, `/save`, `/model`,
  `/compact`, `/retry`, `/skills`, `/help`, and `/name` for a skill) work in the prompt, and
  `@[[Note]]` sends a note along. **Agent: Sessions** lists the sessions kept for the vault,
  to go on with one or to delete it. `AGENTS.md`, the skills of the vault, kept sessions,
  compaction and the read-only state while the endpoint is out of reach are the same as in
  the window: they are `notes-agent`'s.
- **Supported — settings.** The settings list has the agent's: **Import from opencode**,
  endpoint kind, base URL, API key, model, **List models** (asks the endpoint and offers what
  it lists), context size, reasoning effort, **Test connection**, and what is always allowed,
  to take back. **Git: Suggest commit messages** in the same list turns the suggested
  commit message on: the Git panel then names it (`Suggested: …`), and `c` offers it in the
  prompt to change and to commit with (**Git: Suggest commit message** asks for one now).
- **Supported — git tools and problems.** The agent's git tools ask in the same picker as
  its other changes (`y` on the tab): **Allow for session** and **Always allow** are listed
  only where they apply (fetch, pull and push: for the session at most; aborting a merge:
  this once). When git cannot do something, a question says what was being done and why:
  `y` (**Start chat**) asks the agent about it in a new session on the agent's tab, `n`
  (**Close**) closes it; it waits while another question, a prompt or the palette is open.
  **Git: Ask the agent about the last problem** is in the palette. The question shows the
  first 600 characters of a long report; all of it (up to 2 000) goes to the agent.
- **Supported — merge conflicts with the agent.** A pull or merge that stops at conflicts
  asks in a question: `y` **Let the agent help** (a new session on the agent's tab; offered
  only where an agent is set up and a file in conflict is one it can edit), `n` **Settle
  them myself**, `a` **Abort merge** (which asks its own question). Without an agent the
  question says how to settle a file by hand. In the Git panel `a` asks the agent later
  (the panel names the key while it applies); **Git: Let the agent help with the
  conflicts** is in the palette. The window's dialog has three buttons where the terminal
  has three keys; nothing else differs.
- **Supported — a message while it answers.** `i` on the tab writes a message also while a
  turn runs: it waits, shown under the session, and is sent when the answer before it is
  there.
- **Different.** The agent is not a view of the right sidebar, which is too narrow to read
  a conversation in: it is a tab. A message is typed on one line, in a prompt, not in a
  field of several lines under the session; `@` and `/` are typed out, not completed. The
  keys on the tab are those of a script's output (`i`, `y`, `s`, `r`), taken to mean the
  agent there; the key table lists them under the scripts.
- **Not supported — not built.** The note shown, the cursor and the selection are not sent
  along with a message, and **Insert last answer into note** puts the answer at the end of
  the note, not at a cursor (there is no line above the prompt for them; mention the note with `@[[…]]`).
  An earlier message cannot be changed and sent again (`/retry` and `r` ask again for the
  last answer). What the model thought is not shown. A session cannot be renamed here, and
  the session's model is changed with `/model name`, not from a list. None is a limit of a
  terminal.

## Git

The same `notes-git` as in the window: what git does, refuses and says is the same. What
differs is how it is shown and asked for ([git](docs/features/git.md#in-the-terminal)).

- **Supported.** Everything the window's Git panel, History panel and diff tab do, and every
  **Git: …** command of the palette (the same list in both; the entries that open a panel or
  ask for a text are the terminal's own under the window's names).
- **Different — keys for buttons.** The panel's actions are keys (`c`, `f`, `p`, `P`, `X`,
  `r`, `A`, `a`; the panel names those that apply), where the window has buttons and links.
  **Set remote…** and **Sign in…** are in the palette only, where the window's panel also has
  a link for each. A file is marked resolved with `r` on the selected row, where the window
  has a button on the row.
- **Different — the commit message is one line.** `c` asks in a prompt of one line; the
  window's field takes several lines. A longer message is made with a git tool. A suggested
  message is one line in both.
- **Different — prompts for dialogs.** Signing in asks for the user name and then for the
  password or token (unseen) in two prompts, and so does git's name and e-mail address; the
  window has one dialog for each. A problem of git and the conflicts of a merge are
  questions answered with a key (see Agent); a long report is shown by its first 600
  characters.
- **Different — the diff tab.** Long lines are wrapped; the window scrolls sideways. Side by
  side needs 100 columns for the tab and is one column in a narrower terminal, whatever is
  set; the window's two halves scroll sideways each by itself.
- **Different — colours.** The terminal's own 16 colours (a conflict is magenta, where the
  window has pink). With `NO_COLOR` the letter (`M`, `A`, `!`) stands after the name in the
  file list and the bookmarks.
- **Different — settings.** The window has a settings page **Git**; here its three settings
  are entries of the settings list: **Git: Show changes side by side**, **Git: Suggest
  commit messages**, and one **Git: Forget the sign-in** for each host a sign-in is kept
  for (the host, and whether it was refused, stand beside it). A list without sign-ins has
  no such entry, where the window's page says that none is kept.

## Scripts

- **Supported — running.** A `.py` file of the vault is a script. `r` runs the one shown
  ("Scripts: Run current script"), `s` stops it; what it prints is a tab of its own
  (`▶ name.py`), shown as Markdown like a note, added block by block while it runs. Links in
  it are followed with `n` and `Enter`. Before a script renames, moves or trashes, the output
  tab asks (`"The script wants to …"`): `y` allows it for this run, `s` stops the script.
  What a script asks the user (`vault.ask`, `vault.pick`) is answered with `y` as well: a
  text in a prompt, a choice in a picker (the window has a field and buttons in the output
  tab). Each script of the vault is a command of the palette, as in the window. A script that
  runs is named in the status line from every tab (`▶ Script running: name.py`) and its
  output tab is marked; the window's stop button beside that text is the palette's
  "Scripts: Stop running script" here.
  Scripts run in the same sandbox as in the window (`notes-vault-script`, which must stand
  next to `notes-vault-tui`); the `vault` module and its limits are the same (`notes-script`),
  so a script exports notes as PDF here too (`vault.export_pdf`), which the terminal app has no
  command for.
- **Partial — editing.** A script opens as a listing in a frame (`"Script — r runs it; i, e edit"`).
  `i` and `e` edit it in the vim-style editor: `Enter` keeps the indentation of the line (four
  blanks deeper after a `:`), `Tab` types blanks up to the next step of four. The Python is
  coloured as in the window (keywords, strings, numbers, comments, names of definitions,
  decorators), in the terminal's 16 colours, in the listing and in the editor. There is no
  completion; `Shift-Tab` does nothing in a script.
- **Different — the output tab.** A task box, a heading or a property printed by a script is
  only shown: it is checked, folded or edited nowhere, as it belongs to no note.

## Graph

- **Not supported** (terminal limit; a text graph is not built). "Open graph view" opens a tab
  that shows a box `▢ Graph view` with `"The terminal cannot show this yet."` and
  `"Open it in the window: notes-vault without --tui."`

## Media and PDF

- **Supported — text and data files.** A `txt`, `log`, `json`, `xml`, `yaml`, `yml`, `csv` or
  `tsv` file opens as a page: its name, a line that says what it is (`JSON · 7 lines · UTF-8`),
  then its lines in a frame, each part in the colour of what it is (the 16 colours of a
  script), or the table of a CSV file under its first row. JSON and XML are shown formatted,
  as in the window (`notes-content` formats for both); `v`, or "Toggle formatted view" in the
  palette, shows the file as it is written, and back. The file is read again when it changes
  on disk. Embedded in a note (`![[data.json]]`), it is its name (a link that opens its tab)
  over its first 30 lines or 15 rows.
- **Partial — long files and wide tables.** A page is laid out whole, so it lists the first
  5000 lines of a file or the first 1000 rows of a table, and says how many it leaves out (the
  window shows all lines of the 4 MB it reads). A table has as many columns as fit, each at
  least a few characters wide: it says `"Only the first {} columns are shown."`, and does not
  scroll sideways (the window shows up to 200 columns and scrolls). A line is cut after 2000
  characters.
- **Supported — workbooks.** An `xlsx`, `xlsm`, `xlsb`, `xls` or `ods` file opens as a page:
  its name, how many sheets it has, then every sheet under its name as a table (the same
  table a CSV file is, with the same limits: 1000 rows, as many columns as fit). The window
  shows one sheet at a time and offers the others; here they stand one under the other, so
  there is nothing to choose. Embedded in a note, it is its name over the first 15 rows of
  its first sheet (the window's embed offers all sheets).
- **Partial — documents and presentations.** A `docx` or `docm` file, or a `pptx`, `pptm`
  or `ppsx` one (an outline: each slide a heading with its number and title, then its
  text, tables and notes), opens as a page: its name, then the Markdown made from it, read as a note is (headings, lists, tables, links to follow). The
  window draws the same Markdown and shows the pictures of the document in it; here a
  picture is a line that names it, `(picture: …)`, as pictures are not shown at all.
  Embedded in a note, it is its name over its first 30 lines.
- **Partial — HTML files.** An `html` or `htm` file is its source in colours (tags,
  attributes, comments), as the window shows it under "As in file" and on Linux. The page
  itself needs a web view (the window's, on Windows and macOS): not shown here. `v` has
  nothing to switch.
- **Not supported — finding in a text file** (not built; the window has none either: `/` finds
  in notes only), **selecting and copying** from it (hold `Shift` for the terminal's own
  selection), and **the picture viewer's zoom** (no pictures are shown).
- **Not supported — showing them** (terminal limit; no image protocol such as Sixel or the
  kitty protocol is used, as it would not work in every terminal or over every SSH setup). A
  picture, PDF, audio file or other file opened in a tab shows the same box as the graph, with
  its kind (`Image`, `PDF`, `Audio`, `Attachment`), its path, its size and when it was last
  changed. Embedded in a note, it is a line
  such as `▢ image: Pic.png` or `▢ PDF: Report.pdf`; embedded in the middle of a line it is a
  link that opens that tab. Files are never handed to another program (it might be on another
  machine than you): the window's "Open in default app" (file list, tab menu, ⋯ menu, command
  palette, and the button in the tab of a file it does not show) is not there.
- **Supported — the limits of what is read.** A text file, sheet, workbook, document or
  presentation longer than the settings allow says so with the command that shows all of it:
  "Load the whole file" in the command palette (the window also has a button under the file).

## Vaults and settings

- **Supported — vaults.** "Switch vault" and "Manage vaults" pickers: switch, "Create new
  vault" (name, then the folder it goes into), "Open folder as vault", "Remove from list".
  `notes-vault-tui DIR` opens or adds a vault from the command line.
- **Supported — saved layouts.** "Workspaces: Save layout…" and "Workspaces: Load layout…"
  save and bring back the tabs and which sidebars are shown.
- **Partial — settings.** "Open settings" is a picker of the settings a terminal uses: default
  view for new tabs, default editing mode (the window's), readable line length (80 columns
  here), smart quotes, smart dashes, text replacement, language (English, Deutsch), template
  folder, folder for new attachments, folder for unique notes, snapshot interval and how long
  snapshots are kept, and the seven limits of what is shown of a file and read by the agent
  (0 = no limit), and git's (see Git). A switch turns over on `Enter`; a text or number is
  asked for.
- **Not supported** (terminal limits): colour scheme, theme presets, accent colour, font size,
  zoom, the ribbon. The terminal uses its own 16 colours (`NO_COLOR` turns them off).
  **Custom hotkeys** (not built: the terminal's keys are its own table, below; the window's
  hotkeys do not apply). **Open web links in the app** has nothing to do here.

## Recovery

- **Supported — file recovery.** "File recovery: Open saved snapshots" lists the notes with
  snapshots, then a note's snapshots, newest first, with the snapshot shown; `r` restores it
  (asked first), `y` copies it (OSC 52), `D` shows what changed since (terminal only). Entries
  that an earlier version stored under an ambiguous name ask which file to restore to.
  Both keys take what the screen showed of the snapshot selected, and nothing else: one that
  was not drawn yet (keys typed ahead of the screen, a terminal too small, a sidebar or a
  dialog over it) is neither restored nor copied, and one whose file holds other bytes by
  then is shown again first. Shown means a row of the snapshot itself in sight: a line of
  it, one it has in common with the file, one only it has. The legend of the changes, what is
  said about the file it would go to, lines only the file has and empty rows are not, and in
  a pane of two rows they can be all there is: `Ctrl-e` brings the snapshot into it. A
  snapshot with nothing in it to see says so (`"The snapshot is empty."`), and that row
  stands for it.

## Platform

- **Linux (aarch64, Ubuntu): built and run.** All the behaviour above was run in tmux on
  this machine, both entry points. `notes-vault-tui` links only `libc`, `libm` and `libgcc_s`;
  `notes-vault` also needs `libasound.so.2` at load time (the window's sound), and loads the
  display, GPU and font libraries only when it opens a window, so `notes-vault --tui` works on
  a headless server where ALSA's library is installed.
- **Windows: compiled, not run.** `cargo check --target x86_64-pc-windows-gnu -p notes-core
  -p notes-tui --all-targets --bins` passes without warnings, so `notes-vault-tui.exe` and the
  Windows code of the terminal (console events, the console of `notes-vault --tui`) compile.
  The window's package (`notes-vault`, with its `--tui` entry) was not compiled for Windows
  (its `ring` dependency needs a MinGW C compiler this machine lacks), and nothing was run on
  Windows. The release script was not run either (no PowerShell or 7-Zip here: a plain `cargo test` says on the terminal that its nine cases were not run; `-- --ignored windows::required` runs them and fails without the tools).
- **macOS: neither compiled nor run.** The terminal code has nothing macOS-specific beyond
  what crossterm does; the release script's new steps were only exercised on Linux with
  stand-ins for Apple's tools, and its tests in `tests/release_scripts.rs` were compiled on
  Linux, not run.
- **Supported — losing the terminal.** A hangup, `SIGTERM`, `SIGINT`, `SIGQUIT` (Unix) or the
  console closed, a logoff or a shutdown (Windows) saves all pending edits, tabs and settings
  before the program ends; so does input that ends. Checked over tmux: an edit typed less than
  the autosave delay before the session was killed was on disk afterwards. Where not all
  could be saved then (an edit that can be written nowhere, settings that cannot be written),
  the program says what was left once the terminal is given back, and ends with status 1
  (`tests/shutdown_signal.rs`, on a pseudo-terminal); with all saved it ends with 0. The edits
  and the settings are each tried for themselves: the tabs and the settings are written also
  where an edit could be kept nowhere, and where neither could be saved, both are said (the
  edits are tried once, and what is said of them is what came of that try). A lock another
  program holds on the settings is waited for then, as there is no later try, but for two
  seconds at most: who ends the program may not wait long itself. On Windows the system ends
  a program five seconds after its console was closed; the wait for the lock is the one part
  of ending that another program decides, and it leaves more than half of that time for the
  edits, the terminal and the message about what was left (said before the program lets the
  system end it). That is compiled for Windows, not run there. Where the signals
  cannot be caught, the status bar says `"Signals cannot be caught: a lost connection may lose the last edits."`
- **Supported — quitting.** `q` (or `Ctrl-c`) saves all first, as closing the window does;
  an edit a save cannot write (a conflict waits for its answer, the write fails) is kept in
  a draft next to its file, else with the snapshots: there only where the file recovery
  finds that very copy for the file at the next start and reads it (a folder that takes
  files and cannot be listed keeps nothing that is found again, and nothing is written
  into it). The same holds for `Ctrl-z` and for closing the window. Where an edit can be kept nowhere,
  the settings and the tabs cannot be written, or what was said to the agent cannot be kept
  (its sessions are written at once on quitting, also that of a vault that was left), the
  program does not quit: it asks, over all
  else (the editor, the question about a file changed on disk), with why, in a box titled
  `"Not quit: not all could be saved"`. `y` quits all the same (what could not be saved is lost),
  `q` or `Ctrl-c` tries again and quits if that works, `Esc` stays; any other key, a
  click or a paste stays too and does what it does there. A key held down, however long and
  whether the terminal tells it is held or sends it again and again, never quits without
  what could not be saved. Once what held the quit is over by itself (the edit or the
  settings were written meanwhile), the box goes, with the message of the failure.
  The box says what quitting loses: the files whose changes could be kept nowhere by their
  names (several with how many they are), the settings with the open tabs, and what was said to
  the agent since its session was last kept. That and
  every key are on the screen down to 30×6, in either language: below 56×14 the question
  has the whole screen, and what the system said went wrong takes the rows that are left,
  cut where they end. `y` answers the question a frame has drawn, and only what that frame
  named: a `y` the program received before that frame was written (typed ahead with the
  key to quit, or after `q` before its outcome was drawn; while the frame was drawn; on a
  terminal too small to show it, which says `"Not quit"` beside `"Terminal too small"`, or
  resized since and not drawn again) gives nothing up, whenever it is taken in: the keys
  are told apart by their order in the input, with no wait and none dropped. Where more
  would be lost by now than was named (an edit whose draft went meanwhile, another file,
  the settings too) the program saves what it can, stays, and asks about that. The
  window's "Quit anyway" is held to what its question showed in the same way, and names
  the files too. (A `y` that reaches the program after the frame was written counts as
  its answer, also where a slow line had not shown the frame yet.)
  While another program (the window, a second terminal) is writing the settings, `q` does not
  wait for it: a box titled `"Saving the settings"` says so, the program takes its keys as
  ever (`Esc` stays, `y` quits without the settings, any other key stays and does what it
  does), and it quits by itself once the settings are written, with what the other program
  saved kept. After ten seconds of that it asks as for any save that failed. A start that
  changes nothing has nothing to save: quitting right after it writes no settings, and the
  recent files are the ones opened by hand, not the tabs a start or another vault brought back.
  What a start leaves out of what it shows is no change either: a recent file or a vault that
  is not there now (a drive not plugged in), a saved tab whose note is gone, the first note
  shown where no tabs were saved. The lists and tabs show what is there, as before, and that
  alone is never saved; with the first thing the user changes, the settings are written as
  they are shown, as before.
- **Supported — `Ctrl-s`.** Saves the pending edits, the open tabs and the settings (what
  a quit saves; nothing is written where they hold nothing new), and says `"All saved."`
  only where all is: not while an edit waits for the answer to a conflict (its question is
  shown), not while the settings could not be written (the save tries them and says why),
  and not while their save waits for another program (`"Saving the settings"`: it is not
  waited for, and goes through by itself).
- **Supported — suspend.** `Ctrl-z` (or `SIGTSTP`) saves, gives the terminal back and stops;
  `fg` continues. Where no shell with job control started the program (`ssh -t host
  notes-vault-tui`, the terminal's own command), nothing could continue it: it is not stopped
  and says `"Not suspended: no shell is there to continue the program."` On Windows it says `"A program cannot be suspended on this system."`
- **Partial — the mouse.** A click selects a tab, opens a row of the tree, the search, the
  bookmarks or the right sidebar, and focuses the note; the wheel scrolls what is under it (in
  the editor it moves the cursor). There is no dragging, no right-click menu, no click on a
  link or into the editor's text, and no mouse selection (hold `Shift` for the terminal's own).
- **Partial — size.** From 100 columns both sidebars fit beside the note; below that one
  sidebar does (the one with the focus); below 60 only the panel with the focus is shown;
  below 30×6 the screen says `"Terminal too small"`.
- **Not supported — `notesvault://` links** (not built): there is no URL handler; a link given
  on the command line is taken as a folder and refused.
- **Partial — the online documentation.** `"Open online documentation"` in the palette shows
  its address in the status bar (`"Web link:"`), as a web link of a note does; the window opens
  it in the browser or, with "Open web links in the app", in a web viewer tab (Help ▸ Online
  Documentation).
- **Not supported — split panes, stacked tabs, a tab in its own window, the menu bar, the
  web viewer, Export to PDF, Share, Help ▸ Release notes and Homepage, Show Debug Info, Open
  Sandbox Vault, Clear Recent.** The panes and windows are a terminal limit (one screen); the
  others are not built. The menu bar's commands that exist here are in the palette.

## Terminal-only features

What the terminal has and the window does not:

- **Snapshot changes.** `D` in the file recovery shows a snapshot against the note as it is
  now, line by line (`"− only in the snapshot   + only in the note now"`).
- **Vim keys** in the editor (operators, motions, text objects and counts), and the same
  movement in every other place that is not typed into (one group of the key table, "Movement
  (everywhere)", that each list and view takes): `j`/`k`, `h`/`l` (what left and right are
  there: a folder closed or opened, the view before or after, the columns of a base, back or
  into in the file recovery, from the note to the sidebar beside it), `gg`/`G`, `Ctrl-d`/`Ctrl-u`
  half a page, `Ctrl-f`/`Ctrl-b` a page; the arrows, `PgDn`/`PgUp`, `Home`/`End` do the same.
  `g` and `z` wait for the key after them, as in vim (any other key: nothing). `Ctrl-w` then
  `h`, `l`, `w`, `W`, `p`, `c` moves between panels (or closes the tab) from everywhere but a
  line typed into. Where a line is typed into (a picker, a prompt, the search, the find) no
  letter is a key: its list moves with `Ctrl-j`/`Ctrl-k` (as in fzf), `Ctrl-n`/`Ctrl-p` or the
  arrows and pages with `Ctrl-f`/`Ctrl-b`; `Ctrl-u` stays the shell's, and `Ctrl-h` is
  Backspace (some terminals send `^H` for it). A picker stays on its line: what is typed
  narrows the list, so there is no list mode to leave it for. In raw mode Enter comes as `\r`
  and `Ctrl-j` as `\n`, which crossterm tells apart (checked in tmux).
- **The system clipboard over SSH.** A yank (and `y` in the file recovery, "Copy NotesVault
  URL") is sent to the terminal as OSC 52, which puts it on the clipboard of the machine the
  terminal runs on.
- **Suspend and resume** with `Ctrl-z` and `fg`, saving first.
- **Saving on hangup**: a dropped SSH connection does not lose an edit (see Platform).
- `Ctrl-l` redraws the screen after another program wrote over it.
- `notes-vault-tui --keys` prints the key table as Markdown.
- `NO_COLOR` turns colours off (bold, reverse and underline stay).

## Known limitations and caveats

- **The editor's vim is a subset of vim.** It has the operators, motions, text objects and
  counts listed with its keys, `.` and undo as vim's (an insert is one undo step and one change
  for `.`, together with what `Enter`, `Tab` and a completion did in it), visual and visual-line
  mode. It has no `:` commands (`:` opens the palette), no named registers (one register for
  yanks and deletes), no macros, no marks, no folds (folding is the reading view's), no
  replace mode (`R`), no block selection (`Ctrl-v`), no `*`/`#`, no sentence motions and
  objects (`(`, `)`, `is`), no tag objects (`it`), no `Ctrl-a`/`Ctrl-x`, no `gq` and no
  `Ctrl-e`/`Ctrl-y` scrolling (`Ctrl-e` is the reading view). A count on an insert (`3ix`)
  inserts once, and `.` after a visual change repeats it on as many lines (or characters of
  one line) only, not on a selection over several lines. A count is at most 999 999 (a
  larger one is taken as that), and a counted change that would add more than about a
  million characters (`99999p` of a long line) or shift lines more than 100 times is not
  done at all.
- **The clipboard is write-only and needs the terminal's help.** Yanks and deletes (into the
  one register, as vim does) go out as OSC 52 and replace the system clipboard. Reading the
  system clipboard is not asked (few terminals answer): `p` pastes the editor's own register,
  and the terminal's paste (e.g. `Ctrl-Shift-v`) comes in as a bracketed paste: in insert mode
  typed at the cursor, in normal mode put as `p` does, in visual mode over the selection. A
  snapshot or a URL copied in the app goes out byte for byte and is put by `p`/`P` as the
  characters it is, also where it begins with a line break (which of a yank says "whole
  lines"), with `\n` for the line ends of its file. The terminal must allow OSC 52 (some ignore it or ask first). In **tmux** set
  `set -g set-clipboard on`: with tmux's default (`external`) the sequence is dropped (both
  checked with tmux 3.4).
- **Both frontends at once.** The window and the terminal can run on the same vault at the
  same time: each watches the vault and reloads the other's saves, and an edit made in both is
  a conflict that the dialog asks about. But `settings.json` (settings, vaults, open tabs,
  layouts) is written whole by whichever saves last, so a setting changed in one can be
  overwritten by the other quitting later.
- **Windows console.** `notes-vault.exe` is a GUI program: started with `--tui` from `cmd` or
  PowerShell it takes the shell's console, but the shell does not wait for it and reads the
  same console. Use `notes-vault-tui.exe`, a console program the shell waits for (also over
  SSH into Windows), or `start /wait notes-vault --tui` (cmd) or `Start-Process -Wait
  -NoNewWindow notes-vault -ArgumentList --tui` (PowerShell). Started from Explorer, `--tui`
  opens a console window of its own (so the code says; not run, see Platform).
- **Embedded bases** show one view narrowed to the width, without sideways scrolling or view
  switching (see Bases); like any embed, one inside a note that is itself embedded two levels
  deep is not shown.
- **Properties** are edited one at a time as a line of text; a list is its items between
  commas, not item by item as in the window. The refusals are listed under Writing.
- **The mouse** does little (see Platform); everything has a key.
- **Untranslated.** The interface follows the language setting (English, German). The names
  of the vim modes in the status bar (`NORMAL`, `INSERT`, `VISUAL`, `SEARCH`, `READ`) stay
  English on purpose, as does what the program prints on the command line (`--help`, `--keys`,
  errors before the settings are read).

## Key reference

Generated from the key table (`crates/notes-tui/src/keys.rs`). To regenerate after changing
it, paste the output of `notes-vault-tui --keys` (`cargo run --bin notes-vault-tui -- --keys`)
between the markers.

<!-- keys:begin (made by `notes-vault-tui --keys`; do not edit by hand) -->

### Everywhere

| Keys | What they do |
| --- | --- |
| `q`, `Ctrl-c` | Quit (saves first) |
| `?`, `F1` | Show the keys |
| `Ctrl-s` | Save now |
| `Ctrl-z` | Suspend (fg comes back) |
| `Tab` | Next panel |
| `Shift-Tab` | Previous panel |
| `Ctrl-w` | Window keys: then h, l, w, W, p, c |
| `Esc` | Close the message, back to the note |
| `:`, `Ctrl-p` | Command palette |
| `Ctrl-o` | Quick switcher: open or create a note |
| `F` | Files in the left sidebar |
| `S`, `/` | Search in all files |
| `M` | Bookmarks in the left sidebar |
| `B` | Toggle right sidebar |
| `O` | Outline in the right sidebar |
| `]`, `Ctrl-PgDn` | Next tab |
| `[`, `Ctrl-PgUp` | Previous tab |
| `x` | Close current tab |
| `H`, `Alt-←` | Navigate back |
| `L`, `Alt-→` | Navigate forward |
| `R` | Read the vault again |
| `Ctrl-l` | Redraw the screen |
| `Ctrl-n` | Create new note |
| `Ctrl-t` | New tab |
| `b` | Bookmark/unbookmark current file |
| `F2` | Rename file |
| `m` | Move file to… |

### Movement (everywhere)

In every list and view that is not typed into: the file tree, the search results, the bookmarks, the right sidebar, the note, a base, the file recovery, this help. h and l are left and right as each place has them (below). Where a line is typed into, no letter moves: Ctrl-j Ctrl-k (or Ctrl-n Ctrl-p, ↓ ↑) and Ctrl-f Ctrl-b do.

| Keys | What they do |
| --- | --- |
| `j`, `↓` | Down a line, an entry |
| `k`, `↑` | Up a line, an entry |
| `h`, `←` | Left (each place below) |
| `l`, `→` | Right (each place below) |
| `g` | Then g: first; t, T: next, previous tab |
| `Home` | First |
| `G`, `End` | Last |
| `Ctrl-d` | Half a page down |
| `Ctrl-u` | Half a page up |
| `Ctrl-f`, `PgDn` | Page down |
| `Ctrl-b`, `PgUp` | Page up |

### After g

Any other key: nothing.

| Keys | What they do |
| --- | --- |
| `g` | First |
| `t` | Next tab |
| `T` | Previous tab |

### File tree

| Keys | What they do |
| --- | --- |
| `h`, `←` | Close folder, go to its folder |
| `l`, `→` | Open folder; a file: open it, to the note |
| `Enter` | Open file, open/close folder |
| `t` | Open in new tab |
| `a` | New note in the selected folder |
| `A` | New folder in the selected folder |
| `r` | Rename the selected file or folder |
| `d`, `Delete` | Delete the selected file or folder |
| `m` | Move the selected file or folder to… |
| `b` | Bookmark/unbookmark the selected file |
| `Z` | Collapse/expand all |
| `f` | Reveal file in navigation |

### Search results

| Keys | What they do |
| --- | --- |
| `l`, `→`, `Enter` | Open the note at the line found |
| `t` | Open it in a new tab |
| `i` | Edit the search |

### Search line

All other keys type (no letter is a command here): Backspace or Ctrl-h, Delete, Ctrl-d, ← →, Home, End, Ctrl-a, Ctrl-e, Ctrl-u, Ctrl-w as in a shell.

| Keys | What they do |
| --- | --- |
| `Enter`, `Ctrl-j`, `Ctrl-n`, `↓` | To the results |
| `Esc`, `Ctrl-c` | Stop typing (to the results) |
| `Tab` | Next panel |
| `Shift-Tab` | Previous panel |

### Bookmarks

| Keys | What they do |
| --- | --- |
| `l`, `→`, `Enter` | Open the file |
| `t` | Open the file in a new tab |
| `b` | Remove the bookmark |
| `r` | Rename the file |
| `m` | Move the file to… |

### Note

| Keys | What they do |
| --- | --- |
| `h`, `←` | To the left sidebar (as Ctrl-w h) |
| `l`, `→` | To the right sidebar (as Ctrl-w l) |
| `Space` | Page down |
| `n` | Next link or task |
| `N` | Previous link or task |
| `Enter` | Follow link, check task, edit property |
| `i` | Edit, in insert mode |
| `e` | Edit, in normal mode |
| `Ctrl-e` | Edit / reading view |
| `/` | Search current file |
| `r` | Scripts: Run current script |
| `s` | Scripts: Stop running script |
| `y` | Allow or answer what the script asks |
| `z` | Folds and scrolling: then a, M, R, z, t, b |
| `Z` | Fold all / unfold all headings and lists |
| `v` | Text file: formatted/raw; changes: side by side |
| `o` | Changes of a file: open the file |
| `P` | Add file property |
| `T` | Change the type of the property selected |
| `d`, `Delete` | Delete property selected, else the file |

### After z (note)

Any other key: nothing.

| Keys | What they do |
| --- | --- |
| `a` | Fold/unfold heading, list item, callout |
| `M` | Fold all headings and lists |
| `R` | Unfold all headings and lists |
| `z` | The link selected to the middle |
| `t` | The link selected to the top |
| `b` | The link selected to the bottom |

### Base

Read-only. The rows move as everywhere, h and l are the columns.

| Keys | What they do |
| --- | --- |
| `h`, `←` | Columns to the left |
| `l`, `→` | Columns to the right |
| `>` | Next view |
| `<` | Previous view |
| `Enter` | Open the row's note |
| `t` | Open the row's note in a new tab |

### Find in note (/)

All other keys type (no letter is a command here): Backspace or Ctrl-h, Delete, Ctrl-d, ← →, Home, End, Ctrl-a, Ctrl-e, Ctrl-u, Ctrl-w as in a shell.

| Keys | What they do |
| --- | --- |
| `Enter`, `Ctrl-j`, `Ctrl-n`, `↓` | Next match |
| `Ctrl-k`, `Ctrl-p`, `↑` | Previous match |
| `Ctrl-f`, `PgDn` | Page down |
| `Ctrl-b`, `PgUp` | Page up |
| `Tab` | Next panel |
| `Shift-Tab` | Previous panel |
| `Esc`, `Ctrl-c` | Close the find |

### File recovery

j k gg G choose a file or a snapshot; Ctrl-d Ctrl-u Ctrl-f Ctrl-b scroll the snapshot shown, Ctrl-e Ctrl-y by a line.

| Keys | What they do |
| --- | --- |
| `l`, `→`, `Enter` | The snapshots of the file |
| `h`, `←` | Back to the files |
| `Ctrl-e`, `Ctrl-y` | Scroll the snapshot a line |
| `r` | Restore the snapshot (asks first) |
| `y` | Copy to clipboard |
| `D` | Snapshot, or what changed since |
| `Esc` | Close the file recovery |

### Right sidebar

Its views: Backlinks (and unlinked mentions), Outgoing links, Tags, Outline, Git (the changed files), History (the commits of the file shown).

| Keys | What they do |
| --- | --- |
| `h`, `←` | View before |
| `l`, `→` | Next view |
| `Enter` | Open the entry (a tag: search for it) |
| `t` | Open the note in a new tab |
| `c` | Git: commit all changes (asks for the message) |
| `r` | Git: mark the file selected as resolved |
| `A` | Git: abort the merge (asks first) |
| `a` | Git: let the agent help with the conflicts (while a merge is in progress) |
| `f` | Git: fetch what the remote has |
| `p` | Git: pull (fetch, and merge the upstream) |
| `P` | Git: push the branch to the remote |
| `X` | Git: cancel what is being fetched or pushed |

### Editor, normal mode

All other keys are vim's. Motions: h j k l, gj gk (screen rows: lines wrap at words), w W b B e E ge gE, 0 ^ $ g0 g$ |, gg G, f F t T ; ,, % { }, H M L. Operators d c y > < g~ gu gU with a motion or a text object (iw aw iW aW ip ap i( a( i[ i{ i< i" i' i`, ib iB). Counts before both (3dw, d3w, 5j, 10G, 3p). Also dd cc yy >> << (> and < indent as Tab does a list item), x X s S C D Y r ~ J gJ p P, . (the last change again, with its insert), u Ctrl-r, i a A I o O, v V gv, / n N, Ctrl-d Ctrl-u Ctrl-f Ctrl-b zz zt zb. gt gT: the next, the previous tab.

| Keys | What they do |
| --- | --- |
| `Esc` | Back to the reading view |
| `Ctrl-e` | Reading view for the tab, as in the window |
| `Ctrl-s` | Save now |
| `Tab` | Next panel |
| `Shift-Tab` | Previous panel |
| `Ctrl-w` | Window keys: then h, l, w, W, p, c |
| `Ctrl-PgDn` | Next tab |
| `Ctrl-PgUp` | Previous tab |
| `F1` | Show the keys |
| `Ctrl-c` | Quit (saves first) |
| `Ctrl-z` | Suspend (fg comes back) |
| `Ctrl-l` | Redraw the screen |
| `:` | Command palette |

### Editor, insert mode

All other keys type, Backspace and the arrows as usual. Yanks go to the system clipboard (OSC 52); the terminal pastes. One insert is one undo step and one change for ., with what Enter, Tab and the completion did in it.

| Keys | What they do |
| --- | --- |
| `Enter` | New line, the list or quote continued |
| `Tab` | Indent the list item (else a tab) |
| `Shift-Tab` | Outdent the list item |
| `Ctrl-c` | Normal mode (as Esc) |
| `Ctrl-e` | Reading view for the tab, as in the window |
| `Ctrl-s` | Save now |
| `Ctrl-PgDn` | Next tab |
| `Ctrl-PgUp` | Previous tab |
| `F1` | Show the keys |

### Editor, visual mode

All other keys are vim's: the motions, a text object to select (iw ap i( …), o to the other end, v V, then d x c s y > < ~ u U J r p (X D C S Y: whole lines).

| Keys | What they do |
| --- | --- |
| `Ctrl-c` | Normal mode (as Esc) |
| `Ctrl-e` | Reading view for the tab, as in the window |
| `Ctrl-s` | Save now |
| `F1` | Show the keys |
| `:` | Command palette (for Extract) |

### Editor, search

| Keys | What they do |
| --- | --- |
| `Ctrl-c` | Stop the search (as Esc) |
| `F1` | Show the keys |

### Completion ([[ or /)

| Keys | What they do |
| --- | --- |
| `Ctrl-j`, `Ctrl-n`, `↓` | Next entry |
| `Ctrl-k`, `Ctrl-p`, `↑` | Previous entry |
| `Enter`, `Tab` | Take it |
| `Esc` | Close it |

### After Ctrl-w

Any other key: nothing.

| Keys | What they do |
| --- | --- |
| `h`, `←` | The panel to the left |
| `l`, `→` | The panel to the right |
| `w`, `Ctrl-w` | Next panel |
| `W` | Previous panel |
| `p` | The panel that had the focus before |
| `c` | Close current tab |

### File changed on disk

| Keys | What they do |
| --- | --- |
| `r` | Reload: take the version on disk |
| `o` | Overwrite: keep the version here |
| `Ctrl-c` | Quit (the edit goes into a draft) |

### Quit held back (something could not be saved)

Over everything else, the file changed on disk and the editor too, while it is asked. Any other key, a click or a paste: stays, and does what it does there. A key held down quits nothing: only y gives up what could not be saved.

| Keys | What they do |
| --- | --- |
| `y` | Quit anyway: what could not be saved is lost |
| `q`, `Ctrl-c` | Try again: save all, and quit if that works |
| `Esc` | Stay |

### Picker (command palette, quick switcher…)

All other keys type (no letter is a command here): Backspace or Ctrl-h, Delete, Ctrl-d, ← →, Home, End, Ctrl-a, Ctrl-e, Ctrl-u, Ctrl-w as in a shell.

| Keys | What they do |
| --- | --- |
| `Ctrl-j`, `Ctrl-n`, `↓` | Next entry |
| `Ctrl-k`, `Ctrl-p`, `↑` | Previous entry |
| `Ctrl-f`, `PgDn` | Page down |
| `Ctrl-b`, `PgUp` | Page up |
| `Enter` | Take it |
| `Alt-Enter`, `Ctrl-t` | Take it; a file opens in a new tab |
| `Esc`, `Ctrl-c` | Close |

### Prompt (a name, a folder)

All other keys type: Backspace or Ctrl-h, Delete, Ctrl-d, ← →, Home, End, Ctrl-a, Ctrl-e, Ctrl-u, Ctrl-w, Ctrl-k as in a shell.

| Keys | What they do |
| --- | --- |
| `Enter` | Done |
| `Esc`, `Ctrl-c` | Cancel |

### Question (delete)

| Keys | What they do |
| --- | --- |
| `y`, `Enter` | Yes (Delete) |
| `n`, `Esc`, `Ctrl-c` | No (Cancel) |

### Help

| Keys | What they do |
| --- | --- |
| `Esc`, `q`, `?` | Close |
| `Ctrl-e`, `Ctrl-y` | Scroll a line |
<!-- keys:end -->
