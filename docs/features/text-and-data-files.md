# Text and data files

Text files of the vault that are no notes open inside the app, in a tab or
[embedded](../linking/embed-files.md) in a note. They are shown, not edited: nothing here
changes a file.

| File | Extensions | Shown as |
| --- | --- | --- |
| Plain text | `txt`, `log` | its lines |
| JSON | `json` | indented anew, in colours |
| XML | `xml` | indented anew, in colours |
| YAML | `yaml`, `yml` | its lines, in colours |
| CSV | `csv`, `tsv` | a table |
| HTML | `html`, `htm` | the [page](#html), or its source in colours |
| Workbook | `xlsx`, `xlsm`, `xlsb`, `xls`, `ods` | the [tables](#workbooks) of its sheets |
| Document | `docx`, `docm` | its [text](#documents), with its pictures |
| Presentation | `pptx`, `pptm`, `ppsx` | an [outline](#presentations) of its slides |

## The view

Click the file in the file list. Above its text a line says what it is, how many lines (or
rows) it has and how it is encoded.

The file is read beside the window, which goes on answering meanwhile: until it is read, the
tab or the embed says *Loading…* (an embed in the room it can take). Once read, the file is
kept as it is until it changes on disk.

- The lines are numbered. Scroll in both directions; a long line is not wrapped.
- Text can be selected and copied. The line numbers are left out of a selection.
- Keys, strings, numbers, comments and the names of XML elements each have their colour.

## Formatted, or as in the file

JSON and XML are shown **Formatted**: each member and element on a line of its own, indented by
its depth. Only the blanks change. Keys keep their order, numbers and strings their spelling,
and the file itself is never written.

**As in file** above the text shows the file as it is written. **Formatted** brings the other
view back. The command **Toggle formatted view** in the
[command palette](../user-interface/command-palette.md) switches between the two.

A file that is formatted already has one view only, and so have plain text and YAML: YAML is
not indented anew, as its lines and blanks are what it means.

A file that is no valid JSON or XML is shown all the same, as far as it can be told apart.

## CSV

A `csv` or `tsv` file is a **Table**: its first row is the head, the other rows are numbered
under it.

- The separator is found from the first lines: comma, semicolon, tab or bar. A `tsv` file is
  separated by tabs.
- A value in double quotes may hold the separator and line breaks. A cell shows the first line
  of its value.
- Drag the edge of a column to change its width.
- **As in file** shows the lines of the file instead.

## HTML

An `html` or `htm` file opens as a **Page**, the way a browser shows it. **As in file** above
it shows its source, in colours; **Page** brings the page back. **Toggle formatted view**
switches here too.

A page in the vault is a document, not a program:

- Scripts in it do not run.
- Pictures, style sheets and fonts are loaded from the vault only, by their path next to the
  page (`page_files/style.css`). Nothing is loaded from the web, so a saved page calls
  nobody; what it would have loaded from there is missing.
- Forms are not sent, and frames stay empty.
- A link to another file of the vault opens it in the same view. A link to the web opens in
  your browser.

The page is loaded again when its file changes on disk.

A page is shown on Windows and macOS, in the main window. On Linux, in a window of its own
(**Open current tab in new window**), embedded in a note and in the terminal an HTML file
is its source.

## Workbooks

A workbook of a spreadsheet program (Excel, LibreOffice Calc) opens as the table of its
first sheet. The names of its sheets stand above the table: click one to see that sheet.

- The first row of a sheet is the head of the table, as with CSV.
- A cell shows the value it held when the workbook was saved: a formula is its result, a
  date is written as `2026-12-03`, a time as `14:30:00`.
- How cells are formatted is not shown: no colours, widths, merged cells, charts or
  pictures, and a number is written in full, not rounded as its cell rounds it.
- A workbook is not edited here, and never written by the app.

Embedded in a note, `![[Budget.xlsx]]` shows the workbook in a frame you can scroll, with
its sheets to choose from.

The [agent](agent.md) and [scripts](scripts.md) read a workbook as Markdown: each sheet a
table under a heading with its name (the first 2000 rows of each, unless the
[settings](#limits) say otherwise). They cannot change one.

## Documents

A document of a word processor (Word, LibreOffice Writer saved as `docx`) opens as its
text, drawn as a note is. What the document says is kept:

- headings, paragraphs and quotes,
- bold, italic and struck-through text,
- links, which you can click,
- lists, with their levels,
- tables,
- pictures, each where it stands in the text.

How the document looks is not shown: fonts, colours, columns, page breaks, headers, footers,
footnotes and comments. Text that was deleted with changes tracked is left out. A drawing
in a format the app shows no pictures of (`emf`, `wmf`) is named in its place.

A document is not edited here, and never written by the app. Embedded in a note,
`![[Letter.docx]]` shows it in a frame you can scroll.

The [agent](agent.md) and [scripts](scripts.md) read a document as the same Markdown; a
picture is a line `![what it shows](image1.png)` to them. They cannot change one.

The older `doc` format is not read: it opens in the program of your system.

## Presentations

A presentation (PowerPoint, LibreOffice Impress saved as `pptx`) opens as an outline of
its slides, drawn as a note is. Each slide is

- a heading with its number and its title,
- its text as a list, with its levels,
- its tables and its pictures,
- its speaker notes, as a quote.

A line separates two slides. Where things stand on a slide and how it looks is not shown:
no layout, backgrounds, charts, diagrams, animations or videos. What every slide repeats
(its number, the date, the footer) is left out.

A presentation is not edited here, and never written by the app. The
[agent](agent.md) and [scripts](scripts.md) read it as the same Markdown.

The older `ppt` format is not read: it opens in the program of your system.

## Limits

How much of a file is read is set in **Settings → Files & links**. A limit of 0 turns that
limit off.

| Setting | Default | What it limits |
| --- | --- | --- |
| Text files: megabytes shown | 4 | how much of a text file a tab or an embed shows |
| Workbooks, documents, presentations: megabytes shown | 32 | how large such a file may be to be opened |
| Sheets: rows shown | 50,000 | the rows of each sheet |
| Agent and scripts: megabytes of a workbook, document or presentation read | 32 | how large such a file may be for the agent and `vault.read` |
| Agent and scripts: rows of a sheet read | 2000 | the rows of each sheet in the Markdown they get |
| Agent: kilobytes a tool gives at once | 48 | the answer of one tool call of the agent |
| Agent: lines of a file read at once | 2000 | the lines one `read` of the agent gives |

- A file that is cut says so in a line under what is shown of it, with the button **Load the
  whole file**: the file is then read, converted and shown whole, until the app is closed. A
  file too large to be opened shows the same button in place of its content. The command
  **Load the whole file** does the same for the file shown.
- Without a limit, a very large file can take long to open and much memory.
- A line longer than 4000 characters is cut, and a table shows at most 200 columns (of a
  sheet, 500 are read). These are not settings.
- A workbook, document or presentation protected by a password is not opened. Of a document,
  the first 200 pictures are shown; of a presentation, the first 2000 slides and 400
  pictures. Its text may unpack to 64 MB (a presentation: 16 MB a slide) at most.
- A file that is not UTF-8 is read as UTF-16 where it is that, else byte by byte as
  Windows-1252. A file that is no text at all shows *This file is no text: it is not shown.*
- There is no search inside these files and no editing. **More options (⋯) → Open in default
  app** opens the file in the program of your system.
- [In the terminal](../advanced/terminal.md) a page lists the first 5000 lines, or the first
  1000 rows in as many columns as fit; `v` switches the view. A workbook is all its sheets
  on one page, one under the other. A document or presentation is its text; a picture in it is named.
