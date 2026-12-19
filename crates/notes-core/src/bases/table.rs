//! A view of a base as text: the rows `run` computes (filtered, sorted, grouped, limited,
//! with their formulas and summaries), each cell as the text the window's views show in it
//! (`fmt_value`) and the file it leads to. For a frontend that draws no cells of its own
//! (the terminal), and for what the window exports (Markdown, CSV). And what the layouts
//! that are no table show beside the cells: the cover of a card, the column of a kanban a
//! card is in and what moving it to another does to its note, the line of a list.
use super::expr::{Index, Value, display};
use super::shown::Out;
use super::{Base, Results, View, note_key, run};
use std::path::PathBuf;

/// What a card shows above its text, of the property its view names as `image`.
#[derive(Clone, Debug, PartialEq)]
pub enum Cover {
    /// a color (`#rrggbb`), as red, green and blue
    Color([u8; 3]),
    /// a picture of the vault, by its path as the system has it
    File(PathBuf),
    /// a picture on the web
    Url(String),
    /// the property is nothing of these for this row: the place stays empty
    Blank,
}

/// The cover of the card of a row (of the index) in `view`: an attachment that is linked or
/// named, a web address, or a color. `None` where the view shows no covers.
pub fn cover(base: &Base, view: &View, ix: &Index, row: usize) -> Option<Cover> {
    #[cfg(any(test, feature = "test-hooks"))]
    crate::test_hooks::bump(&crate::test_hooks::CARD_COVERS);
    let v = super::map::value_of(base, ix, row, view.image.as_ref()?);
    let text = display(ix, &v);
    if let Some(hex) = text
        .strip_prefix('#')
        .filter(|h| h.len() == 6 && h.bytes().all(|b| b.is_ascii_hexdigit()))
    {
        return Some(Cover::Color([0, 2, 4].map(|i| {
            u8::from_str_radix(&hex[i..i + 2], 16).unwrap_or_default()
        })));
    }
    let target = match &v {
        Value::Link(t, _) => ix.resolve(t),
        Value::Str(s) => ix.resolve(s),
        Value::List(l) => l.first().and_then(|x| {
            if let Value::Link(t, _) | Value::Str(t) = x {
                ix.resolve(t)
            } else {
                None
            }
        }),
        _ => None,
    };
    Some(
        match target.filter(|i| crate::md::is_image(&ix.rows[*i].path)) {
            Some(i) => Cover::File(ix.rows[i].rel.clone()),
            None if text.starts_with("http://") || text.starts_with("https://") => Cover::Url(text),
            None => Cover::Blank,
        },
    )
}

/// The property of a note the columns of a kanban are the values of: the one the view is
/// grouped by, where a note has it to set. None inside a note (`embedded`), where the board
/// is read only: no new cards, none moved.
pub fn column_key(view: &View, embedded: bool) -> Option<String> {
    note_key(&view.group.as_ref()?.0).filter(|_| !embedded)
}

/// A card (a row of the index) is moved to the column of the label `to` (empty: the column
/// without a value) of a kanban whose columns are the values of `key`: the change of its
/// note's property. None for what is no note.
pub fn card_move(ix: &Index, row: usize, key: &str, to: &str) -> Option<Out> {
    let r = ix.rows.get(row).filter(|r| r.ext == "md")?;
    Some(Out::SetProp(
        r.rel.clone(),
        key.to_string(),
        (!to.is_empty()).then(|| to.to_string()),
    ))
}

/// A new note for the column of the label `column` of such a kanban, in `folder`.
pub fn new_card(folder: &str, key: &str, column: &str) -> Out {
    Out::NewNote(format!("{folder}\u{1}{key}\u{1}{column}"))
}

/// What follows the item of a list on its line: the other properties that have a value,
/// with the view's `separator` between them.
pub fn list_rest(view: &View, rest: &[String]) -> String {
    let sep = view.opt("separator").unwrap_or_else(|| ",".into());
    rest.iter()
        .filter(|s| !s.is_empty())
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join(&format!("{} ", sep.trim_end()))
}

