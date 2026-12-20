//! The rows of a vertical scroll area drawn only where they are in sight (PERFPLAN steps 2.5
//! and 3.3): the results of Search (`search::List`) and the blocks of a note in the reading
//! view and in Live Preview (`md::rows`). The others are passed over in the room they take.
//!
//! That room is a function of the row, the width and the scale alone (`Rows::room`): as
//! measured, or, until it is, a guess, taken up to a whole number of the screen's pixels
//! (`pixels`). It is never read back from where drawing ended. Places and the offset are
//! counted in whole pixels below the pixel egui puts the top of its content on (as egui
//! rounds an offset), so every row begins on a pixel, sums are exact at any length, and a row
//! that does not move among the rows does not move on the screen by any part of a pixel.
//! Above the rows a scroll area may hold what is drawn as it comes (a note's title and its
//! properties: `head`), below them more (`tail`); both are taken as the frame before drew
//! them. In every frame, before the scroll area is entered (`Sight::begin`):
//! 1. the row at the top of the view (`Anchor`: which, and how many pixels into it the view
//!    begins) and every row down to the bottom of the view have their real rooms at this
//!    frame's width and scale (where the view reaches the end, those up from the end too);
//! 2. where the view begins (the offset handed to egui) follows from those: the anchor stays
//!    where it is, unless the end of the content is above the bottom of the view (then the end
//!    is at the bottom); never past either end of the content handed in the same frame. Where
//!    the offset is beyond the bounds egui keeps from the frame before (the rows grew above
//!    the view), egui's springs past the ends are off for that frame (else it would spring
//!    back from an offset it takes for an overscroll). Nothing is carried to the next frame
//!    but the anchor;
//! 3. the length handed changes only by rows measured, and while a button is held only below
//!    the view (the rows below it take their places from the end as it was when the button
//!    was pressed, for the same rows: other rows lift that).
//!
//! While egui moves the view by itself toward an offset (`Motion::aimed`: it springs back
//! from past an end, or heads for an offset it was given, as when a click puts a text's
//! cursor in view), no offset is handed and nothing above the view is measured: what it heads
//! for stays where it was. Where it only coasts (a velocity), the anchor is kept as at rest,
//! the velocity left as it is. Anything that makes the rooms others (the rows, the width, the
//! zoom) ends egui's motion (`stop`) and brings the view onto the anchor within the new rows
//! in the same frame.
//!
//! A view the user put at the end of the content follows the end. One that sticks to it
//! (`Ask::stick`, the agent's transcript) is there from its first frame, also while the content
//! fits, and stays there while the rooms or what is below the rows change.
//!
//! Rows are measured a few milliseconds a frame besides (`BUDGET`; a count of rows in a test,
//! `ROWS`; at least one a frame), once all in sight is,
//! nearest the view first, in frames asked of egui until all are (not while a button is
//! held): a long note is never measured whole in one frame.
//!
//! What is above and below the rows (`head`, `tail`) is reckoned with as the frame before drew
//! it; where drawing finds it other (the first frame, properties that came), the frame is
//! drawn again at once with it (`egui::Context::request_discard`), a row asked for asked
//! again: no frame is shown with the rows placed for another head or foot. Where the view was moved
//! (a wheel, the thumb, a key, egui's own motion), the anchor is taken anew from where egui
//! put it.
use eframe::egui::{self, Rect, Vec2};

/// How much of a pixel a room may reach past a whole number of pixels and still take that
/// number (what sums of `f32` points leave: a room of 57.5 points at 120 % is 69 pixels).
/// No more: egui lays texts out in 1/32 of a point, which leaves real rooms a few 1/128 of a
/// pixel past a whole number (at 125 %: 132.8125 points are 166.016 pixels); a row drawn
/// past its room makes egui's content, and its largest offset, longer than the rows.
const SLACK: f64 = 1.0 / 1024.0;

/// `points` taken up to a whole number of pixels at `ppp` pixels a point.
pub(crate) fn pixels(points: f32, ppp: f32) -> i64 {
    (points as f64 * ppp as f64 - SLACK).ceil() as i64
}

