//! The room each top-level block of a note takes, found without drawing it (PERFPLAN step
//! 3.2): the layout jobs drawing lays out (`para`, the labels), the frames, gaps and widths it
//! draws them with (`frame`, `gaps`, `item_indent`, `column_width`, …), and the rules by which
//! egui 0.37 places widgets, followed as egui follows them in the column of a note
//! (`Layout::top_down(Align::Min)`). A block's room (`Room`) is how far drawing it from the top
//! of that column moves its cursor, in whole pixels. No `Ui`, no widget: nothing is loaded,
//! started or kept (but the galleys it lays out, in the cache of the context, as drawing's
//! are); what a block shows of its own is taken from what is known of it already (a picture's
//! size from its header, a chart's layout, the room an embed took when last drawn).
//!
//! Drawing checks it (`check`, in debug builds: every block of a note drawn in a test is
//! measured too), `tests::every_kind_of_block_keeps_to_its_room` draws every kind.
use super::{
    Boxed, EMBED_BASE_LOADING_H, HSCALE, PROP_KEY, Para, Rx, TABLE_GAP, callout_title, code_text,
    column_width, embedded_part, file_uri, foot_number, frame, gaps, item_indent, lang_text,
    mark_room, math_text, missing, note_title, number, own_content, para, picture, picture_room,
    prop_key, prop_value, props_title, task_room, unfolded,
};
use crate::seen::Seen;
use eframe::egui::{self, Align, Layout, RichText, Vec2, emath::GuiRounding as _};
use notes_core::md::doc::{Block, Kind, Marker};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::hash::{Hash as _, Hasher as _};
use std::path::PathBuf;

/// The room a block takes in the column it is drawn in, a property of the block, the width,
/// the style and the scale alone: drawn from the top of a column (a place on egui's grid, at
/// 0), the block moves the column's cursor down by `points` exactly, and `px` is that taken up
/// to whole pixels of the screen at the scale it was measured at
/// (`Context::pixels_per_point`). Drawn anywhere else (far down a note, above its top as it is
/// scrolled, off the grid), it may take up to `bound()` more or less: egui takes each place in
/// it to its grid as the sum of a place and a size, in `f32`, which rounds that sum apart from
/// the same sum at 0 by a 32nd of a point at most. So a block drawn from the top of its room may
/// end short of its room's end or past it, into the gap that follows (a fraction of a pixel for
/// most blocks, a few pixels for a very long table at a fractional zoom): what places blocks by
/// their rooms must not clip a block to its room nor read back where drawing ended, but put
/// each next block where the sum of the rooms before it ends.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Room {
    pub(crate) px: u32,
    /// All it shows was measured. Not so where it holds a picture whose size is not read yet,
    /// a base, an embedded file, a PDF or a sound: its room is the one that took where it was
    /// last drawn (`drawn`), else what it takes while it waits, and drawing it may take another
    /// (once drawn, it is measured as drawn there). A picture's size comes from its file's
    /// header, read on the pool once `files::picture_size` is asked for it.
    pub(crate) sure: bool,
    points: f32,
    /// the places in it that `f32` may round apart (`grid`)
    places: u32,
}

impl Room {
    fn of(points: f32, places: u32, ppp: f32, sure: bool) -> Room {
        Room {
            px: crate::sight::pixels(points, ppp) as u32,
            sure,
            points,
            places,
        }
    }

    /// How much more or less than `points` the block may take drawn from a place other than
    /// the top of a column: a 32nd of a point for each of its places, and one for a place off
    /// the grid it begins at.
    pub(crate) fn bound(&self) -> f32 {
        (self.places + 1) as f32 / 32.0
    }
}

/// What blocks are measured with: the fonts of `ctx` at its scale (laid out through its
/// cache of galleys, which drawing shares), the style of the column they are drawn in, and the
/// scroll area they are drawn in (`place_of`: what blocks with content of their own took there
/// is kept, `drawn`); and the places counted as it measures (`Room::places`).
pub(crate) struct Gauge<'a> {
    ctx: &'a egui::Context,
    style: &'a egui::Style,
    place: egui::Id,
    places: Cell<u32>,
    /// the header of a picture is read where it is not known yet (`ahead`)
    ahead: bool,
    /// the files the blocks measured looked up (`Dep`), embedded notes' too
    looked: RefCell<Vec<Dep>>,
}

/// A file a block's room depends on: what it embeds by that name, the file it found (none:
/// none was there) and how many times that file changed then (`files::changes_of`).
pub(crate) type Dep = (String, Option<PathBuf>, u64);

/// Whether the files `deps` are as they were: each name finds the same file, not changed since.
pub(crate) fn holds(deps: &[Dep], rx: &Rx) -> bool {
    deps.iter().all(|d| look(&d.0, rx) == *d)
}

fn look(file: &str, rx: &Rx) -> Dep {
    let rel = (rx.resolve)(file);
    let n = rel
        .as_ref()
        .map_or(0, |r| crate::files::changes_of(&rx.vault.join(r)));
    (file.to_string(), rel, n)
}

/// The room a block with content of its own took, kept: by the scroll area it was drawn in
/// (`place_of`), the note it is in and what it embeds (`own_content`).
type Where = (egui::Id, Option<PathBuf>, String);

/// A room kept: how high, when it was drawn (in the passes of the windows that drew it), and
/// in which order it was drawn last among those kept.
type Kept = (f32, Seen, u64);

thread_local! {
    /// The room the frame of each block that shows content of its own (`own_content`) took
    /// where it was last drawn.
    static ROOMS: RefCell<HashMap<Where, Kept>> = RefCell::new(HashMap::new());
}

/// What each block of an embedded note took (`Step`), by all it is measured with (`Gauge::embed`),
/// and the files they looked up: measured again (it holds a block whose room is not sure),
/// only the blocks not sure are, while those files are as they were.
type Steps = HashMap<u64, (Vec<Step>, Vec<Dep>)>;

/// A block measured into a column: its line, how far down it moved the cursor, how far below
/// where it began it reached, the places in it egui rounds, whether that is sure.
type Step = (usize, f32, f32, u32, bool);

thread_local! {
    static NOTES: RefCell<Steps> = RefCell::new(HashMap::new());
}

/// How many files the embedded notes kept (`NOTES`) looked up, all counted.
#[cfg(test)]
pub(crate) fn kept_deps() -> usize {
    NOTES.with(|n| n.borrow().values().map(|(_, deps)| deps.len()).sum())
}

/// Another vault is opened: the embedded notes' measures (`NOTES`), taken as sure, are of the
/// vault that is left, by relative paths. (The rooms kept, `ROOMS`, stay: one is a guess,
/// not sure, while its block waits to be drawn, which measures it again.)
pub(crate) fn another_vault() {
    NOTES.with(|n| n.borrow_mut().clear());
}

/// How many embedded notes `NOTES` keeps what their blocks took of (all are let go of past it).
const KEPT_NOTES: usize = 256;

/// How many rooms of blocks with content of their own are kept (`ROOMS`), besides those drawn
/// in the last two passes of their window (`Seen::shown`): a YAML typed into a note leaves no
/// more than these behind.
const KEPT_ROOMS: usize = 64;

/// The scroll area `ui` is in (its `Ui`'s stable id), where a note is drawn: `Id::NULL` in none.
pub(crate) fn place_of(ui: &egui::Ui) -> egui::Id {
    let mut up = ui.stack().iter();
    up.find(|s| s.kind() == Some(egui::UiKind::ScrollArea))
        .map_or(egui::Id::NULL, |s| s.scope_id)
}

#[cfg(test)]
thread_local! {
    /// How many blocks were laid out to be measured, those of embedded notes too (not those
    /// whose room is kept, `Gauge::block`).
    pub(crate) static MEASURED: Cell<usize> = const { Cell::new(0) };
}

#[cfg(test)]
thread_local! {
    /// Each block of depth 0 drawn in a column: its kind, its room as drawn and its room.
    pub(super) static CHECKED: RefCell<Vec<(String, f32, Room)>> = const { RefCell::new(Vec::new()) };
}

/// The size `v` from a place on egui's grid, taken to it as egui takes the sum at 0 (to the
/// nearest 32nd of a point). Where `v` is off the grid, the place is counted among the
/// `places` of a block (`Room::places`): elsewhere `f32` may round the sum apart. (A size on the
/// grid from a place on it sums exactly, below 2^18 points.)
fn grid(v: f32, places: &Cell<u32>) -> f32 {
    let g = v.round_ui();
    places.set(places.get() + u32::from(g != v));
    g
}

/// A column (`Layout::top_down(Align::Min)`) as egui fills it, from where it begins: where its
/// cursor is, how far down its `min_rect` reaches (also to the cursor after an `add_space`),
/// and whether all in it was measured (`Room::sure`).
struct Col<'g> {
    y: f32,
    reach: f32,
    gap: f32,
    sure: bool,
    places: &'g Cell<u32>,
}

impl Col<'_> {
    /// `md::gap`
    fn space(&mut self, room: f32) {
        if room > 0.0 {
            self.y += room.round_ui();
            self.reach = self.reach.max(self.y);
        }
    }

    /// A widget or a child `Ui` whose rect reaches `span.1` below the cursor (the spacing
    /// between items follows it).
    fn put(&mut self, span: (f32, f32)) {
        self.reach = self.reach.max(self.y + span.1);
        self.y += span.1 + self.gap;
    }

    fn widget(&mut self, h: f32) {
        self.put((0.0, grid(h, self.places)));
    }

    /// A frame with `content` (a column begun at its inner top) in it.
    fn framed(&mut self, frame: &egui::Frame, content: Col) {
        self.sure &= content.sure;
        self.widget(content.reach + frame.total_margin().sum().y);
    }
}

