# Backlinks and outgoing links

## Backlinks

A backlink is a link seen from the other end: the notes that link **to** the note you are
looking at.

![The Backlinks view of the right sidebar](../images/backlinks.png)

Open the right sidebar and choose **Backlinks**, or click **N backlinks** in the status bar.

- **Linked mentions** lists each note that links to or embeds the current one, with the lines
  the links are in. Click a name to open that note. Wiki links and
  [Markdown links](internal-links.md#markdown-links-to-notes) count alike.
- **Unlinked mentions** lists notes that contain the name of the current note as text without
  linking to it. Upper and lower case make no difference; aliases are not looked for.

### Backlinks in document

**More options (⋯) → Backlinks in document** shows the linked mentions below the text of the
note itself. See [Views and editing mode](../editing/views-and-editing-mode.md#backlinks-in-document).

## Outgoing links

The **Outgoing links** view of the right sidebar lists the links **in** the current note: its
wiki links, then its Markdown links to files of the vault.

![The Outgoing links view](../images/outgoing-links.png)

A link to a note that does not exist is marked *(not created yet)*. Clicking it creates the
note.

A Markdown link to a folder, `[text](Projects/)`, is listed as the `README.md` of that folder
and opens it. A folder without a `README.md` is marked *(is a folder)*: clicking it shows the
folder in the file explorer and creates nothing.

## Open a linked view from the note

**More options (⋯) → Open linked view** opens Backlinks, Outgoing links or the
[Outline](../features/outline.md) in the right sidebar.
