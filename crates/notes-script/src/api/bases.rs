//! The functions of the `vault` module on bases (`.base`): the rows of a view, as the app
//! shows them (filters, formulas, sorting and grouping are the core's: `notes_core::bases`),
//! and the views, filters and formulas of a base, changed in its YAML with all it holds
//! besides kept. A base open in a tab shows the change.
use super::{Args, Raise, doc_text, make, of_kind, rewrite};
use crate::run::Call;
use notes_core::app::Core;
use notes_core::bases::expr::{Index, Value as Cell, display};
use notes_core::bases::{self, Base};
use notes_core::paths::rel_str;
use notes_core::vault::{Docs, Effect};
use serde_json::{Map, Value, json};
use std::path::Path;
use yaml_rust2::Yaml;
use yaml_rust2::yaml::Hash;

/// The base at `rel`, as it is shown or as on disk; one that cannot be read is an error.
fn load(core: &Core, rel: &Path, docs: &dyn Docs) -> Result<Base, Raise> {
    of_kind(core, rel, "base")?;
    readable(Base::parse(&doc_text(core, rel, docs)?))
}

fn readable(base: Base) -> Result<Base, Raise> {
    match &base.error {
        Some(e) => Err(("ValueError", e.clone())),
        None => Ok(base),
    }
}

/// The view a script means: by its name, by its place (from 0), or the first one.
fn view_arg(base: &Base, a: &Args, f: &str) -> Result<usize, Raise> {
    let none = |what: String| ("ValueError", format!("{f}(): the base has no view {what}"));
    match a.get("view") {
        None => Ok(0),
        Some(Value::String(name)) => base
            .views
            .iter()
            .position(|v| v.name == *name)
            .ok_or_else(|| none(format!("'{name}'"))),
        Some(v) => v
            .as_u64()
            .map(|i| i as usize)
            .filter(|i| *i < base.views.len())
            .ok_or_else(|| none(v.to_string())),
    }
}

/// A value of a base as a script gets it: a date as text (`2026-01-31`, with its time
/// `2026-01-31 14:05`), a link as its target, a file as its path.
fn cell(ix: &Index, v: &Cell) -> Value {
    match v {
        Cell::Null => Value::Null,
        Cell::Bool(b) => json!(b),
        Cell::Num(n) if n.fract() == 0.0 && n.abs() < 9e15 => json!(*n as i64),
        Cell::Num(n) => json!(n),
        Cell::Str(s) => json!(s),
        Cell::List(items) => Value::Array(items.iter().map(|i| cell(ix, i)).collect()),
        Cell::Link(target, _) => json!(target),
        Cell::File(i) => json!(ix.rows[*i].path),
        Cell::Obj(pairs) => Value::Object(
            pairs
                .iter()
                .map(|(k, v)| (k.clone(), cell(ix, v)))
                .collect(),
        ),
        Cell::Date(..) | Cell::Dur(_) => json!(display(ix, v)),
    }
}

/// The rows of the view `vi` of `base`: its columns, each row as {column: value} with the
/// path of its file (`file.path`), all of them in order and by group, and the summaries.
fn results(core: &Core, base: &Base, vi: usize) -> Value {
    let ix = core.vault.base_index();
    let res = bases::run(base, vi, &ix, None, "");
    let row = |r: &bases::OutRow| {
        let mut m: Map<String, Value> = res
            .cols
            .iter()
            .zip(&r.cells)
            .map(|(c, v)| (c.clone(), cell(&ix, v)))
            .collect();
        m.insert("file.path".into(), json!(rel_str(&ix.rows[r.row].rel)));
        Value::Object(m)
    };
    let groups: Vec<Value> = res
        .groups
        .iter()
        .map(|g| {
            let summaries: Map<String, Value> = res.cols.iter().zip(&g.summaries).filter_map(|(c, s)| Some((c.clone(), json!(s.as_ref()?)))).collect();
            json!({"label": g.key.as_ref().map(|_| g.label.clone()), "rows": g.rows.iter().map(row).collect::<Vec<_>>(), "summaries": summaries})
        })
        .collect();
    let rows: Vec<Value> = res
        .groups
        .iter()
        .flat_map(|g| g.rows.iter().map(row))
        .collect();
    let labels: Map<String, Value> = res
        .cols
        .iter()
        .map(|c| (c.clone(), json!(base.label(c))))
        .collect();
    json!({"view": base.views.get(vi).map(|v| v.name.clone()), "columns": res.cols, "labels": labels, "rows": rows, "groups": groups, "total": res.total, "errors": res.errors})
}

