# Editing aids

## Link suggestions

Type `[[` and a list suggests notes, [aliases](../linking/aliases.md) and attachments that match
what you type next.

- `↑` `↓` choose, `Enter` or `Tab` inserts, `Esc` closes the list.
- After `[[Note#` the list shows the headings of that note.
- The closing `]]` is added for you.

## Slash commands

Type `/` at the start of a line or after a space, then part of a name. `Enter` puts the chosen
piece in place of what you typed.

| Command | Inserts |
| --- | --- |
| Heading 1, Heading 2, Heading 3 | `#`, `##`, `###` at the start of the line |
| Bullet list, Numbered list, Task | `- `, `1. `, `- [ ] ` |
| Quote, Callout | `> `, `> [!note] ` |
| Code block, Math block | a fenced block, a `$$` block |
| Table | a table with two columns |
| Divider | `---` |
| Mermaid diagram | a `mermaid` block with a small flowchart |
| Footnote | `[^1]` |
| Internal link, Embed file | `[[]]`, `![[]]` |
| Bold, Italic, Highlight | the markers with the cursor between them |
| Base | a `base` block with a new [base](../bases/introduction.md) |
| Today's date, Current time | `2026-12-01`, `14:30` |

## Lists and lines

- `Enter` continues a list, a numbered list (counting up), a task list or a quote. `Enter` on
  an empty item ends it, or moves an indented item out one level.
- `Tab` / `Shift+Tab` indent and outdent a list line.
- `Ctrl+Shift+K` deletes the current line.
- Cut and copy without a selection take the whole line.

## Format menu

| Command | Does |
| --- | --- |
| Heading 1 – 6, Body | Make the selected lines headings; **Body** removes the marker |
| Bold `Ctrl+B`, Italics `Ctrl+I`, Code, Highlight, Strikethrough, Math, Comment `Ctrl+/` | Wrap the selection; without one, insert the markers with the cursor between them |

Wrapping a selection of several lines wraps each line and leaves heading, list and quote
markers outside. The right-click menu of the editor also has **Clear formatting**, which removes
bold, italics, strikethrough, highlight and code markers from the selection.

## Insert menu

Link, Markdown Link (`Ctrl+K`), Callout, Quote, Code Block, Math Block, Table, Footnote, Bullet
List, Numbered List, Task List (`Ctrl+L`) and **Insert Attachment…**, which copies a file into
the vault and embeds it. The list commands apply to all selected lines; choosing the same one
again removes the marker.

When no line is being edited, an insertion goes to the end of the note.

## Substitutions

Off by default; switch them on in **Edit → Substitutions** or
[Settings → Editor](../user-interface/settings.md#editor).

| Substitution | Does |
| --- | --- |
| Smart Quotes | `"` → “ ”, `'` → ‘ ’ |
| Smart Dashes | `--` → — |
| Text Replacement | `(c)` → ©, `(r)` → ®, `(tm)` → ™, `->` → →, `<-` → ←, `...` → … |

They leave code, code blocks and properties alone.

## Speech

**Edit → Speech → Start Speaking** reads the selection, or the note without its properties,
with the voice of the system. **Stop Speaking** ends it.
