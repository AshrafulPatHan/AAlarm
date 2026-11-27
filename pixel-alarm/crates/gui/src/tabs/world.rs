//! World clock: IANA zones from the system database.

use eframe::egui;
use jiff::Timestamp;
use pixel_alarm_core::model::WorldClock;
use pixel_alarm_core::worldtime;

use crate::theme;
use crate::App;

#[derive(Debug, Default)]
pub struct WorldState {
    city: String,
    timezone: String,
    error: Option<String>,
}

const QUICK_ZONES: [(&str, &str); 4] = [
    ("UTC", "UTC"),
    ("London", "Europe/London"),
    ("New York", "America/New_York"),
    ("Tokyo", "Asia/Tokyo"),
];

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette;
    let now = Timestamp::now();
    let use_24h = app.config.settings.use_24h;
    let show_seconds = app.config.settings.show_seconds;

    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new("WORLD TIME")
                .color(palette.accent)
                .size(22.0),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            theme::badge(ui, "SYSTEM TZDB", palette.muted, palette);
        });
    });
    theme::muted(
        ui,
        "Uses /usr/share/zoneinfo through Jiff. Nothing is downloaded.",
        palette,
    );
    ui.add_space(10.0);

    let mut add = false;
    theme::section(ui, "ADD CITY", palette, |ui| {
        ui.horizontal(|ui| {
            ui.label("City");
            ui.add(
                egui::TextEdit::singleline(&mut app.world.city)
                    .desired_width(150.0)
                    .hint_text("Tokyo"),
            );
        });
        ui.horizontal(|ui| {
            ui.label("Zone");
            ui.add(
                egui::TextEdit::singleline(&mut app.world.timezone)
                    .desired_width(210.0)
                    .hint_text("Asia/Tokyo"),
            );
            if theme::primary_button(ui, "ADD", palette).clicked() {
                add = true;
            }
        });
        ui.horizontal_wrapped(|ui| {
            for (city, zone) in QUICK_ZONES {
                if theme::secondary_button(ui, city, palette).clicked() {
                    app.world.city = city.to_owned();
                    app.world.timezone = zone.to_owned();
                }
            }
        });
        if let Some(error) = &app.world.error {
            ui.label(egui::RichText::new(error).color(palette.warning).size(12.0));
        }
    });

    if add {
        let zone = app.world.timezone.trim().to_owned();
        match worldtime::validate_zone(&zone) {
            Ok(()) => {
                let city = if app.world.city.trim().is_empty() {
                    zone.clone()
                } else {
                    app.world.city.trim().to_owned()
                };
                if app
                    .config
                    .world_clocks
                    .iter()
                    .any(|clock| clock.timezone == zone && clock.city == city)
                {
                    app.world.error =
                        Some("That city and zone are already in the list.".to_owned());
                } else {
                    app.config.world_clocks.push(WorldClock::new(city, zone));
                    app.world.city.clear();
                    app.world.timezone.clear();
                    app.world.error = None;
                    app.mark_dirty();
                }
            }
            Err(error) => app.world.error = Some(error),
        }
    }

    ui.add_space(12.0);

    let clocks = app.config.world_clocks.clone();
    let mut delete: Option<String> = None;
    for clock in &clocks {
        let snapshot = worldtime::snapshot_in_zone(&clock.timezone, now);
        egui::Frame::NONE
            .fill(palette.panel)
            .stroke(egui::Stroke::new(2.0, palette.border))
            .inner_margin(10.0)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(
                            egui::RichText::new(&clock.city)
                                .color(palette.text)
                                .size(15.0),
                        );
                        ui.label(
                            egui::RichText::new(&clock.timezone)
                                .color(palette.muted)
                                .size(10.0)
                                .monospace(),
                        );
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                        if theme::danger_button(ui, "DEL", palette).clicked() {
                            delete = Some(clock.id.clone());
                        }
                        ui.vertical(|ui| match &snapshot {
                            Ok(snapshot) => {
                                ui.label(
                                    egui::RichText::new(snapshot.clock(use_24h, show_seconds))
                                        .color(palette.accent)
                                        .size(28.0)
                                        .monospace(),
                                );
                                ui.horizontal(|ui| {
                                    theme::muted(ui, snapshot.offset_label(), palette);
                                    theme::muted(ui, snapshot.long_date(), palette);
                                    if snapshot.is_dst {
                                        theme::badge(ui, "DST", palette.accent, palette);
                                    }
                                });
                            }
                            Err(error) => {
                                ui.label(
                                    egui::RichText::new(format!("Invalid zone: {error}"))
                                        .color(palette.warning)
                                        .size(12.0),
                                );
                            }
                        });
                    });
                });
            });
        ui.add_space(8.0);
    }

    if clocks.is_empty() {
        theme::section(ui, "NO CITIES", palette, |ui| {
            theme::muted(
                ui,
                "Add a city above, or use one of the quick picks.",
                palette,
            );
        });
    }

    if let Some(id) = delete {
        app.config.world_clocks.retain(|clock| clock.id != id);
        app.mark_dirty();
    }

    // A local reference card keeps the world list grounded.
    let local = worldtime::local_snapshot(now);
    ui.add_space(6.0);
    theme::muted(
        ui,
        format!(
            "Local: {} · {} · {}",
            local.clock(use_24h, show_seconds),
            local.long_date(),
            local.offset_label()
        ),
        palette,
    );
}
