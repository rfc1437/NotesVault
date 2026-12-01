# Advanced formatting syntax

![A note with math, a diagram, nested lists and footnotes](../images/math-and-diagram.png)

## Tables

```md
| Idea   | Status          |
| ------ | --------------- |
| Garden | **in progress** |
| Lake   | planned         |
```

- Every row starts with `|`. The `|` at the end is optional.
- The first row is the header.
- Cells can hold bold text, code, links and tags.
- Write `\|` for a `|` inside a cell, also inside a link: `[[Note\|shown text]]`.
- Columns are not aligned by `:---:`; the colons are ignored.

**Insert → Table** and the `/table` slash command insert a table to start from.

## Math

Inline math goes between single dollar signs, a block between double ones or in a `math` code
block:

```md
Energy and mass: $E = mc^2$

$$
\int_0^\infty e^{-x} dx = 1
$$
```

Math is shown as readable text with Unicode symbols, not typeset: `\alpha` becomes α, `x^2`
becomes x², `\frac{a}{b}` becomes a⁄b, `\sqrt{x}` becomes √x.

| Understood | Examples |
| --- | --- |
| Greek letters | `\alpha` `\Omega` `\varphi` |
| Operators | `\sum` `\prod` `\int` `\partial` `\nabla` `\infty` |
| Relations | `\leq` `\geq` `\neq` `\approx` `\equiv` `\pm` `\times` `\cdot` |
| Arrows | `\to` `\Rightarrow` `\leftrightarrow` `\mapsto` |
| Sets and logic | `\in` `\subset` `\cup` `\cap` `\forall` `\exists` `\mathbb{R}` |
| Structure | `^` and `_`, `\frac`, `\sqrt`, `\text{}`, `\mathrm{}`, `\mathbf{}` |
| Functions | `\sin` `\cos` `\log` `\lim` `\max` … |

Matrices and other `\begin…\end` environments, accents such as `\hat` and `\vec`, and
`\sqrt[n]` are not laid out. A command that is not known is shown by its name.

## Diagrams

A `mermaid` code block with a flowchart is drawn as a diagram:

````md
```mermaid
graph LR
  A[Idea] --> B{Worth it?}
  B -->|yes| C(Draft)
  B -.->|no| D[Archive]
  C --> E((Done))
```
````

| Part | Supported |
| --- | --- |
| Diagram type | `graph` or `flowchart` |
| Direction | `TD` / `TB`, `BT`, `LR`, `RL` |
| Nodes | `A[box]`, `A(rounded)`, `A([rounded])`, `A{diamond}`, `A((circle))`, `A>flag]` |
| Edges | `-->`, `---`, `-.->`, `-.-`, `==>`, `===`, chains `A --> B --> C` |
| Edge labels | `-->\|text\|` |

Subgraphs and styles (`subgraph`, `style`, `classDef` …) are skipped; their nodes are still
drawn. Other diagram types (sequence, gantt, pie …) are shown as a code block.

## Footnotes

```md
Gauss found this as a schoolboy.[^1] An inline one.^[Written right here.]

[^1]: The text of the footnote, on one line.
```

A reference is shown as a small raised number; hover over it to read the footnote.
**Insert → Footnote** adds the next free number at the cursor and its line at the end of the
note.

## Comments

```md
Shown %%but this is hidden%% in the formatted views.
```

`Ctrl+/` wraps the selection in `%% %%`. A comment starts and ends on the same line.

## Block identifiers

Give a line a name to [link](../linking/internal-links.md#link-to-a-block-in-a-note) or
[embed](../linking/embed-files.md) just that line:

```md
Light as a wave ^wave
```

The name is made of letters, digits and `-`. It is hidden in the formatted views. On a line of
its own, `^name` names the paragraph above it.
