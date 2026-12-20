//! The blocks of a note in the reading view, drawn only where they are in sight (PERFPLAN step
//! 3.3): the rows of a `sight::Sight`, each top-level block in the room `measure::Gauge` gives
//! it, kept for each scroll area (a pane, a window) by what the room is of (`ids`): the block's
//! lines, whether it is folded, the text of the note it embeds; which of the note's identical
//! lines it begins with where it shows content of its own; and for all of them the width, the
//! text size, the scale, the theme and what find marks. A block not measured yet takes a
//! guess, one row of text a line, which only the scroll bar shows.
//!
//! A block whose room is not sure (content of its own: a base, an embedded file, a PDF, a
//! sound; a picture whose header is not read yet) is looked at again in every frame, a lookup
//! of what it took where it was drawn or of its header: what it shows may come meanwhile,
//! which moves the blocks below it, and, above the view, the offset with them (the view stays
//! on its anchor). Where one is drawn higher or lower than its room, the frame is drawn again
//! at once with the room it took (`egui::Context::request_discard`). Pictures measured have
//! their headers read on the pool (`Gauge::ahead`). A block out of sight draws nothing, so it
//! loads nothing, runs no base and starts no raster; the viewers of the files it embeds are
//! kept as long as the note is shown (`media::keep_shown`, `files::keep_shown`).
//!
//! Live Preview's blocks are rows the same way (`Note::Live`, `Live`): each block it draws in a
//! `Ui` of its own (`md::render`), with the gap above it where it does not touch the one before,
//! measured by `Gauge::live_row`. The editor stands in the place of the blocks it covers; it is
//! drawn in every frame wherever it is, as high as it is: its room is the height it was last
//! drawn at, and where it is drawn at another (typed in, wrapped anew), the frame is drawn again
//! at once with that.
use super::measure::{self, Gauge, Room};
use super::{LIVE_GAP, Rx, Span, fold_end, is_image, spans, strip_block_id};
use crate::sight::{Ask, Plan, Rows, Sight};
use eframe::egui::{self, Rect, emath::GuiRounding as _};
use notes_core::md::doc::{Block, Kind, Marker};
use notes_core::md::live::Edit;
use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};

/// How many scroll areas the reading view keeps its rooms and view for (`let_go`): switched
/// back to, a note is where it was, its blocks measured.
const KEPT: usize = 32;

#[cfg(test)]
thread_local! {
    /// Where the view of the last reading view drawn is on the screen.
    pub(crate) static VIEW: std::cell::Cell<Rect> = const { std::cell::Cell::new(Rect::NOTHING) };
    /// Where the view of the last Live Preview drawn is on the screen.
    pub(crate) static LIVE_VIEW: std::cell::Cell<Rect> = const { std::cell::Cell::new(Rect::NOTHING) };
}

/// The order in which the `Kept` of all scroll areas were drawn.
static ORDER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Let go of what the scroll areas drawn longest ago keep, beyond `KEPT`.
pub(crate) fn let_go<K: Clone + Eq + std::hash::Hash>(kept: &mut HashMap<K, Kept>) {
    while kept.len() > KEPT {
        let oldest = kept
            .iter()
            .min_by_key(|(_, k)| k.rest.order)
            .map(|(at, _)| at.clone());
        if let Some(at) = oldest {
            kept.remove(&at);
        }
    }
}

/// What the reading view of a note keeps in one scroll area from frame to frame.
#[derive(Default)]
pub(crate) struct Kept {
    pub(crate) sight: Sight,
    pub(crate) rest: Rest,
}

