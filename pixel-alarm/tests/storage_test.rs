//! Workspace-level integration tests for atomic storage and recovery.

use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use pixel_alarm_core::model::{Alarm, Config, Settings, Theme};
use pixel_alarm_core::storage::{load_config, load_or_init, save_config, CONFIG_FILE};

fn temp_dir(tag: &str) -> PathBuf {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock after epoch")
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "pixel-alarm-it-{tag}-{}-{stamp}",
        std::process::id()
    ));
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

#[test]
fn storage_round_trip_preserves_every_field() {
    let dir = temp_dir("roundtrip");
    let path = dir.join(CONFIG_FILE);
    let config = Config {
        alarms: vec![Alarm {
            label: "Gym".to_owned(),
            hour: 6,
            minute: 15,
            days: 0b001_0101,
            note: "Pack shoes".to_owned(),
            tone: "rooster".to_owned(),
            snooze_minutes: Some(10),
            ..Alarm::default()
        }],
        settings: Settings {
            theme: Theme::Light,
            volume: 33,
            snooze_minutes: 8,
            use_24h: false,
            show_seconds: false,
            default_tone: "bell".to_owned(),
        },
        ..Config::default()
    };

    save_config(&path, &config).expect("save");
    let loaded = load_config(&path).expect("load");
    assert_eq!(loaded.config, config);
    assert!(!loaded.created);
    assert!(loaded.warning.is_none());

    fs::remove_dir_all(dir).expect("cleanup");
}

#[test]
fn corrupt_file_is_preserved_and_replaced() {
    let dir = temp_dir("corrupt");
    let path = dir.join(CONFIG_FILE);
    fs::write(&path, "[alarms\nbroken").expect("write corrupt");

    let outcome = load_config(&path).expect("recover");
    assert!(outcome.created);
    assert!(outcome.warning.is_some());
    let backup = outcome.backup.expect("backup");
    assert!(backup.exists());
    assert_eq!(
        fs::read_to_string(&backup).expect("read backup"),
        "[alarms\nbroken"
    );
    assert!(path.exists());
    assert!(load_config(&path).expect("reload").config.alarms.is_empty());

    fs::remove_dir_all(dir).expect("cleanup");
}

#[test]
fn load_or_init_creates_a_readable_default() {
    let dir = temp_dir("init");
    let path = dir.join(CONFIG_FILE);
    let outcome = load_or_init(&path).expect("init");
    assert!(outcome.created);
    assert!(path.exists());
    let again = load_config(&path).expect("reload");
    assert!(!again.created);
    assert_eq!(again.config, outcome.config);

    fs::remove_dir_all(dir).expect("cleanup");
}
