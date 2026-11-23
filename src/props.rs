//! Note properties (YAML front matter): parsing, writing back, and the typed property editor.
use super::*;

#[derive(Clone, Debug, PartialEq)]
pub enum Val {
    /// scalar value; the bool says it was quoted in the file
    Text(String, bool),
    List(Vec<String>),
    /// anything we don't understand (nested maps, block scalars) is kept verbatim
    Raw(Vec<String>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Prop {
    pub key: String,
    pub val: Val,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Text,
    List,
    Tags,
    Number,
    Bool,
    Date,
    DateTime,
    Raw,
}

fn unquote(s: &str) -> (String, bool) {
    let s = s.trim();
    if s.len() >= 2 && ((s.starts_with('"') && s.ends_with('"')) || (s.starts_with('\'') && s.ends_with('\''))) {
        let inner = &s[1..s.len() - 1];
        let v = if s.starts_with('"') { inner.replace("\\\"", "\"").replace("\\\\", "\\") } else { inner.replace("''", "'") };
        (v, true)
    } else {
        (s.to_string(), false)
    }
}

fn needs_quote(s: &str) -> bool {
    s != s.trim()
        || s.contains(": ")
        || s.contains(" #")
        || s.ends_with(':')
        || s.starts_with(['-', '?', ':', ',', '[', ']', '{', '}', '#', '&', '*', '!', '|', '>', '\'', '"', '%', '@', '`'])
}

fn scalar(s: &str, quoted: bool) -> String {
    if quoted || needs_quote(s) { format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\"")) } else { s.to_string() }
}

/// Split a note into its properties and the line index where the body starts.
pub fn parse(text: &str) -> Option<(Vec<Prop>, usize)> {
    let lines: Vec<&str> = text.split('\n').collect();
    if lines.first().map(|l| l.trim_end()) != Some("---") {
        return None;
    }
    let end = lines[1..].iter().position(|l| l.trim_end() == "---")? + 1;
    let mut props: Vec<Prop> = vec![];
    let mut i = 1;
    while i < end {
        let line = lines[i];
        if line.trim().is_empty() || line.trim_start().starts_with('#') {
            i += 1;
            continue;
        }
        // a line that doesn't start a key belongs to the previous raw entry
        let Some((key, rest)) = line.split_once(':').filter(|_| !line.starts_with([' ', '\t', '-'])) else {
            match props.last_mut() {
                Some(Prop { val: Val::Raw(r), .. }) => r.push(line.to_string()),
                _ => props.push(Prop { key: String::new(), val: Val::Raw(vec![line.to_string()]) }),
            }
            i += 1;
            continue;
        };
        let key = key.trim().to_string();
        let rest = rest.trim();
        // following indented lines (list items or nested content)
        let mut j = i + 1;
        while j < end && (lines[j].starts_with([' ', '\t']) || lines[j].starts_with("- ") || lines[j].trim() == "-") {
            j += 1;
        }
        let follow = &lines[i + 1..j];
        let val = if rest.is_empty() && !follow.is_empty() && follow.iter().all(|l| l.trim_start().starts_with('-')) {
            Val::List(follow.iter().map(|l| unquote(l.trim_start().trim_start_matches('-')).0).filter(|s| !s.is_empty()).collect())
        } else if rest.is_empty() && follow.is_empty() {
            Val::Text(String::new(), false)
        } else if rest.starts_with('[') && rest.ends_with(']') && follow.is_empty() {
            let inner = &rest[1..rest.len() - 1];
            Val::List(inner.split(',').map(|s| unquote(s).0).filter(|s| !s.is_empty()).collect())
        } else if follow.is_empty() && !rest.starts_with(['|', '>', '{', '&', '*']) {
            let (v, q) = unquote(rest);
            Val::Text(v, q)
        } else {
            Val::Raw(lines[i..j].iter().map(|s| s.to_string()).collect())
        };
        props.push(Prop { key, val });
        i = j;
    }
    Some((props, end + 1))
}

