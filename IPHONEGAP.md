# Notes Vault on iPhone and iPad: what it does and what it does not

The iOS app is a SwiftUI frontend over the same core as the window and the terminal
(`crates/notes-core`, through `crates/notes-ios`). This document lists what differs from the
window. The plan it follows is [IPHONEPLAN.md](IPHONEPLAN.md).

> **Status: the shell of the app and the reading view of a note stand (A1 and A2 of the
> plan); editing with its aids, and what a file that is no note shows, do not yet.**
> The app makes, opens, switches and forgets vaults in its Documents folder, shows the file
> tree with its bookmarks, makes, renames, moves and trashes files and folders, has tabs
> with the way back and forward, the command palette, the quick switcher and the settings,
> says what the core could not do, asks about a file that changed on disk and here, and
> saves everything when it is left. A note is read in the reading view and edited as its
> plain text; every other file is a page with its name. All of it was run in the iPhone and iPad simulator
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
| A note | Live Preview, Source mode, Reading view | the Reading view (below), and for editing its Markdown as plain text: no formatting, no editing aids, no properties editor (A3, A4). A button above the note switches between the two |
| A canvas, a base, the graph, a comparison, any file that is no note | each in its view | a page with the name of the tab, until its phase (A6 to A10). The commands that make them are in the palette and work: the file is made and its tab shown |
| Right sidebar (backlinks, outgoing links, tags, outline, properties, Git) | panels | not there yet: the inspector comes with A5 and A6 |
| Search in all files | left sidebar | not there yet (A5) |
| Vault list | known vaults; any folder can be opened; a vault is removed from the list | the known vaults, to switch to; **Forget** on every one but the open one. The folders of Documents that are no vault (copied in with the Files app, or forgotten) are listed below under **Open folder as vault**, and become one when tapped. Folders whose name begins with a dot are not listed. No clone yet (A6) |
| Vault preferences of a vault that is not open | in the vault manager | the folders of the open vault only, in the settings |
| File tree | drag and drop to move | a long press opens the menu of one row (open in new tab, bookmark, rename, move, delete; new note and new folder in a folder); **Move file to…** lists the folders to choose from. No drag and drop (A11) |
| Git colours in the file tree | shown | the core tells them, the tree does not show them yet (A6) |
| Bookmarks | a panel of the left sidebar | a section above the file tree; a swipe removes one |
| Tabs | a strip; reordered by dragging; split panes, stacked tabs | iPad: a strip above the file. iPhone: a list behind the button that counts them. Not reordered yet (A11) |
| Command palette | every command of the catalogue and the window's own, with its keys | the core's commands the app can say, and the app's own under the window's names: **Open quick switcher**, **Create new folder**, **Read the vault again**, **Manage vaults**, **Open settings**, while a note is read **Outline**, and while a file is shown **Open in new tab**, **Rename file**, **Move file to…**, **Delete current file**. Not listed until their phase: search, find and replace, folding, templates, the note composer, file recovery, add property, copy URL (A3, A5, A11), and what asks for something first in git (A6). No keys are listed (A11) |
| Git commands of the palette | with the Git panel beside them | listed and run. What git could not do is said as a message; how it ended otherwise (committed, fetched, a sign-in or a name is needed) is not said yet, and there is nothing to answer with: A6 |
| Quick switcher | Enter opens the first match or creates the note | the same with Return; a tap opens a match; each file with its path below its name |
| Settings | several pages, among them appearance, hotkeys, the agent, git and the limits | one page: language, default view and editing mode for new tabs, readable line length, smart quotes, smart dashes, text replacement, megabytes of a text file shown, and for the open vault the folders for templates, attachments and unique notes and the snapshots. No appearance (the system's text size and light or dark are followed), no hotkeys, no agent; git comes with A6. A folder is kept as it is typed |
| Readable line length | a column of a readable width | the same, as a fixed width |
| Errors | a message in the window | an alert, one at a time. The message about a save that failed goes by itself once the file is written |
| A file changed on disk and here | a dialog: **Reload** or **Overwrite** | an alert with the same two answers and the core's words |
| Keys | hotkeys for everything, set by the user | with a keyboard attached `⌘O` (quick switcher) and `⌘P` (command palette); the rest with A11 |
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
| Properties | the properties editor above the text | the lines of the front matter in a box, to read. The editor comes with A4 |
| Folding | an arrow left of a heading or list item, shown when the pointer is over it | the arrow stands behind the heading or item, always. **Fold all** and its relatives are not in the palette yet (A3) |
| A link to a note, a Markdown link to a file of the vault | followed on a click; a preview of the page while the pointer rests on it | followed on a tap; no preview (A11) |
| A tag | a click searches for it | drawn as a tag; a tap does nothing until there is a search (A5) |
| A footnote | its text is shown while the pointer rests on its number | a tap on its number shows its text in a message, as it is written (its Markdown is not drawn) |
| Math | drawn as text (`mathtext`) | the same |
| A table | columns share the width of the note, cells wrap | columns as wide as their text; a table wider than the note scrolls sideways |
| A Mermaid flowchart | made smaller to fit the note | drawn in the text size of the system; one wider than the note scrolls sideways. Another kind of diagram is shown as its source, as in the window |
| An embedded picture | at its own size or the width asked for, no wider than the note | the same. Decoded no larger than 2048 pixels on its longer side. An animated GIF stands still (A7) |
| An embedded PDF | its pages, to scroll and zoom | its first page; a tap opens the file in the tab (A7 gives that tab its view) |
| An embedded sound | a player with a position | its name with play and pause; no position. The formats are the system's |
| An embedded note | its text or section in place; links and tasks inside it do nothing | the same in place, and links and tasks inside it work. A note embedded in that one is named, not shown |
| An embedded base, a ```` ```base ```` block | the base, in place | the name of the file, to open, and the source of the block: A8 |
| An embedded workbook, document, text or data file, canvas | its table, text or outline in place | the name of the file, to open: A7 |
| Backlinks in document | a setting; off at first | always shown below the note: the notes that link here, each with up to three of its lines |
| Outline | a panel of the right sidebar | a menu above the note lists the headings, a tap goes there; **Outline** in the palette lists them too, to search. Both in the reading view only. The panel comes with A5 |
| An embed of a section of the note itself (`![[#Heading]]`, `![[#^block]]`) | "could not be found" | the section, in place |
| A footnote written in place twice with the same text (`^[same]`) | both carry the number of the first | the same: the core finds one by its text |
| Selecting and copying text | with the pointer | not in the reading view; in the plain text |
| Find in the note | a bar, with its hits marked | not there yet (A3) |

### The layer under the app (`crates/notes-ios`)

What the Swift code can ask of the core so far, tested on the host: vaults (create, switch,
forget), the file tree, tabs, back and forward, bookmarks, the command palette, the pickers
of the quick switcher, search, a note as blocks and spans with its properties, outline,
tags, backlinks and folds, the editing aids (lists on Enter, indent, typing fixes, `[[` and
slash completion, Format and Insert), file recovery, conflicts, the preferences; the
documents: a canvas with every operation of the window's and what a touch hits, a base in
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
and a `qoi`, `pnm` or SVG picture as pixels. Where this differs from the window already:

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
| Exporting a base | to a file the dialog names | the rows as text, for the share sheet (A8) |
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
| Completion while typing | links after `[[`, slash commands after `/` | the same; a tag after `#` is not completed: the core offers none (A3) |
| Outgoing links, unlinked mentions | in the right sidebar | the core has both; a note as the app gets it carries its backlinks only (A5) |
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
| Pictures | the `image` crate | ImageIO for png, jpg, gif, webp, bmp, tiff, ico; Rust for `qoi` and `pnm`/`pbm`/`pgm`/`ppm` | AVIF and HEIC pictures, which the window does not show, may show here; animated GIFs: to be decided in A7 |
| SVG | `resvg` | `resvg`, as pixels | the same: shapes and text, no pictures inside it, no scripts or animations. Text is drawn with the system's fonts, read from the system's font folder (seen in the simulator; on a device: A12 of the plan). A font family the system has not is replaced by another |
| Audio | `rodio` | AVFoundation | the formats are the system's: `ogg`, `flac` in `webm` and others the window plays may not play; checked in A7 |
| Workbooks, documents, presentations | the core's own tables, text and outline | Quick Look | the file is shown as the system shows it; embeds of them in a note: to be decided in A7 |
| Other files | **Open in default app** | Quick Look and the share sheet | |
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