/// What `Kept` holds beside the view.
#[derive(Default)]
pub(crate) struct Rest {
    /// what all rooms are of: the width, the text size, the scale, the theme, find's query
    of: u64,
    /// the rooms of the blocks, by what each is of (`keys`), and the files those that look
    /// any up depend on (`measure::Dep`), looked at again where files changed (`changes`)
    rooms: HashMap<u64, Room>,
    deps: HashMap<u64, Vec<measure::Dep>>,
    changes: u64,
    /// a button is held in this frame: nothing let go of or measured again (`Kept::begin`)
    held: bool,
    /// whether a block may take the keyboard's focus (`takes_focus`), by the same
    focus: HashMap<u64, bool>,
    /// what each block of the note is (`ids`), and what its room is of, as the last frame had
    /// them
    ids: Vec<u64>,
    keys: Vec<u64>,
    /// which block each is, carried across changes (`carried`): what egui keeps of its
    /// widgets hangs on it; of those drawn, of all (by their lines, `texts`), the last given
    uids: Vec<u64>,
    texts: Vec<u64>,
    carried: Vec<u64>,
    next: u64,
    /// the blocks drawn in the last frame, with their rooms
    drawn: Vec<(usize, Rect)>,
    /// the scroll area as drawing finds it (`measure::place_of`)
    place: Option<egui::Id>,
    /// how much wider the column is than the width it was asked for, as drawing found it
    fix: f32,
    /// when it was last drawn, in the order of all (`ORDER`)
    order: u64,
    /// how high Live Preview's editor was last drawn, in points (its room)
    edit: Option<f32>,
}

/// The rows of a note's view, as `Kept` places and draws them.
#[derive(Clone, Copy)]
pub(crate) enum Note<'a> {
    /// the reading view: the blocks `md::unfolded` gives, each drawn by `md::draw_block`
    Reading(&'a [Block<'a>]),
    /// Live Preview: its blocks and its editor (`Live`)
    Live(&'a Live),
}

/// The rows of Live Preview, in the order it draws them: each block (`md::blocks`) from the
/// body on that no fold hides, with the gap (`LIVE_GAP`) above it where it does not touch the
/// one before, and in the place of the blocks the editor covers, the editor (before them all
/// where it covers none, below the last where none comes after it).
pub(crate) struct Live {
    /// the lines of each row (the editor's: those it holds), and whether the gap is above it
    pub(crate) spans: Vec<(usize, usize)>,
    pub(crate) gaps: Vec<bool>,
    /// the lines the editor holds, the row it is, and whether it takes the keys in this
    /// frame (opened, by a click or a key: its cursor is brought into the view)
    pub(crate) editing: Option<Edit>,
    pub(crate) edit: Option<usize>,
    pub(crate) opening: bool,
    /// all blocks of the note (`md::blocks`, those a fold hides too), and the line its body
    /// begins at (below the properties)
    pub(crate) blocks: Vec<(usize, usize)>,
    pub(crate) body: usize,
}

impl Live {
    /// The rows of the note `lines` (its body from line `body` on), those a fold hides
    /// (`hidden`, by their first line) left out, with the editor holding `editing` (`opening`:
    /// it takes the keys in this frame).
    pub(crate) fn new(
        lines: &[&str],
        body: usize,
        hidden: impl Fn(usize) -> bool,
        (editing, opening): (Option<Edit>, bool),
    ) -> Live {
        let blocks = super::blocks(lines);
        let mut live = Live {
            spans: vec![],
            gaps: vec![],
            editing,
            edit: None,
            opening,
            blocks: vec![],
            body,
        };
        let editor = |live: &mut Live, ed: Edit| {
            if live.edit.is_none() {
                live.edit = Some(live.spans.len());
                live.spans.push((ed.start, ed.end()));
                live.gaps.push(false);
            }
        };
        let mut prev_end = 0;
        for &(s, e) in (blocks.iter()).filter(|(s, _)| *s >= body && !hidden(*s)) {
            if let Some(ed) = editing {
                if ed.covers((s, e)) {
                    editor(&mut live, ed);
                    prev_end = e;
                    continue;
                }
                if s >= ed.end() {
                    editor(&mut live, ed);
                }
            }
            live.gaps.push(s > prev_end && prev_end > 0);
            live.spans.push((s, e));
            prev_end = e;
        }
        if let Some(ed) = editing {
            editor(&mut live, ed);
        }
        live.blocks = blocks;
        live
    }
}

impl<'a> Note<'a> {
    pub(crate) fn len(self) -> usize {
        match self {
            Note::Reading(blocks) => blocks.len(),
            Note::Live(live) => live.spans.len(),
        }
    }