/// A row (`Ui::horizontal`: `Layout::left_to_right(Align::Center)`) as egui fills it: how high
/// it is so far (each widget is centred in that height, or makes it higher), the part of it
/// its `min_rect` covers, and where its cursor is along it. (Or one of
/// `Layout::left_to_right(Align::Min)`, not `centred`: `Row::top`.)
struct Row<'g> {
    centred: bool,
    high: f32,
    lo: f32,
    hi: f32,
    x: f32,
    gap: f32,
    places: &'g Cell<u32>,
}

impl<'g> Row<'g> {
    /// A row `high` high, as egui begins one: its `min_rect` the point in its middle.
    fn new(high: f32, gap: f32, places: &'g Cell<u32>) -> Row<'g> {
        Row {
            centred: true,
            high,
            lo: high / 2.0,
            hi: high / 2.0,
            x: 0.0,
            gap,
            places,
        }
    }

    /// A row of `Layout::left_to_right(Align::Min)`: each widget from its top, its `min_rect`
    /// begun there.
    fn top(gap: f32, places: &'g Cell<u32>) -> Row<'g> {
        Row {
            centred: false,
            ..Row::new(0.0, gap, places)
        }
    }

    /// `Ui::add_space`
    fn space(&mut self, room: f32) {
        self.x += room.round_ui();
    }

    /// A widget of `size` (`Ui::allocate_space`): its frame from the top of the row down, as
    /// high as the row or higher.
    fn widget(&mut self, size: Vec2) {
        let f = grid(
            if self.centred {
                size.y.max(self.high)
            } else {
                size.y
            },
            self.places,
        );
        self.lo = self.lo.min(0.0);
        self.hi = self.hi.max(f);
        self.high = self.high.max(f);
        self.x += size.x.round_ui() + self.gap;
    }

    /// A child `Ui` asked to be `d` high (`Ui::allocate_ui_with_layout`), centred in the
    /// row, its `min_rect` `w` wide and spanning `span` of it.
    fn child(&mut self, d: f32, w: f32, span: (f32, f32)) {
        let off = if self.centred {
            grid((d.max(self.high) - d) / 2.0, self.places)
        } else {
            0.0
        };
        self.lo = self.lo.min(off + span.0);
        self.hi = self.hi.max(off + span.1);
        self.high = self.high.max(off + span.1);
        self.x += w.round_ui() + self.gap;
    }

    fn span(&self) -> (f32, f32) {
        (self.lo, self.hi)
    }
}

impl<'a> Gauge<'a> {
    /// Measuring with the fonts of `ctx`, the `style` of the column, in the scroll area `place`
    /// (`place_of`).
    pub(crate) fn new(ctx: &'a egui::Context, style: &'a egui::Style, place: egui::Id) -> Self {
        Gauge {
            ctx,
            style,
            place,
            places: Cell::new(0),
            ahead: false,
            looked: RefCell::new(vec![]),
        }
    }

    /// Measuring blocks ahead of their drawing (`md::rows`): the headers of the pictures
    /// measured are read on the pool where they are not known yet (`files::picture_size`), so
    /// that a picture has its room before it scrolls into sight.
    pub(crate) fn ahead(self) -> Self {
        Gauge {
            ahead: true,
            ..self
        }
    }

    /// The files the blocks measured since `from` (`looked`) looked up: what their rooms
    /// depend on besides what they are.
    pub(crate) fn looked(&self, from: usize) -> Vec<Dep> {
        self.looked
            .borrow()
            .get(from..)
            .unwrap_or_default()
            .to_vec()
    }

    /// Where what is looked up from now on begins (`looked`).
    pub(crate) fn mark(&self) -> usize {
        self.looked.borrow().len()
    }

    /// The rooms of the blocks `md::render` draws of `lines` (the first is line `first` of the
    /// note) in a column `width` wide, as the reading view draws them: each block it draws (not
    /// those a fold hides) by its line, in order.
    pub(crate) fn blocks(
        &self,
        lines: &[&str],
        first: usize,
        rx: &Rx,
        width: f32,
    ) -> Vec<(usize, Room)> {
        let ppp = self.ctx.pixels_per_point();
        let rooms = self.render(&mut self.col(), lines, first, rx, width);
        rooms
            .into_iter()
            .map(|(line, h, places, sure)| (line, Room::of(h, places, ppp, sure)))
            .collect()
    }

    /// The room a block of the live preview takes: `lines[s..e]` of the note (`rx.lines`)
    /// drawn by `md::render` in a scope of its own, in a column `width` wide. (Between two
    /// blocks that do not touch, the live preview leaves `LIVE_GAP` more.)
    pub(crate) fn live(&self, block: (usize, usize), rx: &Rx, width: f32) -> Room {
        self.live_row(block, 0.0, rx, width)
    }

    /// `live`, below `above` (`Ui::add_space`): a row of Live Preview's view (`md::rows::Live`),
    /// the gap it leaves above a block that does not touch the one before it included.
    pub(crate) fn live_row(&self, (s, e): (usize, usize), above: f32, rx: &Rx, width: f32) -> Room {
        let mut col = self.col();
        let before = self.places.get();
        col.space(above);
        self.render(&mut col, &rx.lines[s..e], s, rx, width);
        // (a scope takes the room of its `min_rect`)
        let (h, places) = (col.reach + self.gap(), self.places.get() - before);
        Room::of(h, places, self.ctx.pixels_per_point(), col.sure)
    }

    /// The room of a row of the agent's transcript (`agent::transcript`), drawn in a scope of
    /// its own in a column `width` wide: `above` (`Ui::add_space`), the `content` in `frame`
    /// (none: in the column itself), `below`.
    pub(crate) fn chat(
        &self,
        frame: Option<&egui::Frame>,
        content: Chat,
        rx: &Rx,
        (above, below): (f32, f32),
        width: f32,
    ) -> Room {
        self.places.set(0);
        let mut col = self.col();
        col.space(above);
        let inner = frame.map_or(width, |f| width - f.total_margin().sum().x);
        let mut c = self.col();
        let fill = if frame.is_some() { &mut c } else { &mut col };
        match content {
            Chat::Markdown => {
                self.render(fill, rx.lines, 0, rx, inner);
            }
            Chat::Labels(labels) => {
                for text in labels {
                    let column = Layout::top_down(Align::Min);
                    fill.widget(self.label(text, column, inner).size().y);
                }
            }
        }
        if let Some(f) = frame {
            col.framed(f, c);
        }
        col.space(below);
        // (a scope takes the room of its `min_rect`)
        let h = col.reach + self.gap();
        Room::of(h, self.places.get(), self.ctx.pixels_per_point(), col.sure)
    }

    fn col(&self) -> Col<'_> {
        Col {
            y: 0.0,
            reach: 0.0,
            gap: self.gap(),
            sure: true,
            places: &self.places,
        }
    }

    fn gap(&self) -> f32 {
        self.style.spacing.item_spacing.y
    }

    fn row(&self) -> Row<'_> {
        Row::new(
            self.style.spacing.interact_size.y,
            self.style.spacing.item_spacing.x,
            &self.places,
        )
    }

    /// `md::render` of `lines` into `col`, `width` wide: what each block it draws takes, in
    /// points from the top of a column, how many places in it egui rounds, and whether that is
    /// sure.
    fn render(
        &self,
        col: &mut Col,
        lines: &[&str],
        first: usize,
        rx: &Rx,
        width: f32,
    ) -> Vec<(usize, f32, u32, bool)> {
        (self.steps(col, (lines, first), rx, width, &[]).into_iter())
            .map(|(line, dy, _, places, sure)| (line, dy, places, sure))
            .collect()
    }

    /// `render`, the blocks `kept` took that were sure taken as they were (not measured).
    fn steps(
        &self,
        col: &mut Col,
        (lines, first): (&[&str], usize),
        rx: &Rx,
        width: f32,
        kept: &[Step],
    ) -> Vec<Step> {
        let mut steps = vec![];
        for (k, b) in unfolded(lines, first, rx).iter().enumerate() {
            let (y, sure, places) = (col.y, col.sure, self.places.get());
            col.sure = true;
            match kept.get(k) {
                Some(&(line, dy, reach, n, true)) if line == b.line => {
                    col.reach = col.reach.max(y + reach);
                    col.y += dy;
                    self.places.set(places + n);
                }
                _ => self.block(col, b, rx, width),
            }
            let n = self.places.get() - places;
            steps.push((b.line, col.y - y, col.reach - y, n, col.sure));
            col.sure &= sure;
        }
        steps
    }

    /// The room of the block `b` (of the note `rx.lines`, as `md::unfolded` gives it) drawn
    /// by `md::draw_block` in a column `width` wide.
    pub(crate) fn one(&self, b: &Block, rx: &Rx, width: f32) -> Room {
        let mut col = self.col();
        self.places.set(0);
        self.block(&mut col, b, rx, width);
        Room::of(
            col.y,
            self.places.get(),
            self.ctx.pixels_per_point(),
            col.sure,
        )
    }

