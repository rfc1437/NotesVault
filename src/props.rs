//! The typed property editor of a note. Reading and writing back the front matter, and the
//! model it reads into, are the core's.
use super::*;
#[cfg(test)]
pub use notes_core::props::tags;
pub use notes_core::props::{Kind, Prop, Val, kind, parse, replace};
use notes_core::props::{convert, listed, ymd};

const KINDS: [(Kind, &str, &str); 7] = [
    (Kind::Text, "Text", "outline"),
    (Kind::List, "List", "list"),
    (Kind::Tags, "Tags", "tag"),
    (Kind::Number, "Number", "number"),
    (Kind::Bool, "Checkbox", "checkbox"),
    (Kind::Date, "Date", "calendar"),
    (Kind::DateTime, "Date & time", "clock"),
];

fn icon_of(k: Kind) -> &'static str {
    KINDS
        .iter()
        .find(|(kk, _, _)| *kk == k)
        .map_or("outline", |(_, _, i)| i)
}

/// The properties of `text` after picking `to[i]` in the type menu of the i-th one.
#[cfg(test)]
pub(crate) fn retyped(text: &str, to: &[Kind]) -> Vec<Prop> {
    let (mut props, _) = parse(text).unwrap();
    for (p, k) in props.iter_mut().zip(to) {
        p.val = convert(&p.val, *k);
    }
    props
}

/// UI state of the property editor (kept between frames).
#[derive(Default)]
pub struct PropUi {
    /// text typed into an "add tag/item" field: each field (of one property, of one note, in
    /// one pane) has its own, as the titles do
    pub adding: HashMap<Field, String>,
    /// name of a property being added, and where
    pub new_key: Option<NewKey>,
}

/// One text field on the screen: its window and its id, which has the pane, the note and the
/// property in it.
type Field = (egui::ViewportId, egui::Id);

/// The "property name" field: one at a time, in one pane, for one note.
pub struct NewKey {
    pub rel: PathBuf,
    /// `None` until the pane that has the keyboard draws the note (asked for by a command)
    pub field: Option<Field>,
    pub name: String,
    /// the field takes the focus once, when it appears
    pub focus: bool,
}

impl NewKey {
    pub fn new(rel: PathBuf, field: Option<Field>) -> Self {
        Self {
            rel,
            field,
            name: String::new(),
            focus: true,
        }
    }
}

