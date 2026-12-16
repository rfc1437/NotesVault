//! Map layout: notes with coordinates as pins on web map tiles (Web Mercator, 256 px tiles).
use super::expr::{Index, Value, display};
use super::ui::Out;
use super::{Base, Results, View};
// which rows have a place on the map, and the zoom levels of a view, are the core's
use crate::md::{Pal, bold};
use eframe::egui::{self, Color32, Pos2, Rect, RichText, Sense, Stroke, Vec2};
use notes_core::bases::map::{MAX_ZOOM, pins as pins_of, value_of};
pub use notes_core::bases::map::{MapState, coords, zooms};

const TILE: f64 = 256.0;

/// World pixel position at zoom `z`.
pub fn project(lat: f64, lon: f64, z: f64) -> (f64, f64) {
    let n = TILE * 2f64.powf(z);
    let lat = lat.clamp(-85.05, 85.05).to_radians();
    (
        (lon + 180.0) / 360.0 * n,
        (1.0 - (lat.tan() + 1.0 / lat.cos()).ln() / std::f64::consts::PI) / 2.0 * n,
    )
}

pub fn unproject(x: f64, y: f64, z: f64) -> (f64, f64) {
    let n = TILE * 2f64.powf(z);
    let lon = x / n * 360.0 - 180.0;
    let lat = (std::f64::consts::PI * (1.0 - 2.0 * y / n))
        .sinh()
        .atan()
        .to_degrees();
    (lat, lon)
}

/// The tiles under a window `w` × `h` whose left top is the world pixel (`ox`, `oy`) at
/// `zoom`: the tile level, the size of a tile on screen, and the columns and rows. The
/// columns go around the world (`rem_euclid`), the rows end with it.
fn tiles(
    ox: f64,
    oy: f64,
    w: f64,
    h: f64,
    zoom: f64,
) -> (
    i64,
    f64,
    std::ops::RangeInclusive<i64>,
    std::ops::RangeInclusive<i64>,
) {
    let zoom = if zoom.is_finite() {
        zoom.clamp(0.0, MAX_ZOOM)
    } else {
        0.0
    };
    let zi = zoom.floor().min(19.0);
    let ts = TILE * 2f64.powf(zoom - zi);
    let n = 2f64.powf(zi) as i64;
    let at = |v: f64| (v / ts).floor() as i64;
    (
        zi as i64,
        ts,
        at(ox)..=at(ox + w),
        at(oy).max(0)..=at(oy + h).min(n - 1),
    )
}

/// From the tip of a pin to the middle of its head.
const HEAD: Vec2 = Vec2::new(0.0, -16.0);

/// Where the pins (row, lat, lon, color) show in a window `w` × `h` whose left top is the
/// world pixel (`ox`, `oy`) at `zoom`: the pin and its tip from the window's left top, once
/// for every world in view, as the tiles go around. A pin whose tip is just outside still
/// shows the part of it that is inside.
fn spots(
    pins: &[(usize, f64, f64, Color32)],
    ox: f64,
    oy: f64,
    w: f64,
    h: f64,
    zoom: f64,
) -> Vec<(usize, Vec2)> {
    let zoom = if zoom.is_finite() {
        zoom.clamp(0.0, MAX_ZOOM)
    } else {
        0.0
    };
    let n = TILE * 2f64.powf(zoom);
    let mut out = vec![];
    for (i, (_, lat, lon, _)) in pins.iter().enumerate() {
        let (x, y) = project(*lat, *lon, zoom);
        let (x, y) = (x.rem_euclid(n) - ox, y - oy);
        if !(0.0..=h + 24.0).contains(&y) {
            continue;
        }
        // the worlds whose copy of the pin is within its half width of the window
        let (a, b) = (
            ((-9.0 - x) / n).ceil() as i64,
            ((w + 9.0 - x) / n).floor() as i64,
        );
        out.extend((a..=b).map(|k| (i, Vec2::new((x + k as f64 * n) as f32, y as f32))));
    }
    out
}

/// The pin whose head is under the pointer at `m` (from the window's left top), and the middle
/// of that head: of those lying over each other the one drawn last.
fn hit(spots: &[(usize, Vec2)], m: Vec2) -> Option<(usize, Vec2)> {
    spots
        .iter()
        .rev()
        .map(|(i, at)| (*i, *at + HEAD))
        .find(|(_, head)| (m - *head).length() < 10.0)
}

