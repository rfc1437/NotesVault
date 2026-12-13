# Notes Vault on iPhone and iPad: what it does and what it does not

The iOS app is a SwiftUI frontend over the same core as the window and the terminal
(`crates/notes-core`, through `crates/notes-ios`). This document lists what differs from the
window. The plan it follows is [IPHONEPLAN.md](IPHONEPLAN.md).

> **Status: the shell of the app, a note in its three views, the search and the
> inspector, git, the files that are no notes and the graph stand (A1 to A10 of the plan: Reading
> view, Source mode, Live Preview with the properties editor; search, backlinks, outgoing
> links, tags, outline, file recovery, templates, the note composer; git; pictures, PDFs,
> sounds, text and data files, Quick Look, sharing, attachments; bases; the canvas; the graph).**
> The app makes, opens, switches and forgets vaults in its Documents folder, shows the file
> tree with its bookmarks, makes, renames, moves and trashes files and folders, has tabs
> with the way back and forward, the command palette, the quick switcher and the settings,
> says what the core could not do, asks about a file that changed on disk and here, and
> saves everything when it is left. A note is read in the reading view and edited in Live Preview or as its
> Markdown, with the editing aids of the window; a picture, a PDF, a sound and a text or data file have their tabs, a base its five layouts, a canvas its board; the graph shows the notes and their links. All of it was run in the iPhone and iPad simulator
> (`apple/sim.bash`), none of it on a device. Every row under *Planned* is what the plan
> decides, not what an app was seen to do. Each phase of the plan replaces the rows it
> touches with what the app does, checked by running it, and moves the area from *Planned*
> to *Built*.

**Supported** works as in the window. **Different** works, but in another way: the row says
how. **Not supported** is not there: the row says what is shown instead and why.

## Built

