//! The transcript of the agent's session drawn only where it is in sight (PERFPLAN step 5,
//! A5), on the engine of the note's views (`sight`, `md::measure`): each item of the session
//! is a row of a `sight::Sight`, and so are the buttons under the last answer. A message of
//! the user, an answer and a note of the app take the room `measure::Gauge::chat` gives them
//! (their texts laid out as drawing lays them out, at the width of the column); a row whose
//! height does not hang on a text the user scrolls through (a tool's line, a thought, the
//! buttons) takes the height it was last drawn at, or, never drawn, that of the last row of
//! its kind drawn: where one is drawn at another height, the frame is drawn again at once with
//! it (as Live Preview's editor, `md::rows`).
//!
//! What comes after the items (what the agent asks, what waits, the spinner) is the foot of the
//! rows (`sight`'s tail), drawn in every frame, and so is what the panel says while the session
//! is empty (its head). The view sticks to the end (`sight::Ask::stick`): at the end, the end is
//! the anchor, and the answer that is streamed there grows at its real height; scrolled up, the
//! row at the top of the view is, and nothing pulls the view down; brought back to the end, it
//! sticks again. The answer that is streamed is always drawn, in sight or not.
use crate::md::measure::{self, Chat, Dep, Gauge, Room};
use crate::md::{Pal, Rx, Texts, rows::takes_focus};
use crate::sight::{Ask, Plan, Rows, Sight, pixels};
use eframe::egui::{self, Rect, RichText, Stroke};
use notes_agent::Item;
use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};

#[cfg(test)]
thread_local! {
    /// How many rows of the transcript were measured (their texts laid out to be measured).
    pub(crate) static MEASURED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// How many rows of the transcript were drawn.
    pub(crate) static DRAWN: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// How many embedded notes were looked at to see whether a row's room still holds.
    pub(crate) static DEP_LOOKS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// Where the view of the last transcript drawn is on the screen.
    pub(crate) static VIEW: std::cell::Cell<Rect> = const { std::cell::Cell::new(Rect::NOTHING) };
}

/// A row of the transcript.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Row {
    /// the item at this place of the session
    Item(usize),
    /// the buttons under the answer at this place: the last, once it is whole
    Done(usize),
}

/// The rows of the session's `items`, the buttons under the last answer (`last`) where no turn
/// is `running`.
pub(super) fn rows(items: &[Item], last: Option<usize>, running: bool) -> Vec<Row> {
    let mut rows = Vec::with_capacity(items.len() + 1);
    for i in 0..items.len() {
        rows.push(Row::Item(i));
        if Some(i) == last && !running {
            rows.push(Row::Done(i));
        }
    }
    rows
}

/// The frame of a message of the user.
pub(super) fn user_frame(p: &Pal) -> egui::Frame {
    egui::Frame::new()
        .fill(p.hover)
        .corner_radius(6.0)
        .inner_margin(8.0)
}

/// The frame of what the app says in the session (`Item::Note`).
pub(super) fn note_frame(p: &Pal) -> egui::Frame {
    egui::Frame::new()
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(6.0)
        .inner_margin(8.0)
}

/// The space above and below a message of the user.
pub(super) const USER_SPACE: (f32, f32) = (8.0, 4.0);

/// The text of a message of the user, and the label under it that lets it be changed.
pub(super) fn user_texts(said: &str, size: f32, p: &Pal) -> (RichText, RichText) {
    (
        RichText::new(said).size(size),
        RichText::new(crate::i18n::tr("Edit"))
            .size(11.5)
            .color(p.faint),
    )
}

/// What the rows are drawn and measured with.
pub(super) struct How<'a> {
    pub(super) items: &'a [Item],
    /// the session's id: a row of another session is another row
    pub(super) session: &'a str,
    pub(super) p: &'a Pal,
    pub(super) size: f32,
    pub(super) vault: &'a Path,
    pub(super) resolve: &'a dyn Fn(&str) -> Option<PathBuf>,
    pub(super) texts: &'a dyn Texts,
    /// whether the message of the user at this place shows the label that lets it be changed
    pub(super) edits: &'a dyn Fn(usize) -> bool,
    /// a turn runs: the last answer is streamed
    pub(super) running: bool,
}

impl How<'_> {
    /// The Markdown of an answer or a note `text`, as it is drawn (`md::render`) and measured.
    pub(super) fn markdown<R>(&self, text: &str, with: impl FnOnce(&Rx) -> R) -> R {
        let lines: Vec<&str> = text.split('\n').collect();
        let rx = Rx {
            lines: &lines,
            ..Rx::new(self.p, self.size, self.vault, self.resolve, self.texts)
        };
        with(&rx)
    }
}

