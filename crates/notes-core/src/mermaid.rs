//! Mermaid flowcharts (`graph`/`flowchart` TD, TB, BT, LR, RL), read into nodes and edges
//! and laid out in layers (`layout`): a frontend measures the labels and draws the boxes and
//! lines where they are put. Other diagram types are not read.

/// The outline of a node, by its brackets: `[..]`, `(..)`, `{..}`, `((..))`, `>..]`.
#[derive(Clone, Copy, PartialEq)]
pub enum NodeShape {
    Rect,
    Round,
    Diamond,
    Circle,
    Flag,
}

/// A node of a flowchart: its id, the text shown in it, its outline.
pub struct Node {
    pub id: String,
    pub label: String,
    pub shape: NodeShape,
}

/// A link between two nodes (indices into `Chart::nodes`), as its arrow is written.
pub struct Edge {
    pub from: usize,
    pub to: usize,
    pub label: String,
    pub dashed: bool,
    pub thick: bool,
    pub arrow: bool,
}

/// A parsed flowchart.
pub struct Chart {
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
    /// true: top to bottom, false: left to right
    pub vertical: bool,
    /// drawn the other way round: bottom to top, right to left
    pub reversed: bool,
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
    let (shape, label) = if let Some(x) = rest.strip_prefix("((").and_then(|r| r.strip_suffix("))"))
    {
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
            nodes.push(Node {
                label: if shape.is_some() { label } else { id.clone() },
                id,
                shape: shape.unwrap_or(NodeShape::Rect),
            });
            Some(nodes.len() - 1)
        }
    }
}

const ARROWS: [&str; 9] = [
    "-.->", "==>", "-->", "---", "-.-", "===", "--o", "--x", "->",
];

