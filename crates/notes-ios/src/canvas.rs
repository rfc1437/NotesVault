//! An open canvas as flat data for Swift (`CanvasView`), and what is done to it (`CanvasOp`:
//! `notes_core::canvas::Op`). The board itself is held on the core's thread
//! (`crate::docs`); the app draws what `NotesApp::canvas` gives, turns its gestures into
//! operations, and asks again. Places and sizes are in the units of the board, as the file
//! has them.
use crate::content::{self, FileKind};
use crate::data::{self, Block};
use crate::thread::Host;
use notes_core::canvas::{
    self, Card as CoreCard, Op, SIDES, by_id, card_name, edge_curve, named_color,
};
use std::path::Path;

/// A color, as red, green and blue.
#[derive(uniffi::Record, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl From<[u8; 3]> for Rgb {
    fn from([r, g, b]: [u8; 3]) -> Self {
        Rgb { r, g, b }
    }
}

/// The colors a card can be given by name, in their order: the presets `1` to `6` of JSON
/// Canvas (`CanvasOp::Color`), as the core draws them.
#[uniffi::export]
pub fn canvas_colors() -> Vec<Rgb> {
    (1..=6)
        .filter_map(|n| named_color(Some(&n.to_string())))
        .map(Rgb::from)
        .collect()
}

/// How small a card can be made (`canvas::MIN_SIZE`): its least width and height, for what
/// is shown while a card is resized.
#[uniffi::export]
pub fn canvas_min_size() -> Point {
    canvas::MIN_SIZE.into()
}

/// A place on a plane: of a board, of a chart, of the graph.
#[derive(uniffi::Record, Clone, Copy, Debug, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

impl From<[f32; 2]> for Point {
    fn from([x, y]: [f32; 2]) -> Self {
        Point { x, y }
    }
}

/// A rectangle: its left upper corner and its size.
#[derive(uniffi::Record, Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl From<canvas::Rect> for Frame {
    fn from(r: canvas::Rect) -> Self {
        Frame {
            x: r.min[0],
            y: r.min[1],
            width: r.width(),
            height: r.height(),
        }
    }
}

/// A side of a card an arrow leaves from or arrives at.
#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Top,
    Right,
    Bottom,
    Left,
}

impl Side {
    /// As JSON Canvas names it (`canvas::SIDES`).
    fn name(self) -> &'static str {
        SIDES[self as usize]
    }

    fn named(name: &str) -> Option<Side> {
        [Side::Top, Side::Right, Side::Bottom, Side::Left]
            .into_iter()
            .find(|s| s.name() == name)
    }
}

/// What a card is (`notes_core::canvas::Card`).
#[derive(uniffi::Enum, Clone, Debug, PartialEq, Eq)]
pub enum Card {
    /// a text card: its Markdown
    Text { text: String },
    /// a file card: the file by its path in the vault, and the `#subpath` of it that is
    /// shown (empty: all of it)
    File { file: String, subpath: String },
    /// a web card: its address
    Link { url: String },
    /// a group: its label. It lies behind the cards, and takes a touch only at its top
    /// strip (`NotesApp::canvas_card_at`).
    Group { label: String },
    /// a kind of card the app does not know: drawn as an empty card, kept as it is
    Other { kind: String },
}

impl From<Card> for CoreCard {
    fn from(c: Card) -> Self {
        match c {
            Card::Text { text } => CoreCard::Text(text),
            Card::File { file, subpath } => CoreCard::File { file, subpath },
            Card::Link { url } => CoreCard::Link(url),
            Card::Group { label } => CoreCard::Group(label),
            Card::Other { kind } => CoreCard::Other(kind),
        }
    }
}

/// A card of a canvas. The operations about one card name it by its place in
/// `CanvasView::cards` (the ids of a file need not differ); those about every card of an id,
/// and the arrows, take the id.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct CanvasCard {
    pub id: String,
    pub frame: Frame,
    pub card: Card,
    /// the color it names (a preset `1` to `6`, or `#rrggbb`), and what that is
    pub color_name: Option<String>,
    pub color: Option<Rgb>,
    /// how it is named where it is not drawn (`canvas::card_name`): for VoiceOver, and
    /// above a file card
    pub name: String,
    /// what it shows as the reading view shows a note: the Markdown of a text card, the
    /// note of a file card or the section of it the card names (its first blocks)
    pub blocks: Vec<Block>,
    /// a file card: what the file is that is there in the vault; none where there is none
    pub shows: Option<FileKind>,
}

