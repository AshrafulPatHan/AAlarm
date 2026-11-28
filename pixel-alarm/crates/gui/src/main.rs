//! `pixel-alarm` — the reactive egui GUI.
//!
//! The GUI never blocks on I/O: saves and socket commands run on a small
//! background worker, and the UI requests exactly one repaint per second for
//! the live clock and countdown.

#![forbid(unsafe_code)]

mod tabs;
mod theme;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant, SystemTime};

use eframe::egui;
use jiff::tz::TimeZone;
use jiff::Timestamp;
use pixel_alarm_core::ipc::{self, Request, Response};
use pixel_alarm_core::model::{Config, Theme};
use pixel_alarm_core::schedule;
use pixel_alarm_core::storage;
use pixel_alarm_core::worldtime;

use theme::Palette;

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([480.0, 640.0])
            .with_min_inner_size([360.0, 480.0])
            .with_resizable(true)
            .with_title("pixel-alarm"),
        ..Default::default()
    };
    eframe::run_native(
        "pixel-alarm",
        options,
        Box::new(|cc| {
            theme::install_fonts(&cc.egui_ctx);
            Ok(Box::new(App::new(cc)))
        }),
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tab {
    Clock,
    Alarms,
    Timer,
    Calendar,
    Notes,
    World,
}

impl Tab {
    const ALL: [Tab; 6] = [
        Tab::Clock,
        Tab::Alarms,
        Tab::Timer,
        Tab::Calendar,
        Tab::Notes,
        Tab::World,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::Clock => "Clock",
            Self::Alarms => "Alarms",
            Self::Timer => "Timer",
            Self::Calendar => "Calendar",
            Self::Notes => "Notes",
            Self::World => "World",
        }
    }

    fn shortcut(self) -> &'static str {
        match self {
            Self::Clock => "Ctrl+1",
            Self::Alarms => "Ctrl+2",
            Self::Timer => "Ctrl+3",
            Self::Calendar => "Ctrl+4",
            Self::Notes => "Ctrl+5",
            Self::World => "Ctrl+6",
        }
    }
}

pub(crate) enum Job {
    Save(Config),
    Status,
    Command(Request),
}

pub(crate) enum Outcome {
    Saved(Result<(), String>),
    Status(Result<Response, String>),
    Command(Result<Response, String>),
}

pub(crate) struct PersistWorker {
    sender: Sender<Job>,
    receiver: Receiver<Outcome>,
}

impl PersistWorker {
    fn new(config_path: PathBuf) -> Self {
        let (sender, jobs) = mpsc::channel::<Job>();
        let (outcomes, receiver) = mpsc::channel::<Outcome>();
        let spawn = std::thread::Builder::new()
            .name("pixel-alarm-io".to_owned())
            .stack_size(256 * 1024)
            .spawn(move || worker_loop(config_path, jobs, outcomes));
        if let Err(error) = spawn {
            eprintln!("pixel-alarm: could not start I/O worker: {error}");
        }
        Self { sender, receiver }
    }

    pub(crate) fn send(&self, job: Job) {
        let _ = self.sender.send(job);
    }
}

fn worker_loop(config_path: PathBuf, jobs: Receiver<Job>, outcomes: Sender<Outcome>) {
    while let Ok(job) = jobs.recv() {
        match job {
            Job::Save(config) => {
                let saved =
                    storage::save_config(&config_path, &config).map_err(|error| error.to_string());
                if saved.is_ok() {
                    let _ = ipc::send_request(&Request::Reload);
                }
                if outcomes.send(Outcome::Saved(saved)).is_err() {
                    return;
                }
            }
            Job::Status => {
                let status = ipc::send_request(&Request::Status).map_err(|error| error.to_string());
                if outcomes.send(Outcome::Status(status)).is_err() {
                    return;
                }
            }
            Job::Command(request) => {
                let result = ipc::send_request(&request).map_err(|error| error.to_string());
                if outcomes.send(Outcome::Command(result)).is_err() {
                    return;
                }
            }
        }
    }
}

