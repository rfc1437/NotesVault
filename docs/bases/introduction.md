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

## When a base is computed

A view is computed when it is first shown, and again only when something it shows changes:
a property, tag or link of a note, a file added, removed or changed, the base itself, the
view picked, the search typed. Text typed into the body of a note changes none of these. A
view that uses `today()` or `now()` is computed again when it is drawn on another day or
second; until the new results are there it shows those of before, its count says
*Computing…*, and **Copy to clipboard**, **Export CSV** and the keys wait for the new ones. `random()` is the exception: it gives a new value
only when the view is computed again for one of these reasons, not each time the base is
drawn.

In a vault of 500 files or more the first reading of the vault for Bases (after it is opened
or read again) and each view are computed in the background: meanwhile the base says
*Computing…* in the room its results took, and shows no results of before. Its toolbar stays,
with what you type into it. In a table you can go on working: a cell you are editing stays
open where it was, and what you type (into the cell, or keys on the selected cells: arrows,
Enter, Tab, Escape, undo, and so on) is carried out in the order you typed it once the
results are there; undo, copy and paste from the menu too. Clicks on the table while it says
*Computing…*, or while what you typed is still being carried out, do nothing. What you typed for a base and is not carried out yet is dropped
when you leave it: another tab, the base closed, another view picked, the focus elsewhere.
A paste typed after a copy or cut that still waits is dropped too, and in a base shown in a
window of its own the keys typed while it says *Computing…* are dropped.

## Try it

**Help → Open Sandbox Vault** has two bases: `Library.base` (a table, a kanban board and cards
of the notes in `Books`) and `Places.base` (a map and a list).

Next: [Create a base](create-a-base.md).
