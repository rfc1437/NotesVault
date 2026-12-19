//! Mermaid flowcharts (`graph`/`flowchart` TD, TB, BT, LR, RL): parsed and laid out by the
//! core, measured and drawn here. Other diagram types fall back to showing their source.
//!
//! A chart is parsed and laid out once per source text, at scale 1 (PERFPLAN step 2.3), and
//! kept while it is drawn: a frame at rest does neither. A chart wider than the column is
//! drawn scaled down from that layout; only its labels are laid out at the scaled size
//! (egui's text cannot be scaled crisply once laid out).
use crate::md::Pal;
use crate::seen::Seen;
use eframe::egui::{self, FontId, Pos2, Rect, Sense, Shape, Stroke, Vec2};
use notes_core::mermaid::{Chart, Layout, NodeShape, layout, parse};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// A chart as parsed and laid out from its source.
struct Laid {
    chart: Chart,
    layout: Layout,
}

/// The charts laid out (`kept`), by source text and the scale of the screen they were
/// measured at (a zoom, a window on another screen), for all windows of the app: those drawn
/// in the last two passes of a window, and the last one laid out.
#[derive(Default)]
struct Kept(HashMap<String, Vec<Entry>>);

struct Entry {
    /// the scale of the screen its labels were measured at
    ppp: f32,
    /// the windows it was drawn in, and when
    seen: Seen,
    /// `None`: the source is no chart that is drawn
    laid: Option<Arc<Laid>>,
}

/// The chart of `src`, laid out at scale 1: kept, or parsed and laid out now (its labels
/// measured in `FontId::proportional(14.0)`, wrapped at 180 points).
fn kept(ui: &egui::Ui, src: &str, p: &Pal) -> Option<Arc<Laid>> {
    let ctx = ui.ctx();
    let ppp = ctx.pixels_per_point();
    let charts = ctx.data_mut(|d| {
        d.get_temp_mut_or_default::<Arc<Mutex<Kept>>>(egui::Id::NULL.with("mermaid charts"))
            .clone()
    });
    let mut charts = charts.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(e) = charts
        .0
        .get_mut(src)
        .and_then(|at| at.iter_mut().find(|e| e.ppp == ppp))
    {
        e.seen.mark(ctx);
        return e.laid.clone();
    }
    #[cfg(test)]
    notes_core::test_hooks::bump(&notes_core::test_hooks::CHART_LAYOUTS);
    let laid = lay_out(ctx, src, p);
    // (what no window drew in its last two passes goes: a note left, a chart edited)
    charts.0.retain(|_, at| {
        at.retain_mut(|e| e.seen.shown(ctx));
        !at.is_empty()
    });
    let mut seen = Seen::default();
    seen.mark(ctx);
    charts.0.entry(src.to_owned()).or_default().push(Entry {
        ppp,
        seen,
        laid: laid.clone(),
    });
    laid
}

/// The chart of `src` parsed and laid out at scale 1.
fn lay_out(ctx: &egui::Context, src: &str, p: &Pal) -> Option<Arc<Laid>> {
    parse(src).map(|chart| {
        let font = FontId::proportional(14.0);
        let layout = layout(&chart, |label| {
            ctx.fonts_mut(|f| f.layout(label.to_owned(), font.clone(), p.text, 180.0))
                .size()
                .into()
        });
        Arc::new(Laid { chart, layout })
    })
}

/// The size of the chart of `src` at scale 1, as drawing lays it out (`kept`), without
/// keeping it. None: `src` is not a chart that is drawn.
pub(crate) fn size(ctx: &egui::Context, src: &str, p: &Pal) -> Option<Vec2> {
    let ppp = ctx.pixels_per_point();
    let charts =
        ctx.data(|d| d.get_temp::<Arc<Mutex<Kept>>>(egui::Id::NULL.with("mermaid charts")));
    let kept = charts.and_then(|c| {
        let c = c.lock().unwrap_or_else(|e| e.into_inner());
        let e = c.0.get(src)?.iter().find(|e| e.ppp == ppp)?;
        Some(e.laid.clone())
    });
    let laid = kept.unwrap_or_else(|| lay_out(ctx, src, p))?;
    Some(Vec2::from(laid.layout.size))
}

