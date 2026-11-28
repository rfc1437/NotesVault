//! Map layout: notes with coordinates as pins on web map tiles (Web Mercator, 256 px tiles).
use super::expr::{Env, Index, Value, display};
use super::ui::Out;
use super::{Base, Results, View, prop_expr};
use crate::md::{Pal, bold};
use eframe::egui::{self, Color32, Pos2, Rect, RichText, Sense, Stroke, Vec2};

/// Position and zoom of a map view (kept between frames).
#[derive(Clone, Copy)]
pub struct MapState {
    pub lat: f64,
    pub lon: f64,
    pub zoom: f64,
    /// still showing the automatic view, made for this size
    pub auto: Option<Vec2>,
}

const TILE: f64 = 256.0;

/// World pixel position at zoom `z`.
pub fn project(lat: f64, lon: f64, z: f64) -> (f64, f64) {
    let n = TILE * 2f64.powf(z);
    let lat = lat.clamp(-85.05, 85.05).to_radians();
    ((lon + 180.0) / 360.0 * n, (1.0 - (lat.tan() + 1.0 / lat.cos()).ln() / std::f64::consts::PI) / 2.0 * n)
}

pub fn unproject(x: f64, y: f64, z: f64) -> (f64, f64) {
    let n = TILE * 2f64.powf(z);
    let lon = x / n * 360.0 - 180.0;
    let lat = (std::f64::consts::PI * (1.0 - 2.0 * y / n)).sinh().atan().to_degrees();
    (lat, lon)
}

/// `"48.85, 2.29"`, `[48.85, 2.29]` or `["48.85", "2.29"]`.
pub fn coords(v: &Value, ix: &Index) -> Option<(f64, f64)> {
    let num = |v: &Value| -> Option<f64> {
        match v {
            Value::Num(n) => Some(*n),
            other => display(ix, other).trim().parse().ok(),
        }
    };
    let (lat, lon) = match v {
        Value::List(l) if l.len() >= 2 => (num(&l[0])?, num(&l[1])?),
        other => {
            let s = display(ix, other);
            let (a, b) = s.split_once(',')?;
            (a.trim().parse().ok()?, b.trim().parse().ok()?)
        }
    };
    ((-90.0..=90.0).contains(&lat) && (-180.0..=180.0).contains(&lon)).then_some((lat, lon))
}

/// The zoom levels a view allows and the one it opens with, of its `minZoom`, `maxZoom` and
/// `defaultZoom`: numbers that are finite, within what tiles there are, the least no more
/// than the most, and the first zoom between them. What is not such a number counts as not given.
pub fn zooms(view: &View) -> (f64, f64, Option<f64>) {
    let get = |k: &str| view.opt_f(k).map(|z| z as f64).filter(|z| z.is_finite()).map(|z| z.clamp(0.0, MAX_ZOOM));
    let (a, b) = (get("minZoom").unwrap_or(1.0), get("maxZoom").unwrap_or(18.0));
    let (min, max) = (a.min(b), a.max(b));
    (min, max, get("defaultZoom").map(|z| z.clamp(min, max)))
}

/// Beyond the last tile level (19) the tiles are drawn larger: up to 8 times.
const MAX_ZOOM: f64 = 22.0;

/// The tiles under a window `w` × `h` whose left top is the world pixel (`ox`, `oy`) at
/// `zoom`: the tile level, the size of a tile on screen, and the columns and rows. The
/// columns go around the world (`rem_euclid`), the rows end with it.
fn tiles(ox: f64, oy: f64, w: f64, h: f64, zoom: f64) -> (i64, f64, std::ops::RangeInclusive<i64>, std::ops::RangeInclusive<i64>) {
    let zoom = if zoom.is_finite() { zoom.clamp(0.0, MAX_ZOOM) } else { 0.0 };
    let zi = zoom.floor().min(19.0);
    let ts = TILE * 2f64.powf(zoom - zi);
    let n = 2f64.powf(zi) as i64;
    let at = |v: f64| (v / ts).floor() as i64;
    (zi as i64, ts, at(ox)..=at(ox + w), at(oy).max(0)..=at(oy + h).min(n - 1))
}