/// The width the content of a vertical scroll area takes in `ui` (as `ScrollArea::show`
/// makes it: the room left, its edges at whole pixels, less the content's margin).
pub(crate) fn inner_width(ui: &egui::Ui, ppp: f32) -> f32 {
    use egui::emath::GuiRounding;
    let room = ui.available_rect_before_wrap();
    let margin = ui.spacing().scroll.content_margin;
    room.round_to_pixels(ppp).round_ui().width() - margin.sum().x
}

/// What egui's state of a scroll area says of its view, as the last frame left it.
struct Motion {
    /// the offset
    offset: f32,
    /// the largest offset within the content
    max: f32,
    /// egui moves the view by itself toward an offset: it springs back from past an end, or
    /// heads for an offset it was given (a `scroll_to_*`, the cursor of a text put in view).
    /// Not where it only coasts (a velocity, no offset it heads for): there the anchor is kept
    /// as at rest, which leaves the velocity as it is.
    aimed: bool,
    /// how far up and down egui can move the view by itself at the start of the next frame
    /// (before the rows are drawn), in points: its velocity for a frame, how far it is from
    /// where it heads for, how far past an end
    reach: (f32, f32),
}

/// egui's state of the scroll area `id` (where it heads for and its largest offset are not
/// public: read from the state as it is stored, `serde`).
fn motion(ctx: &egui::Context, id: egui::Id) -> Option<Motion> {
    let state = egui::scroll_area::State::load(ctx, id)?;
    let offset = state.unclamped_offset().y;
    let value = serde_json::to_value(state).ok()?;
    let y = |v: &serde_json::Value| v.get("y").or_else(|| v.get(1)).and_then(|y| y.as_f64());
    let max = y(&value["max_offset"])? as f32;
    let target = value["offset_target"][1]["target_offset"].as_f64();
    let past = !(0.0..=max.max(0.0)).contains(&offset);
    let dt = ctx.input(|i| i.stable_dt).min(0.1);
    let moves = [
        state.velocity().y * dt,
        target.map_or(0.0, |t| t as f32 - offset),
        offset.clamp(0.0, max.max(0.0)) - offset,
    ];
    let up = moves.iter().fold(0.0f32, |m, d| m.max(-d));
    let down = moves.iter().fold(0.0f32, |m, d| m.max(*d));
    Some(Motion {
        offset,
        max,
        aimed: target.is_some() || past,
        reach: (up, down),
    })
}

/// Ends egui's own motion of the scroll area `id` (what it heads for, and its velocity, which
/// the stored state does not keep).
///
/// For anything that makes the rooms others (the width, the zoom, the rows): what egui heads
/// for, or coasts on, is a place among the rows as they were; from this frame on the view
/// stays on the anchor within the new rows, brought into it in the same frame.
fn stop(ctx: &egui::Context, id: egui::Id) {
    let Some(state) = egui::scroll_area::State::load(ctx, id) else {
        return;
    };
    let Ok(mut value) = serde_json::to_value(state) else {
        return;
    };
    value["offset_target"] = serde_json::json!([null, null]);
    if let Ok(state) = serde_json::from_value::<egui::scroll_area::State>(value) {
        state.store(ctx, id);
    }
}

/// The rows in sight: those of `places` that reach into `sight`, pixels down the rows.
/// Decided once a frame, before the scroll area is entered: what is measured there is what is
/// drawn.
fn in_sight(places: &[(i64, i64)], sight: (i64, i64)) -> Vec<usize> {
    let first = places.partition_point(|(y, h)| y + h <= sight.0);
    (first..places.len())
        .take_while(|k| places[*k].0 < sight.1)
        .collect()
}

#[cfg(test)]
thread_local! {
    /// Every row is in sight (a test draws all, to compare with what is drawn of them).
    pub(crate) static WHOLE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// How many rows are measured a frame besides those in sight, instead of `BUDGET`: the
    /// frames a test takes do not hang on how busy the machine is.
    pub(crate) static ROWS: std::cell::Cell<usize> = const { std::cell::Cell::new(100) };
}

/// The places of rows `len` long from `at` outwards: `at`, the one below, the one above, and
/// so on.
pub(crate) fn nearest(at: usize, len: usize) -> impl Iterator<Item = usize> {
    (0..len)
        .flat_map(move |d| [Some(at + d), at.checked_sub(d).filter(|_| d > 0)])
        .flatten()
        .filter(move |k| *k < len)
}

