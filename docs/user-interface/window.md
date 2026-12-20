# The window

![The Notes Vault window](../images/main.png)

From left to right the window has the **ribbon**, the **left sidebar**, the **note area** with
its tabs, and the **right sidebar** (hidden at first).

## Title bar

| Part | What it does |
| --- | --- |
| Menu button (Windows, Linux) | Opens the [menus](#menus). On macOS they are in the system's menu bar. |
| Files, Search, Bookmarks | Choose what the left sidebar shows. |
| Toggle left sidebar | Hides or shows the left sidebar. |
| Tabs and **+** | The open [tabs](tabs.md); **+** opens a new one. |
| Toggle right sidebar | Hides or shows the right sidebar. |

## Ribbon

The strip of icons at the far left, top to bottom:

1. Open [quick switcher](../features/quick-switcher.md)
2. Open [graph view](../features/graph-view.md)
3. Create new [canvas](../features/canvas.md)
4. Open today's [daily note](../features/daily-notes.md)
5. Insert [template](../features/templates.md) (into the note shown)
6. Open [command palette](command-palette.md)
7. Create new [base](../bases/introduction.md)

At its bottom, always the last item: Open [trash](../files/manage-notes.md#the-trash).

**View → Ribbon** hides or shows it.

## Left sidebar

Drag its right edge to change the width.

In a small window the sidebar starts closed, in a larger one open: when the app starts, and
whenever you resize the window from one to the other. A window is small when it is under 800
points wide, or at most half as wide as the screen. **Toggle
left sidebar** shows or hides it at any size.

While it is closed, rest the pointer on the [ribbon](#ribbon) for a moment: the sidebar is shown over
the note area for as long as the pointer is on the ribbon or the sidebar, and goes when the
pointer leaves.

- **Files**: the folders and files of the vault. The buttons above the list are **New note**,
  **New folder**, **New canvas** and **Collapse/expand all**. Folders come first, then files,
  each in alphabetical order. See [Manage notes](../files/manage-notes.md).
- **Search**: text search in all notes. See [Search](../features/search.md).
- **Bookmarks**: the files you bookmarked. See [Bookmarks](../features/bookmarks.md).

At the bottom are the **vault button** (the name of the open vault; click it to
[switch vaults](../files/manage-vaults.md)), the **version** of the app and the **Settings**
gear.

## Note area

Above each note is a row with **back** and **forward** arrows, the path of the file, the button
for the [Reading view](../editing/views-and-editing-mode.md) and **More options** (⋯).

The large title above the text is the file name. Edit it to rename the file.

### More options

For a note the menu holds: Backlinks in document, Reading view, Source mode, Split right,
Split down, Open in new window, Rename…, Move file to…, Bookmark…, Merge entire file with…,
Add file property, Export to PDF…, Find…, Replace…, Copy path (NotesVault URL, relative path,
absolute path), Open version history, Open linked view (Backlinks, Outgoing links, Outline),
Open in default app, Reveal in Finder / Show in system explorer, Reveal file in navigation and
Delete file. Other files show the entries that apply to them.

## Right sidebar

Its views, chosen with the icons at its top:

| View | Shows |
| --- | --- |
| [Backlinks](../linking/backlinks.md) | Notes that link to the current note, and unlinked mentions |
| [Outgoing links](../linking/backlinks.md#outgoing-links) | The links in the current note |
| [Tags](../editing/tags.md) | Every tag of the vault with the number of notes |
| [Outline](../features/outline.md) | The headings of the current note |
| [Agent](../features/agent.md) | The AI assistant of the vault |
| [Git](../features/git.md) | The branch and the changed files of a vault in a git repository |
| [History](../features/git.md#the-history-of-a-file) | The commits that changed the current file |

## Status bar

At the bottom right of a note:

- **N backlinks**: click to open or close the right sidebar.
- The **view button**: click to go from Live Preview to Source mode to Reading view.
- **N words** and **N characters** of the note. See [Word count](../features/word-count.md).

## Menus

The menus are **File**, **Edit**, **Insert**, **Format**, **View**, **Window** and **Help**.
On macOS they are the native menu bar, which also has the system's entries (About, Services,
Hide, Full Screen …). On Windows and Linux the menu button at the top left opens them, followed
by **Preferences…** and **Quit**.

Good to know:

- **File → Open File…** opens a file of the vault. A file from elsewhere is copied into the
  vault as an [attachment](../editing/attachments.md) and opened.
- **File → New Window** opens an extra window with an empty tab. See [Tabs](tabs.md#windows).
- **File → Share** holds **Copy NotesVault URL**; on macOS also the system's share services.
- **Edit → Speech** reads the selection, or the note, aloud with the system voice.
- **View → Force Reload** reads all files of the vault from disk again.
- **View → Actual Size / Zoom In / Zoom Out** (`Ctrl+0`, `Ctrl+=`, `Ctrl+-`) scale the whole
  interface.
- **Window → Always on Top** keeps the window above other windows.
- **Help → Open Help** lists the commands with their keys; **Online Documentation** opens these
  pages the way [web links](settings.md#files--links) open: in the browser or in a web viewer
  tab; **Show Debug Info** shows version, system and vault figures to copy into a bug report.

## Light and dark

![The window in the light colour scheme](../images/light.png)

Run **Toggle light/dark mode** from the command palette, or choose the colour scheme, a theme
and an accent colour in [Settings](settings.md#appearance).