/// Front matter block for `props` (empty string when there are none).
pub fn write(props: &[Prop]) -> String {
    if props.is_empty() {
        return String::new();
    }
    let mut out = vec!["---".to_string()];
    for p in props {
        match &p.val {
            Val::Text(s, q) if s.is_empty() => out.push(format!("{}:", p.key)),
            Val::Text(s, q) => out.push(format!("{}: {}", p.key, scalar(s, *q))),
            Val::List(items) if items.is_empty() => out.push(format!("{}: []", p.key)),
            Val::List(items) => {
                out.push(format!("{}:", p.key));
                out.extend(items.iter().map(|it| format!("  - {}", scalar(it, false))));
            }
            Val::Raw(r) => out.extend(r.iter().cloned()),
        }
    }
    out.push("---".into());
    out.join("\n")
}

/// Replace the front matter of `text` with `props`.
pub fn replace(text: &str, props: &[Prop]) -> String {
    let lines: Vec<&str> = text.split('\n').collect();
    let body_start = parse(text).map_or(0, |(_, s)| s);
    let body = lines[body_start.min(lines.len())..].join("\n");
    let fm = write(props);
    if fm.is_empty() {
        body.trim_start_matches('\n').to_string()
    } else if body.is_empty() {
        format!("{fm}\n")
    } else {
        format!("{fm}\n{body}")
    }
}

fn is_date(s: &str) -> bool {
    let b = s.as_bytes();
    s.len() == 10 && b[4] == b'-' && b[7] == b'-' && s.bytes().enumerate().all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit())
}

pub fn kind(p: &Prop) -> Kind {
    let k = p.key.to_lowercase();
    match &p.val {
        Val::Raw(_) => Kind::Raw,
        _ if k == "tags" || k == "tag" => Kind::Tags,
        Val::List(_) => Kind::List,
        Val::Text(s, quoted) => {
            if k == "aliases" || k == "cssclasses" {
                Kind::List
            } else if *quoted || s.is_empty() {
                Kind::Text
            } else if is_date(s) {
                Kind::Date
            } else if s.len() >= 16 && is_date(&s[..10]) && s.as_bytes()[10] == b'T' {
                Kind::DateTime
            } else if s == "true" || s == "false" {
                Kind::Bool
            } else if s.parse::<f64>().is_ok() {
                Kind::Number
            } else {
                Kind::Text
            }
        }
    }
}

/// Items of a list-like value (tags may also be written as "a, b" or "a b").
pub fn items(v: &Val) -> Vec<String> {
    match v {
        Val::List(l) => l.clone(),
        Val::Text(s, _) => s.split([',', ' ']).map(|t| t.trim().trim_start_matches('#').to_string()).filter(|t| !t.is_empty()).collect(),
        Val::Raw(_) => vec![],
    }
}

/// Tags declared in the properties, as "#tag".
pub fn tags(text: &str) -> Vec<String> {
    parse(text)
        .map(|(props, _)| props.iter().filter(|p| kind(p) == Kind::Tags).flat_map(|p| items(&p.val)).map(|t| format!("#{}", t.trim_start_matches('#'))).collect())
        .unwrap_or_default()
}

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
    KINDS.iter().find(|(kk, _, _)| *kk == k).map_or("outline", |(_, _, i)| i)
}

/// Convert a value when the user picks another type.
fn convert(v: &Val, to: Kind) -> Val {
    let text = match v {
        Val::Text(s, _) => s.clone(),
        Val::List(l) => l.join(", "),
        Val::Raw(r) => r.join(" "),
    };
    match to {
        Kind::List | Kind::Tags => Val::List(items(v)),
        Kind::Bool => Val::Text(if text == "true" { "true".into() } else { "false".into() }, false),
        Kind::Date if !is_date(&text) => Val::Text(now(0).0, false),
        Kind::DateTime if !(text.len() >= 16 && is_date(&text[..10])) => Val::Text(format!("{}T{}", now(0).0, now(0).1), false),
        Kind::Number if text.parse::<f64>().is_err() => Val::Text("0".into(), false),
        _ => Val::Text(text, false),
    }
}

fn ymd(s: &str) -> Option<jiff::civil::Date> {
    jiff::civil::Date::new(s.get(0..4)?.parse().ok()?, s.get(5..7)?.parse().ok()?, s.get(8..10)?.parse().ok()?).ok()
}

/// UI state of the property editor (kept between frames).
#[derive(Default)]
pub struct PropUi {
    /// text typed into the "add tag/item" field, per property
    pub adding: HashMap<String, String>,
    /// name of a property being added
    pub new_key: Option<String>,
}

