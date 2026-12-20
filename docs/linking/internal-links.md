# Internal links

An internal link leads from one note to another note or file of the vault. It is written with
double square brackets, the wiki link format.

```md
[[Website relaunch]]
```

## Make a link

- Type `[[` and choose from the [suggestions](../editing/editing-aids.md#link-suggestions).
- Select text and choose **Add link** in the right-click menu to make the selection a link.
- **Insert → Link** inserts `[[]]` with the cursor inside.

## Link forms

| Form | Leads to | Shown as |
| --- | --- | --- |
| `[[Note]]` | the note | Note |
| `[[Note\|other text]]` | the note | other text |
| `[[Folder/Note]]` | the note at that path | Folder/Note |
| `[[Note#Heading]]` | a heading of the note | Note > Heading |
| `[[#Heading]]` | a heading of this note | Heading |
| `[[Note#^block]]` | a block of the note | Note > block |
| `[[Picture.png]]` | an attachment (with its extension) | Picture.png |
| `[[/Folder/Picture.png]]` | exactly this file, from the top of the vault | |

A link is written on one line.

### Link to a heading in a note

Type `[[Note#` and the suggestions list the headings of that note. Following the link opens
the note and scrolls to the heading.

### Link to a block in a note

Give the line a name by ending it with `^name`
([block identifiers](../editing/advanced-formatting-syntax.md#block-identifiers)), then link
to it with `[[Note#^name]]`.

## How a link finds its note

Notes Vault looks for the target in this order, ignoring upper and lower case, with or without
`.md`:

1. a note at that path (`Projects/Plan`)
2. a note with that file name
3. a note with that [alias](aliases.md)
4. an attachment with that path or file name

If several notes have the same name, the first one in the alphabetical order of their paths is
taken. Write the path in the link to mean another one.

## Links to notes that do not exist

Such a link is shown dimmed. Following it creates the note, with the name and in the folder the
link says: `[[Projects/New idea]]` makes `New idea.md` in `Projects`.

## Renaming and moving

When a file is renamed or moved, all `[[links]]` and `![[embeds]]` to it are rewritten, in every
note; on canvases the file cards follow too, and the links in the text of text cards. Headings, block names and the shown text of a link are
kept. This cannot be switched off.

The rename itself is done at once, and every note shows its new links right away. The notes
whose links changed are saved over the next moments, a few at a time, after what you type:
while they are, the status bar of a note (in the terminal app, the status line) says
**Updating links… (n left)**. Quitting, opening another vault, another rename or move,
a script or the agent's code going on, and every git command that reads your files (a
commit, pull, push, merge, showing the changes of a note) save all of them first; the
history and an open diff tab do not wait for them. While a script or the agent's Python code runs, a rename or move saves
them all at once, as the code may read them at any moment. A note that another program
deleted or moved away meanwhile is left as it is, not made again under its old name.

## Markdown links to notes

`[text](Projects/Plan.md)` and `![alt](pic.png)` link to a file of the vault as a wiki link
does: they are counted in the [backlinks, the outgoing links](backlinks.md) and the
[graph](../features/graph-view.md), also when another program wrote them. The path is read
from the folder of the note first (`./` and `../` only so), with a `/` in front from the top
of the vault, and else as a wiki link is, by name or by path in the vault. A blank in it is
written `%20`. A click on one opens the file, at its `#section` where one is named.

### Links to folders

`[text](Projects/)` names a folder. It means the `README.md` of that folder, as it does where
git hosts the vault: a click opens that note, and the link counts as a link to it. A folder
without a `README.md` is listed under the [outgoing links](backlinks.md#outgoing-links) as
*(is a folder)*; a click there shows it in the file explorer, and no note is created. Renaming
or moving files leaves a link to a folder as it is written.

## Web links

`[text](https://example.com)` is a link to a web page. See
[Basic formatting syntax](../editing/basic-formatting-syntax.md#links).

Links that Notes Vault writes itself are always wiki links.
