# Saving and outside changes

## Saving

There is no save command. A change is written to its file about half a second after you stop
typing, and also when you switch tabs, close the tab or quit.

- A file is always replaced as a whole, so a crash or a full disk cannot leave half a note.
- If a file cannot be written, a message says so and the app tries again every few seconds.
- A note keeps the line endings of its file (`\n` or `\r\n`). A file with mixed line endings
  gets the kind most of its lines have, once it is edited. New notes use `\n`.

## When a file changes outside the app

Notes Vault watches the folder of the vault. Changes made by another program, such as an
editor, a sync tool or a script, show up right away:

- New, renamed and deleted files appear in the file list.
- An open note that you have not changed is reloaded in place; the cursor, the selection and
  the scroll position stay.

### Conflicts

If a file changes on disk while it also has changes here that are not saved yet, the app asks
**File changed on disk**:

| Answer | Result |
| --- | --- |
| **Reload** | Take the version on disk. Your unsaved changes here are dropped. |
| **Overwrite** | Write the version shown here over the one on disk. |

The file is not saved until you answer. Several conflicts are asked about one after another.

A file is saved whole: the new text is written to a hidden file next to it, put on the disk,
and takes the file's name in one step. Whatever ends the app or the machine, the file holds
all of the old text or all of the new one. What the file holds is looked at right before; a
change another program makes in the instant after that look is written over, and is found in
that program's own history or in the [snapshots](../features/file-recovery.md). Only where a
note is merged into another one is the other version kept, as `Name (other version).md`.

## Quitting

Quitting saves everything first. If something cannot be saved, the text is kept as a draft,
`Name (unsaved draft).md`, next to the note or as a [snapshot](../features/file-recovery.md).
Only when even that fails does the app ask before closing: **Stay**, **Try again** or **Quit
anyway**.

## If changes stop showing up

If the folder cannot be watched, the app tells you. **View → Force Reload** reads the whole
vault again and starts watching anew.

## Sync and backup

Because a vault is a plain folder, any sync or backup tool works with it. Notes Vault has no
sync of its own.