/// What a row's room is: measured from its texts, or taken where it was drawn (and of which
/// kind it is, for a row never drawn).
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Kind {
    Measured,
    Drawn(u8),
}

fn kind(how: &How, row: Row) -> Kind {
    match row {
        Row::Done(_) => Kind::Drawn(0),
        Row::Item(i) => match &how.items[i] {
            Item::User(_) | Item::Text(_) | Item::Note(_) => Kind::Measured,
            Item::Thinking(_) => Kind::Drawn(1),
            Item::Tool(_) => Kind::Drawn(2),
        },
    }
}

/// What the transcript keeps in one place (the sidebar, a tab) from frame to frame.
#[derive(Default)]
pub(crate) struct Transcript {
    pub(super) sight: Sight,
    pub(super) rest: Rest,
}

/// What `Transcript` holds beside the view.
#[derive(Default)]
pub(super) struct Rest {
    /// what all rooms are of: the width, the text size, the scale, the theme, find's query
    of: u64,
    /// the rooms measured, by what each row is (`keys`); the files those of the rows there are
    /// that look any up depend on (`measure::Dep`) with which texts the notes they embed held
    /// (`Note::rev`), looked at again in each frame (as the reading view's, `md::rows`)
    rooms: HashMap<u64, Room>,
    deps: HashMap<u64, (Vec<Dep>, u64)>,
    changes: u64,
    /// whether an answer or a note may take the keyboard's focus, by the same
    focus: HashMap<u64, bool>,
    /// the heights, in points, the rows whose room is where they were drawn were last drawn
    /// at, by which row each is (`ids`); and of the last of each kind drawn
    drawn_at: HashMap<u64, f32>,
    kinds: HashMap<Kind, f32>,
    /// which row each is (the session, its place) and what its room is of, as the last frame
    /// had them
    ids: Vec<u64>,
    keys: Vec<u64>,
    /// the rows drawn in the last frame, with their rooms
    drawn: Vec<(usize, Rect)>,
    /// the scroll area as drawing finds it (`measure::place_of`)
    place: Option<egui::Id>,
    /// how much wider the column is than the width it was asked for, as drawing found it
    fix: f32,
}

/// The rows as the rows of a `Sight`.
struct Measure<'a> {
    rows: &'a [Row],
    ids: &'a [u64],
    keys: &'a [u64],
    rooms: &'a mut HashMap<u64, Room>,
    deps: &'a mut HashMap<u64, (Vec<Dep>, u64)>,
    drawn_at: &'a HashMap<u64, f32>,
    kinds: &'a HashMap<Kind, f32>,
    how: &'a How<'a>,
    gauge: &'a Gauge<'a>,
    width: f32,
    ppp: f32,
    /// the room a row taken where it was drawn has before any of its kind was
    guess: f32,
}

impl Measure<'_> {
    /// The height of row `k`, one whose room is where it was drawn: as it was last drawn, else
    /// as the last of its kind, else a guess.
    fn drawn(&self, k: usize) -> f32 {
        let kind = kind(self.how, self.rows[k]);
        (self
            .drawn_at
            .get(&self.ids[k])
            .or_else(|| self.kinds.get(&kind)))
        .copied()
        .unwrap_or(self.guess)
    }

    /// Row `k` measured, where its room is measured.
    fn take(&mut self, k: usize) {
        let (how, gauge, width) = (self.how, self.gauge, self.width);
        let Row::Item(i) = self.rows[k] else {
            return;
        };
        let from = gauge.mark();
        let room = match &how.items[i] {
            Item::User(said) => {
                let (text, edit) = user_texts(said, how.size, how.p);
                let labels = if (how.edits)(i) {
                    vec![text, edit]
                } else {
                    vec![text]
                };
                let frame = user_frame(how.p);
                how.markdown("", |rx| {
                    gauge.chat(Some(&frame), Chat::Labels(labels), rx, USER_SPACE, width)
                })
            }
            Item::Note(said) => how.markdown(said, |rx| {
                gauge.chat(
                    Some(&note_frame(how.p)),
                    Chat::Markdown,
                    rx,
                    (0.0, 0.0),
                    width,
                )
            }),
            Item::Text(said) => how.markdown(said, |rx| {
                gauge.chat(None, Chat::Markdown, rx, (0.0, 0.0), width)
            }),
            Item::Thinking(_) | Item::Tool(_) => return,
        };
        #[cfg(test)]
        MEASURED.set(MEASURED.get() + 1);
        let (key, deps) = (self.keys[k], gauge.looked(from));
        self.rooms.insert(key, room);
        if deps.is_empty() {
            self.deps.remove(&key);
        } else {
            let texts = embedded(&deps, how.texts);
            self.deps.insert(key, (deps, texts));
        }
    }
}

