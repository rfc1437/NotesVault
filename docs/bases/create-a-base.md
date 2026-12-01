# Create a base

## Create a base file

Select **Create new base** in the ribbon, run **Bases: Create new base**, or right-click a
folder and choose **New base**.

The new file `Untitled.base` has one table view that lists every file of the vault with its
name and the time it was last changed. From there:

1. **Filter** the files: select **Filter** in the toolbar and add a condition, for example
   *has tag* `book`. See [Filters](filters.md).
2. **Choose the columns:** select **Properties** and tick the properties to show.
3. **Sort and group** with the buttons of those names.
4. **Add views** from the view button at the left of the toolbar. See [Views](views.md).

Every change is written to the `.base` file.

## The toolbar

![The toolbar of a base above a table](../images/base-table.png)

| Button | Does |
| --- | --- |
| View name | Switch views, **+ Add view**, **View settings** (name, layout and its options), **Delete view** |
| **N results** | A limit for the number of results, **Copy to clipboard** (as a Markdown table), **Export CSV** |
| Sort | Add, reverse and remove sorts |
| Group | Group by a property, order of the groups |
| Filter | The filters of all views and of this view |
| Properties | Show, hide and order columns; **+ Add formula** |
| Search | Narrow the rows by text for the moment; not saved |
| **+** | Create a new note in the folder of the base |

## Add a base to a note

Run **Bases: Insert new base**, or type `/base` in the note. This inserts a `base` code block
with a table to start from:

````md
```base
filters:
  and:
    - file.hasTag("book")
    - status != "done"
views:
  - type: table
    name: Up next
    order:
      - file.name
      - author
      - status
```
````

Change such a base by editing its text; see [Bases syntax](bases-syntax.md).

## Embed a base

Show a base file inside a note with an [embed](../linking/embed-files.md):

```md
![[Library.base]]
![[Library.base#Gallery]]
```

The second form shows the view named *Gallery*.

![A base in a note](../images/base-embedded.png)

A base inside a note, as a code block or as an embed, is for looking: you can switch views,
open notes, fold groups, copy or export the results and move the map. Sorting, filtering and
editing cells are done in the tab of the base file.

In a base inside a note, `this` stands for that note; see
[Formulas and functions](functions.md#this).
