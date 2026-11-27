//! Alarm list and editor.

use eframe::egui;
use jiff::Timestamp;
use pixel_alarm_core::model::{Alarm, Config, DAY_NAMES};
use pixel_alarm_core::new_id;

use crate::theme;
use crate::App;

#[derive(Debug, Default)]
pub struct AlarmsState {
    draft: Option<AlarmDraft>,
    confirm_delete: Option<String>,
}

impl AlarmsState {
    pub fn start_new(&mut self, config: &Config) {
        let zoned = Timestamp::now().to_zoned(jiff::tz::TimeZone::system());
        self.draft = Some(AlarmDraft {
            editing_id: None,
            label: "Alarm".to_owned(),
            hour: u8::try_from(zoned.hour()).unwrap_or(7),
            minute: 0,
            days: 0b111_1111,
            date: None,
            enabled: true,
            tone: config.settings.default_tone.clone(),
            note: String::new(),
            snooze_override: false,
            snooze_minutes: config.settings.snooze_minutes,
        });
        self.confirm_delete = None;
    }

    pub fn cancel_draft(&mut self) {
        self.draft = None;
    }

    fn edit(&mut self, alarm: &Alarm, config: &Config) {
        self.draft = Some(AlarmDraft {
            editing_id: Some(alarm.id.clone()),
            label: alarm.label.clone(),
            hour: alarm.hour,
            minute: alarm.minute,
            days: alarm.days,
            date: alarm.date.clone(),
            enabled: alarm.enabled,
            tone: alarm.tone.clone(),
            note: alarm.note.clone(),
            snooze_override: alarm.snooze_minutes.is_some(),
            snooze_minutes: alarm
                .snooze_minutes
                .unwrap_or(config.settings.snooze_minutes),
        });
        self.confirm_delete = None;
    }
}

#[derive(Debug, Clone)]
struct AlarmDraft {
    editing_id: Option<String>,
    label: String,
    hour: u8,
    minute: u8,
    days: u8,
    date: Option<String>,
    enabled: bool,
    tone: String,
    note: String,
    snooze_override: bool,
    snooze_minutes: u32,
}

