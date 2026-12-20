//! Work on a file that a view waits for, done on a thread of its own (PERFPLAN.md, R1): a
//! frame never reads a file. The view shows that it is loading until the result is there,
//! in the room it will have (R5); the caller keeps the result, and drops it when the file
//! changes (`files::forget`), never on a timer.
use eframe::egui;
use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex, Once, Weak};

/// How many threads read and convert files for the views: a note that embeds many files,
/// or a quick walk through a folder of them, queues its reads instead of starting a thread
/// for each.
const THREADS: usize = 3;

/// What a view waits for: being made on a thread of the pool, or made.
pub enum Load<T> {
    Pending(Arc<Slot<T>>),
    Ready(T),
}

/// Where a load's result is put by its thread.
pub struct Slot<T> {
    state: Mutex<State<T>>,
    changed: Condvar,
    /// the window was told the job ended (`settle` waits for this, not for the result alone:
    /// the frame it asks for comes after)
    #[cfg(test)]
    told: std::sync::atomic::AtomicBool,
}

enum State<T> {
    Waiting,
    Done(T),
    /// its work ended without a result (it panicked)
    Failed,
    /// its result was taken by the view (`poll`): no longer waited for
    Taken,
}

type Job = Box<dyn FnOnce() + Send>;

/// The jobs waiting for a thread, first come first served.
struct Pool {
    jobs: Mutex<VecDeque<Job>>,
    ready: Condvar,
}

static POOL: Pool = Pool {
    jobs: Mutex::new(VecDeque::new()),
    ready: Condvar::new(),
};
static THREADS_STARTED: Once = Once::new();

/// Queue `job` for the next thread of the pool (started with the first job).
fn queue(job: Job) {
    THREADS_STARTED.call_once(|| {
        for _ in 0..THREADS {
            std::thread::spawn(|| {
                loop {
                    let job = {
                        let mut jobs = POOL.jobs.lock().unwrap_or_else(|e| e.into_inner());
                        loop {
                            match jobs.pop_front() {
                                Some(job) => break job,
                                None => {
                                    jobs = POOL.ready.wait(jobs).unwrap_or_else(|e| e.into_inner())
                                }
                            }
                        }
                    };
                    // (a parser that panics ends its job, not the thread: `Told` says so)
                    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(job));
                }
            });
        }
    });
    POOL.jobs
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push_back(job);
    POOL.ready.notify_one();
}

/// Tells the window that a job ended, whichever way: where it put no result (it panicked),
/// its load is marked failed, and the view shows an error instead of loading for ever.
struct Told<T> {
    slot: Weak<Slot<T>>,
    ctx: egui::Context,
}

impl<T> Drop for Told<T> {
    fn drop(&mut self) {
        let slot = self.slot.upgrade();
        if let Some(slot) = &slot {
            let mut state = slot.state.lock().unwrap_or_else(|e| e.into_inner());
            if matches!(*state, State::Waiting) {
                *state = State::Failed;
            }
        }
        self.ctx.request_repaint();
        if let Some(slot) = slot {
            let _state = slot.state.lock().unwrap_or_else(|e| e.into_inner());
            #[cfg(test)]
            slot.told.store(true, std::sync::atomic::Ordering::SeqCst);
            slot.changed.notify_all();
        }
    }
}

#[cfg(test)]
thread_local! {
    /// what `settle` waits for: the loads this test's thread started
    static STARTED: std::cell::RefCell<Vec<Box<dyn Fn()>>> =
        const { std::cell::RefCell::new(Vec::new()) };
    /// the loads started from now on wait for this to open (`hold`)
    static HOLD: std::cell::RefCell<Option<Lock>> =
        const { std::cell::RefCell::new(None) };
}