pub(crate) struct App {
    pub(crate) config: Config,
    pub(crate) config_path: PathBuf,
    pub(crate) tones: Vec<String>,
    pub(crate) tab: Tab,
    pub(crate) palette: Palette,
    applied_theme: Option<Theme>,
    pub(crate) persist: PersistWorker,
    pub(crate) daemon_online: Option<bool>,
    pub(crate) daemon_next: Option<i64>,
    pub(crate) save_message: String,
    pub(crate) warning: Option<String>,
    dirty_since: Option<Instant>,
    last_status: Instant,
    config_mtime: Option<SystemTime>,
    pub(crate) alarms: tabs::alarms::AlarmsState,
    pub(crate) timer: tabs::timer::TimerState,
    pub(crate) calendar: tabs::calendar::CalendarState,
    pub(crate) world: tabs::world::WorldState,
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let config_path = storage::config_path().unwrap_or_else(|_| PathBuf::from("alarms.toml"));
        let (config, warning) = match storage::load_or_init(&config_path) {
            Ok(outcome) => (outcome.config, outcome.warning),
            Err(error) => (
                Config::default(),
                Some(format!("Could not load alarms.toml: {error}")),
            ),
        };
        let tones = storage::available_tones();
        let config_mtime = std::fs::metadata(&config_path)
            .and_then(|metadata| metadata.modified())
            .ok();
        let initial_theme = config.settings.theme;
        let palette = Palette::for_theme(initial_theme);
        theme::apply(&cc.egui_ctx, initial_theme);

        let persist = PersistWorker::new(config_path.clone());
        persist.send(Job::Status);