impl AlarmDraft {
    fn to_alarm(&self, id: String) -> Alarm {
        Alarm {
            id,
            label: self.label.trim().to_owned(),
            hour: self.hour.min(23),
            minute: self.minute.min(59),
            days: self.days & 0x7f,
            date: self.date.clone(),
            enabled: self.enabled,
            tone: self.tone.clone(),
            note: self.note.clone(),
            snooze_minutes: self
                .snooze_override
                .then_some(self.snooze_minutes.clamp(1, 180)),
        }
    }
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette;
    let tones = app.tones.clone();

    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new("ALARMS")
                .color(palette.accent)
                .size(22.0),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if theme::primary_button(ui, "+ NEW", palette).clicked() {
                app.alarms.start_new(&app.config);
            }
        });
    });
    theme::muted(
        ui,
        "Repeating weekly alarms and one-time alarms created from the Calendar tab.",
        palette,
    );
    ui.add_space(8.0);

    if app.alarms.draft.is_some() {
        let mut save = false;
        let mut cancel = false;
        if let Some(draft) = app.alarms.draft.as_mut() {
            theme::section(ui, "EDIT ALARM", palette, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Label");
                    ui.add(
                        egui::TextEdit::singleline(&mut draft.label)
                            .desired_width(250.0)
                            .hint_text("Wake up"),
                    );
                });

                ui.horizontal(|ui| {
                    ui.label("Time");
                    ui.add(
                        egui::DragValue::new(&mut draft.hour)
                            .range(0..=23)
                            .speed(0.2)
                            .prefix("H "),
                    );
                    ui.add(
                        egui::DragValue::new(&mut draft.minute)
                            .range(0..=59)
                            .speed(0.2)
                            .prefix("M "),
                    );
                    ui.label(
                        egui::RichText::new(format!("{:02}:{:02}", draft.hour, draft.minute))
                            .color(palette.accent)
                            .size(22.0)
                            .monospace(),
                    );
                });

                if let Some(date) = draft.date.clone() {
                    ui.horizontal(|ui| {
                        theme::badge(ui, "ONE-TIME", palette.warning, palette);
                        ui.label(date);
                        if theme::secondary_button(ui, "MAKE REPEATING", palette).clicked() {
                            draft.date = None;
                            draft.days = 0b001_1111;
                        }
                    });
                } else {
                    ui.label("Repeat");
                    ui.horizontal_wrapped(|ui| {
                        for (index, name) in DAY_NAMES.iter().enumerate() {
                            let active = draft.days & (1 << index) != 0;
                            if theme::day_toggle(ui, name, active, palette).clicked() {
                                draft.days ^= 1 << index;
                            }
                        }
                    });
                    ui.horizontal_wrapped(|ui| {
                        if theme::secondary_button(ui, "EVERY DAY", palette).clicked() {
                            draft.days = 0b111_1111;
                        }
                        if theme::secondary_button(ui, "WEEKDAYS", palette).clicked() {
                            draft.days = 0b001_1111;
                        }
                        if theme::secondary_button(ui, "WEEKENDS", palette).clicked() {
                            draft.days = 0b110_0000;
                        }
                        if theme::secondary_button(ui, "ONCE", palette).clicked() {
                            draft.days = 0;
                        }
                    });
                    theme::muted(
                        ui,
                        if draft.days == 0 {
                            "Once = fires at the next occurrence of this time, then disables itself."
                        } else {
                            "Selected weekdays repeat every week."
                        },
                        palette,
                    );
                }

                ui.horizontal(|ui| {
                    ui.label("Tone");
                    theme::combo_tone(ui, "alarm-tone", &mut draft.tone, &tones);
                });

                ui.label("Note (shown when the alarm rings)");
                ui.add(
                    egui::TextEdit::multiline(&mut draft.note)
                        .desired_width(f32::INFINITY)
                        .desired_rows(3)
                        .hint_text("Drink water, take medication…"),
                );

                ui.horizontal(|ui| {
                    if ui
                        .checkbox(&mut draft.snooze_override, "Custom snooze")
                        .changed()
                        && !draft.snooze_override
                    {
                        draft.snooze_minutes = app.config.settings.snooze_minutes;
                    }
                    if draft.snooze_override {
                        ui.add(
                            egui::DragValue::new(&mut draft.snooze_minutes)
                                .range(1..=180)
                                .suffix(" min"),
                        );
                    }
                });

                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    if theme::primary_button(ui, "SAVE ALARM", palette).clicked() {
                        save = true;
                    }
                    if theme::secondary_button(ui, "CANCEL", palette).clicked() {
                        cancel = true;
                    }
                });
            });
        }

        if save {
            if let Some(draft) = app.alarms.draft.take() {
                let id = draft
                    .editing_id
                    .clone()
                    .filter(|id| app.config.alarm(id).is_some())
                    .unwrap_or_else(|| new_id("alarm"));
                let alarm = draft.to_alarm(id.clone());
                if let Some(existing) = app.config.alarm_mut(&id) {
                    *existing = alarm;
                } else {
                    app.config.alarms.push(alarm);
                }
                app.alarms.confirm_delete = None;
                app.mark_dirty();
            }
        } else if cancel {
            app.alarms.draft = None;
        }
        ui.add_space(10.0);
    }

    let ids: Vec<String> = app
        .config
        .alarms
        .iter()
        .map(|alarm| alarm.id.clone())
        .collect();
    if ids.is_empty() {
        theme::section(ui, "NO ALARMS", palette, |ui| {
            theme::muted(
                ui,
                "Press + NEW or Ctrl+N. Calendar alarms also appear here.",
                palette,
            );
        });
        return;
    }

    for id in ids {
        let Some(alarm) = app.config.alarm(&id).cloned() else {
            continue;
        };
        let confirming = app.alarms.confirm_delete.as_deref() == Some(id.as_str());
        let action = alarm_row(ui, &alarm, palette, confirming);
        match action {
            RowAction::None => {}
            RowAction::Toggle => {
                if let Some(alarm) = app.config.alarm_mut(&id) {
                    alarm.enabled = !alarm.enabled;
                }
                app.mark_dirty();
            }
            RowAction::Edit => {
                app.alarms.edit(&alarm, &app.config);
            }
            RowAction::AskDelete => {
                app.alarms.confirm_delete = Some(id.clone());
            }
            RowAction::CancelDelete => {
                app.alarms.confirm_delete = None;
            }
            RowAction::ConfirmDelete => {
                app.config.alarms.retain(|alarm| alarm.id != id);
                app.alarms.confirm_delete = None;
                if app
                    .alarms
                    .draft
                    .as_ref()
                    .and_then(|draft| draft.editing_id.as_deref())
                    == Some(id.as_str())
                {
                    app.alarms.draft = None;
                }
                app.mark_dirty();
            }
        }
        ui.add_space(8.0);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RowAction {
    None,
    Toggle,
    Edit,
    AskDelete,
    CancelDelete,
    ConfirmDelete,
}

fn alarm_row(
    ui: &mut egui::Ui,
    alarm: &Alarm,
    palette: theme::Palette,
    confirming: bool,
) -> RowAction {
    let mut action = RowAction::None;
    egui::Frame::NONE
        .fill(palette.panel)
        .stroke(egui::Stroke::new(
            2.0,
            if alarm.enabled {
                palette.border
            } else {
                palette.panel_alt
            },
        ))
        .inner_margin(10.0)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let toggle_label = if alarm.enabled { "ON" } else { "OFF" };
                let toggle_fill = if alarm.enabled {
                    palette.accent
                } else {
                    palette.panel_alt
                };
                let toggle_fg = if alarm.enabled {
                    palette.bg
                } else {
                    palette.muted
                };
                if theme::button(ui, toggle_label, toggle_fill, toggle_fg, 42.0).clicked() {
                    action = RowAction::Toggle;
                }

                ui.vertical(|ui| {
                    ui.label(
                        egui::RichText::new(format!("{:02}:{:02}", alarm.hour, alarm.minute))
                            .color(if alarm.enabled {
                                palette.accent
                            } else {
                                palette.muted
                            })
                            .size(25.0)
                            .monospace(),
                    );
                    ui.label(
                        egui::RichText::new(&alarm.label)
                            .color(palette.text)
                            .size(14.0),
                    );
                });

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                    if confirming {
                        if theme::danger_button(ui, "YES", palette).clicked() {
                            action = RowAction::ConfirmDelete;
                        }
                        if theme::secondary_button(ui, "NO", palette).clicked() {
                            action = RowAction::CancelDelete;
                        }
                    } else {
                        if theme::danger_button(ui, "DEL", palette).clicked() {
                            action = RowAction::AskDelete;
                        }
                        if theme::secondary_button(ui, "EDIT", palette).clicked() {
                            action = RowAction::Edit;
                        }
                    }
                });
            });

            ui.horizontal_wrapped(|ui| {
                theme::badge(ui, &alarm.repeat_summary(), palette.muted, palette);
                theme::badge(ui, &alarm.tone, palette.accent_dim, palette);
                if !alarm.note.trim().is_empty() {
                    theme::badge(ui, "NOTE", palette.accent, palette);
                }
            });

            if !alarm.note.trim().is_empty() {
                let preview = alarm
                    .note
                    .lines()
                    .next()
                    .unwrap_or_default()
                    .chars()
                    .take(80)
                    .collect::<String>();
                theme::muted(ui, preview, palette);
            }
        });
    action
}
