# Settings

Open the settings with `Ctrl+,`, the gear at the bottom of the left sidebar, or
**Preferences…** in the menu.

![The settings window](../images/settings.png)

Settings apply to the app, not to one vault. The window and the
[terminal app](../advanced/terminal.md) share them.

## Editor

| Setting | Default | What it does |
| --- | --- | --- |
| Language | English | English or Deutsch. The macOS menu bar changes after a restart. |
| Default view for new tabs | Editing view | Open notes for editing or in the Reading view. |
| Smart quotes and dashes | off | **Quotes**: `"` and `'` become curly quotes. **Dashes**: `--` becomes an em dash. |
| Text Replacement | off | `(c)` → ©, `(r)` → ®, `(tm)` → ™, `->` → →, `<-` → ←, `...` → … |
| Default editing mode | Live Preview | Live Preview or Source mode. |
| Readable line length | on | Limits the width of the text. |

See [Views and editing mode](../editing/views-and-editing-mode.md) and
[Editing aids](../editing/editing-aids.md#substitutions).

With **Deutsch** the whole interface is in German, the command palette included:

![The command palette in German](../images/german.png)

## Appearance

![The Appearance page](../images/settings-appearance.png)

| Setting | Default | What it does |
| --- | --- | --- |
| Base color scheme | Dark | Light or Dark. |
| Font size | 16 | Size of the note text, 12 to 26. |
| Theme | Default | Default, Nord, Solarized, Sepia or High contrast. |
| Accent color | the theme's | Colour of links, selections and highlights. **Reset** returns to the theme's. |

## Files & links

![The Files & links page](../images/settings-files-links.png)

| Setting | Default | What it does |
| --- | --- | --- |
| Default location for new attachments | empty | Folder for dropped and pasted files. Empty is the top folder of the vault. See [Attachments](../editing/attachments.md). |
| Automatically update internal links | always on | Renaming or moving a file updates the links to it. |
| Open web links in the app | off | Web links open in a [web viewer](../features/web-viewer.md) tab instead of the browser. |
| Folder for unique notes | empty | Where [unique notes](../features/daily-notes.md#unique-notes) are made. |

## Templates

**Template folder location** (default `Templates`): the notes of this folder are offered by
**Insert template**. See [Templates](../features/templates.md).

## Vault

Shows the folder of the open vault. **Open another vault…** chooses another folder.

## Hotkeys

Your own keys for commands. See [Hotkeys](hotkeys.md).

## File recovery

**Snapshot interval (minutes)** (default 5) and **Keep for (days)** (default 7), followed by the
snapshots themselves. See [File recovery](../features/file-recovery.md).

## AI agent

The endpoint the [agent](../features/agent.md) talks to, its key and model, and what it is
always allowed to change in this vault. The page is described [there](../features/agent.md#set-it-up).
Empty **Base URL**: there is no agent.

## Elsewhere

- **View → Ribbon** hides or shows the ribbon.
- **Backlinks in document** is in the More options (⋯) menu of a note.
- **Edit → Substitutions** switches smart quotes, smart dashes and text replacement.