/// Which texts the notes the files `deps` are hold (`Note::rev`: an edit not saved yet too):
/// what an embedded note is drawn from.
fn embedded(deps: &[Dep], texts: &dyn Texts) -> u64 {
    hash(
        (deps.iter())
            .filter_map(|d| {
                d.1.as_deref()
                    .filter(|r| r.extension().is_some_and(|e| e == "md"))
            })
            .map(|r| {
                #[cfg(test)]
                DEP_LOOKS.set(DEP_LOOKS.get() + 1);
                texts.rev(r)
            })
            .collect::<Vec<_>>(),
    )
}

/// Whether row `row` has what may take the keyboard's focus: a link, a fold, the label that
/// changes a message, a thought's or a tool's line, the buttons under an answer.
fn takes(how: &How, row: Row) -> bool {
    match row {
        Row::Done(_) => true,
        Row::Item(i) => match &how.items[i] {
            Item::User(_) => (how.edits)(i),
            Item::Thinking(_) | Item::Tool(_) => true,
            Item::Text(t) | Item::Note(t) => how.markdown(t, |rx| {
                (crate::md::unfolded(rx.lines, 0, rx).iter()).any(|b| takes_focus(b, rx))
            }),
        },
    }
}

impl Rows for Measure<'_> {
    fn len(&self) -> usize {
        self.rows.len()
    }

    fn room(&self, k: usize) -> i64 {
        if kind(self.how, self.rows[k]) != Kind::Measured {
            return pixels(self.drawn(k), self.ppp);
        }
        if let Some(room) = self.rooms.get(&self.keys[k]) {
            return room.px as i64;
        }
        let lines = match self.rows[k] {
            Row::Item(i) => match &self.how.items[i] {
                Item::Text(t) | Item::Note(t) | Item::User(t) => t.lines().count().max(1),
                _ => 1,
            },
            Row::Done(_) => 1,
        };
        pixels(self.how.size * 1.5 * lines as f32, self.ppp)
    }

    fn measured(&self, k: usize) -> bool {
        kind(self.how, self.rows[k]) != Kind::Measured || self.rooms.contains_key(&self.keys[k])
    }

    fn measure(&mut self, _: &egui::Ui, k: usize) {
        if !self.measured(k) {
            self.take(k);
        }
    }
}

/// How far a row whose room is where it was drawn may be drawn higher or lower than it and
/// keep it, in points (as Live Preview's editor, `md::rows`).
const SLACK: f32 = 0.25;

fn hash(v: impl Hash) -> u64 {
    let mut h = DefaultHasher::new();
    v.hash(&mut h);
    h.finish()
}

impl Rest {
    /// The rows drawn in the last frame (a test's).
    #[cfg(test)]
    pub(crate) fn drawn(&self) -> Vec<usize> {
        self.drawn.iter().map(|d| d.0).collect()
    }

