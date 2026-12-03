//! Canvas documents: cards on an infinite board, stored as JSON Canvas (`.canvas`). What is
//! read and not changed is written back as it was read.
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::path::Path;

/// A canvas: its cards and the arrows between them, and whatever else the file holds.
#[derive(Serialize, Deserialize, Clone, Default)]
pub struct Doc {
    #[serde(default)]
    pub nodes: Vec<Node>,
    #[serde(default)]
    pub edges: Vec<Edge>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A card on the board. What JSON Canvas has and the app does not know is kept in `extra`.
#[derive(Deserialize, Clone)]
pub struct Node {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub file: Option<String>,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
    /// x, y, width and height as the file spells them (see `Doc::parse`): drawing works with
    /// less precision, and a card that was not moved or resized is saved as it was read
    #[serde(skip)]
    pub disk: Spelled,
}

/// The numbers of a card as its file spells them, for `Node::disk`: only this module reads
/// or sets them. (A field of its own type so that a frontend can write `Node { .., ..Node::new(..) }`.)
#[derive(Clone, Default)]
pub struct Spelled([Option<serde_json::Number>; 4]);

impl Serialize for Node {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let mut m = s.serialize_map(None)?;
        m.serialize_entry("id", &self.id)?;
        m.serialize_entry("type", &self.kind)?;
        for (i, (key, v)) in [("x", self.x), ("y", self.y), ("width", self.width), ("height", self.height)].into_iter().enumerate() {
            match self.disk.0[i].as_ref().filter(|n| n.as_f64().map(|f| f as f32) == Some(v)) {
                Some(n) => m.serialize_entry(key, n)?,
                None => m.serialize_entry(key, &(v.round() as i64))?, // set here: whole numbers
            }
        }
        for (key, v) in [("text", &self.text), ("file", &self.file), ("url", &self.url), ("label", &self.label), ("color", &self.color)] {
            if let Some(v) = v {
                m.serialize_entry(key, v)?;
            }
        }
        for (key, v) in &self.extra {
            m.serialize_entry(key, v)?;
        }
        m.end()
    }
}

impl Doc {
    /// Read a canvas. `None` for what is no canvas.
    pub fn parse(text: &str) -> Option<Doc> {
        let raw: Value = serde_json::from_str(text).ok()?;
        let mut doc: Doc = serde_json::from_value(raw.clone()).ok()?;
        for (n, r) in doc.nodes.iter_mut().zip(raw["nodes"].as_array().into_iter().flatten()) {
            n.disk = Spelled(["x", "y", "width", "height"].map(|k| r[k].as_number().cloned()));
        }
        Some(doc)
    }
}

/// An arrow from one card to another.
#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Edge {
    pub id: String,
    pub from_node: String,
    pub to_node: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_side: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to_side: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A new id for a card or an arrow, unique in practice.
pub fn new_id() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos() as u64;
    format!("{:016x}", t ^ (N.fetch_add(1, Ordering::Relaxed) << 48))
}

impl Node {
    /// A new card of `kind` at `pos` (x, y) of `size` (width, height), with nothing in it.
    pub fn new(kind: &str, pos: impl Into<[f32; 2]>, size: impl Into<[f32; 2]>) -> Self {
        let ([x, y], [width, height]) = (pos.into(), size.into());
        Node { id: new_id(), kind: kind.into(), x, y, width, height, text: None, file: None, url: None, label: None, color: None, extra: Map::new(), disk: Default::default() }
    }
}

/// Cards by id, for one drawing pass. Of cards sharing an id the first one counts.
pub fn by_id(nodes: &[Node]) -> std::collections::HashMap<&str, &Node> {
    let mut m = std::collections::HashMap::with_capacity(nodes.len());
    for n in nodes {
        #[cfg(any(test, feature = "test-hooks"))]
        crate::test_hooks::NODE_VISITS.with(|c| c.set(c.get() + 1));
        m.entry(n.id.as_str()).or_insert(n);
    }
    m
}

/// The document of a canvas file: an empty file is a new canvas, `None` is one that does not parse.
pub fn canvas_doc(text: &str) -> Option<Doc> {
    if text.trim().is_empty() { Some(Default::default()) } else { Doc::parse(text) }
}

/// The cards of `doc`, the canvas that was at `was` before, follow files that moved, or a
/// note that was merged into another one (`relink`): the file cards of those files, and the
/// links in the Markdown of the text cards, written as the links of a note at `was` are
/// (`Relink::text`). Nothing else of the canvas. True when one changed.
pub(crate) fn recard(doc: &mut Doc, was: &Path, relink: &crate::vault::Relink<'_>) -> bool {
    let mut changed = false;
    for n in &mut doc.nodes {
        if let Some(to) = n.file.as_deref().and_then(|f| relink.moved(Path::new(f))) {
            n.file = Some(crate::paths::rel_str(&to));
            changed = true;
        }
        if n.kind == "text" && let Some(text) = n.text.as_deref().and_then(|t| relink.text(was, t)) {
            n.text = Some(text);
            changed = true;
        }
    }
    changed
}

