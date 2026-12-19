//! What a shown base computes from the vault, kept until what it is computed from changes
//! (PERFPLAN R2): the index of the vault's files, the results of a view, the properties its
//! menus offer. Nothing is computed again in a frame at rest. Where the vault is large these
//! are computed on a thread of the pool (`loads::Load`): meanwhile the base says that it is
//! computing, in the room its results took (R5, R6), and what was computed for another state
//! is never shown (R3). What is drawn from the results besides them (the covers of cards, the
//! pins of a map) is computed with them.
use super::expr::Index;
use super::table::{Cover, cover};
use super::{Base, Results, known_props, run};
use crate::loads::Load;
use eframe::egui;
use notes_core::bases::map::{Pin, pins};
use notes_core::clock::{self, Seen};
use notes_core::vault::{IndexTicket, Vault};
use std::collections::HashMap;
use std::sync::Arc;

/// From how many rows (the notes and other files of the vault) on the index and the views of
/// a base are computed on a thread. Below it they take some milliseconds at most, and are
/// computed in the frame that needs them: a small vault never shows a base computing.
const THREAD_FROM: usize = 500;

#[cfg(test)]
thread_local! {
    /// `THREAD_FROM` as this test has it (`thread_from`)
    static TEST_THREAD_FROM: std::cell::Cell<usize> = const { std::cell::Cell::new(THREAD_FROM) };
}

/// A test that computes on a thread from `rows` rows on, until what this returns is let go of.
#[cfg(test)]
pub fn thread_from(rows: usize) -> impl Drop {
    struct Back;
    impl Drop for Back {
        fn drop(&mut self) {
            TEST_THREAD_FROM.set(THREAD_FROM);
        }
    }
    TEST_THREAD_FROM.set(rows);
    Back
}

/// Whether the work over `rows` rows goes to a thread.
fn on_a_thread(rows: usize) -> bool {
    #[cfg(test)]
    return rows >= TEST_THREAD_FROM.get();
    #[cfg(not(test))]
    return rows >= THREAD_FROM;
}

/// The index of the vault for Bases, as the bases drawn in a frame ask for it: one for all
/// of them. Its reading from the whole vault (after the vault was opened, rescanned or read
/// again) is done on a thread; an edit of a note or file reads its row anew in the frame
/// (`Vault::base_index_ready`).
#[derive(Default)]
pub struct IndexWork {
    /// the index being read, and which reading it is (`Vault::take_index`)
    load: Option<(IndexTicket, Load<Option<Index>>)>,
}

impl IndexWork {
    /// The index, or None while it is read.
    pub fn get(&mut self, ctx: &egui::Context, vault: &Vault) -> Option<Arc<Index>> {
        if let Some(ix) = vault.base_index_ready() {
            self.load = None;
            return Some(ix);
        }
        if !on_a_thread(vault.index_len()) {
            self.load = None;
            return Some(vault.base_index());
        }
        if let Some((ticket, load)) = &mut self.load {
            let ticket = *ticket;
            let read = load.poll(|| None)?.take();
            self.load = None;
            match read {
                Some(ix) => {
                    // (kept where the vault is still what it was read from, but for edits)
                    vault.take_index(ticket, ix);
                    if let Some(ix) = vault.base_index_ready() {
                        return Some(ix);
                    }
                }
                // its thread failed: read here, as before
                None => return Some(vault.base_index()),
            }
        }
        let job = vault.index_job();
        self.load = Some((job.ticket(), Load::start(ctx, move || Some(job.run()))));
        None
    }
}

/// What the results of a view were computed from.
struct RunOf {
    stamp: u64,
    doc: yaml_rust2::Yaml,
    error: Option<String>,
    view: usize,
    this: Option<usize>,
    search: String,
}

impl RunOf {
    fn new(ix: &Index, base: &Base, view: usize, this: Option<usize>, search: &str) -> Self {
        RunOf {
            stamp: ix.stamp(),
            doc: base.doc.clone(),
            error: base.error.clone(),
            view,
            this,
            search: search.to_string(),
        }
    }