/// The rows a `Sight` places, by where they stand (0 the first).
pub(crate) trait Rows {
    fn len(&self) -> usize;
    /// The room of row `k` in pixels: as measured, else a guess.
    fn room(&self, k: usize) -> i64;
    fn measured(&self, k: usize) -> bool;
    /// Measure row `k` (laid out as drawn), where it is not.
    fn measure(&mut self, ui: &egui::Ui, k: usize);
}

/// The view of a scroll area of rows, kept from frame to frame.
#[derive(Default)]
pub(crate) struct Sight {
    /// the row at the top of the view
    anchor: Option<Anchor>,
    /// the length of the rows (from the first) handed in the last frame, in pixels
    length: i64,
    /// the length the rows keep while a button is held, from where it was pressed
    frozen: Option<i64>,
    /// the rooms are others since the last frame (`stop`)
    invalid: bool,
    /// the scroll area's id, as the last frame had it (or as the first is to have it)
    area: Option<egui::Id>,
    /// the pixels above the first row and below the last, as the last frame drew them, and
    /// whether a frame drew them yet
    head: i64,
    tail: i64,
    drawn: bool,
    /// the user put the view at the end of the content (it follows the end)
    end: bool,
    /// the view sticks to the end (`Ask::stick`)
    stick: bool,
    /// the frame (egui's count), the time spent measuring besides what is in sight in it, and
    /// the rows measured so
    spent: (u64, std::time::Duration, usize),
    /// the row asked for in a frame egui draws again (`show`), and how far into it: asked for
    /// again
    again: Option<(usize, i64)>,
}

/// The row at the top of the view, and how far into it the view begins.
struct Anchor {
    /// where it stands among the rows
    k: usize,
    /// how many pixels into it the view begins (the offset less where it begins; less than 0
    /// where the view begins above the first row)
    within: i64,
    /// the scroll offset egui kept after the frame this was taken in; NaN where it is to be
    /// handed (the view brought onto it)
    offset: f32,
    /// a row asked for (a jump): an end that holds it back keeps it, until there is room or
    /// the view came to rest for it
    asked: bool,
}

/// What a frame asks of a `Sight`.
#[derive(Default)]
pub(crate) struct Ask {
    /// the offset to scroll to (within the content)
    pub(crate) offset: Option<f32>,
    /// the row to put at the top of the view, and how many pixels into it the view is to
    /// begin (below the gap Live Preview leaves above a block)
    pub(crate) row: Option<usize>,
    pub(crate) within: i64,
    /// the id the scroll area has (in its first frame the view is where egui keeps it)
    pub(crate) area: Option<egui::Id>,
    /// the rooms are others since the last frame (the width, the zoom): `stop`
    pub(crate) invalid: bool,
    /// rows measured before the scroll area is entered and drawn wherever they are (so that
    /// Tab reaches what it reached)
    pub(crate) near: Vec<usize>,
    /// the view sticks to the end of the content (the agent's transcript, as egui's
    /// `stick_to_bottom`): it is at the end from the first frame and while the content fits
    /// in it, and stays there while the rooms change (a width dragged)
    pub(crate) stick: bool,
}

/// The passes egui may draw a frame in (set where the context is made): the rows placed
/// for another head or foot are drawn again, and a row that took another room there once more.
pub(crate) const PASSES: usize = 3;

/// How long rows are measured a frame besides those in sight: some 3 ms of a release build (a
/// note of 270 blocks not laid out before takes 63 ms, a list of 4000 results some 250 ms).
// ponytail: a debug build lays out some ten times slower, so it gets ten times the time for
// the same rows a frame; a clock of work done (a count of glyphs) if this proves too coarse.
#[cfg(not(test))]
const BUDGET: std::time::Duration =
    std::time::Duration::from_millis(if cfg!(debug_assertions) { 30 } else { 3 });

