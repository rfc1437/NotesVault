//! Bases: database-like views of the notes in a vault, stored as `.base` YAML files
//! (or embedded in a note as a ```base code block). Same file format as the original app.
pub mod cond;
pub mod expr;
pub mod map;
pub mod shown;
pub mod table;

use crate::props;
use expr::{Env, Expr, Index, Value, display};
use std::time::SystemTime;
use yaml_rust2::yaml::Hash;
use yaml_rust2::{Yaml, YamlEmitter, YamlLoader};

pub const NEW_BASE: &str =
    "views:\n  - type: table\n    name: Table\n    order:\n      - file.name\n      - file.mtime\n";

fn ystr(s: &str) -> Yaml {
    Yaml::String(s.to_string())
}

fn yget<'a>(h: &'a Hash, k: &str) -> Option<&'a Yaml> {
    h.get(&ystr(k))
}

fn ytext(y: &Yaml) -> Option<String> {
    match y {
        Yaml::String(s) | Yaml::Real(s) => Some(s.clone()),
        Yaml::Integer(i) => Some(i.to_string()),
        Yaml::Boolean(b) => Some(b.to_string()),
        Yaml::Null => Some("null".into()),
        _ => None,
    }
}

// ---------------- filters ----------------

#[derive(Clone, Debug)]
pub enum Filter {
    Expr(String, Result<Expr, String>),
    And(Vec<Filter>),
    Or(Vec<Filter>),
    Not(Vec<Filter>),
    /// YAML that is no filter. It holds for no file and is reported: left out, it would
    /// widen the view (`and` of nothing is every file) and whatever is done to its rows.
    Bad(Yaml),
}

impl Filter {
    /// A formula, or one of `and`, `or`, `not` with a list of filters. Anything else is `Bad`.
    pub fn from_yaml(y: &Yaml) -> Filter {
        if let Some(s) = ytext(y) {
            return Filter::Expr(s.clone(), expr::parse(&s));
        }
        let group = y
            .as_hash()
            .filter(|h| h.len() == 1)
            .and_then(|h| h.iter().next());
        match group.and_then(|(k, v)| {
            Some((
                k.as_str()?,
                v.as_vec()?
                    .iter()
                    .map(Filter::from_yaml)
                    .collect::<Vec<_>>(),
            ))
        }) {
            Some(("and", l)) => Filter::And(l),
            Some(("or", l)) => Filter::Or(l),
            Some(("not", l)) => Filter::Not(l),
            _ => Filter::Bad(y.clone()),
        }
    }
    pub fn to_yaml(&self) -> Yaml {
        let group = |k: &str, l: &[Filter]| {
            let mut h = Hash::new();
            h.insert(
                ystr(k),
                Yaml::Array(l.iter().map(|f| f.to_yaml()).collect()),
            );
            Yaml::Hash(h)
        };
        match self {
            Filter::Expr(s, _) => ystr(s),
            Filter::And(l) => group("and", l),
            Filter::Or(l) => group("or", l),
            Filter::Not(l) => group("not", l),
            Filter::Bad(y) => y.clone(),
        }
    }
    /// Whether the file of `env` passes. Where the answer hangs on a part that cannot be
    /// read or fails for this file, the file does not pass, under a `not` either: an answer
    /// nobody has is not "yes". What failed goes to `failed` (the first, as `errors` words it).
    pub fn eval(&self, env: &mut Env, failed: &mut Option<String>) -> bool {
        self.holds(env).unwrap_or_else(|e| {
            failed.get_or_insert(e);
            false
        })
    }
    fn holds(&self, env: &mut Env) -> Result<bool, String> {
        let mut any = |l: &[Filter]| -> Result<bool, String> {
            for f in l {
                if f.holds(env)? {
                    return Ok(true);
                }
            }
            Ok(false)
        };
        match self {
            Filter::Expr(s, Ok(e)) => env
                .eval(e)
                .map(|v| v.truthy())
                .map_err(|e| format!("{s}: {e}")),
            Filter::Expr(_, Err(_)) | Filter::Bad(_) => Err(self.errors().concat()),
            Filter::And(l) => {
                for f in l {
                    if !f.holds(env)? {
                        return Ok(false);
                    }
                }
                Ok(true)
            }
            Filter::Or(l) => Ok(l.is_empty() || any(l)?),
            Filter::Not(l) => Ok(!any(l)?),
        }
    }
    pub fn errors(&self) -> Vec<String> {
        match self {
            Filter::Expr(s, Err(e)) => vec![format!("{s}: {e}")],
            Filter::Expr(..) => vec![],
            Filter::And(l) | Filter::Or(l) | Filter::Not(l) => {
                l.iter().flat_map(|f| f.errors()).collect()
            }
            Filter::Bad(y) => vec![format!(
                "{}: not a filter (a formula, or one of “and”, “or”, “not” with a list)",
                one_line(y)
            )],
        }
    }
}

/// YAML on one line, cut short: enough to find it in the file.
fn one_line(y: &Yaml) -> String {
    let mut out = String::new();
    let _ = YamlEmitter::new(&mut out).dump(y);
    let flat = out
        .strip_prefix("---")
        .unwrap_or(&out)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if flat.chars().count() > 60 {
        flat.chars().take(60).collect::<String>() + "…"
    } else {
        flat
    }
}

/// Where the `vi`-th view stands in the YAML list `views`. What is no view there (a text, a
/// number) was passed over when the list was read, so the two do not count alike.
pub fn view_at(views: &[Yaml], vi: usize) -> Option<usize> {
    views
        .iter()
        .enumerate()
        .filter(|(_, v)| v.as_hash().is_some())
        .nth(vi)
        .map(|(i, _)| i)
}

// ---------------- base file ----------------

#[derive(Clone, Debug, Default)]
pub struct View {
    pub kind: String,
    pub name: String,
    pub limit: Option<usize>,
    pub filters: Option<Filter>,
    pub order: Vec<String>,
    /// property, descending
    pub sort: Vec<(String, bool)>,
    pub group: Option<(String, bool)>,
    pub group_order: Option<Vec<String>>,
    /// property -> summary name
    pub summaries: Vec<(String, String)>,
    pub image: Option<String>,
    /// the view's YAML, for layout options (rowHeight, cardSize, markers, coordinates, ...)
    pub raw: Hash,
}

impl View {
    pub fn opt(&self, k: &str) -> Option<String> {
        yget(&self.raw, k).and_then(ytext)
    }
    pub fn opt_f(&self, k: &str) -> Option<f32> {
        self.opt(k).and_then(|v| v.trim().parse().ok())
    }
    pub fn opt_bool(&self, k: &str) -> bool {
        self.opt(k).is_some_and(|v| v == "true")
    }
    /// How wide the column of `prop` is, where the view says so (`columnSize`).
    /// A file can name the property either way, `status` in `order` and `note.status` here
    /// (`same_prop`).
    pub fn width(&self, prop: &str) -> Option<f32> {
        let sizes = yget(&self.raw, "columnSize")?.as_hash()?;
        sizes
            .iter()
            .find(|(k, _)| k.as_str().is_some_and(|k| same_prop(k, prop)))
            .and_then(|(_, v)| ytext(v))?
            .trim()
            .parse()
            .ok()
    }
}