    /// A base is what its YAML says (`Base::from_doc`), or the error of reading it.
    fn is(&self, ix: &Index, base: &Base, view: usize, this: Option<usize>, search: &str) -> bool {
        self.stamp == ix.stamp()
            && self.view == view
            && self.this == this
            && self.search == search
            && self.error == base.error
            && self.doc == base.doc
    }
}

/// What is drawn from the results of a view besides them, computed with them (once per
/// change, as they are): the covers of its cards by row of the index, the pins of its map.
#[derive(Default)]
pub struct Extra {
    pub covers: HashMap<usize, Cover>,
    pub pins: Option<Vec<Pin>>,
}

/// Computed for a view: its results, what is drawn from them, and what the computing read of
/// the clock (a view of `today()` is another one tomorrow).
#[derive(Clone)]
struct Done {
    res: Arc<Results>,
    extra: Arc<Extra>,
    seen: Seen,
}

impl Done {
    /// View `vi` computed, with the clock it read.
    fn compute(base: &Base, vi: usize, ix: &Index, this: Option<usize>, search: &str) -> Done {
        let ((res, extra), seen) = clock::seen(|| {
            let res = run(base, vi, ix, this, search);
            let mut extra = Extra::default();
            match base.views.get(vi) {
                Some(view) if matches!(&*view.kind, "cards" | "kanban") && view.image.is_some() => {
                    extra.covers = (res.groups.iter().flat_map(|g| &g.rows))
                        .filter_map(|r| Some((r.row, cover(base, view, ix, r.row)?)))
                        .collect();
                }
                Some(view) if view.kind == "map" => extra.pins = pins(base, view, &res, ix),
                _ => {}
            }
            (res, extra)
        });
        Done {
            res: Arc::new(res),
            extra: Arc::new(extra),
            seen,
        }
    }

    fn shown(&self, current: bool) -> Computed {
        Computed {
            res: self.res.clone(),
            extra: self.extra.clone(),
            current,
        }
    }
}

/// The results of a view as they are drawn, and what is drawn from them.
pub struct Computed {
    pub res: Arc<Results>,
    pub extra: Arc<Extra>,
    /// false: these are the results the view had until the clock showed another second or
    /// day, shown while it is computed again (nothing is copied or exported from them)
    pub current: bool,
}

/// The results of a view, what they were computed from, and what the computing read of the
/// clock.
struct Ran {
    of: RunOf,
    load: Load<Done>,
    /// what was computed before for the same view, while it is computed again because the
    /// clock shows another second or day: shown meanwhile, as it was shown until then
    before: Option<Done>,
}

/// What the properties a base offers were computed from: the index (its stamp) and the names
/// of the base's formulas.
type PropsOf = (u64, Vec<String>);

/// What a shown base computed, kept until what it was computed from changes: the results of
/// its view by the index (`Index::stamp`), the base, the view, the note it is shown in, the
/// search, and the second or day it is where the view reads the clock (as the frontend of the
/// terminal does, `clock::Seen`); the properties its menus offer by the index and the names
/// of its formulas.
#[derive(Default)]
pub struct Kept {
    results: Option<Ran>,
    props: Option<(PropsOf, Load<Arc<Vec<String>>>)>,
    /// the height the base took below its toolbar when last drawn with its results: the room
    /// it keeps while they are computed (R5, R6)
    pub room: Option<f32>,
    /// what the user is doing in the table, kept while its results are computed
    pub live: Live,
    /// the heights of the groups of a table view as last drawn
    pub heights: Heights,
    /// who this base is to the keys that wait for it (`Waiting`): set for a base in a tab of
    /// its own (none embedded, where nothing waits)
    pub owner: Option<egui::Id>,
}