/// The room a chart of `size` takes in a column `width` wide: as wide, and as high as it is
/// once shrunk to fit (never grown).
pub(crate) fn room(width: f32, size: Vec2) -> Vec2 {
    Vec2::new(width, size.y * (width / size.x).min(1.0))
}

/// Draw the chart; returns false if `src` is not a supported diagram.
pub fn draw(ui: &mut egui::Ui, src: &str, p: &Pal) -> bool {
    let Some(laid) = kept(ui, src, p) else {
        return false;
    };
    let Laid {
        chart: c,
        layout: l,
    } = &*laid;
    let size = Vec2::from(l.size);
    // shrink to fit the width of the note
    let s = (ui.available_width() / size.x).min(1.0);
    let (rect, _) = ui.allocate_exact_size(room(ui.available_width(), size), Sense::hover());
    let origin = Pos2::new(rect.left() + (rect.width() - size.x * s) / 2.0, rect.top());
    let at = |v: [f32; 2]| origin + Vec2::from(v) * s;
    let painter = ui.painter_at(rect);
    // edges
    for (e, line) in c.edges.iter().zip(&l.lines) {
        let (start, end) = (at(line[0]), at(line[1]));
        let dir = (at(l.boxes[e.to].center) - at(l.boxes[e.from].center)).normalized();
        let col = p.muted;
        let stroke = Stroke::new(if e.thick { 2.5 } else { 1.5 }, col);
        if e.dashed {
            painter.extend(Shape::dashed_line(&[start, end], stroke, 6.0, 4.0));
        } else {
            painter.line_segment([start, end], stroke);
        }
        if e.arrow {
            let side = Vec2::new(-dir.y, dir.x);
            painter.add(Shape::convex_polygon(
                vec![
                    end,
                    end - dir * 9.0 + side * 4.5,
                    end - dir * 9.0 - side * 4.5,
                ],
                col,
                Stroke::NONE,
            ));
        }
        if !e.label.is_empty() {
            let mid = start.lerp(end, 0.5);
            let g = painter.layout_no_wrap(e.label.clone(), FontId::proportional(12.0 * s), p.text);
            painter.rect_filled(
                Rect::from_center_size(mid, g.size() + Vec2::splat(6.0)),
                4.0,
                p.bg,
            );
            painter.galley(mid - g.size() / 2.0, g, p.text);
        }
    }
    // nodes
    for (nd, b) in c.nodes.iter().zip(&l.boxes) {
        let r = Rect::from_center_size(at(b.center), Vec2::from(b.size) * s);
        let fill = p.side;
        let stroke = Stroke::new(1.5, p.accent);
        match nd.shape {
            NodeShape::Rect => {
                painter.rect(r, 2.0, fill, stroke, egui::StrokeKind::Inside);
            }
            NodeShape::Round => {
                painter.rect(r, r.height() / 2.0, fill, stroke, egui::StrokeKind::Inside);
            }
            NodeShape::Circle => {
                painter.circle(r.center(), r.width() / 2.0, fill, stroke);
            }
            NodeShape::Diamond => {
                painter.add(Shape::convex_polygon(
                    vec![
                        r.center_top(),
                        r.right_center(),
                        r.center_bottom(),
                        r.left_center(),
                    ],
                    fill,
                    stroke,
                ));
            }
            NodeShape::Flag => {
                painter.add(Shape::convex_polygon(
                    vec![
                        r.left_top(),
                        r.right_top(),
                        r.right_bottom(),
                        r.left_bottom(),
                        r.left_center() + Vec2::new(10.0, 0.0),
                    ],
                    fill,
                    stroke,
                ));
            }
        }
        let g = painter.layout(
            nd.label.clone(),
            FontId::proportional(14.0 * s),
            p.text,
            180.0 * s,
        );
        painter.galley(r.center() - g.size() / 2.0, g, p.text);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use notes_core::test_hooks::Work;

    /// The shapes of a frame that draws the chart `src` at the scale of the screen `ppp`, in a
    /// column `w` points wide, and the charts
    /// laid out for it.
    fn drawn(ctx: &egui::Context, src: &str, ppp: f32, w: f32) -> (String, usize) {
        ctx.set_pixels_per_point(ppp);
        let before = Work::now();
        let mut out = ctx.run_ui(Default::default(), |ui| {
            ui.set_max_width(w);
            assert!(draw(ui, src, &crate::md::pal(false)));
        });
        out.textures_delta.clear();
        let kept = out
            .shapes
            .iter()
            .map(|c| match &c.shape {
                // (a text by what it says, where and how large: not where its glyphs are kept)
                Shape::Text(t) => format!(
                    "{:?} at {:?}, {:?}",
                    t.galley.text(),
                    t.pos,
                    t.galley.size()
                ),
                s => format!("{s:?}"),
            })
            .collect::<Vec<_>>()
            .join("\n");
        (kept, before.since().chart_layouts)
    }

    const ONE: &str = "flowchart TD\n  A[Start] --> B{Is it?}\n  B -->|yes| C((End))\n";
    const TWO: &str = "flowchart LR\n  A[Start] --> B[Other]\n";

    /// A chart kept is drawn as one laid out anew, and is laid out anew for another text or
    /// another scale of the screen (a zoom); scaled to a narrow column, from its layout.
    #[test]
    fn a_chart_is_kept_by_its_text_and_scale() {
        let ctx = egui::Context::default();
        let fresh = |src: &str, ppp: f32, w: f32| drawn(&egui::Context::default(), src, ppp, w).0;
        assert_eq!(drawn(&ctx, ONE, 1.0, 600.0), (fresh(ONE, 1.0, 600.0), 1));
        assert_eq!(drawn(&ctx, ONE, 1.0, 600.0), (fresh(ONE, 1.0, 600.0), 0));
        assert_eq!(drawn(&ctx, ONE, 1.0, 60.0), (fresh(ONE, 1.0, 60.0), 0));
        assert_eq!(drawn(&ctx, TWO, 1.0, 600.0), (fresh(TWO, 1.0, 600.0), 1));
        assert_eq!(drawn(&ctx, TWO, 2.0, 600.0), (fresh(TWO, 2.0, 600.0), 1));
    }

    /// A chart drawn in neither this pass nor the one before is let go of once another is
    /// laid out (a note left, a chart edited): what is kept does not grow with each chart
    /// ever drawn.
    #[test]
    fn a_chart_not_drawn_is_let_go_of() {
        let ctx = egui::Context::default();
        let three = "flowchart TD\n  X --> Y\n";
        assert_eq!(drawn(&ctx, ONE, 1.0, 600.0).1, 1);
        assert_eq!(drawn(&ctx, TWO, 1.0, 600.0).1, 1);
        assert_eq!(drawn(&ctx, TWO, 1.0, 600.0).1, 0);
        assert_eq!(drawn(&ctx, three, 1.0, 600.0).1, 1);
        assert_eq!(
            drawn(&ctx, TWO, 1.0, 600.0).1,
            0,
            "drawn in the pass before"
        );
        assert_eq!(drawn(&ctx, ONE, 1.0, 600.0).1, 1, "laid out anew");
    }

    /// The same chart in the main window and in the window of a popped-out tab on a screen
    /// of another scale is laid out once for each, not again in every frame; and kept as long
    /// as each window draws it, however its passes are counted.
    #[test]
    fn a_chart_in_two_windows_is_laid_out_once_for_each() {
        let ctx = egui::Context::default();
        let window = egui::ViewportId::from_hash_of("window");
        let draw = |ui: &mut egui::Ui| {
            assert!(super::draw(ui, ONE, &crate::md::pal(false)));
        };
        let before = Work::now();
        for _ in 0..10 {
            crate::seen::frame(
                &ctx,
                &mut |ui| draw(ui),
                &mut [(window, &mut |ui| draw(ui))],
            )
            .textures_delta
            .clear();
        }
        assert_eq!(before.since().chart_layouts, 2);
    }
}
