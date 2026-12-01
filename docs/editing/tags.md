# Tags

Tags group notes by topic without putting them into folders.

## Add a tag

In the text, write `#` and a name, at the start of a line or after a space:

```md
Two quiet days by the water. #travel
```

Or list tags in the `tags` [property](properties.md), without the `#`:

```yaml
---
tags:
  - travel
  - hiking
---
```

## What a tag can be made of

Letters, digits, `_`, `-` and `/`. A tag needs at least one character that is no digit: `#2026`
is not a tag, `#y2026` is. There are no spaces in a tag.

`#travel/lake` is a tag with a slash in its name. Tags are listed flat, not as a tree.

Tags in code blocks are not tags. Upper and lower case make no difference in the list of tags.

## Find notes by tag

![The Tags view of the right sidebar](../images/tags.png)

- The **Tags** view of the right sidebar lists every tag of the vault with the number of notes
  that have it. Click a tag to search for it.
- Click a tag in a note, or a tag chip in the properties, to search for it.
- Type `#tag` into the [search](../features/search.md).

Search looks for the text `#tag`, so it finds tags written in the text. A tag that is only in
the `tags` property, where it has no `#`, is found by searching for the bare name.

In a [base](../bases/filters.md), `file.hasTag("travel")` finds both kinds.