/// How a cell is shown.
#[derive(Clone, Debug, PartialEq)]
pub enum Look {
    Text,
    /// the name of the row's file (`file.name`): it opens the file
    Name,
    /// a link or a file of the vault (it opens it where it is there)
    Link,
    /// a web address
    Url,
    /// a checkbox of a note's property (the window ticks it there)
    Check(bool),
    /// the items of a list, each shown as its own value
    List(Vec<String>),
}

/// One cell: the text shown, how, and the file of the vault it leads to.
#[derive(Clone, Debug, PartialEq)]
pub struct Cell {
    pub text: String,
    pub look: Look,
    pub open: Option<PathBuf>,
}

/// One row: the file it is, its cells in the order of the columns.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub rel: PathBuf,
    pub cells: Vec<Cell>,
    /// what its card shows above the cells, where the view shows covers (`cover`)
    pub cover: Option<Cover>,
}

/// The rows of one group: its label where the view is grouped ("None" for the group
/// without a value, as the window names it), and the summary of each column that has one.
/// In a kanban it is one column.
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub label: Option<String>,
    /// the value its rows are grouped under, as a card moved here gets it (`card_move`):
    /// empty for the group without one
    pub value: String,
    pub rows: Vec<Row>,
    pub summaries: Vec<Option<String>>,
}

/// A view of a base, ready to be shown as text.
#[derive(Clone, Debug, PartialEq)]
pub struct Table {
    /// the names of the views, and the one shown
    pub views: Vec<String>,
    pub view: usize,
    /// its layout as the file names it (`table`, `cards`, `list`, `kanban`, `map`)
    pub kind: String,
    /// the property of a note the groups are the values of, where a card can be moved from
    /// one to another (`column_key`)
    pub column: Option<String>,
    /// the column headings (`head`)
    pub heads: Vec<String>,
    pub parts: Vec<Part>,
    pub total: usize,
    /// what cannot be read or failed, as the window lists it above the view
    pub errors: Vec<String>,
}

/// A value as the views show it in a cell: a date as `Jan 5, 2025` (with its time where it
/// has one), a checkbox's value as Yes or No, anything else as `display` writes it.
pub fn fmt_value(v: &Value, ix: &Index) -> String {
    match v {
        Value::Date(d, t) => {
            let date = d.date().strftime("%b %-d, %Y").to_string();
            if *t {
                format!("{date} {}", d.strftime("%H:%M"))
            } else {
                date
            }
        }
        Value::Bool(b) => {
            if *b {
                "Yes".into()
            } else {
                "No".into()
            }
        }
        _ => display(ix, v),
    }
}

/// The heading of the column `col` of `view`: its label, and an arrow where the view is
/// sorted by it first (↓ descending, ↑ ascending).
pub fn head(base: &Base, view: &View, col: &str) -> String {
    let sort = view.sort.first().filter(|(x, _)| x == col).map(|(_, d)| *d);
    format!(
        "{}{}",
        base.label(col),
        match sort {
            Some(true) => "  ↓",
            Some(false) => "  ↑",
            None => "",
        }
    )
}

/// A value as a cell shows it, as the window's table draws it (`value_ui`): links and files
/// by their names, leading to them; the items of a list each as such a value.
fn cell_of(v: &Value, ix: &Index) -> Cell {
    let cell = |text: String, look: Look, open: Option<PathBuf>| Cell { text, look, open };
    match v {
        Value::Link(t, _) => cell(
            display(ix, v),
            Look::Link,
            ix.resolve(t).map(|i| ix.rows[i].rel.clone()),
        ),
        Value::File(i) => cell(
            ix.rows[*i].basename.clone(),
            Look::Link,
            Some(ix.rows[*i].rel.clone()),
        ),
        Value::List(l) => {
            let items: Vec<String> = l.iter().map(|x| cell_of(x, ix).text).collect();
            cell(items.join(", "), Look::List(items), None)
        }
        Value::Str(s) if s.starts_with("http://") || s.starts_with("https://") => {
            cell(s.clone(), Look::Url, None)
        }
        _ => cell(fmt_value(v, ix), Look::Text, None),
    }
}

