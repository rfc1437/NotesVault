# PDF, audio and pictures

PDFs, audio files and pictures of the vault open inside the app, in a tab or
[embedded](../linking/embed-files.md) in a note. For text files that are no notes (JSON, CSV
and others) see [Text and data files](text-and-data-files.md).

## PDF

Click a PDF in the file list. All its pages are shown below each other; scroll to read.

- **−** and **+** above the pages change the size.
- The number of pages is shown next to them.

Embedded with `![[Paper.pdf]]`, the PDF sits in the note in a frame you can scroll.

The viewer shows the pages only: text cannot be selected or searched, and there is no jumping
to a page. **More options (⋯) → Open in default app** opens the file in the PDF program of your
system.

To make a PDF from a note, see [Export to PDF](export-to-pdf.md).

## Audio

Click an audio file, or embed it with `![[Recording.mp3]]`, to get a player with a play/pause
button, the time and a slider to move within the file.

One file plays at a time. The formats are listed in
[Accepted file formats](../files/accepted-file-formats.md); a file that cannot be decoded shows
*This audio format is not supported.*

## Pictures

Click a picture in the file list. It opens at the size that fits the pane, never larger than
it is. Above it:

- its width and height in pixels,
- **−** and **+** to change the size, with the size in percent between them,
- **Fit** to fit it to the pane again, **100%** to show it pixel for pixel.

A picture larger than the pane is moved with the scroll bars.

An SVG picture is drawn anew for the size it is shown at, so it stays sharp: in steps a
little larger than that size, scaled down to it, in the background. While it is resized (the
window or a sidebar dragged), the next larger step is drawn ahead too, and let go of once the
size stands still, so a picture at rest is drawn once. A continuous resize shows the picture
from a drawing at least as large as it is shown whenever the background keeps up, and
otherwise, for the moments it is behind, from one a few percent smaller, never blurred or
gone. A size that grows by more than a step at once (a sidebar opened, the window maximised)
shows the picture a moment less sharp until its new size is drawn. While a picture is first drawn, its
place shows a spinner at the size the picture will have, so the text below it does not move
when it appears. Before that size is known, while the file is still being read (and, for a
picture whose size follows from what it draws, or from units such as `em` or `%`, rather
than from its `width`, `height` or `viewBox`, while that is worked out), its place is a square as wide as it may be, as for any
picture still loading, and takes the picture's size once that is known. Text in it uses the
fonts of your system; scripts and animations in it are not run.

In a note, `![[Photo.png|300]]` limits the width of a picture. The formats are listed in
[Accepted file formats](../files/accepted-file-formats.md).