/// Where the rows go in the scroll area this frame (`Sight::begin`), handed to its content.
pub(crate) struct Plan {
    ppp: f32,
    /// where the scroll area begins on the screen
    room_top: f32,
    /// the offset handed to egui, and the one the view was taken to be at
    handed: Option<f32>,
    used: f32,
    /// the offset handed lies beyond egui's bounds of the frame before
    lagging: bool,
    held: bool,
    /// the length of the rows, in pixels
    length: i64,
    /// where each row begins (below the first) and its room, in pixels
    places: Vec<(i64, i64)>,
    /// where the pixels in sight end, below the first row
    to: i64,
    /// the rows in sight (`in_sight`), all measured
    sight: Vec<usize>,
    /// the rows drawn out of sight too (`Ask::near`, those measured)
    near: Vec<usize>,
    /// the row asked for at the top (and how far into it), and whether the anchor was taken
    /// from egui's offset
    asked: Option<(usize, i64)>,
    located: bool,
    /// something drawn among the rows waits for what it is to show (`loads::wait`)
    waited: bool,
    frozen: bool,
    /// rows not measured yet
    more: bool,
    /// the pixel the content begins on, and the pixels above the first row (as reckoned; as
    /// drawn, once the rows are)
    top: i64,
    head: i64,
    tail: i64,
    /// the rooms are others than reckoned (found in drawing)
    invalid: bool,
    /// where the rows are drawn (`rows`): the pixel the first begins on, the left edge, the width
    at: (i64, f32, f32),
}

impl Sight {
    /// The rows are others (or other rows moved): measured anew where the caller says, the
    /// view kept on the anchor (`remap` it first), what a held button keeps let go of.
    pub(crate) fn others(&mut self) {
        self.frozen = None;
        self.invalid = true;
    }

    /// The scroll area, as the last frame had it.
    #[cfg(test)]
    pub(crate) fn area(&self) -> Option<egui::Id> {
        self.area
    }

    /// The row at the top of the view.
    pub(crate) fn anchor(&self) -> Option<usize> {
        self.anchor.as_ref().map(|a| a.k)
    }

    /// The row the view begins in; none where it begins above the rows (in the head).
    pub(crate) fn begins_in(&self) -> Option<usize> {
        (self.anchor.as_ref())
            .filter(|a| a.within >= 0)
            .map(|a| a.k)
    }

    /// The row at the top of the view is now at `k`; none: taken anew from the offset.
    pub(crate) fn remap(&mut self, k: Option<usize>) {
        match k {
            Some(k) => {
                if let Some(a) = &mut self.anchor {
                    a.k = k;
                }
            }
            None => self.anchor = None,
        }
    }

    /// The row at `at` pixels below the first (the last where the rows are shorter; the first
    /// where `at` is above it), and how far into it `at` is.
    fn locate(rows: &dyn Rows, at: i64) -> Anchor {
        let len = rows.len();
        let mut top = 0;
        let mut k = 0;
        while k + 1 < len {
            let h = rows.room(k);
            if top + h > at {
                break;
            }
            top += h;
            k += 1;
        }
        Anchor {
            k,
            within: at - top,
            offset: f32::NAN,
            asked: false,
        }
    }

    /// Where row `k` begins below the first, in pixels.
    fn top(rows: &dyn Rows, k: usize) -> i64 {
        (0..k).map(|k| rows.room(k)).sum()
    }