#[allow(clippy::too_many_arguments)]
pub fn map(
    ui: &mut egui::Ui,
    base: &Base,
    view: &View,
    res: &Results,
    ix: &Index,
    state: &mut Option<MapState>,
    p: &Pal,
    embedded: bool,
    out: &mut Vec<Out>,
) {
    let dark = p.bg.r() < 128;
    let (Some(cprop), Some(pins)) = (view.opt("coordinates"), pins_of(base, view, res, ix)) else {
        ui.label(RichText::new(crate::i18n::tr("Choose a marker coordinates property in the view settings (a list “lat, lng” or two numbers).")).color(p.muted));
        return;
    };
    // pins: (row, lat, lon, color)
    let pins: Vec<(usize, f64, f64, Color32)> = pins
        .iter()
        .map(|pin| {
            (
                pin.row,
                pin.lat,
                pin.lon,
                pin.color
                    .map_or(p.accent, |[r, g, b]| Color32::from_rgb(r, g, b)),
            )
        })
        .collect();
    let height = if embedded {
        view.opt_f("mapHeight")
            .filter(|h| h.is_finite())
            .map_or(400.0, |h| h.clamp(100.0, 4000.0))
    } else {
        ui.available_height().max(420.0) - 10.0
    };
    let (rect, resp) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), height),
        Sense::click_and_drag(),
    );
    // first view: the given center/zoom, or all pins (redone on resize until the map is moved)
    let size = [rect.width(), rect.height()];
    if state.is_some_and(|s| s.auto.is_some_and(|sz| sz != size)) {
        *state = None;
    }
    let (min_z, max_z, zoom) = zooms(view);
    let st = state.get_or_insert_with(|| {
        if let Some((lat, lon)) = view.opt("center").and_then(|c| coords(&Value::Str(c), ix)) {
            return MapState {
                lat,
                lon,
                zoom: zoom.unwrap_or(5.0),
                auto: Some(size),
            };
        }
        if pins.is_empty() {
            return MapState {
                lat: 30.0,
                lon: 0.0,
                zoom: zoom.unwrap_or(1.5),
                auto: Some(size),
            };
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
        MapState {
            lat,
            lon,
            zoom: zoom.unwrap_or(fit),
            auto: Some(size),
        }
    });
    // also a fitted zoom, and a view whose limits changed in its file while it was shown
    st.zoom = st.zoom.clamp(min_z, max_z);
    // pan and zoom
    let (cx, cy) = project(st.lat, st.lon, st.zoom);
    let (mut cx, mut cy) = (
        cx - resp.drag_delta().x as f64,
        cy - resp.drag_delta().y as f64,
    );
    if resp.dragged() {
        st.auto = None;
    }
    if resp.hovered() {
        let (scroll, pinch) = ui.input(|i| (i.smooth_scroll_delta.y, i.zoom_delta()));
        let dz = (scroll as f64 / 300.0) + (pinch as f64).log2();
        if dz.abs() > 1e-4 {
            // zoom around the pointer
            let ptr = resp.hover_pos().unwrap_or(rect.center());
            let (mx, my) = (
                cx + (ptr.x - rect.center().x) as f64,
                cy + (ptr.y - rect.center().y) as f64,
            );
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
    painter.rect_filled(
        rect,
        6.0,
        if dark {
            Color32::from_rgb(0x26, 0x2a, 0x30)
        } else {
            Color32::from_rgb(0xe8, 0xec, 0xef)
        },
    );
    // tiles
    let (ox, oy) = (
        cx - rect.width() as f64 / 2.0,
        cy - rect.height() as f64 / 2.0,
    );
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
            let url = tmpl
                .replace("{z}", &zi.to_string())
                .replace("{x}", &wx.to_string())
                .replace("{y}", &ty.to_string());
            let min = Pos2::new(
                rect.left() + (tx as f64 * ts - ox) as f32,
                rect.top() + (ty as f64 * ts - oy) as f32,
            );
            let r = Rect::from_min_size(min, Vec2::splat(ts as f32 + 0.5));
            egui::Image::new(url).paint_at(&tui, r);
        }
    }
    // pins
    let spots = spots(
        &pins,
        ox,
        oy,
        rect.width() as f64,
        rect.height() as f64,
        st.zoom,
    );
    for (i, at) in &spots {
        let (pt, col) = (rect.left_top() + *at, pins[*i].3);
        let head = pt + HEAD;
        painter.add(egui::Shape::convex_polygon(
            vec![pt, head + Vec2::new(-6.5, 3.5), head + Vec2::new(6.5, 3.5)],
            col,
            Stroke::NONE,
        ));
        painter.circle(head, 8.0, col, Stroke::new(1.5, Color32::WHITE));
        painter.circle_filled(head, 3.0, Color32::WHITE);
    }
    let hovered = resp
        .hover_pos()
        .and_then(|m| hit(&spots, m - rect.left_top()))
        .map(|(i, head)| (pins[i].0, rect.left_top() + head));
    if let Some((row, at)) = hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        egui::Area::new(egui::Id::unique(("pin", row)))
            .order(egui::Order::Tooltip)
            .fixed_pos(at + Vec2::new(12.0, -10.0))
            .show(ui.ctx(), |ui| {
                egui::Frame::new()
                    .fill(p.side)
                    .stroke(Stroke::new(1.0, p.border))
                    .corner_radius(6.0)
                    .inner_margin(8.0)
                    .show(ui, |ui| {
                        ui.label(bold(RichText::new(&ix.rows[row].basename).size(14.0)));
                        for c in view
                            .order
                            .iter()
                            .filter(|c| *c != "file.name" && **c != cprop)
                        {
                            let v = display(ix, &value_of(base, ix, row, c));
                            if !v.is_empty() {
                                ui.label(
                                    RichText::new(format!("{}: {v}", base.label(c)))
                                        .size(12.5)
                                        .color(p.muted),
                                );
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
        painter.rect(
            r,
            4.0,
            p.side,
            Stroke::new(1.0, p.border),
            egui::StrokeKind::Inside,
        );
        painter.text(
            r.center(),
            egui::Align2::CENTER_CENTER,
            t,
            egui::FontId::proportional(16.0),
            p.text,
        );
    };
    let zin = Rect::from_min_size(rect.right_top() + Vec2::new(-36.0, 10.0), Vec2::splat(26.0));
    let zout = zin.translate(Vec2::new(0.0, 30.0));
    btn(&painter, zin, "+");
    btn(&painter, zout, "−");
    if ui
        .interact(zin, ui.scope_id().with("zin"), Sense::click())
        .clicked()
    {
        st.zoom = (st.zoom + 1.0).min(max_z);
        st.auto = None;
    }
    if ui
        .interact(zout, ui.scope_id().with("zout"), Sense::click())
        .clicked()
    {
        st.zoom = (st.zoom - 1.0).max(min_z);
        st.auto = None;
    }
    let attr = if view.opt("mapTiles").is_some() {
        "Map tiles: see view settings"
    } else {
        "Esri, HERE, Garmin, © OpenStreetMap contributors"
    };
    let g = painter.layout_no_wrap(attr.into(), egui::FontId::proportional(10.5), p.muted);
    let ar = Rect::from_min_size(
        rect.right_bottom() - g.size() - Vec2::new(10.0, 6.0),
        g.size() + Vec2::new(8.0, 4.0),
    );
    painter.rect_filled(ar, 3.0, p.bg.gamma_multiply(0.8));
    painter.galley(ar.min + Vec2::new(4.0, 2.0), g, p.muted);
    if pins.is_empty() {
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            "No results have coordinates",
            egui::FontId::proportional(14.0),
            p.muted,
        );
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
        assert_eq!(
            coords(&Value::Str("48.8, 2.3".into()), &ix),
            Some((48.8, 2.3))
        );
        assert_eq!(
            coords(
                &Value::List(vec![Value::Str("48.8".into()), Value::Num(2.3)]),
                &ix
            ),
            Some((48.8, 2.3))
        );
        assert_eq!(coords(&Value::Str("hello".into()), &ix), None);
    }

    /// Audit 9. The tiles went around the world and the pins did not: a pin showed in one world
    /// only, and across the date line a place a step away was not on the map at all.
    #[test]
    fn pins_go_around_the_world_with_the_tiles() {
        let c = Color32::RED;
        let pins = [
            (7, 48.85, 2.29, c),
            (8, -17.7, 179.9, c),
            (9, -17.7, -179.9, c),
            (10, 0.0, 180.0, c),
            (11, 0.0, -180.0, c),
        ];
        let window = |lat: f64, lon: f64, zoom: f64, w: f64, h: f64| {
            let (cx, cy) = project(lat, lon, zoom);
            (cx - w / 2.0, cy - h / 2.0)
        };
        let of = |s: &[(usize, Vec2)], i: usize| {
            s.iter()
                .filter(|p| p.0 == i)
                .map(|p| p.1)
                .collect::<Vec<_>>()
        };

        // the whole world several times: each pin once in each, on its own place of the tile
        for (zoom, lon, w) in [
            (0.0, 0.0, 1000.0),
            (0.0, 170.0, 1600.0),
            (1.0, -175.0, 1600.0),
            (1.5, 2000.0, 1300.0),
            (2.0, -900.0, 2500.0),
        ] {
            let (h, n) = (700.0, TILE * 2f64.powf(zoom));
            let (ox, oy) = window(0.0, lon, zoom, w, h);
            let all = spots(&pins, ox, oy, w, h, zoom);
            let (zi, ts, xs, _) = tiles(ox, oy, w, h, zoom);
            for (i, pin) in pins.iter().enumerate() {
                let at = of(&all, i);
                let (x, y) = project(pin.1, pin.2, zoom);
                let first = (x - ox).rem_euclid(n);
                // every place in the window (and the half pin beside it) that is this pin's
                let want: Vec<f64> = (-3..40)
                    .map(|k| first + k as f64 * n)
                    .filter(|sx| (-9.0..=w + 9.0).contains(sx))
                    .collect();
                assert!(want.len() >= (w / n) as usize, "zoom {zoom}: {want:?}");
                assert_eq!(
                    at.len(),
                    want.len(),
                    "zoom {zoom}, lon {lon}, pin {i}: {at:?} for {want:?}"
                );
                for (p, sx) in at.iter().zip(&want) {
                    assert!(
                        (p.x as f64 - sx).abs() < 0.01 && (p.y as f64 - (y - oy)).abs() < 0.01,
                        "pin {i}: {p:?} for {sx}"
                    );
                    // under it is the tile it is on in the first world
                    let col = ((ox + sx) / ts).floor() as i64;
                    if (-0.5..=w).contains(sx) && ((ox + sx) / ts).fract().abs() > 1e-6 {
                        assert!(xs.contains(&col), "pin {i} at {sx}: column {col} of {xs:?}");
                        assert_eq!(
                            col.rem_euclid(1 << zi),
                            (x.rem_euclid(n) / ts).floor() as i64 % (1 << zi),
                            "pin {i} at {sx}"
                        );
                    }
                }
                // the pointer on each of them is on this pin, and the tooltip is at that one
                for p in &at {
                    let m = *p + HEAD + Vec2::new(3.0, 4.0);
                    let (j, head) = hit(&all, m).expect("a pin there");
                    assert!(
                        (head - (*p + HEAD)).length() < 1.0
                            && pins[j].1 == pin.1
                            && ((pins[j].2 - pin.2).abs() < 0.3
                                || (pins[j].2 - pin.2).abs() > 359.7),
                        "pin {i} at {p:?}: {j} at {head:?}"
                    );
                    assert_eq!(
                        hit(&all, *p + HEAD + Vec2::new(40.0, 0.0)).map(|h| h.0),
                        None
                    );
                }
            }
        }

        // over the date line: both sides of it are there, side by side, east of it to the right
        for center in [180.0, -180.0, 179.0, -179.5, 540.0] {
            let (zoom, w, h) = (6.0, 800.0, 600.0);
            let (ox, oy) = window(-17.7, center, zoom, w, h);
            let all = spots(&pins, ox, oy, w, h, zoom);
            let (west, east) = (of(&all, 1), of(&all, 2));
            assert_eq!(
                (west.len(), east.len(), of(&all, 0).len()),
                (1, 1, 0),
                "center {center}: {all:?}"
            );
            let gap = (east[0].x - west[0].x) as f64;
            assert!(
                (gap - 0.2 / 360.0 * TILE * 64.0).abs() < 0.01 && west[0].y == east[0].y,
                "center {center}: {gap}"
            );
            assert!((0.0..w as f32).contains(&west[0].x) && (0.0..h as f32).contains(&west[0].y));
            assert_eq!(
                hit(&all, west[0] + HEAD + Vec2::new(-8.0, 0.0)).map(|h| h.0),
                Some(1)
            );
            assert_eq!(
                hit(&all, east[0] + HEAD + Vec2::new(8.0, 0.0)).map(|h| h.0),
                Some(2)
            );
        }
        // the line itself is one place, from whichever side it is written
        let (ox, oy) = window(0.0, 180.0, 4.0, 600.0, 400.0);
        let all = spots(&pins, ox, oy, 600.0, 400.0, 4.0);
        assert_eq!(
            (of(&all, 3), of(&all, 4)),
            (vec![Vec2::new(300.0, 200.0)], vec![Vec2::new(300.0, 200.0)])
        );
        assert_eq!(
            hit(&all, Vec2::new(300.0, 184.0)).map(|h| h.0),
            Some(4),
            "the one drawn last"
        );

        // a pin half over the edge is drawn and one beyond is not; no zoom makes pins without end
        let (ox, oy) = window(48.85, 2.29, 10.0, 400.0, 300.0);
        let one = [pins[0]];
        assert_eq!(
            spots(&one, ox, oy, 400.0, 300.0, 10.0),
            [(0, Vec2::new(200.0, 150.0))]
        );
        assert_eq!(spots(&one, ox + 205.0, oy, 400.0, 300.0, 10.0).len(), 1);
        assert_eq!(spots(&one, ox + 215.0, oy, 400.0, 300.0, 10.0).len(), 0);
        assert_eq!(spots(&one, ox, oy + 160.0, 400.0, 300.0, 10.0).len(), 0);
        for zoom in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, -50.0, 1e9] {
            assert!(
                spots(&one, 0.0, 0.0, 1600.0, 1000.0, zoom).len() <= 8,
                "zoom {zoom}"
            );
        }
    }

    /// Audit 6. `defaultZoom: -50` made tiles of a millionth of a pixel and the map went
    /// through every one of them; a zoom that is no number went on into the projection.
    #[test]
    fn zoom_settings_are_bounded_before_a_tile_is_counted() {
        let view = |y: &str| Base::parse(&format!("views:\n  - type: map\n{y}")).views[0].clone();
        // what was right stays as it is
        assert_eq!(zooms(&view("")), (1.0, 18.0, None));
        assert_eq!(
            zooms(&view(
                "    minZoom: 3\n    maxZoom: 12\n    defaultZoom: 7.5\n"
            )),
            (3.0, 12.0, Some(7.5))
        );
        assert_eq!(
            zooms(&view(
                "    minZoom: 0\n    maxZoom: 19\n    defaultZoom: 0\n"
            )),
            (0.0, 19.0, Some(0.0))
        );
        // out of order, out of the limits
        assert_eq!(
            zooms(&view(
                "    minZoom: 12\n    maxZoom: 3\n    defaultZoom: 15\n"
            )),
            (3.0, 12.0, Some(12.0))
        );
        assert_eq!(
            zooms(&view("    minZoom: 4\n    defaultZoom: -50\n")),
            (4.0, 18.0, Some(4.0))
        );
        let (w, h) = (1600.0, 1000.0);
        let most = ((w / TILE) as i64 + 2) * ((h / TILE) as i64 + 2);
        let count = |zoom: f64| {
            let (cx, cy) = project(60.0, 179.0, zoom.clamp(0.0, MAX_ZOOM));
            let (zi, ts, xs, ys) = tiles(cx - w / 2.0, cy - h / 2.0, w, h, zoom);
            assert!(
                (0..=19).contains(&zi) && (TILE..=TILE * 8.0).contains(&ts),
                "zoom {zoom}: level {zi}, tiles of {ts}"
            );
            (xs.end() - xs.start() + 1).max(0) * (ys.end() - ys.start() + 1).max(0)
        };
        let odd = [
            "-1e30", "1e30", "-50", "40", "nan", "inf", "-inf", ".nan", ".inf", "-.inf", "abc", "5",
        ];
        for min in odd {
            for max in odd {
                for first in odd {
                    let (lo, hi, z) = zooms(&view(&format!(
                        "    minZoom: {min}\n    maxZoom: {max}\n    defaultZoom: {first}\n"
                    )));
                    assert!(
                        0.0 <= lo
                            && lo <= hi
                            && hi <= MAX_ZOOM
                            && z.is_none_or(|z| lo <= z && z <= hi),
                        "{min} {max} {first}: {lo} {hi} {z:?}"
                    );
                    for zoom in [lo, hi, z.unwrap_or(lo)] {
                        let n = count(zoom);
                        assert!(
                            (1..=most).contains(&n),
                            "{min} {max} {first}: {n} tiles at zoom {zoom}"
                        );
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
