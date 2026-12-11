use super::{RekeyClock, REKEY_DAYS, REKEY_SECONDS};

#[test]
fn due_at_exact_thirty_days_and_not_one_second_short() {
    let start_clock = 1_700_000_000_i64;
    let start_day = 20_000_u32;
    let rec = RekeyClock::at_rekey(start_clock, start_day);
    assert_eq!(rec.rekey_clock, start_clock);
    assert_eq!(rec.latest_clock, start_clock);
    assert_eq!(rec.confirmed_day, Some(start_day));

    assert!(!RekeyClock::is_due(Some(&rec), start_clock, start_day));
    assert!(!RekeyClock::is_due(
        Some(&rec),
        start_clock + REKEY_SECONDS - 1,
        start_day + REKEY_DAYS - 1
    ));
    assert!(RekeyClock::is_due(
        Some(&rec),
        start_clock + REKEY_SECONDS,
        start_day
    ));
}

#[test]
fn clock_reset_is_due_once_and_clears_after_rekey() {
    let start_day = 20_000_u32;
    let mut rec = RekeyClock::at_rekey(1_700_000_000, start_day);
    rec.observe(1_700_050_000);
    assert_eq!(rec.latest_clock, 1_700_050_000);
    // An earlier observation never lowers latest_clock.
    rec.observe(1_700_010_000);
    assert_eq!(rec.latest_clock, 1_700_050_000);

    // Device clock resets to epoch after battery drain in a drawer.
    assert!(RekeyClock::is_due(Some(&rec), 0, start_day));
    let after = RekeyClock::at_rekey(0, start_day);
    assert!(!RekeyClock::is_due(Some(&after), 0, start_day));
    assert!(!RekeyClock::is_due(Some(&after), 60, start_day));
}

#[test]
fn clock_jump_forward_then_return_to_real_time_triggers_once_each() {
    let start_day = 20_000_u32;
    let real_time = 1_700_000_000_i64;
    let jumped_time = real_time + 10 * REKEY_SECONDS;
    let rec = RekeyClock::at_rekey(real_time, start_day);

    // Jump forward makes re-key due.
    assert!(RekeyClock::is_due(Some(&rec), jumped_time, start_day));
    let after_jump = RekeyClock::at_rekey(jumped_time, start_day);
    assert!(!RekeyClock::is_due(
        Some(&after_jump),
        jumped_time + 10,
        start_day
    ));

    // Return to real time moves clock backward, so due once more.
    assert!(RekeyClock::is_due(
        Some(&after_jump),
        real_time + 3_600,
        start_day
    ));
    let after_return = RekeyClock::at_rekey(real_time + 3_600, start_day);
    assert!(!RekeyClock::is_due(
        Some(&after_return),
        real_time + 7_200,
        start_day
    ));
}

#[test]
fn missing_record_missing_confirmed_day_and_confirmed_date_rules() {
    assert!(RekeyClock::is_due(None, 1_700_000_000, 20_000));

    let no_day = RekeyClock {
        rekey_clock: 1_700_000_000,
        latest_clock: 1_700_000_000,
        confirmed_day: None,
    };
    assert!(RekeyClock::is_due(Some(&no_day), 1_700_000_000, 20_000));

    let rec = RekeyClock::at_rekey(1_700_000_000, 20_000);
    // One day short is not due when wall clock did not advance 30 days.
    assert!(!RekeyClock::is_due(
        Some(&rec),
        1_700_000_000,
        20_000 + REKEY_DAYS - 1
    ));
    // Confirmed date 30 days on is due even if wall clock stayed still.
    assert!(RekeyClock::is_due(
        Some(&rec),
        1_700_000_000,
        20_000 + REKEY_DAYS
    ));
    // Confirmed date moved backward without its own re-key is due.
    assert!(RekeyClock::is_due(Some(&rec), 1_700_000_000, 19_999));
}

#[test]
fn handles_i64_and_u32_extremes_without_overflow() {
    let at_max = RekeyClock::at_rekey(i64::MAX, u32::MAX);
    assert!(!RekeyClock::is_due(Some(&at_max), i64::MAX, u32::MAX));
    assert!(RekeyClock::is_due(Some(&at_max), i64::MAX - 1, u32::MAX));
    assert!(RekeyClock::is_due(Some(&at_max), i64::MIN, u32::MAX));

    let at_min = RekeyClock::at_rekey(i64::MIN, 0);
    assert!(!RekeyClock::is_due(Some(&at_min), i64::MIN, 0));
    assert!(!RekeyClock::is_due(
        Some(&at_min),
        i64::MIN + REKEY_SECONDS - 1,
        0
    ));
    assert!(RekeyClock::is_due(
        Some(&at_min),
        i64::MIN + REKEY_SECONDS,
        0
    ));
    assert!(RekeyClock::is_due(Some(&at_min), i64::MAX, 0));

    let near_u32_max = RekeyClock::at_rekey(1_000, u32::MAX - REKEY_DAYS);
    assert!(!RekeyClock::is_due(
        Some(&near_u32_max),
        1_000,
        u32::MAX - 1
    ));
    assert!(RekeyClock::is_due(Some(&near_u32_max), 1_000, u32::MAX));
}