    /// Before the scroll area is entered in `ui`: the rows measured that the view needs, the
    /// anchor kept, where the view begins and what is in sight decided.
    pub(crate) fn begin(&mut self, ui: &egui::Ui, rows: &mut dyn Rows, ask: Ask) -> Plan {
        let ppp = ui.ctx().pixels_per_point();
        // (offsets in pixels down the content: the pixel egui puts the top of its content on
        // for an offset, as it rounds it, from where it puts it for none)
        let room = ui.available_rect_before_wrap();
        let content = |o: f32| ((room.top() - o) * ppp).round() as i64;
        let px = |o: f32| content(0.0) - content(o);
        let offset_of = |e: i64| room.top() - (content(0.0) - e) as f32 / ppp;
        let view = (room.height() as f64 * ppp as f64).round() as i64;
        let (head, tail) = (self.head, self.tail);
        // (a button let go of in this frame still moves a dragged scroll bar by where it is)
        let held = ui.input(|i| i.pointer.any_down() || i.pointer.any_released());
        let len = rows.len();
        self.stick = ask.stick;
        self.area = self.area.or(ask.area);
        let mut state = self.area.and_then(|id| motion(ui.ctx(), id));
        // (other rooms, from the rows, the width or the zoom: egui's motion ends, the view is
        // brought onto the anchor within the new rows in this frame)
        let invalid = std::mem::take(&mut self.invalid) || ask.invalid;
        if invalid && let (Some(id), Some(m)) = (self.area, &mut state) {
            stop(ui.ctx(), id);
            m.aimed = false;
            m.reach = (0.0, 0.0);
        }
        let stored = state.as_ref().map(|m| m.offset);
        let o = ask.offset.or(stored).unwrap_or(0.0);
        let row = (ask.row.map(|k| (k, ask.within))).or(self.again.take());
        // (egui's bounds, as the last frame left them)
        let bound = state.as_ref().map_or(0.0, |m| m.max.max(0.0));
        let asked = ask.offset.is_some() || row.is_some();
        let moving = !asked && state.as_ref().is_some_and(|m| m.aimed);
        // The anchor: kept where nothing moved the view since; else taken from where egui
        // put it (at the end: from the end, below).
        let kept = !asked
            && self
                .anchor
                .as_ref()
                .is_some_and(|a| stored == Some(a.offset) && a.k < len);
        // (the view at the end of the content as egui knows it, for the same rows, put there
        // by the user (`end`; not by a row asked for, nor an anchor that the end holds back): it
        // stays at the end, which the rows above or the thumb of the scroll bar held there do
        // not change)
        // (sticking to the end: also where the content fits in the view, and within a pixel,
        // as the offset handed is a whole pixel and egui's bound need not be)
        let at_end = match ask.stick {
            true => o + 1.0 / ppp >= bound,
            false => bound > 0.0 && o >= bound,
        };
        if asked {
            self.end = false;
        } else if !kept {
            self.end = at_end;
        }
        // (sticking to the end, a view left at the end stays there, however the length egui
        // kept for it changed since: what is below the rows, the rows above, the width)
        let bottom =
            self.end && (at_end || (ask.stick && kept)) && (!invalid || ask.stick) && !moving;
        let located = len > 0 && row.is_none() && !bottom && !kept;
        if len == 0 {
            self.anchor = None;
        } else if let Some((k, within)) = row {
            self.anchor = Some(Anchor {
                k: k.min(len - 1),
                within,
                offset: f32::NAN,
                asked: true,
            });
        } else if bottom {
            let rooms: i64 = (0..len).map(|k| rows.room(k)).sum();
            let at = (head + rooms + tail - view).max(0) - head;
            self.anchor = Some(Self::locate(rows, at));
        } else if !kept {
            self.anchor = Some(Self::locate(rows, px(o) - head));
        }
        // Measured before the scroll area is entered: what is drawn out of sight (else it
        // would move what is in sight), the anchor, all in sight (below), then the rows
        // nearest the view for the time allowed (not while a button is held: what is above
        // would move what is in sight; nor while egui moves the view toward an offset).
        if !moving {
            for &k in ask.near.iter().filter(|k| **k < len) {
                rows.measure(ui, k);
            }
        }
        if let Some(mut a) = self.anchor.take() {
            loop {
                rows.measure(ui, a.k);
                let h = rows.room(a.k);
                if a.within < h || a.k + 1 == len {
                    break;
                }
                a.within -= h;
                a.k += 1;
            }
            self.anchor = Some(a);
        }
        // (from the press on, for the rows as they were then: other rows lift it)
        let pressed = ui.input(|i| i.pointer.any_pressed());
        self.frozen = match self.frozen {
            _ if !held || invalid || bottom => None,
            Some(length) => Some(length),
            None => pressed.then_some(self.length),
        };
        // Where the view begins below the first row (`e`, the offset less the head), the
        // length of the rows, and the rows in sight: the pixels of the screen the view covers
        // (whole pixels it reaches into), and what egui can move it by before drawing;
        // measured until all rows in sight are, before the offset is handed.
        let reach = state.as_ref().map_or((0.0, 0.0), |m| m.reach);
        let reach = (
            (reach.0 * ppp).ceil() as i64 + 1,
            (reach.1 * ppp).ceil() as i64 + 1,
        );
        let screen = (
            (room.top() * ppp).floor() as i64,
            (room.bottom() * ppp).ceil() as i64,
        );
        let mut more = !held && !moving;
        let (e, length, sight, places) = loop {
            let rooms: i64 = (0..len).map(|k| rows.room(k)).sum();
            let mut e = px(o) - head;
            let mut length = rooms;
            if let Some(a) = &mut self.anchor {
                let top = Self::top(rows, a.k);
                e = top + a.within;
                if let Some(frozen) = self.frozen {
                    // (held: the end of what is in the view, where it is below the end as it
                    // was)
                    let mut end = top;
                    let mut j = a.k;
                    while end < e + view && j < len {
                        end += rows.room(j);
                        j += 1;
                    }
                    length = frozen.max(end);
                }
                let last = (head + length + tail - view).max(0) - head;
                if bottom {
                    e = last;
                }
                if !moving {
                    // (past an end of the content: at that end, the anchor kept, below)
                    e = e.clamp(-head, last);
                }
            }
            // (the pixel of the screen the first row begins on, for this offset)
            let first = content(0.0) - e;
            let sight = (screen.0 - first - reach.0, screen.1 - first + reach.1);
            #[cfg(test)]
            let sight = if WHOLE.get() {
                (i64::MIN / 4, i64::MAX / 4)
            } else {
                sight
            };
            let places = places(rows, self.frozen.is_some(), length, sight.1);
            let unmeasured: Vec<usize> = in_sight(&places, sight)
                .into_iter()
                .filter(|k| !rows.measured(*k))
                .collect();
            if unmeasured.is_empty() && std::mem::take(&mut more) {
                // (all in sight measured: the rows nearest it, for the time the frame has left
                // (all of egui's passes of it), nearest the anchor first, at least one a frame
                // however slow it is; then all in sight again)
                let frame = ui.ctx().cumulative_frame_nr();
                if self.spent.0 != frame {
                    self.spent = (frame, std::time::Duration::ZERO, 0);
                }
                let from = std::time::Instant::now();
                let at = self.anchor.as_ref().map_or(0, |a| a.k);
                for k in nearest(at, len) {
                    if rows.measured(k) {
                        continue;
                    }
                    #[cfg(not(test))]
                    let spent = self.spent.1 + from.elapsed() >= BUDGET;
                    #[cfg(test)]
                    let spent = self.spent.2 >= ROWS.get();
                    if spent && self.spent.2 > 0 {
                        break;
                    }
                    rows.measure(ui, k);
                    self.spent.2 += 1;
                }
                self.spent.1 += from.elapsed();
                continue;
            }
            if unmeasured.is_empty() {
                // (past an end, the anchor is what is at the top of the view; but a row asked
                // for that an end holds back is kept, and comes to the top once there is room)
                if let Some(a) = &mut self.anchor
                    && (bottom || !a.asked)
                    && Self::top(rows, a.k) + a.within != e
                {
                    *a = Self::locate(rows, e);
                }
                break (e, length, sight, places);
            }
            // (one at a time, from the top: one measured may push those after it out of sight,
            // as a long embedded note guessed one row high does the rest of a note)
            rows.measure(ui, unmeasured[0]);
        };
        // (an offset or a row asked for is brought into the content as any other)
        let hand = asked || (!moving && e + head != px(o));
        let handed = hand.then_some(offset_of(e + head));
        Plan {
            ppp,
            room_top: room.top(),
            handed,
            used: handed.unwrap_or(o),
            // (an offset beyond egui's bounds of the frame before, the rows having grown:
            // egui is not to take it for one pulled past the end, which it springs back from)
            lagging: handed.is_some_and(|h| !(0.0..=bound).contains(&h)),
            held,
            length,
            sight: in_sight(&places, sight),
            near: ask
                .near
                .into_iter()
                .filter(|k| *k < len && rows.measured(*k))
                .collect(),
            asked: row,
            located,
            waited: false,
            places,
            to: sight.1,
            frozen: self.frozen.is_some(),
            more: (0..len).any(|k| !rows.measured(k)),
            top: 0,
            head,
            tail,
            invalid: false,
            at: (0, 0.0, 0.0),
        }
    }

