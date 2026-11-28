//! Calendar tab: one-time alarms on a specific date.

use eframe::egui;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::Timestamp;
use pixel_alarm_core::model::{Alarm, Config};
use pixel_alarm_core::worldtime;

use crate::theme;
use crate::App;

#[derive(Debug)]
pub struct CalendarState {
    date: Date,
    hour: u8,
    minute: u8,
    label: String,
    note: String,
    tone: String,
    message: Option<String>,
}

impl CalendarState {
    pub fn new(config: &Config) -> Self {
        // Start one hour in the future, rolling into tomorrow at midnight, so
        // the default form is always immediately valid.
        let local = Timestamp::now().to_zoned(TimeZone::system());
        let mut date = local.date();
        let mut hour = local.hour().saturating_add(1);
        if hour >= 24 {
            hour = 0;
            if let Ok(tomorrow) = date.tomorrow() {
                date = tomorrow;
            }
        }
        Self {
            date,
            hour: u8::try_from(hour).unwrap_or(9),
            minute: 0,
            label: "Event".to_owned(),
            note: String::new(),
            tone: config.settings.default_tone.clone(),
            message: None,
        }
    }
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette;
    let tones = app.tones.clone();

    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new("CALENDAR")
                .color(palette.accent)
                .size(22.0),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            theme::badge(ui, "ONE-TIME", palette.warning, palette);
        });
    });
    theme::muted(
        ui,
        "Pick an exact date and time. The alarm disables itself after it fires.",
        palette,
    );
    ui.add_space(10.0);

    let now = Timestamp::now();
    let tz = TimeZone::system();
    let candidate = tz
        .to_zoned(app.calendar.date.at(
            i8::try_from(app.calendar.hour).unwrap_or(9),
            i8::try_from(app.calendar.minute).unwrap_or(0),
            0,
            0,
        ))
        .ok()
        .map(|zoned| zoned.timestamp());
    let valid = candidate.is_some_and(|timestamp| timestamp > now);

    let mut add = false;
    theme::section(ui, "NEW CALENDAR ALARM", palette, |ui| {
        ui.horizontal(|ui| {
            ui.label("Date");
            ui.add(
                egui_extras::DatePickerButton::new(&mut app.calendar.date)
                    .id_salt("calendar-date")
                    .format("%Y-%m-%d")
                    // The built-in icon is an emoji that the embedded pixel font
                    // does not contain; we render our own label instead.
                    .show_icon(false)
                    .highlight_weekends(true),
            );
            if theme::secondary_button(ui, "TODAY", palette).clicked() {
                if let Ok(today) = worldtime::local_snapshot(now).date_iso.parse::<Date>() {
                    app.calendar.date = today;
                }
            }
        });

        ui.horizontal(|ui| {
            ui.label("Time");
            ui.add(
                egui::DragValue::new(&mut app.calendar.hour)
                    .range(0..=23)
                    .speed(0.2)
                    .prefix("H "),
            );
            ui.add(
                egui::DragValue::new(&mut app.calendar.minute)
                    .range(0..=59)
                    .speed(0.2)
                    .prefix("M "),
            );
            ui.label(
                egui::RichText::new(format!(
                    "{:02}:{:02}",
                    app.calendar.hour, app.calendar.minute
                ))
                .color(palette.accent)
                .size(22.0)
                .monospace(),
            );
        });

        ui.horizontal(|ui| {
            ui.label("Label");
            ui.add(
                egui::TextEdit::singleline(&mut app.calendar.label)
                    .desired_width(240.0)
                    .hint_text("Dentist, birthday…"),
            );
        });

        ui.horizontal(|ui| {
            ui.label("Tone");
            theme::combo_tone(ui, "calendar-tone", &mut app.calendar.tone, &tones);
        });

        ui.label("Note");
        ui.add(
            egui::TextEdit::multiline(&mut app.calendar.note)
                .desired_width(f32::INFINITY)
                .desired_rows(2)
                .hint_text("What is this alarm for?"),
        );

        ui.add_space(4.0);
        if !valid {
            ui.label(
                egui::RichText::new("Choose a date and time in the future.")
                    .color(palette.warning)
                    .size(12.0),
            );
        }
        ui.add_enabled_ui(valid, |ui| {
            if theme::primary_button(ui, "ADD CALENDAR ALARM", palette).clicked() {
                add = true;
            }
        });

        if let Some(message) = &app.calendar.message {
            theme::muted(ui, message, palette);
        }
    });

    if add && valid {
        let mut alarm = Alarm::on_date(
            app.calendar.hour,
            app.calendar.minute,
            app.calendar.date.to_string(),
            app.calendar.label.trim(),
        );
        alarm.tone = app.calendar.tone.clone();
        alarm.note = app.calendar.note.clone();
        let label = alarm.label.clone();
        app.config.alarms.push(alarm);
        app.calendar.message = Some(format!(
            "Added {label} for {} {:02}:{:02}.",
            app.calendar.date, app.calendar.hour, app.calendar.minute
        ));
        app.calendar.note.clear();
        app.mark_dirty();
    }

    ui.add_space(12.0);

    let mut upcoming: Vec<Alarm> = app
        .config
        .alarms
        .iter()
        .filter(|alarm| alarm.date.is_some())
        .cloned()
        .collect();
    upcoming.sort_by(|left, right| {
        left.date
            .cmp(&right.date)
            .then(left.hour.cmp(&right.hour))
            .then(left.minute.cmp(&right.minute))
    });

    theme::section(ui, "UPCOMING ONE-TIME ALARMS", palette, |ui| {
        if upcoming.is_empty() {
            theme::muted(ui, "No calendar alarms yet.", palette);
            return;
        }
        let mut delete: Option<String> = None;
        for alarm in &upcoming {
            ui.horizontal_wrapped(|ui| {
                theme::badge(
                    ui,
                    &format!("{:02}:{:02}", alarm.hour, alarm.minute),
                    if alarm.enabled {
                        palette.accent
                    } else {
                        palette.muted
                    },
                    palette,
                );
                ui.label(
                    egui::RichText::new(alarm.date.clone().unwrap_or_default())
                        .color(palette.text)
                        .size(12.0)
                        .monospace(),
                );
                ui.label(
                    egui::RichText::new(&alarm.label)
                        .color(palette.text)
                        .size(13.0),
                );
                if !alarm.enabled {
                    theme::badge(ui, "DONE", palette.muted, palette);
                }
                if theme::danger_button(ui, "DEL", palette).clicked() {
                    delete = Some(alarm.id.clone());
                }
            });
        }
        if let Some(id) = delete {
            app.config.alarms.retain(|alarm| alarm.id != id);
            app.mark_dirty();
        }
    });
}
