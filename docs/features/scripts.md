# Scripts

A script is a Python file (`.py`) in your vault that works on the vault: it lists notes,
reads and searches them, writes reports, and changes notes the way a command would. Scripts
travel with the vault, like notes and templates do.

```python
"""Open tasks, by note."""
import vault

print("# Open tasks")
print()
for hit in vault.search("- [ ]"):
    print(f"- {vault.link(hit['path'])}: {hit['text']}")
```

Notes Vault runs scripts itself, in a sandbox. It never hands a script to the Python installed
on your computer: a script cannot read files outside the vault, start programs or use the
network, whoever wrote it.

## Create a script

Run **Scripts: Create new script** from the [command palette](../user-interface/command-palette.md).
The script is made in the folder `Scripts` (created if it is missing) and opens in its editor.
You can also put any `.py` file into the vault; a script runs from every folder.

A script opens in a tab like a note. Its editor is a text editor in a fixed-width font that
colours the Python as it is typed: keywords, strings, numbers, comments, the names of
functions and classes, and decorators. A script that is not finished keeps its colours;
what you type is saved as for notes ([Saving and outside changes](../files/saving.md)), and a
script changed by another program is reloaded or asked about in the same way. The `Tab` key
types four blanks.

## Run a script

With the script open, click **Run the script** (▶) in the navigation row, or run
**Scripts: Run current script** from the command palette. Everything you typed is saved first.

Every script of the vault is also a command of its own in the command palette, named by its
path: **Scripts: Run “Scripts/report”**. Run that way, the script need not be open, and it
knows the file you were looking at (`vault.active()`): a script can work on "this note".

What the script prints appears in a tab of its own, the **output tab**, and is shown as
Markdown: headings, lists, tables and code blocks look as they do in a note, and links
(`[[Note]]`, `#tag`, web addresses) can be clicked. Use `vault.link(path)` to print a link that
leads to exactly that file.

- While the script runs, the output grows block by block: a paragraph, table or list appears
  once the empty line after it is printed, the lines of a code block one by one. If the script
  prints nothing for a moment, the lines printed so far are shown anyway.
- **Stop** ends a running script at once. **Run again** starts it anew; the new output replaces
  the old one.
- A script that still runs is seen from every tab: its output tab is marked (`▶ report …`),
  and above the status bar at the lower right stands **Script running: report.py** with a
  stop button (**Script waits for you: …** where it asks something). A click on the text
  shows the output. **Scripts: Stop running script** in the command palette stops it too:
  the script of the tab shown, or, from any other tab, every script that runs.
- A script can ask you something (`vault.ask`, `vault.pick`): the question stands at the top
  of the output tab with a field to type the answer into (and **OK**), or with a button for
  each choice. The script waits until you answer, or stop it.
- An error ends the script. The Python traceback is shown under what it printed.
- The output is not saved anywhere. It is gone when the script is run again, when another
  vault is opened, and when the app is closed. To keep a result, let the script write a note
  (`vault.write`).

A run is also ended when the script prints more than about one megabyte, takes more than
512 MB of memory, computes for more than ten minutes, or calls the app more than 200,000 times.

## What a script may do

- **Read.** The whole vault, through the `vault` module or with Python's own `open()` and
  `pathlib` under the folder `/vault` (read-only). Folders whose name starts with a dot
  (`.obsidian`, `.trash`) cannot be named through the `vault` module.
- **Change notes.** Creating files and folders, writing and adding to notes, setting
  properties, checking tasks and bookmarking is done by the app, as if you had done it: the
  change is saved at once, open tabs follow, and a note that is overwritten has its
  [snapshots](file-recovery.md).
- **Work with bases and canvases.** A script reads the rows of a [base](../bases/create-a-base.md)
  as the app shows them, makes bases and gives them views, filters and formulas; it makes
  [canvases](canvas.md) and adds cards and arrows. These changes are made in the file's own
  format, and what the file holds besides is kept; they are not asked for.
