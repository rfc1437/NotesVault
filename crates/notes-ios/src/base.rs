//! An open base as flat data for Swift (`BaseView`), and what is done to it (`BaseOp`:
//! `notes_core::bases::shown::Op`, the work on the cells of a table, and what a base asks
//! of the notes). The base and what is shown of it are held on the core's thread
//! (`crate::docs`): the view, the search, the selected cells, the open cell and the history
//! of the property changes. The app draws what `NotesApp::base` gives, says what was done,
//! and asks again.
//!
//! A group is named by its place in `BaseView::groups`, a row by its place in its group, a
//! column by its place in `BaseView::columns`. A place that is not there changes nothing.
use crate::canvas::Rgb;
use crate::thread::Host;
use notes_core::bases::expr::{Index, Value};
use notes_core::bases::shown::{Cells, Key, LAYOUTS, Op, Out, Shown, cell_key};
use notes_core::bases::{Base, Filter, Results, SUMMARIES, cond, known_props, map, run, table};
use notes_core::command::Command as CoreCommand;
use notes_core::paths::rel_str;
use notes_core::vault::Effect as CoreEffect;
use std::path::{Path, PathBuf};

/// How a view lays its rows out.
#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum BaseLayout {
    Table,
    Cards,
    List,
    Kanban,
    Map,
}

impl BaseLayout {
    /// As the file names it (`shown::LAYOUTS`).
    fn name(self) -> &'static str {
        LAYOUTS[self as usize].0
    }

    /// The layout a view of this kind is drawn in: what is none of them is a table.
    fn named(kind: &str) -> BaseLayout {
        [
            BaseLayout::Cards,
            BaseLayout::List,
            BaseLayout::Kanban,
            BaseLayout::Map,
        ]
        .into_iter()
        .find(|l| l.name() == kind)
        .unwrap_or(BaseLayout::Table)
    }
}

/// A view of a base, as the strip of the views names it.
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct BaseTab {
    pub name: String,
    pub layout: BaseLayout,
}

/// A column: a property that is shown.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct BaseColumn {
    /// the property as the base names it (`file.name`, `note.status`, `formula.total`)
    pub prop: String,
    /// what it is called
    pub label: String,
    /// the view is sorted by it first: downwards (true) or upwards
    pub sorted: Option<bool>,
    /// how wide the view says it is
    pub width: Option<f32>,
    /// the summary under it (`BaseSetup::summaries`)
    pub summary: Option<String>,
}

/// How a cell is shown (`notes_core::bases::table::Look`).
#[derive(uniffi::Enum, Clone, Debug, PartialEq, Eq)]
pub enum BaseLook {
    Text,
    /// the name of the row's file: it opens the file
    Name,
    /// a link or a file of the vault (it opens it where it is there: `BaseCell::open`)
    Link,
    /// a web address
    Url,
    /// a checkbox of a note's property (`BaseOp::Check`)
    Check {
        on: bool,
    },
    /// the items of a list
    List {
        items: Vec<String>,
    },
}

/// What the value of a cell is.
#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum BaseValueKind {
    Empty,
    Checkbox,
    Number,
    Text,
    Date,
    DateTime,
    Duration,
    List,
    Link,
    File,
    Object,
}

/// One cell of a row.
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct BaseCell {
    /// the text shown
    pub text: String,
    pub look: BaseLook,
    pub kind: BaseValueKind,
    /// the file of the vault it leads to
    pub open: Option<String>,
    /// the property of the row's note it edits (`BaseOp::Edit`); none: it is not edited
    pub key: Option<String>,
}

/// What a card shows above its text (`notes_core::bases::table::Cover`).
#[derive(uniffi::Enum, Clone, Debug, PartialEq, Eq)]
pub enum BaseCover {
    Color {
        color: Rgb,
    },
    /// a picture of the vault
    File {
        rel: String,
    },
    /// a picture on the web
    Url {
        url: String,
    },
    /// nothing for this row: the place stays empty
    Blank,
}

/// One row: a file of the vault.
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct BaseRow {
    pub rel: String,
    /// the name of the file without its ending: the title of its card
    pub name: String,
    pub cells: Vec<BaseCell>,
    /// what its card shows above the cells, where the view shows covers
    pub cover: Option<BaseCover>,
    /// what follows the item of a list on its line: the other properties that have a value
    pub rest: String,
}

/// The rows of one group; in a kanban one column. A view that is not grouped has one group
/// without a label.
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct BaseGroup {
    /// what it is headed with; none: the view is not grouped
    pub label: Option<String>,
    /// the value its rows are grouped under (empty: none): what `BaseOp::Fold`,
    /// `BaseOp::MoveCard` and `BaseOp::NewCard` name it by
    pub value: String,
    /// its rows are hidden (`BaseOp::Fold`)
    pub folded: bool,
    pub rows: Vec<BaseRow>,
    /// the summary of each column that has one
    pub summaries: Vec<Option<String>>,
}

/// A property a view is sorted or grouped by.
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct BaseSort {
    pub prop: String,
    pub label: String,
    /// downwards
    pub desc: bool,
}

/// A property the menus offer.
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct BaseProp {
    pub prop: String,
    pub label: String,
}

/// A formula of the base.
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct BaseFormula {
    pub name: String,
    pub source: String,
}

