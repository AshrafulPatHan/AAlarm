//! Newline-delimited, tab-separated protocol over a Unix socket.
//!
//! The protocol is intentionally tiny and human-debuggable with `socat`:
//!
//! ```text
//! ping
//! reload
//! status
//! snooze\t<alarm-id>\t<minutes>
//! timer\t<unix-due-second>\t<tone>\t<label>
//! timer-cancel
//! ```
//!
//! Replies are `ok`, `pong`, `error\t<message>` or
//! `status\t<next|- >\t<alarms>\t<timers>`.

use std::fmt;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::storage::is_safe_tone_name;

pub const SOCKET_NAME: &str = "pixel-alarm.sock";
pub const MAX_FIELD_CHARS: usize = 160;
const IO_TIMEOUT: Duration = Duration::from_millis(800);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    Ping,
    Reload,
    Status,
    Snooze {
        alarm_id: String,
        minutes: u32,
    },
    Timer {
        due: i64,
        tone: String,
        label: String,
    },
    TimerCancel,
}

impl Request {
    pub fn encode(&self) -> String {
        match self {
            Self::Ping => "ping".to_owned(),
            Self::Reload => "reload".to_owned(),
            Self::Status => "status".to_owned(),
            Self::Snooze { alarm_id, minutes } => format!(
                "snooze\t{}\t{}",
                clean_field(alarm_id, 80),
                (*minutes).clamp(1, 1_440)
            ),
            Self::Timer { due, tone, label } => format!(
                "timer\t{due}\t{}\t{}",
                clean_field(tone, 128),
                clean_field(label, MAX_FIELD_CHARS)
            ),
            Self::TimerCancel => "timer-cancel".to_owned(),
        }
    }