    /// The block `b` drawn by `md::render` into `col`, `width` wide.
    fn block(&self, col: &mut Col, b: &Block, rx: &Rx, width: f32) {
        if let Kind::Embed { file, .. } = &b.kind {
            self.looked.borrow_mut().push(look(file, rx));
        }
        let (p, size) = (rx.p, rx.size);
        let (above, below) = gaps(&b.kind, size);
        col.space(above);
        if let Some(key) = own_content(b, rx) {
            // (measured ahead, again in each frame until it is sure: the viewer of a file
            // embedded is kept while the note is shown, drawn or not, an embedded note's too)
            if self.ahead
                && let Kind::Embed { file, .. } = &b.kind
                && let Some(rel) = (rx.resolve)(file)
            {
                let abs = rx.vault.join(rel);
                crate::media::keep_shown(&abs);
                crate::files::keep_shown(&abs);
            }
            let kept = ROOMS.with(|r| r.borrow().get(&self.at(key, rx)).map(|k| k.0));
            col.widget(kept.unwrap_or_else(|| self.waiting(&b.kind, rx, width)));
            col.sure = false;
            col.space(below);
            return;
        }
        // (a block laid out: not one whose room is kept, nor an embed, whose blocks are)
        #[cfg(test)]
        if !matches!(b.kind, Kind::Embed { .. }) {
            MEASURED.set(MEASURED.get() + 1);
        }
        let column = Layout::top_down(Align::Min);
        match &b.kind {
            Kind::FrontMatter(rows) => {
                let f = frame(Boxed::Props, p);
                let inner = width - f.total_margin().sum().x;
                let mut c = self.col();
                c.widget(self.label(props_title(size, p), column, inner).size().y);
                for (k, v) in rows {
                    let mut row = self.row();
                    let key = self
                        .label(prop_key(k, size, p), sized(), f32::INFINITY)
                        .size();
                    row.child(
                        PROP_KEY.y,
                        key.x.max(PROP_KEY.x),
                        (0.0, key.y.max(PROP_KEY.y)),
                    );
                    let along = Layout::left_to_right(Align::Center);
                    row.widget(self.label(prop_value(v, size), along, inner - row.x).size());
                    c.put(row.span());
                }
                col.framed(&f, c);
            }
            Kind::Base(yaml) => self.code(col, "base", yaml.clone(), rx, width),
            Kind::Mermaid(src) => {
                let f = frame(Boxed::Chart, p);
                let mut c = self.col();
                if let Some(chart) = crate::mermaid::size(self.ctx, src, p) {
                    let inner = width - f.total_margin().sum().x;
                    c.widget(crate::mermaid::room(inner, chart).y);
                }
                col.framed(&f, c);
            }
            Kind::Code { lang, lines } => self.code(col, lang, lines.join("\n"), rx, width),
            Kind::Math(src) => {
                // (`Ui::vertical_centered`: the label's frame as wide as the column)
                let centred = Layout::top_down(Align::Center);
                col.widget(self.label(math_text(src, size), centred, width).size().y);
            }
            Kind::Heading { level, text } => {
                // (in a scope: from its top, which a text with no span does not fill)
                let (_, hi) = self.wrapped(text, size * HSCALE[*level], true, false, rx, width);
                col.put((0.0, hi));
            }
            Kind::Rule => {
                // (`Ui::separator` in egui's own style: its spacing is its height)
                col.widget(SEPARATOR);
            }
            Kind::Footnote { id, text } => {
                let mut row = self.row();
                let along = Layout::left_to_right(Align::Center);
                row.widget(self.label(foot_number(id, rx), along, f32::INFINITY).size());
                let span = self.wrapped(text, size * 0.85, false, false, rx, width - row.x);
                row.child(self.row().high, 0.0, span);
                col.put(row.span());
            }
            Kind::Embed {
                target,
                file,
                frag,
                width: w,
            } => self.embed(col, (target, file, frag.as_deref(), *w), rx, width),
            Kind::Table(rows) => {
                let f = frame(Boxed::Table, p);
                let cols = rows.iter().map(Vec::len).max().unwrap_or(1);
                let colw = column_width(width - f.total_margin().sum().x, cols);
                let min = self.style.spacing.interact_size.y;
                // (egui's `Grid` in a row, which begins as high as egui's least height: each
                // cell a column of its own from its row's top, which wraps at the width of its
                // column; a row as high as its highest cell)
                let (mut y, mut bottom) = (0.0f32, min / 2.0);
                for (r, row) in rows.iter().enumerate() {
                    let mut high = min;
                    for c in row {
                        let cell = (c.as_str(), size * 0.95, r == 0, false);
                        let (lo, hi) = self.wrapped_in(size * 0.95 * 1.5, cell, rx, colw);
                        high = high.max(hi - lo.min(0.0));
                        bottom = bottom.max(y + hi);
                    }
                    y += high + TABLE_GAP.y;
                }
                let mut c = self.col();
                c.widget(bottom);
                col.framed(&f, c);
            }
            Kind::Callout {
                title,
                folded: start_folded,
                body,
                ..
            } => {
                let f = frame(Boxed::Callout, p);
                let inner = width - f.total_margin().sum().x;
                let mut c = self.col();
                c.widget(
                    self.label(callout_title(title, size, p), column, inner)
                        .size()
                        .y,
                );
                if *start_folded == rx.folded.contains(&b.line) {
                    for line in body {
                        c.put(self.wrapped(line, size, false, false, rx, inner));
                    }
                }
                col.framed(&f, c);
            }
            Kind::Quote(q) => {
                let f = frame(Boxed::Quote, p);
                let mut c = self.col();
                let inner = width - f.total_margin().sum().x;
                c.put(self.wrapped(q, size, false, false, rx, inner));
                col.framed(&f, c);
            }
            Kind::Item {
                level,
                marker,
                text,
            } => {
                let mut row = Row::top(self.style.spacing.item_spacing.x, &self.places);
                row.space(item_indent(*level, marker));
                let done = match marker {
                    Marker::Task(done) => {
                        // (egui's checkbox with no text: as large as its least size, which
                        // holds its box and the space after it, in its room, `Ui::add_sized`)
                        let mut s = self.style.spacing.clone();
                        let room = task_room(&mut s, size);
                        let least = s.interact_size.y;
                        let boxed = Vec2::new(
                            least.max(s.icon_width + s.icon_spacing),
                            least.max(s.icon_width),
                        );
                        row.widget(boxed.max(room));
                        *done
                    }
                    Marker::Bullet => {
                        row.widget(mark_room(marker, size));
                        false
                    }
                    Marker::Ordered(n) => {
                        let room = mark_room(marker, size);
                        let g = self
                            .label(number(n, size, p), sized(), f32::INFINITY)
                            .size();
                        // (its rect taken to the grid, as `Ui::add_sized` allocates it)
                        let high = grid(g.y.max(room.y), &self.places);
                        row.child(room.y, g.x.max(room.x), (0.0, high));
                        false
                    }
                };
                // (its wrapping row begun as high as a line of text)
                let span =
                    self.wrapped_in(size * 1.5, (text, size, false, done), rx, width - row.x);
                row.child(self.row().high, 0.0, span);
                col.put(row.span());
            }
            Kind::Blank => {}
            Kind::Text(line) => col.put(self.wrapped(line, size, false, false, rx, width)),
        }
        col.space(below);
    }

    /// A code block (`render`'s `code_box`).
    fn code(&self, col: &mut Col, lang: &str, code: String, rx: &Rx, width: f32) {
        let f = frame(Boxed::Code, rx.p);
        let inner = width - f.total_margin().sum().x;
        let column = Layout::top_down(Align::Min);
        let mut c = self.col();
        if !lang.is_empty() {
            c.widget(
                self.label(lang_text(lang, rx.size, rx.p), column, inner)
                    .size()
                    .y,
            );
        }
        c.widget(self.label(code_text(code, rx.size), column, inner).size().y);
        col.framed(&f, c);
    }

    /// An embed that is no file drawn by what draws such files (`own_content`): a picture, an
    /// embedded note, or the line that says it is not there.
    fn embed(
        &self,
        col: &mut Col,
        (target, file, frag, w): (&str, &str, Option<&str>, Option<f32>),
        rx: &Rx,
        width: f32,
    ) {
        let (p, size) = (rx.p, rx.size);
        let column = Layout::top_down(Align::Min);
        let not_found = |col: &mut Col, name: &str| {
            col.widget(self.label(missing(name, size, p), column, width).size().y)
        };
        if file.to_lowercase().ends_with(".base") {
            return not_found(col, file);
        }
        let w = w.unwrap_or(f32::INFINITY);
        let room = Vec2::new(width, f32::INFINITY);
        if let Some(uri) = rx.pictures.and_then(|f| f(file)) {
            // (a picture of a document: its size is not read before it is loaded)
            col.widget(picture(uri, w, width).calc_size(room, None).y);
            col.sure = false;
            return;
        }
        match (rx.resolve)(file) {
            Some(rel) if super::is_image(&rel.to_string_lossy()) => {
                let abs = rx.vault.join(&rel);
                let image = picture(file_uri(&abs), w, width);
                let size = if self.ahead {
                    crate::files::picture_size(self.ctx, &abs)
                } else {
                    crate::files::known_picture_size(self.ctx, &abs)
                };
                match size.flatten() {
                    Some(size) => col.widget(picture_room(&image, room, size).y),
                    None => {
                        // (egui's placeholder, while its header is read)
                        col.widget(image.calc_size(room, None).y);
                        col.sure = false;
                    }
                }
            }
            Some(rel) if rel.extension().is_some_and(|e| e == "md") && rx.depth < 1 => {
                let f = frame(Boxed::Note, p);
                let inner = width - f.total_margin().sum().x;
                let mut c = self.col();
                c.widget(
                    self.label(note_title(&rel, frag, size, p), column, inner)
                        .size()
                        .y,
                );
                let text = rx.texts.text(&rel).unwrap_or_default();
                let ls: Vec<&str> = text.split('\n').collect();
                let (s, e) = embedded_part(text, &ls, frag);
                let sub = Rx {
                    depth: rx.depth + 1,
                    lines: &ls,
                    same: &[],
                    folded: &[],
                    local: rx.local.map(|(_, link)| (rel.as_path(), link)),
                    ..*rx
                };
                // (what its blocks took, measured with all the same: those that were sure)
                let mut of = std::hash::DefaultHasher::new();
                (&rel, text, frag, inner.to_bits(), size.to_bits()).hash(&mut of);
                (
                    self.ctx.pixels_per_point().to_bits(),
                    self.style.visuals.dark_mode,
                )
                    .hash(&mut of);
                (super::find_q(), self.ahead).hash(&mut of);
                let of = of.finish();
                // (kept while the files its blocks looked up are as they were: those taken
                // as they were look them up again here)
                let (kept, deps) = (NOTES.with(|n| n.borrow_mut().remove(&of)))
                    .filter(|(_, deps)| holds(deps, &sub))
                    .unwrap_or_default();
                let from = self.mark();
                self.looked.borrow_mut().extend(deps);
                let steps = self.steps(&mut c, (&ls[s..e], s), &sub, inner, &kept);
                // (once each: those taken as they were, and the blocks measured again)
                let mut deps = self.looked(from);
                deps.sort();
                deps.dedup();
                NOTES.with(|n| {
                    let mut n = n.borrow_mut();
                    if n.len() >= KEPT_NOTES {
                        n.clear();
                    }
                    n.insert(of, (steps, deps));
                });
                col.framed(&f, c);
            }
            _ => not_found(col, target),
        }
    }

