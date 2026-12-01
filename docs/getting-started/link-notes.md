# Link notes

Links turn a folder of notes into a web of notes.

## Make a link

Type `[[` and start typing the name of a note. A list suggests notes and attachments; choose one
with the arrow keys and press `Enter`.

```md
Open questions go into the [[Ideas]].
```

A link can also show other text, or lead to a heading:

```md
[[Ideas|my idea list]]
[[Ideas#Garden]]
```

## Follow a link

Click the link. Hovering over it shows a [preview](../features/page-preview.md) of the note.

A link to a note that does not exist yet is shown dimmed. Clicking it creates the note, so you
can link first and write later.

## See what links here

Open the right sidebar (the button at the top right, or click **N backlinks** in the status bar).
**Backlinks** lists the notes that link to the current one.

![The right sidebar with the backlinks of a note](../images/backlinks.png)

The [graph view](../features/graph-view.md) (`Ctrl+G`) shows all notes and their links at once.

## Links follow renames

When you rename or move a note, the links that point to it are updated in all notes.

More: [Internal links](../linking/internal-links.md),
[Backlinks and outgoing links](../linking/backlinks.md).
