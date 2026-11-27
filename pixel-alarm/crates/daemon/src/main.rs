//! `pixel-alarmd` — the tiny headless scheduling daemon.
//!
//! It has no GUI and links no audio crates. It loads `alarms.toml`, keeps the
//! absolute instant of the next event, wakes at least every 30 seconds to
//! re-check the wall clock (so suspend/resume and clock changes are handled),
//! and spawns `pixel-ring` when something is due.

#![forbid(unsafe_code)]

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::io::{self, BufRead, BufReader, Write};
use std::os::unix::net::UnixListener;
use std::path::PathBuf;
use std::process::{Child, Command};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::Duration;

use jiff::tz::TimeZone;
use jiff::Timestamp;
use pixel_alarm_core::ipc::{self, Request, Response};
use pixel_alarm_core::model::Config;
use pixel_alarm_core::schedule::{self, NextFire};
use pixel_alarm_core::storage::{self, StorageError};

const MAX_SLEEP_SECONDS: i64 = 30;

fn main() -> std::process::ExitCode {
    match run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("pixel-alarmd: {error}");
            std::process::ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), DaemonError> {
    let config_path = storage::config_path()?;
    let outcome = storage::load_or_init(&config_path)?;
    if let Some(warning) = &outcome.warning {
        eprintln!("pixel-alarmd: {warning}");
    }

    let socket = ipc::socket_path();
    let listener = ipc::prepare_listener(&socket)?;
    let (sender, receiver) = mpsc::channel();
    spawn_ipc_thread(listener, sender)?;

    let mut daemon = Daemon::new(config_path, outcome.config);
    let result = daemon.run(receiver);
    let _ = std::fs::remove_file(&socket);
    result
}

fn spawn_ipc_thread(
    listener: UnixListener,
    sender: Sender<(Request, Sender<Response>)>,
) -> Result<(), DaemonError> {
    std::thread::Builder::new()
        .name("pixel-alarm-ipc".to_owned())
        .stack_size(64 * 1024)
        .spawn(move || ipc_loop(listener, sender))
        .map(|_handle| ())
        .map_err(DaemonError::Io)
}

fn ipc_loop(listener: UnixListener, sender: Sender<(Request, Sender<Response>)>) {
    for incoming in listener.incoming() {
        let Ok(mut stream) = incoming else {
            continue;
        };
        let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
        let _ = stream.set_write_timeout(Some(Duration::from_millis(500)));

        let response = match stream.try_clone() {
            Ok(clone) => {
                let mut reader = BufReader::new(clone);
                let mut line = String::new();
                match reader.read_line(&mut line) {
                    Ok(0) => continue,
                    Ok(_) => match Request::parse(&line) {
                        Ok(request) => {
                            let (reply_sender, reply_receiver) = mpsc::channel();
                            if sender.send((request, reply_sender)).is_err() {
                                Response::Error("daemon is stopping".to_owned())
                            } else {
                                reply_receiver
                                    .recv_timeout(Duration::from_secs(2))
                                    .unwrap_or_else(|_| {
                                        Response::Error("request timed out".to_owned())
                                    })
                            }
                        }
                        Err(error) => Response::Error(error.to_string()),
                    },
                    Err(error) => Response::Error(format!("could not read request: {error}")),
                }
            }
            Err(error) => Response::Error(format!("could not read request: {error}")),
        };

        let _ = stream.write_all(response.encode().as_bytes());
        let _ = stream.write_all(b"\n");
        let _ = stream.flush();
    }
}

struct TimerJob {
    due: i64,
    tone: String,
    label: String,
}

struct Daemon {
    config_path: PathBuf,
    config: Config,
    tz: TimeZone,
    snoozes: HashMap<String, Timestamp>,
    /// The absolute instant the loop is waiting for. Keeping this across
    /// iterations is important: if the process wakes a second late, a fresh
    /// "strictly after now" scan would silently skip the alarm that just
    /// became due.
    next_alarm: Option<NextFire>,
    timer: Option<TimerJob>,
    children: Vec<Child>,
    /// One-shot alarms disabled by the daemon itself. Their snoozes stay alive.
    auto_disabled: HashSet<String>,
    logged_errors: HashSet<String>,
}

impl Daemon {
    fn new(config_path: PathBuf, config: Config) -> Self {
        Self {
            config_path,
            config,
            tz: TimeZone::system(),
            snoozes: HashMap::new(),
            next_alarm: None,
            timer: None,
            children: Vec::new(),
            auto_disabled: HashSet::new(),
            logged_errors: HashSet::new(),
        }
    }

