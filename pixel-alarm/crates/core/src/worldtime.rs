//! Time-zone presentation helpers.
//!
//! All zone data comes from the system IANA database (`/usr/share/zoneinfo`
//! through Jiff). Nothing is bundled into the binary.

use std::fmt;

use jiff::tz::TimeZone;
use jiff::Timestamp;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZoneTime {
    pub timezone: String,
    pub hour: i8,
    pub minute: i8,
    pub second: i8,
    pub year: i16,
    pub month: i8,
    pub day: i8,
    pub weekday: String,
    pub offset: String,
    pub is_dst: bool,
    pub date_iso: String,
}

impl ZoneTime {
    /// `HH:MM` or `HH:MM:SS`, honouring the 12/24-hour preference.
    pub fn clock(&self, use_24h: bool, show_seconds: bool) -> String {
        format_clock(self.hour, self.minute, self.second, use_24h, show_seconds)
    }

    /// Example: `Friday, 27 November 2026`.
    pub fn long_date(&self) -> String {
        format!(
            "{}, {} {} {}",
            self.weekday,
            self.day,
            month_name(self.month),
            self.year
        )
    }

    pub fn offset_label(&self) -> String {
        format_offset(&self.offset)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorldTimeError {
    InvalidZone { name: String, message: String },
    Conversion { name: String, message: String },
}

impl fmt::Display for WorldTimeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidZone { name, message } => {
                write!(f, "unknown time zone {name:?}: {message}")
            }
            Self::Conversion { name, message } => {
                write!(f, "cannot represent time in {name:?}: {message}")
            }
        }
    }
}

impl std::error::Error for WorldTimeError {}

pub fn local_zone() -> TimeZone {
    TimeZone::system()
}

pub fn local_zone_name() -> String {
    local_zone()
        .iana_name()
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| "Local".to_owned())
}

pub fn local_snapshot(now: Timestamp) -> ZoneTime {
    snapshot_with_zone(local_zone(), now, &local_zone_name())
}

pub fn snapshot_in_zone(name: &str, now: Timestamp) -> Result<ZoneTime, WorldTimeError> {
    let tz = TimeZone::get(name).map_err(|error| WorldTimeError::InvalidZone {
        name: name.to_owned(),
        message: error.to_string(),
    })?;
    Ok(snapshot_with_zone(tz, now, name))
}

pub fn validate_zone(name: &str) -> Result<(), String> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err("time zone is empty".to_owned());
    }
    if trimmed.len() > 120 || !trimmed.is_ascii() {
        return Err("time zone must be a short ASCII IANA name".to_owned());
    }
    TimeZone::get(trimmed)
        .map(|_| ())
        .map_err(|error| format!("unknown time zone: {error}"))
}

fn snapshot_with_zone(tz: TimeZone, now: Timestamp, name: &str) -> ZoneTime {
    let is_dst = tz.to_offset_info(now).dst().is_dst();
    let zoned = now.to_zoned(tz);
    let date = zoned.date();
    let offset = zoned.offset();
    ZoneTime {
        timezone: name.to_owned(),
        hour: zoned.hour(),
        minute: zoned.minute(),
        second: zoned.second(),
        year: date.year(),
        month: date.month(),
        day: date.day(),
        weekday: weekday_name(date.weekday()).to_owned(),
        offset: offset.to_string(),
        is_dst,
        date_iso: date.to_string(),
    }
}

pub fn format_clock(hour: i8, minute: i8, second: i8, use_24h: bool, show_seconds: bool) -> String {
    if use_24h {
        if show_seconds {
            format!("{hour:02}:{minute:02}:{second:02}")
        } else {
            format!("{hour:02}:{minute:02}")
        }
    } else {
        let suffix = if hour < 12 { "AM" } else { "PM" };
        let hour12 = match hour % 12 {
            0 => 12,
            other => other,
        };
        if show_seconds {
            format!("{hour12}:{minute:02}:{second:02} {suffix}")
        } else {
            format!("{hour12}:{minute:02} {suffix}")
        }
    }
}

/// Normalise Jiff's compact offset (`-04`, `+05:30`, `+00`) for display.
pub fn format_offset(offset: &str) -> String {
    let offset = offset.trim();
    if offset.is_empty() {
        return "UTC".to_owned();
    }
    let sign = if offset.starts_with('-') { "-" } else { "+" };
    let body = offset.trim_start_matches(['+', '-']);
    if body.is_empty() || body == "00" || body == "00:00" {
        return "UTC+00:00".to_owned();
    }
    let body = if body.contains(':') {
        body.to_owned()
    } else {
        format!("{body}:00")
    };
    format!("UTC{sign}{body}")
}

pub fn weekday_name(weekday: jiff::civil::Weekday) -> &'static str {
    use jiff::civil::Weekday::*;
    match weekday {
        Monday => "Monday",
        Tuesday => "Tuesday",
        Wednesday => "Wednesday",
        Thursday => "Thursday",
        Friday => "Friday",
        Saturday => "Saturday",
        Sunday => "Sunday",
    }
}

pub fn month_name(month: i8) -> &'static str {
    match month {
        1 => "January",
        2 => "February",
        3 => "March",
        4 => "April",
        5 => "May",
        6 => "June",
        7 => "July",
        8 => "August",
        9 => "September",
        10 => "October",
        11 => "November",
        12 => "December",
        _ => "Unknown",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utc_snapshot_is_stable() {
        let now = Timestamp::from_second(1_772_955_000).expect("valid timestamp");
        let snapshot = snapshot_in_zone("UTC", now).expect("UTC exists");
        assert_eq!(snapshot.hour, 7);
        assert_eq!(snapshot.minute, 30);
        assert_eq!(snapshot.second, 0);
        assert_eq!(snapshot.date_iso, "2026-03-08");
        assert_eq!(snapshot.offset_label(), "UTC+00:00");
        assert!(!snapshot.is_dst);
    }

    #[test]
    fn new_york_observes_dst() {
        let winter = Timestamp::from_second(1_768_500_000).expect("valid timestamp");
        let summer = Timestamp::from_second(1_783_000_000).expect("valid timestamp");
        let winter = snapshot_in_zone("America/New_York", winter).expect("zone");
        let summer = snapshot_in_zone("America/New_York", summer).expect("zone");
        assert_eq!(winter.offset, "-05");
        assert!(!winter.is_dst);
        assert_eq!(summer.offset, "-04");
        assert!(summer.is_dst);
    }

    #[test]
    fn clock_formats_12_and_24_hour() {
        assert_eq!(format_clock(0, 5, 9, true, true), "00:05:09");
        assert_eq!(format_clock(0, 5, 9, false, true), "12:05:09 AM");
        assert_eq!(format_clock(12, 0, 0, false, false), "12:00 PM");
        assert_eq!(format_clock(23, 59, 59, false, false), "11:59 PM");
    }

    #[test]
    fn offsets_are_normalised() {
        assert_eq!(format_offset("-04"), "UTC-04:00");
        assert_eq!(format_offset("+05:30"), "UTC+05:30");
        assert_eq!(format_offset("+00"), "UTC+00:00");
    }

    #[test]
    fn invalid_zone_is_an_error() {
        assert!(validate_zone("Not/AZone").is_err());
        assert!(snapshot_in_zone("Not/AZone", Timestamp::now()).is_err());
    }
}
