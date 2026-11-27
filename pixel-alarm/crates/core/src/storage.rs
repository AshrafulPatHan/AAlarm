//! Configuration persistence and alarm-tone discovery.
//!
//! Writes are atomic: the complete document is written to a temporary file in
//! the same directory, fsynced, and renamed over the destination. A corrupt
//! `alarms.toml` is moved aside (never silently destroyed) and a fresh default
//! document is created.

use std::collections::BTreeSet;
use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use directories::ProjectDirs;

use crate::model::Config;

pub const APP_DIR: &str = "pixel-alarm";
pub const CONFIG_FILE: &str = "alarms.toml";
pub const BUILTIN_TONES: [&str; 4] = ["beep", "chiptune", "bell", "rooster"];
const TONE_EXTENSIONS: [&str; 2] = ["ogg", "wav"];

#[derive(Debug)]
pub enum StorageError {
    Io(io::Error),
    NoConfigDir,
    NoDataDir,
    Parse(String),
    Serialize(String),
}

impl fmt::Display for StorageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(f, "filesystem error: {error}"),
            Self::NoConfigDir => write!(f, "could not determine the XDG config directory"),
            Self::NoDataDir => write!(f, "could not determine the XDG data directory"),
            Self::Parse(message) => write!(f, "invalid alarms.toml: {message}"),
            Self::Serialize(message) => write!(f, "could not serialize configuration: {message}"),
        }
    }
}

impl std::error::Error for StorageError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            _ => None,
        }
    }
}

impl From<io::Error> for StorageError {
    fn from(value: io::Error) -> Self {
        Self::Io(value)
    }
}

#[derive(Debug)]
pub struct LoadOutcome {
    pub config: Config,
    /// Set when a corrupt file was moved aside.
    pub backup: Option<PathBuf>,
    /// True when no usable file existed and a default was created.
    pub created: bool,
    /// Human-readable warning suitable for the GUI status bar.
    pub warning: Option<String>,
}

pub fn project_dirs() -> Result<ProjectDirs, StorageError> {
    ProjectDirs::from("", "", APP_DIR).ok_or(StorageError::NoConfigDir)
}

pub fn config_path() -> Result<PathBuf, StorageError> {
    Ok(project_dirs()?.config_dir().join(CONFIG_FILE))
}

pub fn config_dir() -> Result<PathBuf, StorageError> {
    Ok(project_dirs()?.config_dir().to_path_buf())
}

pub fn user_data_dir() -> Result<PathBuf, StorageError> {
    Ok(project_dirs()?.data_dir().to_path_buf())
}

pub fn user_sounds_dir() -> Result<PathBuf, StorageError> {
    Ok(user_data_dir()?.join("sounds"))
}

pub fn ensure_user_sounds_dir() -> Result<PathBuf, StorageError> {
    let dir = user_sounds_dir()?;
    fs::create_dir_all(&dir)?;
    Ok(dir)
}

pub fn system_sounds_dir() -> PathBuf {
    PathBuf::from("/usr/share/pixel-alarm/sounds")
}

/// Development / portable checkout locations, in lookup order.
pub fn dev_sounds_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(root) = std::env::var_os("PIXEL_ALARM_ASSETS") {
        dirs.push(PathBuf::from(root).join("sounds"));
    }
    dirs.push(PathBuf::from("assets/sounds"));
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            dirs.push(parent.join("assets/sounds"));
            dirs.push(parent.join("../assets/sounds"));
            dirs.push(parent.join("../../assets/sounds"));
        }
    }
    dirs
}

/// Tone lookup order: user, system, development assets.
pub fn tone_search_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(dir) = user_sounds_dir() {
        dirs.push(dir);
    }
    dirs.push(system_sounds_dir());
    dirs.extend(dev_sounds_dirs());
    let mut seen = BTreeSet::new();
    dirs.retain(|dir| seen.insert(dir.clone()));
    dirs
}

