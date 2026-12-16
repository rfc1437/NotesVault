//! The functions of the `vault` module on canvases (`.canvas`, JSON Canvas): reading one,
//! making one, and adding cards and arrows. What a canvas holds and the app does not know
//! is kept as it is (`notes_core::canvas::Doc`), and a canvas open in a tab shows the change.
use super::{Args, Raise, doc_text, listed, make, of_kind, rewrite};
use crate::run::Call;
use notes_core::app::Core;
use notes_core::canvas::{Doc, Edge, Node, canvas_doc, new_id};
use notes_core::paths::rel_str;
use notes_core::vault::{Docs, Effect};
use serde_json::{Map, Value};
use std::path::Path;

/// The gap between a new card and the cards above it.
const GAP: f32 = 40.0;

/// The canvas at `rel`, as it is shown or as on disk, and the text it was read from: what
/// a change of it is written for (`save`).
fn load(core: &Core, rel: &Path, docs: &dyn Docs) -> Result<(Doc, String), Raise> {
    of_kind(core, rel, "canvas")?;
    let text = doc_text(core, rel, docs)?;
    let doc = canvas_doc(&text).ok_or_else(|| {
        (
            "ValueError",
            format!("'{}' could not be read as a canvas", rel_str(rel)),
        )
    })?;
    Ok((doc, text))
}

/// Write `doc`, the canvas at `rel` as it was read from `base` and changed since.
fn save(
    core: &mut Core,
    rel: &Path,
    doc: &Doc,
    base: &str,
    docs: &mut dyn Docs,
    out: &mut Vec<Effect>,
) -> Result<(), Raise> {
    let text = serde_json::to_string_pretty(doc).map_err(|e| ("ValueError", e.to_string()))?;
    rewrite(core, rel, &text, base, docs, out)
}

/// Answer the call, where it is one of a canvas; none: it is not.
pub(super) fn serve(
    core: &mut Core,
    call: &Call,
    docs: &mut dyn Docs,
    out: &mut Vec<Effect>,
) -> Option<Result<Value, Raise>> {
    Some(match call.name.as_str() {
        "canvas" => canvas(core, call, docs),
        "create_canvas" => create(core, call, docs, out),
        "canvas_add" => add(core, call, docs, out),
        "canvas_connect" => connect(core, call, docs, out),
        _ => return None,
    })
}

fn canvas(core: &Core, call: &Call, docs: &dyn Docs) -> Result<Value, Raise> {
    let rel = Args::new(call, &["path"])?.path("path")?;
    serde_json::to_value(load(core, &rel, docs)?.0).map_err(|e| ("ValueError", e.to_string()))
}

fn create(
    core: &mut Core,
    call: &Call,
    docs: &mut dyn Docs,
    out: &mut Vec<Effect>,
) -> Result<Value, Raise> {
    let rel = Args::new(call, &["path"])?.path("path")?;
    if !rel
        .extension()
        .is_some_and(|x| x.eq_ignore_ascii_case("canvas"))
    {
        return Err((
            "ValueError",
            "create_canvas(): the path must end in .canvas".to_string(),
        ));
    }
    make(core, &rel, "{\"nodes\":[],\"edges\":[]}", docs, out)
}

fn add(
    core: &mut Core,
    call: &Call,
    docs: &mut dyn Docs,
    out: &mut Vec<Effect>,
) -> Result<Value, Raise> {
    let a = Args::new(
        call,
        &[
            "path", "text", "file", "url", "label", "x", "y", "width", "height", "color",
        ],
    )?;
    let rel = a.path("path")?;
    let (mut doc, base) = load(core, &rel, docs)?;
    let (text, url, label, color) = (
        a.opt_str("text")?,
        a.opt_str("url")?,
        a.opt_str("label")?,
        a.opt_str("color")?,
    );
    let file = a.opt_str("file")?.map(super::rel_arg).transpose()?;
    if let Some(file) = &file {
        listed(core, file)?;
    }
    // what the card is, and how large where the script does not say
    let kind = match (text, &file, url, label) {
        (Some(_), None, None, _) => "text",
        (None, Some(_), None, _) => "file",
        (None, None, Some(_), _) => "link",
        (None, None, None, Some(_)) => "group",
        _ => {
            return Err((
                "ValueError",
                "canvas_add(): one of text, file and url, or a label alone for a group".to_string(),
            ));
        }
    };
    let size = notes_core::canvas::default_size(kind);
    let num = |name: &str, or: f32| a.opt_num(name).map(|n| n.map_or(or, |n| n as f32));
    // (where it does not say where: under all the cards, at their left edge)
    let left = doc
        .nodes
        .iter()
        .map(|n| n.x)
        .reduce(f32::min)
        .unwrap_or(0.0);
    let under = doc
        .nodes
        .iter()
        .map(|n| n.y + n.height + GAP)
        .reduce(f32::max)
        .unwrap_or(0.0);
    let node = Node {
        text: text.map(str::to_string),
        file: file.as_deref().map(rel_str),
        url: url.map(str::to_string),
        label: label.map(str::to_string),
        color: color.map(str::to_string),
        ..Node::new(
            kind,
            [num("x", left)?, num("y", under)?],
            [num("width", size[0])?, num("height", size[1])?],
        )
    };
    let id = node.id.clone();
    doc.nodes.push(node);
    save(core, &rel, &doc, &base, docs, out)?;
    Ok(Value::String(id))
}

fn connect(
    core: &mut Core,
    call: &Call,
    docs: &mut dyn Docs,
    out: &mut Vec<Effect>,
) -> Result<Value, Raise> {
    let a = Args::new(call, &["path", "from_card", "to_card", "label", "color"])?;
    let rel = a.path("path")?;
    let (mut doc, base) = load(core, &rel, docs)?;
    let (from, to) = (a.str("from_card")?, a.str("to_card")?);
    for id in [from, to] {
        if !doc.nodes.iter().any(|n| n.id == id) {
            return Err((
                "ValueError",
                format!("canvas_connect(): '{}' has no card '{id}'", rel_str(&rel)),
            ));
        }
    }
    let edge = Edge {
        id: new_id(),
        from_node: from.to_string(),
        to_node: to.to_string(),
        from_side: None,
        to_side: None,
        color: a.opt_str("color")?.map(str::to_string),
        label: a.opt_str("label")?.map(str::to_string),
        extra: Map::new(),
    };
    let id = edge.id.clone();
    doc.edges.push(edge);
    save(core, &rel, &doc, &base, docs, out)?;
    Ok(Value::String(id))
}
