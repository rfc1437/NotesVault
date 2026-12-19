# Search

Search finds text in all notes of the vault.

![Search results in the left sidebar](../images/search.png)

## Search the vault

1. Press `Ctrl+Shift+F`, or select **Search** at the top of the left sidebar.
2. Type. The results change as you type.
3. Click a note or one of its lines to open the note.

Each result is a note with the first lines that match.

## While you type

In a large vault (more than some 256 KB of notes) the search runs in the background: the panel
says *Searching…* until the results are there, and you can go on typing meanwhile. Each letter
starts a new search at once; the one before stops. The results stay as they are while you edit
notes: only the notes that changed are searched again, so the list follows your edits, renames,
deletions and files changed outside the app. A very large note (more than some 256 KB) is
searched again in the background: until it is done, its result says *Searching…* in place of
its lines.

This is the window's; the terminal app searches in place after each change.

## What is found

- A note matches if a line of it, or its name, contains exactly what you typed. Several words
  are looked for as that phrase, not one by one.
- Upper and lower case make no difference.
- Only notes are searched, not canvases, bases or attachments.

There are no search operators: no `file:`, `tag:` or `path:`, no `OR`, no exclusion and no
regular expressions.

## Search for a tag

Type `#tag`, or click a tag in a note or in the [Tags](../editing/tags.md) view. This finds the
text `#tag`; see [Tags](../editing/tags.md#find-notes-by-tag) for tags that are only in the
properties.

## Related

- [Find and replace](../editing/find-and-replace.md) searches the note that is open.
- The [quick switcher](quick-switcher.md) finds notes by name.
- A [base](../bases/introduction.md) finds notes by their properties.
