//! The search panel of the left sidebar (PERFPLAN step 2.5): what a search for the query found
//! is kept for its query and brought up to date with each note that changes
//! (`vault::Found::update`), never searched again for an edit. A search of the whole vault
//! (a new query) runs in the frame where the vault is small (`IN_FRAME`), else on a thread of
//! the pool, one at a time: the panel says *Searching…* meanwhile, below the field, which
//! stays as it is, with the focus and what is typed. A search no longer wanted (the query
//! changed again) is let go of and stops. The notes changed since are searched in the frame
//! up to `IN_FRAME` bytes of their text; the others (a large note edited, the vault read
//! again) on a thread, each saying *Searching…* in the place of its lines meanwhile, the
//! other results as they are. The results draw only the notes in sight, at the places they
//! have when all are drawn (`List`).
use crate::loads::Load;
use crate::md::{Pal, bold};
use crate::sight::{Ask, Rows, Sight, inner_width, pixels};
use crate::{Act, link_label};
use eframe::egui::{self, Rect, RichText};
use notes_core::vault::{Found, Needle, SearchJob, Seen, Texts, Update, Vault, Wanted};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Up to how many bytes of the notes' text a search is made in the frame: the whole vault
/// where it is that small (as before: a small vault never shows *Searching…*), the notes
/// changed since a search was kept (an edit is one note), the others of them on a thread.
/// Some 0.3 ms.
const IN_FRAME: usize = 256 * 1024;

#[cfg(test)]
thread_local! {
    /// `IN_FRAME` as this test has it (`in_frame_up_to`)
    static TEST_IN_FRAME: std::cell::Cell<usize> = const { std::cell::Cell::new(IN_FRAME) };
}

/// A test that searches the whole vault on a thread from more than `bytes` bytes of text on
/// (the notes changed since a search are searched in the frame up to `IN_FRAME` still), until
/// what this returns is let go of.
#[cfg(test)]
pub fn in_frame_up_to(bytes: usize) -> impl Drop {
    struct Back;
    impl Drop for Back {
        fn drop(&mut self) {
            TEST_IN_FRAME.set(IN_FRAME);
        }
    }
    TEST_IN_FRAME.set(bytes);
    Back
}

/// Up to how many bytes of text the whole vault is searched in the frame (`IN_FRAME`).
fn in_frame() -> usize {
    #[cfg(test)]
    return TEST_IN_FRAME.get();
    #[cfg(not(test))]
    return IN_FRAME;
}

/// The search of the panel: one for the window (the panel is drawn in the left sidebar of the
/// main window, or in the one shown over the notes, never in both).
#[derive(Default)]
pub struct Search {
    /// the vault what is held is of (`Vault::key`)
    vault: PathBuf,
    /// what the last search found, for its query (`Found::query`): shown while it is the
    /// query of the field, brought up to date with the vault in each frame that shows it
    found: Option<Found>,
    /// the search of the vault going on, for the query of the field
    running: Option<Running>,
    /// the searches of the notes of `found` that wait (`Seen::waiting`) going on, and the
    /// text (`Seen::rev`) of each note one of them searches
    patches: Vec<Patch>,
    covered: HashMap<PathBuf, u64>,
    /// the copy of the notes the last search on a thread read, for the next one to take
    /// along what did not change (`Vault::texts`): held only while the panel is shown
    texts: Option<Texts>,
    /// the panel was drawn in this pass
    drawn: bool,
    list: List,
}

/// A search on a thread of the notes that wait (`Found::job`): which, with the texts searched.
struct Patch {
    of: Vec<(PathBuf, u64)>,
    load: Load<Option<Found>>,
    /// (let go of with this, the search stops)
    _wanted: Wanted,
}

/// A search of the vault on a thread.
struct Running {
    query: String,
    load: Load<Option<Found>>,
    /// (let go of with this, the search stops)
    _wanted: Wanted,
}

impl Search {
    /// The panel below the field: for an empty query nothing (the caller says what to type),
    /// else what is found for `query` (in lower case), or that it is searched for.
    pub fn ui(
        &mut self,
        ui: &mut egui::Ui,
        vault: &Vault,
        query: &str,
        p: &Pal,
        acts: &mut Vec<Act>,
    ) {
        self.drawn = true;
        if !self.current(ui.ctx(), vault, query) {
            crate::loads::waiting(ui, 120.0, crate::i18n::tr("Searching…"), p);
            return;
        }
        let Some(found) = &self.found else { return };
        self.list.show(ui, found, p, acts, None);
    }

    /// Once a pass, after the left sidebar: what is held only while the panel is shown goes
    /// when it was not drawn (the copy of the notes; what was found stays, as large as the
    /// vault has notes, and is brought up to date when it is shown again).
    pub fn end_pass(&mut self) {
        if !self.drawn {
            self.texts = None;
        }
        self.drawn = false;
    }

    /// Whether what was found for `query` is there, up to date with `vault`. Where it is
    /// not, a search of the vault is begun (in the frame for a small one: then it is), unless
    /// one for this query is going on; one for another query is let go of.
    fn current(&mut self, ctx: &egui::Context, vault: &Vault, query: &str) -> bool {
        let key = vault.key();
        if self.vault != key {
            *self = Search {
                vault: key,
                drawn: self.drawn,
                ..Search::default()
            };
        }
        if let Some(running) = &mut self.running {
            if running.query != query {
                self.running = None;
            } else if let Some(done) = running.load.poll(|| None) {
                // (one that ended without a result, which only a panic does, is searched
                // again here, as it was before there were threads)
                let done = done
                    .take()
                    .unwrap_or_else(|| Found::of(vault, Needle::new(query)));
                self.running = None;
                self.found = Some(done);
                self.list.reset();
            }
        }
        if self.running.is_some() {
            return false;
        }
        if let Some(found) = self.found.as_mut().filter(|f| f.query() == query) {
            let mut changed = match found.update(vault, IN_FRAME) {
                Update::Same => false,
                Update::Notes(changed) => {
                    self.list.changed(found, &changed);
                    true
                }
                Update::List => {
                    self.list.reset();
                    true
                }
            };
            // The notes that wait (more text than `IN_FRAME`) are searched on threads, each
            // note with its text once: what a search finds for those that still wait with the
            // text it searched goes in when it is back (one that ended without a result, which
            // only a panic does, in the frame).
            let mut k = 0;
            while k < self.patches.len() {
                let Some(done) = self.patches[k].load.poll(|| None) else {
                    k += 1;
                    continue;
                };
                let done = done.take();
                let patch = self.patches.swap_remove(k);
                for (rel, rev) in &patch.of {
                    if self.covered.get(rel) == Some(rev) {
                        self.covered.remove(rel);
                    }
                }
                let done = done.or_else(|| {
                    let of: HashMap<&Path, u64> = patch
                        .of
                        .iter()
                        .map(|(rel, rev)| (rel.as_path(), *rev))
                        .collect();
                    let at: Vec<usize> = found
                        .waiting()
                        .into_iter()
                        .filter(|i| {
                            let s = &found.notes()[*i];
                            of.get(s.rel.as_path()) == Some(&s.rev())
                        })
                        .collect();
                    found.job(vault, &at).run()
                });
                if let Some(done) = done {
                    let took = found.take(done);
                    self.list.changed(found, &took);
                }
                changed = true;
            }
            if changed {
                let waiting: HashMap<&Path, u64> = found
                    .waiting()
                    .into_iter()
                    .map(|i| (found.notes()[i].rel.as_path(), found.notes()[i].rev()))
                    .collect();
                // (a search none of whose notes waits with its text any more is let go of)
                self.patches.retain(|p| {
                    p.of.iter()
                        .any(|(rel, rev)| waiting.get(rel.as_path()) == Some(rev))
                });
                self.covered
                    .retain(|rel, rev| waiting.get(rel.as_path()) == Some(rev));
                let at: Vec<usize> = found
                    .waiting()
                    .into_iter()
                    .filter(|i| {
                        let s = &found.notes()[*i];
                        self.covered.get(&s.rel) != Some(&s.rev())
                    })
                    .collect();
                if !at.is_empty() {
                    let of: Vec<(PathBuf, u64)> = at
                        .iter()
                        .map(|i| (found.notes()[*i].rel.clone(), found.notes()[*i].rev()))
                        .collect();
                    self.covered.extend(of.iter().cloned());
                    let job = found.job(vault, &at);
                    let wanted = job.wanted();
                    self.patches.push(Patch {
                        of,
                        load: Load::start(ctx, move || job.run()),
                        _wanted: wanted,
                    });
                }
            }
            return true;
        }
        self.found = None;
        self.list.reset();
        self.patches.clear();
        self.covered.clear();
        let bytes: usize = vault.notes().iter().map(|n| n.text.len()).sum();
        if bytes <= in_frame() {
            self.found = Some(Found::of(vault, Needle::new(query)));
            return true;
        }
        let texts = vault.texts(self.texts.take());
        self.texts = Some(texts.clone());
        let job = SearchJob::new(query, texts);
        let wanted = job.wanted();
        self.running = Some(Running {
            query: query.to_string(),
            load: Load::start(ctx, move || job.run()),
            _wanted: wanted,
        });
        false
    }
}

/// The results as they are drawn: a note found takes its name, and a box for each line that
/// has the query. Only those in sight are drawn (and the first and last, and those next to
/// the one with the keyboard's focus, so that Tab reaches the ones it reached before), the
/// others are passed over in the room they take (`sight::Sight`): its texts laid out as drawing
/// lays them out (`height`), or, until it is measured, one row a text (`Guess`).
///
/// Results are measured a few milliseconds a frame besides those in sight (`sight`); a change of the width or
/// scale measures them anew the same way.
#[derive(Default)]
struct List {
    /// the results: where they stand in `Found::notes`
    shown: Vec<usize>,
    /// for each note of `Found::notes`: the room its result takes at `width`, in points (NaN:
    /// not measured)
    heights: Vec<f32>,
    /// the width the results are laid out at and the scale, which the heights are of (bits)
    key: Option<(u32, u32)>,
    /// the width the results are laid out at (inside the scroll area: `inner_width`)
    width: f32,
    /// the scale (pixels a point) the rooms are counted at
    ppp: f32,
    /// what the scroll area takes of the width beyond what `inner_width` reckons (learned
    /// where it differs: a scroll bar given room)
    bar: f32,
    sight: Sight,
    /// the note of the result at the top of the view
    rel: Option<PathBuf>,
    /// the texts of results drawn in the last pass that can take the focus, and their notes
    drawn: Vec<(egui::Id, PathBuf)>,
    /// `shown` is of the notes found (else `heights` too are not)
    built: bool,
}

