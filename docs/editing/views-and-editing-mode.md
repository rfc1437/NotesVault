# Views and editing mode

A note can be shown in three ways. Each tab remembers its own.

| View | For | The text is |
| --- | --- | --- |
| **Live Preview** | writing | formatted; the block you click becomes Markdown |
| **Source mode** | exact control | plain Markdown, lightly highlighted |
| **Reading view** | reading | formatted, not editable |

## Switch

- `Ctrl+E`, or the book/pencil button above the note, toggles the **Reading view**.
- **View → Source Mode**, or the command **Toggle Live Preview/Source mode**, switches between
  the two editing modes.
- The view button in the status bar goes round all three.

The defaults for new tabs are in [Settings → Editor](../user-interface/settings.md#editor).

## Live Preview

![Live Preview with a heading being edited](../images/live-preview-editing.png)

The note is shown formatted. Click a block and that block alone turns into its Markdown text;
click elsewhere and it is formatted again. The cursor is at the text you clicked, wherever the
Markdown puts it (behind the `**` of bold text, inside the `|` of a table row).

- A block is one line. A code block, a `$$` math block, a callout and a table are each one
  block.
- Clicking a link, a tag, a checkbox or a fold arrow does what it says instead of opening the
  block. Double-click an embedded base to edit its text.
- `↑` `↓` at the first or last row of a block, and `←` `→` at its start or end, move into the
  neighbouring block. `Ctrl+↑` / `Ctrl+↓` jump to the first or
  last line of the note.
- `Shift` with an arrow at the edge of a block extends the editor over the next block, so a
  selection can span several. `Ctrl+A` selects the whole note.
- Click the empty space below the text to continue writing at the end.

The [properties](properties.md) are shown as an editor above the text.

## Source mode

![A note in Source mode](../images/source-mode.png)

One editor over the whole file, front matter included. Headings, bold text, links, tags, code
and list markers are highlighted; nothing is hidden or folded.

## Reading view

![A note in the Reading view](../images/reading-view.png)

The whole note is formatted and the text cannot be changed. Checkboxes can still be ticked, and
links, tags and [fold arrows](folding.md) work.

## Backlinks in document

**More options (⋯) → Backlinks in document** shows the [backlinks](../linking/backlinks.md) of a
note below its text, in Live Preview and the Reading view.

![Backlinks below a note](../images/backlinks-in-document.png)
