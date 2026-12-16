//! The conditions of a filter as a form has them: "property – operator – value", in groups
//! (all / any / none) that hold conditions or more groups. Anything else stays a formula.
use super::Filter;
use super::expr;

/// The operators of a condition: (label, needs a value).
pub const OPS: [(&str, bool); 14] = [
    ("is", true),
    ("is not", true),
    ("contains", true),
    ("does not contain", true),
    ("starts with", true),
    ("ends with", true),
    ("is empty", false),
    ("is not empty", false),
    (">", true),
    ("<", true),
    ("≥", true),
    ("≤", true),
    ("has tag", true),
    ("is in folder", true),
];

/// A literal typed by the user as expression text: numbers, booleans and calls stay as they are,
/// everything else becomes a quoted string.
fn lit(v: &str) -> String {
    let t = v.trim();
    if t.parse::<f64>().is_ok()
        || t == "true"
        || t == "false"
        || t == "null"
        || (t.contains('(') && t.ends_with(')'))
        || (t.starts_with('"') && t.ends_with('"') && t.len() > 1)
    {
        t.to_string()
    } else {
        format!("\"{}\"", t.replace('\\', "\\\\").replace('"', "\\\""))
    }
}

fn unlit(v: &str) -> String {
    let t = v.trim();
    match t
        .strip_prefix('"')
        .and_then(|x| x.strip_suffix('"'))
        .or_else(|| t.strip_prefix('\'').and_then(|x| x.strip_suffix('\'')))
    {
        Some(x) => x.replace("\\\"", "\"").replace("\\\\", "\\"),
        None => t.to_string(),
    }
}

/// Expression text for a condition.
pub fn compose(prop: &str, op: &str, val: &str) -> String {
    let p = prop.strip_prefix("note.").unwrap_or(prop);
    let v = lit(val);
    match op {
        "is" => format!("{p} == {v}"),
        "is not" => format!("{p} != {v}"),
        "contains" => format!("{p}.contains({v})"),
        "does not contain" => format!("!{p}.contains({v})"),
        "starts with" => format!("{p}.startsWith({v})"),
        "ends with" => format!("{p}.endsWith({v})"),
        "is empty" => format!("{p}.isEmpty()"),
        "is not empty" => format!("!{p}.isEmpty()"),
        ">" => format!("{p} > {v}"),
        "<" => format!("{p} < {v}"),
        "≥" => format!("{p} >= {v}"),
        "≤" => format!("{p} <= {v}"),
        "has tag" => format!("file.hasTag({v})"),
        "is in folder" => format!("file.inFolder({v})"),
        _ => String::new(),
    }
}

fn is_ident(s: &str) -> bool {
    !s.is_empty()
        && s.chars()
            .all(|c| c.is_alphanumeric() || c == '_' || c == '.' || c == '-')
}

/// Read a condition back as (property, operator, value); None when it is a free formula.
pub fn split(e: &str) -> Option<(String, String, String)> {
    let e = e.trim();
    let call = |e: &str, m: &str| -> Option<(String, String)> {
        let i = e.find(&format!(".{m}("))?;
        let arg = e[i + m.len() + 2..].strip_suffix(')')?;
        Some((e[..i].to_string(), arg.to_string()))
    };
    let (neg, body) = match e.strip_prefix('!') {
        Some(b) => (true, b),
        None => (false, e),
    };
    if let Some(arg) = body
        .strip_prefix("file.hasTag(")
        .and_then(|x| x.strip_suffix(')'))
        .filter(|_| !neg)
    {
        return Some(("file.tags".into(), "has tag".into(), unlit(arg)));
    }
    if let Some(arg) = body
        .strip_prefix("file.inFolder(")
        .and_then(|x| x.strip_suffix(')'))
        .filter(|_| !neg)
    {
        return Some(("file.folder".into(), "is in folder".into(), unlit(arg)));
    }
    for (m, pos, negop) in [
        ("contains", "contains", "does not contain"),
        ("isEmpty", "is empty", "is not empty"),
        ("startsWith", "starts with", ""),
        ("endsWith", "ends with", ""),
    ] {
        if let Some((p, arg)) = call(body, m).filter(|(p, _)| is_ident(p)) {
            let op = if neg { negop } else { pos };
            if op.is_empty() {
                return None;
            }
            return Some((p, op.into(), unlit(&arg)));
        }
    }
    if neg {
        return None;
    }
    for (sym, op) in [
        (" == ", "is"),
        (" != ", "is not"),
        (" >= ", "≥"),
        (" <= ", "≤"),
        (" > ", ">"),
        (" < ", "<"),
    ] {
        if let Some((l, r)) = e.split_once(sym) {
            let l = l.trim();
            if is_ident(l) && !r.contains(" && ") && !r.contains(" || ") {
                return Some((l.to_string(), op.into(), unlit(r)));
            }
        }
    }
    None
}

/// The kinds of a group, as `conj` names them and `set_conj` takes them.
pub const CONJS: [&str; 3] = ["all", "any", "none"];

/// Which of its conditions a group wants to hold: `all`, `any` or `none`.
pub fn conj(f: &Filter) -> &'static str {
    match f {
        Filter::Or(_) => "any",
        Filter::Not(_) => "none",
        _ => "all",
    }
}

/// Make the group one of another kind (`CONJS`), with the conditions it has.
pub fn set_conj(f: &mut Filter, conj: &str) {
    let items = std::mem::take(children(f));
    *f = match conj {
        "any" => Filter::Or(items),
        "none" => Filter::Not(items),
        _ => Filter::And(items),
    };
}

