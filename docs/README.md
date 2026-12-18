# Notes Vault Help

Welcome to the documentation of Notes Vault, a local-first notes app for Markdown.

Your notes are plain `.md` files in a folder on your disk, the **vault**. Notes Vault reads and
writes those files directly and keeps to the file formats of Obsidian (wiki links, properties,
`.canvas`, `.base`), so a vault can be opened with either app.

![The Notes Vault window with the file list and a note](images/main.png)

This documentation describes what Notes Vault does today. Where it does less than Obsidian, the
page says so; [Obsidian compatibility](advanced/obsidian-compatibility.md) lists the differences
in one place.

> **Keys.** `Ctrl` in these pages means `⌘` on macOS, unless a page says otherwise.
> The pictures show the sample vault (**Help → Open Sandbox Vault**).

## Getting started

- [Install and run](getting-started/install-and-run.md)
- [Create a vault](getting-started/create-a-vault.md)
- [Create your first note](getting-started/create-your-first-note.md)
- [Link notes](getting-started/link-notes.md)

## User interface

- [The window](user-interface/window.md): title bar, ribbon, sidebars, status bar, menus
- [Tabs, panes and windows](user-interface/tabs.md)
- [Command palette](user-interface/command-palette.md)
- [Hotkeys](user-interface/hotkeys.md)
- [Settings](user-interface/settings.md)
- [Workspaces](user-interface/workspaces.md)

## Editing and formatting

- [Views and editing mode](editing/views-and-editing-mode.md): Live Preview, Source mode, Reading view
- [Basic formatting syntax](editing/basic-formatting-syntax.md)
- [Advanced formatting syntax](editing/advanced-formatting-syntax.md): tables, math, diagrams, footnotes, comments
- [Callouts](editing/callouts.md)
- [Editing aids](editing/editing-aids.md): link suggestions, slash commands, Format and Insert, substitutions
- [Properties](editing/properties.md)
- [Tags](editing/tags.md)
- [Folding](editing/folding.md)
- [Find and replace](editing/find-and-replace.md)
- [Attachments](editing/attachments.md)

## Linking notes and files

- [Internal links](linking/internal-links.md)
- [Embed files](linking/embed-files.md)
- [Aliases](linking/aliases.md)
- [Backlinks and outgoing links](linking/backlinks.md)

## Files and folders

- [Manage notes](files/manage-notes.md): create, rename, move, delete
- [Manage vaults](files/manage-vaults.md)
- [Accepted file formats](files/accepted-file-formats.md)
- [Saving and outside changes](files/saving.md)
- [How Notes Vault stores data](files/how-notes-vault-stores-data.md)

## Features

| | |
| --- | --- |
| [Search](features/search.md) | Find text in all notes |
| [Quick switcher](features/quick-switcher.md) | Open or create a note by name |
| [Graph view](features/graph-view.md) | See how notes link to each other |
| [Canvas](features/canvas.md) | Lay out cards, notes and pictures on a board |
| [Bookmarks](features/bookmarks.md) | Keep files at hand |
| [Outline](features/outline.md) | The headings of the current note |
| [Daily, unique and random notes](features/daily-notes.md) | A note per day, a note per moment, a note by chance |
| [Templates](features/templates.md) | Insert prepared text |
| [Note composer](features/note-composer.md) | Merge notes, extract a selection |
| [File recovery](features/file-recovery.md) | Snapshots of edited notes |
| [Slides](features/slides.md) | Present a note |
| [Page preview](features/page-preview.md) | See a linked note on hover |
| [PDF, audio and pictures](features/pdf-and-audio.md) | View PDFs and pictures, play audio |
| [Text and data files](features/text-and-data-files.md) | Read text, JSON, XML, YAML, CSV and HTML files, workbooks (xlsx, ods), documents (docx) and presentations (pptx) |
| [Web viewer](features/web-viewer.md) | Web pages in a tab |
| [Export to PDF](features/export-to-pdf.md) | A note as a PDF file |
| [Scripts](features/scripts.md) | Python scripts that read and change the vault, run in a sandbox |
| [Agent](features/agent.md) | An AI assistant that works on the vault, with a model at an endpoint you name |
| [Git](features/git.md) | See which files of a vault in a git repository changed, and what waits on its remote |
| [Word count](features/word-count.md) | Words and characters in the status bar |

## Bases

- [Introduction to Bases](bases/introduction.md)
- [Create a base](bases/create-a-base.md)
- [Views](bases/views.md): table, cards, list, kanban, map
- [Filters](bases/filters.md)
- [Bases syntax](bases/bases-syntax.md)
- [Formulas and functions](bases/functions.md)

## Advanced

- [NotesVault URL](advanced/notesvault-url.md): open notes from other apps
- [The terminal app](advanced/terminal.md)
- [The iPhone and iPad app](advanced/iphone.md): built from source; tested in the simulator, not yet on a device
- [Obsidian compatibility](advanced/obsidian-compatibility.md)
- [Frame times and performance checks](advanced/performance.md): how long the window takes per frame
