# Basic formatting syntax

Notes are written in Markdown. This page lists the syntax Notes Vault formats.

Notes Vault reads a note line by line: **each line is a paragraph of its own**, and an empty
line is space between paragraphs. A paragraph is therefore written on one line; the window wraps
it.

## Headings

One to six `#` and a space at the start of the line.

```md
# Heading 1
## Heading 2
###### Heading 6
```

## Bold, italics and more

| Style | Syntax | Example |
| --- | --- | --- |
| Bold | `** **` or `__ __` | `**bold**` |
| Italics | `* *` or `_ _` | `*italic*` |
| Strikethrough | `~~ ~~` | `~~gone~~` |
| Highlight | `== ==` | `==important==` |
| Inline code | `` ` ` `` | `` `code` `` |

Styles are not combined: the text inside bold is shown as plain bold text, so a link inside
`**…**` is not a link, and `***text***` is not bold italics.

## Lists

```md
- Bullet (also * or +)
    - Indented with a tab or four spaces
1. Numbered
2. The number is shown as written
```

`Enter` continues a list, `Tab` and `Shift+Tab` indent and outdent a line. See
[Editing aids](editing-aids.md#lists-and-lines).

## Task lists

```md
- [ ] Open task
- [x] Done task
```

Click a checkbox to tick it, also in the Reading view. Any character other than a space between
the brackets counts as done.

![A note with tasks](../images/tasks.png)

## Quotes

```md
> A quoted line.
```

A quote that starts with `> [!note]` is a [callout](callouts.md).

## Code blocks

````md
```js
let x = 1;
```
````

Code is shown in a monospace font on a tinted background with the name of the language. The
code is not coloured by language. Three languages are special: `mermaid` and `math`
([Advanced formatting syntax](advanced-formatting-syntax.md)) and `base`
([Bases](../bases/introduction.md)).

## Horizontal rule

A line that is exactly `---`, `***` or `___`.

## Links

```md
[[Note]]                    internal link
[[Note|shown text]]         with other text
[[Note#Heading]]            to a heading
[Notes Vault](https://git.rfc1437.de/hugo/NotesVault)   web link
```

See [Internal links](../linking/internal-links.md). A web link opens in the browser, or in a
[web viewer](../features/web-viewer.md) tab if you set that. A web address without `[ ]( )`
around it stays plain text.

## Pictures and other files

```md
![[Photo.png]]
![[Photo.png|300]]
![Alt text](Photos/Photo.png)
```

See [Embed files](../linking/embed-files.md).

## Tags

`#tag` after a space or at the start of a line. See [Tags](tags.md).

## Not formatted

- HTML is shown as text.
- A backslash does not escape Markdown characters (only `\|` in [tables](advanced-formatting-syntax.md#tables)).
- Code blocks made by indenting (a block is fenced with backticks or with `~~~`).
- Quotes inside quotes, and numbered lists written `1)`.
