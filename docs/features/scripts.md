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

What the script prints appears in a tab of its own, the **output tab**, and is shown as
Markdown: headings, lists, tables and code blocks look as they do in a note, and links
(`[[Note]]`, `#tag`, web addresses) can be clicked. Use `vault.link(path)` to print a link that
leads to exactly that file.

- While the script runs, the output grows block by block: a paragraph, table or list appears
  once the empty line after it is printed, the lines of a code block one by one. If the script
  prints nothing for a moment, the lines printed so far are shown anyway.
- **Stop** ends a running script at once. **Run again** starts it anew; the new output replaces
  the old one.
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
- **Change notes.** Creating files, writing and adding to notes and setting properties is done
  by the app, as if you had done it: the change is saved at once, open tabs follow, and a
  note that is overwritten has its [snapshots](file-recovery.md).
- **Rename, move, trash — after you allow it.** The first time a run wants to rename, move or
  trash something, or to replace a file that is no note, the output tab asks
  (**The script wants to …**) and the script waits. **Allow** lets this run do such things from
  then on; **Stop** ends it with nothing changed. The answer is asked again for every run.
- **Nothing else.** No file outside the vault, no other program, no network, no environment
  variables.

Treat a script you did not write like any program you did not write: read it before you allow
it to rename, move or trash.

## The `vault` module

Paths are relative to the vault and use `/` (`Projects/Plan.md`). Line numbers start at 0, as
in `text.split("\n")`. Where something is wrong, an ordinary Python exception is raised
(`FileNotFoundError`, `FileExistsError`, `ValueError`, `TypeError`, `OSError`) that the script
can catch.

### Reading

| Function | Result |
| --- | --- |
| `vault.notes()` | The paths of all notes. |
| `vault.files()` | The paths of all other files (attachments, canvases, bases, scripts). |
| `vault.glob(pattern)` | The paths of the notes and files that match the pattern: `*` any characters in a name, `?` one character, `**` any folders. `"**/*.md"` is every note, `"Daily/*"` everything directly in `Daily`. Case is ignored. |
| `vault.read(path)` | The text of a note or text file, as the app holds it (including what is typed and not saved yet). |
| `vault.search(query)` | The lines that contain the query, case ignored: a list of `{"path", "line", "text"}`. |
| `vault.resolve(link)` | The path a link target leads to (`"Plan"`, `"[[Plan]]"`, an alias), or `None`. |
| `vault.link(path)` | A wiki link to the file as the app would write it, for example `[[Plan]]`. |
| `vault.backlinks(path)` | The paths of the notes that link to the file. |
| `vault.links(path)` | The links of a note: a list of `{"target", "path"}`; `path` is `None` for a note that does not exist yet. |
| `vault.tags()` | Every tag of the vault with the number of notes that carry it: `{"#work": 3}`. |
| `vault.properties(path)` | The [properties](../editing/properties.md) of a note: text values as `str`, lists as `list`. |

### Changing

| Function | What it does |
| --- | --- |
| `vault.create(path, text="")` | Makes a new file and returns its path. Fails with `FileExistsError` if one is there. |
| `vault.write(path, text)` | Replaces the text of a note, or makes the file if there is none. Replacing a file that is no note asks first. |
| `vault.append(path, text)` | Adds text at the end of a note, on a new line. |
| `vault.insert(path, line, text)` | Inserts text into a note before the given line. |
| `vault.set_property(path, key, value)` | Sets a property of a note to a text, number, `True`/`False` or list; `None` removes it. |
| `vault.open(path)` | Shows the file in a tab. |

### After you allow it

| Function | What it does |
| --- | --- |
| `vault.rename(path, name)` | Renames a file or folder (the new name without the extension) and rewrites the links to it. Returns the new path. |
| `vault.move(path, folder)` | Moves a file or folder into another folder (`""` is the top of the vault). Returns the new path. |
| `vault.trash(path)` | Moves a file or folder to the vault's trash (`.trash`). |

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
asks for.