/// The view `vi` of `base` as text (`run`, for the note `this` it is embedded in, if any).
/// `embedded`: shown inside a note, where no property is ticked (the window shows Yes or No).
pub fn table(base: &Base, vi: usize, ix: &Index, this: Option<usize>, embedded: bool) -> Table {
    let vi = vi.min(base.views.len().saturating_sub(1));
    table_of(base, vi, ix, &run(base, vi, ix, this, ""), embedded)
}

/// The same of rows that were computed already: `res`, what `run` made of the view `vi` (for
/// a frontend that shows a search, or needs the rows as values beside their text).
pub fn table_of(base: &Base, vi: usize, ix: &Index, res: &Results, embedded: bool) -> Table {
    let vi = vi.min(base.views.len().saturating_sub(1));
    let view = base.views.get(vi).cloned().unwrap_or_default();
    let parts = res
        .groups
        .iter()
        .map(|g| Part {
            label: g.key.as_ref().map(|_| {
                if g.label.is_empty() {
                    "None".to_string()
                } else {
                    g.label.clone()
                }
            }),
            value: g.label.clone(),
            rows: g
                .rows
                .iter()
                .map(|o| {
                    let row = &ix.rows[o.row];
                    let cells = res
                        .cols
                        .iter()
                        .zip(&o.cells)
                        .map(|(c, v)| match v {
                            _ if c == "file.name" || c == "file.basename" => Cell {
                                text: row.basename.clone(),
                                look: Look::Name,
                                open: Some(row.rel.clone()),
                            },
                            Value::Bool(b)
                                if !embedded && row.ext == "md" && note_key(c).is_some() =>
                            {
                                Cell {
                                    text: fmt_value(v, ix),
                                    look: Look::Check(*b),
                                    open: None,
                                }
                            }
                            _ => cell_of(v, ix),
                        })
                        .collect();
                    Row {
                        rel: row.rel.clone(),
                        cells,
                        cover: cover(base, &view, ix, o.row),
                    }
                })
                .collect(),
            summaries: g.summaries.clone(),
        })
        .collect();
    Table {
        views: base.views.iter().map(|v| v.name.clone()).collect(),
        view: vi,
        kind: view.kind.clone(),
        column: column_key(&view, embedded),
        heads: res.cols.iter().map(|c| head(base, &view, c)).collect(),
        parts,
        total: res.total,
        errors: res.errors.clone(),
    }
}

/// The rows of a view as a Markdown table (the window's "Copy as Markdown table").
pub fn markdown_table(base: &Base, res: &Results, ix: &Index) -> String {
    let mut s = format!(
        "| {} |\n|{}|\n",
        res.cols
            .iter()
            .map(|c| base.label(c))
            .collect::<Vec<_>>()
            .join(" | "),
        res.cols
            .iter()
            .map(|_| " --- ")
            .collect::<Vec<_>>()
            .join("|")
    );
    for g in &res.groups {
        for r in &g.rows {
            let cells: Vec<String> = r
                .cells
                .iter()
                .enumerate()
                .map(|(i, v)| {
                    if res.cols[i] == "file.name" {
                        format!("[[{}]]", ix.rows[r.row].basename)
                    } else {
                        fmt_value(v, ix).replace('|', "\\|")
                    }
                })
                .collect();
            s.push_str(&format!("| {} |\n", cells.join(" | ")));
        }
    }
    s
}

