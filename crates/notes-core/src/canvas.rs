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
        for (i, (key, v)) in [
            ("x", self.x),
            ("y", self.y),
            ("width", self.width),
            ("height", self.height),
        ]
        .into_iter()
        .enumerate()
        {
            match self.disk.0[i]
                .as_ref()
                .filter(|n| n.as_f64().map(|f| f as f32) == Some(v))
            {
                Some(n) => m.serialize_entry(key, n)?,
                None => m.serialize_entry(key, &(v.round() as i64))?, // set here: whole numbers
            }
        }
        for (key, v) in [
            ("text", &self.text),
            ("file", &self.file),
            ("url", &self.url),
            ("label", &self.label),
            ("color", &self.color),
        ] {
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
        for (n, r) in doc
            .nodes
            .iter_mut()
            .zip(raw["nodes"].as_array().into_iter().flatten())
        {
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
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos() as u64;
    format!("{:016x}", t ^ (N.fetch_add(1, Ordering::Relaxed) << 48))
}

impl Node {
    /// A new card of `kind` at `pos` (x, y) of `size` (width, height), with nothing in it.
    pub fn new(kind: &str, pos: impl Into<[f32; 2]>, size: impl Into<[f32; 2]>) -> Self {
        let ([x, y], [width, height]) = (pos.into(), size.into());
        Node {
            id: new_id(),
            kind: kind.into(),
            x,
            y,
            width,
            height,
            text: None,
            file: None,
            url: None,
            label: None,
            color: None,
            extra: Map::new(),
            disk: Default::default(),
        }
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
    if text.trim().is_empty() {
        Some(Default::default())
    } else {
        Doc::parse(text)
    }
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
        if n.kind == "text"
            && let Some(text) = n.text.as_deref().and_then(|t| relink.text(was, t))
        {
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
    if rel
        .extension()
        .is_some_and(|x| x.eq_ignore_ascii_case("canvas"))
    {
        canvas_doc(text).is_some()
    } else {
        crate::bases::Base::parse(text).error.is_none()
    }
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
        if s.chars().count() > 40 {
            s.chars().take(39).collect::<String>() + "…"
        } else {
            s.to_string()
        }
    };
    match n.kind.as_str() {
        "group" => short(n.label.as_deref().unwrap_or("Group")),
        "text" => short(
            n.text
                .as_deref()
                .unwrap_or("")
                .lines()
                .map(|l| l.trim_start_matches('#').trim())
                .find(|l| !l.is_empty())
                .unwrap_or(""),
        ),
        "file" => n
            .file
            .as_deref()
            .map(|f| {
                Path::new(f)
                    .file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned()
            })
            .unwrap_or_default(),
        "link" => short(n.url.as_deref().unwrap_or("")),
        k => k.to_string(),
    }
}

/// The group each card lies in: the smallest one that is around it whole (of two groups of
/// the same place, the first is the outer one). And how many times a card was held against
/// a group for it: none on a board without groups.
// ponytail: every card against every group; a grid over the groups if boards of thousands of groups come
fn parents(nodes: &[Node]) -> (Vec<Option<usize>>, usize) {
    let inside = |a: &Node, g: &Node| {
        a.x >= g.x
            && a.y >= g.y
            && a.x + a.width <= g.x + g.width
            && a.y + a.height <= g.y + g.height
    };
    let groups: Vec<usize> = (0..nodes.len())
        .filter(|&j| nodes[j].kind == "group")
        .collect();
    let mut checks = 0;
    let parent = nodes
        .iter()
        .enumerate()
        .map(|(i, n)| {
            checks += groups.len();
            let around = groups
                .iter()
                .copied()
                .filter(|&j| j != i && inside(n, &nodes[j]) && !(inside(&nodes[j], n) && j > i));
            around.min_by(|&a, &b| {
                (nodes[a].width * nodes[a].height).total_cmp(&(nodes[b].width * nodes[b].height))
            })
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
    fn walk(
        doc: &Doc,
        inner: &HashMap<Option<usize>, Vec<usize>>,
        of: Option<usize>,
        depth: usize,
        seen: &mut Vec<bool>,
        out: &mut Vec<Entry>,
    ) {
        for &i in inner.get(&of).map_or(&[][..], |v| v) {
            if seen[i] {
                continue;
            }
            seen[i] = true;
            let n = &doc.nodes[i];
            let card = match n.kind.as_str() {
                "group" => Card::Group(card_name(n)),
                "text" => Card::Text(n.text.clone().unwrap_or_default()),
                "file" => Card::File {
                    file: n.file.clone().unwrap_or_default(),
                    subpath: n
                        .extra
                        .get("subpath")
                        .and_then(|v| v.as_str())
                        .unwrap_or_default()
                        .to_string(),
                },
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
    let name = |id: &str| {
        names
            .get(id)
            .map_or_else(|| id.to_string(), |n| card_name(n))
    };
    let edges = doc
        .edges
        .iter()
        .map(|e| {
            (
                name(&e.from_node),
                name(&e.to_node),
                e.label.clone().filter(|l| !l.trim().is_empty()),
            )
        })
        .collect();
    (out, edges)
}

/// A rectangle by two of its corners, on the board or wherever a frontend has the cards.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub min: [f32; 2],
    pub max: [f32; 2],
}

impl Rect {
    pub fn width(self) -> f32 {
        self.max[0] - self.min[0]
    }
    pub fn height(self) -> f32 {
        self.max[1] - self.min[1]
    }
    pub fn center(self) -> [f32; 2] {
        [
            (self.min[0] + self.max[0]) / 2.0,
            (self.min[1] + self.max[1]) / 2.0,
        ]
    }
    /// Whether `p` is in it, its edges included.
    pub fn contains(self, p: [f32; 2]) -> bool {
        (0..2).all(|i| self.min[i] <= p[i] && p[i] <= self.max[i])
    }
    /// The smallest rectangle around both.
    pub fn union(self, o: Rect) -> Rect {
        Rect {
            min: [self.min[0].min(o.min[0]), self.min[1].min(o.min[1])],
            max: [self.max[0].max(o.max[0]), self.max[1].max(o.max[1])],
        }
    }
    /// It at `zoom`, seen from the origin.
    fn scaled(self, zoom: f32) -> Rect {
        Rect {
            min: self.min.map(|v| v * zoom),
            max: self.max.map(|v| v * zoom),
        }
    }
}

impl Node {
    /// Where the card is on the board.
    pub fn rect(&self) -> Rect {
        Rect {
            min: [self.x, self.y],
            max: [self.x + self.width, self.y + self.height],
        }
    }
}

/// The color a card or arrow names, as red, green and blue: a preset `1`–`6` or `#rrggbb`.
/// `None` for anything else, so the caller draws what it draws without a color.
pub fn named_color(c: Option<&str>) -> Option<[u8; 3]> {
    Some(match c? {
        "1" => [0xe9, 0x31, 0x47],
        "2" => [0xec, 0x75, 0x00],
        "3" => [0xe0, 0xac, 0x00],
        "4" => [0x08, 0xb9, 0x4e],
        "5" => [0x00, 0xbf, 0xbc],
        "6" => [0x78, 0x52, 0xee],
        h => {
            // six ASCII hex digits: only then is slicing by byte safe and every pair a number
            let h = h
                .strip_prefix('#')
                .filter(|h| h.len() == 6 && h.bytes().all(|b| b.is_ascii_hexdigit()))?;
            [0, 2, 4].map(|i| u8::from_str_radix(&h[i..i + 2], 16).unwrap_or_default())
        }
    })
}

/// The sides of a card an arrow can leave from or arrive at, as JSON Canvas names them.
pub const SIDES: [&str; 4] = ["top", "right", "bottom", "left"];

/// The middle of the `side` of `r`. A side that is none of `SIDES` counts as the right one.
pub fn side_pt(r: Rect, side: &str) -> [f32; 2] {
    let [cx, cy] = r.center();
    match side {
        "top" => [cx, r.min[1]],
        "bottom" => [cx, r.max[1]],
        "left" => [r.min[0], cy],
        _ => [r.max[0], cy],
    }
}

/// The direction away from a card at its `side`.
pub fn normal(side: &str) -> [f32; 2] {
    match side {
        "top" => [0.0, -1.0],
        "bottom" => [0.0, 1.0],
        "left" => [-1.0, 0.0],
        _ => [1.0, 0.0],
    }
}

/// The sides an arrow from `a` to `b` takes where it names none: the ones facing each other.
pub fn auto_sides(a: Rect, b: Rect) -> (&'static str, &'static str) {
    let (a, b) = (a.center(), b.center());
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    if dx.abs() > dy.abs() {
        if dx > 0.0 {
            ("right", "left")
        } else {
            ("left", "right")
        }
    } else if dy > 0.0 {
        ("bottom", "top")
    } else {
        ("top", "bottom")
    }
}

/// The curve of an arrow from `a`, leaving in direction `an`, to `b`, where `bn` points away
/// from what it arrives at: the four points of a cubic Bézier.
pub fn curve(a: [f32; 2], an: [f32; 2], b: [f32; 2], bn: [f32; 2]) -> [[f32; 2]; 4] {
    let k = ((b[0] - a[0]).hypot(b[1] - a[1]) * 0.4).clamp(20.0, 150.0);
    [
        a,
        [a[0] + an[0] * k, a[1] + an[1] * k],
        [b[0] + bn[0] * k, b[1] + bn[1] * k],
        b,
    ]
}

/// The curve of the arrow `e` between its cards at `a` and `b` (see `curve`): by the sides it
/// names, else by `auto_sides`. How far it bends does not grow with the rectangles, so a
/// frontend gives them as it shows them.
pub fn edge_curve(e: &Edge, a: Rect, b: Rect) -> [[f32; 2]; 4] {
    let (sa, sb) = auto_sides(a, b);
    let sa = e.from_side.as_deref().unwrap_or(sa);
    let sb = e.to_side.as_deref().unwrap_or(sb);
    curve(side_pt(a, sa), normal(sa), side_pt(b, sb), normal(sb))
}

/// How high the strip at the top of a group is that takes the pointer: the rest of a group
/// lets it through to what lies in it.
pub const GROUP_GRIP: f32 = 28.0;

/// How small a card can be made: its least width and height.
pub const MIN_SIZE: [f32; 2] = [60.0, 40.0];

/// How large a new card of `kind` is.
pub fn default_size(kind: &str) -> [f32; 2] {
    match kind {
        "text" => [250.0, 60.0],
        "group" => [400.0, 300.0],
        _ => [400.0, 400.0],
    }
}

fn dist(a: [f32; 2], b: [f32; 2]) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// How far `p` is from the line from `a` to `b`. (In `f64`, as `near_piece` reckons: the
/// square of a length a board can have is beyond `f32`.)
fn seg_dist(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let (d, w) = ([b[0] - a[0], b[1] - a[1]], [p[0] - a[0], p[1] - a[1]]);
    let len = d[0] * d[0] + d[1] * d[1];
    let t = if len > 0.0 {
        ((w[0] * d[0] + w[1] * d[1]) / len).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (p[0] - (a[0] + d[0] * t)).hypot(p[1] - (a[1] + d[1] * t))
}

/// Whether `p` is no further than `within` from the cubic Bézier `c`: never where one of
/// the numbers is none (a card too far out to reckon with). `visits` counts the pieces of
/// the curve looked at.
fn near_curve(p: [f32; 2], c: [[f32; 2]; 4], within: f32, visits: &mut usize) -> bool {
    let wide = |q: [f32; 2]| q.map(f64::from);
    within.is_finite()
        && p.iter().chain(c.iter().flatten()).all(|v| v.is_finite())
        && near_piece(wide(p), c.map(wide), within.into(), 24, visits)
}

/// `near_curve` of a piece of the curve. A piece is halved until the line between its ends
/// answers for it: no point of the piece is further from that line than the piece bends,
/// so only a `p` nearer to the threshold than that asks for a closer look (down to `depth`,
/// where the line is taken for the curve). A piece `p` is too far from is not looked into.
fn near_piece(p: [f64; 2], c: [[f64; 2]; 4], within: f64, depth: u32, visits: &mut usize) -> bool {
    *visits += 1;
    // (a curve lies within its four points)
    let far =
        |k: usize| c.iter().all(|q| q[k] < p[k] - within) || c.iter().all(|q| q[k] > p[k] + within);
    if far(0) || far(1) {
        return false;
    }
    let bend = seg_dist(c[1], c[0], c[3]).max(seg_dist(c[2], c[0], c[3]));
    let d = seg_dist(p, c[0], c[3]);
    if d <= within - bend {
        return true;
    }
    if d > within + bend {
        return false;
    }
    if depth == 0 {
        return d <= within;
    }
    let mid = |a: [f64; 2], b: [f64; 2]| [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
    let (ab, bc, cd) = (mid(c[0], c[1]), mid(c[1], c[2]), mid(c[2], c[3]));
    let (abc, bcd) = (mid(ab, bc), mid(bc, cd));
    let m = mid(abc, bcd);
    near_piece(p, [c[0], ab, abc, m], within, depth - 1, visits)
        || near_piece(p, [m, bcd, cd, c[3]], within, depth - 1, visits)
}

impl Doc {
    /// The rectangle around all cards. `None` on an empty board.
    pub fn bounds(&self) -> Option<Rect> {
        self.nodes.iter().map(Node::rect).reduce(Rect::union)
    }

    /// The card at `at` on the board, as its place in `nodes`: of cards over each other the
    /// one drawn last, and a group, which lies behind the cards, only by its top strip
    /// (`GROUP_GRIP`).
    pub fn card_at(&self, at: [f32; 2]) -> Option<usize> {
        let grip = |n: &Node| Rect {
            max: [n.x + n.width, n.y + GROUP_GRIP],
            ..n.rect()
        };
        let hit = |group: bool| {
            (0..self.nodes.len()).rev().find(|&i| {
                (self.nodes[i].kind == "group") == group
                    && if group {
                        grip(&self.nodes[i])
                    } else {
                        self.nodes[i].rect()
                    }
                    .contains(at)
            })
        };
        hit(false).or_else(|| hit(true))
    }

    /// The arrow that passes `at` on the board no further away than `within`, as its place in
    /// `edges`: of several the one drawn last. `zoom` is how large the board is shown: how
    /// far an arrow bends depends on it (`edge_curve`).
    pub fn arrow_at(&self, at: [f32; 2], zoom: f32, within: f32) -> Option<usize> {
        let ids = by_id(&self.nodes);
        let (at, within) = (at.map(|v| v * zoom), within * zoom);
        (0..self.edges.len()).rev().find(|&i| {
            let e = &self.edges[i];
            let (Some(a), Some(b)) = (ids.get(e.from_node.as_str()), ids.get(e.to_node.as_str()))
            else {
                return false;
            };
            near_curve(
                at,
                edge_curve(e, a.rect().scaled(zoom), b.rect().scaled(zoom)),
                within,
                &mut 0,
            )
        })
    }
}

/// A change of an open canvas (`Board::apply`). One card is named by its place in
/// `Doc::nodes`: the ids of a file need not differ. What is about every card of an id, and
/// the arrows, which hold ids, takes the id.
#[derive(Clone, Debug, PartialEq)]
pub enum Op {
    /// A new card around `center`, of the size of its kind (`default_size`). It is selected,
    /// and a text card is edited at once.
    Add { card: Card, center: [f32; 2] },
    /// Select the card of this id, or none. Ends the editing of any other card.
    Select(Option<String>),
    /// Begin editing the text card of this id.
    Edit(String),
    /// End editing.
    EndEdit,
    /// Move a card by `by`. Not the one being edited.
    Move { card: usize, by: [f32; 2] },
    /// Make a card larger by `by` (smaller where negative), down to a least size.
    Resize { card: usize, by: [f32; 2] },
    /// Set the text of a card. `needs` is the height the frontend found the text to take: the
    /// card grows to it, and never shrinks.
    Text {
        card: usize,
        text: String,
        needs: f32,
    },
    /// Set the color of a card (`named_color`), or take it away.
    Color { card: usize, color: Option<String> },
    /// Delete the cards of this id, and their arrows.
    Delete(String),
    /// Delete the arrows from and to the cards of this id.
    Disconnect(String),
    /// Begin drawing an arrow from a side of the card of this id.
    StartLink { from: String, side: &'static str },
    /// The arrow being drawn is let go at this place of the board (`None`: nowhere): over
    /// another card that is no group it connects to the side nearest to the place.
    EndLink(Option<[f32; 2]>),
    /// An arrow between two cards there are. Without a side it takes the ones facing each
    /// other when drawn (`auto_sides`).
    Connect {
        from: String,
        from_side: Option<String>,
        to: String,
        to_side: Option<String>,
    },
    /// Delete the arrow of this id.
    DeleteArrow(String),
}

/// An open canvas without how it is drawn: the document, and what of it is selected, being
/// edited and being connected.
#[derive(Clone, Default)]
pub struct Board {
    pub doc: Doc,
    /// the id of the selected card
    pub sel: Option<String>,
    /// the id of the text card being edited
    pub editing: Option<String>,
    /// the arrow being drawn: the id of the card it starts at, and the side
    pub linking: Option<(String, &'static str)>,
    /// changed since it was read or written
    pub dirty: bool,
}

impl Board {
    pub fn new(doc: Doc) -> Self {
        Board {
            doc,
            ..Default::default()
        }
    }

    /// Make the change. The id of the card or arrow it made, where it made one.
    pub fn apply(&mut self, op: Op) -> Option<String> {
        match op {
            Op::Add { card, center } => {
                let at = |kind: &str| {
                    let size = default_size(kind);
                    Node::new(
                        kind,
                        [center[0] - size[0] / 2.0, center[1] - size[1] / 2.0],
                        size,
                    )
                };
                let n = match card {
                    Card::Text(text) => Node {
                        text: Some(text),
                        ..at("text")
                    },
                    Card::File { file, subpath } => {
                        let mut n = Node {
                            file: Some(file),
                            ..at("file")
                        };
                        if !subpath.is_empty() {
                            n.extra.insert("subpath".into(), Value::String(subpath));
                        }
                        n
                    }
                    Card::Link(url) => Node {
                        url: Some(url),
                        ..at("link")
                    },
                    Card::Group(label) => Node {
                        label: Some(label),
                        ..at("group")
                    },
                    Card::Other(kind) => at(&kind),
                };
                let id = n.id.clone();
                self.sel = Some(id.clone());
                if n.kind == "text" {
                    self.editing = Some(id.clone());
                }
                self.doc.nodes.push(n);
                self.dirty = true;
                return Some(id);
            }
            Op::Select(id) => {
                if self.editing != id {
                    self.editing = None;
                }
                self.sel = id;
            }
            Op::Edit(id) => {
                if self
                    .doc
                    .nodes
                    .iter()
                    .any(|n| n.id == id && n.kind == "text")
                {
                    self.editing = Some(id);
                }
            }
            Op::EndEdit => self.editing = None,
            Op::Move { card, by } => {
                if let Some(n) = self
                    .doc
                    .nodes
                    .get_mut(card)
                    .filter(|n| self.editing.as_ref() != Some(&n.id))
                {
                    let to = (n.x + by[0], n.y + by[1]);
                    self.dirty |= to != (n.x, n.y);
                    (n.x, n.y) = to;
                }
            }
            Op::Resize { card, by } => {
                if let Some(n) = self.doc.nodes.get_mut(card) {
                    let to = (
                        (n.width + by[0]).max(MIN_SIZE[0]),
                        (n.height + by[1]).max(MIN_SIZE[1]),
                    );
                    self.dirty |= to != (n.width, n.height);
                    (n.width, n.height) = to;
                }
            }
            Op::Text { card, text, needs } => {
                if let Some(n) = self.doc.nodes.get_mut(card) {
                    self.dirty |= n.text.as_deref() != Some(text.as_str()) || needs > n.height;
                    n.text = Some(text);
                    if needs > n.height {
                        n.height = needs;
                    }
                }
            }
            Op::Color { card, color } => {
                if let Some(n) = self.doc.nodes.get_mut(card) {
                    self.dirty |= n.color != color;
                    n.color = color;
                }
            }
            Op::Delete(id) => {
                let before = (self.doc.nodes.len(), self.doc.edges.len());
                self.doc.nodes.retain(|n| n.id != id);
                self.doc
                    .edges
                    .retain(|e| e.from_node != id && e.to_node != id);
                self.sel = None;
                if self.editing.as_ref() == Some(&id) {
                    self.editing = None;
                }
                self.dirty |= (self.doc.nodes.len(), self.doc.edges.len()) != before;
            }
            Op::Disconnect(id) => {
                let before = self.doc.edges.len();
                self.doc
                    .edges
                    .retain(|e| e.from_node != id && e.to_node != id);
                self.dirty |= self.doc.edges.len() != before;
            }
            Op::StartLink { from, side } => self.linking = Some((from, side)),
            Op::EndLink(at) => {
                let (from, side) = self.linking.take()?;
                let at = at?;
                let to = self
                    .doc
                    .nodes
                    .iter()
                    .find(|t| t.id != from && t.kind != "group" && t.rect().contains(at))?;
                let to_side = SIDES.into_iter().min_by(|a, b| {
                    dist(side_pt(to.rect(), a), at).total_cmp(&dist(side_pt(to.rect(), b), at))
                })?;
                let to = to.id.clone();
                return self.apply(Op::Connect {
                    from,
                    from_side: Some(side.into()),
                    to,
                    to_side: Some(to_side.into()),
                });
            }
            Op::Connect {
                from,
                from_side,
                to,
                to_side,
            } => {
                if [&from, &to]
                    .into_iter()
                    .all(|id| self.doc.nodes.iter().any(|n| &n.id == id))
                {
                    let id = new_id();
                    self.doc.edges.push(Edge {
                        id: id.clone(),
                        from_node: from,
                        to_node: to,
                        from_side,
                        to_side,
                        color: None,
                        label: None,
                        extra: Map::new(),
                    });
                    self.dirty = true;
                    return Some(id);
                }
            }
            Op::DeleteArrow(id) => {
                let before = self.doc.edges.len();
                self.doc.edges.retain(|e| e.id != id);
                self.dirty |= self.doc.edges.len() != before;
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A canvas as Obsidian could have written it: numbers with a fraction, sides, fields
    /// the app does not know, in the order the app writes them.
    const BOARD: &str = r##"{"nodes":[{"id":"g","type":"group","x":-20,"y":-40,"width":900,"height":500,"label":"Plans","background":"bg.png"},{"id":"a","type":"text","x":0,"y":0.5,"width":200.0,"height":60,"text":"# One","color":"3","styleAttributes":{"shape":"pill"}},{"id":"b","type":"file","x":600,"y":0,"width":200,"height":100,"file":"Plan.md","subpath":"#Goals"},{"id":"c","type":"link","x":0,"y":300,"width":200,"height":100,"url":"https://example.org"}],"edges":[{"id":"e1","fromNode":"a","toNode":"b","fromSide":"right","toSide":"left","color":"#ff8000","label":"leads to","toEnd":"arrow"},{"id":"e2","fromNode":"c","toNode":"a"}],"metadata":{"version":"1.0-1.0"}}"##;

    fn board() -> Board {
        Board::new(Doc::parse(BOARD).unwrap())
    }
    /// Every card and arrow as it is written, by id.
    fn written(doc: &Doc) -> HashMap<String, String> {
        let json = |v: &dyn Fn() -> serde_json::Result<String>| v().unwrap();
        doc.nodes
            .iter()
            .map(|n| (n.id.clone(), json(&|| serde_json::to_string(n))))
            .chain(
                doc.edges
                    .iter()
                    .map(|e| (e.id.clone(), json(&|| serde_json::to_string(e)))),
            )
            .collect()
    }
    /// What sets what is there already is no change: the canvas is not to be saved for it
    /// (the whole file would be written anew, in the app's own layout).
    #[test]
    fn what_changes_nothing_does_not_mark_the_board() {
        let mut b = board();
        let s = |x: &str| x.to_string();
        for op in [
            Op::Color {
                card: 1,
                color: Some(s("3")),
            },
            Op::Color {
                card: 2,
                color: None,
            },
            Op::Move {
                card: 1,
                by: [0.0, 0.0],
            },
            Op::Resize {
                card: 1,
                by: [0.0, 0.0],
            },
            Op::Text {
                card: 1,
                text: s("# One"),
                needs: 60.0,
            },
            Op::Delete(s("none")),
            Op::Disconnect(s("g")),
            Op::DeleteArrow(s("none")),
        ] {
            b.apply(op.clone());
            assert!(!b.dirty, "{op:?}");
        }
        assert_eq!(written(&b.doc), written(&board().doc));
        b.apply(Op::Color {
            card: 1,
            color: Some(s("4")),
        });
        assert!(b.dirty);
    }

    /// Apply `op` to the board of `BOARD`: nothing but the cards and arrows of `touched`
    /// may be written differently than they were read, and the canvas is to be saved.
    fn after(op: Op, touched: &[&str]) -> (Board, Option<String>) {
        let mut b = board();
        let was = written(&b.doc);
        let made = b.apply(op);
        assert!(b.dirty);
        let now = written(&b.doc);
        for (id, text) in &was {
            if !touched.contains(&id.as_str()) {
                assert_eq!(now.get(id), Some(text), "{id} was not changed");
            }
        }
        let back = serde_json::to_string(&b.doc).unwrap();
        assert!(
            back.ends_with(r#""metadata":{"version":"1.0-1.0"}}"#),
            "what else the file holds is kept"
        );
        assert!(Doc::parse(&back).is_some());
        (b, made)
    }
    fn card<'a>(b: &'a Board, id: &str) -> &'a Node {
        b.doc.nodes.iter().find(|n| n.id == id).unwrap()
    }

    #[test]
    fn an_unchanged_canvas_is_written_as_it_was_read() {
        let mut b = board();
        assert_eq!(serde_json::to_string(&b.doc).unwrap(), BOARD);
        // what changes nothing of the document: selecting, editing, an arrow that ends nowhere
        for op in [
            Op::Select(Some("a".into())),
            Op::Edit("a".into()),
            Op::EndEdit,
            Op::Select(None),
            Op::StartLink {
                from: "a".into(),
                side: "top",
            },
            Op::EndLink(Some([5000.0, 5000.0])),
            Op::StartLink {
                from: "a".into(),
                side: "top",
            },
            Op::EndLink(None),
            Op::DeleteArrow("none".into()),
            Op::Connect {
                from: "a".into(),
                from_side: None,
                to: "none".into(),
                to_side: None,
            },
            Op::Move {
                card: 9,
                by: [1.0, 1.0],
            },
        ] {
            assert_eq!(b.apply(op.clone()), None, "{op:?}");
        }
        assert!(!b.dirty && b.linking.is_none());
        assert_eq!(serde_json::to_string(&b.doc).unwrap(), BOARD);
    }

    #[test]
    fn selecting_and_editing() {
        let mut b = board();
        b.apply(Op::Select(Some("a".into())));
        b.apply(Op::Edit("a".into()));
        assert_eq!(
            (b.sel.as_deref(), b.editing.as_deref()),
            (Some("a"), Some("a"))
        );
        // selecting the card being edited keeps editing it, another one ends it
        b.apply(Op::Select(Some("a".into())));
        assert_eq!(b.editing.as_deref(), Some("a"));
        b.apply(Op::Select(Some("b".into())));
        assert_eq!((b.sel.as_deref(), b.editing.as_deref()), (Some("b"), None));
        // only a text card is edited
        for id in ["b", "c", "g", "none"] {
            b.apply(Op::Edit(id.into()));
            assert_eq!(b.editing, None, "{id}");
        }
        b.apply(Op::Edit("a".into()));
        b.apply(Op::EndEdit);
        assert_eq!(b.editing, None);
        b.apply(Op::Select(None));
        assert_eq!(b.sel, None);
        assert!(!b.dirty);
    }

    #[test]
    fn adding_cards_of_each_kind() {
        let (b, id) = after(
            Op::Add {
                card: Card::Text(String::new()),
                center: [1000.0, 1000.0],
            },
            &[],
        );
        let n = b.doc.nodes.last().unwrap();
        assert_eq!(
            (n.kind.as_str(), n.text.as_deref(), n.rect()),
            (
                "text",
                Some(""),
                Rect {
                    min: [875.0, 970.0],
                    max: [1125.0, 1030.0]
                }
            )
        );
        assert_eq!(
            (Some(&n.id), &b.sel, &b.editing),
            (id.as_ref(), &id, &id),
            "a new text card is selected and edited"
        );

        let (b, id) = after(
            Op::Add {
                card: Card::File {
                    file: "Notes/A.md".into(),
                    subpath: "#Part".into(),
                },
                center: [0.0, 0.0],
            },
            &[],
        );
        let n = b.doc.nodes.last().unwrap();
        assert_eq!(
            (n.kind.as_str(), n.file.as_deref(), n.rect()),
            (
                "file",
                Some("Notes/A.md"),
                Rect {
                    min: [-200.0, -200.0],
                    max: [200.0, 200.0]
                }
            )
        );
        assert_eq!(
            serde_json::to_string(n).unwrap(),
            format!(
                r##"{{"id":"{}","type":"file","x":-200,"y":-200,"width":400,"height":400,"file":"Notes/A.md","subpath":"#Part"}}"##,
                n.id
            )
        );
        assert_eq!((&b.sel, &b.editing), (&id, &None));

        let (b, _) = after(
            Op::Add {
                card: Card::Link("https://example.org".into()),
                center: [200.0, 200.0],
            },
            &[],
        );
        let n = b.doc.nodes.last().unwrap();
        assert_eq!(
            (n.kind.as_str(), n.url.as_deref(), n.rect()),
            (
                "link",
                Some("https://example.org"),
                Rect {
                    min: [0.0, 0.0],
                    max: [400.0, 400.0]
                }
            )
        );

        let (b, _) = after(
            Op::Add {
                card: Card::Group("Later".into()),
                center: [200.0, 150.0],
            },
            &[],
        );
        let n = b.doc.nodes.last().unwrap();
        assert_eq!(
            (n.kind.as_str(), n.label.as_deref(), n.rect()),
            (
                "group",
                Some("Later"),
                Rect {
                    min: [0.0, 0.0],
                    max: [400.0, 300.0]
                }
            )
        );
        assert_eq!(b.doc.nodes.len(), 5);
    }

    #[test]
    fn moving_and_resizing_a_card() {
        let (b, _) = after(
            Op::Move {
                card: 1,
                by: [10.25, -4.0],
            },
            &["a"],
        );
        // what was moved is written in whole numbers, what was not as the file spells it
        assert_eq!(
            serde_json::to_string(card(&b, "a")).unwrap(),
            r##"{"id":"a","type":"text","x":10,"y":-4,"width":200.0,"height":60,"text":"# One","color":"3","styleAttributes":{"shape":"pill"}}"##
        );
        // the card being edited stays where it is
        let mut b = board();
        b.apply(Op::Edit("a".into()));
        b.apply(Op::Move {
            card: 1,
            by: [10.0, 10.0],
        });
        assert!(!b.dirty);
        assert_eq!(serde_json::to_string(&b.doc).unwrap(), BOARD);

        let (b, _) = after(
            Op::Resize {
                card: 1,
                by: [50.0, 20.0],
            },
            &["a"],
        );
        assert_eq!(
            serde_json::to_string(card(&b, "a")).unwrap(),
            r##"{"id":"a","type":"text","x":0,"y":0.5,"width":250,"height":80,"text":"# One","color":"3","styleAttributes":{"shape":"pill"}}"##
        );
        let (b, _) = after(
            Op::Resize {
                card: 1,
                by: [-500.0, -500.0],
            },
            &["a"],
        );
        assert_eq!(
            (card(&b, "a").width, card(&b, "a").height),
            (60.0, 40.0),
            "no smaller than this"
        );
    }

    #[test]
    fn text_and_color_of_a_card() {
        let (b, _) = after(
            Op::Text {
                card: 1,
                text: "# One\nmore".into(),
                needs: 90.0,
            },
            &["a"],
        );
        assert_eq!(
            serde_json::to_string(card(&b, "a")).unwrap(),
            r##"{"id":"a","type":"text","x":0,"y":0.5,"width":200.0,"height":90,"text":"# One\nmore","color":"3","styleAttributes":{"shape":"pill"}}"##
        );
        let (b, _) = after(
            Op::Text {
                card: 1,
                text: "less".into(),
                needs: 30.0,
            },
            &["a"],
        );
        assert_eq!(
            (card(&b, "a").text.as_deref(), card(&b, "a").height),
            (Some("less"), 60.0),
            "a card does not shrink to its text"
        );

        let (b, _) = after(
            Op::Color {
                card: 2,
                color: Some("5".into()),
            },
            &["b"],
        );
        assert_eq!(
            serde_json::to_string(card(&b, "b")).unwrap(),
            r##"{"id":"b","type":"file","x":600,"y":0,"width":200,"height":100,"file":"Plan.md","color":"5","subpath":"#Goals"}"##
        );
        let (b, _) = after(
            Op::Color {
                card: 1,
                color: None,
            },
            &["a"],
        );
        assert_eq!(
            serde_json::to_string(card(&b, "a")).unwrap(),
            r##"{"id":"a","type":"text","x":0,"y":0.5,"width":200.0,"height":60,"text":"# One","styleAttributes":{"shape":"pill"}}"##
        );
    }

    #[test]
    fn deleting_cards_and_arrows() {
        let mut b = board();
        b.apply(Op::Select(Some("a".into())));
        b.apply(Op::Edit("a".into()));
        let (was, _) = (written(&b.doc), b.apply(Op::Delete("a".into())));
        // the card goes with both of its arrows, and is no longer selected or edited
        assert_eq!(
            b.doc
                .nodes
                .iter()
                .map(|n| n.id.as_str())
                .collect::<Vec<_>>(),
            ["g", "b", "c"]
        );
        assert!(b.doc.edges.is_empty() && b.dirty);
        assert_eq!((&b.sel, &b.editing), (&None, &None));
        assert!(
            written(&b.doc)
                .iter()
                .all(|(id, text)| was.get(id) == Some(text))
        );

        let (b, _) = after(Op::Disconnect("b".into()), &["e1"]);
        assert_eq!(
            (
                b.doc.nodes.len(),
                b.doc
                    .edges
                    .iter()
                    .map(|e| e.id.as_str())
                    .collect::<Vec<_>>()
            ),
            (4, vec!["e2"])
        );
        let (b, _) = after(Op::DeleteArrow("e2".into()), &["e2"]);
        assert_eq!(
            (
                b.doc.nodes.len(),
                b.doc
                    .edges
                    .iter()
                    .map(|e| e.id.as_str())
                    .collect::<Vec<_>>()
            ),
            (4, vec!["e1"])
        );
    }

    #[test]
    fn connecting_cards() {
        let (b, id) = after(
            Op::Connect {
                from: "b".into(),
                from_side: None,
                to: "c".into(),
                to_side: Some("top".into()),
            },
            &[],
        );
        let e = b.doc.edges.last().unwrap();
        assert_eq!(
            serde_json::to_string(e).unwrap(),
            format!(
                r#"{{"id":"{}","fromNode":"b","toNode":"c","toSide":"top"}}"#,
                id.unwrap()
            )
        );

        // drawn from the bottom of `a` and let go in `c`, nearest to its right side
        let mut b = board();
        b.apply(Op::StartLink {
            from: "a".into(),
            side: "bottom",
        });
        assert_eq!(b.linking, Some(("a".to_string(), "bottom")));
        let id = b.apply(Op::EndLink(Some([190.0, 350.0]))).unwrap();
        let e = b.doc.edges.last().unwrap();
        assert_eq!(
            (
                e.id.as_str(),
                e.from_node.as_str(),
                e.from_side.as_deref(),
                e.to_node.as_str(),
                e.to_side.as_deref()
            ),
            (id.as_str(), "a", Some("bottom"), "c", Some("right"))
        );
        assert!(b.dirty && b.linking.is_none() && b.doc.edges.len() == 3);
        // let go over the card it starts at, or over the group alone: no arrow
        for at in [[100.0, 30.0], [400.0, 200.0]] {
            b.apply(Op::StartLink {
                from: "a".into(),
                side: "bottom",
            });
            assert_eq!(b.apply(Op::EndLink(Some(at))), None);
            assert!(b.linking.is_none() && b.doc.edges.len() == 3);
        }
    }

    #[test]
    fn sides_and_curves_of_arrows() {
        let r = |x: f32, y: f32| Rect {
            min: [x, y],
            max: [x + 100.0, y + 50.0],
        };
        assert_eq!(auto_sides(r(0.0, 0.0), r(300.0, 100.0)), ("right", "left"));
        assert_eq!(auto_sides(r(0.0, 0.0), r(-300.0, 100.0)), ("left", "right"));
        assert_eq!(auto_sides(r(0.0, 0.0), r(100.0, 300.0)), ("bottom", "top"));
        assert_eq!(auto_sides(r(0.0, 0.0), r(100.0, -300.0)), ("top", "bottom"));
        assert_eq!(auto_sides(r(0.0, 0.0), r(0.0, 0.0)), ("top", "bottom"));
        assert_eq!(
            SIDES.map(|s| side_pt(r(0.0, 0.0), s)),
            [[50.0, 0.0], [100.0, 25.0], [50.0, 50.0], [0.0, 25.0]]
        );
        assert_eq!(
            (side_pt(r(0.0, 0.0), "odd"), normal("odd")),
            ([100.0, 25.0], [1.0, 0.0]),
            "an unknown side is the right one"
        );
        assert_eq!(
            SIDES.map(normal),
            [[0.0, -1.0], [1.0, 0.0], [0.0, 1.0], [-1.0, 0.0]]
        );

        let doc = Doc::parse(BOARD).unwrap();
        let [a, b, c] =
            ["a", "b", "c"].map(|id| doc.nodes.iter().find(|n| n.id == id).unwrap().rect());
        // by its sides: 400 apart, bent by 150 at most
        assert_eq!(
            edge_curve(&doc.edges[0], a, b),
            [[200.0, 30.5], [350.0, 30.5], [450.0, 50.0], [600.0, 50.0]]
        );
        // without sides: by where the cards are
        assert_eq!(
            edge_curve(&doc.edges[1], c, a),
            [
                [100.0, 300.0],
                [100.0, 204.2],
                [100.0, 156.3],
                [100.0, 60.5]
            ]
        );
        assert_eq!(
            curve([0.0, 0.0], [1.0, 0.0], [10.0, 0.0], [0.0, 0.0]),
            [[0.0, 0.0], [20.0, 0.0], [10.0, 0.0], [10.0, 0.0]],
            "bent by 20 at least"
        );
    }

    #[test]
    fn bounds_and_what_lies_at_a_place() {
        let mut doc = Doc::parse(BOARD).unwrap();
        assert_eq!(
            doc.bounds(),
            Some(Rect {
                min: [-20.0, -40.0],
                max: [880.0, 460.0]
            })
        );
        assert_eq!(Doc::default().bounds(), None);
        let b = doc.bounds().unwrap();
        assert_eq!(
            (b.width(), b.height(), b.center()),
            (900.0, 500.0, [430.0, 210.0])
        );

        // a card, the top strip of the group, the group below it, nothing
        assert_eq!(
            [[100.0, 30.0], [400.0, -30.0], [400.0, 200.0], [2000.0, 0.0]]
                .map(|at| doc.card_at(at)),
            [Some(1), Some(0), None, None]
        );
        assert_eq!(
            doc.card_at([200.0, 60.5]),
            Some(1),
            "the edge of a card is the card"
        );
        // of two cards over each other the later one, which is drawn over the other
        doc.nodes
            .push(Node::new("text", [100.0, 0.0], [200.0, 60.0]));
        assert_eq!(
            (doc.card_at([150.0, 30.0]), doc.card_at([50.0, 30.0])),
            (Some(4), Some(1))
        );
        doc.nodes.pop();

        // the arrow from a to b runs from (200, 30.5) to (600, 50); the one from c to a straight up at x = 100
        assert_eq!(doc.arrow_at([200.0, 30.5], 1.0, 1.0), Some(0));
        assert_eq!(doc.arrow_at([400.0, 44.0], 1.0, 6.0), Some(0));
        assert_eq!(doc.arrow_at([400.0, 100.0], 1.0, 6.0), None);
        assert_eq!(doc.arrow_at([103.0, 180.0], 1.0, 6.0), Some(1));
        assert_eq!(doc.arrow_at([110.0, 180.0], 1.0, 6.0), None);
        // an arrow to a card that is gone is nowhere; of two arrows at a place the later one
        doc.edges[1].to_node = "gone".into();
        assert_eq!(doc.arrow_at([103.0, 180.0], 1.0, 6.0), None);
        doc.edges.push(doc.edges[0].clone());
        assert_eq!(doc.arrow_at([200.0, 30.5], 1.0, 1.0), Some(2));
        // shown smaller an arrow bends further, as the board measures
        let wide: Doc = Doc::parse(r#"{"nodes":[{"id":"a","type":"text","x":0,"y":0,"width":100,"height":100},{"id":"b","type":"text","x":1000,"y":1000,"width":100,"height":100}],"edges":[{"id":"e","fromNode":"a","toNode":"b","fromSide":"right","toSide":"left"}]}"#).unwrap();
        assert_eq!(
            (
                wide.arrow_at([195.0, 111.0], 1.0, 10.0),
                wide.arrow_at([195.0, 111.0], 0.2, 10.0)
            ),
            (Some(0), None)
        );
    }

    /// A long arrow is found as near as asked all along it, not by a fixed number of straight
    /// pieces: those would run past the points of a strongly bent stretch.
    #[test]
    fn a_long_arrow_is_found_all_along_its_curve() {
        let doc = Doc::parse(r#"{"nodes":[{"id":"a","type":"text","x":0,"y":0,"width":100,"height":100},{"id":"b","type":"text","x":10000,"y":0,"width":100,"height":100}],"edges":[{"id":"e","fromNode":"a","toNode":"b","fromSide":"bottom","toSide":"bottom"}]}"#).unwrap();
        let c = edge_curve(&doc.edges[0], doc.nodes[0].rect(), doc.nodes[1].rect());
        assert_eq!(
            c,
            [
                [50.0, 100.0],
                [50.0, 250.0],
                [10050.0, 250.0],
                [10050.0, 100.0]
            ]
        );
        let on = |t: f32| {
            let u = 1.0 - t;
            [0, 1].map(|k| {
                u * u * u * c[0][k]
                    + 3.0 * u * u * t * c[1][k]
                    + 3.0 * u * t * t * c[2][k]
                    + t * t * t * c[3][k]
            })
        };
        // between the ends of 32 straight pieces the curve is 3 away from them here
        let [x, y] = on(1.0 / 64.0);
        assert!(
            seg_dist(
                [x, y].map(f64::from),
                on(0.0).map(f64::from),
                on(1.0 / 32.0).map(f64::from)
            ) > 3.0
        );
        assert_eq!(doc.arrow_at([x, y], 1.0, 2.0), Some(0));
        for i in 0..=640 {
            let at = on(i as f32 / 640.0);
            assert_eq!(doc.arrow_at(at, 1.0, 0.05), Some(0), "at {at:?}");
        }
        // and no nearer than asked: 3 beside it, where it leaves the card downwards
        let [x, y] = on(1.0 / 640.0);
        assert_eq!(
            (
                doc.arrow_at([x - 3.0, y], 1.0, 2.0),
                doc.arrow_at([x - 3.0, y], 1.0, 3.5)
            ),
            (None, Some(0))
        );
        assert_eq!(
            doc.arrow_at([5000.0, 150.0], 1.0, 50.0),
            None,
            "the line between its ends is not the arrow"
        );
        // a place just inside the distance asked for, and just outside of it: 1.99 from the curve
        let at = [48.05747, 100.71281];
        assert!(
            dist(at, on(0.001)) < 2.0
                && (0..=1000).all(|i| dist(at, on(i as f32 / 100_000.0)) > 1.95)
        );
        assert_eq!(
            (doc.arrow_at(at, 1.0, 2.0), doc.arrow_at(at, 1.0, 1.95)),
            (Some(0), None)
        );
        // none of it costs more than a few pieces of the curve
        for (at, within) in [
            (at, 2.0),
            (at, 1.95),
            (on(0.3), 0.05),
            (on(0.3), 0.0),
            ([5000.0, 150.0], 50.0),
            ([x - 3.0, y], 2.0),
        ] {
            let mut visits = 0;
            near_curve(at, c, within, &mut visits);
            assert!(
                (1..200).contains(&visits),
                "{visits} pieces for {at:?} within {within}"
            );
        }
    }

    /// An arrow as long as a board can hold is found along it, and at once: the lengths on
    /// the way are beyond what the numbers of a card can hold, not beyond the search.
    #[test]
    fn an_arrow_across_a_huge_board_is_found() {
        let doc = Doc::parse(r#"{"nodes":[{"id":"a","type":"text","x":0,"y":0,"width":100,"height":100},{"id":"b","type":"text","x":1e30,"y":0,"width":100,"height":100}],"edges":[{"id":"e","fromNode":"a","toNode":"b","fromSide":"right","toSide":"left"}]}"#).unwrap();
        let c = edge_curve(&doc.edges[0], doc.nodes[0].rect(), doc.nodes[1].rect());
        assert_eq!((c[0], c[3]), ([100.0, 50.0], [1e30, 50.0]));
        // on it, far from it by a little, and within a distance as large as the board
        for (at, within, hit) in [
            ([1e30 / 3.0, 50.0], 2.0, true),
            ([1e30 / 3.0, 60.0], 2.0, false),
            ([5e29, 1e30], 1e30, true),
            ([5e29, -1e30], 9e29, false),
        ] {
            let mut visits = 0;
            assert_eq!(
                near_curve(at, c, within, &mut visits),
                hit,
                "{at:?} within {within}"
            );
            assert!(
                (1..200).contains(&visits),
                "{visits} pieces for {at:?} within {within}"
            );
            assert_eq!(doc.arrow_at(at, 1.0, within), hit.then_some(0));
        }
    }

    /// Cards too far out to reckon with, or a place or distance that is no number: no arrow
    /// is found there, and none of its curve is looked at.
    #[test]
    fn an_arrow_that_is_nowhere_is_not_searched() {
        let far = Doc::parse(r#"{"nodes":[{"id":"a","type":"text","x":2e38,"y":0,"width":100,"height":100},{"id":"b","type":"text","x":2e38,"y":0,"width":100,"height":100}],"edges":[{"id":"e","fromNode":"a","toNode":"b","fromSide":"top","toSide":"top"}]}"#).unwrap();
        let lost = edge_curve(&far.edges[0], far.nodes[0].rect(), far.nodes[1].rect());
        assert!(lost.iter().flatten().any(|v| !v.is_finite()));
        let doc = Doc::parse(BOARD).unwrap();
        let fine = edge_curve(&doc.edges[0], doc.nodes[1].rect(), doc.nodes[2].rect());
        for (at, c, within) in [
            ([0.0, 0.0], lost, 6.0),
            ([f32::NAN, 30.5], fine, 6.0),
            ([200.0, f32::INFINITY], fine, 6.0),
            ([200.0, 30.5], fine, f32::NAN),
            ([200.0, 30.5], fine, f32::INFINITY),
        ] {
            let mut visits = 0;
            assert!(!near_curve(at, c, within, &mut visits));
            assert_eq!(visits, 0, "{at:?} within {within}");
        }
        assert_eq!(far.arrow_at([0.0, 0.0], 1.0, 6.0), None);
        assert_eq!(
            [
                doc.arrow_at([f32::NAN, 30.5], 1.0, 6.0),
                doc.arrow_at([200.0, 30.5], f32::NAN, 6.0),
                doc.arrow_at([200.0, 30.5], 1.0, f32::NAN),
                doc.arrow_at([200.0, 30.5], 1.0, 6.0)
            ],
            [None, None, None, Some(0)]
        );
    }

    #[test]
    fn colors_cards_and_arrows_name() {
        assert_eq!(
            ["1", "2", "3", "4", "5", "6"].map(|c| named_color(Some(c)).unwrap()),
            [
                [0xe9, 0x31, 0x47],
                [0xec, 0x75, 0x00],
                [0xe0, 0xac, 0x00],
                [0x08, 0xb9, 0x4e],
                [0x00, 0xbf, 0xbc],
                [0x78, 0x52, 0xee]
            ]
        );
        assert_eq!(
            (named_color(Some("#ff8000")), named_color(Some("#00Ff7f"))),
            (Some([255, 128, 0]), Some([0, 255, 127]))
        );
        for bad in [
            "#a\u{e9}234",
            "#\u{e9}\u{e9}\u{e9}",
            "#12345g",
            "#+1+2+3",
            "#fff",
            "#1234567",
            "",
            "7",
            "0",
            "red",
            "ff8000",
        ] {
            assert_eq!(named_color(Some(bad)), None, "{bad:?}");
        }
        assert_eq!(named_color(None), None);
    }
    #[test]
    fn roundtrip_keeps_unknown_fields() {
        let src = r#"{"nodes":[{"id":"a","type":"text","x":1,"y":2,"width":3,"height":4,"text":"hi","styleAttributes":{}}],"edges":[{"id":"e","fromNode":"a","toNode":"a","toEnd":"arrow"}]}"#;
        let d: Doc = serde_json::from_str(src).unwrap();
        let back = serde_json::to_string(&d).unwrap();
        assert!(
            back.contains("\"x\":1")
                && back.contains("styleAttributes")
                && back.contains("toEnd")
                && back.contains("fromNode")
        );
    }

    /// A board without groups holds no card against a group, however many cards it has, and
    /// reads them top to bottom and left to right; one group costs one look a card.
    #[test]
    fn a_flat_board_looks_for_no_groups() {
        let card = |i: usize| {
            // (each at a place of its own, the list of them not in reading order)
            let at = (i * 7) % 2000;
            let mut n = Node::new(
                "text",
                [(at % 40) as f32 * 100.0, (at / 40) as f32 * 100.0],
                [80.0, 80.0],
            );
            n.text = Some(i.to_string());
            n
        };
        let mut doc = Doc {
            nodes: (0..2000).map(card).collect(),
            edges: vec![],
            extra: Map::new(),
        };
        assert_eq!(parents(&doc.nodes), (vec![None; 2000], 0));
        let (cards, _) = outline(&doc);
        let mut order: Vec<usize> = (0..2000).collect();
        order.sort_by_key(|&i| (i * 7) % 2000);
        assert_eq!(
            cards,
            order
                .iter()
                .map(|i| Entry {
                    depth: 0,
                    card: Card::Text(i.to_string())
                })
                .collect::<Vec<_>>()
        );
        doc.nodes.push(Node::new("group", [0.0, 0.0], [85.0, 85.0]));
        let (parent, checks) = parents(&doc.nodes);
        assert_eq!(
            (checks, parent[0], parent[1], parent[2000]),
            (2001, Some(2000), None, None)
        );
        assert_eq!(
            outline(&doc).0[..3],
            [
                Entry {
                    depth: 0,
                    card: Card::Group("Group".into())
                },
                Entry {
                    depth: 1,
                    card: Card::Text("0".into())
                },
                Entry {
                    depth: 0,
                    card: Card::Text("1143".into())
                }
            ]
        );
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
        assert_eq!(
            cards,
            [
                e(0, Card::Text("# Left\nmore".into())),
                e(0, Card::Text("Right".into())),
                e(0, Card::Group("Plans".into())),
                e(1, Card::Group("Soon".into())),
                e(2, Card::Link("https://example.org".into())),
                e(
                    1,
                    Card::File {
                        file: "Projects/Plan.md".into(),
                        subpath: String::new()
                    }
                ),
                e(0, Card::Other("widget".into())),
            ]
        );
        assert_eq!(
            edges,
            [
                (
                    "Left".to_string(),
                    "Plan".to_string(),
                    Some("leads to".to_string())
                ),
                ("https://example.org".to_string(), "gone".to_string(), None)
            ]
        );
        assert_eq!(outline(&Doc::default()), (vec![], vec![]));
    }
}
