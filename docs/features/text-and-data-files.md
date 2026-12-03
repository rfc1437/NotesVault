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

## The view

Click the file in the file list. Above its text a line says what it is, how many lines (or
rows) it has and how it is encoded.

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

## Limits

- Only the first 4 MB of a file are read. A longer file is shown up to there, and the line
  above it says so.
- A line longer than 4000 characters is cut, and a table shows at most 200 columns.
- A file that is not UTF-8 is read as UTF-16 where it is that, else byte by byte as
  Windows-1252. A file that is no text at all shows *This file is no text: it is not shown.*
- There is no search inside these files and no editing. **More options (⋯) → Open in default
  app** opens the file in the program of your system.
- [In the terminal](../advanced/terminal.md) a page lists the first 5000 lines, or the first
  1000 rows in as many columns as fit; `v` switches the view.
