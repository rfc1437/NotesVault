# Hotkeys

`Ctrl` means `⌘` on macOS, except where noted.

## Default keys

### App

| Keys | Action |
| --- | --- |
| `Ctrl+P` | Command palette |
| `Ctrl+O` | Quick switcher |
| `Ctrl+N` | New note |
| `Ctrl+T` | New tab |
| `Ctrl+W` | Close tab |
| `Ctrl+Tab` / `Ctrl+Shift+Tab` | Next / previous tab (`Ctrl` on macOS too) |
| `Ctrl+Alt+←` / `Ctrl+Alt+→` | Navigate back / forward |
| `Ctrl+E` | Toggle reading view |
| `Ctrl+G` | Graph view |
| `Ctrl+Shift+F` | Search in all files |
| `Ctrl+F` | Find in the current note |
| `Ctrl+Alt+F`, `Ctrl+H` | Find and replace in the current note |
| `Ctrl+,` | Settings |
| `Ctrl+0`, `Ctrl+=`, `Ctrl+-` | Actual size, zoom in, zoom out |

### Editing

| Keys | Action |
| --- | --- |
| `Ctrl+B` / `Ctrl+I` | Bold / italics |
| `Ctrl+K` | Markdown link |
| `Ctrl+L` | Task list |
| `Ctrl+/` | Comment |
| `Ctrl+Shift+K` | Delete the current line |
| `Tab` / `Shift+Tab` | Indent / outdent a list line |
| `Ctrl+Z` / `Ctrl+Shift+Z` | Undo / redo |
| `Ctrl+X` `Ctrl+C` `Ctrl+V` | Cut, copy, paste (without a selection, cut and copy take the line) |
| `Ctrl+A` | Select all |

Lists such as the command palette, the quick switcher and the link suggestions use `↑` `↓`,
`Enter` and `Esc`. Tables of a base have keys of their own: [Views](../bases/views.md#keys).
In the message field of the Git panel, `Ctrl+Enter` commits: [Git](../features/git.md#commit).

## Set your own hotkeys

![The Hotkeys page of the settings](../images/hotkeys.png)

1. Open **Settings → Hotkeys**.
2. Find the command. The field at the top filters the list.
3. Select **+** next to it and press the key combination. `Esc` cancels.

Select **✕** next to a key of your own to remove it.

- Every command of the [command palette](command-palette.md) can get a key.
- A combination belongs to one command: giving it to another takes it from the first.
- Your key is added to the default key of the command; the default key keeps working.
- Your keys are tried before the default ones, so a combination you assign wins.

**Help → Open Help** shows all commands with their default keys.

![The list of keyboard shortcuts](../images/help.png)
