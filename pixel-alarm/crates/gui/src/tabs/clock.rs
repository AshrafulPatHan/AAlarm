//! Live clock and global settings.

use eframe::egui;
use jiff::Timestamp;
use pixel_alarm_core::model::Theme;
use pixel_alarm_core::storage;
use pixel_alarm_core::worldtime;

use crate::theme;
use crate::App;

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette;
    let settings = app.config.settings.clone();
    let now = Timestamp::now();
    let local = worldtime::local_snapshot(now);

    ui.vertical_centered(|ui| {
        ui.add_space(4.0);
        let clock_size = match (settings.use_24h, settings.show_seconds) {
            (true, true) => 54.0,
            (true, false) => 68.0,
            (false, true) => 39.0,
            (false, false) => 52.0,
        };
        ui.label(
            egui::RichText::new(local.clock(settings.use_24h, settings.show_seconds))
                .color(palette.accent)
                .size(clock_size)
                .monospace(),
        );
        ui.add_space(2.0);
        ui.label(
            egui::RichText::new(local.long_date())
                .color(palette.text)
                .size(15.0),
        );
        ui.horizontal(|ui| {
            theme::muted(ui, local.timezone.clone(), palette);
            theme::muted(ui, local.offset_label(), palette);
            if local.is_dst {
                theme::badge(ui, "DST", palette.accent, palette);
            }
        });
    });

    ui.add_space(12.0);

    if let Some(next) = app.next_alarm_summary() {
        theme::section(ui, "NEXT ALARM", palette, |ui| {
            ui.label(egui::RichText::new(next).color(palette.text).size(14.0));
        });
    } else {
        theme::section(ui, "NEXT ALARM", palette, |ui| {
            theme::muted(ui, "Nothing scheduled. Add one in the Alarms tab.", palette);
        });
    }

    ui.add_space(10.0);

    let tones = app.tones.clone();
    let mut changed = false;
    theme::section(ui, "SETTINGS", palette, |ui| {
        ui.horizontal(|ui| {
            ui.label("Theme");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                for theme_choice in [Theme::Light, Theme::Dark] {
                    let selected = app.config.settings.theme == theme_choice;
                    let response = theme::button(
                        ui,
                        theme_choice.label(),
                        if selected {
                            palette.accent
                        } else {
                            palette.panel_alt
                        },
                        if selected { palette.bg } else { palette.text },
                        62.0,
                    );
                    if response.clicked() {
                        app.config.settings.theme = theme_choice;
                        changed = true;
                    }
                }
            });
        });

        ui.horizontal(|ui| {
            ui.label("Clock");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                for (label, use_24h) in [("12h", false), ("24h", true)] {
                    let selected = app.config.settings.use_24h == use_24h;
                    let response = theme::button(
                        ui,
                        label,
                        if selected {
                            palette.accent
                        } else {
                            palette.panel_alt
                        },
                        if selected { palette.bg } else { palette.text },
                        52.0,
                    );
                    if response.clicked() {
                        app.config.settings.use_24h = use_24h;
                        changed = true;
                    }
                }
            });
        });

        if ui
            .checkbox(&mut app.config.settings.show_seconds, "Show seconds")
            .changed()
        {
            changed = true;
        }

        ui.horizontal(|ui| {
            ui.label("Volume");
            let mut volume = app.config.settings.volume;
            if ui
                .add(egui::Slider::new(&mut volume, 0..=100).suffix("%"))
                .changed()
            {
                app.config.settings.volume = volume;
                changed = true;
            }
        });

        ui.horizontal(|ui| {
            ui.label("Snooze");
            let mut minutes = app.config.settings.snooze_minutes;
            if ui
                .add(
                    egui::DragValue::new(&mut minutes)
                        .range(1..=60)
                        .suffix(" min"),
                )
                .changed()
            {
                app.config.settings.snooze_minutes = minutes;
                changed = true;
            }
        });

        ui.horizontal(|ui| {
            ui.label("Default tone");
            if theme::combo_tone(
                ui,
                "settings-tone",
                &mut app.config.settings.default_tone,
                &tones,
            ) {
                changed = true;
            }
        });
    });

    ui.add_space(10.0);

    theme::section(ui, "SOUNDS", palette, |ui| {
        theme::muted(
            ui,
            "Drop .ogg or .wav files into the user sounds folder to add your own tones.",
            palette,
        );
        let path = storage::user_sounds_dir()
            .map(|path| path.display().to_string())
            .unwrap_or_else(|_| "~/.local/share/pixel-alarm/sounds".to_owned());
        ui.label(
            egui::RichText::new(path)
                .color(palette.text)
                .size(11.0)
                .monospace(),
        );
        if theme::secondary_button(ui, "OPEN FOLDER", palette).clicked() {
            if let Ok(dir) = storage::ensure_user_sounds_dir() {
                let _ = std::process::Command::new("xdg-open").arg(dir).spawn();
            }
        }
    });

    ui.add_space(10.0);
    theme::muted(
        ui,
        "Shortcuts: Ctrl+1…6 tabs · Ctrl+N new alarm · Ctrl+S save · Space start/pause timer · Esc cancel",
        palette,
    );

    if changed {
        app.mark_dirty();
    }
}