impl App {
    /// Draw the properties of `rel`; returns true if the note text was changed.
    pub(crate) fn properties_ui(&mut self, ui: &mut egui::Ui, rel: &Path, editable: bool, p: &Pal, acts: &mut Vec<Act>) {
        let text = self.note(rel).map(|n| n.text.clone()).unwrap_or_default();
        let mut props = parse(&text).map(|(pr, _)| pr).unwrap_or_default();
        let adding_new = self.props.new_key.is_some() && editable;
        if props.is_empty() && !adding_new {
            return;
        }
        let mut changed = false;
        let mut remove: Option<usize> = None;
        let key_w = 160.0;
        ui.label(bold(RichText::new(crate::i18n::tr("Properties")).size(15.0)));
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
                icons::draw(ui.painter(), ir, if k == Kind::Raw { "outline" } else { icon_of(k) }, if iresp.hovered() { p.text } else { p.muted });
                if editable {
                    egui::Popup::menu(&iresp).show(|ui| {
                        ui.label(RichText::new(crate::i18n::tr("Property type")).size(12.0).color(p.faint));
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
                let mut kjob = LayoutJob::simple_singleline(prop.key.clone(), FontId::proportional(15.0), p.muted);
                kjob.wrap = egui::text::TextWrapping::truncate_at_width(key_w - 10.0);
                let kg = ui.painter().layout_job(kjob);
                let (kr, _) = ui.allocate_exact_size(Vec2::new(key_w, 24.0), Sense::hover());
                ui.painter().galley(Pos2::new(kr.left(), kr.center().y - kg.size().y / 2.0), kg, p.muted);
                ui.add_enabled_ui(editable, |ui| match (k, &mut prop.val) {
                    (Kind::Tags | Kind::List, val) => {
                        let mut list = items(val);
                        let tag = k == Kind::Tags;
                        let mut del = None;
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::new(6.0, 4.0);
                            for (j, it) in list.iter().enumerate() {
                                let (fill, col) = if tag { (p.accent.gamma_multiply(0.18), p.accent) } else { (p.hover, p.text) };
                                egui::Frame::new().fill(fill).corner_radius(12.0).inner_margin(egui::Margin { left: 10, right: 6, top: 3, bottom: 3 }).show(ui, |ui| {
                                    ui.spacing_mut().item_spacing.x = 4.0;
                                    let r = ui.add(egui::Label::new(RichText::new(it).size(14.5).color(col)).sense(Sense::click()));
                                    if tag && r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                                        acts.push(Act::Search(format!("#{it}")));
                                    }
                                    if editable {
                                        let (xr, xresp) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::click());
                                        icons::draw(ui.painter(), xr.shrink(2.0), "close", if xresp.hovered() { p.text } else { col.gamma_multiply(0.8) });
                                        if xresp.on_hover_text(crate::i18n::tr("Remove")).clicked() {
                                            del = Some(j);
                                        }
                                    }
                                });
                            }
                            if editable {
                                let buf = self.props.adding.entry(prop.key.clone()).or_default();
                                let r = ui.add(egui::TextEdit::singleline(buf).hint_text(if tag { "Add tag" } else { "Add item" }).frame(egui::Frame::NONE).desired_width(130.0));
                                if r.lost_focus() && !buf.trim().is_empty() {
                                    list.push(buf.trim().trim_start_matches('#').to_string());
                                    buf.clear();
                                    changed = true;
                                }
                            }
                        });
                        if let Some(j) = del {
                            list.remove(j);
                            changed = true;
                        }
                        if changed || !matches!(val, Val::List(_)) && del.is_some() {
                            *val = Val::List(list);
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
                            ui.add(egui_extras::DatePickerButton::new(&mut d).id_salt(&format!("date-{}", prop.key)).format("%b %-d, %Y").calendar_week(true).show_icon(false));
                            if d != before {
                                *s = d.to_string();
                                changed = true;
                            }
                            let (lr, lresp) = ui.allocate_exact_size(Vec2::splat(22.0), Sense::click());
                            icons::draw(ui.painter(), lr.shrink(2.0), "backlinks", if lresp.hovered() { p.text } else { p.faint });
                            if lresp.on_hover_text(crate::i18n::tr("Open the daily note for this date")).clicked() {
                                acts.push(Act::OpenLink(s.clone()));
                            }
                        }
                    }
                    (Kind::Raw, Val::Raw(r)) => {
                        ui.label(RichText::new(r.iter().skip(1).map(|l| l.trim()).collect::<Vec<_>>().join("  ")).monospace().size(13.0).color(p.muted));
                    }
                    (_, Val::Text(s, q)) => {
                        // text, number and date-time edit as plain text
                        let r = ui.add(egui::TextEdit::singleline(s).hint_text(crate::i18n::tr("Empty")).frame(egui::Frame::NONE).desired_width(f32::INFINITY).font(FontId::proportional(15.0)));
                        if r.changed() {
                            *q = false;
                            changed = true;
                        }
                    }
                    _ => {}
                });
            });
            let rr = row.response.rect.expand2(Vec2::new(6.0, 2.0));
            if ui.rect_contains_pointer(rr) {
                ui.painter().rect_stroke(rr, 6.0, Stroke::new(1.0, p.border), egui::StrokeKind::Inside);
            }
        }
        if let Some(i) = remove {
            props.remove(i);
            changed = true;
        }
        if editable {
            if let Some(key) = &mut self.props.new_key {
                let mut done = None;
                ui.horizontal(|ui| {
                    ui.add_space(30.0);
                    let r = ui.add(egui::TextEdit::singleline(key).hint_text(crate::i18n::tr("Property name")).desired_width(key_w));
                    if !r.has_focus() && !r.lost_focus() {
                        r.request_focus();
                    }
                    if r.lost_focus() {
                        done = Some(key.trim().to_string());
                    }
                });
                if let Some(k) = done {
                    self.props.new_key = None;
                    if !k.is_empty() && !props.iter().any(|p| p.key == k) {
                        let val = if k == "tags" || k == "aliases" { Val::List(vec![]) } else { Val::Text(String::new(), false) };
                        props.push(Prop { key: k, val });
                        changed = true;
                    }
                }
            } else {
                let r = ui.add(egui::Label::new(RichText::new(crate::i18n::tr("+  Add property")).size(14.5).color(p.muted)).sense(Sense::click()));
                if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    self.props.new_key = Some(String::new());
                }
            }
        }
        ui.add_space(14.0);
        if changed {
            let new = replace(&text, &props);
            self.set_text(rel, new);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const SRC: &str = "---\ntitle: Wohnmobilurlaub Frankreich – September 2026\nreisebeginn: 2026-09-16\ntags:\n  - reisen\n  - wohnmobil\nstatus: geplant\nflag: true\nn: 3\nalias: [a, \"b c\"]\nnested:\n  x: 1\n---\n# Body\ntext";

    #[test]
    fn parse_and_kinds() {
        let (props, body) = parse(SRC).unwrap();
        assert_eq!(body, 13);
        let k: Vec<Kind> = props.iter().map(kind).collect();
        assert!(k == vec![Kind::Text, Kind::Date, Kind::Tags, Kind::Text, Kind::Bool, Kind::Number, Kind::List, Kind::Raw]);
        assert_eq!(items(&props[2].val), vec!["reisen", "wohnmobil"]);
        assert_eq!(items(&props[6].val), vec!["a", "b c"]);
        assert_eq!(tags(SRC), vec!["#reisen", "#wohnmobil"]);
    }

    /// "Add file property" on a note without front matter creates the YAML block.
    #[test]
    fn first_property_creates_front_matter() {
        let t = replace("# Plan\ntext", &[Prop { key: "status".into(), val: Val::Text(String::new(), false) }]);
        assert!(t.starts_with("---\nstatus:"), "{t}");
        assert!(t.ends_with("---\n# Plan\ntext"), "{t}");
        let (ps, body) = parse(&t).unwrap();
        assert_eq!(ps[0].key, "status");
        assert_eq!(t.split('\n').nth(body), Some("# Plan"));
    }

    #[test]
    fn write_round_trip() {
        let (mut props, _) = parse(SRC).unwrap();
        // unchanged properties survive a rewrite, unknown parts are kept verbatim
        let again = replace(SRC, &props);
        assert_eq!(parse(&again).unwrap().0, props);
        assert!(again.contains("nested:\n  x: 1") && again.ends_with("# Body\ntext"));
        props[3].val = Val::Text("a: b".into(), false);
        let t = replace(SRC, &props);
        assert!(t.contains("status: \"a: b\""));
        assert_eq!(replace(SRC, &[]), "# Body\ntext");
    }
}
