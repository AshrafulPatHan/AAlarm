//! Pixel-art theme: limited palette, hard 2px borders, Silkscreen font.

use eframe::egui;
use pixel_alarm_core::model::Theme;

const FONT: &[u8] = include_bytes!("../../../assets/fonts/Silkscreen-Regular.ttf");

#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub bg: egui::Color32,
    pub panel: egui::Color32,
    pub panel_alt: egui::Color32,
    pub border: egui::Color32,
    pub text: egui::Color32,
    pub muted: egui::Color32,
    pub accent: egui::Color32,
    pub accent_dim: egui::Color32,
    pub warning: egui::Color32,
    pub success: egui::Color32,
}

impl Palette {
    pub fn for_theme(theme: Theme) -> Self {
        match theme {
            Theme::Dark => Self {
                bg: egui::Color32::from_rgb(11, 16, 38),
                panel: egui::Color32::from_rgb(17, 25, 54),
                panel_alt: egui::Color32::from_rgb(23, 33, 68),
                border: egui::Color32::from_rgb(42, 58, 106),
                text: egui::Color32::from_rgb(232, 241, 255),
                muted: egui::Color32::from_rgb(125, 139, 179),
                accent: egui::Color32::from_rgb(57, 255, 136),
                accent_dim: egui::Color32::from_rgb(24, 126, 77),
                warning: egui::Color32::from_rgb(255, 92, 122),
                success: egui::Color32::from_rgb(57, 255, 136),
            },
            Theme::Light => Self {
                bg: egui::Color32::from_rgb(244, 241, 232),
                panel: egui::Color32::from_rgb(255, 253, 244),
                panel_alt: egui::Color32::from_rgb(235, 231, 218),
                border: egui::Color32::from_rgb(43, 43, 43),
                text: egui::Color32::from_rgb(20, 20, 20),
                muted: egui::Color32::from_rgb(90, 90, 90),
                accent: egui::Color32::from_rgb(0, 122, 94),
                accent_dim: egui::Color32::from_rgb(0, 82, 63),
                warning: egui::Color32::from_rgb(194, 24, 91),
                success: egui::Color32::from_rgb(0, 122, 94),
            },
        }
    }
}

pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert(
        "silkscreen".to_owned(),
        std::sync::Arc::new(egui::FontData::from_static(FONT)),
    );
    for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
        fonts
            .families
            .entry(family)
            .or_default()
            .insert(0, "silkscreen".to_owned());
    }
    ctx.set_fonts(fonts);
}