/// Load a config, recovering from syntax/type corruption.
///
/// Missing files are reported with `created = true`; call [`load_or_init`] if
/// the caller wants the default document written immediately.
pub fn load_config(path: &Path) -> Result<LoadOutcome, StorageError> {
    match fs::read_to_string(path) {
        Ok(text) => match toml::from_str::<Config>(&text) {
            Ok(mut config) => {
                config.normalize();
                Ok(LoadOutcome {
                    config,
                    backup: None,
                    created: false,
                    warning: None,
                })
            }
            Err(error) => {
                let backup = unique_backup_path(path);
                fs::rename(path, &backup)?;
                let config = Config::default();
                save_config(path, &config)?;
                Ok(LoadOutcome {
                    config,
                    backup: Some(backup),
                    created: true,
                    warning: Some(format!(
                        "alarms.toml was corrupt ({error}); the old file was backed up and a fresh one was created"
                    )),
                })
            }
        },
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(LoadOutcome {
            config: Config::default(),
            backup: None,
            created: true,
            warning: None,
        }),
        Err(error) => Err(StorageError::Io(error)),
    }
}

/// Load a config, creating the default document when the file is missing.
pub fn load_or_init(path: &Path) -> Result<LoadOutcome, StorageError> {
    let outcome = load_config(path)?;
    if outcome.created {
        save_config(path, &outcome.config)?;
    }
    Ok(outcome)
}

/// Atomically write the configuration.
pub fn save_config(path: &Path, config: &Config) -> Result<(), StorageError> {
    let text = toml::to_string_pretty(config)
        .map_err(|error| StorageError::Serialize(error.to_string()))?;
    let parent = match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    };
    fs::create_dir_all(parent)?;

    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(CONFIG_FILE);
    let temp = create_temp_file(parent, file_name)?;

    let write_result = (|| -> io::Result<()> {
        let mut file = temp.1;
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        Ok(())
    })();

    if let Err(error) = write_result {
        let _ = fs::remove_file(&temp.0);
        return Err(StorageError::Io(error));
    }

    if let Err(error) = fs::rename(&temp.0, path) {
        let _ = fs::remove_file(&temp.0);
        return Err(StorageError::Io(error));
    }
    sync_directory(parent)?;
    Ok(())
}

/// Convenience wrapper for the standard XDG path.
pub fn save_default_config(config: &Config) -> Result<PathBuf, StorageError> {
    let path = config_path()?;
    save_config(&path, config)?;
    Ok(path)
}

fn create_temp_file(parent: &Path, file_name: &str) -> Result<(PathBuf, File), StorageError> {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let pid = std::process::id();
    for _ in 0..100 {
        let count = COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = parent.join(format!(".{file_name}.tmp-{pid}-{count}"));
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        match options.open(&path) {
            Ok(file) => return Ok((path, file)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(StorageError::Io(error)),
        }
    }
    Err(StorageError::Io(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "could not create a unique temporary config file",
    )))
}

fn sync_directory(path: &Path) -> Result<(), StorageError> {
    let dir = File::open(path)?;
    dir.sync_all()?;
    Ok(())
}

fn unique_backup_path(path: &Path) -> PathBuf {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0);
    let base = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(CONFIG_FILE);
    for suffix in 0..1_000 {
        let name = if suffix == 0 {
            format!("{base}.corrupt-{stamp}")
        } else {
            format!("{base}.corrupt-{stamp}-{suffix}")
        };
        let candidate = path.with_file_name(name);
        if !candidate.exists() {
            return candidate;
        }
    }
    path.with_file_name(format!("{base}.corrupt-{stamp}-fallback"))
}

/// Reject path traversal and control characters in tone names.
pub fn is_safe_tone_name(name: &str) -> bool {
    !name.is_empty()
        && name.chars().count() <= 128
        && name != "."
        && name != ".."
        && !name
            .chars()
            .any(|ch| ch == '/' || ch == '\\' || ch == '\0' || ch.is_control())
}

