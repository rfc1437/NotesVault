# Obsidian compatibility

Notes Vault keeps to the file formats of Obsidian, so that a vault can be used with both apps,
side by side or one after the other, without either breaking what the other wrote.

## What is shared

| In the vault | |
| --- | --- |
| Notes | Markdown files with `[[wiki links]]`, `![[embeds]]`, `#tags`, callouts, block identifiers, footnotes and comments |
| Properties | YAML front matter, with the same types and the same `tags`, `aliases` and `cssclasses` |
| Canvas | `.canvas` files in the JSON Canvas format |
| Bases | `.base` files and `base` code blocks in the YAML format of Obsidian Bases |
| Attachments | Any file, embedded the same way |

Notes Vault is careful with what it does not understand: unknown keys in a canvas or a base,
and front matter it cannot edit, are written back as they were.

## What is separate

Notes Vault does not read or write the `.obsidian` folder. So these are not shared with
Obsidian:

- settings, themes, hotkeys and plugins
- bookmarks, workspaces and the open tabs
- the folders for attachments, templates and daily notes: set them again in
  [Settings](../user-interface/settings.md)

[Scripts](../features/scripts.md) (`.py` files) are a feature of Notes Vault alone. Obsidian
keeps them as they are, like any file it has no view for, and hides them in its file list
unless *Detect all file extensions* is on; see
[Scripts and Obsidian](../features/scripts.md#scripts-and-obsidian).

Files deleted in Notes Vault go to `.trash` in the vault, as with Obsidian's setting *Move to
Obsidian trash*. The [trash view](../files/manage-notes.md#the-trash) lists what Obsidian put
there as well; where an item came from is kept in the app's data folder, never in `.trash`. Snapshots of [File recovery](../features/file-recovery.md) are each app's own.

## Where Notes Vault does less

**Formatting**

- Each line is a paragraph of its own; styles do not nest; HTML is shown as text.
- Code blocks are not coloured by language.
- Callouts all look alike and hold text only.
- Math is shown as Unicode text, not typeset. Mermaid draws flowcharts only.
- Embeds stand on a line of their own; no video, no embedded canvas.

See [Basic](../editing/basic-formatting-syntax.md) and
[Advanced formatting syntax](../editing/advanced-formatting-syntax.md).

**Links**

- Links the app writes are always wiki links, by the shortest name that is unambiguous.
- Of several notes with the same name, a link without a path leads to the first by path in
  alphabetical order.
- When files are renamed or moved, wiki links, embeds and Markdown links `[text](path)` are
  updated. A Markdown link is read from the folder of its note first, then as a wiki link is
  (by name, or by the path in the vault), and stays the kind of path it was; its label,
  `#section`, title and `%20` are kept. Web addresses and code are left alone.
- Markdown links to files of the vault count as links of their note, as in Obsidian: they are
  in the backlinks, the outgoing links, the graph and `file.links`, and a click on one opens
  the file. One to a file that is not there makes no note when it is clicked in the text.
  Unlike Obsidian, one to a folder means the `README.md` of that folder (as git hosting shows
  it); the file itself is never changed for that.
- A fenced code block is fenced by backticks or tildes, and closed only by a line of at
  least as many of the same sign, as in Obsidian: nothing in it is a heading, a tag or a link.

**Features**

- [Search](../features/search.md) looks for the text as typed; it has no operators.
- [Daily notes](../features/daily-notes.md) are always `YYYY-MM-DD` at the top of the vault.
- [Templates](../features/templates.md) know `{{title}}`, `{{date}}` and `{{time}}`, without
  formats.
- The [graph](../features/graph-view.md) shows the whole vault, without filters or a local
  graph.
- On a [canvas](../features/canvas.md), groups, web cards and arrow labels are shown but not
  made.
- [Bases](../bases/functions.md#not-available) lack a few functions.
- There are no community plugins, no themes beyond the built-in ones, no sync and no publish.

## Where Notes Vault differs on purpose

- A kanban and a map layout for [bases](../bases/views.md) are built in.
- The same app runs in a [terminal](terminal.md).
- [NotesVault URLs](notesvault-url.md) use the scheme `notesvault://`; `obsidian://` links are
  not handled.