/// What a row of a filter is (`BaseFilterRow`).
#[derive(uniffi::Enum, Clone, Debug, PartialEq, Eq)]
pub enum BaseFilterKind {
    /// a group: all the rows below it (one deeper) hold
    AllOf,
    /// a group: any of them holds
    AnyOf,
    /// a group: none of them holds
    NoneOf,
    /// A condition "property, operator, value" (`base_filter_ops`). `source` is the
    /// formula it was read from: handed back as it came, a condition that was not changed
    /// is written as it was.
    Condition {
        prop: String,
        op: String,
        value: String,
        source: String,
    },
    /// a condition in the formula syntax
    Formula { source: String },
    /// what the file has there is no filter: kept as it is, holds for no file
    Unreadable,
}

/// A filter as a form has it, flat: its groups and conditions from top to bottom, each one
/// deeper than the group it is in.
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct BaseFilterRow {
    pub depth: u32,
    pub kind: BaseFilterKind,
}

/// An operator of a condition: its name, and whether it compares with a value.
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct BaseFilterOp {
    pub name: String,
    pub needs_value: bool,
}

/// The operators a condition of a filter can have (`notes_core::bases::cond::OPS`).
#[uniffi::export]
pub fn base_filter_ops() -> Vec<BaseFilterOp> {
    cond::OPS
        .iter()
        .map(|(name, needs_value)| BaseFilterOp {
            name: name.to_string(),
            needs_value: *needs_value,
        })
        .collect()
}

fn filter_rows(f: &Filter, depth: u32, out: &mut Vec<BaseFilterRow>) {
    let (kind, kids) = match f {
        Filter::Expr(source, _) => {
            let kind = match cond::split(source) {
                Some((prop, op, value)) => BaseFilterKind::Condition {
                    prop,
                    op,
                    value,
                    source: source.clone(),
                },
                None => BaseFilterKind::Formula {
                    source: source.clone(),
                },
            };
            (kind, &[][..])
        }
        Filter::Bad(_) => (BaseFilterKind::Unreadable, &[][..]),
        Filter::And(v) => (BaseFilterKind::AllOf, &v[..]),
        Filter::Or(v) => (BaseFilterKind::AnyOf, &v[..]),
        Filter::Not(v) => (BaseFilterKind::NoneOf, &v[..]),
    };
    out.push(BaseFilterRow { depth, kind });
    kids.iter().for_each(|k| filter_rows(k, depth + 1, out));
}

/// A filter as the form shows it; no rows: no filter.
fn filter_shown(f: &Option<Filter>) -> Vec<BaseFilterRow> {
    let mut out = vec![];
    f.iter().for_each(|f| filter_rows(f, 0, &mut out));
    out
}

/// What the file has that is no filter, in the order of the rows that stand for it.
fn unreadable(f: &Filter, out: &mut Vec<Filter>) {
    match f {
        Filter::Bad(_) => out.push(f.clone()),
        Filter::And(v) | Filter::Or(v) | Filter::Not(v) => {
            v.iter().for_each(|k| unreadable(k, out))
        }
        Filter::Expr(..) => {}
    }
}

/// The filter a form made, as it is written (`cond::prune`: without what is empty; none
/// where nothing is left). `was` is the filter it takes the place of: what was unreadable
/// in it stays what it is.
fn filter_made(rows: &[BaseFilterRow], was: &Option<Filter>) -> Option<Filter> {
    fn level(
        rows: &[BaseFilterRow],
        at: &mut usize,
        depth: u32,
        bad: &mut std::vec::IntoIter<Filter>,
    ) -> Vec<Filter> {
        let mut out = vec![];
        while let Some(row) = rows.get(*at).filter(|r| r.depth >= depth) {
            *at += 1;
            let kids = |at: &mut usize, bad: &mut std::vec::IntoIter<Filter>| {
                level(rows, at, row.depth + 1, bad)
            };
            out.extend(match &row.kind {
                BaseFilterKind::AllOf => Some(Filter::And(kids(at, bad))),
                BaseFilterKind::AnyOf => Some(Filter::Or(kids(at, bad))),
                BaseFilterKind::NoneOf => Some(Filter::Not(kids(at, bad))),
                BaseFilterKind::Condition {
                    prop,
                    op,
                    value,
                    source,
                } => {
                    let same = cond::split(source)
                        .is_some_and(|(p, o, v)| p == *prop && o == *op && v == *value);
                    Some(cond::leaf(if same {
                        source.clone()
                    } else {
                        cond::compose(prop, op, value)
                    }))
                }
                BaseFilterKind::Formula { source } => Some(cond::leaf(source.clone())),
                BaseFilterKind::Unreadable => bad.next(),
            });
        }
        out
    }
    let mut bad = vec![];
    was.iter().for_each(|f| unreadable(f, &mut bad));
    let mut top = level(rows, &mut 0, 0, &mut bad.into_iter());
    let made = if top.len() > 1 {
        Filter::And(top)
    } else {
        top.pop()?
    };
    cond::prune(&made)
}

/// The settings of a view that are texts and numbers, each as the view has it or as it is
/// where the view says nothing (`BaseOp::Opt`, `BaseOp::CardSize`, `BaseOp::ImageRatio`).
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct BaseOptions {
    /// table, `rowHeight`: `short`, `medium`, `tall`, `extra-tall`
    pub row_height: String,
    /// list, `markers`: `bullet`, `number`, `none`
    pub markers: String,
    /// list, `indentProperties`: the other properties stand below the item, one per line
    pub indent_properties: bool,
    /// list, `separator`: what stands between the properties on a line
    pub separator: String,
    /// cards, `cardSize`: how wide a card is
    pub card_size: f32,
    /// cards, `imageFit`: `cover` or `contain`
    pub image_fit: String,
    /// cards, `imageAspectRatio`: the height of a cover for its width
    pub image_ratio: f32,
    /// cards and kanban, `image`: the property the covers are of
    pub image: Option<String>,
    /// map, `coordinates`: the property the places are of
    pub coordinates: Option<String>,
    /// map, `markerColor`: the property the colors of the markers are of
    pub marker_color: Option<String>,
}