    /// The scroll area `area` with its `content`, which draws the rows where `plan` puts them
    /// (`Plan::rows`); then the anchor taken from where egui left the view.
    pub(crate) fn show<R>(
        &mut self,
        ui: &mut egui::Ui,
        mut plan: Plan,
        mut area: egui::ScrollArea,
        content: impl FnOnce(&mut egui::Ui, &mut Plan) -> R,
    ) -> egui::scroll_area::ScrollAreaOutput<R> {
        if let Some(o) = plan.handed {
            area = area.vertical_scroll_offset(o);
        }
        let springs = ui.spacing().scroll.kinetic.rubber_band;
        if plan.lagging {
            ui.spacing_mut().scroll.kinetic.rubber_band = false;
        }
        let out = area.show(ui, |ui| {
            plan.top = (ui.cursor().top() * plan.ppp).round() as i64;
            content(ui, &mut plan)
        });
        ui.spacing_mut().scroll.kinetic.rubber_band = springs;
        debug_assert!(
            self.area.is_none_or(|id| id == out.id),
            "the scroll area has the id it was said to have"
        );
        self.area = Some(out.id);
        self.invalid |= plan.invalid;
        self.length = plan.length;
        let moved_head = plan.head != self.head;
        let other = moved_head || plan.tail != self.tail;
        // (the first frame: an anchor taken from egui's offset was taken for no head)
        let first = !std::mem::replace(&mut self.drawn, true);
        (self.head, self.tail) = (plan.head, plan.tail);
        if other {
            // (the rows were placed for another head or foot: drawn again with these at once,
            // a row asked for asked again)
            // (and a row that took another room in that pass drawn again after it: the app
            // lets egui draw a frame in up to 3 passes, `PASSES`)
            ui.ctx()
                .request_discard("the rows were placed for another head or foot");
            self.again = plan.asked;
        }
        // (where egui moved the view in this frame, the anchor is taken from where it put it,
        // while the rooms are those it was drawn with: so it stays with its row across other
        // rows in the next frame; where the rows begin elsewhere, the view stays on its row,
        // unless it begins above the rows, which it then stays among)
        let ppp = plan.ppp;
        let content = |o: f32| ((plan.room_top - o) * ppp).round() as i64;
        let moved = out.state.unclamped_offset().y;
        if moved != plan.used {
            let max = out.content_size.y - out.inner_rect.height();
            self.end = (max > 0.0 || self.stick) && moved >= max;
        }
        let above = self.anchor.as_ref().is_some_and(|a| a.within < 0);
        let anew = moved_head && (above || (first && plan.located));
        if (moved != plan.used || anew) && !plan.places.is_empty() {
            let at = content(0.0) - content(moved) - plan.head;
            let k = plan.places.partition_point(|(y, _)| *y <= at).max(1) - 1;
            self.anchor = Some(Anchor {
                k,
                within: at - plan.places[k].0,
                offset: f32::NAN,
                asked: false,
            });
        }
        if let Some(a) = &mut self.anchor {
            a.offset = moved;
            // (a jump is an event: it ends once the view came to rest for it, drawn with
            // nothing in it still to come (no picture's header, file, base or PDF waited
            // for) and no room other than it took; from then on the anchor is what is at the
            // top of the view, the end holding it back or not)
            a.asked &= plan.waited || ui.ctx().will_discard();
        }
        if (!plan.held && (plan.more || self.invalid)) || other {
            ui.ctx().request_repaint();
        }
        out
    }
}