        Self {
            alarms: tabs::alarms::AlarmsState::default(),
            timer: tabs::timer::TimerState::new(&config),
            calendar: tabs::calendar::CalendarState::new(&config),
            world: tabs::world::WorldState::default(),
            config,
            config_path,
            tones,
            tab: Tab::Clock,
            palette,
            applied_theme: Some(initial_theme),
            persist,
            daemon_online: None,
            daemon_next: None,
            save_message: "Ready".to_owned(),
            warning,
            dirty_since: None,
            last_status: Instant::now(),
            config_mtime,
        }
    }

    pub(crate) fn mark_dirty(&mut self) {
        self.dirty_since = Some(Instant::now());
        self.save_message = "Unsaved changes".to_owned();
    }

    fn save_now(&mut self) {
        // Persistence and the follow-up daemon reload happen on the I/O worker
        // so a slow disk can never freeze the reactive UI.
        self.dirty_since = None;
        self.save_message = "Saving…".to_owned();
        self.persist.send(Job::Save(self.config.clone()));
    }

    fn drain_worker(&mut self) {
        while let Ok(outcome) = self.persist.receiver.try_recv() {
            match outcome {
                Outcome::Saved(Ok(())) => {
                    self.save_message = "Saved".to_owned();
                }
                Outcome::Saved(Err(error)) => {
                    self.save_message = "Save failed".to_owned();
                    self.warning = Some(format!("Could not save alarms.toml: {error}"));
                }
                Outcome::Status(Ok(response)) => {
                    self.daemon_online = Some(true);
                    if let Response::Status { next, .. } = response {
                        self.daemon_next = next;
                    }
                }
                Outcome::Status(Err(_error)) => {
                    self.daemon_online = Some(false);
                }
                Outcome::Command(Ok(Response::Ok)) => {
                    self.daemon_online = Some(true);
                    self.timer.status = Some("Registered with the daemon".to_owned());
                }
                Outcome::Command(Ok(Response::Error(message))) => {
                    self.timer.status = Some(format!("Daemon refused: {message}"));
                }
                Outcome::Command(Err(error)) => {
                    self.daemon_online = Some(false);
                    self.timer.status = Some(format!("Daemon unavailable: {error}"));
                }
                Outcome::Command(Ok(_)) => {}
            }
        }
    }

    /// Pick up changes made outside this window, most importantly the
    /// daemon's one-shot `enabled = false` write. Unsaved local edits win
    /// until they have been autosaved.
    fn refresh_from_disk(&mut self) {
        if self.dirty_since.is_some() {
            return;
        }
        let mtime =
            match std::fs::metadata(&self.config_path).and_then(|metadata| metadata.modified()) {
                Ok(mtime) => mtime,
                Err(_) => return,
            };
        if self.config_mtime == Some(mtime) {
            return;
        }

        match storage::load_or_init(&self.config_path) {
            Ok(outcome) => {
                if outcome.config != self.config {
                    self.config = outcome.config;
                    self.tones = storage::available_tones();
                    self.palette = Palette::for_theme(self.config.settings.theme);
                    self.save_message = "Reloaded from disk".to_owned();
                }
                if let Some(warning) = outcome.warning {
                    self.warning = Some(warning);
                }
            }
            Err(error) => {
                self.warning = Some(format!("Could not reload alarms.toml: {error}"));
            }
        }
        self.config_mtime = std::fs::metadata(&self.config_path)
            .and_then(|metadata| metadata.modified())
            .ok();
    }

    fn autosave(&mut self) {
        if self
            .dirty_since
            .is_some_and(|since| since.elapsed() >= Duration::from_millis(450))
        {
            self.dirty_since = None;
            self.save_message = "Saving…".to_owned();
            self.persist.send(Job::Save(self.config.clone()));
        }
    }

    fn poll_status(&mut self) {
        if self.last_status.elapsed() >= Duration::from_secs(15) {
            self.last_status = Instant::now();
            self.persist.send(Job::Status);
        }
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        let ctrl = ctx.input(|input| input.modifiers.ctrl || input.modifiers.command);
        if ctrl {
            for (index, tab) in Tab::ALL.iter().enumerate() {
                let key = match index {
                    0 => egui::Key::Num1,
                    1 => egui::Key::Num2,
                    2 => egui::Key::Num3,
                    3 => egui::Key::Num4,
                    4 => egui::Key::Num5,
                    _ => egui::Key::Num6,
                };
                if ctx.input(|input| input.key_pressed(key)) {
                    self.tab = *tab;
                }
            }
            if ctx.input(|input| input.key_pressed(egui::Key::N)) {
                self.tab = Tab::Alarms;
                self.alarms.start_new(&self.config);
            }
            if ctx.input(|input| input.key_pressed(egui::Key::S)) {
                self.save_now();
            }
            if ctx.input(|input| input.key_pressed(egui::Key::Q)) {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
        if ctx.input(|input| input.key_pressed(egui::Key::Escape)) {
            self.alarms.cancel_draft();
        }
        if self.tab == Tab::Timer
            && !ctx.egui_wants_keyboard_input()
            && ctx.input(|input| input.key_pressed(egui::Key::Space))
        {
            self.timer.toggle(&self.config, &self.persist);
        }
    }

    pub(crate) fn next_alarm_summary(&self) -> Option<String> {
        let now = Timestamp::now();
        let tz = TimeZone::system();
        let scan = schedule::next_fire(&self.config, now, &tz, &HashMap::new());
        let fire = scan.next?;
        let alarm = self.config.alarm(&fire.alarm_id);
        let label = alarm.map(|alarm| alarm.label.as_str()).unwrap_or("Alarm");
        let zoned = fire.at.to_zoned(tz);
        let clock = worldtime::format_clock(
            zoned.hour(),
            zoned.minute(),
            zoned.second(),
            self.config.settings.use_24h,
            false,
        );
        let until = theme::format_until(fire.at.as_second() - now.as_second());
        Some(format!("{label} · {clock} · in {until}"))
    }

    fn daemon_next_summary(&self) -> Option<String> {
        let timestamp = Timestamp::from_second(self.daemon_next?).ok()?;
        let zoned = timestamp.to_zoned(TimeZone::system());
        let clock = worldtime::format_clock(
            zoned.hour(),
            zoned.minute(),
            zoned.second(),
            self.config.settings.use_24h,
            false,
        );
        let until = theme::format_until(timestamp.as_second() - Timestamp::now().as_second());
        Some(format!("TIMER · {clock} · in {until}"))
    }

    fn top_bar(&mut self, root: &mut egui::Ui) {
        egui::Panel::top("tabs")
            .frame(
                egui::Frame::NONE
                    .fill(self.palette.bg)
                    .inner_margin(egui::Margin::symmetric(8, 8)),
            )
            .show(root, |ui| {
                ui.horizontal_wrapped(|ui| {
                    // Six tabs fit on one row at the default 480 px width; the
                    // wrapped layout still works down to the 360 px minimum.
                    ui.spacing_mut().item_spacing.x = 3.0;
                    ui.spacing_mut().button_padding.x = 7.0;
                    for tab in Tab::ALL {
                        let response =
                            theme::tab_button(ui, tab.label(), self.tab == tab, self.palette);
                        if response.clicked() {
                            self.tab = tab;
                        }
                        response.on_hover_text(tab.shortcut());
                    }
                });
            });
    }

    fn status_bar(&mut self, root: &mut egui::Ui) {
        egui::Panel::bottom("status")
            .frame(
                egui::Frame::NONE
                    .fill(self.palette.panel)
                    .stroke(egui::Stroke::new(2.0, self.palette.border))
                    .inner_margin(egui::Margin::symmetric(10, 6)),
            )
            .show(root, |ui| {
                ui.horizontal_wrapped(|ui| {
                    let (text, color) = match self.daemon_online {
                        Some(true) => ("DAEMON ONLINE", self.palette.success),
                        Some(false) => ("DAEMON OFFLINE", self.palette.warning),
                        None => ("DAEMON ?", self.palette.muted),
                    };
                    theme::badge(ui, text, color, self.palette);
                    if let Some(next) = self.next_alarm_summary() {
                        theme::muted(ui, format!("NEXT  {next}"), self.palette);
                    } else if let Some(next) = self.daemon_next_summary() {
                        theme::muted(ui, format!("NEXT  {next}"), self.palette);
                    } else {
                        theme::muted(ui, "NO ALARMS SET", self.palette);
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        theme::muted(ui, &self.save_message, self.palette);
                    });
                });
                if let Some(warning) = self.warning.clone() {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            egui::RichText::new(format!("! {warning}"))
                                .color(self.palette.warning)
                                .size(10.0),
                        );
                        if theme::button(ui, "x", self.palette.panel, self.palette.muted, 20.0)
                            .clicked()
                        {
                            self.warning = None;
                        }
                    });
                }
            });
    }
}

