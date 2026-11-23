//! Mermaid flowcharts (`graph`/`flowchart` TD, TB, BT, LR, RL): parsed and drawn with a
//! simple layered layout. Other diagram types fall back to showing their source.
use crate::md::Pal;
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Shape, Stroke, Vec2};

#[derive(Clone, Copy, PartialEq)]
enum NodeShape {
    Rect,
    Round,
    Diamond,
    Circle,
    Flag,
}

struct Node {
    id: String,
    label: String,
    shape: NodeShape,
}

struct Edge {
    from: usize,
    to: usize,
    label: String,
    dashed: bool,
    thick: bool,
    arrow: bool,
}

pub struct Chart {
    nodes: Vec<Node>,
    edges: Vec<Edge>,
    /// true: top to bottom, false: left to right
    vertical: bool,
    reversed: bool,
}

/// Parse one node reference like `A`, `A[Text]`, `B(Text)`, `C{Is it?}`, `D((x))`.
fn parse_node(s: &str, nodes: &mut Vec<Node>) -> Option<usize> {
    let s = s.trim().trim_end_matches(';').trim();
    if s.is_empty() {
        return None;
    }
    let id_end = s.find(['[', '(', '{', '>']).unwrap_or(s.len());
    let id = s[..id_end].trim().to_string();
    if id.is_empty() {
        return None;
    }
    let rest = &s[id_end..];
    let (shape, label) = if let Some(x) = rest.strip_prefix("((").and_then(|r| r.strip_suffix("))")) {
        (Some(NodeShape::Circle), x)
    } else if let Some(x) = rest.strip_prefix("([").and_then(|r| r.strip_suffix("])")) {
        (Some(NodeShape::Round), x)
    } else if let Some(x) = rest.strip_prefix('[').and_then(|r| r.strip_suffix(']')) {
        (Some(NodeShape::Rect), x)
    } else if let Some(x) = rest.strip_prefix('(').and_then(|r| r.strip_suffix(')')) {
        (Some(NodeShape::Round), x)
    } else if let Some(x) = rest.strip_prefix('{').and_then(|r| r.strip_suffix('}')) {
        (Some(NodeShape::Diamond), x)
    } else if let Some(x) = rest.strip_prefix('>').and_then(|r| r.strip_suffix(']')) {
        (Some(NodeShape::Flag), x)
    } else {
        (None, "")
    };
    let label = label.trim().trim_matches('"').to_string();
    match nodes.iter().position(|n| n.id == id) {
        Some(i) => {
            if let Some(sh) = shape {
                nodes[i].shape = sh;
                nodes[i].label = label;
            }
            Some(i)
        }
        None => {
            nodes.push(Node { label: if shape.is_some() { label } else { id.clone() }, id, shape: shape.unwrap_or(NodeShape::Rect) });
            Some(nodes.len() - 1)
        }
    }
}

const ARROWS: [&str; 9] = ["-.->", "==>", "-->", "---", "-.-", "===", "--o", "--x", "->"];

pub fn parse(src: &str) -> Option<Chart> {
    let mut lines = src.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with("%%"));
    let head = lines.next()?;
    let mut words = head.split_whitespace();
    if !matches!(words.next(), Some("graph" | "flowchart")) {
        return None;
    }
    let dir = words.next().unwrap_or("TD").to_uppercase();
    let (vertical, reversed) = match dir.as_str() {
        "LR" => (false, false),
        "RL" => (false, true),
        "BT" => (true, true),
        _ => (true, false),
    };
    let mut chart = Chart { nodes: vec![], edges: vec![], vertical, reversed };
    for line in lines {
        if line.starts_with("subgraph") || line == "end" || line.starts_with("style") || line.starts_with("classDef") || line.starts_with("class ") || line.starts_with("click") || line.starts_with("linkStyle") {
            continue;
        }
        for stmt in line.split(';').filter(|s| !s.trim().is_empty()) {
            // split a chain "A --> B -->|x| C" into parts
            let mut rest = stmt.trim().to_string();
            let mut prev: Option<usize> = None;
            loop {
                let found = ARROWS.iter().filter_map(|a| rest.find(a).map(|i| (i, *a))).min_by_key(|(i, _)| *i);
                let Some((i, arrow)) = found else {
                    let n = parse_node(&rest, &mut chart.nodes);
                    if let (Some(p), Some(n)) = (prev, n) {
                        let _ = (p, n);
                    }
                    break;
                };
                let left = rest[..i].to_string();
                let mut after = rest[i + arrow.len()..].trim_start().to_string();
                let mut label = String::new();
                if let Some(r) = after.strip_prefix('|') {
                    if let Some(e) = r.find('|') {
                        label = r[..e].trim().to_string();
                        after = r[e + 1..].trim_start().to_string();
                    }
                }
                let from = if left.trim().is_empty() { prev } else { parse_node(&left, &mut chart.nodes) };
                // the target is everything up to the next arrow
                let next = ARROWS.iter().filter_map(|a| after.find(a)).min().unwrap_or(after.len());
                let to = parse_node(&after[..next], &mut chart.nodes);
                if let (Some(f), Some(t)) = (from, to) {
                    chart.edges.push(Edge { from: f, to: t, label, dashed: arrow.contains('.'), thick: arrow.contains('='), arrow: arrow.ends_with('>') || arrow.ends_with('o') || arrow.ends_with('x') });
                }
                prev = to;
                if next >= after.len() {
                    break;
                }
                rest = after[next..].to_string();
            }
        }
    }
    (!chart.nodes.is_empty()).then_some(chart)
}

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

#[cfg(test)]
mod tests {
    #[test]
    fn flowchart() {
        let c = super::parse("graph LR\n  A[Start] --> B{Ok?}\n  B -->|yes| C(Done)\n  B -.-> A").unwrap();
        assert_eq!(c.nodes.len(), 3);
        assert_eq!(c.edges.len(), 3);
        assert_eq!(c.nodes[1].label, "Ok?");
        assert_eq!(c.edges[1].label, "yes");
        assert!(super::parse("sequenceDiagram\nA->>B: hi").is_none());
    }
}
