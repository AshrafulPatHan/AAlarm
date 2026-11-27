//! Workspace-level integration tests for alarm scheduling.

use std::collections::HashMap;

use jiff::civil::date;
use jiff::tz::TimeZone;
use jiff::Timestamp;
use pixel_alarm_core::model::{Alarm, Config};
use pixel_alarm_core::schedule::{next_alarm_occurrence, next_fire, snooze_until};

fn ny() -> TimeZone {
    TimeZone::get("America/New_York").expect("system tzdb contains America/New_York")
}

fn at(tz: &TimeZone, year: i16, month: i8, day: i8, hour: i8, minute: i8) -> Timestamp {
    tz.to_zoned(date(year, month, day).at(hour, minute, 0, 0))
        .expect("valid civil datetime")
        .timestamp()
}

#[test]
fn repeat_days_and_midnight_rollover() {
    let tz = ny();
    let friday = at(&tz, 2026, 11, 27, 23, 58);
    let alarm = Alarm::repeating(0, 5, 0b111_1111, "Daily");
    let next = next_alarm_occurrence(&alarm, friday, &tz)
        .expect("valid alarm")
        .expect("next midnight");
    assert_eq!(next, at(&tz, 2026, 11, 28, 0, 5));

    let weekday_alarm = Alarm::repeating(9, 0, 0b0000_0101, "Mon/Wed");
    let next = next_alarm_occurrence(&weekday_alarm, friday, &tz)
        .expect("valid alarm")
        .expect("next Monday");
    assert_eq!(next, at(&tz, 2026, 11, 30, 9, 0));
}

#[test]
fn dst_spring_forward_and_fall_back() {
    let tz = ny();

    // 2026-03-08: 02:30 does not exist; compatible disambiguation moves it to
    // 03:30 EDT.
    let spring = at(&tz, 2026, 3, 8, 0, 0);
    let gap = Alarm::repeating(2, 30, 0b111_1111, "Gap");
    let next = next_alarm_occurrence(&gap, spring, &tz)
        .expect("valid alarm")
        .expect("shifted occurrence");
    assert_eq!(next, at(&tz, 2026, 3, 8, 3, 30));
    assert_eq!(next.to_zoned(tz.clone()).offset().to_string(), "-04");

    // 2026-11-01: 01:30 happens twice; the earlier (EDT) instant wins.
    let autumn = at(&tz, 2026, 11, 1, 0, 0);
    let fold = Alarm::repeating(1, 30, 0b111_1111, "Fold");
    let next = next_alarm_occurrence(&fold, autumn, &tz)
        .expect("valid alarm")
        .expect("fold occurrence");
    assert_eq!(next, at(&tz, 2026, 11, 1, 1, 30));
    assert_eq!(next.to_zoned(tz.clone()).offset().to_string(), "-04");
}

#[test]
fn snooze_beats_the_regular_alarm() {
    let tz = ny();
    let now = at(&tz, 2026, 11, 27, 7, 0);
    let alarm = Alarm::repeating(8, 0, 0b111_1111, "Morning");
    let config = Config {
        alarms: vec![alarm.clone()],
        ..Config::default()
    };
    let mut snoozes = HashMap::new();
    snoozes.insert(alarm.id.clone(), snooze_until(now, 5).expect("snooze"));

    let scan = next_fire(&config, now, &tz, &snoozes);
    assert!(scan.errors.is_empty());
    let next = scan.next.expect("next fire");
    assert!(next.snooze);
    assert_eq!(next.at, at(&tz, 2026, 11, 27, 7, 5));
}

#[test]
fn calendar_alarm_is_one_shot() {
    let tz = ny();
    let now = at(&tz, 2026, 11, 27, 12, 0);
    let alarm = Alarm::on_date(18, 30, "2026-12-24", "Christmas Eve");
    let next = next_alarm_occurrence(&alarm, now, &tz)
        .expect("valid alarm")
        .expect("future date");
    assert_eq!(next, at(&tz, 2026, 12, 24, 18, 30));

    let after = at(&tz, 2026, 12, 25, 0, 0);
    assert_eq!(
        next_alarm_occurrence(&alarm, after, &tz).expect("valid alarm"),
        None
    );
}

#[test]
fn disabled_alarms_are_ignored_by_scan() {
    let tz = ny();
    let now = at(&tz, 2026, 11, 27, 7, 0);
    let alarm = Alarm {
        enabled: false,
        ..Alarm::repeating(8, 0, 0b111_1111, "Off")
    };
    let config = Config {
        alarms: vec![alarm],
        ..Config::default()
    };
    let scan = next_fire(&config, now, &tz, &HashMap::new());
    assert!(scan.next.is_none());
}
