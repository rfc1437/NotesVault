# The Markdown of this vault

Notes are Markdown files as Obsidian writes them. Notes Vault shows the following; write
notes, and your answers, with it.

## Links and embeds

| Written | Means |
| --- | --- |
| `[[Note]]` | a link to the note of that name (no `.md`) |
| `[[Note\|shown text]]` | the same, shown as other text |
| `[[Note#Heading]]`, `[[Note#^block]]` | a link to a section or block |
| `[[Folder/Note]]` | a note named by its path, where the name alone is not unique |
| `![[Photo.png]]`, `![[Photo.png\|300]]` | the picture, at most 300 wide |
| `![[Note]]`, `![[Note#Heading]]` | the text of the note, or of that section |
| `![[Paper.pdf]]`, `![[Recording.mp3]]` | the PDF, the audio player |
| `![[Library.base]]`, `![[Library.base#View]]` | a base, or one view of it |
| `[text](https://example.com)` | a web link |

Link to notes with wiki links, not with Markdown links to files. A link to a note that does
not exist yet is fine: it is shown as one to be made.

## Properties

A note may start with properties, as YAML between two lines of `---`:

```md
---
tags: [project, work]
status: open
due: 2027-01-31
aliases: [Roadmap]
---
```

`tags` and `aliases` are lists. A note is also found by its aliases. Keep the properties a
note has when you rewrite it.

## Tags and tasks

- `#tag` and `#nested/tag` in the text, or `tags:` in the properties.
- `- [ ] to do` and `- [x] done` are tasks the user can check.

## Formatting

- Headings `#` to `######`, **bold**, *italic*, ~~struck~~, `==highlighted==`, `code`.
- Lists, numbered lists, nested by indenting; quotes with `>`; tables with `|`.
- Code blocks with three backticks and a language. Code is not coloured by language.
- Footnotes: `text[^1]` and, on a line of its own, `[^1]: The footnote.`
- Comments: `%%hidden in the formatted views%%`, on one line.
- A line of `---` is a rule (and, in a presentation, the end of a slide).

## Callouts

```md
> [!tip] Remember
> Write good ideas down right away.
```

Any word is taken as the type; all types look alike. `[!note]-` starts folded, `[!note]+`
open. The text of a callout is formatted line by line: no lists, code blocks or callouts
inside one.

## Math

`$E = mc^2$` in a line, and a block between two lines of `$$`. LaTeX notation.

## Diagrams

A `mermaid` code block is drawn **only if it is a flowchart** (`graph` or `flowchart`, in
the directions `TD`, `TB`, `BT`, `LR`, `RL`). Sequence, class, state, Gantt and other
diagram types are shown as their code, not drawn: do not use them.

```mermaid
flowchart LR
    A[Idea] --> B{Worth it?}
    B -->|yes| C[Write it down]
    B -.->|no| D((Drop))
```

Edges: `-->`, `---`, `-.->`, `-.-`, `==>`, `===`; chains like `A --> B --> C`; a label as
`-->|text|`.