    /// The line row `k` begins at.
    pub(crate) fn line(self, k: usize) -> usize {
        match self {
            Note::Reading(blocks) => blocks[k].line,
            Note::Live(live) => live.spans[k].0,
        }
    }

    /// The lines row `k` is of: a block of the reading view up to the next one (its blank
    /// lines are blocks of their own), a row of Live Preview its own.
    fn lines(self, k: usize, rx: &Rx) -> (usize, usize) {
        match self {
            Note::Reading(blocks) => {
                let end = blocks.get(k + 1).map_or(rx.lines.len(), |b| b.line);
                (blocks[k].line, end)
            }
            Note::Live(live) => live.spans[k],
        }
    }

    /// The row of Live Preview's editor.
    fn edit(self) -> Option<usize> {
        match self {
            Note::Reading(_) => None,
            Note::Live(live) => live.edit,
        }
    }

    /// The gap above row `k`, in points.
    fn gap(self, k: usize, rx: &Rx) -> f32 {
        match self {
            Note::Live(live) if live.gaps[k] => rx.size * LIVE_GAP,
            _ => 0.0,
        }
    }

    /// Whether row `k` may show content of its own (an embed, a base, a picture, either way
    /// written and in either mode, also within a paragraph): what it took where it was drawn
    /// is kept for each of the note's identical lines.
    fn own(self, k: usize, rx: &Rx) -> bool {
        let (s, e) = self.lines(k, rx);
        let lines = &rx.lines[s..e];
        // (a base as the parser takes it, however its fence is written)
        let base = || match self {
            Note::Reading(blocks) => matches!(blocks[k].kind, Kind::Base(_)),
            Note::Live(_) => (self.blocks(k, rx).iter()).any(|b| matches!(b.kind, Kind::Base(_))),
        };
        lines.iter().any(|l| l.contains("!["))
            || (lines.iter().any(|l| l.contains("base")) && base())
    }

    /// The blocks of row `k` (`md::render` draws a row of Live Preview as those).
    fn blocks(self, k: usize, rx: &Rx<'a>) -> Vec<Block<'a>> {
        match self {
            Note::Reading(blocks) => vec![blocks[k].clone()],
            Note::Live(live) => {
                let (s, e) = live.spans[k];
                notes_core::md::doc::parse(&rx.lines[s..e], s)
            }
        }
    }

    /// The first line and the lines of each block of the note, those a fold hides too (what
    /// `carried` carries identities by).
    fn all(self, rx: &Rx) -> Vec<(usize, u64)> {
        let hash = |s: usize, e: usize| {
            let mut h = DefaultHasher::new();
            rx.lines.get(s..e).hash(&mut h);
            (s, h.finish())
        };
        match self {
            Note::Reading(blocks) => {
                let f = blocks.first().map_or(rx.lines.len(), |b| b.line);
                let all = notes_core::md::doc::parse(&rx.lines[f..], f);
                (all.iter().enumerate())
                    .map(|(k, b)| hash(b.line, all.get(k + 1).map_or(rx.lines.len(), |b| b.line)))
                    .collect()
            }
            Note::Live(live) => (live.blocks.iter()).map(|&(s, e)| hash(s, e)).collect(),
        }
    }
}

/// The rows as the rows of a `Sight`.
struct Blocks<'a> {
    note: Note<'a>,
    keys: &'a [u64],
    rooms: &'a mut HashMap<u64, Room>,
    deps: &'a mut HashMap<u64, Vec<measure::Dep>>,
    gauge: &'a Gauge<'a>,
    rx: &'a Rx<'a>,
    width: f32,
    ppp: f32,
    /// the room of Live Preview's editor, as it was last drawn
    edit: Option<f32>,
}

