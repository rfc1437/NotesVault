//! Point-and-click filter editor: groups (all / any / none) holding conditions or more groups.
//! A condition is "property – operator – value"; anything else stays editable as a formula.
use super::expr;
use super::{Base, Filter};
use crate::md::Pal;
use eframe::egui::{self, Color32, Stroke};

/// (label, needs a value)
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
    if t.parse::<f64>().is_ok() || t == "true" || t == "false" || t == "null" || (t.contains('(') && t.ends_with(')')) || (t.starts_with('"') && t.ends_with('"') && t.len() > 1) {
        t.to_string()
    } else {
        format!("\"{}\"", t.replace('\\', "\\\\").replace('"', "\\\""))
    }
}

fn unlit(v: &str) -> String {
    let t = v.trim();
    match t.strip_prefix('"').and_then(|x| x.strip_suffix('"')).or_else(|| t.strip_prefix('\'').and_then(|x| x.strip_suffix('\''))) {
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
    !s.is_empty() && s.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '.' || c == '-')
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
    if let Some(arg) = body.strip_prefix("file.hasTag(").and_then(|x| x.strip_suffix(')')).filter(|_| !neg) {
        return Some(("file.tags".into(), "has tag".into(), unlit(arg)));
    }
    if let Some(arg) = body.strip_prefix("file.inFolder(").and_then(|x| x.strip_suffix(')')).filter(|_| !neg) {
        return Some(("file.folder".into(), "is in folder".into(), unlit(arg)));
    }
    for (m, pos, negop) in [("contains", "contains", "does not contain"), ("isEmpty", "is empty", "is not empty"), ("startsWith", "starts with", ""), ("endsWith", "ends with", "")] {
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
    for (sym, op) in [(" == ", "is"), (" != ", "is not"), (" >= ", "≥"), (" <= ", "≤"), (" > ", ">"), (" < ", "<")] {
        if let Some((l, r)) = e.split_once(sym) {
            let l = l.trim();
            if is_ident(l) && !r.contains(" && ") && !r.contains(" || ") {
                return Some((l.to_string(), op.into(), unlit(r)));
            }
        }
    }
    None
}

fn conj(f: &Filter) -> &'static str {
    match f {
        Filter::Or(_) => "any",
        Filter::Not(_) => "none",
        _ => "all",
    }
}

fn children(f: &mut Filter) -> &mut Vec<Filter> {
    if let Filter::Expr(..) | Filter::Bad(_) = f {
        let leaf = std::mem::replace(f, Filter::And(vec![]));
        *f = Filter::And(vec![leaf]);
    }
    match f {
        Filter::And(v) | Filter::Or(v) | Filter::Not(v) => v,
        Filter::Expr(..) | Filter::Bad(_) => unreachable!(),
    }
}

fn leaf(src: String) -> Filter {
    let parsed = expr::parse(&src);
    Filter::Expr(src, parsed)
}

