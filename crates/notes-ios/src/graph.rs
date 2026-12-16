//! The graph of the notes as flat data for Swift (`notes_core::graph`): one dot per note,
//! where it stands, the links between them. The graph is kept on the core's thread from one
//! call to the next: its dots stay where they stand while notes come, go and are renamed.
use crate::canvas::Point;
use crate::thread::Host;
use notes_core::graph::Graph as CoreGraph;
use notes_core::paths::rel_str;

/// A dot of the graph: a note.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct GraphNode {
    pub rel: String,
    pub name: String,
    /// where it stands; the middle of the graph is 0, 0
    pub at: Point,
    /// how many links it has: a dot with more is drawn larger
    pub links: u32,
    /// how large its dot is drawn where nothing is zoomed: its radius
    pub radius: f32,
}

/// A link between two notes, by their places in `Graph::nodes`.
#[derive(uniffi::Record, Clone, Copy, Debug, PartialEq, Eq)]
pub struct GraphEdge {
    pub from: u32,
    pub to: u32,
}

/// The graph of the notes of the open vault.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct Graph {
    pub nodes: Vec<GraphNode>,
    pub edges: Vec<GraphEdge>,
    /// nothing moves any more: no further step is needed until the notes or their links change
    pub settled: bool,
    /// the note the tab shown before the graph showed, as its place in `nodes`
    pub current: Option<u32>,
}

/// The most steps one call makes: a call is short.
const MOST_STEPS: u32 = 64;

/// The graph after `steps` more steps of its forces (0: as it stands), made anew where
/// the notes or their links changed since it was last asked for.
pub(crate) fn step(host: &mut Host, steps: u32) -> Graph {
    let vault = &host.core.vault;
    let was = host.graph.take();
    let graph = host.graph.insert(CoreGraph::of(vault, was));
    for _ in 0..steps.min(MOST_STEPS) {
        if !graph.step() {
            break;
        }
    }
    let nodes = vault
        .notes()
        .iter()
        .zip(&graph.pos)
        .zip(&graph.deg)
        .enumerate()
        .map(|(i, ((note, at), links))| GraphNode {
            rel: rel_str(&note.rel),
            name: note.name.clone(),
            at: (*at).into(),
            links: *links as u32,
            radius: graph.radius(i),
        })
        .collect();
    // (the graph is a tab of its own: the note looked at is the one of the place before it)
    let ws = &host.core.ws;
    let current = ws
        .current()
        .or_else(|| {
            ws.hist_pos
                .checked_sub(1)
                .and_then(|i| ws.hist.get(i))
                .and_then(|tab| tab.file().cloned())
        })
        .and_then(|rel| vault.note_at(&rel))
        .map(|i| i as u32);
    Graph {
        nodes,
        edges: graph
            .edges
            .iter()
            .map(|(from, to)| GraphEdge {
                from: *from,
                to: *to,
            })
            .collect(),
        settled: graph.settled,
        current,
    }
}
