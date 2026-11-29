//! Mermaid flowcharts (`graph`/`flowchart` TD, TB, BT, LR, RL), read into nodes and edges.
//! Other diagram types are not read.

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

/// Read a `graph`/`flowchart` diagram. `None` for other diagram types and for one without nodes.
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
