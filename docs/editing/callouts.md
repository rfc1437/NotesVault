# Callouts

A callout is a quote that stands out as a box with a title.

![A callout and a table in a note](../images/callout-and-table.png)

```md
> [!tip] Remember
> Write good ideas down right away.
```

The first line has the type in `[! ]` and, after it, the title. The lines that follow, each
starting with `>`, are the text.

Without a title the type is shown as the title:

```md
> [!note]
> Text of the note.
```

## Foldable callouts

A `-` after the type starts the callout folded, a `+` starts it open. Click the arrow next to
the title to fold or unfold it.

```md
> [!question]- Spoiler
> Both, depending on the experiment.
```

## Insert a callout

**Insert → Callout**, or type `/callout`.

## Limits

- All types look alike: any word is accepted as the type, and none has a colour or icon of its
  own.
- The text of a callout is formatted line by line (bold, links, tags …). Lists, code blocks and
  callouts inside a callout are not formatted as such.