/// The results as the rows of a `Sight`.
struct Results<'a> {
    shown: &'a [usize],
    heights: &'a mut [f32],
    notes: &'a [Seen],
    guess: &'a Guess,
    width: f32,
    ppp: f32,
    p: &'a Pal,
}

impl Rows for Results<'_> {
    fn len(&self) -> usize {
        self.shown.len()
    }

    fn room(&self, k: usize) -> i64 {
        let i = self.shown[k];
        let h = self.heights[i];
        pixels(
            if h.is_nan() {
                self.guess.of(&self.notes[i])
            } else {
                h
            },
            self.ppp,
        )
    }

    fn measured(&self, k: usize) -> bool {
        !self.heights[self.shown[k]].is_nan()
    }

    fn measure(&mut self, ui: &egui::Ui, k: usize) {
        let i = self.shown[k];
        if self.heights[i].is_nan() {
            self.heights[i] = height(ui, &galleys(ui, &self.notes[i], self.width, self.p));
        }
    }
}

/// The room of a result not measured yet: each of its texts on one row.
struct Guess {
    name: f32,
    line: f32,
}

impl Guess {
    fn new(ui: &egui::Ui) -> Guess {
        let space = ui.spacing().item_spacing.y;
        let row = |size: f32| ui.fonts_mut(|f| f.row_height(&egui::FontId::proportional(size)));
        Guess {
            name: row(14.0) + space + GAP,
            line: row(12.5) + 2.0 * MARGIN + space,
        }
    }

    fn of(&self, seen: &Seen) -> f32 {
        self.name + texts(seen).len() as f32 * self.line
    }
}

/// The texts of a result laid out: its name, and its lines.
struct Galleys {
    name: Arc<egui::Galley>,
    lines: Vec<Arc<egui::Galley>>,
}

/// The inner margin of the box of a line.
const MARGIN: f32 = 6.0;
/// The room below each result.
const GAP: f32 = 8.0;