/// What the toolbar of a base shows and sets.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct BaseSetup {
    pub options: BaseOptions,
    /// the most rows shown; 0: all
    pub limit: u32,
    pub sort: Vec<BaseSort>,
    pub group: Option<BaseSort>,
    /// the order of the groups was made by hand (`BaseOp::MoveGroup`, `BaseOp::ResetGroups`)
    pub groups_by_hand: bool,
    /// the filter of all views, and of this one (`BaseOp::Filter`)
    pub filter_all: Vec<BaseFilterRow>,
    pub filter_view: Vec<BaseFilterRow>,
    /// the properties the menus offer: of the files, of the notes, the formulas
    pub props: Vec<BaseProp>,
    /// the summaries a column can have: the built-in ones, then the base's own
    pub summaries: Vec<String>,
    pub formulas: Vec<BaseFormula>,
}

/// A row with a place on the map.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct BasePin {
    pub rel: String,
    pub name: String,
    pub lat: f64,
    pub lon: f64,
    /// the color its marker names, if it names one
    pub color: Option<Rgb>,
}

/// A place on the earth.
#[derive(uniffi::Record, Clone, Copy, Debug, PartialEq)]
pub struct LatLon {
    pub lat: f64,
    pub lon: f64,
}

/// What a map view shows, without its map.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct BaseMap {
    /// the rows that have coordinates, in the order they are shown; none while the view
    /// names no property to take them from (`BaseOptions::coordinates`)
    pub pins: Vec<BasePin>,
    /// the zoom levels the view allows, and the one it opens with where it names one
    pub min_zoom: f64,
    pub max_zoom: f64,
    pub zoom: Option<f64>,
    /// where the view says the map opens; none: around its pins
    pub center: Option<LatLon>,
    /// how high the map is inside a note
    pub height: f32,
}

/// The selected cells of a table: from where the selection began to the cursor.
#[derive(uniffi::Record, Clone, Copy, Debug, PartialEq, Eq)]
pub struct BaseSelection {
    pub group: u32,
    pub anchor_row: u32,
    pub anchor_column: u32,
    pub row: u32,
    pub column: u32,
}

/// The cell being edited (`BaseOp::Edit`), and what its editor holds (`BaseOp::EditText`).
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct BaseEditing {
    pub group: u32,
    pub row: u32,
    pub column: u32,
    pub text: String,
}

/// What was typed into a cell that left the view before it was committed: kept in sight
/// until it is dismissed (`BaseOp::DismissDraft`).
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct BaseDraft {
    /// the note, by its name
    pub note: String,
    pub key: String,
    pub text: String,
}

/// A base as it is shown: one of its views.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct BaseView {
    pub views: Vec<BaseTab>,
    /// the view shown, as it stands in `views`
    pub view: u32,
    pub layout: BaseLayout,
    /// what is searched for in the rows; none: the search is closed
    pub search: Option<String>,
    pub columns: Vec<BaseColumn>,
    pub groups: Vec<BaseGroup>,
    /// how many rows the view has
    pub total: u32,
    /// what cannot be read or failed
    pub errors: Vec<String>,
    /// kanban: the property of a note the columns are the values of, where a card can be
    /// moved from one to another and new ones made (`BaseOp::MoveCard`, `BaseOp::NewCard`)
    pub column_key: Option<String>,
    pub setup: BaseSetup,
    /// what the map shows, in a map view
    pub map: Option<BaseMap>,
    pub selection: Option<BaseSelection>,
    pub editing: Option<BaseEditing>,
    pub draft: Option<BaseDraft>,
    /// there is a change of a property to take back, to make again (`BaseOp::Undo`)
    pub can_undo: bool,
    pub can_redo: bool,
    /// the file holds what is no base (as it was opened, or since it changed on disk):
    /// `errors` says so, no row is shown and nothing is done to it or from it, until it
    /// can be read again
    pub unreadable: bool,
}

/// The view shown: its place among the views that are there.
fn view_index(base: &Base, shown: &Shown) -> usize {
    shown.view.min(base.views.len().saturating_sub(1))
}

/// The cell the open editor is shown in: the first one of its note and property, in its
/// group.
fn editor_at(
    shown: &Shown,
    res: &Results,
    ix: &Index,
    embedded: bool,
) -> Option<(usize, usize, usize)> {
    let (path, key, _) = shown.edit.as_ref()?;
    let gi = res
        .groups
        .iter()
        .position(|g| g.label == shown.edit_group)?;
    let (r, row) = res.groups[gi]
        .rows
        .iter()
        .enumerate()
        .map(|(r, o)| (r, &ix.rows[o.row]))
        .find(|(_, row)| row.rel == *path)?;
    let ci = res
        .cols
        .iter()
        .position(|c| cell_key(row, c, embedded).as_ref() == Some(key))?;
    Some((gi, r, ci))
}

fn kind_of(v: &Value) -> BaseValueKind {
    match v {
        _ if v.is_empty() => BaseValueKind::Empty,
        Value::Null => BaseValueKind::Empty,
        Value::Bool(_) => BaseValueKind::Checkbox,
        Value::Num(_) => BaseValueKind::Number,
        Value::Str(_) => BaseValueKind::Text,
        Value::Date(_, false) => BaseValueKind::Date,
        Value::Date(_, true) => BaseValueKind::DateTime,
        Value::Dur(_) => BaseValueKind::Duration,
        Value::List(_) => BaseValueKind::List,
        Value::Link(..) => BaseValueKind::Link,
        Value::File(_) => BaseValueKind::File,
        Value::Obj(_) => BaseValueKind::Object,
    }
}

