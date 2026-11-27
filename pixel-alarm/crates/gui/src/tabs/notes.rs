//! Per-alarm notes, also shown by the ring window.

use eframe::egui;

use crate::theme;
use crate::App;

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette;
    ui.label(
        egui::RichText::new("NOTES")
            .color(palette.accent)
            .size(22.0),
    );
    theme::muted(
        ui,
        "Each note is shown inside the alarm window while the alarm rings.",
        palette,
    );
    ui.add_space(10.0);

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
                "Create an alarm first; its note will appear here.",
                palette,
            );
        });
        return;
    }

    for id in ids {
        let mut changed = false;
        if let Some(alarm) = app.config.alarm_mut(&id) {
            egui::Frame::NONE
                .fill(palette.panel)
                .stroke(egui::Stroke::new(2.0, palette.border))
                .inner_margin(10.0)
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            egui::RichText::new(format!("{:02}:{:02}", alarm.hour, alarm.minute))
                                .color(if alarm.enabled {
                                    palette.accent
                                } else {
                                    palette.muted
                                })
                                .size(20.0)
                                .monospace(),
                        );
                        ui.label(
                            egui::RichText::new(&alarm.label)
                                .color(palette.text)
                                .size(14.0),
                        );
                        theme::badge(ui, &alarm.repeat_summary(), palette.muted, palette);
                        if !alarm.note.trim().is_empty() {
                            theme::badge(ui, "NOTE", palette.accent, palette);
                        }
                    });
                    ui.add_space(4.0);
                    let response = ui.add(
                        egui::TextEdit::multiline(&mut alarm.note)
                            .desired_width(f32::INFINITY)
                            .desired_rows(3)
                            .hint_text("Shown in the ring window…"),
                    );
                    if response.changed() {
                        changed = true;
                    }
                    if !alarm.note.is_empty()
                        && theme::secondary_button(ui, "CLEAR NOTE", palette).clicked()
                    {
                        alarm.note.clear();
                        changed = true;
                    }
                });
        }
        if changed {
            app.mark_dirty();
        }
        ui.add_space(8.0);
    }
}
