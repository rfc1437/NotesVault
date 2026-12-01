# Formulas and functions

Formulas compute a value for each row of a base. They are used in [filters](filters.md), as
formula properties (columns) and in summaries.

## Add a formula property

In the toolbar of a base, select **Properties → + Add formula**, give it a name and type the
expression. It becomes a column, `formula.name`.

```
if(rating, (pages / rating).toFixed(0), "")
```

To change or remove a formula later, edit the `formulas` section of the
[base file](bases-syntax.md).

## Values

| Kind | Written as |
| --- | --- |
| Number | `12`, `3.5` |
| Text | `"text"` or `'text'` |
| Yes / no | `true`, `false` |
| Nothing | `null` |
| List | `[1, 2, 3]` |
| Property of the note | `author`, `note.author`, `note["due-date"]` |
| File property | `file.name` |
| Another formula | `formula.name` |

Properties of a note get their kind from how they are written in the note: a number, `true` /
`false`, a date (`2026-10-09`, `2026-10-09T14:30`), a link (`[[Note]]`), a list, or text.

## Operators

| Operator | Meaning |
| --- | --- |
| `+` `-` `*` `/` `%` | Arithmetic. `+` also joins text and lists. |
| `==` `!=` | Equal, not equal. An empty value equals `null`. |
| `<` `>` `<=` `>=` | Compare numbers, text and dates |
| `&&` `\|\|` `!` | And, or, not |
| `( )` | Grouping |
| `list[0]`, `list[-1]` | An item of a list, counted from the start or the end |

## Dates and durations

`date + "1d"` and `date - "2 weeks"` shift a date; `date - date` gives a duration.

A duration is text made of a number and a unit: `y` year, `M` month, `w` week, `d` day,
`h` hour, `m` minute, `s` second, or the words (`"2 weeks"`, `"1h 30m"`).

```
file.mtime > now() - "7d"
(today() - finished).toString()
```

## File properties

| Property | Value |
| --- | --- |
| `file.name` | Name with extension |
| `file.basename` | Name without extension |
| `file.path` | Path in the vault |
| `file.folder` | Folder |
| `file.ext` | Extension |
| `file.size` | Size in bytes |
| `file.ctime`, `file.mtime` | Created, last changed |
| `file.tags` | Tags of the note |
| `file.links`, `file.embeds` | Links and embeds in the note |
| `file.backlinks` | Notes that link to it |
| `file.properties` | All properties of the note |

## this

`this` is the file the base is shown in: the base file itself in its own tab, or the note that
holds or embeds the base. It makes a base depend on where it is shown:

```
file.hasLink(this)          notes that link to this note
file.inFolder(this.folder)  files in the same folder
```

Use the file properties on it (`this.name`, `this.folder`); the properties of the note are in
`this.properties`.

## Functions

### General

| Function | Gives |
| --- | --- |
| `if(condition, then, else)` | One of two values |
| `now()`, `today()` | The current date and time, today's date |
| `date(text)` | A date from text |
| `duration(text)` | A duration from text |
| `number(value)` | A number |
| `list(value)` | A list (a single value becomes a list of one) |
| `link(target, text)` | A link |
| `file(path)` | The file with that path or name |
| `min(a, b, …)`, `max(a, b, …)` | The smallest, the largest number |

### Any value

`isEmpty()`, `isTruthy()`, `toString()`, `isType("number")`

### Text

| Function | Gives |
| --- | --- |
| `length` | Number of characters |
| `contains(t)`, `containsAll(…)`, `containsAny(…)` | Whether the text contains it |
| `startsWith(t)`, `endsWith(t)` | Whether it starts or ends with it |
| `lower()`, `upper()`, `title()` | Changed case |
| `trim()` | Without spaces at the ends |
| `replace(from, to)` | With every `from` replaced |
| `slice(start, end)` | A part |
| `split(separator)` | A list of parts |
| `repeat(n)`, `reverse()` | Repeated, reversed |

### Numbers

`abs()`, `ceil()`, `floor()`, `round(digits)`, `toFixed(digits)`

### Dates

| Function | Gives |
| --- | --- |
| `year`, `month`, `day`, `hour`, `minute`, `second` | A part of the date |
| `date()` | The date without the time |
| `time()` | The time as text |
| `format("YYYY-MM-DD")` | The date as text; also `YY`, `MMMM`, `MMM`, `M`, `D`, `dddd`, `ddd`, `HH`, `hh`, `mm`, `ss`, `A` |
| `relative()` | "3 days ago", "in 2 hours" |

### Lists

| Function | Gives |
| --- | --- |
| `length` | Number of items |
| `contains(x)`, `containsAll(…)`, `containsAny(…)` | Whether the list has them |
| `join(separator)` | Text |
| `sort()`, `reverse()`, `unique()`, `flat()` | A changed list |
| `slice(start, end)` | A part |
| `map(expression)` | Each item changed; the item is `value`, its place `index` |
| `filter(expression)` | The items for which the expression holds |
| `reduce(expression, start)` | One value; the running result is `acc` |
| `sum()`, `mean()`, `min()`, `max()` | Figures of a list of numbers |

```
file.tags.filter(value.startsWith("book")).length
```

### Files and links

| Function | Gives |
| --- | --- |
| `file.hasTag("a", "b")` | Whether the note has one of the tags |
| `file.inFolder("Books")` | Whether the file is in the folder or below it |
| `file.hasLink(other)` | Whether the note links to the file |
| `file.hasProperty("name")` | Whether the note has the property |
| `file.asLink(text)` | A link to the file |
| `link.asFile()`, `link.linksTo(file)` | The file of a link, whether it leads to a file |

## Not available

Compared with Obsidian: no regular expressions, no `{ }` objects, and `icon()`, `html()` and
`image()` have no effect of their own.