/// The view `vi` of `base` as it is shown, of the rows `res` that `run` made of it.
/// `embedded`: inside a note, where nothing is edited.
fn view_of(
    base: &Base,
    shown: &Shown,
    vi: usize,
    res: &Results,
    ix: &Index,
    embedded: bool,
) -> BaseView {
    let view = base.views.get(vi).cloned().unwrap_or_default();
    let layout = BaseLayout::named(&view.kind);
    let held = table::table_of(base, vi, ix, res, embedded);
    let sort = |(prop, desc): &(String, bool)| BaseSort {
        label: base.label(prop),
        prop: prop.clone(),
        desc: *desc,
    };
    let columns = res
        .cols
        .iter()
        .map(|c| BaseColumn {
            prop: c.clone(),
            label: base.label(c),
            sorted: view
                .sort
                .first()
                .filter(|(p, _)| p == c)
                .map(|(_, desc)| *desc),
            width: view.width(c),
            summary: view
                .summaries
                .iter()
                .find(|(p, _)| p == c)
                .map(|(_, name)| name.clone()),
        })
        .collect();
    let groups = held
        .parts
        .into_iter()
        .zip(&res.groups)
        .map(|(part, g)| BaseGroup {
            folded: g.key.is_some() && shown.collapsed.contains(&g.label),
            label: part.label,
            value: part.value,
            summaries: part.summaries,
            rows: part
                .rows
                .into_iter()
                .zip(&g.rows)
                .map(|(row, o)| {
                    let of = &ix.rows[o.row];
                    let cells = row
                        .cells
                        .into_iter()
                        .zip(&o.cells)
                        .zip(&res.cols)
                        .map(|((cell, v), col)| BaseCell {
                            text: cell.text,
                            look: match cell.look {
                                table::Look::Text => BaseLook::Text,
                                table::Look::Name => BaseLook::Name,
                                table::Look::Link => BaseLook::Link,
                                table::Look::Url => BaseLook::Url,
                                table::Look::Check(on) => BaseLook::Check { on },
                                table::Look::List(items) => BaseLook::List { items },
                            },
                            kind: kind_of(v),
                            open: cell.open.as_deref().map(rel_str),
                            key: cell_key(of, col, embedded),
                        })
                        .collect();
                    let cover = row.cover.map(|c| match c {
                        table::Cover::Color(rgb) => BaseCover::Color { color: rgb.into() },
                        table::Cover::File(rel) => BaseCover::File { rel: rel_str(&rel) },
                        table::Cover::Url(url) => BaseCover::Url { url },
                        table::Cover::Blank => BaseCover::Blank,
                    });
                    let rest: Vec<String> = o
                        .cells
                        .iter()
                        .skip(1)
                        .map(|v| table::fmt_value(v, ix))
                        .collect();
                    BaseRow {
                        rel: rel_str(&of.rel),
                        name: of.basename.clone(),
                        cells,
                        cover,
                        rest: table::list_rest(&view, &rest),
                    }
                })
                .collect(),
        })
        .collect();
    let options = BaseOptions {
        row_height: view.opt("rowHeight").unwrap_or_else(|| "short".into()),
        markers: view.opt("markers").unwrap_or_else(|| "bullet".into()),
        indent_properties: view.opt_bool("indentProperties"),
        separator: view.opt("separator").unwrap_or_else(|| ",".into()),
        card_size: view
            .opt_f("cardSize")
            .filter(|s| s.is_finite())
            .unwrap_or(220.0)
            .clamp(100.0, 600.0),
        image_fit: view.opt("imageFit").unwrap_or_else(|| "cover".into()),
        image_ratio: view
            .opt_f("imageAspectRatio")
            .filter(|r| r.is_finite())
            .unwrap_or(1.0)
            .clamp(0.1, 3.0),
        image: view.image.clone(),
        coordinates: view.opt("coordinates"),
        marker_color: view.opt("markerColor"),
    };
    let setup = BaseSetup {
        options,
        limit: view.limit.unwrap_or(0) as u32,
        sort: view.sort.iter().map(sort).collect(),
        group: view.group.as_ref().map(sort),
        groups_by_hand: view.group_order.is_some(),
        filter_all: filter_shown(&base.filters),
        filter_view: filter_shown(&view.filters),
        props: known_props(base, ix)
            .into_iter()
            .map(|prop| BaseProp {
                label: base.label(&prop),
                prop,
            })
            .collect(),
        summaries: SUMMARIES
            .iter()
            .map(|s| s.to_string())
            .chain(base.custom_summaries.iter().map(|(name, _)| name.clone()))
            .collect(),
        formulas: base
            .formula_src
            .iter()
            .map(|(name, source)| BaseFormula {
                name: name.clone(),
                source: source.clone(),
            })
            .collect(),
    };
    let map = (layout == BaseLayout::Map).then(|| {
        let (min_zoom, max_zoom, zoom) = map::zooms(&view);
        let pins = map::pins(base, &view, res, ix).unwrap_or_default();
        BaseMap {
            pins: pins
                .into_iter()
                .map(|p| BasePin {
                    rel: rel_str(&ix.rows[p.row].rel),
                    name: ix.rows[p.row].basename.clone(),
                    lat: p.lat,
                    lon: p.lon,
                    color: p.color.map(Rgb::from),
                })
                .collect(),
            min_zoom,
            max_zoom,
            zoom,
            center: view
                .opt("center")
                .and_then(|c| map::coords(&Value::Str(c), ix))
                .map(|(lat, lon)| LatLon { lat, lon }),
            height: view
                .opt_f("mapHeight")
                .filter(|h| h.is_finite())
                .map_or(400.0, |h| h.clamp(100.0, 4000.0)),
        }
    });
    let n = |i: usize| i as u32;
    BaseView {
        views: base
            .views
            .iter()
            .map(|v| BaseTab {
                name: v.name.clone(),
                layout: BaseLayout::named(&v.kind),
            })
            .collect(),
        view: n(vi),
        layout,
        search: shown.search.clone(),
        columns,
        groups,
        total: n(res.total),
        errors: held.errors,
        column_key: held.column.filter(|_| layout == BaseLayout::Kanban),
        setup,
        map,
        selection: shown.sel.map(|(g, a, c)| BaseSelection {
            group: n(g),
            anchor_row: n(a.0),
            anchor_column: n(a.1),
            row: n(c.0),
            column: n(c.1),
        }),
        editing: editor_at(shown, res, ix, embedded)
            .zip(shown.edit.as_ref())
            .map(|((g, r, c), (_, _, text))| BaseEditing {
                group: n(g),
                row: n(r),
                column: n(c),
                text: text.clone(),
            }),
        draft: shown.draft.as_ref().map(|(path, key, text)| BaseDraft {
            note: path
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            key: key.clone(),
            text: text.clone(),
        }),
        can_undo: !shown.undo.is_empty(),
        can_redo: !shown.redo.is_empty(),
        unreadable: false,
    }
}