/// Whether two ids name the same property: a property of a note is written with `note.`
/// before it or without.
pub fn same_prop(a: &str, b: &str) -> bool {
    a == b || a.strip_prefix("note.") == Some(b) || b.strip_prefix("note.") == Some(a)
}

#[derive(Clone, Debug)]
pub struct Base {
    pub doc: Yaml,
    pub filters: Option<Filter>,
    pub formulas: Vec<(String, Result<Expr, String>)>,
    pub formula_src: Vec<(String, String)>,
    pub display: Vec<(String, String)>,
    pub custom_summaries: Vec<(String, String)>,
    pub views: Vec<View>,
    pub error: Option<String>,
}

impl Base {
    pub fn parse(text: &str) -> Base {
        #[cfg(any(test, feature = "test-hooks"))]
        crate::test_hooks::bump(&crate::test_hooks::BASE_PARSES);
        match YamlLoader::load_from_str(text) {
            Ok(docs) => {
                // a base is one YAML mapping (or nothing yet); anything else would be replaced by the first edit
                let odd = docs.len() > 1
                    || docs
                        .first()
                        .is_some_and(|d| !matches!(d, Yaml::Hash(_) | Yaml::Null));
                let mut b =
                    Base::from_doc(docs.into_iter().next().unwrap_or(Yaml::Hash(Hash::new())));
                if odd {
                    b.error = Some(
                        "This base could not be read: it is not a single list of settings".into(),
                    );
                }
                b
            }
            Err(e) => {
                let mut b = Base::from_doc(Yaml::Hash(Hash::new()));
                b.error = Some(format!("This base could not be read: {e}"));
                b
            }
        }
    }

    pub fn from_doc(doc: Yaml) -> Base {
        let doc = if doc.as_hash().is_some() {
            doc
        } else {
            Yaml::Hash(Hash::new())
        };
        let h = doc.as_hash().unwrap();
        let pairs = |k: &str| -> Vec<(String, Yaml)> {
            yget(h, k)
                .and_then(|v| v.as_hash())
                .map(|m| {
                    m.iter()
                        .filter_map(|(k, v)| Some((ytext(k)?, v.clone())))
                        .collect()
                })
                .unwrap_or_default()
        };
        let formula_src: Vec<(String, String)> = pairs("formulas")
            .into_iter()
            .filter_map(|(k, v)| Some((k, ytext(&v)?)))
            .collect();
        let display = pairs("properties")
            .into_iter()
            .filter_map(|(k, v)| {
                Some((
                    k,
                    v.as_hash()
                        .and_then(|m| yget(m, "displayName"))
                        .and_then(ytext)?,
                ))
            })
            .collect();
        let custom_summaries = pairs("summaries")
            .into_iter()
            .filter_map(|(k, v)| Some((k, ytext(&v)?)))
            .collect();
        let mut views: Vec<View> = yget(h, "views")
            .and_then(|v| v.as_vec())
            .map(|vs| {
                vs.iter()
                    .filter_map(|v| v.as_hash())
                    .map(view_from)
                    .collect()
            })
            .unwrap_or_default();
        if views.is_empty() {
            views.push(View {
                kind: "table".into(),
                name: "Table".into(),
                order: vec!["file.name".into()],
                ..Default::default()
            });
        }
        Base {
            filters: yget(h, "filters").map(Filter::from_yaml),
            formulas: formula_src
                .iter()
                .map(|(k, v)| (k.clone(), expr::parse(v)))
                .collect(),
            formula_src,
            display,
            custom_summaries,
            views,
            error: yget(h, "views")
                .filter(|v| !matches!(v, Yaml::Array(_) | Yaml::Null))
                .map(|v| format!("views: {} is not a list of views", one_line(v))),
            doc,
        }
    }

    pub fn to_text(&self) -> String {
        let mut out = String::new();
        if YamlEmitter::new(&mut out).dump(&self.doc).is_err() {
            return String::new();
        }
        let out = out.strip_prefix("---\n").unwrap_or(&out).to_string();
        if out.trim() == "{}" {
            String::new()
        } else {
            out + "\n"
        }
    }

    /// Change the YAML, then re-read everything from it.
    pub fn edit(&mut self, f: impl FnOnce(&mut Hash)) {
        if self.error.is_some() {
            return;
        }
        let mut doc = std::mem::replace(&mut self.doc, Yaml::Null);
        if doc.as_hash().is_none() {
            doc = Yaml::Hash(Hash::new());
        }
        if let Yaml::Hash(h) = &mut doc {
            f(h);
        }
        *self = Base::from_doc(doc);
    }

    /// Change one view's YAML (views are created when missing).
    pub fn edit_view(&mut self, vi: usize, f: impl FnOnce(&mut Hash)) {
        let fallback = self.views.first().cloned().unwrap_or_default();
        self.edit(|h| {
            let views = h
                .entry(ystr("views"))
                .or_insert_with(|| Yaml::Array(vec![]));
            if !matches!(views, Yaml::Array(_)) {
                *views = Yaml::Array(vec![]);
            }
            let Yaml::Array(vs) = views else { return };
            if view_at(vs, 0).is_none() {
                vs.push(view_to_yaml(&fallback)); // the view that is shown where the file has none
            }
            if let Some(Yaml::Hash(v)) = view_at(vs, vi).and_then(|i| vs.get_mut(i)) {
                f(v);
            }
        });
    }

    pub fn label(&self, prop: &str) -> String {
        if let Some((_, d)) = self.display.iter().find(|(k, _)| {
            k == prop
                || k.strip_prefix("note.") == Some(prop)
                || prop.strip_prefix("note.") == Some(k)
        }) {
            return d.clone();
        }
        match prop {
            "file.name" => "file name".into(),
            "file.basename" => "file name".into(),
            _ => prop
                .strip_prefix("note.")
                .or_else(|| prop.strip_prefix("formula."))
                .unwrap_or(prop)
                .replace("file.", "file "),
        }
    }

    pub fn errors(&self) -> Vec<String> {
        let mut e: Vec<String> = self.error.iter().cloned().collect();
        if let Some(Yaml::Array(vs)) = self.doc.as_hash().and_then(|h| yget(h, "views")) {
            e.extend(
                vs.iter()
                    .filter(|v| v.as_hash().is_none())
                    .take(1)
                    .map(|v| format!("views: {} is not a view and is passed over", one_line(v))),
            );
        }
        e.extend(self.filters.iter().flat_map(|f| f.errors()));
        e.extend(
            self.formulas
                .iter()
                .filter_map(|(k, r)| r.as_ref().err().map(|x| format!("formula {k}: {x}"))),
        );
        e
    }
}