- **Export.** Notes are written as a PDF file into the vault
  ([Export to PDF](export-to-pdf.md)); a file that is there is never replaced.
- **Rename, move, trash, merge — after you allow it.** The first time a run wants to rename,
  move, trash or merge something, or to replace a file that is no note, the output tab asks
  (**The script wants to …**) and the script waits. **Allow** lets this run do such things from
  then on; **Stop** ends it with nothing changed. The answer is asked again for every run.
- **Nothing else.** No file outside the vault, no other program, no network, no environment
  variables.

Treat a script you did not write like any program you did not write: read it before you allow
it to rename, move, trash or merge.

## The `vault` module

Paths are relative to the vault and use `/` (`Projects/Plan.md`). Line numbers start at 0, as
in `text.split("\n")`. Where something is wrong, an ordinary Python exception is raised
(`FileNotFoundError`, `FileExistsError`, `ValueError`, `TypeError`, `OSError`) that the script
can catch.

A function that changes a file returns only when the file is on disk. If it is not, it raises
`OSError` naming the file:

- A note whose save failed, or that another program changed at the same moment, keeps the
  change in the app as an unsaved edit (it is saved later, or you are asked which version to
  keep). A note that already waits for such an answer is not changed at all.
- A canvas, a base or another file that is no note is written only if it still holds what the
  function read. If another program changed it meanwhile, or it is open with a conflict that
  waits for your answer, nothing is written and nothing you see is replaced: read it again
  and repeat the change.
- A note or file that another program moved away or deleted meanwhile is not made anew
  under its old name: the change is taken back (also at a later try of a save that had
  failed), unless you typed into the note yourself since.

### Reading

| Function | Result |
| --- | --- |
| `vault.notes()` | The paths of all notes. |
| `vault.files()` | The paths of all other files (attachments, canvases, bases, scripts). |
| `vault.glob(pattern)` | The paths of the notes and files that match the pattern: `*` any characters in a name, `?` one character, `**` any folders. `"**/*.md"` is every note, `"Daily/*"` everything directly in `Daily`. Case is ignored. |
| `vault.read(path)` | The text of a note or text file, as the app holds it (including what is typed and not saved yet). A workbook (`xlsx`, `xls`, `ods`) is given as Markdown, a table per sheet, and a document (`docx`) or presentation (`pptx`) as Markdown too. |
| `vault.search(query)` | The lines that contain the query, case ignored: a list of `{"path", "line", "text"}`. |
| `vault.resolve(link)` | The path a link target leads to (`"Plan"`, `"[[Plan]]"`, an alias), or `None`. |
| `vault.link(path)` | A wiki link to the file as the app would write it, for example `[[Plan]]`. |
| `vault.backlinks(path)` | The paths of the notes that link to the file. |
| `vault.links(path)` | The links of a note: a list of `{"target", "path"}`; `path` is `None` for a note that does not exist yet, and for a folder without a `README.md`. |
| `vault.tags()` | Every tag of the vault with the number of notes that carry it: `{"#work": 3}`. |
| `vault.properties(path)` | The [properties](../editing/properties.md) of a note: text values as `str`, lists as `list`. |
| `vault.active()` | The path of the file that was shown when the script was run, or `None`: the file of the tab you ran it from, or, where that was the script itself or its output, the file shown before. |
| `vault.folders()` | The paths of all folders. |
| `vault.exists(path)` | `True` where a note, file or folder is at the path. |
| `vault.info(path)` | What the app knows of a note or file: `{"path", "name", "folder", "ext", "size", "created", "modified", "tags", "links", "embeds"}`. The name is without its extension, the size in bytes, the times as `"2026-12-01T16:40:32"` (or `None`). |
| `vault.headings(path)` | The headings of a note: a list of `{"level", "text", "line"}`. |
| `vault.templates()` | The paths of the [templates](templates.md). |
| `vault.bookmarks()` | The paths of the [bookmarked](bookmarks.md) files. |

### Changing

