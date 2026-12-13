# The iPhone and iPad app

Notes Vault for iPhone and iPad is a native app over the same core as the window and the
[terminal app](terminal.md). It is built and tested in the simulator; it has not been run
on a device yet and is not in the App Store: you build it from source
([below](#building-it)). This page describes what the app does and how.

| iPad | iPhone |
| --- | --- |
| ![The file tree beside a note, with the tabs above it](../images/ios-ipad-main.png) | ![The file tree](../images/ios-iphone-files.png) |

## What it does

- **Vaults**: create one, switch between them, forget one.
- **The file tree**: open files, open and close folders, new note, new folder, rename, move,
  delete (to the vault's trash), bookmarks.
- **Tabs**, and back and forward through what you looked at.
- **The command palette** and **the quick switcher**; with a keyboard attached, the keys
  of the window (`⌘N`, `⌘P`, …).
- **`notesvault://` links**: a link opens its vault and its file; **Copy NotesVault URL**
  copies the link of a file.
- **Settings**.
- **The reading view** of a note: headings, lists, tasks to tick, quotes, callouts, code,
  tables, links, tags, footnotes, math, Mermaid flowcharts, embedded pictures, PDFs, sounds
  and notes, folding, and the notes that link here. See [below](#reading-a-note).
- **Editing a note** in Live Preview (the note as it is drawn; the block you tap turns
  into its Markdown) or in Source mode (all of its Markdown), with the editing aids of
  the window: lists that continue, completion of links, tags and slash commands, the
  Format and Insert commands, undo and redo, find and replace; and the **properties** of
  a note. See [below](#editing-a-note). What you type is saved by itself.
- **Search in all files**, and **the inspector** beside a note: the notes that link to it
  or name it, its own links, its outline and properties, the tags of the vault. See
  [below](#search-and-the-inspector).
- **File recovery**, **templates**, the **daily**, **unique** and **random note**, and the
  **note composer** (extract a selection, merge a note into another). See
  [below](#more-commands-for-a-note).
- **Git**: the changed files marked in the file tree, the Git panel, commit, a repository
  begun or cloned, fetch, pull and push over `https://` with a sign-in kept in the
  Keychain, merge with its conflicts, the history and the changes of a file. See
  [below](#git).

- **Pictures, PDFs, sounds, text and data files** in tabs of their own, the preview of
  the system (Quick Look) and the share sheet for every other file, and **attachments**
  added from the Files app, the photo library, the pasteboard or by a drop. See
  [below](#pictures-and-other-files).

- **Bases** in their five layouts, with views, sorting, grouping, filters, properties,
  search, cell editing with undo, export, and bases inside notes. See [below](#bases).

- **Canvas**: the board with its cards, groups and arrows, moved and zoomed with the
  fingers; cards are added, moved, resized, edited, connected, coloured and deleted, with
  undo. See [below](#canvas).

- **Graph view**: the notes as dots and their links as lines, moved and zoomed with the
  fingers; a tap opens a note. See [below](#graph).

What is different from the window (no agent, no scripts, git over `https://` only, and
more) is listed in [IPHONEGAP.md](../../IPHONEGAP.md).

## Where the vaults are

A vault is a folder in the app's own folder, which the Files app shows under **On My
iPhone › Notes Vault**. There are three ways to get one:

- **Create new vault** makes an empty one with a welcome note.
- **Clone a repository** (the second button of the vault list, or **Git: Clone
  repository…** in the command palette) asks for the `https://` address of a git
  repository and a name for its folder, and opens the clone as a vault. See [Git](#git).
- Copy a folder of Markdown files into the app's folder with the Files app. It then appears
  in the vault list under **Open folder as vault**; tap it to open it.

**Forget** takes a vault off the list. Its folder and files stay, and the folder is offered
under **Open folder as vault** again.

The app does not notice when another app changes a file of the open vault. **Read the vault
again** in the command palette takes such changes in.

## Getting around

On an iPad the file tree stands beside the file, with the tabs above it, and the inspector
beside a note once you opened it. The button at the top of the file tree puts the tree
away; the app starts with the tree and the inspector as you left them. In a narrow window
(Split View, Slide Over) the iPad shows what an iPhone shows. On an iPhone the file tree
comes first; a file you open slides over it, and the arrow at the top left leads back to
the tree. With a pointer, rows and buttons light up under it, and a secondary click opens
the menu a long press opens.

| Control | Does |
| --- | --- |
| Box, top left of the file tree | The vault list: switch, create, forget (swipe a vault to the left) |
| Folder with a plus, note with a pencil | New folder, new note |
| Long press on a file | Its menu: open in new tab, bookmark, copy NotesVault URL, rename, move, delete |
| Long press on a folder | Its menu: new note and new folder inside it, rename, move, delete |
| Gear, below the file tree | Settings |
| Magnifying glass over lines | Search in all files ([below](#search-and-the-inspector)) |
| Magnifying glass | Quick switcher: type part of a name, tap the file (its path stands below its name). Return opens the first one, or creates a note of the name you typed if there is none |
| ⌘ | Command palette: every command, to search by name; the keys a command is on stand beside it |
| `‹` `›` below the file | Back and forward |
| Book or pencil, top right of a note | Switches between the reading view and editing |
| `</>`, top right of a note that is edited | Switches between Live Preview and Source mode |
| List, top right of a note in the reading view | The outline: the headings of the note; tap one to go there. **Outline** in the command palette lists them to search |
| Sidebar at the right, top right of a note | The inspector ([below](#search-and-the-inspector)) |
| Bookmark, top right of the file | Bookmarks the file, or removes the bookmark. Bookmarks are listed above the file tree |
| Number in a square (iPhone) | The tabs: tap one to show it, the cross closes it, `+` opens a new one. On an iPad the tabs are above the file |

### Keyboard

With a keyboard attached the app has the keys of the window. Hold `⌘` for the system's
list of them.

| Key | Does |
| --- | --- |
| `⌘P` | Command palette |
| `⌘O` | Quick switcher |
| `⇧⌘F` | Search in all files |
| `⌘N` | New note |
| `⌘T`, `⌘W` | New tab, close the tab |
| `⌘E` | Reading view or editing |
| `⌘G` | Graph view |

The keys of the editor (`⌘B`, `⌘I`, `⌘K`, `⌘F`, …) are listed [below](#editing-a-note);
they work while the cursor is in the text.

### Links to a file

**Copy NotesVault URL** (the menu of a file in the file tree, or the command palette for
the file shown) puts a `notesvault://` link on the pasteboard. Tapped anywhere (a note of
another app, a reminder, a web page), it opens Notes Vault, the vault and the file. The
links are those of the window: see [NotesVault URLs](notesvault-url.md). A link opens only
a vault the app has in its list.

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
| A tag | Lists the notes that carry the tag |
| A web link | Opens it in the system's browser |
| The number of a footnote | Shows the footnote's text |
| The arrow beside a heading, a list item with items below it, or the title of a callout | Folds what is below it, or shows it again |
| The name above an embedded note | Opens that note |
| The first page of an embedded PDF, the name of an embedded file | Opens the file in the tab |
| A base inside the note (`![[x.base]]`, `![[x.base#View]]`, a ```` ```base ```` block) | Is drawn in place, in a height of its own: see [Bases](#bases) |
| An embedded sound | Plays it, or pauses |
| A note under **Linked mentions**, below the text | Opens the note that links here |

Embedded pictures are shown in the width the embed asks for (`![[photo.png|300]]`), and
never wider than the note. A Mermaid flowchart that is wider than the note, and a wide
table, scroll sideways.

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
| Tap a block | Edit it. A link, a tag, the box of a task and a fold arrow still do what they do in the reading view |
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

## Search and the inspector

**Search in all files** (the magnifying glass over lines, or the command of that name)
finds the notes that hold what you type, upper and lower case alike, as the window's
[search](../features/search.md) does. Each note is listed with its lines that match and
their numbers. Tap a line to open the note at that line; tap the name to open the note.
What you searched for is still there when you open the search again. A note that is
edited as its Markdown switches to Live Preview when a line of it is opened, as in the
window.

A tap on a tag, in a note or in the inspector, lists the notes that carry it, whether the
tag stands in their text or in their `tags` property, with the lines that write it.

| iPhone | iPad |
| --- | --- |
| ![The search with its hits](../images/ios-iphone-search.png) | ![The search on an iPad](../images/ios-ipad-search.png) |

**The inspector** (the button with the sidebar at the right, or **Toggle right sidebar** in
the command palette) shows what belongs to the note. On an iPad it stands beside the note
and stays while you go from note to note; on an iPhone it comes up over the note.

| Section | Shows | A tap |
| --- | --- | --- |
| Linked mentions | The notes that link to this one, each with its lines that do ([Backlinks](../linking/backlinks.md)) | Opens the note |
| Unlinked mentions | The notes that name this one without linking to it | Opens the note |
| Outgoing links | The links of this note; one to a note that does not exist says so | Opens the note, or creates it |
| Outline | The headings ([Outline](../features/outline.md)) | Goes to the heading; from Source mode the note switches to Live Preview |
| Properties | The properties and their values; they are edited in Live Preview | **+ Add property** adds one |
| Tags | Every tag of the vault with the number of notes that carry it ([Tags](../editing/tags.md)) | Lists those notes |

| iPhone | iPad |
| --- | --- |
| ![The inspector over a note](../images/ios-iphone-inspector.png) | ![The inspector beside a note](../images/ios-ipad-inspector.png) |

## More commands for a note

All of these are in the command palette.

| Command | Does |
| --- | --- |
| **Insert template** | Lists the notes of the template folder; the one you tap goes into the note at the line of the cursor, or at its end when nothing is being edited. See [Templates](../features/templates.md) |
| **Open today's daily note** | Opens the note named by today's date, and creates it if there is none ([Daily notes](../features/daily-notes.md)) |
| **Create new unique note** | A note named by the current time, in the folder the settings name |
| **Open random note** | Another note of the vault, by chance |
| **Note composer: Extract current selection** | While a note is edited: what is selected becomes a note of its own, and a link to it stands where it was |
| **Note composer: Merge current file with another file…** | Appends the note to the one you choose, points the links at that one and moves the note to the trash ([Note composer](../features/note-composer.md)) |
| **File recovery: Open saved snapshots** | Lists the snapshots of the note, newest first. Tap one to read it; **Restore** puts its text in place of the note ([File recovery](../features/file-recovery.md)) |

## Pictures and other files

A file that is no note opens in a tab, as in the window
([Attachments](../editing/attachments.md), [Accepted file formats](../files/accepted-file-formats.md)).

| iPhone | iPad |
| --- | --- |
| ![A picture in its tab](../images/ios-iphone-picture.png) | ![A CSV file as a table](../images/ios-ipad-table.png) |

| File | Its tab |
| --- | --- |
| A picture, an SVG | The picture. Two fingers zoom it, one moves it, two taps zoom in and back out. An animated picture stands still |
| A PDF | Its pages, to scroll and zoom; its text can be selected |
| A sound | A player: play and pause, and a slider through it |
| A text or data file (`txt`, `json`, `xml`, `yaml`, `csv`, a script…) | Its text in colours. JSON and XML also **Formatted**, a CSV or TSV file as a **Table**; **As in file** shows it as it is written. Of a long file the first megabytes are shown (4, or what **Text files: megabytes shown** in the settings says); **Load the whole file** (also in the command palette) shows it as far as the app reads a text file at all: its first 64 MB. It holds for the file in that tab, until the tab is closed |
| Anything else (a workbook, a document, an archive…) | Its name, with **Quick Look** (the preview of the system) and **Share** |

**Share** (the button above every file, and in the command palette) opens the share sheet
of the system for the file: this is what **Open in default app** is in the window.
**Quick Look** is in the command palette for every file.

Inside a note, an embedded picture is drawn, of a PDF its first page, a sound can be
played; any other embedded file is its name, and a tap opens its tab.

### Add an attachment

While a note is shown:

| Way | What happens |
| --- | --- |
| **Insert Attachment…** (the **Insert** menu of the editor's bar, or the command palette) | Choose files in the Files app; each is copied into the vault and embedded |
| **Insert Photo…** (the same two places) | Choose a picture of the photo library; the app sees only what you choose |
| **Paste** in the editor, with a picture on the pasteboard | It is saved as `Pasted image 2026-12-01 14.30.png` and embedded |
| Drop a file or a picture on the note (iPad) | It is copied and embedded. A link, or a picture of a web page that comes with its link, is not taken for a file |

Where the file goes, what it is named when that name is taken, and how the note names it
are the vault's rules, as in the window: [Attachments](../editing/attachments.md). The
embed goes in at the cursor, or at the end of the note when nothing is being edited. It
goes into the note that was shown when you chose the file, also when you have opened
another one before a large file has arrived; where another vault is open by then, nothing
is added and the app says so. A file that cannot be loaded is told too. The original stays
where it was.

## Bases

A `.base` file opens in a tab and shows its notes as the window does
([Bases](../bases/introduction.md), [Views](../bases/views.md), [Filters](../bases/filters.md)).
What a base selects, how it sorts, groups and sums up and what a filter means is the same
code as in the window; the file it writes is the same too.

| iPhone | iPad |
| --- | --- |
| ![A base as cards](../images/ios-iphone-base.png) | ![A base as a table](../images/ios-ipad-base.png) |

The bar above the rows (swipe it sideways on an iPhone):

| Button | Does |
| --- | --- |
| The name of the view | Switches to another view; **Add view** with a layout, **View settings**, **Delete view** |
| **Layout** | Table, Cards, List, Kanban or Map for the view shown |
| **Sort**, **Group by** | A form: the properties the view is sorted by (add one, turn it around, remove it), and the property it is grouped by, with the order of the groups |
| **Filter** | A form for **This view** or **All views**: **+ Add filter** adds a condition of a property, an operator and a value, **Formula…** one written as a [formula](../bases/functions.md). Swipe a row to delete it. **Save** writes the filter |
| **Properties** | The columns shown: drag to reorder, delete to hide; below them the properties that can be added |
| **Search…** | A field above the rows; the rows that contain the text stay |
| **Undo**, **Redo** | Take back the last change of a cell, or make it again |
| **Share** | **Export CSV** or **Export Markdown**: the rows as shown, handed to the share sheet as a file |
| **New note** | A note in the folder of the base |

**View settings** holds the name of the view, its layout, the options of the layout (row
height of a table, markers of a list, the image property of cards and of a kanban, the
coordinates and marker colour of a map) and the limit of rows.

The layouts:

- **Table:** one row for each note; it scrolls sideways where the columns are wider than
  the screen. A tap on a column heading sorts by it, sums it up (**Summarize…**) or hides it.
- **Cards:** as many beside each other as fit, with the cover the view names.
- **List:** the first property of the view as the item, the other properties behind or
  below it.
- **Kanban:** a column for each value of the property the view is grouped by. **Move to**
  under a card moves it to another column; **+ Card** makes a note in the column.
- **Map:** Apple's map with a marker for each note that has coordinates. Tap a marker to
  open its note.

A tap on the name of a note opens it. A group folds with the arrow before its name.

### Edit a cell

1. In a table, tap a cell of a property of a note (file properties and formulas are
   computed and cannot be edited). A checkbox is ticked by the tap, in every layout.
2. Change the text. A date also has the date picker of the system. An empty text removes
   the property from the note.
3. Tap **Save**. **Cancel**, or the form drawn down, leaves the note as it was.

The note's front matter is changed at once. **Undo** in the bar takes it back.

### Bases and notes

- **New base:** **Bases: Create new base** in the command palette, or **New base** in the
  menu of a folder (long press).
- **Insert a base into a note:** **Bases: Insert new base** in the command palette or in
  the **Insert** menu of the editor's bar. It adds a ```` ```base ```` block.
- A base inside a note is drawn in the reading view and in Live Preview, with its own
  scrolling where it has many rows. Its notes open on a tap; nothing is edited there. In
  Live Preview a tap on the word `base` above a block opens its source.

The buttons of the bar are also in the command palette while a base is shown, under
**Bases: …**. Switching to another view and the menu of a column heading are in the bar
and the table only.

Not there: editing a text in cards, a list or a kanban (edit it in a table view), drag
and drop of kanban cards, selecting several cells, copy and paste,
formulas, summaries of your own and column names and widths are set in the window or in
the file; the app shows them.

## Canvas

A `.canvas` file opens in a tab as its board ([Canvas](../features/canvas.md)). It is the
same file the window and Obsidian write. **Create new canvas** in the command palette
makes one.

| iPhone | iPad |
| --- | --- |
| ![A canvas on an iPhone](../images/ios-iphone-canvas.png) | ![A canvas on an iPad](../images/ios-ipad-canvas.png) |

On the board:

| To | Do this |
| --- | --- |
| Move the board | Drag the background |
| Zoom | Pinch, or use the magnifying glasses of the bar; the arrows button shows all cards |
| Select a card or an arrow | Tap it. A group is taken by the strip at its top |
| Move a card | Drag it |
| Resize a card | Select it, then drag the round handle at its corner |
| Edit a text card | Tap it twice and type Markdown. **Done** in the bar, or a tap elsewhere, ends it |
| Add a text card | Tap the background twice |
| Open the note or file of a card, or the address of a web card | Tap the card twice |

The bar above the board (swipe it sideways on an iPhone):

| Button | Does |
| --- | --- |
| **+** | **Add card** (text), **Add note** (a note or file of the vault, chosen from a list), **Add link** (a web address), **Add group** (a frame with a label) |
| **Undo**, **Redo** | Take back the last change of the board, or make it again |
| The card button | For the selected card: **Edit**, **Connect**, **Remove connections**, a colour, **Remove color** |
| The bin | Deletes the selected card with its arrows, or the selected arrow |
| The magnifying glasses, the arrows | Zoom out, zoom in, show all cards |

### Connect two cards

1. Tap the card the arrow starts at.
2. Tap the card button of the bar and choose **Connect**.
3. Tap the card the arrow goes to.

What the bar does is also in the command palette, as **Canvas: …**, while a canvas is
shown; **Done** is not (it ends the editing of a card, as a tap elsewhere does). A change
is saved shortly after it was made.

## Graph

**Open graph view** in the command palette shows the notes of the vault as dots and the
links between them as lines, in a new tab ([Graph view](../features/graph-view.md)). A dot
is larger the more links its note has; the note you came from is in the accent colour.

| iPhone | iPad |
| --- | --- |
| ![The graph on an iPhone](../images/ios-iphone-graph.png) | ![The graph on an iPad](../images/ios-ipad-graph.png) |

| To | Do this |
| --- | --- |
| Move the graph | Drag |
| Zoom | Pinch. Names are shown when you zoom in |
| Open a note | Tap its dot. **Back** returns to the graph |

The graph arranges itself and then rests. As in the window, it always shows the whole
vault: there is no local graph and there are no filters or groups.

## Git

What git does and means is described in [Git](../features/git.md); this is how the app
shows it. Git is built in, and speaks to a remote over `https://` alone (no SSH).

![The Git panel on an iPhone](../images/ios-iphone-git.png)

- **In the file tree** a file that differs from the last commit carries the letter git
  marks it with, in a colour: `A` added, `M` changed, `D` deleted, `R` renamed, `!` in
  conflict. A folder with such a file in it carries a dot. VoiceOver says the kind.
- **The Git panel** is a sheet behind the branch button (above the file tree on an iPhone,
  above the file on an iPad), or **Git: Show changes** in the command palette. From top
  to bottom: where the vault stands (the branch, how far it is from the branch it
  follows), a merge that is going on, the remote with **Fetch**, **Pull** and **Push**,
  **Set remote…** and **Sign in…**, the message of the next commit with **Commit**, the
  changed files by their groups, and **Git: Show file history** for the file shown. What
  git is doing and how the last thing ended stands above the list; a transfer shows how
  far it is and has **Cancel**.
- **A vault without a repository** has **Initialise repository** there.
- **The first commit** asks for your name and e-mail address, which are kept in the
  repository's settings.
- **A remote that asks who you are** makes the app ask for a user name and a password or
  token (shown as dots). **Sign in** keeps it in the Keychain for that host and does again
  what had failed; **Sign in for this vault** keeps it for the open vault alone. The
  settings list the sign-ins that are kept, each with **Forget**; **Git: Sign out**
  forgets the one of the vault's remote.
- **A merge that stops at conflicts** opens the panel with the files in conflict. Tap a
  file to open it, edit it until no conflict markers are left, and select **Mark
  resolved**; **Commit** concludes the merge (an empty message takes git's). **Abort
  merge** gives the merge up, after a question. There is no button that takes one side as
  a whole.
- **A changed file** of the panel opens its changes in a tab: the lines that were removed
  and added, each with its sign and its line numbers. On an iPad whose tab is wide enough
  **Side by side** shows what was beside what is (also **Show changes side by side** in
  the settings); an iPhone shows one column. **Open file** goes to the file.
- **The history of a file** lists the commits that changed it, the newest first; a commit
  opens what it changed in a tab, **Show more** reads on.
- After a pull, a merge or an abort wrote files, the vault is read again, and a note that
  is open shows what its file holds now.
- A transfer that is running when you leave the app goes on for as long as the system
  allows, about half a minute, and is given up then.

![The changes of a note side by side on an iPad](../images/ios-ipad-diff.png)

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
they mean in the window: see [Settings](../user-interface/settings.md). The folder for
attachments is where a file you [add to a note](#add-an-attachment) is copied to.

The text follows the text size set in the system's settings, and the app follows the
system's light or dark appearance.

## Building it

The app is built from source with Xcode; see
[iPhone and iPad](../../README.md#iphone-and-ipad) in the README.
