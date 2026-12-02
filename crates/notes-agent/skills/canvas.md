# Canvases

A canvas is a board of cards connected by arrows: text, notes and pictures of the vault, web
pages, groups. It is a `.canvas` file in the open JSON Canvas format, the one Obsidian uses.

## The file

```json
{
  "nodes": [
    {"id": "a1", "type": "text", "text": "An **idea**", "x": 0, "y": 0, "width": 260, "height": 120},
    {"id": "b2", "type": "file", "file": "Projects/Plan.md", "x": 340, "y": 0, "width": 400, "height": 300, "color": "4"},
    {"id": "c3", "type": "link", "url": "https://example.com", "x": 0, "y": 200, "width": 260, "height": 120},
    {"id": "d4", "type": "group", "label": "Later", "x": -20, "y": 180, "width": 300, "height": 160}
  ],
  "edges": [
    {"id": "e1", "fromNode": "a1", "fromSide": "right", "toNode": "b2", "toSide": "left", "label": "leads to"}
  ]
}
```

- A card has `id`, `type`, a place (`x`, `y`: its top left corner, `y` grows downwards) and a
  size (`width`, `height`). `color` is `"1"` to `"6"` (red, orange, yellow, green, cyan,
  purple) or `"#rrggbb"`.
- The text of a text card is Markdown. A file card names a file by its path in the vault.
- An arrow goes from `fromNode` to `toNode`; the sides are `top`, `right`, `bottom`, `left`.
- Whatever else the file holds is kept when the app saves it.

## Working with canvases from Python

Use these rather than writing the JSON with `edit`: they give the ids, find a free place,
and keep what the file holds besides. Load the skill `vault-python` for how `run_python`
works.

| Function | What it does |
| --- | --- |
| `vault.canvas(path)` | the canvas as its file holds it: `{"nodes": [...], "edges": [...]}` |
| `vault.create_canvas(path)` | a new empty canvas; the path ends in `.canvas` |
| `vault.canvas_add(path, text=None, file=None, url=None, label=None, x=None, y=None, width=None, height=None, color=None)` | adds a card and returns its id: a text card (`text`), a file of the vault (`file`), a web page (`url`), or a group (`label` alone). Without a place it stands under the cards that are there; without a size it has the usual one of its kind |
| `vault.canvas_connect(path, from_card, to_card, label=None, color=None)` | draws an arrow between two cards, named by their ids, and returns its id |

```python
import vault

board = vault.create_canvas("Projects/Overview.canvas")
plan = vault.canvas_add(board, file="Projects/Plan.md", x=0, y=0)
note = vault.canvas_add(board, text="Open questions", x=480, y=0)
vault.canvas_connect(board, plan, note, label="see")
```

In the app, groups and web cards are shown and can be moved, but are not made by hand; the
labels and colours of arrows are shown but not changed there.
