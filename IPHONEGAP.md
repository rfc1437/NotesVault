# Notes Vault on iPhone and iPad: what it does and what it does not

The iOS app is a SwiftUI frontend over the same core as the window and the terminal
(`crates/notes-core`, through `crates/notes-ios`). This document lists what differs from the
window. The plan it follows is [IPHONEPLAN.md](IPHONEPLAN.md).

> **Status: the build stands and the core runs behind it; the app does not yet.** The app
> that is built (N5 of the plan) starts the core on its thread, makes a vault in its
> Documents folder, shows the vault's name and the tab the core opened, makes a canvas
> with one card, makes the vault a git repository, commits it and reads the history back,
> and gets an SVG back from the core as pixels, its text drawn,
> in the iPhone and iPad simulator (`apple/sim.bash`); nothing else of a vault. Every row under *Planned* is
> what the plan decides, not what an app was seen to do. Each phase of the plan replaces the
> rows it touches with what the app does, checked by running it, and moves the area from
> *Planned* to *Built*.

**Supported** works as in the window. **Different** works, but in another way: the row says
how. **Not supported** is not there: the row says what is shown instead and why.

## Built

Nothing of a vault to use yet. The app links the core and git (libgit2 over the system's
SecureTransport) and runs in the simulator; it was built for a device, not run on one.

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
| Command palette | every command of the catalogue, with its keys | the commands the app can run: none of the agent or the scripts; of git those of the catalogue without the agent's help (commit message, chat), and what asks for something first (commit, clone, set remote, sign in, abort merge) gets its row with its sheet (A6); no keys are listed yet (A11) |
| After git wrote files (pull, merge, abort) | each changed file is taken in as the watcher tells it | the vault is read again as a whole; an open note shows what its file holds now |
| A merge that stops at conflicts | a dialog that offers the agent's help | the files and how to settle them by hand; nothing of the agent |
| Aborting a merge | asked first; given up only where the repository stands as it did when asked | the same |
| Cloning | into any folder | into Documents, under a name (no path) |
| History and changes of a file | read while their panel or tab is in sight | read when the app asks for them, and again after the repository changed |
| Git settings | sign-ins by host and by vault, side by side or one column | the same two; who commits is asked when a commit needs it, as in the window |
| Git over SSH | `ssh://`, `user@host:path` | refused in the core's words (read in the simulator): "Only https:// addresses can be used as a remote here…" |
| Vault list | known vaults, and any folder can be opened | the vaults the app made or opened; a folder copied into Documents is opened by its name and listed from then on, the app does not look for such folders by itself yet (A1) |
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