/// The rows of a view as CSV (the window's "Export CSV").
pub fn csv(base: &Base, res: &Results, ix: &Index) -> String {
    let q = |s: String| {
        if s.contains([',', '"', '\n']) {
            format!("\"{}\"", s.replace('"', "\"\""))
        } else {
            s
        }
    };
    let mut s = res
        .cols
        .iter()
        .map(|c| q(base.label(c)))
        .collect::<Vec<_>>()
        .join(",")
        + "\n";
    for g in &res.groups {
        for r in &g.rows {
            let cells: Vec<String> = r
                .cells
                .iter()
                .enumerate()
                .map(|(i, v)| {
                    q(if res.cols[i] == "file.name" {
                        ix.rows[r.row].basename.clone()
                    } else {
                        display(ix, v)
                    })
                })
                .collect();
            s.push_str(&(cells.join(",") + "\n"));
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bases::expr::{self, Row as IxRow};

    fn row(n: &str, folder: &str, props: Vec<(&str, Value)>) -> IxRow {
        let path = if folder.is_empty() {
            format!("{n}.md")
        } else {
            format!("{folder}/{n}.md")
        };
        IxRow {
            rel: PathBuf::from(&path),
            path: path.clone(),
            name: format!("{n}.md"),
            basename: n.into(),
            folder: folder.into(),
            ext: "md".into(),
            props: props.into_iter().map(|(k, v)| (k.to_string(), v)).collect(),
            ..Default::default()
        }
    }

    /// A sample base: a filter, a sort, groups, a formula, a summary; each cell as the window
    /// shows it, and where it leads.
    #[test]
    fn a_view_becomes_rows_of_text() {
        let s = |t: &str| Value::Str(t.into());
        let ix = Index::new(vec![
            row(
                "Dune",
                "Books",
                vec![
                    ("status", s("done")),
                    ("pages", Value::Num(600.0)),
                    ("rating", Value::Num(5.0)),
                    ("read", Value::Bool(true)),
                    ("author", Value::Link("Herbert".into(), None)),
                    ("tags", Value::List(vec![s("sf"), s("classic")])),
                ],
            ),
            row(
                "Emma",
                "Books",
                vec![
                    ("status", s("open")),
                    ("pages", Value::Num(400.0)),
                    ("rating", Value::Num(4.0)),
                    ("read", Value::Bool(false)),
                ],
            ),
            row(
                "Ubik",
                "Books",
                vec![
                    ("status", s("done")),
                    ("pages", Value::Num(200.0)),
                    ("rating", Value::Num(2.0)),
                    ("url", s("https://example.org")),
                ],
            ),
            row("Herbert", "People", vec![]),
            row(
                "Notes",
                "",
                vec![("status", s("done")), ("pages", Value::Num(1.0))],
            ),
        ]);
        let src = "filters:\n  and:\n    - file.folder == \"Books\"\nformulas:\n  per: \"(pages / rating).toFixed(0)\"\nproperties:\n  formula.per:\n    displayName: Pages per star\nviews:\n  - type: table\n    name: All\n    order: [file.name, status, formula.per, read, author, tags, url]\n    sort:\n      - property: pages\n        direction: DESC\n    groupBy: status\n    summaries:\n      formula.per: Sum\n  - type: map\n    name: Where\n";
        let b = Base::parse(src);
        let t = table(&b, 0, &ix, None, false);
        assert_eq!(
            (t.views.clone(), t.view, t.kind.as_str(), t.total),
            (vec!["All".to_string(), "Where".to_string()], 0, "table", 3)
        );
        assert_eq!(
            t.heads,
            [
                "file name",
                "status",
                "Pages per star",
                "read",
                "author",
                "tags",
                "url"
            ]
        );
        let labels: Vec<Option<&str>> = t.parts.iter().map(|p| p.label.as_deref()).collect();
        assert_eq!(labels, [Some("done"), Some("open")]);
        let names = |p: &Part| {
            p.rows
                .iter()
                .map(|r| r.cells[0].text.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            (names(&t.parts[0]), names(&t.parts[1])),
            (
                vec!["Dune".to_string(), "Ubik".to_string()],
                vec!["Emma".to_string()]
            )
        );
        let dune = &t.parts[0].rows[0];
        assert_eq!(dune.rel, PathBuf::from("Books/Dune.md"));
        assert_eq!(
            dune.cells[0],
            Cell {
                text: "Dune".into(),
                look: Look::Name,
                open: Some("Books/Dune.md".into())
            }
        );
        assert_eq!(dune.cells[2].text, "120");
        assert_eq!(
            dune.cells[3],
            Cell {
                text: "Yes".into(),
                look: Look::Check(true),
                open: None
            }
        );
        assert_eq!(
            dune.cells[4],
            Cell {
                text: "Herbert".into(),
                look: Look::Link,
                open: Some("People/Herbert.md".into())
            }
        );
        assert_eq!(
            dune.cells[5].look,
            Look::List(vec!["sf".into(), "classic".into()])
        );
        assert_eq!(t.parts[0].rows[1].cells[6].look, Look::Url);
        // the sum of the formula over each group; none for the other columns
        assert_eq!(
            t.parts[0].summaries,
            [None, None, Some("220".to_string()), None, None, None, None]
        );
        // embedded, a checkbox is its value; another view, another layout
        assert_eq!(
            table(&b, 0, &ix, None, true).parts[0].rows[0].cells[3].look,
            Look::Text
        );
        let m = table(&b, 1, &ix, None, true);
        assert_eq!(
            (
                m.kind.as_str(),
                m.view,
                m.parts.len(),
                m.parts[0].label.clone(),
                m.total
            ),
            ("map", 1, 1, None, 3)
        );
        assert_eq!(
            table(&b, 9, &ix, None, true).view,
            1,
            "a view past the last is the last"
        );
        // the arrow of the sort, a date as the window writes it
        let sorted = Base::parse(
            "views:\n  - type: table\n    order: [pages, file.name]\n    sort:\n      - property: pages\n        direction: ASC\n",
        );
        assert_eq!(
            table(&sorted, 0, &ix, None, true).heads,
            ["pages  ↑", "file name"]
        );
        let d = Value::Date(expr::parse_date("2025-01-05").unwrap().0, false);
        assert_eq!(fmt_value(&d, &ix), "Jan 5, 2025");
        // a base that cannot be read: its error, no rows
        let bad = table(&Base::parse("views: soon\n"), 0, &ix, None, true);
        assert!(bad.parts.is_empty() && bad.total == 0 && !bad.errors.is_empty());
    }

    /// What cards, a list and a kanban show beside the cells: the cover of a card, the column
    /// it is in, and the move to another column as the change of a property.
    #[test]
    fn cards_have_covers_and_columns_to_move_between() {
        let s = |t: &str| Value::Str(t.into());
        let file = |name: &str| IxRow {
            rel: PathBuf::from(format!("Files/{name}")),
            path: format!("Files/{name}"),
            name: name.into(),
            basename: name.rsplit_once('.').unwrap().0.into(),
            folder: "Files".into(),
            ext: name.rsplit_once('.').unwrap().1.into(),
            ..Default::default()
        };
        let ix = Index::new(vec![
            row(
                "A",
                "",
                vec![
                    ("status", s("todo")),
                    ("pic", Value::Link("Files/a.png".into(), None)),
                    ("n", Value::Num(1.0)),
                ],
            ),
            row("B", "", vec![("status", s("done")), ("pic", s("#3fA35b"))]),
            row(
                "C",
                "",
                vec![
                    ("pic", s("https://example.org/c.jpg")),
                    ("n", Value::Num(3.0)),
                ],
            ),
            row(
                "D",
                "",
                vec![
                    ("status", s("todo")),
                    ("pic", Value::List(vec![s("a.png"), s("#000000")])),
                ],
            ),
            row(
                "E",
                "",
                vec![
                    ("status", s("todo")),
                    ("pic", Value::Link("Files/notes.pdf".into(), None)),
                ],
            ),
            file("a.png"),
            file("notes.pdf"),
        ]);
        let b = Base::parse(
            "filters: 'file.ext == \"md\"'\nviews:\n  - type: kanban\n    name: Board\n    image: note.pic\n    groupBy: note.status\n    order: [file.name, n]\n  - type: list\n    separator: ' ;'\n    order: [file.name, n, status]\n",
        );
        let t = table(&b, 0, &ix, None, false);
        assert_eq!(
            (t.kind.as_str(), t.column.as_deref()),
            ("kanban", Some("status"))
        );
        let columns: Vec<(Option<&str>, &str, String)> = t
            .parts
            .iter()
            .map(|p| {
                (
                    p.label.as_deref(),
                    p.value.as_str(),
                    p.rows.iter().map(|r| r.cells[0].text.as_str()).collect(),
                )
            })
            .collect();
        assert_eq!(
            columns,
            [
                (Some("done"), "done", "B".to_string()),
                (Some("todo"), "todo", "ADE".to_string()),
                (Some("None"), "", "C".to_string())
            ]
        );
        let covers: Vec<Cover> = t
            .parts
            .iter()
            .flat_map(|p| &p.rows)
            .map(|r| r.cover.clone().unwrap())
            .collect();
        assert_eq!(
            covers,
            [
                Cover::Color([0x3f, 0xa3, 0x5b]),
                Cover::File("Files/a.png".into()),
                Cover::File("Files/a.png".into()),
                Cover::Blank,
                Cover::Url("https://example.org/c.jpg".into())
            ]
        );
        // moved to another column, a card's note gets the value of that column; to the one without, none
        let moved = |row: usize, to: &Part| match card_move(
            &ix,
            row,
            t.column.as_deref().unwrap(),
            &to.value,
        ) {
            Some(Out::SetProp(rel, key, value)) => Some((rel, key, value)),
            _ => None,
        };
        assert_eq!(
            moved(0, &t.parts[0]),
            Some(("A.md".into(), "status".into(), Some("done".into())))
        );
        assert_eq!(
            moved(0, &t.parts[2]),
            Some(("A.md".into(), "status".into(), None))
        );
        assert_eq!(
            (moved(5, &t.parts[0]), moved(99, &t.parts[0])),
            (None, None),
            "what is no note has no property to set"
        );
        assert!(
            matches!(new_card("Sub", "status", "todo"), Out::NewNote(spec) if spec == "Sub\u{1}status\u{1}todo")
        );
        // inside a note the board is read only; a formula is no property to set; a view without `image` has no covers
        assert_eq!(table(&b, 0, &ix, None, true).column, None);
        assert_eq!(
            column_key(
                &Base::parse("views:\n  - type: kanban\n    groupBy: formula.f\n").views[0],
                false
            ),
            None
        );
        let l = table(&b, 1, &ix, None, false);
        assert!(l.column.is_none() && l.parts[0].rows.iter().all(|r| r.cover.is_none()));
        // the line of a list: the properties after the first that have a value
        let rest = |r: &Row| {
            list_rest(
                &b.views[1],
                &r.cells[1..]
                    .iter()
                    .map(|c| c.text.clone())
                    .collect::<Vec<_>>(),
            )
        };
        assert_eq!(
            [
                rest(&l.parts[0].rows[0]),
                rest(&l.parts[0].rows[2]),
                rest(&l.parts[0].rows[4])
            ],
            ["1 ; todo", "3", "todo"]
        );
        assert_eq!(
            list_rest(&View::default(), &["a".into(), String::new(), "b".into()]),
            "a, b"
        );
    }

    /// What a view reads of the clock is known once it ran: nothing, the day (`today()`), or
    /// the time (`now()`, `relative()`, by the second). It is stale when that day or second
    /// is over, and what read no clock never is; what a row never evaluates is not read.
    #[test]
    fn a_view_says_what_it_read_of_the_clock() {
        use crate::clock::{Reads, TEST_NOW, seen};
        use std::time::Duration;
        let clock = |at: &str| TEST_NOW.with(|n| *n.borrow_mut() = Some(at.parse().unwrap()));
        clock("2026-12-02T23:59:30[UTC]");
        let ix = Index::new(vec![row(
            "A",
            "",
            vec![(
                "due",
                Value::Date(expr::parse_date("2026-12-03").unwrap().0, false),
            )],
        )]);
        let view = |formula: &str, filter: &str| {
            let b = Base::parse(&format!(
                "formulas:\n  f: '{formula}'\nviews:\n  - type: table\n    filters:\n      and:\n        - '{filter}'\n    order: [file.name, formula.f]\n"
            ));
            seen(|| table(&b, 0, &ix, None, false))
        };
        let (t, plain) = view("1 + 1", "true");
        assert_eq!(
            (t.total, plain.reads, plain.due_in()),
            (1, Reads::None, None)
        );
        let (t, day) = view("1 + 1", "due <= today()");
        assert_eq!(
            (t.total, day.reads, day.due_in()),
            (0, Reads::Day, Some(Duration::from_secs(30)))
        );
        let (_, time) = view("now()", "true");
        let (_, rel) = view("due.relative()", "true");
        assert_eq!(
            (time.reads, rel.reads, time.due_in()),
            (Reads::Second, Reads::Second, Some(Duration::from_secs(1)))
        );
        // a formula no row gets to (the filter lets none through) reads nothing
        assert_eq!(view("now()", "false").1.reads, Reads::None);
        // one inside another counts for both
        let (inner, outer) = seen(|| view("1 + 1", "due <= today()").1);
        assert_eq!((inner.reads, outer.reads), (Reads::Day, Reads::Day));
        // within the second: the same; the next second within the same minute: the time is
        // stale, and the wait for it is over at once (it went by before the wait began)
        clock("2026-12-02T23:59:30.9[UTC]");
        assert!(
            ![&plain, &day, &time].iter().any(|s| s.stale()),
            "the same second"
        );
        assert_eq!(time.due_in(), Some(Duration::from_millis(100)));
        clock("2026-12-02T23:59:31[UTC]");
        assert_eq!(
            [plain.stale(), day.stale(), time.due()],
            [false, false, true]
        );
        assert_eq!(
            (time.due_in(), day.due_in()),
            (Some(Duration::ZERO), Some(Duration::from_secs(29)))
        );
        // a row filtered by the second it is, within one minute
        let (t, sec) = view("now().second", "now().second >= 40");
        assert_eq!((t.total, sec.reads), (0, Reads::Second));
        clock("2026-12-02T23:59:40[UTC]");
        assert!(sec.stale());
        let (t, _) = view("now().second", "now().second >= 40");
        assert_eq!(
            (t.total, t.parts[0].rows[0].cells[1].text.as_str()),
            (1, "40")
        );
        clock("2026-12-03T00:00:00[UTC]");
        assert_eq!(
            [plain.stale(), day.stale(), time.stale()],
            [false, true, true]
        );
        assert_eq!(
            day.due_in(),
            Some(Duration::ZERO),
            "a midnight gone by is not waited for again"
        );
        assert_eq!(view("1 + 1", "due <= today()").0.total, 1);
        clock("2026-12-03T10:00:00[UTC]");
        assert_eq!(
            view("1", "due <= today()").1.due_in(),
            Some(Duration::from_secs(3600)),
            "a day is looked at once an hour at least"
        );
        // what took long to make rests as long as it took before it is made again, stale or not
        crate::clock::TEST_COST.set(Some(Duration::from_secs(2)));
        let (_, slow) = view("now()", "true");
        crate::clock::TEST_COST.set(None);
        clock("2026-12-03T10:00:05[UTC]");
        assert!(slow.stale() && !slow.due());
        let rest = slow.due_in().unwrap();
        assert!(
            rest > Duration::from_millis(1900) && rest <= Duration::from_secs(2),
            "{rest:?}"
        );
        let (_, cheap) = view("now()", "true");
        clock("2026-12-03T10:00:06[UTC]");
        assert!(cheap.due(), "what is cheap is made again at once");
        TEST_NOW.with(|n| *n.borrow_mut() = None);
    }
}
