# Embed files

An embed shows another file inside a note. It is a link with an exclamation mark in front, on a
line of its own:

```md
![[Photo.png]]
```

An embed in the middle of a sentence, or in a table cell, is shown as a link instead.

## What can be embedded

| File | Syntax | Shown as |
| --- | --- | --- |
| Picture | `![[Photo.png]]` | the picture |
| Picture with a width | `![[Photo.png\|300]]` | the picture, at most 300 wide |
| Note | `![[Note]]` | the text of the note, without its properties |
| Part of a note | `![[Note#Heading]]`, `![[Note#^block]]` | that section or block |
| PDF | `![[Paper.pdf]]` | the pages, in a frame you can scroll |
| Audio | `![[Recording.mp3]]` | a player |
| Text or data file | `![[data.json]]`, `![[notes.txt]]` | its lines, in a frame you can scroll |
| CSV | `![[table.csv]]` | its table, in a frame you can scroll |
| Document | `![[Letter.docx]]` | its text, in a frame you can scroll |
| Presentation | `![[Talk.pptx]]` | the outline of its slides, in a frame you can scroll |
| Workbook | `![[Budget.xlsx]]` | the table of a sheet, with its sheets to choose from |
| HTML | `![[page.html]]` | its source, in a frame you can scroll (the page itself is shown in a tab) |
| Base | `![[Library.base]]`, `![[Library.base#Gallery]]` | the base, or the named view of it |

`![Alt text](Photos/Photo.png)` also shows a picture of the vault.

For the kinds of pictures, audio and text files see
[Accepted file formats](../files/accepted-file-formats.md); for how text and data files are
shown, [Text and data files](../features/text-and-data-files.md).

## Embedded notes

![An embedded base in a note](../images/base-embedded.png)

An embedded note is shown indented with a bar at its side. Click its title to open it.

A section runs from its heading to the next heading of the same or a higher level.

## Limits

- The size of a picture is a width only; `|300x200` is not understood.
- Embeds inside an embedded note are not shown.
- Videos and canvases cannot be embedded.
- A file that is not there shows *“Name” could not be found.*

To add files to the vault, see [Attachments](../editing/attachments.md).
