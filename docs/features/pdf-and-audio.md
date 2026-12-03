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

An SVG picture is drawn anew at each size, so it stays sharp. Text in it uses the fonts of
your system; scripts and animations in it are not run.

In a note, `![[Photo.png|300]]` limits the width of a picture. The formats are listed in
[Accepted file formats](../files/accepted-file-formats.md).
