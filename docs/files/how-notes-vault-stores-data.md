# How Notes Vault stores data

## In the vault

The vault is your folder, and nearly everything in it is yours: notes as `.md` files, canvases
as `.canvas` files in the open [JSON Canvas](https://jsoncanvas.org) format, bases as `.base`
files, and attachments.

Notes Vault adds only this:

| In the vault | What it is |
| --- | --- |
| `.trash/` | Deleted files. See [Manage notes](manage-notes.md#delete). |
| `Name (unsaved draft).md`, `Name (other version).md` | Text that could not be saved to its note, kept next to it. See [Saving](saving.md). |
| `.nv-….tmp` | A hidden file that exists only while a file is being saved. |
| `.Name.saving` | A hidden folder that exists only while a note is merged into another one. |

There is no settings folder in the vault. Notes Vault neither reads nor writes `.obsidian`.

## Outside the vault

Settings and everything else the app remembers are in one folder per user:

| System | Folder |
| --- | --- |
| Windows | `%APPDATA%\NotesVault\data\` |
| macOS | `~/Library/Application Support/NotesVault/` |
| Linux | `$XDG_DATA_HOME/notesvault/`, usually `~/.local/share/notesvault/` |

| File | Holds |
| --- | --- |
| `settings.json` | The [settings](../user-interface/settings.md), the list of vaults, the open tabs, the collapsed folders of the file tree and the [preferences](manage-vaults.md#vault-preferences) of each vault, recent files, [bookmarks](../features/bookmarks.md), [workspaces](../user-interface/workspaces.md) and your [hotkeys](../user-interface/hotkeys.md) |
| `recovery/` | The snapshots of [File recovery](../features/file-recovery.md) |
| `app.ron` | Size and position of the window |

The window and the [terminal app](../advanced/terminal.md) share `settings.json`. Two running
copies of the app do not overwrite each other's changes: each change is merged into the file.

A settings file that cannot be read is put aside as `settings.json.damaged` and the app starts
with the defaults.

## What this means

- **Backup:** copy the vault folder. Bookmarks, workspaces and settings are not in it; copy the
  folder above as well if you want them.
- **Moving to another computer:** copy the vault folder and open it there.
- **Leaving:** your notes are Markdown files that every text editor reads.
