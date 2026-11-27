//! Alarm occurrence calculation.
//!
//! The daemon keeps the *absolute instant* of the next event and wakes up for
//! it. Repeating alarms are expanded from local civil dates through the IANA
//! time zone, which makes the calculation DST-safe:
//!
//! * spring-forward gaps are shifted forward by the gap length (02:30 becomes
//!   03:30 on the transition day), and
//! * fall-back folds choose the earlier of the two instants.
//!
//! Those are the same "compatible" rules used by Temporal and by Jiff's
//! `TimeZone::to_zoned`.

use std::collections::HashMap;
use std::fmt;

use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::Timestamp;

use crate::model::{Alarm, Config};

/// The next event the daemon should wake for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NextFire {
    pub alarm_id: String,
    pub at: Timestamp,
    pub snooze: bool,
}

/// Result of scanning every alarm. A single malformed alarm must not prevent
/// the remaining alarms from firing, so errors are collected instead of
/// aborting the scan.
#[derive(Debug, Clone, Default)]
pub struct ScanResult {
    pub next: Option<NextFire>,
    pub errors: Vec<ScheduleError>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScheduleError {
    InvalidDate { alarm_id: String, value: String },
    DateTime { alarm_id: String, message: String },
    Overflow { alarm_id: String },
}

impl fmt::Display for ScheduleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidDate { alarm_id, value } => {
                write!(f, "alarm {alarm_id}: invalid calendar date {value:?}")
            }
            Self::DateTime { alarm_id, message } => {
                write!(f, "alarm {alarm_id}: {message}")
            }
            Self::Overflow { alarm_id } => {
                write!(f, "alarm {alarm_id}: timestamp out of range")
            }
        }
    }
}

impl std::error::Error for ScheduleError {}

/// Next occurrence of `alarm` strictly after `now`.
///
/// Disabled alarms never fire. A calendar alarm only matches its exact date.
/// A one-shot alarm without a date matches today or tomorrow.
pub fn next_alarm_occurrence(
    alarm: &Alarm,
    now: Timestamp,
    tz: &TimeZone,
) -> Result<Option<Timestamp>, ScheduleError> {
    if !alarm.enabled {
        return Ok(None);
    }

    let today = now.to_zoned(tz.clone()).date();

    if let Some(raw_date) = &alarm.date {
        let date = parse_date(alarm, raw_date)?;
        let candidate = instant_on(tz, alarm, date)?;
        return Ok((candidate > now).then_some(candidate));
    }

    let one_shot = alarm.days == 0;
    let scan_days = if one_shot { 2 } else { 8 };
    let mut date = today;
    for _ in 0..scan_days {
        let matches_day = one_shot || alarm.repeats_on(date.weekday().to_monday_zero_offset());
        if matches_day {
            let candidate = instant_on(tz, alarm, date)?;
            if candidate > now {
                return Ok(Some(candidate));
            }
        }
        date = date.tomorrow().map_err(|_| ScheduleError::Overflow {
            alarm_id: alarm.id.clone(),
        })?;
    }
    Ok(None)
}

/// Scan all alarms and active snoozes. Snoozes are absolute instants and may
/// already be due; the daemon fires them immediately in that case.
pub fn next_fire(
    config: &Config,
    now: Timestamp,
    tz: &TimeZone,
    snoozes: &HashMap<String, Timestamp>,
) -> ScanResult {
    let mut result = ScanResult::default();

    for alarm in &config.alarms {
        let mut best_for_alarm: Option<NextFire> = None;

        // A snooze is an explicit request to ring again. It remains valid even
        // after a one-shot alarm has been automatically disabled.
        if let Some(at) = snoozes.get(&alarm.id) {
            best_for_alarm = Some(NextFire {
                alarm_id: alarm.id.clone(),
                at: *at,
                snooze: true,
            });
        }

        if alarm.enabled {
            match next_alarm_occurrence(alarm, now, tz) {
                Ok(Some(at)) => {
                    let candidate = NextFire {
                        alarm_id: alarm.id.clone(),
                        at,
                        snooze: false,
                    };
                    if best_for_alarm
                        .as_ref()
                        .is_none_or(|current| candidate.at < current.at)
                    {
                        best_for_alarm = Some(candidate);
                    }
                }
                Ok(None) => {}
                Err(error) => result.errors.push(error),
            }
        }

        if let Some(candidate) = best_for_alarm {
            if result
                .next
                .as_ref()
                .is_none_or(|current| candidate.at < current.at)
            {
                result.next = Some(candidate);
            }
        }
    }

    result
}

