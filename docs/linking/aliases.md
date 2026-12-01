# Aliases

An alias is another name for a note: an abbreviation, a nickname, the name in another language.

## Add an alias

Add the `aliases` [property](../editing/properties.md) to the note and enter the names:

```yaml
---
aliases:
  - Physics
---
```

![A note with an alias in its properties](../images/math-and-diagram.png)

## Use an alias

- **Link:** `[[Physics]]` leads to the note. A note that is really called `Physics` comes
  first; the alias is used when no note has that name.
- **Suggestions:** typing `[[` offers aliases along with note names.
- **Quick switcher:** an alias is listed as `Physics → Study notes`.

To show an alias in running text while linking by the real name, write
`[[Study notes|Physics]]`.

## Renames

A link written with an alias is left as it is when notes are renamed. Only when a rename would
make it lead somewhere else is it rewritten to the path of its note.