/// An arrow of a canvas, between two cards there are.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct CanvasArrow {
    pub id: String,
    /// the ids of the cards it goes from and to
    pub from: String,
    pub to: String,
    /// its curve: the four points of a cubic Bézier, from the side of the one card to the
    /// side of the other
    pub curve: Vec<Point>,
    pub label: Option<String>,
    pub color: Option<Rgb>,
    /// it has a head where it starts (`fromEnd`: none unless the file says `arrow`), and
    /// where it arrives (`toEnd`: one unless the file says `none`)
    pub from_end: bool,
    pub to_end: bool,
}

/// The arrow being drawn (`CanvasOp::StartLink`): the card it starts at, the side, and the
/// middle of that side.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct Linking {
    pub from: String,
    pub side: Side,
    pub at: Point,
}

/// An open canvas.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct CanvasView {
    /// the cards, in the order they are drawn: a later one lies over an earlier one, and
    /// the groups behind all that are none
    pub cards: Vec<CanvasCard>,
    pub arrows: Vec<CanvasArrow>,
    /// the id of the selected card
    pub selected: Option<String>,
    /// the id of the text card being edited
    pub editing: Option<String>,
    pub linking: Option<Linking>,
    /// the rectangle around all cards; none on an empty board
    pub bounds: Option<Frame>,
    /// there is a change to take back, and one to make again (`CanvasOp::Undo`)
    pub can_undo: bool,
    pub can_redo: bool,
    /// the file holds what is no canvas (as it was opened, or since it changed on disk):
    /// nothing of it is shown and nothing is done to it, until it can be read again
    pub unreadable: bool,
}

/// How large the board is shown, as the app says it: 1 where that is no size.
fn zoom_of(zoom: f32) -> f32 {
    if zoom.is_finite() && zoom > 0.0 {
        zoom
    } else {
        1.0
    }
}

fn card_of(n: &canvas::Node) -> Card {
    let text = |s: &Option<String>| s.clone().unwrap_or_default();
    match n.kind.as_str() {
        "text" => Card::Text {
            text: text(&n.text),
        },
        "file" => Card::File {
            file: text(&n.file),
            subpath: n
                .extra
                .get("subpath")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string(),
        },
        "link" => Card::Link { url: text(&n.url) },
        "group" => Card::Group {
            label: text(&n.label),
        },
        kind => Card::Other {
            kind: kind.to_string(),
        },
    }
}

/// How many blocks of a note a file card shows: a card is a look at the note, not the
/// place to read it.
const CARD_BLOCKS: usize = 30;

/// What a card shows of Markdown, and of the file it names (`CanvasCard::blocks`, `shows`).
// ponytail: read for every card each time the canvas is asked for; kept by card and text if a board of thousands of cards is slow
fn content(host: &Host, rel: &Path, n: &canvas::Node) -> (Vec<Block>, Option<FileKind>) {
    match card_of(n) {
        Card::Text { text } => {
            let lines: Vec<&str> = text.split('\n').collect();
            (
                data::blocks(
                    &host.core.vault,
                    rel,
                    &text,
                    &lines,
                    0..lines.len(),
                    &[],
                    true,
                ),
                None,
            )
        }
        Card::File { file, subpath } => {
            let file = Path::new(&file);
            // (a file outside the vault is none: nothing of it is shown)
            let Some(kind) = content::at(host, file).map(|_| FileKind::of(file)) else {
                return (vec![], None);
            };
            let part = Some(subpath.trim_start_matches('#')).filter(|s| !s.is_empty());
            let blocks = if kind == FileKind::Note {
                data::note_embed(host, file, part).map(|e| e.blocks)
            } else {
                None
            };
            (
                blocks
                    .unwrap_or_default()
                    .into_iter()
                    .take(CARD_BLOCKS)
                    .collect(),
                Some(kind),
            )
        }
        _ => (vec![], None),
    }
}

