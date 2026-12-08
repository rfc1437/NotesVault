# Python on the vault (`run_python`)

`run_python` runs the code you give it in a sandboxed Python interpreter (Monty) with the
module `vault`. What the code prints is what you get back, together with its traceback if
it fails. Print what you want to know: nothing else comes back.

## When to use it

- Use `glob`, `search`, `read` and `edit` for looking things up and for changing one note.
- Use `run_python` for everything else the vault can do, and for work over many files:
  properties, tags, backlinks, tasks, bases, canvases, daily notes, templates, bookmarks,
  PDF export, renaming and moving (the links to a renamed file are rewritten by the app),
  counting and summarising across notes.

## What the code can and cannot do

- Everyday Python works: functions, classes, dataclasses, comprehensions, generators,
  f-strings, `match`, exceptions, `with`.
- Of the standard library there are, among others: `json`, `re`, `datetime`, `pathlib`,
  `math`, `random`, `csv`, `itertools`, `collections`, `statistics`, `hashlib`.
- No packages: there is no `pip`, and `import requests` or `import numpy` do not work.
- No network, no other program, no environment variables, no file outside the vault.
  `subprocess`, `socket`, `threading` do not exist.
- The vault can also be read with `open()` and `pathlib` under `/vault` (read-only). Changes
  go through the `vault` module only.
- Paths are relative to the vault, with `/` between folders: `Projects/Plan.md`. Folders
  whose name starts with a dot (`.git`, `.obsidian`, `.trash`) cannot be named, nor read with
  `open()` or `pathlib`.
- Lines are counted from 0 in the `vault` module (`insert`, `toggle_task`, `headings`, the
  `line` of `search`). The `read` tool numbers lines from 1.

## What the user is asked

Your code starts at once, and reads without a question. Changes are of five kinds: to notes,
to scripts (`.py` files), to other files (bases, canvases, folders), renaming or moving, and
trashing or merging. At the first change of a kind the user has not allowed yet, the code
waits and they are asked, with your code shown. If they say no, that call raises
`PermissionError`; what the code changed before that stays changed. So:

- Keep code that reads and code that changes apart where you can: look things up first,
  then change in a second, short piece of code. The user is then asked about code they can
  read at a glance.
- Do in one piece of code only what belongs together. Code that edits notes and also
  trashes files is asked for as both.
- If the user rejects, the code does not run. If a single call is refused while the code
  runs, it raises `PermissionError`. In both cases do not try the same change again by
  another route: tell the user what you wanted to do, and go on without it.

`vault.ask` and `vault.pick` put a question to the user and wait for the answer. Use them
sparingly: for a choice only the user can make.

## The `vault` module

{API}

## Example

```python
import vault

open_tasks = []
for path in vault.glob("Projects/**/*.md"):
    for number, line in enumerate(vault.read(path).splitlines()):
        if line.lstrip().startswith("- [ ]"):
            open_tasks.append((path, number, line.strip()))

print(f"{len(open_tasks)} open tasks")
for path, number, line in open_tasks[:50]:
    print(f"{vault.link(path)} line {number + 1}: {line}")
```