fn to_yaml(v: &Value) -> Yaml {
    match v {
        Value::Null => Yaml::Null,
        Value::Bool(b) => Yaml::Boolean(*b),
        Value::Number(n) => n
            .as_i64()
            .map_or_else(|| Yaml::Real(n.to_string()), Yaml::Integer),
        Value::String(s) => Yaml::String(s.clone()),
        Value::Array(items) => Yaml::Array(items.iter().map(to_yaml).collect()),
        Value::Object(m) => Yaml::Hash(
            m.iter()
                .map(|(k, v)| (Yaml::String(k.clone()), to_yaml(v)))
                .collect(),
        ),
    }
}

fn from_yaml(y: &Yaml) -> Value {
    match y {
        Yaml::Boolean(b) => json!(b),
        Yaml::Integer(i) => json!(i),
        Yaml::Real(r) => r.parse::<f64>().map_or_else(|_| json!(r), |n| json!(n)),
        Yaml::String(s) => json!(s),
        Yaml::Array(items) => Value::Array(items.iter().map(from_yaml).collect()),
        Yaml::Hash(h) => Value::Object(
            h.iter()
                .map(|(k, v)| {
                    (
                        k.as_str()
                            .map_or_else(|| from_yaml(k).to_string(), str::to_string),
                        from_yaml(v),
                    )
                })
                .collect(),
        ),
        _ => Value::Null,
    }
}

/// The keys of `options` set in the YAML `h` of a view or a base: `None` takes one out.
fn set_options(h: &mut Hash, options: &Map<String, Value>) {
    for (k, v) in options {
        bases::set_key(h, k, (!v.is_null()).then(|| to_yaml(v)));
    }
}

/// The options a script gives for a view: a dict, or none.
fn options<'a>(a: &Args<'a>, f: &str) -> Result<Option<&'a Map<String, Value>>, Raise> {
    a.get("options")
        .map(|v| {
            v.as_object()
                .ok_or_else(|| ("TypeError", format!("{f}(): 'options' must be a dict")))
        })
        .transpose()
}

/// Change the base at `rel` by `change`, and write it: unless the change is one the base
/// cannot be read with any more (a filter or a formula that is none), which is told instead.
fn edit(
    core: &mut Core,
    rel: &Path,
    docs: &mut dyn Docs,
    out: &mut Vec<Effect>,
    change: impl FnOnce(&mut Base) -> Result<(), Raise>,
) -> Result<(), Raise> {
    of_kind(core, rel, "base")?;
    // (the text it is read from: what the change is written for)
    let read = doc_text(core, rel, docs)?;
    let mut base = readable(Base::parse(&read))?;
    let before = base.errors();
    change(&mut base)?;
    if let Some(new) = base.errors().into_iter().find(|e| !before.contains(e)) {
        return Err(("ValueError", new));
    }
    rewrite(core, rel, &base.to_text(), &read, docs, out)
}

/// The list of views in the YAML of a base, made where there is none.
fn views(h: &mut Hash) -> &mut Vec<Yaml> {
    let views = h
        .entry(bases::ystring("views"))
        .or_insert_with(|| Yaml::Array(vec![]));
    if !matches!(views, Yaml::Array(_)) {
        *views = Yaml::Array(vec![]);
    }
    match views {
        Yaml::Array(vs) => vs,
        _ => unreachable!("made a list above"),
    }
}