/// The board at `rel` as it is shown at `zoom`: how far an arrow bends does not grow with
/// the board (`canvas::edge_curve`), so its curve is the one of that size, in the units of
/// the board.
fn shown(host: &Host, rel: &Path, board: &crate::docs::Canvas, zoom: f32) -> CanvasView {
    let zoom = zoom_of(zoom);
    let doc = &board.doc;
    let ids = by_id(&doc.nodes);
    let scaled = |r: canvas::Rect| canvas::Rect {
        min: r.min.map(|v| v * zoom),
        max: r.max.map(|v| v * zoom),
    };
    let cards = doc
        .nodes
        .iter()
        .map(|n| {
            let (blocks, shows) = content(host, rel, n);
            CanvasCard {
                id: n.id.clone(),
                frame: n.rect().into(),
                card: card_of(n),
                color_name: n.color.clone(),
                color: named_color(n.color.as_deref()).map(Rgb::from),
                name: card_name(n),
                blocks,
                shows,
            }
        })
        .collect();
    let arrows = doc
        .edges
        .iter()
        .filter_map(|e| {
            let (a, b) = (ids.get(e.from_node.as_str())?, ids.get(e.to_node.as_str())?);
            let curve = edge_curve(e, scaled(a.rect()), scaled(b.rect()))
                .map(|p| Point::from(p.map(|v| v / zoom)))
                .to_vec();
            let end = |key: &str| e.extra.get(key).and_then(|v| v.as_str());
            Some(CanvasArrow {
                id: e.id.clone(),
                from: e.from_node.clone(),
                to: e.to_node.clone(),
                curve,
                label: e.label.clone().filter(|l| !l.trim().is_empty()),
                color: named_color(e.color.as_deref()).map(Rgb::from),
                from_end: end("fromEnd") == Some("arrow"),
                to_end: end("toEnd") != Some("none"),
            })
        })
        .collect();
    let linking = board.linking.as_ref().and_then(|(from, side)| {
        let card = ids.get(from.as_str())?;
        Some(Linking {
            from: from.clone(),
            side: Side::named(side)?,
            at: canvas::side_pt(card.rect(), side).into(),
        })
    });
    let (can_undo, can_redo) = board.steps();
    CanvasView {
        cards,
        arrows,
        selected: board.sel.clone(),
        editing: board.editing.clone(),
        linking,
        bounds: doc.bounds().map(Frame::from),
        can_undo,
        can_redo,
        unreadable: false,
    }
}

/// The canvas a tab shows at `rel`, as it is drawn at `zoom`; none where none is open there.
pub(crate) fn canvas(host: &Host, rel: &Path, zoom: f32) -> Option<CanvasView> {
    let board = host.docs.canvases.get(rel)?;
    if unreadable(host, rel) {
        // (what was shown before the file changed is not the file's any more)
        return Some(CanvasView {
            cards: vec![],
            arrows: vec![],
            selected: None,
            editing: None,
            linking: None,
            bounds: None,
            can_undo: false,
            can_redo: false,
            unreadable: true,
        });
    }
    Some(shown(host, rel, board, zoom))
}

/// The file at `rel` holds what could not be read as the document it is: it is not shown,
/// takes no change and is never written (as in the window).
pub(crate) fn unreadable(host: &Host, rel: &Path) -> bool {
    host.core.vault.unreadable().iter().any(|p| p == rel)
}

/// A change of an open canvas (`notes_core::canvas::Op`). A card or an id that is not there
/// changes nothing.
#[derive(uniffi::Enum, Clone, Debug, PartialEq)]
pub enum CanvasOp {
    /// A new card around `center`, of the size of its kind. It is selected, and a text card
    /// is edited at once.
    Add {
        card: Card,
        center: Point,
    },
    /// Select the card of this id, or none. Ends the editing of any other card.
    Select {
        id: Option<String>,
    },
    /// Begin editing the text card of this id.
    Edit {
        id: String,
    },
    EndEdit,
    /// Move a card by `by`. Not the one being edited.
    Move {
        card: u32,
        by: Point,
    },
    /// Make a card larger by `by` (smaller where negative), down to a least size.
    Resize {
        card: u32,
        by: Point,
    },
    /// Set the text of a card: of the one being edited alone (what an editor types whose
    /// card is edited no more, after its file was read again, is not taken). `needs` is
    /// the height the app found the text to take: the card grows to it, and never shrinks.
    Text {
        card: u32,
        text: String,
        needs: f32,
    },
    /// Set the color of a card (a preset `1` to `6`, or `#rrggbb`), or take it away.
    Color {
        card: u32,
        color: Option<String>,
    },
    /// Delete the cards of this id, and their arrows.
    Delete {
        id: String,
    },
    /// Delete the arrows from and to the cards of this id.
    Disconnect {
        id: String,
    },
    /// Begin drawing an arrow from a side of the card of this id (`CanvasView::linking`).
    StartLink {
        from: String,
        side: Side,
    },
    /// The arrow being drawn is let go at this place of the board (none: nowhere): over
    /// another card that is no group it connects to the side nearest to the place.
    EndLink {
        at: Option<Point>,
    },
    /// An arrow between two cards there are. Without a side it takes the ones facing each
    /// other when drawn.
    Connect {
        from: String,
        from_side: Option<Side>,
        to: String,
        to_side: Option<Side>,
    },
    /// Delete the arrow of this id.
    DeleteArrow {
        id: String,
    },
    /// Take the last change of the document back, or make the one taken back last again
    /// (`redo`): `CanvasView::can_undo`, `can_redo`. What is typed into one card is one
    /// change. The app's own: the window has none.
    Undo {
        redo: bool,
    },
}