fn view_from(h: &Hash) -> View {
    let s = |k: &str| yget(h, k).and_then(ytext);
    let list = |k: &str| {
        yget(h, k)
            .and_then(|v| v.as_vec())
            .map(|v| v.iter().filter_map(ytext).collect::<Vec<_>>())
    };
    let dir_desc = |m: &Hash| {
        yget(m, "direction")
            .and_then(ytext)
            .is_some_and(|d| d.eq_ignore_ascii_case("desc"))
    };
    View {
        kind: s("type").unwrap_or_else(|| "table".into()),
        name: s("name").unwrap_or_else(|| "View".into()),
        limit: yget(h, "limit")
            .and_then(|v| v.as_i64())
            .filter(|n| *n > 0)
            .map(|n| n as usize),
        filters: yget(h, "filters").map(Filter::from_yaml),
        order: list("order").unwrap_or_default(),
        sort: yget(h, "sort")
            .and_then(|v| v.as_vec())
            .map(|v| {
                v.iter()
                    .filter_map(|x| x.as_hash())
                    .filter_map(|m| Some((yget(m, "property").and_then(ytext)?, dir_desc(m))))
                    .collect()
            })
            .unwrap_or_default(),
        group: yget(h, "groupBy").and_then(|g| match g {
            Yaml::Hash(m) => Some((yget(m, "property").and_then(ytext)?, dir_desc(m))),
            other => ytext(other).map(|p| (p, false)),
        }),
        group_order: list("groupOrder"),
        summaries: yget(h, "summaries")
            .and_then(|v| v.as_hash())
            .map(|m| {
                m.iter()
                    .filter_map(|(k, v)| Some((ytext(k)?, ytext(v)?)))
                    .collect()
            })
            .unwrap_or_default(),
        image: s("image"),
        raw: h.clone(),
    }
}

fn view_to_yaml(v: &View) -> Yaml {
    let mut h = Hash::new();
    h.insert(ystr("type"), ystr(&v.kind));
    h.insert(ystr("name"), ystr(&v.name));
    if !v.order.is_empty() {
        h.insert(
            ystr("order"),
            Yaml::Array(v.order.iter().map(|o| ystr(o)).collect()),
        );
    }
    Yaml::Hash(h)
}

/// Build a new view's YAML.
pub fn new_view(kind: &str, name: &str, order: &[String]) -> Yaml {
    view_to_yaml(&View {
        kind: kind.into(),
        name: name.into(),
        order: order.to_vec(),
        ..Default::default()
    })
}

pub fn set_key(h: &mut Hash, k: &str, v: Option<Yaml>) {
    match v {
        Some(v) => {
            h.insert(ystr(k), v);
        }
        None => {
            h.remove(&ystr(k));
        }
    }
}

pub fn sort_yaml(sort: &[(String, bool)]) -> Option<Yaml> {
    (!sort.is_empty()).then(|| {
        Yaml::Array(
            sort.iter()
                .map(|(p, d)| {
                    let mut m = Hash::new();
                    m.insert(ystr("property"), ystr(p));
                    m.insert(ystr("direction"), ystr(if *d { "DESC" } else { "ASC" }));
                    Yaml::Hash(m)
                })
                .collect(),
        )
    })
}

pub fn group_yaml(g: &Option<(String, bool)>) -> Option<Yaml> {
    g.as_ref().map(|(p, d)| {
        let mut m = Hash::new();
        m.insert(ystr("property"), ystr(p));
        m.insert(ystr("direction"), ystr(if *d { "DESC" } else { "ASC" }));
        Yaml::Hash(m)
    })
}

pub fn list_yaml(items: &[String]) -> Option<Yaml> {
    (!items.is_empty()).then(|| Yaml::Array(items.iter().map(|s| ystr(s)).collect()))
}

pub fn ystring(s: &str) -> Yaml {
    ystr(s)
}

// ---------------- running a view ----------------

/// Expression for a property id: `file.x`, `formula.x`, `note.x` or a bare note property.
pub fn prop_expr(id: &str) -> Expr {
    match expr::parse(id) {
        Ok(e) => e,
        Err(_) => Expr::Member(
            Box::new(Expr::Ident("note".into())),
            id.strip_prefix("note.").unwrap_or(id).to_string(),
        ),
    }
}

pub struct OutRow {
    pub row: usize,
    pub cells: Vec<Value>,
}

pub struct Group {
    /// None when not grouped
    pub key: Option<Value>,
    pub label: String,
    pub rows: Vec<OutRow>,
    pub summaries: Vec<Option<String>>,
}

pub struct Results {
    pub cols: Vec<String>,
    pub groups: Vec<Group>,
    pub total: usize,
    pub errors: Vec<String>,
}

