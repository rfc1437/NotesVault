# NotesVault URL

A NotesVault URL is a link that opens a note, or does something else in the app, from outside
it: from a browser, a script, a launcher or another note-taking tool.

```
notesvault://open?vault=My%20Notes&file=Projects/Plan
```

## Get the link of a file

Run **Copy NotesVault URL** from the command palette, or choose it in the right-click menu of a
file, in **File → Share**, or in **More options (⋯) → Copy path**. The link of the current file
is put on the clipboard. On iPhone and iPad it is in the command palette and in the menu of
a file in the file tree (a long press).

## Form

```
notesvault://action?name=value&name=value
```

Values are percent-encoded: a space is `%20`, a slash `%2F` (a plain `/` in a path works too).

### Which vault

| Parameter | Meaning |
| --- | --- |
| `vault` | The name of a vault the app knows (the name of its folder), or its full path |
| `path` | The full path of a file. The vault is the known vault that holds it, otherwise the folder of the file is opened as a vault. |
| neither | The vault that is open |

If two known vaults have the same name, the app asks which one is meant.

| Where | A vault the app does not know |
| --- | --- |
| Windows, macOS, Linux | `path` opens the folder of the file as a vault; a `vault` that is not known does nothing and says so |
| iPhone and iPad | never opened: only a vault of the app's list is, also for `path` (no folder of an unknown file is opened as a vault). The link does nothing and says so. No two vaults have one name there, so nothing is asked |

## Actions

### open

Opens a vault, or a file in it.

| Parameter | Meaning |
| --- | --- |
| `file` | A note or file, by name or path, found like an [internal link](../linking/internal-links.md#how-a-link-finds-its-note). `.md` may be left out. A note that does not exist is created. |
| `exact` | The path of exactly one file of the vault, with its extension. Nothing else is opened in its place. |

```
notesvault://open?vault=My%20Notes
notesvault://open?vault=My%20Notes&file=Plan
notesvault://open?vault=My%20Notes&exact=Projects/Plan.md
notesvault://open?path=/home/me/notes/Projects/Plan.md
```

The links the app copies carry both `file` and `exact`, so they keep meaning the same file even
if another note of that name appears.

### new

Creates a note.

| Parameter | Meaning |
| --- | --- |
| `name` | The name of the note, optionally with folders. Without it the note is `Untitled`. |
| `content` | The text of the note |

If the name is taken, the new note gets a number.

```
notesvault://new?vault=My%20Notes&name=Inbox/Idea&content=Call%20Anna
```

### search

Opens the [search](../features/search.md) with `query`.

```
notesvault://search?vault=My%20Notes&query=launch
```

### daily

Opens today's [daily note](../features/daily-notes.md), creating it if needed.

```
notesvault://daily
```

## How links reach the app

| System | |
| --- | --- |
| macOS | The app registers the `notesvault://` scheme: such links open it from anywhere. |
| Windows, Linux | Pass the link to the program: `notes-vault "notesvault://open?vault=My%20Notes"` |

`obsidian://` links are not handled.