#[cfg(test)]
thread_local! {
    /// How many results were laid out (to be measured or drawn).
    static LAID_OUT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// How many frames laid the results out at another width than reckoned before the
    /// scroll area was entered.
    static WIDTH_MISSED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

impl List {
    /// The notes at `changed` (of `Found::notes`) were searched again: measured anew.
    fn changed(&mut self, found: &Found, changed: &[usize]) {
        // (other results: not what a held button keeps the length still for)
        self.sight.others();
        for i in changed {
            if let Some(h) = self.heights.get_mut(*i) {
                *h = f32::NAN;
            }
        }
        self.shown = shown(found);
        self.find_anchor(found);
    }

    /// The results are others (another query, the list of notes changed): all measured anew;
    /// the view stays on the result at its top where its note is among them, else at the
    /// offset it had.
    fn reset(&mut self) {
        self.built = false;
        self.sight.others();
    }

    /// The anchor's result where it stands now in `shown`; where its note is not among the
    /// results, none (taken anew from the offset, as the list was before).
    fn find_anchor(&mut self, found: &Found) {
        let notes = found.notes();
        if let Some(rel) = &self.rel {
            let k = self.shown.iter().position(|i| notes[*i].rel == *rel);
            self.sight.remap(k);
        }
    }

    /// The list in its scroll area, which `offset` scrolls to where given (within the list;
    /// else the view keeps the result at its top): the length of its content.
    fn show(
        &mut self,
        ui: &mut egui::Ui,
        found: &Found,
        p: &Pal,
        acts: &mut Vec<Act>,
        offset: Option<f32>,
    ) -> f32 {
        let notes = found.notes();
        if !self.built {
            self.heights = vec![f32::NAN; notes.len()];
            self.shown = shown(found);
            self.built = true;
            self.find_anchor(found);
        }
        let ppp = ui.ctx().pixels_per_point();
        self.ppp = ppp;
        let width = inner_width(ui, ppp) - self.bar;
        let key = (width.to_bits(), ppp.to_bits());
        let resized = self.key != Some(key);
        if resized {
            self.heights.fill(f32::NAN);
            self.key = Some(key);
            self.width = width;
        }
        // (the focus as the pass before left it, where it gave it to a result drawn there)
        let focused = ui.memory(|m| m.focused());
        let focus = focused.and_then(|id| self.drawn.iter().find(|(drawn, _)| *drawn == id));
        let had = focus.and_then(|(_, rel)| self.shown.iter().position(|k| notes[*k].rel == *rel));
        let len = self.shown.len();
        let guess = Guess::new(ui);
        // (drawn out of sight too: the first and the last, and those next to the one with the
        // focus)
        let mut near = vec![];
        if len > 0 {
            near.extend([0, len - 1]);
            if let Some(f) = had {
                near.extend([f.saturating_sub(1), f, (f + 1).min(len - 1)]);
            }
        }
        let ask = Ask {
            offset,
            invalid: resized,
            near,
            ..Ask::default()
        };
        let List {
            shown,
            heights,
            key,
            width,
            bar,
            sight,
            ..
        } = self;
        let mut rows = Results {
            shown,
            heights,
            notes,
            guess: &guess,
            width: *width,
            ppp,
            p,
        };
        let plan = sight.begin(ui, &mut rows, ask);
        let area = egui::ScrollArea::vertical()
            .id_salt("search")
            .auto_shrink(false);
        let out = sight.show(ui, plan, area, |ui, plan| {
            let now = ui.available_width();
            if now != *width {
                // (another width than reckoned: measured anew at this one, and reckoned so
                // next; those in sight measured before they are placed)
                #[cfg(test)]
                WIDTH_MISSED.set(WIDTH_MISSED.get() + 1);
                *bar += *width - now;
                heights.fill(f32::NAN);
                *width = now;
                *key = Some((now.to_bits(), ppp.to_bits()));
                let mut rows = Results {
                    shown,
                    heights,
                    notes,
                    guess: &guess,
                    width: now,
                    ppp,
                    p,
                };
                plan.remeasure(ui, &mut rows);
            }
            let mut drawn = vec![];
            plan.rows(ui, |ui, k, room| {
                let seen = &notes[shown[k]];
                let g = galleys(ui, seen, now, p);
                let ids = draw(ui, room, seen, &g, p, acts);
                drawn.extend(ids.into_iter().map(|id| (id, seen.rel.clone())));
            });
            if shown.is_empty() {
                ui.label(RichText::new(crate::i18n::tr("No matches.")).color(p.muted));
            }
            drawn
        });
        self.drawn = out.inner;
        self.rel = (self.sight.anchor()).map(|k| notes[self.shown[k]].rel.clone());
        out.content_size.y
    }
}

/// The notes found, of all that were searched (where they stand in `Found::notes`).
fn shown(found: &Found) -> Vec<usize> {
    found
        .notes()
        .iter()
        .enumerate()
        .filter(|(_, s)| s.lines.is_some())
        .map(|(i, _)| i)
        .collect()
}

/// The name of a result, and its lines, laid out at the width of the panel (`width`) as a
/// label lays them out there (`galley`), the lines inside their boxes.
fn galleys(ui: &egui::Ui, seen: &Seen, width: f32, p: &Pal) -> Galleys {
    #[cfg(test)]
    LAID_OUT.set(LAID_OUT.get() + 1);
    Galleys {
        name: galley(ui, bold(RichText::new(&seen.name).size(14.0)), width),
        lines: texts(seen)
            .iter()
            .map(|l| {
                galley(
                    ui,
                    RichText::new(*l).size(12.5).color(p.muted),
                    width - 2.0 * MARGIN,
                )
            })
            .collect(),
    }
}

/// The lines a result shows below its name: those found, or, while the note waits to be
/// searched (R5: not what it was as if it were what it is), that it is searched.
fn texts(seen: &Seen) -> Vec<&str> {
    if seen.waiting() {
        return vec![crate::i18n::tr("Searching…")];
    }
    seen.lines.iter().flatten().map(String::as_str).collect()
}

/// `text` laid out as `egui::Label` lays it out in `ui` at the width `width` (in a layout from
/// top to bottom): the label drawn with this galley is that label.
fn galley(ui: &egui::Ui, text: RichText, width: f32) -> Arc<egui::Galley> {
    let mut job = Arc::unwrap_or_clone(egui::WidgetText::from(text).into_layout_job(
        ui.style(),
        egui::FontSelection::Default,
        ui.text_valign(),
    ));
    match ui.wrap_mode() {
        egui::TextWrapMode::Extend => job.wrap.max_width = f32::INFINITY,
        egui::TextWrapMode::Wrap => job.wrap.max_width = width,
        egui::TextWrapMode::Truncate => {
            job.wrap.max_width = width;
            job.wrap.max_rows = 1;
            job.wrap.break_anywhere = true;
        }
    }
    job.halign = ui.layout().horizontal_placement();
    job.justify = ui.layout().horizontal_justify();
    ui.fonts_mut(|f| f.layout_job(job))
}

/// The room a result takes, from its texts laid out: its name and each box with the spacing
/// after it, and the gap below it.
fn height(ui: &egui::Ui, g: &Galleys) -> f32 {
    let space = ui.spacing().item_spacing.y;
    g.name.size().y
        + space
        + g.lines
            .iter()
            .map(|l| l.size().y + 2.0 * MARGIN + space)
            .sum::<f32>()
        + GAP
}

/// Draw a result with its texts laid out (`galleys`): the ids of its texts (which take the
/// keyboard's focus). Its widgets have ids of its note, not of its place in
/// the list, so that a press is the pressed result's also where the list moved meanwhile.
fn draw(
    ui: &mut egui::Ui,
    room: Rect,
    seen: &Seen,
    g: &Galleys,
    p: &Pal,
    acts: &mut Vec<Act>,
) -> Vec<egui::Id> {
    #[cfg(test)]
    notes_core::test_hooks::bump(&notes_core::test_hooks::SEARCH_ROWS);
    let mut ids = vec![];
    let id = ui.make_persistent_id(("result", &seen.rel));
    let at = egui::UiBuilder::new().scope_id(id).max_rect(room);
    ui.scope_builder(at, |ui| {
        let r = link_label(ui, g.name.clone());
        ids.push(r.id);
        if r.clicked() {
            acts.push(Act::Open(seen.rel.clone(), false));
        }
        for line in &g.lines {
            egui::Frame::new()
                .fill(p.bg)
                .corner_radius(4.0)
                .inner_margin(MARGIN)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let r = link_label(ui, line.clone());
                    ids.push(r.id);
                    if r.clicked() {
                        acts.push(Act::Open(seen.rel.clone(), false));
                    }
                });
        }
    });
    ui.add_space(GAP);
    ids
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Pos2, Rect, Vec2};

    /// A vault of `n` notes for the results: names short and long, lines short and long
    /// enough to wrap more than once, some notes found by their name alone, some not found.
    fn vault(name: &str, n: usize) -> (notes_core::test_hooks::TestDir, Vault) {
        let dir = notes_core::test_hooks::TestDir::new(&format!("nv-search-{name}"));
        for i in 0..n {
            let title = match i % 7 {
                0 => format!("Apple {i}"),
                3 => format!("A note with a rather long name that wraps, number {i}"),
                _ => format!("Note {i}"),
            };
            let words = "the apple of the orchard under the willow ".repeat(1 + i % 5);
            let text = match i % 7 {
                0 | 5 => "nothing to find here\n".to_string(),
                _ => {
                    (0..1 + i % 4)
                        .map(|k| {
                            format!(
                                "Line {k}: {}\n",
                                &words[..(10 + i * 13 % 200).min(words.len())]
                            )
                        })
                        .collect::<String>()
                        + "an apple\n"
                }
            };
            std::fs::write(dir.join(format!("{title}.md")), text).unwrap();
        }
        let v = Vault::open(dir.to_path_buf());
        (dir, v)
    }

    /// One result as it was drawn before step 2.5.
    fn one(ui: &mut egui::Ui, s: &Seen, p: &Pal, acts: &mut Vec<Act>) {
        if link_label(ui, bold(RichText::new(&s.name).size(14.0))).clicked() {
            acts.push(Act::Open(s.rel.clone(), false));
        }
        for h in s.lines.iter().flatten() {
            egui::Frame::new()
                .fill(p.bg)
                .corner_radius(4.0)
                .inner_margin(6.0)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    if link_label(ui, RichText::new(h).size(12.5).color(p.muted)).clicked() {
                        acts.push(Act::Open(s.rel.clone(), false));
                    }
                });
        }
        ui.add_space(8.0);
    }

    /// The results as they were drawn before step 2.5: every one, each frame.
    fn all(ui: &mut egui::Ui, found: &Found, p: &Pal, acts: &mut Vec<Act>) {
        for s in found.notes().iter().filter(|s| s.lines.is_some()) {
            one(ui, s, p, acts);
        }
    }

    /// The results from the `from`th on, every one laid out and drawn each frame as before
    /// step 2.5, each in the room it took then up to a whole number of pixels, on its pixel
    /// (where the sum of those rooms puts it below the top of the content): what the list is
    /// to look like, every result found by drawing it.
    fn whole_from(ui: &mut egui::Ui, found: &Found, from: usize, p: &Pal, acts: &mut Vec<Act>) {
        let ppp = ui.ctx().pixels_per_point();
        let top = (ui.cursor().top() * ppp).round() as i64;
        let (left, width) = (ui.cursor().left(), ui.available_width());
        let on_screen = |y: i64| ((top + y) as f64 / ppp as f64) as f32;
        let mut y = 0i64;
        let results = found.notes().iter().filter(|s| s.lines.is_some());
        for (k, s) in results.skip(from).enumerate() {
            // (the room it takes, found by drawing it unseen at the top of the screen: far
            // down a long list, `f32` places lose parts of a point)
            let mut unseen = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt(("unseen", k))
                    .max_rect(Rect::from_min_size(
                        Pos2::new(left, 0.0),
                        Vec2::new(width, 1e6),
                    ))
                    .invisible(),
            );
            one(&mut unseen, s, p, &mut vec![]);
            let taken = unseen.cursor().top();
            let at = on_screen(y);
            let room = Rect::from_min_size(Pos2::new(left, at), Vec2::new(width, 1e6));
            ui.scope_builder(egui::UiBuilder::new().max_rect(room), |ui| {
                one(ui, s, p, acts)
            });
            y += pixels(taken, ppp);
        }
        // (the content ends where the rooms end)
        ui.expand_to_include_y(on_screen(y));
    }

    /// What a frame of a panel `width` wide and 600 high showed of the results drawn by
    /// `draw` (with the offset to scroll to, where given; it gives the length of the list):
    /// the texts painted with their places, the length of the list, and whether egui was
    /// asked for another frame.
    struct Shown {
        texts: Vec<(String, Rect)>,
        /// each text where its galley is put (painted: at the pixel nearest to its place)
        placed: Vec<(String, Pos2)>,
        length: f32,
        more: bool,
    }

    type Draw<'a> = dyn FnMut(&mut egui::Ui, Option<f32>) -> f32 + 'a;

    fn frame(
        ctx: &egui::Context,
        width: f32,
        offset: Option<f32>,
        events: Vec<egui::Event>,
        draw: &mut Draw,
    ) -> Shown {
        let time = ctx.input(|i| i.time) + 1.0 / 60.0;
        let input = egui::RawInput {
            time: Some(time),
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 800.0))),
            focused: true,
            events,
            ..Default::default()
        };
        let mut length = 0.0;
        let mut out = ctx.run_ui(input, |ui| {
            let rect = Rect::from_min_size(Pos2::new(20.0, 30.0), Vec2::new(width, 600.0));
            ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
                length = draw(ui, offset);
            });
        });
        out.textures_delta.clear();
        let more = out
            .viewport_output
            .get(&egui::ViewportId::ROOT)
            .is_some_and(|v| v.repaint_delay.is_zero());
        // (each text where the painter puts it: at the pixel nearest to its place)
        let ppp = ctx.pixels_per_point();
        let (mut texts, mut placed) = (vec![], vec![]);
        let mut collect = |shape: &egui::Shape| {
            let mut shapes = vec![shape];
            while let Some(shape) = shapes.pop() {
                match shape {
                    egui::Shape::Text(t) => {
                        let painted = (t.pos.to_vec2() * ppp).round() / ppp;
                        let rect = t
                            .visual_bounding_rect()
                            .translate(painted - t.pos.to_vec2());
                        texts.push((t.galley.text().to_string(), rect));
                        placed.push((t.galley.text().to_string(), painted.to_pos2()));
                    }
                    egui::Shape::Vec(v) => shapes.extend(v),
                    _ => {}
                }
            }
        };
        out.shapes.iter().for_each(|s| collect(&s.shape));
        let shown = Shown {
            texts,
            placed,
            length,
            more,
        };
        if SIGHT.take() {
            // (never blank: a list draws a result in sight, or says there is none)
            assert!(!in_view(&shown).is_empty(), "nothing in sight");
        }
        shown
    }

    thread_local! {
        /// A `List` was drawn in the frame (`frame` then asks for something in sight).
        static SIGHT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }

    /// The results as drawn before step 2.5 (`all`), in the panel's scroll area.
    fn head<'a>(found: &'a Found, p: &'a Pal, acts: &'a mut Vec<Act>) -> Box<Draw<'a>> {
        Box::new(move |ui, offset| {
            let mut area = egui::ScrollArea::vertical()
                .id_salt("search")
                .auto_shrink(false);
            if let Some(o) = offset {
                area = area.vertical_scroll_offset(o);
            }
            area.show(ui, |ui| all(ui, found, p, acts)).content_size.y
        })
    }

    /// The results as the list is to draw them, all drawn (`whole_from`), in the panel's
    /// scroll area.
    fn old<'a>(found: &'a Found, p: &'a Pal, acts: &'a mut Vec<Act>) -> Box<Draw<'a>> {
        old_from(found, 0, p, acts)
    }

    /// The results from the `from`th on as `old` draws them.
    fn old_from<'a>(
        found: &'a Found,
        from: usize,
        p: &'a Pal,
        acts: &'a mut Vec<Act>,
    ) -> Box<Draw<'a>> {
        Box::new(move |ui, offset| {
            let mut area = egui::ScrollArea::vertical()
                .id_salt("search")
                .auto_shrink(false);
            if let Some(o) = offset {
                area = area.vertical_scroll_offset(o);
            }
            area.show(ui, |ui| whole_from(ui, found, from, p, acts))
                .content_size
                .y
        })
    }

    /// The results as `List` draws them.
    fn new<'a>(
        list: &'a mut List,
        found: &'a Found,
        p: &'a Pal,
        acts: &'a mut Vec<Act>,
    ) -> Box<Draw<'a>> {
        Box::new(move |ui, offset| {
            SIGHT.set(true);
            list.show(ui, found, p, acts, offset)
        })
    }

    /// The texts by their places.
    fn sorted(mut t: Vec<(String, Rect)>) -> Vec<(String, Rect)> {
        t.sort_by(|a, b| {
            (a.1.top(), a.1.left(), &a.0)
                .partial_cmp(&(b.1.top(), b.1.left(), &b.0))
                .unwrap()
        });
        t
    }

    /// A list at rest, scrolled to its top and to its end, in the frames egui is asked for:
    /// its top and its end are where a list drawn whole (`whole_from`) puts them, the texts
    /// in sight painted on the same pixels. (At the end of a long list, over 400 results,
    /// against its last 40 drawn whole: a list of all drawn whole is off there by what
    /// egui's sums in `f32` lose on the way, points at the end of 4,000 notes.)
    fn as_whole(
        ctx: &egui::Context,
        width: f32,
        found: &Found,
        draw: &mut Draw,
        rest: &Shown,
        what: &str,
    ) {
        assert!(!rest.more, "at rest: {what}");
        let p = crate::md::pal(false);
        let results = found.notes().iter().filter(|s| s.lines.is_some()).count();
        let tail = if results > 400 { results - 40 } else { 0 };
        for (end, offset, from) in [("top", 0.0, 0), ("end", 1e7, tail)] {
            frame(ctx, width, Some(offset), vec![], draw);
            let shown = until_rest(200, || frame(ctx, width, None, vec![], draw));
            let whole_ctx = context(ctx.zoom_factor());
            let mut acts = vec![];
            let mut old = old_from(found, from, &p, &mut acts);
            // (the fonts come in the frame after the first)
            frame(&whole_ctx, width, Some(0.0), vec![], &mut old);
            let length = frame(&whole_ctx, width, Some(0.0), vec![], &mut old).length;
            let at = if end == "top" {
                0.0
            } else {
                (length - 600.0).max(0.0)
            };
            frame(&whole_ctx, width, Some(at), vec![], &mut old);
            let whole = frame(&whole_ctx, width, Some(at), vec![], &mut old);
            let seen = |s: &Shown| sorted(in_view(s).into_iter().cloned().collect());
            assert!(!seen(&whole).is_empty(), "{what}");
            assert_eq!(seen(&shown), seen(&whole), "the {end}: {what}");
        }
    }

    /// The same text at the top of the view, painted on the same pixels.
    fn same_top(now: &(String, Rect), then: &(String, Rect), what: &str) {
        assert_eq!(now, then, "{what}");
    }

    /// A context with the app's fonts and colours, zoomed by `zoom`.
    fn context(zoom: f32) -> egui::Context {
        let ctx = egui::Context::default();
        ctx.set_zoom_factor(zoom);
        crate::install_fonts(&ctx);
        crate::apply_theme(&ctx, false);
        ctx
    }

    /// The results drawn in sight only are drawn as when all were drawn (R7): the same texts
    /// at the same places, wherever the list is scrolled to and at two widths, and once the
    /// frames egui is asked for have measured every result, the list is as long. Each frame
    /// draws the results in sight and the first and the last, not all.
    #[test]
    fn the_results_in_sight_are_drawn_where_all_were_drawn() {
        let (_dir, v) = vault("places", 300);
        let found = Found::of(&v, Needle::new("apple"));
        let results = found.notes().iter().filter(|s| s.lines.is_some()).count();
        assert!(results > 200, "{results}");
        // (at a zoom where a point is no whole number of pixels too)
        let p = crate::md::pal(false);
        for (zoom, width) in [(1.0, 260.0), (1.0, 420.0), (1.25, 300.0), (1.5, 333.3)] {
            let (before, now) = (context(zoom), context(zoom));
            let mut list = List::default();
            // (within the list: a scroll beyond it springs back over the frames after)
            let (mut acts, mut acts2) = (vec![], vec![]);
            let mut old = old(&found, &p, &mut acts);
            let length = frame(&before, width, Some(0.0), vec![], &mut old).length;
            let end = length - 600.0;
            assert!(end > 5000.0, "{length}");
            let mut new = new(&mut list, &found, &p, &mut acts2);
            for offset in [0.0, 333.0, 2000.0, end / 2.0, end] {
                frame(&before, width, Some(offset), vec![], &mut old);
                let then = frame(&before, width, Some(offset), vec![], &mut old);
                let mut frames = 0;
                while frame(&now, width, Some(offset), vec![], &mut new).more {
                    frames += 1;
                    assert!(frames < 100, "measured within the frames asked for");
                }
                let rows = notes_core::test_hooks::SEARCH_ROWS.get();
                let shown = frame(&now, width, Some(offset), vec![], &mut new);
                let drawn = notes_core::test_hooks::SEARCH_ROWS.get() - rows;
                assert!(!shown.more, "nothing left to measure");
                assert!(!then.texts.is_empty());
                assert_eq!(
                    sorted(shown.texts),
                    sorted(then.texts),
                    "zoom {zoom}, width {width}, scrolled to {offset}"
                );
                assert_eq!(
                    shown.length, then.length,
                    "zoom {zoom}, width {width}, scrolled to {offset}"
                );
                assert!(
                    drawn <= 20,
                    "zoom {zoom}, width {width}, scrolled to {offset}: {drawn} drawn"
                );
            }
        }
    }

    /// Tab goes through the results, and Enter opens the one it reached, as when all were
    /// drawn: also past those in sight, and back with Shift+Tab.
    #[test]
    fn tab_reaches_the_results_it_reached() {
        let (_dir, v) = vault("tab", 120);
        let found = Found::of(&v, Needle::new("apple"));
        let p = crate::md::pal(false);
        let key = |key: egui::Key, modifiers: egui::Modifiers| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        };
        let opened = |draw: &mut dyn FnMut(&mut egui::Ui, &mut Vec<Act>)| {
            let ctx = context(1.0);
            let mut opened = vec![];
            let mut run = |events: Vec<egui::Event>| {
                let mut acts = vec![];
                frame(&ctx, 300.0, None, events, &mut |ui, _| {
                    draw(ui, &mut acts);
                    0.0
                });
                opened.extend(acts.into_iter().map(|a| match a {
                    Act::Open(rel, _) => rel,
                    _ => panic!("only opens"),
                }));
            };
            for _ in 0..3 {
                run(vec![]);
            }
            for (tabs, back) in [(1, 0), (25, 0), (30, 4), (10, 0)] {
                for _ in 0..tabs {
                    run(vec![key(egui::Key::Tab, egui::Modifiers::NONE)]);
                }
                for _ in 0..back {
                    run(vec![key(egui::Key::Tab, egui::Modifiers::SHIFT)]);
                }
                run(vec![key(egui::Key::Enter, egui::Modifiers::NONE)]);
                run(vec![]);
            }
            opened
        };
        let mut list = List::default();
        let new = opened(&mut |ui, acts| {
            list.show(ui, &found, &p, acts, None);
        });
        let old = opened(&mut |ui, acts| {
            egui::ScrollArea::vertical()
                .id_salt("search")
                .auto_shrink(false)
                .show(ui, |ui| all(ui, &found, &p, acts));
        });
        assert_eq!(new.len(), 4, "{new:?}");
        assert_eq!(new, old);
    }

    /// The text at the top of the view (of a panel at y 30 to 630) and where it is.
    fn top_text(shown: &Shown) -> (String, Rect) {
        shown
            .texts
            .iter()
            .filter(|(_, r)| r.bottom() > 31.0 && r.top() < 630.0)
            .min_by(|a, b| a.1.top().total_cmp(&b.1.top()))
            .cloned()
            .expect("a text in sight")
    }

    /// Frames as egui asks for them after `first`, up to `cap` of them (a loop fails).
    fn until_rest(cap: usize, mut frame: impl FnMut() -> Shown) -> Shown {
        for _ in 0..cap {
            let shown = frame();
            if !shown.more {
                return shown;
            }
        }
        panic!("still asking for frames after {cap}");
    }

    /// A long list at a zoom where a point is no whole number of pixels comes to rest: in the
    /// frames egui is asked for every result is measured once, and then nothing changes,
    /// also at the end of the list, far down (where a float has few places left for parts).
    #[test]
    fn a_long_list_comes_to_rest_at_any_zoom() {
        let (_dir, v) = vault("rest", 4000);
        let found = Found::of(&v, Needle::new("apple"));
        let p = crate::md::pal(false);
        for zoom in [1.2, 1.5] {
            let ctx = context(zoom);
            let (mut list, mut acts) = (List::default(), vec![]);
            let mut new = new(&mut list, &found, &p, &mut acts);
            frame(&ctx, 260.0, Some(0.0), vec![], &mut new);
            let rest = until_rest(200, || frame(&ctx, 260.0, None, vec![], &mut new));
            assert!(rest.length > 400_000.0, "{}", rest.length);
            frame(&ctx, 260.0, Some(rest.length - 600.0), vec![], &mut new);
            let end = until_rest(5, || frame(&ctx, 260.0, None, vec![], &mut new));
            for _ in 0..3 {
                let again = frame(&ctx, 260.0, None, vec![], &mut new);
                assert_eq!(again.length, end.length, "zoom {zoom}");
                assert_eq!(top_text(&again), top_text(&end), "zoom {zoom}");
            }
            as_whole(
                &ctx,
                260.0,
                &found,
                &mut new,
                &end,
                "the end of a long list",
            );
        }
    }

    /// The width changed far down a long list lays out no more than what is in sight and a
    /// budget a frame, and what is at the top of the view stays there, at its place, while
    /// the rest is measured in the frames after.
    #[test]
    fn a_width_changed_far_down_keeps_the_view_and_lays_out_little() {
        let (_dir, v) = vault("width", 4000);
        let found = Found::of(&v, Needle::new("apple"));
        let p = crate::md::pal(false);
        let ctx = context(1.0);
        let (mut list, mut acts) = (List::default(), vec![]);
        let mut new = new(&mut list, &found, &p, &mut acts);
        frame(&ctx, 260.0, Some(0.0), vec![], &mut new);
        until_rest(200, || frame(&ctx, 260.0, None, vec![], &mut new));
        frame(&ctx, 260.0, Some(300_000.0), vec![], &mut new);
        let at = until_rest(5, || frame(&ctx, 260.0, None, vec![], &mut new));
        let top = top_text(&at);
        for width in [258.0, 256.0] {
            for _ in 0..3 {
                let laid = LAID_OUT.get();
                let shown = frame(&ctx, width, None, vec![], &mut new);
                let laid = LAID_OUT.get() - laid;
                assert!(laid < 400, "{laid} of 4000 laid out at {width}");
                same_top(&top_text(&shown), &top, &format!("at {width}"));
            }
        }
        let rest = until_rest(200, || frame(&ctx, 256.0, None, vec![], &mut new));
        same_top(&top_text(&rest), &top, "at rest");
        as_whole(
            &ctx,
            256.0,
            &found,
            &mut new,
            &rest,
            "another width far down",
        );
    }

    /// The thumb of the scroll bar dragged as the results have just come, and held still:
    /// what is in sight does not move while it is held, nor the length of the list, nor
    /// after it is let go while the rest is measured.
    #[test]
    fn a_held_thumb_holds_what_is_in_sight() {
        let (_dir, v) = vault("thumb", 4000);
        let found = Found::of(&v, Needle::new("apple"));
        let p = crate::md::pal(false);
        let ctx = context(1.0);
        let (mut list, mut acts) = (List::default(), vec![]);
        let mut new = new(&mut list, &found, &p, &mut acts);
        let bar = 20.0 + 260.0 - 3.0;
        let moved = |y: f32| egui::Event::PointerMoved(Pos2::new(bar, y));
        let button = |y: f32, pressed: bool| egui::Event::PointerButton {
            pos: Pos2::new(bar, y),
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(&ctx, 260.0, Some(0.0), vec![], &mut new);
        frame(&ctx, 260.0, None, vec![moved(33.0)], &mut new);
        frame(&ctx, 260.0, None, vec![button(33.0, true)], &mut new);
        frame(&ctx, 260.0, None, vec![moved(150.0)], &mut new);
        frame(&ctx, 260.0, None, vec![moved(300.0)], &mut new);
        // (the scroll area follows the pointer in the frame after)
        let held = frame(&ctx, 260.0, None, vec![], &mut new);
        let top = top_text(&held);
        assert!(!top.0.starts_with("Apple 0"), "scrolled: {top:?}");
        for _ in 0..40 {
            let shown = frame(&ctx, 260.0, None, vec![], &mut new);
            assert_eq!(top_text(&shown), top, "held still");
            assert_eq!(shown.length, held.length, "held still");
        }
        frame(&ctx, 260.0, None, vec![button(300.0, false)], &mut new);
        let rest = until_rest(200, || frame(&ctx, 260.0, None, vec![], &mut new));
        same_top(&top_text(&rest), &top, "let go");
        as_whole(&ctx, 260.0, &found, &mut new, &rest, "a thumb let go");
    }

    /// The name of the last result.
    fn last_name(found: &Found) -> String {
        let last = found.notes().iter().rfind(|s| s.lines.is_some());
        last.expect("results").name.clone()
    }

    /// The texts painted in the view (a panel at y 30 to 630).
    fn in_view(shown: &Shown) -> Vec<&(String, Rect)> {
        let view = |r: &Rect| r.bottom() > 31.0 && r.top() < 629.0;
        shown.texts.iter().filter(|(_, r)| view(r)).collect()
    }

    /// Scrolled to a name at the top of the view, far down, all measured: the name and where.
    fn at_a_name(ctx: &egui::Context, width: f32, new: &mut Draw) -> (String, Rect) {
        frame(ctx, width, Some(0.0), vec![], new);
        until_rest(200, || frame(ctx, width, None, vec![], new));
        let shown = frame(ctx, width, Some(300_000.0), vec![], new);
        let name = |t: &&(String, Rect)| {
            t.0.starts_with("Apple") || t.0.starts_with("Note") || t.0.starts_with("A note")
        };
        let (_, r) = in_view(&shown)
            .into_iter()
            .filter(name)
            .find(|(_, r)| r.top() > 40.0)
            .cloned()
            .expect("a name in sight");
        frame(ctx, width, Some(300_000.0 + r.top() - 32.0), vec![], new);
        let rest = until_rest(200, || frame(ctx, width, None, vec![], new));
        let top = top_text(&rest);
        assert!(name(&&top), "{top:?}");
        top
    }

    /// Far down a long list, a query narrowed until all its results fit the view (the result
    /// that was at the top now below others), then broadened again: the view stays on the
    /// result at the top of the view now, not the one it was on before the narrowing (the
    /// anchor is what is at the top after each frame, an end holding it back or not).
    #[test]
    fn a_query_narrowed_to_fit_then_broadened_keeps_the_result_at_the_top() {
        let _in_frame = in_frame_up_to(usize::MAX);
        let dir = notes_core::test_hooks::TestDir::new("nv-search-narrowed");
        for i in 0..400 {
            let text = format!("common words\ntag{:02}x\n", i % 50);
            std::fs::write(dir.join(format!("Note {i:03}.md")), text).unwrap();
        }
        let v = Vault::open(dir.to_path_buf());
        let p = crate::md::pal(false);
        let ctx = context(1.0);
        let mut search = Search::default();
        let query = std::cell::RefCell::new("common".to_string());
        let mut acts = vec![];
        let mut draw = |ui: &mut egui::Ui, offset: Option<f32>| {
            assert!(search.current(ui.ctx(), &v, &query.borrow()));
            SIGHT.set(true);
            let Search { list, found, .. } = &mut search;
            list.show(ui, found.as_ref().unwrap(), &p, &mut acts, offset)
        };
        frame(&ctx, 260.0, Some(0.0), vec![], &mut draw);
        until_rest(400, || frame(&ctx, 260.0, None, vec![], &mut draw));
        frame(&ctx, 260.0, Some(300_000.0), vec![], &mut draw);
        let far = until_rest(400, || frame(&ctx, 260.0, None, vec![], &mut draw));
        let name = |shown: &Shown| {
            (in_view(shown).into_iter())
                .filter(|(t, _)| t.starts_with("Note "))
                .min_by(|a, b| a.1.top().total_cmp(&b.1.top()))
                .map(|(t, _)| t.clone())
                .expect("a name in sight")
        };
        let was: usize = name(&far)[5..].parse().unwrap();
        assert!(was >= 50, "far down: {was}");
        *query.borrow_mut() = format!("tag{:02}x", was % 50);
        let narrowed = until_rest(400, || frame(&ctx, 260.0, None, vec![], &mut draw));
        let first = name(&narrowed);
        assert_ne!(first, format!("Note {was:03}"), "the result at the top now");
        *query.borrow_mut() = "common".to_string();
        let mut frames = 0;
        loop {
            let shown = frame(&ctx, 260.0, None, vec![], &mut draw);
            assert_eq!(name(&shown), first, "broadened, frame {frames}");
            if !shown.more {
                break;
            }
            frames += 1;
            assert!(frames < 400, "frames asked for without end");
        }
    }

    /// The top of the list: what is first stays where it is while the rest is measured.
    /// The bottom: the thumb dragged to the end of a list not measured yet, held there until
    /// it stands still, and let go of: the last result stays in sight at the bottom, what is
    /// at the top stays, in the frames egui is asked for after (no spring back).
    #[test]
    fn a_thumb_let_go_at_the_bottom_leaves_the_end_in_sight() {
        let (_dir, v) = vault("bottom", 4000);
        let found = Found::of(&v, Needle::new("apple"));
        let last = last_name(&found);
        let p = crate::md::pal(false);
        for zoom in [1.0, 1.2, 1.5] {
            let ctx = context(zoom);
            let (mut list, mut acts) = (List::default(), vec![]);
            let mut new = new(&mut list, &found, &p, &mut acts);
            let first = top_text(&frame(&ctx, 260.0, None, vec![], &mut new));
            for _ in 0..3 {
                let shown = frame(&ctx, 260.0, None, vec![], &mut new);
                assert_eq!(top_text(&shown), first, "the top, zoom {zoom}");
            }
            let mut acts = vec![];
            let mut old = old(&found, &p, &mut acts);
            let whole = top_text(&frame(&context(zoom), 260.0, None, vec![], &mut old));
            assert_eq!(first, whole, "the top as when all were drawn, zoom {zoom}");
            let bar = 20.0 + 260.0 - 3.0;
            let pointer = |y: f32, pressed: Option<bool>| match pressed {
                None => egui::Event::PointerMoved(Pos2::new(bar, y)),
                Some(pressed) => egui::Event::PointerButton {
                    pos: Pos2::new(bar, y),
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            };
            frame(&ctx, 260.0, None, vec![pointer(33.0, None)], &mut new);
            frame(&ctx, 260.0, None, vec![pointer(33.0, Some(true))], &mut new);
            frame(&ctx, 260.0, None, vec![pointer(700.0, None)], &mut new);
            let mut held = frame(&ctx, 260.0, None, vec![], &mut new);
            for _ in 0..20 {
                let now = frame(&ctx, 260.0, None, vec![], &mut new);
                if top_text(&now) == top_text(&held) && now.length == held.length {
                    break;
                }
                held = now;
            }
            let top = top_text(&held);
            let end = |shown: &Shown| {
                let seen = in_view(shown)
                    .into_iter()
                    .find(|(t, _)| *t == last)
                    .cloned();
                assert!(seen.is_some(), "the last result in sight, zoom {zoom}");
            };
            end(&held);
            frame(
                &ctx,
                260.0,
                None,
                vec![pointer(700.0, Some(false))],
                &mut new,
            );
            let mut frames = 0;
            loop {
                let shown = frame(&ctx, 260.0, None, vec![], &mut new);
                same_top(&top_text(&shown), &top, &format!("let go, zoom {zoom}"));
                end(&shown);
                if !shown.more {
                    as_whole(&ctx, 260.0, &found, &mut new, &shown, "the bottom");
                    break;
                }
                frames += 1;
                assert!(frames < 200, "frames asked for without end");
            }
        }
    }

    /// Other results for the view (another query): where the note at the top of the view is
    /// among them, the view stays on it, from the first frame on; where it is not, the view
    /// stays at its offset; never a frame without results in sight. Through the panel's
    /// search (`Search::current`), the vault searched in the frame.
    #[test]
    fn other_results_keep_the_view_on_its_note() {
        let _in_frame = in_frame_up_to(usize::MAX);
        let (_dir, v) = vault("other", 4000);
        let p = crate::md::pal(false);
        let ctx = context(1.2);
        let mut search = Search::default();
        let query = std::cell::RefCell::new("apple");
        let mut acts = vec![];
        let mut draw = |ui: &mut egui::Ui, offset: Option<f32>| {
            assert!(search.current(ui.ctx(), &v, &query.borrow()));
            SIGHT.set(true);
            let Search { list, found, .. } = &mut search;
            list.show(ui, found.as_ref().unwrap(), &p, &mut acts, offset)
        };
        let top = at_a_name(&ctx, 260.0, &mut draw);
        // ("appl" finds what "apple" found, the lines the same)
        *query.borrow_mut() = "appl";
        let mut frames = 0;
        loop {
            let shown = frame(&ctx, 260.0, None, vec![], &mut draw);
            same_top(&top_text(&shown), &top, &format!("frame {frames}"));
            if !shown.more {
                let apple = Found::of(&v, Needle::new("appl"));
                as_whole(&ctx, 260.0, &apple, &mut draw, &shown, "other results");
                break;
            }
            frames += 1;
            assert!(frames < 200, "frames asked for without end");
        }
        *query.borrow_mut() = "willow";
        let mut frames = 0;
        loop {
            let shown = frame(&ctx, 260.0, None, vec![], &mut draw);
            assert!(
                !in_view(&shown).is_empty(),
                "results in sight, frame {frames}"
            );
            if !shown.more {
                let willow = Found::of(&v, Needle::new("willow"));
                as_whole(
                    &ctx,
                    260.0,
                    &willow,
                    &mut draw,
                    &shown,
                    "results without the note",
                );
                break;
            }
            frames += 1;
            assert!(frames < 200, "frames asked for without end");
        }
    }

    /// The edge of the panel dragged far down a long list (the width changing by parts of a
    /// point each frame, a button held), and the zoom changed: the result at the top of the
    /// view stays there, each frame, laid out at the width it is drawn at; also once let go of.
    #[test]
    fn a_width_or_zoom_changed_keeps_the_result_at_the_top() {
        let (_dir, v) = vault("edge", 4000);
        let found = Found::of(&v, Needle::new("apple"));
        let p = crate::md::pal(false);
        for zoom in [1.0, 1.2] {
            let ctx = context(zoom);
            let (mut list, mut acts) = (List::default(), vec![]);
            let mut new = new(&mut list, &found, &p, &mut acts);
            at_a_name(&ctx, 260.0, &mut new);
            let placed = |shown: &Shown| {
                let (text, _) = top_text(shown);
                let at = shown.placed.iter().find(|(t, _)| *t == text).cloned();
                at.expect("the text at the top placed")
            };
            let top = placed(&frame(&ctx, 260.0, None, vec![], &mut new));
            // (within a point: the place of the text in its result changes with the width
            // or the zoom by parts of a pixel too; where its galley is put, as the ink of its
            // letters moves within it with the zoom by the font's pixels)
            let near = |shown: &Shown, what: &str| {
                let now = placed(shown);
                assert_eq!(now.0, top.0, "{what}, zoom {zoom}");
                assert!((now.1.y - top.1.y).abs() < 1.0, "{what}: {now:?} {top:?}");
            };
            let missed = WIDTH_MISSED.get();
            let edge = Pos2::new(900.0, 300.0);
            let press = |pressed| egui::Event::PointerButton {
                pos: edge,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            frame(&ctx, 260.0, None, vec![press(true)], &mut new);
            let mut width = 260.0;
            for k in 0..15 {
                width -= 0.7;
                let at = edge - Vec2::new(0.7 * k as f32, 0.0);
                let shown = frame(
                    &ctx,
                    width,
                    None,
                    vec![egui::Event::PointerMoved(at)],
                    &mut new,
                );
                near(&shown, "dragged");
            }
            near(
                &frame(&ctx, width, None, vec![press(false)], &mut new),
                "let go",
            );
            near(
                &until_rest(200, || frame(&ctx, width, None, vec![], &mut new)),
                "at rest",
            );
            assert_eq!(WIDTH_MISSED.get(), missed, "laid out at the width reckoned");
            ctx.set_zoom_factor(zoom * 1.25);
            near(&frame(&ctx, width, None, vec![], &mut new), "zoomed");
            let rest = until_rest(200, || frame(&ctx, width, None, vec![], &mut new));
            near(&rest, "zoomed, at rest");
            as_whole(&ctx, width, &found, &mut new, &rest, "zoomed");
        }
    }

    /// A panel drawing `Search` for the query in `query`, the vault searched in the frame.
    fn searching<'a>(
        search: &'a mut Search,
        v: &'a Vault,
        query: &'a std::cell::RefCell<&'static str>,
        p: &'a Pal,
        acts: &'a mut Vec<Act>,
    ) -> Box<Draw<'a>> {
        Box::new(move |ui, offset| {
            assert!(search.current(ui.ctx(), v, &query.borrow()));
            SIGHT.set(true);
            let Search { list, found, .. } = search;
            list.show(ui, found.as_ref().unwrap(), p, acts, offset)
        })
    }

    /// A query made broader (Backspace: "note 22" to "note 2"), the note at the top of the
    /// view among the results it finds: the note stays where it is in every frame egui is
    /// asked for (not drawn lower for a frame), and at rest the list is where a list drawn
    /// whole puts it.
    #[test]
    fn a_broader_query_keeps_the_note_in_its_place() {
        let _in_frame = in_frame_up_to(usize::MAX);
        let (_dir, v) = vault("broader", 400);
        let p = crate::md::pal(false);
        let ctx = context(1.2);
        let mut search = Search::default();
        let query = std::cell::RefCell::new("note 22");
        let mut acts = vec![];
        let mut draw = searching(&mut search, &v, &query, &p, &mut acts);
        let named = |shown: &Shown| {
            in_view(shown)
                .into_iter()
                .find(|(t, _)| t == "Note 22")
                .cloned()
                .expect("Note 22 in sight")
        };
        frame(&ctx, 260.0, None, vec![], &mut draw);
        let then = named(&until_rest(200, || {
            frame(&ctx, 260.0, None, vec![], &mut draw)
        }));
        *query.borrow_mut() = "note 2";
        let mut frames = 0;
        loop {
            let shown = frame(&ctx, 260.0, None, vec![], &mut draw);
            same_top(&named(&shown), &then, &format!("frame {frames}"));
            if !shown.more {
                let broader = Found::of(&v, Needle::new("note 2"));
                as_whole(&ctx, 260.0, &broader, &mut draw, &shown, "a broader query");
                break;
            }
            frames += 1;
            assert!(frames < 200, "frames asked for without end");
        }
    }

    /// Far down a long list, a button held (on the scroll bar's thumb), and a query that
    /// finds one note done meanwhile: the note is in sight from the frame it is found in,
    /// while the button is held and after it is let go.
    #[test]
    fn a_shorter_result_is_in_sight_while_a_button_is_held() {
        let _in_frame = in_frame_up_to(usize::MAX);
        let (_dir, v) = vault("shorter", 400);
        let p = crate::md::pal(false);
        let ctx = context(1.2);
        let mut search = Search::default();
        let query = std::cell::RefCell::new("apple");
        let mut acts = vec![];
        let mut draw = searching(&mut search, &v, &query, &p, &mut acts);
        let bar = 20.0 + 260.0 - 3.0;
        let pointer = |y: f32, pressed: Option<bool>| match pressed {
            None => egui::Event::PointerMoved(Pos2::new(bar, y)),
            Some(pressed) => egui::Event::PointerButton {
                pos: Pos2::new(bar, y),
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            },
        };
        frame(&ctx, 260.0, None, vec![], &mut draw);
        let rest = until_rest(200, || frame(&ctx, 260.0, None, vec![], &mut draw));
        assert!(rest.length > 20_000.0, "{}", rest.length);
        frame(&ctx, 260.0, Some(rest.length - 2000.0), vec![], &mut draw);
        until_rest(200, || frame(&ctx, 260.0, None, vec![], &mut draw));
        // (the thumb is at the bottom of the bar, far down)
        frame(&ctx, 260.0, None, vec![pointer(610.0, None)], &mut draw);
        frame(
            &ctx,
            260.0,
            None,
            vec![pointer(610.0, Some(true))],
            &mut draw,
        );
        let one = "Note 397";
        *query.borrow_mut() = "note 397";
        let seen = |shown: &Shown, what: &str| {
            assert!(
                in_view(shown).iter().any(|(t, _)| t == one),
                "{one} in sight, {what}: {:?}",
                in_view(shown)
            );
        };
        let mut frames = 0;
        loop {
            let shown = frame(&ctx, 260.0, None, vec![], &mut draw);
            seen(&shown, &format!("held, frame {frames}"));
            if !shown.more {
                break;
            }
            frames += 1;
            assert!(frames < 200, "frames asked for without end");
        }
        let shown = frame(
            &ctx,
            260.0,
            None,
            vec![pointer(610.0, Some(false))],
            &mut draw,
        );
        seen(&shown, "let go");
        let rest = until_rest(200, || frame(&ctx, 260.0, None, vec![], &mut draw));
        seen(&rest, "at rest");
        let found = Found::of(&v, Needle::new("note 397"));
        as_whole(&ctx, 260.0, &found, &mut draw, &rest, "a shorter result");
    }

    /// At the bottom of a long list, a trackpad pulled on past the end (fingers on it, then
    /// off): egui holds the list past its end and springs back as with all results drawn,
    /// frame by frame, and the list comes to rest with its end at the bottom of the view,
    /// where a list drawn whole puts it.
    #[test]
    fn a_trackpad_pulled_past_the_end_springs_back_to_it() {
        let (_dir, v) = vault("trackpad", 400);
        let found = Found::of(&v, Needle::new("apple"));
        let last = last_name(&found);
        let p = crate::md::pal(false);
        let wheel = |delta: f32, phase| egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: Vec2::new(0.0, delta),
            phase,
            source: egui::MouseWheelSource::Trackpad,
            modifiers: egui::Modifiers::NONE,
        };
        let end = |shown: &Shown| {
            in_view(shown)
                .into_iter()
                .filter(|(t, _)| t.starts_with("Line") || t == "an apple" || *t == last)
                .map(|(_, r)| r.bottom())
                .fold(f32::MIN, f32::max)
        };
        // (the end of the list at the bottom, and where it is in each frame of the pull
        // and after, up to rest)
        let pull = |ctx: &egui::Context, draw: &mut Draw| {
            frame(ctx, 260.0, Some(0.0), vec![], draw);
            let rest = until_rest(200, || frame(ctx, 260.0, None, vec![], draw));
            frame(ctx, 260.0, Some(rest.length), vec![], draw);
            let bottom = until_rest(200, || frame(ctx, 260.0, None, vec![], draw));
            let inside = egui::Event::PointerMoved(Pos2::new(150.0, 300.0));
            let mut events = vec![inside, wheel(-45.0, egui::TouchPhase::Start)];
            let mut ends = vec![];
            for _ in 0..15 {
                events.push(wheel(-45.0, egui::TouchPhase::Move));
                ends.push(end(&frame(
                    ctx,
                    260.0,
                    None,
                    std::mem::take(&mut events),
                    draw,
                )));
            }
            let mut shown = frame(
                ctx,
                260.0,
                None,
                vec![wheel(0.0, egui::TouchPhase::End)],
                draw,
            );
            let mut frames = 0;
            while shown.more {
                ends.push(end(&shown));
                shown = frame(ctx, 260.0, None, vec![], draw);
                frames += 1;
                assert!(frames < 400, "frames asked for without end");
            }
            (end(&bottom), ends, shown)
        };
        let ctx = context(1.2);
        let (mut list, mut acts) = (List::default(), vec![]);
        let mut new = new(&mut list, &found, &p, &mut acts);
        let (at, ends, rest) = pull(&ctx, &mut new);
        assert!(ends[14] < at - 30.0, "held past the end: {ends:?}");
        assert_eq!(end(&rest), at, "the end at the bottom again");
        let mut acts = vec![];
        let (whole_at, whole_ends, _) = pull(&context(1.2), &mut old(&found, &p, &mut acts));
        assert_eq!(
            (at, ends),
            (whole_at, whole_ends),
            "as with all results drawn"
        );
        as_whole(&ctx, 260.0, &found, &mut new, &rest, "a trackpad let go of");
    }

    /// `top` clicked on: where it is once the frames egui is asked for after have come to an
    /// end (it is in sight in each).
    fn click_on(ctx: &egui::Context, draw: &mut Draw, top: &(String, Rect)) -> (String, Rect) {
        let at = top.1.center();
        let button = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(ctx, 260.0, None, vec![egui::Event::PointerMoved(at)], draw);
        frame(ctx, 260.0, None, vec![button(true)], draw);
        let mut shown = frame(ctx, 260.0, None, vec![button(false)], draw);
        let mut frames = 0;
        loop {
            let title = in_view(&shown).into_iter().find(|t| t.0 == top.0).cloned();
            let title = title.unwrap_or_else(|| panic!("the title in sight, frame {frames}"));
            if !shown.more {
                return title;
            }
            shown = frame(ctx, 260.0, None, vec![], draw);
            frames += 1;
            assert!(frames < 200, "frames asked for without end");
        }
    }

    /// A click on the title at the top of the view while the results above are measured
    /// (`appl` to `apple`, far down, at 120 %): egui puts the text's cursor in view (the
    /// title moves a few points, as it did with all results drawn before step 2.5), and the
    /// title lands where the same click puts it once all are measured, in sight in every
    /// frame egui is asked for.
    #[test]
    fn a_click_while_measuring_lands_where_it_lands_at_rest() {
        let _in_frame = in_frame_up_to(usize::MAX);
        let (_dir, v) = vault("click", 4000);
        let p = crate::md::pal(false);
        let click = |measuring: bool| {
            let ctx = context(1.2);
            let mut search = Search::default();
            let query = std::cell::RefCell::new("appl");
            let mut acts = vec![];
            let mut draw = searching(&mut search, &v, &query, &p, &mut acts);
            let top = at_a_name(&ctx, 260.0, &mut draw);
            *query.borrow_mut() = "apple";
            let mut shown = frame(&ctx, 260.0, None, vec![], &mut draw);
            if !measuring {
                shown = until_rest(200, || frame(&ctx, 260.0, None, vec![], &mut draw));
            }
            assert_eq!(top_text(&shown), top, "before the click");
            (top.clone(), click_on(&ctx, &mut draw, &top))
        };
        let (top, at_rest) = click(false);
        assert!(
            at_rest.1.top() > top.1.top(),
            "the click moves it: {at_rest:?}"
        );
        let (_, measuring) = click(true);
        assert_eq!(measuring, at_rest);
        // (before step 2.5 too)
        let ctx = context(1.2);
        let found = Found::of(&v, Needle::new("apple"));
        let mut acts = vec![];
        let mut before = head(&found, &p, &mut acts);
        let top = at_a_name(&ctx, 260.0, &mut before);
        let then = click_on(&ctx, &mut before, &top);
        assert!(then.1.top() > top.1.top(), "the click moved it: {then:?}");
    }

    /// At rest at the end of the list, a trackpad pulled past it (15 deltas of 45 points)
    /// and let go of: egui springs back in the frames after.
    fn pulled_past_the_end(ctx: &egui::Context, width: f32, draw: &mut Draw) {
        let wheel = |delta: f32, phase| egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: Vec2::new(0.0, delta),
            phase,
            source: egui::MouseWheelSource::Trackpad,
            modifiers: egui::Modifiers::NONE,
        };
        frame(ctx, width, None, vec![], draw);
        let rest = until_rest(200, || frame(ctx, width, None, vec![], draw));
        frame(ctx, width, Some(rest.length), vec![], draw);
        until_rest(200, || frame(ctx, width, None, vec![], draw));
        let inside = egui::Event::PointerMoved(Pos2::new(150.0, 300.0));
        let mut events = vec![inside, wheel(-45.0, egui::TouchPhase::Start)];
        for _ in 0..15 {
            events.push(wheel(-45.0, egui::TouchPhase::Move));
            frame(ctx, width, None, std::mem::take(&mut events), draw);
        }
        let end = vec![wheel(0.0, egui::TouchPhase::End)];
        assert!(frame(ctx, width, None, end, draw).more, "springs back");
    }

    /// Other results while egui springs back from past the end of the list (120 %, a
    /// trackpad pulled past the bottom and let go of, the query changed three frames after):
    /// a result in sight in every frame, from the frame of the change on, also where the new
    /// list is much shorter; at rest, the list where a list drawn whole puts it.
    #[test]
    fn other_results_while_springing_back_are_in_sight() {
        let _in_frame = in_frame_up_to(usize::MAX);
        let (_dir, v) = vault("spring", 400);
        let p = crate::md::pal(false);
        for to in ["appl", "note 2"] {
            let ctx = context(1.2);
            let mut search = Search::default();
            let query = std::cell::RefCell::new("apple");
            let mut acts = vec![];
            let mut draw = searching(&mut search, &v, &query, &p, &mut acts);
            pulled_past_the_end(&ctx, 260.0, &mut draw);
            for _ in 0..3 {
                assert!(
                    frame(&ctx, 260.0, None, vec![], &mut draw).more,
                    "springs back"
                );
            }
            *query.borrow_mut() = to;
            // (`frame` asks for a result in sight in each of them)
            let rest = until_rest(200, || frame(&ctx, 260.0, None, vec![], &mut draw));
            let found = Found::of(&v, Needle::new(to));
            as_whole(&ctx, 260.0, &found, &mut draw, &rest, to);
        }
    }

    /// What is at the top of the view stays on its pixels in every frame egui is asked for
    /// while the results above it are measured: after the query is refined far down (`appl`
    /// to `apple`), and after the width is changed (260 to 256 points), at 100, 120 and 150 %.
    #[test]
    fn the_top_of_the_view_stays_on_its_pixels_while_measuring() {
        let _in_frame = in_frame_up_to(usize::MAX);
        let (_dir, v) = vault("pixels", 4000);
        let p = crate::md::pal(false);
        for zoom in [1.0, 1.2, 1.5] {
            let ctx = context(zoom);
            let mut search = Search::default();
            let query = std::cell::RefCell::new("appl");
            let mut acts = vec![];
            let mut draw = searching(&mut search, &v, &query, &p, &mut acts);
            let top = at_a_name(&ctx, 260.0, &mut draw);
            *query.borrow_mut() = "apple";
            let mut frames = 0;
            loop {
                let shown = frame(&ctx, 260.0, None, vec![], &mut draw);
                same_top(
                    &top_text(&shown),
                    &top,
                    &format!("refined, zoom {zoom}, {frames}"),
                );
                if !shown.more {
                    break;
                }
                frames += 1;
                assert!(frames < 200, "frames asked for without end");
            }
            let mut shown = frame(&ctx, 256.0, None, vec![], &mut draw);
            let top = top_text(&shown);
            assert!(shown.more, "measured anew");
            let mut frames = 0;
            while shown.more {
                shown = frame(&ctx, 256.0, None, vec![], &mut draw);
                same_top(
                    &top_text(&shown),
                    &top,
                    &format!("narrower, zoom {zoom}, {frames}"),
                );
                frames += 1;
                assert!(frames < 200, "frames asked for without end");
            }
        }
    }

    /// Other results while egui heads for an offset it was given (a click on the title at the
    /// top far down puts its text's cursor in view; the query refined in the frame after, so
    /// that every result is measured anew): egui's motion ends, and the title stays where it
    /// is in that frame, in every frame egui is asked for after.
    #[test]
    fn other_results_end_a_scroll_egui_heads_for() {
        let _in_frame = in_frame_up_to(usize::MAX);
        let (_dir, v) = vault("heads", 4000);
        let p = crate::md::pal(false);
        let ctx = context(1.2);
        let mut search = Search::default();
        let query = std::cell::RefCell::new("appl");
        let mut acts = vec![];
        let mut draw = searching(&mut search, &v, &query, &p, &mut acts);
        let top = at_a_name(&ctx, 260.0, &mut draw);
        let at = top.1.center();
        let button = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(
            &ctx,
            260.0,
            None,
            vec![egui::Event::PointerMoved(at)],
            &mut draw,
        );
        frame(&ctx, 260.0, None, vec![button(true)], &mut draw);
        assert!(frame(&ctx, 260.0, None, vec![button(false)], &mut draw).more);
        *query.borrow_mut() = "apple";
        let shown = frame(&ctx, 260.0, None, vec![], &mut draw);
        let title = |shown: &Shown| in_view(shown).into_iter().find(|t| t.0 == top.0).cloned();
        let then = title(&shown).expect("the title in sight");
        let mut shown = shown;
        let mut frames = 0;
        while shown.more {
            shown = frame(&ctx, 260.0, None, vec![], &mut draw);
            assert_eq!(title(&shown), Some(then.clone()), "frame {frames}");
            frames += 1;
            assert!(frames < 200, "frames asked for without end");
        }
    }

    /// The width changed while egui springs back from past the end of the list (100 and
    /// 120 %, the panel's edge dragged inward a point a frame, a button held, then let go
    /// of): a result in sight in every frame, the view on the anchor within the list measured
    /// anew, and at rest the list where a list drawn whole puts it, in the frames egui is
    /// asked for.
    #[test]
    fn a_width_changed_while_springing_back_keeps_results_in_sight() {
        let (_dir, v) = vault("narrower", 400);
        let found = Found::of(&v, Needle::new("apple"));
        let p = crate::md::pal(false);
        for zoom in [1.0, 1.2] {
            let ctx = context(zoom);
            let (mut list, mut acts) = (List::default(), vec![]);
            let mut new = new(&mut list, &found, &p, &mut acts);
            pulled_past_the_end(&ctx, 260.0, &mut new);
            let edge = Pos2::new(900.0, 300.0);
            let press = |pressed| egui::Event::PointerButton {
                pos: edge,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            // (`frame` asks for a result in sight in each)
            frame(&ctx, 260.0, None, vec![press(true)], &mut new);
            let mut width = 260.0;
            for k in 1..=20 {
                width -= 1.0;
                let at = edge - Vec2::new(k as f32, 0.0);
                frame(
                    &ctx,
                    width,
                    None,
                    vec![egui::Event::PointerMoved(at)],
                    &mut new,
                );
            }
            frame(&ctx, width, None, vec![press(false)], &mut new);
            let rest = until_rest(200, || frame(&ctx, width, None, vec![], &mut new));
            as_whole(
                &ctx,
                width,
                &found,
                &mut new,
                &rest,
                &format!("zoom {zoom}"),
            );
        }
    }

    /// A flick upward through results not measured yet (`appl` to `apple` far down in 800
    /// notes, the frame after), by touch: egui coasts, and a text in sight moves less from
    /// frame to frame as it slows down (never more than in the frame before, beyond a pixel),
    /// in the frames egui is asked for. (The pointer drags no list: egui scrolls by dragging
    /// only on a touch screen, `DragScroll::OnTouch`.)
    #[test]
    fn a_flick_through_results_not_measured_slows_down_smoothly() {
        let _in_frame = in_frame_up_to(usize::MAX);
        let (_dir, v) = vault("flick", 800);
        let p = crate::md::pal(false);
        for zoom in [1.0, 1.2] {
            let ctx = context(zoom);
            let mut search = Search::default();
            let query = std::cell::RefCell::new("appl");
            let mut acts = vec![];
            let mut draw = searching(&mut search, &v, &query, &p, &mut acts);
            frame(&ctx, 260.0, Some(0.0), vec![], &mut draw);
            until_rest(200, || frame(&ctx, 260.0, None, vec![], &mut draw));
            frame(&ctx, 260.0, Some(40_000.0), vec![], &mut draw);
            until_rest(200, || frame(&ctx, 260.0, None, vec![], &mut draw));
            let mut at = Pos2::new(150.0, 40.0);
            let finger = |at: Pos2, phase| egui::Event::Touch {
                device_id: egui::TouchDeviceId(0),
                id: egui::TouchId(0),
                phase,
                pos: at,
                force: None,
            };
            let button = |at: Pos2, pressed| egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            // (a touch screen seen first: egui then drags lists by touch; the flick in the
            // frame after the change)
            let away = Pos2::new(900.0, 700.0);
            let seen = vec![
                finger(away, egui::TouchPhase::Start),
                finger(away, egui::TouchPhase::End),
            ];
            frame(&ctx, 260.0, None, seen, &mut draw);
            *query.borrow_mut() = "apple";
            frame(&ctx, 260.0, None, vec![], &mut draw);
            let events = vec![
                finger(at, egui::TouchPhase::Start),
                egui::Event::PointerMoved(at),
                button(at, true),
            ];
            frame(&ctx, 260.0, None, events, &mut draw);
            for _ in 0..5 {
                at.y += 150.0;
                let events = vec![
                    finger(at, egui::TouchPhase::Move),
                    egui::Event::PointerMoved(at),
                ];
                frame(&ctx, 260.0, None, events, &mut draw);
            }
            let events = vec![finger(at, egui::TouchPhase::End), button(at, false)];
            let mut before = frame(&ctx, 260.0, None, events, &mut draw);
            // (how far a text in sight in both frames moved)
            let moved = |a: &Shown, b: &Shown| {
                let once = |s: &Shown, t: &str| {
                    let mut it = in_view(s).into_iter().filter(|(u, _)| u == t);
                    it.next().filter(|_| it.next().is_none()).cloned()
                };
                // (the one nearest the middle of the view: below what comes in at its top)
                let mut texts = in_view(b);
                texts.sort_by(|x, y| {
                    let off = |r: &Rect| (r.center().y - 330.0).abs();
                    off(&x.1).total_cmp(&off(&y.1))
                });
                texts
                    .into_iter()
                    .find_map(|(t, _)| Some(once(b, t)?.1.top() - once(a, t)?.1.top()))
            };
            let mut last: Option<f32> = None;
            let (mut frames, mut went) = (0, 0.0);
            while before.more {
                let now = frame(&ctx, 260.0, None, vec![], &mut draw);
                let step = moved(&before, &now).expect("a text in sight in both");
                assert!(
                    step >= 0.0,
                    "upward only: {step}, frame {frames}, zoom {zoom}"
                );
                if let Some(last) = last {
                    assert!(
                        step <= last + 1.0 / zoom + 1e-3,
                        "slowing down: {step} after {last}, frame {frames}, zoom {zoom}"
                    );
                }
                last = Some(step);
                went += step;
                before = now;
                frames += 1;
                assert!(frames < 400, "frames asked for without end");
            }
            assert!(
                went > 300.0,
                "coasted: {went} in {frames} frames, zoom {zoom}"
            );
        }
    }

    /// A result's beginning exactly at the top of the view (the sixth, all measured, at rest),
    /// and the panel's edge dragged inward 8 points at a time with the button held, at 100,
    /// 120, 125 and 150 %: the title at the top is painted on the same pixel row in every
    /// frame egui is asked for (the result above it, measured anew at the new width, moves
    /// nothing in sight).
    #[test]
    fn a_result_at_the_top_stays_while_the_width_is_dragged() {
        let (_dir, v) = vault("edge-top", 400);
        let found = Found::of(&v, Needle::new("apple"));
        let p = crate::md::pal(false);
        for zoom in [1.0, 1.2, 1.25, 1.5] {
            let ctx = context(zoom);
            let mut list = List::default();
            let mut acts = vec![];
            {
                let mut new = new(&mut list, &found, &p, &mut acts);
                frame(&ctx, 260.0, Some(0.0), vec![], &mut new);
                until_rest(200, || frame(&ctx, 260.0, None, vec![], &mut new));
            }
            // (the offset at which the sixth result begins at the top of the view)
            let ppp = ctx.pixels_per_point();
            let e: i64 = list.shown[..5]
                .iter()
                .map(|i| pixels(list.heights[*i], ppp))
                .sum();
            let content = |o: f32| ((30.0 - o) * ppp).round() as i64;
            let offset = 30.0 - (content(0.0) - e) as f32 / ppp;
            let name = found.notes()[list.shown[5]].name.clone();
            let mut new = new(&mut list, &found, &p, &mut acts);
            frame(&ctx, 260.0, Some(offset), vec![], &mut new);
            let rest = until_rest(200, || frame(&ctx, 260.0, None, vec![], &mut new));
            let title = |shown: &Shown| {
                in_view(shown)
                    .into_iter()
                    .find(|t| t.0 == name)
                    .map(|t| t.1.top())
            };
            let top = title(&rest).expect("the sixth result in sight");
            assert!(
                (30.0..40.0).contains(&top),
                "at the top: {top}, zoom {zoom}"
            );
            let edge = Pos2::new(900.0, 300.0);
            let press = |pressed| egui::Event::PointerButton {
                pos: edge,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            let at = |shown: &Shown, what: &str| {
                assert_eq!(title(shown), Some(top), "{what}, zoom {zoom}");
            };
            at(
                &frame(&ctx, 260.0, None, vec![press(true)], &mut new),
                "pressed",
            );
            let mut width = 260.0;
            for step in 1..=4 {
                width -= 8.0;
                let moved = egui::Event::PointerMoved(edge - Vec2::new(8.0 * step as f32, 0.0));
                let mut shown = frame(&ctx, width, None, vec![moved], &mut new);
                at(&shown, &format!("step {step}"));
                let mut frames = 0;
                while shown.more {
                    shown = frame(&ctx, width, None, vec![], &mut new);
                    at(&shown, &format!("step {step}, still frame {frames}"));
                    frames += 1;
                    assert!(frames < 200, "frames asked for without end");
                }
            }
            at(
                &frame(&ctx, width, None, vec![press(false)], &mut new),
                "let go",
            );
            let rest = until_rest(200, || frame(&ctx, width, None, vec![], &mut new));
            at(&rest, "at rest");
        }
    }
}