fn color(s: &str, fallback: Color32) -> Color32 {
    let s = s.trim();
    if let Some(h) = s.strip_prefix('#') {
        let h = if h.len() == 3 { h.chars().flat_map(|c| [c, c]).collect() } else { h.to_string() };
        if let Ok(n) = u32::from_str_radix(&h, 16) {
            return Color32::from_rgb((n >> 16) as u8, (n >> 8) as u8, n as u8);
        }
    }
    match s.to_lowercase().as_str() {
        "red" => Color32::from_rgb(0xe5, 0x48, 0x4d),
        "orange" => Color32::from_rgb(0xf0, 0x8c, 0x2e),
        "yellow" => Color32::from_rgb(0xe0, 0xb9, 0x2b),
        "green" => Color32::from_rgb(0x3f, 0xa3, 0x5b),
        "blue" => Color32::from_rgb(0x3b, 0x82, 0xf6),
        "purple" => Color32::from_rgb(0x8b, 0x5c, 0xf6),
        "pink" => Color32::from_rgb(0xe8, 0x5d, 0xa6),
        "black" => Color32::BLACK,
        "white" => Color32::WHITE,
        _ => fallback,
    }
}

#[allow(clippy::too_many_arguments)]
pub fn map(ui: &mut egui::Ui, base: &Base, view: &View, res: &Results, ix: &Index, state: &mut Option<MapState>, p: &Pal, embedded: bool, out: &mut Vec<Out>) {
    let dark = p.bg.r() < 128;
    let Some(cprop) = view.opt("coordinates") else {
        ui.label(RichText::new(crate::i18n::tr("Choose a marker coordinates property in the view settings (a list “lat, lng” or two numbers).")).color(p.muted));
        return;
    };
    let eval = |row: usize, prop: &str| {
        let mut env = Env { ix, row, this: None, formulas: &base.formulas, vars: vec![], depth: 0 };
        env.eval(&prop_expr(prop)).unwrap_or(Value::Null)
    };
    // pins: (row, lat, lon, color)
    let pins: Vec<(usize, f64, f64, Color32)> = res
        .groups
        .iter()
        .flat_map(|g| g.rows.iter())
        .filter_map(|r| {
            let (lat, lon) = coords(&eval(r.row, &cprop), ix)?;
            let col = view.opt("markerColor").map(|c| color(&display(ix, &eval(r.row, &c)), p.accent)).unwrap_or(p.accent);
            Some((r.row, lat, lon, col))
        })
        .collect();
    let height = if embedded { view.opt_f("mapHeight").filter(|h| h.is_finite()).map_or(400.0, |h| h.clamp(100.0, 4000.0)) } else { ui.available_height().max(420.0) - 10.0 };
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::click_and_drag());
    // first view: the given center/zoom, or all pins (redone on resize until the map is moved)
    if state.is_some_and(|s| s.auto.is_some_and(|sz| sz != rect.size())) {
        *state = None;
    }
    let (min_z, max_z, zoom) = zooms(view);
    let st = state.get_or_insert_with(|| {
        if let Some((lat, lon)) = view.opt("center").and_then(|c| coords(&Value::Str(c), ix)) {
            return MapState { lat, lon, zoom: zoom.unwrap_or(5.0), auto: Some(rect.size()) };
        }
        if pins.is_empty() {
            return MapState { lat: 30.0, lon: 0.0, zoom: zoom.unwrap_or(1.5), auto: Some(rect.size()) };
        }
        let (mut a, mut b) = ((f64::MAX, f64::MAX), (f64::MIN, f64::MIN));
        for (_, lat, lon, _) in &pins {
            let (x, y) = project(*lat, *lon, 0.0);
            a = (a.0.min(x), a.1.min(y));
            b = (b.0.max(x), b.1.max(y));
        }
        let fx = (rect.width() as f64 * 0.75 / (b.0 - a.0).max(1e-6)).log2();
        let fy = (rect.height() as f64 * 0.75 / (b.1 - a.1).max(1e-6)).log2();
        let fit = fx.min(fy).clamp(1.0, 14.0);
        let (lat, lon) = unproject((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0, 0.0);
        MapState { lat, lon, zoom: zoom.unwrap_or(fit), auto: Some(rect.size()) }
    });
    // also a fitted zoom, and a view whose limits changed in its file while it was shown
    st.zoom = st.zoom.clamp(min_z, max_z);
    // pan and zoom
    let (cx, cy) = project(st.lat, st.lon, st.zoom);
    let (mut cx, mut cy) = (cx - resp.drag_delta().x as f64, cy - resp.drag_delta().y as f64);
    if resp.dragged() {
        st.auto = None;
    }
    if resp.hovered() {
        let (scroll, pinch) = ui.input(|i| (i.smooth_scroll_delta.y, i.zoom_delta()));
        let dz = (scroll as f64 / 300.0) + (pinch as f64).log2();
        if dz.abs() > 1e-4 {
            // zoom around the pointer
            let ptr = resp.hover_pos().unwrap_or(rect.center());
            let (mx, my) = (cx + (ptr.x - rect.center().x) as f64, cy + (ptr.y - rect.center().y) as f64);
            let (plat, plon) = unproject(mx, my, st.zoom);
            let nz = (st.zoom + dz).clamp(min_z, max_z);
            let (nx, ny) = project(plat, plon, nz);
            cx = nx - (ptr.x - rect.center().x) as f64;
            cy = ny - (ptr.y - rect.center().y) as f64;
            st.zoom = nz;
            st.auto = None;
        }
    }
    let (lat, lon) = unproject(cx, cy, st.zoom);
    st.lat = lat.clamp(-85.0, 85.0);
    st.lon = lon;
    let (cx, cy) = project(st.lat, st.lon, st.zoom);
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 6.0, if dark { Color32::from_rgb(0x26, 0x2a, 0x30) } else { Color32::from_rgb(0xe8, 0xec, 0xef) });
    // tiles
    let (ox, oy) = (cx - rect.width() as f64 / 2.0, cy - rect.height() as f64 / 2.0);
    let tmpl = view.opt("mapTiles").filter(|t| t.contains("{z}")).unwrap_or_else(|| {
        let style = if dark { "World_Dark_Gray_Base" } else { "World_Light_Gray_Base" };
        format!("https://server.arcgisonline.com/ArcGIS/rest/services/Canvas/{style}/MapServer/tile/{{z}}/{{y}}/{{x}}")
    });
    let (zi, ts, txs, tys) = tiles(ox, oy, rect.width() as f64, rect.height() as f64, st.zoom);
    let n = 1i64 << zi;
    let mut tui = ui.new_child(egui::UiBuilder::new().max_rect(rect));
    tui.set_clip_rect(rect.intersect(ui.clip_rect()));
    for ty in tys {
        for tx in txs.clone() {
            let wx = tx.rem_euclid(n);
            let url = tmpl.replace("{z}", &zi.to_string()).replace("{x}", &wx.to_string()).replace("{y}", &ty.to_string());
            let min = Pos2::new(rect.left() + (tx as f64 * ts - ox) as f32, rect.top() + (ty as f64 * ts - oy) as f32);
            let r = Rect::from_min_size(min, Vec2::splat(ts as f32 + 0.5));
            egui::Image::new(url).paint_at(&tui, r);
        }
    }
    // pins
    let mut hovered = None;
    for (row, lat, lon, col) in &pins {
        let (x, y) = project(*lat, *lon, st.zoom);
        let pt = Pos2::new(rect.left() + (x - ox) as f32, rect.top() + (y - oy) as f32);
        if !rect.contains(pt) {
            continue;
        }
        let head = pt - Vec2::new(0.0, 16.0);
        painter.add(egui::Shape::convex_polygon(vec![pt, head + Vec2::new(-6.5, 3.5), head + Vec2::new(6.5, 3.5)], *col, Stroke::NONE));
        painter.circle(head, 8.0, *col, Stroke::new(1.5, Color32::WHITE));
        painter.circle_filled(head, 3.0, Color32::WHITE);
        if resp.hover_pos().is_some_and(|m| (m - head).length() < 10.0) {
            hovered = Some((*row, head));
        }
    }
    if let Some((row, at)) = hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        egui::Area::new(egui::Id::new(("pin", row))).order(egui::Order::Tooltip).fixed_pos(at + Vec2::new(12.0, -10.0)).show(ui.ctx(), |ui| {
            egui::Frame::new().fill(p.side).stroke(Stroke::new(1.0, p.border)).corner_radius(6.0).inner_margin(8.0).show(ui, |ui| {
                ui.label(bold(RichText::new(&ix.rows[row].basename).size(14.0)));
                for c in view.order.iter().filter(|c| *c != "file.name" && **c != cprop) {
                    let v = display(ix, &eval(row, c));
                    if !v.is_empty() {
                        ui.label(RichText::new(format!("{}: {v}", base.label(c))).size(12.5).color(p.muted));
                    }
                }
            });
        });
        if resp.clicked() {
            out.push(Out::Open(ix.rows[row].rel.clone(), false));
        }
    }
    // zoom buttons and attribution
    let btn = |painter: &egui::Painter, r: Rect, t: &str| {
        painter.rect(r, 4.0, p.side, Stroke::new(1.0, p.border), egui::StrokeKind::Inside);
        painter.text(r.center(), egui::Align2::CENTER_CENTER, t, egui::FontId::proportional(16.0), p.text);
    };
    let zin = Rect::from_min_size(rect.right_top() + Vec2::new(-36.0, 10.0), Vec2::splat(26.0));
    let zout = zin.translate(Vec2::new(0.0, 30.0));
    btn(&painter, zin, "+");
    btn(&painter, zout, "−");
    if ui.interact(zin, ui.id().with("zin"), Sense::click()).clicked() {
        st.zoom = (st.zoom + 1.0).min(max_z);
        st.auto = None;
    }
    if ui.interact(zout, ui.id().with("zout"), Sense::click()).clicked() {
        st.zoom = (st.zoom - 1.0).max(min_z);
        st.auto = None;
    }
    let attr = if view.opt("mapTiles").is_some() { "Map tiles: see view settings" } else { "Esri, HERE, Garmin, © OpenStreetMap contributors" };
    let g = painter.layout_no_wrap(attr.into(), egui::FontId::proportional(10.5), p.muted);
    let ar = Rect::from_min_size(rect.right_bottom() - g.size() - Vec2::new(10.0, 6.0), g.size() + Vec2::new(8.0, 4.0));
    painter.rect_filled(ar, 3.0, p.bg.gamma_multiply(0.8));
    painter.galley(ar.min + Vec2::new(4.0, 2.0), g, p.muted);
    if pins.is_empty() {
        painter.text(rect.center(), egui::Align2::CENTER_CENTER, "No results have coordinates", egui::FontId::proportional(14.0), p.muted);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mercator() {
        let (x, y) = project(48.85837, 2.294481, 10.0);
        let (lat, lon) = unproject(x, y, 10.0);
        assert!((lat - 48.85837).abs() < 1e-6 && (lon - 2.294481).abs() < 1e-6);
        assert_eq!(project(0.0, 0.0, 0.0), (128.0, 128.0));
        let ix = Index::new(vec![]);
        assert_eq!(coords(&Value::Str("48.8, 2.3".into()), &ix), Some((48.8, 2.3)));
        assert_eq!(coords(&Value::List(vec![Value::Str("48.8".into()), Value::Num(2.3)]), &ix), Some((48.8, 2.3)));
        assert_eq!(coords(&Value::Str("hello".into()), &ix), None);
    }

    /// Audit 6. `defaultZoom: -50` made tiles of a millionth of a pixel and the map went
    /// through every one of them; a zoom that is no number went on into the projection.
    #[test]
    fn zoom_settings_are_bounded_before_a_tile_is_counted() {
        let view = |y: &str| Base::parse(&format!("views:\n  - type: map\n{y}")).views[0].clone();
        // what was right stays as it is
        assert_eq!(zooms(&view("")), (1.0, 18.0, None));
        assert_eq!(zooms(&view("    minZoom: 3\n    maxZoom: 12\n    defaultZoom: 7.5\n")), (3.0, 12.0, Some(7.5)));
        assert_eq!(zooms(&view("    minZoom: 0\n    maxZoom: 19\n    defaultZoom: 0\n")), (0.0, 19.0, Some(0.0)));
        // out of order, out of the limits
        assert_eq!(zooms(&view("    minZoom: 12\n    maxZoom: 3\n    defaultZoom: 15\n")), (3.0, 12.0, Some(12.0)));
        assert_eq!(zooms(&view("    minZoom: 4\n    defaultZoom: -50\n")), (4.0, 18.0, Some(4.0)));
        let (w, h) = (1600.0, 1000.0);
        let most = ((w / TILE) as i64 + 2) * ((h / TILE) as i64 + 2);
        let count = |zoom: f64| {
            let (cx, cy) = project(60.0, 179.0, zoom.clamp(0.0, MAX_ZOOM));
            let (zi, ts, xs, ys) = tiles(cx - w / 2.0, cy - h / 2.0, w, h, zoom);
            assert!((0..=19).contains(&zi) && (TILE..=TILE * 8.0).contains(&ts), "zoom {zoom}: level {zi}, tiles of {ts}");
            (xs.end() - xs.start() + 1).max(0) * (ys.end() - ys.start() + 1).max(0)
        };
        let odd = ["-1e30", "1e30", "-50", "40", "nan", "inf", "-inf", ".nan", ".inf", "-.inf", "abc", "5"];
        for min in odd {
            for max in odd {
                for first in odd {
                    let (lo, hi, z) = zooms(&view(&format!("    minZoom: {min}\n    maxZoom: {max}\n    defaultZoom: {first}\n")));
                    assert!(0.0 <= lo && lo <= hi && hi <= MAX_ZOOM && z.is_none_or(|z| lo <= z && z <= hi), "{min} {max} {first}: {lo} {hi} {z:?}");
                    for zoom in [lo, hi, z.unwrap_or(lo)] {
                        let n = count(zoom);
                        assert!((1..=most).contains(&n), "{min} {max} {first}: {n} tiles at zoom {zoom}");
                    }
                }
            }
        }
        // and should such a zoom come to the tiles after all
        for zoom in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, -50.0, 1e9] {
            assert!(count(zoom) <= most, "zoom {zoom}");
        }
    }
}
