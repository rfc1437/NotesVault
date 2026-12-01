# Introduction to Bases

A base shows notes as a database: a table of books with author and rating, a board of projects
by status, a map of places. The data stays where it is, in the
[properties](../editing/properties.md) of your notes. A base is a saved way of looking at them.

![A base as a table](../images/base-table.png)

## What a base is made of

- **Filters** choose which files of the vault appear, for example all notes with the tag
  `book`. See [Filters](filters.md).
- **Views** show those files as a table, cards, a list, a kanban board or a map. A base can
  have several. See [Views](views.md).
- **Properties** are the columns: properties of the notes (`author`), facts about the file
  (`file.name`, `file.mtime`), or **formulas** computed from them. See
  [Formulas and functions](functions.md).

Editing a cell of a table changes the property in the note; there is no second copy of the
data.

## Where a base lives

- As a file with the extension `.base`, opened in a tab.
- As a `base` code block inside a note.
- [Embedded](create-a-base.md#embed-a-base) in a note with `![[Library.base]]`.

A base is written in YAML in the format of Obsidian Bases, so the same file works in both apps.
See [Bases syntax](bases-syntax.md).

## Try it

**Help → Open Sandbox Vault** has two bases: `Library.base` (a table, a kanban board and cards
of the notes in `Books`) and `Places.base` (a map and a list).

Next: [Create a base](create-a-base.md).