/// The rows of the view shown, as the window makes them before it draws: an editor whose
/// cell is no longer shown is closed (what was typed is kept as a draft), and the selection
/// follows its cells or is dropped.
fn rows(base: &Base, shown: &mut Shown, ix: &Index, this: Option<usize>) -> (usize, Results) {
    shown.view = view_index(base, shown);
    let res = run(
        base,
        shown.view,
        ix,
        this,
        shown.search.as_deref().unwrap_or(""),
    );
    shown.settle(base, &res, ix, false);
    shown.reconcile(&res, ix);
    // (a selection whose cells are gone is nothing to show or to work on)
    if let Some((gi, a, c)) = shown.sel
        && res.groups.get(gi).is_none_or(|g| {
            [a, c]
                .iter()
                .any(|at| at.0 >= g.rows.len() || at.1 >= res.cols.len())
        })
    {
        (shown.sel, shown.sel_ids) = (None, None);
    }
    (shown.view, res)
}

/// The base a tab shows at `rel`; none where none is open there.
pub(crate) fn base(host: &mut Host, rel: &Path) -> Option<BaseView> {
    let ix = host.core.vault.base_index();
    let (base, shown) = host.docs.bases.get_mut(rel)?;
    let (vi, res) = rows(base, shown, &ix, ix.rel_index(rel));
    let mut view = view_of(base, shown, vi, &res, &ix, false);
    // (a file that was no base when it was opened says so itself, `Base::error`)
    let said = base.error.is_some();
    if crate::canvas::unreadable(host, rel) {
        // (what was shown before the file changed is not the file's any more: a cell of it
        // would still change its note)
        let told =
            notes_core::i18n::tr("“{}” could not be read. It is not shown and stays untouched.")
                .replace("{}", &rel_str(rel));
        view = BaseView {
            columns: vec![],
            groups: vec![],
            total: 0,
            map: None,
            selection: None,
            editing: None,
            column_key: None,
            errors: (!said)
                .then_some(told)
                .into_iter()
                .chain(view.errors)
                .collect(),
            unreadable: true,
            ..view
        };
    }
    Some(view)
}

/// A base inside the note `note`: of the YAML `source` (a ```` ```base ```` block, or the
/// text of a base file that is embedded), its view named `view` (none, or no such name:
/// the first), with `search` looked for in its rows. Nothing of it is held, and nothing is
/// edited from it.
pub(crate) fn embedded(
    host: &Host,
    note: &Path,
    source: &str,
    view: Option<&str>,
    search: &str,
) -> BaseView {
    let ix = host.core.vault.base_index();
    let base = Base::parse(source);
    let vi = view
        .and_then(|name| base.views.iter().position(|v| v.name == name))
        .unwrap_or(0);
    let res = run(&base, vi, &ix, ix.rel_index(note), search);
    let shown = Shown {
        search: Some(search.to_string()).filter(|s| !s.is_empty()),
        ..Default::default()
    };
    view_of(&base, &shown, vi, &res, &ix, true)
}

/// The rows of the view shown of the base at `rel` as CSV (`markdown`: as a Markdown
/// table), for the app to hand on: to a file, to the clipboard, to another app.
pub(crate) fn export(host: &mut Host, rel: &Path, markdown: bool) -> Option<String> {
    if crate::canvas::unreadable(host, rel) {
        return None;
    }
    let ix = host.core.vault.base_index();
    let (base, shown) = host.docs.bases.get_mut(rel)?;
    let (_, res) = rows(base, shown, &ix, ix.rel_index(rel));
    Some(if markdown {
        table::markdown_table(base, &res, &ix)
    } else {
        table::csv(base, &res, &ix)
    })
}

/// What the keyboard does to the selected cells of a table (`notes_core::bases::shown::Key`).
#[derive(uniffi::Enum, Clone, Debug, PartialEq, Eq)]
pub enum BaseKey {
    /// Move the cursor by so many rows and columns, no further than the table goes.
    /// `extend`: the selection reaches from where it began to the cursor.
    Move {
        rows: i32,
        columns: i32,
        extend: bool,
    },
    /// To the next cell, or (`back`) the one before, row after row.
    Next {
        back: bool,
    },
    /// Select all cells, the row of the cursor, its column.
    All,
    Row,
    Column,
    /// Select nothing.
    Leave,
    /// Tick or untick a checkbox, edit any other cell of a note, open the file of a name.
    Enter,
    /// Remove the properties of the selected cells.
    Clear,
    /// The selected cells as text (what `NotesApp::base_do` returns): tabs between the
    /// columns, a line for each row.
    Copy,
    /// Text from the clipboard: lines are rows, tabs columns, from the top left of the selection.
    Paste {
        text: String,
    },
}

