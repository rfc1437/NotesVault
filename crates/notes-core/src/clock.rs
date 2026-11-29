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
    (z.strftime("%Y-%m-%d").to_string(), z.strftime("%H:%M").to_string())
}

/// The second it is now, counted from 1970 (the name of a snapshot).
pub fn unix_now() -> i64 {
    #[cfg(any(test, feature = "test-hooks"))]
    if let Some(second) = crate::test_hooks::SNAP_SECOND.get() { return second; }
    std::time::SystemTime::now().duration_since(std::time::SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}