    /// The room a block that shows content of its own (`own_content`) takes while it waits
    /// for it, where it was never drawn: what each takes while its content is read, or, where
    /// nothing is read, its frame around a row.
    fn waiting(&self, kind: &Kind, rx: &Rx, width: f32) -> f32 {
        let p = rx.p;
        let column = Layout::top_down(Align::Min);
        let framed = |f: egui::Frame, inner: f32| inner + f.total_margin().sum().y;
        let Kind::Embed { file, frag, .. } = kind else {
            // (a base of the note: what it says while its rows are computed)
            return framed(frame(Boxed::Base, p), EMBED_BASE_LOADING_H);
        };
        let Some(rel) = (rx.resolve)(file) else {
            return 0.0;
        };
        let abs = rx.vault.join(&rel);
        if file.to_lowercase().ends_with(".base") {
            let room =
                crate::files::embed_room(&abs, frag.as_deref().unwrap_or(""), EMBED_BASE_LOADING_H);
            return framed(frame(Boxed::Base, p), room.round_ui());
        }
        if super::is_media(&rel.to_string_lossy()) {
            if notes_core::md::is_audio(&abs) {
                // (its row of buttons: the play button is the highest)
                return framed(crate::media::audio_frame(p), 26.0);
            }
            let f = crate::media::pdf_frame(p);
            let inner = width - f.total_margin().sum().x;
            let says = RichText::new(crate::i18n::tr("Loading PDF…")).color(p.muted);
            return framed(f, self.label(says, column, inner).size().y);
        }
        let f = crate::files::embed_frame(p);
        let inner = width - f.total_margin().sum().x;
        let name = self
            .label(crate::files::embed_name(&abs, p), column, inner)
            .size()
            .y;
        let document = notes_core::content::is_document(&rel);
        let room = crate::files::loading_room(&abs, document).round_ui();
        framed(f, name + self.gap() + room)
    }

    /// A label of `text` laid out as `egui::Label` lays it out in a `layout` with `wrap` of
    /// room (`f32::INFINITY`: it does not wrap).
    fn label(&self, text: RichText, layout: Layout, wrap: f32) -> std::sync::Arc<egui::Galley> {
        let valign = (self.style.override_text_valign).unwrap_or(layout.vertical_align());
        let mut job =
            std::sync::Arc::unwrap_or_clone(egui::WidgetText::from(text).into_layout_job(
                self.style,
                egui::FontSelection::Default,
                valign,
            ));
        job.wrap.max_width = wrap;
        job.halign = layout.horizontal_placement();
        job.justify = layout.horizontal_justify();
        self.ctx.fonts_mut(|f| f.layout_job(job))
    }

    /// Where the inline Markdown `s` reaches in its wrapping row (`inline_styled`), from the
    /// row's top: its rows as the label allocates them, or, with no span in it, the point in
    /// the middle of the row where egui begins a row's `min_rect`.
    fn wrapped(
        &self,
        s: &str,
        size: f32,
        strong: bool,
        done: bool,
        rx: &Rx,
        width: f32,
    ) -> (f32, f32) {
        let least = self.style.spacing.interact_size.y;
        self.wrapped_in(least, (s, size, strong, done), rx, width)
    }

    /// `wrapped`, in a row begun `least` high (egui's least height, as the row's style has
    /// it): the label's first row is as high at least.
    fn wrapped_in(
        &self,
        least: f32,
        (s, size, strong, done): (&str, f32, bool, bool),
        rx: &Rx,
        width: f32,
    ) -> (f32, f32) {
        let Para { mut job, parts } = para(s, size, strong, done, rx, self.style, width);
        job.first_row_min_height = least;
        let middle = least / 2.0;
        if parts.is_empty() {
            return (middle, middle);
        }
        let galley = self.ctx.fonts_mut(|f| f.layout_job(job));
        galley.rows.iter().fold((middle, middle), |(lo, hi), row| {
            let r = row.rect();
            (
                lo.min(r.top().round_ui()),
                hi.max(grid(r.bottom(), &self.places)),
            )
        })
    }

    /// Where the block with content of its own `key` (`own_content`) is kept (`ROOMS`).
    fn at(&self, key: String, rx: &Rx) -> Where {
        let note = rx.local.map(|(note, _)| note.to_path_buf());
        (self.place, note, key)
    }
}

/// What a row of the agent's transcript holds (`Gauge::chat`): the Markdown of `rx.lines`
/// drawn by `md::render`, or labels one under another.
pub(crate) enum Chat {
    Markdown,
    Labels(Vec<RichText>),
}

/// The layout of a label added in a row with `Ui::add_sized`: in the middle of its room, which
/// it fills; as it is in a row, it does not wrap, and its room is as wide as it is at least.
fn sized() -> Layout {
    Layout::centered_and_justified(egui::Direction::LeftToRight)
}

/// How high egui's separator is (`SeparatorStyle::spacing` of its own style, which the app
/// keeps).
const SEPARATOR: f32 = 6.0;

/// Whether `ui` is a column as the blocks are measured in.
fn column(ui: &egui::Ui) -> bool {
    let l = ui.layout();
    l.main_dir() == egui::Direction::TopDown
        && l.horizontal_placement() == Align::Min
        && !l.horizontal_justify()
}

/// The block `b` was drawn from `top` of a column (`md::draw_block`): how high it was drawn.
/// The room a block with content of its own took is kept (`ROOMS`): measured by it while it
/// is out of sight.
pub(super) fn drawn(ui: &egui::Ui, top: f32, b: &Block, rx: &Rx) -> f32 {
    let h = ui.cursor().top() - top;
    if let Some(key) = own_content(b, rx)
        && column(ui)
    {
        let (above, below) = gaps(&b.kind, rx.size);
        let gap = ui.spacing().item_spacing.y;
        let room = h - above.round_ui() - below.round_ui() - gap;
        let at = Gauge::new(ui.ctx(), ui.style(), place_of(ui)).at(key, rx);
        ROOMS.with(|r| keep(&mut r.borrow_mut(), at, room, ui.ctx()));
    }
    h
}

/// Keep `room` taken `at`, drawn now in the window of `ctx`, among the `rooms`: one new there
/// lets go of the rooms drawn longest ago beyond `KEPT_ROOMS` that are no longer shown.
fn keep(rooms: &mut HashMap<Where, Kept>, at: Where, room: f32, ctx: &egui::Context) {
    if !rooms.contains_key(&at) {
        while rooms.len() >= KEPT_ROOMS {
            let unseen =
                (rooms.iter_mut()).filter_map(|(w, k)| (!k.1.shown(ctx)).then_some((w, k.2)));
            let Some(oldest) = unseen.min_by_key(|u| u.1).map(|u| u.0.clone()) else {
                break;
            };
            rooms.remove(&oldest);
        }
    }
    let last = rooms.values().map(|k| k.2 + 1).max().unwrap_or(0);
    let kept = rooms
        .entry(at)
        .or_insert_with(|| (room, Seen::default(), last));
    kept.0 = room;
    kept.1.mark(ctx);
    kept.2 = last;
}

/// Whether the block drawn `h` high keeps to its `room`: as high as it was measured, more or
/// less by no more than its bound (`Room::bound`).
pub(crate) fn keeps_to(room: Room, h: f32) -> bool {
    (h - room.points).abs() <= room.bound()
}

/// `lines` (the first is line `first` of the note) were drawn by `md::render`, each block in
/// the column's `room` (`md::block_room`) and as high as `drawn` says: in a debug build, where
/// they are the note's own (depth 0), each that is measured sure must keep to its room
/// (`Gauge::blocks`, `keeps_to`).
pub(super) fn check(
    ui: &egui::Ui,
    (lines, first): (&[&str], usize),
    rx: &Rx,
    room: egui::Rect,
    drawn: &[(&Block, f32)],
) {
    if !cfg!(debug_assertions)
        || rx.depth > 0
        || !column(ui)
        || ui.is_sizing_pass()
        || ui.ctx().will_discard()
    {
        return;
    }
    let gauge = Gauge::new(ui.ctx(), ui.style(), place_of(ui));
    // (a check, not what the view measures: not counted)
    #[cfg(test)]
    let measured = MEASURED.get();
    let rooms = gauge.blocks(lines, first, rx, room.width());
    #[cfg(test)]
    MEASURED.set(measured);
    assert!(
        rooms.iter().map(|r| r.0).eq(drawn.iter().map(|d| d.0.line)),
        "the blocks drawn are those measured"
    );
    for (&(b, h), &(_, room)) in drawn.iter().zip(&rooms) {
        assert!(
            !room.sure || keeps_to(room, h),
            "line {} ({:?}) drawn {h} high, {room:?}",
            b.line,
            b.kind
        );
        #[cfg(test)]
        CHECKED.with(|c| c.borrow_mut().push((kind_name(&b.kind), h, room)));
    }
}