impl From<BaseKey> for Key {
    fn from(k: BaseKey) -> Self {
        match k {
            BaseKey::Move {
                rows,
                columns,
                extend,
            } => Key::Move {
                rows: rows as isize,
                cols: columns as isize,
                extend,
            },
            BaseKey::Next { back } => Key::Next { back },
            BaseKey::All => Key::All,
            BaseKey::Row => Key::Row,
            BaseKey::Column => Key::Column,
            BaseKey::Leave => Key::Leave,
            BaseKey::Enter => Key::Enter,
            BaseKey::Clear => Key::Clear,
            BaseKey::Copy => Key::Copy,
            BaseKey::Paste { text } => Key::Paste(text),
        }
    }
}

/// Something done to an open base (`NotesApp::base_do`). What changes the definition of
/// the base is written to its file at once; what changes a property of a note is written
/// to the note, and can be taken back (`Undo`).
#[derive(uniffi::Enum, Clone, Debug, PartialEq)]
pub enum BaseOp {
    // ----- what is shown, and stored in no file -----
    /// Show another view.
    Show {
        view: u32,
    },
    /// Look for this text in the rows; none: close the search.
    Search {
        text: Option<String>,
    },
    /// Fold the group of this value (`BaseGroup::value`), or unfold it.
    Fold {
        value: String,
    },

    // ----- the definition of the base (`shown::Op`) -----
    /// A new view of this layout, named after it, with the properties of the one shown. It
    /// is shown.
    AddView {
        layout: BaseLayout,
    },
    RenameView {
        name: String,
    },
    /// Delete the view shown, where it is not the only one. The first one is shown.
    DeleteView,
    /// Move a view to another place among the views. The view that is shown stays shown.
    MoveView {
        from: u32,
        to: u32,
    },
    Layout {
        layout: BaseLayout,
    },
    /// A setting of the view that is a text (`rowHeight`, `markers`, `indentProperties`,
    /// `separator`, `imageFit`, `image`, `coordinates`, `markerColor`, `center`,
    /// `defaultZoom`, `mapHeight`), or none.
    Opt {
        key: String,
        value: Option<String>,
    },
    CardSize {
        size: f32,
    },
    ImageRatio {
        ratio: f32,
    },
    /// The most rows shown; 0 for all.
    Limit {
        rows: u32,
    },
    /// Sort by this property alone.
    SortBy {
        prop: String,
        desc: bool,
    },
    /// Sort by this property alone: upwards, and downwards where it is sorted upwards by it.
    ToggleSort {
        prop: String,
    },
    /// Sort by this property too, after the others.
    AddSort {
        prop: String,
    },
    /// Turn the direction of one of the sorts around (`BaseSetup::sort`).
    FlipSort {
        index: u32,
    },
    RemoveSort {
        index: u32,
    },
    /// Group by this property, or not at all.
    Group {
        prop: Option<String>,
    },
    /// Turn the order of the groups around. An order made by hand is given up.
    FlipGroup,
    /// Of the groups as they are shown, one takes the place of another.
    MoveGroup {
        from: u32,
        to: u32,
    },
    /// Give up the order of the groups made by hand.
    ResetGroups,
    /// Set the filter of all views or of this one; no rows, or only empty ones: no filter.
    Filter {
        all_views: bool,
        rows: Vec<BaseFilterRow>,
    },
    /// Show a property, after the others.
    ShowProp {
        prop: String,
    },
    /// Hide the property at this place among the columns.
    HideProp {
        index: u32,
    },
    /// Hide the columns of this property.
    HideColumn {
        prop: String,
    },
    /// Of the columns, one changes places with another.
    MoveProp {
        from: u32,
        to: u32,
    },
    /// What a property is called in this base, or its own name again.
    Label {
        prop: String,
        name: Option<String>,
    },
    /// How wide the column of a property is, or as wide as any.
    Width {
        prop: String,
        width: Option<f32>,
    },
    /// The summary under a column (`BaseSetup::summaries`), or none.
    Summary {
        prop: String,
        name: Option<String>,
    },
    /// A summary of the base's own (a formula over `values`), put under a column.
    NewSummary {
        prop: String,
        name: String,
        formula: String,
    },
    /// A formula of the base. It is shown as a property.
    Formula {
        name: String,
        source: String,
    },

    // ----- the cells of a table -----
    /// Select a cell. `extend`: from where the selection began in this group to this cell.
    Select {
        group: u32,
        row: u32,
        column: u32,
        extend: bool,
    },
    /// A key for the selected cells. Not while a cell is edited.
    Key {
        key: BaseKey,
    },
    /// Open the editor on a cell, where it edits a property of a note (`BaseCell::key`).
    Edit {
        group: u32,
        row: u32,
        column: u32,
    },
    /// The open editor holds this text now.
    EditText {
        text: String,
    },
    /// The editor is left: what was typed is set where it differs from what the cell had.
    Commit,
    /// The editor is left, and what was typed is let go of: no note is changed, nothing
    /// is kept as a draft and nothing is there to take back.
    Cancel,
    /// Tick the checkbox in a cell, or untick it.
    Check {
        group: u32,
        row: u32,
        column: u32,
    },
    /// What was typed into a cell that is gone is let go of (`BaseView::draft`).
    DismissDraft,
    /// Take back the last change of a property made in this base, or (`redo`) make it
    /// again; each only where the property still is what that change left. Not while a
    /// cell is edited.
    Undo {
        redo: bool,
    },

