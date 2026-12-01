# Templates

A template is a note whose text you insert into other notes: the outline of a meeting, a daily
plan, a book review.

## Set up

Templates are the notes of one folder, `Templates` by default. Choose another folder in
**Settings → Templates → Template folder location**. Notes in its subfolders count too.

## Write a template

Create a note in the template folder and write what you want to reuse. Three placeholders are
filled in when the template is inserted:

| Placeholder | Becomes | Example |
| --- | --- | --- |
| `{{title}}` | the name of the note the template goes into | `Meeting` |
| `{{date}}` | today's date | `2026-12-01` |
| `{{time}}` | the time now | `14:30` |

```md
# {{title}}

Created on {{date}} at {{time}}

## Tasks
- [ ] 
```

The placeholders are exactly these three. A format, as in `{{date:DD.MM.YYYY}}`, is not
understood and stays in the text as written.

## Insert a template

1. Open the note.
2. Select **Insert template** in the ribbon, or run the command.
3. Choose the template.

![Choosing a template](../images/insert-template.png)

The text goes in at the line of the cursor, or at the end of the note when no line is being
edited.