/// What the user is doing in a table, which goes on while its results are computed (they
/// are computed again after each edit of a cell, on a thread in a large vault): the editor of
/// a cell stays where it was, with the focus. What is typed meanwhile waits in `Waiting`.
#[derive(Default)]
pub struct Live {
    /// the editor of a cell as last drawn: its id and where it was
    pub editor: Option<(egui::Id, egui::Rect)>,
}

/// The keyboard input of the base table that has the keys of the main window, while it
/// cannot take it: its results are being computed, or what the last frame did to it (an
/// edit, an undo) is still to be computed. One queue, in the order the keys came, of the one
/// base it is for; every key and command the base acts on (`held`: its keys, text and what
/// an input method gives, copy, cut, paste, undo and redo, also as menu commands) passes
/// through it then, so none overtakes another. The keys come out of the raw input of a frame
/// before egui reads it, and go back the same way, one a frame once the base can take them
/// (`hook`): egui and the table handle a key that waited as one that comes now (Escape and Tab
/// move the focus), and what a key did is computed before the next comes.
///
/// Each decision is taken in the frame it acts in, from that frame's state:
/// - a key is given only in a frame that starts with its base in front (`hook`'s `front`: the
///   active tab of the focused pane, after all the last frame did) and nothing but its cell
///   editor with the focus, and whose own input holds nothing that may take the keys elsewhere
///   (a press of the pointer, a key the base does not act on: the app's shortcuts); else the
///   queue is dropped (its base is not in front) or waits (the frame is not quiet);
/// - the base takes its keys after its toolbar is drawn (`sort_keys`): a field of the toolbar
///   that took the focus in this frame has the keys of this frame;
/// - a key given counts as still in the queue until the frame it was given in has handled it:
///   what comes after it in that frame (a menu command) waits behind it, and a paste waits on a
///   copy or cut given in that frame as on one in the queue.
///
/// eframe gives the raw input of the main window only (`raw_input_hook`): in a window of its
/// own, keys for a base that computes are dropped.
#[derive(Clone, Default)]
struct Waiting {
    /// the base that had the keys when last drawn: who it is, its cell editor, and whether its
    /// input waits
    has: Option<Has>,
    /// the base the queue is for
    owner: Option<egui::Id>,
    queue: std::collections::VecDeque<egui::Event>,
    /// the keys of this frame that were given from the queue (they come first): still ahead
    /// of what comes after them until this frame has handled them
    given: Vec<egui::Event>,
    /// the app's shortcuts, which act at once (`hook`'s `at_once`)
    at_once: Vec<egui::KeyboardShortcut>,
    /// by pointer button: its last press was dropped (`hook`), so its release is too
    pressed_away: [bool; egui::NUM_POINTER_BUTTONS],
}

#[derive(Clone, Copy)]
struct Has {
    owner: egui::Id,
    editor: Option<egui::Id>,
    /// where its results (or the editor held while they are computed) were drawn, in sight
    results: egui::Rect,
    waits: bool,
}

fn waiting_id() -> egui::Id {
    egui::Id::unique("bases::work::Waiting")
}

/// Who the base of the tab `rel` is to the keys that wait for it.
pub fn owner_of(rel: &std::path::Path) -> egui::Id {
    egui::Id::unique(("base-keys", rel))
}

/// Whether `e` waits in `Waiting` while the base has the keys: every event of the keyboard
/// (keys, text, what an input method gives, copy, cut, paste), so whatever the table or a text
/// field understands waits by construction, but the app's shortcuts (`at_once`: the palette,
/// closing a tab, Ctrl+Tab, back and forward, the custom ones…), which act at once.
fn held(e: &egui::Event, at_once: &[egui::KeyboardShortcut]) -> bool {
    use egui::Event;
    match e {
        Event::Text(_) | Event::Ime(_) | Event::Copy | Event::Cut | Event::Paste(_) => true,
        Event::Key { key, modifiers, .. } => !at_once
            .iter()
            .any(|s| s.logical_key == *key && modifiers.matches_logically(s.modifiers)),
        _ => false,
    }
}