impl eframe::App for App {
    fn ui(&mut self, root: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = root.ctx().clone();
        self.drain_worker();
        self.refresh_from_disk();

        if self.applied_theme != Some(self.config.settings.theme) {
            self.applied_theme = Some(self.config.settings.theme);
            self.palette = Palette::for_theme(self.config.settings.theme);
            theme::apply(&ctx, self.config.settings.theme);
        }
        self.palette = Palette::for_theme(self.config.settings.theme);

        self.handle_shortcuts(&ctx);
        self.autosave();
        self.poll_status();
        self.timer.tick();

        self.top_bar(root);
        self.status_bar(root);

        egui::CentralPanel::default()
            .frame(
                egui::Frame::NONE
                    .fill(self.palette.bg)
                    .inner_margin(egui::Margin::same(12)),
            )
            .show(root, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| match self.tab {
                        Tab::Clock => tabs::clock::show(self, ui),
                        Tab::Alarms => tabs::alarms::show(self, ui),
                        Tab::Timer => tabs::timer::show(self, ui),
                        Tab::Calendar => tabs::calendar::show(self, ui),
                        Tab::Notes => tabs::notes::show(self, ui),
                        Tab::World => tabs::world::show(self, ui),
                    });
            });

        ctx.request_repaint_after(Duration::from_secs(1));
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        // Always flush the latest in-memory state; an autosave may still be
        // queued on the worker when the window closes.
        let _ = storage::save_config(&self.config_path, &self.config);
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        self.palette.bg.to_normalized_gamma_f32()
    }
}