    pub fn parse(line: &str) -> Result<Self, IpcError> {
        let line = line.trim_end_matches(['\r', '\n']);
        let fields: Vec<&str> = line.split('\t').collect();
        match fields.first().copied() {
            Some("ping") if fields.len() == 1 => Ok(Self::Ping),
            Some("reload") if fields.len() == 1 => Ok(Self::Reload),
            Some("status") if fields.len() == 1 => Ok(Self::Status),
            Some("timer-cancel") if fields.len() == 1 => Ok(Self::TimerCancel),
            Some("snooze") if fields.len() == 3 => {
                let alarm_id = fields[1].trim();
                if alarm_id.is_empty() {
                    return Err(IpcError::Protocol("snooze needs an alarm id".to_owned()));
                }
                let minutes = fields[2]
                    .trim()
                    .parse::<u32>()
                    .map_err(|_| IpcError::Protocol("invalid snooze minutes".to_owned()))?;
                if !(1..=1_440).contains(&minutes) {
                    return Err(IpcError::Protocol(
                        "snooze minutes must be 1..=1440".to_owned(),
                    ));
                }
                Ok(Self::Snooze {
                    alarm_id: clean_field(alarm_id, 80),
                    minutes,
                })
            }
            Some("timer") if fields.len() == 4 => {
                let due = fields[1]
                    .trim()
                    .parse::<i64>()
                    .map_err(|_| IpcError::Protocol("invalid timer deadline".to_owned()))?;
                if due <= 0 {
                    return Err(IpcError::Protocol(
                        "timer deadline must be a positive Unix second".to_owned(),
                    ));
                }
                let tone = clean_field(fields[2], 128);
                let tone = if tone.is_empty() {
                    "beep".to_owned()
                } else if is_safe_tone_name(&tone) {
                    tone
                } else {
                    return Err(IpcError::Protocol("unsafe tone name".to_owned()));
                };
                let label = clean_field(fields[3], MAX_FIELD_CHARS);
                Ok(Self::Timer { due, tone, label })
            }
            Some(other) => Err(IpcError::Protocol(format!(
                "unknown or malformed request {other:?}"
            ))),
            None => Err(IpcError::Protocol("empty request".to_owned())),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Response {
    Ok,
    Pong,
    Status {
        next: Option<i64>,
        alarms: usize,
        timers: usize,
    },
    Error(String),
}

impl Response {
    pub fn encode(&self) -> String {
        match self {
            Self::Ok => "ok".to_owned(),
            Self::Pong => "pong".to_owned(),
            Self::Status {
                next,
                alarms,
                timers,
            } => {
                let next = next
                    .map(|value| value.to_string())
                    .unwrap_or_else(|| "-".to_owned());
                format!("status\t{next}\t{alarms}\t{timers}")
            }
            Self::Error(message) => format!("error\t{}", clean_field(message, 300)),
        }
    }

    pub fn parse(line: &str) -> Result<Self, IpcError> {
        let line = line.trim_end_matches(['\r', '\n']);
        let fields: Vec<&str> = line.split('\t').collect();
        match fields.first().copied() {
            Some("ok") if fields.len() == 1 => Ok(Self::Ok),
            Some("pong") if fields.len() == 1 => Ok(Self::Pong),
            Some("error") if fields.len() >= 2 => Ok(Self::Error(fields[1..].join(" "))),
            Some("status") if fields.len() == 4 => {
                let next =
                    match fields[1].trim() {
                        "-" | "" => None,
                        value => Some(value.parse::<i64>().map_err(|_| {
                            IpcError::Protocol("invalid status deadline".to_owned())
                        })?),
                    };
                let alarms = fields[2]
                    .trim()
                    .parse::<usize>()
                    .map_err(|_| IpcError::Protocol("invalid alarm count".to_owned()))?;
                let timers = fields[3]
                    .trim()
                    .parse::<usize>()
                    .map_err(|_| IpcError::Protocol("invalid timer count".to_owned()))?;
                Ok(Self::Status {
                    next,
                    alarms,
                    timers,
                })
            }
            Some(other) => Err(IpcError::Protocol(format!(
                "unknown or malformed response {other:?}"
            ))),
            None => Err(IpcError::Protocol("empty response".to_owned())),
        }
    }
}

#[derive(Debug)]
pub enum IpcError {
    Io(io::Error),
    Protocol(String),
    AlreadyRunning,
}

impl fmt::Display for IpcError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(f, "socket error: {error}"),
            Self::Protocol(message) => write!(f, "protocol error: {message}"),
            Self::AlreadyRunning => write!(f, "another pixel-alarmd is already listening"),
        }
    }
}

impl std::error::Error for IpcError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            _ => None,
        }
    }
}

impl From<io::Error> for IpcError {
    fn from(value: io::Error) -> Self {
        Self::Io(value)
    }
}

/// `$XDG_RUNTIME_DIR/pixel-alarm.sock`, with a per-user `/tmp` fallback for
/// environments that do not set `XDG_RUNTIME_DIR`.
pub fn socket_path() -> PathBuf {
    if let Some(dir) = std::env::var_os("XDG_RUNTIME_DIR") {
        if !dir.is_empty() {
            return PathBuf::from(dir).join(SOCKET_NAME);
        }
    }
    let user = std::env::var("USER")
        .unwrap_or_else(|_| "user".to_owned())
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric() || *ch == '-' || *ch == '_')
        .take(32)
        .collect::<String>();
    let user = if user.is_empty() {
        "user".to_owned()
    } else {
        user
    };
    std::env::temp_dir().join(format!("pixel-alarm-{user}.sock"))
}

/// Bind the daemon socket, removing a stale socket if the previous daemon
/// exited without cleaning up.
pub fn prepare_listener(path: &Path) -> Result<std::os::unix::net::UnixListener, IpcError> {
    use std::os::unix::fs::{FileTypeExt, PermissionsExt};

    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    if path.exists() {
        let metadata = std::fs::symlink_metadata(path)?;
        if !metadata.file_type().is_socket() {
            return Err(IpcError::Protocol(format!(
                "refusing to replace non-socket {}",
                path.display()
            )));
        }
        match std::os::unix::net::UnixStream::connect(path) {
            Ok(_) => return Err(IpcError::AlreadyRunning),
            Err(_) => std::fs::remove_file(path)?,
        }
    }
    let listener = std::os::unix::net::UnixListener::bind(path)?;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    Ok(listener)
}