    // ----- the notes -----
    /// Kanban: move a card to the column of this value (`BaseGroup::value`; empty: the
    /// column without one). Its note gets that value.
    MoveCard {
        group: u32,
        row: u32,
        to: String,
    },
    /// Kanban: a new note for the column of this value, in the folder of the base.
    NewCard {
        column: String,
    },
    /// A new note in the folder of the base.
    NewNote,
}

/// A finite number, as a file takes it.
fn finite(v: f32) -> Option<f32> {
    v.is_finite().then_some(v)
}

impl BaseOp {
    /// The change of the base's definition or of the view shown that this is
    /// (`shown::Op`), in a base with these groups; none for what is no such change, and
    /// for one with a number that is none.
    pub(crate) fn definition(&self, was: &Base, vi: usize, res: &Results) -> Option<Op> {
        let n = |i: &u32| *i as usize;
        Some(match self {
            // (a view there is)
            BaseOp::Show { view } => Op::Show(Some(n(view)).filter(|i| *i < was.views.len())?),
            BaseOp::AddView { layout } => Op::AddView(layout.name().into()),
            BaseOp::RenameView { name } => Op::RenameView(name.clone()),
            BaseOp::DeleteView => Op::DeleteView,
            BaseOp::MoveView { from, to } => Op::MoveView {
                from: n(from),
                to: n(to),
            },
            BaseOp::Layout { layout } => Op::Layout(layout.name().into()),
            BaseOp::Opt { key, value } => Op::Opt {
                key: key.clone(),
                value: value.clone(),
            },
            BaseOp::CardSize { size } => Op::CardSize(finite(*size)?),
            BaseOp::ImageRatio { ratio } => Op::ImageRatio(finite(*ratio)?),
            BaseOp::Limit { rows } => Op::Limit(n(rows)),
            BaseOp::SortBy { prop, desc } => Op::SortBy {
                prop: prop.clone(),
                desc: *desc,
            },
            BaseOp::ToggleSort { prop } => Op::ToggleSort(prop.clone()),
            BaseOp::AddSort { prop } => Op::AddSort(prop.clone()),
            BaseOp::FlipSort { index } => Op::FlipSort(n(index)),
            BaseOp::RemoveSort { index } => Op::RemoveSort(n(index)),
            BaseOp::Group { prop } => Op::Group(prop.clone()),
            BaseOp::FlipGroup => Op::FlipGroup,
            BaseOp::MoveGroup { from, to } => Op::MoveGroup {
                labels: res.groups.iter().map(|g| g.label.clone()).collect(),
                from: n(from),
                to: n(to),
            },
            BaseOp::ResetGroups => Op::ResetGroups,
            BaseOp::Filter { all_views, rows } => {
                let held = if *all_views {
                    &was.filters
                } else {
                    &was.views.get(vi)?.filters
                };
                Op::Filter {
                    all_views: *all_views,
                    filter: filter_made(rows, held),
                }
            }
            BaseOp::ShowProp { prop } => Op::ShowProp(prop.clone()),
            BaseOp::HideProp { index } => Op::HideProp(n(index)),
            BaseOp::HideColumn { prop } => Op::HideColumn(prop.clone()),
            BaseOp::MoveProp { from, to } => Op::MoveProp {
                from: n(from),
                to: n(to),
            },
            BaseOp::Label { prop, name } => Op::Label {
                prop: prop.clone(),
                name: name.clone(),
            },
            BaseOp::Width { prop, width } => Op::Width {
                prop: prop.clone(),
                width: match width {
                    Some(w) => Some(finite(*w)?),
                    None => None,
                },
            },
            BaseOp::Summary { prop, name } => Op::Summary {
                prop: prop.clone(),
                name: name.clone(),
            },
            BaseOp::NewSummary {
                prop,
                name,
                formula,
            } => Op::NewSummary {
                prop: prop.clone(),
                name: name.clone(),
                formula: formula.clone(),
            },
            BaseOp::Formula { name, source } => Op::Formula {
                name: name.clone(),
                source: source.clone(),
            },
            BaseOp::Search { .. }
            | BaseOp::Fold { .. }
            | BaseOp::Select { .. }
            | BaseOp::Key { .. }
            | BaseOp::Edit { .. }
            | BaseOp::EditText { .. }
            | BaseOp::Commit
            | BaseOp::Cancel
            | BaseOp::Check { .. }
            | BaseOp::DismissDraft
            | BaseOp::Undo { .. }
            | BaseOp::MoveCard { .. }
            | BaseOp::NewCard { .. }
            | BaseOp::NewNote => return None,
        })
    }
}