impl Blocks<'_> {
    /// The room of row `k` measured, and the files it looked up.
    fn take(&mut self, k: usize) {
        let from = self.gauge.mark();
        let room = match self.note {
            Note::Reading(blocks) => self.gauge.one(&blocks[k], self.rx, self.width),
            Note::Live(live) => {
                let gap = self.note.gap(k, self.rx);
                (self.gauge).live_row(live.spans[k], gap, self.rx, self.width)
            }
        };
        let (key, deps) = (self.keys[k], self.gauge.looked(from));
        self.rooms.insert(key, room);
        if deps.is_empty() {
            self.deps.remove(&key);
        } else {
            self.deps.insert(key, deps);
        }
    }
}

impl Rows for Blocks<'_> {
    fn len(&self) -> usize {
        self.note.len()
    }

    fn room(&self, k: usize) -> i64 {
        let edit = self.edit.filter(|_| self.note.edit() == Some(k));
        if let Some(h) = edit {
            return crate::sight::pixels(h, self.ppp);
        }
        if let Some(room) = self.rooms.get(&self.keys[k]) {
            return room.px as i64;
        }
        if let Note::Reading(blocks) = self.note
            && matches!(blocks[k].kind, Kind::Blank)
        {
            return 0;
        }
        let (s, e) = self.note.lines(k, self.rx);
        let row = self.rx.size * 1.5;
        let guess = row * e.saturating_sub(s).max(1) as f32 + self.note.gap(k, self.rx);
        crate::sight::pixels(guess, self.ppp)
    }

    fn measured(&self, k: usize) -> bool {
        // (the editor's room is what it took where it was drawn, a guess until it is)
        self.note.edit() == Some(k) || self.rooms.contains_key(&self.keys[k])
    }

    fn measure(&mut self, _: &egui::Ui, k: usize) {
        if !self.measured(k) {
            self.take(k);
        }
    }
}

/// What each row is, as far as its room goes: its lines, whether it is folded, the gap above
/// it, the text of the notes it embeds (the files it looks up are its `deps`); Live Preview's
/// editor is the editor. Identical rows are the same.
fn ids(note: Note, rx: &Rx) -> Vec<u64> {
    (0..note.len())
        .map(|k| {
            let mut h = DefaultHasher::new();
            if note.edit() == Some(k) {
                "editor".hash(&mut h);
                return h.finish();
            }
            let (s, e) = note.lines(k, rx);
            rx.lines.get(s..e).hash(&mut h);
            rx.folded.contains(&s).hash(&mut h);
            note.gap(k, rx).to_bits().hash(&mut h);
            let embeds = (rx.lines.get(s..e).unwrap_or_default().iter()).any(|l| l.contains("!["));
            for b in note.blocks(k, rx).iter().filter(|_| embeds) {
                if let Kind::Embed { file, .. } = &b.kind
                    && let Some(rel) = (rx.resolve)(file)
                    && rel.extension().is_some_and(|e| e == "md")
                {
                    rx.texts.text(&rel).hash(&mut h);
                }
            }
            h.finish()
        })
        .collect()
}

/// What the room of each row is of, beside what all are of (its `ids`): for one with content
/// of its own, also how many lines above it are the same as its first (`Rx::same`: what it
/// took where it was drawn is kept for each of them).
fn keys(note: Note, ids: &[u64], rx: &Rx) -> Vec<u64> {
    (ids.iter().enumerate())
        .map(|(k, id)| {
            if note.edit() != Some(k) && note.own(k, rx) {
                let mut h = DefaultHasher::new();
                (id, rx.same.get(note.line(k))).hash(&mut h);
                h.finish()
            } else {
                *id
            }
        })
        .collect()
}
/// How many blocks are the same from the first on and from the last back, between the blocks
/// that were (`old`, by `ids`) and those that are (`new`): what changed is between.
fn ends(old: &[u64], new: &[u64]) -> (usize, usize) {
    let before = old.iter().zip(new).take_while(|(o, n)| o == n).count();
    let after = (old[before..].iter().rev())
        .zip(new[before..].iter().rev())
        .take_while(|(o, n)| o == n)
        .count();
    (before, after)
}

