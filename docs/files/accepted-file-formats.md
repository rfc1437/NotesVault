# Accepted file formats

Notes Vault lists every file of the vault. What it can show itself opens in a tab; everything
else opens in a tab that says what the file is and offers the program your system uses for it.

| Kind | Extensions | Opens as |
| --- | --- | --- |
| Markdown note | `md` | a note |
| Canvas | `canvas` | a [canvas](../features/canvas.md) |
| Base | `base` | a [base](../bases/introduction.md) |
| Script | `py` | a [script](../features/scripts.md), in its editor |
| Picture | `png`, `jpg`, `jpeg`, `gif`, `webp`, `bmp`, `svg`, `tif`, `tiff`, `ico`, `qoi`, `pnm`, `pbm`, `pgm`, `ppm` | the [picture](../features/pdf-and-audio.md#pictures) |
| PDF | `pdf` | the [PDF viewer](../features/pdf-and-audio.md) |
| Audio | `mp3`, `wav`, `m4a`, `ogg`, `flac`, `webm`, `3gp`, `aac` | the [audio player](../features/pdf-and-audio.md#audio) |
| Plain text | `txt`, `log` | its [lines](../features/text-and-data-files.md) |
| JSON, XML, YAML | `json`, `xml`, `yaml`, `yml` | its [text, formatted and in colours](../features/text-and-data-files.md) |
| CSV | `csv`, `tsv` | a [table](../features/text-and-data-files.md#csv) |
| HTML | `html`, `htm` | the [page](../features/text-and-data-files.md#html), without its scripts |
| Workbook | `xlsx`, `xlsm`, `xlsb`, `xls`, `ods` | the [tables](../features/text-and-data-files.md#workbooks) of its sheets |
| Document | `docx`, `docm` | its [text](../features/text-and-data-files.md#documents), with its pictures |
| Presentation | `pptx`, `pptm`, `ppsx` | an [outline](../features/text-and-data-files.md#presentations) of its slides |
| Anything else | for example `doc`, `ppt`, `zip` | a tab with its name, type, size and date, and **Open in default app** |

Upper and lower case in the extension make no difference.

- Only `.md` files are notes: they are searched, linked, tagged and counted in the graph.
- Videos are not played; `webm` is treated as audio.
- An SVG picture is drawn from its shapes; scripts and animations in it are not run. AVIF
  pictures are not shown.
- Pictures, PDFs, audio, text and data files and bases can be
  [embedded](../linking/embed-files.md) in notes.
- Text and data files are shown, not edited, and they are no notes: they are not searched,
  linked or tagged.
- A script is edited and run by the app itself. It is never opened with the system's
  program for Python files, which would run it outside the app's sandbox.

## What is not listed

Files and folders whose name starts with a dot are skipped, among them `.obsidian`, `.git` and
the vault's own `.trash`.

## Notes the app cannot read

A note that is not valid UTF-8 text, or cannot be read at all, is listed but never written to.