    /// How many rows there are (a test's).
    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.ids.len()
    }

    /// Before the scroll area `area` is entered in `ui`: the `rows` measured that the view
    /// needs, in a column `width` wide with `style`.
    pub(super) fn begin(
        &mut self,
        sight: &mut Sight,
        ui: &egui::Ui,
        how: &How,
        rows: &[Row],
        (width, style): (f32, &egui::Style),
        area: egui::Id,
    ) -> Plan {
        let ctx = ui.ctx();
        #[cfg(test)]
        VIEW.set(ui.available_rect_before_wrap());
        let ppp = ctx.pixels_per_point();
        let width = width + self.fix;
        let of = hash((
            (width.to_bits(), ppp.to_bits(), how.size.to_bits()),
            (style.visuals.dark_mode, crate::md::find_q()),
        ));
        // (another width, zoom, text size or theme: measured anew in this frame, a button held
        // or not: a sidebar's edge dragged reflows what is in sight, R4)
        let mut invalid = of != self.of;
        if invalid {
            self.rooms.clear();
            self.deps.clear();
            self.of = of;
        }
        let ids: Vec<u64> = rows.iter().map(|r| hash((how.session, r))).collect();
        let keys: Vec<u64> = (rows.iter())
            .map(|r| match *r {
                Row::Item(i) => match &how.items[i] {
                    Item::User(t) => hash((0, t, (how.edits)(i))),
                    Item::Text(t) => hash((1, t)),
                    Item::Note(t) => hash((2, t)),
                    _ => 0,
                },
                Row::Done(_) => 0,
            })
            .collect();
        // (a file a row looked up changed, came or went, or a note it embeds was edited: its
        // room let go of, as the reading view's; not while a button is held)
        let held = ui.input(|i| i.pointer.any_down() || i.pointer.any_released());
        let files = crate::files::changes();
        if !held && !self.deps.is_empty() {
            // (those of rows no longer there let go of with their rooms, which nothing checks
            // after: an answer streamed, its versions before; a session left)
            let now: HashSet<&u64> = keys.iter().collect();
            let rooms = &mut self.rooms;
            self.deps.retain(|k, _| {
                let kept = now.contains(k);
                if !kept {
                    rooms.remove(k);
                }
                kept
            });
            let moved = files != self.changes;
            let gone: Vec<u64> = how.markdown("", |rx| {
                (self.deps.iter())
                    .filter(|(_, (deps, texts))| {
                        embedded(deps, how.texts) != *texts || (moved && !measure::holds(deps, rx))
                    })
                    .map(|(k, _)| *k)
                    .collect()
            });
            for k in &gone {
                self.rooms.remove(k);
                self.deps.remove(k);
            }
            invalid |= !gone.is_empty();
        }
        if !held {
            self.changes = files;
        }
        // (other rows, or other rooms, before the last row (the answer streamed there grows
        // alone): the view stays on the row at its top where the rows before it are the same,
        // else it is taken anew from the offset; rows only added after the last keep all)
        let same = (self.ids.iter().zip(&ids))
            .take_while(|(a, b)| a == b)
            .count();
        let changed = (self
            .keys
            .iter()
            .zip(&keys)
            .take(keys.len().saturating_sub(1)))
        .position(|(a, b)| a != b);
        if same < self.ids.len() {
            sight.remap(sight.anchor().filter(|a| *a < same));
        }
        if same < self.ids.len() || changed.is_some() {
            sight.others();
            self.drawn.clear();
        }
        if self.rooms.len() > 2 * keys.len() + 64 {
            let now: HashSet<&u64> = keys.iter().collect();
            self.rooms.retain(|k, _| now.contains(k));
            self.deps.retain(|k, _| now.contains(k));
            self.focus.retain(|k, _| now.contains(k));
            let now: HashSet<&u64> = ids.iter().collect();
            self.drawn_at.retain(|k, _| now.contains(k));
        }
        (self.ids, self.keys) = (ids, keys);
        let gauge = Gauge::new(ctx, style, self.place.unwrap_or(egui::Id::NULL)).ahead();
        // (drawn wherever it is: the row that has the keyboard's focus, egui lets go of a focus
        // it does not see; in a frame where Tab or an arrow key moves it, the first and the last
        // rows that may take it and those before and after the one that has it, as in the
        // reading view (`md::rows`); the answer that is streamed)
        let focused = (ctx.memory(|m| m.focused())).and_then(|id| ctx.read_response(id));
        let had = (focused.and_then(|r| {
            let y = r.rect.center().y;
            (self.drawn.iter()).find(|(_, d)| d.y_range().contains(y))
        }))
        .map(|d| d.0)
        .filter(|k| *k < rows.len());
        let mut near: Vec<usize> = had.into_iter().collect();
        let moves = |i: &egui::InputState| {
            use egui::Key::{ArrowDown, ArrowLeft, ArrowRight, ArrowUp, Tab};
            i.key_pressed(Tab)
                || had.is_some()
                    && i.modifiers.is_none()
                    && [ArrowUp, ArrowDown, ArrowLeft, ArrowRight]
                        .iter()
                        .any(|k| i.key_pressed(*k))
        };
        if ui.input(moves) {
            let (keys, focus) = (&self.keys, &mut self.focus);
            let mut takes = |k: usize| match rows[k] {
                Row::Item(i) if matches!(how.items[i], Item::Text(_) | Item::Note(_)) => {
                    *(focus.entry(keys[k])).or_insert_with(|| takes(how, rows[k]))
                }
                row => takes(how, row),
            };
            let len = rows.len();
            near.extend((0..len).find(|k| takes(*k)));
            near.extend((0..len).rfind(|k| takes(*k)));
            if let Some(f) = had {
                near.extend((0..f).rfind(|k| takes(*k)));
                near.extend((f + 1..len).find(|k| takes(*k)));
            }
        }
        if how.running && !rows.is_empty() {
            near.push(rows.len() - 1);
        }
        let guess = style.spacing.interact_size.y + style.spacing.item_spacing.y;
        let mut m = Measure {
            rows,
            ids: &self.ids,
            keys: &self.keys,
            rooms: &mut self.rooms,
            deps: &mut self.deps,
            drawn_at: &self.drawn_at,
            kinds: &self.kinds,
            how,
            gauge: &gauge,
            width,
            ppp,
            guess,
        };
        // (a room not sure, looked at again: a picture's size may have come since)
        for k in 0..rows.len() {
            if !held && m.rooms.get(&m.keys[k]).is_some_and(|r| !r.sure) {
                m.take(k);
            }
        }
        let ask = Ask {
            area: Some(area),
            invalid,
            near,
            stick: true,
            ..Ask::default()
        };
        sight.begin(ui, &mut m, ask)
    }

    /// Inside the scroll area: the `rows` in sight (and those near, `Plan::rows`) drawn by
    /// `draw`, each in a scope of its own whose widgets have ids of the row (the session and
    /// its place), from the cursor of `ui` down. The width the rows were measured at (`width`,
    /// with `style`) is checked against the column's.
    pub(super) fn rows(
        &mut self,
        ui: &mut egui::Ui,
        plan: &mut Plan,
        how: &How,
        rows: &[Row],
        (width, style): (f32, &egui::Style),
        mut draw: impl FnMut(&mut egui::Ui, Row),
    ) {
        let place = measure::place_of(ui);
        self.place = Some(place);
        let ctx = ui.ctx().clone();
        let ppp = ctx.pixels_per_point();
        let guess = style.spacing.interact_size.y + style.spacing.item_spacing.y;
        let now = ui.available_width();
        if now != width + self.fix {
            // (another width than reckoned: measured anew at this one, and reckoned so next;
            // those in sight measured before they are placed)
            self.fix = now - width;
            self.rooms.clear();
            self.deps.clear();
            self.of = 0;
            let gauge = Gauge::new(&ctx, style, place).ahead();
            let mut m = Measure {
                rows,
                ids: &self.ids,
                keys: &self.keys,
                rooms: &mut self.rooms,
                deps: &mut self.deps,
                drawn_at: &self.drawn_at,
                kinds: &self.kinds,
                how,
                gauge: &gauge,
                width: now,
                ppp,
                guess,
            };
            plan.remeasure(ui, &mut m);
        }
        let gap = ui.spacing().item_spacing.y;
        let bottom = ui.max_rect().bottom();
        let Rest {
            rooms,
            drawn_at,
            kinds,
            ids,
            keys,
            drawn,
            ..
        } = self;
        drawn.clear();
        plan.rows(ui, |ui, k, room| {
            let at = egui::UiBuilder::new()
                .scope_id(ui.make_persistent_id(("agent row", ids[k])))
                .max_rect(Rect::from_min_max(
                    room.min,
                    egui::pos2(room.right(), bottom.max(room.top())),
                ));
            let h = ui
                .scope_builder(at, |ui| draw(ui, rows[k]))
                .response
                .rect
                .height()
                + gap;
            #[cfg(test)]
            DRAWN.set(DRAWN.get() + 1);
            let sized = ui.is_sizing_pass() || ui.ctx().will_discard();
            match kind(how, rows[k]) {
                Kind::Drawn(_) => {
                    // (where it took another room than it had: drawn again at once with it,
                    // before anything is shown over what follows)
                    let was = (drawn_at
                        .get(&ids[k])
                        .or_else(|| kinds.get(&kind(how, rows[k]))))
                    .copied()
                    .unwrap_or(guess);
                    if drawn_at.get(&ids[k]).is_none_or(|d| (d - h).abs() > SLACK) {
                        drawn_at.insert(ids[k], h);
                    }
                    kinds.insert(kind(how, rows[k]), h);
                    if !sized && pixels(was, ppp) != pixels(h, ppp) {
                        ui.ctx()
                            .request_discard("a row of the transcript took another room");
                    }
                }
                Kind::Measured => {
                    if let Some(room) = rooms.get(&keys[k]).filter(|_| !sized) {
                        if !room.sure && !measure::keeps_to(*room, h) {
                            // (a picture's size came, or went)
                            ui.ctx()
                                .request_discard("a row of the transcript took another room");
                        }
                        debug_assert!(
                            !room.sure || measure::keeps_to(*room, h),
                            "row {:?} drawn {h} high, {room:?}",
                            rows[k]
                        );
                    }
                }
            }
            drawn.push((k, room));
        });
        // (what is drawn after the rows has the ids it has where all are drawn)
        ui.skip_ahead_auto_ids(rows.len() - drawn.len());
    }
}
