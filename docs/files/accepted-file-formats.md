# Accepted file formats

Notes Vault lists every file of the vault. What it can show itself opens in a tab; everything
else opens in the program your system uses for it.

| Kind | Extensions | Opens as |
| --- | --- | --- |
| Markdown note | `md` | a note |
| Canvas | `canvas` | a [canvas](../features/canvas.md) |
| Base | `base` | a [base](../bases/introduction.md) |
| Script | `py` | a [script](../features/scripts.md), in its editor |
| Picture | `png`, `jpg`, `jpeg`, `gif`, `webp`, `bmp` | the picture |
| PDF | `pdf` | the [PDF viewer](../features/pdf-and-audio.md) |
| Audio | `mp3`, `wav`, `m4a`, `ogg`, `flac`, `webm`, `3gp`, `aac` | the [audio player](../features/pdf-and-audio.md#audio) |
| Anything else | | the system's program for it |

Upper and lower case in the extension make no difference.

- Only `.md` files are notes: they are searched, linked, tagged and counted in the graph.
- Videos are not played; `webm` is treated as audio. SVG pictures are not shown.
- Pictures, PDFs, audio and bases can be [embedded](../linking/embed-files.md) in notes.
- A script is edited and run by the app itself. It is never opened with the system's
  program for Python files, which would run it outside the app's sandbox.

## What is not listed

Files and folders whose name starts with a dot are skipped, among them `.obsidian`, `.git` and
the vault's own `.trash`.

## Notes the app cannot read

A note that is not valid UTF-8 text, or cannot be read at all, is listed but never written to.
