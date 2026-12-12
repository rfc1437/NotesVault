# The iPhone and iPad app

Notes Vault is being built for iPhone and iPad: a native app over the same core as the window
and the [terminal app](terminal.md). It is not finished and not in the App Store. This page
describes what the app does today; it grows with the app.

| iPad | iPhone |
| --- | --- |
| ![The file tree beside a note, with the tabs above it](../images/ios-ipad-main.png) | ![The file tree](../images/ios-iphone-files.png) |

## What works today

- **Vaults**: create one, switch between them, forget one.
- **The file tree**: open files, open and close folders, new note, new folder, rename, move,
  delete (to the vault's trash), bookmarks.
- **Tabs**, and back and forward through what you looked at.
- **The command palette** and **the quick switcher**.
- **Settings**.
- **The reading view** of a note: headings, lists, tasks to tick, quotes, callouts, code,
  tables, links, tags, footnotes, math, Mermaid flowcharts, embedded pictures, PDFs, sounds
  and notes, folding, and the notes that link here. See [below](#reading-a-note).
- **Editing a note** in Live Preview (the note as it is drawn; the block you tap turns
  into its Markdown) or in Source mode (all of its Markdown), with the editing aids of
  the window: lists that continue, completion of links, tags and slash commands, the
  Format and Insert commands, undo and redo, find and replace; and the **properties** of
  a note. See [below](#editing-a-note). What you type is saved by itself.

Still to come, in this order: search and the side panels (backlinks, outline, tags, properties), git, pictures
and other attachments, bases, the canvas, the graph. Until its part is built, a canvas, a
base, a picture or another file that is no note opens as a page with its name.

What will stay different from the window (no agent, no scripts, git over `https://` only)
is listed in [IPHONEGAP.md](../../IPHONEGAP.md).

## Where the vaults are

A vault is a folder in the app's own folder, which the Files app shows under **On My
iPhone › Notes Vault**. There are two ways to get one today:

- **Create new vault** makes an empty one with a welcome note.
- Copy a folder of Markdown files into the app's folder with the Files app. It then appears
  in the vault list under **Open folder as vault**; tap it to open it.

Cloning a vault from a git remote comes with the git part.

**Forget** takes a vault off the list. Its folder and files stay, and the folder is offered
under **Open folder as vault** again.

The app does not notice when another app changes a file of the open vault. **Read the vault
again** in the command palette takes such changes in.

## Getting around

On an iPad the file tree stands beside the file, with the tabs above it. On an iPhone the
file tree comes first; a file you open slides over it, and the arrow at the top left leads
back to the tree.

| Control | Does |
| --- | --- |
| Box, top left of the file tree | The vault list: switch, create, forget (swipe a vault to the left) |
| Folder with a plus, note with a pencil | New folder, new note |
| Long press on a file | Its menu: open in new tab, bookmark, rename, move, delete |
| Long press on a folder | Its menu: new note and new folder inside it, rename, move, delete |
| Gear, below the file tree | Settings |
| Magnifying glass | Quick switcher: type part of a name, tap the file (its path stands below its name). Return opens the first one, or creates a note of the name you typed if there is none |
| ⌘ | Command palette: every command, to search by name |
| `‹` `›` below the file | Back and forward |
| Book or pencil, top right of a note | Switches between the reading view and editing |
| `</>`, top right of a note that is edited | Switches between Live Preview and Source mode |
| List, top right of a note in the reading view | The outline: the headings of the note; tap one to go there. **Outline** in the command palette lists them to search |
| Bookmark, top right of the file | Bookmarks the file, or removes the bookmark. Bookmarks are listed above the file tree |
| Number in a square (iPhone) | The tabs: tap one to show it, the cross closes it, `+` opens a new one. On an iPad the tabs are above the file |

With a keyboard attached, `⌘O` opens the quick switcher and `⌘P` the command palette; the
keys of the editor are listed [below](#editing-a-note).

A new note is called "Untitled" and a new folder "Untitled folder"; rename it from its menu
(a file that is shown also with **Rename file** in the command palette).

![The command palette](../images/ios-iphone-palette.png)

## Reading a note

The book at the top right of a note shows it in the reading view, the pencil brings back
the note to type into. **Toggle reading view** in the command palette does the same, and
the settings say which view a new tab starts in.

| A note in the reading view | Further down: a table, a diagram, a picture, the linked mentions |
| --- | --- |
| ![A note in the reading view](../images/ios-iphone-note.png) | ![A table, a flowchart, a picture and the linked mentions](../images/ios-iphone-blocks.png) |

The note looks as it does in the window's [reading view](../editing/views-and-editing-mode.md).
What you can do in it:

| Tap | Does |
| --- | --- |
| The box of a task | Ticks the task or clears it, in the note's text |
| A link to a note | Opens the note, at the heading the link names. A link to a note that does not exist yet (paler) creates it |
| A web link | Opens it in the system's browser |
| The number of a footnote | Shows the footnote's text |
| The arrow beside a heading, a list item with items below it, or the title of a callout | Folds what is below it, or shows it again |
| The name above an embedded note | Opens that note |
| The first page of an embedded PDF, the name of an embedded base or other file | Opens the file in the tab |
| An embedded sound | Plays it, or pauses |
| A note under **Linked mentions**, below the text | Opens the note that links here |

Embedded pictures are shown in the width the embed asks for (`![[photo.png|300]]`), and
never wider than the note. A Mermaid flowchart that is wider than the note, and a wide
table, scroll sideways. Tapping a tag does nothing yet: it will search for the tag once
search is built.

## Editing a note

There are two ways to edit, as in the window
([Views and editing mode](../editing/views-and-editing-mode.md)). The `</>` button at the
top right switches between them, as does **Toggle Live Preview/Source mode** in the
command palette; the settings say which one a new tab starts in.

### Live Preview

The note is shown as in the reading view. Tap a block and that block alone turns into its
Markdown, with the cursor where you tapped; the bar of the editor appears above the
keyboard.

| iPhone | iPad |
| --- | --- |
| ![Live Preview: the properties, and a paragraph being edited as Markdown](../images/ios-iphone-live.png) | ![The same on an iPad](../images/ios-ipad-live.png) |

| Do | To |
| --- | --- |
| Tap a block | Edit it. A link, the box of a task and a fold arrow still do what they do in the reading view |
| Tap another block | Edit that one; the first is drawn again |
| **Done** in the bar, or a tap on **Linked mentions** | Stop editing: every block is drawn |
| Tap the empty space below the text | Write on at the end of the note |
| Delete at the start of a block | Join it to the block above |
| **Select All** in the text menu | Select the whole note, as Markdown |
| Drag the note down | Put the keyboard away. The block stays open |

With a keyboard attached: `↑` `↓` in the first or last row of a block, and `←` `→` at its
start or end, go into the block beside it; `⌘↑` and `⌘↓` go to the first and last line of
the note; `⇧` with an arrow at the edge of a block takes the next block into the editor, so
that a selection can span several; `Esc` stops editing.

Undo, find and replace, and the Format and Insert commands work on the block that is open.
To find something in the whole note, switch to Source mode.

The **properties** of the note are edited above the text:

| Control | Does |
| --- | --- |
| The value of a property | Type a new one, then Return (leaving the field or the app takes it too). A list or tags: the items with commas between them. A date: `YYYY-MM-DD` |
| The switch of a checkbox | Ticks it or clears it |
| The name of a property | A menu: its type (Text, List, Tags, Number, Checkbox, Date, Date & time), and **Remove property** |
| **+ Add property** | Asks for a name and adds the property. **Add file property** in the command palette does the same, also for a note that has none yet |

What they mean is described in [Properties](../editing/properties.md).

### Source mode

All of the note's Markdown, to type into: headings are bold, links and tags coloured, code
in the font of code.

![A note being edited: a link is completed, the bar of the editor above the keyboard](../images/ios-iphone-source.png)

On an iPad, beside the files:

![The same on an iPad](../images/ios-ipad-source.png)

### Editing aids

Both ways of editing help as the window's editor does (see [Editing aids](../editing/editing-aids.md)):

- **Return** continues a list, a numbered list, a task list or a quote; on an empty item it
  ends the list, or moves an indented item out one level.
- Type `[[` and part of a name for the **notes, headings (`[[Note#`) and files** that fit,
  `#` and a letter for the **tags** of the vault, `/` at the start of a line or after a
  space for the **slash commands**. The list stands above the bar: tap a row to take it;
  the cross closes the list until you type on. With a keyboard attached, `↑` `↓` choose,
  Return or Tab takes, Esc closes.
- Smart quotes, smart dashes and text replacement, where the settings switch them on.

The **bar** stands above the keyboard (at the foot of the note when a keyboard is attached):

| Control | Does |
| --- | --- |
| Arrows back and forward | Undo, redo |
| Page with a magnifying glass, two arrows in a square | Find, find and replace |
| Indent, outdent | Move a list item in or out one level (indent puts a tabulator elsewhere) |
| **Format** | Heading 1 to 6, Body, Bold, Italics, Code, Highlight, Strikethrough, Math, Comment, Clear formatting: on what is selected, or with the cursor between the marks |
| **Insert** | Link, Markdown Link, Callout, Quote, Code Block, Math Block, Table, Footnote, Bullet List, Numbered List, Task List |

The same commands are in the command palette while a note is edited (**Format: Bold**,
**Insert: Table**, **Search current file**…).

**Find** shows a line above the bar: type what to look for (upper and lower case make no
difference), the hits are marked in the text and counted (`1 of 3`), the arrows go to the
next and the previous one. The two arrows open a second line to **Replace** the hit you
are at, or **Replace all**. It finds as the window does:
[Find and replace](../editing/find-and-replace.md).

With a keyboard attached:

| Key | Does |
| --- | --- |
| `⌘Z`, `⇧⌘Z` | Undo, redo |
| `⌘F`, `⌥⌘F` | Find, find and replace |
| `⌘B`, `⌘I`, `⌘/` | Bold, italics, comment |
| `⌘K`, `⌘L` | Markdown link, task list |
| `Tab`, `⇧Tab` | Indent and outdent a list item |

Drag the text down to put the keyboard away.

## Saving

There is no save command. What you type is saved a moment after the last keystroke, and
everything, including the open tabs, is saved when you leave the app. The next start shows
the file you left.

If a file was changed on disk while you also changed it in the app, the app asks: **Reload**
takes the version on disk and drops your changes, **Overwrite** keeps yours.

## Settings

The language of the interface (English, Deutsch), the default view and editing mode for new
tabs, readable line length, smart quotes, smart dashes and text replacement, how many
megabytes of a text file are shown, and for the open vault the folders for templates,
attachments and unique notes and how often and how long snapshots are kept. They mean what
they mean in the window: see [Settings](../user-interface/settings.md). Some of them only
take effect once the part they belong to is built.

The text follows the text size set in the system's settings, and the app follows the
system's light or dark appearance.

## Building it

The app is built from source with Xcode; see
[iPhone and iPad](../../README.md#iphone-and-ipad) in the README.