/// What each block that is (`new`, by `texts`) is the same block as, among those that were
/// (`old`, which were `uids`), for what egui keeps of its widgets (a fold, a checkbox, the
/// scroll of an embed): those before and after what changed are those they were; in what
/// changed, the n-th block of a text the n-th of that text there (two identical blocks that
/// swap places are the same, each where it is), another the one that stood where it stands
/// (the block edited), if that one is no other's; else a new one (`next`).
fn carried(old: &[u64], uids: &[u64], new: &[u64], next: &mut u64) -> Vec<u64> {
    let (before, after) = ends(old, new);
    let (end, now) = (old.len() - after, new.len() - after);
    let mut out: Vec<Option<u64>> = vec![None; new.len()];
    out[..before]
        .iter_mut()
        .zip(&uids[..before])
        .for_each(|(o, u)| *o = Some(*u));
    (out[now..].iter_mut().zip(&uids[end..])).for_each(|(o, u)| *o = Some(*u));
    let mut free: HashMap<u64, std::collections::VecDeque<u64>> = HashMap::new();
    for k in before..end {
        free.entry(old[k]).or_default().push_back(uids[k]);
    }
    let mut taken = HashSet::new();
    for k in before..now {
        out[k] = free.get_mut(&new[k]).and_then(|q| q.pop_front());
        taken.extend(out[k]);
    }
    for k in before..now {
        let there = (k < end).then(|| uids[k]).filter(|u| !taken.contains(u));
        if out[k].is_none()
            && let Some(u) = there
        {
            out[k] = Some(u);
            taken.insert(u);
        }
    }
    (out.into_iter())
        .map(|u| {
            u.unwrap_or_else(|| {
                *next += 1;
                *next
            })
        })
        .collect()
}

/// Whether the block `b` may hold something that takes the keyboard's focus (a link, a tag, a
/// fold's arrow, a checkbox, what an embed shows): drawn next to the one that has it, so that
/// Tab and Shift+Tab reach what they reached. (More rather than fewer.)
pub(crate) fn takes_focus(b: &Block, rx: &Rx) -> bool {
    let links = |s: &str| {
        (spans(strip_block_id(s)).iter())
            .any(|sp| matches!(sp, Span::Wiki(..) | Span::Url(..) | Span::Tag(_)))
    };
    let folds = || rx.depth == 0 && !rx.lines.is_empty() && fold_end(rx.lines, b.line) > b.line + 1;
    match &b.kind {
        Kind::Heading { text, .. } => folds() || links(text),
        Kind::Item { marker, text, .. } => {
            folds() || matches!(marker, Marker::Task(_)) || links(text)
        }
        Kind::Text(t) | Kind::Quote(t) => links(t),
        Kind::Footnote { text, .. } => links(text),
        Kind::Callout { body, .. } => !body.is_empty(),
        Kind::Table(rows) => rows.iter().flatten().any(|c| links(c)),
        Kind::Embed { file, .. } => !is_image(file),
        Kind::Base(_) => rx.base.is_some(),
        _ => false,
    }
}

/// How far the editor may be drawn higher or lower than its room and keep it, in points: what
/// egui's rounding of places far down leaves (`measure::Room::bound`), not a row.
const EDIT_SLACK: f32 = 0.25;