/// Resolve a tone stem (without extension) to an existing file.
pub fn resolve_tone(name: &str) -> Option<PathBuf> {
    if !is_safe_tone_name(name) {
        return None;
    }
    for dir in tone_search_dirs() {
        for extension in TONE_EXTENSIONS {
            let candidate = dir.join(format!("{name}.{extension}"));
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

/// Built-ins plus user/system/development `.ogg` and `.wav` files.
pub fn available_tones() -> Vec<String> {
    let mut tones: BTreeSet<String> = BUILTIN_TONES
        .iter()
        .map(|name| (*name).to_owned())
        .collect();
    for dir in tone_search_dirs() {
        let Ok(entries) = fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let extension = path
                .extension()
                .and_then(|value| value.to_str())
                .unwrap_or_default();
            if !TONE_EXTENSIONS
                .iter()
                .any(|candidate| extension.eq_ignore_ascii_case(candidate))
            {
                continue;
            }
            if let Some(stem) = path.file_stem().and_then(|value| value.to_str()) {
                if is_safe_tone_name(stem) {
                    tones.insert(stem.to_owned());
                }
            }
        }
    }
    tones.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Alarm, Settings, Theme, WorldClock};
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(tag: &str) -> PathBuf {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock after epoch")
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("pixel-alarm-{tag}-{}-{stamp}", std::process::id()));
        fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    fn sample_config() -> Config {
        Config {
            alarms: vec![Alarm {
                label: "Wake up".to_owned(),
                note: "Drink water\nStretch".to_owned(),
                hour: 6,
                minute: 45,
                days: 0b001_1111,
                tone: "chiptune".to_owned(),
                snooze_minutes: Some(9),
                ..Alarm::default()
            }],
            world_clocks: vec![WorldClock::new("Tokyo", "Asia/Tokyo")],
            settings: Settings {
                theme: Theme::Light,
                volume: 42,
                snooze_minutes: 7,
                use_24h: false,
                show_seconds: false,
                default_tone: "bell".to_owned(),
            },
            ..Config::default()
        }
    }

    #[test]
    fn round_trip_preserves_data() {
        let dir = temp_dir("roundtrip");
        let path = dir.join(CONFIG_FILE);
        let config = sample_config();
        save_config(&path, &config).expect("save");
        let loaded = load_config(&path).expect("load");
        assert!(!loaded.created);
        assert!(loaded.backup.is_none());
        assert_eq!(loaded.config, config);
        let leftovers: Vec<_> = fs::read_dir(&dir)
            .expect("read dir")
            .flatten()
            .filter(|entry| entry.file_name().to_string_lossy().contains(".tmp-"))
            .collect();
        assert!(leftovers.is_empty());
        fs::remove_dir_all(dir).expect("cleanup");
    }

    #[test]
    fn overwrite_is_atomic_and_complete() {
        let dir = temp_dir("overwrite");
        let path = dir.join(CONFIG_FILE);
        save_config(&path, &Config::default()).expect("initial save");
        let config = sample_config();
        save_config(&path, &config).expect("second save");
        let text = fs::read_to_string(&path).expect("read");
        assert!(text.contains("Wake up"));
        assert!(toml::from_str::<Config>(&text).is_ok());
        fs::remove_dir_all(dir).expect("cleanup");
    }

    #[test]
    fn corrupt_file_is_backed_up_and_replaced() {
        let dir = temp_dir("corrupt");
        let path = dir.join(CONFIG_FILE);
        fs::write(&path, "this is not = valid toml [[[").expect("write corrupt");
        let outcome = load_config(&path).expect("recovery succeeds");
        assert!(outcome.created);
        assert!(outcome.warning.is_some());
        let backup = outcome.backup.expect("backup path");
        assert!(backup.exists());
        assert_eq!(
            fs::read_to_string(&backup).expect("read backup"),
            "this is not = valid toml [[["
        );
        assert!(path.exists());
        let loaded = load_config(&path).expect("fresh config loads");
        assert!(loaded.config.alarms.is_empty());
        fs::remove_dir_all(dir).expect("cleanup");
    }

    #[test]
    fn missing_file_reports_created() {
        let dir = temp_dir("missing");
        let path = dir.join(CONFIG_FILE);
        let outcome = load_config(&path).expect("missing is not an error");
        assert!(outcome.created);
        assert!(outcome.backup.is_none());
        assert!(!path.exists());
        fs::remove_dir_all(dir).expect("cleanup");
    }

    #[test]
    fn tone_names_reject_traversal() {
        assert!(is_safe_tone_name("beep"));
        assert!(is_safe_tone_name("my tone_2"));
        assert!(!is_safe_tone_name("../beep"));
        assert!(!is_safe_tone_name("a/b"));
        assert!(!is_safe_tone_name(".."));
        assert!(!is_safe_tone_name(""));
    }
}
