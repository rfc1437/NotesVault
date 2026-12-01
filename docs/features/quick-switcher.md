# Quick switcher

The quick switcher opens a file by its name, without the mouse.

![The quick switcher](../images/quick-switcher.png)

1. Press `Ctrl+O`, or select **Open quick switcher** in the ribbon.
2. Type part of the name.
3. Choose with `↑` `↓` and press `Enter`.

The file opens in the current tab. `Esc` closes the switcher.

## What it lists

- notes, by name
- notes by their [aliases](../linking/aliases.md), shown as `alias → name`
- all other files, by file name

The folder of each file is shown at the right. At most 60 entries are listed.

## How it matches

The letters you type must appear in the name in that order, not necessarily next to each other:
`wrl` finds *Website relaunch*. Names that contain what you typed in one piece come first, the
earlier in the name the better. The path of a file is matched too, after the names.

## Create a note

If no file has exactly the name you typed, the last entry is **Create “name”**. Choose it to
make that note and open it. A name with a folder, `Projects/Plan`, makes the note in that
folder.
