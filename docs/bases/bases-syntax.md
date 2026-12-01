# Bases syntax

A base is a YAML document, in a `.base` file or in a `base` code block of a note. The format is
that of Obsidian Bases. You rarely need to write it by hand, since the toolbar of a base writes
it for you, but it is plain text you can read, edit and keep under version control.

## Example

```yaml
filters:
  and:
    - file.hasTag("book")
formulas:
  pages_per_star: 'if(rating, (pages / rating).toFixed(0), "")'
properties:
  author:
    displayName: Author
  formula.pages_per_star:
    displayName: Pages per star
summaries:
  Long: values.filter(value > 400).length
views:
  - type: table
    name: All books
    order:
      - file.name
      - author
      - status
      - rating
      - pages
    sort:
      - property: rating
        direction: DESC
    summaries:
      pages: Sum
      rating: Average
  - type: kanban
    name: By status
    groupBy:
      property: note.status
      direction: ASC
    order:
      - file.name
      - author
  - type: cards
    name: Gallery
    image: note.cover
    imageAspectRatio: 0.6
    order:
      - file.name
      - author
```

## Sections

| Key | Holds |
| --- | --- |
| `filters` | The filter of all views |
| `formulas` | Formula properties, as `name: expression` |
| `properties` | Settings of properties; `displayName` is the heading shown for a column |
| `summaries` | Your own summaries, as `Name: expression` over the list `values` |
| `views` | The list of views |

## Filters

A filter is either an expression, written as text, or one of `and`, `or`, `not` with a list of
filters below it. They nest freely. `not` holds when none of its filters holds.

```yaml
filters:
  or:
    - file.inFolder("Books")
    - and:
        - file.hasTag("book")
        - not:
            - status == "abandoned"
```

## Properties

| Written as | Means |
| --- | --- |
| `author` or `note.author` | the property `author` of the note |
| `file.name` | a [file property](functions.md#file-properties) |
| `formula.pages_per_star` | the formula of that name |

A property name that would read as an expression, such as `due-date` (due minus date), is
written `note["due-date"]` in formulas.

## Views

Keys of every view:

| Key | Value |
| --- | --- |
| `type` | `table`, `cards`, `list`, `kanban` or `map` |
| `name` | The name of the view |
| `filters` | A filter of this view, in addition to the one of the base |
| `order` | The properties shown, in order |
| `sort` | A list of `property` and `direction` (`ASC` or `DESC`) |
| `groupBy` | A property, or `property` and `direction` |
| `groupOrder` | Names of groups to show first, in this order |
| `limit` | The largest number of rows |
| `summaries` | `property: Summary name` |

Keys of one layout:

| Layout | Key | Value |
| --- | --- | --- |
| table | `rowHeight` | `short`, `medium`, `tall`, `extra` |
| cards, kanban | `image` | The property with the picture |
| cards | `cardSize` | Width of a card, default 220 |
| cards | `imageFit` | `cover` or `contain` |
| cards | `imageAspectRatio` | Height ÷ width of the picture, default 1 |
| list | `markers` | `bullet`, `number`, `none` |
| list | `indentProperties` | `true` or `false` |
| list | `separator` | Text between properties, default `,` |
| map | `coordinates` | The property with latitude and longitude |
| map | `markerColor` | The property with the colour of the pin |
| map | `center` | `"latitude, longitude"` |
| map | `defaultZoom`, `minZoom`, `maxZoom` | Zoom levels |
| map | `mapHeight` | Height in a note, default 400 |
| map | `mapTiles` | Address of the map pictures, with `{z}`, `{x}`, `{y}` |

See [Views](views.md) for what the layouts do.

## What is kept, and errors

- Keys Notes Vault does not know are kept when it saves the base, so settings of Obsidian that
  have no meaning here survive. The file is written anew on a change: comments and the layout
  of the YAML are not kept.
- The width of columns is not saved.
- If the YAML cannot be read, the base says *This base could not be read* and nothing is
  changed. A filter or formula with a mistake is reported above the view.