/// Where each row begins below the first and its room, in pixels: the sum of the rooms above
/// it; while a button is held (`frozen`), those that begin at `to` or below take their places
/// from the end of the rows as long as `length` (never above `to`; out of sight, where they
/// are matters to no one meanwhile).
fn places(rows: &dyn Rows, frozen: bool, length: i64, to: i64) -> Vec<(i64, i64)> {
    let rooms: Vec<i64> = (0..rows.len()).map(|k| rows.room(k)).collect();
    let mut rest: i64 = rooms.iter().sum();
    let mut places = Vec::with_capacity(rooms.len());
    let (mut y, mut below) = (0, false);
    for h in rooms {
        if !below && y >= to {
            below = true;
            if frozen {
                y = y.max(length - rest);
            }
        }
        places.push((y, h));
        y += h;
        rest -= h;
    }
    places
}

impl Plan {
    /// The rooms are others than `begin` reckoned with (another width found in drawing): the
    /// rows in sight measured anew (by `rows`, which measures at the width found) and placed
    /// by their new rooms; the view is brought onto the anchor in the next frame.
    pub(crate) fn remeasure(&mut self, ui: &egui::Ui, rows: &mut dyn Rows) {
        self.invalid = true;
        for k in &self.sight {
            rows.measure(ui, *k);
        }
        // (one not measured is passed over)
        self.near.retain(|k| rows.measured(*k));
        self.places = places(rows, self.frozen, self.length, self.to);
    }