| Function | What it does |
| --- | --- |
| `vault.create(path, text="")` | Makes a new file and returns its path. Fails with `FileExistsError` if one is there. |
| `vault.write(path, text)` | Replaces the text of a note, or makes the file if there is none. Replacing a file that is no note asks first. A workbook, a document (`docx`) or a presentation (`pptx`) is not written: `ValueError`. |
| `vault.append(path, text)` | Adds text at the end of a note, on a new line. |
| `vault.insert(path, line, text)` | Inserts text into a note before the given line. |
| `vault.set_property(path, key, value)` | Sets a property of a note to a text, number, `True`/`False` or list; `None` removes it. |
| `vault.open(path, line=None)` | Shows the file in a tab; a note at the given line. |
| `vault.create_folder(path)` | Makes a folder, with the folders above it, and returns its path. A folder that is there stays as it is. |
| `vault.daily()` | The path of today's [daily note](daily-notes.md); it is made if there is none. |
| `vault.unique_note()` | Makes a note named by the current time, and returns its path. |
| `vault.insert_template(path, template, line=None)` | Inserts a template into a note, before the line or at its end, filled in as the app fills it; its properties join the note's own. |
| `vault.toggle_task(path, line)` | Checks or unchecks the task in that line. Returns `True` where it is checked now. |
| `vault.bookmark(path, on=True)` | Bookmarks a file; with `False` the bookmark is taken away. |
| `vault.export_pdf(paths, out)` | Writes a note, or a list of notes (each begins a new page), as one PDF file at `out` in the vault, and returns that path. Fails with `FileExistsError` if a file is there. What the PDF holds is said under [Export to PDF](export-to-pdf.md). |

### Asking the user

| Function | What it does |
| --- | --- |
| `vault.ask(prompt, default="")` | Asks for a text, and waits: returns what was typed (the default stands in the field). |
| `vault.pick(prompt, options)` | Lets the user pick one of the options (a list of `str`), and waits: returns the one picked. |

The time a script waits for an answer does not count against the time it may compute.

### Bases

A view is named by its name or by its place (0 is the first); without one, the first view is
meant. The names of columns are the ones a base's file uses: `file.name`, `file.mtime`,
`formula.total`, and the bare name of a property (`status`).

