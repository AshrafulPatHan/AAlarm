//! Persistent data model for pixel-alarm.
//!
//! Everything here is plain serde data. Validation is centralised in
//! [`Config::normalize`] so that a hand-edited or partially corrupted TOML file
//! can never put the rest of the application into an invalid state.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

/// Bit 0 is Monday, bit 6 is Sunday.
pub const DAY_NAMES: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

/// The presets offered by the timer tab, in minutes.
pub const TIMER_PRESET_MINUTES: [u64; 4] = [1, 5, 10, 25];

pub const CONFIG_VERSION: u32 = 1;
pub const MAX_LABEL_LEN: usize = 120;
pub const MAX_NOTE_LEN: usize = 4_000;

/// A one-shot or repeating alarm.
///
/// * `days != 0` — repeating alarm on the selected weekdays.
/// * `date.is_some()` — one-shot alarm on that civil date (`YYYY-MM-DD`).
/// * `days == 0 && date.is_none()` — one-shot alarm at the next occurrence of
///   the time (today if still in the future, otherwise tomorrow).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Alarm {
    #[serde(default)]
    pub id: String,
    #[serde(default = "default_alarm_label")]
    pub label: String,
    #[serde(default)]
    pub hour: u8,
    #[serde(default)]
    pub minute: u8,
    /// Weekday bitmask, Monday = bit 0 … Sunday = bit 6.
    #[serde(default)]
    pub days: u8,
    /// Optional `YYYY-MM-DD` for calendar alarms.
    #[serde(default)]
    pub date: Option<String>,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_tone")]
    pub tone: String,
    #[serde(default)]
    pub note: String,
    /// Per-alarm override; `None` uses the global setting.
    #[serde(default)]
    pub snooze_minutes: Option<u32>,
}

impl Default for Alarm {
    fn default() -> Self {
        Self {
            id: new_id("alarm"),
            label: default_alarm_label(),
            hour: 7,
            minute: 0,
            days: 0,
            date: None,
            enabled: true,
            tone: default_tone(),
            note: String::new(),
            snooze_minutes: None,
        }
    }
}

impl Alarm {
    /// A repeating alarm on the supplied weekdays.
    pub fn repeating(hour: u8, minute: u8, days: u8, label: impl Into<String>) -> Self {
        Self {
            hour,
            minute,
            days: days & 0x7f,
            label: label.into(),
            ..Self::default()
        }
    }

    /// A one-shot calendar alarm.
    pub fn on_date(
        hour: u8,
        minute: u8,
        date: impl Into<String>,
        label: impl Into<String>,
    ) -> Self {
        Self {
            hour,
            minute,
            days: 0,
            date: Some(date.into()),
            label: label.into(),
            ..Self::default()
        }
    }

    pub fn is_one_shot(&self) -> bool {
        self.date.is_some() || self.days == 0
    }

    pub fn repeats_on(&self, monday_zero_offset: i8) -> bool {
        (0..7).contains(&monday_zero_offset) && self.days & (1u8 << (monday_zero_offset as u8)) != 0
    }

    pub fn snooze_minutes_or(&self, fallback: u32) -> u32 {
        self.snooze_minutes.unwrap_or(fallback).clamp(1, 180)
    }

    /// Human readable repeat summary used by the GUI and notifications.
    pub fn repeat_summary(&self) -> String {
        if let Some(date) = &self.date {
            return format!("Once on {date}");
        }
        if self.days == 0 {
            return "Once".to_owned();
        }
        if self.days == 0b111_1111 {
            return "Every day".to_owned();
        }
        if self.days == 0b001_1111 {
            return "Weekdays".to_owned();
        }
        if self.days == 0b110_0000 {
            return "Weekends".to_owned();
        }
        let mut parts = Vec::new();
        for (index, name) in DAY_NAMES.iter().enumerate() {
            if self.days & (1 << index) != 0 {
                parts.push(*name);
            }
        }
        parts.join(" ")
    }

    /// Clamp fields to valid ranges and repair missing identifiers.
    pub fn normalize(&mut self, index: usize) {
        self.hour = self.hour.min(23);
        self.minute = self.minute.min(59);
        self.days &= 0x7f;
        self.label = clean_text(&self.label, MAX_LABEL_LEN);
        if self.label.is_empty() {
            self.label = default_alarm_label();
        }
        self.note = truncate_chars(&self.note, MAX_NOTE_LEN);
        self.tone = clean_token(&self.tone, 64);
        if self.tone.is_empty() {
            self.tone = default_tone();
        }
        if let Some(minutes) = self.snooze_minutes {
            self.snooze_minutes = Some(minutes.clamp(1, 180));
        }
        if let Some(date) = &mut self.date {
            let trimmed = date.trim();
            if trimmed.is_empty() {
                self.date = None;
            } else {
                *date = truncate_chars(trimmed, 10);
            }
        }
        if self.id.trim().is_empty() {
            self.id = new_id("alarm");
        } else {
            self.id = clean_token(&self.id, 80);
            if self.id.is_empty() {
                self.id = format!("alarm-{index}");
            }
        }
    }
}

