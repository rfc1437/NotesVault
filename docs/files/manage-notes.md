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
the file moves to the `.trash` folder inside the vault.

- Nothing is deleted for good. To get a file back, move it out of `.trash` with the file
  manager of your system; Notes Vault does not show that folder.
- Folders are not deleted from the app.

## When a change is refused

A file with changes that are not saved yet cannot be moved or deleted, and a move is refused
while a note that might link to the file cannot be read. Wait for the save, or resolve the
[conflict](saving.md#when-a-file-changes-outside-the-app), and try again.

## More from the file's menu

**Copy NotesVault URL** puts a [link to the file](../advanced/notesvault-url.md) on the
clipboard. **More options (⋯)** above the file also has **Copy path**, **Open in default app**
and **Reveal in Finder** / **Show in system explorer**.