pub fn run(base: &Base, vi: usize, ix: &Index, this: Option<usize>, search: &str) -> Results {
    #[cfg(any(test, feature = "test-hooks"))]
    crate::test_hooks::bump(&crate::test_hooks::BASE_RUNS);
    if let Some(error) = &base.error {
        return Results {
            cols: vec![],
            groups: vec![],
            total: 0,
            errors: vec![error.clone()],
        };
    }
    let view = base
        .views
        .get(vi)
        .or(base.views.first())
        .cloned()
        .unwrap_or_default();
    let cols = if view.order.is_empty() {
        vec!["file.name".to_string()]
    } else {
        view.order.clone()
    };
    let col_exprs: Vec<Expr> = cols.iter().map(|c| prop_expr(c)).collect();
    let sort_exprs: Vec<(Expr, bool)> = view.sort.iter().map(|(p, d)| (prop_expr(p), *d)).collect();
    let group_expr = view.group.as_ref().map(|(p, _)| prop_expr(p));
    let q = search.trim().to_lowercase();
    let mut errors = base.errors();
    errors.extend(view.filters.iter().flat_map(|f| f.errors()));
    // what failed for some file, once for each filter, column, sort and group (the first file's)
    let mut filter_failed = None;
    let mut failed: Vec<(String, String)> = vec![];
    let mut value = |env: &mut Env, what: &str, e: &Expr| {
        env.eval(e).unwrap_or_else(|err| {
            if !failed.iter().any(|(w, _)| w == what) {
                failed.push((what.to_string(), err));
            }
            Value::Null
        })
    };
    // (row, cells, sort keys, group key)
    let mut hits: Vec<(usize, Vec<Value>, Vec<expr::SortKey>, Value)> = vec![];
    for i in 0..ix.rows.len() {
        let mut env = Env {
            ix,
            row: i,
            this,
            formulas: &base.formulas,
            vars: vec![],
            depth: 0,
        };
        if base
            .filters
            .as_ref()
            .is_some_and(|f| !f.eval(&mut env, &mut filter_failed))
            || view
                .filters
                .as_ref()
                .is_some_and(|f| !f.eval(&mut env, &mut filter_failed))
        {
            continue;
        }
        let cells: Vec<Value> = col_exprs
            .iter()
            .zip(&cols)
            .map(|(e, c)| value(&mut env, c, e))
            .collect();
        if !q.is_empty()
            && !ix.rows[i].basename.to_lowercase().contains(&q)
            && !cells
                .iter()
                .any(|c| display(ix, c).to_lowercase().contains(&q))
        {
            continue;
        }
        let keys = sort_exprs
            .iter()
            .zip(&view.sort)
            .map(|((e, _), (p, _))| expr::sort_key(ix, &value(&mut env, p, e)))
            .collect();
        let gk = group_expr
            .as_ref()
            .zip(view.group.as_ref())
            .map(|(e, (p, _))| value(&mut env, p, e))
            .unwrap_or(Value::Null);
        hits.push((i, cells, keys, gk));
    }
    errors.extend(filter_failed.filter(|e| !errors.contains(e))); // what cannot be read is said already
    errors.extend(
        failed
            .into_iter()
            .map(|(what, e)| format!("{}: {e}", base.label(&what))),
    );
    if !sort_exprs.is_empty() {
        hits.sort_by(|a, b| {
            for (k, (_, desc)) in sort_exprs.iter().enumerate() {
                let o = a.2[k].cmp(&b.2[k]);
                // empty values go last, whichever way the rest runs
                let o = if *desc && a.2[k] != expr::SortKey::Empty && b.2[k] != expr::SortKey::Empty
                {
                    o.reverse()
                } else {
                    o
                };
                if o != std::cmp::Ordering::Equal {
                    return o;
                }
            }
            std::cmp::Ordering::Equal
        });
    }
    if let Some(l) = view.limit {
        hits.truncate(l);
    }
    let total = hits.len();
    // group
    let mut groups: Vec<Group> = vec![];
    if let Some((_, desc)) = &view.group {
        // label -> place in `groups`: one lookup per row, not a walk over all groups
        let mut at: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
        for (row, cells, _, gk) in hits {
            let gks = if let Value::List(l) = &gk {
                if l.is_empty() {
                    vec![Value::Null]
                } else {
                    l.clone()
                }
            } else {
                vec![gk]
            };
            for k in gks {
                let label = display(ix, &k);
                match at.get(&label) {
                    Some(&gi) => groups[gi].rows.push(OutRow {
                        row,
                        cells: cells.clone(),
                    }),
                    None => {
                        at.insert(label.clone(), groups.len());
                        groups.push(Group {
                            key: Some(k),
                            label,
                            rows: vec![OutRow {
                                row,
                                cells: cells.clone(),
                            }],
                            summaries: vec![],
                        });
                    }
                }
            }
        }
        // groups that sort alike ("A", "a") stand by their label, however the rows came
        groups
            .sort_by_cached_key(|g| (expr::sort_key(ix, g.key.as_ref().unwrap()), g.label.clone()));
        if *desc {
            groups.reverse();
        }
        if let Some(order) = &view.group_order {
            // listed groups first, in that order; the rest keep their sorted place after them
            let mut place: std::collections::HashMap<&str, usize> =
                std::collections::HashMap::new();
            for (i, o) in order.iter().enumerate() {
                place.entry(o).or_insert(i); // the first of a label listed twice counts
            }
            let at = |l: &str| place.get(l).copied().unwrap_or(usize::MAX);
            // "null" in the order also names the group without a value
            groups.sort_by_cached_key(|g| {
                if g.label.is_empty() {
                    at("").min(at("null"))
                } else {
                    at(&g.label)
                }
            });
        }
    } else {
        groups.push(Group {
            key: None,
            label: String::new(),
            rows: hits
                .into_iter()
                .map(|(row, cells, _, _)| OutRow { row, cells })
                .collect(),
            summaries: vec![],
        });
    }
    // summaries
    let summarize = |rows: &[&OutRow]| -> Vec<Option<String>> {
        cols.iter()
            .enumerate()
            .map(|(ci, c)| {
                let name = view
                    .summaries
                    .iter()
                    .find(|(p, _)| {
                        p == c
                            || p.strip_prefix("note.") == Some(c)
                            || c.strip_prefix("note.") == Some(p)
                    })?
                    .1
                    .clone();
                let vals: Vec<Value> = rows.iter().map(|r| r.cells[ci].clone()).collect();
                Some(summary(&name, &vals, base, ix))
            })
            .collect()
    };
    for g in &mut groups {
        let refs: Vec<&OutRow> = g.rows.iter().collect();
        g.summaries = summarize(&refs);
    }
    Results {
        cols,
        groups,
        total,
        errors,
    }
}

pub const SUMMARIES: [&str; 14] = [
    "Average",
    "Min",
    "Max",
    "Sum",
    "Range",
    "Median",
    "Stddev",
    "Earliest",
    "Latest",
    "Checked",
    "Unchecked",
    "Empty",
    "Filled",
    "Unique",
];

/// One summary over the values of a column.
pub fn summary(name: &str, vals: &[Value], base: &Base, ix: &Index) -> String {
    // NaN and the infinities are no numbers to summarize: one of them would be the whole result
    let nums: Vec<f64> = vals
        .iter()
        .filter_map(|v| {
            if let Value::Num(n) = v {
                Some(*n)
            } else {
                v.num().filter(|_| matches!(v, Value::Str(_)))
            }
        })
        .filter(|n| n.is_finite())
        .collect();
    let dates: Vec<jiff::civil::DateTime> = vals
        .iter()
        .filter_map(|v| {
            if let Value::Date(d, _) = v {
                Some(*d)
            } else {
                None
            }
        })
        .collect();
    let f = expr::fmt_num;
    let mean = || nums.iter().sum::<f64>() / nums.len() as f64;
    let none = || "—".to_string();
    match name {
        "Average" if !nums.is_empty() => f((mean() * 1000.0).round() / 1000.0),
        "Min" if !nums.is_empty() => f(nums.iter().cloned().fold(f64::MAX, f64::min)),
        "Max" if !nums.is_empty() => f(nums.iter().cloned().fold(f64::MIN, f64::max)),
        "Sum" => f(nums.iter().sum()),
        "Range" if !dates.is_empty() => {
            let (a, b) = (dates.iter().min().unwrap(), dates.iter().max().unwrap());
            b.since(*a).map(|s| expr::fmt_dur(&s)).unwrap_or_default()
        }
        "Range" if !nums.is_empty() => f(nums.iter().cloned().fold(f64::MIN, f64::max)
            - nums.iter().cloned().fold(f64::MAX, f64::min)),
        "Median" if !nums.is_empty() => {
            let mut v = nums.clone();
            v.sort_by(f64::total_cmp);
            let m = v.len() / 2;
            f(if v.len().is_multiple_of(2) {
                (v[m - 1] + v[m]) / 2.0
            } else {
                v[m]
            })
        }
        "Stddev" if !nums.is_empty() => {
            let m = mean();
            f(
                ((nums.iter().map(|x| (x - m).powi(2)).sum::<f64>() / nums.len() as f64).sqrt()
                    * 1000.0)
                    .round()
                    / 1000.0,
            )
        }
        "Earliest" if !dates.is_empty() => expr::fmt_date(dates.iter().min().unwrap(), false),
        "Latest" if !dates.is_empty() => expr::fmt_date(dates.iter().max().unwrap(), false),
        "Checked" => vals
            .iter()
            .filter(|v| matches!(v, Value::Bool(true)))
            .count()
            .to_string(),
        "Unchecked" => vals
            .iter()
            .filter(|v| !matches!(v, Value::Bool(true)))
            .count()
            .to_string(),
        "Empty" => vals.iter().filter(|v| v.is_empty()).count().to_string(),
        "Filled" => vals.iter().filter(|v| !v.is_empty()).count().to_string(),
        "Unique" => {
            let mut seen: Vec<String> = vals
                .iter()
                .filter(|v| !v.is_empty())
                .map(|v| display(ix, v))
                .collect();
            seen.sort();
            seen.dedup();
            seen.len().to_string()
        }
        custom => match base.custom_summaries.iter().find(|(k, _)| k == custom) {
            Some((_, src)) => match expr::parse(src) {
                Ok(e) => {
                    let mut env = Env {
                        ix,
                        row: 0,
                        this: None,
                        formulas: &base.formulas,
                        vars: vec![("values".into(), Value::List(vals.to_vec()))],
                        depth: 0,
                    };
                    env.eval(&e).map(|v| display(ix, &v)).unwrap_or_else(|e| e)
                }
                Err(e) => e,
            },
            None => none(),
        },
    }
}