/// Whether `text` is a canvas or a base the app can show and write back. What is not is left
/// alone: saving the empty stand-in would replace it.
pub fn file_reads(rel: &Path, text: &str) -> bool {
    // (a script is text, whatever it says)
    if crate::script::is_script(rel) {
        return true;
    }
    if rel.extension().is_some_and(|x| x.eq_ignore_ascii_case("canvas")) { canvas_doc(text).is_some() } else { crate::bases::Base::parse(text).error.is_none() }
}

/// An arrow of an outline: the names of the cards it goes from and to, its label.
pub type Arrow = (String, String, Option<String>);

/// What a card is, for an outline of the canvas.
#[derive(Clone, Debug, PartialEq)]
pub enum Card {
    /// a group: its label (the cards inside it follow, one deeper)
    Group(String),
    /// a text card: its Markdown
    Text(String),
    /// a file card: the file's path in the vault as the card names it, and its `#subpath`
    /// (empty where it has none). The two are kept apart: a `#` can stand in a file's name
    File { file: String, subpath: String },
    /// a web card: its address
    Link(String),
    /// a kind of card the app does not know
    Other(String),
}

/// A card of the outline, and how deep in groups it is.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub depth: usize,
    pub card: Card,
}

/// How an outline names a card: a group by its label, a text card by its first line, a file
/// card by its file's name, a web card by its address.
pub fn card_name(n: &Node) -> String {
    let short = |s: &str| {
        let s = s.trim();
        if s.chars().count() > 40 { s.chars().take(39).collect::<String>() + "…" } else { s.to_string() }
    };
    match n.kind.as_str() {
        "group" => short(n.label.as_deref().unwrap_or("Group")),
        "text" => short(n.text.as_deref().unwrap_or("").lines().map(|l| l.trim_start_matches('#').trim()).find(|l| !l.is_empty()).unwrap_or("")),
        "file" => n.file.as_deref().map(|f| Path::new(f).file_stem().unwrap_or_default().to_string_lossy().into_owned()).unwrap_or_default(),
        "link" => short(n.url.as_deref().unwrap_or("")),
        k => k.to_string(),
    }
}

/// The group each card lies in: the smallest one that is around it whole (of two groups of
/// the same place, the first is the outer one). And how many times a card was held against
/// a group for it: none on a board without groups.
// ponytail: every card against every group; a grid over the groups if boards of thousands of groups come
fn parents(nodes: &[Node]) -> (Vec<Option<usize>>, usize) {
    let inside = |a: &Node, g: &Node| a.x >= g.x && a.y >= g.y && a.x + a.width <= g.x + g.width && a.y + a.height <= g.y + g.height;
    let groups: Vec<usize> = (0..nodes.len()).filter(|&j| nodes[j].kind == "group").collect();
    let mut checks = 0;
    let parent = nodes
        .iter()
        .enumerate()
        .map(|(i, n)| {
            checks += groups.len();
            let around = groups.iter().copied().filter(|&j| j != i && inside(n, &nodes[j]) && !(inside(&nodes[j], n) && j > i));
            around.min_by(|&a, &b| (nodes[a].width * nodes[a].height).total_cmp(&(nodes[b].width * nodes[b].height)))
        })
        .collect();
    (parent, checks)
}