/// A city shown in the world-clock tab. `timezone` is an IANA name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorldClock {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub city: String,
    #[serde(default)]
    pub timezone: String,
}

impl WorldClock {
    pub fn new(city: impl Into<String>, timezone: impl Into<String>) -> Self {
        Self {
            id: new_id("city"),
            city: city.into(),
            timezone: timezone.into(),
        }
    }

    fn normalize(&mut self, index: usize) {
        self.city = clean_text(&self.city, 80);
        self.timezone = clean_token(&self.timezone, 120);
        if self.city.is_empty() {
            self.city = self.timezone.clone();
        }
        if self.id.trim().is_empty() {
            self.id = new_id("city");
        } else {
            self.id = clean_token(&self.id, 80);
            if self.id.is_empty() {
                self.id = format!("city-{index}");
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[default]
    Dark,
    Light,
}

impl Theme {
    pub fn label(self) -> &'static str {
        match self {
            Self::Dark => "Dark",
            Self::Light => "Light",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settings {
    #[serde(default)]
    pub theme: Theme,
    /// 0–100, applied by the ring window when it starts.
    #[serde(default = "default_volume")]
    pub volume: u8,
    #[serde(default = "default_snooze")]
    pub snooze_minutes: u32,
    #[serde(default = "default_true")]
    pub use_24h: bool,
    #[serde(default = "default_true")]
    pub show_seconds: bool,
    #[serde(default = "default_tone")]
    pub default_tone: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: Theme::Dark,
            volume: default_volume(),
            snooze_minutes: default_snooze(),
            use_24h: true,
            show_seconds: true,
            default_tone: default_tone(),
        }
    }
}

impl Settings {
    fn normalize(&mut self) {
        self.volume = self.volume.min(100);
        self.snooze_minutes = self.snooze_minutes.clamp(1, 60);
        self.default_tone = clean_token(&self.default_tone, 64);
        if self.default_tone.is_empty() {
            self.default_tone = default_tone();
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimerPreset {
    pub label: String,
    pub seconds: u64,
}

pub fn default_timer_presets() -> Vec<TimerPreset> {
    TIMER_PRESET_MINUTES
        .iter()
        .map(|minutes| TimerPreset {
            label: format!("{minutes} min"),
            seconds: minutes.saturating_mul(60),
        })
        .collect()
}

/// The complete contents of `alarms.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Config {
    #[serde(default = "default_version")]
    pub version: u32,
    #[serde(default)]
    pub alarms: Vec<Alarm>,
    #[serde(default)]
    pub world_clocks: Vec<WorldClock>,
    #[serde(default)]
    pub settings: Settings,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            version: CONFIG_VERSION,
            alarms: Vec::new(),
            world_clocks: vec![
                WorldClock::new("UTC", "UTC"),
                WorldClock::new("London", "Europe/London"),
                WorldClock::new("New York", "America/New_York"),
                WorldClock::new("Tokyo", "Asia/Tokyo"),
            ],
            settings: Settings::default(),
        }
    }
}

impl Config {
    /// Repair all invariants. Returns `true` when something was changed.
    pub fn normalize(&mut self) -> bool {
        let before = self.clone();
        self.version = CONFIG_VERSION;
        self.settings.normalize();

        for (index, alarm) in self.alarms.iter_mut().enumerate() {
            alarm.normalize(index);
        }
        // Duplicate identifiers make snooze routing ambiguous; give later
        // duplicates a fresh id.
        let mut seen = std::collections::HashSet::new();
        for alarm in &mut self.alarms {
            if !seen.insert(alarm.id.clone()) {
                alarm.id = new_id("alarm");
                seen.insert(alarm.id.clone());
            }
        }

        for (index, clock) in self.world_clocks.iter_mut().enumerate() {
            clock.normalize(index);
        }
        self.world_clocks.retain(|clock| !clock.timezone.is_empty());
        let mut seen = std::collections::HashSet::new();
        for clock in &mut self.world_clocks {
            if !seen.insert(clock.id.clone()) {
                clock.id = new_id("city");
                seen.insert(clock.id.clone());
            }
        }

        *self != before
    }

    pub fn alarm(&self, id: &str) -> Option<&Alarm> {
        self.alarms.iter().find(|alarm| alarm.id == id)
    }

    pub fn alarm_mut(&mut self, id: &str) -> Option<&mut Alarm> {
        self.alarms.iter_mut().find(|alarm| alarm.id == id)
    }

    pub fn enabled_alarm_count(&self) -> usize {
        self.alarms.iter().filter(|alarm| alarm.enabled).count()
    }
}

fn default_version() -> u32 {
    CONFIG_VERSION
}

fn default_alarm_label() -> String {
    "Alarm".to_owned()
}

fn default_tone() -> String {
    "beep".to_owned()
}

fn default_volume() -> u8 {
    70
}

fn default_snooze() -> u32 {
    5
}

const fn default_true() -> bool {
    true
}

/// Collapse control characters, trim and cap a user-visible string.
pub fn clean_text(value: &str, max_chars: usize) -> String {
    let mut out = String::with_capacity(value.len().min(max_chars.saturating_mul(4)));
    let mut count = 0;
    let mut last_space = false;
    for ch in value.chars() {
        let ch = if ch.is_control() { ' ' } else { ch };
        if ch == ' ' {
            if last_space {
                continue;
            }
            last_space = true;
        } else {
            last_space = false;
        }
        if count >= max_chars {
            break;
        }
        out.push(ch);
        count += 1;
    }
    out.trim().to_owned()
}

/// Clean an identifier / tone / timezone token: no separators or whitespace.
pub fn clean_token(value: &str, max_chars: usize) -> String {
    value
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.' | '/' | '+'))
        .take(max_chars)
        .collect()
}

pub fn truncate_chars(value: &str, max_chars: usize) -> String {
    if value.chars().count() <= max_chars {
        return value.to_owned();
    }
    value.chars().take(max_chars).collect()
}

/// Generate a collision-resistant identifier without extra crates.
pub fn new_id(prefix: &str) -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let count = COUNTER.fetch_add(1, Ordering::Relaxed);
    let safe_prefix: String = prefix
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric())
        .take(16)
        .collect();
    let prefix = if safe_prefix.is_empty() {
        "id"
    } else {
        &safe_prefix
    };
    format!("{prefix}-{nanos:x}-{count:x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weekday_bitmask_matches_repeat_summary() {
        let mut alarm = Alarm::repeating(8, 30, 0b0000_0101, "Standup");
        assert!(alarm.repeats_on(0)); // Monday
        assert!(!alarm.repeats_on(1)); // Tuesday
        assert!(alarm.repeats_on(2)); // Wednesday
        assert_eq!(alarm.repeat_summary(), "Mon Wed");

        alarm.days = 0b111_1111;
        assert_eq!(alarm.repeat_summary(), "Every day");
        alarm.days = 0;
        assert_eq!(alarm.repeat_summary(), "Once");
        assert!(alarm.is_one_shot());
    }

    #[test]
    fn normalize_clamps_invalid_values() {
        let mut config = Config {
            alarms: vec![Alarm {
                id: String::new(),
                label: "   ".to_owned(),
                hour: 99,
                minute: 99,
                days: 0xff,
                date: Some("   ".to_owned()),
                enabled: true,
                tone: String::new(),
                note: "a\u{0}b".to_owned(),
                snooze_minutes: Some(999),
            }],
            settings: Settings {
                volume: 250,
                snooze_minutes: 0,
                default_tone: String::new(),
                ..Settings::default()
            },
            ..Config::default()
        };
        assert!(config.normalize());
        let alarm = &config.alarms[0];
        assert_eq!(alarm.hour, 23);
        assert_eq!(alarm.minute, 59);
        assert_eq!(alarm.days, 0x7f);
        assert_eq!(alarm.date, None);
        assert_eq!(alarm.label, "Alarm");
        assert_eq!(alarm.tone, "beep");
        assert_eq!(alarm.snooze_minutes, Some(180));
        assert!(!alarm.id.is_empty());
        assert_eq!(config.settings.volume, 100);
        assert_eq!(config.settings.snooze_minutes, 1);
        assert_eq!(config.settings.default_tone, "beep");
        assert!(!config.normalize());
    }

    #[test]
    fn duplicate_ids_are_repaired() {
        let mut a = Alarm::default();
        let mut b = Alarm::default();
        a.id = "same".to_owned();
        b.id = "same".to_owned();
        let mut config = Config {
            alarms: vec![a, b],
            ..Config::default()
        };
        config.normalize();
        assert_ne!(config.alarms[0].id, config.alarms[1].id);
    }

    #[test]
    fn ids_are_unique() {
        let first = new_id("alarm");
        let second = new_id("alarm");
        assert_ne!(first, second);
        assert!(first.starts_with("alarm-"));
    }

    #[test]
    fn defaults_deserialize_from_empty_toml() {
        let config: Config = toml::from_str("").expect("empty config is valid");
        assert_eq!(config.version, CONFIG_VERSION);
        assert!(config.alarms.is_empty());
        assert_eq!(config.settings.volume, 70);
        assert_eq!(config.settings.snooze_minutes, 5);
    }
}