pub fn apply(ctx: &egui::Context, theme: Theme) {
    let palette = Palette::for_theme(theme);
    ctx.set_theme(match theme {
        Theme::Dark => egui::ThemePreference::Dark,
        Theme::Light => egui::ThemePreference::Light,
    });

    let mut style = (*ctx.global_style()).clone();
    style.animation_time = 0.0;
    style.spacing.item_spacing = egui::vec2(8.0, 8.0);
    style.spacing.button_padding = egui::vec2(10.0, 6.0);
    style.spacing.window_margin = egui::Margin::same(12);
    style.spacing.menu_margin = egui::Margin::same(8);
    style.spacing.interact_size = egui::vec2(34.0, 28.0);
    style.spacing.slider_width = 150.0;
    style.spacing.combo_width = 160.0;
    style.spacing.text_edit_width = 220.0;

    style.text_styles.insert(
        egui::TextStyle::Body,
        egui::FontId::new(14.0, egui::FontFamily::Proportional),
    );
    style.text_styles.insert(
        egui::TextStyle::Button,
        egui::FontId::new(14.0, egui::FontFamily::Proportional),
    );
    style.text_styles.insert(
        egui::TextStyle::Heading,
        egui::FontId::new(22.0, egui::FontFamily::Proportional),
    );
    style.text_styles.insert(
        egui::TextStyle::Monospace,
        egui::FontId::new(15.0, egui::FontFamily::Monospace),
    );
    style.text_styles.insert(
        egui::TextStyle::Small,
        egui::FontId::new(11.0, egui::FontFamily::Proportional),
    );

    let mut visuals = match theme {
        Theme::Dark => egui::Visuals::dark(),
        Theme::Light => egui::Visuals::light(),
    };
    visuals.panel_fill = palette.bg;
    visuals.window_fill = palette.panel;
    visuals.window_stroke = egui::Stroke::new(2.0, palette.border);
    visuals.window_corner_radius = 0.into();
    visuals.menu_corner_radius = 0.into();
    visuals.window_shadow = egui::epaint::Shadow::NONE;
    visuals.popup_shadow = egui::epaint::Shadow::NONE;
    visuals.extreme_bg_color = palette.panel_alt;
    visuals.text_edit_bg_color = Some(palette.panel_alt);
    visuals.faint_bg_color = palette.panel_alt;
    visuals.code_bg_color = palette.panel_alt;
    visuals.override_text_color = Some(palette.text);
    visuals.selection.bg_fill = palette.accent;
    visuals.selection.stroke = egui::Stroke::new(1.0, palette.bg);
    visuals.hyperlink_color = palette.accent;
    visuals.warn_fg_color = palette.warning;
    visuals.error_fg_color = palette.warning;
    visuals.widgets.noninteractive.bg_fill = palette.panel;
    visuals.widgets.noninteractive.weak_bg_fill = palette.panel;
    visuals.widgets.noninteractive.fg_stroke = egui::Stroke::new(1.0, palette.muted);
    visuals.widgets.inactive.bg_fill = palette.panel;
    visuals.widgets.inactive.weak_bg_fill = palette.panel;
    visuals.widgets.inactive.fg_stroke = egui::Stroke::new(1.0, palette.text);
    visuals.widgets.hovered.bg_fill = palette.panel_alt;
    visuals.widgets.hovered.weak_bg_fill = palette.panel_alt;
    visuals.widgets.hovered.fg_stroke = egui::Stroke::new(1.0, palette.accent);
    visuals.widgets.active.bg_fill = palette.border;
    visuals.widgets.active.weak_bg_fill = palette.border;
    visuals.widgets.active.fg_stroke = egui::Stroke::new(1.0, palette.text);
    visuals.widgets.open.bg_fill = palette.panel;
    visuals.widgets.open.weak_bg_fill = palette.panel;
    for widget in [
        &mut visuals.widgets.noninteractive,
        &mut visuals.widgets.inactive,
        &mut visuals.widgets.hovered,
        &mut visuals.widgets.active,
        &mut visuals.widgets.open,
    ] {
        widget.corner_radius = 0.into();
        widget.bg_stroke = egui::Stroke::new(2.0, palette.border);
        widget.expansion = 0.0;
    }
    style.visuals = visuals;

    ctx.set_style_of(egui::Theme::Dark, style.clone());
    ctx.set_style_of(egui::Theme::Light, style);
}

pub fn button(
    ui: &mut egui::Ui,
    text: impl Into<String>,
    fill: egui::Color32,
    text_color: egui::Color32,
    min_width: f32,
) -> egui::Response {
    ui.add(
        egui::Button::new(
            egui::RichText::new(text.into())
                .color(text_color)
                .size(14.0),
        )
        .fill(fill)
        .stroke(egui::Stroke::new(2.0, fill))
        .corner_radius(0)
        .min_size(egui::vec2(min_width, 32.0)),
    )
}

pub fn primary_button(
    ui: &mut egui::Ui,
    text: impl Into<String>,
    palette: Palette,
) -> egui::Response {
    button(ui, text, palette.accent, palette.bg, 0.0)
}

pub fn secondary_button(
    ui: &mut egui::Ui,
    text: impl Into<String>,
    palette: Palette,
) -> egui::Response {
    button(ui, text, palette.panel, palette.text, 0.0)
}