impl Kept {
    /// Before the scroll area is entered in `ui`: the rows of the note (`note`, drawn with
    /// `rx`) measured that the view needs, in a column `width` wide with `style`, in the scroll
    /// area `area`; the row with the line `to` (a jump to a heading, a match of find) put at
    /// the top of the view.
    pub(crate) fn begin(
        &mut self,
        ui: &egui::Ui,
        note: Note,
        rx: &Rx,
        (width, style): (f32, &egui::Style),
        (to, area): (Option<usize>, egui::Id),
    ) -> Plan {
        let Kept { sight, rest } = self;
        let ctx = ui.ctx();
        #[cfg(test)]
        match note {
            Note::Reading(_) => VIEW.set(ui.available_rect_before_wrap()),
            Note::Live(_) => LIVE_VIEW.set(ui.available_rect_before_wrap()),
        }
        rest.order = ORDER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let ppp = ctx.pixels_per_point();
        let width = width + rest.fix;
        let mut of = DefaultHasher::new();
        (width.to_bits(), ppp.to_bits(), rx.size.to_bits()).hash(&mut of);
        (style.visuals.dark_mode, super::find_q()).hash(&mut of);
        let of = of.finish();
        // (another width, zoom, text size or theme: measured anew in this frame, a button
        // held or not, as `search::List` does (R4: a sidebar's edge dragged reflows what is
        // in sight); but while a button is held no room is let go of for a file, nor one not
        // sure measured again: what is in sight stays under the pointer, the length as it is,
        // until the button is let go of)
        let held = ui.input(|i| i.pointer.any_down() || i.pointer.any_released());
        rest.held = held;
        let mut invalid = of != rest.of;
        if invalid {
            rest.rooms.clear();
            rest.deps.clear();
            rest.of = of;
        }
        if note.edit().is_none() {
            rest.edit = None;
        }
        // (a file changed, came or went: the rooms that looked it up let go of)
        let changes = crate::files::changes();
        if changes != rest.changes && !held {
            rest.changes = changes;
            let gone: Vec<u64> = (rest.deps.iter())
                .filter(|(_, deps)| !measure::holds(deps, rx))
                .map(|(k, _)| *k)
                .collect();
            for k in &gone {
                rest.rooms.remove(k);
                rest.deps.remove(k);
            }
            invalid |= !gone.is_empty();
        }
        let len = note.len();
        let ids = ids(note, rx);
        let keys = keys(note, &ids, rx);
        if keys != rest.keys {
            // (other rows: the view stays on the one at its top, `moved`)
            // (else the row there where it stood: the one after what was taken out)
            // (which block each is, carried over all blocks of the note, those a fold hides
            // too: one shown again is the one it was; the editor is the first it holds)
            let all = note.all(rx);
            let texts: Vec<u64> = all.iter().map(|a| a.1).collect();
            let all_uids = carried(&rest.texts, &rest.carried, &texts, &mut rest.next);
            let of: HashMap<usize, u64> = (all.iter().map(|a| a.0))
                .zip(all_uids.iter().copied())
                .collect();
            let uids: Vec<u64> = (0..len)
                .map(|k| {
                    of.get(&note.line(k)).copied().unwrap_or_else(|| {
                        rest.next += 1;
                        rest.next
                    })
                })
                .collect();
            (rest.texts, rest.carried) = (texts, all_uids);
            // (where the view begins above the rows, in the head, it keeps its offset: none)
            let k = (sight.begins_in())
                .filter(|a| *a < rest.uids.len() && !ids.is_empty())
                .map(|a| {
                    let (before, after) = ends(&rest.ids, &ids);
                    let now = ids.len() - after;
                    (uids.iter().position(|u| *u == rest.uids[a]))
                        .unwrap_or(a.clamp(before, now.max(before + 1) - 1).min(ids.len() - 1))
                });
            rest.uids = uids;
            sight.remap(k);
            sight.others();
            rest.drawn.clear();
            if rest.rooms.len() > 2 * keys.len() + 64 {
                let now: HashSet<&u64> = keys.iter().collect();
                rest.rooms.retain(|k, _| now.contains(k));
                rest.focus.retain(|k, _| now.contains(k));
            }
            rest.keys = keys;
        }
        rest.ids = ids;
        let gauge = Gauge::new(ctx, style, rest.place.unwrap_or(egui::Id::NULL)).ahead();
        let mut near = rest.near(ui, note, rx);
        // (the editor is drawn wherever it is: egui lets go of the focus of a widget not drawn)
        near.extend(note.edit());
        // (a line before the rows, in the properties (find's match there): the head brought
        // into view, the view at its top, as it has no finer place)
        let head = to.is_some_and(|l| len == 0 || l < note.line(0));
        let row = (to.filter(|_| !head)).map(|l| match note {
            Note::Reading(blocks) => blocks.partition_point(|b| b.line <= l).saturating_sub(1),
            // (the row that holds the line; on a blank line, the one after it)
            Note::Live(live) => live.spans.partition_point(|(_, e)| *e <= l),
        });
        let mut rows = Blocks {
            note,
            keys: &rest.keys,
            rooms: &mut rest.rooms,
            deps: &mut rest.deps,
            gauge: &gauge,
            rx,
            width,
            ppp,
            edit: rest.edit,
        };
        // (a room not sure, looked at again: what it shows may have come since)
        for k in 0..len {
            if !held && rows.rooms.get(&rows.keys[k]).is_some_and(|r| !r.sure) {
                rows.take(k);
            }
        }
        // (Live Preview's editor opened out of sight, by a key: near the view (no farther than
        // two views from the row at its top, by the rooms as they are), the rows between
        // measured, so that its cursor, brought into the view (`complete::editor`), is where
        // the editor is once all are; farther (Cmd+Down), put at the top of the view as a jump
        // is, the rows between measured by the time a frame has)
        let mut row = row;
        if let (Note::Live(live), Some(e), None) = (note, note.edit(), row)
            && live.opening
        {
            let a = sight.anchor().unwrap_or(0);
            let view = (ui.available_rect_before_wrap().height() * ppp) as i64;
            let between: i64 = (a.min(e)..a.max(e)).map(|k| rows.room(k)).sum();
            if between <= 2 * view {
                (a.min(e)..a.max(e)).for_each(|k| rows.measure(ui, k));
            } else {
                row = Some(e);
            }
        }
        // (a jump in Live Preview: to the block, below the gap above it, as it put the block
        // at the top of the view where every block was drawn)
        let within = (row.filter(|k| *k < len))
            .map_or(0, |k| (note.gap(k, rx).round_ui() * ppp).floor() as i64);
        let ask = Ask {
            row,
            within,
            offset: head.then_some(0.0),
            area: Some(area),
            invalid,
            near,
            stick: false,
        };
        sight.begin(ui, &mut rows, ask)
    }
}

