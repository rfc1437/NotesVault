//! Point-and-click filter editor: groups (all / any / none) holding conditions or more groups.
//! A condition is "property – operator – value"; anything else stays editable as a formula.
// what a condition is, and a filter as a form has it, are the core's
use super::cond::{CONJS, OPS, children, conj, editable, leaf, prune};
pub use super::cond::{compose, split};
use super::expr;
use super::{Base, Filter};
use crate::md::Pal;
use eframe::egui::{self, Color32, Stroke};

/// One group, drawn recursively. Returns true when something changed.
fn group(
    ui: &mut egui::Ui,
    f: &mut Filter,
    depth: usize,
    props: &[String],
    base: &Base,
    p: &Pal,
    path: &str,
) -> (bool, bool) {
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
                for (k, l) in CONJS.into_iter().zip([
                    "All the following are true",
                    "Any of the following are true",
                    "None of the following are true",
                ]) {
                    if ui.selectable_label(c == k, l).clicked() && c != k {
                        c = k;
                        super::cond::set_conj(f, k);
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
                    match split(&src2).or_else(|| {
                        src2.trim().is_empty().then(|| {
                            (
                                "file.name".to_string(),
                                "contains".to_string(),
                                String::new(),
                            )
                        })
                    }) {
                        Some((mut prop, mut op, mut val)) => {
                            let before = (prop.clone(), op.clone(), val.clone());
                            egui::ComboBox::from_id_salt(("prop", &sub))
                                .width(140.0)
                                .selected_text(base.label(&prop))
                                .show_ui(ui, |ui| {
                                    egui::ScrollArea::vertical()
                                        .max_height(300.0)
                                        .show(ui, |ui| {
                                            for pr in props {
                                                if ui
                                                    .selectable_label(
                                                        *pr == prop
                                                            || pr.strip_prefix("note.")
                                                                == Some(prop.as_str()),
                                                        base.label(pr),
                                                    )
                                                    .clicked()
                                                {
                                                    prop = pr.clone();
                                                }
                                            }
                                        });
                                });
                            egui::ComboBox::from_id_salt(("op", &sub))
                                .width(110.0)
                                .selected_text(op.clone())
                                .show_ui(ui, |ui| {
                                    for (o, _) in OPS {
                                        ui.selectable_value(&mut op, o.to_string(), o);
                                    }
                                });
                            if OPS.iter().find(|(o, _)| *o == op).is_none_or(|(_, v)| *v) {
                                ui.add(
                                    egui::TextEdit::singleline(&mut val)
                                        .hint_text(crate::i18n::tr("value"))
                                        .desired_width(120.0),
                                );
                            }
                            if (prop.clone(), op.clone(), val.clone()) != before {
                                src2 = compose(&prop, &op, &val);
                            }
                        }
                        None => {
                            // a formula the picker can't show
                            let bad = expr::parse(&src2).is_err();
                            ui.add(
                                egui::TextEdit::singleline(&mut src2)
                                    .desired_width(330.0)
                                    .font(egui::TextStyle::Monospace)
                                    .text_color(if bad {
                                        Color32::from_rgb(0xe0, 0x6c, 0x6c)
                                    } else {
                                        p.text
                                    }),
                            );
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
                    ui.label(
                        egui::RichText::new(child.errors().concat())
                            .size(12.0)
                            .color(Color32::from_rgb(0xe0, 0x6c, 0x6c)),
                    );
                    if crate::icon_btn(ui, "close", crate::i18n::tr("Remove"), false, p) {
                        del = Some(i);
                    }
                });
            }
            _ => {
                let mut rm = false;
                egui::Frame::new()
                    .stroke(Stroke::new(1.0, p.border))
                    .corner_radius(6.0)
                    .inner_margin(8.0)
                    .show(ui, |ui| {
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
        if ui
            .small_button(crate::i18n::tr("Formula…"))
            .on_hover_text(crate::i18n::tr("Add a condition written as a formula"))
            .clicked()
        {
            children(f).push(leaf("file.name != \"\"".into()));
            changed = true;
        }
    });
    (changed, remove_me)
}

/// Editor for one filter slot (all views / this view). Returns the new filter when it changed.
pub fn editor(
    ui: &mut egui::Ui,
    current: &Option<Filter>,
    buf: &mut Option<Filter>,
    props: &[String],
    base: &Base,
    p: &Pal,
    slot: usize,
) -> Option<Option<Filter>> {
    let f = buf.get_or_insert_with(|| editable(current));
    let (changed, _) = group(ui, f, 0, props, base, p, &format!("f{slot}"));
    // without its empty conditions; an empty top group means "no filter"
    changed.then(|| prune(f))
}

#[cfg(test)]
mod tests {
    use super::*;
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
        assert_eq!(split("price / pages > 2 && x"), None);
        assert_eq!(
            compose("note.status", "is", "to read"),
            "status == \"to read\""
        );
    }
}