pub fn danger_button(
    ui: &mut egui::Ui,
    text: impl Into<String>,
    palette: Palette,
) -> egui::Response {
    button(ui, text, palette.panel, palette.warning, 0.0)
}

pub fn tab_button(
    ui: &mut egui::Ui,
    text: &str,
    selected: bool,
    palette: Palette,
) -> egui::Response {
    let (fill, fg) = if selected {
        (palette.accent, palette.bg)
    } else {
        (palette.panel, palette.muted)
    };
    ui.add(
        egui::Button::new(egui::RichText::new(text).color(fg).size(13.0))
            .fill(fill)
            .stroke(egui::Stroke::new(
                2.0,
                if selected {
                    palette.accent
                } else {
                    palette.border
                },
            ))
            .corner_radius(0)
            .min_size(egui::vec2(65.0, 34.0)),
    )
}

pub fn day_toggle(
    ui: &mut egui::Ui,
    label: &str,
    active: bool,
    palette: Palette,
) -> egui::Response {
    let (fill, fg) = if active {
        (palette.accent, palette.bg)
    } else {
        (palette.panel_alt, palette.muted)
    };
    ui.add(
        egui::Button::new(egui::RichText::new(label).color(fg).size(12.0))
            .fill(fill)
            .stroke(egui::Stroke::new(
                2.0,
                if active {
                    palette.accent
                } else {
                    palette.border
                },
            ))
            .corner_radius(0)
            .min_size(egui::vec2(34.0, 30.0)),
    )
}

pub fn section<R>(
    ui: &mut egui::Ui,
    title: &str,
    palette: Palette,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    egui::Frame::NONE
        .fill(palette.panel)
        .stroke(egui::Stroke::new(2.0, palette.border))
        .inner_margin(12.0)
        .show(ui, |ui| {
            ui.label(
                egui::RichText::new(title)
                    .color(palette.muted)
                    .size(11.0)
                    .strong(),
            );
            ui.add_space(6.0);
            add_contents(ui)
        })
        .inner
}

pub fn badge(ui: &mut egui::Ui, text: &str, color: egui::Color32, palette: Palette) {
    egui::Frame::NONE
        .fill(palette.panel_alt)
        .stroke(egui::Stroke::new(1.0, color))
        .inner_margin(egui::Margin::symmetric(6, 2))
        .show(ui, |ui| {
            ui.label(egui::RichText::new(text).color(color).size(10.0));
        });
}

pub fn muted(ui: &mut egui::Ui, text: impl Into<String>, palette: Palette) -> egui::Response {
    ui.label(
        egui::RichText::new(text.into())
            .color(palette.muted)
            .size(12.0),
    )
}

pub fn format_duration(total_seconds: u64) -> String {
    let hours = total_seconds / 3_600;
    let minutes = (total_seconds % 3_600) / 60;
    let seconds = total_seconds % 60;
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes:02}:{seconds:02}")
    }
}

pub fn format_until(seconds: i64) -> String {
    if seconds <= 0 {
        return "now".to_owned();
    }
    let minutes = seconds / 60;
    if minutes < 1 {
        return format!("{seconds}s");
    }
    let hours = minutes / 60;
    let days = hours / 24;
    if days > 0 {
        format!("{days}d {}h", hours % 24)
    } else if hours > 0 {
        format!("{hours}h {}m", minutes % 60)
    } else {
        format!("{minutes}m")
    }
}

pub fn combo_tone(ui: &mut egui::Ui, id: &str, current: &mut String, tones: &[String]) -> bool {
    let mut changed = false;
    egui::ComboBox::from_id_salt(id)
        .selected_text(current.clone())
        .width(160.0)
        .show_ui(ui, |ui| {
            for tone in tones {
                if ui
                    .selectable_value(current, tone.clone(), tone.as_str())
                    .changed()
                {
                    changed = true;
                }
            }
        });
    changed
}