/// Whether the raw input of a frame may give the keys to something else than the base that
/// had them: a press of the pointer (a field, another pane, a tab), an app's shortcut, the
/// window losing the focus. No key is given in such a frame.
fn stirs(e: &egui::Event, at_once: &[egui::KeyboardShortcut]) -> bool {
    match e {
        egui::Event::PointerButton { pressed: true, .. } => true,
        egui::Event::Key { pressed: true, .. } => !held(e, at_once),
        egui::Event::WindowFocused(false) => true,
        _ => false,
    }
}

/// `e` waits at the end of `queue`; a paste behind a copy or cut that waits, or that was given
/// in this frame (`given`), is dropped (it carries what the clipboard had before that copy:
/// it would write that into a note).
fn wait(
    queue: &mut std::collections::VecDeque<egui::Event>,
    given: &[egui::Event],
    e: egui::Event,
) {
    use egui::Event;
    let copied = || {
        queue
            .iter()
            .chain(given)
            .any(|q| matches!(q, Event::Copy | Event::Cut))
    };
    if !(matches!(e, Event::Paste(_)) && copied()) {
        queue.push_back(e);
    }
}

/// Before egui reads the raw input of a frame of the main window (`eframe::App::raw_input_hook`).
/// `front`: the base in front with the keys as the app stands now (the active tab of the
/// focused pane, `owner_of`), after all the frame before did. The queue is dropped where its
/// base is not that one, or something else than its cell editor has the focus; else the keys
/// the base acts on wait behind it where it waits or something does; where it can take them
/// and this frame's input is quiet (`stirs`), the first that waited is given (with its
/// releases). While keys wait (in the queue, or one given in this frame), presses of the
/// pointer on the results of the base (or on the editor held there) are dropped, as they are
/// on results that are computed: they would act before the keys that came before them.
/// `at_once`: the app's shortcuts, which do not wait (`held`).
pub fn hook(
    ctx: &egui::Context,
    raw: &mut egui::RawInput,
    front: Option<egui::Id>,
    at_once: Vec<egui::KeyboardShortcut>,
) {
    let mut w: Waiting = ctx.data_mut(|d| d.get_temp(waiting_id()).unwrap_or_default());
    w.given.clear();
    w.at_once = at_once;
    let focus = ctx.memory(|m| m.focused());
    let has = w
        .has
        .take()
        .filter(|h| Some(h.owner) == front && focus.is_none_or(|f| Some(f) == h.editor));
    if has.map(|h| h.owner) != w.owner {
        w.queue.clear();
        w.owner = has.map(|h| h.owner);
    }
    // (a press dropped drops its release, wherever and whenever it comes; the release of a
    // press given is given: egui would hold on to a drag, a resize)
    let drop_presses = has.filter(|_| !w.queue.is_empty()).map(|h| h.results);
    raw.events.retain(|e| match e {
        egui::Event::PointerButton {
            pos,
            button,
            pressed,
            ..
        } => {
            let away = &mut w.pressed_away[*button as usize];
            if *pressed {
                *away = drop_presses.is_some_and(|r| r.contains(*pos));
                !*away
            } else {
                !std::mem::take(away)
            }
        }
        _ => true,
    });
    if let Some(h) = has {
        // (a press of the pointer may give the focus to a field of the toolbar in this frame:
        // what is typed with it is left for the frame to give, `sort_keys`)
        let quiet = !raw.events.iter().any(|e| stirs(e, &w.at_once));
        if quiet && (h.waits || !w.queue.is_empty()) {
            let at_once = &w.at_once;
            let (keys, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut raw.events)
                .into_iter()
                .partition(|e| held(e, at_once));
            raw.events = rest;
            for e in keys {
                wait(&mut w.queue, &[], e);
            }
        }
        if quiet
            && !h.waits
            && let Some(first) = w.queue.pop_front()
        {
            w.given.push(first);
            while let Some(egui::Event::Key { pressed: false, .. }) = w.queue.front() {
                w.given.extend(w.queue.pop_front());
            }
            // (given before what came in this frame, which waited behind them above)
            let rest = std::mem::take(&mut raw.events);
            raw.events = w.given.iter().cloned().chain(rest).collect();
        }
        if !w.queue.is_empty() {
            ctx.request_repaint();
        }
    }
    ctx.data_mut(|d| d.insert_temp(waiting_id(), w));
}