The app links the core and git (libgit2 over the system's SecureTransport) and runs in the
simulator; it was built for a device, not run on one.

### The shell (A1)

For users: [docs/advanced/iphone.md](docs/advanced/iphone.md).

| Area | Window | iOS |
| --- | --- | --- |
| A note | Live Preview, Source mode, Reading view; the view button of the status bar goes round all three | the same three (below). Two buttons above the note: the book or pencil switches between reading and editing, `</>` between Live Preview and Source mode while editing; both are in the palette (**Toggle reading view**, **Toggle Live Preview/Source mode**) |
| A canvas, a base, the graph, a comparison, any file that is no note | each in its view | a comparison in its tab (A6, below), a file that is no note in its tab (A7, below); a base in its tab (A8, below); a canvas in its tab (A9, below); the graph in its tab (A10, below) |
| Right sidebar (backlinks, outgoing links, tags, outline, properties, Git) | panels | the inspector (A5, below); the Git panel is a sheet of its own (A6, below) |
| Search in all files | left sidebar | a sheet (A5, below) |
| Vault list | known vaults; any folder can be opened; a vault is removed from the list | the known vaults, to switch to; **Forget** on every one but the open one. The folders of Documents that are no vault (copied in with the Files app, or forgotten) are listed below under **Open folder as vault**, and become one when tapped. Folders whose name begins with a dot are not listed, nor is the folder a clone is being made in. **Clone a repository** is the second button of the list (A6, below) |
| Vault preferences of a vault that is not open | in the vault manager | the folders of the open vault only, in the settings |
| File tree | drag and drop to move | a long press opens the menu of one row (open in new tab, bookmark, rename, move, delete; new note and new folder in a folder); **Move file to…** lists the folders to choose from. No drag and drop (A11) |
| Git colours in the file tree | the name in the colour of its change | the letter git marks the change with, in a colour, at the end of the row; a dot for a folder with a changed file in it (A6) |
| Bookmarks | a panel of the left sidebar | a section above the file tree; a swipe removes one |
| Tabs | a strip; reordered by dragging; split panes, stacked tabs | iPad: a strip above the file. iPhone: a list behind the button that counts them. Not reordered yet (A11) |
| Command palette | every command of the catalogue and the window's own, with its keys | the core's commands the app can say, and the app's own under the window's names: **Open quick switcher**, **Create new folder**, **Read the vault again**, **Manage vaults**, **Open settings**, while a note is read **Outline**, and while a file is shown **Open in new tab**, **Rename file**, **Move file to…**, **Delete current file**, for a note **Add file property**. While a note is edited also the commands of its editor (below), while it is read **Fold all headings and lists** and **Unfold all headings and lists**. With A5 **Search in all files**, and for a note **Toggle right sidebar** (the inspector), **Insert template**, **Note composer: Merge current file with another file…**, **File recovery: Open saved snapshots** and, while it is edited, **Note composer: Extract current selection**. With A6 what asks first in git: **Git: Show changes**, **Git: Commit…** (both open the panel), **Git: Set remote…**, **Git: Abort merge**, **Git: Sign in…**, **Git: Clone repository…** and, while a file is shown, **Git: Show file history**. Not listed until its phase: copy URL (A11). No keys are listed (A11) |
| Git commands of the palette | with the Git panel beside them | listed and run. What git could not do is said as a message; how it ended is said in the Git panel, and a name or a sign-in that is needed is asked for (A6, below) |
| Quick switcher | Enter opens the first match or creates the note | the same with Return; a tap opens a match; each file with its path below its name |
| Settings | several pages, among them appearance, hotkeys, the agent, git and the limits | one page: language, default view and editing mode for new tabs, readable line length, smart quotes, smart dashes, text replacement, megabytes of a text file shown, and for the open vault the folders for templates, attachments and unique notes and the snapshots. No appearance (the system's text size and light or dark are followed), no hotkeys, no agent. Of git: **Show changes side by side** and the stored sign-ins with **Forget** (A6). A folder is kept as it is typed |
| Readable line length | a column of a readable width | the same, as a fixed width |
| Errors | a message in the window | an alert, one at a time. The message about a save that failed goes by itself once the file is written |
| A file changed on disk and here | a dialog: **Reload** or **Overwrite** | an alert with the same two answers and the core's words |
| Keys | hotkeys for everything, set by the user | with a keyboard attached `⇧⌘F` (search), `⌘O` (quick switcher), `⌘P` (command palette) and the keys of the editor (below); the rest with A11 |
| Where the app starts | the tabs of the last session | the same; on an iPhone in the file that was shown, with the file tree one step back |
| Quitting with unsaved work | asked | never asked: everything is saved when the app leaves the foreground (the notes, the tabs, the settings) |

### The reading view (A2)

Every kind of block the core reads is drawn (`md::doc::Kind`): front matter, headings,
paragraphs with bold, italic, code, strike-through, highlight, links, tags, math and
footnotes, lists, tasks, quotes, callouts, code, tables, rules, footnotes, display math,
Mermaid flowcharts, embeds. The text follows the system's text size and its light or dark
appearance.

| Area | Window | iOS |
| --- | --- | --- |
| Title of the note | above the text, to type a new name into | in the bar above the note; renamed from the file's menu or the palette |
| Properties | the lines of the front matter in a box, to read | the same; they are edited in Live Preview (below) |
| Folding | an arrow left of a heading or list item, shown when the pointer is over it | the arrow stands behind the heading or item, always. **Fold all** and **Unfold all** are in the palette and show the note from its top (the scroll view is made anew: without that the lazy layout of SwiftUI does not come to an end at the next scroll); **Fold More** and **Fold Less** are not there |
| A link to a note, a Markdown link to a file of the vault | followed on a click; a preview of the page while the pointer rests on it | followed on a tap; no preview (A11) |
| A tag | a click searches for the text `#tag` | a tap lists the notes that carry the tag (A5, below) |
| A footnote | its text is shown while the pointer rests on its number | a tap on its number shows its text in a message, as it is written (its Markdown is not drawn) |
| Math | drawn as text (`mathtext`) | the same |
| A table | columns share the width of the note, cells wrap | columns as wide as their text; a table wider than the note scrolls sideways |
| A Mermaid flowchart | made smaller to fit the note | drawn in the text size of the system; one wider than the note scrolls sideways. Another kind of diagram is shown as its source, as in the window |
| An embedded picture | at its own size or the width asked for, no wider than the note | the same. Decoded no larger than 2048 pixels on its longer side. An animated GIF stands still |
| An embedded PDF | its pages, to scroll and zoom | its first page; a tap opens the file in its tab, with all of its pages |
| An embedded sound | a player with a position | its name with play and pause; no position. The formats are the system's |
| An embedded note | its text or section in place; links and tasks inside it do nothing | the same in place, and links and tasks inside it work. A note embedded in that one is named, not shown |
| An embedded base, a ```` ```base ```` block | the base, in place | the same (A8, below) |
| An embedded workbook, document, text or data file, canvas | its table, text or outline in place | the name of the file; a tap opens it in its tab |
| Backlinks in document | a setting; off at first | always shown below the note: the notes that link here, each with up to three of its lines |
| Outline | a panel of the right sidebar | a menu above the note lists the headings, a tap goes there; **Outline** in the palette lists them too, to search. Both in the reading view only. In every view: the inspector (A5) |
| An embed of a section of the note itself (`![[#Heading]]`, `![[#^block]]`) | "could not be found" | the section, in place |
| A footnote written in place twice with the same text (`^[same]`) | both carry the number of the first | the same: the core finds one by its text |
| Selecting and copying text | with the pointer | not in the reading view; in the editor |
| Find in the note | a bar, with its hits marked | in the editor only (below); not in the reading view |

### Source mode (A3)

One text view over the whole note, front matter included, marked as the core marks a source
(`md::source_marks`: headings, links and embeds, code and the front matter, tags). What a
key does, what is offered, what a command does and what is found are the core's
(`notes_core::edit`, `md::find_ranges`), as in the window.

| Area | Window | iOS |
| --- | --- | --- |
| Highlighting | headings larger and bold, bold and italic text, links, tags, code, list markers | headings bold, links, embeds and tags in the accent colour, code, code blocks and the front matter in the font of code; bold and italic text and list markers are not marked. In the text size of the system |
| A long note | laid out anew each frame | marked by attributes of the text that is there: after a change only the marks that are others now are set. A note of more than 50,000 characters is marked anew a third of a second after the last keystroke, not after each |
| Completion | a list at the cursor; `↑` `↓`, Enter or Tab, Esc | a list above the bar, a tap takes a row, the cross closes it; with a keyboard the same keys |
| Completion of a tag after `#` | none | the tags of the vault that fit what was typed (`edit::offer_tag`, in the core: the window and the terminal do not ask it yet) |
| Format and Insert | menus of the menu bar, the right-click menu | two menus of the bar above the keyboard, and the palette (**Format: Bold**…), from one list of the core (`edit::commands`). **Clear formatting** is in Format. **Insert Attachment…** and **Insert Photo…** are in Insert and in the palette (A7, below) |
| Indent and outdent of a list item | Tab, Shift+Tab | the same keys, and two buttons of the bar (a screen keyboard has no Tab) |
| Delete the line (`Ctrl+Shift+K`); cut and copy of the whole line without a selection | in the editor | not there |
| Undo and redo | the editor's | the text view's own (`⌘Z`, `⇧⌘Z`, the bar, a shake); a command of the core is one step. Forgotten when the note is read again from its file, and when another note is shown |
| Find and replace | a bar above the note; Enter and Shift+Enter step | a bar above the keyboard; Return and the arrows step. The hits are marked, the one it is at is selected |
| Keys | `Ctrl+B`, `Ctrl+I`, `Ctrl+/`, `Ctrl+K`, `Ctrl+L`, `Ctrl+F`, `Ctrl+Alt+F` (`Ctrl+H`) | the same with `⌘` (`⌥⌘F` to replace), while the cursor is in the text |
| Smart quotes, dashes, text replacement | the settings | the same settings; the system's own smart punctuation is switched off in the editor |
| A line a search or the outline leads to (`ShowLine`) | the tab goes over to Live Preview, which scrolls there (the core's `line_into`) | the same: the tab shows the note in Live Preview, scrolled to the line. Source mode itself never scrolls to a line |
| Speech, spell check | the system's speech; none | the system's spell check and autocorrection, as the keyboard is set |

### Live Preview (A4)

The blocks of the reading view, and the lines of the block that was tapped as their
Markdown in the editor of Source mode. Which lines open, where the cursor lands, what a
key at their edge does and how the editor grows over the blocks beside it are the core's
(`md::live`), as in the window.

| Area | Window | iOS |
| --- | --- | --- |
| Opening a block | a click; the cursor at the text that was clicked | a tap; the cursor at the text that was tapped, behind the marks of the Markdown. Where the tap hit is measured in the fonts and the width the text is drawn in; in a paragraph of several rows it may land a character beside. A tap on a table, a picture, a rule or beside the text opens the block with the cursor at its end |
| Leaving a block | a click anywhere else; the editor loses the keyboard | a tap on another block opens that one; **Done** in the bar of the editor, a tap on the linked mentions or Escape leaves it (on an iPhone also a tap beside the text; on an iPad that tap goes to the block beside it). Putting the keyboard away (drag the note down) leaves the block open as Markdown |
| A link, a tag, a task, a fold arrow | do what they say | the same; a tag lists its notes (A5, below) |
| An embed | a click opens its line; an embedded base on a double click | a picture and a note shown in place open their line on a tap; a ```` ```base ```` block on a tap on the word `base` above it, an embedded base file by the arrows or in Source mode. The first page of a PDF, a sound and the name of any other embedded file are buttons that open or play the file: their line is reached with the arrows, or in Source mode |
| Arrow keys at the edge of a block | into the block beside; `Ctrl+↑` `Ctrl+↓` to the first and last line | the same with a keyboard attached (`⌘↑` `⌘↓`). Up and down keep the cursor as far right as it was, for one step |
| A selection over several blocks | `Shift` with an arrow at the edge, dragging the pointer, `Ctrl+A` | `⇧` with an arrow at the edge (keyboard attached), and **Select All** of the text menu or `⌘A` for the whole note. Not by dragging: the handles of a selection end at the text of the open block |
| The delete key at the start of a block | nothing | takes the line break before it: the block joins the one above |
| Delete line, cut line (the line leaves the note) | `Ctrl+Shift+K`, cut without a selection | not there |
| Page Up, Page Down | open the block a page away | scroll only |
| Undo and redo | the editor's, of the block | the same: of the lines that are open. Forgotten when another block is opened, when the editor grows over a block, and when the note is read again |
| Format and Insert | on the open block | the same: the bar is there while a block is open. **Insert: Footnote** puts the line of the footnote below the block, not at the end of the note |
| Find and replace | through the whole note | through the lines of the open block only, and not at all while no block is open: to look through the whole note, switch to Source mode |
| A line a search or the outline leads to | scrolled to, opened | scrolled to; a block that was open is left, the block of the line is not opened. A line of the front matter is the properties |
| Properties editor | a row for each: tags and lists as chips, a date picker, a link to the daily note of a date, **+ Add property** | a row for each: a line of text (a list or tags as its items between commas; a date typed as `YYYY-MM-DD`, refused with the core's words where it is none), a switch for a checkbox, what the editor has no form for as it is written. The name of a property opens a menu with its types and **Remove property**; **+ Add property** below them, **Add file property** in the palette. No chips, no date picker, no link to the daily note |
| Typing in a long note | the block's lines alone change | the same for what is drawn, but the app asks the core for the whole note again after each keystroke (without its backlinks, which are not read for it): not measured in a long note (A12) |

### Search and the inspector (A5)

For users: [docs/advanced/iphone.md](docs/advanced/iphone.md#search-and-the-inspector).
What is found, what links where, what a template fills in, what a snapshot holds and what
the composer moves are the core's, as in the window.

| Area | Window | iOS |
| --- | --- | --- |
| Search in all files | a panel of the left sidebar; each note with its first three matching lines | a sheet over the app (the button with the magnifying glass over lines, `⇧⌘F`, the palette); each note with every matching line and its number. A line opens the note at that line, the name opens the note. The core is asked off the main thread, a moment after the last keystroke; what was searched for is kept until the app ends |
| Right sidebar | one view at a time: backlinks, outgoing links, tags, outline (and agent, Git, history) | the inspector: one list with all of them below each other, and the properties. iPad: a column beside the file (it lies over a narrow file, which is dimmed then, as the system does it). iPhone: a sheet, which goes when a row is taken |
| Unlinked mentions | listed, to open | the same. No "link it": the core has none either |
| Outgoing link to a folder | reveals the folder in the file list | named, with "is a folder"; a tap does nothing |
| Properties in the sidebar | none (they are above the note) | listed to read, with **+ Add property**; edited in Live Preview |
| Tags | the tags of the vault with their counts; a click searches for the text `#tag`, which misses a tag that stands in the `tags` property alone and finds `#tagging` too | the tags and their counts in the inspector. A tap there, or on a tag in a note, lists the notes that carry the tag, in their text or their properties, with the lines that write it: what the count counts. The tags of the note itself are among its properties and in its text |
| The inspector while a note is typed into | drawn anew each frame | asked of the core again when it is opened, and while it is in sight after each save of what was typed (a moment after the last keystroke) |
| Unlinked mentions, when they are looked for | while their view is shown | while the inspector is in sight, off the main thread; not when a note is merely shown |
| File recovery | every note that has snapshots, also deleted ones; the text of a snapshot, what changed against the note, **Restore**, **Copy to clipboard** | the snapshots of the note shown (**File recovery: Open saved snapshots**): its text, **Restore**. No list of all notes, so a deleted note is not restored here; no comparison; the text is not selectable to copy |
| Insert template | at the line of the cursor, else at the end | the same: the line of the cursor in Source mode once the cursor was put into the text, or in the open block of Live Preview; else the end |
| Daily, unique, random note | palette, ribbon | palette |
| Note composer | palette, the menu of the note; extract moves the selection | palette. Extract takes what is selected in the editor (Source mode, or the open block of Live Preview); with nothing selected it does nothing. After it the note is shown, not the selection of the new link |
| Merge | a picker of the notes | the same, without the note itself |

### Git (A6)

For users: [docs/advanced/iphone.md](docs/advanced/iphone.md#git).

| Area | Window | iOS |
| --- | --- | --- |
| Git panel | a view of the right sidebar, beside the file | a sheet over the app, on an iPhone and on an iPad alike, behind the branch button and **Git: Show changes**. (Beside the file, in the inspector's column of an iPad, its rows under the keyboard and at the foot of the column were not reached: left as a sheet) |
| Changed files in the tree | the name coloured | a letter in a colour (`A`, `M`, `D`, `R`, `!`), said by VoiceOver as the group it is listed in; a dot for a folder |
| Who commits | two fields in the panel | a question with the two fields, when a commit needs them |
| Sign-in | a dialog; a vault's own sign-in in its preferences | a question with the user name and the password or token (a secure field); **Sign in for this vault** in the same question, where the open vault's remote asks. No preferences of a vault that is not open |
| Clone | a dialog with address, name and location | a question with the address and the name, from the vault list and the palette; into Documents. While it runs the vault list shows how far it is, with **Cancel** |
| Conflicts | a dialog when the merge stops; the agent's help | the panel opens with the files; **Mark resolved** per file, **Abort merge**. No agent, and no taking of one side as a whole (the core has none) |
| Mark resolved (keep conflict markers) | a command | in the palette only, for the file shown |
| Forgetting a vault's own sign-in | in the vault's preferences (**Vault preferences…**); no command of its own | **Forget** in the settings' list of sign-ins; no row in the palette (the window has none either) |
| Cancel at a sign-in question | the failure stays shown; a clone that waited is given up | what waited is given up (`GitCancel`): a clone is not made later when somebody signs in at that host |
| History | a view of the right sidebar, for the file shown, following it | a sheet for the file that was shown when it was opened |
| History of the vault | none | none |
| Diff tab | one column or side by side, by the setting | one column; side by side by the setting on an iPad where the tab is 600 points wide or more (on its side, or without the file tree). An iPhone shows one column always |
| Long lines of a diff | scrolled sideways | wrapped |
| Progress | a bar in the panel | the same above the panel's list, with **Cancel** for a transfer; outside the panel nothing tells that a transfer runs |
| A transfer while the app is left | goes on | goes on inside a background task for as long as the system allows, then is cancelled |

### Files and attachments (A7)

For users: [docs/advanced/iphone.md](docs/advanced/iphone.md#pictures-and-other-files).

| Area | Window | iOS |
| --- | --- | --- |
| A picture in its tab | zoomed with the wheel, moved with the pointer | zoomed with two fingers or two taps, moved with one finger. Decoded no larger than 4096 pixels on its longer side. An animated GIF stands still |
| A PDF in its tab | pages drawn by the core | PDFKit: pages to scroll and zoom, text to select. No search in it, no page number to go to |
| A sound in its tab | a player | play, pause and a slider (AVFoundation); it stops when its tab is left. No row in the palette for play and pause: the window's palette has none either |
| A text or data file | its text in colours; **Formatted** or **Table**, **As in file**; **Load the whole file** | the same, read to copy and select, not to edit. A script is shown as text and is not edited here either. A changed file is shown anew when its tab is opened again |
| A table (`csv`, `tsv`) | columns as wide as their text, to drag wider | columns of one width that grows with the text size; a cell shows one line; a row is read by VoiceOver as one element |
| A workbook, a document, a presentation | the core's table, text and outline in the tab | a page with the name of the file, **Quick Look** (the system's preview, over the app) and **Share** |
| Any other file | name, type, size, date, folder; **Open in default app** | name and folder; **Quick Look** and **Share** |
| Open in default app | hands the file to its program | **Share**: the share sheet of the system, for every file (the button above it, the palette) |
| Insert Attachment… | a file dialog | the document picker of the system (the Files app), several files at once |
| A picture of the photo library | none | **Insert Photo…**: the photo picker of the system; the app has no access to the library |
| Paste a picture | `Ctrl+V` | **Paste** in the editor (Source mode, or the open block of Live Preview) where the pasteboard holds a picture and no text |
| Drop a file | onto the window; onto a canvas a card | onto a note (iPad); written, not tried: a drop cannot be made in the tests. What offers an address (a link, a picture dragged from a web page) is no file and is not taken. Nothing is dropped onto a canvas: a note or file becomes a card by **Add note** |
| Where an attachment's embed goes | at the cursor, else at the end of the note | the same |
| Open File… with a file outside the vault | copied and opened in a tab | not there: files come in through the Files app or as attachments of a note |

### Bases (A8)

For users: [docs/advanced/iphone.md](docs/advanced/iphone.md#bases).

| Area | Window | iOS |
| --- | --- | --- |
| The toolbar | buttons with popups | a bar of buttons that scrolls sideways; the views and the layouts are menus, sort and group, filter, properties and view settings are forms over the base. Each is in the palette under **Bases: …** while a base is shown; switching to another view is not (the window's palette has no views either), nor is the menu of a column heading |
| Table | a grid; columns resized by dragging; a click on a heading sorts | one list as wide as its columns, moved sideways; every column is equally wide (the width the file names is not used). A tap on a heading opens its menu: sort, summarize, hide |
| Selecting cells, the keys of the table, copy and paste | yes | not there: a tap edits or ticks one cell. The core has it (`BaseOp.select`, `key`) |
| Editing a cell | in the cell, in a table | a form with the text the core edits the cell as; for a date also the date picker of the system. **Save** commits, anything else gives the editor up (`BaseOp.cancel`) and leaves the note as it was. In a table only, as in the window: cards, a list and a kanban show their properties and tick their checkboxes |
| Undo, redo | `Ctrl+Z` | buttons of the bar, and the palette |
| Cards | as wide as the view says | as many beside each other as fit, each up to a quarter narrower than the view says so that an iPhone has two. `imageFit` holds for a picture of the web alone |
| Kanban | cards dragged between columns, columns dragged to reorder | **Move to** under a card lists the columns; no drag and drop, and the order of the columns is not changed here |
| Map | web map tiles, zoom limits of the view | MapKit; the centre and zoom of the view are where it opens, its zoom limits are not kept. A tap on a marker opens its note at once |
| Filter editor | groups nested freely | conditions and formulas are added, changed and deleted, the kind of a group is changed; a new group is not made here (the file's are kept) |
| Sort and group | popups | one form; the order of the groups is turned around, not made by hand |
| View settings | name, layout, all options | name, layout, row height, markers, image property, coordinates, marker colour, limit. Not there: card size, image ratio and fit, separator, indent, map height, centre and zoom |
| Formulas, own summaries, the name and width of a column, the order of the views | edited | shown; not edited here |
| Results menu (limit, copy, export) | a menu | the limit in the view settings; export in the bar. No copy to the clipboard (the share sheet has Copy) |
| A base inside a note | in place, with its toolbar | in place without a bar: the view the embed names, no search, 360 points high at most with its own scrolling (a table of up to eight rows of one line is shown whole and does not scroll by itself; a short list is as high as its rows may need) |
| A file that is no base | the error | the core's words, the bar greyed, nothing is done to it |

### Canvas (A9)

For users: [docs/advanced/iphone.md](docs/advanced/iphone.md#canvas). The board, what a
touch hits and what a change does are the core's (`notes_core::canvas`); the file is
written as the window writes it.

| Area | Window | iOS |
| --- | --- | --- |
| Moving the board | drag the background, scroll | drag the background with one finger. Two fingers pinch, which also moves the board about where they are; no scroll wheel or trackpad scrolling |
| Zoom | `Ctrl` and scroll, the buttons | a pinch, the buttons of the bar, **Zoom to fit** |
| Selecting | a click | a tap; a tap on an arrow selects the arrow (to delete it) |
| Moving a card | drag; the arrows follow while it moves | drag; the card follows the finger, its arrows follow when it is let go |
| Resizing | the corner of the selected card | the round handle at the corner of the selected card |
| Editing a text card | double-click; `Esc` or a click elsewhere ends it | two taps; **Done** in the bar, a tap elsewhere or the keyboard put away ends it. The text is told to the core as it is typed. Where the file is read again from disk while a card is edited, the edit ends and the card shows what the file holds |
| A new text card | double-click the background, **+ Card** | two taps on the background, **Add card** |
| A note or file as a card | **+ Note**, a file dropped onto the board | **Add note** lists the notes and files of the vault. Nothing is dropped onto the board |
| A web card, a group | made in Obsidian or by the agent; shown | shown, and made here: **Add link** asks for the address, **Add group** for the label |
| Connecting | drag from a handle on a side of a card to another card | **Connect** in the menu of the selected card, then a tap on the other card. The arrow takes the sides that face each other; a side cannot be chosen |
| The menu of a card | right-click: colours, **Edit**, **Remove connections**, **Delete** | the card button of the bar, for the selected card: **Edit**, **Connect**, **Remove connections**, the six colours, **Remove color**; **Delete** is a button of its own |
| Undo | none | **Undo** and **Redo** in the bar, for the last hundred changes of the board since it was opened; what is typed into one card in one go is one change. Forgotten when the file is read again from disk, and when a note one of its cards shows is renamed or moved (the card follows) |
| A text card | its Markdown, drawn | the same, as the reading view draws a note; nothing in it is tapped (a link, a task): two taps edit it |
| A file card | a note as its text, a picture; two clicks open it | a note by its name and its first blocks (the section, where the card names one), a picture, any other file by its name; two taps open the file in its tab |
| A web card | its address; two clicks open it | the same; two taps open it in the system's browser |
| The heads of an arrow | one where it arrives, always | as the file says: none, one at either end, or both (`fromEnd`, `toEnd`) |
| A group | moved by its top strip, alone | the same: the cards inside it stay where they are |
| A file that is no canvas | "could not be read", left as it is | the same, and the bar does nothing |
| Palette | **Create new canvas** | that, and while a canvas is shown what its bar does, as **Canvas: …** |
| Pencil, pointer | | a Pencil is a finger; nothing is shown under a pointer that hovers. Neither was tried: no device (A12) |

### Graph (A10)

For users: [docs/advanced/iphone.md](docs/advanced/iphone.md#graph). Which dots and links
there are, where they stand, how large a dot is and when they rest are the core's
(`notes_core::graph`). As in the window, the graph is always the whole vault: no local
graph, no filters, no groups, no settings.

| Area | Window | iOS |
| --- | --- | --- |
| Moving the graph | drag | drag with one finger |
| Zoom | scroll, pinch on a trackpad | a pinch, about where the fingers are. No buttons, no scroll wheel |
| Opening a note | a click on its dot | a tap on its dot, or within a finger's reach of it (22 points): the nearest dot. **Back** returns to the graph, as it was looked at |
| What a note is linked to | the pointer over its dot: the rest fades | **Not supported**: there is no pointer, and a finger that rests does nothing |
| Names | when zoomed in, and for the dot under the pointer | when zoomed in (from 60 % on; the graph opens at 100 %) |
| The note looked at | in the accent colour | the same |
| While it arranges itself | a step each frame | the same, until it rests; not while another tab is shown, the file tree lies over it (iPhone) or the app is not in front |
| VoiceOver | | the notes whose dots are in sight are named and opened, once the graph rests. Not heard: no device (A12) |
| A large vault | | not tried beyond the simulator's small ones (A12) |

## The layer under the app (`crates/notes-ios`)

What the Swift code can ask of the core so far, tested on the host: vaults (create, switch,
forget), the file tree, tabs, back and forward, bookmarks, the command palette, the pickers
of the quick switcher, search, a note as blocks and spans with its properties, outline,
tags, backlinks, outgoing links and folds, its unlinked mentions, the tags of the vault with their counts and the notes of a tag, the editing aids (lists on Enter, indent, typing fixes, `[[`, tag
and slash completion, Format and Insert and the list of the editor's commands), file recovery, conflicts, the preferences; the
documents: a canvas with every operation of the window's, what a touch hits, what a card shows of Markdown and of its file, and undo and redo of its changes, a base in
its five layouts with views, options, filters, summaries, cells, undo and redo and its rows
as CSV or Markdown, a base inside a note, the graph, a Mermaid chart laid out from sizes
the app measures, and Live Preview (the lines a tap opens, typing, stepping, growing, find
and replace); git: the repository's branch, remote and changed files (for the Git panel and
the colours of the tree), init, commit and who commits, set remote, clone into Documents,
fetch, pull and push with their progress and cancel, sign-in for a host or for one vault
and sign-out, merge, conflicts with resolve and abort, the history of a file, and what
changed in it in one column or side by side; the files that are no notes: what kind each
is and which view shows it (also for an embed in a note), where a file is for the views of
the system, a text or data file formatted, coloured and as a table as the window shows it,
and a `qoi`, `pnm` or SVG picture as pixels; a file from outside made an attachment by the
vault's rules, with the embed for the note (`attach`). Where this differs from the window already:

| Area | Window | iOS |
| --- | --- | --- |
| Command palette | every command of the catalogue, with its keys | the commands the app can run: none of the agent or the scripts; of git those of the catalogue without the agent's help (commit message, chat), and what asks for something first (commit, clone, set remote, sign in, abort merge) gets its row with its sheet (A6); with them the rows of the app's own (see the shell, above); no keys are listed yet (A11) |
| After git wrote files (pull, merge, abort) | each changed file is taken in as the watcher tells it | the vault is read again as a whole; an open note shows what its file holds now |
| A merge that stops at conflicts | a dialog that offers the agent's help | the files and how to settle them by hand; nothing of the agent |
| Aborting a merge | asked first; given up only where the repository stands as it did when asked | the same |
| Cloning | into any folder | into Documents, under a name (no path) |
| History and changes of a file | read while their panel or tab is in sight | read when the app asks for them, and again after the repository changed |
| Git settings | sign-ins by host and by vault, side by side or one column | the same two; who commits is asked when a commit needs it, as in the window |
| Git over SSH | `ssh://`, `user@host:path` | refused in the core's words (read in the simulator): "Only https:// addresses can be used as a remote here…" |
| Vault list | known vaults, and any folder can be opened | the vaults the app made or opened, and after them every other folder of Documents, told apart (`VaultRow.known`): opened, such a folder is a vault and listed as one from then on |
| Saving the tabs and the settings | every half minute, and on quitting | when the app leaves the foreground, and when a preference is changed; notes are saved shortly after the last keystroke as in the window |
| Saving a canvas | when the pointer is let go | shortly after the last change, as a note is, and when the app leaves the foreground |
| A tap on drawn text | the cursor goes where the tap was, in any text that is drawn from the note's own | the same for running text; in a code block the app is told where the block's text begins; a table cell and what is not drawn as it is written (the label of a link, math) open their lines without a place in them |
| Exporting a base | to a file the dialog names | the rows as a CSV or Markdown file in the app's temporary folder, handed to the share sheet |
| Layouts (saved workspaces) | **Save layout**, **Load layout** | not there |
| Recent files | listed, **Clear recent files** | kept, not shown |
| Folders of a vault that is not open | set in the vault manager | the folders of the open vault only |
| Limits for large files | in the settings, each with 0 for no limit | the megabytes shown of a text file are a preference; whatever it says, and also for **Load the whole file**, 64 MB of a text file are read at most. The limits for workbooks and documents are not there: Quick Look shows those. Those of the agent neither |
| A file reached through a link in the vault | shown: a folder linked into the vault is a folder of the vault | a file that stands outside the vault's folder once every link is followed is not shown, played or shared (a cloned vault may hold links to anywhere) |
| Large pictures (`qoi`, `pnm`, SVG) | drawn as far as the graphics card takes a texture | drawn with 4096 pixels on the longer side at most; a `qoi` or `pnm` picture of more than 2²⁵ pixels or 128 MB, and an SVG of more than 32 MB, is not shown and says so |
| An SVG with a picture in it | another SVG is drawn, one it names by its path as one it holds in itself (a `data:` address) | no picture of an SVG is drawn: nothing it names outside itself is read, and one it holds in itself is not unpacked |
| A long table (`csv`, `tsv`) | every row, laid out as it comes in sight | the rows that 200,000 cells make; a line under the table says how many are shown |
| An SVG that is gzip-compressed inside a `.svg` file | drawn | not shown: nothing bounds what it unpacks to |
| A web page saved in the vault (`html`) | the page, in the web viewer | its source, as text |
| Completion while typing | links after `[[`, slash commands after `/` | the same, and a tag after `#` |
| A note inside another | read from its file | as the vault holds it: what was typed into it and is not saved yet is shown too |

## Planned

### Not supported, by decision

| Area | What is not there | Instead |
| --- | --- | --- |
| Agent | the agent, its panel and commands, its help in git (commit message, conflict chat) | nothing is shown of it |
| Scripts | running Python scripts, the script editor, output tabs | a `.py` file is shown as text |
| Git over SSH | `ssh://` and `user@host:path` remotes | the address is refused with a message; use `https://` |
| Vault location | vaults in iCloud Drive or another file provider, or anywhere outside the app | vaults are folders in the app's Documents folder (visible in Files); they arrive by clone, by creating one, or by copying a folder in |
| Changes by other programs | a file changed behind the app's back (for example in the Files app) is not noticed by itself | **Reload** reads the vault again; changes that git makes are taken in at once |
| Windows | several windows on iPad, split panes, stacked tabs, pop-out windows | one content area with tabs |
| Web viewer | web pages in a tab | a web link opens in the system's browser |
| Menu bar | | the command palette, toolbars and keyboard shortcuts |

### Different, because a native part replaces the Rust one

| Area | Window | iOS | What follows |
| --- | --- | --- | --- |
| PDF | pages drawn by `hayro` | PDFKit | text can be selected and searched; how a page looks may differ in details between the two |
| Pictures | the `image` crate | ImageIO for png, jpg, gif, webp, bmp, tiff, ico; Rust for `qoi` and `pnm`/`pbm`/`pgm`/`ppm` | AVIF and HEIC pictures, which the window does not show, may show here; an animated GIF shows its first picture |
| SVG | `resvg` | `resvg`, as pixels | the same: shapes and text, no pictures inside it, no scripts or animations. Text is drawn with the system's fonts, read from the system's font folder (seen in the simulator; on a device: A12 of the plan). A font family the system has not is replaced by another |
| Audio | `rodio` | AVFoundation | the formats are the system's: `ogg`, `flac` in `webm` and others the window plays may not play (a `wav` was played in the simulator; no other format was tried) |
| Workbooks, documents, presentations | the core's own tables, text and outline | Quick Look | the file is shown as the system shows it, behind **Quick Look** in its tab; an embed of one in a note is its name |
| Other files | **Open in default app** | Quick Look and the share sheet | **Share** is above every file and in the palette |
| Map layout of a base | web map tiles | MapKit | Apple's map in place of the tiles; no tile server setting |
| Strings | `i18n` | `i18n` | none |
| Secrets | the system's store | the Keychain of the device | not shared with the desktop; the app's own items, not synchronised with iCloud, readable while the device is unlocked. Written, read back and removed in the simulator |

### Different, because of the device

| Area | How |
| --- | --- |
| Layout | iPhone: file tree, content and side panels are pushed views and sheets. iPad: the same app with the sidebars beside the content |
| Tabs | iPad: a tab strip. iPhone: a tab switcher sheet |
| Quitting | there is no question about unsaved work: everything is saved when the app leaves the foreground |
| Keys | the window's hotkeys work with a hardware keyboard; custom hotkeys: not supported |
| Hover previews | iPad with a pointer only; a long press elsewhere |
| Git transfers | a fetch, pull or push that is running when the app is left goes on for as long as the system allows (about half a minute), then ends as cancelled |
| Proxy | none: git goes to the remote directly. A proxy set for the network in the system's settings is not used by git (libgit2 speaks HTTP itself), and the app has no setting of its own. Certificates are checked against the system's |

### Not supported, left for later

| Area | Note |
| --- | --- |
| Export to PDF | the core can write it (`export`); no command in the app yet |
| Slides | |
| Speech | |
| Background sync | git runs only while the app is open |
