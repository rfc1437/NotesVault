# Properties

Properties are structured data about a note: a date, a status, tags, a number. They are kept at
the very top of the file as YAML between two `---` lines (the front matter):

```yaml
---
title: Weekend at the lake – October 2026
start: 2026-10-09
tags:
  - travel
  - hiking
status: planned
booked: false
people: 2
---
```

In Live Preview and the Reading view they are shown as an editor:

![The properties of a note](../images/properties.png)

## Add a property

1. Select **+ Add property** below the properties, run **Add file property** from the command
   palette, or choose it in More options (⋯).
2. Type the name and press `Enter`.
3. Fill in the value.

A note without properties gets its front matter with the first one.

## Property types

Click the icon in front of a property to give it another type.

| Type | Written in the file as | Edited with |
| --- | --- | --- |
| Text | anything else, also every quoted value | a text field |
| List | a YAML list | chips, **Add item** |
| Tags | the property `tags` | chips, **Add tag** |
| Number | an unquoted number | a text field |
| Checkbox | `true` or `false` | a checkbox |
| Date | `2026-10-09` | a calendar |
| Date & time | `2026-10-09T14:30` | a text field |

The type is read from the value in the file; there is no separate list of types. Changing the
type converts the value where it can: a value that is no date becomes today, one that is no
number becomes `0`.

## Properties with a meaning

| Property | Meaning |
| --- | --- |
| `tags` | The [tags](tags.md) of the note. Click a tag to search for it. |
| `aliases` | Other names for the note. See [Aliases](../linking/aliases.md). |
| `cssclasses` | Kept as a list; it has no effect in Notes Vault. |

## Remove a property

Click the icon in front of the property and choose **Remove property**. Removing the last one
removes the front matter.

## What is kept as it is

The editor changes only the property you edit. Every other line of the front matter keeps its
exact spelling, quotes, comments and blank lines.

Values the editor does not understand, such as nested maps, are shown but not editable, and
stay untouched. If the front matter is not valid YAML, the editor says so and leaves it alone;
correct it in [Source mode](views-and-editing-mode.md#source-mode), which shows the front matter
as text.

Properties are what [Bases](../bases/introduction.md) show as columns.
