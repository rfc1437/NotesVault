# Bases

A base shows notes of the vault as a table, cards, a list, a kanban board or a map, chosen
by a filter over their properties. It is a YAML document in a `.base` file, or in a `base`
code block of a note, in the format of Obsidian Bases. Embed one in a note with
`![[Library.base]]` or one view with `![[Library.base#View name]]`.

## The file

```yaml
filters:
  and:
    - file.hasTag("book")
formulas:
  pages_per_star: 'if(rating, (pages / rating).toFixed(0), "")'
properties:
  author:
    displayName: Author
views:
  - type: table
    name: All books
    order: [file.name, author, status, rating]
    sort:
      - property: rating
        direction: DESC
  - type: kanban
    name: By status
    groupBy:
      property: note.status
      direction: ASC
```

| Key | Holds |
| --- | --- |
| `filters` | the filter of all views |
| `formulas` | formula properties, as `name: expression`; the column is `formula.name` |
| `properties` | settings of properties; `displayName` is the heading of a column |
| `summaries` | summaries of your own, as `Name: expression` over the list `values` |
| `views` | the list of views |

A view has `type` (`table`, `cards`, `list`, `kanban`, `map`), `name`, and optionally
`filters`, `order` (the properties shown), `sort` (a list of `property` and `direction`,
`ASC` or `DESC`), `groupBy`, `limit`, `summaries`.

## Filters and properties

A filter is an expression written as text, or one of `and`, `or`, `not` with a list of
filters under it; they nest.

| Written as | Means |
| --- | --- |
| `status` or `note.status` | the property `status` of the note |
| `note["due-date"]` | a property whose name would read as an expression |
| `file.name`, `file.mtime`, `file.path` | a property of the file |
| `formula.total` | the formula of that name |
| `file.hasTag("book")`, `file.inFolder("Books")` | has the tag (nested tags count); is in the folder or below it |
| `status == "open"`, `rating >= 4`, `due < "2027-01-01"` | comparisons; an empty value equals `null` |

## Working with bases from Python

Do not write the YAML of a base by hand with `edit` where a function does it: these keep
what the file holds besides, and refuse a filter or formula that cannot be read. Load the
skill `vault-python` for how `run_python` works.

| Function | What it does |
| --- | --- |
| `vault.base(path, view=None)` | the rows of a view as the app shows them: `{"view", "columns", "labels", "rows", "groups", "total", "errors"}`; a row is `{column: value}` with the path of its file as `"file.path"` |
| `vault.query(text, view=None)` | the same for a base given as YAML text that is no file: `vault.query('filters: status == "open"')`. The way to ask "which notes have …" without making a file |
| `vault.base_markdown(path, view=None)`, `vault.base_csv(path, view=None)` | the rows as a Markdown table, as CSV |
| `vault.base_views(path)` | the views, each as its file writes it |
| `vault.create_base(path)` | a new base with one table; the path ends in `.base` |
| `vault.add_view(path, name, type="table", options=None)` | adds a view |
| `vault.set_view(path, view, options)` | sets options of a view under the names the file uses; `None` removes one |
| `vault.remove_view(path, view)` | removes a view |
| `vault.set_base_filter(path, filter)` | the filter of the base: an expression, or `{"and": [...]}`, `{"or": [...]}`, `{"not": [...]}`; `None` removes it |
| `vault.set_formula(path, name, formula)` | sets a formula; `None` removes it |

A view is named by its name or by its place (0 is the first); without one, the first view
is meant.
