//! Countdown timer. The daemon owns the deadline so the timer rings even when
//! this window is closed.

use eframe::egui;
use jiff::Timestamp;
use pixel_alarm_core::ipc::Request;
use pixel_alarm_core::model::{Config, TIMER_PRESET_MINUTES};

use crate::theme;
use crate::{App, Job, PersistWorker};

#[derive(Debug)]
pub struct TimerState {
    pub remaining: u64,
    total: u64,
    due: Option<i64>,
    pub label: String,
    pub tone: String,
    custom_minutes: u32,
    pub finished: bool,
    pub status: Option<String>,
}

impl TimerState {
    pub fn new(config: &Config) -> Self {
        Self {
            remaining: 5 * 60,
            // `total == 0` means the timer has never been started, so the UI
            // shows READY instead of a paused timer with a full progress bar.
            total: 0,
            due: None,
            label: "Timer".to_owned(),
            tone: config.settings.default_tone.clone(),
            custom_minutes: 5,
            finished: false,
            status: None,
        }
    }

    pub fn tick(&mut self) {
        if let Some(due) = self.due {
            let remaining = due.saturating_sub(Timestamp::now().as_second());
            self.remaining = u64::try_from(remaining).unwrap_or(0);
            if remaining <= 0 {
                self.due = None;
                self.remaining = 0;
                self.finished = true;
                self.status = Some("Time is up — the ring window has been launched.".to_owned());
            }
        }
    }

    pub fn toggle(&mut self, _config: &Config, persist: &PersistWorker) {
        if self.due.is_some() {
            self.pause(persist);
        } else {
            let seconds = if self.remaining > 0 {
                self.remaining
            } else {
                u64::from(self.custom_minutes.max(1)) * 60
            };
            self.start(seconds, persist);
        }
    }

    fn start(&mut self, seconds: u64, persist: &PersistWorker) {
        let seconds = seconds.clamp(1, 24 * 60 * 60);
        let due = Timestamp::now()
            .as_second()
            .saturating_add(i64::try_from(seconds).unwrap_or(i64::MAX));
        self.due = Some(due);
        self.remaining = seconds;
        self.total = seconds;
        self.finished = false;
        self.status = Some("Timer registered with the daemon.".to_owned());
        persist.send(Job::Command(Request::Timer {
            due,
            tone: self.tone.clone(),
            label: self.label.clone(),
        }));
    }

    fn pause(&mut self, persist: &PersistWorker) {
        if let Some(due) = self.due.take() {
            let remaining = due.saturating_sub(Timestamp::now().as_second());
            self.remaining = u64::try_from(remaining).unwrap_or(0);
            self.status = Some("Paused. The daemon timer was cancelled.".to_owned());
            persist.send(Job::Command(Request::TimerCancel));
        }
    }

    fn reset(&mut self, persist: &PersistWorker) {
        self.due = None;
        self.remaining = 0;
        self.total = 0;
        self.finished = false;
        self.status = Some("Timer reset.".to_owned());
        persist.send(Job::Command(Request::TimerCancel));
    }

    fn progress(&self) -> f32 {
        if self.total == 0 {
            0.0
        } else {
            (self.remaining as f32 / self.total as f32).clamp(0.0, 1.0)
        }
    }
}

#[derive(Debug, Clone, Copy)]
enum Action {
    None,
    Start(u64),
    Pause,
    Reset,
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette;
    let tones = app.tones.clone();
    let mut action = Action::None;

    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new("TIMER")
                .color(palette.accent)
                .size(22.0),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if app.timer.finished {
                theme::badge(ui, "FINISHED", palette.warning, palette);
            } else if app.timer.due.is_some() {
                theme::badge(ui, "RUNNING", palette.accent, palette);
            } else if app.timer.total > 0 && app.timer.remaining > 0 {
                theme::badge(ui, "PAUSED", palette.muted, palette);
            } else {
                theme::badge(ui, "READY", palette.muted, palette);
            }
        });
    });
    theme::muted(
        ui,
        "The deadline is registered with the daemon, so it still rings if this window is closed.",
        palette,
    );
    ui.add_space(10.0);

    egui::Frame::NONE
        .fill(palette.panel)
        .stroke(egui::Stroke::new(2.0, palette.border))
        .inner_margin(16.0)
        .show(ui, |ui| {
            ui.vertical_centered(|ui| {
                ui.label(
                    egui::RichText::new(theme::format_duration(app.timer.remaining))
                        .color(if app.timer.finished {
                            palette.warning
                        } else {
                            palette.accent
                        })
                        .size(54.0)
                        .monospace(),
                );
                ui.add_space(6.0);
                let (rect, _) = ui.allocate_exact_size(
                    egui::vec2(ui.available_width(), 12.0),
                    egui::Sense::hover(),
                );
                let painter = ui.painter();
                painter.rect_filled(rect, 0.0, palette.panel_alt);
                let filled = egui::Rect::from_min_size(
                    rect.min,
                    egui::vec2(rect.width() * app.timer.progress(), rect.height()),
                );
                painter.rect_filled(filled, 0.0, palette.accent);
                painter.rect_stroke(
                    rect,
                    0.0,
                    egui::Stroke::new(2.0, palette.border),
                    egui::StrokeKind::Inside,
                );
            });
        });

    ui.add_space(10.0);

    theme::section(ui, "PRESETS", palette, |ui| {
        ui.horizontal_wrapped(|ui| {
            for minutes in TIMER_PRESET_MINUTES {
                if theme::secondary_button(ui, format!("{minutes} MIN"), palette).clicked() {
                    action = Action::Start(minutes * 60);
                }
            }
        });
        ui.horizontal(|ui| {
            ui.label("Custom");
            ui.add(
                egui::DragValue::new(&mut app.timer.custom_minutes)
                    .range(1..=180)
                    .suffix(" min"),
            );
            if theme::primary_button(ui, "START", palette).clicked() {
                action = Action::Start(u64::from(app.timer.custom_minutes.max(1)) * 60);
            }
        });
    });

    ui.add_space(10.0);

    theme::section(ui, "CONTROLS", palette, |ui| {
        ui.horizontal_wrapped(|ui| {
            if app.timer.due.is_some() {
                if theme::primary_button(ui, "PAUSE", palette).clicked() {
                    action = Action::Pause;
                }
            } else if theme::primary_button(ui, "RESUME", palette).clicked() {
                let seconds = if app.timer.remaining > 0 {
                    app.timer.remaining
                } else {
                    u64::from(app.timer.custom_minutes.max(1)) * 60
                };
                action = Action::Start(seconds);
            }
            if theme::secondary_button(ui, "RESET", palette).clicked() {
                action = Action::Reset;
            }
        });
        ui.horizontal(|ui| {
            ui.label("Label");
            ui.add(
                egui::TextEdit::singleline(&mut app.timer.label)
                    .desired_width(230.0)
                    .hint_text("Tea, break, focus…"),
            );
        });
        ui.horizontal(|ui| {
            ui.label("Tone");
            theme::combo_tone(ui, "timer-tone", &mut app.timer.tone, &tones);
        });
        if let Some(status) = &app.timer.status {
            theme::muted(ui, status, palette);
        }
    });

    match action {
        Action::None => {}
        Action::Start(seconds) => app.timer.start(seconds, &app.persist),
        Action::Pause => app.timer.pause(&app.persist),
        Action::Reset => app.timer.reset(&app.persist),
    }
}
