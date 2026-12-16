//! Mermaid flowcharts (`graph`/`flowchart` TD, TB, BT, LR, RL): parsed and laid out by the
//! core, measured and drawn here. Other diagram types fall back to showing their source.
use crate::md::Pal;
use eframe::egui::{self, FontId, Pos2, Rect, Sense, Shape, Stroke, Vec2};
use notes_core::mermaid::{NodeShape, layout, parse};

/// Draw the chart; returns false if `src` is not a supported diagram.
pub fn draw(ui: &mut egui::Ui, src: &str, p: &Pal) -> bool {
    let Some(c) = parse(src) else { return false };
    let font = FontId::proportional(14.0);
    let l = layout(&c, |label| {
        ui.painter()
            .layout(label.to_owned(), font.clone(), p.text, 180.0)
            .size()
            .into()
    });
    let size = Vec2::from(l.size);
    // shrink to fit the width of the note
    let s = (ui.available_width() / size.x).min(1.0);
    let (rect, _) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), size.y * s), Sense::hover());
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
