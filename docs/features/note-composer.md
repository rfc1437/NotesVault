# Note composer

The note composer joins two notes into one, and takes a part of a note out into a note of its
own.

## Merge notes

1. Open the note you want to merge into another.
2. Run **Note composer: Merge current file with another file…**, or choose **More options (⋯) →
   Merge entire file with…**.
3. Choose the note to merge into.

![Choosing the note to merge into](../images/merge.png)

What happens:

- The text of the open note, without its properties, is added to the end of the chosen note.
- Every link and canvas card that pointed to the open note now points to the chosen note.
- The open note moves to the [trash](../files/manage-notes.md#delete) of the vault.
- The chosen note opens.

A merge is refused while one of the two notes has unsaved changes or a
[conflict](../files/saving.md#conflicts), or was changed by another program meanwhile. The
chosen note is written first, and only then the open note goes to the trash and the links are
changed. If the app or the machine stops in between, nothing is lost: at worst both notes
are still there, or some links still point to the note in the trash.

## Extract a selection

1. Select text in a note.
2. Run **Note composer: Extract current selection**.

The selection moves into a new note in the same folder, and a link to that note takes its
place.

The new note is named after the first line of the selection, without Markdown markers and
characters a file name or link cannot hold, and cut to 60 characters. Rename it afterwards if
you like; the link follows.