impl CanvasOp {
    /// The core's change for it; none for one whose numbers are none (a gesture that
    /// reckoned with nothing): such a number is written to no file.
    pub(crate) fn into_core(self) -> Option<Op> {
        let pt = |p: Point| (p.x.is_finite() && p.y.is_finite()).then_some([p.x, p.y]);
        let side = |s: Option<Side>| s.map(|s| s.name().to_string());
        Some(match self {
            CanvasOp::Add { card, center } => Op::Add {
                card: card.into(),
                center: pt(center)?,
            },
            CanvasOp::Select { id } => Op::Select(id),
            CanvasOp::Edit { id } => Op::Edit(id),
            CanvasOp::EndEdit => Op::EndEdit,
            CanvasOp::Move { card, by } => Op::Move {
                card: card as usize,
                by: pt(by)?,
            },
            CanvasOp::Resize { card, by } => Op::Resize {
                card: card as usize,
                by: pt(by)?,
            },
            CanvasOp::Text { card, text, needs } => Op::Text {
                card: card as usize,
                text,
                needs: if needs.is_finite() { needs } else { 0.0 },
            },
            CanvasOp::Color { card, color } => Op::Color {
                card: card as usize,
                color,
            },
            CanvasOp::Delete { id } => Op::Delete(id),
            CanvasOp::Disconnect { id } => Op::Disconnect(id),
            CanvasOp::StartLink { from, side } => Op::StartLink {
                from,
                side: side.name(),
            },
            // (let go at a place that is none: let go nowhere)
            CanvasOp::EndLink { at } => Op::EndLink(at.and_then(pt)),
            CanvasOp::Connect {
                from,
                from_side,
                to,
                to_side,
            } => Op::Connect {
                from,
                from_side: side(from_side),
                to,
                to_side: side(to_side),
            },
            CanvasOp::DeleteArrow { id } => Op::DeleteArrow(id),
            // (no change of the core's: `apply`)
            CanvasOp::Undo { .. } => return None,
        })
    }
}

/// Make the change of the canvas open at `rel`: the id of the card or arrow it made, where
/// it made one. What it changed of the document is an edit like any other from here on:
/// saved shortly after the last one, held back by a conflict, tried again when the write
/// fails (the window saves when the pointer lets go; a gesture here is many changes).
pub(crate) fn apply(host: &mut Host, rel: &Path, op: CanvasOp) -> Option<String> {
    if unreadable(host, rel) {
        return None;
    }
    let board = host.docs.canvases.get_mut(rel)?;
    let made = if let CanvasOp::Undo { redo } = op {
        board.undo(redo);
        None
    } else {
        let typing = if let CanvasOp::Text { card, .. } = op {
            Some(card as usize)
        } else {
            None
        };
        match typing {
            // (the text of the card that is edited, and of no other)
            Some(card)
                if board.editing.is_none()
                    || board.doc.nodes.get(card).map(|n| &n.id) != board.editing.as_ref() =>
            {
                return None;
            }
            Some(_) => {}
            None => board.typed_out(),
        }
        let op = op.into_core()?;
        // (what selects and begins changes nothing: there is no step to keep for it)
        let before = (!matches!(
            op,
            Op::Select(_) | Op::Edit(_) | Op::EndEdit | Op::StartLink { .. }
        ))
        .then(|| board.doc.clone());
        let made = board.apply(op);
        if let Some(before) = before.filter(|_| board.dirty) {
            board.changed(before, typing);
        }
        made
    };
    if std::mem::take(&mut board.dirty) {
        host.core.vault.edit_doc(rel);
    }
    made
}

/// The card at this place of the board, as its place in `CanvasView::cards`: of cards over
/// each other the one drawn last, a group only by its top strip.
pub(crate) fn card_at(host: &Host, rel: &Path, at: Point) -> Option<u32> {
    host.docs
        .canvases
        .get(rel)
        .filter(|_| !unreadable(host, rel))?
        .doc
        .card_at([at.x, at.y])
        .map(|i| i as u32)
}

/// The id of the arrow that passes this place of the board no further away than `within`
/// (in the units of the board), drawn at `zoom`.
pub(crate) fn arrow_at(
    host: &Host,
    rel: &Path,
    at: Point,
    zoom: f32,
    within: f32,
) -> Option<String> {
    let doc = &host
        .docs
        .canvases
        .get(rel)
        .filter(|_| !unreadable(host, rel))?
        .doc;
    doc.arrow_at([at.x, at.y], zoom_of(zoom), within)
        .map(|i| doc.edges[i].id.clone())
}