/// Answer the call, where it is one of a base; none: it is not.
pub(super) fn serve(
    core: &mut Core,
    call: &Call,
    docs: &mut dyn Docs,
    out: &mut Vec<Effect>,
) -> Option<Result<Value, Raise>> {
    let f = call.name.as_str();
    if ![
        "base",
        "base_csv",
        "base_markdown",
        "query",
        "create_base",
        "base_views",
        "add_view",
        "set_view",
        "remove_view",
        "set_base_filter",
        "set_formula",
    ]
    .contains(&f)
    {
        return None;
    }
    Some((|| match f {
        "base" | "base_csv" | "base_markdown" => {
            let a = Args::new(call, &["path", "view"])?;
            let base = load(core, &a.path("path")?, docs)?;
            let vi = view_arg(&base, &a, f)?;
            if f == "base" {
                return Ok(results(core, &base, vi));
            }
            let ix = core.vault.base_index();
            let res = bases::run(&base, vi, &ix, None, "");
            Ok(json!(if f == "base_csv" {
                bases::table::csv(&base, &res, &ix)
            } else {
                bases::table::markdown_table(&base, &res, &ix)
            }))
        }
        "query" => {
            let a = Args::new(call, &["text", "view"])?;
            let base = readable(Base::parse(a.str("text")?))?;
            if let Some(e) = base.errors().into_iter().next() {
                return Err(("ValueError", e));
            }
            Ok(results(core, &base, view_arg(&base, &a, f)?))
        }
        "create_base" => {
            let rel = Args::new(call, &["path"])?.path("path")?;
            if !rel
                .extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("base"))
            {
                return Err((
                    "ValueError",
                    "create_base(): the path must end in .base".to_string(),
                ));
            }
            make(core, &rel, bases::NEW_BASE, docs, out)
        }
        "base_views" => {
            let rel = Args::new(call, &["path"])?.path("path")?;
            let base = load(core, &rel, docs)?;
            Ok(Value::Array(
                base.views
                    .iter()
                    .map(|v| from_yaml(&Yaml::Hash(v.raw.clone())))
                    .map(|v| {
                        if v.as_object().is_some_and(|m| !m.is_empty()) {
                            v
                        } else {
                            json!({"type": "table", "name": "Table"})
                        }
                    })
                    .collect(),
            ))
        }
        "add_view" => {
            let a = Args::new(call, &["path", "name", "type", "options"])?;
            let (rel, name, kind, opts) = (
                a.path("path")?,
                a.str("name")?,
                a.opt_str("type")?.unwrap_or("table"),
                options(&a, f)?,
            );
            edit(core, &rel, docs, out, |base| {
                // (a base without views shows one that its file does not hold: it is no other view's name)
                let written = base
                    .doc
                    .as_hash()
                    .is_some_and(|h| h.contains_key(&bases::ystring("views")));
                if written && base.views.iter().any(|v| v.name == name) {
                    return Err((
                        "ValueError",
                        format!("add_view(): the base has a view '{name}' already"),
                    ));
                }
                let mut view = bases::new_view(kind, name, &["file.name".to_string()]);
                if let (Yaml::Hash(h), Some(opts)) = (&mut view, opts) {
                    set_options(h, opts);
                }
                base.edit(|h| views(h).push(view));
                Ok(())
            })?;
            Ok(Value::Null)
        }
        "set_view" | "remove_view" => {
            let set = f == "set_view";
            let a = Args::new(
                call,
                if set {
                    &["path", "view", "options"]
                } else {
                    &["path", "view"]
                },
            )?;
            let rel = a.path("path")?;
            a.need("view")?;
            let opts = if set {
                options(&a, f)?
                    .ok_or((
                        "TypeError",
                        "set_view() missing required argument 'options'".to_string(),
                    ))?
                    .clone()
            } else {
                Map::new()
            };
            edit(core, &rel, docs, out, |base| {
                let vi = view_arg(base, &a, f)?;
                if set {
                    base.edit_view(vi, |h| set_options(h, &opts));
                    return Ok(());
                }
                let mut removed = false;
                base.edit(|h| {
                    let vs = views(h);
                    if let Some(i) = bases::view_at(vs, vi) {
                        vs.remove(i);
                        removed = true;
                    }
                });
                if removed {
                    Ok(())
                } else {
                    Err((
                        "ValueError",
                        "remove_view(): the base has no view of its own to remove".to_string(),
                    ))
                }
            })?;
            Ok(Value::Null)
        }
        "set_base_filter" => {
            let a = Args::new(call, &["path", "filter"])?;
            let (rel, filter) = (a.path("path")?, a.need("filter")?);
            if !matches!(filter, Value::Null | Value::String(_) | Value::Object(_)) {
                return Err(("TypeError", "set_base_filter(): a formula, a dict of 'and', 'or' or 'not' with a list of filters, or None".to_string()));
            }
            edit(core, &rel, docs, out, |base| {
                base.edit(|h| {
                    bases::set_key(h, "filters", (!filter.is_null()).then(|| to_yaml(filter)))
                });
                Ok(())
            })?;
            Ok(Value::Null)
        }
        "set_formula" => {
            let a = Args::new(call, &["path", "name", "formula"])?;
            let (rel, name) = (a.path("path")?, a.str("name")?.trim());
            a.need("formula")?;
            let formula = a.opt_str("formula")?;
            if name.is_empty() {
                return Err(("ValueError", "set_formula(): a name".to_string()));
            }
            edit(core, &rel, docs, out, |base| {
                base.edit(|h| {
                    let key = bases::ystring("formulas");
                    let mut formulas = match h.remove(&key) {
                        Some(Yaml::Hash(m)) => m,
                        _ => Hash::new(),
                    };
                    bases::set_key(&mut formulas, name, formula.map(bases::ystring));
                    if !formulas.is_empty() {
                        h.insert(key, Yaml::Hash(formulas));
                    }
                });
                Ok(())
            })?;
            Ok(Value::Null)
        }
        other => Err((
            "AttributeError",
            format!("module 'vault' has no attribute '{other}'"),
        )),
    })())
}