impl Rest {
    /// The rows drawn wherever they are: the one that has the keyboard's focus (egui lets go
    /// of a focus it does not see; found by the band of the view its room covers, which all a
    /// row draws is in, a fold's arrow left of it too), and in a frame where Tab or an arrow
    /// key moves it, the first and the last that may take it and those before and after the
    /// one that has it (egui gives it to the next one drawn, or the nearest drawn that way).
    /// (Not those a text selection reaches over: egui lets go of a selection one of whose ends
    /// is out of the view, drawn or not, so they are all in sight.)
    fn near(&mut self, ui: &egui::Ui, note: Note, rx: &Rx) -> Vec<usize> {
        let len = note.len();
        let mut near = vec![];
        let ctx = ui.ctx();
        // (the row that has the focus, as the pass before drew it)
        let focused = ctx
            .memory(|m| m.focused())
            .and_then(|id| ctx.read_response(id));
        let had = (focused.and_then(|r| {
            let y = r.rect.center().y;
            (self.drawn.iter())
                .find(|(_, d)| d.y_range().contains(y))
                .map(|d| d.0)
        }))
        .filter(|f| *f < len);
        near.extend(had);
        let arrow = |i: &egui::InputState| {
            use egui::Key::{ArrowDown, ArrowLeft, ArrowRight, ArrowUp};
            had.is_some()
                && i.modifiers.is_none()
                && [ArrowUp, ArrowDown, ArrowLeft, ArrowRight]
                    .iter()
                    .any(|k| i.key_pressed(*k))
        };
        // (not where Live Preview's editor has it: it keeps it, its keys move its cursor)
        let editor = had.is_some() && had == note.edit();
        if !editor && ui.input(|i| i.key_pressed(egui::Key::Tab) || arrow(i)) {
            let (keys, focus) = (&self.keys, &mut self.focus);
            let mut takes = |k: usize| {
                *(focus.entry(keys[k])).or_insert_with(|| {
                    note.edit() != Some(k) && note.blocks(k, rx).iter().any(|b| takes_focus(b, rx))
                })
            };
            near.extend((0..len).find(|k| takes(*k)));
            near.extend((0..len).rfind(|k| takes(*k)));
            if let Some(f) = had {
                near.extend((0..f).rfind(|k| takes(*k)));
                near.extend((f + 1..len).find(|k| takes(*k)));
            }
        }
        near
    }

