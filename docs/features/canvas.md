# Canvas

A canvas is an endless board for laying out text, notes and pictures and connecting them with
arrows. It is saved as a `.canvas` file in the open [JSON Canvas](https://jsoncanvas.org)
format, the one Obsidian uses.

![A canvas with a text card and a note card](../images/canvas.png)

## Create a canvas

Select **Create new canvas** in the ribbon or above the file list, or run the command. The file
`Untitled.canvas` is made at the top of the vault.

## Add cards

| Card | How |
| --- | --- |
| Text | **+ Card** in the bar at the bottom, or double-click the board |
| Note or picture of the vault | **+ Note**, then choose the file |
| A file from your system | Drag it into the window, or paste a picture: it is copied into the vault as an [attachment](../editing/attachments.md) and added as a card |

A note card shows the formatted note, a picture card the picture.

## Work with cards

| To | Do this |
| --- | --- |
| Select a card | Click it |
| Move it | Drag it |
| Resize it | Drag the handle at its bottom right corner |
| Edit a text card | Double-click it, or right-click and choose **Edit**. Write Markdown; `Esc` or a click elsewhere ends editing. |
| Open the file of a card | Double-click the card: it opens in a new tab |
| Colour it | Right-click and pick one of the six colours, or **Remove color** |
| Delete it | `Delete` or `Backspace`, or **Delete** in the right-click menu |

One card is selected at a time.

## Connect cards

Move the pointer over a card: a round handle appears on each side. Drag from a handle to
another card to draw an arrow.

**Remove connections** in the right-click menu of a card removes all its arrows.

## Move around

| To | Do this |
| --- | --- |
| Pan | Drag the board, or scroll |
| Zoom | `Ctrl` and scroll, pinch, or **−** / **+** in the bar |
| See everything | **Zoom to fit** |

Changes are saved as you make them.

## Canvases from Obsidian

Everything in a `.canvas` file is kept when Notes Vault saves it, including what it does not
show or edit:

- **Groups** and **web link cards** are shown and can be moved, coloured, resized and deleted,
  but not created here. A web link card shows its address; double-click opens it in the
  browser.
- **Labels and colours of arrows** are shown but cannot be changed. An arrow cannot be selected
  on its own.
- A card that points to a file other than a note or picture shows *File not found*.

When a note is renamed or moved, its cards follow.