impl App {
    /// Draw the properties of `rel`; returns true if the note text was changed.
    pub(crate) fn properties_ui(
        &mut self,
        ui: &mut egui::Ui,
        rel: &Path,
        editable: bool,
        p: &Pal,
        acts: &mut Vec<Act>,
    ) -> bool {
        let text = self
            .core
            .vault
            .note(rel)
            .map(|n| n.text.clone())
            .unwrap_or_default();
        let mut props = parse(&text).map(|(pr, _)| pr).unwrap_or_default();
        let field = |ui: &egui::Ui, what: &str| {
            (
                ui.ctx().viewport_id(),
                ui.make_persistent_id(("prop", rel, what)),
            )
        };
        let new_field = field(ui, "\u{1}new"); // no key reads as this
        // a command names the note only: the pane with the keyboard takes it
        if let Some(nk) = self
            .props
            .new_key
            .as_mut()
            .filter(|nk| nk.field.is_none() && nk.rel == rel && self.keys_here)
        {
            nk.field = Some(new_field);
        }
        let adding_new = editable
            && self
                .props
                .new_key
                .as_ref()
                .is_some_and(|nk| nk.field == Some(new_field));
        if props.is_empty() && !adding_new {
            return false;
        }
        // not YAML, or not a plain list of properties (see `entries`): the text is left to the editor
        if !props.is_empty() && props.iter().all(|p| p.key.is_empty()) {
            ui.label(
                RichText::new(crate::i18n::tr(
                    "The properties of this note are not valid YAML. They are kept as they are.",
                ))
                .color(p.muted),
            );
            ui.add_space(14.0);
            return false;
        }
        let mut changed = false;
        let mut remove: Option<usize> = None;
        let key_w = 160.0;
        ui.label(bold(
            RichText::new(crate::i18n::tr("Properties")).size(15.0),
        ));
        ui.add_space(6.0);
        for (i, prop) in props.iter_mut().enumerate() {
            if prop.key.is_empty() {
                continue; // stray raw lines stay in the file, nothing to show
            }
            let k = kind(prop);
            let row = ui.horizontal(|ui| {
                ui.set_min_height(30.0);
                // type icon; click to change the type or remove the property
                let (ir, iresp) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
                icons::draw(
                    ui.painter(),
                    ir,
                    if k == Kind::Raw {
                        "outline"
                    } else {
                        icon_of(k)
                    },
                    if iresp.hovered() { p.text } else { p.muted },
                );
                if editable {
                    egui::Popup::menu(&iresp).show(|ui| {
                        ui.label(
                            RichText::new(crate::i18n::tr("Property type"))
                                .size(12.0)
                                .color(p.faint),
                        );
                        for (kk, label, _) in KINDS {
                            if ui.radio(k == kk, label).clicked() && k != kk {
                                prop.val = convert(&prop.val, kk);
                                changed = true;
                                ui.close();
                            }
                        }
                        ui.separator();
                        if ui.button(crate::i18n::tr("Remove property")).clicked() {
                            remove = Some(i);
                            ui.close();
                        }
                    });
                }
                ui.add_space(6.0);
                let mut kjob = LayoutJob::simple_singleline(
                    prop.key.clone(),
                    FontId::proportional(15.0),
                    p.muted,
                );
                kjob.wrap = egui::text::TextWrapping::truncate_at_width(key_w - 10.0);
                let kg = ui.painter().layout_job(kjob);
                let (kr, _) = ui.allocate_exact_size(Vec2::new(key_w, 24.0), Sense::hover());
                ui.painter().galley(
                    Pos2::new(kr.left(), kr.center().y - kg.size().y / 2.0),
                    kg,
                    p.muted,
                );
                ui.add_enabled_ui(editable, |ui| match (k, &mut prop.val) {
                    (Kind::Tags | Kind::List, val) => {
                        let tag = k == Kind::Tags;
                        let mut list = listed(val, tag);
                        let mut del = None;
                        let mut added = false;
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::new(6.0, 4.0);
                            for (j, (it, _)) in list.iter().enumerate() {
                                let (fill, col) = if tag {
                                    (p.accent.gamma_multiply(0.18), p.accent)
                                } else {
                                    (p.hover, p.text)
                                };
                                egui::Frame::new()
                                    .fill(fill)
                                    .corner_radius(12.0)
                                    .inner_margin(egui::Margin {
                                        left: 10,
                                        right: 6,
                                        top: 3,
                                        bottom: 3,
                                    })
                                    .show(ui, |ui| {
                                        ui.spacing_mut().item_spacing.x = 4.0;
                                        let r = ui.add(
                                            egui::Label::new(
                                                RichText::new(it).size(14.5).color(col),
                                            )
                                            .sense(Sense::click()),
                                        );
                                        if tag
                                            && r.on_hover_cursor(egui::CursorIcon::PointingHand)
                                                .clicked()
                                        {
                                            acts.push(Act::Search(format!("#{it}")));
                                        }
                                        if editable {
                                            let (xr, xresp) = ui.allocate_exact_size(
                                                Vec2::splat(16.0),
                                                Sense::click(),
                                            );
                                            icons::draw(
                                                ui.painter(),
                                                xr.shrink(2.0),
                                                "close",
                                                if xresp.hovered() {
                                                    p.text
                                                } else {
                                                    col.gamma_multiply(0.8)
                                                },
                                            );
                                            if xresp
                                                .on_hover_text(crate::i18n::tr("Remove"))
                                                .clicked()
                                            {
                                                del = Some(j);
                                            }
                                        }
                                    });
                            }
                            if editable {
                                // its own id too: the focus does not pass to the field of another note
                                let fid = field(ui, &prop.key);
                                let mut buf = self.props.adding.remove(&fid).unwrap_or_default();
                                let r = ui.add(
                                    egui::TextEdit::singleline(&mut buf)
                                        .id(fid.1)
                                        .hint_text(if tag { "Add tag" } else { "Add item" })
                                        .frame(egui::Frame::NONE)
                                        .desired_width(130.0),
                                );
                                if r.lost_focus() && !buf.trim().is_empty() {
                                    list.push((
                                        buf.trim().trim_start_matches('#').to_string(),
                                        false,
                                    ));
                                    added = true;
                                } else if !buf.is_empty() {
                                    self.props.adding.insert(fid, buf);
                                }
                            }
                        });
                        if let Some(j) = del {
                            list.remove(j);
                        }
                        // only an edit of this very row rewrites it: one elsewhere leaves a scalar as it is
                        if added || del.is_some() {
                            *val = Val::List(list);
                            changed = true;
                        }
                    }
                    (Kind::Bool, Val::Text(s, _)) => {
                        let mut b = s == "true";
                        if ui.checkbox(&mut b, "").changed() {
                            *s = b.to_string();
                            changed = true;
                        }
                    }
                    (Kind::Date, Val::Text(s, _)) => {
                        if let Some(mut d) = ymd(s) {
                            let before = d;
                            let (cr, _) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
                            icons::draw(ui.painter(), cr.shrink(1.0), "calendar", p.muted);
                            ui.add(
                                egui_extras::DatePickerButton::new(&mut d)
                                    .id_salt(&format!("date-{}", prop.key))
                                    .format("%b %-d, %Y")
                                    .calendar_week(true)
                                    .show_icon(false),
                            );
                            if d != before {
                                *s = d.to_string();
                                changed = true;
                            }
                            let (lr, lresp) =
                                ui.allocate_exact_size(Vec2::splat(22.0), Sense::click());
                            icons::draw(
                                ui.painter(),
                                lr.shrink(2.0),
                                "backlinks",
                                if lresp.hovered() { p.text } else { p.faint },
                            );
                            if lresp
                                .on_hover_text(crate::i18n::tr("Open the daily note for this date"))
                                .clicked()
                            {
                                acts.push(Act::OpenLink(s.clone()));
                            }
                        }
                    }
                    (Kind::Raw, Val::Raw(r)) => {
                        ui.label(
                            RichText::new(
                                r.iter()
                                    .skip(1)
                                    .map(|l| l.trim())
                                    .collect::<Vec<_>>()
                                    .join("  "),
                            )
                            .monospace()
                            .size(13.0)
                            .color(p.muted),
                        );
                    }
                    (_, Val::Text(s, _)) => {
                        // text, number and date-time edit as plain text; quotes stay, so text stays text
                        let r = ui.add(
                            egui::TextEdit::singleline(s)
                                .hint_text(crate::i18n::tr("Empty"))
                                .frame(egui::Frame::NONE)
                                .desired_width(f32::INFINITY)
                                .font(FontId::proportional(15.0)),
                        );
                        if r.changed() {
                            changed = true;
                        }
                    }
                    _ => {}
                });
            });
            let rr = row.response.rect.expand2(Vec2::new(6.0, 2.0));
            if ui.rect_contains_pointer(rr) {
                ui.painter().rect_stroke(
                    rr,
                    6.0,
                    Stroke::new(1.0, p.border),
                    egui::StrokeKind::Inside,
                );
            }
        }
        if let Some(i) = remove {
            props.remove(i);
            changed = true;
        }
        if editable {
            if let Some(nk) = self.props.new_key.as_mut().filter(|_| adding_new) {
                let mut done = None;
                ui.horizontal(|ui| {
                    ui.add_space(30.0);
                    let r = ui.add(
                        egui::TextEdit::singleline(&mut nk.name)
                            .id(new_field.1)
                            .hint_text(crate::i18n::tr("Property name"))
                            .desired_width(key_w),
                    );
                    if std::mem::take(&mut nk.focus) {
                        r.request_focus();
                    }
                    // left without the field losing the focus on screen (its tab was switched
                    // away): a name typed so far waits, an empty field goes
                    if r.lost_focus() || (!r.has_focus() && nk.name.trim().is_empty()) {
                        done = Some(nk.name.trim().to_string());
                    }
                });
                if let Some(k) = done {
                    self.props.new_key = None;
                    if !k.is_empty() && !props.iter().any(|p| p.key == k) {
                        let val = if k == "tags" || k == "aliases" {
                            Val::List(vec![])
                        } else {
                            Val::Text(String::new(), false)
                        };
                        props.push(Prop { key: k, val });
                        changed = true;
                    }
                }
            } else {
                let r = ui.add(
                    egui::Label::new(
                        RichText::new(crate::i18n::tr("+  Add property"))
                            .size(14.5)
                            .color(p.muted),
                    )
                    .sense(Sense::click()),
                );
                if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    self.props.new_key = Some(NewKey::new(rel.to_path_buf(), Some(new_field)));
                }
            }
        }
        ui.add_space(14.0);
        if changed {
            let new = replace(&text, &props);
            self.set_text(rel, new);
        }
        changed
    }
}