    /// The rows inside the scroll area, from the cursor of `ui` down, each on the pixel its
    /// place puts it at, as wide as `ui` has room: those in sight and those near drawn by
    /// `draw` (with the row and its room), the others passed over. The cursor is left where
    /// the rows end.
    pub(crate) fn rows(
        &mut self,
        ui: &mut egui::Ui,
        mut draw: impl FnMut(&mut egui::Ui, usize, Rect),
    ) {
        let ppp = self.ppp;
        // (egui puts the top of its content on a pixel: a place among the rows is that many
        // pixels below where the first row begins, counted in whole pixels, which `f32`
        // places far down do not change)
        let first = (ui.cursor().top() * ppp).round() as i64;
        self.head = first - self.top;
        let left = ui.cursor().left();
        let width = ui.available_width();
        self.at = (first, left, width);
        let on_screen = |y: i64| ((first + y) as f64 / ppp as f64) as f32;
        let mut draws = self.sight.clone();
        for &k in &self.near {
            if !draws.contains(&k) {
                draws.push(k);
            }
        }
        draws.sort_unstable();
        let waits = crate::loads::waits();
        for k in draws {
            let (y, h) = self.places[k];
            let room = Rect::from_min_size(
                egui::pos2(left, on_screen(y)),
                Vec2::new(width, h as f32 / ppp),
            );
            // (one near past the length a held button keeps is drawn all the same, so that it
            // keeps the focus, but in a `Ui` of its own: the content ends at that length)
            if self.frozen && y + h > self.length {
                let mut aside = ui.new_child(egui::UiBuilder::new().max_rect(room));
                draw(&mut aside, k, room);
            } else {
                draw(ui, k, room);
            }
        }
        self.waited |= crate::loads::waits() != waits;
        // (the content ends where the rooms end, or the length a held button keeps)
        let end = self.places.last().map_or(0, |(y, h)| y + h);
        if !self.frozen {
            self.length = end.max(self.length);
        }
        let end = on_screen(self.length);
        let gap = ui.spacing().item_spacing.y;
        ui.advance_cursor_after_rect(Rect::from_min_max(
            egui::pos2(left, on_screen(0)),
            egui::pos2(left, end - gap),
        ));
        ui.expand_to_include_y(end);
    }

    /// Where row `k` is on the screen once the rows are drawn (`rows`): its room, where it is
    /// drawn or, out of sight, where it would be (what stands in for it there: Live Preview
    /// pages and selects over blocks not drawn by their rooms).
    pub(crate) fn room(&self, k: usize) -> Rect {
        let (first, left, width) = self.at;
        let (y, h) = self.places[k];
        let at = |y: i64| ((first + y) as f64 / self.ppp as f64) as f32;
        Rect::from_min_max(egui::pos2(left, at(y)), egui::pos2(left + width, at(y + h)))
    }

    /// What `ui` holds below the rows was drawn: its room is kept for the next frame (where
    /// the end of the content is).
    pub(crate) fn tail(&mut self, ui: &egui::Ui) {
        let bottom = (ui.min_rect().bottom() * self.ppp).round() as i64;
        self.tail = (bottom - self.top - self.head - self.length).max(0);
    }
}