/// The conditions and groups of a group. What is no group becomes one that holds it.
pub fn children(f: &mut Filter) -> &mut Vec<Filter> {
    if let Filter::Expr(..) | Filter::Bad(_) = f {
        let leaf = std::mem::replace(f, Filter::And(vec![]));
        *f = Filter::And(vec![leaf]);
    }
    match f {
        Filter::And(v) | Filter::Or(v) | Filter::Not(v) => v,
        Filter::Expr(..) | Filter::Bad(_) => unreachable!(),
    }
}

/// A condition of this expression text.
pub fn leaf(src: String) -> Filter {
    let parsed = expr::parse(&src);
    Filter::Expr(src, parsed)
}

/// A filter as a form edits it: a group at the top, also where the file has one condition
/// alone, or no filter.
pub fn editable(current: &Option<Filter>) -> Filter {
    match current {
        Some(Filter::Expr(..) | Filter::Bad(_)) | None => {
            Filter::And(current.iter().cloned().collect())
        }
        Some(f) => f.clone(),
    }
}

/// The filter a form made, as it is written: without its empty conditions and groups. `None`
/// where nothing is left: no filter.
pub fn prune(f: &Filter) -> Option<Filter> {
    match f {
        Filter::Expr(s, _) if s.trim().is_empty() => None,
        Filter::Expr(..) | Filter::Bad(_) => Some(f.clone()),
        Filter::And(v) | Filter::Or(v) | Filter::Not(v) => {
            let kids: Vec<Filter> = v.iter().filter_map(prune).collect();
            if kids.is_empty() {
                return None;
            }
            Some(match f {
                Filter::Or(_) => Filter::Or(kids),
                Filter::Not(_) => Filter::Not(kids),
                _ => Filter::And(kids),
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use yaml_rust2::YamlLoader;

    #[test]
    fn conditions_round_trip() {
        for (p, o, v) in [
            ("status", "is", "done"),
            ("pages", ">", "300"),
            ("author", "contains", "Le Guin"),
            ("file.tags", "has tag", "book"),
            ("file.folder", "is in folder", "Books"),
            ("rating", "is not empty", ""),
        ] {
            let e = compose(p, o, v);
            assert!(expr::parse(&e).is_ok(), "{e}");
            assert_eq!(
                split(&e),
                Some((p.to_string(), o.to_string(), v.to_string())),
                "{e}"
            );
        }
        // every operator makes a formula that reads, and all but the two about the file itself read back
        for (op, _) in OPS {
            let e = compose("note.n", op, "a \"b\"");
            assert!(expr::parse(&e).is_ok(), "{e}");
            let back = split(&e).unwrap_or_else(|| panic!("{e}"));
            assert_eq!(
                (back.1.as_str(), back.2.as_str()),
                (
                    op,
                    if OPS.iter().any(|o| o.0 == op && o.1) {
                        "a \"b\""
                    } else {
                        ""
                    }
                ),
                "{e}"
            );
        }
        assert_eq!(split("price / pages > 2 && x"), None);
        assert_eq!(
            split("!name.startsWith(\"a\")"),
            None,
            "a formula the form has no operator for"
        );
        assert_eq!(
            compose("note.status", "is", "to read"),
            "status == \"to read\""
        );
        assert_eq!(
            [
                compose("n", "is", "7"),
                compose("n", "is", "true"),
                compose("d", "<", "today()"),
                compose("n", "is", "\"7\"")
            ],
            ["n == 7", "n == true", "d < today()", "n == \"7\""]
        );
    }

    /// A filter goes through the form and comes back as it was; what the form adds and
    /// leaves empty is not written.
    #[test]
    fn a_filter_is_edited_as_groups_and_written_without_what_is_empty() {
        let read = |y: &str| Filter::from_yaml(&YamlLoader::load_from_str(y).unwrap()[0]);
        for y in [
            "and:\n  - a == 1\n  - or:\n    - b > 2\n    - not:\n      - c.isEmpty()\n",
            "not:\n  - a == 1\n",
            "or:\n  - a == 1\n  - nonsense: 1\n",
        ] {
            let f = read(y);
            assert_eq!(
                prune(&editable(&Some(f.clone()))).map(|f| f.to_yaml()),
                Some(f.to_yaml()),
                "{y}"
            );
        }
        // one condition alone, and no filter, are a group to the form
        let mut one = editable(&Some(read("a == 1")));
        assert_eq!((conj(&one), children(&mut one).len()), ("all", 1));
        let mut none = editable(&None);
        assert_eq!(
            (children(&mut none).len(), prune(&none).is_none()),
            (0, true)
        );
        children(&mut none).extend([leaf(String::new()), Filter::Or(vec![leaf("  ".into())])]);
        assert!(prune(&none).is_none(), "only what is empty: no filter");
        children(&mut none).push(leaf(compose("status", "is", "done")));
        set_conj(&mut none, "none");
        assert_eq!(
            (conj(&none), prune(&none).map(|f| f.to_yaml())),
            (
                "none",
                Some(read("not:\n  - status == \"done\"\n").to_yaml())
            )
        );
        set_conj(&mut none, "any");
        assert_eq!((conj(&none), children(&mut none).len()), ("any", 3));
        // a condition made a group holds what it was
        let mut c = leaf("a == 1".into());
        children(&mut c).push(leaf("b == 2".into()));
        assert_eq!(
            c.to_yaml(),
            read("and:\n  - a == 1\n  - b == 2\n").to_yaml()
        );
    }
}
