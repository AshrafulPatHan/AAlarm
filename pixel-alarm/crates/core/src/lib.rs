//! Shared, dependency-light core for pixel-alarm.
//!
//! This crate deliberately contains no GUI, audio, async runtime or network
//! code. The daemon, the alarm window and the GUI all use it.

#![forbid(unsafe_code)]
#![deny(missing_debug_implementations)]

pub mod ipc;
pub mod model;
pub mod schedule;
pub mod storage;
pub mod worldtime;

pub use model::{
    default_timer_presets, new_id, Alarm, Config, Settings, Theme, TimerPreset, WorldClock,
    DAY_NAMES, TIMER_PRESET_MINUTES,
};