/// The base `owner` is drawn with the keys, after its toolbar and before it handles any
/// (`pending`: its results are not current). The keys of this frame it acts on wait at the
/// end of its queue where it is pending or keys wait or were given in this frame (a menu
/// command, the macOS menu's shortcuts come after the raw input; a key typed with a press of
/// the pointer); where it is pending, those given from the queue go back to its front, in
/// order (given in a frame whose change was not known before). Keys given for another base
/// are dropped. In a window of its own, where nothing is given back, they are dropped while
/// it is pending.
pub fn sort_keys(ui: &mut egui::Ui, owner: egui::Id, pending: bool) {
    let ctx = ui.ctx().clone();
    let mut w: Waiting = ctx.data_mut(|d| d.get_temp(waiting_id()).unwrap_or_default());
    let at_once = std::mem::take(&mut w.at_once);
    if ctx.viewport_id() != egui::ViewportId::ROOT {
        if pending {
            ui.input_mut(|i| i.events.retain(|e| !held(e, &at_once)));
        }
        return;
    }
    let mut given = std::mem::take(&mut w.given);
    let keys: Vec<egui::Event> = ui.input_mut(|i| {
        let (keys, rest) = std::mem::take(&mut i.events)
            .into_iter()
            .partition(|e| held(e, &at_once));
        i.events = rest;
        keys
    });
    // (the keys given come first, as the hook put them)
    let mut keys = keys.into_iter();
    let from_queue: Vec<egui::Event> = keys.by_ref().take(given.len()).collect();
    given.truncate(from_queue.len());
    if w.owner != Some(owner) {
        // (given for another base: not for this one)
        w.queue.clear();
        w.owner = Some(owner);
        given.clear();
    } else if pending {
        for e in from_queue.into_iter().rev() {
            w.queue.push_front(e);
        }
        given.clear();
    } else {
        ui.input_mut(|i| i.events.extend(from_queue));
    }
    let rest: Vec<egui::Event> = keys.collect();
    if !pending && w.queue.is_empty() && given.is_empty() {
        ui.input_mut(|i| i.events.extend(rest));
    } else {
        for e in rest {
            wait(&mut w.queue, &given, e);
        }
    }
    if !w.queue.is_empty() {
        ctx.request_repaint();
    }
    w.given = given;
    w.at_once = at_once;
    ctx.data_mut(|d| d.insert_temp(waiting_id(), w));
}

/// The keys that wait are dropped: what they were for changed (another view, the base
/// changed in its toolbar).
pub fn drop_keys(ctx: &egui::Context) {
    ctx.data_mut(|d| {
        let w = d.get_temp_mut_or_default::<Waiting>(waiting_id());
        w.queue.clear();
    });
}

/// The base `owner` had the keys in this frame, with `editor` its open cell editor and
/// `results` where its results (or that editor) were drawn: where `waits`, the keys it acts
/// on wait from the next frame on; else what waited is given to it (`hook`), if it is still
/// in front then. (The main window only.)
pub fn has_keys(
    ctx: &egui::Context,
    owner: egui::Id,
    editor: Option<egui::Id>,
    results: egui::Rect,
    waits: bool,
) {
    if ctx.viewport_id() == egui::ViewportId::ROOT {
        ctx.data_mut(|d| {
            d.get_temp_mut_or_default::<Waiting>(waiting_id()).has = Some(Has {
                owner,
                editor,
                results,
                waits,
            })
        });
    }
}