/// Property ids offered in the menus: file properties, note properties seen in the vault, formulas.
pub fn known_props(base: &Base, ix: &Index) -> Vec<String> {
    #[cfg(any(test, feature = "test-hooks"))]
    crate::test_hooks::bump(&crate::test_hooks::VAULT_SCANS);
    let mut out: Vec<String> = [
        "file.name",
        "file.path",
        "file.folder",
        "file.ext",
        "file.size",
        "file.ctime",
        "file.mtime",
        "file.tags",
        "file.links",
        "file.backlinks",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let mut notes: Vec<String> = ix
        .rows
        .iter()
        .flat_map(|r| r.props.iter().map(|(k, _)| k.clone()))
        .collect();
    notes.sort_by_key(|k| k.to_lowercase());
    notes.dedup();
    out.extend(notes.into_iter().map(|k| format!("note.{k}")));
    out.extend(base.formula_src.iter().map(|(k, _)| format!("formula.{k}")));
    out
}

/// The note property a column edits, if it is a plain note property.
pub fn note_key(prop: &str) -> Option<String> {
    if prop.starts_with("file.")
        || prop.starts_with("formula.")
        || prop.starts_with("this.")
        || prop.contains('(')
    {
        return None;
    }
    Some(prop.strip_prefix("note.").unwrap_or(prop).to_string())
}

// ---------- the vault as Bases sees it ----------

/// The local date and time of a file time (`created`, `modified`), if there is one.
pub fn to_datetime(t: std::io::Result<SystemTime>) -> Option<jiff::civil::DateTime> {
    let ts = jiff::Timestamp::try_from(t.ok()?).ok()?;
    Some(ts.to_zoned(jiff::tz::TimeZone::system()).datetime())
}

/// A front matter value as Bases sees it (links, numbers, booleans, dates are recognised).
pub fn prop_value(s: &str, quoted: bool) -> Value {
    let t = s.trim();
    if let Some(inner) = t.strip_prefix("[[").and_then(|x| x.strip_suffix("]]")) {
        let (target, disp) = inner
            .split_once('|')
            .map(|(a, b)| (a.to_string(), Some(b.to_string())))
            .unwrap_or((inner.to_string(), None));
        return Value::Link(target, disp);
    }
    if quoted {
        return Value::Str(s.to_string());
    }
    match t {
        "true" => return Value::Bool(true),
        "false" => return Value::Bool(false),
        "" | "null" | "~" => return Value::Null,
        _ => {}
    }
    if let Ok(n) = t.parse::<f64>() {
        return Value::Num(n);
    }
    if let Some((d, time)) = expr::parse_date(t) {
        return Value::Date(d, time);
    }
    Value::Str(s.to_string())
}

/// What a text typed into a base cell makes of the property `key`, which was `old`: `None`
/// removes it. What is typed is taken as it is typed.
pub fn typed(key: &str, old: Option<&props::Val>, value: Option<String>) -> Option<props::Val> {
    let v = value?;
    if !matches!(old, Some(props::Val::List(_)))
        && !(old.is_none() && (key == "tags" || key == "aliases"))
    {
        // a text in quotes stays one: `"true"` edited to false is the text "false"
        return Some(props::Val::Text(
            v,
            matches!(old, Some(props::Val::Text(_, true))),
        ));
    }
    // a list is edited as the items of a YAML list on one line; what YAML does not
    // read as one is taken item by item between the commas
    let mut items = props::flow_items(&v).unwrap_or_else(|| {
        v.split(',')
            .map(|s| (s.trim().to_string(), false))
            .collect()
    });
    if key == "tags" {
        items
            .iter_mut()
            .for_each(|(s, _)| *s = s.trim_start_matches('#').to_string());
    }
    Some(props::Val::List(
        items
            .into_iter()
            .filter(|(s, q)| *q || !s.is_empty())
            .collect(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use expr::Row;

    #[test]
    fn parse_run_and_write_back() {
        let src = "filters:\n  and:\n    - file.hasTag(\"book\")\nformulas:\n  ppp: \"price / pages\"\nproperties:\n  status:\n    displayName: Status\nviews:\n  - type: table\n    name: Books\n    order:\n      - file.name\n      - status\n      - formula.ppp\n    sort:\n      - property: price\n        direction: DESC\n    summaries:\n      price: Sum\n  - type: cards\n    name: Gallery\n";
        let b = Base::parse(src);
        assert_eq!(b.views.len(), 2);
        assert_eq!(b.views[0].sort, vec![("price".into(), true)]);
        assert_eq!(b.label("status"), "Status");
        let mk = |n: &str, tag: &str, price: f64| Row {
            path: format!("{n}.md"),
            name: format!("{n}.md"),
            basename: n.into(),
            ext: "md".into(),
            tags: vec![tag.into()],
            props: vec![
                ("price".into(), Value::Num(price)),
                ("pages".into(), Value::Num(100.0)),
                ("status".into(), Value::Str("open".into())),
            ],
            ..Default::default()
        };
        let ix = Index::new(vec![
            mk("A", "#book", 5.0),
            mk("B", "#book", 9.0),
            mk("C", "#other", 1.0),
        ]);
        let r = run(&b, 0, &ix, None, "");
        let names: Vec<String> = r.groups[0]
            .rows
            .iter()
            .map(|o| ix.rows[o.row].basename.clone())
            .collect();
        assert_eq!(names, vec!["B", "A"]);
        assert_eq!(r.total, 2);
        // write back keeps the structure
        let mut b2 = b.clone();
        b2.edit_view(0, |v| set_key(v, "limit", Some(Yaml::Integer(1))));
        let again = Base::parse(&b2.to_text());
        assert_eq!(again.views[0].limit, Some(1));
        assert_eq!(again.views.len(), 2);
        assert_eq!(again.formula_src, b.formula_src);
        assert_eq!(run(&again, 0, &ix, None, "").total, 1);
        assert_eq!(
            summary("Sum", &[Value::Num(1.0), Value::Num(2.5)], &b, &ix),
            "3.5"
        );
    }

    fn row(n: &str, props: Vec<(&str, Value)>) -> Row {
        Row {
            path: format!("{n}.md"),
            name: format!("{n}.md"),
            basename: n.into(),
            ext: "md".into(),
            props: props.into_iter().map(|(k, v)| (k.to_string(), v)).collect(),
            ..Default::default()
        }
    }

    /// Audit 10. The views were counted without what is no view in the list, the YAML with
    /// it: the second view shown was the first one changed, or deleted.
    #[test]
    fn a_view_is_edited_and_found_where_it_stands_in_a_list_with_other_things() {
        let src = "views:\n  - placeholder\n  - type: table\n    name: First\n  - 7\n  - type: cards\n    name: Second\n  - [a, b]\n";
        let names = |b: &Base| b.views.iter().map(|v| v.name.clone()).collect::<Vec<_>>();
        let mut b = Base::parse(src);
        assert_eq!(
            (names(&b), b.error.is_none()),
            (vec!["First".to_string(), "Second".to_string()], true)
        );
        assert_eq!(
            b.errors(),
            ["views: placeholder is not a view and is passed over"]
        );
        b.edit_view(1, |h| set_key(h, "name", Some(ystr("Changed"))));
        assert_eq!(names(&b), ["First", "Changed"]);
        b.edit_view(0, |h| set_key(h, "limit", Some(Yaml::Integer(3))));
        assert_eq!(
            (names(&b), b.views[0].limit, b.views[1].limit),
            (
                vec!["First".to_string(), "Changed".to_string()],
                Some(3),
                None
            )
        );
        b.edit_view(2, |h| set_key(h, "name", Some(ystr("None")))); // no such view: nothing is changed
        assert_eq!(names(&b), ["First", "Changed"]);
        // what is no view stays where it was, in the file as well
        let again = Base::parse(&b.to_text());
        assert_eq!(names(&again), ["First", "Changed"]);
        let Yaml::Array(vs) = &again.doc["views"] else {
            panic!()
        };
        assert_eq!(
            (
                vs.len(),
                vs[0].as_str(),
                vs[2].as_i64(),
                vs[4].as_vec().map(|v| v.len())
            ),
            (5, Some("placeholder"), Some(7), Some(2))
        );
        assert_eq!(
            [view_at(vs, 0), view_at(vs, 1), view_at(vs, 2)],
            [Some(1), Some(3), None]
        );

        // a list without a view, and what is no list: the view that is shown is written, not something else edited
        let mut b = Base::parse("views:\n  - placeholder\n");
        assert_eq!(names(&b), ["Table"]);
        b.edit_view(0, |h| set_key(h, "name", Some(ystr("Mine"))));
        assert_eq!(
            (names(&b), b.doc["views"][0].as_str()),
            (vec!["Mine".to_string()], Some("placeholder"))
        );
        for text in [
            "views: soon\n",
            "views:\n  type: cards\n  filters: onlyMine\n",
        ] {
            let mut malformed = Base::parse(text);
            let original = malformed.doc.clone();
            assert!(malformed.error.is_some());
            assert_eq!(malformed.errors().len(), 1);
            let ix = Index::new(vec![row("Plan", vec![])]);
            let result = run(&malformed, 0, &ix, None, "");
            assert!(result.groups.is_empty() && result.total == 0 && !result.errors.is_empty());
            malformed.edit_view(0, |h| set_key(h, "name", Some(ystr("Mine"))));
            assert_eq!(malformed.doc, original);
            // (that the app leaves such a file alone, `file_reads`, is tested with the app)
        }
        // as before
        for fine in ["", "views:\n", "views: []\n", NEW_BASE] {
            assert_eq!(Base::parse(fine).errors(), [""; 0], "{fine:?}");
        }
        let mut b = Base::parse("");
        b.edit_view(0, |h| set_key(h, "name", Some(ystr("Mine"))));
        assert_eq!(
            b.to_text(),
            "views:\n  - type: table\n    order:\n      - file.name\n    name: Mine\n"
        );
    }

    /// Audit 10. YAML that is no filter was left out of its group: `and` of what is left
    /// held for more files, for all of them where nothing was left.
    #[test]
    fn what_is_no_filter_is_reported_and_holds_for_no_file() {
        let ix = Index::new(vec![
            row("A", vec![("n", Value::Num(1.0))]),
            row("B", vec![("n", Value::Num(2.0))]),
        ]);
        let shown = |src: &str| -> (String, Vec<String>) {
            let r = run(&Base::parse(src), 0, &ix, None, "");
            (
                r.groups
                    .iter()
                    .flat_map(|g| &g.rows)
                    .map(|o| ix.rows[o.row].basename.as_str())
                    .collect(),
                r.errors,
            )
        };
        let view = "views:\n  - type: table\n";
        for (filters, what) in [
            (
                "filters:\n  and:\n    - notAFilter: value\n",
                "notAFilter: value",
            ),
            (
                "filters:\n  and:\n    - n == 1\n    - notAFilter: value\n",
                "notAFilter: value",
            ),
            (
                "filters:\n  and:\n    - n == 1\n    - [n == 1]\n",
                "- n == 1",
            ),
            (
                "filters:\n  and:\n    - n == 1\n    - and: n == 1\n",
                "and: n == 1",
            ),
            (
                "filters:\n  and:\n    - n == 1\n    - and: [n == 1]\n      or: [n == 2]\n",
                "and: - n == 1 or: - n == 2",
            ),
            (
                "filters:\n  and:\n    - or:\n      - not:\n        - {}\n",
                "{}",
            ),
            ("filters:\n  - n == 1\n", "- n == 1"),
            ("filters:\n  nand: [n == 1]\n", "nand: - n == 1"),
            ("filters:\n  and: n == 1\n", "and: n == 1"),
        ] {
            let b = Base::parse(&format!("{filters}{view}"));
            assert_eq!(
                b.errors(),
                [format!(
                    "{what}: not a filter (a formula, or one of “and”, “or”, “not” with a list)"
                )],
                "{filters}"
            );
            assert_eq!(shown(&format!("{filters}{view}")).0, "", "{filters}");
            // the same in the filter of a view, and it is written back as it was
            let of_view = format!(
                "{view}    filters:\n{}",
                filters
                    .lines()
                    .skip(1)
                    .map(|l| format!("    {l}\n"))
                    .collect::<String>()
            );
            let (rows, errors) = shown(&of_view);
            assert_eq!((rows.as_str(), errors.len()), ("", 1), "{of_view}");
            let mut b = Base::parse(&of_view);
            let y = b.views[0].filters.as_ref().unwrap().to_yaml();
            let before = b.doc.clone();
            b.edit_view(0, |h| set_key(h, "filters", Some(y)));
            assert_eq!(b.doc, before, "{of_view}");
        }
        // under `not` it is not "every file", and a formula that cannot be read is no more of one;
        // beside what holds without it, it is not asked
        for (filters, want) in [
            ("not:\n    - n == 1\n    - bad: 1\n", ""),
            ("not:\n    - bad: 1\n", ""),
            ("not:\n    - n >\n", ""),
            ("or:\n    - n == 1\n    - bad: 1\n", "A"),
            (
                "and:\n    - n == 1\n    - not:\n      - not:\n        - bad: 1\n",
                "",
            ),
        ] {
            let (rows, errors) = shown(&format!("filters:\n  {filters}{view}"));
            assert_eq!((rows.as_str(), errors.len()), (want, 1), "{filters}");
        }
        // what is a filter is one as before
        for (filters, want) in [
            ("", "AB"),
            ("filters: n == 1\n", "A"),
            ("filters:\n  and: []\n", "AB"),
            (
                "filters:\n  and:\n    - n >= 1\n    - or:\n      - n == 2\n      - not:\n        - n != 1\n",
                "AB",
            ),
            ("filters:\n  not:\n    - n == 1\n", "B"),
            ("filters: true\n", "AB"),
            ("filters: 1\n", "AB"),
        ] {
            assert_eq!(
                shown(&format!("{filters}{view}")),
                (want.to_string(), vec![]),
                "{filters}"
            );
        }
    }

    /// Audit 17. A formula that fails for a file left its cell empty and said nothing; a
    /// filter that fails left the file out. Each is said once, however many files there are.
    #[test]
    fn a_formula_that_fails_is_reported_once_for_all_rows() {
        let ix = Index::new(
            (0..500)
                .map(|i| row(&format!("R{i}"), vec![("n", Value::Num(i as f64))]))
                .collect(),
        );
        let src = |more: &str| {
            format!(
                "formulas:\n  wide: '\"ab\".repeat(n * 1000)'\n  fixed: 'n.toFixed(n)'\nproperties:\n  formula.fixed:\n    displayName: Fixed\nviews:\n  - type: table\n    order: [file.name, formula.wide, formula.fixed]\n{more}"
            )
        };
        let r = run(&Base::parse(&src("")), 0, &ix, None, "");
        assert_eq!(r.total, 500);
        assert_eq!(
            r.errors,
            [
                "wide: repeat() would make a text of more than 100000 bytes",
                "Fixed: toFixed() takes 0 to 100 decimal places"
            ]
        );
        let cell = |i: usize, c: usize| display(&ix, &r.groups[0].rows[i].cells[c]);
        // up to the bound the rows have their values, past it none
        assert_eq!(
            (
                cell(50, 1).len(),
                cell(51, 1).as_str(),
                cell(100, 2).len(),
                cell(101, 2).as_str()
            ),
            (100_000, "", 104, "")
        );
        // sorted and grouped by it: once more each, not once a file
        let r = run(
            &Base::parse(&src(
                "    sort:\n      - property: formula.wide\n        direction: ASC\n    groupBy: formula.fixed\n",
            )),
            0,
            &ix,
            None,
            "",
        );
        assert_eq!((r.total, r.errors.len()), (500, 2));
        // a filter that fails holds for no file, and says so
        let r = run(
            &Base::parse(&src(
                "    filters:\n      or:\n        - n < 3\n        - '\"ab\".repeat(n * 1000) != \"\"'\n",
            )),
            0,
            &ix,
            None,
            "",
        );
        assert_eq!(r.total, 3 + 48, "the files it holds for, and no others"); // n < 3, and 3..=50 where the text can be made
        assert_eq!(
            r.errors[0],
            "\"ab\".repeat(n * 1000) != \"\": repeat() would make a text of more than 100000 bytes"
        );
        assert_eq!(
            r.errors.len(),
            1,
            "the rows that are left have their values"
        );
    }

    #[test]
    fn numeric_summaries_ignore_nan_and_infinities() {
        // a formula column as a base really makes one: 0/0 is NaN, ±1/0 the infinities
        let pairs = [
            (0.0, 0.0),
            (1.0, 0.0),
            (4.0, 2.0),
            (-1.0, 0.0),
            (8.0, 2.0),
            (6.0, 2.0),
        ];
        let rows: Vec<Row> = pairs
            .iter()
            .enumerate()
            .map(|(i, (a, b))| {
                row(
                    &format!("N{i}"),
                    vec![("a", Value::Num(*a)), ("b", Value::Num(*b))],
                )
            })
            .collect();
        let ix = Index::new(rows);
        for (name, want) in [
            ("Median", "3"),
            ("Average", "3"),
            ("Min", "2"),
            ("Max", "4"),
            ("Sum", "9"),
            ("Range", "2"),
            ("Stddev", "0.816"),
        ] {
            let b = Base::parse(&format!(
                "formulas:\n  r: \"a / b\"\nviews:\n  - type: table\n    order: [formula.r]\n    summaries:\n      formula.r: {name}\n"
            ));
            let r = run(&b, 0, &ix, None, "");
            let cells: Vec<f64> = r.groups[0]
                .rows
                .iter()
                .map(|o| o.cells[0].num().unwrap())
                .collect();
            assert_eq!(
                cells.iter().filter(|n| !n.is_finite()).count(),
                3,
                "the column must hold the nonfinite values: {cells:?}"
            );
            assert_eq!(r.groups[0].summaries[0].as_deref(), Some(want), "{name}");
        }
        // an even count of finite values, with NaN of either sign and in text
        let b = Base::parse("");
        let vals = [
            Value::Num(f64::NAN),
            Value::Num(1.0),
            Value::Num(-f64::NAN),
            Value::Str("NaN".into()),
            Value::Str("inf".into()),
            Value::Num(2.0),
        ];
        assert_eq!(summary("Median", &vals, &b, &ix), "1.5");
        // nothing finite is nothing to summarize
        let none = [
            Value::Num(f64::NAN),
            Value::Num(f64::INFINITY),
            Value::Num(f64::NEG_INFINITY),
        ];
        for name in ["Median", "Average", "Min", "Max", "Range", "Stddev"] {
            assert_eq!(summary(name, &none, &b, &ix), "—", "{name}");
        }
        assert_eq!(summary("Sum", &none, &b, &ix), "0");
        assert_eq!(summary("Filled", &none, &b, &ix), "3"); // counted as cells all the same
    }

    #[test]
    fn grouping_keeps_rows_lists_order_and_summaries() {
        let s = |t: &str| Value::Str(t.into());
        let ix = Index::new(vec![
            row(
                "A",
                vec![
                    ("g", Value::List(vec![s("x"), s("y")])),
                    ("n", Value::Num(1.0)),
                ],
            ),
            row(
                "B",
                vec![("g", Value::List(vec![])), ("n", Value::Num(2.0))],
            ),
            row("C", vec![("g", s("y")), ("n", Value::Num(4.0))]),
            row("D", vec![("n", Value::Num(8.0))]),
            row(
                "E",
                vec![
                    ("g", Value::List(vec![s("x"), s("x")])),
                    ("n", Value::Num(16.0)),
                ],
            ),
            row("F", vec![("g", s("z")), ("n", Value::Num(32.0))]),
            row("G", vec![("g", s("null")), ("n", Value::Num(64.0))]),
        ]);
        let got = |extra: &str| -> Vec<(String, String, String)> {
            let b = Base::parse(&format!(
                "views:\n  - type: table\n    order: [file.name, n]\n    summaries:\n      n: Sum\n{extra}"
            ));
            let r = run(&b, 0, &ix, None, "");
            assert_eq!(r.total, 7);
            r.groups
                .iter()
                .map(|g| {
                    (
                        g.label.clone(),
                        g.rows
                            .iter()
                            .map(|o| ix.rows[o.row].basename.as_str())
                            .collect(),
                        g.summaries[1].clone().unwrap(),
                    )
                })
                .collect()
        };
        let want = |v: &[(&str, &str, &str)]| -> Vec<(String, String, String)> {
            v.iter()
                .map(|(a, b, c)| (a.to_string(), b.to_string(), c.to_string()))
                .collect()
        };
        // a note is in each group of its list, twice where the list names one twice; no value and an empty list are one group, last
        let asc = [
            ("null", "G", "64"),
            ("x", "AEE", "33"),
            ("y", "AC", "5"),
            ("z", "F", "32"),
            ("", "BD", "10"),
        ];
        assert_eq!(got("    groupBy: g\n"), want(&asc));
        let mut desc = asc;
        desc.reverse();
        assert_eq!(
            got("    groupBy:\n      property: g\n      direction: DESC\n"),
            want(&desc)
        );
        // listed groups first ("null" names the group without a value too, the first listing of a label counts), the rest as sorted
        assert_eq!(
            got("    groupBy: g\n    groupOrder: [z, \"null\", y, z]\n"),
            want(&[asc[3], asc[0], asc[4], asc[2], asc[1]])
        );
        assert_eq!(
            got("    groupBy: g\n    groupOrder: [y, \"\"]\n"),
            want(&[asc[2], asc[4], asc[0], asc[1], asc[3]])
        );
    }

    #[test]
    fn many_groups_keep_first_seen_rows_and_sorted_order() {
        // every row its own group and a second, shared by ten: what the per-row walk over all groups made slow
        let n = 20_000;
        let ix = Index::new(
            (0..n)
                .map(|i| {
                    row(
                        &format!("R{i}"),
                        vec![(
                            "g",
                            Value::List(vec![
                                Value::Num((n - i) as f64),
                                Value::Str(format!("s{}", i % 10)),
                            ]),
                        )],
                    )
                })
                .collect(),
        );
        let b = Base::parse("views:\n  - type: table\n    groupBy: g\n    groupOrder: [s3]\n");
        let r = run(&b, 0, &ix, None, "");
        assert_eq!(r.groups.len(), n + 10);
        assert_eq!(r.groups[0].label, "s3");
        assert_eq!(
            r.groups[0].rows.iter().map(|o| o.row).collect::<Vec<_>>(),
            (3..n).step_by(10).collect::<Vec<_>>()
        );
        assert_eq!(r.groups.iter().map(|g| g.rows.len()).sum::<usize>(), 2 * n);
        let nums: Vec<&Group> = r
            .groups
            .iter()
            .filter(|g| matches!(g.key, Some(Value::Num(_))))
            .collect();
        assert_eq!(nums.len(), n);
        assert!(
            nums.iter()
                .enumerate()
                .all(|(i, g)| g.label == (i + 1).to_string()
                    && g.rows.len() == 1
                    && g.rows[0].row == n - 1 - i)
        );
    }

    #[test]
    fn rows_and_groups_sort_the_same_however_the_notes_stand() {
        let s = |t: &str| Value::Str(t.into());
        let date = |t: &str| Value::Date(expr::parse_date(t).unwrap().0, false);
        // "2" < "10" by number, "10" < "11a" and "11a" < "2" by text: what went round in a circle
        let vals = vec![
            s("2"),
            s("10"),
            s("11a"),
            Value::Num(3.0),
            s("1a"),
            s("abc"),
            s("Abd"),
            date("2024-05-01"),
            s("2023-01-01"),
            Value::Bool(true),
            Value::Num(f64::NAN),
            Value::Num(-1.5),
        ];
        let want = [
            "-1.5",
            "1a",
            "2",
            "3",
            "10",
            "11a",
            "2023-01-01",
            "2024-05-01",
            "abc",
            "Abd",
            "NaN",
            "true",
            "",
            "",
        ];
        let n = vals.len() + 2;
        for turn in 0..n {
            for flip in [false, true] {
                // every rotation of the notes, forwards and backwards; two of them have no value
                let mut rows: Vec<Row> = vals
                    .iter()
                    .enumerate()
                    .map(|(i, v)| row(&format!("R{i}"), vec![("p", v.clone())]))
                    .collect();
                rows.push(row("E1", vec![]));
                rows.push(row("E2", vec![("p", s(""))]));
                rows.rotate_left(turn);
                if flip {
                    rows.reverse();
                }
                let ix = Index::new(rows);
                let shown = |extra: &str, grouped: bool| -> Vec<String> {
                    let r = run(
                        &Base::parse(&format!("views:\n  - type: table\n    order: [p]\n{extra}")),
                        0,
                        &ix,
                        None,
                        "",
                    );
                    if grouped {
                        r.groups.iter().map(|g| g.label.clone()).collect()
                    } else {
                        r.groups[0]
                            .rows
                            .iter()
                            .map(|o| display(&ix, &o.cells[0]))
                            .collect()
                    }
                };
                assert_eq!(
                    shown(
                        "    sort:\n      - property: p\n        direction: ASC\n",
                        false
                    ),
                    want,
                    "rows, turn {turn} flip {flip}"
                );
                // the other way round, the empty ones still last
                let mut desc: Vec<&str> = want[..n - 2].to_vec();
                desc.reverse();
                desc.extend(["", ""]);
                assert_eq!(
                    shown(
                        "    sort:\n      - property: p\n        direction: DESC\n",
                        false
                    ),
                    desc,
                    "rows desc, turn {turn} flip {flip}"
                );
                // groups: one for the empty, last; a descending group order is the whole order reversed, as before
                assert_eq!(
                    shown("    groupBy: p\n", true),
                    want[..n - 1],
                    "groups, turn {turn} flip {flip}"
                );
                let mut gdesc: Vec<&str> = want[..n - 1].to_vec();
                gdesc.reverse();
                assert_eq!(
                    shown(
                        "    groupBy:\n      property: p\n      direction: DESC\n",
                        true
                    ),
                    gdesc,
                    "groups desc, turn {turn} flip {flip}"
                );
            }
        }
    }

    #[test]
    fn a_second_sort_key_orders_what_the_first_holds_alike() {
        let s = |t: &str| Value::Str(t.into());
        let ix = Index::new(vec![
            row("A", vec![("a", s("x")), ("b", s("11a"))]),
            row("B", vec![("a", s("X")), ("b", s("2"))]),
            row("C", vec![("a", Value::Num(2.0)), ("b", s("z"))]),
            row("D", vec![("a", s("2.0")), ("b", s("10"))]),
            row("E", vec![("b", s("1"))]),
        ]);
        let names = |dir: &str| -> String {
            let r = run(
                &Base::parse(&format!(
                    "views:\n  - type: table\n    sort:\n      - property: a\n        direction: {dir}\n      - property: b\n        direction: ASC\n"
                )),
                0,
                &ix,
                None,
                "",
            );
            r.groups[0]
                .rows
                .iter()
                .map(|o| ix.rows[o.row].basename.as_str())
                .collect()
        };
        // 2 and "2.0", "x" and "X" are alike to the first key: the second decides
        assert_eq!(names("ASC"), "DCBAE");
        assert_eq!(names("DESC"), "BADCE");
    }
}
