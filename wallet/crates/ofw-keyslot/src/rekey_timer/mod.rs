//! Monthly automatic re-key decision logic (design 21, decision 5).

#[cfg(test)]
mod tests;

/// Number of days between automatic monthly re-keys.
pub const REKEY_DAYS: u32 = 30;

/// Number of seconds in one UTC day.
pub const SECONDS_PER_DAY: i64 = 86_400;

/// Number of seconds in one monthly re-key period (30 days).
pub const REKEY_SECONDS: i64 = (REKEY_DAYS as i64) * SECONDS_PER_DAY;

/// Timer record stored inside the sealed state for monthly re-key checks.
///
/// Clock values are Unix seconds and `confirmed_day` counts UTC days since 1970-01-01.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RekeyClock {
    /// Device clock recorded when the last re-key ran.
    pub rekey_clock: i64,
    /// Highest device clock observed on any sealed state write since the last re-key.
    pub latest_clock: i64,
    /// Confirmed calendar day recorded at the last re-key, when known.
    pub confirmed_day: Option<u32>,
}

impl RekeyClock {
    /// Builds a fresh record at a re-key, resetting both clocks to `now`.
    ///
    /// This constructor always records a confirmed day, because design 21's confirmed date always
    /// exists.
    pub const fn at_rekey(now: i64, confirmed_day: u32) -> Self {
        Self {
            rekey_clock: now,
            latest_clock: now,
            confirmed_day: Some(confirmed_day),
        }
    }

    /// Raises `latest_clock` to `now` when `now` is later, called on every other state write.
    pub fn observe(&mut self, now: i64) {
        if now > self.latest_clock {
            self.latest_clock = now;
        }
    }

    /// Reports whether an automatic monthly re-key is due at `(now, confirmed_day)`.
    ///
    /// Beyond design 21's three rules (30 days elapsed on the device clock, device clock earlier
    /// than `latest_clock`, or 30 days elapsed on the confirmed date), this function adds three
    /// fail-safe triggers (no record, no recorded confirmed day, and a confirmed day earlier than
    /// the recorded day), each of which costs at most one re-key.
    pub fn is_due(record: Option<&Self>, now: i64, confirmed_day: u32) -> bool {
        let Some(rec) = record else {
            return true;
        };
        if now < rec.latest_clock || now < rec.rekey_clock {
            return true;
        }
        if now.saturating_sub(rec.rekey_clock) >= REKEY_SECONDS {
            return true;
        }
        let Some(recorded_day) = rec.confirmed_day else {
            return true;
        };
        if confirmed_day < recorded_day {
            return true;
        }
        confirmed_day.saturating_sub(recorded_day) >= REKEY_DAYS
    }
}