| Function | What it does |
| --- | --- |
| `vault.base(path, view=None)` | The rows of a view, as the app shows them (filtered, sorted, grouped, cut at the view's limit): `{"view", "columns", "labels", "rows", "groups", "total", "errors"}`. A row is `{column: value}` with the path of its file as `"file.path"`; `rows` are all of them in order, `groups` the same rows as `{"label", "rows", "summaries"}` (one group with the label `None` where the view is not grouped). Dates are text (`"2026-01-31"`), a link is its target. |
| `vault.query(text, view=None)` | As `base()`, for a base given as text (the YAML of a `.base` file) that is no file: `vault.query("filters: status == \"open\"")`. |
| `vault.base_csv(path, view=None)` | The rows of a view as CSV text. |
| `vault.base_markdown(path, view=None)` | The rows of a view as a Markdown table. |
| `vault.base_views(path)` | The views of a base, each as its file writes it: `{"type", "name", "order", "sort", "groupBy", "limit", …}`. |
| `vault.create_base(path)` | Makes a new base with one table (the path ends in `.base`) and returns its path. Fails with `FileExistsError` if a file is there. |
| `vault.add_view(path, name, type="table", options=None)` | Adds a view (`"table"`, `"cards"`, `"list"`, `"kanban"`, `"map"`). The options are those of `set_view`. |
| `vault.set_view(path, view, options)` | Sets options of a view, under the names its file uses; `None` removes one. For example `{"order": ["file.name", "status"], "sort": [{"property": "file.mtime", "direction": "DESC"}], "groupBy": {"property": "status", "direction": "ASC"}, "limit": 20, "filters": "status != \"done\""}`. |
| `vault.remove_view(path, view)` | Removes a view. |
| `vault.set_base_filter(path, filter)` | Sets the filter of the base, for all its views: a formula (`"file.hasTag(\"book\")"`), or `{"and": […]}`, `{"or": […]}`, `{"not": […]}` with a list of filters. `None` removes it. |
| `vault.set_formula(path, name, formula)` | Sets a formula of the base (its column is `formula.name`); `None` removes it. |

A filter or formula the base could not be read with is refused with a `ValueError`, and
nothing is written.

### Canvases

| Function | What it does |
| --- | --- |
| `vault.canvas(path)` | A canvas as its file holds it: `{"nodes": […], "edges": […]}` ([JSON Canvas](https://jsoncanvas.org)). |
| `vault.create_canvas(path)` | Makes a new empty canvas (the path ends in `.canvas`) and returns its path. Fails with `FileExistsError` if a file is there. |
| `vault.canvas_add(path, text=None, file=None, url=None, label=None, x=None, y=None, width=None, height=None, color=None)` | Adds a card and returns its id: a text card (`text`), a note or file of the vault (`file`), a web page (`url`), or a group (`label` alone). Without a position it stands under the cards that are there; without a size it has the usual one of its kind. `color` is `"1"` to `"6"` or `"#rrggbb"`. |
| `vault.canvas_connect(path, from_card, to_card, label=None, color=None)` | Draws an arrow between two cards, named by their ids, and returns its id. |

### After you allow it

| Function | What it does |
| --- | --- |
| `vault.rename(path, name)` | Renames a file or folder (the new name without the extension) and rewrites the links to it. Returns the new path. |
| `vault.move(path, folder)` | Moves a file or folder into another folder (`""` is the top of the vault). Returns the new path. |
| `vault.trash(path)` | Moves a file or folder to the vault's trash (`.trash`). |
| `vault.merge(path, into)` | Appends a note to another one, points the links to it at that one, and moves the note to the trash ([Note composer](note-composer.md)). Returns the path of the note that is left. |

## Python in a script

Scripts run in [Monty](https://github.com/pydantic/monty), a Python interpreter made for
running code safely. It understands most of everyday Python (functions, classes, dataclasses,
comprehensions, generators, f-strings, `match`, exceptions, `with`) and a part of the standard
library, among it `json`, `re`, `datetime`, `pathlib`, `math`, `random`, `csv`, `itertools`,
`collections`, `statistics` and `hashlib`.

- **No packages.** There is no `pip`; `import requests` or `import numpy` do not work.
- **No access to the system.** `subprocess`, `socket`, `threading` and the like do not exist,
  by design.
- **Your own modules.** A script can import other `.py` files that stand next to it
  (`import helper`), and those can use the `vault` module as well.

## Scripts and Obsidian

Obsidian does not run these scripts, and does not change them. It leaves `.py` files as they
are, and hides them in its file list unless **Files and links → Detect all file extensions**
is on. A link to a script (`[[Scripts/report.py]]`) works in both apps.

Two things to know when a vault is used with both:

- In Obsidian, clicking a `.py` file opens it with your system's default program for Python
  files. If that is the Python interpreter, the script is started there, outside the sandbox
  and without the `vault` module. Notes Vault itself never does this.
- Obsidian Sync copies `.py` files only if syncing of all other file types is switched on.

## In the terminal

The [terminal app](../advanced/terminal.md) shows a script as a listing in the same colours
(the terminal's own, or bold and dim alone where `NO_COLOR` is set); `i` or `e` edits it
in the vim-style editor (`Enter` keeps the indentation, `Tab` types blanks), `r` runs it, and
`s` stops it. The output tab shows the output as it shows a note; `y` allows what a script
asks for, and answers what it asks you: a text in a prompt, a choice in a list. A script that
runs is named in the status line from every tab, and its output tab is marked (`▶ report …`);
from another tab it is stopped with **Scripts: Stop running script** in the palette. The scripts
of the vault are commands of the palette (`:`) here as well.