    /// Inside the scroll area: the rows of `note` in sight (and those near, `Plan::rows`)
    /// drawn with `rx` by `draw` (which gives how far down it took the cursor), each in its
    /// room from the cursor of `ui`, the column, down, in a `Ui` whose widgets have ids of the
    /// block it is (`carried`). The width the rows were measured at (`width`, with `style`) is
    /// checked against the column's.
    pub(crate) fn rows(
        &mut self,
        ui: &mut egui::Ui,
        plan: &mut Plan,
        note: Note,
        rx: &Rx,
        (width, style): (f32, &egui::Style),
        mut draw: impl FnMut(&mut egui::Ui, usize) -> f32,
    ) {
        let place = measure::place_of(ui);
        self.place = Some(place);
        let ctx = ui.ctx().clone();
        let now = ui.available_width();
        if now != width + self.fix {
            // (another width than reckoned: measured anew at this one, and reckoned so next;
            // those in sight measured before they are placed)
            self.fix = now - width;
            self.rooms.clear();
            self.deps.clear();
            self.of = 0;
            let gauge = Gauge::new(&ctx, style, place).ahead();
            let mut rows = Blocks {
                note,
                keys: &self.keys,
                rooms: &mut self.rooms,
                deps: &mut self.deps,
                gauge: &gauge,
                rx,
                width: now,
                ppp: ctx.pixels_per_point(),
                edit: self.edit,
            };
            plan.remeasure(ui, &mut rows);
        }
        let (rooms, keys, uids) = (&self.rooms, &self.keys, &self.uids);
        let (drawn, edit) = (&mut self.drawn, &mut self.edit);
        drawn.clear();
        // (each block as high as the column lets it be, as where all are drawn: what sizes
        // itself to the room it has, a PDF's view, is not held to the room it waits in)
        let (bottom, held) = (ui.max_rect().bottom(), self.held);
        plan.rows(ui, |ui, k, room| {
            // (Live Preview drew each block in a `Ui::scope`, whose room never ends above it)
            let end = match note {
                Note::Reading(_) => bottom,
                Note::Live(_) => bottom.max(room.top()),
            };
            let at = egui::UiBuilder::new()
                .scope_id(ui.make_persistent_id(("block", uids[k])))
                .max_rect(Rect::from_min_max(room.min, egui::pos2(room.right(), end)));
            let h = ui.scope_builder(at, |ui| draw(ui, k)).inner;
            // (as `measure::check`: not in a pass egui sizes or throws away, a table's first;
            // nor while a button is held, when rooms are kept as they were, `Kept::begin`)
            let sized = ui.is_sizing_pass() || ui.ctx().will_discard();
            if note.edit() == Some(k) {
                // (the editor, as high as it is: where that is not its room, the frame drawn
                // again with the room it took before anything is shown over what follows)
                if edit.is_none_or(|e| (e - h).abs() > EDIT_SLACK) {
                    *edit = Some(h);
                    if !sized {
                        ui.ctx().request_discard("the editor took another room");
                    }
                }
            } else if let Some(room) = rooms.get(&keys[k]).filter(|_| !sized && !held) {
                if !room.sure && !measure::keeps_to(*room, h) {
                    // (its content came, or went: drawn again with the room it took, before
                    // anything is shown over the blocks after it)
                    ui.ctx()
                        .request_discard("a block took another room than it had");
                }
                debug_assert!(
                    !room.sure || measure::keeps_to(*room, h),
                    "line {} drawn {h} high, {room:?}",
                    note.line(k),
                );
                #[cfg(test)]
                {
                    let kind = match note {
                        Note::Reading(blocks) => measure::kind_name(&blocks[k].kind),
                        Note::Live(_) => "live".to_string(),
                    };
                    measure::CHECKED.with(|c| c.borrow_mut().push((kind, h, *room)));
                }
            }
            drawn.push((k, room));
        });
        // (what is drawn after the rows has the ids it has where all are drawn: each row
        // drawn takes one of the column's)
        ui.skip_ahead_auto_ids(note.len() - drawn.len());
    }
}