/// Do `op` to the base open at `rel`, and carry out what the base asks for it
/// (`shown::Out`), as the window does: a property is set in its note and saved, a step of
/// the history taken where the property still is what it left, a new note made, and a
/// changed definition written to the file of the base as a pending edit, at once. The text
/// that was copied, where a key copied some.
pub(crate) fn apply(host: &mut Host, rel: &Path, op: BaseOp) -> Option<String> {
    if crate::canvas::unreadable(host, rel) {
        return None; // what is no base is shown as that, and nothing is done to it or from it
    }
    let ix = host.core.vault.base_index();
    let (base, shown) = host.docs.bases.get_mut(rel)?;
    if base.error.is_some() {
        return None;
    }
    let (vi, res) = rows(base, shown, &ix, ix.rel_index(rel));
    let view = base.views.get(vi).cloned().unwrap_or_default();
    let mut out = vec![];
    let mut copied = None;
    // the cells of a group; none for a group, and with `at` for a cell, that is not there
    let cells = |gi: u32, at: Option<(u32, u32)>| {
        let group = res.groups.get(gi as usize)?;
        let there = at
            .is_none_or(|(r, c)| (r as usize) < group.rows.len() && (c as usize) < res.cols.len());
        there.then_some(Cells {
            gi: gi as usize,
            group,
            cols: &res.cols,
            ix: &ix,
            embedded: false,
        })
    };
    let at = |r: u32, c: u32| (r as usize, c as usize);
    if let Some(change) = op.definition(base, vi, &res) {
        if shown.apply(base, change) {
            out.push(Out::Save);
        }
    } else {
        match op {
            BaseOp::Search { text } => shown.search = text,
            BaseOp::Fold { value } => shown.fold(&value),
            BaseOp::Select {
                group,
                row,
                column,
                extend,
            } => {
                if let Some(cells) = cells(group, Some((row, column))) {
                    let anchor = match shown.sel {
                        Some((g, a, _)) if extend && g == cells.gi => a,
                        _ => at(row, column),
                    };
                    shown.select(&cells, anchor, at(row, column));
                }
            }
            BaseOp::Key { key } => {
                if let Some(cells) = shown
                    .sel
                    .filter(|_| shown.edit.is_none())
                    .and_then(|(g, ..)| cells(g as u32, None))
                {
                    copied = shown.keys(&cells, vec![key.into()], &mut out);
                }
            }
            BaseOp::Edit { group, row, column } => {
                if let Some(cells) = cells(group, Some((row, column))) {
                    shown.open_editor(&cells, at(row, column));
                }
            }
            BaseOp::EditText { text } => {
                if let Some(edit) = &mut shown.edit {
                    edit.2 = text;
                }
            }
            BaseOp::Commit => {
                if let Some((g, r, c)) = editor_at(shown, &res, &ix, false)
                    && let Some(cells) = cells(g as u32, None)
                {
                    shown.commit(&cells, (r, c), &mut out);
                }
            }
            BaseOp::Check { group, row, column } => {
                if let Some(cells) = cells(group, Some((row, column))) {
                    shown.check(&cells, at(row, column), &mut out);
                }
            }
            BaseOp::Cancel => shown.edit = None,
            BaseOp::DismissDraft => shown.draft = None,
            BaseOp::Undo { redo } => {
                if shown.edit.is_none() {
                    shown.undo_redo(redo, &mut out);
                }
            }
            BaseOp::MoveCard { group, row, to } => {
                let card = res
                    .groups
                    .get(group as usize)
                    .and_then(|g| g.rows.get(row as usize));
                if let (Some(card), Some(key)) = (card, table::column_key(&view, false)) {
                    out.extend(table::card_move(&ix, card.row, &key, &to));
                }
            }
            BaseOp::NewCard { column } => {
                if let Some(key) = table::column_key(&view, false) {
                    out.push(table::new_card("", &key, &column));
                }
            }
            BaseOp::NewNote => out.push(Out::NewNote(String::new())),
            _ => {} // (a change of the definition that is none: a view or a number that is not there)
        }
    }
    drop(ix);
    carry_out(host, rel, out);
    copied
}

/// Carry out what the base at `rel` asked for.
fn carry_out(host: &mut Host, rel: &Path, outs: Vec<Out>) {
    // a call of the vault, and what came of it taken in: the core's part first
    fn settled(host: &mut Host, fx: Vec<CoreEffect>) {
        let fx = host.core.settle(fx, &mut host.docs);
        host.take_in(fx);
    }
    for out in outs {
        match out {
            Out::Open(path, new_tab) => {
                let fx = host
                    .core
                    .run(CoreCommand::Open { rel: path, new_tab }, &mut host.docs);
                host.take_in(fx);
            }
            Out::SetProp(path, key, value) => {
                let (_, fx) = host.core.vault.set_prop(&path, &key, value, &mut host.docs);
                settled(host, fx);
            }
            Out::History(batch, redo) => {
                let mut skipped = vec![];
                for change in &batch {
                    let (path, key, old, new) = change;
                    let (edited, fx) = host.core.vault.history_prop(
                        path,
                        key,
                        old.as_ref(),
                        new.clone(),
                        redo,
                        &mut host.docs,
                    );
                    settled(host, fx);
                    if !edited {
                        skipped.push(change.clone());
                    }
                }
                if let Some((_, shown)) = host.docs.bases.get_mut(rel) {
                    shown.passed_over(redo, &batch, &skipped);
                }
            }
            Out::NewNote(spec) => {
                // "folder" or "folder\u{1}property\u{1}value" (a new card in a kanban
                // column); the folder is the one of the base itself
                let mut parts = spec.split('\u{1}').skip(1);
                let prop = parts.next().zip(parts.next());
                let folder: PathBuf = rel.parent().map(Path::to_path_buf).unwrap_or_default();
                let fx = host.core.vault.new_note_with(&folder, prop, &mut host.docs);
                settled(host, fx);
            }
            Out::Save => {
                // as a pending edit: held back by a conflict, and kept and tried again when the write fails
                if host.docs.bases.contains_key(rel) {
                    host.core.vault.edit_doc(rel);
                    let fx = host.core.save_typed(&mut host.docs);
                    host.take_in(fx);
                }
            }
            // (asked for with `NotesApp::base_export`, and handed to the app as text)
            Out::ExportCsv(_) => {}
        }
    }
}