    fn run(&mut self, receiver: Receiver<(Request, Sender<Response>)>) -> Result<(), DaemonError> {
        loop {
            self.reap_children();

            let now = Timestamp::now();
            let now_second = now.as_second();
            let timer_due = self.timer.as_ref().map(|job| job.due);

            if let Some(due) = timer_due {
                if due <= now_second {
                    self.fire_timer();
                    continue;
                }
            }
            if let Some(fire) = self.next_alarm.clone() {
                if fire.at.as_second() <= now_second {
                    self.next_alarm = None;
                    self.fire_alarm(&fire);
                    continue;
                }
            }

            if self.next_alarm.is_none() {
                let scan = schedule::next_fire(&self.config, now, &self.tz, &self.snoozes);
                for error in &scan.errors {
                    let key = error.to_string();
                    if self.logged_errors.insert(key) {
                        eprintln!("pixel-alarmd: {error}");
                    }
                }
                self.next_alarm = scan.next;
            }

            let next_due = min_deadline(
                self.next_alarm.as_ref().map(|fire| fire.at.as_second()),
                timer_due,
            );
            let sleep_seconds = next_due
                .map(|due| due.saturating_sub(now_second).clamp(1, MAX_SLEEP_SECONDS))
                .unwrap_or(MAX_SLEEP_SECONDS);
            let wait = Duration::from_secs(sleep_seconds.unsigned_abs());

            match receiver.recv_timeout(wait) {
                Ok((request, reply)) => {
                    let response = self.handle(request);
                    let _ = reply.send(response);
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Ok(()),
            }
        }
    }

    fn handle(&mut self, request: Request) -> Response {
        match request {
            Request::Ping => Response::Pong,
            Request::Reload => {
                self.next_alarm = None;
                match self.reload() {
                    Ok(()) => Response::Ok,
                    Err(error) => Response::Error(error.to_string()),
                }
            }
            Request::Status => self.status(),
            Request::Snooze { alarm_id, minutes } => {
                let response = self.snooze(&alarm_id, minutes);
                if matches!(response, Response::Ok) {
                    // The snooze can be earlier than the current deadline.
                    self.next_alarm = None;
                }
                response
            }
            Request::Timer { due, tone, label } => {
                self.timer = Some(TimerJob { due, tone, label });
                Response::Ok
            }
            Request::TimerCancel => {
                self.timer = None;
                Response::Ok
            }
        }
    }

    fn reload(&mut self) -> Result<(), StorageError> {
        let outcome = storage::load_or_init(&self.config_path)?;
        if let Some(warning) = &outcome.warning {
            eprintln!("pixel-alarmd: {warning}");
        }
        self.config = outcome.config;
        self.tz = TimeZone::system();
        self.logged_errors.clear();

        let config = &self.config;
        let auto_disabled = &self.auto_disabled;
        self.snoozes.retain(|id, _| {
            config
                .alarm(id)
                .is_some_and(|alarm| alarm.enabled || auto_disabled.contains(id))
        });
        let config = &self.config;
        self.auto_disabled.retain(|id| {
            config
                .alarm(id)
                .is_some_and(|alarm| !alarm.enabled && alarm.is_one_shot())
        });
        Ok(())
    }

    fn status(&self) -> Response {
        let now = Timestamp::now();
        let scan = schedule::next_fire(&self.config, now, &self.tz, &self.snoozes);
        let next = min_deadline(
            scan.next.map(|fire| fire.at.as_second()),
            self.timer.as_ref().map(|job| job.due),
        );
        Response::Status {
            next,
            alarms: self.config.enabled_alarm_count(),
            timers: usize::from(self.timer.is_some()),
        }
    }

    fn snooze(&mut self, alarm_id: &str, minutes: u32) -> Response {
        if self.config.alarm(alarm_id).is_none() {
            return Response::Error(format!("unknown alarm {alarm_id:?}"));
        }
        match schedule::snooze_until(Timestamp::now(), minutes) {
            Ok(at) => {
                self.snoozes.insert(alarm_id.to_owned(), at);
                Response::Ok
            }
            Err(error) => Response::Error(error.to_string()),
        }
    }

    fn fire_alarm(&mut self, fire: &NextFire) {
        let Some(alarm) = self.config.alarm(&fire.alarm_id).cloned() else {
            return;
        };
        let snooze_minutes = alarm.snooze_minutes_or(self.config.settings.snooze_minutes);

        if fire.snooze {
            self.snoozes.remove(&fire.alarm_id);
        } else if alarm.is_one_shot() {
            self.disable_one_shot(&alarm.id);
        }

        let summary = if fire.snooze {
            format!("Snoozed alarm: {}", alarm.label)
        } else {
            format!("Alarm: {}", alarm.label)
        };
        let body = if alarm.note.trim().is_empty() {
            format!(
                "{:02}:{:02} · {}",
                alarm.hour,
                alarm.minute,
                alarm.repeat_summary()
            )
        } else {
            format!(
                "{:02}:{:02} · {}\n{}",
                alarm.hour,
                alarm.minute,
                alarm.repeat_summary(),
                alarm.note
            )
        };
        self.notify(&summary, &body);

        let snooze = snooze_minutes.to_string();
        self.spawn_ring(&["--alarm", alarm.id.as_str(), "--snooze", snooze.as_str()]);
    }

    fn disable_one_shot(&mut self, alarm_id: &str) {
        let changed = if let Some(alarm) = self.config.alarm_mut(alarm_id) {
            if alarm.is_one_shot() && alarm.enabled {
                alarm.enabled = false;
                true
            } else {
                false
            }
        } else {
            false
        };
        if changed {
            self.auto_disabled.insert(alarm_id.to_owned());
            if let Err(error) = storage::save_config(&self.config_path, &self.config) {
                eprintln!("pixel-alarmd: could not persist one-shot alarm state: {error}");
            }
        }
    }

    fn fire_timer(&mut self) {
        let Some(job) = self.timer.take() else {
            return;
        };
        let label = if job.label.trim().is_empty() {
            "Timer".to_owned()
        } else {
            job.label.clone()
        };
        self.notify(
            &format!("Timer finished: {label}"),
            "Your countdown has ended.",
        );
        self.spawn_ring(&[
            "--timer",
            "--tone",
            job.tone.as_str(),
            "--label",
            label.as_str(),
        ]);
    }

    fn spawn_ring(&mut self, args: &[&str]) {
        let program = ring_program();
        match Command::new(&program).args(args).spawn() {
            Ok(child) => self.children.push(child),
            Err(error) => {
                eprintln!(
                    "pixel-alarmd: could not start {} ({error}); notification only",
                    program.display()
                );
            }
        }
    }

    fn notify(&mut self, summary: &str, body: &str) {
        let child = Command::new("notify-send")
            .arg("--app-name=pixel-alarm")
            .arg("--urgency=critical")
            .arg("--icon=alarm")
            .arg(summary)
            .arg(body)
            .spawn();
        match child {
            Ok(child) => self.children.push(child),
            Err(_) => {
                // A desktop notification is a bonus; the popup is mandatory.
            }
        }
    }

    fn reap_children(&mut self) {
        self.children
            .retain_mut(|child| !matches!(child.try_wait(), Ok(Some(_))));
    }
}

fn ring_program() -> PathBuf {
    if let Some(path) = std::env::var_os("PIXEL_RING") {
        return PathBuf::from(path);
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            for candidate in [
                dir.join("pixel-ring"),
                dir.join("../lib/pixel-alarm/pixel-ring"),
                dir.join("../../ring/pixel-ring"),
            ] {
                if candidate.is_file() {
                    return candidate;
                }
            }
        }
    }
    PathBuf::from("pixel-ring")
}

fn min_deadline(left: Option<i64>, right: Option<i64>) -> Option<i64> {
    match (left, right) {
        (Some(left), Some(right)) => Some(left.min(right)),
        (Some(value), None) | (None, Some(value)) => Some(value),
        (None, None) => None,
    }
}

#[derive(Debug)]
enum DaemonError {
    Storage(StorageError),
    Ipc(ipc::IpcError),
    Io(io::Error),
}

impl fmt::Display for DaemonError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Storage(error) => write!(f, "{error}"),
            Self::Ipc(error) => write!(f, "{error}"),
            Self::Io(error) => write!(f, "I/O error: {error}"),
        }
    }
}

impl std::error::Error for DaemonError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Storage(error) => Some(error),
            Self::Ipc(error) => Some(error),
            Self::Io(error) => Some(error),
        }
    }
}

impl From<StorageError> for DaemonError {
    fn from(value: StorageError) -> Self {
        Self::Storage(value)
    }
}

impl From<ipc::IpcError> for DaemonError {
    fn from(value: ipc::IpcError) -> Self {
        Self::Ipc(value)
    }
}