pub fn send_request(request: &Request) -> Result<Response, IpcError> {
    send_request_to(&socket_path(), request)
}

pub fn send_request_to(path: &Path, request: &Request) -> Result<Response, IpcError> {
    use std::os::unix::net::UnixStream;

    let mut stream = UnixStream::connect(path)?;
    stream.set_read_timeout(Some(IO_TIMEOUT))?;
    stream.set_write_timeout(Some(IO_TIMEOUT))?;
    stream.write_all(request.encode().as_bytes())?;
    stream.write_all(b"\n")?;
    stream.shutdown(std::net::Shutdown::Write)?;

    let mut response = String::new();
    stream.read_to_string(&mut response)?;
    if response.trim().is_empty() {
        return Err(IpcError::Protocol(
            "daemon closed without a reply".to_owned(),
        ));
    }
    Response::parse(response.lines().next().unwrap_or_default())
}

pub fn is_daemon_running() -> bool {
    matches!(send_request(&Request::Ping), Ok(Response::Pong))
}

fn clean_field(value: &str, max_chars: usize) -> String {
    value
        .chars()
        .map(|ch| {
            if ch == '\t' || ch.is_control() {
                ' '
            } else {
                ch
            }
        })
        .take(max_chars)
        .collect::<String>()
        .trim()
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_round_trip() {
        let requests = vec![
            Request::Ping,
            Request::Reload,
            Request::Status,
            Request::TimerCancel,
            Request::Snooze {
                alarm_id: "alarm-1".to_owned(),
                minutes: 9,
            },
            Request::Timer {
                due: 1_800_000_000,
                tone: "chiptune".to_owned(),
                label: "Tea".to_owned(),
            },
        ];
        for request in requests {
            let encoded = request.encode();
            assert!(!encoded.contains('\n'));
            assert_eq!(Request::parse(&encoded).expect("parse"), request);
        }
    }

    #[test]
    fn responses_round_trip() {
        let responses = vec![
            Response::Ok,
            Response::Pong,
            Response::Status {
                next: Some(1_800_000_000),
                alarms: 3,
                timers: 1,
            },
            Response::Status {
                next: None,
                alarms: 0,
                timers: 0,
            },
            Response::Error("bad request".to_owned()),
        ];
        for response in responses {
            let encoded = response.encode();
            assert_eq!(Response::parse(&encoded).expect("parse"), response);
        }
    }

    #[test]
    fn malformed_requests_are_rejected() {
        for line in [
            "",
            "wat",
            "ping\textra",
            "snooze",
            "snooze\tid\t0",
            "snooze\tid\t2000",
            "timer\t0\tbeep\tx",
            "timer\t1\t../evil\tx",
            "timer\t1\tbeep",
        ] {
            assert!(Request::parse(line).is_err(), "accepted {line:?}");
        }
    }

    #[test]
    fn labels_cannot_inject_protocol_fields() {
        let request = Request::Timer {
            due: 1_800_000_000,
            tone: "beep".to_owned(),
            label: "hello\nreload\tworld".to_owned(),
        };
        let encoded = request.encode();
        assert_eq!(encoded.lines().count(), 1);
        match Request::parse(&encoded).expect("parse") {
            Request::Timer { label, .. } => assert_eq!(label, "hello reload world"),
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn socket_path_is_per_user() {
        let path = socket_path();
        assert_eq!(
            path.file_name().and_then(|name| name.to_str()),
            Some(SOCKET_NAME)
        );
    }
}