/// A block of the live preview (`lines[s..e]` of the note) was drawn in a scope from `top` of
/// a column, in its `room` (`md::block_room`): in a debug build, where it is measured sure, it
/// must keep to its room (`Gauge::live`, `keeps_to`).
pub(crate) fn drawn_live(
    ui: &egui::Ui,
    (top, room): (f32, egui::Rect),
    block: (usize, usize),
    rx: &Rx,
) {
    if cfg!(debug_assertions) && column(ui) && !ui.is_sizing_pass() && !ui.ctx().will_discard() {
        let h = ui.cursor().top() - top;
        #[cfg(test)]
        let measured = MEASURED.get();
        let room = Gauge::new(ui.ctx(), ui.style(), place_of(ui)).live(block, rx, room.width());
        #[cfg(test)]
        MEASURED.set(measured);
        assert!(
            !room.sure || keeps_to(room, h),
            "lines {block:?} drawn {h} high, {room:?}"
        );
        #[cfg(test)]
        CHECKED.with(|c| c.borrow_mut().push(("live".to_string(), h, room)));
    }
}

#[cfg(test)]
pub(super) fn kind_name(kind: &Kind) -> String {
    let name = format!("{kind:?}");
    name[..name.find([' ', '(']).unwrap_or(name.len())].to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extras::review_tests::Vault;
    use std::collections::{BTreeMap, BTreeSet};
    use std::path::Path;

    /// A note with every kind of block, written to wrap in a narrow column.
    const NOTE: &str = "---
title: Properties long enough to wrap in the narrow column of the test
tags: [a, b]
---
# A heading long enough to wrap in the narrow column, findme
Text with **bold**, *italic*, `code`, [[Other|a link]], ==mark==, #tag, findme and a note[^1].

## A heading that folds
under it

- a bullet long enough to wrap in the narrow column of the test, findme
\t- nested
\t\t12. nested number long enough to wrap in the narrow column of the test
- [ ] a task
- [x] a task done, long enough to wrap in the narrow column of the test
3. a number

> a quote long enough to wrap in the narrow column of the test, findme
> > a quote in a quote

> [!note] A callout
> its body, long enough to wrap in the narrow column of the test

> [!tip]- A callout that starts folded
> hidden

```rust
fn main() { println!(\"a line of code long enough to be wider than the column\"); }
```

```base
views: []
```

```mermaid
graph TD
A[Start] --> B{Is it?}
B --> C[End]
```

$$
e^{i \\pi} + 1 = 0
$$

| Name | A header long enough to wrap |
|---|---|
| a cell long enough to wrap in its column, findme | 2 |
| **bold** | `code` |

***

%% a comment %%

![[Other]]
![[pic.png]]
![[pic.svg|120]]
![[gone.png]]
![[data.csv]]
![[Interview recording with a long filename.mp3]]

A_word_without_any_space_in_it_that_is_wider_than_any_column_it_is_drawn_in and text after it.

[^1]: A footnote long enough to wrap in the narrow column of the test.
";

    /// Where and how a note is drawn in a test: in a column `width` wide whose top is at
    /// `start` (anywhere: far down, off egui's grid), its text `size` points.
    #[derive(Clone, Copy, Debug)]
    struct At {
        width: f32,
        start: f32,
        size: f32,
    }

    const TOP: At = At {
        width: 700.0,
        start: 0.0,
        size: 14.0,
    };

    /// One frame of the note `rel` of `app` in a column `at`, as the live preview draws it or as
    /// the reading view does (`md::render`).
    fn frame(app: &mut crate::App, ctx: &egui::Context, rel: &str, at: At, live: bool, dark: bool) {
        let (mut out, _) = frame_with(app, ctx, (rel, at), (live, dark), vec![]);
        out.textures_delta.clear();
    }

    /// `frame` with `events`: what it drew, and what the view asked for.
    fn frame_with(
        app: &mut crate::App,
        ctx: &egui::Context,
        (rel, at): (&str, At),
        (live, dark): (bool, bool),
        events: Vec<egui::Event>,
    ) -> (egui::FullOutput, Vec<crate::Act>) {
        let (rel, dir) = (
            Path::new(rel),
            app.core.vault.folder().unwrap().to_path_buf(),
        );
        let p = crate::md::pal(dark);
        let resolve = |name: &str| {
            let folder = rel.parent().unwrap_or(Path::new(""));
            [name.to_string(), format!("{name}.md")]
                .into_iter()
                .flat_map(|f| [folder.join(&f), PathBuf::from(f)])
                .find(|f| dir.join(f).is_file())
        };
        let link = |_: &Path, _: &str| None;
        let text = (app.core.vault.note(rel).map(|n| n.text.clone())).unwrap_or_default();
        let lines: Vec<&str> = text.split('\n').collect();
        let folded = app.folds.get(rel).cloned().unwrap_or_default();
        let mut acts = vec![];
        let input = egui::RawInput {
            events,
            ..Default::default()
        };
        let out = ctx.run_ui(input, |ui| {
            let column = egui::Rect::from_min_size(
                egui::pos2(0.0, at.start),
                Vec2::new(at.width, 1_000_000.0),
            );
            ui.scope_builder(egui::UiBuilder::new().max_rect(column), |ui| {
                let rx = Rx {
                    local: Some((rel, &link)),
                    ..Rx::new(&p, at.size, &dir, &resolve, &crate::md::NoTexts)
                };
                if live {
                    app.live_preview(ui, rel, &rx, &mut acts, &mut vec![]);
                } else {
                    let same = crate::md::same_lines(&lines);
                    let rx = Rx {
                        lines: &lines,
                        same: &same,
                        folded: &folded,
                        texts: &app.core.vault,
                        ..rx
                    };
                    crate::md::render(ui, &lines, 0, &rx, &mut vec![]);
                }
            });
        });
        (out, acts)
    }

    /// The blocks checked since the last call (`CHECKED`): each kept to its room (`keeps_to`),
    /// whether it was measured sure or (as last drawn, in this frame) not.
    fn checked(at: impl std::fmt::Debug) -> Vec<(String, f32, Room)> {
        let all = CHECKED.with(|c| c.take());
        for (kind, h, room) in &all {
            assert!(keeps_to(*room, *h), "{at:?} {kind}: {h} {room:?}");
        }
        all
    }

    /// `checked`, where the note was drawn from the top of its column: each block measured
    /// sure is drawn exactly as high as it was measured.
    fn exactly(at: impl std::fmt::Debug) -> Vec<(String, f32, Room)> {
        let all = checked(&at);
        for (kind, h, room) in &all {
            assert!(
                !room.sure || *h == room.points,
                "{at:?} {kind}: {h} {room:?}"
            );
        }
        all
    }

    fn png(w: u32, h: u32) -> Vec<u8> {
        let mut b = std::io::Cursor::new(vec![]);
        image::RgbaImage::new(w, h)
            .write_to(&mut b, image::ImageFormat::Png)
            .unwrap();
        b.into_inner()
    }

    /// Each block of every kind, in both modes, at two widths (one where they wrap), two
    /// zooms, both themes, folded and not, with a find marked in it, keeps to its room; and so
    /// does each far down a note at zooms that put places off egui's grid (110 %, 125 %), from
    /// a place on the grid and off it, and in a column narrower than some blocks are wide.
    #[test]
    #[cfg_attr(
        not(debug_assertions),
        ignore = "drawing checks its rooms in a debug build"
    )]
    fn every_kind_of_block_keeps_to_its_room() {
        let png = png(300, 150);
        let (vault, mut app) = Vault::open(
            "measure-kinds",
            &[
                ("Note.md", NOTE.as_bytes()),
                ("Other.md", b"# Other\n- an item\n\ttext of it"),
                ("pic.png", &png),
                (
                    "pic.svg",
                    br#"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="80"/>"#,
                ),
                ("data.csv", b"a,b\n1,2"),
                ("Interview recording with a long filename.mp3", b""),
            ],
        );
        let ctx = egui::Context::default();
        crate::install_fonts(&ctx);
        crate::svg::install(&ctx);
        // (the size of the pictures read first: in the frame egui begins to load them, they
        // take the room of that size)
        for pic in ["pic.png", "pic.svg"] {
            crate::files::picture_size(&ctx, &vault.0.join(pic));
        }
        crate::loads::settle();
        crate::md::set_find("findme");
        let mut seen: BTreeMap<bool, BTreeSet<String>> = BTreeMap::new();
        let mut draw = |app: &mut crate::App, at: At, live, folded, dark, zoom| {
            // the heading that folds, the bullet with items under it, the callouts
            let folds = if folded { vec![7, 10, 22, 25] } else { vec![] };
            app.folds.insert("Note.md".into(), folds);
            crate::apply_theme(&ctx, dark);
            ctx.set_zoom_factor(zoom);
            CHECKED.with(|c| c.borrow_mut().clear());
            for _ in 0..2 {
                frame(app, &ctx, "Note.md", at, live, dark);
            }
            let check = if at.start == 0.0 { exactly } else { checked };
            for (kind, _, room) in check((at, live, folded, dark, zoom)) {
                if room.sure {
                    seen.entry(live).or_default().insert(kind);
                }
            }
        };
        for live in [false, true] {
            for folded in [false, true] {
                for dark in [false, true] {
                    for zoom in [1.0, 1.1, 1.25] {
                        for width in [700.0, 260.0] {
                            draw(&mut app, At { width, ..TOP }, live, folded, dark, zoom);
                        }
                    }
                }
            }
            // far down (past 2^15 points, where `f32` holds a 256th of a point), on the grid
            // and off it, above the top (scrolled), across 2^15; and narrower than the player
            // and the long word are wide
            for zoom in [1.1, 1.25] {
                for start in [40_000.0, 40_000.12, -40_000.0, 32_000.0] {
                    let at = At {
                        width: 260.0,
                        start,
                        size: 16.0,
                    };
                    draw(&mut app, at, live, false, false, zoom);
                }
            }
            draw(
                &mut app,
                At {
                    width: 150.0,
                    ..TOP
                },
                live,
                false,
                false,
                1.0,
            );
            // (a text size whose marks and rows are off egui's grid, as a slide's)
            for size in [13.7, 31.888_89] {
                draw(&mut app, At { size, ..TOP }, live, false, false, 1.0);
            }
        }
        crate::md::set_find("");
        let every = "Blank Callout Code Embed Footnote FrontMatter Heading Item Math Mermaid \
            Quote Rule Table Text";
        let every: BTreeSet<String> = every.split_whitespace().map(String::from).collect();
        // (the reading view draws a base of the note as its code; the live preview draws its
        // rows, draws the properties in a view of their own, and blank lines as no block)
        let mut reading = every.clone();
        reading.insert("Base".into());
        let mut live = every.clone();
        live.remove("FrontMatter");
        live.remove("Blank");
        live.insert("live".into());
        assert_eq!(seen.get(&false), Some(&reading));
        assert_eq!(seen.get(&true), Some(&live));
    }

    /// A slide is drawn from a place off egui's grid (the window's height less a margin of 9 %
    /// of it), in a column whose edges are off it too (10 % of the window's width): each block
    /// keeps to its room, a picture fitted to the width it is drawn at as well.
    #[test]
    #[cfg_attr(
        not(debug_assertions),
        ignore = "drawing checks its rooms in a debug build"
    )]
    fn a_slide_off_the_grid_keeps_to_its_rooms() {
        let talk =
            b"Hello\n\n![[portrait.png]]\n\nA second paragraph, long enough to wrap on a slide of \
            a small window at the size slides are shown at, and then some more.";
        let (vault, mut app) = Vault::open(
            "measure-slides",
            &[("Talk.md", talk), ("portrait.png", &png(768, 1024))],
        );
        app.slides = Some(("Talk.md".into(), 0));
        let ctx = egui::Context::default();
        crate::install_fonts(&ctx);
        crate::svg::install(&ctx);
        crate::files::picture_size(&ctx, &vault.0.join("portrait.png"));
        crate::loads::settle();
        let p = crate::md::pal(true);
        for (window, scale) in [((1024.0, 768.0), 1.0), ((952.0, 768.0), 2.0)] {
            for zoom in [1.0, 1.1, 1.25] {
                ctx.set_zoom_factor(zoom);
                for _ in 0..2 {
                    let mut input = egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            Vec2::from(window),
                        )),
                        ..Default::default()
                    };
                    input
                        .viewports
                        .entry(egui::ViewportId::ROOT)
                        .or_default()
                        .native_pixels_per_point = Some(scale);
                    let mut out = ctx.run_ui(input, |ui| app.slides_ui(ui.ctx(), &p));
                    out.textures_delta.clear();
                }
                let all = checked((window, scale, zoom));
                assert!(all.iter().any(|c| c.0 == "Embed" && c.2.sure), "{all:?}");
            }
        }
    }

    /// A line or a cell drawn wider than its container (an inline code that does not break)
    /// does not widen it for the lines or cells after it: a cell of a table below one that
    /// overflows its column, and a line of a callout below one that overflows the frame, wrap
    /// at the width they are measured at. `first` overflows the width `w`, found where `then`
    /// wraps at `w` and not at the width `first` was drawn.
    #[test]
    #[cfg_attr(
        not(debug_assertions),
        ignore = "drawing checks its rooms in a debug build"
    )]
    fn a_line_drawn_wider_does_not_widen_the_lines_after_it() {
        let size = 16.0;
        let (_vault, mut app) = Vault::open("measure-inherit", &[]);
        let dir = app.core.vault.folder().unwrap().to_path_buf();
        let ctx = egui::Context::default();
        crate::install_fonts(&ctx);
        let p = crate::md::pal(true);
        let resolve = |_: &str| None;
        // (two of `texts` and a width on the grid where the first overflows it and the second
        // wraps at it and not at the first's width)
        let texts = [
            "`package-version`5",
            "`package-version`4",
            "`production-release-version-`5",
            "`production-release-version-`4",
            "`release-version`5",
        ];
        let find = |size: f32| {
            let mut found = None;
            ctx.run_ui(egui::RawInput::default(), |ui| {
                let rx = Rx::new(&p, size, &dir, &resolve, &crate::md::NoTexts);
                let galley = |s: &str, wrap: f32| {
                    let job = para(s, size, false, false, &rx, ui.style(), wrap).job;
                    ui.fonts_mut(|f| f.layout_job(job))
                };
                for first in texts {
                    let mut w = 60.0;
                    while found.is_none() && w < 240.0 {
                        let wide = galley(first, w).size().x;
                        if wide > w {
                            let then = texts.iter().filter(|t| **t != first);
                            found = then
                                .filter(|t| galley(t, w).rows.len() != galley(t, wide).rows.len())
                                .map(|t| (first, *t, w))
                                .next();
                        }
                        w += 1.0 / 32.0;
                    }
                }
            })
            .textures_delta
            .clear();
            found.expect("a width the first text overflows")
        };
        let (first, then, colw) = find(size * 0.95);
        let table = format!("| Key | Value |\n|---|---|\n| {first} | A |\n| {then} | B |");
        let margin = super::frame(Boxed::Table, &p).total_margin().sum().x;
        let table_width = 2.0 * (colw + TABLE_GAP.x) + margin;
        let (first, then, inner) = find(size);
        let callout = format!("> [!note] Versions\n> {first}\n> {then}");
        let margin = super::frame(Boxed::Callout, &p).total_margin().sum().x;
        for (note, width, kind) in [
            (table, table_width, "Table"),
            (callout, inner + margin, "Callout"),
        ] {
            std::fs::write(dir.join("Note.md"), note).unwrap();
            app.rescan();
            let at = At {
                width,
                start: 0.0,
                size,
            };
            for live in [false, true] {
                for _ in 0..2 {
                    frame(&mut app, &ctx, "Note.md", at, live, true);
                }
                let all = exactly((kind, width, live));
                assert!(all.iter().any(|c| c.2.sure), "{all:?}");
            }
        }
    }

    /// A cell of a table wraps where it is measured to wrap: in a column whose share of the
    /// width of the table (a third of it) is off egui's grid, which egui takes the edges of a
    /// cell to, a text that fits the cell as drawn but not the share as reckoned (or the
    /// other way round).
    #[test]
    #[cfg_attr(
        not(debug_assertions),
        ignore = "drawing checks its rooms in a debug build"
    )]
    fn a_table_cell_wraps_as_it_is_measured() {
        let (size, zoom) = (16.0, 1.1);
        let (_vault, mut app) = Vault::open("measure-cells", &[]);
        let dir = app.core.vault.folder().unwrap().to_path_buf();
        let ctx = egui::Context::default();
        crate::install_fonts(&ctx);
        ctx.set_zoom_factor(zoom);
        let p = crate::md::pal(true);
        let resolve = |_: &str| None;
        // (the room of a table of three columns whose first cell's text wraps at a third of
        // it, and not at the third taken to the grid, or the other way round)
        let mut found = None;
        for text in ["`feature` flag", "two words"] {
            ctx.run_ui(egui::RawInput::default(), |ui| {
                let rx = Rx::new(&p, size, &dir, &resolve, &crate::md::NoTexts);
                let galley = |wrap: f32| {
                    let job = para(text, size * 0.95, true, false, &rx, ui.style(), wrap).job;
                    ui.fonts_mut(|f| f.layout_job(job))
                };
                let w = galley(f32::INFINITY).size().x;
                let rows = |wrap: f32| galley(wrap).rows.len();
                for k in 0..256 {
                    let room = (w * 3.0 + TABLE_GAP.x * 3.0).floor_ui() + k as f32 / 32.0 - 6.5;
                    let share = (room - TABLE_GAP.x * 3.0) / 3.0;
                    if found.is_none() && rows(share) != rows(share.round_ui()) {
                        found = Some((text, room));
                    }
                }
            })
            .textures_delta
            .clear();
        }
        let (text, room) = found.expect("a text that wraps at the share and not at its grid");
        let note = format!("| {text} | A | B |\n|---|---|---|\n| x | y | z |");
        std::fs::write(dir.join("Note.md"), note).unwrap();
        app.rescan();
        let margin = super::frame(Boxed::Table, &p).total_margin().sum().x;
        let at = At {
            width: room + margin,
            start: 0.0,
            size,
        };
        for _ in 0..2 {
            frame(&mut app, &ctx, "Note.md", at, false, true);
        }
        let all = checked((text, room));
        assert!(all.iter().any(|c| c.0 == "Table" && c.2.sure), "{all:?}");
    }

    /// A long block keeps to its room wherever it is drawn: a table of 60 rows whose cells
    /// wrap, a list of 60 items and a callout of 60 lines that wrap, at 110 % and 125 %, in both
    /// modes, take exactly their rooms at the top of a note, and within their bounds far down,
    /// above the top as it is scrolled, and across 2^15 points.
    #[test]
    #[cfg_attr(
        not(debug_assertions),
        ignore = "drawing checks its rooms in a debug build"
    )]
    fn a_long_block_keeps_to_its_room_anywhere() {
        let wraps = "long enough to wrap in the narrow column of the test";
        let mut note = String::from("| n | what |\n|---|---|\n");
        for i in 0..60 {
            note += &format!("| {i} | a description {wraps} |\n");
        }
        note += "\n";
        for i in 0..60 {
            note += &format!("- item {i}, {wraps}\n");
        }
        note += "\n> [!note] A long callout\n";
        for i in 0..60 {
            note += &format!("> line {i}, {wraps}\n");
        }
        let (_vault, mut app) = Vault::open("measure-long", &[("Long.md", note.as_bytes())]);
        let ctx = egui::Context::default();
        crate::install_fonts(&ctx);
        for zoom in [1.1, 1.25] {
            ctx.set_zoom_factor(zoom);
            // (at the top, far down, above the top and across 2^15 points)
            for start in [0.0, 40_000.0, -40_000.0, 30_000.0] {
                for live in [false, true] {
                    let at = At {
                        width: 260.0,
                        start,
                        size: 16.0,
                    };
                    for _ in 0..2 {
                        frame(&mut app, &ctx, "Long.md", at, live, true);
                    }
                    let check = if start == 0.0 { exactly } else { checked };
                    let all = check((zoom, start, live));
                    let kinds = if live {
                        &["live"][..]
                    } else {
                        &["Table", "Item", "Callout"]
                    };
                    for kind in kinds {
                        assert!(all.iter().any(|c| c.0 == *kind), "{kind}");
                    }
                }
            }
        }
    }

    /// A row of a table whose cells wrap to many rows: each cell is drawn from its row's top
    /// (not centred in the height a cell before it drew, as egui's grid would), the next row
    /// below the tallest, and measured so. With the tall cell first or second, three columns,
    /// several such rows in sequence.
    #[test]
    #[cfg_attr(
        not(debug_assertions),
        ignore = "drawing checks its rooms in a debug build"
    )]
    fn a_table_row_below_a_tall_one_is_measured_as_the_grid_places_it() {
        let a = "The mobile app sends a separate request for every attachment each time a note \
            is opened.";
        let b = "The mobile app sends a single request for all attachments each time a note is \
            opened.";
        let c = "The desktop app downloads every attachment again whenever the user switches \
            between notes.";
        let tables = [
            format!("| Before | After |\n|---|---|\n| {a} | {b} |\n| {c} | Pending |"),
            format!("| Before | After |\n|---|---|\n| {a} | {b} |\n| Pending | {c} |"),
            format!(
                "| A | B | C |\n|---|---|---|\n| {a} | {b} | {c} |\n| {c} | Pending | z |\n\
                | q | {a} | {b} |"
            ),
        ];
        let (_vault, mut app) = Vault::open("measure-tall-rows", &[]);
        let dir = app.core.vault.folder().unwrap().to_path_buf();
        let ctx = egui::Context::default();
        crate::install_fonts(&ctx);
        for (i, table) in tables.iter().enumerate() {
            std::fs::write(dir.join("Note.md"), table).unwrap();
            app.rescan();
            for zoom in [1.0, 1.1, 1.25] {
                ctx.set_zoom_factor(zoom);
                for width in [200.0, 260.0, 330.0] {
                    for live in [false, true] {
                        let at = At {
                            width,
                            start: 0.0,
                            size: 16.0,
                        };
                        for _ in 0..2 {
                            frame(&mut app, &ctx, "Note.md", at, live, true);
                        }
                        let all = exactly((i, zoom, width, live));
                        assert!(all.iter().any(|c| c.2.sure), "{all:?}");
                    }
                }
            }
        }
    }

    /// A picture shown twice in a note whose size comes while the note is drawn is drawn and
    /// measured with one size in the whole pass: the one the pass began with.
    #[test]
    #[cfg_attr(
        not(debug_assertions),
        ignore = "drawing checks its rooms in a debug build"
    )]
    fn a_picture_shown_twice_has_one_size_in_a_pass() {
        let note = "![[wide.png]]\n\nA paragraph between.\n\n![[wide.png]]";
        let gate = RefCell::new(Some(crate::loads::hold()));
        let (vault, _app) = Vault::open(
            "measure-twice",
            &[("Note.md", note.as_bytes()), ("wide.png", &png(400, 100))],
        );
        let ctx = egui::Context::default();
        crate::install_fonts(&ctx);
        crate::svg::install(&ctx);
        let lines: Vec<&str> = note.split('\n').collect();
        // (the size of the picture is read once the picture was asked for a second time)
        let asked = std::cell::Cell::new(0);
        let resolve = |name: &str| {
            asked.set(asked.get() + 1);
            if asked.get() == 2
                && let Some(gate) = gate.borrow_mut().take()
            {
                gate.release();
                crate::loads::settle();
            }
            Some(PathBuf::from(name))
        };
        let p = crate::md::pal(true);
        let mut drawn = vec![];
        for _ in 0..2 {
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                let rx = Rx {
                    lines: &lines,
                    ..Rx::new(&p, 14.0, &vault.0, &resolve, &crate::md::NoTexts)
                };
                crate::md::render(ui, &lines, 0, &rx, &mut vec![]);
            });
            out.textures_delta.clear();
            let all = checked("twice");
            let pictures = all.iter().filter(|c| c.0 == "Embed");
            drawn.push(pictures.map(|c| (c.1, c.2.sure)).collect::<Vec<_>>());
        }
        // (the first pass: egui's placeholder both times; the next: the size read, both times)
        assert_eq!(drawn[0][0], drawn[0][1]);
        assert!(!drawn[0][0].1);
        assert_eq!(drawn[1][0], drawn[1][1]);
        assert!(drawn[1][0].1 && drawn[1][0].0 < drawn[0][0].0, "{drawn:?}");
    }

    /// A block wider than the column (a sound's player with a long name in a narrow pane) does
    /// not widen the column for the blocks after it: they wrap at its width, as they are
    /// measured.
    #[test]
    #[cfg_attr(
        not(debug_assertions),
        ignore = "drawing checks its rooms in a debug build"
    )]
    fn a_block_wider_than_the_column_does_not_widen_it() {
        let note = "![[Interview recording with a long filename.mp3]]\n\nA paragraph after the \
            player, long enough to wrap in the narrow pane it is drawn in, and some more words.";
        let (_vault, mut app) = Vault::open(
            "measure-wide",
            &[
                ("Note.md", note.as_bytes()),
                ("Interview recording with a long filename.mp3", b""),
            ],
        );
        let ctx = egui::Context::default();
        crate::install_fonts(&ctx);
        for live in [false, true] {
            for _ in 0..2 {
                frame(
                    &mut app,
                    &ctx,
                    "Note.md",
                    At {
                        width: 240.0,
                        ..TOP
                    },
                    live,
                    true,
                );
            }
            let all = checked(live);
            assert!(
                all.iter()
                    .any(|c| c.0 == if live { "live" } else { "Text" } && c.2.sure)
            );
        }
    }

    /// The same file embedded twice in a note keeps a room for each embed, by which of the
    /// two it is: kept, and each measured as it was drawn, as lines are typed above them.
    #[test]
    #[cfg_attr(
        not(debug_assertions),
        ignore = "drawing checks its rooms in a debug build"
    )]
    fn the_same_embed_twice_keeps_a_room_for_each() {
        let note = "![[log.txt]]\n\nA paragraph between.\n\n![[log.txt]]";
        let log = (0..40).map(|i| format!("line {i}\n")).collect::<String>();
        let (vault, mut app) = Vault::open(
            "measure-twice-kept",
            &[("Note.md", note.as_bytes()), ("log.txt", log.as_bytes())],
        );
        let ctx = egui::Context::default();
        crate::install_fonts(&ctx);
        let kept = || {
            ROOMS.with(|r| {
                let r = r.borrow();
                let mut k: Vec<_> = (r.iter())
                    .filter(|(w, _)| w.1.as_deref() == Some(Path::new("Note.md")))
                    .map(|(w, k)| (w.2.clone(), k.0))
                    .collect();
                k.sort_by(|a, b| a.0.cmp(&b.0));
                k
            })
        };
        let mut drawn = vec![];
        for text in [note.to_string(), format!("Typed above.\n\n{note}")] {
            std::fs::write(vault.0.join("Note.md"), &text).unwrap();
            app.rescan();
            for _ in 0..3 {
                frame(&mut app, &ctx, "Note.md", TOP, false, true);
                crate::loads::settle();
            }
            checked("twice");
            drawn.push(kept());
        }
        assert_eq!(drawn[0].len(), 2, "{drawn:?}");
        assert_eq!(drawn[0], drawn[1], "kept as lines are typed above");
    }

    /// A block of the live preview drawn wider than the column (a sound's player with a long
    /// name in a narrow pane) answers a right click where it drew past the column: the editor
    /// opens on it.
    #[test]
    fn a_block_drawn_wider_than_the_column_answers_there() {
        let name = "Interview recording with a long filename.mp3";
        let note = format!("![[{name}]]\n\nA paragraph after it.");
        let (_vault, mut app) = Vault::open(
            "measure-wide-click",
            &[("Note.md", note.as_bytes()), (name, b"")],
        );
        let ctx = egui::Context::default();
        crate::install_fonts(&ctx);
        let at = At {
            width: 240.0,
            ..TOP
        };
        let run = |app: &mut crate::App, events| {
            let (mut out, acts) = frame_with(app, &ctx, ("Note.md", at), (true, true), events);
            out.textures_delta.clear();
            (out.shapes, acts)
        };
        run(&mut app, vec![]);
        // (a point of a text drawn past the column)
        let (shapes, _) = run(&mut app, vec![]);
        let past = shapes.iter().find_map(|s| {
            let r = s.shape.visual_bounding_rect();
            let text = matches!(s.shape, egui::Shape::Text(_));
            (text && r.right() > at.width + 4.0).then(|| egui::pos2(r.right() - 2.0, r.center().y))
        });
        let past = past.expect("a text drawn past the column");
        let button = |pressed| egui::Event::PointerButton {
            pos: past,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        run(&mut app, vec![egui::Event::PointerMoved(past)]);
        run(&mut app, vec![button(true)]);
        let (_, acts) = run(&mut app, vec![button(false)]);
        assert!(
            acts.iter().any(|a| matches!(a, crate::Act::StartEdit(..))),
            "right-clicked at {past:?}"
        );
    }

    /// The rooms of blocks with content of their own are kept where they are: two notes with
    /// one base whose rows depend on the note (`this`) each have their own.
    #[test]
    #[cfg_attr(
        not(debug_assertions),
        ignore = "drawing checks its rooms in a debug build"
    )]
    fn the_room_of_a_base_is_kept_for_its_note() {
        let note = "```base\nfilters:\n  and:\n    - file.inFolder(this.file.folder)\nviews:\n  \
            - type: table\n    name: T\n```\n";
        let (_vault, mut app) = Vault::open("measure-kept", &[]);
        let dir = app.core.vault.folder().unwrap().to_path_buf();
        for (f, text) in [
            ("A/Note.md", note),
            ("A/one.md", "1"),
            ("A/two.md", "2"),
            ("A/three.md", "3"),
            ("B/Note.md", note),
        ] {
            std::fs::create_dir_all(dir.join(f).parent().unwrap()).unwrap();
            std::fs::write(dir.join(f), text).unwrap();
        }
        app.rescan();
        let ctx = egui::Context::default();
        crate::install_fonts(&ctx);
        let drawn = |app: &mut crate::App, rel: &str| {
            for _ in 0..2 {
                frame(app, &ctx, rel, TOP, true, true);
            }
            let all = checked(rel);
            all.iter().find(|c| c.0 == "live").map(|c| c.1)
        };
        let a = drawn(&mut app, "A/Note.md");
        let b = drawn(&mut app, "B/Note.md");
        assert_ne!(a, b, "the notes' bases have rows of their own");
        // (the base of A, measured after B was drawn: as A's was drawn)
        let lines: Vec<&str> = note.split('\n').collect();
        let (p, resolve) = (crate::md::pal(true), |_: &str| None);
        let (base, link): (crate::md::DrawBase, _) = (&|_, _, _, _| {}, |_: &Path, _: &str| None);
        let mut room = None;
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            let rx = Rx {
                lines: &lines,
                base: Some(base),
                local: Some((Path::new("A/Note.md"), &link)),
                ..Rx::new(&p, 14.0, &dir, &resolve, &crate::md::NoTexts)
            };
            let gauge = Gauge::new(ui.ctx(), ui.style(), egui::Id::NULL);
            room = Some(gauge.live(crate::md::blocks(&lines)[0], &rx, TOP.width));
        });
        out.textures_delta.clear();
        assert_eq!(room.map(|r| r.points), a);
    }

    /// The rooms kept are bounded: a YAML typed into a note (a new base with each key) leaves
    /// at most `KEPT_ROOMS` behind; those drawn in the last two passes of their window stay,
    /// also in the window of a popped-out tab opened after the main window had run a while.
    #[test]
    fn the_rooms_kept_are_bounded() {
        let ctx = egui::Context::default();
        let popped = egui::ViewportId::from_hash_of("popped out");
        let rooms = RefCell::new(HashMap::new());
        let at = |key: &str| (egui::Id::NULL, None, key.to_string());
        let run_with = |main: &mut dyn FnMut(&mut egui::Ui),
                        windows: &mut [crate::seen::Window<'_>]| {
            crate::seen::frame(&ctx, main, windows)
                .textures_delta
                .clear();
        };
        for _ in 0..300 {
            run_with(&mut |_| {}, &mut []);
        }
        for pass in 0..200 {
            let mut main = |ui: &mut egui::Ui| {
                let mut rooms = rooms.borrow_mut();
                keep(&mut rooms, at("shown"), 1.0, ui.ctx());
                keep(&mut rooms, at(&format!("typed {pass}")), 1.0, ui.ctx());
            };
            // (its room is still kept as the window measures it, after the main window's pass)
            let mut popped_out = |ui: &mut egui::Ui| {
                let mut rooms = rooms.borrow_mut();
                assert!(
                    pass == 0 || rooms.contains_key(&at("popped out")),
                    "pass {pass}"
                );
                keep(&mut rooms, at("popped out"), 1.0, ui.ctx());
            };
            run_with(&mut main, &mut [(popped, &mut popped_out)]);
            let rooms = rooms.borrow();
            assert!(rooms.len() <= KEPT_ROOMS, "pass {pass}");
            assert!(rooms.contains_key(&at("shown")), "pass {pass}");
        }
    }

    /// A picture replaced by one of another shape (an animated one, whose textures egui keeps
    /// by frame) is shown anew where the watcher let go of it (`files::forget_picture`), and a
    /// picture is painted in its own proportions only.
    #[test]
    fn a_replaced_picture_is_shown_anew_in_its_own_proportions() {
        let gif = |w: u32, h: u32| {
            let mut b = std::io::Cursor::new(vec![]);
            image::RgbaImage::new(w, h)
                .write_to(&mut b, image::ImageFormat::Gif)
                .unwrap();
            b.into_inner()
        };
        let note = "![[moving.gif]]";
        let (vault, _app) = Vault::open(
            "measure-gif",
            &[("Note.md", note.as_bytes()), ("moving.gif", &gif(40, 10))],
        );
        let path = vault.0.join("moving.gif");
        let ctx = egui::Context::default();
        crate::install_fonts(&ctx);
        crate::svg::install(&ctx);
        let p = crate::md::pal(true);
        let resolve = |name: &str| Some(PathBuf::from(name));
        // the size of the texture painted, in its own proportions
        let painted = || {
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                let rx = Rx::new(&p, 14.0, &vault.0, &resolve, &crate::md::NoTexts);
                crate::md::render(ui, &[note], 0, &rx, &mut vec![]);
            });
            out.textures_delta.clear();
            crate::loads::settle();
            let mut seen = None;
            for s in &out.shapes {
                if let egui::Shape::Rect(r) = &s.shape
                    && let Some(b) = &r.brush
                    && let Some(meta) = ctx.tex_manager().read().meta(b.fill_texture_id)
                {
                    let [w, h] = meta.size;
                    let t = Vec2::new(w as f32, h as f32);
                    let (a, b) = (t.x / t.y, r.rect.width() / r.rect.height());
                    assert!((a - b).abs() < 0.01 * a, "{t:?} painted in {:?}", r.rect);
                    seen = Some(t);
                }
            }
            seen
        };
        let until = |size: Vec2| {
            for _ in 0..500 {
                if painted() == Some(size) {
                    return true;
                }
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
            false
        };
        assert!(until(Vec2::new(40.0, 10.0)), "the picture is shown");
        std::fs::write(&path, gif(10, 40)).unwrap();
        // (its new size read, while egui still holds the picture of before: that one, in its
        // own proportions, in the room of the new one)
        crate::files::forget(&path);
        for _ in 0..20 {
            painted();
        }
        // (as the watcher lets go of a file changed)
        crate::files::forget_picture(&ctx, &crate::md::file_uri(&path));
        assert!(until(Vec2::new(10.0, 40.0)), "the new picture is shown");
    }

    /// A block that shows content of its own is measured, before it was ever drawn, as high as
    /// it is drawn while that content comes (R5); once drawn, as high as it was drawn (R6).
    #[test]
    #[cfg_attr(
        not(debug_assertions),
        ignore = "drawing checks its rooms in a debug build"
    )]
    fn a_block_with_content_of_its_own_is_measured_as_it_waits_for_it() {
        let note = "```base\nviews: []\n```\n\n![[data.csv]]\n";
        // (what they show is held from the start: the first frame draws them waiting)
        let gate = crate::loads::hold();
        let (_vault, mut app) = Vault::open(
            "measure-waits",
            &[("Note.md", note.as_bytes()), ("data.csv", b"a,b\n1,2\n3,4")],
        );
        let dir = app.core.vault.folder().unwrap().to_path_buf();
        let ctx = egui::Context::default();
        crate::install_fonts(&ctx);
        crate::apply_theme(&ctx, true);
        let lines: Vec<&str> = note.split('\n').collect();
        let spans = crate::md::blocks(&lines);
        let (p, resolve) = (crate::md::pal(true), |n: &str| Some(PathBuf::from(n)));
        let (base, link): (crate::md::DrawBase, _) = (&|_, _, _, _| {}, |_: &Path, _: &str| None);
        let measured = || {
            let mut rooms = vec![];
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                let gauge = Gauge::new(ui.ctx(), ui.style(), egui::Id::NULL);
                let rx = Rx {
                    lines: &lines,
                    base: Some(base),
                    local: Some((Path::new("Note.md"), &link)),
                    ..Rx::new(&p, 14.0, &dir, &resolve, &crate::md::NoTexts)
                };
                rooms = (spans.iter()).map(|&b| gauge.live(b, &rx, 700.0)).collect();
            });
            out.textures_delta.clear();
            rooms
        };
        let drawn = |app: &mut crate::App| {
            CHECKED.with(|c| c.borrow_mut().clear());
            frame(app, &ctx, "Note.md", TOP, true, true);
            let live = (checked("waits").into_iter()).filter(|c| c.0 == "live");
            live.map(|c| c.1).collect::<Vec<_>>()
        };
        let before = measured();
        assert!(before.iter().all(|r| !r.sure), "{before:?}");
        let waiting = drawn(&mut app);
        // (the file is read on the pool, held; the base of so small a vault is computed in the
        // frame: it does not wait)
        assert!(keeps_to(before[1], waiting[1]), "{before:?} {waiting:?}");
        gate.release();
        crate::loads::settle();
        let shown = drawn(&mut app);
        assert_ne!(shown[1], waiting[1], "the file was read");
        assert_eq!(
            measured().iter().map(|r| r.points).collect::<Vec<_>>(),
            shown
        );
    }
}
