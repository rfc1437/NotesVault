# Manage notes

Everything here happens to real files and folders of the vault.

## Create

| What | How | Named |
| --- | --- | --- |
| Note | `Ctrl+N`, **New note** above the file list, or the right-click menu of a folder | `Untitled`, `Untitled 1` … |
| Folder | **New folder** above the file list, or the right-click menu of a folder | `Untitled folder` |
| Canvas | **Create new canvas** (ribbon, file list, command palette) | `Untitled.canvas` |
| Base | **Create new base** (ribbon, folder menu, command palette) | `Untitled.base` |

`Ctrl+N` makes the note in the top folder of the vault; the folder menu makes it in that folder.
A new note or folder is ready to be named at once. Nothing is ever written over a file that
exists.

You can also create a note by name from the [quick switcher](../features/quick-switcher.md) or
by following a [link](../linking/internal-links.md#links-to-notes-that-do-not-exist) to it.

## Open

- Click a file to open it in the current tab.
- `Ctrl`-click, or **Open in new tab** in the right-click menu, to open it in a new tab.
- Click a folder to open or close it.

Files that are not notes show their type as a small label, such as `PDF` or `CANVAS`.

## Rename

- Edit the title above the note, or
- right-click the file or folder and choose **Rename…**, or
- run **Rename file** from the command palette.

`/`, `\` and `:` in a name become `-`. The extension stays. If the name is taken, the rename
is refused. Links to the file are [updated](../linking/internal-links.md#renaming-and-moving).

## Move

- Drag a file or folder onto a folder in the file list. Drop it on the empty space below the
  list to move it to the top of the vault.
- Or choose **More options (⋯) → Move file to…** and pick the folder.

Links follow, also for everything inside a moved folder.

## Delete

Right-click a file and choose **Delete**, or run **Delete current file**. After you confirm,
the file moves to the `.trash` folder inside the vault. Notes Vault remembers which folder it
came from (in its own data folder, not in the vault).

- Folders are not deleted from the app.
- What is in `.trash` is not part of the vault: the file list, search, links, the quick
  switcher, the agent and scripts never see it.

## The trash

Open it with the **trash icon at the bottom of the ribbon**, or run **Open trash**. The trash
tab lists everything in `.trash`, also what Obsidian or another program put there; a folder is
one item with the number of its files. Select an item to see it: a note as in the Reading
view, a picture, PDF or text file in its viewer, a folder as the list of its files, a file of
another kind as its name, size and date. Nothing there can be edited or opened in another
program. A link in a note there opens what it leads to only where that is in the vault: it
never makes a note. A Markdown link (`[label](Note.md)`) is read from the folder the note came
from; a web address opens in the browser as elsewhere.

| Button | What it does |
| --- | --- |
| **Restore** | Moves the item back to the folder it was deleted from, under its own name. If that folder is gone it is made again; an item without a record (deleted by Obsidian or by an earlier version) goes to the top folder of the vault. If the name is taken, it gets the next free one (`Note 1.md`); nothing is replaced. The line above the list says where it went. |
| **Delete for good** | Removes the item, a folder with everything inside it. |
| **Empty trash** | Removes everything in the trash. Also in the command palette. |

**Delete for good** and **Empty trash** ask first, naming the item or the number of items:
they cannot be undone. A link inside `.trash` is removed itself, never what it points to.

In the [terminal](../advanced/terminal.md), **Open trash** is a picker of the items, with
**Empty trash** last; `Enter` shows an item read-only in a Trash tab, where `u` restores it and
`d` deletes it for good.

Links are not changed by a delete or a restore: a link to a deleted note stays as it is, and
works again once the note is restored to the same place.

## When a change is refused

A file with changes that are not saved yet cannot be moved or deleted, and a move is refused
while a note that might link to the file cannot be read. Wait for the save, or resolve the
[conflict](saving.md#when-a-file-changes-outside-the-app), and try again.

## More from the file's menu

**Copy NotesVault URL** puts a [link to the file](../advanced/notesvault-url.md) on the
clipboard. **More options (⋯)** above the file also has **Copy path**, **Open in default app**
and **Reveal in Finder** / **Show in system explorer**.
