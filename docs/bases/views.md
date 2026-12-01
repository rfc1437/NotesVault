# Views

A view is one way of showing the files of a base. A base can have several views, each with its
own columns, sorting, grouping and filters.

- **Add a view:** select the view name in the toolbar, then **+ Add view** and a layout.
- **Change a view:** view name → **View settings**: its name, its layout and the options of
  that layout.
- **Delete a view:** view name → **Delete view**.

Common to all layouts:

- Dates are shown as `Jan 5, 2025`, checkboxes as Yes/No, lists as chips. Links open their note
  on a click.
- **Sort** by one or more properties. Empty values come last.
- **Group** by a property (table, cards, list): each group has a heading with its name and the
  number of rows, and can be folded. A note with a list in that property appears in each of its
  groups. Notes without a value are in the group **None**.
- A **limit** (in the **N results** menu) shows only the first rows after sorting.

## Table

![A table view](../images/base-table.png)

Rows are files, columns are properties.

- **Open a note:** click its name. `Ctrl`-click opens it in a new tab.
- **Sort:** click a column heading; click again to reverse.
- **Column menu** (right-click the heading): Sort A → Z, Sort Z → A, **Summarize…**, **Hide
  column**.
- **Column width:** drag the edge of a heading. Widths are not saved.
- **Row height:** Short, Medium, Tall or Extra tall, in the view settings.

### Edit cells

Double-click a cell, or press `Enter` on it, to edit the property of that note. A checkbox is
ticked with a click. Emptying a cell removes the property from the note.

Cells that can be edited are those of note properties. File properties (`file.name` …) and
formulas are computed and cannot be edited.

### Summaries

**Summarize…** in the column menu puts a figure for the column at the bottom of the table, or
of each group:

Average, Min, Max, Sum, Range, Median, Stddev, Earliest, Latest, Checked, Unchecked, Empty,
Filled, Unique.

**+ Add summary…** defines one of your own with a [formula](functions.md) over `values`, the
list of the column's values.

### Keys

| Keys | Action |
| --- | --- |
| Arrow keys | Move the selection |
| `Shift` + arrow keys, `Shift`-click | Extend the selection |
| `Tab` / `Shift+Tab` | Next / previous cell |
| `Home` / `End` | First / last column |
| `Page Up` / `Page Down` | Ten rows up / down |
| `Enter` | Edit the cell, tick a checkbox, or open the note |
| `Backspace`, `Delete` | Remove the properties in the selection |
| `Ctrl+A` | Select the whole table (or group) |
| `Shift+Space` / `Ctrl+Space` | Select the row / the column |
| `Ctrl+C` | Copy the selection as tab-separated text |
| `Ctrl+V` | Paste tab-separated text, starting at the selected cell |
| `Ctrl+Z` / `Ctrl+Shift+Z` | Undo / redo changes to cells |
| `Esc` | Clear the selection |

Copy and paste work with spreadsheets.

## Cards

![A cards view](../images/base-cards.png)

A grid of cards, each with the name of the note and its properties, and optionally a picture on
top.

| Setting | Does |
| --- | --- |
| Image property | The property with the picture: a link to a picture of the vault, a web address, or a colour such as `#c2410c` |
| Card size | Width of the cards |
| Image fit | Fill the space (cover) or show the whole picture (contain) |
| Image aspect ratio | Height of the picture relative to its width |

Click a card to open its note.

## List

![A list view](../images/base-list.png)

One entry per note: the first property is the entry, the others follow it.

| Setting | Does |
| --- | --- |
| Markers | Bullets, numbers or none |
| Indent properties | Show the other properties as indented lines with their names, instead of on one line |
| Separator | The text between properties on one line |

## Kanban

![A kanban view](../images/base-kanban.png)

A board with one column for each value of the property the view is **grouped by**, for example
`status`. A kanban view needs a group.

- **Drag a card** to another column to give the note that value. Dropping it on **None** removes
  the property.
- **+** at the top of a column creates a note with that value.
- Cards show the same properties and picture as in a cards view.

## Map

![A map view](../images/base-map.png)

Notes as pins on a map.

| Setting | Does |
| --- | --- |
| Coordinates | The property with the place: a list `[47.63, 9.37]` or the text `"47.63, 9.37"`, latitude first |
| Marker color | A property with the colour of the pin: `red`, `orange`, `yellow`, `green`, `blue`, `purple`, `pink`, `black`, `white` or `#rrggbb` |
| Center, default zoom | Where the map opens; without them it shows all pins |
| Map height | The height of the map when the base is shown in a note |

Drag to move the map, scroll or pinch to zoom. Move the pointer over a pin to see the note and
its properties; click the pin to open the note.

The pictures of the map are loaded from the internet (by default the grey Esri base map). Notes
without coordinates have no pin.