impl<T: Send + 'static> Load<T> {
    /// Queue `work` for a thread of the pool; the window is drawn again once it is done. It
    /// works with the limits of the settings this thread has now (they are kept per thread:
    /// `notes_core::content::limits`) and with the app's language: one for the process, read
    /// as it is when the work runs (only a test has a language of its own per thread, which
    /// its loads take along, as they take the time of its clock). A load that is let go of before its turn comes is not worked
    /// at.
    pub fn start(ctx: &egui::Context, work: impl FnOnce() -> T + Send + 'static) -> Self {
        let slot = Arc::new(Slot {
            state: Mutex::new(State::Waiting),
            changed: Condvar::new(),
            #[cfg(test)]
            told: std::sync::atomic::AtomicBool::new(false),
        });
        let weak = Arc::downgrade(&slot);
        let ctx = ctx.clone();
        let limits = notes_core::content::limits();
        // (a worker never writes the language of the process: a load queued before a switch
        // would put the old one back)
        #[cfg(test)]
        let lang = notes_core::i18n::lang();
        // (and the time of the test's clock, where it holds one)
        #[cfg(test)]
        let now = notes_core::clock::TEST_NOW.with(|n| n.borrow().clone());
        #[cfg(test)]
        let hold = HOLD.with(|h| h.borrow().clone());
        queue(Box::new(move || {
            #[cfg(test)]
            if let Some(hold) = hold {
                let (open, opened) = &*hold;
                let mut open = open.lock().unwrap();
                while !*open {
                    open = opened.wait(open).unwrap();
                }
            }
            if weak.strong_count() == 0 {
                return; // (the view was let go of: no one waits for it)
            }
            let told = Told {
                slot: weak.clone(),
                ctx,
            };
            #[cfg(test)]
            {
                notes_core::i18n::set_lang(lang);
                notes_core::clock::TEST_NOW.with(|n| *n.borrow_mut() = now);
            }
            notes_core::content::set_limits(limits);
            let done = work();
            if let Some(slot) = weak.upgrade() {
                *slot.state.lock().unwrap_or_else(|e| e.into_inner()) = State::Done(done);
            }
            drop(told);
        }));
        #[cfg(test)]
        {
            let waited = Arc::downgrade(&slot);
            STARTED.with(|s| {
                s.borrow_mut().push(Box::new(move || {
                    if let Some(slot) = waited.upgrade() {
                        let mut state = slot.state.lock().unwrap();
                        while !slot.told.load(std::sync::atomic::Ordering::SeqCst) {
                            state = slot.changed.wait(state).unwrap();
                        }
                    }
                }))
            });
        }
        Load::Pending(slot)
    }

    /// The result, once it is there. `failed`: what stands for it where its work ended
    /// without one (it panicked).
    pub fn poll(&mut self, failed: impl FnOnce() -> T) -> Option<&mut T> {
        if let Load::Pending(slot) = self {
            let taken = {
                let mut state = slot.state.lock().unwrap_or_else(|e| e.into_inner());
                match std::mem::replace(&mut *state, State::Taken) {
                    State::Done(done) => Some(done),
                    State::Failed => Some(failed()),
                    // (`Taken` only after `Ready`, which does not poll the slot)
                    waiting @ (State::Waiting | State::Taken) => {
                        *state = waiting;
                        None
                    }
                }
            };
            *self = Load::Ready(taken?);
        }
        match self {
            Load::Ready(done) => Some(done),
            Load::Pending(_) => None,
        }
    }
}

/// Wait until every load this test started is done: the next frame finds them made. Tests
/// wait for this, not for a time.
#[cfg(test)]
pub fn settle() {
    for wait in STARTED.with(|s| std::mem::take(&mut *s.borrow_mut())) {
        wait();
    }
}

/// Hold the loads this test starts from now on until `Gate::release`: what is drawn while
/// they are pending is then certain, not a race with their threads.
#[cfg(test)]
pub fn hold() -> Gate {
    let gate = Arc::new((Mutex::new(false), Condvar::new()));
    HOLD.with(|h| *h.borrow_mut() = Some(gate.clone()));
    Gate(gate)
}

/// See `hold`. Let go of, it releases what it held.
#[cfg(test)]
pub struct Gate(Lock);

/// a gate's state, open or shut, and how a waiting load hears it open
#[cfg(test)]
type Lock = Arc<(Mutex<bool>, Condvar)>;

#[cfg(test)]
impl Gate {
    pub fn release(self) {}
}

#[cfg(test)]
impl Drop for Gate {
    fn drop(&mut self) {
        HOLD.with(|h| h.borrow_mut().take());
        *self.0.0.lock().unwrap() = true;
        self.0.1.notify_all();
    }
}

/// What a view shows while its file is loaded: that it is loading, in a box `height` high
/// (the room it will take, where that is known; R5).
pub fn loading(ui: &mut egui::Ui, height: f32, p: &crate::md::Pal) {
    waiting(ui, height, crate::i18n::tr("Loading…"), p);
}

thread_local! {
    /// How many times something was drawn waiting for what it is to show (`waiting`, a
    /// picture or a PDF not there yet): what drew it tells whether anything of it waits.
    static WAITS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// Something drawn waits for what it is to show (`WAITS`).
pub fn wait() {
    WAITS.set(WAITS.get() + 1);
}

/// See `WAITS`.
pub fn waits() -> u64 {
    WAITS.get()
}

/// What a view shows while what it shows is made on a thread: `says` so, in a box `height`
/// high (the room it will take, where that is known; R5).
pub fn waiting(ui: &mut egui::Ui, height: f32, says: &str, p: &crate::md::Pal) {
    wait();
    let (rect, _) = ui.allocate_exact_size(
        egui::Vec2::new(ui.available_width(), height),
        egui::Sense::hover(),
    );
    ui.painter().text(
        rect.left_top() + egui::Vec2::new(0.0, 2.0),
        egui::Align2::LEFT_TOP,
        says,
        egui::FontId::proportional(13.0),
        p.muted,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A load is pending until its work is done, then ready; one whose work panicked stands
    /// for what the caller says (and does not stay loading); one let go of before its turn is
    /// not worked at.
    #[test]
    fn a_load_is_ready_once_its_work_is_done() {
        let ctx = egui::Context::default();
        let gate = hold();
        let mut load = Load::start(&ctx, || 7);
        let ran = Arc::new(Mutex::new(false));
        let dropped = {
            let ran = ran.clone();
            Load::start(&ctx, move || *ran.lock().unwrap() = true)
        };
        assert!(load.poll(|| 0).is_none(), "not done yet");
        drop(dropped);
        gate.release();
        settle();
        assert_eq!(load.poll(|| 0).copied(), Some(7));
        let mut broken: Load<i32> = Load::start(&ctx, || panic!("no result"));
        settle();
        assert_eq!(broken.poll(|| -1).copied(), Some(-1));
        let mut after = Load::start(&ctx, || 1);
        settle();
        assert_eq!(after.poll(|| 0).copied(), Some(1));
        assert!(!*ran.lock().unwrap(), "a load let go of is not worked at");
    }
}
