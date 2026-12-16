//! Mermaid flowcharts for Swift (`notes_core::mermaid`): the chart as it was read, and
//! where its boxes and lines go. The core lays a chart out from the sizes of its labels,
//! which only the app can measure: it asks for the chart (`mermaid_chart`), measures the
//! label of each node as it draws it, and hands the sizes back (`mermaid_layout`). Two
//! plain functions of what they are handed: nothing calls back into Swift, and nothing
//! asks the core's thread.
use crate::canvas::Point;
use notes_core::mermaid::{self, NodeShape};

/// The outline of a node.
#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum MermaidShape {
    Rect,
    Round,
    Diamond,
    Circle,
    Flag,
}

/// A node of a flowchart: the text shown in it, its outline.
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct MermaidNode {
    pub label: String,
    pub shape: MermaidShape,
}

/// A link between two nodes, by their places in `MermaidChart::nodes`, as its arrow is
/// written.
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct MermaidEdge {
    pub from: u32,
    pub to: u32,
    pub label: String,
    pub dashed: bool,
    pub thick: bool,
    pub arrow: bool,
}

/// A flowchart as it was read.
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct MermaidChart {
    pub nodes: Vec<MermaidNode>,
    pub edges: Vec<MermaidEdge>,
}

/// The size of a label, as the app shows it.
#[derive(uniffi::Record, Clone, Copy, Debug, PartialEq)]
pub struct Size {
    pub width: f32,
    pub height: f32,
}

/// Where a node is drawn: the middle of its box and how large the box is.
#[derive(uniffi::Record, Clone, Copy, Debug, PartialEq)]
pub struct MermaidBox {
    pub center: Point,
    pub size: Size,
}

/// The line of an edge: from the rim of the box it leaves to the rim of the box it reaches.
#[derive(uniffi::Record, Clone, Copy, Debug, PartialEq)]
pub struct MermaidLine {
    pub from: Point,
    pub to: Point,
}

/// A chart laid out, in the units its labels were measured in. The left upper corner is 0, 0.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct MermaidLayout {
    /// the room the chart takes, the margin around it included
    pub size: Size,
    /// one per node, in the order of `MermaidChart::nodes`
    pub boxes: Vec<MermaidBox>,
    /// one per edge, in the order of `MermaidChart::edges`
    pub lines: Vec<MermaidLine>,
}

/// The flowchart `source` is (the text of a ```` ```mermaid ```` block); none for another
/// kind of diagram, which is shown as its source.
#[uniffi::export]
pub fn mermaid_chart(source: String) -> Option<MermaidChart> {
    let chart = mermaid::parse(&source)?;
    let shape = |s: NodeShape| match s {
        NodeShape::Rect => MermaidShape::Rect,
        NodeShape::Round => MermaidShape::Round,
        NodeShape::Diamond => MermaidShape::Diamond,
        NodeShape::Circle => MermaidShape::Circle,
        NodeShape::Flag => MermaidShape::Flag,
    };
    Some(MermaidChart {
        nodes: chart
            .nodes
            .iter()
            .map(|n| MermaidNode {
                label: n.label.clone(),
                shape: shape(n.shape),
            })
            .collect(),
        edges: chart
            .edges
            .iter()
            .map(|e| MermaidEdge {
                from: e.from as u32,
                to: e.to as u32,
                label: e.label.clone(),
                dashed: e.dashed,
                thick: e.thick,
                arrow: e.arrow,
            })
            .collect(),
    })
}

/// The flowchart `source` laid out, where the label of each node takes the room `sizes`
/// says, in the order of `MermaidChart::nodes` (a node without one, or with one that is no
/// size, takes none).
#[uniffi::export]
pub fn mermaid_layout(source: String, sizes: Vec<Size>) -> Option<MermaidLayout> {
    let chart = mermaid::parse(&source)?;
    // (the core asks for each node once, in their order)
    let mut measured = sizes.into_iter();
    let side = |v: f32| if v.is_finite() { v.max(0.0) } else { 0.0 };
    let l = mermaid::layout(&chart, |_| {
        measured
            .next()
            .map_or([0.0; 2], |s| [side(s.width), side(s.height)])
    });
    let size = |[width, height]: [f32; 2]| Size { width, height };
    Some(MermaidLayout {
        size: size(l.size),
        boxes: l
            .boxes
            .iter()
            .map(|b| MermaidBox {
                center: b.center.into(),
                size: size(b.size),
            })
            .collect(),
        lines: l
            .lines
            .iter()
            .map(|[from, to]| MermaidLine {
                from: (*from).into(),
                to: (*to).into(),
            })
            .collect(),
    })
}
