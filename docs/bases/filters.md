# Filters

Filters decide which files of the vault a base shows. Without a filter a base lists every file.

A base has two places for filters:

- **All views**: what the whole base is about, for example *notes with the tag book*.
- **This view**: narrows one view further, for example *not finished yet*.

A file must pass both.

## Build a filter

Select **Filter** in the toolbar of the base.

1. Select **+ Add filter**.
2. Choose the **property**, the **operator** and type the **value**.

| Operator | True when |
| --- | --- |
| is / is not | the property equals the value / does not |
| contains / does not contain | the text or list contains the value / does not |
| starts with / ends with | the text starts / ends with the value |
| is empty / is not empty | the property has no value / has one |
| `>` `<` `≥` `≤` | the number or date compares that way |
| has tag | the note has the tag (in its text or its `tags` property; nested tags count) |
| is in folder | the file is in the folder or one of its subfolders |

A value is taken as text unless it is a number, `true`, `false` or a function such as
`today()` or `date("2026-01-01")`.

## Combine filters

The selector at the top of a group says how its filters combine:

| Choice | The file passes when |
| --- | --- |
| All the following are true | every filter holds |
| Any of the following are true | at least one holds |
| None of the following are true | none holds |

**+ Add filter group** puts a group inside a group, for conditions such as *tag book and
(status reading or status to read)*.

## Filters as formulas

**Formula…** adds a filter written as an expression, for everything the list of operators does
not cover:

```
file.mtime > now() - "7d"
rating >= 4 && !status.isEmpty()
file.hasLink(this)
```

See [Formulas and functions](functions.md). A filter the editor cannot show as property,
operator and value is shown as its formula.

## In the file

```yaml
filters:
  and:
    - file.hasTag("book")
    - or:
        - status == "reading"
        - status == "to read"
```

See [Bases syntax](bases-syntax.md#filters).