/// The canvas as an outline, for a frontend that cannot draw it (the terminal): its cards in
/// reading order, top to bottom and then left to right, each group followed by the cards
/// inside it (the smallest group a card lies in whole is its own), then its arrows as
/// (from, to, label), the cards named as `card_name` names them.
pub fn outline(doc: &Doc) -> (Vec<Entry>, Vec<Arrow>) {
    let (parent, _) = parents(&doc.nodes);
    let mut order: Vec<usize> = (0..doc.nodes.len()).collect();
    order.sort_by(|&a, &b| {
        let (a, b) = (&doc.nodes[a], &doc.nodes[b]);
        a.y.total_cmp(&b.y).then(a.x.total_cmp(&b.x))
    });
    // the cards of each group (and of none), in reading order: each is walked once
    let mut inner: HashMap<Option<usize>, Vec<usize>> = HashMap::new();
    for &i in &order {
        inner.entry(parent[i]).or_default().push(i);
    }
    let mut out = vec![];
    fn walk(doc: &Doc, inner: &HashMap<Option<usize>, Vec<usize>>, of: Option<usize>, depth: usize, seen: &mut Vec<bool>, out: &mut Vec<Entry>) {
        for &i in inner.get(&of).map_or(&[][..], |v| v) {
            if seen[i] {
                continue;
            }
            seen[i] = true;
            let n = &doc.nodes[i];
            let card = match n.kind.as_str() {
                "group" => Card::Group(card_name(n)),
                "text" => Card::Text(n.text.clone().unwrap_or_default()),
                "file" => Card::File { file: n.file.clone().unwrap_or_default(), subpath: n.extra.get("subpath").and_then(|v| v.as_str()).unwrap_or_default().to_string() },
                "link" => Card::Link(n.url.clone().unwrap_or_default()),
                k => Card::Other(k.to_string()),
            };
            out.push(Entry { depth, card });
            if n.kind == "group" {
                walk(doc, inner, Some(i), depth + 1, seen, out);
            }
        }
    }
    let mut seen = vec![false; doc.nodes.len()];
    walk(doc, &inner, None, 0, &mut seen, &mut out);
    let names = by_id(&doc.nodes);
    let name = |id: &str| names.get(id).map_or_else(|| id.to_string(), |n| card_name(n));
    let edges = doc.edges.iter().map(|e| (name(&e.from_node), name(&e.to_node), e.label.clone().filter(|l| !l.trim().is_empty()))).collect();
    (out, edges)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn roundtrip_keeps_unknown_fields() {
        let src = r#"{"nodes":[{"id":"a","type":"text","x":1,"y":2,"width":3,"height":4,"text":"hi","styleAttributes":{}}],"edges":[{"id":"e","fromNode":"a","toNode":"a","toEnd":"arrow"}]}"#;
        let d: Doc = serde_json::from_str(src).unwrap();
        let back = serde_json::to_string(&d).unwrap();
        assert!(back.contains("\"x\":1") && back.contains("styleAttributes") && back.contains("toEnd") && back.contains("fromNode"));
    }

    /// A board without groups holds no card against a group, however many cards it has, and
    /// reads them top to bottom and left to right; one group costs one look a card.
    #[test]
    fn a_flat_board_looks_for_no_groups() {
        let card = |i: usize| {
            // (each at a place of its own, the list of them not in reading order)
            let at = (i * 7) % 2000;
            let mut n = Node::new("text", [(at % 40) as f32 * 100.0, (at / 40) as f32 * 100.0], [80.0, 80.0]);
            n.text = Some(i.to_string());
            n
        };
        let mut doc = Doc { nodes: (0..2000).map(card).collect(), edges: vec![], extra: Map::new() };
        assert_eq!(parents(&doc.nodes), (vec![None; 2000], 0));
        let (cards, _) = outline(&doc);
        let mut order: Vec<usize> = (0..2000).collect();
        order.sort_by_key(|&i| (i * 7) % 2000);
        assert_eq!(cards, order.iter().map(|i| Entry { depth: 0, card: Card::Text(i.to_string()) }).collect::<Vec<_>>());
        doc.nodes.push(Node::new("group", [0.0, 0.0], [85.0, 85.0]));
        let (parent, checks) = parents(&doc.nodes);
        assert_eq!((checks, parent[0], parent[1], parent[2000]), (2001, Some(2000), None, None));
        assert_eq!(outline(&doc).0[..3], [Entry { depth: 0, card: Card::Group("Group".into()) }, Entry { depth: 1, card: Card::Text("0".into()) }, Entry { depth: 0, card: Card::Text("1143".into()) }]);
    }

    /// The outline: groups over the cards inside them (the smallest group counts), the rest
    /// top to bottom and left to right, the arrows by the names of their cards.
    #[test]
    fn an_outline_reads_top_down_with_groups_over_their_cards() {
        let node = |id: &str, kind: &str, x: f32, y: f32, w: f32, h: f32, f: &dyn Fn(&mut Node)| {
            let mut n = Node::new(kind, [x, y], [w, h]);
            n.id = id.into();
            f(&mut n);
            n
        };
        let doc = Doc {
            nodes: vec![
                node("t2", "text", 300.0, 0.0, 100.0, 50.0, &|n| n.text = Some("Right".into())),
                node("t1", "text", 0.0, 0.0, 100.0, 50.0, &|n| n.text = Some("# Left\nmore".into())),
                node("g", "group", 0.0, 100.0, 500.0, 400.0, &|n| n.label = Some("Plans".into())),
                node("f", "file", 20.0, 300.0, 100.0, 50.0, &|n| n.file = Some("Projects/Plan.md".into())),
                node("inner", "group", 10.0, 150.0, 300.0, 100.0, &|n| n.label = Some("Soon".into())),
                node("u", "link", 20.0, 160.0, 100.0, 50.0, &|n| n.url = Some("https://example.org".into())),
                node("x", "widget", 900.0, 900.0, 10.0, 10.0, &|_| {}),
            ],
            edges: serde_json::from_str(r#"[{"id":"e1","fromNode":"t1","toNode":"f","label":"leads to"},{"id":"e2","fromNode":"u","toNode":"gone"}]"#).unwrap(),
            extra: Map::new(),
        };
        let (cards, edges) = outline(&doc);
        let e = |depth, card| Entry { depth, card };
        assert_eq!(cards, [
            e(0, Card::Text("# Left\nmore".into())),
            e(0, Card::Text("Right".into())),
            e(0, Card::Group("Plans".into())),
            e(1, Card::Group("Soon".into())),
            e(2, Card::Link("https://example.org".into())),
            e(1, Card::File { file: "Projects/Plan.md".into(), subpath: String::new() }),
            e(0, Card::Other("widget".into())),
        ]);
        assert_eq!(edges, [("Left".to_string(), "Plan".to_string(), Some("leads to".to_string())), ("https://example.org".to_string(), "gone".to_string(), None)]);
        assert_eq!(outline(&Doc::default()), (vec![], vec![]));
    }
}