/// Whether the results of a base over `ix` are computed on a thread: only then is anything of
/// it ever pending, and do keys wait after a frame that changed something.
pub fn computed_on_a_thread(ix: &Index) -> bool {
    on_a_thread(ix.rows.len())
}

/// The heights the groups of a table view took when last drawn, for these results at this
/// width: a group out of sight takes its height and is not built (where it is known, and
/// the group is as it was then: open or folded).
#[derive(Default)]
pub struct Heights {
    of: Option<(Arc<Results>, f32)>,
    /// by group: whether it was open, and its height
    each: Vec<Option<(bool, f32)>>,
}

impl Heights {
    /// The heights for `res` at `width`: forgotten where they were of others.
    pub fn of(&mut self, res: &Arc<Results>, width: f32) -> &mut Vec<Option<(bool, f32)>> {
        if !self
            .of
            .as_ref()
            .is_some_and(|(r, w)| Arc::ptr_eq(r, res) && *w == width)
        {
            self.of = Some((res.clone(), width));
            self.each = vec![None; res.groups.len()];
        }
        &mut self.each
    }
}

impl Kept {
    /// The results of view `vi`, or None while they are computed. A view that read the clock
    /// is computed again as soon as the clock shows another second or day than it read
    /// (`Seen::stale`; no wait), its results until then shown meanwhile as not current.
    pub fn results(
        &mut self,
        ctx: &egui::Context,
        base: &Base,
        vi: usize,
        ix: &Arc<Index>,
        this: Option<usize>,
        search: &str,
    ) -> Option<Computed> {
        let failed = || {
            let res = Results {
                cols: vec![],
                groups: vec![],
                total: 0,
                errors: vec![crate::i18n::tr("This view could not be computed.").to_string()],
            };
            Done {
                res: Arc::new(res),
                extra: Default::default(),
                seen: Seen::default(),
            }
        };
        let mut before = None;
        if let Some(ran) = &mut self.results
            && ran.of.is(ix, base, vi, this, search)
        {
            match ran.load.poll(failed) {
                Some(done) if done.seen.stale() => before = Some(done.clone()),
                Some(done) => return Some(done.shown(true)),
                None => return ran.before.as_ref().map(|d| d.shown(false)),
            }
        }
        let load = if on_a_thread(ix.rows.len()) {
            // (counted here: what the thread counts is its own)
            #[cfg(test)]
            notes_core::test_hooks::bump(&notes_core::test_hooks::BASE_RUNS);
            let (base, ix, search) = (base.clone(), ix.clone(), search.to_string());
            Load::start(ctx, move || Done::compute(&base, vi, &ix, this, &search))
        } else {
            Load::Ready(Done::compute(base, vi, ix, this, search))
        };
        let ran = self.results.insert(Ran {
            of: RunOf::new(ix, base, vi, this, search),
            load,
            before,
        });
        match ran.load.poll(failed) {
            Some(done) => Some(done.shown(true)),
            None => ran.before.as_ref().map(|d| d.shown(false)),
        }
    }

    /// The properties the menus offer (`known_props`), or None while they are computed.
    pub fn props(
        &mut self,
        ctx: &egui::Context,
        base: &Base,
        ix: &Arc<Index>,
    ) -> Option<Arc<Vec<String>>> {
        let fresh = |(stamp, names): &PropsOf| {
            *stamp == ix.stamp()
                && names.len() == base.formula_src.len()
                && names
                    .iter()
                    .zip(&base.formula_src)
                    .all(|(a, (b, _))| a == b)
        };
        if !self.props.as_ref().is_some_and(|(of, _)| fresh(of)) {
            let of = (
                ix.stamp(),
                base.formula_src.iter().map(|(k, _)| k.clone()).collect(),
            );
            let load = if on_a_thread(ix.rows.len()) {
                // (counted here: what the thread counts is its own)
                #[cfg(test)]
                notes_core::test_hooks::bump(&notes_core::test_hooks::VAULT_SCANS);
                let (base, ix) = (base.clone(), ix.clone());
                Load::start(ctx, move || Arc::new(known_props(&base, &ix)))
            } else {
                Load::Ready(Arc::new(known_props(base, ix)))
            };
            self.props = Some((of, load));
        }
        let (_, load) = self.props.as_mut()?;
        load.poll(|| Arc::new(vec![])).cloned()
    }
}