/// Snooze deadline from a "now" instant.
pub fn snooze_until(now: Timestamp, minutes: u32) -> Result<Timestamp, ScheduleError> {
    let seconds = i64::from(minutes.clamp(1, 180)).saturating_mul(60);
    Timestamp::from_second(now.as_second().saturating_add(seconds)).map_err(|_| {
        ScheduleError::Overflow {
            alarm_id: "snooze".to_owned(),
        }
    })
}

fn parse_date(alarm: &Alarm, raw: &str) -> Result<Date, ScheduleError> {
    raw.trim()
        .parse::<Date>()
        .map_err(|_| ScheduleError::InvalidDate {
            alarm_id: alarm.id.clone(),
            value: raw.to_owned(),
        })
}

fn instant_on(tz: &TimeZone, alarm: &Alarm, date: Date) -> Result<Timestamp, ScheduleError> {
    let hour = i8::try_from(alarm.hour.min(23)).map_err(|_| ScheduleError::DateTime {
        alarm_id: alarm.id.clone(),
        message: "hour out of range".to_owned(),
    })?;
    let minute = i8::try_from(alarm.minute.min(59)).map_err(|_| ScheduleError::DateTime {
        alarm_id: alarm.id.clone(),
        message: "minute out of range".to_owned(),
    })?;
    tz.to_zoned(date.at(hour, minute, 0, 0))
        .map(|zoned| zoned.timestamp())
        .map_err(|error| ScheduleError::DateTime {
            alarm_id: alarm.id.clone(),
            message: error.to_string(),
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Alarm;
    use jiff::civil::date;

    fn ny() -> TimeZone {
        TimeZone::get("America/New_York").expect("system tzdb has New York")
    }

    fn at(tz: &TimeZone, year: i16, month: i8, day: i8, hour: i8, minute: i8) -> Timestamp {
        tz.to_zoned(date(year, month, day).at(hour, minute, 0, 0))
            .expect("valid civil datetime")
            .timestamp()
    }

    #[test]
    fn repeat_days_roll_to_next_week() {
        let tz = ny();
        // Friday 2026-11-27 10:00 local.
        let now = at(&tz, 2026, 11, 27, 10, 0);
        let alarm = Alarm::repeating(9, 0, 0b0000_0101, "Mon/Wed");
        let next = next_alarm_occurrence(&alarm, now, &tz)
            .expect("valid alarm")
            .expect("there is a next occurrence");
        // Next Monday 2026-11-30 09:00 local.
        assert_eq!(next, at(&tz, 2026, 11, 30, 9, 0));
    }

    #[test]
    fn midnight_rollover() {
        let tz = ny();
        let now = at(&tz, 2026, 6, 1, 23, 59);
        let alarm = Alarm::repeating(0, 5, 0b111_1111, "Daily");
        let next = next_alarm_occurrence(&alarm, now, &tz)
            .expect("valid alarm")
            .expect("next day");
        assert_eq!(next, at(&tz, 2026, 6, 2, 0, 5));
    }

    #[test]
    fn spring_forward_gap_shifts_forward() {
        let tz = ny();
        // 2026-03-08 is the US spring-forward day; 02:30 does not exist.
        let now = at(&tz, 2026, 3, 8, 0, 0);
        let alarm = Alarm::repeating(2, 30, 0b111_1111, "Gap");
        let next = next_alarm_occurrence(&alarm, now, &tz)
            .expect("valid alarm")
            .expect("shifted occurrence");
        // Jiff's compatible disambiguation moves 02:30 EST to 03:30 EDT.
        assert_eq!(next, at(&tz, 2026, 3, 8, 3, 30));
        assert_eq!(next.as_second(), 1_772_955_000);
    }

    #[test]
    fn fall_back_fold_chooses_earlier_instant() {
        let tz = ny();
        // 2026-11-01 is the US fall-back day; 01:30 happens twice.
        let now = at(&tz, 2026, 11, 1, 0, 0);
        let alarm = Alarm::repeating(1, 30, 0b111_1111, "Fold");
        let next = next_alarm_occurrence(&alarm, now, &tz)
            .expect("valid alarm")
            .expect("fold occurrence");
        // Earlier instant is still EDT (-04:00).
        assert_eq!(next, at(&tz, 2026, 11, 1, 1, 30));
        assert_eq!(next.to_zoned(tz.clone()).offset().to_string(), "-04");
    }

    #[test]
    fn snooze_wins_when_earlier() {
        let tz = ny();
        let now = at(&tz, 2026, 11, 27, 7, 0);
        let alarm = Alarm::repeating(8, 0, 0b111_1111, "Morning");
        let config = Config {
            alarms: vec![alarm.clone()],
            ..Config::default()
        };
        let mut snoozes = HashMap::new();
        snoozes.insert(alarm.id.clone(), at(&tz, 2026, 11, 27, 7, 30));
        let scan = next_fire(&config, now, &tz, &snoozes);
        assert!(scan.errors.is_empty());
        let next = scan.next.expect("snooze is next");
        assert!(next.snooze);
        assert_eq!(next.at, at(&tz, 2026, 11, 27, 7, 30));
    }

    #[test]
    fn one_shot_calendar_alarm_only_matches_its_date() {
        let tz = ny();
        let now = at(&tz, 2026, 11, 27, 10, 0);
        let alarm = Alarm::on_date(9, 0, "2026-11-30", "Dentist");
        let next = next_alarm_occurrence(&alarm, now, &tz)
            .expect("valid alarm")
            .expect("future date");
        assert_eq!(next, at(&tz, 2026, 11, 30, 9, 0));

        let past = Alarm::on_date(9, 0, "2026-11-01", "Past");
        assert_eq!(
            next_alarm_occurrence(&past, now, &tz).expect("valid alarm"),
            None
        );
    }

    #[test]
    fn no_day_one_shot_uses_today_or_tomorrow() {
        let tz = ny();
        let now = at(&tz, 2026, 11, 27, 10, 0);
        let later_today = Alarm {
            hour: 11,
            minute: 0,
            ..Alarm::default()
        };
        assert_eq!(
            next_alarm_occurrence(&later_today, now, &tz)
                .expect("valid alarm")
                .expect("today"),
            at(&tz, 2026, 11, 27, 11, 0)
        );

        let tomorrow = Alarm {
            hour: 9,
            minute: 0,
            ..Alarm::default()
        };
        assert_eq!(
            next_alarm_occurrence(&tomorrow, now, &tz)
                .expect("valid alarm")
                .expect("tomorrow"),
            at(&tz, 2026, 11, 28, 9, 0)
        );
    }

    #[test]
    fn invalid_date_is_reported_without_hiding_other_alarms() {
        let tz = ny();
        let now = at(&tz, 2026, 11, 27, 10, 0);
        let bad = Alarm::on_date(9, 0, "not-a-date", "Bad");
        let good = Alarm::repeating(11, 0, 0b111_1111, "Good");
        let config = Config {
            alarms: vec![bad, good],
            ..Config::default()
        };
        let scan = next_fire(&config, now, &tz, &HashMap::new());
        assert_eq!(scan.errors.len(), 1);
        assert_eq!(
            scan.next.expect("good alarm still scheduled").at,
            at(&tz, 2026, 11, 27, 11, 0)
        );
    }

    #[test]
    fn disabled_alarm_never_fires() {
        let tz = ny();
        let now = at(&tz, 2026, 11, 27, 10, 0);
        let alarm = Alarm {
            enabled: false,
            ..Alarm::repeating(11, 0, 0b111_1111, "Off")
        };
        assert_eq!(
            next_alarm_occurrence(&alarm, now, &tz).expect("valid alarm"),
            None
        );
    }

    #[test]
    fn snooze_still_fires_after_one_shot_is_disabled() {
        let tz = ny();
        let now = at(&tz, 2026, 11, 27, 10, 0);
        let alarm = Alarm {
            enabled: false,
            ..Alarm::on_date(9, 0, "2026-11-27", "Fired already")
        };
        let config = Config {
            alarms: vec![alarm.clone()],
            ..Config::default()
        };
        let mut snoozes = HashMap::new();
        snoozes.insert(alarm.id.clone(), at(&tz, 2026, 11, 27, 10, 5));
        let scan = next_fire(&config, now, &tz, &snoozes);
        let next = scan.next.expect("snooze is still scheduled");
        assert!(next.snooze);
        assert_eq!(next.at, at(&tz, 2026, 11, 27, 10, 5));
    }

    #[test]
    fn snooze_until_saturates_gracefully() {
        let now = Timestamp::from_second(1_000).expect("valid timestamp");
        assert_eq!(
            snooze_until(now, 5).expect("valid snooze").as_second(),
            1_300
        );
    }
}