/// One group, drawn recursively. Returns true when something changed.
fn group(ui: &mut egui::Ui, f: &mut Filter, depth: usize, props: &[String], base: &Base, p: &Pal, path: &str) -> (bool, bool) {
    let (mut changed, mut remove_me) = (false, false);
    let mut c = conj(f);
    ui.horizontal(|ui| {
        egui::ComboBox::from_id_salt(("conj", path))
            .selected_text(match c {
                "any" => "Any of the following are true",
                "none" => "None of the following are true",
                _ => "All the following are true",
            })
            .show_ui(ui, |ui| {
                for (k, l) in [("all", "All the following are true"), ("any", "Any of the following are true"), ("none", "None of the following are true")] {
                    if ui.selectable_label(c == k, l).clicked() && c != k {
                        c = k;
                        let items = std::mem::take(children(f));
                        *f = match k {
                            "any" => Filter::Or(items),
                            "none" => Filter::Not(items),
                            _ => Filter::And(items),
                        };
                        changed = true;
                    }
                }
            });
        if depth > 0 && ui.small_button(crate::i18n::tr("Remove group")).clicked() {
            remove_me = true;
        }
    });
    let mut del = None;
    let n = children(f).len();
    for i in 0..n {
        let child = &mut children(f)[i];
        let sub = format!("{path}/{i}");
        match child {
            Filter::Expr(src, _) => {
                let mut src2 = src.clone();
                let mut rm = false;
                ui.horizontal(|ui| {
                    ui.add_space(8.0);
                    match split(&src2).or_else(|| src2.trim().is_empty().then(|| ("file.name".to_string(), "contains".to_string(), String::new()))) {
                        Some((mut prop, mut op, mut val)) => {
                            let before = (prop.clone(), op.clone(), val.clone());
                            egui::ComboBox::from_id_salt(("prop", &sub)).width(140.0).selected_text(base.label(&prop)).show_ui(ui, |ui| {
                                egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                                    for pr in props {
                                        if ui.selectable_label(*pr == prop || pr.strip_prefix("note.") == Some(prop.as_str()), base.label(pr)).clicked() {
                                            prop = pr.clone();
                                        }
                                    }
                                });
                            });
                            egui::ComboBox::from_id_salt(("op", &sub)).width(110.0).selected_text(op.clone()).show_ui(ui, |ui| {
                                for (o, _) in OPS {
                                    ui.selectable_value(&mut op, o.to_string(), o);
                                }
                            });
                            if OPS.iter().find(|(o, _)| *o == op).is_none_or(|(_, v)| *v) {
                                ui.add(egui::TextEdit::singleline(&mut val).hint_text(crate::i18n::tr("value")).desired_width(120.0));
                            }
                            if (prop.clone(), op.clone(), val.clone()) != before {
                                src2 = compose(&prop, &op, &val);
                            }
                        }
                        None => {
                            // a formula the picker can't show
                            let bad = expr::parse(&src2).is_err();
                            ui.add(egui::TextEdit::singleline(&mut src2).desired_width(330.0).font(egui::TextStyle::Monospace).text_color(if bad { Color32::from_rgb(0xe0, 0x6c, 0x6c) } else { p.text }));
                        }
                    }
                    if crate::icon_btn(ui, "close", crate::i18n::tr("Remove"), false, p) {
                        rm = true;
                    }
                });
                if rm {
                    del = Some(i);
                } else if src2 != *src {
                    *child = leaf(src2);
                    changed = true;
                }
            }
            Filter::Bad(_) => {
                // YAML that is no filter: shown as what it is, to be removed or mended in the file
                ui.horizontal(|ui| {
                    ui.add_space(8.0);
                    ui.label(egui::RichText::new(child.errors().concat()).size(12.0).color(Color32::from_rgb(0xe0, 0x6c, 0x6c)));
                    if crate::icon_btn(ui, "close", crate::i18n::tr("Remove"), false, p) {
                        del = Some(i);
                    }
                });
            }
            _ => {
                let mut rm = false;
                egui::Frame::new().stroke(Stroke::new(1.0, p.border)).corner_radius(6.0).inner_margin(8.0).show(ui, |ui| {
                    let (c2, r2) = group(ui, child, depth + 1, props, base, p, &sub);
                    changed |= c2;
                    rm = r2;
                });
                if rm {
                    del = Some(i);
                }
            }
        }
    }
    if let Some(i) = del {
        children(f).remove(i);
        changed = true;
    }
    ui.horizontal(|ui| {
        if ui.button(crate::i18n::tr("+  Add filter")).clicked() {
            children(f).push(leaf(String::new()));
        }
        if depth < 3 && ui.button(crate::i18n::tr("+  Add filter group")).clicked() {
            children(f).push(Filter::And(vec![leaf(String::new())]));
        }
        if ui.small_button(crate::i18n::tr("Formula…")).on_hover_text(crate::i18n::tr("Add a condition written as a formula")).clicked() {
            children(f).push(leaf("file.name != \"\"".into()));
            changed = true;
        }
    });
    (changed, remove_me)
}

/// Editor for one filter slot (all views / this view). Returns the new filter when it changed.
pub fn editor(ui: &mut egui::Ui, current: &Option<Filter>, buf: &mut Option<Filter>, props: &[String], base: &Base, p: &Pal, slot: usize) -> Option<Option<Filter>> {
    let f = buf.get_or_insert_with(|| match current {
        Some(Filter::Expr(..) | Filter::Bad(_)) | None => Filter::And(current.iter().cloned().collect()),
        Some(f) => f.clone(),
    });
    let (changed, _) = group(ui, f, 0, props, base, p, &format!("f{slot}"));
    if !changed {
        return None;
    }
    // drop empty conditions; an empty top group means "no filter"
    fn prune(f: &Filter) -> Option<Filter> {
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
    Some(prune(f))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn conditions_round_trip() {
        for (p, o, v) in [("status", "is", "done"), ("pages", ">", "300"), ("author", "contains", "Le Guin"), ("file.tags", "has tag", "book"), ("file.folder", "is in folder", "Books"), ("rating", "is not empty", "")] {
            let e = compose(p, o, v);
            assert!(expr::parse(&e).is_ok(), "{e}");
            assert_eq!(split(&e), Some((p.to_string(), o.to_string(), v.to_string())), "{e}");
        }
        assert_eq!(split("price / pages > 2 && x"), None);
        assert_eq!(compose("note.status", "is", "to read"), "status == \"to read\"");
    }
}
