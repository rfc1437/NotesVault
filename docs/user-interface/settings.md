# Settings

Open the settings with `Ctrl+,`, the gear at the bottom of the left sidebar, or
**Preferences…** in the menu.

![The settings window](../images/settings.png)

Settings apply to the app, not to one vault. What is set for one vault alone (its folders
for templates, attachments and unique notes, and a git sign-in of its own) is in the
[vault preferences](../files/manage-vaults.md#vault-preferences). The window and the
[terminal app](../advanced/terminal.md) share both.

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
| Trackpad scroll speed | 1.5 | Linux only: how fast two fingers on a trackpad scroll, 0.5 to 4. See [Trackpad scrolling on Linux](#trackpad-scrolling-on-linux). |
| Theme | Default | Default, Nord, Solarized, Sepia or High contrast. |
| Accent color | the theme's | Colour of links, selections and highlights. **Reset** returns to the theme's. |

### Trackpad scrolling on Linux

macOS and Windows scroll a trackpad themselves: the content follows the fingers at the speed
set in the system and keeps moving for a moment after they lift. Linux leaves both to the
program, so under Wayland Notes Vault does it:

- two fingers scroll at **Trackpad scroll speed** times what the system reports;
- when the fingers lift while moving, the scroll coasts on and slows down. A click, a key or
  a new scroll stops it;
- at the end of a list the content gives a little and springs back.

A mouse wheel is not affected. Under X11 the system reports neither precise distances nor the
lift of the fingers, so a trackpad scrolls there as a wheel does. The setting is not shown on
macOS and Windows.

## Files & links

![The Files & links page](../images/settings-files-links.png)

| Setting | Default | What it does |
| --- | --- | --- |
| Folders for attachments and unique notes | | Set for each vault: **Vault preferences…** opens the [preferences](../files/manage-vaults.md#vault-preferences) of the open vault. |
| Automatically update internal links | always on | Renaming or moving a file updates the links to it. |
| Open web links in the app | off | Web links open in a [web viewer](../features/web-viewer.md) tab instead of the browser. |
| Text files: megabytes shown | 4 | How much of a text file is shown. 0 = no limit, as for all that follow. See [Limits](../features/text-and-data-files.md#limits). |
| Workbooks, documents, presentations: megabytes shown | 32 | A larger file is not opened until you ask for it. |
| Sheets: rows shown | 50,000 | The rows shown of each sheet of a workbook. |
| Agent and scripts: megabytes of a workbook, document or presentation read | 32 | A larger file is not given to the [agent](../features/agent.md) or a [script](../features/scripts.md). |
| Agent and scripts: rows of a sheet read | 2000 | The rows of each sheet they get. |
| Agent: kilobytes a tool gives at once | 48 | The longest answer of one tool call of the agent. |
| Agent: lines of a file read at once | 2000 | The most lines one read of the agent gives. |

## Templates

**Template folder location** (default `Templates`): the notes of this folder are offered by
**Insert template**. See [Templates](../features/templates.md). The folder is set for each
vault: **Vault preferences…** opens the
[preferences](../files/manage-vaults.md#vault-preferences) of the open vault.

## Vault

Shows the folder of the open vault. **Open another vault…** chooses another folder.

## Hotkeys

Your own keys for commands. See [Hotkeys](hotkeys.md).

## File recovery

**Snapshot interval (minutes)** (default 5) and **Keep for (days)** (default 7), followed by the
snapshots themselves. See [File recovery](../features/file-recovery.md).

## AI agent

The endpoint the [agent](../features/agent.md) talks to, its key and model, its web access, and what it is
always allowed to change in this vault. The page is described [there](../features/agent.md#set-it-up).
Empty **Base URL**: there is no agent.

## Git

![The Git page](../images/settings-git.png)

| Setting | Default | What it does |
| --- | --- | --- |
| Show changes side by side | off | A [diff tab](../features/git.md#the-changes-of-a-file) shows what was beside what is, in two columns. |
| Check the remote in the background | on | The app [checks the vault's remote](../features/git.md#remote-changes) by itself, to show what a pull would bring. |
| Minutes between checks | 5 | How often it checks, 1 to 1440; after a check that failed it waits longer, up to an hour. |
| Stored sign-ins | none | The hosts a [sign-in](../features/git.md#sign-in) at a git remote is kept for. **Forget** removes one. |

See [Git](../features/git.md#settings).

## Elsewhere

- **View → Ribbon** hides or shows the ribbon.
- **Backlinks in document** is in the More options (⋯) menu of a note.
- **Edit → Substitutions** switches smart quotes, smart dashes and text replacement.
