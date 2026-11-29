//! Mermaid flowcharts (`graph`/`flowchart` TD, TB, BT, LR, RL): parsed by the core and drawn
//! here with a simple layered layout. Other diagram types fall back to showing their source.
use crate::md::Pal;
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Shape, Stroke, Vec2};
use notes_core::mermaid::{NodeShape, parse};

/// Draw the chart; returns false if `src` is not a supported diagram.
pub fn draw(ui: &mut egui::Ui, src: &str, p: &Pal) -> bool {
    let Some(c) = parse(src) else { return false };
    let n = c.nodes.len();
    // longest-path layering
    let mut layer = vec![0usize; n];
    for _ in 0..n {
        let mut changed = false;
        for e in &c.edges {
            if e.from != e.to && layer[e.to] < layer[e.from] + 1 && layer[e.from] + 1 < n {
                layer[e.to] = layer[e.from] + 1;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    let layers = layer.iter().copied().max().unwrap_or(0) + 1;
    let font = FontId::proportional(14.0);
    let sizes: Vec<Vec2> = c
        .nodes
        .iter()
        .map(|nd| {
            let g = ui.painter().layout(nd.label.clone(), font.clone(), p.text, 180.0);
            let s = g.size() + Vec2::new(28.0, 18.0);
            match nd.shape {
                NodeShape::Diamond => s * 1.35,
                NodeShape::Circle => Vec2::splat(s.x.max(s.y) + 6.0),
                _ => s,
            }
        })
        .collect();
    let (gap_main, gap_cross) = if c.vertical { (60.0, 30.0) } else { (70.0, 24.0) };
    let mut rows: Vec<Vec<usize>> = vec![vec![]; layers];
    for i in 0..n {
        rows[layer[i]].push(i);
    }
    // main-axis extent of each layer and cross-axis extent of each row
    let main = |s: Vec2| if c.vertical { s.y } else { s.x };
    let cross = |s: Vec2| if c.vertical { s.x } else { s.y };
    let layer_main: Vec<f32> = rows.iter().map(|r| r.iter().map(|&i| main(sizes[i])).fold(0.0, f32::max)).collect();
    let row_cross: Vec<f32> = rows.iter().map(|r| r.iter().map(|&i| cross(sizes[i])).sum::<f32>() + gap_cross * (r.len().saturating_sub(1)) as f32).collect();
    let total_cross = row_cross.iter().copied().fold(0.0, f32::max);
    let total_main = layer_main.iter().sum::<f32>() + gap_main * (layers - 1) as f32;
    let size = if c.vertical { Vec2::new(total_cross, total_main) } else { Vec2::new(total_main, total_cross) } + Vec2::splat(20.0);
    // shrink to fit the width of the note
    let s = (ui.available_width() / size.x).min(1.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), size.y * s), Sense::hover());
    let origin = Pos2::new(rect.left() + (rect.width() - size.x * s) / 2.0 + 10.0 * s, rect.top() + 10.0 * s);
    let mut centers = vec![Pos2::ZERO; n];
    let mut m = 0.0;
    for (li0, row) in rows.iter().enumerate() {
        let li = if c.reversed { layers - 1 - li0 } else { li0 };
        let lm: f32 = rows.iter().enumerate().filter(|(k, _)| if c.reversed { *k > li0 } else { *k < li0 }).map(|(k, _)| layer_main[k] + gap_main).sum();
        let _ = (li, m);
        let mut x = (total_cross - row_cross[li0]) / 2.0;
        for &i in row {
            let cc = x + cross(sizes[i]) / 2.0;
            let mm = lm + layer_main[li0] / 2.0;
            centers[i] = origin + if c.vertical { Vec2::new(cc, mm) } else { Vec2::new(mm, cc) } * s;
            x += cross(sizes[i]) + gap_cross;
        }
        m += layer_main[li0];
    }
    let sizes: Vec<Vec2> = sizes.iter().map(|v| *v * s).collect();
    let painter = ui.painter_at(rect);
    // edges
    for e in &c.edges {
        let (a, b) = (centers[e.from], centers[e.to]);
        let ra = Rect::from_center_size(a, sizes[e.from]);
        let rb = Rect::from_center_size(b, sizes[e.to]);
        let dir = (b - a).normalized();
        let clip = |r: Rect, from: Pos2, d: Vec2| {
            let tx = if d.x.abs() > 1e-3 { (r.width() / 2.0) / d.x.abs() } else { f32::MAX };
            let ty = if d.y.abs() > 1e-3 { (r.height() / 2.0) / d.y.abs() } else { f32::MAX };
            from + d * tx.min(ty)
        };
        let start = clip(ra, a, dir);
        let end = clip(rb, b, -dir);
        let col = p.muted;
        let stroke = Stroke::new(if e.thick { 2.5 } else { 1.5 }, col);
        if e.dashed {
            painter.extend(Shape::dashed_line(&[start, end], stroke, 6.0, 4.0));
        } else {
            painter.line_segment([start, end], stroke);
        }
        if e.arrow {
            let side = Vec2::new(-dir.y, dir.x);
            painter.add(Shape::convex_polygon(vec![end, end - dir * 9.0 + side * 4.5, end - dir * 9.0 - side * 4.5], col, Stroke::NONE));
        }
        if !e.label.is_empty() {
            let mid = start.lerp(end, 0.5);
            let g = painter.layout_no_wrap(e.label.clone(), FontId::proportional(12.0 * s), p.text);
            painter.rect_filled(Rect::from_center_size(mid, g.size() + Vec2::splat(6.0)), 4.0, p.bg);
            painter.galley(mid - g.size() / 2.0, g, p.text);
        }
    }
    // nodes
    for (i, nd) in c.nodes.iter().enumerate() {
        let r = Rect::from_center_size(centers[i], sizes[i]);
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
                painter.add(Shape::convex_polygon(vec![r.center_top(), r.right_center(), r.center_bottom(), r.left_center()], fill, stroke));
            }
            NodeShape::Flag => {
                painter.add(Shape::convex_polygon(vec![r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_center() + Vec2::new(10.0, 0.0)], fill, stroke));
            }
        }
        let g = painter.layout(nd.label.clone(), FontId::proportional(14.0 * s), p.text, 180.0 * s);
        painter.galley(r.center() - g.size() / 2.0, g, p.text);
    }
    let _ = (Align2::CENTER_CENTER, Color32::WHITE);
    true
}