/// Read a `graph`/`flowchart` diagram. `None` for other diagram types and for one without nodes.
pub fn parse(src: &str) -> Option<Chart> {
    let mut lines = src
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with("%%"));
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
    let mut chart = Chart {
        nodes: vec![],
        edges: vec![],
        vertical,
        reversed,
    };
    for line in lines {
        if line.starts_with("subgraph")
            || line == "end"
            || line.starts_with("style")
            || line.starts_with("classDef")
            || line.starts_with("class ")
            || line.starts_with("click")
            || line.starts_with("linkStyle")
        {
            continue;
        }
        for stmt in line.split(';').filter(|s| !s.trim().is_empty()) {
            // split a chain "A --> B -->|x| C" into parts
            let mut rest = stmt.trim().to_string();
            let mut prev: Option<usize> = None;
            loop {
                let found = ARROWS
                    .iter()
                    .filter_map(|a| rest.find(a).map(|i| (i, *a)))
                    .min_by_key(|(i, _)| *i);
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
                if let Some(r) = after.strip_prefix('|')
                    && let Some(e) = r.find('|')
                {
                    label = r[..e].trim().to_string();
                    after = r[e + 1..].trim_start().to_string();
                }
                let from = if left.trim().is_empty() {
                    prev
                } else {
                    parse_node(&left, &mut chart.nodes)
                };
                // the target is everything up to the next arrow
                let next = ARROWS
                    .iter()
                    .filter_map(|a| after.find(a))
                    .min()
                    .unwrap_or(after.len());
                let to = parse_node(&after[..next], &mut chart.nodes);
                if let (Some(f), Some(t)) = (from, to) {
                    chart.edges.push(Edge {
                        from: f,
                        to: t,
                        label,
                        dashed: arrow.contains('.'),
                        thick: arrow.contains('='),
                        arrow: arrow.ends_with('>') || arrow.ends_with('o') || arrow.ends_with('x'),
                    });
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

/// A place or a size on the plane of a chart: x and y.
pub type Vec2 = [f32; 2];

/// Where a node is drawn: the middle of its box and how large the box is.
#[derive(Clone, Copy)]
pub struct Placed {
    pub center: Vec2,
    pub size: Vec2,
}

/// A chart laid out, in the units its labels were measured in. The left upper corner is 0, 0.
pub struct Layout {
    /// the room the chart takes, the margin around it included
    pub size: Vec2,
    /// one per node, in the order of `Chart::nodes`
    pub boxes: Vec<Placed>,
    /// one per edge, in the order of `Chart::edges`: from the rim of the box it leaves to
    /// the rim of the box it reaches, on the straight line between their middles
    pub lines: Vec<[Vec2; 2]>,
}

/// The margin around a chart.
const MARGIN: f32 = 10.0;

/// Where the line from the middle `from` of a box of `size` leaves the box in direction `d`.
fn clip(size: Vec2, from: Vec2, d: Vec2) -> Vec2 {
    let tx = if d[0].abs() > 1e-3 {
        (size[0] / 2.0) / d[0].abs()
    } else {
        f32::MAX
    };
    let ty = if d[1].abs() > 1e-3 {
        (size[1] / 2.0) / d[1].abs()
    } else {
        f32::MAX
    };
    let t = tx.min(ty);
    [from[0] + d[0] * t, from[1] + d[1] * t]
}

/// Lay the chart out in layers: a node stands one layer after the last node that points to
/// it, the layers follow each other in the direction of the chart, and the nodes of a layer
/// stand side by side, centred. `measure` gives the size of a label as the frontend shows it.
pub fn layout(c: &Chart, mut measure: impl FnMut(&str) -> Vec2) -> Layout {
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
    let sizes: Vec<Vec2> = c
        .nodes
        .iter()
        .map(|nd| {
            let [w, h] = measure(&nd.label);
            let s = [w + 28.0, h + 18.0];
            match nd.shape {
                NodeShape::Diamond => [s[0] * 1.35, s[1] * 1.35],
                NodeShape::Circle => [s[0].max(s[1]) + 6.0; 2],
                _ => s,
            }
        })
        .collect();
    let (gap_main, gap_cross) = if c.vertical {
        (60.0, 30.0)
    } else {
        (70.0, 24.0)
    };
    let mut rows: Vec<Vec<usize>> = vec![vec![]; layers];
    for i in 0..n {
        rows[layer[i]].push(i);
    }
    // main-axis extent of each layer and cross-axis extent of each row
    let main = |s: Vec2| if c.vertical { s[1] } else { s[0] };
    let cross = |s: Vec2| if c.vertical { s[0] } else { s[1] };
    let layer_main: Vec<f32> = rows
        .iter()
        .map(|r| r.iter().map(|&i| main(sizes[i])).fold(0.0, f32::max))
        .collect();
    let row_cross: Vec<f32> = rows
        .iter()
        .map(|r| {
            r.iter().map(|&i| cross(sizes[i])).sum::<f32>()
                + gap_cross * (r.len().saturating_sub(1)) as f32
        })
        .collect();
    let total_cross = row_cross.iter().copied().fold(0.0, f32::max);
    let total_main = layer_main.iter().sum::<f32>() + gap_main * (layers - 1) as f32;
    let size = if c.vertical {
        [total_cross, total_main]
    } else {
        [total_main, total_cross]
    }
    .map(|v| v + 2.0 * MARGIN);
    let mut centers = vec![[0.0; 2]; n];
    for (li, row) in rows.iter().enumerate() {
        // what stands before this layer: the layers after it when the chart is reversed
        let lm: f32 = (0..layers)
            .filter(|k| if c.reversed { *k > li } else { *k < li })
            .map(|k| layer_main[k] + gap_main)
            .sum();
        let mut x = (total_cross - row_cross[li]) / 2.0;
        for &i in row {
            let cc = x + cross(sizes[i]) / 2.0;
            let mm = lm + layer_main[li] / 2.0;
            centers[i] = if c.vertical { [cc, mm] } else { [mm, cc] }.map(|v| v + MARGIN);
            x += cross(sizes[i]) + gap_cross;
        }
    }
    let lines = c
        .edges
        .iter()
        .map(|e| {
            let (a, b) = (centers[e.from], centers[e.to]);
            let d = [b[0] - a[0], b[1] - a[1]];
            let len = d[0].hypot(d[1]);
            let dir = if len > 0.0 {
                [d[0] / len, d[1] / len]
            } else {
                d
            };
            [
                clip(sizes[e.from], a, dir),
                clip(sizes[e.to], b, [-dir[0], -dir[1]]),
            ]
        })
        .collect();
    Layout {
        size,
        boxes: centers
            .into_iter()
            .zip(sizes)
            .map(|(center, size)| Placed { center, size })
            .collect(),
        lines,
    }
}

#[cfg(test)]
mod tests {
    use super::{Vec2, layout, parse};

    #[test]
    fn flowchart() {
        let c = super::parse("graph LR\n  A[Start] --> B{Ok?}\n  B -->|yes| C(Done)\n  B -.-> A")
            .unwrap();
        assert_eq!(c.nodes.len(), 3);
        assert_eq!(c.edges.len(), 3);
        assert_eq!(c.nodes[1].label, "Ok?");
        assert_eq!(c.edges[1].label, "yes");
        assert!(super::parse("sequenceDiagram\nA->>B: hi").is_none());
    }

    /// A chart takes `size`, its boxes are `boxes` (the middle and the size of each) and its
    /// lines `lines` (the two ends of each), as far as the root of another machine may differ.
    /// `texts` is what the window measured for each label.
    fn laid_out(
        src: &str,
        texts: &[(&str, Vec2)],
        size: Vec2,
        boxes: &[[Vec2; 2]],
        lines: &[[Vec2; 2]],
    ) {
        let near = |got: Vec2, want: Vec2, what: &str| {
            assert!(
                (got[0] - want[0]).abs() < 1e-3 && (got[1] - want[1]).abs() < 1e-3,
                "{what}: {got:?}, not {want:?}"
            )
        };
        let l = layout(&parse(src).unwrap(), |label| {
            texts.iter().find(|(t, _)| *t == label).unwrap().1
        });
        near(l.size, size, "size");
        assert_eq!((l.boxes.len(), l.lines.len()), (boxes.len(), lines.len()));
        for (i, (b, [center, size])) in l.boxes.iter().zip(boxes).enumerate() {
            near(b.center, *center, &format!("middle of box {i}"));
            near(b.size, *size, &format!("size of box {i}"));
        }
        for (i, (line, ends)) in l.lines.iter().zip(lines).enumerate() {
            near(line[0], ends[0], &format!("start of line {i}"));
            near(line[1], ends[1], &format!("end of line {i}"));
        }
    }

    /// The numbers are those of the window as it drew a chart before its layout came here:
    /// the same charts, the same sizes of the labels, the same places.
    #[test]
    fn charts_are_laid_out_as_the_window_did() {
        // left to right, every outline but the flag, labels on arrows
        laid_out(
            "graph LR\n  A[Idea] --> B{Worth it?}\n  B -->|yes| C(Draft)\n  B -.->|no| D[Archive]\n  C --> E((Done))",
            &[
                ("Idea", [26.4375, 16.0]),
                ("Worth it?", [56.75, 16.0]),
                ("Draft", [32.875, 16.0]),
                ("Archive", [46.3125, 16.0]),
                ("Done", [33.625, 16.0]),
            ],
            [540.7875, 112.0],
            &[
                [[37.21875, 56.0], [54.4375, 34.0]],
                [[191.64374, 56.0], [114.4125, 45.9]],
                [[356.0063, 27.0], [60.875, 34.0]],
                [[356.0063, 85.0], [74.3125, 34.0]],
                [[496.97504, 56.0], [67.625, 67.625]],
            ],
            &[
                [[64.4375, 56.0], [134.4375, 56.0]],
                [[248.84998, 45.906578], [325.5688, 32.37037]],
                [[248.84998, 66.09342], [318.85004, 78.44418]],
                [[386.4438, 33.26158], [463.16254, 49.044113]],
            ],
        );
        // top down, a label that wraps, a flag, an arrow back to the start and one from a box to itself
        laid_out(
            "flowchart TD\n  A[Start] --> B{Is it a long question that wraps over more than one line of the box?}\n  B -->|yes| C(Done)\n  B -->|no| D>Flag]\n  D ==> A\n  C --> C",
            &[
                ("Start", [30.4375, 16.0]),
                (
                    "Is it a long question that wraps over more than one line of the box?",
                    [167.1875, 48.0],
                ),
                ("Done", [33.625, 16.0]),
                ("Flag", [26.0, 16.0]),
            ],
            [283.50314, 357.1],
            &[
                [[141.75159, 330.1], [58.4375, 34.0]],
                [[141.75159, 114.55], [263.50314, 89.1]],
                [[99.75159, 236.1], [61.625, 34.0]],
                [[187.56409, 236.1], [54.0, 34.0]],
            ],
            &[
                [[141.75159, 313.1], [141.75159, 159.1]],
                [[126.35791, 159.1], [105.6257, 219.1]],
                [[158.5426, 159.1], [181.15674, 219.1]],
                [[179.27887, 253.1], [150.03683, 313.1]],
                [[99.75159, 236.1], [99.75159, 236.1]],
            ],
        );
        // bottom up, subgraphs (their frames are not read), a box without arrows
        laid_out(
            "graph BT\n  subgraph one\n  a --> b\n  a --> c\n  end\n  subgraph two\n  c --> d((End))\n  b --> d\n  end\n  x[Alone]",
            &[
                ("a", [7.125, 16.0]),
                ("b", [8.15625, 16.0]),
                ("c", [6.4375, 16.0]),
                ("End", [23.90625, 16.0]),
                ("Alone", [36.34375, 16.0]),
            ],
            [149.46875, 265.90625],
            &[
                [[27.5625, 238.90625], [35.125, 34.0]],
                [[42.515625, 144.90625], [36.15625, 34.0]],
                [[107.8125, 144.90625], [34.4375, 34.0]],
                [[74.734375, 38.953125], [57.90625, 57.90625]],
                [[107.296875, 238.90625], [64.34375, 34.0]],
            ],
            &[
                [[30.266785, 221.90625], [39.81134, 161.90625]],
                [[42.075806, 221.90625], [93.299194, 161.90625]],
                [[102.50519, 127.90625], [83.77341, 67.90625]],
                [[47.68506, 127.90625], [65.930176, 67.90625]],
            ],
        );
        // right to left, a cycle, a chain, arrows of every kind
        laid_out(
            "graph RL\n  A --> B --> C --> A\n  B --- D([Stadium]); D --o E; E --x A",
            &[
                ("A", [8.96875, 16.0]),
                ("B", [8.8125, 16.0]),
                ("C", [8.53125, 16.0]),
                ("Stadium", [51.3125, 16.0]),
                ("E", [7.78125, 16.0]),
            ],
            [488.875, 112.0],
            &[
                [[28.484375, 56.0], [36.96875, 34.0]],
                [[390.46875, 56.0], [36.8125, 34.0]],
                [[262.40625, 27.0], [36.53125, 34.0]],
                [[262.40625, 85.0], [79.3125, 34.0]],
                [[134.85938, 56.0], [35.78125, 34.0]],
            ],
            &[
                [[46.96875, 56.0], [372.0625, 56.0]],
                [[372.0625, 51.83187], [280.67188, 31.136286]],
                [[244.14063, 29.264444], [46.96875, 53.708435]],
                [[372.0625, 60.16813], [302.0625, 76.01977]],
                [[222.75, 75.98346], [152.75, 60.067745]],
                [[116.96875, 56.0], [46.96875, 56.0]],
            ],
        );
        // a wide layer, a long label, a cycle through all layers
        laid_out(
            "flowchart TB\n  A[One] --> B[Two]\n  A --> C[Three]\n  A --> D[A label that is rather long, long enough to be wrapped at the width a box may have]\n  B --> E\n  C --> E\n  D --> E\n  E -.-> A",
            &[
                ("One", [26.46875, 16.0]),
                ("Two", [25.71875, 16.0]),
                ("Three", [36.21875, 16.0]),
                (
                    "A label that is rather long, long enough to be wrapped at the width a box may have",
                    [176.1875, 48.0],
                ),
                ("E", [7.78125, 16.0]),
            ],
            [402.125, 394.0],
            &[
                [[201.0625, 241.0], [54.46875, 34.0]],
                [[36.859375, 351.0], [53.71875, 34.0]],
                [[125.828125, 351.0], [64.21875, 34.0]],
                [[290.03125, 351.0], [204.1875, 66.0]],
                [[201.0625, 147.0], [35.78125, 34.0]],
            ],
            &[
                [[175.68567, 258.0], [62.236206, 334.0]],
                [[189.43536, 258.0], [137.45526, 334.0]],
                [[214.8122, 258.0], [263.34064, 318.0]],
                [[50.54297, 334.0], [187.3789, 164.0]],
                [[132.09766, 334.0], [194.79297, 164.0]],
                [[275.63922, 318.0], [208.47656, 164.0]],
                [[201.0625, 164.0], [201.0625, 224.0]],
            ],
        );
        // one box
        laid_out(
            "graph LR\n  Single",
            &[("Single", [37.78125, 16.0])],
            [85.78125, 54.0],
            &[[[42.890625, 27.0], [65.78125, 34.0]]],
            &[],
        );
    }
}
