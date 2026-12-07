# Attachments

Pictures, PDFs, audio and any other files can live in the vault next to your notes.

## Add an attachment

| Way | What happens |
| --- | --- |
| Drag a file from the system into the window | The file is copied into the vault and embedded in the open note |
| Paste a picture from the clipboard | It is saved as `Pasted image 2026-12-01 14.30.png` and embedded |
| **Insert → Insert Attachment…** | Choose a file; it is copied and embedded at the cursor |
| **File → Open File…** with a file outside the vault | The file is copied and opened in a tab |

The original file stays where it was. On a [canvas](../features/canvas.md), a dropped or pasted
file becomes a card.

## Where attachments go

Into the folder set under **Default location for new attachments** in the
[vault preferences](../files/manage-vaults.md#vault-preferences) (the command **Vault
preferences…**); each vault has its own.
Leave it empty for the top folder of the vault. The folder is created when needed.

If a file of that name is already there, the new one gets a number: `Photo 1.png`.

## How they are embedded

The note gets an embed, `![[Photo.png]]`. See [Embed files](../linking/embed-files.md).

The embed names the file as briefly as it can and still means exactly that file:

- by its name, `![[Photo.png]]`
- by its path, `![[Travel/Photo.png]]`, if another file has the same name
- by its exact path from the top of the vault, `![[/Photo.png]]`, if neither would lead to it

## Open an attachment

Click it in the file list. Pictures, PDFs, audio and text and data files open in a tab
([Accepted file formats](../files/accepted-file-formats.md)). Any other file opens in a tab
too, which shows its name, type, size, date and folder and has the button **Open in default
app**: no other program starts just because a file was clicked.

**Open in default app** hands a file to the program your system uses for it. It is in the
menu of a file in the file list (right-click), in the menu of a tab, in **More options (⋯)**
and in the command palette, for every file but a script.
