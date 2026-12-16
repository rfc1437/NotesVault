//! The local time of an operation.

#[cfg(any(test, feature = "test-hooks"))]
thread_local!(pub static TEST_NOW: std::cell::RefCell<Option<jiff::Zoned>> = const { std::cell::RefCell::new(None) });

/// The local time of one operation. Read it once per operation, so its date and time agree;
/// the zone offset is the one in force at that instant (never a cached one).
pub fn now() -> jiff::Zoned {
    #[cfg(any(test, feature = "test-hooks"))]
    if let Some(z) = TEST_NOW.with(|n| n.borrow().clone()) {
        return z;
    }
    jiff::Zoned::now()
}

/// (YYYY-MM-DD, HH:MM) of one local "now".
pub fn date_time() -> (String, String) {
    let z = now();
    (
        z.strftime("%Y-%m-%d").to_string(),
        z.strftime("%H:%M").to_string(),
    )
}

/// The second it is now, counted from 1970 (the name of a snapshot).
pub fn unix_now() -> i64 {
    #[cfg(any(test, feature = "test-hooks"))]
    if let Some(second) = crate::test_hooks::SNAP_SECOND.get() {
        return second;
    }
    std::time::SystemTime::now()
        .duration_since(std::time::SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// How finely a computation read the clock: not at all, the day it is (`today()`), or the
/// time (`now()`, `relative()`). The time is looked at by the second: what is made of it
/// holds for the second it was made in. Finer than that (`now().millisecond`, a format
/// with fractions of a second) is shown as it was when the second began to be shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Reads {
    #[default]
    None,
    Day,
    Second,
}

thread_local!(static READ: std::cell::Cell<Reads> = const { std::cell::Cell::new(Reads::None) });

// How long a computation takes, as `seen` counts it in a test: none says no time at all, and
// a test makes one slow by saying how long.
#[cfg(any(test, feature = "test-hooks"))]
thread_local!(pub static TEST_COST: std::cell::Cell<Option<std::time::Duration>> = const { std::cell::Cell::new(None) });

/// What is computed just now depends on the clock this finely (`seen` collects it).
pub fn read(r: Reads) {
    READ.with(|c| c.set(c.get().max(r)));
}

/// A computation that took less than this is made again as soon as what it read of the
/// clock is another one; one that took longer waits as long again as it took before it is
/// made again (`Seen::due`): the app does not spend more than half its time on it.
pub const CHEAP: std::time::Duration = std::time::Duration::from_millis(50);

/// What a computation read of the clock, and the day or second it was then: what was made
/// of it holds until the clock shows another one (`stale`). What read no clock holds for
/// ever, and asking it reads no clock either. With it, when the computation ended and how
/// long it took (`due`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Seen {
    pub reads: Reads,
    at: Option<jiff::civil::DateTime>,
    rest_until: Option<std::time::Instant>,
}

fn stamp(reads: Reads, z: &jiff::Zoned) -> Option<jiff::civil::DateTime> {
    match reads {
        Reads::None => None,
        Reads::Day => Some(z.date().to_datetime(jiff::civil::Time::midnight())),
        Reads::Second => Some(
            z.datetime()
                .with()
                .subsec_nanosecond(0)
                .build()
                .unwrap_or(z.datetime()),
        ),
    }
}

/// `f`, and what it read of the clock (also for a computation this one is part of). The
/// day or second is the one before `f` ran: what changed while it ran is stale at once.
pub fn seen<T>(f: impl FnOnce() -> T) -> (T, Seen) {
    let before = now();
    let started = std::time::Instant::now();
    let outer = READ.with(|c| c.replace(Reads::None));
    let out = f();
    let reads = READ.with(|c| c.replace(outer.max(c.get())));
    let ended = std::time::Instant::now();
    #[cfg(not(any(test, feature = "test-hooks")))]
    let cost = ended - started;
    // In a test the cost is what the test says, and nothing where it says nothing: never the
    // time measured, which is another one on a machine that is busy (a test that runs beside
    // others took longer than `CHEAP` now and then, and what it showed was not made again).
    #[cfg(any(test, feature = "test-hooks"))]
    let cost = {
        let _ = started;
        TEST_COST.get().unwrap_or_default()
    };
    let rest_until = (reads != Reads::None && cost >= CHEAP).then(|| ended + cost);
    (
        out,
        Seen {
            reads,
            at: stamp(reads, &before),
            rest_until,
        },
    )
}

impl Seen {
    /// The clock shows another day (or second) than the one this was made in.
    pub fn stale(&self) -> bool {
        self.reads != Reads::None && stamp(self.reads, &now()) != self.at
    }

    /// It is to be made again now: it is stale, and what took long to make has rested as long
    /// as it took (`CHEAP`). Until then what was made is shown.
    pub fn due(&self) -> bool {
        self.stale()
            && self
                .rest_until
                .is_none_or(|t| std::time::Instant::now() >= t)
    }

    /// How long until it may be due: at once where it is already stale (the second or the
    /// day went by since it was made), else the next second; for a day the next midnight,
    /// and no longer than an hour (a clock that was set, a machine that slept); and not
    /// before what took long rested (`due`). None for what read no clock: nothing is to be
    /// looked at again.
    pub fn due_in(&self) -> Option<std::time::Duration> {
        use std::time::Duration;
        let z = now();
        let to_boundary = match self.reads {
            Reads::None => return None,
            _ if self.stale() => Duration::ZERO,
            Reads::Second => Duration::from_secs(1)
                .saturating_sub(Duration::from_nanos(z.subsec_nanosecond().max(0) as u64)),
            Reads::Day => {
                let hour = Duration::from_secs(3600);
                let midnight = z
                    .date()
                    .tomorrow()
                    .ok()
                    .and_then(|d| d.to_zoned(z.time_zone().clone()).ok())
                    .and_then(|m| Duration::try_from(m.duration_since(&z)).ok());
                midnight.map_or(hour, |m| m.min(hour))
            }
        };
        let rest = self.rest_until.map_or(Duration::ZERO, |t| {
            t.saturating_duration_since(std::time::Instant::now())
        });
        Some(to_boundary.max(rest))
    }
}
