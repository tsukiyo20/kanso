//! Time helpers shared by the crates.

use std::time::{SystemTime, UNIX_EPOCH};

/// The current time in Unix milliseconds, clamped to zero before 1970.
pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| {
            i64::try_from(duration.as_millis()).unwrap_or(i64::MAX)
        })
}