/// A view that reads the clock, computed again on a thread for another day, shows what it
/// showed until then as not current (nothing is copied or exported from it), and then what
/// was computed, as current.
#[test]
fn a_view_of_the_clock_computed_again_is_not_current_meanwhile() {
    let _thread = thread_from(0);
    let clock = |at: Option<&str>| {
        notes_core::clock::TEST_NOW.with(|n| *n.borrow_mut() = at.map(|a| a.parse().unwrap()))
    };
    let (_vault, app) =
        crate::extras::review_tests::Vault::open("work-clock", &[("Note.md", b"a note")]);
    let ix = app.core.vault.base_index();
    let base = Base::parse(
        "formulas:\n  year: \"today().year\"\nviews:\n  - type: table\n    name: Y\n    order: [formula.year]\n",
    );
    let ctx = egui::Context::default();
    let mut kept = Kept::default();
    let year = |c: &Computed| super::table::fmt_value(&c.res.groups[0].rows[0].cells[0], &ix);
    clock(Some("2025-06-01T12:00:00+00:00[UTC]"));
    let results = |kept: &mut Kept| kept.results(&ctx, &base, 0, &ix, None, "");
    let gate = crate::loads::hold();
    assert!(results(&mut kept).is_none(), "computed on a thread");
    gate.release();
    crate::loads::settle();
    let now = results(&mut kept).unwrap();
    assert!(now.current && year(&now) == "2025");
    clock(Some("2026-06-01T12:00:00+00:00[UTC]"));
    let gate = crate::loads::hold();
    let meanwhile = results(&mut kept).unwrap();
    assert!(!meanwhile.current && year(&meanwhile) == "2025");
    gate.release();
    crate::loads::settle();
    let now = results(&mut kept).unwrap();
    assert!(now.current && year(&now) == "2026");
    clock(None);
}

/// A paste that comes after the raw input (the macOS menu's, which reads the clipboard when
/// it is chosen) in the frame a copy that waited is given is dropped: the copy is still ahead
/// of it, and the paste carries what the clipboard had before it.
#[test]
fn a_paste_in_the_frame_a_copy_is_given_is_dropped() {
    use egui::{Event, Key, Modifiers};
    let ctx = egui::Context::default();
    let owner = owner_of(std::path::Path::new("S.base"));
    let down = Event::Key {
        key: Key::ArrowDown,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    };
    ctx.data_mut(|d| {
        let w = d.get_temp_mut_or_default::<Waiting>(waiting_id());
        w.owner = Some(owner);
        w.queue = [Event::Copy, down.clone()].into();
    });
    has_keys(&ctx, owner, None, egui::Rect::NOTHING, false);
    let mut raw = egui::RawInput::default();
    hook(&ctx, &mut raw, Some(owner), vec![]);
    assert!(matches!(raw.events[..], [Event::Copy]));
    let mut taken = vec![];
    ctx.run_ui(raw, |ui| {
        // (as the menu's paste does, after the raw input)
        ui.input_mut(|i| i.events.push(Event::Paste("from before".into())));
        sort_keys(ui, owner, false);
        taken = ui.input(|i| i.events.iter().filter(|e| held(e, &[])).cloned().collect());
    })
    .textures_delta
    .clear();
    assert!(matches!(taken[..], [Event::Copy]), "{taken:?}");
    let queue = ctx.data_mut(|d| d.get_temp::<Waiting>(waiting_id()).unwrap().queue);
    assert_eq!(Vec::from(queue), vec![down]);
}
